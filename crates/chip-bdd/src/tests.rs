//! Unit tests for `GenCtx`, `StepRegistry`, and negative assertion tests for the step library
//! (step-library self-testing — zero `.unwrap()` / `.expect()` per workspace lints).

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_cam::{
    BoxAnchor27, FixtureBody, FixtureKind, FixtureZRef, MotionRole, Setup, StockConfig,
    TabMarker3D, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot, resolve_setup_fixtures_parametric,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, DisplayUnit, ParamLength};
use chip_post::PostOutputFile;
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimComputeBackendChoice, SimEngineKind,
    SimOperationInput, SimResolution, SimVerificationConfig, run_setup_simulation,
};
use chip_tools::{CutterGeometry, default_starter_tool_library};
use egui::{Pos2, Rect};

use crate::{
    ScenarioOutcome, execute_scenario_with_registry,
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    registry::{
        ExecutionMode, ScenarioSpec, StepError, StepKind, StepRegistry, StepSpec,
        resolve_execution_mode,
    },
    run_suite_report,
    steps::{
        cad::{
            STEP_STRAY_BOUND_TOL_MM, STEP_Z_BOUND_TOL_MM, build_parametric_plate_step,
            verify_step_bores_and_no_stray_artifacts, verify_step_vertical_bounds,
        },
        cam::{
            verify_cutting_passes_clear_of_fixtures, verify_rapids_above_fixture_clearance_height,
            verify_tab_markers_align_with_ramp_centers, verify_toolpath_ramps_over_tabs,
        },
        gui::{
            verify_delete_control_no_overlap, verify_viewport_responsiveness,
            verify_visibility_icon_stationary,
        },
        post::verify_atc_tool_change_sequences,
        simulation::{verify_max_gouge_within_tolerance, verify_uncut_tab_bridges_in_stock},
    },
    world::{BddWorld, StepIntegrityState, ViewportPerfState},
};

// ── GenCtx unit tests ────────────────────────────────────────────────────────────────────────────

#[test]
fn gen_ctx_is_deterministic_within_bounds_and_records_audit_log() {
    let mut g1 = GenCtx::for_scenario("cad/test.feature::Demo", DEFAULT_BASE_SEED, 0);
    let mut g2 = GenCtx::for_scenario("cad/test.feature::Demo", DEFAULT_BASE_SEED, 0);
    let mut g_diff_iter = GenCtx::for_scenario("cad/test.feature::Demo", DEFAULT_BASE_SEED, 1);

    assert_eq!(g1.seed(), g2.seed());
    assert_ne!(g1.seed(), g_diff_iter.seed());

    let a1 = g1.f64_range("len_mm", 50.0, 100.0);
    let a2 = g2.f64_range("len_mm", 50.0, 100.0);
    let a_iter = g_diff_iter.f64_range("len_mm", 50.0, 100.0);
    assert_eq!(a1.to_bits(), a2.to_bits());
    assert!((50.0..=100.0).contains(&a1));
    assert!((50.0..=100.0).contains(&a_iter));

    let s1 = g1.f64_step("step_mm", 10.0, 20.0, 2.5);
    assert!((10.0..=20.0).contains(&s1));
    assert!(((s1 - 10.0) / 2.5 - ((s1 - 10.0) / 2.5).round()).abs() < 1e-9);

    let n1 = g1.usize_range("holes", 2, 5);
    assert!((2..=5).contains(&n1));

    let u1 = g1.u32_range("tool_num", 1, 12);
    assert!((1..=12).contains(&u1));

    let picked = g1.pick("angle", &[60.0_f64, 90.0_f64]);
    assert!(matches!(picked, Some(60.0) | Some(90.0)));

    assert_eq!(g1.recorded_params().len(), 5);
    let table = g1.format_param_table();
    assert!(table.contains("len_mm = "));
    assert!(table.contains("holes = "));
    assert!(table.contains("angle = "));
}

// ── StepRegistry unit tests ──────────────────────────────────────────────────────────────────────

fn dummy_handler_a(_w: &mut BddWorld) -> Result<(), StepError> {
    Ok(())
}

fn dummy_handler_b(_w: &mut BddWorld) -> Result<(), StepError> {
    Ok(())
}

#[test]
fn step_registry_resolves_canonical_aliases_missing_and_ambiguous() {
    let mut reg = StepRegistry::new();
    reg.register(
        StepKind::When,
        "I generate toolpaths for the setup",
        &["I regenerate the setup toolpaths"],
        dummy_handler_a,
    );

    assert!(
        reg.resolve(StepKind::When, "I generate toolpaths for the setup")
            .is_ok()
    );
    assert!(
        reg.resolve(StepKind::When, "I regenerate the setup toolpaths")
            .is_ok()
    );
    assert!(matches!(
        reg.resolve(StepKind::Given, "I generate toolpaths for the setup"),
        Err(StepError::MissingBinding { .. })
    ));
    assert!(matches!(
        reg.resolve(StepKind::When, "an unknown step"),
        Err(StepError::MissingBinding { .. })
    ));

    // Register a second conflicting handler sharing the same alias -> AmbiguousBinding
    reg.register(
        StepKind::When,
        "another canonical step",
        &["I regenerate the setup toolpaths"],
        dummy_handler_b,
    );
    assert!(matches!(
        reg.resolve(StepKind::When, "I regenerate the setup toolpaths"),
        Err(StepError::AmbiguousBinding { .. })
    ));
}

// ── Negative assertion unit tests (reusable step library) ───────────────────────────────────────────────────────

#[test]
fn negative_step_bounds_and_stray_vertex_assertions_reject_defective_cad() {
    let step = match build_parametric_plate_step(
        "neg_plate.step",
        [80.0, 60.0, 15.0],
        0.0,
        &[(25.0, 20.0, 4.0)],
        &[],
        false,
    ) {
        Ok(s) => s,
        Err(e) => panic!("failed to build valid plate STEP: {e}"),
    };
    let mut doc = match MonstertruckKernel.load_step_bytes(
        "neg_plate.step",
        step.as_bytes(),
        DEFAULT_TESS_CHORD_TOL_MM,
    ) {
        Ok(d) => d,
        Err(e) => panic!("failed to load valid plate STEP: {e}"),
    };

    // Defective Z-bounds check: claim model is 16.0 mm tall instead of 15.0 mm -> MUST fail!
    let z_err = verify_step_vertical_bounds(&doc, 0.0, 16.0, STEP_Z_BOUND_TOL_MM);
    assert!(
        matches!(z_err, Err(StepError::Assertion(_))),
        "expected out-of-bounds Z height to fail, got {z_err:?}"
    );

    // Defective stray vertex check: inject a stray vertex outside part bounds -> MUST fail!
    let state = StepIntegrityState {
        step_text: step,
        length_x_mm: 80.0,
        width_y_mm: 60.0,
        height_z_mm: 15.0,
        z_base_mm: 0.0,
        through_holes: vec![(25.0, 20.0, 4.0)],
        counterbores: Vec::new(),
    };
    if let Some(first_v) = doc.render_mesh.vertices.first_mut() {
        first_v.position_mm[0] = 150.0;
    }
    let stray_err = verify_step_bores_and_no_stray_artifacts(&doc, &state, STEP_STRAY_BOUND_TOL_MM);
    assert!(
        matches!(stray_err, Err(StepError::Assertion(_))),
        "expected stray tessellation vertex to fail, got {stray_err:?}"
    );
}

