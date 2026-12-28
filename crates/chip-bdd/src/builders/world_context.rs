//! Composable [`WorldCursor`] mutators for contextual BDD `Given`/`And` steps.
//!
//! Provides high-level, `GenCtx`-driven building blocks that attach procedural
//! [`ModelArchetype`]s, add setups with stock presets auto-sized from [`ModelFeatures`],
//! embed cutters by [`ContextCutterClass`], append operations with [`OpTag`] /
//! [`OpContextParams`], attach boundary/fixture/fault modifiers to the active slot, and apply
//! [`ContextSimPlan`] to [`DriverSimSetupRequest`].

use chip_cad::{CadDocument, SurfaceKind};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, FixtureKind,
    FixtureZRef, GeometrySelectionItem, HeightReference, HeightSpec, MachiningBoundaryConfig,
    MachiningBoundaryMode, Operation, OperationKind, PocketStrategyKind, RotaryAxisKind,
    RotaryConfig, RotaryDirection, RotaryDriveMode, RotaryFixturePreset, RotaryUnwindMode, Setup,
    StockAxis, StockConfig, StrategyParams, ToolContainmentMode, WcsAxisRef, WcsOrientationMode,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{ModelEntry, compute_sha256_hex};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};
use chip_tools::{
    CoolantMode, CutterGeometry, Tool, ToolId, default_starter_tool_library, starter_lollipop_6mm,
};

use crate::{
    builders::{
        geometry::{make_centered_rect_sketch, rect_ccw_polyline},
        model_archetypes::{build_model_archetype, build_prismatic_block},
        project::{fixed_box_stock, fixed_cylinder_stock, relative_box_stock_with_sheet},
        tools::{
            ball_endmill, chamfer_mill, custom_flat_endmill_with_preset, dovetail_cutter,
            face_mill, flat_endmill, slot_mill, thread_mill, twist_drill,
        },
    },
    context::{
        AdaptiveFixtureContext, ContextSimPlan, ModelArchetype, ModelFeatures, OpContextParams,
        OpTag, SetupTag, SimFaultKind,
    },
    driver::DriverSimSetupRequest,
    gen_ctx::GenCtx,
    registry::StepError,
    world::BddWorld,
};

/// Setup axis / workflow kind used by contextual setup steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextSetupKind {
    ThreeAxis,
    Pure2D,
    FourAxisRotary,
    TwoLinearPlusRotary,
    Indexed3Plus1,
}

/// Stock geometry preset auto-sized from [`ModelFeatures`] (or `GenCtx` for pure-2D setups).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextStockPreset {
    RectangularBox,
    ExtendedRectangularBox,
    FacingAllowanceBox,
    ExactModelBox,
    Cylindrical,
    DeepRectangularBox,
    RectangularBoxRotary,
    TwoSidedAllowanceBox,
    Flipped180CarryoverBox,
    Indexed90CarryoverBox,
    CarryoverBox,
    OversizedForMachineTravel,
    FixturePlateBox,
    FixturePlateFlipBox,
    ViseCapacityBox,
    OversizedViseBox,
    ThroughCutBox,
    RiserBlockBox,
    CylindricalBarX,
    ArbitraryOrientationBox,
}

/// Semantic cutter equivalence class resolved or embedded onto the active project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextCutterClass {
    FlatEndmill,
    BullNose,
    BallEndmill,
    SmallerBallEndmill,
    ChamferMill,
    VBit,
    TwistDrill,
    LargerTwistDrill,
    ThreadMill,
    PitchMismatchedThreadMill,
    OversizedThreadMill,
    Lollipop,
    SlotMill,
    WideNeckSlotMill,
    DovetailCutter,
    MismatchedAngleDovetailCutter,
    LargerFlatEndmill,
    SmallerFlatEndmill,
    ShortStickoutEndmill,
    ShortFluteEndmill,
    ReducedFluteWiderShank,
    LimitedStickout,
    FaceMill,
    SpotDrill,
}

/// Boundary modifier applied to the active operation in [`WorldCursor`].
#[derive(Debug, Clone)]
pub struct ContextBoundarySpec {
    pub mode: MachiningBoundaryMode,
    pub containment: ToolContainmentMode,
    pub offset_mm: f64,
    pub silhouette_fill_holes: bool,
    /// Optional signed per-side offsets `[x_neg, x_pos, y_neg, y_pos]` for `ModelBoundingBox`.
    pub per_side_offsets_mm: Option<[f64; 4]>,
    /// Optional rectangular selection region `(center_xy, size_xy)` attached as a setup sketch.
    pub selected_rect_xy: Option<(DVec2, DVec2)>,
}

impl Default for ContextBoundarySpec {
    fn default() -> Self {
        Self {
            mode: MachiningBoundaryMode::StockBox,
            containment: ToolContainmentMode::ToolCenterOnBoundary,
            offset_mm: 0.0,
            silhouette_fill_holes: true,
            per_side_offsets_mm: None,
            selected_rect_xy: None,
        }
    }
}

/// Fixture preset attached to the active setup in [`WorldCursor`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextFixtureSpec {
    WorkholdingClampOverlappingCut,
    WorkholdingClampWithClearance,
    SpoilboardWithAllowedOvercut,
    RotaryChuckKeepout,
    RotaryChuckAndTailstock,
    BridgeToeClampAcrossRapids,
    TopSideIndexedClamp,
}

/// Semantic machine profile class targeted by contextual setup/post scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextMachineClass {
    AtcCapable,
    SplitByTool,
    FourAxisRotary,
    CompactTravelLimit,
}

/// Reusable or operation-scoped keep-out region preset attached to the active contextual setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextKeepoutSpec {
    PositiveClearanceReusable,
    BareReusable,
    FullMachiningArea,
    RotaryAxialCenterBand,
    SketchedPartialAvoidance,
}

/// Fault modifier applied to the active operation for simulation hazard scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextFaultSpec {
    RapidBelowStockTop,
    OverTolerancePartGouge,
    ShortStickoutDeepPocket,
    ExceedingFluteDepth,
}

// ── 1. Model Attachment ──────────────────────────────────────────────────────────────────────────

/// Implicitly resets the contextual project, procedurally generates `archetype` from `world.rng`,
/// attaches its `ModelEntry`, `CadDocument`, and raw bytes to `world`, and updates `world.cursor`.
pub fn attach_model_archetype(
    world: &mut BddWorld,
    archetype: ModelArchetype,
) -> Result<ModelFeatures, StepError> {
    world.reset_contextual_project();
    let generated = build_model_archetype(&mut world.rng, archetype)?;
    let model_id = format!("model_{}", archetype.as_kebab_str().replace('-', "_"));
    let sha = compute_sha256_hex(&generated.bytes);
    let file_name = generated.features.file_name.clone();

    let project = world.ensure_contextual_project();
    project
        .models
        .push(ModelEntry::new(&model_id, &file_name, &sha));

    world.set_primary_model_bytes(&file_name, generated.bytes);
    world.cad_doc = Some(generated.doc);
    world.cursor.active_model_id = Some(model_id);
    world.cursor.model_features = Some(generated.features.clone());

    Ok(generated.features)
}

/// Registers an additional disk-backed CAD or fixture model file into `world.project.models` and
/// `world.model_files` so multi-model `CliDriver` workspaces materialize every referenced file.
#[allow(dead_code)] // Exercised by multi-model scenarios in p40-m3 and context_tests.
pub fn attach_secondary_model_bytes(
    world: &mut BddWorld,
    model_id: &str,
    rel_path: &str,
    bytes: Vec<u8>,
    is_fixture: bool,
) -> Result<(), StepError> {
    let sha = compute_sha256_hex(&bytes);
    let project = world.ensure_contextual_project();
    let entry = if is_fixture {
        ModelEntry::new_fixture(model_id, rel_path, &sha)
    } else {
        ModelEntry::new(model_id, rel_path, &sha)
    };
    project.models.push(entry);
    world.register_model_bytes(rel_path, bytes);
    Ok(())
}

