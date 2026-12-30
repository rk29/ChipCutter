//! Milestone `p44-m4` GPU parity, timeline checkpoint scrubbing, wide-shank collision, and
//! heightmap undercut advisory BDD steps (`behavior/simulation/gpu_parity_and_timeline_scrub.feature`).

use chip_cad::SurfaceKind;
use chip_cam::{
    ChamferSourceMode, ChamferTraceMode, ChamferTraceParams, Deburr3DParams, DovetailMode,
    DovetailParams, GeometrySelectionItem, HeightReference, HeightSpec, Operation, OperationKind,
    StrategyParams, ThreadCutDirection, ThreadFormKind, ThreadHandedness, ThreadMillParams,
    UndercutEntryMode, VCarveParams,
};
use chip_math::{DVec2, ParamLength, approx_eq};
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};
use chip_sketch::{SketchAnchor, SketchEntity, SketchEntityEntry, SketchLayer, SketchPlaneRef};

use crate::{
    builders::{
        geometry::open_polyline,
        world_context::{ContextCutterClass, resolve_or_embed_cutter},
    },
    driver::{DriverSimResult, DriverSimSetupRequest, DriverTimelineScrubReport},
    registry::{StepError, StepRegistry},
    steps::{
        common::{make_rect_sketch, sketch_layer_all},
        params::{ShapedCutterProfile, SimResolutionTier, TimelineScrubPoint},
        simulation::volumetric_and_collision::verify_diagnostics_contain,
    },
    world::BddWorld,
};

/// State for `behavior/simulation/gpu_parity_and_timeline_scrub.feature` and
/// `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature`.
#[derive(Debug, Clone, Default)]
pub struct GpuScrubP44State {
    // GPU vs CPU volumetric 3D & 4th-axis rotary parity
    pub cpu_volumetric_sim: Option<DriverSimResult>,
    pub gpu_volumetric_sim: Option<DriverSimResult>,
    pub cpu_rotary_sim: Option<DriverSimResult>,
    pub gpu_rotary_sim: Option<DriverSimResult>,

    // Multi-operation timeline checkpoint scrubbing
    pub requested_scrub_points: Vec<TimelineScrubPoint>,
    /// `(point, time_sec, remaining_volume_mm3)` recorded immediately on each scrub invocation.
    pub scrub_invocations: Vec<(TimelineScrubPoint, f64, f64)>,
    pub scrub_report: Option<DriverTimelineScrubReport>,

    // Preserved top-down Heightmap result alongside volumetric 3D result
    pub last_heightmap_setup_sim: Option<DriverSimResult>,

    // p45-m4: GPU top-down 2.5D heightfield, shaped cutters, and resolution tiers
    pub gpu_heightfield_sim: Option<DriverSimResult>,
    pub shaped_cutters_active: bool,
    pub resolution_tier_sims: Vec<(SimResolution, DriverSimResult)>,
}

impl GpuScrubP44State {
    pub(super) fn record_sim_parity_observation(
        &mut self,
        summary: &DriverSimResult,
        is_baseline: bool,
        effective_resolution: Option<SimResolution>,
    ) {
        if !is_baseline && summary.backend_is_gpu {
            match summary.stock_kind.as_str() {
                "tri_dexel" => self.gpu_volumetric_sim = Some(summary.clone_summary()),
                "cylindrical" => self.gpu_rotary_sim = Some(summary.clone_summary()),
                _ => self.gpu_heightfield_sim = Some(summary.clone_summary()),
            }
        } else {
            match summary.stock_kind.as_str() {
                "tri_dexel" => self.cpu_volumetric_sim = Some(summary.clone_summary()),
                "cylindrical" => self.cpu_rotary_sim = Some(summary.clone_summary()),
                _ => self.last_heightmap_setup_sim = Some(summary.clone_summary()),
            }
        }
        if !is_baseline && let Some(res) = effective_resolution {
            self.resolution_tier_sims
                .push((res, summary.clone_summary()));
        }
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "GPU-accelerated volumetric 3D stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance",
        then_gpu_volumetric_matches_cpu_parity,
    );
    reg.then(
        "GPU-accelerated 4th-axis rotary stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance",
        then_gpu_rotary_matches_cpu_parity,
    );
    reg.when_param(
        "I scrub the simulation timeline to {point:TimelineScrubPoint}",
        when_scrub_simulation_timeline,
    );
    reg.then_param(
        "scrubbing the simulation timeline to {point:TimelineScrubPoint} restores the expected monotonic stock checkpoint",
        then_single_timeline_scrub_point_verified,
    );
    reg.then(
        "setup stock simulation warns that the undercut feature requires full 3D volumetric stock simulation",
        then_setup_sim_warns_undercut_requires_volumetric,
    );

