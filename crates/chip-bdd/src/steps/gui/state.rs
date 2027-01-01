//! Scenario state and capture structs carried on [`crate::world::BddWorld`] for GUI,
//! Project Browser, session guard, and 3D viewport BDD scenarios.

use std::path::PathBuf;

use chip_cad::{FaceId, MeasurementResult};
use chip_cam::{HeightReference, OperationStatus};
use chip_gui::{
    ExpressionInput,
    app::ChipCutterApp,
    panels::{
        InspectorFocus, ViewportPickMode,
        machine_tool_swap::{MachineToolSwapCommit, MachineToolSwapModalState},
    },
};
use chip_machines::MachineDefinition;
use chip_math::EvalContext;
use chip_project::{MachineToolSwapPlan, MachineToolSwapSummary, ProjectDocument, UndoHistory};
use chip_tools::ToolId;
use egui::Rect;

use crate::builders::gui_harness::HeadlessBrowser;

/// Maximum permitted horizontal shift (`px`) for stationary Project Browser hover controls.
pub const MAX_CONTROL_HOVER_SHIFT_PX: f32 = 0.5;

/// Recorded outcome of clicking a single Project Browser item row.
#[derive(Debug, Clone)]
pub struct BrowserSelectObservation {
    pub label: String,
    pub expected_focus: InspectorFocus,
    pub actual_focus: InspectorFocus,
    pub expected_inspector_text: String,
    pub inspector_texts: Vec<String>,
}

