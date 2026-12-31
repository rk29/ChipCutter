//! [`McpDriver`] — 4th BDD behavioral driver executing all non-GUI ChipCutter workflows over
//! real JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>` (`tools/call`, `resources/read`, `prompts/get`)
//! inside isolated temporary disk workspaces.

mod analysis_guards;
mod authoring_and_resources;
mod bundle_sketch_mesh_ops;
mod cad_topology_picking_ops;
mod cad_vector;
mod cam_config_commands_ops;
mod cam_ops;
mod cross_surface_parity_ops;
mod edge_coverage;
mod full_surface;
mod http_sessions;
mod json_dto;
mod lifecycle_commands_ops;
mod mcp_automation;
mod measurement_queries_ops;
mod mesh_features_vcarve_ops;
mod models_persistence_commands_ops;
mod nesting_patterns_ops;
mod orientation_workholding;
mod part_placement_ops;
mod portable_profiles_ops;
mod project_tools_sketch_commands_ops;
mod sim_post_bundle;
mod surface_command_parity_ops;
mod tapered_cutters_ops;
mod tier3_surface_edits;
mod workholding;
mod workholding_placement_commands_ops;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::CadDocument;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcRequest, McpDispatchOutcome, McpServer,
    catalog::resources::URI_PROJECT_MANIFEST,
};
use chip_project::{ProjectDocument, ToolpathCache};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    driver::{
        BddDriver, DriverKind, DriverReloadOutcome, TempWorkspacePool, not_applicable, unsupported,
    },
    registry::StepError,
};

/// In-process JSON-RPC 2.0 MCP driver invoking `McpServer::handle_request` against
/// `HeadlessMcpBackend` inside isolated temporary workspaces.
#[derive(Default)]
pub struct McpDriver {
    workspaces: TempWorkspacePool,
    active_http: Option<http_sessions::LiveLoopbackMcpHttp>,
    pub(super) seed_dir: Option<PathBuf>,
    pub(super) last_sim_session: Option<McpSession>,
}

impl std::fmt::Debug for McpDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpDriver")
            .field("workspaces", &self.workspaces)
            .field("has_active_http", &self.active_http.is_some())
            .field("has_last_sim_session", &self.last_sim_session.is_some())
            .finish()
    }
}

/// Active JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>` session initialized with handshake.
pub(super) struct McpSession {
    server: McpServer<HeadlessMcpBackend>,
    next_id: i64,
}

