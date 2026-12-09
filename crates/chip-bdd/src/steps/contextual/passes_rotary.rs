//! Contextual `Given` pass modifiers for 4th-axis rotary machining strategies, safety guards,
//! box-stock / eccentric machining, and volumetric T-slot overhanging-roof verification
//! (`cam_rotary`, `cam_3d/rotary`, `simulation`).

use chip_cad::{MeshImportOptions, SurfaceKind, encode_binary_stl, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem,
    HeightReference, HeightSpec, MachiningBoundaryMode, MotionRole, Operation, OperationKind,
    OperationRotaryMode, PocketBoundaryMode, PocketStrategyKind, RestMachiningMode,
    Rotary4AxisPattern, Rotary4AxisSimParams, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode,
    RotaryAxisKind, RotaryCutDirection, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup,
    SlotUndercutMode, SlotUndercutParams, SlotUndercutPreset, StockAxis, StockConfig,
    StrategyParams, ToolContainmentMode, ToolpathBuilder, UndercutEntryMode, WcsOrientationMode,
    WcsOriginMode, WorkOffsetSlot, rotary_chuck_guard_u,
};
use chip_fixtures::sample_rotary_shaft_stl_bytes;
use chip_machines::builtin_carvera_air_machine;
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength};
use chip_project::ToolpathCache;
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{ALUMINUM_6061_T6_ID, ProjectMaterialSelection, Tool};

use crate::{
    builders::{
        geometry::{
            make_centered_rect_sketch, open_polyline, push_x_cylinder_tris, rect_ccw_polyline,
        },
        project::{build_plate_project_with_stock, make_single_setup_project},
        tools::{
            ball_endmill, find_starter_ball_endmill, find_starter_flat_endmill, flat_endmill,
            slot_mill,
        },
        world_context::{active_op_mut, active_setup_mut},
    },
    registry::StepError,
    steps::{
        cam_3d::{RotaryBoundsState, RotaryIndexedCarryoverState},
        cam_rotary::{
            ChuckGuardCasesState, IndexedFourFlatsState, Rotary2LinearAxesState,
            Rotary4AxisHelicalState, RotaryAdvisorParityState, RotaryBoxStockState,
            RotaryCuspQualityState, RotaryMetrologyState, RotaryOffAxisMetrologyState,
            RotaryOffAxisReachState, SteppedCeilingState, WrapPocketState,
        },
        common::sketch_layer_all,
        params::OpPassModifier,
    },
    world::BddWorld,
};

/// Dispatches 4th-axis rotary and volumetric undercut [`OpPassModifier`] variants.
pub(super) fn apply_rotary_pass_modifier(
    world: &mut BddWorld,
    modifier: OpPassModifier,
) -> Result<(), StepError> {
    match modifier {
        OpPassModifier::ExplicitAxialSectorTowardChuck => {
            apply_explicit_axial_sector_toward_chuck(world)
        }
        OpPassModifier::IndexedInitialAngle => apply_indexed_carryover_angle(world, false),
        OpPassModifier::IndexedRestCarryoverAngle => apply_indexed_carryover_angle(world, true),
        OpPassModifier::InvertedAngularSpan => apply_inverted_angular_span(world),
        OpPassModifier::WrappedChuckIntrusion => apply_wrapped_chuck_intrusion(world),
        OpPassModifier::DualAxisSpiralAndAxial => apply_dual_axis_spiral_and_axial(world),
        OpPassModifier::WrappedCylindricalPocket => apply_wrapped_cylindrical_pocket(world),
        OpPassModifier::IndexedFourShaftFlats => apply_indexed_four_shaft_flats(world),
        OpPassModifier::DualAxisAutoTiltAndFlowline => {
            apply_dual_axis_auto_tilt_and_flowline(world)
        }
        OpPassModifier::SteppedRadialTopCeiling => apply_stepped_radial_top_ceiling(world),
        OpPassModifier::ChuckIntrudingWrapAndIndex => apply_chuck_intruding_wrap_and_index(world),
        OpPassModifier::Over360WrappedContour => apply_over_360_wrapped_contour(world),
        OpPassModifier::CuspHeightRotaryFinishing => apply_cusp_height_rotary_finishing(world),
        OpPassModifier::RotaryTurningMetrology => apply_rotary_turning_metrology(world),
        OpPassModifier::BoxStockSpiralRoughing => apply_box_stock_spiral_roughing(world),
        OpPassModifier::EccentricMultiDepthRoughing => apply_eccentric_multi_depth_roughing(world),
        OpPassModifier::EccentricAutoTiltFinishing => apply_eccentric_auto_tilt_finishing(world),
        OpPassModifier::RotaryAdvisorAndCycleParity => apply_rotary_advisor_and_cycle_parity(world),
        OpPassModifier::PolarVoidAndStubMetrology => apply_polar_void_and_stub_metrology(world),
        OpPassModifier::OverhangingRoofTslotUndercut => {
            apply_overhanging_roof_tslot_undercut(world)
        }
        OpPassModifier::IndexedOpenFlatPreservingStubs => {
            apply_indexed_open_flat_preserving_stubs(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported rotary pass modifier `{other:?}`"
        ))),
    }
}

fn make_flat_3175_tool(id: &str, tool_number: u32) -> Tool {
    flat_endmill(id, tool_number, 3.175)
        .name("3.175mm Flat Endmill")
        .flutes(3)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

fn make_ball_3175_tool(id: &str, tool_number: u32) -> Tool {
    ball_endmill(id, tool_number, 3.175)
        .name("3.175mm Ball Endmill")
        .flutes(2)
        .flute_length(24.0)
        .stickout(30.0)
        .overall_length(50.0)
        .build()
}

fn active_doc_and_stl(world: &BddWorld) -> Result<(chip_cad::CadDocument, Vec<u8>), StepError> {
    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(_, b)| b.clone())
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;
    Ok((doc, bytes))
}

