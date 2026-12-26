//! Stock simulation & metrology BDD steps (shared `When` and canonical `Then` assertions).

#[cfg(test)]
use chip_cam::GeneratedToolpath;
use chip_cam::{StrategyParams, TabProfileKind};
#[cfg(test)]
use chip_math::DVec2;
#[cfg(test)]
use chip_sim::SetupSimulationResult;
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    context::OpTag,
    driver::{
        DriverSimSetupRequest,
        p54_types::{StockCaliperProbe, StockCaliperReport},
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        SimCleanOutcome, SimDiagSeverity, SimDiagnosticKind, SimResolutionTier, SimScope,
        StockSimMode,
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Shared canonical When steps
    reg.when_param(
        "I run {mode:StockSimMode} stock simulation",
        when_run_stock_simulation,
    );
    reg.when_template(
        "I run {mode:StockSimMode} stock simulation at {tier:SimResolutionTier} resolution",
        when_run_stock_simulation_at_resolution,
    );
    reg.when(
        "I configure a cutter pass encroaching into the setup fixture",
        when_configure_encroaching_fixture_pass,
    );

    // Shared canonical simulation diagnostic & clean-pass Then assertions
    reg.then_template(
        "{engine:SimScope} stock simulation reports {severity:SimDiagSeverity} {diag:SimDiagnosticKind} diagnostic(s)",
        then_stock_sim_reports_diagnostic,
    );
    reg.then_template(
        "{engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}",
        then_stock_sim_reports_zero,
    );

    // Holding tab bridge material check
    reg.then(
        "uncut bridge material remains at every generated tab location connecting the part to the surrounding stock",
        then_uncut_bridge_remains_at_all_tabs,
    );

    // 3D finishing gouge accuracy check
    reg.then(
        "the maximum simulated gouge depth into the target surface does not exceed the configured gouge tolerance",
        then_max_simulated_gouge_within_tolerance,
    );
}

fn when_configure_encroaching_fixture_pass(world: &mut BddWorld) -> Result<(), StepError> {
    if world
        .setups_state
        .expanded_workholding
        .expected_parallels
        .is_some()
    {
        return crate::steps::setups::configure_encroaching_parallels_pass(world);
    }
    super::volumetric_and_collision::when_configure_clamp_strike_pass(world)
}

