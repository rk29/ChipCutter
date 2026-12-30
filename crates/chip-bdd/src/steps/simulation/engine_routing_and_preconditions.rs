//! User-configured stock simulation routing, default automatic engine selection, composable
//! toolpath generation precondition parity, suppressed-setup zero-output handling, and
//! single-fault invalid simulation configuration rejection BDD steps.

use chip_project::ProjectCommand;
use chip_sim::SimulationMetricsReport;

use crate::{
    builders::world_context::{add_contextual_setup, attach_model_archetype},
    context::{ModelArchetype, SetupTag},
    driver::DriverGenerateSummary,
    registry::{StepError, StepRegistry},
    steps::{
        contextual::setup_and_ops::append_configured_operation,
        params::{
            CamOpKind, CutterClass, InvalidSimConfigFault, SetupKind, SimResolutionTier,
            SimRoutingSetupKind, StockPreset, UserSimBackend, UserSimEngine,
        },
        simulation::state::ToolpathParitySnapshot,
    },
    template::StepArgs,
    world::BddWorld,
};

pub fn register(reg: &mut StepRegistry) {
    reg.given_param(
        "a stock-simulation-routing {kind:SimRoutingSetupKind} project with default simulation settings",
        given_stock_sim_routing_project_with_defaults,
    );
    reg.given(
        "every operation in the setup is suppressed",
        given_every_operation_in_setup_suppressed,
    );

    reg.when(
        "I inspect the generated toolpath summary for the setup",
        when_inspect_generated_toolpath_summary,
    );
    reg.when_param(
        "I apply invalid simulation configuration {fault:InvalidSimConfigFault}",
        when_apply_invalid_sim_config,
    );

    reg.then_param(
        "stock simulation completes with the expected {engine:UserSimEngine} engine",
        then_sim_completes_with_expected_engine,
    );
    reg.then(
        "configured stock simulation reports zero critical diagnostics",
        then_configured_sim_reports_zero_critical,
    );
    reg.then_template(
        "stock simulation executed on the {backend:UserSimBackend} compute backend at {tier:SimResolutionTier} resolution",
        then_sim_executed_on_backend_at_resolution,
    );
    reg.then(
        "stock simulation reports positive material removal and zero critical errors",
        then_sim_reports_positive_removal_and_zero_critical,
    );
    reg.then_template(
        "stock simulation recorded exactly {count:usize} simulation pass",
        then_sim_recorded_exact_pass_count,
    );
    reg.then(
        "every enabled operation in the setup has a generated toolpath with positive cutting distance",
        then_every_enabled_op_has_positive_cutting_distance,
    );
    reg.then(
        "the toolpath generation precondition matches direct toolpath generation counts and bounds",
        then_precondition_matches_direct_generation,
    );
    reg.then(
        "toolpath generation completes with zero generated toolpaths",
        then_generation_zero_generated_toolpaths,
    );
    reg.then(
        "toolpath generation reports zero execution errors",
        then_generation_zero_execution_errors,
    );
    reg.then_param(
        "the simulation configuration command is rejected with error code {fault:InvalidSimConfigFault}",
        then_sim_config_rejected_with_code,
    );
}

/// Classifies a real `chip-sim` / CLI / GUI / MCP simulation-configuration error message into
/// its canonical structured error code.
#[must_use]
pub fn classify_sim_config_error(msg: &str) -> String {
    let low = msg.to_ascii_lowercase();
    if low.contains("unknown simulation engine") || low.contains("unknown-simulation-engine") {
        "unknown-simulation-engine".to_string()
    } else if low.contains("unknown simulation backend")
        || low.contains("unknown-compute-backend")
        || (low.contains("backend") && low.contains("unknown"))
    {
        "unknown-compute-backend".to_string()
    } else if low.contains("unknown simulation resolution")
        || low.contains("unknown-resolution-tier")
        || (low.contains("resolution") && low.contains("unknown"))
    {
        "unknown-resolution-tier".to_string()
    } else {
        "unexpected-sim-config-error".to_string()
    }
}

