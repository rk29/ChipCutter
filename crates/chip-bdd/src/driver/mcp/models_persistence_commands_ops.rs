//! `McpDriver` implementations exercising real JSON-RPC 2.0 `project_new`, `project_open`,
//! `project_save`, `project_models`, and filtered `generate` tools on
//! `McpServer<HeadlessMcpBackend>`.

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

use chip_cad::MeshUnitKind;
use chip_cam::OperationStatus;
use chip_project::{ModelRole, ProjectDocument, compute_sha256_hex};
use serde_json::{Value, json};

use super::{McpDriver, McpSession};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
        json_dto_shared::{json_string_set, restore_unaffected_statuses, snapshot_statuses},
        models_persistence_commands_types::{
            ModelsPersistenceCommandOutcome, ModelsPersistenceCommandRequest,
            P58ModelReloadFaultObs, P58ModelsSnapshot, P58PersistenceGenFaultObs, P58SaveAsObs,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{ModelReloadFault, PersistenceGenFault},
};

fn extract_mcp_error(resp: &Value) -> String {
    resp.get("error")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| resp.to_string())
}

impl McpDriver {
    pub(super) fn p58_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: ModelsPersistenceCommandRequest,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        match req {
            ModelsPersistenceCommandRequest::Undo => Err(not_applicable(
                DriverKind::Mcp,
                "interactive Undo (standalone headless MCP has no GUI Undo stack)",
            )),
            ModelsPersistenceCommandRequest::RenameSetup { .. } => Err(not_applicable(
                DriverKind::Mcp,
                "standalone Undo setup rename (standalone MCP has no interactive Undo stack)",
            )),
            ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
                file_name,
                bytes,
                explicit_id,
            } => {
                let prev = snapshot_statuses(project);
                let (dir, proj_path, mut session) = self.open_session_for_project(
                    "p58_mcp_add_model",
                    project,
                    None,
                    Some(model_files),
                )?;
                let aux_path = TempWorkspacePool::write_file(&dir, &file_name, &bytes)?;
                let mut args = json!({
                    "action": "add",
                    "path": aux_path.to_string_lossy().to_string(),
                    "role": "part",
                });
                if let Some(eid) = explicit_id {
                    args["model_id"] = json!(eid);
                }
                let resp = session.call_tool_ok("project_models", args)?;
                let model_id = resp["model_id"].as_str().unwrap_or("").to_string();
                let _ = session.call_tool_ok("project_save", json!({}))?;
                let mut reloaded = ProjectDocument::load_from_path(&proj_path)
                    .map_err(|e| StepError::Execution(format!("reload after MCP add: {e}")))?;
                restore_unaffected_statuses(
                    &mut reloaded,
                    &prev,
                    &json_string_set(&resp, "invalidated_setup_ids"),
                    &json_string_set(&resp, "invalidated_op_ids"),
                );
                *project = reloaded;
                Ok(ModelsPersistenceCommandOutcome::ModelAdded {
                    model_id,
                    model_count: project.models.len(),
                })
            }
            ModelsPersistenceCommandRequest::RemoveModel { model_id } => {
                let _ = self.call_mcp_project_mutation(
                    "p58_mcp_remove_model",
                    project,
                    model_files,
                    "project_models",
                    json!({ "action": "remove", "model_id": model_id }),
                )?;
                Ok(ModelsPersistenceCommandOutcome::ModelRemoved {
                    model_id,
                    remaining_models: project.models.len(),
                })
            }
            ModelsPersistenceCommandRequest::TranslatePrimaryModel {
                shift_x_mm,
                shift_y_mm,
            } => {
                let _ = self.call_mcp_project_mutation(
                    "p58_mcp_transform",
                    project,
                    model_files,
                    "project_models",
                    json!({
                        "action": "transform",
                        "model_idx": 0,
                        "translate_mm": [shift_x_mm, shift_y_mm, 0.0],
                    }),
                )?;
                Ok(ModelsPersistenceCommandOutcome::ModelTransformed)
            }
            ModelsPersistenceCommandRequest::UpdatePrimaryModelMetadata {
                role,
                unit_override,
            } => {
                let mut args = json!({ "action": "update", "model_idx": 0 });
                if let Some(r) = role {
                    args["role"] = json!(match r {
                        ModelRole::Part => "part",
                        ModelRole::Fixture => "fixture",
                    });
                }
                if let Some(u_opt) = unit_override {
                    args["unit_override"] = match u_opt {
                        None => Value::Null,
                        Some(MeshUnitKind::Millimeter) => json!("mm"),
                        Some(MeshUnitKind::Inch) => json!("in"),
                        Some(MeshUnitKind::Centimeter) => json!("cm"),
                        Some(MeshUnitKind::Meter) => json!("m"),
                        Some(MeshUnitKind::Foot) => json!("ft"),
                        Some(MeshUnitKind::Micron) => json!("um"),
                    };
                }
                let resp = self.call_mcp_project_mutation(
                    "p58_mcp_meta",
                    project,
                    model_files,
                    "project_models",
                    args,
                )?;
                Ok(ModelsPersistenceCommandOutcome::ModelMetadataUpdated {
                    changed: resp["changed"].as_bool().unwrap_or(false),
                })
            }
            ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
                file_name,
                step_bytes,
                allow_needs_repick,
            } => self.mcp_reload_primary(
                project,
                model_files,
                &file_name,
                &step_bytes,
                allow_needs_repick,
            ),
            ModelsPersistenceCommandRequest::SubmitInvalidModelReloadFault {
                fault,
                aux_file_name,
                aux_bytes,
                incompatible_step_name,
                incompatible_step_bytes,
            } => self.mcp_submit_model_reload_fault(
                project,
                model_files,
                fault,
                (&aux_file_name, &aux_bytes),
                (&incompatible_step_name, &incompatible_step_bytes),
            ),
            ModelsPersistenceCommandRequest::CreateNewProjectRotary {
                stock_len_mm,
                stock_diam_mm,
            } => self.mcp_create_new_project(
                "p58_mcp_new_rotary",
                "rotary_job.chip.toml",
                project,
                json!({
                    "name": "Rotary Parity Job",
                    "machine": "carvera",
                    "stock_diameter": stock_diam_mm,
                    "stock_length": stock_len_mm,
                    "enable_rotary": true,
                }),
            ),
            ModelsPersistenceCommandRequest::CreateNewProjectFixedBox {
                box_x_mm,
                box_y_mm,
                box_z_mm,
            } => self.mcp_create_new_project(
                "p58_mcp_new_box",
                "box_job.chip.toml",
                project,
                json!({
                    "name": "Fixed Box Parity Job",
                    "machine": "milo-1.5",
                    "stock_x": box_x_mm,
                    "stock_y": box_y_mm,
                    "stock_z": box_z_mm,
                }),
            ),
            ModelsPersistenceCommandRequest::SaveProjectAs {
                source_dir,
                output_dir,
                output_file_name,
            } => mcp_save_project_as(project, &source_dir, &output_dir, &output_file_name),
            ModelsPersistenceCommandRequest::RunFilteredGeneration { target_op_id } => {
                self.mcp_run_filtered_generation(project, model_files, &target_op_id)
            }
            ModelsPersistenceCommandRequest::SubmitInvalidPersistenceGenFault { fault } => {
                self.mcp_submit_persistence_gen_fault(project, model_files, fault)
            }
        }
    }

    fn mcp_reload_primary(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        step_bytes: &[u8],
        allow_needs_repick: bool,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let before = P58ModelsSnapshot::from_project(project);
        let (dir, proj_path, mut session) =
            self.open_session_for_project("p58_mcp_reload", project, None, Some(model_files))?;
        let v2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let (is_err, resp) = session.call_tool(
            "project_models",
            json!({
                "action": "reload",
                "model_idx": 0,
                "path": v2_path.to_string_lossy().to_string(),
                "allow_needs_repick": allow_needs_repick,
            }),
        )?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP reload: {e}")))?;
        if is_err {
            restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
            *project = reloaded;
            return Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
                P58ModelReloadFaultObs {
                    fault: ModelReloadFault::ReloadNeedsRepickRejected,
                    rejected: true,
                    error_message: extract_mcp_error(&resp),
                    before,
                    after: P58ModelsSnapshot::from_project(project),
                },
            ));
        }
        *project = reloaded;
        Ok(ModelsPersistenceCommandOutcome::ModelReloaded {
            new_sha256: compute_sha256_hex(step_bytes),
            rebound_dirty_count: resp
                .pointer("/report/rebound_dirty_count")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
            needs_repick_count: resp
                .pointer("/report/needs_repick_count")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize,
        })
    }

    fn mcp_submit_model_reload_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: ModelReloadFault,
        aux: (&str, &[u8]),
        incompat: (&str, &[u8]),
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let before = P58ModelsSnapshot::from_project(project);
        let existing_id = project
            .models
            .first()
            .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
        let (dir, proj_path, mut session) =
            self.open_session_for_project("p58_mcp_model_fault", project, None, Some(model_files))?;
        let args = match fault {
            ModelReloadFault::DuplicateModelId => {
                let aux_path = TempWorkspacePool::write_file(&dir, aux.0, aux.1)?;
                json!({
                    "action": "add",
                    "path": aux_path.to_string_lossy().to_string(),
                    "model_id": existing_id,
                })
            }
            ModelReloadFault::UnknownModelId => {
                json!({ "action": "remove", "model_id": "nonexistent_model_id_999" })
            }
            ModelReloadFault::NonFiniteModelTransform => {
                json!({ "action": "transform", "model_idx": 0, "scale": 0.0 })
            }
            ModelReloadFault::OutOfRangeModelIndex => {
                json!({ "action": "transform", "model_idx": 99, "translate_mm": [5.0, 0.0, 0.0] })
            }
            ModelReloadFault::ReloadNeedsRepickRejected => {
                let bad_path = TempWorkspacePool::write_file(&dir, incompat.0, incompat.1)?;
                json!({
                    "action": "reload",
                    "model_idx": 0,
                    "path": bad_path.to_string_lossy().to_string(),
                    "allow_needs_repick": false,
                })
            }
        };
        let (is_err, resp) = session.call_tool("project_models", args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        *project = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP model fault: {e}")))?;
        Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
            P58ModelReloadFaultObs {
                fault,
                rejected: is_err,
                error_message: extract_mcp_error(&resp),
                before,
                after: P58ModelsSnapshot::from_project(project),
            },
        ))
    }

    fn mcp_create_new_project(
        &mut self,
        prefix: &str,
        file_name: &str,
        project: &mut ProjectDocument,
        mut args: Value,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let dest = self.alloc_workspace(prefix)?.join(file_name);
        args["output_path"] = json!(dest.to_string_lossy().to_string());
        let mut session = McpSession::start(None, None, true)?;
        let _ = session.call_tool_ok("project_new", args)?;
        let loaded = ProjectDocument::load_from_path(&dest)
            .map_err(|e| StepError::Execution(format!("load MCP new project: {e}")))?;
        let machine_id = loaded.machine_id.clone().unwrap_or_default();
        *project = loaded;
        Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
    }

    fn mcp_run_filtered_generation(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        target_op_id: &str,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "p58_mcp_filtered_gen",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok("generate", json!({ "op": target_op_id }))?;
        let mut generated_op_ids = Vec::new();
        if let Some(summaries) = resp.get("setup_summaries").and_then(Value::as_array) {
            for s in summaries {
                if let Some(ops) = s.get("operations").and_then(Value::as_array) {
                    for op in ops {
                        let has_tp = op
                            .get("has_cached_toolpath")
                            .and_then(Value::as_bool)
                            .unwrap_or(false)
                            || op.get("segment_count").and_then(Value::as_u64).unwrap_or(0) > 0;
                        if has_tp && let Some(oid) = op.get("op_id").and_then(Value::as_str) {
                            generated_op_ids.push(oid.to_string());
                        }
                    }
                }
            }
        }
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let gen_set: HashSet<&str> = generated_op_ids.iter().map(String::as_str).collect();
        let mut reloaded = ProjectDocument::load_from_path(&proj_path).map_err(|e| {
            StepError::Execution(format!("reload after MCP filtered generate: {e}"))
        })?;
        for setup in &mut reloaded.setups {
            for op in &mut setup.operations {
                op.runtime_status = if gen_set.contains(op.id.as_str()) {
                    OperationStatus::Clean
                } else {
                    OperationStatus::Dirty
                };
            }
        }
        *project = reloaded;
        Ok(ModelsPersistenceCommandOutcome::FilteredGenerationCompleted { generated_op_ids })
    }

    fn mcp_submit_persistence_gen_fault(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: PersistenceGenFault,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let (is_err, resp) = match fault {
            PersistenceGenFault::BlankNewProjectName => {
                let mut session = McpSession::start(None, None, true)?;
                session.call_tool("project_new", json!({ "name": "   " }))?
            }
            PersistenceGenFault::UnknownNewProjectMachine => {
                let mut session = McpSession::start(None, None, true)?;
                session.call_tool(
                    "project_new",
                    json!({ "name": "Valid Job", "machine": "nonexistent-machine-xyz-999" }),
                )?
            }
            PersistenceGenFault::UnknownFilteredOpId => {
                let (_dir, _proj_path, mut session) = self.open_session_for_project(
                    "p58_mcp_fault_op",
                    project,
                    None,
                    Some(model_files),
                )?;
                session.call_tool("generate", json!({ "op": "op_does_not_exist_999" }))?
            }
        };
        Ok(
            ModelsPersistenceCommandOutcome::PersistenceGenFaultObserved(
                P58PersistenceGenFaultObs {
                    fault,
                    rejected: is_err,
                    error_message: extract_mcp_error(&resp),
                },
            ),
        )
    }
}

