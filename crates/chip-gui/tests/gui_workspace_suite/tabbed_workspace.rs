//! Tabbed workspace, zero-tab Welcome View, unsaved-close guard, background polling, and MCP
//! multi-tab state tests (`p47-m3`).

use std::{path::Path, time::Duration};

use chip_fixtures::sample_machined_plate_step;
use chip_gui::{
    app::{ChipCutterApp, tab_bar::PROJECT_TAB_BAR_HEIGHT, tabs::PendingCloseKind},
    panels::{
        InspectorFocus,
        command_palette::CommandId,
        welcome_gallery::{SampleId, WelcomeGalleryAction},
    },
    prefs::UserPreferences,
    theme::{AppTheme, apply_theme},
};
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};
use serde_json::{Value, json};

use crate::common::{
    BANNED_UNICODE_GLYPHS, assert_heights_stable, assert_no_banned_glyphs, assert_rects_stable,
    post_mcp_jsonrpc, pump_frame,
};

fn measure_top_bars_height(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    time: f64,
) -> (f32, Vec<(String, egui::Rect)>) {
    let mut central_top = 0.0_f32;
    let texts = pump_frame(ctx, egui::vec2(1280.0, 860.0), time, Vec::new(), |ui| {
        app.render_headless_top_bars(ui);
        let resp = egui::CentralPanel::default().show(ui, |_| {});
        central_top = resp.response.rect.top();
    });
    (central_top, texts)
}

#[test]
fn zero_tab_startup_renders_embedded_welcome_view_and_deserializes_legacy_prefs() {
    let legacy_toml = r#"
theme = "dark"
show_welcome_on_startup = false
"#;
    let parsed: UserPreferences = toml::from_str(legacy_toml)
        .expect("legacy prefs.toml with show_welcome_on_startup must parse");
    assert!(!parsed.show_welcome_on_startup);

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    assert!(app.is_welcome_view());
    assert_eq!(app.tab_count(), 0);
    assert_eq!(app.active_tab_id(), None);
    assert!(app.tab_summaries().is_empty());

    for cmd in [
        CommandId::Undo,
        CommandId::Redo,
        CommandId::SaveProject,
        CommandId::GenerateActiveSetup,
        CommandId::CloseTab,
        CommandId::CloseAllTabs,
    ] {
        app.run_palette_command(cmd, &ctx);
    }
    assert!(app.is_welcome_view());
    assert_eq!(app.tab_count(), 0);

    let texts = pump_frame(&ctx, egui::vec2(1280.0, 860.0), 0.1, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    assert_no_banned_glyphs(&texts, "zero-tab Welcome View");
    assert!(
        texts.iter().any(|(t, _)| t.contains("New Blank Project")),
        "embedded Welcome View must show New Blank Project action"
    );
    assert!(
        texts.iter().any(|(t, _)| t.contains("Open Project")),
        "embedded Welcome View must show Open Project action"
    );
    assert!(
        texts
            .iter()
            .any(|(t, _)| t.contains("Quick-Launch Featured Demos")),
        "embedded Welcome View must show Quick-Launch Featured Demos section"
    );
    assert!(
        !texts
            .iter()
            .any(|(t, _)| t.contains("Show Welcome") || t.contains("Continue to Workspace")),
        "eliminated Welcome dialog modal checkboxes/dismiss button must not render"
    );

    let (top_without_tabs, _) = measure_top_bars_height(&ctx, &mut app, 0.2);
    app.open_new_blank_tab("Check Tab Bar");
    let (top_with_tabs, _) = measure_top_bars_height(&ctx, &mut app, 0.3);
    let delta_h = top_with_tabs - top_without_tabs;
    assert!(
        (delta_h - PROJECT_TAB_BAR_HEIGHT).abs() <= 2.0,
        "top project tab bar must be hidden at 0 tabs and appear with height ~{PROJECT_TAB_BAR_HEIGHT} at 1 tab (got delta {delta_h:.2})"
    );
}

#[test]
fn welcome_actions_open_first_tab_and_duplicate_canonical_path_focuses_existing_tab() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    assert!(app.is_welcome_view());

    app.trigger_welcome_action_headless(WelcomeGalleryAction::NewProject, &ctx);
    assert!(!app.is_welcome_view());
    assert_eq!(app.tab_count(), 1);
    let first_tab = app.active_tab_id().expect("first tab active");

    app.trigger_welcome_action_headless(WelcomeGalleryAction::StartPure2dSketchJob, &ctx);
    assert_eq!(app.tab_count(), 2);
    let second_tab = app.active_tab_id().expect("second tab active");
    assert_ne!(second_tab, first_tab);

    let tmp = create_private_temp_extract_dir("p47_m3_dup_path").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let proj_path = tmp.join("bracket.chip.toml");
    let proj = ProjectDocument::new("Bracket Alpha");
    proj.save_to_path(&proj_path).unwrap();

    app.open_any_path_headless(&proj_path, &ctx);
    assert_eq!(app.tab_count(), 3);
    let bracket_tab = app.active_tab_id().expect("bracket tab active");
    assert_eq!(app.project().project_name, "Bracket Alpha");

    assert!(app.switch_to_tab(first_tab));
    assert_eq!(app.active_tab_id(), Some(first_tab));

    let non_normalized = tmp.join(".").join("bracket.chip.toml");
    app.open_any_path_headless(&non_normalized, &ctx);
    assert_eq!(
        app.tab_count(),
        3,
        "opening an already-open canonical path must NOT create a duplicate tab"
    );
    assert_eq!(
        app.active_tab_id(),
        Some(bracket_tab),
        "opening an already-open canonical path must focus the existing tab"
    );
}

