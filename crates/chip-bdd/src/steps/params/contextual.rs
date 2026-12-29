//! Strictly `kebab-case` closed-set [`StepParam`] domain enums for composable contextual BDD
//! `Given` step templates (contextual composition, per the behavior testing rules).
//!
//! Every enum is registered via [`StepRegistry::register_param`] so `validate_templates()`
//! mechanically enforces `^[a-z0-9]+(-[a-z0-9]+)*$` tokens globally with zero unused variants.

use chip_cam::OperationKind;

use crate::{
    builders::world_context::{
        ContextCutterClass, ContextFaultSpec, ContextFixtureSpec, ContextKeepoutSpec,
        ContextMachineClass, ContextSetupKind, ContextStockPreset,
    },
    context::ModelArchetype,
    registry::StepRegistry,
    template::StepParam,
};

/// Registers every contextual `kebab-case` [`StepParam`] domain enum on `reg`.
pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<ModelArchetype>();
    reg.register_param::<SetupKind>();
    reg.register_param::<StockPreset>();
    reg.register_param::<CutterClass>();
    reg.register_param::<CamOpKind>();
    reg.register_param::<BoundaryMode>();
    reg.register_param::<BoundaryContainmentModifier>();
    reg.register_param::<BoundaryRegionModifier>();
    reg.register_param::<Adaptive3DRoughingModifier>();
    reg.register_param::<WaterlinePassModifier>();
    reg.register_param::<FinishingPassModifier>();
    reg.register_param::<PocketBoundaryModifier>();
    reg.register_param::<PocketStrategyModifier>();
    reg.register_param::<PocketFinishAndRestModifier>();
    reg.register_param::<ContourAndAllowanceModifier>();
    reg.register_param::<VCarveAndSetupRegionModifier>();
    reg.register_param::<DrillingThreadingModifier>();
    reg.register_param::<UndercutDeburrModifier>();
    reg.register_param::<GrooveAndDovetailModifier>();
    reg.register_param::<RotaryIndexedModifier>();
    reg.register_param::<RotaryWrappedModifier>();
    reg.register_param::<CavityEntryMode>();
    reg.register_param::<FixturePreset>();
    reg.register_param::<KeepoutPreset>();
    reg.register_param::<MachineClass>();
    reg.register_param::<SimFaultMode>();
}

// ── ModelArchetype ───────────────────────────────────────────────────────────────────────────────

impl StepParam for ModelArchetype {
    const TYPE_NAME: &'static str = "ModelArchetype";
    const VARIANTS: &'static [&'static str] = &[
        "circular-dome",
        "hollow-ring",
        "concave-waisted",
        "overhanging-wall",
        "machined-plate",
        "l-shaped-raised-boss",
        "pocketed-plate-with-island",
        "prismatic-block",
        "pocketed-plate",
        "through-hole-plate",
        "deep-bore-plate",
        "threaded-bore-plate",
        "stepped-boss-plate",
        "curved-dome",
        "bossed-curved-plate",
        "overhanging-roof",
        "stepped-shelf-wall",
        "overhanging-t-flange",
        "tall-overhanging-t-flange",
        "overhanging-bridge",
        "prismatic-bracket",
        "overhang-flange",
        "sloped-overhanging-wall",
        "filleted-pocket-plate",
        "deep-filleted-pocket-plate",
        "rotary-shaft",
        "helical-flute-shaft",
        "lobed-rotary-shaft",
        "rotary-square-bar",
        "box-crankshaft",
        "eccentric-crankshaft",
        "eccentric-void-shaft",
        "u-channel-bracket",
        "stubbed-rotary-flat-bar",
        "stepped-sloped-dome",
        "closed-cavity-mold",
        "dual-boss-plate",
        "torus-cone-fillet-housing",
        "cylindrical-boss",
    ];

    fn parse(token: &str) -> Option<Self> {
        Self::from_kebab_str(token)
    }
}

// ── SetupKind ────────────────────────────────────────────────────────────────────────────────────

/// Axis/workflow kind for contextual setup steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupKind {
    ThreeAxis,
    Pure2D,
    FourAxisRotary,
    TwoLinearPlusRotary,
    Indexed3Plus1,
}

impl SetupKind {
    #[must_use]
    pub const fn to_context(self) -> ContextSetupKind {
        match self {
            Self::ThreeAxis => ContextSetupKind::ThreeAxis,
            Self::Pure2D => ContextSetupKind::Pure2D,
            Self::FourAxisRotary => ContextSetupKind::FourAxisRotary,
            Self::TwoLinearPlusRotary => ContextSetupKind::TwoLinearPlusRotary,
            Self::Indexed3Plus1 => ContextSetupKind::Indexed3Plus1,
        }
    }
}

impl StepParam for SetupKind {
    const TYPE_NAME: &'static str = "SetupKind";
    const VARIANTS: &'static [&'static str] = &[
        "3-axis",
        "pure-2d",
        "4-axis-rotary",
        "2-linear-plus-rotary",
        "indexed-3-plus-1",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3-axis" => Some(Self::ThreeAxis),
            "pure-2d" => Some(Self::Pure2D),
            "4-axis-rotary" => Some(Self::FourAxisRotary),
            "2-linear-plus-rotary" => Some(Self::TwoLinearPlusRotary),
            "indexed-3-plus-1" => Some(Self::Indexed3Plus1),
            _ => None,
        }
    }
}

// ── StockPreset ──────────────────────────────────────────────────────────────────────────────────

/// Auto-sized stock geometry preset for contextual setup steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockPreset {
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

impl StockPreset {
    #[must_use]
    pub const fn to_context(self) -> ContextStockPreset {
        match self {
            Self::RectangularBox => ContextStockPreset::RectangularBox,
            Self::ExtendedRectangularBox => ContextStockPreset::ExtendedRectangularBox,
            Self::FacingAllowanceBox => ContextStockPreset::FacingAllowanceBox,
            Self::ExactModelBox => ContextStockPreset::ExactModelBox,
            Self::Cylindrical => ContextStockPreset::Cylindrical,
            Self::DeepRectangularBox => ContextStockPreset::DeepRectangularBox,
            Self::RectangularBoxRotary => ContextStockPreset::RectangularBoxRotary,
            Self::TwoSidedAllowanceBox => ContextStockPreset::TwoSidedAllowanceBox,
            Self::Flipped180CarryoverBox => ContextStockPreset::Flipped180CarryoverBox,
            Self::Indexed90CarryoverBox => ContextStockPreset::Indexed90CarryoverBox,
            Self::CarryoverBox => ContextStockPreset::CarryoverBox,
            Self::OversizedForMachineTravel => ContextStockPreset::OversizedForMachineTravel,
            Self::FixturePlateBox => ContextStockPreset::FixturePlateBox,
            Self::FixturePlateFlipBox => ContextStockPreset::FixturePlateFlipBox,
            Self::ViseCapacityBox => ContextStockPreset::ViseCapacityBox,
            Self::OversizedViseBox => ContextStockPreset::OversizedViseBox,
            Self::ThroughCutBox => ContextStockPreset::ThroughCutBox,
            Self::RiserBlockBox => ContextStockPreset::RiserBlockBox,
            Self::CylindricalBarX => ContextStockPreset::CylindricalBarX,
            Self::ArbitraryOrientationBox => ContextStockPreset::ArbitraryOrientationBox,
        }
    }
}

