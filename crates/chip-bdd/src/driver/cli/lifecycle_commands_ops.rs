//! Phase 53 (`p53-m5`) `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`setup add|duplicate|rm|rename`, `op reorder|suppress|duplicate|rm`) over scoped temp
//! workspaces.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_cam::OperationStatus;
use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, run_cli, run_cli_ok};
use crate::{
    driver::{
        DriverKind,
        lifecycle_commands_types::{
            LifecycleCommandOutcome, LifecycleCommandRequest, P53FaultRejectionObs,
            snapshot_setup_list,
        },
        not_applicable,
    },
    registry::StepError,
    steps::params::{OpLifecycleChange, SetupLifecycleFault},
};

#[derive(Debug, Deserialize)]
struct CliSetupAddResp {
    index: usize,
    id: String,
}

#[derive(Debug, Deserialize)]
struct CliSetupDupResp {
    source_index: usize,
    index: usize,
    id: String,
}

#[derive(Debug, Deserialize)]
struct CliSetupRemoveResp {
    removed_id: String,
    cleared_carryover_setup_ids: Vec<String>,
    remaining_setups: usize,
}

#[derive(Debug, Deserialize)]
struct CliSetupRenameResp {
    name: String,
}

#[derive(Debug, Deserialize)]
struct CliInvalidatedOpsResp {
    #[serde(default)]
    invalidated_op_ids: Vec<String>,
}