#[test]
fn multi_tab_isolation_cad_revisions_theme_sync_and_bundle_drop_cleanup() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);

    let tmp = create_private_temp_extract_dir("p47_m3_isolation").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let step_path = tmp.join("plate.step");
    std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();

    let tab_a = app.open_new_blank_tab("Job Alpha");
    app.import_step_headless(&step_path).unwrap();
    let rev_a = app.effective_cad_doc_and_rev().expect("Tab A CAD loaded").1;
    app.record_project_rename_edit("Rename A", "Job Alpha Rev 1".to_string());
    app.camera_mut().distance_mm = 420.0;
    app.set_inspector_focus(InspectorFocus::Project);
    assert!(app.has_unsaved_changes());
    assert_eq!(app.undo_len(), 1);

    let tab_b = app.open_new_blank_tab("Job Beta");
    assert_ne!(tab_a, tab_b);
    assert!(!app.has_unsaved_changes(), "fresh Tab B must be clean");
    assert_eq!(app.undo_len(), 0);
    app.import_step_headless(&step_path).unwrap();
    let rev_b = app.effective_cad_doc_and_rev().expect("Tab B CAD loaded").1;
    assert!(
        rev_b > rev_a,
        "cross-tab CAD revisions must be globally monotonic ({rev_b} > {rev_a}) to prevent GPU aliasing"
    );
    app.camera_mut().distance_mm = 180.0;

    app.set_theme(&ctx, AppTheme::Light);
    assert_eq!(app.highlight().theme, AppTheme::Light);
    assert!(app.switch_to_tab(tab_a));
    assert_eq!(app.highlight().theme, AppTheme::Light);

    assert_eq!(app.project().project_name, "Job Alpha Rev 1");
    assert!(app.has_unsaved_changes());
    assert_eq!(app.undo_len(), 1);
    assert!((app.camera().distance_mm - 420.0).abs() < 1e-6);

    assert!(app.undo_headless());
    assert_eq!(app.project().project_name, "Job Alpha");
    assert!(app.switch_to_tab(tab_b));
    assert_eq!(app.project().project_name, "Job Beta");
    assert!((app.camera().distance_mm - 180.0).abs() < 1e-6);

    let chipz_path = tmp.join("portable.chipz");
    app.export_chipz_summary_headless(&chipz_path, true)
        .expect("export portable .chipz");
    app.open_chipz_async_headless(&chipz_path, &ctx);
    assert_eq!(app.tab_count(), 3);
    let chipz_tab = app.active_tab_id().expect("chipz tab active");
    assert_ne!(chipz_tab, tab_b);

    let extracted_dir = app
        .active_project_dir_headless()
        .expect("chipz tab must have bundle extract dir")
        .to_path_buf();
    assert!(
        extracted_dir.is_dir(),
        "extracted bundle dir must exist while tab is open"
    );

    app.request_close_tab(chipz_tab);
    assert_eq!(app.tab_count(), 2);
    assert!(
        !extracted_dir.exists(),
        "closing a .chipz tab must remove its owned bundle_extract_dir on Drop: {}",
        extracted_dir.display()
    );
}

