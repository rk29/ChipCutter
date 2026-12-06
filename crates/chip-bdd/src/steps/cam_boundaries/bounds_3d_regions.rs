//! 3D Machining Boundary BDD steps (Scenarios 5–8):
//! `ModelBoundingBox` signed per-side offsets & collapse guard, `Undercut3D` `SelectedRegions`,
//! and `Deburr3D` auto-detected `SelectedRegions`.

use chip_cad::{CadKernel, MeshImportOptions, MonstertruckKernel, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, Deburr3DParams, ExtractedSelectionSummary, GeometrySelectionItem, HeightReference,
    HeightSpec, MachiningBoundaryConfig, MachiningBoundaryMode, Operation, OperationKind,
    SegmentMotion3D, Setup, StockConfig, StrategyParams, SurfaceMesh3D, ToolContainmentMode,
    Undercut3DParams, WcsOriginMode, WorkOffsetSlot, resolve_3d_boundary_config_detailed,
};
use chip_fixtures::sample_machined_plate_step;
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DisplayUnit, ParamLength};
use chip_tools::{CutterGeometry, default_starter_tool_library, starter_lollipop_6mm};

use super::{
    geometry::{build_extruded_yz_prism_stl, build_wavy_concave_bar_stl},
    verify::verify_cut_x_span_within,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, flat_endmill, is_cut_or_finish_motion, make_centered_rect_sketch,
        project_with_model,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with a concave waisted part inside extended raw stock configured with model bounding-box facing and 3D Adaptive roughing operations",
        given_wavy_bar_model_bounding_box_ops,
    );
    reg.then(
        "the model bounding-box boundary applies signed per-side offsets, clears the concave exterior bays, stops short of the extended stock ends, and simulates cleanly",
        then_model_bounding_box_offsets_and_bay_clearing,
    );

    reg.given(
        "a setup with a concave waisted part and a 3D Adaptive roughing operation whose negative model bounding-box offsets collapse the machining region",
        given_wavy_bar_collapsed_model_bounding_box,
    );
    reg.then(
        "the collapsed model bounding-box boundary emits a clear diagnostic warning and produces no invalid cutting passes",
        then_collapsed_model_bounding_box_warns_safely,
    );

    reg.given(
        "a setup with an overhanging wall part and 3D lollipop undercut operations restricted to a selected machining boundary with tool inside and tool outside containment",
        given_undercut3d_selected_regions,
    );
    reg.then(
        "3D undercut passes stay strictly within each configured containment boundary and simulate cleanly in volumetric stock simulation",
        then_undercut3d_respects_selected_regions_and_sim,
    );

    reg.given(
        "a setup with a machined plate part and auto-detected 3D edge deburring operations comparing full part coverage against a half-part selected machining boundary",
        given_deburr3d_selected_regions,
    );
    reg.then(
        "the restricted 3D edge deburring toolpath chamfers only sharp edges inside the selected boundary and simulates without crashes or gouges",
        then_deburr3d_restricted_to_selected_boundary_and_sim,
    );
}

// ── Scenario 5: ModelBoundingBox Per-Side Offsets & Concave Bay Clearing ─────────────────────────