impl StepParam for StockPreset {
    const TYPE_NAME: &'static str = "StockPreset";
    const VARIANTS: &'static [&'static str] = &[
        "rectangular-box",
        "extended-rectangular-box",
        "facing-allowance-box",
        "exact-model-box",
        "cylindrical",
        "deep-rectangular-box",
        "rectangular-box-rotary",
        "two-sided-allowance-box",
        "flipped-180-carryover-box",
        "indexed-90-carryover-box",
        "carryover-box",
        "oversized-for-machine-travel",
        "fixture-plate-box",
        "fixture-plate-flip-box",
        "vise-capacity-box",
        "oversized-vise-box",
        "through-cut-box",
        "riser-block-box",
        "cylindrical-bar-x",
        "arbitrary-orientation-box",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular-box" => Some(Self::RectangularBox),
            "extended-rectangular-box" => Some(Self::ExtendedRectangularBox),
            "facing-allowance-box" => Some(Self::FacingAllowanceBox),
            "exact-model-box" => Some(Self::ExactModelBox),
            "cylindrical" => Some(Self::Cylindrical),
            "deep-rectangular-box" => Some(Self::DeepRectangularBox),
            "rectangular-box-rotary" => Some(Self::RectangularBoxRotary),
            "two-sided-allowance-box" => Some(Self::TwoSidedAllowanceBox),
            "flipped-180-carryover-box" => Some(Self::Flipped180CarryoverBox),
            "indexed-90-carryover-box" => Some(Self::Indexed90CarryoverBox),
            "carryover-box" => Some(Self::CarryoverBox),
            "oversized-for-machine-travel" => Some(Self::OversizedForMachineTravel),
            "fixture-plate-box" => Some(Self::FixturePlateBox),
            "fixture-plate-flip-box" => Some(Self::FixturePlateFlipBox),
            "vise-capacity-box" => Some(Self::ViseCapacityBox),
            "oversized-vise-box" => Some(Self::OversizedViseBox),
            "through-cut-box" => Some(Self::ThroughCutBox),
            "riser-block-box" => Some(Self::RiserBlockBox),
            "cylindrical-bar-x" => Some(Self::CylindricalBarX),
            "arbitrary-orientation-box" => Some(Self::ArbitraryOrientationBox),
            _ => None,
        }
    }
}

// ── CutterClass ──────────────────────────────────────────────────────────────────────────────────

/// Semantic cutter equivalence class for contextual operation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutterClass {
    FlatEndmill,
    BullNose,
    BallNose,
    SmallerBallNose,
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

impl CutterClass {
    #[must_use]
    pub const fn to_context(self) -> ContextCutterClass {
        match self {
            Self::FlatEndmill => ContextCutterClass::FlatEndmill,
            Self::BullNose => ContextCutterClass::BullNose,
            Self::BallNose => ContextCutterClass::BallEndmill,
            Self::SmallerBallNose => ContextCutterClass::SmallerBallEndmill,
            Self::ChamferMill => ContextCutterClass::ChamferMill,
            Self::VBit => ContextCutterClass::VBit,
            Self::TwistDrill => ContextCutterClass::TwistDrill,
            Self::LargerTwistDrill => ContextCutterClass::LargerTwistDrill,
            Self::ThreadMill => ContextCutterClass::ThreadMill,
            Self::PitchMismatchedThreadMill => ContextCutterClass::PitchMismatchedThreadMill,
            Self::OversizedThreadMill => ContextCutterClass::OversizedThreadMill,
            Self::Lollipop => ContextCutterClass::Lollipop,
            Self::SlotMill => ContextCutterClass::SlotMill,
            Self::WideNeckSlotMill => ContextCutterClass::WideNeckSlotMill,
            Self::DovetailCutter => ContextCutterClass::DovetailCutter,
            Self::MismatchedAngleDovetailCutter => {
                ContextCutterClass::MismatchedAngleDovetailCutter
            }
            Self::LargerFlatEndmill => ContextCutterClass::LargerFlatEndmill,
            Self::SmallerFlatEndmill => ContextCutterClass::SmallerFlatEndmill,
            Self::ShortStickoutEndmill => ContextCutterClass::ShortStickoutEndmill,
            Self::ShortFluteEndmill => ContextCutterClass::ShortFluteEndmill,
            Self::ReducedFluteWiderShank => ContextCutterClass::ReducedFluteWiderShank,
            Self::LimitedStickout => ContextCutterClass::LimitedStickout,
            Self::FaceMill => ContextCutterClass::FaceMill,
            Self::SpotDrill => ContextCutterClass::SpotDrill,
        }
    }
}

