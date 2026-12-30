//! Negative assertion unit tests for every newly consolidated parameterized `Then`
//! template introduced in Milestone `p39-m4` (zero `.unwrap()` / `.expect()` per workspace lints).

use chip_cad::{FaceId, MeasureSnapTarget, MeasurementResult, TopologyGraph};
use chip_cam::{
    GridCoord, MachinabilityCheckKind, MachinabilityFinding, MachinabilitySeverity, Operation,
    OperationKind, OperationStatus, PinWcsZDatum, ProbedPinDatumSummary,
};
use chip_gui::app::status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState};
use chip_machines::{
    builtin_carvera_air_machine, builtin_carvera_z1_machine, builtin_milo_1_5_machine,
};
use chip_math::{DVec2, DVec3};
use chip_post::resolve_post_profile;
use chip_project::{
    CadReloadReport, DiagnosticSeverity, ProjectDocument, ProjectValidationReport,
    ValidationDiagnostic,
};
use chip_sim::{SimIssueKind, SimSeverity};
use chip_sketch::SketchLayer;
use chip_tools::{FusionImportReport, Tool, ToolLibrary};
use egui::{Pos2, Rect};

use super::{
    fresh_world, make_driver_sim, make_op_machinability_report, make_post_file, make_reach_result,
    make_sim_diag, make_status_bar_snapshot, run_all_then_assertion_err, run_then_err,
};
use crate::{
    builders::{gui_harness::HeadlessBrowserSession, tools::flat_endmill},
    driver::{DriverProbedPinDatum, DriverProjectOpenOutcome},
    steps::{
        cad::CadMeasureScenarioState,
        cam_3d::MachinabilityAdvisorState,
        gui::{InlineRenameCapture, KeepOutSetupHoverCapture, OpHoverCapture, TrackedAgentSession},
        keepout_reach::SingleToolReachState,
    },
    world::{BrowserHoverState, ReloadRebindState},
};

fn dummy_tool(id: &str) -> Tool {
    flat_endmill(id, 1, 6.0).build()
}

// ── 1. Family 1: MCP Status Bar Sanitized Details & Token Isolation ──────────────────────────────

#[test]
fn negative_m4_mcp_sanitized_details_and_token_isolation_reject_defects() {
    let port = 43210_u16;
    let secret = "chip_bearer_secret_0123456789abcdef012345";
    let pill = format!("MCP: Antigravity Bot ({port}) [Auth]");

    let base_snap = make_status_bar_snapshot(
        1,
        StatusBarMcpPillState::ConnectedAgents {
            port,
            endpoint_url: format!("http://0.0.0.0:{port}/mcp"),
            active_agent_count: 1,
            primary_agent_label: "Antigravity Bot".into(),
            in_flight_tool: None,
            is_network_auth: true,
        },
        &pill,
        "Embedded MCP Server connected (1 active, Network, Bearer auth active)\n- Antigravity Bot 2.5.0",
    );

    let mut w_ctrl = fresh_world("neg_m4/mcp_ctrl");
    let mut bad_snap = base_snap.clone();
    bad_snap.mcp_tooltip.push('\x07');
    w_ctrl.gui_state.mcp_agent_status.bound_port = Some(port);
    w_ctrl.gui_state.mcp_agent_status.active_sessions = vec![TrackedAgentSession {
        session_id: "s1".into(),
        sanitized_name: "Antigravity Bot".into(),
        sanitized_version: "2.5.0".into(),
    }];
    w_ctrl.gui_state.mcp_agent_status.last_snapshot = Some(bad_snap);
    w_ctrl.gui_state.mcp_agent_status.last_rendered_texts = vec![pill.clone()];
    w_ctrl.gui_state.mcp_agent_status.status_bar_heights = vec![STATUS_BAR_HEIGHT; 4];
    run_then_err(
        &mut w_ctrl,
        "the connected-agent details are sanitized with stable layout",
    );

    let mut w_leak = fresh_world("neg_m4/mcp_token_leak");
    let mut leaked_snap = base_snap.clone();
    leaked_snap.mcp_tooltip.push_str(&secret[..12]);
    w_leak.gui_state.mcp_agent_status.auth_token = Some(secret.into());
    w_leak
        .gui_state
        .mcp_agent_status
        .unauthenticated_rejected_401 = true;
    w_leak.gui_state.mcp_agent_status.last_snapshot = Some(leaked_snap);
    w_leak.gui_state.mcp_agent_status.last_rendered_texts = vec![pill.clone()];
    run_then_err(
        &mut w_leak,
        "the access token is never exposed in the status bar label or hover details",
    );

    let mut w_no_401 = fresh_world("neg_m4/mcp_no_401");
    w_no_401.gui_state.mcp_agent_status.auth_token = Some(secret.into());
    w_no_401
        .gui_state
        .mcp_agent_status
        .unauthenticated_rejected_401 = false;
    w_no_401.gui_state.mcp_agent_status.last_snapshot = Some(base_snap);
    w_no_401.gui_state.mcp_agent_status.last_rendered_texts = vec![pill];
    run_then_err(
        &mut w_no_401,
        "the access token is never exposed in the status bar label or hover details",
    );
}

