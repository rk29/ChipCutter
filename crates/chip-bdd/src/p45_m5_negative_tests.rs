//! Rule 4 negative assertion unit tests for Phase 45 Milestone `p45-m5`:
//! - Verifies all 6 cohesive `StepParam` enums obey strict `kebab-case` and reject invalid tokens.
//! - Proves every new CLI human-output, negative error-exit, and custom fixture `Then` verifier
//!   rejects JSON blobs, empty stdout, zero exit codes, generic stderr, or unpersisted fixtures.
//! - Proves every new MCP HTTP session-lifecycle, idle-expiry, chunked/ping, HTTP security
//!   rejection, and structured executor negative-error `Then` verifier fails deterministically on
//!   defective or inverted state.

use std::collections::BTreeMap;

use crate::{
    registry::StepError,
    steps::{
        cli_human_errors_p45::{
            CliCustomFixtureLifecycleCapture, CliErrorExitRecord, CliErrorExitsCapture,
            CliHumanCatalogCapture, CliHumanInspectCapture, CliHumanOutputRecord,
            CliHumanPipelineCapture, verify_cli_custom_fixture_lifecycle_capture,
            verify_cli_error_exits_capture, verify_cli_human_catalog_capture,
            verify_cli_human_inspect_capture, verify_cli_human_pipeline_capture,
        },
        mcp_http_sessions_p45::{
            McpExecutorErrorRecord, McpExecutorErrorsCapture, McpHttpChunkedPingCapture,
            McpHttpIdleExpiryCapture, McpHttpMultiSessionCapture, McpHttpRejectRecord,
            McpHttpRejectionsCapture, McpTrackedClientSummary, verify_mcp_executor_errors_capture,
            verify_mcp_http_chunked_ping_capture, verify_mcp_http_disconnect_teardown,
            verify_mcp_http_idle_expiry_capture, verify_mcp_http_multi_session_identities,
            verify_mcp_http_rejections_capture,
        },
        params::{
            CliErrorCase, CliHumanCatalogCmd, CliHumanInspectCmd, CliHumanPipelineCmd,
            McpExecutorErrorCase, McpHttpRejectCase,
        },
    },
    template::{StepParam, is_valid_kebab_case},
};

fn ok_human_record(label: &str, stdout: &str) -> CliHumanOutputRecord {
    CliHumanOutputRecord {
        command_label: label.to_string(),
        exit_code: 0,
        stdout: stdout.to_string(),
        stderr: String::new(),
    }
}

fn baseline_inspect() -> CliHumanInspectCapture {
    let mut outputs = BTreeMap::new();
    outputs.insert(
        CliHumanInspectCmd::Inspect,
        ok_human_record("inspect", "=== ChipCutter STEP Inspection ===\nFaces: 12\n"),
    );
    outputs.insert(
        CliHumanInspectCmd::SetupInspect,
        ok_human_record("setup inspect", "Setup setup_1 (G54)\n"),
    );
    outputs.insert(
        CliHumanInspectCmd::OpInspect,
        ok_human_record("op inspect", "Operation op_1 (Facing)\n"),
    );
    outputs.insert(
        CliHumanInspectCmd::Measure,
        ok_human_record(
            "measure",
            "=== ChipCutter Exact Measurement ===\nLogical Coaxial Holes (2)\n",
        ),
    );
    outputs.insert(
        CliHumanInspectCmd::Validate,
        ok_human_record("validate", "Validation PASSED (0 errors)\n"),
    );
    CliHumanInspectCapture {
        outputs,
        expected_setup_id: "setup_1".to_string(),
        expected_op_id: "op_1".to_string(),
    }
}

