//! End-to-end integration tests for the Embedded Desktop GUI MCP Server (`M139`).
//!
//! Exercises real Streamable HTTP/1.1 requests over loopback and `0.0.0.0` against
//! `ChipCutterApp::new_headless`, verifying:
//! - Stopped-by-default startup (even with legacy `mcp_enabled = true` in `prefs.toml`) and `--mcp-*` CLI launch validation
//! - Mandatory bearer token guard for non-loopback binds (`0.0.0.0`)
//! - Constant-time bearer auth (`401`), DNS-rebinding `Host` (`403`), cross-origin `Origin` (`403`)
//! - Configurable port & `AddrInUse` diagnostics
//! - Full MCP tool/resource/prompt catalog (`48 + 7 = 55` tools, `7 + 1 = 8` static resources, `2` templates, `4` prompts)
//! - Atomic Undo/Redo on live document mutations (`op_add`, `setup_set_wcs`, `gui_undo_redo`)
//! - Live camera (`gui_set_camera`), visibility (`gui_set_visibility`), and focus (`gui_focus_item`)
//! - Non-blocking `generate` via `JobDispatcher`
//! - Offscreen Vulkan/wgpu PNG rendering via `gui_capture_viewport`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cam::WorkOffsetSlot;
use chip_gui::{
    app::{
        ChipCutterApp, GuiMcpStatus, URI_GUI_STATE, format_mcp_client_config_json,
        parse_mcp_launch_override,
    },
    panels::InspectorFocus,
    prefs::UserPreferences,
};
use chip_mcp::HttpServerConfig;
use serde_json::{Value, json};

struct RawHttpResponse {
    status_code: u16,
    body: String,
}

fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> RawHttpResponse {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to embedded GUI MCP HTTP server");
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

    let (head, resp_body) = raw
        .split_once("\r\n\r\n")
        .expect("valid HTTP response with CRLFCRLF");
    let status_line = head.lines().next().expect("HTTP status line");
    let status_code = status_line
        .split_whitespace()
        .nth(1)
        .expect("HTTP status code")
        .parse::<u16>()
        .expect("numeric status code");

    RawHttpResponse {
        status_code,
        body: resp_body.to_string(),
    }
}

/// Runs an HTTP client closure on a worker thread while pumping `app.step_mcp_headless(&ctx)`
/// on the main thread (mirroring the real `eframe::App::ui()` event loop).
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
            "timed out pumping UI thread for embedded GUI MCP request"
        );
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);
    handle.join().expect("MCP HTTP client thread panicked")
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
    let header_refs: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let resp = send_http(addr, "POST", "/mcp", host_header, &header_refs, &body);
    let parsed: Value = serde_json::from_str(&resp.body).unwrap_or_else(|e| {
        panic!(
            "expected JSON body (status {}): {e}; raw: {}",
            resp.status_code, resp.body
        )
    });
    (resp.status_code, parsed)
}

