//! Closed-set `StepParam` enums for CAM strategies, cutters, rotary/tapered tooling, V-carve arcs, and mesh feature CAM.

use chip_cam::OperationKind;

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CamGenErrorKind>();
    reg.register_param::<CamToolValidationErrorKind>();
    reg.register_param::<InvalidCutterDimensionFault>();
    reg.register_param::<CamBoundaryGenWarningKind>();
    reg.register_param::<DrillBreakthroughCycle>();
    reg.register_param::<FacingBoundaryCase>();
    reg.register_param::<BoxContainmentMode>();
    reg.register_param::<UndercutContainmentMode>();
    reg.register_param::<PocketAdaptiveOptionKind>();
    reg.register_param::<ReachLimitWarnKind>();
    reg.register_param::<DeepPocketReachCutter>();
    reg.register_param::<RotaryAxisChoice>();
    reg.register_param::<Rotary2LinearPattern>();
    reg.register_param::<RotaryChuckEnd>();
    reg.register_param::<RotaryChuckIntrusionMode>();
    reg.register_param::<CamRotaryGenErrorKind>();
    reg.register_param::<BlindSlotRejectFault>();
    reg.register_param::<FusionSpecialtyCutterKind>();
    reg.register_param::<MarginDrillCycleKind>();
    reg.register_param::<AdvisorSingleHazardKind>();
    reg.register_param::<TaperedBallFault>();
    reg.register_param::<FusionTaperedCutterKind>();
    reg.register_param::<ImportedTaperedKind>();
    reg.register_param::<TaperedGrooveCutter>();
    reg.register_param::<TaperedSimMode>();
    reg.register_param::<ArcPostDialect>();
    reg.register_param::<ArcPostUnits>();
    reg.register_param::<VcarveArcFaultKind>();
    reg.register_param::<VcarveArcDiagnosticKind>();
    reg.register_param::<VerticalWallOpKind>();
    reg.register_param::<VerticalWallStrategy>();
    reg.register_param::<MeshCamStrategy>();
    reg.register_param::<MeshCamCutter>();
    reg.register_param::<RotarySpiralCoverageMode>();
}

// ── CamGenErrorKind ──────────────────────────────────────────────────────────────────────────────

/// Concrete CAM toolpath generation failure class asserted in negative CAM scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamGenErrorKind {
    Requires3dModel,
    HoleSmallerThanCutter,
    CutterExceedsPocketWidth,
    ThreadPitchMismatch,
    InsufficientPilotClearance,
    EmptyPocketSelection,
    OversizedPocketStepover,
    SlopeBandExcludesAllGeometry,
}

impl StepParam for CamGenErrorKind {
    const TYPE_NAME: &'static str = "CamGenErrorKind";
    const VARIANTS: &'static [&'static str] = &[
        "requires-3d-model",
        "hole-smaller-than-cutter",
        "cutter-exceeds-pocket-width",
        "thread-pitch-mismatch",
        "insufficient-pilot-clearance",
        "empty-pocket-selection",
        "oversized-pocket-stepover",
        "slope-band-excludes-all-geometry",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "requires-3d-model" => Some(Self::Requires3dModel),
            "hole-smaller-than-cutter" => Some(Self::HoleSmallerThanCutter),
            "cutter-exceeds-pocket-width" => Some(Self::CutterExceedsPocketWidth),
            "thread-pitch-mismatch" => Some(Self::ThreadPitchMismatch),
            "insufficient-pilot-clearance" => Some(Self::InsufficientPilotClearance),
            "empty-pocket-selection" => Some(Self::EmptyPocketSelection),
            "oversized-pocket-stepover" => Some(Self::OversizedPocketStepover),
            "slope-band-excludes-all-geometry" => Some(Self::SlopeBandExcludesAllGeometry),
            _ => None,
        }
    }
}

// ── CamToolValidationErrorKind ───────────────────────────────────────────────────────────────────

/// Concrete CAM tool/operation project validation error class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamToolValidationErrorKind {
    InvalidCutterDimensions,
    IncompatibleCutterForOperation,
    IncompatibleUndersideDeburrCutter,
    DovetailAngleMismatch,
    InsufficientNeckClearance,
    InvertedRotaryAngularSpan,
}

