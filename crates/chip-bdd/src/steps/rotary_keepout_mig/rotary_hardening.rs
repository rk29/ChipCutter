//! Phase 32 (M120–M123) 4th-axis rotary hardening BDD steps across all 3 drivers
//! (`InProcessDriver`, `CliDriver`, `GuiDriver`):
//! - Box-stock rotary roughing from circumscribed corner radius + stock-aware skipping + crest skimming,
//! - Off-axis / eccentric simultaneous 4-axis finishing reaching undersides cleanly in Tri-Dexel,
//! - Rotary Machinability Advisor radial depth + preceding-op allowance + cycle-time parity,
//! - Off-axis polar centerline-void warning + part-window vs. holding-stub metrology.

use std::f64::consts::{PI, TAU};

use chip_cad::{MeshImportOptions, encode_binary_stl, load_mesh_cad_document};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, GeneratedToolpath, HeightReference,
    HeightSpec, MachinabilitySeverity, MotionRole, Operation, OperationKind, Rotary4AxisPattern,
    RotaryAxialBoundaryMode, RotaryAxisKind, RotaryDriveMode, RotaryPatternMode, RotaryTiltMode,
    Setup, StockAxis, StockConfig, StrategyParams, ToolContainmentMode, ToolpathBuilder,
    WcsOriginMode, WorkOffsetSlot, toolpath::SegmentMotion3D,
};
use chip_fixtures::sample_helical_flute_shaft_stl_bytes;
use chip_machines::builtin_carvera_air_machine;
use chip_math::{DVec3, ParamLength};
use chip_project::ToolpathCache;
use chip_sim::{SimEngineKind, SimIssueKind, SimResolution, SimSeverity, SimVerificationConfig};
use chip_tools::{
    ALUMINUM_6061_T6_ID, CutterGeometry, ProjectMaterialSelection, Tool, ToolId,
    default_starter_tool_library,
};

use crate::{
    driver::{DriverKind, DriverRayProbeResult, DriverSimSetupRequest},
    registry::{StepError, StepRegistry},
    steps::common::{
        find_starter_ball_endmill, find_starter_flat_endmill, generate_for_project,
        make_single_setup_project,
    },
    world::BddWorld,
};

use super::{
    fixtures::simulate_project_setup,
    state::{
        RotaryAdvisorParityState, RotaryBoxStockState, RotaryOffAxisMetrologyState,
        RotaryOffAxisReachState,
    },
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Phase 32 — M120: Box-stock rotary corner safety & stock-aware skipping
    reg.given(
        "a 4th-axis rotary setup with an eccentric crankshaft inside rectangular box stock configured for multi-depth continuous spiral roughing",
        given_box_stock_rotary_roughing,
    );
    reg.when(
        "I generate box-stock rotary roughing toolpaths and simulate them in volumetric Tri-Dexel mode",
        when_gen_sim_box_stock_rotary,
    );
    reg.then(
        "the first roughing cut starts within one stepdown of the circumscribed corner radius with stock-aware turn skipping, bounded plunges, and zero Tri-Dexel collisions",
        then_box_stock_rotary_ok,
    );

    // Phase 32 — M121: Off-axis eccentric simultaneous 4-axis finishing
    reg.given(
        "a simultaneous 4th-axis setup with an eccentric multi-throw crankshaft inside box stock configured for roughing followed by ball-nose auto-tilt finishing",
        given_offaxis_eccentric_finishing,
    );
    reg.when(
        "I generate the eccentric rotary roughing and finishing toolpaths and verify undersides with volumetric Tri-Dexel simulation",
        when_gen_sim_offaxis_eccentric,
    );
    reg.then(
        "the simultaneous 4-axis finish pass dips below centerline with lateral reach and Tri-Dexel simulation confirms zero collisions, gouges within tolerance, and clean eccentric undersides",
        then_offaxis_eccentric_ok,
    );

    // Phase 32 — M122: Rotary Machinability Advisor + cycle-time parity
    reg.given(
        "a rotary setup configured to test Machinability Advisor radial depth and preceding roughing allowance alongside a rotary cycle-time parity setup",
        given_rotary_advisor_and_parity,
    );
    reg.when(
        "I evaluate rotary Machinability Advisor findings, apply recommended fixes, and compare generated rotary cycle time against simulation",
        when_eval_rotary_advisor_and_parity,
    );
    reg.then(
        "the preceded finishing pass has zero critical advisor findings, fixing an unroughed finishing pass enables multiple depths, and generated rotary cycle time matches simulation within ten percent",
        then_rotary_advisor_and_parity_ok,
    );

    // Phase 32 — M123: Polar centerline-void warning + part-window vs. holding-stub metrology
    reg.given(
        "an eccentric rotary part for polar centerline-void diagnostics and a turned shaft with an unmachined chuck holding stub inside box stock",
        given_offaxis_warning_and_stub_metrology,
    );
    reg.when(
        "I run polar cylindrical and volumetric Tri-Dexel rotary simulations across both setups",
        when_run_offaxis_warning_and_stub_metrology,
    );
    reg.then(
        "polar simulation emits a non-critical centerline-void warning recommending Tri-Dexel while Tri-Dexel emits none, and stubbed-shaft metrology separates holding-stub volume from part surface accuracy",
        then_offaxis_warning_and_stub_metrology_ok,
    );
}

