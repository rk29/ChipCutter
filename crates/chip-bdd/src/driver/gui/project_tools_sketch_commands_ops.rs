//! `GuiDriver` implementations routing Project Properties, Material Presets, Machine Swap,
//! Embedded Project Tool Library, 2D Sketches, Typography, Vector Import, Layer Transforms, and
//! interactive Undo through live `ChipCutterApp` UI-panel & modal headless hooks.

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::CadDocument;
use chip_math::ParamLength;
use chip_project::{ProjectDocument, SwapToolChoice, ToolpathCache};
use chip_sketch::{
    DxfImportOptions, SketchEntity, SketchEntityEntry, SketchLayer, SketchTransform2D,
    SketchTransformAnchor, VectorImportUnits, import_dxf_bytes,
};
use chip_tools::{CutterGeometry, ProjectMaterialSelection, ToolId};

use super::GuiDriver;
use crate::{
    driver::{
        TempWorkspacePool,
        in_process::project_tools_sketch_commands_ops::{
            build_custom_font_text_entry, build_p57_cutting_preset, build_p57_flat_endmill,
            build_planar_face_anchor, resolve_builtin_machine,
        },
        load_part_cads_from_files,
        project_tools_sketch_commands_types::{
            P57ProjectPropertyFaultObs, P57ProjectPropsSnapshot, P57SketchFaultObs,
            P57ToolLibraryFaultObs, ProjectToolsSketchCommandOutcome,
            ProjectToolsSketchCommandRequest,
        },
    },
    registry::StepError,
    steps::params::{ProjectPropertyFault, SketchAuthoringFault, ToolLibraryFault},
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
                    .update_project_properties_ui_headless(
                        &self.ctx,
                        None,
                        display_units,
                        None,
                        machine_id,
                        machine_definition,
                        sync_setups,
                        false,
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
                    .apply_matching_material_presets_ui_headless(
                        &self.ctx,
                        Some(ProjectMaterialSelection::builtin(&material_id)),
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
                let target_machine = resolve_builtin_machine(&target_machine_id)?;
                let plan = self.app.project().plan_machine_tool_swap(&target_machine);
                let choices: BTreeMap<ToolId, SwapToolChoice> = plan
                    .entries
                    .into_iter()
                    .map(|e| (e.current_tool.id, SwapToolChoice::from(e.suggested)))
                    .collect();
                self.app
                    .swap_project_machine_ui_headless(
                        &self.ctx,
                        target_machine.id.clone(),
                        Some(Box::new(target_machine)),
                        sync_setups,
                        choices,
                        prune_unused,
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SwapProjectMachine: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SubmitInvalidProjectPropertyFault { fault } => {
                let before = P57ProjectPropsSnapshot::from_project(self.app.project());
                let res = match fault {
                    ProjectPropertyFault::BlankProjectName => {
                        self.app.update_project_properties_ui_headless(
                            &self.ctx,
                            Some("   ".to_string()),
                            None,
                            None,
                            None,
                            None,
                            false,
                            false,
                        )
                    }
                    ProjectPropertyFault::UnknownMachineProfile => {
                        self.app.update_project_properties_ui_headless(
                            &self.ctx,
                            None,
                            None,
                            None,
                            Some("nonexistent_machine_profile_p57".to_string()),
                            None,
                            false,
                            false,
                        )
                    }
                    ProjectPropertyFault::UnknownDisplayUnit => {
                        Err("unknown display unit 'furlongs'".to_string())
                    }
                    ProjectPropertyFault::InvalidSwapTargetMachine => {
                        self.app.swap_project_machine_ui_headless(
                            &self.ctx,
                            "nonexistent_swap_machine_p57".to_string(),
                            None,
                            true,
                            BTreeMap::new(),
                            false,
                        )
                    }
                    ProjectPropertyFault::UnknownSwapReplacementCutter => {
                        let src_tid = self
                            .app
                            .project()
                            .tools
                            .first()
                            .map(|t| t.id.clone())
                            .unwrap_or_else(|| ToolId("flat_6mm".to_string()));
                        let mut choices = BTreeMap::new();
                        choices.insert(
                            src_tid,
                            SwapToolChoice::ReplaceWithId {
                                replacement_tool_id: ToolId(
                                    "nonexistent_swap_cutter_p57".to_string(),
                                ),
                            },
                        );
                        self.app.swap_project_machine_ui_headless(
                            &self.ctx,
                            chip_machines::CARVERA_MACHINE_ID.to_string(),
                            None,
                            true,
                            choices,
                            false,
                        )
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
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
                let tool_id = self
                    .app
                    .add_project_tool_ui_headless(&self.ctx, tool)
                    .map_err(|e| StepError::Execution(format!("GUI AddProjectTool: {e}")))?;
                *project = self.app.project().clone();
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
                    .update_project_tool_ui_headless(&self.ctx, tid, updated)
                    .map_err(|e| StepError::Execution(format!("GUI UpdateProjectTool: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::SyncProjectToolsFromGlobal {
                global_tool,
                overwrite_existing,
            } => {
                self.app
                    .sync_project_tools_ui_headless(
                        &self.ctx,
                        vec![*global_tool],
                        overwrite_existing,
                        false,
                    )
                    .map_err(|e| StepError::Execution(format!("GUI SyncProjectTools: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::ForceRemoveProjectTool { tool_id } => {
                self.app
                    .remove_project_tool_ui_headless(&self.ctx, ToolId(tool_id), true)
                    .map_err(|e| {
                        StepError::Execution(format!("GUI RemoveProjectTool(force): {e}"))
                    })?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::PruneUnusedProjectTools => {
                self.app
                    .prune_unused_project_tools_ui_headless(&self.ctx)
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
                    .upsert_project_tool_preset_ui_headless(&self.ctx, tid, preset)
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
                let res = match fault {
                    ToolLibraryFault::DuplicateCutterId => {
                        let mut dup = build_p57_flat_endmill(self.app.project(), 6.0);
                        dup.id = ToolId(primary_tool_id);
                        self.app
                            .add_project_tool_ui_headless(&self.ctx, dup)
                            .map(|_| ())
                    }
                    ToolLibraryFault::InvalidCutterGeometry => {
                        let mut bad = build_p57_flat_endmill(self.app.project(), 6.0);
                        bad.id = ToolId("p57_invalid_geom_tool".to_string());
                        if let CutterGeometry::FlatEndmill {
                            ref mut diameter_mm,
                            ..
                        } = bad.geometry
                        {
                            *diameter_mm = 0.0;
                        }
                        self.app
                            .add_project_tool_ui_headless(&self.ctx, bad)
                            .map(|_| ())
                    }
                    ToolLibraryFault::ReferencedPrimaryCutterWithoutForce => self
                        .app
                        .remove_project_tool_ui_headless(&self.ctx, ToolId(primary_tool_id), false),
                    ToolLibraryFault::ReferencedVCarveClearingCutterWithoutForce => {
                        self.app.remove_project_tool_ui_headless(
                            &self.ctx,
                            ToolId(clearing_tool_id),
                            false,
                        )
                    }
                    ToolLibraryFault::UnknownCutterId => self.app.remove_project_tool_ui_headless(
                        &self.ctx,
                        ToolId("nonexistent_cutter_p57".to_string()),
                        false,
                    ),
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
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
                let (sketch_idx, sketch_id) = self
                    .app
                    .add_sketch_ui_headless(
                        &self.ctx,
                        SketchLayer::new(String::new(), name, setup_id),
                        None,
                    )
                    .map_err(|e| StepError::Execution(format!("GUI AddSketch: {e}")))?;
                *project = self.app.project().clone();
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
                let rep = import_dxf_bytes(
                    &dxf_bytes,
                    &DxfImportOptions {
                        sketch_id: String::new(),
                        setup_id,
                        units: VectorImportUnits::Millimeters,
                        join_tolerance_mm: 0.05,
                        sketch_name: "Imported Scaled DXF".to_string(),
                        ..DxfImportOptions::default()
                    },
                )
                .map_err(|e| StepError::Execution(format!("import DXF for GUI: {e}")))?;
                let xform = SketchTransform2D {
                    scale_xy: (scale_factor, scale_factor),
                    fit_width_mm: None,
                    fit_height_mm: None,
                    rotation_deg: 0.0,
                    translate_mm: (0.0, 0.0),
                    center_at_origin: false,
                    anchor: SketchTransformAnchor::GroupCenter,
                };
                let (sketch_idx, sketch_id) = self
                    .app
                    .add_sketch_ui_headless(&self.ctx, rep.sketch, Some(xform))
                    .map_err(|e| StepError::Execution(format!("GUI AddSketch(import2d): {e}")))?;
                *project = self.app.project().clone();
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
                    .add_sketch_entity_entry_ui_headless(&self.ctx, sketch_idx, entry)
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
                    .move_sketch_entity_idx_ui_headless(
                        &self.ctx, sketch_idx, entity_idx, dx_mm, dy_mm,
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
                    .update_sketch_metadata_ui_headless(
                        &self.ctx,
                        sketch_idx,
                        None,
                        None,
                        None,
                        Some(anchor),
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
                    .transform_sketch_layer_ui_headless(&self.ctx, sketch_idx, transform)
                    .map_err(|e| StepError::Execution(format!("GUI TransformSketchLayer: {e}")))?;
                *project = self.app.project().clone();
                Ok(ProjectToolsSketchCommandOutcome::Done)
            }
            ProjectToolsSketchCommandRequest::RebuildAllSketches => {
                self.app
                    .rebuild_sketches_ui_headless(&self.ctx, None)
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
                let setup_id = self
                    .app
                    .project()
                    .setups
                    .first()
                    .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
                let res = match fault {
                    SketchAuthoringFault::BlankSketchName => self
                        .app
                        .add_sketch_ui_headless(
                            &self.ctx,
                            SketchLayer::new(String::new(), "   ", setup_id),
                            None,
                        )
                        .map(|_| ()),
                    SketchAuthoringFault::DuplicateEntityId => {
                        self.app.add_sketch_entity_entry_ui_headless(
                            &self.ctx,
                            sketch_idx,
                            SketchEntityEntry {
                                id: existing_entity_id,
                                name: "Duplicate Circle".to_string(),
                                sub_layer: None,
                                is_construction: false,
                                entity: SketchEntity::Circle {
                                    center_x: ParamLength::from_mm(0.0),
                                    center_y: ParamLength::from_mm(0.0),
                                    center_xy: None,
                                    diameter: ParamLength::from_mm(10.0),
                                },
                            },
                        )
                    }
                    SketchAuthoringFault::NonFiniteMoveOffset => {
                        self.app.move_sketch_entity_idx_ui_headless(
                            &self.ctx,
                            sketch_idx,
                            0,
                            f64::NAN,
                            0.0,
                        )
                    }
                    SketchAuthoringFault::ZeroLayerScaleFactor => {
                        self.app.transform_sketch_layer_ui_headless(
                            &self.ctx,
                            sketch_idx,
                            SketchTransform2D {
                                scale_xy: (0.0, 0.0),
                                fit_width_mm: None,
                                fit_height_mm: None,
                                rotation_deg: 0.0,
                                translate_mm: (0.0, 0.0),
                                center_at_origin: false,
                                anchor: SketchTransformAnchor::GroupCenter,
                            },
                        )
                    }
                    SketchAuthoringFault::OutOfRangeSketchIndex => {
                        let oob = self.app.project().sketches.len().saturating_add(5);
                        self.app.rebuild_sketches_ui_headless(&self.ctx, Some(oob))
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, "unexpectedly succeeded".to_string()),
                    Err(err) => (true, err),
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
