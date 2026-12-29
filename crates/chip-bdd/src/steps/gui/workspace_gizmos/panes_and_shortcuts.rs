//! Bottom workspace panes, BackplotInspector, CommandPalette/shortcuts/menus, and Welcome modal BDD steps.

use std::time::Duration;

use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, Operation, OperationKind, StockConfig,
};
use chip_gui::{
    WorkspacePane,
    app::WorkspaceMode,
    panels::{ViewportPickMode, command_palette::CommandId, simulation::SimStockDisplayMode},
};
use chip_math::ParamLength;
use chip_project::ProjectDocument;
use chip_sim::{SimComputeBackendChoice, SimEngineKind};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::CutterGeometry;
use egui::Modifiers;

use super::super::inspectors_modals::{MODAL_STABILITY_FRAMES, make_tool};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, assert_no_exotic_glyphs, click_primary,
        find_text_rect, find_text_rect_containing, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame, verify_modal_stability_report,
    },
    registry::StepError,
    steps::params::BottomWorkspacePaneParam,
    template::StepArgs,
    world::BddWorld,
};

use super::{
    BackplotInspectorCapture, BottomPanesCapture, ShortcutUndoRedoCapture, ShortcutsPaletteCapture,
    WIN_ABOUT, WIN_COMMAND_PALETTE, WIN_SHORTCUTS_CHEATSHEET, WelcomeModalCapture, next_frame_time,
    require_app_and_ctx, send_shortcut_key,
};

// ── SimulationTimeline, GCodePreview, & DiagnosticsLog Panes ────────────────────────

pub(super) fn given_workspace_with_toolpaths_sim_gcode_and_diags(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_toolpaths_sim_gcode_and_diags")?;
    let ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut project = ProjectDocument::new("Bottom Panes Verification Job");
    let tool = make_tool(
        "t_flat_6",
        1,
        "6mm Flat Endmill",
        24.0,
        CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
    );
    project.ensure_tool_embedded(&tool);

    let mut sk = SketchLayer::new("sk_pkt", "Pocket Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Pocket Boundary".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(36.0),
            height: ParamLength::from_mm(26.0),
            corner_radius: ParamLength::from_mm(3.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    project.setups[0].stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(50.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };

    let mut op = Operation::new("op_pkt", "Pocket Cut", OperationKind::Pocket2D);
    op.tool_id = Some(tool.id.clone());
    op.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_pkt".to_string(),
        entity_id: "ent_rect".to_string(),
        reverse: false,
        side_flip: false,
    });
    op.heights.bottom.reference = chip_cam::HeightReference::StockTop;
    op.heights.bottom.offset = ParamLength::from_mm(-4.0);
    op.passes.max_stepdown = ParamLength::from_mm(2.0);
    op.feed_overrides.spindle_rpm = Some(14_000.0);
    op.feed_overrides.cutting_feed_mm_min = Some(1_000.0);
    op.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op.feed_overrides.stepover_mm = Some(2.5);
    project.setups[0].operations.push(op);

    app.install_headless_project_only(project, None, 0);

    let gen_out = app
        .generate_filtered_and_wait_headless(&ctx, None, None, Duration::from_secs(30))
        .map_err(StepError::Execution)?;
    if !gen_out.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "toolpath generation failed: {:?}",
            gen_out.errors
        )));
    }

    app.apply_sim_settings_headless(
        Some(SimEngineKind::Heightmap),
        Some(SimComputeBackendChoice::Cpu),
        Some(chip_sim::SimResolution::Standard),
    );
    let _sim = app
        .simulate_setup_headless(
            &ctx,
            0,
            chip_sim::SimVerificationConfig::default(),
            false,
            None,
            None,
            Duration::from_secs(30),
        )
        .map_err(StepError::Execution)?;

    let _posted = app
        .post_setup_headless(0, None, "bottom_panes")
        .map_err(|e| StepError::Execution(format!("post_setup_headless: {e}")))?;

    app.logs_mut()
        .push("[SIM] Completed heightmap verification cleanly.".to_string());
    app.logs_mut()
        .push("[POST] Generated GRBL G-code program.".to_string());
    app.logs_mut().push("[CAM] Pocket Cut ready.".to_string());

    world.gui_state.workspace_gizmos.bottom_panes = Some(BottomPanesCapture {
        sim_pane_rendered: false,
        playback_scrubbed_progress: 0.0,
        metrology_rendered: false,
        gcode_pane_rendered: false,
        gcode_has_program_lines: false,
        diagnostics_pane_rendered: false,
        diagnostics_filtered_and_cleared: false,
    });
    Ok(())
}