impl McpSession {
    /// Starts a fresh initialized `McpServer<HeadlessMcpBackend>` session.
    pub(super) fn start(
        initial_project: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> Result<Self, StepError> {
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project,
            config_dir,
        })
        .map_err(|e| StepError::Execution(format!("init HeadlessMcpBackend: {e}")))?;
        let mut session = Self {
            server: McpServer::new(backend),
            next_id: 1,
        };
        let _ = session.rpc_ok(
            "initialize",
            json!({ "protocolVersion": "2025-11-25", "clientInfo": { "name": "chip-bdd-mcp-driver", "version": "1.0.0" } }),
        )?;
        let notif: JsonRpcRequest = serde_json::from_value(
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        )
        .map_err(|e| StepError::Execution(format!("build initialized notification: {e}")))?;
        let _ = session.server.handle_request(notif);
        Ok(session)
    }

    /// Sends a JSON-RPC 2.0 request and returns `result`, failing on protocol errors.
    pub(super) fn rpc_ok(&mut self, method: &str, params: Value) -> Result<Value, StepError> {
        let id = self.next_id;
        self.next_id += 1;
        let req: JsonRpcRequest = serde_json::from_value(
            json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }),
        )
        .map_err(|e| StepError::Execution(format!("build JSON-RPC '{method}': {e}")))?;
        match self.server.handle_request(req) {
            McpDispatchOutcome::Response(resp) => {
                if let Some(err) = resp.error {
                    return Err(StepError::Execution(format!(
                        "JSON-RPC '{method}' error ({}): {}",
                        err.code, err.message
                    )));
                }
                resp.result.ok_or_else(|| {
                    StepError::Execution(format!("JSON-RPC '{method}' returned empty result"))
                })
            }
            McpDispatchOutcome::NotificationAccepted => Err(StepError::Execution(format!(
                "JSON-RPC '{method}' unexpectedly treated as notification"
            ))),
        }
    }

    /// Invokes an MCP tool and returns `(is_error, parsed_json_or_string)`.
    pub(super) fn call_tool(
        &mut self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<(bool, Value), StepError> {
        let res = self.rpc_ok(
            "tools/call",
            json!({ "name": tool_name, "arguments": arguments }),
        )?;
        let is_err = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
        let text = res
            .get("content")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "MCP tool '{tool_name}' missing content[0].text in response: {res}"
                ))
            })?;
        let parsed =
            serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
        Ok((is_err, parsed))
    }

    /// Invokes an MCP tool and requires `isError == false`.
    pub(super) fn call_tool_ok(
        &mut self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<Value, StepError> {
        let (is_err, payload) = self.call_tool(tool_name, arguments)?;
        if is_err {
            return Err(StepError::Execution(format!(
                "MCP tool '{tool_name}' failed: {}",
                error_payload_text(&payload)
            )));
        }
        Ok(payload)
    }

    /// Invokes an MCP tool, requires `isError == false`, and deserializes payload as `T`.
    pub(super) fn call_tool_typed<T: DeserializeOwned>(
        &mut self,
        tool_name: &str,
        arguments: Value,
    ) -> Result<T, StepError> {
        let val = self.call_tool_ok(tool_name, arguments)?;
        serde_json::from_value(val.clone()).map_err(|e| {
            StepError::Execution(format!(
                "deserialize MCP tool '{tool_name}' payload: {e}\npayload: {val}"
            ))
        })
    }

    /// Reads an MCP resource URI via `resources/read` and returns its text body.
    pub(super) fn read_resource_text(&mut self, uri: &str) -> Result<String, StepError> {
        let res = self.rpc_ok("resources/read", json!({ "uri": uri }))?;
        res.get("contents")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("text"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .ok_or_else(|| {
                StepError::Execution(format!(
                    "MCP resource '{uri}' missing contents[0].text: {res}"
                ))
            })
    }

    /// Reads a JSON MCP resource URI and deserializes it as `T`.
    pub(super) fn read_resource_json<T: DeserializeOwned>(
        &mut self,
        uri: &str,
    ) -> Result<T, StepError> {
        let text = self.read_resource_text(uri)?;
        serde_json::from_str(&text)
            .map_err(|e| StepError::Execution(format!("parse MCP resource '{uri}' JSON: {e}")))
    }

    /// Reads the live mutated `ProjectDocument` back through `chipcutter://project/manifest`.
    pub(super) fn read_project_manifest(&mut self) -> Result<ProjectDocument, StepError> {
        let toml_text = self.read_resource_text(URI_PROJECT_MANIFEST)?;
        ProjectDocument::from_toml_str(&toml_text).map_err(|e| {
            StepError::Execution(format!("parse chipcutter://project/manifest TOML: {e}"))
        })
    }
}

pub(super) fn error_payload_text(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

impl McpDriver {
    /// Creates a new `McpDriver` with an empty scoped temp workspace pool.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub(super) fn alloc_workspace(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        self.workspaces.alloc_dir(prefix)
    }

    pub(super) fn alloc_config_dir(&mut self, prefix: &str) -> Result<PathBuf, StepError> {
        let dir = self.alloc_workspace(prefix)?;
        let cfg = dir.join("cfg");
        std::fs::create_dir_all(&cfg)
            .map_err(|e| StepError::Execution(format!("create MCP config_dir: {e}")))?;
        Ok(cfg)
    }

    pub(super) fn write_project_and_models(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<(PathBuf, PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;
        if let Some(files) = extra_model_files {
            for (rel_path, bytes) in files {
                if !chip_project::is_builtin_asset_uri(rel_path) {
                    TempWorkspacePool::write_file(&dir, rel_path, bytes)?;
                }
            }
        }
        if let Some((model_name, bytes)) = model_bytes {
            let model_rel = project
                .primary_part_model()
                .map_or(model_name, |m| m.path.as_str());
            if !chip_project::is_builtin_asset_uri(model_rel) {
                TempWorkspacePool::write_file(&dir, model_rel, bytes)?;
            }
        }
        let proj_path = dir.join("job.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save temp MCP project: {e}")))?;
        Ok((dir, proj_path, cfg_dir))
    }

    pub(super) fn write_project_and_optional_model(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf, PathBuf), StepError> {
        self.write_project_and_models(prefix, project, model_bytes, None)
    }

    /// Prepares a surface-testing MCP workspace (ensuring a fallback machined-plate STEP exists
    /// and updating the primary part model's path + SHA256) and returns
    /// `(dir, cfg_dir, proj_path, step_path)`.
    pub(super) fn prepare_surface_workspace_named(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        project_file_name: &str,
    ) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), StepError> {
        let dir = self.alloc_workspace(prefix)?;
        let cfg_dir = dir.join("_cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create MCP cfg_dir: {e}")))?;

        let mut proj_copy = project.clone();
        let step_rel = proj_copy
            .primary_part_model()
            .map(|m| m.path.clone())
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| "part.step".to_string());
        let step_bytes = match model_bytes {
            Some((_, b)) => b.to_vec(),
            None => chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("generate fallback STEP: {e}")))?
                .into_bytes(),
        };
        let step_path = TempWorkspacePool::write_file(&dir, &step_rel, &step_bytes)?;
        if let Some(m) = proj_copy.models.iter_mut().find(|m| m.role.is_part()) {
            m.path = step_rel;
            m.sha256 = chip_project::compute_sha256_hex(&step_bytes);
        }
        let proj_path = dir.join(project_file_name);
        proj_copy
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save MCP surface project: {e}")))?;
        Ok((dir, cfg_dir, proj_path, step_path))
    }

    pub(super) fn prepare_surface_workspace(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), StepError> {
        self.prepare_surface_workspace_named(prefix, project, model_bytes, "job.chip.toml")
    }

    /// Prepares a surface-testing MCP workspace (`job.chip.toml`) and returns
    /// `(dir, proj_path, step_path, session)`.
    pub(super) fn open_surface_session(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf, PathBuf, McpSession), StepError> {
        let (dir, cfg_dir, proj_path, step_path) =
            self.prepare_surface_workspace(prefix, project, model_bytes)?;
        let session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir))?;
        Ok((dir, proj_path, step_path, session))
    }

    /// Prepares an edge-coverage MCP workspace (`project.chip`) and returns
    /// `(dir, proj_path, session)`.
    pub(super) fn open_edge_session(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(PathBuf, PathBuf, McpSession), StepError> {
        let (dir, cfg_dir, proj_path, _step_path) =
            self.prepare_surface_workspace_named(prefix, project, model_bytes, "project.chip")?;
        let session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir))?;
        Ok((dir, proj_path, session))
    }

    /// Opens a config-only [`McpSession`] backed by `self.seed_dir/_cfg`.
    pub(super) fn open_seeded_config_session(
        &self,
        missing_label: &str,
    ) -> Result<(PathBuf, McpSession), StepError> {
        let dir = self
            .seed_dir
            .clone()
            .ok_or_else(|| StepError::MissingState(missing_label.to_string()))?;
        let session = McpSession::start(None, Some(dir.join("_cfg")))?;
        Ok((dir, session))
    }

    pub(super) fn open_session_for_project(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<(PathBuf, PathBuf, McpSession), StepError> {
        let (dir, proj_path, cfg_dir) =
            self.write_project_and_models(prefix, project, model_bytes, extra_model_files)?;
        let session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir))?;
        Ok((dir, proj_path, session))
    }

    /// Opens an isolated MCP session for `project` + `model_files`, calls `tool` with `args`,
    /// saves the project via `project_save`, reloads `.chip.toml`, restores unaffected op
    /// statuses from the tool's invalidation payload, updates `*project`, and returns the tool's
    /// JSON response.
    pub(super) fn call_mcp_project_mutation(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool: &str,
        args: Value,
    ) -> Result<Value, StepError> {
        let prev = crate::driver::json_dto_shared::snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        let resp = session.call_tool_ok(tool, args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project ({tool}): {e}")))?;
        crate::driver::json_dto_shared::restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &crate::driver::json_dto_shared::json_string_set(&resp, "invalidated_setup_ids"),
            &crate::driver::json_dto_shared::json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(resp)
    }

    /// Opens an isolated MCP session for `project` + `model_files`, calls `tool` expecting a
    /// structured error response, saves & reloads the on-disk project to verify untouched state,
    /// and returns `(rejected, error_message)`.
    pub(super) fn call_mcp_project_fault_probe(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool: &str,
        args: Value,
    ) -> Result<(bool, String), StepError> {
        let (_dir, proj_path, mut session) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        let (is_err, payload) = session.call_tool(tool, args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project fault ({tool}): {e}")))?;
        *project = reloaded;
        if is_err {
            Ok((true, error_payload_text(&payload)))
        } else {
            Ok((false, format!("unexpectedly succeeded: {payload}")))
        }
    }
}

pub(super) fn setup_id_at(
    project: &ProjectDocument,
    setup_idx: usize,
) -> Result<String, StepError> {
    project
        .setups
        .get(setup_idx)
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))
}

