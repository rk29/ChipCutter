//! BDD steps for GUI controls/menus, session guards & viewport measurement, imperial STEP &
//! planar face measurement, workpiece material preset matching, tilted CAD WCS alignment &
//! pure-2D fixed-box stock stability, and helical thread-milling post-processing.

use std::{collections::HashSet, path::PathBuf, time::Duration};

use chip_cad::{
    CadDocument, CadKernel, FaceId, MeasureSnapTarget, MeasurementResult, MonstertruckKernel,
    StepUnitKind, SurfaceKind,
};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixedBoxXyAlign, FixedBoxZAlign, FixtureBody, GeometrySelectionItem,
    HeightReference, Operation, OperationKind, OperationStatus, ResolvedSetup, Setup,
    SharedAvoidRegion, StockConfig, WcsAxisRef, WcsOrientationMode, WcsOriginMode, WorkOffsetSlot,
    resolve_sketch_world_frame,
};
use chip_cl::GeneratedToolpath;
use chip_gui::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus, OperationTab, SetupTab, ViewportPickMode,
        browser::{CamBrowserCtx, show_cam_browser},
        command_palette::CommandId,
    },
};
use chip_math::{Aabb3, DEFAULT_TESS_CHORD_TOL_MM, DVec2, DVec3, MM_PER_INCH, ParamLength};
use chip_post::{PostOutputFile, PostProfile, resolve_post_profile};
use chip_project::{
    ModelEntry, ProjectDocument, ToolpathCache, UndoHistory, compute_sha256_hex,
    create_private_temp_extract_dir,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    ACETAL_DELRIN_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, CutterGeometry,
    HARDWOOD_PLYWOOD_ID, MILD_STEEL_1018_ID, Tool, default_starter_tool_library,
};
use egui::{Pos2, Rect};
use monstertruck_io::step::save::{CompleteStepDisplay, StepHeaderDescriptor, StepModels};
use monstertruck_modeling::{
    Face, Point3, Rad, Shell, Solid, Vector3, Wire,
    builder::{self, SweepAngle},
};

use crate::{
    driver::{DriverGenerateRequest, DriverPostRequest},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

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
    pub thread_tp_int: Option<GeneratedToolpath>,
    pub thread_tp_ext: Option<GeneratedToolpath>,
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

/// Registers all migrated GUI, CAD, Material, WCS, and Thread-Post steps on `reg`.
pub fn register(reg: &mut StepRegistry) {
    // ── behavior/gui/browser_controls_and_menus.feature ──────────────────────────────────────
    reg.given(
        "an open project containing a hidden operation in the Project Browser",
        given_project_with_hidden_op_in_browser,
    );
    reg.when(
        "I move the pointer directly over the hidden operation's visibility control and click to toggle visibility",
        when_hover_and_click_hidden_op_visibility,
    );
    reg.then(
        "the operation's visibility and suppression controls remain stationary on hover with Delete and Duplicate positioned strictly to the left",
        then_op_hover_controls_stationary_and_ordered,
    );
    reg.then(
        "clicking the visibility slot toggles the operation's visibility without deleting or duplicating it",
        then_clicking_op_visibility_toggles_safely,
    );

    reg.given(
        "an open project containing a keep-out region and setups in the Project Browser",
        given_project_with_keepout_and_setups_in_browser,
    );
    reg.when(
        "I hover over the keep-out region's suppression control and compare single-setup versus multi-setup hover actions",
        when_hover_keepout_and_compare_setup_hover_actions,
    );
    reg.then(
        "the keep-out suppression control stays stationary on hover with Delete leftmost and toggles suppression without deleting the keep-out region",
        then_keepout_hover_stationary_and_toggles,
    );
    reg.then(
        "adding a second setup keeps the setup action controls stationary while placing the Delete control leftmost",
        then_setup_hover_controls_stationary_with_trash_leftmost,
    );

    reg.given(
        "an open project containing a named operation in the Project Browser",
        given_project_with_named_op_for_rename,
    );
    reg.when(
        "I start inline renaming on the operation, cancel with Escape, and then commit a new name with Enter and invoke Undo",
        when_inline_rename_escape_enter_undo,
    );
    reg.then(
        "canceling inline rename preserves the original operation name, committing with Enter applies the new name, and Undo restores the original name",
        then_verify_inline_rename_lifecycle,
    );

    reg.given(
        "an open project in the Project Browser with a keep-out region, embedded tool, setup, fixture, sketch, and up-to-date operation",
        given_rich_project_for_context_menus,
    );
    reg.when(
        "I run the Project Browser context menu actions for keep-out regions, setups, fixtures, tools, and tree expansion",
        when_run_browser_context_menu_actions,
    );
    reg.then(
        "each context menu action updates the project, marks affected operations as out of date, collapses and expands tree children, and reverts cleanly on Undo",
        then_verify_browser_context_menu_actions,
    );

    // ── behavior/gui/project_session_and_measurement.feature ─────────────────────────────────
    reg.given(
        "an open clean project in the desktop application",
        given_open_clean_project_in_app,
    );
    reg.when(
        "I edit the project, request to close, save the project to disk, and make another edit followed by confirming discard",
        when_exercise_unsaved_changes_guard_lifecycle,
    );
    reg.then(
        "unsaved edits trigger the close confirmation prompt, saving clears the unsaved prompt, and confirming discard allows closing without prompting",
        then_verify_unsaved_changes_guard_lifecycle,
    );

    reg.given(
        "a saved project on disk whose referenced STEP model file is missing",
        given_saved_project_with_missing_step,
    );
    reg.when(
        "I open the project and load a replacement STEP model to recover the missing part",
        when_open_missing_model_and_recover_with_replacement,
    );
    reg.then(
        "the application initially retains the missing part entry for recovery and rebinds the replacement STEP model with its updated path",
        then_verify_missing_model_recovery_and_rebind,
    );

    reg.given(
        "an open project with a focused operation in the desktop application",
        given_open_project_with_focused_op_in_app,
    );
    reg.when(
        "I activate the viewport measurement tool, pick two parallel planar faces at generated heights, apply the measured depth to the operation's bottom height, and invoke Undo",
        when_measure_two_faces_apply_bottom_z_and_undo,
    );
    reg.then(
        "the measurement tool reports the exact parallel gap and suggested bottom height, applies the depth to the operation's bottom height, and restores the prior height reference on Undo",
        then_verify_viewport_measure_and_apply_bottom_z,
    );
    reg.then(
        "pressing Escape or toggling the measurement shortcut cleanly enters and exits measurement mode",
        then_verify_measure_mode_shortcuts,
    );

    // ── behavior/cad/step_units_and_face_measurement.feature ─────────────────────────────────
    reg.given(
        "an imperial inch STEP model with generated part dimensions",
        given_imperial_inch_step_model,
    );
    reg.when(
        "I import the imperial STEP model",
        when_import_imperial_step_model,
    );
    reg.then(
        "the imported model is recognized as inch units and its converted millimeter bounds match the generated dimensions within geometric tolerance",
        then_verify_imperial_inch_bounds,
    );

    reg.given(
        "an imported STEP model containing parallel planar faces separated by a generated gap",
        given_step_with_parallel_planar_faces,
    );
    reg.when(
        "I measure the pair of parallel planar faces with the measurement tool",
        when_measure_parallel_planar_faces,
    );
    reg.then(
        "the reported parallel gap matches the generated face separation within measurement tolerance",
        then_verify_parallel_planar_gap,
    );

    reg.given(
        "two planar faces meeting at a generated acute angle",
        given_two_angled_planar_faces,
    );
    reg.when(
        "I measure the pair of angled planar faces with the measurement tool",
        when_measure_angled_planar_faces,
    );
    reg.then(
        "the reported dihedral angle and supplementary angle match the generated angle within measurement tolerance",
        then_verify_angled_planar_dihedral,
    );

    // ── behavior/cam/workpiece_material_presets.feature ──────────────────────────────────────
    reg.given(
        "a cutting tool from the starter tool library with presets across multiple material families",
        given_starter_library_tool_with_presets,
    );
    reg.when(
        "I match cutting presets for exact built-in materials and for a related alloy without an exact preset",
        when_match_presets_for_exact_and_fallback_materials,
    );
    reg.then(
        "each exact material selects its matching cutting preset and the related alloy falls back cleanly to a preset in the same material family",
        then_verify_material_preset_matching_and_fallback,
    );

    reg.given(
        "a project configured for an ATC-capable machine with a selected workpiece material",
        given_atc_project_with_workpiece_material,
    );
    reg.when(
        "I add new operations, apply a manual spindle override, switch the project workpiece material, apply matching presets to existing operations, and invoke Undo",
        when_exercise_project_workpiece_material_automatch_and_undo,
    );
    reg.then(
        "newly added operations auto-match the active workpiece material preset, applying matching presets updates unmatched operations while preserving manual overrides and leaving already-matched operations up to date, and Undo restores the prior presets",
        then_verify_project_workpiece_material_automatch_and_undo,
    );

    // ── behavior/setups/wcs_alignment_and_pure2d_stock.feature ───────────────────────────────
    reg.given(
        "a tilted 3D STEP model with generated part dimensions and a relative box stock with generated allowances",
        given_tilted_step_and_relative_stock,
    );
    reg.when(
        "I align the setup work coordinate system to the model's primary planar face and longest linear edge with origin at stock top center",
        when_align_wcs_to_tilted_face_and_edge,
    );
    reg.then(
        "the resolved work coordinate system is orthonormal and right-handed and recovers the exact part dimensions and stock allowances",
        then_verify_tilted_wcs_alignment,
    );

    reg.given(
        "a pure-2D project with a fixed-box raw stock and a sketch containing a circle at generated coordinates",
        given_pure2d_fixed_box_and_sketch,
    );
    reg.when(
        "I move the circle to new generated sketch coordinates and re-resolve the setup",
        when_move_pure2d_sketch_circle_and_resolve,
    );
    reg.then(
        "the raw stock bounds and work coordinate system origin remain completely stationary while the sketch coordinates map one-to-one into the work coordinate system",
        then_verify_pure2d_stock_stationary,
    );

    // ── behavior/post/thread_mill_posting.feature ────────────────────────────────────────────
    reg.given(
        "a setup containing generated internal and external helical thread milling operations with a generated thread pitch",
        given_internal_and_external_thread_mill_ops,
    );
    reg.when(
        "I post the helical thread milling setup with both arc-splitting and native-helical post-processors",
        when_post_thread_mill_with_split_and_native_profiles,
    );
    reg.then(
        "every posted output emits synchronized helical arc moves in both cutting directions within line-length limits and splits arcs cleanly when required by the post-processor",
        then_verify_thread_mill_helical_posting,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Headless Project Browser Harness & Helpers
// ════════════════════════════════════════════════════════════════════════════════════════════════

struct HeadlessBrowser {
    ctx: egui::Context,
    time: f64,
    project: ProjectDocument,
    global_tools: chip_tools::ToolLibrary,
    history: UndoHistory,
    cache: ToolpathCache,
    active_setup_idx: usize,
    focus: InspectorFocus,
    setup_tab: SetupTab,
    op_tab: OperationTab,
    pick_mode: ViewportPickMode,
    hidden: HashSet<String>,
    editing_avoid: Option<String>,
    sel_ent: Option<usize>,
    sel_fix: Option<usize>,
}

impl HeadlessBrowser {
    fn new(project: ProjectDocument) -> Self {
        Self {
            ctx: egui::Context::default(),
            time: 1.0,
            project,
            global_tools: default_starter_tool_library(),
            history: UndoHistory::new(64),
            cache: ToolpathCache::new(16),
            active_setup_idx: 0,
            focus: InspectorFocus::Setup { setup_idx: 0 },
            setup_tab: SetupTab::Wcs,
            op_tab: OperationTab::Geometry,
            pick_mode: ViewportPickMode::InspectEntity,
            hidden: HashSet::new(),
            editing_avoid: None,
            sel_ent: None,
            sel_fix: None,
        }
    }

    fn step(&mut self, events: Vec<egui::Event>) -> Vec<egui::epaint::ClippedShape> {
        self.time += 0.05;
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(360.0, 1100.0))),
                time: Some(self.time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_cam_browser(
                        ui,
                        CamBrowserCtx {
                            project: &mut self.project,
                            global_tools: &self.global_tools,
                            active_machine: None,
                            resolved_active_setup: None,
                            history: &mut self.history,
                            toolpath_cache: &self.cache,
                            cad_doc: None,
                            cad_revision: 0,
                            active_setup_idx: &mut self.active_setup_idx,
                            focus: &mut self.focus,
                            setup_tab: &mut self.setup_tab,
                            op_tab: &mut self.op_tab,
                            pick_mode: &mut self.pick_mode,
                            hidden_operation_ids: &mut self.hidden,
                            editing_shared_avoid_id: &mut self.editing_avoid,
                            selected_sketch_entity_idx: &mut self.sel_ent,
                            selected_fixture_idx: &mut self.sel_fix,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    }
}

fn find_text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text() == needle => Some(t.visual_bounding_rect()),
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

fn find_text_rect_containing(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
    fn visit(shape: &egui::Shape, needle: &str) -> Option<Rect> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.visual_bounding_rect())
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, needle)),
            _ => None,
        }
    }
    shapes.iter().find_map(|cs| visit(&cs.shape, needle))
}

fn trailing_widget_clusters(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
) -> Vec<Rect> {
    fn collect(shape: &egui::Shape, row_y: f32, min_x: f32, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Vec(v) => {
                for s in v {
                    collect(s, row_y, min_x, out);
                }
            }
            egui::Shape::Noop => {}
            other => {
                let r = other.visual_bounding_rect();
                if r.is_positive()
                    && r.width() <= 26.0
                    && r.height() <= 24.0
                    && r.left() > min_x
                    && (r.center().y - row_y).abs() <= 11.0
                {
                    out.push(r);
                }
            }
        }
    }

    let mut rects = Vec::new();
    for cs in shapes {
        collect(&cs.shape, row_y, min_x, &mut rects);
    }
    rects.sort_by(|a, b| a.left().total_cmp(&b.left()));

    let mut clusters: Vec<Rect> = Vec::new();
    for r in rects {
        if let Some(last) = clusters.last_mut()
            && r.left() <= last.right() + 1.5
        {
            *last = last.union(r);
        } else {
            clusters.push(r);
        }
    }
    clusters
}

