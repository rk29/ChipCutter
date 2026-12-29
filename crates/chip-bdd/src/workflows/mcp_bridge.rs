//! Shared MCP HTTP transport & live desktop GUI–MCP bridge orchestration helpers lifted out of
//! `CliDriver`, `McpDriver`, `GuiDriver`, and `InProcessDriver`
//! (`probe_mcp_security_rejections`, `apply_authorized_mcp_edit_and_undo`,
//! `probe_standalone_mcp_readonly_mode`, loopback HTTP tool sequence execution, and the live
//! GUI–MCP bridge inspection/authoring/undo/async-pipeline workflows).

use std::{
    collections::HashSet,
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_demos::SampleId;
use chip_gui::app::{ChipCutterApp, URI_GUI_STATE};
use chip_mcp::{
    HeadlessMcpBackend, HeadlessMcpConfig, HttpServerConfig, McpServer, start_http_server,
};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{collect_texts, find_exotic_glyph_violations, pump_ui_frame},
    driver::{
        DriverMcpAuthorizedUndoOutcome, DriverMcpReadonlyProbeOutcome,
        DriverMcpSecurityRejectionOutcome, GuiMcpAsyncPipelineCapture, GuiMcpAuthorUndoCapture,
        GuiMcpInspectionCapture, GuiMcpReadOnlyGuardCapture,
        mcp_shared::{http_call_tool, probe_http_security_rejections},
    },
    registry::StepError,
};

const BRIDGE_HTTP_TIMEOUT: Duration = Duration::from_secs(90);

/// Executes a sequence of `(tool_name, args)` calls against a write-enabled loopback HTTP
/// `McpServer<HeadlessMcpBackend>` backed by `config_dir`.
pub(crate) fn run_http_mcp_tool_sequence(
    config_dir: &Path,
    calls: &[(&str, Value)],
) -> Result<Vec<Value>, StepError> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(config_dir.to_path_buf()),
        allow_write: true,
    })
    .map_err(|e| StepError::Execution(format!("init rw HeadlessMcpBackend: {e}")))?;
    let mut handle = start_http_server(McpServer::new(backend), HttpServerConfig::loopback(0))
        .map_err(|e| StepError::Execution(format!("start MCP HTTP server: {e}")))?;
    let addr = handle.bound_addr();
    let host = format!("127.0.0.1:{}", addr.port());

    let mut results = Vec::with_capacity(calls.len());
    for (idx, (tool, args)) in calls.iter().enumerate() {
        match http_call_tool(addr, &host, None, (idx as i64) + 1, tool, args.clone()) {
            Ok((false, payload)) => results.push(payload),
            Ok((true, payload)) => {
                handle.shutdown();
                return Err(StepError::Execution(format!(
                    "HTTP MCP tool '{tool}' returned error: {payload}"
                )));
            }
            Err(err) => {
                handle.shutdown();
                return Err(err);
            }
        }
    }
    handle.shutdown();
    Ok(results)
}

