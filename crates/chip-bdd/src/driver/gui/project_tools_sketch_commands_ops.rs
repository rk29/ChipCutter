//! `GuiDriver` implementations routing Project Properties, Material Presets, Machine Swap,
//! Embedded Project Tool Library, 2D Sketches, Typography, Vector Import, Layer Transforms, and
//! interactive Undo through live `ChipCutterApp` headless command execution
//! (`execute_project_command_with_context_headless`, `set_sketch_visibility_headless`, and
//! `undo_headless`).

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::CadDocument;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, SketchEntityInsert, ToolpathCache,
};
use chip_sketch::{SketchLayer, SketchTransform2D, SketchTransformAnchor};
use chip_tools::{CutterGeometry, ProjectMaterialSelection, ToolId};

use super::GuiDriver;
use crate::{
    driver::{
        TempWorkspacePool,
        in_process::project_tools_sketch_commands_ops::{
            build_custom_font_text_entry, build_p57_cutting_preset, build_p57_flat_endmill,
            build_p57_project_property_fault_cmd, build_p57_sketch_fault_cmd,
            build_p57_swap_machine_cmd, build_p57_tool_fault_cmd, build_planar_face_anchor,
            build_scaled_dxf_add_sketch_cmd, resolve_builtin_machine,
        },
        load_part_cads_from_files,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
};

impl GuiDriver {
    fn ensure_p57_scene_installed(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
    ) {
        if self.dirty_live_gui_state {
            return;
        }
        let part_cads = if !model_files.is_empty() {
            load_part_cads_from_files(project, model_files).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        if part_cads.len() > 1 {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                cad_revision,
                cache.clone(),
                0,
            );
        } else if let Some(cad) = cad_doc {
            self.app.install_headless_scene(
                project.clone(),
                Arc::new(cad.clone()),
                cad_revision,
                cache.clone(),
                0,
            );
        } else if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads,
                cad_revision,
                cache.clone(),
                0,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, 0);
        }
        self.dirty_live_gui_state = true;
    }

    pub(super) fn p57_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &ToolpathCache,
        req: ProjectToolsSketchCommandRequest,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        if matches!(req, ProjectToolsSketchCommandRequest::Undo) {
            return self.p57_gui_undo(project);
        }
        self.ensure_p57_scene_installed(project, model_files, cad_doc, cad_revision, cache);
        match req {
            ProjectToolsSketchCommandRequest::Undo => unreachable!(),
            ProjectToolsSketchCommandRequest::UpdateProjectProperties {
                machine_id,
                sync_setups,
                display_units,
            } => {
                let machine_definition = machine_id
                    .as_deref()
                    .map(resolve_builtin_machine)
                    .transpose()?
                    .map(Box::new);
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::UpdateProjectProperties {
                            name: None,
                            display_units,
                            workpiece_material: None,
                            machine_id,
                            machine_definition,
                            sync_setups,
                            apply_matching_presets: false,
                            undo_label: Some("Update Project Properties".to_string()),
                            undo_coalesce_key: None,
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI UpdateProjectProperties: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwitchWorkpieceMaterialAndApplyPresets {
                material_id,
            } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::ApplyMatchingMaterialPresets {
                            workpiece_material: Some(ProjectMaterialSelection::builtin(
                                &material_id,
                            )),
                            undo_label: Some("Apply Matching Material Presets".to_string()),
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI ApplyMatchingMaterialPresets: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SwapProjectMachine {
                target_machine_id,
                sync_setups,
                prune_unused,
            } => {
                let cmd = build_p57_swap_machine_cmd(
                    self.app.project(),
                    &target_machine_id,
                    sync_setups,
                    prune_unused,
                )?;
                self.app
                    .execute_project_command_with_context_headless(cmd)
                    .map_err(|e| StepError::Execution(format!("GUI SwapProjectMachine: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                let before = P57ProjectPropsSnapshot::from_project(self.app.project());
                let (rejected, error_message) =
                    match build_p57_project_property_fault_cmd(self.app.project(), fault) {
                        Err(msg) => (true, msg),
                        Ok(cmd) => {
                            match self.app.execute_project_command_with_context_headless(cmd) {
                                Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                                Err(err) => (true, err.to_string()),
                            }
                        }
                    };
                let after = P57ProjectPropsSnapshot::from_project(self.app.project());
                *project = self.app.project().clone();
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
                let tool = build_p57_flat_endmill(self.app.project(), diameter_mm);
                let out = self
                    .app
                    .execute_project_command_with_context_headless(ProjectCommand::AddProjectTool {
                        tool: Box::new(tool),
                        undo_label: Some("Add Project Tool".to_string()),
                    })
                    .map_err(|e| StepError::Execution(format!("GUI AddProjectTool: {e}")))?;
                *project = self.app.project().clone();
                let CommandOutcome::ProjectToolAdded { tool_id, .. } = out else {
                    return Err(StepError::Execution(format!(
                        "unexpected GUI AddProjectTool outcome: {out:?}"
                    )));
                };
                Ok(ProjectToolsSketchCommandOutcome::ToolAdded { tool_id: tool_id.0 })
            }
            ProjectToolsSketchCommandRequest::UpdateProjectToolDiameter {
                tool_id,
                diameter_mm,
            } => {
                let tid = ToolId(tool_id.clone());
                let mut updated =
                    self.app.project().tool(&tid).cloned().ok_or_else(|| {
                        StepError::MissingState(format!("project tool '{tool_id}'"))
                    })?;
                if let CutterGeometry::FlatEndmill {
                    diameter_mm: ref mut d,
                    ref mut shank_diameter_mm,
                    ..
                } = updated.geometry
                {
                    *d = diameter_mm;
                    *shank_diameter_mm = diameter_mm;
                }
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::UpdateProjectTool {
                            tool_id: tid,
                            tool: Box::new(updated),
                            undo_label: Some("Update Project Tool".to_string()),
                            undo_coalesce_key: None,
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI UpdateProjectTool: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing,
            } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::SyncProjectTools {
                            tools: vec![*global_tool],
                            overwrite_existing,
                            prune_unused: false,
                            undo_label: Some("Sync Project Tools".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SyncProjectTools: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::RemoveProjectTool {
                            tool_id: ToolId(tool_id),
                            force: true,
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI RemoveProjectTool(force): {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::PruneUnusedProjectTools {
                            undo_label: Some("Prune Unused Tools".to_string()),
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI PruneUnusedProjectTools: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::UpsertProjectToolPreset {
                tool_id,
                preset_id,
                material_id,
                rpm,
                feed_mm_min,
            } => {
                let tid = ToolId(tool_id.clone());
                let tool =
                    self.app.project().tool(&tid).ok_or_else(|| {
                        StepError::MissingState(format!("project tool '{tool_id}'"))
                    })?;
                let preset =
                    build_p57_cutting_preset(tool, &preset_id, &material_id, rpm, feed_mm_min);
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::UpsertProjectToolPreset {
                            tool_id: tid,
                            preset: Box::new(preset),
                            undo_label: Some("Upsert Cutting Preset".to_string()),
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI UpsertProjectToolPreset: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidToolLibraryFault {
                primary_tool_id,
                clearing_tool_id,
                fault,
            } => {
                let before_tools = self.app.project().tools.clone();
                let cmd = build_p57_tool_fault_cmd(
                    self.app.project(),
                    &primary_tool_id,
                    &clearing_tool_id,
                    fault,
                );
                let (rejected, error_message) =
                    match self.app.execute_project_command_with_context_headless(cmd) {
                        Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                        Err(err) => (true, err.to_string()),
                    };
                let after_tools = self.app.project().tools.clone();
                *project = self.app.project().clone();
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
                let out = self
                    .app
                    .execute_project_command_with_context_headless(ProjectCommand::AddSketch {
                        sketch: Box::new(SketchLayer::new(String::new(), name, setup_id)),
                        initial_transform: None,
                        undo_label: Some("Add Sketch".to_string()),
                    })
                    .map_err(|e| StepError::Execution(format!("GUI AddSketch: {e}")))?;
                *project = self.app.project().clone();
                let CommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                    ..
                } = out
                else {
                    return Err(StepError::Execution(format!(
                        "unexpected GUI AddSketch outcome: {out:?}"
                    )));
                };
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
                let cmd = build_scaled_dxf_add_sketch_cmd(&setup_id, &dxf_bytes, scale_factor)?;
                let out = self
                    .app
                    .execute_project_command_with_context_headless(cmd)
                    .map_err(|e| StepError::Execution(format!("GUI AddSketch(import2d): {e}")))?;
                *project = self.app.project().clone();
                let CommandOutcome::SketchAdded {
                    sketch_idx,
                    sketch_id,
                    ..
                } = out
                else {
                    return Err(StepError::Execution(format!(
                        "unexpected GUI AddSketch(import2d) outcome: {out:?}"
                    )));
                };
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
                let dir = self.workspaces.alloc_dir("bdd_gui_p57_font")?;
                let font_path = TempWorkspacePool::write_file(&dir, &font_file_name, &font_bytes)?;
                let entry = build_custom_font_text_entry(
                    font_path.display().to_string(),
                    &font_bytes,
                    cap_height_mm,
                );
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::AddSketchEntity {
                            sketch_idx,
                            entity: SketchEntityInsert::Entry {
                                entry: Box::new(entry),
                            },
                            undo_label: Some("Add Custom Font Text".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI AddSketchEntity(text): {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::MoveSketchCircle {
                sketch_idx,
                entity_idx,
                dx_mm,
                dy_mm,
            } => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::MoveSketchEntity {
                            sketch_idx,
                            entity_idx,
                            dx: dx_mm,
                            dy: dy_mm,
                            undo_label: Some("Move Sketch Circle".to_string()),
                            undo_coalesce_key: None,
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI MoveSketchEntity: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebindSketchPlanarFace {
                sketch_idx,
                target_face_id,
            } => {
                let cad = cad_doc.ok_or_else(|| {
                    StepError::MissingState("cad_doc for GUI RebindSketchPlanarFace".to_string())
                })?;
                let setup_id = self.app.project().sketches[sketch_idx]
                    .anchor
                    .setup_id()
                    .to_string();
                let anchor = build_planar_face_anchor(&setup_id, cad, target_face_id)?;
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::UpdateSketchMetadata {
                            sketch_idx,
                            name: None,
                            visible: None,
                            cut_depth_default: None,
                            anchor: Some(anchor),
                            undo_label: Some("Rebind Sketch Face".to_string()),
                            undo_coalesce_key: None,
                        },
                    )
                    .map_err(|e| {
                        StepError::Execution(format!("GUI UpdateSketchMetadata(rebind): {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SetSketchVisibility {
                sketch_idx,
                visible,
            } => {
                // Exercises the fixed `set_sketch_visibility_headless` path directly so GUI
                // visibility toggle Undo parity is proved live.
                self.app
                    .set_sketch_visibility_headless(sketch_idx, visible)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI set_sketch_visibility_headless: {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::TransformSketchLayer {
                sketch_idx,
                scale_factor,
                shift_x_mm,
            } => {
                let transform = SketchTransform2D {
                    scale_xy: (scale_factor, scale_factor),
                    fit_width_mm: None,
                    fit_height_mm: None,
                    rotation_deg: 0.0,
                    translate_mm: (shift_x_mm, 0.0),
                    center_at_origin: false,
                    anchor: SketchTransformAnchor::GroupCenter,
                };
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::TransformSketchLayer {
                            sketch_idx,
                            transform,
                            undo_label: Some("Transform Sketch Layer".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI TransformSketchLayer: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                self.app
                    .execute_project_command_with_context_headless(
                        ProjectCommand::RebuildSketches {
                            sketch_idx: None,
                            undo_label: Some("Rebuild All Sketches".to_string()),
                        },
                    )
                    .map_err(|e| StepError::Execution(format!("GUI RebuildSketches: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidSketchFault {
                sketch_idx,
                existing_entity_id,
                fault,
            } => {
                let before_sketches = self.app.project().sketches.clone();
                let cmd = build_p57_sketch_fault_cmd(
                    self.app.project(),
                    sketch_idx,
                    &existing_entity_id,
                    fault,
                );
                let (rejected, error_message) =
                    match self.app.execute_project_command_with_context_headless(cmd) {
                        Ok(out) => (false, format!("unexpectedly succeeded: {out:?}")),
                        Err(err) => (true, err.to_string()),
                    };
                let after_sketches = self.app.project().sketches.clone();
                *project = self.app.project().clone();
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

    fn p57_gui_undo(
        &mut self,
        project: &mut ProjectDocument,
    ) -> Result<ProjectToolsSketchCommandOutcome, StepError> {
        let undone = self.app.undo_headless();
        *project = self.app.project().clone();
        Ok(ProjectToolsSketchCommandOutcome::Undone {
            label: undone.then(|| "GUI Undo".to_string()),
        })
    }
}
