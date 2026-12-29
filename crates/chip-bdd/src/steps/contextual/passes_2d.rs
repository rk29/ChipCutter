//! Contextual `Given` pass modifiers for 2.5D CAM operations (`cam_2d` and `cam.rs` tabs/vcarve/adaptive).

use chip_cad::SurfaceKind;
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, ContourCompensation, DrillCycleKind, EntryStrategy,
    GeometrySelectionItem, HeightReference, HeightSpec, HoleMachiningMode, PocketBoundaryMode,
    PocketPassOrder, PocketStrategyKind, StrategyParams, TabPlacementMode, TabProfileKind,
    ThreadCutDirection, ThreadFormKind, ThreadHandedness, VCarveClearingKind, VCarveInlayMode,
    WcsOriginMode,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    builders::{
        geometry::{closed_polygon_polyline, rect_ccw_centered},
        project::fixed_box_stock,
        tools::{chamfer_mill, flat_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    context::OpTag,
    registry::StepError,
    steps::params::{
        ContourAndAllowanceModifier, DrillingThreadingModifier, PocketBoundaryModifier,
        VCarveAndSetupRegionModifier,
    },
    world::BddWorld,
};

/// Dispatches 2D pocket outer-boundary/geometry [`PocketBoundaryModifier`] variants.
pub(super) fn apply_pocket_boundary_modifier(
    world: &mut BddWorld,
    modifier: PocketBoundaryModifier,
) -> Result<(), StepError> {
    match modifier {
        PocketBoundaryModifier::EnclosedHelicalPocket => apply_enclosed_helical_pocket(world),
        PocketBoundaryModifier::OutsideBossToStock => apply_outside_boss_to_stock(world),
        PocketBoundaryModifier::UndersizedNarrowPocket => apply_undersized_narrow_pocket(world),
        PocketBoundaryModifier::WideInsideOutPocket => apply_wide_inside_out_pocket(world),
        PocketBoundaryModifier::SharpCornerPocket => apply_sharp_corner_pocket(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 2.5D pocket boundary modifier `{other:?}`"
        ))),
    }
}

/// Dispatches 2D contour profile/tab [`ContourAndAllowanceModifier`] variants.
pub(super) fn apply_contour_modifier(
    world: &mut BddWorld,
    modifier: ContourAndAllowanceModifier,
) -> Result<(), StepError> {
    match modifier {
        ContourAndAllowanceModifier::OuterPerimeterProfile => apply_outer_perimeter_profile(world),
        ContourAndAllowanceModifier::RoughingAndFinishingPasses => {
            apply_roughing_and_finishing_passes(world)
        }
        ContourAndAllowanceModifier::AutomaticSeamTabs => apply_automatic_seam_tabs(world),
        ContourAndAllowanceModifier::AcuteCornerContour => apply_acute_corner_vcarve(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 2.5D contour modifier `{other:?}`"
        ))),
    }
}

/// Dispatches V-Carve and fixture-avoidance [`VCarveAndSetupRegionModifier`] variants.
pub(super) fn apply_vcarve_region_modifier(
    world: &mut BddWorld,
    modifier: VCarveAndSetupRegionModifier,
) -> Result<(), StepError> {
    match modifier {
        VCarveAndSetupRegionModifier::FixtureAvoidanceClearance => {
            apply_fixture_avoidance_clearance(world)
        }
        VCarveAndSetupRegionModifier::TwoStageFlatClearing => apply_two_stage_flat_vcarve(world),
        VCarveAndSetupRegionModifier::MaleInlayPlug => apply_male_inlay_plug(world),
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 2.5D V-carve modifier `{other:?}`"
        ))),
    }
}

/// Dispatches drilling, helical bore, and thread-mill [`DrillingThreadingModifier`] variants.
pub(super) fn apply_drilling_threading_2d_modifier(
    world: &mut BddWorld,
    modifier: DrillingThreadingModifier,
) -> Result<(), StepError> {
    match modifier {
        DrillingThreadingModifier::DeepPeckBreakthrough => {
            apply_drilling_breakthrough(world, DrillCycleKind::DeepPeck)
        }
        DrillingThreadingModifier::ChipBreakingBreakthrough => {
            apply_drilling_breakthrough(world, DrillCycleKind::ChipBreak)
        }
        DrillingThreadingModifier::InnerArcFeedAndChipClear => {
            apply_inner_arc_feed_and_chip_clear(world)
        }
        DrillingThreadingModifier::CenterlineFeedCompensation => {
            apply_thread_centerline_feed_comp(world)
        }
        other => Err(StepError::InvalidParameter(format!(
            "unsupported 2.5D drilling/threading modifier `{other:?}`"
        ))),
    }
}