#[test]
fn embedded_gui_mcp_stopped_by_default_legacy_prefs_and_cli_override_validation() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(
        !app.is_mcp_server_running(),
        "embedded MCP server must start stopped by default on launch"
    );
    assert_eq!(app.mcp_bound_addr(), None);
    assert_eq!(app.mcp_telemetry_snapshot().status, GuiMcpStatus::Stopped);
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);

    // Even if a legacy prefs.toml on disk contained `mcp_enabled = true`, deserializing it must
    // succeed cleanly without error, preserve host/port/token, and NEVER auto-start MCP on launch.
    let legacy_toml = r#"
        schema_version = 1
        theme = "dark"
        mcp_enabled = true
        mcp_bind_host = "127.0.0.1"
        mcp_port = 0
        mcp_auth_token = "legacy-test-token-123"
    "#;
    let legacy_prefs = UserPreferences::from_toml_str(legacy_toml)
        .expect("legacy prefs.toml with mcp_enabled = true must deserialize cleanly");
    assert_eq!(legacy_prefs.mcp_bind_host, "127.0.0.1");
    assert_eq!(legacy_prefs.mcp_port, 0);
    assert_eq!(
        legacy_prefs.mcp_auth_token.as_deref(),
        Some("legacy-test-token-123")
    );
    app.configure_mcp_prefs_headless(
        legacy_prefs.mcp_bind_host.clone(),
        legacy_prefs.mcp_port,
        legacy_prefs.mcp_auth_token.clone(),
    );
    assert!(
        !app.is_mcp_server_running(),
        "configuring prefs parsed from legacy mcp_enabled = true must keep MCP stopped until explicitly started"
    );

    // Explicit Start -> Running with active_config populated -> Explicit Stop -> Stopped.
    let bound = app
        .start_mcp_server_from_prefs(&ctx)
        .expect("explicit start_mcp_server_from_prefs must succeed");
    assert!(app.is_mcp_server_running());
    assert_eq!(app.mcp_bound_addr(), Some(bound));
    assert_eq!(
        app.mcp_telemetry_snapshot().active_config,
        Some(app.mcp_http_config_from_prefs())
    );
    app.stop_embedded_mcp_server();
    assert!(!app.is_mcp_server_running());
    assert_eq!(app.mcp_telemetry_snapshot().status, GuiMcpStatus::Stopped);
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);

    // No CLI flags -> stopped by default
    assert_eq!(parse_mcp_launch_override(None, None, None, None), Ok(None));

    // Non-loopback host without bearer token MUST be rejected
    let err = parse_mcp_launch_override(Some("0.0.0.0".to_string()), Some(7843), None, None)
        .expect_err("0.0.0.0 without token must fail validation");
    assert!(
        err.to_lowercase().contains("bearer token"),
        "expected clear bearer token error, got: {err}"
    );

    // Non-loopback host WITH bearer token succeeds
    let net_ov = parse_mcp_launch_override(
        Some("0.0.0.0".to_string()),
        Some(7890),
        Some("secret-tok-123".to_string()),
        None,
    )
    .expect("0.0.0.0 with bearer token must succeed")
    .expect("override should be Some");
    assert_eq!(net_ov.host, "0.0.0.0");
    assert_eq!(net_ov.port, 7890);
    assert_eq!(net_ov.auth_token.as_deref(), Some("secret-tok-123"));

    // Loopback port-only override succeeds with default 127.0.0.1 and no token
    let local_ov = parse_mcp_launch_override(None, Some(7891), None, None)
        .expect("loopback port override must succeed")
        .expect("override should be Some");
    assert_eq!(local_ov.host, "127.0.0.1");
    assert_eq!(local_ov.port, 7891);
    assert_eq!(local_ov.auth_token, None);

    // Client config JSON helper formats valid JSON with and without Authorization header
    let json_no_tok: Value =
        serde_json::from_str(&format_mcp_client_config_json("127.0.0.1", 7843, None)).unwrap();
    assert_eq!(
        json_no_tok["mcpServers"]["chipcutter-gui"]["url"],
        "http://127.0.0.1:7843/mcp"
    );
    assert!(json_no_tok["mcpServers"]["chipcutter-gui"]["headers"].is_null());

    let json_with_tok: Value = serde_json::from_str(&format_mcp_client_config_json(
        "0.0.0.0",
        7843,
        Some("abc123"),
    ))
    .unwrap();
    assert_eq!(
        json_with_tok["mcpServers"]["chipcutter-gui"]["headers"]["Authorization"],
        "Bearer abc123"
    );
}

