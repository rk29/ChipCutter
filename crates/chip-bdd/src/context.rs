//! Contextual BDD builder state: [`WorldCursor`], [`ModelFeatures`], [`ModelArchetype`],
//! semantic [`SetupTag`] / [`OpTag`] registries, [`OpContextParams`], and [`ContextSimPlan`].
//!
//! Decouples composable Gherkin `Given`/`And` steps from brittle positional indices and
//! hardcoded geometry constants while preserving equivalence-class value discipline (`GenCtx`-generated dimensions)
//! and multi-driver (`InProcess`, `CLI`, `GUI`) parity.

use std::collections::BTreeMap;

use chip_cam::GeneratedToolpath;
use chip_math::{DVec2, DVec3};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution};

use crate::{registry::StepError, steps::params::SimResolutionTier};

/// Semantic tag identifying a setup created by contextual BDD steps so `When`/`Then` assertions
/// resolve setups by role instead of fragile hardcoded indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetupTag {
    Primary,
    Secondary,
    BoxStock,
    CylindricalStock,
    Op1Top,
    Op2Flipped,
}

/// Semantic tag identifying an operation created by contextual BDD steps so `Then` assertions
/// resolve contrasted operations cleanly without relying on positional array indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OpTag {
    PrimaryRough,
    PrimaryFinish,
    SecondaryFinish,
    ToolInside,
    ToolCenter,
    ToolOutside,
    NegativeOffset,
    FilledHoles,
    UnfilledHoles,
    FullPart,
    RestrictedRegion,
    ClosedPocket,
    OpenPocket,
    OpenPocketAdaptive,
    RestFinish,
    FaultOp,
    OutsideBoss,
    DeepPeck,
    ChipBreak,
    OuterContour,
    OpenChannelContour,
    OpenChannelZigZag,
    OpenChannelAdaptive,
    ZigZagAxisAligned,
    ZigZagAngled,
    WallFinishPocket,
    RoughOnlyPocket,
    EntryLinearRamp,
    EntryDirectPlunge,
    EntryPreDrilled,
    EntryNarrowSlotFallback,
    EvenStepdownMinRetract,
    UnevenStepdownFullClearance,
    AnalyticalRestPocket,
    AdaptiveClimbThinned,
    AdaptiveConventionalNominal,
    AdaptiveBothWaysMicroLift,
    IndexedOpenFlatStubs,
    Adaptive3DCoarseNoFlats,
    Adaptive3DFineDetectFlats,
    Adaptive3DEnclosedHelical,
    Adaptive3DFullClearing,
    Adaptive3DAnalyticalRest,
    WaterlineUniformNoFlats,
    WaterlineAdaptiveFlats,
    WaterlineUniformEven,
    WaterlineUniformUneven,
    WaterlineSteepOnly,
    WaterlineExcludedSlope,
    WaterlineByLevelClimb,
    WaterlineByDepthRegionConventional,
    WaterlineRampedStockAllowance,
}

/// Fault class intentionally injected into a contextual operation for crash/gouge verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimFaultKind {
    RapidBelowStockTop,
    OverTolerancePartGouge,
    ShortStickoutHolderCollision,
    ExceedingFluteDepth,
}

