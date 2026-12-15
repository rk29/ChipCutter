//! Atomic in-process driver primitives for MCP automation: direct `McpServer` tool execution
//! and embedded GUI MCP transport security & Undo probing.

use std::path::Path;

use serde_json::{Value, json};

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome,
        in_process::InProcessDriver, mcp_shared,
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn run_mcp_tool_sequence_impl(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, Value)],
        _validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        let backend = chip_mcp::HeadlessMcpBackend::new(chip_mcp::HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(config_dir.to_path_buf()),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let mut server = chip_mcp::McpServer::new(backend);

        let mut results = Vec::with_capacity(calls.len());
        for (idx, (name, arguments)) in calls.iter().enumerate() {
            let raw = json!({
                "jsonrpc": "2.0",
                "id": (idx as i64) + 1,
                "method": "tools/call",
                "params": { "name": name, "arguments": arguments }
            })
            .to_string();
            let chip_mcp::McpDispatchOutcome::Response(resp) = server.handle_raw_message(&raw)
            else {
                return Err(StepError::Execution(format!(
                    "expected response for tool '{name}'"
                )));
            };
            if let Some(err) = resp.error {
                return Err(StepError::Execution(format!(
                    "RPC error for '{name}': {}",
                    err.message
                )));
            }
            let res = resp
                .result
                .ok_or_else(|| StepError::Execution(format!("missing result for '{name}'")))?;
            if res.get("isError").and_then(Value::as_bool) == Some(true) {
                return Err(StepError::Execution(format!("tool '{name}' failed: {res}")));
            }
            let txt = res["content"][0]["text"]
                .as_str()
                .ok_or_else(|| StepError::Execution(format!("missing text for '{name}'")))?;
            results.push(
                serde_json::from_str::<Value>(txt)
                    .unwrap_or_else(|_| Value::String(txt.to_string())),
            );
        }
        Ok(results)
    }

    pub(super) fn probe_mcp_security_rejections_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
        let (ctx, mut app) = new_headless_app();
        mcp_shared::run_embedded_gui_mcp_security_rejections(
            &mut app,
            &ctx,
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn apply_authorized_mcp_edit_and_undo_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        let (ctx, mut app) = new_headless_app();
        mcp_shared::run_embedded_gui_mcp_authorized_edit_and_undo(
            &mut app,
            &ctx,
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn probe_standalone_mcp_readonly_mode_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<crate::driver::DriverMcpReadonlyProbeOutcome, StepError> {
        let (allowed_reads, blocked_writes, guided_allow_write) =
            mcp_shared::check_standalone_readonly_gate(Some(config_dir.to_path_buf()))?;
        Ok(crate::driver::DriverMcpReadonlyProbeOutcome {
            allowed_reads,
            blocked_writes,
            guided_allow_write,
        })
    }
}
