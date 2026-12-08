//! 4th-axis rotary quality, safety, and metrology BDD steps:
//! scenarios R6–R10 (stepped shaft radial top ceiling, chuck keep-out guard,
//! over-360° wrap overlap warning, cusp-height finishing quality oracle, and
//! per-operation metrology tolerance sweep).

use chip_cam::{Operation, OperationKind};
use chip_project::ToolpathCache;
use chip_sim::{SetupSimulationResult, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    driver::{DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, generate_for_project, make_single_setup_project, simulate_project_setup,
    },
    world::BddWorld,
};

use super::{
    state::{CeilingSimMetric, RotaryZoneQualityMetrics},
    verify::{verify_monotonic_tolerance_coverage, verify_rotary_zone_quality_metrics},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Shared rotary gouge tolerance assertion
    reg.then(
        "4th-axis rotary stock simulation stays within configured gouge tolerance",
        then_rotary_sim_within_gouge_tolerance,
    );

    // R6
    reg.then(
        "lowering the outer radial top height reduces roughing passes for both rotary modes",
        then_stepped_ceiling_reduces_passes,
    );

    // R10
    reg.when(
        "I evaluate rotary surface metrology across tighter and looser tolerances",
        when_eval_rotary_metrology_tolerances,
    );
    reg.then(
        "rotary stock simulation reports finite per-operation surface metrology",
        then_rotary_metrology_finite_per_op,
    );
    reg.then(
        "in-tolerance surface coverage increases monotonically with looser tolerance",
        then_rotary_metrology_monotonic_coverage,
    );
}

fn then_rotary_sim_within_gouge_tolerance(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_rotary.stepped_ceiling.is_some() {
        return then_stepped_ceiling_within_gouge_tol(world);
    }
    then_rotary_cusp_finishing_ok(world)
}

// ── Scenario R6: Lowering outer radial top height on stepped rotary shaft ────────────────────────

pub(super) fn when_gen_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .stepped_ceiling
        .take()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let mut proj_all = make_single_setup_project(
        "Stepped Ceiling Gen",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![
            st.op_2l_full.clone(),
            st.op_2l_low.clone(),
            st.op_4a_full.clone(),
            st.op_4a_low.clone(),
        ],
    );
    let mut cache_all = ToolpathCache::new(16);
    let out_all =
        generate_for_project(world, &mut proj_all, &st.doc, 1, &mut cache_all, model_ref)?;
    if !out_all.is_ok() {
        return Err(StepError::Execution(format!(
            "gen stepped ceiling failed: {:?}",
            out_all.errors
        )));
    }
    let (_, tp_2l_full) = cache_all
        .get_for_operation(&proj_all, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_2l_full".to_string()))?;
    let (_, tp_2l_low) = cache_all
        .get_for_operation(&proj_all, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_2l_low".to_string()))?;
    let (_, tp_4a_full) = cache_all
        .get_for_operation(&proj_all, 0, 2, 1)
        .ok_or_else(|| StepError::MissingState("tp_4a_full".to_string()))?;
    let (_, tp_4a_low) = cache_all
        .get_for_operation(&proj_all, 0, 3, 1)
        .ok_or_else(|| StepError::MissingState("tp_4a_low".to_string()))?;

    st.pass_2l_full = tp_2l_full.stats.pass_count;
    st.pass_2l_low = tp_2l_low.stats.pass_count;
    st.pass_4a_full = tp_4a_full.stats.pass_count;
    st.pass_4a_low = tp_4a_low.stats.pass_count;

    // Seed single-op projects + caches for the lowered ceiling simulations using the already-generated toolpaths.
    let proj_2l_low = make_single_setup_project(
        "2-linear lowered ceiling",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_2l_low.clone()],
    );
    let mut cache_2l_low = ToolpathCache::new(8);
    if let Some(hash) = cache_2l_low.snapshot_hashes(&proj_2l_low, 1).op_hash(0, 0) {
        cache_2l_low.insert(st.op_2l_low.id.clone(), hash, tp_2l_low);
    }

    let proj_4a_low = make_single_setup_project(
        "4-axis lowered ceiling",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_4a_low.clone()],
    );
    let mut cache_4a_low = ToolpathCache::new(8);
    if let Some(hash) = cache_4a_low.snapshot_hashes(&proj_4a_low, 1).op_hash(0, 0) {
        cache_4a_low.insert(st.op_4a_low.id.clone(), hash, tp_4a_low);
    }

    st.proj_2l_low = Some(proj_2l_low);
    st.cache_2l_low = cache_2l_low;
    st.proj_4a_low = Some(proj_4a_low);
    st.cache_4a_low = cache_4a_low;
    world.cam_rotary.stepped_ceiling = Some(st);
    Ok(())
}

