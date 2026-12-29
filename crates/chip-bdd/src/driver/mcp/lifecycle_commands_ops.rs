//! Phase 53 (`p53-m5`) `McpDriver` implementations exercising real JSON-RPC 2.0 `setup_manage`,
//! `op_manage`, `setup_inspect`, `setup_list`, `op_list`, and `generate` tools on
//! `McpServer<HeadlessMcpBackend>`.

use std::collections::BTreeMap;

use chip_cam::OperationStatus;
use chip_project::ProjectDocument;
use serde_json::{Value, json};

use super::{McpDriver, McpSession};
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

fn parse_mcp_status(s: &str) -> OperationStatus {
    if s.eq_ignore_ascii_case("Clean") {
        OperationStatus::Clean
    } else {
        OperationStatus::Dirty
    }
}

fn apply_op_list_statuses(project: &mut ProjectDocument, op_list: &Value) {
    let Some(ops) = op_list.get("operations").and_then(Value::as_array) else {
        return;
    };
    for row in ops {
        let Some(sid) = row.get("setup_id").and_then(Value::as_str) else {
            continue;
        };
        let Some(oid) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(status) = row.get("status").and_then(Value::as_str) else {
            continue;
        };
        if let Some(setup) = project.setups.iter_mut().find(|s| s.id == sid)
            && let Some(op) = setup.operations.iter_mut().find(|o| o.id == oid)
        {
            op.runtime_status = parse_mcp_status(status);
        }
    }
}

fn maybe_prime_clean_in_session(
    session: &mut McpSession,
    needs_clean_baseline: bool,
) -> Result<(), StepError> {
    if needs_clean_baseline {
        let gen_resp = session.call_tool_ok("generate", json!({}))?;
        if gen_resp.get("passed").and_then(Value::as_bool) != Some(true) {
            return Err(StepError::Execution(format!(
                "MCP baseline generate before lifecycle mutation failed: {gen_resp}"
            )));
        }
    }
    Ok(())
}

impl McpDriver {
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
            LifecycleCommandRequest::AddSetup => self.p53_mcp_add_setup(project, model_files),
            LifecycleCommandRequest::DuplicateSetup { setup_idx } => {
                self.p53_mcp_duplicate_setup(project, model_files, setup_idx)
            }
            LifecycleCommandRequest::RemoveSetup { setup_idx } => {
                self.p53_mcp_remove_setup(project, model_files, setup_idx)
            }
            LifecycleCommandRequest::RenameSetup {
                setup_idx,
                new_name,
            } => self.p53_mcp_rename_setup(project, model_files, setup_idx, &new_name),
            LifecycleCommandRequest::ApplyUpstreamOpLifecycle {
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            } => self.p53_mcp_upstream_op_lifecycle(
                project,
                model_files,
                setup_idx,
                upstream_op_idx,
                rest_op_idx,
                change,
            ),
            LifecycleCommandRequest::SubmitInvalidSetupFault { fault } => {
                self.p53_mcp_invalid_fault(project, model_files, fault)
            }
        }
    }

    fn p53_mcp_add_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_add", project, None, Some(model_files))?;
        let resp = session.call_tool_ok("setup_manage", json!({ "action": "add" }))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        let setup_idx = resp["index"].as_u64().unwrap_or(0) as usize;
        let setup_id = resp["id"].as_str().unwrap_or("").to_string();
        let wcs_slot = reloaded.setups[setup_idx].wcs_slot;
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupAdded {
            setup_idx,
            setup_id,
            wcs_slot,
        })
    }

    fn p53_mcp_duplicate_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let needs_clean = has_clean_ops(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_dup", project, None, Some(model_files))?;
        maybe_prime_clean_in_session(&mut session, needs_clean)?;
        let resp = session.call_tool_ok(
            "setup_manage",
            json!({ "action": "duplicate", "setup": setup_idx.to_string() }),
        )?;
        let op_list = session.call_tool_ok("op_list", json!({}))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        apply_op_list_statuses(&mut reloaded, &op_list);
        let new_idx = resp["index"].as_u64().unwrap_or(1) as usize;
        let setup_id = resp["id"].as_str().unwrap_or("").to_string();
        let wcs_slot = reloaded.setups[new_idx].wcs_slot;
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupDuplicated {
            source_idx: setup_idx,
            setup_idx: new_idx,
            setup_id,
            wcs_slot,
        })
    }

    fn p53_mcp_remove_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let needs_clean = has_clean_ops(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_rm", project, None, Some(model_files))?;
        maybe_prime_clean_in_session(&mut session, needs_clean)?;
        let resp = session.call_tool_ok(
            "setup_manage",
            json!({ "action": "remove", "setup": setup_idx.to_string() }),
        )?;
        let op_list = session.call_tool_ok("op_list", json!({}))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        apply_op_list_statuses(&mut reloaded, &op_list);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupRemoved {
            removed_id: resp["removed_setup_id"].as_str().unwrap_or("").to_string(),
            remaining_setups: resp["remaining_setups"].as_u64().unwrap_or(0) as usize,
        })
    }

    fn p53_mcp_rename_setup(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        new_name: &str,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let needs_clean = has_clean_ops(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_ren", project, None, Some(model_files))?;
        maybe_prime_clean_in_session(&mut session, needs_clean)?;
        let resp = session.call_tool_ok(
            "setup_manage",
            json!({ "action": "rename", "setup": setup_idx.to_string(), "name": new_name }),
        )?;
        let op_list = session.call_tool_ok("op_list", json!({}))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        apply_op_list_statuses(&mut reloaded, &op_list);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::SetupRenamed {
            setup_idx,
            new_name: resp["name"].as_str().unwrap_or("").to_string(),
        })
    }

    fn p53_mcp_upstream_op_lifecycle(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        setup_idx: usize,
        upstream_op_idx: usize,
        rest_op_idx: usize,
        change: OpLifecycleChange,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let needs_clean = has_clean_ops(project);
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

        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_op", project, None, Some(model_files))?;
        maybe_prime_clean_in_session(&mut session, needs_clean)?;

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
        let _ = session.call_tool_ok("op_manage", args)?;
        let op_list = session.call_tool_ok("op_list", json!({}))?;
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let mut reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project: {e}")))?;
        apply_op_list_statuses(&mut reloaded, &op_list);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::UpstreamOpChanged { change, rest_op_id })
    }

    fn p53_mcp_invalid_fault(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        fault: SetupLifecycleFault,
    ) -> Result<LifecycleCommandOutcome, StepError> {
        let setups_before = snapshot_setup_list(project);
        let (_dir, proj_path, mut session) =
            self.open_session_for_project("bdd_mcp_p53_err", project, None, Some(model_files))?;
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
        let (is_error, raw_val) = session.call_tool("setup_manage", args)?;
        let raw_text = raw_val
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| raw_val.to_string());
        let _ = session.call_tool_ok("project_save", json!({}))?;
        let reloaded = ProjectDocument::load_from_path(&proj_path)
            .map_err(|e| StepError::Execution(format!("reload MCP project after fault: {e}")))?;
        let setups_after = snapshot_setup_list(&reloaded);
        *project = reloaded;
        Ok(LifecycleCommandOutcome::InvalidSetupRejected(
            P53FaultRejectionObs {
                fault,
                rejected: is_error,
                error_message: raw_text,
                setups_before,
                setups_after,
            },
        ))
    }
}
