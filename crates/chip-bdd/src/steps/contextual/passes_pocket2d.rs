//! Contextual `Given` pass modifiers and cavity-entry builders for `Pocket2D` and `2D Adaptive`
//! strategy verification (`behavior/cam/pocket_2d_strategies.feature`).

use chip_cad::SurfaceKind;
use chip_cam::{
    AdaptiveClearingParams, AdaptiveCutDirection, BoxAnchor27, EntryStrategy,
    GeometrySelectionItem, HeightReference, HeightSpec, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, RestMachiningConfig, RestMachiningMode, RetractPolicy, StrategyParams,
    WcsOriginMode,
};
use chip_math::{DVec2, DVec3, DisplayUnit, ParamLength, approx_eq};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    builders::{
        geometry::rect_ccw_centered,
        project::fixed_box_stock,
        tools::flat_endmill,
        world_context::{active_op_mut, active_setup_mut},
    },
    context::OpTag,
    registry::StepError,
    steps::{
        cam_boundaries::BoundaryGenWarnKind,
        params::{CavityEntryMode, OpPassModifier},
    },
    world::BddWorld,
};

/// Dispatches `pocket_2d_strategies.feature` [`OpPassModifier`] variants on the active operation.
pub(super) fn apply_pocket_strategy_modifier(
    world: &mut BddWorld,
    modifier: OpPassModifier,
) -> Result<(), StepError> {
    match modifier {
        OpPassModifier::OpenChannelContourParallel => {
            apply_open_channel_strategy(world, OpenChannelKind::ContourParallel)
        }
        OpPassModifier::OpenChannelZigZag => {
            apply_open_channel_strategy(world, OpenChannelKind::ZigZag)
        }
        OpPassModifier::OpenChannelAdaptive => {
            apply_open_channel_strategy(world, OpenChannelKind::Adaptive)
        }
        OpPassModifier::ZigZagAxisAlignedPocket => apply_zig_zag_pocket(world, false),
        OpPassModifier::ZigZagAngledPocket => apply_zig_zag_pocket(world, true),
        OpPassModifier::PocketWithWallFinishLeadsAndAllowance => {
            apply_wall_finish_pocket(world, true)
        }
        OpPassModifier::PocketWithoutWallFinish => apply_wall_finish_pocket(world, false),
        OpPassModifier::EvenStepdownMinimumRetractPocket => apply_multi_depth_pocket(world, true),
        OpPassModifier::UnevenStepdownFullClearancePocket => apply_multi_depth_pocket(world, false),
        OpPassModifier::AnalyticalPreviousToolRestPocket => {
            apply_analytical_previous_tool_rest_pocket(world)
        }
        OpPassModifier::AdaptiveClimbWithChipThinning => {
            apply_adaptive_option_pocket(world, AdaptiveOptionCase::ClimbThinned)
        }
        OpPassModifier::AdaptiveConventionalWithoutChipThinning => {
            apply_adaptive_option_pocket(world, AdaptiveOptionCase::ConventionalNominal)
        }
        OpPassModifier::AdaptiveBothWaysWithMicroLift => {
            apply_adaptive_option_pocket(world, AdaptiveOptionCase::BothWaysMicroLift)
        }
        OpPassModifier::EmptySelectionPocket => apply_empty_selection_pocket(world),
        OpPassModifier::OversizedStepoverPocket => apply_oversized_stepover_pocket(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported pocket strategy modifier `{other:?}`"
        ))),
    }
}

