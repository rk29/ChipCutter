//! Clean, driver-routed BDD step bindings for
//! `behavior/automation/mcp_full_surface_and_resources.feature` (`H3` resolved):
//! - Zero direct MCP server bypasses inside `steps/`, zero macro-enum bundles, and zero unasserted
//!   JSON-RPC probes (migrated to `crates/chip-mcp/src/server.rs`).
//! - Routes all MCP surface scenarios through `world.driver.mcp_*` (`McpDriver` executes natively;
//!   `InProcess`, `Cli`, and `Gui` return `StepError::NotApplicableToDriver`).
//! - Scenario 6 (`@gui`) executes live desktop focus/select/part-framing/backplot over `GuiDriver`.

use chip_mcp::catalog::resources::{
    URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY, URI_SAMPLES,
    URI_TEMPLATE_OPERATION, URI_TEMPLATE_SETUP, URI_TOOLS_GLOBAL,
};

pub use crate::driver::{
    McpDomainToolsCapture, McpPromptsCapture, McpReadOnlySecurityCapture, McpResourcesCapture,
    McpStdioTransportCapture,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::McpResourceKind,
    world::BddWorld,
};

/// Required project/CAD/measure/reach/sample tools verified in Scenario 1.
pub const REQUIRED_PROJECT_CAD_REACH_TOOLS: &[&str] = &[
    "project_info",
    "project_new",
    "project_open",
    "project_save",
    "project_models",
    "project_swap_machine",
    "cad_inspect",
    "measure",
    "reach_analyze",
    "samples_manage",
];

/// Required setup/sketch/workholding/keep-out tools verified in Scenario 2.
pub const REQUIRED_SETUPS_WORKHOLDING_KEEPOUTS_TOOLS: &[&str] = &[
    "setup_list",
    "setup_inspect",
    "setup_manage",
    "sketch_list",
    "sketch_manage",
    "workholding_list",
    "workholding_add",
    "workholding_remove",
    "keepout_manage",
];

/// Required catalog/tool/operation/advisor/backplot/bundle/validate tools verified in Scenario 3.
pub const REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS: &[&str] = &[
    "materials_list",
    "machines_manage",
    "posts_manage",
    "tools_list",
    "tools_manage",
    "op_add",
    "op_list",
    "op_inspect",
    "op_edit",
    "op_select",
    "op_manage",
    "advisor_check",
    "verify_gcode",
    "bundle_manage",
    "validate",
];

/// Required static resource URIs (`7`) verified in Scenario 4.
pub const REQUIRED_STATIC_RESOURCE_URIS: &[&str] = &[
    URI_PROJECT_MANIFEST,
    URI_PROJECT_SUMMARY,
    URI_MATERIALS,
    URI_MACHINES,
    URI_POSTS,
    URI_TOOLS_GLOBAL,
    URI_SAMPLES,
];

/// Required resource template URIs (`2`) verified in Scenario 4.
pub const REQUIRED_RESOURCE_TEMPLATE_URIS: &[&str] = &[URI_TEMPLATE_SETUP, URI_TEMPLATE_OPERATION];

/// Required guided machinist prompt names (`4`) verified in Scenario 4.
pub const REQUIRED_GUIDED_PROMPT_NAMES: &[&str] = &[
    "setup-new-part",
    "diagnose-machinability",
    "verify-and-post",
    "two-sided-flip-setup",
];

/// Captured outcome of live desktop focus/select/part-framing MCP tools.
#[derive(Debug, Clone, Default)]
pub struct McpGuiFocusCapture {
    pub focus_item_ok: bool,
    pub select_model_ok: bool,
    pub focus_setup_part_ok: bool,
    pub target_model_id: String,
    pub reported_model_id: String,
    pub gizmo_enabled: bool,
}

/// Captured outcome of live desktop `gui_open_gcode_backplot` MCP tool.
#[derive(Debug, Clone, Default)]
pub struct McpGuiBackplotCapture {
    pub in_backplot_mode: bool,
    pub report_passed: bool,
    pub removed_volume_mm3: f64,
    pub project_unmutated: bool,
}