impl StepParam for CutterClass {
    const TYPE_NAME: &'static str = "CutterClass";
    const VARIANTS: &'static [&'static str] = &[
        "flat-endmill",
        "bull-nose",
        "ball-nose",
        "smaller-ball-nose",
        "chamfer-mill",
        "v-bit",
        "twist-drill",
        "larger-twist-drill",
        "thread-mill",
        "pitch-mismatched-thread-mill",
        "oversized-thread-mill",
        "lollipop",
        "slot-mill",
        "wide-neck-slot-mill",
        "dovetail-cutter",
        "mismatched-angle-dovetail-cutter",
        "larger-flat-endmill",
        "smaller-flat-endmill",
        "short-stickout-endmill",
        "short-flute-endmill",
        "reduced-flute-wider-shank",
        "limited-stickout",
        "face-mill",
        "spot-drill",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flat-endmill" => Some(Self::FlatEndmill),
            "bull-nose" => Some(Self::BullNose),
            "ball-nose" => Some(Self::BallNose),
            "smaller-ball-nose" => Some(Self::SmallerBallNose),
            "chamfer-mill" => Some(Self::ChamferMill),
            "v-bit" => Some(Self::VBit),
            "twist-drill" => Some(Self::TwistDrill),
            "larger-twist-drill" => Some(Self::LargerTwistDrill),
            "thread-mill" => Some(Self::ThreadMill),
            "pitch-mismatched-thread-mill" => Some(Self::PitchMismatchedThreadMill),
            "oversized-thread-mill" => Some(Self::OversizedThreadMill),
            "lollipop" => Some(Self::Lollipop),
            "slot-mill" => Some(Self::SlotMill),
            "wide-neck-slot-mill" => Some(Self::WideNeckSlotMill),
            "dovetail-cutter" => Some(Self::DovetailCutter),
            "mismatched-angle-dovetail-cutter" => Some(Self::MismatchedAngleDovetailCutter),
            "larger-flat-endmill" => Some(Self::LargerFlatEndmill),
            "smaller-flat-endmill" => Some(Self::SmallerFlatEndmill),
            "short-stickout-endmill" => Some(Self::ShortStickoutEndmill),
            "short-flute-endmill" => Some(Self::ShortFluteEndmill),
            "reduced-flute-wider-shank" => Some(Self::ReducedFluteWiderShank),
            "limited-stickout" => Some(Self::LimitedStickout),
            "face-mill" => Some(Self::FaceMill),
            "spot-drill" => Some(Self::SpotDrill),
            _ => None,
        }
    }
}

// ── CamOpKind ────────────────────────────────────────────────────────────────────────────────────

/// CAM operation strategy kind for contextual operation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamOpKind {
    Parallel3D,
    Scallop3D,
    Pencil3D,
    Adaptive3D,
    Waterline3D,
    Facing,
    Undercut3D,
    SlotUndercut,
    Dovetail,
    Deburr3D,
    Pocket2D,
    Adaptive2D,
    Contour2D,
    Drilling,
    HelicalBore,
    HelicalThreadMill,
    EdgeChamfer,
    CurveTrace,
    VCarve,
    Rotary2Linear,
    Rotary4AxisSim,
    RotaryWrap,
}

impl CamOpKind {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Parallel3D => OperationKind::Parallel3D,
            Self::Scallop3D => OperationKind::Scallop3D,
            Self::Pencil3D => OperationKind::Pencil3D,
            Self::Adaptive3D => OperationKind::Adaptive3D,
            Self::Waterline3D => OperationKind::Waterline3D,
            Self::Facing => OperationKind::Facing,
            Self::Undercut3D => OperationKind::Undercut3D,
            Self::SlotUndercut => OperationKind::SlotUndercut,
            Self::Dovetail => OperationKind::Dovetail,
            Self::Deburr3D => OperationKind::Deburr3D,
            Self::Pocket2D | Self::Adaptive2D | Self::RotaryWrap => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::Drilling | Self::HelicalBore => OperationKind::DrillBore,
            Self::HelicalThreadMill => OperationKind::ThreadMill,
            Self::EdgeChamfer | Self::CurveTrace => OperationKind::ChamferTrace,
            Self::VCarve => OperationKind::VCarve,
            Self::Rotary2Linear => OperationKind::Rotary2Linear,
            Self::Rotary4AxisSim => OperationKind::Rotary4AxisSim,
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Parallel3D => "3D Parallel",
            Self::Scallop3D => "3D Scallop",
            Self::Pencil3D => "3D Pencil",
            Self::Adaptive3D => "3D Adaptive",
            Self::Waterline3D => "3D Waterline",
            Self::Facing => "Facing",
            Self::Undercut3D => "3D Undercut",
            Self::SlotUndercut => "T-Slot Undercut",
            Self::Dovetail => "Dovetail Undercut",
            Self::Deburr3D => "3D Edge Deburring",
            Self::Pocket2D => "2D Pocket",
            Self::Adaptive2D => "2D Adaptive",
            Self::Contour2D => "2D Contour",
            Self::Drilling => "Drilling",
            Self::HelicalBore => "Helical Bore",
            Self::HelicalThreadMill => "Helical Thread Mill",
            Self::EdgeChamfer => "Edge Chamfer",
            Self::CurveTrace => "Curve Trace",
            Self::VCarve => "V-Carve",
            Self::Rotary2Linear => "Rotary 2-Linear",
            Self::Rotary4AxisSim => "Simultaneous 4-Axis",
            Self::RotaryWrap => "Rotary Wrap",
        }
    }
}

impl StepParam for CamOpKind {
    const TYPE_NAME: &'static str = "CamOpKind";
    const VARIANTS: &'static [&'static str] = &[
        "3d-parallel",
        "3d-scallop",
        "3d-pencil",
        "3d-adaptive",
        "3d-waterline",
        "facing",
        "3d-undercut",
        "slot-undercut",
        "dovetail",
        "3d-edge-deburring",
        "2d-pocket",
        "2d-adaptive",
        "2d-contour",
        "drilling",
        "helical-bore",
        "helical-thread-mill",
        "edge-chamfer",
        "curve-trace",
        "v-carve",
        "rotary-2-linear",
        "rotary-4-axis-sim",
        "rotary-wrap",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3d-parallel" => Some(Self::Parallel3D),
            "3d-scallop" => Some(Self::Scallop3D),
            "3d-pencil" => Some(Self::Pencil3D),
            "3d-adaptive" => Some(Self::Adaptive3D),
            "3d-waterline" => Some(Self::Waterline3D),
            "facing" => Some(Self::Facing),
            "3d-undercut" => Some(Self::Undercut3D),
            "slot-undercut" => Some(Self::SlotUndercut),
            "dovetail" => Some(Self::Dovetail),
            "3d-edge-deburring" => Some(Self::Deburr3D),
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-adaptive" => Some(Self::Adaptive2D),
            "2d-contour" => Some(Self::Contour2D),
            "drilling" => Some(Self::Drilling),
            "helical-bore" => Some(Self::HelicalBore),
            "helical-thread-mill" => Some(Self::HelicalThreadMill),
            "edge-chamfer" => Some(Self::EdgeChamfer),
            "curve-trace" => Some(Self::CurveTrace),
            "v-carve" => Some(Self::VCarve),
            "rotary-2-linear" => Some(Self::Rotary2Linear),
            "rotary-4-axis-sim" => Some(Self::Rotary4AxisSim),
            "rotary-wrap" => Some(Self::RotaryWrap),
            _ => None,
        }
    }
}

// ── BoundaryMode ─────────────────────────────────────────────────────────────────────────────────