fn given_wavy_bar_model_bounding_box_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let half_x = world.rng.f64_step("wavy_half_x_mm", 25.0, 30.0, 1.0);
    let y_end = world.rng.f64_step("wavy_y_end_mm", 13.0, 16.0, 1.0);
    let bay_depth = world.rng.f64_step("wavy_bay_depth_mm", 6.5, 8.0, 0.5);
    let height = world.rng.f64_step("wavy_height_mm", 9.0, 11.0, 1.0);
    let x_neg_off = world.rng.f64_step("wavy_x_neg_off_mm", 2.0, 3.5, 0.5);
    let x_pos_off = -world.rng.f64_step("wavy_x_pos_off_mm", 2.0, 3.5, 0.5);
    let y_neg_off = world.rng.f64_step("wavy_y_neg_off_mm", 1.0, 2.0, 0.5);
    let y_pos_off = -world.rng.f64_step("wavy_y_pos_off_mm", 1.5, 3.0, 0.5);

    let stl = build_wavy_concave_bar_stl(half_x, y_end, bay_depth, height);
    let doc = load_mesh_cad_document("wavy_bar.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load wavy bar STL: {e}")))?;

    let mut setup = Setup::new("s_wavy_bar", "Wavy Bar Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: false,
        side_pos_x: ParamLength::from_mm(18.0),
        side_neg_x: ParamLength::from_mm(18.0),
        side_pos_y: ParamLength::from_mm(6.0),
        side_neg_y: ParamLength::from_mm(6.0),
        top_offset_z: ParamLength::from_mm(1.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(height + 1.5),
        round_increment_mm: None,
    };

    let flat_4 = flat_endmill("t_flat_4", 1, 4.0)
        .flute_length(18.0)
        .stickout(26.0)
        .build();

    let mut face_op = Operation::new("op_face_mb", "Face Model Bounds", OperationKind::Facing);
    face_op.tool_id = Some(flat_4.id.clone());
    face_op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    face_op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    if let StrategyParams::Facing(p) = face_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(1.0);
        p.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(1.0);
    }

    let mut rough_op = Operation::new("op_a3d_mb", "Rough Model Bounds", OperationKind::Adaptive3D);
    rough_op.tool_id = Some(flat_4.id.clone());
    rough_op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    rough_op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Adaptive3D(p) = rough_op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::ModelBoundingBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.boundary.model_bounds_offset_y_neg = ParamLength::from_mm(1.0);
        p.boundary.model_bounds_offset_y_pos = ParamLength::from_mm(1.0);
        p.max_roughing_stepdown = ParamLength::from_mm(5.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
    }

    setup.operations.push(face_op);
    setup.operations.push(rough_op);

    let mut project = project_with_model(world, "Wavy Bar", "wavy_bar.stl", &stl, setup);
    project.ensure_tool_embedded(&flat_4);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.wavy_half_x_mm = half_x;
    world.cam_boundaries.wavy_y_end_mm = y_end;
    world.cam_boundaries.wavy_bay_depth_mm = bay_depth;
    world.cam_boundaries.wavy_tool_r_mm = 2.0;
    world.cam_boundaries.wavy_x_neg_off_mm = x_neg_off;
    world.cam_boundaries.wavy_x_pos_off_mm = x_pos_off;
    world.cam_boundaries.wavy_y_neg_off_mm = y_neg_off;
    world.cam_boundaries.wavy_y_pos_off_mm = y_pos_off;
    Ok(())
}