/// Per-operation generated parameters recorded during contextual `Given` construction so `Then`
/// assertions can verify exact `GenCtx`-driven invariants without cross-module state structs.
#[derive(Debug, Clone, Default)]
pub struct OpContextParams {
    pub tool_radius_mm: Option<f64>,
    pub boundary_offset_mm: Option<f64>,
    /// Signed per-side offsets `[x_neg, x_pos, y_neg, y_pos]` for `ModelBoundingBox` boundaries.
    pub per_side_offsets_mm: Option<[f64; 4]>,
    pub region_center_xy_mm: Option<DVec2>,
    pub region_size_xy_mm: Option<DVec2>,
    pub split_x_mm: Option<f64>,
    pub extension_mm: Option<f64>,
    pub open_line_x_span_mm: Option<(f64, f64)>,
    pub stock_half_xy_mm: Option<DVec2>,
    pub cyl_stock_radius_mm: Option<f64>,
    pub rough_stock_to_leave_mm: Option<f64>,
    pub expected_clearance_mm: Option<f64>,
    pub island_half_mm: Option<f64>,
    pub fault_kind: Option<SimFaultKind>,
    pub fault_depth_mm: Option<f64>,
    pub tab_count: Option<u32>,
    pub tab_width_mm: Option<f64>,
    pub tab_height_mm: Option<f64>,
    pub part_bottom_z_wcs: Option<f64>,
    pub vcarve_angle_deg: Option<f64>,
    pub vcarve_tip_dia_mm: Option<f64>,
    pub vcarve_stock_thickness_mm: Option<f64>,
    pub vcarve_acute_corners_xy: Vec<DVec2>,
    pub pass_angle_deg: Option<f64>,
    pub pocket_depth_mm: Option<f64>,
    pub stock_to_leave_axial_mm: Option<f64>,
    pub finish_stepover_mm: Option<f64>,
    pub seam_overlap_mm: Option<f64>,
    pub pilot_xy_mm: Option<DVec2>,
    pub max_stepdown_mm: Option<f64>,
    pub remainder_stepdown_mm: Option<f64>,
    pub expected_level_count: Option<usize>,
    pub retract_z_wcs: Option<f64>,
    pub clearance_z_wcs: Option<f64>,
    pub prev_tool_diameter_mm: Option<f64>,
    pub nominal_cut_feed_mm_min: Option<f64>,
    pub micro_lift_z_mm: Option<f64>,
    pub open_edge_overhang_mm: Option<f64>,
    pub flat_shelf_z_wcs: Option<f64>,
    pub cut_z_top_wcs: Option<f64>,
    pub cut_z_bottom_wcs: Option<f64>,
    pub coarse_stepdown_mm: Option<f64>,
    pub fine_stepdown_mm: Option<f64>,
    pub min_slope_deg: Option<f64>,
    pub max_slope_deg: Option<f64>,
    pub ramp_angle_deg: Option<f64>,
    pub dome_center_z_wcs: Option<f64>,
}

/// Explicit user-configured stock simulation settings set by declarative `Given` steps.
///
/// Every optional field defaults to `None` so unconfigured scenarios exercise each surface's real
/// automatic selection (GUI Settings defaults, CLI omitted flags, MCP omitted arguments, and
/// shared `chip-sim` / `chip-project` selection rules in `InProcessDriver`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserSimConfig {
    pub engine: Option<SimEngineKind>,
    pub backend: Option<SimComputeBackendChoice>,
    pub resolution: Option<SimResolution>,
    pub resolution_tier: Option<SimResolutionTier>,
    pub all_setups: bool,
    pub initial_stock_from_part: bool,
}

/// Target fixture family for the shared encroaching-fixture simulation step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum EncroachingFixtureTarget {
    #[default]
    Clamp,
    Parallels,
}

/// Undercut cavity roof verification geometry for volumetric roof-preservation assertions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UndercutRoofVerification {
    #[default]
    TSlot,
    Lollipop,
}

/// Domain-scoped post-simulation observation hook dispatched declaratively after a setup
/// simulation pass completes, avoiding cross-module state peeks in `setup_sim.rs`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PostSimObserver {
    #[default]
    None,
    TaperedGrooveMetrology,
    TaperedRotaryParity,
}

/// Fixture-clearance verification strategy selected declaratively when adding fixtures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum FixtureClearanceMode {
    #[default]
    AdaptiveMargin,
    PlateHardware,
}

/// Declarative undo target for non-browser undo scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UndoTarget {
    Setup2ModelPose,
}

/// Declarative simulation plan configured by contextual `Given`/`When` steps and consumed by
/// simulation runners, eliminating ad-hoc cross-module flag peeking.
#[derive(Debug, Clone, Default)]
pub struct ContextSimPlan {
    pub gouge_tolerance_override_mm: Option<f64>,
    pub smooth_preview: bool,
    pub surface_finish: bool,
    pub multi_setup: bool,
    pub initial_stock_from_part: bool,
    pub fixture_encroachment_override: bool,
    pub encroaching_fixture_target: EncroachingFixtureTarget,
    pub undercut_roof_verification: UndercutRoofVerification,
    pub post_sim_observer: PostSimObserver,
    pub spoilboard_allowed_overcut_mm: Option<f64>,
    pub spoilboard_shallow_overcut_mm: Option<f64>,
    pub preferred_engine: Option<SimEngineKind>,
    pub preferred_resolution: Option<SimResolution>,
    /// Optional pre-built `(op_id, GeneratedToolpath)` pairs configured declaratively by `Given`
    /// fault-injection or synthetic CL scenarios.
    pub cl_override: Option<Vec<(String, GeneratedToolpath)>>,
}

