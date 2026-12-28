//! 4th-axis rotary quality, safety, and metrology BDD steps:
//! stepped shaft radial top ceiling, chuck keep-out guard, over-360° wrap overlap warning,
//! cusp-height finishing quality oracle, and per-operation metrology tolerance sweep.

#[cfg(test)]
use chip_cam::GeneratedToolpath;
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, Operation, OperationKind, OperationRotaryMode,
    Rotary4AxisPattern, Rotary4AxisSimParams, RotaryAxialBoundaryConfig, RotaryAxialBoundaryMode,
    RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode, Setup, StockAxis,
    StockConfig, StrategyParams, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::ToolpathCache;
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    builders::{
        geometry::make_centered_rect_sketch,
        tools::{find_starter_ball_endmill, find_starter_flat_endmill},
        world_context::{active_op_mut, active_setup_mut},
    },
    driver::DriverSimSetupRequest,
    registry::{StepError, StepRegistry},
    steps::{
        common::{
            generate_for_project, make_single_setup_project, simulate_project_setup,
            sketch_layer_all,
        },
        params::{RotaryChuckEnd, RotaryChuckIntrusionMode},
    },
    world::BddWorld,
};

use super::{
    state::{CeilingSimMetric, RotaryZoneQualityMetrics, SingleSteppedCeilingState},
    verify::{verify_monotonic_tolerance_coverage, verify_rotary_zone_quality_metrics},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Stepped radial top ceiling (single rotary mode per outline row)
    reg.given(
        "the rotary operation compares full versus lowered outer radial top height",
        given_stepped_radial_top_ceiling_single_mode,
    );
    reg.then(
        "lowering the outer radial top height reduces roughing passes",
        then_stepped_ceiling_reduces_passes,
    );
    reg.then(
        "4th-axis rotary stock simulation stays within configured gouge tolerance",
        then_rotary_sim_within_gouge_tolerance,
    );

    // Chuck keep-out guard (single mode + chuck end per outline row)
    reg.given_param(
        "the rotary chuck is mounted on the {end:RotaryChuckEnd} end",
        given_rotary_chuck_end,
    );
    reg.given_param(
        "the rotary pocket uses {mode:RotaryChuckIntrusionMode} intruding into the rotary chuck",
        given_rotary_pocket_intruding_chuck,
    );

    // Per-op metrology & monotonic tolerance sweep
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

// ── Lowering outer radial top height on stepped rotary shaft (single mode per row) ───────────────

fn given_stepped_radial_top_ceiling_single_mode(world: &mut BddWorld) -> Result<(), StepError> {
    let (setup_idx, op_idx) = world.cursor.require_op_coords()?;
    let op_kind = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.get(op_idx))
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("active rotary ceiling op".to_string()))?;

    let doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let stl = world
        .primary_model_bytes
        .as_ref()
        .map(|(_, b)| b.clone())
        .ok_or_else(|| StepError::MissingState("primary_model_bytes".to_string()))?;
    let ball_6mm = find_starter_ball_endmill(6.0)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 44.0, 0.5);
    let lowered_r = world.rng.f64_step("lowered_top_radius_mm", 16.0, 17.5, 0.5);
    let stepdown = world.rng.f64_step("stepdown_mm", 1.8, 2.2, 0.2);

    let mut setup = Setup::new("setup_ceil", "Stepped Shaft Ceiling", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);
    let _resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve stepped ceiling setup: {e}")))?;

    let groove_boundary = RotaryAxialBoundaryConfig {
        axial_boundary_mode: RotaryAxialBoundaryMode::ExplicitRange,
        explicit_u_start: ParamLength::from_mm(-2.0),
        explicit_u_end: ParamLength::from_mm(7.0),
        ..Default::default()
    };

    let (label, mut op_full) = match op_kind {
        OperationKind::Rotary2Linear => {
            let mut op = Operation::new("op_full", "2Lin Full Top", OperationKind::Rotary2Linear);
            op.tool_id = Some(ball_6mm.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(stepdown);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            if let StrategyParams::Rotary2Linear(p) = op.strategy_mut() {
                p.pattern = RotaryPatternMode::ContinuousSpiral;
                p.stepover = ParamLength::from_mm(2.0);
                p.axial_boundary = groove_boundary;
            }
            ("2-linear lowered ceiling".to_string(), op)
        }
        OperationKind::Rotary4AxisSim => {
            let mut op = Operation::new("op_full", "4Ax Full Top", OperationKind::Rotary4AxisSim);
            op.tool_id = Some(ball_6mm.id.clone());
            op.passes.multiple_depths = true;
            op.passes.max_stepdown = ParamLength::from_mm(stepdown);
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
            op.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
                pattern: Rotary4AxisPattern::SimultaneousSpiral,
                tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
                stepover: ParamLength::from_mm(2.0),
                axial_boundary: groove_boundary,
                ..Default::default()
            }));
            ("4-axis lowered ceiling".to_string(), op)
        }
        other => {
            return Err(StepError::InvalidParameter(format!(
                "stepped radial top ceiling requires rotary-2-linear or rotary-4-axis-sim, got {other:?}"
            )));
        }
    };
    let mut op_low = op_full.clone();
    op_low.id = "op_low".to_string();
    op_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);
    let _ = &mut op_full;

    world.cam_rotary.stepped_ceiling = Some(SingleSteppedCeilingState {
        label,
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_cfg: setup,
        op_full,
        op_low,
        pass_full: 0,
        pass_low: 0,
        proj_low: None,
        cache_low: ToolpathCache::new(8),
        sim_checks: Vec::new(),
    });
    Ok(())
}

