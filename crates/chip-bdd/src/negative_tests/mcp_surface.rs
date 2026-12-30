//! Negative assertion unit tests for Phase 44 Milestone `p44-m1`:
//! proves every new `mcp_full_surface` verifier rejects defective outcomes deterministically
//! with `StepError::Assertion`.

use std::collections::BTreeSet;

use crate::steps::mcp_full_surface::{
    McpDomainToolsCapture, McpGuiBackplotCapture, McpGuiFocusCapture, McpPromptsCapture,
    McpResourcesCapture, McpStdioTransportCapture, McpWorkspaceEscapeCapture,
    REQUIRED_GUIDED_PROMPT_NAMES, REQUIRED_PROJECT_CAD_REACH_TOOLS,
    REQUIRED_RESOURCE_TEMPLATE_URIS, REQUIRED_STATIC_RESOURCE_URIS,
    REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS, verify_domain_tools_capture,
    verify_gui_backplot_capture, verify_gui_focus_and_model_capture, verify_mcp_prompts_capture,
    verify_mcp_resources_capture, verify_path_traversal_refused, verify_stdio_transport_capture,
};

#[test]
fn p44_m1_negative_core_tool_workflows_rejects_missing_tool_or_failed_gate() {
    let mk = |tools: &[&str]| McpDomainToolsCapture {
        completed_tools: tools.iter().map(|s| (*s).to_string()).collect(),
        bundle_unpacked_exists: true,
        verify_gcode_passed: true,
        project_valid: true,
    };
    assert!(
        verify_domain_tools_capture(
            &mk(REQUIRED_PROJECT_CAD_REACH_TOOLS),
            REQUIRED_PROJECT_CAD_REACH_TOOLS,
            false
        )
        .is_ok()
    );
    assert_rejects_mutations!(
        assertion: mk(REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS),
        |c| verify_domain_tools_capture(c, REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS, true),
        [
            |c| { c.completed_tools.remove("bundle_manage"); },
            |c| c.verify_gcode_passed = false,
            |c| c.project_valid = false,
        ]
    );
}

#[test]
fn p44_m1_negative_resources_verifier_rejects_missing_uri_or_bad_template_read() {
    let static_uris: BTreeSet<String> = REQUIRED_STATIC_RESOURCE_URIS
        .iter()
        .map(|s| (*s).into())
        .collect();
    assert_rejects_mutations!(
        assertion: McpResourcesCapture {
            listed_static_uris: static_uris.clone(),
            listed_template_uris: REQUIRED_RESOURCE_TEMPLATE_URIS.iter().map(|s| (*s).into()).collect(),
            read_static_uris: static_uris,
            manifest_parsed_ok: true,
            summary_has_project_name: true,
            material_count: 13,
            machine_count: 4,
            post_count: 4,
            global_tool_count: 10,
            sample_count: 5,
            setup_resource_id_matched: true,
            operation_resource_id_matched: true,
        },
        verify_mcp_resources_capture,
        [
            |c| { c.listed_static_uris.remove("chipcutter://samples"); },
            |c| { c.listed_template_uris.remove("chipcutter://operation/{setup_id}/{op_id}"); },
            |c| c.operation_resource_id_matched = false,
        ]
    );
}

#[test]
fn p44_m1_negative_prompts_verifier_rejects_missing_empty_or_unparameterized_prompt() {
    assert_rejects_mutations!(
        assertion: McpPromptsCapture {
            listed_prompt_names: REQUIRED_GUIDED_PROMPT_NAMES.iter().map(|s| (*s).into()).collect(),
            rendered_prompt_messages: REQUIRED_GUIDED_PROMPT_NAMES
                .iter()
                .map(|s| ((*s).into(), format!("Actionable prompt body for {s}")))
                .collect(),
            parameter_echo_checks_passed: true,
        },
        verify_mcp_prompts_capture,
        [
            |c| { c.listed_prompt_names.remove("two-sided-flip-setup"); },
            |c| c.rendered_prompt_messages[0].1 = "   ".into(),
            |c| c.parameter_echo_checks_passed = false,
        ]
    );
}

#[test]
fn p44_m1_negative_workspace_escape_rejects_accepted_escape_or_mutation() {
    assert_rejects_mutations!(
        assertion_fields: McpWorkspaceEscapeCapture {
            traversal_path_refused: true,
            sibling_escape_path_refused: true,
            project_unmodified: true,
        },
        verify_path_traversal_refused,
        [
            traversal_path_refused = false,
            sibling_escape_path_refused = false,
            project_unmodified = false,
        ]
    );
}

#[test]
fn p44_m1_negative_stdio_transport_rejects_failed_init_or_mismatched_project_name() {
    assert_rejects_mutations!(
        assertion_fields: McpStdioTransportCapture {
            initialize_ok: true,
            tools_count: 41,
            resources_count: 7,
            prompts_count: 4,
            project_info_name: "Demo Block".into(),
            summary_resource_name: "Demo Block".into(),
            expected_project_name: "Demo Block".into(),
        },
        verify_stdio_transport_capture,
        [initialize_ok = false, summary_resource_name = "Different Project".into()]
    );
}

#[test]
fn p44_m1_negative_gui_focus_and_backplot_reject_stale_focus_or_project_mutation() {
    assert_rejects_mutations!(
        assertion_fields: McpGuiFocusCapture {
            focus_item_ok: true,
            select_model_ok: true,
            focus_setup_part_ok: true,
            target_model_id: "gui_focus_part".into(),
            reported_model_id: "gui_focus_part".into(),
            gizmo_enabled: true,
        },
        verify_gui_focus_and_model_capture,
        [select_model_ok = false, gizmo_enabled = false]
    );
    assert_rejects_mutations!(
        assertion_fields: McpGuiBackplotCapture {
            in_backplot_mode: true,
            report_passed: true,
            removed_volume_mm3: 120.0,
            project_unmutated: true,
        },
        verify_gui_backplot_capture,
        [in_backplot_mode = false, project_unmutated = false]
    );
}
