//! MCP automation tool sequence, HTTP security rejection probing, and authorized edit + rollback
//! implementations for [`super::McpDriver`].

use std::{net::SocketAddr, path::Path};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, McpServer, start_http_server,
};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome,
        mcp::{McpDriver, McpSession},
        mcp_shared::{http_call_tool, probe_http_security_rejections},
    },
    registry::StepError,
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
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("sec_job.chip.toml");

        let unauth_cfg = HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: None,
            ..HttpServerConfig::default()
        };
        let unauthenticated_network_bind_refused = unauth_cfg.validate().is_err();

        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let net_cfg = HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: Some(bearer_token.to_string()),
            ..HttpServerConfig::default()
        };
        let mut handle = start_http_server(McpServer::new(backend), net_cfg)
            .map_err(|e| StepError::Execution(format!("start authenticated 0.0.0.0 HTTP: {e}")))?;
        let connect_addr = SocketAddr::from(([127, 0, 0, 1], handle.bound_addr().port()));
        let host = format!("192.168.10.50:{}", connect_addr.port());

        let (seed_err, seed_res) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            1,
            "project_new",
            json!({
                "name": "MCP Driver Security Project",
                "output_path": proj_path.display().to_string(),
                "pure_2d": true,
                "stock_x": 100.0,
                "stock_y": 60.0,
                "stock_z": 6.0
            }),
        )?;
        if seed_err {
            handle.shutdown();
            return Err(StepError::Execution(format!(
                "seed project_new: {seed_res}"
            )));
        }

        let edit_req = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": { "strategy": "contour_2d", "name": authorized_op_name }
            }
        });
        let (missing_token_status, wrong_token_status, cross_origin_status) =
            probe_http_security_rejections(connect_addr, &host, bearer_token, &edit_req)?;

        let (_, ops_before) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            11,
            "op_list",
            json!({}),
        )?;
        let project_untouched_after_rejections = ops_before["operations"]
            .as_array()
            .is_some_and(Vec::is_empty);
        handle.shutdown();

        Ok(DriverMcpSecurityRejectionOutcome {
            unauthenticated_network_bind_refused,
            missing_token_status,
            wrong_token_status,
            cross_origin_status,
            project_untouched_after_rejections,
        })
    }

    pub(super) fn apply_authorized_mcp_edit_and_undo_impl(
        &mut self,
        bearer_token: &str,
        authorized_op_name: &str,
    ) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
        let dir = self.alloc_workspace("mcp_drv_sec_undo")?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("sec_job.chip.toml");
        let snapshot_path = dir.join("sec_job_pre_edit.chip.toml");

        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let net_cfg = HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: Some(bearer_token.to_string()),
            ..HttpServerConfig::default()
        };
        let mut handle = start_http_server(McpServer::new(backend), net_cfg)
            .map_err(|e| StepError::Execution(format!("start authenticated 0.0.0.0 HTTP: {e}")))?;
        let connect_addr = SocketAddr::from(([127, 0, 0, 1], handle.bound_addr().port()));
        let host = format!("192.168.10.50:{}", connect_addr.port());

        for (i, (tool, args)) in [
            (
                "project_new",
                json!({
                    "name": "MCP Driver Security Project",
                    "output_path": proj_path.display().to_string(),
                    "pure_2d": true,
                    "stock_x": 100.0,
                    "stock_y": 60.0,
                    "stock_z": 6.0
                }),
            ),
            (
                "project_save",
                json!({ "output_path": snapshot_path.display().to_string() }),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let (err, res) = http_call_tool(
                connect_addr,
                &host,
                Some(bearer_token),
                (i as i64) + 1,
                tool,
                args,
            )?;
            if err {
                handle.shutdown();
                return Err(StepError::Execution(format!("seed {tool}: {res}")));
            }
        }

        let (edit_err, _) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            12,
            "op_add",
            json!({ "strategy": "contour_2d", "name": authorized_op_name }),
        )?;
        let (_, ops_after) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            13,
            "op_list",
            json!({}),
        )?;
        let authorized_edit_applied = !edit_err
            && ops_after["operations"]
                .as_array()
                .is_some_and(|v| v.len() == 1);

        let (revert_err, _) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            14,
            "project_open",
            json!({ "path": snapshot_path.display().to_string() }),
        )?;
        let (_, ops_restored) = http_call_tool(
            connect_addr,
            &host,
            Some(bearer_token),
            15,
            "op_list",
            json!({}),
        )?;
        let undo_restored_prior_state =
            !revert_err && ops_restored["operations"] == Value::Array(Vec::new());

        handle.shutdown();

        Ok(DriverMcpAuthorizedUndoOutcome {
            authorized_edit_applied,
            undo_restored_prior_state,
        })
    }

    pub(super) fn probe_standalone_mcp_readonly_mode_impl(
        &mut self,
        config_dir: &Path,
    ) -> Result<crate::driver::DriverMcpReadonlyProbeOutcome, StepError> {
        let mut session = McpSession::start(None, Some(config_dir.to_path_buf()), false)?;
        let (read_is_err, _) = session.call_tool("materials_list", json!({}))?;
        let (write_is_err, write_payload) =
            session.call_tool("project_new", json!({ "name": "Blocked" }))?;
        let write_txt = write_payload.as_str().unwrap_or("");
        let write_serialized = write_payload.to_string();
        let guided_allow_write =
            write_txt.contains("--allow-write") || write_serialized.contains("--allow-write");
        Ok(crate::driver::DriverMcpReadonlyProbeOutcome {
            allowed_reads: !read_is_err,
            blocked_writes: write_is_err,
            guided_allow_write,
        })
    }
}
