//! BDD steps for 3D Surfacing & Overhang Protection, Undercuts & 3D Deburring,
//! 4th-Axis Rotary Machining, Operation Lifecycle/Rest Invalidation, Feedrate Optimization,
//! and the Machinability Advisor (per the behavior testing rules).

mod adaptive_roughing;
mod deburr_undercut;
mod extended_strategies;
mod extended_strategies_suite;
mod finishing_advisor_p45;
mod lifecycle_advisor;
mod remediation_r1_p45;
mod rotary;
mod state;
mod surfacing;
#[cfg(test)]
mod tests;
mod waterline_steps;

use crate::registry::StepRegistry;

pub(crate) use adaptive_roughing::then_adaptive3d_empty_cad_error;
#[cfg(test)]
pub use adaptive_roughing::{
    verify_adaptive3d_analytical_previous_tool_rest, verify_adaptive3d_empty_cad_error,
    verify_adaptive3d_enclosed_cavity_helical_and_full_clearance,
    verify_adaptive3d_fine_stepup_and_flat_detection, verify_adaptive3d_preceding_op_rest,
};
pub(crate) use deburr_undercut::then_validation_rejects_invalid_undercut_and_deburr_ops;
#[cfg(test)]
pub use deburr_undercut::{
    verify_deburr3d_wall_clearance, verify_invalid_undercut_and_deburr_errors,
    verify_undercut_open_air_entry_exit,
};
pub(crate) use extended_strategies::apply_extended_cam_modifier;
#[cfg(test)]
pub use extended_strategies::{
    verify_keyway_side_groove_and_rail, verify_left_hand_metric_thread_toolpath,
    verify_parallel_cross_and_scallop_inside_out, verify_pencil_valley_toolpath,
    verify_wrapped_rotary_toolpath,
};
pub(crate) use extended_strategies_suite::{
    try_apply_extended_advisor_fixes, try_run_extended_advisor,
};
#[cfg(test)]
pub use extended_strategies_suite::{
    verify_advisor_detects_four_hazards, verify_advisor_fixes_resolved_four_hazards,
    verify_deburr_spring_and_undercut_cusp, verify_multi_strategy_suite_toolpaths,
};
#[cfg(test)]
pub use finishing_advisor_p45::{
    verify_bull_nose_cusp_height_parallel, verify_deep_bore_three_hazards_flagged,
    verify_deep_bore_three_hazards_resolved,
};
#[cfg(test)]
pub use lifecycle_advisor::{
    verify_advisor_fix_resolved_critical_hazard,
    verify_feed_opt_preserves_rapids_plunges_and_drills,
    verify_feed_opt_slows_corners_and_concave_arcs, verify_initial_advisor_critical_hazard,
    verify_suppressed_excluded_from_gen_and_post, verify_upstream_edit_flags_downstream_rest_dirty,
};
pub use remediation_r1_p45::CamRemediationR1State;
#[cfg(test)]
pub use remediation_r1_p45::{
    verify_b_axis_y_cylinder_rotary, verify_blind_slot_entry_bore_and_multipass,
    verify_composed_multipart_toolpath_spans_both, verify_explicit_deburr_bore_and_open_chain,
    verify_facing_covers_aligned_fixed_box_stock, verify_full_turn_box_spiral_multi_radial_passes,
    verify_parallel_3d_clears_cad_face_avoid_region, verify_partial_sector_spiral_window,
    verify_rapid_fixture_routing_lifted_over_clamp, verify_rotary2linear_step_window,
    verify_specialty_fusion_import,
};
pub(crate) use rotary::{
    then_validation_fails_for_inverted_rotary_span, then_validation_warns_wrapped_chuck_intrusion,
};
#[cfg(test)]
pub use rotary::{
    verify_indexed_rotary_carryover_reduction, verify_inverted_rotary_span_error,
    verify_rotary_bounds_and_chuck_clearance, verify_wrapped_chuck_intrusion_warning,
};
pub use state::*;
#[cfg(test)]
pub use surfacing::{
    verify_finishing_overhang_protection, verify_rest_finishing_focuses_on_boss_and_skips_flats,
    verify_toolpath_inside_rect_boundary,
};
pub(crate) use waterline_steps::then_waterline_excluded_slope_error;
#[cfg(test)]
pub use waterline_steps::{
    verify_waterline_adaptive_cusp_and_flats, verify_waterline_boundary_stock_and_ramp,
    verify_waterline_even_vs_uneven_stepdowns, verify_waterline_excluded_slope_error,
    verify_waterline_ordering_and_cut_direction, verify_waterline_steep_walls_only,
};

pub fn register(reg: &mut StepRegistry) {
    adaptive_roughing::register(reg);
    waterline_steps::register(reg);
    surfacing::register(reg);
    deburr_undercut::register(reg);
    rotary::register(reg);
    lifecycle_advisor::register(reg);
    extended_strategies::register(reg);
    finishing_advisor_p45::register(reg);
    remediation_r1_p45::register(reg);
}