impl StepParam for CamToolValidationErrorKind {
    const TYPE_NAME: &'static str = "CamToolValidationErrorKind";
    const VARIANTS: &'static [&'static str] = &[
        "invalid-cutter-dimensions",
        "incompatible-cutter-for-operation",
        "incompatible-underside-deburr-cutter",
        "dovetail-angle-mismatch",
        "insufficient-neck-clearance",
        "inverted-rotary-angular-span",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "invalid-cutter-dimensions" => Some(Self::InvalidCutterDimensions),
            "incompatible-cutter-for-operation" => Some(Self::IncompatibleCutterForOperation),
            "incompatible-underside-deburr-cutter" => Some(Self::IncompatibleUndersideDeburrCutter),
            "dovetail-angle-mismatch" => Some(Self::DovetailAngleMismatch),
            "insufficient-neck-clearance" => Some(Self::InsufficientNeckClearance),
            "inverted-rotary-angular-span" => Some(Self::InvertedRotaryAngularSpan),
            _ => None,
        }
    }
}

// ── InvalidCutterDimensionFault ──────────────────────────────────────────────────────────────────

/// Single invalid cutter dimension fixture for cutter validation negative outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidCutterDimensionFault {
    NegativeDiameter,
    StickoutShorterThanFlutes,
    OversizedCornerRadius,
    InvalidDrillPointAngle,
}

impl StepParam for InvalidCutterDimensionFault {
    const TYPE_NAME: &'static str = "InvalidCutterDimensionFault";
    const VARIANTS: &'static [&'static str] = &[
        "negative-diameter",
        "stickout-shorter-than-flutes",
        "oversized-corner-radius",
        "invalid-drill-point-angle",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "negative-diameter" => Some(Self::NegativeDiameter),
            "stickout-shorter-than-flutes" => Some(Self::StickoutShorterThanFlutes),
            "oversized-corner-radius" => Some(Self::OversizedCornerRadius),
            "invalid-drill-point-angle" => Some(Self::InvalidDrillPointAngle),
            _ => None,
        }
    }
}

// ── CamBoundaryGenWarningKind ────────────────────────────────────────────────────────────────────

/// Concrete CAM toolpath generation warning class asserted in boundary and entry-mode scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamBoundaryGenWarningKind {
    EmptySelectedRegionsFallback,
    CollapsedModelBoundingBox,
    NarrowSlotHelicalFallback,
    OverhangingGeometry,
    WrappedContourExceeds360,
}

impl StepParam for CamBoundaryGenWarningKind {
    const TYPE_NAME: &'static str = "CamBoundaryGenWarningKind";
    const VARIANTS: &'static [&'static str] = &[
        "empty-selected-regions-fallback",
        "collapsed-model-bounding-box",
        "narrow-slot-helical-fallback",
        "overhanging-geometry",
        "wrapped-contour-exceeds-360",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "empty-selected-regions-fallback" => Some(Self::EmptySelectedRegionsFallback),
            "collapsed-model-bounding-box" => Some(Self::CollapsedModelBoundingBox),
            "narrow-slot-helical-fallback" => Some(Self::NarrowSlotHelicalFallback),
            "overhanging-geometry" => Some(Self::OverhangingGeometry),
            "wrapped-contour-exceeds-360" => Some(Self::WrappedContourExceeds360),
            _ => None,
        }
    }
}

// ── DrillBreakthroughCycle ───────────────────────────────────────────────────────────────────────

/// Canned drilling cycle kind verified with drill-tip breakthrough compensation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrillBreakthroughCycle {
    DeepPeck,
    ChipBreaking,
}

impl StepParam for DrillBreakthroughCycle {
    const TYPE_NAME: &'static str = "DrillBreakthroughCycle";
    const VARIANTS: &'static [&'static str] = &["deep-peck", "chip-breaking"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "deep-peck" => Some(Self::DeepPeck),
            "chip-breaking" => Some(Self::ChipBreaking),
            _ => None,
        }
    }
}

// ── FacingBoundaryCase ───────────────────────────────────────────────────────────────────────────

/// Facing boundary + tool containment envelope verified per outline row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FacingBoundaryCase {
    StockBoxToolOutside,
    ModelSilhouetteToolCenter,
    SelectedRegionToolInside,
}

