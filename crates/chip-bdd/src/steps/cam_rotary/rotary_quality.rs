//! 4th-axis rotary quality, safety, and metrology BDD steps:
//! scenarios R6–R10 (stepped shaft radial top ceiling, chuck keep-out guard,
//! over-360° wrap overlap warning, cusp-height finishing quality oracle, and
//! per-operation metrology tolerance sweep).

use chip_cad::{MeshImportOptions, load_mesh_cad_document};
use chip_cam::{
    BoxAnchor27, HeightReference, HeightSpec, MotionRole, Operation, OperationKind,
    OperationRotaryMode, Rotary4AxisPattern, Rotary4AxisSimParams, RotaryAxialBoundaryConfig,
    RotaryAxialBoundaryMode, RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode,
    Setup, StockAxis, StockConfig, StrategyParams, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::{sample_helical_flute_shaft_stl_bytes, sample_rotary_shaft_stl_bytes};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{ModelEntry, ProjectDocument, ToolpathCache, compute_sha256_hex};
use chip_sim::{SetupSimulationResult, SimEngineKind, SimResolution, SimVerificationConfig};

use crate::{
    driver::{DriverSimResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::common::{
        cached_toolpath, find_starter_ball_endmill, find_starter_flat_endmill,
        generate_for_project, make_centered_rect_sketch, make_single_setup_project,
        simulate_project_setup, sketch_layer_all,
    },
    world::BddWorld,
};

use super::{
    state::{
        CeilingSimMetric, ChuckGuardCasesState, RotaryCuspQualityState, RotaryMetrologyState,
        RotaryZoneQualityMetrics, SteppedCeilingState,
    },
    verify::{verify_monotonic_tolerance_coverage, verify_rotary_zone_quality_metrics},
};

pub(super) fn register(reg: &mut StepRegistry) {
    // R6
    reg.given(
        "a 4th-axis rotary setup with a stepped shaft configured with full stock-top and lowered outer radial top heights",
        given_stepped_shaft_ceiling,
    );
    reg.when(
        "I generate the rotary roughing operations at both radial top heights",
        when_gen_stepped_ceiling,
    );
    reg.when(
        "I simulate the lowered radial top height rotary roughing operations",
        when_sim_stepped_ceiling,
    );
    reg.then(
        "lowering the outer radial top height reduces roughing passes for both rotary modes",
        then_stepped_ceiling_reduces_passes,
    );
    reg.then(
        "the lowered radial top height rotary simulations stay within gouge tolerance",
        then_stepped_ceiling_within_gouge_tol,
    );

    // R7
    reg.given(
        "a 4th-axis rotary setup with wrapped and indexed operations intruding into the rotary chuck keep-out zone",
        given_chuck_intruding_wrapped_and_indexed,
    );
    reg.when(
        "I attempt to generate the chuck-intruding wrapped and indexed rotary toolpaths",
        when_attempt_gen_chuck_intruding,
    );
    reg.then(
        "every chuck-intruding rotary operation is rejected with a rotary chuck keep-out error",
        then_chuck_intruding_rejected,
    );

    // R8
    reg.given(
        "a 4th-axis rotary setup with a wrapped 2D operation whose contour width exceeds a full circumference",
        given_wrap_over_360_setup,
    );
    reg.then(
        "the generated wrapped toolpath succeeds and emits a full-circumference overlap warning",
        then_wrap_over_360_warns,
    );

    // R9
    reg.given(
        "4th-axis rotary setups configured for simultaneous and 2-linear-plus-rotary cusp-height finishing",
        given_rotary_cusp_finishing,
    );
    reg.when(
        "I generate the cusp-height rotary finishing toolpaths",
        when_gen_rotary_cusp_finishing,
    );
    reg.when(
        "I simulate the cusp-height rotary finishing setups",
        when_sim_rotary_cusp_finishing,
    );
    reg.then(
        "both rotary finishing simulations stay within gouge and surface accuracy tolerances",
        then_rotary_cusp_finishing_ok,
    );

    // R10
    reg.given(
        "a 4th-axis rotary setup with a 3D shaft target and a rotary turning operation",
        given_rotary_metrology_setup,
    );
    reg.when(
        "I run volumetric rotary stock simulation for the turning setup",
        when_run_rotary_metrology_sim,
    );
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

// ── Scenario R6: Lowering outer radial top height on stepped rotary shaft ────────────────────────

fn given_stepped_shaft_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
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

    let mut op_2l_full =
        Operation::new("op_2l_full", "2Lin Full Top", OperationKind::Rotary2Linear);
    op_2l_full.tool_id = Some(ball_6mm.id.clone());
    op_2l_full.passes.multiple_depths = true;
    op_2l_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_2l_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    if let StrategyParams::Rotary2Linear(p) = op_2l_full.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.stepover = ParamLength::from_mm(2.0);
        p.axial_boundary = groove_boundary.clone();
    }
    let mut op_2l_low = op_2l_full.clone();
    op_2l_low.id = "op_2l_low".to_string();
    op_2l_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    let mut op_4a_full =
        Operation::new("op_4a_full", "4Ax Full Top", OperationKind::Rotary4AxisSim);
    op_4a_full.tool_id = Some(ball_6mm.id.clone());
    op_4a_full.passes.multiple_depths = true;
    op_4a_full.passes.max_stepdown = ParamLength::from_mm(stepdown);
    op_4a_full.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4a_full.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        stepover: ParamLength::from_mm(2.0),
        axial_boundary: groove_boundary,
        ..Default::default()
    }));
    let mut op_4a_low = op_4a_full.clone();
    op_4a_low.id = "op_4a_low".to_string();
    op_4a_low.heights.top = HeightSpec::new(HeightReference::WcsOrigin, lowered_r);

    world.cam_rotary.stepped_ceiling = Some(SteppedCeilingState {
        doc,
        stl_bytes: stl,
        tool: ball_6mm,
        setup_cfg: setup,
        op_2l_full,
        op_2l_low,
        op_4a_full,
        op_4a_low,
        pass_2l_full: 0,
        pass_2l_low: 0,
        pass_4a_full: 0,
        pass_4a_low: 0,
        proj_2l_low: None,
        cache_2l_low: ToolpathCache::new(8),
        proj_4a_low: None,
        cache_4a_low: ToolpathCache::new(8),
        sim_checks: Vec::new(),
    });
    Ok(())
}

