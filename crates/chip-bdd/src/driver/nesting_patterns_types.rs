//! Driver-neutral request, observation, and scenario-state DTOs for Phase 47 (`p47-m6`).

use std::path::PathBuf;

use chip_cam::{PartPatternSpec, SetupPartPlacement, SheetNestReport, SheetNestSpec};
use chip_gui::theme::AppTheme;

use crate::{
    builders::gui_harness::ModalStabilityReport,
    steps::params::{GrainRotationMode, PartPatternUiMode},
};

/// Posed 3D bounds and mirror metadata for one composed part instance.
#[derive(Debug, Clone, PartialEq)]
pub struct P47ComposedPartSummary {
    pub part_key: String,
    pub min_mm: [f64; 3],
    pub max_mm: [f64; 3],
    pub triangle_count: usize,
    pub signed_volume_mm3: f64,
    pub outward_normals_valid: bool,
}

/// Result of applying a parametric part pattern through a [`crate::driver::BddDriver`].
#[derive(Debug, Clone, PartialEq)]
pub struct P47PatternOutcome {
    pub pattern_id: String,
    pub placements: Vec<SetupPartPlacement>,
    pub composed_parts: Vec<P47ComposedPartSummary>,
    pub all_outward_normals_valid: bool,
}

/// Result of clearing a parametric part pattern through a [`crate::driver::BddDriver`].
#[derive(Debug, Clone, PartialEq)]
pub struct P47ClearPatternOutcome {
    pub removed_instance_count: usize,
    pub remaining_placements: Vec<SetupPartPlacement>,
}

/// Result of attempting an invalid pattern or sheet-nesting request.
#[derive(Debug, Clone, PartialEq)]
pub struct P47RejectedRequestOutcome {
    pub rejected: bool,
    pub error_message: String,
    pub placements_unchanged: bool,
}

/// Result of running 2D true-shape sheet nesting through a [`crate::driver::BddDriver`].
#[derive(Debug, Clone, PartialEq)]
pub struct P47SheetNestOutcome {
    pub report: SheetNestReport,
    pub placements: Vec<SetupPartPlacement>,
    pub stock_box_dims_mm: Option<[f64; 3]>,
    pub placed_2d_aabbs: Vec<([f64; 2], [f64; 2])>,
    pub min_inter_part_clearance_mm: Option<f64>,
    pub all_within_border_margin: bool,
}

/// Comprehensive zero-warning audit summary for one opened built-in sample project.
#[derive(Debug, Clone, PartialEq)]
pub struct P47SampleAuditRecord {
    pub slug: String,
    pub workpiece_material_id: String,
    pub workpiece_material_name: String,
    pub validation_errors: Vec<String>,
    pub validation_warnings: Vec<String>,
    pub preset_mismatched_count: usize,
    pub preset_needing_update_count: usize,
    pub machine_limit_warnings: Vec<String>,
    pub material_mismatch_findings: Vec<String>,
    pub machinability_warnings: Vec<String>,
    pub machinability_criticals: Vec<String>,
}

/// Unified cross-driver request dispatched through [`crate::driver::BddDriver::nesting_patterns_execute`].
#[derive(Debug, Clone)]
pub enum NestingPatternsRequest {
    ApplyPartPattern {
        setup_id: String,
        spec: PartPatternSpec,
    },
    ClearPartPattern {
        setup_id: String,
        pattern_id: Option<String>,
    },
    AttemptInvalidPartPattern {
        setup_id: String,
        spec: PartPatternSpec,
    },
    NestSheet {
        setup_id: String,
        spec: SheetNestSpec,
    },
    AttemptInvalidSheetNest {
        setup_id: String,
        spec: SheetNestSpec,
    },
    AuditSample {
        slug: String,
        project_dir: Option<PathBuf>,
    },
}