/// Probes authenticated network HTTP MCP security rejections (`401` missing/wrong bearer token,
/// `403` cross-origin) and verifies the project remains untouched afterward.
pub(crate) fn probe_http_mcp_security_rejections(
    dir: &Path,
    project_title: &str,
    unauthenticated_network_bind_refused: bool,
    bearer_token: &str,
    authorized_op_name: &str,
) -> Result<DriverMcpSecurityRejectionOutcome, StepError> {
    let cfg_dir = dir.join("cfg");
    std::fs::create_dir_all(&cfg_dir)
        .map_err(|e| StepError::Execution(format!("create cfg_dir: {e}")))?;
    let proj_path = dir.join("sec_job.chip.toml");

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
            "name": project_title,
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

/// Applies an authorized bearer-token HTTP MCP edit (`op_add`) and verifies snapshot rollback via
/// `project_open`.
pub(crate) fn apply_http_mcp_authorized_edit_and_rollback(
    dir: &Path,
    project_title: &str,
    bearer_token: &str,
    authorized_op_name: &str,
) -> Result<DriverMcpAuthorizedUndoOutcome, StepError> {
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
                "name": project_title,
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

/// Probes read-only write-gating on a loopback HTTP `McpServer<HeadlessMcpBackend>` (`allow_write = false`).
pub(crate) fn probe_http_mcp_readonly_mode(
    config_dir: &Path,
) -> Result<DriverMcpReadonlyProbeOutcome, StepError> {
    let backend = HeadlessMcpBackend::new(HeadlessMcpConfig {
        initial_project: None,
        config_dir: Some(config_dir.to_path_buf()),
        allow_write: false,
    })
    .map_err(|e| StepError::Execution(format!("init ro HeadlessMcpBackend: {e}")))?;
    let mut handle = start_http_server(McpServer::new(backend), HttpServerConfig::loopback(0))
        .map_err(|e| StepError::Execution(format!("start ro MCP HTTP server: {e}")))?;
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
    Ok(DriverMcpReadonlyProbeOutcome {
        allowed_reads: !read_is_err,
        blocked_writes: write_is_err,
        guided_allow_write,
    })
}

// ── Live Desktop GUI–MCP Bridge Workflows (Lifted from GuiDriver / InProcessDriver) ─────────────

fn send_http_mcp_request(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    session_id: &str,
    body: &str,
) -> Result<(u16, String), StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect to GUI MCP HTTP server {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(BRIDGE_HTTP_TIMEOUT))
        .map_err(|e| StepError::Execution(format!("set_read_timeout: {e}")))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| StepError::Execution(format!("set_write_timeout: {e}")))?;

    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host_header}\r\nContent-Type: application/json\r\nMcp-Session-Id: {session_id}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(tok) = auth_token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);

    stream
        .write_all(req.as_bytes())
        .map_err(|e| StepError::Execution(format!("write GUI MCP HTTP request: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush GUI MCP HTTP request: {e}")))?;

    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| StepError::Execution(format!("read GUI MCP HTTP response: {e}")))?;

    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    Ok((status, resp_body.to_string()))
}

fn post_rpc_with_ui_pump(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    payload: &Value,
) -> Result<(u16, Value), StepError> {
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("embedded MCP server is not running".to_string()))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host_header = format!("127.0.0.1:{}", bound.port());
    let auth_owned = auth_token.map(str::to_string);
    let sid_owned = session_id.to_string();
    let body = payload.to_string();

    let done = Arc::new(AtomicBool::new(false));
    let done_worker = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let res = send_http_mcp_request(
            connect_addr,
            &host_header,
            auth_owned.as_deref(),
            &sid_owned,
            &body,
        );
        done_worker.store(true, Ordering::Release);
        res
    });

    let deadline = Instant::now() + BRIDGE_HTTP_TIMEOUT;
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(format!(
                "timed out pumping headless UI thread for live GUI MCP request: {}",
                payload
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
            )));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);

    let (status, resp_body) = handle
        .join()
        .map_err(|_| StepError::Execution("GUI MCP HTTP client thread panicked".to_string()))??;
    let parsed = serde_json::from_str::<Value>(&resp_body)
        .unwrap_or_else(|_| Value::String(resp_body.clone()));
    Ok((status, parsed))
}

struct ParsedToolCall {
    http_status: u16,
    is_error: bool,
    text: String,
    json_payload: Option<Value>,
    has_png_image_block: bool,
}

fn call_gui_mcp_tool(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    req_id: u64,
    tool_name: &str,
    arguments: Value,
) -> Result<ParsedToolCall, StepError> {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "tools/call",
        "params": { "name": tool_name, "arguments": arguments }
    });
    let (http_status, resp) = post_rpc_with_ui_pump(app, ctx, session_id, auth_token, &payload)?;
    let result = resp.get("result");
    let is_error = result
        .and_then(|r| r.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| resp.get("error").is_some());

    let mut text = String::new();
    let mut has_png_image_block = false;
    if let Some(items) = result
        .and_then(|r| r.get("content"))
        .and_then(Value::as_array)
    {
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("text") => {
                    if text.is_empty()
                        && let Some(t) = item.get("text").and_then(Value::as_str)
                    {
                        text = t.to_string();
                    }
                }
                Some("image") => {
                    let mime_ok = item
                        .get("mimeType")
                        .and_then(Value::as_str)
                        .is_some_and(|m| m == "image/png");
                    let data_ok = item
                        .get("data")
                        .and_then(Value::as_str)
                        .is_some_and(|d| d.starts_with("iVBORw0KGgo") && d.len() > 64);
                    if mime_ok && data_ok {
                        has_png_image_block = true;
                    }
                }
                _ => {}
            }
        }
    }
    if text.is_empty()
        && let Some(err_msg) = resp
            .get("error")
            .and_then(|e| e.get("message"))
            .and_then(Value::as_str)
    {
        text = err_msg.to_string();
    }
    let json_payload = serde_json::from_str::<Value>(&text).ok();

    Ok(ParsedToolCall {
        http_status,
        is_error,
        text,
        json_payload,
        has_png_image_block,
    })
}

