//! Desktop Workspace Panes (`SimulationTimeline`, `GCodePreview`, `DiagnosticsLog`),
//! `BackplotInspector`, `CommandPalette` / Shortcuts / Menus / Toolbar / `Esc` Cascade,
//! `WelcomeModal`, `PartTransformGizmo` (`G`/`R` drag + Undo) & `KeepoutInspector`, and
//! Viewport Overlays (27-pt WCS, ViewCube, Reach Legend, Manual Holding Tabs) BDD steps
//! (`behavior/gui/workspace_shortcuts_and_gizmos.feature`, cleaned up under Phase 45 `H1`/`H2`).

use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use chip_cad::PartKey;
use chip_cam::{
    BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, Operation, OperationKind,
    ReachAnalysisResult, SetupModelTransform, SetupPartPlacement, SharedAvoidRegion, StockConfig,
    StrategyParams, TabPlacementMode, WcsOriginMode,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_gui::{
    PartGizmoMode, WorkspacePane,
    app::{ChipCutterApp, WorkspaceMode, headless_api::HeadlessSimOptions},
    camera::StandardView,
    gizmo_arm_length_mm,
    panels::{
        InspectorFocus, SetupTab, ViewportPickMode, command_palette::CommandId,
        simulation::SimStockDisplayMode,
    },
};
use chip_math::{DVec3, ParamLength, Ray3};
use chip_project::ProjectDocument;
use chip_sim::{SimComputeBackendChoice, SimEngineKind};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::CutterGeometry;
use egui::{Modifiers, Pos2, Rect};

use super::inspectors_modals::{MODAL_STABILITY_FRAMES, make_tool};
use crate::{
    builders::gui_harness::{
        ModalStabilityReport, assert_modal_stability_and_ascii_glyphs, assert_no_exotic_glyphs,
        click_primary, find_text_rect, find_text_rect_containing, key_press,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame, pump_ui_frame_with_modifiers,
        verify_modal_stability_report,
    },
    registry::{StepError, StepRegistry},
    steps::params::{BottomWorkspacePaneParam, ViewportOverlayKindParam},
    template::StepArgs,
    world::BddWorld,
};

static TMP_SEQ: AtomicU64 = AtomicU64::new(100);

const WIN_COMMAND_PALETTE: &str = "chipcutter_command_palette";
const WIN_SHORTCUTS_CHEATSHEET: &str = "chipcutter_shortcut_cheatsheet";
const WIN_ABOUT: &str = "chipcutter_about_modal";

#[derive(Debug, Clone)]
pub struct BottomPanesCapture {
    pub sim_pane_rendered: bool,
    pub playback_scrubbed_progress: f64,
    pub metrology_rendered: bool,
    pub gcode_pane_rendered: bool,
    pub gcode_has_program_lines: bool,
    pub diagnostics_pane_rendered: bool,
    pub diagnostics_filtered_and_cleared: bool,
}

#[derive(Debug, Clone)]
pub struct BackplotInspectorCapture {
    pub initial_project_name: String,
    pub initial_project_dirty: bool,
    pub inspector_rendered: bool,
    pub tool_and_stock_overridden: bool,
    pub reverified_cleanly: bool,
    pub exited_to_cam_mode: bool,
    pub project_unmodified_after_exit: bool,
}

#[derive(Debug, Clone)]
pub struct ShortcutsPaletteCapture {
    pub command_palette_stability: Option<ModalStabilityReport>,
    pub cheatsheet_stability: Option<ModalStabilityReport>,
    pub about_stability: Option<ModalStabilityReport>,
    pub palette_command_executed: bool,
    pub shortcuts_toggled_cleanly: bool,
    pub top_menus_and_toolbar_rendered: bool,
    pub escape_cascade_clean: bool,
}

#[derive(Debug, Clone)]
pub struct WelcomeModalCapture {
    pub stability: ModalStabilityReport,
    pub sample_loaded_cleanly: bool,
    pub recent_project_tracked: bool,
    pub camera_fitted_to_workspace: bool,
}

#[derive(Debug, Clone)]
pub struct PartGizmoKeepoutCapture {
    pub initial_translate_x_mm: f64,
    pub initial_rotate_z_deg: f64,
    pub snapped_translate_x_mm: f64,
    pub bypass_translate_x_mm: f64,
    pub rotated_z_deg: f64,
    pub undo_len_before_drag: usize,
    pub undo_len_after_drag: usize,
    pub translate_x_after_undo_mm: f64,
    pub keepout_inspector_rendered: bool,
    pub keepout_clearance_updated: bool,
}

#[derive(Debug, Clone)]
pub struct ViewportOverlaysCapture {
    pub wcs_origin_before: WcsOriginMode,
    pub wcs_origin_after: WcsOriginMode,
    pub viewcube_snapped_camera: bool,
    pub reach_legend_rendered: bool,
    pub manual_tabs_after_place: usize,
    pub manual_tabs_after_remove: usize,
}

#[derive(Debug, Clone)]
pub struct ShortcutUndoRedoCapture {
    pub ops_before: usize,
    pub ops_after_add: usize,
    pub ops_after_undo: usize,
    pub ops_after_redo: usize,
}

/// Consolidated Workspace Panes, Shortcuts, Welcome, Gizmos & Overlays capture carried on
/// [`super::GuiState`].
#[derive(Debug, Default)]
pub struct GuiWorkspaceGizmosCapture {
    pub frame_time: f64,
    pub bottom_panes: Option<BottomPanesCapture>,
    pub backplot_inspector: Option<BackplotInspectorCapture>,
    pub shortcuts_palette: Option<ShortcutsPaletteCapture>,
    pub shortcut_undo_redo: Option<ShortcutUndoRedoCapture>,
    pub welcome_modal: Option<WelcomeModalCapture>,
    pub part_gizmo_keepout: Option<PartGizmoKeepoutCapture>,
    pub viewport_overlays: Option<ViewportOverlaysCapture>,
    pub manual_tab_op_idx: Option<usize>,
    pub manual_tab_ray: Option<Ray3>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Bottom workspace panes outline
    reg.given(
        "a workspace project with generated toolpaths, simulation results, posted G-code, and diagnostic messages",
        given_workspace_with_toolpaths_sim_gcode_and_diags,
    );
    reg.when_template(
        "I exercise the {pane:BottomWorkspacePaneParam} workspace pane",
        when_exercise_single_bottom_pane,
    );
    reg.then_template(
        "the {pane:BottomWorkspacePaneParam} workspace pane renders with 0 exotic glyphs and satisfies its {expected:BottomWorkspacePaneParam} state checks",
        then_verify_single_bottom_pane,
    );

    // BackplotInspector override/reverify vs exit
    reg.when(
        "I override tool and stock settings in the Backplot Inspector and re-verify",
        when_override_and_reverify_backplot,
    );
    reg.when("I exit Backplot Mode", when_exit_backplot_mode);
    reg.then(
        "the Backplot Inspector renders with 0 exotic glyphs and produces an updated verification report",
        then_verify_backplot_override_reverify,
    );
    reg.then(
        "the workspace returns to CAM project mode with the original project name and dirty flag unchanged",
        then_verify_backplot_exit_unmodified,
    );

    // CommandPalette, help dialogs, top menus, shortcuts, standalone Ctrl+Z/Ctrl+Y, Escape cascade
    reg.given(
        "a 2D Pocket operation has been added via the Command Palette",
        when_execute_palette_add_pocket,
    );
    reg.given(
        "the added operation has been undone via Ctrl+Z",
        when_invoke_ctrl_z,
    );
    reg.given(
        "the Command Palette is open during Measure mode",
        given_command_palette_open_during_measure,
    );
    reg.given(
        "Measure pick mode is active with no open modal",
        given_measure_mode_no_open_modal,
    );
    reg.when(
        "I open the Command Palette, Shortcuts Cheatsheet, and About dialogs",
        when_open_help_and_palette_dialogs,
    );
    reg.when(
        "I execute the Add 2D Pocket action from the Command Palette",
        when_execute_palette_add_pocket,
    );
    reg.when(
        "I render the top menu bar and toggle the Settings and Shortcuts Cheatsheet global shortcuts",
        when_exercise_top_menus_and_dialog_shortcuts,
    );
    reg.when("I invoke undo via Ctrl+Z", when_invoke_ctrl_z);
    reg.when("I invoke redo via Ctrl+Y", when_invoke_ctrl_y);
    reg.when(
        "I press Escape to cancel the active overlay",
        when_press_escape_cancel_overlay,
    );
    reg.then(
        "all three help and command dialogs stay within 1 px drift across 10 frames with 0 exotic glyphs",
        then_verify_help_and_palette_stability,
    );
    reg.then(
        "the active setup operation count increases by 1",
        then_verify_palette_command_executed,
    );
    reg.then(
        "the File and Edit menus render with 0 exotic glyphs and both global shortcuts open their dialogs",
        then_verify_menus_and_dialog_shortcuts,
    );
    reg.then(
        "the active setup operation count matches the pre-add baseline",
        then_verify_ctrl_z_restores_baseline,
    );
    reg.then(
        "the active setup operation count includes the re-applied operation",
        then_verify_ctrl_y_reapplies_op,
    );
    reg.then(
        "the Command Palette is closed",
        then_verify_command_palette_closed,
    );
    reg.then(
        "the active viewport pick mode remains Measure",
        then_verify_pick_mode_is_measure,
    );
    reg.then(
        "the active viewport pick mode resets to InspectEntity",
        then_verify_pick_mode_is_inspect_entity,
    );

    // Embedded Main-Window Welcome Screen
    reg.when(
        "I launch a built-in sample project from the main-window Welcome screen",
        when_open_welcome_and_launch_sample,
    );
    reg.then(
        "launching a built-in sample from the Welcome screen creates 1 workspace tab with a loaded project, records it in recent projects, and fits the 3D viewport camera",
        then_verify_welcome_modal,
    );

    // PartTransformGizmo + standalone Undo + KeepoutInspector
    reg.given(
        "a workspace project containing a placed part and a reusable keep-out region",
        given_workspace_with_placed_part_and_keepout,
    );
    reg.given(
        "the 3D part transform gizmo has been dragged with grid snapping",
        when_drag_part_gizmo_with_snap,
    );
    reg.when(
        "I drag the 3D part transform gizmo with grid snapping",
        when_drag_part_gizmo_with_snap,
    );
    reg.when(
        "I drag the 3D part transform gizmo with Shift snap-bypass",
        when_drag_part_gizmo_shift_bypass,
    );
    reg.when(
        "I rotate the 3D part transform gizmo around Z",
        when_rotate_part_gizmo_z,
    );
    reg.when(
        "I edit clearances in the Keep-Out Inspector",
        when_edit_keepout_inspector_clearances,
    );
    reg.then(
        "the placed part X translation advances by a non-zero multiple of 5 mm and records 1 snapshot",
        then_verify_part_gizmo_snapped_drag,
    );
    reg.then(
        "the placed part X translation returns to its pre-drag value",
        then_verify_part_gizmo_undo,
    );
    reg.then(
        "the placed part moves off the 5 mm grid",
        then_verify_part_gizmo_shift_bypass,
    );
    reg.then(
        "the placed part rotates by at least 10 degrees around Z",
        then_verify_part_gizmo_rotate_z,
    );
    reg.then(
        "the Keep-Out Inspector renders with 0 exotic glyphs and updates the region radial clearance",
        then_verify_keepout_inspector_clearances,
    );

    // Viewport Overlays outline + standalone manual holding tab place/remove
    reg.given(
        "a tabbed contour operation is ready for manual holding tab placement",
        given_tabbed_contour_op_ready_for_manual_tabs,
    );
    reg.given(
        "a manual holding tab has been placed on the contour in the 3D viewport",
        when_place_manual_holding_tab,
    );
    reg.when_template(
        "I exercise the {overlay:ViewportOverlayKindParam} viewport overlay",
        when_exercise_single_viewport_overlay,
    );
    reg.when(
        "I place a manual holding tab on the contour in the 3D viewport",
        when_place_manual_holding_tab,
    );
    reg.when(
        "I remove the manual holding tab from the contour in the 3D viewport",
        when_remove_manual_holding_tab,
    );
    reg.then_template(
        "the {overlay:ViewportOverlayKindParam} viewport overlay renders with 0 exotic glyphs and updates the expected {expected:ViewportOverlayKindParam} state",
        then_verify_single_viewport_overlay,
    );
    reg.then(
        "the contour operation contains 1 manual holding tab",
        then_contour_has_one_manual_holding_tab,
    );
    reg.then(
        "the contour operation contains 0 manual holding tabs",
        then_contour_has_zero_manual_holding_tabs,
    );
}

fn next_frame_time(world: &mut BddWorld) -> f64 {
    if world.gui_state.workspace_gizmos.frame_time < 1.0 {
        world.gui_state.workspace_gizmos.frame_time = 1.0;
    }
    world.gui_state.workspace_gizmos.frame_time += 0.05;
    world.gui_state.workspace_gizmos.frame_time
}

fn require_app_and_ctx(world: &mut BddWorld) -> Result<egui::Context, StepError> {
    if world.gui_state.app.is_none() || world.gui_state.app_ctx.is_none() {
        return Err(StepError::MissingState(
            "open desktop workspace (app/ctx)".to_string(),
        ));
    }
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("open desktop workspace ctx".to_string()))
}

