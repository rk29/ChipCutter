//! Contextual `Given` templates for 3D machining boundary modifiers and 2.5D operation pass
//! options acting on the active [`crate::context::WorldCursor`] operation.

use chip_cam::{
    BoxAnchor27, ContourCompensation, EntryStrategy, GeometrySelectionItem, HeightReference,
    HeightSpec, MachiningBoundaryMode, ParallelCutDirection, PocketBoundaryMode, PocketPassOrder,
    PocketStrategyKind, RestMachiningConfig, RestMachiningMode, StockConfig, StrategyParams,
    ToolContainmentMode, WcsOriginMode,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};

use crate::{
    builders::{
        geometry::{
            closed_polygon_polyline, make_centered_rect_sketch, open_polyline, rect_ccw_centered,
        },
        project::fixed_box_stock,
        tools::flat_endmill,
        world_context::{
            ContextBoundarySpec, active_op_mut, active_setup_mut, apply_boundary_to_active_op,
        },
    },
    context::{ModelArchetype, OpTag},
    registry::{StepError, StepRegistry},
    steps::{
        cam_boundaries::BoundaryGenWarnKind,
        params::{
            BoundaryContainmentModifier, BoundaryMode, BoundaryRegionModifier,
            ContourAndAllowanceModifier, DrillingThreadingModifier, FinishingPassModifier,
            GrooveAndDovetailModifier, PocketBoundaryModifier, RotaryWrappedModifier,
            UndercutDeburrModifier, VCarveAndSetupRegionModifier,
        },
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "a {mode:BoundaryMode} boundary with {modifier:BoundaryContainmentModifier}",
        given_boundary_with_containment_modifier,
    );
    reg.given_template(
        "a {mode:BoundaryMode} boundary with {modifier:BoundaryRegionModifier}",
        given_boundary_with_region_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:Adaptive3DRoughingModifier}",
        super::passes_3d::apply_adaptive_3d_roughing_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:WaterlinePassModifier}",
        super::passes_3d::apply_waterline_pass_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:FinishingPassModifier}",
        given_finishing_pass_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:PocketBoundaryModifier}",
        given_pocket_boundary_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:PocketStrategyModifier}",
        super::passes_pocket2d::apply_pocket_strategy_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:PocketFinishAndRestModifier}",
        super::passes_pocket2d::apply_pocket_finish_and_rest_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:ContourAndAllowanceModifier}",
        given_contour_and_allowance_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:VCarveAndSetupRegionModifier}",
        given_vcarve_and_setup_region_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:DrillingThreadingModifier}",
        given_drilling_threading_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:UndercutDeburrModifier}",
        given_undercut_deburr_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:GrooveAndDovetailModifier}",
        given_groove_and_dovetail_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:RotaryIndexedModifier}",
        super::passes_rotary::apply_rotary_indexed_modifier,
    );
    reg.given_param(
        "the operation uses {modifier:RotaryWrappedModifier}",
        given_rotary_wrapped_modifier,
    );
}

fn given_boundary_with_containment_modifier(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode: BoundaryMode = args.param("mode")?;
    let modifier: BoundaryContainmentModifier = args.param("modifier")?;
    apply_boundary_containment_modifier(world, mode, modifier)
}

fn given_boundary_with_region_modifier(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode: BoundaryMode = args.param("mode")?;
    let modifier: BoundaryRegionModifier = args.param("modifier")?;
    apply_boundary_region_modifier(world, mode, modifier)
}