#[test]
fn negative_fixture_clearance_and_rapid_height_reject_colliding_toolpaths() {
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let mut clamp = FixtureBody::default_toe_clamp("c1", "Test Clamp", DVec2::new(0.0, 0.0), 0.0);
    clamp.clearance_margin = ParamLength::from_mm(2.0);
    if let FixtureKind::ToeClamp {
        z_reference,
        strap_height,
        stud_height_above_strap,
        ..
    } = &mut clamp.kind
    {
        *z_reference = FixtureZRef::StockTop;
        *strap_height = ParamLength::from_mm(8.0);
        *stud_height_above_strap = ParamLength::from_mm(10.0);
    }
    setup.fixtures.push(clamp);

    let doc = CadDocument::empty();
    let resolved = match setup.resolve(&doc, DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve setup failed: {e}"),
    };
    let fixtures =
        match resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter) {
            Ok(f) => f,
            Err(e) => panic!("resolve fixtures failed: {e}"),
        };
    let starter = default_starter_tool_library();
    let flat_tool = match starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        Some(t) => t,
        None => panic!("starter tool library missing flat endmill"),
    };

    // 1. Defective cutting pass slicing right through the clamp at Z = -2.0 -> MUST fail!
    let mut bad_cut = ToolpathBuilder::new("bad_cut");
    bad_cut.rapid_to(DVec3::new(-20.0, 0.0, 35.0));
    bad_cut.linear_to(DVec3::new(-20.0, 0.0, -2.0), 400.0, MotionRole::Plunge);
    bad_cut.linear_to(DVec3::new(25.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    let tp_bad_cut = bad_cut.finish();
    let cut_err = verify_cutting_passes_clear_of_fixtures(&tp_bad_cut, &fixtures, flat_tool, 2.0);
    assert!(
        matches!(cut_err, Err(StepError::Assertion(_))),
        "expected fixture-colliding cut to fail, got {cut_err:?}"
    );

    // 2. Defective low rapid traversing clamp footprint at Z = 5.0 (below clamp top ~18 mm) -> MUST fail!
    let mut bad_rapid = ToolpathBuilder::new("bad_rapid");
    bad_rapid.rapid_to(DVec3::new(-25.0, 0.0, 5.0));
    bad_rapid.rapid_to(DVec3::new(30.0, 0.0, 5.0));
    let tp_bad_rapid = bad_rapid.finish();
    let rapid_err = verify_rapids_above_fixture_clearance_height(
        &tp_bad_rapid,
        &fixtures,
        0.5 * flat_tool.geometry.cutting_diameter_mm(),
        2.0,
    );
    assert!(
        matches!(rapid_err, Err(StepError::Assertion(_))),
        "expected low rapid traversing fixture to fail, got {rapid_err:?}"
    );
}

#[test]
fn negative_holding_tab_assertions_reject_missing_ramps_and_missing_bridges() {
    let mut setup = Setup::new("s1", "Tab Neg Test", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(10.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let doc = CadDocument::empty();
    let resolved = match setup.resolve(&doc, DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve failed: {e}"),
    };
    let starter = default_starter_tool_library();
    let flat = match starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        Some(t) => t,
        None => panic!("missing flat endmill"),
    };
    let tool_r = 0.5 * flat.geometry.cutting_diameter_mm();

    // Flat perimeter cut straight through Z = -10 with a tab marker but ZERO TabRamps -> cuts through tab!
    let mut b = ToolpathBuilder::new("flat_no_tab_ramp");
    b.rapid_to(DVec3::new(-20.0, -20.0 - tool_r, 5.0));
    b.linear_to(
        DVec3::new(-20.0, -20.0 - tool_r, -10.0),
        400.0,
        MotionRole::Plunge,
    );
    b.linear_to(
        DVec3::new(20.0, -20.0 - tool_r, -10.0),
        800.0,
        MotionRole::Cut,
    );
    b.tab_markers_wcs.push(TabMarker3D {
        center_wcs: DVec3::new(0.0, -20.0, -10.0),
        tangent_xy: DVec2::new(1.0, 0.0),
        width_mm: 6.0,
        height_mm: 2.0,
        is_triangular: true,
        contour_index: 0,
        s_norm: 0.5,
        is_shared_bridge: false,
    });
    let tp = b.finish();

    let ramp_err = verify_toolpath_ramps_over_tabs(&tp, 1, -8.0, tool_r);
    assert!(
        matches!(ramp_err, Err(StepError::Assertion(_))),
        "expected missing tab ramp to fail, got {ramp_err:?}"
    );

    let sim_res = match run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "flat_no_tab_ramp",
            op_name: "No Tab Cut",
            tool: flat,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        progress: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    }) {
        Ok(s) => s,
        Err(e) => panic!("sim failed: {e}"),
    };
    let bridge_err = verify_uncut_tab_bridges_in_stock(&sim_res, &tp, -10.0, 2.0, tool_r);
    assert!(
        matches!(bridge_err, Err(StepError::Assertion(_))),
        "expected severed tab bridge to fail, got {bridge_err:?}"
    );
}

#[test]
fn negative_3d_gouge_assertion_rejects_over_gouged_stock() {
    let step = match build_parametric_plate_step(
        "gouge_block.step",
        [40.0, 40.0, 12.0],
        0.0,
        &[],
        &[],
        false,
    ) {
        Ok(s) => s,
        Err(e) => panic!("STEP build failed: {e}"),
    };
    let doc = match MonstertruckKernel.load_step_bytes(
        "gouge_block.step",
        step.as_bytes(),
        DEFAULT_TESS_CHORD_TOL_MM,
    ) {
        Ok(d) => d,
        Err(e) => panic!("STEP load failed: {e}"),
    };
    let mut setup = Setup::new("s1", "Gouge Neg Test", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(0.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    let resolved = match setup.resolve(&doc, DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve failed: {e}"),
    };
    let starter = default_starter_tool_library();
    let flat = match starter
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
    {
        Some(t) => t,
        None => panic!("missing flat endmill"),
    };

    // Intentionally plunge 3.0 mm straight into the top of the solid part (Z = -3.0 when model top = 0.0)!
    let mut b = ToolpathBuilder::new("gouge_op");
    b.rapid_to(DVec3::new(-10.0, 0.0, 5.0));
    b.linear_to(DVec3::new(-10.0, 0.0, -3.0), 400.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(10.0, 0.0, -3.0), 800.0, MotionRole::Cut);
    let tp = b.finish();

    let sim = match run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "gouge_op",
            op_name: "Intentional Gouge",
            tool: flat,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        engine: SimEngineKind::Heightmap,
        backend_choice: SimComputeBackendChoice::Cpu,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        progress: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    }) {
        Ok(s) => s,
        Err(e) => panic!("sim failed: {e}"),
    };

    let err = verify_max_gouge_within_tolerance(&sim, 0.05);
    assert!(
        matches!(err, Err(StepError::Assertion(_))),
        "expected 3.0 mm gouge to fail 0.05 mm tolerance check, got {err:?}"
    );
}

#[test]
fn negative_atc_posting_assertion_rejects_missing_tool_change_and_split_files() {
    let missing_m6 = vec![PostOutputFile {
        filename: "job.nc".to_string(),
        content: "G90 G21\nT1 M6\nG0 X0 Y0\nG1 Z-1 F300\nM30\n".to_string(),
        tool_numbers: vec![1, 4],
        operation_names: vec!["Op 1".to_string(), "Op 2".to_string()],
        est_time_sec: 10.0,
        line_count: 5,
        max_line_chars: 14,
        warnings: Vec::new(),
    }];
    let err = verify_atc_tool_change_sequences(&missing_m6, &[1, 4]);
    assert!(
        matches!(err, Err(StepError::Assertion(_))),
        "expected missing second T4 M6 to fail, got {err:?}"
    );

    let split_files = vec![
        PostOutputFile {
            filename: "job_01_T1.nc".to_string(),
            content: "T1 M6\n".to_string(),
            tool_numbers: vec![1],
            operation_names: vec!["Op 1".to_string()],
            est_time_sec: 5.0,
            line_count: 1,
            max_line_chars: 5,
            warnings: Vec::new(),
        },
        PostOutputFile {
            filename: "job_02_T4.nc".to_string(),
            content: "T4 M6\n".to_string(),
            tool_numbers: vec![4],
            operation_names: vec!["Op 2".to_string()],
            est_time_sec: 5.0,
            line_count: 1,
            max_line_chars: 5,
            warnings: Vec::new(),
        },
    ];
    let split_err = verify_atc_tool_change_sequences(&split_files, &[1, 4]);
    assert!(
        matches!(split_err, Err(StepError::Assertion(_))),
        "expected split multi-file output to fail ATC single-file check, got {split_err:?}"
    );
}

#[test]
fn negative_gui_hover_and_viewport_perf_assertions_reject_regressions() {
    let unhovered_eye = Rect::from_min_size(Pos2::new(320.0, 100.0), egui::vec2(18.0, 18.0));
    let shifted_eye = Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(18.0, 18.0));
    let overlapping_trash = Rect::from_min_size(Pos2::new(318.0, 100.0), egui::vec2(18.0, 18.0));

    assert!(matches!(
        verify_visibility_icon_stationary(unhovered_eye, shifted_eye),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_delete_control_no_overlap(unhovered_eye, overlapping_trash),
        Err(StepError::Assertion(_))
    ));

    let slow_hw = ViewportPerfState {
        adapter_name: "Test Discrete GPU".to_string(),
        is_hardware_gpu: true,
        frame_count: 30,
        mean_frame_ms: 21.0,
        p95_frame_ms: 24.5,
        max_frame_ms: 28.0,
        mean_cpu_prep_ms: 2.0,
        max_cpu_prep_ms: 3.0,
    };
    assert!(matches!(
        verify_viewport_responsiveness(&slow_hw),
        Err(StepError::Assertion(_))
    ));

    let slow_sw_cpu = ViewportPerfState {
        adapter_name: "llvmpipe".to_string(),
        is_hardware_gpu: false,
        frame_count: 30,
        mean_frame_ms: 45.0,
        p95_frame_ms: 52.0,
        max_frame_ms: 60.0,
        mean_cpu_prep_ms: 11.2,
        max_cpu_prep_ms: 15.0,
    };
    assert!(matches!(
        verify_viewport_responsiveness(&slow_sw_cpu),
        Err(StepError::Assertion(_))
    ));
}

// ── ExecutionMode (`@ignore` vs `@disabled`) unit tests ──────────────────────────────────────────

#[test]
fn execution_mode_resolution_handles_active_ignored_disabled_and_rejects_dual_tags() {
    assert_eq!(
        resolve_execution_mode(&["cad", "step"]),
        Ok(ExecutionMode::Active)
    );
    assert_eq!(resolve_execution_mode(&[]), Ok(ExecutionMode::Active));
    assert_eq!(
        resolve_execution_mode(&["cam", "ignore"]),
        Ok(ExecutionMode::Ignored)
    );
    assert_eq!(
        resolve_execution_mode(&["@IGNORE"]),
        Ok(ExecutionMode::Ignored)
    );
    assert_eq!(
        resolve_execution_mode(&["gui", "disabled"]),
        Ok(ExecutionMode::Disabled)
    );
    assert_eq!(
        resolve_execution_mode(&["@Disabled"]),
        Ok(ExecutionMode::Disabled)
    );

    // Mutually exclusive: `@ignore` + `@disabled` on the same scenario MUST be rejected!
    assert!(resolve_execution_mode(&["cad", "ignore", "disabled"]).is_err());
    assert!(resolve_execution_mode(&["@IGNORE", "@disabled"]).is_err());
}