/// Underlying CAD file format produced by a procedural [`ModelArchetype`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ModelFormat {
    #[default]
    Stl,
    Step,
}

/// Finite equivalence-class catalog of procedural 3D model archetypes used by contextual
/// BDD scenarios (zero magic numbers in `.feature` files; exact dimensions come from `GenCtx`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelArchetype {
    CircularDome,
    HollowRing,
    ConcaveWaisted,
    OverhangingWall,
    MachinedPlate,
    LShapedRaisedBoss,
    PocketedPlateWithIsland,
    PrismaticBlock,
    PocketedPlate,
    ThroughHolePlate,
    DeepBorePlate,
    ThreadedBorePlate,
    SteppedBossPlate,
    CurvedDome,
    BossedCurvedPlate,
    OverhangingRoof,
    SteppedShelfWall,
    OverhangingTFlange,
    TallOverhangingTFlange,
    OverhangingBridge,
    PrismaticBracket,
    OverhangFlange,
    SlopedOverhangingWall,
    FilletedPocketPlate,
    DeepFilletedPocketPlate,
    RotaryShaft,
    HelicalFluteShaft,
    LobedRotaryShaft,
    RotarySquareBar,
    BoxCrankshaft,
    EccentricCrankshaft,
    EccentricVoidShaft,
    UChannelBracket,
    StubbedRotaryFlatBar,
    SteppedSlopedDome,
    ClosedCavityMold,
    DualBossPlate,
    TorusConeFilletHousing,
    CylindricalBoss,
}