/// Applies a `(BoundaryMode, BoundaryContainmentModifier)` pair to the active operation in
/// `world.cursor`, auto-sizing any selected region sketches from `ModelFeatures`.
pub(super) fn apply_boundary_containment_modifier(
    world: &mut BddWorld,
    mode: BoundaryMode,
    modifier: BoundaryContainmentModifier,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    match (mode, modifier) {
        (BoundaryMode::ModelSilhouette, BoundaryContainmentModifier::ToolCenter) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelSilhouette,
                    containment: ToolContainmentMode::ToolCenterOnBoundary,
                    offset_mm: 0.0,
                    silhouette_fill_holes: true,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::ToolCenter),
            )
        }
        (BoundaryMode::ModelSilhouette, BoundaryContainmentModifier::ToolInside) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelSilhouette,
                    containment: ToolContainmentMode::ToolInsideBoundary,
                    offset_mm: 0.0,
                    silhouette_fill_holes: true,
                    ..ContextBoundarySpec::default()
                },
                None,
            )
        }
        (BoundaryMode::StockBox, BoundaryContainmentModifier::ToolInside) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::StockBox,
                    containment: ToolContainmentMode::ToolInsideBoundary,
                    offset_mm: 0.0,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::ToolInside),
            )
        }
        (BoundaryMode::StockBox, BoundaryContainmentModifier::ToolCenter) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::StockBox,
                    containment: ToolContainmentMode::ToolCenterOnBoundary,
                    offset_mm: 0.0,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::ToolCenter),
            )
        }
        (BoundaryMode::StockBox, BoundaryContainmentModifier::ToolOutside) => {
            let cyl_radius = world
                .project_doc()
                .and_then(|p| p.setups.get(setup_idx))
                .and_then(|s| match &s.stock {
                    StockConfig::FixedCylinder { diameter, .. } => Some(0.5 * diameter.value_mm),
                    _ => None,
                });
            let offset_mm = if cyl_radius.is_some() {
                world.rng.f64_step("a3d_cyl_offset_mm", 0.5, 1.5, 0.5)
            } else {
                0.0
            };
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::StockBox,
                    containment: ToolContainmentMode::ToolOutsideBoundary,
                    offset_mm,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::ToolOutside),
            )?;
            if let Some(cyl_r) = cyl_radius {
                world
                    .cursor
                    .op_params_mut((setup_idx, op_idx))
                    .cyl_stock_radius_mm = Some(cyl_r);
            }
            Ok(())
        }
        (BoundaryMode::StockBox, BoundaryContainmentModifier::NegativeOffset) => {
            let neg_off = world.rng.f64_step("a3d_neg_offset_mm", 2.0, 3.0, 0.5);
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::StockBox,
                    containment: ToolContainmentMode::ToolCenterOnBoundary,
                    offset_mm: -neg_off,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::NegativeOffset),
            )
        }
        (BoundaryMode::ModelBoundingBox, BoundaryContainmentModifier::SignedPerSideOffsets) => {
            let x_neg_off = world.rng.f64_step("wavy_x_neg_off_mm", 2.0, 3.5, 0.5);
            let x_pos_off = -world.rng.f64_step("wavy_x_pos_off_mm", 2.0, 3.5, 0.5);
            let y_neg_off = world.rng.f64_step("wavy_y_neg_off_mm", 1.0, 2.0, 0.5);
            let y_pos_off = -world.rng.f64_step("wavy_y_pos_off_mm", 1.5, 3.0, 0.5);
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelBoundingBox,
                    containment: ToolContainmentMode::ToolCenterOnBoundary,
                    offset_mm: 0.0,
                    per_side_offsets_mm: Some([1.0, 1.0, 0.0, 0.0]),
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::FullPart),
            )?;
            // Record the randomized signed per-side offsets for the geometric corner-preservation check.
            world
                .cursor
                .op_params_mut((setup_idx, op_idx))
                .per_side_offsets_mm = Some([x_neg_off, x_pos_off, y_neg_off, y_pos_off]);
            Ok(())
        }
        (BoundaryMode::ModelBoundingBox, BoundaryContainmentModifier::ToolOutside) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelBoundingBox,
                    containment: ToolContainmentMode::ToolOutsideBoundary,
                    offset_mm: 0.5,
                    per_side_offsets_mm: Some([0.0, 0.0, 1.0, 1.0]),
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::PrimaryRough),
            )
        }
        (BoundaryMode::ModelBoundingBox, BoundaryContainmentModifier::CollapsedNegativeOffsets) => {
            let half_x = world.cursor.require_model_features()?.half_size_xy().x;
            let collapse_neg = -(half_x + world.rng.f64_step("col_excess_mm", 2.0, 6.0, 1.0));
            world.cam_boundaries.boundary_gen_warn =
                Some(BoundaryGenWarnKind::CollapsedModelBoundingBox);
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelBoundingBox,
                    containment: ToolContainmentMode::ToolOutsideBoundary,
                    offset_mm: 5.0,
                    per_side_offsets_mm: Some([collapse_neg, collapse_neg, 0.0, 0.0]),
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::PrimaryRough),
            )
        }
        (BoundaryMode::SelectedRegion, BoundaryContainmentModifier::NoContours) => {
            world.cam_boundaries.boundary_gen_warn =
                Some(BoundaryGenWarnKind::EmptySelectedRegions);
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::SelectedRegions,
                    containment: ToolContainmentMode::ToolInsideBoundary,
                    offset_mm: 0.0,
                    ..ContextBoundarySpec::default()
                },
                None,
            )
        }
        (
            BoundaryMode::SelectedRegion,
            modifier @ (BoundaryContainmentModifier::ToolInside
            | BoundaryContainmentModifier::ToolOutside),
        ) => {
            let archetype = world
                .cursor
                .model_features
                .as_ref()
                .and_then(|f| f.archetype);
            if archetype == Some(ModelArchetype::PrismaticBlock)
                && modifier == BoundaryContainmentModifier::ToolInside
            {
                apply_centered_inset_selected_region(world)
            } else {
                apply_overhanging_wall_selected_region(world, modifier)
            }
        }
        (other_mode, other_mod) => Err(StepError::InvalidParameter(format!(
            "unsupported boundary combination ({other_mode:?}, {other_mod:?})"
        ))),
    }
}