fn read_gui_mcp_resource(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    req_id: u64,
    uri: &str,
) -> Result<(u16, Option<Value>), StepError> {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "resources/read",
        "params": { "uri": uri }
    });
    let (status, resp) = post_rpc_with_ui_pump(app, ctx, session_id, auth_token, &payload)?;
    let text = resp
        .get("result")
        .and_then(|r| r.get("contents"))
        .and_then(Value::as_array)
        .and_then(|arr| arr.first())
        .and_then(|c| c.get("text"))
        .and_then(Value::as_str);
    let parsed = text.and_then(|t| serde_json::from_str::<Value>(t).ok());
    Ok((status, parsed))
}

fn audit_10_frame_workspace_stability(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    full_workspace: bool,
) -> (usize, f32, Vec<String>) {
    let mut frame_time = ctx.input(|i| i.time).max(1.0);
    for _ in 0..2 {
        frame_time += 0.05;
        let _ = pump_ui_frame(
            ctx,
            egui::vec2(1280.0, 800.0),
            frame_time,
            Vec::new(),
            |ui| {
                if full_workspace {
                    app.render_headless_workspace_frame(ui);
                } else {
                    app.draw_bottom_status_bar(ui);
                    let _ = egui::CentralPanel::default().show(ui, |_ui| {});
                }
            },
        );
    }

    let mut heights = Vec::with_capacity(10);
    let mut violations = Vec::new();
    for _ in 0..10 {
        frame_time += 0.05;
        let mut central_bottom = 0.0_f32;
        let shapes = pump_ui_frame(
            ctx,
            egui::vec2(1280.0, 800.0),
            frame_time,
            Vec::new(),
            |ui| {
                if full_workspace {
                    app.render_headless_workspace_frame(ui);
                } else {
                    app.draw_bottom_status_bar(ui);
                    let resp = egui::CentralPanel::default().show(ui, |_ui| {});
                    central_bottom = resp.response.rect.bottom();
                }
            },
        );
        if full_workspace {
            let _ = app.status_bar_snapshot().mcp_pill_label.len();
            let bar_h = ctx
                .memory(|m| {
                    m.area_rect(egui::Id::unique("bottom_status_bar"))
                        .map(|r| r.height())
                })
                .unwrap_or(chip_gui::app::status_bar::STATUS_BAR_HEIGHT);
            heights.push(bar_h);
        } else {
            heights.push(800.0 - central_bottom);
        }
        let mut texts = Vec::new();
        for cs in &shapes {
            collect_texts(&cs.shape, &mut texts);
        }
        violations.extend(find_exotic_glyph_violations(&texts));
    }

    let min_h = heights.iter().copied().fold(f32::INFINITY, f32::min);
    let max_h = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let drift = if heights.is_empty() {
        0.0
    } else {
        (max_h - min_h).abs()
    };
    (heights.len(), drift, violations)
}

/// Seeds the live desktop workspace with the built-in `MachinedPlate` sample model, setup, and op.
pub(crate) fn gui_mcp_seed_model_setup_and_op(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(|e| StepError::Execution(format!("load MachinedPlate sample: {e}")))?;
    app.sync_viewport_scene_state();
    if app.project().setups.is_empty() || app.project().setups[0].operations.is_empty() {
        return Err(StepError::Execution(
            "MachinedPlate sample missing setup or cutting operation".to_string(),
        ));
    }
    Ok(())
}