// ── 2. Family 4: SimDiagnosticKind & SimCleanOutcome Templates ───────────────────────────────────

#[test]
fn negative_m4_sim_diagnostic_and_clean_outcome_templates_reject_defects() {
    let mut w_clean = fresh_world("neg_m4/sim_diag_clean");
    w_clean.driver_sim_results.push(make_driver_sim(Vec::new()));
    run_all_then_assertion_err(
        &mut w_clean,
        &[
            "setup stock simulation reports any flute-reach diagnostic",
            "4th-axis-rotary stock simulation reports critical chuck-collision diagnostic",
            "volumetric stock simulation reports critical unsafe-plunge diagnostic",
            "volumetric stock simulation reports critical neck-reach-collision diagnostics",
        ],
    );

    let mut w_dirty = fresh_world("neg_m4/sim_clean_dirty");
    w_dirty.driver_sim_results.push(make_driver_sim(vec![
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
    ]));
    run_all_then_assertion_err(
        &mut w_dirty,
        &[
            "setup stock simulation reports zero critical-crashes-or-gouges",
            "volumetric stock simulation reports zero critical-crashes-or-gouges",
            "setup stock simulation reports zero fixture-collisions",
            "4th-axis-rotary stock simulation reports zero collisions",
            "volumetric stock simulation reports zero shank-rubs",
            "volumetric stock simulation reports zero target-part-gouges-or-holder-collisions",
            "volumetric stock simulation reports zero thread-mill-flute-reach-diagnostics",
        ],
    );
}

// ── 3. Family 5: InvalidAssetFault Template ──────────────────────────────────────────────────────

#[test]
fn negative_m4_invalid_asset_fault_template_rejects_unreported_errors() {
    let mut w = fresh_world("neg_m4/invalid_assets");
    let empty_fusion = FusionImportReport {
        library: ToolLibrary::default(),
        imported_tool_count: 0,
        imported_preset_count: 0,
        warnings: Vec::new(),
    };
    w.cam_2d.fusion_malformed_result = Some(Ok(empty_fusion.clone()));
    w.cam_2d.fusion_traversal_result = Some(Ok(empty_fusion));
    w.project_state.corrupt_open_outcome = Some(DriverProjectOpenOutcome::Loaded(Box::new(
        ProjectDocument::new("Unexpectedly Loaded"),
    )));
    w.project_state.future_open_outcome = Some(DriverProjectOpenOutcome::Loaded(Box::new(
        ProjectDocument::new("Unexpectedly Loaded Future"),
    )));
    w.project_state.traversal_extract_dir = Some(std::env::temp_dir());
    w.project_state.corrupt_unpack_err = None;
    w.project_state.traversal_unpack_err = None;

    run_all_then_assertion_err(
        &mut w,
        &[
            "Fusion 360 tool import fails with a archive-parse-error error",
            "Fusion 360 tool import fails with a unsafe-archive-path-error error",
            "opening the project file fails with toml-parse-error",
            "opening the project file fails with unsupported-schema-version",
            "unpacking the portable bundle fails with archive-corrupt",
            "unpacking the portable bundle fails with unsafe-archive-path",
        ],
    );
}