impl StepParam for FacingBoundaryCase {
    const TYPE_NAME: &'static str = "FacingBoundaryCase";
    const VARIANTS: &'static [&'static str] = &[
        "stock-box-tool-outside",
        "model-silhouette-tool-center",
        "selected-region-tool-inside",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-box-tool-outside" => Some(Self::StockBoxToolOutside),
            "model-silhouette-tool-center" => Some(Self::ModelSilhouetteToolCenter),
            "selected-region-tool-inside" => Some(Self::SelectedRegionToolInside),
            _ => None,
        }
    }
}

// ── BoxContainmentMode ───────────────────────────────────────────────────────────────────────────

/// 3D Adaptive box-stock tool containment / negative offset verification mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxContainmentMode {
    ToolInside,
    ToolCenter,
    ToolOutside,
    NegativeOffset,
}

impl StepParam for BoxContainmentMode {
    const TYPE_NAME: &'static str = "BoxContainmentMode";
    const VARIANTS: &'static [&'static str] = &[
        "tool-inside",
        "tool-center",
        "tool-outside",
        "negative-offset",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-inside" => Some(Self::ToolInside),
            "tool-center" => Some(Self::ToolCenter),
            "tool-outside" => Some(Self::ToolOutside),
            "negative-offset" => Some(Self::NegativeOffset),
            _ => None,
        }
    }
}

// ── UndercutContainmentMode ──────────────────────────────────────────────────────────────────────

/// 3D undercut selected-region containment verification mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndercutContainmentMode {
    ToolInside,
    ToolOutside,
}

impl StepParam for UndercutContainmentMode {
    const TYPE_NAME: &'static str = "UndercutContainmentMode";
    const VARIANTS: &'static [&'static str] = &["tool-inside", "tool-outside"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-inside" => Some(Self::ToolInside),
            "tool-outside" => Some(Self::ToolOutside),
            _ => None,
        }
    }
}

// ── PocketAdaptiveOptionKind ─────────────────────────────────────────────────────────────────────

/// 2D Adaptive clearing cut-direction / chip-thinning / micro-lift option verified per row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PocketAdaptiveOptionKind {
    ClimbWithChipThinning,
    ConventionalWithoutChipThinning,
    BothWaysWithMicroLift,
}

impl StepParam for PocketAdaptiveOptionKind {
    const TYPE_NAME: &'static str = "PocketAdaptiveOptionKind";
    const VARIANTS: &'static [&'static str] = &[
        "adaptive-climb-with-chip-thinning",
        "adaptive-conventional-without-chip-thinning",
        "adaptive-both-ways-with-micro-lift",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "adaptive-climb-with-chip-thinning" => Some(Self::ClimbWithChipThinning),
            "adaptive-conventional-without-chip-thinning" => {
                Some(Self::ConventionalWithoutChipThinning)
            }
            "adaptive-both-ways-with-micro-lift" => Some(Self::BothWaysWithMicroLift),
            _ => None,
        }
    }
}

// ── ReachLimitWarnKind ───────────────────────────────────────────────────────────────────────────

/// Reach-limit warning class emitted by 3-axis operations beneath an overhanging flange.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReachLimitWarnKind {
    Shank,
    Holder,
}

impl StepParam for ReachLimitWarnKind {
    const TYPE_NAME: &'static str = "ReachLimitWarnKind";
    const VARIANTS: &'static [&'static str] = &["shank", "holder"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "shank" => Some(Self::Shank),
            "holder" => Some(Self::Holder),
            _ => None,
        }
    }
}

// ── DeepPocketReachCutter ────────────────────────────────────────────────────────────────────────

/// Cutter profile inspected against a deep filleted pocket for flute/stickout/neck reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeepPocketReachCutter {
    ShortFlute,
    ShortStickout,
    RelievedNeck,
}

impl StepParam for DeepPocketReachCutter {
    const TYPE_NAME: &'static str = "DeepPocketReachCutter";
    const VARIANTS: &'static [&'static str] = &["short-flute", "short-stickout", "relieved-neck"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "short-flute" => Some(Self::ShortFlute),
            "short-stickout" => Some(Self::ShortStickout),
            "relieved-neck" => Some(Self::RelievedNeck),
            _ => None,
        }
    }
}

