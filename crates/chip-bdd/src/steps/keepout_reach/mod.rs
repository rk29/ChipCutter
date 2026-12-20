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

pub(crate) use keepout_25d_3d::{
    setup_sketched_partial_keepout_on_active_op, then_fully_blocked_empty_toolpath,
};
#[cfg(test)]
pub use reach_advisor::{
    verify_deep_helical_bore_three_hazards, verify_single_tool_reach_finding,
    verify_spindle_power_tier_outcome,
};
pub use state::*;
#[cfg(test)]
pub use verify::{
    verify_drill_skips_blocked_hole, verify_no_cuts_inside_keepout_rect,
    verify_unblocked_cuts_remain,
};

use crate::registry::StepRegistry;

/// Registers all fixture/keep-out avoidance, reach inspection, and Machinability Advisor steps.
pub fn register(reg: &mut StepRegistry) {
    keepout_25d_3d::register(reg);
    keepout_rotary::register(reg);
    reach_advisor::register(reg);
}
