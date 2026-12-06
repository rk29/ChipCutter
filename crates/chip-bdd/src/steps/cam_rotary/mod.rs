//! BDD step bindings, state, and negative assertion tests for 4th-axis rotary machining
//! strategies, surface quality, metrology, and hardening.
//!
//! Covers `behavior/cam/rotary_4axis_strategies.feature`.

mod rotary_core;
mod rotary_hardening;
mod rotary_quality;
mod state;
mod verify;

pub use state::*;

use crate::registry::StepRegistry;

/// Registers all 4th-axis rotary machining step definitions.
pub fn register(reg: &mut StepRegistry) {
    rotary_core::register(reg);
    rotary_quality::register(reg);
    rotary_hardening::register(reg);
}