// ── RotaryAxisChoice ─────────────────────────────────────────────────────────────────────────────

/// 4th-axis rotary spindle axis orientation (`x-axis` / A vs `y-axis` / B).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryAxisChoice {
    XAxis,
    YAxis,
}

impl StepParam for RotaryAxisChoice {
    const TYPE_NAME: &'static str = "RotaryAxisChoice";
    const VARIANTS: &'static [&'static str] = &["x-axis", "y-axis"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "x-axis" => Some(Self::XAxis),
            "y-axis" => Some(Self::YAxis),
            _ => None,
        }
    }
}

// ── Rotary2LinearPattern ─────────────────────────────────────────────────────────────────────────

/// 2-linear-plus-rotary surface machining pass pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rotary2LinearPattern {
    ContinuousSpiral,
    AxialParallel,
}

impl StepParam for Rotary2LinearPattern {
    const TYPE_NAME: &'static str = "Rotary2LinearPattern";
    const VARIANTS: &'static [&'static str] = &["continuous-spiral", "axial-parallel"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "continuous-spiral" => Some(Self::ContinuousSpiral),
            "axial-parallel" => Some(Self::AxialParallel),
            _ => None,
        }
    }
}

// ── RotaryChuckEnd ───────────────────────────────────────────────────────────────────────────────

/// Axial end of the rotary cylinder where the 4th-axis chuck is mounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryChuckEnd {
    NegativeU,
    PositiveU,
}

impl StepParam for RotaryChuckEnd {
    const TYPE_NAME: &'static str = "RotaryChuckEnd";
    const VARIANTS: &'static [&'static str] = &["negative-u", "positive-u"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "negative-u" => Some(Self::NegativeU),
            "positive-u" => Some(Self::PositiveU),
            _ => None,
        }
    }
}

// ── RotaryChuckIntrusionMode ─────────────────────────────────────────────────────────────────────

/// Rotary machining mode tested against the rotary chuck keep-out safety guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryChuckIntrusionMode {
    WrapCylinder,
    Indexed3Plus1,
}

impl StepParam for RotaryChuckIntrusionMode {
    const TYPE_NAME: &'static str = "RotaryChuckIntrusionMode";
    const VARIANTS: &'static [&'static str] = &["wrapped-cylinder", "indexed-3-plus-1"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "wrapped-cylinder" => Some(Self::WrapCylinder),
            "indexed-3-plus-1" => Some(Self::Indexed3Plus1),
            _ => None,
        }
    }
}

// ── CamRotaryGenErrorKind ────────────────────────────────────────────────────────────────────────

/// Concrete 4th-axis rotary toolpath generation safety/compatibility failure class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CamRotaryGenErrorKind {
    RequiresSimultaneous4AxisSetup,
    RotaryChuckIntrusion,
}

impl StepParam for CamRotaryGenErrorKind {
    const TYPE_NAME: &'static str = "CamRotaryGenErrorKind";
    const VARIANTS: &'static [&'static str] = &[
        "requires-simultaneous-4-axis-setup",
        "rotary-chuck-intrusion",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "requires-simultaneous-4-axis-setup" => Some(Self::RequiresSimultaneous4AxisSetup),
            "rotary-chuck-intrusion" => Some(Self::RotaryChuckIntrusion),
            _ => None,
        }
    }
}

// ── BlindSlotRejectFault ─────────────────────────────────────────────────────────────────────────

/// Single-fault blind T-slot undercut rejection reason (`cam_tools_and_cad_edge_coverage.feature`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlindSlotRejectFault {
    MissingEntryBore,
    NeckReachExceeded,
}

impl StepParam for BlindSlotRejectFault {
    const TYPE_NAME: &'static str = "BlindSlotRejectFault";
    const VARIANTS: &'static [&'static str] = &["missing-entry-bore", "neck-reach-exceeded"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "missing-entry-bore" => Some(Self::MissingEntryBore),
            "neck-reach-exceeded" => Some(Self::NeckReachExceeded),
            _ => None,
        }
    }
}

// ── FusionSpecialtyCutterKind ────────────────────────────────────────────────────────────────────