    // GPU 2.5D heightfield parity, per-cutter GPU volumetric parity, single resolution tier
    reg.given_param(
        "a shaped-cutter operation using the {cutter:ShapedCutterProfile} profile",
        given_single_shaped_cutter_operation,
    );
    reg.then(
        "GPU-accelerated top-down 2.5D stock simulation matches standard remaining-stock volume and removed volume within tolerance",
        then_gpu_heightfield_25d_matches_cpu_parity,
    );
    reg.then_param(
        "GPU-accelerated volumetric stock simulation matches standard remaining-stock metrology within tolerance for the {cutter:ShapedCutterProfile} cutter",
        then_gpu_volumetric_matches_cpu_for_single_shaped_cutter,
    );
    reg.then_param(
        "volumetric stock simulation at {tier:SimResolutionTier} resolution reports positive material removal and zero critical errors",
        then_single_resolution_tier_verified,
    );
}

// ── GPU vs CPU volumetric 3D & 4th-axis rotary parity ──────────────────────────────

/// Verifies GPU simulation actually executed on the GPU compute backend and matches CPU remaining
/// volume, removed volume, and critical diagnostic counts within tight geometric parity tolerance.
pub fn verify_gpu_cpu_sim_parity(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
    label: &str,
) -> Result<(), StepError> {
    ensure_step!(
        gpu.backend_is_gpu,
        "{label}: expected GPU compute backend (backend_is_gpu=true), but simulation fell back to CPU"
    );
    ensure_step!(
        cpu.remaining_stock_volume_mm3.is_finite() && gpu.remaining_stock_volume_mm3.is_finite(),
        "{label}: non-finite remaining stock volume (cpu={}, gpu={})",
        cpu.remaining_stock_volume_mm3,
        gpu.remaining_stock_volume_mm3
    );
    let rem_tol = (cpu.remaining_stock_volume_mm3.abs() * 0.03).max(150.0);
    let rem_diff = (cpu.remaining_stock_volume_mm3 - gpu.remaining_stock_volume_mm3).abs();
    ensure_step!(
        rem_diff <= rem_tol,
        "{label}: GPU remaining stock volume ({:.2} mm³) diverged from CPU ({:.2} mm³) by {rem_diff:.2} mm³ > tol {rem_tol:.2} mm³",
        gpu.remaining_stock_volume_mm3,
        cpu.remaining_stock_volume_mm3
    );
    let rmv_tol = (cpu.removed_volume_mm3.abs() * 0.05).max(150.0);
    let rmv_diff = (cpu.removed_volume_mm3 - gpu.removed_volume_mm3).abs();
    ensure_step!(
        rmv_diff <= rmv_tol,
        "{label}: GPU removed volume ({:.2} mm³) diverged from CPU ({:.2} mm³) by {rmv_diff:.2} mm³ > tol {rmv_tol:.2} mm³",
        gpu.removed_volume_mm3,
        cpu.removed_volume_mm3
    );
    ensure_step!(
        cpu.critical_error_count == gpu.critical_error_count,
        "{label}: GPU critical error count ({}) differs from CPU ({})",
        gpu.critical_error_count,
        cpu.critical_error_count
    );
    Ok(())
}

fn then_gpu_volumetric_matches_cpu_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.simulation.p44_m4;
    let cpu_vol = require_state!(st.cpu_volumetric_sim.as_ref(), "cpu_volumetric_sim");
    let gpu_vol = require_state!(st.gpu_volumetric_sim.as_ref(), "gpu_volumetric_sim");
    verify_gpu_cpu_sim_parity(cpu_vol, gpu_vol, "volumetric-3d")
}

fn then_gpu_rotary_matches_cpu_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.simulation.p44_m4;
    let cpu_rot = require_state!(st.cpu_rotary_sim.as_ref(), "cpu_rotary_sim");
    let gpu_rot = require_state!(st.gpu_rotary_sim.as_ref(), "gpu_rotary_sim");
    verify_gpu_cpu_sim_parity(cpu_rot, gpu_rot, "rotary-4-axis")
}

// ── Multi-operation timeline scrubbing & checkpoint restore (H12) ──────────────────

