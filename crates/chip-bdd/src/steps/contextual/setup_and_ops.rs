//! Contextual `Given` templates for 3D model archetypes, setups/stock presets, and CAM operations.

use chip_cad::{SurfaceKind, find_same_diameter_holes};
use chip_cam::{
    AdaptiveClearingParams, BoxAnchor27, ChamferSourceMode, ChamferTraceMode, ContourCompensation,
    Deburr3DParams, DovetailMode, GeometrySelectionItem, HeightReference, HeightSpec,
    HoleMachiningMode, MachiningBoundaryMode, ParallelCutDirection, PocketStrategyKind,
    Rotary4AxisPattern, RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode,
    SlotUndercutMode, StockAxis, StockConfig, StrategyParams, ToolContainmentMode,
    Undercut3DParams, WcsOriginMode,
};
use chip_math::{DVec2, DisplayUnit, ParamLength, approx_eq};
use chip_sketch::{
    RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef,
};

use super::boundaries_and_passes::apply_boundary_containment_modifier;
use crate::{
    builders::{
        geometry::{open_polyline, rect_ccw_centered},
        project::fixed_box_stock,
        world_context::{
            active_op_mut, active_setup_mut, add_contextual_setup, append_contextual_operation,
            attach_model_archetype,
        },
    },
    context::{ModelArchetype, OpTag, SetupTag},
    registry::{StepError, StepRegistry},
    steps::params::{
        BoundaryContainmentModifier, BoundaryMode, CamOpKind, CavityEntryMode, CutterClass,
        SetupKind, StockPreset,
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
        "a {op:CamOpKind} operation with {modifier:BoundaryContainmentModifier} {mode:BoundaryMode} boundary",
        given_cam_operation_with_boundary,
    );
    reg.given_template(
        "a {op:CamOpKind} operation with {entry:CavityEntryMode} cavity entry",
        given_cam_operation_with_cavity_entry,
    );
}

fn given_model_archetype(world: &mut BddWorld, model: ModelArchetype) -> Result<(), StepError> {
    let _features = attach_model_archetype(world, model)?;
    Ok(())
}