fn given_stock_sim_routing_project_with_defaults(
    world: &mut BddWorld,
    kind: SimRoutingSetupKind,
) -> Result<(), StepError> {
    match kind {
        SimRoutingSetupKind::ThreeAxis25d => {
            attach_model_archetype(world, ModelArchetype::PocketedPlate)?;
            let _ = add_contextual_setup(
                world,
                SetupKind::ThreeAxis.to_context(),
                StockPreset::ExactModelBox.to_context(),
                Some(SetupTag::Primary),
            )?;
            let _ = append_configured_operation(
                world,
                CamOpKind::Pocket2D,
                Some(CutterClass::FlatEndmill),
            )?;
        }
        SimRoutingSetupKind::ThreeDVolumetric => {
            attach_model_archetype(world, ModelArchetype::SlopedOverhangingWall)?;
            let _ = add_contextual_setup(
                world,
                SetupKind::ThreeAxis.to_context(),
                StockPreset::ExactModelBox.to_context(),
                Some(SetupTag::Primary),
            )?;
            let _ = append_configured_operation(
                world,
                CamOpKind::Undercut3D,
                Some(CutterClass::Lollipop),
            )?;
        }
        SimRoutingSetupKind::FourthAxisRotary => {
            attach_model_archetype(world, ModelArchetype::LobedRotaryShaft)?;
            let _ = add_contextual_setup(
                world,
                SetupKind::FourAxisRotary.to_context(),
                StockPreset::Cylindrical.to_context(),
                Some(SetupTag::CylindricalStock),
            )?;
            let _ = append_configured_operation(
                world,
                CamOpKind::Rotary2Linear,
                Some(CutterClass::BallNose),
            )?;
        }
    }
    // Leave user simulation config and sim plan completely at defaults so each driver resolves
    // the engine automatically from setup & operation semantics.
    world.cursor.sim_config = Default::default();
    world.cursor.sim_plan.preferred_engine = None;
    world.cursor.sim_plan.preferred_resolution = None;
    Ok(())
}

fn given_every_operation_in_setup_suppressed(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_count = require_state!(
        world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.operations.len()),
        "setup #{setup_idx}"
    );
    for op_idx in 0..op_count {
        world.execute_project_command(ProjectCommand::SetOperationSuppressed {
            setup_idx,
            op_idx,
            suppressed: true,
        })?;
    }
    world.toolpath_cache.clear();
    world.last_generate_outcome = None;
    Ok(())
}

fn collect_setup_toolpath_snapshots(
    world: &mut BddWorld,
    setup_idx: usize,
) -> Result<Vec<ToolpathParitySnapshot>, StepError> {
    let enabled_ops: Vec<(usize, String)> = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| {
            s.operations
                .iter()
                .enumerate()
                .filter(|(_, o)| !o.suppressed)
                .map(|(i, o)| (i, o.id.clone()))
                .collect()
        })
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;

    let mut out = Vec::with_capacity(enabled_ops.len());
    for (op_idx, op_id) in enabled_ops {
        let rep = world
            .query_with_driver(|drv, env| {
                drv.query_toolpath_inspection(env, setup_idx, op_idx, false)
            })?
            .map_err(|e| {
                StepError::Execution(format!("query toolpath inspection op '{op_id}': {e}"))
            })?;
        out.push(ToolpathParitySnapshot {
            op_id,
            segment_count: rep.summary.segment_count,
            cutting_distance_mm: rep.summary.cutting_distance_mm,
            bounds_min_wcs: rep.cutting_bounds_min_wcs,
            bounds_max_wcs: rep.cutting_bounds_max_wcs,
        });
    }
    Ok(out)
}

fn when_inspect_generated_toolpath_summary(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let precondition_snaps = collect_setup_toolpath_snapshots(world, setup_idx)?;
    world.simulation.precondition_toolpath_summaries = precondition_snaps;

    // Clear cache and run direct generation through the identical user driver path to capture
    // direct counts & cutting bounds for read-only parity assertions in `Then`.
    world.toolpath_cache.clear();
    let outcome = crate::steps::common::run_setup_toolpath_generation(world, None, None)?;
    if !outcome.is_ok() {
        return Err(StepError::Execution(format!(
            "direct toolpath generation failed: {:?}",
            outcome.errors
        )));
    }
    let direct_snaps = collect_setup_toolpath_snapshots(world, setup_idx)?;
    world.simulation.direct_toolpath_summaries = direct_snaps;
    Ok(())
}