fn step_record_executed(world: &mut BddWorld) -> Result<(), StepError> {
    world.rng.record_param("executed_marker", "yes");
    Ok(())
}

fn step_always_fail_assertion(_world: &mut BddWorld) -> Result<(), StepError> {
    Err(StepError::Assertion(
        "known unfixed defect in prototype".to_string(),
    ))
}

#[test]
fn ignored_scenario_executes_steps_without_failing_on_error_and_detects_now_passing() {
    let mut reg = StepRegistry::new();
    reg.given("a setup step that records execution", step_record_executed);
    reg.then(
        "an assertion that currently fails",
        step_always_fail_assertion,
    );
    reg.then("an assertion that passes", dummy_handler_a);

    // 1. `@ignore` scenario with a failing `Then` step: MUST execute preceding steps and return
    //    `Ok(ScenarioOutcome::IgnoredFailed(..))` without failing/panicking!
    let ignored_failing = ScenarioSpec {
        id: "test/ignored_fail.feature::Known defect",
        file_path: "behavior/test/ignored_fail.feature",
        scenario_line: 1,
        feature_name: "Ignored Defect Test",
        feature_description: "As a CNC Machinist",
        tags: &["cam", "ignore"],
        execution_mode: ExecutionMode::Ignored,
        scenario_name: "Known defect",
        outline_name: None,
        example_row: None,
        steps: &[
            StepSpec {
                kind: StepKind::Given,
                text: "a setup step that records execution",
            },
            StepSpec {
                kind: StepKind::Then,
                text: "an assertion that currently fails",
            },
        ],
    };
    let res_ignored_fail =
        execute_scenario_with_registry(&ignored_failing, &reg, DEFAULT_BASE_SEED, 2);
    match res_ignored_fail {
        Ok(ScenarioOutcome::IgnoredFailed(failure)) => {
            assert_eq!(failure.failing_step_idx, 1);
            assert!(
                failure.param_table.contains("executed_marker = yes"),
                "Ignored scenario must genuinely execute its steps before reporting failure; got:\n{}",
                failure.param_table
            );
            assert!(matches!(failure.error, StepError::Assertion(_)));
        }
        other => panic!("expected Ok(ScenarioOutcome::IgnoredFailed), got {other:?}"),
    }

    // 2. `@ignore` scenario where all steps pass: MUST return `Ok(ScenarioOutcome::IgnoredNowPassing)`!
    let ignored_passing = ScenarioSpec {
        id: "test/ignored_pass.feature::Fixed defect",
        file_path: "behavior/test/ignored_pass.feature",
        scenario_line: 1,
        feature_name: "Ignored Fixed Test",
        feature_description: "As a CNC Machinist",
        tags: &["cam", "ignore"],
        execution_mode: ExecutionMode::Ignored,
        scenario_name: "Fixed defect",
        outline_name: None,
        example_row: None,
        steps: &[
            StepSpec {
                kind: StepKind::Given,
                text: "a setup step that records execution",
            },
            StepSpec {
                kind: StepKind::Then,
                text: "an assertion that passes",
            },
        ],
    };
    let res_ignored_pass =
        execute_scenario_with_registry(&ignored_passing, &reg, DEFAULT_BASE_SEED, 2);
    assert!(
        matches!(res_ignored_pass, Ok(ScenarioOutcome::IgnoredNowPassing)),
        "expected Ok(ScenarioOutcome::IgnoredNowPassing), got {res_ignored_pass:?}"
    );

    // 3. `Active` scenario with the exact same failing step MUST return `Err(...)`!
    let active_failing = ScenarioSpec {
        tags: &["cam"],
        execution_mode: ExecutionMode::Active,
        ..ignored_failing
    };
    assert!(
        execute_scenario_with_registry(&active_failing, &reg, DEFAULT_BASE_SEED, 1).is_err(),
        "Active scenario with failing step must return Err"
    );

    // 4. Dual `@ignore` + `@disabled` tags MUST return `Err(...)` even if constructed directly!
    let dual_tagged = ScenarioSpec {
        tags: &["ignore", "disabled"],
        execution_mode: ExecutionMode::Disabled,
        ..ignored_passing
    };
    assert!(
        execute_scenario_with_registry(&dual_tagged, &reg, DEFAULT_BASE_SEED, 1).is_err(),
        "Scenario carrying both @ignore and @disabled must return Err"
    );
}

#[test]
fn negative_tab_marker_alignment_assertion_rejects_shifted_ramp_center() {
    let tool_r = 2.0;
    let tab_top_z = -6.0;
    // Build a toolpath with a lifted triangular TabRamp centered at X = 5.0 along Y = -22.0
    // (offset by tool_r = 2.0 outside edge Y = -20.0), while the displayed marker sits at X = 0.0!
    let mut b = ToolpathBuilder::new("shifted_tab_marker");
    b.rapid_to(DVec3::new(-10.0, -22.0, 5.0));
    b.linear_to(DVec3::new(-10.0, -22.0, -8.0), 400.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(2.0, -22.0, -8.0), 800.0, MotionRole::Cut);
    b.linear_to(
        DVec3::new(4.0, -22.0, tab_top_z),
        600.0,
        MotionRole::TabRamp,
    );
    b.linear_to(
        DVec3::new(6.0, -22.0, tab_top_z),
        600.0,
        MotionRole::TabRamp,
    );
    b.linear_to(DVec3::new(8.0, -22.0, -8.0), 600.0, MotionRole::TabRamp);
    b.linear_to(DVec3::new(15.0, -22.0, -8.0), 800.0, MotionRole::Cut);
    b.tab_markers_wcs.push(TabMarker3D {
        center_wcs: DVec3::new(0.0, -20.0, -8.0),
        tangent_xy: DVec2::new(1.0, 0.0),
        width_mm: 6.0,
        height_mm: 2.0,
        is_triangular: true,
        contour_index: 0,
        s_norm: 0.5,
        is_shared_bridge: false,
    });
    let tp = b.finish();

    // 5.0 mm tangential shift MUST fail the 1.0 mm alignment bound!
    let err = verify_tab_markers_align_with_ramp_centers(&tp, tab_top_z, tool_r, 1.0);
    assert!(
        matches!(err, Err(StepError::Assertion(_))),
        "expected 5.0 mm misaligned tab marker to fail, got {err:?}"
    );
}

#[test]
fn suite_report_aggregates_active_ignored_and_disabled_counts_and_formats_tables() {
    let mut reg = StepRegistry::new();
    reg.given("ok step", dummy_handler_a);
    reg.then("pass step", dummy_handler_a);
    reg.then("fail step", step_always_fail_assertion);

    let mk = |id: &'static str,
              name: &'static str,
              tags: &'static [&'static str],
              mode: ExecutionMode,
              then_step: &'static str| ScenarioSpec {
        id,
        file_path: "behavior/test/suite.feature",
        scenario_line: 1,
        feature_name: "Suite Report Test",
        feature_description: "As a CNC Machinist",
        tags,
        execution_mode: mode,
        scenario_name: name,
        outline_name: None,
        example_row: None,
        steps: match then_step {
            "pass step" => &[
                StepSpec {
                    kind: StepKind::Given,
                    text: "ok step",
                },
                StepSpec {
                    kind: StepKind::Then,
                    text: "pass step",
                },
            ],
            _ => &[
                StepSpec {
                    kind: StepKind::Given,
                    text: "ok step",
                },
                StepSpec {
                    kind: StepKind::Then,
                    text: "fail step",
                },
            ],
        },
    };

    let passing_suite = [
        mk(
            "s1",
            "Active Pass",
            &["cad"],
            ExecutionMode::Active,
            "pass step",
        ),
        mk(
            "s2",
            "Ignored Known Fail",
            &["cam", "ignore"],
            ExecutionMode::Ignored,
            "fail step",
        ),
        mk(
            "s3",
            "Ignored Now Passing",
            &["cam", "ignore"],
            ExecutionMode::Ignored,
            "pass step",
        ),
        mk(
            "s4",
            "Disabled Skipped",
            &["gui", "disabled"],
            ExecutionMode::Disabled,
            "fail step",
        ),
    ];

    let rep = run_suite_report(&passing_suite, &reg, DEFAULT_BASE_SEED, 1);
    assert!(rep.is_ok(), "suite with 0 active failures must be ok");
    assert_eq!(rep.total_scenarios, 4);
    assert_eq!(rep.active_passed, 1);
    assert_eq!(rep.active_failed, 0);
    assert_eq!(rep.ignored_total, 2);
    assert_eq!(rep.ignored_known_fail, 1);
    assert_eq!(rep.ignored_now_passing, 1);
    assert_eq!(rep.disabled_total, 1);

    let term = rep.format_terminal();
    assert!(term.contains("Total scenarios:"));
    assert!(term.contains("Ignored (@ignore):"));
    assert!(term.contains("Disabled (@disabled):"));
    assert!(term.contains("Ignored Known Fail"));
    assert!(term.contains("Ignored Now Passing"));
    assert!(term.contains("Disabled Skipped"));

    let md = rep.format_markdown();
    assert!(md.contains("| **Total scenarios** | **4** |"));
    assert!(md.contains("| Ignored (`@ignore`) — Known Fail | 1 |"));
    assert!(md.contains("| Ignored (`@ignore`) — Now Passing | 1 |"));
    assert!(md.contains("| Disabled (`@disabled`) — Skipped | 1 |"));

    // Adding an Active failure MUST flip `is_ok()` to `false`!
    let failing_suite = [mk(
        "s5",
        "Active Fail",
        &["cad"],
        ExecutionMode::Active,
        "fail step",
    )];
    let bad_rep = run_suite_report(&failing_suite, &reg, DEFAULT_BASE_SEED, 1);
    assert!(!bad_rep.is_ok());
    assert_eq!(bad_rep.active_failed, 1);
    assert!(bad_rep.format_terminal().contains("FAIL"));
    assert!(bad_rep.format_markdown().contains("Active Fail"));
}

