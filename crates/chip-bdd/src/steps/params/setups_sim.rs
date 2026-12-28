//! Closed-set [`StepParam`] domain enums for Setups, Stock, Workholding, Fixtures, Rotary, and
//! Stock Simulation BDD step templates.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<UserSimEngine>();
    reg.register_param::<UserSimBackend>();
    reg.register_param::<SimRoutingSetupKind>();
    reg.register_param::<InvalidSimConfigFault>();
    reg.register_param::<SimScope>();
    reg.register_param::<SimDiagSeverity>();
    reg.register_param::<SimDiagnosticKind>();
    reg.register_param::<SimCleanOutcome>();
    reg.register_param::<RotarySimMoveCase>();
    reg.register_param::<HoldingTabShape>();
    reg.register_param::<DowelPinZDatum>();
    reg.register_param::<InvalidCarryoverRef>();
    reg.register_param::<ThroughHoleFillBehavior>();
    reg.register_param::<WorkholdingFixturePreset>();
    reg.register_param::<WorkholdingWizardKind>();
    reg.register_param::<FixedStockFault>();
    reg.register_param::<PartStockConfig>();
    reg.register_param::<PoseRotationMode>();
    reg.register_param::<TimelineScrubPoint>();
    reg.register_param::<BackplotProgramKind>();
    reg.register_param::<SimResolutionTier>();
    reg.register_param::<BackplotDialectFeature>();
    reg.register_param::<BackplotSyntaxFault>();
    reg.register_param::<BackplotModalSafetyFault>();
    reg.register_param::<HazardousControllerCodeKind>();
    reg.register_param::<ShapedCutterProfile>();
    reg.register_param::<BackplotHazardKind>();
    reg.register_param::<BackplotDialectProgram>();
    reg.register_param::<BackplotParseRejectKind>();
    reg.register_param::<ViewportHeatmapMode>();
    reg.register_param::<SetupStockModeChoice>();
    reg.register_param::<StockValidationErrorKind>();
    reg.register_param::<SetupConfigValidationErrorKind>();
    reg.register_param::<MultiModelAlignPlane>();
    reg.register_param::<MultiModelPoseOp>();
    reg.register_param::<MultiModelArrangeFault>();
    reg.register_param::<Block123OrientationChoice>();
    reg.register_param::<MisplacedPlateHardwareKind>();
    reg.register_param::<RotaryKeepoutOpKind>();
}

// ── UserSimEngine ────────────────────────────────────────────────────────────────────────────────

/// User-configured stock simulation engine (`top-down-25d`, `volumetric-3d`, `rotary-4-axis`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserSimEngine {
    TopDown25d,
    Volumetric3d,
    Rotary4Axis,
}

impl UserSimEngine {
    /// Maps this user-facing simulation engine choice to the core [`chip_sim::SimEngineKind`].
    #[must_use]
    pub const fn to_sim_engine_kind(self) -> chip_sim::SimEngineKind {
        match self {
            Self::TopDown25d | Self::Rotary4Axis => chip_sim::SimEngineKind::Heightmap,
            Self::Volumetric3d => chip_sim::SimEngineKind::TriDexel,
        }
    }
}

impl StepParam for UserSimEngine {
    const TYPE_NAME: &'static str = "UserSimEngine";
    const VARIANTS: &'static [&'static str] = &["top-down-25d", "volumetric-3d", "rotary-4-axis"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "top-down-25d" => Some(Self::TopDown25d),
            "volumetric-3d" => Some(Self::Volumetric3d),
            "rotary-4-axis" => Some(Self::Rotary4Axis),
            _ => None,
        }
    }
}

// ── UserSimBackend ───────────────────────────────────────────────────────────────────────────────

/// User-configured stock simulation compute backend (`auto`, `cpu`, `gpu`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserSimBackend {
    Auto,
    Cpu,
    Gpu,
}

impl UserSimBackend {
    /// Maps this user-facing compute backend choice to [`chip_sim::SimComputeBackendChoice`].
    #[must_use]
    pub const fn to_sim_backend_choice(self) -> chip_sim::SimComputeBackendChoice {
        match self {
            Self::Auto => chip_sim::SimComputeBackendChoice::Auto,
            Self::Cpu => chip_sim::SimComputeBackendChoice::Cpu,
            Self::Gpu => chip_sim::SimComputeBackendChoice::Gpu,
        }
    }
}

impl StepParam for UserSimBackend {
    const TYPE_NAME: &'static str = "UserSimBackend";
    const VARIANTS: &'static [&'static str] = &["auto", "cpu", "gpu"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "auto" => Some(Self::Auto),
            "cpu" => Some(Self::Cpu),
            "gpu" => Some(Self::Gpu),
            _ => None,
        }
    }
}

