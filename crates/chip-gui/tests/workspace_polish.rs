#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Workspace polish integration tests:
//! - Sample Projects Gallery: 30-frame Dark/Light outer-rect stability (`<= 1.0 px`) across
//!   category switches, search queries, 0-match empty state, filter reset, and lazy per-card
//!   thumbnail texture decoding for every built-in `SAMPLE_CATALOG` entry.
//! - Persistent Bottom Status Bar: 30-frame Dark/Light height stability (`<= 1.0 px`),
//!   real egui pointer-click MCP server start/stop lifecycle, and mandatory non-loopback
//!   bearer-token redirect to `Application Settings -> MCP Server`.

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use chip_gui::{
    app::{
        ChipCutterApp,
        status_bar::{STATUS_BAR_HEIGHT, StatusBarMcpPillState},
    },
    panels::{
        sample_thumbs::{SAMPLE_THUMB_HEIGHT, SAMPLE_THUMB_WIDTH, SampleThumbCache},
        settings::SettingsSection,
        welcome_gallery::{
            SAMPLE_CATALOG, SAMPLE_GALLERY_WINDOW_ID, SampleCategory, SampleGalleryModalState,
            show_sample_gallery_modal,
        },
    },
    theme::{AppTheme, apply_theme},
};

fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

#[test]
fn sample_gallery_modal_is_stable_across_30_frames_in_dark_and_light_themes() {
    let steps: &[(SampleCategory, &str)] = &[
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
        (SampleCategory::Step3D, ""),
        (SampleCategory::Step3D, ""),
        (SampleCategory::Mesh3D, ""),
        (SampleCategory::Mesh3D, ""),
        (SampleCategory::Pure2dSketch, ""),
        (SampleCategory::Pure2dSketch, ""),
        (SampleCategory::VCarveTypography, ""),
        (SampleCategory::VCarveTypography, ""),
        (SampleCategory::All, "rotary"),
        (SampleCategory::All, "rotary"),
        (SampleCategory::All, "dovetail"),
        (SampleCategory::All, "dovetail"),
        (SampleCategory::All, "crankshaft"),
        (SampleCategory::All, "crankshaft"),
        (SampleCategory::All, "zzzz_no_match"),
        (SampleCategory::All, "zzzz_no_match"),
        (SampleCategory::All, "zzzz_no_match"),
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
        (SampleCategory::Step3D, "bracket"),
        (SampleCategory::Mesh3D, "stl"),
        (SampleCategory::Pure2dSketch, "svg"),
        (SampleCategory::VCarveTypography, "vcarve"),
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
        (SampleCategory::All, ""),
    ];
    assert_eq!(steps.len(), 30);

    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut state = SampleGalleryModalState {
            open: true,
            category: SampleCategory::All,
            search_query: String::new(),
            thumbs: SampleThumbCache::default(),
        };
        let win_id = egui::Id::unique(SAMPLE_GALLERY_WINDOW_ID);
        let mut rects = Vec::with_capacity(steps.len());

        for (frame, &(cat, query)) in steps.iter().enumerate() {
            state.category = cat;
            state.search_query = query.to_string();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 900.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    let _ = show_sample_gallery_modal(ui.ctx(), &mut state);
                },
            );
            out.textures_delta.clear();
            let rect = ctx
                .memory(|m| m.area_rect(win_id))
                .unwrap_or_else(|| panic!("gallery modal rect missing on frame {}", frame + 1));
            rects.push(rect);
        }

        // Lazy decoding must have decoded visible sample cards across the filtered views.
        assert!(
            state.thumbs.decoded_count() > 0,
            "theme={theme:?}: expected visible gallery thumbnails to decode lazily"
        );

        // Verify every single built-in catalog sample decodes to a non-empty 320x198 texture.
        for spec in SAMPLE_CATALOG {
            let tex = state
                .thumbs
                .ensure_decoded(&ctx, spec.id)
                .unwrap_or_else(|| {
                    panic!(
                        "theme={theme:?}: expected non-empty decoded thumbnail for '{}'",
                        spec.id.cli_slug()
                    )
                });
            assert_eq!(
                tex.size(),
                [SAMPLE_THUMB_WIDTH as usize, SAMPLE_THUMB_HEIGHT as usize],
                "unexpected thumbnail dimensions for '{}'",
                spec.id.cli_slug()
            );
        }
        assert_eq!(state.thumbs.decoded_count(), SAMPLE_CATALOG.len());

        // After initial 2-frame settlement, outer modal width & height must vary by <= 1.0 px.
        let base = rects[2];
        for (idx, r) in rects.iter().enumerate().skip(3) {
            let dw = (r.width() - base.width()).abs();
            let dh = (r.height() - base.height()).abs();
            assert!(
                dw <= 1.0 && dh <= 1.0,
                "theme={theme:?} frame={idx} ({:?}): gallery modal drifted by dw={dw:.2}, dh={dh:.2} ({:.1}x{:.1} vs {:.1}x{:.1})",
                steps[idx],
                r.width(),
                r.height(),
                base.width(),
                base.height()
            );
        }
    }
}