pub(super) fn when_sim_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .stepped_ceiling
        .take()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let proj_2l = st
        .proj_2l_low
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_2l_low".to_string()))?;
    let proj_4a = st
        .proj_4a_low
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_4a_low".to_string()))?;

    st.sim_checks.clear();
    let mut sim_results = Vec::with_capacity(4);
    for (label, proj_sim, cache_sim) in [
        ("2-linear lowered ceiling", proj_2l, &st.cache_2l_low),
        ("4-axis lowered ceiling", proj_4a, &st.cache_4a_low),
    ] {
        for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
            let sim =
                simulate_project_setup(world, proj_sim, &st.doc, cache_sim, model_ref, engine)?;
            let err_rep = sim.error_report.as_ref().ok_or_else(|| {
                StepError::Assertion(format!("{label} ({engine:?}): missing StockErrorReport"))
            })?;
            let max_allowed = match engine {
                SimEngineKind::Heightmap => 0.015,
                _ => 0.12,
            };
            st.sim_checks.push(CeilingSimMetric {
                label: format!("{label} ({engine:?})"),
                max_gouge_mm: err_rep.max_gouge_mm,
                max_allowed_mm: max_allowed,
            });
            sim_results.push(sim);
        }
    }
    world.driver_sim_results = sim_results;
    world.cam_rotary.stepped_ceiling = Some(st);
    Ok(())
}

fn then_stepped_ceiling_reduces_passes(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .stepped_ceiling
        .as_ref()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    if st.pass_2l_low >= st.pass_2l_full {
        return Err(StepError::Assertion(format!(
            "lowered radial top did not reduce 2-linear passes ({} vs {})",
            st.pass_2l_low, st.pass_2l_full
        )));
    }
    if st.pass_4a_low >= st.pass_4a_full {
        return Err(StepError::Assertion(format!(
            "lowered radial top did not reduce 4-axis passes ({} vs {})",
            st.pass_4a_low, st.pass_4a_full
        )));
    }
    Ok(())
}

fn then_stepped_ceiling_within_gouge_tol(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .stepped_ceiling
        .as_ref()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    if st.sim_checks.len() < 4 {
        return Err(StepError::Assertion(
            "expected all 4 ceiling simulation checks to run".to_string(),
        ));
    }
    for chk in &st.sim_checks {
        if chk.max_gouge_mm > chk.max_allowed_mm {
            return Err(StepError::Assertion(format!(
                "{}: max_gouge {:.4} mm exceeded {:.4} mm",
                chk.label, chk.max_gouge_mm, chk.max_allowed_mm
            )));
        }
    }
    Ok(())
}

// ── Scenario R7: Chuck keep-out guard on wrapped and indexed operations ──────────────────────────

pub(super) fn when_attempt_gen_chuck_intruding(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .chuck_guard_cases
        .take()
        .ok_or_else(|| StepError::MissingState("chuck_guard_cases".to_string()))?;
    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    st.results.clear();
    for (setup, sketches, op, label) in &st.cases {
        let mut proj = make_single_setup_project(
            label,
            model_ref,
            setup.clone(),
            sketches.clone(),
            vec![st.tool.clone()],
            vec![op.clone()],
        );
        let mut cache = ToolpathCache::new(8);
        let out = generate_for_project(world, &mut proj, &st.doc, 1, &mut cache, model_ref)?;
        st.results
            .push((label.clone(), out.errors.into_iter().next().map(|(_, m)| m)));
    }
    world.cam_rotary.chuck_guard_cases = Some(st);
    Ok(())
}

