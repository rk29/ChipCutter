//! 2D Adaptive, holding tabs, 3D ball-nose finishing, and V-Carve BDD steps plus shared
//! canonical `When` toolpath generation.

use chip_cam::{
    GeneratedToolpath, ManualTabAnchor, MotionRole, ResolvedFixtureSolid, SegmentMotion3D,
    StrategyParams, TabProfileKind, check_segment_fixture_collision,
    resolve_setup_fixtures_parametric,
};
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_tools::Tool;

use crate::{
    context::OpTag,
    driver::DriverGenerateRequest,
    registry::{StepError, StepRegistry},
    steps::params::HoldingTabShape,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When step (Rule 4)
    reg.when(
        "I generate toolpaths for the setup",
        when_generate_toolpaths_for_setup,
    );

    // 2D Adaptive fixture avoidance assertions
    reg.then(
        "generated cutting passes stay clear of setup fixtures",
        then_cutting_passes_outside_fixture_margin,
    );
    reg.then(
        "every rapid move traversing the fixture footprint retracts above the generated fixture clearance height",
        then_rapids_retract_above_fixture_clearance_height,
    );

    // Outer contour holding tabs (composable tab modifier + assertions)
    reg.given_param(
        "{shape:HoldingTabShape} holding tabs shorter than the part height",
        given_holding_tabs_shorter_than_part_height,
    );
    reg.then(
        "the toolpath ramps over every generated tab location on every pass below the generated tab top height",
        then_toolpath_ramps_over_all_tabs,
    );
    reg.then(
        "every displayed holding tab marker aligns with the corresponding lifted tab ramp center in the toolpath",
        then_tab_markers_align_with_ramp_centers,
    );

    // V-Carve corner ramping assertions
    reg.then(
        "the toolpath ramps upward into each acute corner matching the generated V-bit angle",
        then_vcarve_ramps_upward_into_acute_corners,
    );
    reg.then(
        "the carved groove stays inside the closed vector boundary",
        then_vcarve_groove_stays_inside_boundary,
    );
}

// ── Shared canonical toolpath generation (Rule 4) ────────────────────────────────────────────────

fn when_generate_toolpaths_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::project_p44::try_generate_opened_builtin_samples(world) {
        return res;
    }
    if let Some(res) = crate::steps::cam_rotary::try_generate_rotary_toolpaths(world) {
        return res;
    }
    if let Some(res) = crate::steps::keepout_reach::try_generate_keepout_toolpaths(world) {
        return res;
    }

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        extra_model_files,
        setup_filter: None,
        op_filter: None,
    })?;
    if !outcome.is_ok() {
        world.mark_driver_exercised();
        world.project = Some(project);
        return Err(StepError::Execution(format!(
            "toolpath generation errors: {:?}",
            outcome.errors
        )));
    }
    if outcome.generated.is_empty() {
        world.mark_driver_exercised();
        world.project = Some(project);
        return Err(StepError::Execution(
            "generate_project produced zero generated toolpaths".to_string(),
        ));
    }

    // If 2D adaptive fixture avoidance is active, capture resolved fixture solids in the active setup WCS frame
    // so both cutting-pass clearance and rapid-retract height checks evaluate the exact fixture geometry.
    if let Some(af) = world.cursor.adaptive_fixture.as_mut()
        && let Some(setup) = project.setups.get(world.active_setup_idx)
    {
        let resolved = setup
            .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
            .map_err(|e| StepError::Execution(format!("resolve adaptive setup: {e}")))?;
        let resolved_fixtures =
            resolve_setup_fixtures_parametric(setup, &resolved, project.display_units)
                .map_err(|e| StepError::Execution(format!("resolve fixtures: {e}")))?;
        let max_fix_z = resolved_fixtures
            .iter()
            .map(|f| f.aabb_wcs.max.z)
            .fold(f64::NEG_INFINITY, f64::max);
        af.expected_fixture_clearance_z_wcs = max_fix_z + af.clearance_margin_mm;
        af.resolved_fixtures = resolved_fixtures;
    }

    world.mark_driver_exercised();
    world.project = Some(project);
    Ok(())
}

fn active_first_toolpath(world: &BddWorld) -> Result<std::sync::Arc<GeneratedToolpath>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    world
        .toolpath_cache
        .get_for_operation(project, world.active_setup_idx, 0, world.cad_revision)
        .map(|(_, tp)| tp)
        .ok_or_else(|| StepError::MissingState("cached toolpath for setup op 0".to_string()))
}

// ── 2D Adaptive Fixture Avoidance Assertions ─────────────────────────────────────────────────────

