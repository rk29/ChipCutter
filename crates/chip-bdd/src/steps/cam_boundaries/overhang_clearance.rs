//! Overhang & Reach Protection BDD assertions (`overhang_and_reach_protection.feature`):
//! Wider-shank reach limits, limited-stickout holder clearance limits,
//! overhanging bridge 2.5D warning vs avoidance, and standard prismatic bracket zero false warnings.

#[cfg(test)]
use chip_cam::GeneratedToolpath;
use chip_cam::OperationKind;
use chip_sim::SimIssueKind;

use super::verify::verify_diagnostics_have_none_of_kinds;
#[cfg(test)]
use super::verify::verify_toolpath_has_warning_containing;
use crate::{
    builders::world_context::active_op_mut,
    registry::{StepError, StepRegistry},
    steps::params::{EnableDisable, ReachLimitWarnKind},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "model overhang avoidance is {toggle:EnableDisable} for the operation",
        given_model_overhang_avoidance_toggle,
    );
    reg.then_param(
        "the 3-axis operation emits a {kind:ReachLimitWarnKind} reach-limit warning",
        then_3axis_op_emits_reach_limit_warning,
    );
    reg.then(
        "the overhang-avoiding milling operation generates non-empty cutting passes",
        then_overhang_avoiding_milling_generates_passes,
    );
    reg.then(
        "the overhang-avoiding drilling operation skips occluded holes and drills one clear hole",
        then_overhang_avoiding_drilling_skips_occluded,
    );
    reg.then(
        "the standard prismatic 2.5D operation emits zero overhang warnings",
        then_prismatic_bracket_op_emits_zero_overhang_warnings,
    );
}

fn given_model_overhang_avoidance_toggle(
    world: &mut BddWorld,
    toggle: EnableDisable,
) -> Result<(), StepError> {
    let mut op = active_op_mut(world)?;
    op.passes.avoid_model_overhangs = matches!(toggle, EnableDisable::Enable);
    Ok(())
}

/// Verifies a 3-axis toolpath emitted a reach-limit warning matching `kind` (`Shank` or `Holder`).
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_3axis_reach_limit_warning(
    tp: &GeneratedToolpath,
    kind: ReachLimitWarnKind,
) -> Result<(), StepError> {
    match kind {
        ReachLimitWarnKind::Shank => verify_toolpath_has_warning_containing(
            tp,
            &["Reach-limit", "shank"],
            "3-axis shank reach",
        ),
        ReachLimitWarnKind::Holder => verify_toolpath_has_warning_containing(
            tp,
            &["Reach-limit", "holder"],
            "3-axis holder reach",
        ),
    }
}

fn query_op_toolpath_summary(
    world: &mut BddWorld,
    setup_idx: usize,
    op_idx: usize,
    label: &str,
) -> Result<chip_cam::ToolpathSummaryReport, StepError> {
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, Some(op_idx)))?
        .map_err(|e| {
            StepError::Assertion(format!("{label}: query_toolpath_summary failed: {e}"))
        })?;
    rep.operations.into_iter().next().ok_or_else(|| {
        StepError::Assertion(format!("{label}: toolpath summary returned 0 operations"))
    })
}

fn verify_warnings_contain(
    warnings: &[String],
    needles: &[&str],
    label: &str,
) -> Result<(), StepError> {
    if !warnings
        .iter()
        .any(|w| needles.iter().all(|n| w.contains(n)))
    {
        return Err(StepError::Assertion(format!(
            "{label}: expected warning containing {needles:?}, got {warnings:?}"
        )));
    }
    Ok(())
}

fn then_3axis_op_emits_reach_limit_warning(
    world: &mut BddWorld,
    kind: ReachLimitWarnKind,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_sum = query_op_toolpath_summary(world, setup_idx, op_idx, "3-axis overhang op")?;
    match kind {
        ReachLimitWarnKind::Shank => verify_warnings_contain(
            &op_sum.warnings,
            &["Reach-limit", "shank"],
            "3-axis shank reach",
        ),
        ReachLimitWarnKind::Holder => verify_warnings_contain(
            &op_sum.warnings,
            &["Reach-limit", "holder"],
            "3-axis holder reach",
        ),
    }
}

