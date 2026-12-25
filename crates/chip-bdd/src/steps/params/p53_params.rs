//! Closed-set [`StepParam`] domain enums for Phase 53 Setup & Operation Lifecycle Parity
//! (`behavior/project/setup_and_operation_lifecycle_parity.feature`).

use crate::{registry::StepRegistry, template::StepParam};

/// Registers all Phase 53 lifecycle parity parameter types.
pub fn register(reg: &mut StepRegistry) {
    reg.register_param::<P53OpLifecycleChange>();
    reg.register_param::<P53SetupLifecycleFault>();
}

/// Upstream roughing operation lifecycle change applied before verifying downstream Rest Machining
/// invalidation across all 4 surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P53OpLifecycleChange {
    ReorderAfterRest,
    SuppressOperation,
    DuplicateOperation,
    RemoveOperation,
}

impl StepParam for P53OpLifecycleChange {
    const TYPE_NAME: &'static str = "P53OpLifecycleChange";
    const VARIANTS: &'static [&'static str] = &[
        "reorder-after-rest",
        "suppress-operation",
        "duplicate-operation",
        "remove-operation",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "reorder-after-rest" => Some(Self::ReorderAfterRest),
            "suppress-operation" => Some(Self::SuppressOperation),
            "duplicate-operation" => Some(Self::DuplicateOperation),
            "remove-operation" => Some(Self::RemoveOperation),
            _ => None,
        }
    }
}

/// Single-fault invalid setup lifecycle request class verified identically across GUI, CLI, MCP,
/// and InProcess surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P53SetupLifecycleFault {
    BlankSetupName,
    OutOfRangeSetupIndex,
    RemovingLastSetup,
}

impl StepParam for P53SetupLifecycleFault {
    const TYPE_NAME: &'static str = "P53SetupLifecycleFault";
    const VARIANTS: &'static [&'static str] = &[
        "blank-setup-name",
        "out-of-range-setup-index",
        "removing-last-setup",
    ];

    fn parse(token: &str) -> Option<Self> {
        match token {
            "blank-setup-name" => Some(Self::BlankSetupName),
            "out-of-range-setup-index" => Some(Self::OutOfRangeSetupIndex),
            "removing-last-setup" => Some(Self::RemovingLastSetup),
            _ => None,
        }
    }
}