/// Queries live desktop workspace state, resources, project details, camera/visibility/focus
/// tools, and viewport capture over loopback HTTP MCP while auditing 10-frame stability.
pub(crate) fn gui_mcp_query_live_state_and_project(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpInspectionCapture, StepError> {
    let expected_project_name = app.project().project_name.clone();
    let expected_setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;
    let expected_op_id = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.id.clone())
        .ok_or_else(|| StepError::MissingState("op_0".to_string()))?;
    let primary_model_id = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .ok_or_else(|| StepError::MissingState("primary_part_model".to_string()))?;

    let (st_tools, tools_resp) = post_rpc_with_ui_pump(
        app,
        ctx,
        session_id,
        auth_token,
        &json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list", "params": {} }),
    )?;
    if st_tools != 200 {
        return Err(StepError::Assertion(format!(
            "tools/list expected HTTP 200, got {st_tools}"
        )));
    }
    let tool_names: HashSet<String> = tools_resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let has_gui_tools = [
        "gui_get_session_state",
        "gui_set_camera",
        "gui_set_visibility",
        "gui_focus_item",
        "gui_capture_viewport",
        "gui_undo_redo",
        "gui_select_model",
        "gui_focus_setup_part",
    ]
    .iter()
    .all(|name| tool_names.contains(*name));

    let (st_res_list, res_list_resp) = post_rpc_with_ui_pump(
        app,
        ctx,
        session_id,
        auth_token,
        &json!({ "jsonrpc": "2.0", "id": 11, "method": "resources/list", "params": {} }),
    )?;
    if st_res_list != 200 {
        return Err(StepError::Assertion(format!(
            "resources/list expected HTTP 200, got {st_res_list}"
        )));
    }
    let has_gui_state_resource = res_list_resp
        .get("result")
        .and_then(|r| r.get("resources"))
        .and_then(Value::as_array)
        .is_some_and(|arr| {
            arr.iter()
                .any(|r| r.get("uri").and_then(Value::as_str) == Some(URI_GUI_STATE))
        });

    let (st_gui_res, gui_res_json) =
        read_gui_mcp_resource(app, ctx, session_id, auth_token, 12, URI_GUI_STATE)?;
    if st_gui_res != 200 {
        return Err(StepError::Assertion(format!(
            "resources/read {URI_GUI_STATE} expected HTTP 200, got {st_gui_res}"
        )));
    }
    let gui_state_resource_project_name = gui_res_json
        .as_ref()
        .and_then(|v| v.get("project_name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let (st_sum_res, sum_res_json) = read_gui_mcp_resource(
        app,
        ctx,
        session_id,
        auth_token,
        13,
        "chipcutter://project/summary",
    )?;
    if st_sum_res != 200 {
        return Err(StepError::Assertion(format!(
            "resources/read project/summary expected HTTP 200, got {st_sum_res}"
        )));
    }
    let summary_resource_project_name = sum_res_json
        .as_ref()
        .and_then(|v| v.get("project_name"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let sess_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        14,
        "gui_get_session_state",
        json!({}),
    )?;
    let session_state_setup_id = sess_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("active_setup_id"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let proj_info = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        15,
        "project_info",
        json!({}),
    )?;
    let setup_insp = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        16,
        "setup_inspect",
        json!({ "setup": expected_setup_id }),
    )?;
    let op_insp = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        17,
        "op_inspect",
        json!({ "setup": expected_setup_id, "op": expected_op_id }),
    )?;
    let project_info_has_setup_and_op = proj_info.http_status == 200
        && !proj_info.is_error
        && setup_insp.http_status == 200
        && !setup_insp.is_error
        && op_insp.http_status == 200
        && !op_insp.is_error
        && setup_insp.text.contains(&expected_setup_id)
        && op_insp.text.contains(&expected_op_id);

    let cam_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        18,
        "gui_set_camera",
        json!({ "view": "iso", "fit": true, "orthographic": true }),
    )?;
    let vis_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        19,
        "gui_set_visibility",
        json!({
            "toolpaths": true,
            "rapids": true,
            "stock": true,
            "fixtures": true,
            "z_planes": true,
            "grid": true
        }),
    )?;
    let sel_model_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        20,
        "gui_select_model",
        json!({ "model_id": primary_model_id }),
    )?;
    let focus_part_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        21,
        "gui_focus_setup_part",
        json!({ "setup": expected_setup_id, "model_id": primary_model_id, "enable_gizmo": false }),
    )?;
    let focus_op_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        22,
        "gui_focus_item",
        json!({
            "kind": "operation",
            "setup": expected_setup_id,
            "id": expected_op_id,
            "tab": "geometry"
        }),
    )?;
    let focused_op_matches = focus_op_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("inspector_focus"))
        .and_then(|f| f.get("op_id"))
        .and_then(Value::as_str)
        .is_some_and(|id| id == expected_op_id);

    let cap_vp_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        23,
        "gui_capture_viewport",
        json!({ "width": 256, "height": 192 }),
    )?;

    let telemetry = app.mcp_telemetry_snapshot();
    let (layout_frame_count, layout_max_height_drift_px, layout_exotic_glyph_violations) =
        audit_10_frame_workspace_stability(app, ctx, true);

    Ok(GuiMcpInspectionCapture {
        tools_count: tool_names.len(),
        has_gui_tools,
        has_gui_state_resource,
        expected_project_name,
        expected_setup_id,
        expected_op_id,
        gui_state_resource_project_name,
        summary_resource_project_name,
        session_state_setup_id,
        project_info_has_setup_and_op,
        camera_set_ok: cam_res.http_status == 200 && !cam_res.is_error,
        visibility_set_ok: vis_res.http_status == 200 && !vis_res.is_error,
        focus_item_ok: focus_op_res.http_status == 200 && !focus_op_res.is_error,
        focused_op_matches,
        select_model_ok: sel_model_res.http_status == 200 && !sel_model_res.is_error,
        focus_setup_part_ok: focus_part_res.http_status == 200 && !focus_part_res.is_error,
        capture_viewport_png_ok: cap_vp_res.http_status == 200
            && !cap_vp_res.is_error
            && cap_vp_res.has_png_image_block,
        telemetry_total_calls: telemetry.total_calls,
        telemetry_recent_count: telemetry.recent_calls.len(),
        layout_frame_count,
        layout_max_height_drift_px,
        layout_exotic_glyph_violations,
    })
}