fn then_model_bounding_box_offsets_and_bay_clearing(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve wavy bar setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    // 1. Nominal ModelBoundingBox has crisp 4-segment rectangle containing concave exterior bay
    let cfg_nom = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    );
    let res_nom = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &cfg_nom,
        st.wavy_tool_r_mm,
    );
    if !res_nom.warnings.is_empty()
        || res_nom.nominal_region.regions.len() != 1
        || res_nom.nominal_region.regions[0].outer_ccw.segments.len() != 4
    {
        return Err(StepError::Assertion(
            "ModelBoundingBox must emit a warning-free 4-segment rectangle".to_string(),
        ));
    }
    let bay_probe = DVec2::new(0.0, st.wavy_y_end_mm - 0.45 * st.wavy_bay_depth_mm);
    if !res_nom.nominal_region.contains_point(bay_probe) {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox must contain concave bay probe {bay_probe:?}"
        )));
    }
    let res_sil = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolCenterOnBoundary,
            0.0,
        ),
        st.wavy_tool_r_mm,
    );
    if res_sil.nominal_region.contains_point(bay_probe) {
        return Err(StepError::Assertion(format!(
            "sanity check failed: {bay_probe:?} should sit outside ModelSilhouette"
        )));
    }

    // 2. Signed per-side offsets + uniform offset preserve crisp 4-segment rectangle corners
    let mut cfg_sides = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        1.0,
    );
    cfg_sides.model_bounds_offset_x_neg = ParamLength::from_mm(st.wavy_x_neg_off_mm);
    cfg_sides.model_bounds_offset_x_pos = ParamLength::from_mm(st.wavy_x_pos_off_mm);
    cfg_sides.model_bounds_offset_y_neg = ParamLength::from_mm(st.wavy_y_neg_off_mm);
    cfg_sides.model_bounds_offset_y_pos = ParamLength::from_mm(st.wavy_y_pos_off_mm);
    let res_sides = resolve_3d_boundary_config_detailed(
        &surface,
        &resolved,
        &empty_sel,
        &cfg_sides,
        st.wavy_tool_r_mm,
    );
    if !res_sides.warnings.is_empty()
        || res_sides.effective_region.regions.len() != 1
        || res_sides.effective_region.regions[0]
            .outer_ccw
            .segments
            .len()
            != 4
    {
        return Err(StepError::Assertion(
            "per-side offset ModelBoundingBox must preserve 4-segment sharp corners".to_string(),
        ));
    }
    let nb = res_sides.nominal_region.regions[0].outer_ccw.exact_aabb();
    let eb = res_sides.effective_region.regions[0].outer_ccw.exact_aabb();
    let delta = st.wavy_tool_r_mm + 1.0;
    if (nb.min.x - (-st.wavy_half_x_mm - st.wavy_x_neg_off_mm)).abs() > 1e-2
        || (nb.max.x - (st.wavy_half_x_mm + st.wavy_x_pos_off_mm)).abs() > 1e-2
        || (eb.min.x - (nb.min.x - delta)).abs() > 1e-2
        || (eb.max.x - (nb.max.x + delta)).abs() > 1e-2
    {
        return Err(StepError::Assertion(format!(
            "per-side/effective ModelBoundingBox AABB mismatch: nb={nb:?}, eb={eb:?}"
        )));
    }

    // 3. Generated Adaptive3D clears concave bay while stopping short of extended stock ends
    let tp_rough = cached_toolpath(world, 0, 1, "op_a3d_mb")?;
    let bay_y_thresh = st.wavy_y_end_mm - st.wavy_bay_depth_mm + 2.0;
    let cuts_bay = tp_rough.segments_wcs.iter().any(|s| {
        is_cut_or_finish_motion(s)
            && s.end_wcs.x.abs() < 0.4 * st.wavy_half_x_mm
            && s.end_wcs.y.abs() > bay_y_thresh
    });
    if !cuts_bay {
        return Err(StepError::Assertion(
            "Adaptive3D with ModelBoundingBox did not clear concave exterior bays".to_string(),
        ));
    }
    let max_abs_x = tp_rough
        .segments_wcs
        .iter()
        .filter(|s| !matches!(s.motion, SegmentMotion3D::Rapid))
        .map(|s| s.start_wcs.x.abs().max(s.end_wcs.x.abs()))
        .fold(0.0_f64, f64::max);
    let x_limit = st.wavy_half_x_mm + st.wavy_tool_r_mm + 1.5;
    if max_abs_x > x_limit {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox roughing extended to |X|={max_abs_x:.2} > limit {x_limit:.2} (towards extended stock ends)"
        )));
    }

    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "ModelBoundingBox Facing + Adaptive3D had {} critical errors: {:#?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 6: Collapsed ModelBoundingBox Guard ─────────────────────────────────────────────────

