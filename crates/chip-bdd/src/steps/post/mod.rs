//! G-code post-processing, dialect compliance, machine profile guards, travel-envelope
//! validation, and helical thread-milling post-processing BDD steps.

mod dialects_and_split;
mod extended_controls;
mod posting;
mod profile_guards;
mod state;
mod thread_mill;

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(crate) use extended_controls::apply_extended_post_modifier;
#[cfg(test)]
pub use extended_controls::{
    verify_carvera_3axis_gcode, verify_carvera_4axis_unwind_gcode, verify_extended_wcs_rejected,
    verify_machine_limit_validation_report, verify_post_emits_all_controls,
    verify_reimported_profiles_match,
};
#[cfg(test)]
pub use posting::verify_atc_tool_change_sequences;
pub(crate) use profile_guards::then_verify_travel_limit_warning;
pub use state::PostState;
pub(crate) use thread_mill::setup_internal_and_external_thread_mill_ops;

/// Registers all G-code post-processing and machine profile BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    posting::register(reg);
    dialects_and_split::register(reg);
    profile_guards::register(reg);
    thread_mill::register(reg);
    extended_controls::register(reg);
}

pub(crate) fn try_validate_against_target_machine(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    profile_guards::try_validate_against_target_machine(world)
}