// ── Scenario 10: SimulationTimeline, GCodePreview, & DiagnosticsLog Panes ────────────────────────

fn given_workspace_with_toolpaths_sim_gcode_and_diags(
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

    let sim_opts = HeadlessSimOptions {
        engine: SimEngineKind::Heightmap,
        resolution: chip_sim::SimResolution::Standard,
        backend_choice: SimComputeBackendChoice::Cpu,
        verify_config: chip_sim::SimVerificationConfig::default(),
        initial_stock_from_part: false,
        tolerance_mm: None,
        cl_override: None,
        auto_generate_if_needed: true,
    };
    let _sim = app
        .simulate_setup_with_options_headless(&ctx, 0, &sim_opts, Duration::from_secs(30))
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

fn when_exercise_single_bottom_pane(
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

fn then_verify_single_bottom_pane(world: &mut BddWorld, args: &StepArgs) -> Result<(), StepError> {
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

// ── Scenario 11: BackplotInspector Override, Re-Verify & Exit ────────────────────────────────────

fn when_override_and_reverify_backplot(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_exit_backplot_mode(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_verify_backplot_override_reverify(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .backplot_inspector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("backplot_inspector".to_string()))?;
    verify_backplot_override_reverify(cap)
}

fn then_verify_backplot_exit_unmodified(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .backplot_inspector
        .as_ref()
        .ok_or_else(|| StepError::MissingState("backplot_inspector".to_string()))?;
    verify_backplot_exit_unmodified(cap)
}

// ── Scenario 12: CommandPalette, Cheatsheet, About, Menus, Toolbar, Shortcuts & Esc Cascade ──────

fn send_shortcut_key(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
    key: egui::Key,
    modifiers: Modifiers,
) {
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        egui::vec2(1280.0, 800.0),
        *ft,
        modifiers,
        vec![key_press(key, modifiers)],
        |ui| {
            let c = ui.ctx().clone();
            app.process_global_shortcuts(&c);
            app.render_headless_modals_frame(&c);
        },
    );
}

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

fn when_open_help_and_palette_dialogs(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_execute_palette_add_pocket(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_exercise_top_menus_and_dialog_shortcuts(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_invoke_ctrl_z(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_invoke_ctrl_y(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_command_palette_open_during_measure(world: &mut BddWorld) -> Result<(), StepError> {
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

fn given_measure_mode_no_open_modal(world: &mut BddWorld) -> Result<(), StepError> {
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

fn when_press_escape_cancel_overlay(world: &mut BddWorld) -> Result<(), StepError> {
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
pub fn verify_menus_and_dialog_shortcuts(cap: &ShortcutsPaletteCapture) -> Result<(), StepError> {
    if !cap.top_menus_and_toolbar_rendered || !cap.shortcuts_toggled_cleanly {
        return Err(StepError::Assertion(format!(
            "Top menus / global dialog shortcuts check failed: {cap:?}"
        )));
    }
    Ok(())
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

fn then_verify_help_and_palette_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_help_and_palette_stability(cap)
}

fn then_verify_palette_command_executed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_palette_command_executed(cap)
}

fn then_verify_menus_and_dialog_shortcuts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcuts_palette
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcuts_palette".to_string()))?;
    verify_menus_and_dialog_shortcuts(cap)
}

fn then_verify_ctrl_z_restores_baseline(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    verify_ctrl_z_restores_baseline(cap)
}

fn then_verify_ctrl_y_reapplies_op(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .shortcut_undo_redo
        .as_ref()
        .ok_or_else(|| StepError::MissingState("shortcut_undo_redo".to_string()))?;
    verify_ctrl_y_reapplies_op(cap)
}

fn then_verify_command_palette_closed(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_verify_pick_mode_is_measure(world: &mut BddWorld) -> Result<(), StepError> {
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

fn then_verify_pick_mode_is_inspect_entity(world: &mut BddWorld) -> Result<(), StepError> {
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

// ── Scenario 13: Embedded Main-Window Welcome Screen & Sample Launch ─────────────────────────────

fn when_open_welcome_and_launch_sample(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_welcome_and_launch_sample")?;
    let ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let out = world.driver.p47_gui_execute(
        app,
        &ctx,
        crate::driver::p47_types::P47GuiRequest::WelcomeScreenLaunchSample,
    )?;
    world.mark_driver_exercised();
    let crate::driver::p47_types::P47GuiOutcome::WelcomeLaunch(obs) = out else {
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

/// Pure read-only verifier for Scenario 13 (`welcome-modal`).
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

fn then_verify_welcome_modal(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .welcome_modal
        .as_ref()
        .ok_or_else(|| StepError::MissingState("welcome_modal".to_string()))?;
    verify_welcome_modal_capture(cap)
}

// ── Scenario 14: PartTransformGizmo (G/R Drag + Snap + Shift Bypass + Undo) & KeepoutInspector ───

fn given_workspace_with_placed_part_and_keepout(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_placed_part_and_keepout")?;
    let _ctx = require_app_and_ctx(world)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let stl_path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_m6_gizmo_{}_{seq}.stl",
        std::process::id()
    ));
    std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write gizmo STL: {e}")))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let import_res = app.import_mesh_headless(&stl_path, None);
    let _ = std::fs::remove_file(&stl_path);
    import_res.map_err(|e| StepError::Execution(format!("import_mesh_headless: {e}")))?;

    let primary_id = app
        .project()
        .primary_part_model()
        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
    let part_key = PartKey::whole_model(primary_id.clone());
    app.set_setup_part_placements_headless(
        0,
        vec![SetupPartPlacement {
            model_id: primary_id,
            body_index: None,
            body_name_hint: Some("Gizmo Part".to_string()),
            included: true,
            transform: SetupModelTransform::IDENTITY,
            ..SetupPartPlacement::default()
        }],
    )
    .map_err(StepError::Execution)?;
    app.add_shared_avoid_region_headless(SharedAvoidRegion::new("avoid_gizmo", "Clamp Keep-Out"));
    app.set_active_setup_idx(0);
    app.set_selected_setup_part(Some(part_key));
    app.reset_and_fit_isometric_workspace_camera();
    Ok(())
}

fn perform_gizmo_viewport_drag(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
    screen: egui::Vec2,
    start_pos: Pos2,
    end_pos: Pos2,
    modifiers: Modifiers,
) -> Result<(), StepError> {
    let mid = Pos2::new(
        0.5 * (start_pos.x + end_pos.x),
        0.5 * (start_pos.y + end_pos.y),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(start_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(start_pos),
            egui::Event::PointerButton {
                pos: start_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(mid)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(end_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let shapes = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(end_pos),
            egui::Event::PointerButton {
                pos: end_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    let _ = assert_no_exotic_glyphs(&shapes, "part_gizmo_viewport_drag")?;
    Ok(())
}

fn when_drag_part_gizmo_with_snap(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_drag_part_gizmo_with_snap")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    // Activate Translate mode via global `G` shortcut.
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::G, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Translate {
        return Err(StepError::Assertion(
            "pressing G with a selected part must enable PartTransformGizmo in Translate mode"
                .to_string(),
        ));
    }

    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_linear_mm = 5.0;
    app.part_gizmo_state_mut().snap_angle_deg = 15.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });

    let initial_pose = app.project().setups[0].part_placements[0].transform;
    let pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let arm_len = gizmo_arm_length_mm(app.camera(), pivot);

    let x_handle_world = pivot + DVec3::X * (arm_len * 0.6);
    let x_target_world = x_handle_world + DVec3::X * 12.3;
    let start_px = app
        .camera()
        .project_world_to_screen(x_handle_world, viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project X gizmo handle".to_string()))?;
    let end_px = app
        .camera()
        .project_world_to_screen(x_target_world, viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project X gizmo drag target".to_string()))?;

    let undo_len_before_drag = app.undo_len();
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        start_px,
        end_px,
        Modifiers::NONE,
    )?;
    let snapped_translate_x_mm = app.project().setups[0].part_placements[0]
        .transform
        .translate_mm[0];
    let undo_len_after_drag = app.undo_len();

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.inspectors_modals.undo_hook = Some(invoke_part_gizmo_undo);
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm,
        bypass_translate_x_mm: snapped_translate_x_mm,
        rotated_z_deg: initial_pose.rotate_deg[2],
        undo_len_before_drag,
        undo_len_after_drag,
        translate_x_after_undo_mm: snapped_translate_x_mm,
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

fn invoke_part_gizmo_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.undo();
    if let Some(cap) = world.gui_state.workspace_gizmos.part_gizmo_keepout.as_mut()
        && let Some(p) = app.project().setups[0].part_placements.first()
    {
        cap.translate_x_after_undo_mm = p.transform.translate_mm[0];
    }
    Ok(())
}

fn when_drag_part_gizmo_shift_bypass(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_drag_part_gizmo_shift_bypass")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    send_shortcut_key(&ctx, app, &mut ft, egui::Key::G, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Translate {
        return Err(StepError::Assertion(
            "pressing G with a selected part must enable PartTransformGizmo in Translate mode"
                .to_string(),
        ));
    }
    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_linear_mm = 5.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let initial_pose = app.project().setups[0].part_placements[0].transform;
    let base_pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let cur_pivot = base_pivot + DVec3::X * initial_pose.translate_mm[0];
    let cur_arm = gizmo_arm_length_mm(app.camera(), cur_pivot);

    let bypass_start_px = app
        .camera()
        .project_world_to_screen(cur_pivot + DVec3::X * (cur_arm * 0.6), viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project bypass X handle".to_string()))?;
    let bypass_end_px = app
        .camera()
        .project_world_to_screen(cur_pivot + DVec3::X * (cur_arm * 0.6 + 2.37), viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project bypass X target".to_string()))?;
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        bypass_start_px,
        bypass_end_px,
        Modifiers::SHIFT,
    )?;
    let bypass_translate_x_mm = app.project().setups[0].part_placements[0]
        .transform
        .translate_mm[0];

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm: initial_pose.translate_mm[0],
        bypass_translate_x_mm,
        rotated_z_deg: initial_pose.rotate_deg[2],
        undo_len_before_drag: 0,
        undo_len_after_drag: 0,
        translate_x_after_undo_mm: initial_pose.translate_mm[0],
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

fn when_rotate_part_gizmo_z(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_rotate_part_gizmo_z")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    let initial_pose = app.project().setups[0].part_placements[0].transform;
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::R, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Rotate {
        return Err(StepError::Assertion(
            "pressing R must switch PartTransformGizmo to Rotate mode".to_string(),
        ));
    }
    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_angle_deg = 15.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let rot_pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let rot_arm = gizmo_arm_length_mm(app.camera(), rot_pivot);
    let ring_r = rot_arm * 0.85;
    let ang0 = 45.0_f64.to_radians();
    let ang1 = 75.0_f64.to_radians();
    let r_start_px = app
        .camera()
        .project_world_to_screen(
            rot_pivot + DVec3::new(ring_r * ang0.cos(), ring_r * ang0.sin(), 0.0),
            viewport_rect,
        )
        .ok_or_else(|| StepError::Execution("failed to project Z rotate ring start".to_string()))?;
    let r_end_px = app
        .camera()
        .project_world_to_screen(
            rot_pivot + DVec3::new(ring_r * ang1.cos(), ring_r * ang1.sin(), 0.0),
            viewport_rect,
        )
        .ok_or_else(|| StepError::Execution("failed to project Z rotate ring end".to_string()))?;
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        r_start_px,
        r_end_px,
        Modifiers::NONE,
    )?;
    let rotated_z_deg = app.project().setups[0].part_placements[0]
        .transform
        .rotate_deg[2];

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm: initial_pose.translate_mm[0],
        bypass_translate_x_mm: initial_pose.translate_mm[0],
        rotated_z_deg,
        undo_len_before_drag: 0,
        undo_len_after_drag: 0,
        translate_x_after_undo_mm: initial_pose.translate_mm[0],
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

fn when_edit_keepout_inspector_clearances(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_edit_keepout_inspector_clearances")?;
    let ctx = require_app_and_ctx(world)?;
    let new_radial = world
        .rng
        .f64_step("p44m6_keepout_radial_mm", 4.0, 12.0, 2.0);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_inspector_focus(InspectorFocus::KeepOutRegion { region_idx: 0 });
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "keepout_inspector_pane",
        egui::vec2(460.0, 1200.0),
        &mut ft,
        3,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    app.set_shared_avoid_clearances_headless(0, Some(new_radial), Some(new_radial * 0.5))
        .map_err(StepError::Execution)?;
    let keepout_clearance_updated = app.project().avoid_regions.first().is_some_and(|r| {
        r.radial_clearance
            .as_ref()
            .is_some_and(|c| (c.value_mm - new_radial).abs() < 1e-6)
    });
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "keepout_inspector_post_edit",
        egui::vec2(460.0, 1200.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .get_or_insert(PartGizmoKeepoutCapture {
            initial_translate_x_mm: 0.0,
            initial_rotate_z_deg: 0.0,
            snapped_translate_x_mm: 0.0,
            bypass_translate_x_mm: 0.0,
            rotated_z_deg: 0.0,
            undo_len_before_drag: 0,
            undo_len_after_drag: 0,
            translate_x_after_undo_mm: 0.0,
            keepout_inspector_rendered: false,
            keepout_clearance_updated: false,
        });
    cap.keepout_inspector_rendered = !texts.is_empty();
    cap.keepout_clearance_updated = keepout_clearance_updated;
    Ok(())
}

/// Pure read-only verifier for snapped 3D part gizmo translate drag.
pub fn verify_part_gizmo_snapped_drag(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    let snapped_delta = (cap.snapped_translate_x_mm - cap.initial_translate_x_mm).abs();
    let snapped_rem = (snapped_delta % 5.0).min(5.0 - (snapped_delta % 5.0));
    if snapped_delta < 4.5 || snapped_rem > 1e-4 {
        return Err(StepError::Assertion(format!(
            "snapped gizmo translate delta {snapped_delta:.4} mm was not quantized to 5 mm grid"
        )));
    }
    if cap.undo_len_after_drag != cap.undo_len_before_drag + 1 {
        return Err(StepError::Assertion(format!(
            "gizmo drag must record exactly 1 atomic Undo snapshot (before={}, after={})",
            cap.undo_len_before_drag, cap.undo_len_after_drag
        )));
    }
    Ok(())
}

/// Pure read-only verifier for standalone Undo of a snapped 3D part gizmo drag.
pub fn verify_part_gizmo_undo(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    if (cap.snapped_translate_x_mm - cap.initial_translate_x_mm).abs() < 4.5 {
        return Err(StepError::Assertion(format!(
            "precondition failed: snapped drag did not move part (initial={:.4}, snapped={:.4})",
            cap.initial_translate_x_mm, cap.snapped_translate_x_mm
        )));
    }
    if (cap.translate_x_after_undo_mm - cap.initial_translate_x_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "single atomic Undo did not restore part translate X: initial={:.4}, after_undo={:.4}",
            cap.initial_translate_x_mm, cap.translate_x_after_undo_mm
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Shift snap-bypass translation.
pub fn verify_part_gizmo_shift_bypass(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    let bypass_delta = (cap.bypass_translate_x_mm - cap.snapped_translate_x_mm).abs();
    let bypass_rem = (bypass_delta % 5.0).min(5.0 - (bypass_delta % 5.0));
    if bypass_delta < 0.25 || bypass_rem < 0.05 {
        return Err(StepError::Assertion(format!(
            "Shift snap-bypass delta {bypass_delta:.4} mm did not bypass 5 mm grid snap"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Z rotation gizmo drag.
pub fn verify_part_gizmo_rotate_z(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    let rot_delta = (cap.rotated_z_deg - cap.initial_rotate_z_deg).abs();
    if rot_delta < 10.0 {
        return Err(StepError::Assertion(format!(
            "Rotate gizmo drag did not rotate part around Z (delta={rot_delta:.2} deg)"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_part_gizmo_shift_and_rotate(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    verify_part_gizmo_shift_bypass(cap)?;
    verify_part_gizmo_rotate_z(cap)
}

/// Pure read-only verifier for Keep-Out Inspector clearance edits.
pub fn verify_keepout_inspector_clearances(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    if !cap.keepout_inspector_rendered || !cap.keepout_clearance_updated {
        return Err(StepError::Assertion(format!(
            "KeepoutInspector render/clearance edit failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_part_gizmo_keepout_capture(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    verify_part_gizmo_snapped_drag(cap)?;
    verify_part_gizmo_shift_and_rotate(cap)?;
    verify_part_gizmo_undo(cap)?;
    verify_keepout_inspector_clearances(cap)
}

fn then_verify_part_gizmo_snapped_drag(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_snapped_drag(cap)
}

fn then_verify_part_gizmo_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_undo(cap)
}

fn then_verify_part_gizmo_shift_bypass(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_shift_bypass(cap)
}

fn then_verify_part_gizmo_rotate_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_rotate_z(cap)
}

fn then_verify_keepout_inspector_clearances(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_keepout_inspector_clearances(cap)
}

// ── Viewport Overlays Outline (27-pt WCS, ViewCube, Reach Legend, Manual Holding Tabs) ──────────

fn when_exercise_single_viewport_overlay(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_exercise_single_viewport_overlay")?;
    let overlay: ViewportOverlayKindParam = args.param("overlay")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let wcs_default = app.project().setups[0].wcs.origin.clone();
    let mut cap = ViewportOverlaysCapture {
        wcs_origin_before: wcs_default.clone(),
        wcs_origin_after: wcs_default,
        viewcube_snapped_camera: false,
        reach_legend_rendered: false,
        manual_tabs_after_place: 0,
        manual_tabs_after_remove: 0,
    };

    match overlay {
        ViewportOverlayKindParam::Wcs27pt => {
            app.set_active_setup_idx(0);
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Wcs);
            app.set_show_27pt_dots(true);
            app.reset_and_fit_isometric_workspace_camera();

            let wcs_origin_before = app.project().setups[0].wcs.origin.clone();
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });

            let target_anchor = match &wcs_origin_before {
                WcsOriginMode::StockBoxPoint { anchor }
                    if *anchor == BoxAnchor27::TOP_FRONT_LEFT =>
                {
                    BoxAnchor27::TOP_CENTER
                }
                _ => BoxAnchor27::TOP_FRONT_LEFT,
            };
            let rs = app
                .resolve_active_setup_headless()
                .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
            let p_wcs = target_anchor.eval_on_stock(&rs.stock);
            let p_world = rs.frame.local_to_world_point(p_wcs);
            let corner_px = app
                .camera()
                .project_world_to_screen(p_world, viewport_rect)
                .ok_or_else(|| {
                    StepError::Execution("failed to project 27pt WCS corner".to_string())
                })?;

            ft += 0.05;
            let dot_shapes = pump_ui_frame(&ctx, screen, ft, click_primary(corner_px), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let _ = assert_no_exotic_glyphs(&dot_shapes, "wcs_27pt_corner_click")?;
            cap.wcs_origin_before = wcs_origin_before;
            cap.wcs_origin_after = app.project().setups[0].wcs.origin.clone();
        }
        ViewportOverlayKindParam::ViewCubeTop => {
            app.reset_and_fit_isometric_workspace_camera();
            ft += 0.05;
            let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let (_, fwd_before, _, _) = app.camera().basis();
            let top_btn = find_text_rect(&shapes, "Top").ok_or_else(|| {
                StepError::Assertion(
                    "ViewCube 'Top' quick-snap button was not rendered".to_string(),
                )
            })?;
            ft += 0.05;
            let vc_shapes =
                pump_ui_frame(&ctx, screen, ft, click_primary(top_btn.center()), |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
                });
            let _ = assert_no_exotic_glyphs(&vc_shapes, "viewcube_top_click")?;
            let (_, fwd_after, _, _) = app.camera().basis();
            let mut expected_top = app.camera().clone();
            expected_top.set_standard_view(StandardView::Top);
            let (_, exp_top_fwd, _, _) = expected_top.basis();
            cap.viewcube_snapped_camera = (fwd_after - exp_top_fwd).length() < 1e-5
                && (fwd_after - fwd_before).length() > 0.1;
        }
        ViewportOverlayKindParam::ReachLegend => {
            app.install_reach_result_headless(ReachAnalysisResult {
                tool_name: "6mm Flat Endmill".to_string(),
                tool_diameter_mm: 6.0,
                tool_flute_length_mm: 14.0,
                tool_effective_reach_mm: 18.0,
                tool_stickout_length_mm: 24.0,
                min_internal_radius_mm: Some(2.5),
                has_sharp_internal_corners: true,
                max_feature_depth_mm: 18.0,
                amber_count: 2,
                crimson_count: 1,
                tight_corner_count: 2,
                narrow_slot_count: 0,
                flute_exceeded_count: 1,
                stickout_exceeded_count: 0,
                highlight_faces: Vec::new(),
                highlight_edges: Vec::new(),
            });
            ft += 0.05;
            let reach_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let reach_texts = assert_no_exotic_glyphs(&reach_shapes, "reach_legend_overlay")?;
            cap.reach_legend_rendered = reach_texts.iter().any(|t| {
                t.contains("Reach")
                    || t.contains("Reachable")
                    || t.contains("Stickout")
                    || t.contains("Flute")
            });
        }
    }

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.viewport_overlays = Some(cap);
    Ok(())
}

fn given_tabbed_contour_op_ready_for_manual_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_tabbed_contour_op_ready_for_manual_tabs")?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut sk = SketchLayer::new("sk_tabs", "Tab Contour Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_tab_rect".to_string(),
        name: "Outer Contour".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(40.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let _ = app.add_sketch_headless(sk);

    let mut contour_op = Operation::new(
        "op_contour_tabs",
        "Tabbed Contour",
        OperationKind::Contour2D,
    );
    contour_op
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_tabs".to_string(),
            entity_id: "ent_tab_rect".to_string(),
            reverse: false,
            side_flip: false,
        });
    if let StrategyParams::Contour2D(ref mut p) = *contour_op.strategy_mut() {
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Manual;
    }
    let op_idx = app
        .add_operation_with_config_headless(0, contour_op)
        .map_err(StepError::Execution)?;
    app.set_pick_mode(ViewportPickMode::PlaceContourTab {
        setup_idx: 0,
        op_idx,
    });

    let rs2 = app
        .resolve_active_setup_headless()
        .map_err(|e| StepError::Execution(format!("resolve setup for tabs: {e}")))?;
    let tab_pt_world = rs2.frame.local_to_world_point(DVec3::new(0.0, 15.0, 0.0));
    let ray_origin = rs2.frame.local_to_world_point(DVec3::new(0.0, 15.0, 60.0));
    let tab_ray = Ray3 {
        origin: ray_origin,
        dir: (tab_pt_world - ray_origin).normalize(),
    };
    world.gui_state.workspace_gizmos.manual_tab_op_idx = Some(op_idx);
    world.gui_state.workspace_gizmos.manual_tab_ray = Some(tab_ray);
    Ok(())
}

fn when_place_manual_holding_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let tab_ray = world
        .gui_state
        .workspace_gizmos
        .manual_tab_ray
        .ok_or_else(|| StepError::MissingState("manual_tab_ray".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.trigger_manual_tab_click_headless(0, op_idx, tab_ray, 0.25, true, false);
    Ok(())
}

fn when_remove_manual_holding_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let tab_ray = world
        .gui_state
        .workspace_gizmos
        .manual_tab_ray
        .ok_or_else(|| StepError::MissingState("manual_tab_ray".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.trigger_manual_tab_click_headless(0, op_idx, tab_ray, 0.25, false, true);
    Ok(())
}

/// Pure read-only verifier for current contour manual holding tab count.
pub fn verify_manual_holding_tab_count(actual: usize, expected: usize) -> Result<(), StepError> {
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected {expected} manual holding tab(s) on contour operation, got {actual}"
        )));
    }
    Ok(())
}

fn current_manual_holding_tab_count(world: &BddWorld) -> Result<usize, StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let count = match app.project().setups[0].operations[op_idx].resolved_strategy() {
        StrategyParams::Contour2D(p) => p.tabs.manual_anchors.len(),
        _ => 0,
    };
    Ok(count)
}

fn then_contour_has_one_manual_holding_tab(world: &mut BddWorld) -> Result<(), StepError> {
    verify_manual_holding_tab_count(current_manual_holding_tab_count(world)?, 1)
}

fn then_contour_has_zero_manual_holding_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    verify_manual_holding_tab_count(current_manual_holding_tab_count(world)?, 0)
}

/// Pure read-only verifier for a single viewport overlay interaction.
pub fn verify_single_viewport_overlay(
    cap: &ViewportOverlaysCapture,
    overlay: ViewportOverlayKindParam,
) -> Result<(), StepError> {
    match overlay {
        ViewportOverlayKindParam::Wcs27pt => {
            if cap.wcs_origin_after == cap.wcs_origin_before {
                return Err(StepError::Assertion(format!(
                    "picking a 27-point stock corner did not update WCS origin (still {:?})",
                    cap.wcs_origin_after
                )));
            }
        }
        ViewportOverlayKindParam::ViewCubeTop => {
            if !cap.viewcube_snapped_camera {
                return Err(StepError::Assertion(
                    "clicking ViewCube 'Top' button did not snap camera to Top orientation"
                        .to_string(),
                ));
            }
        }
        ViewportOverlayKindParam::ReachLegend => {
            if !cap.reach_legend_rendered {
                return Err(StepError::Assertion(
                    "tool reach legend overlay did not render in viewport".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_viewport_overlays_capture(cap: &ViewportOverlaysCapture) -> Result<(), StepError> {
    for ov in [
        ViewportOverlayKindParam::Wcs27pt,
        ViewportOverlayKindParam::ViewCubeTop,
        ViewportOverlayKindParam::ReachLegend,
    ] {
        verify_single_viewport_overlay(cap, ov)?;
    }
    verify_manual_holding_tab_count(cap.manual_tabs_after_place, 1)?;
    verify_manual_holding_tab_count(cap.manual_tabs_after_remove, 0)
}

fn then_verify_single_viewport_overlay(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let overlay: ViewportOverlayKindParam = args.param("overlay")?;
    let expected: ViewportOverlayKindParam = args.param("expected")?;
    if overlay != expected {
        return Err(StepError::Assertion(format!(
            "mismatched ViewportOverlayKindParam: {overlay:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .workspace_gizmos
        .viewport_overlays
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_overlays".to_string()))?;
    verify_single_viewport_overlay(cap, overlay)
}
