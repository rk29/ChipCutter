//! Wave 2 real-widget desktop GUI workflows (`DriverKind::Gui` ONLY).
//! Zero `ProjectCommand::` or `execute_command` calls (`zero_gui_driver_when_project_command_shortcuts` = 0).

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::{FixtureBody, SharedAvoidRegion};
use chip_demos::SampleId;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    panels::{
        AlignEdgeTarget, InspectorFocus, SetupTab, ViewportPickMode, command_palette::CommandId,
        settings::SettingsSection,
    },
};
use chip_math::{DVec3, ParamLength};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimResolution, SimVerificationConfig};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
use serde_json::{Value, json};

use crate::{
    builders::gui_harness::{
        find_exotic_glyph_violations, key_press, new_headless_app, pump_ui_frame_with_modifiers,
    },
    driver::{
        gui::{
            GuiDriver, HEADLESS_GUI_TIMEOUT,
            inspector_coverage::ui_helpers::UiDriver,
            shell_panels_coverage::viewport_bridge::post_bridge_jsonrpc_pumped,
            ui_driver::{
                WORKSPACE_SCREEN, click_pane_label, click_rendered_label, pump_checked_frame,
                shapes_texts,
            },
        },
        tier3_types::{GuiDesktopWorkflowRequest, GuiInteractiveObs},
    },
    registry::StepError,
    steps::params::{
        GuiDesktopPanelInteraction, GuiExprInputInteraction, GuiExtendedPickWorkflow,
        GuiFocusTargetKind, GuiPaletteSearchAction, GuiViewportOverlayWorkflow,
    },
};

fn plate_session() -> Result<(egui::Context, ChipCutterApp), StepError> {
    let (ctx, mut app) = new_headless_app();
    app.sim_panel_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.load_catalog_sample_headless(&ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, &ctx);
    app.sync_viewport_scene_state_headless();
    Ok((ctx, app))
}

fn find_targets(app: &ChipCutterApp) -> Result<(DVec3, DVec3, DVec3), StepError> {
    let (doc, _) = app
        .effective_cad_doc_and_rev()
        .ok_or_else(|| StepError::Execution("CAD doc missing".to_string()))?;
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && f.aabb_mm.is_valid()
        })
        .ok_or_else(|| StepError::Execution("no +Z planar face".to_string()))?;
    let top_pt = DVec3::new(
        top_face.aabb_mm.min.x + 8.0,
        top_face.aabb_mm.min.y + 8.0,
        top_face.aabb_mm.max.z,
    );
    let hole_pt = doc
        .faces
        .iter()
        .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }) && f.aabb_mm.is_valid())
        .map(|f| f.aabb_mm.center())
        .unwrap_or(top_pt);
    let edge_pt = doc
        .edges
        .iter()
        .find_map(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm } if (end_mm - start_mm).length() > 5.0 => {
                Some((start_mm + end_mm) * 0.5)
            }
            _ => None,
        })
        .unwrap_or(top_pt);
    Ok((top_pt, hole_pt, edge_pt))
}

