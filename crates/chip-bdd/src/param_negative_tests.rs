//! Negative assertion unit tests for every consolidated parameterized `Then` template
//! introduced in Milestone `p39-m2` (zero `.unwrap()` / `.expect()` per workspace lints).

use std::sync::Arc;

use chip_cad::CadDocument;
use chip_cam::{MotionRole, Operation, OperationKind, Setup, ToolpathBuilder, WorkOffsetSlot};
use chip_gui::app::status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState, StatusBarSnapshot};
use chip_math::DVec3;
use chip_post::PostOutputFile;
use chip_project::{
    DiagnosticSeverity, ProjectDocument, ProjectValidationReport, ValidationDiagnostic,
};
use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};

use crate::{
    build_default_registry,
    driver::{DriverKind, DriverSimResult},
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    registry::{StepError, StepKind, StepRegistry},
    steps::{
        cam_3d::OperationLifecycleState,
        gui::{
            TrackedAgentSession, verify_status_bar_active_connections,
            verify_status_bar_plural_multi_agent,
        },
    },
    world::BddWorld,
};

fn fresh_world(id: &str) -> BddWorld {
    BddWorld::new_with_driver(
        GenCtx::for_scenario(id, DEFAULT_BASE_SEED, 0),
        DriverKind::InProcess,
    )
}

fn invoke_step(
    reg: &StepRegistry,
    kind: StepKind,
    text: &str,
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let resolved = match reg.resolve(kind, text) {
        Ok(r) => r,
        Err(err) => panic!("expected step `{kind} {text}` to resolve cleanly, got: {err}"),
    };
    resolved.invoke(world)
}

fn make_status_bar_snapshot(
    connected_agent_count: usize,
    mcp_state: StatusBarMcpPillState,
    mcp_pill_label: &str,
    mcp_tooltip: &str,
) -> StatusBarSnapshot {
    StatusBarSnapshot {
        dirty: false,
        setup_name: "Setup 1".to_string(),
        wcs_label: "G54".to_string(),
        units_label: "mm",
        sim_summary: "Heightmap (CPU)".to_string(),
        active_job: None,
        active_job_label: None,
        mcp_pill_label: mcp_pill_label.to_string(),
        mcp_state,
        mcp_tooltip: mcp_tooltip.to_string(),
        connected_agent_count,
    }
}

fn make_driver_sim(diagnostics: Vec<SimDiagnostic>) -> DriverSimResult {
    let critical_error_count = diagnostics
        .iter()
        .filter(|d| d.severity == SimSeverity::CriticalError)
        .count();
    let warning_count = diagnostics
        .iter()
        .filter(|d| d.severity == SimSeverity::Warning)
        .count();
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "Box".to_string(),
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 900.0,
        removed_volume_mm3: 100.0,
        total_time_sec: 12.0,
        critical_error_count,
        warning_count,
        diagnostics,
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }
}

fn make_sim_diag(kind: SimIssueKind, severity: SimSeverity) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind,
        op_idx: 0,
        op_id: "op_test".to_string(),
        op_name: "Test Op".to_string(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: 0.5,
        location_wcs: DVec3::ZERO,
        max_excess_mm: 1.5,
        message: "synthetic diagnostic".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    }
}

// ── 1. Multi-Agent Status Bar Active Connection Counts & Plural Indicator ────────────────────────