fn when_scrub_simulation_timeline(
    world: &mut BddWorld,
    point: TimelineScrubPoint,
) -> Result<(), StepError> {
    world.simulation.p44_m4.requested_scrub_points.push(point);

    let project = world.require_project()?.clone();
    let cad_doc = require_state!(world.cad_doc.as_ref()).clone();
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let setup_idx = world.active_setup_idx;

    let req = DriverSimSetupRequest::new(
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

    let step_report = match point {
        TimelineScrubPoint::Midpoint => {
            world
                .driver
                .scrub_simulation_timeline(req, &[("midpoint", 0.5)], false)?
        }
        TimelineScrubPoint::End => {
            world
                .driver
                .scrub_simulation_timeline(req, &[("end", 1.0)], false)?
        }
        TimelineScrubPoint::CrashTimestamp => {
            world.driver.scrub_simulation_timeline(req, &[], true)?
        }
    };
    world.mark_driver_exercised();

    // Immediately record and verify the real checkpoint restored by this scrub step (no no-ops).
    let (sample_time_sec, sample_vol_mm3) = match point {
        TimelineScrubPoint::Midpoint | TimelineScrubPoint::End => {
            let expected_label = match point {
                TimelineScrubPoint::Midpoint => "midpoint",
                TimelineScrubPoint::End => "end",
                TimelineScrubPoint::CrashTimestamp => unreachable!(),
            };
            let sample = require_step!(
                step_report
                    .samples
                    .iter()
                    .find(|s| s.label == expected_label),
                "scrub to `{expected_label}` returned no matching checkpoint sample"
            );
            ensure_step!(
                sample.time_sec.is_finite() && sample.remaining_volume_mm3.is_finite(),
                "scrub to `{expected_label}` returned non-finite checkpoint (t={}, vol={})",
                sample.time_sec,
                sample.remaining_volume_mm3
            );
            (sample.time_sec, sample.remaining_volume_mm3)
        }
        TimelineScrubPoint::CrashTimestamp => {
            let sample = require_step!(
                step_report.crash_sample.as_ref(),
                "scrub to `crash-timestamp` returned no crash checkpoint sample"
            );
            (sample.time_sec, sample.remaining_volume_mm3)
        }
    };

    world
        .simulation
        .p44_m4
        .scrub_invocations
        .push((point, sample_time_sec, sample_vol_mm3));

    match world.simulation.p44_m4.scrub_report.as_mut() {
        Some(acc) => {
            acc.samples.extend(step_report.samples);
            if step_report.crash_diagnostic.is_some() {
                acc.crash_diagnostic = step_report.crash_diagnostic;
            }
            if step_report.crash_sample.is_some() {
                acc.crash_sample = step_report.crash_sample;
            }
        }
        None => {
            world.simulation.p44_m4.scrub_report = Some(step_report);
        }
    }
    Ok(())
}

/// Verifies every requested [`TimelineScrubPoint`] was genuinely scrubbed (never a deferred no-op).
pub fn verify_scrub_invocations_recorded(
    requested: &[TimelineScrubPoint],
    invocations: &[(TimelineScrubPoint, f64, f64)],
) -> Result<(), StepError> {
    ensure_step!(
        !requested.is_empty(),
        "expected at least one timeline scrub invocation, got 0"
    );
    ensure_step!(
        invocations.len() == requested.len(),
        "timeline scrub step mismatch: {} point(s) requested ({requested:?}) but only {} actually executed ({invocations:?})",
        requested.len(),
        invocations.len()
    );
    for (idx, (&req_pt, &(inv_pt, t, vol))) in requested.iter().zip(invocations.iter()).enumerate()
    {
        ensure_step!(
            req_pt == inv_pt,
            "scrub invocation #{idx} mismatch: requested {req_pt:?}, executed {inv_pt:?}"
        );
        ensure_step!(
            t.is_finite() && t >= 0.0 && vol.is_finite() && vol >= 0.0,
            "scrub invocation #{idx} ({inv_pt:?}) recorded invalid checkpoint (t={t}, vol={vol})"
        );
    }
    Ok(())
}

/// Verifies a [`DriverTimelineScrubReport`] has monotonic remaining-stock reduction across
/// `initial >= midpoint >= end` (with strict overall removal `initial > end`) and accurately
/// restores the critical crash checkpoint at `crash_diagnostic.timeline_time_sec`.
#[cfg(test)]
pub fn verify_timeline_scrub_monotonic_and_crash(
    report: &DriverTimelineScrubReport,
) -> Result<(), StepError> {
    ensure_step!(
        report.total_time_sec > 0.0 && report.total_time_sec.is_finite(),
        "timeline total_time_sec must be > 0, got {}",
        report.total_time_sec
    );
    let mid = require_step!(
        report.samples.iter().find(|s| s.label == "midpoint"),
        "missing midpoint scrub sample"
    );
    let end = require_step!(
        report.samples.iter().find(|s| s.label == "end"),
        "missing end scrub sample"
    );

    let tol_mm3 = 5.0;
    ensure_step!(
        mid.remaining_volume_mm3 <= report.initial_volume_mm3 + tol_mm3,
        "non-monotonic timeline scrub: midpoint volume ({:.2} mm³) > initial ({:.2} mm³)",
        mid.remaining_volume_mm3,
        report.initial_volume_mm3
    );
    ensure_step!(
        end.remaining_volume_mm3 <= mid.remaining_volume_mm3 + tol_mm3,
        "non-monotonic timeline scrub: end volume ({:.2} mm³) > midpoint ({:.2} mm³)",
        end.remaining_volume_mm3,
        mid.remaining_volume_mm3
    );
    ensure_step!(
        report.initial_volume_mm3 - end.remaining_volume_mm3 > 10.0,
        "expected material removal across multi-op timeline, got initial={:.2} mm³ -> end={:.2} mm³",
        report.initial_volume_mm3,
        end.remaining_volume_mm3
    );
    ensure_approx_eq!(
        end.remaining_volume_mm3,
        report.final_volume_mm3,
        25.0,
        "scrubbing to end ({:.2} mm³) did not match final stock volume ({:.2} mm³)",
        end.remaining_volume_mm3,
        report.final_volume_mm3
    );

    let crash_diag = require_step!(
        report.crash_diagnostic.as_ref(),
        "crash-timestamp timeline scrub found zero crash diagnostics"
    );
    ensure_step!(
        crash_diag.severity == SimSeverity::CriticalError,
        "expected CriticalError diagnostic at crash-timestamp, got {:?} ({:?})",
        crash_diag.severity,
        crash_diag.kind
    );
    let crash_sample = require_step!(
        report.crash_sample.as_ref(),
        "missing crash_sample checkpoint restore"
    );
    ensure_approx_eq!(
        crash_sample.time_sec,
        crash_diag.timeline_time_sec,
        0.25,
        "crash scrub sample time ({:.3} s) differs from diagnostic timestamp ({:.3} s)",
        crash_sample.time_sec,
        crash_diag.timeline_time_sec
    );
    ensure_step!(
        crash_sample.remaining_volume_mm3 <= report.initial_volume_mm3 + tol_mm3,
        "crash checkpoint volume ({:.2} mm³) exceeds initial stock volume ({:.2} mm³)",
        crash_sample.remaining_volume_mm3,
        report.initial_volume_mm3
    );
    Ok(())
}

/// Verifies a single [`TimelineScrubPoint`] checkpoint on `report` is finite, monotonic with
/// respect to initial/final stock volume, and (for `CrashTimestamp`) matches the critical crash.
pub fn verify_single_timeline_scrub_point(
    report: &DriverTimelineScrubReport,
    point: TimelineScrubPoint,
) -> Result<(), StepError> {
    ensure_step!(
        report.total_time_sec > 0.0 && report.total_time_sec.is_finite(),
        "timeline total_time_sec must be > 0, got {}",
        report.total_time_sec
    );
    let tol_mm3 = 5.0;
    match point {
        TimelineScrubPoint::Midpoint => {
            let mid = require_step!(
                report.samples.iter().find(|s| s.label == "midpoint"),
                "missing midpoint scrub sample"
            );
            ensure_step!(
                mid.remaining_volume_mm3 <= report.initial_volume_mm3 + tol_mm3,
                "non-monotonic timeline scrub: midpoint volume ({:.2} mm³) > initial ({:.2} mm³)",
                mid.remaining_volume_mm3,
                report.initial_volume_mm3
            );
            ensure_step!(
                mid.remaining_volume_mm3 + tol_mm3 >= report.final_volume_mm3,
                "non-monotonic timeline scrub: midpoint volume ({:.2} mm³) < final ({:.2} mm³)",
                mid.remaining_volume_mm3,
                report.final_volume_mm3
            );
            ensure_step!(
                report.initial_volume_mm3 - report.final_volume_mm3 > 10.0,
                "expected material removal across multi-op timeline, got initial={:.2} mm³ -> final={:.2} mm³",
                report.initial_volume_mm3,
                report.final_volume_mm3
            );
        }
        TimelineScrubPoint::End => {
            let end = require_step!(
                report.samples.iter().find(|s| s.label == "end"),
                "missing end scrub sample"
            );
            ensure_step!(
                report.initial_volume_mm3 - end.remaining_volume_mm3 > 10.0,
                "expected material removal by timeline end, got initial={:.2} mm³ -> end={:.2} mm³",
                report.initial_volume_mm3,
                end.remaining_volume_mm3
            );
            ensure_approx_eq!(
                end.remaining_volume_mm3,
                report.final_volume_mm3,
                25.0,
                "scrubbing to end ({:.2} mm³) did not match final stock volume ({:.2} mm³)",
                end.remaining_volume_mm3,
                report.final_volume_mm3
            );
        }
        TimelineScrubPoint::CrashTimestamp => {
            let crash_diag = require_step!(
                report.crash_diagnostic.as_ref(),
                "crash-timestamp timeline scrub found zero crash diagnostics"
            );
            ensure_step!(
                crash_diag.severity == SimSeverity::CriticalError,
                "expected CriticalError diagnostic at crash-timestamp, got {:?} ({:?})",
                crash_diag.severity,
                crash_diag.kind
            );
            let crash_sample = require_step!(
                report.crash_sample.as_ref(),
                "missing crash_sample checkpoint restore"
            );
            ensure_approx_eq!(
                crash_sample.time_sec,
                crash_diag.timeline_time_sec,
                0.25,
                "crash scrub sample time ({:.3} s) differs from diagnostic timestamp ({:.3} s)",
                crash_sample.time_sec,
                crash_diag.timeline_time_sec
            );
            ensure_step!(
                crash_sample.remaining_volume_mm3 <= report.initial_volume_mm3 + tol_mm3,
                "crash checkpoint volume ({:.2} mm³) exceeds initial stock volume ({:.2} mm³)",
                crash_sample.remaining_volume_mm3,
                report.initial_volume_mm3
            );
        }
    }
    Ok(())
}

fn then_single_timeline_scrub_point_verified(
    world: &mut BddWorld,
    point: TimelineScrubPoint,
) -> Result<(), StepError> {
    verify_scrub_invocations_recorded(
        &world.simulation.p44_m4.requested_scrub_points,
        &world.simulation.p44_m4.scrub_invocations,
    )?;
    let report = require_state!(world.simulation.p44_m4.scrub_report.as_ref());
    verify_single_timeline_scrub_point(report, point)
}

// ── Wide-shank critical collision + Heightmap undercut warning ─────────────────────

/// Verifies `sim` contains at least one `CriticalError` `FluteLengthExceeded` (wide-shank collision).
pub fn verify_critical_shank_collision(sim: &DriverSimResult) -> Result<(), StepError> {
    verify_diagnostics_contain(
        &sim.diagnostics,
        SimIssueKind::FluteLengthExceeded,
        Some(SimSeverity::CriticalError),
        None,
        false,
        "wide-shank collision",
    )
}

/// Verifies `sim` contains at least one `Warning` `HeightmapUndercutAdvisory`.
pub fn verify_heightmap_undercut_warning(sim: &DriverSimResult) -> Result<(), StepError> {
    verify_diagnostics_contain(
        &sim.diagnostics,
        SimIssueKind::HeightmapUndercutAdvisory,
        Some(SimSeverity::Warning),
        None,
        false,
        "setup Heightmap undercut advisory",
    )
}

pub(super) fn then_volumetric_reports_critical_shank_collision(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let sim = require_state!(world.driver_sim_results.first(), "driver_sim_results");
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

// ── p45-m4: GPU 2.5D Heightfield Parity, Shaped Cutters, and Resolution Tiers ────────────────────

fn given_single_shaped_cutter_operation(
    world: &mut BddWorld,
    cutter: ShapedCutterProfile,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let features = world.cursor.require_model_features()?.clone();
    let boss_top_z = features.boss_top_z_mm.unwrap_or(features.size_mm.z);
    let half_x = 0.5 * features.size_mm.x;
    let half_y = 0.5 * features.size_mm.y;

    let setup_id = require_state!(
        world
            .project_doc()
            .and_then(|p| p.setups.get(setup_idx))
            .map(|s| s.id.clone()),
        "setup {setup_idx}"
    );

    let mut sketches_to_add: Vec<SketchLayer> = Vec::new();
    let op = match cutter {
        ShapedCutterProfile::BallNose => {
            let ball_id = resolve_or_embed_cutter(world, ContextCutterClass::BallEndmill)?;
            let mut sk_ball = SketchLayer::new("sk_shaped_ball", "Ball Trace Line", &setup_id);
            sk_ball.anchor = SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            sk_ball.entities.push(SketchEntityEntry {
                id: "ent_ball_line".to_string(),
                name: "Ball Trace".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(open_polyline(&[
                    DVec2::new(-12.0, -8.0),
                    DVec2::new(12.0, -8.0),
                ])),
            });
            sk_ball.rebuild_regions(None);
            sketches_to_add.push(sk_ball);

            let mut op = Operation::new(
                "op_shaped_ball",
                "Ball-Nose Trace",
                OperationKind::ChamferTrace,
            );
            op.tool_id = Some(ball_id);
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: "sk_shaped_ball".to_string(),
                entity_id: "ent_ball_line".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.strategy = Some(StrategyParams::ChamferTrace(ChamferTraceParams {
                mode: ChamferTraceMode::CurveTrace,
                trace_axial_offset: ParamLength::from_mm(0.0),
                ..ChamferTraceParams::default()
            }));
            op
        }
        ShapedCutterProfile::VBit => {
            let vbit_id = resolve_or_embed_cutter(world, ContextCutterClass::VBit)?;
            let sk_vbit = make_rect_sketch(
                "sk_shaped_vbit",
                "V-Bit Groove",
                &setup_id,
                -10.0,
                2.0,
                20.0,
                6.0,
            );
            sketches_to_add.push(sk_vbit);

            let mut op = Operation::new("op_shaped_vbit", "V-Bit Carve", OperationKind::VCarve);
            op.tool_id = Some(vbit_id);
            op.selections = vec![sketch_layer_all("sk_shaped_vbit")];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -3.0);
            op.strategy = Some(StrategyParams::VCarve(VCarveParams {
                flat_depth: Some(ParamLength::from_mm(2.0)),
                ..VCarveParams::default()
            }));
            op
        }
        ShapedCutterProfile::Lollipop => {
            let lolli_id = resolve_or_embed_cutter(world, ContextCutterClass::Lollipop)?;
            let mut op = Operation::new(
                "op_shaped_lolli",
                "Lollipop Deburr",
                OperationKind::Deburr3D,
            );
            op.tool_id = Some(lolli_id);
            op.heights.top = HeightSpec::new(HeightReference::ModelTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
            op.strategy = Some(StrategyParams::Deburr3D(Deburr3DParams::default()));
            op
        }
        ShapedCutterProfile::ChamferMill => {
            let chamf_id = resolve_or_embed_cutter(world, ContextCutterClass::ChamferMill)?;
            let boss_face_sel = {
                let doc = require_state!(world.cad_doc.as_ref());
                let face = doc
                    .faces
                    .iter()
                    .find(|f| {
                        matches!(
                            f.surface,
                            SurfaceKind::Plane { origin_mm, normal }
                            if normal.z > 0.99 && approx_eq(origin_mm.z, boss_top_z, 1e-2)
                        )
                    })
                    .ok_or_else(|| {
                        StepError::Execution("missing stepped-boss top planar face".to_string())
                    })?;
                let binding =
                    require_exec!(doc.bind_face(face.id), "bind stepped-boss top face failed");
                GeometrySelectionItem::PlanarFace { binding }
            };
            let mut op = Operation::new(
                "op_shaped_chamf",
                "Chamfer Boss Edge",
                OperationKind::ChamferTrace,
            );
            op.tool_id = Some(chamf_id);
            op.selections = vec![boss_face_sel];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -2.0);
            op.strategy = Some(StrategyParams::ChamferTrace(ChamferTraceParams {
                mode: ChamferTraceMode::EdgeChamfer,
                chamfer_source: ChamferSourceMode::SharpEdge {
                    width: ParamLength::from_mm(1.0),
                },
                tip_offset: ParamLength::from_mm(1.0),
                ..ChamferTraceParams::default()
            }));
            op
        }
        ShapedCutterProfile::DovetailCutter => {
            let dove_id = resolve_or_embed_cutter(world, ContextCutterClass::DovetailCutter)?;
            let mut sk_dove = SketchLayer::new("sk_shaped_dove", "Dovetail Axis", &setup_id);
            sk_dove.anchor = SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            sk_dove.entities.push(SketchEntityEntry {
                id: "ent_dove_axis".to_string(),
                name: "Dovetail Axis".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_polyline(open_polyline(&[
                    DVec2::new(-half_x, half_y - 4.0),
                    DVec2::new(half_x, half_y - 4.0),
                ])),
            });
            sk_dove.rebuild_regions(None);
            sketches_to_add.push(sk_dove);

            let mut op = Operation::new(
                "op_shaped_dove",
                "Dovetail Undercut",
                OperationKind::Dovetail,
            );
            op.tool_id = Some(dove_id);
            op.selections = vec![GeometrySelectionItem::SketchEntity {
                sketch_id: "sk_shaped_dove".to_string(),
                entity_id: "ent_dove_axis".to_string(),
                reverse: false,
                side_flip: false,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -6.0);
            op.strategy = Some(StrategyParams::Dovetail(DovetailParams {
                mode: DovetailMode::InternalSlot,
                top_throat_width: ParamLength::from_mm(10.0),
                dovetail_depth: ParamLength::from_mm(4.0),
                entry_mode: UndercutEntryMode::OpenEnd,
                entry_extension: ParamLength::from_mm(8.0),
                ..DovetailParams::default()
            }));
            op
        }
        ShapedCutterProfile::ThreadMill => {
            let thread_id = resolve_or_embed_cutter(world, ContextCutterClass::ThreadMill)?;
            let mut sk_tm = SketchLayer::new("sk_shaped_tm", "Thread Circle", &setup_id);
            sk_tm.anchor = SketchAnchor::SetupXy {
                setup_id: setup_id.clone(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            };
            sk_tm.entities.push(SketchEntityEntry {
                id: "ent_tm_circle".to_string(),
                name: "Thread Boss Circle".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(0.0),
                    ParamLength::from_mm(12.0),
                ),
            });
            sk_tm.rebuild_regions(None);
            let tm_reg_id =
                require_exec!(sk_tm.regions.first(), "thread circle sketch has no region")
                    .id
                    .clone();
            sketches_to_add.push(sk_tm);

            let mut op = Operation::new(
                "op_shaped_tm",
                "Thread Mill Pass",
                OperationKind::ThreadMill,
            );
            op.tool_id = Some(thread_id);
            op.selections = vec![GeometrySelectionItem::SketchRegion {
                sketch_id: "sk_shaped_tm".to_string(),
                region_id: tm_reg_id,
            }];
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -4.5);
            op.strategy = Some(StrategyParams::ThreadMill(ThreadMillParams {
                form: ThreadFormKind::ExternalBoss,
                handedness: ThreadHandedness::RightHand,
                cut_direction: ThreadCutDirection::Climb,
                major_diameter: ParamLength::from_mm(12.0),
                pitch: ParamLength::from_mm(1.5),
                ..ThreadMillParams::default()
            }));
            op
        }
    };

    let mut project = world.edit_project_doc()?;
    project.sketches.extend(sketches_to_add);
    let setup = require_state!(project.setups.get_mut(setup_idx), "setup {setup_idx}");
    setup.operations.push(op);
    let new_op_idx = setup.operations.len().saturating_sub(1);
    drop(project);
    world.cursor.active_op_idx = Some(new_op_idx);
    world.simulation.p44_m4.shaped_cutters_active = true;
    Ok(())
}

fn then_gpu_heightfield_25d_matches_cpu_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let cpu = require_state!(world.simulation.p44_m4.last_heightmap_setup_sim.as_ref());
    let gpu = require_state!(world.simulation.p44_m4.gpu_heightfield_sim.as_ref());
    verify_gpu_cpu_sim_parity(cpu, gpu, "gpu-top-down-25d")
}

