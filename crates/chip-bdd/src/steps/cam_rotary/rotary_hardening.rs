//! 4th-axis rotary hardening BDD steps across all 3 drivers
//! (`InProcessDriver`, `CliDriver`, `GuiDriver`):
//! - Box-stock rotary roughing from circumscribed corner radius + stock-aware skipping + crest skimming,
//! - Off-axis / eccentric simultaneous 4-axis finishing reaching undersides cleanly in Tri-Dexel,
//! - Rotary Machinability Advisor radial depth + preceding-op allowance + cycle-time parity,
//! - Off-axis polar centerline-void warning + part-window vs. holding-stub metrology.

use chip_cam::{GeneratedToolpath, MachinabilitySeverity, MotionRole, toolpath::SegmentMotion3D};
use chip_math::DVec3;
use chip_project::ToolpathCache;
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};

use crate::{
    driver::{DriverRayProbeResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, generate_for_project, make_single_setup_project, simulate_project_setup,
        simulate_setup_for_world_with,
    },
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping and bounded plunges",
        then_box_stock_rotary_passes_safe,
    );
    reg.then(
        "the simultaneous 4-axis finish pass dips below centerline with lateral reach",
        then_offaxis_eccentric_reaches_underside,
    );
    reg.then(
        "volumetric rotary stock simulation confirms gouges within tolerance and clean eccentric undersides",
        then_offaxis_eccentric_sim_clean,
    );
    reg.then(
        "fixing the unroughed rotary finishing pass enables multiple depths and resolves critical findings",
        then_rotary_advisor_unroughed_fixed,
    );
    reg.then(
        "the generated rotary cycle time matches simulated cycle time within ten percent",
        then_rotary_cycle_time_parity_ok,
    );
    reg.then(
        "polar rotary simulation emits a non-critical centerline-void warning recommending volumetric simulation while volumetric rotary simulation emits none",
        then_polar_warns_volumetric_clean,
    );
    reg.then(
        "stubbed-shaft rotary metrology separates holding-stub volume from part surface accuracy",
        then_stubbed_shaft_metrology_separates_stub,
    );
}

// ── Toolpath metric helpers ──────────────────────────────────────────────────────────────────────

fn measure_rotary_tp_metrics(tp: &GeneratedToolpath) -> (f64, f64, usize) {
    let mut first_cut_z: Option<f64> = None;
    let mut total_deg = 0.0_f64;
    let mut plunges = 0usize;
    for seg in &tp.segments_wcs {
        total_deg += (seg.end_rotary_deg - seg.start_rotary_deg).abs();
        if let SegmentMotion3D::Linear { role, .. } = seg.motion {
            if role == MotionRole::Plunge {
                plunges += 1;
            }
            if matches!(role, MotionRole::Cut | MotionRole::FinishCut) && first_cut_z.is_none() {
                first_cut_z = Some(seg.start_wcs.z.min(seg.end_wcs.z));
            }
        }
    }
    (first_cut_z.unwrap_or(0.0), total_deg / 360.0, plunges)
}

fn underside_excess_from_z_ray(probe: &DriverRayProbeResult, cz: f64, r: f64) -> f64 {
    if cz > 0.0 {
        let z_expected = cz - r;
        let z_min = probe
            .spans
            .iter()
            .filter(|s| s.exit_wcs[2] > z_expected - 4.0 && s.entry_wcs[2] < cz + r)
            .map(|s| s.entry_wcs[2])
            .fold(f64::INFINITY, f64::min);
        if z_min.is_finite() {
            (z_expected - z_min).max(0.0)
        } else {
            0.0
        }
    } else {
        let z_expected = cz + r;
        let z_max = probe
            .spans
            .iter()
            .filter(|s| s.entry_wcs[2] < z_expected + 4.0 && s.exit_wcs[2] > cz - r)
            .map(|s| s.exit_wcs[2])
            .fold(f64::NEG_INFINITY, f64::max);
        if z_max.is_finite() {
            (z_max - z_expected).max(0.0)
        } else {
            0.0
        }
    }
}

// ── Box-stock rotary roughing ────────────────────────────────────────────────────────────────────