fn when_run_stock_simulation_for_setup(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cursor.sim_plan.surface_finish {
        return super::surface_finish::run_stock_surface_finish_sim(world);
    }

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let mut req = DriverSimSetupRequest::new(
        project,
        world.active_setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    req.smooth_preview = true;
    crate::builders::world_context::apply_sim_plan_to_request(&world.cursor.sim_plan, &mut req);

    let mut sim = world.driver.simulate_setup(req)?;
    world.mark_driver_exercised();

    world.sim_results.clear();
    if let Some(full) = sim.full_result.take() {
        world.sim_results.push(full);
    }
    world.simulation.p44_m4.last_heightmap_setup_sim = Some(sim.clone_summary());
    world.driver_sim_results = vec![sim];
    Ok(())
}

/// Verifies uncut bridge material remains in `sim.final_stock` at every generated holding tab
/// location in `tp.tab_markers_wcs` (strictly above `part_bottom_z_wcs`).
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_uncut_tab_bridges_in_stock(
    sim: &SetupSimulationResult,
    tp: &GeneratedToolpath,
    part_bottom_z_wcs: f64,
    expected_tab_height_mm: f64,
    tool_radius_mm: f64,
) -> Result<(), StepError> {
    if tp.tab_markers_wcs.is_empty() {
        return Err(StepError::Assertion(
            "no holding tab markers present on toolpath".to_string(),
        ));
    }

    let min_bridge_z = part_bottom_z_wcs + (expected_tab_height_mm * 0.45).max(0.35);

    for (idx, tab) in tp.tab_markers_wcs.iter().enumerate() {
        let center_xy = DVec2::new(tab.center_wcs.x, tab.center_wcs.y);
        let tan = tab.tangent_xy.normalize_or_zero();
        // Bottom loop winds CW viewed from +Z, so left-hand normal `(-tan.y, tan.x)` points OUTWARD
        // into the cut kerf! Sample both normals in case a contour orientation differs and pick the
        // side whose non-tab kerf is cut lower, verifying the tab center itself retains bridge material.
        let n_left = DVec2::new(-tan.y, tan.x);
        let n_right = -n_left;

        let kerf_left = center_xy + n_left * tool_radius_mm;
        let kerf_right = center_xy + n_right * tool_radius_mm;

        // Check a point shifted along the edge outside the tab width to identify the machined kerf side.
        // Note: `HeightfieldStock::sample_stock_z` returns `None` when stock is cut all the way through
        // to the bottom (`z <= z_bottom`), so treat `None` inside the stock XY bounds as `part_bottom_z_wcs`.
        let shift = tan * (tab.width_mm + tool_radius_mm + 2.0);
        let away_left_z = sim
            .final_stock
            .sample_stock_z(kerf_left.x + shift.x, kerf_left.y + shift.y)
            .unwrap_or(part_bottom_z_wcs);
        let away_right_z = sim
            .final_stock
            .sample_stock_z(kerf_right.x + shift.x, kerf_right.y + shift.y)
            .unwrap_or(part_bottom_z_wcs);

        let (kerf_pt, away_z) = if away_left_z <= away_right_z {
            (kerf_left, away_left_z)
        } else {
            (kerf_right, away_right_z)
        };

        // Sample the exact tab bridge apex in the machined kerf right at the tab center
        let bridge_z = sim
            .final_stock
            .sample_stock_z(kerf_pt.x, kerf_pt.y)
            .unwrap_or(part_bottom_z_wcs);

        if bridge_z < min_bridge_z {
            return Err(StepError::Assertion(format!(
                "tab #{idx} at ({:.2}, {:.2}) lacks uncut bridge material: kerf Z={bridge_z:.3} mm < min_bridge_z={min_bridge_z:.3} mm (adjacent cut kerf Z={away_z:.3} mm)",
                kerf_pt.x, kerf_pt.y
            )));
        }
        if bridge_z <= away_z + 0.35 {
            return Err(StepError::Assertion(format!(
                "tab #{idx} at ({:.2}, {:.2}) bridge Z={bridge_z:.3} mm is not raised above surrounding cut kerf Z={away_z:.3} mm",
                kerf_pt.x, kerf_pt.y
            )));
        }
    }
    Ok(())
}

fn then_uncut_bridge_remains_at_all_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    let params = world.cursor.op_params_by_tag(OpTag::OuterContour)?;
    let part_bottom_z_wcs = params
        .part_bottom_z_wcs
        .ok_or_else(|| StepError::MissingState("OpContextParams.part_bottom_z_wcs".to_string()))?;
    let tab_height_mm = params
        .tab_height_mm
        .ok_or_else(|| StepError::MissingState("OpContextParams.tab_height_mm".to_string()))?;
    let setup_idx = world.active_setup_idx;

    let rep = world
        .query_with_driver(|drv, env| {
            drv.probe_simulated_stock(env, setup_idx, StockCaliperProbe::VerifyTabs)
        })?
        .map_err(|e| StepError::Assertion(format!("holding-tab stock caliper failed: {e}")))?;
    let StockCaliperReport::VerifyTabs(tv) = rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::VerifyTabs".to_string(),
        ));
    };
    if tv.total_tabs == 0 {
        return Err(StepError::Assertion(
            "tab verification reported 0 tabs".to_string(),
        ));
    }
    if !tv.passed || tv.failed_tabs > 0 {
        return Err(StepError::Assertion(format!(
            "tab verification failed ({}/{} intact): {:?}",
            tv.intact_tabs, tv.total_tabs, tv.checks
        )));
    }

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let (_, tp) = world
        .toolpath_cache
        .get_for_operation(project, setup_idx, 0, world.cad_revision)
        .ok_or_else(|| StepError::MissingState("contour toolpath".to_string()))?;
    let op = &project.setups[setup_idx].operations[0];
    let tool_id = op
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("contour tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("contour tool".to_string()))?;
    let tool_r = 0.5 * tool.geometry.cutting_diameter_mm();

    // For roughing + finishing outer contour operations with triangular holding tabs (S2),
    // also verify every radial roughing and finishing pass below tab top height emits `TabRamp`
    // lifts and never slices through any tab center.
    if let Some(StrategyParams::Contour2D(p)) = &op.strategy
        && p.tabs.enabled
        && matches!(p.tabs.profile, TabProfileKind::Triangular { .. })
        && p.finish_passes > 0
    {
        let radial_leave = op.passes.stock_to_leave_radial.value_mm.max(0.0);
        let finish_count = p.finish_passes as usize;
        let finish_step = p.finish_stepover.value_mm.max(0.01);
        let rough_count = p.roughing_passes as usize;
        let rough_step = p.roughing_stepover.value_mm.max(0.05);
        let total_finish_stock = (finish_count as f64) * finish_step;

        let mut expected_offsets = Vec::with_capacity(rough_count + finish_count);
        for r_idx in (0..rough_count).rev() {
            expected_offsets
                .push(tool_r + radial_leave + total_finish_stock + (r_idx as f64) * rough_step);
        }
        for f_idx in (0..finish_count).rev() {
            expected_offsets.push(tool_r + radial_leave + (f_idx as f64) * finish_step);
        }

        let tab_top_z = part_bottom_z_wcs + tab_height_mm;
        crate::steps::cam::verify_all_radial_passes_ramp_over_tabs(
            &tp,
            &expected_offsets,
            tab_top_z,
        )?;
    }

    Ok(())
}

