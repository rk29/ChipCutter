//! Stock simulation, 6-rule crash/gouge verification, volumetric/rotary simulation,
//! and metrology BDD steps.

pub mod backplot_dialects_and_faults;
pub mod engine_routing_and_preconditions;
pub mod gcode_extended_dialects;
pub mod gpu_and_scrub;
pub mod multipart_gouge_and_tabs;
pub mod oriented_stock_and_caliper;
pub mod rotary_tridexel_and_preview;
mod setup_sim;
pub mod standalone_backplot;
pub mod state;
pub mod surface_finish;
pub mod timeline_playback_and_finish;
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
    gcode_extended_dialects::register(reg);
    gpu_and_scrub::register(reg);
    engine_routing_and_preconditions::register(reg);
    multipart_gouge_and_tabs::register(reg);
    oriented_stock_and_caliper::register(reg);
    rotary_tridexel_and_preview::register(reg);
    setup_sim::register(reg);
    standalone_backplot::register(reg);
    surface_finish::register(reg);
    timeline_playback_and_finish::register(reg);
    volumetric_and_collision::register(reg);
}
