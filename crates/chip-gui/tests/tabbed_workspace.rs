#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Comprehensive tests for Phase 47 Milestone `p47-m3` (Wave 1C):
//! - Zero-tab startup & embedded main-window Welcome View (no floating Welcome dialog modal).
//! - Multi-tab project isolation (project, selection, undo history, camera, CAD revisions, Drop cleanup).
//! - Duplicate canonical path focus on re-open.
//! - Clean/dirty tab close & `PendingCloseAction` state machine (`Save & Close`, `Discard`,
//!   `Discard All & Close`, `Cancel`), returning cleanly to Welcome View when final tab closes.
//! - Live embedded MCP `gui_get_session_state` & `chipcutter://gui/state` at 0 tabs & multi-tab.
//! - Background job polling across inactive tabs without stealing focus.
//! - 10-frame Dark & Light theme layout stability (`<= 1.0 px`) for embedded Welcome View,
//!   fixed-height top project tab bar, and unsaved-changes close prompt + zero exotic Unicode glyphs.

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

use chip_fixtures::sample_machined_plate_step;
use chip_gui::{
    app::{ChipCutterApp, tab_bar::PROJECT_TAB_BAR_HEIGHT, tabs::PendingCloseKind},
    panels::{
        InspectorFocus,
        command_palette::CommandId,
        welcome_gallery::{SampleProjectId, WelcomeGalleryAction},
    },
    prefs::UserPreferences,
    theme::{AppTheme, apply_theme},
};
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};
use serde_json::{Value, json};

const BANNED_UNICODE_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓'];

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

fn assert_no_banned_glyphs_in_texts(texts: &[(String, egui::Rect)], label: &str) {
    for (txt, _) in texts {
        for &ch in BANNED_UNICODE_GLYPHS {
            assert!(
                !txt.contains(ch),
                "{label}: found banned Unicode glyph '{ch}' (U+{:04X}) in rendered text {txt:?}",
                ch as u32
            );
        }
    }
}

fn post_mcp_jsonrpc(
    addr: SocketAddr,
    session_id: Option<&str>,
    body: &Value,
) -> (Option<String>, Value) {
    let payload = serde_json::to_vec(body).unwrap();
    let mut req = format!(
        "POST /mcp HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if let Some(sid) = session_id {
        req.push_str(&format!("Mcp-Session-Id: {sid}\r\n"));
    }
    req.push_str("Connection: close\r\n\r\n");

    let mut stream = TcpStream::connect(addr).expect("connect embedded MCP");
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream.write_all(req.as_bytes()).unwrap();
    stream.write_all(&payload).unwrap();
    stream.flush().unwrap();

    let mut resp = String::new();
    stream.read_to_string(&mut resp).unwrap();
    let (headers, body_str) = resp
        .split_once("\r\n\r\n")
        .expect("HTTP response header/body separator");
    let mut out_sid = session_id.map(str::to_string);
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':')
            && k.eq_ignore_ascii_case("mcp-session-id")
        {
            out_sid = Some(v.trim().to_string());
        }
    }
    let trimmed = body_str.trim();
    let json_str = if trimmed.starts_with("data:") || trimmed.contains("\ndata:") {
        trimmed
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(str::trim)
            .find(|s| !s.is_empty())
            .unwrap_or(trimmed)
    } else {
        trimmed
    };
    let parsed: Value = serde_json::from_str(json_str)
        .unwrap_or_else(|e| panic!("failed to parse MCP JSON response ({e}): {resp}"));
    (out_sid, parsed)
}