/// Verifies GPU volumetric simulation matches CPU across shaped cutters (volume + metrology report).
#[cfg(test)]
pub fn verify_gpu_shaped_cutters_parity(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
    generated_op_count: usize,
) -> Result<(), StepError> {
    ensure_step!(
        generated_op_count >= 6,
        "expected all 6 shaped-cutter operations to generate toolpaths, got {generated_op_count}"
    );
    verify_gpu_cpu_sim_parity(cpu, gpu, "shaped-cutters-volumetric-3d")?;
    ensure_step!(
        gpu.removed_volume_mm3 > 10.0,
        "shaped-cutter GPU volumetric simulation removed negligible material ({:.2} mm³)",
        gpu.removed_volume_mm3
    );
    if let (Some(c_err), Some(g_err)) = (cpu.error_report.as_ref(), gpu.error_report.as_ref()) {
        ensure_step!(
            g_err.rms_error_mm.is_finite()
                && g_err.max_gouge_mm.is_finite()
                && g_err.max_excess_mm.is_finite(),
            "shaped-cutter GPU metrology report contains non-finite values: {g_err:?}"
        );
        let rms_diff = (c_err.rms_error_mm - g_err.rms_error_mm).abs();
        ensure_step!(
            rms_diff <= 0.35,
            "shaped-cutter GPU RMS error ({:.4} mm) diverged from CPU ({:.4} mm) by {rms_diff:.4} mm > 0.35 mm",
            g_err.rms_error_mm,
            c_err.rms_error_mm
        );
    }
    Ok(())
}