fn baseline_catalog() -> CliHumanCatalogCapture {
    let mut outputs = BTreeMap::new();
    outputs.insert(
        CliHumanCatalogCmd::Tools,
        ok_human_record("tools list", "T1 6.0 mm Flat Endmill\n"),
    );
    outputs.insert(
        CliHumanCatalogCmd::Machines,
        ok_human_record("machines list", "generic\ncarvera-air\nmilo-1.5\n"),
    );
    outputs.insert(
        CliHumanCatalogCmd::Posts,
        ok_human_record("posts list", "grbl\nlinuxcnc\n"),
    );
    outputs.insert(
        CliHumanCatalogCmd::Materials,
        ok_human_record("tools materials", "aluminum-6061-t6  Aluminum 6061-T6\n"),
    );
    outputs.insert(
        CliHumanCatalogCmd::Samples,
        ok_human_record(
            "samples list",
            "--tutorial 01-facing\nWrote sample STEP asset to catalog_sample.step\n",
        ),
    );
    CliHumanCatalogCapture { outputs }
}

fn baseline_pipeline() -> CliHumanPipelineCapture {
    let mut outputs = BTreeMap::new();
    outputs.insert(
        CliHumanPipelineCmd::Generate,
        ok_human_record("generate", "Generated 1 operation(s) OK\n"),
    );
    outputs.insert(
        CliHumanPipelineCmd::Sim,
        ok_human_record(
            "simulate",
            "Stock simulation PASSED (removed 1200.0 mm^3)\n",
        ),
    );
    outputs.insert(
        CliHumanPipelineCmd::Advisor,
        ok_human_record("advisor check", "Machinability Advisor: 0 findings\n"),
    );
    outputs.insert(
        CliHumanPipelineCmd::VerifyGcode,
        ok_human_record("verify-gcode", "G-code Backplot PASSED\n"),
    );
    outputs.insert(
        CliHumanPipelineCmd::Post,
        ok_human_record("build", "Wrote G-code output to gcode_out/setup_1.nc\n"),
    );
    CliHumanPipelineCapture { outputs }
}

fn baseline_error_exits() -> CliErrorExitsCapture {
    let mut records = BTreeMap::new();
    for (case, msg) in [
        (CliErrorCase::MissingProjectFile, "error: no such file"),
        (CliErrorCase::UnknownSetupId, "error: setup not found"),
        (
            CliErrorCase::UnknownOperationId,
            "error: operation not found",
        ),
        (CliErrorCase::UnknownToolId, "error: tool not found"),
        (CliErrorCase::UnknownMachineId, "error: machine not found"),
        (CliErrorCase::UnknownPostId, "error: post not found"),
    ] {
        records.insert(
            case,
            CliErrorExitRecord {
                command_label: case.as_str().to_string(),
                exit_code: 1,
                stdout: String::new(),
                stderr: msg.to_string(),
            },
        );
    }
    CliErrorExitsCapture { records }
}

fn baseline_fixture_lifecycle() -> CliCustomFixtureLifecycleCapture {
    CliCustomFixtureLifecycleCapture {
        added_fixture_id: "fix_custom_1".to_string(),
        add_exit_zero: true,
        add_stdout_human: "Attached fixture fix_custom_1\n".to_string(),
        persisted_after_add: true,
        listed_in_human_output: true,
        remove_exit_zero: true,
        remove_stdout_human: "Removed fixture fix_custom_1\n".to_string(),
        cleared_after_remove: true,
    }
}

fn baseline_multi_session() -> McpHttpMultiSessionCapture {
    McpHttpMultiSessionCapture {
        connected_session_ids: vec!["chipmcp-aaa111".to_string(), "chipmcp-bbb222".to_string()],
        expected_client_names: vec!["Shop-Planner".to_string(), "Mill-Assistant".to_string()],
        active_count_while_connected: 2,
        tracked_while_connected: vec![
            McpTrackedClientSummary {
                session_id: "chipmcp-aaa111".to_string(),
                client_name: "Shop-Planner".to_string(),
                client_version: Some("1.4.0".to_string()),
                display_name: "Shop-Planner 1.4.0".to_string(),
                request_count: 2,
                tool_call_count: 1,
            },
            McpTrackedClientSummary {
                session_id: "chipmcp-bbb222".to_string(),
                client_name: "Mill-Assistant".to_string(),
                client_version: None,
                display_name: "Mill-Assistant".to_string(),
                request_count: 2,
                tool_call_count: 1,
            },
        ],
        disconnected_session_id: "chipmcp-bbb222".to_string(),
        delete_http_status: 204,
        active_count_after_delete: 1,
        remaining_session_ids: vec!["chipmcp-aaa111".to_string()],
        session_change_callbacks: 3,
    }
}