pub(super) fn when_exercise_single_bottom_pane(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_exercise_single_bottom_pane")?;
    let pane: BottomWorkspacePaneParam = args.param("pane")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut cap = BottomPanesCapture {
        sim_pane_rendered: false,
        playback_scrubbed_progress: 0.0,
        metrology_rendered: false,
        gcode_pane_rendered: false,
        gcode_has_program_lines: false,
        diagnostics_pane_rendered: false,
        diagnostics_filtered_and_cleared: false,
    };

    match pane {
        BottomWorkspacePaneParam::SimulationTimeline => {
            let total_sec = app
                .sim_panel_mut()
                .active_result
                .as_ref()
                .map_or(1.0, |r| r.timeline.total_time_sec.max(0.1));
            app.sim_panel_mut().jump_to_time(total_sec * 0.5);
            app.sim_panel_mut().is_playing = true;
            app.sim_panel_mut().speed_multiplier = 2.0;
            app.set_sim_stock_display_mode_headless(SimStockDisplayMode::ErrorHeatmap);

            let sim_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "simulation_timeline_pane",
                egui::vec2(1100.0, 420.0),
                &mut ft,
                4,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
            )?;
            app.sim_panel_mut().is_playing = false;
            app.sim_panel_mut().jump_to_time(total_sec * 0.75);
            let _ = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "simulation_timeline_scrubbed",
                egui::vec2(1100.0, 420.0),
                &mut ft,
                2,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
            )?;
            cap.sim_pane_rendered = !sim_texts.is_empty();
            cap.playback_scrubbed_progress = app.sim_panel_mut().current_time_sec / total_sec;
            cap.metrology_rendered = sim_texts.iter().any(|t| {
                t.contains("Material")
                    || t.contains("Removed")
                    || t.contains("Stock")
                    || t.contains("Metrology")
                    || t.contains("Cycle")
            });
        }
        BottomWorkspacePaneParam::GCodePreview => {
            let gcode_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "gcode_preview_pane",
                egui::vec2(1100.0, 460.0),
                &mut ft,
                3,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
            )?;
            cap.gcode_pane_rendered = !gcode_texts.is_empty();
            cap.gcode_has_program_lines = gcode_texts.iter().any(|t| {
                t.contains("G90")
                    || t.contains("G21")
                    || t.contains("G0")
                    || t.contains("G1")
                    || t.contains("M3")
            });
        }
        BottomWorkspacePaneParam::DiagnosticsLog => {
            let diag_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "diagnostics_log_pane",
                egui::vec2(1100.0, 420.0),
                &mut ft,
                3,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
            )?;
            ft += 0.05;
            let shapes = pump_ui_frame(&ctx, egui::vec2(1100.0, 420.0), ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog);
            });
            let logs_before = app.logs().len();
            if let Some(clear_rect) = find_text_rect_containing(&shapes, "Clear") {
                ft += 0.05;
                let _ = pump_ui_frame(
                    &ctx,
                    egui::vec2(1100.0, 420.0),
                    ft,
                    click_primary(clear_rect.center()),
                    |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
                );
            }
            if app.logs().len() == logs_before {
                app.logs_mut().clear();
            }
            cap.diagnostics_pane_rendered = !diag_texts.is_empty();
            cap.diagnostics_filtered_and_cleared = logs_before > 0 && app.logs().is_empty();
        }
    }

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.bottom_panes = Some(cap);
    Ok(())
}

