//! Headless interactive UI frame-pumping & modal/pane/gizmo driving hooks on [`ChipCutterApp`].
//!
//! Lets `chip-bdd` drive real `egui` widgets, modals, workspace panes, menus, toolbar, global
//! keyboard shortcuts, 3D gizmos, and viewport overlays without duplicating production UI code.

use std::{path::PathBuf, sync::Arc};

use chip_cad::PartKey;
use chip_cam::ReachAnalysisResult;
use chip_machines::MachineDefinition;
use chip_math::Ray3;
use chip_tools::ToolLibrary;

use crate::{
    app::{
        ChipCutterApp, WorkspaceMode, pane_behavior::PaneBehavior,
        viewport_controller::SketchAuthorInteractionInput,
    },
    layout::{WorkspacePane, focus_workspace_pane},
    panels::{
        InspectorFocus, OperationTab, SetupTab, SketchAuthorTool, ViewportPickMode,
        command_palette::CommandPaletteState, gcode_preview::GCodePreviewPanelState,
        machine_manager::MachineManagerModalState, mesh_import_modal::MeshImportModalState,
        post_profile_inspector::PostProfileInspectorModalState,
        project_properties::ProjectPropertiesModalState, settings::SettingsSection,
        tool_library::ToolLibraryModalState, vector_import_modal::VectorImportModalState,
        welcome_gallery::WelcomeModalState, workholding_wizards::FixturePlateWizardModalState,
        workholding_wizards::FlipJigWizardModalState, workholding_wizards::SoftJawWizardModalState,
    },
    prefs::UserPreferences,
    theme::{AppTheme, ThemeTokens},
    viewport::gizmos::PartTransformGizmoState,
};

