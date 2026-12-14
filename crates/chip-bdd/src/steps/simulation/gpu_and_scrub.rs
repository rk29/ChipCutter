//! Milestone `p44-m4` GPU parity, timeline checkpoint scrubbing, wide-shank collision, and
//! heightmap undercut advisory BDD steps (`behavior/simulation/gpu_parity_and_timeline_scrub.feature`).

use chip_project::ToolpathCache;
use chip_sim::{
    SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution, SimSeverity,
    SimVerificationConfig,
};

use crate::{
    builders::tools::custom_flat_endmill_with_preset,
    driver::{
        DriverGenerateRequest, DriverSimResult, DriverSimSetupRequest, DriverTimelineScrubReport,
    },
    registry::{StepError, StepRegistry},
    steps::params::TimelineScrubPoint,
    world::BddWorld,
};

/// State for `behavior/simulation/gpu_parity_and_timeline_scrub.feature`.
#[derive(Debug, Default)]
pub struct GpuScrubP44State {
    // Scenario 4.1: GPU vs CPU volumetric 3D & 4th-axis rotary parity
    pub cpu_volumetric_sim: Option<DriverSimResult>,
    pub gpu_volumetric_sim: Option<DriverSimResult>,
    pub cpu_rotary_sim: Option<DriverSimResult>,
    pub gpu_rotary_sim: Option<DriverSimResult>,

    // Scenario 4.2: Multi-operation timeline checkpoint scrubbing
    pub requested_scrub_points: Vec<TimelineScrubPoint>,
    pub scrub_report: Option<DriverTimelineScrubReport>,

    // Scenario 4.3: Preserved top-down Heightmap result alongside volumetric 3D result
    pub last_heightmap_setup_sim: Option<DriverSimResult>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "GPU-accelerated volumetric and 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance",
        then_gpu_volumetric_and_rotary_match_cpu_parity,
    );
    reg.when_param(
        "I scrub the simulation timeline to {point:TimelineScrubPoint}",
        when_scrub_simulation_timeline,
    );
    reg.then(
        "scrubbing the simulation timeline restores intermediate and crash checkpoints accurately with monotonically decreasing remaining stock volume",
        then_timeline_scrub_restores_checkpoints_monotonically,
    );
    reg.then(
        "setup stock simulation warns that the undercut feature requires full 3D volumetric stock simulation",
        then_setup_sim_warns_undercut_requires_volumetric,
    );
}

// ── Scenario 4.1: GPU vs CPU volumetric 3D & 4th-axis rotary parity ──────────────────────────────

pub(super) fn when_run_gpu_volumetric_3d_sim(world: &mut BddWorld) -> Result<(), StepError> {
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

    // Setup 0 is the 3-axis volumetric setup.
    let setup_idx = project
        .setups
        .iter()
        .position(|s| !s.rotary.is_enabled())
        .unwrap_or(0);

    let mut cpu_req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    cpu_req.backend_choice = SimComputeBackendChoice::Cpu;
    let cpu_sim = world.driver.simulate_setup(cpu_req)?;

    let mut gpu_req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    gpu_req.backend_choice = SimComputeBackendChoice::Gpu;
    let gpu_sim = world.driver.simulate_setup(gpu_req)?;
    world.mark_driver_exercised();

    world.driver_sim_results = vec![gpu_sim.clone_summary()];
    world.simulation.p44_m4.cpu_volumetric_sim = Some(cpu_sim);
    world.simulation.p44_m4.gpu_volumetric_sim = Some(gpu_sim);
    Ok(())
}