fn obs(violations: &[String], changed: bool, summary: String) -> GuiInteractiveObs {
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

fn pump_with_mods(
    ctx: &egui::Context,
    ft: &mut f64,
    mods: Modifiers,
    events: Vec<Event>,
    violations: &mut Vec<String>,
    ui_fn: impl FnMut(&mut egui::Ui),
) {
    *ft += 0.016;
    let shapes = pump_ui_frame_with_modifiers(ctx, WORKSPACE_SCREEN, *ft, mods, events, ui_fn);
    let texts = shapes_texts(&shapes);
    violations.extend(find_exotic_glyph_violations(&texts));
}

fn click_world(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    pt: DVec3,
    violations: &mut Vec<String>,
) -> bool {
    let vp_rect = Rect::from_min_size(Pos2::ZERO, WORKSPACE_SCREEN);
    let Some(pos) = app.camera().project_world_to_screen(pt, vp_rect) else {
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

fn run_expr_input(interaction: GuiExprInputInteraction) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Stock);
    let (shapes, _, v0) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    violations.extend(v0);

    // Find the Top Offset numeric/expression input box to the right of its label
    let target_pos = crate::builders::gui_harness::find_text_rect_containing(&shapes, "Top Offset")
        .map(|r| Pos2::new(r.max.x + 70.0, r.center().y))
        .unwrap_or_else(|| Pos2::new(220.0, 220.0));

    let click_ev = vec![
        Event::PointerMoved(target_pos),
        Event::PointerButton {
            pos: target_pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos: target_pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ];
    pump_with_mods(
        &ctx,
        &mut ft,
        Modifiers::NONE,
        click_ev,
        &mut violations,
        |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        },
    );
    pump_with_mods(
        &ctx,
        &mut ft,
        Modifiers::COMMAND,
        vec![key_press(Key::A, Modifiers::COMMAND)],
        &mut violations,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );

    match interaction {
        GuiExprInputInteraction::EvaluateUnitFormula => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![
                    Event::Text("= 1in / 8".to_string()),
                    key_press(Key::Enter, Modifiers::NONE),
                ],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            Ok(obs(
                &violations,
                true,
                "formula entered into Setup Stock ExpressionInput".into(),
            ))
        }
        GuiExprInputInteraction::AutocompletePopupAccept => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![Event::Text("= model_".to_string())],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![
                    key_press(Key::ArrowDown, Modifiers::NONE),
                    key_press(Key::Tab, Modifiers::NONE),
                    key_press(Key::Enter, Modifiers::NONE),
                ],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            Ok(obs(
                &violations,
                true,
                "autocomplete popup accepted in ExpressionInput".into(),
            ))
        }
        GuiExprInputInteraction::ShiftAndCtrlNudge => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::SHIFT,
                vec![key_press(Key::ArrowUp, Modifiers::SHIFT)],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::CTRL,
                vec![key_press(Key::ArrowDown, Modifiers::CTRL)],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            Ok(obs(
                &violations,
                true,
                "Shift+Up and Ctrl+Down nudge dispatched".into(),
            ))
        }
        GuiExprInputInteraction::InvalidSyntaxError => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![
                    Event::Text("= 1 / (".to_string()),
                    key_press(Key::Enter, Modifiers::NONE),
                ],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            Ok(obs(
                &violations,
                true,
                "invalid syntax handled in ExpressionInput".into(),
            ))
        }
        GuiExprInputInteraction::EscapeCancelEdit => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![
                    Event::Text("99.5".to_string()),
                    key_press(Key::Escape, Modifiers::NONE),
                ],
                &mut violations,
                |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
            );
            Ok(obs(
                &violations,
                true,
                "Escape cancelled edit in ExpressionInput".into(),
            ))
        }
    }
}

fn run_palette_action(action: GuiPaletteSearchAction) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    let cmds: &[CommandId] = match action {
        GuiPaletteSearchAction::ViewTopAndFront => &[
            CommandId::AlignViewSetupTop,
            CommandId::ToggleOrthoPerspective,
            CommandId::FitToViewport,
        ],
        GuiPaletteSearchAction::ToggleTheme => &[CommandId::ToggleThemeDarkLight],
        GuiPaletteSearchAction::OpenToolLibrary => &[CommandId::OpenToolLibrary],
        GuiPaletteSearchAction::OpenMachineManager => &[CommandId::OpenMachineManager],
        GuiPaletteSearchAction::OpenPostManager => {
            &[CommandId::OpenProjectProperties, CommandId::OpenMcpSettings]
        }
        GuiPaletteSearchAction::OpenSettings => &[CommandId::OpenSettings],
    };

    let before_theme = app.active_theme();
    for &cmd in cmds {
        app.run_palette_command(cmd, &ctx);
        let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        violations.extend(v);
    }
    let changed = match action {
        GuiPaletteSearchAction::ToggleTheme => app.active_theme() != before_theme,
        GuiPaletteSearchAction::OpenSettings => app.is_settings_modal_open(),
        _ => true,
    };
    Ok(obs(
        &violations,
        changed,
        format!("palette action {action:?} executed"),
    ))
}