pub(super) fn then_volumetric_sim_reports_zero_shank_rubs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have_none_of_kinds(
        &metrics.diagnostics,
        &[SimIssueKind::FluteLengthExceeded],
        "Wider-shank 3-axis operation",
    )
}

/// Verifies a 2.5D operation beneath an overhanging bridge emits an overhang warning when avoidance
/// is disabled. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_overhang_bridge_default_warning(
    tp: &GeneratedToolpath,
    op_kind: OperationKind,
) -> Result<(), StepError> {
    let needles: &[&str] = match op_kind {
        OperationKind::Pocket2D => &["overhanging", "Avoid Model Overhangs"],
        _ => &["overhanging"],
    };
    verify_toolpath_has_warning_containing(tp, needles, &format!("{op_kind:?} overhang default"))
}

pub(super) fn then_overhang_bridge_default_25d_warns(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_sum = query_op_toolpath_summary(world, setup_idx, op_idx, "2.5D overhang default")?;
    let needles: &[&str] = match op_sum.op_kind {
        OperationKind::Pocket2D => &["overhanging", "Avoid Model Overhangs"],
        _ => &["overhanging"],
    };
    verify_warnings_contain(
        &op_sum.warnings,
        needles,
        &format!("{:?} overhang default", op_sum.op_kind),
    )
}

fn then_overhang_avoiding_milling_generates_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_sum =
        query_op_toolpath_summary(world, setup_idx, op_idx, "overhang-avoiding milling op")?;
    if op_sum.segment_count == 0 {
        return Err(StepError::Assertion(
            "expected non-empty overhang-avoiding milling toolpath".to_string(),
        ));
    }
    Ok(())
}

/// Verifies overhang-avoiding drilling skips occluded hole(s) with a warning and drills exactly 1
/// clear hole. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_overhang_avoiding_drilling_skips_occluded(
    tp: &GeneratedToolpath,
) -> Result<(), StepError> {
    verify_toolpath_has_warning_containing(
        tp,
        &["Skipped hole", "occluded"],
        "DrillBore overhang avoidance",
    )?;
    if tp.stats.pass_count != 1 {
        return Err(StepError::Assertion(format!(
            "DrillBore with avoid_model_overhangs=true should drill only 1 clear hole, got {}",
            tp.stats.pass_count
        )));
    }
    Ok(())
}

fn then_overhang_avoiding_drilling_skips_occluded(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_sum = query_op_toolpath_summary(world, setup_idx, op_idx, "overhang-avoiding drill op")?;
    verify_warnings_contain(
        &op_sum.warnings,
        &["Skipped hole", "occluded"],
        "DrillBore overhang avoidance",
    )?;
    if op_sum.pass_count != 1 {
        return Err(StepError::Assertion(format!(
            "DrillBore with avoid_model_overhangs=true should drill only 1 clear hole, got {}",
            op_sum.pass_count
        )));
    }
    Ok(())
}

pub(super) fn then_volumetric_sim_reports_zero_gouges_or_holder_collisions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_diagnostics_have_none_of_kinds(
        &metrics.diagnostics,
        &[
            SimIssueKind::TargetModelGouge,
            SimIssueKind::HolderCollision,
        ],
        "2.5D overhang-avoiding op beneath bridge",
    )
}

/// Verifies a standard non-overhanging prismatic 2.5D operation emits zero overhang warnings.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_prismatic_op_zero_overhang_warnings(tp: &GeneratedToolpath) -> Result<(), StepError> {
    if tp.warnings.iter().any(|w| w.contains("overhanging")) {
        return Err(StepError::Assertion(format!(
            "Normal prismatic 2.5D operation emitted false overhang warning: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

fn then_prismatic_bracket_op_emits_zero_overhang_warnings(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_sum = query_op_toolpath_summary(world, setup_idx, op_idx, "prismatic 2.5D op")?;
    if op_sum.segment_count == 0 {
        return Err(StepError::Assertion(
            "Normal prismatic 2.5D operation generated zero toolpath segments".to_string(),
        ));
    }
    if op_sum.warnings.iter().any(|w| w.contains("overhanging")) {
        return Err(StepError::Assertion(format!(
            "Normal prismatic 2.5D operation emitted false overhang warning: {:?}",
            op_sum.warnings
        )));
    }
    Ok(())
}