#[test]
fn embedded_gui_mcp_security_network_auth_origin_and_port_in_use() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    // 1. Non-loopback bind without bearer token is strictly refused before TcpListener::bind.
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
    assert!(matches!(
        app.mcp_telemetry_snapshot().status,
        GuiMcpStatus::Error(_)
    ));

    // 2. Non-loopback bind WITH bearer token succeeds and enforces 401/403/200 strictly.
    let token = "m139-network-secret-token-9876543210".to_string();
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
    let host_net = format!("127.0.0.1:{}", bound_net.port());
    assert!(matches!(
        app.mcp_telemetry_snapshot().status,
        GuiMcpStatus::Running {
            requires_bearer_auth: true,
            is_network_bind: true,
            ..
        }
    ));

    let init_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "protocolVersion": "2025-03-26" }
    });

    // Missing token -> 401 Unauthorized
    let (status_missing, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let req = init_req.clone();
        move || post_mcp_json(connect_net, &host, None, &req)
    });
    assert_eq!(status_missing, 401);

    // Wrong token -> 401 Unauthorized
    let (status_wrong, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let req = init_req.clone();
        move || post_mcp_json(connect_net, &host, Some("wrong-token"), &req)
    });
    assert_eq!(status_wrong, 401);

    // Cross-origin Origin header -> 403 Forbidden (even with valid bearer token!)
    let cross_origin_resp = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let tok = token.clone();
        let body = init_req.to_string();
        move || {
            let auth = format!("Bearer {tok}");
            send_http(
                connect_net,
                "POST",
                "/mcp",
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Origin", "http://evil.example"),
                    ("Authorization", auth.as_str()),
                ],
                &body,
            )
        }
    });
    assert_eq!(cross_origin_resp.status_code, 403);

    // Valid Bearer token -> 200 OK
    let (status_ok, init_body) = run_with_ui_pump(&mut app, &ctx, {
        let host = host_net.clone();
        let tok = token.clone();
        let req = init_req.clone();
        move || post_mcp_json(connect_net, &host, Some(&tok), &req)
    });
    assert_eq!(status_ok, 200);
    assert_eq!(
        init_body["result"]["serverInfo"]["name"],
        "chipcutter-gui-mcp"
    );

    // 3. Port-in-use (AddrInUse) surfaces clear error status.
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();
    let port_err = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(occupied_port))
        .expect_err("binding occupied port must fail");
    assert!(
        port_err.to_lowercase().contains("already in use"),
        "expected AddrInUse diagnostic, got: {port_err}"
    );
    assert!(matches!(
        app.mcp_telemetry_snapshot().status,
        GuiMcpStatus::Error(ref msg) if msg.to_lowercase().contains("already in use")
    ));
    drop(occupied);

    // 4. Loopback without token accepts local requests and blocks bad Host/Origin.
    let bound_local = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("loopback bind should succeed");
    let local_host = format!("127.0.0.1:{}", bound_local.port());

    let bad_host = run_with_ui_pump(&mut app, &ctx, {
        let body = init_req.to_string();
        move || {
            send_http(
                bound_local,
                "POST",
                "/mcp",
                "evil.rebind.test:7843",
                &[("Content-Type", "application/json")],
                &body,
            )
        }
    });
    assert_eq!(bad_host.status_code, 403);

    let bad_origin = run_with_ui_pump(&mut app, &ctx, {
        let host = local_host.clone();
        let body = init_req.to_string();
        move || {
            send_http(
                bound_local,
                "POST",
                "/mcp",
                &host,
                &[
                    ("Content-Type", "application/json"),
                    ("Origin", "http://localhost.evil.com"),
                ],
                &body,
            )
        }
    });
    assert_eq!(bad_origin.status_code, 403);

    let (local_ok, _) = run_with_ui_pump(&mut app, &ctx, {
        let host = local_host.clone();
        move || post_mcp_json(bound_local, &host, None, &init_req)
    });
    assert_eq!(local_ok, 200);

    app.stop_embedded_mcp_server();
    assert!(!app.is_mcp_server_running());
}

