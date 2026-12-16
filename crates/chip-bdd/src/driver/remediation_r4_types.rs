//! Driver-neutral request & observation DTOs for Wave 2.5 Remediation `p45-r4`
//! (`app_shell_menus_and_picking.feature`, `workholding_wizards_and_sketch_editor.feature`,
//! `settings_machine_gcode_and_simulation_ui.feature`).

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::GuiViewportRenderStats,
    steps::params::{GuiWorkholdingWizard, SimHeatmapVisualMode},
};

/// Single-dispatch request enum executed by [`crate::driver::BddDriver::gui_r4_execute`].
#[derive(Debug, Clone)]
pub enum GuiR4Request {
    // Feature 1: app_shell_menus_and_picking.feature
    MenusAndCommands,
    DockPanesAndDiagnostics,
    AsyncLoaderAndErrors,
    ViewportPickingAndGizmos,
    ExtendedMcpControls {
        session_id: String,
        auth_token: Option<String>,
    },
    WelcomeAndSampleGallery,
    // Feature 2: workholding_wizards_and_sketch_editor.feature
    WorkholdingWizard(GuiWorkholdingWizard),
    SketchEditorAllEntities,
    ImportModalsPreview,
    // Feature 3: settings_machine_gcode_and_simulation_ui.feature
    SettingsAllSections,
    MachineManagerCrud,
    GcodePreviewAndSafetyGates,
    SimulationUiControls,
    SimHeatmapVisual(SimHeatmapVisualMode),
    ViewportExtendedModes,
}

/// Strongly-typed observation outcome returned by [`crate::driver::BddDriver::gui_r4_execute`].
#[derive(Debug, Clone)]
pub enum GuiR4Outcome {
    MenusAndCommands(GuiR4MenusCommandsCapture),
    DockPanesAndDiagnostics(GuiR4DockPanesCapture),
    AsyncLoaderAndErrors(GuiR4AsyncLoaderCapture),
    ViewportPickingAndGizmos(GuiR4ViewportPickingCapture),
    ExtendedMcpControls(GuiR4ExtendedMcpCapture),
    WelcomeAndSampleGallery(GuiR4WelcomeGalleryCapture),
    WorkholdingWizard(GuiR4WorkholdingWizardCapture),
    SketchEditorAllEntities(GuiR4SketchEditorCapture),
    ImportModalsPreview(GuiR4ImportModalsCapture),
    SettingsAllSections(GuiR4SettingsCapture),
    MachineManagerCrud(GuiR4MachineManagerCapture),
    GcodePreviewAndSafetyGates(GuiR4GcodePreviewCapture),
    SimulationUiControls(GuiR4SimulationUiCapture),
    SimHeatmapVisual(GuiR4SimHeatmapCapture),
    ViewportExtendedModes(GuiR4ViewportExtendedCapture),
}

