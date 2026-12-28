//! `GuiDriver` implementations routing CAD Model Management, Associative Reload, Persistence
//! (`D8`), Read-Only Filtered Generation (`D9`), and standalone Undo through live `ChipCutterApp`
//! headless command execution (`execute_project_command_headless`, `reload_model_cad_headless`,
//! `create_new_project_headless`, `save_project_headless`, `generate_scoped_headless`, and
//! `undo_headless`).

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{CadDocument, ModelTransform, load_model_bytes_cad_doc};
use chip_project::{
    CommandError, CommandOutcome, ModelEntry, NewProjectSpec, ProjectCommand, ProjectDocument,
    ToolpathCache, compute_sha256_hex,
};

use super::GuiDriver;
use crate::{
    driver::{
        in_process::p58_ops::{build_fixed_box_new_project_spec, build_rotary_new_project_spec},
        load_part_cads_from_files,
        p58_types::{
            P58CommandOutcome, P58CommandRequest, P58ModelReloadFaultObs, P58ModelsSnapshot,
            P58PersistenceGenFaultObs, P58SaveAsObs,
        },
    },
    registry::StepError,
    steps::params::{P58ModelReloadFault, P58PersistenceGenFault},
};

impl GuiDriver {
    fn ensure_p58_scene_installed(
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

    pub(super) fn p58_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: P58CommandRequest,
    ) -> Result<P58CommandOutcome, StepError> {
        match req {
            P58CommandRequest::AddAuxiliaryPartModel {
                file_name,
                bytes,
                explicit_id,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let sha = compute_sha256_hex(&bytes);
                let entry =
                    ModelEntry::new(explicit_id.clone().unwrap_or_default(), file_name, sha);
                let res = self
                    .app
                    .execute_project_command_headless(ProjectCommand::AddModel {
                        entry,
                        explicit_id,
                        insert_at: None,
                        upsert: false,
                        record_undo: true,
                        undo_label: Some("Add Auxiliary Part Model".to_string()),
                    });
                *project = self.app.project().clone();
                match res {
                    Ok(CommandOutcome::ModelAdded {
                        model_id,
                        model_count,
                        ..
                    }) => Ok(P58CommandOutcome::ModelAdded {
                        model_id,
                        model_count,
                    }),
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected GUI AddModel outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!("GUI AddModel failed: {e}"))),
                }
            }

