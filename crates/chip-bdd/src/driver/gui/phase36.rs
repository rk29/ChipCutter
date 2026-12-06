//! Phase 36 (`v0.36.0`) headless GUI driver actions: embedded GUI MCP project build workflow,
//! HTTP bearer/origin security & undo, and GUI MCP viewport inspection.

use chip_gui::app::ChipCutterApp;

use crate::{
    driver::{
        DriverGuiMcpViewportOutcome, DriverGuiMcpViewportRequest, DriverMcpSecurityUndoOutcome,
        DriverMcpSecurityUndoRequest, DriverMcpWorkflowOutcome, DriverMcpWorkflowRequest,
        gui::GuiDriver, phase36_shared,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn exercise_mcp_project_build_workflow_impl(
        &mut self,
        req: &DriverMcpWorkflowRequest,
    ) -> Result<DriverMcpWorkflowOutcome, StepError> {
        let dir = self.workspaces.alloc_dir("gui_p36_mcp_wf")?;
        let cfg_dir = dir.join("cfg");
        let out_dir = dir.join("gcode_out");
        let proj_path = dir.join("gui_mcp_plate.chip.toml");
        std::fs::create_dir_all(&cfg_dir)
            .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;

        // 1. Standalone read-only default guard check
        let (readonly_allowed_reads, readonly_blocked_writes, readonly_guided_allow_write) =
            phase36_shared::check_standalone_readonly_gate(Some(cfg_dir))?;

        // 2. Drive full CAM authoring -> validate -> non-blocking generate -> non-blocking simulate -> build_gcode
        //    through the live embedded GUI MCP HTTP server!
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        let addr = app
            .start_embedded_mcp_server(&self.ctx, chip_mcp::HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start GUI MCP server: {e}")))?;
        let host = format!("127.0.0.1:{}", addr.port());

        let call_gui_tool = |app: &mut ChipCutterApp,
                             ctx: &egui::Context,
                             id: i64,
                             name: &str,
                             arguments: serde_json::Value|
         -> Result<serde_json::Value, StepError> {
            let h = host.clone();
            let tool_name = name.to_string();
            let (is_err, payload) = phase36_shared::run_with_gui_mcp_pump(app, ctx, move || {
                phase36_shared::http_call_tool(addr, &h, None, id, &tool_name, arguments)
            })?;
            if is_err {
                return Err(StepError::Execution(format!(
                    "GUI MCP tool '{name}' failed: {payload}"
                )));
            }
            Ok(payload)
        };

        let mut id = 1i64;
        for (tool, args) in phase36_shared::build_workflow_tool_calls(req, &proj_path) {
            let _ = call_gui_tool(&mut app, &self.ctx, id, tool, args)?;
            id += 1;
        }
        let val_payload = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "validate",
            serde_json::json!({ "generate": true, "physics": true, "strict_physics": true }),
        )?;
        id += 1;
        let _ = call_gui_tool(&mut app, &self.ctx, id, "generate", serde_json::json!({}))?;
        id += 1;
        let sim_payload = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "simulate",
            serde_json::json!({ "engine": "heightmap", "backend": "cpu" }),
        )?;
        id += 1;
        let _ = call_gui_tool(
            &mut app,
            &self.ctx,
            id,
            "build_gcode",
            serde_json::json!({ "output_dir": out_dir.display().to_string() }),
        )?;

        app.stop_embedded_mcp_server();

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
        let mut app = ChipCutterApp::new_headless(&self.ctx);

        let no_tok_err = app.start_embedded_mcp_server(
            &self.ctx,
            chip_mcp::HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: None,
                ..chip_mcp::HttpServerConfig::default()
            },
        );
        let unauthenticated_network_bind_refused = no_tok_err.is_err();

        let bound = app
            .start_embedded_mcp_server(
                &self.ctx,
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

        let (missing_token_status, _) =
            phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || phase36_shared::post_mcp_json(connect_addr, &h, None, &p)
            })?;
        let (wrong_token_status, _) =
            phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
                let h = host.clone();
                let p = edit_req.clone();
                move || phase36_shared::post_mcp_json(connect_addr, &h, Some("wrong-token"), &p)
            })?;
        let (cross_origin_status, _, _) =
            phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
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

        let (ok_status, ok_body) = phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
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
        let (undo_status, _) = phase36_shared::run_with_gui_mcp_pump(&mut app, &self.ctx, {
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
        let mut app = ChipCutterApp::new_headless(&self.ctx);
        phase36_shared::run_gui_mcp_viewport_inspection_on_app(&mut app, &self.ctx, req)
    }
}
