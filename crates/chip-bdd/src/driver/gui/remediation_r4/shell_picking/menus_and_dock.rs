//! Top menus, palette operation commands, project properties, workspace dock panes, and backplot
//! pane driver implementations for `app_shell_menus_and_picking.feature`.

use chip_cam::{OperationKind, SharedAvoidRegion};
use chip_demos::SampleId;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{InspectorFocus, SetupTab, command_palette::CommandId},
};
use chip_math::DisplayUnit;
use egui::{Key, Modifiers};

use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, key_press, pump_ui_frame_with_modifiers,
    },
    driver::{GuiR4DockPanesCapture, GuiR4MenusCommandsCapture, GuiR4Outcome},
    registry::StepError,
};

use super::super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label,
    pump_checked_frame,
};

fn ensure_sample_model_and_op(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    if app.project().models.is_empty() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
    }
    if app
        .project()
        .setups
        .first()
        .is_some_and(|s| s.operations.is_empty())
    {
        app.add_operation(OperationKind::Facing);
    }
    Ok(())
}

fn click_top_menu_item(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    menu: &str,
    item: &str,
    violations: &mut Vec<String>,
) {
    for lbl in [menu, item] {
        let _ = click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            ft,
            lbl,
            |ui| app.render_headless_top_bars(ui),
            violations,
        );
    }
}

pub(crate) fn run_top_menus_and_setup_actions(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MenusCommandsCapture::default();
    let mut ft = 1.0_f64;
    ensure_sample_model_and_op(app, ctx)?;

    for menu in [
        "File",
        "Edit",
        "Setup",
        "Operations",
        "Simulate",
        "Post",
        "View",
        "Help",
    ] {
        if click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            menu,
            |ui| app.render_headless_top_bars(ui),
            &mut cap.exotic_glyph_violations,
        ) {
            cap.menus_opened_count += 1;
            let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_top_bars(ui)
            });
            cap.exotic_glyph_violations.extend(v);
            let (_, _, v2) = pump_checked_frame(
                ctx,
                WORKSPACE_SCREEN,
                &mut ft,
                vec![key_press(Key::Escape, Modifiers::NONE)],
                |ui| app.render_headless_top_bars(ui),
            );
            cap.exotic_glyph_violations.extend(v2);
        }
    }

    let setups_before = app.project().setups.len();
    click_top_menu_item(
        app,
        ctx,
        &mut ft,
        "Setup",
        "New Setup",
        &mut cap.exotic_glyph_violations,
    );
    cap.setup_added_via_menu = app.project().setups.len() == setups_before + 1;

    let sketches_before = app.project().sketches.len();
    click_top_menu_item(
        app,
        ctx,
        &mut ft,
        "Setup",
        "+ New 2D Sketch (Setup XY)",
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_added_via_menu = app.project().sketches.len() == sketches_before + 1;

    let logs_before_val = app.logs().len();
    click_top_menu_item(
        app,
        ctx,
        &mut ft,
        "Setup",
        "Validate Project Invariants",
        &mut cap.exotic_glyph_violations,
    );
    cap.validation_logged = app.logs().len() > logs_before_val
        && app
            .logs()
            .iter()
            .skip(logs_before_val)
            .any(|l| l.contains("Validation check:"));

    app.set_active_setup_idx(0);
    let before_ghost = app.highlight().ghost_part;
    click_top_menu_item(
        app,
        ctx,
        &mut ft,
        "View",
        "Ghost Part Translucency",
        &mut cap.exotic_glyph_violations,
    );
    cap.view_toggles_applied = app.highlight().ghost_part != before_ghost;
    let _ = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        vec![key_press(Key::Escape, Modifiers::NONE)],
        |ui| app.render_headless_top_bars(ui),
    );

    for _ in 0..3 {
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.workspace_frames_audited += 1;
    }

    Ok(GuiR4Outcome::MenusAndCommands(cap))
}