pub(super) fn then_chuck_intruding_rejected(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .chuck_guard_cases
        .as_ref()
        .ok_or_else(|| StepError::MissingState("chuck_guard_cases".to_string()))?;
    if st.results.len() != 4 {
        return Err(StepError::Assertion(format!(
            "expected 4 chuck guard cases, got {}",
            st.results.len()
        )));
    }
    for (label, err_msg) in &st.results {
        match err_msg.as_deref() {
            Some(reason) if reason.contains("chuck keep-out") => {}
            other => {
                return Err(StepError::Assertion(format!(
                    "{label}: expected InvalidRotarySetup mentioning chuck keep-out, got {other:?}"
                )));
            }
        }
    }
    Ok(())
}

// ── Scenario R8: WrapCylinder > 360° overlap warning ─────────────────────────────────────────────

pub(super) fn then_wrap_over_360_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let tp = cached_toolpath(world, 0, 0, "wrap 360 toolpath")?;
    if !tp.warnings.iter().any(|w| w.contains("360°")) {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

// ── Scenario R9: Rotary finishing with cusp-height control quality oracle ────────────────────────

fn driver_sim_to_rotary_zone_metrics(
    sim: &DriverSimResult,
    u_filter: impl Fn(f64) -> bool,
) -> Result<RotaryZoneQualityMetrics, StepError> {
    if let Some(full) = sim.full_result.as_ref() {
        return measure_cylindrical_zone(full, u_filter);
    }
    let zm = sim.rotary_zone_metrics.as_ref().ok_or_else(|| {
        StepError::Assertion("missing rotary_zone_metrics from CLI simulation".to_string())
    })?;
    let critical_summary = sim
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(RotaryZoneQualityMetrics {
        critical_count: sim.critical_error_count,
        critical_summary,
        sample_count: zm.sample_count,
        rms_mm: zm.rms_mm,
        signed_bias_mm: zm.signed_bias_mm,
        max_gouge_mm: zm.max_gouge_mm,
        in_tol_pct: zm.in_tol_pct,
    })
}

fn measure_cylindrical_zone(
    sim: &SetupSimulationResult,
    u_filter: impl Fn(f64) -> bool,
) -> Result<RotaryZoneQualityMetrics, StepError> {
    let cyl = sim
        .as_cylindrical()
        .ok_or_else(|| StepError::Assertion("expected cylindrical stock result".to_string()))?;
    let mut sum_sq = 0.0_f64;
    let mut sum_signed = 0.0_f64;
    let mut max_gouge = 0.0_f64;
    let mut in_tol = 0usize;
    let mut total = 0usize;
    for iu in 0..cyl.nu {
        let u = cyl.u_min + (iu as f64 + 0.5) * cyl.du;
        if !u_filter(u) {
            continue;
        }
        for it in 0..cyl.ntheta {
            let idx = iu * cyl.ntheta + it;
            let rt = f64::from(cyl.r_target[idx]);
            if rt < 0.0 {
                continue;
            }
            let dev = f64::from(cyl.r_stock[idx]) - rt;
            sum_sq += dev * dev;
            sum_signed += dev;
            if dev < 0.0 {
                max_gouge = max_gouge.max(-dev);
            }
            if dev.abs() <= 0.05 {
                in_tol += 1;
            }
            total += 1;
        }
    }
    let denom = total.max(1) as f64;
    let critical_summary = sim
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    Ok(RotaryZoneQualityMetrics {
        critical_count: sim.critical_error_count(),
        critical_summary,
        sample_count: total,
        rms_mm: (sum_sq / denom).sqrt(),
        signed_bias_mm: sum_signed / denom,
        max_gouge_mm: max_gouge,
        in_tol_pct: 100.0 * (in_tol as f64) / denom,
    })
}

pub(super) fn when_gen_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_cusp_quality
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;

    let model_4ax = Some(("helical_flute.stl", st.stl_4ax.as_slice()));
    let mut proj_4ax = make_single_setup_project(
        "4Ax Cusp Finish",
        model_4ax,
        st.setup_4ax_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_4ax.clone()],
    );
    let mut cache_4ax = ToolpathCache::new(8);
    let out_4ax = generate_for_project(
        world,
        &mut proj_4ax,
        &st.doc_4ax,
        1,
        &mut cache_4ax,
        model_4ax,
    )?;
    if !out_4ax.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 4ax cusp failed: {:?}",
            out_4ax.errors
        )));
    }

    let model_2lin = Some(("rotary_shaft.stl", st.stl_2lin.as_slice()));
    let mut proj_2lin = make_single_setup_project(
        "2Lin Cusp Finish",
        model_2lin,
        st.setup_2lin_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_2lin.clone()],
    );
    let mut cache_2lin = ToolpathCache::new(8);
    let out_2lin = generate_for_project(
        world,
        &mut proj_2lin,
        &st.doc_2lin,
        1,
        &mut cache_2lin,
        model_2lin,
    )?;
    if !out_2lin.is_ok() {
        return Err(StepError::Execution(format!(
            "gen 2lin cusp failed: {:?}",
            out_2lin.errors
        )));
    }

    st.proj_4ax = Some(proj_4ax);
    st.cache_4ax = cache_4ax;
    st.proj_2lin = Some(proj_2lin);
    st.cache_2lin = cache_2lin;
    world.cam_rotary.rotary_cusp_quality = Some(st);
    Ok(())
}