fn snapshot_clean_ops(project: &ProjectDocument) -> HashMap<(String, String), OperationStatus> {
    let mut map = HashMap::new();
    for setup in &project.setups {
        for op in &setup.operations {
            map.insert((setup.id.clone(), op.id.clone()), op.runtime_status.clone());
        }
    }
    map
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

impl CliDriver {
    pub(super) fn p53_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: LifecycleCommandRequest,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        match req {
            LifecycleCommandRequest::Undo => Err(not_applicable(
                DriverKind::Cli,
                "standalone CLI invocations are stateless and do not maintain an interactive Undo stack",
            )),
            LifecycleCommandRequest::AddSetup => self.p53_cli_add_setup(project, model_files),
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                self.p53_cli_duplicate_setup(project, model_files, setup_idx)
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                self.p53_cli_remove_setup(project, model_files, setup_idx)
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => self.p53_cli_rename_setup(project, model_files, setup_idx, &new_name),
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => self.p53_cli_upstream_op_lifecycle(
                project,
                model_files,
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            ),
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                self.p53_cli_invalid_fault(project, model_files, fault)
            }
        }
    }

    fn p53_cli_add_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let prev = snapshot_clean_ops(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_add", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let out = run_cli_ok(&["setup", "add", &proj_arg, "--json"], "setup add")?;
        let parsed: CliSetupAddResp = parse_cli_json(&out, "setup add --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        let wcs_slot = reloaded.setups[parsed.index].wcs_slot;
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupAdded {
            setup_idx: parsed.index,
            setup_id: parsed.id,
            wcs_slot,
        })
    }

    fn p53_cli_duplicate_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let prev = snapshot_clean_ops(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_dup", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let idx_str = setup_idx.to_string();
        let out = run_cli_ok(
            &[
                "setup",
                "duplicate",
                &proj_arg,
                "--setup",
                &idx_str,
                "--json",
            ],
            "setup duplicate",
        )?;
        let parsed: CliSetupDupResp = parse_cli_json(&out, "setup duplicate --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let mut dirty_setups = HashSet::new();
        dirty_setups.insert(parsed.id.clone());
        restore_unaffected_statuses(&mut reloaded, &prev, &dirty_setups, &HashSet::new());
        let wcs_slot = reloaded.setups[parsed.index].wcs_slot;
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupDuplicated {
            source_idx: parsed.source_index,
            setup_idx: parsed.index,
            setup_id: parsed.id,
            wcs_slot,
        })
    }

    fn p53_cli_remove_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let prev = snapshot_clean_ops(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_rm", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let idx_str = setup_idx.to_string();
        let out = run_cli_ok(
            &["setup", "remove", &proj_arg, "--setup", &idx_str, "--json"],
            "setup remove",
        )?;
        let parsed: CliSetupRemoveResp = parse_cli_json(&out, "setup remove --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let dirty_setups: HashSet<String> =
            parsed.cleared_carryover_setup_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &dirty_setups, &HashSet::new());
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupRemoved {
            removed_id: parsed.removed_id,
            remaining_setups: parsed.remaining_setups,
        })
    }

    fn p53_cli_rename_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        new_name: &str,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let prev = snapshot_clean_ops(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_ren", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let idx_str = setup_idx.to_string();
        let out = run_cli_ok(
            &[
                "setup", "rename", &proj_arg, "--setup", &idx_str, "--name", new_name, "--json",
            ],
            "setup rename",
        )?;
        let parsed: CliSetupRenameResp = parse_cli_json(&out, "setup rename --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &HashSet::new());
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupRenamed {
            setup_idx,
            new_name: parsed.name,
        })
    }

    fn p53_cli_upstream_op_lifecycle(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        upstream_op_idx: usize,
        rest_op_idx: usize,
        change: OpLifecycleChange,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let prev = snapshot_clean_ops(project);
        let setup = project
            .setups
            .get(setup_idx)
            .ok_or_else(|| StepError::MissingState(format!("setup #{setup_idx}")))?;
        let up_op_id = setup
            .operations
            .get(upstream_op_idx)
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("op #{upstream_op_idx}")))?;
        let rest_op_id = setup
            .operations
            .get(rest_op_idx)
            .map(|o| o.id.clone())
            .ok_or_else(|| StepError::MissingState(format!("rest op #{rest_op_idx}")))?;

        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_op", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let idx_str = setup_idx.to_string();
        let to_str = rest_op_idx.to_string();

        let out = match change {
            OpLifecycleChange::ReorderAfterRest => run_cli_ok(
                &[
                    "op", "reorder", &proj_arg, "--setup", &idx_str, "--op", &up_op_id, "--to",
                    &to_str, "--json",
                ],
                "op reorder",
            )?,
            OpLifecycleChange::SuppressOperation => run_cli_ok(
                &[
                    "op", "suppress", &proj_arg, "--setup", &idx_str, "--op", &up_op_id, "--json",
                ],
                "op suppress",
            )?,
            OpLifecycleChange::DuplicateOperation => run_cli_ok(
                &[
                    "op",
                    "duplicate",
                    &proj_arg,
                    "--setup",
                    &idx_str,
                    "--op",
                    &up_op_id,
                    "--json",
                ],
                "op duplicate",
            )?,
            OpLifecycleChange::RemoveOperation => run_cli_ok(
                &[
                    "op", "remove", &proj_arg, "--setup", &idx_str, "--op", &up_op_id, "--json",
                ],
                "op remove",
            )?,
        };
        let parsed: CliInvalidatedOpsResp = parse_cli_json(&out, "op lifecycle --json")?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project: {e}")))?;
        let dirty_ops: HashSet<String> = parsed.invalidated_op_ids.into_iter().collect();
        restore_unaffected_statuses(&mut reloaded, &prev, &HashSet::new(), &dirty_ops);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
    }

    fn p53_cli_invalid_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: SetupLifecycleFault,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let setups_before = snapshot_setup_list(project);
        let (_dir, proj_path) =
            self.write_project_and_models("bdd_cli_p53_err", project, None, Some(model_files))?;
        let proj_arg = proj_path.to_string_lossy().to_string();
        let bad_idx = (project.setups.len() + 5).to_string();

        let out = match fault {
            SetupLifecycleFault::BlankSetupName => run_cli(&[
                "setup", "rename", &proj_arg, "--setup", "0", "--name", "   ", "--json",
            ]),
            SetupLifecycleFault::OutOfRangeSetupIndex => run_cli(&[
                "setup",
                "rename",
                &proj_arg,
                "--setup",
                &bad_idx,
                "--name",
                "Out Of Range Setup",
                "--json",
            ]),
            SetupLifecycleFault::RemovingLastSetup => {
                run_cli(&["setup", "remove", &proj_arg, "--setup", "0", "--json"])
            }
        };

        let rejected = !out.success();
        let error_message = if out.stderr.trim().is_empty() {
            out.stdout.trim().to_string()
        } else {
            out.stderr.trim().to_string()
        };
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload CLI project after fault: {e}")))?;
        let setups_after = snapshot_setup_list(&reloaded);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::InvalidSetupRejected(
            P53FaultRejectionObs {
                fault,
                rejected,
                error_message,
                setups_before,
                setups_after,
            },
        ))
    }
}
