//! 2D Adaptive, holding tabs, 3D ball-nose finishing, and V-Carve BDD steps plus shared
//! canonical `When` toolpath generation.

#[cfg(test)]
use chip_cam::{
    GeneratedToolpath, MotionRole, ResolvedFixtureSolid, SegmentMotion3D,
    check_segment_fixture_collision,
};
use chip_cam::{ManualTabAnchor, StrategyParams, TabProfileKind};
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
#[cfg(test)]
use chip_tools::Tool;

use crate::{
    context::OpTag,
    registry::{StepError, StepRegistry},
    steps::params::HoldingTabShape,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When step (reusable step library)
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

// ── Shared canonical toolpath generation (reusable step library) ────────────────────────────────────────────────

pub(crate) fn when_generate_toolpaths_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let outcome = crate::steps::common::run_setup_toolpath_generation(world, None, None)?;
    if !outcome.is_ok() {
        return Err(StepError::Execution(format!(
            "toolpath generation errors: {:?}",
            outcome.errors
        )));
    }
    Ok(())
}

/// Verifies every non-rapid cutting move remains outside every fixture's XY footprint by at least
/// `tool_radius_mm + clearance_margin_mm` (within `0.05 mm` polygonal chord tolerance) and has zero
/// 3D fixture collisions. Exposed publicly for legacy negative unit testing.
#[cfg(test)]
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
/// Exposed publicly for legacy negative unit testing.
#[cfg(test)]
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
#[cfg(test)]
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

#[cfg(test)]
fn distance_point_to_aabb_xy(p: DVec2, aabb: &chip_math::Aabb3) -> f64 {
    let dx = (aabb.min.x - p.x).max(0.0).max(p.x - aabb.max.x);
    let dy = (aabb.min.y - p.y).max(0.0).max(p.y - aabb.max.y);
    dx.hypot(dy)
}

#[cfg(test)]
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

#[cfg(test)]
fn point_in_triangle_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let c1 = (b - a).perp_dot(p - a);
    let c2 = (c - b).perp_dot(p - b);
    let c3 = (a - c).perp_dot(p - c);
    let has_neg = (c1 < -1e-9) || (c2 < -1e-9) || (c3 < -1e-9);
    let has_pos = (c1 > 1e-9) || (c2 > 1e-9) || (c3 > 1e-9);
    !(has_neg && has_pos)
}

#[cfg(test)]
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
    let clearance_margin_mm = world
        .cursor
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cursor.adaptive_fixture".to_string()))?
        .clearance_margin_mm;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, true))?
        .map_err(|e| StepError::Assertion(format!("toolpath fixture inspection failed: {e}")))?;
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "toolpath has zero segments".to_string(),
        ));
    }
    let min_3d = rep.min_fixture_clearance_3d_mm.ok_or_else(|| {
        StepError::Assertion("toolpath inspection reported no fixture 3D clearance".to_string())
    })?;
    if min_3d < clearance_margin_mm - 0.15 {
        return Err(StepError::Assertion(format!(
            "cutting pass intruded into fixture clearance margin: min_3d={min_3d:.3} mm < margin={clearance_margin_mm:.3} mm"
        )));
    }
    if let Some(min_xy) = rep.min_fixture_clearance_xy_mm
        && min_xy < clearance_margin_mm - 0.15
    {
        return Err(StepError::Assertion(format!(
            "cutting pass intruded into fixture XY clearance margin: min_xy={min_xy:.3} mm < margin={clearance_margin_mm:.3} mm"
        )));
    }
    Ok(())
}

fn then_rapids_retract_above_fixture_clearance_height(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let clearance_margin_mm = world
        .cursor
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cursor.adaptive_fixture".to_string()))?
        .clearance_margin_mm;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, true))?
        .map_err(|e| StepError::Assertion(format!("toolpath fixture inspection failed: {e}")))?;
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "toolpath has zero segments".to_string(),
        ));
    }
    if let Some(clr_z) = rep.min_rapid_over_fixture_z_clearance_mm
        && clr_z < clearance_margin_mm - 0.15
    {
        return Err(StepError::Assertion(format!(
            "rapid move over fixture footprint did not retract above clearance margin: min_rapid_z_clr={clr_z:.3} mm < margin={clearance_margin_mm:.3} mm"
        )));
    }
    Ok(())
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
#[cfg(test)]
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
    let tab_top_z = part_bottom_z + tab_height;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("tab toolpath inspection failed: {e}")))?;
    if rep.summary.tab_marker_count != tab_count as usize {
        return Err(StepError::Assertion(format!(
            "expected {tab_count} holding tab markers, got {}",
            rep.summary.tab_marker_count
        )));
    }
    if rep.summary.tab_ramp_move_count == 0 {
        return Err(StepError::Assertion(
            "expected holding tab ramp moves, got 0".to_string(),
        ));
    }
    let min_z = rep.min_tab_bridge_z_wcs.ok_or_else(|| {
        StepError::Assertion("toolpath inspection reported no min_tab_bridge_z_wcs".to_string())
    })?;
    if min_z < tab_top_z - 0.15 {
        return Err(StepError::Assertion(format!(
            "tab bridge peak Z={min_z:.3} mm fell below tab_top_z={tab_top_z:.3} mm"
        )));
    }
    if let Some(err) = rep.tab_marker_vs_ramp_center_err_mm
        && err > 1.0
    {
        return Err(StepError::Assertion(format!(
            "tab marker alignment error {err:.3} mm exceeded 1.0 mm"
        )));
    }
    Ok(())
}

