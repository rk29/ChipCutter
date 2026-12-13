#![deny(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use chip_gui::{
    app::{ChipCutterApp, WorkspaceMode},
    panels::{
        backplot_inspector::show_backplot_inspector, diagnostics::show_backplot_diagnostics_panel,
        gcode_preview::show_backplot_gcode_preview_ui,
    },
};
use chip_machines::load_available_machines;
use chip_sim::{SimComputeBackendChoice, SimIssueKind};
use chip_tools::default_starter_tool_library;

const BANNED_UNICODE_GLYPHS: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓'];

fn collect_all_rendered_text(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(ts) => out.push(ts.galley.text().to_string()),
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

#[test]
fn backplot_mode_isolates_project_synchronizes_cutter_and_highlights_lines() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let initial_name = app.project().project_name.clone();
    let initial_dirty = app.is_project_dirty();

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

    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_gcode_backplot_text(
        "crash_test.nc".to_string(),
        None,
        crash_gcode.to_string(),
        &ctx,
    );
    assert_eq!(app.workspace_mode(), WorkspaceMode::GCodeBackplot);
    assert!(app.wait_for_backplot_idle(&ctx, Duration::from_secs(20)));

    let report = app
        .backplot()
        .last_report
        .clone()
        .expect("backplot report must be populated");
    assert!(!report.passed);
    let sim = report.sim_result.as_ref().expect("sim result expected");
    let crash_diag = sim
        .diagnostics
        .iter()
        .find(|d| d.kind == SimIssueKind::RapidIntoStock)
        .expect("expected rapid-into-stock diagnostic")
        .clone();
    assert_eq!(crash_diag.source_line, Some(7));

    // Jump to diagnostic: syncs active line to 7 and moves 3D cutter to crash move
    app.jump_to_backplot_diagnostic(&crash_diag);
    assert_eq!(app.backplot().active_line, Some(7));
    let crash_tip = app
        .backplot()
        .active_cutter_tip_wcs()
        .expect("cutter tip must be available");

    // Pick another G-code motion line (line 6: G1 X20 Y0 F800): syncs active line and updates cutter position
    app.jump_to_backplot_line(6);
    assert_eq!(app.backplot().active_line, Some(6));
    let line6_tip = app
        .backplot()
        .active_cutter_tip_wcs()
        .expect("cutter tip must be available after picking line 6");
    assert!(
        (line6_tip - crash_tip).length() > 1e-3,
        "picking a different motion line must move 3D cutter position: crash={crash_tip:?}, line6={line6_tip:?}"
    );

    // Return to CAM Project: leaves project completely unmutated and clean
    app.exit_gcode_backplot_mode();
    assert_eq!(app.workspace_mode(), WorkspaceMode::CamProject);
    assert_eq!(app.project().project_name, initial_name);
    assert_eq!(app.is_project_dirty(), initial_dirty);
}

#[test]
fn backplot_inspector_preview_and_diagnostics_10_frame_layout_stability_and_zero_banned_glyphs() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let gcode = "\
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15
G1 Z-2 F300
G1 X25 Y0 F800
G0 X35 Y10 Z-4
G0 Z15
M5
M30
";
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_gcode_backplot_text("stability.nc".to_string(), None, gcode.to_string(), &ctx);
    assert!(app.wait_for_backplot_idle(&ctx, Duration::from_secs(20)));

    let tools = default_starter_tool_library();
    let machines = load_available_machines(None);
    let logs = vec!["Backplot stability check".to_string()];
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));

    let mut inspector_rects: Vec<egui::Rect> = Vec::new();
    let mut preview_rects: Vec<egui::Rect> = Vec::new();
    let mut diag_rects: Vec<egui::Rect> = Vec::new();

    for frame in 0..10 {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let insp_resp = egui::Panel::right("bp_test_inspector")
                    .default_size(320.0)
                    .min_size(260.0)
                    .max_size(400.0)
                    .show(ui, |ui| {
                        let _ = show_backplot_inspector(ui, app.backplot_mut(), &tools, &machines);
                    });
                inspector_rects.push(insp_resp.response.rect);

                let diag_resp = egui::Panel::bottom("bp_test_diag")
                    .default_size(220.0)
                    .min_size(160.0)
                    .max_size(300.0)
                    .show(ui, |ui| {
                        let _ = show_backplot_diagnostics_panel(ui, app.backplot(), &logs);
                    });
                diag_rects.push(diag_resp.response.rect);

                let prev_resp = egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_backplot_gcode_preview_ui(ui, app.backplot_mut());
                });
                preview_rects.push(prev_resp.response.rect);
            },
        );
        out.textures_delta.clear();

        // Assert zero banned Unicode glyphs in all rendered text on every frame
        for text in collect_all_rendered_text(&out.shapes) {
            for &ch in BANNED_UNICODE_GLYPHS {
                assert!(
                    !text.contains(ch),
                    "frame {frame}: found banned Unicode glyph '{ch}' in Backplot UI text: {text:?}"
                );
            }
        }
    }

    // Assert <= 1.0 px layout drift after frame 1 settles (frames 1..10)
    for (name, rects) in [
        ("backplot_inspector", &inspector_rects),
        ("backplot_gcode_preview", &preview_rects),
        ("backplot_diagnostics", &diag_rects),
    ] {
        let base = rects[1];
        for (idx, r) in rects.iter().enumerate().skip(2) {
            let dw = (r.width() - base.width()).abs();
            let dh = (r.height() - base.height()).abs();
            assert!(
                dw <= 1.0 && dh <= 1.0,
                "{name} drifted on frame {idx}: dw={dw:.2}px, dh={dh:.2}px (base={base:?}, cur={r:?})"
            );
        }
    }
}