pub(super) fn require_model_bytes<'a>(
    model_bytes: Option<(&'a str, &'a [u8])>,
    action: &str,
) -> Result<(&'a str, &'a [u8]), StepError> {
    model_bytes
        .ok_or_else(|| unsupported(DriverKind::Mcp, format!("{action} (missing model bytes)")))
}

pub(super) fn require_project_model_bytes(
    project: &ProjectDocument,
    model_bytes: Option<(&str, &[u8])>,
    extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    action: &str,
) -> Result<(), StepError> {
    let has_disk_models = project
        .models
        .iter()
        .any(|m| !chip_project::is_builtin_asset_uri(&m.path));
    let has_any_bytes = model_bytes.is_some()
        || extra_model_files.is_some_and(|files| {
            files
                .keys()
                .any(|rel| !chip_project::is_builtin_asset_uri(rel))
        });
    if has_disk_models && !has_any_bytes {
        return Err(unsupported(
            DriverKind::Mcp,
            format!("{action} (missing model bytes for 3D project)"),
        ));
    }
    Ok(())
}

pub(super) fn machine_mcp_arg(
    dir: &Path,
    machine: &MachineDefinition,
    context: &str,
) -> Result<String, StepError> {
    if machine.is_builtin {
        Ok(machine.id.clone())
    } else {
        let path = dir.join(format!("{}.machine.toml", machine.id));
        export_machine_to_path(machine, &path)
            .map_err(|e| StepError::Execution(format!("export machine ({context}): {e}")))?;
        Ok(path.to_string_lossy().into_owned())
    }
}

