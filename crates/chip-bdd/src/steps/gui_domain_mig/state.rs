//! Scenario state and tolerance constants for migrated GUI, CAD, Material, WCS, and Thread-Post
//! BDD steps.

use std::path::PathBuf;

use chip_cad::{FaceId, MeasurementResult};
use chip_cam::{HeightReference, OperationStatus, ResolvedSetup, Setup};
use chip_gui::{app::ChipCutterApp, panels::ViewportPickMode};
use chip_math::{DVec2, DVec3};
use chip_post::{PostOutputFile, PostProfile};
use chip_sketch::SketchLayer;
use chip_tools::Tool;
use egui::Rect;

/// Maximum permitted horizontal shift (`px`) for stationary Project Browser hover controls.
pub const MAX_CONTROL_HOVER_SHIFT_PX: f32 = 0.5;
/// Geometric tolerance (`mm`) for converted imperial STEP bounds.
pub const INCH_STEP_BOUND_TOL_MM: f64 = 0.05;
/// Measurement tolerance (`mm`) for exact analytical parallel planar face gaps.
pub const PARALLEL_GAP_TOL_MM: f64 = 1e-4;
/// Measurement tolerance (`deg`) for exact analytical dihedral angles.
pub const DIHEDRAL_ANGLE_TOL_DEG: f64 = 1e-6;
/// Geometric tolerance (`mm`) for WCS-aligned tilted STEP part dimensions.
pub const TILTED_WCS_BOUND_TOL_MM: f64 = 0.08;

/// State carried on [`BddWorld`] for migrated GUI, CAD, Material, WCS, and Thread-Post scenarios.
#[derive(Default)]
pub struct GuiDomainMigState {
    // ── GUI Browser Hover & Controls (S1, S2) ─────────────────────────────────────────────────
    pub op_hover: Option<OpHoverCapture>,
    pub keepout_setup_hover: Option<KeepOutSetupHoverCapture>,

    // ── GUI Inline Rename & Context Menus (S3, S4) ────────────────────────────────────────────
    pub rename_capture: Option<InlineRenameCapture>,
    pub menu_capture: Option<ContextMenuCapture>,

    // ── GUI Session Guard, Missing Model Recovery, Viewport Measure (S5, S6, S7) ─────────────
    pub app: Option<ChipCutterApp>,
    pub app_ctx: Option<egui::Context>,
    pub session_guard: Option<SessionGuardCapture>,
    pub missing_model: Option<MissingModelCapture>,
    pub vp_measure: Option<ViewportMeasureCapture>,

    // ── CAD Imperial STEP & Planar Face Measurement (S8, S9, S10) ────────────────────────────
    pub inch_step_text: Option<String>,
    pub inch_expected_mm: [f64; 3],
    pub parallel_gap_expected_mm: f64,
    pub parallel_faces: Option<(FaceId, FaceId)>,
    pub parallel_result: Option<MeasurementResult>,
    pub angled_expected_deg: f64,
    pub angled_faces: Option<(FaceId, FaceId)>,
    pub angled_result: Option<MeasurementResult>,

    // ── Workpiece Material Presets (S11, S12) ─────────────────────────────────────────────────
    pub starter_tool: Option<Tool>,
    pub material_matches: Vec<(String, String, Option<String>)>,
    pub project_material_capture: Option<ProjectMaterialCapture>,

    // ── Tilted WCS & Pure-2D Fixed-Box Stock (S13, S14) ──────────────────────────────────────
    pub tilted_expected_dims_mm: [f64; 3],
    pub tilted_allowances_mm: [f64; 3],
    pub tilted_setup: Option<Setup>,
    pub tilted_resolved: Option<ResolvedSetup>,
    pub pure2d_stock_dims_mm: [f64; 3],
    pub pure2d_initial_xy: DVec2,
    pub pure2d_moved_xy: DVec2,
    pub pure2d_setup: Option<Setup>,
    pub pure2d_sketch: Option<SketchLayer>,
    pub pure2d_first_resolved: Option<ResolvedSetup>,
    pub pure2d_first_hole_wcs: Option<DVec3>,
    pub pure2d_second_resolved: Option<ResolvedSetup>,
    pub pure2d_second_hole_wcs: Option<DVec3>,

    // ── Helical Thread-Milling Post-Processing (S15) ─────────────────────────────────────────
    pub thread_tool: Option<Tool>,
    pub thread_pitch_mm: f64,
    pub thread_revs: usize,
    pub thread_posted_split: Vec<(String, PostProfile, Vec<PostOutputFile>)>,
    pub thread_posted_native: Option<(String, PostProfile, Vec<PostOutputFile>)>,
}

#[derive(Debug, Clone)]
pub struct OpHoverCapture {
    pub op_id: String,
    pub op_name: String,
    pub unhovered_eye: Rect,
    pub unhovered_chk: Rect,
    pub hovered_trash: Rect,
    pub hovered_dup: Rect,
    pub hovered_eye: Rect,
    pub hovered_chk: Rect,
    pub count_after_first_click: usize,
    pub hidden_after_first_click: bool,
    pub count_after_second_click: usize,
    pub hidden_after_second_click: bool,
}