/// Verifies `sim.error_report.max_gouge_mm <= configured_gouge_tolerance_mm`.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_max_gouge_within_tolerance(
    sim: &SetupSimulationResult,
    configured_gouge_tolerance_mm: f64,
) -> Result<(), StepError> {
    verify_error_report_gouge_within_tolerance(
        sim.error_report.as_ref(),
        configured_gouge_tolerance_mm,
    )
}

fn verify_error_report_gouge_within_tolerance(
    report: Option<&chip_stock::StockErrorReport>,
    configured_gouge_tolerance_mm: f64,
) -> Result<(), StepError> {
    let report = report.ok_or_else(|| {
        StepError::Assertion("simulation result has no StockErrorReport for 3D target".to_string())
    })?;
    if !report.max_gouge_mm.is_finite() {
        return Err(StepError::Assertion(
            "simulated max_gouge_mm is non-finite".to_string(),
        ));
    }
    if report.max_gouge_mm > configured_gouge_tolerance_mm {
        return Err(StepError::Assertion(format!(
            "simulated max gouge {:.4} mm exceeds configured gouge tolerance {:.4} mm",
            report.max_gouge_mm, configured_gouge_tolerance_mm
        )));
    }
    Ok(())
}

fn then_max_simulated_gouge_within_tolerance(world: &mut BddWorld) -> Result<(), StepError> {
    let gouge_tol = world
        .cursor
        .sim_plan
        .gouge_tolerance_override_mm
        .ok_or_else(|| {
            StepError::MissingState("ContextSimPlan.gouge_tolerance_override_mm".to_string())
        })?;
    let setup_idx = world.active_setup_idx;
    let metrics = world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))?;
    verify_error_report_gouge_within_tolerance(metrics.error_report.as_ref(), gouge_tol)
}

/// Verifies every simulation result in `sims` contains zero `CriticalError` diagnostics.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_zero_critical_diagnostics_in_results(
    sims: &[crate::driver::DriverSimResult],
    label: &str,
) -> Result<(), StepError> {
    if sims.is_empty() {
        return Err(StepError::MissingState("driver_sim_results".to_string()));
    }
    for (idx, sim) in sims.iter().enumerate() {
        if sim.critical_error_count > 0 {
            let details: Vec<String> = sim
                .diagnostics
                .iter()
                .filter(|d| d.severity == chip_sim::SimSeverity::CriticalError)
                .take(5)
                .map(|d| format!("{:?}: {}", d.kind, d.message))
                .collect();
            return Err(StepError::Assertion(format!(
                "{label} result[{idx}] reported {} critical diagnostic(s): {}",
                sim.critical_error_count,
                details.join("; ")
            )));
        }
    }
    Ok(())
}

/// Verifies every simulation result in `sims` contains zero `FixtureCollision` diagnostics.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_zero_fixture_collisions_in_results(
    sims: &[crate::driver::DriverSimResult],
    label: &str,
) -> Result<(), StepError> {
    if sims.is_empty() {
        return Err(StepError::MissingState("driver_sim_results".to_string()));
    }
    for (idx, sim) in sims.iter().enumerate() {
        let count = sim.diagnostic_counts().fixture_collision;
        if count > 0 {
            return Err(StepError::Assertion(format!(
                "{label} result[{idx}] reported {count} fixture collision diagnostic(s)"
            )));
        }
    }
    Ok(())
}

