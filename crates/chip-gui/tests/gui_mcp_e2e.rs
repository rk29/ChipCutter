#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! End-to-End Embedded Desktop GUI MCP Collaboration Test Suite (`Milestone 140`).
//!
//! Verifies live headless `ChipCutterApp` + embedded Streamable HTTP MCP collaboration:
//! - Stopped-by-default startup on launch and non-loopback `0.0.0.0` refusal without bearer token
//! - Authenticated `0.0.0.0` & `127.0.0.1` Bearer enforcement (`401` on missing/wrong token, `403` on cross-origin)
//! - Configurable port & `AddrInUse` diagnostics
//! - Live Pure-2D authoring -> validate -> non-blocking `generate` -> non-blocking `simulate` -> `build_gcode`
//! - `gui_get_session_state`, `chipcutter://gui/state`, `gui_set_camera`, `gui_set_visibility`,
//!   `gui_focus_item`, atomic `gui_undo_redo`, and real Vulkan Lavapipe `gui_capture_viewport` PNG decoding

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::{
    app::{ChipCutterApp, GuiMcpStatus, URI_GUI_STATE},
    panels::InspectorFocus,
};
use chip_mcp::{HttpServerConfig, MCP_PROTOCOL_FALLBACK_VERSION, MCP_PROTOCOL_VERSION};
use serde_json::{Value, json};

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";

struct ScopedTempDir(PathBuf);

impl ScopedTempDir {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chip_gui_mcp_e2e_{tag}_{}_{}",
            std::process::id(),
            id
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for ScopedTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to GUI MCP HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();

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

    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, head.to_string(), resp_body.to_string())
}

fn run_with_ui_pump<T: Send + 'static>(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    client_fn: impl FnOnce() -> T + Send + 'static,
) -> T {
    let done = Arc::new(AtomicBool::new(false));
    let done_worker = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let out = client_fn();
        done_worker.store(true, Ordering::Release);
        out
    });

    let deadline = Instant::now() + Duration::from_secs(60);
    while !done.load(Ordering::Acquire) {
        assert!(
            Instant::now() < deadline,
            "timed out pumping headless GUI thread for embedded MCP request"
        );
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);
    handle.join().expect("MCP client thread panicked")
}

fn post_mcp_json(
    addr: SocketAddr,
    host_header: &str,
    auth_token: Option<&str>,
    payload: &Value,
) -> (u16, Value) {
    let body = payload.to_string();
    let mut headers: Vec<(&str, String)> = vec![("Content-Type", "application/json".to_string())];
    if let Some(tok) = auth_token {
        headers.push(("Authorization", format!("Bearer {tok}")));
    }
    let refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let (status, _, resp_body) = send_http(addr, "POST", "/mcp", host_header, &refs, &body);
    let parsed = serde_json::from_str::<Value>(&resp_body)
        .unwrap_or_else(|_| Value::String(resp_body.clone()));
    (status, parsed)
}

#[test]
fn gui_mcp_e2e_security_non_loopback_bearer_origin_host_and_port_in_use() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    // 1. Stopped by default on launch
    assert!(!app.is_mcp_server_running());
    assert_eq!(app.mcp_bound_addr(), None);
    assert_eq!(app.mcp_telemetry_snapshot().status, GuiMcpStatus::Stopped);
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);

    // 2. Non-loopback 0.0.0.0 refused without bearer token
    let err = app
        .start_embedded_mcp_server(
            &ctx,
            HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: None,
                ..HttpServerConfig::default()
            },
        )
        .expect_err("0.0.0.0 without bearer token must be refused");
    assert!(err.to_lowercase().contains("bearer token"));
    assert!(!app.is_mcp_server_running());

    // 3. Authenticated 0.0.0.0 accepted; 401 on missing/wrong token; 403 on cross-origin Origin
    let token = chip_mcp::generate_bearer_token();
    let bound_net = app
        .start_embedded_mcp_server(
            &ctx,
            HttpServerConfig {
                host: "0.0.0.0".to_string(),
                port: 0,
                auth_token: Some(token.clone()),
                ..HttpServerConfig::default()
            },
        )
        .expect("0.0.0.0 with bearer token must start");
    let connect_net = SocketAddr::from(([127, 0, 0, 1], bound_net.port()));
    let host_net = format!("192.168.50.10:{}", bound_net.port());
    let ping_req = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" });

    let (st_missing, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let req = ping_req.clone();
        move || post_mcp_json(connect_net, &host, None, &req)
    });
    assert_eq!(st_missing, 401);

    let (st_wrong, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let req = ping_req.clone();
        move || post_mcp_json(connect_net, &host, Some("not-the-token"), &req)
    });
    assert_eq!(st_wrong, 401);

    let (st_origin, _, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let tok = token.clone();
        let body = ping_req.to_string();
        move || {
            let auth = format!("Bearer {tok}");
            send_http(
                connect_net,
                "POST",
                "/mcp",
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Origin", "https://attacker.example"),
                    ("Authorization", auth.as_str()),
                ],
                &body,
            )
        }
    });
    assert_eq!(st_origin, 403);

    let (st_ok, body_ok) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let tok = token.clone();
        let req = ping_req.clone();
        move || post_mcp_json(connect_net, &host, Some(&tok), &req)
    });
    assert_eq!(st_ok, 200);
    assert_eq!(body_ok["result"], json!({}));

    // 4. Configurable port & AddrInUse diagnostic
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();
    let err = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(occupied_port))
        .expect_err("binding occupied port must fail");
    assert!(
        err.to_lowercase().contains("already in use"),
        "expected AddrInUse diagnostic, got: {err}"
    );
    drop(occupied);

    app.stop_embedded_mcp_server();
    assert!(!app.is_mcp_server_running());
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);
}