// ── SimScope ─────────────────────────────────────────────────────────────────────────────────────

/// Stock simulation engine scope referenced in diagnostic and clean-pass assertions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimScope {
    Setup,
    Volumetric,
    Rotary4thAxis,
}

impl StepParam for SimScope {
    const TYPE_NAME: &'static str = "SimScope";
    const VARIANTS: &'static [&'static str] = &["setup", "volumetric", "4th-axis-rotary"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "setup" => Some(Self::Setup),
            "volumetric" => Some(Self::Volumetric),
            "4th-axis-rotary" => Some(Self::Rotary4thAxis),
            _ => None,
        }
    }
}

// ── SimDiagSeverity ──────────────────────────────────────────────────────────────────────────────

/// Diagnostic severity qualifier asserted on stock simulation diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimDiagSeverity {
    Critical,
    Any,
}

impl StepParam for SimDiagSeverity {
    const TYPE_NAME: &'static str = "SimDiagSeverity";
    const VARIANTS: &'static [&'static str] = &["critical", "any"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical" => Some(Self::Critical),
            "any" => Some(Self::Any),
            _ => None,
        }
    }
}

// ── SimDiagnosticKind ────────────────────────────────────────────────────────────────────────────

/// Stock simulation diagnostic kind asserted in crash, gouge, reach, and collision scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimDiagnosticKind {
    FixtureCollision,
    RapidCrash,
    TargetPartGouge,
    ToolHolderCollision,
    FluteReach,
    ChuckCollision,
    UnsafePlunge,
    NeckReachCollision,
    ShankCollision,
}

impl StepParam for SimDiagnosticKind {
    const TYPE_NAME: &'static str = "SimDiagnosticKind";
    const VARIANTS: &'static [&'static str] = &[
        "fixture-collision",
        "rapid-crash",
        "target-part-gouge",
        "tool-holder-collision",
        "flute-reach",
        "chuck-collision",
        "unsafe-plunge",
        "neck-reach-collision",
        "shank-collision",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture-collision" => Some(Self::FixtureCollision),
            "rapid-crash" => Some(Self::RapidCrash),
            "target-part-gouge" => Some(Self::TargetPartGouge),
            "tool-holder-collision" => Some(Self::ToolHolderCollision),
            "flute-reach" => Some(Self::FluteReach),
            "chuck-collision" => Some(Self::ChuckCollision),
            "unsafe-plunge" => Some(Self::UnsafePlunge),
            "neck-reach-collision" => Some(Self::NeckReachCollision),
            "shank-collision" => Some(Self::ShankCollision),
            _ => None,
        }
    }
}

// ── SimCleanOutcome ──────────────────────────────────────────────────────────────────────────────

/// Clean-pass zero-issue simulation outcome verified across setups, rotary, and volumetric engines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimCleanOutcome {
    CriticalCrashesOrGouges,
    FixtureCollisions,
    RapidIntoStockCrashes,
    Collisions,
    ShankRubs,
    TargetPartGougesOrHolderCollisions,
    ThreadMillFluteReach,
}

impl StepParam for SimCleanOutcome {
    const TYPE_NAME: &'static str = "SimCleanOutcome";
    const VARIANTS: &'static [&'static str] = &[
        "critical-crashes-or-gouges",
        "fixture-collisions",
        "rapid-into-stock-crashes",
        "collisions",
        "shank-rubs",
        "target-part-gouges-or-holder-collisions",
        "thread-mill-flute-reach-diagnostics",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical-crashes-or-gouges" => Some(Self::CriticalCrashesOrGouges),
            "fixture-collisions" => Some(Self::FixtureCollisions),
            "rapid-into-stock-crashes" => Some(Self::RapidIntoStockCrashes),
            "collisions" => Some(Self::Collisions),
            "shank-rubs" => Some(Self::ShankRubs),
            "target-part-gouges-or-holder-collisions" => {
                Some(Self::TargetPartGougesOrHolderCollisions)
            }
            "thread-mill-flute-reach-diagnostics" => Some(Self::ThreadMillFluteReach),
            _ => None,
        }
    }
}

// ── RotarySimMoveCase ────────────────────────────────────────────────────────────────────────────

/// Rotary stock simulation test move configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotarySimMoveCase {
    ValidCuttingMoves,
    ChuckIntrudingMove,
}

impl StepParam for RotarySimMoveCase {
    const TYPE_NAME: &'static str = "RotarySimMoveCase";
    const VARIANTS: &'static [&'static str] =
        &["valid-rotary-cutting-moves", "chuck-intruding-rotary-move"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "valid-rotary-cutting-moves" => Some(Self::ValidCuttingMoves),
            "chuck-intruding-rotary-move" => Some(Self::ChuckIntrudingMove),
            _ => None,
        }
    }
}