/// Adds an operation, fixture, and keep-out on the live desktop workspace via loopback HTTP MCP.
pub(crate) fn gui_mcp_add_op_fixture_keepout(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpAuthorUndoCapture, StepError> {
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    let ops_before = app.project().setups[0].operations.len();
    let fixtures_before = app.project().setups[0].fixtures.len();
    let keepouts_before = app.project().avoid_regions.len();

    let op_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        30,
        "op_add",
        json!({ "setup": setup_id, "strategy": "facing", "name": "Live Bridge Facing" }),
    )?;
    let fix_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        31,
        "workholding_add",
        json!({ "setup": setup_id, "kind": "vise", "vise_preset": "generic" }),
    )?;
    let ko_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        32,
        "keepout_manage",
        json!({ "action": "add", "name": "Live Bridge Keep-Out" }),
    )?;

    let all_add_calls_ok = op_res.http_status == 200
        && !op_res.is_error
        && fix_res.http_status == 200
        && !fix_res.is_error
        && ko_res.http_status == 200
        && !ko_res.is_error;

    Ok(GuiMcpAuthorUndoCapture {
        ops_before,
        fixtures_before,
        keepouts_before,
        ops_after_add: app.project().setups[0].operations.len(),
        fixtures_after_add: app.project().setups[0].fixtures.len(),
        keepouts_after_add: app.project().avoid_regions.len(),
        undo_len_after_add: app.undo_len(),
        all_add_calls_ok,
        ..Default::default()
    })
}

/// Applies 3 `gui_undo_redo` (`undo` or `redo`) calls on the live desktop workspace over HTTP MCP.
fn gui_mcp_invoke_undo_or_redo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    action: &str,
    base_req_id: u64,
) -> Result<usize, StepError> {
    let mut applied = 0usize;
    for step in 0..3_u64 {
        let res = call_gui_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            base_req_id + step,
            "gui_undo_redo",
            json!({ "action": action }),
        )?;
        if res.http_status == 200
            && !res.is_error
            && res
                .json_payload
                .as_ref()
                .and_then(|v| v.get("applied"))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            applied += 1;
        }
    }
    Ok(applied)
}

/// Invokes 3 `gui_undo_redo` (`undo`) steps on the live desktop workspace and records counts.
pub(crate) fn gui_mcp_invoke_undo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    cap: &mut GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    cap.undo_calls_applied =
        gui_mcp_invoke_undo_or_redo(app, ctx, session_id, auth_token, "undo", 40)?;
    cap.ops_after_undo = app.project().setups[0].operations.len();
    cap.fixtures_after_undo = app.project().setups[0].fixtures.len();
    cap.keepouts_after_undo = app.project().avoid_regions.len();
    Ok(())
}

/// Invokes 3 `gui_undo_redo` (`redo`) steps on the live desktop workspace and records counts.
pub(crate) fn gui_mcp_invoke_redo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    cap: &mut GuiMcpAuthorUndoCapture,
) -> Result<(), StepError> {
    cap.redo_calls_applied =
        gui_mcp_invoke_undo_or_redo(app, ctx, session_id, auth_token, "redo", 50)?;
    cap.ops_after_redo = app.project().setups[0].operations.len();
    cap.fixtures_after_redo = app.project().setups[0].fixtures.len();
    cap.keepouts_after_redo = app.project().avoid_regions.len();
    Ok(())
}

