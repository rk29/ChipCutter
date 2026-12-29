//! `McpDriver` implementations exercising real JSON-RPC 2.0 `project_set_properties`,
//! `project_swap_machine`, `tools_manage`, `cad_import_2d`, and `sketch_manage` tools on
//! `McpServer<HeadlessMcpBackend>`.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{Tool, ToolLibrary, save_user_global_tool_library_to};
use serde_json::{Value, json};

use super::{McpDriver, McpSession};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool, not_applicable,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
};

fn snapshot_statuses(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

fn json_string_set(val: &Value, key: &str) -> HashSet<String> {
    val.get(key)
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn restore_unaffected_statuses(
    reloaded: &mut ProjectDocument,
    prev: &HashMap<(String, String), OperationStatus>,
    dirty_setup_ids: &HashSet<String>,
    dirty_op_ids: &HashSet<String>,
) {
    for setup in &mut reloaded.setups {
        let whole_setup_dirty = dirty_setup_ids.contains(&setup.id);
        for op in &mut setup.operations {
            if whole_setup_dirty || dirty_op_ids.contains(&op.id) {
                op.runtime_status = OperationStatus::Dirty;
            } else if let Some(status) = prev.get(&(setup.id.clone(), op.id.clone())) {
                op.runtime_status = status.clone();
            } else {
                op.runtime_status = OperationStatus::Dirty;
            }
        }
    }
}

fn save_and_reload(
    session: &mut McpSession,
    proj_path: &std::path::Path,
    prev: &HashMap<(String, String), OperationStatus>,
    resp: &Value,
    project: &mut ProjectDocument,
) -> Result<(), StepError> {
    let _ = session.call_tool_ok("project_save", json!({}))?;
    let dirty_setups = json_string_set(resp, "invalidated_setup_ids");
    let dirty_ops = json_string_set(resp, "invalidated_op_ids");
    let mut reloaded = ProjectDocument::load_from_path(proj_path)
        .map_err(|e| StepError::Execution(format!("reload after MCP save: {e}")))?;
    restore_unaffected_statuses(&mut reloaded, prev, &dirty_setups, &dirty_ops);
    *project = reloaded;
    Ok(())
}

impl McpDriver {
    pub(super) fn p57_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: ProjectToolsSketchCommandRequest,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        match req {
            ProjectToolsSketchCommandRequest::Undo => Err(not_applicable(
                DriverKind::Mcp,
                "standalone headless MCP does not expose interactive Undo (Undo is provided by desktop GUI)",
            )),
            ProjectToolsSketchCommandRequest::UpdateProjectProperties {
                machine_id,
                sync_setups,
                display_units,
            } => self.p57_mcp_update_props(
                project,
                model_files,
                machine_id.as_deref(),
                sync_setups,
                display_units,
            ),
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => self.p57_mcp_apply_material(project, model_files, &material_id),
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => self.p57_mcp_swap_machine(
                project,
                model_files,
                &target_machine_id,
                sync_setups,
                prune_unused,
            ),
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                self.p57_mcp_project_property_fault(project, model_files, fault)
            }
            ProjectToolsSketchCommandRequest::AddProjectFlatEndmill { diameter_mm } => {
                self.p57_mcp_add_tool(project, model_files, diameter_mm)
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => self.p57_mcp_update_tool_dia(project, model_files, &tool_id, diameter_mm),
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing,
            } => self.p57_mcp_sync_from_global(
                project,
                model_files,
                &global_tool,
                overwrite_existing,
            ),
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                self.p57_mcp_force_remove_tool(project, model_files, &tool_id)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                self.p57_mcp_prune_unused(project, model_files)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => self.p57_mcp_upsert_preset(
                project,
                model_files,
                &tool_id,
                &preset_id,
                &material_id,
                rpm,
                feed_mm_min,
            ),
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => self.p57_mcp_tool_fault(
                project,
                model_files,
                &primary_tool_id,
                &clearing_tool_id,
                fault,
            ),
            ProjectToolsSketchCommandRequest::AddEmptySketch { setup_id, name } => {
                self.p57_mcp_add_sketch(project, model_files, &setup_id, &name)
            }
            ProjectToolsSketchCommandRequest::Import2dVectorScaled {
                setup_id,
                dxf_bytes,
                scale_factor,
            } => self.p57_mcp_import_2d(project, model_files, &setup_id, &dxf_bytes, scale_factor),
            ProjectToolsSketchCommandRequest::AddCustomFontText {
                sketch_idx,
                font_file_name,
                font_bytes,
                cap_height_mm,
            } => self.p57_mcp_add_custom_font_text(
                project,
                model_files,
                sketch_idx,
                &font_file_name,
                &font_bytes,
                cap_height_mm,
            ),
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
                self.p57_mcp_move_entity(project, model_files, sketch_idx, entity_idx, dx_mm, dy_mm)
            }
            ProjectToolsSketchCommandRequest::RebindSketchPlanarFace {
                sketch_idx,
                target_face_id,
            } => self.p57_mcp_rebind_face(project, model_files, sketch_idx, target_face_id),
            ProjectToolsSketchCommandRequest::SetSketchVisibility {
                sketch_idx,
                visible,
            } => self.p57_mcp_set_visibility(project, model_files, sketch_idx, visible),
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => self.p57_mcp_transform_sketch(
                project,
                model_files,
                sketch_idx,
                scale_factor,
                shift_x_mm,
            ),
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                self.p57_mcp_rebuild_all(project, model_files)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => self.p57_mcp_sketch_fault(
                project,
                model_files,
                sketch_idx,
                &existing_entity_id,
                fault,
            ),
        }
    }

    fn p57_mcp_update_props(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        machine_id: Option<&str>,
        sync_setups: bool,
        display_units: Option<DisplayUnit>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_props", project, None, Some(model_files))?;
        let mut payload = json!({ "sync_setups": sync_setups });
        if let Some(mid) = machine_id {
            payload["machine"] = json!(mid);
        }
        if let Some(u) = display_units {
            payload["units"] = json!(match u {
                DisplayUnit::Millimeter => "mm",
                DisplayUnit::Inch => "in",
            });
        }
        let resp = session.call_tool_ok("project_set_properties", payload)?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_apply_material(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        material_id: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_mat", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "project_set_properties",
            json!({
                "material": material_id,
                "apply_presets": true,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_swap_machine(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        target_machine_id: &str,
        sync_setups: bool,
        prune_unused: bool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_swap", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "project_swap_machine",
            json!({
                "machine": target_machine_id,
                "sync_setups": sync_setups,
                "prune_unused": prune_unused,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_project_property_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: ProjectPropertyFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let before = P57ProjectPropsSnapshot::from_project(project);
        let src_tid = project
            .tools
            .first()
            .map(|t| t.id.0.clone())
            .unwrap_or_else(|| "flat_6mm".to_string());
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_prop_fault",
            project,
            None,
            Some(model_files),
        )?;
        let (tool_name, args) = match fault {
            ProjectPropertyFault::BlankProjectName => {
                ("project_set_properties", json!({ "name": "   " }))
            }
            ProjectPropertyFault::UnknownMachineProfile => (
                "project_set_properties",
                json!({ "machine": "nonexistent_machine_profile_p57" }),
            ),
            ProjectPropertyFault::UnknownDisplayUnit => {
                ("project_set_properties", json!({ "units": "furlongs" }))
            }
            ProjectPropertyFault::InvalidSwapTargetMachine => (
                "project_swap_machine",
                json!({ "machine": "nonexistent_swap_machine_p57" }),
            ),
            ProjectPropertyFault::UnknownSwapReplacementCutter => (
                "project_swap_machine",
                json!({
                    "machine": chip_machines::CARVERA_MACHINE_ID,
                    "choices": { src_tid: "nonexistent_swap_cutter_p57" }
                }),
            ),
        };
        let (is_err, val) = session.call_tool(tool_name, args)?;
        let (rejected, error_message) = if is_err {
            (true, val.to_string())
        } else {
            (false, format!("unexpectedly succeeded: {val}"))
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP prop fault: {e}")))?;
        let after = P57ProjectPropsSnapshot::from_project(&reloaded);
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::ProjectPropertyFault(
            Box::new(P57ProjectPropertyFaultObs {
                fault,
                rejected,
                error_message,
                before,
                after,
            }),
        ))
    }

    fn p57_mcp_add_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        diameter_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_add_tool",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "add",
                "scope": "project",
                "cutter_type": "flat",
                "diameter_mm": diameter_mm,
            }),
        )?;
        let tool_id = resp["tool"]["id"]
            .as_str()
            .or_else(|| resp["added_tool_id"].as_str())
            .or_else(|| resp["tool_id"].as_str())
            .ok_or_else(|| StepError::Execution(format!("tools_manage add missing id: {resp}")))?
            .to_string();
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::ToolAdded { tool_id })
    }

    fn p57_mcp_update_tool_dia(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
        diameter_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_edit_tool",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "edit",
                "scope": "project",
                "tool": tool_id,
                "diameter_mm": diameter_mm,
                "shank_diameter_mm": diameter_mm,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_sync_from_global(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        global_tool: &Tool,
        overwrite_existing: bool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let dir = self.alloc_workspace("bdd_mcp_p57_sync_tool")?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let user_lib = ToolLibrary {
            schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
            name: "BDD Global Sync".to_string(),
            tools: vec![global_tool.clone()],
        };
        save_user_global_tool_library_to(
            &user_lib,
            &cfg_dir.join("default.tools.toml"),
            &std::collections::BTreeSet::new(),
        )
        .map_err(|e| StepError::Execution(format!("save user global tools: {e}")))?;
        for (rel, bytes) in model_files {
            let _ = TempWorkspacePool::write_file(&dir, rel, bytes)?;
        }
        let proj_path = dir.join("project.chip.toml");
        project
            .save_to_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("save project: {e}")))?;
        let mut session = McpSession::start(Some(proj_path.clone()), Some(cfg_dir), true)?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "sync_from_global",
                "scope": "project",
                "tool": global_tool.id.0,
                "overwrite_existing": overwrite_existing,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_force_remove_tool(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_rm_tool", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "remove",
                "scope": "project",
                "tool": tool_id,
                "force": true,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_prune_unused(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_prune", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "prune_unused",
                "scope": "project",
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    #[allow(clippy::too_many_arguments)]
    fn p57_mcp_upsert_preset(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool_id: &str,
        preset_id: &str,
        material_id: &str,
        rpm: f64,
        feed_mm_min: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let tid = chip_tools::ToolId(tool_id.to_string());
        let tool = project
            .tool(&tid)
            .ok_or_else(|| StepError::MissingState(format!("project tool '{tool_id}'")))?;
        let preset =
            crate::driver::in_process::project_tools_sketch_commands_ops::build_p57_cutting_preset(
                tool,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            );
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_preset", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "tools_manage",
            json!({
                "action": "upsert_preset",
                "scope": "project",
                "tool": tool_id,
                "preset_id": preset_id,
                "material_id": material_id,
                "preset": serde_json::to_value(&preset)
                    .map_err(|e| StepError::Execution(format!("serialize preset: {e}")))?,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_tool_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        primary_tool_id: &str,
        clearing_tool_id: &str,
        fault: ToolLibraryFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let before_tools = project.tools.clone();
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_tool_fault",
            project,
            None,
            Some(model_files),
        )?;
        let args = match fault {
            ToolLibraryFault::DuplicateCutterId => json!({
                "action": "add",
                "scope": "project",
                "tool": primary_tool_id,
                "cutter_type": "flat",
                "diameter_mm": 6.0,
            }),
            ToolLibraryFault::InvalidCutterGeometry => json!({
                "action": "add",
                "scope": "project",
                "tool": "p57_invalid_geom_tool",
                "cutter_type": "flat",
                "diameter_mm": 0.0,
            }),
            ToolLibraryFault::ReferencedPrimaryCutterWithoutForce => json!({
                "action": "remove",
                "scope": "project",
                "tool": primary_tool_id,
                "force": false,
            }),
            ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => json!({
                "action": "remove",
                "scope": "project",
                "tool": clearing_tool_id,
                "force": false,
            }),
            ToolLibraryFault::UnknownCutterId => json!({
                "action": "remove",
                "scope": "project",
                "tool": "nonexistent_cutter_p57",
                "force": false,
            }),
        };
        let (is_err, val) = session.call_tool("tools_manage", args)?;
        let (rejected, error_message) = if is_err {
            (true, val.to_string())
        } else {
            (false, format!("unexpectedly succeeded: {val}"))
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP tool fault: {e}")))?;
        let after_tools = reloaded.tools.clone();
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::ToolLibraryFault(
            P57ToolLibraryFaultObs {
                fault,
                rejected,
                error_message,
                before_tools,
                after_tools,
            },
        ))
    }

    fn p57_mcp_add_sketch(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        name: &str,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_add_sk", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "create",
                "setup": setup_id,
                "name": name,
            }),
        )?;
        let sketch_id = resp["sketch_id"]
            .as_str()
            .ok_or_else(|| {
                StepError::Execution(format!("sketch_manage create missing id: {resp}"))
            })?
            .to_string();
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        let sketch_idx = project
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .unwrap_or_else(|| project.sketches.len().saturating_sub(1));
        Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
            sketch_idx,
            sketch_id,
        })
    }

    fn p57_mcp_import_2d(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_id: &str,
        dxf_bytes: &[u8],
        scale_factor: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_imp2d", project, None, Some(model_files))?;
        let dxf_path = TempWorkspacePool::write_file(&dir, "p57_vector.dxf", dxf_bytes)?;
        let resp = session.call_tool_ok(
            "cad_import_2d",
            json!({
                "path": dxf_path.display().to_string(),
                "setup": setup_id,
                "new_project": false,
                "units": "mm",
                "scale": scale_factor,
            }),
        )?;
        let sketch_id = resp["sketch_id"]
            .as_str()
            .ok_or_else(|| {
                StepError::Execution(format!("cad_import_2d missing sketch_id: {resp}"))
            })?
            .to_string();
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        let sketch_idx = project
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .unwrap_or_else(|| project.sketches.len().saturating_sub(1));
        Ok(ProjectToolsSketchCommandOutcome::SketchAdded {
            sketch_idx,
            sketch_id,
        })
    }

    fn p57_mcp_add_custom_font_text(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        font_file_name: &str,
        font_bytes: &[u8],
        cap_height_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_font", project, None, Some(model_files))?;
        let font_path = TempWorkspacePool::write_file(&dir, font_file_name, font_bytes)?;
        let font_arg = format!("@{}", font_path.display());
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "add_text",
                "sketch": sketch_id,
                "text": "CAM",
                "font": font_arg,
                "height": cap_height_mm,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_move_entity(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        entity_idx: usize,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sk = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?;
        let sketch_id = sk.id.clone();
        let entity_id = sk
            .entities
            .get(entity_idx)
            .ok_or_else(|| StepError::MissingState(format!("entity #{entity_idx}")))?
            .id
            .clone();
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_move_ent",
            project,
            None,
            Some(model_files),
        )?;
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "move_entity",
                "sketch": sketch_id,
                "entity": entity_id,
                "dx": dx_mm,
                "dy": dy_mm,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_rebind_face(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        target_face_id: u32,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_rebind", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "rebind_face",
                "sketch": sketch_id,
                "face_id": target_face_id,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_set_visibility(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        visible: bool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_vis", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "set_visibility",
                "sketch": sketch_id,
                "visible": visible,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_transform_sketch(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        scale_factor: f64,
        shift_x_mm: f64,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
            .id
            .clone();
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_xform", project, None, Some(model_files))?;
        let resp = session.call_tool_ok(
            "sketch_manage",
            json!({
                "action": "transform",
                "sketch": sketch_id,
                "scale": scale_factor,
                "dx_mm": shift_x_mm,
            }),
        )?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_rebuild_all(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p57_rebuild", project, None, Some(model_files))?;
        let resp = session.call_tool_ok("sketch_manage", json!({ "action": "rebuild" }))?;
        save_and_reload(&mut session, &proj_path, &prev, &resp, project)?;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }

    fn p57_mcp_sketch_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        sketch_idx: usize,
        existing_entity_id: &str,
        fault: SketchAuthoringFault,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let before_sketches = project.sketches.clone();
        let setup_id = project
            .setups
            .first()
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
        let sketch_id = project
            .sketches
            .get(sketch_idx)
            .map_or_else(|| "sketch_1".to_string(), |s| s.id.clone());
        let oob_idx = (project.sketches.len() + 5).to_string();
        let (_dir, proj_path, mut session) = self.open_session_for_project(
            "bdd_mcp_p57_sk_fault",
            project,
            None,
            Some(model_files),
        )?;
        let args = match fault {
            SketchAuthoringFault::BlankSketchName => json!({
                "action": "create",
                "setup": setup_id,
                "name": "   ",
            }),
            SketchAuthoringFault::DuplicateEntityId => json!({
                "action": "add_circle",
                "sketch": sketch_id,
                "id": existing_entity_id,
                "diameter": 10.0,
            }),
            SketchAuthoringFault::NonFiniteMoveOffset => json!({
                "action": "move_entity",
                "sketch": sketch_id,
                "entity": existing_entity_id,
                "dx": "NaN",
                "dy": 0.0,
            }),
            SketchAuthoringFault::ZeroLayerScaleFactor => json!({
                "action": "transform",
                "sketch": sketch_id,
                "scale": 0.0,
            }),
            SketchAuthoringFault::OutOfRangeSketchIndex => json!({
                "action": "rebuild",
                "sketch": oob_idx,
            }),
        };
        let (is_err, val) = session.call_tool("sketch_manage", args)?;
        let (rejected, error_message) = if is_err {
            (true, val.to_string())
        } else {
            (false, format!("unexpectedly succeeded: {val}"))
        };
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP sketch fault: {e}")))?;
        let after_sketches = reloaded.sketches.clone();
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::SketchFault(
            P57SketchFaultObs {
                fault,
                rejected,
                error_message,
                before_sketches,
                after_sketches,
            },
        ))
    }
}