// ── Geometry & tool builders ────────────────────────────────────────────────────────────────────

fn build_box_crankshaft_stl() -> Vec<u8> {
    let profile: &[(f64, f64, f64, f64)] = &[
        (-26.0, 0.0, 0.0, 8.0),
        (-18.0, 0.0, 0.0, 8.0),
        (-18.0, 0.0, 2.0, 16.0),
        (-12.0, 0.0, 2.0, 16.0),
        (-12.0, 0.0, 9.0, 5.0),
        (-2.0, 0.0, 9.0, 5.0),
        (-2.0, 0.0, 0.0, 16.0),
        (2.0, 0.0, 0.0, 16.0),
        (2.0, 0.0, -9.0, 5.0),
        (12.0, 0.0, -9.0, 5.0),
        (12.0, 0.0, -2.0, 16.0),
        (18.0, 0.0, -2.0, 16.0),
        (18.0, 0.0, 0.0, 8.0),
        (26.0, 0.0, 0.0, 8.0),
    ];
    let n_seg = 48usize;
    let rings: Vec<Vec<DVec3>> = profile
        .iter()
        .map(|&(x, cy, cz, r)| {
            (0..n_seg)
                .map(|i| {
                    let ang = TAU * (i as f64) / (n_seg as f64);
                    DVec3::new(x, cy + r * ang.cos(), cz + r * ang.sin())
                })
                .collect()
        })
        .collect();
    let mut tris = Vec::new();
    for s in 0..(rings.len() - 1) {
        let ra = &rings[s];
        let rb = &rings[s + 1];
        for i in 0..n_seg {
            let j = (i + 1) % n_seg;
            tris.push([ra[i], ra[j], rb[j]]);
            tris.push([ra[i], rb[j], rb[i]]);
        }
    }
    let first = profile[0];
    let last = profile[profile.len() - 1];
    let c0 = DVec3::new(first.0, first.1, first.2);
    let c1 = DVec3::new(last.0, last.1, last.2);
    for i in 0..n_seg {
        let j = (i + 1) % n_seg;
        tris.push([c0, rings[0][j], rings[0][i]]);
        tris.push([c1, rings[rings.len() - 1][i], rings[rings.len() - 1][j]]);
    }
    encode_binary_stl("bdd_box_crankshaft", &tris)
}

fn circle_ring_dvec(x: f64, cz: f64, r: f64, n_seg: usize) -> Vec<DVec3> {
    (0..n_seg)
        .map(|i| {
            let ang = TAU * (i as f64) / (n_seg as f64);
            DVec3::new(x, r * ang.cos(), cz + r * ang.sin())
        })
        .collect()
}

fn stadium_ring_dvec(x: f64, z_half_span: f64, r: f64, n_seg: usize) -> Vec<DVec3> {
    let half = n_seg / 2;
    let mut pts = Vec::with_capacity(n_seg);
    for i in 0..n_seg {
        if i < half {
            let ang = ((i as f64) / (half as f64)) * PI;
            pts.push(DVec3::new(x, r * ang.cos(), z_half_span + r * ang.sin()));
        } else {
            let ang = PI + (((i - half) as f64) / ((n_seg - half) as f64)) * PI;
            pts.push(DVec3::new(x, r * ang.cos(), -z_half_span + r * ang.sin()));
        }
    }
    pts
}

fn build_eccentric_throw_crankshaft_stl() -> Vec<u8> {
    let n_seg = 64usize;
    let rings: Vec<Vec<DVec3>> = vec![
        circle_ring_dvec(8.0, -10.0, 7.5, n_seg),
        circle_ring_dvec(18.0, -10.0, 7.5, n_seg),
        stadium_ring_dvec(18.0, 10.0, 8.0, n_seg),
        stadium_ring_dvec(24.0, 10.0, 8.0, n_seg),
        circle_ring_dvec(24.0, 10.0, 7.5, n_seg),
        circle_ring_dvec(44.0, 10.0, 7.5, n_seg),
        stadium_ring_dvec(44.0, 10.0, 8.0, n_seg),
        stadium_ring_dvec(50.0, 10.0, 8.0, n_seg),
        circle_ring_dvec(50.0, -10.0, 7.5, n_seg),
        circle_ring_dvec(60.0, -10.0, 7.5, n_seg),
    ];
    let mut tris = Vec::new();
    for s in 0..(rings.len() - 1) {
        let ra = &rings[s];
        let rb = &rings[s + 1];
        for i in 0..n_seg {
            let j = (i + 1) % n_seg;
            tris.push([ra[i], ra[j], rb[j]]);
            tris.push([ra[i], rb[j], rb[i]]);
        }
    }
    let c0 = DVec3::new(8.0, 0.0, -10.0);
    let c1 = DVec3::new(60.0, 0.0, -10.0);
    for i in 0..n_seg {
        let j = (i + 1) % n_seg;
        tris.push([c0, rings[0][j], rings[0][i]]);
        tris.push([c1, rings[rings.len() - 1][i], rings[rings.len() - 1][j]]);
    }
    encode_binary_stl("bdd_eccentric_crankshaft", &tris)
}

