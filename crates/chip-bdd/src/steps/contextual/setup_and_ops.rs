//! Contextual `Given` templates for 3D model archetypes, setups/stock presets, and CAM operations.

use chip_cad::SurfaceKind;
use chip_cam::{
    AdaptiveClearingParams, ContourCompensation, Deburr3DParams, GeometrySelectionItem,
    HeightReference, HeightSpec, ParallelCutDirection, PocketStrategyKind, StockConfig,
    StrategyParams, Undercut3DParams,
};
use chip_math::{ParamLength, approx_eq};

use super::boundaries_and_passes::apply_boundary_modifier;
use crate::{
    builders::world_context::{
        active_op_mut, add_contextual_setup, append_contextual_operation, attach_model_archetype,
    },
    context::{ModelArchetype, OpTag, SetupTag},
    registry::{StepError, StepRegistry},
    steps::params::{
        BoundaryMode, BoundaryModifier, CamOpKind, CutterClass, SetupKind, StockPreset,
    },
    template::StepArgs,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param("a {model:ModelArchetype} 3D model", given_model_archetype);
    reg.given_template(
        "a {kind:SetupKind} setup with {stock:StockPreset} stock",
        given_setup_with_stock,
    );
    reg.given_param("a {op:CamOpKind} operation", given_cam_operation);
    reg.given_template(
        "a {op:CamOpKind} operation with a {cutter:CutterClass} cutter",
        given_cam_operation_with_cutter,
    );
    reg.given_template(
        "a {op:CamOpKind} operation with {modifier:BoundaryModifier} {mode:BoundaryMode} boundary",
        given_cam_operation_with_boundary,
    );
}

fn given_model_archetype(world: &mut BddWorld, model: ModelArchetype) -> Result<(), StepError> {
    let _features = attach_model_archetype(world, model)?;
    Ok(())
}

fn given_setup_with_stock(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;
    let tag = match stock {
        StockPreset::Cylindrical => Some(SetupTag::CylindricalStock),
        StockPreset::RectangularBox
        | StockPreset::ExtendedRectangularBox
        | StockPreset::ExactModelBox
        | StockPreset::DeepRectangularBox => {
            if world.cursor.setup_tags.contains_key(&SetupTag::Primary) {
                Some(SetupTag::Secondary)
            } else {
                Some(SetupTag::Primary)
            }
        }
    };
    let setup_idx = add_contextual_setup(world, kind.to_context(), stock.to_context(), tag)?;
    if matches!(
        stock,
        StockPreset::RectangularBox | StockPreset::ExtendedRectangularBox
    ) {
        world.cursor.tag_setup(SetupTag::BoxStock, setup_idx);
    }
    Ok(())
}

fn given_cam_operation(world: &mut BddWorld, op: CamOpKind) -> Result<(), StepError> {
    append_configured_operation(world, op, None)?;
    Ok(())
}

fn given_cam_operation_with_cutter(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let op: CamOpKind = args.param("op")?;
    let cutter: CutterClass = args.param("cutter")?;
    append_configured_operation(world, op, Some(cutter))?;
    Ok(())
}

fn given_cam_operation_with_boundary(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let op: CamOpKind = args.param("op")?;
    let modifier: BoundaryModifier = args.param("modifier")?;
    let mode: BoundaryMode = args.param("mode")?;
    append_configured_operation(world, op, None)?;
    apply_boundary_modifier(world, mode, Some(modifier))
}