fn apply_boundary_region_modifier(
    world: &mut BddWorld,
    mode: BoundaryMode,
    modifier: BoundaryRegionModifier,
) -> Result<(), StepError> {
    let _ = world.cursor.require_op_coords()?;
    match (mode, modifier) {
        (BoundaryMode::ModelSilhouette, BoundaryRegionModifier::FilledThroughHoles) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelSilhouette,
                    containment: ToolContainmentMode::ToolOutsideBoundary,
                    offset_mm: 2.0,
                    silhouette_fill_holes: true,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::FilledHoles),
            )
        }
        (BoundaryMode::ModelSilhouette, BoundaryRegionModifier::UnfilledThroughHoles) => {
            apply_boundary_to_active_op(
                world,
                ContextBoundarySpec {
                    mode: MachiningBoundaryMode::ModelSilhouette,
                    containment: ToolContainmentMode::ToolOutsideBoundary,
                    offset_mm: 2.0,
                    silhouette_fill_holes: false,
                    ..ContextBoundarySpec::default()
                },
                Some(OpTag::UnfilledHoles),
            )
        }
        (BoundaryMode::SelectedRegion, BoundaryRegionModifier::HalfPartRegion) => {
            apply_half_part_selected_region(world)
        }
        (BoundaryMode::SelectedRegion, BoundaryRegionModifier::LShapedDeckAroundBoss) => {
            apply_l_shaped_deck_selected_region(world)
        }
        (BoundaryMode::SelectedRegion, BoundaryRegionModifier::InsetBossRegion) => {
            apply_inset_boss_selected_region(world)
        }
        (other_mode, other_mod) => Err(StepError::InvalidParameter(format!(
            "unsupported boundary combination ({other_mode:?}, {other_mod:?})"
        ))),
    }
}

fn apply_centered_inset_selected_region(world: &mut BddWorld) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let sel_w = features.size_mm.x - world.rng.f64_step("face_sel_inset_x_mm", 16.0, 22.0, 2.0);
    let sel_h = features.size_mm.y - world.rng.f64_step("face_sel_inset_y_mm", 14.0, 18.0, 2.0);
    world.cam_2d.facing_sel_w_mm = sel_w;
    world.cam_2d.facing_sel_h_mm = sel_h;
    apply_boundary_to_active_op(
        world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::SelectedRegions,
            containment: ToolContainmentMode::ToolInsideBoundary,
            offset_mm: 0.0,
            selected_rect_xy: Some((DVec2::ZERO, DVec2::new(sel_w, sel_h))),
            ..ContextBoundarySpec::default()
        },
        Some(OpTag::ToolInside),
    )
}

fn apply_overhanging_wall_selected_region(
    world: &mut BddWorld,
    modifier: BoundaryContainmentModifier,
) -> Result<(), StepError> {
    let features = world.cursor.require_model_features()?.clone();
    let wall_len = features.size_mm.x;
    let win_cx = 0.5 * wall_len;
    // Reuse the window width from the sibling undercut op if already generated so both compare the exact same window.
    let sibling_tag = match modifier {
        BoundaryContainmentModifier::ToolInside => OpTag::ToolOutside,
        _ => OpTag::ToolInside,
    };
    let win_w = world
        .cursor
        .op_params_by_tag(sibling_tag)
        .ok()
        .and_then(|p| p.region_size_xy_mm.map(|s| s.x))
        .unwrap_or_else(|| world.rng.f64_step("u3d_win_w_mm", 14.0, 18.0, 1.0));
    let (containment, offset_mm, tag) = match modifier {
        BoundaryContainmentModifier::ToolInside => (
            ToolContainmentMode::ToolInsideBoundary,
            0.0,
            OpTag::ToolInside,
        ),
        _ => (
            ToolContainmentMode::ToolOutsideBoundary,
            world.rng.f64_step("u3d_out_off_mm", 0.5, 1.5, 0.5),
            OpTag::ToolOutside,
        ),
    };
    apply_boundary_to_active_op(
        world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::SelectedRegions,
            containment,
            offset_mm,
            selected_rect_xy: Some((DVec2::new(win_cx, 22.0), DVec2::new(win_w, 14.0))),
            ..ContextBoundarySpec::default()
        },
        Some(tag),
    )
}