fn push_x_cylinder_tris(
    tris: &mut Vec<[DVec3; 3]>,
    x_min: f64,
    x_max: f64,
    cy: f64,
    cz: f64,
    radius: f64,
    segs: usize,
) {
    let c0 = DVec3::new(x_min, cy, cz);
    let c1 = DVec3::new(x_max, cy, cz);
    for i in 0..segs {
        let a0 = TAU * (i as f64) / (segs as f64);
        let a1 = TAU * ((i + 1) % segs) as f64 / (segs as f64);
        let p00 = DVec3::new(x_min, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p01 = DVec3::new(x_min, cy + radius * a1.cos(), cz + radius * a1.sin());
        let p10 = DVec3::new(x_max, cy + radius * a0.cos(), cz + radius * a0.sin());
        let p11 = DVec3::new(x_max, cy + radius * a1.cos(), cz + radius * a1.sin());
        tris.push([p00, p10, p11]);
        tris.push([p00, p11, p01]);
        tris.push([c0, p01, p00]);
        tris.push([c1, p10, p11]);
    }
}

fn make_flat_3175_tool(id: &str, tool_number: u32) -> Result<Tool, StepError> {
    let lib = default_starter_tool_library();
    let mut t = lib
        .tools
        .iter()
        .find(|tool| matches!(tool.geometry, CutterGeometry::FlatEndmill { .. }))
        .ok_or_else(|| StepError::Execution("starter library missing flat endmill".to_string()))?
        .clone();
    t.id = ToolId(id.to_string());
    t.tool_number = tool_number;
    t.name = "3.175mm Flat Endmill".to_string();
    t.stickout_length_mm = 30.0;
    t.geometry = CutterGeometry::FlatEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 24.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 3.175,
        flutes: 3,
    };
    Ok(t)
}

fn make_ball_3175_tool(id: &str, tool_number: u32) -> Result<Tool, StepError> {
    let lib = default_starter_tool_library();
    let mut t = lib
        .tools
        .iter()
        .find(|tool| matches!(tool.geometry, CutterGeometry::BallEndmill { .. }))
        .ok_or_else(|| StepError::Execution("starter library missing ball endmill".to_string()))?
        .clone();
    t.id = ToolId(id.to_string());
    t.tool_number = tool_number;
    t.name = "3.175mm Ball Endmill".to_string();
    t.stickout_length_mm = 30.0;
    t.geometry = CutterGeometry::BallEndmill {
        diameter_mm: 3.175,
        flute_length_mm: 24.0,
        overall_length_mm: 50.0,
        shank_diameter_mm: 3.175,
        flutes: 2,
    };
    Ok(t)
}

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

// ── Scenario 1 (M120): Box-stock rotary roughing ────────────────────────────────────────────────

fn given_box_stock_rotary_roughing(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = build_box_crankshaft_stl();
    let doc = load_mesh_cad_document("box_crankshaft.stl", &stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load box crankshaft: {e}")))?;
    let tool = make_flat_3175_tool("t_flat_box_rot", 1)?;

    let max_stepdown = world.rng.f64_step("box_stepdown_mm", 1.8, 2.2, 0.2);
    let stepover = world.rng.f64_step("box_stepover_mm", 2.0, 2.4, 0.2);
    let r_stock = 20.0_f64.hypot(20.0);

    let make_setup = |id: &str, mode: RotaryDriveMode| {
        let mut s = Setup::new(id, "Box Stock Rotary Crankshaft", WorkOffsetSlot::G54);
        s.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        s.stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(60.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::CenterZ,
        };
        s.rotary.mode = mode;
        s.rotary.axis = RotaryAxisKind::XAxis;
        s.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        s
    };

    let mut op_2l = Operation::new(
        "op_box_2l",
        "Box Rough 2-Linear",
        OperationKind::Rotary2Linear,
    );
    op_2l.tool_id = Some(tool.id.clone());
    op_2l.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_2l.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_2l.passes.multiple_depths = true;
    op_2l.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op_2l.passes.even_stepdowns = false;
    if let StrategyParams::Rotary2Linear(p) = op_2l.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    let mut op_4a = Operation::new(
        "op_box_4a",
        "Box Rough 4-Axis Sim",
        OperationKind::Rotary4AxisSim,
    );
    op_4a.tool_id = Some(tool.id.clone());
    op_4a.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_4a.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_4a.passes.multiple_depths = true;
    op_4a.passes.max_stepdown = ParamLength::from_mm(max_stepdown);
    op_4a.passes.even_stepdowns = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_4a.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 12.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.use_cusp_height = false;
        p.stepover = ParamLength::from_mm(stepover);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    world.rotary_keepout_mig.rotary_box_stock = Some(RotaryBoxStockState {
        doc,
        stl_bytes: stl,
        tool,
        setup_2l: make_setup("s_box_2l", RotaryDriveMode::TwoLinearPlusRotary),
        setup_4a: make_setup("s_box_4a", RotaryDriveMode::Simultaneous4Axis),
        op_2l,
        op_4a,
        r_stock_mm: r_stock,
        max_stepdown_mm: max_stepdown,
        stepover_mm: stepover,
        first_cut_z_2l: 0.0,
        first_cut_z_4a: 0.0,
        turns_2l: 0.0,
        turns_4a: 0.0,
        plunges_2l: 0,
        plunges_4a: 0,
        sim_critical_count: 0,
        sim_removed_mm3: 0.0,
    });
    Ok(())
}

fn when_gen_sim_box_stock_rotary(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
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

    let sim_2l = simulate_project_setup(
        world,
        &proj_2l,
        &st.doc,
        &cache_2l,
        model_ref,
        SimEngineKind::TriDexel,
    )?;
    st.sim_critical_count = sim_2l.critical_error_count;
    st.sim_removed_mm3 = sim_2l.removed_volume_mm3;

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

    world.mark_driver_exercised();
    world.rotary_keepout_mig.rotary_box_stock = Some(st);
    Ok(())
}

fn then_box_stock_rotary_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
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
    if st.sim_critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "Box-stock Tri-Dexel simulation reported {} critical errors",
            st.sim_critical_count
        )));
    }
    if st.sim_removed_mm3 <= 40_000.0 {
        return Err(StepError::Assertion(format!(
            "Box-stock Tri-Dexel expected > 40,000 mm³ removed, got {:.1} mm³",
            st.sim_removed_mm3
        )));
    }
    Ok(())
}