#[test]
fn audit_scenarios_allows_unbound_steps_for_ignored_but_rejects_ambiguous_and_active_unbound() {
    let mut reg = StepRegistry::new();
    reg.register(
        StepKind::When,
        "a bound action",
        &["shared ambiguous alias"],
        dummy_handler_a,
    );
    reg.register(
        StepKind::When,
        "another bound action",
        &["shared ambiguous alias"],
        dummy_handler_b,
    );

    let ignored_unbound = ScenarioSpec {
        id: "test/planned.feature::Planned scenario",
        file_path: "behavior/test/planned.feature",
        scenario_line: 1,
        feature_name: "Planned Feature",
        feature_description: "As a CNC Machinist",
        tags: &["setups", "ignore"],
        execution_mode: ExecutionMode::Ignored,
        scenario_name: "Planned scenario",
        outline_name: None,
        example_row: None,
        steps: &[
            StepSpec {
                kind: StepKind::Given,
                text: "an unbound future setup precondition",
            },
            StepSpec {
                kind: StepKind::When,
                text: "a bound action",
            },
            StepSpec {
                kind: StepKind::Then,
                text: "an unbound future assertion",
            },
        ],
    };
    let disabled_unbound = ScenarioSpec {
        id: "test/disabled.feature::Disabled scenario",
        tags: &["setups", "disabled"],
        execution_mode: ExecutionMode::Disabled,
        scenario_name: "Disabled scenario",
        ..ignored_unbound
    };
    assert!(
        reg.audit_scenarios(&[ignored_unbound, disabled_unbound])
            .is_ok(),
        "audit_scenarios must allow MissingBinding on @ignore and @disabled scenarios"
    );

    let ignored_ambiguous = ScenarioSpec {
        id: "test/planned.feature::Ignored ambiguous",
        file_path: "behavior/test/planned.feature",
        scenario_line: 1,
        feature_name: "Planned Feature",
        feature_description: "As a CNC Machinist",
        tags: &["setups", "ignore"],
        execution_mode: ExecutionMode::Ignored,
        scenario_name: "Ignored ambiguous",
        outline_name: None,
        example_row: None,
        steps: &[StepSpec {
            kind: StepKind::When,
            text: "shared ambiguous alias",
        }],
    };
    let ambig_err = reg.audit_scenarios(&[ignored_ambiguous]);
    assert!(
        matches!(ambig_err, Err(ref errs) if errs.len() == 1 && errs[0].contains("ambiguous")),
        "audit_scenarios must reject AmbiguousBinding even on @ignore scenarios, got {ambig_err:?}"
    );

    let active_unbound = ScenarioSpec {
        id: "test/active.feature::Active unbound",
        file_path: "behavior/test/active.feature",
        scenario_line: 1,
        feature_name: "Active Feature",
        feature_description: "As a CNC Machinist",
        tags: &["setups"],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Active unbound",
        outline_name: None,
        example_row: None,
        steps: &[StepSpec {
            kind: StepKind::Given,
            text: "an unbound future setup precondition",
        }],
    };
    let active_err = reg.audit_scenarios(&[active_unbound]);
    assert!(
        matches!(active_err, Err(ref errs) if errs.len() == 1 && errs[0].contains("no step handler bound")),
        "audit_scenarios must reject MissingBinding on Active scenarios, got {active_err:?}"
    );
}

#[test]
fn ignored_scenario_with_unbound_step_reports_ignored_without_failing_suite() {
    use crate::{driver::DriverSelection, run_multi_driver_suite_report};

    let reg = StepRegistry::new();
    let planned_spec = ScenarioSpec {
        id: "test/planned.feature::Unbound planned scenario",
        file_path: "behavior/test/planned.feature",
        scenario_line: 1,
        feature_name: "Planned Feature",
        feature_description: "As a CNC Machinist",
        tags: &["workholding", "ignore"],
        execution_mode: ExecutionMode::Ignored,
        scenario_name: "Unbound planned scenario",
        outline_name: None,
        example_row: None,
        steps: &[
            StepSpec {
                kind: StepKind::Given,
                text: "a planned precondition without a Rust binding yet",
            },
            StepSpec {
                kind: StepKind::Then,
                text: "a planned assertion without a Rust binding yet",
            },
        ],
    };

    match execute_scenario_with_registry(&planned_spec, &reg, DEFAULT_BASE_SEED, 1) {
        Ok(ScenarioOutcome::IgnoredFailed(failure)) => {
            assert_eq!(failure.failing_step_idx, 0);
            assert!(matches!(failure.error, StepError::MissingBinding { .. }));
        }
        other => panic!("expected Ok(ScenarioOutcome::IgnoredFailed), got {other:?}"),
    }

    let multi = run_multi_driver_suite_report(
        &[planned_spec],
        &reg,
        DriverSelection::All,
        DEFAULT_BASE_SEED,
        1,
    );
    assert!(
        multi.is_ok(),
        "unbound @ignore scenario must not fail the suite"
    );
    assert!(
        !multi.has_unsupported(),
        "unbound @ignore scenario must not be counted as Not Yet Supported"
    );
    assert!(
        multi.has_ignored(),
        "MultiDriverReport::has_ignored() must report true when @ignore scenarios exist"
    );
    assert_eq!(multi.total_ignored(), 4);

    for rep in &multi.reports {
        assert!(rep.is_ok());
        assert!(!rep.has_unsupported());
        assert!(rep.has_ignored());
        assert_eq!(rep.active_failed, 0);
        assert_eq!(rep.unsupported_by_driver, 0);
        assert_eq!(rep.ignored_total, 1);
        assert_eq!(rep.ignored_known_fail, 1);
    }
}

// ── Multi-driver BDD architecture unit tests ─────────────────────────────────────────────────────

#[test]
fn driver_kind_and_selection_parse_and_display_roundtrip() {
    use crate::driver::{DriverKind, DriverSelection};

    assert_eq!(
        "in-process".parse::<DriverKind>(),
        Ok(DriverKind::InProcess)
    );
    assert_eq!(
        "in_process".parse::<DriverKind>(),
        Ok(DriverKind::InProcess)
    );
    assert_eq!("cli".parse::<DriverKind>(), Ok(DriverKind::Cli));
    assert_eq!("GUI".parse::<DriverKind>(), Ok(DriverKind::Gui));
    assert_eq!("mcp".parse::<DriverKind>(), Ok(DriverKind::Mcp));
    assert_eq!("MCP".parse::<DriverKind>(), Ok(DriverKind::Mcp));
    assert!("web".parse::<DriverKind>().is_err());

    assert_eq!(DriverKind::InProcess.as_str(), "in-process");
    assert_eq!(DriverKind::Cli.as_str(), "cli");
    assert_eq!(DriverKind::Gui.as_str(), "gui");
    assert_eq!(DriverKind::Mcp.as_str(), "mcp");
    assert_eq!(format!("{}", DriverKind::Cli), "cli");
    assert_eq!(format!("{}", DriverKind::Mcp), "mcp");

    assert_eq!("all".parse::<DriverSelection>(), Ok(DriverSelection::All));
    assert_eq!(
        "cli".parse::<DriverSelection>(),
        Ok(DriverSelection::Single(DriverKind::Cli))
    );
    assert_eq!(
        "mcp".parse::<DriverSelection>(),
        Ok(DriverSelection::Single(DriverKind::Mcp))
    );
    assert!("invalid".parse::<DriverSelection>().is_err());

    assert_eq!(
        DriverSelection::All.drivers(),
        vec![
            DriverKind::InProcess,
            DriverKind::Cli,
            DriverKind::Gui,
            DriverKind::Mcp,
        ]
    );
    assert_eq!(
        DriverSelection::Single(DriverKind::Gui).drivers(),
        vec![DriverKind::Gui]
    );
    assert_eq!(format!("{}", DriverSelection::All), "all");
}

