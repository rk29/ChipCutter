//! `McpDriver` implementations exercising real JSON-RPC 2.0 `project_set_properties`,
//! `project_swap_machine`, `tools_manage`, `cad_import_2d`, and `sketch_manage` tools on
//! `McpServer<HeadlessMcpBackend>`.

use std::{collections::BTreeMap, path::Path};

use chip_math::DisplayUnit;
use chip_project::ProjectDocument;
use chip_tools::{Tool, ToolLibrary, save_user_global_tool_library_to};
use serde_json::{Value, json};

use super::{McpDriver, McpSession};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
        json_dto_shared::{json_string_set, restore_unaffected_statuses, snapshot_statuses},
        not_applicable,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
    workflows::project_tools_sketches::build_project_cutting_preset as build_cutting_preset,
};

impl McpDriver {
    fn call_mcp_p57_with_dir(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool: &str,
        build_args: impl FnOnce(&Path) -> Result<Value, StepError>,
    ) -> Result<Value, StepError> {
        let prev = snapshot_statuses(project);
        let (dir, proj_path, mut session) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        let args = build_args(&dir)?;
        let resp = session.call_tool_ok(tool, args)?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project ({tool}): {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(resp)
    }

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
            } => {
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_props",
                    project,
                    model_files,
                    "project_set_properties",
                    payload,
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_mat",
                    project,
                    model_files,
                    "project_set_properties",
                    json!({ "material": material_id, "apply_presets": true }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_swap",
                    project,
                    model_files,
                    "project_swap_machine",
                    json!({
                        "machine": target_machine_id,
                        "sync_setups": sync_setups,
                        "prune_unused": prune_unused,
                    }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                let before = P57ProjectPropsSnapshot::from_project(project);
                let src_tid = project
                    .tools
                    .first()
                    .map_or_else(|| "flat_6mm".to_string(), |t| t.id.0.clone());
                let (tool, args) = match fault {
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
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p57_prop_fault",
                    project,
                    model_files,
                    tool,
                    args,
                )?;
                let after = P57ProjectPropsSnapshot::from_project(project);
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
            ProjectToolsSketchCommandRequest::AddProjectFlatEndmill { diameter_mm } => {
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_add_tool",
                    project,
                    model_files,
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
                    .ok_or_else(|| {
                        StepError::Execution(format!("tools_manage add missing id: {resp}"))
                    })?
                    .to_string();
                Ok(ProjectToolsSketchCommandOutcome::ToolAdded { tool_id })
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_edit_tool",
                    project,
                    model_files,
                    "tools_manage",
                    json!({
                        "action": "edit",
                        "scope": "project",
                        "tool": tool_id,
                        "diameter_mm": diameter_mm,
                        "shank_diameter_mm": diameter_mm,
                    }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_rm_tool",
                    project,
                    model_files,
                    "tools_manage",
                    json!({ "action": "remove", "scope": "project", "tool": tool_id, "force": true }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_prune",
                    project,
                    model_files,
                    "tools_manage",
                    json!({ "action": "prune_unused", "scope": "project" }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => {
                let tid = chip_tools::ToolId(tool_id.clone());
                let tool = project
                    .tool(&tid)
                    .ok_or_else(|| StepError::MissingState(format!("project tool '{tool_id}'")))?;
                let preset = build_cutting_preset(tool, &preset_id, &material_id, rpm, feed_mm_min);
                let preset_val = serde_json::to_value(&preset)
                    .map_err(|e| StepError::Execution(format!("serialize preset: {e}")))?;
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_preset",
                    project,
                    model_files,
                    "tools_manage",
                    json!({
                        "action": "upsert_preset",
                        "scope": "project",
                        "tool": tool_id,
                        "preset_id": preset_id,
                        "material_id": material_id,
                        "preset": preset_val,
                    }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => {
                let before_tools = project.tools.clone();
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
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p57_tool_fault",
                    project,
                    model_files,
                    "tools_manage",
                    args,
                )?;
                let after_tools = project.tools.clone();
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
            ProjectToolsSketchCommandRequest::AddEmptySketch { setup_id, name } => {
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_add_sk",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({ "action": "create", "setup": setup_id, "name": name }),
                )?;
                let sketch_id = resp["sketch_id"]
                    .as_str()
                    .ok_or_else(|| {
                        StepError::Execution(format!("sketch_manage create missing id: {resp}"))
                    })?
                    .to_string();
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
            ProjectToolsSketchCommandRequest::Import2dVectorScaled {
                setup_id,
                dxf_bytes,
                scale_factor,
            } => {
                let resp = self.call_mcp_p57_with_dir(
                    "bdd_mcp_p57_imp2d",
                    project,
                    model_files,
                    "cad_import_2d",
                    |dir| {
                        let dxf_path =
                            TempWorkspacePool::write_file(dir, "p57_vector.dxf", &dxf_bytes)?;
                        Ok(json!({
                            "path": dxf_path.display().to_string(),
                            "setup": setup_id,
                            "new_project": false,
                            "units": "mm",
                            "scale": scale_factor,
                        }))
                    },
                )?;
                let sketch_id = resp["sketch_id"]
                    .as_str()
                    .ok_or_else(|| {
                        StepError::Execution(format!("cad_import_2d missing sketch_id: {resp}"))
                    })?
                    .to_string();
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
            ProjectToolsSketchCommandRequest::AddCustomFontText {
                sketch_idx,
                font_file_name,
                font_bytes,
                cap_height_mm,
            } => {
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let _ = self.call_mcp_p57_with_dir(
                    "bdd_mcp_p57_font",
                    project,
                    model_files,
                    "sketch_manage",
                    |dir| {
                        let font_path =
                            TempWorkspacePool::write_file(dir, &font_file_name, &font_bytes)?;
                        Ok(json!({
                            "action": "add_text",
                            "sketch": sketch_id,
                            "text": "CAM",
                            "font": format!("@{}", font_path.display()),
                            "height": cap_height_mm,
                        }))
                    },
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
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
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_move_ent",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({
                        "action": "move_entity",
                        "sketch": sketch_id,
                        "entity": entity_id,
                        "dx": dx_mm,
                        "dy": dy_mm,
                    }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebindSketchPlanarFace {
                sketch_idx,
                target_face_id,
            } => {
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_rebind",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({ "action": "rebind_face", "sketch": sketch_id, "face_id": target_face_id }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SetSketchVisibility {
                sketch_idx,
                visible,
            } => {
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_vis",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({ "action": "set_visibility", "sketch": sketch_id, "visible": visible }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => {
                let sketch_id = project
                    .sketches
                    .get(sketch_idx)
                    .ok_or_else(|| StepError::MissingState(format!("sketch #{sketch_idx}")))?
                    .id
                    .clone();
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_xform",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({
                        "action": "transform",
                        "sketch": sketch_id,
                        "scale": scale_factor,
                        "dx_mm": shift_x_mm,
                    }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                let _ = self.call_mcp_project_mutation(
                    "bdd_mcp_p57_rebuild",
                    project,
                    model_files,
                    "sketch_manage",
                    json!({ "action": "rebuild" }),
                )?;
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => {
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
                let args = match fault {
                    SketchAuthoringFault::BlankSketchName => {
                        json!({ "action": "create", "setup": setup_id, "name": "   " })
                    }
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
                    SketchAuthoringFault::ZeroLayerScaleFactor => {
                        json!({ "action": "transform", "sketch": sketch_id, "scale": 0.0 })
                    }
                    SketchAuthoringFault::OutOfRangeSketchIndex => {
                        json!({ "action": "rebuild", "sketch": oob_idx })
                    }
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p57_sk_fault",
                    project,
                    model_files,
                    "sketch_manage",
                    args,
                )?;
                let after_sketches = project.sketches.clone();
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
    }

    fn p57_mcp_sync_from_global(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        global_tool: &Tool,
        overwrite_existing: bool,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let (dir, proj_path, cfg_dir) = self.write_project_and_models(
            "bdd_mcp_p57_sync_tool",
            project,
            None,
            Some(model_files),
        )?;
        let _ = dir;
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
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after MCP sync: {e}")))?;
        restore_unaffected_statuses(
            &mut reloaded,
            &prev,
            &json_string_set(&resp, "invalidated_setup_ids"),
            &json_string_set(&resp, "invalidated_op_ids"),
        );
        *project = reloaded;
        Ok(ProjectToolsSketchCommandOutcome::Done)
    }
}