fn apply_explicit_axial_sector_toward_chuck(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let tool_d = world.rng.f64_step("s6_rotary_ball_d_mm", 4.0, 6.0, 2.0);
    let start_ang = world.rng.f64_step("s6_start_ang_deg", 20.0, 70.0, 10.0);
    let ang_span = world.rng.f64_step("s6_ang_span_deg", 110.0, 180.0, 10.0);
    let end_ang = start_ang + ang_span;
    let right_trim = world.rng.f64_step("s6_u_end_trim_mm", 6.0, 12.0, 2.0);

    let rot = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let resolved = project.setups[setup_idx]
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve rotary setup: {e}")))?;
        resolved
            .rotary
            .ok_or_else(|| StepError::Execution("rotary config did not resolve".to_string()))?
    };

    let guard_u = rotary_chuck_guard_u(&rot, tool_d);
    let u_start_req = rot.stock_u_min + 2.0;
    let u_end_req = (rot.stock_u_max - right_trim).max(guard_u + 14.0);
    world
        .rng
        .record_param("s6_chuck_guard_u_mm", format!("{guard_u:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_start_mm", format!("{u_start_req:.4}"));
    world
        .rng
        .record_param("s6_explicit_u_end_mm", format!("{u_end_req:.4}"));

    let tool = ball_endmill("ctx_s6_ball", 1, tool_d)
        .flute_length(20.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ExplicitRange;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.axial_boundary.explicit_u_start = ParamLength::from_mm(u_start_req);
        p.axial_boundary.explicit_u_end = ParamLength::from_mm(u_end_req);
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }

    world.cam_3d.rotary_bounds = Some(RotaryBoundsState {
        explicit_u_start_mm: u_start_req,
        explicit_u_end_mm: u_end_req,
        start_angle_deg: start_ang,
        end_angle_deg: end_ang,
        chuck_guard_u_mm: guard_u,
        resolved_rotary: rot,
        tool_d_mm: tool_d,
    });
    Ok(())
}

fn apply_indexed_carryover_angle(world: &mut BddWorld, is_rest: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let bar_side = features.size_mm.y;

    let (tool_d, tool_id, preset_id, prev_op_id) = if !is_rest {
        let tool_d = world.rng.f64_step("s7_tool_d_mm", 6.0, 8.0, 2.0);
        let tool = flat_endmill("ctx_s7_flat", 1, tool_d)
            .flute_length(22.0)
            .build();
        let tid = tool.id.clone();
        let pid = tool.presets.first().map(|p| p.id.clone());
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
        if let Some(setup) = project.setups.get_mut(setup_idx) {
            setup.rotary.clearance_radial_offset = ParamLength::from_mm(5.0);
        }
        (tool_d, tid, pid, None)
    } else {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let prev = project.setups[setup_idx]
            .operations
            .get(op_idx.saturating_sub(1))
            .ok_or_else(|| StepError::MissingState("preceding indexed op".to_string()))?;
        let tid = prev
            .tool_id
            .clone()
            .ok_or_else(|| StepError::MissingState("preceding indexed tool".to_string()))?;
        let d = project
            .tool(&tid)
            .map_or(6.0, |t| t.geometry.cutting_diameter_mm());
        (d, tid, prev.preset_id.clone(), Some(prev.id.clone()))
    };

    let angle_deg = if !is_rest {
        0.0
    } else {
        world
            .rng
            .pick("s7_second_index_deg", &[90.0_f64, 270.0_f64])
            .copied()
            .unwrap_or(90.0)
    };

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -0.5 * bar_side);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
    if let Some(src) = prev_op_id {
        op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec![src],
        };
    }
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.max_roughing_stepdown = ParamLength::from_mm(3.5);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.adaptive.optimal_load = ParamLength::from_mm(0.45 * tool_d);
    }

    if is_rest {
        world.cam_3d.rotary_indexed = Some(RotaryIndexedCarryoverState {
            angle_first_deg: 0.0,
            angle_second_deg: angle_deg,
        });
    }
    Ok(())
}

fn apply_inverted_angular_span(world: &mut BddWorld) -> Result<(), StepError> {
    let start_ang = world.rng.f64_step("s8_inv_start_deg", 190.0, 300.0, 10.0);
    let end_ang = world.rng.f64_step("s8_inv_end_deg", 20.0, 160.0, 10.0);
    let tool = ball_endmill("ctx_s8_ball", 1, 4.0)
        .flute_length(18.0)
        .build();
    let tool_id = tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }
    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.axial_boundary.start_angle_deg = start_ang;
        p.axial_boundary.end_angle_deg = end_ang;
    }
    world.cam_2d.validation_report = None;
    world.cam_2d.expected_validation_error =
        Some(crate::steps::cam_3d::then_validation_fails_for_inverted_rotary_span);
    Ok(())
}

fn apply_wrapped_chuck_intrusion(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (rot, stock_d, setup_id) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = &project.setups[setup_idx];
        let stock_d = match &setup.stock {
            StockConfig::FixedCylinder { diameter, .. } => diameter.value_mm,
            _ => 28.0,
        };
        let resolved = setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve rotary validation setup: {e}")))?;
        let rot = resolved
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
        (rot, stock_d, setup.id.clone())
    };

    let guard_u = rotary_chuck_guard_u(&rot, 4.0);
    let wrap_x_min = (guard_u - 6.0).max(rot.stock_u_min);
    let wrap_x_max = (guard_u + 14.0).min(rot.stock_u_max - 4.0);

    let sk_id = format!("sk_s8_wrap_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Wrapped Chuck Contour", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_wrap_rect".to_string(),
        name: "Intruding Wrapped Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_polyline(wrap_x_min, -6.0, wrap_x_max, 6.0)),
    });
    sk.rebuild_regions(None);

    let tool = ball_endmill("ctx_s8_ball", 1, 4.0)
        .flute_length(18.0)
        .build();
    let tool_id = tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(0.5 * stock_d),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "ent_wrap_rect".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);

    world.cam_2d.expected_validation_warning =
        Some(crate::steps::cam_3d::then_validation_warns_wrapped_chuck_intrusion);
    Ok(())
}