fn when_gen_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_sim_stepped_ceiling(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_chuck_intruding_wrapped_and_indexed(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 24.0, 2.0);
    let idx_angle = world.rng.f64_step("indexed_angle_deg", 30.0, 270.0, 30.0);
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.5, 2.5, 0.5);

    let mut cases = Vec::new();
    for (chuck_pos, x_center) in [(false, -36.0), (true, 36.0)] {
        let mut setup = Setup::new("setup_chuck_guard", "Chuck Guard", WorkOffsetSlot::G54);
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
        setup.rotary.chuck_end_positive = chuck_pos;
        setup.rotary.chuck_length = ParamLength::from_mm(chuck_len);
        setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

        let sk = make_centered_rect_sketch(
            "sk_chuck_hit",
            "Chuck Hit",
            &setup.id,
            x_center,
            0.0,
            14.0,
            14.0,
        );
        let sketches = vec![sk];
        let _resolved = setup
            .resolve_with_sketches(&doc, &sketches, DisplayUnit::Millimeter)
            .map_err(|e| StepError::Execution(format!("resolve chuck guard setup: {e}")))?;

        let mut op_wrap = Operation::new("op_wrap_hit", "Wrap Chuck Hit", OperationKind::Pocket2D);
        op_wrap.tool_id = Some(flat_6mm.id.clone());
        op_wrap.selections.push(sketch_layer_all("sk_chuck_hit"));
        op_wrap.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
        op_wrap.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
        op_wrap.rotary = OperationRotaryMode::WrapCylinder {
            wrap_radius: ParamLength::from_mm(20.0),
            axial_offset: ParamLength::from_mm(0.0),
            angle_offset_deg: 0.0,
        };

        let mut op_idx = op_wrap.clone();
        op_idx.id = "op_idx_hit".to_string();
        op_idx.name = "Indexed Chuck Hit".to_string();
        op_idx.rotary = OperationRotaryMode::Indexed3Plus1 {
            angle_deg: idx_angle,
        };

        let end_lbl = if chuck_pos { "+U" } else { "-U" };
        cases.push((
            setup.clone(),
            sketches.clone(),
            op_wrap,
            format!("WrapCylinder ({end_lbl} chuck)"),
        ));
        cases.push((
            setup,
            sketches,
            op_idx,
            format!("Indexed3Plus1 ({end_lbl} chuck)"),
        ));
    }

    world.cam_rotary.chuck_guard_cases = Some(ChuckGuardCasesState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        cases,
        results: Vec::new(),
    });
    Ok(())
}