// ── HoldingTabShape ──────────────────────────────────────────────────────────────────────────────

/// Holding tab profile shape (`rectangular` vs `triangular`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldingTabShape {
    Rectangular,
    Triangular,
}

impl StepParam for HoldingTabShape {
    const TYPE_NAME: &'static str = "HoldingTabShape";
    const VARIANTS: &'static [&'static str] = &["rectangular", "triangular"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular" => Some(Self::Rectangular),
            "triangular" => Some(Self::Triangular),
            _ => None,
        }
    }
}

// ── DowelPinZDatum ───────────────────────────────────────────────────────────────────────────────

/// Top Z datum surface when anchoring WCS to a modular fixture-plate reference dowel pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DowelPinZDatum {
    Plate,
    Stock,
}

impl StepParam for DowelPinZDatum {
    const TYPE_NAME: &'static str = "DowelPinZDatum";
    const VARIANTS: &'static [&'static str] = &["plate", "stock"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "plate" => Some(Self::Plate),
            "stock" => Some(Self::Stock),
            _ => None,
        }
    }
}

// ── InvalidCarryoverRef ──────────────────────────────────────────────────────────────────────────

/// Invalid setup stock carryover reference direction (`a later` vs `the same`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidCarryoverRef {
    Later,
    Same,
}

impl StepParam for InvalidCarryoverRef {
    const TYPE_NAME: &'static str = "InvalidCarryoverRef";
    const VARIANTS: &'static [&'static str] = &["later", "same"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "later" => Some(Self::Later),
            "same" => Some(Self::Same),
            _ => None,
        }
    }
}

// ── ThroughHoleFillBehavior ──────────────────────────────────────────────────────────────────────

/// Expected 3D model-silhouette through-hole machining behavior around a central through-hole void.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThroughHoleFillBehavior {
    FilledMachinesInside,
    UnfilledSkips,
}

impl StepParam for ThroughHoleFillBehavior {
    const TYPE_NAME: &'static str = "ThroughHoleFillBehavior";
    const VARIANTS: &'static [&'static str] = &[
        "filling-through-holes-machines-inside",
        "keeping-through-holes-unfilled-skips",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "filling-through-holes-machines-inside" => Some(Self::FilledMachinesInside),
            "keeping-through-holes-unfilled-skips" => Some(Self::UnfilledSkips),
            _ => None,
        }
    }
}

// ── WorkholdingFixturePreset ─────────────────────────────────────────────────────────────────────

/// Workholding fixture preset added to a setup across workholding scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingFixturePreset {
    VBlockWithOverheadClamp,
    LowProfileViseStepJaws,
    LowProfileVise,
    MatchedParallels,
    SetupBlocks123,
    RotaryModuleWithChuckAndTailstock,
    DefaultMetricFixturePlate,
    FixturePlateWithPinsAndClamps,
}

impl StepParam for WorkholdingFixturePreset {
    const TYPE_NAME: &'static str = "WorkholdingFixturePreset";
    const VARIANTS: &'static [&'static str] = &[
        "v-block-with-overhead-clamp",
        "low-profile-vise-step-jaws",
        "low-profile-vise",
        "matched-machinist-parallels",
        "setup-blocks-1-2-3",
        "rotary-module-with-chuck-and-tailstock",
        "default-metric-fixture-plate",
        "fixture-plate-with-pins-and-clamps",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "v-block-with-overhead-clamp" => Some(Self::VBlockWithOverheadClamp),
            "low-profile-vise-step-jaws" => Some(Self::LowProfileViseStepJaws),
            "low-profile-vise" => Some(Self::LowProfileVise),
            "matched-machinist-parallels" => Some(Self::MatchedParallels),
            "setup-blocks-1-2-3" => Some(Self::SetupBlocks123),
            "rotary-module-with-chuck-and-tailstock" => {
                Some(Self::RotaryModuleWithChuckAndTailstock)
            }
            "default-metric-fixture-plate" => Some(Self::DefaultMetricFixturePlate),
            "fixture-plate-with-pins-and-clamps" => Some(Self::FixturePlateWithPinsAndClamps),
            _ => None,
        }
    }
}

// ── WorkholdingWizardKind ────────────────────────────────────────────────────────────────────────

/// Workholding automation wizard executed on a setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingWizardKind {
    FlipJig,
    AutoSoftJaw,
    ModularFixturePlateFlip,
    ViseToFixturePlateDowelFlip,
}