/// Unified cross-driver outcome returned by [`crate::driver::BddDriver::nesting_patterns_execute`].
#[derive(Debug, Clone)]
pub enum NestingPatternsOutcome {
    PatternApplied(P47PatternOutcome),
    PatternCleared(P47ClearPatternOutcome),
    Rejected(P47RejectedRequestOutcome),
    SheetNested(P47SheetNestOutcome),
    SampleAudited(P47SampleAuditRecord),
}

/// User decision at the desktop unsaved-changes confirmation modal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum P47DirtyCloseChoice {
    CleanImmediate,
    Cancel,
    Discard,
    Save,
}

/// `@gui`-only request dispatched through [`crate::driver::BddDriver::nesting_patterns_gui_execute`].
#[derive(Debug, Clone)]
pub enum NestingPatternsGuiRequest {
    /// Render the zero-tab main-window Welcome screen, verify stability & absence of a floating
    /// Welcome dialog modal, launch a built-in sample, track recent files, and fit camera.
    WelcomeScreenLaunchSample,
    /// Inspect the main window at 0 open tabs before opening any project.
    InspectZeroTabWelcome,
    /// Open a saved `.chip.toml` project file into the desktop workspace (creates a new tab or
    /// focuses an already-open canonical tab).
    OpenSavedProjectFile { path: PathBuf },
    /// Edit and select distinct items in two open tabs and switch between them (without invoking
    /// undo) to verify active selection and 3D viewport CAD revision isolation.
    EditSelectAndSwitchTabs {
        tab_a_id: u64,
        tab_b_id: u64,
        rename_a: String,
        rename_b: String,
    },
    /// Undo the active tab's edit and inspect the other open tab to verify isolated undo history.
    UndoActiveTabIsolation {
        tab_a_id: u64,
        tab_b_id: u64,
        expected_tab_a_original: String,
        expected_tab_b_edited: String,
    },
    /// Make the specified tab dirty via a real undoable project rename edit so close-guard prompts
    /// trigger truthfully.
    MarkTabDirtyViaEdit { tab_id: u64, new_name: String },
    /// Close a specific tab via its rendered tab-bar close button (`x`) or `Ctrl+W`, optionally
    /// interacting with the unsaved-changes confirmation modal buttons.
    CloseTabWithChoice {
        tab_id: u64,
        choice: P47DirtyCloseChoice,
    },
    /// Switch to `theme`, pump 10 frames of the top project tab bar, and measure height stability
    /// and glyph hygiene.
    InspectTabBarTheme { theme: AppTheme },
    /// Trigger `Close All Tabs` from the rendered File menu / tab bar and resolve the unsaved-tab
    /// confirmation prompt cleanly.
    CloseAllTabsAndResolve,
    /// Seed the active desktop tab with multiple imported 3D part models (and optionally a
    /// `Contour2D` operation) for Setup/Operation Inspector nesting & shared-tab scenarios.
    SeedMultiPartWorkspace { with_contour_op: bool },
    /// Apply a rectangular 2D pattern with explicit randomized spacing via real Setup Inspector
    /// widgets and measure inter-instance gaps through `ChipCutterApp::measure_pair_headless`.
    ApplyRectPatternWithMeasure {
        count_x: u32,
        count_y: u32,
        spacing_x_mm: f64,
        spacing_y_mm: f64,
    },
    /// Apply a rotating polar array pattern with explicit randomized radius via real Setup
    /// Inspector widgets and measure radial distances through `ChipCutterApp::measure_pair_headless`.
    ApplyPolarPatternWithMeasure { count: u32, radius_mm: f64 },
    /// Apply an X-axis mirrored pattern with explicit randomized plane offset via real Setup
    /// Inspector widgets and measure distances from the mirror plane via `measure_pair_headless`.
    ApplyMirrorXPatternWithMeasure { offset_mm: f64 },
    /// Invoke undo via the desktop workspace after Setup Inspector pattern edits, capturing exact
    /// post-undo placement position & orientation.
    UndoInspectorPattern,
    /// Configure sheet dimensions, spacing, grain direction, and overflow quantities in the
    /// rendered Setup Inspector `2D Sheet Nesting` sub-tab.
    ConfigureInspectorNesting {
        sheet_width_mm: f64,
        sheet_height_mm: f64,
        spacing_mm: f64,
        overflow_qty: u32,
    },
    /// Click `"Nest Sheet"` in the rendered Setup Inspector and capture rendered utilization &
    /// overflow feedback.
    RunInspectorNesting,
    /// Enable shared holding tabs in the rendered Contour2D Operation Inspector and measure 10-frame
    /// Passes-tab layout stability & glyph hygiene.
    EnableSharedTabsInInspector,
    /// Pump 10 frames across Setup Inspector (`Pattern Generator` + `2D Sheet Nesting` sub-tabs)
    /// to audit layout stability (`<= 1.0 px` drift) and ASCII glyphs.
    InspectSetupPatternNestingStability,
}