pub(super) fn when_run_gpu_rotary_4_axis_sim(world: &mut BddWorld) -> Result<(), StepError> {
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

    // Find the 4-axis rotary setup (Setup 1 in S4.1).
    let setup_idx = project
        .setups
        .iter()
        .position(|s| s.rotary.is_enabled())
        .ok_or_else(|| StepError::MissingState("4-axis rotary setup".to_string()))?;

    let mut cpu_req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    cpu_req.backend_choice = SimComputeBackendChoice::Cpu;
    let cpu_sim = world.driver.simulate_setup(cpu_req)?;

    let mut gpu_req = DriverSimSetupRequest::new(
        project,
        setup_idx,
        cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    gpu_req.backend_choice = SimComputeBackendChoice::Gpu;
    let gpu_sim = world.driver.simulate_setup(gpu_req)?;
    world.mark_driver_exercised();

    world.driver_sim_results.push(gpu_sim.clone_summary());
    world.simulation.p44_m4.cpu_rotary_sim = Some(cpu_sim);
    world.simulation.p44_m4.gpu_rotary_sim = Some(gpu_sim);
    Ok(())
}

/// Verifies GPU simulation actually executed on the GPU compute backend and matches CPU remaining
/// volume, removed volume, and critical diagnostic counts within tight geometric parity tolerance.
pub fn verify_gpu_cpu_sim_parity(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
    label: &str,
) -> Result<(), StepError> {
    if !gpu.backend_is_gpu {
        return Err(StepError::Assertion(format!(
            "{label}: expected GPU compute backend (backend_is_gpu=true), but simulation fell back to CPU"
        )));
    }
    if !cpu.remaining_stock_volume_mm3.is_finite() || !gpu.remaining_stock_volume_mm3.is_finite() {
        return Err(StepError::Assertion(format!(
            "{label}: non-finite remaining stock volume (cpu={}, gpu={})",
            cpu.remaining_stock_volume_mm3, gpu.remaining_stock_volume_mm3
        )));
    }
    let rem_tol = (cpu.remaining_stock_volume_mm3.abs() * 0.03).max(150.0);
    let rem_diff = (cpu.remaining_stock_volume_mm3 - gpu.remaining_stock_volume_mm3).abs();
    if rem_diff > rem_tol {
        return Err(StepError::Assertion(format!(
            "{label}: GPU remaining stock volume ({:.2} mm³) diverged from CPU ({:.2} mm³) by {rem_diff:.2} mm³ > tol {rem_tol:.2} mm³",
            gpu.remaining_stock_volume_mm3, cpu.remaining_stock_volume_mm3
        )));
    }
    let rmv_tol = (cpu.removed_volume_mm3.abs() * 0.05).max(150.0);
    let rmv_diff = (cpu.removed_volume_mm3 - gpu.removed_volume_mm3).abs();
    if rmv_diff > rmv_tol {
        return Err(StepError::Assertion(format!(
            "{label}: GPU removed volume ({:.2} mm³) diverged from CPU ({:.2} mm³) by {rmv_diff:.2} mm³ > tol {rmv_tol:.2} mm³",
            gpu.removed_volume_mm3, cpu.removed_volume_mm3
        )));
    }
    if cpu.critical_error_count != gpu.critical_error_count {
        return Err(StepError::Assertion(format!(
            "{label}: GPU critical error count ({}) differs from CPU ({})",
            gpu.critical_error_count, cpu.critical_error_count
        )));
    }
    Ok(())
}

fn then_gpu_volumetric_and_rotary_match_cpu_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.simulation.p44_m4;
    let cpu_vol = st
        .cpu_volumetric_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cpu_volumetric_sim".to_string()))?;
    let gpu_vol = st
        .gpu_volumetric_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("gpu_volumetric_sim".to_string()))?;
    verify_gpu_cpu_sim_parity(cpu_vol, gpu_vol, "volumetric-3d")?;

    let cpu_rot = st
        .cpu_rotary_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cpu_rotary_sim".to_string()))?;
    let gpu_rot = st
        .gpu_rotary_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("gpu_rotary_sim".to_string()))?;
    verify_gpu_cpu_sim_parity(cpu_rot, gpu_rot, "rotary-4-axis")?;
    Ok(())
}

// ── Scenario 4.2: Multi-operation timeline scrubbing & checkpoint restore ────────────────────────

