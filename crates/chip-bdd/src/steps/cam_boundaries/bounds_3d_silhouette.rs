//! 3D Machining Boundary BDD steps (Scenarios 1–4):
//! `ModelSilhouette`, empty `SelectedRegions` fallback warning, `Adaptive3D` containment &
//! cylindrical stock, and `ModelSilhouette` fill through-holes toggle.

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, ExtractedSelectionSummary, GeneratedToolpath, HeightReference, HeightSpec,
    MachiningBoundaryConfig, MachiningBoundaryMode, Operation, OperationKind, ParallelCutDirection,
    Setup, StockAxis, StockConfig, StrategyParams, SurfaceMesh3D, ToolContainmentMode,
    WcsOriginMode, WorkOffsetSlot, resolve_3d_boundary_config_detailed,
    resolve_3d_containment_region_detailed, stock_xy_region,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};

use super::{
    geometry::{build_circular_dome_boss_stl, build_hollow_ring_stl},
    verify::{verify_toolpath_has_warning_containing, verify_toolpath_within_radius},
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        common::{
            ball_endmill, cached_toolpath, flat_endmill, is_cut_or_finish_motion, max_non_rapid_xy,
            project_with_model,
        },
        params::ThroughHoleFillBehavior,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "a setup with a circular dome part in rectangular stock and 3-axis finishing operations using a model silhouette machining boundary with tool inside",
        given_circular_dome_silhouette_finishing,
    );
    reg.then(
        "the model silhouette matches the circular part outline without corner air-cuts",
        then_circular_silhouette_no_corner_air_cuts,
    );

    reg.given(
        "a setup with a circular dome part and a 3-axis finishing operation configured with a selected-region machining boundary but no selected contours",
        given_circular_dome_empty_selected_regions,
    );

    reg.given(
        "a setup with a circular dome part comparing box-stock containment modes, a negative boundary offset, and cylindrical raw stock for 3D Adaptive roughing",
        given_adaptive3d_containment_and_cylindrical_stock,
    );
    reg.then(
        "3D Adaptive roughing honors tool inside, center, outside, and negative boundary offsets on box stock",
        then_adaptive3d_honors_box_containment_and_negative_offset,
    );
    reg.then(
        "3D Adaptive roughing stays within the circular cylindrical raw stock footprint",
        then_adaptive3d_honors_cylindrical_stock,
    );

    reg.given(
        "a setup with a hollow ring part and 3D Adaptive roughing operations comparing filled versus unfilled model silhouette through-holes",
        given_hollow_ring_silhouette_fill_holes,
    );
    reg.then_param(
        "{behavior:ThroughHoleFillBehavior} the central through-hole void",
        then_hollow_ring_through_hole_behavior,
    );
}

fn then_hollow_ring_through_hole_behavior(
    world: &mut BddWorld,
    behavior: ThroughHoleFillBehavior,
) -> Result<(), StepError> {
    match behavior {
        ThroughHoleFillBehavior::FilledMachinesInside => {
            then_hollow_ring_filled_machines_interior_void(world)
        }
        ThroughHoleFillBehavior::UnfilledSkips => {
            then_hollow_ring_unfilled_skips_interior_void(world)
        }
    }
}

// ── Circular Dome ModelSilhouette ────────────────────────────────────────────────────────────────

fn given_circular_dome_silhouette_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let radius = world.rng.f64_step("dome_radius_mm", 18.0, 22.0, 1.0);
    let base_h = world.rng.f64_step("dome_base_h_mm", 5.0, 7.0, 1.0);
    let stl = build_circular_dome_boss_stl(radius, base_h);
    let doc = load_mesh_cad_document("circular_dome.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut setup = Setup::new("s_circ", "Circular Dome Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + base_h + 0.5),
        round_increment_mm: None,
    };

    let ball_6 = ball_endmill("t_ball_6", 1, 6.0).stickout(32.0).build();
    let mut op_par = Operation::new("op_par", "Parallel Circular", OperationKind::Parallel3D);
    op_par.tool_id = Some(ball_6.id.clone());
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Parallel3D(p) = op_par.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(2.0);
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    let mut op_sc = Operation::new("op_sc", "Scallop Circular", OperationKind::Scallop3D);
    op_sc.tool_id = Some(ball_6.id.clone());
    op_sc.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Scallop3D(p) = op_sc.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::ModelSilhouette,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.cusp_height = ParamLength::from_mm(0.15);
        p.max_stepover = ParamLength::from_mm(2.0);
        p.min_stepover = ParamLength::from_mm(0.5);
    }

    setup.operations.push(op_par);
    setup.operations.push(op_sc);

    let mut project = project_with_model(world, "Circular Dome", "circular_dome.stl", &stl, setup);
    project.ensure_tool_embedded(&ball_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.dome_radius_mm = radius;
    world.cam_boundaries.dome_tool_r_mm = 3.0;
    Ok(())
}

