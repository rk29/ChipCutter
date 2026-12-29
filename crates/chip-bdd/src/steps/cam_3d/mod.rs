//! BDD steps for 3D Surfacing & Overhang Protection, Undercuts & 3D Deburring,
//! 4th-Axis Rotary Machining, Operation Lifecycle/Rest Invalidation, Feedrate Optimization,
//! and the Machinability Advisor (per the behavior testing rules).

mod adaptive_roughing;
mod deburr_undercut;
mod edge_coverage;
mod extended_strategies;
mod extended_strategies_suite;
mod finishing_advisor;
mod lifecycle_advisor;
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
    verify_adaptive3d_fine_stepup_and_flat_detection, verify_adaptive3d_flat_plateau_levels,
    verify_adaptive3d_intermediate_terrace_levels, verify_adaptive3d_preceding_op_rest,
};
pub(crate) use deburr_undercut::{
    then_validation_rejects_dovetail_angle_mismatch,
    then_validation_rejects_incompatible_underside_deburr,
    then_validation_rejects_insufficient_neck_clearance,
    then_validation_rejects_invalid_undercut_and_deburr_ops,
};
#[cfg(test)]
pub use deburr_undercut::{
    verify_deburr3d_wall_clearance, verify_dovetail_angle_mismatch_error,
    verify_incompatible_underside_deburr_error, verify_insufficient_neck_clearance_error,
    verify_invalid_undercut_and_deburr_errors, verify_undercut_open_air_entry_exit,
};
pub use edge_coverage::CamEdgeCoverageState;
#[cfg(test)]
pub use edge_coverage::{
    verify_b_axis_y_cylinder_rotary, verify_blind_slot_entry_bore,
    verify_blind_slot_entry_bore_and_multipass, verify_blind_slot_multipass,
    verify_blind_slot_rejection_error, verify_composed_multipart_toolpath_spans_both,
    verify_explicit_deburr_bore_and_open_chain, verify_facing_covers_aligned_fixed_box_stock,
    verify_full_turn_box_spiral_multi_radial_passes, verify_fusion_coolant_modes,
    verify_fusion_zero_diameter_skipped, verify_parallel_3d_clears_cad_face_avoid_region,
    verify_partial_sector_spiral_window, verify_rapid_fixture_routing_lifted_over_clamp,
    verify_rotary2linear_step_angular_sector_report, verify_rotary2linear_step_u_window_report,
    verify_rotary2linear_step_window, verify_single_specialty_fusion_cutter,
    verify_specialty_fusion_import,
};
pub(crate) use extended_strategies::{
    apply_extended_finishing_modifier, apply_extended_groove_dovetail_modifier,
    apply_extended_undercut_deburr_modifier, apply_left_hand_metric_thread_modifier,
    apply_wrapped_cylindrical_sketch_modifier,
};
#[cfg(test)]
pub use extended_strategies::{
    verify_keyway_entry_bore_center_toolpath, verify_keyway_side_groove_and_rail,
    verify_left_hand_metric_thread_toolpath, verify_open_air_undercut_toolpath,
    verify_parallel_cross_and_scallop_inside_out, verify_parallel_cross_pass_toolpath,
    verify_pencil_valley_toolpath, verify_scallop_inside_out_toolpath,
    verify_wrapped_rotary_toolpath,
};
#[cfg(test)]
pub use extended_strategies_suite::{
    verify_advisor_detects_four_hazards, verify_advisor_fixes_resolved_four_hazards,
    verify_advisor_single_hazard_flagged, verify_advisor_single_hazard_resolved,
    verify_angled_face_mill_toolpath, verify_auto_by_tool_bore_toolpath,
    verify_compensated_trace_toolpath, verify_deburr_multi_pass_spring_toolpath,
    verify_deburr_spring_and_undercut_cusp, verify_margin_drill_cycle_toolpath,
    verify_modeled_face_chamfer_toolpath, verify_multi_strategy_suite_toolpaths,
    verify_spiral_wear_contour_toolpath, verify_undercut_cusp_and_leadout_toolpath,
};
#[cfg(test)]
pub use finishing_advisor::{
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
    verify_waterline_by_depth_region_conventional, verify_waterline_by_level_climb,
    verify_waterline_even_stepdowns, verify_waterline_even_vs_uneven_stepdowns,
    verify_waterline_excluded_slope_error, verify_waterline_ordering_and_cut_direction,
    verify_waterline_ramped_descents, verify_waterline_ramped_inside_silhouette,
    verify_waterline_ramped_stock_allowance, verify_waterline_steep_walls_only,
    verify_waterline_uneven_stepdowns,
};

pub fn register(reg: &mut StepRegistry) {
    adaptive_roughing::register(reg);
    waterline_steps::register(reg);
    surfacing::register(reg);
    deburr_undercut::register(reg);
    rotary::register(reg);
    lifecycle_advisor::register(reg);
    extended_strategies::register(reg);
    finishing_advisor::register(reg);
    edge_coverage::register(reg);
}
