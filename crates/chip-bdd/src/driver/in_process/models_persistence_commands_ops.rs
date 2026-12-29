//! `InProcessDriver` implementations routing CAD Model Management, Associative Reload,
//! Persistence (`D8`), Read-Only Filtered Generation (`D9`), and standalone Undo strictly through
//! `ProjectSession`.

use std::collections::BTreeMap;

use chip_cad::{CadDocument, ModelTransform, TopologyGraph, load_model_bytes_cad_doc};
use chip_project::{
    CommandError, CommandOutcome, GenerationScope, ModelEntry, NewProjectSpec, NewProjectStockSpec,
    ProjectCommand, ProjectDocument, ProjectSession, QueryContext, ToolpathCache,
    compute_sha256_hex,
};

use super::InProcessDriver;
use crate::{
    driver::{
        load_part_cads_from_files,
        models_persistence_commands_types::{
            ModelsPersistenceCommandOutcome, ModelsPersistenceCommandRequest,
            P58ModelReloadFaultObs, P58ModelsSnapshot, P58PersistenceGenFaultObs, P58SaveAsObs,
        },
    },
    registry::StepError,
    steps::params::{ModelReloadFault, PersistenceGenFault},
};

/// Builds a canonical `NewProjectSpec` for a 4-axis rotary-capable machine with cylindrical stock.
#[must_use]
pub(crate) fn build_rotary_new_project_spec(
    stock_len_mm: f64,
    stock_diam_mm: f64,
) -> NewProjectSpec {
    let mut spec = NewProjectSpec::new("Rotary Parity Job");
    spec.machine_id = Some("carvera".to_string());
    spec.stock = Some(NewProjectStockSpec::FixedCylinder {
        diameter_mm: stock_diam_mm,
        length_mm: stock_len_mm,
        axis: None,
    });
    spec.enable_rotary = true;
    spec
}

/// Builds a canonical `NewProjectSpec` for a 3-axis machine with fixed-box stock.
#[must_use]
pub(crate) fn build_fixed_box_new_project_spec(
    box_x_mm: f64,
    box_y_mm: f64,
    box_z_mm: f64,
) -> NewProjectSpec {
    let mut spec = NewProjectSpec::new("Fixed Box Parity Job");
    spec.machine_id = Some("milo-1.5".to_string());
    spec.stock = Some(NewProjectStockSpec::FixedBox {
        width_x_mm: box_x_mm,
        depth_y_mm: box_y_mm,
        height_z_mm: box_z_mm,
        z_align: None,
    });
    spec
}