pub(super) fn when_gen_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .cam_rotary
        .stepped_ceiling
        .take()
        .ok_or_else(|| StepError::MissingState("stepped_ceiling".to_string()))?;

    let model_ref = Some(("rotary_shaft.stl", st.stl_bytes.as_slice()));
    let mut proj_both = make_single_setup_project(
        "Stepped Ceiling Gen",
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_full.clone(), st.op_low.clone()],
    );
    let mut cache_both = ToolpathCache::new(8);
    let out = generate_for_project(
        world,
        &mut proj_both,
        &st.doc,
        1,
        &mut cache_both,
        model_ref,
    )?;
    if !out.is_ok() {
        return Err(StepError::Execution(format!(
            "gen stepped ceiling failed: {:?}",
            out.errors
        )));
    }
    let empty_files = std::collections::BTreeMap::new();
    let env_both = crate::driver::p54_types::P54QueryEnv {
        project: Some(&proj_both),
        cad_doc: Some(&st.doc),
        primary_model_bytes: model_ref,
        model_files: &empty_files,
        cad_revision: 1,
        toolpath_cache: &cache_both,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let rep_full = world
        .driver
        .query_toolpath_inspection(&env_both, 0, 0, false)?
        .map_err(|e| {
            StepError::Assertion(format!("inspect stepped ceiling op_full failed: {e}"))
        })?;
    let rep_low = world
        .driver
        .query_toolpath_inspection(&env_both, 0, 1, false)?
        .map_err(|e| StepError::Assertion(format!("inspect stepped ceiling op_low failed: {e}")))?;
    world.mark_driver_exercised();

    st.pass_full = rep_full.summary.pass_count;
    st.pass_low = rep_low.summary.pass_count;

    let mut proj_low = make_single_setup_project(
        &st.label,
        model_ref,
        st.setup_cfg.clone(),
        Vec::new(),
        vec![st.tool.clone()],
        vec![st.op_low.clone()],
    );
    let mut cache_low = ToolpathCache::new(8);
    let out_low =
        generate_for_project(world, &mut proj_low, &st.doc, 1, &mut cache_low, model_ref)?;
    if !out_low.is_ok() {
        return Err(StepError::Execution(format!(
            "gen stepped ceiling op_low failed: {:?}",
            out_low.errors
        )));
    }

    st.proj_low = Some(proj_low);
    st.cache_low = cache_low;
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
    let proj_low = st
        .proj_low
        .as_ref()
        .ok_or_else(|| StepError::MissingState("proj_low".to_string()))?;

    st.sim_checks.clear();
    let mut sim_results = Vec::with_capacity(2);
    world.sim_results.clear();
    for engine in [SimEngineKind::Heightmap, SimEngineKind::TriDexel] {
        let mut sim =
            simulate_project_setup(world, proj_low, &st.doc, &st.cache_low, model_ref, engine)?;
        let err_rep = sim.error_report.as_ref().ok_or_else(|| {
            StepError::Assertion(format!(
                "{} ({engine:?}): missing StockErrorReport",
                st.label
            ))
        })?;
        let max_allowed = match engine {
            SimEngineKind::Heightmap => 0.015,
            _ => 0.12,
        };
        st.sim_checks.push(CeilingSimMetric {
            label: format!("{} ({engine:?})", st.label),
            max_gouge_mm: err_rep.max_gouge_mm,
            max_allowed_mm: max_allowed,
        });
        if let Some(full) = sim.full_result.take() {
            world.sim_results = vec![full];
        }
        sim_results.push(sim);
    }
    world.install_project(proj_low.clone());
    world.cad_doc = Some(st.doc.clone());
    world.toolpath_cache = st.cache_low.clone();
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
    if st.pass_low >= st.pass_full {
        return Err(StepError::Assertion(format!(
            "{}: lowered radial top did not reduce passes ({} vs {})",
            st.label, st.pass_low, st.pass_full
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
    if st.sim_checks.len() < 2 {
        return Err(StepError::Assertion(
            "expected both Heightmap and TriDexel ceiling simulation checks to run".to_string(),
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

// ── Chuck keep-out guard (single mode + chuck end per outline row) ───────────────────────────────

fn given_rotary_chuck_end(world: &mut BddWorld, end: RotaryChuckEnd) -> Result<(), StepError> {
    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 24.0, 2.0);
    let setup = active_setup_mut(world)?;
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(40.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = matches!(end, RotaryChuckEnd::PositiveU);
    setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
    Ok(())
}

fn given_rotary_pocket_intruding_chuck(
    world: &mut BddWorld,
    mode: RotaryChuckIntrusionMode,
) -> Result<(), StepError> {
    let setup_idx = world.cursor.require_setup_idx()?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;
    let tool_id = flat_6mm.id.clone();
    let idx_angle = world.rng.f64_step("indexed_angle_deg", 30.0, 270.0, 30.0);
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.5, 2.5, 0.5);

    let (setup_id, chuck_pos) = {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let s = &project.setups[setup_idx];
        (s.id.clone(), s.rotary.chuck_end_positive)
    };
    let x_center = if chuck_pos { 36.0 } else { -36.0 };
    let sk = make_centered_rect_sketch(
        "sk_chuck_hit",
        "Chuck Hit",
        &setup_id,
        x_center,
        0.0,
        14.0,
        14.0,
    );
    {
        let project = world
            .project
            .as_mut()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        project.ensure_tool_embedded(&flat_6mm);
        project.sketches.push(sk);
    }

    let op = active_op_mut(world)?;
    op.tool_id = Some(tool_id);
    op.selections = vec![sketch_layer_all("sk_chuck_hit")];
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.rotary = match mode {
        RotaryChuckIntrusionMode::WrapCylinder => OperationRotaryMode::WrapCylinder {
            wrap_radius: ParamLength::from_mm(20.0),
            axial_offset: ParamLength::from_mm(0.0),
            angle_offset_deg: 0.0,
        },
        RotaryChuckIntrusionMode::Indexed3Plus1 => OperationRotaryMode::Indexed3Plus1 {
            angle_deg: idx_angle,
        },
    };
    world.cam_2d.last_gen_errors.clear();
    Ok(())
}

// ── WrapCylinder > 360° overlap warning ──────────────────────────────────────────────────────────

/// Verifies a wrapped-contour toolpath emitted a full-circumference (`360°`) overlap warning.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_wrap_over_360_warning(tp: &GeneratedToolpath) -> Result<(), StepError> {
    if !tp.warnings.iter().any(|w| w.contains("360°")) {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            tp.warnings
        )));
    }
    Ok(())
}

pub(crate) fn then_wrap_over_360_warns(world: &mut BddWorld) -> Result<(), StepError> {
    let summary = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, 0, Some(0)))?
        .map_err(|e| StepError::Assertion(format!("wrap 360 toolpath summary failed: {e}")))?;
    let op_sum = summary.operations.first().ok_or_else(|| {
        StepError::Assertion("wrap 360 toolpath summary returned 0 operations".to_string())
    })?;
    let has_warn = op_sum.warnings.iter().any(|w| {
        let l = w.to_ascii_lowercase();
        (l.contains("360") || l.contains("circumference")) && l.contains("overlap")
    });
    if !has_warn {
        return Err(StepError::Assertion(format!(
            "expected full-circumference (360°) overlap warning, got: {:?}",
            op_sum.warnings
        )));
    }
    Ok(())
}

// ── Rotary finishing with cusp-height control quality oracle ─────────────────────────────────────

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

    let empty_files = std::collections::BTreeMap::new();
    let model_4ax = Some(("helical_flute.stl", st.stl_4ax.as_slice()));
    let req_4ax = DriverSimSetupRequest::new(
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
    let sim_4ax = world.driver.simulate_setup(req_4ax)?;
    let env_4ax = crate::driver::p54_types::P54QueryEnv {
        project: Some(proj_4ax),
        cad_doc: Some(&st.doc_4ax),
        primary_model_bytes: model_4ax,
        model_files: &empty_files,
        cad_revision: 1,
        toolpath_cache: &st.cache_4ax,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: true,
    };
    let z4_rep = world
        .driver
        .probe_simulated_stock(
            &env_4ax,
            0,
            crate::driver::p54_types::StockCaliperProbe::RotaryUZones {
                zones: vec![chip_stock::RotaryUZoneSpec {
                    u_min_mm: -27.5,
                    u_max_mm: 27.5,
                }],
                tolerance_mm: st.gouge_tol_mm,
            },
        )?
        .map_err(|e| StepError::Assertion(format!("4ax rotary U-zone probe failed: {e}")))?;
    let crate::driver::p54_types::StockCaliperReport::RotaryUZones(rz4) = z4_rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::RotaryUZones for 4ax".into(),
        ));
    };
    let crit4 = sim_4ax
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    st.metrics_4ax = Some(RotaryZoneQualityMetrics {
        critical_count: sim_4ax.critical_error_count,
        critical_summary: crit4,
        sample_count: rz4.sample_count,
        rms_mm: rz4.rms_mm,
        signed_bias_mm: rz4.signed_bias_mm,
        max_gouge_mm: rz4.max_gouge_mm,
        in_tol_pct: rz4.in_tol_pct,
    });

    let model_2lin = Some(("rotary_shaft.stl", st.stl_2lin.as_slice()));
    let req_2lin = DriverSimSetupRequest::new(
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
    let mut sim_2lin = world.driver.simulate_setup(req_2lin)?;
    let env_2lin = crate::driver::p54_types::P54QueryEnv {
        project: Some(proj_2lin),
        cad_doc: Some(&st.doc_2lin),
        primary_model_bytes: model_2lin,
        model_files: &empty_files,
        cad_revision: 1,
        toolpath_cache: &st.cache_2lin,
        sim_results: sim_2lin.full_result.as_slice(),
        tool_library: None,
        project_dir: None,
        has_simulated_setup: true,
    };
    let z2_rep = world
        .driver
        .probe_simulated_stock(
            &env_2lin,
            0,
            crate::driver::p54_types::StockCaliperProbe::RotaryUZones {
                zones: vec![
                    chip_stock::RotaryUZoneSpec {
                        u_min_mm: 0.0,
                        u_max_mm: 5.0,
                    },
                    chip_stock::RotaryUZoneSpec {
                        u_min_mm: 14.0,
                        u_max_mm: 26.0,
                    },
                ],
                tolerance_mm: st.gouge_tol_mm,
            },
        )?
        .map_err(|e| StepError::Assertion(format!("2lin rotary U-zone probe failed: {e}")))?;
    let crate::driver::p54_types::StockCaliperReport::RotaryUZones(rz2) = z2_rep else {
        return Err(StepError::Assertion(
            "expected StockCaliperReport::RotaryUZones for 2lin".into(),
        ));
    };
    let crit2 = sim_2lin
        .diagnostics
        .iter()
        .map(|d| format!("{:?}/{:?}: {}", d.severity, d.kind, d.message))
        .collect::<Vec<_>>()
        .join("; ");
    world.mark_driver_exercised();
    st.metrics_2lin = Some(RotaryZoneQualityMetrics {
        critical_count: sim_2lin.critical_error_count,
        critical_summary: crit2,
        sample_count: rz2.sample_count,
        rms_mm: rz2.rms_mm,
        signed_bias_mm: rz2.signed_bias_mm,
        max_gouge_mm: rz2.max_gouge_mm,
        in_tol_pct: rz2.in_tol_pct,
    });
    world.sim_results.clear();
    if let Some(full) = sim_2lin.full_result.take() {
        world.sim_results.push(full);
    }
    world.install_project(proj_2lin.clone());
    world.cad_doc = Some(st.doc_2lin.clone());
    world.toolpath_cache = st.cache_2lin.clone();
    world.set_primary_model_bytes("rotary_shaft.stl", st.stl_2lin.clone());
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

// ── Rotary stock simulation per-op metrology & monotonic tolerance sweep ─────────────────────────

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
