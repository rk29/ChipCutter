//! Canonical shared workholding wizard and fixture-catalog [`StepParam`] enums.

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<WorkholdingWizardKind>();
    reg.register_param::<SetupWorkholdingWizardKind>();
    reg.register_param::<WorkholdingFixtureKind>();
    reg.register_param::<WorkholdingFixturePreset>();
}

// ── WorkholdingWizardKind ────────────────────────────────────────────────────────────────────────

/// Canonical 3-variant workholding wizard kind shared across GUI, CLI, MCP, and command-parity
/// BDD steps (consolidating all surface-specific wizard token aliases without changing Gherkin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingWizardKind {
    FlipJig,
    SoftJaw,
    FixturePlate,
}

impl WorkholdingWizardKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FlipJig => "flip-jig",
            Self::SoftJaw => "soft-jaw",
            Self::FixturePlate => "fixture-plate",
        }
    }
}

impl StepParam for WorkholdingWizardKind {
    const TYPE_NAME: &'static str = "WorkholdingWizardKind";
    const VARIANTS: &'static [&'static str] = &[
        "flip-jig",
        "two-sided-flip-jig",
        "dowel-flip",
        "soft-jaw",
        "soft-jaws",
        "fixture-plate",
        "fixture-plate-workflow",
        "fixture-plate-flip",
        "plate-flip",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flip-jig" | "two-sided-flip-jig" | "dowel-flip" => Some(Self::FlipJig),
            "soft-jaw" | "soft-jaws" => Some(Self::SoftJaw),
            "fixture-plate" | "fixture-plate-workflow" | "fixture-plate-flip" | "plate-flip" => {
                Some(Self::FixturePlate)
            }
            _ => None,
        }
    }
}

// ── SetupWorkholdingWizardKind ───────────────────────────────────────────────────────────────────

/// Setup-domain workholding automation wizard distinguishing modular fixture-plate flip vs.
/// vise-to-fixture-plate dowel flip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupWorkholdingWizardKind {
    FlipJig,
    AutoSoftJaw,
    ModularFixturePlateFlip,
    ViseToFixturePlateDowelFlip,
}

impl StepParam for SetupWorkholdingWizardKind {
    const TYPE_NAME: &'static str = "SetupWorkholdingWizardKind";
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

// ── WorkholdingFixtureKind ───────────────────────────────────────────────────────────────────────

/// Canonical parametric & catalog workholding fixture kind shared across CLI and GUI inspector
/// fixture-addition steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingFixtureKind {
    Vise,
    VBlock,
    Parallels,
    Block123,
    StandardPrimitives,
    RotaryModule,
    ImportedModel,
    Clamp,
    Spoilboard,
}

impl WorkholdingFixtureKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Vise => "vise",
            Self::VBlock => "v-block",
            Self::Parallels => "parallels",
            Self::Block123 => "block-123",
            Self::StandardPrimitives => "standard-primitives",
            Self::RotaryModule => "rotary-module",
            Self::ImportedModel => "imported-model",
            Self::Clamp => "clamp",
            Self::Spoilboard => "spoilboard",
        }
    }
}

impl StepParam for WorkholdingFixtureKind {
    const TYPE_NAME: &'static str = "WorkholdingFixtureKind";
    const VARIANTS: &'static [&'static str] = &[
        "vise",
        "v-block",
        "vblock",
        "parallels",
        "block-123",
        "standard-primitives",
        "rotary-module",
        "rotary",
        "imported-model",
        "clamp",
        "spoilboard",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "vise" => Some(Self::Vise),
            "v-block" | "vblock" => Some(Self::VBlock),
            "parallels" => Some(Self::Parallels),
            "block-123" => Some(Self::Block123),
            "standard-primitives" => Some(Self::StandardPrimitives),
            "rotary-module" | "rotary" => Some(Self::RotaryModule),
            "imported-model" => Some(Self::ImportedModel),
            "clamp" => Some(Self::Clamp),
            "spoilboard" => Some(Self::Spoilboard),
            _ => None,
        }
    }
}

// ── WorkholdingFixturePreset ─────────────────────────────────────────────────────────────────────

/// Canonical catalog workholding fixture preset shared across setup placement and MCP automation
/// fixture placement steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkholdingFixturePreset {
    VBlockWithOverheadClamp,
    VBlockPair,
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
        "v-block-pair",
        "low-profile-vise-step-jaws",
        "low-profile-vise",
        "matched-machinist-parallels",
        "metric-parallels",
        "setup-blocks-1-2-3",
        "setup-block-pair",
        "rotary-module-with-chuck-and-tailstock",
        "four-jaw-rotary-chuck",
        "default-metric-fixture-plate",
        "fixture-plate-with-pins-and-clamps",
        "fixture-plate-with-pins-and-clamp",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "v-block-with-overhead-clamp" => Some(Self::VBlockWithOverheadClamp),
            "v-block-pair" => Some(Self::VBlockPair),
            "low-profile-vise-step-jaws" => Some(Self::LowProfileViseStepJaws),
            "low-profile-vise" => Some(Self::LowProfileVise),
            "matched-machinist-parallels" | "metric-parallels" => Some(Self::MatchedParallels),
            "setup-blocks-1-2-3" | "setup-block-pair" => Some(Self::SetupBlocks123),
            "rotary-module-with-chuck-and-tailstock" | "four-jaw-rotary-chuck" => {
                Some(Self::RotaryModuleWithChuckAndTailstock)
            }
            "default-metric-fixture-plate" => Some(Self::DefaultMetricFixturePlate),
            "fixture-plate-with-pins-and-clamps" | "fixture-plate-with-pins-and-clamp" => {
                Some(Self::FixturePlateWithPinsAndClamps)
            }
            _ => None,
        }
    }
}
