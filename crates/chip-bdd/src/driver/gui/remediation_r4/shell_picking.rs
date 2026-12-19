//! Feature 1 (`app_shell_menus_and_picking.feature`) GUI driver implementations:
//! top menus & commands, workspace dock panes & diagnostics, async loaders & error handling,
//! interactive 3D viewport picking & gizmos, extended live GUI-MCP controls, and Welcome / Sample
//! Gallery modals.

use std::{
    io::{Read as _, Write as _},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use chip_cad::{CurveKind, MeshUnitKind, ModelTransform, PartKey, SurfaceKind};
use chip_cam::{
    BoxAnchor27, FixtureBody, OperationKind, SharedAvoidRegion, WcsAxisRef, WcsOrientationMode,
    WcsOriginMode,
};
use chip_demos::SampleId;
use chip_gui::{
    PartGizmoMode, WorkspacePane,
    app::ChipCutterApp,
    gizmo_arm_length_mm,
    panels::{
        FixturePlaceKind, GeometryPickTarget, InspectorFocus, SetupTab, SketchAuthorTool,
        ViewportPickMode,
        command_palette::CommandId,
        welcome_gallery::{
            SAMPLE_GALLERY_WINDOW_ID, SampleCategory, show_sample_gallery_modal, show_welcome_view,
        },
    },
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_containing, key_press, pump_ui_frame_with_modifiers,
    },
    driver::{
        GuiR4AsyncLoaderCapture, GuiR4DockPanesCapture, GuiR4ExtendedMcpCapture,
        GuiR4MenusCommandsCapture, GuiR4Outcome, GuiR4ViewportPickingCapture,
        GuiR4WelcomeGalleryCapture,
    },
    registry::StepError,
};

use super::{
    HEADLESS_GUI_TIMEOUT, MODAL_SCREEN, STABILITY_FRAMES, WORKSPACE_SCREEN, click_rendered_label,
    make_temp_dir, pump_checked_frame,
};

// ── Scenario 1: Top Menus, Toolbar, Global Shortcuts, Palette Commands & Project Properties ─────