fn click_btn(pos: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn key_press(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

struct BrowserProjectSpec<'a> {
    project_name: &'a str,
    sketch_name: &'a str,
    entity_name: &'a str,
    avoid_id: &'a str,
    avoid_name: &'a str,
    setup_name: &'a str,
    fixture_name: &'a str,
    op_id: &'a str,
    op_name: &'a str,
}

fn build_browser_project(spec: &BrowserProjectSpec<'_>) -> Result<ProjectDocument, StepError> {
    let mut project = ProjectDocument::new(spec.project_name);
    let lib = default_starter_tool_library();
    let t1 = lib
        .tools
        .first()
        .ok_or_else(|| StepError::Execution("starter tool library is empty".to_string()))?;
    project.ensure_tool_embedded(t1);

    let mut sk = SketchLayer::new("sk_1", spec.sketch_name, "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_1".to_string(),
        name: spec.entity_name.to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(20.0),
        ),
    });
    project.sketches.push(sk);

    project
        .avoid_regions
        .push(SharedAvoidRegion::new(spec.avoid_id, spec.avoid_name));

    let setup = project
        .setups
        .first_mut()
        .ok_or_else(|| StepError::Execution("project missing default setup".to_string()))?;
    setup.name = spec.setup_name.to_string();
    setup
        .fixtures
        .push(FixtureBody::default_vise("fix_1", spec.fixture_name));

    let mut op = Operation::new(spec.op_id, spec.op_name, OperationKind::Pocket2D);
    op.tool_id = Some(t1.id.clone());
    op.runtime_status = OperationStatus::Clean;
    setup.operations.push(op);

    Ok(project)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S1 & S2: Project Browser Hover Controls Safety
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Verifies hidden operation EyeOff and Checkbox stay stationary on hover with Trash and
/// Duplicate strictly to the left.
pub fn verify_operation_hover_controls(cap: &OpHoverCapture) -> Result<(), StepError> {
    let chk_shift = (cap.hovered_chk.center().x - cap.unhovered_chk.center().x).abs();
    if chk_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "operation suppression checkbox shifted by {chk_shift:.2} px on hover (limit {MAX_CONTROL_HOVER_SHIFT_PX} px)"
        )));
    }
    let eye_shift = (cap.hovered_eye.center().x - cap.unhovered_eye.center().x).abs();
    if eye_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "hidden operation visibility icon shifted by {eye_shift:.2} px on hover (limit {MAX_CONTROL_HOVER_SHIFT_PX} px)"
        )));
    }
    if !(cap.hovered_trash.right() < cap.hovered_dup.left()
        && cap.hovered_dup.right() < cap.unhovered_eye.left())
    {
        return Err(StepError::Assertion(format!(
            "Trash and Duplicate must sit strictly left of visibility control: trash={:?}, dup={:?}, eye={:?}",
            cap.hovered_trash, cap.hovered_dup, cap.unhovered_eye
        )));
    }
    Ok(())
}

/// Verifies keep-out checkbox and setup hover controls stay stationary with Trash leftmost.
pub fn verify_keepout_and_setup_hover_controls(
    cap: &KeepOutSetupHoverCapture,
) -> Result<(), StepError> {
    let chk_shift = (cap.hovered_avoid_chk.center().x - cap.unhovered_avoid_chk.center().x).abs();
    if chk_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "keep-out checkbox shifted by {chk_shift:.2} px on hover"
        )));
    }
    if !(cap.hovered_avoid_trash.right() < cap.hovered_avoid_dup.left()
        && cap.hovered_avoid_dup.right() < cap.unhovered_avoid_chk.left())
    {
        return Err(StepError::Assertion(format!(
            "keep-out Trash and Duplicate must sit strictly left of Checkbox: trash={:?}, dup={:?}, chk={:?}",
            cap.hovered_avoid_trash, cap.hovered_avoid_dup, cap.unhovered_avoid_chk
        )));
    }
    let gen_shift = (cap.s2_generate.center().x - cap.s1_generate.center().x).abs();
    if gen_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "setup Generate button shifted by {gen_shift:.2} px when a second setup was added"
        )));
    }
    let top_shift = (cap.s2_top_view.center().x - cap.s1_top_view.center().x).abs();
    if top_shift >= MAX_CONTROL_HOVER_SHIFT_PX {
        return Err(StepError::Assertion(format!(
            "setup TopView button shifted by {top_shift:.2} px when a second setup was added"
        )));
    }
    if cap.s2_trash.right() >= cap.s2_top_view.left() {
        return Err(StepError::Assertion(format!(
            "setup Trash must sit strictly left of TopView: trash={:?}, top_view={:?}",
            cap.s2_trash, cap.s2_top_view
        )));
    }
    Ok(())
}

fn given_project_with_hidden_op_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_hidden_op_in_browser")?;
    let suffix = world.rng.u32_range("hidden_op_suffix", 10, 99);
    let op_id = format!("op_{suffix}");
    let op_name = format!("Adaptive Rough {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Pocket {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &format!("Clamps {suffix}"),
        setup_name: &format!("Setup 1 - Top {suffix}"),
        fixture_name: &format!("Vise {suffix}"),
        op_id: &op_id,
        op_name: &op_name,
    })?;
    world.project = Some(project);
    world.gui_domain_mig.op_hover = Some(OpHoverCapture {
        op_id,
        op_name,
        unhovered_eye: Rect::NOTHING,
        unhovered_chk: Rect::NOTHING,
        hovered_trash: Rect::NOTHING,
        hovered_dup: Rect::NOTHING,
        hovered_eye: Rect::NOTHING,
        hovered_chk: Rect::NOTHING,
        count_after_first_click: 0,
        hidden_after_first_click: true,
        count_after_second_click: 0,
        hidden_after_second_click: false,
    });
    Ok(())
}

fn when_hover_and_click_hidden_op_visibility(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_domain_mig
        .op_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing op_hover state".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    h.hidden.insert(cap.op_id.clone());

    let shapes_unhovered = h.step(Vec::new());
    let op_row_text = format!("1. {}", cap.op_name);
    let op_label = find_text_rect(&shapes_unhovered, &op_row_text)
        .ok_or_else(|| StepError::Execution(format!("op label '{op_row_text}' not found")))?;
    let badge_rect = find_text_rect(&shapes_unhovered, "T1")
        .ok_or_else(|| StepError::Execution("tool badge 'T1' not found".to_string()))?;
    let row_y = op_label.center().y;

    let unhovered_right =
        trailing_widget_clusters(&shapes_unhovered, row_y, badge_rect.right() + 4.0);
    if unhovered_right.len() != 2 {
        return Err(StepError::Assertion(format!(
            "unhovered hidden operation right of badge should have 2 controls [EyeOff, Checkbox]; got {unhovered_right:?}"
        )));
    }
    cap.unhovered_eye = unhovered_right[0];
    cap.unhovered_chk = unhovered_right[1];

    let eye_pos = cap.unhovered_eye.center();
    let shapes_hovered = h.step(vec![egui::Event::PointerMoved(eye_pos)]);
    let hovered_all = trailing_widget_clusters(&shapes_hovered, row_y, op_label.right());
    if hovered_all.len() != 5 {
        return Err(StepError::Assertion(format!(
            "hovered operation trailing controls should have 5 clusters [Status, Trash, Duplicate, EyeOff, Checkbox]; got {hovered_all:?}"
        )));
    }
    cap.hovered_trash = hovered_all[1];
    cap.hovered_dup = hovered_all[2];
    cap.hovered_eye = hovered_all[3];
    cap.hovered_chk = hovered_all[4];

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    cap.count_after_first_click = h.project.setups.first().map_or(0, |s| s.operations.len());
    cap.hidden_after_first_click = h.hidden.contains(&cap.op_id);

    let _ = h.step(click_btn(eye_pos, egui::PointerButton::Primary));
    cap.count_after_second_click = h.project.setups.first().map_or(0, |s| s.operations.len());
    cap.hidden_after_second_click = h.hidden.contains(&cap.op_id);
    Ok(())
}

fn then_op_hover_controls_stationary_and_ordered(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover capture".to_string()))?;
    verify_operation_hover_controls(cap)
}

fn then_clicking_op_visibility_toggles_safely(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .op_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing op_hover capture".to_string()))?;
    if cap.count_after_first_click != 1 || cap.hidden_after_first_click {
        return Err(StepError::Assertion(format!(
            "first click on EyeOff must un-hide op without deleting/duplicating: count={}, hidden={}",
            cap.count_after_first_click, cap.hidden_after_first_click
        )));
    }
    if cap.count_after_second_click != 1 || !cap.hidden_after_second_click {
        return Err(StepError::Assertion(format!(
            "second click on visibility slot must re-hide op cleanly: count={}, hidden={}",
            cap.count_after_second_click, cap.hidden_after_second_click
        )));
    }
    Ok(())
}

fn given_project_with_keepout_and_setups_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_keepout_and_setups_in_browser")?;
    let suffix = world.rng.u32_range("keepout_hover_suffix", 10, 99);
    let avoid_name = format!("Clamp Zone {suffix}");
    let setup1_name = format!("Setup 1 - Top {suffix}");
    let setup2_name = format!("Setup 2 - Flip {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Hover Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Feature {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &avoid_name,
        setup_name: &setup1_name,
        fixture_name: &format!("Vise {suffix}"),
        op_id: &format!("op_{suffix}"),
        op_name: &format!("Rough {suffix}"),
    })?;
    world.project = Some(project);
    world.gui_domain_mig.keepout_setup_hover = Some(KeepOutSetupHoverCapture {
        avoid_name,
        setup1_name,
        setup2_name,
        unhovered_avoid_chk: Rect::NOTHING,
        hovered_avoid_trash: Rect::NOTHING,
        hovered_avoid_dup: Rect::NOTHING,
        hovered_avoid_chk: Rect::NOTHING,
        avoid_count_after_click: 0,
        avoid_suppressed_after_click: false,
        s1_top_view: Rect::NOTHING,
        s1_generate: Rect::NOTHING,
        s2_trash: Rect::NOTHING,
        s2_top_view: Rect::NOTHING,
        s2_generate: Rect::NOTHING,
    });
    Ok(())
}

fn when_hover_keepout_and_compare_setup_hover_actions(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_domain_mig
        .keepout_setup_hover
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover state".to_string()))?;

    let mut h = HeadlessBrowser::new(project.clone());
    let shapes_unhovered = h.step(Vec::new());
    let avoid_label = find_text_rect(&shapes_unhovered, &cap.avoid_name).ok_or_else(|| {
        StepError::Execution(format!("keep-out label '{}' not found", cap.avoid_name))
    })?;
    let usage_pill = find_text_rect(&shapes_unhovered, "used by 0 ops")
        .ok_or_else(|| StepError::Execution("keep-out usage pill not found".to_string()))?;
    let avoid_y = avoid_label.center().y;
    let unhovered_chk =
        trailing_widget_clusters(&shapes_unhovered, avoid_y, usage_pill.right() + 4.0);
    if unhovered_chk.len() != 1 {
        return Err(StepError::Assertion(format!(
            "unhovered keep-out row right of usage pill should have 1 checkbox; got {unhovered_chk:?}"
        )));
    }
    cap.unhovered_avoid_chk = unhovered_chk[0];

    let chk_pos = cap.unhovered_avoid_chk.center();
    let shapes_hovered = h.step(vec![egui::Event::PointerMoved(chk_pos)]);
    let hovered_avoid = trailing_widget_clusters(&shapes_hovered, avoid_y, avoid_label.right());
    if hovered_avoid.len() != 3 {
        return Err(StepError::Assertion(format!(
            "hovered keep-out row should have 3 clusters [Trash, Duplicate, Checkbox]; got {hovered_avoid:?}"
        )));
    }
    cap.hovered_avoid_trash = hovered_avoid[0];
    cap.hovered_avoid_dup = hovered_avoid[1];
    cap.hovered_avoid_chk = hovered_avoid[2];

    let _ = h.step(click_btn(chk_pos, egui::PointerButton::Primary));
    cap.avoid_count_after_click = h.project.avoid_regions.len();
    cap.avoid_suppressed_after_click = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);

    // Single-setup hover actions
    let shapes_s1_base = h.step(vec![egui::Event::PointerMoved(Pos2::new(5.0, 5.0))]);
    let setup_label = find_text_rect(&shapes_s1_base, &cap.setup1_name).ok_or_else(|| {
        StepError::Execution(format!("setup label '{}' not found", cap.setup1_name))
    })?;
    let shapes_s1_hov = h.step(vec![egui::Event::PointerMoved(setup_label.center())]);
    let s1_btns =
        trailing_widget_clusters(&shapes_s1_hov, setup_label.center().y, setup_label.right());
    if s1_btns.len() != 2 {
        return Err(StepError::Assertion(format!(
            "single-setup hover should show 2 buttons [TopView, Generate]; got {s1_btns:?}"
        )));
    }
    cap.s1_top_view = s1_btns[0];
    cap.s1_generate = s1_btns[1];

    // Multi-setup hover actions
    project
        .setups
        .push(Setup::new("setup_2", &cap.setup2_name, WorkOffsetSlot::G55));
    let mut h2 = HeadlessBrowser::new(project);
    let shapes_s2_base = h2.step(Vec::new());
    let setup_label2 = find_text_rect(&shapes_s2_base, &cap.setup1_name).ok_or_else(|| {
        StepError::Execution(format!("setup label '{}' not found in h2", cap.setup1_name))
    })?;
    let shapes_s2_hov = h2.step(vec![egui::Event::PointerMoved(setup_label2.center())]);
    let s2_btns = trailing_widget_clusters(
        &shapes_s2_hov,
        setup_label2.center().y,
        setup_label2.right(),
    );
    if s2_btns.len() != 3 {
        return Err(StepError::Assertion(format!(
            "multi-setup hover should show 3 buttons [Trash, TopView, Generate]; got {s2_btns:?}"
        )));
    }
    cap.s2_trash = s2_btns[0];
    cap.s2_top_view = s2_btns[1];
    cap.s2_generate = s2_btns[2];
    Ok(())
}