/// Mutable state for `behavior/automation/mcp_full_surface_and_resources.feature`.
#[derive(Debug, Default)]
pub struct McpFullSurfaceState {
    pub readonly_mode_requested: bool,
    pub project_cad_reach: Option<McpDomainToolsCapture>,
    pub setups_workholding: Option<McpDomainToolsCapture>,
    pub tools_ops_backplot: Option<McpDomainToolsCapture>,
    pub resources: McpResourcesCapture,
    pub prompts: McpPromptsCapture,
    pub readonly_security: McpReadOnlySecurityCapture,
    pub stdio_transport: McpStdioTransportCapture,
    pub gui_focus: Option<McpGuiFocusCapture>,
    pub gui_backplot: Option<McpGuiBackplotCapture>,
}

/// Registers step templates and verifiers for `mcp_full_surface_and_resources.feature`.
pub fn register(reg: &mut StepRegistry) {
    reg.given(
        "the local automation server is running in read-only mode",
        given_local_automation_server_readonly_mode,
    );

    reg.when(
        "I exercise project lifecycle, CAD inspection, measurement, reach analysis, and sample catalog automation tools",
        when_exercise_project_cad_reach_tools,
    );
    reg.when(
        "I exercise setup, sketch, workholding, and keep-out automation tools",
        when_exercise_setups_workholding_keepouts_tools,
    );
    reg.when(
        "I exercise catalog, tool library, operation, advisor, backplot, bundle, and validation automation tools",
        when_exercise_tools_ops_advisor_backplot_tools,
    );
    reg.when_param(
        "I read the {kind:McpResourceKind} automation resource",
        when_read_automation_resource,
    );
    reg.when(
        "I request the guided-machining-templates automation prompt",
        when_request_guided_machining_templates_prompt,
    );
    reg.when(
        "I attempt a mutating tool call and an out-of-workspace path request against the read-only automation server",
        when_attempt_mutating_and_escape_against_readonly,
    );
    reg.when(
        "I send read-only inspection queries over the standard-IO automation transport",
        when_send_readonly_stdio_queries,
    );
    reg.when(
        "I focus the browser item, select the target model, frame the setup part, and open the external G-code in backplot mode through the live desktop automation server",
        when_run_gui_focus_and_backplot_workflow,
    );

    reg.then(
        "the project, CAD inspection, measurement, reach analysis, and sample catalog automation tools succeed and preserve valid project state",
        then_project_cad_reach_tools_succeed,
    );
    reg.then(
        "the setup, sketch, workholding, and keep-out automation tools succeed and preserve valid project state",
        then_setups_workholding_tools_succeed,
    );
    reg.then(
        "the catalog, tool library, operation, advisor, backplot, bundle, and validation automation tools succeed cleanly",
        then_tools_ops_backplot_tools_succeed,
    );
    reg.then(
        "every automation resource returns structured project, catalog, setup, and operation data",
        then_every_automation_resource_returns_structured_data,
    );
    reg.then(
        "every guided machining prompt template resolves cleanly with actionable parameters",
        then_every_guided_prompt_resolves_cleanly,
    );
    reg.then(
        "the read-only automation server refuses mutating tool calls and out-of-workspace paths without modifying the project",
        then_readonly_server_refuses_mutations_and_escapes,
    );
    reg.then(
        "standard-IO automation transport returns consistent read-only project inspection results",
        then_stdio_transport_returns_consistent_results,
    );
    reg.then(
        "the desktop workspace focuses the requested browser item, selects the target model, and frames the setup part",
        then_desktop_focuses_item_model_and_setup_part,
    );
    reg.then(
        "the desktop workspace opens the external G-code program in standalone backplot mode",
        then_desktop_opens_external_gcode_in_backplot_mode,
    );
}

// ── Given ────────────────────────────────────────────────────────────────────────────────────────

fn given_local_automation_server_readonly_mode(world: &mut BddWorld) -> Result<(), StepError> {
    world.mcp_automation.full_surface.readonly_mode_requested = true;
    Ok(())
}

// ── When Steps (100% routed through `world.driver`) ──────────────────────────────────────────────

fn when_exercise_project_cad_reach_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_run_project_cad_reach_tools(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.project_cad_reach = Some(cap);
    Ok(())
}

fn when_exercise_setups_workholding_keepouts_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_run_setups_workholding_keepouts_tools(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.setups_workholding = Some(cap);
    Ok(())
}