/// Specialty Fusion 360 cutter profile imported & dimension-verified per outline row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionSpecialtyCutterKind {
    BullNose,
    FaceMill,
    Lollipop,
    SlotMill,
    Dovetail,
    Engraving,
}

impl StepParam for FusionSpecialtyCutterKind {
    const TYPE_NAME: &'static str = "FusionSpecialtyCutterKind";
    const VARIANTS: &'static [&'static str] = &[
        "bull-nose",
        "face-mill",
        "lollipop",
        "slot-mill",
        "dovetail",
        "engraving",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "bull-nose" => Some(Self::BullNose),
            "face-mill" => Some(Self::FaceMill),
            "lollipop" => Some(Self::Lollipop),
            "slot-mill" => Some(Self::SlotMill),
            "dovetail" => Some(Self::Dovetail),
            "engraving" => Some(Self::Engraving),
            _ => None,
        }
    }
}

// ── MarginDrillCycleKind ─────────────────────────────────────────────────────────────────────────

/// Canned drilling cycle verified on margin holes (`untested_strategies_and_advisor.feature`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginDrillCycleKind {
    SpotDrillWithDwell,
    SimpleDrill,
    DecreasingPeck,
}

impl StepParam for MarginDrillCycleKind {
    const TYPE_NAME: &'static str = "MarginDrillCycleKind";
    const VARIANTS: &'static [&'static str] =
        &["spot-drill-with-dwell", "simple-drill", "decreasing-peck"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "spot-drill-with-dwell" => Some(Self::SpotDrillWithDwell),
            "simple-drill" => Some(Self::SimpleDrill),
            "decreasing-peck" => Some(Self::DecreasingPeck),
            _ => None,
        }
    }
}

// ── AdvisorSingleHazardKind ──────────────────────────────────────────────────────────────────────

/// Single Machinability Advisor cutting hazard verified for detection & fix resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvisorSingleHazardKind {
    ToolDeflectionSnap,
    ThinChipRubbing,
    ChiploadOverload,
    SlowOpenAirPlunge,
    PresetMaterialMismatch,
}

impl StepParam for AdvisorSingleHazardKind {
    const TYPE_NAME: &'static str = "AdvisorSingleHazardKind";
    const VARIANTS: &'static [&'static str] = &[
        "tool-deflection-snap",
        "thin-chip-rubbing",
        "chipload-overload",
        "slow-open-air-plunge",
        "preset-material-mismatch",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-deflection-snap" => Some(Self::ToolDeflectionSnap),
            "thin-chip-rubbing" => Some(Self::ThinChipRubbing),
            "chipload-overload" => Some(Self::ChiploadOverload),
            "slow-open-air-plunge" => Some(Self::SlowOpenAirPlunge),
            "preset-material-mismatch" => Some(Self::PresetMaterialMismatch),
            _ => None,
        }
    }
}

/// Single-fault validation defect for authoring an invalid tapered ball-nose cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedBallFault {
    ZeroTipDiameter,
    TaperAngleOutOfRange,
    TipWiderThanShank,
}

impl StepParam for TaperedBallFault {
    const TYPE_NAME: &'static str = "TaperedBallFault";
    const VARIANTS: &'static [&'static str] = &[
        "zero-tip-diameter",
        "taper-angle-out-of-range",
        "tip-wider-than-shank",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "zero-tip-diameter" => Some(Self::ZeroTipDiameter),
            "taper-angle-out-of-range" => Some(Self::TaperAngleOutOfRange),
            "tip-wider-than-shank" => Some(Self::TipWiderThanShank),
            _ => None,
        }
    }
}

/// Fusion 360 tapered/engraving cutter kind imported in Phase 49 import parity scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FusionTaperedCutterKind {
    TaperedBallNose,
    EngravingVBit,
}

impl StepParam for FusionTaperedCutterKind {
    const TYPE_NAME: &'static str = "FusionTaperedCutterKind";
    const VARIANTS: &'static [&'static str] = &["tapered-ball-nose", "engraving-v-bit"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            "engraving-v-bit" => Some(Self::EngravingVBit),
            _ => None,
        }
    }
}

