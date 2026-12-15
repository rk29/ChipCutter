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
    setup_fixture_trimmed_25d_and_3d, setup_sketched_partial_keepout_on_active_op,
    then_fully_blocked_empty_toolpath,
};
pub(crate) use reach_advisor::{
    try_apply_advisor_fixes, try_run_advisor, try_verify_advisor_flags_critical,
    try_verify_advisor_zero_critical,
};
pub use state::*;
#[cfg(test)]
pub use verify::{
    verify_drill_skips_blocked_hole, verify_no_cuts_inside_keepout_rect,
    verify_unblocked_cuts_remain,
};

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Registers all fixture/keep-out avoidance, reach inspection, and Machinability Advisor steps.
pub fn register(reg: &mut StepRegistry) {
    keepout_25d_3d::register(reg);
    keepout_rotary::register(reg);
    reach_advisor::register(reg);
}

/// Dispatches canonical `When I generate toolpaths for the setup` when keep-out / rapid-avoidance
/// scenario state is active.
pub(crate) fn try_generate_keepout_toolpaths(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.keepout_reach.rapid_avoid.is_some() {
        return Some(keepout_25d_3d::when_gen_rapid_avoid(world));
    }
    if world.keepout_reach.fixture_trim_25d_3d.is_some() {
        return Some(keepout_25d_3d::when_gen_fixture_trimmed_25d_and_3d(world));
    }
    None
}

/// Dispatches canonical `When I run stock simulation across all setups` when 2.5D/3D fixture-trimmed
/// scenario state is active.
pub(crate) fn try_sim_fixture_trimmed(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.keepout_reach.fixture_trim_25d_3d.is_some() {
        return Some(keepout_25d_3d::when_sim_fixture_trimmed_25d_and_3d(world));
    }
    None
}

pub(crate) fn try_verify_fixture_trimmed_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.keepout_reach.fixture_trim_25d_3d.is_some() {
        return Some(keepout_25d_3d::then_fixture_trimmed_zero_collisions_and_crashes(world));
    }
    None
}