fn then_circular_silhouette_no_corner_air_cuts(world: &mut BddWorld) -> Result<(), StepError> {
    let radius = world.cam_boundaries.dome_radius_mm;
    let tool_r = world.cam_boundaries.dome_tool_r_mm;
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
        .map_err(|e| StepError::Execution(format!("resolve dome setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let res_sil = resolve_3d_containment_region_detailed(
        &surface,
        &resolved,
        &empty_sel,
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
        tool_r,
    );
    if !res_sil.warnings.is_empty() {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette unexpectedly warned: {:?}",
            res_sil.warnings
        )));
    }
    let expected_area = std::f64::consts::PI * radius * radius;
    let actual_area = res_sil.nominal_region.total_area_mm2();
    let rel_err = (actual_area - expected_area).abs() / expected_area;
    if rel_err >= 0.02 {
        return Err(StepError::Assertion(format!(
            "ModelSilhouette area ({actual_area:.1} mm²) differs from πR² ({expected_area:.1} mm²) by {:.2}%",
            rel_err * 100.0
        )));
    }
    let corner_xy = 0.9 * radius;
    for corner in [
        DVec2::new(corner_xy, corner_xy),
        DVec2::new(-corner_xy, corner_xy),
        DVec2::new(corner_xy, -corner_xy),
        DVec2::new(-corner_xy, -corner_xy),
    ] {
        if res_sil.nominal_region.contains_point(corner) {
            return Err(StepError::Assertion(format!(
                "empty AABB corner {corner:?} must lie outside circular ModelSilhouette"
            )));
        }
    }

    let tp_par = cached_toolpath(world, 0, 0, "op_par")?;
    let tp_sc = cached_toolpath(world, 0, 1, "op_sc")?;
    let max_r_par = radius - tool_r + 0.35;
    verify_toolpath_within_radius(&tp_par, max_r_par, "Parallel3D ModelSilhouette")?;
    verify_toolpath_within_radius(&tp_sc, max_r_par + 0.3, "Scallop3D ModelSilhouette")?;
    Ok(())
}

// ── Empty SelectedRegions Fallback Warning ───────────────────────────────────────────────────────

fn given_circular_dome_empty_selected_regions(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_boundaries.boundary_gen_warn = Some(super::BoundaryGenWarnKind::EmptySelectedRegions);
    let radius = world.rng.f64_step("warn_dome_radius_mm", 16.0, 22.0, 1.0);
    let stl = build_circular_dome_boss_stl(radius, 6.0);
    let doc = load_mesh_cad_document(
        "circular_dome_warn.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load dome STL: {e}")))?;

    let mut setup = Setup::new("s_warn", "Empty SelectedRegions Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(4.0),
        side_neg_x: ParamLength::from_mm(4.0),
        side_pos_y: ParamLength::from_mm(4.0),
        side_neg_y: ParamLength::from_mm(4.0),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + 6.5),
        round_increment_mm: None,
    };

    let ball_6 = ball_endmill("t_ball_warn", 1, 6.0).stickout(32.0).build();
    let mut op_warn = Operation::new("op_warn", "Parallel Empty Sel", OperationKind::Parallel3D);
    op_warn.tool_id = Some(ball_6.id.clone());
    op_warn.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    if let StrategyParams::Parallel3D(p) = op_warn.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::SelectedRegions,
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
        );
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(2.5);
    }
    setup.operations.push(op_warn);

    let mut project = project_with_model(world, "Dome Warn", "circular_dome_warn.stl", &stl, setup);
    project.ensure_tool_embedded(&ball_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    Ok(())
}

pub(super) fn then_selected_regions_emits_fallback_warning(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp_warn = cached_toolpath(world, 0, 0, "op_warn")?;
    verify_toolpath_has_warning_containing(
        &tp_warn,
        &["Selected 2D Contours"],
        "Parallel3D empty SelectedRegions",
    )?;
    if tp_warn.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "expected safe fallback passes after empty SelectedRegions warning".to_string(),
        ));
    }
    Ok(())
}