#[test]
fn embedded_gui_mcp_live_roundtrip_tools_undo_camera_visibility_and_focus() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let addr = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("start loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());

    let call = |app: &mut ChipCutterApp, id: i64, method: &str, params: Value| {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let h = host.clone();
        let (status, body) =
            run_with_ui_pump(app, &ctx, move || post_mcp_json(addr, &h, None, &req));
        assert_eq!(
            status, 200,
            "method {method} returned HTTP {status}: {body}"
        );
        assert!(
            body["error"].is_null(),
            "method {method} returned JSON-RPC error: {body}"
        );
        body["result"].clone()
    };

    // 1. Initialize & verify catalog counts (49 core + 9 GUI = 58 tools; 7 + 1 = 8 resources; 2 templates; 4 prompts)
    let init = call(
        &mut app,
        1,
        "initialize",
        json!({ "protocolVersion": "2025-03-26" }),
    );
    assert_eq!(init["protocolVersion"], "2025-03-26");
    assert_eq!(init["serverInfo"]["name"], "chipcutter-gui-mcp");

    let tools_list = call(&mut app, 2, "tools/list", json!({}));
    let tools = tools_list["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 65, "expected 56 core + 9 GUI = 65 tools");
    for expected_gui_tool in [
        "gui_get_session_state",
        "gui_set_camera",
        "gui_set_visibility",
        "gui_focus_item",
        "gui_select_model",
        "gui_focus_setup_part",
        "gui_capture_viewport",
        "gui_undo_redo",
        "gui_open_gcode_backplot",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == expected_gui_tool),
            "missing GUI tool '{expected_gui_tool}'"
        );
    }

    let resources_list = call(&mut app, 3, "resources/list", json!({}));
    let resources = resources_list["resources"].as_array().unwrap();
    assert_eq!(
        resources.len(),
        8,
        "expected 7 core + 1 GUI = 8 static resources"
    );
    assert!(resources.iter().any(|r| r["uri"] == URI_GUI_STATE));

    let templates_list = call(&mut app, 4, "resources/templates/list", json!({}));
    assert_eq!(
        templates_list["resourceTemplates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    let prompts_list = call(&mut app, 5, "prompts/list", json!({}));
    assert_eq!(prompts_list["prompts"].as_array().unwrap().len(), 4);

    // 2. Inspect session state via both tool and chipcutter://gui/state resource
    let state_tool = call(
        &mut app,
        6,
        "tools/call",
        json!({ "name": "gui_get_session_state", "arguments": {} }),
    );
    assert_ne!(state_tool["isError"], true);
    let state_json: Value =
        serde_json::from_str(state_tool["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(state_json["is_dirty"], false);
    assert_eq!(state_json["history"]["undo_len"], 0);

    let gui_res = call(
        &mut app,
        7,
        "resources/read",
        json!({ "uri": URI_GUI_STATE }),
    );
    let gui_res_json: Value =
        serde_json::from_str(gui_res["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(gui_res_json["project_name"], state_json["project_name"]);

    // 3. Mutate live project via core CAM tools -> atomic Undo snapshots -> gui_undo_redo restores exact prior state!
    let prior_project = app.project().clone();
    assert_eq!(app.project().setups[0].operations.len(), 0);
    assert_eq!(app.project().setups[0].wcs_slot, WorkOffsetSlot::G54);

    let add_op_res = call(
        &mut app,
        8,
        "tools/call",
        json!({
            "name": "op_add",
            "arguments": {
                "strategy": "contour_2d",
                "name": "MCP Outer Contour"
            }
        }),
    );
    assert_ne!(add_op_res["isError"], true, "op_add failed: {add_op_res}");
    assert_eq!(app.project().setups[0].operations.len(), 1);
    assert_eq!(
        app.project().setups[0].operations[0].name,
        "MCP Outer Contour"
    );
    assert!(app.has_unsaved_changes());

    let wcs_res = call(
        &mut app,
        9,
        "tools/call",
        json!({
            "name": "setup_set_wcs",
            "arguments": {
                "setup": "0",
                "wcs_slot": "g55"
            }
        }),
    );
    assert_ne!(wcs_res["isError"], true, "setup_set_wcs failed: {wcs_res}");
    assert_eq!(app.project().setups[0].wcs_slot, WorkOffsetSlot::G55);

    // Undo #1 restores G54 while keeping the added operation
    let undo1 = call(
        &mut app,
        10,
        "tools/call",
        json!({ "name": "gui_undo_redo", "arguments": { "action": "undo" } }),
    );
    let undo1_json: Value =
        serde_json::from_str(undo1["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(undo1_json["applied"], true);
    assert_eq!(undo1_json["undo_len"], 1);
    assert_eq!(undo1_json["redo_len"], 1);
    assert_eq!(app.project().setups[0].wcs_slot, WorkOffsetSlot::G54);
    assert_eq!(app.project().setups[0].operations.len(), 1);

    // Undo #2 restores the exact prior ProjectDocument!
    let undo2 = call(
        &mut app,
        11,
        "tools/call",
        json!({ "name": "gui_undo_redo", "arguments": { "action": "undo" } }),
    );
    let undo2_json: Value =
        serde_json::from_str(undo2["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(undo2_json["applied"], true);
    assert_eq!(undo2_json["undo_len"], 0);
    assert_eq!(undo2_json["redo_len"], 2);
    assert_eq!(app.project(), &prior_project);
    assert!(!app.has_unsaved_changes());

    // Redo restores the added operation
    let redo1 = call(
        &mut app,
        12,
        "tools/call",
        json!({ "name": "gui_undo_redo", "arguments": { "action": "redo" } }),
    );
    let redo1_json: Value =
        serde_json::from_str(redo1["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(redo1_json["applied"], true);
    assert_eq!(app.project().setups[0].operations.len(), 1);

    // 4. Camera controls (`gui_set_camera`)
    let cam_res = call(
        &mut app,
        13,
        "tools/call",
        json!({
            "name": "gui_set_camera",
            "arguments": {
                "target_mm": [12.0, 24.0, 5.0],
                "eye_mm": [12.0, -76.0, 55.0],
                "orthographic": false
            }
        }),
    );
    assert_ne!(cam_res["isError"], true);
    assert!(!app.camera_mut().projection.is_orthographic());
    assert!((app.camera_mut().target_mm.x - 12.0).abs() < 1e-6);
    assert!((app.camera_mut().target_mm.y - 24.0).abs() < 1e-6);
    assert!((app.camera_mut().target_mm.z - 5.0).abs() < 1e-6);

    let cam_top = call(
        &mut app,
        14,
        "tools/call",
        json!({ "name": "gui_set_camera", "arguments": { "view": "top", "orthographic": true } }),
    );
    assert_ne!(cam_top["isError"], true);
    assert!(app.camera_mut().projection.is_orthographic());
    assert!(app.camera_mut().pitch_rad > 1.5);

    // 5. Selective visibility controls (`gui_set_visibility`)
    let vis_res = call(
        &mut app,
        15,
        "tools/call",
        json!({
            "name": "gui_set_visibility",
            "arguments": {
                "rapids": false,
                "fixtures": false,
                "ghost": true,
                "heatmap": true,
                "grid": false
            }
        }),
    );
    assert_ne!(vis_res["isError"], true);
    assert!(app.highlight().show_toolpaths); // untouched
    assert!(app.highlight().show_stock); // untouched
    assert!(!app.highlight().show_rapids);
    assert!(!app.highlight().show_fixtures);
    assert!(app.highlight().ghost_part);
    assert!(!app.highlight().show_grid);
    assert!(app.sim_panel_mut().show_error_heatmap);

    // 5b. Stock surface cutting-speed & finish-estimate heatmap visibility toggles + mutual exclusion
    let vis_speed = call(
        &mut app,
        151,
        "tools/call",
        json!({
            "name": "gui_set_visibility",
            "arguments": {
                "cutting_speed_heatmap": true
            }
        }),
    );
    assert_ne!(vis_speed["isError"], true);
    let vis_speed_json: Value =
        serde_json::from_str(vis_speed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vis_speed_json["visibility"]["cutting_speed_heatmap"], true);
    assert_eq!(vis_speed_json["visibility"]["sim_heatmap"], false);
    assert_eq!(vis_speed_json["visibility"]["finish_heatmap"], false);
    assert!(!app.sim_panel_mut().show_error_heatmap);
    assert_eq!(
        app.sim_stock_display_mode(),
        chip_gui::panels::simulation::SimStockDisplayMode::CuttingSpeedHeatmap
    );

    let state_speed = call(
        &mut app,
        152,
        "tools/call",
        json!({ "name": "gui_get_session_state", "arguments": {} }),
    );
    let state_speed_json: Value =
        serde_json::from_str(state_speed["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        state_speed_json["visibility"]["cutting_speed_heatmap"],
        true
    );
    assert_eq!(state_speed_json["visibility"]["finish_heatmap"], false);
    assert_eq!(state_speed_json["visibility"]["sim_heatmap"], false);
    assert_eq!(
        state_speed_json["sim"]["stock_display_mode"],
        "cutting_speed_heatmap"
    );

    let vis_finish = call(
        &mut app,
        153,
        "tools/call",
        json!({
            "name": "gui_set_visibility",
            "arguments": {
                "finish_heatmap": true
            }
        }),
    );
    assert_ne!(vis_finish["isError"], true);
    let vis_finish_json: Value =
        serde_json::from_str(vis_finish["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vis_finish_json["visibility"]["finish_heatmap"], true);
    assert_eq!(
        vis_finish_json["visibility"]["cutting_speed_heatmap"],
        false
    );
    assert_eq!(vis_finish_json["visibility"]["sim_heatmap"], false);
    assert_eq!(
        app.sim_stock_display_mode(),
        chip_gui::panels::simulation::SimStockDisplayMode::FinishEstimateHeatmap
    );

    // Clearing finish_heatmap restores non-heatmap stock display cleanly
    let vis_clear = call(
        &mut app,
        154,
        "tools/call",
        json!({
            "name": "gui_set_visibility",
            "arguments": {
                "finish_heatmap": false
            }
        }),
    );
    assert_ne!(vis_clear["isError"], true);
    let vis_clear_json: Value =
        serde_json::from_str(vis_clear["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(vis_clear_json["visibility"]["finish_heatmap"], false);
    assert_eq!(vis_clear_json["visibility"]["cutting_speed_heatmap"], false);
    assert_eq!(vis_clear_json["visibility"]["sim_heatmap"], false);
    assert!(!app.sim_stock_display_mode().is_heatmap());

    // 6. Focus controls (`gui_focus_item`)
    let focus_op = call(
        &mut app,
        16,
        "tools/call",
        json!({
            "name": "gui_focus_item",
            "arguments": {
                "kind": "operation",
                "index": 0,
                "tab": "heights"
            }
        }),
    );
    assert_ne!(focus_op["isError"], true);
    assert_eq!(
        app.inspector_focus(),
        InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0
        }
    );

    let focus_proj = call(
        &mut app,
        17,
        "tools/call",
        json!({ "name": "gui_focus_item", "arguments": { "kind": "project" } }),
    );
    assert_ne!(focus_proj["isError"], true);
    assert_eq!(app.inspector_focus(), InspectorFocus::Project);

    // 7. Telemetry tracked recent tool calls cleanly
    let snap = app.mcp_telemetry_snapshot();
    assert!(snap.total_calls >= 10);
    assert!(!snap.recent_calls.is_empty());
}

#[test]
fn embedded_gui_mcp_capture_viewport_png_and_nonblocking_generate() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    // Load a pure-2D parametric sketch project (fast, zero STEP I/O) with ready-to-generate operations.
    let tools = chip_tools::default_starter_tool_library().tools;
    let demo_proj = chip_demos::build_pure2d_router_panel_demo_project(None, &tools);
    app.install_headless_scene(
        demo_proj,
        Arc::new(chip_cad::CadDocument::empty()),
        0,
        chip_project::ToolpathCache::new(128),
        0,
    );

    let addr = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("start loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());

    // 1. Non-blocking `generate` dispatched via GUI JobDispatcher completes cleanly
    let gen_req = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": "generate", "arguments": {} }
    });
    let (gen_status, gen_resp) = run_with_ui_pump(&mut app, &ctx, {
        let h = host.clone();
        move || post_mcp_json(addr, &h, None, &gen_req)
    });
    assert_eq!(gen_status, 200);
    assert_ne!(
        gen_resp["result"]["isError"], true,
        "generate failed: {gen_resp}"
    );
    let gen_json: Value =
        serde_json::from_str(gen_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(gen_json["passed"], true);
    assert!(
        gen_json["generated_count"].as_u64().unwrap() >= 1,
        "expected >= 1 generated toolpath, got: {gen_json}"
    );

    // 2. Non-blocking `simulate` dispatched via GUI SimulationPanelState completes cleanly
    let sim_req = json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "simulate",
            "arguments": { "engine": "heightmap", "resolution": "standard", "backend": "cpu" }
        }
    });
    let (sim_status, sim_resp) = run_with_ui_pump(&mut app, &ctx, {
        let h = host.clone();
        move || post_mcp_json(addr, &h, None, &sim_req)
    });
    assert_eq!(sim_status, 200);
    assert_ne!(
        sim_resp["result"]["isError"], true,
        "simulate failed: {sim_resp}"
    );
    let sim_json: Value =
        serde_json::from_str(sim_resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(sim_json["passed"], true);
    assert!(sim_json["setups"].as_array().unwrap().len() == 1);

    // 3. Live 3D viewport capture (`gui_capture_viewport`) returns valid base64 PNG pixels
    let cap_req = json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "tools/call",
        "params": {
            "name": "gui_capture_viewport",
            "arguments": { "width": 320, "height": 240 }
        }
    });
    let (cap_status, cap_resp) = run_with_ui_pump(&mut app, &ctx, {
        let h = host.clone();
        move || post_mcp_json(addr, &h, None, &cap_req)
    });
    assert_eq!(cap_status, 200);
    assert_ne!(
        cap_resp["result"]["isError"], true,
        "capture failed: {cap_resp}"
    );

    let content = cap_resp["result"]["content"].as_array().unwrap();
    assert!(content.len() >= 2, "expected image + metadata text blocks");
    assert_eq!(content[0]["type"], "image");
    assert_eq!(content[0]["mimeType"], "image/png");
    let b64 = content[0]["data"].as_str().unwrap();
    let png_bytes = chip_mcp::base64::decode(b64).expect("valid base64 PNG");
    let decoded = image::load_from_memory_with_format(&png_bytes, image::ImageFormat::Png)
        .expect("valid PNG bytes from gui_capture_viewport");
    assert_eq!(decoded.width(), 320);
    assert_eq!(decoded.height(), 240);
    let rgba = decoded.to_rgba8();
    assert_eq!(rgba.as_raw().len(), 320 * 240 * 4);
}

#[test]
fn embedded_gui_mcp_generate_and_simulate_canonical_dtos_and_strict_enum_parsing() {
    use chip_project::reports::{ClExportBundle, GenerateReportJson, ProjectSimReportJson};

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let tools = chip_tools::default_starter_tool_library().tools;
    let demo_proj = chip_demos::build_pure2d_router_panel_demo_project(None, &tools);
    app.install_headless_scene(
        demo_proj,
        Arc::new(chip_cad::CadDocument::empty()),
        0,
        chip_project::ToolpathCache::new(128),
        0,
    );

    let addr = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("start loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());

    let tmp_dir =
        chip_project::create_private_temp_extract_dir("chipcutter_p60_m3c_gui_mcp").unwrap();
    let cl_path = tmp_dir.join("bundle.cl.json");

    // 1. Canonical `generate` DTO + `ClExportBundle`
    let gen_req = json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "tools/call",
        "params": {
            "name": "generate",
            "arguments": { "emit_cl_path": cl_path.display().to_string() }
        }
    });
    let (gen_status, gen_resp) = run_with_ui_pump(&mut app, &ctx, {
        let h = host.clone();
        move || post_mcp_json(addr, &h, None, &gen_req)
    });
    assert_eq!(gen_status, 200);
    assert_ne!(
        gen_resp["result"]["isError"], true,
        "generate failed: {gen_resp}"
    );
    let gen_report: GenerateReportJson =
        serde_json::from_str(gen_resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("generate response must deserialize into canonical GenerateReportJson");
    assert!(gen_report.passed);
    assert!(gen_report.generated_count >= 1);
    assert!(!gen_report.setup_summaries.is_empty());
    assert!(!gen_report.executed_op_ids.is_empty());
    assert!(gen_report.emitted_cl_path.is_some());

    let cl_raw = std::fs::read_to_string(&cl_path).expect("read emitted CL bundle");
    let cl_bundle: ClExportBundle =
        serde_json::from_str(&cl_raw).expect("CL bundle must deserialize into ClExportBundle");
    assert_eq!(
        cl_bundle.schema_version,
        ClExportBundle::CURRENT_SCHEMA_VERSION
    );
    assert!(!cl_bundle.setups.is_empty());
    assert!(!cl_bundle.operations.is_empty());
    for (k, op) in &cl_bundle.operations {
        assert_eq!(k, &ClExportBundle::op_key(&op.setup_id, &op.op_id));
        assert!(!op.setup_name.is_empty());
        assert!(!op.op_name.is_empty());
        assert!(!op.op_kind.is_empty());
    }

    // 2. Invalid `engine`, `resolution`, and `backend` strings are cleanly rejected (no silent fallback)
    for (idx, bad_args) in [
        json!({ "engine": "bogus_engine" }),
        json!({ "resolution": "mega_ultra" }),
        json!({ "backend": "quantum" }),
    ]
    .into_iter()
    .enumerate()
    {
        let bad_req = json!({
            "jsonrpc": "2.0",
            "id": 20 + idx,
            "method": "tools/call",
            "params": { "name": "simulate", "arguments": bad_args }
        });
        let (st, resp) = run_with_ui_pump(&mut app, &ctx, {
            let h = host.clone();
            move || post_mcp_json(addr, &h, None, &bad_req)
        });
        assert_eq!(st, 200);
        assert_eq!(
            resp["result"]["isError"], true,
            "expected invalid enum error for {bad_args}, got: {resp}"
        );
    }

    // 3. Single-setup `simulate` (`all_setups=false`) with `from_cl_bundle`, `surface_finish`,
    //    `smooth_preview`, `probe_rays`, and `tolerance_mm` emits canonical `ProjectSimReportJson`
    let sim_req = json!({
        "jsonrpc": "2.0",
        "id": 30,
        "method": "tools/call",
        "params": {
            "name": "simulate",
            "arguments": {
                "engine": "heightmap",
                "resolution": "standard",
                "backend": "cpu",
                "from_cl_bundle": cl_path.display().to_string(),
                "surface_finish": true,
                "smooth_preview": true,
                "tolerance_mm": 0.1,
                "probe_rays": [{ "origin": [0.0, 0.0, 50.0], "dir": [0.0, 0.0, -1.0] }]
            }
        }
    });
    let (sim_status, sim_resp) = run_with_ui_pump(&mut app, &ctx, {
        let h = host.clone();
        move || post_mcp_json(addr, &h, None, &sim_req)
    });
    assert_eq!(sim_status, 200);
    assert_ne!(
        sim_resp["result"]["isError"], true,
        "simulate failed: {sim_resp}"
    );
    let sim_report: ProjectSimReportJson =
        serde_json::from_str(sim_resp["result"]["content"][0]["text"].as_str().unwrap())
            .expect("simulate response must deserialize into canonical ProjectSimReportJson");
    assert!(sim_report.passed);
    assert_eq!(sim_report.setups.len(), 1);
    let s0 = &sim_report.setups[0];
    assert_eq!(s0.stock_kind, "heightfield");
    assert!(!s0.total_time_hms.is_empty());
    assert!(s0.surface_finish_report.is_some());
    assert!(s0.smooth_preview.is_some());
    assert_eq!(s0.ray_probes.len(), 1);

    let _ = std::fs::remove_dir_all(&tmp_dir);
    app.stop_embedded_mcp_server();
}

#[test]
fn embedded_gui_mcp_non_mutating_mixed_tools_do_not_dirty_tab_or_push_undo() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let tools = chip_tools::default_starter_tool_library().tools;
    let demo_proj = chip_demos::build_pure2d_router_panel_demo_project(None, &tools);
    app.install_headless_scene(
        demo_proj,
        Arc::new(chip_cad::CadDocument::empty()),
        0,
        chip_project::ToolpathCache::new(128),
        0,
    );

    let addr = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("start loopback GUI MCP server");
    let host = format!("127.0.0.1:{}", addr.port());

    let query_state = |app: &mut ChipCutterApp, id: i64| -> Value {
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "tools/call",
            "params": { "name": "gui_get_session_state", "arguments": {} }
        });
        let (st, resp) = run_with_ui_pump(app, &ctx, {
            let h = host.clone();
            move || post_mcp_json(addr, &h, None, &req)
        });
        assert_eq!(st, 200);
        assert_ne!(resp["result"]["isError"], true);
        serde_json::from_str(resp["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };

    let before = query_state(&mut app, 1);
    assert_eq!(before["is_dirty"], false);
    assert_eq!(before["history"]["undo_len"], 0);

    for (idx, (tool, args)) in [
        ("project_models", json!({ "action": "list" })),
        (
            "project_swap_machine",
            json!({ "machine": "carvera", "dry_run": true }),
        ),
        ("tools_manage", json!({ "action": "list" })),
    ]
    .into_iter()
    .enumerate()
    {
        let req = json!({
            "jsonrpc": "2.0",
            "id": 10 + idx,
            "method": "tools/call",
            "params": { "name": tool, "arguments": args }
        });
        let (st, resp) = run_with_ui_pump(&mut app, &ctx, {
            let h = host.clone();
            move || post_mcp_json(addr, &h, None, &req)
        });
        assert_eq!(st, 200);
        assert_ne!(
            resp["result"]["isError"], true,
            "non-mutating call '{tool}' failed: {resp}"
        );
    }

    let after = query_state(&mut app, 20);
    assert_eq!(
        after["is_dirty"], false,
        "non-mutating mixed tools must not dirty the active tab: {after}"
    );
    assert_eq!(
        after["history"]["undo_len"], 0,
        "non-mutating mixed tools must not push Undo snapshots: {after}"
    );

    app.stop_embedded_mcp_server();
}