/// Observation of launching a built-in sample from the embedded main-window Welcome screen.
#[derive(Debug, Clone)]
pub struct P47WelcomeLaunchObs {
    pub stability: ModalStabilityReport,
    pub initial_tab_count: usize,
    pub post_launch_tab_count: usize,
    pub no_floating_welcome_modal: bool,
    pub entered_workspace: bool,
    pub sample_loaded_cleanly: bool,
    pub recent_project_tracked: bool,
    pub camera_fitted_to_workspace: bool,
}

/// Observation of inspecting the main window at 0 open project tabs.
#[derive(Debug, Clone)]
pub struct P47ZeroTabWelcomeObs {
    pub is_welcome_view: bool,
    pub tab_count: usize,
    pub welcome_actions_rendered: bool,
    pub no_floating_welcome_modal: bool,
    pub tab_bar_hidden: bool,
    pub exotic_glyph_violations: Vec<String>,
}

/// Observation after opening a saved project file in the desktop workspace.
#[derive(Debug, Clone)]
pub struct P47OpenedTabObs {
    pub tab_count: usize,
    pub active_tab_id: Option<u64>,
    pub is_welcome_view: bool,
    pub active_project_name: String,
    pub tab_titles: Vec<String>,
}

/// Observation of multi-tab state isolation across two open project tabs.
#[derive(Debug, Clone)]
pub struct P47TabIsolationObs {
    pub tab_count: usize,
    pub tab_a_name: String,
    pub tab_b_name: String,
    pub tab_a_undo_len: usize,
    pub tab_b_undo_len: usize,
    pub tab_a_cad_rev: u64,
    pub tab_b_cad_rev: u64,
    pub tab_a_focus_isolated: bool,
    pub tab_b_focus_isolated: bool,
    pub tab_a_undo_isolated: bool,
    pub tab_titles: Vec<String>,
}

/// Observation of closing a single workspace tab (clean or dirty).
#[derive(Debug, Clone)]
pub struct P47TabCloseObs {
    pub choice: P47DirtyCloseChoice,
    pub prompted_unsaved: bool,
    pub tab_still_open: bool,
    pub tab_count: usize,
    pub is_welcome_view: bool,
    pub saved_to_disk_ok: bool,
}

/// Observation of 10-frame top project tab bar height stability in a single theme.
#[derive(Debug, Clone)]
pub struct P47TabBarThemeObs {
    pub theme_label: String,
    pub heights_px: Vec<f32>,
    pub max_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub tab_bar_rendered: bool,
}

/// Observation of closing all open tabs via `Close All Tabs` and resolving dirty prompt.
#[derive(Debug, Clone)]
pub struct P47CloseAllTabsObs {
    pub prompted_unsaved: bool,
    pub final_tab_count: usize,
    pub returned_to_welcome: bool,
    pub tab_bar_hidden: bool,
}

/// Observation of isolated per-tab undo across two open project tabs.
#[derive(Debug, Clone)]
pub struct P47TabUndoIsolationObs {
    pub undo_succeeded: bool,
    pub tab_a_name_after_undo: String,
    pub tab_b_name_after_undo: String,
    pub expected_tab_a_original: String,
    pub expected_tab_b_edited: String,
    pub tab_b_undo_len_after: usize,
}

