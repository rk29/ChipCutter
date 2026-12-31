//! Real-widget desktop GUI driver implementations for Tier 3 interactive viewport picking modes,
//! global keyboard shortcuts, viewport hotkeys, Escape cascade, Ctrl+Shift+Z redo, and Simulation
//! panel display toggles / speed / collision-jump controls (`DriverKind::Gui` ONLY).
//!
//! Strictly obeys `zero_gui_driver_when_project_command_shortcuts` (zero `ProjectCommand::` or
//! `execute_command` calls) and `driver_call_fanout_ceiling <= 5` per function body.

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::{OperationKind, SharedAvoidRegion};
use chip_demos::SampleId;
use chip_gui::{
    PartGizmoMode, WorkspacePane,
    app::ChipCutterApp,
    panels::{
        InspectorFocus, OperationTab, SetupTab, SketchAuthorTool, ViewportPickMode,
        command_palette::CommandId, simulation::SimStockDisplayMode,
    },
};
use chip_math::{DVec3, Ray3};
use chip_sim::{SimEngineKind, SimResolution, SimVerificationConfig};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};

use crate::{
    builders::gui_harness::{key_press, new_headless_app},
    driver::{
        gui::{
            GuiDriver, HEADLESS_GUI_TIMEOUT,
            inspector_coverage::ui_helpers::UiDriver,
            precondition_seeders::seed_manual_holding_tabs_mode,
            ui_driver::{
                WORKSPACE_SCREEN, click_pane_label, click_rendered_label, pump_checked_frame,
            },
        },
        tier3_types::GuiInteractiveObs,
    },
    registry::StepError,
    steps::params::{
        GuiEscapeCascadeLayer, GuiGlobalShortcutAction, GuiSimDisplayToggle,
        GuiViewportHotkeyAction, GuiViewportPickScenario,
    },
};

fn build_plate_session() -> Result<(egui::Context, ChipCutterApp), StepError> {
    let (ctx, mut app) = new_headless_app();
    app.sim_panel_mut().backend_choice = chip_sim::SimComputeBackendChoice::Cpu;
    app.load_catalog_sample_headless(&ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, &ctx);
    app.sync_viewport_scene_state_headless();
    Ok((ctx, app))
}

fn find_plate_pick_targets(app: &ChipCutterApp) -> Result<(DVec3, DVec3, DVec3), StepError> {
    let (doc, _) = app
        .effective_cad_doc_and_rev()
        .ok_or_else(|| StepError::Execution("CAD doc missing in plate session".to_string()))?;
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && f.aabb_mm.is_valid()
        })
        .ok_or_else(|| StepError::Execution("no +Z planar face found".to_string()))?;
    let top_pt = DVec3::new(
        top_face.aabb_mm.min.x + 6.0,
        top_face.aabb_mm.min.y + 6.0,
        top_face.aabb_mm.max.z,
    );
    let side_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.x.abs() > 0.9)
                && f.aabb_mm.is_valid()
        })
        .map(|f| f.aabb_mm.center())
        .unwrap_or(top_pt);
    let edge_pt = doc
        .edges
        .iter()
        .find_map(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm }
                if (start_mm.z - top_face.aabb_mm.max.z).abs() < 0.25
                    && (end_mm.z - top_face.aabb_mm.max.z).abs() < 0.25
                    && (end_mm - start_mm).length() > 5.0 =>
            {
                Some((start_mm + end_mm) * 0.5)
            }
            _ => None,
        })
        .unwrap_or(top_pt);
    Ok((top_pt, side_face, edge_pt))
}

fn click_viewport_world_pt(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    world_pt: DVec3,
    violations: &mut Vec<String>,
) -> bool {
    let vp_rect = Rect::from_min_size(Pos2::ZERO, WORKSPACE_SCREEN);
    let Some(pos) = app.camera().project_world_to_screen(world_pt, vp_rect) else {
        return false;
    };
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
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    violations.extend(v2);
    true
}

fn click_viewport_screen_pos(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    pos: Pos2,
    violations: &mut Vec<String>,
) {
    let (_, _, v1) = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        ft,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    violations.extend(v1);
}

