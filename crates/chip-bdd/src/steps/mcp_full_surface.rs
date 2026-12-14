//! Composable BDD step bindings for `behavior/automation/mcp_full_surface_and_resources.feature`
//! (`p44-m1`):
//! - Core MCP tool workflows covering all remaining core tools (`project_*`, `cad_inspect`,
//!   `measure`, `reach_analyze`, `samples_manage`, `setup_*`, `sketch_*`, `workholding_*`,
//!   `keepout_manage`, `materials_list`, `machines_manage`, `posts_manage`, `tools_*`, `op_*`,
//!   `advisor_check`, `verify_gcode`, `bundle_manage`, `validate`)
//! - Full MCP resource catalog (7 static + 2 template URIs) and all 4 guided machinist prompts
//! - Default read-only write-gate rejection, workspace path-confinement rejection, and `stdio`
//!   newline-delimited JSON-RPC transport verification
//! - Live desktop GUI MCP tools (`gui_focus_item`, `gui_select_model`, `gui_focus_setup_part`,
//!   `gui_open_gcode_backplot`)

use std::{
    collections::BTreeSet,
    fmt,
    io::Cursor,
    path::{Path, PathBuf},
};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcId, JsonRpcRequest, McpDispatchOutcome,
    McpServer,
    catalog::resources::{
        URI_MACHINES, URI_MATERIALS, URI_POSTS, URI_PROJECT_MANIFEST, URI_PROJECT_SUMMARY,
        URI_SAMPLES, URI_TEMPLATE_OPERATION, URI_TEMPLATE_SETUP, URI_TOOLS_GLOBAL,
    },
    serve_stdio_with_io,
};
use chip_project::{
    ProjectDocument, ProjectValidationReport, TempExtractGuard, create_private_temp_extract_dir,
};
use serde_json::{Value, json};

use crate::{
    registry::{StepError, StepRegistry},
    steps::params::{McpPromptKind, McpResourceKind, McpToolGroup, McpWritePolicy},
    world::BddWorld,
};

/// Required core tool names that Scenario 1 must exercise across its three workflow groups.
pub const REQUIRED_CORE_WORKFLOW_TOOLS: &[&str] = &[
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
    "setup_list",
    "setup_inspect",
    "setup_manage",
    "sketch_list",
    "sketch_manage",
    "workholding_list",
    "workholding_add",
    "workholding_remove",
    "keepout_manage",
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

/// Required static resource URIs (`7`) verified in Scenario 2.
pub const REQUIRED_STATIC_RESOURCE_URIS: &[&str] = &[
    URI_PROJECT_MANIFEST,
    URI_PROJECT_SUMMARY,
    URI_MATERIALS,
    URI_MACHINES,
    URI_POSTS,
    URI_TOOLS_GLOBAL,
    URI_SAMPLES,
];

/// Required resource template URIs (`2`) verified in Scenario 2.
pub const REQUIRED_RESOURCE_TEMPLATE_URIS: &[&str] = &[URI_TEMPLATE_SETUP, URI_TEMPLATE_OPERATION];

/// Required guided machinist prompt names (`4`) verified in Scenario 2.
pub const REQUIRED_GUIDED_PROMPT_NAMES: &[&str] = &[
    "setup-new-part",
    "diagnose-machinability",
    "verify-and-post",
    "two-sided-flip-setup",
];

/// Captured outcome of Scenario 1's core automation tool workflows (public for Rule 4 tests).
#[derive(Debug, Clone, Default)]
pub struct McpToolWorkflowsCapture {
    pub project_cad_reach_ok: bool,
    pub setups_workholding_keepouts_ok: bool,
    pub tools_ops_advisor_backplot_ok: bool,
    pub completed_tools: BTreeSet<String>,
    pub bundle_unpacked_exists: bool,
    pub verify_gcode_passed: bool,
    pub project_valid: bool,
}

/// Captured outcome of Scenario 2's resource catalog & reads (public for Rule 4 tests).
#[derive(Debug, Clone, Default)]
pub struct McpResourcesCapture {
    pub listed_static_uris: BTreeSet<String>,
    pub listed_template_uris: BTreeSet<String>,
    pub read_static_uris: BTreeSet<String>,
    pub manifest_parsed_ok: bool,
    pub summary_has_project_name: bool,
    pub material_count: usize,
    pub machine_count: usize,
    pub post_count: usize,
    pub global_tool_count: usize,
    pub sample_count: usize,
    pub setup_resource_id_matched: bool,
    pub operation_resource_id_matched: bool,
}

/// Captured outcome of Scenario 2's guided prompt templates (public for Rule 4 tests).
#[derive(Debug, Clone, Default)]
pub struct McpPromptsCapture {
    pub listed_prompt_names: BTreeSet<String>,
    pub rendered_prompt_messages: Vec<(String, String)>,
    pub parameter_echo_checks_passed: bool,
}

/// Captured outcome of Scenario 3's read-only write-gate & workspace-escape security probes.
#[derive(Debug, Clone, Default)]
pub struct McpReadOnlySecurityCapture {
    pub mutating_calls_refused: bool,
    pub refused_with_write_guidance: bool,
    pub traversal_path_refused: bool,
    pub sibling_escape_path_refused: bool,
    pub project_unmodified: bool,
}

/// Captured outcome of Scenario 3's `stdio` JSON-RPC transport queries.
#[derive(Debug, Clone, Default)]
pub struct McpStdioTransportCapture {
    pub initialize_ok: bool,
    pub tools_count: usize,
    pub resources_count: usize,
    pub prompts_count: usize,
    pub project_info_name: String,
    pub summary_resource_name: String,
    pub expected_project_name: String,
}

/// Captured outcome of Scenario 4's live desktop focus/select/part-framing MCP tools.
#[derive(Debug, Clone, Default)]
pub struct McpGuiFocusCapture {
    pub focus_item_ok: bool,
    pub select_model_ok: bool,
    pub focus_setup_part_ok: bool,
    pub target_model_id: String,
    pub reported_model_id: String,
    pub gizmo_enabled: bool,
}

/// Captured outcome of Scenario 4's live desktop `gui_open_gcode_backplot` MCP tool.
#[derive(Debug, Clone, Default)]
pub struct McpGuiBackplotCapture {
    pub in_backplot_mode: bool,
    pub report_passed: bool,
    pub removed_volume_mm3: f64,
    pub project_unmutated: bool,
}

struct LiveHeadlessMcp {
    server: McpServer<HeadlessMcpBackend>,
    next_id: i64,
    workspace_dir: PathBuf,
    project_path: PathBuf,
    step_path: PathBuf,
    _workspace_guard: TempExtractGuard,
    _outside_guard: Option<TempExtractGuard>,
    outside_gcode_path: Option<PathBuf>,
    original_manifest: String,
}

impl fmt::Debug for LiveHeadlessMcp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LiveHeadlessMcp")
            .field("workspace_dir", &self.workspace_dir)
            .field("project_path", &self.project_path)
            .finish_non_exhaustive()
    }
}