/// Verifies GPU volumetric simulation matches CPU for a single shaped cutter profile.
pub fn verify_gpu_single_shaped_cutter_parity(
    cpu: &DriverSimResult,
    gpu: &DriverSimResult,
    generated_op_count: usize,
    cutter: ShapedCutterProfile,
) -> Result<(), StepError> {
    ensure_step!(
        generated_op_count >= 1,
        "expected shaped-cutter `{cutter:?}` operation to generate a non-empty toolpath, got 0"
    );
    let label = format!("shaped-cutter-{cutter:?}-volumetric-3d");
    verify_gpu_cpu_sim_parity(cpu, gpu, &label)?;
    ensure_step!(
        gpu.removed_volume_mm3 > 0.1,
        "{label}: GPU volumetric simulation removed negligible material ({:.3} mm³)",
        gpu.removed_volume_mm3
    );
    if let (Some(c_err), Some(g_err)) = (cpu.error_report.as_ref(), gpu.error_report.as_ref()) {
        ensure_step!(
            g_err.rms_error_mm.is_finite()
                && g_err.max_gouge_mm.is_finite()
                && g_err.max_excess_mm.is_finite(),
            "{label}: GPU metrology report contains non-finite values: {g_err:?}"
        );
        let rms_diff = (c_err.rms_error_mm - g_err.rms_error_mm).abs();
        ensure_step!(
            rms_diff <= 0.35,
            "{label}: GPU RMS error ({:.4} mm) diverged from CPU ({:.4} mm) by {rms_diff:.4} mm > 0.35 mm",
            g_err.rms_error_mm,
            c_err.rms_error_mm
        );
    }
    Ok(())
}

