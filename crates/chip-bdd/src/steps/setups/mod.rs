//! Setup, WCS, Stock, Height Hierarchy, Workholding Fixtures, Keep-Out Regions,
//! Workholding Wizards, Two-Sided Carryover, and 4th-Axis Rotary Setup BDD steps.

mod carryover;
mod expanded_workholding;
mod fixtures_keepout;
mod heights;
mod helpers;
pub mod multi_model;
pub(crate) mod multimodel_placement;
pub(crate) mod nesting_patterns;
mod rotary;
mod state;
mod stock;
#[cfg(test)]
mod tests;
mod wcs;
mod wcs_and_pure2d;
mod wizards;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use carryover::verify_90_degree_indexed_carryover_start;
pub(crate) use expanded_workholding::{
    add_two_pocket_sketch_and_op, configure_encroaching_parallels_pass,
    then_reloaded_project_preserves_block123, then_validation_reports_jaw_opening_error,
    verify_encroaching_parallels_collision,
};
#[cfg(test)]
pub use heights::verify_inverted_heights_validation_error;
#[cfg(test)]
pub use multi_model::{
    verify_setup_stock_encloses_only_included_part,
    verify_setup_toolpath_machines_only_included_part,
};
pub use state::SetupsState;
#[cfg(test)]
pub use stock::verify_stock_validation_error;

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
    multimodel_placement::register(reg);
    nesting_patterns::register(reg);
}