// ── Feature 1 Captures ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct GuiR4MenusCommandsCapture {
    pub menus_opened_count: usize,
    pub setup_added_via_menu: bool,
    pub sketch_added_via_menu: bool,
    pub ops_added_via_commands: usize,
    pub op_duplicated_and_reordered: bool,
    pub op_deleted_and_undone: bool,
    pub validation_logged: bool,
    pub view_toggles_applied: bool,
    pub units_switched_to_inch_and_back: bool,
    pub theme_toggled: bool,
    pub project_properties_renamed: bool,
    pub project_material_updated: bool,
    pub unsaved_close_prompt_shown: bool,
    pub workspace_frames_audited: usize,
    pub exotic_glyph_violations: Vec<String>,
    pub project_props_stability: Option<ModalStabilityReport>,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4DockPanesCapture {
    pub panes_rendered_count: usize,
    pub inspector_modes_rendered: usize,
    pub viewport_overlays_rendered: bool,
    pub diagnostics_table_rendered: bool,
    pub machinability_fix_applied: bool,
    pub activity_log_has_entries: bool,
    pub backplot_panes_rendered: bool,
    pub workspace_frames_audited: usize,
    pub max_height_drift_px: f32,
    pub exotic_glyph_violations: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4AsyncLoaderCapture {
    pub step_disk_loaded: bool,
    pub step_face_count: usize,
    pub second_part_added: bool,
    pub mesh_bytes_loaded: bool,
    pub mesh_unit_reloaded: bool,
    pub project_saved_and_reloaded: bool,
    pub chipz_bundle_unpacked: bool,
    pub step_reloaded_associatively: bool,
    pub missing_file_error_reported: bool,
    pub corrupt_mesh_error_reported: bool,
    pub malformed_project_error_logged: bool,
    pub invalid_builtin_uri_error_reported: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4ViewportPickingCapture {
    pub inspected_entity_selected: bool,
    pub wcs_z_and_x_picked: bool,
    pub wcs_xy_plane_and_edge_picked: bool,
    pub wcs_origin_feature_picked: bool,
    pub op_planar_face_toggled: bool,
    pub op_closed_loop_toggled: bool,
    pub op_open_chain_added: bool,
    pub op_cylindrical_hole_toggled: bool,
    pub sketch_host_face_created_and_rebound: bool,
    pub keepout_geometry_picked: bool,
    pub sketch_click_selected_region: bool,
    pub manual_tab_placed_and_removed: bool,
    pub measure_hover_and_pair_applied: bool,
    pub gizmo_handle_hovered_and_dragged: bool,
    pub exotic_glyph_violations: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4ExtendedMcpCapture {
    pub focus_kinds_succeeded: usize,
    pub visibility_heatmaps_toggled: bool,
    pub camera_explicit_eye_and_ortho_ok: bool,
    pub select_model_and_part_ok: bool,
    pub backplot_opened_and_passed: bool,
    pub invalid_tool_errors_rejected: usize,
    pub expected_invalid_tool_errors: usize,
    pub workspace_restored_to_cam_mode: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4WelcomeGalleryCapture {
    pub welcome_stability: Option<ModalStabilityReport>,
    pub gallery_stability: Option<ModalStabilityReport>,
    pub welcome_rendered_recent_file: bool,
    pub gallery_categories_visited: usize,
    pub gallery_search_filtered_cards: bool,
    pub sample_loaded_into_workspace: bool,
    pub loaded_sample_setup_count: usize,
}

// ── Feature 2 Captures ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct GuiR4WorkholdingWizardCapture {
    pub wizard: GuiWorkholdingWizard,
    pub modal_stability: Option<ModalStabilityReport>,
    pub preview_banner_rendered: bool,
    pub setups_before: usize,
    pub setups_after_apply: usize,
    pub setups_after_undo: usize,
    pub fixtures_or_sketches_added: bool,
    pub modal_closed_on_apply: bool,
}

impl Default for GuiR4WorkholdingWizardCapture {
    fn default() -> Self {
        Self {
            wizard: GuiWorkholdingWizard::DowelFlip,
            modal_stability: None,
            preview_banner_rendered: false,
            setups_before: 0,
            setups_after_apply: 0,
            setups_after_undo: 0,
            fixtures_or_sketches_added: false,
            modal_closed_on_apply: false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4SketchEditorCapture {
    pub entity_kinds_rendered: usize,
    pub text_typography_modes_rendered: usize,
    pub snap_grid_toggled: bool,
    pub construction_role_toggled: bool,
    pub sub_layer_edited: bool,
    pub quick_primitives_added: usize,
    pub quick_ops_created: usize,
    pub look_at_sketch_triggered: bool,
    pub regions_rebuilt_non_empty: bool,
    pub frames_audited: usize,
    pub exotic_glyph_violations: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4ImportModalsCapture {
    pub vector_modal_stability: Option<ModalStabilityReport>,
    pub mesh_modal_stability: Option<ModalStabilityReport>,
    pub vector_layers_previewed: bool,
    pub vector_imported_sketch_count: usize,
    pub mesh_units_and_up_axis_previewed: bool,
    pub mesh_imported_triangle_count: usize,
}

// ── Feature 3 Captures ───────────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct GuiR4SettingsCapture {
    pub modal_stability: Option<ModalStabilityReport>,
    pub sections_visited: usize,
    pub theme_switched: bool,
    pub units_switched: bool,
    pub mouse_preset_and_projection_switched: bool,
    pub sim_engine_and_skinning_switched: bool,
    pub default_machine_switched: bool,
    pub mcp_scopes_and_token_rendered: bool,
    pub mcp_read_only_toggled: bool,
    pub mcp_save_settings_triggered: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4MachineManagerCapture {
    pub modal_stability: Option<ModalStabilityReport>,
    pub tabs_visited: usize,
    pub search_filtered_machines: bool,
    pub cloned_custom_machine_id: Option<String>,
    pub edited_travel_and_spindle: bool,
    pub edited_rotary_and_tools_tab: bool,
    pub applied_as_project_and_default: bool,
    pub deleted_custom_machine: bool,
    pub machine_count_restored: bool,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4GcodePreviewCapture {
    pub pane_frames_audited: usize,
    pub split_file_count: usize,
    pub file_tab_switched: bool,
    pub post_profile_switched: bool,
    pub unverified_safety_gate_stability: Option<ModalStabilityReport>,
    pub crash_safety_gate_stability: Option<ModalStabilityReport>,
    pub post_inspector_action_emitted: bool,
    pub backplot_gcode_viewer_rendered: bool,
    pub exotic_glyph_violations: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4SimulationUiCapture {
    pub pane_frames_audited: usize,
    pub transport_start_and_end_worked: bool,
    pub transport_step_forward_back_worked: bool,
    pub transport_next_op_and_tool_worked: bool,
    pub play_pause_advanced_time: bool,
    pub speed_multiplier_changed: bool,
    pub scrub_distance_mode_toggled: bool,
    pub tolerances_customized_and_reset: bool,
    pub metrology_and_finish_cards_rendered: bool,
    pub multi_setup_summary_rendered: bool,
    pub exotic_glyph_violations: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct GuiR4SimHeatmapCapture {
    pub mode: SimHeatmapVisualMode,
    pub legend_rendered_title: String,
    pub legend_summary_line: String,
    pub offscreen_stats: GuiViewportRenderStats,
    pub pane_frames_audited: usize,
    pub exotic_glyph_violations: Vec<String>,
}

impl Default for GuiR4SimHeatmapCapture {
    fn default() -> Self {
        Self {
            mode: SimHeatmapVisualMode::ErrorDeviation,
            legend_rendered_title: String::new(),
            legend_summary_line: String::new(),
            offscreen_stats: GuiViewportRenderStats::default(),
            pane_frames_audited: 0,
            exotic_glyph_violations: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct GuiR4ViewportExtendedCapture {
    pub daylight_ghost_stats: GuiViewportRenderStats,
    pub fixture_plate_grid_stats: GuiViewportRenderStats,
    pub rotary_sector_stats: GuiViewportRenderStats,
    pub gizmo_hover_drag_sketch_stats: GuiViewportRenderStats,
    pub probed_pin_callout_rendered: bool,
    pub sketch_snap_badge_rendered: bool,
    pub exotic_glyph_violations: Vec<String>,
}
