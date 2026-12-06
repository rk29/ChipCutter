//! Shared HTTP/JSON-RPC and headless GUI-pump helpers for Phase 36 (`M140`) BDD drivers.
//!
//! Strictly adheres to workspace safety lints (`unsafe_code = "deny"`, `unwrap_used = "deny"`,
//! `expect_used = "deny"`).

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::app::{ChipCutterApp, URI_GUI_STATE};
use chip_mcp::{HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, McpServer};
use serde_json::{Value, json};

use crate::{
    driver::{
        DriverGuiMcpViewportOutcome, DriverGuiMcpViewportRequest, DriverMcpWorkflowOutcome,
        DriverMcpWorkflowRequest,
    },
    registry::StepError,
};

pub(crate) const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Sends a single raw HTTP/1.1 request and returns `(status_code, raw_headers, body)`.
pub(crate) fn send_http_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> Result<(u16, String, String), StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect MCP HTTP {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| StepError::Execution(format!("set_read_timeout: {e}")))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| StepError::Execution(format!("set_write_timeout: {e}")))?;

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_header}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        req.push_str(k);
        req.push_str(": ");
        req.push_str(v);
        req.push_str("\r\n");
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| StepError::Execution(format!("write HTTP request: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush HTTP request: {e}")))?;

    let mut buf = Vec::new();
    let _ = stream.read_to_end(&mut buf);
    let raw = String::from_utf8_lossy(&buf).into_owned();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| StepError::Execution(format!("malformed HTTP status line: {head}")))?;
    Ok((status, head.to_string(), resp_body.to_string()))
}

/// Sends a JSON-RPC 2.0 `POST /mcp` request over HTTP and returns `(status_code, parsed_json)`.
pub(crate) fn post_mcp_json(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    payload: &Value,
) -> Result<(u16, Value), StepError> {
    let body = payload.to_string();
    let mut headers: Vec<(&str, String)> = vec![("Content-Type", "application/json".to_string())];
    if let Some(tok) = auth_token {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    let refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (status, _, resp_body) = send_http_raw(addr, "POST", "/mcp", host_header, &refs, &body)?;
    let parsed = if resp_body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(&resp_body)
            .unwrap_or_else(|_| Value::String(resp_body.clone()))
    };
    Ok((status, parsed))
}

/// Calls an MCP tool via HTTP `POST /mcp` and returns `(is_error, parsed_text_payload)`.
pub(crate) fn http_call_tool(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    id: i64,
    tool_name: &str,
    arguments: Value,
) -> Result<(bool, Value), StepError> {
    let (status, body) = post_mcp_json(
        addr,
        host_header,
        auth_token,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": tool_name, "arguments": arguments }
        }),
    )?;
    if status != 200 {
        return Err(StepError::Execution(format!(
            "HTTP tool '{tool_name}' returned status {status}: {body}"
        )));
    }
    if !body["error"].is_null() {
        return Err(StepError::Execution(format!(
            "JSON-RPC error calling '{tool_name}': {}",
            body["error"]
        )));
    }
    let res = &body["result"];
    let is_error = res.get("isError").and_then(Value::as_bool).unwrap_or(false);
    let text = res["content"][0]["text"].as_str().ok_or_else(|| {
        StepError::Execution(format!("missing content[0].text for '{tool_name}'"))
    })?;
    let parsed =
        serde_json::from_str::<Value>(text).unwrap_or_else(|_| Value::String(text.to_string()));
    Ok((is_error, parsed))
}

/// Runs an HTTP client closure on a worker thread while pumping `app.step_mcp_headless(ctx)`
/// on the caller thread so embedded GUI MCP requests settle cleanly without blocking.
pub(crate) fn run_with_gui_mcp_pump<T: Send + 'static>(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    client_fn: impl FnOnce() -> Result<T, StepError> + Send + 'static,
) -> Result<T, StepError> {
    let done = Arc::new(AtomicBool::new(false));
    let done_worker = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let out = client_fn();
        done_worker.store(true, Ordering::Release);
        out
    });

    let deadline = Instant::now() + Duration::from_secs(60);
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(
                "timed out pumping headless GUI thread for embedded MCP request".to_string(),
            ));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);
    handle
        .join()
        .map_err(|_| StepError::Execution("GUI MCP client worker thread panicked".to_string()))?
}