            P58CommandRequest::RemoveModel { model_id } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let res = self
                    .app
                    .execute_project_command_headless(ProjectCommand::RemoveModel { model_id });
                *project = self.app.project().clone();
                match res {
                    Ok(CommandOutcome::ModelRemoved {
                        model_id,
                        remaining_models,
                        ..
                    }) => Ok(P58CommandOutcome::ModelRemoved {
                        model_id,
                        remaining_models,
                    }),
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected GUI RemoveModel outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!("GUI RemoveModel failed: {e}"))),
                }
            }

            P58CommandRequest::TranslatePrimaryModel {
                shift_x_mm,
                shift_y_mm,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let mut xf = self
                    .app
                    .project()
                    .models
                    .first()
                    .map(|m| m.transform)
                    .unwrap_or(ModelTransform::IDENTITY);
                xf.translate_mm = [shift_x_mm, shift_y_mm, xf.translate_mm[2]];
                self.app
                    .execute_project_command_headless(ProjectCommand::TransformModel {
                        model_idx: 0,
                        transform: xf,
                        undo_label: Some("Translate Primary Part Model".to_string()),
                    })
                    .map_err(|e| StepError::Execution(format!("GUI TransformModel failed: {e}")))?;
                *project = self.app.project().clone();
                Ok(P58CommandOutcome::ModelTransformed)
            }

            P58CommandRequest::UpdatePrimaryModelMetadata {
                role,
                unit_override,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let res = self.app.execute_project_command_headless(
                    ProjectCommand::UpdateModelMetadata {
                        model_idx: 0,
                        role,
                        unit_override,
                        undo_label: Some("Update Model Metadata".to_string()),
                    },
                );
                *project = self.app.project().clone();
                match res {
                    Ok(CommandOutcome::ModelMetadataUpdated { changed, .. }) => {
                        Ok(P58CommandOutcome::ModelMetadataUpdated { changed })
                    }
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected GUI UpdateModelMetadata outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!(
                        "GUI UpdateModelMetadata failed: {e}"
                    ))),
                }
            }

            P58CommandRequest::ReloadPrimaryModelCad {
                file_name,
                step_bytes,
                allow_needs_repick,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let new_doc = load_model_bytes_cad_doc(&file_name, &step_bytes, None)
                    .map_err(|e| StepError::Execution(format!("parse revised CAD: {e}")))?;
                let new_sha = compute_sha256_hex(&step_bytes);
                let before = P58ModelsSnapshot::from_project(self.app.project());
                let res = self.app.reload_model_cad_headless(
                    0,
                    new_doc,
                    new_sha.clone(),
                    Some(file_name),
                    allow_needs_repick,
                );
                *project = self.app.project().clone();
                match res {
                    Ok(report) => Ok(P58CommandOutcome::ModelReloaded {
                        new_sha256: new_sha,
                        rebound_dirty_count: report.rebound_dirty_count,
                        needs_repick_count: report.needs_repick_count,
                    }),
                    Err(err @ CommandError::ReloadNeedsRepickRejected { .. }) => {
                        let after = P58ModelsSnapshot::from_project(self.app.project());
                        Ok(P58CommandOutcome::ModelReloadFaultObserved(
                            P58ModelReloadFaultObs {
                                fault: P58ModelReloadFault::ReloadNeedsRepickRejected,
                                rejected: true,
                                error_message: err.to_string(),
                                before,
                                after,
                            },
                        ))
                    }
                    Err(e) => Err(StepError::Execution(format!(
                        "GUI ReloadModelCad failed: {e}"
                    ))),
                }
            }

            P58CommandRequest::SubmitInvalidModelReloadFault {
                fault,
                aux_file_name,
                aux_bytes,
                incompatible_step_name,
                incompatible_step_bytes,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let before = P58ModelsSnapshot::from_project(self.app.project());
                let existing_id = self
                    .app
                    .project()
                    .models
                    .first()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                let err_res: Result<(), CommandError> = match fault {
                    P58ModelReloadFault::DuplicateModelId => {
                        let sha = compute_sha256_hex(&aux_bytes);
                        self.app
                            .execute_project_command_headless(ProjectCommand::AddModel {
                                entry: ModelEntry::new(&existing_id, aux_file_name, sha),
                                explicit_id: Some(existing_id),
                                insert_at: None,
                                upsert: false,
                                record_undo: true,
                                undo_label: None,
                            })
                            .map(|_| ())
                    }
                    P58ModelReloadFault::UnknownModelId => self
                        .app
                        .execute_project_command_headless(ProjectCommand::RemoveModel {
                            model_id: "nonexistent_model_id_999".to_string(),
                        })
                        .map(|_| ()),
                    P58ModelReloadFault::NonFiniteModelTransform => self
                        .app
                        .execute_project_command_headless(ProjectCommand::TransformModel {
                            model_idx: 0,
                            transform: ModelTransform {
                                translate_mm: [f64::NAN, 0.0, 0.0],
                                ..ModelTransform::IDENTITY
                            },
                            undo_label: None,
                        })
                        .map(|_| ()),
                    P58ModelReloadFault::OutOfRangeModelIndex => self
                        .app
                        .execute_project_command_headless(ProjectCommand::TransformModel {
                            model_idx: 99,
                            transform: ModelTransform {
                                translate_mm: [5.0, 0.0, 0.0],
                                ..ModelTransform::IDENTITY
                            },
                            undo_label: None,
                        })
                        .map(|_| ()),
                    P58ModelReloadFault::ReloadNeedsRepickRejected => {
                        let bad_doc = load_model_bytes_cad_doc(
                            &incompatible_step_name,
                            &incompatible_step_bytes,
                            None,
                        )
                        .map_err(|e| StepError::Execution(format!("parse incompat STEP: {e}")))?;
                        let sha = compute_sha256_hex(&incompatible_step_bytes);
                        self.app
                            .reload_model_cad_headless(
                                0,
                                bad_doc,
                                sha,
                                Some(incompatible_step_name),
                                false,
                            )
                            .map(|_| ())
                    }
                };
                *project = self.app.project().clone();
                let after = P58ModelsSnapshot::from_project(self.app.project());
                let (rejected, error_message) = match err_res {
                    Ok(()) => (false, String::new()),
                    Err(e) => (true, e.to_string()),
                };
                Ok(P58CommandOutcome::ModelReloadFaultObserved(
                    P58ModelReloadFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }

            P58CommandRequest::CreateNewProjectRotary {
                stock_len_mm,
                stock_diam_mm,
            } => {
                let spec = build_rotary_new_project_spec(stock_len_mm, stock_diam_mm);
                self.app
                    .create_new_project_headless(spec)
                    .map_err(|e| StepError::Execution(format!("GUI create_new rotary: {e}")))?;
                self.dirty_live_gui_state = true;
                *project = self.app.project().clone();
                let machine_id = project.machine_id.clone().unwrap_or_default();
                Ok(P58CommandOutcome::NewProjectCreated { machine_id })
            }

            P58CommandRequest::CreateNewProjectFixedBox {
                box_x_mm,
                box_y_mm,
                box_z_mm,
            } => {
                let spec = build_fixed_box_new_project_spec(box_x_mm, box_y_mm, box_z_mm);
                self.app
                    .create_new_project_headless(spec)
                    .map_err(|e| StepError::Execution(format!("GUI create_new box: {e}")))?;
                self.dirty_live_gui_state = true;
                *project = self.app.project().clone();
                let machine_id = project.machine_id.clone().unwrap_or_default();
                Ok(P58CommandOutcome::NewProjectCreated { machine_id })
            }

            P58CommandRequest::SaveProjectAs {
                source_dir,
                output_dir,
                output_file_name,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                std::fs::create_dir_all(&output_dir)
                    .map_err(|e| StepError::Execution(format!("create output_dir: {e}")))?;
                let dest = output_dir.join(&output_file_name);
                self.app.set_project_dir_headless(Some(&source_dir));
                self.app
                    .save_project_headless(&dest)
                    .map_err(|e| StepError::Execution(format!("GUI save_project_headless: {e}")))?;
                *project = self.app.project().clone();
                let reloaded = ProjectDocument::load_from_path(&dest)
                    .map_err(|e| StepError::Execution(format!("reload saved GUI project: {e}")))?;
                Ok(P58CommandOutcome::ProjectSavedAs(Box::new(P58SaveAsObs {
                    source_dir,
                    output_dir,
                    saved_project_path: dest,
                    reloaded_project: reloaded,
                })))
            }

            P58CommandRequest::RunFilteredGeneration { target_op_id } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let report = self
                    .app
                    .generate_scoped_headless(None, Some(&target_op_id))
                    .map_err(|e| StepError::Execution(format!("GUI filtered generate: {e}")))?;
                *project = self.app.project().clone();
                *cache = self.app.toolpath_cache().clone();
                if !report.is_ok() {
                    return Err(StepError::Execution(format!(
                        "GUI filtered generation errors: {:?}",
                        report.errors
                    )));
                }
                let generated_op_ids = report
                    .generated
                    .into_iter()
                    .map(|(_, op_id, _)| op_id)
                    .collect();
                Ok(P58CommandOutcome::FilteredGenerationCompleted { generated_op_ids })
            }

            P58CommandRequest::SubmitInvalidPersistenceGenFault { fault } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                let err_res: Result<(), CommandError> = match fault {
                    P58PersistenceGenFault::BlankNewProjectName => self
                        .app
                        .create_new_project_headless(NewProjectSpec::new("   ")),
                    P58PersistenceGenFault::UnknownNewProjectMachine => {
                        let mut spec = NewProjectSpec::new("Valid Job");
                        spec.machine_id = Some("nonexistent-machine-xyz-999".to_string());
                        self.app.create_new_project_headless(spec)
                    }
                    P58PersistenceGenFault::UnknownFilteredOpId => self
                        .app
                        .generate_scoped_headless(None, Some("op_does_not_exist_999"))
                        .map(|_| ()),
                };
                let (rejected, error_message) = match err_res {
                    Ok(()) => (false, String::new()),
                    Err(e) => (true, e.to_string()),
                };
                Ok(P58CommandOutcome::PersistenceGenFaultObserved(
                    P58PersistenceGenFaultObs {
                        fault,
                        rejected,
                        error_message,
                    },
                ))
            }

            P58CommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                self.ensure_p58_scene_installed(project, model_files, cad_doc, cad_revision, cache);
                self.app
                    .execute_project_command_headless(ProjectCommand::RenameSetup {
                        setup_idx,
                        name: new_name.clone(),
                    })
                    .map_err(|e| StepError::Execution(format!("GUI RenameSetup: {e}")))?;
                *project = self.app.project().clone();
                Ok(P58CommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name,
                })
            }

            P58CommandRequest::Undo => {
                let undone = self.app.undo_headless();
                *project = self.app.project().clone();
                if !undone {
                    return Err(StepError::Execution(
                        "GUI Undo stack was unexpectedly empty".to_string(),
                    ));
                }
                Ok(P58CommandOutcome::Undone { label: None })
            }
        }
    }
}
