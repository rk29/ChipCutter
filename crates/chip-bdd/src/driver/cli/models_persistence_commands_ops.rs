//! `CliDriver` implementations exercising real `chipcutter` CLI commands (`project new`,
//! `project add-model`, `project remove-model`, `project save`, `transform-model`, `reload-step`,
//! `generate --op`, and `setup rename`) over scoped temp workspaces.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

use chip_cam::OperationStatus;
use chip_project::{ProjectDocument, compute_sha256_hex};
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind, TempWorkspacePool,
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
struct CliAddModelResp {
    id: String,
}

#[derive(Debug, Deserialize)]
struct CliRemoveModelResp {
    removed_id: String,
    remaining_models: usize,
}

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

fn snapshot_statuses(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
}

fn write_workspace_project(
    pool: &mut TempWorkspacePool,
    prefix: &str,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<(PathBuf, PathBuf), StepError> {
    let dir = pool.alloc_dir(prefix)?;
    for (name, bytes) in model_files {
        let _ = TempWorkspacePool::write_file(&dir, name, bytes)?;
    }
    let proj_path = dir.join("project.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save CLI workspace project: {e}")))?;
    Ok((dir, proj_path))
}

fn cli_add_aux_model(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    file_name: &str,
    bytes: &[u8],
    explicit_id: Option<&str>,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let (dir, proj_path) =
        write_workspace_project(pool, "p58_cli_add_model", project, model_files)?;
    let aux_path = TempWorkspacePool::write_file(&dir, file_name, bytes)?;
    let proj_str = proj_path.to_string_lossy().to_string();
    let aux_str = aux_path.to_string_lossy().to_string();
    let mut args = vec!["project", "add-model", &proj_str, &aux_str, "--json"];
    if let Some(eid) = explicit_id {
        args.push("--id");
        args.push(eid);
    }
    let out = run_cli_ok(&args, "project add-model")?;
    let resp: CliAddModelResp = parse_cli_json(&out, "project add-model")?;
    let reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after project add-model: {e}")))?;
    let model_count = reloaded.models.len();
    *project = reloaded;
    Ok(ModelsPersistenceCommandOutcome::ModelAdded {
        model_id: resp.id,
        model_count,
    })
}

fn cli_remove_model(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    model_id: &str,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let (_dir, proj_path) =
        write_workspace_project(pool, "p58_cli_remove_model", project, model_files)?;
    let proj_str = proj_path.to_string_lossy().to_string();
    let out = run_cli_ok(
        &[
            "project",
            "remove-model",
            &proj_str,
            "--id",
            model_id,
            "--json",
        ],
        "project remove-model",
    )?;
    let resp: CliRemoveModelResp = parse_cli_json(&out, "project remove-model")?;
    let reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after project remove-model: {e}")))?;
    *project = reloaded;
    Ok(ModelsPersistenceCommandOutcome::ModelRemoved {
        model_id: resp.removed_id,
        remaining_models: resp.remaining_models,
    })
}

fn cli_translate_primary(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    shift_x_mm: f64,
    shift_y_mm: f64,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let (_dir, proj_path) =
        write_workspace_project(pool, "p58_cli_transform_model", project, model_files)?;
    let proj_str = proj_path.to_string_lossy().to_string();
    let sx = format!("{shift_x_mm}");
    let sy = format!("{shift_y_mm}");
    let _ = run_cli_ok(
        &[
            "transform-model",
            &proj_str,
            "--move-x",
            &sx,
            "--move-y",
            &sy,
        ],
        "transform-model",
    )?;
    let reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after transform-model: {e}")))?;
    *project = reloaded;
    Ok(ModelsPersistenceCommandOutcome::ModelTransformed)
}

