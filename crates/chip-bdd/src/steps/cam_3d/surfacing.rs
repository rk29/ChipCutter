//! BDD steps for 3-axis surfacing machining boundaries, rest finishing,
//! and overhang roof protection (`surface_3d_and_overhangs.feature`).

use std::sync::atomic::AtomicBool;

use chip_cad::{CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, GeneratedToolpath, GeometrySelectionItem, HeightReference, HeightSpec,
    MachiningBoundaryMode, MotionRole, Operation, OperationKind, ParallelCutDirection,
    RestMachiningMode, SegmentMotion3D, Setup, StockConfig, StrategyParams, ToolContainmentMode,
    WcsOriginMode, WorkOffsetSlot, generate_operation_toolpath_with_rest,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, ParamLength};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        ball_endmill, cached_toolpath, cutting_path_length_mm, flat_endmill,
        is_cut_or_finish_motion, project_with_model, rect_ccw_centered,
    },
    world::BddWorld,
};

use super::{
    geometry::{build_bossed_plate_stl, build_extruded_xz_profile_step},
    state::{OverhangProtectionState, SurfaceBoundaryRestState},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 1: surface_3d_and_overhangs.feature
    reg.given(
        "a setup with a curved 3D part containing a raised boss and a selected machining boundary inside the part",
        given_setup_with_bossed_3d_part_and_boundary,
    );
    reg.given(
        "a 3-axis roughing operation followed by a smaller ball-nose 3-axis finishing operation with rest machining inside that machining boundary",
        given_3axis_roughing_and_rest_finishing_ops,
    );
    reg.then(
        "both the 3-axis roughing and finishing cutting passes stay strictly within the configured machining boundary",
        then_3axis_ops_stay_within_machining_boundary,
    );
    reg.then(
        "the rest-machined 3-axis finishing pass focuses on remaining stock around the boss and skips already cleared flat areas",
        then_rest_3axis_finishing_focuses_on_boss_and_skips_flats,
    );

    reg.given(
        "a setup with a 3D part featuring an overhanging roof above a lower floor",
        given_setup_with_overhanging_roof_3d_part,
    );
    reg.given(
        "a 3-axis finishing operation covering both the overhanging roof and the lower floor",
        given_3axis_finishing_over_roof_and_floor,
    );
    reg.then(
        "no 3-axis finishing cutting pass plunges vertically through the overhanging roof or dives steeply off the overhang cliff",
        then_no_vertical_plunge_through_overhang_roof,
    );
}

// ── Scenario 1: 3-Axis Roughing/Finishing Boundaries & Rest Machining ────────────────────────────

fn given_setup_with_bossed_3d_part_and_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("s1_part_x_mm", 60.0, 76.0, 4.0);
    let ly = world.rng.f64_step("s1_part_y_mm", 56.0, 72.0, 4.0);
    let base_h = world.rng.f64_step("s1_base_h_mm", 5.0, 8.0, 1.0);
    let boss_h = world.rng.f64_step("s1_boss_h_mm", 6.0, 9.0, 1.0);
    let boss_r = world.rng.f64_step("s1_boss_r_mm", 7.0, 10.0, 1.0);
    let margin = world.rng.f64_step("s1_boundary_inset_mm", 6.0, 9.0, 1.0);

    let bx = (0.5 * lx - margin).max(boss_r + 12.0);
    let by = (0.5 * ly - margin).max(boss_r + 12.0);
    world
        .rng
        .record_param("s1_boundary_half_x_mm", format!("{bx:.4}"));
    world
        .rng
        .record_param("s1_boundary_half_y_mm", format!("{by:.4}"));

    let stl_bytes = build_bossed_plate_stl(lx, ly, base_h, boss_r, boss_h, 36);
    let cad_doc = load_mesh_cad_document(
        "bdd_bossed_part.stl",
        &stl_bytes,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load bossed STL: {e}")))?;

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — 3D Boundary & Rest",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(base_h + boss_h + 1.0),
        round_increment_mm: None,
    };

    // Closed rectangular machining boundary sketch centered in WCS XY
    let sketch_id = "sk_machining_boundary".to_string();
    let entity_id = "ent_boundary_rect".to_string();
    let mut sk = SketchLayer::new(&sketch_id, "Machining Boundary", &setup.id);
    sk.entities.push(SketchEntityEntry {
        id: entity_id.clone(),
        name: "Boundary Rectangle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, 2.0 * bx, 2.0 * by)),
    });
    sk.rebuild_regions(None);

    let mut project = project_with_model(
        world,
        "3D Boundary & Rest Machining Project",
        "bdd_bossed_part.stl",
        &stl_bytes,
        setup,
    );
    project.sketches.push(sk);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.surface_boundary_rest = Some(SurfaceBoundaryRestState {
        boundary_half_x_mm: bx,
        boundary_half_y_mm: by,
        boss_radius_mm: boss_r,
        rough_tool_d_mm: 0.0,
        finish_tool_d_mm: 0.0,
        sketch_id,
        sketch_entity_id: entity_id,
    });
    Ok(())
}