// ── 2. Setup & Stock Builders ────────────────────────────────────────────────────────────────────

/// Appends a new setup auto-sized from `world.cursor.model_features` (implicitly initializing the
/// project and, for 3-axis setups without a model, a `PrismaticBlock` CAD solid) and advances
/// `world.cursor.active_setup_idx` and `world.active_setup_idx`.
pub fn add_contextual_setup(
    world: &mut BddWorld,
    kind: ContextSetupKind,
    stock_preset: ContextStockPreset,
    tag: Option<SetupTag>,
) -> Result<usize, StepError> {
    if world.project.is_none() {
        world.reset_contextual_project();
    }

    // Ensure a matching CadDocument exists for the requested setup kind.
    if kind == ContextSetupKind::ThreeAxis && world.cad_doc.is_none() {
        let deep = stock_preset == ContextStockPreset::DeepRectangularBox;
        let generated = build_prismatic_block(&mut world.rng, deep)?;
        let sha = compute_sha256_hex(&generated.bytes);
        let file_name = generated.features.file_name.clone();
        let project = world.ensure_contextual_project();
        project
            .models
            .push(ModelEntry::new("model_prismatic_block", &file_name, &sha));
        world.set_primary_model_bytes(&file_name, generated.bytes);
        world.cad_doc = Some(generated.doc);
        world.cursor.active_model_id = Some("model_prismatic_block".to_string());
        world.cursor.model_features = Some(generated.features);
    } else if matches!(
        kind,
        ContextSetupKind::Pure2D
            | ContextSetupKind::FourAxisRotary
            | ContextSetupKind::TwoLinearPlusRotary
            | ContextSetupKind::Indexed3Plus1
    ) && world.cad_doc.is_none()
    {
        world.cad_doc = Some(CadDocument::empty());
    }

    let features = world.cursor.model_features.clone();
    let setup_num = world.project.as_ref().map_or(1, |p| p.setups.len() + 1);
    let setup_id = format!("setup_{setup_num}");
    let setup_name = format!("Setup {setup_num}");
    let mut setup = Setup::new(&setup_id, &setup_name, WorkOffsetSlot::G54);

    let (stock, wcs_origin) = build_stock_and_wcs(world, kind, stock_preset, features.as_ref());
    setup.stock = stock;
    setup.wcs.origin = wcs_origin;
    if matches!(
        kind,
        ContextSetupKind::FourAxisRotary
            | ContextSetupKind::TwoLinearPlusRotary
            | ContextSetupKind::Indexed3Plus1
    ) {
        let drive_mode = match kind {
            ContextSetupKind::TwoLinearPlusRotary => RotaryDriveMode::TwoLinearPlusRotary,
            ContextSetupKind::Indexed3Plus1 => RotaryDriveMode::Indexed3Plus1,
            _ => RotaryDriveMode::Simultaneous4Axis,
        };
        let stock_d = match &setup.stock {
            StockConfig::FixedCylinder { diameter, .. } => diameter.value_mm,
            _ => 40.0,
        };
        setup.rotary = RotaryConfig {
            mode: drive_mode,
            axis: RotaryAxisKind::XAxis,
            direction: RotaryDirection::RightHandCcw,
            axis_letter_override: None,
            center_offset_wcs: [ParamLength::from_mm(0.0), ParamLength::from_mm(0.0)],
            clearance_radial_offset: ParamLength::from_mm(12.0),
            chuck_end_positive: false,
            chuck_length: ParamLength::from_mm(0.0),
            chuck_diameter: ParamLength::from_mm(stock_d + 16.0),
            unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
        };
    }

    let indexed_90_wcs = if stock_preset == ContextStockPreset::Indexed90CarryoverBox {
        let doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc for 90-degree index".to_string()))?;
        let pos_y = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { normal, .. } if normal.y > 0.99
                )
            })
            .and_then(|f| doc.bind_face(f.id))
            .ok_or_else(|| {
                StepError::Execution("missing +Y planar face for 90-deg index".to_string())
            })?;
        let pos_x = doc
            .faces
            .iter()
            .find(|f| {
                matches!(
                    f.surface,
                    SurfaceKind::Plane { normal, .. } if normal.x > 0.99
                )
            })
            .and_then(|f| doc.bind_face(f.id))
            .ok_or_else(|| {
                StepError::Execution("missing +X planar face for 90-deg index".to_string())
            })?;
        Some(WcsOrientationMode::SelectZAndX {
            z_ref: WcsAxisRef::FaceAxis(pos_y),
            flip_z: false,
            x_ref: Some(WcsAxisRef::FaceAxis(pos_x)),
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        })
    } else {
        None
    };

    let setup_idx = {
        let project = world.ensure_contextual_project();
        if stock_preset == ContextStockPreset::TwoSidedAllowanceBox {
            setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
                flip_z: false,
                flip_x: false,
                clock_90: 0,
                extra_z_rot_deg: 0.0,
            };
        } else if stock_preset == ContextStockPreset::Flipped180CarryoverBox {
            setup.wcs_slot = WorkOffsetSlot::G55;
            setup.wcs.orientation = WcsOrientationMode::ModelOrientation {
                flip_z: true,
                flip_x: false,
                clock_90: 0,
                extra_z_rot_deg: 0.0,
            };
            if let Some(op1) = project.setups.first() {
                setup.carryover_from_setup_id = Some(op1.id.clone());
            }
        } else if let Some(ori) = indexed_90_wcs {
            setup.wcs_slot = WorkOffsetSlot::G55;
            setup.wcs.orientation = ori;
            if let Some(op1) = project.setups.first() {
                setup.carryover_from_setup_id = Some(op1.id.clone());
            }
        }
        project.setups.push(setup);
        project.setups.len().saturating_sub(1)
    };

    world.set_active_setup(setup_idx);
    if let Some(t) = tag {
        world.cursor.tag_setup(t, setup_idx);
    } else if setup_idx == 0 {
        world.cursor.tag_setup(SetupTag::Primary, setup_idx);
    }

    Ok(setup_idx)
}

