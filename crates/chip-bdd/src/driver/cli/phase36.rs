//! Phase 36 (`M140`) MCP & CLI automation implementations for [`CliDriver`].

use std::net::SocketAddr;

use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, McpServer, start_http_server,
};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverGuiMcpViewportOutcome, DriverGuiMcpViewportRequest, DriverKind,
        DriverMcpSecurityUndoOutcome, DriverMcpSecurityUndoRequest, DriverMcpWorkflowOutcome,
        DriverMcpWorkflowRequest, not_applicable,
        phase36_shared::{
            assemble_workflow_outcome, build_workflow_tool_calls, check_standalone_readonly_gate,
            http_call_tool, post_mcp_json, send_http_raw,
        },
    },
    registry::StepError,
};

use super::{CliDriver, run_cli, run_cli_ok};

impl CliDriver {
    pub(super) fn exercise_mcp_project_build_workflow_impl(
        &mut self,
        req: &DriverMcpWorkflowRequest,
    ) -> Result<DriverMcpWorkflowOutcome, StepError> {
        let dir = self.alloc_workspace("cli_p36_mcp_wf")?;
        let cfg_dir = dir.join("cfg");
        let out_dir = dir.join("gcode_out");
        let proj_path = dir.join("mcp_cli_plate.chip.toml");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        // 1. Verify standalone read-only default blocks project writes and guides --allow-write
        let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
            check_standalone_readonly_gate(Some(cfg_dir.clone()))?;

        // 2. Start standalone Streamable HTTP server with allow_write = true and drive over TCP
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let mut handle = start_http_server(McpServer::new(backend), HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start CLI MCP HTTP server: {e}")))?;
        let addr = handle.bound_addr();
        let host = format!("127.0.0.1:{}", addr.port());

        let mut rpc_id = 1i64;
        for (tool, args) in build_workflow_tool_calls(req, &proj_path) {
            let (is_err, payload) = http_call_tool(addr, &host, None, rpc_id, tool, args)?;
            rpc_id += 1;
            if is_err {
                handle.shutdown();
                return Err(StepError::Execution(format!(
                    "CLI MCP tool '{tool}' returned error: {payload}"
                )));
            }
        }

        let (val_err, val_payload) = http_call_tool(
            addr,
            &host,
            None,
            rpc_id,
            "validate",
            json!({ "generate": true, "physics": true, "strict_physics": true }),
        )?;
        rpc_id += 1;
        if val_err {
            handle.shutdown();
            return Err(StepError::Execution(format!(
                "CLI MCP validate returned error: {val_payload}"
            )));
        }

        let (sim_err, sim_payload) = http_call_tool(
            addr,
            &host,
            None,
            rpc_id,
            "simulate",
            json!({ "engine": "heightmap", "backend": "cpu" }),
        )?;
        rpc_id += 1;
        if sim_err {
            handle.shutdown();
            return Err(StepError::Execution(format!(
                "CLI MCP simulate returned error: {sim_payload}"
            )));
        }

        let (build_err, build_payload) = http_call_tool(
            addr,
            &host,
            None,
            rpc_id,
            "build_gcode",
            json!({ "output_dir": out_dir.display().to_string() }),
        )?;
        rpc_id += 1;
        if build_err {
            handle.shutdown();
            return Err(StepError::Execution(format!(
                "CLI MCP build_gcode returned error: {build_payload}"
            )));
        }

        let (save_err, save_payload) = http_call_tool(
            addr,
            &host,
            None,
            rpc_id,
            "project_save",
            json!({ "output_path": proj_path.display().to_string() }),
        )?;
        handle.shutdown();
        if save_err {
            return Err(StepError::Execution(format!(
                "CLI MCP project_save returned error: {save_payload}"
            )));
        }

        // Cross-check the MCP-authored project using the real `chipcutter validate` CLI command
        let proj_str = proj_path.to_string_lossy().into_owned();
        let _ = run_cli_ok(&["validate", &proj_str, "--json"], "validate mcp project")?;

        assemble_workflow_outcome(
            readonly_allowed_reads,
            readonly_blocked_writes,
            readonly_guided_allow_write,
            &val_payload,
            &sim_payload,
            &out_dir,
        )
    }

    pub(super) fn exercise_mcp_security_and_undo_impl(
        &mut self,
        req: &DriverMcpSecurityUndoRequest,
    ) -> Result<DriverMcpSecurityUndoOutcome, StepError> {
        let dir = self.alloc_workspace("cli_p36_mcp_sec")?;
        let cfg_dir = dir.join("cfg");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
        let proj_path = dir.join("sec_job.chip.toml");
        let snapshot_path = dir.join("sec_job_pre_edit.chip.toml");

        // 1. Verify real `chipcutter mcp --transport http --host 0.0.0.0 --port 0` refuses without token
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

        // 2. Start authenticated network HTTP server with allow_write = true
        let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let net_cfg = HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: Some(req.bearer_token.clone()),
            ..HttpServerConfig::default()
        };
        let mut handle = start_http_server(McpServer::new(backend), net_cfg)
            .map_err(|e| StepError::Execution(format!("start authenticated 0.0.0.0 HTTP: {e}")))?;
        let connect_addr = SocketAddr::from(([127, 0, 0, 1], handle.bound_addr().port()));
        let host = format!("192.168.10.50:{}", connect_addr.port());
        let tok = req.bearer_token.as_str();

        // Seed active project and save a pre-edit snapshot
        let (err, res) = http_call_tool(
            connect_addr,
            &host,
            Some(tok),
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
        if err {
            handle.shutdown();
            return Err(StepError::Execution(format!("seed project_new: {res}")));
        }
        let (err, res) = http_call_tool(
            connect_addr,
            &host,
            Some(tok),
            2,
            "project_save",
            json!({ "output_path": snapshot_path.display().to_string() }),
        )?;
        if err {
            handle.shutdown();
            return Err(StepError::Execution(format!(
                "save pre-edit snapshot: {res}"
            )));
        }

        let edit_req = json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": { "strategy": "contour_2d", "name": req.authorized_op_name }
            }
        });

        // Missing token -> 401
        let (missing_token_status, _) = post_mcp_json(connect_addr, &host, None, &edit_req)?;
        // Wrong token -> 401
        let (wrong_token_status, _) =
            post_mcp_json(connect_addr, &host, Some("invalid-token"), &edit_req)?;
        // Cross-origin Origin even with valid token -> 403
        let auth_hdr = format!("Bearer {tok}");
        let (cross_origin_status, _, _) = send_http_raw(
            connect_addr,
            "POST",
            "/mcp",
            &host,
            &[
                ("Content-Type", "application/json"),
                ("Origin", "https://attacker.example"),
                ("Authorization", auth_hdr.as_str()),
            ],
            &edit_req.to_string(),
        )?;

        // Confirm project op list is still empty (0 ops) after all rejected requests
        let (_, ops_before) =
            http_call_tool(connect_addr, &host, Some(tok), 11, "op_list", json!({}))?;
        let count_before = ops_before["operations"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(usize::MAX);
        let project_untouched_after_rejections = count_before == 0;

        // Authorized edit applies cleanly
        let (edit_err, _) = http_call_tool(
            connect_addr,
            &host,
            Some(tok),
            12,
            "op_add",
            json!({ "strategy": "contour_2d", "name": req.authorized_op_name }),
        )?;
        let (_, ops_after) =
            http_call_tool(connect_addr, &host, Some(tok), 13, "op_list", json!({}))?;
        let count_after = ops_after["operations"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0);
        let authorized_edit_applied = !edit_err && count_after == 1;

        // Revert to saved pre-edit snapshot via project_open and confirm exact prior state (0 ops)
        let (revert_err, _) = http_call_tool(
            connect_addr,
            &host,
            Some(tok),
            14,
            "project_open",
            json!({ "path": snapshot_path.display().to_string() }),
        )?;
        let (_, ops_restored) =
            http_call_tool(connect_addr, &host, Some(tok), 15, "op_list", json!({}))?;
        let count_restored = ops_restored["operations"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(usize::MAX);
        let undo_restored_prior_state = !revert_err
            && count_restored == 0
            && ops_restored["operations"] == Value::Array(Vec::new());

        handle.shutdown();

        Ok(DriverMcpSecurityUndoOutcome {
            unauthenticated_network_bind_refused,
            missing_token_status,
            wrong_token_status,
            cross_origin_status,
            project_untouched_after_rejections,
            authorized_edit_applied,
            undo_restored_prior_state,
        })
    }

    pub(super) fn exercise_gui_mcp_viewport_inspection_impl(
        &mut self,
        _req: &DriverGuiMcpViewportRequest,
    ) -> Result<DriverGuiMcpViewportOutcome, StepError> {
        Err(not_applicable(
            DriverKind::Cli,
            "exercise_gui_mcp_viewport_inspection",
        ))
    }
}