fn when_exercise_tools_ops_advisor_backplot_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let (cap, synced_proj, val_report) = world
        .driver
        .mcp_run_tools_ops_advisor_backplot_tools(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.tools_ops_backplot = Some(cap);
    world.cam_2d.validation_report = Some(val_report);
    world.project = Some(synced_proj);
    Ok(())
}

fn when_read_automation_resource(
    world: &mut BddWorld,
    kind: McpResourceKind,
) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut acc = world.mcp_automation.full_surface.resources.clone();
    world
        .driver
        .mcp_read_resources(kind, project, model_bytes, &mut acc)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.resources = acc;
    Ok(())
}

fn when_request_guided_machining_templates_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world.driver.mcp_get_guided_prompts(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.prompts = cap;
    Ok(())
}

fn when_attempt_mutating_and_escape_against_readonly(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if !world.mcp_automation.full_surface.readonly_mode_requested {
        return Err(StepError::MissingState(
            "read-only local automation server mode".to_string(),
        ));
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_probe_readonly_security_and_escapes(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.readonly_security = cap;
    Ok(())
}

fn when_send_readonly_stdio_queries(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let model_bytes = world
        .primary_model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let cap = world
        .driver
        .mcp_run_readonly_stdio_queries(project, model_bytes)?;
    world.mark_driver_exercised();
    world.mcp_automation.full_surface.stdio_transport = cap;
    Ok(())
}

fn when_run_gui_focus_and_backplot_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_backplot")?;
    let gcode_text = world
        .simulation
        .backplot
        .pending_programs
        .first()
        .map(|p| p.gcode_text.clone())
        .ok_or_else(|| {
            StepError::MissingState("simulation.backplot.pending_programs[0]".to_string())
        })?;
    let live = world
        .mcp_automation
        .gui_live_session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("gui_live_session".to_string()))?;
    let (focus_cap, bp_cap) = live.run_focus_and_backplot_workflow(&gcode_text)?;
    world.mcp_automation.full_surface.gui_focus = Some(focus_cap);
    world.mcp_automation.full_surface.gui_backplot = Some(bp_cap);
    world.mark_driver_exercised();
    Ok(())
}

// ── Public the reusable step-library rule Verifiers & Then Steps ─────────────────────────────────────────────────────────

/// Verifies a domain tool group capture against its required tool names and valid project state.
pub fn verify_domain_tools_capture(
    cap: &McpDomainToolsCapture,
    required_tools: &[&str],
    require_backplot_and_bundle: bool,
) -> Result<(), StepError> {
    let missing: Vec<&str> = required_tools
        .iter()
        .copied()
        .filter(|t| !cap.completed_tools.contains(*t))
        .collect();
    if !missing.is_empty() {
        return Err(StepError::Assertion(format!(
            "domain automation workflow did not exercise required MCP tools: {missing:?}"
        )));
    }
    if require_backplot_and_bundle {
        if !cap.verify_gcode_passed {
            return Err(StepError::Assertion(
                "MCP verify_gcode tool did not report passed=true".to_string(),
            ));
        }
        if !cap.bundle_unpacked_exists {
            return Err(StepError::Assertion(
                "MCP bundle_manage pack/unpack did not produce an unpacked project manifest"
                    .to_string(),
            ));
        }
    }
    if !cap.project_valid {
        return Err(StepError::Assertion(
            "project did not remain valid after domain MCP tool workflow".to_string(),
        ));
    }
    Ok(())
}

