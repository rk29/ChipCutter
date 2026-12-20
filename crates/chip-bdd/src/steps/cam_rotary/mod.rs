//! BDD step bindings, state, and negative assertion tests for 4th-axis rotary machining
//! strategies, surface quality, metrology, and hardening.
//!
//! Covers `behavior/cam/rotary_4axis_strategies.feature` and
//! `behavior/cam/rotary_box_stock_and_eccentric_machining.feature`.

mod open_pocket_stubs;
mod rotary_core;
mod rotary_hardening;
mod rotary_quality;
mod state;
mod verify;

#[cfg(test)]
pub use open_pocket_stubs::{
    verify_indexed_open_pocket_cross_and_axial_bounds, verify_rotary_chuck_and_tailstock_guards,
    verify_rotary_holding_stub_probes,
};
pub(crate) use rotary_core::when_run_rotary_stock_simulation_for_setup;
#[cfg(test)]
pub use rotary_core::{
    verify_fixed_lateral_offset_flowline, verify_rotary_gen_error,
    verify_simultaneous_4axis_off_centerline,
};
#[cfg(test)]
pub use rotary_hardening::{
    verify_box_stock_rotary_metrics, verify_polar_void_vs_volumetric_warning,
    verify_stubbed_shaft_metrology,
};
pub(crate) use rotary_quality::then_wrap_over_360_warns;
#[cfg(test)]
pub use rotary_quality::verify_wrap_over_360_warning;
pub use state::*;

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Registers all 4th-axis rotary machining step definitions.
pub fn register(reg: &mut StepRegistry) {
    rotary_core::register(reg);
    rotary_quality::register(reg);
    rotary_hardening::register(reg);
    open_pocket_stubs::register(reg);
}

/// Dispatches canonical `When I generate toolpaths for the setup` when a two-op stepped-ceiling
/// comparison or dual-setup cusp-quality oracle is active.
pub(crate) fn try_generate_rotary_toolpaths(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.stepped_ceiling.is_some() {
        return Some(rotary_quality::when_gen_stepped_ceiling(world));
    }
    if world.cam_rotary.rotary_cusp_quality.is_some() {
        return Some(rotary_quality::when_gen_rotary_cusp_finishing(world));
    }
    None
}

/// Dispatches canonical `When I run 4th-axis-rotary stock simulation` when a custom
/// rotary simulation oracle or `cl_override` scenario is active.
pub(crate) fn try_run_rotary_sim(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.stepped_ceiling.is_some() {
        return Some(rotary_quality::when_sim_stepped_ceiling(world));
    }
    if world.cam_rotary.rotary_cusp_quality.is_some() {
        return Some(rotary_quality::when_sim_rotary_cusp_finishing(world));
    }
    if world.cam_rotary.eccentric_polar_void.is_some() {
        return Some(rotary_hardening::when_run_polar_void_sim(world));
    }
    if world.cam_rotary.stubbed_shaft_metrology.is_some() {
        return Some(rotary_hardening::when_run_stubbed_polar_sim(world));
    }
    None
}

/// Dispatches canonical `When I run volumetric-3d stock simulation` when a volumetric
/// rotary metrology or probe-ray scenario is active.
pub(crate) fn try_run_volumetric_rotary_sim(world: &mut BddWorld) -> Option<Result<(), StepError>> {
    if world.cam_rotary.rotary_metrology.is_some() {
        return Some(rotary_quality::when_run_rotary_metrology_sim(world));
    }
    if world.cam_rotary.rotary_offaxis_reach.is_some() {
        return Some(rotary_hardening::when_sim_offaxis_eccentric(world));
    }
    if world.cam_rotary.eccentric_polar_void.is_some() {
        return Some(rotary_hardening::when_run_volumetric_void_sim(world));
    }
    if world.cam_rotary.stubbed_shaft_metrology.is_some() {
        return Some(rotary_hardening::when_run_stubbed_volumetric_sim(world));
    }
    None
}