#[test]
fn bottom_status_bar_is_stable_across_30_frames_in_dark_and_light_themes() {
    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut app = ChipCutterApp::new_headless(&ctx);
        app.configure_mcp_prefs_headless("127.0.0.1", 0, None);

        let mut heights = Vec::with_capacity(30);
        for frame in 0..30 {
            if frame == 6 {
                app.record_project_rename_edit("Rename Project", "Bracket Rev A".to_string());
            } else if frame == 12 {
                assert!(app.toggle_mcp_server_from_status_bar(&ctx));
            } else if frame == 20 {
                assert!(!app.toggle_mcp_server_from_status_bar(&ctx));
            }

            let mut central_bottom = 0.0_f32;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    app.draw_bottom_status_bar(ui);
                    let resp = egui::CentralPanel::default().show(ui, |_ui| {});
                    central_bottom = resp.response.rect.bottom();
                },
            );
            out.textures_delta.clear();
            heights.push(800.0 - central_bottom);
        }

        let base = heights[2];
        assert!(
            (base - STATUS_BAR_HEIGHT).abs() <= 2.0,
            "theme={theme:?}: expected status bar height near {STATUS_BAR_HEIGHT}, got {base}"
        );
        for (idx, &h) in heights.iter().enumerate().skip(3) {
            let dh = (h - base).abs();
            assert!(
                dh <= 1.0,
                "theme={theme:?} frame={idx}: status bar height drifted by dh={dh:.2} ({h:.2} vs {base:.2})"
            );
        }
        app.stop_embedded_mcp_server();
    }
}

#[test]
fn clicking_bottom_status_bar_mcp_pill_toggles_local_server_cleanly() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    assert!(
        !app.is_mcp_server_running(),
        "fresh app must launch with MCP server stopped by default"
    );
    assert_eq!(
        app.status_bar_snapshot().mcp_state,
        StatusBarMcpPillState::Off
    );
    assert_eq!(app.mcp_telemetry_snapshot().active_config, None);
    app.configure_mcp_prefs_headless("127.0.0.1", 0, None);
    let mut time = 1.0_f64;

    let run_bar = |app: &mut ChipCutterApp, events: Vec<egui::Event>, t: &mut f64| {
        *t += 0.05;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                app.draw_bottom_status_bar(ui);
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out.textures_delta.clear();
        collect_texts(&out.shapes)
    };

    // Initial state: MCP: Off
    let texts_initial = run_bar(&mut app, Vec::new(), &mut time);
    assert!(!app.is_mcp_server_running());
    let off_pos = texts_initial
        .iter()
        .find(|(t, _)| t == "MCP: Off")
        .expect("status bar must render 'MCP: Off' pill initially")
        .1
        .center();

    // First click: starts embedded MCP server on loopback
    let _ = run_bar(&mut app, click_at(off_pos), &mut time);
    assert!(
        app.is_mcp_server_running(),
        "clicking MCP: Off in local mode must start embedded MCP server"
    );
    let bound_port = app
        .mcp_bound_addr()
        .expect("running server must have bound address")
        .port();
    let snap_on = app.status_bar_snapshot();
    assert!(matches!(
        snap_on.mcp_state,
        StatusBarMcpPillState::RunningLoopback { port, .. } if port == bound_port
    ));
    let expected_on_label = format!("MCP: 127.0.0.1:{bound_port}");
    assert_eq!(snap_on.mcp_pill_label, expected_on_label);

    let texts_running = run_bar(&mut app, Vec::new(), &mut time);
    let on_pos = texts_running
        .iter()
        .find(|(t, _)| t == &expected_on_label)
        .unwrap_or_else(|| panic!("status bar must render '{expected_on_label}' when running"))
        .1
        .center();

    // Second click: stops embedded MCP server cleanly
    let _ = run_bar(&mut app, click_at(on_pos), &mut time);
    assert!(
        !app.is_mcp_server_running(),
        "second click on status bar MCP pill must stop embedded MCP server"
    );
    let snap_off = app.status_bar_snapshot();
    assert_eq!(snap_off.mcp_state, StatusBarMcpPillState::Off);
    assert_eq!(snap_off.mcp_pill_label, "MCP: Off");

    let texts_after_stop = run_bar(&mut app, Vec::new(), &mut time);
    assert!(
        texts_after_stop.iter().any(|(t, _)| t == "MCP: Off"),
        "status bar must return to 'MCP: Off' after stopping"
    );
}