/// Verifies standalone read-only default (`allow_write = false`) rejects `project_new` with
/// `--allow-write` guidance while allowing read-only tools like `materials_list`.
pub(crate) fn check_standalone_readonly_gate(
    config_dir: Option<std::path::PathBuf>,
) -> Result<(bool, bool, bool), StepError> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir,
        allow_write: false,
    })
    .map_err(|e| StepError::Execution(format!("init read-only HeadlessMcpBackend: {e}")))?;
    let mut server = McpServer::new(backend);

    let read_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "materials_list", "arguments": {} }
    });
    let read_ok = match server.handle_raw_message(&read_req.to_string()) {
        chip_mcp::McpDispatchOutcome::Response(resp) => {
            resp.error.is_none()
                && resp
                    .result
                    .as_ref()
                    .and_then(|r| r.get("isError"))
                    .and_then(Value::as_bool)
                    != Some(true)
        }
        chip_mcp::McpDispatchOutcome::NotificationAccepted => false,
    };

    let write_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "project_new", "arguments": { "name": "Blocked" } }
    });
    let (write_blocked, mentions_flag) = match server.handle_raw_message(&write_req.to_string()) {
        chip_mcp::McpDispatchOutcome::Response(resp) => {
            let is_err = resp
                .result
                .as_ref()
                .and_then(|r| r.get("isError"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let txt = resp
                .result
                .as_ref()
                .and_then(|r| r["content"][0]["text"].as_str())
                .unwrap_or("");
            (is_err, txt.contains("--allow-write"))
        }
        chip_mcp::McpDispatchOutcome::NotificationAccepted => (false, false),
    };
    Ok((read_ok, write_blocked, mentions_flag))
}

/// Runs the live embedded GUI MCP viewport inspection & PNG capture workflow on `app`.
pub(crate) fn run_gui_mcp_viewport_inspection_on_app(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    req: &DriverGuiMcpViewportRequest,
) -> Result<DriverGuiMcpViewportOutcome, StepError> {
    // Load a fast pure-2D parametric project so there is visible stock/sketches/operations
    let tools = chip_tools::default_starter_tool_library().tools;
    let demo_proj = chip_demos::build_pure2d_router_panel_demo_project(None, &tools);
    let expected_project_name = demo_proj.project_name.clone();
    app.install_headless_scene(
        demo_proj,
        Arc::new(chip_cad::CadDocument::empty()),
        0,
        chip_project::ToolpathCache::new(64),
        0,
    );

    let addr = app
        .start_embedded_mcp_server(ctx, HttpServerConfig::loopback(0))
        .map_err(|e| StepError::Execution(format!("start embedded GUI MCP: {e}")))?;
    let host = format!("127.0.0.1:{}", addr.port());

    let call_rpc = |app: &mut ChipCutterApp,
                    id: i64,
                    method: &str,
                    params: Value|
     -> Result<Value, StepError> {
        let payload = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let h = host.clone();
        let (status, body) =
            run_with_gui_mcp_pump(app, ctx, move || post_mcp_json(addr, &h, None, &payload))?;
        if status != 200 || !body["error"].is_null() {
            return Err(StepError::Execution(format!(
                "GUI MCP '{method}' failed (status={status}): {body}"
            )));
        }
        Ok(body["result"].clone())
    };

    // 1. Session state via tool & chipcutter://gui/state resource
    let state_tool = call_rpc(
        app,
        1,
        "tools/call",
        json!({ "name": "gui_get_session_state", "arguments": {} }),
    )?;
    let state_text = state_tool["content"][0]["text"]
        .as_str()
        .ok_or_else(|| StepError::Execution("missing gui_get_session_state text".to_string()))?;
    let state_json: Value = serde_json::from_str(state_text)
        .map_err(|e| StepError::Execution(format!("parse gui_get_session_state JSON: {e}")))?;
    let reported_project_name = state_json["project_name"]
        .as_str()
        .unwrap_or("")
        .to_string();

    let res_read = call_rpc(app, 2, "resources/read", json!({ "uri": URI_GUI_STATE }))?;
    let res_text = res_read["contents"][0]["text"]
        .as_str()
        .ok_or_else(|| StepError::Execution("missing chipcutter://gui/state text".to_string()))?;
    let res_json: Value = serde_json::from_str(res_text)
        .map_err(|e| StepError::Execution(format!("parse gui/state resource JSON: {e}")))?;
    let resource_project_name = res_json["project_name"].as_str().unwrap_or("").to_string();
    let session_matches_project = reported_project_name == expected_project_name
        && resource_project_name == expected_project_name;

    // 2. Switch camera preset + orthographic projection
    let cam_res = call_rpc(
        app,
        3,
        "tools/call",
        json!({
            "name": "gui_set_camera",
            "arguments": {
                "view": req.camera_preset,
                "orthographic": req.orthographic
            }
        }),
    )?;
    let camera_applied = cam_res["isError"] != Value::Bool(true)
        && app.camera_mut().projection.is_orthographic() == req.orthographic;

    // 3. Toggle visibility layers
    let vis_res = call_rpc(
        app,
        4,
        "tools/call",
        json!({
            "name": "gui_set_visibility",
            "arguments": {
                "rapids": req.show_rapids,
                "grid": req.show_grid
            }
        }),
    )?;
    let visibility_applied = vis_res["isError"] != Value::Bool(true)
        && app.highlight().show_rapids == req.show_rapids
        && app.highlight().show_grid == req.show_grid;

    // 4. Capture viewport PNG
    let cap_res = call_rpc(
        app,
        5,
        "tools/call",
        json!({
            "name": "gui_capture_viewport",
            "arguments": { "width": req.width, "height": req.height }
        }),
    )?;
    let mut png_valid_header = false;
    let mut captured_width = 0u32;
    let mut captured_height = 0u32;
    let mut has_nonzero_pixels = false;
    if cap_res["isError"] != Value::Bool(true)
        && let Some(b64) = cap_res["content"][0]["data"].as_str()
        && let Ok(bytes) = chip_mcp::base64::decode(b64)
    {
        png_valid_header = bytes.starts_with(PNG_SIGNATURE);
        if let Ok(img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png) {
            captured_width = img.width();
            captured_height = img.height();
            has_nonzero_pixels = img.to_rgba8().as_raw().iter().any(|&b| b != 0);
        }
    }

    app.stop_embedded_mcp_server();

    Ok(DriverGuiMcpViewportOutcome {
        session_matches_project,
        camera_applied,
        visibility_applied,
        png_valid_header,
        captured_width,
        captured_height,
        has_nonzero_pixels,
    })
}

/// Builds the common sequence of Pure-2D MCP tool calls for Scenario 1.
pub(crate) fn build_workflow_tool_calls(
    req: &DriverMcpWorkflowRequest,
    proj_path: &std::path::Path,
) -> Vec<(&'static str, Value)> {
    let cx = req.stock_x_mm * 0.5;
    let cy = req.stock_y_mm * 0.5;
    vec![
        (
            "project_new",
            json!({
                "name": "BDD Automated Plate",
                "output_path": proj_path.display().to_string(),
                "units": "mm",
                "machine": "generic",
                "material": "aluminum-6061-t6",
                "pure_2d": true,
                "stock_x": req.stock_x_mm,
                "stock_y": req.stock_y_mm,
                "stock_z": req.stock_z_mm
            }),
        ),
        (
            "workholding_add",
            json!({
                "kind": "spoilboard",
                "thickness_mm": 18.0,
                "allowed_overcut_mm": 0.5
            }),
        ),
        (
            "sketch_manage",
            json!({
                "action": "create",
                "id": "sk_auto",
                "name": "Automated Layout",
                "cut_depth_mm": req.stock_z_mm
            }),
        ),
        (
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": "sk_auto",
                "id": "r_pocket",
                "x": cx,
                "y": cy,
                "width": req.pocket_width_mm,
                "height": req.pocket_height_mm,
                "corner_radius": 4.0
            }),
        ),
        (
            "op_add",
            json!({
                "strategy": "pocket_2d",
                "id": "op_pocket",
                "name": "Automated Pocket",
                "tool": "T1",
                "preset": "auto",
                "top": "stock_top",
                "bottom": format!("stock_top-{:.3}", req.pocket_depth_mm),
                "stepdown": "1.5",
                "multiple_depths": true
            }),
        ),
        (
            "op_select",
            json!({
                "op": "op_pocket",
                "sketches": ["sk_auto/entity/r_pocket"]
            }),
        ),
    ]
}

