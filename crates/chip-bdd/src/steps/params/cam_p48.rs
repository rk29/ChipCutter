//! Closed-set [`StepParam`] domain enums added during CAM behavioral cleanup (`p48-m3`).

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