fn given_3axis_roughing_and_rest_finishing_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let rough_d = world.rng.f64_step("s1_rough_tool_d_mm", 8.0, 10.0, 2.0);
    let finish_d = world.rng.f64_step("s1_finish_tool_d_mm", 3.0, 4.0, 1.0);
    let radial_stl = world.rng.f64_step("s1_rough_radial_stl_mm", 0.3, 0.5, 0.1);
    let axial_stl = world.rng.f64_step("s1_rough_axial_stl_mm", 0.3, 0.5, 0.1);

    let (sketch_id, entity_id) = {
        let st = world
            .cam_3d
            .surface_boundary_rest
            .as_mut()
            .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
        st.rough_tool_d_mm = rough_d;
        st.finish_tool_d_mm = finish_d;
        (st.sketch_id.clone(), st.sketch_entity_id.clone())
    };

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let rough_tool = flat_endmill("bdd_s1_rough", 1, rough_d)
        .flute_length(20.0)
        .build();
    let finish_tool = ball_endmill("bdd_s1_finish", 2, finish_d)
        .flute_length(18.0)
        .build();
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&finish_tool);

    let boundary_sel = GeometrySelectionItem::SketchEntity {
        sketch_id,
        entity_id,
        reverse: false,
        side_flip: false,
    };

    // Op 0: Adaptive3D roughing inside the selected boundary
    let mut op_rough = Operation::new(
        "op_s1_rough",
        "3D Adaptive Rough",
        OperationKind::Adaptive3D,
    );
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    op_rough.selections = vec![boundary_sel.clone()];
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Adaptive3D(p) = op_rough.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(3.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
    }

    // Op 1: Parallel3D finishing with Rest Machining from preceding roughing inside the same boundary
    let mut op_finish = Operation::new(
        "op_s1_finish_rest",
        "3D Parallel Rest Finish",
        OperationKind::Parallel3D,
    );
    op_finish.tool_id = Some(finish_tool.id.clone());
    op_finish.preset_id = finish_tool.presets.first().map(|p| p.id.clone());
    op_finish.selections = vec![boundary_sel];
    op_finish.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_finish.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_finish.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op_finish.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: vec![op_rough.id.clone()],
    };
    if let StrategyParams::Parallel3D(p) = op_finish.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.stepover = ParamLength::from_mm(0.35 * finish_d);
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    let setup = project
        .setups
        .get_mut(world.active_setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
    setup.operations = vec![op_rough, op_finish];
    Ok(())
}

/// Verifies every cutting move in `tp` stays inside `[-hx + tool_r, +hx - tool_r] x [-hy + tool_r, +hy - tool_r]`
/// within `tol_mm`. Exposed publicly for negative unit testing.
pub fn verify_toolpath_inside_rect_boundary(
    tp: &GeneratedToolpath,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
    tool_radius_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    let lim_x = boundary_half_x_mm - tool_radius_mm + tol_mm;
    let lim_y = boundary_half_y_mm - tool_radius_mm + tol_mm;
    let mut cut_count = 0usize;
    for seg in &tp.segments_wcs {
        if !is_cut_or_finish_motion(seg) {
            continue;
        }
        cut_count += 1;
        for pt in [seg.start_wcs, seg.end_wcs] {
            if pt.x.abs() > lim_x || pt.y.abs() > lim_y {
                return Err(StepError::Assertion(format!(
                    "cutting move point ({:.3}, {:.3}) exceeds configured machining boundary inset limit (±{lim_x:.3}, ±{lim_y:.3})",
                    pt.x, pt.y
                )));
            }
        }
    }
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "expected non-empty cutting passes inside machining boundary".to_string(),
        ));
    }
    Ok(())
}