fn given_setup_with_stock(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let kind: SetupKind = args.param("kind")?;
    let stock: StockPreset = args.param("stock")?;
    if super::passes_setups_post::try_apply_special_setup_preset(world, kind, stock)? {
        return Ok(());
    }
    let tag = match stock {
        StockPreset::Cylindrical => Some(SetupTag::CylindricalStock),
        _ => {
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
        StockPreset::RectangularBox
            | StockPreset::ExtendedRectangularBox
            | StockPreset::FacingAllowanceBox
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
    let modifier: BoundaryContainmentModifier = args.param("modifier")?;
    let mode: BoundaryMode = args.param("mode")?;
    append_configured_operation(world, op, None)?;
    apply_boundary_containment_modifier(world, mode, modifier)
}

fn given_cam_operation_with_cavity_entry(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let op: CamOpKind = args.param("op")?;
    let entry: CavityEntryMode = args.param("entry")?;
    append_configured_operation(world, op, None)?;
    super::passes_pocket2d::apply_cavity_entry_mode(world, entry)
}

pub(crate) fn append_configured_operation(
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
    let (is_cyl_stock, facing_allowance) = world
        .project_doc()
        .and_then(|p| p.setups.get(coords.0))
        .map_or((false, None), |s| match &s.stock {
            StockConfig::FixedCylinder { .. } => (true, None),
            StockConfig::RelativeBox {
                side_pos_x,
                top_offset_z,
                ..
            } if side_pos_x.value_mm >= 8.0 && top_offset_z.value_mm >= 1.5 => {
                (false, Some((side_pos_x.value_mm, top_offset_z.value_mm)))
            }
            _ => (false, None),
        });

    let tool_d = world
        .cursor
        .op_params(coords)
        .and_then(|p| p.tool_radius_mm)
        .map_or(6.0, |r| 2.0 * r);

    // Auto-bind pocket floor planar face for PocketedPlateWithIsland or PocketedPlate 2D Adaptive operations.
    let pocket_floor_sel = if matches!(op_kind, CamOpKind::Adaptive2D | CamOpKind::Pocket2D)
        && features.as_ref().is_some_and(|f| {
            matches!(
                f.archetype,
                Some(ModelArchetype::PocketedPlateWithIsland | ModelArchetype::PocketedPlate)
            )
        }) {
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

    // Auto-bind cylindrical hole faces for Drilling / HelicalBore / HelicalThreadMill.
    let hole_sels: Vec<GeometrySelectionItem> = if matches!(
        op_kind,
        CamOpKind::Drilling | CamOpKind::HelicalBore | CamOpKind::HelicalThreadMill
    ) {
        if let Some(doc) = world.cad_doc.as_ref() {
            doc.faces
                .iter()
                .filter(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
                .filter_map(|f| {
                    doc.bind_face(f.id)
                        .map(|binding| GeometrySelectionItem::CylindricalHole { binding })
                })
                .collect()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    // Auto-bind boss top planar face for EdgeChamfer on SteppedBossPlate.
    let boss_top_sel = if op_kind == CamOpKind::EdgeChamfer
        && features
            .as_ref()
            .is_some_and(|f| f.archetype == Some(ModelArchetype::SteppedBossPlate))
    {
        let top_z = features
            .as_ref()
            .and_then(|f| f.boss_top_z_mm)
            .unwrap_or(16.0);
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { origin_mm, normal }
                    if normal.z > 0.99 && (origin_mm.z - top_z).abs() < 0.05
                )
            })
            .ok_or_else(|| {
                StepError::Execution("missing raised boss top planar face".to_string())
            })?;
        let binding = doc
            .bind_face(face.id)
            .ok_or_else(|| StepError::Execution("bind boss top face".to_string()))?;
        Some(GeometrySelectionItem::PlanarFace { binding })
    } else {
        None
    };

    let has_3d_geometry = world
        .cad_doc
        .as_ref()
        .is_some_and(chip_cad::CadDocument::has_3d_geometry);

    {
        let mut op = active_op_mut(world)?;
        match op_kind {
            CamOpKind::Parallel3D => {
                if let Some(radius) = features.as_ref().and_then(|f| f.outer_radius_mm) {
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(radius - 2.0));
                }
                if features
                    .as_ref()
                    .is_some_and(|f| f.archetype == Some(ModelArchetype::OverhangingRoof))
                {
                    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.2);
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
                    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
                        p.use_cusp_height = false;
                        p.stepover = ParamLength::from_mm(0.55 * tool_d);
                        p.pass_angle_deg = 0.0;
                        p.cut_direction = ParallelCutDirection::ZigZag;
                    }
                    drop(op);
                    if let Some([roof_half_x, stem_half_x, base_h, roof_bot_z, roof_top_z]) =
                        features.as_ref().and_then(|f| f.overhang_roof_spec)
                        && let (Some(proj), Some(doc)) =
                            (world.project_doc(), world.cad_doc.as_ref())
                        && let Ok(resolved) =
                            proj.setups[coords.0].resolve_immutable(doc, DisplayUnit::Millimeter)
                    {
                        let z_shift = resolved.model_aabb_wcs.max.z - roof_top_z;
                        let part_ly_mm = features.as_ref().map_or(32.0, |f| f.size_mm.y);
                        world.cam_3d.overhang_protection =
                            Some(crate::steps::cam_3d::OverhangProtectionState {
                                roof_half_x_mm: roof_half_x,
                                stem_half_x_mm: stem_half_x,
                                part_ly_mm,
                                base_top_z_wcs: base_h + z_shift,
                                roof_bottom_z_wcs: roof_bot_z + z_shift,
                                roof_top_z_wcs: roof_top_z + z_shift,
                                finish_tool_d_mm: tool_d,
                            });
                    }
                } else if features
                    .as_ref()
                    .is_some_and(|f| f.archetype == Some(ModelArchetype::CurvedDome))
                {
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
                    if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
                        p.use_cusp_height = false;
                        p.stepover = ParamLength::from_mm(1.2);
                        p.pass_angle_deg = 0.0;
                        p.cut_direction = ParallelCutDirection::ZigZag;
                    }
                } else if let StrategyParams::Parallel3D(p) = op.strategy_mut() {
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
            CamOpKind::Pencil3D => {
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            }
            CamOpKind::Adaptive3D => match features.as_ref().and_then(|f| f.archetype) {
                Some(ModelArchetype::OverhangingTFlange) => {
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.0);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.1);
                    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
                        p.max_roughing_stepdown = ParamLength::from_mm(4.0);
                        p.fine_stepdown = ParamLength::from_mm(2.0);
                        p.adaptive.optimal_load = ParamLength::from_mm(1.5);
                        p.detect_flats = true;
                    }
                    drop(op);
                    if cutter == Some(CutterClass::ReducedFluteWiderShank) {
                        world.cam_boundaries.overhang_reach_warn =
                            Some(crate::steps::cam_boundaries::OverhangReachWarnKind::Shank);
                    }
                }
                Some(ModelArchetype::TallOverhangingTFlange) => {
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.0);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.1);
                    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
                        p.max_roughing_stepdown = ParamLength::from_mm(6.0);
                        p.fine_stepdown = ParamLength::from_mm(2.0);
                        p.adaptive.optimal_load = ParamLength::from_mm(2.0);
                        p.detect_flats = true;
                    }
                    drop(op);
                    if cutter == Some(CutterClass::LimitedStickout) {
                        world.cam_boundaries.overhang_reach_warn =
                            Some(crate::steps::cam_boundaries::OverhangReachWarnKind::Holder);
                    }
                }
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
                        p.fine_stepdown =
                            ParamLength::from_mm(if is_cyl_stock { 3.5 } else { 3.0 });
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
                Some(ModelArchetype::SteppedSlopedDome) => {
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
                    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
                        p.boundary.tool_containment = ToolContainmentMode::ToolCenterOnBoundary;
                        p.max_roughing_stepdown = ParamLength::from_mm(5.0);
                        p.fine_stepdown = ParamLength::from_mm(0.0);
                        p.detect_flats = false;
                        p.adaptive.optimal_load =
                            ParamLength::from_mm((0.30 * tool_d).clamp(0.8, 2.5));
                    }
                }
                Some(ModelArchetype::ClosedCavityMold) => {
                    let cav_depth = features
                        .as_ref()
                        .and_then(|f| f.pocket_depth_mm)
                        .unwrap_or(6.0);
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cav_depth);
                    op.passes.stock_to_leave_radial = ParamLength::from_mm(0.2);
                    op.passes.stock_to_leave_axial = ParamLength::from_mm(0.2);
                    if let StrategyParams::Adaptive3D(p) = op.strategy_mut() {
                        p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
                        p.boundary.tool_containment = ToolContainmentMode::ToolInsideBoundary;
                        p.boundary.boundary_offset = ParamLength::from_mm(0.0);
                        p.max_roughing_stepdown = ParamLength::from_mm(3.5);
                        p.fine_stepdown = ParamLength::from_mm(0.0);
                        p.detect_flats = false;
                        p.adaptive.optimal_load =
                            ParamLength::from_mm((0.30 * tool_d).clamp(0.8, 2.5));
                    }
                }
                _ => {
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    if has_3d_geometry {
                        op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                    } else {
                        op.heights.bottom = HeightSpec::new(HeightReference::StockBottom, 0.0);
                        drop(op);
                        world.cam_2d.expected_gen_error =
                            Some(crate::steps::cam_3d::then_adaptive3d_empty_cad_error);
                    }
                }
            },
            CamOpKind::Waterline3D => {
                let is_tall = features
                    .as_ref()
                    .is_some_and(|f| f.archetype == Some(ModelArchetype::TallOverhangingTFlange));
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 2.5);
                op.passes.max_stepdown = ParamLength::from_mm(if is_tall { 3.0 } else { 2.5 });
                if let StrategyParams::Waterline3D(p) = op.strategy_mut() {
                    p.boundary.boundary_mode = MachiningBoundaryMode::StockBox;
                    p.boundary.tool_containment = ToolContainmentMode::ToolOutsideBoundary;
                    p.adaptive_stepdown = false;
                    p.detect_flats = true;
                }
            }
            CamOpKind::Facing => {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
                if let Some((side_allow, top_allow)) = facing_allowance {
                    op.passes.multiple_depths = false;
                    if let StrategyParams::Facing(p) = op.strategy_mut() {
                        p.stepover = ParamLength::from_mm(tool_d * 0.65);
                        p.pass_extension = ParamLength::from_mm(tool_d * 0.5);
                    }
                    drop(op);
                    if let Some(ref f) = features {
                        world.cam_2d.facing_part_x_mm = f.size_mm.x;
                        world.cam_2d.facing_part_y_mm = f.size_mm.y;
                        world.cam_2d.facing_top_allow_mm = top_allow;
                        world.cam_2d.facing_side_allow_mm = side_allow;
                        world.cam_2d.facing_tool_r_mm = 0.5 * tool_d;
                    }
                }
            }
            CamOpKind::Undercut3D => {
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                op.strategy = Some(StrategyParams::Undercut3D(Undercut3DParams {
                    z_stepdown: ParamLength::from_mm(0.5),
                    ..Undercut3DParams::default()
                }));
                if cutter == Some(CutterClass::ReducedFluteWiderShank) {
                    drop(op);
                    if features
                        .as_ref()
                        .is_some_and(|f| f.archetype == Some(ModelArchetype::OverhangingTFlange))
                    {
                        let roof_top_z = features.as_ref().map_or(16.0, |f| f.size_mm.z);
                        let sloped_bytes = encode_sloped_t_flange_stl(roof_top_z);
                        let sloped_doc = chip_cad::load_mesh_cad_document(
                            "overhanging_t_flange.stl",
                            &sloped_bytes,
                            &chip_cad::MeshImportOptions::default(),
                        )
                        .map_err(|e| {
                            StepError::Execution(format!("load sloped T-flange STL: {e}"))
                        })?;
                        let sha = chip_project::compute_sha256_hex(&sloped_bytes);
                        world.cad_doc = Some(sloped_doc);
                        world.set_primary_model_bytes("overhanging_t_flange.stl", sloped_bytes);
                        world.with_project_setup(|proj| {
                            if let Some(m) = proj.models.first_mut() {
                                m.sha256 = sha;
                            }
                        });
                    }
                    let mut wide_lolli = chip_tools::starter_lollipop_6mm();
                    wide_lolli.id = chip_tools::ToolId("ctx_wide_shank_lollipop".to_string());
                    wide_lolli.name = "6.0mm Short-Neck Wide-Shank Lollipop".to_string();
                    wide_lolli.stickout_length_mm = 26.0;
                    if let chip_tools::CutterGeometry::LollipopEndmill {
                        ref mut neck_diameter_mm,
                        ref mut neck_length_mm,
                        ref mut flute_length_mm,
                        ref mut shank_diameter_mm,
                        ref mut overall_length_mm,
                        ..
                    } = wide_lolli.geometry
                    {
                        *neck_diameter_mm = 2.5;
                        *neck_length_mm = 8.0;
                        *flute_length_mm = 4.0;
                        *shank_diameter_mm = 10.0;
                        *overall_length_mm = 56.0;
                    }
                    let wide_id = wide_lolli.id.clone();
                    world.with_project_setup(|proj| {
                        proj.ensure_tool_embedded(&wide_lolli);
                    });
                    let mut op = active_op_mut(world)?;
                    op.tool_id = Some(wide_id);
                }
            }
            CamOpKind::SlotUndercut => {
                if cutter == Some(CutterClass::WideNeckSlotMill) {
                    drop(op);
                    attach_invalid_undercut_slot_axis(world, coords, true)?;
                }
            }
            CamOpKind::Dovetail => {
                if cutter == Some(CutterClass::MismatchedAngleDovetailCutter) {
                    drop(op);
                    attach_invalid_undercut_slot_axis(world, coords, false)?;
                }
            }
            CamOpKind::Deburr3D => {
                if features
                    .as_ref()
                    .is_some_and(|f| f.archetype == Some(ModelArchetype::TorusConeFilletHousing))
                {
                    drop(op);
                    let (loop_sel, edge_sel) = {
                        let doc = world
                            .cad_doc
                            .as_ref()
                            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
                        let top_z = doc.aabb_mm.max.z;
                        let top_face = doc
                            .faces
                            .iter()
                            .find(|f| {
                                matches!(
                                    f.surface,
                                    SurfaceKind::Plane { origin_mm, normal }
                                    if normal.z > 0.99 && approx_eq(origin_mm.z, top_z, 0.05)
                                )
                            })
                            .ok_or_else(|| {
                                StepError::Execution(
                                    "missing top planar face on periodic housing".to_string(),
                                )
                            })?;
                        let top_lp_id = top_face.outer_loop.ok_or_else(|| {
                            StepError::Execution("top planar face missing outer loop".to_string())
                        })?;
                        let lp_binding = doc.bind_loop(top_lp_id).ok_or_else(|| {
                            StepError::Execution("failed to bind top rim loop".to_string())
                        })?;
                        let lp = doc.brep_loop(top_lp_id).ok_or_else(|| {
                            StepError::Execution("missing top rim loop".to_string())
                        })?;
                        let first_use = lp.edges.first().copied().ok_or_else(|| {
                            StepError::Execution("top rim loop has zero edges".to_string())
                        })?;
                        let edge_binding = doc.bind_edge(first_use.edge_id).ok_or_else(|| {
                            StepError::Execution("failed to bind top rim edge".to_string())
                        })?;
                        (
                            GeometrySelectionItem::ClosedLoop {
                                binding: lp_binding,
                                reverse: false,
                                side_flip: false,
                            },
                            GeometrySelectionItem::OpenChain {
                                body_id: top_face.body_id,
                                start_edge: edge_binding.clone(),
                                end_edge: edge_binding,
                                resolved_edges: vec![first_use],
                                reverse: false,
                                side_flip: false,
                            },
                        )
                    };
                    let mut op = active_op_mut(world)?;
                    op.selections.push(loop_sel);
                    op.selections.push(edge_sel);
                    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                        auto_detect_edges: false,
                        ..Deburr3DParams::default()
                    }));
                } else {
                    op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams {
                        auto_detect_edges: true,
                        ..Deburr3DParams::default()
                    }));
                }
            }
            CamOpKind::Pocket2D => {
                if let Some(sel) = pocket_floor_sel {
                    op.selections.push(sel);
                    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::FromSelection, 0.0);
                    op.passes.multiple_depths = true;
                    op.passes.max_stepdown = ParamLength::from_mm(3.0);
                } else {
                    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.0);
                    op.passes.multiple_depths = false;
                }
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
                if has_3d_geometry && op.selections.is_empty() {
                    op.selections
                        .push(GeometrySelectionItem::PartOuterSilhouettes {
                            part_keys: Vec::new(),
                        });
                }
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
                op.passes.multiple_depths = false;
                op.linking.lead_in.enabled = false;
                if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                    p.compensation = ContourCompensation::CenterOff;
                }
            }
            CamOpKind::Drilling => {
                op.selections = hole_sels;
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                    p.mode = HoleMachiningMode::Drill;
                }
                if cutter == Some(CutterClass::LargerTwistDrill) {
                    op.name = "Oversized Drill".to_string();
                    drop(op);
                    world.cam_2d.expected_gen_error =
                        Some(crate::steps::cam_2d::then_undersized_hole_fails_for_both_ops);
                }
            }
            CamOpKind::HelicalBore => {
                op.selections = hole_sels;
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
                if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                    p.mode = HoleMachiningMode::HelicalBore;
                }
                if cutter == Some(CutterClass::LargerFlatEndmill) {
                    op.name = "Oversized Bore".to_string();
                    drop(op);
                    world.cam_2d.expected_gen_error =
                        Some(crate::steps::cam_2d::then_undersized_hole_fails_for_both_ops);
                }
            }
            CamOpKind::HelicalThreadMill => {
                if let Some(first_hole) = hole_sels.into_iter().next() {
                    op.selections.push(first_hole);
                }
                let lz = features.as_ref().map_or(14.0, |f| f.size_mm.z);
                op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -(lz * 0.75));
                if let Some((major_d, _minor_d, pitch)) =
                    features.as_ref().and_then(|f| f.thread_spec_mm)
                    && let StrategyParams::ThreadMill(p) = op.strategy_mut()
                {
                    p.major_diameter = ParamLength::from_mm(major_d);
                    p.pitch = ParamLength::from_mm(pitch);
                }
                match cutter {
                    Some(CutterClass::PitchMismatchedThreadMill) => {
                        op.name = "Pitch Mismatch".to_string();
                        drop(op);
                        world.cam_2d.expected_gen_error =
                            Some(crate::steps::cam_2d::then_invalid_thread_mill_ops_fail);
                    }
                    Some(CutterClass::OversizedThreadMill) => {
                        op.name = "Insufficient Pilot Clearance".to_string();
                        drop(op);
                        world.cam_2d.expected_gen_error =
                            Some(crate::steps::cam_2d::then_invalid_thread_mill_ops_fail);
                    }
                    Some(CutterClass::FlatEndmill) => {
                        op.name = "Bad Thread Mill".to_string();
                        drop(op);
                        world
                            .cam_2d
                            .incompatible_op_ids
                            .push("Bad Thread Mill".to_string());
                        world.cam_2d.expected_validation_error = Some(
                            crate::steps::cam_2d::then_validation_rejects_incompatible_cutters,
                        );
                        world.cam_2d.expected_gen_error = Some(
                            crate::steps::cam_2d::then_generation_rejects_incompatible_cutters,
                        );
                    }
                    _ => {}
                }
            }
            CamOpKind::EdgeChamfer => {
                if let Some(sel) = boss_top_sel {
                    op.selections.push(sel);
                }
                drop(op);
                let chamfer_w = world.rng.f64_step("chamf_width_mm", 0.6, 1.4, 0.2);
                let tip_offset = world.rng.f64_step("chamf_tip_offset_mm", 0.4, 1.0, 0.2);
                let (boss_h, boss_hx, boss_hy) = features.as_ref().map_or((8.0, 20.0, 16.0), |f| {
                    let bh = f.boss_top_z_mm.unwrap_or(16.0) - f.deck_z_mm.unwrap_or(8.0);
                    let (hx, hy) = f.boss_bounds_xy.map_or((20.0, 16.0), |(lo, hi)| {
                        (0.5 * (hi.x - lo.x), 0.5 * (hi.y - lo.y))
                    });
                    (bh, hx, hy)
                });
                {
                    let mut op = active_op_mut(world)?;
                    op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
                    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -boss_h);
                    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
                        p.mode = ChamferTraceMode::EdgeChamfer;
                        p.chamfer_source = ChamferSourceMode::SharpEdge {
                            width: ParamLength::from_mm(chamfer_w),
                        };
                        p.tip_offset = ParamLength::from_mm(tip_offset);
                        p.check_adjacent_walls = true;
                    }
                }
                let (tip_dia, included_deg) = world
                    .project_doc()
                    .and_then(|proj| {
                        let tid = proj.setups[coords.0].operations[coords.1]
                            .tool_id
                            .as_ref()?;
                        let tool = proj.tool(tid)?;
                        match tool.geometry {
                            chip_tools::CutterGeometry::ChamferMill {
                                tip_diameter_mm,
                                included_angle_deg,
                                ..
                            } => Some((tip_diameter_mm, included_angle_deg)),
                            _ => None,
                        }
                    })
                    .unwrap_or((0.4, 90.0));
                world.cam_2d.chamfer_width_mm = chamfer_w;
                world.cam_2d.chamfer_tip_offset_mm = tip_offset;
                world.cam_2d.chamfer_tip_dia_mm = tip_dia;
                world.cam_2d.chamfer_included_deg = included_deg;
                world.cam_2d.chamfer_upper_z_wcs = 0.0;
                world.cam_2d.chamfer_lower_floor_z_wcs = -boss_h;
                world.cam_2d.chamfer_boss_half_x_mm = boss_hx;
                world.cam_2d.chamfer_boss_half_y_mm = boss_hy;
            }
            CamOpKind::CurveTrace => {
                drop(op);
                configure_curve_trace_operation(world, coords)?;
            }
            CamOpKind::VCarve => {
                if cutter == Some(CutterClass::FlatEndmill) {
                    drop(op);
                    attach_incompatible_rect_selection(world, coords, "Bad VCarve")?;
                }
            }
            CamOpKind::Rotary2Linear => {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
                op.passes.multiple_depths = false;
                if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
                    p.pattern = RotaryPatternMode::ContinuousSpiral;
                    p.stepover = ParamLength::from_mm(2.0);
                    p.axial_sample_step = ParamLength::from_mm(0.25);
                    p.angular_sample_deg = 1.5;
                }
            }
            CamOpKind::Rotary4AxisSim => {
                op.passes.multiple_depths = false;
                if let StrategyParams::Rotary4AxisSim(p) = op.strategy_mut() {
                    p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
                    p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
                    p.max_tilt_deg = 12.0;
                    p.tilt_smoothing_window = 3;
                    p.stepover = ParamLength::from_mm(2.5);
                    p.axial_boundary.axial_margin_start = ParamLength::from_mm(14.0);
                    p.axial_boundary.axial_margin_end = ParamLength::from_mm(14.0);
                }
                drop(op);
                let is_2lin_setup = world
                    .project_doc()
                    .and_then(|p| p.setups.get(coords.0))
                    .is_some_and(|s| s.rotary.mode == RotaryDriveMode::TwoLinearPlusRotary);
                if is_2lin_setup {
                    let stock_diam = world.rng.f64_step("stock_diam_mm", 40.0, 46.0, 1.0);
                    let use_y = world.rng.bool_choice("use_y_rotary_axis");
                    let mut setup = active_setup_mut(world)?;
                    setup.id = "s_2lin_reject".to_string();
                    setup.stock = StockConfig::FixedCylinder {
                        axis: if use_y { StockAxis::Y } else { StockAxis::X },
                        diameter: ParamLength::from_mm(stock_diam),
                        length: ParamLength::from_mm(80.0),
                        axial_top_offset: ParamLength::from_mm(0.0),
                    };
                    setup.rotary.axis = if use_y {
                        RotaryAxisKind::YAxis
                    } else {
                        RotaryAxisKind::XAxis
                    };
                    drop(setup);
                    world.cam_2d.last_gen_errors.clear();
                }
            }
            CamOpKind::RotaryWrap => {
                op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
                op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
                op.passes.multiple_depths = false;
            }
        }
    }

    if op_kind == CamOpKind::Pocket2D && cutter == Some(CutterClass::TwistDrill) {
        attach_incompatible_rect_selection(world, coords, "Bad Pocket")?;
    }

    match features.as_ref().and_then(|f| f.archetype) {
        Some(ModelArchetype::OverhangingBridge) => {
            configure_overhanging_bridge_op(world, coords, op_kind)?;
        }
        Some(ModelArchetype::PrismaticBracket) => {
            configure_prismatic_bracket_op(world, coords, op_kind)?;
        }
        _ => {}
    }

    Ok(coords)
}