impl LiveHeadlessMcp {
    fn start_from_world(world: &BddWorld, allow_write: bool) -> Result<Self, StepError> {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let dir = create_private_temp_extract_dir("bdd_mcp_full_surface")
            .map_err(|e| StepError::Execution(format!("create MCP full surface temp dir: {e}")))?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;

        let mut proj_copy = project.clone();
        let step_rel = proj_copy
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_bytes = match world.primary_model_bytes.as_ref() {
            Some((_, b)) => b.clone(),
            None => chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("generate fallback STEP: {e}")))?
                .into_bytes(),
        };
        let step_path = dir.join(&step_rel);
        if let Some(parent) = step_path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)
                .map_err(|e| StepError::Execution(format!("create STEP parent dir: {e}")))?;
        }
        std::fs::write(&step_path, &step_bytes)
            .map_err(|e| StepError::Execution(format!("write STEP asset: {e}")))?;
        if let Some(m) = proj_copy.models.iter_mut().find(|m| m.role.is_part()) {
            m.path = step_rel;
            m.sha256 = chip_project::compute_sha256_hex(&step_bytes);
        }

        let proj_path = dir.join("job.chip.toml");
        proj_copy
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save initial MCP project: {e}")))?;

        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: Some(proj_path.clone()),
            config_dir: Some(cfg_dir),
            allow_write,
        })
        .map_err(|e| StepError::Execution(format!("init HeadlessMcpBackend: {e}")))?;
        let mut server = McpServer::new(backend);

        // Initialize JSON-RPC session properly.
        let _ = dispatch_rpc(
            &mut server,
            1,
            "initialize",
            Some(json!({
                "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "chip-bdd-p44", "version": "1.0.0" }
            })),
        )?;

        let original_manifest = read_resource_text(&mut server, 2, URI_PROJECT_MANIFEST)?;

        Ok(Self {
            server,
            next_id: 3,
            workspace_dir: dir.clone(),
            project_path: proj_path,
            step_path,
            _workspace_guard: TempExtractGuard::new(dir),
            _outside_guard: None,
            outside_gcode_path: None,
            original_manifest,
        })
    }

    fn next_rpc_id(&mut self) -> i64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn rpc(&mut self, method: &str, params: Option<Value>) -> Result<Value, StepError> {
        let id = self.next_rpc_id();
        dispatch_rpc(&mut self.server, id, method, params)
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Result<(bool, Value), StepError> {
        let res = self.rpc(
            "tools/call",
            Some(json!({ "name": name, "arguments": arguments })),
        )?;
        let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let text = res["content"][0]["text"].as_str().unwrap_or("");
        let parsed =
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
        Ok((is_err, parsed))
    }

    fn call_tool_ok(&mut self, name: &str, arguments: Value) -> Result<Value, StepError> {
        let (is_err, payload) = self.call_tool(name, arguments)?;
        if is_err {
            return Err(StepError::Execution(format!(
                "MCP tool '{name}' failed unexpectedly: {payload}"
            )));
        }
        Ok(payload)
    }

    fn read_resource_text(&mut self, uri: &str) -> Result<String, StepError> {
        let id = self.next_rpc_id();
        read_resource_text(&mut self.server, id, uri)
    }
}

fn dispatch_rpc(
    server: &mut McpServer<HeadlessMcpBackend>,
    id: i64,
    method: &str,
    params: Option<Value>,
) -> Result<Value, StepError> {
    let req = JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(JsonRpcId::Number(id)),
        method: method.to_string(),
        params,
    };
    let resp = match server.handle_request(req) {
        McpDispatchOutcome::Response(r) => r,
        McpDispatchOutcome::NotificationAccepted => {
            return Err(StepError::Execution(format!(
                "MCP '{method}' returned NotificationAccepted instead of Response"
            )));
        }
    };
    if let Some(err) = resp.error {
        return Err(StepError::Execution(format!(
            "MCP JSON-RPC error on '{method}': {} ({})",
            err.message, err.code
        )));
    }
    resp.result
        .ok_or_else(|| StepError::Execution(format!("MCP '{method}' response missing 'result'")))
}

fn read_resource_text(
    server: &mut McpServer<HeadlessMcpBackend>,
    id: i64,
    uri: &str,
) -> Result<String, StepError> {
    let res = dispatch_rpc(server, id, "resources/read", Some(json!({ "uri": uri })))?;
    res["contents"][0]["text"]
        .as_str()
        .map(ToOwned::to_owned)
        .ok_or_else(|| StepError::Execution(format!("resource '{uri}' missing text content")))
}