fn apply_half_part_selected_region(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let shift_x = world.rng.f64_step("deburr_split_shift_mm", -4.0, 4.0, 2.0);
    let aabb = {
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
        let resolved = setup
            .resolve_immutable(doc, DisplayUnit::Millimeter)
            .map_err(|e| {
                StepError::Execution(format!("resolve setup for half-part region: {e}"))
            })?;
        resolved.model_aabb_wcs
    };
    let split_x = 0.5 * (aabb.min.x + aabb.max.x) + shift_x;
    let left_w = (split_x - (-10.0)).max(10.0);
    let left_cx = -10.0 + 0.5 * left_w;
    let center = DVec2::new(left_cx, 0.5 * (aabb.min.y + aabb.max.y));
    let size = DVec2::new(left_w, aabb.size().y + 20.0);

    apply_boundary_to_active_op(
        world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::SelectedRegions,
            containment: ToolContainmentMode::ToolCenterOnBoundary,
            offset_mm: 0.0,
            selected_rect_xy: Some((center, size)),
            ..ContextBoundarySpec::default()
        },
        Some(OpTag::RestrictedRegion),
    )?;
    world.cursor.op_params_mut((setup_idx, op_idx)).split_x_mm = Some(split_x);
    Ok(())
}

fn apply_l_shaped_deck_selected_region(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let arm = features
        .l_arm_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.l_arm_mm".to_string()))?;
    let deck_z = features
        .deck_z_mm
        .ok_or_else(|| StepError::MissingState("ModelFeatures.deck_z_mm".to_string()))?;
    let (boss_min, boss_max) = features
        .boss_bounds_xy
        .ok_or_else(|| StepError::MissingState("ModelFeatures.boss_bounds_xy".to_string()))?;
    let boss_w = boss_max.x - boss_min.x;
    let boss_c = 0.5 * (boss_min.x + boss_max.x);
    let full = 2.0 * arm;

    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    let sk_id = format!("sk_l_boss_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "L-Shape + Raised Boss", &setup_id);
    let pts = [
        DVec2::new(0.0, 0.0),
        DVec2::new(full, 0.0),
        DVec2::new(full, arm),
        DVec2::new(arm, arm),
        DVec2::new(arm, full),
        DVec2::new(0.0, full),
    ];
    sk.entities.push(SketchEntityEntry {
        id: "e_l_outer".to_string(),
        name: "L Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(closed_polygon_polyline(&pts)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_boss".to_string(),
        name: "Raised Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(boss_c),
            y: ParamLength::from_mm(boss_c),
            width: ParamLength::from_mm(boss_w),
            height: ParamLength::from_mm(boss_w),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let l_region_id = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing L-shape region with boss island".to_string()))?
        .id
        .clone();

    let mut project = world.edit_project_doc()?;
    project.sketches.push(sk);
    let sk_idx = project.sketches.len().saturating_sub(1);

    drop(project);

    world.cursor.active_sketch_idx = Some(sk_idx);

    let mut op = active_op_mut(world)?;
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: l_region_id,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, deck_z);
    op.passes.multiple_depths = true;
    op.passes.max_stepdown = ParamLength::from_mm(2.0);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    if let StrategyParams::Facing(p) = op.strategy_mut() {
        p.boundary.boundary_mode = MachiningBoundaryMode::SelectedRegions;
        p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
        p.stepover = ParamLength::from_mm(4.0);
        p.pass_extension = ParamLength::from_mm(2.0);
        p.finishing_stepdown = Some(ParamLength::from_mm(0.4));
    }

    drop(op);
    world
        .cursor
        .tag_op(OpTag::RestrictedRegion, setup_idx, op_idx);
    Ok(())
}

fn apply_inset_boss_selected_region(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    let boss_r = features.island_radius_mm.unwrap_or(8.0);
    let margin = world.rng.f64_step("s1_boundary_inset_mm", 6.0, 9.0, 1.0);
    let bx = (0.5 * features.size_mm.x - margin).max(boss_r + 12.0);
    let by = (0.5 * features.size_mm.y - margin).max(boss_r + 12.0);
    let radial_stl = world.rng.f64_step("s1_rough_radial_stl_mm", 0.3, 0.5, 0.1);
    let axial_stl = world.rng.f64_step("s1_rough_axial_stl_mm", 0.3, 0.5, 0.1);

    let rough_d = world
        .cursor
        .op_params((setup_idx, op_idx))
        .and_then(|p| p.tool_radius_mm)
        .map_or(10.0, |r| 2.0 * r);

    apply_boundary_to_active_op(
        world,
        ContextBoundarySpec {
            mode: MachiningBoundaryMode::SelectedRegions,
            containment: ToolContainmentMode::ToolInsideBoundary,
            offset_mm: 0.0,
            selected_rect_xy: Some((DVec2::ZERO, DVec2::new(2.0 * bx, 2.0 * by))),
            ..ContextBoundarySpec::default()
        },
        Some(OpTag::PrimaryRough),
    )?;

    let mut op = active_op_mut(world)?;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op.passes.stock_to_leave_radial = ParamLength::from_mm(radial_stl);
    op.passes.stock_to_leave_axial = ParamLength::from_mm(axial_stl);
    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
        p.max_roughing_stepdown = ParamLength::from_mm(3.0);
        p.fine_stepdown = ParamLength::from_mm(0.0);
    }

    drop(op);
    world.cam_3d.surface_boundary_rest = Some(crate::steps::cam_3d::SurfaceBoundaryRestState {
        boundary_half_x_mm: bx,
        boundary_half_y_mm: by,
        boss_radius_mm: boss_r,
        rough_tool_d_mm: rough_d,
        finish_tool_d_mm: 0.0,
        sketch_id: format!("sk_bnd_{}_{}", setup_idx + 1, op_idx + 1),
        sketch_entity_id: "rect_1".to_string(),
    });
    Ok(())
}

// ── 2.5D & 3D Operation Pass Modifiers ───────────────────────────────────────────────────────────

fn given_finishing_pass_modifier(
    world: &mut BddWorld,
    modifier: FinishingPassModifier,
) -> Result<(), StepError> {
    match modifier {
        FinishingPassModifier::WaterlineRampedWithStockAllowance
        | FinishingPassModifier::PositiveGougeTolerance
        | FinishingPassModifier::LifecyclePregeneratedExtra
        | FinishingPassModifier::CornerAndConcaveArcPocket
        | FinishingPassModifier::AggressiveLowPowerCut => {
            super::passes_3d::apply_finishing_3d_pass_modifier(world, modifier)
        }
        FinishingPassModifier::PencilValleyCleanupFromReference
        | FinishingPassModifier::ParallelCrossPassOneWayClimbSlope
        | FinishingPassModifier::ScallopConstantCuspInsideOut => {
            crate::steps::cam_3d::apply_extended_finishing_modifier(world, modifier)
        }
    }
}

fn given_pocket_boundary_modifier(
    world: &mut BddWorld,
    modifier: PocketBoundaryModifier,
) -> Result<(), StepError> {
    match modifier {
        PocketBoundaryModifier::ClosedOuterBoundary => apply_2d_pocket_outer_boundary(world, false),
        PocketBoundaryModifier::OpenOuterBoundary => apply_2d_pocket_outer_boundary(world, true),
        PocketBoundaryModifier::InsideOutIslandSliver => apply_inside_out_island_sliver(world),
        other => super::passes_2d::apply_pocket_boundary_modifier(world, other),
    }
}

fn given_contour_and_allowance_modifier(
    world: &mut BddWorld,
    modifier: ContourAndAllowanceModifier,
) -> Result<(), StepError> {
    match modifier {
        ContourAndAllowanceModifier::RadialStockToLeave => apply_radial_stock_to_leave(world),
        ContourAndAllowanceModifier::RestMachiningFromPrevious => {
            apply_rest_machining_from_previous(world)
        }
        ContourAndAllowanceModifier::OpenChainTangentialExtension => {
            apply_contour_open_chain(world, false)
        }
        ContourAndAllowanceModifier::ClipToStockBounds => apply_contour_open_chain(world, true),
        other => super::passes_2d::apply_contour_modifier(world, other),
    }
}

fn given_vcarve_and_setup_region_modifier(
    world: &mut BddWorld,
    modifier: VCarveAndSetupRegionModifier,
) -> Result<(), StepError> {
    match modifier {
        VCarveAndSetupRegionModifier::FixtureAvoidanceClearance
        | VCarveAndSetupRegionModifier::TwoStageFlatClearing
        | VCarveAndSetupRegionModifier::MaleInlayPlug => {
            super::passes_2d::apply_vcarve_region_modifier(world, modifier)
        }
        VCarveAndSetupRegionModifier::SharedFacePocketRegion
        | VCarveAndSetupRegionModifier::TwoZoneAcrossStockPockets
        | VCarveAndSetupRegionModifier::CentralThroughCutPocket => {
            super::passes_setups_post::apply_setups_post_pass_modifier(world, modifier)
        }
    }
}

fn given_drilling_threading_modifier(
    world: &mut BddWorld,
    modifier: DrillingThreadingModifier,
) -> Result<(), StepError> {
    match modifier {
        DrillingThreadingModifier::DeepPeckBreakthrough
        | DrillingThreadingModifier::ChipBreakingBreakthrough
        | DrillingThreadingModifier::InnerArcFeedAndChipClear
        | DrillingThreadingModifier::CenterlineFeedCompensation => {
            super::passes_2d::apply_drilling_threading_2d_modifier(world, modifier)
        }
        DrillingThreadingModifier::PilotHoleThroughPlate
        | DrillingThreadingModifier::PreDrilledInternalThread
        | DrillingThreadingModifier::ThreadMillFaultTarget => {
            super::passes_reach::apply_drilling_threading_reach_modifier(world, modifier)
        }
        DrillingThreadingModifier::LeftHandMultiPassSpringMetricThread => {
            crate::steps::cam_3d::apply_left_hand_metric_thread_modifier(world)
        }
    }
}

fn given_undercut_deburr_modifier(
    world: &mut BddWorld,
    modifier: UndercutDeburrModifier,
) -> Result<(), StepError> {
    match modifier {
        UndercutDeburrModifier::ShelfWallClearance
        | UndercutDeburrModifier::OpenEndedUndercut
        | UndercutDeburrModifier::UndersideBackChamfer => {
            super::passes_3d::apply_undercut_deburr_3d_modifier(world, modifier)
        }
        UndercutDeburrModifier::AutoDetectSharpUpperEdges
        | UndercutDeburrModifier::PositiveNeckClearance
        | UndercutDeburrModifier::MissingPreslotUndercut => {
            super::passes_reach::apply_undercut_deburr_reach_modifier(world, modifier)
        }
        UndercutDeburrModifier::MultiPassSpringDeburrExtensions
        | UndercutDeburrModifier::CuspDrivenUndercutLeadoutClearance => {
            crate::steps::cam_3d::apply_extended_undercut_deburr_modifier(world, modifier)
        }
    }
}

fn given_groove_and_dovetail_modifier(
    world: &mut BddWorld,
    modifier: GrooveAndDovetailModifier,
) -> Result<(), StepError> {
    match modifier {
        GrooveAndDovetailModifier::OverhangingRoofTslotUndercut => {
            super::passes_rotary::apply_overhanging_roof_tslot_undercut(world)
        }
        GrooveAndDovetailModifier::KeywayEntryBoreCenter
        | GrooveAndDovetailModifier::SideGrooveUndercut
        | GrooveAndDovetailModifier::ExternalDovetailRail => {
            crate::steps::cam_3d::apply_extended_groove_dovetail_modifier(world, modifier)
        }
    }
}

fn given_rotary_wrapped_modifier(
    world: &mut BddWorld,
    modifier: RotaryWrappedModifier,
) -> Result<(), StepError> {
    match modifier {
        RotaryWrappedModifier::WrappedCylindricalSketchPocket => {
            crate::steps::cam_3d::apply_wrapped_cylindrical_sketch_modifier(world)
        }
        other => super::passes_rotary::apply_rotary_wrapped_modifier(world, other),
    }
}

fn apply_2d_pocket_outer_boundary(world: &mut BddWorld, open_outer: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let (setup_id, stock_w, stock_h) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;
        let (sw, sh) = match &setup.stock {
            StockConfig::FixedBox {
                width_x, depth_y, ..
            } => (width_x.value_mm, depth_y.value_mm),
            _ => (64.0, 54.0),
        };
        (setup.id.clone(), sw, sh)
    };

    // Reuse an existing shared rectangular pocket sketch on this setup if one already exists.
    let shared_sketch_id = format!("sk_2d_pkt_shared_{}", setup_idx + 1);
    let existing_bounds = world
        .cursor
        .op_params
        .values()
        .find_map(|p| p.region_center_xy_mm.zip(p.region_size_xy_mm));
    let (center, size) = if let Some((c, s)) = existing_bounds {
        (c, s)
    } else {
        let pkt_w = world.rng.f64_step("open_pkt_w_mm", 26.0, 34.0, 2.0);
        let pkt_h = world.rng.f64_step("open_pkt_h_mm", 18.0, 24.0, 2.0);
        let cx = 0.5 * stock_w;
        let cy = 0.5 * stock_h;
        let sk = make_centered_rect_sketch(
            &shared_sketch_id,
            "Boundary Sketch",
            &setup_id,
            cx,
            cy,
            pkt_w,
            pkt_h,
        );
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
        let sk_idx = project.sketches.len().saturating_sub(1);

        drop(project);

        world.cursor.active_sketch_idx = Some(sk_idx);
        (DVec2::new(cx, cy), DVec2::new(pkt_w, pkt_h))
    };

    let is_adaptive = {
        let mut op = active_op_mut(world)?;
        op.selections.push(GeometrySelectionItem::SketchEntity {
            sketch_id: shared_sketch_id,
            entity_id: "rect_1".to_string(),
            reverse: false,
            side_flip: false,
        });
        let mut adaptive = false;
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.treat_outer_boundary_as_open = open_outer;
            adaptive = matches!(p.strategy, PocketStrategyKind::Adaptive(_));
        }
        adaptive
    };

    let tag = if !open_outer {
        OpTag::ClosedPocket
    } else if is_adaptive {
        OpTag::OpenPocketAdaptive
    } else {
        OpTag::OpenPocket
    };
    world.cursor.tag_op(tag, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.region_center_xy_mm = Some(center);
    params.region_size_xy_mm = Some(size);
    Ok(())
}