pub(super) fn when_sim_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_cusp_quality
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;

    let verify_cfg = SimVerificationConfig {
        gouge_tol_mm: st.gouge_tol_mm,
        ..SimVerificationConfig::default()
    };
    let proj_4ax = st
        .proj_4ax
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_4ax".to_string()))?;
    let proj_2lin = st
        .proj_2lin
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_2lin".to_string()))?;

    let model_4ax = Some(("helical_flute.stl", st.stl_4ax.as_slice()));
    let mut req_4ax = DriverSimSetupRequest::new(
        proj_4ax,
        0,
        &st.doc_4ax,
        1,
        &st.cache_4ax,
        model_4ax,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        verify_cfg,
    );
    req_4ax.rotary_u_zones = vec![(-27.5, 27.5)];
    let sim_4ax = world.driver.simulate_setup(req_4ax)?;
    st.metrics_4ax = Some(driver_sim_to_rotary_zone_metrics(&sim_4ax, |u| {
        (-27.5..=27.5).contains(&u)
    })?);

    let model_2lin = Some(("rotary_shaft.stl", st.stl_2lin.as_slice()));
    let mut req_2lin = DriverSimSetupRequest::new(
        proj_2lin,
        0,
        &st.doc_2lin,
        1,
        &st.cache_2lin,
        model_2lin,
        SimResolution::Fine,
        SimEngineKind::Heightmap,
        verify_cfg,
    );
    req_2lin.rotary_u_zones = vec![(0.0, 5.0), (14.0, 26.0)];
    let sim_2lin = world.driver.simulate_setup(req_2lin)?;
    world.mark_driver_exercised();
    st.metrics_2lin = Some(driver_sim_to_rotary_zone_metrics(&sim_2lin, |u| {
        (0.0..=5.0).contains(&u) || (14.0..=26.0).contains(&u)
    })?);
    world.driver_sim_results = vec![sim_4ax, sim_2lin];
    world.cam_rotary.rotary_cusp_quality = Some(st);
    Ok(())
}

fn then_rotary_cusp_finishing_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_cusp_quality
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_cusp_quality".to_string()))?;
    let m4 = st
        .metrics_4ax
        .as_ref()
        .ok_or_else(|| StepError::MissingState("metrics_4ax".to_string()))?;
    let m2 = st
        .metrics_2lin
        .as_ref()
        .ok_or_else(|| StepError::MissingState("metrics_2lin".to_string()))?;

    verify_rotary_zone_quality_metrics(
        "Simultaneous 4-axis cusp finish",
        m4,
        0.08,
        0.03,
        st.gouge_tol_mm,
        85.0,
    )?;
    verify_rotary_zone_quality_metrics(
        "2-linear-plus-rotary cusp finish",
        m2,
        0.05,
        0.02,
        st.gouge_tol_mm,
        90.0,
    )?;
    Ok(())
}