/// Configures the active contextual `Pocket2D` operation with the requested [`CavityEntryMode`].
pub(super) fn apply_cavity_entry_mode(
    world: &mut BddWorld,
    entry: CavityEntryMode,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = 5.0;
    let tool = flat_endmill("ctx_entry_flat5", 1, tool_d)
        .flute_length(18.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let shared_sk_id = format!("sk_entry_shared_{}", setup_idx + 1);
    let existing = world
        .cursor
        .op_by_tag(OpTag::EntryLinearRamp)
        .ok()
        .and_then(|c| world.cursor.op_params(c).cloned());

    let (pw, ph, depth) = if let Some(prev) = existing {
        let size = prev.region_size_xy_mm.unwrap_or(DVec2::new(32.0, 24.0));
        (size.x, size.y, prev.pocket_depth_mm.unwrap_or(5.0))
    } else {
        let pw = world.rng.f64_step("entry_pkt_w_mm", 30.0, 36.0, 2.0);
        let ph = world.rng.f64_step("entry_pkt_h_mm", 22.0, 28.0, 2.0);
        let depth = world.rng.f64_step("entry_pkt_depth_mm", 4.0, 6.0, 1.0);
        let setup_id = ensure_centered_pure2d_stock(world, 68.0, 54.0, 14.0)?;
        let sk = make_rect_region_sketch(&shared_sk_id, "Entry Pocket", &setup_id, pw, ph);
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
        (pw, ph, depth)
    };

    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&tool);
    }

    let (sel, tag, pilot_xy, active_size) = match entry {
        CavityEntryMode::NarrowSlotHelicalFallback => {
            let slot_w = world.rng.f64_step("entry_slot_w_mm", 24.0, 30.0, 2.0);
            let slot_h = tool_d + world.rng.f64_step("entry_slot_extra_mm", 1.0, 1.4, 0.2);
            let setup_id = active_setup_id(world, setup_idx)?;
            let narrow_sk_id = format!("sk_entry_narrow_{}_{}", setup_idx + 1, op_idx + 1);
            let sk =
                make_rect_region_sketch(&narrow_sk_id, "Narrow Slot", &setup_id, slot_w, slot_h);
            let reg_id = first_region_id(&sk)?;
            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(sk);
            world.cam_boundaries.boundary_gen_warn =
                Some(BoundaryGenWarnKind::NarrowSlotHelicalFallback);
            (
                GeometrySelectionItem::SketchRegion {
                    sketch_id: narrow_sk_id,
                    region_id: reg_id,
                },
                OpTag::EntryNarrowSlotFallback,
                None,
                DVec2::new(slot_w, slot_h),
            )
        }
        other => {
            let reg_id = find_sketch_first_region_id(world, &shared_sk_id)?;
            let (tag, pilot) = match other {
                CavityEntryMode::LinearRamp => (OpTag::EntryLinearRamp, None),
                CavityEntryMode::DirectPlunge => (OpTag::EntryDirectPlunge, None),
                CavityEntryMode::PreDrilled => {
                    let px = world.rng.f64_step("entry_pilot_x_mm", -4.0, 4.0, 2.0);
                    let py = world.rng.f64_step("entry_pilot_y_mm", -3.0, 3.0, 1.5);
                    (OpTag::EntryPreDrilled, Some(DVec2::new(px, py)))
                }
                CavityEntryMode::NarrowSlotHelicalFallback => unreachable!(),
            };
            (
                GeometrySelectionItem::SketchRegion {
                    sketch_id: shared_sk_id,
                    region_id: reg_id,
                },
                tag,
                pilot,
                DVec2::new(pw, ph),
            )
        }
    };

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![sel];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.ramp_angle_deg = 3.0;
    op.linking.min_ramp_diameter = ParamLength::from_mm(2.0);
    op.linking.entry_mode = match entry {
        CavityEntryMode::LinearRamp => EntryStrategy::LinearRamp,
        CavityEntryMode::DirectPlunge => EntryStrategy::Plunge,
        CavityEntryMode::PreDrilled => EntryStrategy::PreDrilled {
            point_wcs: pilot_xy.unwrap_or(DVec2::ZERO),
        },
        CavityEntryMode::NarrowSlotHelicalFallback => EntryStrategy::HelicalRamp,
    };
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(tool_d * 0.4);
        p.finish_wall_pass = false;
    }

    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(active_size);
    params.pocket_depth_mm = Some(depth);
    params.pilot_xy_mm = pilot_xy;
    Ok(())
}

// ── Scenario 1: Open-Channel U-Bracket (3 Clearing Strategies) ───────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenChannelKind {
    ContourParallel,
    ZigZag,
    Adaptive,
}