/// Verifies every non-rapid cutting move remains outside every fixture's XY footprint by at least
/// `tool_radius_mm + clearance_margin_mm` (within `0.05 mm` polygonal chord tolerance) and has zero
/// 3D fixture collisions. Exposed publicly for negative unit testing.
pub fn verify_cutting_passes_clear_of_fixtures(
    tp: &GeneratedToolpath,
    fixtures: &[ResolvedFixtureSolid],
    tool: &Tool,
    clearance_margin_mm: f64,
) -> Result<(), StepError> {
    if tp.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "toolpath has zero segments".to_string(),
        ));
    }
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();
    let req_dist = tool_r + clearance_margin_mm - 0.08; // allow tiny arc/polygonization chord tol

    for (seg_idx, seg) in tp.segments_wcs.iter().enumerate() {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        // Check exact 3D swept assembly vs fixture BVH: zero physical collision allowed,
        // and clearance-margin intrusion bounded by polygonal arc chord tolerance (0.08 mm).
        if let Some(hit) = check_segment_fixture_collision(seg, tool, fixtures, false) {
            return Err(StepError::Assertion(format!(
                "cutting segment #{seg_idx} physically collided with fixture '{}' ({:?}, penetration {:.3} mm)",
                hit.fixture_name, hit.contact_part, hit.penetration_mm
            )));
        }
        if let Some(hit) = check_segment_fixture_collision(seg, tool, fixtures, true)
            && hit.penetration_mm > 0.08
        {
            return Err(StepError::Assertion(format!(
                "cutting segment #{seg_idx} intruded into fixture '{}' clearance margin ({:?}, intrusion {:.3} mm > 0.08 mm tol)",
                hit.fixture_name, hit.contact_part, hit.penetration_mm
            )));
        }

        // Check XY clearance from fixture AABB/footprint for segments cutting below fixture top Z
        let len = seg.length_mm();
        let steps = ((len / 0.5).ceil() as usize).clamp(2, 48);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            for fix in fixtures {
                if p.z > fix.aabb_wcs.max.z + clearance_margin_mm {
                    continue;
                }
                let dist_xy = distance_point_to_aabb_xy(DVec2::new(p.x, p.y), &fix.aabb_wcs);
                // Only check exact polygon/mesh distance when near the AABB
                if dist_xy < req_dist {
                    let exact_xy = distance_point_to_fixture_mesh_xy(DVec2::new(p.x, p.y), fix);
                    if exact_xy < req_dist {
                        return Err(StepError::Assertion(format!(
                            "cutting segment #{seg_idx} sample ({:.2}, {:.2}, {:.2}) came within {:.3} mm of fixture '{}' (required >= {:.3} mm = tool_r {:.2} + margin {:.2})",
                            p.x,
                            p.y,
                            p.z,
                            exact_xy,
                            fix.name,
                            tool_r + clearance_margin_mm,
                            tool_r,
                            clearance_margin_mm
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Verifies every rapid segment whose XY projection intersects a fixture footprint stays at or above
/// the local fixture top Z plus `clearance_margin_mm` (and passes exact 3D fixture collision check).
/// Exposed publicly for negative unit testing.
pub fn verify_rapids_above_fixture_clearance_height(
    tp: &GeneratedToolpath,
    fixtures: &[ResolvedFixtureSolid],
    tool_radius_mm: f64,
    clearance_margin_mm: f64,
) -> Result<(), StepError> {
    let inflate = tool_radius_mm + clearance_margin_mm;
    for (seg_idx, seg) in tp.segments_wcs.iter().enumerate() {
        if !matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.5).ceil() as usize).clamp(2, 48);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            for fix in fixtures {
                let d_xy = distance_point_to_aabb_xy(DVec2::new(p.x, p.y), &fix.aabb_wcs);
                if d_xy <= inflate
                    && let Some(local_top_z) =
                        local_fixture_top_z_within_xy(DVec2::new(p.x, p.y), fix, inflate - 1e-3)
                {
                    let req_z = local_top_z + clearance_margin_mm - 0.08;
                    if p.z < req_z {
                        return Err(StepError::Assertion(format!(
                            "rapid segment #{seg_idx} at ({:.2}, {:.2}, {:.2}) over fixture '{}' did not retract above local clearance height {:.2} mm (local_top_z={local_top_z:.2}, margin={clearance_margin_mm:.2})",
                            p.x, p.y, p.z, fix.name, req_z
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// Returns the maximum Z coordinate among all triangles of `fix` whose XY projection comes within
/// `radius_xy` of `p` (returns `None` if `p` does not traverse the fixture footprint).
fn local_fixture_top_z_within_xy(
    p: DVec2,
    fix: &ResolvedFixtureSolid,
    radius_xy: f64,
) -> Option<f64> {
    let verts = &fix.mesh_wcs.vertices;
    let mut max_z: Option<f64> = None;
    for tri in &fix.mesh_wcs.triangles {
        let v0 = verts[tri.indices[0] as usize];
        let v1 = verts[tri.indices[1] as usize];
        let v2 = verts[tri.indices[2] as usize];
        let a = DVec2::new(v0.x, v0.y);
        let b = DVec2::new(v1.x, v1.y);
        let c = DVec2::new(v2.x, v2.y);
        let d_xy = if point_in_triangle_2d(p, a, b, c) {
            0.0
        } else {
            dist_point_segment_2d(p, a, b)
                .min(dist_point_segment_2d(p, b, c))
                .min(dist_point_segment_2d(p, c, a))
        };
        if d_xy <= radius_xy {
            let tri_top_z = v0.z.max(v1.z).max(v2.z);
            max_z = Some(max_z.map_or(tri_top_z, |cur| cur.max(tri_top_z)));
        }
    }
    max_z
}

fn distance_point_to_aabb_xy(p: DVec2, aabb: &chip_math::Aabb3) -> f64 {
    let dx = (aabb.min.x - p.x).max(0.0).max(p.x - aabb.max.x);
    let dy = (aabb.min.y - p.y).max(0.0).max(p.y - aabb.max.y);
    dx.hypot(dy)
}

fn distance_point_to_fixture_mesh_xy(p: DVec2, fix: &ResolvedFixtureSolid) -> f64 {
    let mut best = f64::INFINITY;
    let verts = &fix.mesh_wcs.vertices;
    for tri in &fix.mesh_wcs.triangles {
        let v0 = verts[tri.indices[0] as usize];
        let v1 = verts[tri.indices[1] as usize];
        let v2 = verts[tri.indices[2] as usize];
        let a = DVec2::new(v0.x, v0.y);
        let b = DVec2::new(v1.x, v1.y);
        let c = DVec2::new(v2.x, v2.y);
        if point_in_triangle_2d(p, a, b, c) {
            return 0.0;
        }
        best = best
            .min(dist_point_segment_2d(p, a, b))
            .min(dist_point_segment_2d(p, b, c))
            .min(dist_point_segment_2d(p, c, a));
    }
    best
}

fn point_in_triangle_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let c1 = (b - a).perp_dot(p - a);
    let c2 = (c - b).perp_dot(p - b);
    let c3 = (a - c).perp_dot(p - c);
    let has_neg = (c1 < -1e-9) || (c2 < -1e-9) || (c3 < -1e-9);
    let has_pos = (c1 > 1e-9) || (c2 > 1e-9) || (c3 > 1e-9);
    !(has_neg && has_pos)
}

fn dist_point_segment_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-18 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn then_cutting_passes_outside_fixture_margin(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) =
        crate::steps::fixture_plate::try_verify_toolpaths_clear_of_plate_hardware(world)
    {
        return res;
    }
    let af = world
        .cursor
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cursor.adaptive_fixture".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tp = active_first_toolpath(world)?;
    let tool_id = project.setups[world.active_setup_idx].operations[0]
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("adaptive op tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("adaptive tool".to_string()))?;
    verify_cutting_passes_clear_of_fixtures(
        &tp,
        &af.resolved_fixtures,
        tool,
        af.clearance_margin_mm,
    )
}

fn then_rapids_retract_above_fixture_clearance_height(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let af = world
        .cursor
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cursor.adaptive_fixture".to_string()))?;
    let tp = active_first_toolpath(world)?;
    verify_rapids_above_fixture_clearance_height(
        &tp,
        &af.resolved_fixtures,
        af.tool_radius_mm,
        af.clearance_margin_mm,
    )
}

// ── Outer Contour Holding Tabs ───────────────────────────────────────────────────────────────────

pub(crate) fn attach_manual_holding_tabs(
    world: &mut BddWorld,
    tab_count: u32,
    tab_width: f64,
    tab_height: f64,
    profile: TabProfileKind,
    candidate_xy: Vec<DVec2>,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.op_by_tag(OpTag::OuterContour)?;
    let part_bottom_z_wcs = world
        .cursor
        .op_params((setup_idx, op_idx))
        .and_then(|p| p.part_bottom_z_wcs)
        .ok_or_else(|| StepError::MissingState("OpContextParams.part_bottom_z_wcs".to_string()))?;

    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get_mut(setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let resolved = setup
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve contour tabs setup: {e}")))?;
    let op = setup
        .operations
        .get_mut(op_idx)
        .ok_or_else(|| StepError::MissingState("contour operation".to_string()))?;
    let extracted =
        chip_cam::extract_selection_features_with_sketches(doc, &[], &resolved, &op.selections)
            .map_err(|e| StepError::Execution(format!("extract outer contour for tabs: {e}")))?;
    let contour_poly = extracted
        .features
        .iter()
        .find_map(|f| match f {
            chip_cam::ExtractedFeature25D::Contour { polyline_wcs, .. } => Some(polyline_wcs),
            _ => None,
        })
        .ok_or_else(|| {
            StepError::Execution("failed to extract closed contour polyline".to_string())
        })?;
    let perim = contour_poly.perimeter().max(1.0);
    let mut manual_anchors = Vec::with_capacity(tab_count as usize);
    for pt_xy in candidate_xy.into_iter().take(tab_count as usize) {
        let proj = contour_poly.project_point(pt_xy).ok_or_else(|| {
            StepError::Execution("failed to project tab anchor onto outer contour".to_string())
        })?;
        let world_pt = resolved.frame.local_to_world_point(DVec3::new(
            proj.point.x,
            proj.point.y,
            part_bottom_z_wcs,
        ));
        manual_anchors.push(ManualTabAnchor {
            contour_index: 0,
            s_norm: (proj.s_mm / perim).clamp(0.0, 1.0),
            world_point_mm: world_pt,
        });
    }

    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.tabs.enabled = true;
        p.tabs.placement = chip_cam::TabPlacementMode::Manual;
        p.tabs.manual_anchors = manual_anchors;
        p.tabs.profile = profile;
        p.tabs.width = ParamLength::from_mm(tab_width);
        p.tabs.height = ParamLength::from_mm(tab_height);
    }

    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tab_count = Some(tab_count);
    params.tab_width_mm = Some(tab_width);
    params.tab_height_mm = Some(tab_height);
    world.cursor.sim_plan.verify_tabs = true;
    Ok(())
}

fn given_holding_tabs_shorter_than_part_height(
    world: &mut BddWorld,
    shape: HoldingTabShape,
) -> Result<(), StepError> {
    match shape {
        HoldingTabShape::Rectangular => {
            crate::steps::cam_2d::given_setup_with_outer_contour_rectangular_tabs(world)
        }
        HoldingTabShape::Triangular => given_triangular_holding_tabs(world),
    }
}

fn given_triangular_holding_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let lz = features.size_mm.z;
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;

    let tab_count = world.rng.u32_range("tabs_count", 3, 4);
    let tab_width = world.rng.f64_step("tabs_width_mm", 5.0, 8.0, 0.5);
    let tab_height = world
        .rng
        .f64_step("tabs_height_mm", 1.5, (lz * 0.35).max(2.0), 0.5);
    let ramp_angle = world.rng.f64_step("tabs_ramp_angle_deg", 20.0, 40.0, 5.0);

    let candidate_xy = vec![
        DVec2::new(-half_x, world.rng.f64_step("tab_0_y_mm", -5.0, 5.0, 1.0)),
        DVec2::new(half_x, world.rng.f64_step("tab_1_y_mm", -5.0, 5.0, 1.0)),
        DVec2::new(world.rng.f64_step("tab_2_x_mm", -16.0, -11.0, 1.0), half_y),
        DVec2::new(world.rng.f64_step("tab_3_x_mm", 11.0, 16.0, 1.0), -half_y),
    ];
    attach_manual_holding_tabs(
        world,
        tab_count,
        tab_width,
        tab_height,
        TabProfileKind::Triangular {
            ramp_angle_deg: ramp_angle,
        },
        candidate_xy,
    )
}

/// Verifies `tp` emits triangular `TabRamp` segments ramping up to `tab_top_z` over every generated
/// tab location. Exposed publicly for negative unit testing.
pub fn verify_toolpath_ramps_over_tabs(
    tp: &GeneratedToolpath,
    expected_tab_count: u32,
    tab_top_z_wcs: f64,
    tool_radius_mm: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.len() != expected_tab_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {expected_tab_count} holding tab markers, got {}",
            tp.tab_markers_wcs.len()
        )));
    }
    let tab_ramp_segs: Vec<_> = tp
        .segments_wcs
        .iter()
        .filter(|s| {
            matches!(
                s.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::TabRamp,
                    ..
                } | SegmentMotion3D::Arc {
                    role: MotionRole::TabRamp,
                    ..
                }
            )
        })
        .collect();
    if tab_ramp_segs.is_empty() {
        return Err(StepError::Assertion(
            "contour toolpath emitted zero TabRamp segments".to_string(),
        ));
    }

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        if !tab.is_triangular {
            return Err(StepError::Assertion(format!(
                "tab #{idx} is not marked triangular"
            )));
        }
        let tab_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let search_r = tool_radius_mm + tab.width_mm + 2.0;

        // Confirm at least one TabRamp near this tab reaches `tab_top_z_wcs`
        let reached_apex = tab_ramp_segs.iter().any(|s| {
            let s_xy = DVec2::new(s.start_wcs.x, s.start_wcs.y);
            let e_xy = DVec2::new(s.end_wcs.x, s.end_wcs.y);
            let near = s_xy.distance(tab_xy) <= search_r || e_xy.distance(tab_xy) <= search_r;
            let z_peak = s.start_wcs.z.max(s.end_wcs.z);
            near && (z_peak - tab_top_z_wcs).abs() <= 0.08
        });
        if !reached_apex {
            return Err(StepError::Assertion(format!(
                "tab #{idx} at ({:.2}, {:.2}) has no TabRamp reaching tab top height Z={tab_top_z_wcs:.2} mm",
                tab_xy.x, tab_xy.y
            )));
        }

        // Confirm no cutting pass slices straight through the tab center below `tab_top_z_wcs`
        let center_strip_r = (0.35 * tab.width_mm).min(1.0);
        for seg in &tp.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                continue;
            }
            let len = seg.length_mm();
            let steps = ((len / 0.25).ceil() as usize).clamp(2, 32);
            for k in 0..=steps {
                let p = seg.sample_point(k as f64 / steps as f64);
                let p_xy = DVec2::new(p.x, p.y);
                let tan = tab.tangent_xy.normalize_or_zero();
                let delta = p_xy - tab_xy;
                let along = delta.dot(tan).abs();
                let perp = delta.perp_dot(tan).abs();
                // On the contour offset path (`perp ≈ tool_radius_mm`) right at tab center (`along < center_strip_r`),
                // Z must be raised near the tab apex (never full depth at tab center!).
                if along < center_strip_r
                    && (perp - tool_radius_mm).abs() <= 0.35
                    && p.z < tab_top_z_wcs - 0.35 * tab.height_mm
                {
                    return Err(StepError::Assertion(format!(
                        "tab #{idx} at ({:.2}, {:.2}) was undercut at Z={:.3} mm (expected >= {:.3} mm near apex)",
                        tab_xy.x,
                        tab_xy.y,
                        p.z,
                        tab_top_z_wcs - 0.35 * tab.height_mm
                    )));
                }
            }
        }
    }
    Ok(())
}

fn then_toolpath_ramps_over_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::OuterContour)?;
    let tab_count = params
        .tab_count
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_count".to_string()))?;
    let tab_height = params
        .tab_height_mm
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_height_mm".to_string()))?;
    let part_bottom_z = params
        .part_bottom_z_wcs
        .ok_or_else(|| StepError::MissingState("OpContextParams.part_bottom_z_wcs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tp = active_first_toolpath(world)?;
    let tool_id = project.setups[world.active_setup_idx].operations[0]
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour op tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("contour tool".to_string()))?;
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();
    let tab_top_z = part_bottom_z + tab_height;
    verify_toolpath_ramps_over_tabs(&tp, tab_count, tab_top_z, tool_r)
}

/// Verifies every configured radial pass (each roughing pass and finishing pass) cutting below
/// `tab_top_z_wcs` emits `MotionRole::TabRamp` lifts reaching `tab_top_z_wcs` over every holding
/// tab marker and never slices through a tab center below `tab_top_z_wcs`.
pub fn verify_all_radial_passes_ramp_over_tabs(
    tp: &GeneratedToolpath,
    expected_radial_offsets: &[f64],
    tab_top_z_wcs: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.is_empty() {
        return Err(StepError::Assertion(
            "contour toolpath has zero holding tab markers".to_string(),
        ));
    }
    if expected_radial_offsets.is_empty() {
        return Err(StepError::Assertion(
            "expected_radial_offsets must not be empty".to_string(),
        ));
    }
    let max_expected_perp = expected_radial_offsets
        .iter()
        .copied()
        .fold(0.0_f64, f64::max);

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        let tab_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let tan = tab.tangent_xy.normalize_or_zero();

        for &expected_perp in expected_radial_offsets {
            // Collect distinct cutting Z levels strictly below `tab_top_z_wcs` on this radial pass.
            let mut cut_zs: Vec<f64> = Vec::new();
            for seg in &tp.segments_wcs {
                let is_cut = matches!(
                    seg.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::Cut | MotionRole::FinishCut,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: MotionRole::Cut | MotionRole::FinishCut,
                        ..
                    }
                );
                if !is_cut {
                    continue;
                }
                let mid = seg.sample_point(0.5);
                if mid.z >= tab_top_z_wcs - 0.08 {
                    continue;
                }
                let delta = DVec2::new(mid.x, mid.y) - tab_xy;
                let perp = delta.perp_dot(tan).abs();
                let seg_dir = DVec2::new(
                    seg.end_wcs.x - seg.start_wcs.x,
                    seg.end_wcs.y - seg.start_wcs.y,
                )
                .normalize_or_zero();
                if (perp - expected_perp).abs() <= 0.15
                    && seg_dir.dot(tan).abs() >= 0.9
                    && !cut_zs.iter().any(|&z| (z - mid.z).abs() <= 0.05)
                {
                    cut_zs.push(mid.z);
                }
            }

            if cut_zs.is_empty() {
                return Err(StepError::Assertion(format!(
                    "tab #{idx} has no cutting pass below tab_top_z={tab_top_z_wcs:.2} mm at radial offset {expected_perp:.2} mm"
                )));
            }

            // Confirm this radial pass reaches `tab_top_z_wcs` at the tab apex via `MotionRole::TabRamp`.
            let reached_apex = tp.segments_wcs.iter().any(|seg| {
                let is_ramp = matches!(
                    seg.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::TabRamp,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: MotionRole::TabRamp,
                        ..
                    }
                );
                if !is_ramp {
                    return false;
                }
                let mid = seg.sample_point(0.5);
                let delta = DVec2::new(mid.x, mid.y) - tab_xy;
                let along = delta.dot(tan).abs();
                let perp = delta.perp_dot(tan).abs();
                let z_peak = seg.start_wcs.z.max(seg.end_wcs.z).max(mid.z);
                along <= 1.0
                    && (perp - expected_perp).abs() <= 0.15
                    && (z_peak - tab_top_z_wcs).abs() <= 0.08
            });
            if !reached_apex {
                return Err(StepError::Assertion(format!(
                    "tab #{idx} missing TabRamp lift to Z={tab_top_z_wcs:.2} mm at radial offset {expected_perp:.2} mm"
                )));
            }

            // Confirm every depth pass below `tab_top_z_wcs` at this radial offset emits a TabRamp lift!
            let ramp_search_along = 0.5 * tab.width_mm + 12.0;
            for &z_cut in &cut_zs {
                let has_level_lift = tp.segments_wcs.iter().any(|seg| {
                    let is_ramp = matches!(
                        seg.motion,
                        SegmentMotion3D::Linear {
                            role: MotionRole::TabRamp,
                            ..
                        } | SegmentMotion3D::Arc {
                            role: MotionRole::TabRamp,
                            ..
                        }
                    );
                    if !is_ramp {
                        return false;
                    }
                    let mid = seg.sample_point(0.5);
                    let delta = DVec2::new(mid.x, mid.y) - tab_xy;
                    let along = delta.dot(tan).abs();
                    let perp = delta.perp_dot(tan).abs();
                    let z_low = seg.start_wcs.z.min(seg.end_wcs.z);
                    let z_high = seg.start_wcs.z.max(seg.end_wcs.z);
                    along <= ramp_search_along
                        && (perp - expected_perp).abs() <= 0.15
                        && (z_low - z_cut).abs() <= 0.08
                        && z_high > z_cut + 0.05
                });
                if !has_level_lift {
                    return Err(StepError::Assertion(format!(
                        "tab #{idx} missing TabRamp lift from pass Z={z_cut:.2} mm at radial offset {expected_perp:.2} mm"
                    )));
                }
            }
        }

        // Confirm no non-rapid segment slices through the tab center at any radial offset below `tab_top_z_wcs`
        let center_strip_r = (0.35 * tab.width_mm).min(0.8);
        for seg in &tp.segments_wcs {
            if matches!(seg.motion, SegmentMotion3D::Rapid) {
                continue;
            }
            let steps = ((seg.length_mm() / 0.25).ceil() as usize).clamp(2, 32);
            for k in 0..=steps {
                let p = seg.sample_point(k as f64 / steps as f64);
                let delta = DVec2::new(p.x, p.y) - tab_xy;
                let along = delta.dot(tan).abs();
                let perp = delta.perp_dot(tan).abs();
                if along < center_strip_r
                    && perp <= max_expected_perp + 0.5
                    && p.z < tab_top_z_wcs - 0.1
                {
                    return Err(StepError::Assertion(format!(
                        "tab #{idx} at ({:.2}, {:.2}) sliced at radial offset {perp:.2} mm with Z={:.3} < tab_top_z={tab_top_z_wcs:.3}",
                        tab_xy.x, tab_xy.y, p.z
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Verifies every displayed holding tab marker in `tp.tab_markers_wcs` aligns within
/// `max_center_offset_mm` along the contour tangent with an actual lifted tab ramp apex center
/// in `tp.segments_wcs`. Exposed publicly for negative unit testing.
pub fn verify_tab_markers_align_with_ramp_centers(
    tp: &GeneratedToolpath,
    tab_top_z_wcs: f64,
    tool_radius_mm: f64,
    max_center_offset_mm: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.is_empty() {
        return Err(StepError::Assertion(
            "toolpath has zero holding tab markers".to_string(),
        ));
    }

    // Group contiguous `TabRamp` segments into discrete lifted tab bridge clusters and compute
    // each bridge's actual apex center from its peak-Z points (`z >= tab_top_z_wcs - 0.08`).
    let mut ramp_apex_centers: Vec<DVec2> = Vec::new();
    let mut cur_peak_pts: Vec<DVec2> = Vec::new();
    let flush_cluster = |pts: &mut Vec<DVec2>, out: &mut Vec<DVec2>| {
        if !pts.is_empty() {
            let sum = pts.iter().copied().fold(DVec2::ZERO, |acc, p| acc + p);
            out.push(sum / (pts.len() as f64));
            pts.clear();
        }
    };

    for seg in &tp.segments_wcs {
        let is_tab_ramp = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::TabRamp,
                ..
            } | SegmentMotion3D::Arc {
                role: MotionRole::TabRamp,
                ..
            }
        );
        if is_tab_ramp {
            if (seg.start_wcs.z - tab_top_z_wcs).abs() <= 0.08 {
                cur_peak_pts.push(DVec2::new(seg.start_wcs.x, seg.start_wcs.y));
            }
            if (seg.end_wcs.z - tab_top_z_wcs).abs() <= 0.08 {
                cur_peak_pts.push(DVec2::new(seg.end_wcs.x, seg.end_wcs.y));
            }
        } else {
            flush_cluster(&mut cur_peak_pts, &mut ramp_apex_centers);
        }
    }
    flush_cluster(&mut cur_peak_pts, &mut ramp_apex_centers);

    if ramp_apex_centers.is_empty() {
        return Err(StepError::Assertion(
            "toolpath emitted zero lifted tab ramp apexes".to_string(),
        ));
    }

    for (idx, marker) in tp.tab_markers_wcs.iter().enumerate() {
        let marker_xy = DVec2::new(marker.center_wcs.x, marker.center_wcs.y);
        let tan = marker.tangent_xy.normalize_or_zero();

        // Find the lifted ramp apex center closest to this marker (accounting for perpendicular
        // radial cutter offset `tool_radius_mm` from the CAD contour edge!).
        let best = ramp_apex_centers
            .iter()
            .filter_map(|&apex| {
                let delta = apex - marker_xy;
                let perp = delta.perp_dot(tan).abs();
                let along = delta.dot(tan).abs();
                // Must sit on the contour offset pass alongside this edge (`perp ≈ tool_radius_mm`)
                if (perp - tool_radius_mm).abs() <= 1.0 {
                    Some((along, apex))
                } else {
                    None
                }
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        match best {
            Some((along_err, apex)) if along_err <= max_center_offset_mm => {
                let _ = apex;
            }
            Some((along_err, apex)) => {
                return Err(StepError::Assertion(format!(
                    "tab marker #{idx} at ({:.2}, {:.2}) is misaligned with lifted tab ramp center ({:.2}, {:.2}) by {along_err:.2} mm along contour (max allowed {max_center_offset_mm:.2} mm)",
                    marker_xy.x, marker_xy.y, apex.x, apex.y
                )));
            }
            None => {
                return Err(StepError::Assertion(format!(
                    "tab marker #{idx} at ({:.2}, {:.2}) has no matching lifted tab ramp center on the offset pass",
                    marker_xy.x, marker_xy.y
                )));
            }
        }
    }

    // Reverse check: every lifted tab ramp apex across all Z passes must correspond to a displayed
    // holding tab marker (catching stray ramps or multi-depth clamping drift).
    for (apex_idx, &apex) in ramp_apex_centers.iter().enumerate() {
        let matched = tp.tab_markers_wcs.iter().any(|marker| {
            let marker_xy = DVec2::new(marker.center_wcs.x, marker.center_wcs.y);
            let tan = marker.tangent_xy.normalize_or_zero();
            let delta = apex - marker_xy;
            let perp = delta.perp_dot(tan).abs();
            let along = delta.dot(tan).abs();
            (perp - tool_radius_mm).abs() <= 1.0 && along <= max_center_offset_mm
        });
        if !matched {
            return Err(StepError::Assertion(format!(
                "lifted tab ramp apex #{apex_idx} at ({:.2}, {:.2}) does not match any displayed holding tab marker within {max_center_offset_mm:.2} mm",
                apex.x, apex.y
            )));
        }
    }
    Ok(())
}

fn then_tab_markers_align_with_ramp_centers(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::OuterContour)?;
    let tab_count = params
        .tab_count
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_count".to_string()))?;
    let tab_height = params
        .tab_height_mm
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_height_mm".to_string()))?;
    let part_bottom_z = params
        .part_bottom_z_wcs
        .ok_or_else(|| StepError::MissingState("OpContextParams.part_bottom_z_wcs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let tab_top_z = part_bottom_z + tab_height;

    for (op_idx, op) in setup.operations.iter().enumerate() {
        let (_, tp) = world
            .toolpath_cache
            .get_for_operation(project, world.active_setup_idx, op_idx, world.cad_revision)
            .ok_or_else(|| {
                StepError::MissingState(format!("cached toolpath for setup op {op_idx}"))
            })?;
        let tool_id = op
            .tool_id
            .as_ref()
            .ok_or_else(|| StepError::MissingState(format!("contour op {op_idx} tool_id")))?;
        let tool = project
            .tool(tool_id)
            .ok_or_else(|| StepError::MissingState(format!("contour op {op_idx} tool")))?;
        let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();

        if tp.tab_markers_wcs.len() != tab_count as usize {
            return Err(StepError::Assertion(format!(
                "op '{}' expected {tab_count} holding tab markers, got {}",
                op.name,
                tp.tab_markers_wcs.len()
            )));
        }
        verify_tab_markers_align_with_ramp_centers(&tp, tab_top_z, tool_r, 1.0)?;

        // For multi-depth passes, confirm at least 2 distinct Z levels below `tab_top_z` emitted TabRamps.
        if op.passes.multiple_depths {
            let mut lifted_depths: Vec<f64> = Vec::new();
            for seg in &tp.segments_wcs {
                let is_tab_ramp = matches!(
                    seg.motion,
                    SegmentMotion3D::Linear {
                        role: MotionRole::TabRamp,
                        ..
                    } | SegmentMotion3D::Arc {
                        role: MotionRole::TabRamp,
                        ..
                    }
                );
                if is_tab_ramp {
                    let z_low = seg.start_wcs.z.min(seg.end_wcs.z);
                    if z_low < tab_top_z - 0.08
                        && !lifted_depths.iter().any(|&z| (z - z_low).abs() <= 0.05)
                    {
                        lifted_depths.push(z_low);
                    }
                }
            }
            if lifted_depths.len() < 2 {
                return Err(StepError::Assertion(format!(
                    "multi-depth op '{}' expected >= 2 distinct Z levels below tab_top_z={tab_top_z:.2} mm with TabRamps, got {:?}",
                    op.name, lifted_depths
                )));
            }
        }
    }
    Ok(())
}

// ── V-Carve Acute Corner Depth Ramping Assertions ────────────────────────────────────────────────

/// Computes minimum Euclidean distance from point `p` to a closed linear polygon boundary.
fn distance_to_polygon_boundary(p: DVec2, verts: &[DVec2]) -> f64 {
    let n = verts.len();
    let mut best = f64::INFINITY;
    for i in 0..n {
        let a = verts[i];
        let b = verts[(i + 1) % n];
        best = best.min(dist_point_segment_2d(p, a, b));
    }
    best
}

fn then_vcarve_ramps_upward_into_acute_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let vbit_angle_deg = params
        .vcarve_angle_deg
        .ok_or_else(|| StepError::MissingState("OpContextParams.vcarve_angle_deg".to_string()))?;
    let vbit_tip_diameter_mm = params.vcarve_tip_dia_mm.unwrap_or(0.1);
    let stock_thickness_mm = params.vcarve_stock_thickness_mm.ok_or_else(|| {
        StepError::MissingState("OpContextParams.vcarve_stock_thickness_mm".to_string())
    })?;
    let acute_corners_xy = &params.vcarve_acute_corners_xy;
    if acute_corners_xy.len() < 3 {
        return Err(StepError::MissingState(
            "OpContextParams.vcarve_acute_corners_xy".to_string(),
        ));
    }
    let top_z_wcs = 0.0;
    let tp = active_first_toolpath(world)?;

    let tan_half = (0.5 * vbit_angle_deg.to_radians()).tan();
    let r_tip = 0.5 * vbit_tip_diameter_mm;

    let cut_segs: Vec<_> = tp
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .collect();
    if cut_segs.is_empty() {
        return Err(StepError::Assertion(
            "V-Carve generated zero cutting segments".to_string(),
        ));
    }

    // 1. Check deepest carved point is strictly below stock top and consistent with inscribed radius & V-bit angle
    let deepest_z = cut_segs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    if deepest_z >= top_z_wcs - 0.5 {
        return Err(StepError::Assertion(format!(
            "V-Carve did not carve below stock top (deepest_z={deepest_z:.3} mm)"
        )));
    }
    if top_z_wcs - deepest_z >= stock_thickness_mm {
        return Err(StepError::Assertion(format!(
            "V-Carve depth {:.3} mm exceeded stock thickness {:.3} mm",
            top_z_wcs - deepest_z,
            stock_thickness_mm
        )));
    }

    // 2. For every acute corner vertex, verify there is a cutting endpoint reaching the corner near Z = top_z
    //    AND cutting segments climbing upward into that corner match `depth = (dist_to_wall - r_tip) / tan(angle/2)`.
    for (idx, &corner) in acute_corners_xy.iter().enumerate() {
        let reached_corner = cut_segs.iter().any(|s| {
            let endpoints = [s.start_wcs, s.end_wcs];
            endpoints.iter().any(|pt| {
                DVec2::new(pt.x, pt.y).distance(corner) <= 0.35 && (top_z_wcs - pt.z).abs() <= 0.35
            })
        });
        if !reached_corner {
            return Err(StepError::Assertion(format!(
                "V-Carve toolpath did not ramp upward to acute corner #{idx} ({:.2}, {:.2}) at Z={:.2}",
                corner.x, corner.y, top_z_wcs
            )));
        }

        // Check there is a strictly rising 3D ramp approaching this corner whose Z matches the V-bit angle!
        let mut verified_angle_match = false;
        for seg in &cut_segs {
            let p0 = DVec2::new(seg.start_wcs.x, seg.start_wcs.y);
            let p1 = DVec2::new(seg.end_wcs.x, seg.end_wcs.y);
            let d0 = p0.distance(corner);
            let d1 = p1.distance(corner);
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            if (d0 < 8.0 || d1 < 8.0) && dz > 0.15 {
                let mid = seg.sample_point(0.5);
                let dist_wall =
                    distance_to_polygon_boundary(DVec2::new(mid.x, mid.y), acute_corners_xy);
                let expected_depth = ((dist_wall - r_tip).max(0.0)) / tan_half;
                let actual_depth = (top_z_wcs - mid.z).max(0.0);
                if (actual_depth - expected_depth).abs() <= 0.25 {
                    verified_angle_match = true;
                    break;
                }
            }
        }
        if !verified_angle_match {
            return Err(StepError::Assertion(format!(
                "V-Carve ramp into acute corner #{idx} ({:.2}, {:.2}) did not match generated V-bit angle {:.1}°",
                corner.x, corner.y, vbit_angle_deg
            )));
        }
    }

    Ok(())
}

fn then_vcarve_groove_stays_inside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let vbit_angle_deg = params
        .vcarve_angle_deg
        .ok_or_else(|| StepError::MissingState("OpContextParams.vcarve_angle_deg".to_string()))?;
    let vbit_tip_diameter_mm = params.vcarve_tip_dia_mm.unwrap_or(0.1);
    let acute_corners_xy = &params.vcarve_acute_corners_xy;
    if acute_corners_xy.len() < 3 {
        return Err(StepError::MissingState(
            "OpContextParams.vcarve_acute_corners_xy".to_string(),
        ));
    }
    let top_z_wcs = 0.0;
    let tp = active_first_toolpath(world)?;

    let tan_half = (0.5 * vbit_angle_deg.to_radians()).tan();
    let r_tip = 0.5 * vbit_tip_diameter_mm;
    let boundary_tol = 0.15;

    for (seg_idx, seg) in tp.segments_wcs.iter().enumerate() {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.5).ceil() as usize).clamp(2, 32);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let depth = top_z_wcs - p.z;
            if depth <= 1e-3 {
                continue;
            }
            let p_xy = DVec2::new(p.x, p.y);
            let inside = point_in_triangle_2d(
                p_xy,
                acute_corners_xy[0],
                acute_corners_xy[1],
                acute_corners_xy[2],
            );
            let dist_wall = distance_to_polygon_boundary(p_xy, acute_corners_xy);
            if !inside && dist_wall > boundary_tol {
                return Err(StepError::Assertion(format!(
                    "V-Carve cutting point #{seg_idx} ({:.2}, {:.2}, {:.2}) exited the closed vector boundary by {:.3} mm",
                    p.x, p.y, p.z, dist_wall
                )));
            }
            let surface_groove_r = depth * tan_half + r_tip;
            if surface_groove_r > dist_wall + boundary_tol {
                return Err(StepError::Assertion(format!(
                    "V-Carve swept groove radius {:.3} mm at ({:.2}, {:.2}, Z={:.2}) exceeds boundary clearance {:.3} mm by {:.3} mm",
                    surface_groove_r,
                    p.x,
                    p.y,
                    p.z,
                    dist_wall,
                    surface_groove_r - dist_wall
                )));
            }
        }
    }
    Ok(())
}
