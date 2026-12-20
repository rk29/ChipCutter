//! BDD steps for 2.5D/3D Machining Boundaries, Overhang & Reach Protection,
//! and Undercut / 3D Deburr / Thread-Milling Verification (per the behavior testing rules).
//!
//! Zero `unsafe`, zero `.unwrap()`, zero `.expect()` across all step implementations and
//! negative assertion unit tests.

mod bounds_25d;
mod bounds_3d_regions;
mod bounds_3d_silhouette;
mod overhang_clearance;
mod state;
mod undercut_thread_sim;
mod verify;

use crate::{
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub use state::{BoundaryGenWarnKind, CamBoundariesState, OverhangReachWarnKind, ThreadFaultKind};

/// Registers all boundary, overhang, and undercut/thread-verification BDD steps.
pub fn register(reg: &mut StepRegistry) {
    reg.then(
        "toolpath generation emits a diagnostic warning",
        then_toolpath_gen_emits_diagnostic_warning,
    );
    bounds_3d_silhouette::register(reg);
    bounds_3d_regions::register(reg);
    bounds_25d::register(reg);
    overhang_clearance::register(reg);
    undercut_thread_sim::register(reg);
}

fn then_toolpath_gen_emits_diagnostic_warning(world: &mut BddWorld) -> Result<(), StepError> {
    if let Some(res) = crate::steps::cam_rotary::try_verify_rotary_gen_warning(world) {
        return res;
    }
    match world.cam_boundaries.boundary_gen_warn {
        Some(BoundaryGenWarnKind::EmptySelectedRegions) => {
            bounds_3d_silhouette::then_selected_regions_emits_fallback_warning(world)
        }
        Some(BoundaryGenWarnKind::CollapsedModelBoundingBox) => {
            bounds_3d_regions::then_collapsed_model_bounding_box_warns(world)
        }
        Some(BoundaryGenWarnKind::OverhangBridge25d) => {
            overhang_clearance::then_overhang_bridge_default_25d_warns(world)
        }
        Some(BoundaryGenWarnKind::NarrowSlotHelicalFallback) => {
            crate::steps::cam_2d::then_narrow_slot_helical_fallback_warns(world)
        }
        None => Err(StepError::MissingState(
            "expected toolpath generation diagnostic warning state".to_string(),
        )),
    }
}

/// Dispatches canonical `When I run volumetric 3D stock simulation for the setup` when a thread
/// milling fault-injection pass has been configured.
pub(crate) fn try_run_thread_fault_volumetric_sim(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    undercut_thread_sim::try_run_thread_fault_volumetric_sim(world)
}

pub(crate) fn try_verify_thread_mill_too_deep_flute_reach(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if !world.cam_boundaries.tm_too_deep_sims.is_empty() {
        return Some(undercut_thread_sim::then_thread_mill_too_deep_flags_flute_reach(world));
    }
    None
}

pub(crate) fn try_verify_lollipop_undercut_roof(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world.cam_boundaries.lollipop_wall_len_x_mm > 0.0 {
        return Some(
            undercut_thread_sim::then_lollipop_undercut_carves_cavity_preserves_roof(world),
        );
    }
    None
}

pub(crate) fn when_run_volumetric_sim_on_machined_part(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    undercut_thread_sim::when_run_volumetric_sim_on_machined_part(world)
}

pub(crate) fn then_pre_drilled_thread_mill_zero_flute_reach(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    undercut_thread_sim::then_pre_drilled_thread_mill_zero_flute_reach(world)
}

pub(crate) fn then_thread_mill_no_pilot_flags_unsafe_plunge(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    undercut_thread_sim::then_thread_mill_no_pilot_flags_unsafe_plunge(world)
}

pub(crate) fn then_undercut_missing_preslot_flags_neck_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    undercut_thread_sim::then_undercut_missing_preslot_flags_neck_collisions(world)
}

pub(crate) fn then_volumetric_sim_reports_zero_shank_rubs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    overhang_clearance::then_volumetric_sim_reports_zero_shank_rubs(world)
}

pub(crate) fn then_volumetric_sim_reports_zero_gouges_or_holder_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    overhang_clearance::then_volumetric_sim_reports_zero_gouges_or_holder_collisions(world)
}

pub(crate) fn try_verify_inside_out_island_helical_entry(
    world: &mut BddWorld,
) -> Option<Result<(), StepError>> {
    if world
        .cursor
        .op_params_by_tag(crate::context::OpTag::PrimaryRough)
        .ok()
        .and_then(|p| p.island_half_mm)
        .is_some()
    {
        return Some(bounds_25d::then_inside_out_island_pocket_enters_via_helical_ramp(world));
    }
    None
}