/// 3D machining boundary mode applied to the active contextual operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryMode {
    StockBox,
    ModelSilhouette,
    ModelBoundingBox,
    SelectedRegion,
}

impl StepParam for BoundaryMode {
    const TYPE_NAME: &'static str = "BoundaryMode";
    const VARIANTS: &'static [&'static str] = &[
        "stock-box",
        "model-silhouette",
        "model-bounding-box",
        "selected-region",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-box" => Some(Self::StockBox),
            "model-silhouette" => Some(Self::ModelSilhouette),
            "model-bounding-box" => Some(Self::ModelBoundingBox),
            "selected-region" => Some(Self::SelectedRegion),
            _ => None,
        }
    }
}

// ── BoundaryContainmentModifier ──────────────────────────────────────────────────────────────────

/// Boundary containment and offset modifier applied to the active operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryContainmentModifier {
    ToolInside,
    ToolCenter,
    ToolOutside,
    NegativeOffset,
    NoContours,
    SignedPerSideOffsets,
    CollapsedNegativeOffsets,
}

impl StepParam for BoundaryContainmentModifier {
    const TYPE_NAME: &'static str = "BoundaryContainmentModifier";
    const VARIANTS: &'static [&'static str] = &[
        "tool-inside",
        "tool-center",
        "tool-outside",
        "negative-offset",
        "no-contours",
        "signed-per-side-offsets",
        "collapsed-negative-offsets",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-inside" => Some(Self::ToolInside),
            "tool-center" => Some(Self::ToolCenter),
            "tool-outside" => Some(Self::ToolOutside),
            "negative-offset" => Some(Self::NegativeOffset),
            "no-contours" => Some(Self::NoContours),
            "signed-per-side-offsets" => Some(Self::SignedPerSideOffsets),
            "collapsed-negative-offsets" => Some(Self::CollapsedNegativeOffsets),
            _ => None,
        }
    }
}

// ── BoundaryRegionModifier ───────────────────────────────────────────────────────────────────────

/// Boundary silhouette hole-filling or selected-region geometry modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoundaryRegionModifier {
    FilledThroughHoles,
    UnfilledThroughHoles,
    HalfPartRegion,
    LShapedDeckAroundBoss,
    InsetBossRegion,
}

impl StepParam for BoundaryRegionModifier {
    const TYPE_NAME: &'static str = "BoundaryRegionModifier";
    const VARIANTS: &'static [&'static str] = &[
        "filled-through-holes",
        "unfilled-through-holes",
        "half-part-region",
        "l-shaped-deck-around-boss",
        "inset-boss-region",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "filled-through-holes" => Some(Self::FilledThroughHoles),
            "unfilled-through-holes" => Some(Self::UnfilledThroughHoles),
            "half-part-region" => Some(Self::HalfPartRegion),
            "l-shaped-deck-around-boss" => Some(Self::LShapedDeckAroundBoss),
            "inset-boss-region" => Some(Self::InsetBossRegion),
            _ => None,
        }
    }
}

// ── Adaptive3DRoughingModifier ───────────────────────────────────────────────────────────────────

/// 3D Adaptive roughing pass modifier applied to the active contextual operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adaptive3DRoughingModifier {
    CoarseOnlyNoFlatsAdaptive3D,
    FineStepupAndDetectFlatsAdaptive3D,
    EnclosedCavityHelicalFullClearance,
    FullClearingAdaptive3D,
    AnalyticalPreviousToolRestAdaptive3D,
}

impl StepParam for Adaptive3DRoughingModifier {
    const TYPE_NAME: &'static str = "Adaptive3DRoughingModifier";
    const VARIANTS: &'static [&'static str] = &[
        "coarse-only-no-flats-adaptive-3d",
        "fine-stepup-and-detect-flats-adaptive-3d",
        "enclosed-cavity-helical-full-clearance",
        "full-clearing-adaptive-3d",
        "analytical-previous-tool-rest-adaptive-3d",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "coarse-only-no-flats-adaptive-3d" => Some(Self::CoarseOnlyNoFlatsAdaptive3D),
            "fine-stepup-and-detect-flats-adaptive-3d" => {
                Some(Self::FineStepupAndDetectFlatsAdaptive3D)
            }
            "enclosed-cavity-helical-full-clearance" => {
                Some(Self::EnclosedCavityHelicalFullClearance)
            }
            "full-clearing-adaptive-3d" => Some(Self::FullClearingAdaptive3D),
            "analytical-previous-tool-rest-adaptive-3d" => {
                Some(Self::AnalyticalPreviousToolRestAdaptive3D)
            }
            _ => None,
        }
    }
}

// ── WaterlinePassModifier ────────────────────────────────────────────────────────────────────────

/// 3D Waterline stepdown, slope, and ordering pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterlinePassModifier {
    UniformStepdownNoFlats,
    AdaptiveCuspAndDetectFlats,
    UniformEvenStepdown,
    UniformUnevenStepdown,
    SteepWallsOnly,
    ExcludedSlopeBand,
    ByLevelClimb,
    ByDepthRegionConventional,
}

impl StepParam for WaterlinePassModifier {
    const TYPE_NAME: &'static str = "WaterlinePassModifier";
    const VARIANTS: &'static [&'static str] = &[
        "uniform-stepdown-no-flats-waterline",
        "adaptive-cusp-and-detect-flats-waterline",
        "uniform-even-stepdown-waterline",
        "uniform-uneven-stepdown-waterline",
        "steep-walls-only-waterline",
        "excluded-slope-band-waterline",
        "by-level-climb-waterline",
        "by-depth-region-conventional-waterline",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "uniform-stepdown-no-flats-waterline" => Some(Self::UniformStepdownNoFlats),
            "adaptive-cusp-and-detect-flats-waterline" => Some(Self::AdaptiveCuspAndDetectFlats),
            "uniform-even-stepdown-waterline" => Some(Self::UniformEvenStepdown),
            "uniform-uneven-stepdown-waterline" => Some(Self::UniformUnevenStepdown),
            "steep-walls-only-waterline" => Some(Self::SteepWallsOnly),
            "excluded-slope-band-waterline" => Some(Self::ExcludedSlopeBand),
            "by-level-climb-waterline" => Some(Self::ByLevelClimb),
            "by-depth-region-conventional-waterline" => Some(Self::ByDepthRegionConventional),
            _ => None,
        }
    }
}

// ── FinishingPassModifier ────────────────────────────────────────────────────────────────────────