fn when_attempt_gen_chuck_intruding(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_chuck_intruding_rejected(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_wrap_over_360_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let cad_doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let wrap_r = world.rng.f64_step("wrap_radius_mm", 18.0, 22.0, 1.0);
    let circ = std::f64::consts::TAU * wrap_r;
    let over_factor = world.rng.f64_step("over_wrap_factor", 1.15, 1.35, 0.05);
    let wide_h = circ * over_factor;
    let cut_depth = world.rng.f64_step("cut_depth_mm", 1.2, 2.0, 0.2);

    let mut project = ProjectDocument::new("Over 360 Wrap");
    let sha = compute_sha256_hex(&stl);
    project
        .models
        .push(ModelEntry::new("model_1", "rotary_shaft.stl", &sha));
    world.set_primary_model_bytes("rotary_shaft.stl", stl);
    project.tools.push(flat_6mm.clone());
    let setup = &mut project.setups[0];
    setup.id = "setup_wrap_360".to_string();
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(2.0 * wrap_r),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_end_positive = false;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

    let sk = make_centered_rect_sketch(
        "sk_wide",
        "Over 360 Wrap",
        &setup.id,
        0.0,
        0.0,
        12.0,
        wide_h,
    );
    project.sketches.push(sk);

    let mut op = Operation::new("op_wrap_360", "Wrap Over 360", OperationKind::Pocket2D);
    op.tool_id = Some(flat_6mm.id.clone());
    op.selections.push(sketch_layer_all("sk_wide"));
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -cut_depth);
    op.rotary = OperationRotaryMode::WrapCylinder {
        wrap_radius: ParamLength::from_mm(wrap_r),
        axial_offset: ParamLength::from_mm(0.0),
        angle_offset_deg: 0.0,
    };
    project.setups[0].operations.push(op);

    world.project = Some(project);
    world.cad_doc = Some(cad_doc);
    world.active_setup_idx = 0;
    Ok(())
}