// ── Scenario 2 (M121): Off-axis eccentric simultaneous 4-axis finishing ─────────────────────────

fn given_offaxis_eccentric_finishing(world: &mut BddWorld) -> Result<(), StepError> {
    let stl = build_eccentric_throw_crankshaft_stl();
    let doc = load_mesh_cad_document(
        "eccentric_crankshaft.stl",
        &stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load eccentric crankshaft: {e}")))?;
    let rough_tool = make_flat_3175_tool("t_flat_ecc", 1)?;
    let finish_tool = make_ball_3175_tool("t_ball_ecc", 2)?;

    let cusp = world.rng.f64_step("ecc_cusp_mm", 0.04, 0.05, 0.005);
    let rough_stepdown = world.rng.f64_step("ecc_rough_stepdown_mm", 3.0, 3.6, 0.3);

    let mut setup = Setup::new(
        "s_ecc_4ax",
        "Eccentric Crankshaft 4-Axis",
        WorkOffsetSlot::G54,
    );
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(40.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
            dx: ParamLength::from_mm(8.0),
            dy: ParamLength::from_mm(12.0),
        },
        z_align: FixedBoxZAlign::CenterZ,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);

    let mut op_rough = Operation::new(
        "op_ecc_rough",
        "Crankshaft Rough",
        OperationKind::Rotary2Linear,
    );
    op_rough.tool_id = Some(rough_tool.id.clone());
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(rough_stepdown);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.4);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.4);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.pattern = RotaryPatternMode::ContinuousSpiral;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.stepover = ParamLength::from_mm(2.2);
        p.use_cusp_height = false;
    }

    let mut op_finish = Operation::new(
        "op_ecc_finish",
        "Crankshaft 4-Axis Finish",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(finish_tool.id.clone());
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_finish.passes.multiple_depths = false;
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.pattern = Rotary4AxisPattern::SimultaneousSpiral;
        p.tilt_mode = RotaryTiltMode::SurfaceNormalAutoTilt;
        p.max_tilt_deg = 20.0;
        p.axial_boundary.axial_boundary_mode = RotaryAxialBoundaryMode::ModelBounds;
        p.axial_boundary.axial_containment = ToolContainmentMode::ToolCenterOnBoundary;
        p.use_cusp_height = true;
        p.cusp_height = ParamLength::from_mm(cusp);
        p.smoothing_tolerance = ParamLength::from_mm(0.008);
    }

    world.rotary_keepout_mig.rotary_offaxis_reach = Some(RotaryOffAxisReachState {
        doc,
        stl_bytes: stl,
        rough_tool,
        finish_tool,
        setup_rough: setup.clone(),
        setup_finish: setup,
        op_rough,
        op_finish,
        min_finish_z: 0.0,
        max_abs_finish_y: 0.0,
        sim_critical_count: 0,
        max_gouge_mm: 0.0,
        crankpin_underside_excess_mm: 0.0,
        left_journal_underside_excess_mm: 0.0,
        right_journal_underside_excess_mm: 0.0,
    });
    Ok(())
}