// ── 4. Family 6: ToolReachFinding Template ───────────────────────────────────────────────────────

#[test]
fn negative_m4_tool_reach_finding_template_rejects_inverted_results() {
    let mut w_empty = fresh_world("neg_m4/reach_empty");
    w_empty.keepout_reach.single_tool_reach = Some(SingleToolReachState {
        tool: dummy_tool("big"),
        fillet_face_id: Some(FaceId(0)),
        fillet_r_mm: Some(2.0),
        pocket_depth_mm: Some(25.0),
        result: Some(make_reach_result(0, 0)),
    });
    run_all_then_assertion_err(
        &mut w_empty,
        &[
            "tool reach inspection reports tight-corner-warning",
            "tool reach inspection reports tight-corners-and-blocked-hole",
            "tool reach inspection reports flute-length-warning",
            "tool reach inspection reports critical-stickout-error",
        ],
    );

    let mut w_dirty = fresh_world("neg_m4/reach_dirty");
    w_dirty.keepout_reach.single_tool_reach = Some(SingleToolReachState {
        tool: dummy_tool("small"),
        fillet_face_id: None,
        fillet_r_mm: None,
        pocket_depth_mm: None,
        result: Some(make_reach_result(1, 1)),
    });
    run_then_err(
        &mut w_dirty,
        "tool reach inspection reports zero-reach-issues",
    );
}

// ── 5. Family 7: OperationFlagStatus Template ────────────────────────────────────────────────────

#[test]
fn negative_m4_operation_flag_status_template_rejects_clean_operations() {
    let mut w = fresh_world("neg_m4/op_flag");
    let mut project = ProjectDocument::new("Reload Neg");
    let mut op = Operation::new("op_hole", "Drill Bore", OperationKind::DrillBore);
    op.runtime_status = OperationStatus::Clean;
    project.setups[0].operations.push(op);
    w.install_project(project);
    w.reload_rebind = Some(ReloadRebindState {
        plate_length_x_mm: 60.0,
        plate_width_y_mm: 40.0,
        plate_height_z_mm: 12.0,
        target_bore_new_xy: DVec2::new(22.0, 20.0),
        target_bore_radius_mm: 4.0,
        other_holes_xyr: Vec::new(),
        op_id: "op_hole".into(),
        reload_report: Some(CadReloadReport {
            model_id: "m1".into(),
            new_sha256: "deadbeef".into(),
            setup_wcs_warnings: Vec::new(),
            operation_outcomes: Vec::new(),
            rebound_dirty_count: 0,
            needs_repick_count: 0,
        }),
    });

    run_all_then_assertion_err(
        &mut w,
        &[
            "the hole operation is flagged as out-of-date-needs-regen",
            "the hole operation is flagged as needs-reselection",
        ],
    );
}

// ── 6. Family 9 & 17: BrowserRowKind, BrowserRowToggleControl, InlineRenameOutcome ───────────────

