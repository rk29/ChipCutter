#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Phase 37 (M144) integration tests:
//! - Sample Projects Gallery (`7.1`): 30-frame Dark/Light outer-rect stability (`<= 1.0 px`) across
//!   category switches, search queries, 0-match empty state, filter reset, and lazy per-card
//!   thumbnail texture decoding for every built-in `SAMPLE_CATALOG` entry.
//! - Persistent Bottom Status Bar (`7.4`): 30-frame Dark/Light height stability (`<= 1.0 px`),
//!   real egui pointer-click MCP server start/stop lifecycle, and mandatory non-loopback
//!   bearer-token redirect to `Application Settings -> MCP Server`.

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