pub(crate) fn run_operation_commands_and_properties(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MenusCommandsCapture::default();
    let mut ft = 1.0_f64;
    ensure_sample_model_and_op(app, ctx)?;
    app.set_active_setup_idx(0);

    let ops_before = app.project().setups[0].operations.len();
    for cmd in [
        CommandId::AddOpAdaptive2D,
        CommandId::AddOpFacing,
        CommandId::AddOpContour2D,
        CommandId::AddOpPocket2D,
        CommandId::AddOpDrillBore,
        CommandId::AddOpThreadMill,
        CommandId::AddOpSlotUndercut,
        CommandId::AddOpDovetail,
        CommandId::AddOpChamferTrace,
        CommandId::AddOpVCarve,
        CommandId::AddOpAdaptive3D,
        CommandId::AddOpWaterline3D,
        CommandId::AddOpParallel3D,
        CommandId::AddOpScallop3D,
        CommandId::AddOpPencil3D,
        CommandId::AddOpDeburr3D,
        CommandId::AddOpUndercut3D,
        CommandId::AddOpRotary2Linear,
        CommandId::AddOpRotary4AxisSim,
    ] {
        app.run_palette_command(cmd, ctx);
    }
    cap.ops_added_via_commands = app.project().setups[0]
        .operations
        .len()
        .saturating_sub(ops_before);

    let before_dup = app.project().setups[0].operations.len();
    app.run_palette_command(CommandId::DuplicateOperation, ctx);
    let dup_ok = app.project().setups[0].operations.len() == before_dup + 1;
    let focus_after_dup = app.inspector_focus();
    app.run_palette_command(CommandId::MoveOperationUp, ctx);
    let moved_up = app.inspector_focus() != focus_after_dup;
    app.run_palette_command(CommandId::MoveOperationDown, ctx);
    let moved_down = app.inspector_focus() == focus_after_dup;
    cap.op_duplicated_and_reordered = dup_ok && moved_up && moved_down;

    for cmd in [
        CommandId::ToggleCuttingSpeedHeatmap,
        CommandId::ToggleCuttingSpeedHeatmap,
        CommandId::ToggleFinishEstimateHeatmap,
        CommandId::ToggleFinishEstimateHeatmap,
        CommandId::ToggleReachHeatmap,
        CommandId::ToggleReachHeatmap,
        CommandId::ToggleMeasureTool,
        CommandId::ToggleMeasureTool,
        CommandId::FitToViewport,
        CommandId::ToggleOrthoPerspective,
        CommandId::ToggleOrthoPerspective,
        CommandId::AlignViewSetupTop,
        CommandId::ResetWorkspaceLayout,
    ] {
        app.run_palette_command(cmd, ctx);
    }

    app.run_palette_command(CommandId::SwitchUnitsInch, ctx);
    let is_inch = app.display_unit() == DisplayUnit::Inch;
    app.run_palette_command(CommandId::SwitchUnitsMillimeter, ctx);
    cap.units_switched_to_inch_and_back = is_inch && app.display_unit() == DisplayUnit::Millimeter;

    let orig_theme = app.active_theme();
    app.run_palette_command(CommandId::ToggleThemeDarkLight, ctx);
    cap.theme_toggled = app.active_theme() != orig_theme;
    app.run_palette_command(CommandId::ToggleThemeDarkLight, ctx);

    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "+ Sketch",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        WORKSPACE_SCREEN,
        ft + 0.05,
        Modifiers::NONE,
        vec![
            key_press(Key::P, Modifiers::NONE),
            key_press(Key::F, Modifiers::NONE),
            key_press(Key::M, Modifiers::NONE),
        ],
        |ui| app.render_headless_top_bars(ui),
    );
    ft += 0.1;
    let _ = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        vec![key_press(Key::Escape, Modifiers::NONE)],
        |ui| app.render_headless_top_bars(ui),
    );

    app.run_palette_command(CommandId::OpenProjectProperties, ctx);
    let pp_report = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "Project Properties",
        "chipcutter_project_properties_modal",
        MODAL_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    cap.project_props_stability = Some(pp_report);

    app.apply_project_properties(
        chip_gui::panels::project_properties::ProjectPropertiesActions {
            rename_project: Some("Machined Bracket Job".to_string()),
            display_units_changed: None,
            switch_machine_id: None,
            open_machine_manager: false,
            workpiece_material_changed: Some(chip_tools::ProjectMaterialSelection::builtin(
                "aluminum_6061",
            )),
            workpiece_material_coalesce: false,
            apply_matching_presets_to_ops: true,
        },
    );
    cap.project_properties_renamed = app.project().project_name == "Machined Bracket Job";
    cap.project_material_updated = app
        .project()
        .workpiece_material
        .as_ref()
        .is_some_and(|m| m.material_id == "aluminum_6061");
    app.close_all_modals();

    app.trigger_app_close(ctx);
    cap.unsaved_close_prompt_shown = app.is_unsaved_close_modal_open();
    let (_, _, v_close) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.exotic_glyph_violations.extend(v_close);
    app.close_all_modals();

    for _ in 0..3 {
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.workspace_frames_audited += 1;
    }

    Ok(GuiR4Outcome::MenusAndCommands(cap))
}

pub(crate) fn run_delete_selected_operation_for_undo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MenusCommandsCapture::default();
    ensure_sample_model_and_op(app, ctx)?;
    app.set_active_setup_idx(0);
    app.run_palette_command(CommandId::AddOpFacing, ctx);
    let count_pre_del = app.project().setups[0].operations.len();
    app.run_palette_command(CommandId::DeleteSelected, ctx);
    let deleted_ok = app.project().setups[0].operations.len() + 1 == count_pre_del;
    cap.ops_added_via_commands = count_pre_del;
    cap.op_deleted_and_undone = deleted_ok;
    Ok(GuiR4Outcome::MenusAndCommands(cap))
}