fn apply_open_channel_strategy(
    world: &mut BddWorld,
    kind: OpenChannelKind,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let [outer_half_x, channel_half_x, ly, floor_z, total_z] = features
        .u_channel_spec
        .ok_or_else(|| StepError::MissingState("ModelFeatures.u_channel_spec".to_string()))?;
    let wall_h = total_z - floor_z;
    let wall_t = outer_half_x - channel_half_x;

    let (floor_binding, stock_hx, stock_hy) = {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let floor_face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && approx_eq(origin_mm.z, floor_z, 1e-2)
                )
            })
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "missing U-channel floor planar face at Z={floor_z}"
                ))
            })?;
        let binding = doc
            .bind_face(floor_face.id)
            .ok_or_else(|| StepError::Execution("bind U-channel floor face".to_string()))?;
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let resolved = project.setups[setup_idx]
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve U-channel setup: {e}")))?;
        let bb = resolved.stock.aabb_wcs();
        (
            binding,
            0.5 * (bb.max.x - bb.min.x),
            0.5 * (bb.max.y - bb.min.y),
        )
    };

    let tool_d = active_tool_diameter_mm(world)?;
    let tool_r = 0.5 * tool_d;

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::PlanarFace {
        binding: floor_binding,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -wall_h);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.treat_outer_boundary_as_open = false;
        p.open_edge_overhang = ParamLength::from_mm(0.8);
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(0.25);
        p.strategy = match kind {
            OpenChannelKind::ContourParallel => PocketStrategyKind::ContourParallel,
            OpenChannelKind::ZigZag => PocketStrategyKind::ZigZag {
                pass_angle_deg: 0.0,
            },
            OpenChannelKind::Adaptive => PocketStrategyKind::Adaptive(AdaptiveClearingParams {
                optimal_load: ParamLength::from_mm(tool_d * 0.35),
                ..AdaptiveClearingParams::default()
            }),
        };
    }

    let tag = match kind {
        OpenChannelKind::ContourParallel => OpTag::OpenChannelContour,
        OpenChannelKind::ZigZag => OpTag::OpenChannelZigZag,
        OpenChannelKind::Adaptive => OpTag::OpenChannelAdaptive,
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(tool_r);
    params.stock_half_xy_mm = Some(DVec2::new(stock_hx, stock_hy));
    params.region_size_xy_mm = Some(DVec2::new(2.0 * channel_half_x, ly));
    params.pocket_depth_mm = Some(wall_h);

    if world.cursor.sim_plan.probe_rays.is_empty() {
        let half_ly = 0.5 * ly;
        let stock_margin_y = (stock_hy - half_ly).max(1.0);
        let open_y = half_ly + 0.5 * stock_margin_y;
        let inner_x = (channel_half_x - tool_r - 1.0).max(2.0);
        let wall_cx = outer_half_x - 0.5 * wall_t;
        let z_origin = -(total_z + 5.0);
        world.cursor.sim_plan.probe_rays = vec![
            // 0..5: channel centerline & both open stock end margins (must be cleared to floor)
            (DVec3::new(0.0, -open_y, z_origin), DVec3::Z),
            (DVec3::new(0.0, -half_ly, z_origin), DVec3::Z),
            (DVec3::new(0.0, 0.0, z_origin), DVec3::Z),
            (DVec3::new(0.0, half_ly, z_origin), DVec3::Z),
            (DVec3::new(0.0, open_y, z_origin), DVec3::Z),
            // 5..9: near-wall open stock end margins (zero leftover corner/rim walls)
            (DVec3::new(-inner_x, -open_y, z_origin), DVec3::Z),
            (DVec3::new(inner_x, -open_y, z_origin), DVec3::Z),
            (DVec3::new(-inner_x, open_y, z_origin), DVec3::Z),
            (DVec3::new(inner_x, open_y, z_origin), DVec3::Z),
            // 9..11: raised U-channel side wall crests (must remain unmachined at Z = 0)
            (DVec3::new(-wall_cx, 0.0, z_origin), DVec3::Z),
            (DVec3::new(wall_cx, 0.0, z_origin), DVec3::Z),
        ];
    }

    Ok(())
}

// ── Scenario 2: Zig-Zag Raster Angles & Perimeter Cleanup ────────────────────────────────────────

