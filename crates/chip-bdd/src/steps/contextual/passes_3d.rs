//! Contextual `Given` pass modifiers for 3D surfacing, undercuts, 3D edge deburring,
//! operation lifecycle, feedrate optimization, and Machinability Advisor (`cam_3d`).

use chip_cad::OrientedEdgeUse;
use chip_cam::{
    BoxAnchor27, DovetailMode, EntryStrategy, FeedOptimizationConfig, FixedBoxXyAlign,
    FixedBoxZAlign, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryMode,
    OperationKind, ParallelCutDirection, PocketStrategyKind, RestMachiningConfig,
    RestMachiningMode, RetractPolicy, SlotUndercutMode, StockConfig, StrategyParams,
    ToolContainmentMode, UndercutEntryMode, WaterlineOrderMode, WcsOriginMode,
};
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CutterGeometry, MILD_STEEL_1018_ID, ProjectMaterialSelection,
};

use crate::{
    builders::{
        geometry::open_polyline,
        tools::{ball_endmill, chamfer_mill, dovetail_cutter, flat_endmill, slot_mill},
        world_context::{active_op_mut, active_setup_mut},
    },
    context::OpTag,
    registry::StepError,
    steps::{
        cam_3d::{
            DeburrWallClearanceState, FeedOptComparisonState, MachinabilityAdvisorState,
            OperationLifecycleState, UndercutOpenAirState,
        },
        params::{
            Adaptive3DRoughingModifier, FinishingPassModifier, UndercutDeburrModifier,
            WaterlinePassModifier,
        },
    },
    world::BddWorld,
};

/// Dispatches 3D Adaptive roughing [`Adaptive3DRoughingModifier`] variants.
pub(super) fn apply_adaptive_3d_roughing_modifier(
    world: &mut BddWorld,
    modifier: Adaptive3DRoughingModifier,
) -> Result<(), StepError> {
    match modifier {
        Adaptive3DRoughingModifier::CoarseOnlyNoFlatsAdaptive3D => {
            apply_coarse_only_no_flats_adaptive_3d(world)
        }
        Adaptive3DRoughingModifier::FineStepupAndDetectFlatsAdaptive3D => {
            apply_fine_stepup_and_detect_flats_adaptive_3d(world)
        }
        Adaptive3DRoughingModifier::EnclosedCavityHelicalFullClearance => {
            apply_enclosed_cavity_helical_full_clearance(world)
        }
        Adaptive3DRoughingModifier::FullClearingAdaptive3D => {
            apply_full_clearing_adaptive_3d(world)
        }
        Adaptive3DRoughingModifier::AnalyticalPreviousToolRestAdaptive3D => {
            apply_analytical_previous_tool_rest_adaptive_3d(world)
        }
    }
}

/// Dispatches 3D Waterline [`WaterlinePassModifier`] variants.
pub(super) fn apply_waterline_pass_modifier(
    world: &mut BddWorld,
    modifier: WaterlinePassModifier,
) -> Result<(), StepError> {
    match modifier {
        WaterlinePassModifier::UniformStepdownNoFlats => {
            apply_uniform_stepdown_no_flats_waterline(world)
        }
        WaterlinePassModifier::AdaptiveCuspAndDetectFlats => {
            apply_adaptive_cusp_and_detect_flats_waterline(world)
        }
        WaterlinePassModifier::UniformEvenStepdown => apply_uniform_even_stepdown_waterline(world),
        WaterlinePassModifier::UniformUnevenStepdown => {
            apply_uniform_uneven_stepdown_waterline(world)
        }
        WaterlinePassModifier::SteepWallsOnly => apply_steep_walls_only_waterline(world),
        WaterlinePassModifier::ExcludedSlopeBand => apply_excluded_slope_band_waterline(world),
        WaterlinePassModifier::ByLevelClimb => apply_by_level_climb_waterline(world),
        WaterlinePassModifier::ByDepthRegionConventional => {
            apply_by_depth_region_conventional_waterline(world)
        }
    }
}

/// Dispatches 3D finishing/gouge/lifecycle/feed-opt [`FinishingPassModifier`] variants.
pub(super) fn apply_finishing_3d_pass_modifier(
    world: &mut BddWorld,
    modifier: FinishingPassModifier,
) -> Result<(), StepError> {
    match modifier {
        FinishingPassModifier::PositiveGougeTolerance => apply_positive_gouge_tolerance(world),
        FinishingPassModifier::LifecyclePregeneratedExtra => {
            apply_lifecycle_pregenerated_extra(world)
        }
        FinishingPassModifier::CornerAndConcaveArcPocket => {
            apply_corner_and_concave_arc_pocket(world)
        }
        FinishingPassModifier::AggressiveLowPowerCut => apply_aggressive_low_power_cut(world),
        FinishingPassModifier::WaterlineRampedWithStockAllowance => {
            apply_waterline_ramped_with_stock_allowance(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 3D finishing pass modifier `{other:?}`"
        ))),
    }
}

