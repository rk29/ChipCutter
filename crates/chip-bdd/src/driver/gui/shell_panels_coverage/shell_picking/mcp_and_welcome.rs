//! Extended live desktop GUI-MCP controls (positive & invalid-request scenarios) and Welcome /
//! Sample Projects Gallery modal workflows.

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cam::{FixtureBody, OperationKind, SharedAvoidRegion};
use chip_gui::{
    app::ChipCutterApp,
    panels::{
        command_palette::CommandId,
        welcome_gallery::{
            SAMPLE_GALLERY_WINDOW_ID, SampleCategory, show_sample_gallery_modal, show_welcome_view,
        },
    },
};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_containing,
    },
    driver::{GuiR4ExtendedMcpCapture, GuiR4WelcomeGalleryCapture, GuiShellPanelsOutcome},
    registry::StepError,
};

use super::super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, make_temp_dir, pump_checked_frame,
};

fn seed_mcp_focusable_entities(app: &mut ChipCutterApp, ctx: &egui::Context) {
    if app.project().sketches.is_empty() {
        app.run_palette_command(CommandId::NewSketchSetupXy, ctx);
    }
    if app.project().setups[0].fixtures.is_empty() {
        let _ = app.execute_project_command_headless(chip_project::ProjectCommand::AddFixture {
            setup_idx: 0,
            fixture: Box::new(FixtureBody::default_vise("fix_mcp_1", "MCP Vise")),
            register_fixture_model: None,
            undo_label: None,
        });
    }
    if app.project().avoid_regions.is_empty() {
        let _ = app.add_shared_avoid_region_headless(SharedAvoidRegion::new(
            "avoid_mcp_1",
            "MCP Keep-Out",
        ));
    }
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Facing);
    }
}

pub(crate) fn run_extended_mcp_controls_positive(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ExtendedMcpCapture::default();
    seed_mcp_focusable_entities(app, ctx);

    let mut req_id = 500_u64;
    let model_id = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());

    for fc in [
        json!({"kind": "project"}),
        json!({"kind": "setup", "index": 0, "tab": "stock"}),
        json!({"kind": "operation", "index": 0, "tab": "passes"}),
        json!({"kind": "sketch", "index": 0}),
        json!({"kind": "model", "index": 0}),
        json!({"kind": "fixture", "index": 0}),
        json!({"kind": "keepout", "index": 0}),
        json!({"kind": "tool", "index": 0}),
    ] {
        req_id += 1;
        let (is_err, _) = call_live_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            req_id,
            "gui_focus_item",
            fc,
        )?;
        if !is_err {
            cap.focus_kinds_succeeded += 1;
        }
    }

    let mut vis_ok = true;
    for vis_args in [
        json!({
            "toolpaths": true,
            "rapids": true,
            "stock": true,
            "fixtures": true,
            "ghost_part": true,
            "sim": true,
            "sim_stock": true,
            "sim_cutter": true,
            "sim_heatmap": true,
            "reach_heatmap": true,
            "z_planes": true,
            "grid": true
        }),
        json!({"cutting_speed_heatmap": true, "sim_heatmap": false}),
        json!({"finish_heatmap": true, "cutting_speed_heatmap": false}),
        json!({"finish_heatmap": false, "ghost_part": false, "reach_heatmap": false}),
    ] {
        req_id += 1;
        let (is_err, _) = call_live_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            req_id,
            "gui_set_visibility",
            vis_args,
        )?;
        vis_ok &= !is_err;
    }
    cap.visibility_heatmaps_toggled = vis_ok;

    let mut cam_ok = true;
    for cam_args in [
        json!({"view": "setup_top", "orthographic": true}),
        json!({"view": "active_sketch"}),
        json!({
            "eye_mm": [120.0, -140.0, 110.0],
            "target_mm": [0.0, 0.0, 5.0],
            "distance_mm": 180.0,
            "orthographic": false,
            "fit": true
        }),
    ] {
        req_id += 1;
        let (is_err, _) = call_live_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            req_id,
            "gui_set_camera",
            cam_args,
        )?;
        cam_ok &= !is_err;
    }
    cap.camera_explicit_eye_and_ortho_ok = cam_ok;

    req_id += 1;
    let (sm_err, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_select_model",
        json!({"model_id": model_id, "body_index": 0}),
    )?;
    req_id += 1;
    let (fp_err, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_focus_setup_part",
        json!({"setup": 0, "model_id": model_id, "enable_gizmo": true}),
    )?;
    cap.select_model_and_part_ok = !sm_err && !fp_err;

    let inline_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 Z15.0\nG0 X0.0 Y0.0\nG1 Z-1.5 F250\nG1 X25.0 F700\nG0 Z15.0\nM5\nM30\n";
    req_id += 1;
    let (bp_err, bp_resp) = {
        let _permit = super::super::GuiWorkerPermit::acquire();
        call_live_mcp_tool(
            app,
            ctx,
            session_id,
            auth_token,
            req_id,
            "gui_open_gcode_backplot",
            json!({
                "gcode_text": inline_nc,
                "engine": "tridexel",
                "resolution": "standard",
                "backend": "cpu",
                "wait_for_completion": true
            }),
        )?
    };
    if bp_err {
        return Err(StepError::Execution(format!(
            "live MCP tool 'gui_open_gcode_backplot' returned error: {bp_resp}"
        )));
    }
    cap.backplot_opened_and_passed = app.is_gcode_backplot_mode();
    cap.workspace_restored_to_cam_mode = !app.is_gcode_backplot_mode();

    Ok(GuiShellPanelsOutcome::ExtendedMcpControls(cap))
}

