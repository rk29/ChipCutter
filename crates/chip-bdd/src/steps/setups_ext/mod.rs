//! Extended Setup, WCS, Stock, Height Hierarchy, Workholding Fixtures, Keep-Out Regions,
//! Workholding Wizards, and 4th-Axis Rotary Setup BDD steps (Domain 3).

mod fixtures_keepout;
mod heights;
mod helpers;
mod rotary;
mod state;
mod stock;
#[cfg(test)]
mod tests;
mod wcs;
mod wizards;

use crate::registry::StepRegistry;

pub use state::SetupsExtState;

pub fn register(reg: &mut StepRegistry) {
    wcs::register(reg);
    stock::register(reg);
    heights::register(reg);
    fixtures_keepout::register(reg);
    wizards::register(reg);
    rotary::register(reg);
}