// ── Adaptive3D Containment Modes, Negative Offset & Cylindrical Z Stock ──────────────────────────

fn given_adaptive3d_containment_and_cylindrical_stock(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let radius = world.rng.f64_step("a3d_dome_r_mm", 15.0, 18.0, 1.0);
    let box_margin = world.rng.f64_step("a3d_box_margin_mm", 7.0, 9.0, 1.0);
    let neg_off = world.rng.f64_step("a3d_neg_offset_mm", 2.0, 3.0, 0.5);
    let cyl_margin = world.rng.f64_step("a3d_cyl_margin_mm", 5.0, 7.0, 1.0);
    let cyl_r = radius + cyl_margin;
    let cyl_off = world.rng.f64_step("a3d_cyl_offset_mm", 0.5, 1.5, 0.5);

    let stl = build_circular_dome_boss_stl(radius, 4.0);
    let doc = load_mesh_cad_document("boss_cyl.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load boss STL: {e}")))?;

    let flat_6 = flat_endmill("t_flat_6", 1, 6.0)
        .flute_length(22.0)
        .stickout(30.0)
        .build();

    // Setup 0 (active_setup_idx = 0): Cylindrical Z-axis stock (simulated via canonical stock sim step)
    let mut cyl_setup = Setup::new("s_cyl_z", "Cylindrical Z Stock", WorkOffsetSlot::G54);
    cyl_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    cyl_setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Z,
        diameter: ParamLength::from_mm(2.0 * cyl_r),
        length: ParamLength::from_mm(radius + 5.0),
        axial_top_offset: ParamLength::from_mm(0.5),
    };
    let mut op_cyl = Operation::new("op_a3d_cyl", "Adaptive3D Cyl Z", OperationKind::Adaptive3D);
    op_cyl.tool_id = Some(flat_6.id.clone());
    op_cyl.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
    op_cyl.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
    op_cyl.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
    if let StrategyParams::Adaptive3D(p) = op_cyl.strategy_mut() {
        p.boundary = MachiningBoundaryConfig::new(
            MachiningBoundaryMode::StockBox,
            ToolContainmentMode::ToolOutsideBoundary,
            cyl_off,
        );
        p.max_roughing_stepdown = ParamLength::from_mm(7.0);
        p.fine_stepdown = ParamLength::from_mm(3.5);
        p.adaptive.optimal_load = ParamLength::from_mm(2.0);
    }
    cyl_setup.operations.push(op_cyl);

    // Setup 1: Box stock comparing ToolInside, ToolCenter, ToolOutside, and negative offset
    let mut box_setup = Setup::new("s_box", "Box Stock", WorkOffsetSlot::G54);
    box_setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    box_setup.stock = StockConfig::RelativeBox {
        symmetric_xy: true,
        side_pos_x: ParamLength::from_mm(box_margin),
        side_neg_x: ParamLength::from_mm(box_margin),
        side_pos_y: ParamLength::from_mm(box_margin),
        side_neg_y: ParamLength::from_mm(box_margin),
        top_offset_z: ParamLength::from_mm(0.5),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(radius + 4.5),
        round_increment_mm: None,
    };
    let make_box_op = |id: &str, mode: ToolContainmentMode, offset_mm: f64| {
        let mut op = Operation::new(id, id, OperationKind::Adaptive3D);
        op.tool_id = Some(flat_6.id.clone());
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -12.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary =
                MachiningBoundaryConfig::new(MachiningBoundaryMode::StockBox, mode, offset_mm);
            p.max_roughing_stepdown = ParamLength::from_mm(6.0);
            p.fine_stepdown = ParamLength::from_mm(3.0);
            p.adaptive.optimal_load = ParamLength::from_mm(2.0);
        }
        op
    };
    box_setup.operations.push(make_box_op(
        "op_in",
        ToolContainmentMode::ToolInsideBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_ctr",
        ToolContainmentMode::ToolCenterOnBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_out0",
        ToolContainmentMode::ToolOutsideBoundary,
        0.0,
    ));
    box_setup.operations.push(make_box_op(
        "op_neg",
        ToolContainmentMode::ToolCenterOnBoundary,
        -neg_off,
    ));

    let mut project =
        project_with_model(world, "Adaptive3D Bounds", "boss_cyl.stl", &stl, cyl_setup);
    project.setups.push(box_setup);
    project.ensure_tool_embedded(&flat_6);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.dome_radius_mm = radius;
    world.cam_boundaries.dome_tool_r_mm = 3.0;
    world.cam_boundaries.box_half_stock_mm = radius + box_margin;
    world.cam_boundaries.neg_offset_mm = neg_off;
    world.cam_boundaries.cyl_stock_r_mm = cyl_r;
    world.cam_boundaries.cyl_boundary_offset_mm = cyl_off;
    Ok(())
}

