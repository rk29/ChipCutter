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
    reg.register_param::<WorkholdingStockCase>();
    reg.register_param::<ThroughHoleFillBehavior>();
    reg.register_param::<WorkholdingFixturePreset>();
    reg.register_param::<WorkholdingWizardKind>();
    reg.register_param::<FixedStockFault>();
    reg.register_param::<PartStockConfig>();
    reg.register_param::<PoseRotationMode>();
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
}

impl StepParam for StockSimMode {
    const TYPE_NAME: &'static str = "StockSimMode";
    const VARIANTS: &'static [&'static str] = &[
        "setup",
        "volumetric 3D",
        "4th-axis rotary",
        "multi-setup",
        "machined-part volumetric 3D",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "setup" => Some(Self::Setup),
            "volumetric 3D" => Some(Self::Volumetric3d),
            "4th-axis rotary" => Some(Self::Rotary4thAxis),
            "multi-setup" => Some(Self::MultiSetup),
            "machined-part volumetric 3D" => Some(Self::MachinedPartVolumetric3d),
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
    const VARIANTS: &'static [&'static str] = &["setup", "volumetric", "4th-axis rotary"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "setup" => Some(Self::Setup),
            "volumetric" => Some(Self::Volumetric),
            "4th-axis rotary" => Some(Self::Rotary4thAxis),
            _ => None,
        }
    }
}

// ── SimDiagSeverity ──────────────────────────────────────────────────────────────────────────────

/// Diagnostic severity qualifier asserted on stock simulation diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimDiagSeverity {
    ACritical,
    Any,
    CriticalPlural,
}

impl StepParam for SimDiagSeverity {
    const TYPE_NAME: &'static str = "SimDiagSeverity";
    const VARIANTS: &'static [&'static str] = &["a critical", "a", "critical"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a critical" => Some(Self::ACritical),
            "a" => Some(Self::Any),
            "critical" => Some(Self::CriticalPlural),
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
}

impl StepParam for SimDiagnosticKind {
    const TYPE_NAME: &'static str = "SimDiagnosticKind";
    const VARIANTS: &'static [&'static str] = &[
        "fixture collision",
        "rapid crash",
        "target-part gouge",
        "tool holder collision",
        "flute-reach",
        "chuck collision",
        "unsafe plunge",
        "neck-reach collision",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "fixture collision" => Some(Self::FixtureCollision),
            "rapid crash" => Some(Self::RapidCrash),
            "target-part gouge" => Some(Self::TargetPartGouge),
            "tool holder collision" => Some(Self::ToolHolderCollision),
            "flute-reach" => Some(Self::FluteReach),
            "chuck collision" => Some(Self::ChuckCollision),
            "unsafe plunge" => Some(Self::UnsafePlunge),
            "neck-reach collision" => Some(Self::NeckReachCollision),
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
        "critical crashes or gouges",
        "fixture collisions",
        "collisions",
        "shank rubs",
        "target-part gouges or holder collisions",
        "flute-reach diagnostics for the thread milling operation",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "critical crashes or gouges" => Some(Self::CriticalCrashesOrGouges),
            "fixture collisions" => Some(Self::FixtureCollisions),
            "collisions" => Some(Self::Collisions),
            "shank rubs" => Some(Self::ShankRubs),
            "target-part gouges or holder collisions" => {
                Some(Self::TargetPartGougesOrHolderCollisions)
            }
            "flute-reach diagnostics for the thread milling operation" => {
                Some(Self::ThreadMillFluteReach)
            }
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
    const VARIANTS: &'static [&'static str] = &[
        "valid rotary cutting moves",
        "a rotary move entering the chuck keep-out zone",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "valid rotary cutting moves" => Some(Self::ValidCuttingMoves),
            "a rotary move entering the chuck keep-out zone" => Some(Self::ChuckIntrudingMove),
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
    const VARIANTS: &'static [&'static str] = &["a later", "the same"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a later" => Some(Self::Later),
            "the same" => Some(Self::Same),
            _ => None,
        }
    }
}

// ── WorkholdingStockCase ─────────────────────────────────────────────────────────────────────────

