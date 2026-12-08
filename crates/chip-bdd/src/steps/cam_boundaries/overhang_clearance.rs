//! Overhang & Reach Protection BDD assertions (`overhang_and_reach_protection.feature`):
//! Wider-shank reach limits, limited-stickout holder clearance limits,
//! overhanging bridge 2.5D warning vs avoidance, and standard prismatic bracket zero false warnings.

use chip_sim::SimIssueKind;

use super::verify::{
    verify_diagnostics_have_none_of_kinds, verify_toolpath_has_warning_containing,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::common::cached_toolpath,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "both 3-axis operations emit reach-limit warnings",
        then_both_3axis_ops_emit_reach_limit_warnings,
    );
    reg.then(
        "the overhang-avoiding 2.5D operations generate safe passes and skip occluded holes",
        then_overhang_bridge_avoiding_25d_skips_occluded,
    );
    reg.then(
        "none of the standard prismatic 2.5D operations emit false overhang warnings",
        then_prismatic_bracket_emits_zero_overhang_warnings,
    );
}

fn then_both_3axis_ops_emit_reach_limit_warnings(world: &mut BddWorld) -> Result<(), StepError> {
    match world.cam_boundaries.overhang_reach_warn {
        Some(super::OverhangReachWarnKind::Shank) => then_overhang_wider_shank_warns(world),
        Some(super::OverhangReachWarnKind::Holder) => then_overhang_limited_stickout_warns(world),
        None => Err(StepError::MissingState("overhang_reach_warn".to_string())),
    }
}

fn then_overhang_wider_shank_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_adap = cached_toolpath(world, 0, 0, "op_adap3d")?;
    let tp_wl = cached_toolpath(world, 0, 1, "op_wl3d")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "shank"],
        "Adaptive3D shank reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "shank"],
        "Waterline3D shank reach",
    )
}

pub(super) fn then_volumetric_sim_reports_zero_shank_rubs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have_none_of_kinds(
        &sim.diagnostics,
        &[SimIssueKind::FluteLengthExceeded],
        "Wider-shank Adaptive3D + Waterline3D",
    )
}

fn then_overhang_limited_stickout_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_adap = cached_toolpath(world, 0, 0, "op_adap_h")?;
    let tp_wl = cached_toolpath(world, 0, 1, "op_wl_h")?;
    verify_toolpath_has_warning_containing(
        &tp_adap,
        &["Reach-limit", "holder"],
        "Adaptive3D holder reach",
    )?;
    verify_toolpath_has_warning_containing(
        &tp_wl,
        &["Reach-limit", "holder"],
        "Waterline3D holder reach",
    )
}

pub(super) fn then_overhang_bridge_default_25d_warns(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    // Setup 1 (avoid=false): all 4 ops must emit overhang warnings
    for (idx, label, needles) in [
        (0, "Facing default", &["overhanging"][..]),
        (
            1,
            "Pocket2D default",
            &["overhanging", "Avoid Model Overhangs"][..],
        ),
        (2, "Contour2D default", &["overhanging"][..]),
        (3, "DrillBore default", &["overhanging"][..]),
    ] {
        let tp = cached_toolpath(world, 1, idx, label)?;
        verify_toolpath_has_warning_containing(&tp, needles, label)?;
    }
    Ok(())
}

fn then_overhang_bridge_avoiding_25d_skips_occluded(world: &mut BddWorld) -> Result<(), StepError> {
    // Setup 0 (avoid=true): non-empty safe toolpaths + DrillBore skips occluded hole
    for (idx, label) in [
        (0, "Facing safe"),
        (1, "Pocket2D safe"),
        (2, "Contour2D safe"),
    ] {
        let tp = cached_toolpath(world, 0, idx, label)?;
        if tp.segments_wcs.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: expected non-empty overhang-avoiding toolpath"
            )));
        }
    }
    let tp_drill_safe = cached_toolpath(world, 0, 3, "DrillBore safe")?;
    verify_toolpath_has_warning_containing(
        &tp_drill_safe,
        &["Skipped hole", "occluded"],
        "DrillBore overhang avoidance",
    )?;
    if tp_drill_safe.stats.pass_count != 1 {
        return Err(StepError::Assertion(format!(
            "DrillBore with avoid_model_overhangs=true should drill only 1 clear hole, got {}",
            tp_drill_safe.stats.pass_count
        )));
    }
    Ok(())
}

pub(super) fn then_volumetric_sim_reports_zero_gouges_or_holder_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_diagnostics_have_none_of_kinds(
        &sim.diagnostics,
        &[
            SimIssueKind::TargetModelGouge,
            SimIssueKind::HolderCollision,
        ],
        "2.5D overhang-avoiding ops beneath bridge",
    )
}

fn then_prismatic_bracket_emits_zero_overhang_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    for (idx, label) in [
        (0, "Facing"),
        (1, "Pocket2D"),
        (2, "Contour2D"),
        (3, "DrillBore"),
        (4, "ChamferTrace"),
    ] {
        let tp = cached_toolpath(world, 0, idx, label)?;
        if tp.warnings.iter().any(|w| w.contains("overhanging")) {
            return Err(StepError::Assertion(format!(
                "Normal prismatic {label} emitted false overhang warning: {:?}",
                tp.warnings
            )));
        }
    }
    Ok(())
}