fn ensure_centered_pure2d_stock(
    world: &mut BddWorld,
    stock_x: f64,
    stock_y: f64,
    stock_z: f64,
) -> Result<String, StepError> {
    let mut setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = fixed_box_stock(stock_x, stock_y, stock_z, 0.0);
    Ok(setup.id.clone())
}

fn active_tool_diameter_mm(world: &BddWorld) -> Result<f64, StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let project = world
        .project_doc()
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
    Ok(tool.geometry.cutting_diameter_mm())
}

// ── 2D Pockets (Enclosed, Outside-Boss, Narrow, Wide Inside-Out, Sharp-Corner) ───────────────────

fn apply_enclosed_helical_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = world.rng.f64_step("pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stock_x = world.rng.f64_step("pkt_stock_x_mm", 80.0, 100.0, 4.0);
    let stock_y = world.rng.f64_step("pkt_stock_y_mm", 68.0, 84.0, 4.0);
    let stock_z = world.rng.f64_step("pkt_stock_z_mm", 14.0, 20.0, 2.0);
    let enc_w = world.rng.f64_step("pkt_enc_w_mm", 32.0, 44.0, 4.0);
    let enc_h = world.rng.f64_step("pkt_enc_h_mm", 26.0, 36.0, 2.0);
    let depth = world.rng.f64_step("pkt_depth_mm", 4.0, 7.0, 1.0);

    let setup_id = ensure_centered_pure2d_stock(world, stock_x, stock_y, stock_z)?;
    let tool = flat_endmill("ctx_pkt_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let sk_id = format!("sk_enc_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Enclosed Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_enc".to_string(),
        name: "Enclosed Cavity".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, enc_w, enc_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing enclosed pocket region".to_string()))?;

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.ramp_angle_deg = 3.0;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::OutsideIn;
        p.stepover = ParamLength::from_mm(tool_d * 0.45);
    }

    drop(op);
    world.cursor.tag_op(OpTag::ClosedPocket, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(enc_w, enc_h));
    params.stock_half_xy_mm = Some(DVec2::new(0.5 * stock_x, 0.5 * stock_y));

    world.cam_2d.pocket_stock_x_mm = stock_x;
    world.cam_2d.pocket_stock_y_mm = stock_y;
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

fn apply_outside_boss_to_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let boss_w = world.rng.f64_step("pkt_boss_w_mm", 22.0, 30.0, 2.0);
    let boss_h = world.rng.f64_step("pkt_boss_h_mm", 18.0, 26.0, 2.0);
    let depth = if world.cam_2d.pocket_depth_mm > 0.0 {
        world.cam_2d.pocket_depth_mm
    } else {
        world.rng.f64_step("pkt_depth_mm", 4.0, 7.0, 1.0)
    };
    let tool_d = if world.cam_2d.pocket_tool_r_mm > 0.0 {
        2.0 * world.cam_2d.pocket_tool_r_mm
    } else {
        world.rng.f64_step("pkt_tool_d_mm", 4.0, 6.0, 1.0)
    };
    let setup_id = if world.cam_2d.pocket_stock_x_mm <= 0.0 {
        let stock_x = world.rng.f64_step("pkt_stock_x_mm", 80.0, 100.0, 4.0);
        let stock_y = world.rng.f64_step("pkt_stock_y_mm", 68.0, 84.0, 4.0);
        let stock_z = world.rng.f64_step("pkt_stock_z_mm", 14.0, 20.0, 2.0);
        world.cam_2d.pocket_stock_x_mm = stock_x;
        world.cam_2d.pocket_stock_y_mm = stock_y;
        world.cam_2d.pocket_depth_mm = depth;
        ensure_centered_pure2d_stock(world, stock_x, stock_y, stock_z)?
    } else {
        world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?
    };

    let sk_id = format!("sk_boss_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Raised Boss", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_boss".to_string(),
        name: "Central Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, boss_w, boss_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing boss region".to_string()))?;

    let existing_tool = world
        .project_doc()
        .and_then(|p| p.tool(&chip_tools::ToolId("ctx_pkt_flat".to_string())))
        .map(|t| (t.id.clone(), t.presets.first().map(|pr| pr.id.clone())));

    let (tid, pid) = if let Some(found) = existing_tool {
        found
    } else {
        let tool = flat_endmill("ctx_pkt_flat", 1, tool_d)
            .overall_length(60.0)
            .build();
        let tid = tool.id.clone();
        let pid = tool.presets.first().map(|pr| pr.id.clone());
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        (tid, pid)
    };

    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tid);
    op.preset_id = pid;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::ClearOutsideSelectedToStock;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.stepover = ParamLength::from_mm(tool_d * 0.5);
    }

    drop(op);
    world.cursor.tag_op(OpTag::OutsideBoss, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.region_size_xy_mm = Some(DVec2::new(boss_w, boss_h));

    world.cam_2d.pocket_boss_w_mm = boss_w;
    world.cam_2d.pocket_boss_h_mm = boss_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    Ok(())
}