/// Verifies every simulation result in `sims` contains zero `RapidIntoStock` diagnostics.
/// Exposed publicly for negative unit tests.
#[cfg(test)]
pub fn verify_zero_rapid_into_stock_in_results(
    sims: &[crate::driver::DriverSimResult],
    label: &str,
) -> Result<(), StepError> {
    if sims.is_empty() {
        return Err(StepError::MissingState("driver_sim_results".to_string()));
    }
    for (idx, sim) in sims.iter().enumerate() {
        let count = sim.diagnostic_counts().rapid_into_stock;
        if count > 0 {
            return Err(StepError::Assertion(format!(
                "{label} result[{idx}] reported {count} rapid-into-stock diagnostic(s)"
            )));
        }
    }
    Ok(())
}

fn query_simulated_setups_metrics(
    world: &mut BddWorld,
) -> Result<Vec<crate::driver::p54_types::SimulationMetricsReport>, StepError> {
    if world.driver_sim_results.is_empty() && world.sim_results.is_empty() {
        return Err(StepError::MissingState("driver_sim_results".to_string()));
    }
    let setup_count = world.project.as_ref().map_or(0, |p| p.setups.len());
    let indices: Vec<usize> =
        if world.driver_sim_results.len() > 1 && setup_count >= world.driver_sim_results.len() {
            (0..world.driver_sim_results.len()).collect()
        } else {
            vec![world.active_setup_idx]
        };
    let mut out = Vec::with_capacity(indices.len());
    for idx in indices {
        let m = world
            .query_with_driver(|drv, env| {
                drv.query_simulation_metrics(env, Some(idx), false, false)
            })?
            .map_err(|e| {
                StepError::Assertion(format!("query simulation metrics setup #{idx} failed: {e}"))
            })?;
        out.push(m);
    }
    Ok(out)
}

fn verify_zero_critical_sim_diagnostics(
    world: &mut BddWorld,
    label: &str,
) -> Result<(), StepError> {
    let reports = query_simulated_setups_metrics(world)?;
    for (idx, m) in reports.iter().enumerate() {
        if m.critical_error_count > 0 {
            let details: Vec<String> = m
                .diagnostics
                .iter()
                .filter(|d| d.severity == chip_sim::SimSeverity::CriticalError)
                .take(5)
                .map(|d| format!("{:?}: {}", d.kind, d.message))
                .collect();
            return Err(StepError::Assertion(format!(
                "{label} result[{idx}] reported {} critical diagnostic(s): {}",
                m.critical_error_count,
                details.join("; ")
            )));
        }
    }
    Ok(())
}

fn then_stock_sim_reports_zero(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
    let engine: SimScope = args.param("engine")?;
    let outcome: SimCleanOutcome = args.param("outcome")?;
    let scope_label = match engine {
        SimScope::Setup => "setup stock simulation",
        SimScope::Volumetric => "volumetric stock simulation",
        SimScope::Rotary4thAxis => "4th-axis rotary stock simulation",
    };
    match outcome {
        SimCleanOutcome::CriticalCrashesOrGouges | SimCleanOutcome::Collisions => {
            verify_zero_critical_sim_diagnostics(world, scope_label)
        }
        SimCleanOutcome::FixtureCollisions => then_stock_sim_zero_fixture_collisions(world),
        SimCleanOutcome::RapidIntoStockCrashes => {
            let reports = query_simulated_setups_metrics(world)?;
            for (idx, m) in reports.iter().enumerate() {
                if m.issue_counts.rapid_into_stock > 0 {
                    return Err(StepError::Assertion(format!(
                        "{scope_label} result[{idx}] reported {} rapid-into-stock diagnostic(s)",
                        m.issue_counts.rapid_into_stock
                    )));
                }
            }
            Ok(())
        }
        SimCleanOutcome::ShankRubs => {
            crate::steps::cam_boundaries::then_volumetric_sim_reports_zero_shank_rubs(world)
        }
        SimCleanOutcome::TargetPartGougesOrHolderCollisions => {
            crate::steps::cam_boundaries::then_volumetric_sim_reports_zero_gouges_or_holder_collisions(
                world,
            )
        }
        SimCleanOutcome::ThreadMillFluteReach => {
            crate::steps::cam_boundaries::then_pre_drilled_thread_mill_zero_flute_reach(world)
        }
    }
}

fn then_stock_sim_zero_fixture_collisions(world: &mut BddWorld) -> Result<(), StepError> {
    let reports = query_simulated_setups_metrics(world)?;
    for (idx, m) in reports.iter().enumerate() {
        if m.issue_counts.fixture_collision > 0 {
            return Err(StepError::Assertion(format!(
                "stock simulation result[{idx}] reported {} fixture collision diagnostic(s)",
                m.issue_counts.fixture_collision
            )));
        }
    }
    Ok(())
}