fn then_keepout_hover_stationary_and_toggles(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover capture".to_string()))?;
    verify_keepout_and_setup_hover_controls(cap)?;
    if cap.avoid_count_after_click != 1 || !cap.avoid_suppressed_after_click {
        return Err(StepError::Assertion(format!(
            "clicking keep-out checkbox must suppress without deleting: count={}, suppressed={}",
            cap.avoid_count_after_click, cap.avoid_suppressed_after_click
        )));
    }
    Ok(())
}

fn then_setup_hover_controls_stationary_with_trash_leftmost(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .keepout_setup_hover
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing keepout_setup_hover capture".to_string()))?;
    verify_keepout_and_setup_hover_controls(cap)
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S3 & S4: Project Browser Inline Rename & Context Menus
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_project_with_named_op_for_rename(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_project_with_named_op_for_rename")?;
    let suffix = world.rng.u32_range("rename_suffix", 10, 99);
    let original_name = format!("Adaptive Pass {suffix}");
    let cancelled_name = format!("Cancelled {suffix}");
    let committed_name = format!("Pocket Finish {suffix}");
    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &format!("Rename Job {suffix}"),
        sketch_name: &format!("Sketch {suffix}"),
        entity_name: &format!("Contour {suffix}"),
        avoid_id: &format!("avoid_{suffix}"),
        avoid_name: &format!("Clamps {suffix}"),
        setup_name: &format!("Setup 1 - {suffix}"),
        fixture_name: &format!("Vise {suffix}"),
        op_id: "op_1",
        op_name: &original_name,
    })?;
    world.project = Some(project);
    world.gui_domain_mig.rename_capture = Some(InlineRenameCapture {
        original_name,
        cancelled_name,
        committed_name,
        name_after_escape: String::new(),
        name_after_enter: String::new(),
        undo_label: None,
        name_after_undo: String::new(),
    });
    Ok(())
}

fn when_inline_rename_escape_enter_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_domain_mig
        .rename_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    let shapes = h.step(Vec::new());
    let op_row = format!("1. {}", cap.original_name);
    let op_pos = find_text_rect(&shapes, &op_row)
        .ok_or_else(|| StepError::Execution(format!("operation row '{op_row}' not found")))?
        .center();
    let _ = h.step(click_btn(op_pos, egui::PointerButton::Primary));

    // Start F2 rename and cancel with Escape
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    let _ = h.step(vec![
        egui::Event::Text(cap.cancelled_name.clone()),
        key_press(egui::Key::Escape, egui::Modifiers::NONE),
    ]);
    cap.name_after_escape = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    // Start F2 rename, select all, type committed name, press Enter
    let _ = h.step(Vec::new());
    let _ = h.step(vec![key_press(egui::Key::F2, egui::Modifiers::NONE)]);
    let _ = h.step(Vec::new());
    let _ = h.step(vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(cap.committed_name.clone()),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ]);
    cap.name_after_enter = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());

    cap.undo_label = h.history.undo(&mut h.project);
    cap.name_after_undo = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map_or_else(String::new, |o| o.name.clone());
    Ok(())
}

fn then_verify_inline_rename_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .rename_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rename_capture".to_string()))?;
    if cap.name_after_escape != cap.original_name {
        return Err(StepError::Assertion(format!(
            "Escape must cancel inline rename without modifying name: expected '{}', got '{}'",
            cap.original_name, cap.name_after_escape
        )));
    }
    if cap.name_after_enter != cap.committed_name {
        return Err(StepError::Assertion(format!(
            "Enter must commit inline rename: expected '{}', got '{}'",
            cap.committed_name, cap.name_after_enter
        )));
    }
    if cap.undo_label.as_deref() != Some("Rename Operation")
        || cap.name_after_undo != cap.original_name
    {
        return Err(StepError::Assertion(format!(
            "Undo after inline rename must restore '{}': label={:?}, restored='{}'",
            cap.original_name, cap.undo_label, cap.name_after_undo
        )));
    }
    Ok(())
}

fn given_rich_project_for_context_menus(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_rich_project_for_context_menus")?;
    let suffix = world.rng.u32_range("ctx_menu_suffix", 10, 99);
    let project_name = format!("Manifold Job {suffix}");
    let sketch_name = format!("Mounting Sketch {suffix}");
    let entity_name = format!("Outer Profile {suffix}");
    let avoid_id = format!("avoid_{suffix}");
    let avoid_name = format!("Strap Clamps {suffix}");
    let setup_name = format!("Setup 1 - Top {suffix}");
    let fixture_name = format!("Shop Vise {suffix}");
    let op_name = format!("Adaptive Rough {suffix}");

    let project = build_browser_project(&BrowserProjectSpec {
        project_name: &project_name,
        sketch_name: &sketch_name,
        entity_name: &entity_name,
        avoid_id: &avoid_id,
        avoid_name: &avoid_name,
        setup_name: &setup_name,
        fixture_name: &fixture_name,
        op_id: "op_1",
        op_name: &op_name,
    })?;
    world.project = Some(project);
    world.gui_domain_mig.menu_capture = Some(ContextMenuCapture {
        project_name,
        avoid_id,
        avoid_name,
        setup_name,
        fixture_name,
        sketch_name,
        entity_name,
        op_name,
        linked_after_apply: false,
        dirty_after_apply: false,
        suppressed_after_ctx: false,
        dirty_after_suppress: false,
        suppress_undo_label: None,
        suppressed_after_undo: true,
        setups_after_dup: 0,
        dup_setup_undo_label: None,
        setups_after_undo: 0,
        dirty_after_tool_sync: false,
        tool_sync_undo_label: None,
        fixtures_after_dup: 0,
        dirty_after_fixture_dup: false,
        dup_fixture_undo_label: None,
        fixtures_after_undo: 0,
        op_hidden_after_collapse: false,
        entity_visible_after_expand: false,
    });
    Ok(())
}

fn click_context_item(
    h: &mut HeadlessBrowser,
    row_label: &str,
    row_contains: bool,
    menu_item: &str,
) -> Result<(), StepError> {
    let shapes = h.step(Vec::new());
    let row_rect = if row_contains {
        find_text_rect_containing(&shapes, row_label)
    } else {
        find_text_rect(&shapes, row_label)
    }
    .ok_or_else(|| StepError::Execution(format!("browser row '{row_label}' not found")))?;
    let _ = h.step(click_btn(row_rect.center(), egui::PointerButton::Secondary));
    let menu_shapes = h.step(Vec::new());
    let item_rect = find_text_rect(&menu_shapes, menu_item).ok_or_else(|| {
        StepError::Execution(format!("context menu item '{menu_item}' not found"))
    })?;
    let _ = h.step(click_btn(item_rect.center(), egui::PointerButton::Primary));
    Ok(())
}

fn when_run_browser_context_menu_actions(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::Execution("missing project".to_string()))?;
    let cap = world
        .gui_domain_mig
        .menu_capture
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;

    let mut h = HeadlessBrowser::new(project);
    let _ = h.step(Vec::new());

    // 1. Keep-Out -> Apply to Active Setup Ops
    click_context_item(&mut h, &cap.avoid_name, false, "Apply to Active Setup Ops")?;
    cap.linked_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.avoid.shared_region_ids.contains(&cap.avoid_id));
    cap.dirty_after_apply = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);

    // 2. Keep-Out -> Suppress + atomic Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(&mut h, &cap.avoid_name, false, "Suppress")?;
    cap.suppressed_after_ctx = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);
    cap.dirty_after_suppress = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.suppress_undo_label = h.history.undo(&mut h.project);
    cap.suppressed_after_undo = h
        .project
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);

    // 3. Setup -> Duplicate Setup + Undo
    click_context_item(&mut h, &cap.setup_name, false, "Duplicate Setup")?;
    cap.setups_after_dup = h.project.setups.len();
    cap.dup_setup_undo_label = h.history.undo(&mut h.project);
    cap.setups_after_undo = h.project.setups.len();

    // 4. Expand Project Tools -> Sync from Machine Library + Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    let shapes = h.step(Vec::new());
    let tools_rect = find_text_rect_containing(&shapes, "Project Tools (")
        .ok_or_else(|| StepError::Execution("Project Tools folder row not found".to_string()))?;
    let _ = h.step(click_btn(
        Pos2::new(tools_rect.left() - 26.5, tools_rect.center().y),
        egui::PointerButton::Primary,
    ));
    click_context_item(&mut h, "T1 -", true, "Sync from Machine Library")?;
    cap.dirty_after_tool_sync = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.tool_sync_undo_label = h.history.undo(&mut h.project);

    // 5. Fixture -> Duplicate + Undo
    if let Some(op) = h
        .project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op.runtime_status = OperationStatus::Clean;
    }
    click_context_item(&mut h, &cap.fixture_name, false, "Duplicate")?;
    cap.fixtures_after_dup = h.project.setups.first().map_or(0, |s| s.fixtures.len());
    cap.dirty_after_fixture_dup = h
        .project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .is_some_and(|op| op.runtime_status == OperationStatus::Dirty);
    cap.dup_fixture_undo_label = h.history.undo(&mut h.project);
    cap.fixtures_after_undo = h.project.setups.first().map_or(0, |s| s.fixtures.len());

    // 6. Project Root -> Collapse All / Expand All
    click_context_item(&mut h, &cap.project_name, false, "Collapse All")?;
    let collapsed_shapes = h.step(Vec::new());
    let op_row = format!("1. {}", cap.op_name);
    cap.op_hidden_after_collapse = find_text_rect(&collapsed_shapes, &op_row).is_none();

    click_context_item(&mut h, &cap.project_name, false, "Expand All")?;
    let expanded_shapes = h.step(Vec::new());
    cap.entity_visible_after_expand = find_text_rect(&expanded_shapes, &cap.entity_name).is_some();

    Ok(())
}

fn then_verify_browser_context_menu_actions(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .menu_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing menu_capture".to_string()))?;

    if !cap.linked_after_apply || !cap.dirty_after_apply {
        return Err(StepError::Assertion(format!(
            "Apply to Active Setup Ops failed: linked={}, dirty={}",
            cap.linked_after_apply, cap.dirty_after_apply
        )));
    }
    if !cap.suppressed_after_ctx
        || !cap.dirty_after_suppress
        || cap.suppress_undo_label.as_deref() != Some("Toggle Shared Keep-Out Suppress")
        || cap.suppressed_after_undo
    {
        return Err(StepError::Assertion(format!(
            "Keep-Out Suppress + Undo failed: {cap:?}"
        )));
    }
    if cap.setups_after_dup != 2
        || cap.dup_setup_undo_label.as_deref() != Some("Duplicate Setup")
        || cap.setups_after_undo != 1
    {
        return Err(StepError::Assertion(format!(
            "Duplicate Setup + Undo failed: {cap:?}"
        )));
    }
    if !cap.dirty_after_tool_sync
        || cap.tool_sync_undo_label.as_deref() != Some("Sync Tool from Machine Library")
    {
        return Err(StepError::Assertion(format!(
            "Sync from Machine Library + Undo failed: {cap:?}"
        )));
    }
    if cap.fixtures_after_dup != 2
        || !cap.dirty_after_fixture_dup
        || cap.dup_fixture_undo_label.as_deref() != Some("Duplicate Fixture")
        || cap.fixtures_after_undo != 1
    {
        return Err(StepError::Assertion(format!(
            "Duplicate Fixture + Undo failed: {cap:?}"
        )));
    }
    if !cap.op_hidden_after_collapse || !cap.entity_visible_after_expand {
        return Err(StepError::Assertion(format!(
            "Collapse All / Expand All failed: op_hidden={}, entity_visible={}",
            cap.op_hidden_after_collapse, cap.entity_visible_after_expand
        )));
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S5, S6, S7: Session Guard, Missing Model Recovery, Viewport Measure -> Bottom Z
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_open_clean_project_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_clean_project_in_app")?;
    let ctx = egui::Context::default();
    let app = ChipCutterApp::new_headless(&ctx);
    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    Ok(())
}

fn when_exercise_unsaved_changes_guard_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("session_guard_suffix", 100, 999);
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    let clean_initially_dirty = app.has_unsaved_changes();
    let clean_initially_intercept = app.should_prompt_on_close();

    app.record_project_rename_edit("Rename Project", format!("Modified Part {suffix}"));
    let dirty_after_edit = app.has_unsaved_changes();
    let intercept_after_edit = app.should_prompt_on_close();

    app.trigger_app_close(&ctx);
    let modal_open_after_close_req = app.is_unsaved_close_modal_open();

    let tmp = create_private_temp_extract_dir("chipcutter_bdd_unsaved_guard")
        .map_err(|e| StepError::Execution(format!("temp dir creation failed: {e}")))?;
    let save_path = tmp.join(format!("saved_{suffix}.chip.toml"));
    app.save_project_file(&save_path);
    let dirty_after_save = app.has_unsaved_changes();
    let intercept_after_save = app.should_prompt_on_close();

    app.record_project_rename_edit("Second Edit", format!("Modified Again {suffix}"));
    let intercept_after_second_edit = app.should_prompt_on_close();
    app.confirm_discard_on_close();
    let intercept_after_discard_confirm = app.should_prompt_on_close();

    let _ = std::fs::remove_dir_all(&tmp);

    world.gui_domain_mig.session_guard = Some(SessionGuardCapture {
        clean_initially_dirty,
        clean_initially_intercept,
        dirty_after_edit,
        intercept_after_edit,
        modal_open_after_close_req,
        dirty_after_save,
        intercept_after_save,
        intercept_after_second_edit,
        intercept_after_discard_confirm,
    });
    Ok(())
}