fn then_wrap_over_360_warns(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let ball_6 = find_starter_ball_endmill(6.0)?;
    let cusp = world.rng.f64_step("cusp_height_mm", 0.014, 0.018, 0.002);
    let gouge_tol = world
        .rng
        .f64_step("gouge_tolerance_mm", 0.025, 0.035, 0.005);
    let stock_diam = world.rng.f64_step("stock_diam_mm", 41.5, 43.0, 0.5);
    let chuck_len = world.rng.f64_step("chuck_length_mm", 18.0, 22.0, 2.0);

    let stl_4ax = sample_helical_flute_shaft_stl_bytes();
    let doc_4ax =
        load_mesh_cad_document("helical_flute.stl", &stl_4ax, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load helical flute: {e}")))?;
    let mut setup_4ax = Setup::new("s_4ax_cusp", "4-Axis Quality", WorkOffsetSlot::G54);
    setup_4ax.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_4ax.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_4ax.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup_4ax.rotary.axis = RotaryAxisKind::XAxis;
    setup_4ax.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_4ax.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    let _resolved_4ax = setup_4ax
        .resolve(&doc_4ax, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 4ax cusp setup: {e}")))?;

    let mut op_4ax = Operation::new(
        "op_4ax_fin",
        "4-Axis Helical Finish (Cusp)",
        OperationKind::Rotary4AxisSim,
    );
    op_4ax.tool_id = Some(ball_6.id.clone());
    op_4ax.passes.multiple_depths = false;
    op_4ax.strategy = Some(StrategyParams::Rotary4AxisSim(Rotary4AxisSimParams {
        pattern: Rotary4AxisPattern::SimultaneousSpiral,
        tilt_mode: RotaryTiltMode::SurfaceNormalAutoTilt,
        max_tilt_deg: 18.0,
        tilt_smoothing_window: 3,
        use_cusp_height: true,
        cusp_height: ParamLength::from_mm(cusp),
        stepover: ParamLength::from_mm(1.5),
        axial_boundary: RotaryAxialBoundaryConfig {
            axial_margin_start: ParamLength::from_mm(11.0),
            axial_margin_end: ParamLength::from_mm(11.0),
            ..Default::default()
        },
        ..Default::default()
    }));

    let stl_2lin = sample_rotary_shaft_stl_bytes();
    let doc_2lin =
        load_mesh_cad_document("rotary_shaft.stl", &stl_2lin, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let mut setup_2lin = Setup::new("s_2lin_cusp", "2-Linear Quality", WorkOffsetSlot::G54);
    setup_2lin.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    setup_2lin.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(stock_diam),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    setup_2lin.rotary.mode = RotaryDriveMode::TwoLinearPlusRotary;
    setup_2lin.rotary.axis = RotaryAxisKind::XAxis;
    setup_2lin.rotary.chuck_length = ParamLength::from_mm(chuck_len);
    setup_2lin.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    let _resolved_2lin = setup_2lin
        .resolve(&doc_2lin, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve 2lin cusp setup: {e}")))?;

    let mut op_2lin = Operation::new(
        "op_2lin_fin",
        "Rotary 2-Linear Finish (Cusp)",
        OperationKind::Rotary2Linear,
    );
    op_2lin.tool_id = Some(ball_6.id.clone());
    op_2lin.passes.multiple_depths = false;
    if let StrategyParams::Rotary2Linear(p) = op_2lin.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(cusp);
        p.stepover = ParamLength::from_mm(1.5);
        p.axial_boundary.axial_margin_start = ParamLength::from_mm(34.0);
        p.axial_boundary.axial_margin_end = ParamLength::from_mm(8.0);
    }

    world.cam_rotary.rotary_cusp_quality = Some(RotaryCuspQualityState {
        doc_4ax,
        stl_4ax,
        doc_2lin,
        stl_2lin,
        tool: ball_6,
        setup_4ax_cfg: setup_4ax,
        setup_2lin_cfg: setup_2lin,
        op_4ax,
        op_2lin,
        gouge_tol_mm: gouge_tol,
        proj_4ax: None,
        cache_4ax: ToolpathCache::new(8),
        proj_2lin: None,
        cache_2lin: ToolpathCache::new(8),
        metrics_4ax: None,
        metrics_2lin: None,
    });
    Ok(())
}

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

fn when_gen_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_sim_rotary_cusp_finishing(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_rotary_metrology_setup(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = sample_rotary_shaft_stl_bytes();
    let doc = load_mesh_cad_document("rotary_shaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load rotary shaft: {e}")))?;
    let flat_6mm = find_starter_flat_endmill(5.5, 6.5)?;

    let stock_diam = world.rng.f64_step("stock_diam_mm", 42.0, 46.0, 1.0);
    let cut_r = world.rng.f64_step("turn_radius_mm", 18.5, 19.5, 0.5);
    let tight_tol = world.rng.f64_step("tight_tol_mm", 0.01, 0.02, 0.005);
    let loose_tol = world.rng.f64_step("loose_tol_mm", 3.0, 6.0, 1.0);

    let mut setup = Setup::new("s_shaft_err", "Rotary Shaft Error", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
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
    let _resolved = setup
        .resolve(&doc, DisplayUnit::Millimeter)
        .map_err(|e| StepError::Execution(format!("resolve metrology setup: {e}")))?;

    let mut b = ToolpathBuilder::new("op_turn");
    b.rotary_rapid_to(DVec3::new(-10.0, 0.0, 30.0), 0.0);
    b.rotary_linear_to(
        DVec3::new(-10.0, 0.0, cut_r),
        0.0,
        400.0,
        cut_r,
        MotionRole::Plunge,
    );
    b.rotary_linear_to(
        DVec3::new(10.0, 0.0, cut_r),
        360.0,
        800.0,
        cut_r,
        MotionRole::Cut,
    );
    b.rotary_rapid_to(DVec3::new(10.0, 0.0, 30.0), 360.0);
    let tp = b.finish();

    world.cam_rotary.rotary_metrology = Some(RotaryMetrologyState {
        doc,
        stl_bytes: stl,
        tool: flat_6mm,
        setup_cfg: setup,
        toolpath: tp,
        op_name: "Rotary Rough".to_string(),
        tight_tol_mm: tight_tol,
        loose_tol_mm: loose_tol,
        proj: None,
        report: None,
        tight_report: None,
        loose_report: None,
    });
    Ok(())
}

fn when_run_rotary_metrology_sim(world: &mut BddWorld) -> Result<(), StepError> {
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
