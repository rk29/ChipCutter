//! Phase 36 (`v0.36.0`) in-process driver actions: standalone MCP project build workflow,
//! embedded GUI MCP security & undo, and GUI MCP viewport inspection.

use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{
        DriverGuiMcpViewportOutcome, DriverGuiMcpViewportRequest, DriverMcpSecurityUndoOutcome,
        DriverMcpSecurityUndoRequest, DriverMcpWorkflowOutcome, DriverMcpWorkflowRequest,
        TempWorkspacePool, in_process::InProcessDriver, phase36_shared,
    },
    registry::StepError,
};

impl InProcessDriver {
    pub(super) fn exercise_mcp_project_build_workflow_impl(
        &mut self,
        req: &DriverMcpWorkflowRequest,
    ) -> Result<DriverMcpWorkflowOutcome, StepError> {
        let mut pool = TempWorkspacePool::default();
        let dir = pool.alloc_dir("inproc_p36_mcp_wf")?;
        let cfg_dir = dir.join("cfg");
        let out_dir = dir.join("gcode_out");
        let proj_path = dir.join("inproc_plate.chip.toml");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
            phase36_shared::check_standalone_readonly_gate(Some(cfg_dir.clone()))?;

        let backend = chip_mcp::HeadlessMcpBackend::new(chip_mcp::HeadlessMcpConfig {
            initial_project: None,
            config_dir: Some(cfg_dir),
            allow_write: true,
        })
        .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
        let mut server = chip_mcp::McpServer::new(backend);

        let call_tool = |server: &mut chip_mcp::McpServer<chip_mcp::HeadlessMcpBackend>,
                         id: i64,
                         name: &str,
                         arguments: serde_json::Value|
         -> Result<serde_json::Value, StepError> {
            let raw = serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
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
            if res.get("isError").and_then(serde_json::Value::as_bool) == Some(true) {
                return Err(StepError::Execution(format!("tool '{name}' failed: {res}")));
            }
            let txt = res["content"][0]["text"]
                .as_str()
                .ok_or_else(|| StepError::Execution(format!("missing text for '{name}'")))?;
            Ok(serde_json::from_str::<serde_json::Value>(txt)
                .unwrap_or_else(|_| serde_json::Value::String(txt.to_string())))
        };

        let mut id = 1i64;
        for (tool, args) in phase36_shared::build_workflow_tool_calls(req, &proj_path) {
            let _ = call_tool(&mut server, id, tool, args)?;
            id += 1;
        }
        let val_payload = call_tool(
            &mut server,
            id,
            "validate",
            serde_json::json!({ "generate": true, "physics": true, "strict_physics": true }),
        )?;
        id += 1;
        let sim_payload = call_tool(
            &mut server,
            id,
            "simulate",
            serde_json::json!({ "engine": "heightmap", "backend": "cpu" }),
        )?;
        id += 1;
        let _ = call_tool(
            &mut server,
            id,
            "build_gcode",
            serde_json::json!({ "output_dir": out_dir.display().to_string() }),
        )?;

        phase36_shared::assemble_workflow_outcome(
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
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);

        // 1. Non-loopback 0.0.0.0 bind without bearer token MUST be refused
        let no_tok_err = app.start_embedded_mcp_server(
            &ctx,
            chip_mcp::HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: None,
                ..chip_mcp::HttpServerConfig::default()
            },
        );
        let unauthenticated_network_bind_refused = no_tok_err.is_err();

        // 2. Start authenticated 0.0.0.0 embedded GUI MCP server
        let bound = app
            .start_embedded_mcp_server(
                &ctx,
                chip_mcp::HttpServerConfig {
                    host: "0.0.0.0".to_string(),
                    port: 0,
                    auth_token: Some(req.bearer_token.clone()),
                    ..chip_mcp::HttpServerConfig::default()
                },
            )
            .map_err(|e| {
                StepError::Execution(format!("start authenticated 0.0.0.0 GUI MCP: {e}"))
            })?;
        let connect_addr = std::net::SocketAddr::from(([127, 0, 0, 1], bound.port()));
        let host = format!("127.0.0.1:{}", bound.port());
        let prior_project = app.project().clone();
        let edit_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "op_add",
                "arguments": { "strategy": "contour_2d", "name": req.authorized_op_name }
            }
        });

        let (missing_token_status, _) = phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host.clone();
            let p = edit_req.clone();
            move || phase36_shared::post_mcp_json(connect_addr, &h, None, &p)
        })?;
        let (wrong_token_status, _) = phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host.clone();
            let p = edit_req.clone();
            move || phase36_shared::post_mcp_json(connect_addr, &h, Some("wrong-token"), &p)
        })?;
        let (cross_origin_status, _, _) = phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host.clone();
            let tok = req.bearer_token.clone();
            let body = edit_req.to_string();
            move || {
                let auth = format!("Bearer {tok}");
                phase36_shared::send_http_raw(
                    connect_addr,
                    "POST",
                    "/mcp",
                    &h,
                    &[
                        ("Content-Type", "application/json"),
                        ("Origin", "https://attacker.example"),
                        ("Authorization", auth.as_str()),
                    ],
                    &body,
                )
            }
        })?;

        let project_untouched_after_rejections = app.project() == &prior_project;

        // 3. Authorized edit applies cleanly and gui_undo_redo restores exact prior ProjectDocument
        let (ok_status, ok_body) = phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host.clone();
            let tok = req.bearer_token.clone();
            let p = edit_req.clone();
            move || phase36_shared::post_mcp_json(connect_addr, &h, Some(&tok), &p)
        })?;
        let authorized_edit_applied = ok_status == 200
            && ok_body["result"]["isError"] != serde_json::Value::Bool(true)
            && app.project().setups[0].operations.len()
                == prior_project.setups[0].operations.len() + 1;

        let undo_req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "gui_undo_redo", "arguments": { "action": "undo" } }
        });
        let (undo_status, _) = phase36_shared::run_with_gui_mcp_pump(&mut app, &ctx, {
            let h = host;
            let tok = req.bearer_token.clone();
            move || phase36_shared::post_mcp_json(connect_addr, &h, Some(&tok), &undo_req)
        })?;
        let undo_restored_prior_state = undo_status == 200 && app.project() == &prior_project;

        app.stop_embedded_mcp_server();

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
        req: &DriverGuiMcpViewportRequest,
    ) -> Result<DriverGuiMcpViewportOutcome, StepError> {
        let ctx = egui::Context::default();
        let mut app = ChipCutterApp::new_headless(&ctx);
        phase36_shared::run_gui_mcp_viewport_inspection_on_app(&mut app, &ctx, req)
    }
}
