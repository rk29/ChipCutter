//! Deterministic negative-assertion unit tests for every new or modified `Then` verifier
//! introduced in `behavior/automation/` CLI & MCP behavioral cleanup (`p48-m4`).

use std::collections::BTreeSet;

use crate::{
    driver::{
        CliCustomFixtureLifecycleCapture, CliErrorExitRecord, CliHumanOutputRecord,
        CliParitySetupCrudCapture, DriverMcpAuthorizedUndoOutcome,
        DriverMcpSecurityRejectionOutcome, McpExecutorErrorRecord, McpHttpChunkedPingCapture,
        McpHttpIdleExpiryCapture, McpHttpRejectRecord, McpSurfaceActionCapture,
        McpWorkspaceEscapeCapture, OpKeepoutCrudCapture, ProjectSetupCrudCapture,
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

// ── Workstream A1: mcp_http_sessions ─────────────────────────────────────────────────────────────

#[test]
fn negative_mcp_http_idle_chunked_and_single_rejections() {
    let idle = McpHttpIdleExpiryCapture {
        session_id: "chipmcp-1".into(),
        active_count_before_expiry: 1,
        active_count_after_expiry: 0,
        expiry_callback_fired: true,
        followup_http_status: 200,
        followup_returned_session_id: "chipmcp-1".into(),
        active_count_after_followup: 1,
        original_client_name: "client-a".into(),
        original_client_version: Some("1.0".into()),
        revived_client_name: "client-a".into(),
        revived_client_version: Some("1.0".into()),
    };
    assert_rejects_mutations!(fields: idle, verify_mcp_http_idle_expiry_drops_to_zero, [active_count_after_expiry = 1]);
    assert_rejects_mutations!(fields: idle, verify_mcp_http_idle_followup_revives_identity, [revived_client_name = "other".into()]);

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
        init_minted_session_id: "chipmcp-abc".into(),
        initialized_notif_http_status: 202,
    };
    assert_rejects_mutations!(fields: chunked, verify_mcp_http_chunked_request, [chunked_http_status = 500]);
    assert_rejects_mutations!(fields: chunked, verify_mcp_http_health_ping_and_init, [initialized_notif_http_status = 200]);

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
            error_message: "refused".into(),
        };
        assert!(verify_single_mcp_http_rejection(case, &ok, false).is_err());
        assert_rejects_mutations!(
            ok,
            |r| verify_single_mcp_http_rejection(case, r, true),
            [|r| {
                r.http_status = 200;
                r.jsonrpc_error_code = None;
            }]
        );
    }

    for case in McpExecutorErrorCase::ALL {
        let ok = McpExecutorErrorRecord {
            total_probes: 2,
            rejected_count: 2,
            error_messages: vec!["err1".into(), "err2".into()],
            state_unchanged: true,
        };
        assert_rejects_mutations!(fields: ok, |r| verify_single_mcp_executor_error(case, r), [state_unchanged = false]);
    }
}

// ── Workstream A2: cli_human_errors ──────────────────────────────────────────────────────────────

#[test]
fn negative_cli_human_single_verifiers() {
    let rec = |stdout: &str| CliHumanOutputRecord {
        command_label: "cmd".into(),
        exit_code: 0,
        stdout: stdout.into(),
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
            command_label: case.as_str().into(),
            exit_code: 1,
            stdout: String::new(),
            stderr: msg.into(),
        };
        assert_rejects_mutations!(fields: ok, |r| verify_single_cli_error_exit(case, r), [exit_code = 0]);
    }

    let fix = CliCustomFixtureLifecycleCapture {
        added_fixture_id: "fix_1".into(),
        add_exit_zero: true,
        add_stdout_human: "Added fixture fix_1".into(),
        persisted_after_add: true,
        listed_in_human_output: true,
        remove_exit_zero: true,
        remove_stdout_human: "Removed fixture fix_1".into(),
        cleared_after_remove: true,
    };
    assert_rejects_mutations!(fields: fix, verify_cli_custom_fixture_added, [persisted_after_add = false]);
    assert_rejects_mutations!(fields: fix, verify_cli_custom_fixture_removed, [cleared_after_remove = false]);
}

// ── Workstream A3: mcp_automation ────────────────────────────────────────────────────────────────

