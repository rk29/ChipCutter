//! Shared HTTP/JSON-RPC, security probe, and headless GUI-pump helpers for MCP automation BDD
//! drivers (`InProcessDriver`, `CliDriver`, `GuiDriver`).
//!
//! Strictly adheres to workspace safety lints (`unsafe_code = "deny"`, `unwrap_used = "deny"`,
//! `expect_used = "deny"`).

use std::{
    fmt,
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::{
    app::{ChipCutterApp, URI_GUI_STATE, WorkspaceMode},
    panels::InspectorFocus,
};
use chip_mcp::HttpServerConfig;
use chip_project::{TempExtractGuard, create_private_temp_extract_dir};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::new_headless_app,
    driver::{DriverMcpAuthorizedUndoOutcome, DriverMcpSecurityRejectionOutcome},
    registry::StepError,
};

pub(crate) const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

/// Socket read timeout for embedded GUI and loopback MCP HTTP requests, set comfortably above
/// `chip-gui`'s `HEAVY_UI_TIMEOUT` (`300 s`) so slow CI `build_gcode` / `simulate` runs never
/// time out prematurely on software-GPU runners.
pub(crate) const MCP_HTTP_READ_TIMEOUT: Duration = Duration::from_secs(330);

/// Headless GUI pump deadline, strictly longer than [`MCP_HTTP_READ_TIMEOUT`] so the HTTP client
/// worker thread always exits and surfaces its underlying transport error before the pump expires.
const GUI_MCP_PUMP_TIMEOUT: Duration = Duration::from_secs(345);

/// Parses a raw HTTP/1.1 response buffer alongside any trailing [`std::io::Error`] from
/// `TcpStream::read_to_end`, surfacing real timeout/reset/EOF diagnostics instead of swallowing
/// I/O failures into a bare `"malformed HTTP status line: "` error.
pub(crate) fn parse_http_response_with_io_context(
    addr: SocketAddr,
    context: &str,
    buf: &[u8],
    read_err: Option<&std::io::Error>,
) -> Result<(u16, String, String), StepError> {
    if buf.is_empty() {
        return match read_err {
            Some(err) => Err(StepError::Execution(format!(
                "MCP HTTP read from {addr} ({context}) failed with 0 bytes received: {err} (kind={:?})",
                err.kind()
            ))),
            None => Err(StepError::Execution(format!(
                "MCP HTTP server at {addr} ({context}) closed connection with empty response (0 bytes)"
            ))),
        };
    }

    let sep_idx = buf.windows(4).position(|w| w == b"\r\n\r\n");

    if let Some(err) = read_err {
        // On Windows loopback sockets, closing the peer socket immediately after flushing a
        // `Connection: close` response can surface `ConnectionReset` (`WSAECONNRESET`) even after
        // every byte declared by `Content-Length` has already been read. Accept that only when the
        // complete response body is already buffered.
        let complete_on_reset = err.kind() == std::io::ErrorKind::ConnectionReset
            && sep_idx.is_some_and(|idx| {
                let head_str = String::from_utf8_lossy(&buf[..idx]);
                let body_byte_len = buf.len().saturating_sub(idx + 4);
                let declared_len = head_str.lines().skip(1).find_map(|line| {
                    let (k, v) = line.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse::<usize>().ok())
                        .flatten()
                });
                declared_len.is_some_and(|expected| body_byte_len >= expected)
            });
        if !complete_on_reset {
            return Err(StepError::Execution(format!(
                "MCP HTTP read from {addr} ({context}) failed after {} byte(s): {err} (kind={:?})",
                buf.len(),
                err.kind()
            )));
        }
    }

    let raw = String::from_utf8_lossy(buf).into_owned();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let first_line = head.lines().next().unwrap_or("");
    let status = first_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| {
            StepError::Execution(format!(
                "malformed HTTP status line from {addr} ({context}): {first_line:?} ({} byte(s))",
                buf.len()
            ))
        })?;
    Ok((status, head.to_string(), resp_body.to_string()))
}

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
        .set_read_timeout(Some(MCP_HTTP_READ_TIMEOUT))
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
    let read_err = stream.read_to_end(&mut buf).err();
    let context = format!("{method} {path}");
    parse_http_response_with_io_context(addr, &context, &buf, read_err.as_ref())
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
        &json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool_name, "arguments": arguments } }),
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