/// Verifies that rest-machined 3D finishing produces non-empty cuts near the boss crease while
/// removing strictly less cutting path length than a full non-rest baseline and avoiding outer flat corners.
/// Exposed publicly for negative unit testing.
pub fn verify_rest_finishing_focuses_on_boss_and_skips_flats(
    tp_rest: &GeneratedToolpath,
    tp_full_baseline: &GeneratedToolpath,
    boss_radius_mm: f64,
    rough_tool_d_mm: f64,
    boundary_half_x_mm: f64,
    boundary_half_y_mm: f64,
) -> Result<(), StepError> {
    let rest_len = cutting_path_length_mm(tp_rest);
    let full_len = cutting_path_length_mm(tp_full_baseline);
    if rest_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing pass emitted negligible cutting length ({rest_len:.3} mm)"
        )));
    }
    if full_len <= 1.0 {
        return Err(StepError::Assertion(
            "full non-rest baseline finishing toolpath has negligible cutting length".to_string(),
        ));
    }
    if rest_len >= 0.85 * full_len {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing cut length ({rest_len:.2} mm) did not substantially skip cleared flats compared to full finishing ({full_len:.2} mm)"
        )));
    }

    // Verify cutting passes actually engage the boss crease vicinity and skip the far flat outer margin
    let crease_outer_r = boss_radius_mm + 0.75 * rough_tool_d_mm + 2.0;
    let mut near_boss_pts = 0usize;
    let mut far_flat_pts = 0usize;
    let far_thresh_r = (boss_radius_mm + rough_tool_d_mm + 4.5)
        .min(boundary_half_x_mm.min(boundary_half_y_mm) - 1.0);

    for seg in &tp_rest.segments_wcs {
        if !matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        ) {
            continue;
        }
        let mid = seg.sample_point(0.5);
        let r = mid.x.hypot(mid.y);
        if r <= crease_outer_r {
            near_boss_pts += 1;
        }
        if r > far_thresh_r {
            far_flat_pts += 1;
        }
    }

    if near_boss_pts == 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted zero cutting passes near the boss crease (r <= {crease_outer_r:.2} mm)"
        )));
    }
    if far_flat_pts > 0 {
        return Err(StepError::Assertion(format!(
            "rest-machined 3D finishing emitted {far_flat_pts} cutting move(s) on already cleared outer flat area (r > {far_thresh_r:.2} mm)"
        )));
    }
    Ok(())
}

fn then_3axis_ops_stay_within_machining_boundary(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let tp_rough = cached_toolpath(world, world.active_setup_idx, 0, "3D roughing")?;
    let tp_finish = cached_toolpath(world, world.active_setup_idx, 1, "3D finishing")?;

    verify_toolpath_inside_rect_boundary(
        &tp_rough,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.rough_tool_d_mm,
        0.35,
    )?;
    verify_toolpath_inside_rect_boundary(
        &tp_finish,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
        0.5 * st.finish_tool_d_mm,
        0.35,
    )?;
    Ok(())
}

