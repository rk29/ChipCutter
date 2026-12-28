//! Closed-set [`StepParam`] domain enums for CAD Model Management, Associative Reload,
//! Persistence (`D8`), and Read-Only Filtered Generation (`D9`) 4-Driver Command Parity BDD steps.

use crate::{registry::StepRegistry, template::StepParam};

/// Semantic model role verified in model metadata scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P58ModelRole {
    Part,
    Fixture,
}

impl StepParam for P58ModelRole {
    const TYPE_NAME: &'static str = "P58ModelRole";
    const VARIANTS: &'static [&'static str] = &["part", "fixture"];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "part" => Some(Self::Part),
            "fixture" => Some(Self::Fixture),
            _ => None,
        }
    }
}

/// Single-fault classes for model management and associative CAD reload rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P58ModelReloadFault {
    DuplicateModelId,
    UnknownModelId,
    NonFiniteModelTransform,
    OutOfRangeModelIndex,
    ReloadNeedsRepickRejected,
}

impl P58ModelReloadFault {
    #[must_use]
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::DuplicateModelId => "duplicate-model-id",
            Self::UnknownModelId => "unknown-model-id",
            Self::NonFiniteModelTransform => "non-finite-model-transform",
            Self::OutOfRangeModelIndex => "out-of-range-model-index",
            Self::ReloadNeedsRepickRejected => "reload-needs-repick-rejected",
        }
    }
}

impl StepParam for P58ModelReloadFault {
    const TYPE_NAME: &'static str = "P58ModelReloadFault";
    const VARIANTS: &'static [&'static str] = &[
        "duplicate-model-id",
        "unknown-model-id",
        "non-finite-model-transform",
        "out-of-range-model-index",
        "reload-needs-repick-rejected",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "duplicate-model-id" => Some(Self::DuplicateModelId),
            "unknown-model-id" => Some(Self::UnknownModelId),
            "non-finite-model-transform" => Some(Self::NonFiniteModelTransform),
            "out-of-range-model-index" => Some(Self::OutOfRangeModelIndex),
            "reload-needs-repick-rejected" => Some(Self::ReloadNeedsRepickRejected),
            _ => None,
        }
    }
}

/// Single-fault classes for project creation and filtered toolpath generation rejection scenarios.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P58PersistenceGenFault {
    BlankNewProjectName,
    UnknownNewProjectMachine,
    UnknownFilteredOpId,
}

impl P58PersistenceGenFault {
    #[must_use]
    pub const fn as_token(self) -> &'static str {
        match self {
            Self::BlankNewProjectName => "blank-new-project-name",
            Self::UnknownNewProjectMachine => "unknown-new-project-machine",
            Self::UnknownFilteredOpId => "unknown-filtered-op-id",
        }
    }
}

impl StepParam for P58PersistenceGenFault {
    const TYPE_NAME: &'static str = "P58PersistenceGenFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-new-project-name",
        "unknown-new-project-machine",
        "unknown-filtered-op-id",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-new-project-name" => Some(Self::BlankNewProjectName),
            "unknown-new-project-machine" => Some(Self::UnknownNewProjectMachine),
            "unknown-filtered-op-id" => Some(Self::UnknownFilteredOpId),
            _ => None,
        }
    }
}

/// Registers all Phase 58 D8/D9 [`StepParam`] domain enums on `reg`.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P58ModelRole>();
    reg.register_param::<P58ModelReloadFault>();
    reg.register_param::<P58PersistenceGenFault>();
}
