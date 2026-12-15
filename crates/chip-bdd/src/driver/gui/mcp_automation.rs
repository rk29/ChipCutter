//! Atomic headless GUI driver primitives for MCP automation: embedded `ChipCutterApp` HTTP MCP
//! tool execution and embedded GUI MCP transport security & Undo probing.

use std::path::Path;

use serde_json::Value;

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome, gui::GuiDriver,
        mcp_shared,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn run_mcp_tool_sequence_impl(
        &mut self,
        _config_dir: &Path,
        calls: &[(&str, Value)],
        _validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        let (ctx, mut app) = new_headless_app();
        let addr = app
            .start_embedded_mcp_server(&ctx, chip_mcp::HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start GUI MCP server: {e}")))?;
        let host = format!("127.0.0.1:{}", addr.port());

        let mut results = Vec::with_capacity(calls.len());
        for (idx, (name, arguments)) in calls.iter().enumerate() {
            let h = host.clone();
            let tool_name = (*name).to_string();
            let args = arguments.clone();
            let id = (idx as i64) + 1;
            let call_res = mcp_shared::run_with_gui_mcp_pump(&mut app, &ctx, move || {
                mcp_shared::http_call_tool(addr, &h, None, id, &tool_name, args)
            });
            match call_res {
                Ok((false, payload)) => results.push(payload),
                Ok((true, payload)) => {
                    app.stop_embedded_mcp_server();
                    return Err(StepError::Execution(format!(
                        "GUI MCP tool '{name}' failed: {payload}"
                    )));
                }
                Err(err) => {
                    app.stop_embedded_mcp_server();
                    return Err(err);
                }
            }
        }
        app.stop_embedded_mcp_server();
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