/// 3D surface finishing, gouge-tolerance, lifecycle, and feed-optimization pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinishingPassModifier {
    WaterlineRampedWithStockAllowance,
    PositiveGougeTolerance,
    LifecyclePregeneratedExtra,
    CornerAndConcaveArcPocket,
    AggressiveLowPowerCut,
    PencilValleyCleanupFromReference,
    ParallelCrossPassOneWayClimbSlope,
    ScallopConstantCuspInsideOut,
}

impl StepParam for FinishingPassModifier {
    const TYPE_NAME: &'static str = "FinishingPassModifier";
    const VARIANTS: &'static [&'static str] = &[
        "waterline-ramped-with-stock-allowance",
        "positive-gouge-tolerance",
        "lifecycle-pregenerated-extra",
        "corner-and-concave-arc-pocket",
        "aggressive-low-power-cut",
        "pencil-valley-cleanup-from-reference",
        "parallel-cross-pass-one-way-climb-slope",
        "scallop-constant-cusp-inside-out",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "waterline-ramped-with-stock-allowance" => {
                Some(Self::WaterlineRampedWithStockAllowance)
            }
            "positive-gouge-tolerance" => Some(Self::PositiveGougeTolerance),
            "lifecycle-pregenerated-extra" => Some(Self::LifecyclePregeneratedExtra),
            "corner-and-concave-arc-pocket" => Some(Self::CornerAndConcaveArcPocket),
            "aggressive-low-power-cut" => Some(Self::AggressiveLowPowerCut),
            "pencil-valley-cleanup-from-reference" => Some(Self::PencilValleyCleanupFromReference),
            "parallel-cross-pass-one-way-climb-slope" => {
                Some(Self::ParallelCrossPassOneWayClimbSlope)
            }
            "scallop-constant-cusp-inside-out" => Some(Self::ScallopConstantCuspInsideOut),
            _ => None,
        }
    }
}

// ── PocketBoundaryModifier ───────────────────────────────────────────────────────────────────────

/// 2D pocket outer-boundary, boss, and cavity geometry pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PocketBoundaryModifier {
    ClosedOuterBoundary,
    OpenOuterBoundary,
    InsideOutIslandSliver,
    EnclosedHelicalPocket,
    OutsideBossToStock,
    UndersizedNarrowPocket,
    WideInsideOutPocket,
    SharpCornerPocket,
}

impl StepParam for PocketBoundaryModifier {
    const TYPE_NAME: &'static str = "PocketBoundaryModifier";
    const VARIANTS: &'static [&'static str] = &[
        "closed-outer-boundary",
        "open-outer-boundary",
        "inside-out-island-sliver",
        "enclosed-helical-pocket",
        "outside-boss-to-stock",
        "undersized-narrow-pocket",
        "wide-inside-out-pocket",
        "sharp-corner-pocket",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "closed-outer-boundary" => Some(Self::ClosedOuterBoundary),
            "open-outer-boundary" => Some(Self::OpenOuterBoundary),
            "inside-out-island-sliver" => Some(Self::InsideOutIslandSliver),
            "enclosed-helical-pocket" => Some(Self::EnclosedHelicalPocket),
            "outside-boss-to-stock" => Some(Self::OutsideBossToStock),
            "undersized-narrow-pocket" => Some(Self::UndersizedNarrowPocket),
            "wide-inside-out-pocket" => Some(Self::WideInsideOutPocket),
            "sharp-corner-pocket" => Some(Self::SharpCornerPocket),
            _ => None,
        }
    }
}

// ── PocketStrategyModifier ───────────────────────────────────────────────────────────────────────

/// 2D pocket clearing pattern and adaptive engagement strategy modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PocketStrategyModifier {
    OpenChannelContourParallel,
    OpenChannelZigZag,
    OpenChannelAdaptive,
    ZigZagAxisAlignedPocket,
    ZigZagAngledPocket,
    AdaptiveClimbWithChipThinning,
    AdaptiveConventionalWithoutChipThinning,
    AdaptiveBothWaysWithMicroLift,
}

impl StepParam for PocketStrategyModifier {
    const TYPE_NAME: &'static str = "PocketStrategyModifier";
    const VARIANTS: &'static [&'static str] = &[
        "open-channel-contour-parallel",
        "open-channel-zig-zag",
        "open-channel-adaptive",
        "zig-zag-axis-aligned-pocket",
        "zig-zag-angled-pocket",
        "adaptive-climb-with-chip-thinning",
        "adaptive-conventional-without-chip-thinning",
        "adaptive-both-ways-with-micro-lift",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "open-channel-contour-parallel" => Some(Self::OpenChannelContourParallel),
            "open-channel-zig-zag" => Some(Self::OpenChannelZigZag),
            "open-channel-adaptive" => Some(Self::OpenChannelAdaptive),
            "zig-zag-axis-aligned-pocket" => Some(Self::ZigZagAxisAlignedPocket),
            "zig-zag-angled-pocket" => Some(Self::ZigZagAngledPocket),
            "adaptive-climb-with-chip-thinning" => Some(Self::AdaptiveClimbWithChipThinning),
            "adaptive-conventional-without-chip-thinning" => {
                Some(Self::AdaptiveConventionalWithoutChipThinning)
            }
            "adaptive-both-ways-with-micro-lift" => Some(Self::AdaptiveBothWaysWithMicroLift),
            _ => None,
        }
    }
}

// ── PocketFinishAndRestModifier ──────────────────────────────────────────────────────────────────

/// 2D pocket wall-finishing, multi-depth retract, rest-machining, and edge-case modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PocketFinishAndRestModifier {
    PocketWithWallFinishLeadsAndAllowance,
    PocketWithoutWallFinish,
    EvenStepdownMinimumRetractPocket,
    UnevenStepdownFullClearancePocket,
    AnalyticalPreviousToolRestPocket,
    EmptySelectionPocket,
    OversizedStepoverPocket,
}

impl StepParam for PocketFinishAndRestModifier {
    const TYPE_NAME: &'static str = "PocketFinishAndRestModifier";
    const VARIANTS: &'static [&'static str] = &[
        "pocket-with-wall-finish-leads-and-allowance",
        "pocket-without-wall-finish",
        "even-stepdown-minimum-retract-pocket",
        "uneven-stepdown-full-clearance-pocket",
        "analytical-previous-tool-rest-pocket",
        "empty-selection-pocket",
        "oversized-stepover-pocket",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "pocket-with-wall-finish-leads-and-allowance" => {
                Some(Self::PocketWithWallFinishLeadsAndAllowance)
            }
            "pocket-without-wall-finish" => Some(Self::PocketWithoutWallFinish),
            "even-stepdown-minimum-retract-pocket" => Some(Self::EvenStepdownMinimumRetractPocket),
            "uneven-stepdown-full-clearance-pocket" => {
                Some(Self::UnevenStepdownFullClearancePocket)
            }
            "analytical-previous-tool-rest-pocket" => Some(Self::AnalyticalPreviousToolRestPocket),
            "empty-selection-pocket" => Some(Self::EmptySelectionPocket),
            "oversized-stepover-pocket" => Some(Self::OversizedStepoverPocket),
            _ => None,
        }
    }
}