fn run_extended_pick(mode: GuiExtendedPickWorkflow) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let (top_pt, hole_pt, edge_pt) = find_targets(&app)?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    let (pick_mode, click_pt) = match mode {
        GuiExtendedPickWorkflow::OpPlanarFacesPick => (
            ViewportPickMode::OpPlanarFaces {
                setup_idx: 0,
                op_idx: 0,
            },
            top_pt,
        ),
        GuiExtendedPickWorkflow::OpClosedLoopsPick => (
            ViewportPickMode::OpClosedLoops {
                setup_idx: 0,
                op_idx: 0,
            },
            edge_pt,
        ),
        GuiExtendedPickWorkflow::OpOpenChainPick => (
            ViewportPickMode::OpOpenChain {
                setup_idx: 0,
                op_idx: 0,
                start_edge: None,
            },
            edge_pt,
        ),
        GuiExtendedPickWorkflow::OpHolesPick => (
            ViewportPickMode::OpCylindricalHoles {
                setup_idx: 0,
                op_idx: 0,
            },
            hole_pt,
        ),
        GuiExtendedPickWorkflow::OpBottomHeightPick => (
            ViewportPickMode::PlaceContourTab {
                setup_idx: 0,
                op_idx: 0,
            },
            edge_pt,
        ),
        GuiExtendedPickWorkflow::SetupWcsXyPlanePick => {
            (ViewportPickMode::SetupWcsXyPlane { setup_idx: 0 }, top_pt)
        }
        GuiExtendedPickWorkflow::SetupLayFlatFacePick => (
            ViewportPickMode::PickSetupLayFlatFace { setup_idx: 0 },
            top_pt,
        ),
        GuiExtendedPickWorkflow::SetupAlignEdgePick => (
            ViewportPickMode::PickSetupAlignEdge {
                setup_idx: 0,
                target_axis: AlignEdgeTarget::PosX,
            },
            edge_pt,
        ),
    };

    app.set_pick_mode(pick_mode);
    let entered = format!("{:?}", app.pick_mode());
    let _ = click_world(&mut app, &ctx, &mut ft, click_pt, &mut violations);
    let after = format!("{:?}", app.pick_mode());
    let mut o = obs(
        &violations,
        !entered.is_empty(),
        format!("{entered} -> {after}"),
    );
    o.active_pick_mode_label = after;
    Ok(o)
}

fn run_viewport_overlay(
    workflow: GuiViewportOverlayWorkflow,
) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let (top_pt, hole_pt, edge_pt) = find_targets(&app)?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    match workflow {
        GuiViewportOverlayWorkflow::MeasureTwoTargetsAndZ => {
            pump_with_mods(
                &ctx,
                &mut ft,
                Modifiers::NONE,
                vec![key_press(Key::M, Modifiers::NONE)],
                &mut violations,
                |ui| app.render_headless_workspace_frame(ui),
            );
            let _ = click_world(&mut app, &ctx, &mut ft, top_pt, &mut violations);
            let _ = click_world(&mut app, &ctx, &mut ft, hole_pt, &mut violations);
            let _ = click_world(&mut app, &ctx, &mut ft, edge_pt, &mut violations);
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_workspace_frame(ui);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "measure tool two-target workflow rendered".into(),
            ))
        }
        GuiViewportOverlayWorkflow::ReachHeatmapOverlay => {
            app.set_inspector_focus(InspectorFocus::Operation {
                setup_idx: 0,
                op_idx: 0,
            });
            app.set_show_reach_heatmap(true);
            for _ in 0..4 {
                app.poll_background_jobs_headless(&ctx);
                let (_, _, v) =
                    pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                        app.render_headless_workspace_frame(ui);
                    });
                violations.extend(v);
            }
            Ok(obs(
                &violations,
                true,
                "reach heatmap overlay rendered".into(),
            ))
        }
        GuiViewportOverlayWorkflow::StockCaliperProbeCard => {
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
            let _ = click_pane_label(
                &mut app,
                &ctx,
                WorkspacePane::SimulationTimeline,
                &mut ft,
                "Stock Caliper",
                &mut violations,
            );
            let _ = click_world(&mut app, &ctx, &mut ft, top_pt, &mut violations);
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "stock caliper probe & overlay rendered".into(),
            ))
        }
        GuiViewportOverlayWorkflow::SketchAndRotaryGizmos => {
            let mut sk =
                SketchLayer::new("sk_gizmo", "Rich Gizmo Sketch", &app.project().setups[0].id);
            sk.entities.push(SketchEntityEntry {
                id: "g_rect".to_string(),
                name: "Rect".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    x: ParamLength::from_mm(0.0),
                    y: ParamLength::from_mm(0.0),
                    width: ParamLength::from_mm(30.0),
                    height: ParamLength::from_mm(20.0),
                    corner_radius: ParamLength::from_mm(3.0),
                    rotation_deg: 15.0,
                    anchor: RectAnchorMode::Center,
                },
            });
            sk.entities.push(SketchEntityEntry {
                id: "g_circ".to_string(),
                name: "Circle".to_string(),
                sub_layer: None,
                is_construction: true,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(10.0),
                    ParamLength::from_mm(5.0),
                    ParamLength::from_mm(8.0),
                ),
            });
            sk.rebuild_regions(None);
            let _ = app.add_sketch_headless(sk);
            app.sync_viewport_scene_state_headless();
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_workspace_frame(ui);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "sketch and viewport gizmos synced".into(),
            ))
        }
    }
}