fn given_wavy_bar_collapsed_model_bounding_box(world: &mut BddWorld) -> Result<(), StepError> {
    let half_x = world.rng.f64_step("col_half_x_mm", 22.0, 28.0, 2.0);
    let collapse_neg = -(half_x + world.rng.f64_step("col_excess_mm", 2.0, 6.0, 1.0));
    let stl = build_wavy_concave_bar_stl(half_x, 14.0, 7.0, 10.0);
    let doc = load_mesh_cad_document("wavy_collapsed.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load wavy STL: {e}")))?;

    let mut setup = Setup::new("s_col", "Collapsed Bounds Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(1.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(11.0),
        round_increment_mm: None,
    };

    let flat_4 = flat_endmill("t_flat_col", 1, 4.0)
        .flute_length(18.0)
        .stickout(26.0)
        .build();
    let mut op = Operation::new(
        "op_collapsed",
        "Collapsed Model Bounds",
        OperationKind::Adaptive3D,
    );
    op.tool_id = Some(flat_4.id.clone());
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelBoundingBox,
            ToolContainmentMode::ToolOutsideBoundary,
            5.0,
        );
        p.boundary.model_bounds_offset_x_neg = ParamLength::from_mm(collapse_neg);
        p.boundary.model_bounds_offset_x_pos = ParamLength::from_mm(collapse_neg);
    }
    setup.operations.push(op);

    let mut project =
        project_with_model(world, "Collapsed Bounds", "wavy_collapsed.stl", &stl, setup);
    project.ensure_tool_embedded(&flat_4);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.collapsed_neg_x_mm = collapse_neg;
    Ok(())
}

fn then_collapsed_model_bounding_box_warns_safely(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve collapsed setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelBoundingBox,
        ToolContainmentMode::ToolOutsideBoundary,
        5.0,
    );
    cfg.model_bounds_offset_x_neg = ParamLength::from_mm(world.cam_boundaries.collapsed_neg_x_mm);
    cfg.model_bounds_offset_x_pos = ParamLength::from_mm(world.cam_boundaries.collapsed_neg_x_mm);

    let res = resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 2.0);
    if !res.nominal_region.is_empty() || !res.effective_region.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must produce empty nominal and effective regions"
                .to_string(),
        ));
    }
    if !res.warnings.iter().any(|w| w.contains("collapsed")) {
        return Err(StepError::Assertion(format!(
            "collapsed ModelBoundingBox must emit a clear diagnostic warning, got: {:?}",
            res.warnings
        )));
    }
    if world.cam_2d.last_gen_errors.is_empty() {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox toolpath generation must not silently succeed with invalid passes"
                .to_string(),
        ));
    }
    if world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "collapsed ModelBoundingBox must not cache invalid cutting passes".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 7: Undercut3D SelectedRegions ───────────────────────────────────────────────────────