impl ModelArchetype {
    /// Complete ordered list of all built-in procedural model archetypes.
    pub const ALL: &'static [Self] = &[
        Self::CircularDome,
        Self::HollowRing,
        Self::ConcaveWaisted,
        Self::OverhangingWall,
        Self::MachinedPlate,
        Self::LShapedRaisedBoss,
        Self::PocketedPlateWithIsland,
        Self::PrismaticBlock,
        Self::PocketedPlate,
        Self::ThroughHolePlate,
        Self::DeepBorePlate,
        Self::ThreadedBorePlate,
        Self::SteppedBossPlate,
        Self::CurvedDome,
        Self::BossedCurvedPlate,
        Self::OverhangingRoof,
        Self::SteppedShelfWall,
        Self::OverhangingTFlange,
        Self::TallOverhangingTFlange,
        Self::OverhangingBridge,
        Self::PrismaticBracket,
        Self::OverhangFlange,
        Self::SlopedOverhangingWall,
        Self::FilletedPocketPlate,
        Self::DeepFilletedPocketPlate,
        Self::RotaryShaft,
        Self::HelicalFluteShaft,
        Self::LobedRotaryShaft,
        Self::RotarySquareBar,
        Self::BoxCrankshaft,
        Self::EccentricCrankshaft,
        Self::EccentricVoidShaft,
        Self::UChannelBracket,
        Self::StubbedRotaryFlatBar,
        Self::SteppedSlopedDome,
        Self::ClosedCavityMold,
        Self::DualBossPlate,
        Self::TorusConeFilletHousing,
        Self::CylindricalBoss,
    ];

    /// Canonical `kebab-case` Gherkin token for this archetype.
    #[must_use]
    pub const fn as_kebab_str(self) -> &'static str {
        match self {
            Self::CircularDome => "circular-dome",
            Self::HollowRing => "hollow-ring",
            Self::ConcaveWaisted => "concave-waisted",
            Self::OverhangingWall => "overhanging-wall",
            Self::MachinedPlate => "machined-plate",
            Self::LShapedRaisedBoss => "l-shaped-raised-boss",
            Self::PocketedPlateWithIsland => "pocketed-plate-with-island",
            Self::PrismaticBlock => "prismatic-block",
            Self::PocketedPlate => "pocketed-plate",
            Self::ThroughHolePlate => "through-hole-plate",
            Self::DeepBorePlate => "deep-bore-plate",
            Self::ThreadedBorePlate => "threaded-bore-plate",
            Self::SteppedBossPlate => "stepped-boss-plate",
            Self::CurvedDome => "curved-dome",
            Self::BossedCurvedPlate => "bossed-curved-plate",
            Self::OverhangingRoof => "overhanging-roof",
            Self::SteppedShelfWall => "stepped-shelf-wall",
            Self::OverhangingTFlange => "overhanging-t-flange",
            Self::TallOverhangingTFlange => "tall-overhanging-t-flange",
            Self::OverhangingBridge => "overhanging-bridge",
            Self::PrismaticBracket => "prismatic-bracket",
            Self::OverhangFlange => "overhang-flange",
            Self::SlopedOverhangingWall => "sloped-overhanging-wall",
            Self::FilletedPocketPlate => "filleted-pocket-plate",
            Self::DeepFilletedPocketPlate => "deep-filleted-pocket-plate",
            Self::RotaryShaft => "rotary-shaft",
            Self::HelicalFluteShaft => "helical-flute-shaft",
            Self::LobedRotaryShaft => "lobed-rotary-shaft",
            Self::RotarySquareBar => "rotary-square-bar",
            Self::BoxCrankshaft => "box-crankshaft",
            Self::EccentricCrankshaft => "eccentric-crankshaft",
            Self::EccentricVoidShaft => "eccentric-void-shaft",
            Self::UChannelBracket => "u-channel-bracket",
            Self::StubbedRotaryFlatBar => "stubbed-rotary-flat-bar",
            Self::SteppedSlopedDome => "stepped-sloped-dome",
            Self::ClosedCavityMold => "closed-cavity-mold",
            Self::DualBossPlate => "dual-boss-plate",
            Self::TorusConeFilletHousing => "torus-cone-fillet-housing",
            Self::CylindricalBoss => "cylindrical-boss",
        }
    }

    /// Parses a `kebab-case` Gherkin token into a [`ModelArchetype`].
    #[must_use]
    pub fn from_kebab_str(token: &str) -> Option<Self> {
        match token {
            "circular-dome" => Some(Self::CircularDome),
            "hollow-ring" => Some(Self::HollowRing),
            "concave-waisted" => Some(Self::ConcaveWaisted),
            "overhanging-wall" => Some(Self::OverhangingWall),
            "machined-plate" => Some(Self::MachinedPlate),
            "l-shaped-raised-boss" => Some(Self::LShapedRaisedBoss),
            "pocketed-plate-with-island" => Some(Self::PocketedPlateWithIsland),
            "prismatic-block" => Some(Self::PrismaticBlock),
            "pocketed-plate" => Some(Self::PocketedPlate),
            "through-hole-plate" => Some(Self::ThroughHolePlate),
            "deep-bore-plate" => Some(Self::DeepBorePlate),
            "threaded-bore-plate" => Some(Self::ThreadedBorePlate),
            "stepped-boss-plate" => Some(Self::SteppedBossPlate),
            "curved-dome" => Some(Self::CurvedDome),
            "bossed-curved-plate" => Some(Self::BossedCurvedPlate),
            "overhanging-roof" => Some(Self::OverhangingRoof),
            "stepped-shelf-wall" => Some(Self::SteppedShelfWall),
            "overhanging-t-flange" => Some(Self::OverhangingTFlange),
            "tall-overhanging-t-flange" => Some(Self::TallOverhangingTFlange),
            "overhanging-bridge" => Some(Self::OverhangingBridge),
            "prismatic-bracket" => Some(Self::PrismaticBracket),
            "overhang-flange" => Some(Self::OverhangFlange),
            "sloped-overhanging-wall" => Some(Self::SlopedOverhangingWall),
            "filleted-pocket-plate" => Some(Self::FilletedPocketPlate),
            "deep-filleted-pocket-plate" => Some(Self::DeepFilletedPocketPlate),
            "rotary-shaft" => Some(Self::RotaryShaft),
            "helical-flute-shaft" => Some(Self::HelicalFluteShaft),
            "lobed-rotary-shaft" => Some(Self::LobedRotaryShaft),
            "rotary-square-bar" => Some(Self::RotarySquareBar),
            "box-crankshaft" => Some(Self::BoxCrankshaft),
            "eccentric-crankshaft" => Some(Self::EccentricCrankshaft),
            "eccentric-void-shaft" => Some(Self::EccentricVoidShaft),
            "u-channel-bracket" => Some(Self::UChannelBracket),
            "stubbed-rotary-flat-bar" => Some(Self::StubbedRotaryFlatBar),
            "stepped-sloped-dome" => Some(Self::SteppedSlopedDome),
            "closed-cavity-mold" => Some(Self::ClosedCavityMold),
            "dual-boss-plate" => Some(Self::DualBossPlate),
            "torus-cone-fillet-housing" => Some(Self::TorusConeFilletHousing),
            "cylindrical-boss" => Some(Self::CylindricalBoss),
            _ => None,
        }
    }

    /// Canonical relative filename materialized on disk for CLI/GUI drivers.
    #[must_use]
    pub const fn default_file_name(self) -> &'static str {
        match self {
            Self::CircularDome => "circular_dome.stl",
            Self::HollowRing => "hollow_ring.stl",
            Self::ConcaveWaisted => "concave_waisted.stl",
            Self::OverhangingWall => "overhanging_wall.stl",
            Self::MachinedPlate => "machined_plate.step",
            Self::LShapedRaisedBoss => "l_shaped_boss.stl",
            Self::PocketedPlateWithIsland => "pocketed_plate_island.step",
            Self::PrismaticBlock => "prismatic_block.step",
            Self::PocketedPlate => "pocketed_plate.step",
            Self::ThroughHolePlate => "through_hole_plate.step",
            Self::DeepBorePlate => "deep_bore_plate.step",
            Self::ThreadedBorePlate => "threaded_bore_plate.step",
            Self::SteppedBossPlate => "stepped_boss_plate.step",
            Self::CurvedDome => "curved_dome.stl",
            Self::BossedCurvedPlate => "bossed_curved_plate.stl",
            Self::OverhangingRoof => "overhanging_roof.step",
            Self::SteppedShelfWall => "stepped_shelf_wall.step",
            Self::OverhangingTFlange => "overhanging_t_flange.stl",
            Self::TallOverhangingTFlange => "tall_overhanging_t_flange.stl",
            Self::OverhangingBridge => "overhanging_bridge.stl",
            Self::PrismaticBracket => "prismatic_bracket.step",
            Self::OverhangFlange => "overhang_flange.step",
            Self::SlopedOverhangingWall => "sloped_overhanging_wall.stl",
            Self::FilletedPocketPlate => "filleted_pocket_plate.step",
            Self::DeepFilletedPocketPlate => "deep_filleted_pocket_plate.step",
            Self::RotaryShaft => "rotary_shaft.stl",
            Self::HelicalFluteShaft => "helical_flute_shaft.stl",
            Self::LobedRotaryShaft => "lobed_rotary_shaft.stl",
            Self::RotarySquareBar => "rotary_square_bar.step",
            Self::BoxCrankshaft => "box_crankshaft.stl",
            Self::EccentricCrankshaft => "eccentric_crankshaft.stl",
            Self::EccentricVoidShaft => "eccentric_void_shaft.stl",
            Self::UChannelBracket => "u_channel_bracket.step",
            Self::StubbedRotaryFlatBar => "stubbed_rotary_flat_bar.step",
            Self::SteppedSlopedDome => "stepped_sloped_dome.stl",
            Self::ClosedCavityMold => "closed_cavity_mold.stl",
            Self::DualBossPlate => "dual_boss_plate.stl",
            Self::TorusConeFilletHousing => "torus_cone_fillet_housing.step",
            Self::CylindricalBoss => "cylindrical_boss.stl",
        }
    }

    /// File format produced by this archetype.
    #[must_use]
    pub const fn format(self) -> ModelFormat {
        match self {
            Self::MachinedPlate
            | Self::PocketedPlateWithIsland
            | Self::PrismaticBlock
            | Self::PocketedPlate
            | Self::ThroughHolePlate
            | Self::DeepBorePlate
            | Self::ThreadedBorePlate
            | Self::SteppedBossPlate
            | Self::OverhangingRoof
            | Self::SteppedShelfWall
            | Self::PrismaticBracket
            | Self::OverhangFlange
            | Self::FilletedPocketPlate
            | Self::DeepFilletedPocketPlate
            | Self::TorusConeFilletHousing
            | Self::RotarySquareBar
            | Self::UChannelBracket
            | Self::StubbedRotaryFlatBar => ModelFormat::Step,
            Self::CircularDome
            | Self::HollowRing
            | Self::ConcaveWaisted
            | Self::OverhangingWall
            | Self::LShapedRaisedBoss
            | Self::CurvedDome
            | Self::BossedCurvedPlate
            | Self::OverhangingTFlange
            | Self::TallOverhangingTFlange
            | Self::OverhangingBridge
            | Self::SlopedOverhangingWall
            | Self::RotaryShaft
            | Self::HelicalFluteShaft
            | Self::LobedRotaryShaft
            | Self::BoxCrankshaft
            | Self::EccentricCrankshaft
            | Self::EccentricVoidShaft
            | Self::SteppedSlopedDome
            | Self::ClosedCavityMold
            | Self::DualBossPlate
            | Self::CylindricalBoss => ModelFormat::Stl,
        }
    }
}