#[derive(Debug, Clone)]
pub struct KeepOutSetupHoverCapture {
    pub avoid_name: String,
    pub setup1_name: String,
    pub setup2_name: String,
    pub unhovered_avoid_chk: Rect,
    pub hovered_avoid_trash: Rect,
    pub hovered_avoid_dup: Rect,
    pub hovered_avoid_chk: Rect,
    pub avoid_count_after_click: usize,
    pub avoid_suppressed_after_click: bool,
    pub s1_top_view: Rect,
    pub s1_generate: Rect,
    pub s2_trash: Rect,
    pub s2_top_view: Rect,
    pub s2_generate: Rect,
}

#[derive(Debug, Clone)]
pub struct InlineRenameCapture {
    pub original_name: String,
    pub cancelled_name: String,
    pub committed_name: String,
    pub name_after_escape: String,
    pub name_after_enter: String,
    pub undo_label: Option<String>,
    pub name_after_undo: String,
}

#[derive(Debug, Clone)]
pub struct ContextMenuCapture {
    pub project_name: String,
    pub avoid_id: String,
    pub avoid_name: String,
    pub setup_name: String,
    pub fixture_name: String,
    pub sketch_name: String,
    pub entity_name: String,
    pub op_name: String,
    pub linked_after_apply: bool,
    pub dirty_after_apply: bool,
    pub suppressed_after_ctx: bool,
    pub dirty_after_suppress: bool,
    pub suppress_undo_label: Option<String>,
    pub suppressed_after_undo: bool,
    pub setups_after_dup: usize,
    pub dup_setup_undo_label: Option<String>,
    pub setups_after_undo: usize,
    pub dirty_after_tool_sync: bool,
    pub tool_sync_undo_label: Option<String>,
    pub fixtures_after_dup: usize,
    pub dirty_after_fixture_dup: bool,
    pub dup_fixture_undo_label: Option<String>,
    pub fixtures_after_undo: usize,
    pub op_hidden_after_collapse: bool,
    pub entity_visible_after_expand: bool,
}

#[derive(Debug, Clone)]
pub struct SessionGuardCapture {
    pub clean_initially_dirty: bool,
    pub clean_initially_intercept: bool,
    pub dirty_after_edit: bool,
    pub intercept_after_edit: bool,
    pub modal_open_after_close_req: bool,
    pub dirty_after_save: bool,
    pub intercept_after_save: bool,
    pub intercept_after_second_edit: bool,
    pub intercept_after_discard_confirm: bool,
}

#[derive(Debug, Clone)]
pub struct MissingModelCapture {
    pub temp_dir: PathBuf,
    pub toml_path: PathBuf,
    pub recovered_step_path: PathBuf,
    pub recovered_filename: String,
    pub model_none_initially: bool,
    pub primary_entry_retained_initially: bool,
    pub recovered_source_name: Option<String>,
    pub updated_entry_path: Option<String>,
    pub op_rebound_cleanly: bool,
    pub op_status_after_rebind: Option<OperationStatus>,
}

#[derive(Debug, Clone)]
pub struct ViewportMeasureCapture {
    pub top_z_mm: f64,
    pub depth_mm: f64,
    pub floor_z_mm: f64,
    pub initial_focus_matches_op: bool,
    pub mode_after_palette: ViewportPickMode,
    pub banner_contains_measure: bool,
    pub single_pick_is_single_entity: bool,
    pub single_pick_anchor2_none: bool,
    pub pair_result: Option<MeasurementResult>,
    pub suggested_bottom_z: Option<f64>,
    pub op_bottom_ref_after_apply: HeightReference,
    pub op_bottom_offset_after_apply: f64,
    pub op_bottom_ref_after_undo: HeightReference,
    pub third_click_restarts_single: bool,
    pub clear_resets_state: bool,
    pub mode_after_escape: ViewportPickMode,
    pub mode_after_first_m: ViewportPickMode,
    pub mode_after_second_m: ViewportPickMode,
}

#[derive(Debug, Clone)]
pub struct ProjectMaterialCapture {
    pub effective_initial_material_id: String,
    pub op0_initial_preset: Option<String>,
    pub op1_initial_preset: Option<String>,
    pub manual_rpm_override: f64,
    pub op0_preset_after_apply: Option<String>,
    pub op0_rpm_after_apply: Option<f64>,
    pub op0_preset_after_undo: Option<String>,
    pub doc_unmatched_before: (usize, usize),
    pub doc_updated_count: usize,
    pub doc_op0_preset_after: Option<String>,
    pub doc_op0_rpm_after: Option<f64>,
    pub doc_op0_feed_after: Option<f64>,
    pub doc_op0_status_after: OperationStatus,
    pub doc_op1_status_after: OperationStatus,
    pub doc_unmatched_after: (usize, usize),
    pub expected_doc_rpm: f64,
    pub expected_doc_feed: f64,
}
