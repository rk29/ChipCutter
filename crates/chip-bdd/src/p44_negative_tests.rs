//! Rule 4 negative assertion unit tests for Phase 44 Milestone `p44-m1`:
//! proves every new `mcp_full_surface` verifier rejects defective outcomes deterministically
//! with `StepError::Assertion`.

use std::collections::BTreeSet;

use crate::{
    registry::StepError,
    steps::mcp_full_surface::{
        McpDomainToolsCapture, McpGuiBackplotCapture, McpGuiFocusCapture, McpPromptsCapture,
        McpReadOnlySecurityCapture, McpResourcesCapture, McpStdioTransportCapture,
        REQUIRED_GUIDED_PROMPT_NAMES, REQUIRED_PROJECT_CAD_REACH_TOOLS,
        REQUIRED_RESOURCE_TEMPLATE_URIS, REQUIRED_STATIC_RESOURCE_URIS,
        REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS, verify_domain_tools_capture,
        verify_gui_backplot_capture, verify_gui_focus_and_model_capture,
        verify_mcp_prompts_capture, verify_mcp_resources_capture, verify_readonly_security_capture,
        verify_stdio_transport_capture,
    },
};

fn baseline_domain_tools(tools: &[&str]) -> McpDomainToolsCapture {
    McpDomainToolsCapture {
        completed_tools: tools.iter().map(|s| (*s).to_string()).collect(),
        bundle_unpacked_exists: true,
        verify_gcode_passed: true,
        project_valid: true,
    }
}

fn baseline_resources() -> McpResourcesCapture {
    let static_uris: BTreeSet<String> = REQUIRED_STATIC_RESOURCE_URIS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    McpResourcesCapture {
        listed_static_uris: static_uris.clone(),
        listed_template_uris: REQUIRED_RESOURCE_TEMPLATE_URIS
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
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
    }
}

fn baseline_prompts() -> McpPromptsCapture {
    McpPromptsCapture {
        listed_prompt_names: REQUIRED_GUIDED_PROMPT_NAMES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
        rendered_prompt_messages: REQUIRED_GUIDED_PROMPT_NAMES
            .iter()
            .map(|s| ((*s).to_string(), format!("Actionable prompt body for {s}")))
            .collect(),
        parameter_echo_checks_passed: true,
    }
}

fn baseline_readonly_security() -> McpReadOnlySecurityCapture {
    McpReadOnlySecurityCapture {
        mutating_calls_refused: true,
        refused_with_write_guidance: true,
        traversal_path_refused: true,
        sibling_escape_path_refused: true,
        project_unmodified: true,
    }
}

fn baseline_stdio_transport() -> McpStdioTransportCapture {
    McpStdioTransportCapture {
        initialize_ok: true,
        tools_count: 41,
        resources_count: 7,
        prompts_count: 4,
        project_info_name: "Demo Block".to_string(),
        summary_resource_name: "Demo Block".to_string(),
        expected_project_name: "Demo Block".to_string(),
    }
}

fn baseline_gui_focus() -> McpGuiFocusCapture {
    McpGuiFocusCapture {
        focus_item_ok: true,
        select_model_ok: true,
        focus_setup_part_ok: true,
        target_model_id: "gui_focus_part".to_string(),
        reported_model_id: "gui_focus_part".to_string(),
        gizmo_enabled: true,
    }
}

fn baseline_gui_backplot() -> McpGuiBackplotCapture {
    McpGuiBackplotCapture {
        in_backplot_mode: true,
        report_passed: true,
        removed_volume_mm3: 120.0,
        project_unmutated: true,
    }
}