fn apply_dual_axis_spiral_and_axial(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.0, 44.0, 0.5);
    let clearance_offset = world
        .rng
        .f64_step("clearance_radial_offset_mm", 10.0, 14.0, 1.0);
    let spiral_stepover = world.rng.f64_step("spiral_stepover_mm", 1.5, 2.0, 0.25);
    let stepdown = world.rng.f64_step("max_stepdown_mm", 2.5, 3.5, 0.5);

    let mut setup_x = Setup::new("setup_rot_x", "Rotary Shaft X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_x: {e}")))?;

    let mut setup_y = Setup::new("setup_rot_y", "Rotary Shaft Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clearance_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_rot_spiral",
        "Rotary Spiral",
        OperationKind::Rotary2Linear,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(stepdown);
    if let StrategyParams::Rotary2Linear(p) = op_spiral.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(spiral_stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    let mut op_axial = Operation::new(
        "op_rot_axial",
        "Rotary Axial Parallel",
        OperationKind::Rotary2Linear,
    );
    op_axial.tool_id = Some(ball_6mm.id.clone());
    if let StrategyParams::Rotary2Linear(p) = op_axial.strategy_mut() {
        p.pattern = RotaryPatternMode::AxialParallel;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.stepover = ParamLength::from_mm(3.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
        p.angular_sample_deg = 5.0;
        p.axial_sample_step = ParamLength::from_mm(1.0);
    }

    world.cam_rotary.rotary_2lin_axes = Some(Rotary2LinearAxesState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_axial,
        proj_x: None,
        cache_x: ToolpathCache::new(16),
        proj_y: None,
        cache_y: ToolpathCache::new(16),
        tp_x_spiral: None,
        tp_x_axial: None,
        tp_y_spiral: None,
        sim_x_removed_mm3: 0.0,
        sim_y_removed_mm3: 0.0,
    });
    Ok(())
}

fn apply_wrapped_cylindrical_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 23.0, 1.0);
    let pocket_w = world.rng.f64_step("pocket_axial_w_mm", 18.0, 26.0, 2.0);
    let pocket_h = world.rng.f64_step("pocket_arc_h_mm", 16.0, 22.0, 2.0);
    let pocket_depth = world.rng.f64_step("pocket_depth_mm", 1.5, 2.5, 0.5);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 8.0, 12.0, 1.0);

    let flat_small = find_starter_flat_endmill(1.0, 3.9)?;
    let tool_r = 0.5 * flat_small.geometry.cutting_diameter_mm();
    let tool_id = flat_small.id.clone();

    let setup_id = {
        let setup = active_setup_mut(world)?;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(2.0 * wrap_r),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
        setup.id.clone()
    };

    let sk = make_centered_rect_sketch(
        "sk_wrap_slot",
        "Wrap Slot",
        &setup_id,
        0.0,
        0.0,
        pocket_w,
        pocket_h,
    );
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&flat_small);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.selections = vec![sketch_layer_all("sk_wrap_slot")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -pocket_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };

    let resolved_rotary = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.setups[setup_idx]
            .resolve_with_sketches(doc, &project.sketches, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve wrap setup: {e}")))?
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary config".to_string()))?
    };

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.wrap_pocket = Some(WrapPocketState {
        wrap_radius_mm: wrap_r,
        pocket_arc_height_mm: pocket_h,
        pocket_depth_mm: pocket_depth,
        tool_radius_mm: tool_r,
        resolved_rotary,
    });
    Ok(())
}

fn apply_indexed_four_shaft_flats(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6mm.id.clone();

    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.4, 0.2);
    let cut_depth = world.rng.f64_step("flat_cut_depth_mm", 4.4, 5.0, 0.2);

    let setup_id = {
        let setup = active_setup_mut(world)?;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(40.0),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
        setup.id.clone()
    };

    let sk = make_centered_rect_sketch(
        "sk_flats",
        "Wrench Flats",
        &setup_id,
        -15.5,
        0.0,
        18.0,
        36.0,
    );
    let angles = vec![0.0_f64, 90.0, 180.0, 270.0];
    let mut ops = Vec::with_capacity(4);
    for (idx, &angle_deg) in angles.iter().enumerate() {
        let mut op = Operation::new(
            format!("op_flat_{idx}"),
            format!("Indexed Flat {angle_deg:.0}°"),
            OperationKind::Pocket2D,
        );
        op.tool_id = Some(tool_id.clone());
        op.selections.push(sketch_layer_all("sk_flats"));
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.5);
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op.passes.multiple_depths = true;
        op.passes.max_stepdown = ParamLength::from_mm(stepdown);
        op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg };
        ops.push(op);
    }

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&flat_6mm);
        project.sketches.push(sk);
        project.setups[setup_idx].operations = ops;
    }

    let safe_z = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let rot = project.setups[setup_idx]
            .resolve_with_sketches(doc, &project.sketches, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve indexed setup: {e}")))?
            .rotary
            .ok_or_else(|| StepError::Execution("missing resolved rotary".to_string()))?;
        rot.center_wcs.z + rot.clearance_radius_mm
    };

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.indexed_four_flats = Some(IndexedFourFlatsState {
        expected_angles_deg: angles,
        safe_z_wcs: safe_z,
    });
    Ok(())
}