fn append_configured_operation(
    world: &mut BddWorld,
    op_kind: CamOpKind,
    cutter: Option<CutterClass>,
) -> Result<(usize, usize), StepError> {
    let default_tag = match op_kind {
        CamOpKind::Parallel3D => Some(OpTag::PrimaryFinish),
        CamOpKind::Scallop3D => Some(OpTag::SecondaryFinish),
        CamOpKind::Adaptive3D | CamOpKind::Facing | CamOpKind::Contour2D => {
            if world.cursor.op_tags.contains_key(&OpTag::PrimaryRough) {
                None
            } else {
                Some(OpTag::PrimaryRough)
            }
        }
        _ => None,
    };

    let coords = append_contextual_operation(
        world,
        op_kind.operation_kind(),
        op_kind.display_name(),
        cutter.map(CutterClass::to_context),
        default_tag,
    )?;

    let features = world.cursor.model_features.clone();
    let is_cyl_stock = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(coords.0))
        .is_some_and(|s| matches!(s.stock, StockConfig::FixedCylinder { .. }));

    // Auto-bind pocket floor planar face for PocketedPlateWithIsland 2D Adaptive operations.
    let pocket_floor_sel = if matches!(op_kind, CamOpKind::Adaptive2D | CamOpKind::Pocket2D)
        && features
            .as_ref()
            .is_some_and(|f| f.archetype == Some(ModelArchetype::PocketedPlateWithIsland))
    {
        let floor_z = features
            .as_ref()
            .and_then(|f| f.pocket_floor_z_mm)
            .unwrap_or(10.0);
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let floor = doc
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
                StepError::Execution(format!("missing pocket floor face at Z={floor_z}"))
            })?;
        let binding = doc
            .bind_face(floor.id)
            .ok_or_else(|| StepError::Execution("failed to bind pocket floor face".to_string()))?;
        Some(GeometrySelectionItem::PlanarFace { binding })
    } else {
        None
    };

    let op = active_op_mut(world)?;
    match op_kind {
        CamOpKind::Parallel3D => {
            if let Some(radius) = features.as_ref().and_then(|f| f.outer_radius_mm) {
                op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
            }
            if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
                p.use_cusp_height = false;
                p.stepover = ParamLength::from_mm(2.0);
                p.cut_direction = ParallelCutDirection::ZigZag;
            }
        }
        CamOpKind::Scallop3D => {
            if let Some(radius) = features.as_ref().and_then(|f| f.outer_radius_mm) {
                op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
            }
            if let StrategyParams::Scallop3D(p) = op.strategy_mut() {
                p.cusp_height = ParamLength::from_mm(0.15);
                p.max_stepover = ParamLength::from_mm(2.0);
                p.min_stepover = ParamLength::from_mm(0.5);
            }
        }
        CamOpKind::Adaptive3D => match features.as_ref().and_then(|f| f.archetype) {
            Some(ModelArchetype::CircularDome) => {
                let radius = features
                    .as_ref()
                    .and_then(|f| f.outer_radius_mm)
                    .unwrap_or(18.0);
                let bottom_off = if is_cyl_stock { -(radius - 2.0) } else { -12.0 };
                op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, bottom_off);
                op.passes.stock_to_leave_radial = ParamLength::from_mm(0.3);
                op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
                if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                    p.max_roughing_stepdown =
                        ParamLength::from_mm(if is_cyl_stock { 7.0 } else { 6.0 });
                    p.fine_stepdown = ParamLength::from_mm(if is_cyl_stock { 3.5 } else { 3.0 });
                    p.adaptive.optimal_load = ParamLength::from_mm(2.0);
                }
            }
            Some(ModelArchetype::HollowRing) => {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                    p.max_roughing_stepdown = ParamLength::from_mm(5.0);
                    p.fine_stepdown = ParamLength::from_mm(0.0);
                }
            }
            Some(ModelArchetype::ConcaveWaisted) => {
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                    p.max_roughing_stepdown = ParamLength::from_mm(5.0);
                    p.fine_stepdown = ParamLength::from_mm(0.0);
                }
            }
            _ => {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            }
        },
        CamOpKind::Facing => {
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
        }
        CamOpKind::Undercut3D => {
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
                z_stepdown: ParamLength::from_mm(0.5),
                ..Undercut3DParams::default()
            }));
        }
        CamOpKind::Deburr3D => {
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                auto_detect_edges: true,
                ..Deburr3DParams::default()
            }));
        }
        CamOpKind::Pocket2D => {
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
            op.passes.multiple_depths = false;
            op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
            op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.strategy = PocketStrategyKind::ContourParallel;
                p.stepover = ParamLength::from_mm(2.4);
            }
        }
        CamOpKind::Adaptive2D => {
            if let Some(sel) = pocket_floor_sel {
                op.selections.push(sel);
            } else {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
                op.passes.multiple_depths = false;
                op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
                op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            }
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.strategy = PocketStrategyKind::Adaptive(AdaptiveClearingParams::default());
                p.stepover = ParamLength::from_mm(2.4);
            }
        }
        CamOpKind::Contour2D => {
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
            op.passes.multiple_depths = false;
            op.linking.lead_in.enabled = false;
            if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                p.compensation = ContourCompensation::CenterOff;
            }
        }
    }

    Ok(coords)
}