impl StepParam for WorkholdingWizardKind {
    const TYPE_NAME: &'static str = "WorkholdingWizardKind";
    const VARIANTS: &'static [&'static str] = &[
        "flip-jig",
        "auto-soft-jaw",
        "modular-fixture-plate-flip",
        "vise-to-fixture-plate-dowel-flip",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flip-jig" => Some(Self::FlipJig),
            "auto-soft-jaw" => Some(Self::AutoSoftJaw),
            "modular-fixture-plate-flip" => Some(Self::ModularFixturePlateFlip),
            "vise-to-fixture-plate-dowel-flip" => Some(Self::ViseToFixturePlateDowelFlip),
            _ => None,
        }
    }
}

// ── FixedStockFault ──────────────────────────────────────────────────────────────────────────────

/// Invalid fixed box stock configuration tested by validation scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedStockFault {
    SmallerThanPart,
    NonPositiveDimension,
}

impl StepParam for FixedStockFault {
    const TYPE_NAME: &'static str = "FixedStockFault";
    const VARIANTS: &'static [&'static str] = &["smaller-than-part", "non-positive-dimension"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "smaller-than-part" => Some(Self::SmallerThanPart),
            "non-positive-dimension" => Some(Self::NonPositiveDimension),
            _ => None,
        }
    }
}

// ── PartStockConfig ──────────────────────────────────────────────────────────────────────────────

/// Initial stock wrapper around a generated 3D part model in setup scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartStockConfig {
    Default,
    RelativeBox,
    Cylindrical,
}

impl StepParam for PartStockConfig {
    const TYPE_NAME: &'static str = "PartStockConfig";
    const VARIANTS: &'static [&'static str] =
        &["default-stock", "relative-box-stock", "cylindrical-stock"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "default-stock" => Some(Self::Default),
            "relative-box-stock" => Some(Self::RelativeBox),
            "cylindrical-stock" => Some(Self::Cylindrical),
            _ => None,
        }
    }
}

// ── PoseRotationMode ─────────────────────────────────────────────────────────────────────────────

/// Rotation representation used when orienting a per-setup part model pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PoseRotationMode {
    AxisAngle,
    EulerAngles,
}

impl StepParam for PoseRotationMode {
    const TYPE_NAME: &'static str = "PoseRotationMode";
    const VARIANTS: &'static [&'static str] = &["axis-angle", "euler-angles"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "axis-angle" => Some(Self::AxisAngle),
            "euler-angles" => Some(Self::EulerAngles),
            _ => None,
        }
    }
}

// ── TimelineScrubPoint ───────────────────────────────────────────────────────────────────────────

/// Target checkpoint timestamp scrubbed along a multi-operation simulation timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimelineScrubPoint {
    Midpoint,
    End,
    CrashTimestamp,
}

impl StepParam for TimelineScrubPoint {
    const TYPE_NAME: &'static str = "TimelineScrubPoint";
    const VARIANTS: &'static [&'static str] = &["midpoint", "end", "crash-timestamp"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "midpoint" => Some(Self::Midpoint),
            "end" => Some(Self::End),
            "crash-timestamp" => Some(Self::CrashTimestamp),
            _ => None,
        }
    }
}

// ── BackplotProgramKind ──────────────────────────────────────────────────────────────────────────

/// Focused external G-code program archetype exercised in standalone backplot edge-case scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotProgramKind {
    RModeMinorAndMajorArcs,
    InvalidRArcFaults,
    IncrementalG91Positioning,
    InverseTimeG93Rotary,
    FusionInchHeaders,
    CylindricalRotaryHeaders,
    CannedCycleRetractPlanes,
    MalformedCannedCycles,
}

impl StepParam for BackplotProgramKind {
    const TYPE_NAME: &'static str = "BackplotProgramKind";
    const VARIANTS: &'static [&'static str] = &[
        "r-mode-minor-and-major-arcs",
        "invalid-r-arc-faults",
        "incremental-g91-positioning",
        "inverse-time-g93-rotary",
        "fusion-inch-headers",
        "cylindrical-rotary-headers",
        "canned-cycle-retract-planes",
        "malformed-canned-cycles",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "r-mode-minor-and-major-arcs" => Some(Self::RModeMinorAndMajorArcs),
            "invalid-r-arc-faults" => Some(Self::InvalidRArcFaults),
            "incremental-g91-positioning" => Some(Self::IncrementalG91Positioning),
            "inverse-time-g93-rotary" => Some(Self::InverseTimeG93Rotary),
            "fusion-inch-headers" => Some(Self::FusionInchHeaders),
            "cylindrical-rotary-headers" => Some(Self::CylindricalRotaryHeaders),
            "canned-cycle-retract-planes" => Some(Self::CannedCycleRetractPlanes),
            "malformed-canned-cycles" => Some(Self::MalformedCannedCycles),
            _ => None,
        }
    }
}

// ── SimResolutionTier ────────────────────────────────────────────────────────────────────────────

/// Stock simulation grid resolution tier (`fast`, `standard`, `fine`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimResolutionTier {
    Fast,
    Standard,
    Fine,
}