fn apply_dual_axis_auto_tilt_and_flowline(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.5, 0.5);
    let max_tilt = world.rng.f64_step("max_tilt_deg", 16.0, 20.0, 1.0);
    let lateral_off = world.rng.f64_step("lateral_offset_mm", 2.0, 3.0, 0.25);
    let stepover = world.rng.f64_step("spiral_stepover_mm", 1.8, 2.2, 0.2);
    let clr_offset = world.rng.f64_step("clearance_offset_mm", 10.0, 14.0, 1.0);

    let mut setup_x = Setup::new("s_4ax_x", "Simultaneous 4-Axis X/A", WorkOffsetSlot::G54);
    setup_x.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_x.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_x.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_x.rotary.axis = RotaryAxisKind::XAxis;
    setup_x.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_x = setup_x
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_x: {e}")))?;

    let mut setup_y = Setup::new("s_4ax_y", "Simultaneous 4-Axis Y/B", WorkOffsetSlot::G54);
    setup_y.wcs.orientation = WcsOrientationMode::ModelOrientation {
        flip_z: false,
        flip_x: false,
        clock_90: 1,
        extra_z_rot_deg: 0.0,
    };
    setup_y.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_y.stock = StockConfig::FixedCylinder {
        axis: StockAxis::Y,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_y.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_y.rotary.axis = RotaryAxisKind::YAxis;
    setup_y.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
    let resolved_y = setup_y
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax setup_y: {e}")))?;

    let mut op_spiral = Operation::new(
        "op_4ax_spiral",
        "Simultaneous 4-Axis Spiral",
        OperationKind::Rotary4AxisSim,
    );
    op_spiral.tool_id = Some(ball_6mm.id.clone());
    op_spiral.passes.multiple_depths = true;
    op_spiral.passes.max_stepdown = ParamLength::from_mm(3.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_spiral.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = max_tilt;
        p.tilt_smoothing_window = 3;
        p.stepover = ParamLength::from_mm(stepover);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    let mut op_flow = Operation::new(
        "op_4ax_flow",
        "Simultaneous 4-Axis Flowline",
        OperationKind::Rotary4AxisSim,
    );
    op_flow.tool_id = Some(ball_6mm.id.clone());
    op_flow.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_flow.strategy_mut() {
        p.pattern = Rotary4AxisPattern::HelicalFlowline;
        p.cut_direction = RotaryCutDirection::ZigZag;
        p.tilt_mode = RotaryTiltMode::FixedLateralOffset;
        p.lateral_offset = ParamLength::from_mm(lateral_off);
        p.stepover = ParamLength::from_mm(4.0);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(12.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(12.0);
    }

    world.cam_rotary.rotary_4ax_helical = Some(Rotary4AxisHelicalState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_x_cfg: setup_x,
        setup_y_cfg: setup_y,
        setup_x: resolved_x,
        setup_y: resolved_y,
        op_spiral,
        op_flow,
        lateral_offset_mm: lateral_off,
        proj_x: None,
        cache_x: ToolpathCache::new(16),
        proj_y: None,
        cache_y: ToolpathCache::new(16),
        tp_x_spiral: None,
        tp_x_flow: None,
        tp_y_spiral: None,
        sim_x_removed_mm3: 0.0,
    });
    Ok(())
}

fn apply_stepped_radial_top_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 44.0, 0.5);
    let lowered_r = world.rng.f64_step("lowered_top_radius_mm", 16.0, 17.5, 0.5);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.2, 0.2);

    let mut setup = Setup::new("setup_ceil", "Stepped Shaft Ceiling", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    let _resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve stepped ceiling setup: {e}")))?;

    let groove_boundary = RotaryAxialBoundaryConfig {
        axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
        explicit_u_start: ParamLength::from_mm(-2.0),
        explicit_u_end: ParamLength::from_mm(7.0),
        ..Default::default()
    };

    let mut op_2l_full =
        Operation::new("op_2l_full", "2Lin Full Top", OperationKind::Rotary2Linear);
    op_2l_full.tool_id = Some(ball_6mm.id.clone());
    op_2l_full.passes.multiple_depths = true;
    op_2l_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_2l_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op_2l_full.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(2.0);
        p.axial_boundary = groove_boundary.clone();
    }
    let mut op_2l_low = op_2l_full.clone();
    op_2l_low.id = "op_2l_low".to_string();
    op_2l_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    let mut op_4a_full =
        Operation::new("op_4a_full", "4Ax Full Top", OperationKind::Rotary4AxisSim);
    op_4a_full.tool_id = Some(ball_6mm.id.clone());
    op_4a_full.passes.multiple_depths = true;
    op_4a_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_4a_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4a_full.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        stepover: ParamLength::from_mm(2.0),
        axial_boundary: groove_boundary,
        ..Default::default()
    }));
    let mut op_4a_low = op_4a_full.clone();
    op_4a_low.id = "op_4a_low".to_string();
    op_4a_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    world.cam_rotary.stepped_ceiling = Some(SteppedCeilingState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_cfg: setup,
        op_2l_full,
        op_2l_low,
        op_4a_full,
        op_4a_low,
        pass_2l_full: 0,
        pass_2l_low: 0,
        pass_4a_full: 0,
        pass_4a_low: 0,
        proj_2l_low: None,
        cache_2l_low: ToolpathCache::new(8),
        proj_4a_low: None,
        cache_4a_low: ToolpathCache::new(8),
        sim_checks: Vec::new(),
    });
    Ok(())
}

fn apply_chuck_intruding_wrap_and_index(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 24.0, 2.0);
    let idx_angle = world.rng.f64_step("indexed_angle_deg", 30.0, 270.0, 30.0);
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.5, 2.5, 0.5);

    let mut cases = Vec::new();
    for (chuck_pos, x_center) in [(false, -36.0), (true, 36.0)] {
        let mut setup = Setup::new("setup_chuck_guard", "Chuck Guard", WorkOffsetSlot::G54);
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(40.0),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.chuck_end_positive = chuck_pos;
        setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

        let sk = make_centered_rect_sketch(
            "sk_chuck_hit",
            "Chuck Hit",
            &setup.id,
            x_center,
            0.0,
            14.0,
            14.0,
        );
        let sketches = vec![sk];

        let mut op_wrap = Operation::new("op_wrap_hit", "Wrap Chuck Hit", OperationKind::Pocket2D);
        op_wrap.tool_id = Some(flat_6mm.id.clone());
        op_wrap.selections.push(sketch_layer_all("sk_chuck_hit"));
        op_wrap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_wrap.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op_wrap.rotary = OperationRotaryMode::WrapCylinder {
            wrap_radius: ParamLength::from_mm(20.0),
            axial_offset: ParamLength::from_mm(0.0),
            angle_offset_deg: 0.0,
        };

        let mut op_idx = op_wrap.clone();
        op_idx.id = "op_idx_hit".to_string();
        op_idx.name = "Indexed Chuck Hit".to_string();
        op_idx.rotary = OperationRotaryMode::Indexed3Plus1 {
            angle_deg: idx_angle,
        };

        let end_lbl = if chuck_pos { "+U" } else { "-U" };
        cases.push((
            setup.clone(),
            sketches.clone(),
            op_wrap,
            format!("WrapCylinder ({end_lbl} chuck)"),
        ));
        cases.push((
            setup,
            sketches,
            op_idx,
            format!("Indexed3Plus1 ({end_lbl} chuck)"),
        ));
    }

    world.cam_rotary.chuck_guard_cases = Some(ChuckGuardCasesState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        cases,
        results: Vec::new(),
    });
    Ok(())
}

