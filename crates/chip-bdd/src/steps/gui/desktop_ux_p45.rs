//! Phase 45 Milestone `p45-m7` (`chip-gui` Lever C) atomic Desktop UX BDD steps
//! (`behavior/gui/desktop_camera_navigation_and_panels.feature`):
//! - Scenarios 1–6 (`navigation`): standard camera views & projection, mouse presets, Project
//!   Browser keyboard tree navigation, interactive Lay Flat / Align Edge picks, interactive
//!   toe-clamp & cylinder keep-out placement, and interactive 2D sketch primitive drawing.
//! - Scenarios 7–11 (`panels`): preferences TOML persistence & workspace layout reset, Command
//!   Palette search/execute & Post-Processor profile tabs, About dialog, multi-setup simulation
//!   timeline & metrology summary cards, and standalone backplot diagnostics G-code line jump.
//!
//! Every rendered modal, panel, and dialog is verified with 10-frame headless `egui` layout
//! stability (`<= 1.0 px` drift) and zero exotic Unicode glyphs.

pub mod navigation;
pub mod panels;

use chip_gui::{
    WorkspaceLayoutShares,
    camera::{MousePreset, StandardView},
    panels::post_profile_inspector::PostProfileTab,
    theme::AppTheme,
};
use chip_math::DisplayUnit;