fn ensure_bridge_shelf_sketch(world: &mut BddWorld, setup_idx: usize) -> Result<String, StepError> {
    let sk_id = format!("sk_bridge_{}", setup_idx + 1);
    let already_exists = world
        .project_doc()
        .is_some_and(|p| p.sketches.iter().any(|s| s.id == sk_id));
    if already_exists {
        return Ok(sk_id);
    }
    let bridge_half_y = world
        .cursor
        .model_features
        .as_ref()
        .and_then(|f| f.bridge_half_y_mm)
        .unwrap_or(5.0);
    let clear_hole_y = bridge_half_y + 6.5;
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    let mut layer = SketchLayer::new(&sk_id, "Shelf Features", &setup_id);
    layer.anchor = SketchAnchor::SetupXy {
        setup_id: setup_id.clone(),
        plane_ref: SketchPlaneRef::WcsOrigin,
        z_offset: ParamLength::from_mm(4.0),
    };
    layer.entities.push(SketchEntityEntry {
        id: "e_pocket".to_string(),
        name: "Shelf Pocket".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(32.0),
            height: ParamLength::from_mm(32.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    layer.entities.push(SketchEntityEntry {
        id: "e_contour".to_string(),
        name: "Shelf Contour".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(24.0),
            height: ParamLength::from_mm(26.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    layer.entities.push(SketchEntityEntry {
        id: "e_hole_occ".to_string(),
        name: "Occluded Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(4.0),
        },
    });
    layer.entities.push(SketchEntityEntry {
        id: "e_hole_clr".to_string(),
        name: "Clear Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(clear_hole_y),
            center_xy: None,
            diameter: ParamLength::from_mm(4.0),
        },
    });
    layer.rebuild_regions(None);
    let mut project = world.edit_project_doc()?;
    project.sketches.push(layer);
    Ok(sk_id)
}

fn configure_overhanging_bridge_op(
    world: &mut BddWorld,
    coords: (usize, usize),
    op_kind: CamOpKind,
) -> Result<(), StepError> {
    let sk_id = ensure_bridge_shelf_sketch(world, coords.0)?;
    let tool = match op_kind {
        CamOpKind::Drilling => crate::builders::tools::twist_drill("ctx_bridge_drill4", 2, 4.0)
            .flute_length(20.0)
            .build(),
        _ => crate::builders::tools::flat_endmill("ctx_bridge_flat4", 1, 4.0)
            .flute_length(18.0)
            .stickout(28.0)
            .build(),
    };
    let tool_id = tool.id.clone();
    let preset_id = tool.presets.first().map(|p| p.id.clone());
    {
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&tool);
    }

    let mut op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.passes.avoid_model_overhangs = true;
    match op_kind {
        CamOpKind::Facing => {
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_pocket".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
            op.passes.multiple_depths = false;
            if let StrategyParams::Facing(p) = op.strategy_mut() {
                p.stepover = ParamLength::from_mm(2.5);
            }
        }
        CamOpKind::Pocket2D => {
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_pocket".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
            op.passes.multiple_depths = false;
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.strategy = PocketStrategyKind::ContourParallel;
                p.stepover = ParamLength::from_mm(1.8);
                p.finish_wall_pass = false;
            }
        }
        CamOpKind::Contour2D => {
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: sk_id,
                entity_id: "e_contour".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::ModelBottom, 6.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
            op.passes.multiple_depths = false;
            if let StrategyParams::Contour2D(p) = op.strategy_mut() {
                p.compensation = ContourCompensation::LeftClimb;
            }
        }
        CamOpKind::Drilling => {
            op.selections = vec![
                GeometrySelectionItem::SketchEntity {
                    sketch_id: sk_id.clone(),
                    entity_id: "e_hole_occ".to_string(),
                    reverse: false,
                    side_flip: false,
                },
                GeometrySelectionItem::SketchEntity {
                    sketch_id: sk_id,
                    entity_id: "e_hole_clr".to_string(),
                    reverse: false,
                    side_flip: false,
                },
            ];
            op.heights.top = HeightSpec::new(HeightReference::ModelBottom, 4.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 4.0);
            if let StrategyParams::DrillBore(p) = op.strategy_mut() {
                p.mode = HoleMachiningMode::Drill;
                p.tip_breakthrough = false;
            }
        }
        _ => {}
    }
    Ok(())
}

fn configure_prismatic_bracket_op(
    world: &mut BddWorld,
    _coords: (usize, usize),
    op_kind: CamOpKind,
) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let (selections, bottom_opt, chamfer_width_opt) = match op_kind {
        CamOpKind::Pocket2D => {
            let pkt_floor = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Plane { origin_mm, normal }
                        if normal.z > 0.99 && (origin_mm.z - 12.0).abs() < 0.05 && !f.inner_loops.is_empty()
                    )
                })
                .ok_or_else(|| {
                    StepError::Execution("missing bracket Pocket A floor face".to_string())
                })?;
            let binding = doc
                .bind_face(pkt_floor.id)
                .ok_or_else(|| StepError::Execution("failed to bind Pocket A floor".to_string()))?;
            (
                vec![GeometrySelectionItem::PlanarFace { binding }],
                None,
                None,
            )
        }
        CamOpKind::Contour2D | CamOpKind::EdgeChamfer => {
            let top_face = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Plane { origin_mm, normal }
                        if normal.z > 0.99 && (origin_mm.z - 20.0).abs() < 0.05
                    )
                })
                .ok_or_else(|| StepError::Execution("missing bracket top face".to_string()))?;
            let binding = doc.bind_face(top_face.id).ok_or_else(|| {
                StepError::Execution("failed to bind bracket top face".to_string())
            })?;
            let bottom = if op_kind == CamOpKind::Contour2D {
                Some(HeightSpec::new(HeightReference::ModelBottom, 0.0))
            } else {
                None
            };
            let ch_w = if op_kind == CamOpKind::EdgeChamfer {
                Some(0.5)
            } else {
                None
            };
            (
                vec![GeometrySelectionItem::PlanarFace { binding }],
                bottom,
                ch_w,
            )
        }
        CamOpKind::Drilling => {
            let r3_seed = doc
                .faces
                .iter()
                .find(|f| {
                    matches!(
                        f.surface,
                        SurfaceKind::Cylinder {
                            radius_mm,
                            is_internal: true,
                            ..
                        } if (radius_mm - 3.0).abs() < 0.05
                    )
                })
                .ok_or_else(|| StepError::Execution("missing Ø6 through-hole face".to_string()))?
                .id;
            let mut sels = Vec::new();
            for fid in find_same_diameter_holes(doc, r3_seed, 1e-3, 1e-3) {
                let binding = doc
                    .bind_face(fid)
                    .ok_or_else(|| StepError::Execution("failed to bind hole face".to_string()))?;
                sels.push(GeometrySelectionItem::CylindricalHole { binding });
            }
            (sels, None, None)
        }
        _ => return Ok(()),
    };

    let drill_tool_opt = if op_kind == CamOpKind::Drilling {
        let d = crate::builders::tools::twist_drill("ctx_bracket_drill6", 8, 6.0)
            .flute_length(24.0)
            .build();
        let id = d.id.clone();
        let mut project = world.edit_project_doc()?;
        project.ensure_tool_embedded(&d);
        Some(id)
    } else {
        None
    };

    let mut op = active_op_mut(world)?;
    if let Some(tid) = drill_tool_opt {
        op.tool_id = Some(tid);
    }
    op.selections = selections;
    if let Some(bottom) = bottom_opt {
        op.heights.bottom = bottom;
        if let StrategyParams::Contour2D(p) = op.strategy_mut() {
            p.compensation = ContourCompensation::LeftClimb;
        }
    } else if op_kind == CamOpKind::Pocket2D {
        op.heights = chip_cam::OperationHeights::default();
    }
    if let Some(ch_w) = chamfer_width_opt
        && let StrategyParams::ChamferTrace(p) = op.strategy_mut()
    {
        p.mode = ChamferTraceMode::EdgeChamfer;
        p.chamfer_source = ChamferSourceMode::SharpEdge {
            width: ParamLength::from_mm(ch_w),
        };
    }
    Ok(())
}