#[test]
fn clicking_bottom_status_bar_mcp_pill_in_network_mode_without_token_opens_settings() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    app.configure_mcp_prefs_headless("0.0.0.0", 0, None);
    let mut time = 1.0_f64;

    let run_bar = |app: &mut ChipCutterApp, events: Vec<egui::Event>, t: &mut f64| {
        *t += 0.05;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                app.draw_bottom_status_bar(ui);
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out.textures_delta.clear();
        collect_texts(&out.shapes)
    };

    let texts = run_bar(&mut app, Vec::new(), &mut time);
    let pill_pos = texts
        .iter()
        .find(|(t, _)| t == "MCP: Off")
        .expect("expected 'MCP: Off' pill in network mode before click")
        .1
        .center();

    // Click while configured for 0.0.0.0 with no bearer token: MUST NOT start, MUST open MCP Settings!
    let _ = run_bar(&mut app, click_at(pill_pos), &mut time);
    assert!(
        !app.is_mcp_server_running(),
        "must NEVER start unauthenticated network MCP listener"
    );
    assert_eq!(
        app.status_bar_snapshot().mcp_state,
        StatusBarMcpPillState::Off
    );
    assert!(
        app.is_settings_modal_open_on(SettingsSection::McpServer),
        "must open Application Settings directly to MCP Server section so user can configure a bearer token"
    );
}

