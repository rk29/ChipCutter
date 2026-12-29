//! Desktop Workspace Panes (`SimulationTimeline`, `GCodePreview`, `DiagnosticsLog`),
//! `BackplotInspector`, `CommandPalette` / Shortcuts / Menus / Toolbar / `Esc` Cascade,
//! `WelcomeModal`, `PartTransformGizmo` (`G`/`R` drag + Undo) & `KeepoutInspector`, and
//! Viewport Overlays (27-pt WCS, ViewCube, Reach Legend, Manual Holding Tabs) BDD steps
//! (`behavior/gui/workspace_shortcuts_and_gizmos.feature`, cleaned up under Phase 45 `H1`/`H2`).

use std::sync::atomic::AtomicU64;

use chip_cam::WcsOriginMode;
use chip_gui::app::ChipCutterApp;
use chip_math::Ray3;
use egui::Modifiers;

use crate::{
    builders::gui_harness::{ModalStabilityReport, key_press, pump_ui_frame_with_modifiers},
    registry::{StepError, StepRegistry},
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
        "I re-verify the Backplot Inspector with overridden tool and stock settings",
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
        "I toggle the Settings and Shortcuts Cheatsheet global shortcuts from the menu bar",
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
        "the File and Edit menus render with 0 exotic glyphs",
        then_verify_menus_rendered_cleanly,
    );
    reg.then(
        "both global shortcuts open their dialogs",
        then_verify_dialog_shortcuts_opened,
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
        "the placed part X translation advances by a non-zero multiple of the snap grid",
        then_verify_part_gizmo_snapped_translation,
    );
    reg.then(
        "dragging the 3D part transform gizmo records 1 history snapshot",
        then_verify_part_gizmo_undo_snapshot,
    );
    reg.then(
        "the placed part X translation returns to its pre-drag value",
        then_verify_part_gizmo_undo,
    );
    reg.then(
        "the placed part moves off the snap grid",
        then_verify_part_gizmo_shift_bypass,
    );
    reg.then(
        "the placed part rotates measurably around Z",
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

mod gizmos_and_overlays;
mod panes_and_shortcuts;

use gizmos_and_overlays::*;
use panes_and_shortcuts::*;

#[cfg(test)]
pub use gizmos_and_overlays::{
    verify_part_gizmo_keepout_capture, verify_viewport_overlays_capture,
};
#[cfg(test)]
pub use panes_and_shortcuts::{
    verify_backplot_inspector_capture, verify_bottom_panes_capture,
    verify_shortcuts_palette_capture, verify_welcome_modal_capture,
};