fn apply_undersized_narrow_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = world.rng.f64_step("narrow_tool_d_mm", 6.0, 12.0, 2.0);
    let pocket_w = tool_d * world.rng.f64_range("narrow_ratio", 0.55, 0.85);
    let pocket_h = tool_d * 3.0;

    let setup_id = ensure_centered_pure2d_stock(world, 60.0, 60.0, 12.0)?;
    let tool = flat_endmill("ctx_narrow_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let sk_id = format!("sk_narrow_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Narrow Slot", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_narrow".to_string(),
        name: "Narrow Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pocket_w, pocket_h)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing narrow pocket region".to_string()))?;

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);

    drop(op);
    world.cam_2d.expected_gen_error =
        Some(crate::steps::cam_2d::then_narrow_pocket_generation_fails);
    Ok(())
}

fn apply_wide_inside_out_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = world.rng.f64_step("io_pkt_tool_d_mm", 4.0, 6.0, 1.0);
    let stepover = tool_d * 0.45;
    let rings = world.rng.u32_range("io_pkt_rings", 4, 6) as f64;
    let finish_step = 0.2;
    let leaf_rem = tool_d * 0.04;
    let enc_h = 2.0 * (0.5 * tool_d + finish_step + rings * stepover + leaf_rem);
    let enc_w = enc_h + world.rng.f64_step("io_pkt_extra_w_mm", 8.0, 16.0, 2.0);
    let depth = world.rng.f64_step("io_pkt_depth_mm", 4.0, 6.0, 1.0);

    let setup_id = ensure_centered_pure2d_stock(world, enc_w + 20.0, enc_h + 20.0, 14.0)?;
    let tool = flat_endmill("ctx_io_pkt_flat", 1, tool_d)
        .overall_length(60.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let sk_id = format!("sk_io_pkt_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Wide Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_io_pkt".to_string(),
        name: "Wide Enclosed Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, enc_w, enc_h)),
    });
    sk.rebuild_regions(None);
    let reg_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("missing wide inside-out pocket region".to_string())
        })?;

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = true;
        p.finish_wall_stepover = ParamLength::from_mm(finish_step);
    }

    drop(op);
    world.cursor.tag_op(OpTag::ClosedPocket, setup_idx, op_idx);
    world.cam_2d.pocket_enclosed_w_mm = enc_w;
    world.cam_2d.pocket_enclosed_h_mm = enc_h;
    world.cam_2d.pocket_tool_r_mm = 0.5 * tool_d;
    world.cam_2d.pocket_depth_mm = depth;
    Ok(())
}

fn apply_sharp_corner_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let pw = world.rng.f64_step("rest_pw_mm", 34.0, 44.0, 2.0);
    let ph = world.rng.f64_step("rest_ph_mm", 28.0, 36.0, 2.0);
    let depth = world.rng.f64_step("rest_depth_mm", 4.0, 7.0, 1.0);
    let d_rough = active_tool_diameter_mm(world)?;

    let setup_id = if world.cursor.model_features.is_none() {
        ensure_centered_pure2d_stock(world, pw + 20.0, ph + 20.0, 14.0)?
    } else {
        world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?
    };
    let sk_id = format!("sk_rest_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Sharp-Corner Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_rest_pkt".to_string(),
        name: "Square-Corner Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, pw, ph)),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing rest pocket region".to_string()))?;

    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.passes.multiple_depths = false;
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.stepover = ParamLength::from_mm(d_rough * 0.45);
    }

    drop(op);
    world.cursor.tag_op(OpTag::PrimaryRough, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.region_size_xy_mm = Some(DVec2::new(pw, ph));
    params.tool_radius_mm = Some(0.5 * d_rough);

    world.cam_2d.rest_pocket_w_mm = pw;
    world.cam_2d.rest_pocket_h_mm = ph;
    world.cam_2d.rest_rough_d_mm = d_rough;
    Ok(())
}

// ── Outer Perimeter Contour & Holding Tabs ───────────────────────────────────────────────────────

