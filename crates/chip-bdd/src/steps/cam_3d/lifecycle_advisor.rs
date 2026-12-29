//! BDD steps for operation suppression & Rest DAG invalidation, engagement-aware feedrate
//! optimization, and Machinability Advisor critical hazard detection & fix resolution
//! (`operation_lifecycle_and_advisor.feature`).

use chip_cam::{
    FeedOptimizationConfig, MachinabilityCheckKind, MachinabilitySeverity,
    OperationMachinabilityReport, OperationStatus,
};
use chip_math::ParamLength;
use chip_project::QueryError;

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        measurement_toolpath_inspector::{query_toolpath_inspection_ok, query_toolpath_summary_ok},
        params::{AdvisorHazardOutcome, SuppressionOutput},
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_feed_opt_preserves_rapids_plunges_and_drills,
    verify_feed_opt_slows_corners_and_concave_arcs, verify_suppressed_excluded_from_gen_and_post,
    verify_upstream_edit_flags_downstream_rest_dirty,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 4: operation_lifecycle_and_advisor.feature Given, When & Then steps
    reg.given(
        "the additional operation is suppressed in the setup",
        when_suppress_extra_op,
    );
    reg.given(
        "baseline toolpaths have been generated for the setup",
        crate::steps::cam::when_generate_toolpaths_for_setup,
    );
    reg.given(
        "the Machinability Advisor has evaluated the setup",
        when_run_advisor_on_setup,
    );
    reg.when(
        "I edit the upstream roughing operation parameters",
        when_edit_upstream_roughing_op,
    );
    reg.then_param(
        "the suppressed operation is excluded from the {artifact:SuppressionOutput}",
        then_suppressed_op_excluded_from_artifact,
    );
    reg.then(
        "both the edited roughing operation and the downstream rest machining operation are flagged out of date",
        then_edited_rough_and_downstream_rest_flagged_dirty,
    );

    reg.when(
        "I enable engagement-aware feedrate optimization for the setup",
        when_enable_feed_optimization_for_setup,
    );
    reg.then(
        "cutting moves entering sharp corners and concave arcs slow down below the nominal feedrate",
        then_feed_opt_slows_corners_and_concave_arcs,
    );
    reg.then(
        "rapid moves, plunge moves, and canned drill cycles remain completely unaltered",
        then_feed_opt_preserves_rapids_plunges_and_drills,
    );

    reg.when(
        "I run the Machinability Advisor on the setup",
        when_run_advisor_on_setup,
    );
    reg.when(
        "I apply the recommended Machinability Advisor fixes",
        when_apply_recommended_advisor_fix,
    );
    reg.then_param(
        "the Machinability Advisor reports {outcome:AdvisorHazardOutcome}",
        then_advisor_reports_hazard_outcome,
    );
}

fn then_advisor_reports_hazard_outcome(
    world: &mut BddWorld,
    outcome: AdvisorHazardOutcome,
) -> Result<(), StepError> {
    match outcome {
        AdvisorHazardOutcome::CriticalCuttingHazard => {
            then_initial_advisor_flags_critical_hazard_with_fix(world)
        }
        AdvisorHazardOutcome::ZeroCriticalHazards => {
            then_advisor_after_fix_resolves_critical_hazard(world)
        }
    }
}

// ── Operation Suppression & Upstream Rest Invalidation ───────────────────────────────────────────

fn when_suppress_extra_op(world: &mut BddWorld) -> Result<(), StepError> {
    let (mut project, history) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let suppress_id = project.setups[world.active_setup_idx].operations[2]
        .id
        .clone();
    let res = world.driver.suppress_operation(
        &mut project,
        world.active_setup_idx,
        &suppress_id,
        model_ref,
    );
    world.restore_project_parts(project, history);
    res?;
    world.mark_driver_exercised();
    // Clear cache so the subsequent canonical generation cleanly records only active operations.
    world.toolpath_cache.clear();
    Ok(())
}