pub(super) fn when_gen_box_stock_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_box_stock
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_box_stock".to_string()))?;

    let model_ref = Some(("box_crankshaft.stl", st.stl_bytes.as_slice()));

    let mut proj_2l = make_single_setup_project(
        "Box Rotary 2L",
        model_ref,
        st.setup_2l.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_2l.clone()],
    );
    let mut cache_2l = ToolpathCache::new(8);
    let out_2l = generate_for_project(world, &mut proj_2l, &st.doc, 1, &mut cache_2l, model_ref)?;
    if !out_2l.is_ok() {
        return Err(StepError::Execution(format!(
            "box rotary 2L gen failed: {:?}",
            out_2l.errors
        )));
    }
    let (_, tp_2l) = cache_2l
        .get_for_operation(&proj_2l, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_2l".to_string()))?;
    (st.first_cut_z_2l, st.turns_2l, st.plunges_2l) = measure_rotary_tp_metrics(&tp_2l);

    let mut proj_4a = make_single_setup_project(
        "Box Rotary 4A",
        model_ref,
        st.setup_4a.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_4a.clone()],
    );
    let mut cache_4a = ToolpathCache::new(8);
    let out_4a = generate_for_project(world, &mut proj_4a, &st.doc, 1, &mut cache_4a, model_ref)?;
    if !out_4a.is_ok() {
        return Err(StepError::Execution(format!(
            "box rotary 4A gen failed: {:?}",
            out_4a.errors
        )));
    }
    let (_, tp_4a) = cache_4a
        .get_for_operation(&proj_4a, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_4a".to_string()))?;
    (st.first_cut_z_4a, st.turns_4a, st.plunges_4a) = measure_rotary_tp_metrics(&tp_4a);

    st.proj_2l = Some(proj_2l);
    st.cache_2l = cache_2l;
    world.cam_rotary.rotary_box_stock = Some(st);
    Ok(())
}

pub(super) fn when_sim_box_stock_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_box_stock
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_box_stock".to_string()))?;

    let model_ref = Some(("box_crankshaft.stl", st.stl_bytes.as_slice()));
    let proj_2l = st
        .proj_2l
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_2l".to_string()))?;

    let sim_2l = simulate_project_setup(
        world,
        proj_2l,
        &st.doc,
        &st.cache_2l,
        model_ref,
        SimEngineKind::TriDexel,
    )?;
    st.sim_removed_mm3 = sim_2l.removed_volume_mm3;
    world.driver_sim_results = vec![sim_2l];
    world.cam_rotary.rotary_box_stock = Some(st);
    Ok(())
}

fn then_box_stock_rotary_passes_safe(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_box_stock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_box_stock".to_string()))?;

    let min_first_z = st.r_stock_mm - st.max_stepdown_mm - 0.05;
    for (label, first_z, turns, plunges) in [
        (
            "Rotary2Linear",
            st.first_cut_z_2l,
            st.turns_2l,
            st.plunges_2l,
        ),
        (
            "Rotary4AxisSim",
            st.first_cut_z_4a,
            st.turns_4a,
            st.plunges_4a,
        ),
    ] {
        if first_z < min_first_z || first_z > st.r_stock_mm + 0.05 {
            return Err(StepError::Assertion(format!(
                "{label}: first_cut_z={first_z:.3} mm must start within 1 stepdown ({:.2} mm) of R_stock={:.3} mm",
                st.max_stepdown_mm, st.r_stock_mm
            )));
        }
        let naive_turns =
            (st.r_stock_mm / st.max_stepdown_mm).ceil() * ((52.0 / st.stepover_mm).ceil() + 2.0);
        if turns > naive_turns * 0.65 {
            return Err(StepError::Assertion(format!(
                "{label}: expected stock-aware skipping to cut turns below {:.1}, got {turns:.1}",
                naive_turns * 0.65
            )));
        }
        if plunges >= 100 {
            return Err(StepError::Assertion(format!(
                "{label}: expected bounded plunges (< 100, no per-revolution thrashing), got {plunges}"
            )));
        }
    }
    Ok(())
}

pub(super) fn then_box_stock_rotary_removes_material(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_box_stock
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_box_stock".to_string()))?;
    if st.sim_removed_mm3 <= 40_000.0 {
        return Err(StepError::Assertion(format!(
            "Box-stock Tri-Dexel expected > 40,000 mm³ removed, got {:.1} mm³",
            st.sim_removed_mm3
        )));
    }
    Ok(())
}