fn apply_outer_perimeter_profile(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let lz = features.size_mm.z;
    let tool_d = world.rng.f64_step("tabs_tool_dia_mm", 3.0, 6.0, 1.0);

    let tool = flat_endmill("ctx_tabs_flat", 1, tool_d)
        .flute_length(20.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    let use_silhouettes = world
        .project_doc()
        .is_some_and(crate::driver::project_uses_multimodel_composition);

    let loop_binding =
        if use_silhouettes {
            None
        } else {
            let doc = world
                .cad_doc
                .as_ref()
                .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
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
                    StepError::Execution(
                        "could not find bottom planar face for contour tabs".to_string(),
                    )
                })?;
            let outer_loop_id = bottom_face.outer_loop.ok_or_else(|| {
                StepError::Execution("bottom planar face has no outer_loop".to_string())
            })?;
            Some(doc.bind_loop(outer_loop_id).ok_or_else(|| {
                StepError::Execution("failed to bind outer contour loop".to_string())
            })?)
        };

    let xy_margin = tool_d + 4.0;
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
    }

    let part_bottom_z_wcs = {
        {
            let mut setup = active_setup_mut(world)?;
            setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            };
            setup.stock = crate::steps::common::relative_box_stock_z(xy_margin, 0.0, 0.0, lz);
        }
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let setup_ref = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        setup_ref
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve contour tabs setup: {e}")))?
            .model_aabb_wcs
            .min
            .z
    };

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.selections = if let Some(binding) = loop_binding {
        vec![GeometrySelectionItem::ClosedLoop {
            binding,
            reverse: false,
            side_flip: false,
        }]
    } else {
        vec![GeometrySelectionItem::PartOuterSilhouettes {
            part_keys: Vec::new(),
        }]
    };
    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm((lz * 0.4).max(2.5));
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.linking.lead_in.enabled = true;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::LeftClimb;
        p.roughing_passes = 1;
        p.finish_passes = 0;
    }

    drop(op);
    world.cursor.tag_op(OpTag::OuterContour, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tool_radius_mm = Some(0.5 * tool_d);
    params.part_bottom_z_wcs = Some(part_bottom_z_wcs);
    Ok(())
}

fn apply_roughing_and_finishing_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let rough_passes = world.rng.u32_range("tabs_roughing_passes", 1, 2);
    let rough_stepover = world
        .rng
        .f64_step("tabs_roughing_stepover_mm", 1.0, 1.6, 0.2);
    let finish_stepover = world.rng.f64_step("tabs_finish_stepover_mm", 0.2, 0.4, 0.1);

    let mut op = active_op_mut(world)?;
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.roughing_passes = rough_passes;
        p.roughing_stepover = ParamLength::from_mm(rough_stepover);
        p.finish_passes = 1;
        p.finish_stepover = ParamLength::from_mm(finish_stepover);
    }
    Ok(())
}