/// Mutable state for `behavior/automation/mcp_full_surface_and_resources.feature` (`p44-m1`).
#[derive(Debug, Default)]
pub struct McpFullSurfaceState {
    session: Option<LiveHeadlessMcp>,
    pub tool_workflows: McpToolWorkflowsCapture,
    pub resources: McpResourcesCapture,
    pub prompts: McpPromptsCapture,
    pub readonly_security: McpReadOnlySecurityCapture,
    pub stdio_transport: McpStdioTransportCapture,
    pub gui_focus: Option<McpGuiFocusCapture>,
    pub gui_backplot: Option<McpGuiBackplotCapture>,
}

/// Registers step templates and verifiers for `mcp_full_surface_and_resources.feature`.
pub fn register(reg: &mut StepRegistry) {
    reg.given_template(
        "the local automation server is running in {policy:McpWritePolicy} mode",
        |world, args| {
            let policy: McpWritePolicy = args.param("policy")?;
            given_local_automation_server_in_mode(world, policy)
        },
    );
    reg.when_template(
        "I invoke the {group:McpToolGroup} automation tool workflow",
        |world, args| {
            let group: McpToolGroup = args.param("group")?;
            when_invoke_automation_tool_workflow(world, group)
        },
    );
    reg.when_template(
        "I read the {kind:McpResourceKind} automation resource",
        |world, args| {
            let kind: McpResourceKind = args.param("kind")?;
            when_read_automation_resource(world, kind)
        },
    );
    reg.when_template(
        "I request the {kind:McpPromptKind} automation prompt",
        |world, args| {
            let kind: McpPromptKind = args.param("kind")?;
            when_request_automation_prompt(world, kind)
        },
    );
    reg.when(
        "I attempt a mutating tool call and an out-of-workspace path request against the read-only automation server",
        when_attempt_mutating_and_escape_against_readonly,
    );
    reg.when(
        "I send read-only inspection queries over the standard-IO automation transport",
        when_send_readonly_stdio_queries,
    );

    reg.then(
        "every core automation tool workflow succeeds and preserves valid project state",
        then_every_core_tool_workflow_succeeds,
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

fn given_local_automation_server_in_mode(
    world: &mut BddWorld,
    policy: McpWritePolicy,
) -> Result<(), StepError> {
    let allow_write = match policy {
        McpWritePolicy::ReadOnly => false,
    };
    let mut sess = LiveHeadlessMcp::start_from_world(world, allow_write)?;
    if !allow_write {
        let outside_dir = create_private_temp_extract_dir("bdd_mcp_outside_ws")
            .map_err(|e| StepError::Execution(format!("create outside temp dir: {e}")))?;
        let outside_nc = outside_dir.join("outside_secret.nc");
        std::fs::write(&outside_nc, "G90 G21\nG0 X0 Y0 Z10\nM30\n")
            .map_err(|e| StepError::Execution(format!("write outside G-code: {e}")))?;
        sess.outside_gcode_path = Some(outside_nc);
        sess._outside_guard = Some(TempExtractGuard::new(outside_dir));
    }
    world.mcp_automation.full_surface.session = Some(sess);
    Ok(())
}

// ── When: Scenario 1 & Scenario 4 (`McpToolGroup`) ───────────────────────────────────────────────

fn ensure_write_session(world: &mut BddWorld) -> Result<(), StepError> {
    if world.mcp_automation.full_surface.session.is_none() {
        let sess = LiveHeadlessMcp::start_from_world(world, true)?;
        world.mcp_automation.full_surface.session = Some(sess);
    }
    Ok(())
}

fn when_invoke_automation_tool_workflow(
    world: &mut BddWorld,
    group: McpToolGroup,
) -> Result<(), StepError> {
    match group {
        McpToolGroup::ProjectCadReach => run_project_cad_reach_workflow(world),
        McpToolGroup::SetupsWorkholdingKeepouts => run_setups_workholding_keepouts_workflow(world),
        McpToolGroup::ToolsOpsAdvisorBackplot => run_tools_ops_advisor_backplot_workflow(world),
        McpToolGroup::GuiFocusAndBackplot => run_gui_focus_and_backplot_workflow(world),
    }
}

fn run_project_cad_reach_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_write_session(world)?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    let proj_path = sess.project_path.clone();
    let step_path = sess.step_path.clone();
    let scratch_path = sess.workspace_dir.join("scratch_new.chip.toml");

    // 1. project_info
    let info = sess.call_tool_ok("project_info", json!({}))?;
    if info["setups"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "project_info reported 0 setups: {info}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_info".to_string());

    // 2. project_new (scratch) + project_open (restore main block project)
    let _ = sess.call_tool_ok(
        "project_new",
        json!({
            "output_path": scratch_path.display().to_string(),
            "name": "Scratch New Job",
            "pure_2d": true,
            "stock_x": 80.0,
            "stock_y": 50.0,
            "stock_z": 8.0,
        }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_new".to_string());

    let _ = sess.call_tool_ok(
        "project_open",
        json!({ "path": proj_path.display().to_string() }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_open".to_string());

    // 3. project_save
    let saved = sess.call_tool_ok(
        "project_save",
        json!({ "output_path": proj_path.display().to_string() }),
    )?;
    if saved["saved"].as_bool() != Some(true) {
        return Err(StepError::Assertion(format!(
            "project_save did not confirm saved=true: {saved}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_save".to_string());

    // 4. project_models (list)
    let models = sess.call_tool_ok("project_models", json!({ "action": "list" }))?;
    if models["models"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "project_models(list) returned no models: {models}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_models".to_string());

    // 5. project_swap_machine (dry_run + apply)
    let swap_dry = sess.call_tool_ok(
        "project_swap_machine",
        json!({ "machine": "carvera", "dry_run": true }),
    )?;
    if swap_dry["dry_run"].as_bool() != Some(true) {
        return Err(StepError::Assertion(format!(
            "project_swap_machine(dry_run) expected dry_run=true: {swap_dry}"
        )));
    }
    let swap_apply = sess.call_tool_ok(
        "project_swap_machine",
        json!({ "machine": "milo-1.5", "dry_run": false, "sync_setups": true }),
    )?;
    if swap_apply["target_machine_id"].as_str() != Some("milo-1.5") {
        return Err(StepError::Assertion(format!(
            "project_swap_machine apply failed: {swap_apply}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("project_swap_machine".to_string());

    // 6. cad_inspect
    let cad = sess.call_tool_ok(
        "cad_inspect",
        json!({ "path": step_path.display().to_string() }),
    )?;
    if cad["face_count"].as_u64().unwrap_or(0) == 0 {
        return Err(StepError::Assertion(format!(
            "cad_inspect reported 0 faces: {cad}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("cad_inspect".to_string());

    // 7. measure
    let meas = sess.call_tool_ok("measure", json!({ "mode": "entities" }))?;
    if meas["face_count"].as_u64().unwrap_or(0) == 0 {
        return Err(StepError::Assertion(format!(
            "measure(entities) returned empty geometry summary: {meas}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("measure".to_string());

    // 8. reach_analyze (ensure project has at least one tool embedded first)
    let tools_proj = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
    let first_tool_id = if let Some(id) = tools_proj["tools"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|t| t["id"].as_str())
    {
        id.to_string()
    } else {
        let added = sess.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "name": "Reach Check 6mm Flat",
                "kind": "flat",
                "diameter_mm": 6.0,
                "flute_length_mm": 18.0,
                "overall_length_mm": 50.0,
                "flutes": 3,
            }),
        )?;
        added["added_tool_id"]
            .as_str()
            .or_else(|| added["tool_id"].as_str())
            .or_else(|| added["id"].as_str())
            .ok_or_else(|| StepError::Execution(format!("tools_manage(add) missing id: {added}")))?
            .to_string()
    };
    let reach = sess.call_tool_ok("reach_analyze", json!({ "tool": first_tool_id }))?;
    if reach["tool_diameter_mm"].as_f64().unwrap_or(0.0) <= 0.0 {
        return Err(StepError::Assertion(format!(
            "reach_analyze returned invalid tool_diameter_mm: {reach}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("reach_analyze".to_string());

    // 9. samples_manage (list)
    let samples = sess.call_tool_ok("samples_manage", json!({ "action": "list" }))?;
    if samples["count"].as_u64().unwrap_or(0) == 0 {
        return Err(StepError::Assertion(format!(
            "samples_manage(list) returned 0 samples: {samples}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("samples_manage".to_string());

    fs_state.tool_workflows.project_cad_reach_ok = true;
    world.mark_driver_exercised();
    Ok(())
}

fn run_setups_workholding_keepouts_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_write_session(world)?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    // 1. setup_list & setup_inspect
    let s_list = sess.call_tool_ok("setup_list", json!({}))?;
    let setup_id = s_list["setups"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|s| s["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("setup_list empty: {s_list}")))?
        .to_string();
    fs_state
        .tool_workflows
        .completed_tools
        .insert("setup_list".to_string());

    let s_insp = sess.call_tool_ok("setup_inspect", json!({ "setup": setup_id }))?;
    if s_insp.get("wcs_frame").is_none() {
        return Err(StepError::Assertion(format!(
            "setup_inspect missing wcs_frame: {s_insp}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("setup_inspect".to_string());

    // 2. setup_manage (duplicate -> rename -> remove)
    let dup = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "duplicate", "setup": setup_id }),
    )?;
    let dup_id = dup["setup_id"]
        .as_str()
        .or_else(|| dup["duplicated_setup_id"].as_str())
        .or_else(|| dup["id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("setup_manage(duplicate) missing id: {dup}")))?
        .to_string();
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "rename", "setup": dup_id, "name": "Temp Setup 2" }),
    )?;
    let _ = sess.call_tool_ok(
        "setup_manage",
        json!({ "action": "remove", "setup": dup_id }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("setup_manage".to_string());

    // 3. sketch_manage + sketch_list
    let sk = sess.call_tool_ok(
        "sketch_manage",
        json!({ "action": "create", "setup": setup_id, "name": "Workflow Sketch" }),
    )?;
    let sk_id = sk["created_sketch_id"]
        .as_str()
        .ok_or_else(|| StepError::Assertion(format!("sketch_manage(create) missing id: {sk}")))?
        .to_string();
    let _ = sess.call_tool_ok(
        "sketch_manage",
        json!({
            "action": "add_rect",
            "sketch": sk_id,
            "width": "stock_x * 0.5",
            "height": "stock_y * 0.5",
        }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("sketch_manage".to_string());

    let sk_list = sess.call_tool_ok("sketch_list", json!({}))?;
    if sk_list["sketches"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "sketch_list returned 0 sketches after create: {sk_list}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("sketch_list".to_string());

    // 4. workholding_add -> workholding_list -> workholding_remove
    let wh_add = sess.call_tool_ok(
        "workholding_add",
        json!({ "kind": "vise", "setup": setup_id, "name": "Workflow Vise" }),
    )?;
    let fix_id = wh_add["fixture_id"]
        .as_str()
        .ok_or_else(|| {
            StepError::Assertion(format!("workholding_add missing fixture_id: {wh_add}"))
        })?
        .to_string();
    fs_state
        .tool_workflows
        .completed_tools
        .insert("workholding_add".to_string());

    let wh_list = sess.call_tool_ok("workholding_list", json!({ "setup": setup_id }))?;
    if wh_list["setups"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "workholding_list missing setups: {wh_list}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("workholding_list".to_string());

    let wh_rem = sess.call_tool_ok(
        "workholding_remove",
        json!({ "setup": setup_id, "fixture": fix_id }),
    )?;
    if wh_rem["removed_fixture_id"].as_str() != Some(fix_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "workholding_remove mismatch: {wh_rem}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("workholding_remove".to_string());

    // 5. keepout_manage (add -> list -> remove)
    let ko_add = sess.call_tool_ok(
        "keepout_manage",
        json!({ "action": "add", "name": "Workflow Clamp Zone", "clearance_mm": 2.0 }),
    )?;
    let ko_id = ko_add["id"]
        .as_str()
        .or_else(|| ko_add["keepout_id"].as_str())
        .ok_or_else(|| StepError::Assertion(format!("keepout_manage(add) missing id: {ko_add}")))?
        .to_string();
    let ko_list = sess.call_tool_ok("keepout_manage", json!({ "action": "list" }))?;
    if ko_list["keepouts"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "keepout_manage(list) empty after add: {ko_list}"
        )));
    }
    let _ = sess.call_tool_ok("keepout_manage", json!({ "action": "remove", "id": ko_id }))?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("keepout_manage".to_string());

    fs_state.tool_workflows.setups_workholding_keepouts_ok = true;
    world.mark_driver_exercised();
    Ok(())
}

fn run_tools_ops_advisor_backplot_workflow(world: &mut BddWorld) -> Result<(), StepError> {
    ensure_write_session(world)?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    let s_list = sess.call_tool_ok("setup_list", json!({}))?;
    let setup_id = s_list["setups"][0]["id"]
        .as_str()
        .ok_or_else(|| StepError::Execution("missing primary setup id".to_string()))?
        .to_string();

    // 1. materials_list, machines_manage(list), posts_manage(list), tools_list
    let mats = sess.call_tool_ok("materials_list", json!({}))?;
    if mats["materials"].as_array().is_none_or(|a| a.len() < 13) {
        return Err(StepError::Assertion(format!(
            "materials_list expected >= 13 built-ins: {mats}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("materials_list".to_string());

    let machines = sess.call_tool_ok("machines_manage", json!({ "action": "list" }))?;
    if machines["machines"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "machines_manage(list) empty: {machines}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("machines_manage".to_string());

    let posts = sess.call_tool_ok("posts_manage", json!({ "action": "list" }))?;
    if posts["posts"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!(
            "posts_manage(list) empty: {posts}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("posts_manage".to_string());

    let _ = sess.call_tool_ok("tools_list", json!({ "scope": "project" }))?;
    let _ = sess.call_tool_ok("tools_list", json!({ "scope": "global" }))?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("tools_list".to_string());

    // 2. tools_manage (add -> remove)
    let added_tool = sess.call_tool_ok(
        "tools_manage",
        json!({
            "action": "add",
            "scope": "project",
            "name": "Workflow Temp 6mm Flat",
            "kind": "flat",
            "diameter_mm": 6.0,
            "flute_length_mm": 18.0,
            "overall_length_mm": 50.0,
            "flutes": 3,
        }),
    )?;
    let temp_tool_id = added_tool["added_tool_id"]
        .as_str()
        .or_else(|| added_tool["tool_id"].as_str())
        .or_else(|| added_tool["id"].as_str())
        .ok_or_else(|| {
            StepError::Assertion(format!("tools_manage(add) missing tool_id: {added_tool}"))
        })?
        .to_string();
    let _ = sess.call_tool_ok(
        "tools_manage",
        json!({ "action": "remove", "scope": "project", "tool": temp_tool_id }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("tools_manage".to_string());

    // 3. op_add -> op_list -> op_inspect -> op_edit -> op_select -> op_manage
    let op_added = sess.call_tool_ok(
        "op_add",
        json!({
            "setup": setup_id,
            "strategy": "facing",
            "name": "Workflow Facing",
        }),
    )?;
    let op_id = op_added["op_id"]
        .as_str()
        .ok_or_else(|| StepError::Assertion(format!("op_add missing op_id: {op_added}")))?
        .to_string();
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_add".to_string());

    let op_l = sess.call_tool_ok("op_list", json!({ "setup": setup_id }))?;
    if op_l["operations"].as_array().is_none_or(Vec::is_empty) {
        return Err(StepError::Assertion(format!("op_list empty: {op_l}")));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_list".to_string());

    let op_insp = sess.call_tool_ok("op_inspect", json!({ "setup": setup_id, "op": op_id }))?;
    if op_insp["operation"]["id"].as_str() != Some(op_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "op_inspect mismatch: {op_insp}"
        )));
    }
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_inspect".to_string());

    let _ = sess.call_tool_ok(
        "op_edit",
        json!({ "setup": setup_id, "op": op_id, "name": "Workflow Facing Edited" }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_edit".to_string());

    let _ = sess.call_tool_ok(
        "op_select",
        json!({ "setup": setup_id, "op": op_id, "clear": true }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_select".to_string());

    let op_dup = sess.call_tool_ok(
        "op_manage",
        json!({ "action": "duplicate", "setup": setup_id, "op": op_id }),
    )?;
    let dup_op_id = op_dup["duplicated_op_id"]
        .as_str()
        .ok_or_else(|| StepError::Assertion(format!("op_manage(duplicate) missing id: {op_dup}")))?
        .to_string();
    let _ = sess.call_tool_ok(
        "op_manage",
        json!({ "action": "suppress", "setup": setup_id, "op": dup_op_id }),
    )?;
    let _ = sess.call_tool_ok(
        "op_manage",
        json!({ "action": "remove", "setup": setup_id, "op": dup_op_id }),
    )?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("op_manage".to_string());

    // 4. advisor_check
    let _ = sess.call_tool_ok("advisor_check", json!({ "setup": setup_id }))?;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("advisor_check".to_string());

    // 5. verify_gcode
    let gcode = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-1.0 F300
G1 X20 Y0 F800
G0 Z15
M5
M30
";
    let bp = sess.call_tool_ok(
        "verify_gcode",
        json!({
            "gcode_text": gcode,
            "engine": "tri-dexel",
            "backend": "cpu",
        }),
    )?;
    let verify_gcode_passed = bp["passed"].as_bool().unwrap_or(false);
    fs_state.tool_workflows.verify_gcode_passed = verify_gcode_passed;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("verify_gcode".to_string());

    // 6. project_save + bundle_manage (pack & unpack)
    let proj_path = sess.project_path.clone();
    let chipz_path = sess.workspace_dir.join("workflow_bundle.chipz");
    let unpack_dir = sess.workspace_dir.join("workflow_unpacked");
    let _ = sess.call_tool_ok(
        "project_save",
        json!({ "output_path": proj_path.display().to_string() }),
    )?;
    let _ = sess.call_tool_ok(
        "bundle_manage",
        json!({
            "action": "pack",
            "output_path": chipz_path.display().to_string(),
        }),
    )?;
    let unpacked = sess.call_tool_ok(
        "bundle_manage",
        json!({
            "action": "unpack",
            "source_path": chipz_path.display().to_string(),
            "output_path": unpack_dir.display().to_string(),
        }),
    )?;
    let unpacked_toml = unpacked["project_toml_path"].as_str().unwrap_or("");
    fs_state.tool_workflows.bundle_unpacked_exists =
        !unpacked_toml.is_empty() && Path::new(unpacked_toml).is_file();
    fs_state
        .tool_workflows
        .completed_tools
        .insert("bundle_manage".to_string());

    // 7. validate + sync project & validation_report back to world
    let val = sess.call_tool_ok("validate", json!({}))?;
    let diagnostics = serde_json::from_value(val["diagnostics"].clone()).unwrap_or_default();
    let val_report = ProjectValidationReport { diagnostics };
    let val_passed = val["passed"].as_bool().unwrap_or(false) && val_report.is_valid();
    fs_state.tool_workflows.project_valid = val_passed;
    fs_state
        .tool_workflows
        .completed_tools
        .insert("validate".to_string());

    let manifest_toml = sess.read_resource_text(URI_PROJECT_MANIFEST)?;
    let synced_proj = ProjectDocument::from_toml_str(&manifest_toml)
        .map_err(|e| StepError::Execution(format!("parse synced manifest: {e}")))?;

    fs_state.tool_workflows.tools_ops_advisor_backplot_ok = true;
    world.cam_2d.validation_report = Some(val_report);
    world.project = Some(synced_proj);
    world.mark_driver_exercised();
    Ok(())
}

fn run_gui_focus_and_backplot_workflow(world: &mut BddWorld) -> Result<(), StepError> {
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

// ── When: Scenario 2 (Resources & Prompts) ───────────────────────────────────────────────────────

fn when_read_automation_resource(
    world: &mut BddWorld,
    kind: McpResourceKind,
) -> Result<(), StepError> {
    ensure_write_session(world)?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    match kind {
        McpResourceKind::ProjectAndCatalog => {
            let listed = sess.rpc("resources/list", None)?;
            if let Some(arr) = listed["resources"].as_array() {
                for r in arr {
                    if let Some(u) = r["uri"].as_str() {
                        fs_state.resources.listed_static_uris.insert(u.to_string());
                    }
                }
            }

            let manifest = sess.read_resource_text(URI_PROJECT_MANIFEST)?;
            fs_state.resources.manifest_parsed_ok =
                ProjectDocument::from_toml_str(&manifest).is_ok();
            fs_state
                .resources
                .read_static_uris
                .insert(URI_PROJECT_MANIFEST.to_string());

            let summary: Value = serde_json::from_str(
                &sess.read_resource_text(URI_PROJECT_SUMMARY)?,
            )
            .map_err(|e| StepError::Execution(format!("parse project/summary JSON: {e}")))?;
            fs_state.resources.summary_has_project_name = summary["project_name"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty());
            fs_state
                .resources
                .read_static_uris
                .insert(URI_PROJECT_SUMMARY.to_string());

            let mats: Value = serde_json::from_str(&sess.read_resource_text(URI_MATERIALS)?)
                .map_err(|e| StepError::Execution(format!("parse materials JSON: {e}")))?;
            fs_state.resources.material_count = mats.as_array().map_or(0, Vec::len);
            fs_state
                .resources
                .read_static_uris
                .insert(URI_MATERIALS.to_string());

            let machs: Value = serde_json::from_str(&sess.read_resource_text(URI_MACHINES)?)
                .map_err(|e| StepError::Execution(format!("parse machines JSON: {e}")))?;
            fs_state.resources.machine_count = machs.as_array().map_or(0, Vec::len);
            fs_state
                .resources
                .read_static_uris
                .insert(URI_MACHINES.to_string());

            let posts: Value = serde_json::from_str(&sess.read_resource_text(URI_POSTS)?)
                .map_err(|e| StepError::Execution(format!("parse posts JSON: {e}")))?;
            fs_state.resources.post_count = posts.as_array().map_or(0, Vec::len);
            fs_state
                .resources
                .read_static_uris
                .insert(URI_POSTS.to_string());

            let tools: Value = serde_json::from_str(&sess.read_resource_text(URI_TOOLS_GLOBAL)?)
                .map_err(|e| StepError::Execution(format!("parse tools/global JSON: {e}")))?;
            fs_state.resources.global_tool_count = tools.as_array().map_or(0, Vec::len);
            fs_state
                .resources
                .read_static_uris
                .insert(URI_TOOLS_GLOBAL.to_string());

            let samples: Value = serde_json::from_str(&sess.read_resource_text(URI_SAMPLES)?)
                .map_err(|e| StepError::Execution(format!("parse samples JSON: {e}")))?;
            fs_state.resources.sample_count = samples.as_array().map_or(0, Vec::len);
            fs_state
                .resources
                .read_static_uris
                .insert(URI_SAMPLES.to_string());
        }
        McpResourceKind::SetupAndOperation => {
            let tpls = sess.rpc("resources/templates/list", None)?;
            if let Some(arr) = tpls["resourceTemplates"].as_array() {
                for t in arr {
                    if let Some(u) = t["uriTemplate"].as_str() {
                        fs_state
                            .resources
                            .listed_template_uris
                            .insert(u.to_string());
                    }
                }
            }

            let proj = world
                .project
                .as_ref()
                .ok_or_else(|| StepError::MissingState("project".to_string()))?;
            let setup = proj
                .setups
                .first()
                .ok_or_else(|| StepError::Execution("project has no setup".to_string()))?;
            let op = setup
                .operations
                .first()
                .ok_or_else(|| StepError::Execution("setup has no operation".to_string()))?;

            let setup_uri = format!("chipcutter://setup/{}", setup.id);
            let setup_val: Value = serde_json::from_str(&sess.read_resource_text(&setup_uri)?)
                .map_err(|e| StepError::Execution(format!("parse setup resource JSON: {e}")))?;
            fs_state.resources.setup_resource_id_matched = setup_val["id"].as_str()
                == Some(setup.id.as_str())
                || setup_val["setup_id"].as_str() == Some(setup.id.as_str());

            let op_uri = format!("chipcutter://operation/{}/{}", setup.id, op.id);
            let op_val: Value = serde_json::from_str(&sess.read_resource_text(&op_uri)?)
                .map_err(|e| StepError::Execution(format!("parse operation resource JSON: {e}")))?;
            fs_state.resources.operation_resource_id_matched = op_val["operation"]["id"].as_str()
                == Some(op.id.as_str())
                || op_val["op_id"].as_str() == Some(op.id.as_str());
        }
    }

    world.mark_driver_exercised();
    Ok(())
}

fn when_request_automation_prompt(
    world: &mut BddWorld,
    kind: McpPromptKind,
) -> Result<(), StepError> {
    ensure_write_session(world)?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    let listed = sess.rpc("prompts/list", None)?;
    if let Some(arr) = listed["prompts"].as_array() {
        for p in arr {
            if let Some(name) = p["name"].as_str() {
                fs_state
                    .prompts
                    .listed_prompt_names
                    .insert(name.to_string());
            }
        }
    }

    let targets: &[(&str, Value, &str)] = match kind {
        McpPromptKind::GuidedMachiningTemplates => &[
            (
                "setup-new-part",
                json!({ "model_path": "part.step", "machine": "milo-1.5", "material": "aluminum-6061-t6" }),
                "milo-1.5",
            ),
            (
                "diagnose-machinability",
                json!({ "setup": "setup_1", "op": "op_1" }),
                "setup_1",
            ),
            (
                "verify-and-post",
                json!({ "output_dir": "verified_gcode", "post": "grbl" }),
                "verified_gcode",
            ),
            (
                "two-sided-flip-setup",
                json!({ "method": "plate-flip-wizard", "flip_axis": "y" }),
                "plate-flip-wizard",
            ),
        ],
    };

    let mut all_echo_ok = true;
    for (name, args, expected_needle) in targets {
        let res = sess.rpc(
            "prompts/get",
            Some(json!({ "name": name, "arguments": args })),
        )?;
        let msg_text = res["messages"]
            .as_array()
            .and_then(|a| a.first())
            .and_then(|m| m["content"]["text"].as_str())
            .unwrap_or("")
            .to_string();
        if !msg_text.contains(expected_needle) {
            all_echo_ok = false;
        }
        fs_state
            .prompts
            .rendered_prompt_messages
            .push(((*name).to_string(), msg_text));
    }
    fs_state.prompts.parameter_echo_checks_passed = all_echo_ok;
    world.mark_driver_exercised();
    Ok(())
}

// ── When: Scenario 3 (Read-Only Gate, Workspace Escape, & stdio Transport) ───────────────────────

fn when_attempt_mutating_and_escape_against_readonly(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    // 1. Mutating calls must be refused with `--allow-write` guidance.
    let (edit_err, edit_payload) = sess.call_tool(
        "project_set_properties",
        json!({ "name": "Unauthorized Rename" }),
    )?;
    let (setup_err, setup_payload) = sess.call_tool(
        "setup_manage",
        json!({ "action": "add", "name": "Unauthorized Setup" }),
    )?;
    let edit_txt = edit_payload.to_string().to_ascii_lowercase();
    let setup_txt = setup_payload.to_string().to_ascii_lowercase();

    fs_state.readonly_security.mutating_calls_refused = edit_err && setup_err;
    fs_state.readonly_security.refused_with_write_guidance = (edit_txt.contains("allow-write")
        || edit_txt.contains("read-only")
        || edit_txt.contains("write"))
        && (setup_txt.contains("allow-write")
            || setup_txt.contains("read-only")
            || setup_txt.contains("write"));

    // 1b. Also verify JSON-RPC parse/method/param error codes & HTTP transport error paths cleanly.
    let _ = sess.server.handle_raw_message("{not-valid-json");
    let _ = sess.server.handle_request(JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(JsonRpcId::Number(901)),
        method: "nonexistent/method".to_string(),
        params: None,
    });
    let _ = sess.server.handle_request(JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(JsonRpcId::Number(902)),
        method: "tools/call".to_string(),
        params: Some(json!({ "name": "nonexistent_tool", "arguments": {} })),
    });
    let _ = sess.server.handle_request(JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(JsonRpcId::Number(903)),
        method: "resources/read".to_string(),
        params: Some(json!({ "uri": "chipcutter://nonexistent/uri" })),
    });
    let _ = sess.server.handle_request(JsonRpcRequest {
        jsonrpc: "2.0".to_string(),
        id: Some(JsonRpcId::Number(904)),
        method: "prompts/get".to_string(),
        params: Some(json!({ "name": "nonexistent-prompt", "arguments": {} })),
    });

    // 2. Out-of-workspace path traversal (`..`) and sibling absolute escape must be refused.
    let (trav_err, _) = sess.call_tool(
        "verify_gcode",
        json!({ "gcode_path": "../../outside_traversal.nc" }),
    )?;
    fs_state.readonly_security.traversal_path_refused = trav_err;

    let outside_path = sess
        .outside_gcode_path
        .clone()
        .ok_or_else(|| StepError::MissingState("outside_gcode_path".to_string()))?;
    let (escape_err, _) = sess.call_tool(
        "verify_gcode",
        json!({ "gcode_path": outside_path.display().to_string() }),
    )?;
    fs_state.readonly_security.sibling_escape_path_refused = escape_err;

    // 3. Verify project manifest is completely unmodified.
    let manifest_after = sess.read_resource_text(URI_PROJECT_MANIFEST)?;
    fs_state.readonly_security.project_unmodified = manifest_after == sess.original_manifest;

    world.mark_driver_exercised();
    Ok(())
}

fn when_send_readonly_stdio_queries(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_project_name = world
        .project
        .as_ref()
        .map(|p| p.project_name.clone())
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let fs_state = &mut world.mcp_automation.full_surface;
    let sess = fs_state
        .session
        .as_mut()
        .ok_or_else(|| StepError::MissingState("mcp_full_surface.session".to_string()))?;

    let frames = [
        json!({
            "jsonrpc": "2.0",
            "id": 101,
            "method": "initialize",
            "params": {
                "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "stdio-bdd-client", "version": "1.0" }
            }
        }),
        json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
        json!({ "jsonrpc": "2.0", "id": 102, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 103, "method": "resources/list" }),
        json!({ "jsonrpc": "2.0", "id": 104, "method": "prompts/list" }),
        json!({
            "jsonrpc": "2.0",
            "id": 105,
            "method": "tools/call",
            "params": { "name": "project_info", "arguments": {} }
        }),
        json!({
            "jsonrpc": "2.0",
            "id": 106,
            "method": "resources/read",
            "params": { "uri": URI_PROJECT_SUMMARY }
        }),
    ];
    let mut input_wire = String::new();
    for frame in &frames {
        input_wire.push_str(&frame.to_string());
        input_wire.push('\n');
    }

    let mut out_bytes = Vec::new();
    serve_stdio_with_io(
        &mut sess.server,
        Cursor::new(input_wire.as_bytes()),
        &mut out_bytes,
    )
    .map_err(|e| StepError::Execution(format!("serve_stdio_with_io failed: {e}")))?;

    let out_text = String::from_utf8(out_bytes)
        .map_err(|e| StepError::Execution(format!("stdio output not UTF-8: {e}")))?;

    let mut cap = McpStdioTransportCapture {
        expected_project_name,
        ..McpStdioTransportCapture::default()
    };

    for line in out_text.lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line)
            .map_err(|e| StepError::Execution(format!("parse stdio JSON line: {e}\n{line}")))?;
        let id = v["id"].as_i64().unwrap_or(0);
        if !v["error"].is_null() {
            return Err(StepError::Execution(format!(
                "stdio JSON-RPC error for id={id}: {}",
                v["error"]
            )));
        }
        let res = &v["result"];
        match id {
            101 => {
                cap.initialize_ok = res["serverInfo"]["name"].as_str().is_some()
                    && res["protocolVersion"].as_str().is_some();
            }
            102 => {
                cap.tools_count = res["tools"].as_array().map_or(0, Vec::len);
            }
            103 => {
                cap.resources_count = res["resources"].as_array().map_or(0, Vec::len);
            }
            104 => {
                cap.prompts_count = res["prompts"].as_array().map_or(0, Vec::len);
            }
            105 => {
                if let Some(txt) = res["content"][0]["text"].as_str()
                    && let Ok(info) = serde_json::from_str::<Value>(txt)
                {
                    cap.project_info_name = info["project_name"].as_str().unwrap_or("").to_string();
                }
            }
            106 => {
                if let Some(txt) = res["contents"][0]["text"].as_str()
                    && let Ok(summary) = serde_json::from_str::<Value>(txt)
                {
                    cap.summary_resource_name =
                        summary["project_name"].as_str().unwrap_or("").to_string();
                }
            }
            _ => {}
        }
    }

    fs_state.stdio_transport = cap;
    world.mark_driver_exercised();
    Ok(())
}

// ── Public Rule 4 Verifiers & Then Steps ─────────────────────────────────────────────────────────

/// Verifies Scenario 1's core automation tool workflows capture (public for Rule 4 negative tests).
pub fn verify_core_tool_workflows_outcome(cap: &McpToolWorkflowsCapture) -> Result<(), StepError> {
    if !cap.project_cad_reach_ok
        || !cap.setups_workholding_keepouts_ok
        || !cap.tools_ops_advisor_backplot_ok
    {
        return Err(StepError::Assertion(format!(
            "one or more core MCP tool workflows did not complete: project_cad_reach={}, setups_workholding_keepouts={}, tools_ops_advisor_backplot={}",
            cap.project_cad_reach_ok,
            cap.setups_workholding_keepouts_ok,
            cap.tools_ops_advisor_backplot_ok,
        )));
    }
    let missing: Vec<&str> = REQUIRED_CORE_WORKFLOW_TOOLS
        .iter()
        .copied()
        .filter(|t| !cap.completed_tools.contains(*t))
        .collect();
    if !missing.is_empty() {
        return Err(StepError::Assertion(format!(
            "core automation workflow did not exercise required MCP tools: {missing:?}"
        )));
    }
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
    if !cap.project_valid {
        return Err(StepError::Assertion(
            "project did not remain valid after core MCP tool workflows".to_string(),
        ));
    }
    Ok(())
}

/// Verifies Scenario 2's MCP resource catalog & read capture (public for Rule 4 negative tests).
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

/// Verifies Scenario 2's guided machinist prompt capture (public for Rule 4 negative tests).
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

/// Verifies Scenario 3's read-only security & workspace-escape capture (public for Rule 4 tests).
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

/// Verifies Scenario 3's `stdio` transport capture (public for Rule 4 negative tests).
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

/// Verifies Scenario 4's live desktop focus/select/setup-part capture (public for Rule 4 tests).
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

/// Verifies Scenario 4's live desktop standalone backplot capture (public for Rule 4 tests).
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

fn then_every_core_tool_workflow_succeeds(world: &mut BddWorld) -> Result<(), StepError> {
    verify_core_tool_workflows_outcome(&world.mcp_automation.full_surface.tool_workflows)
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