fn when_apply_invalid_sim_config(
    world: &mut BddWorld,
    fault: InvalidSimConfigFault,
) -> Result<(), StepError> {
    let project = require_state!(world.project_doc().cloned(), "project");
    let setup_idx = world.active_setup_idx;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let extra_files = (!world.model_files.is_empty()).then_some(&world.model_files);
    let outcome = world.driver.apply_invalid_sim_config(
        &project,
        setup_idx,
        model_ref,
        extra_files,
        fault,
    )?;
    world.mark_driver_exercised();
    match outcome {
        Ok(()) => {
            world.simulation.last_config_error = None;
        }
        Err((code, msg)) => {
            world.record_observation("sim_config_error_code", code.clone());
            world.simulation.last_config_error = Some((code, msg));
        }
    }
    Ok(())
}

fn query_active_sim_metrics(world: &mut BddWorld) -> Result<SimulationMetricsReport, StepError> {
    let setup_idx = world.active_setup_idx;
    world
        .query_with_driver(|drv, env| {
            drv.query_simulation_metrics(env, Some(setup_idx), false, false)
        })?
        .map_err(|e| StepError::Assertion(format!("query simulation metrics failed: {e}")))
}

// ── Exported Pure `Then` Verifiers (backed by deterministic negative unit tests) ────────────────

/// Verifies that the observed stock simulation metrics ran on the expected user simulation engine
/// (`top-down-25d` -> `heightfield`, `volumetric-3d` -> `tri_dexel`, `rotary-4-axis` -> `cylindrical`).
pub fn verify_expected_sim_engine(
    metrics: &SimulationMetricsReport,
    expected: UserSimEngine,
) -> Result<(), StepError> {
    let expected_stock_kind = match expected {
        UserSimEngine::TopDown25d => "heightfield",
        UserSimEngine::Volumetric3d => "tri_dexel",
        UserSimEngine::Rotary4Axis => "cylindrical",
    };
    ensure_step!(
        metrics.stock_kind == expected_stock_kind,
        "expected stock simulation engine `{expected:?}` (stock_kind `{expected_stock_kind}`), got `{}`",
        metrics.stock_kind
    );
    Ok(())
}

/// Verifies remaining-stock volume, removed volume, and surface deviation metrology are finite.
#[cfg(test)]
pub fn verify_finite_sim_metrology(metrics: &SimulationMetricsReport) -> Result<(), StepError> {
    ensure_step!(
        metrics.remaining_stock_volume_mm3.is_finite() && metrics.remaining_stock_volume_mm3 >= 0.0,
        "remaining_stock_volume_mm3 must be finite and >= 0, got {}",
        metrics.remaining_stock_volume_mm3
    );
    ensure_step!(
        metrics.removed_volume_mm3.is_finite() && metrics.removed_volume_mm3 >= 0.0,
        "removed_volume_mm3 must be finite and >= 0, got {}",
        metrics.removed_volume_mm3
    );
    let err = require_step!(
        metrics.error_report.as_ref(),
        "simulation metrics missing surface deviation error_report"
    );
    ensure_step!(
        err.max_gouge_mm.is_finite() && err.max_excess_mm.is_finite(),
        "non-finite surface deviation metrology: max_gouge_mm={}, max_excess_mm={}",
        err.max_gouge_mm,
        err.max_excess_mm
    );
    Ok(())
}

/// Verifies that configured stock simulation reported zero critical diagnostics.
pub fn verify_configured_sim_zero_critical(
    metrics: &SimulationMetricsReport,
) -> Result<(), StepError> {
    ensure_step!(
        metrics.critical_error_count == 0,
        "expected 0 critical diagnostics, got {}",
        metrics.critical_error_count
    );
    Ok(())
}

/// Verifies that stock simulation executed on `expected_backend` at `expected_tier` resolution.
pub fn verify_sim_backend_and_resolution(
    metrics: &SimulationMetricsReport,
    recorded_tier: Option<SimResolutionTier>,
    expected_backend: UserSimBackend,
    expected_tier: SimResolutionTier,
) -> Result<(), StepError> {
    match expected_backend {
        UserSimBackend::Cpu => {
            ensure_step!(
                !metrics.backend.is_gpu,
                "expected CPU compute backend, got GPU backend `{}`",
                metrics.backend.backend_api
            );
        }
        UserSimBackend::Gpu => {
            ensure_step!(
                metrics.backend.is_gpu,
                "expected GPU compute backend, got CPU backend `{}`",
                metrics.backend.backend_api
            );
        }
        UserSimBackend::Auto => {
            ensure_step!(
                !metrics.backend.backend_api.trim().is_empty(),
                "simulation backend label was empty"
            );
        }
    }
    ensure_step!(
        recorded_tier == Some(expected_tier),
        "expected simulation resolution tier `{expected_tier:?}`, got `{recorded_tier:?}`"
    );
    Ok(())
}