/// Dispatches 3D undercut/deburr [`UndercutDeburrModifier`] variants.
pub(super) fn apply_undercut_deburr_3d_modifier(
    world: &mut BddWorld,
    modifier: UndercutDeburrModifier,
) -> Result<(), StepError> {
    match modifier {
        UndercutDeburrModifier::ShelfWallClearance => apply_shelf_wall_clearance(world),
        UndercutDeburrModifier::OpenEndedUndercut => apply_open_ended_undercut(world),
        UndercutDeburrModifier::UndersideBackChamfer => apply_underside_back_chamfer(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 3D undercut/deburr modifier `{other:?}`"
        ))),
    }
}

fn apply_positive_gouge_tolerance(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_d = world.rng.f64_step("ball_nose_diameter_mm", 3.0, 6.0, 1.0);
    let gouge_tol = world.rng.f64_step("gouge_tolerance_mm", 0.03, 0.06, 0.01);

    let ball = ball_endmill("ctx_ball_finish", 1, ball_d)
        .flute_length(16.0)
        .stickout(30.0)
        .overall_length(55.0)
        .build();
    let ball_id = ball.id.clone();
    let ball_preset = ball.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&ball);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(ball_id);
    op.preset_id = ball_preset;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm((ball_d * 0.20).clamp(0.5, 1.2));
        p.cut_direction = ParallelCutDirection::ZigZag;
    }

    drop(op);
    world.cursor.sim_plan.gouge_tolerance_override_mm = Some(gouge_tol);
    Ok(())
}

fn apply_shelf_wall_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, _op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [wall_w, shelf_h, wall_h] = features
        .stepped_wall_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_wall_spec".to_string()))?;

    let cutter_d = world.rng.f64_step("s3_chamfer_d_mm", 6.0, 8.0, 2.0);
    let chamfer_w = world.rng.f64_step("s3_chamfer_w_mm", 0.4, 0.7, 0.1);
    let tip_offset = world.rng.f64_step("s3_tip_offset_mm", 0.5, 0.8, 0.1);
    let wall_clear = world.rng.f64_step("s3_wall_clearance_mm", 0.10, 0.20, 0.05);

    let (wall_x_wcs, wall_top_z_wcs, shelf_z_wcs, edge_id, edge_binding, body_id) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        let resolved = setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve stepped deburr setup: {e}")))?;
        let wall_pt = resolved
            .frame
            .world_to_local_point(DVec3::new(wall_w, 0.0, wall_h));
        let shelf_pt = resolved
            .frame
            .world_to_local_point(DVec3::new(wall_w, 0.0, shelf_h));

        let target_edge = doc
            .edges
            .iter()
            .find(|edge| {
                let b_min = resolved.frame.world_to_local_point(edge.aabb_mm.min);
                let b_max = resolved.frame.world_to_local_point(edge.aabb_mm.max);
                let z_lo = b_min.z.min(b_max.z);
                let z_hi = b_min.z.max(b_max.z);
                let x_lo = b_min.x.min(b_max.x);
                let x_hi = b_min.x.max(b_max.x);
                let y_lo = b_min.y.min(b_max.y);
                let y_hi = b_min.y.max(b_max.y);
                (z_lo - shelf_pt.z).abs() < 0.05
                    && (z_hi - shelf_pt.z).abs() < 0.05
                    && (x_lo - wall_pt.x).abs() < 0.05
                    && (x_hi - x_lo) > 15.0
                    && (y_hi - y_lo) < 0.05
                    && y_lo.abs() < 0.05
            })
            .ok_or_else(|| {
                StepError::Execution("failed to locate stepped shelf edge meeting wall".to_string())
            })?;
        let edge_binding = doc
            .bind_edge(target_edge.id)
            .ok_or_else(|| StepError::Execution("failed to bind stepped shelf edge".to_string()))?;
        let body_id = doc
            .bodies
            .first()
            .map(|b| b.id)
            .ok_or_else(|| StepError::Execution("missing CAD body for deburr".to_string()))?;
        (
            wall_pt.x,
            wall_pt.z,
            shelf_pt.z,
            target_edge.id,
            edge_binding,
            body_id,
        )
    };

    let tool = chamfer_mill("ctx_s3_chamfer", 1, cutter_d, 90.0)
        .flutes(4)
        .flute_length(0.5 * cutter_d + 2.0)
        .stickout(24.0)
        .overall_length(50.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::OpenChain {
        body_id,
        start_edge: edge_binding.clone(),
        end_edge: edge_binding,
        resolved_edges: vec![OrientedEdgeUse {
            edge_id,
            forward: true,
        }],
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = false;
        p.chamfer_width = ParamLength::from_mm(chamfer_w);
        p.tip_offset = ParamLength::from_mm(tip_offset);
        p.wall_clearance = ParamLength::from_mm(wall_clear);
        p.edge_extension = ParamLength::from_mm(0.0);
    }

    drop(op);
    world.cam_3d.deburr_wall = Some(DeburrWallClearanceState {
        wall_x_wcs,
        wall_top_z_wcs,
        shelf_top_z_wcs: shelf_z_wcs,
        wall_clearance_mm: wall_clear,
        chamfer_width_mm: chamfer_w,
        tip_offset_mm: tip_offset,
        cutter_diameter_mm: cutter_d,
    });
    Ok(())
}

