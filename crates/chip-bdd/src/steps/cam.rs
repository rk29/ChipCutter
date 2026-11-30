//! CAM strategy BDD steps (Scenarios 4, 5, 6, 7) plus shared canonical `When` toolpath generation.

use chip_cad::{
    CadDocument, CadKernel, MeshImportOptions, MonstertruckKernel, SurfaceKind,
    load_mesh_cad_document,
};
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, ContourCompensation, FixedBoxXyAlign, FixedBoxZAlign,
    FixtureBody, FixtureKind, FixtureZRef, GeneratedToolpath, GeometrySelectionItem,
    HeightReference, HeightSpec, MachiningBoundaryMode, ManualTabAnchor, MotionRole, Operation,
    OperationKind, ParallelCutDirection, PocketStrategyKind, ResolvedFixtureSolid, SegmentMotion3D,
    Setup, StockConfig, StrategyParams, TabPlacementMode, TabProfileKind, ToolContainmentMode,
    WcsOriginMode, WorkOffsetSlot, check_segment_fixture_collision,
    resolve_setup_fixtures_parametric,
};
use chip_math::{
    ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength,
};
use chip_project::{ModelEntry, ProjectDocument, compute_sha256_hex};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId,
};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{Face, Point3, Shell, Solid, Vector3, Wire, builder};

use crate::{
    driver::DriverGenerateRequest,
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::{AdaptiveFixtureState, BddWorld, Finishing3dState, HoldingTabsState, VCarveState},
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When step (Rule 4)
    reg.when(
        "I generate toolpaths for the setup",
        when_generate_toolpaths_for_setup,
    );

    // Scenario 4: 2D Adaptive fixture avoidance
    reg.given(
        "a setup containing a pocketed part and a fixture overlapping the outer machining area",
        given_setup_with_pocketed_part_and_overlapping_fixture,
    );
    reg.given(
        "a 2D Adaptive operation configured with a positive fixture clearance margin",
        given_adaptive_2d_with_fixture_clearance,
    );
    reg.then(
        "every cutting pass remains outside the fixture boundary by at least the generated clearance margin",
        then_cutting_passes_outside_fixture_margin,
    );
    reg.then(
        "every rapid move traversing the fixture footprint retracts above the generated fixture clearance height",
        then_rapids_retract_above_fixture_clearance_height,
    );

    // Scenario 5: Outer contour holding tabs (Active + two @ignore edge-case scenarios)
    reg.given(
        "a setup with an outer perimeter contour operation configured with triangular holding tabs shorter than the part height",
        given_setup_with_outer_contour_triangular_tabs,
    );
    reg.given(
        "a setup with an outer perimeter contour operation configured with roughing passes, a finishing pass, and triangular holding tabs shorter than the part height",
        given_setup_with_rough_and_finish_contour_triangular_tabs,
    );
    reg.given(
        "a setup with an outer perimeter contour operation configured with automatic triangular holding tabs including a tab near the perimeter start point",
        given_setup_with_automatic_tabs_near_perimeter_start,
    );
    reg.then(
        "the toolpath ramps over every generated tab location on every pass below the generated tab top height",
        then_toolpath_ramps_over_all_tabs,
    );
    reg.then(
        "every displayed holding tab marker aligns with the corresponding lifted tab ramp center in the toolpath",
        then_tab_markers_align_with_ramp_centers,
    );

    // Scenario 6: 3D ball-nose finishing gouge accuracy
    reg.given(
        "a setup with a curved 3D part surface",
        given_setup_with_curved_3d_surface,
    );
    reg.given(
        "a ball-nose 3D finishing operation configured with a positive gouge tolerance",
        given_ball_nose_3d_finishing_op,
    );

    // Scenario 7: V-Carve corner ramping
    reg.given(
        "a setup on flat stock thicker than the maximum carve depth with a closed vector contour containing acute interior corners",
        given_setup_with_flat_stock_and_acute_vector_contour,
    );
    reg.given(
        "a V-Carve operation using a V-bit cutter",
        given_vcarve_operation_with_vbit,
    );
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

    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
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

    // If Scenario 4 is active, capture resolved fixture solids in the active setup WCS frame
    // so both cutting-pass clearance and rapid-retract height checks evaluate the exact fixture geometry.
    if let Some(af) = world.adaptive_fixture.as_mut()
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

fn make_flat_endmill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Flat Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 28.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm,
            flute_length_mm: 20.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: diameter_mm,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_flat",
            name: "Aluminum 6061",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 3,
            surface_speed_m_min: 180.0,
            chipload_mm_tooth: 0.025,
            default_stepdown_mm: 3.0,
            default_stepover_mm: diameter_mm * 0.4,
            coolant_override: Some(CoolantMode::AirBlast),
        })],
    }
}