#[test]
fn negative_mcp_automation_split_verifiers() {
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
    assert_rejects_mutations!(fields: rej, verify_mcp_security_rejections, [cross_origin_status = 200]);

    let undo = DriverMcpAuthorizedUndoOutcome {
        authorized_edit_applied: true,
        undo_restored_prior_state: true,
    };
    assert_rejects_mutations!(fields: undo, verify_mcp_authorized_edit_applied, [authorized_edit_applied = false]);
    assert_rejects_mutations!(fields: undo, verify_mcp_undo_restored_prior_state, [undo_restored_prior_state = false]);

    assert!(verify_gui_mcp_png_preview(320, 240, true, 320, 240, true).is_ok());
    assert!(verify_gui_mcp_png_preview(320, 240, false, 320, 240, true).is_err());
    assert!(verify_gui_mcp_png_preview(320, 240, true, 160, 240, true).is_err());
    assert!(verify_gui_mcp_png_preview(320, 240, true, 320, 240, false).is_err());
}

// ── Workstream B: cli_full_parity ────────────────────────────────────────────────────────────────

#[test]
fn negative_cli_full_parity_decomposed_verifiers() {
    let ps = ProjectSetupCrudCapture {
        expected_machine_id: "carvera-air".into(),
        machine_swapped_to: "carvera-air".into(),
        reloaded_machine_matches: true,
        model_added_and_listed: true,
        model_removed_cleanly: true,
        ..Default::default()
    };
    assert_rejects_mutations!(fields: ps, verify_cli_machine_swap, [reloaded_machine_matches = false]);
    assert_rejects_mutations!(fields: ps, verify_cli_model_add_remove, [model_removed_cleanly = false]);

    let sc = CliParitySetupCrudCapture {
        added_setup_id: "s2".into(),
        wcs_slot_g55_persisted: true,
        fixed_box_stock_persisted: true,
        post_override_linuxcnc: true,
        duplicate_removed: true,
        ..Default::default()
    };
    assert_rejects_mutations!(fields: sc, verify_cli_setup_crud, [wcs_slot_g55_persisted = false]);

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
    assert_rejects_mutations!(fields: ok_ko, verify_cli_op_lifecycle, [op_selection_updated = false]);
    assert_rejects_mutations!(fields: ok_ko, verify_cli_keepout_apply, [keepout_applied_to_setup = false]);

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
    assert_rejects_mutations!(fields: tools, verify_cli_tools_refuse_in_use, [in_use_remove_refused = false]);
    assert_rejects_mutations!(fields: tools, verify_cli_tools_force_remove, [forced_remove_detached_op = false]);
    assert_rejects_mutations!(fields: tools, verify_cli_tools_edit_dup_prune, [unused_pruned_count = 0]);
    assert_rejects_mutations!(fields: tools, verify_cli_tools_preset_sync, [synced_from_machine = false]);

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
    assert_rejects_mutations!(fields: wh, verify_cli_posts_list_inspect, [post_inspected_grbl = false]);
    assert_rejects_mutations!(fields: wh, verify_cli_samples_generate, [sample_step_face_count = 0]);
    assert_rejects_mutations!(fields: wh, verify_cli_fixture_attach_remove, [custom_fixture_removed = false]);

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
    assert_rejects_mutations!(fields: vg, verify_cli_verify_gcode_valid, [stock_stl_triangle_count = 0]);
    assert_rejects_mutations!(fields: vg, verify_cli_verify_gcode_strict_crash, [strict_crash_critical_count = 0]);
    assert_rejects_mutations!(fields: vg, verify_cli_verify_gcode_inch, [units_fallback_inches_detected = false]);
    assert_rejects_mutations!(fields: vg, verify_cli_verify_gcode_abs_arc, [arc_ijk_absolute_passed = false]);
    assert_rejects_mutations!(fields: vg, verify_cli_verify_gcode_strict_warning, [strict_warning_exit_nonzero = false]);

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
    assert_rejects_mutations!(fields: vsm, verify_cli_validate_generate, [validate_generate_passed = false]);
    assert_rejects_mutations!(fields: vsm, verify_cli_sim_benchmark, [sim_benchmark_has_timing = false]);
    assert_rejects_mutations!(fields: vsm, verify_cli_measure_bores, [measured_spacing_mm = 31.0]);
}