pub(crate) fn run_exit_gcode_backplot_mode(
    app: &mut ChipCutterApp,
) -> Result<GuiShellPanelsOutcome, StepError> {
    app.exit_gcode_backplot_mode_headless();
    let cap = GuiR4ExtendedMcpCapture {
        backplot_opened_and_passed: app.is_gcode_backplot_mode(),
        workspace_restored_to_cam_mode: !app.is_gcode_backplot_mode(),
        ..Default::default()
    };
    Ok(GuiShellPanelsOutcome::ExtendedMcpControls(cap))
}

pub(crate) fn run_extended_mcp_controls_invalid(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ExtendedMcpCapture::default();
    let mut req_id = 700_u64;

    let invalid_probes: &[(&str, Value)] = &[
        ("gui_focus_item", json!({})),
        ("gui_focus_item", json!({"kind": "unknown_kind"})),
        ("gui_focus_item", json!({"kind": "setup", "index": 999})),
        ("gui_focus_item", json!({"kind": "operation", "index": 999})),
        ("gui_focus_item", json!({"kind": "sketch", "index": 999})),
        (
            "gui_focus_item",
            json!({"kind": "model", "id": "missing_id"}),
        ),
        (
            "gui_focus_item",
            json!({"kind": "fixture", "id": "missing_fix"}),
        ),
        (
            "gui_focus_item",
            json!({"kind": "keepout", "id": "missing_ko"}),
        ),
        ("gui_focus_item", json!({"kind": "tool", "id": "T999"})),
        ("gui_set_camera", json!({"view": "bogus_view"})),
        (
            "gui_set_camera",
            json!({"eye_mm": [0.0, 0.0, 0.0], "target_mm": [0.0, 0.0, 0.0]}),
        ),
        ("gui_set_camera", json!({"distance_mm": -5.0})),
        ("gui_undo_redo", json!({"action": "sideways"})),
        ("gui_select_model", json!({"model_id": "nonexistent_model"})),
        (
            "gui_focus_setup_part",
            json!({"setup": 99, "model_id": "m1"}),
        ),
        ("gui_open_gcode_backplot", json!({})),
        (
            "gui_open_gcode_backplot",
            json!({"gcode_path": "/tmp/a.nc", "gcode_text": "G0 Z10"}),
        ),
    ];
    cap.expected_invalid_tool_errors = invalid_probes.len();
    for (tool, args) in invalid_probes {
        req_id += 1;
        let (is_err, _) =
            call_live_mcp_tool(app, ctx, session_id, auth_token, req_id, tool, args.clone())?;
        if is_err {
            cap.invalid_tool_errors_rejected += 1;
        }
    }

    Ok(GuiShellPanelsOutcome::ExtendedMcpControls(cap))
}

/// Poll and HTTP read timeout for live embedded GUI MCP tool calls, set comfortably above
/// `HEAVY_UI_TIMEOUT` (`120s`) so heavy tools like `gui_open_gcode_backplot` never time out
/// prematurely on loaded CI runners.
const LIVE_MCP_TOOL_TIMEOUT: Duration = Duration::from_secs(150);

fn call_live_mcp_tool(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
    req_id: u64,
    tool_name: &str,
    arguments: Value,
) -> Result<(bool, Value), StepError> {
    let bound = app
        .mcp_bound_addr()
        .ok_or_else(|| StepError::Execution("embedded MCP server is not running".to_string()))?;
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host_header = format!("127.0.0.1:{}", bound.port());
    let payload = json!({
        "jsonrpc": "2.0",
        "id": req_id,
        "method": "tools/call",
        "params": { "name": tool_name, "arguments": arguments }
    });
    let body = payload.to_string();
    let sid = session_id.to_string();
    let tok = auth_token.map(str::to_string);

    let done = Arc::new(AtomicBool::new(false));
    let done_w = Arc::clone(&done);
    let handle = std::thread::spawn(move || {
        let res = send_loopback_http(connect_addr, &host_header, tok.as_deref(), &sid, &body);
        done_w.store(true, Ordering::Release);
        res
    });

    let deadline = Instant::now() + LIVE_MCP_TOOL_TIMEOUT;
    while !done.load(Ordering::Acquire) {
        if Instant::now() >= deadline {
            return Err(StepError::Execution(format!(
                "timed out waiting for live MCP tool '{tool_name}'"
            )));
        }
        app.step_mcp_headless(ctx);
        std::thread::sleep(Duration::from_millis(2));
    }
    app.step_mcp_headless(ctx);

    let resp_body = handle
        .join()
        .map_err(|_| StepError::Execution("MCP HTTP worker thread panicked".to_string()))??;
    let parsed = serde_json::from_str::<Value>(&resp_body).unwrap_or(Value::String(resp_body));
    let is_error = parsed
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(Value::as_bool)
        .unwrap_or_else(|| parsed.get("error").is_some());
    Ok((is_error, parsed))
}

