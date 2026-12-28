//! Stock simulation & metrology BDD steps (shared `When` and canonical `Then` assertions).

#[cfg(test)]
use chip_cam::GeneratedToolpath;
use chip_cam::{StrategyParams, TabProfileKind};
#[cfg(test)]
use chip_math::DVec2;
#[cfg(test)]
use chip_sim::SetupSimulationResult;
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    context::OpTag,
    driver::{
        DriverAllSetupsSimRequest, DriverSimSetupRequest,
        p54_types::{StockCaliperProbe, StockCaliperReport},
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        SimCleanOutcome, SimDiagSeverity, SimDiagnosticKind, SimResolutionTier, SimScope,
        UserSimBackend, UserSimEngine,
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    // Declarative user stock simulation configuration `Given` steps
    reg.given_param(
        "simulation engine is configured to {engine:UserSimEngine}",
        given_sim_engine_configured,
    );
    reg.given_param(
        "simulation compute backend is configured to {backend:UserSimBackend}",
        given_sim_backend_configured,
    );
    reg.given_param(
        "simulation resolution is configured to {tier:SimResolutionTier}",
        given_sim_resolution_configured,
    );
    reg.given(
        "stock simulation targets all setups",
        given_sim_targets_all_setups,
    );
    reg.given(
        "stock simulation starts from the machined part solid",
        given_sim_starts_from_machined_part,
    );
    reg.given(
        "a CPU stock simulation baseline has been recorded for the setup",
        given_cpu_sim_baseline_recorded,
    );

    // Canonical single-pass stock simulation `When` step
    reg.when("I run stock simulation", when_run_stock_simulation);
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

fn given_sim_engine_configured(
    world: &mut BddWorld,
    engine: UserSimEngine,
) -> Result<(), StepError> {
    world.cursor.sim_config.engine = Some(engine.to_sim_engine_kind());
    Ok(())
}

fn given_sim_backend_configured(
    world: &mut BddWorld,
    backend: UserSimBackend,
) -> Result<(), StepError> {
    world.cursor.sim_config.backend = Some(backend.to_sim_backend_choice());
    Ok(())
}

fn given_sim_resolution_configured(
    world: &mut BddWorld,
    tier: SimResolutionTier,
) -> Result<(), StepError> {
    world.cursor.sim_config.resolution = Some(tier.to_sim_resolution());
    world.cursor.sim_config.resolution_tier = Some(tier);
    Ok(())
}

fn given_sim_targets_all_setups(world: &mut BddWorld) -> Result<(), StepError> {
    world.cursor.sim_config.all_setups = true;
    Ok(())
}

fn given_sim_starts_from_machined_part(world: &mut BddWorld) -> Result<(), StepError> {
    world.cursor.sim_config.initial_stock_from_part = true;
    Ok(())
}

fn given_cpu_sim_baseline_recorded(world: &mut BddWorld) -> Result<(), StepError> {
    execute_stock_simulation(world, Some(SimComputeBackendChoice::Cpu), true)
}

fn when_run_stock_simulation(world: &mut BddWorld) -> Result<(), StepError> {
    execute_stock_simulation(world, None, false)
}

/// Runs a single stock simulation pass honoring `world.cursor.sim_config` (explicit user
/// configuration; omitted `None` fields exercise each surface's real defaults) and declarative
/// `world.cursor.sim_plan` attributes.
fn execute_stock_simulation(
    world: &mut BddWorld,
    backend_override: Option<SimComputeBackendChoice>,
    is_baseline: bool,
) -> Result<(), StepError> {
    if !is_baseline {
        world.simulation.last_sim_pass_count = 0;
    }

    let sim_config = world.cursor.sim_config.clone();
    let sim_plan = world.cursor.sim_plan.clone();
    let effective_backend = backend_override.or(sim_config.backend);
    let effective_engine = sim_config.engine.or(sim_plan.preferred_engine);
    let effective_resolution = sim_config.resolution.or(sim_plan.preferred_resolution);

    if sim_config.all_setups || sim_plan.multi_setup {
        let mut project = world
            .project
            .take()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let cad_doc = world
            .cad_doc
            .as_ref()
            .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
        let model_bytes = world.primary_model_bytes.clone();
        let model_ref = model_bytes
            .as_ref()
            .map(|(n, b)| (n.as_str(), b.as_slice()));

        let mut verify_config = SimVerificationConfig::default();
        if let Some(tol) = sim_plan.gouge_tolerance_override_mm {
            verify_config.gouge_tol_mm = tol;
        }
        let mut req = DriverAllSetupsSimRequest::with_defaults(
            &mut project,
            cad_doc,
            world.cad_revision,
            &mut world.toolpath_cache,
            model_ref,
        );
        req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
        req.engine = effective_engine;
        req.resolution = effective_resolution;
        req.backend_choice = effective_backend;
        req.verify_config = verify_config;

        let res = world.driver.simulate_all_setups(req);
        world.install_project(project);
        let mut sims = res?;
        world.mark_driver_exercised();
        if !is_baseline {
            world.simulation.last_sim_pass_count += 1;
            world.simulation.last_sim_resolution_tier = sim_config.resolution_tier;
        }
        let fulls: Vec<_> = sims
            .iter_mut()
            .filter_map(|s| s.full_result.take())
            .collect();
        world.set_sim_results(fulls);
        world.driver_sim_results = sims;
        return Ok(());
    }

    let is_surface_finish_rerun = sim_plan.surface_finish
        && world
            .simulation
            .baseline_sim_without_surface_finish
            .is_some();

    let (mut sim, has_p49_rotary_op) = {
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

        let setup_idx = world.active_setup_idx;
        let has_p49_rotary_op = project.setups.get(setup_idx).is_some_and(|s| {
            s.operations
                .iter()
                .any(|o| o.id == "p49_rotary_tapered_ball")
        });

        let mut req = DriverSimSetupRequest::with_defaults(
            project,
            setup_idx,
            cad_doc,
            world.cad_revision,
            &world.toolpath_cache,
            model_ref,
        );
        req.extra_model_files = (!world.model_files.is_empty()).then_some(&world.model_files);
        crate::builders::world_context::apply_sim_plan_to_request(&sim_plan, &mut req);
        crate::builders::world_context::apply_user_sim_config_to_request(&sim_config, &mut req);
        if let Some(be) = backend_override {
            req.backend_choice = Some(be);
        }
        if is_surface_finish_rerun {
            req.resolution = Some(SimResolution::Fine);
            req.smooth_preview = true;
        } else if !sim_plan.surface_finish
            && !is_baseline
            && req.cl_override.is_none()
            && !req.initial_stock_from_part
            && matches!(req.engine, None | Some(SimEngineKind::Heightmap))
        {
            req.smooth_preview = true;
        }

        let sim = world.driver.simulate_setup(req)?;
        (sim, has_p49_rotary_op)
    };
    world.mark_driver_exercised();
    if !is_baseline {
        world.simulation.last_sim_pass_count += 1;
        world.simulation.last_sim_resolution_tier = sim_config.resolution_tier;
    }

    let summary = sim.clone_summary();
    world.replace_sim_result(sim.full_result.take());

    if is_baseline {
        world.simulation.baseline_sim = Some(summary.clone_summary());
        match summary.stock_kind.as_str() {
            "tri_dexel" => {
                world.simulation.p44_m4.cpu_volumetric_sim = Some(summary.clone_summary());
            }
            "cylindrical" => {
                world.simulation.p44_m4.cpu_rotary_sim = Some(summary.clone_summary());
            }
            _ => {
                world.simulation.p44_m4.last_heightmap_setup_sim = Some(summary.clone_summary());
            }
        }
        world.driver_sim_results = vec![sim];
        if world.p49.groove_cutter.is_some() {
            world.p49.groove_cpu_sim = Some(summary.clone_summary());
            let cpu_w =
                crate::steps::p49_tapered_cutters::probe_groove_top_width_via_driver(world)?;
            world.p49.groove_cpu_measured_width_mm = Some(cpu_w);
        }
        if has_p49_rotary_op {
            world.p49.rotary_cpu_sim = Some(summary);
        }
        return Ok(());
    }

    if summary.backend_is_gpu {
        match summary.stock_kind.as_str() {
            "tri_dexel" => {
                world.simulation.p44_m4.gpu_volumetric_sim = Some(summary.clone_summary());
            }
            "cylindrical" => {
                world.simulation.p44_m4.gpu_rotary_sim = Some(summary.clone_summary());
            }
            _ => {
                world.simulation.p44_m4.gpu_heightfield_sim = Some(summary.clone_summary());
            }
        }
    } else {
        match summary.stock_kind.as_str() {
            "tri_dexel" => {
                world.simulation.p44_m4.cpu_volumetric_sim = Some(summary.clone_summary());
            }
            "cylindrical" => {
                world.simulation.p44_m4.cpu_rotary_sim = Some(summary.clone_summary());
            }
            _ => {
                world.simulation.p44_m4.last_heightmap_setup_sim = Some(summary.clone_summary());
            }
        }
    }

    if let Some(res) = effective_resolution {
        world
            .simulation
            .p44_m4
            .resolution_tier_sims
            .push((res, summary.clone_summary()));
    }

    if is_surface_finish_rerun {
        world.simulation.surface_finish_rerun_sim = Some(sim);
    } else {
        world.driver_sim_results = vec![sim];
    }

    if world.p49.groove_cutter.is_some() {
        let measured = crate::steps::p49_tapered_cutters::probe_groove_top_width_via_driver(world)?;
        if summary.backend_is_gpu {
            world.p49.groove_gpu_sim = Some(summary.clone_summary());
            world.p49.groove_gpu_measured_width_mm = Some(measured);
        } else {
            world.p49.groove_cpu_sim = Some(summary.clone_summary());
            world.p49.groove_cpu_measured_width_mm = Some(measured);
        }
    }
    if has_p49_rotary_op {
        if summary.backend_is_gpu {
            world.p49.rotary_gpu_sim = Some(summary);
        } else {
            world.p49.rotary_cpu_sim = Some(summary);
        }
    }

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

    // For roughing + finishing outer contour operations with triangular holding tabs (S2),
    // verify via ToolpathInspectionReport that TabRamp lifts reach `tab_top_z` and align with
    // holding tab markers across all radial passes.
    let check_triangular_radial_tabs = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.first())
        .and_then(|op| match &op.strategy {
            Some(StrategyParams::Contour2D(p))
                if p.tabs.enabled
                    && matches!(p.tabs.profile, TabProfileKind::Triangular { .. })
                    && p.finish_passes > 0 =>
            {
                Some((p.roughing_passes as usize) + (p.finish_passes as usize))
            }
            _ => None,
        });
    if let Some(expected_radial_passes) = check_triangular_radial_tabs {
        let tab_top_z = part_bottom_z_wcs + tab_height_mm;
        let tp_rep = world
            .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
            .map_err(|e| {
                StepError::Assertion(format!("triangular tab toolpath inspection failed: {e}"))
            })?;
        if tp_rep.summary.tab_marker_count == 0 {
            return Err(StepError::Assertion(
                "contour toolpath has zero holding tab markers".to_string(),
            ));
        }
        let min_expected_ramps = expected_radial_passes * tp_rep.summary.tab_marker_count;
        if tp_rep.summary.tab_ramp_move_count < min_expected_ramps {
            return Err(StepError::Assertion(format!(
                "expected at least {min_expected_ramps} TabRamp moves across {expected_radial_passes} radial passes, got {}",
                tp_rep.summary.tab_ramp_move_count
            )));
        }
        let min_z = tp_rep.min_tab_bridge_z_wcs.ok_or_else(|| {
            StepError::Assertion("toolpath inspection reported no min_tab_bridge_z_wcs".to_string())
        })?;
        if min_z < tab_top_z - 0.15 {
            return Err(StepError::Assertion(format!(
                "radial pass tab bridge Z={min_z:.3} mm fell below tab_top_z={tab_top_z:.3} mm"
            )));
        }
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