fn configure_curve_trace_operation(
    world: &mut BddWorld,
    coords: (usize, usize),
) -> Result<(), StepError> {
    let span = world.rng.f64_step("trace_span_mm", 20.0, 36.0, 4.0);
    let depth = world.rng.f64_step("trace_depth_mm", 0.3, 1.2, 0.15);
    let gap = world.rng.f64_step("trace_gap_mm", 8.0, 14.0, 2.0);

    let stroke_a = open_polyline(&[
        DVec2::new(-0.5 * span, -0.5 * gap),
        DVec2::new(0.0, 0.5 * gap),
        DVec2::new(0.5 * span, -0.5 * gap),
    ]);
    let stroke_b = open_polyline(&[
        DVec2::new(-0.4 * span, -gap - 4.0),
        DVec2::new(0.4 * span, -gap - 4.0),
    ]);

    let setup_id = {
        let mut setup = active_setup_mut(world)?;
        setup.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::TOP_CENTER,
        };
        setup.stock = fixed_box_stock(span + 24.0, gap * 2.0 + 28.0, 10.0, 0.0);
        setup.id.clone()
    };

    let sk_id = format!("sk_trace_{}_{}", coords.0 + 1, coords.1 + 1);
    let mut sk = SketchLayer::new(&sk_id, "Single-Line Strokes", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "stroke_a".to_string(),
        name: "Stroke A".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_a.clone()),
    });
    sk.entities.push(SketchEntityEntry {
        id: "stroke_b".to_string(),
        name: "Stroke B".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(stroke_b.clone()),
    });

    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.selections = vec![
        GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id.clone(),
            entity_id: "stroke_a".to_string(),
            reverse: false,
            side_flip: false,
        },
        GeometrySelectionItem::SketchEntity {
            sketch_id: sk_id,
            entity_id: "stroke_b".to_string(),
            reverse: false,
            side_flip: false,
        },
    ];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -depth);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.passes.multiple_depths = false;
    if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
        p.mode = ChamferTraceMode::CurveTrace;
        p.trace_compensation = ContourCompensation::CenterOff;
    }

    drop(op);
    world.cam_2d.trace_strokes = vec![stroke_a, stroke_b];
    world.cam_2d.trace_depth_mm = depth;
    world.cam_2d.trace_retract_z_wcs = 5.0;
    Ok(())
}