fn apply_automatic_seam_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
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

    // Replace the block model with the seam-aligned 0.70 aspect ratio plate so the 5-tab seam check
    // always places a tab right beside `s = 0` across all seeds.
    let file_name = "bdd_auto_tabs_part.step";
    let (step_text, doc) =
        crate::builders::geometry::build_block_step_and_doc_named(file_name, lx, ly, lz)?;
    let sha = chip_project::compute_sha256_hex(step_text.as_bytes());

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
        .ok_or_else(|| StepError::Execution("missing bottom face for auto tabs".to_string()))?;
    let outer_loop_id = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face has no outer_loop".to_string()))?;
    let loop_binding = doc
        .bind_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("bind auto tabs outer loop".to_string()))?;

    let tool = flat_endmill("ctx_auto_tabs_flat", 1, tool_d)
        .flute_length(20.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.models.clear();
        project
            .models
            .push(chip_project::ModelEntry::new("model_1", file_name, &sha));
        project.ensure_tool_embedded(&tool);
    }
    world.set_primary_model_bytes(file_name, step_text.into_bytes());
    world.cad_doc = Some(doc);
    world.cursor.model_features = Some(crate::context::ModelFeatures::from_bounds(
        Some(crate::context::ModelArchetype::PrismaticBlock),
        file_name,
        crate::context::ModelFormat::Step,
        chip_math::DVec3::ZERO,
        chip_math::DVec3::new(lx, ly, lz),
    ));

    let part_bottom_z_wcs = {
        {
            let mut setup = active_setup_mut(world)?;
            setup.stock = crate::steps::common::relative_box_stock_z(tool_d + 4.0, 0.0, 0.0, lz);
        }
        let doc_ref = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let setup_ref = world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .ok_or_else(|| StepError::MissingState("active setup".to_string()))?;
        setup_ref
            .resolve_immutable(doc_ref, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve auto tabs setup: {e}")))?
            .model_aabb_wcs
            .min
            .z
    };

    let op_clone = {
        let mut op = active_op_mut(world)?;
        op.tool_id = Some(tool_id);
        op.preset_id = preset_id;
        op.selections = vec![GeometrySelectionItem::ClosedLoop {
            binding: loop_binding,
            reverse: false,
            side_flip: false,
        }];
        op.passes.multiple_depths = false;
        if let StrategyParams::Contour2D(p) = op.strategy_mut() {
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
        op_multi.id = format!("op_{}_{}_multi", setup_idx + 1, op_idx + 1);
        op_multi.name = "Outer Profile Auto Tabs (Multi-Depth)".to_string();
        op_multi.passes.multiple_depths = true;
        op_multi.passes.max_stepdown = ParamLength::from_mm((tab_height * 0.45).max(0.5));
        op_multi
    };
    active_setup_mut(world)?.operations.push(op_clone);

    world.cursor.tag_op(OpTag::OuterContour, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.tab_count = Some(tab_count);
    params.tab_width_mm = Some(tab_width);
    params.tab_height_mm = Some(tab_height);
    params.part_bottom_z_wcs = Some(part_bottom_z_wcs);
    params.tool_radius_mm = Some(0.5 * tool_d);
    Ok(())
}

// ── 2D Adaptive Fixture Avoidance Clearance ──────────────────────────────────────────────────────

fn apply_fixture_avoidance_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let margin = world
        .rng
        .f64_step("fixture_clearance_margin_mm", 1.5, 3.5, 0.5);
    let tool_d = world.rng.f64_step("adaptive_tool_dia_mm", 4.0, 6.0, 1.0);
    let tool = flat_endmill("ctx_adaptive_flat", 1, tool_d)
        .flute_length(20.0)
        .stickout(28.0)
        .overall_length(55.0)
        .build();
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
    }
    {
        let mut setup = active_setup_mut(world)?;
        for fix in &mut setup.fixtures {
            fix.clearance_margin = ParamLength::from_mm(margin);
        }
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.avoid.avoid_all_fixtures = true;
    op.avoid.radial_clearance = ParamLength::from_mm(margin);
    op.avoid.axial_clearance = ParamLength::from_mm(margin);
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams {
            optimal_load: ParamLength::from_mm(tool_d * 0.30),
            ..Default::default()
        });
    }

    drop(op);
    if let Some(af) = world.cursor.adaptive_fixture.as_mut() {
        af.clearance_margin_mm = margin;
        af.tool_radius_mm = 0.5 * tool_d;
    }
    Ok(())
}

// ── Drilling, Helical Bore, & Thread Milling Modifiers ───────────────────────────────────────────

fn apply_drilling_breakthrough(
    world: &mut BddWorld,
    cycle_kind: DrillCycleKind,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();

    // Reuse previously generated peck/extra/drill params if a sibling drill op already configured them.
    let extra = if world.cam_2d.drill_breakthrough_extra_mm > 0.0 {
        world.cam_2d.drill_breakthrough_extra_mm
    } else {
        world
            .rng
            .f64_step("drill_breakthrough_extra_mm", 0.5, 1.5, 0.25)
    };
    let peck_q = if world.cam_2d.drill_peck_depth_mm > 0.0 {
        world.cam_2d.drill_peck_depth_mm
    } else {
        world.rng.f64_step("drill_peck_q_mm", 2.0, 4.0, 0.5)
    };

    // Reuse the first drilling op's exact drill tool (same point angle!) when adding the sibling cycle.
    let existing_drill = world
        .cursor
        .op_by_tag(OpTag::DeepPeck)
        .ok()
        .and_then(|(s, o)| {
            let proj = world.project_doc()?;
            let prev = proj.setups.get(s)?.operations.get(o)?;
            let tid = prev.tool_id.clone()?;
            let pid = prev.preset_id.clone();
            let tool = proj.tool(&tid)?;
            let angle = match tool.geometry {
                chip_tools::CutterGeometry::TwistDrill {
                    point_angle_deg, ..
                } => point_angle_deg,
                _ => 118.0,
            };
            Some((tid, pid, tool.geometry.cutting_diameter_mm(), angle))
        });

    let (drill_d, point_angle) = if let Some((tid, pid, d, angle)) = existing_drill {
        let mut op = active_op_mut(world)?;
        op.tool_id = Some(tid);
        op.preset_id = pid;
        (d, angle)
    } else {
        let proj = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op_ref = proj
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("active drill op".to_string()))?;
        let tool = op_ref
            .tool_id
            .as_ref()
            .and_then(|id| proj.tool(id))
            .ok_or_else(|| StepError::MissingState("drill tool".to_string()))?;
        let angle = match tool.geometry {
            chip_tools::CutterGeometry::TwistDrill {
                point_angle_deg, ..
            } => point_angle_deg,
            _ => 118.0,
        };
        (tool.geometry.cutting_diameter_mm(), angle)
    };

    let mut op = active_op_mut(world)?;
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::Drill;
        p.cycle_kind = cycle_kind;
        p.peck_depth = ParamLength::from_mm(peck_q);
        p.chip_break_retract = ParamLength::from_mm(0.6);
        p.tip_breakthrough = true;
        p.breakthrough_extra = ParamLength::from_mm(extra);
    }

    let tag = match cycle_kind {
        DrillCycleKind::DeepPeck => OpTag::DeepPeck,
        _ => OpTag::ChipBreak,
    };
    drop(op);
    world.cursor.tag_op(tag, setup_idx, op_idx);
    world.cam_2d.drill_plate_thick_mm = features.size_mm.z;
    world.cam_2d.drill_dia_mm = drill_d;
    world.cam_2d.drill_point_angle_deg = point_angle;
    world.cam_2d.drill_breakthrough_extra_mm = extra;
    world.cam_2d.drill_peck_depth_mm = peck_q;
    world.cam_2d.drill_hole_count = features.through_holes.len();
    Ok(())
}