fn apply_open_ended_undercut(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_kind = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active undercut op".to_string()))?;

    // Initialize shared centered box stock on the first open-ended undercut op in this setup.
    let (half_x, setup_id) = if let Some(ref st) = world.cam_3d.undercut_open_air {
        let sid = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        (st.stock_half_x_mm, sid)
    } else {
        let lx = world.rng.f64_step("s4_stock_x_mm", 80.0, 110.0, 10.0);
        let ly = world.rng.f64_step("s4_stock_y_mm", 70.0, 90.0, 10.0);
        let lz = world.rng.f64_step("s4_stock_z_mm", 22.0, 28.0, 2.0);
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(lx),
            depth_y: ParamLength::from_mm(ly),
            height_z: ParamLength::from_mm(lz),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        let sid = setup.id.clone();
        drop(setup);
        world.cam_3d.undercut_open_air = Some(UndercutOpenAirState {
            stock_half_x_mm: 0.5 * lx,
            stock_top_z_wcs: 0.0,
            tslot_tool_r_mm: 0.0,
            dovetail_tool_r_mm: 0.0,
        });
        (0.5 * lx, sid)
    };

    let entry_mode = world
        .rng
        .pick(
            "s4_entry_mode",
            &[
                UndercutEntryMode::OpenEnd,
                UndercutEntryMode::BothEndsThrough,
            ],
        )
        .copied()
        .unwrap_or(UndercutEntryMode::OpenEnd);

    let sk_id = format!("sk_open_undercut_{}_{}", setup_idx + 1, op_idx + 1);
    let y_line = if op_kind == OperationKind::SlotUndercut {
        -15.0
    } else {
        15.0
    };
    let mut sk = SketchLayer::new(&sk_id, "Undercut Centerline", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_axis".to_string(),
        name: "Undercut Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-half_x, y_line),
            DVec2::new(half_x, y_line),
        ])),
    });
    sk.rebuild_regions(None);

    match op_kind {
        OperationKind::SlotUndercut => {
            let tslot_tool_d = world.rng.f64_step("s4_tslot_tool_d_mm", 10.0, 12.0, 2.0);
            let tslot_width =
                tslot_tool_d + world.rng.f64_step("s4_tslot_extra_w_mm", 2.0, 3.0, 0.5);
            let tslot_throat = world.rng.f64_step("s4_tslot_throat_w_mm", 8.0, 9.0, 0.5);
            let tslot_neck_d = (tslot_throat - (tslot_width - tslot_tool_d) - 1.5).clamp(4.0, 5.5);
            let tslot_height = world.rng.f64_step("s4_tslot_height_mm", 5.0, 6.5, 0.5);
            let tslot_depth = world.rng.f64_step("s4_tslot_depth_mm", 12.0, 15.0, 1.0);

            let tool = slot_mill(
                "ctx_s4_tslot",
                1,
                tslot_tool_d,
                3.5,
                tslot_neck_d,
                tslot_depth + 4.0,
            );
            let tool_id = tool.id.clone();
            let preset_id = tool.presets.first().map(|p| p.id.clone());

            {
                let mut project = world.edit_project_doc()?;
                project.ensure_tool_embedded(&tool);
                project.sketches.push(sk);
            }

            let mut op = active_op_mut(world)?;
            op.tool_id = Some(tool_id);
            op.preset_id = preset_id;
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "ent_axis".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -tslot_depth);
            if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
                p.mode = SlotUndercutMode::TSlot;
                p.slot_width = ParamLength::from_mm(tslot_width);
                p.throat_width = ParamLength::from_mm(tslot_throat);
                p.slot_height = ParamLength::from_mm(tslot_height);
                p.entry_mode = entry_mode;
                p.entry_extension = ParamLength::from_mm(0.5 * tslot_tool_d + 2.5);
            }
            drop(op);
            if let Some(st) = world.cam_3d.undercut_open_air.as_mut() {
                st.tslot_tool_r_mm = 0.5 * tslot_tool_d;
            }
            Ok(())
        }
        OperationKind::Dovetail => {
            let dove_angle = world
                .rng
                .pick("s4_dovetail_angle_deg", &[45.0_f64, 60.0_f64])
                .copied()
                .unwrap_or(60.0);
            let dove_depth = world.rng.f64_step("s4_dovetail_depth_mm", 3.5, 4.5, 0.5);
            let dove_tool_d = (2.0 * dove_depth / dove_angle.to_radians().tan() + 6.5).ceil();
            let dove_top_d =
                CutterGeometry::dovetail_top_diameter_mm(dove_tool_d, dove_angle, dove_depth, 0.2);
            let dove_throat = (dove_top_d + 2.0).ceil();
            let dove_neck_d = (dove_top_d - 1.5).max(3.5);
            let dove_bottom_z = -(dove_depth + 6.0);

            let tool = dovetail_cutter(
                "ctx_s4_dove",
                2,
                dove_tool_d,
                dove_angle,
                dove_depth + 1.0,
                dove_neck_d,
                dove_bottom_z.abs() + 4.0,
            );
            let tool_id = tool.id.clone();
            let preset_id = tool.presets.first().map(|p| p.id.clone());

            {
                let mut project = world.edit_project_doc()?;
                project.ensure_tool_embedded(&tool);
                project.sketches.push(sk);
            }

            let mut op = active_op_mut(world)?;
            op.tool_id = Some(tool_id);
            op.preset_id = preset_id;
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "ent_axis".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, dove_bottom_z);
            if let StrategyParams::Dovetail(p) = op.strategy_mut() {
                p.mode = DovetailMode::InternalSlot;
                p.side_angle_deg = dove_angle;
                p.top_throat_width = ParamLength::from_mm(dove_throat);
                p.dovetail_depth = ParamLength::from_mm(dove_depth);
                p.entry_mode = entry_mode;
                p.entry_extension = ParamLength::from_mm(0.5 * dove_tool_d + 2.5);
            }
            drop(op);
            if let Some(st) = world.cam_3d.undercut_open_air.as_mut() {
                st.dovetail_tool_r_mm = 0.5 * dove_tool_d;
            }
            Ok(())
        }
        other => Err(StepError::InvalidParameter(format!(
            "open-ended-undercut requires slot-undercut or dovetail operation, got `{other:?}`"
        ))),
    }
}