fn attach_incompatible_rect_selection(
    world: &mut BddWorld,
    coords: (usize, usize),
    op_name: &str,
) -> Result<(), StepError> {
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(coords.0))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {}", coords.0)))?;
    let sk_id = format!("sk_incompat_{}_{}", coords.0 + 1, coords.1 + 1);
    let mut sk = SketchLayer::new(&sk_id, "Pocket Sketch", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(rect_ccw_centered(0.0, 0.0, 24.0, 24.0)),
    });
    sk.rebuild_regions(None);
    let reg_id =
        sk.regions.first().map(|r| r.id.clone()).ok_or_else(|| {
            StepError::Execution("missing incompatible sketch region".to_string())
        })?;
    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }
    let mut op = active_op_mut(world)?;
    op.name = op_name.to_string();
    op.selections = vec![GeometrySelectionItem::SketchRegion {
        sketch_id: sk_id,
        region_id: reg_id,
    }];
    drop(op);
    world.cam_2d.incompatible_op_ids.push(op_name.to_string());
    world.cam_2d.expected_validation_error =
        Some(crate::steps::cam_2d::then_validation_rejects_incompatible_cutters);
    world.cam_2d.expected_gen_error =
        Some(crate::steps::cam_2d::then_generation_rejects_incompatible_cutters);
    Ok(())
}