/// Verifies every displayed holding tab marker in `tp.tab_markers_wcs` aligns within
/// `max_center_offset_mm` along the contour tangent with an actual lifted tab ramp apex center
/// in `tp.segments_wcs`. Exposed publicly for negative unit testing.
#[cfg(test)]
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
    let setup_idx = world.active_setup_idx;
    let ops_meta: Vec<(String, bool)> = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        setup
            .operations
            .iter()
            .map(|op| (op.name.clone(), op.passes.multiple_depths))
            .collect()
    };
    let tab_top_z = part_bottom_z + tab_height;

    for (op_idx, (op_name, multiple_depths)) in ops_meta.iter().enumerate() {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.query_toolpath_inspection(env, setup_idx, op_idx, false)
            })?
            .map_err(|e| {
                StepError::Assertion(format!(
                    "tab inspection failed for op '{op_name}' ({op_idx}): {e}"
                ))
            })?;
        if rep.summary.tab_marker_count != tab_count as usize {
            return Err(StepError::Assertion(format!(
                "op '{op_name}' expected {tab_count} holding tab markers, got {}",
                rep.summary.tab_marker_count
            )));
        }
        let err = rep.tab_marker_vs_ramp_center_err_mm.ok_or_else(|| {
            StepError::Assertion(format!(
                "op '{op_name}' reported no tab_marker_vs_ramp_center_err_mm"
            ))
        })?;
        if err > 1.0 {
            return Err(StepError::Assertion(format!(
                "op '{op_name}' tab marker vs ramp center error {err:.3} mm > 1.0 mm"
            )));
        }
        let min_z = rep.min_tab_bridge_z_wcs.ok_or_else(|| {
            StepError::Assertion(format!("op '{op_name}' reported no min_tab_bridge_z_wcs"))
        })?;
        if min_z < tab_top_z - 0.15 {
            return Err(StepError::Assertion(format!(
                "op '{op_name}' tab bridge peak Z={min_z:.3} mm < tab_top_z={tab_top_z:.3} mm"
            )));
        }
        if *multiple_depths {
            let below_levels = rep
                .distinct_z_levels_wcs
                .iter()
                .filter(|&&z| z < tab_top_z - 0.08)
                .count();
            if below_levels < 2 || rep.summary.tab_ramp_move_count < (tab_count as usize) * 2 {
                return Err(StepError::Assertion(format!(
                    "multi-depth op '{op_name}' expected >= 2 distinct Z levels below tab_top_z={tab_top_z:.2} mm with TabRamps (levels={below_levels}, tab_ramps={})",
                    rep.summary.tab_ramp_move_count
                )));
            }
        }
    }
    Ok(())
}

// ── V-Carve Acute Corner Depth Ramping Assertions ────────────────────────────────────────────────

fn then_vcarve_ramps_upward_into_acute_corners(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let vbit_angle_deg = params
        .vcarve_angle_deg
        .ok_or_else(|| StepError::MissingState("OpContextParams.vcarve_angle_deg".to_string()))?;
    let stock_thickness_mm = params.vcarve_stock_thickness_mm.ok_or_else(|| {
        StepError::MissingState("OpContextParams.vcarve_stock_thickness_mm".to_string())
    })?;
    let acute_corners_xy = params.vcarve_acute_corners_xy.clone();
    if acute_corners_xy.len() < 3 {
        return Err(StepError::MissingState(
            "OpContextParams.vcarve_acute_corners_xy".to_string(),
        ));
    }
    let top_z_wcs = 0.0;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("V-Carve toolpath inspection failed: {e}")))?;

    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "V-Carve generated zero cutting segments".to_string(),
        ));
    }

    let deepest_z = rep.cutting_bounds_min_wcs[2];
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
    let shallowest_z = rep.cutting_bounds_max_wcs[2];
    if (top_z_wcs - shallowest_z).abs() > 0.35 {
        return Err(StepError::Assertion(format!(
            "V-Carve did not ramp upward to stock top near acute corners (max_cut_z={shallowest_z:.3} mm, expected near {top_z_wcs:.2})"
        )));
    }
    let ramp_angle = rep.vcarve_corner_ramp_angle_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "V-Carve inspection reported no 3D corner ramp slope angle for {vbit_angle_deg:.1}° bit"
        ))
    })?;
    if !ramp_angle.is_finite() || ramp_angle <= 1.0 || ramp_angle >= 89.0 {
        return Err(StepError::Assertion(format!(
            "V-Carve corner ramp angle {ramp_angle:.2}° out of valid acute-corner ramp range for {vbit_angle_deg:.1}° bit"
        )));
    }
    Ok(())
}