#[test]
fn opening_sample_or_project_resets_isometric_camera_and_frames_model_stock_and_fixtures() {
    use chip_demos::SampleId;
    use chip_gui::camera::{CadCamera, OrbitMode, StandardView};
    use chip_math::DVec3;
    use chip_project::{
        TempExtractGuard, create_private_temp_extract_dir, is_builtin_sample_uri, validate_project,
    };

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let viewport_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));

    // Perturb camera far away from default isometric view (orbit, pan, zoom) in FreeTrackball mode.
    app.camera_mut().set_orbit_mode(OrbitMode::FreeTrackball);
    app.camera_mut().orbit_pixels(egui::vec2(240.0, -180.0));
    app.camera_mut()
        .pan_pixels(egui::vec2(-320.0, 210.0), 800.0);
    app.camera_mut()
        .zoom_at_cursor(4.2, Some(viewport_rect.center()), viewport_rect);
    let perturbed_target = app.camera().target_mm;
    let (_, perturbed_fwd, _, _) = app.camera().basis();

    // 1. Load built-in sample with synthetic part + raw stock + enabled imported fixture.
    app.load_catalog_sample_headless(&ctx, SampleId::ReachMeasureBosses)
        .expect("ReachMeasureBosses sample should load cleanly");
    assert_eq!(
        app.loaded_fixture_model_count(),
        1,
        "preloaded 31-step-stop-fixture.stl must be loaded in memory"
    );
    assert!(
        app.project()
            .models
            .iter()
            .all(|m| is_builtin_sample_uri(&m.path)),
        "in-memory built-in sample models must carry builtin://sample/... URIs: {:?}",
        app.project().models
    );

    let ws_bounds = app
        .compute_active_workspace_bounds_world()
        .expect("workspace bounds must be valid after sample load");
    let part_aabb = app.effective_cad_doc_and_rev().unwrap().0.aabb_mm;
    assert!(
        ws_bounds.size().length() > part_aabb.size().length() + 1.0,
        "workspace bounds ({ws_bounds:?}) must expand beyond part alone ({part_aabb:?}) to include stock and enabled fixtures"
    );

    // Camera must snap to StandardView::Isometric (matching reference iso basis) and not keep prior view.
    let mut ref_cam = CadCamera {
        turntable_frame: app.camera().turntable_frame,
        ..CadCamera::default()
    };
    ref_cam.set_standard_view(StandardView::Isometric);
    let (_, ref_fwd, ref_right, ref_up) = ref_cam.basis();
    let (_, cur_fwd, cur_right, cur_up) = app.camera().basis();
    assert!(
        (cur_fwd - ref_fwd).length() < 1e-6
            && (cur_right - ref_right).length() < 1e-6
            && (cur_up - ref_up).length() < 1e-6,
        "camera basis must reset cleanly to StandardView::Isometric even from FreeTrackball mode"
    );
    assert!(
        (cur_fwd - perturbed_fwd).length() > 0.1
            || (app.camera().target_mm - perturbed_target).length() > 1.0,
        "camera must not carry over prior perturbed view"
    );
    assert!(
        (app.camera().target_mm - ws_bounds.center()).length() < 1e-6,
        "camera target must center on combined workspace bounds"
    );
    for x in [ws_bounds.min.x, ws_bounds.max.x] {
        for y in [ws_bounds.min.y, ws_bounds.max.y] {
            for z in [ws_bounds.min.z, ws_bounds.max.z] {
                let pt = app
                    .camera()
                    .project_world_to_screen(DVec3::new(x, y, z), viewport_rect)
                    .expect("workspace corner must project in front of camera");
                assert!(
                    viewport_rect.contains(pt),
                    "workspace corner ({x:.1}, {y:.1}, {z:.1}) projected outside viewport: {pt:?}"
                );
            }
        }
    }

    // 2. Save standalone `.chip.toml` to a clean temp dir (no sibling STEP/STL files) and reopen
    //    in a fresh app whose camera has been perturbed again.
    let tmp_dir = create_private_temp_extract_dir("chipcutter_sample_gui_persist").unwrap();
    let _guard = TempExtractGuard::new(tmp_dir.clone());
    let saved_path = tmp_dir.join("reach_sample.chip.toml");
    app.save_project_headless(&saved_path)
        .expect("saving built-in sample .chip.toml should succeed");

    let mut fresh_app = ChipCutterApp::new_headless(&ctx);
    fresh_app
        .camera_mut()
        .orbit_pixels(egui::vec2(-190.0, 140.0));
    fresh_app
        .camera_mut()
        .pan_pixels(egui::vec2(260.0, -180.0), 800.0);
    fresh_app
        .camera_mut()
        .zoom_at_cursor(0.25, Some(viewport_rect.center()), viewport_rect);

    fresh_app
        .open_project_headless(&saved_path)
        .expect("reopening saved built-in sample .chip.toml should succeed");
    assert!(fresh_app.effective_cad_doc_and_rev().is_some());
    assert_eq!(fresh_app.loaded_fixture_model_count(), 1);
    let val = validate_project(
        fresh_app.project(),
        Some(&tmp_dir),
        fresh_app.effective_cad_doc_and_rev().map(|(d, _)| d),
    );
    assert!(
        val.is_valid(),
        "reopened built-in sample project must validate with 0 errors: {:?}",
        val.diagnostics
    );

    let reopened_bounds = fresh_app
        .compute_active_workspace_bounds_world()
        .expect("reopened project workspace bounds must be valid");
    assert!(
        (fresh_app.camera().target_mm - reopened_bounds.center()).length() < 1e-6,
        "reopening saved project must reset and fit isometric camera to workspace bounds"
    );

    // 3. Associative ReloadRebind (when a model is already loaded) MUST preserve user orbit/pan/zoom!
    let (v1_step, v2_step) = chip_fixtures::sample_revised_part_pair_step().unwrap();
    let v1_path = tmp_dir.join("rev_v1.step");
    let v2_path = tmp_dir.join("rev_v2.step");
    std::fs::write(&v1_path, v1_step.as_bytes()).unwrap();
    std::fs::write(&v2_path, v2_step.as_bytes()).unwrap();
    fresh_app
        .import_step_headless(&v1_path)
        .expect("v1 STEP import should succeed");
    fresh_app
        .camera_mut()
        .orbit_pixels(egui::vec2(145.0, -75.0));
    fresh_app
        .camera_mut()
        .pan_pixels(egui::vec2(80.0, -40.0), 800.0);
    let before_rebind_target = fresh_app.camera().target_mm;
    let before_rebind_yaw = fresh_app.camera().yaw_rad;
    let before_rebind_pitch = fresh_app.camera().pitch_rad;
    let before_rebind_dist = fresh_app.camera().distance_mm;

    fresh_app
        .replace_step_with_rebind_headless(&v2_path)
        .expect("ReloadRebind should succeed");
    assert!(
        (fresh_app.camera().target_mm - before_rebind_target).length() < 1e-9
            && (fresh_app.camera().yaw_rad - before_rebind_yaw).abs() < 1e-9
            && (fresh_app.camera().pitch_rad - before_rebind_pitch).abs() < 1e-9
            && (fresh_app.camera().distance_mm - before_rebind_dist).abs() < 1e-9,
        "associative ReloadRebind must preserve user orbit/pan/zoom"
    );
}