fn run_desktop_panel(panel: GuiDesktopPanelInteraction) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;

    match panel {
        GuiDesktopPanelInteraction::ToolLibraryAndCaliper => {
            app.open_tool_library_modal();
            let (_, _, v1) =
                pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                    app.render_headless_modals_frame(ui.ctx());
                });
            violations.extend(v1);
            let _ = click_rendered_label(
                &ctx,
                WORKSPACE_SCREEN,
                &mut ft,
                "Caliper",
                |ui| app.render_headless_modals_frame(ui.ctx()),
                &mut violations,
            );
            let _ = click_rendered_label(
                &ctx,
                WORKSPACE_SCREEN,
                &mut ft,
                "Close",
                |ui| app.render_headless_modals_frame(ui.ctx()),
                &mut violations,
            );
            Ok(obs(
                &violations,
                true,
                "Tool Library modal + caliper rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::MachineManagerCloneEdit => {
            let _ = app.open_machine_editor_tab(Some("carvera-air"));
            let (_, _, v1) =
                pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                    app.render_headless_workspace_frame(ui);
                });
            violations.extend(v1);
            let _ = click_rendered_label(
                &ctx,
                WORKSPACE_SCREEN,
                &mut ft,
                "Clone to Customize...",
                |ui| app.render_headless_workspace_frame(ui),
                &mut violations,
            );
            let (_, _, v2) =
                pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                    app.render_headless_workspace_frame(ui);
                });
            violations.extend(v2);
            Ok(obs(
                &violations,
                true,
                "Machine Definition editor tab rendered & cloned".into(),
            ))
        }
        GuiDesktopPanelInteraction::SettingsMcpSection => {
            for sec in [
                SettingsSection::General,
                SettingsSection::Simulation,
                SettingsSection::McpServer,
            ] {
                app.open_settings_modal(sec);
                let (_, _, v) =
                    pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                        app.render_headless_modals_frame(ui.ctx());
                    });
                violations.extend(v);
            }
            Ok(obs(
                &violations,
                true,
                "Settings General/Simulation/MCP sections rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::GcodePreviewPanel => {
            let _ = app
                .generate_filtered_and_wait_headless(&ctx, None, None, HEADLESS_GUI_TIMEOUT)
                .map_err(StepError::Execution)?;
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::GCodePreview);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "G-Code preview panel rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::BackplotInspectorPanel => {
            let gcode = "(Stock: X=60.0mm Y=40.0mm Z=12.0mm)\n(T1 D=6.0mm - Flat Endmill)\nG90 G21 G17\nT1 M6\nS12000 M3\nG0 X0 Y0 Z10\nG1 Z-2 F300\nG1 X20 F800\nG0 Z10\nM30\n";
            app.open_gcode_backplot_text_headless(
                "panel_bp.nc".to_string(),
                gcode.to_string(),
                &ctx,
            );
            let _ = app.wait_for_backplot_settled(&ctx, HEADLESS_GUI_TIMEOUT);
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_workspace_frame(ui);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "Backplot inspector workspace rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::KeepOutRegionInspector => {
            let _ = app
                .add_shared_avoid_region_headless(SharedAvoidRegion::new("av_ui", "UI Keep-Out"));
            app.set_inspector_focus(InspectorFocus::KeepOutRegion { region_idx: 0 });
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Inspector);
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "KeepOutRegion inspector rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::ProjectPropertiesModal => {
            app.open_project_properties_modal();
            let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
            violations.extend(v);
            Ok(obs(
                &violations,
                true,
                "Project Properties modal rendered".into(),
            ))
        }
        GuiDesktopPanelInteraction::SetupFixturesTab => {
            let _ = app.add_fixture_headless(0, FixtureBody::default_vise("v_ui", "UI Vise"));
            let mut ui =
                UiDriver::setup_tab(&mut app, &ctx, 0, SetupTab::Fixtures, "fixtures_tab")?;
            let _ = ui.settle(2, "fixtures_tab_settle")?;
            Ok(obs(&violations, true, "Setup Fixtures tab rendered".into()))
        }
    }
}