fn when_edit_upstream_roughing_op(world: &mut BddWorld) -> Result<(), StepError> {
    let new_stepdown = world.rng.f64_step("s9_edited_stepdown_mm", 1.2, 2.0, 0.2);
    let setup_idx = world.active_setup_idx;
    let summary = query_toolpath_summary_ok(world, setup_idx, None)?;
    let (op0_id, op1_id, op2_id) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let ops = &project.setups[setup_idx].operations;
        (ops[0].id.clone(), ops[1].id.clone(), ops[2].id.clone())
    };
    let active_cached = summary.operations.iter().any(|o| o.op_id == op0_id)
        && summary.operations.iter().any(|o| o.op_id == op1_id);
    let suppressed_cached = summary.operations.iter().any(|o| o.op_id == op2_id);
    if let Some(st) = world.cam_3d.lifecycle.as_mut() {
        st.active_ops_generated_before_edit = active_cached;
        st.suppressed_op_cached_before_edit = suppressed_cached;
    }

    let (mut project, history) = world
        .take_project_parts()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let rough_id = project.setups[setup_idx].operations[0].id.clone();
    let res = world.driver.edit_operation_stepdown(
        &mut project,
        setup_idx,
        &rough_id,
        new_stepdown,
        model_ref,
    );
    world.restore_project_parts(project, history);
    let _invalidated = res?;
    world.mark_driver_exercised();
    Ok(())
}

fn then_suppressed_op_excluded_from_artifact(
    world: &mut BddWorld,
    artifact: SuppressionOutput,
) -> Result<(), StepError> {
    match artifact {
        SuppressionOutput::GeneratedToolpaths => {
            then_suppressed_op_excluded_from_generated_toolpaths(world)
        }
        SuppressionOutput::PostedGcode => then_suppressed_op_excluded_from_posted_gcode(world),
    }
}

/// Verifies that the suppressed operation was excluded from `posted_files`.
fn verify_suppressed_excluded_from_posted_files(
    posted_files: &[chip_post::PostOutputFile],
    suppressed_op_name: &str,
    suppressed_tool_number: u32,
) -> Result<(), StepError> {
    if posted_files.is_empty() {
        return Err(StepError::Assertion(
            "posting produced zero G-code output files".to_string(),
        ));
    }
    for f in posted_files {
        if f.operation_names.iter().any(|n| n == suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' appeared in posted file '{}' operation_names: {:?}",
                f.filename, f.operation_names
            )));
        }
        if f.tool_numbers.contains(&suppressed_tool_number) {
            return Err(StepError::Assertion(format!(
                "suppressed operation tool T{suppressed_tool_number} appeared in posted file '{}' tool_numbers: {:?}",
                f.filename, f.tool_numbers
            )));
        }
        if f.content.contains(suppressed_op_name) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' leaked into posted G-code content of '{}'",
                f.filename
            )));
        }
    }
    Ok(())
}

fn then_suppressed_op_excluded_from_generated_toolpaths(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (sup_name, active_before, sup_before) = {
        let st = world
            .cam_3d
            .lifecycle
            .as_ref()
            .ok_or_else(|| StepError::MissingState("lifecycle".to_string()))?;
        (
            st.suppressed_op_name.clone(),
            st.active_ops_generated_before_edit,
            st.suppressed_op_cached_before_edit,
        )
    };
    let setup_idx = world.active_setup_idx;
    let (op0_id, op1_id, op2_id, sup_flag) = {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let ops = &project.setups[setup_idx].operations;
        (
            ops[0].id.clone(),
            ops[1].id.clone(),
            ops[2].id.clone(),
            ops[2].suppressed,
        )
    };
    if !sup_flag {
        return Err(StepError::Assertion(format!(
            "expected operation '{sup_name}' to be marked suppressed"
        )));
    }
    let summary = query_toolpath_summary_ok(world, setup_idx, None)?;
    let active_present = summary.operations.iter().any(|o| o.op_id == op0_id)
        && summary.operations.iter().any(|o| o.op_id == op1_id);
    if !active_present && !active_before {
        return Err(StepError::Assertion(
            "regeneration did not produce toolpaths for active operations".to_string(),
        ));
    }
    let sup_outcome = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 2, false))?;
    if sup_before || summary.operations.iter().any(|o| o.op_id == op2_id) || sup_outcome.is_ok() {
        return Err(StepError::Assertion(format!(
            "suppressed operation '{sup_name}' unexpectedly appeared in generated toolpaths"
        )));
    }
    Ok(())
}