/// Expanded workholding raw-stock & operation setup configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingStockCase {
    CylindricalStockAndOp,
    WithinLowProfileViseCapacity,
    WiderThanLowProfileViseCapacity,
    CentralThroughCutOp,
    RawStockAndOpAcrossStock,
}

impl StepParam for WorkholdingStockCase {
    const TYPE_NAME: &'static str = "WorkholdingStockCase";
    const VARIANTS: &'static [&'static str] = &[
        "cylindrical raw stock and a machining operation across the stock",
        "raw stock within the low-profile vise jaw capacity and a machining operation",
        "raw stock wider than the low-profile vise maximum jaw opening",
        "raw stock and a central through-cut machining operation",
        "raw stock and a machining operation across the stock",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "cylindrical raw stock and a machining operation across the stock" => {
                Some(Self::CylindricalStockAndOp)
            }
            "raw stock within the low-profile vise jaw capacity and a machining operation" => {
                Some(Self::WithinLowProfileViseCapacity)
            }
            "raw stock wider than the low-profile vise maximum jaw opening" => {
                Some(Self::WiderThanLowProfileViseCapacity)
            }
            "raw stock and a central through-cut machining operation" => {
                Some(Self::CentralThroughCutOp)
            }
            "raw stock and a machining operation across the stock" => {
                Some(Self::RawStockAndOpAcrossStock)
            }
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
        "filling through-holes machines inside",
        "keeping through-holes unfilled skips",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "filling through-holes machines inside" => Some(Self::FilledMachinesInside),
            "keeping through-holes unfilled skips" => Some(Self::UnfilledSkips),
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
        "a V-block fixture with an overhead clamp",
        "a low-profile vise preset with reversible step jaws",
        "a low-profile vise preset",
        "matched machinist parallels supporting the stock outer edges",
        "1-2-3 setup blocks in a selected face-up orientation",
        "a built-in 4th-axis rotary module fixture with configurable jaw chuck and tailstock",
        "a default metric modular fixture plate",
        "a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "a V-block fixture with an overhead clamp" => Some(Self::VBlockWithOverheadClamp),
            "a low-profile vise preset with reversible step jaws" => {
                Some(Self::LowProfileViseStepJaws)
            }
            "a low-profile vise preset" => Some(Self::LowProfileVise),
            "matched machinist parallels supporting the stock outer edges" => {
                Some(Self::MatchedParallels)
            }
            "1-2-3 setup blocks in a selected face-up orientation" => Some(Self::SetupBlocks123),
            "a built-in 4th-axis rotary module fixture with configurable jaw chuck and tailstock" => {
                Some(Self::RotaryModuleWithChuckAndTailstock)
            }
            "a default metric modular fixture plate" => Some(Self::DefaultMetricFixturePlate),
            "a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps" => {
                Some(Self::FixturePlateWithPinsAndClamps)
            }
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
        "Flip-Jig",
        "Auto Soft-Jaw",
        "modular fixture plate flip",
        "vise-to-fixture-plate dowel flip",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "Flip-Jig" => Some(Self::FlipJig),
            "Auto Soft-Jaw" => Some(Self::AutoSoftJaw),
            "modular fixture plate flip" => Some(Self::ModularFixturePlateFlip),
            "vise-to-fixture-plate dowel flip" => Some(Self::ViseToFixturePlateDowelFlip),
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
    const VARIANTS: &'static [&'static str] =
        &["smaller than the part", "with a non-positive dimension"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "smaller than the part" => Some(Self::SmallerThanPart),
            "with a non-positive dimension" => Some(Self::NonPositiveDimension),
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
    const VARIANTS: &'static [&'static str] = &[
        "default stock",
        "relative box raw stock",
        "cylindrical stock",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "default stock" => Some(Self::Default),
            "relative box raw stock" => Some(Self::RelativeBox),
            "cylindrical stock" => Some(Self::Cylindrical),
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
    const VARIANTS: &'static [&'static str] = &["axis-angle rotation", "Euler angles"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "axis-angle rotation" => Some(Self::AxisAngle),
            "Euler angles" => Some(Self::EulerAngles),
            _ => None,
        }
    }
}
