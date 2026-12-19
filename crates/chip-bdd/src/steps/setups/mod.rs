//! Setup, WCS, Stock, Height Hierarchy, Workholding Fixtures, Keep-Out Regions,
//! Workholding Wizards, Two-Sided Carryover, and 4th-Axis Rotary Setup BDD steps.

mod carryover;
mod expanded_workholding;
mod fixtures_keepout;
mod heights;
mod helpers;
pub mod multi_model;
pub(crate) mod p46_multimodel;
pub(crate) mod p47_nesting_patterns;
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

#[cfg(test)]
pub use carryover::verify_90_degree_indexed_carryover_start;
pub(crate) use expanded_workholding::{
    add_two_pocket_sketch_and_op, configure_encroaching_parallels_pass,
    then_reloaded_project_preserves_block123, then_validation_reports_jaw_opening_error,
    verify_encroaching_parallels_collision,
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
    multi_model::register(reg);
    p46_multimodel::register(reg);
    p47_nesting_patterns::register(reg);
}

pub(crate) fn when_run_stock_simulation_across_all_setups(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    carryover::when_run_stock_simulation_across_all_setups(world)
}

pub(crate) fn try_verify_safe_parallels_zero_collisions(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    expanded_workholding::try_verify_safe_parallels_zero_collisions(world)
}
