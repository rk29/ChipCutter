//! Step bindings and pure read-only verifiers for command-line completeness, automation fixture
//! & carryover parity, canonical report DTO & advisor parity, desktop safety gates, and machine
//! setup library commands / load-time drift re-sync.

pub mod cli_completeness;
pub mod dto_advisor_gui;
pub mod machine_library_resync;
pub mod mcp_parity;

use crate::registry::StepRegistry;

/// Registers all command-completeness, DTO/advisor parity, desktop safety gate, and machine
/// setup library / drift re-sync BDD steps.
pub fn register(reg: &mut StepRegistry) {
    cli_completeness::register(reg);
    mcp_parity::register(reg);
    dto_advisor_gui::register(reg);
    machine_library_resync::register(reg);
}