impl SimResolutionTier {
    #[must_use]
    pub const fn to_sim_resolution(self) -> chip_sim::SimResolution {
        match self {
            Self::Fast => chip_sim::SimResolution::Standard,
            Self::Standard => chip_sim::SimResolution::Fine,
            Self::Fine => chip_sim::SimResolution::Ultra,
        }
    }
}

impl StepParam for SimResolutionTier {
    const TYPE_NAME: &'static str = "SimResolutionTier";
    const VARIANTS: &'static [&'static str] = &["fast", "standard", "fine"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fast" => Some(Self::Fast),
            "standard" => Some(Self::Standard),
            "fine" => Some(Self::Fine),
            _ => None,
        }
    }
}

// ── BackplotDialectFeature ───────────────────────────────────────────────────────────────────────

/// Extended standalone backplot dialect capability exercised in isolation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotDialectFeature {
    VerticalPlaneArcs,
    AbsoluteArcCenters,
    CannedCyclesWithToolChanges,
    HeaderStockToolHints,
}

impl StepParam for BackplotDialectFeature {
    const TYPE_NAME: &'static str = "BackplotDialectFeature";
    const VARIANTS: &'static [&'static str] = &[
        "vertical-plane-arcs",
        "absolute-arc-centers",
        "canned-cycles-with-tool-changes",
        "header-stock-tool-hints",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vertical-plane-arcs" => Some(Self::VerticalPlaneArcs),
            "absolute-arc-centers" => Some(Self::AbsoluteArcCenters),
            "canned-cycles-with-tool-changes" => Some(Self::CannedCyclesWithToolChanges),
            "header-stock-tool-hints" => Some(Self::HeaderStockToolHints),
            _ => None,
        }
    }
}

// ── BackplotSyntaxFault ──────────────────────────────────────────────────────────────────────────

/// Single syntax-level G-code parse fault surfaced with an exact line number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotSyntaxFault {
    SyntaxError,
    UnclosedComment,
    NonFiniteNumber,
    UnknownCode,
}

impl StepParam for BackplotSyntaxFault {
    const TYPE_NAME: &'static str = "BackplotSyntaxFault";
    const VARIANTS: &'static [&'static str] = &[
        "syntax-error",
        "unclosed-comment",
        "non-finite-number",
        "unknown-code",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "syntax-error" => Some(Self::SyntaxError),
            "unclosed-comment" => Some(Self::UnclosedComment),
            "non-finite-number" => Some(Self::NonFiniteNumber),
            "unknown-code" => Some(Self::UnknownCode),
            _ => None,
        }
    }
}

// ── BackplotModalSafetyFault ─────────────────────────────────────────────────────────────────────

/// Single modal or safety G-code parse diagnostic surfaced with an exact line number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotModalSafetyFault {
    ToolLengthOffset,
    BlockDelete,
    WcsSwitch,
    SpindleNotRunning,
    InvalidFeedrate,
    AmbiguousDwell,
    MachineRetract,
}

impl StepParam for BackplotModalSafetyFault {
    const TYPE_NAME: &'static str = "BackplotModalSafetyFault";
    const VARIANTS: &'static [&'static str] = &[
        "tool-length-offset",
        "block-delete",
        "wcs-switch",
        "spindle-not-running",
        "invalid-feedrate",
        "ambiguous-dwell",
        "machine-retract",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "tool-length-offset" => Some(Self::ToolLengthOffset),
            "block-delete" => Some(Self::BlockDelete),
            "wcs-switch" => Some(Self::WcsSwitch),
            "spindle-not-running" => Some(Self::SpindleNotRunning),
            "invalid-feedrate" => Some(Self::InvalidFeedrate),
            "ambiguous-dwell" => Some(Self::AmbiguousDwell),
            "machine-retract" => Some(Self::MachineRetract),
            _ => None,
        }
    }
}

// ── HazardousControllerCodeKind ──────────────────────────────────────────────────────────────────

/// Individual hazardous controller G/M code that must emit an `UnsupportedCode` diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HazardousControllerCodeKind {
    CoordinateRotationG68,
    CoordinateScalingG51,
    ProbingG38,
    ThreadingG33,
    RigidTappingG84,
    SmoothingG51,
    SubprogramReturnM99,
}

impl StepParam for HazardousControllerCodeKind {
    const TYPE_NAME: &'static str = "HazardousControllerCodeKind";
    const VARIANTS: &'static [&'static str] = &[
        "coordinate-rotation-g68",
        "coordinate-scaling-g51",
        "probing-g38",
        "threading-g33",
        "rigid-tapping-g84",
        "smoothing-g5-1",
        "subprogram-return-m99",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "coordinate-rotation-g68" => Some(Self::CoordinateRotationG68),
            "coordinate-scaling-g51" => Some(Self::CoordinateScalingG51),
            "probing-g38" => Some(Self::ProbingG38),
            "threading-g33" => Some(Self::ThreadingG33),
            "rigid-tapping-g84" => Some(Self::RigidTappingG84),
            "smoothing-g5-1" => Some(Self::SmoothingG51),
            "subprogram-return-m99" => Some(Self::SubprogramReturnM99),
            _ => None,
        }
    }
}

