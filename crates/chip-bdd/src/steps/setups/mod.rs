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

use crate::registry::StepRegistry;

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