impl ChipCutterApp {
    /// Executes one full headless desktop workspace frame (polling jobs, syncing scene state,
    /// rendering top menus/toolbar, bottom status bar, primary modals, tiled workspace panes,
    /// overlay modals, and unsaved-close prompt) without requiring an `eframe::Frame`.
    pub fn render_headless_workspace_frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.poll_background_jobs(&ctx);
        self.sync_loaded_model_unit_override(&ctx);
        self.sync_loaded_model_transform();
        if self
            .assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx)
        {
            self.workers.cached_frame_geo = None;
        }
        match self.workspace_mode {
            WorkspaceMode::CamProject => self.sim_panel.update_playback_and_shortcuts(&ctx),
            WorkspaceMode::GCodeBackplot => {
                self.backplot.sim_panel.update_playback_and_shortcuts(&ctx);
                self.backplot.sync_active_line_from_scrubber();
            }
        }
        self.sync_viewport_scene_state();
        self.draw_top_bars(ui);
        self.draw_bottom_status_bar(ui);
        self.show_primary_modals(&ctx);

        let tok = ThemeTokens::for_theme(self.theme);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tok.app_bg))
            .show(ui, |ui| {
                let mut tree = std::mem::replace(
                    &mut self.tree,
                    egui_tiles::Tree::empty(egui::Id::unique("placeholder")),
                );
                let mut behavior = PaneBehavior { app: self };
                tree.ui(&mut behavior, ui);
                self.tree = tree;
            });

        self.show_overlay_modals(&ctx);
        self.show_unsaved_close_prompt(&ctx);
    }

    /// Renders all open primary and overlay modals onto `ctx` without drawing the full workspace.
    pub fn render_headless_modals_frame(&mut self, ctx: &egui::Context) {
        self.poll_background_jobs(ctx);
        self.show_primary_modals(ctx);
        self.show_overlay_modals(ctx);
        self.show_unsaved_close_prompt(ctx);
    }

    /// Renders only the top menu bar and toolbar onto `ui`.
    pub fn render_headless_top_bars(&mut self, ui: &mut egui::Ui) {
        self.draw_top_bars(ui);
    }

    /// Renders a single [`WorkspacePane`] inside a full-screen [`egui::CentralPanel`] using the
    /// real [`PaneBehavior`] implementation (Inspector, Viewport3D, SimulationTimeline,
    /// GCodePreview, DiagnosticsLog, or CamBrowser).
    pub fn render_headless_single_pane(&mut self, ui: &mut egui::Ui, mut pane: WorkspacePane) {
        let ctx = ui.ctx().clone();
        self.poll_background_jobs(&ctx);
        self.sync_loaded_model_transform();
        if self
            .assets
            .sync_active_setup_composed_model(&self.project, self.selection.active_setup_idx)
        {
            self.workers.cached_frame_geo = None;
        }
        self.sync_viewport_scene_state();
        let tok = ThemeTokens::for_theme(self.theme);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tok.app_bg))
            .show(ui, |ui| {
                let mut behavior = PaneBehavior { app: self };
                let _ = egui_tiles::Behavior::pane_ui(
                    &mut behavior,
                    ui,
                    egui_tiles::TileId::from_u64(1),
                    &mut pane,
                );
            });
    }

    // ── Focus, Tab, Selection & Workspace Pane Controls ──────────────────────────────────────────

    pub fn set_inspector_focus(&mut self, focus: InspectorFocus) {
        self.selection.inspector_focus = focus;
    }

    pub fn set_operation_tab(&mut self, tab: OperationTab) {
        self.selection.op_tab = tab;
    }

    pub fn operation_tab(&self) -> OperationTab {
        self.selection.op_tab
    }

    pub fn set_setup_tab(&mut self, tab: SetupTab) {
        self.selection.setup_tab = tab;
    }

    pub fn setup_tab(&self) -> SetupTab {
        self.selection.setup_tab
    }

    pub fn set_active_setup_idx(&mut self, setup_idx: usize) {
        self.selection.active_setup_idx = setup_idx;
    }

    pub fn active_setup_idx(&self) -> usize {
        self.selection.active_setup_idx
    }

    pub fn focus_workspace_pane_headless(&mut self, pane: WorkspacePane) {
        focus_workspace_pane(&mut self.tree, pane);
    }

    pub fn set_selected_setup_part(&mut self, sel: Option<PartKey>) {
        self.selection.selected_setup_part = sel;
    }

    pub fn selected_setup_part(&self) -> Option<&PartKey> {
        self.selection.selected_setup_part.as_ref()
    }

    pub fn set_selected_fixture_idx(&mut self, idx: Option<usize>) {
        self.selection.selected_fixture_idx = idx;
    }

    pub fn set_selected_sketch_entity_idx(&mut self, idx: Option<usize>) {
        self.selection.selected_sketch_entity_idx = idx;
    }

    pub fn set_sketch_snap_grid_mm(&mut self, grid_mm: Option<f64>) {
        self.selection.sketch_snap_grid_mm = grid_mm;
    }

    pub fn set_pick_mode(&mut self, mode: ViewportPickMode) {
        self.selection.pick_mode = mode;
    }

    pub fn part_gizmo_state(&self) -> &PartTransformGizmoState {
        &self.selection.part_gizmo
    }

    pub fn part_gizmo_state_mut(&mut self) -> &mut PartTransformGizmoState {
        &mut self.selection.part_gizmo
    }

    pub fn set_show_27pt_dots(&mut self, show: bool) {
        self.overlay_prefs.show_27pt_dots = show;
    }

    pub fn set_show_reach_heatmap(&mut self, show: bool) {
        self.highlight.show_reach_heatmap = show;
    }

    pub fn install_reach_result_headless(&mut self, result: ReachAnalysisResult) {
        self.workers.reach_result = Some(Arc::new(result));
        self.highlight.show_reach_heatmap = true;
    }

    // ── Modal Openers & Mutators ─────────────────────────────────────────────────────────────────

    pub fn open_tool_library_modal(&mut self) {
        self.modals.tool_library.open = true;
    }

    pub fn tool_library_modal_mut(&mut self) -> &mut ToolLibraryModalState {
        &mut self.modals.tool_library
    }

    pub fn open_machine_manager_modal(&mut self, select_id: Option<&str>) {
        let target = select_id
            .map(str::to_string)
            .unwrap_or_else(|| self.project.effective_machine_id().to_string());
        self.modals
            .machine_manager
            .open_selecting(&self.machines, &target);
    }

    pub fn machine_manager_modal_mut(&mut self) -> &mut MachineManagerModalState {
        &mut self.modals.machine_manager
    }

    pub fn open_post_profile_inspector_modal(&mut self, select_id: Option<&str>) {
        self.gcode_panel.ensure_profiles_loaded(None);
        let target = select_id.map(str::to_string).unwrap_or_else(|| {
            self.project
                .setups
                .get(self.selection.active_setup_idx)
                .map_or_else(|| "grbl".to_string(), |s| s.post_profile.clone())
        });
        self.modals
            .post_profile_inspector
            .open_selecting(self.gcode_panel.available_profiles(), &target);
    }

    pub fn post_profile_inspector_modal_mut(&mut self) -> &mut PostProfileInspectorModalState {
        &mut self.modals.post_profile_inspector
    }

    pub fn open_settings_modal(&mut self, section: SettingsSection) {
        self.modals.settings.open = true;
        self.modals.settings.active_section = section;
    }

    pub fn set_settings_modal_section(&mut self, section: SettingsSection) {
        self.modals.settings.active_section = section;
    }

    pub fn is_settings_modal_open(&self) -> bool {
        self.modals.settings.open
    }

    pub fn open_project_properties_modal(&mut self) {
        self.modals
            .project_properties
            .open_for_project(&self.project.project_name);
    }

    pub fn project_properties_modal_mut(&mut self) -> &mut ProjectPropertiesModalState {
        &mut self.modals.project_properties
    }

    pub fn open_flip_jig_wizard_modal(&mut self, setup_idx: usize) {
        self.modals.flip_jig_wizard.open_for_setup(setup_idx);
    }

    pub fn flip_jig_wizard_modal_mut(&mut self) -> &mut FlipJigWizardModalState {
        &mut self.modals.flip_jig_wizard
    }

    pub fn open_fixture_plate_wizard_modal(&mut self, setup_idx: usize) {
        self.modals.fixture_plate_wizard.open_for_setup(setup_idx);
    }

    pub fn fixture_plate_wizard_modal_mut(&mut self) -> &mut FixturePlateWizardModalState {
        &mut self.modals.fixture_plate_wizard
    }

    pub fn open_soft_jaw_wizard_modal(&mut self, setup_idx: usize) {
        self.modals.soft_jaw_wizard.open_for_setup(setup_idx);
    }

    pub fn soft_jaw_wizard_modal_mut(&mut self) -> &mut SoftJawWizardModalState {
        &mut self.modals.soft_jaw_wizard
    }

    pub fn open_mesh_import_modal(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path {
            self.modals.mesh_import.load_from_disk_path(p);
        }
        self.modals.mesh_import.open = true;
    }

    pub fn mesh_import_modal_mut(&mut self) -> &mut MeshImportModalState {
        &mut self.modals.mesh_import
    }

    pub fn open_vector_import_modal(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path {
            self.modals.vector_import.load_from_disk_path(p);
        }
        self.modals.vector_import.open = true;
    }

    pub fn vector_import_modal_mut(&mut self) -> &mut VectorImportModalState {
        &mut self.modals.vector_import
    }

    pub fn open_command_palette_modal(&mut self) {
        self.modals.command_palette.open_fresh();
    }

    pub fn command_palette_modal_mut(&mut self) -> &mut CommandPaletteState {
        &mut self.modals.command_palette
    }

    pub fn open_shortcuts_cheatsheet_modal(&mut self) {
        self.modals.shortcut_cheatsheet.open = true;
    }

    pub fn is_shortcuts_cheatsheet_open(&self) -> bool {
        self.modals.shortcut_cheatsheet.open
    }

    pub fn open_about_modal(&mut self) {
        self.modals.about.open = true;
    }

    pub fn is_about_modal_open(&self) -> bool {
        self.modals.about.open
    }

    pub fn open_welcome_modal(&mut self) {
        self.modals.welcome.open = true;
    }

    pub fn welcome_modal_mut(&mut self) -> &mut WelcomeModalState {
        &mut self.modals.welcome
    }

    pub fn close_all_modals(&mut self) {
        self.modals.tool_library.open = false;
        self.modals.machine_manager.open = false;
        self.modals.post_profile_inspector.open = false;
        self.modals.machine_tool_swap.open = false;
        self.modals.project_properties.open = false;
        self.modals.settings.open = false;
        self.modals.mesh_import.open = false;
        self.modals.vector_import.open = false;
        self.modals.welcome.open = false;
        self.modals.sample_gallery.open = false;
        self.modals.command_palette.open = false;
        self.modals.shortcut_cheatsheet.open = false;
        self.modals.about.open = false;
        self.modals.flip_jig_wizard.open = false;
        self.modals.fixture_plate_wizard.open = false;
        self.modals.soft_jaw_wizard.open = false;
        self.modals.show_unsaved_close = false;
    }

    // ── App State Inspection & Viewport Interaction Helpers ──────────────────────────────────────

    pub fn active_theme(&self) -> AppTheme {
        self.theme
    }

    pub fn prefs(&self) -> &UserPreferences {
        &self.session.prefs
    }

    pub fn prefs_mut(&mut self) -> &mut UserPreferences {
        &mut self.session.prefs
    }

    pub fn logs(&self) -> &[String] {
        &self.logs
    }

    pub fn logs_mut(&mut self) -> &mut Vec<String> {
        &mut self.logs
    }

    pub fn gcode_panel(&self) -> &GCodePreviewPanelState {
        &self.gcode_panel
    }

    pub fn gcode_panel_mut(&mut self) -> &mut GCodePreviewPanelState {
        &mut self.gcode_panel
    }

    pub fn machines(&self) -> &[MachineDefinition] {
        &self.machines
    }

    pub fn machines_mut(&mut self) -> &mut Vec<MachineDefinition> {
        &mut self.machines
    }

    pub fn global_tools(&self) -> &ToolLibrary {
        &self.global_tools
    }

    pub fn global_tools_mut(&mut self) -> &mut ToolLibrary {
        &mut self.global_tools
    }

    pub fn undo_len(&self) -> usize {
        self.history.undo_len()
    }

    pub fn redo_len(&self) -> usize {
        self.history.redo_len()
    }

    pub fn redo_headless(&mut self) -> bool {
        let before = self.history.redo_len();
        self.perform_redo();
        self.history.redo_len() < before
    }

    pub fn record_undo_snapshot(&mut self, label: &str) {
        self.history.record_before_edit(label, None, &self.project);
    }

    /// Drives the real interactive 2D sketch viewport click handler (`sketch_authoring.rs`).
    pub fn trigger_sketch_author_click_headless(
        &mut self,
        sketch_idx: usize,
        tool: SketchAuthorTool,
        ray: Ray3,
        mm_per_px: f64,
        primary_click: bool,
        right_click: bool,
    ) {
        self.handle_sketch_author_viewport_interaction(SketchAuthorInteractionInput {
            sketch_idx,
            tool,
            ray,
            mm_per_px,
            primary_click,
            right_click,
        });
    }

    /// Drives the real manual holding-tab viewport click handler (`placement_modes.rs`).
    pub fn trigger_manual_tab_click_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        ray: Ray3,
        mm_per_px: f64,
        primary_click: bool,
        right_click: bool,
    ) {
        self.handle_manual_tab_viewport_interaction(
            setup_idx,
            op_idx,
            &ray,
            mm_per_px,
            primary_click,
            right_click,
        );
    }
}