/// Generated circular through-hole descriptor in model XY coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThroughHoleDescriptor {
    pub center_xy: DVec2,
    pub radius_mm: f64,
}

/// Structured geometric metadata emitted alongside every procedurally generated model archetype
/// so downstream stock presets, boundaries, sketches, and `Then` assertions auto-size from exact
/// `GenCtx`-driven dimensions without duplicating magic numbers.
#[derive(Debug, Clone, Default)]
pub struct ModelFeatures {
    pub archetype: Option<ModelArchetype>,
    pub file_name: String,
    pub format: ModelFormat,
    pub min_mm: DVec3,
    pub max_mm: DVec3,
    pub size_mm: DVec3,

    pub outer_radius_mm: Option<f64>,
    pub inner_hole_radius_mm: Option<f64>,
    pub base_height_mm: Option<f64>,
    pub bay_depth_mm: Option<f64>,
    pub y_end_mm: Option<f64>,
    pub overhang_z_mm: Option<f64>,
    pub overhang_reach_mm: Option<f64>,
    pub boss_bounds_xy: Option<(DVec2, DVec2)>,
    pub deck_z_mm: Option<f64>,
    pub boss_top_z_mm: Option<f64>,
    pub l_arm_mm: Option<f64>,
    pub island_center_xy: Option<DVec2>,
    pub island_radius_mm: Option<f64>,
    pub pocket_bounds_xy: Option<(DVec2, DVec2)>,
    pub pocket_floor_z_mm: Option<f64>,
    pub pocket_margin_mm: Option<f64>,
    pub through_holes: Vec<ThroughHoleDescriptor>,
    /// Optional ISO thread specification `(major_d_mm, minor_d_mm, pitch_mm)` for threaded bore plates.
    pub thread_spec_mm: Option<(f64, f64, f64)>,
    /// Optional recommended bore endmill diameter for `DeepBorePlate`.
    pub bore_tool_d_mm: Option<f64>,
    /// Optional overhanging roof dimensions `(roof_half_x, stem_half_x, base_h, roof_bot_z, roof_top_z)` in model coordinates.
    pub overhang_roof_spec: Option<[f64; 5]>,
    /// Optional stepped shelf-wall dimensions `(wall_w, shelf_h, wall_h)` in model coordinates.
    pub stepped_wall_spec: Option<[f64; 3]>,
    /// Optional bridge half-width in Y for `OverhangingBridge`.
    pub bridge_half_y_mm: Option<f64>,
    /// Optional concave corner fillet radius for `FilletedPocketPlate` / `DeepFilletedPocketPlate`.
    pub fillet_radius_mm: Option<f64>,
    /// Optional concave fillet face ID for tool reach verification.
    pub fillet_face_id: Option<chip_cad::FaceId>,
    /// Optional pocket depth for `FilletedPocketPlate` / `DeepFilletedPocketPlate`.
    pub pocket_depth_mm: Option<f64>,
    /// Optional eccentric crankpin Y offset for `EccentricVoidShaft`.
    pub eccentric_pin_y_mm: Option<f64>,
    /// Optional U-channel bracket dimensions `[outer_half_x, channel_half_x, ly, floor_z, total_z]` in model coordinates.
    pub u_channel_spec: Option<[f64; 5]>,
    /// Optional rotary stubbed flat bar dimensions `[part_len_x, part_w_y, part_h_z, stub_len_x, cross_margin_y, top_cut_depth_z]`.
    pub rotary_stub_bar_spec: Option<[f64; 6]>,
    /// Optional stepped sloped dome dimensions `[r_base, r_mid, r_top, shelf_h, slope_h]` in model coordinates.
    pub stepped_dome_spec: Option<[f64; 5]>,
    /// Optional closed cavity mold dimensions `[outer_hx, outer_hy, inner_hx, inner_hy, div_hx, floor_z, total_z]` in model coordinates.
    pub closed_cavity_spec: Option<[f64; 7]>,
    /// Optional dual-boss plate dimensions `[plate_hx, plate_hy, sep_half, boss_hx, boss_hy, base_h, boss_h]` in model coordinates.
    pub dual_boss_spec: Option<[f64; 7]>,
}