#[test]
fn negative_status_bar_active_connections_rejects_mismatched_counts_and_bad_plural_state() {
    let reg = build_default_registry();
    let port = 41234_u16;

    // A) Observed 0 connections (listening) must reject 1 and 2, while passing 0.
    let mut w0 = fresh_world("neg/status_bar_0");
    let snap0 = make_status_bar_snapshot(
        0,
        StatusBarMcpPillState::RunningLoopback {
            port,
            endpoint_url: format!("http://127.0.0.1:{port}/mcp"),
        },
        &format!("MCP: 127.0.0.1:{port}"),
        "Embedded MCP Server listening (Loopback)\nConnected agents: 0",
    );
    w0.gui_state.mcp_agent_status.bound_port = Some(port);
    w0.gui_state.mcp_agent_status.last_snapshot = Some(snap0);
    w0.gui_state.mcp_agent_status.last_rendered_texts = vec![format!("MCP: 127.0.0.1:{port}")];

    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 0 active connections",
            &mut w0
        )
        .is_ok()
    );
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 1 active connection",
            &mut w0
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 2 active connections",
            &mut w0
        ),
        Err(StepError::Assertion(_))
    ));

    // B) Observed 1 connection must reject 0 and 2, while passing 1.
    let mut w1 = fresh_world("neg/status_bar_1");
    let snap1 = make_status_bar_snapshot(
        1,
        StatusBarMcpPillState::ConnectedAgents {
            port,
            endpoint_url: format!("http://127.0.0.1:{port}/mcp"),
            active_agent_count: 1,
            primary_agent_label: "Antigravity Bot".to_string(),
            in_flight_tool: None,
            is_network_auth: false,
        },
        &format!("MCP: Antigravity Bot ({port})"),
        "Embedded MCP Server connected (1 active, Loopback)\n- Antigravity Bot 2.5.0 (connected 1s)",
    );
    w1.gui_state.mcp_agent_status.bound_port = Some(port);
    w1.gui_state.mcp_agent_status.active_sessions = vec![TrackedAgentSession {
        session_id: "s1".to_string(),
        sanitized_name: "Antigravity Bot".to_string(),
        sanitized_version: "2.5.0".to_string(),
    }];
    w1.gui_state.mcp_agent_status.last_snapshot = Some(snap1);
    w1.gui_state.mcp_agent_status.last_rendered_texts =
        vec![format!("MCP: Antigravity Bot ({port})")];

    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 1 active connection",
            &mut w1
        )
        .is_ok()
    );
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 0 active connections",
            &mut w1
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 2 active connections",
            &mut w1
        ),
        Err(StepError::Assertion(_))
    ));

    // C) Observed 2 connections must reject 0 and 1, and plural indicator check must reject
    //    missing agent details, non-ASCII / control chars, layout drift > 1 px, and token leaks.
    let mut w2 = fresh_world("neg/status_bar_2");
    let snap2 = make_status_bar_snapshot(
        2,
        StatusBarMcpPillState::ConnectedAgents {
            port,
            endpoint_url: format!("http://127.0.0.1:{port}/mcp"),
            active_agent_count: 2,
            primary_agent_label: "Antigravity Bot".to_string(),
            in_flight_tool: None,
            is_network_auth: false,
        },
        &format!("MCP: 2 Agents ({port})"),
        "Embedded MCP Server connected (2 active, Loopback)\n- Antigravity Bot 2.5.0 (connected 1s)\n- Claude Code 1.9 (connected 1s)",
    );
    let sessions = vec![
        TrackedAgentSession {
            session_id: "s1".to_string(),
            sanitized_name: "Antigravity Bot".to_string(),
            sanitized_version: "2.5.0".to_string(),
        },
        TrackedAgentSession {
            session_id: "s2".to_string(),
            sanitized_name: "Claude Code".to_string(),
            sanitized_version: "1.9".to_string(),
        },
    ];
    let rendered2 = vec![format!("MCP: 2 Agents ({port})")];
    w2.gui_state.mcp_agent_status.bound_port = Some(port);
    w2.gui_state.mcp_agent_status.active_sessions = sessions.clone();
    w2.gui_state.mcp_agent_status.last_snapshot = Some(snap2.clone());
    w2.gui_state.mcp_agent_status.last_rendered_texts = rendered2.clone();
    w2.gui_state.mcp_agent_status.status_bar_heights = vec![STATUS_BAR_HEIGHT; 4];

    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 2 active connections",
            &mut w2
        )
        .is_ok()
    );
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 0 active connections",
            &mut w2
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the bottom status bar displays 1 active connection",
            &mut w2
        ),
        Err(StepError::Assertion(_))
    ));

    // Defective rendered texts (missing pill label) -> fail
    assert!(matches!(
        verify_status_bar_active_connections(&snap2, &[], 2, port, None),
        Err(StepError::Assertion(_))
    ));

    // Defective tooltip missing second agent -> fail
    let mut missing_agent_snap = snap2.clone();
    missing_agent_snap.mcp_tooltip =
        "Embedded MCP Server connected (2 active, Loopback)\n- Antigravity Bot 2.5.0".to_string();
    assert!(matches!(
        verify_status_bar_plural_multi_agent(
            &missing_agent_snap,
            &rendered2,
            port,
            &sessions,
            &[STATUS_BAR_HEIGHT; 4],
            None
        ),
        Err(StepError::Assertion(_))
    ));

    // Defective tooltip containing non-ASCII / control char -> fail
    let mut unsanitized_snap = snap2.clone();
    unsanitized_snap.mcp_tooltip.push('\x07');
    assert!(matches!(
        verify_status_bar_plural_multi_agent(
            &unsanitized_snap,
            &rendered2,
            port,
            &sessions,
            &[STATUS_BAR_HEIGHT; 4],
            None
        ),
        Err(StepError::Assertion(_))
    ));

    // Defective status bar layout drift (> 1.0 px) -> fail
    assert!(matches!(
        verify_status_bar_plural_multi_agent(
            &snap2,
            &rendered2,
            port,
            &sessions,
            &[
                STATUS_BAR_HEIGHT,
                STATUS_BAR_HEIGHT,
                STATUS_BAR_HEIGHT + 2.5,
                STATUS_BAR_HEIGHT
            ],
            None
        ),
        Err(StepError::Assertion(_))
    ));

    // Defective bearer token leak in tooltip -> fail
    let secret = "chip_secret_bearer_token_0123456789abcdef";
    let mut leaked_snap = snap2;
    leaked_snap.mcp_tooltip.push_str(secret);
    assert!(matches!(
        verify_status_bar_plural_multi_agent(
            &leaked_snap,
            &rendered2,
            port,
            &sessions,
            &[STATUS_BAR_HEIGHT; 4],
            Some(secret)
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 2. CriticalSimDiagnostic Template ────────────────────────────────────────────────────────────

fn seed_synthetic_sim_world(id: &str, diagnostics: Vec<SimDiagnostic>) -> BddWorld {
    let mut world = fresh_world(id);
    let mut proj = ProjectDocument::new("Synthetic Sim");
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.stock = chip_cam::StockConfig::FixedBox {
        width_x: chip_math::ParamLength::from_mm(40.0),
        depth_y: chip_math::ParamLength::from_mm(30.0),
        height_z: chip_math::ParamLength::from_mm(10.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    let empty_doc = CadDocument::empty();
    let resolved = match setup.resolve(&empty_doc, chip_math::DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve synthetic setup failed: {e}"),
    };
    let input = chip_sim::SetupSimulationInput::new(&empty_doc, &resolved, &[])
        .with_resolution(chip_sim::SimResolution::Standard)
        .with_engine(chip_sim::SimEngineKind::Heightmap)
        .with_backend_choice(chip_sim::SimComputeBackendChoice::Cpu);
    let mut sim = match chip_sim::run_setup_simulation(&input) {
        Ok(r) => r,
        Err(e) => panic!("synthetic empty sim failed: {e}"),
    };
    sim.diagnostics = diagnostics.clone();
    proj.setups = vec![setup];
    world.install_project(proj);
    world.cad_doc = Some(empty_doc);
    world.record_sim_result(sim);
    world.driver_sim_results.push(make_driver_sim(diagnostics));
    world
}

#[test]
fn negative_critical_sim_diagnostic_template_rejects_clean_and_wrong_kind_results() {
    let reg = build_default_registry();

    // Clean simulation (0 diagnostics) must fail all 4 CriticalSimDiagnostic variants.
    let mut clean = seed_synthetic_sim_world("neg/sim_clean", Vec::new());
    clean.simulation.clamp_strike_sim = Some(make_driver_sim(Vec::new()));

    for step in [
        "setup stock simulation reports critical fixture-collision diagnostic",
        "setup stock simulation reports critical rapid-crash diagnostic",
        "setup stock simulation reports critical target-part-gouge diagnostic",
        "setup stock simulation reports critical tool-holder-collision diagnostic",
    ] {
        let res = invoke_step(&reg, StepKind::Then, step, &mut clean);
        assert!(
            matches!(res, Err(StepError::Assertion(_))),
            "expected `{step}` to fail on clean sim result, got {res:?}"
        );
    }

    // Mismatched kind (RapidIntoStock reported when expecting TargetPartGouge / ToolHolderCollision
    // / FixtureCollision) and non-critical severity (Warning instead of CriticalError) must fail.
    let mut mismatched = seed_synthetic_sim_world(
        "neg/sim_mismatch",
        vec![
            make_sim_diag(SimIssueKind::RapidIntoStock, SimSeverity::CriticalError),
            make_sim_diag(SimIssueKind::FixtureCollision, SimSeverity::Warning),
        ],
    );
    mismatched.simulation.clamp_strike_sim = Some(make_driver_sim(vec![make_sim_diag(
        SimIssueKind::FixtureCollision,
        SimSeverity::Warning,
    )]));

    for step in [
        "setup stock simulation reports critical fixture-collision diagnostic",
        "setup stock simulation reports critical target-part-gouge diagnostic",
        "setup stock simulation reports critical tool-holder-collision diagnostic",
    ] {
        let res = invoke_step(&reg, StepKind::Then, step, &mut mismatched);
        assert!(
            matches!(res, Err(StepError::Assertion(_))),
            "expected `{step}` to fail on mismatched/non-critical diagnostic, got {res:?}"
        );
    }
    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "setup stock simulation reports critical rapid-crash diagnostic",
            &mut mismatched
        )
        .is_ok()
    );
}

// ── 3. ValidationSeverity Template ───────────────────────────────────────────────────────────────

#[test]
fn negative_validation_severity_template_rejects_clean_and_mismatched_severity() {
    let reg = build_default_registry();

    // Clean report rejects `validation-warning` while passing `zero-errors`.
    let mut clean = fresh_world("neg/val_clean");
    clean.cam_2d.validation_report = Some(ProjectValidationReport::default());
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "project validation reports validation-warning",
            &mut clean
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "project validation reports zero-errors",
            &mut clean
        )
        .is_ok()
    );

    // Warning-only report passes `validation-warning`.
    let mut warn_only = fresh_world("neg/val_warn");
    warn_only.cam_2d.validation_report = Some(ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "Setup 1".to_string(),
            message: "advisory warning".to_string(),
        }],
    });
    assert!(
        invoke_step(
            &reg,
            StepKind::Then,
            "project validation reports validation-warning",
            &mut warn_only
        )
        .is_ok()
    );

    // Error-only report rejects both `validation-warning` and `zero-errors`.
    let mut err_only = fresh_world("neg/val_err");
    err_only.cam_2d.validation_report = Some(ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Setup 1".to_string(),
            message: "blocking error".to_string(),
        }],
    });
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "project validation reports validation-warning",
            &mut err_only
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "project validation reports zero-errors",
            &mut err_only
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 4. ViewportPickRole Template ─────────────────────────────────────────────────────────────────