fn apply_zig_zag_pocket(world: &mut BddWorld, angled: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = active_tool_diameter_mm(world)?;
    let shared_sk_id = format!("sk_zz_shared_{}", setup_idx + 1);

    let (pw, ph, depth, reg_id) = if let Ok(prev_coords) =
        world.cursor.op_by_tag(OpTag::ZigZagAxisAligned)
        && let Some(prev) = world.cursor.op_params(prev_coords).cloned()
    {
        let size = prev.region_size_xy_mm.unwrap_or(DVec2::new(38.0, 28.0));
        let depth = prev.pocket_depth_mm.unwrap_or(4.0);
        let reg_id = find_sketch_first_region_id(world, &shared_sk_id)?;
        (size.x, size.y, depth, reg_id)
    } else {
        let pw = world.rng.f64_step("zz_pkt_w_mm", 34.0, 42.0, 2.0);
        let ph = world.rng.f64_step("zz_pkt_h_mm", 26.0, 32.0, 2.0);
        let depth = world.rng.f64_step("zz_depth_mm", 3.0, 5.0, 1.0);
        let setup_id = ensure_centered_pure2d_stock(world, 68.0, 56.0, 14.0)?;
        let sk = make_rect_region_sketch(&shared_sk_id, "ZigZag Pocket", &setup_id, pw, ph);
        let reg_id = first_region_id(&sk)?;
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
        (pw, ph, depth, reg_id)
    };

    let pass_angle_deg = if angled {
        world.rng.f64_step("zz_angled_deg", 25.0, 65.0, 5.0)
    } else {
        0.0
    };

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: shared_sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ZigZag { pass_angle_deg };
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.finish_wall_pass = false;
    }

    let tag = if angled {
        OpTag::ZigZagAngled
    } else {
        OpTag::ZigZagAxisAligned
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(pw, ph));
    params.pocket_depth_mm = Some(depth);
    params.pass_angle_deg = Some(pass_angle_deg);
    Ok(())
}

// ── Scenario 3: Wall-Finish Tangent Leads, Seam Overlap, & Stock-to-Leave ────────────────────────

fn apply_wall_finish_pocket(world: &mut BddWorld, with_finish: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = active_tool_diameter_mm(world)?;
    let shared_sk_id = format!("sk_wf_shared_{}", setup_idx + 1);

    let (pw, ph, depth, reg_id) = if let Ok(prev_coords) =
        world.cursor.op_by_tag(OpTag::WallFinishPocket)
        && let Some(prev) = world.cursor.op_params(prev_coords).cloned()
    {
        let size = prev.region_size_xy_mm.unwrap_or(DVec2::new(38.0, 30.0));
        let depth = prev.pocket_depth_mm.unwrap_or(5.0);
        let reg_id = find_sketch_first_region_id(world, &shared_sk_id)?;
        (size.x, size.y, depth, reg_id)
    } else {
        let pw = world.rng.f64_step("wf_pkt_w_mm", 34.0, 42.0, 2.0);
        let ph = world.rng.f64_step("wf_pkt_h_mm", 26.0, 34.0, 2.0);
        let depth = world.rng.f64_step("wf_depth_mm", 4.0, 6.0, 1.0);
        let setup_id = ensure_centered_pure2d_stock(world, 70.0, 58.0, 14.0)?;
        let sk = make_rect_region_sketch(&shared_sk_id, "Wall Finish Pocket", &setup_id, pw, ph);
        let reg_id = first_region_id(&sk)?;
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
        (pw, ph, depth, reg_id)
    };

    let (radial_stl, axial_stl, finish_step, seam_overlap) = if with_finish {
        (
            world.rng.f64_step("wf_radial_stl_mm", 0.3, 0.7, 0.1),
            world.rng.f64_step("wf_axial_stl_mm", 0.2, 0.5, 0.1),
            world.rng.f64_step("wf_fin_step_mm", 0.3, 0.6, 0.1),
            world.rng.f64_step("wf_seam_overlap_mm", 1.0, 2.5, 0.5),
        )
    } else {
        (0.0, 0.0, 0.0, 0.0)
    };

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: shared_sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if with_finish {
        op.linking.lead_in.enabled = true;
        op.linking.lead_in.horizontal_radius = ParamLength::from_mm(1.5);
        op.linking.lead_in.horizontal_sweep_deg = 90.0;
        op.linking.lead_in.linear_length = ParamLength::from_mm(0.8);
        op.linking.lead_out_same_as_in = true;
        op.linking.seam_overlap = ParamLength::from_mm(seam_overlap);
    }
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.finish_wall_pass = with_finish;
        p.finish_wall_stepover = ParamLength::from_mm(finish_step);
    }

    let tag = if with_finish {
        OpTag::WallFinishPocket
    } else {
        OpTag::RoughOnlyPocket
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(pw, ph));
    params.pocket_depth_mm = Some(depth);
    params.rough_stock_to_leave_mm = Some(radial_stl);
    params.stock_to_leave_axial_mm = Some(axial_stl);
    params.finish_stepover_mm = Some(finish_step);
    params.seam_overlap_mm = Some(seam_overlap);
    Ok(())
}