fn build_stock_and_wcs(
    world: &mut BddWorld,
    kind: ContextSetupKind,
    stock_preset: ContextStockPreset,
    features: Option<&ModelFeatures>,
) -> (StockConfig, WcsOriginMode) {
    if kind == ContextSetupKind::Pure2D {
        let stock_w = world.rng.f64_step("ctx_2d_stock_w_mm", 60.0, 72.0, 4.0);
        let stock_h = world.rng.f64_step("ctx_2d_stock_h_mm", 50.0, 62.0, 4.0);
        let stock_z = match stock_preset {
            ContextStockPreset::DeepRectangularBox => 24.0,
            _ => 12.0,
        };
        return (
            fixed_box_stock(stock_w, stock_h, stock_z, 0.0),
            WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_FRONT_LEFT,
            },
        );
    }

    if matches!(
        kind,
        ContextSetupKind::FourAxisRotary
            | ContextSetupKind::TwoLinearPlusRotary
            | ContextSetupKind::Indexed3Plus1
    ) {
        return build_rotary_stock_and_wcs(world, stock_preset, features);
    }

    let part_z = features.map_or(16.0, |f| f.size_mm.z.max(4.0));
    match stock_preset {
        ContextStockPreset::RectangularBox => {
            let archetype = features.and_then(|f| f.archetype);
            if matches!(
                archetype,
                Some(ModelArchetype::BossedCurvedPlate | ModelArchetype::OverhangingRoof)
            ) {
                let top_extra = if archetype == Some(ModelArchetype::OverhangingRoof) {
                    0.5
                } else {
                    1.0
                };
                (
                    relative_box_stock_with_sheet(2.0, top_extra, 0.0, part_z + top_extra),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::TOP_CENTER,
                    },
                )
            } else if archetype == Some(ModelArchetype::OverhangingTFlange) {
                (
                    relative_box_stock_with_sheet(4.0, 0.5, 0.0, part_z + 0.5),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27 {
                            x: AxisAnchor::Center,
                            y: AxisAnchor::Center,
                            z: AxisAnchor::Min,
                        },
                    },
                )
            } else if archetype == Some(ModelArchetype::PrismaticBracket) {
                let side_allow = world.rng.f64_step("bracket_side_allow_mm", 1.5, 3.0, 0.5);
                let top_allow = world.rng.f64_step("bracket_top_allow_mm", 0.5, 1.5, 0.5);
                (
                    relative_box_stock_with_sheet(side_allow, top_allow, 0.0, part_z + top_allow),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::BOTTOM_FRONT_LEFT,
                    },
                )
            } else if archetype == Some(ModelArchetype::UChannelBracket) {
                let side_allow = world.rng.f64_step("uchan_stock_margin_mm", 4.0, 6.0, 1.0);
                (
                    relative_box_stock_with_sheet(side_allow, 0.0, 0.0, part_z),
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::TOP_CENTER,
                    },
                )
            } else if archetype == Some(ModelArchetype::SteppedSlopedDome) {
                let margin_xy = world.rng.f64_step("ctx_ssd_box_margin_mm", 7.0, 9.0, 1.0);
                let top_extra = 0.5;
                (
                    relative_box_stock_with_sheet(margin_xy, top_extra, 0.0, part_z + top_extra),
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::TOP_CENTER,
                    },
                )
            } else {
                let margin_xy = if archetype == Some(ModelArchetype::CircularDome) {
                    world.rng.f64_step("ctx_dome_box_margin_mm", 7.0, 9.0, 1.0)
                } else {
                    4.0
                };
                let top_extra =
                    if features.is_some_and(|f| f.file_name == "prismatic_pocket_block.step") {
                        0.0
                    } else {
                        1.0
                    };
                (
                    relative_box_stock_with_sheet(margin_xy, top_extra, 0.0, part_z + top_extra),
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::TOP_CENTER,
                    },
                )
            }
        }
        ContextStockPreset::ExactModelBox => {
            let anchor = match features.and_then(|f| f.archetype) {
                Some(
                    ModelArchetype::PocketedPlate
                    | ModelArchetype::ThroughHolePlate
                    | ModelArchetype::DeepBorePlate
                    | ModelArchetype::ThreadedBorePlate
                    | ModelArchetype::SteppedBossPlate
                    | ModelArchetype::CurvedDome
                    | ModelArchetype::FilletedPocketPlate
                    | ModelArchetype::DeepFilletedPocketPlate
                    | ModelArchetype::CircularDome
                    | ModelArchetype::SteppedSlopedDome
                    | ModelArchetype::ClosedCavityMold
                    | ModelArchetype::DualBossPlate,
                ) => BoxAnchor27::TOP_CENTER,
                Some(ModelArchetype::OverhangingBridge) => BoxAnchor27 {
                    x: AxisAnchor::Center,
                    y: AxisAnchor::Center,
                    z: AxisAnchor::Min,
                },
                _ => BoxAnchor27::BOTTOM_FRONT_LEFT,
            };
            let wcs = match anchor {
                BoxAnchor27::TOP_CENTER => WcsOriginMode::StockBoxPoint { anchor },
                _ => WcsOriginMode::ModelBoxPoint { anchor },
            };
            (relative_box_stock_with_sheet(0.0, 0.0, 0.0, part_z), wcs)
        }
        ContextStockPreset::FacingAllowanceBox => {
            let top_allow = world.rng.f64_step("face_top_allow_mm", 1.5, 3.0, 0.5);
            let side_allow = world.rng.f64_step("face_side_allow_mm", 8.0, 12.0, 2.0);
            (
                relative_box_stock_with_sheet(side_allow, top_allow, 0.0, part_z + top_allow),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::ExtendedRectangularBox => {
            if features.and_then(|f| f.archetype) == Some(ModelArchetype::TallOverhangingTFlange) {
                (
                    relative_box_stock_with_sheet(10.0, 0.5, 0.0, part_z + 0.5),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27 {
                            x: AxisAnchor::Center,
                            y: AxisAnchor::Center,
                            z: AxisAnchor::Min,
                        },
                    },
                )
            } else {
                (
                    StockConfig::RelativeBox {
                        symmetric_xy: false,
                        side_pos_x: ParamLength::from_mm(18.0),
                        side_neg_x: ParamLength::from_mm(18.0),
                        side_pos_y: ParamLength::from_mm(6.0),
                        side_neg_y: ParamLength::from_mm(6.0),
                        top_offset_z: ParamLength::from_mm(1.5),
                        bottom_offset_z: ParamLength::from_mm(0.0),
                        sheet_thickness_z: ParamLength::from_mm(part_z + 1.5),
                        round_increment_mm: None,
                    },
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::TOP_CENTER,
                    },
                )
            }
        }
        ContextStockPreset::Cylindrical => {
            let part_r = features.and_then(|f| f.outer_radius_mm).unwrap_or_else(|| {
                features.map_or(16.0, |f| f.half_size_xy().x.hypot(f.half_size_xy().y))
            });
            let cyl_margin = world.rng.f64_step("ctx_cyl_margin_mm", 5.0, 7.0, 1.0);
            let cyl_r = part_r + cyl_margin;
            (
                fixed_cylinder_stock(StockAxis::Z, 2.0 * cyl_r, part_z + 1.0, 0.5),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::DeepRectangularBox | ContextStockPreset::RectangularBoxRotary => {
            let top_extra = 2.0;
            let deep_z = part_z.max(22.0) + top_extra;
            (
                relative_box_stock_with_sheet(2.0, top_extra, 0.0, deep_z),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::TwoSidedAllowanceBox => {
            let top_extra = world.rng.f64_step("two_sided_top_extra_mm", 1.5, 3.5, 0.5);
            let bottom_extra = world
                .rng
                .f64_step("two_sided_bottom_extra_mm", 2.0, 4.5, 0.5);
            (
                relative_box_stock_with_sheet(
                    0.0,
                    top_extra,
                    bottom_extra,
                    part_z + top_extra + bottom_extra,
                ),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::Flipped180CarryoverBox => {
            let (xy_margin, op1_top, op1_bot) = world
                .project
                .as_ref()
                .and_then(|p| p.setups.first())
                .map_or((3.0, 2.0, 3.0), |s| match &s.stock {
                    StockConfig::RelativeBox {
                        side_pos_x,
                        top_offset_z,
                        bottom_offset_z,
                        ..
                    } => (
                        side_pos_x.value_mm,
                        top_offset_z.value_mm,
                        bottom_offset_z.value_mm,
                    ),
                    _ => (3.0, 2.0, 3.0),
                });
            (
                relative_box_stock_with_sheet(
                    xy_margin,
                    op1_bot,
                    op1_top,
                    part_z + op1_top + op1_bot,
                ),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::Indexed90CarryoverBox
        | ContextStockPreset::CarryoverBox
        | ContextStockPreset::OversizedForMachineTravel
        | ContextStockPreset::FixturePlateBox
        | ContextStockPreset::FixturePlateFlipBox
        | ContextStockPreset::ViseCapacityBox
        | ContextStockPreset::OversizedViseBox
        | ContextStockPreset::ThroughCutBox
        | ContextStockPreset::RiserBlockBox
        | ContextStockPreset::CylindricalBarX
        | ContextStockPreset::ArbitraryOrientationBox => (
            relative_box_stock_with_sheet(3.0, 1.5, 2.0, part_z + 3.5),
            WcsOriginMode::StockBoxPoint {
                anchor: BoxAnchor27::TOP_CENTER,
            },
        ),
    }
}

fn build_rotary_stock_and_wcs(
    world: &mut BddWorld,
    stock_preset: ContextStockPreset,
    features: Option<&ModelFeatures>,
) -> (StockConfig, WcsOriginMode) {
    let archetype = features.and_then(|f| f.archetype);
    match stock_preset {
        ContextStockPreset::Indexed90CarryoverBox => {
            let part_y = features.map_or(20.0, |f| f.size_mm.y.max(4.0));
            let mut xy_margin_override: Option<f64> = None;
            let (mut xy_margin, op1_top, op1_bot) = world
                .project
                .as_ref()
                .and_then(|p| p.setups.first())
                .map_or((3.0, 2.0, 3.0), |s| match &s.stock {
                    StockConfig::RelativeBox {
                        side_pos_x,
                        top_offset_z,
                        bottom_offset_z,
                        ..
                    } => (
                        side_pos_x.value_mm,
                        top_offset_z.value_mm,
                        bottom_offset_z.value_mm,
                    ),
                    _ => (3.0, 2.0, 3.0),
                });
            if xy_margin < 1.0 {
                let m = world.rng.f64_step("two_sided_xy_margin_mm", 2.0, 4.0, 0.5);
                xy_margin = m;
                xy_margin_override = Some(m);
            }
            if let Some(m) = xy_margin_override
                && let Some(op1) = world.project.as_mut().and_then(|p| p.setups.first_mut())
                && let StockConfig::RelativeBox {
                    side_pos_x,
                    side_neg_x,
                    side_pos_y,
                    side_neg_y,
                    ..
                } = &mut op1.stock
            {
                *side_pos_x = ParamLength::from_mm(m);
                *side_neg_x = ParamLength::from_mm(m);
                *side_pos_y = ParamLength::from_mm(m);
                *side_neg_y = ParamLength::from_mm(m);
            }
            // In Setup 2 (rotated +90 deg about X: +Z = model +Y, +Y = model -Z, +X = model +X):
            // - X margins remain `xy_margin`
            // - +Y side is model -Z (`op1_bot`), -Y side is model +Z (`op1_top`)
            // - +Z top & -Z bottom allowances are model +/-Y (`xy_margin`)
            (
                StockConfig::RelativeBox {
                    symmetric_xy: false,
                    side_pos_x: ParamLength::from_mm(xy_margin),
                    side_neg_x: ParamLength::from_mm(xy_margin),
                    side_pos_y: ParamLength::from_mm(op1_bot),
                    side_neg_y: ParamLength::from_mm(op1_top),
                    top_offset_z: ParamLength::from_mm(xy_margin),
                    bottom_offset_z: ParamLength::from_mm(xy_margin),
                    sheet_thickness_z: ParamLength::from_mm(part_y + 2.0 * xy_margin),
                    round_increment_mm: None,
                },
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::TOP_CENTER,
                },
            )
        }
        ContextStockPreset::RectangularBoxRotary => {
            if archetype == Some(ModelArchetype::EccentricCrankshaft) {
                (
                    StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(60.0),
                        depth_y: ParamLength::from_mm(40.0),
                        height_z: ParamLength::from_mm(40.0),
                        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
                            dx: ParamLength::from_mm(8.0),
                            dy: ParamLength::from_mm(12.0),
                        },
                        z_align: FixedBoxZAlign::CenterZ,
                    },
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27 {
                            x: AxisAnchor::Min,
                            y: AxisAnchor::Center,
                            z: AxisAnchor::Center,
                        },
                    },
                )
            } else if archetype == Some(ModelArchetype::StubbedRotaryFlatBar) {
                let [
                    part_len_x,
                    part_w_y,
                    _part_h_z,
                    stub_len_x,
                    cross_margin_y,
                    _top_cut_z,
                ] = features
                    .and_then(|f| f.rotary_stub_bar_spec)
                    .unwrap_or([48.0, 20.0, 22.0, 20.0, 6.0, 4.0]);
                let stock_len_x = part_len_x + 2.0 * stub_len_x;
                let stock_w_y = part_w_y + 2.0 * cross_margin_y;
                (
                    StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(stock_len_x),
                        depth_y: ParamLength::from_mm(stock_w_y),
                        height_z: ParamLength::from_mm(stock_w_y),
                        xy_align: FixedBoxXyAlign::CenterXy,
                        z_align: FixedBoxZAlign::CenterZ,
                    },
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    },
                )
            } else {
                (
                    StockConfig::FixedBox {
                        width_x: ParamLength::from_mm(60.0),
                        depth_y: ParamLength::from_mm(40.0),
                        height_z: ParamLength::from_mm(40.0),
                        xy_align: FixedBoxXyAlign::CenterXy,
                        z_align: FixedBoxZAlign::CenterZ,
                    },
                    WcsOriginMode::StockBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    },
                )
            }
        }
        _ => match archetype {
            Some(ModelArchetype::LobedRotaryShaft) => {
                let len = features.map_or(80.0, |f| f.size_mm.x);
                let max_r = features.and_then(|f| f.outer_radius_mm).unwrap_or(13.0);
                let stock_d = 2.0 * (max_r + 2.0);
                (
                    fixed_cylinder_stock(StockAxis::X, stock_d, len, 0.0),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    },
                )
            }
            Some(ModelArchetype::RotarySquareBar) => {
                let len = features.map_or(48.0, |f| f.size_mm.x);
                let side = features.map_or(16.0, |f| f.size_mm.y);
                let stock_d = ((side * std::f64::consts::SQRT_2) + 8.0).ceil();
                (
                    fixed_cylinder_stock(StockAxis::X, stock_d, len + 8.0, 0.0),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    },
                )
            }
            Some(ModelArchetype::PrismaticBlock) => {
                let lx = features.map_or(48.0, |f| f.size_mm.x);
                let ly = features.map_or(16.0, |f| f.size_mm.y);
                let lz = features.map_or(16.0, |f| f.size_mm.z);
                world.simulation.part_size_xyz_mm = [lx, ly, lz];
                let stock_dia = (ly.hypot(lz) + 12.0).ceil();
                let stock_len = lx + 12.0;
                (
                    fixed_cylinder_stock(StockAxis::X, stock_dia, stock_len, 6.0),
                    WcsOriginMode::ModelBoxPoint {
                        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                    },
                )
            }
            _ => (
                fixed_cylinder_stock(StockAxis::X, 42.0, 80.0, 0.0),
                WcsOriginMode::StockBoxPoint {
                    anchor: BoxAnchor27::VOLUMETRIC_CENTER,
                },
            ),
        },
    }
}