// ── ContourAndAllowanceModifier ──────────────────────────────────────────────────────────────────

/// 2D contour profile, seam-tab, open-chain extension, and stock-to-leave/rest pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContourAndAllowanceModifier {
    RadialStockToLeave,
    RestMachiningFromPrevious,
    OpenChainTangentialExtension,
    ClipToStockBounds,
    OuterPerimeterProfile,
    RoughingAndFinishingPasses,
    AutomaticSeamTabs,
    AcuteCornerContour,
}

impl StepParam for ContourAndAllowanceModifier {
    const TYPE_NAME: &'static str = "ContourAndAllowanceModifier";
    const VARIANTS: &'static [&'static str] = &[
        "radial-stock-to-leave",
        "rest-machining-from-previous",
        "open-chain-tangential-extension",
        "clip-to-stock-bounds",
        "outer-perimeter-profile",
        "roughing-and-finishing-passes",
        "automatic-seam-tabs",
        "acute-corner-contour",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "radial-stock-to-leave" => Some(Self::RadialStockToLeave),
            "rest-machining-from-previous" => Some(Self::RestMachiningFromPrevious),
            "open-chain-tangential-extension" => Some(Self::OpenChainTangentialExtension),
            "clip-to-stock-bounds" => Some(Self::ClipToStockBounds),
            "outer-perimeter-profile" => Some(Self::OuterPerimeterProfile),
            "roughing-and-finishing-passes" => Some(Self::RoughingAndFinishingPasses),
            "automatic-seam-tabs" => Some(Self::AutomaticSeamTabs),
            "acute-corner-contour" => Some(Self::AcuteCornerContour),
            _ => None,
        }
    }
}

// ── VCarveAndSetupRegionModifier ─────────────────────────────────────────────────────────────────

/// V-Carve clearing/inlay, fixture-avoidance clearance, and setup/post pocket region modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VCarveAndSetupRegionModifier {
    FixtureAvoidanceClearance,
    TwoStageFlatClearing,
    MaleInlayPlug,
    SharedFacePocketRegion,
    TwoZoneAcrossStockPockets,
    CentralThroughCutPocket,
}

impl StepParam for VCarveAndSetupRegionModifier {
    const TYPE_NAME: &'static str = "VCarveAndSetupRegionModifier";
    const VARIANTS: &'static [&'static str] = &[
        "fixture-avoidance-clearance",
        "two-stage-flat-clearing",
        "male-inlay-plug",
        "shared-face-pocket-region",
        "two-zone-across-stock-pockets",
        "central-through-cut-pocket",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture-avoidance-clearance" => Some(Self::FixtureAvoidanceClearance),
            "two-stage-flat-clearing" => Some(Self::TwoStageFlatClearing),
            "male-inlay-plug" => Some(Self::MaleInlayPlug),
            "shared-face-pocket-region" => Some(Self::SharedFacePocketRegion),
            "two-zone-across-stock-pockets" => Some(Self::TwoZoneAcrossStockPockets),
            "central-through-cut-pocket" => Some(Self::CentralThroughCutPocket),
            _ => None,
        }
    }
}

// ── DrillingThreadingModifier ────────────────────────────────────────────────────────────────────

/// Drilling, helical boring, and helical thread-milling pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrillingThreadingModifier {
    DeepPeckBreakthrough,
    ChipBreakingBreakthrough,
    InnerArcFeedAndChipClear,
    CenterlineFeedCompensation,
    PilotHoleThroughPlate,
    PreDrilledInternalThread,
    ThreadMillFaultTarget,
    LeftHandMultiPassSpringMetricThread,
}

impl StepParam for DrillingThreadingModifier {
    const TYPE_NAME: &'static str = "DrillingThreadingModifier";
    const VARIANTS: &'static [&'static str] = &[
        "deep-peck-breakthrough",
        "chip-breaking-breakthrough",
        "inner-arc-feed-and-chip-clear",
        "centerline-feed-compensation",
        "pilot-hole-through-plate",
        "pre-drilled-internal-thread",
        "thread-mill-fault-target",
        "left-hand-multi-pass-spring-metric-thread",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "deep-peck-breakthrough" => Some(Self::DeepPeckBreakthrough),
            "chip-breaking-breakthrough" => Some(Self::ChipBreakingBreakthrough),
            "inner-arc-feed-and-chip-clear" => Some(Self::InnerArcFeedAndChipClear),
            "centerline-feed-compensation" => Some(Self::CenterlineFeedCompensation),
            "pilot-hole-through-plate" => Some(Self::PilotHoleThroughPlate),
            "pre-drilled-internal-thread" => Some(Self::PreDrilledInternalThread),
            "thread-mill-fault-target" => Some(Self::ThreadMillFaultTarget),
            "left-hand-multi-pass-spring-metric-thread" => {
                Some(Self::LeftHandMultiPassSpringMetricThread)
            }
            _ => None,
        }
    }
}

// ── UndercutDeburrModifier ───────────────────────────────────────────────────────────────────────

/// 3D edge deburring, lollipop neck clearance, and open/back-chamfer undercut pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndercutDeburrModifier {
    ShelfWallClearance,
    OpenEndedUndercut,
    UndersideBackChamfer,
    AutoDetectSharpUpperEdges,
    PositiveNeckClearance,
    MissingPreslotUndercut,
    MultiPassSpringDeburrExtensions,
    CuspDrivenUndercutLeadoutClearance,
}