/// Single Measure-tool pair measurement observation in Setup WCS millimeters.
#[derive(Debug, Clone, PartialEq)]
pub struct P47MeasuredPairObs {
    pub label: String,
    pub delta_x_mm: f64,
    pub delta_y_mm: f64,
    pub delta_z_mm: f64,
    pub distance_xy_mm: f64,
    pub distance_3d_mm: f64,
}

/// Observation of applying a randomized Setup Inspector pattern and verifying via the Measure tool.
#[derive(Debug, Clone)]
pub struct P47PatternMeasureObs {
    pub mode: PartPatternUiMode,
    pub placement_count_before: usize,
    pub placement_count_after: usize,
    pub pre_pattern_translate_mm: [f64; 3],
    pub pre_pattern_rotate_deg: [f64; 3],
    pub pairs: Vec<P47MeasuredPairObs>,
    pub instance_angles_deg: Vec<f64>,
    pub instance_rot_z_deg: Vec<f64>,
    pub mirrored_flags: Vec<bool>,
    pub mirror_plane_x_mm: Option<f64>,
    pub instance_centers_wcs: Vec<[f64; 3]>,
}

/// Observation of undoing a Setup Inspector pattern and checking pre-pattern pose restoration.
#[derive(Debug, Clone)]
pub struct P47PatternUndoObs {
    pub undo_succeeded: bool,
    pub placement_count_after_undo: usize,
    pub translate_after_undo: Option<[f64; 3]>,
    pub rotate_after_undo: Option<[f64; 3]>,
}

/// Observation of applying a pattern from the Setup Inspector UI.
#[cfg(test)]
#[derive(Debug, Clone)]
pub struct P47InspectorPatternObs {
    pub mode: PartPatternUiMode,
    pub placement_count_before: usize,
    pub placement_count_after: usize,
    pub has_mirrored_placement: bool,
    pub undo_len_after: usize,
}

/// Observation of running 2D sheet nesting from the Setup Inspector UI.
#[derive(Debug, Clone)]
pub struct P47InspectorNestingObs {
    pub report: Option<SheetNestReport>,
    pub status_text: Option<String>,
    pub rendered_utilization_text: bool,
    pub rendered_overflow_text: bool,
    pub placement_count: usize,
    pub sheet_width_mm: f64,
    pub sheet_height_mm: f64,
    pub requested_total: usize,
    pub placed_within_sheet_bounds: bool,
}

/// Observation of enabling shared holding tabs in the Contour2D Operation Inspector UI.
#[derive(Debug, Clone)]
pub struct P47SharedTabsUiObs {
    pub tabs_enabled: bool,
    pub shared_tabs_enabled: bool,
    pub silhouettes_selected: bool,
    pub contour_passes_max_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub frames_checked: usize,
}

/// Observation of 10-frame layout stability across pattern, nesting, and shared-tab inspectors.
#[derive(Debug, Clone)]
pub struct P47InspectorStabilityObs {
    pub setup_pattern_max_drift_px: f32,
    pub setup_nesting_max_drift_px: f32,
    pub contour_passes_max_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
    pub frames_checked: usize,
}

/// `@gui`-only outcome returned by [`crate::driver::BddDriver::nesting_patterns_gui_execute`].
#[derive(Debug, Clone)]
pub enum NestingPatternsGuiOutcome {
    WelcomeLaunch(P47WelcomeLaunchObs),
    ZeroTabWelcome(P47ZeroTabWelcomeObs),
    OpenedTab(P47OpenedTabObs),
    TabIsolation(P47TabIsolationObs),
    TabUndoIsolation(P47TabUndoIsolationObs),
    TabMarkedDirty { tab_id: u64, is_dirty: bool },
    TabClosed(P47TabCloseObs),
    TabBarTheme(P47TabBarThemeObs),
    ClosedAllTabs(P47CloseAllTabsObs),
    SeededMultiPart,
    PatternMeasured(P47PatternMeasureObs),
    InspectorPatternUndone(P47PatternUndoObs),
    InspectorNestingConfigured,
    InspectorNestingRun(P47InspectorNestingObs),
    SharedTabsEnabled(P47SharedTabsUiObs),
    InspectorStability(P47InspectorStabilityObs),
}

