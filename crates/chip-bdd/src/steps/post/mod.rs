//! G-code post-processing, dialect compliance, machine profile guards, travel-envelope
//! validation, and helical thread-milling post-processing BDD steps.

mod dialects_and_split;
mod posting;
mod profile_guards;
mod state;
mod thread_mill;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use posting::verify_atc_tool_change_sequences;
pub use state::PostState;

/// Registers all G-code post-processing and machine profile BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    posting::register(reg);
    dialects_and_split::register(reg);
    profile_guards::register(reg);
    thread_mill::register(reg);
}