/// Recorded outcome of drag-and-drop reordering and cross-section drop checks.
#[derive(Debug, Default)]
pub struct DragReorderObservations {
    pub setup_order_after: Vec<String>,
    pub expected_setup_order: Vec<String>,
    pub setup_focus_after: Option<InspectorFocus>,
    pub expected_setup_focus: Option<InspectorFocus>,
    pub carryover_op_dirty: bool,
    pub op_order_after: Vec<String>,
    pub expected_op_order: Vec<String>,
    pub rest_op_dirty: bool,
    pub sketch_order_after: Vec<String>,
    pub expected_sketch_order: Vec<String>,
    pub sketch_focus_after: Option<InspectorFocus>,
    pub avoid_order_after: Vec<String>,
    pub expected_avoid_order: Vec<String>,
    pub avoid_focus_after: Option<InspectorFocus>,
    pub fixture_order_after: Vec<String>,
    pub expected_fixture_order: Vec<String>,
    pub fixture_sel_after: Option<usize>,
    pub cross_section_slots: Vec<(&'static str, Option<usize>)>,
}

#[derive(Default, Clone)]
pub struct BrowserGeneratedNames {
    pub project_name: String,
    pub model_filename: String,
    pub sketch_name: String,
    pub avoid_name: String,
    pub setup_name: String,
    pub fixture_name: String,
    pub op_name: String,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContextMenuUndoTarget {
    KeepOutSuppress,
    DuplicateSetup,
    ToolSync,
    DuplicateFixture,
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
    pub last_action: Option<ContextMenuUndoTarget>,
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
    pub suffix: u32,
    pub edit_count: usize,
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

/// Consolidated GUI, Project Browser, session, and viewport state carried on [`crate::world::BddWorld`].
#[derive(Default)]
pub struct GuiState {
    // Project Browser selection -> inspector focus
    pub browser_names: BrowserGeneratedNames,
    pub browser_observations: Vec<BrowserSelectObservation>,

    // Drag-and-drop reordering & cross-section rejection
    pub drag_obs: DragReorderObservations,

    // Undo/Redo document history
    pub history: Option<UndoHistory>,
    pub history_snaps: Vec<ProjectDocument>,
    pub history_checks: Vec<(String, bool)>,
    pub history_can_redo_after_branch: bool,
    pub history_redo_label_after_branch: Option<String>,
    pub history_undo_branch_restored: bool,

    // Formula expression input & units
    pub expr_eval_ctx: Option<EvalContext>,
    pub expr_egui_ctx: Option<egui::Context>,
    pub expr_widget: Option<ExpressionInput>,
    pub expr_time: f64,
    pub expr_mixed_formula: String,
    pub expr_mixed_expected_mm: f64,
    pub expr_mixed_actual_mm: f64,
    pub expr_var_formula: String,
    pub expr_var_expected_mm: f64,
    pub expr_var_actual_mm: f64,
    pub expr_invalid_formula: String,
    pub expr_invalid_eval_failed: bool,
    pub expr_value_after_invalid_mm: f64,
    pub expr_text_after_invalid: Option<String>,

    // Machine switch tool swap
    pub swap_source_machine: Option<MachineDefinition>,
    pub swap_target_machine: Option<MachineDefinition>,
    pub swap_original_tool_ids: Vec<ToolId>,
    pub swap_plan: Option<MachineToolSwapPlan>,
    pub swap_modal: Option<MachineToolSwapModalState>,
    pub swap_egui_ctx: Option<egui::Context>,
    pub swap_time: f64,
    pub swap_confirm_rect: Option<Rect>,
    pub swap_history: Option<UndoHistory>,
    pub swap_commit: Option<MachineToolSwapCommit>,
    pub swap_summary: Option<MachineToolSwapSummary>,
    pub swap_post_machine_id: Option<String>,
    pub swap_post_op_tool_ids: Vec<Option<ToolId>>,
    pub swap_post_ops_all_dirty: bool,
    pub swap_post_remaining_tool_ids: Vec<ToolId>,
    pub swap_after_undo_machine_id: Option<String>,
    pub swap_after_undo_op_tool_ids: Vec<Option<ToolId>>,

    // 3D viewport picking for cutting targets & keep-out targets
    pub vp_app: Option<ChipCutterApp>,
    pub vp_plate_dims: [f64; 3],
    pub vp_target_hole_xyr: (f64, f64, f64),
    pub vp_clear_planar_xy: (f64, f64),
    pub vp_picked_cut_face: Option<FaceId>,
    pub vp_picked_cut_bore: Option<FaceId>,
    pub vp_picked_op_avoid_face: Option<FaceId>,
    pub vp_picked_shared_avoid_bore: Option<FaceId>,

    // GUI Browser Hover, Inline Rename & Context Menus
    pub browser: Option<HeadlessBrowser>,
    pub op_hover: Option<OpHoverCapture>,
    pub keepout_setup_hover: Option<KeepOutSetupHoverCapture>,
    pub rename_capture: Option<InlineRenameCapture>,
    pub menu_capture: Option<ContextMenuCapture>,

    // GUI Session Guard, Missing Model Recovery, Viewport Measure
    pub app: Option<ChipCutterApp>,
    pub app_ctx: Option<egui::Context>,
    pub session_guard: Option<SessionGuardCapture>,
    pub missing_model: Option<MissingModelCapture>,
    pub vp_measure: Option<ViewportMeasureCapture>,
    pub workspace_polish: super::WorkspacePolishCapture,
    pub mcp_agent_status: super::McpAgentStatusCapture,
    pub model_inspector_scope: super::ModelInspectorScopeCapture,
    pub pocket_inspector: super::PocketInspectorParityCapture,
    pub inspectors_modals: super::GuiInspectorsModalsCapture,
    pub workspace_gizmos: super::GuiWorkspaceGizmosCapture,
    pub formula_p45: super::formula_functions::FormulaFunctionsP45State,
    pub mcp_bridge: super::mcp_bridge::McpBridgeWorkflowCapture,
    pub viewport_capture: super::viewport_capture::ViewportCaptureStateP45,
    pub desktop_ux: super::desktop_ux::DesktopUxP45State,
    pub inspector_coverage: super::inspector_coverage::InspectorsR3P45State,
    pub shell_panels_r4: super::shell_panels_coverage::ShellPanelsR4State,
    pub machine_post_tabs: super::machine_post_editor_tabs::MachinePostTabsCapture,
    pub diagram_and_machine_tabs:
        super::machine_tab_and_diagram_clarity::MachineTabAndDiagramClarityCapture,
    pub tool_library_tabs: super::tool_library_editor_tabs::ToolLibraryTabsCapture,
    pub dedicated_backplot_tabs: super::dedicated_backplot_tabs::DedicatedBackplotTabsCapture,
    pub op_inspector_visuals: super::operation_inspector_visuals::OperationInspectorVisualsCapture,
}

impl GuiState {
    /// Returns `true` if any live `ChipCutterApp`, `egui::Context`, headless browser, or
    /// interactive GUI capture handle is populated on this world (disqualifying pure-data
    /// [`crate::prefix_cache::PrefixSnapshot`] capture).
    #[must_use]
    pub fn has_non_cloneable_state(&self) -> bool {
        self.app.is_some()
            || self.app_ctx.is_some()
            || self.vp_app.is_some()
            || self.browser.is_some()
            || self.expr_egui_ctx.is_some()
            || self.swap_egui_ctx.is_some()
            || self.history.is_some()
            || !self.history_snaps.is_empty()
            || !self.browser_observations.is_empty()
            || self.session_guard.is_some()
            || self.missing_model.is_some()
            || self.vp_measure.is_some()
            || self.op_hover.is_some()
            || self.keepout_setup_hover.is_some()
            || self.rename_capture.is_some()
            || self.menu_capture.is_some()
    }
}