fn apply_over_360_wrapped_contour(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6mm.id.clone();

    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 22.0, 1.0);
    let circ = std::f64::consts::TAU * wrap_r;
    let over_factor = world.rng.f64_step("over_wrap_factor", 1.15, 1.35, 0.05);
    let wide_h = circ * over_factor;
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.2, 2.0, 0.2);

    let setup_id = {
        let setup = active_setup_mut(world)?;
        setup.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(2.0 * wrap_r),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        setup.id.clone()
    };

    let sk = make_centered_rect_sketch(
        "sk_wide",
        "Over 360 Wrap",
        &setup_id,
        0.0,
        0.0,
        12.0,
        wide_h,
    );
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.project_name = "Over 360 Wrap".to_string();
        project.ensure_tool_embedded(&flat_6mm);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.selections = vec![sketch_layer_all("sk_wide")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    Ok(())
}

fn apply_cusp_height_rotary_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc_4ax, stl_4ax) = active_doc_and_stl(world)?;
    let ball_6 = find_starter_ball_endmill(6.0)?;
    let cusp = world.rng.f64_step("cusp_height_mm", 0.014, 0.018, 0.002);
    let gouge_tol = world
        .rng
        .f64_step("gouge_tolerance_mm", 0.025, 0.035, 0.005);
    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.0, 0.5);
    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 22.0, 2.0);

    let mut setup_4ax = Setup::new("s_4ax_cusp", "4-Axis Quality", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    setup_4ax.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_4ax.rotary.chuck_diameter = ParamLength::from_mm(65.0);

    let mut op_4ax = Operation::new(
        "op_4ax_fin",
        "4-Axis Helical Finish (Cusp)",
        OperationKind::Rotary4AxisSim,
    );
    op_4ax.tool_id = Some(ball_6.id.clone());
    op_4ax.passes.multiple_depths = false;
    op_4ax.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        max_tilt_deg: 18.0,
        tilt_smoothing_window: 3,
        use_cusp_height: true,
        cusp_height: ParamLength::from_mm(cusp),
        stepover: ParamLength::from_mm(1.5),
        axial_boundary: RotaryAxialBoundaryConfig {
            axial_margin_start: ParamLength::from_mm(11.0),
            axial_margin_end: ParamLength::from_mm(11.0),
            ..Default::default()
        },
        ..Default::default()
    }));

    let stl_2lin = sample_rotary_shaft_stl_bytes();
    let doc_2lin =
        load_mesh_cad_document("rotary_shaft.stl", &stl_2lin, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let mut setup_2lin = Setup::new("s_2lin_cusp", "2-Linear Quality", WorkOffsetSlot::G54);
    setup_2lin.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_2lin.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_2lin.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_2lin.rotary.axis = RotaryAxisKind::XAxis;
    setup_2lin.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_2lin.rotary.chuck_diameter = ParamLength::from_mm(65.0);

    let mut op_2lin = Operation::new(
        "op_2lin_fin",
        "Rotary 2-Linear Finish (Cusp)",
        OperationKind::Rotary2Linear,
    );
    op_2lin.tool_id = Some(ball_6.id.clone());
    op_2lin.passes.multiple_depths = false;
    if let StrategyParams::Rotary2Linear(p) = op_2lin.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(cusp);
        p.stepover = ParamLength::from_mm(1.5);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
    }

    world.cam_rotary.rotary_cusp_quality = Some(RotaryCuspQualityState {
        doc_4ax,
        stl_4ax,
        doc_2lin,
        stl_2lin,
        tool: ball_6,
        setup_4ax_cfg: setup_4ax,
        setup_2lin_cfg: setup_2lin,
        op_4ax,
        op_2lin,
        gouge_tol_mm: gouge_tol,
        proj_4ax: None,
        cache_4ax: ToolpathCache::new(8),
        proj_2lin: None,
        cache_2lin: ToolpathCache::new(8),
        metrics_4ax: None,
        metrics_2lin: None,
    });
    Ok(())
}

fn apply_rotary_turning_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 46.0, 1.0);
    let cut_r = world.rng.f64_step("turn_radius_mm", 18.5, 19.5, 0.5);
    let tight_tol = world.rng.f64_step("tight_tol_mm", 0.01, 0.02, 0.005);
    let loose_tol = world.rng.f64_step("loose_tol_mm", 3.0, 6.0, 1.0);

    let mut setup = Setup::new("s_shaft_err", "Rotary Shaft Error", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;

    let mut b = ToolpathBuilder::new("op_turn");
    b.rotary_rapid_to(DVec3::new(-10.0, 0.0, 30.0), 0.0);
    b.rotary_linear_to(
        DVec3::new(-10.0, 0.0, cut_r),
        0.0,
        400.0,
        cut_r,
        MotionRole::Plunge,
    );
    b.rotary_linear_to(
        DVec3::new(10.0, 0.0, cut_r),
        360.0,
        800.0,
        cut_r,
        MotionRole::Cut,
    );
    b.rotary_rapid_to(DVec3::new(10.0, 0.0, 30.0), 360.0);
    let tp = b.finish();

    world.cam_rotary.rotary_metrology = Some(RotaryMetrologyState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        setup_cfg: setup,
        toolpath: tp,
        op_name: "Rotary Rough".to_string(),
        tight_tol_mm: tight_tol,
        loose_tol_mm: loose_tol,
        proj: None,
        report: None,
        tight_report: None,
        loose_report: None,
    });
    Ok(())
}