fn given_undercut3d_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let wall_len = world.rng.f64_step("u3d_wall_len_mm", 38.0, 44.0, 2.0);
    let win_w = world.rng.f64_step("u3d_win_w_mm", 14.0, 18.0, 1.0);
    let out_off = world.rng.f64_step("u3d_out_off_mm", 0.5, 1.5, 0.5);
    let win_cx = 0.5 * wall_len;

    let prof_yz = [
        (0.0, 0.0),
        (18.0, 0.0),
        (18.0, 11.0),
        (20.0, 16.0),
        (20.0, 20.0),
        (0.0, 20.0),
    ];
    let stl = build_extruded_yz_prism_stl(&prof_yz, 0.0, wall_len, (10.0, 10.0));
    let doc = load_mesh_cad_document("overhang_u3d.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load overhang wall STL: {e}")))?;

    let lolli_6 = starter_lollipop_6mm();

    let make_u3d_setup = |setup_id: &str,
                          sk_id: &str,
                          op_id: &str,
                          containment: ToolContainmentMode,
                          offset_mm: f64| {
        let mut setup = Setup::new(setup_id, setup_id, WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
        };
        setup.stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(0.0),
            side_neg_x: ParamLength::from_mm(0.0),
            side_pos_y: ParamLength::from_mm(0.0),
            side_neg_y: ParamLength::from_mm(0.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(20.0),
            round_increment_mm: None,
        };
        let mut op = Operation::new(op_id, op_id, OperationKind::Undercut3D);
        op.tool_id = Some(lolli_6.id.clone());
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: sk_id.to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
            boundary: MachiningBoundaryConfig::new(
                MachiningBoundaryMode::SelectedRegions,
                containment,
                offset_mm,
            ),
            z_stepdown: ParamLength::from_mm(0.5),
            ..Undercut3DParams::default()
        }));
        setup.operations.push(op);
        setup
    };

    let setup_in = make_u3d_setup(
        "s_u3d_in",
        "sk_u3d_in",
        "op_u3d_in",
        ToolContainmentMode::ToolInsideBoundary,
        0.0,
    );
    let setup_out = make_u3d_setup(
        "s_u3d_out",
        "sk_u3d_out",
        "op_u3d_out",
        ToolContainmentMode::ToolOutsideBoundary,
        out_off,
    );

    let mut project = project_with_model(
        world,
        "Undercut3D Bounds",
        "overhang_u3d.stl",
        &stl,
        setup_in,
    );
    project.setups.push(setup_out);
    project.sketches.push(make_centered_rect_sketch(
        "sk_u3d_in",
        "Boundary Sketch",
        "s_u3d_in",
        win_cx,
        22.0,
        win_w,
        14.0,
    ));
    project.sketches.push(make_centered_rect_sketch(
        "sk_u3d_out",
        "Boundary Sketch",
        "s_u3d_out",
        win_cx,
        22.0,
        win_w,
        14.0,
    ));
    project.ensure_tool_embedded(&lolli_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.u3d_win_cx_mm = win_cx;
    world.cam_boundaries.u3d_win_w_mm = win_w;
    world.cam_boundaries.u3d_tool_r_mm = 3.0;
    world.cam_boundaries.u3d_out_offset_mm = out_off;
    Ok(())
}

fn then_undercut3d_respects_selected_regions_and_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = &world.cam_boundaries;
    let half_w = 0.5 * st.u3d_win_w_mm;
    let r = st.u3d_tool_r_mm;

    let tp_in = cached_toolpath(world, 0, 0, "op_u3d_in")?;
    let (min_in, max_in) = verify_cut_x_span_within(
        &tp_in,
        st.u3d_win_cx_mm - half_w + r - 0.15,
        st.u3d_win_cx_mm + half_w - r + 0.15,
        "Undercut3D ToolInsideBoundary",
    )?;
    if max_in - min_in <= 4.0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D ToolInside span too narrow: [{min_in:.2}, {max_in:.2}]"
        )));
    }

    let tp_out = cached_toolpath(world, 1, 0, "op_u3d_out")?;
    let (min_out, max_out) = verify_cut_x_span_within(
        &tp_out,
        st.u3d_win_cx_mm - half_w - r - st.u3d_out_offset_mm - 0.15,
        st.u3d_win_cx_mm + half_w + r + st.u3d_out_offset_mm + 0.15,
        "Undercut3D ToolOutsideBoundary",
    )?;
    if !(min_out < st.u3d_win_cx_mm - half_w && max_out > st.u3d_win_cx_mm + half_w) {
        return Err(StepError::Assertion(format!(
            "Undercut3D ToolOutside expected to extend beyond nominal window, got [{min_out:.2}, {max_out:.2}]"
        )));
    }

    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "Undercut3D SelectedRegions volumetric sim had {} critical errors: {:#?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    Ok(())
}

// ── Scenario 8: Deburr3D Auto-Detect SelectedRegions ─────────────────────────────────────────────