fn make_ball_endmill(id: &str, tool_number: u32, diameter_mm: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{diameter_mm:.2}mm Ball Endmill"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Mist,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::BallEndmill {
            diameter_mm,
            flute_length_mm: 16.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: diameter_mm,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_al_ball",
            name: "Aluminum 6061 3D Finish",
            material: "Aluminum 6061",
            diameter_mm,
            flutes: 2,
            surface_speed_m_min: 200.0,
            chipload_mm_tooth: 0.020,
            default_stepdown_mm: 0.8,
            default_stepover_mm: diameter_mm * 0.12,
            coolant_override: Some(CoolantMode::Mist),
        })],
    }
}

fn make_vbit_tool(id: &str, tool_number: u32, outer_dia_mm: f64, angle_deg: f64) -> Tool {
    Tool {
        id: ToolId(id.to_string()),
        tool_number,
        length_offset_number: tool_number,
        diameter_offset_number: tool_number,
        name: format!("{outer_dia_mm:.1}mm {angle_deg:.0}° V-Bit"),
        vendor: None,
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Disabled,
        stickout_length_mm: 30.0,
        geometry: CutterGeometry::ChamferMill {
            diameter_mm: outer_dia_mm,
            tip_diameter_mm: 0.1,
            included_angle_deg: angle_deg,
            flute_length_mm: 18.0,
            overall_length_mm: 50.0,
            shank_diameter_mm: 6.35,
            flutes: 2,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "bdd_vcarve_wood",
            name: "Hardwood V-Carve",
            material: "Hardwood",
            diameter_mm: outer_dia_mm,
            flutes: 2,
            surface_speed_m_min: 300.0,
            chipload_mm_tooth: 0.04,
            default_stepdown_mm: 3.0,
            default_stepover_mm: 1.0,
            coolant_override: None,
        })],
    }
}

// ── Scenario 4: 2D Adaptive Fixture Avoidance ────────────────────────────────────────────────────

fn build_pocketed_plate_step(
    lx: f64,
    ly: f64,
    lz: f64,
    pkt_margin: f64,
    pkt_depth: f64,
) -> Result<String, StepError> {
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(lx, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(lx, ly, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, ly, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();
    let base_face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("pocket plate base: {e}")))?;
    let base_solid = builder::extrude(&base_face, Vector3::new(0.0, 0.0, lz));
    let mut shell_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket plate shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = shell_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty pocket plate shell".to_string()))?;
    let mut top_wires = old_top.boundaries();

    let z_floor = lz - pkt_depth;
    let p0 = builder::vertex(Point3::new(pkt_margin, pkt_margin, z_floor));
    let p1 = builder::vertex(Point3::new(lx - pkt_margin, pkt_margin, z_floor));
    let p2 = builder::vertex(Point3::new(lx - pkt_margin, ly - pkt_margin, z_floor));
    let p3 = builder::vertex(Point3::new(pkt_margin, ly - pkt_margin, z_floor));
    let pkt_wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        builder::line(&p3, &p0),
    ]
    .into();
    let pkt_floor = builder::try_attach_plane(vec![pkt_wire])
        .map_err(|e| StepError::Execution(format!("pocket floor plane: {e}")))?;
    let pkt_plug = builder::extrude(&pkt_floor, Vector3::new(0.0, 0.0, pkt_depth));
    let mut pkt_faces: Vec<Face> = pkt_plug
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket plug".to_string()))?
        .into_iter()
        .collect();
    let pkt_top = pkt_faces
        .pop()
        .ok_or_else(|| StepError::Execution("empty pocket plug".to_string()))?;
    for f in pkt_faces {
        shell_faces.push(f.inverse());
    }
    let pkt_mouth = pkt_top
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing pocket mouth wire".to_string()))?;
    top_wires.push(pkt_mouth.inverse());

    let new_top = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("pocket top face: {e}")))?;
    shell_faces.push(new_top);

    let shell: Shell = shell_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("non-manifold pocketed plate: {e}")))?;
    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "bdd_pocketed_plate.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