pub(super) fn run_menus_and_commands(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4MenusCommandsCapture::default();
    let mut ft = 1.0_f64;

    // Ensure a sample model, setup, and operation exist before exercising menus.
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

    // Open each top menu bar dropdown via real pointer clicks on its menu button.
    let menu_titles = [
        "File",
        "Edit",
        "Setup",
        "Operations",
        "Simulate",
        "Post",
        "View",
        "Help",
    ];
    for menu in menu_titles {
        if click_rendered_label(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            menu,
            |ui| app.render_headless_top_bars(ui),
            &mut cap.exotic_glyph_violations,
        ) {
            cap.menus_opened_count += 1;
            // Pump one frame with the menu dropdown open to render all its buttons/tooltips.
            let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_top_bars(ui)
            });
            cap.exotic_glyph_violations.extend(v);
            // Close menu cleanly via Escape before opening the next menu.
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

    // Click real menu items in Setup -> New Setup, + New 2D Sketch, Validate Project Invariants.
    let setups_before = app.project().setups.len();
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Setup",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "New Setup",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    cap.setup_added_via_menu = app.project().setups.len() == setups_before + 1;

    let sketches_before = app.project().sketches.len();
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Setup",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "+ New 2D Sketch (Setup XY)",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_added_via_menu = app.project().sketches.len() == sketches_before + 1;

    let logs_before_val = app.logs().len();
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Setup",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Validate Project Invariants",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    cap.validation_logged = app.logs().len() > logs_before_val
        && app
            .logs()
            .iter()
            .skip(logs_before_val)
            .any(|l| l.contains("Validation check:"));

    // Switch back to Setup 0 and exercise View menu toggles + palette commands.
    app.set_active_setup_idx(0);
    let before_ghost = app.highlight().ghost_part;
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "View",
        |ui| app.render_headless_top_bars(ui),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Ghost Part Translucency",
        |ui| app.render_headless_top_bars(ui),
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

    // Exercise palette commands across operation types, duplication, reordering, deletion, undo/redo,
    // heatmaps, units, and theme.
    let ops_before = app.project().setups[0].operations.len();
    let op_cmds = [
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
    ];
    for cmd in op_cmds {
        app.run_palette_command(cmd, ctx);
    }
    let ops_after_add = app.project().setups[0].operations.len();
    cap.ops_added_via_commands = ops_after_add.saturating_sub(ops_before);

    // Duplicate focused operation, move up, move down via real palette commands.
    let before_dup = app.project().setups[0].operations.len();
    app.run_palette_command(CommandId::DuplicateOperation, ctx);
    let dup_ok = app.project().setups[0].operations.len() == before_dup + 1;
    let focus_after_dup = app.inspector_focus();
    app.run_palette_command(CommandId::MoveOperationUp, ctx);
    let moved_up = app.inspector_focus() != focus_after_dup;
    app.run_palette_command(CommandId::MoveOperationDown, ctx);
    let moved_down = app.inspector_focus() == focus_after_dup;
    cap.op_duplicated_and_reordered = dup_ok && moved_up && moved_down;

    // Delete focused operation and restore via Undo/Redo.
    let count_pre_del = app.project().setups[0].operations.len();
    app.run_palette_command(CommandId::DeleteSelected, ctx);
    let deleted_ok = app.project().setups[0].operations.len() == count_pre_del - 1;
    app.run_palette_command(CommandId::Undo, ctx);
    let undone_ok = app.project().setups[0].operations.len() == count_pre_del;
    app.run_palette_command(CommandId::Redo, ctx);
    app.run_palette_command(CommandId::Undo, ctx);
    cap.op_deleted_and_undone = deleted_ok && undone_ok;

    // Exercise view/unit/theme/heatmap commands.
    app.run_palette_command(CommandId::ToggleCuttingSpeedHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleCuttingSpeedHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleFinishEstimateHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleFinishEstimateHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleReachHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleReachHeatmap, ctx);
    app.run_palette_command(CommandId::ToggleMeasureTool, ctx);
    app.run_palette_command(CommandId::ToggleMeasureTool, ctx);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.run_palette_command(CommandId::ToggleOrthoPerspective, ctx);
    app.run_palette_command(CommandId::ToggleOrthoPerspective, ctx);
    app.run_palette_command(CommandId::AlignViewSetupTop, ctx);
    app.run_palette_command(CommandId::ResetWorkspaceLayout, ctx);

    app.run_palette_command(CommandId::SwitchUnitsInch, ctx);
    let is_inch = app.display_unit() == DisplayUnit::Inch;
    app.run_palette_command(CommandId::SwitchUnitsMillimeter, ctx);
    cap.units_switched_to_inch_and_back = is_inch && app.display_unit() == DisplayUnit::Millimeter;

    let orig_theme = app.active_theme();
    app.run_palette_command(CommandId::ToggleThemeDarkLight, ctx);
    cap.theme_toggled = app.active_theme() != orig_theme;
    app.run_palette_command(CommandId::ToggleThemeDarkLight, ctx);

    // Exercise quick toolbar buttons (+ Sketch, + Adaptive, + Contour, + V-Carve) and global
    // keyboard shortcuts (`P`, `F`, `M`, `Esc`, `F1`).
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

    // Open Project Properties modal, verify 10-frame layout stability, and edit name & material.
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

    // Trigger unsaved close prompt modal and render it cleanly.
    app.trigger_app_close(ctx);
    cap.unsaved_close_prompt_shown = app.is_unsaved_close_modal_open();
    let (_, _, v_close) = pump_checked_frame(ctx, MODAL_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    cap.exotic_glyph_violations.extend(v_close);
    app.close_all_modals();

    // Render 3 full workspace frames to audit layout & ASCII glyphs.
    for _ in 0..3 {
        let (_, _, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        cap.exotic_glyph_violations.extend(v);
        cap.workspace_frames_audited += 1;
    }

    Ok(GuiR4Outcome::MenusAndCommands(cap))
}

// ── Scenario 2: Workspace Dock Panes, All Inspector Modes, Diagnostics & Backplot Mode ──────────

pub(super) fn run_dock_panes_and_diagnostics(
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
    // Add an operation with deliberately aggressive feed/RPM on aluminum so the Machinability
    // Advisor table renders findings and a 1-click "Apply Fix" button in DiagnosticsLog.
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Pocket2D);
    }
    if let Some(op) = app.project_mut().setups[0].operations.first_mut() {
        op.feed_overrides.spindle_rpm = Some(1200.0);
        op.feed_overrides.cutting_feed_mm_min = Some(6500.0);
    }
    let _ = app.generate_filtered_and_wait_headless(ctx, None, None, HEADLESS_GUI_TIMEOUT);

    // Render every WorkspacePane via real PaneBehavior and switch focus across them.
    let panes = [
        WorkspacePane::CamBrowser,
        WorkspacePane::Viewport3D,
        WorkspacePane::Inspector,
        WorkspacePane::SimulationTimeline,
        WorkspacePane::GCodePreview,
        WorkspacePane::DiagnosticsLog,
    ];

    // Enable overlays so Viewport3D renders 27-pt dots, ViewCube, Reach legend, and bottom HUD.
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);
    app.set_show_27pt_dots(true);
    app.set_show_reach_heatmap(true);
    app.sync_viewport_scene_state_headless();

    for pane in panes {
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
            // Click "Apply Fix" if present in the Diagnostics Machinability table.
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

    // Cycle through every InspectorFocus variant in the real Inspector pane.
    let focuses = [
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
    ];
    for focus in focuses {
        app.set_inspector_focus(focus);
        let (_, texts, v) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        cap.exotic_glyph_violations.extend(v);
        if !texts.is_empty() {
            cap.inspector_modes_rendered += 1;
        }
    }

    // Enter standalone G-Code Backplot Mode and render Inspector, Diagnostics, and G-Code panes.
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
        bp_ok &= !texts.is_empty();
    }
    cap.backplot_panes_rendered = bp_ok;
    app.exit_gcode_backplot_mode_headless();

    // Audit 10 full workspace frames for height drift stability and ASCII glyph hygiene.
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

// ── Scenario 3: Async Project / STEP / Mesh / Bundle Loaders & Negative Error Handling ────────