fn when_run_stock_simulation(world: &mut BddWorld, mode: StockSimMode) -> Result<(), StepError> {
    match mode {
        StockSimMode::Setup => when_run_stock_simulation_for_setup(world),
        StockSimMode::TopDown25d => super::gpu_and_scrub::when_run_top_down_25d_sim(world),
        StockSimMode::Volumetric3d => {
            super::volumetric_and_collision::when_run_volumetric_stock_simulation(world)
        }
        StockSimMode::Rotary4thAxis => {
            crate::steps::cam_rotary::when_run_rotary_stock_simulation_for_setup(world)
        }
        StockSimMode::RotaryCylindrical => {
            super::gpu_and_scrub::when_run_rotary_cylindrical_sim(world)
        }
        StockSimMode::MultiSetup => {
            crate::steps::setups::when_run_stock_simulation_across_all_setups(world)
        }
        StockSimMode::MachinedPartVolumetric3d => {
            crate::steps::cam_boundaries::when_run_volumetric_sim_on_machined_part(world)
        }
        StockSimMode::GpuVolumetric3d => {
            super::gpu_and_scrub::when_run_gpu_volumetric_3d_sim(world)
        }
        StockSimMode::GpuRotary4Axis => super::gpu_and_scrub::when_run_gpu_rotary_4_axis_sim(world),
        StockSimMode::GpuRotaryCylindrical => {
            super::gpu_and_scrub::when_run_gpu_rotary_cylindrical_sim(world)
        }
        StockSimMode::GpuTopDown25d => super::gpu_and_scrub::when_run_gpu_top_down_25d_sim(world),
    }
}

fn when_run_stock_simulation_at_resolution(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let mode: StockSimMode = args.param("mode")?;
    let tier: SimResolutionTier = args.param("tier")?;
    super::gpu_and_scrub::when_run_stock_simulation_at_resolution(world, mode, tier)
}

fn then_stock_sim_reports_diagnostic(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let _engine: SimScope = args.param("engine")?;
    let severity: SimDiagSeverity = args.param("severity")?;
    let diag: SimDiagnosticKind = args.param("diag")?;

    // Every diagnostic kind except `FluteReach` strictly requires critical severity.
    if diag != SimDiagnosticKind::FluteReach && severity == SimDiagSeverity::Any {
        return Err(StepError::InvalidParameter(format!(
            "diagnostic `{diag:?}` requires critical severity qualifier"
        )));
    }

    match diag {
        SimDiagnosticKind::FixtureCollision => then_stock_sim_critical_fixture_collision(world),
        SimDiagnosticKind::RapidCrash => {
            super::volumetric_and_collision::then_sim_reports_critical_rapid_crash(world)
        }
        SimDiagnosticKind::TargetPartGouge => {
            super::volumetric_and_collision::then_sim_reports_critical_target_gouge(world)
        }
        SimDiagnosticKind::ToolHolderCollision => {
            super::volumetric_and_collision::then_sim_reports_critical_holder_collision(world)
        }
        SimDiagnosticKind::FluteReach => {
            super::volumetric_and_collision::then_sim_reports_flute_reach_diagnostic(world)
        }
        SimDiagnosticKind::ChuckCollision => {
            super::volumetric_and_collision::then_rotary_chuck_sim_reports_critical_collision(world)
        }
        SimDiagnosticKind::UnsafePlunge => {
            crate::steps::cam_boundaries::then_thread_mill_no_pilot_flags_unsafe_plunge(world)
        }
        SimDiagnosticKind::NeckReachCollision => {
            crate::steps::cam_boundaries::then_undercut_missing_preslot_flags_neck_collisions(world)
        }
        SimDiagnosticKind::ShankCollision => {
            super::gpu_and_scrub::then_volumetric_reports_critical_shank_collision(world)
        }
    }
}

fn then_stock_sim_critical_fixture_collision(world: &mut BddWorld) -> Result<(), StepError> {
    if world
        .setups_state
        .expanded_workholding
        .expected_parallels
        .is_some()
    {
        return crate::steps::setups::verify_encroaching_parallels_collision(world);
    }
    super::volumetric_and_collision::then_clamp_sim_reports_critical_fixture_collision(world)
}