// ── Workstream C1: mcp_full_surface ──────────────────────────────────────────────────────────────

#[test]
fn negative_mcp_full_surface_decomposed_verifiers() {
    let cap = McpSurfaceActionCapture {
        completed_tools: BTreeSet::from(["project_info".into()]),
        passed: true,
        detail: "ok".into(),
        ..Default::default()
    };
    assert!(verify_mcp_surface_action_capture(&cap, &["project_info", "missing_tool"]).is_err());
    assert_rejects_mutations!(fields: cap, |c| verify_mcp_surface_action_capture(c, &["project_info"]), [passed = false]);

    let sec = McpWorkspaceEscapeCapture {
        traversal_path_refused: true,
        sibling_escape_path_refused: true,
        project_unmodified: true,
    };
    assert_rejects_mutations!(
        fields: sec,
        verify_path_traversal_refused,
        [project_unmodified = false, traversal_path_refused = false]
    );

    let focus = McpGuiFocusCapture {
        focus_item_ok: true,
        select_model_ok: true,
        focus_setup_part_ok: true,
        target_model_id: "m1".into(),
        reported_model_id: "m1".into(),
        gizmo_enabled: true,
    };
    assert_rejects_mutations!(fields: focus, verify_gui_focus_and_model_capture, [gizmo_enabled = false]);

    let bp = McpGuiBackplotCapture {
        in_backplot_mode: true,
        report_passed: true,
        removed_volume_mm3: 120.0,
        project_unmutated: true,
    };
    assert_rejects_mutations!(fields: bp, verify_gui_backplot_capture, [project_unmutated = false]);
}