/// Sends missing-token, wrong-token, and cross-origin HTTP probes against an authenticated
/// MCP HTTP server and returns `(missing_token_status, wrong_token_status, cross_origin_status)`.
pub(crate) fn probe_http_security_rejections(
    addr: SocketAddr,
    host_header: &str,
    valid_token: &str,
    edit_req: &Value,
) -> Result<(u16, u16, u16), StepError> {
    let (missing_token_status, _) = post_mcp_json(addr, host_header, None, edit_req)?;
    let (wrong_token_status, _) = post_mcp_json(addr, host_header, Some("wrong-token"), edit_req)?;
    let auth_hdr = format!("Bearer {valid_token}");
    let (cross_origin_status, _, _) = send_http_raw(
        addr,
        "POST",
        "/mcp",
        host_header,
        &[
            ("Content-Type", "application/json"),
            ("Origin", "https://attacker.example"),
            ("Authorization", auth_hdr.as_str()),
        ],
        &edit_req.to_string(),
    )?;
    Ok((
        missing_token_status,
        wrong_token_status,
        cross_origin_status,
    ))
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

    let deadline = Instant::now() + GUI_MCP_PUMP_TIMEOUT;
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

/// Probes embedded GUI MCP HTTP transport security rejections (unauthenticated `0.0.0.0` bind
/// refusal, `401` on missing/wrong bearer token, `403` on cross-origin, and untouched project).
pub(crate) fn run_embedded_gui_mcp_security_rejections(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    bearer_token: &str,
    authorized_op_name: &str,
) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
    let no_tok_err = app.start_embedded_mcp_server(
        ctx,
        HttpServerConfig {
            host: "0.0.0.0".to_string(),
            port: 0,
            auth_token: None,
            ..HttpServerConfig::default()
        },
    );
    let unauthenticated_network_bind_refused = no_tok_err.is_err();

    let bound = app
        .start_embedded_mcp_server(
            ctx,
            HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: Some(bearer_token.to_string()),
                ..HttpServerConfig::default()
            },
        )
        .map_err(|e| StepError::Execution(format!("start authenticated 0.0.0.0 GUI MCP: {e}")))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host = format!("127.0.0.1:{}", bound.port());
    let prior_project = app.project().clone();
    let edit_req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "op_add", "arguments": { "strategy": "contour_2d", "name": authorized_op_name } } });

    let (missing_token_status, wrong_token_status, cross_origin_status) =
        run_with_gui_mcp_pump(app, ctx, {
            let h = host;
            let tok = bearer_token.to_string();
            move || probe_http_security_rejections(connect_addr, &h, &tok, &edit_req)
        })?;
    let project_untouched_after_rejections = app.project() == &prior_project;
    app.stop_embedded_mcp_server();

    Ok(DriverMcpSecurityRejectionOutcome {
        unauthenticated_network_bind_refused,
        missing_token_status,
        wrong_token_status,
        cross_origin_status,
        project_untouched_after_rejections,
    })
}

/// Applies an authorized edit (`op_add`) over an authenticated embedded GUI MCP HTTP server and
/// exercises `gui_undo_redo` Undo to verify exact prior-state restoration.
pub(crate) fn run_embedded_gui_mcp_authorized_edit_and_undo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    bearer_token: &str,
    authorized_op_name: &str,
) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
    let bound = app
        .start_embedded_mcp_server(
            ctx,
            HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: Some(bearer_token.to_string()),
                ..HttpServerConfig::default()
            },
        )
        .map_err(|e| StepError::Execution(format!("start authenticated 0.0.0.0 GUI MCP: {e}")))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host = format!("127.0.0.1:{}", bound.port());
    let prior_project = app.project().clone();
    let edit_req = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "op_add", "arguments": { "strategy": "contour_2d", "name": authorized_op_name } } });

    let (ok_status, ok_body) = run_with_gui_mcp_pump(app, ctx, {
        let h = host.clone();
        let tok = bearer_token.to_string();
        move || post_mcp_json(connect_addr, &h, Some(&tok), &edit_req)
    })?;
    let authorized_edit_applied = ok_status == 200
        && ok_body["result"]["isError"] != Value::Bool(true)
        && app.project().setups[0].operations.len() == prior_project.setups[0].operations.len() + 1;

    let undo_req = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "gui_undo_redo", "arguments": { "action": "undo" } } });
    let (undo_status, _) = run_with_gui_mcp_pump(app, ctx, {
        let h = host;
        let tok = bearer_token.to_string();
        move || post_mcp_json(connect_addr, &h, Some(&tok), &undo_req)
    })?;
    let undo_restored_prior_state = undo_status == 200 && app.project() == &prior_project;

    app.stop_embedded_mcp_server();

    Ok(DriverMcpAuthorizedUndoOutcome {
        authorized_edit_applied,
        undo_restored_prior_state,
    })
}

