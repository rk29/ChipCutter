//! `CliDriver` implementations exercising real `chipcutter` CLI commands (`project new`,
//! `project add-model`, `project remove-model`, `project save`, `transform-model`, `reload-step`,
//! and `generate --op`) over scoped temp workspaces.

use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};

use chip_cam::OperationStatus;
use chip_project::{ProjectDocument, compute_sha256_hex};
use serde::Deserialize;

use super::{CliDriver, cli_error_text, parse_cli_json, reload_project, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
        json_dto_shared::snapshot_statuses,
        models_persistence_commands_types::{
            ModelsPersistenceCommandOutcome, ModelsPersistenceCommandRequest,
            P58ModelReloadFaultObs, P58ModelsSnapshot, P58PersistenceGenFaultObs, P58SaveAsObs,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{ModelReloadFault, PersistenceGenFault},
};

#[derive(Debug, Deserialize)]
struct CliReloadResp {
    passed: bool,
    #[serde(default)]
    rebound_dirty_count: usize,
    #[serde(default)]
    needs_repick_count: usize,
}

#[derive(Debug, Deserialize)]
struct CliGenerateResp {
    passed: bool,
    #[serde(default)]
    executed_op_ids: Vec<String>,
    #[serde(default)]
    operations: Vec<CliGenerateOpItem>,
}

#[derive(Debug, Deserialize)]
struct CliGenerateOpItem {
    op_id: String,
    status: String,
}

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn with_staged(
    model_files: &BTreeMap<String, Vec<u8>>,
    name: &str,
    bytes: &[u8],
) -> BTreeMap<String, Vec<u8>> {
    let mut files = model_files.clone();
    files.insert(name.to_string(), bytes.to_vec());
    files
}

impl CliDriver {
    pub(super) fn p58_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: ModelsPersistenceCommandRequest,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        match req {
            ModelsPersistenceCommandRequest::Undo => Err(not_applicable(
                DriverKind::Cli,
                "interactive Undo (stateless CLI has no in-memory Undo stack)",
            )),
            ModelsPersistenceCommandRequest::UpdatePrimaryModelMetadata { .. } => {
                Err(not_applicable(
                    DriverKind::Cli,
                    "UpdateModelMetadata (CLI does not expose in-place model metadata editing)",
                ))
            }
            ModelsPersistenceCommandRequest::RenameSetup { .. } => Err(not_applicable(
                DriverKind::Cli,
                "standalone Undo setup rename (stateless CLI has no Undo stack)",
            )),
            ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
                file_name,
                bytes,
                explicit_id,
            } => {
                let staged = with_staged(model_files, &file_name, &bytes);
                let (dir, proj_path) = self.write_project_and_models(
                    "p58_cli_add_model",
                    project,
                    None,
                    Some(&staged),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                let aux = dir.join(&file_name).to_string_lossy().to_string();
                let mut args = vec!["project", "add-model", &p, &aux, "--json"];
                if let Some(eid) = explicit_id.as_deref() {
                    args.push("--id");
                    args.push(eid);
                }
                let out = run_cli_ok(&args, "project add-model")?;
                let val: serde_json::Value = parse_cli_json(&out, "project add-model")?;
                *project = reload_project(&proj_path, "project add-model")?;
                Ok(ModelsPersistenceCommandOutcome::ModelAdded {
                    model_id: val["id"].as_str().unwrap_or("").to_string(),
                    model_count: project.models.len(),
                })
            }
            ModelsPersistenceCommandRequest::RemoveModel { model_id } => {
                let (_dir, proj_path) = self.write_project_and_models(
                    "p58_cli_remove_model",
                    project,
                    None,
                    Some(model_files),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                let out = run_cli_ok(
                    &["project", "remove-model", &p, "--id", &model_id, "--json"],
                    "project remove-model",
                )?;
                let val: serde_json::Value = parse_cli_json(&out, "project remove-model")?;
                *project = reload_project(&proj_path, "project remove-model")?;
                Ok(ModelsPersistenceCommandOutcome::ModelRemoved {
                    model_id: val["removed_id"].as_str().unwrap_or("").to_string(),
                    remaining_models: val["remaining_models"]
                        .as_u64()
                        .unwrap_or(project.models.len() as u64)
                        as usize,
                })
            }
            ModelsPersistenceCommandRequest::TranslatePrimaryModel {
                shift_x_mm,
                shift_y_mm,
            } => {
                let (_dir, proj_path) = self.write_project_and_models(
                    "p58_cli_transform_model",
                    project,
                    None,
                    Some(model_files),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                let (sx, sy) = (format!("{shift_x_mm}"), format!("{shift_y_mm}"));
                let _ = run_cli_ok(
                    &["transform-model", &p, "--move-x", &sx, "--move-y", &sy],
                    "transform-model",
                )?;
                *project = reload_project(&proj_path, "transform-model")?;
                Ok(ModelsPersistenceCommandOutcome::ModelTransformed)
            }
            ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
                file_name,
                step_bytes,
                allow_needs_repick,
            } => self.cli_reload_primary(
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
            } => {
                if fault == ModelReloadFault::OutOfRangeModelIndex {
                    return Err(not_applicable(
                        DriverKind::Cli,
                        "out-of-range-model-index (CLI selects models by ID, not numeric index)",
                    ));
                }
                let before = P58ModelsSnapshot::from_project(project);
                let existing_id = project
                    .models
                    .first()
                    .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
                let mut staged = model_files.clone();
                staged.insert(aux_file_name.clone(), aux_bytes);
                staged.insert(incompatible_step_name.clone(), incompatible_step_bytes);
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "p58_cli_model_fault",
                    project,
                    &staged,
                    |dir, p| match fault {
                        ModelReloadFault::DuplicateModelId => {
                            let aux = dir.join(&aux_file_name).to_string_lossy().to_string();
                            svec(&[
                                "project",
                                "add-model",
                                p,
                                &aux,
                                "--id",
                                &existing_id,
                                "--json",
                            ])
                        }
                        ModelReloadFault::UnknownModelId => svec(&[
                            "project",
                            "remove-model",
                            p,
                            "--id",
                            "nonexistent_model_id_999",
                            "--json",
                        ]),
                        ModelReloadFault::NonFiniteModelTransform => {
                            svec(&["transform-model", p, "--move-x", "NaN"])
                        }
                        ModelReloadFault::ReloadNeedsRepickRejected => {
                            let bad = dir
                                .join(&incompatible_step_name)
                                .to_string_lossy()
                                .to_string();
                            svec(&["reload-step", p, "--step", &bad, "--json"])
                        }
                        ModelReloadFault::OutOfRangeModelIndex => unreachable!(),
                    },
                )?;
                let after = P58ModelsSnapshot::from_project(project);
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
            } => self.cli_create_rotary_project(project, stock_len_mm, stock_diam_mm),
            ModelsPersistenceCommandRequest::CreateNewProjectFixedBox {
                box_x_mm,
                box_y_mm,
                box_z_mm,
            } => self.cli_create_fixed_box_project(project, box_x_mm, box_y_mm, box_z_mm),
            ModelsPersistenceCommandRequest::SaveProjectAs {
                source_dir,
                output_dir,
                output_file_name,
            } => cli_save_project_as(project, &source_dir, &output_dir, &output_file_name),
            ModelsPersistenceCommandRequest::RunFilteredGeneration { target_op_id } => {
                self.cli_run_filtered_generation(project, model_files, &target_op_id)
            }
            ModelsPersistenceCommandRequest::SubmitInvalidPersistenceGenFault { fault } => {
                self.cli_submit_persistence_gen_fault(project, model_files, fault)
            }
        }
    }

    fn cli_reload_primary(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        file_name: &str,
        step_bytes: &[u8],
        allow_needs_repick: bool,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let prev = snapshot_statuses(project);
        let before = P58ModelsSnapshot::from_project(project);
        let (dir, proj_path) =
            self.write_project_and_models("p58_cli_reload", project, None, Some(model_files))?;
        let v2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
        let (p, v2) = (
            proj_path.to_string_lossy().to_string(),
            v2_path.to_string_lossy().to_string(),
        );
        let mut args = vec!["reload-step", &p, "--step", &v2, "--json"];
        if allow_needs_repick {
            args.push("--allow-needs-repick");
        }
        let out = run_cli(&args);
        let new_sha = compute_sha256_hex(step_bytes);

        if out.exit_code != 0 && !allow_needs_repick {
            let mut reloaded = reload_project(&proj_path, "rejected reload-step")?;
            for setup in &mut reloaded.setups {
                for op in &mut setup.operations {
                    if let Some(st) = prev.get(&(setup.id.clone(), op.id.clone())) {
                        op.runtime_status = st.clone();
                    }
                }
            }
            *project = reloaded;
            return Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
                P58ModelReloadFaultObs {
                    fault: ModelReloadFault::ReloadNeedsRepickRejected,
                    rejected: true,
                    error_message: cli_error_text(&out),
                    before,
                    after: P58ModelsSnapshot::from_project(project),
                },
            ));
        }

        if out.exit_code != 0 {
            return Err(StepError::Execution(format!(
                "CLI reload-step failed (exit={}): {}\n{}",
                out.exit_code, out.stdout, out.stderr
            )));
        }
        let resp: CliReloadResp = parse_cli_json(&out, "reload-step")?;
        *project = reload_project(&proj_path, "reload-step")?;
        if !resp.passed && !allow_needs_repick {
            return Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
                P58ModelReloadFaultObs {
                    fault: ModelReloadFault::ReloadNeedsRepickRejected,
                    rejected: true,
                    error_message:
                        "reload-step reported needs_repick with allow_needs_repick=false"
                            .to_string(),
                    before,
                    after: P58ModelsSnapshot::from_project(project),
                },
            ));
        }
        Ok(ModelsPersistenceCommandOutcome::ModelReloaded {
            new_sha256: new_sha,
            rebound_dirty_count: resp.rebound_dirty_count,
            needs_repick_count: resp.needs_repick_count,
        })
    }

    fn cli_create_rotary_project(
        &mut self,
        project: &mut ProjectDocument,
        stock_len_mm: f64,
        stock_diam_mm: f64,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let dir = self.alloc_workspace("p58_cli_new_rotary")?;
        let proj_path = dir.join("rotary_job.chip.toml");
        let p = proj_path.to_string_lossy().to_string();
        let (diam, len) = (format!("{stock_diam_mm}"), format!("{stock_len_mm}"));
        let _ = run_cli_ok(
            &[
                "project",
                "new",
                &p,
                "--name",
                "Rotary Parity Job",
                "--machine",
                "carvera",
                "--json",
            ],
            "project new rotary",
        )?;
        let _ = run_cli_ok(
            &[
                "setup",
                "set-stock",
                &p,
                "--mode",
                "fixed-cylinder",
                "--axis",
                "x",
                "--diameter",
                &diam,
                "--length",
                &len,
                "--axial-top-offset",
                "0",
                "--json",
            ],
            "setup set-stock cylinder",
        )?;
        let _ = run_cli_ok(
            &[
                "setup",
                "set-rotary",
                &p,
                "--mode",
                "indexed",
                "--axis",
                "x",
                "--json",
            ],
            "setup set-rotary",
        )?;
        let _ = run_cli_ok(
            &[
                "project",
                "set-properties",
                &p,
                "--machine",
                "carvera",
                "--sync-setups",
                "--json",
            ],
            "project set-properties sync-setups",
        )?;
        let loaded = reload_project(&proj_path, "load CLI rotary project")?;
        let machine_id = loaded.machine_id.clone().unwrap_or_default();
        *project = loaded;
        Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
    }

    fn cli_create_fixed_box_project(
        &mut self,
        project: &mut ProjectDocument,
        box_x_mm: f64,
        box_y_mm: f64,
        box_z_mm: f64,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let dir = self.alloc_workspace("p58_cli_new_box")?;
        let proj_path = dir.join("box_job.chip.toml");
        let p = proj_path.to_string_lossy().to_string();
        let (sx, sy, sz) = (
            format!("{box_x_mm}"),
            format!("{box_y_mm}"),
            format!("{box_z_mm}"),
        );
        let _ = run_cli_ok(
            &[
                "project",
                "new",
                &p,
                "--name",
                "Fixed Box Parity Job",
                "--machine",
                "milo-1.5",
                "--stock-x",
                &sx,
                "--stock-y",
                &sy,
                "--stock-z",
                &sz,
                "--json",
            ],
            "project new fixed-box",
        )?;
        let loaded = reload_project(&proj_path, "load CLI fixed-box project")?;
        let machine_id = loaded.machine_id.clone().unwrap_or_default();
        *project = loaded;
        Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
    }

    fn cli_run_filtered_generation(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        target_op_id: &str,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let (_dir, proj_path) = self.write_project_and_models(
            "p58_cli_filtered_gen",
            project,
            None,
            Some(model_files),
        )?;
        let p = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(
            &["generate", &p, "--op", target_op_id, "--json"],
            "generate --op",
        )?;
        let resp: CliGenerateResp = parse_cli_json(&out, "generate --op")?;
        if !resp.passed {
            return Err(StepError::Execution(format!(
                "CLI filtered generate failed: {}",
                out.stdout
            )));
        }
        let generated_ids: Vec<String> = if !resp.executed_op_ids.is_empty() {
            resp.executed_op_ids
        } else {
            resp.operations
                .into_iter()
                .filter(|o| o.status == "clean")
                .map(|o| o.op_id)
                .collect()
        };
        let gen_set: HashSet<&str> = generated_ids.iter().map(String::as_str).collect();
        let mut reloaded = reload_project(&proj_path, "CLI filtered generate")?;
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
        Ok(
            ModelsPersistenceCommandOutcome::FilteredGenerationCompleted {
                generated_op_ids: generated_ids,
            },
        )
    }

    fn cli_submit_persistence_gen_fault(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: PersistenceGenFault,
    ) -> Result<ModelsPersistenceCommandOutcome, StepError> {
        let out = match fault {
            PersistenceGenFault::BlankNewProjectName => {
                let dest = self
                    .alloc_workspace("p58_cli_fault_blank")?
                    .join("blank.chip.toml");
                let p = dest.to_string_lossy().to_string();
                run_cli(&["project", "new", &p, "--name", "   ", "--json"])
            }
            PersistenceGenFault::UnknownNewProjectMachine => {
                let dest = self
                    .alloc_workspace("p58_cli_fault_mach")?
                    .join("bad_mach.chip.toml");
                let p = dest.to_string_lossy().to_string();
                run_cli(&[
                    "project",
                    "new",
                    &p,
                    "--name",
                    "Valid Job",
                    "--machine",
                    "nonexistent-machine-xyz-999",
                    "--json",
                ])
            }
            PersistenceGenFault::UnknownFilteredOpId => {
                let (_dir, proj_path) = self.write_project_and_models(
                    "p58_cli_fault_op",
                    project,
                    None,
                    Some(model_files),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                run_cli(&["generate", &p, "--op", "op_does_not_exist_999", "--json"])
            }
        };
        Ok(
            ModelsPersistenceCommandOutcome::PersistenceGenFaultObserved(
                P58PersistenceGenFaultObs {
                    fault,
                    rejected: out.exit_code != 0,
                    error_message: cli_error_text(&out),
                },
            ),
        )
    }
}

fn cli_save_project_as(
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
        .map_err(|e| StepError::Execution(format!("save source project for CLI Save As: {e}")))?;
    let dest = output_dir.join(output_file_name);
    let (src_s, dest_s) = (
        src_proj.to_string_lossy().to_string(),
        dest.to_string_lossy().to_string(),
    );
    let _ = run_cli_ok(
        &["project", "save", &src_s, "--output", &dest_s, "--json"],
        "project save --output",
    )?;
    let reloaded = reload_project(&dest, "CLI saved project")?;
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