/// Verifies positive material removal (`> 0.0 mm^3`) and zero critical errors.
pub fn verify_positive_removal_and_zero_critical(
    metrics: &SimulationMetricsReport,
) -> Result<(), StepError> {
    ensure_step!(
        metrics.removed_volume_mm3.is_finite() && metrics.removed_volume_mm3 > 0.0,
        "expected positive removed material volume > 0 mm^3, got {}",
        metrics.removed_volume_mm3
    );
    verify_configured_sim_zero_critical(metrics)
}

/// Verifies the recorded number of simulation passes matches `expected` exactly.
pub fn verify_recorded_sim_pass_count(actual: usize, expected: usize) -> Result<(), StepError> {
    ensure_step!(
        actual == expected,
        "expected exactly {expected} recorded simulation pass(es), got {actual}"
    );
    Ok(())
}

/// Verifies every enabled operation in `expected_enabled_op_ids` has a generated toolpath with
/// positive segment count and positive cutting distance.
pub fn verify_all_enabled_ops_positive_cutting_distance(
    expected_enabled_op_ids: &[String],
    summaries: &[ToolpathParitySnapshot],
) -> Result<(), StepError> {
    ensure_step!(
        !expected_enabled_op_ids.is_empty(),
        "expected at least one enabled operation in setup"
    );
    ensure_step!(
        summaries.len() == expected_enabled_op_ids.len(),
        "expected {} generated toolpath summaries for enabled operations, got {}",
        expected_enabled_op_ids.len(),
        summaries.len()
    );
    for op_id in expected_enabled_op_ids {
        let snap = require_step!(
            summaries.iter().find(|s| &s.op_id == op_id),
            "enabled operation '{op_id}' missing generated toolpath summary"
        );
        ensure_step!(
            snap.segment_count != 0
                && snap.cutting_distance_mm.is_finite()
                && snap.cutting_distance_mm > 0.0,
            "enabled operation '{op_id}' has non-positive toolpath output (segments={}, cut_dist={:.3} mm)",
            snap.segment_count,
            snap.cutting_distance_mm
        );
    }
    Ok(())
}

/// Verifies precondition-generated toolpath counts, cutting distances, and WCS cutting bounds
/// match direct toolpath generation.
pub fn verify_precondition_matches_direct_generation(
    pre: &[ToolpathParitySnapshot],
    direct: &[ToolpathParitySnapshot],
) -> Result<(), StepError> {
    ensure_step!(
        !pre.is_empty() && pre.len() == direct.len(),
        "precondition vs direct toolpath count mismatch: pre={}, direct={}",
        pre.len(),
        direct.len()
    );
    for (a, b) in pre.iter().zip(direct.iter()) {
        ensure_step!(
            a.op_id == b.op_id,
            "operation ID mismatch between precondition ('{}') and direct ('{}')",
            a.op_id,
            b.op_id
        );
        ensure_step!(
            a.segment_count == b.segment_count,
            "op '{}' segment_count mismatch: precondition={} vs direct={}",
            a.op_id,
            a.segment_count,
            b.segment_count
        );
        ensure_approx_eq!(
            a.cutting_distance_mm,
            b.cutting_distance_mm,
            1e-3,
            "op '{}' cutting_distance_mm mismatch: precondition={:.4} vs direct={:.4}",
            a.op_id,
            a.cutting_distance_mm,
            b.cutting_distance_mm
        );
        for axis in 0..3 {
            ensure_step!(
                (a.bounds_min_wcs[axis] - b.bounds_min_wcs[axis]).abs() <= 1e-3
                    && (a.bounds_max_wcs[axis] - b.bounds_max_wcs[axis]).abs() <= 1e-3,
                "op '{}' cutting bounds mismatch on axis {axis}: pre=[{:.4}, {:.4}] vs direct=[{:.4}, {:.4}]",
                a.op_id,
                a.bounds_min_wcs[axis],
                a.bounds_max_wcs[axis],
                b.bounds_min_wcs[axis],
                b.bounds_max_wcs[axis]
            );
        }
    }
    Ok(())
}

