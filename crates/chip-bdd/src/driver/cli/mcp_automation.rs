//! Atomic CLI driver primitives for MCP automation: standalone Streamable HTTP MCP server
//! tool execution (+ CLI `validate` cross-check), HTTP bearer/origin security rejection probing,
//! and authorized edit + snapshot rollback probing.

use std::{net::SocketAddr, path::Path};

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, McpServer, start_http_server,
};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome,
        mcp_shared::{http_call_tool, probe_http_security_rejections},
    },
    registry::StepError,
};

use super::{CliDriver, run_cli, run_cli_ok};

impl CliDriver {
    pub(super) fn run_mcp_tool_sequence_impl(
        &mut self,
        config_dir: &Path,
        calls: &[(&str, Value)],
        validate_project_path: Option<&Path>,
    ) -> Result<Vec<Value>, StepError> {
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(config_dir.to_path_buf()),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let mut handle = start_http_server(McpServer::new(backend), HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start CLI MCP HTTP server: {e}")))?;
        let addr = handle.bound_addr();
        let host = format!("127.0.0.1:{}", addr.port());

        let mut results = Vec::with_capacity(calls.len());
        for (idx, (tool, args)) in calls.iter().enumerate() {
            let call_res = http_call_tool(addr, &host, None, (idx as i64) + 1, tool, args.clone());
            match call_res {
                Ok((false, payload)) => results.push(payload),
                Ok((true, payload)) => {
                    handle.shutdown();
                    return Err(StepError::Execution(format!(
                        "CLI MCP tool '{tool}' returned error: {payload}"
                    )));
                }
                Err(err) => {
                    handle.shutdown();
                    return Err(err);
                }
            }
        }
        handle.shutdown();

        // Cross-check the MCP-authored project using the real `chipcutter validate` CLI command.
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
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("sec_job.chip.toml");

        // 1. Verify real `chipcutter mcp --transport http --host 0.0.0.0 --port 0` refuses without token.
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
        let unauthenticated_network_bind_refused = !cli_no_tok.success();

        // 2. Start authenticated network HTTP server with allow_write = true.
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
                "name": "CLI Security Project",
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
        let dir = self.alloc_workspace("cli_mcp_sec_undo")?;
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

        let seed_calls = [
            (
                "project_new",
                json!({
                    "name": "CLI Security Project",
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
        ];
        for (i, (tool, args)) in seed_calls.into_iter().enumerate() {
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
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(config_dir.to_path_buf()),
            allow_write: false,
        })
        .map_err(|e| StepError::Execution(format!("init ro HeadlessMcpBackend: {e}")))?;
        let mut handle = start_http_server(McpServer::new(backend), HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start CLI ro MCP HTTP server: {e}")))?;
        let addr = handle.bound_addr();
        let host = format!("127.0.0.1:{}", addr.port());

        let read_res = http_call_tool(addr, &host, None, 1, "materials_list", json!({}));
        let write_res = http_call_tool(
            addr,
            &host,
            None,
            2,
            "project_new",
            json!({ "name": "Blocked" }),
        );
        handle.shutdown();

        let (read_is_err, _) = read_res?;
        let (write_is_err, write_payload) = write_res?;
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