fn cli_reload_primary(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    file_name: &str,
    step_bytes: &[u8],
    allow_needs_repick: bool,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let prev = snapshot_statuses(project);
    let before = P58ModelsSnapshot::from_project(project);
    let (dir, proj_path) = write_workspace_project(pool, "p58_cli_reload", project, model_files)?;
    let v2_path = TempWorkspacePool::write_file(&dir, file_name, step_bytes)?;
    let proj_str = proj_path.to_string_lossy().to_string();
    let v2_str = v2_path.to_string_lossy().to_string();
    let mut args = vec!["reload-step", &proj_str, "--step", &v2_str, "--json"];
    if allow_needs_repick {
        args.push("--allow-needs-repick");
    }
    let out = run_cli(&args);
    let new_sha = compute_sha256_hex(step_bytes);

    if out.exit_code != 0 && !allow_needs_repick {
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload after rejected reload-step: {e}")))?;
        for setup in &mut reloaded.setups {
            for op in &mut setup.operations {
                if let Some(st) = prev.get(&(setup.id.clone(), op.id.clone())) {
                    op.runtime_status = st.clone();
                }
            }
        }
        *project = reloaded;
        let after = P58ModelsSnapshot::from_project(project);
        let msg = if !out.stderr.trim().is_empty() {
            out.stderr.trim().to_string()
        } else {
            out.stdout.trim().to_string()
        };
        return Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
            P58ModelReloadFaultObs {
                fault: ModelReloadFault::ReloadNeedsRepickRejected,
                rejected: true,
                error_message: msg,
                before,
                after,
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
    let reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after reload-step: {e}")))?;
    *project = reloaded;
    if !resp.passed && !allow_needs_repick {
        let after = P58ModelsSnapshot::from_project(project);
        return Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
            P58ModelReloadFaultObs {
                fault: ModelReloadFault::ReloadNeedsRepickRejected,
                rejected: true,
                error_message: "reload-step reported needs_repick with allow_needs_repick=false"
                    .to_string(),
                before,
                after,
            },
        ));
    }
    Ok(ModelsPersistenceCommandOutcome::ModelReloaded {
        new_sha256: new_sha,
        rebound_dirty_count: resp.rebound_dirty_count,
        needs_repick_count: resp.needs_repick_count,
    })
}

fn cli_submit_model_reload_fault(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    fault: ModelReloadFault,
    aux: (&str, &[u8]),
    incompat: (&str, &[u8]),
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let (aux_file_name, aux_bytes) = aux;
    let (incompat_name, incompat_bytes) = incompat;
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
    let (dir, proj_path) =
        write_workspace_project(pool, "p58_cli_model_fault", project, model_files)?;
    let proj_str = proj_path.to_string_lossy().to_string();

    let out = match fault {
        ModelReloadFault::DuplicateModelId => {
            let aux_path = TempWorkspacePool::write_file(&dir, aux_file_name, aux_bytes)?;
            let aux_str = aux_path.to_string_lossy().to_string();
            run_cli(&[
                "project",
                "add-model",
                &proj_str,
                &aux_str,
                "--id",
                &existing_id,
                "--json",
            ])
        }
        ModelReloadFault::UnknownModelId => run_cli(&[
            "project",
            "remove-model",
            &proj_str,
            "--id",
            "nonexistent_model_id_999",
            "--json",
        ]),
        ModelReloadFault::NonFiniteModelTransform => {
            run_cli(&["transform-model", &proj_str, "--move-x", "NaN"])
        }
        ModelReloadFault::ReloadNeedsRepickRejected => {
            let bad_path = TempWorkspacePool::write_file(&dir, incompat_name, incompat_bytes)?;
            let bad_str = bad_path.to_string_lossy().to_string();
            run_cli(&["reload-step", &proj_str, "--step", &bad_str, "--json"])
        }
        ModelReloadFault::OutOfRangeModelIndex => unreachable!(),
    };

    let reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after CLI fault: {e}")))?;
    *project = reloaded;
    let after = P58ModelsSnapshot::from_project(project);
    let msg = if !out.stderr.trim().is_empty() {
        out.stderr.trim().to_string()
    } else {
        out.stdout.trim().to_string()
    };
    Ok(ModelsPersistenceCommandOutcome::ModelReloadFaultObserved(
        P58ModelReloadFaultObs {
            fault,
            rejected: out.exit_code != 0,
            error_message: msg,
            before,
            after,
        },
    ))
}