fn send_loopback_http(
    addr: SocketAddr,
    host: &str,
    auth_token: Option<&str>,
    session_id: &str,
    body: &str,
) -> Result<String, StepError> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .map_err(|e| StepError::Execution(format!("connect MCP HTTP {addr}: {e}")))?;
    stream
        .set_read_timeout(Some(LIVE_MCP_TOOL_TIMEOUT))
        .map_err(|e| StepError::Execution(format!("set_read_timeout: {e}")))?;
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nMcp-Session-Id: {session_id}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    if let Some(t) = auth_token {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream
        .write_all(req.as_bytes())
        .map_err(|e| StepError::Execution(format!("write HTTP: {e}")))?;
    stream
        .flush()
        .map_err(|e| StepError::Execution(format!("flush HTTP: {e}")))?;
    let mut raw = String::new();
    stream
        .read_to_string(&mut raw)
        .map_err(|e| StepError::Execution(format!("read HTTP: {e}")))?;
    let (_, resp_body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    Ok(resp_body.to_string())
}

pub(crate) fn run_welcome_and_sample_gallery(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4WelcomeGalleryCapture::default();
    let mut ft = 1.0_f64;

    let dir = make_temp_dir("welcome_recent")?;
    let recent_path = dir.join("recent_bracket.chip.toml");
    app.save_project_file(&recent_path);
    app.record_recent_file_headless(&recent_path);

    let welcome_report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Welcome View",
        "chipcutter_welcome_view",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| {
            let mut prefs = app.prefs().clone();
            egui::Area::new(egui::Id::unique("chipcutter_welcome_view"))
                .fixed_pos(egui::Pos2::ZERO)
                .show(ui.ctx(), |ui| {
                    ui.set_min_size(MODAL_SCREEN);
                    ui.set_max_size(MODAL_SCREEN);
                    let _ = show_welcome_view(ui, &mut prefs);
                });
        },
    )?;
    cap.welcome_rendered_recent_file = welcome_report
        .rendered_texts
        .iter()
        .any(|t| t.contains("recent_bracket"));
    cap.welcome_stability = Some(welcome_report);
    app.close_all_modals();

    app.sample_gallery_modal_state_mut().open = true;
    let gallery_report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Sample Projects Gallery",
        SAMPLE_GALLERY_WINDOW_ID,
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| {
            let _ = show_sample_gallery_modal(ui.ctx(), app.sample_gallery_modal_state_mut());
        },
    )?;
    cap.gallery_stability = Some(gallery_report);

    for cat in SampleCategory::ALL {
        app.sample_gallery_modal_state_mut().category = cat;
        let (_, texts, _) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
            let _ = show_sample_gallery_modal(ui.ctx(), app.sample_gallery_modal_state_mut());
        });
        if !texts.is_empty() {
            cap.gallery_categories_visited += 1;
        }
    }

    app.sample_gallery_modal_state_mut().category = SampleCategory::All;
    app.sample_gallery_modal_state_mut().search_query = "Mounting Plate".to_string();
    let (shapes, texts, _) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.gallery_search_filtered_cards = texts.iter().any(|t| t.contains("CNC Mounting Plate"));

    if let Some(btn_rect) = find_text_rect(&shapes, "Open Sample")
        .or_else(|| find_text_rect_containing(&shapes, "Open Sample"))
    {
        let _ = pump_checked_frame(
            ctx,
            MODAL_SCREEN,
            &mut ft,
            click_primary(btn_rect.center()),
            |ui| app.render_headless_modals_frame(ui.ctx()),
        );
        let settled = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
        cap.sample_loaded_into_workspace = settled && app.effective_cad_doc_and_rev().is_some();
        cap.loaded_sample_setup_count = app.project().setups.len();
    }
    app.close_all_modals();

    let _ = std::fs::remove_dir_all(&dir);
    Ok(GuiShellPanelsOutcome::WelcomeAndSampleGallery(cap))
}
