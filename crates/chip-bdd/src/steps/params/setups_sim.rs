//! Closed-set [`StepParam`] domain enums for Setups, Stock, Workholding, Fixtures, Rotary, and
//! Stock Simulation BDD step templates.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<StockSimMode>();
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
}

// ── StockSimMode ─────────────────────────────────────────────────────────────────────────────────

/// Stock simulation engine and execution scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StockSimMode {
    Setup,
    Volumetric3d,
    Rotary4thAxis,
    MultiSetup,
    MachinedPartVolumetric3d,
    GpuVolumetric3d,
    GpuRotary4Axis,
    GpuTopDown25d,
}

impl StepParam for StockSimMode {
    const TYPE_NAME: &'static str = "StockSimMode";
    const VARIANTS: &'static [&'static str] = &[
        "setup",
        "volumetric-3d",
        "4th-axis-rotary",
        "multi-setup",
        "machined-part-volumetric-3d",
        "gpu-volumetric-3d",
        "gpu-rotary-4-axis",
        "gpu-top-down-25d",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "setup" => Some(Self::Setup),
            "volumetric-3d" => Some(Self::Volumetric3d),
            "4th-axis-rotary" => Some(Self::Rotary4thAxis),
            "multi-setup" => Some(Self::MultiSetup),
            "machined-part-volumetric-3d" => Some(Self::MachinedPartVolumetric3d),
            "gpu-volumetric-3d" => Some(Self::GpuVolumetric3d),
            "gpu-rotary-4-axis" => Some(Self::GpuRotary4Axis),
            "gpu-top-down-25d" => Some(Self::GpuTopDown25d),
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
        "collisions",
        "shank-rubs",
        "target-part-gouges-or-holder-collisions",
        "thread-mill-flute-reach-diagnostics",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical-crashes-or-gouges" => Some(Self::CriticalCrashesOrGouges),
            "fixture-collisions" => Some(Self::FixtureCollisions),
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
    IncrementalAndInverseTimeRotary,
    FusionInchAndCylindricalHeaders,
    CannedCycleRetractPlanesAndFaults,
    HazardousControllerCodes,
}

impl StepParam for BackplotProgramKind {
    const TYPE_NAME: &'static str = "BackplotProgramKind";
    const VARIANTS: &'static [&'static str] = &[
        "r-mode-minor-and-major-arcs",
        "invalid-r-arc-faults",
        "incremental-and-inverse-time-rotary",
        "fusion-inch-and-cylindrical-headers",
        "canned-cycle-retract-planes-and-faults",
        "hazardous-controller-codes",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "r-mode-minor-and-major-arcs" => Some(Self::RModeMinorAndMajorArcs),
            "invalid-r-arc-faults" => Some(Self::InvalidRArcFaults),
            "incremental-and-inverse-time-rotary" => Some(Self::IncrementalAndInverseTimeRotary),
            "fusion-inch-and-cylindrical-headers" => Some(Self::FusionInchAndCylindricalHeaders),
            "canned-cycle-retract-planes-and-faults" => {
                Some(Self::CannedCycleRetractPlanesAndFaults)
            }
            "hazardous-controller-codes" => Some(Self::HazardousControllerCodes),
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