fn then_verify_unsaved_changes_guard_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .session_guard
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    if cap.clean_initially_dirty || cap.clean_initially_intercept {
        return Err(StepError::Assertion(format!(
            "fresh project must be clean and not intercept close: {cap:?}"
        )));
    }
    if !cap.dirty_after_edit || !cap.intercept_after_edit || !cap.modal_open_after_close_req {
        return Err(StepError::Assertion(format!(
            "unsaved edit must mark project dirty and open close confirmation prompt: {cap:?}"
        )));
    }
    if cap.dirty_after_save || cap.intercept_after_save {
        return Err(StepError::Assertion(format!(
            "saving project must clear dirty state and close guard: {cap:?}"
        )));
    }
    if !cap.intercept_after_second_edit || cap.intercept_after_discard_confirm {
        return Err(StepError::Assertion(format!(
            "confirming discard must clear close guard after subsequent edit: {cap:?}"
        )));
    }
    Ok(())
}

fn given_saved_project_with_missing_step(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_saved_project_with_missing_step")?;
    let suffix = world.rng.u32_range("missing_step_suffix", 100, 999);
    let lx = world.rng.f64_step("rec_plate_lx_mm", 70.0, 100.0, 5.0);
    let ly = world.rng.f64_step("rec_plate_ly_mm", 55.0, 80.0, 5.0);
    let lz = world.rng.f64_step("rec_plate_lz_mm", 12.0, 20.0, 2.0);
    let bore_x = 0.5 * lx;
    let bore_y = 0.5 * ly;
    let bore_r = world.rng.f64_step("rec_bore_r_mm", 3.5, 5.5, 0.5);
    let shift_x = world.rng.f64_step("rec_bore_shift_x_mm", 0.5, 1.5, 0.5);

    let v1_step = build_parametric_plate_step(
        "original_part.step",
        [lx, ly, lz],
        0.0,
        &[(bore_x, bore_y, bore_r)],
        &[],
        false,
    )?;
    let v1_doc = MonstertruckKernel
        .load_step_bytes(
            "original_part.step",
            v1_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load v1 STEP failed: {e}")))?;
    let bore_face = v1_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .ok_or_else(|| StepError::Execution("missing internal bore face in v1 STEP".to_string()))?;
    let binding = v1_doc
        .bind_face(bore_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind bore face".to_string()))?;

    let v2_step = build_parametric_plate_step(
        &format!("recovered_part_{suffix}.step"),
        [lx, ly, lz],
        0.0,
        &[(bore_x + shift_x, bore_y, bore_r)],
        &[],
        true,
    )?;

    let tmp = create_private_temp_extract_dir("chipcutter_bdd_missing_model")
        .map_err(|e| StepError::Execution(format!("temp dir failed: {e}")))?;
    let toml_path = tmp.join(format!("missing_step_{suffix}.chip.toml"));
    let recovered_filename = format!("recovered_part_{suffix}.step");
    let recovered_step_path = tmp.join(&recovered_filename);
    std::fs::write(&recovered_step_path, v2_step.as_bytes())
        .map_err(|e| StepError::Execution(format!("write recovered STEP failed: {e}")))?;

    let mut proj = ProjectDocument::new(format!("Missing STEP Job {suffix}"));
    proj.models.push(ModelEntry {
        id: "model_1".to_string(),
        path: format!("missing_original_{suffix}.step"),
        sha256: compute_sha256_hex(v1_step.as_bytes()),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    let mut op = Operation::new("op_drill_1", "Bore Drill", OperationKind::DrillBore);
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding });
    op.runtime_status = OperationStatus::Clean;
    if let Some(setup) = proj.setups.first_mut() {
        setup.operations.push(op);
    }
    proj.save_to_path(&toml_path)
        .map_err(|e| StepError::Execution(format!("save project failed: {e}")))?;

    let ctx = egui::Context::default();
    let app = ChipCutterApp::new_headless(&ctx);
    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    world.gui_domain_mig.missing_model = Some(MissingModelCapture {
        temp_dir: tmp,
        toml_path,
        recovered_step_path,
        recovered_filename,
        model_none_initially: false,
        primary_entry_retained_initially: false,
        recovered_source_name: None,
        updated_entry_path: None,
        op_rebound_cleanly: false,
        op_status_after_rebind: None,
    });
    Ok(())
}

fn when_open_missing_model_and_recover_with_replacement(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_domain_mig
        .missing_model
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing missing_model state".to_string()))?;

    app.open_project_file(&cap.toml_path, ctx.clone());
    if !app.wait_for_model_load_settled(&ctx, Duration::from_secs(15)) {
        let _ = std::fs::remove_dir_all(&cap.temp_dir);
        return Err(StepError::Execution(
            "initial missing-model load did not settle".to_string(),
        ));
    }
    cap.model_none_initially = app.effective_cad_doc_and_rev().is_none();
    cap.primary_entry_retained_initially = app.project().primary_part_model().is_some();

    app.replace_step_model_with_rebind(cap.recovered_step_path.clone(), ctx.clone());
    let settled = app.wait_for_model_load_settled(&ctx, Duration::from_secs(15));
    let _ = std::fs::remove_dir_all(&cap.temp_dir);
    if !settled {
        return Err(StepError::Execution(
            "replacement STEP model load did not settle".to_string(),
        ));
    }

    cap.recovered_source_name = app
        .effective_cad_doc_and_rev()
        .map(|(doc, _)| doc.source_name.clone());
    cap.updated_entry_path = app.project().primary_part_model().map(|m| m.path.clone());
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_status_after_rebind = Some(op.runtime_status.clone());
        cap.op_rebound_cleanly = !op.selections.is_empty()
            && !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. });
    }
    Ok(())
}

fn then_verify_missing_model_recovery_and_rebind(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .missing_model
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing missing_model capture".to_string()))?;
    if !cap.model_none_initially || !cap.primary_entry_retained_initially {
        return Err(StepError::Assertion(format!(
            "missing STEP project must load with no active CAD model while retaining primary entry: {cap:?}"
        )));
    }
    if cap.recovered_source_name.as_deref() != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected recovered source '{}', got {:?}",
            cap.recovered_filename, cap.recovered_source_name
        )));
    }
    if cap.updated_entry_path.as_deref() != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected updated model entry path '{}', got {:?}",
            cap.recovered_filename, cap.updated_entry_path
        )));
    }
    if !cap.op_rebound_cleanly {
        return Err(StepError::Assertion(format!(
            "existing operation must rebind cleanly on recovery (not NeedsRepick): status={:?}",
            cap.op_status_after_rebind
        )));
    }
    Ok(())
}

fn given_open_project_with_focused_op_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_project_with_focused_op_in_app")?;
    let top_z_mm = world.rng.f64_step("measure_top_z_mm", 0.0, 20.0, 0.5);
    let depth_mm = world.rng.f64_step("measure_depth_mm", 4.0, 24.0, 0.5);
    let floor_z_mm = top_z_mm - depth_mm;

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    app.add_operation(OperationKind::Pocket2D);
    let initial_focus_matches_op = app.inspector_focus()
        == InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0,
        };

    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    world.gui_domain_mig.vp_measure = Some(ViewportMeasureCapture {
        top_z_mm,
        depth_mm,
        floor_z_mm,
        initial_focus_matches_op,
        mode_after_palette: ViewportPickMode::InspectEntity,
        banner_contains_measure: false,
        single_pick_is_single_entity: false,
        single_pick_anchor2_none: false,
        pair_result: None,
        suggested_bottom_z: None,
        op_bottom_ref_after_apply: HeightReference::FromSelection,
        op_bottom_offset_after_apply: 0.0,
        op_bottom_ref_after_undo: HeightReference::WcsOrigin,
        third_click_restarts_single: false,
        clear_resets_state: false,
        mode_after_escape: ViewportPickMode::Measure,
        mode_after_first_m: ViewportPickMode::InspectEntity,
        mode_after_second_m: ViewportPickMode::Measure,
    });
    Ok(())
}

fn run_shortcut_frame(app: &mut ChipCutterApp, ctx: &egui::Context, key: egui::Key) {
    let mut out = ctx.run_ui(
        egui::RawInput {
            events: vec![key_press(key, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ui| {
            let c = ui.ctx().clone();
            app.process_global_shortcuts(&c);
        },
    );
    out.textures_delta.clear();
}

fn when_measure_two_faces_apply_bottom_z_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    app.run_palette_command(CommandId::ToggleMeasureTool, &ctx);
    cap.mode_after_palette = app.pick_mode();
    cap.banner_contains_measure = app
        .pick_mode()
        .banner_text()
        .is_some_and(|b| b.contains("Measure"));

    let top_plane = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(1),
        point_wcs: DVec3::new(10.0, 10.0, cap.top_z_mm),
        normal_wcs: DVec3::Z,
        z_wcs: cap.top_z_mm,
        area_mm2: 500.0,
    };
    let floor_plane = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(2),
        point_wcs: DVec3::new(10.0, 10.0, cap.floor_z_mm),
        normal_wcs: DVec3::Z,
        z_wcs: cap.floor_z_mm,
        area_mm2: 200.0,
    };

    app.measure_state_mut().on_click_target(top_plane.clone());
    cap.single_pick_is_single_entity = matches!(
        app.measure_state().result,
        Some(MeasurementResult::SingleEntity { .. })
    );
    cap.single_pick_anchor2_none = app.measure_state().anchor2.is_none();

    app.measure_state_mut().on_click_target(floor_plane);
    cap.pair_result = app.measure_state().result.clone();
    cap.suggested_bottom_z = app.measure_state().suggested_bottom_z_wcs();

    if let Some(suggested_z) = cap.suggested_bottom_z {
        app.apply_measured_bottom_z(suggested_z);
    }
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_bottom_ref_after_apply = op.heights.bottom.reference;
        cap.op_bottom_offset_after_apply = op.heights.bottom.offset.value_mm;
    }

    app.undo();
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_bottom_ref_after_undo = op.heights.bottom.reference;
    }

    // Third click restarts single-entity pick; clear resets anchors & result
    app.measure_state_mut().on_click_target(top_plane);
    cap.third_click_restarts_single = matches!(
        app.measure_state().result,
        Some(MeasurementResult::SingleEntity { .. })
    ) && app.measure_state().anchor2.is_none();
    app.measure_state_mut().clear_measurement();
    cap.clear_resets_state =
        app.measure_state().anchor1.is_none() && app.measure_state().result.is_none();

    // Global shortcuts: Escape exits, M toggles on then off
    run_shortcut_frame(app, &ctx, egui::Key::Escape);
    cap.mode_after_escape = app.pick_mode();
    run_shortcut_frame(app, &ctx, egui::Key::M);
    cap.mode_after_first_m = app.pick_mode();
    run_shortcut_frame(app, &ctx, egui::Key::M);
    cap.mode_after_second_m = app.pick_mode();
    Ok(())
}