fn when_gen_sim_offaxis_eccentric(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_offaxis_reach
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_reach".to_string()))?;

    let model_ref = Some(("eccentric_crankshaft.stl", st.stl_bytes.as_slice()));
    let mut proj = make_single_setup_project(
        "Eccentric 4-Axis Reach",
        model_ref,
        st.setup_finish.clone(),
        Vec::new(),
        vec![st.rough_tool.clone(), st.finish_tool.clone()],
        vec![st.op_rough.clone(), st.op_finish.clone()],
    );
    let mut cache = ToolpathCache::new(8);
    let out = generate_for_project(world, &mut proj, &st.doc, 1, &mut cache, model_ref)?;
    if !out.is_ok() {
        return Err(StepError::Execution(format!(
            "eccentric rotary gen failed: {:?}",
            out.errors
        )));
    }
    let (_, tp_finish) = cache
        .get_for_operation(&proj, 0, 1, 1)
        .ok_or_else(|| StepError::MissingState("tp_finish".to_string()))?;
    st.min_finish_z = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.z.min(s.end_wcs.z))
        .fold(f64::INFINITY, f64::min);
    st.max_abs_finish_y = tp_finish
        .segments_wcs
        .iter()
        .map(|s| s.start_wcs.y.abs().max(s.end_wcs.y.abs()))
        .fold(0.0_f64, f64::max);

    let mut req = DriverSimSetupRequest::new(
        &proj,
        0,
        &st.doc,
        1,
        &cache,
        model_ref,
        SimResolution::Standard,
        SimEngineKind::TriDexel,
        SimVerificationConfig::default(),
    );
    req.probe_rays = vec![
        (DVec3::new(34.0, 0.0, -25.0), DVec3::Z),
        (DVec3::new(13.0, 0.0, -25.0), DVec3::Z),
        (DVec3::new(55.0, 0.0, -25.0), DVec3::Z),
    ];
    let sim = world.driver.simulate_setup(req)?;
    let err_rep = sim.error_report.as_ref().ok_or_else(|| {
        StepError::Assertion("eccentric Tri-Dexel missing error_report".to_string())
    })?;
    if sim.ray_probes.len() != 3 {
        return Err(StepError::Assertion(format!(
            "expected 3 underside ray probes, got {}",
            sim.ray_probes.len()
        )));
    }
    st.sim_critical_count = sim.critical_error_count;
    st.max_gouge_mm = err_rep.max_gouge_mm;
    st.crankpin_underside_excess_mm = underside_excess_from_z_ray(&sim.ray_probes[0], 10.0, 7.5);
    st.left_journal_underside_excess_mm =
        underside_excess_from_z_ray(&sim.ray_probes[1], -10.0, 7.5);
    st.right_journal_underside_excess_mm =
        underside_excess_from_z_ray(&sim.ray_probes[2], -10.0, 7.5);

    world.mark_driver_exercised();
    world.rotary_keepout_mig.rotary_offaxis_reach = Some(st);
    Ok(())
}

fn then_offaxis_eccentric_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_offaxis_reach
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_reach".to_string()))?;

    if st.min_finish_z >= -1.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must dip below centerline (< -1.0 mm), got {:.3} mm",
            st.min_finish_z
        )));
    }
    if st.max_abs_finish_y <= 2.0 {
        return Err(StepError::Assertion(format!(
            "ball-nose finish pass must shift laterally (> 2.0 mm), got {:.3} mm",
            st.max_abs_finish_y
        )));
    }
    if st.sim_critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "eccentric crankshaft Tri-Dexel reported {} critical errors",
            st.sim_critical_count
        )));
    }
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
                "{label} excess {:.3} mm exceeded 0.10 mm",
                excess
            )));
        }
    }
    Ok(())
}

// ── Scenario 3 (M122): Rotary Machinability Advisor & Cycle-Time Parity ─────────────────────────