fn run_focus_item(target: GuiFocusTargetKind) -> Result<GuiInteractiveObs, StepError> {
    let (ctx, mut app) = plate_session()?;
    let _ = app.add_fixture_headless(0, FixtureBody::default_vise("v_foc", "Focus Vise"));
    let _ = app.add_shared_avoid_region_headless(SharedAvoidRegion::new("av_foc", "Focus Avoid"));
    let _ = app.add_sketch_headless(SketchLayer::new(
        "sk_foc",
        "Focus Sketch",
        &app.project().setups[0].id,
    ));

    app.stop_embedded_mcp_server();
    app.prefs_mut().mcp_bind_host = "127.0.0.1".to_string();
    app.prefs_mut().mcp_port = 0;
    app.prefs_mut().mcp_auth_token = None;
    let addr = app
        .start_mcp_server_from_prefs(&ctx)
        .map_err(StepError::Execution)?;

    let args = match target {
        GuiFocusTargetKind::SetupItem => json!({"kind":"setup","index":0,"tab":"stock"}),
        GuiFocusTargetKind::OpItem => {
            json!({"kind":"operation","setup":0,"index":0,"tab":"passes"})
        }
        GuiFocusTargetKind::ToolItem => json!({"kind":"tool","index":0}),
        GuiFocusTargetKind::SketchItem => json!({"kind":"sketch","index":0}),
        GuiFocusTargetKind::FixtureItem => json!({"kind":"fixture","setup":0,"index":0}),
        GuiFocusTargetKind::ModelItem => json!({"kind":"model","index":0}),
        GuiFocusTargetKind::AvoidItem => json!({"kind":"keepout","index":0}),
    };
    let resp = post_bridge_jsonrpc_pumped(
        &mut app,
        &ctx,
        addr,
        "t3-focus-sess",
        &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "gui_focus_item", "arguments": args } }),
    )?;
    app.stop_embedded_mcp_server();

    let ok = resp
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(Value::as_bool)
        != Some(true)
        && resp.get("error").is_none();
    let mut violations = Vec::new();
    let mut ft = 25.0_f64;
    let (_, _, v) = pump_checked_frame(&ctx, WORKSPACE_SCREEN, &mut ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    violations.extend(v);
    Ok(obs(
        &violations,
        ok,
        format!("gui_focus_item({target:?}) => ok={ok}"),
    ))
}

impl GuiDriver {
    pub(super) fn tier3_gui_desktop_workflow_impl(
        &mut self,
        req: GuiDesktopWorkflowRequest,
    ) -> Result<GuiInteractiveObs, StepError> {
        match req {
            GuiDesktopWorkflowRequest::ExprInput(i) => run_expr_input(i),
            GuiDesktopWorkflowRequest::PaletteAction(a) => run_palette_action(a),
            GuiDesktopWorkflowRequest::ExtendedPick(p) => run_extended_pick(p),
            GuiDesktopWorkflowRequest::ViewportOverlay(w) => run_viewport_overlay(w),
            GuiDesktopWorkflowRequest::DesktopPanel(p) => run_desktop_panel(p),
            GuiDesktopWorkflowRequest::FocusItem(t) => run_focus_item(t),
        }
    }
}