fn apply_inner_arc_feed_and_chip_clear(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let stage_depth = world.rng.f64_step("bore_chip_clear_mm", 5.0, 7.0, 1.0);
    let hole_d = features
        .through_holes
        .first()
        .map_or(8.0, |h| 2.0 * h.radius_mm);

    let (tool_d, base_cut_feed, base_ramp_feed) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("active bore op".to_string()))?;
        let tool = op
            .tool_id
            .as_ref()
            .and_then(|id| project.tool(id))
            .ok_or_else(|| StepError::MissingState("bore tool".to_string()))?;
        let cut = tool
            .presets
            .first()
            .map_or(800.0, |p| p.cutting_feed_mm_min);
        let ramp = tool.presets.first().map_or(400.0, |p| p.ramp_feed_mm_min);
        (tool.geometry.cutting_diameter_mm(), cut, ramp)
    };

    let mut op = active_op_mut(world)?;
    op.heights.feed = HeightSpec::new(HeightReference::ModelTop, 2.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    if let StrategyParams::DrillBore(p) = op.strategy_mut() {
        p.mode = HoleMachiningMode::HelicalBore;
        p.bore_inner_arc_feed_comp = true;
        p.bore_chip_clear_depth = Some(ParamLength::from_mm(stage_depth));
        p.bore_finish_pass = false;
    }

    drop(op);
    world.cam_2d.bore_depth_mm = features.size_mm.z;
    world.cam_2d.bore_hole_d_mm = hole_d;
    world.cam_2d.bore_tool_d_mm = tool_d;
    world.cam_2d.bore_base_cut_feed = base_cut_feed;
    world.cam_2d.bore_base_ramp_feed = base_ramp_feed;
    world.cam_2d.bore_chip_clear_depth_mm = stage_depth;
    world.cam_2d.bore_r_plane_z_wcs = 2.0;
    Ok(())
}

fn apply_thread_centerline_feed_comp(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let (major_d, minor_d, pitch) = features
        .thread_spec_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.thread_spec_mm".to_string()))?;

    let (tool_d, edge_feed) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op = project
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
            .ok_or_else(|| StepError::MissingState("active thread op".to_string()))?;
        let tool = op
            .tool_id
            .as_ref()
            .and_then(|id| project.tool(id))
            .ok_or_else(|| StepError::MissingState("thread tool".to_string()))?;
        let feed = tool
            .presets
            .first()
            .map_or(600.0, |p| p.cutting_feed_mm_min);
        (tool.geometry.cutting_diameter_mm(), feed)
    };

    let mut op = active_op_mut(world)?;
    if let StrategyParams::ThreadMill(p) = op.strategy_mut() {
        p.form = ThreadFormKind::InternalHole;
        p.handedness = ThreadHandedness::RightHand;
        p.cut_direction = ThreadCutDirection::Climb;
        p.major_diameter = ParamLength::from_mm(major_d);
        p.pitch = ParamLength::from_mm(pitch);
        p.radial_passes = 2;
        p.spring_passes = 0;
        p.compensate_centerline_feed = true;
    }

    drop(op);
    world.cam_2d.thread_major_d_mm = major_d;
    world.cam_2d.thread_minor_d_mm = minor_d;
    world.cam_2d.thread_pitch_mm = pitch;
    world.cam_2d.thread_tool_d_mm = tool_d;
    world.cam_2d.thread_edge_feed_mm_min = edge_feed;
    Ok(())
}