/// Live headless desktop GUI session with an active embedded loopback MCP server for step-by-step
/// session inspection, camera/visibility updates, and PNG viewport preview capture.
pub struct GuiMcpLiveSession {
    ctx: egui::Context,
    app: ChipCutterApp,
    addr: SocketAddr,
    host: String,
    expected_project_name: String,
    next_rpc_id: i64,
}

impl fmt::Debug for GuiMcpLiveSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GuiMcpLiveSession")
            .field("addr", &self.addr)
            .field("expected_project_name", &self.expected_project_name)
            .finish_non_exhaustive()
    }
}

impl Drop for GuiMcpLiveSession {
    fn drop(&mut self) {
        self.app.stop_embedded_mcp_server();
    }
}

impl GuiMcpLiveSession {
    /// Opens a demo project in a headless desktop `ChipCutterApp` and starts its embedded MCP
    /// server on an ephemeral loopback port.
    pub(crate) fn start() -> Result<Self, StepError> {
        let (ctx, mut app) = new_headless_app();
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
            .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
            .map_err(|e| StepError::Execution(format!("start embedded GUI MCP: {e}")))?;
        let host = format!("127.0.0.1:{}", addr.port());
        Ok(Self {
            ctx,
            app,
            addr,
            host,
            expected_project_name,
            next_rpc_id: 1,
        })
    }

    fn call_rpc(&mut self, method: &str, params: Value) -> Result<Value, StepError> {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        let payload = json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
        let addr = self.addr;
        let host = self.host.clone();
        let (status, body) = run_with_gui_mcp_pump(&mut self.app, &self.ctx, move || {
            post_mcp_json(addr, &host, None, &payload)
        })?;
        if status != 200 || !body["error"].is_null() {
            return Err(StepError::Execution(format!(
                "GUI MCP '{method}' failed (status={status}): {body}"
            )));
        }
        Ok(body["result"].clone())
    }

    /// Queries both `gui_get_session_state` tool and `chipcutter://gui/state` resource and returns
    /// whether both match the open project name.
    pub(crate) fn inspect_session_state(&mut self) -> Result<bool, StepError> {
        let state_tool = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_get_session_state", "arguments": {} }),
        )?;
        let state_text = state_tool["content"][0]["text"].as_str().ok_or_else(|| {
            StepError::Execution("missing gui_get_session_state text".to_string())
        })?;
        let state_json: Value = serde_json::from_str(state_text)
            .map_err(|e| StepError::Execution(format!("parse gui_get_session_state JSON: {e}")))?;
        let reported_project_name = state_json["project_name"].as_str().unwrap_or("");