fn apply_inside_out_island_sliver(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let tool_d = world.rng.f64_step("isl_tool_d_mm", 3.5, 5.0, 0.5);
    let tool_r = 0.5 * tool_d;
    let stepover = tool_d * 0.45;
    let island_half = world.rng.f64_step("isl_half_mm", 4.5, 6.5, 0.5);
    let rem = world.rng.f64_step("isl_sliver_rem_mm", 0.10, 0.25, 0.05);
    let channel_w = 2.0 * tool_r + 2.0 * (2.0 * stepover + rem);
    let outer_w = 2.0 * (island_half + channel_w);
    let outer_h = outer_w + 6.0;

    let setup_id = {
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = fixed_box_stock(outer_w + 16.0, outer_h + 16.0, 12.0, 0.0);
        setup.id.clone()
    };

    let sk_id = format!("sk_isl_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Island Pocket", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_outer".to_string(),
        name: "Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, outer_w, outer_h)),
    });
    sk.entities.push(SketchEntityEntry {
        id: "ent_island".to_string(),
        name: "Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(
            0.0,
            0.0,
            2.0 * island_half,
            2.0 * island_half,
        )),
    });
    sk.rebuild_regions(None);
    let annular_reg = sk
        .regions
        .iter()
        .find(|r| !r.islands_cw.is_empty())
        .ok_or_else(|| StepError::Execution("missing annular island pocket region".to_string()))?
        .id
        .clone();

    let tool = flat_endmill("t_isl_ctx", 11, tool_d)
        .flute_length(16.0)
        .stickout(25.0)
        .build();
    let tool_id = tool.id.clone();

    let sk_idx = {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
        project.ensure_tool_embedded(&tool);
        project.sketches.len().saturating_sub(1)
    };
    world.cursor.active_sketch_idx = Some(sk_idx);

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = Some("al_flat".to_string());
    op.selections.push(GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: annular_reg,
    });
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
    op.passes.multiple_depths = false;
    op.linking.entry_mode = EntryStrategy::HelicalRamp;
    op.linking.min_ramp_diameter = ParamLength::from_mm(tool_d * 0.4);
    if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
        p.boundary_mode = PocketBoundaryMode::SelectedPockets;
        p.strategy = PocketStrategyKind::ContourParallel;
        p.pass_order = PocketPassOrder::InsideOut;
        p.stepover = ParamLength::from_mm(stepover);
        p.finish_wall_pass = false;
    }

    drop(op);
    world.cursor.tag_op(OpTag::PrimaryRough, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.island_half_mm = Some(island_half);
    params.tool_radius_mm = Some(tool_r);
    Ok(())
}

