//! Deterministic negative-assertion unit tests for every new or modified `Then` verifier
//! introduced in `behavior/automation/` CLI & MCP behavioral cleanup (`p48-m4`).
//!
//! Each test proves both that a valid capture passes and that a violated or missing field
//! triggers a deterministic `StepError::Assertion` failure.

use std::collections::BTreeSet;

use crate::{
    driver::{
        CliCustomFixtureLifecycleCapture, CliErrorExitRecord, CliHumanOutputRecord,
        CliParitySetupCrudCapture, DriverMcpAuthorizedUndoOutcome,
        DriverMcpSecurityRejectionOutcome, McpExecutorErrorRecord, McpHttpChunkedPingCapture,
        McpHttpIdleExpiryCapture, McpHttpRejectRecord, McpReadOnlySecurityCapture,
        McpSurfaceActionCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture,
        ToolsFullCrudCapture, ValidateSimMeasureCapture, VerifyGcodeFlagsCapture,
        WorkholdingSamplesCapture,
        cam_mcp_edge_coverage_types::{
            McpBackplotStockCapture, McpExtendedSimProbesCapture, McpFixtureCatalogEntry,
            McpProfilesLifecycleCapture, McpRotarySetupPoseCapture, McpSketchAuthoringCapture,
            McpWizardOutcomeEntry,
        },
        cli_command_coverage_types::*,
    },
    steps::{
        cli_command_coverage::*,
        cli_full_parity::*,
        cli_human_errors::*,
        mcp_automation::*,
        mcp_edge_coverage::*,
        mcp_full_surface::*,
        mcp_http_sessions::*,
        params::{
            CliErrorCase, CliHumanCatalogCmd, CliHumanInspectCmd, CliHumanPipelineCmd,
            CliOpStrategyFamily, CliProfileDomain, CliStockMode, CliTransformScope,
            McpBackplotStockKind, McpExecutorErrorCase, McpHttpRejectCase, WorkholdingFixtureKind,
            WorkholdingFixturePreset, WorkholdingWizardKind,
        },
    },
};

// ── Workstream A1: mcp_http_sessions ─────────────────────────────────────────────────────────

#[test]
fn negative_mcp_http_idle_chunked_and_single_rejections() {
    let idle = McpHttpIdleExpiryCapture {
        session_id: "chipmcp-1".to_string(),
        active_count_before_expiry: 1,
        active_count_after_expiry: 0,
        expiry_callback_fired: true,
        followup_http_status: 200,
        followup_returned_session_id: "chipmcp-1".to_string(),
        active_count_after_followup: 1,
        original_client_name: "client-a".to_string(),
        original_client_version: Some("1.0".to_string()),
        revived_client_name: "client-a".to_string(),
        revived_client_version: Some("1.0".to_string()),
    };
    assert!(verify_mcp_http_idle_expiry_drops_to_zero(&idle).is_ok());
    assert!(verify_mcp_http_idle_followup_revives_identity(&idle).is_ok());

    let mut bad_idle = idle.clone();
    bad_idle.active_count_after_expiry = 1;
    assert!(verify_mcp_http_idle_expiry_drops_to_zero(&bad_idle).is_err());

    let mut bad_rev = idle;
    bad_rev.revived_client_name = "other".to_string();
    assert!(verify_mcp_http_idle_followup_revives_identity(&bad_rev).is_err());

    let chunked = McpHttpChunkedPingCapture {
        chunked_http_status: 200,
        chunked_response_has_result: true,
        chunked_project_name_matched: true,
        health_http_status: 200,
        health_status_ok: true,
        ping_http_status: 200,
        ping_has_result: true,
        stateless_ping_count: 1,
        init_http_status: 200,
        init_minted_session_id: "chipmcp-abc".to_string(),
        initialized_notif_http_status: 202,
    };
    assert!(verify_mcp_http_chunked_request(&chunked).is_ok());
    assert!(verify_mcp_http_health_ping_and_init(&chunked).is_ok());

    let mut bad_c = chunked.clone();
    bad_c.chunked_http_status = 500;
    assert!(verify_mcp_http_chunked_request(&bad_c).is_err());

    let mut bad_h = chunked;
    bad_h.initialized_notif_http_status = 200;
    assert!(verify_mcp_http_health_ping_and_init(&bad_h).is_err());

    for (case, status, code) in [
        (McpHttpRejectCase::MalformedPayload, 400, Some(-32700)),
        (McpHttpRejectCase::UnknownMethod, 200, Some(-32601)),
        (McpHttpRejectCase::InvalidSessionToken, 401, None),
        (McpHttpRejectCase::DisallowedBrowserOrigin, 403, None),
        (McpHttpRejectCase::NonLocalHostHeader, 403, None),
    ] {
        let ok = McpHttpRejectRecord {
            http_status: status,
            jsonrpc_error_code: code,
            error_message: "refused".to_string(),
        };
        assert!(verify_single_mcp_http_rejection(case, &ok, true).is_ok());
        assert!(verify_single_mcp_http_rejection(case, &ok, false).is_err());
        let mut wrong = ok;
        wrong.http_status = 200;
        wrong.jsonrpc_error_code = None;
        assert!(verify_single_mcp_http_rejection(case, &wrong, true).is_err());
    }

    for case in McpExecutorErrorCase::ALL {
        let ok = McpExecutorErrorRecord {
            total_probes: 2,
            rejected_count: 2,
            error_messages: vec!["err1".to_string(), "err2".to_string()],
            state_unchanged: true,
        };
        assert!(verify_single_mcp_executor_error(case, &ok).is_ok());
        let mut bad = ok;
        bad.state_unchanged = false;
        assert!(verify_single_mcp_executor_error(case, &bad).is_err());
    }
}

// ── Workstream A2: cli_human_errors ──────────────────────────────────────────────────────────