#[test]
fn multi_driver_suite_report_tracks_unsupported_and_prevents_fake_passes() {
    use crate::{
        driver::{DriverKind, DriverSelection},
        run_multi_driver_suite_report,
    };

    fn cli_exercised_step(w: &mut BddWorld) -> Result<(), StepError> {
        if w.driver_kind == DriverKind::Gui {
            return Err(StepError::NotApplicableToDriver {
                driver: DriverKind::Gui,
                action: "cli-only action".to_string(),
            });
        }
        w.mark_driver_exercised();
        Ok(())
    }

    fn gui_only_step(w: &mut BddWorld) -> Result<(), StepError> {
        w.require_gui("gui-only action")
    }

    fn passive_unwired_step(_w: &mut BddWorld) -> Result<(), StepError> {
        // Deliberately never marks driver exercised — must NOT count as a fake pass on cli/gui!
        Ok(())
    }

    let mut reg = StepRegistry::new();
    reg.register(StepKind::When, "cli exercised", &[], cli_exercised_step);
    reg.register(StepKind::When, "gui only", &[], gui_only_step);
    reg.register(StepKind::When, "passive unwired", &[], passive_unwired_step);

    const STEP_CLI: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "cli exercised",
    }];
    const STEP_GUI: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "gui only",
    }];
    const STEP_PASSIVE: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "passive unwired",
    }];

    let mk = |id: &'static str, name: &'static str, steps: &'static [StepSpec]| ScenarioSpec {
        id,
        file_path: "behavior/test/multi_driver.feature",
        scenario_line: 1,
        feature_name: "Multi-Driver Synthetic",
        feature_description: "",
        scenario_name: name,
        outline_name: None,
        example_row: None,
        tags: &["cad"],
        execution_mode: ExecutionMode::Active,
        steps,
    };

    let suite = [
        mk("md_1", "CLI Supported", STEP_CLI),
        mk("md_2", "GUI Supported", STEP_GUI),
        mk("md_3", "Unwired Passive", STEP_PASSIVE),
    ];

    let multi =
        run_multi_driver_suite_report(&suite, &reg, DriverSelection::All, DEFAULT_BASE_SEED, 1);
    assert!(
        multi.is_ok(),
        "unsupported scenarios must never fail the build"
    );
    assert_eq!(multi.reports.len(), 4);

    // in-process: all 3 applicable, supported & passed
    let ip = &multi.reports[0];
    assert_eq!(ip.driver, DriverKind::InProcess);
    assert_eq!(ip.applicable_count(), 3);
    assert_eq!(ip.supported_count(), 3);
    assert_eq!(ip.active_passed, 3);
    assert_eq!(ip.unsupported_by_driver, 0);
    assert_eq!(ip.not_applicable_to_driver, 0);

    // cli: 1 passed (`cli exercised`), 1 not applicable (`gui only`), 1 unsupported (`passive unwired` fake-pass guard!)
    let cli = &multi.reports[1];
    assert_eq!(cli.driver, DriverKind::Cli);
    assert_eq!(cli.applicable_count(), 2);
    assert_eq!(cli.supported_count(), 1);
    assert_eq!(cli.active_passed, 1);
    assert_eq!(cli.active_failed, 0);
    assert_eq!(cli.unsupported_by_driver, 1);
    assert_eq!(cli.not_applicable_to_driver, 1);

    // gui: 1 passed (`gui only`), 1 not applicable (`cli exercised`), 1 unsupported (`passive unwired` fake-pass guard!)
    let gui = &multi.reports[2];
    assert_eq!(gui.driver, DriverKind::Gui);
    assert_eq!(gui.applicable_count(), 2);
    assert_eq!(gui.supported_count(), 1);
    assert_eq!(gui.active_passed, 1);
    assert_eq!(gui.active_failed, 0);
    assert_eq!(gui.unsupported_by_driver, 1);
    assert_eq!(gui.not_applicable_to_driver, 1);

    // mcp: 1 passed (`cli exercised`), 1 not applicable (`gui only`), 1 unsupported (`passive unwired` fake-pass guard!)
    let mcp = &multi.reports[3];
    assert_eq!(mcp.driver, DriverKind::Mcp);
    assert_eq!(mcp.applicable_count(), 2);
    assert_eq!(mcp.supported_count(), 1);
    assert_eq!(mcp.active_passed, 1);
    assert_eq!(mcp.active_failed, 0);
    assert_eq!(mcp.unsupported_by_driver, 1);
    assert_eq!(mcp.not_applicable_to_driver, 1);

    let term = multi.format_terminal();
    assert!(term.contains("Multi-Driver Behavior Report — PASS"));
    assert!(term.contains("Applicable"));
    assert!(term.contains("Not Yet Supported"));
    assert!(term.contains("Not Applicable"));
    assert!(term.contains("in-process"));
    assert!(term.contains("cli"));
    assert!(term.contains("gui"));
    assert!(term.contains("mcp"));

    let md = multi.format_markdown();
    assert!(md.contains(
        "| Driver | Total | Applicable | Supported | Passed | Failed | Ignored | Disabled | Not Yet Supported | Not Applicable |"
    ));
    assert!(md.contains("| `in-process` | 3 | 3 | 3 | 3 | 0 | 0 | 0 | 0 | 0 |"));
    assert!(md.contains("| `cli` | 3 | 2 | 1 | 1 | 0 | 0 | 0 | 1 | 1 |"));
    assert!(md.contains("| `gui` | 3 | 2 | 1 | 1 | 0 | 0 | 0 | 1 | 1 |"));
    assert!(md.contains("| `mcp` | 3 | 2 | 1 | 1 | 0 | 0 | 0 | 1 | 1 |"));
}

#[test]
fn cli_driver_handles_real_cli_errors_and_exit_codes() {
    use crate::driver::{BddDriver, DriverKind, DriverProjectOpenOutcome, cli::CliDriver};
    use chip_cad::CadError;
    use chip_project::TempExtractGuard;

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "bdd_unit_cli_driver_{}_{nanos}",
        std::process::id()
    ));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let tmp = TempExtractGuard::new(dir);

    let mut drv = CliDriver::new();
    assert_eq!(drv.kind(), DriverKind::Cli);

    // 1. Corrupt STEP file returns structured CadError via real `chipcutter inspect`
    let step_path = tmp.path().join("broken.step");
    assert!(std::fs::write(&step_path, b"NOT A VALID STEP FILE").is_ok());
    let step_res = drv.attempt_import_step_file(&step_path);
    assert!(
        matches!(
            step_res,
            Ok(Err(CadError::StepParse(_) | CadError::NoGeometry))
        ),
        "expected structured STEP parse failure from CliDriver, got: {step_res:?}"
    );

    // 2. Future schema version `.chip.toml` returns UnsupportedVersion via real `chipcutter validate`
    let future_path = tmp.path().join("future.chip.toml");
    assert!(
        std::fs::write(
            &future_path,
            b"schema_version = 999\nproject_name = \"Future\"\n"
        )
        .is_ok()
    );
    let open_res = drv.open_project_file(&future_path);
    assert!(
        matches!(
            open_res,
            Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                found: Some(999),
                ..
            })
        ),
        "expected UnsupportedVersion(999) from CliDriver, got: {open_res:?}"
    );

    // 3. Corrupt TOML syntax returns ParseError via real `chipcutter validate`
    let corrupt_path = tmp.path().join("corrupt.chip.toml");
    assert!(std::fs::write(&corrupt_path, b"schema_version = [unclosed").is_ok());
    let bad_open = drv.open_project_file(&corrupt_path);
    assert!(
        matches!(bad_open, Ok(DriverProjectOpenOutcome::ParseError(_))),
        "expected ParseError from CliDriver, got: {bad_open:?}"
    );

    // 4. GUI requirement cleanly returns NotApplicableToDriver on CliDriver
    assert!(matches!(
        drv.require_gui("browser hover"),
        Err(StepError::NotApplicableToDriver {
            driver: DriverKind::Cli,
            ..
        })
    ));
}

#[test]
fn cli_driver_feeds_and_material_preset_json_roundtrip() {
    use chip_tools::{ALUMINUM_6061_T6_ID, ALUMINUM_7075_T6_ID, default_starter_tool_library};

    use crate::driver::{BddDriver as _, CliDriver, DriverFeedsCalcRequest};

    let mut drv = CliDriver::new();
    let calc = drv.calculate_feeds_and_speeds(&DriverFeedsCalcRequest {
        diameter_mm: 6.0,
        flutes: 3,
        vc_initial_m_min: 180.0,
        fz_initial_mm_tooth: 0.04,
        vc_updated_m_min: 240.0,
        rpm_updated: 12_000.0,
        fz_updated_mm_tooth: 0.05,
        vf_updated_mm_min: 1500.0,
        stepover_mm: 0.6,
    });
    assert!(calc.is_ok(), "CliDriver tools calc failed: {calc:?}");
    if let Ok(res) = calc {
        assert!(res.preset_after_vc_lock.spindle_rpm > 0.0);
        assert!(res.thinning_hint.is_some());
        assert!(res.no_thinning_hint.is_none());
        assert!(res.adaptive_feed > res.preset_after_vc_lock.cutting_feed_mm_min * 0.5);
    }

    let starter = default_starter_tool_library();
    let Some(first_tool) = starter.tools.first() else {
        panic!("starter tool library must not be empty");
    };
    let exact = drv.match_material_preset(first_tool, ALUMINUM_6061_T6_ID);
    assert!(
        matches!(exact, Ok(Some(_))),
        "expected matched preset for 6061-T6 via CLI, got: {exact:?}"
    );
    let fallback = drv.match_material_preset(first_tool, ALUMINUM_7075_T6_ID);
    assert!(
        matches!(fallback, Ok(Some(_))),
        "expected aluminum family fallback preset via CLI, got: {fallback:?}"
    );
}