/// Runs async `generate` and `simulate` over loopback HTTP MCP while pumping headless GUI frames.
pub(crate) fn gui_mcp_run_live_generate_and_simulate(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpAsyncPipelineCapture, StepError> {
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    let gen_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        60,
        "generate",
        json!({ "setup": setup_id }),
    )?;
    let generate_passed = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("passed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let generated_op_count = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("generated_count"))
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .unwrap_or(0);
    let total_segment_count = gen_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("operations"))
        .and_then(Value::as_array)
        .map(|ops| {
            ops.iter()
                .filter_map(|o| o.get("segment_count").and_then(Value::as_u64))
                .map(|n| usize::try_from(n).unwrap_or(0))
                .sum()
        })
        .unwrap_or(0);

    let sim_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        61,
        "simulate",
        json!({
            "setup": setup_id,
            "engine": "heightmap",
            "resolution": "standard",
            "backend": "cpu"
        }),
    )?;
    let simulate_passed = sim_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("passed"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let first_setup_sim = sim_res
        .json_payload
        .as_ref()
        .and_then(|v| v.get("setups"))
        .and_then(Value::as_array)
        .and_then(|a| a.first());

    Ok(GuiMcpAsyncPipelineCapture {
        generate_http_status: gen_res.http_status,
        generate_is_error: gen_res.is_error,
        generate_passed,
        generated_op_count,
        total_segment_count,
        simulate_http_status: sim_res.http_status,
        simulate_is_error: sim_res.is_error,
        simulate_passed,
        sim_total_time_sec: first_setup_sim
            .and_then(|s| s.get("total_time_sec"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        sim_initial_volume_mm3: first_setup_sim
            .and_then(|s| s.get("initial_stock_volume_mm3"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        sim_remaining_volume_mm3: first_setup_sim
            .and_then(|s| s.get("remaining_stock_volume_mm3"))
            .and_then(Value::as_f64)
            .unwrap_or(0.0),
        app_has_active_sim_result: app.sim_panel_mut().active_result.is_some(),
    })
}

/// Probes read-only inspection and modifying edit refusal against a desktop MCP server in
/// `local-read-only` mode (retired alongside read-only desktop mode in `p61-m3`).
pub(crate) fn gui_mcp_probe_read_only_guard(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiMcpReadOnlyGuardCapture, StepError> {
    let before_project = app.project().clone();
    let before_undo_len = app.undo_len();
    let setup_id = app
        .project()
        .setups
        .first()
        .map(|s| s.id.clone())
        .ok_or_else(|| StepError::MissingState("setup_0".to_string()))?;

    let state_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        70,
        "gui_get_session_state",
        json!({}),
    )?;
    let info_res = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        71,
        "project_info",
        json!({}),
    )?;
    let (res_status, gui_res_json) =
        read_gui_mcp_resource(app, ctx, session_id, auth_token, 72, URI_GUI_STATE)?;

    let op_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        73,
        "op_add",
        json!({ "setup": setup_id, "strategy": "facing", "name": "Must Be Refused" }),
    )?;
    let undo_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        74,
        "gui_undo_redo",
        json!({ "action": "undo" }),
    )?;
    let gen_write = call_gui_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        75,
        "generate",
        json!({ "setup": setup_id }),
    )?;

    let project_unchanged = *app.project() == before_project;
    let undo_len_unchanged = app.undo_len() == before_undo_len;
    let (
        status_bar_frame_count,
        status_bar_max_height_drift_px,
        status_bar_exotic_glyph_violations,
    ) = audit_10_frame_workspace_stability(app, ctx, false);

    Ok(GuiMcpReadOnlyGuardCapture {
        read_only_enabled: app.is_mcp_read_only(),
        session_state_ok: state_res.http_status == 200 && !state_res.is_error,
        project_info_ok: info_res.http_status == 200 && !info_res.is_error,
        gui_state_resource_ok: res_status == 200 && gui_res_json.is_some(),
        write_op_add_rejected: op_write.http_status == 200 && op_write.is_error,
        write_op_add_mentions_read_only: op_write.text.to_ascii_lowercase().contains("read-only"),
        write_undo_redo_rejected: undo_write.http_status == 200 && undo_write.is_error,
        write_undo_redo_mentions_read_only: undo_write
            .text
            .to_ascii_lowercase()
            .contains("read-only"),
        write_generate_rejected: gen_write.http_status == 200 && gen_write.is_error,
        project_unchanged,
        undo_len_unchanged,
        status_bar_frame_count,
        status_bar_max_height_drift_px,
        status_bar_exotic_glyph_violations,
    })
}