// ── Off-axis eccentric simultaneous 4-axis finishing ─────────────────────────────────────────────

pub(super) fn when_sim_offaxis_eccentric(world: &mut BddWorld) -> Result<(), StepError> {
    let setup_idx = world.active_setup_idx;
    let sim = simulate_setup_for_world_with(
        world,
        setup_idx,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
        |req| {
            req.probe_rays = vec![
                (DVec3::new(34.0, 0.0, -25.0), DVec3::Z),
                (DVec3::new(13.0, 0.0, -25.0), DVec3::Z),
                (DVec3::new(55.0, 0.0, -25.0), DVec3::Z),
            ];
        },
    )?;
    let err_rep = sim.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("eccentric Tri-Dexel missing error_report".to_string())
    })?;
    if sim.ray_probes.len() != 3 {
        return Err(StepError::Assertion(format!(
            "expected 3 underside ray probes, got {}",
            sim.ray_probes.len()
        )));
    }
    let st = world
        .cam_rotary
        .rotary_offaxis_reach
        .as_mut()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_reach".to_string()))?;
    st.max_gouge_mm = err_rep.max_gouge_mm;
    st.crankpin_underside_excess_mm = underside_excess_from_z_ray(&sim.ray_probes[0], 10.0, 7.5);
    st.left_journal_underside_excess_mm =
        underside_excess_from_z_ray(&sim.ray_probes[1], -10.0, 7.5);
    st.right_journal_underside_excess_mm =
        underside_excess_from_z_ray(&sim.ray_probes[2], -10.0, 7.5);
    world.driver_sim_results = vec![sim];
    Ok(())
}

fn then_offaxis_eccentric_reaches_underside(world: &mut BddWorld) -> Result<(), StepError> {
    let tp_finish = cached_toolpath(world, world.active_setup_idx, 1, "op_ecc_finish")?;
    let min_finish_z = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    let max_abs_finish_y = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.y.abs().max(s.end_wcs.y.abs()))
        .fold(0.0_f64, f64::max);

    if min_finish_z >= -1.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must dip below centerline (< -1.0 mm), got {min_finish_z:.3} mm"
        )));
    }
    if max_abs_finish_y <= 2.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must shift laterally (> 2.0 mm), got {max_abs_finish_y:.3} mm"
        )));
    }
    Ok(())
}

fn then_offaxis_eccentric_sim_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_offaxis_reach
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_reach".to_string()))?;

    if st.max_gouge_mm > 0.05 {
        return Err(StepError::Assertion(format!(
            "eccentric crankshaft max_gouge {:.4} mm exceeded 0.05 mm",
            st.max_gouge_mm
        )));
    }
    for (label, excess) in [
        ("crankpin underside", st.crankpin_underside_excess_mm),
        (
            "left journal underside",
            st.left_journal_underside_excess_mm,
        ),
        (
            "right journal underside",
            st.right_journal_underside_excess_mm,
        ),
    ] {
        if excess > 0.10 {
            return Err(StepError::Assertion(format!(
                "{label} excess {excess:.3} mm exceeded 0.10 mm"
            )));
        }
    }
    Ok(())
}

// ── Rotary Machinability Advisor & Cycle-Time Parity ─────────────────────────────────────────────

pub(super) fn when_eval_rotary_advisor_preceded(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_advisor_parity
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;

    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let prec_out = world.driver.apply_machinability_fixes(
        &mut st.proj_preceded,
        &st.machine,
        world.cad_doc.as_ref(),
        model_ref,
        false,
    )?;
    world.mark_driver_exercised();
    st.rep_preceded = Some(prec_out.before);
    world.cam_rotary.rotary_advisor_parity = Some(st);
    Ok(())
}

pub(super) fn when_fix_rotary_advisor_unroughed(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_advisor_parity
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;

    let model_ref = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let fix_out = world.driver.apply_machinability_fixes(
        &mut st.proj_unroughed,
        &st.machine,
        world.cad_doc.as_ref(),
        model_ref,
        true,
    )?;
    world.mark_driver_exercised();
    st.rep_unroughed_before = Some(fix_out.before);
    st.rep_unroughed_after = Some(fix_out.after);
    st.unroughed_multi_depths_after = st.proj_unroughed.setups[0].operations[0]
        .passes
        .multiple_depths;
    world.cam_rotary.rotary_advisor_parity = Some(st);
    Ok(())
}