#[test]
fn negative_cli_human_single_verifiers() {
    let rec = |stdout: &str| CliHumanOutputRecord {
        command_label: "cmd".to_string(),
        exit_code: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    };
    for (cmd, text) in [
        (CliHumanInspectCmd::Inspect, "CAD Inspection: 6 faces"),
        (CliHumanInspectCmd::SetupInspect, "Setup s1 (Op 1)"),
        (CliHumanInspectCmd::OpInspect, "Op op1 (facing)"),
        (CliHumanInspectCmd::Measure, "Hole diameter: 8.0 mm"),
        (CliHumanInspectCmd::Validate, "Validation PASSED"),
    ] {
        assert!(verify_single_cli_human_inspect(cmd, &rec(text), "s1", "op1").is_ok());
        assert!(
            verify_single_cli_human_inspect(cmd, &rec(r#"{"json":true}"#), "s1", "op1").is_err()
        );
    }

    for (cmd, text) in [
        (CliHumanCatalogCmd::Tools, "T1 6mm Flat Endmill"),
        (CliHumanCatalogCmd::Machines, "generic\ncarvera-air"),
        (CliHumanCatalogCmd::Posts, "grbl\nlinuxcnc"),
        (CliHumanCatalogCmd::Materials, "aluminum-6061-t6"),
        (CliHumanCatalogCmd::Samples, "01-facing\nwrote sample"),
    ] {
        assert!(verify_single_cli_human_catalog(cmd, &rec(text)).is_ok());
        assert!(verify_single_cli_human_catalog(cmd, &rec("unrelated output")).is_err());
    }

    for (cmd, text) in [
        (CliHumanPipelineCmd::Generate, "Generated 1 ok"),
        (CliHumanPipelineCmd::Sim, "Simulation stock removed"),
        (CliHumanPipelineCmd::Advisor, "Advisor finding on machine"),
        (CliHumanPipelineCmd::VerifyGcode, "Backplot passed"),
        (CliHumanPipelineCmd::Post, "Build wrote gcode"),
    ] {
        assert!(verify_single_cli_human_pipeline(cmd, &rec(text)).is_ok());
        assert!(verify_single_cli_human_pipeline(cmd, &rec("   ")).is_err());
    }

    for (case, msg) in [
        (CliErrorCase::MissingProjectFile, "file not found"),
        (CliErrorCase::UnknownSetupId, "setup not found"),
        (CliErrorCase::UnknownOperationId, "operation not found"),
        (CliErrorCase::UnknownToolId, "tool not found"),
        (CliErrorCase::UnknownMachineId, "machine not found"),
        (CliErrorCase::UnknownPostId, "post not found"),
    ] {
        let ok = CliErrorExitRecord {
            command_label: case.as_str().to_string(),
            exit_code: 1,
            stdout: String::new(),
            stderr: msg.to_string(),
        };
        assert!(verify_single_cli_error_exit(case, &ok).is_ok());
        let mut zero = ok;
        zero.exit_code = 0;
        assert!(verify_single_cli_error_exit(case, &zero).is_err());
    }

    let fix = CliCustomFixtureLifecycleCapture {
        added_fixture_id: "fix_1".to_string(),
        add_exit_zero: true,
        add_stdout_human: "Added fixture fix_1".to_string(),
        persisted_after_add: true,
        listed_in_human_output: true,
        remove_exit_zero: true,
        remove_stdout_human: "Removed fixture fix_1".to_string(),
        cleared_after_remove: true,
    };
    assert!(verify_cli_custom_fixture_added(&fix).is_ok());
    assert!(verify_cli_custom_fixture_removed(&fix).is_ok());

    let mut bad_add = fix.clone();
    bad_add.persisted_after_add = false;
    assert!(verify_cli_custom_fixture_added(&bad_add).is_err());

    let mut bad_rm = fix;
    bad_rm.cleared_after_remove = false;
    assert!(verify_cli_custom_fixture_removed(&bad_rm).is_err());
}

// ── Workstream A3: mcp_automation ────────────────────────────────────────────────────────────────

#[test]
fn negative_mcp_automation_split_verifiers() {
    assert!(verify_mcp_readonly_allowed_reads(true).is_ok());
    assert!(verify_mcp_readonly_allowed_reads(false).is_err());

    assert!(verify_mcp_readonly_refused_writes(true, true).is_ok());
    assert!(verify_mcp_readonly_refused_writes(true, false).is_err());
    assert!(verify_mcp_readonly_refused_writes(false, true).is_err());

    assert!(verify_mcp_gcode_and_summary(1, true).is_ok());
    assert!(verify_mcp_gcode_and_summary(0, true).is_err());
    assert!(verify_mcp_gcode_and_summary(1, false).is_err());

    let rej = DriverMcpSecurityRejectionOutcome {
        unauthenticated_network_bind_refused: true,
        missing_token_status: 401,
        wrong_token_status: 401,
        cross_origin_status: 403,
        project_untouched_after_rejections: true,
    };
    assert!(verify_mcp_security_rejections(&rej).is_ok());
    let mut bad_rej = rej;
    bad_rej.cross_origin_status = 200;
    assert!(verify_mcp_security_rejections(&bad_rej).is_err());

    let undo = DriverMcpAuthorizedUndoOutcome {
        authorized_edit_applied: true,
        undo_restored_prior_state: true,
    };
    assert!(verify_mcp_authorized_edit_applied(&undo).is_ok());
    assert!(verify_mcp_undo_restored_prior_state(&undo).is_ok());

    let mut bad_edit = undo.clone();
    bad_edit.authorized_edit_applied = false;
    assert!(verify_mcp_authorized_edit_applied(&bad_edit).is_err());

    let mut bad_undo = undo;
    bad_undo.undo_restored_prior_state = false;
    assert!(verify_mcp_undo_restored_prior_state(&bad_undo).is_err());

    assert!(verify_gui_mcp_png_preview(320, 240, true, 320, 240, true).is_ok());
    assert!(verify_gui_mcp_png_preview(320, 240, false, 320, 240, true).is_err());
    assert!(verify_gui_mcp_png_preview(320, 240, true, 160, 240, true).is_err());
    assert!(verify_gui_mcp_png_preview(320, 240, true, 320, 240, false).is_err());
}

// ── Workstream B: cli_full_parity ────────────────────────────────────────────────────────────────

#[test]
fn negative_cli_full_parity_decomposed_verifiers() {
    let ps = ProjectSetupCrudCapture {
        expected_machine_id: "carvera-air".to_string(),
        machine_swapped_to: "carvera-air".to_string(),
        reloaded_machine_matches: true,
        model_added_and_listed: true,
        model_removed_cleanly: true,
        ..Default::default()
    };
    assert!(verify_cli_machine_swap(&ps).is_ok());
    assert!(verify_cli_model_add_remove(&ps).is_ok());
    let mut bad_ps = ps.clone();
    bad_ps.reloaded_machine_matches = false;
    assert!(verify_cli_machine_swap(&bad_ps).is_err());
    let mut bad_mod = ps;
    bad_mod.model_removed_cleanly = false;
    assert!(verify_cli_model_add_remove(&bad_mod).is_err());

    let sc = CliParitySetupCrudCapture {
        added_setup_id: "s2".to_string(),
        wcs_slot_g55_persisted: true,
        fixed_box_stock_persisted: true,
        post_override_linuxcnc: true,
        duplicate_removed: true,
        ..Default::default()
    };
    assert!(verify_cli_setup_crud(&sc).is_ok());
    let mut bad_sc = sc;
    bad_sc.wcs_slot_g55_persisted = false;
    assert!(verify_cli_setup_crud(&bad_sc).is_err());

    let ok_ko = OpKeepoutCrudCapture {
        op_listed_and_inspected: true,
        op_selection_updated: true,
        op_suppress_unsuppress_roundtrip: true,
        op_duplicated_reordered_removed: true,
        keepout_added_and_listed: true,
        keepout_edited_accurately: true,
        keepout_linked_and_unlinked: true,
        keepout_applied_to_setup: true,
        temp_keepout_removed: true,
        ..Default::default()
    };
    assert!(verify_cli_op_lifecycle(&ok_ko).is_ok());
    assert!(verify_cli_keepout_apply(&ok_ko).is_ok());
    let mut bad_op = ok_ko.clone();
    bad_op.op_selection_updated = false;
    assert!(verify_cli_op_lifecycle(&bad_op).is_err());
    let mut bad_ko = ok_ko;
    bad_ko.keepout_applied_to_setup = false;
    assert!(verify_cli_keepout_apply(&bad_ko).is_err());

    let tools = ToolsFullCrudCapture {
        materials_listed_count: 10,
        tool_inspected: true,
        tool_edited: true,
        tool_duplicated: true,
        unused_pruned_count: 1,
        preset_added_and_deleted: true,
        synced_from_machine: true,
        in_use_remove_refused: true,
        forced_remove_succeeded: true,
        forced_remove_detached_op: true,
        ..Default::default()
    };
    assert!(verify_cli_tools_refuse_in_use(&tools).is_ok());
    assert!(verify_cli_tools_force_remove(&tools).is_ok());
    assert!(verify_cli_tools_edit_dup_prune(&tools).is_ok());
    assert!(verify_cli_tools_preset_sync(&tools).is_ok());
    let mut bad_t = tools.clone();
    bad_t.in_use_remove_refused = false;
    assert!(verify_cli_tools_refuse_in_use(&bad_t).is_err());
    let mut bad_t = tools.clone();
    bad_t.forced_remove_detached_op = false;
    assert!(verify_cli_tools_force_remove(&bad_t).is_err());
    let mut bad_t = tools.clone();
    bad_t.unused_pruned_count = 0;
    assert!(verify_cli_tools_edit_dup_prune(&bad_t).is_err());
    let mut bad_t = tools;
    bad_t.synced_from_machine = false;
    assert!(verify_cli_tools_preset_sync(&bad_t).is_err());

    let wh = WorkholdingSamplesCapture {
        custom_fixture_attached: true,
        custom_fixture_listed: true,
        custom_fixture_removed: true,
        post_catalog_count: 5,
        post_inspected_grbl: true,
        sample_step_generated: true,
        sample_step_face_count: 6,
        sample_step_bounds_valid: true,
        ..Default::default()
    };
    assert!(verify_cli_posts_list_inspect(&wh).is_ok());
    assert!(verify_cli_samples_generate(&wh).is_ok());
    assert!(verify_cli_fixture_attach_remove(&wh).is_ok());
    let mut bad_wh = wh.clone();
    bad_wh.post_inspected_grbl = false;
    assert!(verify_cli_posts_list_inspect(&bad_wh).is_err());
    let mut bad_wh = wh.clone();
    bad_wh.sample_step_face_count = 0;
    assert!(verify_cli_samples_generate(&bad_wh).is_err());
    let mut bad_wh = wh;
    bad_wh.custom_fixture_removed = false;
    assert!(verify_cli_fixture_attach_remove(&bad_wh).is_err());

    let vg = VerifyGcodeFlagsCapture {
        valid_exit_zero: true,
        valid_report_written: true,
        valid_report_passed: true,
        stock_stl_exported: true,
        stock_stl_triangle_count: 100,
        tool_library_resolved: true,
        target_comparison_ran: true,
        units_fallback_inches_detected: true,
        arc_ijk_absolute_passed: true,
        strict_warning_exit_nonzero: true,
        strict_crash_exit_nonzero: true,
        strict_crash_critical_count: 1,
        ..Default::default()
    };
    assert!(verify_cli_verify_gcode_valid(&vg).is_ok());
    assert!(verify_cli_verify_gcode_strict_crash(&vg).is_ok());
    assert!(verify_cli_verify_gcode_inch(&vg).is_ok());
    assert!(verify_cli_verify_gcode_abs_arc(&vg).is_ok());
    assert!(verify_cli_verify_gcode_strict_warning(&vg).is_ok());
    let mut bad_vg = vg.clone();
    bad_vg.stock_stl_triangle_count = 0;
    assert!(verify_cli_verify_gcode_valid(&bad_vg).is_err());
    let mut bad_vg = vg.clone();
    bad_vg.strict_crash_critical_count = 0;
    assert!(verify_cli_verify_gcode_strict_crash(&bad_vg).is_err());
    let mut bad_vg = vg.clone();
    bad_vg.units_fallback_inches_detected = false;
    assert!(verify_cli_verify_gcode_inch(&bad_vg).is_err());
    let mut bad_vg = vg.clone();
    bad_vg.arc_ijk_absolute_passed = false;
    assert!(verify_cli_verify_gcode_abs_arc(&bad_vg).is_err());
    let mut bad_vg = vg;
    bad_vg.strict_warning_exit_nonzero = false;
    assert!(verify_cli_verify_gcode_strict_warning(&bad_vg).is_err());

    let vsm = ValidateSimMeasureCapture {
        validate_generate_passed: true,
        sim_benchmark_passed: true,
        sim_benchmark_has_timing: true,
        sim_stock_stl_exported: true,
        sim_stock_stl_triangle_count: 50,
        measure_entities_hole_count: 2,
        measured_bore1_dia_mm: 8.0,
        expected_bore1_dia_mm: 8.0,
        measured_bore2_dia_mm: 10.0,
        expected_bore2_dia_mm: 10.0,
        measured_spacing_mm: 30.0,
        expected_spacing_mm: 30.0,
    };
    assert!(verify_cli_validate_generate(&vsm).is_ok());
    assert!(verify_cli_sim_benchmark(&vsm).is_ok());
    assert!(verify_cli_measure_bores(&vsm).is_ok());
    let mut bad_vsm = vsm.clone();
    bad_vsm.validate_generate_passed = false;
    assert!(verify_cli_validate_generate(&bad_vsm).is_err());
    let mut bad_vsm = vsm.clone();
    bad_vsm.sim_benchmark_has_timing = false;
    assert!(verify_cli_sim_benchmark(&bad_vsm).is_err());
    let mut bad_vsm = vsm;
    bad_vsm.measured_spacing_mm = 31.0;
    assert!(verify_cli_measure_bores(&bad_vsm).is_err());
}

// ── Workstream C1: mcp_full_surface ──────────────────────────────────────────────────────────────

#[test]
fn negative_mcp_full_surface_decomposed_verifiers() {
    let mut tools = BTreeSet::new();
    tools.insert("project_info".to_string());
    let cap = McpSurfaceActionCapture {
        completed_tools: tools,
        passed: true,
        detail: "ok".to_string(),
        ..Default::default()
    };
    assert!(verify_mcp_surface_action_capture(&cap, &["project_info"]).is_ok());
    assert!(verify_mcp_surface_action_capture(&cap, &["project_info", "missing_tool"]).is_err());
    let mut fail_cap = cap;
    fail_cap.passed = false;
    assert!(verify_mcp_surface_action_capture(&fail_cap, &["project_info"]).is_err());

    let sec = McpReadOnlySecurityCapture {
        mutating_calls_refused: true,
        refused_with_write_guidance: true,
        traversal_path_refused: true,
        sibling_escape_path_refused: true,
        project_unmodified: true,
    };
    assert!(verify_readonly_mutations_refused(&sec).is_ok());
    assert!(verify_path_traversal_refused(&sec).is_ok());
    let mut bad_sec = sec.clone();
    bad_sec.refused_with_write_guidance = false;
    assert!(verify_readonly_mutations_refused(&bad_sec).is_err());
    let mut bad_path = sec;
    bad_path.traversal_path_refused = false;
    assert!(verify_path_traversal_refused(&bad_path).is_err());

    let focus = McpGuiFocusCapture {
        focus_item_ok: true,
        select_model_ok: true,
        focus_setup_part_ok: true,
        target_model_id: "m1".to_string(),
        reported_model_id: "m1".to_string(),
        gizmo_enabled: true,
    };
    assert!(verify_gui_focus_and_model_capture(&focus).is_ok());
    let mut bad_focus = focus;
    bad_focus.gizmo_enabled = false;
    assert!(verify_gui_focus_and_model_capture(&bad_focus).is_err());

    let bp = McpGuiBackplotCapture {
        in_backplot_mode: true,
        report_passed: true,
        removed_volume_mm3: 120.0,
        project_unmutated: true,
    };
    assert!(verify_gui_backplot_capture(&bp).is_ok());
    let mut bad_bp = bp;
    bad_bp.project_unmutated = false;
    assert!(verify_gui_backplot_capture(&bad_bp).is_err());
}

// ── Workstream C2: mcp_edge_coverage ────────────────────────────────────────────────────────

#[test]
fn negative_mcp_remediation_r1_decomposed_verifiers() {
    let rot = McpRotarySetupPoseCapture {
        rotary_enabled: true,
        rotary_axis_updated: true,
        cylinder_stock_reported: true,
        wcs_modes_applied: 3,
        model_pose_applied: true,
        part_pose_applied: true,
        invalid_rotary_axis_rejected: true,
    };
    assert!(verify_mcp_rotary_and_cylinder(&rot).is_ok());
    assert!(verify_mcp_wcs_datums(&rot).is_ok());
    assert!(verify_mcp_rigid_poses(&rot).is_ok());
    assert!(verify_mcp_invalid_rotary_axis_rejected(&rot).is_ok());
    let mut bad_rot = rot.clone();
    bad_rot.cylinder_stock_reported = false;
    assert!(verify_mcp_rotary_and_cylinder(&bad_rot).is_err());
    let mut bad_rot = rot.clone();
    bad_rot.wcs_modes_applied = 1;
    assert!(verify_mcp_wcs_datums(&bad_rot).is_err());
    let mut bad_rot = rot.clone();
    bad_rot.part_pose_applied = false;
    assert!(verify_mcp_rigid_poses(&bad_rot).is_err());
    let mut bad_rot = rot;
    bad_rot.invalid_rotary_axis_rejected = false;
    assert!(verify_mcp_invalid_rotary_axis_rejected(&bad_rot).is_err());

    for kind in [
        WorkholdingFixturePreset::LowProfileVise,
        WorkholdingFixturePreset::VBlockPair,
        WorkholdingFixturePreset::MatchedParallels,
        WorkholdingFixturePreset::SetupBlocks123,
        WorkholdingFixturePreset::FixturePlateWithPinsAndClamps,
        WorkholdingFixturePreset::RotaryModuleWithChuckAndTailstock,
    ] {
        let entry = McpFixtureCatalogEntry {
            kind,
            fixture_id: "fix_1".to_string(),
            triangle_count: 24,
            has_telemetry_or_plate_fields: true,
            listed_in_workholding_list: true,
            invalid_input_rejected: true,
        };
        assert!(verify_mcp_single_fixture(kind, &entry).is_ok());
        let mut bad = entry;
        bad.has_telemetry_or_plate_fields = false;
        assert!(verify_mcp_single_fixture(kind, &bad).is_err());
    }

    for wizard in [
        WorkholdingWizardKind::FlipJig,
        WorkholdingWizardKind::FixturePlate,
        WorkholdingWizardKind::SoftJaw,
    ] {
        let entry = McpWizardOutcomeEntry {
            wizard,
            setup_count_after: 2,
            created_setup_id: Some("s2".to_string()),
            pin_or_pocket_verified: true,
            exported_stl_files_exist: true,
            invalid_wizard_rejected: true,
        };
        assert!(verify_mcp_single_wizard(wizard, &entry).is_ok());
        let mut bad = entry;
        bad.pin_or_pocket_verified = false;
        assert!(verify_mcp_single_wizard(wizard, &bad).is_err());
    }

    let mut sk_kinds = BTreeSet::new();
    for k in [
        "rectangle",
        "circle",
        "slot",
        "polygon",
        "polyline",
        "bolt_circle",
        "hole_grid",
        "text",
    ] {
        sk_kinds.insert(k.to_string());
    }
    let sk = McpSketchAuthoringCapture {
        authored_entity_kinds: sk_kinds,
        inspected_entity_count: 8,
        moved_entity_count: 2,
        construction_toggled: true,
        region_count_after_rebuild: 2,
        extracted_feature_count: 2,
        entity_removed: true,
        sketch_removed: true,
    };
    assert!(verify_mcp_sketch_primitives(&sk).is_ok());
    assert!(verify_mcp_sketch_edits(&sk).is_ok());
    let mut bad_sk = sk.clone();
    bad_sk.inspected_entity_count = 2;
    assert!(verify_mcp_sketch_primitives(&bad_sk).is_err());
    let mut bad_sk = sk;
    bad_sk.entity_removed = false;
    assert!(verify_mcp_sketch_edits(&bad_sk).is_err());

    let mut cutter_kinds = BTreeSet::new();
    for k in [
        "bull_nose",
        "chamfer",
        "face_mill",
        "lollipop",
        "slot_mill",
        "dovetail",
    ] {
        cutter_kinds.insert(k.to_string());
    }
    let prof = McpProfilesLifecycleCapture {
        added_cutter_kinds: cutter_kinds,
        global_tool_added_and_inspected: true,
        tool_edited_duplicated_and_preset_added: true,
        referenced_tool_removal_rejected: true,
        machine_clone_edit_export_import_ok: true,
        builtin_machine_edit_rejected: true,
        post_clone_edit_export_import_ok: true,
        builtin_post_edit_rejected: true,
        ..Default::default()
    };
    assert!(verify_mcp_specialty_cutters(&prof).is_ok());
    assert!(verify_mcp_custom_machine_profile(&prof).is_ok());
    assert!(verify_mcp_custom_post_profile(&prof).is_ok());
    assert!(verify_mcp_builtin_profile_edits_refused(&prof).is_ok());
    let mut bad_p = prof.clone();
    bad_p.added_cutter_kinds.clear();
    assert!(verify_mcp_specialty_cutters(&bad_p).is_err());
    let mut bad_p = prof.clone();
    bad_p.machine_clone_edit_export_import_ok = false;
    assert!(verify_mcp_custom_machine_profile(&bad_p).is_err());
    let mut bad_p = prof.clone();
    bad_p.post_clone_edit_export_import_ok = false;
    assert!(verify_mcp_custom_post_profile(&bad_p).is_err());
    let mut bad_p = prof;
    bad_p.builtin_post_edit_rejected = false;
    assert!(verify_mcp_builtin_profile_edits_refused(&bad_p).is_err());

    for (stock_kind, label) in [
        (McpBackplotStockKind::ExplicitBox, "box"),
        (McpBackplotStockKind::CenteredBox, "box"),
        (McpBackplotStockKind::CylindricalBar, "cylinder"),
    ] {
        let cap = McpBackplotStockCapture {
            stock_kind,
            passed: true,
            resolved_stock_kind: label.to_string(),
            resolved_tool_count: 2,
            exported_stl_triangles: 100,
            exported_stl_exists: true,
            report_file_exists: true,
            invalid_input_rejected: true,
        };
        assert!(verify_mcp_single_backplot(stock_kind, &cap).is_ok());
        let mut bad = cap;
        bad.exported_stl_exists = false;
        assert!(verify_mcp_single_backplot(stock_kind, &bad).is_err());
    }

    let sim = McpExtendedSimProbesCapture {
        tridexel_ray_probe_non_empty: true,
        heightmap_ray_probe_non_empty: true,
        smooth_preview_reported: true,
        verified_tab_count: 2,
        tabs_passed: true,
        from_part_solid_passed: true,
        exported_stl_triangles: 200,
        exported_stl_exists: true,
        report_file_exists: true,
        rotary_u_zone_count: 1,
    };
    assert!(verify_mcp_sim_ray_probes_smooth(&sim).is_ok());
    assert!(verify_mcp_sim_holding_tabs(&sim).is_ok());
    assert!(verify_mcp_sim_export_stock_stl(&sim).is_ok());
    let mut bad_sim = sim.clone();
    bad_sim.tridexel_ray_probe_non_empty = false;
    assert!(verify_mcp_sim_ray_probes_smooth(&bad_sim).is_err());
    let mut bad_sim = sim.clone();
    bad_sim.tabs_passed = false;
    assert!(verify_mcp_sim_holding_tabs(&bad_sim).is_err());
    let mut bad_sim = sim;
    bad_sim.exported_stl_exists = false;
    assert!(verify_mcp_sim_export_stock_stl(&bad_sim).is_err());

    assert!(verify_mcp_rejection_observed(true, "invalid param").is_ok());
    assert!(verify_mcp_rejection_observed(false, "invalid param").is_err());
    assert!(verify_mcp_rejection_observed(true, "   ").is_err());
}

// ── Workstream D: cli_command_coverage ─────────────────────────────────────────────────────────

#[test]
fn negative_cli_r2_sketches_and_tools_verifiers() {
    let rej = CliR2RejectBatchOutcome {
        rejected_count: 2,
        expected_count: 2,
        all_messages_non_empty: true,
    };
    assert!(verify_r2_reject_batch(&rej).is_ok());
    let mut bad_rej = rej;
    bad_rej.rejected_count = 1;
    assert!(verify_r2_reject_batch(&bad_rej).is_err());

    let prim = CliR2SketchPrimitivesOutcome {
        sketch_id: "sk_xy_main".to_string(),
        entity_count: 3,
        region_count: 1,
        hole_count: 4,
        json_valid: true,
    };
    assert!(verify_r2_sketch_primitives(&prim).is_ok());
    let mut bad = prim;
    bad.hole_count = 2;
    assert!(verify_r2_sketch_primitives(&bad).is_err());

    let edit = CliR2SketchEditOutcome {
        moved_entity_id: "e_rect_1".to_string(),
        construction_toggled: true,
        removed_entity_id: "e_rect_1".to_string(),
        human_output_non_empty: true,
        ..Default::default()
    };
    assert!(verify_r2_sketch_edit(&edit).is_ok());
    let mut bad = edit;
    bad.construction_toggled = false;
    assert!(verify_r2_sketch_edit(&bad).is_err());

    let ext = CliR2SketchExtractOutcome {
        aligned: true,
        extracted_feature_count: 1,
        human_output_non_empty: true,
    };
    assert!(verify_r2_sketch_extract(&ext).is_ok());
    let mut bad = ext;
    bad.aligned = false;
    assert!(verify_r2_sketch_extract(&bad).is_err());

    let mis = CliR2SketchMisalignedOutcome {
        exited_nonzero: true,
        aligned_flag: Some(false),
        error_kind: "sketch_not_aligned_with_setup_z".to_string(),
        human_failed: true,
    };
    assert!(verify_r2_sketch_misaligned(&mis).is_ok());
    let mut bad = mis;
    bad.error_kind = "other".to_string();
    assert!(verify_r2_sketch_misaligned(&bad).is_err());

    let tproj = CliR2ToolsProjectEditOutcome {
        added_tool_ids: vec!["t_flat_r2".to_string(), "t_dove_r2".to_string()],
        edited_tool_id: "t_flat_r2".to_string(),
        persisted_diameter_mm: 7.5,
        persisted_flutes: 4,
        inspect_human_non_empty: true,
    };
    assert!(verify_r2_tools_project_edit(&tproj).is_ok());
    let mut bad = tproj;
    bad.persisted_flutes = 2;
    assert!(verify_r2_tools_project_edit(&bad).is_err());

    let tglob = CliR2ToolsGlobalCrudOutcome {
        preferred_count: 1,
        duplicate_succeeded: true,
        remove_succeeded: true,
        human_output_non_empty: true,
        ..Default::default()
    };
    assert!(verify_r2_tools_global_crud(&tglob).is_ok());
    let mut bad = tglob;
    bad.preferred_count = 0;
    assert!(verify_r2_tools_global_crud(&bad).is_err());

    let pre = CliR2PresetsCrudOutcome {
        manual_preset_id: "al_manual_sfm".to_string(),
        derived_preset_id: "al_derived_ovr".to_string(),
        overwrite_succeeded: true,
        deleted_preset_id: "al_derived_ovr".to_string(),
        ..Default::default()
    };
    assert!(verify_r2_presets_crud(&pre).is_ok());
    let mut bad = pre;
    bad.deleted_preset_id.clear();
    assert!(verify_r2_presets_crud(&bad).is_err());

    let calc = CliR2CalcThinningOutcome {
        narrow_rpm: 10000.0,
        narrow_feed_mm_min: 1000.0,
        narrow_thinning_active: true,
        narrow_multiplier: 1.5,
        wide_thinning_active: false,
        wide_multiplier: 1.0,
    };
    assert!(verify_r2_calc_thinning(&calc).is_ok());
    let mut bad = calc;
    bad.wide_multiplier = 1.4;
    assert!(verify_r2_calc_thinning(&bad).is_err());

    let mp = CliR2MatchPresetOutcome {
        human_match_non_empty: true,
        resolved_preset_present: true,
    };
    assert!(verify_r2_match_preset(&mp).is_ok());
    let mut bad = mp;
    bad.resolved_preset_present = false;
    assert!(verify_r2_match_preset(&bad).is_err());

    let fus = CliR2FusionImportOutcome {
        imported_tool_count: 2,
        imported_preset_count: 2,
        human_output_non_empty: true,
    };
    assert!(verify_r2_fusion_import(&fus).is_ok());
    let mut bad = fus;
    bad.imported_preset_count = 1;
    assert!(verify_r2_fusion_import(&bad).is_err());
}

#[test]
fn negative_cli_r2_setup_op_workholding_and_pipeline_verifiers() {
    for mode in [
        CliStockMode::RelativeBox,
        CliStockMode::FixedBox,
        CliStockMode::RelativeCylinder,
        CliStockMode::FixedCylinder,
    ] {
        let rec = CliR2StockModeRecord {
            mode: mode.as_str().to_string(),
            configured_ok: true,
            persisted_kind_matches: true,
            human_and_json_ok: true,
            stock_transform_applied: true,
        };
        assert!(verify_r2_single_stock_mode(&rec, mode).is_ok());
        let mut bad = rec;
        bad.persisted_kind_matches = false;
        assert!(verify_r2_single_stock_mode(&bad, mode).is_err());
    }

    let wcs = CliR2WcsPinAlignOutcome {
        setup_id: "s1".to_string(),
        probed_pin_datum_present: true,
        alignment_updated: true,
        human_output_non_empty: true,
    };
    assert!(verify_r2_wcs_pin_align(&wcs).is_ok());
    let mut bad = wcs;
    bad.probed_pin_datum_present = false;
    assert!(verify_r2_wcs_pin_align(&bad).is_err());

    let carry = CliR2CarryoverOutcome {
        link_succeeded: true,
        clear_succeeded: true,
        carryover_cleared_in_project: true,
        ..Default::default()
    };
    assert!(verify_r2_carryover(&carry).is_ok());
    let mut bad = carry;
    bad.carryover_cleared_in_project = false;
    assert!(verify_r2_carryover(&bad).is_err());

    let rot = CliR2RotaryBodiesPart {
        rotary_modes_verified: 2,
        rotary_axes_and_unwinds_ok: true,
        set_post_human_and_json_ok: true,
        target_bodies_set_and_cleared_ok: true,
        rotary_invalid_inputs_rejected: 0,
        ..Default::default()
    };
    assert!(verify_r2_rotary_post_bodies(&rot).is_ok());
    let mut bad = rot;
    bad.set_post_human_and_json_ok = false;
    assert!(verify_r2_rotary_post_bodies(&bad).is_err());

    for scope in [
        CliTransformScope::ProjectModel,
        CliTransformScope::SetupPose,
        CliTransformScope::PartPlacement,
    ] {
        let rec = CliR2TransformScopeRecord {
            scope: scope.as_str().to_string(),
            applied_ok: true,
            persisted_matches: true,
            human_or_json_ok: true,
            non_rigid_setup_rejected: false,
        };
        assert!(verify_r2_single_transform_scope(&rec, scope).is_ok());
        let mut bad = rec;
        bad.persisted_matches = false;
        assert!(verify_r2_single_transform_scope(&bad, scope).is_err());
    }

    for family in [
        CliOpStrategyFamily::Milling2d,
        CliOpStrategyFamily::Surfacing3d,
        CliOpStrategyFamily::SpecialtyCutting,
        CliOpStrategyFamily::RotaryIndexing,
    ] {
        let out = CliR2OpFamilyOutcome {
            family: family.as_str().to_string(),
            op_id: "op_1".to_string(),
            strategy_added: true,
            edit_json_id: "op_1".to_string(),
        };
        assert!(verify_r2_op_family(&out, family).is_ok());
        let mut bad = out;
        bad.edit_json_id = "wrong".to_string();
        assert!(verify_r2_op_family(&bad, family).is_err());
    }

    let sel = CliR2OpSelectOutcome {
        cad_selection_succeeded: true,
        sketch_selection_succeeded: true,
        selection_persisted: true,
    };
    assert!(verify_r2_op_select(&sel).is_ok());
    let mut bad = sel;
    bad.selection_persisted = false;
    assert!(verify_r2_op_select(&bad).is_err());

    let life = CliR2OpLifecycleOutcome {
        suppress_succeeded: true,
        duplicate_succeeded: true,
        reorder_succeeded: true,
        remove_succeeded: true,
        duplicate_removed_in_project: true,
        ..Default::default()
    };
    assert!(verify_r2_op_lifecycle(&life).is_ok());
    let mut bad = life;
    bad.duplicate_removed_in_project = false;
    assert!(verify_r2_op_lifecycle(&bad).is_err());

    for fixture in [
        WorkholdingFixtureKind::Vise,
        WorkholdingFixtureKind::Clamp,
        WorkholdingFixtureKind::Spoilboard,
        WorkholdingFixtureKind::VBlock,
        WorkholdingFixtureKind::Parallels,
        WorkholdingFixtureKind::Block123,
        WorkholdingFixtureKind::RotaryModule,
    ] {
        let out = CliR2FixtureKindOutcome {
            kind: fixture.as_str().to_string(),
            fixture_id: "fix_1".to_string(),
            listed_in_setup: true,
            removed_id: "fix_1".to_string(),
            ..Default::default()
        };
        assert!(verify_r2_workholding_fixture(&out, fixture).is_ok());
        let mut bad = out;
        bad.listed_in_setup = false;
        assert!(verify_r2_workholding_fixture(&bad, fixture).is_err());
    }

    let plate = CliR2PlateAssemblyOutcome {
        fixture_id: "p1".to_string(),
        pin_id: "pin1".to_string(),
        clamp_id: "cl1".to_string(),
    };
    assert!(verify_r2_workholding_plate(&plate).is_ok());
    let mut bad = plate;
    bad.clamp_id.clear();
    assert!(verify_r2_workholding_plate(&bad).is_err());

    for wizard in [
        WorkholdingWizardKind::FlipJig,
        WorkholdingWizardKind::FixturePlate,
        WorkholdingWizardKind::SoftJaw,
    ] {
        let out = CliR2WizardOutcome {
            wizard: wizard.as_str().to_string(),
            pin_count: 4,
            setup2_id: "s2".to_string(),
            fixed_jaw_triangles: 100,
            stl_files_exist: true,
        };
        assert!(verify_r2_workholding_wizard(&out, wizard).is_ok());
        let bad = CliR2WizardOutcome {
            wizard: wizard.as_str().to_string(),
            ..Default::default()
        };
        assert!(verify_r2_workholding_wizard(&bad, wizard).is_err());
    }

    let proj = CliR2ProjectLifecycleOutcome {
        pure_2d: true,
        material_id: "aluminum-6061-t6".to_string(),
        schema_version: 1,
    };
    assert!(verify_r2_project_lifecycle(&proj).is_ok());
    let mut bad = proj;
    bad.schema_version = 0;
    assert!(verify_r2_project_lifecycle(&bad).is_err());

    let swap = CliR2MachineSwapOutcome {
        dry_run_human_non_empty: true,
        target_machine_id: "generic".to_string(),
    };
    assert!(verify_r2_machine_swap(&swap).is_ok());
    let mut bad = swap;
    bad.target_machine_id = "other".to_string();
    assert!(verify_r2_machine_swap(&bad).is_err());

    let ko = CliR2KeepoutLifecycleOutcome {
        created_keepout_id: "ko_box_1".to_string(),
        applied_setup_id: "s1".to_string(),
        removed_keepout_id: "ko_box_1".to_string(),
        ..Default::default()
    };
    assert!(verify_r2_keepout_lifecycle(&ko).is_ok());
    let mut bad = ko;
    bad.applied_setup_id.clear();
    assert!(verify_r2_keepout_lifecycle(&bad).is_err());

    for domain in [
        CliProfileDomain::PostProcessor,
        CliProfileDomain::MachineDefinition,
    ] {
        let rt = CliR2ProfileRoundTripOutcome {
            domain: domain.as_str().to_string(),
            clone_action: "clone".to_string(),
            edit_action: "edit".to_string(),
            export_action: "export".to_string(),
            delete_action: "delete".to_string(),
            import_action: "import".to_string(),
            ..Default::default()
        };
        assert!(verify_r2_profile_round_trip(&rt, domain).is_ok());
        let mut bad = rt;
        bad.import_action = "failed".to_string();
        assert!(verify_r2_profile_round_trip(&bad, domain).is_err());

        let bi = CliR2ProfileBuiltinRejectOutcome {
            domain: domain.as_str().to_string(),
            edit_rejected: true,
            delete_rejected: true,
        };
        assert!(verify_r2_profile_builtin_reject(&bi, domain).is_ok());
        let mut bad = bi;
        bad.delete_rejected = false;
        assert!(verify_r2_profile_builtin_reject(&bad, domain).is_err());
    }

    let gen_out = CliR2FilteredGenerateOutcome {
        passed: true,
        cl_schema_version: 1,
        cl_operation_count: 1,
    };
    assert!(verify_r2_filtered_generate_cl(&gen_out).is_ok());
    let mut bad = gen_out;
    bad.cl_operation_count = 0;
    assert!(verify_r2_filtered_generate_cl(&bad).is_err());

    let insp = CliR2InspectFormatsOutcome {
        step_kind: "step".to_string(),
        mesh_kind: "mesh".to_string(),
        vector_kind: "vector_2d".to_string(),
        imperial_human_non_empty: true,
    };
    assert!(verify_r2_inspect_formats(&insp).is_ok());
    let mut bad = insp;
    bad.vector_kind = "unknown".to_string();
    assert!(verify_r2_inspect_formats(&bad).is_err());

    let adv = CliR2AdvisorFixOutcome {
        strict_check_failed: true,
        strict_human_non_empty: true,
        applied_fix_count: 1,
    };
    assert!(verify_r2_advisor_fix(&adv).is_ok());
    let mut bad = adv;
    bad.applied_fix_count = 0;
    assert!(verify_r2_advisor_fix(&bad).is_err());

    let reach = CliR2ReachOutcome {
        setup_id: "s1".to_string(),
        tool_diameter_mm: 6.0,
        oversized_tool_human_non_empty: true,
    };
    assert!(verify_r2_reach(&reach).is_ok());
    let mut bad = reach;
    bad.tool_diameter_mm = 0.0;
    assert!(verify_r2_reach(&bad).is_err());

    let vgp = CliR2VerifyGcodePositiveOutcome {
        bounds_passed: true,
        cyl_passed: true,
        stl_exported: true,
    };
    assert!(verify_r2_verify_gcode_positive(&vgp).is_ok());
    let mut bad = vgp;
    bad.stl_exported = false;
    assert!(verify_r2_verify_gcode_positive(&bad).is_err());

    let vgc = CliR2VerifyGcodeCrashOutcome {
        exited_nonzero: true,
        human_output_non_empty: true,
    };
    assert!(verify_r2_verify_gcode_crash(&vgc).is_ok());
    let mut bad = vgc;
    bad.exited_nonzero = false;
    assert!(verify_r2_verify_gcode_crash(&bad).is_err());

    let val = CliR2ValidatePassOutcome {
        human_passed_banner: true,
        human_physics_section: true,
        json_passed: true,
        json_physics_present: true,
    };
    assert!(verify_r2_validate_pass(&val).is_ok());
    let mut bad = val;
    bad.json_physics_present = false;
    assert!(verify_r2_validate_pass(&bad).is_err());

    let sim = CliR2SimulateMetrologyOutcome {
        tridexel_ray_hits: 1,
        heightmap_ray_hits: 1,
        smooth_preview_present: true,
        surface_finish_present: true,
        stock_stl_exists: true,
    };
    assert!(verify_r2_simulate_metrology(&sim).is_ok());
    let mut bad = sim;
    bad.stock_stl_exists = false;
    assert!(verify_r2_simulate_metrology(&bad).is_err());

    let cb = CliR2CarryoverBuildOutcome {
        build_succeeded_banner: true,
        summary_file_count: 2,
    };
    assert!(verify_r2_carryover_build(&cb).is_ok());
    let mut bad = cb;
    bad.summary_file_count = 1;
    assert!(verify_r2_carryover_build(&bad).is_err());

    let rs = CliR2ReloadStepOutcome {
        human_banner_present: true,
        json_passed: true,
    };
    assert!(verify_r2_reload_step(&rs).is_ok());
    let mut bad = rs;
    bad.json_passed = false;
    assert!(verify_r2_reload_step(&bad).is_err());

    let bun = CliR2BundleRoundTripOutcome {
        pack_banner_present: true,
        unpack_banner_present: true,
        unpacked_setup_count: 1,
        expected_setup_count: 1,
    };
    assert!(verify_r2_bundle_round_trip(&bun).is_ok());
    let mut bad = bun;
    bad.unpacked_setup_count = 0;
    assert!(verify_r2_bundle_round_trip(&bad).is_err());
}

// ── Single-Action Current-State Split Verifiers (p48-cs-non-gui) ─────────────────────────────────

#[test]
fn negative_single_action_current_state_verifiers_cli_and_mcp() {
    // CLI Full Parity atomic current-state verifiers
    let mut ps = ProjectSetupCrudCapture::default();
    assert!(verify_cli_model_added(&ps).is_err());
    assert!(verify_cli_model_removed(&ps).is_err());
    ps.model_added_and_listed = true;
    ps.model_removed_cleanly = true;
    assert!(verify_cli_model_added(&ps).is_ok());
    assert!(verify_cli_model_removed(&ps).is_ok());

    let mut tools = ToolsFullCrudCapture::default();
    assert!(verify_cli_preset_added(&tools).is_err());
    assert!(verify_cli_preset_deleted(&tools).is_err());
    assert!(verify_cli_tools_synced(&tools).is_err());
    assert!(verify_cli_cutter_absent_after_force_remove(&tools).is_err());
    assert!(verify_cli_op_tool_reference_cleared(&tools).is_err());
    tools.preset_present = true;
    tools.preset_absent = true;
    tools.synced_from_machine = true;
    tools.forced_remove_succeeded = true;
    tools.forced_remove_detached_op = true;
    assert!(verify_cli_preset_added(&tools).is_ok());
    assert!(verify_cli_preset_deleted(&tools).is_ok());
    assert!(verify_cli_tools_synced(&tools).is_ok());
    assert!(verify_cli_cutter_absent_after_force_remove(&tools).is_ok());
    assert!(verify_cli_op_tool_reference_cleared(&tools).is_ok());

    let mut wh = WorkholdingSamplesCapture::default();
    assert!(verify_cli_fixture_attached(&wh).is_err());
    assert!(verify_cli_fixture_removed(&wh).is_err());
    wh.custom_fixture_attached = true;
    wh.custom_fixture_listed = true;
    wh.custom_fixture_removed = true;
    assert!(verify_cli_fixture_attached(&wh).is_ok());
    assert!(verify_cli_fixture_removed(&wh).is_ok());

    // CLI R2 atomic current-state verifiers
    let mut carry = CliR2CarryoverOutcome::default();
    assert!(verify_r2_carryover_linked(&carry).is_err());
    assert!(verify_r2_carryover_cleared(&carry).is_err());
    carry.link_succeeded = true;
    carry.carryover_linked_to_setup0 = true;
    carry.clear_succeeded = true;
    carry.carryover_cleared_in_project = true;
    assert!(verify_r2_carryover_linked(&carry).is_ok());
    assert!(verify_r2_carryover_cleared(&carry).is_ok());

    let mut fx = CliR2FixtureKindOutcome {
        kind: WorkholdingFixtureKind::Vise.as_str().to_string(),
        fixture_id: "fx_1".to_string(),
        listed_in_setup: true,
        removed_id: "fx_1".to_string(),
        remaining_fixture_count: 1,
    };
    assert!(verify_r2_workholding_fixture_added(&fx, WorkholdingFixtureKind::Vise).is_ok());
    assert!(verify_r2_workholding_fixture_removed(&fx, WorkholdingFixtureKind::Vise).is_err());
    fx.remaining_fixture_count = 0;
    assert!(verify_r2_workholding_fixture_removed(&fx, WorkholdingFixtureKind::Vise).is_ok());

    let mut tglob = CliR2ToolsGlobalCrudOutcome::default();
    assert!(verify_r2_tools_global_added(&tglob).is_err());
    assert!(verify_r2_tools_global_removed(&tglob).is_err());
    tglob.tool_listed = true;
    tglob.remove_succeeded = true;
    tglob.tool_absent = true;
    assert!(verify_r2_tools_global_added(&tglob).is_ok());
    assert!(verify_r2_tools_global_removed(&tglob).is_ok());

    let mut prof = CliR2ProfileRoundTripOutcome {
        domain: CliProfileDomain::PostProcessor.as_str().to_string(),
        ..Default::default()
    };
    assert!(verify_r2_profile_listed(&prof, CliProfileDomain::PostProcessor).is_err());
    assert!(verify_r2_profile_absent(&prof, CliProfileDomain::PostProcessor).is_err());
    prof.profile_listed = true;
    prof.profile_absent = true;
    assert!(verify_r2_profile_listed(&prof, CliProfileDomain::PostProcessor).is_ok());
    assert!(verify_r2_profile_absent(&prof, CliProfileDomain::PostProcessor).is_ok());

    // MCP full surface & R1 atomic current-state verifiers
    let mut surf = McpSurfaceActionCapture::default();
    assert!(verify_mcp_cad_inspect_faces(&surf).is_err());
    assert!(verify_mcp_project_model_list(&surf).is_err());
    assert!(verify_mcp_catalog_materials(&surf).is_err());
    assert!(verify_mcp_catalog_machines_and_posts(&surf).is_err());
    assert!(verify_mcp_advisor_report(&surf).is_err());
    surf.completed_tools.insert("cad_inspect".to_string());
    surf.completed_tools.insert("project_models".to_string());
    surf.completed_tools.insert("materials_list".to_string());
    surf.completed_tools.insert("machines_manage".to_string());
    surf.completed_tools.insert("posts_manage".to_string());
    surf.completed_tools.insert("advisor_check".to_string());
    surf.cad_face_count = 6;
    surf.model_count = 1;
    surf.material_count = 13;
    surf.machine_count = 2;
    surf.post_count = 2;
    surf.advisor_ok = true;
    assert!(verify_mcp_cad_inspect_faces(&surf).is_ok());
    assert!(verify_mcp_project_model_list(&surf).is_ok());
    assert!(verify_mcp_catalog_materials(&surf).is_ok());
    assert!(verify_mcp_catalog_machines_and_posts(&surf).is_ok());
    assert!(verify_mcp_advisor_report(&surf).is_ok());

    let mut mprof = McpProfilesLifecycleCapture::default();
    assert!(verify_mcp_custom_machine_listed(&mprof).is_err());
    assert!(verify_mcp_custom_machine_absent(&mprof).is_err());
    assert!(verify_mcp_custom_post_listed(&mprof).is_err());
    assert!(verify_mcp_custom_post_absent(&mprof).is_err());
    assert!(verify_mcp_builtin_machine_edit_refused(&mprof).is_err());
    assert!(verify_mcp_builtin_post_edit_refused(&mprof).is_err());
    mprof.machine_listed = true;
    mprof.machine_absent = true;
    mprof.post_listed = true;
    mprof.post_absent = true;
    mprof.builtin_machine_edit_rejected = true;
    mprof.builtin_post_edit_rejected = true;
    assert!(verify_mcp_custom_machine_listed(&mprof).is_ok());
    assert!(verify_mcp_custom_machine_absent(&mprof).is_ok());
    assert!(verify_mcp_custom_post_listed(&mprof).is_ok());
    assert!(verify_mcp_custom_post_absent(&mprof).is_ok());
    assert!(verify_mcp_builtin_machine_edit_refused(&mprof).is_ok());
    assert!(verify_mcp_builtin_post_edit_refused(&mprof).is_ok());

    let mut msk = McpSketchAuthoringCapture::default();
    assert!(verify_mcp_sketch_circle_moved(&msk).is_err());
    assert!(verify_mcp_sketch_circle_construction(&msk).is_err());
    assert!(verify_mcp_sketch_features_extracted(&msk).is_err());
    assert!(verify_mcp_sketch_circle_removed(&msk).is_err());
    assert!(verify_mcp_parametric_sketch_removed(&msk).is_err());
    msk.moved_entity_count = 1;
    msk.construction_toggled = true;
    msk.extracted_feature_count = 1;
    msk.entity_removed = true;
    msk.sketch_removed = true;
    assert!(verify_mcp_sketch_circle_moved(&msk).is_ok());
    assert!(verify_mcp_sketch_circle_construction(&msk).is_ok());
    assert!(verify_mcp_sketch_features_extracted(&msk).is_ok());
    assert!(verify_mcp_sketch_circle_removed(&msk).is_ok());
    assert!(verify_mcp_parametric_sketch_removed(&msk).is_ok());
}