#[test]
fn gui_mcp_e2e_live_authoring_controls_undo_redo_and_viewport_png_capture() {
    let tmp = ScopedTempDir::new("live_collab");
    let proj_path = tmp.0.join("gui_e2e_plate.chip.toml");
    let out_dir = tmp.0.join("gcode");

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let token = chip_mcp::generate_bearer_token();
    let addr = app
        .start_embedded_mcp_server(
            &ctx,
            HttpServerConfig {
                host: "127.0.0.1".to_string(),
                port: 0,
                auth_token: Some(token.clone()),
                ..HttpServerConfig::default()
            },
        )
        .expect("start authenticated loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());

    let call = |app: &mut ChipCutterApp, id: i64, method: &str, params: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let h = host.clone();
        let tok = token.clone();
        let (status, body) =
            run_with_ui_pump(app, &ctx, move || post_mcp_json(addr, &h, Some(&tok), &req));
        assert_eq!(status, 200, "method {method} HTTP {status}: {body}");
        assert!(body["error"].is_null(), "method {method} RPC error: {body}");
        body["result"].clone()
    };

    // 1. Handshake (2025-03-26 & 2024-11-05) & exact catalog counts (55 tools, 8 resources, 2 templates, 4 prompts)
    let init_new = call(
        &mut app,
        1,
        "initialize",
        json!({ "protocolVersion": MCP_PROTOCOL_VERSION }),
    );
    assert_eq!(init_new["protocolVersion"], MCP_PROTOCOL_VERSION);
    let init_old = call(
        &mut app,
        2,
        "initialize",
        json!({ "protocolVersion": MCP_PROTOCOL_FALLBACK_VERSION }),
    );
    assert_eq!(init_old["protocolVersion"], MCP_PROTOCOL_FALLBACK_VERSION);

    assert_eq!(
        call(&mut app, 3, "tools/list", json!({}))["tools"]
            .as_array()
            .unwrap()
            .len(),
        62
    );
    assert_eq!(
        call(&mut app, 4, "resources/list", json!({}))["resources"]
            .as_array()
            .unwrap()
            .len(),
        8
    );
    assert_eq!(
        call(&mut app, 5, "resources/templates/list", json!({}))["resourceTemplates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        call(&mut app, 6, "prompts/list", json!({}))["prompts"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    // 2. Author a live Pure-2D job -> validate -> non-blocking generate -> non-blocking simulate -> build_gcode
    for (id, name, args) in [
        (
            10,
            "project_new",
            json!({
                "name": "GUI MCP E2E Plate",
                "output_path": proj_path.display().to_string(),
                "units": "mm",
                "machine": "generic",
                "material": "aluminum-6061-t6",
                "pure_2d": true,
                "stock_x": 100.0,
                "stock_y": 60.0,
                "stock_z": 6.0
            }),
        ),
        (
            11,
            "workholding_add",
            json!({ "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }),
        ),
        (
            12,
            "sketch_manage",
            json!({ "action": "create", "id": "sk_e2e", "name": "Plate", "cut_depth_mm": 6.0 }),
        ),
        (
            13,
            "sketch_manage",
            json!({
                "action": "add_rect",
                "sketch": "sk_e2e",
                "id": "e_pocket",
                "x": 50.0,
                "y": 30.0,
                "width": 36.0,
                "height": 20.0,
                "corner_radius": 4.0
            }),
        ),
        (
            14,
            "op_add",
            json!({
                "strategy": "pocket_2d",
                "id": "op_pocket",
                "name": "E2E Pocket",
                "tool": "T1",
                "preset": "auto",
                "top": "stock_top",
                "bottom": "stock_top-3",
                "stepdown": "1.5",
                "multiple_depths": true
            }),
        ),
        (
            15,
            "op_select",
            json!({ "op": "op_pocket", "sketches": ["sk_e2e/entity/e_pocket"] }),
        ),
    ] {
        let res = call(
            &mut app,
            id,
            "tools/call",
            json!({ "name": name, "arguments": args }),
        );
        assert_ne!(
            res["isError"],
            Value::Bool(true),
            "tool {name} failed: {res}"
        );
    }

    let val_res = call(
        &mut app,
        16,
        "tools/call",
        json!({ "name": "validate", "arguments": { "generate": true, "physics": true } }),
    );
    assert_ne!(val_res["isError"], Value::Bool(true));

    let gen_res = call(
        &mut app,
        17,
        "tools/call",
        json!({ "name": "generate", "arguments": {} }),
    );
    assert_ne!(
        gen_res["isError"],
        Value::Bool(true),
        "generate failed: {gen_res}"
    );

    let sim_res = call(
        &mut app,
        18,
        "tools/call",
        json!({ "name": "simulate", "arguments": { "engine": "heightmap", "backend": "cpu" } }),
    );
    assert_ne!(
        sim_res["isError"],
        Value::Bool(true),
        "simulate failed: {sim_res}"
    );
    let sim_json: Value =
        serde_json::from_str(sim_res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(sim_json["passed"], Value::Bool(true));
    assert_eq!(sim_json["setups"][0]["critical_error_count"], 0);

    let build_res = call(
        &mut app,
        19,
        "tools/call",
        json!({ "name": "build_gcode", "arguments": { "output_dir": out_dir.display().to_string() } }),
    );
    assert_ne!(
        build_res["isError"],
        Value::Bool(true),
        "build_gcode failed: {build_res}"
    );
    assert!(out_dir.join("build_summary.json").is_file());

    // 3. Live inspection (`gui_get_session_state` & `chipcutter://gui/state`), camera, visibility, focus
    let state_tool = call(
        &mut app,
        20,
        "tools/call",
        json!({ "name": "gui_get_session_state", "arguments": {} }),
    );
    let state_json: Value =
        serde_json::from_str(state_tool["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state_json["project_name"], "GUI MCP E2E Plate");

    let state_res = call(
        &mut app,
        21,
        "resources/read",
        json!({ "uri": URI_GUI_STATE }),
    );
    let state_res_json: Value =
        serde_json::from_str(state_res["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state_res_json["project_name"], "GUI MCP E2E Plate");

    let cam_res = call(
        &mut app,
        22,
        "tools/call",
        json!({ "name": "gui_set_camera", "arguments": { "view": "iso", "orthographic": true } }),
    );
    assert_ne!(cam_res["isError"], Value::Bool(true));
    assert!(app.camera_mut().projection.is_orthographic());

    let vis_res = call(
        &mut app,
        23,
        "tools/call",
        json!({ "name": "gui_set_visibility", "arguments": { "rapids": false, "grid": true } }),
    );
    assert_ne!(vis_res["isError"], Value::Bool(true));
    assert!(!app.highlight().show_rapids);
    assert!(app.highlight().show_grid);

    let focus_res = call(
        &mut app,
        24,
        "tools/call",
        json!({ "name": "gui_focus_item", "arguments": { "kind": "operation", "index": 0 } }),
    );
    assert_ne!(focus_res["isError"], Value::Bool(true));
    assert_eq!(
        app.inspector_focus(),
        InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0
        }
    );

    // 4. Real Vulkan Lavapipe `gui_capture_viewport` -> valid PNG header, exact 320x240, non-zero pixels
    let cap_res = call(
        &mut app,
        25,
        "tools/call",
        json!({ "name": "gui_capture_viewport", "arguments": { "width": 320, "height": 240 } }),
    );
    assert_ne!(
        cap_res["isError"],
        Value::Bool(true),
        "capture failed: {cap_res}"
    );
    let blocks = cap_res["content"].as_array().unwrap();
    assert_eq!(blocks[0]["type"], "image");
    assert_eq!(blocks[0]["mimeType"], "image/png");
    let png_bytes =
        chip_mcp::base64::decode(blocks[0]["data"].as_str().unwrap()).expect("valid base64");
    assert!(
        png_bytes.starts_with(PNG_SIGNATURE),
        "decoded viewport capture must begin with PNG signature"
    );
    let img = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
        .expect("decode PNG image");
    assert_eq!(img.width(), 320);
    assert_eq!(img.height(), 240);
    let rgba = img.to_rgba8();
    assert!(
        rgba.as_raw().iter().any(|&b| b != 0),
        "captured viewport image must not be all-zero"
    );

    // 5. Mutating tool + `gui_undo_redo` atomic Undo/Redo restoring exact prior ProjectDocument!
    let snapshot_before_edit = app.project().clone();
    let op_count_before = snapshot_before_edit.setups[0].operations.len();

    let add_second = call(
        &mut app,
        26,
        "tools/call",
        json!({
            "name": "op_add",
            "arguments": { "strategy": "contour_2d", "name": "Reversible Contour" }
        }),
    );
    assert_ne!(add_second["isError"], Value::Bool(true));
    assert_eq!(
        app.project().setups[0].operations.len(),
        op_count_before + 1
    );

    let undo_res = call(
        &mut app,
        27,
        "tools/call",
        json!({ "name": "gui_undo_redo", "arguments": { "action": "undo" } }),
    );
    let undo_json: Value =
        serde_json::from_str(undo_res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(undo_json["applied"], Value::Bool(true));
    assert_eq!(
        app.project(),
        &snapshot_before_edit,
        "atomic Undo must restore exact prior ProjectDocument"
    );

    let redo_res = call(
        &mut app,
        28,
        "tools/call",
        json!({ "name": "gui_undo_redo", "arguments": { "action": "redo" } }),
    );
    let redo_json: Value =
        serde_json::from_str(redo_res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(redo_json["applied"], Value::Bool(true));
    assert_eq!(
        app.project().setups[0].operations.len(),
        op_count_before + 1
    );

    app.stop_embedded_mcp_server();
}

fn extract_session_id_header(head: &str) -> Option<String> {
    head.lines().find_map(|line| {
        let (k, v) = line.split_once(':')?;
        if k.trim().eq_ignore_ascii_case("mcp-session-id") {
            Some(v.trim().to_string())
        } else {
            None
        }
    })
}

#[test]
fn gui_mcp_e2e_session_tracking_in_flight_no_deadlock_delete_and_idle_expiry() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let token = chip_mcp::generate_bearer_token();
    let addr = app
        .start_embedded_mcp_server_with_idle_ttl(
            &ctx,
            "127.0.0.1",
            0,
            Some(token.clone()),
            Duration::from_millis(180),
        )
        .expect("start authenticated loopback GUI MCP server with short idle TTL");
    let host = format!("127.0.0.1:{}", addr.port());
    let auth_header = format!("Bearer {token}");

    // 1. Initialize with hostile clientInfo -> captures per-client Mcp-Session-Id & sanitizes label.
    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "clientInfo": {
                "name": "  Live\x1b\r\n\u{202E}✓MachinistBot  ",
                "version": "4.2.1\t☑"
            }
        }
    })
    .to_string();
    let (st, head, _) = send_http(
        addr,
        "POST",
        "/mcp",
        &host,
        &[
            ("Content-Type", "application/json"),
            ("Authorization", auth_header.as_str()),
        ],
        &init_payload,
    );
    assert_eq!(st, 200);
    let sid = extract_session_id_header(&head).expect("initialize must mint Mcp-Session-Id");

    let tel1 = app.mcp_telemetry_snapshot();
    assert_eq!(tel1.sessions.active_count, 1);
    assert_eq!(tel1.sessions.sessions[0].client_name, "Live MachinistBot");
    assert_eq!(
        tel1.sessions.sessions[0].client_version.as_deref(),
        Some("4.2.1")
    );

    // 2. Launch a live `gui_get_session_state` tool call on a background thread.
    //    Wait until `in_flight_tool == Some("gui_get_session_state")` is visible to the UI thread
    //    BEFORE pumping `step_mcp_headless`, proving status bar polling & rendering NEVER deadlock
    //    while `McpServer::lock()` is held waiting on the UI thread!
    let done = Arc::new(AtomicBool::new(false));
    let done_w = Arc::clone(&done);
    let sid_call = sid.clone();
    let host_call = host.clone();
    let auth_call = auth_header.clone();
    let call_thread = std::thread::spawn(move || {
        let body = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "gui_get_session_state", "arguments": {} }
        })
        .to_string();
        let res = send_http(
            addr,
            "POST",
            "/mcp",
            &host_call,
            &[
                ("Content-Type", "application/json"),
                ("Authorization", auth_call.as_str()),
                ("Mcp-Session-Id", sid_call.as_str()),
            ],
            &body,
        );
        done_w.store(true, Ordering::Release);
        res
    });

    let wait_deadline = Instant::now() + Duration::from_secs(5);
    let mut saw_in_flight = false;
    while Instant::now() < wait_deadline {
        let snap = app.status_bar_snapshot();
        if let chip_gui::app::status_bar::StatusBarMcpPillState::ConnectedAgents {
            in_flight_tool: Some(ref tool),
            ..
        } = snap.mcp_state
            && tool == "gui_get_session_state"
        {
            saw_in_flight = true;
            assert!(snap.mcp_tooltip.contains("running gui_get_session_state"));
            assert!(!snap.mcp_tooltip.contains(&token));
            // Also render the status bar right while the tool call is blocked on the UI thread!
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    time: Some(0.2),
                    ..Default::default()
                },
                |ui| {
                    app.draw_bottom_status_bar(ui);
                    egui::CentralPanel::default().show(ui, |_ui| {});
                },
            );
            out.textures_delta.clear();
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(
        saw_in_flight,
        "UI thread must observe in_flight_tool without deadlocking before pumping MCP queue"
    );

    // Now pump the UI thread to complete the tool call cleanly.
    let pump_deadline = Instant::now() + Duration::from_secs(10);
    while !done.load(Ordering::Acquire) {
        assert!(Instant::now() < pump_deadline, "timed out pumping UI");
        app.step_mcp_headless(&ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    let (st_call, _, _) = call_thread.join().expect("tool call thread panicked");
    assert_eq!(st_call, 200);

    let tel_after = app.mcp_telemetry_snapshot();
    assert_eq!(tel_after.sessions.active_count, 1);
    assert!(tel_after.sessions.sessions[0].in_flight_tool.is_none());
    assert_eq!(tel_after.sessions.sessions[0].tool_call_count, 1);
    assert!(tel_after.sessions.sessions[0].request_count >= 2);

    // 3. Explicit DELETE /mcp removes the tracked session while keeping the server running.
    let (st_del, _, _) = send_http(
        addr,
        "DELETE",
        "/mcp",
        &host,
        &[
            ("Authorization", auth_header.as_str()),
            ("Mcp-Session-Id", sid.as_str()),
        ],
        "",
    );
    assert_eq!(st_del, 204);
    assert!(app.is_mcp_server_running());
    assert_eq!(app.mcp_telemetry_snapshot().sessions.active_count, 0);

    // 4. Reconnect and let idle TTL expire automatically while server keeps running.
    let (st_reinit, _, _) = send_http(
        addr,
        "POST",
        "/mcp",
        &host,
        &[
            ("Content-Type", "application/json"),
            ("Authorization", auth_header.as_str()),
        ],
        &init_payload,
    );
    assert_eq!(st_reinit, 200);
    assert_eq!(app.mcp_telemetry_snapshot().sessions.active_count, 1);

    std::thread::sleep(Duration::from_millis(260));
    assert!(app.is_mcp_server_running());
    assert_eq!(app.mcp_telemetry_snapshot().sessions.active_count, 0);

    app.stop_embedded_mcp_server();
}

#[test]
fn gui_mcp_e2e_status_bar_revives_expired_attaches_unknown_and_stateless_agents() {
    use chip_gui::app::status_bar::StatusBarMcpPillState;

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let addr = app
        .start_embedded_mcp_server_with_idle_ttl(
            &ctx,
            "127.0.0.1",
            0,
            None,
            Duration::from_millis(450),
        )
        .expect("start loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());
    let port = addr.port();

    assert_eq!(app.status_bar_snapshot().connected_agent_count, 0);
    assert!(app.status_bar_snapshot().mcp_state.is_listening());

    // 1. Initialize "Antigravity", wait for idle TTL expiry, then send tools/call with same Mcp-Session-Id.
    let init_payload = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": MCP_PROTOCOL_VERSION,
            "clientInfo": { "name": "Antigravity", "version": "2.1" }
        }
    })
    .to_string();
    let (st, head, _) = send_http(
        addr,
        "POST",
        "/mcp",
        &host,
        &[("Content-Type", "application/json")],
        &init_payload,
    );
    assert_eq!(st, 200);
    let sid = extract_session_id_header(&head).expect("initialize must return Mcp-Session-Id");
    assert_eq!(app.status_bar_snapshot().connected_agent_count, 1);

    let expire_deadline = Instant::now() + Duration::from_secs(3);
    while app.status_bar_snapshot().connected_agent_count > 0 {
        assert!(
            Instant::now() < expire_deadline,
            "timed out waiting for idle session TTL expiry"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let expired_snap = app.status_bar_snapshot();
    assert_eq!(expired_snap.connected_agent_count, 0);
    assert!(expired_snap.mcp_state.is_listening());

    let call_payload = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": { "name": "gui_get_session_state", "arguments": {} }
    })
    .to_string();

    let (st_rev, head_rev, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host.clone();
        let sid = sid.clone();
        let body = call_payload.clone();
        move || {
            send_http(
                addr,
                "POST",
                "/mcp",
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", sid.as_str()),
                ],
                &body,
            )
        }
    });
    assert_eq!(st_rev, 200);
    assert_eq!(
        extract_session_id_header(&head_rev).as_deref(),
        Some(sid.as_str())
    );

    let revived_snap = app.status_bar_snapshot();
    assert_eq!(revived_snap.connected_agent_count, 1);
    assert!(matches!(
        revived_snap.mcp_state,
        StatusBarMcpPillState::ConnectedAgents {
            active_agent_count: 1,
            ..
        }
    ));
    assert_eq!(
        revived_snap.mcp_pill_label,
        format!("MCP: Antigravity ({port})")
    );
    assert!(revived_snap.mcp_tooltip.contains("Antigravity 2.1"));

    // 2. Follow-up tools/call from the same lone client omitting Mcp-Session-Id refreshes without duplicating.
    let (st_omitted, head_omitted, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host.clone();
        let body = call_payload.clone();
        move || {
            send_http(
                addr,
                "POST",
                "/mcp",
                &host,
                &[("Content-Type", "application/json")],
                &body,
            )
        }
    });
    assert_eq!(st_omitted, 200);
    assert_eq!(
        extract_session_id_header(&head_omitted).as_deref(),
        Some(sid.as_str())
    );
    let tel_omitted = app.mcp_telemetry_snapshot();
    assert_eq!(tel_omitted.sessions.active_count, 1);
    assert_eq!(tel_omitted.sessions.sessions[0].client_name, "Antigravity");
    assert_eq!(tel_omitted.sessions.sessions[0].tool_call_count, 2);

    // 3. Explicit DELETE clears active session and remembered identity.
    let (st_del, _, _) = send_http(
        addr,
        "DELETE",
        "/mcp",
        &host,
        &[("Mcp-Session-Id", sid.as_str())],
        "",
    );
    assert_eq!(st_del, 204);
    assert_eq!(app.status_bar_snapshot().connected_agent_count, 0);

    // Restart with a long TTL (simulating app restart for steps 4–5 and avoiding timer races).
    let addr = app
        .start_embedded_mcp_server_with_idle_ttl(
            &ctx,
            "127.0.0.1",
            0,
            None,
            Duration::from_secs(60),
        )
        .expect("restart loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());
    let port = addr.port();

    // 4. Pre-restart / unrecognized Mcp-Session-Id attaches immediately and updates status bar.
    let (st_unk, head_unk, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host.clone();
        let body = call_payload.clone();
        move || {
            send_http(
                addr,
                "POST",
                "/mcp",
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Mcp-Session-Id", "pre-restart-agent-01"),
                    ("User-Agent", "Antigravity/2.1 (Linux)"),
                ],
                &body,
            )
        }
    });
    assert_eq!(st_unk, 200);
    assert_eq!(
        extract_session_id_header(&head_unk).as_deref(),
        Some("pre-restart-agent-01")
    );
    let unk_snap = app.status_bar_snapshot();
    assert_eq!(unk_snap.connected_agent_count, 1);
    assert!(unk_snap.mcp_state.is_connected());
    assert_eq!(
        unk_snap.mcp_pill_label,
        format!("MCP: Antigravity ({port})")
    );

    let (st_del2, _, _) = send_http(
        addr,
        "DELETE",
        "/mcp",
        &host,
        &[("Mcp-Session-Id", "pre-restart-agent-01")],
        "",
    );
    assert_eq!(st_del2, 204);
    assert_eq!(app.status_bar_snapshot().connected_agent_count, 0);

    // 5. Stateless ping without Mcp-Session-Id stays listening (0 agents), while stateless
    //    tools/call without Mcp-Session-Id attaches and transitions status bar to ConnectedAgents!
    let ping_payload = json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }).to_string();
    let (st_ping, _, _) = send_http(
        addr,
        "POST",
        "/mcp",
        &host,
        &[("Content-Type", "application/json")],
        &ping_payload,
    );
    assert_eq!(st_ping, 200);
    assert_eq!(app.status_bar_snapshot().connected_agent_count, 0);
    assert!(app.status_bar_snapshot().mcp_state.is_listening());

    let (st_sl, _, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host.clone();
        let body = call_payload.clone();
        move || {
            send_http(
                addr,
                "POST",
                "/mcp",
                &host,
                &[("Content-Type", "application/json")],
                &body,
            )
        }
    });
    assert_eq!(st_sl, 200);
    let sl_snap = app.status_bar_snapshot();
    assert_eq!(sl_snap.connected_agent_count, 1);
    assert!(sl_snap.mcp_state.is_connected());
    assert_eq!(sl_snap.mcp_pill_label, format!("MCP: MCP Agent ({port})"));

    app.stop_embedded_mcp_server();
}