#[test]
fn cli_driver_post_and_machine_guard_isolation() {
    use chip_machines::builtin_machine_definitions;
    use chip_post::builtin_post_profiles;

    use crate::{
        driver::CliDriver,
        workflows::profile_guards::{
            run_machine_profile_guards_and_clone, run_post_profile_guards_and_clone,
        },
    };

    let mut drv = CliDriver::new();

    let posts = builtin_post_profiles();
    let Some(builtin_post) = posts.first() else {
        panic!("builtin post profiles must not be empty");
    };
    let post_outcome = run_post_profile_guards_and_clone(
        &mut drv,
        builtin_post,
        "bdd_unit_custom_post",
        "BDD Unit Custom Post",
        4,
    );
    assert!(
        post_outcome.is_ok(),
        "CliDriver post guard workflow failed: {post_outcome:?}"
    );
    if let Ok(po) = post_outcome {
        assert!(po.save_builtin_err.is_some());
        assert!(po.delete_builtin_err.is_some());
        assert!(po.shadow_clone_err.is_some());
        assert!(po.reloaded_custom.is_some());
        assert!(po.custom_deleted);
    }

    let machines = builtin_machine_definitions();
    let Some(builtin_machine) = machines.first() else {
        panic!("builtin machine definitions must not be empty");
    };
    let mach_outcome = run_machine_profile_guards_and_clone(
        &mut drv,
        builtin_machine,
        "bdd_unit_custom_mach",
        "BDD Unit Custom Machine",
        450.0,
    );
    assert!(
        mach_outcome.is_ok(),
        "CliDriver machine guard workflow failed: {mach_outcome:?}"
    );
    if let Ok(mo) = mach_outcome {
        assert!(mo.save_builtin_err.is_some());
        assert!(mo.delete_builtin_err.is_some());
        assert!(mo.shadow_clone_err.is_some());
        assert!(mo.reloaded_custom.is_some());
        assert!(mo.builtin_still_readonly);
    }
}

#[test]
fn cli_driver_sketch_keepout_and_error_propagation() {
    use chip_cad::{CadDocument, FaceId};
    use chip_cam::{
        BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, Operation, OperationKind, Setup,
        SharedAvoidRegion, StockConfig, WcsOriginMode, WorkOffsetSlot,
    };
    use chip_math::ParamLength;
    use chip_project::ProjectDocument;
    use chip_sketch::{
        HersheyFontKind, SketchAnchor, SketchFontSource, SketchLayer, SketchPlaneRef,
        SketchTextSpec, TextHAlign, TextVAlign,
    };

    use crate::driver::{
        BddDriver as _, CliDriver, DriverKind, DriverParametricSketchSpec, GuiDriver,
    };

    let mut drv = CliDriver::new();

    // 1. Author parametric sketch + toggle construction + add Hershey text via real CLI
    let mut proj = ProjectDocument::new("BDD Unit Sketch Project");
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let mut op = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
    op.passes.max_stepdown = ParamLength::from_mm(2.0);
    setup.operations.push(op);
    proj.setups = vec![setup];

    let spec = DriverParametricSketchSpec {
        setup_id: "setup_1".to_string(),
        sketch_id: "sk_param".to_string(),
        sketch_name: "Param Sketch".to_string(),
        rect_entity_id: "e_rect".to_string(),
        pattern_entity_id: "e_bolt".to_string(),
        margin_mm: 6.0,
        corner_radius_mm: 2.0,
        bolt_circle_dia_mm: 24.0,
        hole_dia_mm: 5.0,
        hole_count: 4,
        start_angle_deg: 0.0,
    };
    let author_res = drv.author_parametric_sketch(&mut proj, &spec);
    assert!(
        author_res.is_ok(),
        "CliDriver author_parametric_sketch failed: {author_res:?}"
    );
    assert_eq!(proj.sketches.len(), 1);
    assert_eq!(proj.sketches[0].entities.len(), 2);

    let constr_res = drv.set_sketch_entity_construction(&mut proj, "sk_param", "e_rect", true);
    assert!(
        constr_res.is_ok(),
        "CliDriver set_sketch_entity_construction failed: {constr_res:?}"
    );
    assert!(proj.sketches[0].entities[0].is_construction);

    let mut text_sk = SketchLayer::new("sk_txt", "Text Sketch", "setup_1");
    text_sk.anchor = SketchAnchor::SetupXy {
        setup_id: "setup_1".to_string(),
        plane_ref: SketchPlaneRef::StockTop,
        z_offset: ParamLength::from_mm(0.0),
    };
    proj.sketches.push(text_sk);
    let text_spec = SketchTextSpec {
        content: "CHIP".to_string(),
        font: SketchFontSource::Hershey {
            font: HersheyFontKind::SimplexSans,
        },
        cap_height: ParamLength::from_mm(8.0),
        x: ParamLength::from_mm(0.0),
        y: ParamLength::from_mm(0.0),
        rotation_deg: 0.0,
        h_align: TextHAlign::Center,
        v_align: TextVAlign::Middle,
        letter_spacing: ParamLength::from_mm(0.0),
        line_spacing_factor: 1.25,
        mirror_x: false,
        arc_fit_tolerance_mm: 0.05,
    };
    let text_res = drv.add_typography_sketch(&mut proj, "sk_txt", &text_spec);
    assert!(
        matches!(text_res, Ok(ref loops) if !loops.is_empty()),
        "CliDriver add_typography_sketch failed: {text_res:?}"
    );

    // 2. Link shared keep-out region via `chipcutter keepout link`
    proj.avoid_regions.push(SharedAvoidRegion {
        id: "ko_1".to_string(),
        name: "Clamp 1".to_string(),
        suppressed: false,
        selections: Vec::new(),
        fixture_ids: Vec::new(),
        radial_clearance: Some(ParamLength::from_mm(2.0)),
        axial_clearance: Some(ParamLength::from_mm(2.0)),
    });
    let op_ids = vec!["op_1".to_string()];
    let link_res = drv.link_shared_keepout(&mut proj, 0, "ko_1", &op_ids, None);
    assert!(
        link_res.is_ok(),
        "CliDriver link_shared_keepout failed: {link_res:?}"
    );
    assert!(
        proj.setups[0].operations[0]
            .avoid
            .shared_region_ids
            .iter()
            .any(|id| id == "ko_1")
    );

    // 3. Error propagation: editing nonexistent operation ID fails cleanly (not silent ok)
    let bad_edit = drv.edit_operation_stepdown(&mut proj, 0, "op_nonexistent", 1.5, None);
    assert!(
        matches!(bad_edit, Err(StepError::Execution(_))),
        "expected Execution error for nonexistent op edit, got: {bad_edit:?}"
    );

    // 4. Error propagation: measuring corrupt STEP bytes fails cleanly via `chipcutter measure`
    let bad_measure = drv.measure_single_bore(
        &CadDocument::empty(),
        Some(("broken.step", b"NOT A STEP")),
        FaceId(0),
    );
    assert!(
        matches!(bad_measure, Err(StepError::Execution(_))),
        "expected Execution error for corrupt STEP measure, got: {bad_measure:?}"
    );

    // 5. GuiDriver executes link_shared_keepout natively via headless ChipCutterApp
    let mut gui = GuiDriver::new();
    proj.setups[0].operations[0].avoid.shared_region_ids.clear();
    let gui_res = gui.link_shared_keepout(&mut proj, 0, "ko_1", &op_ids, None);
    assert!(
        gui_res.is_ok(),
        "expected GuiDriver link_shared_keepout to succeed, got: {gui_res:?}"
    );
    assert!(
        proj.setups[0].operations[0]
            .avoid
            .shared_region_ids
            .iter()
            .any(|id| id == "ko_1")
    );
    assert_eq!(gui.kind(), DriverKind::Gui);
}

#[test]
fn gui_driver_handles_errors_and_not_applicable_cli_build() {
    use chip_cad::{CadDocument, CadError, FaceId};
    use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};

    use crate::driver::{BddDriver as _, DriverKind, DriverProjectOpenOutcome, GuiDriver};

    let dir = match create_private_temp_extract_dir("bdd_unit_gui_driver") {
        Ok(d) => d,
        Err(e) => panic!("create temp dir failed: {e}"),
    };
    let tmp = TempExtractGuard::new(dir);

    let mut drv = GuiDriver::new();
    assert_eq!(drv.kind(), DriverKind::Gui);
    assert!(drv.require_gui("browser hover").is_ok());

    // 1. Corrupt STEP file returns structured CadError via ChipCutterApp::import_step_headless
    let step_path = tmp.path().join("broken.step");
    assert!(std::fs::write(&step_path, b"NOT A VALID STEP FILE").is_ok());
    let step_res = drv.attempt_import_step_file(&step_path);
    assert!(
        matches!(
            step_res,
            Ok(Err(CadError::StepParse(_) | CadError::NoGeometry))
        ),
        "expected structured STEP parse failure from GuiDriver, got: {step_res:?}"
    );

    // 2. Future schema version `.chip.toml` returns UnsupportedVersion via open_project_headless
    let future_path = tmp.path().join("future.chip.toml");
    assert!(
        std::fs::write(
            &future_path,
            b"schema_version = 999\nproject_name = \"Future\"\n"
        )
        .is_ok()
    );
    let open_res = drv.open_project_file(&future_path);
    assert!(
        matches!(
            open_res,
            Ok(DriverProjectOpenOutcome::UnsupportedVersion {
                found: Some(999),
                ..
            })
        ),
        "expected UnsupportedVersion(999) from GuiDriver, got: {open_res:?}"
    );

    // 3. Corrupt TOML syntax returns ParseError via open_project_headless
    let corrupt_path = tmp.path().join("corrupt.chip.toml");
    assert!(std::fs::write(&corrupt_path, b"schema_version = [unclosed").is_ok());
    let bad_open = drv.open_project_file(&corrupt_path);
    assert!(
        matches!(bad_open, Ok(DriverProjectOpenOutcome::ParseError(_))),
        "expected ParseError from GuiDriver, got: {bad_open:?}"
    );

    // 4. Editing nonexistent operation returns Execution error
    let mut proj = ProjectDocument::new("GUI Error Check");
    let bad_edit = drv.edit_operation_stepdown(&mut proj, 0, "op_missing", 2.0, None);
    assert!(
        matches!(bad_edit, Err(StepError::Execution(_))),
        "expected Execution error for nonexistent op edit, got: {bad_edit:?}"
    );

    // 5. Measuring corrupt STEP bytes returns Execution error
    let bad_measure = drv.measure_single_bore(
        &CadDocument::empty(),
        Some(("broken.step", b"NOT A STEP")),
        FaceId(0),
    );
    assert!(
        matches!(bad_measure, Err(StepError::Execution(_))),
        "expected Execution error for corrupt STEP measure, got: {bad_measure:?}"
    );

    // 6. CLI-only build on disk cleanly returns NotApplicableToDriver on GuiDriver
    let out_dir = tmp.path().join("out");
    let cli_only = drv.run_cli_build_on_disk(&future_path, &out_dir);
    assert!(
        matches!(
            cli_only,
            Err(StepError::NotApplicableToDriver {
                driver: DriverKind::Gui,
                ..
            })
        ),
        "expected NotApplicableToDriver for run_cli_build_on_disk on GuiDriver, got: {cli_only:?}"
    );
}