fn attach_invalid_undercut_slot_axis(
    world: &mut BddWorld,
    coords: (usize, usize),
    is_tslot: bool,
) -> Result<(), StepError> {
    let lx = world
        .cursor
        .model_features
        .as_ref()
        .map_or(70.0, |f| f.size_mm.x);
    let setup_id = world
        .project_doc()
        .and_then(|p| p.setups.get(coords.0))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {}", coords.0)))?;

    let sk_id = format!("sk_bad_uc_{}_{}", coords.0 + 1, coords.1 + 1);
    let mut sk = SketchLayer::new(&sk_id, "Slot Line", &setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_line".to_string(),
        name: "Slot Axis".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_polyline(open_polyline(&[
            DVec2::new(-0.5 * lx, 0.0),
            DVec2::new(0.5 * lx, 0.0),
        ])),
    });
    sk.rebuild_regions(None);

    let neck_d = world
        .project_doc()
        .and_then(|proj| {
            let tid = proj.setups[coords.0].operations[coords.1]
                .tool_id
                .as_ref()?;
            let tool = proj.tool(tid)?;
            match tool.geometry {
                chip_tools::CutterGeometry::SlotMill {
                    neck_diameter_mm, ..
                } => Some(neck_diameter_mm),
                _ => None,
            }
        })
        .unwrap_or(9.0);

    {
        let mut project = world.edit_project_doc()?;
        project.sketches.push(sk);
    }

    let mut op = active_op_mut(world)?;
    op.selections = vec![GeometrySelectionItem::SketchEntity {
        sketch_id: sk_id,
        entity_id: "ent_line".to_string(),
        reverse: false,
        side_flip: false,
    }];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    if is_tslot {
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -12.0);
        if let StrategyParams::SlotUndercut(p) = op.strategy_mut() {
            p.mode = SlotUndercutMode::TSlot;
            p.slot_width = ParamLength::from_mm(16.0);
            p.throat_width = ParamLength::from_mm((neck_d - 0.5).max(5.0));
            p.slot_height = ParamLength::from_mm(5.0);
        }
    } else {
        op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -10.0);
        if let StrategyParams::Dovetail(p) = op.strategy_mut() {
            p.mode = DovetailMode::InternalSlot;
            p.side_angle_deg = 60.0;
            p.top_throat_width = ParamLength::from_mm(11.0);
            p.dovetail_depth = ParamLength::from_mm(4.5);
        }
    }

    drop(op);
    world.cam_2d.validation_report = None;
    world.cam_2d.expected_validation_error =
        Some(crate::steps::cam_3d::then_validation_rejects_invalid_undercut_and_deburr_ops);
    Ok(())
}