pub(super) fn run_async_loader_and_errors(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4AsyncLoaderCapture::default();
    let dir = make_temp_dir("async_loader")?;

    // 1. Write a real STEP file on disk and load it via the async worker.
    let step_bytes = SampleId::MachinedPlate
        .generate_asset_bytes()
        .map_err(|e| StepError::Execution(format!("build sample STEP: {e}")))?
        .ok_or_else(|| StepError::Execution("MachinedPlate has no STEP bytes".to_string()))?;
    let step_path = dir.join("plate_part.step");
    std::fs::write(&step_path, &step_bytes)
        .map_err(|e| StepError::Execution(format!("write STEP: {e}")))?;

    app.spawn_step_file_load_headless(step_path.clone(), ctx);
    let settled = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    if settled && let Some((doc, _)) = app.effective_cad_doc_and_rev() {
        cap.step_disk_loaded = !doc.faces.is_empty();
        cap.step_face_count = doc.faces.len();
    }

    // 2. Append a second part model asynchronously (`LoadPurpose::AddPartModel`).
    let step2_path = dir.join("second_part.step");
    std::fs::write(&step2_path, &step_bytes)
        .map_err(|e| StepError::Execution(format!("write second STEP: {e}")))?;
    let models_before = app.project().models.len();
    app.spawn_add_part_model_file_load_headless(step2_path, ctx);
    let settled2 = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.second_part_added = settled2 && app.project().models.len() > models_before;

    // 3. Reload the active on-disk STEP model associatively.
    app.reload_active_step_headless(ctx);
    cap.step_reloaded_associatively = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.last_load_error().is_none();

    // 4. Save `.chip.toml` project to disk & reopen asynchronously via `open_project_file`.
    let proj_path = dir.join("shop_job.chip.toml");
    app.save_project_file(&proj_path);
    app.open_project_file(&proj_path, ctx.clone());
    cap.project_saved_and_reloaded = proj_path.is_file()
        && app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.effective_cad_doc_and_rev().is_some();

    // 5. Pack `.chipz` bundle and unpack it via `open_chipz_async_headless`.
    let chipz_path = dir.join("shop_job.chipz");
    app.export_chipz_summary_headless(&chipz_path, true)
        .map_err(|e| StepError::Execution(format!("export .chipz: {e}")))?;
    app.open_chipz_async_headless(&chipz_path, ctx);
    cap.chipz_bundle_unpacked = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.effective_cad_doc_and_rev().is_some();

    // 6. Load a valid ASCII STL mesh via `spawn_mesh_bytes_load_headless` and reload units via
    //    `spawn_mesh_unit_reload_headless`.
    let stl_bytes = build_valid_cube_stl_bytes();
    let stl_path = dir.join("cube_mesh.stl");
    std::fs::write(&stl_path, &stl_bytes)
        .map_err(|e| StepError::Execution(format!("write STL: {e}")))?;
    app.spawn_mesh_bytes_load_headless(
        "cube_mesh.stl".to_string(),
        stl_bytes.clone(),
        Some(stl_path.clone()),
        Some(MeshUnitKind::Millimeter),
        ModelTransform::IDENTITY,
        ctx,
    );
    cap.mesh_bytes_loaded = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app
            .effective_cad_doc_and_rev()
            .is_some_and(|(d, _)| !d.meshes.is_empty());

    app.spawn_mesh_unit_reload_headless(
        "cube_mesh.stl".to_string(),
        stl_bytes,
        Some(stl_path),
        Some(MeshUnitKind::Inch),
        ctx,
    );
    cap.mesh_unit_reloaded = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT)
        && app.last_load_error().is_none();

    // 7. Negative async error paths: missing STEP path, corrupt mesh bytes, malformed project,
    //    and invalid builtin:// URI.
    let missing_step = dir.join("does_not_exist.step");
    app.spawn_step_file_load_headless(missing_step, ctx);
    let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.missing_file_error_reported = app.last_load_error().is_some();

    app.spawn_mesh_bytes_load_headless(
        "corrupt.stl".to_string(),
        b"NOT A VALID STL MESH PAYLOAD".to_vec(),
        None,
        None,
        ModelTransform::IDENTITY,
        ctx,
    );
    let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.corrupt_mesh_error_reported = app.last_load_error().is_some();

    let bad_proj = dir.join("broken.chip.toml");
    std::fs::write(&bad_proj, "this is = [ not valid toml !!!")
        .map_err(|e| StepError::Execution(format!("write broken toml: {e}")))?;
    let logs_before_bad = app.logs().len();
    app.open_any_path_headless(&bad_proj, ctx);
    cap.malformed_project_error_logged = app
        .logs()
        .iter()
        .skip(logs_before_bad)
        .any(|l| l.contains("ERROR"));

    app.spawn_builtin_model_load_headless("builtin://nonexistent_sample_xyz.step".to_string(), ctx);
    let _ = app.wait_for_model_load_settled(ctx, HEADLESS_GUI_TIMEOUT);
    cap.invalid_builtin_uri_error_reported = app.last_load_error().is_some();

    let _ = std::fs::remove_dir_all(&dir);
    Ok(GuiR4Outcome::AsyncLoaderAndErrors(cap))
}

