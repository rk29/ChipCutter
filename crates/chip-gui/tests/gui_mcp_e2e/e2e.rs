//! End-to-End Embedded Desktop GUI MCP Collaboration tests (`Milestone 140`).

use std::{
    net::{SocketAddr, TcpListener},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_gui::{
    app::{ChipCutterApp, GuiMcpStatus, URI_GUI_STATE, status_bar::StatusBarMcpPillState},
    panels::InspectorFocus,
};
use chip_mcp::{HttpServerConfig, MCP_PROTOCOL_FALLBACK_VERSION, MCP_PROTOCOL_VERSION};
use serde_json::{Value, json};

use crate::common::{
    McpHarness, ScopedTempDir, assert_png_capture_response, extract_session_id_header,
    post_mcp_json, run_with_ui_pump, send_http,
};

#[test]
fn gui_mcp_e2e_security_non_loopback_bearer_origin_host_and_port_in_use() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);

    assert!(!app.is_mcp_server_running());
    assert_eq!(app.mcp_bound_addr(), None);
    assert_eq!(app.mcp_telemetry_snapshot().status, GuiMcpStatus::Stopped);
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);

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
        let (host, req) = (host_net.clone(), ping_req.clone());
        move || post_mcp_json(connect_net, &host, None, &req)
    });
    assert_eq!(st_missing, 401);

    let (st_wrong, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, req) = (host_net.clone(), ping_req.clone());
        move || post_mcp_json(connect_net, &host, Some("not-the-token"), &req)
    });
    assert_eq!(st_wrong, 401);

    let (st_origin, _, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, tok, body) = (host_net.clone(), token.clone(), ping_req.to_string());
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
        let (host, tok, req) = (host_net, token, ping_req);
        move || post_mcp_json(connect_net, &host, Some(&tok), &req)
    });
    assert_eq!(st_ok, 200);
    assert_eq!(body_ok["result"], json!({}));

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
    let mut h = McpHarness::loopback(false, Some(chip_mcp::generate_bearer_token()));

    // 1. Handshake (2025-03-26 & 2024-11-05) & exact catalog counts
    assert_eq!(
        h.call(
            "initialize",
            json!({ "protocolVersion": MCP_PROTOCOL_VERSION })
        )["protocolVersion"],
        MCP_PROTOCOL_VERSION
    );
    assert_eq!(
        h.call(
            "initialize",
            json!({ "protocolVersion": MCP_PROTOCOL_FALLBACK_VERSION })
        )["protocolVersion"],
        MCP_PROTOCOL_FALLBACK_VERSION
    );
    for (method, key, expected) in [
        ("tools/list", "tools", 65),
        ("resources/list", "resources", 8),
        ("resources/templates/list", "resourceTemplates", 2),
        ("prompts/list", "prompts", 4),
    ] {
        assert_eq!(
            h.call(method, json!({}))[key].as_array().unwrap().len(),
            expected
        );
    }

    // 2. Author a live Pure-2D job -> validate -> non-blocking generate -> non-blocking simulate -> build_gcode
    for (name, args) in [
        (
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
            "workholding_add",
            json!({ "kind": "spoilboard", "thickness_mm": 18.0, "allowed_overcut_mm": 0.5 }),
        ),
        (
            "sketch_manage",
            json!({ "action": "create", "id": "sk_e2e", "name": "Plate", "cut_depth_mm": 6.0 }),
        ),
        (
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
            "op_select",
            json!({ "op": "op_pocket", "sketches": ["sk_e2e/entity/e_pocket"] }),
        ),
        ("validate", json!({ "generate": true, "physics": true })),
        ("generate", json!({})),
    ] {
        let _ = h.tool(name, args);
    }

    let sim_json = h.tool_json(
        "simulate",
        json!({ "engine": "heightmap", "backend": "cpu" }),
    );
    assert_eq!(sim_json["passed"], Value::Bool(true));
    assert_eq!(sim_json["setups"][0]["critical_error_count"], 0);

    let _ = h.tool(
        "build_gcode",
        json!({ "output_dir": out_dir.display().to_string() }),
    );
    assert!(out_dir.join("build_summary.json").is_file());

    // 3. Live inspection, camera, visibility, focus
    assert_eq!(
        h.tool_json("gui_get_session_state", json!({}))["project_name"],
        "GUI MCP E2E Plate"
    );
    assert_eq!(
        h.resource_json(URI_GUI_STATE)["project_name"],
        "GUI MCP E2E Plate"
    );

    let _ = h.tool(
        "gui_set_camera",
        json!({ "view": "iso", "orthographic": true }),
    );
    assert!(h.app.camera_mut().projection.is_orthographic());

    let _ = h.tool(
        "gui_set_visibility",
        json!({ "rapids": false, "grid": true }),
    );
    assert!(!h.app.highlight().show_rapids);
    assert!(h.app.highlight().show_grid);

    let _ = h.tool("gui_focus_item", json!({ "kind": "operation", "index": 0 }));
    assert_eq!(
        h.app.inspector_focus(),
        InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0
        }
    );

    // 4. Real Vulkan Lavapipe `gui_capture_viewport` -> valid PNG header, exact 320x240, non-zero pixels
    let cap_res = h.tool(
        "gui_capture_viewport",
        json!({ "width": 320, "height": 240 }),
    );
    let rgba = assert_png_capture_response(&cap_res, 320, 240);
    assert!(
        rgba.as_raw().iter().any(|&b| b != 0),
        "captured viewport image must not be all-zero"
    );

    // 5. Mutating tool + `gui_undo_redo` atomic Undo/Redo restoring exact prior ProjectDocument!
    let snapshot_before_edit = h.app.project().clone();
    let op_count_before = snapshot_before_edit.setups[0].operations.len();

    let _ = h.tool(
        "op_add",
        json!({ "strategy": "contour_2d", "name": "Reversible Contour" }),
    );
    assert_eq!(
        h.app.project().setups[0].operations.len(),
        op_count_before + 1
    );

    assert_eq!(
        h.tool_json("gui_undo_redo", json!({ "action": "undo" }))["applied"],
        Value::Bool(true)
    );
    assert_eq!(
        h.app.project(),
        &snapshot_before_edit,
        "atomic Undo must restore exact prior ProjectDocument"
    );

    assert_eq!(
        h.tool_json("gui_undo_redo", json!({ "action": "redo" }))["applied"],
        Value::Bool(true)
    );
    assert_eq!(
        h.app.project().setups[0].operations.len(),
        op_count_before + 1
    );

    h.stop();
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

    let done = Arc::new(AtomicBool::new(false));
    let done_w = Arc::clone(&done);
    let (sid_call, host_call, auth_call) = (sid.clone(), host.clone(), auth_header.clone());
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
        if let StatusBarMcpPillState::ConnectedAgents {
            in_flight_tool: Some(ref tool),
            ..
        } = snap.mcp_state
            && tool == "gui_get_session_state"
        {
            saw_in_flight = true;
            assert!(snap.mcp_tooltip.contains("running gui_get_session_state"));
            assert!(!snap.mcp_tooltip.contains(&token));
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
        let (host, sid, body) = (host.clone(), sid.clone(), call_payload.clone());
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

    let (st_omitted, head_omitted, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, body) = (host.clone(), call_payload.clone());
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

    let (st_unk, head_unk, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, body) = (host.clone(), call_payload.clone());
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
        let (host, body) = (host.clone(), call_payload);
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
    let mut h = McpHarness::loopback(false, None);
    let initial_project_name = h.app.project().project_name.clone();
    let initial_dirty = h.app.is_project_dirty();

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

    let bp_payload = h.tool_json(
        "gui_open_gcode_backplot",
        json!({
            "gcode_text": crash_gcode,
            "tools": [{ "tool_number": 1, "diameter_mm": 6.0 }],
            "engine": "tri-dexel",
            "backend": "cpu",
            "wait_for_completion": true
        }),
    );
    assert_eq!(bp_payload["passed"], Value::Bool(false));
    assert!(
        bp_payload["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["kind"] == json!("rapid_into_stock") && d["source_line"] == json!(7))
    );

    let state = h.resource_json(URI_GUI_STATE);
    assert_eq!(state["workspace_mode"], json!("gcode_backplot"));
    assert_eq!(state["backplot_file"], json!("<inline>"));
    assert_eq!(state["backplot_passed"], json!(false));
    assert!(state["active_gcode_line"].is_u64());

    assert_eq!(h.app.project().project_name, initial_project_name);
    assert_eq!(h.app.is_project_dirty(), initial_dirty);

    h.stop();
}