impl BddDriver for McpDriver {
    crate::driver::delegates::delegate_bdd_driver_core!();

    fn kind(&self) -> DriverKind {
        DriverKind::Mcp
    }

    fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        Err(not_applicable(DriverKind::Mcp, action))
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Mcp, action))
    }

    crate::driver::delegates::delegate_fns! {
        fn set_setup_part_pose => set_setup_part_pose_impl(project: &mut ProjectDocument, setup_idx: usize, part_key: &chip_cad::PartKey, included: Option<bool>, transform: Option<chip_cam::SetupModelTransform>, model_files: &BTreeMap<String, Vec<u8>>) -> Result<(), StepError>;
        fn reload_project_model => reload_project_model_impl(project: &mut ProjectDocument, model_id: &str, v2_file_name: &str, v2_bytes: &[u8], model_files: &BTreeMap<String, Vec<u8>>) -> Result<DriverReloadOutcome, StepError>;
        fn mcp_run_surface_action => mcp_run_surface_action_impl(action: crate::driver::McpSurfaceAction, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>) -> Result<crate::driver::McpSurfaceActionCapture, StepError>;
        fn mcp_read_resources => mcp_read_resources_impl(kind: crate::steps::params::McpResourceKind, project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, acc: &mut crate::driver::McpResourcesCapture) -> Result<(), StepError>;
        fn mcp_get_guided_prompts => mcp_get_guided_prompts_impl(project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>) -> Result<crate::driver::McpPromptsCapture, StepError>;
        fn mcp_probe_workspace_escapes => mcp_probe_workspace_escapes_impl(project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>) -> Result<crate::driver::McpWorkspaceEscapeCapture, StepError>;
        fn mcp_run_stdio_queries => mcp_run_stdio_queries_impl(project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>) -> Result<crate::driver::McpStdioTransportCapture, StepError>;
        fn mcp_http_start_server => mcp_http_start_server_impl(project: &ProjectDocument, model_bytes: Option<(&str, &[u8])>, idle_ttl_ms: u64) -> Result<(), StepError>;
        fn mcp_http_connect_clients => mcp_http_connect_clients_impl(identities: &[(&str, Option<&str>, Option<&str>)]) -> Result<crate::driver::McpHttpMultiSessionCapture, StepError>;
        fn mcp_http_disconnect_session => mcp_http_disconnect_session_impl(session_id: &str, capture: &mut crate::driver::McpHttpMultiSessionCapture) -> Result<(), StepError>;
        fn mcp_http_expire_idle_session => mcp_http_expire_idle_session_impl(session_id: &str, original_client_name: &str, original_client_version: Option<&str>, wait_ms: u64) -> Result<crate::driver::McpHttpIdleExpiryCapture, StepError>;
        fn mcp_http_followup_expired_session => mcp_http_followup_expired_session_impl(session_id: &str, capture: &mut crate::driver::McpHttpIdleExpiryCapture) -> Result<(), StepError>;
        fn mcp_http_send_chunked_message => mcp_http_send_chunked_message_impl(expected_project_name: &str, capture: &mut crate::driver::McpHttpChunkedPingCapture) -> Result<(), StepError>;
        fn mcp_http_send_health_ping_and_initialized => mcp_http_send_health_ping_and_initialized_impl(capture: &mut crate::driver::McpHttpChunkedPingCapture) -> Result<(), StepError>;
        fn mcp_http_send_reject_probe => mcp_http_send_reject_probe_impl(case: crate::steps::params::McpHttpRejectCase) -> Result<crate::driver::McpHttpRejectRecord, StepError>;
        fn mcp_http_manifest_unchanged => mcp_http_manifest_unchanged_impl() -> Result<bool, StepError>;
        fn mcp_trigger_executor_error => mcp_trigger_executor_error_impl(case: crate::steps::params::McpExecutorErrorCase) -> Result<crate::driver::McpExecutorErrorRecord, StepError>;
        fn export_all_setups_gcode => export_all_setups_gcode_impl(project: &mut ProjectDocument, cad_doc: &CadDocument, cad_revision: u64, cache: &mut ToolpathCache, model_bytes: Option<(&str, &[u8])>, output_dir: &Path) -> Result<crate::driver::DriverBatchExportOutcome, StepError>;
        fn mcp_execute_edge_workflow => mcp_execute_edge_workflow_impl(req: crate::driver::McpEdgeWorkflowRequest<'_>) -> Result<crate::driver::McpEdgeWorkflowOutcome, StepError>;
        fn mcp_automation_parity_execute => mcp_automation_parity_execute_impl(project: &mut ProjectDocument, model_files: &BTreeMap<String, Vec<u8>>, req: crate::driver::surface_command_parity_types::McpParityRequest) -> Result<crate::driver::surface_command_parity_types::McpParityObs, StepError>;
        fn mcp_create_face_anchored_sketch => mcp_create_face_anchored_sketch_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, origin_mode: crate::steps::params::McpFaceOriginMode) -> Result<crate::driver::cli_mcp_authoring_types::McpFaceAnchoredSketchObs, StepError>;
        fn mcp_mutate_sketch_entity => mcp_mutate_sketch_entity_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mutation: crate::steps::params::McpSketchEntityMutation) -> Result<crate::driver::cli_mcp_authoring_types::McpSketchEntityMutationObs, StepError>;
        fn mcp_mutate_sketch_layer => mcp_mutate_sketch_layer_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mutation: crate::steps::params::McpSketchLayerMutation) -> Result<crate::driver::cli_mcp_authoring_types::McpSketchLayerMutationObs, StepError>;
        fn mcp_inspect_authored_sketch => mcp_inspect_authored_sketch_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpSketchInspectObs, StepError>;
        fn mcp_probe_sketch_fault => mcp_probe_sketch_fault_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, fault: crate::steps::params::McpSketchFaultKind) -> Result<crate::driver::cli_mcp_authoring_types::McpSketchFaultObs, StepError>;
        fn mcp_measure_cad_target => mcp_measure_cad_target_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, target: crate::steps::params::McpCadMeasureTarget) -> Result<crate::driver::cli_mcp_authoring_types::McpCadMeasureObs, StepError>;
        fn mcp_inspect_generated_toolpath => mcp_inspect_generated_toolpath_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpToolpathInspectObs, StepError>;
        fn mcp_run_tools_calc => mcp_run_tools_calc_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, diameter_mm: f64, sfm_m_min: f64, chipload_mm: f64) -> Result<crate::driver::cli_mcp_authoring_types::McpToolsCalcObs, StepError>;
        fn mcp_match_tool_preset => mcp_match_tool_preset_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpToolsMatchPresetObs, StepError>;
        fn mcp_remove_tool_preset => mcp_remove_tool_preset_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, preset_id: &str) -> Result<crate::driver::cli_mcp_authoring_types::McpRemovePresetObs, StepError>;
        fn mcp_sync_tools_from_machine => mcp_sync_tools_from_machine_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpSyncMachineToolsObs, StepError>;
        fn mcp_read_static_catalog_resource => mcp_read_static_catalog_resource_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, resource: crate::steps::params::McpCatalogResourceUri) -> Result<crate::driver::cli_mcp_authoring_types::McpStaticCatalogResourceObs, StepError>;
        fn mcp_apply_face_selection_mode => mcp_apply_face_selection_mode_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mode: crate::steps::params::McpSelectionEditMode) -> Result<crate::driver::cli_mcp_authoring_types::McpFaceSelectModeObs, StepError>;
        fn mcp_assign_boundary_target => mcp_assign_boundary_target_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, target: crate::steps::params::McpSelectionTargetMode) -> Result<crate::driver::cli_mcp_authoring_types::McpBoundaryTargetObs, StepError>;
        fn mcp_configure_rest_source => mcp_configure_rest_source_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mode: crate::steps::params::McpRestSourceMode) -> Result<crate::driver::cli_mcp_authoring_types::McpRestSourceObs, StepError>;
        fn mcp_configure_setup_mode => mcp_configure_setup_mode_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, mode: crate::steps::params::McpSetupModeKind) -> Result<crate::driver::cli_mcp_authoring_types::McpSetupModeObs, StepError>;
        fn mcp_enable_auto_avoid => mcp_enable_auto_avoid_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpAutoAvoidObs, StepError>;
        fn mcp_update_plate_clamp => mcp_update_plate_clamp_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpUpdateClampObs, StepError>;
        fn mcp_inspect_cad_asset => mcp_inspect_cad_asset_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, target: crate::steps::params::McpCadInspectTarget) -> Result<crate::driver::cli_mcp_authoring_types::McpCadInspectAssetObs, StepError>;
        fn mcp_query_layout_clearances => mcp_query_layout_clearances_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpLayoutClearancesObs, StepError>;
        fn mcp_query_tool_profile_probes => mcp_query_tool_profile_probes_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpToolProfileProbeObs, StepError>;
        fn mcp_edit_specialty_cutter => mcp_edit_specialty_cutter_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, cutter: crate::steps::params::CliSpecialtyCutterKind) -> Result<crate::driver::cli_mcp_authoring_types::McpSpecialtyCutterEditObs, StepError>;
        fn mcp_duplicate_global_tool => mcp_duplicate_global_tool_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpGlobalToolActionObs, StepError>;
        fn mcp_sync_tools_from_global => mcp_sync_tools_from_global_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpGlobalToolActionObs, StepError>;
        fn mcp_configure_contour_tabs => mcp_configure_contour_tabs_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpContourTabsOrSilObs, StepError>;
        fn mcp_select_part_outer_silhouettes => mcp_select_part_outer_silhouettes_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>) -> Result<crate::driver::cli_mcp_authoring_types::McpContourTabsOrSilObs, StepError>;
        fn mcp_update_fixture_kind => mcp_update_fixture_kind_impl(env: &crate::driver::cli_mcp_authoring_types::SurfaceProjectEnv<'_>, kind: crate::steps::params::McpFixtureUpdateKind) -> Result<crate::driver::cli_mcp_authoring_types::McpFixtureUpdateObs, StepError>;
    }

    fn lifecycle_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::lifecycle_commands_types::LifecycleCommandRequest,
    ) -> Result<crate::driver::lifecycle_commands_types::LifecycleCommandOutcome, StepError> {
        self.p53_execute_impl(project, model_files, req)
    }

    fn cam_config_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::cam_config_commands_types::CamConfigCommandRequest,
    ) -> Result<crate::driver::cam_config_commands_types::CamConfigCommandOutcome, StepError> {
        self.p55_execute_impl(project, model_files, req)
    }

    fn workholding_placement_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandRequest,
    ) -> Result<
        crate::driver::workholding_placement_commands_types::WorkholdingPlacementCommandOutcome,
        StepError,
    > {
        self.p56_execute_impl(project, model_files, req)
    }

    fn project_tools_sketch_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandRequest,
    ) -> Result<
        crate::driver::project_tools_sketch_commands_types::ProjectToolsSketchCommandOutcome,
        StepError,
    > {
        self.p57_execute_impl(project, model_files, req)
    }

    fn models_persistence_command_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::models_persistence_commands_types::ModelsPersistenceCommandRequest,
    ) -> Result<
        crate::driver::models_persistence_commands_types::ModelsPersistenceCommandOutcome,
        StepError,
    > {
        self.p58_execute_impl(project, model_files, req)
    }

    fn surface_command_parity_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &std::collections::BTreeMap<String, Vec<u8>>,
        _cad_doc: Option<&CadDocument>,
        _cad_revision: u64,
        _cache: &mut ToolpathCache,
        req: crate::driver::surface_command_parity_types::SurfaceCommandParityRequest,
    ) -> Result<crate::driver::surface_command_parity_types::SurfaceCommandParityOutcome, StepError>
    {
        self.p60_execute_impl(project, model_files, req)
    }

    fn apply_invalid_sim_config(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&std::collections::BTreeMap<String, Vec<u8>>>,
        fault: crate::steps::params::InvalidSimConfigFault,
    ) -> Result<Result<(), (String, String)>, StepError> {
        use crate::steps::params::InvalidSimConfigFault;
        let (_dir, _proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_invalid_sim_cfg",
            project,
            model_bytes,
            extra_model_files,
        )?;
        let setup_id = setup_id_at(project, setup_idx)?;
        let args = match fault {
            InvalidSimConfigFault::UnknownSimulationEngine => {
                serde_json::json!({ "setup": setup_id, "engine": "bogus-engine" })
            }
            InvalidSimConfigFault::UnknownComputeBackend => {
                serde_json::json!({ "setup": setup_id, "backend": "bogus-backend" })
            }
            InvalidSimConfigFault::UnknownResolutionTier => {
                serde_json::json!({ "setup": setup_id, "resolution": "bogus-resolution" })
            }
        };
        let (is_err, payload) = session.call_tool("simulate", args)?;
        if !is_err {
            return Ok(Ok(()));
        }
        let msg = error_payload_text(&payload);
        let code =
            crate::steps::simulation::engine_routing_and_preconditions::classify_sim_config_error(
                &msg,
            );
        Ok(Err((code, msg)))
    }

    fn tier3_run_surface_edit(
        &mut self,
        req: crate::driver::tier3_types::SurfaceEditRequest,
    ) -> Result<crate::driver::tier3_types::CamEngineeringObs, StepError> {
        self.tier3_run_surface_edit_impl(req)
    }

    fn is_prefix_snapshot_eligible(&self) -> bool {
        self.active_http.is_none() && self.seed_dir.is_none() && self.last_sim_session.is_none()
    }
}