fn then_gpu_volumetric_matches_cpu_for_single_shaped_cutter(
    world: &mut BddWorld,
    cutter: ShapedCutterProfile,
) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let op_count = world
        .require_project()?
        .setups
        .get(setup_idx)
        .ok_or_else(|| StepError::MissingState("active setup".to_string()))?
        .operations
        .len();
    let mut generated_non_empty = 0usize;
    for op_idx in 0..op_count {
        if let Ok(rep) = world.query_with_driver(|drv, env| {
            drv.query_toolpath_summary(env, setup_idx, Some(op_idx))
        })? && rep.operations.iter().any(|o| o.segment_count > 0)
        {
            generated_non_empty += 1;
        }
    }
    let st = &world.simulation.p44_m4;
    let cpu_vol = require_state!(st.cpu_volumetric_sim.as_ref(), "cpu_volumetric_sim");
    let gpu_vol = require_state!(st.gpu_volumetric_sim.as_ref(), "gpu_volumetric_sim");
    verify_gpu_single_shaped_cutter_parity(cpu_vol, gpu_vol, generated_non_empty, cutter)
}

/// Verifies a single simulation resolution tier completed with positive material removal and zero
/// critical errors.
pub fn verify_single_resolution_tier(
    runs: &[(SimResolution, DriverSimResult)],
    tier: SimResolutionTier,
) -> Result<(), StepError> {
    let expected_res = tier.to_sim_resolution();
    let sim = require_step!(
        runs.iter()
            .find(|(r, _)| *r == expected_res)
            .map(|(_, s)| s),
        "missing volumetric simulation result for resolution tier {tier:?} ({expected_res:?})"
    );
    ensure_step!(
        sim.critical_error_count == 0,
        "resolution tier `{tier:?}` reported {} critical error(s)",
        sim.critical_error_count
    );
    ensure_step!(
        sim.remaining_stock_volume_mm3.is_finite()
            && sim.removed_volume_mm3.is_finite()
            && sim.remaining_stock_volume_mm3 > 0.0
            && sim.removed_volume_mm3 > 10.0,
        "resolution tier `{tier:?}` reported invalid volumes (rem={}, rmv={})",
        sim.remaining_stock_volume_mm3,
        sim.removed_volume_mm3
    );
    Ok(())
}