fn then_verify_viewport_measure_and_apply_bottom_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    if !cap.initial_focus_matches_op {
        return Err(StepError::Assertion(
            "newly added operation must be focused in inspector".to_string(),
        ));
    }
    if cap.mode_after_palette != ViewportPickMode::Measure || !cap.banner_contains_measure {
        return Err(StepError::Assertion(format!(
            "ToggleMeasureTool must activate Measure mode with banner: {cap:?}"
        )));
    }
    if !cap.single_pick_is_single_entity || !cap.single_pick_anchor2_none {
        return Err(StepError::Assertion(
            "first face pick must produce SingleEntity with empty anchor2".to_string(),
        ));
    }
    match &cap.pair_result {
        Some(MeasurementResult::ParallelPlanes {
            perpendicular_gap_mm,
            ..
        }) if (*perpendicular_gap_mm - cap.depth_mm).abs() < 1e-9 => {}
        other => {
            return Err(StepError::Assertion(format!(
                "expected ParallelPlanes gap {:.4} mm, got {other:?}",
                cap.depth_mm
            )));
        }
    }
    if cap
        .suggested_bottom_z
        .is_none_or(|z| (z - cap.floor_z_mm).abs() > 1e-9)
    {
        return Err(StepError::Assertion(format!(
            "expected suggested bottom Z {:.4} mm, got {:?}",
            cap.floor_z_mm, cap.suggested_bottom_z
        )));
    }
    if cap.op_bottom_ref_after_apply != HeightReference::WcsOrigin
        || (cap.op_bottom_offset_after_apply - cap.floor_z_mm).abs() > 1e-9
    {
        return Err(StepError::Assertion(format!(
            "applying measured bottom Z must set WcsOrigin at {:.4} mm, got ref={:?}, offset={:.4}",
            cap.floor_z_mm, cap.op_bottom_ref_after_apply, cap.op_bottom_offset_after_apply
        )));
    }
    if cap.op_bottom_ref_after_undo != HeightReference::FromSelection {
        return Err(StepError::Assertion(format!(
            "Undo must restore prior bottom height reference FromSelection, got {:?}",
            cap.op_bottom_ref_after_undo
        )));
    }
    if !cap.third_click_restarts_single || !cap.clear_resets_state {
        return Err(StepError::Assertion(format!(
            "third click restart / clear_measurement failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_measure_mode_shortcuts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    if cap.mode_after_escape != ViewportPickMode::InspectEntity
        || cap.mode_after_first_m != ViewportPickMode::Measure
        || cap.mode_after_second_m != ViewportPickMode::InspectEntity
    {
        return Err(StepError::Assertion(format!(
            "Escape/M shortcuts failed: esc={:?}, m1={:?}, m2={:?}",
            cap.mode_after_escape, cap.mode_after_first_m, cap.mode_after_second_m
        )));
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S8, S9, S10: Imperial Inch STEP Conversion & Planar Face Measurement
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Verifies an imported STEP document was recognized as inches and converted to expected mm bounds.
pub fn verify_imperial_inch_bounds(
    doc: &CadDocument,
    expected_mm: [f64; 3],
    tol_mm: f64,
) -> Result<(), StepError> {
    if doc.detected_unit != StepUnitKind::Inch {
        return Err(StepError::Assertion(format!(
            "expected StepUnitKind::Inch, got {:?}",
            doc.detected_unit
        )));
    }
    let sz = doc.aabb_mm.size();
    let dx = (sz.x - expected_mm[0]).abs();
    let dy = (sz.y - expected_mm[1]).abs();
    let dz = (sz.z - expected_mm[2]).abs();
    if dx > tol_mm || dy > tol_mm || dz > tol_mm {
        return Err(StepError::Assertion(format!(
            "converted imperial bounds ({:.3}, {:.3}, {:.3}) mm differ from expected ({:.3}, {:.3}, {:.3}) mm (tol {tol_mm} mm)",
            sz.x, sz.y, sz.z, expected_mm[0], expected_mm[1], expected_mm[2]
        )));
    }
    Ok(())
}

/// Verifies a `MeasurementResult` is `ParallelPlanes` matching `expected_gap_mm` within `tol_mm`.
pub fn verify_parallel_plane_gap(
    result: &MeasurementResult,
    expected_gap_mm: f64,
    tol_mm: f64,
) -> Result<(), StepError> {
    match result {
        MeasurementResult::ParallelPlanes {
            perpendicular_gap_mm,
            delta_z_wcs,
            is_horizontal,
            ..
        } => {
            if !*is_horizontal {
                return Err(StepError::Assertion(
                    "expected horizontal parallel planar faces".to_string(),
                ));
            }
            if (*perpendicular_gap_mm - expected_gap_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "parallel gap {perpendicular_gap_mm:.6} mm differs from expected {expected_gap_mm:.6} mm (tol {tol_mm})"
                )));
            }
            if (delta_z_wcs.abs() - expected_gap_mm).abs() > tol_mm {
                return Err(StepError::Assertion(format!(
                    "parallel delta_z_wcs {delta_z_wcs:.6} mm differs from expected ±{expected_gap_mm:.6} mm"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected MeasurementResult::ParallelPlanes, got {other:?}"
        ))),
    }
}

/// Verifies a `MeasurementResult` is `AngledPlanes` matching `expected_acute_deg` within `tol_deg`.
pub fn verify_angled_planes_dihedral(
    result: &MeasurementResult,
    expected_acute_deg: f64,
    tol_deg: f64,
) -> Result<(), StepError> {
    let expected_supp = 180.0 - expected_acute_deg;
    match result {
        MeasurementResult::AngledPlanes {
            acute_angle_deg,
            supplementary_angle_deg,
            intersection_dir_wcs,
            ..
        } => {
            if (*acute_angle_deg - expected_acute_deg).abs() > tol_deg {
                return Err(StepError::Assertion(format!(
                    "acute dihedral angle {acute_angle_deg:.6}° differs from expected {expected_acute_deg:.6}°"
                )));
            }
            if (*supplementary_angle_deg - expected_supp).abs() > tol_deg {
                return Err(StepError::Assertion(format!(
                    "supplementary angle {supplementary_angle_deg:.6}° differs from expected {expected_supp:.6}°"
                )));
            }
            if intersection_dir_wcs.y.abs() <= 0.999_999 {
                return Err(StepError::Assertion(format!(
                    "expected plane intersection direction along Y axis, got {intersection_dir_wcs:?}"
                )));
            }
            Ok(())
        }
        other => Err(StepError::Assertion(format!(
            "expected MeasurementResult::AngledPlanes, got {other:?}"
        ))),
    }
}

fn rewrite_step_length_unit_to_inch(step_text: &str) -> Result<String, StepError> {
    let needle = "( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );";
    if !step_text.contains(needle) {
        return Err(StepError::Execution(
            "generated STEP text did not contain expected SI millimeter LENGTH_UNIT declaration"
                .to_string(),
        ));
    }
    let replacement = "( CONVERSION_BASED_UNIT('INCH', #9900) LENGTH_UNIT() NAMED_UNIT(#9901) );\n\
#9900 = LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4), #9902);\n\
#9901 = DIMENSIONAL_EXPONENTS(1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);\n\
#9902 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );";
    Ok(step_text.replacen(needle, replacement, 1))
}

fn given_imperial_inch_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let lx_in = world.rng.f64_step("inch_part_lx", 1.5, 4.5, 0.25);
    let ly_in = world.rng.f64_step("inch_part_ly", 1.0, 3.5, 0.25);
    let lz_in = world.rng.f64_step("inch_part_lz", 0.375, 1.25, 0.125);
    let raw_step = build_parametric_plate_step(
        "imperial_part.step",
        [lx_in, ly_in, lz_in],
        0.0,
        &[(0.5 * lx_in, 0.5 * ly_in, 0.1875)],
        &[],
        false,
    )?;
    let inch_step = rewrite_step_length_unit_to_inch(&raw_step)?;
    world.gui_domain_mig.inch_step_text = Some(inch_step);
    world.gui_domain_mig.inch_expected_mm = [
        lx_in * MM_PER_INCH,
        ly_in * MM_PER_INCH,
        lz_in * MM_PER_INCH,
    ];
    Ok(())
}

fn when_import_imperial_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let step_bytes = world
        .gui_domain_mig
        .inch_step_text
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing imperial STEP text".to_string()))?
        .as_bytes()
        .to_vec();
    let doc = world
        .driver
        .import_step("imperial_part.step", &step_bytes)?;
    world.mark_driver_exercised();
    world.cad_doc = Some(doc);
    Ok(())
}

fn then_verify_imperial_inch_bounds(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing imported CAD doc".to_string()))?;
    verify_imperial_inch_bounds(
        doc,
        world.gui_domain_mig.inch_expected_mm,
        INCH_STEP_BOUND_TOL_MM,
    )
}

fn given_step_with_parallel_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("par_lx_mm", 70.0, 100.0, 5.0);
    let ly = world.rng.f64_step("par_ly_mm", 55.0, 80.0, 5.0);
    let lz = world.rng.f64_step("par_lz_mm", 18.0, 26.0, 2.0);
    let gap_mm = world.rng.f64_step("par_gap_mm", 4.0, 11.0, 0.5);
    let step = build_parametric_plate_step(
        "parallel_faces.step",
        [lx, ly, lz],
        0.0,
        &[],
        &[(0.5 * lx, 0.5 * ly, 10.0, 4.0, gap_mm)],
        false,
    )?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "parallel_faces.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load parallel STEP failed: {e}")))?;

    let z_top = lz;
    let z_floor = lz - gap_mm;
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_top).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("top planar face not found".to_string()))?
        .id;
    let floor_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { origin_mm, normal }
                if normal.z > 0.99 && (origin_mm.z - z_floor).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("counterbore floor planar face not found".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("parallel_faces.step", step.into_bytes());
    world.gui_domain_mig.parallel_gap_expected_mm = gap_mm;
    world.gui_domain_mig.parallel_faces = Some((top_face, floor_face));
    Ok(())
}

fn when_measure_parallel_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing CAD doc".to_string()))?;
    let (top_id, floor_id) = world
        .gui_domain_mig
        .parallel_faces
        .ok_or_else(|| StepError::Execution("missing parallel face IDs".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let res = world
        .driver
        .measure_face_pair(doc, model_ref, top_id, floor_id)?;
    world.mark_driver_exercised();
    world.gui_domain_mig.parallel_result = Some(res);
    Ok(())
}

fn then_verify_parallel_planar_gap(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .gui_domain_mig
        .parallel_result
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing parallel measurement result".to_string()))?;
    verify_parallel_plane_gap(
        res,
        world.gui_domain_mig.parallel_gap_expected_mm,
        PARALLEL_GAP_TOL_MM,
    )
}

fn build_beveled_block_step(
    base_x: f64,
    depth_y: f64,
    height_z: f64,
    acute_deg: f64,
) -> Result<String, StepError> {
    let rad = acute_deg.to_radians();
    let bevel_len = 5.0;
    let bevel_run = bevel_len * rad.cos();
    let bevel_drop = bevel_len * rad.sin();

    // Closed pentagon in XZ plane (y = 0), extruded along +Y so top face has normal +Z
    // and beveled face has normal (+sin(rad), 0, +cos(rad)), giving dihedral angle == acute_deg!
    let p0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let p1 = builder::vertex(Point3::new(base_x, 0.0, 0.0));
    let p2 = builder::vertex(Point3::new(base_x, 0.0, height_z - bevel_drop));
    let p3 = builder::vertex(Point3::new(base_x - bevel_run, 0.0, height_z));
    let p4 = builder::vertex(Point3::new(0.0, 0.0, height_z));
    let wire: Wire = vec![
        builder::line(&p0, &p1),
        builder::line(&p1, &p2),
        builder::line(&p2, &p3),
        builder::line(&p3, &p4),
        builder::line(&p4, &p0),
    ]
    .into();
    let front_face: Face = builder::try_attach_plane(vec![wire])
        .map_err(|e| StepError::Execution(format!("beveled front face: {e}")))?;
    let solid: Solid = builder::extrude(&front_face, Vector3::new(0.0, depth_y, 0.0));
    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "beveled_block.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

fn given_two_angled_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let acute_deg = world.rng.f64_step("bevel_acute_deg", 15.0, 75.0, 5.0);
    let plane_z = world.rng.f64_step("bevel_plane_z_mm", 8.0, 28.0, 2.0);
    let step = build_beveled_block_step(40.0, 30.0, plane_z, acute_deg)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "beveled_block.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load beveled STEP failed: {e}")))?;

    let horiz_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.z.abs() > 0.999 && (f.aabb_mm.max.z - plane_z).abs() < 0.05
            )
        })
        .ok_or_else(|| StepError::Execution("horizontal top planar face not found".to_string()))?
        .id;
    let bevel_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Plane { normal, .. } if normal.x.abs() > 0.1 && normal.z.abs() > 0.1
            )
        })
        .ok_or_else(|| StepError::Execution("beveled planar face not found".to_string()))?
        .id;

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("beveled_block.step", step.into_bytes());
    world.gui_domain_mig.angled_expected_deg = acute_deg;
    world.gui_domain_mig.angled_faces = Some((horiz_face, bevel_face));
    Ok(())
}