impl ModelFeatures {
    /// Constructs a baseline [`ModelFeatures`] from an axis-aligned bounding box `[min_mm, max_mm]`.
    #[must_use]
    pub fn from_bounds(
        archetype: Option<ModelArchetype>,
        file_name: impl Into<String>,
        format: ModelFormat,
        min_mm: DVec3,
        max_mm: DVec3,
    ) -> Self {
        Self {
            archetype,
            file_name: file_name.into(),
            format,
            min_mm,
            max_mm,
            size_mm: max_mm - min_mm,
            ..Self::default()
        }
    }

    /// Returns the geometric center of the part AABB in model coordinates.
    #[must_use]
    pub fn center_mm(&self) -> DVec3 {
        0.5 * (self.min_mm + self.max_mm)
    }

    /// Returns the half-extents `(size_x / 2, size_y / 2)` of the part AABB.
    #[must_use]
    pub fn half_size_xy(&self) -> DVec2 {
        DVec2::new(0.5 * self.size_mm.x, 0.5 * self.size_mm.y)
    }
}

/// Adaptive fixture avoidance state carried on [`WorldCursor`] so fixture clearance & rapid
/// retract assertions read directly from contextual state without top-level `BddWorld` shadow slots.
#[derive(Debug, Clone, Default)]
pub struct AdaptiveFixtureContext {
    pub fixture_id: String,
    pub clearance_margin_mm: f64,
    pub tool_radius_mm: f64,
}

