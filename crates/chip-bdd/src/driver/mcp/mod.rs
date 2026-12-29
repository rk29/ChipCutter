//! [`McpDriver`] — 4th BDD behavioral driver executing all non-GUI ChipCutter workflows over
//! real JSON-RPC 2.0 `McpServer<HeadlessMcpBackend>` (`tools/call`, `resources/read`, `prompts/get`)
//! inside isolated temporary disk workspaces.

mod analysis_guards;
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
mod project_tools_sketch_commands_ops;
mod sim_post_bundle;
mod surface_command_parity_ops;
mod tapered_cutters_ops;
mod workholding;
mod workholding_placement_commands_ops;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use chip_cad::{CadDocument, CadError, FaceId, MeasurementResult, MeshUnitKind, ModelTransform};
use chip_cam::{
    CamError, InceptionJawMode, OperationKind, ParallelsSpec, PinWcsZDatum, ReachAnalysisResult,
    RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation, SetupBlock123Spec, StockTransform,
    VBlockSpec, VisePreset,
};
use chip_cli::CliRunOutput;
use chip_machines::{MachineDefinition, export_machine_to_path};
use chip_math::{ArcPolyline2D, DVec2};
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, JsonRpcRequest, McpDispatchOutcome, McpServer,
    catalog::resources::URI_PROJECT_MANIFEST,
};
use chip_post::{PostError, PostOutputFile, PostProfile};
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ProjectDocument, ProjectMachinabilityReport,
    ProjectValidationReport, SoftJawConfig, ToolpathCache,
};
use chip_sketch::{DxfImportReport, SketchTextSpec, SvgImportReport, VectorImportUnits};
use chip_tools::{FusionImportError, FusionImportReport, Tool};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::{
    driver::{
        BddDriver, DriverAdvisorFixOutcome, DriverAllSetupsSimRequest,
        DriverBundleRoundtripOutcome, DriverFeedsCalcRequest, DriverFeedsCalcResult,
        DriverFixturePlateRequest, DriverFixturePlateSummary, DriverFlipJigOutcome,
        DriverGenerateOutcome, DriverGenerateRequest, DriverGlobalToolCatalogView, DriverKind,
        DriverMachineProfileAction, DriverMcpAuthorizedUndoOutcome,
        DriverMcpSecurityRejectionOutcome, DriverModelPoseSpec, DriverParametricSketchSpec,
        DriverPlateFlipOutcome, DriverPostProfileAction, DriverPostRequest, DriverProbedPinDatum,
        DriverProjectOpenOutcome, DriverReloadOutcome, DriverSimResult, DriverSimSetupRequest,
        DriverSoftJawOutcome, DriverUnsafeBundleError, TempWorkspacePool, not_applicable,
        unsupported,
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
        allow_write: bool,
    ) -> Result<Self, StepError> {
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project,
            config_dir,
            allow_write,
        })
        .map_err(|e| StepError::Execution(format!("init HeadlessMcpBackend: {e}")))?;
        let mut session = Self {
            server: McpServer::new(backend),
            next_id: 1,
        };
        let _ = session.rpc_ok(
            "initialize",
            json!({
                "protocolVersion": "2025-11-25",
                "clientInfo": { "name": "chip-bdd-mcp-driver", "version": "1.0.0" }
            }),
        )?;
        let notif: JsonRpcRequest = serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .map_err(|e| StepError::Execution(format!("build initialized notification: {e}")))?;
        let _ = session.server.handle_request(notif);
        Ok(session)
    }

    /// Sends a JSON-RPC 2.0 request and returns `result`, failing on protocol errors.
    pub(super) fn rpc_ok(&mut self, method: &str, params: Value) -> Result<Value, StepError> {
        let id = self.next_id;
        self.next_id += 1;
        let req: JsonRpcRequest = serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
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

    pub(super) fn open_session_for_project(
        &mut self,
        prefix: &str,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        extra_model_files: Option<&BTreeMap<String, Vec<u8>>>,
    ) -> Result<(PathBuf, PathBuf, McpSession), StepError> {
        let (dir, proj_path, cfg_dir) =
            self.write_project_and_models(prefix, project, model_bytes, extra_model_files)?;
        let session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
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
    fn kind(&self) -> DriverKind {
        DriverKind::Mcp
    }

    fn require_gui(&mut self, action: &str) -> Result<(), StepError> {
        Err(not_applicable(DriverKind::Mcp, action))
    }

    fn require_in_process_only(&mut self, action: &str) -> Result<(), StepError> {
        Err(unsupported(DriverKind::Mcp, action))
    }

    fn import_step(
        &mut self,
        file_name: &str,
        step_bytes: &[u8],
    ) -> Result<CadDocument, StepError> {
        self.import_step_impl(file_name, step_bytes)
    }

    fn attempt_import_step_file(
        &mut self,
        path: &Path,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.attempt_import_step_file_impl(path)
    }

    fn reload_step(
        &mut self,
        project: &mut ProjectDocument,
        v1_file_name: &str,
        v1_step_bytes: &[u8],
        v2_file_name: &str,
        v2_step_bytes: &[u8],
        expect_needs_repick: bool,
    ) -> Result<DriverReloadOutcome, StepError> {
        self.reload_step_impl(
            project,
            v1_file_name,
            v1_step_bytes,
            v2_file_name,
            v2_step_bytes,
            expect_needs_repick,
        )
    }

    fn import_mesh(
        &mut self,
        file_name: &str,
        bytes: &[u8],
        unit_override: Option<MeshUnitKind>,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.import_mesh_impl(file_name, bytes, unit_override)
    }

    fn transform_model(
        &mut self,
        model_path: &Path,
        xf: &ModelTransform,
    ) -> Result<Result<CadDocument, CadError>, StepError> {
        self.transform_model_impl(model_path, xf)
    }

    fn import_dxf(
        &mut self,
        dxf_bytes: &[u8],
        units: VectorImportUnits,
        join_tol_mm: f64,
    ) -> Result<Result<DxfImportReport, String>, StepError> {
        self.import_dxf_impl(dxf_bytes, units, join_tol_mm)
    }

    fn import_svg(
        &mut self,
        svg_bytes: &[u8],
        dpi: f64,
    ) -> Result<Result<SvgImportReport, String>, StepError> {
        self.import_svg_impl(svg_bytes, dpi)
    }

    fn add_workholding_fixtures(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        clamp_xy: DVec2,
        fixture_model_id: &str,
    ) -> Result<ProjectValidationReport, StepError> {
        self.add_workholding_fixtures_impl(
            project,
            cad_doc,
            part_step_bytes,
            clamp_xy,
            fixture_model_id,
        )
    }

    fn run_flip_jig_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &FlipJigConfig,
    ) -> Result<DriverFlipJigOutcome, StepError> {
        self.run_flip_jig_wizard_impl(project, cad_doc, part_step_bytes, config)
    }

    fn run_soft_jaw_wizard(
        &mut self,
        project: &ProjectDocument,
        cad_doc: &CadDocument,
        part_step_bytes: Option<(&str, &[u8])>,
        config: &SoftJawConfig,
    ) -> Result<DriverSoftJawOutcome, StepError> {
        self.run_soft_jaw_wizard_impl(project, cad_doc, part_step_bytes, config)
    }

    fn validate_project(
        &mut self,
        project: &ProjectDocument,
        project_dir: Option<&Path>,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        machine_override: Option<&MachineDefinition>,
    ) -> Result<ProjectValidationReport, StepError> {
        self.validate_project_impl(project, project_dir, cad_doc, model_bytes, machine_override)
    }

    fn analyze_machinability(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        self.analyze_machinability_impl(project, machine, cad_doc)
    }

    fn open_project_file(&mut self, path: &Path) -> Result<DriverProjectOpenOutcome, StepError> {
        self.open_project_file_impl(path)
    }

    fn simulate_setup(
        &mut self,
        req: DriverSimSetupRequest<'_>,
    ) -> Result<DriverSimResult, StepError> {
        self.simulate_setup_impl(req)
    }

    fn simulate_all_setups(
        &mut self,
        req: DriverAllSetupsSimRequest<'_>,
    ) -> Result<Vec<DriverSimResult>, StepError> {
        self.simulate_all_setups_impl(req)
    }

    fn post_project_setup(
        &mut self,
        req: DriverPostRequest<'_>,
    ) -> Result<Result<Vec<PostOutputFile>, String>, StepError> {
        self.post_project_setup_impl(req)
    }

    fn run_cli_build_on_disk(
        &mut self,
        _project_path: &Path,
        _output_dir: &Path,
    ) -> Result<CliRunOutput, StepError> {
        Err(not_applicable(DriverKind::Mcp, "run_cli_build_on_disk"))
    }

    fn pack_and_unpack_bundle(
        &mut self,
        project: &ProjectDocument,
        src_dir: &Path,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<DriverBundleRoundtripOutcome, StepError> {
        self.pack_and_unpack_bundle_impl(project, src_dir, archive_path, extract_dir)
    }

    fn attempt_unpack_bundle(
        &mut self,
        archive_path: &Path,
        extract_dir: &Path,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        self.attempt_unpack_bundle_impl(archive_path, extract_dir)
    }

    fn import_fusion_tools(
        &mut self,
        file_ext: &str,
        raw_bytes: &[u8],
        lib_name: &str,
    ) -> Result<Result<FusionImportReport, FusionImportError>, StepError> {
        self.import_fusion_tools_impl(file_ext, raw_bytes, lib_name)
    }

    fn generate_project(
        &mut self,
        req: DriverGenerateRequest<'_>,
    ) -> Result<DriverGenerateOutcome, StepError> {
        self.generate_project_impl(req)
    }

    fn suppress_operation(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.suppress_operation_impl(project, setup_idx, op_id, model_bytes)
    }

    fn edit_operation_stepdown(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<Vec<String>, StepError> {
        self.edit_operation_stepdown_impl(project, setup_idx, op_id, stepdown_mm, model_bytes)
    }

    fn measure_single_bore(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_id: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_single_bore_impl(cad_doc, model_bytes, face_id)
    }

    fn measure_bore_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_bore_pair_impl(cad_doc, model_bytes, face_a, face_b)
    }

    fn measure_face_pair(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, StepError> {
        self.measure_face_pair_impl(cad_doc, model_bytes, face_a, face_b)
    }

    fn analyze_tool_reach(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, StepError> {
        self.analyze_tool_reach_impl(project, setup_idx, cad_doc, model_bytes, tool)
    }

    fn apply_machinability_fixes(
        &mut self,
        project: &mut ProjectDocument,
        machine: &MachineDefinition,
        cad_doc: Option<&CadDocument>,
        model_bytes: Option<(&str, &[u8])>,
        apply_all: bool,
    ) -> Result<DriverAdvisorFixOutcome, StepError> {
        self.apply_machinability_fixes_impl(project, machine, cad_doc, model_bytes, apply_all)
    }

    fn calculate_feeds_and_speeds(
        &mut self,
        req: &DriverFeedsCalcRequest,
    ) -> Result<DriverFeedsCalcResult, StepError> {
        self.calculate_feeds_and_speeds_impl(req)
    }

    fn match_material_preset(
        &mut self,
        tool: &Tool,
        material_id: &str,
    ) -> Result<Option<String>, StepError> {
        self.match_material_preset_impl(tool, material_id)
    }

    fn run_post_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverPostProfileAction<'_>,
    ) -> Result<Result<(), PostError>, StepError> {
        self.run_post_profile_action_impl(config_dir, action)
    }

    fn list_post_profiles(&mut self, config_dir: &Path) -> Result<Vec<PostProfile>, StepError> {
        self.list_post_profiles_impl(config_dir)
    }

    fn run_machine_profile_action(
        &mut self,
        config_dir: &Path,
        action: DriverMachineProfileAction<'_>,
    ) -> Result<Result<(), String>, StepError> {
        self.run_machine_profile_action_impl(config_dir, action)
    }

    fn list_machine_profiles(
        &mut self,
        config_dir: &Path,
    ) -> Result<Vec<MachineDefinition>, StepError> {
        self.list_machine_profiles_impl(config_dir)
    }

    fn author_parametric_sketch(
        &mut self,
        project: &mut ProjectDocument,
        spec: &DriverParametricSketchSpec,
    ) -> Result<(), StepError> {
        self.author_parametric_sketch_impl(project, spec)
    }

    fn set_sketch_entity_construction(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        is_construction: bool,
    ) -> Result<(), StepError> {
        self.set_sketch_entity_construction_impl(project, sketch_id, entity_id, is_construction)
    }

    fn extract_sketch_features(
        &mut self,
        project: &ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<Result<(), CamError>, StepError> {
        self.extract_sketch_features_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            sketch_id,
            region_id,
        )
    }

    fn add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, StepError> {
        self.add_typography_sketch_impl(project, sketch_id, spec)
    }

    fn link_shared_keepout(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        keepout_id: &str,
        op_ids: &[String],
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<(), StepError> {
        self.link_shared_keepout_impl(project, setup_idx, keepout_id, op_ids, model_bytes)
    }

    fn add_fixture_plate_with_hardware(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        req: &DriverFixturePlateRequest,
    ) -> Result<DriverFixturePlateSummary, StepError> {
        self.add_fixture_plate_with_hardware_impl(project, setup_idx, cad_doc, model_bytes, req)
    }

    fn set_probed_pin_wcs(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        anchor_to_pin: Option<(&str, &str, PinWcsZDatum)>,
        emit_probe_datum_macro: bool,
    ) -> Result<DriverProbedPinDatum, StepError> {
        self.set_probed_pin_wcs_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            anchor_to_pin,
            emit_probe_datum_macro,
        )
    }

    fn run_fixture_plate_flip_wizard(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        config: &FixturePlateWorkflowConfig,
    ) -> Result<DriverPlateFlipOutcome, StepError> {
        self.run_fixture_plate_flip_wizard_impl(project, setup_idx, cad_doc, model_bytes, config)
    }

    fn add_rotary_module_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: RotaryFixturePreset,
        chuck_override: Option<RotaryChuckKind>,
        jaw_override: Option<RotaryJawOrientation>,
        include_tailstock: bool,
    ) -> Result<usize, StepError> {
        self.add_rotary_module_fixture_impl(
            project,
            setup_idx,
            cad_doc,
            model_bytes,
            preset,
            chuck_override,
            jaw_override,
            include_tailstock,
        )
    }

    fn add_vise_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        preset: VisePreset,
        jaw_mode: InceptionJawMode,
    ) -> Result<usize, StepError> {
        self.add_vise_preset_impl(project, setup_idx, cad_doc, model_bytes, preset, jaw_mode)
    }

    fn add_vblock_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &VBlockSpec,
    ) -> Result<usize, StepError> {
        self.add_vblock_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn add_parallels_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &ParallelsSpec,
    ) -> Result<usize, StepError> {
        self.add_parallels_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn add_block123_fixture(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &SetupBlock123Spec,
    ) -> Result<usize, StepError> {
        self.add_block123_fixture_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn resolve_machine_profile(
        &mut self,
        id_or_alias: &str,
    ) -> Result<MachineDefinition, StepError> {
        self.resolve_machine_profile_impl(id_or_alias)
    }

    fn set_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        spec: &DriverModelPoseSpec,
    ) -> Result<(), StepError> {
        self.set_setup_model_pose_impl(project, setup_idx, cad_doc, model_bytes, spec)
    }

    fn revert_setup_model_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<bool, StepError> {
        self.revert_setup_model_pose_impl(project, setup_idx, cad_doc, model_bytes)
    }

    fn set_setup_stock_transform(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        transform: StockTransform,
    ) -> Result<(), StepError> {
        self.set_setup_stock_transform_impl(project, setup_idx, cad_doc, model_bytes, transform)
    }

    fn save_and_reload_project(
        &mut self,
        project: &ProjectDocument,
    ) -> Result<ProjectDocument, StepError> {
        self.save_and_reload_project_impl(project)
    }

    fn create_project_and_add_ops_for_material(
        &mut self,
        machine_id: &str,
        material_id: &str,
        op_kinds: &[OperationKind],
    ) -> Result<ProjectDocument, StepError> {
        self.create_project_and_add_ops_for_material_impl(machine_id, material_id, op_kinds)
    }

    fn apply_workpiece_material_presets(
        &mut self,
        project: &mut ProjectDocument,
        material_id: &str,
        apply_matching_presets: bool,
    ) -> Result<usize, StepError> {
        self.apply_workpiece_material_presets_impl(project, material_id, apply_matching_presets)
    }

    fn undo_last_project_edit(
        &mut self,
        project: &mut ProjectDocument,
        fallback_snapshot: &ProjectDocument,
    ) -> Result<bool, StepError> {
        self.undo_last_project_edit_impl(project, fallback_snapshot)
    }

    fn check_machinability_advisor(
        &mut self,
        project: &ProjectDocument,
        machine: &MachineDefinition,
    ) -> Result<ProjectMachinabilityReport, StepError> {
        self.check_machinability_advisor_impl(project, machine)
    }

    fn materialize_derived_preset(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        machine_max_rpm: Option<f64>,
    ) -> Result<String, StepError> {
        self.materialize_derived_preset_impl(project, setup_idx, op_idx, machine_max_rpm)
    }

    fn register_and_list_global_tools(
        &mut self,
        config_dir: &Path,
        custom_tool: &Tool,
        machine_ids: &[&str],
    ) -> Result<Vec<DriverGlobalToolCatalogView>, StepError> {
        self.register_and_list_global_tools_impl(config_dir, custom_tool, machine_ids)
    }

    fn assign_global_tool_to_new_op(
        &mut self,
        project: &mut ProjectDocument,
        config_dir: &Path,
        custom_tool: &Tool,
        switch_machine_id: Option<&str>,
        op_kind: OperationKind,
        op_id: &str,
        tool_id: &str,
    ) -> Result<Option<String>, StepError> {
        self.assign_global_tool_to_new_op_impl(
            project,
            config_dir,
            custom_tool,
            switch_machine_id,
            op_kind,
            op_id,
            tool_id,
        )
    }

    fn run_mcp_tool_sequence(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        self.run_mcp_tool_sequence_impl(config_dir, calls, validate_project_path)
    }

    fn probe_mcp_security_rejections(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
        self.probe_mcp_security_rejections_impl(bearer_token, authorized_op_name)
    }

    fn apply_authorized_mcp_edit_and_undo(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        self.apply_authorized_mcp_edit_and_undo_impl(bearer_token, authorized_op_name)
    }

    fn set_setup_part_pose(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        part_key: &chip_cad::PartKey,
        included: Option<bool>,
        transform: Option<chip_cam::SetupModelTransform>,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<(), StepError> {
        self.set_setup_part_pose_impl(
            project,
            setup_idx,
            part_key,
            included,
            transform,
            model_files,
        )
    }

    fn reload_project_model(
        &mut self,
        project: &mut ProjectDocument,
        model_id: &str,
        v2_file_name: &str,
        v2_bytes: &[u8],
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<DriverReloadOutcome, StepError> {
        self.reload_project_model_impl(project, model_id, v2_file_name, v2_bytes, model_files)
    }

    fn attempt_pack_bundle(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        self.attempt_pack_bundle_impl(project_path, archive_path, allow_external_assets)
    }

    fn author_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &chip_sketch::SketchEntityEntry,
    ) -> Result<(), StepError> {
        self.author_sketch_entity_impl(project, sketch_id, entry)
    }

    fn move_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError> {
        self.move_sketch_entity_impl(project, sketch_id, entity_id, dx_mm, dy_mm)
    }

    fn remove_sketch_entity(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError> {
        self.remove_sketch_entity_impl(project, sketch_id, entity_id)
    }

    fn attempt_add_typography_sketch(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError> {
        self.attempt_add_typography_sketch_impl(project, sketch_id, spec)
    }

    fn load_builtin_sample(
        &mut self,
        sample_id: chip_demos::SampleId,
    ) -> Result<crate::driver::DriverLoadedSample, StepError> {
        self.load_builtin_sample_impl(sample_id)
    }

    fn measure_entity_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        edge_id: chip_cad::EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: chip_math::DVec3,
        mesh_p2: chip_math::DVec3,
    ) -> Result<crate::driver::DriverExtendedMeasurements, StepError> {
        self.measure_entity_targets_impl(
            cad_doc,
            model_bytes,
            edge_id,
            bore_face_id,
            plane_face_id,
            mesh_p1,
            mesh_p2,
        )
    }

    fn scrub_simulation_timeline(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<crate::driver::DriverTimelineScrubReport, StepError> {
        self.scrub_simulation_timeline_impl(req, scrub_fractions, scrub_crash_timestamp)
    }

    fn run_standalone_backplot(
        &mut self,
        req: &crate::driver::DriverBackplotRequest<'_>,
    ) -> Result<crate::driver::BackplotRunObservation, StepError> {
        self.run_standalone_backplot_impl(req)
    }

    fn attempt_open_invalid_gcode_file(
        &mut self,
        path: &Path,
    ) -> Result<Option<String>, StepError> {
        self.attempt_open_invalid_gcode_file_impl(path)
    }

    fn probe_standalone_mcp_readonly_mode(
        &mut self,
        config_dir: &Path,
    ) -> Result<crate::driver::DriverMcpReadonlyProbeOutcome, StepError> {
        self.probe_standalone_mcp_readonly_mode_impl(config_dir)
    }

    fn measure_extended_pair_targets(
        &mut self,
        cad_doc: &CadDocument,
        model_bytes: Option<(&str, &[u8])>,
        v1_edge: chip_cad::EdgeId,
        v1_hint: chip_math::DVec3,
        v2_edge: chip_cad::EdgeId,
        v2_hint: chip_math::DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<crate::driver::DriverExtendedPairMeasureOutcome, StepError> {
        self.measure_extended_pair_targets_impl(
            cad_doc,
            model_bytes,
            v1_edge,
            v1_hint,
            v2_edge,
            v2_hint,
            plane_face,
            coax_bore_1,
            coax_bore_2,
        )
    }

    fn reorder_project_sketches_and_ops(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError> {
        self.reorder_project_sketches_and_ops_impl(
            project,
            setup_idx,
            sketch_from,
            sketch_to,
            op_from,
            op_to,
        )
    }

    fn mcp_run_surface_action(
        &mut self,
        action: crate::driver::McpSurfaceAction,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<crate::driver::McpSurfaceActionCapture, StepError> {
        self.mcp_run_surface_action_impl(action, project, model_bytes)
    }

    fn mcp_read_resources(
        &mut self,
        kind: crate::steps::params::McpResourceKind,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        acc: &mut crate::driver::McpResourcesCapture,
    ) -> Result<(), StepError> {
        self.mcp_read_resources_impl(kind, project, model_bytes, acc)
    }

    fn mcp_get_guided_prompts(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<crate::driver::McpPromptsCapture, StepError> {
        self.mcp_get_guided_prompts_impl(project, model_bytes)
    }

    fn mcp_probe_readonly_security_and_escapes(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<crate::driver::McpReadOnlySecurityCapture, StepError> {
        self.mcp_probe_readonly_security_and_escapes_impl(project, model_bytes)
    }

    fn mcp_run_readonly_stdio_queries(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
    ) -> Result<crate::driver::McpStdioTransportCapture, StepError> {
        self.mcp_run_readonly_stdio_queries_impl(project, model_bytes)
    }

    fn mcp_http_start_server(
        &mut self,
        project: &ProjectDocument,
        model_bytes: Option<(&str, &[u8])>,
        idle_ttl_ms: u64,
    ) -> Result<(), StepError> {
        self.mcp_http_start_server_impl(project, model_bytes, idle_ttl_ms)
    }

    fn mcp_http_connect_clients(
        &mut self,
        identities: &[(&str, Option<&str>, Option<&str>)],
    ) -> Result<crate::driver::McpHttpMultiSessionCapture, StepError> {
        self.mcp_http_connect_clients_impl(identities)
    }

    fn mcp_http_disconnect_session(
        &mut self,
        session_id: &str,
        capture: &mut crate::driver::McpHttpMultiSessionCapture,
    ) -> Result<(), StepError> {
        self.mcp_http_disconnect_session_impl(session_id, capture)
    }

    fn mcp_http_expire_idle_session(
        &mut self,
        session_id: &str,
        original_client_name: &str,
        original_client_version: Option<&str>,
        wait_ms: u64,
    ) -> Result<crate::driver::McpHttpIdleExpiryCapture, StepError> {
        self.mcp_http_expire_idle_session_impl(
            session_id,
            original_client_name,
            original_client_version,
            wait_ms,
        )
    }

    fn mcp_http_followup_expired_session(
        &mut self,
        session_id: &str,
        capture: &mut crate::driver::McpHttpIdleExpiryCapture,
    ) -> Result<(), StepError> {
        self.mcp_http_followup_expired_session_impl(session_id, capture)
    }

    fn mcp_http_send_chunked_message(
        &mut self,
        expected_project_name: &str,
        capture: &mut crate::driver::McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        self.mcp_http_send_chunked_message_impl(expected_project_name, capture)
    }

    fn mcp_http_send_health_ping_and_initialized(
        &mut self,
        capture: &mut crate::driver::McpHttpChunkedPingCapture,
    ) -> Result<(), StepError> {
        self.mcp_http_send_health_ping_and_initialized_impl(capture)
    }

    fn mcp_http_send_reject_probe(
        &mut self,
        case: crate::steps::params::McpHttpRejectCase,
    ) -> Result<crate::driver::McpHttpRejectRecord, StepError> {
        self.mcp_http_send_reject_probe_impl(case)
    }

    fn mcp_http_manifest_unchanged(&mut self) -> Result<bool, StepError> {
        self.mcp_http_manifest_unchanged_impl()
    }

    fn mcp_trigger_executor_error(
        &mut self,
        case: crate::steps::params::McpExecutorErrorCase,
    ) -> Result<crate::driver::McpExecutorErrorRecord, StepError> {
        self.mcp_trigger_executor_error_impl(case)
    }

    fn snap_sketch_point_2d(
        &mut self,
        _sketch: &chip_sketch::SketchLayer,
        _query_xy: DVec2,
        _stock_xy_bounds: Option<chip_math::Aabb2>,
        _projected_cad_points: &[DVec2],
        _snap_radius_mm: f64,
        _grid_step_mm: Option<f64>,
    ) -> Result<chip_sketch::SketchSnapResult, StepError> {
        Err(not_applicable(DriverKind::Mcp, "snap_sketch_point_2d"))
    }

    fn pick_sketch_entity_2d(
        &mut self,
        _sketch: &chip_sketch::SketchLayer,
        _query_xy: DVec2,
        _edge_tol_mm: f64,
        _prefer_regions: bool,
    ) -> Result<Option<chip_sketch::SketchPickHit>, StepError> {
        Err(not_applicable(DriverKind::Mcp, "pick_sketch_entity_2d"))
    }

    fn export_all_setups_gcode(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        model_bytes: Option<(&str, &[u8])>,
        output_dir: &Path,
    ) -> Result<crate::driver::DriverBatchExportOutcome, StepError> {
        self.export_all_setups_gcode_impl(
            project,
            cad_doc,
            cad_revision,
            cache,
            model_bytes,
            output_dir,
        )
    }

    fn mcp_execute_edge_workflow(
        &mut self,
        req: crate::driver::McpEdgeWorkflowRequest<'_>,
    ) -> Result<crate::driver::McpEdgeWorkflowOutcome, StepError> {
        self.mcp_execute_edge_workflow_impl(req)
    }

    fn part_placement_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::part_placement_types::PartPlacementRequest,
    ) -> Result<crate::driver::part_placement_types::PartPlacementOutcome, StepError> {
        self.p46_execute_impl(project, model_files, req)
    }

    fn nesting_patterns_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::nesting_patterns_types::NestingPatternsRequest,
    ) -> Result<crate::driver::nesting_patterns_types::NestingPatternsOutcome, StepError> {
        self.p47_execute_impl(project, model_files, req)
    }

    fn tapered_cutters_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::tapered_cutters_types::TaperedCuttersRequest,
    ) -> Result<crate::driver::tapered_cutters_types::TaperedCuttersOutcome, StepError> {
        self.p49_execute_impl(project, model_files, req)
    }

    fn cross_surface_parity_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::cross_surface_parity_types::CrossSurfaceParityRequest,
    ) -> Result<crate::driver::cross_surface_parity_types::CrossSurfaceParityOutcome, StepError>
    {
        self.p50_execute_impl(project, model_files, req)
    }

    fn mesh_features_vcarve_execute(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveRequest,
    ) -> Result<crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveOutcome, StepError>
    {
        self.p52_execute_impl(project, model_files, req)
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

    fn query_cad_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        model_key: Option<&str>,
        include_topology: bool,
        expansion_seed_face: Option<u32>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CadModelInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_cad_inspection_impl(env, model_key, include_topology, expansion_seed_face)
    }

    fn query_cad_measure(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        target_a: crate::driver::measurement_queries_types::CadMeasureTargetSpec,
        target_b: Option<crate::driver::measurement_queries_types::CadMeasureTargetSpec>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CadMeasurementReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_cad_measure_impl(env, setup_idx, target_a, target_b)
    }

    fn query_setup_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_setup_inspection_impl(env, setup_idx)
    }

    fn query_toolpath_summary(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: Option<usize>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupToolpathSummaryReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_toolpath_summary_impl(env, setup_idx, op_idx)
    }

    fn query_toolpath_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        op_idx: usize,
        include_clearances: bool,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::ToolpathInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_toolpath_inspection_impl(env, setup_idx, op_idx, include_clearances)
    }

    fn query_simulation_metrics(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: Option<usize>,
        include_multi_setup: bool,
        include_surface_finish: bool,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SimulationMetricsReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_simulation_metrics_impl(
            env,
            setup_idx,
            include_multi_setup,
            include_surface_finish,
        )
    }

    fn probe_simulated_stock(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
        probe: crate::driver::measurement_queries_types::StockCaliperProbe,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::StockCaliperReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.probe_simulated_stock_impl(env, setup_idx, probe)
    }

    fn query_setup_clearances(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        setup_idx: usize,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SetupClearanceReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_setup_clearances_impl(env, setup_idx)
    }

    fn query_sketch_inspection(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        sketch_id: &str,
        measure_pair: Option<(usize, usize)>,
        setup_idx: Option<usize>,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::SketchInspectionReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_sketch_inspection_impl(env, sketch_id, measure_pair, setup_idx)
    }

    fn query_tool_profile(
        &mut self,
        env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>,
        tool_id: &str,
        probe_dz_mm: &[f64],
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::ToolProfileReport,
            crate::driver::measurement_queries_types::QueryError,
        >,
        StepError,
    > {
        self.query_tool_profile_impl(env, tool_id, probe_dz_mm)
    }

    fn apply_measured_operation_bottom_height(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: crate::driver::measurement_queries_types::SetOperationBottomHeightRequest,
    ) -> Result<
        Result<
            crate::driver::measurement_queries_types::CommandOutcome,
            crate::driver::measurement_queries_types::CommandError,
        >,
        StepError,
    > {
        self.apply_measured_operation_bottom_height_impl(project, cad_doc, cad_revision, cache, req)
    }

    fn undo_measured_operation_bottom_height(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<Option<String>, StepError> {
        self.undo_measured_operation_bottom_height_impl(project)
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
            InvalidSimConfigFault::UnknownSimulationEngine => serde_json::json!({
                "setup": setup_id,
                "engine": "bogus-engine",
            }),
            InvalidSimConfigFault::UnknownComputeBackend => serde_json::json!({
                "setup": setup_id,
                "backend": "bogus-backend",
            }),
            InvalidSimConfigFault::UnknownResolutionTier => serde_json::json!({
                "setup": setup_id,
                "resolution": "bogus-resolution",
            }),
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

    fn is_prefix_snapshot_eligible(&self) -> bool {
        self.active_http.is_none() && self.seed_dir.is_none() && self.last_sim_session.is_none()
    }
}