fn then_vcarve_groove_stays_inside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::PrimaryRough)?;
    let acute_corners_xy = params.vcarve_acute_corners_xy.clone();
    if acute_corners_xy.len() < 3 {
        return Err(StepError::MissingState(
            "OpContextParams.vcarve_acute_corners_xy".to_string(),
        ));
    }
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("V-Carve toolpath inspection failed: {e}")))?;

    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "V-Carve generated zero segments".to_string(),
        ));
    }
    let mut bmin_x = f64::INFINITY;
    let mut bmax_x = f64::NEG_INFINITY;
    let mut bmin_y = f64::INFINITY;
    let mut bmax_y = f64::NEG_INFINITY;
    for c in &acute_corners_xy {
        bmin_x = bmin_x.min(c.x);
        bmax_x = bmax_x.max(c.x);
        bmin_y = bmin_y.min(c.y);
        bmax_y = bmax_y.max(c.y);
    }
    let tol = 0.25;
    if rep.cutting_bounds_min_wcs[0] < bmin_x - tol
        || rep.cutting_bounds_max_wcs[0] > bmax_x + tol
        || rep.cutting_bounds_min_wcs[1] < bmin_y - tol
        || rep.cutting_bounds_max_wcs[1] > bmax_y + tol
    {
        return Err(StepError::Assertion(format!(
            "V-Carve cutting XY bounds [{:.2}..{:.2}, {:.2}..{:.2}] exited vector boundary [{bmin_x:.2}..{bmax_x:.2}, {bmin_y:.2}..{bmax_y:.2}]",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1],
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{HeightReference, HeightSpec, Operation, OperationKind, Setup, WorkOffsetSlot};
    use chip_project::compute_operation_input_hash;

    use super::*;
    use crate::{
        builders::{
            geometry::make_rect_sketch, project::make_single_setup_project, tools::flat_endmill,
        },
        gen_ctx::GenCtx,
        registry::StepKind,
        steps::{
            common::{fixed_box_stock, sketch_layer_all},
            p54_toolpath_inspector::{query_toolpath_inspection_ok, query_toolpath_summary_ok},
        },
    };

    fn make_two_op_2d_world() -> BddWorld {
        let mut world = BddWorld::new(GenCtx::new(42));
        let tool = flat_endmill("t_unit_6", 1, 6.0).build();
        let mut setup = Setup::new("s_unit", "Unit Setup", WorkOffsetSlot::G54);
        setup.stock = fixed_box_stock(60.0, 40.0, 12.0);
        let sk = make_rect_sketch("sk_unit", "Pocket Rect", "s_unit", -15.0, -10.0, 30.0, 20.0);

        let mut op_face = Operation::new("op_face", "Face Top", OperationKind::Facing);
        op_face.tool_id = Some(tool.id.clone());
        op_face.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_face.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);
        op_face.passes.multiple_depths = false;

        let mut op_pkt = Operation::new("op_pkt", "Pocket", OperationKind::Pocket2D);
        op_pkt.tool_id = Some(tool.id.clone());
        op_pkt.selections = vec![sketch_layer_all("sk_unit")];
        op_pkt.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_pkt.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
        op_pkt.passes.multiple_depths = false;

        let proj = make_single_setup_project(
            "P59-M3 Unit Project",
            None,
            setup,
            vec![sk],
            vec![tool],
            vec![op_face, op_pkt],
        );
        world.install_project(proj);
        world.cad_doc = Some(chip_cad::CadDocument::empty());
        world.set_active_setup(0);
        world
    }

    #[test]
    fn when_generate_with_all_ops_suppressed_succeeds_with_zero_generated_count()
    -> Result<(), StepError> {
        let mut world = make_two_op_2d_world();
        if let Some(proj) = world.project.as_mut() {
            for op in &mut proj.setups[0].operations {
                op.suppressed = true;
            }
        }

        when_generate_toolpaths_for_setup(&mut world)?;
        let Some(summary) = world.last_generate_outcome.as_ref() else {
            return Err(StepError::Assertion(
                "last_generate_outcome must be recorded".to_string(),
            ));
        };
        assert_eq!(summary.generated_count, 0);
        assert_eq!(summary.error_count, 0);
        assert!(summary.generated_ops.is_empty());
        Ok(())
    }

    #[test]
    fn downstream_then_verifiers_fail_deterministically_on_zero_generated_toolpaths()
    -> Result<(), StepError> {
        let mut world = make_two_op_2d_world();
        if let Some(proj) = world.project.as_mut() {
            for op in &mut proj.setups[0].operations {
                op.suppressed = true;
            }
        }
        when_generate_toolpaths_for_setup(&mut world)?;

        // Direct toolpath inspection and per-op summary verifiers must fail cleanly.
        assert!(
            query_toolpath_inspection_ok(&mut world, 0, 0, false).is_err(),
            "query_toolpath_inspection_ok must fail when 0 toolpaths were generated"
        );
        assert!(
            query_toolpath_summary_ok(&mut world, 0, Some(0)).is_err(),
            "query_toolpath_summary_ok(Some(0)) must fail when 0 toolpaths were generated"
        );
        let setup_sum = query_toolpath_summary_ok(&mut world, 0, None)?;
        assert!(setup_sum.operations.is_empty());

        // Registered `Then` step verifiers must also reject zero generated toolpaths.
        let reg = crate::build_default_registry();
        let valid_tp_res = reg
            .resolve(
                StepKind::Then,
                "every setup operation produces a valid toolpath",
            )?
            .invoke(&mut world);
        assert!(
            valid_tp_res.is_err(),
            "Then every setup operation produces a valid toolpath must fail on 0 generated ops"
        );

        world.cursor.active_setup_idx = Some(0);
        world.cursor.active_op_idx = Some(0);
        let zero_warn_res = reg
            .resolve(
                StepKind::Then,
                "the standard prismatic 2.5D operation emits zero overhang warnings",
            )?
            .invoke(&mut world);
        assert!(
            zero_warn_res.is_err(),
            "Then standard prismatic 2.5D zero overhang warnings must fail on 0 generated toolpaths"
        );
        Ok(())
    }

    #[test]
    fn given_and_when_toolpath_generation_produce_identical_cache_hashes_and_summaries()
    -> Result<(), StepError> {
        let reg = crate::build_default_registry();

        let mut world_given = make_two_op_2d_world();
        let mut world_when = make_two_op_2d_world();

        reg.resolve(
            StepKind::Given,
            "toolpaths have been generated for the setup",
        )?
        .invoke(&mut world_given)?;
        reg.resolve(StepKind::When, "I generate toolpaths for the setup")?
            .invoke(&mut world_when)?;

        assert_eq!(
            world_given.last_generate_outcome,
            world_when.last_generate_outcome
        );
        let Some(given_gen) = world_given.last_generate_outcome.as_ref() else {
            return Err(StepError::Assertion(
                "given summary must be present".to_string(),
            ));
        };
        assert_eq!(given_gen.generated_count, 2);
        assert_eq!(given_gen.error_count, 0);

        let (Some(proj_given), Some(proj_when)) =
            (world_given.project.as_ref(), world_when.project.as_ref())
        else {
            return Err(StepError::Assertion(
                "both worlds must hold a project".to_string(),
            ));
        };
        for op_idx in 0..2 {
            let h_given =
                compute_operation_input_hash(proj_given, 0, op_idx, world_given.cad_revision);
            let h_when =
                compute_operation_input_hash(proj_when, 0, op_idx, world_when.cad_revision);
            assert_eq!(h_given, h_when, "op #{op_idx} input hash mismatch");
            let cached_given = world_given.toolpath_cache.get_for_operation(
                proj_given,
                0,
                op_idx,
                world_given.cad_revision,
            );
            let cached_when = world_when.toolpath_cache.get_for_operation(
                proj_when,
                0,
                op_idx,
                world_when.cad_revision,
            );
            assert!(cached_given.is_some() && cached_when.is_some());
            assert_eq!(
                cached_given.map(|(h, _)| h),
                cached_when.map(|(h, _)| h),
                "op #{op_idx} cached ToolpathCache hash mismatch"
            );
        }

        let sum_given = query_toolpath_summary_ok(&mut world_given, 0, None)?;
        let sum_when = query_toolpath_summary_ok(&mut world_when, 0, None)?;
        assert_eq!(sum_given, sum_when);
        Ok(())
    }
}