fn given_setup_with_pocketed_part_and_overlapping_fixture(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let lx = world.rng.f64_step("adaptive_plate_x_mm", 90.0, 110.0, 4.0);
    let ly = world.rng.f64_step("adaptive_plate_y_mm", 74.0, 92.0, 4.0);
    let lz = world.rng.f64_step("adaptive_plate_z_mm", 14.0, 20.0, 2.0);
    let pkt_margin = world
        .rng
        .f64_step("adaptive_pocket_margin_mm", 7.0, 10.0, 1.0);
    let pkt_depth = world
        .rng
        .f64_step("adaptive_pocket_depth_mm", 4.0, 6.0, 0.5);

    let step = build_pocketed_plate_step(lx, ly, lz, pkt_margin, pkt_depth)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_pocketed_plate.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load pocketed plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let mut project = ProjectDocument::new("Adaptive Fixture Avoidance Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_pocketed_plate.step", &sha));

    let mut setup = Setup::new("setup_1", "Setup 1 — Adaptive Fixture", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };
    setup.auto_avoid_fixtures_on_rapids = true;

    // Place a ToeClamp overlapping the +X outer edge of the pocket area (`x_wcs` near `+lx/2 - pkt_margin`),
    // centered in Y so adaptive passes must cut cleanly around the clamp while rapids lift over its stud!
    let clamp_nose_x = 0.5 * lx - pkt_margin - 6.0;
    let clamp_y = world.rng.f64_step("fixture_clamp_y_mm", -6.0, 6.0, 2.0);
    let mut clamp = FixtureBody::default_toe_clamp(
        "fix_toe_clamp",
        "Overlapping Toe Clamp",
        DVec2::new(clamp_nose_x, clamp_y),
        0.0,
    );
    if let FixtureKind::ToeClamp {
        z_reference,
        z_offset,
        strap_length,
        strap_width,
        strap_height,
        nose_overhang,
        stud_diameter,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *z_reference = FixtureZRef::StockTop;
        *z_offset = ParamLength::from_mm(0.0);
        *strap_length = ParamLength::from_mm(28.0);
        *strap_width = ParamLength::from_mm(12.0);
        *strap_height = ParamLength::from_mm(8.0);
        *nose_overhang = ParamLength::from_mm(4.0);
        *stud_diameter = ParamLength::from_mm(8.0);
        *stud_height_above_strap = ParamLength::from_mm(12.0);
    }
    setup.fixtures.push(clamp);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_pocketed_plate.step", step.into_bytes());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.adaptive_fixture = Some(AdaptiveFixtureState {
        fixture_id: "fix_toe_clamp".to_string(),
        clearance_margin_mm: 0.0,
        resolved_fixtures: Vec::new(),
        expected_fixture_clearance_z_wcs: 0.0,
        tool_radius_mm: 0.0,
    });
    Ok(())
}

fn given_adaptive_2d_with_fixture_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let margin = world
        .rng
        .f64_step("fixture_clearance_margin_mm", 1.5, 3.5, 0.5);
    let tool_d = world.rng.f64_step("adaptive_tool_dia_mm", 4.0, 6.0, 1.0);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let tool = make_flat_endmill("bdd_adaptive_flat", 1, tool_d);
    project.ensure_tool_embedded(&tool);

    // Find the recessed pocket floor planar face (+Z normal, below max.z)
    let pocket_floor_face = cad_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && origin_mm.z < cad_doc.aabb_mm.max.z - 1.0 && origin_mm.z > cad_doc.aabb_mm.min.z + 1.0
            )
        })
        .ok_or_else(|| {
            StepError::Execution("could not locate pocket floor face in STEP model".to_string())
        })?
        .id;
    let binding = cad_doc
        .bind_face(pocket_floor_face)
        .ok_or_else(|| StepError::Execution("failed to bind pocket floor face".to_string()))?;

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    for fix in &mut setup.fixtures {
        fix.clearance_margin = ParamLength::from_mm(margin);
    }

    let mut op = Operation::new(
        "op_adaptive_2d",
        "2D Adaptive Pocket",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections
        .push(GeometrySelectionItem::PlanarFace { binding });
    op.avoid.avoid_all_fixtures = true;
    op.avoid.radial_clearance = ParamLength::from_mm(margin);
    op.avoid.axial_clearance = ParamLength::from_mm(margin);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        let adaptive = AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(tool_d * 0.30),
            ..Default::default()
        };
        p.strategy = PocketStrategyKind::Adaptive(adaptive);
    }

    setup.operations.push(op);

    if let Some(af) = world.adaptive_fixture.as_mut() {
        af.clearance_margin_mm = margin;
        af.tool_radius_mm = 0.5 * tool_d;
    }
    Ok(())
}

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

fn closed_polygon_polyline(pts: &[DVec2]) -> ArcPolyline2D {
    let mut segments = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let start = pts[i];
        let end = pts[(i + 1) % pts.len()];
        segments.push(ArcSegment2D::Line { start, end });
    }
    ArcPolyline2D {
        segments,
        closed: true,
    }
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
    let af = world
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("adaptive_fixture".to_string()))?;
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
        .adaptive_fixture
        .as_ref()
        .ok_or_else(|| StepError::MissingState("adaptive_fixture".to_string()))?;
    let tp = active_first_toolpath(world)?;
    verify_rapids_above_fixture_clearance_height(
        &tp,
        &af.resolved_fixtures,
        af.tool_radius_mm,
        af.clearance_margin_mm,
    )
}

// ── Scenario 5: Outer Contour Holding Tabs ───────────────────────────────────────────────────────