fn baseline_idle_expiry() -> McpHttpIdleExpiryCapture {
    McpHttpIdleExpiryCapture {
        session_id: "chipmcp-idle111".to_string(),
        original_client_name: "Shop-Inspector".to_string(),
        original_client_version: Some("2.1.0".to_string()),
        active_count_before_expiry: 1,
        active_count_after_expiry: 0,
        expiry_callback_fired: true,
        followup_http_status: 200,
        followup_returned_session_id: "chipmcp-idle111".to_string(),
        active_count_after_followup: 1,
        revived_client_name: "Shop-Inspector".to_string(),
        revived_client_version: Some("2.1.0".to_string()),
    }
}

fn baseline_chunked_ping() -> McpHttpChunkedPingCapture {
    McpHttpChunkedPingCapture {
        chunked_http_status: 200,
        chunked_response_has_result: true,
        chunked_project_name_matched: true,
        health_http_status: 200,
        health_status_ok: true,
        ping_http_status: 200,
        ping_has_result: true,
        stateless_ping_count: 1,
        init_http_status: 200,
        init_minted_session_id: "chipmcp-chunk123".to_string(),
        initialized_notif_http_status: 202,
    }
}

fn baseline_http_rejections() -> McpHttpRejectionsCapture {
    let mut probes = BTreeMap::new();
    probes.insert(
        McpHttpRejectCase::MalformedPayload,
        McpHttpRejectRecord {
            http_status: 200,
            jsonrpc_error_code: Some(-32700),
            error_message: "JSON parse error".to_string(),
        },
    );
    probes.insert(
        McpHttpRejectCase::UnknownMethod,
        McpHttpRejectRecord {
            http_status: 200,
            jsonrpc_error_code: Some(-32601),
            error_message: "method not found".to_string(),
        },
    );
    probes.insert(
        McpHttpRejectCase::InvalidSessionToken,
        McpHttpRejectRecord {
            http_status: 401,
            jsonrpc_error_code: None,
            error_message: "unauthorized".to_string(),
        },
    );
    probes.insert(
        McpHttpRejectCase::DisallowedBrowserOrigin,
        McpHttpRejectRecord {
            http_status: 403,
            jsonrpc_error_code: None,
            error_message: "rejected cross-origin Origin".to_string(),
        },
    );
    probes.insert(
        McpHttpRejectCase::NonLocalHostHeader,
        McpHttpRejectRecord {
            http_status: 403,
            jsonrpc_error_code: None,
            error_message: "rejected non-loopback Host".to_string(),
        },
    );
    McpHttpRejectionsCapture {
        probes,
        project_manifest_unchanged: true,
    }
}

fn baseline_executor_errors() -> McpExecutorErrorsCapture {
    let mut records = BTreeMap::new();
    for case in McpExecutorErrorCase::ALL {
        records.insert(
            case,
            McpExecutorErrorRecord {
                rejected_count: 2,
                total_probes: 2,
                error_messages: vec![
                    "structured error 1".to_string(),
                    "structured error 2".to_string(),
                ],
                state_unchanged: true,
            },
        );
    }
    McpExecutorErrorsCapture { records }
}