fn send_mcp_http(
    addr: SocketAddr,
    method: &str,
    host_header: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5))
        .expect("connect to embedded GUI MCP HTTP server");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let mut req = format!(
        "{method} /mcp HTTP/1.1\r\nHost: {host_header}\r\nContent-Length: {}\r\nConnection: close\r\n",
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

fn extract_mcp_session_id(head: &str) -> Option<String> {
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
fn status_bar_connected_agent_indicator_lifecycle_and_30_frame_dark_light_stability() {
    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut app = ChipCutterApp::new_headless(&ctx);
        app.configure_mcp_prefs_headless("127.0.0.1", 0, None);

        let mut heights = Vec::with_capacity(30);
        let mut sid_a = String::new();
        let mut sid_b = String::new();

        for frame in 0..30 {
            match frame {
                5 => {
                    assert!(app.toggle_mcp_server_from_status_bar(&ctx));
                    let snap = app.status_bar_snapshot();
                    assert_eq!(snap.connected_agent_count, 0);
                    assert!(snap.mcp_state.is_listening());
                }
                10 => {
                    let addr = app.mcp_bound_addr().expect("running bound addr");
                    let host = format!("127.0.0.1:{}", addr.port());
                    let body = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 1,
                        "method": "initialize",
                        "params": {
                            "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                            "clientInfo": {
                                "name": "  Antigravity\r\n\t\u{202E}✓☑Agent  ",
                                "version": "3.1\t▾"
                            }
                        }
                    })
                    .to_string();
                    let (st, head, _) = send_mcp_http(
                        addr,
                        "POST",
                        &host,
                        &[("Content-Type", "application/json")],
                        &body,
                    );
                    assert_eq!(st, 200);
                    sid_a = extract_mcp_session_id(&head).expect("session A id");

                    let snap = app.status_bar_snapshot();
                    assert_eq!(snap.connected_agent_count, 1);
                    assert!(snap.mcp_state.is_connected());
                    assert!(snap.mcp_pill_label.is_ascii());
                    assert_eq!(
                        snap.mcp_pill_label,
                        format!("MCP: Antigravity Agent ({})", addr.port())
                    );
                    assert!(snap.mcp_tooltip.contains("Antigravity Agent 3.1"));
                    assert!(!snap.mcp_tooltip.contains('✓'));
                    assert!(!snap.mcp_tooltip.contains('\u{202E}'));
                }
                15 => {
                    let addr = app.mcp_bound_addr().expect("running bound addr");
                    let host = format!("127.0.0.1:{}", addr.port());
                    let body = serde_json::json!({
                        "jsonrpc": "2.0",
                        "id": 2,
                        "method": "initialize",
                        "params": {
                            "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
                            "clientInfo": { "name": "SecondBot", "version": "1.0" }
                        }
                    })
                    .to_string();
                    let (st, head, _) = send_mcp_http(
                        addr,
                        "POST",
                        &host,
                        &[("Content-Type", "application/json")],
                        &body,
                    );
                    assert_eq!(st, 200);
                    sid_b = extract_mcp_session_id(&head).expect("session B id");

                    let snap = app.status_bar_snapshot();
                    assert_eq!(snap.connected_agent_count, 2);
                    assert_eq!(
                        snap.mcp_pill_label,
                        format!("MCP: 2 Agents ({})", addr.port())
                    );
                }
                20 => {
                    let addr = app.mcp_bound_addr().expect("running bound addr");
                    let host = format!("127.0.0.1:{}", addr.port());
                    let (st_a, _, _) = send_mcp_http(
                        addr,
                        "DELETE",
                        &host,
                        &[("Mcp-Session-Id", sid_a.as_str())],
                        "",
                    );
                    assert_eq!(st_a, 204);
                    let (st_b, _, _) = send_mcp_http(
                        addr,
                        "DELETE",
                        &host,
                        &[("Mcp-Session-Id", sid_b.as_str())],
                        "",
                    );
                    assert_eq!(st_b, 204);

                    let snap = app.status_bar_snapshot();
                    assert!(app.is_mcp_server_running());
                    assert_eq!(snap.connected_agent_count, 0);
                    assert!(snap.mcp_state.is_listening());
                    assert_eq!(
                        snap.mcp_pill_label,
                        format!("MCP: 127.0.0.1:{}", addr.port())
                    );
                }
                25 => {
                    assert!(!app.toggle_mcp_server_from_status_bar(&ctx));
                    assert_eq!(app.status_bar_snapshot().mcp_pill_label, "MCP: Off");
                }
                _ => {}
            }

            let mut central_bottom = 0.0_f32;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 800.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    app.draw_bottom_status_bar(ui);
                    let resp = egui::CentralPanel::default().show(ui, |_ui| {});
                    central_bottom = resp.response.rect.bottom();
                },
            );
            out.textures_delta.clear();
            heights.push(800.0 - central_bottom);
        }

        let base = heights[2];
        assert!(
            (base - STATUS_BAR_HEIGHT).abs() <= 2.0,
            "theme={theme:?}: expected status bar height near {STATUS_BAR_HEIGHT}, got {base}"
        );
        for (idx, &h) in heights.iter().enumerate().skip(3) {
            let dh = (h - base).abs();
            assert!(
                dh <= 1.0,
                "theme={theme:?} frame={idx}: status bar drifted across connected-agent states by dh={dh:.2} ({h:.2} vs {base:.2})"
            );
        }
        app.stop_embedded_mcp_server();
    }
}