fn apply_underside_back_chamfer(world: &mut BddWorld) -> Result<(), StepError> {
    let chamfer_w = world.rng.f64_step("lolli_deburr_w_mm", 0.4, 0.6, 0.1);
    let wall_clr = world.rng.f64_step("lolli_deburr_clr_mm", 0.12, 0.20, 0.04);
    let mut op = active_op_mut(world)?;
    if let StrategyParams::Deburr3D(p) = op.strategy_mut() {
        p.auto_detect_edges = true;
        p.chamfer_width = ParamLength::from_mm(chamfer_w);
        p.wall_clearance = ParamLength::from_mm(wall_clr);
        p.min_dihedral_angle_deg = 15.0;
        p.exclude_vertical_edges = true;
        p.allow_underside_back_chamfer = true;
    }
    Ok(())
}

fn apply_lifecycle_pregenerated_extra(world: &mut BddWorld) -> Result<(), StepError> {
    let extra_tnum = world.rng.u32_range("s9_extra_tnum", 7, 15);
    let extra_name = "Extra Top Facing Op".to_string();
    let extra_tool = flat_endmill("ctx_s9_extra", extra_tnum, 6.0)
        .flute_length(18.0)
        .build();
    let extra_tool_id = extra_tool.id.clone();
    let extra_preset = extra_tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&extra_tool);
    }

    {
        let mut op = active_op_mut(world)?;
        op.name = extra_name.clone();
        op.tool_id = Some(extra_tool_id);
        op.preset_id = extra_preset;
        op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    }

    // Ensure the upstream roughing pocket has positive radial stock to leave and multiple depths
    // so editing its stepdown invalidates both roughing and downstream rest machining cleanly.
    let active_setup_idx = world.active_setup_idx;
    world.with_project_setup(|project| {
        if let Some(setup) = project.setups.get_mut(active_setup_idx)
            && let Some(rough_op) = setup.operations.first_mut()
        {
            rough_op.passes.multiple_depths = true;
            rough_op.passes.max_stepdown = ParamLength::from_mm(2.5);
            rough_op.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
        }
    });

    let init_batch = crate::steps::common::generate_project_for_world(world, None, None)?;
    if !init_batch.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "initial lifecycle generation errors: {:?}",
            init_batch.errors
        )));
    }

    world.cam_3d.lifecycle = Some(OperationLifecycleState {
        suppressed_op_name: extra_name,
        suppressed_tool_number: extra_tnum,
        active_ops_generated_before_edit: false,
        suppressed_op_cached_before_edit: false,
    });
    Ok(())
}