#[test]
fn p45_m5_new_step_param_enums_validate_kebab_case_and_reject_invalid_tokens() {
    fn assert_enum<E: StepParam>(expected_len: usize) {
        assert_eq!(E::VARIANTS.len(), expected_len);
        assert!(
            E::VARIANTS.len() <= 8,
            "new enum {} must stay <= 8 variants",
            E::TYPE_NAME
        );
        for &tok in E::VARIANTS {
            assert!(
                is_valid_kebab_case(tok),
                "bad token {tok} on {}",
                E::TYPE_NAME
            );
            assert!(
                E::parse(tok).is_some(),
                "failed to parse {tok} on {}",
                E::TYPE_NAME
            );
        }
        for bad in ["", "UNKNOWN", "bad_snake_case", "not-a-variant"] {
            assert!(
                E::parse(bad).is_none(),
                "{} must reject '{bad}'",
                E::TYPE_NAME
            );
        }
    }

    assert_enum::<CliHumanInspectCmd>(5);
    assert_enum::<CliHumanCatalogCmd>(5);
    assert_enum::<CliHumanPipelineCmd>(5);
    assert_enum::<CliErrorCase>(6);
    assert_enum::<McpHttpRejectCase>(5);
    assert_enum::<McpExecutorErrorCase>(5);
}

