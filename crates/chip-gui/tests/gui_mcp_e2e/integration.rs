//! Embedded Desktop GUI MCP Server integration tests (`M139`).

use std::net::{SocketAddr, TcpListener};

use chip_cam::WorkOffsetSlot;
use chip_gui::{
    app::{
        ChipCutterApp, GuiMcpStatus, URI_GUI_STATE, format_mcp_client_config_json,
        parse_mcp_launch_override,
    },
    panels::{InspectorFocus, simulation::SimStockDisplayMode},
    prefs::UserPreferences,
};
use chip_mcp::HttpServerConfig;
use serde_json::{Value, json};

use crate::common::{
    McpHarness, assert_png_capture_response, post_mcp_json, run_with_ui_pump, send_http,
};

#[test]
fn embedded_gui_mcp_stopped_by_default_legacy_prefs_and_cli_override_validation() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(!app.is_mcp_server_running());
    assert_eq!(app.mcp_bound_addr(), None);
    assert_eq!(app.mcp_telemetry_snapshot().status, GuiMcpStatus::Stopped);
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);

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
    assert!(!app.is_mcp_server_running());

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

    assert_eq!(parse_mcp_launch_override(None, None, None, None), Ok(None));

    let err = parse_mcp_launch_override(Some("0.0.0.0".to_string()), Some(7843), None, None)
        .expect_err("0.0.0.0 without token must fail validation");
    assert!(err.to_lowercase().contains("bearer token"), "got: {err}");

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

    let local_ov = parse_mcp_launch_override(None, Some(7891), None, None)
        .expect("loopback port override must succeed")
        .expect("override should be Some");
    assert_eq!(local_ov.host, "127.0.0.1");
    assert_eq!(local_ov.port, 7891);
    assert_eq!(local_ov.auth_token, None);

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

    let (status_missing, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, req) = (host_net.clone(), init_req.clone());
        move || post_mcp_json(connect_net, &host, None, &req)
    });
    assert_eq!(status_missing, 401);

    let (status_wrong, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, req) = (host_net.clone(), init_req.clone());
        move || post_mcp_json(connect_net, &host, Some("wrong-token"), &req)
    });
    assert_eq!(status_wrong, 401);

    let (st_origin, _, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, tok, body) = (host_net.clone(), token.clone(), init_req.to_string());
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
    assert_eq!(st_origin, 403);

    let (status_ok, init_body) = run_with_ui_pump(&mut app, &ctx, {
        let (host, tok, req) = (host_net, token, init_req.clone());
        move || post_mcp_json(connect_net, &host, Some(&tok), &req)
    });
    assert_eq!(status_ok, 200);
    assert_eq!(
        init_body["result"]["serverInfo"]["name"],
        "chipcutter-gui-mcp"
    );

    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let occupied_port = occupied.local_addr().unwrap().port();
    let port_err = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(occupied_port))
        .expect_err("binding occupied port must fail");
    assert!(
        port_err.to_lowercase().contains("already in use"),
        "got: {port_err}"
    );
    assert!(matches!(
        app.mcp_telemetry_snapshot().status,
        GuiMcpStatus::Error(ref msg) if msg.to_lowercase().contains("already in use")
    ));
    drop(occupied);

    let bound_local = app
        .start_embedded_mcp_server(&ctx, HttpServerConfig::loopback(0))
        .expect("loopback bind should succeed");
    let local_host = format!("127.0.0.1:{}", bound_local.port());

    let (st_bad_host, _, _) = run_with_ui_pump(&mut app, &ctx, {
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
    assert_eq!(st_bad_host, 403);

    let (st_bad_origin, _, _) = run_with_ui_pump(&mut app, &ctx, {
        let (host, body) = (local_host.clone(), init_req.to_string());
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
    assert_eq!(st_bad_origin, 403);

    let (local_ok, _) = run_with_ui_pump(&mut app, &ctx, move || {
        post_mcp_json(bound_local, &local_host, None, &init_req)
    });
    assert_eq!(local_ok, 200);

    app.stop_embedded_mcp_server();
    assert!(!app.is_mcp_server_running());
}

#[test]
fn embedded_gui_mcp_live_roundtrip_tools_undo_camera_visibility_and_focus() {
    let mut h = McpHarness::loopback(false, None);

    let init = h.call("initialize", json!({ "protocolVersion": "2025-03-26" }));
    assert_eq!(init["protocolVersion"], "2025-03-26");
    assert_eq!(init["serverInfo"]["name"], "chipcutter-gui-mcp");

    let tools_list = h.call("tools/list", json!({}));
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

    let resources_list = h.call("resources/list", json!({}));
    let resources = resources_list["resources"].as_array().unwrap();
    assert_eq!(
        resources.len(),
        8,
        "expected 7 core + 1 GUI = 8 static resources"
    );
    assert!(resources.iter().any(|r| r["uri"] == URI_GUI_STATE));
    assert_eq!(
        h.call("resources/templates/list", json!({}))["resourceTemplates"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        h.call("prompts/list", json!({}))["prompts"]
            .as_array()
            .unwrap()
            .len(),
        4
    );

    let state_json = h.tool_json("gui_get_session_state", json!({}));
    assert_eq!(state_json["is_dirty"], false);
    assert_eq!(state_json["history"]["undo_len"], 0);
    assert_eq!(
        h.resource_json(URI_GUI_STATE)["project_name"],
        state_json["project_name"]
    );

    // 3. Mutate live project via core CAM tools -> atomic Undo/Redo
    let prior_project = h.app.project().clone();
    assert_eq!(h.app.project().setups[0].operations.len(), 0);
    assert_eq!(h.app.project().setups[0].wcs_slot, WorkOffsetSlot::G54);

    let _ = h.tool(
        "op_add",
        json!({ "strategy": "contour_2d", "name": "MCP Outer Contour" }),
    );
    assert_eq!(h.app.project().setups[0].operations.len(), 1);
    assert_eq!(
        h.app.project().setups[0].operations[0].name,
        "MCP Outer Contour"
    );
    assert!(h.app.has_unsaved_changes());

    let _ = h.tool("setup_set_wcs", json!({ "setup": "0", "wcs_slot": "g55" }));
    assert_eq!(h.app.project().setups[0].wcs_slot, WorkOffsetSlot::G55);

    let undo1 = h.tool_json("gui_undo_redo", json!({ "action": "undo" }));
    assert_eq!(undo1["applied"], true);
    assert_eq!(undo1["undo_len"], 1);
    assert_eq!(undo1["redo_len"], 1);
    assert_eq!(h.app.project().setups[0].wcs_slot, WorkOffsetSlot::G54);
    assert_eq!(h.app.project().setups[0].operations.len(), 1);

    let undo2 = h.tool_json("gui_undo_redo", json!({ "action": "undo" }));
    assert_eq!(undo2["applied"], true);
    assert_eq!(undo2["undo_len"], 0);
    assert_eq!(undo2["redo_len"], 2);
    assert_eq!(h.app.project(), &prior_project);
    assert!(!h.app.has_unsaved_changes());

    let redo1 = h.tool_json("gui_undo_redo", json!({ "action": "redo" }));
    assert_eq!(redo1["applied"], true);
    assert_eq!(h.app.project().setups[0].operations.len(), 1);

    // 4. Camera controls (`gui_set_camera`)
    let _ = h.tool(
        "gui_set_camera",
        json!({ "target_mm": [12.0, 24.0, 5.0], "eye_mm": [12.0, -76.0, 55.0], "orthographic": false }),
    );
    assert!(!h.app.camera_mut().projection.is_orthographic());
    assert!((h.app.camera_mut().target_mm.x - 12.0).abs() < 1e-6);
    assert!((h.app.camera_mut().target_mm.y - 24.0).abs() < 1e-6);
    assert!((h.app.camera_mut().target_mm.z - 5.0).abs() < 1e-6);

    let _ = h.tool(
        "gui_set_camera",
        json!({ "view": "top", "orthographic": true }),
    );
    assert!(h.app.camera_mut().projection.is_orthographic());
    assert!(h.app.camera_mut().pitch_rad > 1.5);

    // 5. Selective visibility controls (`gui_set_visibility`)
    let _ = h.tool(
        "gui_set_visibility",
        json!({ "rapids": false, "fixtures": false, "ghost": true, "heatmap": true, "grid": false }),
    );
    assert!(h.app.highlight().show_toolpaths);
    assert!(h.app.highlight().show_stock);
    assert!(!h.app.highlight().show_rapids);
    assert!(!h.app.highlight().show_fixtures);
    assert!(h.app.highlight().ghost_part);
    assert!(!h.app.highlight().show_grid);
    assert!(h.app.sim_panel_mut().show_error_heatmap);

    // 5b. Stock surface cutting-speed & finish-estimate heatmap toggles + mutual exclusion
    let vis_speed = h.tool_json(
        "gui_set_visibility",
        json!({ "cutting_speed_heatmap": true }),
    );
    assert_eq!(vis_speed["visibility"]["cutting_speed_heatmap"], true);
    assert_eq!(vis_speed["visibility"]["sim_heatmap"], false);
    assert_eq!(vis_speed["visibility"]["finish_heatmap"], false);
    assert!(!h.app.sim_panel_mut().show_error_heatmap);
    assert_eq!(
        h.app.sim_stock_display_mode(),
        SimStockDisplayMode::CuttingSpeedHeatmap
    );

    let state_speed = h.tool_json("gui_get_session_state", json!({}));
    assert_eq!(state_speed["visibility"]["cutting_speed_heatmap"], true);
    assert_eq!(state_speed["visibility"]["finish_heatmap"], false);
    assert_eq!(state_speed["visibility"]["sim_heatmap"], false);
    assert_eq!(
        state_speed["sim"]["stock_display_mode"],
        "cutting_speed_heatmap"
    );

    let vis_finish = h.tool_json("gui_set_visibility", json!({ "finish_heatmap": true }));
    assert_eq!(vis_finish["visibility"]["finish_heatmap"], true);
    assert_eq!(vis_finish["visibility"]["cutting_speed_heatmap"], false);
    assert_eq!(vis_finish["visibility"]["sim_heatmap"], false);
    assert_eq!(
        h.app.sim_stock_display_mode(),
        SimStockDisplayMode::FinishEstimateHeatmap
    );

    let vis_clear = h.tool_json("gui_set_visibility", json!({ "finish_heatmap": false }));
    assert_eq!(vis_clear["visibility"]["finish_heatmap"], false);
    assert_eq!(vis_clear["visibility"]["cutting_speed_heatmap"], false);
    assert_eq!(vis_clear["visibility"]["sim_heatmap"], false);
    assert!(!h.app.sim_stock_display_mode().is_heatmap());

    // 6. Focus controls (`gui_focus_item`)
    let _ = h.tool(
        "gui_focus_item",
        json!({ "kind": "operation", "index": 0, "tab": "heights" }),
    );
    assert_eq!(
        h.app.inspector_focus(),
        InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0
        }
    );

    let _ = h.tool("gui_focus_item", json!({ "kind": "project" }));
    assert_eq!(h.app.inspector_focus(), InspectorFocus::Project);

    // 7. Telemetry tracked recent tool calls cleanly
    let snap = h.app.mcp_telemetry_snapshot();
    assert!(snap.total_calls >= 10);
    assert!(!snap.recent_calls.is_empty());
}

#[test]
fn embedded_gui_mcp_capture_viewport_png_and_nonblocking_generate() {
    let mut h = McpHarness::loopback(true, None);

    let gen_json = h.tool_json("generate", json!({}));
    assert_eq!(gen_json["passed"], true);
    assert!(
        gen_json["generated_count"].as_u64().unwrap() >= 1,
        "got: {gen_json}"
    );

    let sim_json = h.tool_json(
        "simulate",
        json!({ "engine": "heightmap", "resolution": "standard", "backend": "cpu" }),
    );
    assert_eq!(sim_json["passed"], true);
    assert_eq!(sim_json["setups"].as_array().unwrap().len(), 1);

    let cap_res = h.tool(
        "gui_capture_viewport",
        json!({ "width": 320, "height": 240 }),
    );
    assert!(
        cap_res["content"].as_array().unwrap().len() >= 2,
        "expected image + metadata blocks"
    );
    let rgba = assert_png_capture_response(&cap_res, 320, 240);
    assert_eq!(rgba.as_raw().len(), 320 * 240 * 4);
}

#[test]
fn embedded_gui_mcp_generate_and_simulate_canonical_dtos_and_strict_enum_parsing() {
    use chip_project::reports::{ClExportBundle, GenerateReportJson, ProjectSimReportJson};

    let mut h = McpHarness::loopback(true, None);
    let tmp_dir =
        chip_project::create_private_temp_extract_dir("chipcutter_p60_m3c_gui_mcp").unwrap();
    let cl_path = tmp_dir.join("bundle.cl.json");

    let gen_res = h.tool(
        "generate",
        json!({ "emit_cl_path": cl_path.display().to_string() }),
    );
    let gen_report: GenerateReportJson =
        serde_json::from_str(gen_res["content"][0]["text"].as_str().unwrap())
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

    for bad_args in [
        json!({ "engine": "bogus_engine" }),
        json!({ "resolution": "mega_ultra" }),
        json!({ "backend": "quantum" }),
    ] {
        let res = h.call(
            "tools/call",
            json!({ "name": "simulate", "arguments": bad_args }),
        );
        assert_eq!(
            res["isError"], true,
            "expected invalid enum error for {bad_args}, got: {res}"
        );
    }

    let sim_res = h.tool(
        "simulate",
        json!({
            "engine": "heightmap",
            "resolution": "standard",
            "backend": "cpu",
            "from_cl_bundle": cl_path.display().to_string(),
            "surface_finish": true,
            "smooth_preview": true,
            "tolerance_mm": 0.1,
            "probe_rays": [{ "origin": [0.0, 0.0, 50.0], "dir": [0.0, 0.0, -1.0] }]
        }),
    );
    let sim_report: ProjectSimReportJson =
        serde_json::from_str(sim_res["content"][0]["text"].as_str().unwrap())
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
    h.stop();
}

#[test]
fn embedded_gui_mcp_non_mutating_mixed_tools_do_not_dirty_tab_or_push_undo() {
    let mut h = McpHarness::loopback(true, None);

    let before = h.tool_json("gui_get_session_state", json!({}));
    assert_eq!(before["is_dirty"], false);
    assert_eq!(before["history"]["undo_len"], 0);

    for (tool, args) in [
        ("project_models", json!({ "action": "list" })),
        (
            "project_swap_machine",
            json!({ "machine": "carvera", "dry_run": true }),
        ),
        ("tools_manage", json!({ "action": "list" })),
    ] {
        let _ = h.tool(tool, args);
    }

    let after = h.tool_json("gui_get_session_state", json!({}));
    assert_eq!(
        after["is_dirty"], false,
        "non-mutating mixed tools must not dirty tab: {after}"
    );
    assert_eq!(
        after["history"]["undo_len"], 0,
        "non-mutating mixed tools must not push Undo: {after}"
    );

    h.stop();
}