fn apply_corner_and_concave_arc_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = world.rng.f64_step("s10_mill_d_mm", 4.0, 6.0, 2.0);
    let tool_r = 0.5 * tool_d;
    let nom_feed = world
        .rng
        .f64_step("s10_nom_feed_mm_min", 700.0, 1100.0, 100.0);
    let plunge_feed = world
        .rng
        .f64_step("s10_plunge_feed_mm_min", 200.0, 320.0, 40.0);
    let min_frac = world.rng.f64_step("s10_min_feed_frac", 0.35, 0.50, 0.05);
    let fillet_r = (2.6 * tool_r).max(tool_r + 2.5);

    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;

    let mill = flat_endmill("ctx_s10_mill", 1, tool_d)
        .flute_length(18.0)
        .build();
    let mill_id = mill.id.clone();
    let mill_preset = mill.presets.first().map(|p| p.id.clone());

    let hx = 18.0;
    let hy = 15.0;
    let r = fillet_r;
    let arc_center = DVec2::new(hx - r, hy - r);
    let poly = ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line {
                start: DVec2::new(-hx, -hy),
                end: DVec2::new(hx, -hy),
            },
            ArcSegment2D::Line {
                start: DVec2::new(hx, -hy),
                end: DVec2::new(hx, hy - r),
            },
            ArcSegment2D::Arc {
                start: DVec2::new(hx, hy - r),
                end: DVec2::new(hx - r, hy),
                center: arc_center,
                radius: r,
                ccw: true,
            },
            ArcSegment2D::Line {
                start: DVec2::new(hx - r, hy),
                end: DVec2::new(-hx, hy),
            },
            ArcSegment2D::Line {
                start: DVec2::new(-hx, hy),
                end: DVec2::new(-hx, -hy),
            },
        ],
        closed: true,
    };

    let sk_id = format!("sk_s10_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Corner & Arc Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_s10_pkt".to_string(),
        name: "Mixed Corner Arc Loop".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(poly),
    });
    sk.rebuild_regions(None);

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&mill);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(mill_id);
    op.preset_id = mill_preset;
    op.feed_overrides.cutting_feed_mm_min = Some(nom_feed);
    op.feed_overrides.plunge_feed_mm_min = Some(plunge_feed);
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "ent_s10_pkt".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.feed_optimization = FeedOptimizationConfig::default();
    op.linking.lead_in.enabled = false;
    op.linking.lead_out.enabled = false;
    op.linking.entry_mode = EntryStrategy::Plunge;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(0.55 * tool_d);
    }

    drop(op);
    world.cam_3d.feed_opt = Some(FeedOptComparisonState {
        nominal_cut_feed_mm_min: nom_feed,
        min_feed_fraction: min_frac,
        tool_radius_mm: tool_r,
        baseline_pocket: None,
        baseline_drill: None,
    });
    Ok(())
}

fn apply_aggressive_low_power_cut(world: &mut BddWorld) -> Result<(), StepError> {
    let low_power_machines: Vec<MachineDefinition> = builtin_machine_definitions()
        .into_iter()
        .filter(|m| m.spindle.power_watts.is_some_and(|w| w <= 350.0))
        .collect();
    let machine = world
        .rng
        .pick("s11_low_power_machine", &low_power_machines)
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("no built-in low-power machine profile found".to_string())
        })?;
    let material_id = world
        .rng
        .pick(
            "s11_workpiece_material",
            &[ALUMINUM_6061_T6_ID, MILD_STEEL_1018_ID],
        )
        .copied()
        .unwrap_or(ALUMINUM_6061_T6_ID);
    let tool_d = world.rng.f64_step("s11_tool_d_mm", 5.0, 6.0, 1.0);
    let aggressive_stepdown = world.rng.f64_step("s11_stepdown_mm", 3.0, 4.5, 0.5);
    let aggressive_feed = world.rng.f64_step("s11_feed_mm_min", 900.0, 1200.0, 100.0);
    let rpm =
        (machine.spindle.max_rpm * 0.7).clamp(machine.spindle.min_rpm, machine.spindle.max_rpm);
    world.rng.record_param("s11_rpm", format!("{rpm:.1}"));

    let tool = flat_endmill("ctx_s11_flat", 1, tool_d)
        .flute_length(16.0)
        .build();
    let tool_id = tool.id.clone();

    {
        let mut project = world.edit_project_doc()?;
        project.machine_id = Some(machine.id.clone());
        project.workpiece_material = Some(ProjectMaterialSelection::builtin(material_id));
        project.ensure_tool_embedded(&tool);
    }

    {
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(80.0),
            height_z: ParamLength::from_mm(20.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.feed_overrides.spindle_rpm = Some(rpm);
    op.feed_overrides.cutting_feed_mm_min = Some(aggressive_feed);
    op.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(aggressive_stepdown);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);

    drop(op);
    world.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine,
        initial_report: None,
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    Ok(())
}

// ── 3D Adaptive Roughing Contextual Modifiers (p41-m3) ───────────────────────────────────────────