fn cli_create_rotary_project(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    stock_len_mm: f64,
    stock_diam_mm: f64,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let dir = pool.alloc_dir("p58_cli_new_rotary")?;
    let proj_path = dir.join("rotary_job.chip.toml");
    let proj_str = proj_path.to_string_lossy().to_string();
    let diam_str = format!("{stock_diam_mm}");
    let len_str = format!("{stock_len_mm}");
    let _ = run_cli_ok(
        &[
            "project",
            "new",
            &proj_str,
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
            &proj_str,
            "--mode",
            "fixed-cylinder",
            "--axis",
            "x",
            "--diameter",
            &diam_str,
            "--length",
            &len_str,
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
            &proj_str,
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
            &proj_str,
            "--machine",
            "carvera",
            "--sync-setups",
            "--json",
        ],
        "project set-properties sync-setups",
    )?;
    let loaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("load CLI rotary project: {e}")))?;
    let machine_id = loaded.machine_id.clone().unwrap_or_default();
    *project = loaded;
    Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
}

fn cli_create_fixed_box_project(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    box_x_mm: f64,
    box_y_mm: f64,
    box_z_mm: f64,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let dir = pool.alloc_dir("p58_cli_new_box")?;
    let proj_path = dir.join("box_job.chip.toml");
    let proj_str = proj_path.to_string_lossy().to_string();
    let sx = format!("{box_x_mm}");
    let sy = format!("{box_y_mm}");
    let sz = format!("{box_z_mm}");
    let _ = run_cli_ok(
        &[
            "project",
            "new",
            &proj_str,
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
    let loaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("load CLI fixed-box project: {e}")))?;
    let machine_id = loaded.machine_id.clone().unwrap_or_default();
    *project = loaded;
    Ok(ModelsPersistenceCommandOutcome::NewProjectCreated { machine_id })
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
    let src_str = src_proj.to_string_lossy().to_string();
    let dest_str = dest.to_string_lossy().to_string();
    let _ = run_cli_ok(
        &["project", "save", &src_str, "--output", &dest_str, "--json"],
        "project save --output",
    )?;
    let reloaded = ProjectDocument::load_from_path(&dest)
        .map_err(|e| StepError::Execution(format!("reload CLI saved project: {e}")))?;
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

fn cli_run_filtered_generation(
    pool: &mut TempWorkspacePool,
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    target_op_id: &str,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let (_dir, proj_path) =
        write_workspace_project(pool, "p58_cli_filtered_gen", project, model_files)?;
    let proj_str = proj_path.to_string_lossy().to_string();
    let out = run_cli_ok(
        &["generate", &proj_str, "--op", target_op_id, "--json"],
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
    let mut reloaded = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("reload after CLI filtered generate: {e}")))?;
    for setup in &mut reloaded.setups {
        for op in &mut setup.operations {
            if gen_set.contains(op.id.as_str()) {
                op.runtime_status = OperationStatus::Clean;
            } else {
                op.runtime_status = OperationStatus::Dirty;
            }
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
    pool: &mut TempWorkspacePool,
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    fault: PersistenceGenFault,
) -> Result<ModelsPersistenceCommandOutcome, StepError> {
    let out = match fault {
        PersistenceGenFault::BlankNewProjectName => {
            let dir = pool.alloc_dir("p58_cli_fault_blank")?;
            let dest = dir.join("blank.chip.toml");
            let dest_str = dest.to_string_lossy().to_string();
            run_cli(&["project", "new", &dest_str, "--name", "   ", "--json"])
        }
        PersistenceGenFault::UnknownNewProjectMachine => {
            let dir = pool.alloc_dir("p58_cli_fault_mach")?;
            let dest = dir.join("bad_mach.chip.toml");
            let dest_str = dest.to_string_lossy().to_string();
            run_cli(&[
                "project",
                "new",
                &dest_str,
                "--name",
                "Valid Job",
                "--machine",
                "nonexistent-machine-xyz-999",
                "--json",
            ])
        }
        PersistenceGenFault::UnknownFilteredOpId => {
            let (_dir, proj_path) =
                write_workspace_project(pool, "p58_cli_fault_op", project, model_files)?;
            let proj_str = proj_path.to_string_lossy().to_string();
            run_cli(&[
                "generate",
                &proj_str,
                "--op",
                "op_does_not_exist_999",
                "--json",
            ])
        }
    };
    let msg = if !out.stderr.trim().is_empty() {
        out.stderr.trim().to_string()
    } else {
        out.stdout.trim().to_string()
    };
    Ok(
        ModelsPersistenceCommandOutcome::PersistenceGenFaultObserved(P58PersistenceGenFaultObs {
            fault,
            rejected: out.exit_code != 0,
            error_message: msg,
        }),
    )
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
            ModelsPersistenceCommandRequest::AddAuxiliaryPartModel {
                file_name,
                bytes,
                explicit_id,
            } => cli_add_aux_model(
                &mut self.workspaces,
                project,
                model_files,
                &file_name,
                &bytes,
                explicit_id.as_deref(),
            ),
            ModelsPersistenceCommandRequest::RemoveModel { model_id } => {
                cli_remove_model(&mut self.workspaces, project, model_files, &model_id)
            }
            ModelsPersistenceCommandRequest::TranslatePrimaryModel {
                shift_x_mm,
                shift_y_mm,
            } => cli_translate_primary(
                &mut self.workspaces,
                project,
                model_files,
                shift_x_mm,
                shift_y_mm,
            ),
            ModelsPersistenceCommandRequest::ReloadPrimaryModelCad {
                file_name,
                step_bytes,
                allow_needs_repick,
            } => cli_reload_primary(
                &mut self.workspaces,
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
            } => cli_submit_model_reload_fault(
                &mut self.workspaces,
                project,
                model_files,
                fault,
                (&aux_file_name, &aux_bytes),
                (&incompatible_step_name, &incompatible_step_bytes),
            ),
            ModelsPersistenceCommandRequest::CreateNewProjectRotary {
                stock_len_mm,
                stock_diam_mm,
            } => cli_create_rotary_project(
                &mut self.workspaces,
                project,
                stock_len_mm,
                stock_diam_mm,
            ),
            ModelsPersistenceCommandRequest::CreateNewProjectFixedBox {
                box_x_mm,
                box_y_mm,
                box_z_mm,
            } => cli_create_fixed_box_project(
                &mut self.workspaces,
                project,
                box_x_mm,
                box_y_mm,
                box_z_mm,
            ),
            ModelsPersistenceCommandRequest::SaveProjectAs {
                source_dir,
                output_dir,
                output_file_name,
            } => cli_save_project_as(project, &source_dir, &output_dir, &output_file_name),
            ModelsPersistenceCommandRequest::RunFilteredGeneration { target_op_id } => {
                cli_run_filtered_generation(
                    &mut self.workspaces,
                    project,
                    model_files,
                    &target_op_id,
                )
            }
            ModelsPersistenceCommandRequest::SubmitInvalidPersistenceGenFault { fault } => {
                cli_submit_persistence_gen_fault(&mut self.workspaces, project, model_files, fault)
            }
            ModelsPersistenceCommandRequest::RenameSetup { .. } => Err(not_applicable(
                DriverKind::Cli,
                "standalone Undo setup rename (stateless CLI has no Undo stack)",
            )),
        }
    }
}