/// Verifies MCP resource catalog & read capture (public for negative tests).
pub fn verify_mcp_resources_capture(cap: &McpResourcesCapture) -> Result<(), StepError> {
    for &uri in REQUIRED_STATIC_RESOURCE_URIS {
        if !cap.listed_static_uris.contains(uri) {
            return Err(StepError::Assertion(format!(
                "resources/list missing static resource URI '{uri}'"
            )));
        }
        if !cap.read_static_uris.contains(uri) {
            return Err(StepError::Assertion(format!(
                "static resource URI '{uri}' was not read"
            )));
        }
    }
    for &tpl in REQUIRED_RESOURCE_TEMPLATE_URIS {
        if !cap.listed_template_uris.contains(tpl) {
            return Err(StepError::Assertion(format!(
                "resources/templates/list missing template URI '{tpl}'"
            )));
        }
    }
    if !cap.manifest_parsed_ok {
        return Err(StepError::Assertion(
            "chipcutter://project/manifest did not parse as a valid ProjectDocument".to_string(),
        ));
    }
    if !cap.summary_has_project_name {
        return Err(StepError::Assertion(
            "chipcutter://project/summary missing non-empty project_name".to_string(),
        ));
    }
    if cap.material_count < 13
        || cap.machine_count == 0
        || cap.post_count == 0
        || cap.global_tool_count == 0
        || cap.sample_count == 0
    {
        return Err(StepError::Assertion(format!(
            "catalog resource counts incomplete: materials={}, machines={}, posts={}, global_tools={}, samples={}",
            cap.material_count,
            cap.machine_count,
            cap.post_count,
            cap.global_tool_count,
            cap.sample_count,
        )));
    }
    if !cap.setup_resource_id_matched || !cap.operation_resource_id_matched {
        return Err(StepError::Assertion(format!(
            "parameterized setup/operation resource read mismatch: setup_ok={}, op_ok={}",
            cap.setup_resource_id_matched, cap.operation_resource_id_matched
        )));
    }
    Ok(())
}

/// Verifies guided machinist prompt capture (public for negative tests).
pub fn verify_mcp_prompts_capture(cap: &McpPromptsCapture) -> Result<(), StepError> {
    for &name in REQUIRED_GUIDED_PROMPT_NAMES {
        if !cap.listed_prompt_names.contains(name) {
            return Err(StepError::Assertion(format!(
                "prompts/list missing required guided prompt '{name}'"
            )));
        }
        let rendered = cap
            .rendered_prompt_messages
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, body)| body.as_str())
            .unwrap_or("");
        if rendered.trim().is_empty() {
            return Err(StepError::Assertion(format!(
                "guided prompt '{name}' rendered an empty message"
            )));
        }
    }
    if !cap.parameter_echo_checks_passed {
        return Err(StepError::Assertion(
            "one or more guided prompt messages omitted caller-supplied parameters".to_string(),
        ));
    }
    Ok(())
}

/// Verifies read-only security & workspace-escape capture (public for the reusable step-library rule tests).
pub fn verify_readonly_security_capture(cap: &McpReadOnlySecurityCapture) -> Result<(), StepError> {
    if !cap.mutating_calls_refused {
        return Err(StepError::Assertion(
            "read-only automation server must refuse mutating tool calls".to_string(),
        ));
    }
    if !cap.refused_with_write_guidance {
        return Err(StepError::Assertion(
            "read-only rejection must include write-enable guidance".to_string(),
        ));
    }
    if !cap.traversal_path_refused || !cap.sibling_escape_path_refused {
        return Err(StepError::Assertion(format!(
            "out-of-workspace path requests must be refused (traversal_refused={}, sibling_refused={})",
            cap.traversal_path_refused, cap.sibling_escape_path_refused
        )));
    }
    if !cap.project_unmodified {
        return Err(StepError::Assertion(
            "project manifest was modified despite read-only security rejections".to_string(),
        ));
    }
    Ok(())
}

/// Verifies `stdio` transport capture (public for negative tests).
pub fn verify_stdio_transport_capture(cap: &McpStdioTransportCapture) -> Result<(), StepError> {
    if !cap.initialize_ok {
        return Err(StepError::Assertion(
            "stdio MCP initialize handshake did not return serverInfo and protocolVersion"
                .to_string(),
        ));
    }
    if cap.tools_count < 40 || cap.resources_count < 7 || cap.prompts_count < 4 {
        return Err(StepError::Assertion(format!(
            "stdio catalog counts too small: tools={}, resources={}, prompts={}",
            cap.tools_count, cap.resources_count, cap.prompts_count
        )));
    }
    if cap.expected_project_name.trim().is_empty()
        || cap.project_info_name != cap.expected_project_name
        || cap.summary_resource_name != cap.expected_project_name
    {
        return Err(StepError::Assertion(format!(
            "stdio project inspection mismatch: expected='{}', project_info='{}', summary='{}'",
            cap.expected_project_name, cap.project_info_name, cap.summary_resource_name
        )));
    }
    Ok(())
}