use crate::{
    builders::gui_harness::ModalStabilityReport,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub const STABILITY_FRAMES: usize = 10;

/// Recorded alignment accuracy for one standard CAD camera view.
#[derive(Debug, Clone)]
pub struct CameraViewObservation {
    pub view: StandardView,
    pub forward_err: f64,
    pub right_err: f64,
    pub up_err: f64,
}

/// Scenario 1 capture: standard camera views & perspective/orthographic projection toggle.
#[derive(Debug, Clone)]
pub struct CameraViewsProjectionCapture {
    pub views: Vec<CameraViewObservation>,
    pub started_orthographic: bool,
    pub after_first_toggle_orthographic: bool,
    pub after_second_toggle_orthographic: bool,
    pub projection_params_finite: bool,
}

/// Recorded orbit, pan, and zoom deltas for a single mouse navigation preset.
#[derive(Debug, Clone)]
pub struct MousePresetObservation {
    pub preset: MousePreset,
    pub orbit_forward_delta: f64,
    pub pan_target_shift_mm: f64,
    pub zoom_relative_delta: f64,
}

/// Scenario 2 capture: mouse navigation presets (`Fusion360`, `SolidWorks`, `FreeCadBlender`).
#[derive(Debug, Clone)]
pub struct MousePresetsCapture {
    pub presets: Vec<MousePresetObservation>,
    pub trackball_orbit_delta: f64,
}

/// Scenario 3 capture: Project Browser tree keyboard navigation & inline edits.
#[derive(Debug, Clone)]
pub struct BrowserKeyboardNavCapture {
    pub frames_audited: usize,
    pub focus_moved_down_and_up: bool,
    pub collapse_hid_child_row: bool,
    pub expand_revealed_child_row: bool,
    pub renamed_item_applied: bool,
    pub deleted_item_count_before: usize,
    pub deleted_item_count_after: usize,
    pub nav_resolver_transitions_valid: bool,
}

/// Scenario 4 capture: interactive viewport face-pick Lay Flat & Align Edge for Setup & Stock.
#[derive(Debug, Clone)]
pub struct FaceEdgeOrientCapture {
    pub lay_flat_mode_entered: bool,
    pub lay_flat_face_aligned_dot: f64,
    pub align_edge_mode_entered: bool,
    pub align_edge_axis_dot: f64,
    pub align_edge_preserved_z_dot: f64,
    pub stock_align_edge_mode_entered: bool,
    pub stock_align_edge_rotated: bool,
}

/// Scenario 5 capture: interactive click-to-place toe clamp & cylindrical keep-out.
#[derive(Debug, Clone)]
pub struct FixtureInteractivePlaceCapture {
    pub clamp_mode_entered: bool,
    pub clamp_expected_xy: [f64; 2],
    pub clamp_placed_xy: Option<[f64; 2]>,
    pub pin_mode_entered: bool,
    pub pin_expected_xy: [f64; 2],
    pub pin_placed_xy: Option<[f64; 2]>,
}

/// Scenario 6 capture: interactive 2D sketch drawing across 5 shape tools.
#[derive(Debug, Clone)]
pub struct InteractiveSketchDrawCapture {
    pub initial_entity_count: usize,
    pub final_entity_count: usize,
    pub has_valid_rectangle: bool,
    pub has_valid_circle: bool,
    pub has_valid_slot: bool,
    pub has_valid_polygon: bool,
    pub has_valid_bolt_circle: bool,
    pub inspector_frames_audited: usize,
}

/// Scenario 7 capture: preferences TOML persistence & workspace layout reset.
#[derive(Debug, Clone)]
pub struct PrefsAndLayoutResetCapture {
    pub settings_stability: ModalStabilityReport,
    pub expected_theme: AppTheme,
    pub reloaded_theme: AppTheme,
    pub expected_units: DisplayUnit,
    pub reloaded_units: DisplayUnit,
    pub perturbed_shares_diverged: bool,
    pub shares_after_reset: WorkspaceLayoutShares,
}

/// Scenario 8 capture: Command Palette search/execute & Post-Processor profile tabs.
#[derive(Debug, Clone)]
pub struct CommandPaletteAndPostTabsCapture {
    pub palette_stability: ModalStabilityReport,
    pub fuzzy_matched_top_command: bool,
    pub ops_before_command: usize,
    pub ops_after_command: usize,
    pub post_modal_stability: ModalStabilityReport,
    pub visited_tabs: Vec<PostProfileTab>,
    pub all_tabs_rendered_text: bool,
}

/// Scenario 9 capture: About dialog version, build, platform, and license details.
#[derive(Debug, Clone)]
pub struct AboutDialogCapture {
    pub stability: ModalStabilityReport,
    pub rendered_texts: Vec<String>,
    pub copy_summary: String,
    pub expected_version: String,
    pub expected_platform: String,
    pub expected_license: String,
}

/// Scenario 10 capture: multi-setup simulation timeline & metrology summary cards.
#[derive(Debug, Clone)]
pub struct MultiSetupSimCardsCapture {
    pub setup_names: Vec<String>,
    pub rendered_texts: Vec<String>,
    pub timeline_frames_audited: usize,
    pub summary_setup_count: usize,
    pub metrology_removed_volumes_positive: bool,
    pub metrology_cycle_time_consistent: bool,
}

/// Scenario 11 capture: standalone backplot diagnostics click-to-jump G-code line highlight.
#[derive(Debug, Clone)]
pub struct BackplotDiagnosticJumpCapture {
    pub diagnostics_frames_audited: usize,
    pub gcode_frames_audited: usize,
    pub expected_diagnostic_lines: Vec<usize>,
    pub jumped_active_line: Option<usize>,
    pub gcode_preview_rendered_line: bool,
}

/// Consolidated Lever C desktop UX state carried on [`super::GuiState`].
#[derive(Debug, Default)]
pub struct DesktopUxP45State {
    pub frame_time: f64,
    pub camera_views: Option<CameraViewsProjectionCapture>,
    pub mouse_presets: Option<MousePresetsCapture>,
    pub browser_kbd_nav: Option<BrowserKeyboardNavCapture>,
    pub face_edge_orient: Option<FaceEdgeOrientCapture>,
    pub fixture_place: Option<FixtureInteractivePlaceCapture>,
    pub sketch_draw: Option<InteractiveSketchDrawCapture>,
    pub prefs_layout: Option<PrefsAndLayoutResetCapture>,
    pub palette_post_tabs: Option<CommandPaletteAndPostTabsCapture>,
    pub about_dialog: Option<AboutDialogCapture>,
    pub multi_setup_sim: Option<MultiSetupSimCardsCapture>,
    pub backplot_diag_jump: Option<BackplotDiagnosticJumpCapture>,
}

/// Registers all 11 Lever C desktop UX scenarios on `reg`.
pub(super) fn register(reg: &mut StepRegistry) {
    navigation::register(reg);
    panels::register(reg);
}

pub(super) fn next_frame_time(world: &mut BddWorld) -> f64 {
    if world.gui_state.desktop_ux_p45.frame_time < 1.0 {
        world.gui_state.desktop_ux_p45.frame_time = 1.0;
    }
    world.gui_state.desktop_ux_p45.frame_time += 0.05;
    world.gui_state.desktop_ux_p45.frame_time
}

pub(super) fn require_app_and_ctx(world: &mut BddWorld) -> Result<egui::Context, StepError> {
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
