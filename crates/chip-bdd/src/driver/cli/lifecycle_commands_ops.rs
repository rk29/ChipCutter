//! `CliDriver` implementations exercising real `chipcutter` CLI commands
//! (`setup add|duplicate|rm|rename`, `op reorder|suppress|duplicate|rm`) over scoped temp
//! workspaces.

use std::collections::{BTreeMap, HashSet};

use chip_project::ProjectDocument;
use serde::Deserialize;

use super::{CliDriver, parse_cli_json, reload_project, run_cli_ok};
use crate::{
    driver::{
        DriverKind,
        json_dto_shared::{restore_unaffected_statuses, snapshot_statuses},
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

fn svec(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_string()).collect()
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
            LifecycleCommandRequest::AddSetup => {
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p53_add",
                    project,
                    model_files,
                    "setup add",
                    |_, p| svec(&["setup", "add", p, "--json"]),
                )?;
                let setup_idx = val["index"].as_u64().unwrap_or(0) as usize;
                let setup_id = val["id"].as_str().unwrap_or("").to_string();
                let wcs_slot = project.setups[setup_idx].wcs_slot;
                Ok(LifecycleCommandOutcome::SetupAdded {
                    setup_idx,
                    setup_id,
                    wcs_slot,
                })
            }
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                let prev = snapshot_statuses(project);
                let (_dir, proj_path) = self.write_project_and_models(
                    "bdd_cli_p53_dup",
                    project,
                    None,
                    Some(model_files),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                let idx_s = setup_idx.to_string();
                let out = run_cli_ok(
                    &["setup", "duplicate", &p, "--setup", &idx_s, "--json"],
                    "setup duplicate",
                )?;
                let parsed: CliSetupDupResp = parse_cli_json(&out, "setup duplicate --json")?;
                let mut reloaded = reload_project(&proj_path, "setup duplicate")?;
                let dirty_setups: HashSet<String> = [parsed.id.clone()].into_iter().collect();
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
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                let prev = snapshot_statuses(project);
                let (_dir, proj_path) = self.write_project_and_models(
                    "bdd_cli_p53_rm",
                    project,
                    None,
                    Some(model_files),
                )?;
                let p = proj_path.to_string_lossy().to_string();
                let idx_s = setup_idx.to_string();
                let out = run_cli_ok(
                    &["setup", "remove", &p, "--setup", &idx_s, "--json"],
                    "setup remove",
                )?;
                let parsed: CliSetupRemoveResp = parse_cli_json(&out, "setup remove --json")?;
                let mut reloaded = reload_project(&proj_path, "setup remove")?;
                let dirty_setups: HashSet<String> =
                    parsed.cleared_carryover_setup_ids.into_iter().collect();
                restore_unaffected_statuses(&mut reloaded, &prev, &dirty_setups, &HashSet::new());
                *project = reloaded;
                Ok(LifecycleCommandOutcome::SetupRemoved {
                    removed_id: parsed.removed_id,
                    remaining_setups: parsed.remaining_setups,
                })
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                let idx_s = setup_idx.to_string();
                let val = self.run_cli_project_mutation(
                    "bdd_cli_p53_ren",
                    project,
                    model_files,
                    "setup rename",
                    |_, p| {
                        svec(&[
                            "setup", "rename", p, "--setup", &idx_s, "--name", &new_name, "--json",
                        ])
                    },
                )?;
                Ok(LifecycleCommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name: val["name"].as_str().unwrap_or("").to_string(),
                })
            }
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => {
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
                let (idx_s, to_s) = (setup_idx.to_string(), rest_op_idx.to_string());
                let _ = self.run_cli_project_mutation(
                    "bdd_cli_p53_op",
                    project,
                    model_files,
                    "op lifecycle",
                    |_, p| match change {
                        OpLifecycleChange::ReorderAfterRest => svec(&[
                            "op", "reorder", p, "--setup", &idx_s, "--op", &up_op_id, "--to",
                            &to_s, "--json",
                        ]),
                        OpLifecycleChange::SuppressOperation => svec(&[
                            "op", "suppress", p, "--setup", &idx_s, "--op", &up_op_id, "--json",
                        ]),
                        OpLifecycleChange::DuplicateOperation => svec(&[
                            "op",
                            "duplicate",
                            p,
                            "--setup",
                            &idx_s,
                            "--op",
                            &up_op_id,
                            "--json",
                        ]),
                        OpLifecycleChange::RemoveOperation => svec(&[
                            "op", "remove", p, "--setup", &idx_s, "--op", &up_op_id, "--json",
                        ]),
                    },
                )?;
                Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
            }
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                let setups_before = snapshot_setup_list(project);
                let bad_idx = (project.setups.len() + 5).to_string();
                let (rejected, error_message) = self.run_cli_project_fault_probe(
                    "bdd_cli_p53_err",
                    project,
                    model_files,
                    |_, p| match fault {
                        SetupLifecycleFault::BlankSetupName => svec(&[
                            "setup", "rename", p, "--setup", "0", "--name", "   ", "--json",
                        ]),
                        SetupLifecycleFault::OutOfRangeSetupIndex => svec(&[
                            "setup",
                            "rename",
                            p,
                            "--setup",
                            &bad_idx,
                            "--name",
                            "Out Of Range Setup",
                            "--json",
                        ]),
                        SetupLifecycleFault::RemovingLastSetup => {
                            svec(&["setup", "remove", p, "--setup", "0", "--json"])
                        }
                    },
                )?;
                let setups_after = snapshot_setup_list(project);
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
    }
}