fn when_measure_angled_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing beveled CAD doc".to_string()))?;
    let (fa, fb) = world
        .gui_domain_mig
        .angled_faces
        .ok_or_else(|| StepError::Execution("missing angled planar face IDs".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let res = world.driver.measure_face_pair(doc, model_ref, fa, fb)?;
    world.mark_driver_exercised();
    world.gui_domain_mig.angled_result = Some(res);
    Ok(())
}

fn then_verify_angled_planar_dihedral(world: &mut BddWorld) -> Result<(), StepError> {
    let res = world
        .gui_domain_mig
        .angled_result
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing angled measurement result".to_string()))?;
    verify_angled_planes_dihedral(
        res,
        world.gui_domain_mig.angled_expected_deg,
        DIHEDRAL_ANGLE_TOL_DEG,
    )
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S11 & S12: Workpiece Material Cutting Preset Matching & Project Auto-Match
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_starter_library_tool_with_presets(world: &mut BddWorld) -> Result<(), StepError> {
    let starter = default_starter_tool_library();
    let t1 = starter
        .tools
        .first()
        .cloned()
        .ok_or_else(|| StepError::Execution("starter tool library is empty".to_string()))?;
    world.gui_domain_mig.starter_tool = Some(t1);
    Ok(())
}

fn when_match_presets_for_exact_and_fallback_materials(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool = world
        .gui_domain_mig
        .starter_tool
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing starter tool".to_string()))?;

    // Check both exact matches and family fallback (6063-T5 -> 6061 aluminum family preset)
    let mut cases = vec![
        (ALUMINUM_6063_T5_ID, "al6061_rough"),
        (HARDWOOD_PLYWOOD_ID, "plywood"),
        (ACETAL_DELRIN_ID, "delrin"),
        (MILD_STEEL_1018_ID, "steel1018"),
        (ALUMINUM_6061_T6_ID, "al6061_rough"),
    ];
    let rot = world
        .rng
        .usize_range("material_case_rotation", 0, cases.len() - 1);
    cases.rotate_left(rot);

    let mut matches = Vec::with_capacity(cases.len());
    for (mat_id, expected_preset) in cases {
        let matched = world.driver.match_material_preset(tool, mat_id)?;
        matches.push((mat_id.to_string(), expected_preset.to_string(), matched));
    }
    world.mark_driver_exercised();
    world.gui_domain_mig.material_matches = matches;
    Ok(())
}

fn then_verify_material_preset_matching_and_fallback(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.gui_domain_mig.material_matches.is_empty() {
        return Err(StepError::Assertion(
            "no material preset matches recorded".to_string(),
        ));
    }
    for (mat_id, expected, actual) in &world.gui_domain_mig.material_matches {
        if actual.as_deref() != Some(expected.as_str()) {
            return Err(StepError::Assertion(format!(
                "material '{mat_id}' expected preset '{expected}', got {actual:?}"
            )));
        }
    }
    Ok(())
}

fn given_atc_project_with_workpiece_material(_world: &mut BddWorld) -> Result<(), StepError> {
    Ok(())
}

fn when_exercise_project_workpiece_material_automatch_and_undo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let manual_rpm_override = world
        .rng
        .f64_step("manual_rpm_override", 9_000.0, 14_500.0, 250.0);
    let expected_doc_rpm = world
        .rng
        .f64_step("doc_rpm_override", 8_500.0, 13_500.0, 250.0);
    let expected_doc_feed = world.rng.f64_step("doc_feed_override", 220.0, 480.0, 20.0);

    let out = world.driver.exercise_material_preset_workflow(
        manual_rpm_override,
        expected_doc_rpm,
        expected_doc_feed,
    )?;
    world.mark_driver_exercised();

    world.gui_domain_mig.project_material_capture = Some(ProjectMaterialCapture {
        effective_initial_material_id: out.effective_initial_material_id,
        op0_initial_preset: out.op0_initial_preset,
        op1_initial_preset: out.op1_initial_preset,
        manual_rpm_override,
        op0_preset_after_apply: out.op0_preset_after_apply,
        op0_rpm_after_apply: out.op0_rpm_after_apply,
        op0_preset_after_undo: out.op0_preset_after_undo,
        doc_unmatched_before: out.doc_unmatched_before,
        doc_updated_count: out.doc_updated_count,
        doc_op0_preset_after: out.doc_op0_preset_after,
        doc_op0_rpm_after: out.doc_op0_rpm_after,
        doc_op0_feed_after: out.doc_op0_feed_after,
        doc_op0_status_after: out.doc_op0_status_after,
        doc_op1_status_after: out.doc_op1_status_after,
        doc_unmatched_after: out.doc_unmatched_after,
        expected_doc_rpm,
        expected_doc_feed,
    });
    Ok(())
}

fn then_verify_project_workpiece_material_automatch_and_undo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .project_material_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing project_material_capture".to_string()))?;

    if cap.effective_initial_material_id != ALUMINUM_6063_T5_ID {
        return Err(StepError::Assertion(format!(
            "expected initial effective material '{ALUMINUM_6063_T5_ID}', got '{}'",
            cap.effective_initial_material_id
        )));
    }
    if cap.op0_initial_preset.as_deref() != Some("carvera_atc_al6063")
        || cap.op1_initial_preset.as_deref() != Some("carvera_atc_al6063")
    {
        return Err(StepError::Assertion(format!(
            "new standard & adaptive ops must auto-match carvera_atc_al6063: op0={:?}, op1={:?}",
            cap.op0_initial_preset, cap.op1_initial_preset
        )));
    }
    if cap.op0_preset_after_apply.as_deref() != Some("carvera_atc_al6061")
        || cap
            .op0_rpm_after_apply
            .is_none_or(|r| (r - cap.manual_rpm_override).abs() > 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "Apply Matching Presets must update preset to carvera_atc_al6061 while preserving manual RPM override: {cap:?}"
        )));
    }
    if cap.op0_preset_after_undo.as_deref() != Some("carvera_atc_al6063") {
        return Err(StepError::Assertion(format!(
            "Undo must restore prior preset carvera_atc_al6063, got {:?}",
            cap.op0_preset_after_undo
        )));
    }
    if cap.doc_unmatched_before != (1, 2)
        || cap.doc_updated_count != 1
        || cap.doc_unmatched_after != (0, 2)
        || cap.doc_op0_preset_after.as_deref() != Some("carvera_atc_al6063")
        || cap
            .doc_op0_rpm_after
            .is_none_or(|r| (r - cap.expected_doc_rpm).abs() > 1e-6)
        || cap
            .doc_op0_feed_after
            .is_none_or(|f| (f - cap.expected_doc_feed).abs() > 1e-6)
        || cap.doc_op0_status_after != OperationStatus::Dirty
        || cap.doc_op1_status_after != OperationStatus::Clean
    {
        return Err(StepError::Assertion(format!(
            "document-level preset matching must update unmatched op, preserve overrides, and keep matched op Clean: {cap:?}"
        )));
    }
    Ok(())
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S13 & S14: Tilted CAD WCS Alignment & Pure-2D Fixed-Box Stock Stability
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn build_tilted_stepped_plate_step(
    size_xyz: [f64; 3],
    tilt_x_deg: f64,
    tilt_z_deg: f64,
) -> Result<String, StepError> {
    let [lx, ly, lz] = size_xyz;
    let v0 = builder::vertex(Point3::new(0.0, 0.0, 0.0));
    let v1 = builder::vertex(Point3::new(lx, 0.0, 0.0));
    let v2 = builder::vertex(Point3::new(lx, ly, 0.0));
    let v3 = builder::vertex(Point3::new(0.0, ly, 0.0));
    let outer_wire: Wire = vec![
        builder::line(&v0, &v1),
        builder::line(&v1, &v2),
        builder::line(&v2, &v3),
        builder::line(&v3, &v0),
    ]
    .into();

    // Add a top counterbore cavity so the uncut bottom face is strictly the largest planar face
    // (`area = lx * ly > top_face_area`) with outward normal unambiguously pointing `-Z_part`.
    let cx = 0.5 * lx;
    let cy = 0.5 * ly;
    let r_cb = 8.0_f64.min(0.2 * ly);
    let cb_depth = (0.3 * lz).clamp(2.0, lz - 2.0);
    let z_floor = lz - cb_depth;

    let bottom_face: Face = builder::try_attach_plane(vec![outer_wire])
        .map_err(|e| StepError::Execution(format!("tilted bottom face: {e}")))?;
    let base_solid: Solid = builder::extrude(&bottom_face, Vector3::new(0.0, 0.0, lz));
    let mut base_faces: Vec<Face> = base_solid
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing base shell".to_string()))?
        .into_iter()
        .collect();
    let old_top = base_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing top face".to_string()))?;

    let cb_seed = builder::vertex(Point3::new(cx + r_cb, cy, z_floor));
    let cb_floor_wire: Wire = builder::revolve(
        &cb_seed,
        Point3::new(cx, cy, z_floor),
        Vector3::unit_z(),
        SweepAngle::Closed,
        2,
    );
    let cb_floor_cap = builder::try_attach_plane(vec![cb_floor_wire])
        .map_err(|e| StepError::Execution(format!("cb floor plane: {e}")))?;
    let cb_plug = builder::extrude(&cb_floor_cap, Vector3::new(0.0, 0.0, cb_depth));
    let mut cb_faces: Vec<Face> = cb_plug
        .into_boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb shell".to_string()))?
        .into_iter()
        .collect();
    let cb_top_cap = cb_faces
        .pop()
        .ok_or_else(|| StepError::Execution("missing cb top cap".to_string()))?;
    let cb_mouth_wire = cb_top_cap
        .boundaries()
        .into_iter()
        .next()
        .ok_or_else(|| StepError::Execution("missing cb mouth wire".to_string()))?;

    let mut top_wires = old_top.into_boundaries();
    top_wires.push(cb_mouth_wire.inverse());
    let new_top = builder::try_attach_plane(top_wires)
        .map_err(|e| StepError::Execution(format!("tilted top face with pocket: {e}")))?;

    let mut all_faces = base_faces;
    all_faces.push(new_top);
    for f in cb_faces {
        all_faces.push(f.inverse());
    }
    let shell: Shell = all_faces.into();
    let solid = Solid::try_new(vec![shell])
        .map_err(|e| StepError::Execution(format!("tilted solid non-manifold: {e}")))?;
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_x(),
        Rad(tilt_x_deg.to_radians()),
    );
    let solid = builder::rotated(
        &solid,
        Point3::new(0.0, 0.0, 0.0),
        Vector3::unit_z(),
        Rad(tilt_z_deg.to_radians()),
    );

    let compressed = solid.compress();
    let models: StepModels<'_, _, _, _> = [&compressed].into_iter().collect();
    let header = StepHeaderDescriptor {
        file_name: "tilted_part.step".to_string(),
        time_stamp: "2026-11-30T00:00:00".to_string(),
        authors: vec!["ChipCutter BDD".to_string()],
        organization: vec!["ChipCutter".to_string()],
        organization_system: "monstertruck".to_string(),
        authorization: String::new(),
    };
    Ok(CompleteStepDisplay::new(models, header).to_string())
}

/// Verifies a WCS aligned to a tilted STEP model is orthonormal, right-handed, and recovers
/// exact part bounds and stock allowances at `StockBoxPoint::TOP_CENTER`.
pub fn verify_tilted_wcs_alignment(
    resolved: &ResolvedSetup,
    expected_dims_mm: [f64; 3],
    allowances_mm: [f64; 3], // [side_xy, top_z, bottom_z]
    tol_mm: f64,
) -> Result<(), StepError> {
    if !resolved.frame.is_orthonormal_right_handed(1e-12) {
        return Err(StepError::Assertion(
            "resolved WCS frame is not orthonormal right-handed".to_string(),
        ));
    }
    let m_size = resolved.model_aabb_wcs.size();
    let [lx, ly, lz] = expected_dims_mm;
    let xy_ok = ((m_size.x - lx).abs() < tol_mm && (m_size.y - ly).abs() < tol_mm)
        || ((m_size.x - ly).abs() < tol_mm && (m_size.y - lx).abs() < tol_mm);
    if !xy_ok || (m_size.z - lz).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "WCS-aligned part bounds ({:.3}, {:.3}, {:.3}) mm differ from generated ({lx:.3}, {ly:.3}, {lz:.3}) mm",
            m_size.x, m_size.y, m_size.z
        )));
    }
    let [_, top_z, bottom_z] = allowances_mm;
    let s_aabb = resolved.stock.aabb_wcs();
    if s_aabb.max.z.abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "stock top Z must be 0.0 mm at Stock Top Center, got {:.6}",
            s_aabb.max.z
        )));
    }
    if (resolved.model_aabb_wcs.max.z + top_z).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "model top Z must equal -{top_z:.3} mm, got {:.3}",
            resolved.model_aabb_wcs.max.z
        )));
    }
    let expected_stock_bot = -(lz + top_z + bottom_z);
    if (s_aabb.min.z - expected_stock_bot).abs() > tol_mm {
        return Err(StepError::Assertion(format!(
            "stock bottom Z must equal {expected_stock_bot:.3} mm, got {:.3}",
            s_aabb.min.z
        )));
    }
    if s_aabb.center().x.abs() > 1e-6 || s_aabb.center().y.abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "stock XY center must be (0, 0), got ({:.6}, {:.6})",
            s_aabb.center().x,
            s_aabb.center().y
        )));
    }
    Ok(())
}

fn given_tilted_step_and_relative_stock(world: &mut BddWorld) -> Result<(), StepError> {
    let lx = world.rng.f64_step("tilted_lx_mm", 75.0, 110.0, 5.0);
    let ly = world.rng.f64_step("tilted_ly_mm", 50.0, 70.0, 5.0);
    let lz = world.rng.f64_step("tilted_lz_mm", 14.0, 24.0, 2.0);
    let tilt_x_deg = world.rng.f64_step("tilt_x_deg", 15.0, 45.0, 5.0);
    let tilt_z_deg = world.rng.f64_step("tilt_z_deg", 10.0, 40.0, 5.0);
    let side_xy = world.rng.f64_step("stock_side_xy_mm", 1.0, 4.0, 0.5);
    let top_z = world.rng.f64_step("stock_top_z_mm", 0.5, 2.5, 0.5);
    let bottom_z = world.rng.f64_step("stock_bottom_z_mm", 0.0, 2.0, 0.5);

    let step = build_tilted_stepped_plate_step([lx, ly, lz], tilt_x_deg, tilt_z_deg)?;
    let doc = MonstertruckKernel
        .load_step_bytes(
            "tilted_part.step",
            step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load tilted STEP failed: {e}")))?;

    let mut setup = Setup::new("setup_tilted", "Tilted Alignment", WorkOffsetSlot::G54);
    setup.stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(side_xy),
        side_neg_x: ParamLength::from_mm(side_xy),
        side_pos_y: ParamLength::from_mm(side_xy),
        side_neg_y: ParamLength::from_mm(side_xy),
        symmetric_xy: true,
        top_offset_z: ParamLength::from_mm(top_z),
        bottom_offset_z: ParamLength::from_mm(bottom_z),
        sheet_thickness_z: ParamLength::from_mm(lz),
        round_increment_mm: None,
    };

    world.cad_doc = Some(doc);
    world.set_primary_model_bytes("tilted_part.step", step.into_bytes());
    world.gui_domain_mig.tilted_expected_dims_mm = [lx, ly, lz];
    world.gui_domain_mig.tilted_allowances_mm = [side_xy, top_z, bottom_z];
    world.gui_domain_mig.tilted_setup = Some(setup);
    Ok(())
}

fn when_align_wcs_to_tilted_face_and_edge(world: &mut BddWorld) -> Result<(), StepError> {
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing tilted CAD doc".to_string()))?;
    let mut setup = world
        .gui_domain_mig
        .tilted_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing tilted setup".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

    let bottom_face = doc
        .faces
        .iter()
        .filter(|f| matches!(f.surface, SurfaceKind::Plane { .. }))
        .max_by(|a, b| a.area_mm2.total_cmp(&b.area_mm2))
        .ok_or_else(|| StepError::Execution("no planar face found".to_string()))?;
    let outer_loop_id = bottom_face
        .outer_loop
        .ok_or_else(|| StepError::Execution("bottom face missing outer loop".to_string()))?;
    let outer_loop = doc
        .brep_loop(outer_loop_id)
        .ok_or_else(|| StepError::Execution("outer loop missing".to_string()))?;
    let longest_edge = outer_loop
        .edges
        .iter()
        .filter_map(|u| doc.edge(u.edge_id))
        .max_by(|a, b| a.length_mm.total_cmp(&b.length_mm))
        .ok_or_else(|| StepError::Execution("bottom face missing edges".to_string()))?;

    let face_binding = doc
        .bind_face(bottom_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind bottom face".to_string()))?;
    let edge_binding = doc
        .bind_edge(longest_edge.id)
        .ok_or_else(|| StepError::Execution("failed to bind longest edge".to_string()))?;

    setup.wcs.orientation = WcsOrientationMode::SelectZAndX {
        z_ref: WcsAxisRef::FaceAxis(face_binding),
        flip_z: true,
        x_ref: Some(WcsAxisRef::EdgeDirection(edge_binding)),
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };

    let mut proj = ProjectDocument::new("Tilted Alignment Project");
    if let Some((name, bytes)) = model_ref {
        proj.models.push(ModelEntry::new(
            "tilted_part",
            name,
            compute_sha256_hex(bytes),
        ));
    }
    proj.setups = vec![setup.clone()];

    let resolved = world.driver.resolve_setup(&proj, 0, doc, model_ref)?;
    world.mark_driver_exercised();
    world.gui_domain_mig.tilted_setup = Some(setup);
    world.gui_domain_mig.tilted_resolved = Some(resolved);
    Ok(())
}

fn then_verify_tilted_wcs_alignment(world: &mut BddWorld) -> Result<(), StepError> {
    let resolved = world
        .gui_domain_mig
        .tilted_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing resolved tilted setup".to_string()))?;
    verify_tilted_wcs_alignment(
        resolved,
        world.gui_domain_mig.tilted_expected_dims_mm,
        world.gui_domain_mig.tilted_allowances_mm,
        TILTED_WCS_BOUND_TOL_MM,
    )
}

/// Verifies pure-2D fixed-box stock and WCS origin stay stationary across sketch edits while
/// mapping sketch coordinates one-to-one into WCS.
pub fn verify_pure2d_stock_stationary(
    stock_dims: [f64; 3],
    rs1: &ResolvedSetup,
    hole1_expected: DVec2,
    hole1_wcs: DVec3,
    rs2: &ResolvedSetup,
    hole2_expected: DVec2,
    hole2_wcs: DVec3,
) -> Result<(), StepError> {
    let [w, d, h] = stock_dims;
    let expected_aabb = Aabb3::new(DVec3::new(-0.5 * w, -d, -h), DVec3::new(0.5 * w, 0.0, 0.0));
    let aabb1 = rs1.stock.aabb_wcs();
    if aabb1.min.distance(expected_aabb.min) > 1e-6 || aabb1.max.distance(expected_aabb.max) > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial Pure-2D stock AABB {aabb1:?} does not match expected {expected_aabb:?}"
        )));
    }
    if (hole1_wcs.x - hole1_expected.x).abs() > 1e-6
        || (hole1_wcs.y - hole1_expected.y).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "initial sketch point {hole1_expected:?} did not map 1:1 to WCS; got {hole1_wcs:?}"
        )));
    }
    if rs1.frame.origin_mm != rs2.frame.origin_mm || rs1.stock.aabb_wcs() != rs2.stock.aabb_wcs() {
        return Err(StepError::Assertion(format!(
            "Pure-2D fixed-box stock or WCS origin shifted after sketch edit: origin1={:?}, origin2={:?}, aabb1={:?}, aabb2={:?}",
            rs1.frame.origin_mm,
            rs2.frame.origin_mm,
            rs1.stock.aabb_wcs(),
            rs2.stock.aabb_wcs()
        )));
    }
    if (hole2_wcs.x - hole2_expected.x).abs() > 1e-6
        || (hole2_wcs.y - hole2_expected.y).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "moved sketch point {hole2_expected:?} did not map 1:1 to WCS; got {hole2_wcs:?}"
        )));
    }
    Ok(())
}