/// Active-slot cursor and semantic tag registry carried by `BddWorld` for composable contextual
/// BDD scenarios.
#[derive(Debug, Clone, Default)]
pub struct WorldCursor {
    pub active_model_id: Option<String>,
    pub active_setup_idx: Option<usize>,
    pub active_op_idx: Option<usize>,
    pub active_tool_id: Option<String>,
    pub active_sketch_idx: Option<usize>,
    pub active_fixture_idx: Option<usize>,
    pub target_machine_id: Option<String>,
    pub target_post_profile_id: Option<String>,
    pub adaptive_fixture: Option<AdaptiveFixtureContext>,
    pub fixture_clearance_mode: FixtureClearanceMode,
    pub pending_undo_target: Option<UndoTarget>,

    pub model_features: Option<ModelFeatures>,
    pub setup_tags: BTreeMap<SetupTag, usize>,
    pub op_tags: BTreeMap<OpTag, (usize, usize)>,
    pub op_params: BTreeMap<(usize, usize), OpContextParams>,
    pub sim_plan: ContextSimPlan,
    pub sim_config: UserSimConfig,
}

impl WorldCursor {
    /// Resets all active slots, tags, model features, per-op params, and simulation plan state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Returns the active setup index or a descriptive [`StepError::MissingState`].
    pub fn require_setup_idx(&self) -> Result<usize, StepError> {
        self.active_setup_idx.ok_or_else(|| {
            StepError::MissingState(
                "no active setup in WorldCursor; add a setup step before configuring operations or modifiers"
                    .to_string(),
            )
        })
    }