fn given_rotary_advisor_and_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let machine = builtin_carvera_air_machine();
    let flat_tool = make_flat_3175_tool("t_flat_adv_rot", 1)?;
    let ball_tool = make_ball_3175_tool("t_ball_adv_rot", 2)?;

    let stock_diam = world.rng.f64_step("adv_rot_diam_mm", 36.0, 40.0, 2.0);
    let parity_stepover = world.rng.f64_step("parity_stepover_mm", 4.0, 5.0, 0.5);

    let make_rotary_setup = |id: &str| {
        let mut s = Setup::new(id, "Rotary Advisor Setup", WorkOffsetSlot::G54);
        s.wcs.origin = WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27::VOLUMETRIC_CENTER,
        };
        s.stock = StockConfig::FixedCylinder {
            axis: StockAxis::X,
            diameter: ParamLength::from_mm(stock_diam),
            length: ParamLength::from_mm(80.0),
            axial_top_offset: ParamLength::from_mm(0.0),
        };
        s.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        s.rotary.axis = RotaryAxisKind::XAxis;
        s.rotary.clearance_radial_offset = ParamLength::from_mm(10.0);
        s
    };

    let mut op_rough = Operation::new("op_adv_rough", "Rotary Rough", OperationKind::Rotary2Linear);
    op_rough.tool_id = Some(flat_tool.id.clone());
    op_rough.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_rough.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_rough.passes.multiple_depths = true;
    op_rough.passes.max_stepdown = ParamLength::from_mm(0.45);
    op_rough.passes.stock_to_leave_radial = ParamLength::from_mm(0.35);
    op_rough.passes.stock_to_leave_axial = ParamLength::from_mm(0.35);
    op_rough.feed_overrides.spindle_rpm = Some(12_000.0);
    op_rough.feed_overrides.cutting_feed_mm_min = Some(500.0);
    if let StrategyParams::Rotary2Linear(p) = op_rough.strategy_mut() {
        p.stepover = ParamLength::from_mm(1.0);
        p.use_cusp_height = false;
    }

    let mut op_finish = Operation::new(
        "op_adv_finish",
        "Rotary Finish",
        OperationKind::Rotary4AxisSim,
    );
    op_finish.tool_id = Some(ball_tool.id.clone());
    op_finish.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_finish.heights.bottom = HeightSpec::new(HeightReference::WcsOrigin, 0.0);
    op_finish.passes.multiple_depths = false;
    op_finish.feed_overrides.spindle_rpm = Some(12_000.0);
    op_finish.feed_overrides.cutting_feed_mm_min = Some(600.0);
    if let StrategyParams::Rotary4AxisSim(p) = op_finish.strategy_mut() {
        p.stepover = ParamLength::from_mm(0.6);
        p.use_cusp_height = false;
    }

    // Cycle-time parity project (helical flute shaft + single Rotary2Linear op)
    let parity_stl = sample_helical_flute_shaft_stl_bytes();
    let parity_doc = load_mesh_cad_document(
        "helical_flute_parity.stl",
        &parity_stl,
        &MeshImportOptions::default(),
    )
    .map_err(|e| StepError::Execution(format!("load helical flute parity: {e}")))?;
    let parity_model_ref = Some(("helical_flute_parity.stl", parity_stl.as_slice()));

    let mut proj_preceded = make_single_setup_project(
        "Rotary Advisor Preceded",
        parity_model_ref,
        make_rotary_setup("s_prec"),
        Vec::new(),
        vec![flat_tool, ball_tool.clone()],
        vec![op_rough, op_finish.clone()],
    );
    proj_preceded.machine_id = Some(machine.id.clone());
    proj_preceded.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));

    let mut proj_unroughed = make_single_setup_project(
        "Rotary Advisor Unroughed",
        parity_model_ref,
        make_rotary_setup("s_unr"),
        Vec::new(),
        vec![ball_tool],
        vec![op_finish],
    );
    proj_unroughed.machine_id = Some(machine.id.clone());
    proj_unroughed.workpiece_material =
        Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));

    let ball_6 = find_starter_ball_endmill(6.0)?;

    let mut s_par = Setup::new("s_rot_parity", "Rotary Parity Setup", WorkOffsetSlot::G54);
    s_par.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::VOLUMETRIC_CENTER,
    };
    s_par.stock = StockConfig::FixedCylinder {
        axis: StockAxis::X,
        diameter: ParamLength::from_mm(42.0),
        length: ParamLength::from_mm(80.0),
        axial_top_offset: ParamLength::from_mm(0.0),
    };
    s_par.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    s_par.rotary.axis = RotaryAxisKind::XAxis;
    s_par.rotary.clearance_radial_offset = ParamLength::from_mm(12.0);

    let mut op_par = Operation::new("op_rot_par", "Rotary Parity", OperationKind::Rotary2Linear);
    op_par.tool_id = Some(ball_6.id.clone());
    op_par.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op_par.heights.bottom = HeightSpec::new(HeightReference::ModelBottom, 0.0);
    op_par.passes.multiple_depths = true;
    op_par.passes.max_stepdown = ParamLength::from_mm(4.0);
    if let StrategyParams::Rotary2Linear(p) = op_par.strategy_mut() {
        p.stepover = ParamLength::from_mm(parity_stepover);
        p.use_cusp_height = false;
    }

    let parity_proj = make_single_setup_project(
        "Rotary Cycle Time Parity",
        Some(("helical_flute_parity.stl", parity_stl.as_slice())),
        s_par,
        Vec::new(),
        vec![ball_6],
        vec![op_par],
    );

    world.rotary_keepout_mig.rotary_advisor_parity = Some(RotaryAdvisorParityState {
        machine,
        proj_preceded,
        proj_unroughed,
        parity_doc,
        parity_stl,
        parity_proj,
        rep_preceded: None,
        rep_unroughed_before: None,
        rep_unroughed_after: None,
        unroughed_multi_depths_after: false,
        est_time_sec: 0.0,
        sim_time_sec: 0.0,
    });
    Ok(())
}

fn when_eval_rotary_advisor_and_parity(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
        .rotary_advisor_parity
        .take()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;

    let model_ref = Some(("helical_flute_parity.stl", st.parity_stl.as_slice()));

    let prec_out = world.driver.apply_machinability_fixes(
        &mut st.proj_preceded,
        &st.machine,
        Some(&st.parity_doc),
        model_ref,
        false,
    )?;
    st.rep_preceded = Some(prec_out.before);

    let fix_out = world.driver.apply_machinability_fixes(
        &mut st.proj_unroughed,
        &st.machine,
        Some(&st.parity_doc),
        model_ref,
        true,
    )?;
    st.rep_unroughed_before = Some(fix_out.before);
    st.rep_unroughed_after = Some(fix_out.after);
    st.unroughed_multi_depths_after = st.proj_unroughed.setups[0].operations[0]
        .passes
        .multiple_depths;

    let mut cache = ToolpathCache::new(8);
    let out = generate_for_project(
        world,
        &mut st.parity_proj,
        &st.parity_doc,
        1,
        &mut cache,
        model_ref,
    )?;
    if !out.is_ok() {
        return Err(StepError::Execution(format!(
            "rotary parity gen failed: {:?}",
            out.errors
        )));
    }
    let (_, tp) = cache
        .get_for_operation(&st.parity_proj, 0, 0, 1)
        .ok_or_else(|| StepError::MissingState("tp_parity".to_string()))?;
    st.est_time_sec = tp.stats.total_est_time_sec;

    let sim = simulate_project_setup(
        world,
        &st.parity_proj,
        &st.parity_doc,
        &cache,
        model_ref,
        SimEngineKind::Heightmap,
    )?;
    st.sim_time_sec = sim.total_time_sec;

    world.mark_driver_exercised();
    world.rotary_keepout_mig.rotary_advisor_parity = Some(st);
    Ok(())
}

