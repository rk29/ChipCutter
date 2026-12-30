//! Negative assertion unit tests for Phase 45 Milestone `p45-m5`:
//! CLI human-output, negative error-exit, custom fixture, and MCP HTTP session/error verifiers.

use std::collections::BTreeMap;

use super::assert_step_param_hygiene;
use crate::{
    steps::{
        cli_human_errors::{
            CliCustomFixtureLifecycleCapture, CliErrorExitRecord, CliErrorExitsCapture,
            CliHumanCatalogCapture, CliHumanInspectCapture, CliHumanOutputRecord,
            CliHumanPipelineCapture, verify_cli_custom_fixture_lifecycle_capture,
            verify_cli_error_exits_capture, verify_cli_human_catalog_capture,
            verify_cli_human_inspect_capture, verify_cli_human_pipeline_capture,
        },
        mcp_http_sessions::{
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
    template::StepParam,
};

fn ok_rec(label: &str, stdout: &str) -> CliHumanOutputRecord {
    CliHumanOutputRecord {
        command_label: label.into(),
        exit_code: 0,
        stdout: stdout.into(),
        stderr: String::new(),
    }
}

#[test]
fn p45_m5_new_step_param_enums_validate_kebab_case_and_reject_invalid_tokens() {
    fn check<E: StepParam>(expected_len: usize) {
        assert_eq!(E::VARIANTS.len(), expected_len);
        assert!(
            E::VARIANTS.len() <= 8,
            "{} must stay <= 8 variants",
            E::TYPE_NAME
        );
        assert_step_param_hygiene::<E>();
    }
    check::<CliHumanInspectCmd>(5);
    check::<CliHumanCatalogCmd>(5);
    check::<CliHumanPipelineCmd>(5);
    check::<CliErrorCase>(6);
    check::<McpHttpRejectCase>(5);
    check::<McpExecutorErrorCase>(4);
}

#[test]
fn p45_m5_negative_cli_human_outputs_reject_json_blobs_empty_stdout_and_missing_fields() {
    let inspect = CliHumanInspectCapture {
        outputs: BTreeMap::from([
            (
                CliHumanInspectCmd::Inspect,
                ok_rec("inspect", "=== ChipCutter STEP Inspection ===\nFaces: 12\n"),
            ),
            (
                CliHumanInspectCmd::SetupInspect,
                ok_rec("setup inspect", "Setup setup_1 (G54)\n"),
            ),
            (
                CliHumanInspectCmd::OpInspect,
                ok_rec("op inspect", "Operation op_1 (Facing)\n"),
            ),
            (
                CliHumanInspectCmd::Measure,
                ok_rec(
                    "measure",
                    "=== ChipCutter Exact Measurement ===\nLogical Coaxial Holes (2)\n",
                ),
            ),
            (
                CliHumanInspectCmd::Validate,
                ok_rec("validate", "Validation PASSED (0 errors)\n"),
            ),
        ]),
        expected_setup_id: "setup_1".into(),
        expected_op_id: "op_1".into(),
    };
    assert_rejects_mutations!(
        assertion: inspect,
        verify_cli_human_inspect_capture,
        ["json blob" => |c| { if let Some(r) = c.outputs.get_mut(&CliHumanInspectCmd::Inspect) { r.stdout = r#"{"faces": 12}"#.into(); } }]
    );

    let catalog = CliHumanCatalogCapture {
        outputs: BTreeMap::from([
            (
                CliHumanCatalogCmd::Tools,
                ok_rec("tools list", "T1 6.0 mm Flat Endmill\n"),
            ),
            (
                CliHumanCatalogCmd::Machines,
                ok_rec("machines list", "generic\ncarvera-air\nmilo-1.5\n"),
            ),
            (
                CliHumanCatalogCmd::Posts,
                ok_rec("posts list", "grbl\nlinuxcnc\n"),
            ),
            (
                CliHumanCatalogCmd::Materials,
                ok_rec("tools materials", "aluminum-6061-t6  Aluminum 6061-T6\n"),
            ),
            (
                CliHumanCatalogCmd::Samples,
                ok_rec(
                    "samples list",
                    "--tutorial 01-facing\nWrote sample STEP asset to catalog_sample.step\n",
                ),
            ),
        ]),
    };
    assert_rejects_mutations!(
        assertion: catalog,
        verify_cli_human_catalog_capture,
        ["empty stdout" => |c| { if let Some(r) = c.outputs.get_mut(&CliHumanCatalogCmd::Posts) { r.stdout = "   \n".into(); } }]
    );

    let pipeline = CliHumanPipelineCapture {
        outputs: BTreeMap::from([
            (
                CliHumanPipelineCmd::Generate,
                ok_rec("generate", "Generated 1 operation(s) OK\n"),
            ),
            (
                CliHumanPipelineCmd::Sim,
                ok_rec(
                    "simulate",
                    "Stock simulation PASSED (removed 1200.0 mm^3)\n",
                ),
            ),
            (
                CliHumanPipelineCmd::Advisor,
                ok_rec("advisor check", "Machinability Advisor: 0 findings\n"),
            ),
            (
                CliHumanPipelineCmd::VerifyGcode,
                ok_rec("verify-gcode", "G-code Backplot PASSED\n"),
            ),
            (
                CliHumanPipelineCmd::Post,
                ok_rec("build", "Wrote G-code output to gcode_out/setup_1.nc\n"),
            ),
        ]),
    };
    assert_rejects_mutations!(
        assertion: pipeline,
        verify_cli_human_pipeline_capture,
        [
            "non-zero exit" => |c| { if let Some(r) = c.outputs.get_mut(&CliHumanPipelineCmd::Sim) { r.exit_code = 1; } },
            "missing post entry" => |c| { c.outputs.remove(&CliHumanPipelineCmd::Post); },
        ]
    );
}

#[test]
fn p45_m5_negative_cli_error_exits_and_custom_fixture_reject_defective_state() {
    let errors = CliErrorExitsCapture {
        records: [
            (CliErrorCase::MissingProjectFile, "error: no such file"),
            (CliErrorCase::UnknownSetupId, "error: setup not found"),
            (
                CliErrorCase::UnknownOperationId,
                "error: operation not found",
            ),
            (CliErrorCase::UnknownToolId, "error: tool not found"),
            (CliErrorCase::UnknownMachineId, "error: machine not found"),
            (CliErrorCase::UnknownPostId, "error: post not found"),
        ]
        .into_iter()
        .map(|(case, msg)| {
            (
                case,
                CliErrorExitRecord {
                    command_label: case.as_str().into(),
                    exit_code: 1,
                    stdout: String::new(),
                    stderr: msg.into(),
                },
            )
        })
        .collect(),
    };
    assert_rejects_mutations!(
        assertion: errors,
        verify_cli_error_exits_capture,
        [
            "zero exit" => |c| { if let Some(r) = c.records.get_mut(&CliErrorCase::UnknownSetupId) { r.exit_code = 0; } },
            "empty stderr" => |c| { if let Some(r) = c.records.get_mut(&CliErrorCase::UnknownPostId) { r.stderr.clear(); } },
        ]
    );

    assert_rejects_mutations!(
        assertion_fields: CliCustomFixtureLifecycleCapture {
            added_fixture_id: "fix_custom_1".into(),
            add_exit_zero: true,
            add_stdout_human: "Attached fixture fix_custom_1\n".into(),
            persisted_after_add: true,
            listed_in_human_output: true,
            remove_exit_zero: true,
            remove_stdout_human: "Removed fixture fix_custom_1\n".into(),
            cleared_after_remove: true,
        },
        verify_cli_custom_fixture_lifecycle_capture,
        [
            add_exit_zero = false,
            add_stdout_human = "{\"ok\":true}".into(),
            persisted_after_add = false,
            listed_in_human_output = false,
            remove_exit_zero = false,
            cleared_after_remove = false,
        ]
    );
}

#[test]
fn p45_m5_negative_mcp_http_sessions_expiry_and_chunked_verifiers() {
    let base_multi = McpHttpMultiSessionCapture {
        connected_session_ids: vec!["chipmcp-aaa111".into(), "chipmcp-bbb222".into()],
        expected_client_names: vec!["Shop-Planner".into(), "Mill-Assistant".into()],
        active_count_while_connected: 2,
        tracked_while_connected: vec![
            McpTrackedClientSummary {
                session_id: "chipmcp-aaa111".into(),
                client_name: "Shop-Planner".into(),
                client_version: Some("1.4.0".into()),
                display_name: "Shop-Planner 1.4.0".into(),
                request_count: 2,
                tool_call_count: 1,
            },
            McpTrackedClientSummary {
                session_id: "chipmcp-bbb222".into(),
                client_name: "Mill-Assistant".into(),
                client_version: None,
                display_name: "Mill-Assistant".into(),
                request_count: 2,
                tool_call_count: 1,
            },
        ],
        disconnected_session_id: "chipmcp-bbb222".into(),
        delete_http_status: 204,
        active_count_after_delete: 1,
        remaining_session_ids: vec!["chipmcp-aaa111".into()],
        session_change_callbacks: 3,
    };
    assert_rejects_mutations!(assertion: base_multi, verify_mcp_http_multi_session_identities, [|c| { c.tracked_while_connected.pop(); }]);
    assert_rejects_mutations!(assertion: base_multi, verify_mcp_http_disconnect_teardown, [|c| c.remaining_session_ids.push("chipmcp-bbb222".into())]);

    assert_rejects_mutations!(
        assertion_fields: McpHttpIdleExpiryCapture {
            session_id: "chipmcp-idle111".into(),
            original_client_name: "Shop-Inspector".into(),
            original_client_version: Some("2.1.0".into()),
            active_count_before_expiry: 1,
            active_count_after_expiry: 0,
            expiry_callback_fired: true,
            followup_http_status: 200,
            followup_returned_session_id: "chipmcp-idle111".into(),
            active_count_after_followup: 1,
            revived_client_name: "Shop-Inspector".into(),
            revived_client_version: Some("2.1.0".into()),
        },
        verify_mcp_http_idle_expiry_capture,
        [active_count_after_expiry = 1, revived_client_name = "MCP Agent".into()]
    );

    assert_rejects_mutations!(
        assertion_fields: McpHttpChunkedPingCapture {
            chunked_http_status: 200,
            chunked_response_has_result: true,
            chunked_project_name_matched: true,
            health_http_status: 200,
            health_status_ok: true,
            ping_http_status: 200,
            ping_has_result: true,
            stateless_ping_count: 1,
            init_http_status: 200,
            init_minted_session_id: "chipmcp-chunk123".into(),
            initialized_notif_http_status: 202,
        },
        verify_mcp_http_chunked_ping_capture,
        [chunked_project_name_matched = false, initialized_notif_http_status = 200]
    );
}

#[test]
fn p45_m5_negative_mcp_http_rejections_and_executor_errors_verifiers() {
    let rej_base = McpHttpRejectionsCapture {
        probes: BTreeMap::from([
            (
                McpHttpRejectCase::MalformedPayload,
                McpHttpRejectRecord {
                    http_status: 200,
                    jsonrpc_error_code: Some(-32700),
                    error_message: "JSON parse error".into(),
                },
            ),
            (
                McpHttpRejectCase::UnknownMethod,
                McpHttpRejectRecord {
                    http_status: 200,
                    jsonrpc_error_code: Some(-32601),
                    error_message: "method not found".into(),
                },
            ),
            (
                McpHttpRejectCase::InvalidSessionToken,
                McpHttpRejectRecord {
                    http_status: 401,
                    jsonrpc_error_code: None,
                    error_message: "unauthorized".into(),
                },
            ),
            (
                McpHttpRejectCase::DisallowedBrowserOrigin,
                McpHttpRejectRecord {
                    http_status: 403,
                    jsonrpc_error_code: None,
                    error_message: "rejected cross-origin Origin".into(),
                },
            ),
            (
                McpHttpRejectCase::NonLocalHostHeader,
                McpHttpRejectRecord {
                    http_status: 403,
                    jsonrpc_error_code: None,
                    error_message: "rejected non-loopback Host".into(),
                },
            ),
        ]),
        project_manifest_unchanged: true,
    };
    assert_rejects_mutations!(assertion_fields: rej_base, verify_mcp_http_rejections_capture, [project_manifest_unchanged = false]);
    for case in McpHttpRejectCase::ALL {
        let mut bad = rej_base.clone();
        if let Some(rec) = bad.probes.get_mut(&case) {
            rec.http_status = 200;
            rec.jsonrpc_error_code = None;
        }
        assert_step_assertion_err!(verify_mcp_http_rejections_capture(&bad), case.as_str());
    }

    let exec_base = McpExecutorErrorsCapture {
        records: McpExecutorErrorCase::ALL
            .into_iter()
            .map(|case| {
                (
                    case,
                    McpExecutorErrorRecord {
                        rejected_count: 2,
                        total_probes: 2,
                        error_messages: vec![
                            "structured error 1".into(),
                            "structured error 2".into(),
                        ],
                        state_unchanged: true,
                    },
                )
            })
            .collect(),
    };
    assert!(verify_mcp_executor_errors_capture(&exec_base).is_ok());
    for case in McpExecutorErrorCase::ALL {
        let mut bad = exec_base.clone();
        if let Some(rec) = bad.records.get_mut(&case) {
            rec.rejected_count = 0;
        }
        assert_step_assertion_err!(verify_mcp_executor_errors_capture(&bad), case.as_str());
    }
    assert_rejects_mutations!(
        assertion: exec_base,
        verify_mcp_executor_errors_capture,
        ["mutated state" => |c| { if let Some(r) = c.records.get_mut(&McpExecutorErrorCase::UnknownResource) { r.state_unchanged = false; } }]
    );
}