fn apply_radial_stock_to_leave(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let is_adaptive_3d = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .is_some_and(|o| o.kind == chip_cam::OperationKind::Adaptive3D);
    let rough_stl = if is_adaptive_3d {
        world
            .rng
            .f64_step("a3d_rest_rough_stl_mm", 0.65, 0.95, 0.10)
    } else {
        world.rng.f64_step("rest_rough_stl_mm", 0.15, 0.30, 0.05)
    };
    let mut op = active_op_mut(world)?;
    op.passes.stock_to_leave_radial = ParamLength::from_mm(rough_stl);
    if is_adaptive_3d {
        op.name = "3D Adaptive Rough".to_string();
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
            p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
            p.max_roughing_stepdown = ParamLength::from_mm(6.0);
            p.fine_stepdown = ParamLength::from_mm(0.0);
            p.detect_flats = false;
            p.adaptive.optimal_load = ParamLength::from_mm(3.5);
        }
    }
    drop(op);
    world.cursor.tag_op(OpTag::PrimaryRough, setup_idx, op_idx);
    world
        .cursor
        .op_params_mut((setup_idx, op_idx))
        .rough_stock_to_leave_mm = Some(rough_stl);
    Ok(())
}

fn apply_rest_machining_from_previous(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let prev_op_idx = op_idx.checked_sub(1).ok_or_else(|| {
        StepError::MissingState(
            "rest-machining-from-previous requires a preceding operation in the active setup"
                .to_string(),
        )
    })?;
    let (prev_op_id, prev_selections, prev_heights, prev_multi_depths, prev_3d_boundary) = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(prev_op_idx))
        .map(|o| {
            let bnd = match &o.strategy {
                Some(StrategyParams::Adaptive3D(p)) => Some(p.boundary.clone()),
                _ => None,
            };
            (
                o.id.clone(),
                o.selections.clone(),
                o.heights.clone(),
                o.passes.multiple_depths,
                bnd,
            )
        })
        .ok_or_else(|| StepError::MissingState(format!("preceding op {prev_op_idx}")))?;

    let finish_d = world
        .cursor
        .op_params((setup_idx, op_idx))
        .and_then(|p| p.tool_radius_mm)
        .map_or(3.0, |r| 2.0 * r);

    let mut op = active_op_mut(world)?;
    let is_3d_parallel = matches!(op.strategy, Some(StrategyParams::Parallel3D(_)))
        || op.kind == chip_cam::OperationKind::Parallel3D;
    let is_3d_adaptive = matches!(op.strategy, Some(StrategyParams::Adaptive3D(_)))
        || op.kind == chip_cam::OperationKind::Adaptive3D;
    let inherited_2d_pocket = !is_3d_parallel
        && !is_3d_adaptive
        && op.selections.is_empty()
        && !prev_selections.is_empty();
    if is_3d_parallel {
        if op.selections.is_empty() && !prev_selections.is_empty() {
            op.selections = prev_selections;
        }
        op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
        if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
            if let Some(bnd) = prev_3d_boundary {
                p.boundary = bnd;
            }
            p.stepover = ParamLength::from_mm(0.35 * finish_d);
            p.pass_angle_deg = 0.0;
            p.cut_direction = ParallelCutDirection::ZigZag;
        }
    } else if is_3d_adaptive {
        op.name = "3D Adaptive Rest".to_string();
        op.heights = prev_heights;
        op.passes.stock_to_leave_radial = ParamLength::from_mm(0.10);
        op.passes.stock_to_leave_axial = ParamLength::from_mm(0.20);
        if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
            if let Some(bnd) = prev_3d_boundary {
                p.boundary = bnd;
            }
            p.max_roughing_stepdown = ParamLength::from_mm(6.0);
            p.fine_stepdown = ParamLength::from_mm(2.0);
            p.detect_flats = true;
            p.adaptive.optimal_load = ParamLength::from_mm((0.40 * finish_d).clamp(0.9, 1.5));
        }
    } else if inherited_2d_pocket {
        op.selections = prev_selections;
        op.heights = prev_heights;
        op.passes.multiple_depths = prev_multi_depths;
        if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
            p.stepover = ParamLength::from_mm(finish_d * 0.4);
        }
    }
    op.passes.rest_machining = RestMachiningConfig {
        mode: RestMachiningMode::FromPrecedingOperations {
            source_op_ids: vec![prev_op_id],
        },
        rest_overlap: ParamLength::from_mm(0.30),
        min_rest_thickness: ParamLength::from_mm(if inherited_2d_pocket { 0.05 } else { 0.08 }),
    };
    drop(op);
    if is_3d_parallel && let Some(st) = world.cam_3d.surface_boundary_rest.as_mut() {
        st.finish_tool_d_mm = finish_d;
    }
    world.cam_2d.rest_finish_d_mm = finish_d;
    world.cursor.tag_op(OpTag::RestFinish, setup_idx, op_idx);
    Ok(())
}