fn then_rotary_advisor_and_parity_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_advisor_parity
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_advisor_parity".to_string()))?;
    let rep_prec = st
        .rep_preceded
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_preceded".to_string()))?;
    let rep_before = st
        .rep_unroughed_before
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_unroughed_before".to_string()))?;
    let rep_after = st
        .rep_unroughed_after
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rep_unroughed_after".to_string()))?;

    if rep_prec.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "preceded rotary rough+finish expected 0 Critical findings, got {}: {:#?}",
            rep_prec.critical_count, rep_prec.setups
        )));
    }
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
    if st.est_time_sec <= 5.0 || st.sim_time_sec <= 5.0 {
        return Err(StepError::Assertion(format!(
            "expected non-trivial rotary cycle time (> 5s), got est={:.2}s sim={:.2}s",
            st.est_time_sec, st.sim_time_sec
        )));
    }
    let rel_err = (st.est_time_sec - st.sim_time_sec).abs() / st.sim_time_sec.max(1e-6);
    if rel_err > 0.10 {
        return Err(StepError::Assertion(format!(
            "generated rotary est ({:.2}s) diverged from simulated ({:.2}s) by {:.1}% (must be <= 10%)",
            st.est_time_sec,
            st.sim_time_sec,
            rel_err * 100.0
        )));
    }
    Ok(())
}

// ── Scenario 4 (M123): Polar centerline-void warning + part-window vs. holding-stub metrology ───

fn make_box_stub_setup(y_pad_pos: f64, y_pad_neg: f64, z_pad: f64) -> Setup {
    let mut setup = Setup::new("s_stub_rot", "Rotary Box + Stub", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Min,
            y: AxisAnchor::Center,
            z: AxisAnchor::Center,
        },
    };
    setup.stock = StockConfig::RelativeBox {
        side_neg_x: ParamLength::from_mm(8.0),
        side_pos_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(y_pad_pos),
        side_neg_y: ParamLength::from_mm(y_pad_neg),
        symmetric_xy: false,
        top_offset_z: ParamLength::from_mm(z_pad),
        bottom_offset_z: ParamLength::from_mm(z_pad),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    setup.rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    setup.rotary.axis = RotaryAxisKind::XAxis;
    setup.rotary.chuck_length = ParamLength::from_mm(20.0);
    setup.rotary.chuck_diameter = ParamLength::from_mm(65.0);
    setup
}

fn given_offaxis_warning_and_stub_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_6 = find_starter_flat_endmill(5.5, 6.5)?;
    let pin_y = world.rng.f64_step("ecc_pin_y_mm", 9.0, 11.0, 1.0);
    let stub_r = world.rng.f64_step("stub_shaft_r_mm", 11.5, 12.5, 0.5);

    // 1. Eccentric crankshaft with open centerline at crankpin (Y = pin_y, R = 5 mm)
    let mut ecc_tris = Vec::new();
    push_x_cylinder_tris(&mut ecc_tris, 8.0, 22.0, 0.0, 0.0, 8.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 22.0, 26.0, 0.5 * pin_y, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 26.0, 42.0, pin_y, 0.0, 5.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 42.0, 46.0, 0.5 * pin_y, 0.0, 11.0, 36);
    push_x_cylinder_tris(&mut ecc_tris, 46.0, 60.0, 0.0, 0.0, 8.0, 36);
    let ecc_stl = encode_binary_stl("bdd_ecc_void", &ecc_tris);
    let ecc_doc = load_mesh_cad_document("ecc_void.stl", &ecc_stl, &MeshImportOptions::default())
        .map_err(|e| StepError::Execution(format!("load ecc_void: {e}")))?;

    let y_max = (0.5 * pin_y + 11.0).max(pin_y + 5.0);
    let y_min = (-8.0_f64).min(0.5 * pin_y - 11.0);
    let ecc_setup = make_box_stub_setup((20.0 - y_max).max(1.0), (20.0 + y_min).max(1.0), 9.0);
    let mut op_air = Operation::new("op_air", "Rotary Air Check", OperationKind::Rotary2Linear);
    op_air.tool_id = Some(flat_6.id.clone());
    op_air.feed_overrides.spindle_rpm = Some(12_000.0);
    let ecc_proj = make_single_setup_project(
        "Eccentric Polar Warning",
        Some(("ecc_void.stl", ecc_stl.as_slice())),
        ecc_setup,
        Vec::new(),
        vec![flat_6.clone()],
        vec![op_air],
    );
    let mut b_air = ToolpathBuilder::new("op_air");
    b_air.rotary_rapid_to(DVec3::new(30.0, 0.0, 35.0), 0.0);
    b_air.rotary_linear_to(
        DVec3::new(40.0, 0.0, 35.0),
        90.0,
        800.0,
        35.0,
        MotionRole::Cut,
    );
    let ecc_air_tp = b_air.finish();

    // 2. Centered shaft spanning X:[8..60] inside X:[0..60] x 40 x 40 mm box blank (8 mm holding stub)
    let mut stub_tris = Vec::new();
    push_x_cylinder_tris(&mut stub_tris, 8.0, 60.0, 0.0, 0.0, stub_r, 64);
    let stub_stl = encode_binary_stl("bdd_stub_shaft", &stub_tris);
    let stub_doc =
        load_mesh_cad_document("stub_shaft.stl", &stub_stl, &MeshImportOptions::default())
            .map_err(|e| StepError::Execution(format!("load stub_shaft: {e}")))?;

    let pad = 20.0 - stub_r;
    let stub_setup = make_box_stub_setup(pad, pad, pad);
    let mut op_turn = Operation::new("op_turn", "Rotary Turn Part", OperationKind::Rotary2Linear);
    op_turn.tool_id = Some(flat_6.id.clone());
    op_turn.feed_overrides.spindle_rpm = Some(12_000.0);
    let stub_proj = make_single_setup_project(
        "Stubbed Shaft Metrology",
        Some(("stub_shaft.stl", stub_stl.as_slice())),
        stub_setup,
        Vec::new(),
        vec![flat_6],
        vec![op_turn],
    );

    let mut b_turn = ToolpathBuilder::new("op_turn");
    b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), 0.0);
    let mut cur_deg = 0.0_f64;
    for &z in &[24.0, 18.0, stub_r] {
        b_turn.rotary_linear_to(DVec3::new(11.0, 0.0, z), cur_deg, 600.0, z, MotionRole::Cut);
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(11.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        let n_revs = 18usize;
        for rev in 0..n_revs {
            let x_next = 11.0 + 52.0 * ((rev + 1) as f64 / n_revs as f64);
            cur_deg += 360.0;
            b_turn.rotary_linear_to(
                DVec3::new(x_next, 0.0, z),
                cur_deg,
                1200.0,
                z,
                MotionRole::Cut,
            );
        }
        cur_deg += 360.0;
        b_turn.rotary_linear_to(
            DVec3::new(63.0, 0.0, z),
            cur_deg,
            1200.0,
            z,
            MotionRole::Cut,
        );
        b_turn.rotary_rapid_to(DVec3::new(63.0, 0.0, 32.0), cur_deg);
        b_turn.rotary_rapid_to(DVec3::new(11.0, 0.0, 32.0), cur_deg);
    }
    let stub_turn_tp = b_turn.finish();

    world.rotary_keepout_mig.rotary_offaxis_metrology = Some(RotaryOffAxisMetrologyState {
        eccentric_doc: ecc_doc,
        eccentric_stl: ecc_stl,
        eccentric_proj: ecc_proj,
        eccentric_air_tp: ecc_air_tp,
        stub_doc,
        stub_stl,
        stub_proj,
        stub_turn_tp,
        polar_critical: 0,
        polar_has_void_warn: false,
        polar_warn_mentions_tridexel: false,
        td_eccentric_critical: 0,
        td_eccentric_has_void_warn: false,
        stub_td_critical: 0,
        stub_cyl_critical: 0,
        stub_td_report: None,
        stub_cyl_report: None,
    });
    Ok(())
}