impl InProcessDriver {
    fn ensure_p58_session<'a>(&'a mut self, project: &ProjectDocument) -> &'a mut ProjectSession {
        self.p58_session
            .get_or_insert_with(|| ProjectSession::new(project.clone()))
    }

    pub(super) fn p58_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        cad_doc: Option<&CadDocument>,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        req: ModelsPersistenceCommandRequest,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        match req {
            ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
                file_name,
                bytes,
                explicit_id,
            } => {
                let sha = compute_sha256_hex(&bytes);
                let entry =
                    ModelEntry::new(explicit_id.clone().unwrap_or_default(), file_name, sha);
                let session = self.ensure_p58_session(project);
                let res = session.execute(ProjectCommand::AddModel {
                    entry,
                    explicit_id,
                    insert_at: None,
                    upsert: false,
                    record_undo: true,
                    undo_label: Some("Add Auxiliary Part Model".to_string()),
                });
                *project = session.doc().clone();
                match res {
                    Ok(CommandOutcome::ModelAdded {
                        model_id,
                        model_count,
                        ..
                    }) => Ok(ModelsPersistenceCommandOutcome::ModelAdded {
                        model_id,
                        model_count,
                    }),
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected AddModel outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!("AddModel failed: {e}"))),
                }
            }

            ModelsPersistenceCommandRequest::RemoveModel { model_id } => {
                let session = self.ensure_p58_session(project);
                let res = session.execute(ProjectCommand::RemoveModel { model_id });
                *project = session.doc().clone();
                match res {
                    Ok(CommandOutcome::ModelRemoved {
                        model_id,
                        remaining_models,
                        ..
                    }) => Ok(ModelsPersistenceCommandOutcome::ModelRemoved {
                        model_id,
                        remaining_models,
                    }),
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected RemoveModel outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!("RemoveModel failed: {e}"))),
                }
            }

            ModelsPersistenceCommandRequest::TranslatePrimaryModel {
                shift_x_mm,
                shift_y_mm,
            } => {
                let session = self.ensure_p58_session(project);
                let mut xf = session
                    .doc()
                    .models
                    .first()
                    .map(|m| m.transform)
                    .unwrap_or(ModelTransform::IDENTITY);
                xf.translate_mm = [shift_x_mm, shift_y_mm, xf.translate_mm[2]];
                let res = session.execute(ProjectCommand::TransformModel {
                    model_idx: 0,
                    transform: xf,
                    undo_label: Some("Translate Primary Part Model".to_string()),
                });
                *project = session.doc().clone();
                res.map_err(|e| StepError::Execution(format!("TransformModel failed: {e}")))?;
                Ok(ModelsPersistenceCommandOutcome::ModelTransformed)
            }

            ModelsPersistenceCommandRequest::UpdatePrimaryModelMetadata {
                role,
                unit_override,
            } => {
                let session = self.ensure_p58_session(project);
                let res = session.execute(ProjectCommand::UpdateModelMetadata {
                    model_idx: 0,
                    role,
                    unit_override,
                    undo_label: Some("Update Model Metadata".to_string()),
                });
                *project = session.doc().clone();
                match res {
                    Ok(CommandOutcome::ModelMetadataUpdated { changed, .. }) => {
                        Ok(ModelsPersistenceCommandOutcome::ModelMetadataUpdated { changed })
                    }
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected UpdateModelMetadata outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!(
                        "UpdateModelMetadata failed: {e}"
                    ))),
                }
            }

            ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
                file_name,
                step_bytes,
                allow_needs_repick,
            } => {
                let new_doc = load_model_bytes_cad_doc(&file_name, &step_bytes, None)
                    .map_err(|e| StepError::Execution(format!("parse revised CAD: {e}")))?;
                let topo = TopologyGraph::build(&new_doc);
                let new_sha = compute_sha256_hex(&step_bytes);
                let before = P58ModelsSnapshot::from_project(project);
                let session = self.ensure_p58_session(project);
                let qctx = QueryContext::empty()
                    .with_primary_cad(&new_doc)
                    .with_reload_topo(&topo);
                let res = session.execute_with_context(
                    ProjectCommand::ReloadModelCad {
                        model_idx: 0,
                        new_sha256: new_sha.clone(),
                        new_stored_path: Some(file_name),
                        allow_needs_repick,
                        undo_label: Some("Reload Primary Model CAD".to_string()),
                    },
                    &qctx,
                );
                *project = session.doc().clone();
                match res {
                    Ok(CommandOutcome::ModelCadReloaded { report, .. }) => {
                        Ok(ModelsPersistenceCommandOutcome::ModelReloaded {
                            new_sha256: new_sha,
                            rebound_dirty_count: report.rebound_dirty_count,
                            needs_repick_count: report.needs_repick_count,
                        })
                    }
                    Err(err @ CommandError::ReloadNeedsRepickRejected { .. }) => {
                        let after = P58ModelsSnapshot::from_project(project);
                        Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
                            P58ModelReloadFaultObs {
                                fault: ModelReloadFault::ReloadNeedsRepickRejected,
                                rejected: true,
                                error_message: err.to_string(),
                                before,
                                after,
                            },
                        ))
                    }
                    Ok(other) => Err(StepError::Execution(format!(
                        "unexpected ReloadModelCad outcome: {other:?}"
                    ))),
                    Err(e) => Err(StepError::Execution(format!("ReloadModelCad failed: {e}"))),
                }
            }

            ModelsPersistenceCommandRequest::SubmitInvalidModelReloadFault {
                fault,
                aux_file_name,
                aux_bytes,
                incompatible_step_name,
                incompatible_step_bytes,
            } => {
                let before = P58ModelsSnapshot::from_project(project);
                let existing_id = project
                    .models
                    .first()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                let session = self.ensure_p58_session(project);
                let res = match fault {
                    ModelReloadFault::DuplicateModelId => {
                        let sha = compute_sha256_hex(&aux_bytes);
                        session.execute(ProjectCommand::AddModel {
                            entry: ModelEntry::new(&existing_id, aux_file_name, sha),
                            explicit_id: Some(existing_id),
                            insert_at: None,
                            upsert: false,
                            record_undo: true,
                            undo_label: None,
                        })
                    }
                    ModelReloadFault::UnknownModelId => {
                        session.execute(ProjectCommand::RemoveModel {
                            model_id: "nonexistent_model_id_999".to_string(),
                        })
                    }
                    ModelReloadFault::NonFiniteModelTransform => {
                        session.execute(ProjectCommand::TransformModel {
                            model_idx: 0,
                            transform: ModelTransform {
                                translate_mm: [f64::NAN, 0.0, 0.0],
                                ..ModelTransform::IDENTITY
                            },
                            undo_label: None,
                        })
                    }
                    ModelReloadFault::OutOfRangeModelIndex => {
                        session.execute(ProjectCommand::TransformModel {
                            model_idx: 99,
                            transform: ModelTransform {
                                translate_mm: [5.0, 0.0, 0.0],
                                ..ModelTransform::IDENTITY
                            },
                            undo_label: None,
                        })
                    }
                    ModelReloadFault::ReloadNeedsRepickRejected => {
                        let bad_doc = load_model_bytes_cad_doc(
                            &incompatible_step_name,
                            &incompatible_step_bytes,
                            None,
                        )
                        .map_err(|e| StepError::Execution(format!("parse incompat STEP: {e}")))?;
                        let topo = TopologyGraph::build(&bad_doc);
                        let sha = compute_sha256_hex(&incompatible_step_bytes);
                        let qctx = QueryContext::empty()
                            .with_primary_cad(&bad_doc)
                            .with_reload_topo(&topo);
                        session.execute_with_context(
                            ProjectCommand::ReloadModelCad {
                                model_idx: 0,
                                new_sha256: sha,
                                new_stored_path: Some(incompatible_step_name),
                                allow_needs_repick: false,
                                undo_label: None,
                            },
                            &qctx,
                        )
                    }
                };
                *project = session.doc().clone();
                let after = P58ModelsSnapshot::from_project(project);
                let (rejected, error_message) = match res {
                    Ok(_) => (false, String::new()),
                    Err(e) => (true, e.to_string()),
                };
                Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
                    P58ModelReloadFaultObs {
                        fault,
                        rejected,
                        error_message,
                        before,
                        after,
                    },
                ))
            }

            ModelsPersistenceCommandRequest::CreateNewProjectRotary {
                stock_len_mm,
                stock_diam_mm,
            } => {
                let spec = build_rotary_new_project_spec(stock_len_mm, stock_diam_mm);
                let session = ProjectSession::create_new(spec)
                    .map_err(|e| StepError::Execution(format!("create_new rotary failed: {e}")))?;
                let machine_id = session.doc().machine_id.clone().unwrap_or_default();
                *project = session.doc().clone();
                self.p58_session = Some(session);
                Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
            }

            ModelsPersistenceCommandRequest::CreateNewProjectFixedBox {
                box_x_mm,
                box_y_mm,
                box_z_mm,
            } => {
                let spec = build_fixed_box_new_project_spec(box_x_mm, box_y_mm, box_z_mm);
                let session = ProjectSession::create_new(spec)
                    .map_err(|e| StepError::Execution(format!("create_new box failed: {e}")))?;
                let machine_id = session.doc().machine_id.clone().unwrap_or_default();
                *project = session.doc().clone();
                self.p58_session = Some(session);
                Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
            }

            ModelsPersistenceCommandRequest::SaveProjectAs {
                source_dir,
                output_dir,
                output_file_name,
            } => {
                std::fs::create_dir_all(&output_dir)
                    .map_err(|e| StepError::Execution(format!("create output_dir: {e}")))?;
                let dest = output_dir.join(&output_file_name);
                let session = self.ensure_p58_session(project);
                session
                    .save_to_path(&dest, Some(&source_dir))
                    .map_err(|e| StepError::Execution(format!("save_to_path failed: {e}")))?;
                *project = session.doc().clone();
                let reloaded = ProjectDocument::load_from_path(&dest)
                    .map_err(|e| StepError::Execution(format!("reload saved project: {e}")))?;
                Ok(ModelsPersistenceCommandOutcome::ProjectSavedAs(Box::new(
                    P58SaveAsObs {
                        source_dir,
                        output_dir,
                        saved_project_path: dest,
                        reloaded_project: reloaded,
                    },
                )))
            }

            ModelsPersistenceCommandRequest::RunFilteredGeneration { target_op_id } => {
                let mut part_cads = if !model_files.is_empty() {
                    load_part_cads_from_files(project, model_files).unwrap_or_default()
                } else {
                    BTreeMap::new()
                };
                if part_cads.is_empty()
                    && let Some(cad) = cad_doc
                {
                    let pid = project
                        .primary_part_model()
                        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                    part_cads.insert(pid, cad.clone());
                }
                let session = self.ensure_p58_session(project);
                let scope = GenerationScope::from_filters(session.doc(), None, Some(&target_op_id))
                    .map_err(|e| StepError::Execution(format!("GenerationScope failed: {e}")))?;
                let report = session.generate_blocking_with_parts_filtered(
                    &part_cads,
                    None,
                    cache,
                    cad_revision,
                    &scope,
                );
                *project = session.doc().clone();
                if !report.is_ok() {
                    return Err(StepError::Execution(format!(
                        "filtered generation errors: {:?}",
                        report.errors
                    )));
                }
                let generated_op_ids = report
                    .generated
                    .into_iter()
                    .map(|(_, op_id, _)| op_id)
                    .collect();
                Ok(
                    ModelsPersistenceCommandOutcome::FilteredGenerationCompleted {
                        generated_op_ids,
                    },
                )
            }

            ModelsPersistenceCommandRequest::SubmitInvalidPersistenceGenFault { fault } => {
                let res: Result<(), CommandError> = match fault {
                    PersistenceGenFault::BlankNewProjectName => {
                        ProjectSession::create_new(NewProjectSpec::new("   ")).map(|_| ())
                    }
                    PersistenceGenFault::UnknownNewProjectMachine => {
                        let mut spec = NewProjectSpec::new("Valid Job");
                        spec.machine_id = Some("nonexistent-machine-xyz-999".to_string());
                        ProjectSession::create_new(spec).map(|_| ())
                    }
                    PersistenceGenFault::UnknownFilteredOpId => {
                        GenerationScope::from_filters(project, None, Some("op_does_not_exist_999"))
                            .map(|_| ())
                    }
                };
                let (rejected, error_message) = match res {
                    Ok(()) => (false, String::new()),
                    Err(e) => (true, e.to_string()),
                };
                Ok(
                    ModelsPersistenceCommandOutcome::PersistenceGenFaultObserved(
                        P58PersistenceGenFaultObs {
                            fault,
                            rejected,
                            error_message,
                        },
                    ),
                )
            }

            ModelsPersistenceCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                let session = self.ensure_p58_session(project);
                let res = session.execute(ProjectCommand::RenameSetup {
                    setup_idx,
                    name: new_name.clone(),
                });
                *project = session.doc().clone();
                res.map_err(|e| StepError::Execution(format!("RenameSetup failed: {e}")))?;
                Ok(ModelsPersistenceCommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name,
                })
            }

            ModelsPersistenceCommandRequest::Undo => {
                let session = self.ensure_p58_session(project);
                let label = session.undo();
                *project = session.doc().clone();
                if label.is_none() {
                    return Err(StepError::Execution(
                        "InProcess Undo stack was unexpectedly empty".to_string(),
                    ));
                }
                Ok(ModelsPersistenceCommandOutcome::Undone { label })
            }
        }
    }
}