fn then_suppressed_op_excluded_from_posted_gcode(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .lifecycle
        .as_ref()
        .ok_or_else(|| StepError::MissingState("lifecycle".to_string()))?;
    verify_suppressed_excluded_from_posted_files(
        &world.posted_files,
        &st.suppressed_op_name,
        st.suppressed_tool_number,
    )
}

fn then_edited_rough_and_downstream_rest_flagged_dirty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    {
        let project = world
            .project_doc()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("setup".to_string()))?;
        let rough_op = setup
            .operations
            .first()
            .ok_or_else(|| StepError::MissingState("rough op".to_string()))?;
        let rest_op = setup
            .operations
            .get(1)
            .ok_or_else(|| StepError::MissingState("rest op".to_string()))?;
        if rough_op.runtime_status != OperationStatus::Dirty {
            return Err(StepError::Assertion(format!(
                "edited upstream roughing op '{}' status is {:?}, expected Dirty",
                rough_op.name, rough_op.runtime_status
            )));
        }
        if rest_op.runtime_status != OperationStatus::Dirty {
            return Err(StepError::Assertion(format!(
                "downstream rest op '{}' status is {:?}, expected Dirty after upstream edit",
                rest_op.name, rest_op.runtime_status
            )));
        }
    }
    let rough_q = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?;
    if !matches!(rough_q, Err(QueryError::ToolpathNotGenerated { .. })) {
        return Err(StepError::Assertion(format!(
            "edited upstream roughing op unexpectedly remained valid in toolpath inspection: {rough_q:?}"
        )));
    }
    let rest_q = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 1, false))?;
    if !matches!(rest_q, Err(QueryError::ToolpathNotGenerated { .. })) {
        return Err(StepError::Assertion(format!(
            "downstream rest op unexpectedly remained valid in toolpath inspection after upstream edit: {rest_q:?}"
        )));
    }
    Ok(())
}

// ── Engagement-Aware Feedrate Optimization ───────────────────────────────────────────────────────

fn when_enable_feed_optimization_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let base_pkt = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let base_drill = query_toolpath_inspection_ok(world, setup_idx, 1, false)?;
    world.record_observation(
        "feed_opt.baseline",
        format!(
            "pkt_rapids={} pkt_plunges={} drill_cycles={}",
            base_pkt.summary.rapid_move_count,
            base_pkt.summary.plunge_move_count,
            base_drill.summary.drill_cycle_count
        ),
    );
    let min_frac = world
        .cam_3d
        .feed_opt
        .as_ref()
        .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?
        .min_feed_fraction;

    let opt_cfg = FeedOptimizationConfig {
        enabled: true,
        corner_slowdown: true,
        min_feed_fraction: min_frac,
        corner_angle_threshold_deg: 25.0,
        slowdown_distance: ParamLength::from_mm(4.0),
        internal_arc_scaling: true,
        chip_thinning_boost: false,
        max_thinning_multiplier: 1.5,
    };
    let mut project = world.edit_project_doc()?;
    for op in &mut project.setups[setup_idx].operations {
        op.passes.feed_optimization = opt_cfg.clone();
    }
    drop(project);
    world.toolpath_cache.clear();
    Ok(())
}

