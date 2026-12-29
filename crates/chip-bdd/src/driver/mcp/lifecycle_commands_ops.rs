//! `McpDriver` implementations exercising real JSON-RPC 2.0 `setup_manage`, `op_manage`,
//! `op_list`, and `generate` tools on `McpServer<HeadlessMcpBackend>`.

use std::collections::BTreeMap;

use chip_cam::OperationStatus;
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::McpDriver;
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

fn has_clean_ops(project: &ProjectDocument) -> bool {
    project.setups.iter().any(|s| {
        s.operations
            .iter()
            .any(|o| matches!(o.runtime_status, OperationStatus::Clean))
    })
}

fn apply_op_list_statuses(project: &mut ProjectDocument, op_list: &Value) {
    let Some(ops) = op_list.get("operations").and_then(Value::as_array) else {
        return;
    };
    for row in ops {
        let (Some(sid), Some(oid), Some(status)) = (
            row.get("setup_id").and_then(Value::as_str),
            row.get("id").and_then(Value::as_str),
            row.get("status").and_then(Value::as_str),
        ) else {
            continue;
        };
        if let Some(setup) = project.setups.iter_mut().find(|s| s.id == sid)
            && let Some(op) = setup.operations.iter_mut().find(|o| o.id == oid)
        {
            op.runtime_status = if status.eq_ignore_ascii_case("Clean") {
                OperationStatus::Clean
            } else {
                OperationStatus::Dirty
            };
        }
    }
}

impl McpDriver {
    /// Opens an MCP session, primes clean op statuses via `generate` when `project` has clean ops,
    /// invokes `tool` with `args`, reads live `op_list` statuses, saves & reloads `.chip.toml`,
    /// and updates `*project`.
    fn run_p53_mcp_primed(
        &mut self,
        prefix: &str,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        tool: &str,
        args: Value,
    ) -> Result<Value, StepError> {
        let needs_clean = has_clean_ops(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project(prefix, project, None, Some(model_files))?;
        if needs_clean {
            let gen_resp = session.call_tool_ok("generate", json!({}))?;
            if gen_resp.get("passed").and_then(Value::as_bool) != Some(true) {
                return Err(StepError::Execution(format!(
                    "MCP baseline generate before lifecycle mutation failed: {gen_resp}"
                )));
            }
        }
        let resp = session.call_tool_ok(tool, args)?;
        let op_list = session.call_tool_ok("op_list", json!({}))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project ({tool}): {e}")))?;
        apply_op_list_statuses(&mut reloaded, &op_list);
        *project = reloaded;
        Ok(resp)
    }

    pub(super) fn p53_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: LifecycleCommandRequest,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        match req {
            LifecycleCommandRequest::Undo => Err(not_applicable(
                DriverKind::Mcp,
                "standalone headless MCP does not expose interactive Undo (Undo is provided by desktop GUI)",
            )),
            LifecycleCommandRequest::AddSetup => {
                let resp = self.call_mcp_project_mutation(
                    "bdd_mcp_p53_add",
                    project,
                    model_files,
                    "setup_manage",
                    json!({ "action": "add" }),
                )?;
                let setup_idx = resp["index"].as_u64().unwrap_or(0) as usize;
                let setup_id = resp["id"].as_str().unwrap_or("").to_string();
                let wcs_slot = project.setups[setup_idx].wcs_slot;
                Ok(LifecycleCommandOutcome::SetupAdded {
                    setup_idx,
                    setup_id,
                    wcs_slot,
                })
            }
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                let resp = self.run_p53_mcp_primed(
                    "bdd_mcp_p53_dup",
                    project,
                    model_files,
                    "setup_manage",
                    json!({ "action": "duplicate", "setup": setup_idx.to_string() }),
                )?;
                let new_idx = resp["index"].as_u64().unwrap_or(1) as usize;
                let setup_id = resp["id"].as_str().unwrap_or("").to_string();
                let wcs_slot = project.setups[new_idx].wcs_slot;
                Ok(LifecycleCommandOutcome::SetupDuplicated {
                    source_idx: setup_idx,
                    setup_idx: new_idx,
                    setup_id,
                    wcs_slot,
                })
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                let resp = self.run_p53_mcp_primed(
                    "bdd_mcp_p53_rm",
                    project,
                    model_files,
                    "setup_manage",
                    json!({ "action": "remove", "setup": setup_idx.to_string() }),
                )?;
                Ok(LifecycleCommandOutcome::SetupRemoved {
                    removed_id: resp["removed_setup_id"].as_str().unwrap_or("").to_string(),
                    remaining_setups: resp["remaining_setups"].as_u64().unwrap_or(0) as usize,
                })
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => {
                let resp = self.run_p53_mcp_primed(
                    "bdd_mcp_p53_ren",
                    project,
                    model_files,
                    "setup_manage",
                    json!({ "action": "rename", "setup": setup_idx.to_string(), "name": new_name }),
                )?;
                Ok(LifecycleCommandOutcome::SetupRenamed {
                    setup_idx,
                    new_name: resp["name"].as_str().unwrap_or("").to_string(),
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
                let args = match change {
                    OpLifecycleChange::ReorderAfterRest => json!({
                        "action": "reorder",
                        "setup": setup_idx.to_string(),
                        "op": up_op_id,
                        "to_index": rest_op_idx,
                    }),
                    OpLifecycleChange::SuppressOperation => json!({
                        "action": "suppress",
                        "setup": setup_idx.to_string(),
                        "op": up_op_id,
                    }),
                    OpLifecycleChange::DuplicateOperation => json!({
                        "action": "duplicate",
                        "setup": setup_idx.to_string(),
                        "op": up_op_id,
                    }),
                    OpLifecycleChange::RemoveOperation => json!({
                        "action": "remove",
                        "setup": setup_idx.to_string(),
                        "op": up_op_id,
                    }),
                };
                let _ = self.run_p53_mcp_primed(
                    "bdd_mcp_p53_op",
                    project,
                    model_files,
                    "op_manage",
                    args,
                )?;
                Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
            }
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                let setups_before = snapshot_setup_list(project);
                let bad_idx = (project.setups.len() + 5).to_string();
                let args = match fault {
                    SetupLifecycleFault::BlankSetupName => {
                        json!({ "action": "rename", "setup": "0", "name": "   " })
                    }
                    SetupLifecycleFault::OutOfRangeSetupIndex => {
                        json!({ "action": "rename", "setup": bad_idx, "name": "Out Of Range Setup" })
                    }
                    SetupLifecycleFault::RemovingLastSetup => {
                        json!({ "action": "remove", "setup": "0" })
                    }
                };
                let (rejected, error_message) = self.call_mcp_project_fault_probe(
                    "bdd_mcp_p53_err",
                    project,
                    model_files,
                    "setup_manage",
                    args,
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
