//! Headless interactive UI frame-pumping & modal/pane/gizmo driving hooks on [`ChipCutterApp`].
//!
//! Lets `chip-bdd` drive real `egui` widgets, modals, workspace panes, menus, toolbar, global
//! keyboard shortcuts, 3D gizmos, and viewport overlays without duplicating production UI code.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::PartKey;
use chip_cam::{ReachAnalysisResult, TabMarker3D};
use chip_machines::MachineDefinition;
use chip_math::Ray3;
use chip_tools::ToolLibrary;

use crate::{
    app::{
        ChipCutterApp, WorkspaceMode, pane_behavior::PaneBehavior,
        viewport_controller::SketchAuthorInteractionInput,
    },
    camera::MousePreset,
    layout::{
        WorkspaceLayoutShares, WorkspacePane, create_workspace_tree_with_shares,
        extract_workspace_shares, focus_workspace_pane,
    },
    panels::{
        FixturePlaceKind, InspectorFocus, OperationTab, SetupTab, SketchAuthorTool,
        ViewportPickMode, command_palette::CommandPaletteState,
        gcode_preview::GCodePreviewPanelState, machine_manager::MachineManagerModalState,
        mesh_import_modal::MeshImportModalState,
        post_profile_inspector::PostProfileInspectorModalState,
        project_properties::ProjectPropertiesModalState, settings::SettingsSection,
        tool_library::ToolLibraryModalState, vector_import_modal::VectorImportModalState,
        welcome_gallery::WelcomeModalState, workholding_wizards::FixturePlateWizardModalState,
        workholding_wizards::FlipJigWizardModalState, workholding_wizards::SoftJawWizardModalState,
    },
    prefs::{UserPreferences, save_prefs_to_path},
    theme::{AppTheme, ThemeTokens},
    viewport::gizmos::{PartGizmoMode, PartGizmoPivotMode, PartTransformGizmoState},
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

    /// Selectively updates viewport layer visibility toggles (matching viewport HUD checkboxes).
    pub fn set_viewport_visibility_headless(
        &mut self,
        show_stock: Option<bool>,
        show_fixtures: Option<bool>,
        show_toolpaths: Option<bool>,
        show_rapids: Option<bool>,
        show_z_planes: Option<bool>,
    ) {
        if let Some(v) = show_stock {
            self.highlight.show_stock = v;
        }
        if let Some(v) = show_fixtures {
            self.highlight.show_fixtures = v;
        }
        if let Some(v) = show_toolpaths {
            self.highlight.show_toolpaths = v;
        }
        if let Some(v) = show_rapids {
            self.highlight.show_rapids = v;
        }
        if let Some(v) = show_z_planes {
            self.overlay_prefs.show_z_planes = v;
        }
        self.sync_viewport_scene_state();
    }

    /// Sets or clears the live interactive holding-tab marker preview shown in the 3D viewport.
    pub fn set_preview_tab_marker_headless(&mut self, marker: Option<TabMarker3D>) {
        self.highlight.preview_tab_marker_wcs = marker;
    }

    /// Sets the visibility of `self.project.sketches[sketch_idx]` and refreshes viewport state.
    pub fn set_sketch_visibility_headless(
        &mut self,
        sketch_idx: usize,
        visible: bool,
    ) -> Result<(), String> {
        let Some(sk) = self.project.sketches.get_mut(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        sk.visible = visible;
        self.workers.cached_frame_geo = None;
        self.sync_viewport_scene_state();
        Ok(())
    }

    /// Enables/disables the 3D Part Transform Gizmo and sets its active handle mode (`Translate` /
    /// `Rotate`), auto-selecting the sole/first included part when enabled, and refreshing
    /// viewport scene state.
    pub fn set_part_gizmo_mode_headless(&mut self, enabled: bool, mode: PartGizmoMode) {
        if enabled {
            let _ = self.ensure_gizmo_part_selected();
        }
        self.selection.part_gizmo.enabled = enabled;
        self.selection.part_gizmo.mode = mode;
        self.sync_viewport_scene_state();
    }

    /// Sets the active 3D Part Transform Gizmo pivot mode (`PartCenter`, `BottomCenter`,
    /// `WcsOrigin`) and refreshes viewport scene state.
    pub fn set_part_gizmo_pivot_headless(&mut self, pivot_mode: PartGizmoPivotMode) {
        self.selection.part_gizmo.pivot_mode = pivot_mode;
        self.sync_viewport_scene_state();
    }

    /// Returns the currently synced 3D Part Transform Gizmo world-space pivot anchor, if visible.
    pub fn part_gizmo_pivot_world_headless(&self) -> Option<chip_math::DVec3> {
        self.highlight
            .part_transform_gizmo
            .as_ref()
            .map(|v| v.pivot_world)
    }

    /// Evaluates snapped axial (`TranslateX`) and planar (`TranslateXZ`, `TranslateYZ`) gizmo
    /// handle drags on the active setup part, records a single atomic Undo snapshot, and applies
    /// the final pose. Returns `(pre, post_axial, post_xz, post_yz)`.
    pub fn p46_drag_gizmo_handles_headless(
        &mut self,
        snap_step_mm: f64,
    ) -> Result<[[f64; 3]; 4], String> {
        use crate::GizmoHandle;
        use crate::viewport::gizmos::evaluate_gizmo_drag_with_delta;
        use chip_cad::PartKey;
        use chip_cam::SetupModelTransform;
        use chip_math::{DVec3, Ray3};

        self.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
        self.selection.part_gizmo.snap_enabled = true;
        self.selection.part_gizmo.snap_linear_mm = snap_step_mm;

        let setup_idx = self.selection.active_setup_idx;
        let part_key = self
            .selection
            .selected_setup_part
            .clone()
            .or_else(|| {
                self.project
                    .models
                    .first()
                    .map(|m| PartKey::whole_model(m.id.clone()))
            })
            .ok_or_else(|| "no part model in project".to_string())?;
        let start_pose = self
            .project
            .setups
            .get(setup_idx)
            .and_then(|s| {
                s.part_placements
                    .iter()
                    .find(|p| p.matches_key(&part_key.model_id, part_key.body_index))
                    .map(|p| p.transform)
            })
            .unwrap_or(SetupModelTransform::IDENTITY);
        let pre = start_pose.translate_mm;
        let pivot = self
            .part_gizmo_pivot_world_headless()
            .unwrap_or(DVec3::ZERO);

        self.record_undo_snapshot("Move Part with 3D Gizmo");

        let mk_ray = |o: DVec3, d: DVec3| Ray3::new(o, d).ok_or_else(|| "invalid ray".to_string());
        let start_ray = mk_ray(pivot + DVec3::new(0.0, 0.0, 50.0), DVec3::NEG_Z)?;
        let axial_ray = mk_ray(
            pivot + DVec3::new(snap_step_mm * 2.3, 0.0, 50.0),
            DVec3::NEG_Z,
        )?;
        let (axial_pose, _) = evaluate_gizmo_drag_with_delta(
            start_pose,
            pivot,
            GizmoHandle::TranslateX,
            &start_ray,
            &axial_ray,
            Some(snap_step_mm),
            None,
        );

        let xz_start = mk_ray(pivot + DVec3::new(0.0, 50.0, 0.0), DVec3::NEG_Y)?;
        let xz_end = mk_ray(
            pivot + DVec3::new(snap_step_mm * 1.4, 50.0, snap_step_mm * 1.7),
            DVec3::NEG_Y,
        )?;
        let (xz_pose, _) = evaluate_gizmo_drag_with_delta(
            axial_pose,
            pivot,
            GizmoHandle::TranslateXZ,
            &xz_start,
            &xz_end,
            Some(snap_step_mm),
            None,
        );

        let yz_start = mk_ray(pivot + DVec3::new(50.0, 0.0, 0.0), DVec3::NEG_X)?;
        let yz_end = mk_ray(
            pivot + DVec3::new(50.0, snap_step_mm * 1.8, snap_step_mm * 0.9),
            DVec3::NEG_X,
        )?;
        let (yz_pose, _) = evaluate_gizmo_drag_with_delta(
            xz_pose,
            pivot,
            GizmoHandle::TranslateYZ,
            &yz_start,
            &yz_end,
            Some(snap_step_mm),
            None,
        );

        self.set_setup_part_pose_headless(
            setup_idx,
            &part_key.model_id,
            part_key.body_index,
            None,
            Some(yz_pose),
        )?;
        Ok([
            pre,
            axial_pose.translate_mm,
            xz_pose.translate_mm,
            yz_pose.translate_mm,
        ])
    }

    /// Activates the 3D gizmo with a live planar `TranslateXZ` drag state so offscreen capture
    /// renders axial, planar, and rotation handles alongside the live HUD delta readout.
    /// Returns the formatted HUD readout string.
    pub fn p46_prepare_gizmo_hud_capture_headless(&mut self) -> String {
        use crate::GizmoHandle;
        use crate::viewport::gizmos::PartGizmoDrag;
        use crate::viewport::overlays::format_part_gizmo_drag_hud_text;
        use chip_cad::PartKey;
        use chip_cam::SetupModelTransform;
        use chip_math::{DVec3, DisplayUnit, Ray3};

        self.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
        let pivot = self
            .part_gizmo_pivot_world_headless()
            .unwrap_or(DVec3::ZERO);
        let setup_idx = self.selection.active_setup_idx;
        if let (Some(part_key), Some(start_ray)) = (
            self.selection.selected_setup_part.clone().or_else(|| {
                self.project
                    .models
                    .first()
                    .map(|m| PartKey::whole_model(m.id.clone()))
            }),
            Ray3::new(DVec3::ZERO, DVec3::NEG_Z),
        ) {
            self.selection.part_gizmo.active_drag = Some(PartGizmoDrag {
                setup_idx,
                part_key,
                handle: GizmoHandle::TranslateXZ,
                pivot_world: pivot,
                start_pose: SetupModelTransform::IDENTITY,
                start_ray,
                current_pose: SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [5.0, 0.0, 3.0]),
                drag_angle_deg: 0.0,
            });
        }
        self.selection
            .part_gizmo
            .active_drag_delta()
            .map(|d| format_part_gizmo_drag_hud_text(&d, DisplayUnit::Millimeter))
            .unwrap_or_default()
    }

    /// Scrubs active stock simulation playback to normalized progress (`0.0..=1.0`) and resolves
    /// synchronous viewport stock/cutter visuals.
    pub fn scrub_sim_progress_headless(&mut self, progress_01: f64) -> bool {
        let Some(total_sec) = self
            .sim_panel
            .active_result
            .as_ref()
            .map(|r| r.timeline.total_time_sec)
        else {
            return false;
        };
        self.sim_panel.show_simulation = true;
        self.sim_panel.show_machined_stock = true;
        self.sim_panel.show_cutter_assembly = true;
        self.sim_panel.current_time_sec = total_sec * progress_01.clamp(0.0, 1.0);
        let setup_idx = self.selection.active_setup_idx;
        let vis = self
            .sim_panel
            .resolve_viewport_visuals_sync(&self.project, setup_idx);
        self.highlight.sim_active = vis.sim_active;
        self.highlight.sim_stock_source = vis.stock;
        self.highlight.sim_tool_mesh = vis.cutter;
        self.highlight.sim_trail_limit = vis.trail_limit;
        self.highlight.sim_rotary_deg = vis.rotary_deg;
        true
    }

    /// Attaches a shared headless [`chip_sim::GpuSimContext`] to the simulation panel when
    /// `gpu-compute` is compiled and a `wgpu` adapter is available. Returns `true` if attached.
    pub fn attach_shared_headless_gpu_sim_ctx(&mut self) -> bool {
        #[cfg(feature = "gpu-compute")]
        {
            if let Some(gpu_ctx) = chip_sim::GpuSimContext::shared_headless() {
                self.sim_panel.set_gpu_context(Some(gpu_ctx));
                return true;
            }
        }
        false
    }

    /// Returns `true` when the active viewport highlight state is rendering a direct GPU-resident
    /// simulated stock grid (`SimStockRenderSource::GpuGrid`).
    #[must_use]
    pub fn is_gpu_direct_stock_active(&self) -> bool {
        #[cfg(feature = "gpu-compute")]
        {
            matches!(
                self.highlight.sim_stock_source,
                Some(crate::viewport::SimStockRenderSource::GpuGrid { .. })
            )
        }
        #[cfg(not(feature = "gpu-compute"))]
        {
            false
        }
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

    /// Drives the real interactive fixture placement viewport handler (`placement_modes.rs`).
    pub fn trigger_fixture_place_click_headless(
        &mut self,
        setup_idx: usize,
        kind: FixturePlaceKind,
        ray: Ray3,
        primary_click: bool,
        right_click: bool,
    ) {
        self.handle_fixture_place_viewport_interaction(
            setup_idx,
            kind,
            &ray,
            primary_click,
            right_click,
        );
    }

    /// Returns the active normalized [`WorkspaceLayoutShares`] extracted from the dock tree.
    pub fn workspace_layout_shares(&self) -> WorkspaceLayoutShares {
        extract_workspace_shares(&self.tree)
    }

    /// Rebuilds the dock tree using `shares` (used by layout-reset tests to perturb proportions).
    pub fn set_workspace_layout_shares_headless(&mut self, shares: WorkspaceLayoutShares) {
        self.tree = create_workspace_tree_with_shares(shares);
    }

    /// Records a file path in the session's recent-files list without writing `$HOME/.config`.
    pub fn record_recent_file_headless(&mut self, path: &Path) {
        self.session.prefs.push_recent_file(path);
    }

    /// Switches the active 3D viewport mouse navigation preset and mirrors it into session prefs.
    pub fn set_mouse_preset_headless(&mut self, preset: MousePreset) {
        self.camera.mouse_preset = preset;
        self.session.prefs.mouse_preset = preset;
    }

    /// Persists a synced snapshot of current desktop preferences (theme, units, layout shares,
    /// navigation, and toggles) strictly to caller-supplied `path` (never `$HOME/.config`).
    pub fn save_prefs_to_path_headless(&self, path: &Path) -> Result<(), String> {
        let mut snap = self.session.prefs.clone();
        snap.theme = self.theme;
        snap.mouse_preset = self.camera.mouse_preset;
        snap.orbit_mode = self.camera.orbit_mode;
        snap.orthographic = self.camera.projection.is_orthographic();
        snap.layout_shares = extract_workspace_shares(&self.tree);
        save_prefs_to_path(&snap, path)
    }

    /// Returns the currently highlighted 1-based G-code line in standalone Backplot Mode, if any.
    pub fn backplot_active_gcode_line(&self) -> Option<usize> {
        self.backplot.active_line
    }
}