fn given_pure2d_fixed_box_and_sketch(world: &mut BddWorld) -> Result<(), StepError> {
    let w = world.rng.f64_step("p2d_stock_w_mm", 20.0, 60.0, 5.0);
    let d = world.rng.f64_step("p2d_stock_d_mm", 80.0, 160.0, 10.0);
    let h = world.rng.f64_step("p2d_stock_h_mm", 10.0, 30.0, 2.0);
    let dy_align = world.rng.f64_step("p2d_align_dy_mm", 2.0, 10.0, 1.0);
    let x1 = world
        .rng
        .f64_step("p2d_hole1_x_mm", -0.25 * w, 0.25 * w, 0.5);
    let y1 = world
        .rng
        .f64_step("p2d_hole1_y_mm", -(d - 10.0), -20.0, 5.0);
    let dia = world.rng.f64_step("p2d_hole_dia_mm", 4.0, 8.0, 1.0);

    let mut setup = Setup::new("setup_1", "Pure-2D Bar Setup", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Max,
            z: AxisAnchor::Max,
        },
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(w),
        depth_y: ParamLength::from_mm(d),
        height_z: ParamLength::from_mm(h),
        xy_align: FixedBoxXyAlign::OffsetFromFrontLeft {
            dx: ParamLength::from_mm(0.0),
            dy: ParamLength::from_mm(dy_align),
        },
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };

    let mut sk = SketchLayer::new("sketch_1", "Through Holes", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "hole_1".to_string(),
        name: "Mounting Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(x1),
            ParamLength::from_mm(y1),
            ParamLength::from_mm(dia),
        ),
    });
    sk.rebuild_regions(None);

    world.gui_domain_mig.pure2d_stock_dims_mm = [w, d, h];
    world.gui_domain_mig.pure2d_initial_xy = DVec2::new(x1, y1);
    world.gui_domain_mig.pure2d_setup = Some(setup);
    world.gui_domain_mig.pure2d_sketch = Some(sk);
    Ok(())
}

fn when_move_pure2d_sketch_circle_and_resolve(world: &mut BddWorld) -> Result<(), StepError> {
    let [w, d, _] = world.gui_domain_mig.pure2d_stock_dims_mm;
    let x1 = world.gui_domain_mig.pure2d_initial_xy.x;
    let y1 = world.gui_domain_mig.pure2d_initial_xy.y;
    let x2 = world.rng.f64_step("p2d_hole2_x_mm", 1.5, 0.35 * w, 0.5);
    let y2 = world.rng.f64_step("p2d_hole2_y_mm", -(0.7 * d), -12.0, 2.0);

    let setup = world
        .gui_domain_mig
        .pure2d_setup
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d setup".to_string()))?;
    let mut sk = world
        .gui_domain_mig
        .pure2d_sketch
        .clone()
        .ok_or_else(|| StepError::Execution("missing pure2d sketch".to_string()))?;

    let doc = CadDocument::empty();
    let mut proj1 = ProjectDocument::new("Pure-2D Bar Project");
    proj1.setups = vec![setup.clone()];
    proj1.sketches = vec![sk.clone()];
    let rs1 = world.driver.resolve_setup(&proj1, 0, &doc, None)?;
    let sk_frame1 = resolve_sketch_world_frame(false, &sk, &rs1);
    let hole1_wcs = rs1
        .frame
        .world_to_local_point(sk_frame1.local_to_world_point(DVec3::new(x1, y1, 0.0)));

    let ent = sk
        .entities
        .first_mut()
        .ok_or_else(|| StepError::Execution("missing sketch circle entity".to_string()))?;
    ent.entity = SketchEntity::new_circle(
        ParamLength::from_mm(x2),
        ParamLength::from_mm(y2),
        ParamLength::from_mm(5.0),
    );
    sk.rebuild_regions(None);

    let mut proj2 = ProjectDocument::new("Pure-2D Bar Project");
    proj2.setups = vec![setup];
    proj2.sketches = vec![sk.clone()];
    let rs2 = world.driver.resolve_setup(&proj2, 0, &doc, None)?;
    world.mark_driver_exercised();
    let sk_frame2 = resolve_sketch_world_frame(false, &sk, &rs2);
    let hole2_wcs = rs2
        .frame
        .world_to_local_point(sk_frame2.local_to_world_point(DVec3::new(x2, y2, 0.0)));

    world.gui_domain_mig.pure2d_sketch = Some(sk);
    world.gui_domain_mig.pure2d_first_resolved = Some(rs1);
    world.gui_domain_mig.pure2d_first_hole_wcs = Some(hole1_wcs);
    world.gui_domain_mig.pure2d_moved_xy = DVec2::new(x2, y2);
    world.gui_domain_mig.pure2d_second_resolved = Some(rs2);
    world.gui_domain_mig.pure2d_second_hole_wcs = Some(hole2_wcs);
    Ok(())
}

fn then_verify_pure2d_stock_stationary(world: &mut BddWorld) -> Result<(), StepError> {
    let rs1 = world
        .gui_domain_mig
        .pure2d_first_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rs1".to_string()))?;
    let hole1_wcs = world
        .gui_domain_mig
        .pure2d_first_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole1_wcs".to_string()))?;
    let rs2 = world
        .gui_domain_mig
        .pure2d_second_resolved
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing rs2".to_string()))?;
    let hole2_wcs = world
        .gui_domain_mig
        .pure2d_second_hole_wcs
        .ok_or_else(|| StepError::Execution("missing hole2_wcs".to_string()))?;

    verify_pure2d_stock_stationary(
        world.gui_domain_mig.pure2d_stock_dims_mm,
        rs1,
        world.gui_domain_mig.pure2d_initial_xy,
        hole1_wcs,
        rs2,
        world.gui_domain_mig.pure2d_moved_xy,
        hole2_wcs,
    )
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S15: Helical Thread-Milling Post-Processing
// ════════════════════════════════════════════════════════════════════════════════════════════════

/// Counts emitted G-code lines containing synchronized helical arc coordinates
/// (`Z` paired with in-plane `X`/`Y` endpoint and `I`/`J` center offsets).
fn count_helical_arc_lines(gcode: &str) -> usize {
    gcode
        .lines()
        .filter(|l| {
            let t = l.trim();
            !t.starts_with('(')
                && (t.contains('X') || t.contains('Y'))
                && t.contains('Z')
                && t.contains('I')
                && t.contains('J')
        })
        .count()
}

/// Verifies posted helical thread-milling outputs emit both G3/G2 helical arcs within line limits
/// and split arcs cleanly when required by the post-processor.
pub fn verify_thread_mill_helical_post(
    split_outputs: &[(String, PostProfile, Vec<PostOutputFile>)],
    native_output: &(String, PostProfile, Vec<PostOutputFile>),
    min_unsplit_arcs: usize,
    tool_number: u32,
) -> Result<(), StepError> {
    let (native_id, native_profile, native_files) = native_output;
    if native_files.len() != 1 {
        return Err(StepError::Assertion(format!(
            "{native_id}: expected 1 output file, got {}",
            native_files.len()
        )));
    }
    let native_nc = &native_files[0].content;
    if !native_nc.contains("G3 ") || !native_nc.contains("G2 ") {
        return Err(StepError::Assertion(format!(
            "{native_id}: must emit both G3 (internal) and G2 (external) helical arcs"
        )));
    }
    let native_helical_count = count_helical_arc_lines(native_nc);
    if native_helical_count < min_unsplit_arcs {
        return Err(StepError::Assertion(format!(
            "{native_id}: expected >= {min_unsplit_arcs} synchronized helical arcs, got {native_helical_count}"
        )));
    }
    if let Some(max_len) = native_profile.max_line_length
        && native_files[0].max_line_chars > max_len
    {
        return Err(StepError::Assertion(format!(
            "{native_id}: line length {} exceeds max_line_length {max_len}",
            native_files[0].max_line_chars
        )));
    }
    let expected_t_h = format!("T{tool_number} M6\nG43 H{tool_number}");
    if !native_nc.contains(&expected_t_h) {
        return Err(StepError::Assertion(format!(
            "{native_id}: missing tool change + length comp '{expected_t_h}'"
        )));
    }

    for (post_id, profile, files) in split_outputs {
        if files.len() != 1 {
            return Err(StepError::Assertion(format!(
                "{post_id}: expected 1 output file, got {}",
                files.len()
            )));
        }
        let nc = &files[0].content;
        if let Some(max_len) = profile.max_line_length {
            if files[0].max_line_chars > max_len {
                return Err(StepError::Assertion(format!(
                    "{post_id}: max_line_chars {} exceeds limit {max_len}",
                    files[0].max_line_chars
                )));
            }
            for line in nc.lines() {
                if line.len() > max_len {
                    return Err(StepError::Assertion(format!(
                        "{post_id}: emitted line exceeds {max_len} chars: {line}"
                    )));
                }
            }
        }
        if !nc.contains("G3 ") || !nc.contains("G2 ") {
            return Err(StepError::Assertion(format!(
                "{post_id}: must emit both G3 and G2 helical arcs"
            )));
        }
        let split_helical_count = count_helical_arc_lines(nc);
        if split_helical_count <= native_helical_count {
            return Err(StepError::Assertion(format!(
                "{post_id}: arc-splitting profile must split 180° helical arcs into strictly more blocks than native ({split_helical_count} <= {native_helical_count})"
            )));
        }
        if post_id == "grblhal_atc" {
            let expected_m6 = format!("T{tool_number} M6");
            if !nc.contains(&expected_m6) {
                return Err(StepError::Assertion(format!(
                    "{post_id}: missing ATC tool change '{expected_m6}'"
                )));
            }
        }
    }
    Ok(())
}

fn given_internal_and_external_thread_mill_ops(world: &mut BddWorld) -> Result<(), StepError> {
    let lib = default_starter_tool_library();
    let mut tm = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::ThreadMill { .. }))
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("starter tool library missing ThreadMill cutter".to_string())
        })?;
    let tm_dia = tm.geometry.cutting_diameter_mm();

    let cx = world.rng.f64_step("tm_cx_mm", 20.0, 40.0, 5.0);
    let cy = world.rng.f64_step("tm_cy_mm", 20.0, 40.0, 5.0);
    let pitch = *world
        .rng
        .pick("tm_pitch_mm", &[1.0_f64, 1.25_f64, 1.5_f64])
        .ok_or_else(|| StepError::Execution("failed to pick pitch".to_string()))?;
    let revs = world.rng.usize_range("tm_revs", 3, 5);
    // Keep tool pitch compatible if multi-form, or ensure single-point cutter handles any pitch.
    if let CutterGeometry::ThreadMill {
        pitch_mm,
        teeth_count,
        ..
    } = &mut tm.geometry
        && *teeth_count > 1
    {
        *pitch_mm = pitch;
    }

    let mut project = ProjectDocument::new("Thread Mill Post Project");
    let mut rough_tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .ok_or_else(|| {
            StepError::Execution("starter tool library missing FlatEndmill cutter".to_string())
        })?;
    rough_tool.id = chip_tools::ToolId("t_prep_flat_4mm".to_string());
    rough_tool.tool_number = 1;
    if let CutterGeometry::FlatEndmill {
        diameter_mm,
        flute_length_mm,
        shank_diameter_mm,
        ..
    } = &mut rough_tool.geometry
    {
        *diameter_mm = 4.0;
        *flute_length_mm = 22.0;
        *shank_diameter_mm = 4.0;
    }
    rough_tool.stickout_length_mm = 28.0;
    project.ensure_tool_embedded(&rough_tool);
    project.ensure_tool_embedded(&tm);
    let rough_preset_id = rough_tool.presets.first().map(|p| p.id.clone());
    let preset_id = tm.presets.first().map(|p| p.id.clone());

    let stock_cfg = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(120.0),
        height_z: ParamLength::from_mm(24.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::OffsetFromTop {
            top_allowance: ParamLength::from_mm(0.0),
        },
    };
    let mut setup_prep = Setup::new(
        "setup_prep",
        "Setup 0 - Prep Pilot & Boss",
        WorkOffsetSlot::G54,
    );
    setup_prep.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup_prep.stock = stock_cfg.clone();

    let mut setup = Setup::new("setup_1", "Setup 1 - Threads", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = stock_cfg;
    setup.carryover_from_setup_id = Some(setup_prep.id.clone());

    let int_major_d = (tm_dia + 5.0).max(11.0);
    let pilot_d = int_major_d - 1.05 * pitch;
    let ext_major_d = 10.0;
    let thread_depth = (revs as f64 + 1.0) * pitch;
    let prep_depth = thread_depth + 3.0;
    let int_x = cx - 35.0;
    let int_y = cy - 30.0;
    let ext_x = cx + 5.0;
    let ext_y = cy - 30.0;

    let mut sk_prep = SketchLayer::new("sk_prep", "Prep Pilot & Boss Clearance", "setup_prep");
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_pilot_hole".to_string(),
        name: "Pilot Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(int_x),
            ParamLength::from_mm(int_y),
            ParamLength::from_mm(pilot_d),
        ),
    });
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_boss_clear_outer".to_string(),
        name: "External Boss Clearance Outer".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d + 24.0),
        ),
    });
    sk_prep.entities.push(SketchEntityEntry {
        id: "e_boss_clear_island".to_string(),
        name: "External Boss Island".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d),
        ),
    });
    sk_prep.rebuild_regions(None);
    let prep_region_ids: Vec<String> = sk_prep.regions.iter().map(|r| r.id.clone()).collect();
    project.sketches.push(sk_prep);

    let mut op_prep = Operation::new(
        "op_prep_pockets",
        "Prep Pilot & Boss",
        OperationKind::Pocket2D,
    );
    op_prep.tool_id = Some(rough_tool.id.clone());
    op_prep.preset_id = rough_preset_id;
    for rid in prep_region_ids {
        op_prep
            .selections
            .push(GeometrySelectionItem::SketchRegion {
                sketch_id: "sk_prep".to_string(),
                region_id: rid,
            });
    }
    op_prep.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_prep.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -prep_depth);
    op_prep.passes.multiple_depths = true;
    op_prep.passes.max_stepdown = ParamLength::from_mm(3.0);
    op_prep.passes.stock_to_leave_radial = ParamLength::from_mm(0.0);
    op_prep.passes.stock_to_leave_axial = ParamLength::from_mm(0.0);
    setup_prep.operations = vec![op_prep];

    let mut sk = SketchLayer::new("sk_threads", "Thread Features", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "e_int_hole".to_string(),
        name: "Internal Thread Hole".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(int_x),
            ParamLength::from_mm(int_y),
            ParamLength::from_mm(int_major_d),
        ),
    });
    sk.entities.push(SketchEntityEntry {
        id: "e_ext_boss".to_string(),
        name: "External Thread Boss".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(ext_x),
            ParamLength::from_mm(ext_y),
            ParamLength::from_mm(ext_major_d),
        ),
    });
    sk.rebuild_regions(None);
    project.sketches.push(sk);

    let mut op_int = Operation::new(
        "op_tm_int",
        "Internal Helical Thread",
        OperationKind::ThreadMill,
    );
    op_int.tool_id = Some(tm.id.clone());
    op_int.preset_id = preset_id.clone();
    op_int.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_threads".to_string(),
        entity_id: "e_int_hole".to_string(),
        reverse: false,
        side_flip: false,
    });
    op_int.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_int.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -thread_depth);
    op_int.strategy = Some(chip_cam::StrategyParams::ThreadMill(
        chip_cam::ThreadMillParams {
            form: chip_cam::ThreadFormKind::InternalHole,
            handedness: chip_cam::ThreadHandedness::RightHand,
            cut_direction: chip_cam::ThreadCutDirection::Climb,
            major_diameter: ParamLength::from_mm(int_major_d),
            pitch: ParamLength::from_mm(pitch),
            ..Default::default()
        },
    ));

    let mut op_ext = Operation::new(
        "op_tm_ext",
        "External Helical Thread",
        OperationKind::ThreadMill,
    );
    op_ext.tool_id = Some(tm.id.clone());
    op_ext.preset_id = preset_id;
    op_ext.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_threads".to_string(),
        entity_id: "e_ext_boss".to_string(),
        reverse: false,
        side_flip: false,
    });
    op_ext.heights.top = chip_cam::HeightSpec::new(HeightReference::StockTop, 0.0);
    op_ext.heights.bottom = chip_cam::HeightSpec::new(HeightReference::StockTop, -thread_depth);
    op_ext.strategy = Some(chip_cam::StrategyParams::ThreadMill(
        chip_cam::ThreadMillParams {
            form: chip_cam::ThreadFormKind::ExternalBoss,
            handedness: chip_cam::ThreadHandedness::RightHand,
            cut_direction: chip_cam::ThreadCutDirection::Climb,
            major_diameter: ParamLength::from_mm(ext_major_d),
            pitch: ParamLength::from_mm(pitch),
            ..Default::default()
        },
    ));

    setup.operations = vec![op_int, op_ext];
    project.setups = vec![setup_prep, setup];

    world.project = Some(project);
    world.cad_doc = Some(CadDocument::empty());
    world.gui_domain_mig.thread_tool = Some(tm);
    world.gui_domain_mig.thread_pitch_mm = pitch;
    world.gui_domain_mig.thread_revs = revs;
    Ok(())
}