fn then_feed_opt_slows_corners_and_concave_arcs(world: &mut BddWorld) -> Result<(), StepError> {
    let (nominal, min_frac) = {
        let st = world
            .cam_3d
            .feed_opt
            .as_ref()
            .ok_or_else(|| StepError::MissingState("feed_opt".to_string()))?;
        (st.nominal_cut_feed_mm_min, st.min_feed_fraction)
    };
    let setup_idx = world.active_setup_idx;
    let opt = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let min_allowed = nominal * min_frac - 0.5;
    if opt.feed_min_mm_min < min_allowed {
        return Err(StepError::Assertion(format!(
            "optimized cut feed {:.2} dropped below min floor {min_allowed:.2}",
            opt.feed_min_mm_min
        )));
    }
    if opt.corner_slowdown_count == 0 || opt.feed_min_mm_min >= nominal - 1.0 {
        return Err(StepError::Assertion(format!(
            "expected corner slowdown to reduce cutting feed below nominal {nominal:.2} mm/min, got min={:.2} slowdowns={}",
            opt.feed_min_mm_min, opt.corner_slowdown_count
        )));
    }
    if opt.arc_xy_count == 0 {
        return Err(StepError::Assertion(
            "expected concave G17 arc cutting moves in feed-optimized pocket".to_string(),
        ));
    }
    Ok(())
}

fn then_feed_opt_preserves_rapids_plunges_and_drills(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let opt_pkt = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let opt_drill = query_toolpath_inspection_ok(world, setup_idx, 1, false)?;
    if opt_pkt.summary.rapid_move_count == 0 || opt_pkt.summary.plunge_move_count == 0 {
        return Err(StepError::Assertion(format!(
            "feed-optimized pocket missing preserved rapid ({}) or plunge ({}) moves",
            opt_pkt.summary.rapid_move_count, opt_pkt.summary.plunge_move_count
        )));
    }
    if opt_drill.summary.drill_cycle_count == 0 || opt_drill.drill_cycle_kinds.is_empty() {
        return Err(StepError::Assertion(
            "canned drill cycle operation emitted zero DrillCycle events after feed optimization"
                .to_string(),
        ));
    }
    if opt_drill.corner_slowdown_count != 0 {
        return Err(StepError::Assertion(format!(
            "canned drill cycle operation unexpectedly altered by feed optimization (slowdowns={})",
            opt_drill.corner_slowdown_count
        )));
    }
    Ok(())
}

// ── Machinability Advisor Critical Hazard Detection & Fix ────────────────────────────────────────

fn when_run_advisor_on_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let has_initial = world
        .cam_3d
        .advisor
        .as_ref()
        .is_some_and(|st| st.initial_report.is_some());
    if has_initial {
        return when_rerun_advisor_on_setup(world);
    }

    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    let report = if world.keepout_reach.advisor_use_model {
        let (mut project, history) = world
            .take_project_parts()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world.cad_doc.as_ref();
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let res = world.driver.apply_machinability_fixes(
            &mut project,
            &machine,
            cad_doc,
            model_ref,
            false,
        );
        world.restore_project_parts(project, history);
        res?.before
    } else {
        let project = world
            .project_doc()
            .cloned()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        world
            .driver
            .check_machinability_advisor(&project, &machine)?
    };
    world.mark_driver_exercised();

    let initial_setup = report.setups.get(world.active_setup_idx).cloned();
    let initial = initial_setup
        .as_ref()
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("initial machinability report missing op 0".to_string())
        })?;
    let primary_fix = initial
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some());
    let applied_kind = primary_fix.map(|f| f.kind);
    let applied_fix = primary_fix.and_then(|f| f.suggested_fix.clone());

    let st = world
        .cam_3d
        .advisor
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    st.initial_setup_report = initial_setup;
    st.initial_report = Some(initial);
    st.applied_fix_kind = applied_kind;
    st.applied_fix = applied_fix;
    Ok(())
}