fn apply_box_stock_spiral_roughing(world: &mut BddWorld) -> Result<(), StepError> {
    let (doc, stl) = active_doc_and_stl(world)?;
    let tool = make_flat_3175_tool("t_flat_box_rot", 1);

    let max_stepdown = world.rng.f64_step("box_stepdown_mm", 1.8, 2.2, 0.2);
    let stepover = world.rng.f64_step("box_stepover_mm", 2.0, 2.4, 0.2);
    let r_stock = 20.0_f64.hypot(20.0);

    let make_setup = |id: &str, mode: RotaryDriveMode| {
        let mut s = Setup::new(id, "Box Stock Rotary Crankshaft", WorkOffsetSlot::G54);
        s.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        s.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        s.rotary.mode = mode;
        s.rotary.axis = RotaryAxisKind::XAxis;
        s.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        s
    };

    let mut op_2l = Operation::new(
        "op_box_2l",
        "Box Rough 2-Linear",
        OperationKind::Rotary2Linear,
    );
    op_2l.tool_id = Some(tool.id.clone());
    op_2l.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_2l.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_2l.passes.multiple_depths = true;
    op_2l.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op_2l.passes.even_stepdowns = false;
    if let StrategyParams::Rotary2Linear(p) = op_2l.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    let mut op_4a = Operation::new(
        "op_box_4a",
        "Box Rough 4-Axis Sim",
        OperationKind::Rotary4AxisSim,
    );
    op_4a.tool_id = Some(tool.id.clone());
    op_4a.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4a.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_4a.passes.multiple_depths = true;
    op_4a.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op_4a.passes.even_stepdowns = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_4a.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 12.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    world.cam_rotary.rotary_box_stock = Some(RotaryBoxStockState {
        doc,
        stl_bytes: stl,
        tool,
        setup_2l: make_setup("s_box_2l", RotaryDriveMode::TwoLinearPlusRotary),
        setup_4a: make_setup("s_box_4a", RotaryDriveMode::Simultaneous4Axis),
        op_2l,
        op_4a,
        r_stock_mm: r_stock,
        max_stepdown_mm: max_stepdown,
        stepover_mm: stepover,
        proj_2l: None,
        cache_2l: ToolpathCache::new(8),
        first_cut_z_2l: 0.0,
        first_cut_z_4a: 0.0,
        turns_2l: 0.0,
        turns_4a: 0.0,
        plunges_2l: 0,
        plunges_4a: 0,
        sim_removed_mm3: 0.0,
    });
    Ok(())
}

fn apply_eccentric_multi_depth_roughing(world: &mut BddWorld) -> Result<(), StepError> {
    let rough_stepdown = world.rng.f64_step("ecc_rough_stepdown_mm", 3.0, 3.6, 0.3);
    let rough_tool = make_flat_3175_tool("t_flat_ecc", 1);
    let tool_id = rough_tool.id.clone();

    {
        let setup = active_setup_mut(world)?;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    }
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&rough_tool);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(rough_stepdown);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.4);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(2.2);
        p.use_cusp_height = false;
    }
    Ok(())
}

fn apply_eccentric_auto_tilt_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let cusp = world.rng.f64_step("ecc_cusp_mm", 0.04, 0.05, 0.005);
    let finish_tool = make_ball_3175_tool("t_ball_ecc", 2);
    let tool_id = finish_tool.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&finish_tool);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.axial_boundary = RotaryAxialBoundaryConfig {
            axial_boundary_mode: RotaryAxialBoundaryMode::ModelBounds,
            axial_containment: ToolContainmentMode::ToolCenterOnBoundary,
            ..Default::default()
        };
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(cusp);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    world.cam_rotary.rotary_offaxis_reach = Some(RotaryOffAxisReachState::default());
    Ok(())
}

fn apply_rotary_advisor_and_cycle_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, parity_stl) = active_doc_and_stl(world)?;
    let machine = builtin_carvera_air_machine();
    let flat_tool = make_flat_3175_tool("t_flat_adv_rot", 1);
    let ball_tool = make_ball_3175_tool("t_ball_adv_rot", 2);
    let ball_6 = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("adv_rot_diam_mm", 36.0, 40.0, 2.0);
    let parity_stepover = world.rng.f64_step("parity_stepover_mm", 4.0, 5.0, 0.5);

    let make_rotary_setup = |id: &str| {
        let mut s = Setup::new(id, "Rotary Advisor Setup", WorkOffsetSlot::G54);
        s.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        s.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(stock_diam),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        s.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        s.rotary.axis = RotaryAxisKind::XAxis;
        s.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        s
    };

    let mut op_rough = Operation::new("op_adv_rough", "Rotary Rough", OperationKind::Rotary2Linear);
    op_rough.tool_id = Some(flat_tool.id.clone());
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(0.45);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.35);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.35);
    op_rough.feed_overrides.spindle_rpm = Some(12_000.0);
    op_rough.feed_overrides.cutting_feed_mm_min = Some(500.0);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(1.0);
        p.use_cusp_height = false;
    }

    let mut op_finish = Operation::new(
        "op_adv_finish",
        "Rotary Finish",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(ball_tool.id.clone());
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_finish.passes.multiple_depths = false;
    op_finish.feed_overrides.spindle_rpm = Some(12_000.0);
    op_finish.feed_overrides.cutting_feed_mm_min = Some(600.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.6);
        p.use_cusp_height = false;
    }

    let parity_model_ref = Some(("helical_flute_shaft.stl", parity_stl.as_slice()));

    let mut proj_preceded = make_single_setup_project(
        "Rotary Advisor Preceded",
        parity_model_ref,
        make_rotary_setup("s_prec"),
        Vec::new(),
        vec![flat_tool, ball_tool.clone()],
        vec![op_rough, op_finish.clone()],
    );
    proj_preceded.machine_id = Some(machine.id.clone());
    proj_preceded.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));

    let mut proj_unroughed = make_single_setup_project(
        "Rotary Advisor Unroughed",
        parity_model_ref,
        make_rotary_setup("s_unr"),
        Vec::new(),
        vec![ball_tool],
        vec![op_finish],
    );
    proj_unroughed.machine_id = Some(machine.id.clone());
    proj_unroughed.workpiece_material =
        Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));

    let ball_6_id = ball_6.id.clone();
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&ball_6);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(ball_6_id);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(4.0);
    if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm(parity_stepover);
        p.use_cusp_height = false;
    }

    world.cam_rotary.sim_both_engines = false;
    world.cam_rotary.rotary_advisor_parity = Some(RotaryAdvisorParityState {
        machine,
        proj_preceded,
        proj_unroughed,
        rep_preceded: None,
        rep_unroughed_before: None,
        rep_unroughed_after: None,
        unroughed_multi_depths_after: false,
    });
    Ok(())
}