fn given_deburr3d_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    let shift_x = world.rng.f64_step("deburr_split_shift_mm", -4.0, 4.0, 2.0);
    let step = sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build sample plate STEP: {e}")))?;
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load sample plate STEP: {e}")))?;

    let mut setup_left = Setup::new("s_deb_left", "Deburr Left Half", WorkOffsetSlot::G54);
    setup_left.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let resolved = setup_left
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve plate setup: {e}")))?;
    let aabb = resolved.model_aabb_wcs;
    let split_x = 0.5 * (aabb.min.x + aabb.max.x) + shift_x;

    let lib = default_starter_tool_library();
    let chamfer_90 = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
        .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))?
        .clone();

    let left_w = (split_x - (-10.0)).max(10.0);
    let left_cx = -10.0 + 0.5 * left_w;
    let sk_left = make_centered_rect_sketch(
        "sk_deb_left",
        "Boundary Sketch",
        "s_deb_left",
        left_cx,
        0.5 * (aabb.min.y + aabb.max.y),
        left_w,
        aabb.size().y + 20.0,
    );

    let mut op_left = Operation::new("op_deb_left", "Deburr Left Half", OperationKind::Deburr3D);
    op_left.tool_id = Some(chamfer_90.id.clone());
    op_left
        .selections
        .push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_deb_left".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
    op_left.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        boundary: MachiningBoundaryConfig::new(
            MachiningBoundaryMode::SelectedRegions,
            ToolContainmentMode::ToolCenterOnBoundary,
            0.0,
        ),
        auto_detect_edges: true,
        ..Deburr3DParams::default()
    }));
    setup_left.operations.push(op_left);

    let mut setup_full = Setup::new("s_deb_full", "Deburr Full", WorkOffsetSlot::G54);
    setup_full.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
    };
    let mut op_full = Operation::new("op_deb_full", "Deburr Full", OperationKind::Deburr3D);
    op_full.tool_id = Some(chamfer_90.id.clone());
    op_full.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
        auto_detect_edges: true,
        ..Deburr3DParams::default()
    }));
    setup_full.operations.push(op_full);

    let mut project = project_with_model(
        world,
        "Deburr Bounds",
        "plate.step",
        step.as_bytes(),
        setup_left,
    );
    project.setups.push(setup_full);
    project.sketches.push(sk_left);
    project.ensure_tool_embedded(&chamfer_90);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.deburr_split_x_mm = split_x;
    Ok(())
}

fn then_deburr3d_restricted_to_selected_boundary_and_sim(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let split_x = world.cam_boundaries.deburr_split_x_mm;
    let tp_left = cached_toolpath(world, 0, 0, "op_deb_left")?;
    let tp_full = cached_toolpath(world, 1, 0, "op_deb_full")?;

    let full_max_x = tp_full
        .segments_wcs
        .iter()
        .filter(|s| is_cut_or_finish_motion(s))
        .map(|s| s.start_wcs.x.max(s.end_wcs.x))
        .fold(f64::NEG_INFINITY, f64::max);
    if full_max_x <= split_x + 8.0 {
        return Err(StepError::Assertion(format!(
            "Full Deburr3D should cut past split_x+8 ({:.1}), got max_x={full_max_x:.1}",
            split_x + 8.0
        )));
    }

    let mut left_cut_count = 0usize;
    for seg in &tp_left.segments_wcs {
        if is_cut_or_finish_motion(seg) {
            left_cut_count += 1;
            if seg.start_wcs.x > split_x + 0.1 || seg.end_wcs.x > split_x + 0.1 {
                return Err(StepError::Assertion(format!(
                    "Deburr3D SelectedRegions escaped X <= {split_x:.2} at {:?}",
                    seg
                )));
            }
        }
    }
    if left_cut_count <= 10 {
        return Err(StepError::Assertion(format!(
            "Deburr3D SelectedRegions expected > 10 cut segments, got {left_cut_count}"
        )));
    }

    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    if sim.critical_error_count != 0 {
        return Err(StepError::Assertion(format!(
            "Deburr3D SelectedRegions had {} critical errors: {:#?}",
            sim.critical_error_count, sim.diagnostics
        )));
    }
    Ok(())
}