// ── V-Carve Modifiers (Two-Stage Flat Clearing, Male Inlay Plug, Acute Corner Ramping) ───────────

fn apply_two_stage_flat_vcarve(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let shape_w = world.rng.f64_step("vc_wide_w_mm", 38.0, 50.0, 4.0);
    let shape_h = world.rng.f64_step("vc_wide_h_mm", 28.0, 38.0, 2.0);
    let flat_depth = world.rng.f64_step("vc_flat_depth_mm", 2.0, 3.5, 0.5);
    let angle_deg = *world
        .rng
        .pick("vc_two_stage_angle", &[60.0_f64, 90.0_f64])
        .ok_or_else(|| StepError::Execution("pick V-bit angle".to_string()))?;
    let clear_d = world.rng.f64_step("vc_clear_d_mm", 3.0, 4.0, 0.5);

    let contour = rect_ccw_centered(0.0, 0.0, shape_w, shape_h);
    let vbit = chamfer_mill("ctx_vc_vbit", 2, 12.7, angle_deg)
        .tip_diameter(0.1)
        .flute_length(18.0)
        .shank_diameter(6.35)
        .build();
    let clear_mill = flat_endmill("ctx_vc_clear_flat", 1, clear_d)
        .overall_length(60.0)
        .build();
    let vbit_id = vbit.id.clone();
    let vbit_preset = vbit.presets.first().map(|p| p.id.clone());
    let clear_id = clear_mill.id.clone();
    let clear_preset = clear_mill.presets.first().map(|p| p.id.clone());

    let setup_id = ensure_centered_pure2d_stock(world, shape_w + 20.0, shape_h + 20.0, 16.0)?;
    let sk_id = format!("sk_vc_wide_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Wide Plaque Shape", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_wide".to_string(),
        name: "Wide Shape".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(contour.clone()),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing wide V-Carve region".to_string()))?;

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&clear_mill);
        project.ensure_tool_embedded(&vbit);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(vbit_id);
    op.preset_id = vbit_preset;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(flat_depth + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = Some(ParamLength::from_mm(flat_depth));
        p.clearing_tool_id = Some(clear_id.clone());
        p.clearing_preset_id = clear_preset;
        p.clearing_strategy = VCarveClearingKind::ContourParallel;
        p.clearing_radial_allowance = ParamLength::from_mm(0.1);
        p.inlay_mode = VCarveInlayMode::Disabled;
    }

    drop(op);
    world.cam_2d.vcarve_flat_depth_mm = flat_depth;
    world.cam_2d.vcarve_angle_deg = angle_deg;
    world.cam_2d.vcarve_tip_dia_mm = 0.1;
    world.cam_2d.vcarve_clear_tool_id = clear_id.0;
    world.cam_2d.vcarve_clear_tool_r_mm = 0.5 * clear_d;
    world.cam_2d.vcarve_shape_half_w_mm = 0.5 * shape_w;
    world.cam_2d.vcarve_shape_half_h_mm = 0.5 * shape_h;
    world.cam_2d.vcarve_contour_wcs = Some(contour);
    Ok(())
}

