//! Closed-set [`StepParam`] domain enums for Wave 2.5 Remediation `p45-r1`
//! (`behavior/cam/cam_tools_and_cad_edge_coverage.feature` and
//! `behavior/automation/mcp_executor_edge_coverage.feature`).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<RotarySpiralCoverageMode>();
    reg.register_param::<McpFixtureCatalogKind>();
    reg.register_param::<McpWorkholdingWizardKind>();
    reg.register_param::<McpBackplotStockKind>();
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

// ── McpFixtureCatalogKind ────────────────────────────────────────────────────────────────────────

/// Closed-set standard workholding fixture catalog class placed via local automation (`p45-r1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McpFixtureCatalogKind {
    LowProfileVise,
    VBlockPair,
    MetricParallels,
    SetupBlockPair,
    FixturePlateWithPinsAndClamp,
    FourJawRotaryChuck,
}

impl StepParam for McpFixtureCatalogKind {
    const TYPE_NAME: &'static str = "McpFixtureCatalogKind";
    const VARIANTS: &'static [&'static str] = &[
        "low-profile-vise",
        "v-block-pair",
        "metric-parallels",
        "setup-block-pair",
        "fixture-plate-with-pins-and-clamp",
        "four-jaw-rotary-chuck",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "low-profile-vise" => Some(Self::LowProfileVise),
            "v-block-pair" => Some(Self::VBlockPair),
            "metric-parallels" => Some(Self::MetricParallels),
            "setup-block-pair" => Some(Self::SetupBlockPair),
            "fixture-plate-with-pins-and-clamp" => Some(Self::FixturePlateWithPinsAndClamp),
            "four-jaw-rotary-chuck" => Some(Self::FourJawRotaryChuck),
            _ => None,
        }
    }
}

// ── McpWorkholdingWizardKind ─────────────────────────────────────────────────────────────────────

/// Closed-set workholding wizard workflow invoked via local automation (`p45-r1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McpWorkholdingWizardKind {
    FlipJig,
    FixturePlateFlip,
    SoftJaws,
}

impl StepParam for McpWorkholdingWizardKind {
    const TYPE_NAME: &'static str = "McpWorkholdingWizardKind";
    const VARIANTS: &'static [&'static str] = &["flip-jig", "fixture-plate-flip", "soft-jaws"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "flip-jig" => Some(Self::FlipJig),
            "fixture-plate-flip" => Some(Self::FixturePlateFlip),
            "soft-jaws" => Some(Self::SoftJaws),
            _ => None,
        }
    }
}

// ── McpBackplotStockKind ─────────────────────────────────────────────────────────────────────────

/// Closed-set stock definition mode for external G-code backplot verification (`p45-r1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum McpBackplotStockKind {
    ExplicitBox,
    CenteredBox,
    CylindricalBar,
}

impl StepParam for McpBackplotStockKind {
    const TYPE_NAME: &'static str = "McpBackplotStockKind";
    const VARIANTS: &'static [&'static str] = &["explicit-box", "centered-box", "cylindrical-bar"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "explicit-box" => Some(Self::ExplicitBox),
            "centered-box" => Some(Self::CenteredBox),
            "cylindrical-bar" => Some(Self::CylindricalBar),
            _ => None,
        }
    }
}
