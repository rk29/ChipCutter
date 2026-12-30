//! Canonical shared workholding wizard and fixture-catalog [`StepParam`] enums.

use crate::registry::StepRegistry;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<WorkholdingWizardKind>();
    reg.register_param::<SetupWorkholdingWizardKind>();
    reg.register_param::<WorkholdingFixtureKind>();
    reg.register_param::<WorkholdingFixturePreset>();
}

define_step_param! {
    /// Canonical 3-variant workholding wizard kind shared across GUI, CLI, MCP, and command-parity
    /// BDD steps (consolidating all surface-specific wizard token aliases without changing Gherkin).
    pub enum WorkholdingWizardKind {
        FlipJig => "flip-jig" | "two-sided-flip-jig" | "dowel-flip",
        SoftJaw => "soft-jaw" | "soft-jaws",
        FixturePlate => "fixture-plate" | "fixture-plate-workflow" | "fixture-plate-flip" | "plate-flip",
    }

    /// Setup-domain workholding automation wizard distinguishing modular fixture-plate flip vs.
    /// vise-to-fixture-plate dowel flip.
    pub enum SetupWorkholdingWizardKind {
        FlipJig => "flip-jig",
        AutoSoftJaw => "auto-soft-jaw",
        ModularFixturePlateFlip => "modular-fixture-plate-flip",
        ViseToFixturePlateDowelFlip => "vise-to-fixture-plate-dowel-flip",
    }

    /// Canonical parametric & catalog workholding fixture kind shared across CLI and GUI inspector
    /// fixture-addition steps.
    pub enum WorkholdingFixtureKind {
        Vise => "vise",
        VBlock => "v-block" | "vblock",
        Parallels => "parallels",
        Block123 => "block-123",
        StandardPrimitives => "standard-primitives",
        RotaryModule => "rotary-module" | "rotary",
        ImportedModel => "imported-model",
        Clamp => "clamp",
        Spoilboard => "spoilboard",
    }

    /// Canonical catalog workholding fixture preset shared across setup placement and MCP automation
    /// fixture placement steps.
    pub enum WorkholdingFixturePreset {
        VBlockWithOverheadClamp => "v-block-with-overhead-clamp",
        VBlockPair => "v-block-pair",
        LowProfileViseStepJaws => "low-profile-vise-step-jaws",
        LowProfileVise => "low-profile-vise",
        MatchedParallels => "matched-machinist-parallels" | "metric-parallels",
        SetupBlocks123 => "setup-blocks-1-2-3" | "setup-block-pair",
        RotaryModuleWithChuckAndTailstock => "rotary-module-with-chuck-and-tailstock" | "four-jaw-rotary-chuck",
        DefaultMetricFixturePlate => "default-metric-fixture-plate",
        FixturePlateWithPinsAndClamps => "fixture-plate-with-pins-and-clamps" | "fixture-plate-with-pins-and-clamp",
    }
}