// ── 3. Tool Resolution & Embedding ───────────────────────────────────────────────────────────────

/// Resolves or creates a cutter for `cutter_class`, embeds it into `world.project`, updates
/// `world.cursor.active_tool_id`, and returns its [`ToolId`].
pub fn resolve_or_embed_cutter(
    world: &mut BddWorld,
    cutter_class: ContextCutterClass,
) -> Result<ToolId, StepError> {
    let features = world.cursor.model_features.clone();
    let tool = build_cutter_for_class(&mut world.rng, cutter_class, features.as_ref())?;
    let tool_id = tool.id.clone();
    let project = world.ensure_contextual_project();
    project.ensure_tool_embedded(&tool);
    world.cursor.active_tool_id = Some(tool_id.0.clone());
    Ok(tool_id)
}

fn build_cutter_for_class(
    rng: &mut GenCtx,
    cutter_class: ContextCutterClass,
    features: Option<&ModelFeatures>,
) -> Result<Tool, StepError> {
    match cutter_class {
        ContextCutterClass::FlatEndmill => {
            if let Some(d) = features.and_then(|f| f.bore_tool_d_mm) {
                Ok(flat_endmill("ctx_bore_flat", 1, d)
                    .flute_length(22.0)
                    .stickout(30.0)
                    .overall_length(60.0)
                    .build())
            } else {
                Ok(flat_endmill("ctx_flat_6", 1, 6.0)
                    .flute_length(22.0)
                    .stickout(30.0)
                    .build())
            }
        }
        ContextCutterClass::BullNose => {
            let mut tool = flat_endmill("ctx_bull_6_r1_5", 21, 6.0)
                .name("6.0mm R1.5 Bull-Nose Endmill")
                .flute_length(20.0)
                .stickout(32.0)
                .overall_length(60.0)
                .build();
            tool.geometry = CutterGeometry::BullNoseEndmill {
                diameter_mm: 6.0,
                corner_radius_mm: 1.5,
                flute_length_mm: 20.0,
                shank_diameter_mm: 6.0,
                overall_length_mm: 60.0,
                flutes: 3,
            };
            Ok(tool)
        }
        ContextCutterClass::BallEndmill => {
            if features.and_then(|f| f.archetype) == Some(ModelArchetype::OverhangingRoof) {
                let ball_d = rng.f64_step("s2_ball_d_mm", 3.0, 5.0, 1.0);
                Ok(ball_endmill("ctx_ball_overhang", 2, ball_d)
                    .flute_length(20.0)
                    .stickout(32.0)
                    .build())
            } else {
                Ok(ball_endmill("ctx_ball_6", 2, 6.0).stickout(32.0).build())
            }
        }
        ContextCutterClass::SmallerBallEndmill => {
            let finish_d = rng.f64_step("s1_finish_tool_d_mm", 3.0, 4.0, 1.0);
            Ok(ball_endmill("ctx_ball_small", 22, finish_d)
                .flute_length(18.0)
                .stickout(30.0)
                .build())
        }
        ContextCutterClass::SlotMill => Ok(slot_mill("ctx_slot_12", 8, 12.0, 3.5, 5.0, 20.0)),
        ContextCutterClass::WideNeckSlotMill => {
            let throat_w = rng.f64_step("s5_throat_w_mm", 7.0, 9.0, 0.5);
            let oversized_neck_d = throat_w + rng.f64_step("s5_neck_excess_mm", 0.5, 1.5, 0.5);
            Ok(slot_mill(
                "ctx_slot_wide_neck",
                28,
                14.0,
                4.0,
                oversized_neck_d,
                18.0,
            ))
        }
        ContextCutterClass::DovetailCutter => Ok(dovetail_cutter(
            "ctx_dove_60",
            9,
            12.0,
            60.0,
            6.0,
            5.0,
            18.0,
        )),
        ContextCutterClass::MismatchedAngleDovetailCutter => Ok(dovetail_cutter(
            "ctx_dove_45",
            29,
            12.0,
            45.0,
            6.0,
            5.0,
            18.0,
        )),
        ContextCutterClass::ChamferMill => {
            if features.and_then(|f| f.archetype) == Some(ModelArchetype::SteppedBossPlate) {
                let tip_dia = rng.f64_step("chamf_tip_dia_mm", 0.2, 0.8, 0.2);
                Ok(chamfer_mill("ctx_chamf_90", 4, 10.0, 90.0)
                    .tip_diameter(tip_dia)
                    .flute_length(18.0)
                    .shank_diameter(6.35)
                    .build())
            } else {
                default_starter_tool_library()
                    .tools
                    .into_iter()
                    .find(|t| matches!(t.geometry, CutterGeometry::ChamferMill { .. }))
                    .ok_or_else(|| StepError::Execution("missing starter ChamferMill".to_string()))
            }
        }
        ContextCutterClass::VBit => Ok(chamfer_mill("ctx_vbit_60", 5, 12.7, 60.0)
            .tip_diameter(0.1)
            .flute_length(18.0)
            .shank_diameter(6.35)
            .build()),
        ContextCutterClass::TwistDrill => {
            let drill_d = features
                .and_then(|f| f.through_holes.first())
                .map_or(6.0, |h| 2.0 * h.radius_mm);
            let point_angle = *rng
                .pick("drill_point_angle_deg", &[118.0_f64, 135.0_f64])
                .ok_or_else(|| StepError::Execution("pick drill point angle".to_string()))?;
            Ok(twist_drill("ctx_drill", 6, drill_d)
                .point_angle(point_angle)
                .coolant(CoolantMode::Flood)
                .flute_length(32.0)
                .overall_length(75.0)
                .build())
        }
        ContextCutterClass::LargerTwistDrill => Ok(twist_drill("ctx_drill_10", 16, 10.0)
            .point_angle(118.0)
            .coolant(CoolantMode::Flood)
            .flute_length(32.0)
            .overall_length(75.0)
            .build()),
        ContextCutterClass::ThreadMill => {
            let (major_d, _minor_d, pitch) = features
                .and_then(|f| f.thread_spec_mm)
                .unwrap_or((10.0, 8.376, 1.5));
            let tool_d = (major_d * 0.6 * 10.0).round() * 0.1;
            Ok(thread_mill("ctx_tm_1", 7, tool_d, pitch, 1))
        }
        ContextCutterClass::PitchMismatchedThreadMill => {
            let (_major_d, _minor_d, pitch) = features
                .and_then(|f| f.thread_spec_mm)
                .unwrap_or((10.0, 8.376, 1.5));
            let bad_pitch = pitch + rng.f64_step("tm_pitch_mismatch_mm", 0.25, 0.75, 0.25);
            Ok(thread_mill("ctx_tm_pitch_bad", 17, 6.0, bad_pitch, 4))
        }
        ContextCutterClass::OversizedThreadMill => {
            let (_major_d, minor_d, pitch) = features
                .and_then(|f| f.thread_spec_mm)
                .unwrap_or((10.0, 8.376, 1.5));
            let oversized_d = minor_d + rng.f64_step("tm_oversize_delta_mm", 0.5, 2.0, 0.5);
            Ok(thread_mill("ctx_tm_oversize", 18, oversized_d, pitch, 1))
        }
        ContextCutterClass::Lollipop => Ok(starter_lollipop_6mm()),
        ContextCutterClass::LargerFlatEndmill => Ok(flat_endmill("ctx_flat_10", 10, 10.0)
            .flute_length(22.0)
            .stickout(30.0)
            .build()),
        ContextCutterClass::SmallerFlatEndmill => Ok(flat_endmill("ctx_flat_3", 3, 3.0)
            .flute_length(14.0)
            .stickout(20.0)
            .build()),
        ContextCutterClass::ShortStickoutEndmill => {
            let stickout = rng.f64_step("ctx_short_stickout_mm", 7.0, 10.0, 1.0);
            Ok(custom_flat_endmill_with_preset(
                "ctx_short_stickout",
                91,
                6.0,
                stickout.min(7.0),
                stickout,
            ))
        }
        ContextCutterClass::ShortFluteEndmill => {
            let flute_len = rng.f64_step("ctx_short_flute_mm", 4.0, 6.0, 0.5);
            Ok(custom_flat_endmill_with_preset(
                "ctx_short_flute",
                92,
                6.0,
                flute_len,
                30.0,
            ))
        }
        ContextCutterClass::ReducedFluteWiderShank => Ok(flat_endmill("ctx_reduced_shank", 1, 4.0)
            .flute_length(8.0)
            .shank_diameter(8.0)
            .stickout(18.0)
            .build()),
        ContextCutterClass::LimitedStickout => Ok(flat_endmill("ctx_limited_stickout", 3, 6.0)
            .flute_length(14.0)
            .stickout(18.0)
            .build()),
        ContextCutterClass::FaceMill => Ok(face_mill("ctx_face_mill_25", 14, 25.0, 4)),
        ContextCutterClass::SpotDrill => Ok(chamfer_mill("ctx_spot_drill_90", 15, 6.0, 90.0)
            .name("6.0mm 90deg Spot Drill")
            .tip_diameter(0.2)
            .flute_length(14.0)
            .stickout(28.0)
            .coolant(CoolantMode::Flood)
            .build()),
    }
}

