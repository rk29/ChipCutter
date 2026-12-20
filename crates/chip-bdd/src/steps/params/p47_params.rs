//! Phase 47 closed-set `StepParam` domain enums (`equivalence-class value discipline`, `the reusable step-library rule`, `CI honesty guard`).

use crate::{registry::StepRegistry, template::StepParam};

/// Grain-direction rotation constraint for 2D sheet nesting scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrainRotationMode {
    Locked,
    GrainParallel,
    Orthogonal,
    AngleStep,
}

impl StepParam for GrainRotationMode {
    const TYPE_NAME: &'static str = "GrainRotationMode";
    const VARIANTS: &'static [&'static str] =
        &["locked", "grain-parallel", "orthogonal", "angle-step"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "locked" => Some(Self::Locked),
            "grain-parallel" => Some(Self::GrainParallel),
            "orthogonal" => Some(Self::Orthogonal),
            "angle-step" => Some(Self::AngleStep),
            _ => None,
        }
    }
}

/// Setup Inspector part pattern mode exercised in GUI nesting/pattern scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartPatternUiMode {
    RectangularArray,
    PolarArray,
    Mirrored,
}

impl StepParam for PartPatternUiMode {
    const TYPE_NAME: &'static str = "PartPatternUiMode";
    const VARIANTS: &'static [&'static str] = &["rectangular-array", "polar-array", "mirrored"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "rectangular-array" => Some(Self::RectangularArray),
            "polar-array" => Some(Self::PolarArray),
            "mirrored" => Some(Self::Mirrored),
            _ => None,
        }
    }
}

/// Desktop workspace theme variant for tabbed workspace UI checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceThemeKind {
    Light,
    Dark,
}

impl StepParam for WorkspaceThemeKind {
    const TYPE_NAME: &'static str = "WorkspaceThemeKind";
    const VARIANTS: &'static [&'static str] = &["light", "dark"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Single invalid rectangular part-pattern parameter fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartPatternFault {
    NonPositiveCount,
    NegativeSpacing,
}

impl StepParam for PartPatternFault {
    const TYPE_NAME: &'static str = "PartPatternFault";
    const VARIANTS: &'static [&'static str] = &["non-positive-count", "negative-spacing"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-positive-count" => Some(Self::NonPositiveCount),
            "negative-spacing" => Some(Self::NegativeSpacing),
            _ => None,
        }
    }
}

/// Single invalid 2D sheet nesting parameter fault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetNestFault {
    NonPositiveSheetWidth,
    NonPositiveSheetHeight,
    NegativeToolClearance,
    NegativeBorderMargin,
}

impl StepParam for SheetNestFault {
    const TYPE_NAME: &'static str = "SheetNestFault";
    const VARIANTS: &'static [&'static str] = &[
        "non-positive-sheet-width",
        "non-positive-sheet-height",
        "negative-tool-clearance",
        "negative-border-margin",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "non-positive-sheet-width" => Some(Self::NonPositiveSheetWidth),
            "non-positive-sheet-height" => Some(Self::NonPositiveSheetHeight),
            "negative-tool-clearance" => Some(Self::NegativeToolClearance),
            "negative-border-margin" => Some(Self::NegativeBorderMargin),
            _ => None,
        }
    }
}

/// Registers Phase 47 domain `StepParam` types on `reg`.
pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<GrainRotationMode>();
    reg.register_param::<WorkspaceThemeKind>();
    reg.register_param::<PartPatternFault>();
    reg.register_param::<SheetNestFault>();
}