fn then_adaptive3d_honors_box_containment_and_negative_offset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let half_stock = world.cam_boundaries.box_half_stock_mm;
    let tool_r = world.cam_boundaries.dome_tool_r_mm;
    let neg_off = world.cam_boundaries.neg_offset_mm;

    let tp_in = cached_toolpath(world, 1, 0, "op_in")?;
    let tp_ctr = cached_toolpath(world, 1, 1, "op_ctr")?;
    let tp_out0 = cached_toolpath(world, 1, 2, "op_out0")?;
    let tp_neg = cached_toolpath(world, 1, 3, "op_neg")?;
    let max_in = max_non_rapid_xy(&tp_in);
    let max_ctr = max_non_rapid_xy(&tp_ctr);
    let max_out0 = max_non_rapid_xy(&tp_out0);
    let max_neg = max_non_rapid_xy(&tp_neg);

    if max_in > half_stock - tool_r + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolInside must stay <= {:.2}, got {max_in:.2}",
            half_stock - tool_r
        )));
    }
    if max_neg > half_stock - neg_off + 0.15 {
        return Err(StepError::Assertion(format!(
            "Adaptive3D negative offset (-{neg_off:.2}) must stay <= {:.2}, got {max_neg:.2}",
            half_stock - neg_off
        )));
    }
    if !(max_ctr <= half_stock + 0.15 && max_ctr > max_in + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolCenter expected in ({:.2}, {:.2}], got {max_ctr:.2}",
            max_in + 1.5,
            half_stock
        )));
    }
    if !(max_out0 <= half_stock + tool_r + 0.15 && max_out0 > max_ctr + 1.5) {
        return Err(StepError::Assertion(format!(
            "Adaptive3D ToolOutside (offset=0) expected in ({:.2}, {:.2}], got {max_out0:.2}",
            max_ctr + 1.5,
            half_stock + tool_r
        )));
    }
    Ok(())
}

fn then_adaptive3d_honors_cylindrical_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let cyl_r = world.cam_boundaries.cyl_stock_r_mm;
    let tool_r = world.cam_boundaries.dome_tool_r_mm;
    let cyl_off = world.cam_boundaries.cyl_boundary_offset_mm;

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let resolved_cyl = project.setups[0]
        .resolve_immutable(doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve cyl setup: {e}")))?;

    let cyl_reg = stock_xy_region(&resolved_cyl);
    let expected_area = std::f64::consts::PI * cyl_r * cyl_r;
    if (cyl_reg.total_area_mm2() - expected_area).abs() / expected_area >= 0.01 {
        return Err(StepError::Assertion(format!(
            "cylindrical stock XY area ({:.1}) does not match πR² ({expected_area:.1})",
            cyl_reg.total_area_mm2()
        )));
    }

    let tp_cyl = cached_toolpath(world, 0, 0, "op_a3d_cyl")?;
    let max_cyl_r = cyl_r + tool_r + cyl_off + 0.25;
    verify_toolpath_within_radius(&tp_cyl, max_cyl_r, "Adaptive3D Cylindrical Z-Stock")
}

// ── ModelSilhouette Fill Through-Holes Toggle ────────────────────────────────────────────────────