impl StepParam for UndercutDeburrModifier {
    const TYPE_NAME: &'static str = "UndercutDeburrModifier";
    const VARIANTS: &'static [&'static str] = &[
        "shelf-wall-clearance",
        "open-ended-undercut",
        "underside-back-chamfer",
        "auto-detect-sharp-upper-edges",
        "positive-neck-clearance",
        "missing-preslot-undercut",
        "multi-pass-spring-deburr-extensions",
        "cusp-driven-undercut-leadout-clearance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "shelf-wall-clearance" => Some(Self::ShelfWallClearance),
            "open-ended-undercut" => Some(Self::OpenEndedUndercut),
            "underside-back-chamfer" => Some(Self::UndersideBackChamfer),
            "auto-detect-sharp-upper-edges" => Some(Self::AutoDetectSharpUpperEdges),
            "positive-neck-clearance" => Some(Self::PositiveNeckClearance),
            "missing-preslot-undercut" => Some(Self::MissingPreslotUndercut),
            "multi-pass-spring-deburr-extensions" => Some(Self::MultiPassSpringDeburrExtensions),
            "cusp-driven-undercut-leadout-clearance" => {
                Some(Self::CuspDrivenUndercutLeadoutClearance)
            }
            _ => None,
        }
    }
}

// ── GrooveAndDovetailModifier ────────────────────────────────────────────────────────────────────

/// T-slot, keyway, side-groove, and external dovetail undercut pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrooveAndDovetailModifier {
    OverhangingRoofTslotUndercut,
    KeywayEntryBoreCenter,
    SideGrooveUndercut,
    ExternalDovetailRail,
}

impl StepParam for GrooveAndDovetailModifier {
    const TYPE_NAME: &'static str = "GrooveAndDovetailModifier";
    const VARIANTS: &'static [&'static str] = &[
        "overhanging-roof-tslot-undercut",
        "keyway-entry-bore-center",
        "side-groove-undercut",
        "external-dovetail-rail",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "overhanging-roof-tslot-undercut" => Some(Self::OverhangingRoofTslotUndercut),
            "keyway-entry-bore-center" => Some(Self::KeywayEntryBoreCenter),
            "side-groove-undercut" => Some(Self::SideGrooveUndercut),
            "external-dovetail-rail" => Some(Self::ExternalDovetailRail),
            _ => None,
        }
    }
}

// ── RotaryIndexedModifier ────────────────────────────────────────────────────────────────────────

/// Indexed 3+1 rotary angle, axial sector, multi-flat, and turning metrology pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryIndexedModifier {
    ExplicitAxialSectorTowardChuck,
    IndexedInitialAngle,
    IndexedRestCarryoverAngle,
    InvertedAngularSpan,
    IndexedFourShaftFlats,
    IndexedOpenFlatPreservingStubs,
    RotaryTurningMetrology,
}

impl StepParam for RotaryIndexedModifier {
    const TYPE_NAME: &'static str = "RotaryIndexedModifier";
    const VARIANTS: &'static [&'static str] = &[
        "explicit-axial-sector-toward-chuck",
        "indexed-initial-angle",
        "indexed-rest-carryover-angle",
        "inverted-angular-span",
        "indexed-four-shaft-flats",
        "indexed-open-flat-preserving-stubs",
        "rotary-turning-metrology",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "explicit-axial-sector-toward-chuck" => Some(Self::ExplicitAxialSectorTowardChuck),
            "indexed-initial-angle" => Some(Self::IndexedInitialAngle),
            "indexed-rest-carryover-angle" => Some(Self::IndexedRestCarryoverAngle),
            "inverted-angular-span" => Some(Self::InvertedAngularSpan),
            "indexed-four-shaft-flats" => Some(Self::IndexedFourShaftFlats),
            "indexed-open-flat-preserving-stubs" => Some(Self::IndexedOpenFlatPreservingStubs),
            "rotary-turning-metrology" => Some(Self::RotaryTurningMetrology),
            _ => None,
        }
    }
}

// ── RotaryWrappedModifier ────────────────────────────────────────────────────────────────────────

/// Continuous 4th-axis wrapped, cusp-height, and eccentric rotary pass modifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryWrappedModifier {
    WrappedChuckIntrusion,
    WrappedCylindricalPocket,
    Over360WrappedContour,
    CuspHeightRotaryFinishing,
    EccentricMultiDepthRoughing,
    EccentricAutoTiltFinishing,
    WrappedCylindricalSketchPocket,
}

impl StepParam for RotaryWrappedModifier {
    const TYPE_NAME: &'static str = "RotaryWrappedModifier";
    const VARIANTS: &'static [&'static str] = &[
        "wrapped-chuck-intrusion",
        "wrapped-cylindrical-pocket",
        "over-360-wrapped-contour",
        "cusp-height-rotary-finishing",
        "eccentric-multi-depth-roughing",
        "eccentric-auto-tilt-finishing",
        "wrapped-cylindrical-sketch-pocket",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "wrapped-chuck-intrusion" => Some(Self::WrappedChuckIntrusion),
            "wrapped-cylindrical-pocket" => Some(Self::WrappedCylindricalPocket),
            "over-360-wrapped-contour" => Some(Self::Over360WrappedContour),
            "cusp-height-rotary-finishing" => Some(Self::CuspHeightRotaryFinishing),
            "eccentric-multi-depth-roughing" => Some(Self::EccentricMultiDepthRoughing),
            "eccentric-auto-tilt-finishing" => Some(Self::EccentricAutoTiltFinishing),
            "wrapped-cylindrical-sketch-pocket" => Some(Self::WrappedCylindricalSketchPocket),
            _ => None,
        }
    }
}

// ── CavityEntryMode ──────────────────────────────────────────────────────────────────────────────

/// Closed-cavity Z entry mode selected by contextual 2D pocket operation steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CavityEntryMode {
    LinearRamp,
    DirectPlunge,
    PreDrilled,
    NarrowSlotHelicalFallback,
}

impl StepParam for CavityEntryMode {
    const TYPE_NAME: &'static str = "CavityEntryMode";
    const VARIANTS: &'static [&'static str] = &[
        "linear-ramp",
        "direct-plunge",
        "pre-drilled",
        "narrow-slot-helical-fallback",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "linear-ramp" => Some(Self::LinearRamp),
            "direct-plunge" => Some(Self::DirectPlunge),
            "pre-drilled" => Some(Self::PreDrilled),
            "narrow-slot-helical-fallback" => Some(Self::NarrowSlotHelicalFallback),
            _ => None,
        }
    }
}

// ── FixturePreset ────────────────────────────────────────────────────────────────────────────────

/// Workholding fixture preset attached to the active contextual setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixturePreset {
    WorkholdingClampOverlappingCut,
    WorkholdingClampWithClearance,
    SpoilboardWithAllowedOvercut,
    RotaryChuckKeepout,
    RotaryChuckAndTailstock,
    BridgeToeClampAcrossRapids,
    TopSideIndexedClamp,
}