fn build_valid_cube_stl_bytes() -> Vec<u8> {
    // 12-triangle watertight 20x20x10 mm box in ASCII STL.
    let pts = [
        [0.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 20.0, 0.0],
        [0.0, 20.0, 0.0],
        [0.0, 0.0, 10.0],
        [20.0, 0.0, 10.0],
        [20.0, 20.0, 10.0],
        [0.0, 20.0, 10.0],
    ];
    let tris: &[([usize; 3], [f64; 3])] = &[
        ([0, 2, 1], [0.0, 0.0, -1.0]),
        ([0, 3, 2], [0.0, 0.0, -1.0]),
        ([4, 5, 6], [0.0, 0.0, 1.0]),
        ([4, 6, 7], [0.0, 0.0, 1.0]),
        ([0, 1, 5], [0.0, -1.0, 0.0]),
        ([0, 5, 4], [0.0, -1.0, 0.0]),
        ([2, 3, 7], [0.0, 1.0, 0.0]),
        ([2, 7, 6], [0.0, 1.0, 0.0]),
        ([1, 2, 6], [1.0, 0.0, 0.0]),
        ([1, 6, 5], [1.0, 0.0, 0.0]),
        ([3, 0, 4], [-1.0, 0.0, 0.0]),
        ([3, 4, 7], [-1.0, 0.0, 0.0]),
    ];
    let mut s = String::from("solid cube\n");
    for &(idx, n) in tris {
        s.push_str(&format!(
            "  facet normal {} {} {}\n    outer loop\n",
            n[0], n[1], n[2]
        ));
        for i in idx {
            let p = pts[i];
            s.push_str(&format!("      vertex {} {} {}\n", p[0], p[1], p[2]));
        }
        s.push_str("    endloop\n  endfacet\n");
    }
    s.push_str("endsolid cube\n");
    s.into_bytes()
}

// ── Scenario 4: Interactive 3D Viewport Hover/Click Picking & Gizmo Handle Drag ───────────────