#[test]
fn gui_driver_profile_guards_feeds_and_home_config_isolation() {
    use chip_machines::builtin_machine_definitions;
    use chip_post::builtin_post_profiles;
    use chip_tools::{ALUMINUM_6061_T6_ID, ALUMINUM_7075_T6_ID, default_starter_tool_library};

    use crate::driver::{BddDriver as _, DriverFeedsCalcRequest, GuiDriver};

    let prefs_path = chip_gui::prefs::default_prefs_path();
    let prefs_before = prefs_path
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());

    let mut drv = GuiDriver::new();

    // 1. Coupled feeds/speeds & radial chip thinning via headless ChipCutterApp
    let calc = drv.calculate_feeds_and_speeds(&DriverFeedsCalcRequest {
        diameter_mm: 6.0,
        flutes: 3,
        vc_initial_m_min: 180.0,
        fz_initial_mm_tooth: 0.04,
        vc_updated_m_min: 240.0,
        rpm_updated: 12_000.0,
        fz_updated_mm_tooth: 0.05,
        vf_updated_mm_min: 1500.0,
        stepover_mm: 0.6,
    });
    assert!(calc.is_ok(), "GuiDriver feeds calc failed: {calc:?}");
    if let Ok(res) = calc {
        assert!(res.preset_after_vc_lock.spindle_rpm > 0.0);
        assert!(res.thinning_hint.is_some());
        assert!(res.no_thinning_hint.is_none());
    }

    // 2. Material preset matching (exact + family fallback)
    let starter = default_starter_tool_library();
    let Some(first_tool) = starter.tools.first() else {
        panic!("starter tool library must not be empty");
    };
    assert!(matches!(
        drv.match_material_preset(first_tool, ALUMINUM_6061_T6_ID),
        Ok(Some(_))
    ));
    assert!(matches!(
        drv.match_material_preset(first_tool, ALUMINUM_7075_T6_ID),
        Ok(Some(_))
    ));

    // 3. Post & Machine built-in read-only guards + custom clone/delete strictly isolated from $HOME
    let posts = builtin_post_profiles();
    let Some(builtin_post) = posts.first() else {
        panic!("builtin post profiles must not be empty");
    };
    let post_out = crate::workflows::profile_guards::run_post_profile_guards_and_clone(
        &mut drv,
        builtin_post,
        "bdd_gui_unit_post",
        "BDD GUI Unit Post",
        4,
    );
    assert!(
        post_out.is_ok(),
        "GuiDriver post guard workflow failed: {post_out:?}"
    );
    if let Ok(po) = post_out {
        assert!(po.save_builtin_err.is_some());
        assert!(po.delete_builtin_err.is_some());
        assert!(po.shadow_clone_err.is_some());
        assert!(po.reloaded_custom.is_some());
        assert!(po.custom_deleted);
    }

    let machines = builtin_machine_definitions();
    let Some(builtin_machine) = machines.first() else {
        panic!("builtin machine definitions must not be empty");
    };
    let mach_out = crate::workflows::profile_guards::run_machine_profile_guards_and_clone(
        &mut drv,
        builtin_machine,
        "bdd_gui_unit_mach",
        "BDD GUI Unit Machine",
        450.0,
    );
    assert!(
        mach_out.is_ok(),
        "GuiDriver machine guard workflow failed: {mach_out:?}"
    );
    if let Ok(mo) = mach_out {
        assert!(mo.save_builtin_err.is_some());
        assert!(mo.delete_builtin_err.is_some());
        assert!(mo.shadow_clone_err.is_some());
        assert!(mo.reloaded_custom.is_some());
        assert!(mo.builtin_still_readonly);
    }

    let prefs_after = prefs_path
        .as_deref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    assert_eq!(
        prefs_before, prefs_after,
        "GuiDriver headless operations must never create or modify $HOME prefs.toml"
    );
}

#[test]
fn multi_driver_report_has_unsupported_distinguishes_unsupported_from_not_applicable() {
    use crate::{
        driver::{DriverKind, DriverSelection},
        run_multi_driver_suite_report,
    };

    fn cli_only_step(w: &mut BddWorld) -> Result<(), StepError> {
        if w.driver_kind == DriverKind::Gui {
            return Err(StepError::NotApplicableToDriver {
                driver: DriverKind::Gui,
                action: "cli-only build".to_string(),
            });
        }
        w.mark_driver_exercised();
        Ok(())
    }

    fn gui_only_step(w: &mut BddWorld) -> Result<(), StepError> {
        w.require_gui("gui-only hover")
    }

    fn unwired_step(_w: &mut BddWorld) -> Result<(), StepError> {
        Ok(())
    }

    let mut reg = StepRegistry::new();
    reg.register(StepKind::When, "cli only", &[], cli_only_step);
    reg.register(StepKind::When, "gui only", &[], gui_only_step);
    reg.register(StepKind::When, "unwired", &[], unwired_step);

    const STEP_CLI: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "cli only",
    }];
    const STEP_GUI: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "gui only",
    }];
    const STEP_UNWIRED: &[StepSpec] = &[StepSpec {
        kind: StepKind::When,
        text: "unwired",
    }];

    let mk = |id: &'static str, name: &'static str, steps: &'static [StepSpec]| ScenarioSpec {
        id,
        file_path: "behavior/test/parity_gate.feature",
        scenario_line: 1,
        feature_name: "Parity Gate Synthetic",
        feature_description: "",
        scenario_name: name,
        outline_name: None,
        example_row: None,
        tags: &["cad"],
        execution_mode: ExecutionMode::Active,
        steps,
    };

    // 1. Suite with permanently out-of-surface `not_applicable_to_driver > 0` on both `cli` and `gui`
    //    but ZERO `unsupported_by_driver` MUST pass `has_unsupported() == false`.
    let clean_parity_suite = [
        mk("pg_1", "CLI Only Action", STEP_CLI),
        mk("pg_2", "GUI Only Action", STEP_GUI),
    ];
    let clean_report = run_multi_driver_suite_report(
        &clean_parity_suite,
        &reg,
        DriverSelection::All,
        DEFAULT_BASE_SEED,
        1,
    );
    assert!(clean_report.is_ok());
    assert!(
        !clean_report.has_unsupported(),
        "not_applicable_to_driver must NOT trigger has_unsupported()"
    );
    assert_eq!(clean_report.total_unsupported(), 0);
    assert_eq!(clean_report.reports[1].not_applicable_to_driver, 1);
    assert!(!clean_report.reports[1].has_unsupported());
    assert_eq!(clean_report.reports[2].not_applicable_to_driver, 1);
    assert!(!clean_report.reports[2].has_unsupported());

    // 2. Adding a single unwired scenario triggers `unsupported_by_driver > 0` on `cli`, `gui`,
    //    and `mcp`, so `has_unsupported()` MUST return `true` and `total_unsupported()` MUST equal 3!
    let backlog_suite = [
        mk("pg_1", "CLI Only Action", STEP_CLI),
        mk("pg_2", "GUI Only Action", STEP_GUI),
        mk("pg_3", "Unwired Action", STEP_UNWIRED),
    ];
    let backlog_report = run_multi_driver_suite_report(
        &backlog_suite,
        &reg,
        DriverSelection::All,
        DEFAULT_BASE_SEED,
        1,
    );
    assert!(backlog_report.is_ok());
    assert!(
        backlog_report.has_unsupported(),
        "unsupported_by_driver > 0 MUST trigger has_unsupported()"
    );
    assert_eq!(backlog_report.total_unsupported(), 3);
    assert!(!backlog_report.reports[0].has_unsupported());
    assert!(backlog_report.reports[1].has_unsupported());
    assert!(backlog_report.reports[2].has_unsupported());
    assert!(backlog_report.reports[3].has_unsupported());
}