fn make_box_stub_setup(y_pad_pos: f64, y_pad_neg: f64, z_pad: f64) -> Setup {
    let mut setup = Setup::new("s_stub_rot", "Rotary Box + Stub", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_neg_x: ParamLength::from_mm(8.0),
        side_pos_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(y_pad_pos),
        side_neg_y: ParamLength::from_mm(y_pad_neg),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(z_pad),
        bottom_offset_z: ParamLength::from_mm(z_pad),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    setup
}

fn apply_polar_void_and_stub_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let (ecc_doc, ecc_stl) = active_doc_and_stl(world)?;
    let pin_y = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.eccentric_pin_y_mm)
        .unwrap_or(10.0);
    let flat_6 = find_starter_flat_endmill(5.5, 6.5)?;
    let stub_r = world.rng.f64_step("stub_shaft_r_mm", 11.5, 12.5, 0.5);

    let y_max = (0.5 * pin_y + 11.0).max(pin_y + 5.0);
    let y_min = (-8.0_f64).min(0.5 * pin_y - 11.0);
    let ecc_setup = make_box_stub_setup((20.0 - y_max).max(1.0), (20.0 + y_min).max(1.0), 9.0);
    let mut op_air = Operation::new("op_air", "Rotary Air Check", OperationKind::Rotary2Linear);
    op_air.tool_id = Some(flat_6.id.clone());
    op_air.feed_overrides.spindle_rpm = Some(12_000.0);
    let ecc_proj = make_single_setup_project(
        "Eccentric Polar Warning",
        Some(("ecc_void.stl", ecc_stl.as_slice())),
        ecc_setup,
        Vec::new(),
        vec![flat_6.clone()],
        vec![op_air],
    );
    let mut b_air = ToolpathBuilder::new("op_air");
    b_air.rotary_rapid_to(DVec3::new(30.0, 0.0, 35.0), 0.0);
    b_air.rotary_linear_to(
        DVec3::new(40.0, 0.0, 35.0),
        90.0,
        800.0,
        35.0,
        MotionRole::Cut,
    );
    let ecc_air_tp = b_air.finish();

    let mut stub_tris = Vec::new();
    push_x_cylinder_tris(&mut stub_tris, 8.0, 60.0, 0.0, 0.0, stub_r, 64);
    let stub_stl = encode_binary_stl("bdd_stub_shaft", &stub_tris);
    let stub_doc =
        load_mesh_cad_document("stub_shaft.stl", &stub_stl, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load stub_shaft: {e}")))?;

    let pad = 20.0 - stub_r;
    let stub_setup = make_box_stub_setup(pad, pad, pad);
    let mut op_turn = Operation::new("op_turn", "Rotary Turn Part", OperationKind::Rotary2Linear);
    op_turn.tool_id = Some(flat_6.id.clone());
    op_turn.feed_overrides.spindle_rpm = Some(12_000.0);
    let stub_proj = make_single_setup_project(
        "Stubbed Shaft Metrology",
        Some(("stub_shaft.stl", stub_stl.as_slice())),
        stub_setup,
        Vec::new(),
        vec![flat_6],
        vec![op_turn],
    );

    let mut b_turn = ToolpathBuilder::new("op_turn");
    b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), 0.0);
    let mut cur_deg = 0.0_f64;
    for &z in &[24.0, 18.0, stub_r] {
        b_turn.rotary_linear_to(DVec3::new(11.0, 0.0, z), cur_deg, 600.0, z, MotionRole::Cut);
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(11.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        let n_revs = 18usize;
        for rev in 0..n_revs {
            let x_next = 11.0 + 52.0 * ((rev + 1) as f64 / n_revs as f64);
            cur_deg += 360.0;
            b_turn.rotary_linear_to(
                DVec3::new(x_next, 0.0, z),
                cur_deg,
                1200.0,
                z,
                MotionRole::Cut,
            );
        }
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(63.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        b_turn.rotary_rapid_to(DVec3::new(63.0, 0.0, 32.0), cur_deg);
        b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), cur_deg);
    }
    let stub_turn_tp = b_turn.finish();

    world.cam_rotary.rotary_offaxis_metrology = Some(RotaryOffAxisMetrologyState {
        eccentric_doc: ecc_doc,
        eccentric_stl: ecc_stl,
        eccentric_proj: ecc_proj,
        eccentric_air_tp: ecc_air_tp,
        stub_doc,
        stub_stl,
        stub_proj,
        stub_turn_tp,
        polar_has_void_warn: false,
        polar_warn_mentions_tridexel: false,
        td_eccentric_has_void_warn: false,
        stub_td_report: None,
        stub_cyl_report: None,
    });
    Ok(())
}