/// Verifies toolpath generation completed with zero generated toolpaths.
pub fn verify_zero_generated_toolpaths(
    summary: Option<&DriverGenerateSummary>,
) -> Result<(), StepError> {
    let summary = require_state!(summary, "last_generate_outcome");
    ensure_step!(
        summary.generated_count == 0,
        "expected 0 generated toolpaths, got {}",
        summary.generated_count
    );
    Ok(())
}

/// Verifies toolpath generation completed with zero execution errors.
pub fn verify_zero_generation_errors(
    summary: Option<&DriverGenerateSummary>,
) -> Result<(), StepError> {
    let summary = require_state!(summary, "last_generate_outcome");
    ensure_step!(
        summary.error_count == 0,
        "expected 0 generation execution errors, got {}",
        summary.error_count
    );
    Ok(())
}

/// Verifies that an invalid simulation configuration was rejected with `expected`'s exact code
/// and a non-empty diagnostic message.
pub fn verify_sim_config_rejected(
    observed: Option<&(String, String)>,
    expected: InvalidSimConfigFault,
) -> Result<(), StepError> {
    let Some((code, msg)) = observed else {
        return Err(StepError::Assertion(format!(
            "invalid simulation configuration `{}` was not rejected",
            expected.as_code()
        )));
    };
    ensure_step!(
        code == expected.as_code(),
        "expected rejection error code `{}`, got `{code}` (message: {msg})",
        expected.as_code()
    );
    ensure_step!(
        !msg.trim().is_empty(),
        "rejection for `{}` had an empty diagnostic message",
        expected.as_code()
    );
    Ok(())
}

// ── Step Handlers ────────────────────────────────────────────────────────────────────────────────

fn then_sim_completes_with_expected_engine(
    world: &mut BddWorld,
    engine: UserSimEngine,
) -> Result<(), StepError> {
    let metrics = query_active_sim_metrics(world)?;
    world.record_observation("sim_stock_kind", metrics.stock_kind.clone());
    verify_expected_sim_engine(&metrics, engine)
}

fn then_configured_sim_reports_zero_critical(world: &mut BddWorld) -> Result<(), StepError> {
    let metrics = query_active_sim_metrics(world)?;
    verify_configured_sim_zero_critical(&metrics)
}

fn then_sim_executed_on_backend_at_resolution(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected_backend: UserSimBackend = args.param("backend")?;
    let expected_tier: SimResolutionTier = args.param("tier")?;
    let metrics = query_active_sim_metrics(world)?;
    world.record_observation("sim_backend", metrics.backend.backend_api.clone());
    verify_sim_backend_and_resolution(
        &metrics,
        world.simulation.last_sim_resolution_tier,
        expected_backend,
        expected_tier,
    )
}

fn then_sim_reports_positive_removal_and_zero_critical(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let metrics = query_active_sim_metrics(world)?;
    verify_positive_removal_and_zero_critical(&metrics)
}

fn then_sim_recorded_exact_pass_count(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let expected: usize = args.usize("count")?;
    verify_recorded_sim_pass_count(world.simulation.last_sim_pass_count, expected)
}

fn then_every_enabled_op_has_positive_cutting_distance(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let enabled_op_ids: Vec<String> = world
        .project_doc()
        .and_then(|p| p.setups.get(setup_idx))
        .map(|s| {
            s.operations
                .iter()
                .filter(|o| !o.suppressed)
                .map(|o| o.id.clone())
                .collect()
        })
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
    verify_all_enabled_ops_positive_cutting_distance(
        &enabled_op_ids,
        &world.simulation.precondition_toolpath_summaries,
    )
}

fn then_precondition_matches_direct_generation(world: &mut BddWorld) -> Result<(), StepError> {
    verify_precondition_matches_direct_generation(
        &world.simulation.precondition_toolpath_summaries,
        &world.simulation.direct_toolpath_summaries,
    )
}

fn then_generation_zero_generated_toolpaths(world: &mut BddWorld) -> Result<(), StepError> {
    verify_zero_generated_toolpaths(world.last_generate_outcome.as_ref())
}

fn then_generation_zero_execution_errors(world: &mut BddWorld) -> Result<(), StepError> {
    verify_zero_generation_errors(world.last_generate_outcome.as_ref())
}

fn then_sim_config_rejected_with_code(
    world: &mut BddWorld,
    fault: InvalidSimConfigFault,
) -> Result<(), StepError> {
    verify_sim_config_rejected(world.simulation.last_config_error.as_ref(), fault)
}