// ── Workstream C2: mcp_edge_coverage ─────────────────────────────────────────────────────────────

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
    assert_rejects_mutations!(fields: rot, verify_mcp_rotary_and_cylinder, [cylinder_stock_reported = false]);
    assert_rejects_mutations!(fields: rot, verify_mcp_wcs_datums, [wcs_modes_applied = 1]);
    assert_rejects_mutations!(fields: rot, verify_mcp_rigid_poses, [part_pose_applied = false]);
    assert_rejects_mutations!(fields: rot, verify_mcp_invalid_rotary_axis_rejected, [invalid_rotary_axis_rejected = false]);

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
            fixture_id: "fix_1".into(),
            triangle_count: 24,
            has_telemetry_or_plate_fields: true,
            listed_in_workholding_list: true,
            invalid_input_rejected: true,
        };
        assert_rejects_mutations!(fields: entry, |e| verify_mcp_single_fixture(kind, e), [has_telemetry_or_plate_fields = false]);
    }

    for wizard in [
        WorkholdingWizardKind::FlipJig,
        WorkholdingWizardKind::FixturePlate,
        WorkholdingWizardKind::SoftJaw,
    ] {
        let entry = McpWizardOutcomeEntry {
            wizard,
            setup_count_after: 2,
            created_setup_id: Some("s2".into()),
            pin_or_pocket_verified: true,
            exported_stl_files_exist: true,
            invalid_wizard_rejected: true,
        };
        assert_rejects_mutations!(fields: entry, |e| verify_mcp_single_wizard(wizard, e), [pin_or_pocket_verified = false]);
    }

    let sk = McpSketchAuthoringCapture {
        authored_entity_kinds: [
            "rectangle",
            "circle",
            "slot",
            "polygon",
            "polyline",
            "bolt_circle",
            "hole_grid",
            "text",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        inspected_entity_count: 8,
        moved_entity_count: 2,
        construction_toggled: true,
        region_count_after_rebuild: 2,
        extracted_feature_count: 2,
        entity_removed: true,
        sketch_removed: true,
    };
    assert_rejects_mutations!(fields: sk, verify_mcp_sketch_primitives, [inspected_entity_count = 2]);
    assert_rejects_mutations!(fields: sk, verify_mcp_sketch_edits, [entity_removed = false]);

    let prof = McpProfilesLifecycleCapture {
        added_cutter_kinds: [
            "bull_nose",
            "chamfer",
            "face_mill",
            "lollipop",
            "slot_mill",
            "dovetail",
        ]
        .into_iter()
        .map(String::from)
        .collect(),
        global_tool_added_and_inspected: true,
        tool_edited_duplicated_and_preset_added: true,
        referenced_tool_removal_rejected: true,
        machine_clone_edit_export_import_ok: true,
        builtin_machine_edit_rejected: true,
        post_clone_edit_export_import_ok: true,
        builtin_post_edit_rejected: true,
        ..Default::default()
    };
    assert_rejects_mutations!(
        prof,
        verify_mcp_specialty_cutters,
        [|p| p.added_cutter_kinds.clear()]
    );
    assert_rejects_mutations!(fields: prof, verify_mcp_custom_machine_profile, [machine_clone_edit_export_import_ok = false]);
    assert_rejects_mutations!(fields: prof, verify_mcp_custom_post_profile, [post_clone_edit_export_import_ok = false]);
    assert_rejects_mutations!(fields: prof, verify_mcp_builtin_profile_edits_refused, [builtin_post_edit_rejected = false]);

    for (stock_kind, label) in [
        (McpBackplotStockKind::ExplicitBox, "box"),
        (McpBackplotStockKind::CenteredBox, "box"),
        (McpBackplotStockKind::CylindricalBar, "cylinder"),
    ] {
        let cap = McpBackplotStockCapture {
            stock_kind,
            passed: true,
            resolved_stock_kind: label.into(),
            resolved_tool_count: 2,
            exported_stl_triangles: 100,
            exported_stl_exists: true,
            report_file_exists: true,
            invalid_input_rejected: true,
        };
        assert_rejects_mutations!(fields: cap, |c| verify_mcp_single_backplot(stock_kind, c), [exported_stl_exists = false]);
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
    assert_rejects_mutations!(fields: sim, verify_mcp_sim_ray_probes_smooth, [tridexel_ray_probe_non_empty = false]);
    assert_rejects_mutations!(fields: sim, verify_mcp_sim_holding_tabs, [tabs_passed = false]);
    assert_rejects_mutations!(fields: sim, verify_mcp_sim_export_stock_stl, [exported_stl_exists = false]);

    assert!(verify_mcp_rejection_observed(true, "invalid param").is_ok());
    assert!(verify_mcp_rejection_observed(false, "invalid param").is_err());
    assert!(verify_mcp_rejection_observed(true, "   ").is_err());
}

// ── Workstream D: cli_command_coverage ───────────────────────────────────────────────────────────

#[test]
fn negative_cli_r2_sketches_and_tools_verifiers() {
    assert_rejects_mutations!(
        fields: CliR2RejectBatchOutcome {
            rejected_count: 2,
            expected_count: 2,
            all_messages_non_empty: true,
        },
        verify_r2_reject_batch,
        [rejected_count = 1]
    );
    assert_rejects_mutations!(
        fields: CliR2SketchPrimitivesOutcome {
            sketch_id: "sk_xy_main".into(),
            entity_count: 3,
            region_count: 1,
            hole_count: 4,
            json_valid: true,
        },
        verify_r2_sketch_primitives,
        [hole_count = 2]
    );
    assert_rejects_mutations!(
        fields: CliR2SketchEditOutcome {
            moved_entity_id: "e_rect_1".into(),
            construction_toggled: true,
            removed_entity_id: "e_rect_1".into(),
            human_output_non_empty: true,
            ..Default::default()
        },
        verify_r2_sketch_edit,
        [construction_toggled = false]
    );
    assert_rejects_mutations!(
        fields: CliR2SketchExtractOutcome {
            aligned: true,
            extracted_feature_count: 1,
            human_output_non_empty: true,
        },
        verify_r2_sketch_extract,
        [aligned = false]
    );
    assert_rejects_mutations!(
        fields: CliR2SketchMisalignedOutcome {
            exited_nonzero: true,
            aligned_flag: Some(false),
            error_kind: "sketch_not_aligned_with_setup_z".into(),
            human_failed: true,
        },
        verify_r2_sketch_misaligned,
        [error_kind = "other".into()]
    );
    assert_rejects_mutations!(
        fields: CliR2ToolsProjectEditOutcome {
            added_tool_ids: vec!["t_flat_r2".into(), "t_dove_r2".into()],
            edited_tool_id: "t_flat_r2".into(),
            persisted_diameter_mm: 7.5,
            persisted_flutes: 4,
            inspect_human_non_empty: true,
        },
        verify_r2_tools_project_edit,
        [persisted_flutes = 2]
    );
    assert_rejects_mutations!(
        fields: CliR2ToolsGlobalCrudOutcome {
            preferred_count: 1,
            duplicate_succeeded: true,
            remove_succeeded: true,
            human_output_non_empty: true,
            ..Default::default()
        },
        verify_r2_tools_global_crud,
        [preferred_count = 0]
    );
    assert_rejects_mutations!(
        CliR2PresetsCrudOutcome {
            manual_preset_id: "al_manual_sfm".into(),
            derived_preset_id: "al_derived_ovr".into(),
            overwrite_succeeded: true,
            deleted_preset_id: "al_derived_ovr".into(),
            ..Default::default()
        },
        verify_r2_presets_crud,
        [|p| p.deleted_preset_id.clear()]
    );
    assert_rejects_mutations!(
        fields: CliR2CalcThinningOutcome {
            narrow_rpm: 10000.0,
            narrow_feed_mm_min: 1000.0,
            narrow_thinning_active: true,
            narrow_multiplier: 1.5,
            wide_thinning_active: false,
            wide_multiplier: 1.0,
        },
        verify_r2_calc_thinning,
        [wide_multiplier = 1.4]
    );
    assert_rejects_mutations!(
        fields: CliR2MatchPresetOutcome {
            human_match_non_empty: true,
            resolved_preset_present: true,
        },
        verify_r2_match_preset,
        [resolved_preset_present = false]
    );
    assert_rejects_mutations!(
        fields: CliR2FusionImportOutcome {
            imported_tool_count: 2,
            imported_preset_count: 2,
            human_output_non_empty: true,
        },
        verify_r2_fusion_import,
        [imported_preset_count = 1]
    );
}

#[test]
fn negative_cli_r2_setup_op_workholding_and_pipeline_verifiers() {
    for mode in [
        CliStockMode::RelativeBox,
        CliStockMode::FixedBox,
        CliStockMode::RelativeCylinder,
        CliStockMode::FixedCylinder,
    ] {
        assert_rejects_mutations!(
            fields: CliR2StockModeRecord {
                mode: mode.as_str().into(),
                configured_ok: true,
                persisted_kind_matches: true,
                human_and_json_ok: true,
                stock_transform_applied: true,
            },
            |r| verify_r2_single_stock_mode(r, mode),
            [persisted_kind_matches = false]
        );
    }

    assert_rejects_mutations!(
        fields: CliR2WcsPinAlignOutcome {
            setup_id: "s1".into(),
            probed_pin_datum_present: true,
            alignment_updated: true,
            human_output_non_empty: true,
        },
        verify_r2_wcs_pin_align,
        [probed_pin_datum_present = false]
    );
    assert_rejects_mutations!(
        fields: CliR2CarryoverOutcome {
            link_succeeded: true,
            clear_succeeded: true,
            carryover_cleared_in_project: true,
            ..Default::default()
        },
        verify_r2_carryover,
        [carryover_cleared_in_project = false]
    );
    assert_rejects_mutations!(
        fields: CliR2RotaryBodiesPart {
            rotary_modes_verified: 2,
            rotary_axes_and_unwinds_ok: true,
            set_post_human_and_json_ok: true,
            target_bodies_set_and_cleared_ok: true,
            rotary_invalid_inputs_rejected: 0,
            ..Default::default()
        },
        verify_r2_rotary_post_bodies,
        [set_post_human_and_json_ok = false]
    );

    for scope in [
        CliTransformScope::ProjectModel,
        CliTransformScope::SetupPose,
        CliTransformScope::PartPlacement,
    ] {
        assert_rejects_mutations!(
            fields: CliR2TransformScopeRecord {
                scope: scope.as_str().into(),
                applied_ok: true,
                persisted_matches: true,
                human_or_json_ok: true,
                non_rigid_setup_rejected: false,
            },
            |r| verify_r2_single_transform_scope(r, scope),
            [persisted_matches = false]
        );
    }

    for family in [
        CliOpStrategyFamily::Milling2d,
        CliOpStrategyFamily::Surfacing3d,
        CliOpStrategyFamily::SpecialtyCutting,
        CliOpStrategyFamily::RotaryIndexing,
    ] {
        assert_rejects_mutations!(
            fields: CliR2OpFamilyOutcome {
                family: family.as_str().into(),
                op_id: "op_1".into(),
                strategy_added: true,
                edit_json_id: "op_1".into(),
            },
            |o| verify_r2_op_family(o, family),
            [edit_json_id = "wrong".into()]
        );
    }

    assert_rejects_mutations!(
        fields: CliR2OpSelectOutcome {
            cad_selection_succeeded: true,
            sketch_selection_succeeded: true,
            selection_persisted: true,
        },
        verify_r2_op_select,
        [selection_persisted = false]
    );
    assert_rejects_mutations!(
        fields: CliR2OpLifecycleOutcome {
            suppress_succeeded: true,
            duplicate_succeeded: true,
            reorder_succeeded: true,
            remove_succeeded: true,
            duplicate_removed_in_project: true,
            ..Default::default()
        },
        verify_r2_op_lifecycle,
        [duplicate_removed_in_project = false]
    );

    for fixture in [
        WorkholdingFixtureKind::Vise,
        WorkholdingFixtureKind::Clamp,
        WorkholdingFixtureKind::Spoilboard,
        WorkholdingFixtureKind::VBlock,
        WorkholdingFixtureKind::Parallels,
        WorkholdingFixtureKind::Block123,
        WorkholdingFixtureKind::RotaryModule,
    ] {
        assert_rejects_mutations!(
            fields: CliR2FixtureKindOutcome {
                kind: fixture.as_str().into(),
                fixture_id: "fix_1".into(),
                listed_in_setup: true,
                removed_id: "fix_1".into(),
                ..Default::default()
            },
            |o| verify_r2_workholding_fixture(o, fixture),
            [listed_in_setup = false]
        );
    }

    assert_rejects_mutations!(
        CliR2PlateAssemblyOutcome {
            fixture_id: "p1".into(),
            pin_id: "pin1".into(),
            clamp_id: "cl1".into(),
        },
        verify_r2_workholding_plate,
        [|p| p.clamp_id.clear()]
    );

    for wizard in [
        WorkholdingWizardKind::FlipJig,
        WorkholdingWizardKind::FixturePlate,
        WorkholdingWizardKind::SoftJaw,
    ] {
        let out = CliR2WizardOutcome {
            wizard: wizard.as_str().into(),
            pin_count: 4,
            setup2_id: "s2".into(),
            fixed_jaw_triangles: 100,
            stl_files_exist: true,
        };
        assert!(verify_r2_workholding_wizard(&out, wizard).is_ok());
        let bad = CliR2WizardOutcome {
            wizard: wizard.as_str().into(),
            ..Default::default()
        };
        assert!(verify_r2_workholding_wizard(&bad, wizard).is_err());
    }

    assert_rejects_mutations!(
        fields: CliR2ProjectLifecycleOutcome {
            pure_2d: true,
            material_id: "aluminum-6061-t6".into(),
            schema_version: 1,
        },
        verify_r2_project_lifecycle,
        [schema_version = 0]
    );
    assert_rejects_mutations!(
        fields: CliR2MachineSwapOutcome {
            dry_run_human_non_empty: true,
            target_machine_id: "generic".into(),
        },
        verify_r2_machine_swap,
        [target_machine_id = "other".into()]
    );
    assert_rejects_mutations!(
        CliR2KeepoutLifecycleOutcome {
            created_keepout_id: "ko_box_1".into(),
            applied_setup_id: "s1".into(),
            removed_keepout_id: "ko_box_1".into(),
            ..Default::default()
        },
        verify_r2_keepout_lifecycle,
        [|k| k.applied_setup_id.clear()]
    );

    for domain in [
        CliProfileDomain::PostProcessor,
        CliProfileDomain::MachineDefinition,
    ] {
        assert_rejects_mutations!(
            fields: CliR2ProfileRoundTripOutcome {
                domain: domain.as_str().into(),
                clone_action: "clone".into(),
                edit_action: "edit".into(),
                export_action: "export".into(),
                delete_action: "delete".into(),
                import_action: "import".into(),
                ..Default::default()
            },
            |r| verify_r2_profile_round_trip(r, domain),
            [import_action = "failed".into()]
        );
        assert_rejects_mutations!(
            fields: CliR2ProfileBuiltinRejectOutcome {
                domain: domain.as_str().into(),
                edit_rejected: true,
                delete_rejected: true,
            },
            |b| verify_r2_profile_builtin_reject(b, domain),
            [delete_rejected = false]
        );
    }

    assert_rejects_mutations!(
        fields: CliR2FilteredGenerateOutcome {
            passed: true,
            cl_schema_version: 1,
            cl_operation_count: 1,
        },
        verify_r2_filtered_generate_cl,
        [cl_operation_count = 0]
    );
    assert_rejects_mutations!(
        fields: CliR2InspectFormatsOutcome {
            inspected_kind: "step".into(),
            step_kind: "step".into(),
            mesh_kind: "mesh".into(),
            vector_kind: "vector_2d".into(),
            imperial_human_non_empty: true,
        },
        verify_r2_inspect_formats,
        [vector_kind = "unknown".into()]
    );
    assert_rejects_mutations!(
        fields: CliR2AdvisorFixOutcome {
            strict_check_failed: true,
            strict_human_non_empty: true,
            applied_fix_count: 1,
        },
        verify_r2_advisor_fix,
        [applied_fix_count = 0]
    );
    assert_rejects_mutations!(
        fields: CliR2ReachOutcome {
            setup_id: "s1".into(),
            tool_diameter_mm: 6.0,
            oversized_tool_human_non_empty: true,
        },
        verify_r2_reach,
        [tool_diameter_mm = 0.0]
    );
    assert_rejects_mutations!(
        fields: CliR2VerifyGcodePositiveOutcome {
            bounds_passed: true,
            cyl_passed: true,
            stl_exported: true,
        },
        verify_r2_verify_gcode_positive,
        [stl_exported = false]
    );
    assert_rejects_mutations!(
        fields: CliR2VerifyGcodeCrashOutcome {
            exited_nonzero: true,
            human_output_non_empty: true,
        },
        verify_r2_verify_gcode_crash,
        [exited_nonzero = false]
    );
    assert_rejects_mutations!(
        fields: CliR2ValidatePassOutcome {
            human_passed_banner: true,
            human_physics_section: true,
            json_passed: true,
            json_physics_present: true,
        },
        verify_r2_validate_pass,
        [json_physics_present = false]
    );
    assert_rejects_mutations!(
        fields: CliR2SimulateMetrologyOutcome {
            tridexel_ray_hits: 1,
            heightmap_ray_hits: 1,
            smooth_preview_present: true,
            surface_finish_present: true,
            stock_stl_exists: true,
        },
        verify_r2_simulate_metrology,
        [stock_stl_exists = false]
    );
    assert_rejects_mutations!(
        fields: CliR2CarryoverBuildOutcome {
            build_succeeded_banner: true,
            summary_file_count: 2,
        },
        verify_r2_carryover_build,
        [summary_file_count = 1]
    );
    assert_rejects_mutations!(
        fields: CliR2ReloadStepOutcome {
            human_banner_present: true,
            json_passed: true,
        },
        verify_r2_reload_step,
        [json_passed = false]
    );
    assert_rejects_mutations!(
        fields: CliR2BundleRoundTripOutcome {
            pack_banner_present: true,
            unpack_banner_present: true,
            unpacked_setup_count: 1,
            expected_setup_count: 1,
        },
        verify_r2_bundle_round_trip,
        [unpacked_setup_count = 0]
    );
}

// ── Single-Action Current-State Split Verifiers (p48-cs-non-gui) ─────────────────────────────────

#[test]
fn negative_single_action_current_state_verifiers_cli_and_mcp() {
    let mut ps = ProjectSetupCrudCapture::default();
    assert!(verify_cli_model_added(&ps).is_err());
    assert!(verify_cli_model_removed(&ps).is_err());
    ps.model_added_and_listed = true;
    ps.model_removed_cleanly = true;
    assert!(verify_cli_model_added(&ps).is_ok());
    assert!(verify_cli_model_removed(&ps).is_ok());

    let mut tools = ToolsFullCrudCapture::default();
    for f in [
        verify_cli_preset_added,
        verify_cli_preset_deleted,
        verify_cli_tools_synced,
        verify_cli_cutter_absent_after_force_remove,
        verify_cli_op_tool_reference_cleared,
    ] {
        assert!(f(&tools).is_err());
    }
    tools.preset_present = true;
    tools.preset_absent = true;
    tools.synced_from_machine = true;
    tools.forced_remove_succeeded = true;
    tools.forced_remove_detached_op = true;
    for f in [
        verify_cli_preset_added,
        verify_cli_preset_deleted,
        verify_cli_tools_synced,
        verify_cli_cutter_absent_after_force_remove,
        verify_cli_op_tool_reference_cleared,
    ] {
        assert!(f(&tools).is_ok());
    }

    let mut wh = WorkholdingSamplesCapture::default();
    assert!(verify_cli_fixture_attached(&wh).is_err());
    assert!(verify_cli_fixture_removed(&wh).is_err());
    wh.custom_fixture_attached = true;
    wh.custom_fixture_listed = true;
    wh.custom_fixture_removed = true;
    assert!(verify_cli_fixture_attached(&wh).is_ok());
    assert!(verify_cli_fixture_removed(&wh).is_ok());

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
        kind: WorkholdingFixtureKind::Vise.as_str().into(),
        fixture_id: "fx_1".into(),
        listed_in_setup: true,
        removed_id: "fx_1".into(),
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
        domain: CliProfileDomain::PostProcessor.as_str().into(),
        ..Default::default()
    };
    assert!(verify_r2_profile_listed(&prof, CliProfileDomain::PostProcessor).is_err());
    assert!(verify_r2_profile_absent(&prof, CliProfileDomain::PostProcessor).is_err());
    prof.profile_listed = true;
    prof.profile_absent = true;
    assert!(verify_r2_profile_listed(&prof, CliProfileDomain::PostProcessor).is_ok());
    assert!(verify_r2_profile_absent(&prof, CliProfileDomain::PostProcessor).is_ok());

    let mut surf = McpSurfaceActionCapture::default();
    let surf_fns = [
        verify_mcp_cad_inspect_faces,
        verify_mcp_project_model_list,
        verify_mcp_catalog_materials,
        verify_mcp_catalog_machines_and_posts,
        verify_mcp_advisor_report,
    ];
    for f in surf_fns {
        assert!(f(&surf).is_err());
    }
    for t in [
        "cad_inspect",
        "project_models",
        "materials_list",
        "machines_manage",
        "posts_manage",
        "advisor_check",
    ] {
        surf.completed_tools.insert(t.into());
    }
    surf.cad_face_count = 6;
    surf.model_count = 1;
    surf.material_count = 13;
    surf.machine_count = 2;
    surf.post_count = 2;
    surf.advisor_ok = true;
    for f in surf_fns {
        assert!(f(&surf).is_ok());
    }

    let mut mprof = McpProfilesLifecycleCapture::default();
    let mprof_fns = [
        verify_mcp_custom_machine_listed,
        verify_mcp_custom_machine_absent,
        verify_mcp_custom_post_listed,
        verify_mcp_custom_post_absent,
        verify_mcp_builtin_machine_edit_refused,
        verify_mcp_builtin_post_edit_refused,
    ];
    for f in mprof_fns {
        assert!(f(&mprof).is_err());
    }
    mprof.machine_listed = true;
    mprof.machine_absent = true;
    mprof.post_listed = true;
    mprof.post_absent = true;
    mprof.builtin_machine_edit_rejected = true;
    mprof.builtin_post_edit_rejected = true;
    for f in mprof_fns {
        assert!(f(&mprof).is_ok());
    }

    let mut msk = McpSketchAuthoringCapture::default();
    let msk_fns = [
        verify_mcp_sketch_circle_moved,
        verify_mcp_sketch_circle_construction,
        verify_mcp_sketch_features_extracted,
        verify_mcp_sketch_circle_removed,
        verify_mcp_parametric_sketch_removed,
    ];
    for f in msk_fns {
        assert!(f(&msk).is_err());
    }
    msk.moved_entity_count = 1;
    msk.construction_toggled = true;
    msk.extracted_feature_count = 1;
    msk.entity_removed = true;
    msk.sketch_removed = true;
    for f in msk_fns {
        assert!(f(&msk).is_ok());
    }
}