fn when_post_thread_mill_with_split_and_native_profiles(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::Execution("missing thread mill project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill CAD doc".to_string()))?;

    let gen_out = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: None,
        setup_filter: None,
        op_filter: None,
    })?;
    if !gen_out.is_ok() {
        return Err(StepError::Execution(format!(
            "thread mill generation failed: {:?}",
            gen_out.errors
        )));
    }

    let mut split_outputs = Vec::new();
    for post_id in ["grbl", "grblhal_atc"] {
        let mut profile = resolve_post_profile(post_id, None)
            .map_err(|e| StepError::Execution(format!("resolve {post_id} profile failed: {e}")))?;
        if profile.max_arc_sweep_deg > 90.0 {
            profile.max_arc_sweep_deg = 90.0;
            profile.is_builtin = false;
        }
        let files = world
            .driver
            .post_project_setup(DriverPostRequest {
                project: &project,
                setup_idx: 1,
                cad_doc: doc,
                cad_revision: world.cad_revision,
                cache: &world.toolpath_cache,
                model_bytes: None,
                post_profile: &profile,
                program_stem: "thread_mill_job",
            })?
            .map_err(|e| StepError::Execution(format!("post {post_id} failed: {e}")))?;
        split_outputs.push((post_id.to_string(), profile, files));
    }

    let linuxcnc = resolve_post_profile("linuxcnc", None)
        .map_err(|e| StepError::Execution(format!("resolve linuxcnc profile failed: {e}")))?;
    let lc_files = world
        .driver
        .post_project_setup(DriverPostRequest {
            project: &project,
            setup_idx: 1,
            cad_doc: doc,
            cad_revision: world.cad_revision,
            cache: &world.toolpath_cache,
            model_bytes: None,
            post_profile: &linuxcnc,
            program_stem: "thread_mill_job",
        })?
        .map_err(|e| StepError::Execution(format!("post linuxcnc failed: {e}")))?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.gui_domain_mig.thread_posted_split = split_outputs;
    world.gui_domain_mig.thread_posted_native = Some(("linuxcnc".to_string(), linuxcnc, lc_files));
    Ok(())
}

fn then_verify_thread_mill_helical_posting(world: &mut BddWorld) -> Result<(), StepError> {
    let tm = world
        .gui_domain_mig
        .thread_tool
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing thread mill tool".to_string()))?;
    let native = world
        .gui_domain_mig
        .thread_posted_native
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing native helical post output".to_string()))?;
    let min_unsplit_arcs = 2 * world.gui_domain_mig.thread_revs;
    verify_thread_mill_helical_post(
        &world.gui_domain_mig.thread_posted_split,
        native,
        min_unsplit_arcs,
        tm.tool_number,
    )
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// Rule 4 Negative Assertion Unit Tests (Zero unwrap/expect/unsafe)
// ════════════════════════════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use chip_cad::measure_pair;

    use super::*;

    #[test]
    fn negative_hover_control_verifiers_reject_shifted_or_misordered_buttons() {
        let base_op = OpHoverCapture {
            op_id: "op_1".to_string(),
            op_name: "Rough".to_string(),
            unhovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
            unhovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_trash: Rect::from_min_size(Pos2::new(252.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_dup: Rect::from_min_size(Pos2::new(276.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_eye: Rect::from_min_size(Pos2::new(300.0, 100.0), egui::vec2(16.0, 16.0)),
            hovered_chk: Rect::from_min_size(Pos2::new(324.0, 100.0), egui::vec2(16.0, 16.0)),
            count_after_first_click: 1,
            hidden_after_first_click: false,
            count_after_second_click: 1,
            hidden_after_second_click: true,
        };
        assert!(verify_operation_hover_controls(&base_op).is_ok());

        let mut shifted_eye = base_op.clone();
        shifted_eye.hovered_eye =
            Rect::from_min_size(Pos2::new(290.0, 100.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_operation_hover_controls(&shifted_eye),
            Err(StepError::Assertion(_))
        ));

        let mut trash_overlaps_eye = base_op;
        trash_overlaps_eye.hovered_trash =
            Rect::from_min_size(Pos2::new(302.0, 100.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_operation_hover_controls(&trash_overlaps_eye),
            Err(StepError::Assertion(_))
        ));

        let base_ks = KeepOutSetupHoverCapture {
            avoid_name: "Clamps".to_string(),
            setup1_name: "S1".to_string(),
            setup2_name: "S2".to_string(),
            unhovered_avoid_chk: Rect::from_min_size(
                Pos2::new(320.0, 50.0),
                egui::vec2(16.0, 16.0),
            ),
            hovered_avoid_trash: Rect::from_min_size(
                Pos2::new(270.0, 50.0),
                egui::vec2(16.0, 16.0),
            ),
            hovered_avoid_dup: Rect::from_min_size(Pos2::new(295.0, 50.0), egui::vec2(16.0, 16.0)),
            hovered_avoid_chk: Rect::from_min_size(Pos2::new(320.0, 50.0), egui::vec2(16.0, 16.0)),
            avoid_count_after_click: 1,
            avoid_suppressed_after_click: true,
            s1_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
            s1_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_trash: Rect::from_min_size(Pos2::new(270.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_top_view: Rect::from_min_size(Pos2::new(295.0, 80.0), egui::vec2(16.0, 16.0)),
            s2_generate: Rect::from_min_size(Pos2::new(320.0, 80.0), egui::vec2(16.0, 16.0)),
        };
        assert!(verify_keepout_and_setup_hover_controls(&base_ks).is_ok());

        let mut shifted_setup_gen = base_ks;
        shifted_setup_gen.s2_generate =
            Rect::from_min_size(Pos2::new(305.0, 80.0), egui::vec2(16.0, 16.0));
        assert!(matches!(
            verify_keepout_and_setup_hover_controls(&shifted_setup_gen),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_planar_measurement_verifiers_reject_wrong_gap_and_angle() {
        let p_top = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(1),
            point_wcs: DVec3::new(0.0, 0.0, 10.0),
            normal_wcs: DVec3::Z,
            z_wcs: 10.0,
            area_mm2: 100.0,
        };
        let p_bot = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(2),
            point_wcs: DVec3::new(0.0, 0.0, 2.0),
            normal_wcs: DVec3::Z,
            z_wcs: 2.0,
            area_mm2: 100.0,
        };
        let wrong_gap = measure_pair(&p_top, &p_bot);
        assert!(matches!(
            verify_parallel_plane_gap(&wrong_gap, 10.0, PARALLEL_GAP_TOL_MM),
            Err(StepError::Assertion(_))
        ));

        let rad30 = 30.0_f64.to_radians();
        let p_bevel = MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(3),
            point_wcs: DVec3::new(10.0, 0.0, 8.0),
            normal_wcs: DVec3::new(rad30.sin(), 0.0, rad30.cos()).normalize(),
            z_wcs: 8.0,
            area_mm2: 50.0,
        };
        let wrong_angle = measure_pair(&p_top, &p_bevel);
        assert!(matches!(
            verify_angled_planes_dihedral(&wrong_angle, 45.0, DIHEDRAL_ANGLE_TOL_DEG),
            Err(StepError::Assertion(_))
        ));
    }

    #[test]
    fn negative_imperial_step_and_thread_post_verifiers_reject_mismatches() {
        let mut doc = CadDocument::empty();
        doc.detected_unit = StepUnitKind::Millimeter;
        doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(50.8, 25.4, 12.7));
        assert!(matches!(
            verify_imperial_inch_bounds(&doc, [50.8, 25.4, 12.7], INCH_STEP_BOUND_TOL_MM),
            Err(StepError::Assertion(_))
        ));

        let Ok(profile) = resolve_post_profile("linuxcnc", None) else {
            panic!("linuxcnc profile must resolve");
        };
        let bad_native = (
            "linuxcnc".to_string(),
            profile.clone(),
            vec![PostOutputFile {
                filename: "bad.ngc".to_string(),
                content: "T9 M6\nG43 H9\nG3 X10 Y10 Z-1 I1 J0 F200\nM30\n".to_string(),
                tool_numbers: vec![9],
                operation_names: vec!["Thread".to_string()],
                est_time_sec: 1.0,
                line_count: 4,
                max_line_chars: 28,
                warnings: Vec::new(),
            }],
        );
        // Missing G2 external helical arc -> MUST fail!
        assert!(matches!(
            verify_thread_mill_helical_post(&[], &bad_native, 1, 9),
            Err(StepError::Assertion(_))
        ));
    }
}
