//! Thin MCP driver adapters delegating HTTP security/rollback workflows to
//! [`crate::workflows::mcp_bridge`] and direct tool sequences to [`McpSession`].

use std::path::Path;

use chip_mcp::HttpServerConfig;
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpReadonlyProbeOutcome,
        DriverMcpSecurityRejectionOutcome,
        mcp::{McpDriver, McpSession},
    },
    registry::StepError,
    workflows::mcp_bridge::{
        apply_http_mcp_authorized_edit_and_rollback, probe_http_mcp_security_rejections,
    },
};

impl McpDriver {
    pub(super) fn run_mcp_tool_sequence_impl(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), true)?;
        let mut results = Vec::with_capacity(calls.len());
        for (tool, args) in calls {
            results.push(session.call_tool_ok(tool, args.clone())?);
        }
        if let Some(proj_path) = validate_project_path {
            let mut val_session = McpSession::start(
                Some(proj_path.to_path_buf()),
                Some(config_dir.to_path_buf()),
                false,
            )?;
            let val = val_session.call_tool_ok("validate", json!({}))?;
            if val["passed"].as_bool() != Some(true) {
                return Err(StepError::Assertion(format!(
                    "read-only MCP `validate` failed on authored project: {val}"
                )));
            }
        }
        Ok(results)
    }

    pub(super) fn probe_mcp_security_rejections_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
        let dir = self.alloc_workspace("mcp_drv_sec_rej")?;
        let unauth_cfg = HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: None,
            ..HttpServerConfig::default()
        };
        probe_http_mcp_security_rejections(
            &dir,
            "MCP Driver Security Project",
            unauth_cfg.validate().is_err(),
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn apply_authorized_mcp_edit_and_undo_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        let dir = self.alloc_workspace("mcp_drv_sec_undo")?;
        apply_http_mcp_authorized_edit_and_rollback(
            &dir,
            "MCP Driver Security Project",
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn probe_standalone_mcp_readonly_mode_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<DriverMcpReadonlyProbeOutcome, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), false)?;
        let (read_err, _) = session.call_tool("materials_list", json!({}))?;
        let (write_err, write_payload) =
            session.call_tool("project_new", json!({ "name": "Blocked" }))?;
        let guided_allow_write =
            write_err && super::error_payload_text(&write_payload).contains("--allow-write");
        Ok(DriverMcpReadonlyProbeOutcome {
            allowed_reads: !read_err,
            blocked_writes: write_err,
            guided_allow_write,
        })
    }
}