fn apply_male_inlay_plug(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let w = world.rng.f64_step("inlay_w_mm", 28.0, 36.0, 4.0);
    let h = world.rng.f64_step("inlay_h_mm", 28.0, 36.0, 4.0);
    let arm = world.rng.f64_step("inlay_arm_mm", 10.0, 14.0, 2.0);
    let start_depth = world.rng.f64_step("inlay_start_depth_mm", 2.0, 3.0, 0.5);
    let glue_gap = world.rng.f64_step("inlay_glue_gap_mm", 1.0, 2.0, 0.5);
    let border_margin = world.rng.f64_step("inlay_border_mm", 3.0, 5.0, 1.0);
    let angle_deg = 60.0;
    let tip_dia = 0.0;

    let hx = 0.5 * w;
    let hy = 0.5 * h;
    let l_shape = closed_polygon_polyline(&[
        DVec2::new(-hx, -hy),
        DVec2::new(hx, -hy),
        DVec2::new(hx, -hy + arm),
        DVec2::new(-hx + arm, -hy + arm),
        DVec2::new(-hx + arm, hy),
        DVec2::new(-hx, hy),
    ]);
    let artwork_aabb = chip_math::Aabb2 {
        min: DVec2::new(-hx, -hy),
        max: DVec2::new(hx, hy),
    };
    let mirrored_solid_probe = DVec2::new(hx - 0.5 * arm, hy - 0.5 * arm);
    let unmirrored_only_probe = DVec2::new(-hx + 0.5 * arm, hy - 0.5 * arm);

    let vbit = chamfer_mill("ctx_inlay_vbit", 1, 12.7, angle_deg)
        .tip_diameter(tip_dia)
        .flute_length(18.0)
        .shank_diameter(6.35)
        .build();
    let vbit_id = vbit.id.clone();
    let vbit_preset = vbit.presets.first().map(|p| p.id.clone());

    let setup_id = ensure_centered_pure2d_stock(world, w + 30.0, h + 30.0, 16.0)?;
    let sk_id = format!("sk_inlay_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Asymmetric Inlay Artwork", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_l_shape".to_string(),
        name: "Asymmetric L".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(l_shape),
    });
    sk.rebuild_regions(None);
    let reg_id = sk
        .regions
        .first()
        .map(|r| r.id.clone())
        .ok_or_else(|| StepError::Execution("missing inlay sketch region".to_string()))?;

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&vbit);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(vbit_id);
    op.preset_id = vbit_preset;
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(start_depth + glue_gap + 2.0));
    op.passes.multiple_depths = false;
    if let StrategyParams::VCarve(p) = op.strategy_mut() {
        p.flat_depth = None;
        p.clearing_tool_id = None;
        p.inlay_mode = VCarveInlayMode::MalePlug {
            start_depth: ParamLength::from_mm(start_depth),
            glue_gap_bottom: ParamLength::from_mm(glue_gap),
            border_margin: ParamLength::from_mm(border_margin),
            auto_mirror_x: true,
        };
    }

    drop(op);
    world.cam_2d.inlay_start_depth_mm = start_depth;
    world.cam_2d.inlay_glue_gap_mm = glue_gap;
    world.cam_2d.inlay_border_margin_mm = border_margin;
    world.cam_2d.inlay_angle_deg = angle_deg;
    world.cam_2d.inlay_tip_dia_mm = tip_dia;
    world.cam_2d.inlay_artwork_aabb = Some(artwork_aabb);
    world.cam_2d.inlay_mirrored_solid_probe = mirrored_solid_probe;
    world.cam_2d.inlay_unmirrored_only_probe = unmirrored_only_probe;
    Ok(())
}

fn apply_acute_corner_vcarve(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let base = world
        .rng
        .f64_step("vcarve_triangle_base_mm", 20.0, 28.0, 2.0);
    let height = world
        .rng
        .f64_step("vcarve_triangle_height_mm", base * 0.85, base * 1.15, 1.0);
    let stock_thick = world
        .rng
        .f64_step("vcarve_stock_thickness_mm", 18.0, 26.0, 2.0);
    let angle_deg = world
        .rng
        .pick("vbit_included_angle_deg", &[60.0_f64, 75.0_f64, 90.0_f64])
        .copied()
        .unwrap_or(60.0);
    let outer_dia = world.rng.f64_step("vbit_outer_dia_mm", 22.0, 28.0, 2.0);

    let v0 = DVec2::new(-0.5 * base, -height / 3.0);
    let v1 = DVec2::new(0.5 * base, -height / 3.0);
    let v2 = DVec2::new(0.0, 2.0 * height / 3.0);
    let contour = closed_polygon_polyline(&[v0, v1, v2]);

    let setup_id = ensure_centered_pure2d_stock(
        world,
        (base * 2.4).max(80.0),
        (height * 2.4).max(80.0),
        stock_thick,
    )?;
    let sk_id = format!("sk_vcarve_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Acute Vector Artwork", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_acute_tri".to_string(),
        name: "Acute Triangle".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(contour),
    });
    sk.rebuild_regions(None);
    let reg_id = sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
        StepError::Execution("acute triangle sketch produced zero closed regions".to_string())
    })?;

    let vbit = chamfer_mill("ctx_acute_vbit", 1, outer_dia, angle_deg)
        .tip_diameter(0.1)
        .flute_length(18.0)
        .stickout(30.0)
        .overall_length(50.0)
        .shank_diameter(6.35)
        .build();
    let vbit_id = vbit.id.clone();
    let vbit_preset = vbit.presets.first().map(|p| p.id.clone());

    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&vbit);
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(vbit_id);
    op.preset_id = vbit_preset;
    op.passes.multiple_depths = false;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    if let StrategyParams::VCarve(vp) = op.strategy_mut() {
        vp.flat_depth = None;
    }

    drop(op);
    world.cursor.tag_op(OpTag::PrimaryRough, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.vcarve_angle_deg = Some(angle_deg);
    params.vcarve_tip_dia_mm = Some(0.1);
    params.vcarve_stock_thickness_mm = Some(stock_thick);
    params.vcarve_acute_corners_xy = vec![v0, v1, v2];
    Ok(())
}