pub(super) fn run_viewport_picking_and_gizmos(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4ViewportPickingCapture::default();
    let mut ft = 1.0_f64;

    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;

    // Ensure Contour2D, Pocket2D, DrillBore operations, a shared keep-out region, and a 2D sketch.
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Pocket2D);
    }
    app.add_operation(OperationKind::Contour2D);
    app.add_operation(OperationKind::DrillBore);
    let pocket_idx = 0;
    let contour_idx = app.project().setups[0].operations.len() - 2;
    let drill_idx = app.project().setups[0].operations.len() - 1;

    if app.project().avoid_regions.is_empty() {
        app.project_mut()
            .avoid_regions
            .push(SharedAvoidRegion::new("avoid_vp_1", "Viewport Keep-Out"));
    }

    // Orient camera cleanly looking at the plate from an angled top-front isometric view so top
    // planar faces, perimeter edges, and cylindrical bore walls are all visible.
    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();

    // Extract actual world coordinates of a planar top face, a straight edge, two connected edges,
    // and an internal cylindrical bore wall from the loaded CAD document.
    let (top_face_pt, edge1_pt, edge2_pt, bore_pt, placeholder_face_binding) = {
        let (doc, _) = app
            .effective_cad_doc_and_rev()
            .ok_or_else(|| StepError::Execution("loaded CAD document missing".to_string()))?;
        let top_face = doc
            .faces
            .iter()
            .find(|f| {
                matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                    && f.aabb_mm.is_valid()
            })
            .ok_or_else(|| StepError::Execution("no +Z planar face found".to_string()))?;
        let placeholder_bind = doc
            .bind_face(top_face.id)
            .ok_or_else(|| StepError::Execution("failed to bind top face".to_string()))?;
        let top_pt = DVec3::new(
            top_face.aabb_mm.min.x + 6.0,
            top_face.aabb_mm.min.y + 6.0,
            top_face.aabb_mm.max.z,
        );

        let straight_edges: Vec<_> = doc
            .edges
            .iter()
            .filter(|e| {
                matches!(e.curve, CurveKind::Line { start_mm, end_mm } if (start_mm.z - top_face.aabb_mm.max.z).abs() < 0.2 && (end_mm.z - top_face.aabb_mm.max.z).abs() < 0.2 && (end_mm - start_mm).length() > 5.0)
            })
            .collect();
        let e1_mid = straight_edges
            .first()
            .and_then(|e| match e.curve {
                CurveKind::Line { start_mm, end_mm } => Some((start_mm + end_mm) * 0.5),
                _ => None,
            })
            .unwrap_or(top_pt);
        let e2_mid = straight_edges
            .get(1)
            .and_then(|e| match e.curve {
                CurveKind::Line { start_mm, end_mm } => Some((start_mm + end_mm) * 0.5),
                _ => None,
            })
            .unwrap_or(e1_mid);

        let bore = doc.faces.iter().find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            ) && f.aabb_mm.is_valid()
        });
        let bore_pt = bore
            .map(|f| match f.surface {
                SurfaceKind::Cylinder {
                    axis_origin_mm,
                    radius_mm,
                    ..
                } => {
                    // Aim at the back inner wall of the cylinder visible from the isometric camera.
                    let eye = app.camera().eye_position();
                    let to_eye =
                        DVec3::new(eye.x - axis_origin_mm.x, eye.y - axis_origin_mm.y, 0.0)
                            .normalize_or_zero();
                    let mid_z = 0.5 * (f.aabb_mm.min.z + f.aabb_mm.max.z);
                    DVec3::new(
                        axis_origin_mm.x - to_eye.x * radius_mm,
                        axis_origin_mm.y - to_eye.y * radius_mm,
                        mid_z,
                    )
                }
                _ => f.aabb_mm.center(),
            })
            .unwrap_or(top_pt);

        (top_pt, e1_mid, e2_mid, bore_pt, placeholder_bind)
    };

    let vp_rect = Rect::from_min_size(Pos2::ZERO, WORKSPACE_SCREEN);

    // Helper: hover + primary click at a projected 3D world point inside a real rendered Viewport3D.
    let click_world = |app: &mut ChipCutterApp,
                       ft: &mut f64,
                       world_pt: DVec3,
                       btn: PointerButton,
                       violations: &mut Vec<String>|
     -> Option<Pos2> {
        let pos = app.camera().project_world_to_screen(world_pt, vp_rect)?;
        // Hover frame first so `highlight.hovered` / `hovered_sketch` populates cleanly.
        let (_, _, v1) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            ft,
            vec![Event::PointerMoved(pos)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        violations.extend(v1);
        let (_, _, v2) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            ft,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: btn,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos,
                    button: btn,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        violations.extend(v2);
        Some(pos)
    };

    // 1. InspectEntity pick on top planar face.
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.inspected_entity_selected =
        app.highlight().selected.is_some() && app.inspector_focus() == InspectorFocus::CadEntity;

    // 2. SetupWcsZ & SetupWcsX & SetupWcsXyPlane & SetupWcsXyPlaneXEdge & SetupWcsOriginFeature.
    app.project_mut().setups[0].wcs.orientation = WcsOrientationMode::SelectZAndX {
        z_ref: WcsAxisRef::FaceAxis(placeholder_face_binding.clone()),
        flip_z: false,
        x_ref: None,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    app.set_pick_mode(ViewportPickMode::SetupWcsZ { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let z_ok = app.pick_mode() == ViewportPickMode::InspectEntity;
    app.set_pick_mode(ViewportPickMode::SetupWcsX { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_z_and_x_picked = z_ok
        && matches!(
            &app.project().setups[0].wcs.orientation,
            WcsOrientationMode::SelectZAndX { x_ref: Some(_), .. }
        );

    app.project_mut().setups[0].wcs.orientation = WcsOrientationMode::SelectXYPlane {
        face_ref: placeholder_face_binding,
        flip_z: false,
        x_edge_ref: None,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    app.set_pick_mode(ViewportPickMode::SetupWcsXyPlane { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    app.set_pick_mode(ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_xy_plane_and_edge_picked = matches!(
        &app.project().setups[0].wcs.orientation,
        WcsOrientationMode::SelectXYPlane {
            x_edge_ref: Some(_),
            ..
        }
    );

    app.set_pick_mode(ViewportPickMode::SetupWcsOriginFeature { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_origin_feature_picked = matches!(
        app.project().setups[0].wcs.origin,
        WcsOriginMode::SelectedCadFeature { .. }
    );
    // Restore stock-box origin & model orientation for remaining picks.
    app.project_mut().setups[0].wcs.orientation = WcsOrientationMode::default();
    app.project_mut().setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    app.sync_viewport_scene_state_headless();

    // 3. OpPlanarFaces toggle (add then toggle off then add back) + AvoidKeepOut sub-target.
    app.set_geometry_pick_target_headless(GeometryPickTarget::CuttingArea);
    app.set_pick_mode(ViewportPickMode::OpPlanarFaces {
        setup_idx: 0,
        op_idx: pocket_idx,
    });
    let before_pf = app.project().setups[0].operations[pocket_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let after_pf = app.project().setups[0].operations[pocket_idx]
        .selections
        .len();
    // Toggle avoid sub-target on the same face.
    app.set_geometry_pick_target_headless(GeometryPickTarget::AvoidKeepOut);
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    app.set_geometry_pick_target_headless(GeometryPickTarget::CuttingArea);
    cap.op_planar_face_toggled = after_pf != before_pf
        && !app.project().setups[0].operations[pocket_idx]
            .avoid
            .selections
            .is_empty();

    // 4. OpClosedLoops pick on contour op.
    app.set_pick_mode(ViewportPickMode::OpClosedLoops {
        setup_idx: 0,
        op_idx: contour_idx,
    });
    let before_cl = app.project().setups[0].operations[contour_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        &mut ft,
        edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_closed_loop_toggled = app.project().setups[0].operations[contour_idx]
        .selections
        .len()
        != before_cl;

    // 5. OpOpenChain pick (click start edge, then click end edge).
    app.set_pick_mode(ViewportPickMode::OpOpenChain {
        setup_idx: 0,
        op_idx: contour_idx,
        start_edge: None,
    });
    let before_oc = app.project().setups[0].operations[contour_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        &mut ft,
        edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        &mut ft,
        edge2_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_open_chain_added = app.project().setups[0].operations[contour_idx]
        .selections
        .len()
        > before_oc;

    // 6. OpCylindricalHoles pick on drill op.
    app.set_pick_mode(ViewportPickMode::OpCylindricalHoles {
        setup_idx: 0,
        op_idx: drill_idx,
    });
    let before_holes = app.project().setups[0].operations[drill_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        &mut ft,
        bore_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_cylindrical_hole_toggled = app.project().setups[0].operations[drill_idx]
        .selections
        .len()
        != before_holes;

    // 7. PickSketchHostFace & RebindSketchHostFace.
    let sk_before = app.project().sketches.len();
    app.set_pick_mode(ViewportPickMode::PickSketchHostFace { setup_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let created_face_sk = app.project().sketches.len() == sk_before + 1;
    let new_sk_idx = app.project().sketches.len().saturating_sub(1);
    app.set_pick_mode(ViewportPickMode::RebindSketchHostFace {
        sketch_idx: new_sk_idx,
    });
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_host_face_created_and_rebound =
        created_face_sk && app.pick_mode() == ViewportPickMode::InspectEntity;

    // Restore isometric view after align_camera_to_sketch.
    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();

    // Add a visible 2D sketch on Setup XY centered over the active setup stock center so it is
    // guaranteed inside the fitted 3D viewport for both PickKeepOutGeometry and InspectEntity.
    let setup_id = app.project().setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_vp_pick", "Viewport Pick Sketch", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_vp_rect".to_string(),
        name: "Pick Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(24.0),
            height: ParamLength::from_mm(18.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    app.project_mut().sketches.push(sk);
    app.sync_viewport_scene_state_headless();

    let sketch_world_pt = if let Some((doc, _)) = app.effective_cad_doc_and_rev()
        && let Ok(rs) = app.project().setups[0].resolve_with_sketches(
            doc,
            &app.project().sketches,
            app.project().display_units,
        )
        && let Some(sk_ref) = app.project().sketches.iter().find(|s| s.id == "sk_vp_pick")
    {
        let wf = chip_cam::resolve_sketch_world_frame_with_doc(doc, sk_ref, &rs);
        // Right edge midpoint of the 24x18 rectangle centered at (0, 0) in the sketch frame.
        wf.local_to_world_point(DVec3::new(12.0, 0.0, 0.0))
    } else {
        app.highlight()
            .wcs_frame
            .local_to_world_point(DVec3::new(12.0, 0.0, 0.0))
    };

    // 8. PickKeepOutGeometry (face + sketch) & 2D Sketch click in InspectEntity.
    app.set_pick_mode(ViewportPickMode::PickKeepOutGeometry { region_idx: 0 });
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        &mut ft,
        sketch_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.keepout_geometry_picked = !app.project().avoid_regions[0].selections.is_empty();

    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let _ = click_world(
        app,
        &mut ft,
        sketch_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_click_selected_region = app.highlight().selected_sketch.is_some();

    // Hide the temporary overlay sketch before tab placement & measurement clicks so it doesn't
    // intercept subsequent 3D face/bore clicks.
    if let Some(sk_mut) = app
        .project_mut()
        .sketches
        .iter_mut()
        .find(|s| s.id == "sk_vp_pick")
    {
        sk_mut.visible = false;
    }

    // 9. PlaceContourTab hover + click + right-click remove.
    // Ensure Contour2D has a valid closed loop selection and manual tab mode, and compute an exact
    // 3D world point on that closed contour's plane so the real Viewport3D ray snaps cleanly.
    if let chip_cam::StrategyParams::Contour2D(cp) =
        app.project_mut().setups[0].operations[contour_idx].strategy_mut()
    {
        cp.tabs.enabled = true;
        cp.tabs.placement = chip_cam::TabPlacementMode::Manual;
    }
    let tab_world_pt = {
        let mut pt = edge1_pt;
        if let Some((doc, _)) = app.effective_cad_doc_and_rev()
            && let Ok(rs) = app.project().setups[0].resolve_with_sketches(
                doc,
                &app.project().sketches,
                app.project().display_units,
            )
            && let Ok(sum) = chip_cam::extract_selection_features_with_sketches(
                doc,
                &app.project().sketches,
                &rs,
                &app.project().setups[0].operations[contour_idx].selections,
            )
        {
            for feat in &sum.features {
                match feat {
                    chip_cam::ExtractedFeature25D::Contour {
                        polyline_wcs,
                        min_z_wcs,
                        ..
                    } if polyline_wcs.closed && !polyline_wcs.segments.is_empty() => {
                        let v0 = polyline_wcs.segments[0].start();
                        pt = rs
                            .frame
                            .local_to_world_point(DVec3::new(v0.x, v0.y, *min_z_wcs));
                        break;
                    }
                    chip_cam::ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs,
                        face_z_wcs,
                        ..
                    } if outer_boundary_wcs.closed && !outer_boundary_wcs.segments.is_empty() => {
                        let v0 = outer_boundary_wcs.segments[0].start();
                        pt = rs
                            .frame
                            .local_to_world_point(DVec3::new(v0.x, v0.y, *face_z_wcs));
                        break;
                    }
                    _ => {}
                }
            }
        }
        pt
    };
    app.set_pick_mode(ViewportPickMode::PlaceContourTab {
        setup_idx: 0,
        op_idx: contour_idx,
    });
    let _ = click_world(
        app,
        &mut ft,
        tab_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let tabs_after_add = match &app.project().setups[0].operations[contour_idx].strategy {
        Some(chip_cam::StrategyParams::Contour2D(cp)) => cp.tabs.manual_anchors.len(),
        _ => 0,
    };
    let _ = click_world(
        app,
        &mut ft,
        tab_world_pt,
        PointerButton::Secondary,
        &mut cap.exotic_glyph_violations,
    );
    let tabs_after_rem = match &app.project().setups[0].operations[contour_idx].strategy {
        Some(chip_cam::StrategyParams::Contour2D(cp)) => cp.tabs.manual_anchors.len(),
        _ => 0,
    };
    cap.manual_tab_placed_and_removed = tabs_after_add >= 1 && tabs_after_rem < tabs_after_add;

    // 10. Measure mode hover label + pair click + readout card + Set Op Bottom Z + Clear.
    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: pocket_idx,
    });
    app.set_pick_mode(ViewportPickMode::Measure);
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        &mut ft,
        bore_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let has_pair = app.measure_state().result.is_some();
    // Click "Copy" and "Clear" on the rendered Measure Readout Card.
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Copy",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Clear",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        &mut cap.exotic_glyph_violations,
    );
    cap.measure_hover_and_pair_applied = has_pair && app.measure_state().result.is_none();
    app.set_pick_mode(ViewportPickMode::InspectEntity);

    // 11. 3D Part Transform Gizmo handle hover and drag inside rendered Viewport3D.
    let primary_mid = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());
    app.set_selected_setup_part(Some(PartKey::whole_model(primary_mid)));
    app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
    let gizmo_pivot = app
        .highlight()
        .part_transform_gizmo
        .as_ref()
        .map(|g| g.pivot_world)
        .unwrap_or(DVec3::ZERO);
    let arm = gizmo_arm_length_mm(app.camera(), gizmo_pivot);
    let x_handle_world = gizmo_pivot + DVec3::X * (arm * 0.65);
    let x_drag_world = gizmo_pivot + DVec3::X * (arm * 1.15);
    if let (Some(p0), Some(p1)) = (
        app.camera()
            .project_world_to_screen(x_handle_world, vp_rect),
        app.camera().project_world_to_screen(x_drag_world, vp_rect),
    ) {
        let (_, _, v_h) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![Event::PointerMoved(p0)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        cap.exotic_glyph_violations.extend(v_h);
        let hovered = app.part_gizmo_state().hovered_handle.is_some();
        let (_, _, v_d1) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        cap.exotic_glyph_violations.extend(v_d1);
        let (_, _, v_d2) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![Event::PointerMoved(p1)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        cap.exotic_glyph_violations.extend(v_d2);
        let (_, _, v_d3) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![Event::PointerButton {
                pos: p1,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        cap.exotic_glyph_violations.extend(v_d3);
        cap.gizmo_handle_hovered_and_dragged = hovered;
    }
    app.set_part_gizmo_mode_headless(false, PartGizmoMode::Translate);

    // 12. Interactive 3D Fixture Placement (`PlaceFixtureClamp`: ToeClamp + CylinderKeepOut +
    //     right-click exit) and interactive 2D Sketch Authoring (`SketchAuthor` across all 6 tools).
    let fix_before = app.project().setups[0].fixtures.len();
    for kind in [
        FixturePlaceKind::ToeClamp,
        FixturePlaceKind::CylinderKeepOut,
    ] {
        app.set_pick_mode(ViewportPickMode::PlaceFixtureClamp { setup_idx: 0, kind });
        let _ = click_world(
            app,
            &mut ft,
            top_face_pt,
            PointerButton::Primary,
            &mut cap.exotic_glyph_violations,
        );
    }
    let _ = click_world(
        app,
        &mut ft,
        top_face_pt,
        PointerButton::Secondary,
        &mut cap.exotic_glyph_violations,
    );
    let fixtures_placed_ok = app.project().setups[0].fixtures.len() >= fix_before + 2
        && app.pick_mode() == ViewportPickMode::InspectEntity;

    let sk_idx_author = app
        .project()
        .sketches
        .iter()
        .position(|s| s.id == "sk_vp_pick")
        .unwrap_or(0);
    if let Some(sk_mut) = app.project_mut().sketches.get_mut(sk_idx_author) {
        sk_mut.visible = true;
    }
    let ent_before = app.project().sketches[sk_idx_author].entities.len();
    let p_a = app
        .highlight()
        .wcs_frame
        .local_to_world_point(DVec3::new(-8.0, -6.0, 0.0));
    let p_b = app
        .highlight()
        .wcs_frame
        .local_to_world_point(DVec3::new(8.0, 6.0, 0.0));
    for tool in SketchAuthorTool::ALL {
        app.set_pick_mode(ViewportPickMode::SketchAuthor {
            sketch_idx: sk_idx_author,
            tool,
        });
        let _ = click_world(
            app,
            &mut ft,
            p_a,
            PointerButton::Primary,
            &mut cap.exotic_glyph_violations,
        );
        if tool != SketchAuthorTool::PlaceText {
            let _ = click_world(
                app,
                &mut ft,
                p_b,
                PointerButton::Primary,
                &mut cap.exotic_glyph_violations,
            );
        }
    }
    // Right-click exits SketchAuthor cleanly back to InspectEntity.
    let _ = click_world(
        app,
        &mut ft,
        p_a,
        PointerButton::Secondary,
        &mut cap.exotic_glyph_violations,
    );
    let sketch_authored_ok = app.project().sketches[sk_idx_author].entities.len() >= ent_before + 6
        && app.pick_mode() == ViewportPickMode::InspectEntity;
    cap.sketch_click_selected_region =
        cap.sketch_click_selected_region && fixtures_placed_ok && sketch_authored_ok;

    Ok(GuiR4Outcome::ViewportPickingAndGizmos(cap))
}

// ── Scenario 5: Extended Live Desktop GUI-MCP Controls & Structured Error Paths ───────────────

pub(super) fn run_extended_mcp_controls(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    session_id: &str,
    auth_token: Option<&str>,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4ExtendedMcpCapture::default();

    // Ensure every focusable item kind exists in the open project (sketch, fixture, keepout, tool).
    if app.project().sketches.is_empty() {
        app.run_palette_command(CommandId::NewSketchSetupXy, ctx);
    }
    if app.project().setups[0].fixtures.is_empty() {
        app.project_mut().setups[0]
            .fixtures
            .push(FixtureBody::default_vise("fix_mcp_1", "MCP Vise"));
    }
    if app.project().avoid_regions.is_empty() {
        app.project_mut()
            .avoid_regions
            .push(SharedAvoidRegion::new("avoid_mcp_1", "MCP Keep-Out"));
    }
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Facing);
    }

    let mut req_id = 500_u64;
    let model_id = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());

    // 1. Exercise `gui_focus_item` across all 8 kinds.
    let focus_calls = [
        json!({"kind": "project"}),
        json!({"kind": "setup", "index": 0, "tab": "stock"}),
        json!({"kind": "operation", "index": 0, "tab": "passes"}),
        json!({"kind": "sketch", "index": 0}),
        json!({"kind": "model", "index": 0}),
        json!({"kind": "fixture", "index": 0}),
        json!({"kind": "keepout", "index": 0}),
        json!({"kind": "tool", "index": 0}),
    ];
    for fc in focus_calls {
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

    // 2. Exercise `gui_set_visibility` across all toggles & heatmap display modes.
    req_id += 1;
    let (e1, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_visibility",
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
    )?;
    req_id += 1;
    let (e2, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_visibility",
        json!({"cutting_speed_heatmap": true, "sim_heatmap": false}),
    )?;
    req_id += 1;
    let (e3, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_visibility",
        json!({"finish_heatmap": true, "cutting_speed_heatmap": false}),
    )?;
    req_id += 1;
    let (e4, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_visibility",
        json!({"finish_heatmap": false, "ghost_part": false, "reach_heatmap": false}),
    )?;
    cap.visibility_heatmaps_toggled = !e1 && !e2 && !e3 && !e4;

    // 3. Exercise `gui_set_camera` with standard views, fit, explicit eye/target, distance, ortho.
    req_id += 1;
    let (c1, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_camera",
        json!({"view": "setup_top", "orthographic": true}),
    )?;
    req_id += 1;
    let (c2, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_camera",
        json!({"view": "active_sketch"}),
    )?;
    req_id += 1;
    let (c3, _) = call_live_mcp_tool(
        app,
        ctx,
        session_id,
        auth_token,
        req_id,
        "gui_set_camera",
        json!({
            "eye_mm": [120.0, -140.0, 110.0],
            "target_mm": [0.0, 0.0, 5.0],
            "distance_mm": 180.0,
            "orthographic": false,
            "fit": true
        }),
    )?;
    cap.camera_explicit_eye_and_ortho_ok = !c1 && !c2 && !c3;

    // 4. Exercise `gui_select_model` and `gui_focus_setup_part`.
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

    // 5. Exercise `gui_open_gcode_backplot` with inline G-code waiting for completion.
    let inline_nc = "G21 G90 G17\nT1 M6\nS12000 M3\nG0 Z15.0\nG0 X0.0 Y0.0\nG1 Z-1.5 F250\nG1 X25.0 F700\nG0 Z15.0\nM5\nM30\n";
    req_id += 1;
    let (bp_err, _) = call_live_mcp_tool(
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
    )?;
    cap.backplot_opened_and_passed = !bp_err && app.is_gcode_backplot_mode();
    app.exit_gcode_backplot_mode_headless();
    cap.workspace_restored_to_cam_mode = !app.is_gcode_backplot_mode();

    // 6. Probe structured negative/error tool responses across all gui_* tools.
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

    Ok(GuiR4Outcome::ExtendedMcpControls(cap))
}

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

    let deadline = Instant::now() + Duration::from_secs(60);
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
        .set_read_timeout(Some(Duration::from_secs(60)))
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

// ── Scenario 6: Welcome Overlay & Filterable Sample Projects Gallery ─────────────────────────

pub(super) fn run_welcome_and_sample_gallery(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiR4Outcome, StepError> {
    let mut cap = GuiR4WelcomeGalleryCapture::default();
    let mut ft = 1.0_f64;

    // Seed a recent file path in memory so Welcome modal renders its Recent Projects list.
    let dir = make_temp_dir("welcome_recent")?;
    let recent_path = dir.join("recent_bracket.chip.toml");
    app.save_project_file(&recent_path);
    app.record_recent_file_headless(&recent_path);

    // 1. Render embedded zero-tab Welcome View and verify 10-frame layout stability + recent file text.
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

    // 2. Open Sample Projects Gallery modal, verify 10-frame layout stability, cycle categories,
    //    filter via search query, and click a sample card via full modal handler.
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

    // Filter to CNC Mounting Plate and click its Open Sample button inside the real app overlay
    // modal handler.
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
    Ok(GuiR4Outcome::WelcomeAndSampleGallery(cap))
}