#[test]
fn negative_m4_browser_hover_toggle_and_inline_rename_templates_reject_defects() {
    let mut w = fresh_world("neg_m4/browser");
    let r = |x: f32, y: f32| Rect::from_min_size(Pos2::new(x, y), egui::vec2(16.0, 16.0));

    w.gui_state.op_hover = Some(OpHoverCapture {
        op_id: "op_1".into(),
        op_name: "Rough".into(),
        unhovered_eye: r(200.0, 10.0),
        unhovered_chk: r(220.0, 10.0),
        hovered_trash: r(160.0, 10.0),
        hovered_dup: r(180.0, 10.0),
        hovered_eye: r(205.0, 10.0),
        hovered_chk: r(225.0, 10.0),
        count_after_first_click: 0,
        hidden_after_first_click: true,
        count_after_second_click: 0,
        hidden_after_second_click: false,
    });

    w.gui_state.keepout_setup_hover = Some(KeepOutSetupHoverCapture {
        avoid_name: "Clamp".into(),
        setup1_name: "Setup 1".into(),
        setup2_name: "Setup 2".into(),
        unhovered_avoid_chk: r(220.0, 10.0),
        hovered_avoid_trash: r(230.0, 10.0),
        hovered_avoid_dup: r(190.0, 10.0),
        hovered_avoid_chk: r(225.0, 10.0),
        avoid_count_after_click: 0,
        avoid_suppressed_after_click: false,
        s1_top_view: r(180.0, 10.0),
        s1_generate: r(200.0, 10.0),
        s2_trash: r(210.0, 10.0),
        s2_top_view: r(184.0, 10.0),
        s2_generate: r(204.0, 10.0),
    });

    let mut proj = ProjectDocument::new("Sketch Neg");
    proj.sketches
        .push(SketchLayer::new("sk_0", "Sketch 1", "setup_1"));
    w.install_project(proj);
    w.browser_hover = Some(BrowserHoverState {
        browser: HeadlessBrowserSession::new(),
        sketch_idx: 0,
        sketch_name: "Sketch 1".into(),
        unhovered_eye_rect: Some(r(2.0, 2.0)),
        hovered_eye_rect: Some(r(12.0, 2.0)),
        hovered_trash_rect: Some(r(2.0, 2.0)),
        initial_sketch_count: 1,
        initial_visible: true,
    });

    w.gui_state.rename_capture = Some(InlineRenameCapture {
        original_name: "Adaptive Pass".into(),
        cancelled_name: "Temp".into(),
        committed_name: "Pocket Finish".into(),
        name_after_escape: "Temp".into(),
        name_after_enter: "Adaptive Pass".into(),
        undo_label: None,
        name_after_undo: String::new(),
    });

    run_all_then_assertion_err(
        &mut w,
        &[
            "the operation hover controls remain stationary with Delete positioned strictly to the left",
            "the keep-out-region hover controls remain stationary with Delete positioned strictly to the left",
            "the setup hover controls remain stationary with Delete positioned strictly to the left",
            "the sketch hover controls remain stationary with Delete positioned strictly to the left",
            "clicking the operation-visibility-control toggles state without deleting the item",
            "clicking the keep-out-suppression-control toggles state without deleting the item",
            "clicking the sketch-visibility-control toggles state without deleting the item",
            "inline renaming cancels-and-preserves-original operation name",
            "inline renaming commits-and-applies-new operation name",
        ],
    );
}

// ── 7. Family 10: PostDialect, ThreadMillArcMode, InchDrillOutput ────────────────────────────────