pub(super) fn then_rotary_advisor_preceded_zero_critical(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_advisor_parity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;
    let rep_prec = st
        .rep_preceded
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_preceded".to_string()))?;
    if rep_prec.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "preceded rotary rough+finish expected 0 Critical findings, got {}: {:#?}",
            rep_prec.critical_count, rep_prec.setups
        )));
    }
    Ok(())
}

fn then_rotary_advisor_unroughed_fixed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_advisor_parity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;
    let rep_before = st
        .rep_unroughed_before
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_unroughed_before".to_string()))?;
    let rep_after = st
        .rep_unroughed_after
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_unroughed_after".to_string()))?;

    if rep_before.severity != MachinabilitySeverity::Critical {
        return Err(StepError::Assertion(format!(
            "unroughed single-depth rotary finish expected Critical severity before fix, got {:?}",
            rep_before.severity
        )));
    }
    if !st.unroughed_multi_depths_after {
        return Err(StepError::Assertion(
            "applying MachinabilityFix::SetMaxStepdown on single-depth rotary op must enable multiple_depths = true"
                .to_string(),
        ));
    }
    if rep_after.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "expected 0 Critical findings after applying rotary advisor fix, got {}",
            rep_after.critical_count
        )));
    }
    Ok(())
}

fn then_rotary_cycle_time_parity_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "op_rot_par")?;
    let sim = world
        .driver_sim_results
        .first()
        .ok_or_else(|| StepError::MissingState("driver_sim_results".to_string()))?;
    let est_time_sec = tp.stats.total_est_time_sec;
    let sim_time_sec = sim.total_time_sec;

    if est_time_sec <= 5.0 || sim_time_sec <= 5.0 {
        return Err(StepError::Assertion(format!(
            "expected non-trivial rotary cycle time (> 5s), got est={est_time_sec:.2}s sim={sim_time_sec:.2}s"
        )));
    }
    let rel_err = (est_time_sec - sim_time_sec).abs() / sim_time_sec.max(1e-6);
    if rel_err > 0.10 {
        return Err(StepError::Assertion(format!(
            "generated rotary est ({est_time_sec:.2}s) diverged from simulated ({sim_time_sec:.2}s) by {:.1}% (must be <= 10%)",
            rel_err * 100.0
        )));
    }
    Ok(())
}

// ── Polar centerline-void warning + part-window vs. holding-stub metrology ───────────────────────

pub(super) fn when_run_polar_rotary_sims(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_offaxis_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_metrology".to_string()))?;

    let empty_cache = ToolpathCache::new(4);
    let ecc_model = Some(("ecc_void.stl", st.eccentric_stl.as_slice()));
    let ecc_cl = vec![("op_air".to_string(), st.eccentric_air_tp.clone())];

    let mut req_polar = DriverSimSetupRequest::new(
        &st.eccentric_proj,
        0,
        &st.eccentric_doc,
        1,
        &empty_cache,
        ecc_model,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req_polar.cl_override = Some(&ecc_cl);
    let sim_polar = world.driver.simulate_setup(req_polar)?;
    if let Some(d) = sim_polar
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid)
    {
        st.polar_has_void_warn = d.severity == SimSeverity::Warning;
        st.polar_warn_mentions_tridexel = d.message.contains("Tri-Dexel");
    }

    let stub_model = Some(("stub_shaft.stl", st.stub_stl.as_slice()));
    let stub_cl = vec![("op_turn".to_string(), st.stub_turn_tp.clone())];

    let mut req_stub_cyl = DriverSimSetupRequest::new(
        &st.stub_proj,
        0,
        &st.stub_doc,
        1,
        &empty_cache,
        stub_model,
        SimResolution::Standard,
        SimEngineKind::Heightmap,
        SimVerificationConfig::default(),
    );
    req_stub_cyl.cl_override = Some(&stub_cl);
    req_stub_cyl.tolerance_mm = Some(0.05);
    let sim_stub_cyl = world.driver.simulate_setup(req_stub_cyl)?;
    st.stub_cyl_report = sim_stub_cyl.error_report.clone();

    world.mark_driver_exercised();
    world.driver_sim_results = vec![sim_polar, sim_stub_cyl];
    world.cam_rotary.rotary_offaxis_metrology = Some(st);
    Ok(())
}