/// Scenario-scoped Phase 47 observation state stored on [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default)]
pub struct NestingPatternsState {
    // Patterned model instancing
    pub rect_count_x: u32,
    pub rect_count_y: u32,
    pub rect_spacing_x_mm: f64,
    pub rect_spacing_y_mm: f64,
    pub rect_outcome: Option<P47PatternOutcome>,
    pub polar_initial_count: u32,
    pub polar_initial_sweep_deg: f64,
    pub polar_center_xy_mm: [f64; 2],
    pub polar_radius_mm: f64,
    pub polar_initial_outcome: Option<P47PatternOutcome>,
    pub polar_updated_count: u32,
    pub polar_updated_sweep_deg: f64,
    pub polar_updated_outcome: Option<P47PatternOutcome>,
    pub clear_outcome: Option<P47ClearPatternOutcome>,
    pub mirror_axis_offset_mm: f64,
    pub mirror_source_bounds: Option<([f64; 3], [f64; 3])>,
    pub mirror_outcome: Option<P47PatternOutcome>,
    pub pattern_rejected: Option<P47RejectedRequestOutcome>,

    // 2D sheet nesting & shared holding tabs
    pub nest_sheet_w_mm: f64,
    pub nest_sheet_h_mm: f64,
    pub nest_border_margin_mm: f64,
    pub nest_tool_dia_mm: f64,
    pub nest_requested_total: usize,
    pub nest_outcome: Option<P47SheetNestOutcome>,
    pub grain_mode_outcomes: Vec<(GrainRotationMode, f64, P47SheetNestOutcome)>,
    pub nest_rejected: Option<P47RejectedRequestOutcome>,
    pub shared_tabs_enabled: bool,

    // Built-in sample zero-warning audits
    pub sample_audit_records: Vec<P47SampleAuditRecord>,

    // Tabbed desktop workspace (@gui)
    pub temp_dir_paths: Vec<PathBuf>,
    pub saved_project_paths: Vec<PathBuf>,
    pub opened_tab_ids: Vec<u64>,
    pub zero_tab_welcome: Option<P47ZeroTabWelcomeObs>,
    pub first_open_tab: Option<P47OpenedTabObs>,
    pub second_open_tab: Option<P47OpenedTabObs>,
    pub duplicate_open_tab: Option<P47OpenedTabObs>,
    pub tab_isolation: Option<P47TabIsolationObs>,
    pub tab_undo_isolation: Option<P47TabUndoIsolationObs>,
    pub close_clean_obs: Option<P47TabCloseObs>,
    pub close_cancel_obs: Option<P47TabCloseObs>,
    pub close_discard_obs: Option<P47TabCloseObs>,
    pub close_save_obs: Option<P47TabCloseObs>,
    pub tab_bar_themes: Vec<P47TabBarThemeObs>,
    pub close_all_obs: Option<P47CloseAllTabsObs>,

    // Setup/Contour nesting & pattern UI (@gui)
    pub pattern_measure_obs: Option<P47PatternMeasureObs>,
    pub pattern_undo_obs: Option<P47PatternUndoObs>,
    pub inspector_nesting_configured: bool,
    pub inspector_nesting_sheet_dims: (f64, f64),
    pub inspector_nesting_requested_total: usize,
    pub inspector_nesting_run: Option<P47InspectorNestingObs>,
    pub shared_tabs_ui: Option<P47SharedTabsUiObs>,
    pub inspector_stability: Option<P47InspectorStabilityObs>,
}

impl Drop for NestingPatternsState {
    fn drop(&mut self) {
        for dir in self.temp_dir_paths.drain(..) {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
