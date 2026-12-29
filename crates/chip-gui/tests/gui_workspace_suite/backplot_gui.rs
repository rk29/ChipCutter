//! Standalone G-code Backplot Mode GUI isolation & 10-frame layout stability tests.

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

use crate::common::{assert_no_banned_glyphs, assert_rects_stable, pump_frame};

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

    app.jump_to_backplot_diagnostic(&crash_diag);
    assert_eq!(app.backplot().active_line, Some(7));
    let crash_tip = app
        .backplot()
        .active_cutter_tip_wcs()
        .expect("cutter tip must be available");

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

    let mut inspector_rects = Vec::with_capacity(10);
    let mut preview_rects = Vec::with_capacity(10);
    let mut diag_rects = Vec::with_capacity(10);

    for frame in 0..10 {
        let texts = pump_frame(
            &ctx,
            egui::vec2(1280.0, 800.0),
            frame as f64 * 0.016,
            Vec::new(),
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
        assert_no_banned_glyphs(&texts, &format!("Backplot UI frame {frame}"));
    }

    assert_rects_stable(&inspector_rects, 1, "backplot_inspector");
    assert_rects_stable(&preview_rects, 1, "backplot_gcode_preview");
    assert_rects_stable(&diag_rects, 1, "backplot_diagnostics");
}