// ── 4. Operation & Cursor Accessors ──────────────────────────────────────────────────────────────

/// Returns a mutable reference to the active [`Setup`] pointed to by `world.cursor`.
pub fn active_setup_mut(world: &mut BddWorld) -> Result<&mut Setup, StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup_count = project.setups.len();
    project.setups.get_mut(setup_idx).ok_or_else(|| {
        StepError::MissingState(format!(
            "active setup index {setup_idx} out of bounds (setups.len()={setup_count})"
        ))
    })
}

/// Returns a mutable reference to the active [`Operation`] pointed to by `world.cursor`.
pub fn active_op_mut(world: &mut BddWorld) -> Result<&mut Operation, StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let setup = project.setups.get_mut(setup_idx).ok_or_else(|| {
        StepError::MissingState(format!("active setup index {setup_idx} out of bounds"))
    })?;
    setup.operations.get_mut(op_idx).ok_or_else(|| {
        StepError::MissingState(format!(
            "active operation index {op_idx} out of bounds in setup {setup_idx}"
        ))
    })
}

/// Appends a new operation of `kind` to the active setup, assigns `cutter` (defaulting to a
/// sensible cutter for `kind` if `None`), records its tool radius in [`OpContextParams`],
/// updates `world.cursor.active_op_idx`, and optionally tags it with `tag`.
pub fn append_contextual_operation(
    world: &mut BddWorld,
    kind: OperationKind,
    name: &str,
    cutter: Option<ContextCutterClass>,
    tag: Option<OpTag>,
) -> Result<(usize, usize), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let default_cutter = match kind {
        OperationKind::Parallel3D | OperationKind::Scallop3D | OperationKind::Pencil3D => {
            ContextCutterClass::BallEndmill
        }
        OperationKind::Deburr3D | OperationKind::ChamferTrace => ContextCutterClass::ChamferMill,
        OperationKind::Undercut3D => ContextCutterClass::Lollipop,
        OperationKind::SlotUndercut => ContextCutterClass::SlotMill,
        OperationKind::Dovetail => ContextCutterClass::DovetailCutter,
        OperationKind::VCarve => ContextCutterClass::VBit,
        OperationKind::ThreadMill => ContextCutterClass::ThreadMill,
        _ => ContextCutterClass::FlatEndmill,
    };
    let tool_id = resolve_or_embed_cutter(world, cutter.unwrap_or(default_cutter))?;

    let (tool_radius_mm, preset_id) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let tool = project.tool(&tool_id).ok_or_else(|| {
            StepError::MissingState(format!("embedded tool '{}' not found", tool_id.0))
        })?;
        (
            0.5 * tool.geometry.cutting_diameter_mm(),
            tool.presets.first().map(|p| p.id.clone()),
        )
    };

    let op_idx = {
        let setup = active_setup_mut(world)?;
        let next_idx = setup.operations.len();
        let op_id = format!("op_{}_{}", setup_idx + 1, next_idx + 1);
        let mut op = Operation::new(&op_id, name, kind);
        op.tool_id = Some(tool_id);
        op.preset_id = preset_id;
        setup.operations.push(op);
        next_idx
    };

    let coords = (setup_idx, op_idx);
    world.cursor.active_op_idx = Some(op_idx);
    if let Some(t) = tag {
        world.cursor.tag_op(t, setup_idx, op_idx);
    }
    world.cursor.set_op_params(
        coords,
        OpContextParams {
            tool_radius_mm: Some(tool_radius_mm),
            ..OpContextParams::default()
        },
    );
    Ok(coords)
}