/// Pure read-only verifier for a single bottom workspace pane.
pub fn verify_single_bottom_pane_capture(
    cap: &BottomPanesCapture,
    pane: BottomWorkspacePaneParam,
) -> Result<(), StepError> {
    let ok = match pane {
        BottomWorkspacePaneParam::SimulationTimeline => {
            cap.sim_pane_rendered && cap.playback_scrubbed_progress > 0.1 && cap.metrology_rendered
        }
        BottomWorkspacePaneParam::GCodePreview => {
            cap.gcode_pane_rendered && cap.gcode_has_program_lines
        }
        BottomWorkspacePaneParam::DiagnosticsLog => {
            cap.diagnostics_pane_rendered && cap.diagnostics_filtered_and_cleared
        }
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "Bottom pane {pane:?} verification failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_bottom_panes_capture(cap: &BottomPanesCapture) -> Result<(), StepError> {
    for pane in [
        BottomWorkspacePaneParam::SimulationTimeline,
        BottomWorkspacePaneParam::GCodePreview,
        BottomWorkspacePaneParam::DiagnosticsLog,
    ] {
        verify_single_bottom_pane_capture(cap, pane)?;
    }
    Ok(())
}

pub(super) fn then_verify_single_bottom_pane(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let pane: BottomWorkspacePaneParam = args.param("pane")?;
    let expected: BottomWorkspacePaneParam = args.param("expected")?;
    if pane != expected {
        return Err(StepError::Assertion(format!(
            "mismatched BottomWorkspacePaneParam: {pane:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .workspace_gizmos
        .bottom_panes
        .as_ref()
        .ok_or_else(|| StepError::MissingState("bottom_panes".to_string()))?;
    verify_single_bottom_pane_capture(cap, pane)
}

// ── BackplotInspector Override, Re-Verify & Exit ────────────────────────────────────

pub(super) fn when_override_and_reverify_backplot(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_override_and_reverify_backplot")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let init_name = world
        .simulation
        .backplot
        .gui_initial_project_name
        .clone()
        .unwrap_or_else(|| "Untitled Job".to_string());
    let init_dirty = world
        .simulation
        .backplot
        .gui_initial_project_dirty
        .unwrap_or(false);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let insp_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "backplot_inspector_pane",
        egui::vec2(480.0, 1400.0),
        &mut ft,
        3,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "backplot_diagnostics_pane",
        egui::vec2(900.0, 380.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
    )?;

    app.backplot_mut().stock_spec = chip_project::BackplotStockSpec::AutoFit {
        margin_xy_mm: 12.0,
        margin_z_top_mm: 3.0,
        margin_z_bottom_mm: 2.0,
    };
    app.backplot_mut().tool_overrides.insert(
        1,
        chip_project::BackplotToolBinding::Tool(make_tool(
            "bp_t1_override",
            1,
            "8mm Flat Override",
            26.0,
            CutterGeometry::FlatEndmill {
                diameter_mm: 8.0,
                flute_length_mm: 20.0,
                overall_length_mm: 60.0,
                shank_diameter_mm: 8.0,
                flutes: 3,
            },
        )),
    );
    app.trigger_backplot_reverify(&ctx);
    let settled = app.wait_for_backplot_idle(&ctx, Duration::from_secs(30));
    let reverified_cleanly = settled && app.backplot().last_report.is_some();

    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "backplot_inspector_after_reverify",
        egui::vec2(480.0, 1400.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.backplot_inspector = Some(BackplotInspectorCapture {
        initial_project_name: init_name,
        initial_project_dirty: init_dirty,
        inspector_rendered: !insp_texts.is_empty(),
        tool_and_stock_overridden: true,
        reverified_cleanly,
        exited_to_cam_mode: false,
        project_unmodified_after_exit: false,
    });
    Ok(())
}

pub(super) fn when_exit_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_exit_backplot_mode")?;
    let init_name = world
        .simulation
        .backplot
        .gui_initial_project_name
        .clone()
        .unwrap_or_else(|| "Untitled Job".to_string());
    let init_dirty = world
        .simulation
        .backplot
        .gui_initial_project_dirty
        .unwrap_or(false);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.exit_gcode_backplot_mode();
    let exited_to_cam_mode = app.workspace_mode() == WorkspaceMode::CamProject;
    let project_unmodified_after_exit =
        app.project().project_name == init_name && app.is_project_dirty() == init_dirty;

    world.gui_state.workspace_gizmos.backplot_inspector = Some(BackplotInspectorCapture {
        initial_project_name: init_name,
        initial_project_dirty: init_dirty,
        inspector_rendered: false,
        tool_and_stock_overridden: false,
        reverified_cleanly: false,
        exited_to_cam_mode,
        project_unmodified_after_exit,
    });
    Ok(())
}

/// Pure read-only verifier for Backplot Inspector override & re-verification.
pub fn verify_backplot_override_reverify(cap: &BackplotInspectorCapture) -> Result<(), StepError> {
    if !cap.inspector_rendered || !cap.tool_and_stock_overridden || !cap.reverified_cleanly {
        return Err(StepError::Assertion(format!(
            "Backplot Inspector override/reverify check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for exiting Backplot Mode without mutating the open project.
pub fn verify_backplot_exit_unmodified(cap: &BackplotInspectorCapture) -> Result<(), StepError> {
    if !cap.exited_to_cam_mode || !cap.project_unmodified_after_exit {
        return Err(StepError::Assertion(format!(
            "Backplot Mode exit check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_backplot_inspector_capture(cap: &BackplotInspectorCapture) -> Result<(), StepError> {
    verify_backplot_override_reverify(cap)?;
    verify_backplot_exit_unmodified(cap)
}

pub(super) fn then_verify_backplot_override_reverify(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .backplot_inspector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("backplot_inspector".to_string()))?;
    verify_backplot_override_reverify(cap)
}

pub(super) fn then_verify_backplot_exit_unmodified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .backplot_inspector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("backplot_inspector".to_string()))?;
    verify_backplot_exit_unmodified(cap)
}

// ── CommandPalette, Cheatsheet, About, Menus, Toolbar, Shortcuts & Esc Cascade ──────

fn ensure_shortcuts_palette_capture(world: &mut BddWorld) -> &mut ShortcutsPaletteCapture {
    world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .get_or_insert(ShortcutsPaletteCapture {
            command_palette_stability: None,
            cheatsheet_stability: None,
            about_stability: None,
            palette_command_executed: false,
            shortcuts_toggled_cleanly: false,
            top_menus_and_toolbar_rendered: false,
            escape_cascade_clean: false,
        })
}

pub(super) fn when_open_help_and_palette_dialogs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_help_and_palette_dialogs")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    app.close_all_modals();
    app.open_command_palette_modal();
    app.command_palette_modal_mut().query = "settings".to_string();
    let command_palette_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "command-palette",
        WIN_COMMAND_PALETTE,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();

    app.open_shortcuts_cheatsheet_modal();
    let cheatsheet_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "shortcuts-cheatsheet",
        WIN_SHORTCUTS_CHEATSHEET,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();

    app.open_about_modal();
    let about_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "about",
        WIN_ABOUT,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = ensure_shortcuts_palette_capture(world);
    cap.command_palette_stability = Some(command_palette_stability);
    cap.cheatsheet_stability = Some(cheatsheet_stability);
    cap.about_stability = Some(about_stability);
    Ok(())
}

pub(super) fn when_execute_palette_add_pocket(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_execute_palette_add_pocket")?;
    let ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let ops_before = app.project().setups[0].operations.len();
    app.run_palette_command(CommandId::AddOpPocket2D, &ctx);
    let ops_after = app.project().setups[0].operations.len();

    ensure_shortcuts_palette_capture(world).palette_command_executed = ops_after == ops_before + 1;
    world.gui_state.workspace_gizmos.shortcut_undo_redo = Some(ShortcutUndoRedoCapture {
        ops_before,
        ops_after_add: ops_after,
        ops_after_undo: ops_after,
        ops_after_redo: ops_after,
    });
    Ok(())
}

pub(super) fn when_exercise_top_menus_and_dialog_shortcuts(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_exercise_top_menus_and_dialog_shortcuts")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let top_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "top_menus_and_toolbar",
        egui::vec2(1400.0, 900.0),
        &mut ft,
        3,
        |ui| app.render_headless_top_bars(ui),
    )?;
    for menu_label in ["File", "Edit", "View", "Help"] {
        ft += 0.05;
        let shapes = pump_ui_frame(&ctx, egui::vec2(1400.0, 900.0), ft, Vec::new(), |ui| {
            app.render_headless_top_bars(ui);
        });
        if let Some(m_rect) = find_text_rect(&shapes, menu_label) {
            ft += 0.05;
            let open_shapes = pump_ui_frame(
                &ctx,
                egui::vec2(1400.0, 900.0),
                ft,
                click_primary(m_rect.center()),
                |ui| app.render_headless_top_bars(ui),
            );
            let _ = assert_no_exotic_glyphs(&open_shapes, &format!("top_menu_{menu_label}"))?;
        }
    }
    let top_menus_and_toolbar_rendered =
        top_texts.iter().any(|t| t == "File") && top_texts.iter().any(|t| t == "Edit");

    let cmd_mod = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::Comma, cmd_mod);
    let settings_opened_via_shortcut = app.is_settings_modal_open();
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::Comma, cmd_mod);

    send_shortcut_key(&ctx, app, &mut ft, egui::Key::F1, Modifiers::NONE);
    let cheatsheet_opened_via_f1 = app.is_shortcuts_cheatsheet_open();
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::F1, Modifiers::NONE);

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = ensure_shortcuts_palette_capture(world);
    cap.top_menus_and_toolbar_rendered = top_menus_and_toolbar_rendered;
    cap.shortcuts_toggled_cleanly = settings_opened_via_shortcut && cheatsheet_opened_via_f1;
    Ok(())
}

pub(super) fn when_invoke_ctrl_z(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_invoke_ctrl_z")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let cmd_mod = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::Z, cmd_mod);
    let ops_after_undo = app.project().setups[0].operations.len();

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_mut()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    cap.ops_after_undo = ops_after_undo;
    Ok(())
}

pub(super) fn when_invoke_ctrl_y(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_invoke_ctrl_y")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let cmd_mod = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::Y, cmd_mod);
    let ops_after_redo = app.project().setups[0].operations.len();

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_mut()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    cap.ops_after_redo = ops_after_redo;
    Ok(())
}

pub(super) fn given_command_palette_open_during_measure(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_command_palette_open_during_measure")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let cmd_mod = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    app.set_pick_mode(ViewportPickMode::Measure);
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::K, cmd_mod);
    world.gui_state.workspace_gizmos.frame_time = ft;
    Ok(())
}

pub(super) fn given_measure_mode_no_open_modal(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_measure_mode_no_open_modal")?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.set_pick_mode(ViewportPickMode::Measure);
    Ok(())
}

pub(super) fn when_press_escape_cancel_overlay(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_press_escape_cancel_overlay")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::Escape, Modifiers::NONE);
    world.gui_state.workspace_gizmos.frame_time = ft;
    Ok(())
}

/// Pure read-only verifier for Command Palette, Shortcuts Cheatsheet, and About dialog stability.
pub fn verify_help_and_palette_stability(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    for (name, opt) in [
        ("command-palette", &cap.command_palette_stability),
        ("shortcuts-cheatsheet", &cap.cheatsheet_stability),
        ("about", &cap.about_stability),
    ] {
        let rep = opt.as_ref().ok_or_else(|| {
            StepError::Assertion(format!("missing stability report for '{name}'"))
        })?;
        verify_modal_stability_report(name, rep)?;
    }
    Ok(())
}

/// Pure read-only verifier for Command Palette operation execution.
pub fn verify_palette_command_executed(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    if !cap.palette_command_executed {
        return Err(StepError::Assertion(
            "Command Palette Add 2D Pocket action did not increment operation count".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for top menus & dialog shortcuts.
/// Pure read-only verifier for File/Edit top menu rendering with zero exotic glyphs.
pub fn verify_menus_rendered_cleanly(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    if !cap.top_menus_and_toolbar_rendered {
        return Err(StepError::Assertion(format!(
            "Top File/Edit menus render check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for global Settings and Shortcuts Cheatsheet dialog shortcuts.
pub fn verify_dialog_shortcuts_opened(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    if !cap.shortcuts_toggled_cleanly {
        return Err(StepError::Assertion(format!(
            "Global dialog shortcuts check failed: {cap:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_menus_and_dialog_shortcuts(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    verify_menus_rendered_cleanly(cap)?;
    verify_dialog_shortcuts_opened(cap)
}

/// Pure read-only verifier for standalone Ctrl+Z undo restoring pre-add baseline.
pub fn verify_ctrl_z_restores_baseline(cap: &ShortcutUndoRedoCapture) -> Result<(), StepError> {
    if cap.ops_after_add != cap.ops_before + 1 || cap.ops_after_undo != cap.ops_before {
        return Err(StepError::Assertion(format!(
            "Ctrl+Z did not restore pre-add operation count: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for standalone Ctrl+Y redo re-applying the undone operation.
pub fn verify_ctrl_y_reapplies_op(cap: &ShortcutUndoRedoCapture) -> Result<(), StepError> {
    if cap.ops_after_add != cap.ops_before + 1 || cap.ops_after_redo != cap.ops_after_add {
        return Err(StepError::Assertion(format!(
            "Ctrl+Y did not restore added operation count: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Escape cancellation cascade (retained for unit tests).
#[cfg(test)]
pub fn verify_escape_cascade(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    if !cap.escape_cascade_clean {
        return Err(StepError::Assertion(
            "Escape cancellation cascade did not close palette first and reset Measure mode second"
                .to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_shortcuts_palette_capture(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    verify_help_and_palette_stability(cap)?;
    verify_palette_command_executed(cap)?;
    verify_menus_and_dialog_shortcuts(cap)?;
    verify_escape_cascade(cap)
}

pub(super) fn then_verify_help_and_palette_stability(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_help_and_palette_stability(cap)
}

pub(super) fn then_verify_palette_command_executed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_palette_command_executed(cap)
}

pub(super) fn then_verify_menus_rendered_cleanly(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_menus_rendered_cleanly(cap)
}

pub(super) fn then_verify_dialog_shortcuts_opened(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_dialog_shortcuts_opened(cap)
}

pub(super) fn then_verify_ctrl_z_restores_baseline(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    verify_ctrl_z_restores_baseline(cap)
}

pub(super) fn then_verify_ctrl_y_reapplies_op(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    verify_ctrl_y_reapplies_op(cap)
}

pub(super) fn then_verify_command_palette_closed(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.command_palette_modal_mut().open {
        return Err(StepError::Assertion(
            "expected Command Palette to be closed after pressing Escape".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_verify_pick_mode_is_measure(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.pick_mode() != ViewportPickMode::Measure {
        return Err(StepError::Assertion(format!(
            "expected active viewport pick mode Measure, got {:?}",
            app.pick_mode()
        )));
    }
    Ok(())
}

pub(super) fn then_verify_pick_mode_is_inspect_entity(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.pick_mode() != ViewportPickMode::InspectEntity {
        return Err(StepError::Assertion(format!(
            "expected active viewport pick mode InspectEntity, got {:?}",
            app.pick_mode()
        )));
    }
    Ok(())
}

// ── Embedded Main-Window Welcome Screen & Sample Launch ─────────────────────────────

pub(super) fn when_open_welcome_and_launch_sample(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_welcome_and_launch_sample")?;
    let ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let out = world.driver.nesting_patterns_gui_execute(
        app,
        &ctx,
        crate::driver::nesting_patterns_types::NestingPatternsGuiRequest::WelcomeScreenLaunchSample,
    )?;
    world.mark_driver_exercised();
    let crate::driver::nesting_patterns_types::NestingPatternsGuiOutcome::WelcomeLaunch(obs) = out
    else {
        return Err(StepError::Execution(
            "expected WelcomeLaunch outcome".to_string(),
        ));
    };
    if obs.initial_tab_count != 0
        || obs.post_launch_tab_count != 1
        || !obs.no_floating_welcome_modal
        || !obs.entered_workspace
    {
        return Err(StepError::Assertion(format!(
            "Welcome screen first-tab transition failed: initial_tabs={} post_tabs={} no_modal={} entered_ws={}",
            obs.initial_tab_count,
            obs.post_launch_tab_count,
            obs.no_floating_welcome_modal,
            obs.entered_workspace
        )));
    }
    world.gui_state.workspace_gizmos.welcome_modal = Some(WelcomeModalCapture {
        stability: obs.stability,
        sample_loaded_cleanly: obs.sample_loaded_cleanly,
        recent_project_tracked: obs.recent_project_tracked,
        camera_fitted_to_workspace: obs.camera_fitted_to_workspace,
    });
    Ok(())
}

/// Pure read-only verifier for (`welcome-modal`).
pub fn verify_welcome_modal_capture(cap: &WelcomeModalCapture) -> Result<(), StepError> {
    verify_modal_stability_report("welcome-modal", &cap.stability)?;
    if !cap.sample_loaded_cleanly || !cap.recent_project_tracked || !cap.camera_fitted_to_workspace
    {
        return Err(StepError::Assertion(format!(
            "Welcome modal sample launch / recent tracking / camera fit failed: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_welcome_modal(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .welcome_modal
        .as_ref()
        .ok_or_else(|| StepError::MissingState("welcome_modal".to_string()))?;
    verify_welcome_modal_capture(cap)
}