#[test]
fn negative_viewport_pick_role_template_rejects_missing_or_unbound_picks() {
    let reg = build_default_registry();
    let mut world = fresh_world("neg/vp_pick");
    world.cad_doc = Some(CadDocument::empty());
    world.gui_state.vp_plate_dims = [60.0, 40.0, 12.0];
    world.gui_state.vp_target_hole_xyr = (30.0, 20.0, 4.0);

    for step in [
        "the cutting target viewport picks bind the exact targeted planar face and cylindrical bore",
        "the keep-out target viewport picks bind the exact targeted planar face and cylindrical bore",
    ] {
        let res = invoke_step(&reg, StepKind::Then, step, &mut world);
        assert!(
            matches!(res, Err(StepError::Assertion(_))),
            "expected `{step}` to fail when no target faces are bound, got {res:?}"
        );
    }
}

// ── 5. SuppressionOutput Template ────────────────────────────────────────────────────────────────

#[test]
fn negative_suppression_output_template_rejects_leaked_suppressed_op() {
    let reg = build_default_registry();
    let mut world = fresh_world("neg/suppression");

    let mut project = ProjectDocument::new("Suppression Neg Test");
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.operations.push(Operation::new(
        "op_rough",
        "Roughing",
        OperationKind::Pocket2D,
    ));
    setup
        .operations
        .push(Operation::new("op_rest", "Rest", OperationKind::Pocket2D));
    let mut sup = Operation::new("op_sup", "Suppressed Extra Op", OperationKind::Pocket2D);
    sup.suppressed = true;
    setup.operations.push(sup);
    project.setups = vec![setup];
    world.install_project(project);

    // Defective state: suppressed op appeared in generated toolpath cache AND in posted G-code.
    world.cam_3d.lifecycle = Some(OperationLifecycleState {
        suppressed_op_name: "Suppressed Extra Op".to_string(),
        suppressed_tool_number: 7,
        active_ops_generated_before_edit: true,
        suppressed_op_cached_before_edit: true,
    });
    world.posted_files.push(PostOutputFile {
        filename: "job.nc".to_string(),
        content: "(Suppressed Extra Op)\nT7 M6\nM30\n".to_string(),
        tool_numbers: vec![1, 7],
        operation_names: vec!["Roughing".to_string(), "Suppressed Extra Op".to_string()],
        est_time_sec: 10.0,
        line_count: 3,
        max_line_chars: 21,
        warnings: Vec::new(),
    });

    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the suppressed operation is excluded from the generated-toolpaths",
            &mut world
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the suppressed operation is excluded from the posted-gcode",
            &mut world
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 6. PostRejectReason Template ─────────────────────────────────────────────────────────────────

#[test]
fn negative_post_reject_reason_template_rejects_missing_or_unclear_errors() {
    let reg = build_default_registry();

    // Posting succeeded (None error) -> both variants MUST fail.
    let mut ok_world = fresh_world("neg/post_ok");
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "G-code posting rejects with empty-setup error",
            &mut ok_world
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "G-code posting rejects with unsafe-control-characters error",
            &mut ok_world
        ),
        Err(StepError::Assertion(_))
    ));

    // Opaque error message lacking safety/empty explanation -> both variants MUST fail.
    let mut vague_world = fresh_world("neg/post_vague");
    vague_world.post_state.empty_setup_post_err = Some("unknown failure".to_string());
    vague_world.post_state.ctrl_char_post_err = Some("unknown failure".to_string());
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "G-code posting rejects with empty-setup error",
            &mut vague_world
        ),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "G-code posting rejects with unsafe-control-characters error",
            &mut vague_world
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 7. UndoRestoreScope Template ─────────────────────────────────────────────────────────────────