// ── Scenario 5: Multi-Depth Stepdowns & Retract Policies ─────────────────────────────────────────

fn apply_multi_depth_pocket(world: &mut BddWorld, even_min_retract: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = active_tool_diameter_mm(world)?;
    let shared_sk_id = format!("sk_md_two_reg_{}", setup_idx + 1);

    let (max_stepdown, remainder, depth, retract_z, clearance_z, selections) =
        if let Ok(prev_coords) = world.cursor.op_by_tag(OpTag::EvenStepdownMinRetract)
            && let Some(prev) = world.cursor.op_params(prev_coords).cloned()
        {
            let max_sd = prev.max_stepdown_mm.unwrap_or(3.5);
            let rem = prev.remainder_stepdown_mm.unwrap_or(1.5);
            let dep = prev.pocket_depth_mm.unwrap_or(2.0 * max_sd + rem);
            let rz = prev.retract_z_wcs.unwrap_or(5.0);
            let cz = prev.clearance_z_wcs.unwrap_or(14.0);
            let sels = find_sketch_all_region_selections(world, &shared_sk_id)?;
            (max_sd, rem, dep, rz, cz, sels)
        } else {
            let max_sd = world.rng.f64_step("md_max_stepdown_mm", 3.0, 4.0, 0.5);
            let rem = world.rng.f64_step("md_remainder_mm", 1.0, 2.0, 0.5);
            let dep = 2.0 * max_sd + rem;
            let rz = world.rng.f64_step("md_retract_z_mm", 4.0, 6.0, 1.0);
            let cz = world.rng.f64_step("md_clearance_z_mm", 12.0, 16.0, 2.0);
            let setup_id = ensure_centered_pure2d_stock(world, 76.0, 46.0, 24.0)?;

            let mut sk = SketchLayer::new(&shared_sk_id, "Two Disjoint Pockets", &setup_id);
            sk.entities.push(SketchEntityEntry {
                id: "ent_left".to_string(),
                name: "Left Pocket".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_centered(-18.0, 0.0, 18.0, 18.0)),
            });
            sk.entities.push(SketchEntityEntry {
                id: "ent_right".to_string(),
                name: "Right Pocket".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_centered(18.0, 0.0, 18.0, 18.0)),
            });
            sk.rebuild_regions(None);
            let sels: Vec<GeometrySelectionItem> = sk
                .regions
                .iter()
                .map(|r| GeometrySelectionItem::SketchRegion {
                    sketch_id: shared_sk_id.clone(),
                    region_id: r.id.clone(),
                })
                .collect();
            if sels.len() < 2 {
                return Err(StepError::Execution(
                    "expected 2 disjoint pocket regions for multi-depth retract scenario"
                        .to_string(),
                ));
            }
            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(sk);
            (max_sd, rem, dep, rz, cz, sels)
        };

    let op = active_op_mut(world)?;
    op.selections = selections;
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, clearance_z);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 1.5);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = true;
    op.passes.even_stepdowns = even_min_retract;
    op.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.retract_policy = if even_min_retract {
        RetractPolicy::MinimumRetract
    } else {
        RetractPolicy::FullClearance
    };
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.finish_wall_pass = false;
    }

    let tag = if even_min_retract {
        OpTag::EvenStepdownMinRetract
    } else {
        OpTag::UnevenStepdownFullClearance
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.pocket_depth_mm = Some(depth);
    params.max_stepdown_mm = Some(max_stepdown);
    params.remainder_stepdown_mm = Some(remainder);
    params.expected_level_count = Some(3);
    params.retract_z_wcs = Some(retract_z);
    params.clearance_z_wcs = Some(clearance_z);
    Ok(())
}

// ── Scenario 6: Analytical Previous-Tool 2D Rest Pocket ──────────────────────────────────────────