// ── 5. Operation & Setup Modifiers ───────────────────────────────────────────────────────────────

/// Applies a [`ContextBoundarySpec`] to the active operation in `world.cursor`, optionally
/// creating a centered rectangular boundary sketch and tagging the operation with `tag`.
pub fn apply_boundary_to_active_op(
    world: &mut BddWorld,
    spec: ContextBoundarySpec,
    tag: Option<OpTag>,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    let mut attached_sketch_id: Option<String> = None;
    if let Some((center, size)) = spec.selected_rect_xy {
        let sketch_id = format!("sk_bnd_{}_{}", setup_idx + 1, op_idx + 1);
        let sk = make_centered_rect_sketch(
            &sketch_id,
            "Contextual Boundary Sketch",
            &setup_id,
            center.x,
            center.y,
            size.x,
            size.y,
        );
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.sketches.push(sk);
        world.cursor.active_sketch_idx = Some(project.sketches.len().saturating_sub(1));
        attached_sketch_id = Some(sketch_id);
    }

    let mut cfg = MachiningBoundaryConfig::new(spec.mode, spec.containment, spec.offset_mm);
    cfg.silhouette_fill_holes = spec.silhouette_fill_holes;
    if let Some([xn, xp, yn, yp]) = spec.per_side_offsets_mm {
        cfg.model_bounds_offset_x_neg = ParamLength::from_mm(xn);
        cfg.model_bounds_offset_x_pos = ParamLength::from_mm(xp);
        cfg.model_bounds_offset_y_neg = ParamLength::from_mm(yn);
        cfg.model_bounds_offset_y_pos = ParamLength::from_mm(yp);
    }

    {
        let op = active_op_mut(world)?;
        if let Some(ref sk_id) = attached_sketch_id {
            op.selections.push(GeometrySelectionItem::SketchLayerAll {
                sketch_id: sk_id.clone(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            });
        }
        match op.strategy_mut() {
            StrategyParams::Adaptive3D(p) => p.boundary = cfg,
            StrategyParams::Waterline3D(p) => p.boundary = cfg,
            StrategyParams::Parallel3D(p) => p.boundary = cfg,
            StrategyParams::Scallop3D(p) => p.boundary = cfg,
            StrategyParams::Facing(p) => p.boundary = cfg,
            StrategyParams::Undercut3D(p) => p.boundary = cfg,
            StrategyParams::Deburr3D(p) => p.boundary = cfg,
            other => {
                return Err(StepError::Execution(format!(
                    "operation strategy `{other:?}` does not accept a 3D MachiningBoundaryConfig"
                )));
            }
        }
    }

    if let Some(t) = tag {
        world.cursor.tag_op(t, setup_idx, op_idx);
    }
    let params = world.cursor.op_params_mut((setup_idx, op_idx));
    params.boundary_offset_mm = Some(spec.offset_mm);
    params.per_side_offsets_mm = spec.per_side_offsets_mm;
    if let Some((center, size)) = spec.selected_rect_xy {
        params.region_center_xy_mm = Some(center);
        params.region_size_xy_mm = Some(size);
    }
    Ok(())
}

/// Attaches a [`ContextFixtureSpec`] to the active setup and records any associated simulation
/// plan parameters in `world.cursor.sim_plan`.
pub fn add_fixture_to_active_setup(
    world: &mut BddWorld,
    spec: ContextFixtureSpec,
) -> Result<usize, StepError> {
    let _setup_idx = world.cursor.require_setup_idx()?;
    if spec == ContextFixtureSpec::RotaryChuckKeepout {
        let archetype = world
            .cursor
            .model_features
            .as_ref()
            .and_then(|f| f.archetype);
        let (chuck_len, chuck_dia_override, clr_offset) = match archetype {
            Some(ModelArchetype::LobedRotaryShaft) => (
                world.rng.f64_step("s6_chuck_len_mm", 14.0, 20.0, 2.0),
                None,
                5.0,
            ),
            Some(ModelArchetype::PrismaticBlock) => (
                world.rng.f64_step("rotsim_chuck_len_mm", 18.0, 26.0, 2.0),
                Some(world.rng.f64_step("rotsim_chuck_dia_mm", 60.0, 76.0, 4.0)),
                10.0,
            ),
            _ => (20.0, None, 10.0),
        };
        let setup = active_setup_mut(world)?;
        let stock_d = match &setup.stock {
            StockConfig::FixedCylinder { diameter, .. } => diameter.value_mm,
            _ => 40.0,
        };
        setup.rotary.chuck_end_positive = false;
        setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
        setup.rotary.chuck_diameter =
            ParamLength::from_mm(chuck_dia_override.unwrap_or(stock_d + 16.0));
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(clr_offset);
        return Ok(0);
    }
    let fixture = match spec {
        ContextFixtureSpec::WorkholdingClampOverlappingCut => {
            let mut clamp = FixtureBody::default_toe_clamp(
                "ctx_clamp_overlap",
                "Overlapping Toe Clamp",
                DVec2::ZERO,
                0.0,
            );
            if let FixtureKind::ToeClamp {
                z_reference,
                strap_height,
                stud_height_above_strap,
                ..
            } = &mut clamp.kind
            {
                *z_reference = FixtureZRef::StockTop;
                *strap_height = ParamLength::from_mm(8.0);
                *stud_height_above_strap = ParamLength::from_mm(10.0);
            }
            clamp
        }
        ContextFixtureSpec::WorkholdingClampWithClearance => {
            let features = world.cursor.require_model_features()?.clone();
            let lx = features.size_mm.x;
            let pkt_margin = features.pocket_margin_mm.unwrap_or(8.0);
            let clamp_nose_x = 0.5 * lx - pkt_margin - 6.0;
            let clamp_y = world.rng.f64_step("fixture_clamp_y_mm", -6.0, 6.0, 2.0);
            let mut clamp = FixtureBody::default_toe_clamp(
                "fix_toe_clamp",
                "Overlapping Toe Clamp",
                DVec2::new(clamp_nose_x, clamp_y),
                0.0,
            );
            if let FixtureKind::ToeClamp {
                z_reference,
                z_offset,
                strap_length,
                strap_width,
                strap_height,
                nose_overhang,
                stud_diameter,
                stud_height_above_strap,
                ..
            } = &mut clamp.kind
            {
                *z_reference = FixtureZRef::StockTop;
                *z_offset = ParamLength::from_mm(0.0);
                *strap_length = ParamLength::from_mm(28.0);
                *strap_width = ParamLength::from_mm(12.0);
                *strap_height = ParamLength::from_mm(8.0);
                *nose_overhang = ParamLength::from_mm(4.0);
                *stud_diameter = ParamLength::from_mm(8.0);
                *stud_height_above_strap = ParamLength::from_mm(12.0);
            }
            world.cursor.adaptive_fixture = Some(AdaptiveFixtureContext {
                fixture_id: "fix_toe_clamp".to_string(),
                clearance_margin_mm: 0.0,
                tool_radius_mm: 0.0,
            });
            clamp
        }
        ContextFixtureSpec::RotaryChuckAndTailstock => {
            let mut rot_fix = FixtureBody::default_rotary_module(
                "ctx_rotary_chuck_tailstock",
                "Rotary Chuck and Tailstock",
                RotaryFixturePreset::CarveraAir4thAxis,
            );
            if let FixtureKind::RotaryModule(ref mut rot) = rot_fix.kind {
                rot.axis = RotaryAxisKind::XAxis;
                rot.chuck_end_positive = false;
                rot.include_tailstock = true;
                rot.stock_grip_depth = ParamLength::from_mm(8.0);
                rot.chuck_axial_offset = ParamLength::from_mm(0.0);
                rot.tailstock_axial_offset = ParamLength::from_mm(0.0);
            }
            rot_fix
        }
        ContextFixtureSpec::SpoilboardWithAllowedOvercut
        | ContextFixtureSpec::RotaryChuckKeepout
        | ContextFixtureSpec::BridgeToeClampAcrossRapids
        | ContextFixtureSpec::TopSideIndexedClamp => {
            let allowed = world
                .rng
                .f64_step("ctx_spoilboard_allowed_overcut_mm", 0.8, 1.8, 0.2);
            let shallow_frac = world
                .rng
                .f64_range("ctx_spoilboard_shallow_frac", 0.25, 0.65);
            let shallow = (allowed * shallow_frac).max(0.15);
            world.cursor.sim_plan.spoilboard_allowed_overcut_mm = Some(allowed);
            world.cursor.sim_plan.spoilboard_shallow_overcut_mm = Some(shallow);
            let mut spoil = FixtureBody::default_spoilboard("ctx_spoilboard", "MDF Spoilboard");
            spoil.allowed_overcut = ParamLength::from_mm(allowed);
            spoil
        }
    };

    let setup = active_setup_mut(world)?;
    match spec {
        ContextFixtureSpec::WorkholdingClampOverlappingCut => {
            setup.auto_avoid_fixtures_on_rapids = false;
        }
        ContextFixtureSpec::WorkholdingClampWithClearance => {
            setup.auto_avoid_fixtures_on_rapids = true;
        }
        ContextFixtureSpec::SpoilboardWithAllowedOvercut
        | ContextFixtureSpec::RotaryChuckKeepout
        | ContextFixtureSpec::RotaryChuckAndTailstock
        | ContextFixtureSpec::BridgeToeClampAcrossRapids
        | ContextFixtureSpec::TopSideIndexedClamp => {}
    }
    setup.fixtures.push(fixture);
    let idx = setup.fixtures.len().saturating_sub(1);
    world.cursor.active_fixture_idx = Some(idx);
    Ok(idx)
}

/// Applies a [`ContextFaultSpec`] to the active operation, configuring physically valid heights,
/// sketches, and tool geometry so stock simulation deterministically catches the target hazard.
pub fn apply_fault_to_active_op(
    world: &mut BddWorld,
    spec: ContextFaultSpec,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let setup_id = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup {setup_idx}")))?;

    match spec {
        ContextFaultSpec::RapidBelowStockTop => {
            let crash_depth = world
                .rng
                .f64_step("ctx_rapid_crash_depth_mm", 1.5, 3.0, 0.5);
            let required_top = crash_depth + 3.0;
            ensure_min_relative_stock_top_extra(world, required_top)?;
            let sk_id = format!("sk_fault_rapid_{}_{}", setup_idx + 1, op_idx + 1);
            let mut sk = SketchLayer::new(&sk_id, "Two Disjoint Pockets", &setup_id);
            sk.anchor = SketchAnchor::SetupXy {
                setup_id,
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            sk.entities.push(SketchEntityEntry {
                id: "e_left".to_string(),
                name: "Left Pocket".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_polyline(-22.0, -8.0, -10.0, 8.0)),
            });
            sk.entities.push(SketchEntityEntry {
                id: "e_right".to_string(),
                name: "Right Pocket".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_polyline(10.0, -8.0, 22.0, 8.0)),
            });
            sk.rebuild_regions(None);
            let selections: Vec<GeometrySelectionItem> = sk
                .regions
                .iter()
                .map(|r| GeometrySelectionItem::SketchRegion {
                    sketch_id: sk_id.clone(),
                    region_id: r.id.clone(),
                })
                .collect();
            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(sk);

            let op = active_op_mut(world)?;
            op.kind = OperationKind::Pocket2D;
            op.selections = selections;
            op.heights.clearance = HeightSpec::new(HeightReference::StockTop, -crash_depth);
            op.heights.retract = HeightSpec::new(HeightReference::StockTop, -crash_depth);
            op.heights.feed = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 0.4));
            op.heights.top = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 0.5));
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -(crash_depth + 1.5));
            op.passes.multiple_depths = false;
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.strategy = PocketStrategyKind::ContourParallel;
            }
            let params = world.cursor.op_params_mut((setup_idx, op_idx));
            params.fault_kind = Some(SimFaultKind::RapidBelowStockTop);
            params.fault_depth_mm = Some(crash_depth);
        }
        ContextFaultSpec::OverTolerancePartGouge => {
            let gouge_depth = world.rng.f64_step("ctx_gouge_excess_mm", 0.6, 2.0, 0.2);
            let op = active_op_mut(world)?;
            op.kind = OperationKind::Facing;
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, -gouge_depth);
            op.passes.multiple_depths = false;
            op.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
            let params = world.cursor.op_params_mut((setup_idx, op_idx));
            params.fault_kind = Some(SimFaultKind::OverTolerancePartGouge);
            params.fault_depth_mm = Some(gouge_depth);
        }
        ContextFaultSpec::ShortStickoutDeepPocket => {
            let existing_tool = world
                .project
                .as_ref()
                .and_then(|p| p.setups.get(setup_idx))
                .and_then(|s| s.operations.get(op_idx))
                .and_then(|op| op.tool_id.clone())
                .filter(|id| id.0 == "ctx_short_stickout");
            let tool_id = match existing_tool {
                Some(id) => id,
                None => resolve_or_embed_cutter(world, ContextCutterClass::ShortStickoutEndmill)?,
            };
            let stickout = world
                .project
                .as_ref()
                .and_then(|p| p.tool(&tool_id))
                .map_or(8.0, |t| t.stickout_length_mm);
            let cut_depth = stickout + world.rng.f64_step("ctx_holder_extra_mm", 4.0, 7.0, 1.0);
            let half_w = world
                .rng
                .f64_step("ctx_holder_pkt_half_w_mm", 7.0, 10.0, 1.0);
            let sk_id = format!("sk_fault_holder_{}_{}", setup_idx + 1, op_idx + 1);
            let mut sk = SketchLayer::new(&sk_id, "Deep Narrow Pocket", &setup_id);
            sk.anchor = SketchAnchor::SetupXy {
                setup_id,
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            sk.entities.push(SketchEntityEntry {
                id: "e_deep".to_string(),
                name: "Deep Pocket".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(rect_ccw_polyline(
                    -half_w, -half_w, half_w, half_w,
                )),
            });
            sk.rebuild_regions(None);
            let reg_id = sk
                .regions
                .first()
                .ok_or_else(|| {
                    StepError::Execution("deep pocket sketch has no region".to_string())
                })?
                .id
                .clone();
            let project = world
                .project
                .as_mut()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            project.sketches.push(sk);

            let op = active_op_mut(world)?;
            op.kind = OperationKind::Pocket2D;
            op.tool_id = Some(tool_id);
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: sk_id,
                region_id: reg_id,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(3.0);
            if let StrategyParams::Pocket2D(p) = op.strategy_mut() {
                p.strategy = PocketStrategyKind::ContourParallel;
            }
            let params = world.cursor.op_params_mut((setup_idx, op_idx));
            params.fault_kind = Some(SimFaultKind::ShortStickoutHolderCollision);
            params.fault_depth_mm = Some(cut_depth);
        }
        ContextFaultSpec::ExceedingFluteDepth => {
            let existing_tool = world
                .project
                .as_ref()
                .and_then(|p| p.setups.get(setup_idx))
                .and_then(|s| s.operations.get(op_idx))
                .and_then(|op| op.tool_id.clone())
                .filter(|id| id.0 == "ctx_short_flute");
            let tool_id = match existing_tool {
                Some(id) => id,
                None => resolve_or_embed_cutter(world, ContextCutterClass::ShortFluteEndmill)?,
            };
            let flute_len = world
                .project
                .as_ref()
                .and_then(|p| p.tool(&tool_id))
                .map_or(5.0, |t| t.geometry.flute_length_mm());
            let excess = world.rng.f64_step("ctx_flute_excess_mm", 2.0, 4.0, 0.5);
            let cut_depth = flute_len + excess;
            ensure_min_relative_stock_top_extra(world, cut_depth + 2.0)?;

            let op = active_op_mut(world)?;
            op.kind = OperationKind::Facing;
            op.tool_id = Some(tool_id);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
            op.passes.multiple_depths = false;
            let params = world.cursor.op_params_mut((setup_idx, op_idx));
            params.fault_kind = Some(SimFaultKind::ExceedingFluteDepth);
            params.fault_depth_mm = Some(cut_depth);
        }
    }

    world.cursor.tag_op(OpTag::FaultOp, setup_idx, op_idx);
    Ok(())
}