#[test]
fn negative_undo_restore_scope_template_rejects_unrestored_preset_and_project_state() {
    let reg = build_default_registry();

    // Unrestored cutting preset -> MUST fail.
    let mut preset_world = fresh_world("neg/undo_preset");
    preset_world.materials.expected_preset_id_after_undo = Some("preset_original".to_string());
    preset_world.materials.preset_id_after_undo = Some("preset_modified".to_string());
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the operation cutting preset reverts to its prior preset ID",
            &mut preset_world
        ),
        Err(StepError::Assertion(_))
    ));

    // Failing undo/redo current-snapshot check -> MUST fail.
    let mut proj_world = fresh_world("neg/undo_project");
    proj_world.install_project(chip_project::ProjectDocument::new("Modified Job"));
    proj_world.gui_state.history_snaps = vec![
        chip_project::ProjectDocument::new("Initial Job"),
        chip_project::ProjectDocument::new("Expected Pre-Edit Job"),
    ];
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "the current project state matches the prior pre-edit snapshot",
            &mut proj_world
        ),
        Err(StepError::Assertion(_))
    ));
}

// ── 8. ThroughHoleFillBehavior Template ──────────────────────────────────────────────────────────

#[test]
fn negative_through_hole_fill_behavior_template_rejects_inverted_toolpath_state() {
    let reg = build_default_registry();
    let mut world = fresh_world("neg/through_hole");

    // Set up the real hollow ring project & CAD doc via the composable contextual Given steps.
    for step_text in [
        "a hollow-ring 3D model",
        "a 3-axis setup with rectangular-box stock",
        "a 3d-adaptive operation with a smaller-flat-endmill cutter",
        "a model-silhouette boundary with filled-through-holes",
        "a 3d-adaptive operation with a smaller-flat-endmill cutter",
        "a model-silhouette boundary with unfilled-through-holes",
    ] {
        if let Err(err) = invoke_step(&reg, StepKind::Given, step_text, &mut world) {
            panic!("hollow ring contextual step `{step_text}` failed: {err}");
        }
    }

    let r_inner = match world
        .cursor
        .require_model_features()
        .ok()
        .and_then(|f| f.inner_hole_radius_mm)
    {
        Some(r) => r,
        None => panic!("missing hollow ring ModelFeatures.inner_hole_radius_mm"),
    };
    let (fill_s, fill_o) = match world.cursor.op_by_tag(crate::context::OpTag::FilledHoles) {
        Ok(c) => c,
        Err(e) => panic!("missing FilledHoles OpTag: {e}"),
    };
    let (keep_s, keep_o) = match world.cursor.op_by_tag(crate::context::OpTag::UnfilledHoles) {
        Ok(c) => c,
        Err(e) => panic!("missing UnfilledHoles OpTag: {e}"),
    };

    // Build TWO intentionally inverted defective toolpaths:
    // 1. `tp_skips_center`: cuts only on the outer rim (far outside r_inner), violating `FilledMachinesInside`!
    let mut b_outer = ToolpathBuilder::new("op_ring_fill");
    b_outer.rapid_to(DVec3::new(r_inner + 8.0, 0.0, 5.0));
    b_outer.linear_to(
        DVec3::new(r_inner + 8.0, 0.0, -2.0),
        400.0,
        MotionRole::Plunge,
    );
    b_outer.linear_to(
        DVec3::new(r_inner + 10.0, 2.0, -2.0),
        800.0,
        MotionRole::Cut,
    );
    let tp_skips_center = Arc::new(b_outer.finish());

    // 2. `tp_cuts_center`: cuts straight through `(0, 0)` inside the void, violating `UnfilledSkips`!
    let mut b_inner = ToolpathBuilder::new("op_ring_keep");
    b_inner.rapid_to(DVec3::new(-1.0, 0.0, 5.0));
    b_inner.linear_to(DVec3::new(-1.0, 0.0, -2.0), 400.0, MotionRole::Plunge);
    b_inner.linear_to(DVec3::new(1.0, 0.0, -2.0), 800.0, MotionRole::Cut);
    let tp_cuts_center = Arc::new(b_inner.finish());

    let (fill_id, keep_id, hash_fill, hash_keep) = {
        let Some(project) = world.project.as_ref() else {
            panic!("missing hollow ring project");
        };
        let fill_id = project.setups[fill_s].operations[fill_o].id.clone();
        let keep_id = project.setups[keep_s].operations[keep_o].id.clone();
        let snap = world
            .toolpath_cache
            .snapshot_hashes(project, world.cad_revision);
        match (snap.op_hash(fill_s, fill_o), snap.op_hash(keep_s, keep_o)) {
            (Some(hf), Some(hk)) => (fill_id, keep_id, hf, hk),
            other => panic!("missing hollow ring operation hashes: {other:?}"),
        }
    };
    world
        .toolpath_cache
        .insert(&fill_id, hash_fill, tp_skips_center);
    world
        .toolpath_cache
        .insert(&keep_id, hash_keep, tp_cuts_center);

    // Inverted filled toolpath (skips central void) MUST fail `FilledMachinesInside`.
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "filling-through-holes-machines-inside the central through-hole void",
            &mut world
        ),
        Err(StepError::Assertion(_))
    ));

    // Inverted unfilled toolpath (machines inside central void) MUST fail `UnfilledSkips`.
    assert!(matches!(
        invoke_step(
            &reg,
            StepKind::Then,
            "keeping-through-holes-unfilled-skips the central through-hole void",
            &mut world
        ),
        Err(StepError::Assertion(_))
    ));
}