fn apply_contour_open_chain(world: &mut BddWorld, clip_to_stock: bool) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let features = world.cursor.require_model_features()?.clone();
    if features.archetype != Some(ModelArchetype::PrismaticBlock) {
        return Err(StepError::MissingState(
            "open-chain contour expects a prismatic-block 3D model".to_string(),
        ));
    }
    let lx = features.size_mm.x;
    let ly = features.size_mm.y;
    let mid_y = 0.5 * ly;

    let (x0, x1, ext) = if clip_to_stock {
        let over = world.rng.f64_step("cnt_clip_over_mm", 8.0, 14.0, 2.0);
        (-over, lx + over, 0.0)
    } else {
        let inset = world.rng.f64_step("cnt_ext_inset_mm", 4.0, 7.0, 1.0);
        let ext = world.rng.f64_step("cnt_ext_mm", 4.0, 8.0, 1.0);
        (inset, lx - inset, ext)
    };

    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    let sk_id = format!("sk_cnt_{}_{}", setup_idx + 1, op_idx + 1);
    let mut sk = SketchLayer::new(&sk_id, "Open Chain", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "e_line".to_string(),
        name: "Open Line".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(x0, mid_y),
            DVec2::new(x1, mid_y),
        ])),
    });
    sk.rebuild_regions(None);

    let mut project = world.edit_project_doc()?;
    project.sketches.push(sk);
    let sk_idx = project.sketches.len().saturating_sub(1);

    drop(project);

    world.cursor.active_sketch_idx = Some(sk_idx);

    let mut op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "e_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    if let StrategyParams::Contour2D(p) = op.strategy_mut() {
        p.compensation = ContourCompensation::CenterOff;
        p.open_chain_extension = ParamLength::from_mm(ext);
        p.clip_to_stock_bounds = clip_to_stock;
    }

    drop(op);
    world.cursor.tag_op(OpTag::PrimaryRough, setup_idx, op_idx);
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.open_line_x_span_mm = Some((x0, x1));
    params.extension_mm = Some(ext);
    params.stock_half_xy_mm = Some(DVec2::new(0.5 * lx, 0.5 * ly));
    Ok(())
}