#[test]
fn negative_m4_gcode_dialect_thread_mill_and_inch_drill_templates_reject_defects() {
    let mut w = fresh_world("neg_m4/post");

    w.fixture_plate.center_wcs_datum = Some(DriverProbedPinDatum {
        datum: ProbedPinDatumSummary {
            fixture_id: "fix_plate".into(),
            fixture_name: "Modular Plate".into(),
            pin_id: "pin_ref".into(),
            pin_name: "Ref Pin".into(),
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

    let Ok(native_prof) = resolve_post_profile("linuxcnc", None) else {
        panic!("missing linuxcnc post profile");
    };
    let Ok(split_prof) = resolve_post_profile("grbl", None) else {
        panic!("missing grbl post profile");
    };
    w.post_state.thread_tool = Some(dummy_tool("tm_1"));
    w.post_state.thread_revs = 3;
    w.post_state.thread_posted_native = Some((
        "linuxcnc".into(),
        native_prof,
        vec![make_post_file("native.ngc", "G90\nG1 X1 Y1 F500\nM30\n")],
    ));
    w.post_state.thread_posted_split = vec![(
        "grbl".into(),
        split_prof,
        vec![make_post_file("split.nc", "G90\nG1 X1 Y1 F500\nM30\n")],
    )];

    w.post_state.expected_drill_holes_wcs_mm = vec![[25.4, 25.4, 0.0]];
    w.post_state.drill_native_inch_files =
        vec![make_post_file("native_in.nc", "G21\nG0 Z5\nM30\n")];
    w.post_state.drill_expanded_inch_files = vec![make_post_file(
        "expanded_in.nc",
        "G20\nG83 X1.0 Y1.0 Z-0.5 Q0.1 F5\nM30\n",
    )];

    run_all_then_assertion_err(
        &mut w,
        &[
            "posted grbl G-code headers report the pin-to-origin XY offset and opt-in probe macro",
            "posted linuxcnc G-code headers report the pin-to-origin XY offset and opt-in probe macro",
            "the native-helical thread milling G-code emits valid helical passes within line-length limits",
            "the arc-splitting thread milling G-code emits valid helical passes within line-length limits",
            "the native inch drilling output emits canned-cycles-at-scaled-inch-coords",
            "the expanded inch drilling output emits expanded-linear-peck-moves",
        ],
    );
}

// ── 8. Family 11 & 20: SpindleStallOutcome & AdvisorHazardOutcome ────────────────────────────────

#[test]
fn negative_m4_spindle_stall_and_advisor_hazard_templates_reject_inverted_reports() {
    let stall_finding = MachinabilityFinding {
        severity: MachinabilitySeverity::Critical,
        kind: MachinabilityCheckKind::SpindlePowerStall,
        title: "Spindle power stall".into(),
        detail: "exceeds spindle power".into(),
        suggested_fix: None,
    };
    let clean_op_rep = make_op_machinability_report(MachinabilitySeverity::Ok, Vec::new());
    let critical_op_rep =
        make_op_machinability_report(MachinabilitySeverity::Critical, vec![stall_finding]);

    let mut w_low = fresh_world("neg_m4/spindle_stall_low");
    w_low.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine: builtin_carvera_z1_machine(),
        initial_report: Some(clean_op_rep.clone()),
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    run_then_err(
        &mut w_low,
        "the lower-power-machine flags-critical-spindle-stall",
    );

    let mut w_high = fresh_world("neg_m4/spindle_stall_high");
    w_high.cam_3d.advisor = Some(MachinabilityAdvisorState {
        machine: builtin_milo_1_5_machine(),
        initial_report: Some(critical_op_rep.clone()),
        applied_fix_kind: None,
        applied_fix: None,
        after_fix_report: None,
        apply_all_fixes: false,
        initial_setup_report: None,
        after_setup_report: None,
    });
    run_then_err(
        &mut w_high,
        "the higher-power-mill reports-no-spindle-stall",
    );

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
    run_all_then_assertion_err(
        &mut w_adv,
        &[
            "the Machinability Advisor reports critical-cutting-hazard",
            "the Machinability Advisor reports zero-critical-hazards",
        ],
    );
}

// ── 9. Family 14, 15, 19: HistoryRestoreAction, CadMeasurementMetric, ValidationOutcome ──────────

#[test]
fn negative_m4_history_measurement_and_validation_zero_errors_reject_defects() {
    let mut w_hist = fresh_world("neg_m4/history");
    w_hist.install_project(ProjectDocument::new("Diverged Job"));
    w_hist.gui_state.history_snaps = vec![
        ProjectDocument::new("Snap 0"),
        ProjectDocument::new("Snap 1"),
        ProjectDocument::new("Snap 2"),
    ];
    run_all_then_assertion_err(
        &mut w_hist,
        &[
            "the current project state matches the prior pre-edit snapshot",
            "the current project state matches the re-applied edit snapshot",
        ],
    );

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

    run_all_then_assertion_err(
        &mut w_meas,
        &[
            "the measurement tool reports the exact generated bore-diameter within tolerance",
            "the measurement tool reports the exact generated bore-center-spacing within tolerance",
            "the measurement tool reports the exact generated parallel-face-gap within tolerance",
            "the measurement tool reports the exact generated dihedral-angle within tolerance",
        ],
    );

    let mut w_val = fresh_world("neg_m4/val_zero");
    w_val.cam_2d.validation_report = Some(ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Error,
            scope: "Setup 1".into(),
            message: "blocking validation error".into(),
        }],
    });
    run_then_err(&mut w_val, "project validation reports zero-errors");
}