#[test]
fn zero_tab_startup_renders_embedded_welcome_view_and_deserializes_legacy_prefs() {
    // 1. Legacy preferences.toml containing show_welcome_on_startup = false must deserialize cleanly.
    let legacy_toml = r#"
theme = "dark"
show_welcome_on_startup = false
"#;
    let parsed: UserPreferences = toml::from_str(legacy_toml)
        .expect("legacy prefs.toml with show_welcome_on_startup must parse");
    assert!(!parsed.show_welcome_on_startup);

    // 2. Bare startup opens at 0 tabs (embedded Welcome View, no floating Welcome modal).
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_welcome(&ctx);
    assert!(app.is_welcome_view());
    assert_eq!(app.tab_count(), 0);
    assert_eq!(app.active_tab_id(), None);
    assert!(app.tab_summaries().is_empty());

    // Project-scoped palette commands are safe no-ops at 0 tabs.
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

    // Render full workspace frame at 0 tabs -> Welcome View renders directly in CentralPanel,
    // no floating modal, no "Dismiss" button, no "Show Welcome" checkbox, and no project tab bar.
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 860.0),
            )),
            time: Some(0.1),
            ..Default::default()
        },
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    );
    out.textures_delta.clear();
    let texts = collect_texts(&out.shapes);
    assert_no_banned_glyphs_in_texts(&texts, "zero-tab Welcome View");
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
    // Verify top bars height at 0 tabs equals menu+toolbar only (no project tab bar strip).
    let mut top_without_tabs = 0.0_f32;
    let mut out_top0 = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 860.0),
            )),
            time: Some(0.2),
            ..Default::default()
        },
        |ui| {
            app.render_headless_top_bars(ui);
            let resp = egui::CentralPanel::default().show(ui, |_| {});
            top_without_tabs = resp.response.rect.top();
        },
    );
    out_top0.textures_delta.clear();
    app.open_new_blank_tab("Check Tab Bar");
    let mut top_with_tabs = 0.0_f32;
    let mut out_top1 = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 860.0),
            )),
            time: Some(0.3),
            ..Default::default()
        },
        |ui| {
            app.render_headless_top_bars(ui);
            let resp = egui::CentralPanel::default().show(ui, |_| {});
            top_with_tabs = resp.response.rect.top();
        },
    );
    out_top1.textures_delta.clear();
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

    // 1. Trigger Welcome View "New Project" -> transitions 0 -> 1 tab.
    app.trigger_welcome_action_headless(WelcomeGalleryAction::NewProject, &ctx);
    assert!(!app.is_welcome_view());
    assert_eq!(app.tab_count(), 1);
    let first_tab = app.active_tab_id().expect("first tab active");

    // 2. Trigger Welcome View Pure-2D -> opens 2nd tab.
    app.trigger_welcome_action_headless(WelcomeGalleryAction::StartPure2dSketchJob, &ctx);
    assert_eq!(app.tab_count(), 2);
    let second_tab = app.active_tab_id().expect("second tab active");
    assert_ne!(second_tab, first_tab);

    // 3. Open a saved .chip.toml file via desktop path -> creates 3rd tab.
    let tmp = create_private_temp_extract_dir("p47_m3_dup_path").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let proj_path = tmp.join("bracket.chip.toml");
    let proj = ProjectDocument::new("Bracket Alpha");
    proj.save_to_path(&proj_path).unwrap();

    app.open_any_path_headless(&proj_path, &ctx);
    assert_eq!(app.tab_count(), 3);
    let bracket_tab = app.active_tab_id().expect("bracket tab active");
    assert_eq!(app.project().project_name, "Bracket Alpha");

    // Switch back to Tab 1, then re-open the same file via a non-normalized path (`dir/./bracket.chip.toml`).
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

    // Open Tab A with STEP geometry + edits + custom camera + inspector focus.
    let tab_a = app.open_new_blank_tab("Job Alpha");
    app.import_step_headless(&step_path).unwrap();
    let rev_a = app.effective_cad_doc_and_rev().expect("Tab A CAD loaded").1;
    app.record_project_rename_edit("Rename A", "Job Alpha Rev 1".to_string());
    app.camera_mut().distance_mm = 420.0;
    app.set_inspector_focus(InspectorFocus::Project);
    assert!(app.has_unsaved_changes());
    assert_eq!(app.undo_len(), 1);

    // Open Tab B with its own STEP import -> must allocate strictly greater revision & clean state.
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

    // Theme switch propagates to ALL open tabs.
    app.set_theme(&ctx, AppTheme::Light);
    assert_eq!(app.highlight().theme, AppTheme::Light);
    assert!(app.switch_to_tab(tab_a));
    assert_eq!(app.highlight().theme, AppTheme::Light);

    // Verify Tab A kept its own name, dirty flag, camera, selection, and Undo stack.
    assert_eq!(app.project().project_name, "Job Alpha Rev 1");
    assert!(app.has_unsaved_changes());
    assert_eq!(app.undo_len(), 1);
    assert!((app.camera().distance_mm - 420.0).abs() < 1e-6);

    // Undo in Tab A must not affect Tab B.
    assert!(app.undo_headless());
    assert_eq!(app.project().project_name, "Job Alpha");
    assert!(app.switch_to_tab(tab_b));
    assert_eq!(app.project().project_name, "Job Beta");
    assert!((app.camera().distance_mm - 180.0).abs() < 1e-6);

    // Verify bundle_extract_dir cleanup on Drop when closing a .chipz tab!
    let chipz_path = tmp.join("portable.chipz");
    app.export_chipz_summary_headless(&chipz_path, true)
        .expect("export portable .chipz");
    app.open_chipz_async_headless(&chipz_path, &ctx);
    assert_eq!(app.tab_count(), 3);
    let chipz_tab = app.active_tab_id().expect("chipz tab active");
    assert_ne!(chipz_tab, tab_b);

    // Capture extracted temp directory path via active_project_dir_headless (bundle_extract_dir).
    let extracted_dir = app
        .active_project_dir_headless()
        .expect("chipz tab must have bundle extract dir")
        .to_path_buf();
    assert!(
        extracted_dir.is_dir(),
        "extracted bundle dir must exist while tab is open"
    );

    // Closing the clean .chipz tab drops ProjectTab -> TabSessionState::Drop deletes extracted dir!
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

    // 1. Closing a clean final tab immediately returns to 0 tabs (Welcome View).
    let clean_only = app.open_new_blank_tab("Clean Only");
    assert_eq!(app.tab_count(), 1);
    app.request_close_tab(clean_only);
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert_eq!(app.active_tab_id(), None);
    assert!(app.pending_close_action().is_none());

    // 2. Dirty tab close: Cancel keeps it open, Save & Close writes file and closes cleanly.
    let tab_1 = app.open_new_blank_tab("Dirty Save");
    app.record_project_rename_edit("Rename", "Dirty Save Edited".to_string());
    assert!(app.has_unsaved_changes());

    app.request_close_tab(tab_1);
    let pending = app
        .pending_close_action()
        .expect("closing dirty tab must trigger PendingCloseAction");
    assert_eq!(pending.kind, PendingCloseKind::CloseTab);
    assert_eq!(pending.current_tab_id, tab_1);

    // Cancel aborts close and preserves tab.
    app.resolve_pending_close_cancel();
    assert!(app.pending_close_action().is_none());
    assert_eq!(app.tab_count(), 1);

    // Save & Close persists to disk and closes the final tab -> Welcome View.
    let save_path = tmp.join("saved_on_close.chip.toml");
    app.request_close_tab(tab_1);
    assert!(app.resolve_pending_close_save_to_path(Some(&save_path), &ctx));
    assert!(save_path.is_file());
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert!(app.pending_close_action().is_none());

    // 3. Close All Tabs with 2 dirty tabs + 1 clean tab -> clean closed immediately, prompts with
    //    dirty_count == 2, then Discard All & Close returns cleanly to Welcome View.
    let d1 = app.open_new_blank_tab("Dirty 1");
    app.record_project_rename_edit("Edit D1", "Dirty 1 Mod".to_string());
    let _c1 = app.open_new_blank_tab("Clean 1");
    let d2 = app.open_new_blank_tab("Dirty 2");
    app.record_project_rename_edit("Edit D2", "Dirty 2 Mod".to_string());
    assert_eq!(app.tab_count(), 3);
    assert_eq!(app.dirty_tab_count(), 2);

    app.request_close_all_tabs();
    // Queue stops at first dirty tab (d1) before closing c1 so Cancel preserves untouched tabs.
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

    // Discard All & Close drops all remaining tabs (dirty + clean) and returns to Welcome View.
    app.resolve_pending_close_discard_all(&ctx);
    assert_eq!(app.tab_count(), 0);
    assert!(app.is_welcome_view());
    assert!(app.pending_close_action().is_none());

    // 4. Close Other Tabs keeps the chosen tab and prompts for dirty sibling.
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

    // Tab A: Pure-2D sample project ready for generation.
    app.trigger_welcome_action_headless(
        WelcomeGalleryAction::LoadSample(SampleProjectId::Pure2dPanel),
        &ctx,
    );
    let tab_a = app.active_tab_id().expect("Tab A open");
    assert_eq!(app.tab_count(), 1);

    // Tab B: Open a second blank tab and focus it (Tab A is now inactive!).
    let tab_b = app.open_new_blank_tab("Active Focus Tab");
    app.camera_mut().distance_mm = 777.0;
    assert_eq!(app.active_tab_id(), Some(tab_b));

    // Switch briefly to Tab A to trigger dirty generation, then immediately switch back to Tab B.
    assert!(app.switch_to_tab(tab_a));
    app.run_palette_command(CommandId::GenerateActiveSetup, &ctx);
    assert!(app.switch_to_tab(tab_b));
    assert_eq!(app.active_tab_id(), Some(tab_b));

    // Poll background jobs while Tab B stays active.
    for _ in 0..200 {
        app.poll_background_jobs_headless(&ctx);
        std::thread::sleep(Duration::from_millis(5));
    }

    // Active tab & camera MUST NOT have been stolen by Tab A's completion!
    assert_eq!(app.active_tab_id(), Some(tab_b));
    assert!((app.camera().distance_mm - 777.0).abs() < 1e-6);

    // Switch to Tab A and verify its toolpaths completed cleanly in the background.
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

    // Initialize MCP session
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

    // 1. At 0 tabs: gui_get_session_state returns welcome_view = true, tabs = [].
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
    let text0 = state0["result"]["content"][0]["text"]
        .as_str()
        .expect("session state text");
    let parsed0: Value = serde_json::from_str(text0).expect("session state json");
    assert_eq!(parsed0["welcome_view"], json!(true));
    assert!(parsed0["active_tab_id"].is_null());
    assert_eq!(parsed0["tabs"].as_array().map(Vec::len), Some(0));

    // Read chipcutter://gui/state resource at 0 tabs.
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
    let res_text0 = res0["result"]["contents"][0]["text"]
        .as_str()
        .expect("resource text");
    let res_json0: Value = serde_json::from_str(res_text0).expect("resource json");
    assert_eq!(res_json0["welcome_view"], json!(true));
    assert_eq!(res_json0["tabs"].as_array().map(Vec::len), Some(0));

    // 2. Open two tabs (one dirty, one clean) and inspect gui_get_session_state again.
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
    let text2 = state2["result"]["content"][0]["text"]
        .as_str()
        .expect("session state 2 text");
    let parsed2: Value = serde_json::from_str(text2).expect("session state 2 json");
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
                        app.render_headless_workspace_frame(ui);
                    },
                );
                out.textures_delta.clear();
                let texts = collect_texts(&out.shapes);
                assert_no_banned_glyphs_in_texts(&texts, "Welcome View");
                let mut bounds = egui::Rect::NOTHING;
                for (_, r) in &texts {
                    bounds = bounds.union(*r);
                }
                assert!(
                    bounds.is_positive(),
                    "Welcome View must render visible text"
                );
                content_bounds.push(bounds);
            }
            let base = content_bounds[2];
            for (idx, r) in content_bounds.iter().enumerate().skip(3) {
                assert!(
                    (r.width() - base.width()).abs() <= 1.0
                        && (r.height() - base.height()).abs() <= 1.0,
                    "theme={theme:?} Welcome View frame {idx} drifted: {r:?} vs {base:?}"
                );
            }
        }

        // B. Top Project Tab Bar (1 -> 3 -> 6 tabs with dirty marker): fixed height <= 1.0 px drift.
        {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut app = ChipCutterApp::new_headless_welcome(&ctx);
            app.set_theme(&ctx, theme);
            let mut top_without_tabs = 0.0_f32;
            let mut out0 = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 860.0),
                    )),
                    time: Some(0.0),
                    ..Default::default()
                },
                |ui| {
                    app.render_headless_top_bars(ui);
                    let resp = egui::CentralPanel::default().show(ui, |_| {});
                    top_without_tabs = resp.response.rect.top();
                },
            );
            out0.textures_delta.clear();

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
                let mut central_top = 0.0_f32;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1280.0, 860.0),
                        )),
                        time: Some((frame + 1) as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| {
                        app.render_headless_top_bars(ui);
                        let resp = egui::CentralPanel::default().show(ui, |_| {});
                        central_top = resp.response.rect.top();
                    },
                );
                out.textures_delta.clear();
                let texts = collect_texts(&out.shapes);
                assert_no_banned_glyphs_in_texts(&texts, "Project Tab Bar");
                bar_heights.push(central_top - top_without_tabs);
            }
            let base_h = bar_heights[2];
            assert!(
                (base_h - PROJECT_TAB_BAR_HEIGHT).abs() <= 2.0,
                "theme={theme:?}: expected tab bar height near {PROJECT_TAB_BAR_HEIGHT}, got {base_h}"
            );
            for (idx, &h) in bar_heights.iter().enumerate().skip(3) {
                assert!(
                    (h - base_h).abs() <= 1.0,
                    "theme={theme:?} tab bar frame {idx} drifted: {h:.2} vs {base_h:.2}"
                );
            }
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
                        app.render_headless_modals_frame(ui.ctx());
                    },
                );
                out.textures_delta.clear();
                let texts = collect_texts(&out.shapes);
                assert_no_banned_glyphs_in_texts(&texts, "Unsaved Close Modal");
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
            let base = rects[2];
            for (idx, r) in rects.iter().enumerate().skip(3) {
                assert!(
                    (r.width() - base.width()).abs() <= 1.0
                        && (r.height() - base.height()).abs() <= 1.0,
                    "theme={theme:?} unsaved close modal frame {idx} drifted: {r:?} vs {base:?}"
                );
            }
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
