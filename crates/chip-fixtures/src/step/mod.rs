mod builder;
mod nesting_patterns;
pub mod parametric;
mod periodic_helical;
mod prismatic;
mod specialty;
mod tutorials;
mod vertical_wall;

use thiserror::Error;

/// Error building or serializing the programmatic sample STEP fixture.
#[derive(Debug, Error)]
pub enum SampleStepError {
    #[error("modeling error building sample bracket: {0}")]
    Modeling(String),
    #[error("invalid or unregistered built-in sample asset URI: {0}")]
    InvalidBuiltinUri(String),
}

pub use nesting_patterns::{
    sample_batch_clamp_plate_step, sample_batch_clamp_plate_step_bytes,
    sample_handed_mounting_bracket_step, sample_handed_mounting_bracket_step_bytes,
    sample_nested_l_gusset_step, sample_nested_l_gusset_step_bytes, sample_nested_tapered_rib_step,
    sample_nested_tapered_rib_step_bytes, sample_radial_clamp_lug_step,
    sample_radial_clamp_lug_step_bytes,
};
pub use parametric::{
    build_beveled_block_step, build_extruded_xz_profile_step, build_filleted_l_plate_step_bytes,
    build_parametric_plate_step, build_pocketed_plate_step, build_stepped_boss_step_named,
    build_tilted_stepped_plate_step,
};
pub use periodic_helical::sample_periodic_helical_sweep_step;
pub use prismatic::{
    sample_ambiguous_twin_hole_step, sample_cam_torture_block_step,
    sample_keepout_clamp_plate_step_bytes, sample_machined_plate_step,
    sample_multi_feature_bracket_step, sample_revised_part_pair_step,
    sample_threaded_manifold_step,
};
pub use specialty::{
    sample_curved_deburr_overhang_step_bytes, sample_dovetail_rail_keyway_step_bytes,
    sample_indexed_4sided_bar_step_bytes, sample_multibody_oriented_part_step,
    sample_multibody_oriented_part_step_bytes, sample_overhang_flange_step,
    sample_reach_measure_bosses_step, sample_reach_measure_bosses_step_bytes,
    sample_sloped_boss_stepped_pocket_step, sample_undercut_deburr_block_step,
    sample_undercut_deburr_block_step_bytes,
};
pub use tutorials::{
    tutorial_adaptive_pocket_step, tutorial_chamfer_engrave_block_step,
    tutorial_contour_plate_step, tutorial_drill_bore_plate_step, tutorial_facing_billet_step,
    tutorial_indexed_4side_block_step, tutorial_pocket_block_step,
};
pub use vertical_wall::{sample_vertical_wall_bar_step, sample_vertical_wall_bar_step_bytes};
