//! Closed-set [`StepParam`] domain enums for Wave 2.5 Remediation `p45-r3`
//! (Setup Inspector raw stock modes, WCS origin sources, and Tool Library filter scopes).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<RawStockModeChoice>();
    reg.register_param::<WcsOriginSourceChoice>();
    reg.register_param::<ToolLibraryScopeChoice>();
}

// ── RawStockModeChoice ───────────────────────────────────────────────────────────────────────────

/// Closed-set raw stock blank sizing mode selectable in the Setup Inspector Stock tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RawStockModeChoice {
    RelativeBox,
    FixedBox,
    RelativeCylinder,
    FixedCylinder,
}

impl StepParam for RawStockModeChoice {
    const TYPE_NAME: &'static str = "RawStockModeChoice";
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

// ── WcsOriginSourceChoice ────────────────────────────────────────────────────────────────────────

/// Closed-set WCS X0 Y0 Z0 origin anchor source selectable in the Setup Inspector WCS tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WcsOriginSourceChoice {
    StockBox,
    ModelBox,
    CadFeature,
    FixtureDatumPin,
}

impl StepParam for WcsOriginSourceChoice {
    const TYPE_NAME: &'static str = "WcsOriginSourceChoice";
    const VARIANTS: &'static [&'static str] =
        &["stock-box", "model-box", "cad-feature", "fixture-datum-pin"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "stock-box" => Some(Self::StockBox),
            "model-box" => Some(Self::ModelBox),
            "cad-feature" => Some(Self::CadFeature),
            "fixture-datum-pin" => Some(Self::FixtureDatumPin),
            _ => None,
        }
    }
}

// ── ToolLibraryScopeChoice ───────────────────────────────────────────────────────────────────────

/// Closed-set scope filter pills in the Tool Library dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolLibraryScopeChoice {
    All,
    Preferred,
    Custom,
}

impl StepParam for ToolLibraryScopeChoice {
    const TYPE_NAME: &'static str = "ToolLibraryScopeChoice";
    const VARIANTS: &'static [&'static str] = &["all-tools", "preferred-tools", "custom-tools"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "all-tools" => Some(Self::All),
            "preferred-tools" => Some(Self::Preferred),
            "custom-tools" => Some(Self::Custom),
            _ => None,
        }
    }
}
