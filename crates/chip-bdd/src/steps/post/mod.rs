//! G-code post-processing, dialect compliance, machine profile guards, travel-envelope
//! validation, and helical thread-milling post-processing BDD steps.

mod dialects_and_datum;
mod dialects_and_split;
mod extended_controls;
pub(crate) mod portable_profiles;
mod posting;
mod profile_guards;
mod state;
mod thread_mill;

use crate::registry::StepRegistry;

#[cfg(test)]
pub use dialects_and_datum::{
    verify_all_comments_use_semicolon, verify_arcs_have_absolute_ijk_centers,
    verify_arcs_use_radius_r_format, verify_emits_extended_wcs_g59_1,
    verify_emits_g90_1_absolute_arc_mode, verify_emits_linear_cutting_moves,
    verify_emits_m0_manual_tool_changes, verify_has_planar_arcs, verify_header_datum_pin_offset,
    verify_header_wcs_zero_at_datum_pin, verify_max_line_length_bounded,
    verify_multi_op_continuous_rotary_no_spurious_unwind, verify_omits_probe_datum_comment_block,
    verify_probe_datum_comment_block, verify_replace_x_rotary_wrap_gcode, verify_zero_arc_commands,
    verify_zero_helical_arcs,
};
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
    dialects_and_datum::register(reg);
    portable_profiles::register(reg);
}