fn apply_overhanging_roof_tslot_undercut(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("tslot_stock_x_mm", 64.0, 84.0, 4.0);
    let ly = world.rng.f64_step("tslot_stock_y_mm", 48.0, 64.0, 4.0);
    let lz = world.rng.f64_step("tslot_stock_z_mm", 22.0, 28.0, 2.0);
    let throat_width = world.rng.f64_step("tslot_throat_mm", 8.5, 9.5, 0.5);
    let slot_width = world.rng.f64_step("tslot_width_mm", 13.5, 14.5, 0.5);
    let slot_height = world.rng.f64_step("tslot_height_mm", 5.0, 6.0, 0.5);
    let bottom_depth = world.rng.f64_step("tslot_bottom_depth_mm", 13.0, 15.0, 0.5);

    let (mut project, doc, step_bytes) = build_plate_project_with_stock(
        "Volumetric Undercut Sim Project",
        "bdd_tslot_block.step",
        [lx, ly, lz],
        0.0,
        0.0,
        0.0,
    )?;
    world.set_primary_model_bytes("bdd_tslot_block.step", step_bytes);

    let slot_tool = project
        .tools
        .iter()
        .find(|t| {
            matches!(
                t.geometry,
                chip_tools::CutterGeometry::SlotMill { diameter_mm, .. }
                    if (diameter_mm - 12.0).abs() <= 1.0
            )
        })
        .cloned()
        .unwrap_or_else(|| slot_mill("bdd_tslot_12mm", 93, 12.0, 4.0, 5.0, 18.0));
    let tool_id = slot_tool.id.clone();
    let preset_id = slot_tool.presets.first().map(|p| p.id.clone());
    project.ensure_tool_embedded(&slot_tool);

    let half_x = 0.5 * lx;
    let mut sk = SketchLayer::new("sk_tslot_center", "T-Slot Centerline", "setup_1");
    sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    sk.entities.push(SketchEntityEntry {
        id: "e_center".to_string(),
        name: "Through T-Slot Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, 0.0),
            DVec2::new(half_x, 0.0),
        ])),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let mut op = Operation::new("op_tslot", "T-Slot Undercut", OperationKind::SlotUndercut);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_tslot_center".to_string(),
        entity_id: "e_center".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -bottom_depth);
    op.strategy = Some(StrategyParams::SlotUndercut(SlotUndercutParams {
        mode: SlotUndercutMode::TSlot,
        preset: SlotUndercutPreset::Custom,
        slot_width: ParamLength::from_mm(slot_width),
        throat_width: ParamLength::from_mm(throat_width),
        slot_height: ParamLength::from_mm(slot_height),
        radial_stepover: ParamLength::from_mm(1.5),
        axial_stepdown: ParamLength::from_mm(3.0),
        finish_allowance: ParamLength::from_mm(0.0),
        entry_mode: UndercutEntryMode::OpenEnd,
        entry_extension: ParamLength::from_mm(8.0),
        ..Default::default()
    }));
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(doc);
    world.simulation.part_size_xyz_mm = [lx, ly, lz];
    world.simulation.undercut_throat_width_mm = throat_width;
    world.simulation.undercut_slot_width_mm = slot_width;
    world.simulation.undercut_bottom_z_wcs = -bottom_depth;
    world.simulation.undercut_slot_height_mm = slot_height;

    // Declarative volumetric Z-ray probes verifying overhanging roof preservation above wings.
    let wing_y = 0.25 * (throat_width + slot_width);
    world.cursor.sim_plan.probe_rays = vec![
        (DVec3::new(0.0, wing_y, -100.0), DVec3::Z),
        (DVec3::new(0.0, -wing_y, -100.0), DVec3::Z),
        (DVec3::new(-8.0, wing_y, -100.0), DVec3::Z),
        (DVec3::new(8.0, -wing_y, -100.0), DVec3::Z),
    ];
    Ok(())
}

fn apply_indexed_open_flat_preserving_stubs(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [
        part_len_x,
        part_w_y,
        part_h_z,
        stub_len_x,
        cross_margin_y,
        _top_cut_depth_z,
    ] = features
        .rotary_stub_bar_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.rotary_stub_bar_spec".to_string()))?;

    let top_z_model = 0.5 * part_h_z;
    let top_binding = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let top_face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - top_z_model).abs() < 0.05
                )
            })
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "missing top planar flat face at Z={top_z_model:.2}"
                ))
            })?;
        doc.bind_face(top_face.id)
            .ok_or_else(|| StepError::Execution("bind stubbed rotary bar top face".to_string()))?
    };

    let open_overhang = world.rng.f64_step("stub_open_overhang_mm", 0.6, 1.2, 0.2);
    let tool_d = world
        .cursor
        .op_params((setup_idx, op_idx))
        .and_then(|p| p.tool_radius_mm)
        .map_or(6.0, |r| 2.0 * r);
    let tool_r = 0.5 * tool_d;

    {
        let setup = active_setup_mut(world)?;
        setup.rotary.mode = RotaryDriveMode::Indexed3Plus1;
        setup.rotary.axis = RotaryAxisKind::XAxis;
        setup.rotary.chuck_end_positive = false;
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    }

    let op = active_op_mut(world)?;
    op.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 0.0 };
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: top_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.treat_outer_boundary_as_open = false;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.open_edge_overhang = ParamLength::from_mm(open_overhang);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(0.25);
    }

    let stock_half_x = 0.5 * part_len_x + stub_len_x;
    let stock_half_y = 0.5 * part_w_y + cross_margin_y;
    let stub_probe_x = 0.5 * part_len_x + 0.65 * stub_len_x;
    let z_origin = -(stock_half_y + 5.0);

    world.cursor.sim_plan.preferred_engine = Some(chip_sim::SimEngineKind::TriDexel);
    world.cursor.sim_plan.preferred_resolution = Some(chip_sim::SimResolution::Standard);
    world.cursor.sim_plan.probe_rays = vec![
        // 0: -X (chuck-side) axial holding stub — must retain full bar height
        (DVec3::new(-stub_probe_x, 0.0, z_origin), DVec3::Z),
        // 1: +X (tailstock-side) axial holding stub — must retain full bar height
        (DVec3::new(stub_probe_x, 0.0, z_origin), DVec3::Z),
        // 2: central machined flat — must be cleared down to top_z_model
        (DVec3::new(0.0, 0.0, z_origin), DVec3::Z),
        // 3..5: cross-axis bar corners (±Y) — must be cleared down to top_z_model
        (DVec3::new(0.0, -(stock_half_y - 1.0), z_origin), DVec3::Z),
        (DVec3::new(0.0, stock_half_y - 1.0, z_origin), DVec3::Z),
    ];

    world.cursor.tag_op(
        crate::context::OpTag::IndexedOpenFlatStubs,
        setup_idx,
        op_idx,
    );
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(tool_r);
    params.region_size_xy_mm = Some(DVec2::new(part_len_x, part_w_y));
    params.stock_half_xy_mm = Some(DVec2::new(stock_half_x, stock_half_y));
    params.open_edge_overhang_mm = Some(open_overhang);
    Ok(())
}