    /// Returns `(active_setup_idx, active_op_idx)` or a descriptive [`StepError::MissingState`].
    pub fn require_op_coords(&self) -> Result<(usize, usize), StepError> {
        let setup_idx = self.require_setup_idx()?;
        let op_idx = self.active_op_idx.ok_or_else(|| {
            StepError::MissingState(
                "no active operation in WorldCursor; add an operation step before applying operation modifiers"
                    .to_string(),
            )
        })?;
        Ok((setup_idx, op_idx))
    }

    /// Returns the recorded [`ModelFeatures`] or [`StepError::MissingState`].
    pub fn require_model_features(&self) -> Result<&ModelFeatures, StepError> {
        self.model_features.as_ref().ok_or_else(|| {
            StepError::MissingState(
                "no ModelFeatures recorded in WorldCursor; attach a 3D model archetype first"
                    .to_string(),
            )
        })
    }

    /// Associates semantic `tag` with `setup_idx`.
    pub fn tag_setup(&mut self, tag: SetupTag, setup_idx: usize) {
        self.setup_tags.insert(tag, setup_idx);
    }

    /// Looks up the setup index bound to `tag`.
    pub fn setup_by_tag(&self, tag: SetupTag) -> Result<usize, StepError> {
        self.setup_tags.get(&tag).copied().ok_or_else(|| {
            StepError::MissingState(format!("no setup tagged with SetupTag::{tag:?}"))
        })
    }

    /// Associates semantic `tag` with `(setup_idx, op_idx)`.
    pub fn tag_op(&mut self, tag: OpTag, setup_idx: usize, op_idx: usize) {
        self.op_tags.insert(tag, (setup_idx, op_idx));
    }

    /// Associates semantic `tag` with the currently active operation.
    pub fn tag_active_op(&mut self, tag: OpTag) -> Result<(usize, usize), StepError> {
        let coords = self.require_op_coords()?;
        self.op_tags.insert(tag, coords);
        Ok(coords)
    }

    /// Looks up `(setup_idx, op_idx)` bound to `tag`.
    pub fn op_by_tag(&self, tag: OpTag) -> Result<(usize, usize), StepError> {
        self.op_tags.get(&tag).copied().ok_or_else(|| {
            StepError::MissingState(format!("no operation tagged with OpTag::{tag:?}"))
        })
    }

    /// Stores `params` for operation coordinates `(setup_idx, op_idx)`.
    pub fn set_op_params(&mut self, coords: (usize, usize), params: OpContextParams) {
        self.op_params.insert(coords, params);
    }

    /// Returns a mutable reference to the [`OpContextParams`] for `coords` (inserting defaults if absent).
    pub fn op_params_mut(&mut self, coords: (usize, usize)) -> &mut OpContextParams {
        self.op_params.entry(coords).or_default()
    }

    /// Returns a mutable reference to the [`OpContextParams`] for the currently active operation.
    pub fn active_op_params_mut(&mut self) -> Result<&mut OpContextParams, StepError> {
        let coords = self.require_op_coords()?;
        Ok(self.op_params.entry(coords).or_default())
    }

    /// Returns the [`OpContextParams`] for `coords`, if recorded.
    #[must_use]
    pub fn op_params(&self, coords: (usize, usize)) -> Option<&OpContextParams> {
        self.op_params.get(&coords)
    }

    /// Resolves `tag` and returns its [`OpContextParams`], or [`StepError::MissingState`].
    pub fn op_params_by_tag(&self, tag: OpTag) -> Result<&OpContextParams, StepError> {
        let coords = self.op_by_tag(tag)?;
        self.op_params.get(&coords).ok_or_else(|| {
            StepError::MissingState(format!(
                "no OpContextParams recorded for OpTag::{tag:?} at {coords:?}"
            ))
        })
    }
}