/// Expected ChipCutter cutter kind after importing a Fusion 360 tapered or engraving cutter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportedTaperedKind {
    TaperedBallNose,
    ChamferMill,
}

impl StepParam for ImportedTaperedKind {
    const TYPE_NAME: &'static str = "ImportedTaperedKind";
    const VARIANTS: &'static [&'static str] = &["tapered-ball-nose", "chamfer-mill"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            "chamfer-mill" => Some(Self::ChamferMill),
            _ => None,
        }
    }
}

/// Tapered cutter profile used in CPU/GPU single-slot groove-width stock simulation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedGrooveCutter {
    NarrowVBit,
    TaperedBallNose,
}

impl StepParam for TaperedGrooveCutter {
    const TYPE_NAME: &'static str = "TaperedGrooveCutter";
    const VARIANTS: &'static [&'static str] = &["narrow-v-bit", "tapered-ball-nose"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "narrow-v-bit" => Some(Self::NarrowVBit),
            "tapered-ball-nose" => Some(Self::TaperedBallNose),
            _ => None,
        }
    }
}

/// Stock simulation mode verified for CPU/GPU remaining-stock volume parity in tapered-cutter tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaperedSimMode {
    TopDown25d,
    Volumetric3d,
}

impl StepParam for TaperedSimMode {
    const TYPE_NAME: &'static str = "TaperedSimMode";
    const VARIANTS: &'static [&'static str] = &["top-down-25d", "volumetric-3d"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-down-25d" => Some(Self::TopDown25d),
            "volumetric-3d" => Some(Self::Volumetric3d),
            _ => None,
        }
    }
}

/// Built-in CNC post-processor dialect exercised by V-Carve arc integrity & `G91.1` scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcPostDialect {
    Carvera,
    Grbl,
    LinuxCnc,
}

impl ArcPostDialect {
    /// Built-in post profile identifier in `chip-post`.
    #[must_use]
    pub const fn profile_id(self) -> &'static str {
        match self {
            Self::Carvera => "carvera",
            Self::Grbl => "grbl",
            Self::LinuxCnc => "linuxcnc",
        }
    }
}

impl StepParam for ArcPostDialect {
    const TYPE_NAME: &'static str = "ArcPostDialect";
    const VARIANTS: &'static [&'static str] = &["carvera", "grbl", "linuxcnc"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "carvera" => Some(Self::Carvera),
            "grbl" => Some(Self::Grbl),
            "linuxcnc" => Some(Self::LinuxCnc),
            _ => None,
        }
    }
}

/// Output unit mode (`G21` metric vs. `G20` inch) for V-Carve arc posting scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArcPostUnits {
    Metric,
    Inch,
}

impl StepParam for ArcPostUnits {
    const TYPE_NAME: &'static str = "ArcPostUnits";
    const VARIANTS: &'static [&'static str] = &["metric", "inch"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "metric" => Some(Self::Metric),
            "inch" => Some(Self::Inch),
            _ => None,
        }
    }
}

/// Single-fault unsafe arc geometry injected into an external G-code program for backplot auditing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VcarveArcFaultKind {
    EndpointRadiusMismatch,
    ExcessiveRadiusSweep,
    CollapsedEndpointArc,
}

impl StepParam for VcarveArcFaultKind {
    const TYPE_NAME: &'static str = "VcarveArcFaultKind";
    const VARIANTS: &'static [&'static str] = &[
        "endpoint-radius-mismatch",
        "excessive-radius-sweep",
        "collapsed-endpoint-arc",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "endpoint-radius-mismatch" => Some(Self::EndpointRadiusMismatch),
            "excessive-radius-sweep" => Some(Self::ExcessiveRadiusSweep),
            "collapsed-endpoint-arc" => Some(Self::CollapsedEndpointArc),
            _ => None,
        }
    }
}

/// Expected structured arc-geometry warning emitted by `chip-gcode` standalone backplot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VcarveArcDiagnosticKind {
    ArcRadiusMismatch,
    ArcWraparoundRisk,
    ImplicitFullCircleArc,
}

impl VcarveArcDiagnosticKind {
    /// Exact structured diagnostic token emitted by `chip-gcode::arcs`.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::ArcRadiusMismatch => "arc-radius-mismatch",
            Self::ArcWraparoundRisk => "arc-wraparound-risk",
            Self::ImplicitFullCircleArc => "implicit-full-circle-arc",
        }
    }
}