// ── ShapedCutterProfile ──────────────────────────────────────────────────────────────────────────

/// Individual shaped cutter profile exercised for GPU-vs-CPU volumetric stock parity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapedCutterProfile {
    BallNose,
    VBit,
    Lollipop,
    ChamferMill,
    DovetailCutter,
    ThreadMill,
}

impl StepParam for ShapedCutterProfile {
    const TYPE_NAME: &'static str = "ShapedCutterProfile";
    const VARIANTS: &'static [&'static str] = &[
        "ball-nose",
        "v-bit",
        "lollipop",
        "chamfer-mill",
        "dovetail-cutter",
        "thread-mill",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "ball-nose" => Some(Self::BallNose),
            "v-bit" => Some(Self::VBit),
            "lollipop" => Some(Self::Lollipop),
            "chamfer-mill" => Some(Self::ChamferMill),
            "dovetail-cutter" => Some(Self::DovetailCutter),
            "thread-mill" => Some(Self::ThreadMill),
            _ => None,
        }
    }
}

// ── BackplotHazardKind ───────────────────────────────────────────────────────────────────────────

/// Individual physical machining hazard detected during standalone external G-code simulation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotHazardKind {
    FluteReach,
    ToolHolderCollision,
    UnsafePlunge,
}

impl StepParam for BackplotHazardKind {
    const TYPE_NAME: &'static str = "BackplotHazardKind";
    const VARIANTS: &'static [&'static str] =
        &["flute-reach", "tool-holder-collision", "unsafe-plunge"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flute-reach" => Some(Self::FluteReach),
            "tool-holder-collision" => Some(Self::ToolHolderCollision),
            "unsafe-plunge" => Some(Self::UnsafePlunge),
            _ => None,
        }
    }
}

// ── BackplotDialectProgram ───────────────────────────────────────────────────────────────────────

/// Valid standalone external G-code program dialect family.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotDialectProgram {
    ImperialInch,
    CircularArcs,
    CannedDrilling,
    Rotary4thAxis,
}

impl StepParam for BackplotDialectProgram {
    const TYPE_NAME: &'static str = "BackplotDialectProgram";
    const VARIANTS: &'static [&'static str] = &[
        "imperial-inch",
        "circular-arcs",
        "canned-drilling",
        "4th-axis-rotary",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "imperial-inch" => Some(Self::ImperialInch),
            "circular-arcs" => Some(Self::CircularArcs),
            "canned-drilling" => Some(Self::CannedDrilling),
            "4th-axis-rotary" => Some(Self::Rotary4thAxis),
            _ => None,
        }
    }
}

// ── BackplotParseRejectKind ──────────────────────────────────────────────────────────────────────

/// Error-severity parse rejection class verified in standalone G-code backplot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotParseRejectKind {
    UnsupportedControllerCode,
    MalformedArcGeometry,
}

impl StepParam for BackplotParseRejectKind {
    const TYPE_NAME: &'static str = "BackplotParseRejectKind";
    const VARIANTS: &'static [&'static str] =
        &["unsupported-controller-code", "malformed-arc-geometry"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unsupported-controller-code" => Some(Self::UnsupportedControllerCode),
            "malformed-arc-geometry" => Some(Self::MalformedArcGeometry),
            _ => None,
        }
    }
}

// ── ViewportHeatmapMode ──────────────────────────────────────────────────────────────────────────

/// Stock simulation viewport heatmap display mode (`error`, `cutting-speed`, `surface-finish`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewportHeatmapMode {
    Error,
    CuttingSpeed,
    SurfaceFinish,
}

impl StepParam for ViewportHeatmapMode {
    const TYPE_NAME: &'static str = "ViewportHeatmapMode";
    const VARIANTS: &'static [&'static str] = &["error", "cutting-speed", "surface-finish"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error" => Some(Self::Error),
            "cutting-speed" => Some(Self::CuttingSpeed),
            "surface-finish" => Some(Self::SurfaceFinish),
            _ => None,
        }
    }
}

// ── SetupStockModeChoice ─────────────────────────────────────────────────────────────────────────

/// Individual setup stock mode exercised in `stock_modes_and_validation.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStockModeChoice {
    RelativeBox,
    FixedBox,
    RelativeCylinder,
    FixedCylinder,
}