fn apply_analytical_previous_tool_rest_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = active_tool_diameter_mm(world)?;
    let prev_tool_d = world.rng.f64_step("ana_rest_prev_d_mm", 10.0, 14.0, 2.0);
    let pw = world.rng.f64_step("ana_rest_pw_mm", 34.0, 42.0, 2.0);
    let ph = world.rng.f64_step("ana_rest_ph_mm", 28.0, 36.0, 2.0);
    let depth = world.rng.f64_step("ana_rest_depth_mm", 4.0, 6.0, 1.0);

    let setup_id = ensure_centered_pure2d_stock(world, pw + 20.0, ph + 20.0, 14.0)?;
    let sk_id = format!("sk_ana_rest_{}_{}", setup_idx + 1, op_idx + 1);
    let sk = make_rect_region_sketch(&sk_id, "Analytical Rest Pocket", &setup_id, pw, ph);
    let reg_id = first_region_id(&sk)?;
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPreviousTool {
            prev_tool_diameter: ParamLength::from_mm(prev_tool_d),
            prev_stock_to_leave: ParamLength::from_mm(0.0),
        },
        rest_overlap: ParamLength::from_mm(0.25),
        min_rest_thickness: ParamLength::from_mm(0.05),
    };
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
        p.finish_wall_pass = false;
    }

    world
        .cursor
        .tag_op(OpTag::AnalyticalRestPocket, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(pw, ph));
    params.pocket_depth_mm = Some(depth);
    params.prev_tool_diameter_mm = Some(prev_tool_d);
    Ok(())
}

// ── Scenario 7: 2D Adaptive Cut Direction, Radial Chip-Thinning, & Micro-Lift ────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AdaptiveOptionCase {
    ClimbThinned,
    ConventionalNominal,
    BothWaysMicroLift,
}

fn apply_adaptive_option_pocket(
    world: &mut BddWorld,
    case: AdaptiveOptionCase,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (tool_d, nominal_feed) = active_tool_diameter_and_feed(world)?;
    let shared_sk_id = format!("sk_adp_opt_shared_{}", setup_idx + 1);

    let (pw, ph, depth, ae, reg_id) = if let Ok(prev_coords) =
        world.cursor.op_by_tag(OpTag::AdaptiveClimbThinned)
        && let Some(prev) = world.cursor.op_params(prev_coords).cloned()
    {
        let size = prev.region_size_xy_mm.unwrap_or(DVec2::new(36.0, 28.0));
        let depth = prev.pocket_depth_mm.unwrap_or(4.0);
        let ae = prev.finish_stepover_mm.unwrap_or(tool_d * 0.18);
        let reg_id = find_sketch_first_region_id(world, &shared_sk_id)?;
        (size.x, size.y, depth, ae, reg_id)
    } else {
        let pw = world.rng.f64_step("adp_opt_w_mm", 34.0, 40.0, 2.0);
        let ph = world.rng.f64_step("adp_opt_h_mm", 26.0, 32.0, 2.0);
        let depth = world.rng.f64_step("adp_opt_depth_mm", 4.0, 6.0, 1.0);
        let ae_frac = world.rng.f64_step("adp_opt_ae_frac", 0.14, 0.22, 0.02);
        let ae = tool_d * ae_frac;
        let setup_id = ensure_centered_pure2d_stock(world, 70.0, 58.0, 14.0)?;
        let sk =
            make_rect_region_sketch(&shared_sk_id, "Adaptive Options Pocket", &setup_id, pw, ph);
        let reg_id = first_region_id(&sk)?;
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
        (pw, ph, depth, ae, reg_id)
    };

    let micro_lift = if case == AdaptiveOptionCase::BothWaysMicroLift {
        world.rng.f64_step("adp_opt_micro_lift_mm", 0.3, 0.8, 0.1)
    } else {
        0.25
    };
    let retract_z = 5.0;

    let op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: shared_sk_id,
        region_id: reg_id,
    }];
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, retract_z);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.safe_stay_down_distance = ParamLength::from_mm(45.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.finish_wall_pass = false;
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(ae),
            cut_direction: match case {
                AdaptiveOptionCase::ClimbThinned => AdaptiveCutDirection::Climb,
                AdaptiveOptionCase::ConventionalNominal => AdaptiveCutDirection::Conventional,
                AdaptiveOptionCase::BothWaysMicroLift => AdaptiveCutDirection::BothWays,
            },
            micro_lift_z: ParamLength::from_mm(micro_lift),
            auto_chip_thinning: case == AdaptiveOptionCase::ClimbThinned,
            max_thinning_feed_multiplier: 2.0,
            ..AdaptiveClearingParams::default()
        });
    }

    let tag = match case {
        AdaptiveOptionCase::ClimbThinned => OpTag::AdaptiveClimbThinned,
        AdaptiveOptionCase::ConventionalNominal => OpTag::AdaptiveConventionalNominal,
        AdaptiveOptionCase::BothWaysMicroLift => OpTag::AdaptiveBothWaysMicroLift,
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(pw, ph));
    params.pocket_depth_mm = Some(depth);
    params.finish_stepover_mm = Some(ae);
    params.nominal_cut_feed_mm_min = Some(nominal_feed);
    params.micro_lift_z_mm = Some(micro_lift);
    params.retract_z_wcs = Some(retract_z);
    Ok(())
}