impl StepParam for VcarveArcDiagnosticKind {
    const TYPE_NAME: &'static str = "VcarveArcDiagnosticKind";
    const VARIANTS: &'static [&'static str] = &[
        "arc-radius-mismatch",
        "arc-wraparound-risk",
        "implicit-full-circle-arc",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "arc-radius-mismatch" => Some(Self::ArcRadiusMismatch),
            "arc-wraparound-risk" => Some(Self::ArcWraparoundRisk),
            "implicit-full-circle-arc" => Some(Self::ImplicitFullCircleArc),
            _ => None,
        }
    }
}

/// Pocket/Adaptive operation kind for single vertical-face open pocketing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalWallOpKind {
    Pocket2D,
    Adaptive2D,
}

impl StepParam for VerticalWallOpKind {
    const TYPE_NAME: &'static str = "VerticalWallOpKind";
    const VARIANTS: &'static [&'static str] = &["2d-pocket", "2d-adaptive"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-adaptive" => Some(Self::Adaptive2D),
            _ => None,
        }
    }
}

/// Clearing strategy mode applied to single vertical-face open pocketing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalWallStrategy {
    Contour,
    ZigZag,
    Adaptive,
}

impl StepParam for VerticalWallStrategy {
    const TYPE_NAME: &'static str = "VerticalWallStrategy";
    const VARIANTS: &'static [&'static str] = &[
        "vertical-wall-contour",
        "vertical-wall-zig-zag",
        "vertical-wall-adaptive",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vertical-wall-contour" => Some(Self::Contour),
            "vertical-wall-zig-zag" => Some(Self::ZigZag),
            "vertical-wall-adaptive" => Some(Self::Adaptive),
            _ => None,
        }
    }
}

/// 2.5D CAM strategy executed directly on detected STL triangle-mesh features.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshCamStrategy {
    Facing,
    Pocket2D,
    Contour2D,
    DrillBore,
}

impl MeshCamStrategy {
    #[must_use]
    pub const fn operation_kind(self) -> OperationKind {
        match self {
            Self::Facing => OperationKind::Facing,
            Self::Pocket2D => OperationKind::Pocket2D,
            Self::Contour2D => OperationKind::Contour2D,
            Self::DrillBore => OperationKind::DrillBore,
        }
    }
}

impl StepParam for MeshCamStrategy {
    const TYPE_NAME: &'static str = "MeshCamStrategy";
    const VARIANTS: &'static [&'static str] = &["facing", "2d-pocket", "2d-contour", "drill-bore"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "facing" => Some(Self::Facing),
            "2d-pocket" => Some(Self::Pocket2D),
            "2d-contour" => Some(Self::Contour2D),
            "drill-bore" => Some(Self::DrillBore),
            _ => None,
        }
    }
}

/// Cutter class paired with a 2.5D CAM operation on an imported prismatic STL mesh.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeshCamCutter {
    FaceMill,
    FlatEndmill,
    TwistDrill,
}

impl StepParam for MeshCamCutter {
    const TYPE_NAME: &'static str = "MeshCamCutter";
    const VARIANTS: &'static [&'static str] = &["face-mill", "flat-endmill", "twist-drill"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "face-mill" => Some(Self::FaceMill),
            "flat-endmill" => Some(Self::FlatEndmill),
            "twist-drill" => Some(Self::TwistDrill),
            _ => None,
        }
    }
}

// ── RotarySpiralCoverageMode ─────────────────────────────────────────────────────────────────────

/// Closed-set simultaneous 4th-axis spiral angular/stock coverage mode (`p45-r1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RotarySpiralCoverageMode {
    PartialSector,
    FullTurnBoxStock,
}

impl StepParam for RotarySpiralCoverageMode {
    const TYPE_NAME: &'static str = "RotarySpiralCoverageMode";
    const VARIANTS: &'static [&'static str] = &["partial-sector", "full-turn-box-stock"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "partial-sector" => Some(Self::PartialSector),
            "full-turn-box-stock" => Some(Self::FullTurnBoxStock),
            _ => None,
        }
    }
}