impl StepParam for SetupStockModeChoice {
    const TYPE_NAME: &'static str = "SetupStockModeChoice";
    const VARIANTS: &'static [&'static str] = &[
        "relative-box",
        "fixed-box",
        "relative-cylinder",
        "fixed-cylinder",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "relative-box" => Some(Self::RelativeBox),
            "fixed-box" => Some(Self::FixedBox),
            "relative-cylinder" => Some(Self::RelativeCylinder),
            "fixed-cylinder" => Some(Self::FixedCylinder),
            _ => None,
        }
    }
}

// ── StockValidationErrorKind ─────────────────────────────────────────────────────────────────────

/// Specific stock validation error reason asserted in `stock_modes_and_validation.feature`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockValidationErrorKind {
    StockSmallerThanPart,
    NonPositiveStockBounds,
    SameSetupCarryover,
    LaterSetupCarryover,
}

impl StepParam for StockValidationErrorKind {
    const TYPE_NAME: &'static str = "StockValidationErrorKind";
    const VARIANTS: &'static [&'static str] = &[
        "stock-smaller-than-part",
        "non-positive-stock-bounds",
        "same-setup-carryover",
        "later-setup-carryover",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-smaller-than-part" => Some(Self::StockSmallerThanPart),
            "non-positive-stock-bounds" => Some(Self::NonPositiveStockBounds),
            "same-setup-carryover" => Some(Self::SameSetupCarryover),
            "later-setup-carryover" => Some(Self::LaterSetupCarryover),
            _ => None,
        }
    }
}

// ── SetupConfigValidationErrorKind ───────────────────────────────────────────────────────────────

/// Specific setup configuration validation error reason asserted across `behavior/setups/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupConfigValidationErrorKind {
    StockExceedsViseJawCapacity,
    InvertedZHeightPlanes,
    RotaryOpOn3AxisSetup,
    CadFeatureWcsOnPure2d,
    NegativeKeepoutClearance,
}

impl StepParam for SetupConfigValidationErrorKind {
    const TYPE_NAME: &'static str = "SetupConfigValidationErrorKind";
    const VARIANTS: &'static [&'static str] = &[
        "stock-exceeds-vise-jaw-capacity",
        "inverted-z-height-planes",
        "rotary-op-on-3-axis-setup",
        "cad-feature-wcs-on-pure-2d",
        "negative-keepout-clearance",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-exceeds-vise-jaw-capacity" => Some(Self::StockExceedsViseJawCapacity),
            "inverted-z-height-planes" => Some(Self::InvertedZHeightPlanes),
            "rotary-op-on-3-axis-setup" => Some(Self::RotaryOpOn3AxisSetup),
            "cad-feature-wcs-on-pure-2d" => Some(Self::CadFeatureWcsOnPure2d),
            "negative-keepout-clearance" => Some(Self::NegativeKeepoutClearance),
            _ => None,
        }
    }
}

// ── MultiModelAlignPlane ─────────────────────────────────────────────────────────────────────────

/// Shared reference plane for multi-model part alignment (`bottom`, `top`, `center`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiModelAlignPlane {
    Bottom,
    Top,
    Center,
}

impl StepParam for MultiModelAlignPlane {
    const TYPE_NAME: &'static str = "MultiModelAlignPlane";
    const VARIANTS: &'static [&'static str] = &["bottom", "top", "center"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "bottom" => Some(Self::Bottom),
            "top" => Some(Self::Top),
            "center" => Some(Self::Center),
            _ => None,
        }
    }
}

// ── MultiModelPoseOp ─────────────────────────────────────────────────────────────────────────────

/// Individual part pose operation (`axis-angle`, `flat-face`, `z-level`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiModelPoseOp {
    AxisAngle,
    FlatFace,
    ZLevel,
}

impl StepParam for MultiModelPoseOp {
    const TYPE_NAME: &'static str = "MultiModelPoseOp";
    const VARIANTS: &'static [&'static str] = &["axis-angle", "flat-face", "z-level"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "axis-angle" => Some(Self::AxisAngle),
            "flat-face" => Some(Self::FlatFace),
            "z-level" => Some(Self::ZLevel),
            _ => None,
        }
    }
}

// ── MultiModelArrangeFault ───────────────────────────────────────────────────────────────────────

/// Single invalid arrangement fault (`negative-spacing`, `unknown-part-id`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MultiModelArrangeFault {
    NegativeSpacing,
    UnknownPartId,
}

impl StepParam for MultiModelArrangeFault {
    const TYPE_NAME: &'static str = "MultiModelArrangeFault";
    const VARIANTS: &'static [&'static str] = &["negative-spacing", "unknown-part-id"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "negative-spacing" => Some(Self::NegativeSpacing),
            "unknown-part-id" => Some(Self::UnknownPartId),
            _ => None,
        }
    }
}