fn mcp_save_project_as(
    project: &mut ProjectDocument,
    source_dir: &Path,
    output_dir: &Path,
    output_file_name: &str,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    std::fs::create_dir_all(source_dir)
        .map_err(|e| StepError::Execution(format!("create source_dir: {e}")))?;
    std::fs::create_dir_all(output_dir)
        .map_err(|e| StepError::Execution(format!("create output_dir: {e}")))?;
    let src_proj = source_dir.join("source.chip.toml");
    project
        .save_to_path(&src_proj)
        .map_err(|e| StepError::Execution(format!("save source project for MCP Save As: {e}")))?;
    let dest = output_dir.join(output_file_name);
    let mut session = McpSession::start(None, None, true)?;
    let _ = session.call_tool_ok(
        "project_open",
        json!({ "path": src_proj.to_string_lossy().to_string() }),
    )?;
    let _ = session.call_tool_ok(
        "project_save",
        json!({ "output_path": dest.to_string_lossy().to_string() }),
    )?;
    let reloaded = ProjectDocument::load_from_path(&dest)
        .map_err(|e| StepError::Execution(format!("reload MCP saved project: {e}")))?;
    *project = reloaded.clone();
    Ok(ModelsPersistenceCommandOutcome::ProjectSavedAs(Box::new(
        P58SaveAsObs {
            source_dir: source_dir.to_path_buf(),
            output_dir: output_dir.to_path_buf(),
            saved_project_path: dest,
            reloaded_project: reloaded,
        },
    )))
}
