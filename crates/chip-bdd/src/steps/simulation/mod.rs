//! Stock simulation, 6-rule crash/gouge verification, volumetric/rotary simulation,
//! and metrology BDD steps.

mod extended;
mod setup_sim;
mod state;

use crate::registry::StepRegistry;

pub use extended::{verify_diagnostics_contain, verify_diagnostics_lack_kinds};
#[cfg(test)]
pub use setup_sim::{verify_max_gouge_within_tolerance, verify_uncut_tab_bridges_in_stock};
pub use state::SimulationState;

/// Registers all stock simulation and crash/gouge verification BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    setup_sim::register(reg);
    extended::register(reg);
}