#[test]
fn status_bar_connected_agent_idle_ttl_and_network_bearer_non_leakage() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let secret_token = chip_mcp::generate_bearer_token();
    let bound = app
        .start_embedded_mcp_server_with_idle_ttl(
            &ctx,
            "0.0.0.0",
            0,
            Some(secret_token.clone()),
            Duration::from_millis(120),
        )
        .expect("start authenticated network MCP server");
    let connect_addr = SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let host_hdr = format!("192.168.1.42:{}", bound.port());
    let auth_hdr = format!("Bearer {secret_token}");

    let init_body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": chip_mcp::MCP_PROTOCOL_VERSION,
            "clientInfo": { "name": "ShopFloorAgent", "version": "1.2" }
        }
    })
    .to_string();
    let (st, _, _) = send_mcp_http(
        connect_addr,
        "POST",
        &host_hdr,
        &[
            ("Content-Type", "application/json"),
            ("Authorization", auth_hdr.as_str()),
        ],
        &init_body,
    );
    assert_eq!(st, 200);

    let snap_connected = app.status_bar_snapshot();
    assert_eq!(snap_connected.connected_agent_count, 1);
    assert!(matches!(
        snap_connected.mcp_state,
        StatusBarMcpPillState::ConnectedAgents {
            is_network_auth: true,
            ..
        }
    ));
    assert_eq!(
        snap_connected.mcp_pill_label,
        format!("MCP: ShopFloorAgent ({}) [Auth]", bound.port())
    );
    assert!(snap_connected.mcp_tooltip.contains("Bearer auth active"));

    let token_prefix = &secret_token[..16];
    assert!(!snap_connected.mcp_pill_label.contains(&secret_token));
    assert!(!snap_connected.mcp_pill_label.contains(token_prefix));
    assert!(!snap_connected.mcp_tooltip.contains(&secret_token));
    assert!(!snap_connected.mcp_tooltip.contains(token_prefix));

    // Render a frame and verify neither rendered text nor session snapshot leaks the token.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 800.0),
            )),
            time: Some(0.5),
            ..Default::default()
        },
        |ui| {
            app.draw_bottom_status_bar(ui);
            egui::CentralPanel::default().show(ui, |_ui| {});
        },
    );
    out.textures_delta.clear();
    let texts = collect_texts(&out.shapes);
    assert!(
        texts
            .iter()
            .any(|(t, _)| t == &snap_connected.mcp_pill_label)
    );
    for (t, _) in &texts {
        assert!(!t.contains(&secret_token) && !t.contains(token_prefix));
    }

    // Wait past idle TTL and verify status bar reverts cleanly to listening [Auth] while running.
    std::thread::sleep(Duration::from_millis(200));
    let snap_reverted = app.status_bar_snapshot();
    assert!(app.is_mcp_server_running());
    assert_eq!(snap_reverted.connected_agent_count, 0);
    assert!(matches!(
        snap_reverted.mcp_state,
        StatusBarMcpPillState::RunningNetwork { port, .. } if port == bound.port()
    ));
    assert_eq!(
        snap_reverted.mcp_pill_label,
        format!("MCP: 0.0.0.0:{} [Auth]", bound.port())
    );
    assert!(!snap_reverted.mcp_tooltip.contains(&secret_token));
    assert!(!snap_reverted.mcp_tooltip.contains(token_prefix));

    app.stop_embedded_mcp_server();
}