/// Evaluates `build_gcode` output directory to count emitted G-code files and confirm
/// `build_summary.json` exists.
pub(crate) fn inspect_built_gcode_dir(
    out_dir: &std::path::Path,
) -> Result<(usize, bool), StepError> {
    let summary_exists = out_dir.join("build_summary.json").is_file();
    let mut gcode_count = 0usize;
    let rd = std::fs::read_dir(out_dir)
        .map_err(|e| StepError::Execution(format!("read build_gcode dir: {e}")))?;
    for entry in rd.flatten() {
        if matches!(
            entry.path().extension().and_then(|s| s.to_str()),
            Some("nc" | "ngc")
        ) {
            gcode_count += 1;
        }
    }
    Ok((gcode_count, summary_exists))
}

/// Parses a `DriverMcpWorkflowOutcome` from validate/simulate/build tool responses.
pub(crate) fn assemble_workflow_outcome(
    readonly_allowed_reads: bool,
    readonly_blocked_writes: bool,
    readonly_guided_allow_write: bool,
    val_payload: &Value,
    sim_payload: &Value,
    out_dir: &std::path::Path,
) -> Result<DriverMcpWorkflowOutcome, StepError> {
    let validation_passed = val_payload["passed"].as_bool().unwrap_or(false);
    let simulation_passed = sim_payload["passed"].as_bool().unwrap_or(false);
    let critical_error_count = sim_payload["setups"][0]["critical_error_count"]
        .as_u64()
        .unwrap_or(u64::MAX) as usize;
    let (gcode_file_count, summary_file_exists) = inspect_built_gcode_dir(out_dir)?;
    Ok(DriverMcpWorkflowOutcome {
        readonly_allowed_reads,
        readonly_blocked_writes,
        readonly_guided_allow_write,
        validation_passed,
        simulation_passed,
        critical_error_count,
        gcode_file_count,
        summary_file_exists,
    })
}