fn ensure_min_relative_stock_top_extra(
    world: &mut BddWorld,
    min_top_extra_mm: f64,
) -> Result<(), StepError> {
    let part_z = world
        .cursor
        .model_features
        .as_ref()
        .map_or(16.0, |f| f.size_mm.z.max(4.0));
    let setup = active_setup_mut(world)?;
    if let StockConfig::RelativeBox {
        top_offset_z,
        bottom_offset_z,
        sheet_thickness_z,
        ..
    } = &mut setup.stock
        && top_offset_z.value_mm < min_top_extra_mm
    {
        *top_offset_z = ParamLength::from_mm(min_top_extra_mm);
        *sheet_thickness_z =
            ParamLength::from_mm(part_z + min_top_extra_mm + bottom_offset_z.value_mm);
    }
    Ok(())
}

// ── 6. Declarative ContextSimPlan Application ────────────────────────────────────────────────────

/// Applies declarative overrides from `plan` onto a [`DriverSimSetupRequest`].
pub fn apply_sim_plan_to_request<'a>(
    plan: &'a ContextSimPlan,
    req: &mut DriverSimSetupRequest<'a>,
) {
    if let Some(tol) = plan.gouge_tolerance_override_mm {
        req.verify_config.gouge_tol_mm = tol;
        req.tolerance_mm = Some(tol);
    }
    if plan.smooth_preview {
        req.smooth_preview = true;
    }
    if plan.surface_finish {
        req.surface_finish = true;
    }
    if plan.initial_stock_from_part {
        req.initial_stock_from_part = true;
    }
    if let Some(engine) = plan.preferred_engine {
        req.engine = Some(engine);
    }
    if let Some(resolution) = plan.preferred_resolution {
        req.resolution = Some(resolution);
    }
    if let Some(ref cl) = plan.cl_override {
        req.cl_override = Some(cl.as_slice());
    }
}

/// Applies explicit user-configured simulation settings (`sim_config`) onto `req`, preserving
/// `None` fields so each driver exercises its real surface defaults when unconfigured.
pub fn apply_user_sim_config_to_request(
    cfg: &crate::context::UserSimConfig,
    req: &mut DriverSimSetupRequest<'_>,
) {
    if let Some(engine) = cfg.engine {
        req.engine = Some(engine);
    }
    if let Some(backend) = cfg.backend {
        req.backend_choice = Some(backend);
    }
    if let Some(resolution) = cfg.resolution {
        req.resolution = Some(resolution);
    }
    if cfg.initial_stock_from_part {
        req.initial_stock_from_part = true;
    }
}