/// Encodes an overhanging T-flange STL with a 45° sloped underside frustum (`Z ∈ [8, 11]`)
/// beneath its overhanging roof (`Z ∈ [11, roof_top_z]`) so `Undercut3D` generates real undercut
/// passes that expose wide-shank rubbing collisions against uncut surrounding box stock.
fn encode_sloped_t_flange_stl(roof_top_z: f64) -> Vec<u8> {
    use crate::builders::geometry::{encode_binary_stl, push_box_tris};
    use chip_math::DVec3;

    let mut tris = Vec::new();
    // Base plate & central stem
    push_box_tris(&mut tris, -22.0, -16.0, 0.0, 22.0, 16.0, 2.0);
    push_box_tris(&mut tris, -4.0, -4.0, 2.0, 4.0, 4.0, 8.0);
    // Thin outer overhanging lip (`Z ∈ [11, 12.2]`) plus narrow central boss reaching `roof_top_z`
    // so `Undercut3D` clears the part lip cleanly while the wide shank still collides with uncut
    // surrounding `exact-model-box` stock above `Z = 12.2`.
    push_box_tris(&mut tris, -12.0, -8.0, 11.0, 12.0, 8.0, 12.2);
    push_box_tris(&mut tris, -5.0, -3.0, 12.2, 5.0, 3.0, roof_top_z);

    // 45° sloped underside frustum connecting Z=8 ([-9..9] x [-5..5]) to Z=11 ([-12..12] x [-8..8])
    let b = [
        DVec3::new(-9.0, -5.0, 8.0),
        DVec3::new(9.0, -5.0, 8.0),
        DVec3::new(9.0, 5.0, 8.0),
        DVec3::new(-9.0, 5.0, 8.0),
    ];
    let t = [
        DVec3::new(-12.0, -8.0, 11.0),
        DVec3::new(12.0, -8.0, 11.0),
        DVec3::new(12.0, 8.0, 11.0),
        DVec3::new(-12.0, 8.0, 11.0),
    ];
    // Bottom cap at Z=8 (normal -Z)
    tris.push([b[0], b[2], b[1]]);
    tris.push([b[0], b[3], b[2]]);
    // Four outward-and-downward sloped underside walls (normal has n_z ≈ -0.707)
    for i in 0..4 {
        let j = (i + 1) % 4;
        tris.push([b[i], b[j], t[j]]);
        tris.push([b[i], t[j], t[i]]);
    }
    encode_binary_stl(&tris)
}
