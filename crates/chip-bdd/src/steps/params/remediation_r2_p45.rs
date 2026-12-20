//! Closed-set [`StepParam`] domain enums for Phase 45 Wave 2.5 Remediation `p45-r2`
//! honest CLI subcommand coverage scenarios (`equivalence-class value discipline` & `the reusable step-library rule`).

use crate::{registry::StepRegistry, template::StepParam};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.register_param::<CliStockMode>();
    reg.register_param::<CliTransformScope>();
    reg.register_param::<CliProfileDomain>();
}

// ── CliStockMode ─────────────────────────────────────────────────────────────────────────────────

/// Setup stock geometry shape mode configured via `chipcutter setup set-stock --mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliStockMode {
    RelativeBox,
    FixedBox,
    RelativeCylinder,
    FixedCylinder,
}

impl CliStockMode {
    pub const ALL: [Self; 4] = [
        Self::RelativeBox,
        Self::FixedBox,
        Self::RelativeCylinder,
        Self::FixedCylinder,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RelativeBox => "relative-box",
            Self::FixedBox => "fixed-box",
            Self::RelativeCylinder => "relative-cylinder",
            Self::FixedCylinder => "fixed-cylinder",
        }
    }
}

impl StepParam for CliStockMode {
    const TYPE_NAME: &'static str = "CliStockMode";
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

// ── CliTransformScope ────────────────────────────────────────────────────────────────────────────

/// Target scope for command-line CAD model / setup pose transformation commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliTransformScope {
    ProjectModel,
    SetupPose,
    PartPlacement,
}

impl CliTransformScope {
    pub const ALL: [Self; 3] = [Self::ProjectModel, Self::SetupPose, Self::PartPlacement];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ProjectModel => "project-model",
            Self::SetupPose => "setup-pose",
            Self::PartPlacement => "part-placement",
        }
    }
}

impl StepParam for CliTransformScope {
    const TYPE_NAME: &'static str = "CliTransformScope";
    const VARIANTS: &'static [&'static str] = &["project-model", "setup-pose", "part-placement"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "project-model" => Some(Self::ProjectModel),
            "setup-pose" => Some(Self::SetupPose),
            "part-placement" => Some(Self::PartPlacement),
            _ => None,
        }
    }
}

// ── CliProfileDomain ─────────────────────────────────────────────────────────────────────────────

/// Shop configuration profile domain managed via `posts` or `machines` CLI subcommands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CliProfileDomain {
    PostProcessor,
    MachineDefinition,
}

impl CliProfileDomain {
    pub const ALL: [Self; 2] = [Self::PostProcessor, Self::MachineDefinition];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PostProcessor => "post-processor",
            Self::MachineDefinition => "machine-definition",
        }
    }
}

impl StepParam for CliProfileDomain {
    const TYPE_NAME: &'static str = "CliProfileDomain";
    const VARIANTS: &'static [&'static str] = &["post-processor", "machine-definition"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "post-processor" => Some(Self::PostProcessor),
            "machine-definition" => Some(Self::MachineDefinition),
            _ => None,
        }
    }
}
