//! Thin CLI driver adapters delegating MCP HTTP automation workflows to
//! [`crate::workflows::mcp_bridge`] with real `chipcutter validate` & `chipcutter mcp` checks.

use std::path::Path;

use serde_json::Value;

use crate::{
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpReadonlyProbeOutcome,
        DriverMcpSecurityRejectionOutcome,
    },
    registry::StepError,
    workflows::mcp_bridge::{
        apply_http_mcp_authorized_edit_and_rollback, probe_http_mcp_readonly_mode,
        probe_http_mcp_security_rejections, run_http_mcp_tool_sequence,
    },
};

use super::{CliDriver, run_cli, run_cli_ok};

impl CliDriver {
    pub(super) fn run_mcp_tool_sequence_impl(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        let results = run_http_mcp_tool_sequence(config_dir, calls)?;
        if let Some(proj_path) = validate_project_path {
            let proj_str = proj_path.to_string_lossy().into_owned();
            let _ = run_cli_ok(&["validate", &proj_str, "--json"], "validate mcp project")?;
        }
        Ok(results)
    }

    pub(super) fn probe_mcp_security_rejections_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
        let dir = self.alloc_workspace("cli_mcp_sec_rej")?;
        let cli_no_tok = run_cli(&[
            "mcp",
            "--transport",
            "http",
            "--host",
            "0.0.0.0",
            "--port",
            "0",
            "--token",
            "",
        ]);
        probe_http_mcp_security_rejections(
            &dir,
            "CLI Security Project",
            !cli_no_tok.success(),
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn apply_authorized_mcp_edit_and_undo_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        let dir = self.alloc_workspace("cli_mcp_sec_undo")?;
        apply_http_mcp_authorized_edit_and_rollback(
            &dir,
            "CLI Security Project",
            bearer_token,
            authorized_op_name,
        )
    }

    pub(super) fn probe_standalone_mcp_readonly_mode_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<DriverMcpReadonlyProbeOutcome, StepError> {
        probe_http_mcp_readonly_mode(config_dir)
    }
}