pub(super) fn when_run_volumetric_rotary_sims(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .rotary_offaxis_metrology
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_metrology".to_string()))?;

    let empty_cache = ToolpathCache::new(4);
    let ecc_model = Some(("ecc_void.stl", st.eccentric_stl.as_slice()));
    let ecc_cl = vec![("op_air".to_string(), st.eccentric_air_tp.clone())];

    let mut req_td_ecc = DriverSimSetupRequest::new(
        &st.eccentric_proj,
        0,
        &st.eccentric_doc,
        1,
        &empty_cache,
        ecc_model,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req_td_ecc.cl_override = Some(&ecc_cl);
    let sim_td_ecc = world.driver.simulate_setup(req_td_ecc)?;
    st.td_eccentric_has_void_warn = sim_td_ecc
        .diagnostics
        .iter()
        .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid);

    let stub_model = Some(("stub_shaft.stl", st.stub_stl.as_slice()));
    let stub_cl = vec![("op_turn".to_string(), st.stub_turn_tp.clone())];

    let mut req_stub_td = DriverSimSetupRequest::new(
        &st.stub_proj,
        0,
        &st.stub_doc,
        1,
        &empty_cache,
        stub_model,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req_stub_td.cl_override = Some(&stub_cl);
    req_stub_td.tolerance_mm = Some(0.05);
    let sim_stub_td = world.driver.simulate_setup(req_stub_td)?;
    st.stub_td_report = sim_stub_td.error_report.clone();

    world.mark_driver_exercised();
    world.driver_sim_results.extend([sim_td_ecc, sim_stub_td]);
    world.cam_rotary.rotary_offaxis_metrology = Some(st);
    Ok(())
}

fn then_polar_warns_volumetric_clean(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_offaxis_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_metrology".to_string()))?;

    if !st.polar_has_void_warn || !st.polar_warn_mentions_tridexel {
        return Err(StepError::Assertion(
            "polar simulation on eccentric part must emit PolarRotaryCenterlineVoid warning recommending Tri-Dexel"
                .to_string(),
        ));
    }
    if st.td_eccentric_has_void_warn {
        return Err(StepError::Assertion(
            "Tri-Dexel on eccentric part expected no polar centerline-void warning".to_string(),
        ));
    }
    Ok(())
}

fn then_stubbed_shaft_metrology_separates_stub(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_rotary
        .rotary_offaxis_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_metrology".to_string()))?;

    for (label, rep_opt) in [
        ("Cylindrical", st.stub_cyl_report.as_ref()),
        ("Tri-Dexel", st.stub_td_report.as_ref()),
    ] {
        let rep = rep_opt
            .ok_or_else(|| StepError::Assertion(format!("{label}: missing StockErrorReport")))?;
        let stub_vol = rep.holding_stub_volume_mm3.ok_or_else(|| {
            StepError::Assertion(format!("{label}: missing holding_stub_volume_mm3"))
        })?;
        let part_ex = rep.part_excess_volume_mm3.ok_or_else(|| {
            StepError::Assertion(format!("{label}: missing part_excess_volume_mm3"))
        })?;
        if (stub_vol - 12_800.0).abs() > 1_200.0 {
            return Err(StepError::Assertion(format!(
                "{label}: expected holding_stub_volume_mm3 near 12,800 mm³, got {stub_vol:.1}"
            )));
        }
        if part_ex > 1_500.0 {
            return Err(StepError::Assertion(format!(
                "{label}: part_excess_volume_mm3 ({part_ex:.1} mm³) must exclude the 12,800 mm³ stub"
            )));
        }
        if rep.max_excess_mm >= 1.5 {
            return Err(StepError::Assertion(format!(
                "{label}: max_excess_mm ({:.3} mm) must reflect part window, not chuck stub",
                rep.max_excess_mm
            )));
        }
        if rep.in_tolerance_surface_pct < 85.0 {
            return Err(StepError::Assertion(format!(
                "{label}: in_tolerance_surface_pct ({:.1}%) must be >= 85%",
                rep.in_tolerance_surface_pct
            )));
        }
    }
    Ok(())
}