fn apply_coarse_only_no_flats_adaptive_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    let top_extra = 0.5;
    let axial_stl = 0.20;
    let radial_stl = 0.20;
    let total_h = shelf_h + slope_h;
    let z_top_wcs = 0.0;
    let z_bottom_wcs = -(total_h + top_extra) + axial_stl;
    let span = z_top_wcs - z_bottom_wcs;
    let rough_step = (0.60 * span).clamp(5.5, 8.0);
    let flat_shelf_z_wcs = -(slope_h + top_extra);

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(rough_step);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = false;
        p.adaptive.optimal_load = ParamLength::from_mm(1.8);
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::Adaptive3DCoarseNoFlats, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.flat_shelf_z_wcs = Some(flat_shelf_z_wcs);
    params.stock_to_leave_axial_mm = Some(axial_stl);
    params.cut_z_top_wcs = Some(z_top_wcs);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    params.coarse_stepdown_mm = Some(rough_step);
    Ok(())
}

fn apply_fine_stepup_and_detect_flats_adaptive_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    let top_extra = 0.5;
    let axial_stl = 0.20;
    let radial_stl = 0.20;
    let total_h = shelf_h + slope_h;
    let z_top_wcs = 0.0;
    let z_bottom_wcs = -(total_h + top_extra) + axial_stl;
    let span = z_top_wcs - z_bottom_wcs;
    let rough_step = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DCoarseNoFlats)
        .ok()
        .and_then(|p| p.coarse_stepdown_mm)
        .unwrap_or_else(|| (0.60 * span).clamp(5.5, 8.0));
    let fine_step = world.rng.f64_step("a3d_fine_step_mm", 1.0, 1.4, 0.2);
    let flat_shelf_z_wcs = -(slope_h + top_extra);

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(rough_step);
        p.fine_stepdown = ParamLength::from_mm(fine_step);
        p.detect_flats = true;
        p.flat_area_min_mm2 = 10.0;
        p.adaptive.optimal_load = ParamLength::from_mm(1.8);
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::Adaptive3DFineDetectFlats, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.flat_shelf_z_wcs = Some(flat_shelf_z_wcs);
    params.stock_to_leave_axial_mm = Some(axial_stl);
    params.cut_z_top_wcs = Some(z_top_wcs);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    params.coarse_stepdown_mm = Some(rough_step);
    params.fine_stepdown_mm = Some(fine_step);
    Ok(())
}

fn apply_enclosed_cavity_helical_full_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_ox, _oy, _ix, _iy, _div_hx, floor_z, total_z] = features
        .closed_cavity_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.closed_cavity_spec".to_string()))?;

    let cav_depth = (total_z - floor_z).max(4.0);
    let retract_z = world.rng.f64_step("a3d_cav_retract_z_mm", 3.0, 5.0, 1.0);
    let clearance_z = retract_z + world.rng.f64_step("a3d_cav_clr_delta_mm", 6.0, 9.0, 1.0);
    let rough_step = (0.55 * cav_depth).clamp(2.5, 4.0);

    let mut op = active_op_mut(world)?;
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, clearance_z);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cav_depth);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.20);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.retract_policy = RetractPolicy::FullClearance;
    op.linking.min_ramp_diameter = ParamLength::from_mm(1.0);
    op.linking.ramp_angle_deg = 3.0;
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(rough_step);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = false;
        p.adaptive.optimal_load = ParamLength::from_mm(0.9);
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::Adaptive3DEnclosedHelical, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.retract_z_wcs = Some(retract_z);
    params.clearance_z_wcs = Some(clearance_z);
    params.cut_z_bottom_wcs = Some(-cav_depth + 0.20);
    Ok(())
}

fn apply_full_clearing_adaptive_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_ox, _oy, _ix, _iy, _div_hx, floor_z, total_z] = features
        .closed_cavity_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.closed_cavity_spec".to_string()))?;

    let cav_depth = (total_z - floor_z).max(4.0);
    let rough_step = (0.55 * cav_depth).clamp(2.5, 4.0);
    let radial_stl = 0.25;
    let axial_stl = 0.20;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cav_depth);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    op.passes.rest_machining.mode = RestMachiningMode::Disabled;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(1.0);
    op.linking.ramp_angle_deg = 3.0;
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(rough_step);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = false;
        p.adaptive.optimal_load = ParamLength::from_mm(0.9);
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::Adaptive3DFullClearing, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.cut_z_bottom_wcs = Some(-cav_depth + axial_stl);
    params.rough_stock_to_leave_mm = Some(radial_stl);
    params.coarse_stepdown_mm = Some(rough_step);
    Ok(())
}