fn when_run_offaxis_warning_and_stub_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let mut st = world
        .rotary_keepout_mig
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
    st.polar_critical = sim_polar.critical_error_count;
    if let Some(d) = sim_polar
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid)
    {
        st.polar_has_void_warn = d.severity == SimSeverity::Warning;
        st.polar_warn_mentions_tridexel = d.message.contains("Tri-Dexel");
    }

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
    st.td_eccentric_critical = sim_td_ecc.critical_error_count;
    st.td_eccentric_has_void_warn = sim_td_ecc
        .diagnostics
        .iter()
        .any(|d| d.kind == SimIssueKind::PolarRotaryCenterlineVoid);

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
    st.stub_cyl_critical = sim_stub_cyl.critical_error_count;
    st.stub_cyl_report = sim_stub_cyl.error_report;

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
    st.stub_td_critical = sim_stub_td.critical_error_count;
    st.stub_td_report = sim_stub_td.error_report;

    // Keep unused import guard clean across driver kinds
    let _ = DriverKind::InProcess;
    world.mark_driver_exercised();
    world.rotary_keepout_mig.rotary_offaxis_metrology = Some(st);
    Ok(())
}

fn then_offaxis_warning_and_stub_metrology_ok(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .rotary_keepout_mig
        .rotary_offaxis_metrology
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_offaxis_metrology".to_string()))?;

    if st.polar_critical != 0 {
        return Err(StepError::Assertion(format!(
            "polar centerline-void warning must be non-critical, got {} critical errors",
            st.polar_critical
        )));
    }
    if !st.polar_has_void_warn || !st.polar_warn_mentions_tridexel {
        return Err(StepError::Assertion(
            "polar simulation on eccentric part must emit PolarRotaryCenterlineVoid warning recommending Tri-Dexel"
                .to_string(),
        ));
    }
    if st.td_eccentric_critical != 0 || st.td_eccentric_has_void_warn {
        return Err(StepError::Assertion(format!(
            "Tri-Dexel on eccentric part expected 0 critical errors and no polar warning (crit={}, warn={})",
            st.td_eccentric_critical, st.td_eccentric_has_void_warn
        )));
    }

    if st.stub_cyl_critical != 0 || st.stub_td_critical != 0 {
        return Err(StepError::Assertion(format!(
            "stubbed shaft simulation expected 0 critical errors (cyl={}, td={})",
            st.stub_cyl_critical, st.stub_td_critical
        )));
    }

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