fn given_setup_with_outer_contour_triangular_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("tabs_part_x_mm", 56.0, 68.0, 2.0);
    let ly = world.rng.f64_step("tabs_part_y_mm", 38.0, 48.0, 2.0);
    let lz = world.rng.f64_step("tabs_part_z_mm", 8.0, 14.0, 1.0);
    let tab_count = world.rng.u32_range("tabs_count", 3, 4);
    let tab_width = world.rng.f64_step("tabs_width_mm", 5.0, 8.0, 0.5);
    let tab_height = world
        .rng
        .f64_step("tabs_height_mm", 1.5, (lz * 0.35).max(2.0), 0.5);
    let ramp_angle = world.rng.f64_step("tabs_ramp_angle_deg", 20.0, 40.0, 5.0);
    let tool_d = world.rng.f64_step("tabs_tool_dia_mm", 3.0, 6.0, 1.0);

    let step =
        build_parametric_plate_step("bdd_tabs_part.step", [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_tabs_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load tabs part STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    // Find bottom planar face's outer loop (bottom face has normal -Z -> loop winds CW from +Z,
    // so LeftClimb offsets OUTSIDE the part cleanly!).
    let bottom_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| {
            StepError::Execution("could not find bottom planar face for contour tabs".to_string())
        })?;
    let outer_loop_id = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom planar face has no outer_loop".to_string()))?;
    let loop_binding = doc
        .bind_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind outer contour loop".to_string()))?;

    let mut project = ProjectDocument::new("Outer Contour Holding Tabs Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_tabs_part.step", &sha));
    world.set_primary_model_bytes("bdd_tabs_part.step", step.into_bytes());
    let tool = make_flat_endmill("bdd_tabs_flat", 1, tool_d);
    project.ensure_tool_embedded(&tool);

    let xy_margin = tool_d + 4.0;
    let mut setup = Setup::new("setup_1", "Setup 1 — Contour Tabs", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve contour tabs setup: {e}")))?;
    let part_bottom_z_wcs = resolved.model_aabb_wcs.min.z;

    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;

    // Place generated triangular holding tabs at well-separated straight-edge positions strictly
    // away from corners and the longest-edge contour seam midpoint `(0, ±half_y)`.
    let candidate_xy: Vec<DVec2> = vec![
        DVec2::new(-half_x, world.rng.f64_step("tab_0_y_mm", -5.0, 5.0, 1.0)),
        DVec2::new(half_x, world.rng.f64_step("tab_1_y_mm", -5.0, 5.0, 1.0)),
        DVec2::new(world.rng.f64_step("tab_2_x_mm", -16.0, -11.0, 1.0), half_y),
        DVec2::new(world.rng.f64_step("tab_3_x_mm", 11.0, 16.0, 1.0), -half_y),
    ];

    let sel_items = vec![GeometrySelectionItem::ClosedLoop {
        binding: loop_binding.clone(),
        reverse: false,
        side_flip: false,
    }];
    let extracted =
        chip_cam::extract_selection_features_with_sketches(&doc, &[], &resolved, &sel_items)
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

    let mut op = Operation::new(
        "op_contour_tabs",
        "Outer Profile + Tabs",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections = sel_items;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm((lz * 0.4).max(2.5));
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.roughing_passes = 1;
        p.finish_passes = 0;
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Manual;
        p.tabs.manual_anchors = manual_anchors;
        p.tabs.profile = TabProfileKind::Triangular {
            ramp_angle_deg: ramp_angle,
        };
        p.tabs.width = ParamLength::from_mm(tab_width);
        p.tabs.height = ParamLength::from_mm(tab_height);
    }
    setup.operations.push(op);
    let outer_contour_wcs = closed_polygon_polyline(&[
        DVec2::new(-half_x, -half_y),
        DVec2::new(half_x, -half_y),
        DVec2::new(half_x, half_y),
        DVec2::new(-half_x, half_y),
    ]);

    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.holding_tabs = Some(HoldingTabsState {
        part_height_mm: lz,
        tab_count,
        tab_width_mm: tab_width,
        tab_height_mm: tab_height,
        ramp_angle_deg: ramp_angle,
        part_bottom_z_wcs,
        outer_contour_wcs,
    });
    Ok(())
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
    let st = world
        .holding_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("holding_tabs".to_string()))?;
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
    let tab_top_z = st.part_bottom_z_wcs + st.tab_height_mm;
    verify_toolpath_ramps_over_tabs(&tp, st.tab_count, tab_top_z, tool_r)
}

fn given_setup_with_rough_and_finish_contour_triangular_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    given_setup_with_outer_contour_triangular_tabs(world)?;
    let rough_passes = world.rng.u32_range("tabs_roughing_passes", 1, 2);
    let rough_stepover = world
        .rng
        .f64_step("tabs_roughing_stepover_mm", 1.0, 1.6, 0.2);
    let finish_stepover = world.rng.f64_step("tabs_finish_stepover_mm", 0.2, 0.4, 0.1);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op = project
        .setups
        .get_mut(world.active_setup_idx)
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("contour operation".to_string()))?;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.roughing_passes = rough_passes;
        p.roughing_stepover = ParamLength::from_mm(rough_stepover);
        p.finish_passes = 1;
        p.finish_stepover = ParamLength::from_mm(finish_stepover);
    }
    Ok(())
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