#[test]
fn gui_mcp_open_gcode_backplot_and_gui_state_fields_without_mutating_project() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let initial_project_name = app.project().project_name.clone();
    let initial_dirty = app.is_project_dirty();

    let cfg = HttpServerConfig::loopback(0);
    let addr = app.start_embedded_mcp_server(&ctx, cfg).unwrap();
    let host = format!("127.0.0.1:{}", addr.port());

    let call = |app: &mut ChipCutterApp, id: u64, method: &str, params: Value| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        })
        .to_string();
        let host_c = host.clone();
        let (st, _, raw) = run_with_ui_pump(app, &ctx, move || {
            send_http(
                addr,
                "POST",
                "/mcp",
                &host_c,
                &[("Content-Type", "application/json")],
                &req,
            )
        });
        assert_eq!(st, 200, "HTTP error: {raw}");
        let body: Value = serde_json::from_str(&raw).unwrap();
        assert!(body["error"].is_null(), "RPC error: {body}");
        body["result"].clone()
    };

    let crash_gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2 F300
G1 X20 Y0 F800
G0 X30 Y10 Z-4
G0 Z15
M5
M30
";

    let res = call(
        &mut app,
        10,
        "tools/call",
        json!({
            "name": "gui_open_gcode_backplot",
            "arguments": {
                "gcode_text": crash_gcode,
                "tools": [{ "tool_number": 1, "diameter_mm": 6.0 }],
                "engine": "tri-dexel",
                "backend": "cpu",
                "wait_for_completion": true
            }
        }),
    );
    assert_ne!(
        res["isError"],
        Value::Bool(true),
        "backplot tool errored: {res}"
    );
    let bp_payload: Value =
        serde_json::from_str(res["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(bp_payload["passed"], Value::Bool(false));
    assert!(
        bp_payload["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["kind"] == json!("rapid_into_stock") && d["source_line"] == json!(7))
    );

    // Check `chipcutter://gui/state` exposes backplot state fields cleanly
    let state_res = call(
        &mut app,
        11,
        "resources/read",
        json!({ "uri": chip_gui::app::URI_GUI_STATE }),
    );
    let state: Value =
        serde_json::from_str(state_res["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state["workspace_mode"], json!("gcode_backplot"));
    assert_eq!(state["backplot_file"], json!("<inline>"));
    assert_eq!(state["backplot_passed"], json!(false));
    assert!(state["active_gcode_line"].is_u64());

    // Confirm active CAM project was completely untouched
    assert_eq!(app.project().project_name, initial_project_name);
    assert_eq!(app.is_project_dirty(), initial_dirty);

    app.stop_embedded_mcp_server();
}