        let res_read = self.call_rpc("resources/read", json!({ "uri": URI_GUI_STATE }))?;
        let res_text = res_read["contents"][0]["text"].as_str().ok_or_else(|| {
            StepError::Execution("missing chipcutter://gui/state text".to_string())
        })?;
        let res_json: Value = serde_json::from_str(res_text)
            .map_err(|e| StepError::Execution(format!("parse gui/state resource JSON: {e}")))?;
        let resource_project_name = res_json["project_name"].as_str().unwrap_or("");
        Ok(reported_project_name == self.expected_project_name
            && resource_project_name == self.expected_project_name)
    }

    /// Applies camera preset/projection and visibility layer toggles via MCP and returns
    /// `(camera_applied, visibility_applied)`.
    pub(crate) fn apply_camera_and_visibility(
        &mut self,
        camera_preset: &str,
        orthographic: bool,
        show_rapids: bool,
        show_grid: bool,
    ) -> Result<(bool, bool), StepError> {
        let cam_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_set_camera", "arguments": { "view": camera_preset, "orthographic": orthographic } }),
        )?;
        let camera_applied = cam_res["isError"] != Value::Bool(true)
            && self.app.camera_mut().projection.is_orthographic() == orthographic;

        let vis_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_set_visibility", "arguments": { "rapids": show_rapids, "grid": show_grid } }),
        )?;
        let visibility_applied = vis_res["isError"] != Value::Bool(true)
            && self.app.highlight().show_rapids == show_rapids
            && self.app.highlight().show_grid == show_grid;

        Ok((camera_applied, visibility_applied))
    }

    /// Captures a PNG viewport preview image via `gui_capture_viewport` and returns
    /// `(png_valid_header, captured_width, captured_height, has_nonzero_pixels)`.
    pub(crate) fn capture_viewport_preview(
        &mut self,
        width: u32,
        height: u32,
    ) -> Result<(bool, u32, u32, bool), StepError> {
        let cap_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_capture_viewport", "arguments": { "width": width, "height": height } }),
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
        Ok((
            png_valid_header,
            captured_width,
            captured_height,
            has_nonzero_pixels,
        ))
    }

    /// Exercises `gui_focus_item`, `gui_select_model`, and `gui_focus_setup_part` against the
    /// live embedded GUI MCP server.
    pub(crate) fn run_focus_and_select_workflow(
        &mut self,
    ) -> Result<crate::steps::mcp_full_surface::McpGuiFocusCapture, StepError> {
        let tmp_dir = create_private_temp_extract_dir("bdd_gui_mcp_focus_bp")
            .map_err(|e| StepError::Execution(format!("create GUI MCP temp dir: {e}")))?;
        let _guard = TempExtractGuard::new(tmp_dir.clone());

        // Ensure the open project has a real 3D STEP part model so `gui_select_model` and
        // `gui_focus_setup_part` operate on genuine B-Rep geometry.
        let model_id = if let Some(m) = self.app.project().models.iter().find(|m| m.role.is_part())
        {
            m.id.clone()
        } else {
            let step_text = chip_fixtures::sample_machined_plate_step()
                .map_err(|e| StepError::Execution(format!("generate GUI focus STEP: {e}")))?;
            let step_path = tmp_dir.join("gui_focus_block.step");
            std::fs::write(&step_path, step_text.as_bytes())
                .map_err(|e| StepError::Execution(format!("write GUI focus STEP: {e}")))?;
            let add_res = self.call_rpc(
                "tools/call",
                json!({ "name": "project_models", "arguments": { "action": "add", "model_id": "gui_focus_part", "path": step_path.display().to_string(), "role": "part" } }),
            )?;
            if add_res["isError"] == Value::Bool(true) {
                return Err(StepError::Execution(format!(
                    "GUI MCP project_models(add) failed: {add_res}"
                )));
            }
            "gui_focus_part".to_string()
        };
        let setup_id = self
            .app
            .project()
            .setups
            .first()
            .map(|s| s.id.clone())
            .ok_or_else(|| StepError::Execution("GUI session project has no setups".to_string()))?;

        // 1. Focus an operation item in Project Browser & Inspector.
        let focus_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_focus_item", "arguments": { "kind": "operation", "index": 0, "tab": "passes" } }),
        )?;
        let focus_item_ok = focus_res["isError"] != Value::Bool(true)
            && matches!(self.app.inspector_focus(), InspectorFocus::Operation { .. });

        // 2. Select the 3D model via `gui_select_model`.
        let sel_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_select_model", "arguments": { "model_id": model_id } }),
        )?;
        let sel_text = sel_res["content"][0]["text"].as_str().unwrap_or("");
        let sel_json: Value = serde_json::from_str(sel_text).unwrap_or(Value::Null);
        let select_model_ok = sel_res["isError"] != Value::Bool(true)
            && sel_json["model_id"].as_str() == Some(model_id.as_str())
            && matches!(self.app.inspector_focus(), InspectorFocus::Model { .. });

        // 3. Focus the setup part with gizmo enabled via `gui_focus_setup_part`.
        let part_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_focus_setup_part", "arguments": { "setup": setup_id, "model_id": model_id, "enable_gizmo": true } }),
        )?;
        let part_text = part_res["content"][0]["text"].as_str().unwrap_or("");
        let part_json: Value = serde_json::from_str(part_text).unwrap_or(Value::Null);
        let focus_setup_part_ok = part_res["isError"] != Value::Bool(true)
            && part_json["model_id"].as_str() == Some(model_id.as_str())
            && part_json["setup_id"].as_str() == Some(setup_id.as_str())
            && part_json["gizmo_enabled"].as_bool() == Some(true)
            && matches!(self.app.inspector_focus(), InspectorFocus::Setup { .. });

        let focus_capture = crate::steps::mcp_full_surface::McpGuiFocusCapture {
            focus_item_ok,
            select_model_ok,
            focus_setup_part_ok,
            target_model_id: model_id,
            reported_model_id: part_json["model_id"].as_str().unwrap_or("").to_string(),
            gizmo_enabled: part_json["gizmo_enabled"].as_bool().unwrap_or(false),
        };
        Ok(focus_capture)
    }

    /// Opens an external G-code file in standalone Backplot Mode through `gui_open_gcode_backplot`
    /// without mutating the open CAM project.
    pub(crate) fn run_open_gcode_backplot(
        &mut self,
        gcode_text: &str,
    ) -> Result<crate::steps::mcp_full_surface::McpGuiBackplotCapture, StepError> {
        let tmp_dir = create_private_temp_extract_dir("bdd_gui_mcp_backplot")
            .map_err(|e| StepError::Execution(format!("create GUI backplot temp dir: {e}")))?;
        let _tmp_guard = TempExtractGuard::new(tmp_dir.clone());
        let project_name_before = self.app.project().project_name.clone();
        let dirty_before = self.app.is_project_dirty();
        let nc_path = tmp_dir.join("external_multipass.nc");
        std::fs::write(&nc_path, gcode_text)
            .map_err(|e| StepError::Execution(format!("write GUI backplot G-code: {e}")))?;

        let bp_res = self.call_rpc(
            "tools/call",
            json!({ "name": "gui_open_gcode_backplot", "arguments": { "gcode_path": nc_path.display().to_string(), "engine": "tri-dexel", "backend": "cpu", "wait_for_completion": true } }),
        )?;
        let bp_text = bp_res["content"][0]["text"].as_str().unwrap_or("");
        let bp_json: Value = serde_json::from_str(bp_text).unwrap_or(Value::Null);
        let in_backplot_mode = self.app.workspace_mode() == WorkspaceMode::GCodeBackplot;
        let report_passed = bp_res["isError"] != Value::Bool(true)
            && bp_json["passed"].as_bool() == Some(true)
            && self
                .app
                .backplot()
                .last_report
                .as_ref()
                .is_some_and(|r| r.passed);
        let removed_volume_mm3 = bp_json["removed_volume_mm3"].as_f64().unwrap_or(0.0);
        let project_unmutated = self.app.project().project_name == project_name_before
            && self.app.is_project_dirty() == dirty_before;

        Ok(crate::steps::mcp_full_surface::McpGuiBackplotCapture {
            in_backplot_mode,
            report_passed,
            removed_volume_mm3,
            project_unmutated,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn parse_http_response_reports_io_timeout_and_empty_eof_clearly() {
        let addr = SocketAddr::from(([127, 0, 0, 1], 7843));

        let timeout_err = io::Error::new(io::ErrorKind::TimedOut, "timed out waiting for response");
        let res = parse_http_response_with_io_context(addr, "POST /mcp", b"", Some(&timeout_err));
        let msg = res
            .expect_err("timeout with 0 bytes must error")
            .to_string();
        assert!(
            msg.contains("TimedOut") && msg.contains("0 bytes"),
            "expected explicit timeout diagnostic, got: {msg}"
        );
        assert!(
            !msg.contains("malformed HTTP status line"),
            "timeout must not be disguised as malformed HTTP status line: {msg}"
        );

        let eof_res = parse_http_response_with_io_context(addr, "POST /mcp", b"", None);
        let eof_msg = eof_res.expect_err("empty EOF must error").to_string();
        assert!(
            eof_msg.contains("empty response (0 bytes)"),
            "expected explicit empty-response diagnostic, got: {eof_msg}"
        );
    }

    #[test]
    fn parse_http_response_handles_windows_connection_reset_after_complete_body() {
        let addr = SocketAddr::from(([127, 0, 0, 1], 7843));
        let reset = io::Error::new(io::ErrorKind::ConnectionReset, "connection reset by peer");

        let complete =
            b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
        let (status, _, body) =
            parse_http_response_with_io_context(addr, "POST /mcp", complete, Some(&reset))
                .expect("complete response followed by Windows ConnectionReset must succeed");
        assert_eq!(status, 200);
        assert_eq!(body, "{\"ok\":true}");

        let truncated =
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\nConnection: close\r\n\r\n{\"ok\"";
        let err = parse_http_response_with_io_context(addr, "POST /mcp", truncated, Some(&reset))
            .expect_err("truncated response on ConnectionReset must fail")
            .to_string();
        assert!(
            err.contains("ConnectionReset"),
            "truncated reset error must name ConnectionReset, got: {err}"
        );
    }
}
