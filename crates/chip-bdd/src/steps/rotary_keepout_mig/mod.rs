//! BDD step bindings, state, and negative assertion tests for migrated 4th-axis rotary,
//! fixture/keep-out avoidance, tool reach inspection, and Machinability Advisor scenarios.
//!
//! Covers:
//! - `behavior/cam/rotary_4axis_strategies.feature` (10 scenarios)
//! - `behavior/setups/keepout_and_fixture_avoidance.feature` (6 scenarios)
//! - `behavior/cam/reach_and_machinability_advisor.feature` (4 scenarios)

mod fixtures;
mod keepout_25d_3d;
mod keepout_rotary;
mod reach_advisor;
mod rotary_core;
mod rotary_hardening;
mod rotary_quality;
mod state;
mod verify;

pub use state::*;

use crate::registry::StepRegistry;

/// Registers all rotary 4th-axis, fixture/keep-out avoidance, reach inspection,
/// and Machinability Advisor step definitions.
pub fn register(reg: &mut StepRegistry) {
    rotary_core::register(reg);
    rotary_quality::register(reg);
    rotary_hardening::register(reg);
    keepout_25d_3d::register(reg);
    keepout_rotary::register(reg);
    reach_advisor::register(reg);
}