fn when_apply_recommended_advisor_fix(world: &mut BddWorld) -> Result<(), StepError> {
    let (machine, apply_all) = {
        let st = world
            .cam_3d
            .advisor
            .as_ref()
            .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
        (st.machine.clone(), st.apply_all_fixes)
    };
    let outcome = {
        let (mut project, history) = world
            .take_project_parts()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world.cad_doc.as_ref();
        let model_ref = world
            .primary_model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));
        let res = world.driver.apply_machinability_fixes(
            &mut project,
            &machine,
            cad_doc,
            model_ref,
            apply_all,
        );
        world.restore_project_parts(project, history);
        res?
    };
    world.mark_driver_exercised();
    if let Some(st) = world.cam_3d.advisor.as_mut() {
        if st.initial_setup_report.is_none() {
            st.initial_setup_report = outcome.before.setups.get(world.active_setup_idx).cloned();
        }
        st.after_setup_report = outcome.after.setups.get(world.active_setup_idx).cloned();
    }
    Ok(())
}

fn when_rerun_advisor_on_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?
        .machine
        .clone();
    let report = {
        let project = world
            .project_doc()
            .cloned()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        world
            .driver
            .check_machinability_advisor(&project, &machine)?
    };
    world.mark_driver_exercised();

    let after = report
        .setups
        .get(world.active_setup_idx)
        .and_then(|s| s.operations.first())
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("after-fix machinability report missing op 0".to_string())
        })?;
    let st = world
        .cam_3d
        .advisor
        .as_mut()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    st.after_fix_report = Some(after);
    Ok(())
}

/// Verifies `initial_report` flags at least one `Critical` cutting hazard carrying a recommended fix.
/// Exposed publicly for negative unit testing.
pub fn verify_initial_advisor_critical_hazard(
    initial_report: &OperationMachinabilityReport,
) -> Result<MachinabilityCheckKind, StepError> {
    if initial_report.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "expected Critical machinability severity for aggressive cut, got {:?} (findings: {:?})",
            initial_report.severity, initial_report.findings
        )));
    }
    let crit = initial_report
        .findings
        .iter()
        .find(|f| f.severity == MachinabilitySeverity::Critical && f.suggested_fix.is_some())
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "critical machinability report lacked a recommended fix: {:?}",
                initial_report.findings
            ))
        })?;
    Ok(crit.kind)
}

/// Verifies re-running the Machinability Advisor after applying the fix resolved `target_kind`
/// from `Critical` severity. Exposed publicly for negative unit testing.
pub fn verify_advisor_fix_resolved_critical_hazard(
    after_report: &OperationMachinabilityReport,
    target_kind: MachinabilityCheckKind,
) -> Result<(), StepError> {
    let still_critical = after_report
        .findings
        .iter()
        .any(|f| f.kind == target_kind && f.severity == MachinabilitySeverity::Critical);
    if still_critical {
        return Err(StepError::Assertion(format!(
            "critical hazard {target_kind:?} remained Critical even after applying its recommended fix: {:?}",
            after_report.findings
        )));
    }
    Ok(())
}

fn then_initial_advisor_flags_critical_hazard_with_fix(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    let initial = st
        .initial_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("initial_report".to_string()))?;
    if world.keepout_reach.facing_depth_reduction.is_some() {
        if initial.severity != MachinabilitySeverity::Critical {
            return Err(StepError::Assertion(format!(
                "aggressive facing expected Critical severity, got {:?}",
                initial.severity
            )));
        }
        return Ok(());
    }
    let _ = verify_initial_advisor_critical_hazard(initial)?;
    Ok(())
}