#[test]
fn unsaved_close_guard_state_machine_and_final_tab_return_to_welcome_view() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);

    let tmp = create_private_temp_extract_dir("p47_m3_close_guard").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());

    let clean_only = app.open_new_blank_tab("Clean Only");
    assert_eq!(app.tab_count(), 1);
    app.request_close_tab(clean_only);
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert_eq!(app.active_tab_id(), None);
    assert!(app.pending_close_action().is_none());

    let tab_1 = app.open_new_blank_tab("Dirty Save");
    app.record_project_rename_edit("Rename", "Dirty Save Edited".to_string());
    assert!(app.has_unsaved_changes());

    app.request_close_tab(tab_1);
    let pending = app
        .pending_close_action()
        .expect("closing dirty tab must trigger PendingCloseAction");
    assert_eq!(pending.kind, PendingCloseKind::CloseTab);
    assert_eq!(pending.current_tab_id, tab_1);

    app.resolve_pending_close_cancel();
    assert!(app.pending_close_action().is_none());
    assert_eq!(app.tab_count(), 1);

    let save_path = tmp.join("saved_on_close.chip.toml");
    app.request_close_tab(tab_1);
    assert!(app.resolve_pending_close_save_to_path(Some(&save_path), &ctx));
    assert!(save_path.is_file());
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert!(app.pending_close_action().is_none());

    let d1 = app.open_new_blank_tab("Dirty 1");
    app.record_project_rename_edit("Edit D1", "Dirty 1 Mod".to_string());
    let _c1 = app.open_new_blank_tab("Clean 1");
    let d2 = app.open_new_blank_tab("Dirty 2");
    app.record_project_rename_edit("Edit D2", "Dirty 2 Mod".to_string());
    assert_eq!(app.tab_count(), 3);
    assert_eq!(app.dirty_tab_count(), 2);

    app.request_close_all_tabs();
    assert_eq!(app.tab_count(), 3);
    assert_eq!(app.dirty_tab_count(), 2);
    let pending_all = app
        .pending_close_action()
        .expect("Close All with dirty tabs must prompt");
    assert_eq!(pending_all.kind, PendingCloseKind::CloseAllTabs);
    assert_eq!(pending_all.current_tab_id, d1);
    assert_eq!(
        app.active_tab_id(),
        Some(d1),
        "prompt must focus the dirty tab being confirmed"
    );

    app.resolve_pending_close_discard_all(&ctx);
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert!(app.pending_close_action().is_none());

    let keep = app.open_new_blank_tab("Keep Me");
    let dirty_sib = app.open_new_blank_tab("Dirty Sib");
    app.record_project_rename_edit("Edit Sib", "Dirty Sib Mod".to_string());
    let _clean_sib = app.open_new_blank_tab("Clean Sib");
    assert_eq!(app.tab_count(), 3);

    app.request_close_other_tabs(keep);
    assert_eq!(app.tab_count(), 3);
    let pending_other = app
        .pending_close_action()
        .expect("dirty sibling must prompt");
    assert_eq!(
        pending_other.kind,
        PendingCloseKind::CloseOtherTabs { keep_id: keep }
    );
    assert_eq!(pending_other.current_tab_id, dirty_sib);
    app.resolve_pending_close_discard(&ctx);
    assert_eq!(app.tab_count(), 1);
    assert_eq!(app.active_tab_id(), Some(keep));
    assert_ne!(d2, keep);
}

#[test]
fn background_jobs_poll_inactive_tabs_without_stealing_focus() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);

    app.trigger_welcome_action_headless(
        WelcomeGalleryAction::LoadSample(SampleId::Pure2dRouterPanel),
        &ctx,
    );
    let tab_a = app.active_tab_id().expect("Tab A open");
    assert_eq!(app.tab_count(), 1);

    let tab_b = app.open_new_blank_tab("Active Focus Tab");
    app.camera_mut().distance_mm = 777.0;
    assert_eq!(app.active_tab_id(), Some(tab_b));

    assert!(app.switch_to_tab(tab_a));
    app.run_palette_command(CommandId::GenerateActiveSetup, &ctx);
    assert!(app.switch_to_tab(tab_b));
    assert_eq!(app.active_tab_id(), Some(tab_b));

    for _ in 0..200 {
        app.poll_background_jobs_headless(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }

    assert_eq!(app.active_tab_id(), Some(tab_b));
    assert!((app.camera().distance_mm - 777.0).abs() < 1e-6);

    assert!(app.switch_to_tab(tab_a));
    assert!(
        app.toolpath_cache()
            .get_for_operation(app.project(), 0, 0, 0)
            .is_some(),
        "inactive Tab A must have received its completed background toolpaths"
    );
}

