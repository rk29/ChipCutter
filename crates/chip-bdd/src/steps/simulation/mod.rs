//! Stock simulation, 6-rule crash/gouge verification, volumetric/rotary simulation,
//! and metrology BDD steps.

mod setup_sim;
mod state;
mod surface_finish;
mod volumetric_and_collision;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use setup_sim::{verify_max_gouge_within_tolerance, verify_uncut_tab_bridges_in_stock};
pub use state::SimulationState;
pub use volumetric_and_collision::{verify_diagnostics_contain, verify_diagnostics_lack_kinds};

/// Registers all stock simulation and crash/gouge verification BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    setup_sim::register(reg);
    surface_finish::register(reg);
    volumetric_and_collision::register(reg);
}