/// Verifies live desktop focus/select/setup-part capture (public for the reusable step-library rule tests).
pub fn verify_gui_focus_and_model_capture(cap: &McpGuiFocusCapture) -> Result<(), StepError> {
    if !cap.focus_item_ok {
        return Err(StepError::Assertion(
            "gui_focus_item did not focus the requested Project Browser operation item".to_string(),
        ));
    }
    if !cap.select_model_ok {
        return Err(StepError::Assertion(
            "gui_select_model did not select the target 3D model in desktop Inspector".to_string(),
        ));
    }
    if !cap.focus_setup_part_ok
        || cap.target_model_id.is_empty()
        || cap.reported_model_id != cap.target_model_id
        || !cap.gizmo_enabled
    {
        return Err(StepError::Assertion(format!(
            "gui_focus_setup_part failed: ok={}, target='{}', reported='{}', gizmo_enabled={}",
            cap.focus_setup_part_ok, cap.target_model_id, cap.reported_model_id, cap.gizmo_enabled
        )));
    }
    Ok(())
}

/// Verifies live desktop standalone backplot capture (public for the reusable step-library rule tests).
pub fn verify_gui_backplot_capture(cap: &McpGuiBackplotCapture) -> Result<(), StepError> {
    if !cap.in_backplot_mode {
        return Err(StepError::Assertion(
            "desktop workspace did not switch into WorkspaceMode::GCodeBackplot".to_string(),
        ));
    }
    if !cap.report_passed {
        return Err(StepError::Assertion(
            "standalone backplot report did not pass for valid multi-pass external G-code"
                .to_string(),
        ));
    }
    if cap.removed_volume_mm3 <= 0.0 {
        return Err(StepError::Assertion(format!(
            "standalone backplot removed_volume_mm3 must be > 0, got {}",
            cap.removed_volume_mm3
        )));
    }
    if !cap.project_unmutated {
        return Err(StepError::Assertion(
            "gui_open_gcode_backplot mutated or dirtied the active CAM project".to_string(),
        ));
    }
    Ok(())
}

fn then_project_cad_reach_tools_succeed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .project_cad_reach
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.project_cad_reach".to_string()))?;
    verify_domain_tools_capture(cap, REQUIRED_PROJECT_CAD_REACH_TOOLS, false)
}

fn then_setups_workholding_tools_succeed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .setups_workholding
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("mcp_full_surface.setups_workholding".to_string())
        })?;
    verify_domain_tools_capture(cap, REQUIRED_SETUPS_WORKHOLDING_KEEPOUTS_TOOLS, false)
}

fn then_tools_ops_backplot_tools_succeed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .mcp_automation
        .full_surface
        .tools_ops_backplot
        .as_ref()
        .ok_or_else(|| {
            StepError::MissingState("mcp_full_surface.tools_ops_backplot".to_string())
        })?;
    verify_domain_tools_capture(cap, REQUIRED_TOOLS_OPS_ADVISOR_BACKPLOT_TOOLS, true)
}

fn then_every_automation_resource_returns_structured_data(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_mcp_resources_capture(&world.mcp_automation.full_surface.resources)
}

fn then_every_guided_prompt_resolves_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    verify_mcp_prompts_capture(&world.mcp_automation.full_surface.prompts)
}

fn then_readonly_server_refuses_mutations_and_escapes(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_readonly_security_capture(&world.mcp_automation.full_surface.readonly_security)
}

fn then_stdio_transport_returns_consistent_results(world: &mut BddWorld) -> Result<(), StepError> {
    verify_stdio_transport_capture(&world.mcp_automation.full_surface.stdio_transport)
}

fn then_desktop_focuses_item_model_and_setup_part(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_backplot")?;
    let cap = world
        .mcp_automation
        .full_surface
        .gui_focus
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.gui_focus".to_string()))?;
    verify_gui_focus_and_model_capture(cap)
}

fn then_desktop_opens_external_gcode_in_backplot_mode(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("gui_focus_and_backplot")?;
    let cap = world
        .mcp_automation
        .full_surface
        .gui_backplot
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.gui_backplot".to_string()))?;
    verify_gui_backplot_capture(cap)
}