#[test]
fn p44_m1_negative_core_tool_workflows_rejects_missing_tool_or_failed_gate() {
    let base_ops = baseline_domain_tools(REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS);
    assert!(
        verify_domain_tools_capture(&base_ops, REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS, true)
            .is_ok()
    );
    let base_proj = baseline_domain_tools(REQUIRED_PROJECT_CAD_REACH_TOOLS);
    assert!(
        verify_domain_tools_capture(&base_proj, REQUIRED_PROJECT_CAD_REACH_TOOLS, false).is_ok()
    );

    let mut missing_bundle = base_ops.clone();
    missing_bundle.completed_tools.remove("bundle_manage");
    assert!(matches!(
        verify_domain_tools_capture(
            &missing_bundle,
            REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS,
            true
        ),
        Err(StepError::Assertion(_))
    ));

    let mut bad_backplot = base_ops.clone();
    bad_backplot.verify_gcode_passed = false;
    assert!(matches!(
        verify_domain_tools_capture(
            &bad_backplot,
            REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS,
            true
        ),
        Err(StepError::Assertion(_))
    ));

    let mut invalid_project = base_ops;
    invalid_project.project_valid = false;
    assert!(matches!(
        verify_domain_tools_capture(
            &invalid_project,
            REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS,
            true
        ),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m1_negative_resources_verifier_rejects_missing_uri_or_bad_template_read() {
    assert!(verify_mcp_resources_capture(&baseline_resources()).is_ok());

    let mut missing_static = baseline_resources();
    missing_static
        .listed_static_uris
        .remove("chipcutter://samples");
    assert!(matches!(
        verify_mcp_resources_capture(&missing_static),
        Err(StepError::Assertion(_))
    ));

    let mut missing_tpl = baseline_resources();
    missing_tpl
        .listed_template_uris
        .remove("chipcutter://operation/{setup_id}/{op_id}");
    assert!(matches!(
        verify_mcp_resources_capture(&missing_tpl),
        Err(StepError::Assertion(_))
    ));

    let mut bad_op = baseline_resources();
    bad_op.operation_resource_id_matched = false;
    assert!(matches!(
        verify_mcp_resources_capture(&bad_op),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m1_negative_prompts_verifier_rejects_missing_empty_or_unparameterized_prompt() {
    assert!(verify_mcp_prompts_capture(&baseline_prompts()).is_ok());

    let mut missing_name = baseline_prompts();
    missing_name
        .listed_prompt_names
        .remove("two-sided-flip-setup");
    assert!(matches!(
        verify_mcp_prompts_capture(&missing_name),
        Err(StepError::Assertion(_))
    ));

    let mut empty_body = baseline_prompts();
    empty_body.rendered_prompt_messages[0].1 = "   ".to_string();
    assert!(matches!(
        verify_mcp_prompts_capture(&empty_body),
        Err(StepError::Assertion(_))
    ));

    let mut missing_params = baseline_prompts();
    missing_params.parameter_echo_checks_passed = false;
    assert!(matches!(
        verify_mcp_prompts_capture(&missing_params),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m1_negative_readonly_security_rejects_unblocked_write_escape_or_mutation() {
    assert!(verify_readonly_security_capture(&baseline_readonly_security()).is_ok());

    let mut unblocked_write = baseline_readonly_security();
    unblocked_write.mutating_calls_refused = false;
    assert!(matches!(
        verify_readonly_security_capture(&unblocked_write),
        Err(StepError::Assertion(_))
    ));

    let mut accepted_escape = baseline_readonly_security();
    accepted_escape.sibling_escape_path_refused = false;
    assert!(matches!(
        verify_readonly_security_capture(&accepted_escape),
        Err(StepError::Assertion(_))
    ));

    let mut modified_project = baseline_readonly_security();
    modified_project.project_unmodified = false;
    assert!(matches!(
        verify_readonly_security_capture(&modified_project),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m1_negative_stdio_transport_rejects_failed_init_or_mismatched_project_name() {
    assert!(verify_stdio_transport_capture(&baseline_stdio_transport()).is_ok());

    let mut bad_init = baseline_stdio_transport();
    bad_init.initialize_ok = false;
    assert!(matches!(
        verify_stdio_transport_capture(&bad_init),
        Err(StepError::Assertion(_))
    ));

    let mut mismatch = baseline_stdio_transport();
    mismatch.summary_resource_name = "Different Project".to_string();
    assert!(matches!(
        verify_stdio_transport_capture(&mismatch),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p44_m1_negative_gui_focus_and_backplot_reject_stale_focus_or_project_mutation() {
    assert!(verify_gui_focus_and_model_capture(&baseline_gui_focus()).is_ok());
    assert!(verify_gui_backplot_capture(&baseline_gui_backplot()).is_ok());

    let mut bad_focus = baseline_gui_focus();
    bad_focus.select_model_ok = false;
    assert!(matches!(
        verify_gui_focus_and_model_capture(&bad_focus),
        Err(StepError::Assertion(_))
    ));

    let mut bad_gizmo = baseline_gui_focus();
    bad_gizmo.gizmo_enabled = false;
    assert!(matches!(
        verify_gui_focus_and_model_capture(&bad_gizmo),
        Err(StepError::Assertion(_))
    ));

    let mut wrong_mode = baseline_gui_backplot();
    wrong_mode.in_backplot_mode = false;
    assert!(matches!(
        verify_gui_backplot_capture(&wrong_mode),
        Err(StepError::Assertion(_))
    ));

    let mut dirtied_project = baseline_gui_backplot();
    dirtied_project.project_unmutated = false;
    assert!(matches!(
        verify_gui_backplot_capture(&dirtied_project),
        Err(StepError::Assertion(_))
    ));
}
