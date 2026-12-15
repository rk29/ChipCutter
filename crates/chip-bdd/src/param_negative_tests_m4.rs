//! Rule 4 negative assertion unit tests for every newly consolidated parameterized `Then`
//! template introduced in Milestone `p39-m4` (zero `.unwrap()` / `.expect()` per workspace lints).

use chip_cad::{CadDocument, FaceId, MeasureSnapTarget, MeasurementResult, TopologyGraph};
use chip_cam::{
    GridCoord, MachinabilityCheckKind, MachinabilityFinding, MachinabilitySeverity, Operation,
    OperationKind, OperationMachinabilityReport, OperationStatus, PinWcsZDatum,
    ProbedPinDatumSummary, ReachAnalysisResult, Setup, SetupMachinabilityReport, WorkOffsetSlot,
};
use chip_gui::app::status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState, StatusBarSnapshot};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::{DVec2, DVec3};
use chip_post::{PostOutputFile, resolve_post_profile};
use chip_project::{
    CadReloadReport, DiagnosticSeverity, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, ValidationDiagnostic,
};
use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};
use chip_sketch::SketchLayer;
use chip_tools::{FusionImportReport, Tool, ToolLibrary};
use egui::{Pos2, Rect};

use crate::{
    build_default_registry,
    builders::{gui_harness::HeadlessBrowserSession, tools::flat_endmill},
    driver::{DriverKind, DriverProbedPinDatum, DriverProjectOpenOutcome, DriverSimResult},
    gen_ctx::{DEFAULT_BASE_SEED, GenCtx},
    registry::{StepError, StepKind, StepRegistry},
    steps::{
        cad::CadMeasureScenarioState,
        cam_3d::MachinabilityAdvisorState,
        gui::{InlineRenameCapture, KeepOutSetupHoverCapture, OpHoverCapture, TrackedAgentSession},
        keepout_reach::{
            AdvisorMachineSlot, AdvisorPowerDepthState, ReachCornerHoleState, ReachDepthNeckState,
        },
    },
    world::{BddWorld, BrowserHoverState, ReloadRebindState},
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

fn assert_fails_assertion(reg: &StepRegistry, text: &str, world: &mut BddWorld) {
    let res = invoke_step(reg, StepKind::Then, text, world);
    assert!(
        matches!(res, Err(StepError::Assertion(_))),
        "expected `Then {text}` to fail with Assertion error on defective state, got {res:?}"
    );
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

fn make_sim_diag(kind: SimIssueKind, severity: SimSeverity, op_id: &str) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind,
        op_idx: 0,
        op_id: op_id.to_string(),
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

fn make_post_file(filename: &str, content: &str) -> PostOutputFile {
    let max_line_chars = content.lines().map(str::len).max().unwrap_or(0);
    PostOutputFile {
        filename: filename.to_string(),
        content: content.to_string(),
        tool_numbers: vec![1],
        operation_names: vec!["Op 1".to_string()],
        est_time_sec: 10.0,
        line_count: content.lines().count(),
        max_line_chars,
        warnings: Vec::new(),
    }
}

fn dummy_tool(id: &str) -> Tool {
    flat_endmill(id, 1, 6.0).build()
}

fn make_reach_result(amber: usize, crimson: usize) -> ReachAnalysisResult {
    ReachAnalysisResult {
        tool_name: "Test Endmill".to_string(),
        tool_diameter_mm: 6.0,
        tool_flute_length_mm: 12.0,
        tool_effective_reach_mm: 12.0,
        tool_stickout_length_mm: 18.0,
        min_internal_radius_mm: None,
        has_sharp_internal_corners: false,
        max_feature_depth_mm: 10.0,
        amber_count: amber,
        crimson_count: crimson,
        tight_corner_count: 0,
        narrow_slot_count: 0,
        flute_exceeded_count: amber,
        stickout_exceeded_count: crimson,
        highlight_faces: Vec::new(),
        highlight_edges: Vec::new(),
    }
}

fn make_op_machinability_report(
    severity: MachinabilitySeverity,
    findings: Vec<MachinabilityFinding>,
) -> OperationMachinabilityReport {
    OperationMachinabilityReport {
        setup_id: "setup_1".to_string(),
        setup_name: "Setup 1".to_string(),
        op_id: "op_1".to_string(),
        op_name: "Op 1".to_string(),
        op_kind: OperationKind::Facing,
        tool_id: None,
        tool_name: None,
        suppressed: false,
        severity,
        axial_depth_mm: 1.0,
        radial_engagement_mm: 3.0,
        total_cut_depth_mm: 1.0,
        metrics: None,
        findings,
    }
}

fn make_project_machinability_report(
    op_report: OperationMachinabilityReport,
) -> ProjectMachinabilityReport {
    let critical_count = op_report
        .findings
        .iter()
        .filter(|f| f.severity == MachinabilitySeverity::Critical)
        .count();
    let severity = op_report.severity;
    ProjectMachinabilityReport {
        project_name: "Neg Test".to_string(),
        machine_id: "carvera-air".to_string(),
        machine_name: "Carvera Air".to_string(),
        material_id: "aluminum_6061_t6".to_string(),
        material_name: "6061-T6 Aluminum".to_string(),
        severity,
        critical_count,
        warning_count: 0,
        info_count: 0,
        setups: vec![SetupMachinabilityReport {
            setup_id: "setup_1".to_string(),
            setup_name: "Setup 1".to_string(),
            severity,
            critical_count,
            warning_count: 0,
            info_count: 0,
            operations: vec![op_report],
        }],
    }
}

// ── 1. Family 1: MCP Status Bar Sanitized Details & Token Isolation ──────────────────────────────

#[test]
fn negative_m4_mcp_sanitized_details_and_token_isolation_reject_defects() {
    let reg = build_default_registry();
    let port = 43210_u16;
    let secret = "chip_bearer_secret_0123456789abcdef012345";

    let base_snap = StatusBarSnapshot {
        dirty: false,
        setup_name: "Setup 1".to_string(),
        wcs_label: "G54".to_string(),
        units_label: "mm",
        sim_summary: "Heightmap (CPU)".to_string(),
        active_job: None,
        active_job_label: None,
        mcp_pill_label: format!("MCP: Antigravity Bot ({port}) [Auth]"),
        mcp_state: StatusBarMcpPillState::ConnectedAgents {
            port,
            endpoint_url: format!("http://0.0.0.0:{port}/mcp"),
            active_agent_count: 1,
            primary_agent_label: "Antigravity Bot".to_string(),
            in_flight_tool: None,
            is_network_auth: true,
        },
        mcp_tooltip: "Embedded MCP Server connected (1 active, Network, Bearer auth active)\n- Antigravity Bot 2.5.0".to_string(),
        connected_agent_count: 1,
    };

    // A) Control character in tooltip breaks `the connected-agent details are sanitized with stable layout`.
    let mut w_ctrl = fresh_world("neg_m4/mcp_ctrl");
    let mut bad_snap = base_snap.clone();
    bad_snap.mcp_tooltip.push('\x07');
    w_ctrl.gui_state.mcp_agent_status.bound_port = Some(port);
    w_ctrl.gui_state.mcp_agent_status.active_sessions = vec![TrackedAgentSession {
        session_id: "s1".to_string(),
        sanitized_name: "Antigravity Bot".to_string(),
        sanitized_version: "2.5.0".to_string(),
    }];
    w_ctrl.gui_state.mcp_agent_status.last_snapshot = Some(bad_snap);
    w_ctrl.gui_state.mcp_agent_status.last_rendered_texts =
        vec![format!("MCP: Antigravity Bot ({port}) [Auth]")];
    w_ctrl.gui_state.mcp_agent_status.status_bar_heights = vec![STATUS_BAR_HEIGHT; 4];
    assert_fails_assertion(
        &reg,
        "the connected-agent details are sanitized with stable layout",
        &mut w_ctrl,
    );

    // B) Bearer token leak in tooltip breaks `the access token is never exposed...`.
    let mut w_leak = fresh_world("neg_m4/mcp_token_leak");
    let mut leaked_snap = base_snap.clone();
    leaked_snap.mcp_tooltip.push_str(&secret[..12]);
    w_leak.gui_state.mcp_agent_status.auth_token = Some(secret.to_string());
    w_leak
        .gui_state
        .mcp_agent_status
        .unauthenticated_rejected_401 = true;
    w_leak.gui_state.mcp_agent_status.last_snapshot = Some(leaked_snap);
    w_leak.gui_state.mcp_agent_status.last_rendered_texts =
        vec![format!("MCP: Antigravity Bot ({port}) [Auth]")];
    assert_fails_assertion(
        &reg,
        "the access token is never exposed in the status bar label or hover details",
        &mut w_leak,
    );

    // C) Missing HTTP 401 unauthenticated rejection also fails token-isolation assertion.
    let mut w_no_401 = fresh_world("neg_m4/mcp_no_401");
    w_no_401.gui_state.mcp_agent_status.auth_token = Some(secret.to_string());
    w_no_401
        .gui_state
        .mcp_agent_status
        .unauthenticated_rejected_401 = false;
    w_no_401.gui_state.mcp_agent_status.last_snapshot = Some(base_snap);
    w_no_401.gui_state.mcp_agent_status.last_rendered_texts =
        vec![format!("MCP: Antigravity Bot ({port}) [Auth]")];
    assert_fails_assertion(
        &reg,
        "the access token is never exposed in the status bar label or hover details",
        &mut w_no_401,
    );
}

// ── 2. Family 4: SimDiagnosticKind & SimCleanOutcome Templates ───────────────────────────────────

#[test]
fn negative_m4_sim_diagnostic_and_clean_outcome_templates_reject_defects() {
    let reg = build_default_registry();

    // Clean sim must fail flute-reach, chuck collision, unsafe plunge, and neck-reach diagnostics.
    let mut w_clean = fresh_world("neg_m4/sim_diag_clean");
    w_clean.driver_sim_results.push(make_driver_sim(Vec::new()));
    w_clean.simulation.rotary_chuck_sim = Some(make_driver_sim(Vec::new()));
    w_clean
        .cam_boundaries
        .tm_no_pilot_sims
        .push(("G2", make_driver_sim(Vec::new())));

    for step in [
        "setup stock simulation reports any flute-reach diagnostic",
        "4th-axis-rotary stock simulation reports critical chuck-collision diagnostic",
        "volumetric stock simulation reports critical unsafe-plunge diagnostic",
        "volumetric stock simulation reports critical neck-reach-collision diagnostics",
    ] {
        assert_fails_assertion(&reg, step, &mut w_clean);
    }

    // Defective sim with every issue kind must fail all 6 `SimCleanOutcome` variants.
    let mut w_dirty = fresh_world("neg_m4/sim_clean_dirty");
    let dirty_diags = vec![
        make_sim_diag(
            SimIssueKind::RapidIntoStock,
            SimSeverity::CriticalError,
            "op_1",
        ),
        make_sim_diag(
            SimIssueKind::FixtureCollision,
            SimSeverity::CriticalError,
            "op_1",
        ),
        make_sim_diag(
            SimIssueKind::TargetModelGouge,
            SimSeverity::CriticalError,
            "op_1",
        ),
        make_sim_diag(
            SimIssueKind::HolderCollision,
            SimSeverity::CriticalError,
            "op_1",
        ),
        make_sim_diag(
            SimIssueKind::FluteLengthExceeded,
            SimSeverity::Warning,
            "op_tm_m9",
        ),
    ];
    w_dirty
        .driver_sim_results
        .push(make_driver_sim(dirty_diags));

    for step in [
        "setup stock simulation reports zero critical-crashes-or-gouges",
        "volumetric stock simulation reports zero critical-crashes-or-gouges",
        "setup stock simulation reports zero fixture-collisions",
        "4th-axis-rotary stock simulation reports zero collisions",
        "volumetric stock simulation reports zero shank-rubs",
        "volumetric stock simulation reports zero target-part-gouges-or-holder-collisions",
        "volumetric stock simulation reports zero thread-mill-flute-reach-diagnostics",
    ] {
        assert_fails_assertion(&reg, step, &mut w_dirty);
    }
}

// ── 3. Family 5: InvalidAssetFault Template ──────────────────────────────────────────────────────

#[test]
fn negative_m4_invalid_asset_fault_template_rejects_unreported_errors() {
    let reg = build_default_registry();
    let mut w = fresh_world("neg_m4/invalid_assets");

    // 1. Generic invalid file -> check returns assertion failure when load erroneously succeeded.
    w.cam_2d.expected_import_error = Some(|_| {
        Err(StepError::Assertion(
            "expected invalid file import to fail".to_string(),
        ))
    });
    // 2. Fusion malformed & traversal -> erroneously succeeded with Ok(empty report).
    let empty_fusion = FusionImportReport {
        library: ToolLibrary::default(),
        imported_tool_count: 0,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    w.cam_2d.fusion_malformed_result = Some(Ok(empty_fusion.clone()));
    w.cam_2d.fusion_traversal_result = Some(Ok(empty_fusion));
    // 3. Corrupted & future project files -> erroneously loaded cleanly.
    w.project_state.corrupt_open_outcome = Some(DriverProjectOpenOutcome::Loaded(Box::new(
        ProjectDocument::new("Unexpectedly Loaded"),
    )));
    w.project_state.future_open_outcome = Some(DriverProjectOpenOutcome::Loaded(Box::new(
        ProjectDocument::new("Unexpectedly Loaded Future"),
    )));
    // 4. Corrupted & traversal .chipz bundles -> None unpack errors.
    w.project_state.traversal_extract_dir = Some(std::env::temp_dir());
    w.project_state.corrupt_unpack_err = None;
    w.project_state.traversal_unpack_err = None;

    for step in [
        "attempting to import rejects the invalid-file with a clear error",
        "attempting to import rejects the malformed-fusion-360-archive with a clear error",
        "attempting to import rejects the path-traversal-fusion-360-archive with a clear error",
        "attempting to open rejects the corrupted-project-file with a clear error",
        "attempting to open rejects the unsupported-future-project-version with a clear error",
        "attempting to unpack rejects the corrupted-chipz-bundle with a clear error",
        "attempting to unpack rejects the path-traversal-chipz-bundle with a clear error",
    ] {
        assert_fails_assertion(&reg, step, &mut w);
    }
}

// ── 4. Family 6: ToolReachFinding Template ───────────────────────────────────────────────────────

#[test]
fn negative_m4_tool_reach_finding_template_rejects_inverted_results() {
    let reg = build_default_registry();

    let empty_reach = make_reach_result(0, 0);
    let dirty_reach = make_reach_result(1, 1);

    let doc = CadDocument::empty();
    let mut setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    let rs = match setup.resolve(&doc, chip_math::DisplayUnit::Millimeter) {
        Ok(r) => r,
        Err(e) => panic!("resolve empty setup: {e}"),
    };

    // Corner & hole state: oversized has 0 issues (defective!), smaller has errors (defective!).
    let mut w_corner = fresh_world("neg_m4/reach_corner");
    w_corner.keepout_reach.reach_corner_hole = Some(ReachCornerHoleState {
        doc_3d: doc.clone(),
        step_bytes: Vec::new(),
        fillet_face_id: FaceId(0),
        setup_3d: setup.clone(),
        rs_3d: rs.clone(),
        sketch_2d: SketchLayer::new("sk1", "Sk", "s1"),
        setup_2d: setup.clone(),
        rs_2d: rs.clone(),
        fillet_r_mm: 2.0,
        big_tool: dummy_tool("big"),
        small_tool: dummy_tool("small"),
        res_3d_big: Some(empty_reach.clone()),
        res_3d_small: Some(dirty_reach.clone()),
        res_2d_big: Some(empty_reach.clone()),
        res_2d_small: Some(dirty_reach.clone()),
    });
    assert_fails_assertion(
        &reg,
        "tool reach inspection reports tight-corners-and-blocked-hole",
        &mut w_corner,
    );
    assert_fails_assertion(
        &reg,
        "tool reach inspection reports zero-reach-issues",
        &mut w_corner,
    );

    // Depth & neck state: short-flute and short-stickout have 0 issues (defective!), relieved has error.
    let mut w_depth = fresh_world("neg_m4/reach_depth");
    w_depth.keepout_reach.reach_depth_neck = Some(ReachDepthNeckState {
        doc,
        step_bytes: Vec::new(),
        setup,
        rs,
        pocket_depth_mm: 25.0,
        short_flute_tool: dummy_tool("sf"),
        short_stickout_tool: dummy_tool("ss"),
        relieved_tool: dummy_tool("rel"),
        res_flute: Some(empty_reach.clone()),
        res_stickout: Some(empty_reach),
        res_relieved: Some(dirty_reach),
    });
    assert_fails_assertion(
        &reg,
        "tool reach inspection reports flute-length-warning",
        &mut w_depth,
    );
    assert_fails_assertion(
        &reg,
        "tool reach inspection reports critical-stickout-error",
        &mut w_depth,
    );
    assert_fails_assertion(
        &reg,
        "tool reach inspection reports zero-reach-issues",
        &mut w_depth,
    );
}

// ── 5. Family 7: OperationFlagStatus Template ────────────────────────────────────────────────────

#[test]
fn negative_m4_operation_flag_status_template_rejects_clean_operations() {
    let reg = build_default_registry();
    let mut w = fresh_world("neg_m4/op_flag");

    let mut project = ProjectDocument::new("Reload Neg");
    let mut op = Operation::new("op_hole", "Drill Bore", OperationKind::DrillBore);
    op.runtime_status = OperationStatus::Clean;
    project.setups[0].operations.push(op);
    w.project = Some(project);
    w.reload_rebind = Some(ReloadRebindState {
        plate_length_x_mm: 60.0,
        plate_width_y_mm: 40.0,
        plate_height_z_mm: 12.0,
        target_bore_new_xy: DVec2::new(22.0, 20.0),
        target_bore_radius_mm: 4.0,
        other_holes_xyr: Vec::new(),
        op_id: "op_hole".to_string(),
        reload_report: Some(CadReloadReport {
            model_id: "m1".to_string(),
            new_sha256: "deadbeef".to_string(),
            setup_wcs_warnings: Vec::new(),
            operation_outcomes: Vec::new(),
            rebound_dirty_count: 0,
            needs_repick_count: 0,
        }),
    });

    assert_fails_assertion(
        &reg,
        "the hole operation is flagged as out-of-date-needs-regen",
        &mut w,
    );
    assert_fails_assertion(
        &reg,
        "the hole operation is flagged as needs-reselection",
        &mut w,
    );
}

// ── 6. Family 9 & 17: BrowserRowKind, BrowserRowToggleControl, InlineRenameOutcome ───────────────

#[test]
fn negative_m4_browser_hover_toggle_and_inline_rename_templates_reject_defects() {
    let reg = build_default_registry();
    let mut w = fresh_world("neg_m4/browser");

    // Operation hover shifted > 0.5 px + click deleted item (count=0)
    w.gui_state.op_hover = Some(OpHoverCapture {
        op_id: "op_1".to_string(),
        op_name: "Rough".to_string(),
        unhovered_eye: Rect::from_min_size(Pos2::new(200.0, 10.0), egui::vec2(16.0, 16.0)),
        unhovered_chk: Rect::from_min_size(Pos2::new(220.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_trash: Rect::from_min_size(Pos2::new(160.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_dup: Rect::from_min_size(Pos2::new(180.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_eye: Rect::from_min_size(Pos2::new(205.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_chk: Rect::from_min_size(Pos2::new(225.0, 10.0), egui::vec2(16.0, 16.0)),
        count_after_first_click: 0,
        hidden_after_first_click: true,
        count_after_second_click: 0,
        hidden_after_second_click: false,
    });

    // Keep-out & Setup hover shifted > 0.5 px + keep-out click deleted item
    w.gui_state.keepout_setup_hover = Some(KeepOutSetupHoverCapture {
        avoid_name: "Clamp".to_string(),
        setup1_name: "Setup 1".to_string(),
        setup2_name: "Setup 2".to_string(),
        unhovered_avoid_chk: Rect::from_min_size(Pos2::new(220.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_trash: Rect::from_min_size(Pos2::new(230.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_dup: Rect::from_min_size(Pos2::new(190.0, 10.0), egui::vec2(16.0, 16.0)),
        hovered_avoid_chk: Rect::from_min_size(Pos2::new(225.0, 10.0), egui::vec2(16.0, 16.0)),
        avoid_count_after_click: 0,
        avoid_suppressed_after_click: false,
        s1_top_view: Rect::from_min_size(Pos2::new(180.0, 10.0), egui::vec2(16.0, 16.0)),
        s1_generate: Rect::from_min_size(Pos2::new(200.0, 10.0), egui::vec2(16.0, 16.0)),
        s2_trash: Rect::from_min_size(Pos2::new(210.0, 10.0), egui::vec2(16.0, 16.0)),
        s2_top_view: Rect::from_min_size(Pos2::new(184.0, 10.0), egui::vec2(16.0, 16.0)),
        s2_generate: Rect::from_min_size(Pos2::new(204.0, 10.0), egui::vec2(16.0, 16.0)),
    });

    // Sketch hover shifted > 0.5 px + click position misses/fails to toggle sketch
    let mut proj = ProjectDocument::new("Sketch Neg");
    proj.sketches
        .push(SketchLayer::new("sk_0", "Sketch 1", "setup_1"));
    w.project = Some(proj);
    w.browser_hover = Some(BrowserHoverState {
        browser: HeadlessBrowserSession::new(),
        sketch_idx: 0,
        sketch_name: "Sketch 1".to_string(),
        unhovered_eye_rect: Some(Rect::from_min_size(
            Pos2::new(2.0, 2.0),
            egui::vec2(16.0, 16.0),
        )),
        hovered_eye_rect: Some(Rect::from_min_size(
            Pos2::new(12.0, 2.0),
            egui::vec2(16.0, 16.0),
        )),
        hovered_trash_rect: Some(Rect::from_min_size(
            Pos2::new(2.0, 2.0),
            egui::vec2(16.0, 16.0),
        )),
        initial_sketch_count: 1,
        initial_visible: true,
    });

    // Inline rename broken: Escape applied temporary name, Enter kept original name
    w.gui_state.rename_capture = Some(InlineRenameCapture {
        original_name: "Adaptive Pass".to_string(),
        cancelled_name: "Temp".to_string(),
        committed_name: "Pocket Finish".to_string(),
        name_after_escape: "Temp".to_string(),
        name_after_enter: "Adaptive Pass".to_string(),
        undo_label: None,
        name_after_undo: String::new(),
    });

    for step in [
        "the operation hover controls remain stationary with Delete positioned strictly to the left",
        "the keep-out-region hover controls remain stationary with Delete positioned strictly to the left",
        "the setup hover controls remain stationary with Delete positioned strictly to the left",
        "the sketch hover controls remain stationary with Delete positioned strictly to the left",
        "clicking the operation-visibility-control toggles state without deleting the item",
        "clicking the keep-out-suppression-control toggles state without deleting the item",
        "clicking the sketch-visibility-control toggles state without deleting the item",
        "inline renaming cancels-and-preserves-original operation name",
        "inline renaming commits-and-applies-new operation name",
    ] {
        assert_fails_assertion(&reg, step, &mut w);
    }
}

// ── 7. Family 10: PostDialect, ThreadMillArcMode, InchDrillOutput ────────────────────────────────

#[test]
fn negative_m4_gcode_dialect_thread_mill_and_inch_drill_templates_reject_defects() {
    let reg = build_default_registry();
    let mut w = fresh_world("neg_m4/post");

    // Probed-pin headers missing XY offset and probe macro
    let mut dummy_setup = Setup::new("s1", "Setup 1", WorkOffsetSlot::G54);
    let resolved_setup =
        match dummy_setup.resolve(&CadDocument::empty(), chip_math::DisplayUnit::Millimeter) {
            Ok(rs) => rs,
            Err(e) => panic!("resolve empty setup: {e}"),
        };
    w.fixture_plate.center_wcs_datum = Some(DriverProbedPinDatum {
        resolved_setup,
        datum: ProbedPinDatumSummary {
            fixture_id: "fix_plate".to_string(),
            fixture_name: "Modular Plate".to_string(),
            pin_id: "pin_ref".to_string(),
            pin_name: "Ref Pin".to_string(),
            grid_coord: GridCoord { col: 1, row: 1 },
            grid_pitch_mm: 20.0,
            pin_diameter_mm: 6.0,
            z_datum: PinWcsZDatum::StockTop,
            wcs_anchored_to_pin: false,
            pin_xy_wcs_mm: [20.0, 10.0],
            wcs_origin_from_pin_xy_mm: [-20.0, -10.0],
            part_center_from_pin_xy_mm: [-20.0, -10.0],
            stock_center_from_pin_xy_mm: [-20.0, -10.0],
            secondary_pins: Vec::new(),
        },
        emit_probe_datum_macro: true,
    });
    w.fixture_plate.grbl_macro_gcode = vec![make_post_file("grbl.nc", "G90\nG21\nM30\n")];
    w.fixture_plate.linuxcnc_macro_gcode = vec![make_post_file("linuxcnc.ngc", "G90\nG21\nM30\n")];

    // Thread milling missing helical G2/G3 arcs
    let Ok(native_prof) = resolve_post_profile("linuxcnc", None) else {
        panic!("missing linuxcnc post profile");
    };
    let Ok(split_prof) = resolve_post_profile("grbl", None) else {
        panic!("missing grbl post profile");
    };
    w.post_state.thread_tool = Some(dummy_tool("tm_1"));
    w.post_state.thread_revs = 3;
    w.post_state.thread_posted_native = Some((
        "linuxcnc".to_string(),
        native_prof,
        vec![make_post_file("native.ngc", "G90\nG1 X1 Y1 F500\nM30\n")],
    ));
    w.post_state.thread_posted_split = vec![(
        "grbl".to_string(),
        split_prof,
        vec![make_post_file("split.nc", "G90\nG1 X1 Y1 F500\nM30\n")],
    )];

    // Inch drilling native missing G20/G83; expanded leaking G83
    w.post_state.expected_drill_holes_wcs_mm = vec![[25.4, 25.4, 0.0]];
    w.post_state.drill_native_inch_files =
        vec![make_post_file("native_in.nc", "G21\nG0 Z5\nM30\n")];
    w.post_state.drill_expanded_inch_files = vec![make_post_file(
        "expanded_in.nc",
        "G20\nG83 X1.0 Y1.0 Z-0.5 Q0.1 F5\nM30\n",
    )];

    for step in [
        "posted grbl G-code headers report the pin-to-origin XY offset and opt-in probe macro",
        "posted linuxcnc G-code headers report the pin-to-origin XY offset and opt-in probe macro",
        "the native-helical thread milling G-code emits valid helical passes within line-length limits",
        "the arc-splitting thread milling G-code emits valid helical passes within line-length limits",
        "the native inch drilling output emits canned-cycles-at-scaled-inch-coords",
        "the expanded inch drilling output emits expanded-linear-peck-moves",
    ] {
        assert_fails_assertion(&reg, step, &mut w);
    }
}

// ── 8. Family 11 & 20: SpindleStallOutcome & AdvisorHazardOutcome ────────────────────────────────

#[test]
fn negative_m4_spindle_stall_and_advisor_hazard_templates_reject_inverted_reports() {
    let reg = build_default_registry();

    let stall_finding = MachinabilityFinding {
        severity: MachinabilitySeverity::Critical,
        kind: MachinabilityCheckKind::SpindlePowerStall,
        title: "Spindle power stall".to_string(),
        detail: "exceeds spindle power".to_string(),
        suggested_fix: None,
    };
    let clean_op_rep = make_op_machinability_report(MachinabilitySeverity::Ok, Vec::new());
    let critical_op_rep =
        make_op_machinability_report(MachinabilitySeverity::Critical, vec![stall_finding]);

    let clean_proj_rep = make_project_machinability_report(clean_op_rep.clone());
    let critical_proj_rep = make_project_machinability_report(critical_op_rep.clone());

    // Inverted power tiers: lower-power has NO stall, higher-power HAS stall!
    let mut w_stall = fresh_world("neg_m4/spindle_stall");
    w_stall.keepout_reach.advisor_power_depth = Some(AdvisorPowerDepthState {
        air: builtin_carvera_air_machine(),
        z1: builtin_carvera_z1_machine(),
        milo: builtin_milo_1_5_machine(),
        active_slot: AdvisorMachineSlot::HigherPower,
        facing_proj: ProjectDocument::new("Face"),
        reduced_stepdown_mm: 0.5,
        reduced_stepover_mm: 2.0,
        slotting_proj: ProjectDocument::new("Slot"),
        rep_face_bad: Some(clean_proj_rep.clone()),
        rep_face_ok: Some(critical_proj_rep.clone()),
        rep_z1: Some(clean_proj_rep),
        rep_milo: Some(critical_proj_rep),
    });
    assert_fails_assertion(
        &reg,
        "the lower-power-machine flags-critical-spindle-stall",
        &mut w_stall,
    );
    assert_fails_assertion(
        &reg,
        "the higher-power-mill reports-no-spindle-stall",
        &mut w_stall,
    );

    // Inverted Machinability Advisor hazard outcomes: initial is clean, post-fix still has critical!
    let mut w_adv = fresh_world("neg_m4/advisor_hazard");
    w_adv.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine: builtin_carvera_air_machine(),
        initial_report: Some(clean_op_rep),
        applied_fix_kind: Some(MachinabilityCheckKind::SpindlePowerStall),
        applied_fix: None,
        after_fix_report: Some(critical_op_rep),
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    assert_fails_assertion(
        &reg,
        "the Machinability Advisor reports critical-cutting-hazard",
        &mut w_adv,
    );
    assert_fails_assertion(
        &reg,
        "the Machinability Advisor reports zero-critical-hazards",
        &mut w_adv,
    );
}

// ── 9. Family 14, 15, 19: HistoryRestoreAction, CadMeasurementMetric, ValidationOutcome ──────────

#[test]
fn negative_m4_history_measurement_and_validation_zero_errors_reject_defects() {
    let reg = build_default_registry();

    // Family 14: Undo and Redo restore the prior project state fails when a check is false.
    let mut w_hist = fresh_world("neg_m4/history");
    w_hist.gui_state.history_checks = vec![
        ("undo edit 3 state".to_string(), true),
        ("redo edit 2 state".to_string(), false),
    ];
    assert_fails_assertion(
        &reg,
        "undo-and-redo-restore the prior project-state",
        &mut w_hist,
    );

    // Family 15: CAD measurement tool rejects off-tolerance values for all 4 metrics.
    let mut w_meas = fresh_world("neg_m4/cad_measure");
    w_meas.cad_state.measurement = Some(CadMeasureScenarioState {
        topo: TopologyGraph::default(),
        bore1_face: FaceId(0),
        bore1_diameter_mm: 10.0,
        bore2_face: FaceId(1),
        bore2_diameter_mm: 12.0,
        expected_spacing_mm: 30.0,
        single_result: Some(MeasurementResult::SingleEntity {
            target: MeasureSnapTarget::BRepPlanarFace {
                face_id: FaceId(0),
                point_wcs: DVec3::ZERO,
                normal_wcs: DVec3::Z,
                z_wcs: 0.0,
                area_mm2: 100.0,
            },
            anchor_wcs: DVec3::ZERO,
            primary_value_mm: Some(14.0),
        }),
        pair_result: Some(MeasurementResult::CylinderToCylinder {
            c1_wcs: DVec3::ZERO,
            c2_wcs: DVec3::new(22.0, 0.0, 0.0),
            diameter1_mm: 10.0,
            diameter2_mm: 12.0,
            center_distance_3d_mm: 22.0,
            center_distance_xy_mm: 22.0,
            perpendicular_pitch_mm: Some(22.0),
            delta_wcs: DVec3::new(22.0, 0.0, 0.0),
            min_wall_thickness_mm: Some(11.0),
            parallel_axes: true,
        }),
    });
    w_meas.cad_state.parallel_gap_expected_mm = 12.0;
    w_meas.cad_state.parallel_result = Some(MeasurementResult::ParallelPlanes {
        p1_wcs: DVec3::new(0.0, 0.0, 8.0),
        p2_wcs: DVec3::ZERO,
        leader_p1_wcs: DVec3::new(0.0, 0.0, 8.0),
        leader_p2_wcs: DVec3::ZERO,
        normal_wcs: DVec3::Z,
        perpendicular_gap_mm: 8.0,
        distance_3d_mm: 8.0,
        delta_z_wcs: 8.0,
        is_horizontal: true,
    });
    w_meas.cad_state.angled_expected_deg = 35.0;
    w_meas.cad_state.angled_result = Some(MeasurementResult::AngledPlanes {
        p1_wcs: DVec3::ZERO,
        p2_wcs: DVec3::ZERO,
        normal1_wcs: DVec3::Z,
        normal2_wcs: DVec3::new(0.866, 0.0, 0.5),
        acute_angle_deg: 60.0,
        supplementary_angle_deg: 120.0,
        intersection_dir_wcs: DVec3::Y,
    });

    for step in [
        "the measurement tool reports the exact generated bore-diameter within tolerance",
        "the measurement tool reports the exact generated bore-center-spacing within tolerance",
        "the measurement tool reports the exact generated parallel-face-gap within tolerance",
        "the measurement tool reports the exact generated dihedral-angle within tolerance",
    ] {
        assert_fails_assertion(&reg, step, &mut w_meas);
    }

    // Family 19: `project validation reports zero errors` rejects a report with an Error.
    let mut w_val = fresh_world("neg_m4/val_zero");
    w_val.cam_2d.validation_report = Some(ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Setup 1".to_string(),
            message: "blocking validation error".to_string(),
        }],
    });
    assert_fails_assertion(&reg, "project validation reports zero-errors", &mut w_val);
}
