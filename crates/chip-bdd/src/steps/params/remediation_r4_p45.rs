//! Closed-set [`StepParam`] domain enums for Wave 2.5 Remediation `p45-r4`
//! (interactive workholding wizards & simulation stock heatmap visual modes).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<GuiWorkholdingWizard>();
    reg.register_param::<SimHeatmapVisualMode>();
}

// ── GuiWorkholdingWizard ─────────────────────────────────────────────────────────────────────────

/// Closed-set interactive desktop workholding wizard modal (`p45-r4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuiWorkholdingWizard {
    DowelFlip,
    SoftJaw,
    FixturePlate,
}

impl StepParam for GuiWorkholdingWizard {
    const TYPE_NAME: &'static str = "GuiWorkholdingWizard";
    const VARIANTS: &'static [&'static str] = &["dowel-flip", "soft-jaw", "fixture-plate"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "dowel-flip" => Some(Self::DowelFlip),
            "soft-jaw" => Some(Self::SoftJaw),
            "fixture-plate" => Some(Self::FixturePlate),
            _ => None,
        }
    }
}

// ── SimHeatmapVisualMode ─────────────────────────────────────────────────────────────────────────

/// Closed-set simulation machined-stock heatmap shading mode (`p45-r4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SimHeatmapVisualMode {
    ErrorDeviation,
    CuttingSpeed,
    SurfaceFinish,
}

impl StepParam for SimHeatmapVisualMode {
    const TYPE_NAME: &'static str = "SimHeatmapVisualMode";
    const VARIANTS: &'static [&'static str] =
        &["error-deviation", "cutting-speed", "surface-finish"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "error-deviation" => Some(Self::ErrorDeviation),
            "cutting-speed" => Some(Self::CuttingSpeed),
            "surface-finish" => Some(Self::SurfaceFinish),
            _ => None,
        }
    }
}
