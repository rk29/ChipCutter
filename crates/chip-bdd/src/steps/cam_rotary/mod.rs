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
#[cfg(test)]
pub use verify::{verify_indexed_rotary_angle_report, verify_indexed_rotary_retract_report};

use crate::registry::StepRegistry;

/// Registers all 4th-axis rotary machining step definitions.
pub fn register(reg: &mut StepRegistry) {
    rotary_core::register(reg);
    rotary_quality::register(reg);
    rotary_hardening::register(reg);
    open_pocket_stubs::register(reg);
}