#[test]
fn embedded_mcp_reports_zero_tab_welcome_state_and_multi_tab_metadata() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    app.configure_mcp_prefs_headless("127.0.0.1", 0, None);
    let cfg = app.mcp_http_config_from_prefs();
    let addr = app
        .start_embedded_mcp_server(&ctx, cfg)
        .expect("start embedded MCP");

    let run_mcp_call =
        |app: &mut ChipCutterApp, sid: Option<String>, req: Value| -> (Option<String>, Value) {
            let handle = std::thread::spawn(move || post_mcp_jsonrpc(addr, sid.as_deref(), &req));
            let deadline = std::time::Instant::now() + Duration::from_secs(10);
            while !handle.is_finished() && std::time::Instant::now() < deadline {
                app.poll_background_jobs_headless(&ctx);
                app.poll_mcp_requests(&ctx);
                std::thread::sleep(Duration::from_millis(2));
            }
            app.poll_background_jobs_headless(&ctx);
            app.poll_mcp_requests(&ctx);
            handle.join().expect("MCP HTTP thread join")
        };

    let (sid, init_resp) = run_mcp_call(
        &mut app,
        None,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-03-26",
                "capabilities": {},
                "clientInfo": { "name": "tab-test", "version": "1.0" }
            }
        }),
    );
    assert!(
        init_resp.get("result").is_some(),
        "init failed: {init_resp}"
    );

    let (sid, state0) = run_mcp_call(
        &mut app,
        sid,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "gui_get_session_state", "arguments": {} }
        }),
    );
    let parsed0: Value =
        serde_json::from_str(state0["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed0["welcome_view"], json!(true));
    assert!(parsed0["active_tab_id"].is_null());
    assert_eq!(parsed0["tabs"].as_array().map(Vec::len), Some(0));

    let (sid, res0) = run_mcp_call(
        &mut app,
        sid,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "resources/read",
            "params": { "uri": "chipcutter://gui/state" }
        }),
    );
    let res_json0: Value =
        serde_json::from_str(res0["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(res_json0["welcome_view"], json!(true));
    assert_eq!(res_json0["tabs"].as_array().map(Vec::len), Some(0));

    let t1 = app.open_new_blank_tab("MCP Job One");
    app.record_project_rename_edit("Rename", "MCP Job One Dirty".to_string());
    let t2 = app.open_new_blank_tab("MCP Job Two");

    let (_sid, state2) = run_mcp_call(
        &mut app,
        sid,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": { "name": "gui_get_session_state", "arguments": {} }
        }),
    );
    let parsed2: Value =
        serde_json::from_str(state2["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(parsed2["welcome_view"], json!(false));
    assert_eq!(parsed2["active_tab_id"], json!(t2.0));
    let tabs = parsed2["tabs"].as_array().expect("tabs array");
    assert_eq!(tabs.len(), 2);
    assert_eq!(tabs[0]["tab_id"], json!(t1.0));
    assert_eq!(tabs[0]["dirty"], json!(true));
    assert_eq!(tabs[0]["active"], json!(false));
    assert_eq!(tabs[1]["tab_id"], json!(t2.0));
    assert_eq!(tabs[1]["dirty"], json!(false));
    assert_eq!(tabs[1]["active"], json!(true));

    app.stop_embedded_mcp_server();
}

#[test]
fn ten_frame_layout_stability_in_dark_and_light_for_welcome_tab_bar_and_close_modal() {
    for theme in [AppTheme::Dark, AppTheme::Light] {
        // A. Embedded Welcome View (0 tabs): 10-frame layout stability <= 1.0 px + zero banned glyphs.
        {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut app = ChipCutterApp::new_headless_welcome(&ctx);
            app.set_theme(&ctx, theme);
            let mut content_bounds = Vec::with_capacity(10);
            for frame in 0..10 {
                let texts = pump_frame(
                    &ctx,
                    egui::vec2(1280.0, 860.0),
                    frame as f64 * 0.016,
                    Vec::new(),
                    |ui| app.render_headless_workspace_frame(ui),
                );
                assert_no_banned_glyphs(&texts, "Welcome View");
                let bounds = texts
                    .iter()
                    .fold(egui::Rect::NOTHING, |acc, (_, r)| acc.union(*r));
                assert!(
                    bounds.is_positive(),
                    "Welcome View must render visible text"
                );
                content_bounds.push(bounds);
            }
            assert_rects_stable(&content_bounds, 2, &format!("theme={theme:?} Welcome View"));
        }

        // B. Top Project Tab Bar (1 -> 3 -> 6 tabs with dirty marker): fixed height <= 1.0 px drift.
        {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut app = ChipCutterApp::new_headless_welcome(&ctx);
            app.set_theme(&ctx, theme);
            let (top_without_tabs, _) = measure_top_bars_height(&ctx, &mut app, 0.0);

            app.open_new_blank_tab("Alpha Bracket");
            let mut bar_heights = Vec::with_capacity(10);
            for frame in 0..10 {
                if frame == 4 {
                    app.record_project_rename_edit("Edit", "Alpha Bracket Modified".to_string());
                    app.open_new_blank_tab("Beta Housing");
                    app.open_new_blank_tab("Gamma Fixture");
                } else if frame == 7 {
                    for i in 4..=6 {
                        app.open_new_blank_tab(&format!("Long Project Name Tab #{i}"));
                    }
                }
                let (central_top, texts) =
                    measure_top_bars_height(&ctx, &mut app, (frame + 1) as f64 * 0.016);
                assert_no_banned_glyphs(&texts, "Project Tab Bar");
                bar_heights.push(central_top - top_without_tabs);
            }
            let base_h = bar_heights[2];
            assert!(
                (base_h - PROJECT_TAB_BAR_HEIGHT).abs() <= 2.0,
                "theme={theme:?}: expected tab bar height near {PROJECT_TAB_BAR_HEIGHT}, got {base_h}"
            );
            assert_heights_stable(&bar_heights, 2, &format!("theme={theme:?} tab bar"));
        }

        // C. Unsaved-Changes Close Modal (multi-dirty with "Discard All & Close"): 10-frame stability.
        {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut app = ChipCutterApp::new_headless_welcome(&ctx);
            app.set_theme(&ctx, theme);
            app.open_new_blank_tab("Unsaved A");
            app.record_project_rename_edit("Edit A", "Unsaved A*".to_string());
            app.open_new_blank_tab("Unsaved B");
            app.record_project_rename_edit("Edit B", "Unsaved B*".to_string());
            app.request_close_all_tabs();
            assert!(app.pending_close_action().is_some());

            let mut rects = Vec::with_capacity(10);
            for frame in 0..10 {
                let texts = pump_frame(
                    &ctx,
                    egui::vec2(1280.0, 860.0),
                    frame as f64 * 0.016,
                    Vec::new(),
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                );
                assert_no_banned_glyphs(&texts, "Unsaved Close Modal");
                if frame == 5 {
                    assert!(
                        texts.iter().any(|(t, _)| t.contains("Discard All & Close")),
                        "multi-dirty close prompt must show Discard All & Close button"
                    );
                }
                let rect = ctx
                    .memory(|m| m.area_rect(egui::Id::unique("chipcutter_unsaved_close_modal")))
                    .expect("chipcutter_unsaved_close_modal rect");
                rects.push(rect);
            }
            assert_rects_stable(&rects, 2, &format!("theme={theme:?} unsaved close modal"));
        }
    }
}

#[test]
fn new_tab_and_welcome_source_files_contain_zero_banned_unicode_glyphs() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "src/app/tabs.rs",
        "src/app/tab_bar.rs",
        "src/panels/welcome_gallery.rs",
    ] {
        let src = std::fs::read_to_string(manifest_dir.join(rel))
            .unwrap_or_else(|e| panic!("failed to read {rel}: {e}"));
        for &ch in BANNED_UNICODE_GLYPHS {
            assert!(
                !src.contains(ch),
                "{rel} contains banned Unicode glyph '{ch}' (U+{:04X})",
                ch as u32
            );
        }
    }
}