// ── Block123OrientationChoice ────────────────────────────────────────────────────────────────────

/// Face-up orientation for 1-2-3 setup block workholding (`flat-1-up`, `on-edge-2-up`, `standing-3-up`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum Block123OrientationChoice {
    Flat1Up,
    OnEdge2Up,
    Standing3Up,
}

impl Block123OrientationChoice {
    #[must_use]
    pub const fn to_cam_orientation(self) -> chip_cam::Block123Orientation {
        match self {
            Self::Flat1Up => chip_cam::Block123Orientation::Flat1Up,
            Self::OnEdge2Up => chip_cam::Block123Orientation::OnEdge2Up,
            Self::Standing3Up => chip_cam::Block123Orientation::Standing3Up,
        }
    }
}

impl StepParam for Block123OrientationChoice {
    const TYPE_NAME: &'static str = "Block123OrientationChoice";
    const VARIANTS: &'static [&'static str] = &["flat-1-up", "on-edge-2-up", "standing-3-up"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flat-1-up" => Some(Self::Flat1Up),
            "on-edge-2-up" => Some(Self::OnEdge2Up),
            "standing-3-up" => Some(Self::Standing3Up),
            _ => None,
        }
    }
}

// ── MisplacedPlateHardwareKind ───────────────────────────────────────────────────────────────────

/// Single incompatible fixture-plate hardware placement (`dowel-pin-on-threaded-hole`, `clamp-on-reamed-hole`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MisplacedPlateHardwareKind {
    DowelPinOnThreadedHole,
    ClampOnReamedHole,
}

impl StepParam for MisplacedPlateHardwareKind {
    const TYPE_NAME: &'static str = "MisplacedPlateHardwareKind";
    const VARIANTS: &'static [&'static str] =
        &["dowel-pin-on-threaded-hole", "clamp-on-reamed-hole"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "dowel-pin-on-threaded-hole" => Some(Self::DowelPinOnThreadedHole),
            "clamp-on-reamed-hole" => Some(Self::ClampOnReamedHole),
            _ => None,
        }
    }
}

// ── RotaryKeepoutOpKind ──────────────────────────────────────────────────────────────────────────

/// Rotary operation strategy exercised in rotary axial keep-out avoidance scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RotaryKeepoutOpKind {
    Rotary2Linear,
    Rotary4AxisSim,
}

impl StepParam for RotaryKeepoutOpKind {
    const TYPE_NAME: &'static str = "RotaryKeepoutOpKind";
    const VARIANTS: &'static [&'static str] = &["rotary-2-linear", "rotary-4-axis-sim"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rotary-2-linear" => Some(Self::Rotary2Linear),
            "rotary-4-axis-sim" => Some(Self::Rotary4AxisSim),
            _ => None,
        }
    }
}

// ── SimRoutingSetupKind ──────────────────────────────────────────────────────────────────────────

/// Setup class tested for default automatic stock simulation engine selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimRoutingSetupKind {
    ThreeAxis25d,
    ThreeDVolumetric,
    FourthAxisRotary,
}

impl StepParam for SimRoutingSetupKind {
    const TYPE_NAME: &'static str = "SimRoutingSetupKind";
    const VARIANTS: &'static [&'static str] = &["3-axis-25d", "3d-volumetric", "4th-axis-rotary"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "3-axis-25d" => Some(Self::ThreeAxis25d),
            "3d-volumetric" => Some(Self::ThreeDVolumetric),
            "4th-axis-rotary" => Some(Self::FourthAxisRotary),
            _ => None,
        }
    }
}

// ── InvalidSimConfigFault ────────────────────────────────────────────────────────────────────────

/// Single-fault invalid stock simulation configuration error class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
pub enum InvalidSimConfigFault {
    UnknownSimulationEngine,
    UnknownComputeBackend,
    UnknownResolutionTier,
}

impl InvalidSimConfigFault {
    /// Canonical structured error code string for this fault class.
    #[must_use]
    pub const fn as_code(self) -> &'static str {
        match self {
            Self::UnknownSimulationEngine => "unknown-simulation-engine",
            Self::UnknownComputeBackend => "unknown-compute-backend",
            Self::UnknownResolutionTier => "unknown-resolution-tier",
        }
    }
}

impl StepParam for InvalidSimConfigFault {
    const TYPE_NAME: &'static str = "InvalidSimConfigFault";
    const VARIANTS: &'static [&'static str] = &[
        "unknown-simulation-engine",
        "unknown-compute-backend",
        "unknown-resolution-tier",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "unknown-simulation-engine" => Some(Self::UnknownSimulationEngine),
            "unknown-compute-backend" => Some(Self::UnknownComputeBackend),
            "unknown-resolution-tier" => Some(Self::UnknownResolutionTier),
            _ => None,
        }
    }
}