fn then_rest_3axis_finishing_focuses_on_boss_and_skips_flats(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .surface_boundary_rest
        .as_ref()
        .ok_or_else(|| StepError::MissingState("surface_boundary_rest".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let tp_rest = cached_toolpath(world, world.active_setup_idx, 1, "rest 3D finishing")?;

    // Build an identical non-rest baseline Parallel3D toolpath to quantify rest savings directly
    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve setup for baseline: {e}")))?;
    let mut full_op = setup.operations[1].clone();
    full_op.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let finish_tool_id = full_op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("finish tool_id".to_string()))?;
    let finish_tool = project
        .tool(finish_tool_id)
        .ok_or_else(|| StepError::MissingState("finish tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp_full = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &full_op,
        tool: finish_tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| StepError::Execution(format!("generate non-rest baseline: {e}")))?;

    verify_rest_finishing_focuses_on_boss_and_skips_flats(
        &tp_rest,
        &tp_full,
        st.boss_radius_mm,
        st.rough_tool_d_mm,
        st.boundary_half_x_mm,
        st.boundary_half_y_mm,
    )
}

// ── Scenario 2: 3-Axis Finishing Overhang Roof Protection ────────────────────────────────────────

fn given_setup_with_overhanging_roof_3d_part(world: &mut BddWorld) -> Result<(), StepError> {
    let base_half_x = world.rng.f64_step("s2_base_half_x_mm", 34.0, 42.0, 2.0);
    let roof_half_x = world.rng.f64_step("s2_roof_half_x_mm", 18.0, 24.0, 2.0);
    let overhang_wing = world.rng.f64_step("s2_overhang_wing_mm", 7.0, 10.0, 1.0);
    let stem_half_x = (roof_half_x - overhang_wing).max(6.0);
    let ly = world.rng.f64_step("s2_part_ly_mm", 28.0, 38.0, 2.0);
    let base_h = world.rng.f64_step("s2_base_h_mm", 4.0, 6.0, 1.0);
    let cavity_h = world.rng.f64_step("s2_cavity_h_mm", 7.0, 10.0, 1.0);
    let roof_t = world.rng.f64_step("s2_roof_t_mm", 4.0, 6.0, 1.0);

    let roof_bot_z = base_h + cavity_h;
    let roof_top_z = roof_bot_z + roof_t;

    // Extruded symmetric T-overhang above a wide exposed lower floor
    let profile = [
        (-base_half_x, 0.0),
        (base_half_x, 0.0),
        (base_half_x, base_h),
        (stem_half_x, base_h),
        (stem_half_x, roof_bot_z),
        (roof_half_x, roof_bot_z),
        (roof_half_x, roof_top_z),
        (-roof_half_x, roof_top_z),
        (-roof_half_x, roof_bot_z),
        (-stem_half_x, roof_bot_z),
        (-stem_half_x, base_h),
        (-base_half_x, base_h),
    ];
    let step_text = build_extruded_xz_profile_step(&profile, ly, "bdd_overhang_roof.step")?;
    let cad_doc = MonstertruckKernel
        .load_step_bytes(
            "bdd_overhang_roof.step",
            step_text.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load overhang roof STEP: {e}")))?;

    let mut setup = Setup::new(
        "setup_1",
        "Setup 1 — Overhang Finishing",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(2.0),
        side_neg_x: ParamLength::from_mm(2.0),
        side_pos_y: ParamLength::from_mm(2.0),
        side_neg_y: ParamLength::from_mm(2.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(roof_top_z + 0.5),
        round_increment_mm: None,
    };

    let resolved = setup
        .resolve_immutable(&cad_doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve overhang setup: {e}")))?;
    let z_shift = resolved.model_aabb_wcs.max.z - roof_top_z;

    let project = project_with_model(
        world,
        "3D Finishing Overhang Protection Project",
        "bdd_overhang_roof.step",
        step_text.as_bytes(),
        setup,
    );
    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.cad_revision = 1;
    world.active_setup_idx = 0;
    world.cam_3d.overhang_protection = Some(OverhangProtectionState {
        roof_half_x_mm: roof_half_x,
        stem_half_x_mm: stem_half_x,
        part_ly_mm: ly,
        base_top_z_wcs: base_h + z_shift,
        roof_bottom_z_wcs: roof_bot_z + z_shift,
        roof_top_z_wcs: roof_top_z + z_shift,
        finish_tool_d_mm: 0.0,
    });
    Ok(())
}

fn given_3axis_finishing_over_roof_and_floor(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_d = world.rng.f64_step("s2_ball_d_mm", 3.0, 5.0, 1.0);
    if let Some(st) = world.cam_3d.overhang_protection.as_mut() {
        st.finish_tool_d_mm = ball_d;
    }

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool = ball_endmill("bdd_s2_ball", 1, ball_d)
        .flute_length(20.0)
        .build();
    project.ensure_tool_embedded(&tool);

    let mut op = Operation::new(
        "op_s2_finish",
        "Parallel 3D Overhang Finish",
        OperationKind::Parallel3D,
    );
    op.tool_id = Some(tool.id.clone());
    op.preset_id = tool.presets.first().map(|p| p.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(0.55 * ball_d);
        // Pass along X so scanlines cross directly over the overhanging roof cliff onto the exposed lower floor
        p.pass_angle_deg = 0.0;
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    project.setups[world.active_setup_idx].operations = vec![op];
    Ok(())
}

/// Verifies that 3-axis finishing covers both the overhanging roof and exposed lower floor,
/// NEVER plunges through the overhanging roof footprint below `roof_top_z_wcs`, and NEVER dives
/// steeply (`> 70°` downward with drop > `max_drop_mm`) on a `FinishCut` move off the overhang cliff.
/// Exposed publicly for negative unit testing.
pub fn verify_finishing_overhang_protection(
    tp: &GeneratedToolpath,
    st: &OverhangProtectionState,
) -> Result<(), StepError> {
    const TAN_70_DEG: f64 = 2.747_477_419_454_622;
    let tool_r = 0.5 * st.finish_tool_d_mm;
    let max_drop_mm = (0.5 * st.finish_tool_d_mm).max(1.5);
    let roof_inner_x = (st.roof_half_x_mm - tool_r - 0.35).max(0.5 * st.stem_half_x_mm);
    let roof_inner_y = 0.5 * st.part_ly_mm - tool_r - 0.35;

    let mut roof_cut_count = 0usize;
    let mut lower_floor_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        let is_non_rapid = !matches!(seg.motion, SegmentMotion3D::Rapid);
        let is_finish_cut = matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::FinishCut | MotionRole::Cut,
                ..
            }
        );

        if is_finish_cut {
            let dz_drop = seg.start_wcs.z - seg.end_wcs.z;
            let dxy = (seg.end_wcs.x - seg.start_wcs.x).hypot(seg.end_wcs.y - seg.start_wcs.y);
            if dz_drop > max_drop_mm && dz_drop > TAN_70_DEG * dxy {
                return Err(StepError::Assertion(format!(
                    "3-axis finishing emitted an unprotected steep downward FinishCut dive off overhang cliff: {:?} -> {:?} (dz_drop={dz_drop:.3} mm, dxy={dxy:.3} mm)",
                    seg.start_wcs, seg.end_wcs
                )));
            }
            let mid = seg.sample_point(0.5);
            if mid.x.abs() <= roof_inner_x && mid.z >= st.roof_top_z_wcs - 0.5 {
                roof_cut_count += 1;
            }
            if mid.x.abs() >= st.roof_half_x_mm + tool_r + 0.5 && mid.z <= st.base_top_z_wcs + 0.5 {
                lower_floor_cut_count += 1;
            }
        }

        if is_non_rapid {
            // Sample points along segment: inside the overhanging roof interior footprint,
            // tool tip MUST NEVER drop below the roof top surface (would plunge through roof!).
            for k in 0..=4 {
                let pt = seg.sample_point(k as f64 / 4.0);
                if pt.x.abs() < roof_inner_x
                    && pt.y.abs() < roof_inner_y
                    && pt.z < st.roof_top_z_wcs - 0.25
                {
                    return Err(StepError::Assertion(format!(
                        "3-axis finishing move penetrated beneath overhanging roof at ({:.2}, {:.2}, {:.2}) (roof top Z={:.2} mm, roof bottom Z={:.2} mm)",
                        pt.x, pt.y, pt.z, st.roof_top_z_wcs, st.roof_bottom_z_wcs
                    )));
                }
            }
        }
    }

    if roof_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the overhanging roof".to_string(),
        ));
    }
    if lower_floor_cut_count == 0 {
        return Err(StepError::Assertion(
            "3-axis finishing emitted zero cutting passes across the exposed lower floor"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_no_vertical_plunge_through_overhang_roof(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .overhang_protection
        .as_ref()
        .ok_or_else(|| StepError::MissingState("overhang_protection".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "overhang finishing")?;
    verify_finishing_overhang_protection(&tp, st)
}