// ── Scenario R10: Rotary stock simulation per-op metrology & monotonic tolerance sweep ───────────

pub(super) fn when_run_rotary_metrology_sim(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let mut op_turn = Operation::new("op_turn", &st.op_name, OperationKind::Rotary2Linear);
    op_turn.tool_id = Some(st.tool.id.clone());
    op_turn.feed_overrides.spindle_rpm = Some(10_000.0);
    let proj = make_single_setup_project(
        "Rotary Metrology",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![op_turn],
    );
    let empty_cache = ToolpathCache::new(4);
    let cl_override = vec![("op_turn".to_string(), st.toolpath.clone())];

    let mut req_base = DriverSimSetupRequest::new(
        &proj,
        0,
        &st.doc,
        1,
        &empty_cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req_base.cl_override = Some(&cl_override);
    let sim = world.driver.simulate_setup(req_base)?;
    world.mark_driver_exercised();

    st.report = sim.error_report.clone();
    st.proj = Some(proj);
    world.driver_sim_results = vec![sim];
    world.cam_rotary.rotary_metrology = Some(st);
    Ok(())
}

fn when_eval_rotary_metrology_tolerances(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;

    let full_opt = world
        .driver_sim_results
        .first()
        .and_then(|s| s.full_result.as_ref());
    if let Some(full) = full_opt {
        st.tight_report = full.compute_error_report_at_tolerance(st.tight_tol_mm);
        st.loose_report = full.compute_error_report_at_tolerance(st.loose_tol_mm);
    } else {
        let proj = st
            .proj
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_metrology.proj".to_string()))?;
        let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
        let empty_cache = ToolpathCache::new(4);
        let cl_override = vec![("op_turn".to_string(), st.toolpath.clone())];

        let mut req_tight = DriverSimSetupRequest::new(
            proj,
            0,
            &st.doc,
            1,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_tight.tolerance_mm = Some(st.tight_tol_mm);
        req_tight.cl_override = Some(&cl_override);
        st.tight_report = world.driver.simulate_setup(req_tight)?.error_report;

        let mut req_loose = DriverSimSetupRequest::new(
            proj,
            0,
            &st.doc,
            1,
            &empty_cache,
            model_ref,
            SimResolution::Standard,
            SimEngineKind::TriDexel,
            SimVerificationConfig::default(),
        );
        req_loose.tolerance_mm = Some(st.loose_tol_mm);
        req_loose.cl_override = Some(&cl_override);
        st.loose_report = world.driver.simulate_setup(req_loose)?.error_report;
        world.mark_driver_exercised();
    }
    world.cam_rotary.rotary_metrology = Some(st);
    Ok(())
}

fn then_rotary_metrology_finite_per_op(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;
    let rep = st
        .report
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing rotary error_report".to_string()))?;

    if rep.target_volume_mm3 <= 10_000.0
        || rep.sample_count <= 1_000
        || !rep.rms_error_mm.is_finite()
        || rep.rms_error_mm < 0.0
        || rep.total_error_volume_mm3 <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "invalid rotary metrology summary: target_vol={:.1}, samples={}, rms={:.4}, err_vol={:.1}",
            rep.target_volume_mm3, rep.sample_count, rep.rms_error_mm, rep.total_error_volume_mm3
        )));
    }
    if rep.per_operation.len() != 1 || rep.per_operation[0].op_name != st.op_name {
        return Err(StepError::Assertion(format!(
            "expected 1 per-operation entry named '{}', got {:?}",
            st.op_name, rep.per_operation
        )));
    }
    Ok(())
}

fn then_rotary_metrology_monotonic_coverage(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_metrology".to_string()))?;
    let tight = st.tight_report.as_ref().ok_or_else(|| {
        StepError::Assertion("tight tolerance recompute returned None".to_string())
    })?;
    let loose = st.loose_report.as_ref().ok_or_else(|| {
        StepError::Assertion("loose tolerance recompute returned None".to_string())
    })?;
    verify_monotonic_tolerance_coverage(tight, loose)
}