fn apply_analytical_previous_tool_rest_adaptive_3d(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_ox, _oy, _ix, _iy, _div_hx, floor_z, total_z] = features
        .closed_cavity_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.closed_cavity_spec".to_string()))?;

    let cav_depth = (total_z - floor_z).max(4.0);
    let rough_step = world
        .cursor
        .op_params_by_tag(OpTag::Adaptive3DFullClearing)
        .ok()
        .and_then(|p| p.coarse_stepdown_mm)
        .unwrap_or_else(|| (0.55 * cav_depth).clamp(2.5, 4.0));
    let prev_tool_d = world.rng.f64_step("a3d_prev_tool_d_mm", 11.0, 13.0, 1.0);
    let radial_stl = 0.25;
    let axial_stl = 0.20;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cav_depth);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    op.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPreviousTool {
            prev_tool_diameter: ParamLength::from_mm(prev_tool_d),
            prev_stock_to_leave: ParamLength::from_mm(radial_stl),
        },
        rest_overlap: ParamLength::from_mm(0.35),
        min_rest_thickness: ParamLength::from_mm(0.10),
    };
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(1.0);
    op.linking.ramp_angle_deg = 3.0;
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.max_roughing_stepdown = ParamLength::from_mm(rough_step);
        p.fine_stepdown = ParamLength::from_mm(0.0);
        p.detect_flats = false;
        p.adaptive.optimal_load = ParamLength::from_mm(0.9);
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::Adaptive3DAnalyticalRest, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.prev_tool_diameter_mm = Some(prev_tool_d);
    params.rough_stock_to_leave_mm = Some(radial_stl);
    params.cut_z_bottom_wcs = Some(-cav_depth + axial_stl);
    Ok(())
}

// ── 3D Waterline Contextual Modifiers (p41-m4) ───────────────────────────────────────────────────

fn apply_uniform_stepdown_no_flats_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    // Choose max_step in [4.2, 4.6] mm so uniform levels (-max_step, -2*max_step, -span)
    // stay >= 0.9 mm away from the flat shelf at z_shelf_wcs = -slope_h (in [-7.5, -6.5]).
    let max_step = world.rng.f64_step("wl_s1_max_step_mm", 4.2, 4.6, 0.2);
    let total_h = shelf_h + slope_h;
    let z_bottom_wcs = -(total_h - 0.5);
    let flat_shelf_z_wcs = -slope_h;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.5);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineUniformNoFlats, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.flat_shelf_z_wcs = Some(flat_shelf_z_wcs);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    Ok(())
}

fn apply_adaptive_cusp_and_detect_flats_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    let max_step = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineUniformNoFlats)
        .ok()
        .and_then(|p| p.max_stepdown_mm)
        .unwrap_or_else(|| world.rng.f64_step("wl_s1_max_step_mm", 4.2, 4.6, 0.2));
    let min_step = world.rng.f64_step("wl_s1_min_step_mm", 0.55, 0.70, 0.05);
    let max_cusp = world.rng.f64_step("wl_s1_max_cusp_mm", 0.06, 0.08, 0.01);
    let total_h = shelf_h + slope_h;
    let z_bottom_wcs = -(total_h - 0.5);
    let flat_shelf_z_wcs = -slope_h;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.5);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = true;
        p.min_stepdown = ParamLength::from_mm(min_step);
        p.max_cusp_height = ParamLength::from_mm(max_cusp);
        p.detect_flats = true;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineAdaptiveFlats, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.fine_stepdown_mm = Some(min_step);
    params.flat_shelf_z_wcs = Some(flat_shelf_z_wcs);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    Ok(())
}

fn apply_uniform_even_stepdown_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let full_steps = world.rng.usize_range("wl_s2_full_steps", 2, 3);
    let max_step = world.rng.f64_step("wl_s2_max_step_mm", 3.0, 4.0, 0.5);
    let rem_frac = world.rng.f64_step("wl_s2_rem_frac", 0.30, 0.60, 0.10);
    let rem_step = (rem_frac * max_step * 100.0).round() / 100.0;
    let span = full_steps as f64 * max_step + rem_step;
    let level_count = full_steps + 1;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -span);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = true;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineUniformEven, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.remainder_stepdown_mm = Some(rem_step);
    params.expected_level_count = Some(level_count);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(-span);
    Ok(())
}

fn apply_uniform_uneven_stepdown_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (max_step, rem_step, level_count, z_bottom) = if let Ok(sibling) = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineUniformEven)
        .cloned()
    {
        (
            sibling.max_stepdown_mm.unwrap_or(3.5),
            sibling.remainder_stepdown_mm.unwrap_or(1.4),
            sibling.expected_level_count.unwrap_or(3),
            sibling.cut_z_bottom_wcs.unwrap_or(-8.4),
        )
    } else {
        let full_steps = world.rng.usize_range("wl_s2_full_steps", 2, 3);
        let max_step = world.rng.f64_step("wl_s2_max_step_mm", 3.0, 4.0, 0.5);
        let rem_frac = world.rng.f64_step("wl_s2_rem_frac", 0.30, 0.60, 0.10);
        let rem_step = (rem_frac * max_step * 100.0).round() / 100.0;
        let span = full_steps as f64 * max_step + rem_step;
        (max_step, rem_step, full_steps + 1, -span)
    };

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, z_bottom);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineUniformUneven, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.remainder_stepdown_mm = Some(rem_step);
    params.expected_level_count = Some(level_count);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(z_bottom);
    Ok(())
}