fn given_setup_with_automatic_tabs_near_perimeter_start(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Aspect ratio `ly / lx ≈ 0.70` with 5 automatic tabs places one automatic tab within ~1 mm
    // of the shifted longest-edge perimeter start point (`s = 0`).
    let lx = world.rng.f64_step("auto_tabs_part_x_mm", 56.0, 68.0, 4.0);
    let ly = ((lx * 0.7).round() / 2.0).round() * 2.0;
    world
        .rng
        .record_param("auto_tabs_part_y_mm", format!("{ly:.4}"));
    let lz = world.rng.f64_step("auto_tabs_part_z_mm", 8.0, 12.0, 2.0);
    let tab_count = 5u32;
    world.rng.record_param("auto_tabs_count", "5");
    let tab_width = world.rng.f64_step("auto_tabs_width_mm", 5.5, 7.5, 0.5);
    let tab_height = world.rng.f64_step("auto_tabs_height_mm", 1.5, 2.5, 0.5);
    let ramp_angle = world
        .rng
        .f64_step("auto_tabs_ramp_angle_deg", 25.0, 40.0, 5.0);
    let tool_d = world.rng.f64_step("auto_tabs_tool_dia_mm", 3.0, 5.0, 1.0);

    let step = build_parametric_plate_step(
        "bdd_auto_tabs_part.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_auto_tabs_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load auto-tabs part STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());

    let bottom_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z < -0.99 && origin_mm.z.abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("missing bottom planar face".to_string()))?;
    let outer_loop_id = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face missing outer_loop".to_string()))?;
    let loop_binding = doc
        .bind_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("failed to bind outer contour loop".to_string()))?;

    let mut project = ProjectDocument::new("Automatic Tabs Seam Alignment Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_auto_tabs_part.step", &sha));
    world.set_primary_model_bytes("bdd_auto_tabs_part.step", step.into_bytes());
    let tool = make_flat_endmill("bdd_auto_tabs_flat", 1, tool_d);
    project.ensure_tool_embedded(&tool);

    let xy_margin = tool_d + 4.0;
    let mut setup = Setup::new("setup_1", "Setup 1 — Auto Tabs", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(xy_margin),
        side_neg_x: ParamLength::from_mm(xy_margin),
        side_pos_y: ParamLength::from_mm(xy_margin),
        side_neg_y: ParamLength::from_mm(xy_margin),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    let mut op = Operation::new(
        "op_auto_tabs",
        "Outer Profile Auto Tabs",
        OperationKind::Contour2D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.selections.push(GeometrySelectionItem::ClosedLoop {
        binding: loop_binding,
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.roughing_passes = 1;
        p.finish_passes = 0;
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Automatic {
            count: tab_count,
            by_spacing: false,
            target_spacing: ParamLength::from_mm(50.0),
        };
        p.tabs.profile = TabProfileKind::Triangular {
            ramp_angle_deg: ramp_angle,
        };
        p.tabs.width = ParamLength::from_mm(tab_width);
        p.tabs.height = ParamLength::from_mm(tab_height);
    }
    let mut op_multi = op.clone();
    op_multi.id = "op_auto_tabs_multi".to_string();
    op_multi.name = "Outer Profile Auto Tabs (Multi-Depth)".to_string();
    op_multi.passes.multiple_depths = true;
    op_multi.passes.max_stepdown = ParamLength::from_mm((tab_height * 0.45).max(0.5));

    setup.operations.push(op);
    setup.operations.push(op_multi);

    let resolved = setup
        .resolve_immutable(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve auto-tabs setup: {e}")))?;
    let part_bottom_z_wcs = resolved.model_aabb_wcs.min.z;

    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let outer_contour_wcs = closed_polygon_polyline(&[
        DVec2::new(-half_x, -half_y),
        DVec2::new(half_x, -half_y),
        DVec2::new(half_x, half_y),
        DVec2::new(-half_x, half_y),
    ]);
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.holding_tabs = Some(HoldingTabsState {
        part_height_mm: lz,
        tab_count,
        tab_width_mm: tab_width,
        tab_height_mm: tab_height,
        ramp_angle_deg: ramp_angle,
        part_bottom_z_wcs,
        outer_contour_wcs,
    });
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
    let st = world
        .holding_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("holding_tabs".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project
        .setups
        .get(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    let tab_top_z = st.part_bottom_z_wcs + st.tab_height_mm;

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

        if tp.tab_markers_wcs.len() != st.tab_count as usize {
            return Err(StepError::Assertion(format!(
                "op '{}' expected {} holding tab markers, got {}",
                op.name,
                st.tab_count,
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

// ── Scenario 6: 3D Ball-Nose Surface Finishing Gouge Accuracy ────────────────────────────────────

/// Builds a closed watertight binary STL buffer for a smooth sculpted cosine dome `[0..lx] x [0..ly]`
/// rising from `z_base` to `z_base + amp`.
fn build_curved_dome_stl(lx: f64, ly: f64, base_h: f64, amp: f64, grid_n: usize) -> Vec<u8> {
    let half_x = 0.5 * lx;
    let half_y = 0.5 * ly;
    let dx = lx / grid_n as f64;
    let dy = ly / grid_n as f64;
    let top_z = |x: f64, y: f64| -> f64 {
        let nx = (x / half_x).clamp(-1.0, 1.0);
        let ny = (y / half_y).clamp(-1.0, 1.0);
        let cx = 0.5 * (1.0 + (std::f64::consts::PI * nx).cos());
        let cy = 0.5 * (1.0 + (std::f64::consts::PI * ny).cos());
        base_h + amp * cx * cy
    };

    let mut tris: Vec<[DVec3; 3]> = Vec::new();
    for iy in 0..grid_n {
        let y0 = -half_y + iy as f64 * dy;
        let y1 = y0 + dy;
        for ix in 0..grid_n {
            let x0 = -half_x + ix as f64 * dx;
            let x1 = x0 + dx;
            let p00 = DVec3::new(x0, y0, top_z(x0, y0));
            let p10 = DVec3::new(x1, y0, top_z(x1, y0));
            let p11 = DVec3::new(x1, y1, top_z(x1, y1));
            let p01 = DVec3::new(x0, y1, top_z(x0, y1));
            tris.push([p00, p10, p11]);
            tris.push([p00, p11, p01]);
        }
    }

    // Bottom face (Z = 0, outward -Z)
    let b00 = DVec3::new(-half_x, -half_y, 0.0);
    let b10 = DVec3::new(half_x, -half_y, 0.0);
    let b11 = DVec3::new(half_x, half_y, 0.0);
    let b01 = DVec3::new(-half_x, half_y, 0.0);
    tris.push([b00, b11, b10]);
    tris.push([b00, b01, b11]);

    // 4 vertical perimeter walls
    for i in 0..grid_n {
        let x0 = -half_x + i as f64 * dx;
        let x1 = x0 + dx;
        // Front (y = -half_y)
        tris.push([
            DVec3::new(x0, -half_y, 0.0),
            DVec3::new(x1, -half_y, 0.0),
            DVec3::new(x1, -half_y, top_z(x1, -half_y)),
        ]);
        tris.push([
            DVec3::new(x0, -half_y, 0.0),
            DVec3::new(x1, -half_y, top_z(x1, -half_y)),
            DVec3::new(x0, -half_y, top_z(x0, -half_y)),
        ]);
        // Back (y = +half_y)
        tris.push([
            DVec3::new(x1, half_y, 0.0),
            DVec3::new(x0, half_y, 0.0),
            DVec3::new(x0, half_y, top_z(x0, half_y)),
        ]);
        tris.push([
            DVec3::new(x1, half_y, 0.0),
            DVec3::new(x0, half_y, top_z(x0, half_y)),
            DVec3::new(x1, half_y, top_z(x1, half_y)),
        ]);

        let y0 = -half_y + i as f64 * dy;
        let y1 = y0 + dy;
        // Left (x = -half_x)
        tris.push([
            DVec3::new(-half_x, y1, 0.0),
            DVec3::new(-half_x, y0, 0.0),
            DVec3::new(-half_x, y0, top_z(-half_x, y0)),
        ]);
        tris.push([
            DVec3::new(-half_x, y1, 0.0),
            DVec3::new(-half_x, y0, top_z(-half_x, y0)),
            DVec3::new(-half_x, y1, top_z(-half_x, y1)),
        ]);
        // Right (x = +half_x)
        tris.push([
            DVec3::new(half_x, y0, 0.0),
            DVec3::new(half_x, y1, 0.0),
            DVec3::new(half_x, y1, top_z(half_x, y1)),
        ]);
        tris.push([
            DVec3::new(half_x, y0, 0.0),
            DVec3::new(half_x, y1, top_z(half_x, y1)),
            DVec3::new(half_x, y0, top_z(half_x, y0)),
        ]);
    }

    let mut out = Vec::with_capacity(84 + tris.len() * 50);
    out.extend_from_slice(&[0u8; 80]);
    out.extend_from_slice(&(tris.len() as u32).to_le_bytes());
    for &[a, b, c] in &tris {
        let n = (b - a).cross(c - a).normalize_or_zero();
        for v in [n, a, b, c] {
            out.extend_from_slice(&(v.x as f32).to_le_bytes());
            out.extend_from_slice(&(v.y as f32).to_le_bytes());
            out.extend_from_slice(&(v.z as f32).to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out
}

fn given_setup_with_curved_3d_surface(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("dome_x_mm", 44.0, 60.0, 4.0);
    let ly = world.rng.f64_step("dome_y_mm", 44.0, 60.0, 4.0);
    let base_h = world.rng.f64_step("dome_base_h_mm", 5.0, 8.0, 1.0);
    let amp = world.rng.f64_step("dome_amp_mm", 6.0, 10.0, 1.0);

    let stl_bytes = build_curved_dome_stl(lx, ly, base_h, amp, 28);
    let doc = load_mesh_cad_document(
        "bdd_curved_dome.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load curved dome STL: {e}")))?;
    let sha = compute_sha256_hex(&stl_bytes);

    let mut project = ProjectDocument::new("3D Ball-Nose Finishing Project");
    project
        .models
        .push(ModelEntry::new("model_1", "bdd_curved_dome.stl", &sha));

    let mut setup = Setup::new("setup_1", "Setup 1 — 3D Finishing", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(base_h + amp),
        round_increment_mm: None,
    };
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("bdd_curved_dome.stl", stl_bytes);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    Ok(())
}

fn given_ball_nose_3d_finishing_op(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_d = world.rng.f64_step("ball_nose_diameter_mm", 3.0, 6.0, 1.0);
    let gouge_tol = world.rng.f64_step("gouge_tolerance_mm", 0.03, 0.06, 0.01);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let ball = make_ball_endmill("bdd_ball_finish", 1, ball_d);
    project.ensure_tool_embedded(&ball);

    let mut op = Operation::new(
        "op_3d_finish",
        "3D Ball-Nose Parallel Finish",
        OperationKind::Parallel3D,
    );
    op.tool_id = Some(ball.id.clone());
    op.preset_id = ball.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm((ball_d * 0.20).clamp(0.5, 1.2));
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations.push(op);

    world.finishing_3d = Some(Finishing3dState {
        ball_diameter_mm: ball_d,
        gouge_tolerance_mm: gouge_tol,
    });
    Ok(())
}

// ── Scenario 7: V-Carve Acute Corner Depth Ramping ───────────────────────────────────────────────

fn given_setup_with_flat_stock_and_acute_vector_contour(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Generate an isosceles triangle with all 3 interior angles strictly acute (`< 80°`):
    // base in [20..30], height in [20..30] (ratio h/base in [0.8..1.25] -> all angles in [43°, 74°]!).
    let base = world
        .rng
        .f64_step("vcarve_triangle_base_mm", 20.0, 28.0, 2.0);
    let height = world
        .rng
        .f64_step("vcarve_triangle_height_mm", base * 0.85, base * 1.15, 1.0);
    let stock_thick = world
        .rng
        .f64_step("vcarve_stock_thickness_mm", 18.0, 26.0, 2.0);

    // Centered CCW triangle vertices
    let v0 = DVec2::new(-0.5 * base, -height / 3.0);
    let v1 = DVec2::new(0.5 * base, -height / 3.0);
    let v2 = DVec2::new(0.0, 2.0 * height / 3.0);
    let contour = closed_polygon_polyline(&[v0, v1, v2]);

    let mut sk = SketchLayer::new("sk_vcarve", "Acute Vector Artwork", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_acute_tri".to_string(),
        name: "Acute Triangle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(contour.clone()),
    });
    sk.rebuild_regions(None);
    if sk.regions.is_empty() {
        return Err(StepError::Execution(
            "acute triangle sketch produced zero closed regions".to_string(),
        ));
    }

    let mut project = ProjectDocument::new("V-Carve Corner Ramping Project");
    project.sketches.push(sk);

    let mut setup = Setup::new("setup_1", "Setup 1 — V-Carve", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm((base * 2.4).max(80.0)),
        depth_y: ParamLength::from_mm((height * 2.4).max(80.0)),
        height_z: ParamLength::from_mm(stock_thick),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    project.setups = vec![setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.vcarve = Some(VCarveState {
        stock_thickness_mm: stock_thick,
        vbit_angle_deg: 0.0,
        vbit_tip_diameter_mm: 0.1,
        vbit_outer_diameter_mm: 0.0,
        top_z_wcs: 0.0,
        contour_wcs: contour,
        acute_corners_xy: vec![v0, v1, v2],
    });
    Ok(())
}

fn given_vcarve_operation_with_vbit(world: &mut BddWorld) -> Result<(), StepError> {
    let angle_deg = world
        .rng
        .pick("vbit_included_angle_deg", &[60.0_f64, 75.0_f64, 90.0_f64])
        .copied()
        .unwrap_or(60.0);
    // Wide enough V-bit so cone reaches full inscribed depth cleanly without flat-clamping
    let outer_dia = world.rng.f64_step("vbit_outer_dia_mm", 22.0, 28.0, 2.0);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let vbit = make_vbit_tool("bdd_vbit", 1, outer_dia, angle_deg);
    project.ensure_tool_embedded(&vbit);

    let region_id = project
        .sketches
        .first()
        .and_then(|sk| sk.regions.first())
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::MissingState("vcarve sketch region".to_string()))?;

    let mut op = Operation::new("op_vcarve", "Acute Corner V-Carve", OperationKind::VCarve);
    op.tool_id = Some(vbit.id.clone());
    op.preset_id = vbit.presets.first().map(|p| p.id.clone());
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: "sk_vcarve".to_string(),
        region_id,
    });
    if let StrategyParams::VCarve(vp) = op.strategy_mut() {
        vp.flat_depth = None;
    }

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations.push(op);

    if let Some(vc) = world.vcarve.as_mut() {
        vc.vbit_angle_deg = angle_deg;
        vc.vbit_outer_diameter_mm = outer_dia;
        vc.vbit_tip_diameter_mm = 0.1;
    }
    Ok(())
}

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
    let vc = world
        .vcarve
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve".to_string()))?;
    let tp = active_first_toolpath(world)?;

    let tan_half = (0.5 * vc.vbit_angle_deg.to_radians()).tan();
    let r_tip = 0.5 * vc.vbit_tip_diameter_mm;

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
    if deepest_z >= vc.top_z_wcs - 0.5 {
        return Err(StepError::Assertion(format!(
            "V-Carve did not carve below stock top (deepest_z={deepest_z:.3} mm)"
        )));
    }
    if vc.top_z_wcs - deepest_z >= vc.stock_thickness_mm {
        return Err(StepError::Assertion(format!(
            "V-Carve depth {:.3} mm exceeded stock thickness {:.3} mm",
            vc.top_z_wcs - deepest_z,
            vc.stock_thickness_mm
        )));
    }

    // 2. For every acute corner vertex, verify there is a cutting endpoint reaching the corner near Z = top_z
    //    AND cutting segments climbing upward into that corner match `depth = (dist_to_wall - r_tip) / tan(angle/2)`.
    for (idx, &corner) in vc.acute_corners_xy.iter().enumerate() {
        let reached_corner = cut_segs.iter().any(|s| {
            let endpoints = [s.start_wcs, s.end_wcs];
            endpoints.iter().any(|pt| {
                DVec2::new(pt.x, pt.y).distance(corner) <= 0.35
                    && (vc.top_z_wcs - pt.z).abs() <= 0.35
            })
        });
        if !reached_corner {
            return Err(StepError::Assertion(format!(
                "V-Carve toolpath did not ramp upward to acute corner #{idx} ({:.2}, {:.2}) at Z={:.2}",
                corner.x, corner.y, vc.top_z_wcs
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
            // Any sloped segment within 8 mm of the corner climbing toward/from it
            if (d0 < 8.0 || d1 < 8.0) && dz > 0.15 {
                let mid = seg.sample_point(0.5);
                let dist_wall =
                    distance_to_polygon_boundary(DVec2::new(mid.x, mid.y), &vc.acute_corners_xy);
                let expected_depth = ((dist_wall - r_tip).max(0.0)) / tan_half;
                let actual_depth = (vc.top_z_wcs - mid.z).max(0.0);
                if (actual_depth - expected_depth).abs() <= 0.25 {
                    verified_angle_match = true;
                    break;
                }
            }
        }
        if !verified_angle_match {
            return Err(StepError::Assertion(format!(
                "V-Carve ramp into acute corner #{idx} ({:.2}, {:.2}) did not match generated V-bit angle {:.1}°",
                corner.x, corner.y, vc.vbit_angle_deg
            )));
        }
    }

    Ok(())
}

fn then_vcarve_groove_stays_inside_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let vc = world
        .vcarve
        .as_ref()
        .ok_or_else(|| StepError::MissingState("vcarve".to_string()))?;
    let tp = active_first_toolpath(world)?;

    let tan_half = (0.5 * vc.vbit_angle_deg.to_radians()).tan();
    let r_tip = 0.5 * vc.vbit_tip_diameter_mm;
    let boundary_tol = 0.15;

    for (seg_idx, seg) in tp.segments_wcs.iter().enumerate() {
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            continue;
        }
        let len = seg.length_mm();
        let steps = ((len / 0.5).ceil() as usize).clamp(2, 32);
        for k in 0..=steps {
            let p = seg.sample_point(k as f64 / steps as f64);
            let depth = vc.top_z_wcs - p.z;
            if depth <= 1e-3 {
                continue;
            }
            let p_xy = DVec2::new(p.x, p.y);
            let inside = point_in_triangle_2d(
                p_xy,
                vc.acute_corners_xy[0],
                vc.acute_corners_xy[1],
                vc.acute_corners_xy[2],
            );
            let dist_wall = distance_to_polygon_boundary(p_xy, &vc.acute_corners_xy);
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