// ── Scenario 8: Invalid Inputs (Empty Selection & Oversized Stepover) ────────────────────────────

fn apply_empty_selection_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let op = active_op_mut(world)?;
    op.name = "Empty Selection Pocket".to_string();
    op.selections.clear();
    world.cam_2d.expected_gen_error = Some(crate::steps::cam_2d::then_invalid_pocket_ops_fail);
    Ok(())
}

fn apply_oversized_stepover_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = active_tool_diameter_mm(world)?;
    let bad_mult = world.rng.f64_step("bad_stepover_mult", 1.2, 1.8, 0.2);
    let bad_stepover = tool_d * bad_mult;

    let setup_id = ensure_centered_pure2d_stock(world, 64.0, 52.0, 12.0)?;
    let sk_id = format!("sk_bad_step_{}_{}", setup_idx + 1, op_idx + 1);
    let sk = make_rect_region_sketch(&sk_id, "Oversized Stepover Pocket", &setup_id, 30.0, 24.0);
    let reg_id = first_region_id(&sk)?;
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.name = "Oversized Stepover Pocket".to_string();
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm(bad_stepover);
    }
    world.cam_2d.expected_gen_error = Some(crate::steps::cam_2d::then_invalid_pocket_ops_fail);
    Ok(())
}

// ── Local Helpers ────────────────────────────────────────────────────────────────────────────────

fn ensure_centered_pure2d_stock(
    world: &mut BddWorld,
    stock_x: f64,
    stock_y: f64,
    stock_z: f64,
) -> Result<String, StepError> {
    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = fixed_box_stock(stock_x, stock_y, stock_z, 0.0);
    Ok(setup.id.clone())
}

fn active_setup_id(world: &BddWorld, setup_idx: usize) -> Result<String, StepError> {
    world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))
}

fn active_tool_diameter_mm(world: &BddWorld) -> Result<f64, StepError> {
    let (d, _) = active_tool_diameter_and_feed(world)?;
    Ok(d)
}

fn active_tool_diameter_and_feed(world: &BddWorld) -> Result<(f64, f64), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))
        .ok_or_else(|| StepError::MissingState("active operation".to_string()))?;
    let tool_id = op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("active op tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("active op tool".to_string()))?;
    let nominal_feed = tool
        .presets
        .first()
        .map_or(600.0, |p| p.cutting_feed_mm_min);
    Ok((tool.geometry.cutting_diameter_mm(), nominal_feed))
}

fn make_rect_region_sketch(
    sketch_id: &str,
    name: &str,
    setup_id: &str,
    width_mm: f64,
    height_mm: f64,
) -> SketchLayer {
    let mut sk = SketchLayer::new(sketch_id, name, setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, width_mm, height_mm)),
    });
    sk.rebuild_regions(None);
    sk
}

fn first_region_id(sk: &SketchLayer) -> Result<String, StepError> {
    sk.regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution(format!("sketch '{}' has no closed region", sk.id)))
}

fn find_sketch_first_region_id(world: &BddWorld, sketch_id: &str) -> Result<String, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
    first_region_id(sk)
}

fn find_sketch_all_region_selections(
    world: &BddWorld,
    sketch_id: &str,
) -> Result<Vec<GeometrySelectionItem>, StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let sk = project
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
    Ok(sk
        .regions
        .iter()
        .map(|r| GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id: r.id.clone(),
        })
        .collect())
}