fn given_hollow_ring_silhouette_fill_holes(world: &mut BddWorld) -> Result<(), StepError> {
    let r_outer = world.rng.f64_step("ring_r_outer_mm", 22.0, 26.0, 1.0);
    let r_inner = world.rng.f64_step("ring_r_inner_mm", 11.0, 13.0, 1.0);
    let height = world.rng.f64_step("ring_height_mm", 9.0, 12.0, 1.0);

    let stl = build_hollow_ring_stl(r_outer, r_inner, height);
    let doc = load_mesh_cad_document("hollow_ring.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load ring STL: {e}")))?;

    let flat_3 = flat_endmill("t_flat_3", 1, 3.0)
        .flute_length(16.0)
        .stickout(24.0)
        .build();

    let build_ring_setup = |id: &str, op_id: &str, fill_holes: bool| {
        let mut setup = Setup::new(id, id, WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::RelativeBox {
            symmetric_xy: true,
            side_pos_x: ParamLength::from_mm(4.0),
            side_neg_x: ParamLength::from_mm(4.0),
            side_pos_y: ParamLength::from_mm(4.0),
            side_neg_y: ParamLength::from_mm(4.0),
            top_offset_z: ParamLength::from_mm(0.0),
            bottom_offset_z: ParamLength::from_mm(0.0),
            sheet_thickness_z: ParamLength::from_mm(height),
            round_increment_mm: None,
        };
        let mut op = Operation::new(op_id, op_id, OperationKind::Adaptive3D);
        op.tool_id = Some(flat_3.id.clone());
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::ModelSilhouette;
            p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
            p.boundary.boundary_offset = ParamLength::from_mm(2.0);
            p.boundary.silhouette_fill_holes = fill_holes;
            p.max_roughing_stepdown = ParamLength::from_mm(5.0);
            p.fine_stepdown = ParamLength::from_mm(0.0);
        }
        setup.operations.push(op);
        setup
    };

    let setup_fill = build_ring_setup("s_ring_fill", "op_ring_fill", true);
    let setup_keep = build_ring_setup("s_ring_keep", "op_ring_keep", false);

    let mut project = project_with_model(world, "Hollow Ring", "hollow_ring.stl", &stl, setup_fill);
    project.setups.push(setup_keep);
    project.ensure_tool_embedded(&flat_3);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.active_setup_idx = 0;
    world.cam_boundaries.ring_r_outer_mm = r_outer;
    world.cam_boundaries.ring_r_inner_mm = r_inner;
    Ok(())
}

fn cuts_inside_radius(tp: &GeneratedToolpath, probe_r: f64) -> bool {
    tp.segments_wcs.iter().any(|s| {
        is_cut_or_finish_motion(s)
            && (s.start_wcs.x.hypot(s.start_wcs.y) < probe_r
                || s.end_wcs.x.hypot(s.end_wcs.y) < probe_r)
    })
}

fn then_hollow_ring_filled_machines_interior_void(world: &mut BddWorld) -> Result<(), StepError> {
    let r_inner = world.cam_boundaries.ring_r_inner_mm;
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
        .map_err(|e| StepError::Execution(format!("resolve ring setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.5,
    );
    let res_filled =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    if !res_filled
        .nominal_region
        .regions
        .iter()
        .all(|r| r.islands_cw.is_empty())
        || !res_filled.effective_region.contains_point(DVec2::ZERO)
    {
        return Err(StepError::Assertion(
            "silhouette_fill_holes=true must fill interior through-hole and include origin"
                .to_string(),
        ));
    }

    let tp_fill = cached_toolpath(world, 0, 0, "op_ring_fill")?;
    let probe_r = 0.55 * r_inner;
    if !cuts_inside_radius(&tp_fill, probe_r) {
        return Err(StepError::Assertion(
            "Adaptive3D must machine inside the through-hole when silhouette_fill_holes=true"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_hollow_ring_unfilled_skips_interior_void(world: &mut BddWorld) -> Result<(), StepError> {
    let r_inner = world.cam_boundaries.ring_r_inner_mm;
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
        .map_err(|e| StepError::Execution(format!("resolve ring setup: {e}")))?;
    let surface = SurfaceMesh3D::from_cad_document(doc, &[], &resolved.frame);
    let empty_sel = ExtractedSelectionSummary::default();

    let mut cfg = MachiningBoundaryConfig::new(
        MachiningBoundaryMode::ModelSilhouette,
        ToolContainmentMode::ToolCenterOnBoundary,
        0.5,
    );
    cfg.silhouette_fill_holes = false;
    let res_hollow =
        resolve_3d_boundary_config_detailed(&surface, &resolved, &empty_sel, &cfg, 1.5);
    let hole_count: usize = res_hollow
        .nominal_region
        .regions
        .iter()
        .map(|r| r.islands_cw.len())
        .sum();
    if hole_count != 1 || res_hollow.effective_region.contains_point(DVec2::ZERO) {
        return Err(StepError::Assertion(format!(
            "silhouette_fill_holes=false must preserve 1 interior hole and exclude origin (holes={hole_count})"
        )));
    }

    let tp_keep = cached_toolpath(world, 1, 0, "op_ring_keep")?;
    let probe_r = 0.55 * r_inner;
    if cuts_inside_radius(&tp_keep, probe_r) {
        return Err(StepError::Assertion(
            "Adaptive3D must skip the through-hole when silhouette_fill_holes=false".to_string(),
        ));
    }
    Ok(())
}
