//! G-code post-processing, dialect compliance, machine profile guards, travel-envelope
//! validation, and helical thread-milling post-processing BDD steps.

mod dialects_and_split;
mod extended_controls;
mod posting;
mod profile_guards;
mod state;
mod thread_mill;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use extended_controls::{
    verify_carvera_3axis_gcode, verify_carvera_4axis_unwind_mode_gcode,
    verify_extended_wcs_rejected, verify_machine_limit_validation_report,
    verify_machine_limit_violation_report, verify_post_emits_all_controls,
    verify_post_emits_canned_cycles, verify_post_emits_coolant,
    verify_post_emits_coolant_and_canned_cycles, verify_post_emits_cutter_comp,
    verify_post_emits_cutter_comp_and_vertical_arcs, verify_post_emits_line_numbers,
    verify_post_emits_line_numbers_and_path_blending, verify_post_emits_path_blending,
    verify_post_emits_vertical_arcs, verify_reimported_machine_profile_matches,
    verify_reimported_post_profile_matches, verify_reimported_profiles_match,
};
#[cfg(test)]
pub use posting::verify_atc_tool_change_sequences;
pub(crate) use posting::when_post_gcode_for_setup;
pub(crate) use profile_guards::then_verify_travel_limit_warning;
pub use state::PostState;

/// Registers all G-code post-processing and machine profile BDD steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    posting::register(reg);
    dialects_and_split::register(reg);
    profile_guards::register(reg);
    thread_mill::register(reg);
    extended_controls::register(reg);
}
