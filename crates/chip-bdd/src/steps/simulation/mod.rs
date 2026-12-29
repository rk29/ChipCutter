//! Stock simulation, 6-rule crash/gouge verification, volumetric/rotary simulation,
//! and metrology BDD steps.

pub mod backplot_dialects_and_faults;
pub mod engine_routing_and_preconditions;
pub mod gpu_and_scrub;
mod setup_sim;
pub mod standalone_backplot;
pub mod state;
pub mod surface_finish;
mod volumetric_and_collision;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use setup_sim::{
    verify_max_gouge_within_tolerance, verify_uncut_tab_bridges_in_stock,
    verify_zero_critical_diagnostics_in_results, verify_zero_fixture_collisions_in_results,
    verify_zero_rapid_into_stock_in_results,
};
pub use state::SimulationState;
pub use volumetric_and_collision::{verify_diagnostics_contain, verify_diagnostics_lack_kinds};

/// Registers all stock simulation and crash/gouge verification BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    backplot_dialects_and_faults::register(reg);
    gpu_and_scrub::register(reg);
    engine_routing_and_preconditions::register(reg);
    setup_sim::register(reg);
    standalone_backplot::register(reg);
    surface_finish::register(reg);
    volumetric_and_collision::register(reg);
}