#[test]
fn p45_m5_negative_cli_human_outputs_reject_json_blobs_empty_stdout_and_missing_fields() {
    assert!(verify_cli_human_inspect_capture(&baseline_inspect()).is_ok());
    assert!(verify_cli_human_catalog_capture(&baseline_catalog()).is_ok());
    assert!(verify_cli_human_pipeline_capture(&baseline_pipeline()).is_ok());

    // Reject JSON blob when human output is required.
    let mut json_inspect = baseline_inspect();
    if let Some(r) = json_inspect.outputs.get_mut(&CliHumanInspectCmd::Inspect) {
        r.stdout = r#"{"faces": 12}"#.to_string();
    }
    assert!(matches!(
        verify_cli_human_inspect_capture(&json_inspect),
        Err(StepError::Assertion(_))
    ));

    // Reject empty stdout.
    let mut empty_cat = baseline_catalog();
    if let Some(r) = empty_cat.outputs.get_mut(&CliHumanCatalogCmd::Posts) {
        r.stdout = "   \n".to_string();
    }
    assert!(matches!(
        verify_cli_human_catalog_capture(&empty_cat),
        Err(StepError::Assertion(_))
    ));

    // Reject non-zero exit code.
    let mut bad_exit = baseline_pipeline();
    if let Some(r) = bad_exit.outputs.get_mut(&CliHumanPipelineCmd::Sim) {
        r.exit_code = 1;
    }
    assert!(matches!(
        verify_cli_human_pipeline_capture(&bad_exit),
        Err(StepError::Assertion(_))
    ));

    // Reject missing command entry.
    let mut missing_cmd = baseline_pipeline();
    missing_cmd.outputs.remove(&CliHumanPipelineCmd::Post);
    assert!(matches!(
        verify_cli_human_pipeline_capture(&missing_cmd),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p45_m5_negative_cli_error_exits_and_custom_fixture_reject_defective_state() {
    assert!(verify_cli_error_exits_capture(&baseline_error_exits()).is_ok());
    assert!(verify_cli_custom_fixture_lifecycle_capture(&baseline_fixture_lifecycle()).is_ok());

    let mut zero_exit = baseline_error_exits();
    if let Some(r) = zero_exit.records.get_mut(&CliErrorCase::UnknownSetupId) {
        r.exit_code = 0;
    }
    assert!(matches!(
        verify_cli_error_exits_capture(&zero_exit),
        Err(StepError::Assertion(_))
    ));

    let mut empty_err = baseline_error_exits();
    if let Some(r) = empty_err.records.get_mut(&CliErrorCase::UnknownPostId) {
        r.stderr.clear();
    }
    assert!(matches!(
        verify_cli_error_exits_capture(&empty_err),
        Err(StepError::Assertion(_))
    ));

    let fixture_cases: &[fn(&mut CliCustomFixtureLifecycleCapture)] = &[
        |c| c.add_exit_zero = false,
        |c| c.add_stdout_human = "{\"ok\":true}".to_string(),
        |c| c.persisted_after_add = false,
        |c| c.listed_in_human_output = false,
        |c| c.remove_exit_zero = false,
        |c| c.cleared_after_remove = false,
    ];
    for mutate in fixture_cases {
        let mut bad = baseline_fixture_lifecycle();
        mutate(&mut bad);
        assert!(matches!(
            verify_cli_custom_fixture_lifecycle_capture(&bad),
            Err(StepError::Assertion(_))
        ));
    }
}

#[test]
fn p45_m5_negative_mcp_http_sessions_expiry_and_chunked_verifiers() {
    let base_multi = baseline_multi_session();
    assert!(verify_mcp_http_multi_session_identities(&base_multi).is_ok());
    assert!(verify_mcp_http_disconnect_teardown(&base_multi).is_ok());

    let mut missing_ua = base_multi.clone();
    missing_ua.tracked_while_connected.pop();
    assert!(matches!(
        verify_mcp_http_multi_session_identities(&missing_ua),
        Err(StepError::Assertion(_))
    ));

    let mut unremoved = base_multi;
    unremoved
        .remaining_session_ids
        .push("chipmcp-bbb222".to_string());
    assert!(matches!(
        verify_mcp_http_disconnect_teardown(&unremoved),
        Err(StepError::Assertion(_))
    ));

    let base_exp = baseline_idle_expiry();
    assert!(verify_mcp_http_idle_expiry_capture(&base_exp).is_ok());
    let mut leaked_active = base_exp.clone();
    leaked_active.active_count_after_expiry = 1;
    assert!(matches!(
        verify_mcp_http_idle_expiry_capture(&leaked_active),
        Err(StepError::Assertion(_))
    ));
    let mut lost_identity = base_exp;
    lost_identity.revived_client_name = "MCP Agent".to_string();
    assert!(matches!(
        verify_mcp_http_idle_expiry_capture(&lost_identity),
        Err(StepError::Assertion(_))
    ));

    let base_chunk = baseline_chunked_ping();
    assert!(verify_mcp_http_chunked_ping_capture(&base_chunk).is_ok());
    let mut bad_chunk = base_chunk.clone();
    bad_chunk.chunked_project_name_matched = false;
    assert!(matches!(
        verify_mcp_http_chunked_ping_capture(&bad_chunk),
        Err(StepError::Assertion(_))
    ));
    let mut bad_notif = base_chunk;
    bad_notif.initialized_notif_http_status = 200;
    assert!(matches!(
        verify_mcp_http_chunked_ping_capture(&bad_notif),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p45_m5_negative_mcp_http_rejections_and_executor_errors_verifiers() {
    assert!(verify_mcp_http_rejections_capture(&baseline_http_rejections()).is_ok());
    assert!(verify_mcp_executor_errors_capture(&baseline_executor_errors()).is_ok());

    // Reject HTTP 200 without JSON-RPC error on every rejection case.
    for case in McpHttpRejectCase::ALL {
        let mut bad = baseline_http_rejections();
        if let Some(rec) = bad.probes.get_mut(&case) {
            rec.http_status = 200;
            rec.jsonrpc_error_code = None;
        }
        assert!(
            matches!(
                verify_mcp_http_rejections_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected rejection verifier failure when '{}' returned 200 OK",
            case.as_str()
        );
    }

    let mut mutated_manifest = baseline_http_rejections();
    mutated_manifest.project_manifest_unchanged = false;
    assert!(matches!(
        verify_mcp_http_rejections_capture(&mutated_manifest),
        Err(StepError::Assertion(_))
    ));

    for case in McpExecutorErrorCase::ALL {
        let mut bad = baseline_executor_errors();
        if let Some(rec) = bad.records.get_mut(&case) {
            rec.rejected_count = 0;
        }
        assert!(
            matches!(
                verify_mcp_executor_errors_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected executor error verifier failure when '{}' accepted invalid call",
            case.as_str()
        );
    }

    let mut mutated_ro = baseline_executor_errors();
    if let Some(rec) = mutated_ro
        .records
        .get_mut(&McpExecutorErrorCase::ReadOnlyWriteAttempt)
    {
        rec.state_unchanged = false;
    }
    assert!(matches!(
        verify_mcp_executor_errors_capture(&mutated_ro),
        Err(StepError::Assertion(_))
    ));
}