#[test]
fn viewport_stock_heatmap_legend_is_stable_across_30_frames_and_modes_in_dark_and_light() {
    use std::sync::Arc;

    use chip_cam::{
        BoxAnchor27, MotionRole, Operation, OperationKind, Setup, StockConfig, ToolpathBuilder,
        WcsOriginMode, WorkOffsetSlot,
    };
    use chip_gui::panels::simulation::SimStockDisplayMode;
    use chip_math::{DVec3, DisplayUnit, ParamLength};
    use chip_project::{ProjectDocument, ToolpathCache, compute_operation_input_hash};
    use chip_sim::{
        MachineKinematicsConfig, SetupSimulationInput, SimOperationInput, SimResolution,
        SimVerificationConfig, run_setup_simulation,
    };

    let stl = chip_fixtures::sample_sculpted_dome_stl_bytes();
    let doc = Arc::new(
        chip_cad::load_mesh_cad_document("dome.stl", &stl, &chip_cad::MeshImportOptions::default())
            .unwrap(),
    );
    let lib = chip_tools::default_starter_tool_library();
    let ball_6mm = lib.tools[3].clone();

    let mut project = ProjectDocument::new("Heatmap Stability Project");
    project.tools = lib.tools.clone();
    let mut setup = Setup::new("setup_1", "Dome Finish", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(120.0),
        height_z: ParamLength::from_mm(40.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    let mut op = Operation::new("op_1", "Ball Pass", OperationKind::Parallel3D);
    op.tool_id = Some(ball_6mm.id.clone());
    setup.operations.push(op);
    project.setups = vec![setup];

    let mut b = ToolpathBuilder::new("op_1");
    b.rapid_to(DVec3::new(-30.0, 0.0, 15.0));
    b.linear_to(DVec3::new(-30.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(30.0, 0.0, -2.0), 600.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(30.0, 0.0, 15.0));
    let tp = Arc::new(b.finish());

    let mut cache = ToolpathCache::new(16);
    let hk = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    cache.insert("op_1".to_string(), hk, Arc::clone(&tp));

    let resolved = project.setups[0]
        .resolve(&doc, DisplayUnit::Millimeter)
        .unwrap();
    let sim = Arc::new(
        run_setup_simulation(&SetupSimulationInput {
            doc: &doc,
            setup: &resolved,
            target_bodies: &[],
            fixtures: &[],
            operations: &[SimOperationInput {
                op_id: "op_1",
                op_name: "Ball Pass",
                tool: &ball_6mm,
                fallback_spindle_rpm: 12_000.0,
                intentional_edge_break_mm: 0.0,
                toolpath: &tp,
                source_provenance: None,
            }],
            resolution: SimResolution::Standard,
            kinematics: MachineKinematicsConfig::default(),
            verify_config: SimVerificationConfig::default(),
            initial_stock: None,
            initial_raw_volume_mm3: None,
            carried_over_from_setup: None,
            cancel: None,
            ..SetupSimulationInput::new(&doc, &resolved, &[])
        })
        .unwrap(),
    );

    let schedule: [SimStockDisplayMode; 30] = [
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::ErrorHeatmap,
        SimStockDisplayMode::CuttingSpeedHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
        SimStockDisplayMode::FinishEstimateHeatmap,
    ];

    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut app = ChipCutterApp::new_headless(&ctx);
        app.install_headless_scene(project.clone(), Arc::clone(&doc), 1, cache.clone(), 0);
        app.sim_panel_mut()
            .install_headless_result(0, Arc::clone(&sim));

        let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 560.0));
        let mut legend_rects = Vec::with_capacity(30);

        for (frame, &mode) in schedule.iter().enumerate() {
            app.set_sim_stock_display_mode_headless(mode);
            let mut painted_rect = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 860.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    egui::Panel::bottom("sim_timeline_test_pane")
                        .exact_size(280.0)
                        .show(ui, |ui| {
                            app.draw_sim_panel_headless(ui);
                        });
                    egui::CentralPanel::default().show(ui, |ui| {
                        painted_rect = app.draw_sim_heatmap_legend_headless(ui, vp_rect);
                    });
                },
            );
            out.textures_delta.clear();
            let r = painted_rect.expect("floating heatmap legend pill must paint in heatmap mode");
            let texts = collect_texts(&out.shapes);
            let expected_title = match mode {
                SimStockDisplayMode::ErrorHeatmap => "Error Deviation Heatmap",
                SimStockDisplayMode::CuttingSpeedHeatmap => "Cutting-Speed Heatmap",
                SimStockDisplayMode::FinishEstimateHeatmap => "Finish-Estimate Heatmap",
                _ => unreachable!(),
            };
            assert!(
                texts.iter().any(|(t, _)| t.contains(expected_title)),
                "theme={theme:?} frame={frame}: expected legend title '{expected_title}'"
            );
            legend_rects.push(r);
        }

        let base = legend_rects[2];
        for (idx, r) in legend_rects.iter().enumerate().skip(3) {
            let dx = (r.min.x - base.min.x).abs();
            let dy = (r.min.y - base.min.y).abs();
            let dw = (r.width() - base.width()).abs();
            let dh = (r.height() - base.height()).abs();
            assert!(
                dx <= 1.0 && dy <= 1.0 && dw <= 1.0 && dh <= 1.0,
                "theme={theme:?} frame={idx}: heatmap legend drifted dx={dx:.2} dy={dy:.2} dw={dw:.2} dh={dh:.2}"
            );
        }
    }
}