fn when_scrub_simulation_timeline(
    world: &mut BddWorld,
    point: TimelineScrubPoint,
) -> Result<(), StepError> {
    world.simulation.p44_m4.requested_scrub_points.push(point);

    // Execute the full multi-checkpoint scrub once the crash-timestamp point is requested.
    if point != TimelineScrubPoint::CrashTimestamp {
        return Ok(());
    }

    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?
        .clone();
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?
        .clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let setup_idx = world.active_setup_idx;

    // Build a deterministic crash variant of the same multi-op project where the pocket tool has a
    // very short stickout (3.0 mm) so the tool holder collides with the stock during pocket roughing
    // across all 4 drivers, producing a real critical crash timestamp in the timeline.
    let mut crash_proj = project.clone();
    let crash_tool = custom_flat_endmill_with_preset("p44_crash_holder", 99, 6.0, 2.5, 3.0);
    let crash_tool_id = crash_tool.id.clone();
    crash_proj.ensure_tool_embedded(&crash_tool);
    if let Some(setup) = crash_proj.setups.get_mut(setup_idx)
        && let Some(pocket_op) = setup.operations.last_mut()
    {
        pocket_op.tool_id = Some(crash_tool_id);
        pocket_op.mark_dirty();
    }
    let mut crash_cache = ToolpathCache::new(16);
    let crash_gen = world.driver.generate_project(DriverGenerateRequest {
        project: &mut crash_proj,
        cad_doc: &cad_doc,
        cad_revision: world.cad_revision,
        cache: &mut crash_cache,
        model_bytes: model_ref,
        extra_model_files: None,
        setup_filter: None,
        op_filter: None,
    })?;
    if !crash_gen.is_ok() {
        return Err(StepError::Execution(format!(
            "crash timeline variant failed generation: {:?}",
            crash_gen.errors
        )));
    }

    let mut primary_req = DriverSimSetupRequest::new(
        &project,
        setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    primary_req.backend_choice = SimComputeBackendChoice::Gpu;

    // Also verify GPU vs CPU Heightmap parity on the multi-op setup directly.
    let mut cpu_hm_req = DriverSimSetupRequest::new(
        &project,
        setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    cpu_hm_req.backend_choice = SimComputeBackendChoice::Cpu;
    let cpu_hm = world.driver.simulate_setup(cpu_hm_req)?;

    let mut gpu_hm_req = DriverSimSetupRequest::new(
        &project,
        setup_idx,
        &cad_doc,
        world.cad_revision,
        &world.toolpath_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    gpu_hm_req.backend_choice = SimComputeBackendChoice::Gpu;
    let gpu_hm = world.driver.simulate_setup(gpu_hm_req)?;
    verify_gpu_cpu_sim_parity(&cpu_hm, &gpu_hm, "heightmap-2.5d")?;

    let crash_req = DriverSimSetupRequest::new(
        &crash_proj,
        setup_idx,
        &cad_doc,
        world.cad_revision,
        &crash_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );

    let report = world.driver.scrub_simulation_timeline(
        primary_req,
        &[("midpoint", 0.5), ("end", 1.0)],
        Some(crash_req),
    )?;
    world.mark_driver_exercised();
    world.simulation.p44_m4.scrub_report = Some(report);
    Ok(())
}

/// Verifies a [`DriverTimelineScrubReport`] has monotonic remaining-stock reduction across
/// `initial >= midpoint >= end` (with strict overall removal `initial > end`) and accurately
/// restores the critical crash checkpoint at `crash_diagnostic.timeline_time_sec`.
pub fn verify_timeline_scrub_monotonic_and_crash(
    report: &DriverTimelineScrubReport,
) -> Result<(), StepError> {
    if report.total_time_sec <= 0.0 || !report.total_time_sec.is_finite() {
        return Err(StepError::Assertion(format!(
            "timeline total_time_sec must be > 0, got {}",
            report.total_time_sec
        )));
    }
    let mid = report
        .samples
        .iter()
        .find(|s| s.label == "midpoint")
        .ok_or_else(|| StepError::Assertion("missing midpoint scrub sample".to_string()))?;
    let end = report
        .samples
        .iter()
        .find(|s| s.label == "end")
        .ok_or_else(|| StepError::Assertion("missing end scrub sample".to_string()))?;

    let tol_mm3 = 5.0;
    if mid.remaining_volume_mm3 > report.initial_volume_mm3 + tol_mm3 {
        return Err(StepError::Assertion(format!(
            "non-monotonic timeline scrub: midpoint volume ({:.2} mm³) > initial ({:.2} mm³)",
            mid.remaining_volume_mm3, report.initial_volume_mm3
        )));
    }
    if end.remaining_volume_mm3 > mid.remaining_volume_mm3 + tol_mm3 {
        return Err(StepError::Assertion(format!(
            "non-monotonic timeline scrub: end volume ({:.2} mm³) > midpoint ({:.2} mm³)",
            end.remaining_volume_mm3, mid.remaining_volume_mm3
        )));
    }
    if report.initial_volume_mm3 - end.remaining_volume_mm3 <= 10.0 {
        return Err(StepError::Assertion(format!(
            "expected material removal across multi-op timeline, got initial={:.2} mm³ -> end={:.2} mm³",
            report.initial_volume_mm3, end.remaining_volume_mm3
        )));
    }
    if (end.remaining_volume_mm3 - report.final_volume_mm3).abs() > 25.0 {
        return Err(StepError::Assertion(format!(
            "scrubbing to end ({:.2} mm³) did not match final stock volume ({:.2} mm³)",
            end.remaining_volume_mm3, report.final_volume_mm3
        )));
    }

    let crash_diag = report.crash_diagnostic.as_ref().ok_or_else(|| {
        StepError::Assertion(
            "crash-timestamp timeline scrub found zero crash diagnostics".to_string(),
        )
    })?;
    if crash_diag.severity != SimSeverity::CriticalError {
        return Err(StepError::Assertion(format!(
            "expected CriticalError diagnostic at crash-timestamp, got {:?} ({:?})",
            crash_diag.severity, crash_diag.kind
        )));
    }
    let crash_sample = report.crash_sample.as_ref().ok_or_else(|| {
        StepError::Assertion("missing crash_sample checkpoint restore".to_string())
    })?;
    if (crash_sample.time_sec - crash_diag.timeline_time_sec).abs() > 0.25 {
        return Err(StepError::Assertion(format!(
            "crash scrub sample time ({:.3} s) differs from diagnostic timestamp ({:.3} s)",
            crash_sample.time_sec, crash_diag.timeline_time_sec
        )));
    }
    if crash_sample.remaining_volume_mm3 > report.initial_volume_mm3 + tol_mm3 {
        return Err(StepError::Assertion(format!(
            "crash checkpoint volume ({:.2} mm³) exceeds initial stock volume ({:.2} mm³)",
            crash_sample.remaining_volume_mm3, report.initial_volume_mm3
        )));
    }
    Ok(())
}

fn then_timeline_scrub_restores_checkpoints_monotonically(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .simulation
        .p44_m4
        .scrub_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("scrub_report".to_string()))?;
    verify_timeline_scrub_monotonic_and_crash(report)
}

// ── Scenario 4.3: Wide-shank critical collision + Heightmap undercut warning ─────────────────────

/// Verifies `sim` contains at least one `CriticalError` `FluteLengthExceeded` (wide-shank collision).
pub fn verify_critical_shank_collision(sim: &DriverSimResult) -> Result<(), StepError> {
    let found = sim.diagnostics.iter().any(|d| {
        d.severity == SimSeverity::CriticalError && d.kind == SimIssueKind::FluteLengthExceeded
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected CriticalError FluteLengthExceeded (wide-shank collision), got diagnostics: {:?}",
            sim.diagnostics
                .iter()
                .map(|d| (d.severity, d.kind, d.message.as_str()))
                .collect::<Vec<_>>()
        )));
    }
    Ok(())
}

/// Verifies `sim` contains at least one `Warning` `HeightmapUndercutAdvisory`.
pub fn verify_heightmap_undercut_warning(sim: &DriverSimResult) -> Result<(), StepError> {
    let found = sim.diagnostics.iter().any(|d| {
        d.severity == SimSeverity::Warning && d.kind == SimIssueKind::HeightmapUndercutAdvisory
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Warning HeightmapUndercutAdvisory from setup Heightmap sim, got diagnostics: {:?}",
            sim.diagnostics
                .iter()
                .map(|d| (d.severity, d.kind, d.message.as_str()))
                .collect::<Vec<_>>()
        )));
    }
    Ok(())
}

pub(super) fn then_volumetric_reports_critical_shank_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    verify_critical_shank_collision(sim)
}

fn then_setup_sim_warns_undercut_requires_volumetric(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = world
        .simulation
        .p44_m4
        .last_heightmap_setup_sim
        .as_ref()
        .or_else(|| world.driver_sim_results.first())
        .ok_or_else(|| StepError::MissingState("last_heightmap_setup_sim".to_string()))?;
    verify_heightmap_undercut_warning(sim)
}
