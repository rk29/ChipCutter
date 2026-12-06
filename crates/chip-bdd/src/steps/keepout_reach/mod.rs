//! BDD step bindings, state, and negative assertion tests for fixture/keep-out avoidance,
//! tool reach inspection, and Machinability Advisor scenarios.
//!
//! Covers:
//! - `behavior/setups/keepout_and_fixture_avoidance.feature`
//! - `behavior/cam/reach_and_machinability_advisor.feature`

mod fixtures;
mod keepout_25d_3d;
mod keepout_rotary;
mod reach_advisor;
mod state;
mod verify;

pub use state::*;

use crate::registry::StepRegistry;

/// Registers all fixture/keep-out avoidance, reach inspection, and Machinability Advisor steps.
pub fn register(reg: &mut StepRegistry) {
    keepout_25d_3d::register(reg);
    keepout_rotary::register(reg);
    reach_advisor::register(reg);
}