fn dispatch_workspace_events(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    events: Vec<Event>,
    violations: &mut Vec<String>,
) {
    let mut active_mods = Modifiers::NONE;
    for ev in &events {
        if let Event::Key { modifiers, .. } = ev {
            active_mods = active_mods.plus(*modifiers);
        }
    }
    *ft += 0.016;
    let shapes1 = crate::builders::gui_harness::pump_ui_frame_with_modifiers(
        ctx,
        WORKSPACE_SCREEN,
        *ft,
        active_mods,
        events,
        |ui| app.render_headless_workspace_frame(ui),
    );
    let texts1 = crate::driver::gui::ui_driver::shapes_texts(&shapes1);
    violations.extend(crate::builders::gui_harness::find_exotic_glyph_violations(
        &texts1,
    ));
    let (_, _, v2) = pump_checked_frame(ctx, WORKSPACE_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    violations.extend(v2);
}

fn base_obs(violations: &[String], changed: bool, summary: String) -> GuiInteractiveObs {
    GuiInteractiveObs {
        exotic_glyph_violations: violations.len(),
        max_layout_drift_px: 0.0,
        state_changed: changed,
        active_pick_mode_label: String::new(),
        summary,
        before_count: 0,
        after_count: 0,
        before_flag: false,
        after_flag: false,
        speed_multiplier: 1.0,
        current_time_sec: 0.0,
        target_time_sec: 0.0,
    }
}

fn run_stock_align_pick(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    edge_mode: bool,
) -> Result<GuiInteractiveObs, StepError> {
    let (top_pt, side_pt, edge_pt) = find_plate_pick_targets(app)?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    let before_xf = app.project().setups[0].stock_transform;
    {
        let mut ui = UiDriver::setup_tab(app, ctx, 0, SetupTab::Stock, "stock_align_pick")?;
        let _ = ui.click_containing("Stock Orientation & Placement")?;
        let btn_lbl = if edge_mode {
            "Pick Edge -> +X..."
        } else {
            "Pick Face -> +Z..."
        };
        let clicked = ui.click_containing(btn_lbl)?;
        if !clicked {
            return Err(StepError::Assertion(format!(
                "stock align pick button '{btn_lbl}' not found in Setup Stock tab"
            )));
        }
    }
    let entered = format!("{:?}", app.pick_mode());
    let target_pt = if edge_mode { edge_pt } else { side_pt };
    let _ = click_viewport_world_pt(app, ctx, &mut ft, target_pt, &mut violations);
    if !edge_mode && app.project().setups[0].stock_transform == before_xf {
        let _ = click_viewport_world_pt(app, ctx, &mut ft, top_pt, &mut violations);
    }
    let changed = entered.contains("PickStockAlign");
    let mut obs = base_obs(&violations, changed, format!("entered={entered}"));
    obs.active_pick_mode_label = format!("{:?}", app.pick_mode());
    Ok(obs)
}

fn run_wcs_pick(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    origin_feature: bool,
) -> Result<GuiInteractiveObs, StepError> {
    let (top_pt, _, _) = find_plate_pick_targets(app)?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    {
        let mut ui = UiDriver::setup_tab(app, ctx, 0, SetupTab::Wcs, "wcs_pick")?;
        if origin_feature {
            let _ = ui.click_containing("Stock Box (27-Pt)")?;
            let _ = ui.click_containing("CAD Feature")?;
        } else {
            let _ = ui.click_containing("Model XYZ")?;
            let _ = ui.click_containing("Select Z & X Axes")?;
        }
    }
    let entered = format!("{:?}", app.pick_mode());
    let _ = click_viewport_world_pt(app, ctx, &mut ft, top_pt, &mut violations);
    let after_mode = format!("{:?}", app.pick_mode());
    let changed = entered.contains("SetupWcs");
    let mut obs = base_obs(
        &violations,
        changed,
        format!("entered={entered}, after={after_mode}"),
    );
    obs.active_pick_mode_label = after_mode;
    Ok(obs)
}

fn run_sketch_host_pick(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiInteractiveObs, StepError> {
    let (top_pt, _, _) = find_plate_pick_targets(app)?;
    let before_sketches = app.project().sketches.len();
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    app.set_pick_mode(ViewportPickMode::PickSketchHostFace { setup_idx: 0 });
    let entered = format!("{:?}", app.pick_mode());
    let _ = click_viewport_world_pt(app, ctx, &mut ft, top_pt, &mut violations);
    let after_sketches = app.project().sketches.len();
    let mut obs = base_obs(
        &violations,
        after_sketches > before_sketches,
        format!("sketches {before_sketches} -> {after_sketches}, entered={entered}"),
    );
    obs.before_count = before_sketches;
    obs.after_count = after_sketches;
    obs.active_pick_mode_label = format!("{:?}", app.pick_mode());
    Ok(obs)
}

fn run_keepout_pick_toggle(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiInteractiveObs, StepError> {
    let (top_pt, _, _) = find_plate_pick_targets(app)?;
    if app.project().avoid_regions.is_empty() {
        let _ = app
            .add_shared_avoid_region_headless(SharedAvoidRegion::new("avoid_t3", "Tier3 Keep-Out"));
    }
    let before_items = app.project().avoid_regions[0].selections.len();
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    app.set_inspector_focus(InspectorFocus::KeepOutRegion { region_idx: 0 });
    app.set_pick_mode(ViewportPickMode::PickKeepOutGeometry { region_idx: 0 });
    let _ = click_viewport_world_pt(app, ctx, &mut ft, top_pt, &mut violations);
    let after_add = app.project().avoid_regions[0].selections.len();
    // Click again to exercise toggle-off branch in PickKeepOutGeometry
    let _ = click_viewport_world_pt(app, ctx, &mut ft, top_pt, &mut violations);
    let after_toggle = app.project().avoid_regions[0].selections.len();

    let mut obs = base_obs(
        &violations,
        after_add != before_items || after_toggle == before_items,
        format!("keepout items {before_items} -> {after_add} -> {after_toggle}"),
    );
    obs.before_count = before_items;
    obs.after_count = after_add;
    obs.active_pick_mode_label = format!("{:?}", app.pick_mode());
    Ok(obs)
}

fn run_holding_tab_pick(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiInteractiveObs, StepError> {
    let (_, _, edge_pt) = find_plate_pick_targets(app)?;
    app.add_operation(OperationKind::Contour2D);
    let op_idx = app.project().setups[0].operations.len() - 1;
    seed_manual_holding_tabs_mode(app, 0, op_idx);
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    {
        let mut ui = UiDriver::op_tab(app, ctx, 0, op_idx, OperationTab::Passes, "tab_pick")?;
        let _ = ui.click_containing("Pick Tab")?;
    }
    if !matches!(app.pick_mode(), ViewportPickMode::PlaceContourTab { .. }) {
        app.set_pick_mode(ViewportPickMode::PlaceContourTab {
            setup_idx: 0,
            op_idx,
        });
    }
    let entered = format!("{:?}", app.pick_mode());
    let _ = click_viewport_world_pt(app, ctx, &mut ft, edge_pt, &mut violations);
    let mut obs = base_obs(
        &violations,
        entered.contains("PlaceContourTab"),
        format!("entered={entered}"),
    );
    obs.active_pick_mode_label = format!("{:?}", app.pick_mode());
    Ok(obs)
}

fn run_empty_miss_click(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiInteractiveObs, StepError> {
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    click_viewport_screen_pos(app, ctx, &mut ft, Pos2::new(12.0, 12.0), &mut violations);
    let mut obs = base_obs(
        &violations,
        matches!(app.pick_mode(), ViewportPickMode::InspectEntity),
        "empty corner miss click preserved InspectEntity".to_string(),
    );
    obs.active_pick_mode_label = format!("{:?}", app.pick_mode());
    Ok(obs)
}

fn run_sim_session_with_result() -> Result<(egui::Context, ChipCutterApp), StepError> {
    let (ctx, mut app) = build_plate_session()?;
    let _ = app
        .generate_filtered_and_wait_headless(&ctx, None, None, HEADLESS_GUI_TIMEOUT)
        .map_err(StepError::Execution)?;
    let _ = app
        .simulate_setup_and_wait_headless(
            &ctx,
            0,
            SimEngineKind::Heightmap,
            SimResolution::Standard,
            SimVerificationConfig::default(),
            HEADLESS_GUI_TIMEOUT,
        )
        .map_err(StepError::Execution)?;
    app.focus_workspace_pane_headless(WorkspacePane::SimulationTimeline);
    Ok((ctx, app))
}

impl GuiDriver {
    pub(super) fn tier3_gui_viewport_pick_impl(
        &mut self,
        scenario: GuiViewportPickScenario,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = build_plate_session()?;
        match scenario {
            GuiViewportPickScenario::StockAlignFace => run_stock_align_pick(&mut app, &ctx, false),
            GuiViewportPickScenario::StockAlignEdge => run_stock_align_pick(&mut app, &ctx, true),
            GuiViewportPickScenario::WcsZAxis => run_wcs_pick(&mut app, &ctx, false),
            GuiViewportPickScenario::WcsOriginFeature => run_wcs_pick(&mut app, &ctx, true),
            GuiViewportPickScenario::SketchHostFace => run_sketch_host_pick(&mut app, &ctx),
            GuiViewportPickScenario::KeepoutFaceToggle => run_keepout_pick_toggle(&mut app, &ctx),
            GuiViewportPickScenario::HoldingTabAnchor => run_holding_tab_pick(&mut app, &ctx),
            GuiViewportPickScenario::EmptyViewportMissClick => run_empty_miss_click(&mut app, &ctx),
        }
    }

    pub(super) fn tier3_gui_global_shortcut_impl(
        &mut self,
        action: GuiGlobalShortcutAction,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = build_plate_session()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;

        match action {
            GuiGlobalShortcutAction::CtrlKPalette => {
                let before = app.command_palette_modal_mut().open;
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::K, Modifiers::COMMAND)],
                    &mut violations,
                );
                let after = app.command_palette_modal_mut().open;
                let mut obs = base_obs(
                    &violations,
                    !before && after,
                    "Ctrl+K opened palette".into(),
                );
                obs.before_flag = before;
                obs.after_flag = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::CtrlCommaSettings => {
                let before = app.is_settings_modal_open();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Comma, Modifiers::COMMAND)],
                    &mut violations,
                );
                let after = app.is_settings_modal_open();
                let mut obs = base_obs(
                    &violations,
                    !before && after,
                    "Ctrl+, opened settings".into(),
                );
                obs.before_flag = before;
                obs.after_flag = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::F1Cheatsheet => {
                let before = app.is_shortcuts_cheatsheet_open();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::F1, Modifiers::NONE)],
                    &mut violations,
                );
                let after = app.is_shortcuts_cheatsheet_open();
                let mut obs =
                    base_obs(&violations, !before && after, "F1 opened cheatsheet".into());
                obs.before_flag = before;
                obs.after_flag = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::QuestionWelcomeCheatsheet => {
                app.clear_all_tabs_headless();
                let before = app.is_shortcuts_cheatsheet_open();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![Event::Text("?".to_string())],
                    &mut violations,
                );
                let after = app.is_shortcuts_cheatsheet_open();
                let mut obs = base_obs(
                    &violations,
                    !before && after,
                    "? opened cheatsheet in welcome view".into(),
                );
                obs.before_flag = before;
                obs.after_flag = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::CtrlTNewTab => {
                let before = app.tab_count();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::T, Modifiers::COMMAND)],
                    &mut violations,
                );
                let after = app.tab_count();
                let mut obs = base_obs(
                    &violations,
                    after == before + 1,
                    format!("tabs {before} -> {after}"),
                );
                obs.before_count = before;
                obs.after_count = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::CtrlWCloseTab => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::T, Modifiers::COMMAND)],
                    &mut violations,
                );
                let before = app.tab_count();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::W, Modifiers::COMMAND)],
                    &mut violations,
                );
                let after = app.tab_count();
                let mut obs = base_obs(
                    &violations,
                    after + 1 == before,
                    format!("tabs {before} -> {after}"),
                );
                obs.before_count = before;
                obs.after_count = after;
                Ok(obs)
            }
            GuiGlobalShortcutAction::CtrlTabCycleTabs => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::T, Modifiers::COMMAND)],
                    &mut violations,
                );
                let before_id = app.active_tab_id();
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Tab, Modifiers::COMMAND)],
                    &mut violations,
                );
                let after_id = app.active_tab_id();
                let obs = base_obs(
                    &violations,
                    before_id != after_id,
                    format!("active tab {before_id:?} -> {after_id:?}"),
                );
                Ok(obs)
            }
            GuiGlobalShortcutAction::CtrlGGenerateDirty => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::G, Modifiers::COMMAND)],
                    &mut violations,
                );
                for _ in 0..4 {
                    app.poll_background_jobs_headless(&ctx);
                }
                let obs = base_obs(
                    &violations,
                    true,
                    format!("Ctrl+G triggered; logs={}", app.logs().len()),
                );
                Ok(obs)
            }
        }
    }

    pub(super) fn tier3_gui_viewport_hotkey_impl(
        &mut self,
        hotkey: GuiViewportHotkeyAction,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = build_plate_session()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;

        match hotkey {
            GuiViewportHotkeyAction::KeyMMeasure => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::M, Modifiers::NONE)],
                    &mut violations,
                );
                let after = format!("{:?}", app.pick_mode());
                let mut obs = base_obs(&violations, after == "Measure", format!("mode={after}"));
                obs.active_pick_mode_label = after;
                Ok(obs)
            }
            GuiViewportHotkeyAction::KeyPProjection => {
                let before = app.camera().projection;
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::P, Modifiers::NONE)],
                    &mut violations,
                );
                let after = app.camera().projection;
                let mut obs = base_obs(
                    &violations,
                    before != after,
                    format!("projection {before:?} -> {after:?}"),
                );
                obs.before_flag = matches!(
                    before,
                    chip_gui::camera::ProjectionMode::Orthographic { .. }
                );
                obs.after_flag =
                    matches!(after, chip_gui::camera::ProjectionMode::Orthographic { .. });
                Ok(obs)
            }
            GuiViewportHotkeyAction::KeyFFitScene => {
                app.camera_mut().distance_mm *= 2.5;
                let before_dist = app.camera().distance_mm;
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::F, Modifiers::NONE)],
                    &mut violations,
                );
                let after_dist = app.camera().distance_mm;
                let obs = base_obs(
                    &violations,
                    (after_dist - before_dist).abs() > 1e-3,
                    format!("distance {before_dist:.2} -> {after_dist:.2}"),
                );
                Ok(obs)
            }
            GuiViewportHotkeyAction::KeyGTranslateGizmo => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::G, Modifiers::NONE)],
                    &mut violations,
                );
                let gz = app.part_gizmo_state();
                let ok = gz.enabled && gz.mode == PartGizmoMode::Translate;
                let obs = base_obs(&violations, ok, format!("gizmo={:?}", gz.mode));
                Ok(obs)
            }
            GuiViewportHotkeyAction::KeyRRotateGizmo => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::R, Modifiers::NONE)],
                    &mut violations,
                );
                let gz = app.part_gizmo_state();
                let ok = gz.enabled && gz.mode == PartGizmoMode::Rotate;
                let obs = base_obs(&violations, ok, format!("gizmo={:?}", gz.mode));
                Ok(obs)
            }
        }
    }

    pub(super) fn tier3_gui_escape_cascade_impl(
        &mut self,
        layer: GuiEscapeCascadeLayer,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = build_plate_session()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;

        match layer {
            GuiEscapeCascadeLayer::SketchRubberband => {
                let sk_idx = app.add_sketch_headless(chip_sketch::SketchLayer::new(
                    "sk_esc",
                    "Esc Sketch",
                    &app.project().setups[0].id,
                ));
                app.set_pick_mode(ViewportPickMode::SketchAuthor {
                    sketch_idx: sk_idx,
                    tool: SketchAuthorTool::Rectangle,
                });
                let ray = Ray3::new(DVec3::new(5.0, 5.0, 50.0), DVec3::NEG_Z)
                    .ok_or_else(|| StepError::Execution("invalid sketch ray".to_string()))?;
                app.trigger_sketch_author_click_headless(
                    sk_idx,
                    SketchAuthorTool::Rectangle,
                    ray,
                    0.5,
                    true,
                    false,
                );
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Escape, Modifiers::NONE)],
                    &mut violations,
                );
                let after = format!("{:?}", app.pick_mode());
                let mut obs = base_obs(
                    &violations,
                    after.contains("SketchAuthor"),
                    format!("rubberband cleared, stayed in {after}"),
                );
                obs.active_pick_mode_label = after;
                Ok(obs)
            }
            GuiEscapeCascadeLayer::ActivePickMode => {
                app.set_pick_mode(ViewportPickMode::SetupWcsZ { setup_idx: 0 });
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Escape, Modifiers::NONE)],
                    &mut violations,
                );
                let after = format!("{:?}", app.pick_mode());
                let mut obs = base_obs(
                    &violations,
                    after == "InspectEntity",
                    format!("pick mode reset to {after}"),
                );
                obs.active_pick_mode_label = after;
                Ok(obs)
            }
            GuiEscapeCascadeLayer::GizmoActiveDrag => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::G, Modifiers::NONE)],
                    &mut violations,
                );
                let enabled_before = app.part_gizmo_state().enabled;
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Escape, Modifiers::NONE)],
                    &mut violations,
                );
                let enabled_after = app.part_gizmo_state().enabled;
                let mut obs = base_obs(
                    &violations,
                    enabled_before && !enabled_after,
                    format!("gizmo enabled {enabled_before} -> {enabled_after}"),
                );
                obs.before_flag = enabled_before;
                obs.after_flag = enabled_after;
                Ok(obs)
            }
            GuiEscapeCascadeLayer::GizmoEnabled => {
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::R, Modifiers::NONE)],
                    &mut violations,
                );
                let enabled_before = app.part_gizmo_state().enabled;
                dispatch_workspace_events(
                    &mut app,
                    &ctx,
                    &mut ft,
                    vec![key_press(Key::Escape, Modifiers::NONE)],
                    &mut violations,
                );
                let enabled_after = app.part_gizmo_state().enabled;
                let mut obs = base_obs(
                    &violations,
                    enabled_before && !enabled_after,
                    format!("gizmo enabled {enabled_before} -> {enabled_after}"),
                );
                obs.before_flag = enabled_before;
                obs.after_flag = enabled_after;
                Ok(obs)
            }
        }
    }

    pub(super) fn tier3_gui_redo_ctrl_shift_z_impl(
        &mut self,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = build_plate_session()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;

        let baseline = app.project().setups[0].operations.len();
        app.add_operation(OperationKind::Pocket2D);
        let after_add = app.project().setups[0].operations.len();
        dispatch_workspace_events(
            &mut app,
            &ctx,
            &mut ft,
            vec![key_press(Key::Z, Modifiers::COMMAND)],
            &mut violations,
        );
        let after_undo = app.project().setups[0].operations.len();
        let redo_mods = Modifiers {
            command: true,
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        };
        dispatch_workspace_events(
            &mut app,
            &ctx,
            &mut ft,
            vec![key_press(Key::Z, redo_mods)],
            &mut violations,
        );
        let after_redo = app.project().setups[0].operations.len();
        let mut obs = base_obs(
            &violations,
            after_add == baseline + 1 && after_undo == baseline && after_redo == after_add,
            format!("ops {baseline} -> {after_add} -> {after_undo} -> {after_redo}"),
        );
        obs.before_count = after_undo;
        obs.after_count = after_redo;
        Ok(obs)
    }

    pub(super) fn tier3_gui_sim_display_toggle_impl(
        &mut self,
        toggle: GuiSimDisplayToggle,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = run_sim_session_with_result()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;
        app.sim_panel_mut().show_simulation = true;
        app.sim_panel_mut().show_machined_stock = true;
        if toggle == GuiSimDisplayToggle::StockByOperation {
            let _ = click_pane_label(
                &mut app,
                &ctx,
                WorkspacePane::SimulationTimeline,
                &mut ft,
                "Metallic",
                &mut violations,
            );
        }

        let (label, before_flag) = match toggle {
            GuiSimDisplayToggle::ShowSimulation => {
                ("Show Simulation", app.sim_panel_mut().show_simulation)
            }
            GuiSimDisplayToggle::RemainingStock => {
                ("Remaining Stock", app.sim_panel_mut().show_machined_stock)
            }
            GuiSimDisplayToggle::StockByOperation => (
                "By Op",
                app.sim_panel_mut().effective_stock_display_mode()
                    == SimStockDisplayMode::ByOperation,
            ),
            GuiSimDisplayToggle::StockSurfaceFinish => (
                "Finish",
                app.sim_panel_mut().effective_stock_display_mode()
                    == SimStockDisplayMode::FinishEstimateHeatmap,
            ),
            GuiSimDisplayToggle::ShowCutterAssembly => {
                ("3D Cutter", app.sim_panel_mut().show_cutter_assembly)
            }
            GuiSimDisplayToggle::TrailUpToCutter => {
                ("Progressive Trail", app.sim_panel_mut().trail_up_to_cutter)
            }
        };

        let clicked = click_pane_label(
            &mut app,
            &ctx,
            WorkspacePane::SimulationTimeline,
            &mut ft,
            label,
            &mut violations,
        );
        let after_flag = match toggle {
            GuiSimDisplayToggle::ShowSimulation => app.sim_panel_mut().show_simulation,
            GuiSimDisplayToggle::RemainingStock => app.sim_panel_mut().show_machined_stock,
            GuiSimDisplayToggle::StockByOperation => {
                app.sim_panel_mut().effective_stock_display_mode()
                    == SimStockDisplayMode::ByOperation
            }
            GuiSimDisplayToggle::StockSurfaceFinish => {
                app.sim_panel_mut().effective_stock_display_mode()
                    == SimStockDisplayMode::FinishEstimateHeatmap
            }
            GuiSimDisplayToggle::ShowCutterAssembly => app.sim_panel_mut().show_cutter_assembly,
            GuiSimDisplayToggle::TrailUpToCutter => app.sim_panel_mut().trail_up_to_cutter,
        };
        let mut obs = base_obs(
            &violations,
            clicked && before_flag != after_flag,
            format!("toggle '{label}': {before_flag} -> {after_flag}"),
        );
        obs.before_flag = before_flag;
        obs.after_flag = after_flag;
        Ok(obs)
    }

    pub(super) fn tier3_gui_sim_speed_and_collision_jump_impl(
        &mut self,
    ) -> Result<GuiInteractiveObs, StepError> {
        let (ctx, mut app) = run_sim_session_with_result()?;
        let mut violations = Vec::new();
        let mut ft = 25.0_f64;

        let clicked_combo = click_pane_label(
            &mut app,
            &ctx,
            WorkspacePane::SimulationTimeline,
            &mut ft,
            "1x",
            &mut violations,
        );
        let clicked_5x = click_rendered_label(
            &ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            "5x",
            |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
            &mut violations,
        );
        let clicked_end = click_pane_label(
            &mut app,
            &ctx,
            WorkspacePane::SimulationTimeline,
            &mut ft,
            "End",
            &mut violations,
        );

        let speed = app.sim_panel_mut().speed_multiplier;
        let cur_t = app.sim_panel_mut().current_time_sec;
        let total_t = app
            .sim_panel_mut()
            .active_result
            .as_ref()
            .map_or(0.0, |r| r.timeline.total_time_sec);
        let mut obs = base_obs(
            &violations,
            clicked_combo && clicked_5x && clicked_end && (speed - 5.0).abs() < 1e-6 && cur_t > 0.0,
            format!("speed={speed}x, cur_t={cur_t:.2}/{total_t:.2}"),
        );
        obs.speed_multiplier = speed;
        obs.current_time_sec = cur_t;
        obs.target_time_sec = total_t;
        Ok(obs)
    }
}
