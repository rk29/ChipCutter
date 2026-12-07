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
    if world.keepout_reach.multi_op_keepout.is_some() {
        return Some(keepout_25d_3d::when_gen_multi_op_keepout(world));
    }
    None
}

/// Dispatches canonical `When I run stock simulation for the setup` when rapid-avoidance state is active.
pub(crate) fn try_sim_rapid_avoid(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.keepout_reach.rapid_avoid.is_some() {
        return Some(keepout_25d_3d::when_sim_rapid_avoid(world));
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

/// Dispatches canonical `When I run the Machinability Advisor on the setup` for keepout_reach scenarios.
pub(crate) fn try_run_advisor(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    reach_advisor::try_run_advisor(world)
}

/// Dispatches canonical `When I apply the recommended Machinability Advisor fixes` for keepout_reach scenarios.
pub(crate) fn try_apply_advisor_fixes(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    reach_advisor::try_apply_advisor_fixes(world)
}

pub(crate) fn try_verify_fixture_trimmed_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.keepout_reach.fixture_trim_25d_3d.is_some() {
        return Some(keepout_25d_3d::then_fixture_trimmed_zero_collisions_and_crashes(world));
    }
    None
}

pub(crate) fn try_verify_advisor_flags_critical(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    reach_advisor::try_verify_advisor_flags_critical(world)
}

pub(crate) fn try_verify_advisor_zero_critical(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    reach_advisor::try_verify_advisor_zero_critical(world)
}