impl FixturePreset {
    #[must_use]
    pub const fn to_context(self) -> ContextFixtureSpec {
        match self {
            Self::WorkholdingClampOverlappingCut => {
                ContextFixtureSpec::WorkholdingClampOverlappingCut
            }
            Self::WorkholdingClampWithClearance => {
                ContextFixtureSpec::WorkholdingClampWithClearance
            }
            Self::SpoilboardWithAllowedOvercut => ContextFixtureSpec::SpoilboardWithAllowedOvercut,
            Self::RotaryChuckKeepout => ContextFixtureSpec::RotaryChuckKeepout,
            Self::RotaryChuckAndTailstock => ContextFixtureSpec::RotaryChuckAndTailstock,
            Self::BridgeToeClampAcrossRapids => ContextFixtureSpec::BridgeToeClampAcrossRapids,
            Self::TopSideIndexedClamp => ContextFixtureSpec::TopSideIndexedClamp,
        }
    }
}

impl StepParam for FixturePreset {
    const TYPE_NAME: &'static str = "FixturePreset";
    const VARIANTS: &'static [&'static str] = &[
        "workholding-clamp-overlapping-cut",
        "workholding-clamp-with-clearance",
        "spoilboard-with-allowed-overcut",
        "rotary-chuck-keepout",
        "rotary-chuck-and-tailstock",
        "bridge-toe-clamp-across-rapids",
        "top-side-indexed-clamp",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "workholding-clamp-overlapping-cut" => Some(Self::WorkholdingClampOverlappingCut),
            "workholding-clamp-with-clearance" => Some(Self::WorkholdingClampWithClearance),
            "spoilboard-with-allowed-overcut" => Some(Self::SpoilboardWithAllowedOvercut),
            "rotary-chuck-keepout" => Some(Self::RotaryChuckKeepout),
            "rotary-chuck-and-tailstock" => Some(Self::RotaryChuckAndTailstock),
            "bridge-toe-clamp-across-rapids" => Some(Self::BridgeToeClampAcrossRapids),
            "top-side-indexed-clamp" => Some(Self::TopSideIndexedClamp),
            _ => None,
        }
    }
}

// ── KeepoutPreset ────────────────────────────────────────────────────────────────────────────────

/// Reusable or operation-scoped keep-out region preset attached to the active contextual setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepoutPreset {
    PositiveClearanceReusable,
    BareReusable,
    FullMachiningArea,
    RotaryAxialCenterBand,
    SketchedPartialAvoidance,
}

impl KeepoutPreset {
    #[must_use]
    pub const fn to_context(self) -> ContextKeepoutSpec {
        match self {
            Self::PositiveClearanceReusable => ContextKeepoutSpec::PositiveClearanceReusable,
            Self::BareReusable => ContextKeepoutSpec::BareReusable,
            Self::FullMachiningArea => ContextKeepoutSpec::FullMachiningArea,
            Self::RotaryAxialCenterBand => ContextKeepoutSpec::RotaryAxialCenterBand,
            Self::SketchedPartialAvoidance => ContextKeepoutSpec::SketchedPartialAvoidance,
        }
    }
}

impl StepParam for KeepoutPreset {
    const TYPE_NAME: &'static str = "KeepoutPreset";
    const VARIANTS: &'static [&'static str] = &[
        "positive-clearance-reusable",
        "bare-reusable",
        "full-machining-area",
        "rotary-axial-center-band",
        "sketched-partial-avoidance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "positive-clearance-reusable" => Some(Self::PositiveClearanceReusable),
            "bare-reusable" => Some(Self::BareReusable),
            "full-machining-area" => Some(Self::FullMachiningArea),
            "rotary-axial-center-band" => Some(Self::RotaryAxialCenterBand),
            "sketched-partial-avoidance" => Some(Self::SketchedPartialAvoidance),
            _ => None,
        }
    }
}

// ── MachineClass ─────────────────────────────────────────────────────────────────────────────────

/// Semantic machine profile equivalence class targeted by contextual setup/post scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineClass {
    AtcCapable,
    SplitByTool,
    FourAxisRotary,
    CompactTravelLimit,
}

impl MachineClass {
    #[must_use]
    pub const fn to_context(self) -> ContextMachineClass {
        match self {
            Self::AtcCapable => ContextMachineClass::AtcCapable,
            Self::SplitByTool => ContextMachineClass::SplitByTool,
            Self::FourAxisRotary => ContextMachineClass::FourAxisRotary,
            Self::CompactTravelLimit => ContextMachineClass::CompactTravelLimit,
        }
    }
}

impl StepParam for MachineClass {
    const TYPE_NAME: &'static str = "MachineClass";
    const VARIANTS: &'static [&'static str] = &[
        "atc-capable",
        "split-by-tool",
        "4-axis-rotary",
        "compact-travel-limit",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "atc-capable" => Some(Self::AtcCapable),
            "split-by-tool" => Some(Self::SplitByTool),
            "4-axis-rotary" => Some(Self::FourAxisRotary),
            "compact-travel-limit" => Some(Self::CompactTravelLimit),
            _ => None,
        }
    }
}

// ── SimFaultMode ─────────────────────────────────────────────────────────────────────────────────

/// Intentional machining fault mode injected on the active contextual operation for simulation
/// crash/gouge verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimFaultMode {
    RapidBelowStockTop,
    OverTolerancePartGouge,
    ShortStickoutDeepPocket,
    ExceedingFluteDepth,
}

impl SimFaultMode {
    #[must_use]
    pub const fn to_context(self) -> ContextFaultSpec {
        match self {
            Self::RapidBelowStockTop => ContextFaultSpec::RapidBelowStockTop,
            Self::OverTolerancePartGouge => ContextFaultSpec::OverTolerancePartGouge,
            Self::ShortStickoutDeepPocket => ContextFaultSpec::ShortStickoutDeepPocket,
            Self::ExceedingFluteDepth => ContextFaultSpec::ExceedingFluteDepth,
        }
    }
}

impl StepParam for SimFaultMode {
    const TYPE_NAME: &'static str = "SimFaultMode";
    const VARIANTS: &'static [&'static str] = &[
        "rapid-below-stock-top",
        "over-tolerance-part-gouge",
        "short-stickout-deep-pocket",
        "exceeding-flute-depth",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rapid-below-stock-top" => Some(Self::RapidBelowStockTop),
            "over-tolerance-part-gouge" => Some(Self::OverTolerancePartGouge),
            "short-stickout-deep-pocket" => Some(Self::ShortStickoutDeepPocket),
            "exceeding-flute-depth" => Some(Self::ExceedingFluteDepth),
            _ => None,
        }
    }
}