#[test]
fn negative_fixture_plate_verifiers_catch_grid_drift_header_and_collision_defects() {
    use chip_cam::{
        FixtureBody, FixtureKind, FixturePlatePin, FixturePlatePreset, GeneratedToolpath,
        GridCoord, MotionRole, PinWcsZDatum, ProbedPinDatumSummary, SegmentMotion3D, Setup,
        StockConfig, ToolpathSegment3D, ToolpathStats, WorkOffsetSlot,
        resolve_setup_fixtures_parametric,
    };
    use chip_math::{DVec3, DisplayUnit, ParamLength};
    use chip_post::PostOutputFile;
    use chip_tools::default_starter_tool_library;

    use crate::steps::fixture_plate::{
        verify_datum_header_contract, verify_plate_grid_parity, verify_probed_pin_at_wcs_zero,
        verify_toolpath_avoids_resolved_fixtures,
    };

    // 1. Grid-parity violations (pin on even threaded hole; clamp on odd reamed hole)
    assert!(verify_plate_grid_parity(&[GridCoord::new(2, 0)], &[GridCoord::new(0, 0)]).is_err());
    assert!(verify_plate_grid_parity(&[GridCoord::new(1, 0)], &[GridCoord::new(1, 0)]).is_err());
    assert!(verify_plate_grid_parity(&[GridCoord::new(-3, 0)], &[GridCoord::new(-4, -2)]).is_ok());

    // 2. Non-zero pin WCS drift
    let mut datum = ProbedPinDatumSummary {
        fixture_id: "plate_1".to_string(),
        fixture_name: "SMW 20mm".to_string(),
        pin_id: "pin_1".to_string(),
        pin_name: "Datum Pin A".to_string(),
        grid_coord: GridCoord::new(-3, 0),
        grid_pitch_mm: 20.0,
        pin_diameter_mm: 6.0,
        z_datum: PinWcsZDatum::StockTop,
        wcs_anchored_to_pin: true,
        pin_xy_wcs_mm: [0.05, 0.0],
        wcs_origin_from_pin_xy_mm: [0.0, 0.0],
        part_center_from_pin_xy_mm: [60.0, 0.0],
        stock_center_from_pin_xy_mm: [60.0, 0.0],
        secondary_pins: Vec::new(),
    };
    assert!(verify_probed_pin_at_wcs_zero(&datum).is_err());
    datum.pin_xy_wcs_mm = [0.0, 0.0];
    assert!(verify_probed_pin_at_wcs_zero(&datum).is_ok());

    // 3. Missing datum callouts & > 80 char GRBL line violation
    let mk = |content: &str, max_line_chars: usize| PostOutputFile {
        filename: "test.nc".to_string(),
        content: content.to_string(),
        line_count: 3,
        max_line_chars,
        tool_numbers: Vec::new(),
        operation_names: Vec::new(),
        est_time_sec: 0.0,
        warnings: Vec::new(),
    };
    assert!(
        verify_datum_header_contract(&mk("(Header)\nG0 X0 Y0\n", 13), true, false, true).is_err()
    );
    let ok_hdr =
        "(Datum Pin: Pin A)\n(WCS Zero:     At Datum Pin)\n(Part Center from Pin: X60 Y0)\n";
    assert!(verify_datum_header_contract(&mk(ok_hdr, 85), true, false, true).is_err());
    assert!(verify_datum_header_contract(&mk(ok_hdr, 70), true, false, true).is_ok());

    // 4. Fixture-plate dowel pin strike caught by collision verifier
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(80.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: Default::default(),
        z_align: Default::default(),
    };
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW 20mm",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Pin 1",
            GridCoord::new(-3, 0),
            6.0,
            10.0,
            true,
        ));
    }
    setup.fixtures.push(plate);
    let cad = chip_cad::CadDocument::empty();
    let resolved = setup
        .resolve_with_sketches(&cad, &[], DisplayUnit::Millimeter)
        .unwrap_or_else(|e| panic!("{e}"));
    let fixtures = resolve_setup_fixtures_parametric(&setup, &resolved, DisplayUnit::Millimeter)
        .unwrap_or_else(|e| panic!("{e}"));
    let tool = default_starter_tool_library().tools.remove(0);
    let crashing_tp = GeneratedToolpath {
        op_id: "op_crash".to_string(),
        events: Vec::new(),
        segments_wcs: vec![ToolpathSegment3D {
            start_wcs: DVec3::new(-70.0, 0.0, -8.0),
            end_wcs: DVec3::new(-50.0, 0.0, -8.0),
            motion: SegmentMotion3D::Linear {
                feed_mm_min: 600.0,
                role: MotionRole::Cut,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        }],
        stats: ToolpathStats::default(),
        tab_markers_wcs: Vec::new(),
        warnings: Vec::new(),
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    };
    assert!(verify_toolpath_avoids_resolved_fixtures(&crashing_tp, &tool, &fixtures).is_err());
}

#[test]
fn step_registry_unused_bindings_and_canonical_p38_m4_negative_assertions() {
    use chip_project::{DiagnosticSeverity, ProjectValidationReport, ValidationDiagnostic};
    use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};

    use crate::{
        driver::DriverSimResult,
        steps::{
            cam_2d::{
                verify_toolpath_generation_failed_actionably, verify_validation_report_has_error,
                verify_validation_report_has_warning,
            },
            simulation::{
                verify_zero_critical_diagnostics_in_results,
                verify_zero_fixture_collisions_in_results,
            },
        },
    };

    // 1. StepRegistry::unused_bindings catches dead bindings and clears when matched.
    let mut reg = StepRegistry::new();
    reg.when("I run stock simulation for the setup", dummy_handler_a);
    reg.when("an orphaned unused step handler", dummy_handler_b);
    let specs = [ScenarioSpec {
        id: "test_unused",
        file_path: "behavior/test.feature",
        scenario_line: 1,
        feature_name: "Test",
        feature_description: "As a CNC Machinist",
        tags: &[],
        execution_mode: ExecutionMode::Active,
        scenario_name: "Checks unused bindings",
        outline_name: None,
        example_row: None,
        steps: &[StepSpec {
            kind: StepKind::When,
            text: "I run stock simulation for the setup",
        }],
    }];
    let unused = reg.unused_bindings(&specs);
    assert_eq!(unused, vec!["When an orphaned unused step handler"]);

    // 2. Canonical validation error/warning negative assertions.
    let mut clean_report = ProjectValidationReport::default();
    assert!(matches!(
        verify_validation_report_has_error(None),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        verify_validation_report_has_error(Some(&clean_report)),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_validation_report_has_warning(Some(&clean_report)),
        Err(StepError::Assertion(_))
    ));
    clean_report.diagnostics.push(ValidationDiagnostic {
        severity: DiagnosticSeverity::Warning,
        scope: "Setup 1".to_string(),
        message: "stock exceeds travel".to_string(),
    });
    assert!(verify_validation_report_has_warning(Some(&clean_report)).is_ok());
    assert!(matches!(
        verify_validation_report_has_error(Some(&clean_report)),
        Err(StepError::Assertion(_))
    ));
    clean_report.diagnostics.push(ValidationDiagnostic {
        severity: DiagnosticSeverity::Error,
        scope: "Setup 1".to_string(),
        message: "incompatible cutter".to_string(),
    });
    assert!(verify_validation_report_has_error(Some(&clean_report)).is_ok());

    // 3. Canonical toolpath generation actionable error negative assertion.
    assert!(matches!(
        verify_toolpath_generation_failed_actionably(&[]),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_toolpath_generation_failed_actionably(&[("op".to_string(), "   ".to_string())]),
        Err(StepError::Assertion(_))
    ));
    assert!(
        verify_toolpath_generation_failed_actionably(&[(
            "op".to_string(),
            "pocket too narrow".to_string()
        )])
        .is_ok()
    );

    // 4. Canonical stock simulation zero-critical & zero-fixture-collision negative assertions.
    assert!(matches!(
        verify_zero_critical_diagnostics_in_results(&[], "test"),
        Err(StepError::MissingState(_))
    ));
    assert!(matches!(
        verify_zero_fixture_collisions_in_results(&[], "test"),
        Err(StepError::MissingState(_))
    ));
    let mut sims = vec![DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "heightfield".to_string(),
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 800.0,
        removed_volume_mm3: 200.0,
        total_time_sec: 10.0,
        critical_error_count: 0,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }];
    assert!(verify_zero_critical_diagnostics_in_results(&sims, "test").is_ok());
    assert!(verify_zero_fixture_collisions_in_results(&sims, "test").is_ok());

    sims[0].critical_error_count = 1;
    sims[0].diagnostics.push(SimDiagnostic {
        severity: SimSeverity::CriticalError,
        kind: SimIssueKind::FixtureCollision,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Op 1".to_string(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: 1.0,
        location_wcs: DVec3::ZERO,
        max_excess_mm: 2.0,
        message: "tool hit toe clamp".to_string(),
        fixture_id: Some("fix_1".to_string()),
        fixture_name: Some("Toe Clamp".to_string()),
        part_name: None,
        source_line: None,
        source_gcode: None,
    });
    assert!(matches!(
        verify_zero_critical_diagnostics_in_results(&sims, "test"),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_zero_fixture_collisions_in_results(&sims, "test"),
        Err(StepError::Assertion(_))
    ));
}