fn apply_steep_walls_only_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, _shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    let min_slope = world.rng.f64_step("wl_s3_min_slope_deg", 55.0, 65.0, 5.0);
    let max_step = 1.0;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.5);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = min_slope;
        p.max_slope_deg = 90.0;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineSteepOnly, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.min_slope_deg = Some(min_slope);
    params.max_slope_deg = Some(90.0);
    params.flat_shelf_z_wcs = Some(-slope_h);
    params.max_stepdown_mm = Some(max_step);
    Ok(())
}

fn apply_excluded_slope_band_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [_r_base, _r_mid, _r_top, _shelf_h, slope_h] = features
        .stepped_dome_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.stepped_dome_spec".to_string()))?;

    // Slice strictly on the steep vertical skirt below the shelf with a shallow [1°, 6..10°]
    // slope band so 100% of mesh geometry in range is excluded and EmptyToolpath is triggered.
    let excl_max_slope = world.rng.f64_step("wl_s3_excl_max_deg", 6.0, 10.0, 2.0);
    let mut op = active_op_mut(world)?;
    op.name = "3D Waterline Excluded Slope Band".to_string();
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, -(slope_h + 0.6));
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.5);
    op.passes.max_stepdown = ParamLength::from_mm(1.5);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.5);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 1.0;
        p.max_slope_deg = excl_max_slope;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineExcludedSlope, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.min_slope_deg = Some(1.0);
    params.max_slope_deg = Some(excl_max_slope);
    world.cam_2d.expected_gen_error =
        Some(crate::steps::cam_3d::then_waterline_excluded_slope_error);
    Ok(())
}

fn apply_by_level_climb_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [
        _plate_hx,
        _plate_hy,
        _sep_half,
        _boss_hx,
        _boss_hy,
        _base_h,
        boss_h,
    ] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;

    let z_bottom_wcs = -(boss_h - 0.5);
    let max_step = world.rng.f64_step("wl_s4_max_step_mm", 2.0, 2.5, 0.5);

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, z_bottom_wcs);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = true;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
        p.order_mode = WaterlineOrderMode::ByLevel;
        p.climb_milling = true;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineByLevelClimb, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    Ok(())
}

fn apply_by_depth_region_conventional_waterline(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [
        _plate_hx,
        _plate_hy,
        _sep_half,
        _boss_hx,
        _boss_hy,
        _base_h,
        boss_h,
    ] = features
        .dual_boss_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.dual_boss_spec".to_string()))?;

    let z_bottom_wcs = -(boss_h - 0.5);
    let max_step = world
        .cursor
        .op_params_by_tag(OpTag::WaterlineByLevelClimb)
        .ok()
        .and_then(|p| p.max_stepdown_mm)
        .unwrap_or(2.25);

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, z_bottom_wcs);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = true;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
        p.order_mode = WaterlineOrderMode::ByDepthRegion;
        p.climb_milling = false;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineByDepthRegionConventional, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.max_stepdown_mm = Some(max_step);
    params.cut_z_top_wcs = Some(0.0);
    params.cut_z_bottom_wcs = Some(z_bottom_wcs);
    Ok(())
}

fn apply_waterline_ramped_with_stock_allowance(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let radius = features
        .outer_radius_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.outer_radius_mm".to_string()))?;

    let model_top_z_wcs = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
        setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve waterline ramp setup: {e}")))?
            .model_aabb_wcs
            .max
            .z
    };
    let dome_center_z_wcs = model_top_z_wcs - radius;

    let radial_stl = world.rng.f64_step("wl_s5_radial_stl_mm", 0.4, 0.8, 0.1);
    let axial_stl = world.rng.f64_step("wl_s5_axial_stl_mm", 0.3, 0.6, 0.1);
    let ramp_angle = world.rng.f64_step("wl_s5_ramp_deg", 2.5, 5.0, 0.5);
    let max_step = world.rng.f64_step("wl_s5_max_step_mm", 1.0, 1.4, 0.2);
    let cut_depth = (0.45 * radius).clamp(7.0, 10.0);

    // Preserve the ModelSilhouette + ToolInside boundary configured by the prior step!
    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -cut_depth);
    op.passes.max_stepdown = ParamLength::from_mm(max_step);
    op.passes.even_stepdowns = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
        p.adaptive_stepdown = false;
        p.detect_flats = false;
        p.min_slope_deg = 0.0;
        p.max_slope_deg = 90.0;
        p.ramp_angle_deg = ramp_angle;
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::WaterlineRampedStockAllowance, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.rough_stock_to_leave_mm = Some(radial_stl);
    params.stock_to_leave_axial_mm = Some(axial_stl);
    params.ramp_angle_deg = Some(ramp_angle);
    params.max_stepdown_mm = Some(max_step);
    params.dome_center_z_wcs = Some(dome_center_z_wcs);
    params.cut_z_top_wcs = Some(model_top_z_wcs + axial_stl);
    params.cut_z_bottom_wcs = Some(model_top_z_wcs - cut_depth + axial_stl);
    Ok(())
}