/// Verifies `Fast`, `Standard`, and `Fine` resolution tiers all complete cleanly and agree on
/// removed/remaining stock volume within tight geometric tolerance.
#[cfg(test)]
pub fn verify_resolution_tier_consistency(
    runs: &[(SimResolution, DriverSimResult)],
) -> Result<(), StepError> {
    let find_tier = |tier: SimResolution| {
        runs.iter()
            .find(|(r, _)| *r == tier)
            .map(|(_, s)| s)
            .ok_or_else(|| {
                StepError::Assertion(format!(
                    "missing volumetric simulation result for resolution tier {tier:?}"
                ))
            })
    };
    let fast = find_tier(SimResolution::Standard)?;
    let std_sim = find_tier(SimResolution::Fine)?;
    let fine = find_tier(SimResolution::Ultra)?;

    for (label, sim) in [("fast", fast), ("standard", std_sim), ("fine", fine)] {
        ensure_step!(
            sim.critical_error_count == 0,
            "resolution tier `{label}` reported {} critical error(s)",
            sim.critical_error_count
        );
        ensure_step!(
            sim.remaining_stock_volume_mm3.is_finite()
                && sim.removed_volume_mm3.is_finite()
                && sim.remaining_stock_volume_mm3 > 0.0
                && sim.removed_volume_mm3 > 10.0,
            "resolution tier `{label}` reported invalid volumes (rem={}, rmv={})",
            sim.remaining_stock_volume_mm3,
            sim.removed_volume_mm3
        );
    }

    let rem_tol = (fine.remaining_stock_volume_mm3.abs() * 0.03).max(200.0);
    let rmv_tol = (fine.removed_volume_mm3.abs() * 0.08).max(200.0);
    for (label, sim) in [("fast", fast), ("standard", std_sim)] {
        let rem_diff = (sim.remaining_stock_volume_mm3 - fine.remaining_stock_volume_mm3).abs();
        ensure_step!(
            rem_diff <= rem_tol,
            "resolution tier `{label}` remaining volume ({:.2} mm³) diverged from fine ({:.2} mm³) by {rem_diff:.2} mm³ > tol {rem_tol:.2} mm³",
            sim.remaining_stock_volume_mm3,
            fine.remaining_stock_volume_mm3
        );
        let rmv_diff = (sim.removed_volume_mm3 - fine.removed_volume_mm3).abs();
        ensure_step!(
            rmv_diff <= rmv_tol,
            "resolution tier `{label}` removed volume ({:.2} mm³) diverged from fine ({:.2} mm³) by {rmv_diff:.2} mm³ > tol {rmv_tol:.2} mm³",
            sim.removed_volume_mm3,
            fine.removed_volume_mm3
        );
    }
    Ok(())
}

fn then_single_resolution_tier_verified(
    world: &mut BddWorld,
    tier: SimResolutionTier,
) -> Result<(), StepError> {
    verify_single_resolution_tier(&world.simulation.p44_m4.resolution_tier_sims, tier)
}