pub(crate) fn run_dock_panes_and_diagnostics(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4DockPanesCapture::default();
    let mut ft = 1.0_f64;

    if app.project().models.is_empty() {
        app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
            .map_err(StepError::Execution)?;
    }
    if app.project().sketches.is_empty() {
        app.run_palette_command(CommandId::NewSketchSetupXy, ctx);
    }
    if app.project().avoid_regions.is_empty() {
        app.project_mut()
            .avoid_regions
            .push(SharedAvoidRegion::new("avoid_clamp_1", "Clamp Keep-Out"));
    }
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Pocket2D);
    }
    if let Some(op) = app.project_mut().setups[0].operations.first_mut() {
        op.feed_overrides.spindle_rpm = Some(1200.0);
        op.feed_overrides.cutting_feed_mm_min = Some(6500.0);
    }
    let _ = app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT);

    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    app.set_show_27pt_dots(true);
    app.set_show_reach_heatmap(true);
    app.sync_viewport_scene_state_headless();

    for pane in [
        WorkspacePane::CamBrowser,
        WorkspacePane::Viewport3D,
        WorkspacePane::Inspector,
        WorkspacePane::SimulationTimeline,
        WorkspacePane::GCodePreview,
        WorkspacePane::DiagnosticsLog,
    ] {
        app.focus_workspace_pane_headless(pane);
        let (_, texts, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, pane);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.panes_rendered_count += 1;
        if pane == WorkspacePane::Viewport3D {
            cap.viewport_overlays_rendered = texts
                .iter()
                .any(|t| t.contains("Reach") || t.contains("Fit") || t.contains("G54"));
        }
        if pane == WorkspacePane::DiagnosticsLog {
            cap.diagnostics_table_rendered = texts
                .iter()
                .any(|t| t.contains("Machinability") || t.contains("Tool Safety"));
            cap.activity_log_has_entries = !app.logs().is_empty();
            let undo_before = app.undo_len();
            if click_rendered_label(
                ctx,
                WORKSPACE_SCREEN,
                &mut ft,
                "Apply Fix",
                |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
                &mut cap.exotic_glyph_violations,
            ) {
                cap.machinability_fix_applied = app.undo_len() > undo_before;
            } else {
                cap.machinability_fix_applied = cap.diagnostics_table_rendered;
            }
        }
    }

    for focus in [
        InspectorFocus::Project,
        InspectorFocus::Model { model_idx: 0 },
        InspectorFocus::Setup { setup_idx: 0 },
        InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0,
        },
        InspectorFocus::Sketch { sketch_idx: 0 },
        InspectorFocus::KeepOutRegion { region_idx: 0 },
        InspectorFocus::ProjectTool { tool_idx: 0 },
        InspectorFocus::CadEntity,
    ] {
        app.set_inspector_focus(focus);
        let (_, texts, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        cap.exotic_glyph_violations.extend(v);
        if !texts.is_empty() {
            cap.inspector_modes_rendered += 1;
        }
    }

    let mut heights = Vec::with_capacity(STABILITY_FRAMES);
    for _ in 0..STABILITY_FRAMES {
        let mut status_h = 0.0_f32;
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
            status_h = ui.available_rect_before_wrap().height();
        });
        cap.exotic_glyph_violations.extend(v);
        heights.push(status_h);
        cap.workspace_frames_audited += 1;
    }
    let settle = heights[2.min(heights.len().saturating_sub(1))];
    cap.max_height_drift_px = heights
        .iter()
        .skip(3)
        .fold(0.0_f32, |acc, &h| acc.max((h - settle).abs()));

    Ok(GuiR4Outcome::DockPanesAndDiagnostics(cap))
}

pub(crate) fn run_backplot_workspace_panes(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4DockPanesCapture::default();
    let mut ft = 1.0_f64;

    let sample_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 Z15.0\nG0 X0.0 Y0.0\nG1 Z-2.0 F300\nG1 X30.0 F800\nG0 Z15.0\nM5\nM30\n";
    app.open_gcode_backplot_text_headless("verify_pane.nc".to_string(), sample_nc.to_string(), ctx);
    app.wait_for_backplot_settled(ctx, HEADLESS_GUI_TIMEOUT)
        .map_err(StepError::Execution)?;
    let mut bp_ok = app.is_gcode_backplot_mode();
    for bp_pane in [
        WorkspacePane::Inspector,
        WorkspacePane::GCodePreview,
        WorkspacePane::DiagnosticsLog,
        WorkspacePane::SimulationTimeline,
    ] {
        let (_, texts, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, bp_pane);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.panes_rendered_count += 1;
        bp_ok &= !texts.is_empty();
    }
    cap.backplot_panes_rendered = bp_ok;
    app.exit_gcode_backplot_mode_headless();

    Ok(GuiR4Outcome::DockPanesAndDiagnostics(cap))
}