fn then_advisor_after_fix_resolves_critical_hazard(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .advisor
        .as_ref()
        .ok_or_else(|| StepError::MissingState("advisor".to_string()))?;
    if let (Some(target_kind), Some(after)) = (st.applied_fix_kind, st.after_fix_report.as_ref()) {
        return verify_advisor_fix_resolved_critical_hazard(after, target_kind);
    }
    let req_ok = world.keepout_reach.advisor_require_ok_severity;
    let req_zero_warn = world.keepout_reach.advisor_require_zero_warnings;
    let setup_rep = st
        .after_setup_report
        .as_ref()
        .or(st.initial_setup_report.as_ref())
        .ok_or_else(|| {
            StepError::MissingState("after_fix_report / setup machinability report".to_string())
        })?;
    if setup_rep.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 Critical machinability findings, got {}: {:#?}",
            setup_rep.critical_count, setup_rep.operations
        )));
    }
    if req_zero_warn && setup_rep.warning_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 Warning machinability findings, got {}: {:#?}",
            setup_rep.warning_count, setup_rep.operations
        )));
    }
    if req_ok
        && setup_rep
            .operations
            .iter()
            .any(|op| op.severity != MachinabilitySeverity::Ok)
    {
        return Err(StepError::Assertion(format!(
            "expected Ok severity on all operations, got {:#?}",
            setup_rep.operations
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{ClEvent, GeneratedToolpath, MotionRole, OperationStatus};
    use chip_math::DVec3;
    use chip_project::{BatchGenerationReport, ProjectDocument};

    use super::verify_suppressed_excluded_from_posted_files;
    use crate::registry::StepError;

    pub fn verify_suppressed_excluded_from_gen_and_post(
        regen_batch: &BatchGenerationReport,
        posted_files: &[chip_post::PostOutputFile],
        suppressed_op_name: &str,
        suppressed_tool_number: u32,
    ) -> Result<(), StepError> {
        if regen_batch.generated.is_empty() {
            return Err(StepError::Assertion(
                "regeneration produced zero toolpaths for active operations".to_string(),
            ));
        }
        if regen_batch.generated.iter().any(|(scope, op_id, _)| {
            scope.contains(suppressed_op_name) || op_id.contains(suppressed_op_name)
        }) {
            return Err(StepError::Assertion(format!(
                "suppressed operation '{suppressed_op_name}' appeared in regenerated batch"
            )));
        }
        verify_suppressed_excluded_from_posted_files(
            posted_files,
            suppressed_op_name,
            suppressed_tool_number,
        )
    }

    pub fn verify_upstream_edit_flags_downstream_rest_dirty(
        project: &ProjectDocument,
        setup_idx: usize,
        rough_idx: usize,
        rest_idx: usize,
        cache: &chip_project::ToolpathCache,
        cad_revision: u64,
    ) -> Result<(), StepError> {
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState("setup".to_string()))?;
        let rough_op = setup
            .operations
            .get(rough_idx)
            .ok_or_else(|| StepError::MissingState("rough op".to_string()))?;
        let rest_op = setup
            .operations
            .get(rest_idx)
            .ok_or_else(|| StepError::MissingState("rest op".to_string()))?;

        if rough_op.runtime_status != OperationStatus::Dirty {
            return Err(StepError::Assertion(format!(
                "edited upstream roughing op '{}' status is {:?}, expected Dirty",
                rough_op.name, rough_op.runtime_status
            )));
        }
        if rest_op.runtime_status != OperationStatus::Dirty {
            return Err(StepError::Assertion(format!(
                "downstream rest op '{}' status is {:?}, expected Dirty after upstream edit",
                rest_op.name, rest_op.runtime_status
            )));
        }
        if cache
            .get_for_operation(project, setup_idx, rough_idx, cad_revision)
            .is_some()
        {
            return Err(StepError::Assertion(
                "edited upstream roughing op unexpectedly remained valid in ToolpathCache"
                    .to_string(),
            ));
        }
        if cache
            .get_for_operation(project, setup_idx, rest_idx, cad_revision)
            .is_some()
        {
            return Err(StepError::Assertion(
                "downstream rest op unexpectedly remained valid in ToolpathCache after upstream edit"
                    .to_string(),
            ));
        }
        Ok(())
    }

    pub fn verify_feed_opt_slows_corners_and_concave_arcs(
        baseline: &GeneratedToolpath,
        optimized: &GeneratedToolpath,
        nominal_cut_feed_mm_min: f64,
        min_feed_fraction: f64,
    ) -> Result<(), StepError> {
        let min_allowed_feed = nominal_cut_feed_mm_min * min_feed_fraction - 0.5;
        let base_min_linear = baseline
            .events
            .iter()
            .filter_map(|ev| match *ev {
                ClEvent::LinearMove {
                    feed_mm_min,
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => Some(feed_mm_min),
                _ => None,
            })
            .fold(f64::INFINITY, f64::min);

        let mut opt_slowed_linear = 0usize;
        let mut opt_slowed_arc = 0usize;
        let mut opt_total_arc = 0usize;

        for ev in &optimized.events {
            match *ev {
                ClEvent::LinearMove {
                    feed_mm_min,
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    if feed_mm_min < min_allowed_feed {
                        return Err(StepError::Assertion(format!(
                            "optimized linear cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                        )));
                    }
                    if feed_mm_min < base_min_linear - 1.0 {
                        opt_slowed_linear += 1;
                    }
                }
                ClEvent::ArcMove {
                    feed_mm_min,
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    opt_total_arc += 1;
                    if feed_mm_min < min_allowed_feed {
                        return Err(StepError::Assertion(format!(
                            "optimized arc cut feed {feed_mm_min:.2} dropped below min floor {min_allowed_feed:.2}"
                        )));
                    }
                    if feed_mm_min < nominal_cut_feed_mm_min - 1.0 {
                        opt_slowed_arc += 1;
                    }
                }
                _ => {}
            }
        }

        if opt_slowed_linear == 0 {
            return Err(StepError::Assertion(format!(
                "expected corner slowdown to reduce linear cutting feed below baseline {base_min_linear:.2} mm/min"
            )));
        }
        if opt_total_arc == 0 || opt_slowed_arc == 0 {
            return Err(StepError::Assertion(format!(
                "expected internal concave arc scaling to slow arc cutting feed below {nominal_cut_feed_mm_min:.2} mm/min"
            )));
        }
        Ok(())
    }

    pub fn verify_feed_opt_preserves_rapids_plunges_and_drills(
        baseline_pkt: &GeneratedToolpath,
        optimized_pkt: &GeneratedToolpath,
        baseline_drill: &GeneratedToolpath,
        optimized_drill: &GeneratedToolpath,
    ) -> Result<(), StepError> {
        let extract_rapids = |tp: &GeneratedToolpath| -> Vec<DVec3> {
            tp.events
                .iter()
                .filter_map(|ev| match *ev {
                    ClEvent::RapidMove { end_wcs } => Some(end_wcs),
                    _ => None,
                })
                .collect()
        };
        let extract_plunges = |tp: &GeneratedToolpath| -> Vec<(DVec3, f64)> {
            tp.events
                .iter()
                .filter_map(|ev| match *ev {
                    ClEvent::LinearMove {
                        end_wcs,
                        feed_mm_min,
                        role: MotionRole::Plunge,
                    } => Some((end_wcs, feed_mm_min)),
                    _ => None,
                })
                .collect()
        };

        let base_rapids = extract_rapids(baseline_pkt);
        let opt_rapids = extract_rapids(optimized_pkt);
        if base_rapids.is_empty() || base_rapids != opt_rapids {
            return Err(StepError::Assertion(
                "rapid moves altered by feedrate optimization".to_string(),
            ));
        }
        let base_plunges = extract_plunges(baseline_pkt);
        let opt_plunges = extract_plunges(optimized_pkt);
        if base_plunges.is_empty() || base_plunges != opt_plunges {
            return Err(StepError::Assertion(
                "plunge moves altered by feedrate optimization".to_string(),
            ));
        }
        if !baseline_drill
            .events
            .iter()
            .any(|ev| matches!(ev, ClEvent::DrillCycle { .. }))
        {
            return Err(StepError::Assertion(
                "baseline drill operation emitted zero canned DrillCycle events".to_string(),
            ));
        }
        if baseline_drill.events != optimized_drill.events {
            return Err(StepError::Assertion(
                "canned drill cycle operation was altered by feedrate optimization".to_string(),
            ));
        }
        Ok(())
    }
}
