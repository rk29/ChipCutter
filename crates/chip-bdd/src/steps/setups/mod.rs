//! Setup, WCS, Stock, Height Hierarchy, Workholding Fixtures, Keep-Out Regions,
//! Workholding Wizards, Two-Sided Carryover, and 4th-Axis Rotary Setup BDD steps.

mod carryover;
mod expanded_workholding;
mod fixtures_keepout;
mod heights;
mod helpers;
mod rotary;
mod state;
mod stock;
#[cfg(test)]
mod tests;
mod wcs;
mod wcs_and_pure2d;
mod wizards;

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub use state::SetupsState;

pub fn register(reg: &mut StepRegistry) {
    carryover::register(reg);
    wcs::register(reg);
    wcs_and_pure2d::register(reg);
    stock::register(reg);
    heights::register(reg);
    fixtures_keepout::register(reg);
    expanded_workholding::register(reg);
    wizards::register(reg);
    rotary::register(reg);
}

pub(crate) fn when_run_stock_simulation_across_all_setups(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    carryover::when_run_stock_simulation_across_all_setups(world)
}

pub(crate) fn try_sim_encroaching_parallels(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    expanded_workholding::try_sim_encroaching_parallels(world)
}

pub(crate) fn try_verify_safe_parallels_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    expanded_workholding::try_verify_safe_parallels_zero_collisions(world)
}

pub(crate) fn try_verify_encroaching_parallels_collision(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    expanded_workholding::try_verify_encroaching_parallels_collision(world)
}
