//! Headless interactive UI frame-pumping & modal/pane/gizmo driving hooks on [`ChipCutterApp`].
//!
//! Lets `chip-bdd` drive real `egui` widgets, modals, workspace panes, menus, toolbar, global
//! keyboard shortcuts, 3D gizmos, and viewport overlays without duplicating production UI code.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use chip_cad::{PartKey, PickTarget};
use chip_cam::{
    ReachAnalysisResult, SetupPartPlacement, SheetNestReport, StrategyParams, TabMarker3D,
};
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
        ViewportPickMode,
        command_palette::CommandPaletteState,
        gcode_preview::GCodePreviewPanelState,
        machine_manager::MachineManagerModalState,
        mesh_import_modal::MeshImportModalState,
        post_profile_inspector::PostProfileInspectorModalState,
        project_properties::ProjectPropertiesModalState,
        settings::SettingsSection,
        setup_inspector::SetupNestingFormState,
        tool_library::ToolLibraryModalState,
        vector_import_modal::VectorImportModalState,
        welcome_gallery::{WelcomeGalleryAction, show_welcome_view},
        workholding_wizards::FixturePlateWizardModalState,
        workholding_wizards::FlipJigWizardModalState,
        workholding_wizards::SoftJawWizardModalState,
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
        if !self.tab_manager.is_welcome_view() {
            self.sync_loaded_model_unit_override(&ctx);
            self.sync_loaded_model_transform();
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                if tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                ) {
                    tab.workers.cached_frame_geo = None;
                }
                match tab.workspace_mode {
                    WorkspaceMode::CamProject => tab.sim_panel.update_playback_and_shortcuts(&ctx),
                    WorkspaceMode::GCodeBackplot => {
                        tab.backplot.sim_panel.update_playback_and_shortcuts(&ctx);
                        tab.backplot.sync_active_line_from_scrubber();
                    }
                }
            }
            self.sync_viewport_scene_state();
        }
        self.draw_top_bars(ui);
        self.draw_bottom_status_bar(ui);
        self.show_primary_modals(&ctx);
        self.draw_central_workspace(ui, &ctx);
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

    /// Renders only the top menu bar, toolbar, and (when tabs are open) project tab bar onto `ui`.
    pub fn render_headless_top_bars(&mut self, ui: &mut egui::Ui) {
        self.draw_top_bars(ui);
    }

    /// Renders the embedded zero-tab Welcome View directly inside a full-screen [`egui::CentralPanel`]
    /// and dispatches any clicked action via [`Self::handle_welcome_action`].
    pub fn render_headless_welcome_view(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let tok = ThemeTokens::for_theme(self.theme);
        let mut welcome_action = None;
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(tok.app_bg))
            .show(ui, |ui| {
                welcome_action = show_welcome_view(ui, &mut self.session.prefs);
            });
        if let Some(act) = welcome_action {
            self.handle_welcome_action(act, &ctx);
        }
    }

    /// Programmatically triggers an embedded Welcome View action (`NewProject`, `OpenSample`, etc.).
    pub fn trigger_welcome_action_headless(
        &mut self,
        action: WelcomeGalleryAction,
        ctx: &egui::Context,
    ) {
        self.handle_welcome_action(action, ctx);
    }

    /// Clears all open tabs unconditionally (entering the zero-tab Welcome View) for headless tests.
    pub fn clear_all_tabs_headless(&mut self) {
        self.tab_manager.tabs.clear();
        self.tab_manager.active_tab_idx = None;
        self.tab_manager.pending_close = None;
        self.modals.show_unsaved_close = false;
        self.invalidate_viewport_for_tab_change();
    }

    /// Returns the number of currently open tabs with unsaved changes.
    #[must_use]
    pub fn dirty_tab_count(&self) -> usize {
        self.tab_manager
            .tabs
            .iter()
            .filter(|t| t.is_dirty())
            .count()
    }

    /// Polls all per-tab background jobs and embedded MCP server queues for one headless tick.
    pub fn poll_background_jobs_headless(&mut self, ctx: &egui::Context) {
        self.poll_background_jobs(ctx);
    }

    /// Returns the active tab's project directory (including unpacked `.chipz` extract dirs).
    #[must_use]
    pub fn active_project_dir_headless(&self) -> Option<&Path> {
        self.active_project_dir()
    }

    /// Renders a single [`WorkspacePane`] inside a full-screen [`egui::CentralPanel`] using the
    /// real [`PaneBehavior`] implementation (Inspector, Viewport3D, SimulationTimeline,
    /// GCodePreview, DiagnosticsLog, or CamBrowser).
    pub fn render_headless_single_pane(&mut self, ui: &mut egui::Ui, mut pane: WorkspacePane) {
        let ctx = ui.ctx().clone();
        self.poll_background_jobs(&ctx);
        if !self.tab_manager.is_welcome_view() {
            self.sync_loaded_model_transform();
            if let Some(tab) = self.tab_manager.active_tab_mut()
                && tab.assets.sync_active_setup_composed_model(
                    tab.doc_session.doc(),
                    tab.selection.active_setup_idx,
                )
            {
                tab.workers.cached_frame_geo = None;
            }
            self.sync_viewport_scene_state();
        }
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
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.inspector_focus = focus;
        }
    }

    pub fn set_selected_pick_target_headless(&mut self, target: Option<PickTarget>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.selected = target;
        }
    }

    pub fn set_operation_tab(&mut self, tab_kind: OperationTab) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.op_tab = tab_kind;
        }
    }

    pub fn operation_tab(&self) -> OperationTab {
        self.tab_manager
            .active_tab()
            .map_or(OperationTab::Tool, |t| t.selection.op_tab)
    }

    pub fn set_setup_tab(&mut self, tab_kind: SetupTab) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.setup_tab = tab_kind;
        }
    }

    pub fn setup_tab(&self) -> SetupTab {
        self.tab_manager
            .active_tab()
            .map_or(SetupTab::Wcs, |t| t.selection.setup_tab)
    }

    pub fn set_active_setup_idx(&mut self, setup_idx: usize) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.active_setup_idx = setup_idx;
        }
    }

    pub fn active_setup_idx(&self) -> usize {
        self.tab_manager
            .active_tab()
            .map_or(0, |t| t.selection.active_setup_idx)
    }

    pub fn focus_workspace_pane_headless(&mut self, pane: WorkspacePane) {
        focus_workspace_pane(&mut self.tree, pane);
    }

    pub fn set_selected_setup_part(&mut self, sel: Option<PartKey>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.selected_setup_part = sel;
        }
    }

    pub fn selected_setup_part(&self) -> Option<&PartKey> {
        self.tab_manager
            .active_tab()?
            .selection
            .selected_setup_part
            .as_ref()
    }

    pub fn set_selected_fixture_idx(&mut self, idx: Option<usize>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.selected_fixture_idx = idx;
        }
    }

    pub fn set_selected_sketch_entity_idx(&mut self, idx: Option<usize>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.selected_sketch_entity_idx = idx;
        }
    }

    pub fn set_sketch_snap_grid_mm(&mut self, grid_mm: Option<f64>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.sketch_snap_grid_mm = grid_mm;
        }
    }

    pub fn set_pick_mode(&mut self, mode: ViewportPickMode) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.pick_mode = mode;
        }
    }

    pub fn part_gizmo_state(&self) -> &PartTransformGizmoState {
        static EMPTY_GIZMO: std::sync::OnceLock<PartTransformGizmoState> =
            std::sync::OnceLock::new();
        self.tab_manager.active_tab().map_or_else(
            || EMPTY_GIZMO.get_or_init(PartTransformGizmoState::default),
            |t| &t.selection.part_gizmo,
        )
    }

    pub fn part_gizmo_state_mut(&mut self) -> &mut PartTransformGizmoState {
        &mut self.ensure_active_tab_mut().selection.part_gizmo
    }

    pub fn set_show_27pt_dots(&mut self, show: bool) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.overlay_prefs.show_27pt_dots = show;
        }
    }

    pub fn set_show_reach_heatmap(&mut self, show: bool) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.show_reach_heatmap = show;
        }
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
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            if let Some(v) = show_stock {
                tab.highlight.show_stock = v;
            }
            if let Some(v) = show_fixtures {
                tab.highlight.show_fixtures = v;
            }
            if let Some(v) = show_toolpaths {
                tab.highlight.show_toolpaths = v;
            }
            if let Some(v) = show_rapids {
                tab.highlight.show_rapids = v;
            }
            if let Some(v) = show_z_planes {
                tab.overlay_prefs.show_z_planes = v;
            }
        }
        self.sync_viewport_scene_state();
    }

    /// Sets or clears the live interactive holding-tab marker preview shown in the 3D viewport.
    pub fn set_preview_tab_marker_headless(&mut self, marker: Option<TabMarker3D>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.preview_tab_marker_wcs = marker;
        }
    }

    /// Sets the visibility of the active tab's `project.sketches[sketch_idx]` via
    /// [`ProjectCommand::UpdateSketchMetadata`] (recording atomic Undo while keeping clean ops
    /// `Clean`) and refreshes viewport state.
    pub fn set_sketch_visibility_headless(
        &mut self,
        sketch_idx: usize,
        visible: bool,
    ) -> Result<(), String> {
        let global_tools = self.global_tools.clone();
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.execute_command_with_context(
            chip_project::ProjectCommand::UpdateSketchMetadata {
                sketch_idx,
                name: None,
                visible: Some(visible),
                cut_depth_default: None,
                anchor: None,
                undo_label: Some("Toggle Sketch Visibility".to_string()),
                undo_coalesce_key: None,
            },
            Some(&global_tools),
        )
        .map_err(|e| e.to_string())?;
        tab.workers.cached_frame_geo = None;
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
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.part_gizmo.enabled = enabled;
            tab.selection.part_gizmo.mode = mode;
        }
        self.sync_viewport_scene_state();
    }

    /// Sets the active 3D Part Transform Gizmo pivot mode (`PartCenter`, `BottomCenter`,
    /// `WcsOrigin`) and refreshes viewport scene state.
    pub fn set_part_gizmo_pivot_headless(&mut self, pivot_mode: PartGizmoPivotMode) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.part_gizmo.pivot_mode = pivot_mode;
        }
        self.sync_viewport_scene_state();
    }

    /// Returns the currently synced 3D Part Transform Gizmo world-space pivot anchor, if visible.
    pub fn part_gizmo_pivot_world_headless(&self) -> Option<chip_math::DVec3> {
        self.tab_manager
            .active_tab()?
            .highlight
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
        let (setup_idx, part_key, start_pose) = {
            let tab = self
                .tab_manager
                .active_tab_mut()
                .ok_or_else(|| "no active project tab".to_string())?;
            tab.selection.part_gizmo.snap_enabled = true;
            tab.selection.part_gizmo.snap_linear_mm = snap_step_mm;

            let setup_idx = tab.selection.active_setup_idx;
            let part_key = tab
                .selection
                .selected_setup_part
                .clone()
                .or_else(|| {
                    tab.project()
                        .models
                        .first()
                        .map(|m| PartKey::whole_model(m.id.clone()))
                })
                .ok_or_else(|| "no part model in project".to_string())?;
            let start_pose = tab
                .project()
                .setups
                .get(setup_idx)
                .and_then(|s| {
                    s.part_placements
                        .iter()
                        .find(|p| p.matches_key(&part_key.model_id, part_key.body_index))
                        .map(|p| p.transform)
                })
                .unwrap_or(SetupModelTransform::IDENTITY);
            (setup_idx, part_key, start_pose)
        };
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
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return String::new();
        };
        let setup_idx = tab.selection.active_setup_idx;
        if let (Some(part_key), Some(start_ray)) = (
            tab.selection.selected_setup_part.clone().or_else(|| {
                tab.project()
                    .models
                    .first()
                    .map(|m| PartKey::whole_model(m.id.clone()))
            }),
            Ray3::new(DVec3::ZERO, DVec3::NEG_Z),
        ) {
            tab.selection.part_gizmo.active_drag = Some(PartGizmoDrag {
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
        tab.selection
            .part_gizmo
            .active_drag_delta()
            .map(|d| format_part_gizmo_drag_hud_text(&d, DisplayUnit::Millimeter))
            .unwrap_or_default()
    }

    /// Scrubs active stock simulation playback to normalized progress (`0.0..=1.0`) and resolves
    /// synchronous viewport stock/cutter visuals.
    pub fn scrub_sim_progress_headless(&mut self, progress_01: f64) -> bool {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return false;
        };
        let Some(total_sec) = tab
            .sim_panel
            .active_result
            .as_ref()
            .map(|r| r.timeline.total_time_sec)
        else {
            return false;
        };
        tab.sim_panel.show_simulation = true;
        tab.sim_panel.show_machined_stock = true;
        tab.sim_panel.show_cutter_assembly = true;
        tab.sim_panel.current_time_sec = total_sec * progress_01.clamp(0.0, 1.0);
        let setup_idx = tab.selection.active_setup_idx;
        let vis = tab
            .sim_panel
            .resolve_viewport_visuals_sync(tab.doc_session.doc(), setup_idx);
        tab.highlight.sim_active = vis.sim_active;
        tab.highlight.sim_stock_source = vis.stock;
        tab.highlight.sim_tool_mesh = vis.cutter;
        tab.highlight.sim_trail_limit = vis.trail_limit;
        tab.highlight.sim_rotary_deg = vis.rotary_deg;
        true
    }

    /// Attaches a shared headless [`chip_sim::GpuSimContext`] to all open tabs and stores it for
    /// future tabs when `gpu-compute` is compiled and a `wgpu` adapter is available.
    pub fn attach_shared_headless_gpu_sim_ctx(&mut self) -> bool {
        #[cfg(feature = "gpu-compute")]
        {
            if let Some(gpu_ctx) = chip_sim::GpuSimContext::shared_headless() {
                self.shared_gpu_ctx = Some(Arc::clone(&gpu_ctx));
                for tab in &mut self.tab_manager.tabs {
                    tab.sim_panel.set_gpu_context(Some(Arc::clone(&gpu_ctx)));
                }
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
            self.tab_manager.active_tab().is_some_and(|t| {
                matches!(
                    t.highlight.sim_stock_source,
                    Some(crate::viewport::SimStockRenderSource::GpuGrid { .. })
                )
            })
        }
        #[cfg(not(feature = "gpu-compute"))]
        {
            false
        }
    }

    pub fn install_reach_result_headless(&mut self, result: ReachAnalysisResult) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.workers.reach_result = Some(Arc::new(result));
            tab.highlight.show_reach_heatmap = true;
        }
    }

    // ── Modal Openers & Mutators ─────────────────────────────────────────────────────────────────

    pub fn open_tool_library_modal(&mut self) {
        self.modals.tool_library.open = true;
    }

    pub fn tool_library_modal_mut(&mut self) -> &mut ToolLibraryModalState {
        &mut self.modals.tool_library
    }

    pub fn open_machine_manager_modal(&mut self, select_id: Option<&str>) {
        let target = select_id.map(str::to_string).unwrap_or_else(|| {
            self.tab_manager.active_tab().map_or_else(
                || self.session.prefs.default_machine_id.clone(),
                |t| t.project().effective_machine_id().to_string(),
            )
        });
        self.modals
            .machine_manager
            .open_selecting(&self.machines, &target);
    }

    pub fn machine_manager_modal_mut(&mut self) -> &mut MachineManagerModalState {
        &mut self.modals.machine_manager
    }

    pub fn open_post_profile_inspector_modal(&mut self, select_id: Option<&str>) {
        self.open_post_profile_inspector(select_id);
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
        if let Some(tab) = self.tab_manager.active_tab() {
            let name = tab.project().project_name.clone();
            self.modals.project_properties.open_for_project(&name);
        }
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

    pub fn close_all_modals(&mut self) {
        self.modals.tool_library.open = false;
        self.modals.machine_manager.open = false;
        self.modals.post_profile_inspector.open = false;
        self.modals.machine_tool_swap.open = false;
        self.modals.project_properties.open = false;
        self.modals.settings.open = false;
        self.modals.mesh_import.open = false;
        self.modals.vector_import.open = false;
        self.modals.sample_gallery.open = false;
        self.modals.command_palette.open = false;
        self.modals.shortcut_cheatsheet.open = false;
        self.modals.about.open = false;
        self.modals.flip_jig_wizard.open = false;
        self.modals.fixture_plate_wizard.open = false;
        self.modals.soft_jaw_wizard.open = false;
        self.modals.show_unsaved_close = false;
        self.tab_manager.pending_close = None;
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
        self.tab_manager
            .active_tab()
            .map_or(&self.global_logs, |t| &t.logs)
    }

    pub fn logs_mut(&mut self) -> &mut Vec<String> {
        match self.tab_manager.active_tab_mut() {
            Some(tab) => &mut tab.logs,
            None => &mut self.global_logs,
        }
    }

    pub fn gcode_panel(&self) -> &GCodePreviewPanelState {
        static EMPTY_GCODE: std::sync::OnceLock<GCodePreviewPanelState> =
            std::sync::OnceLock::new();
        self.tab_manager.active_tab().map_or_else(
            || EMPTY_GCODE.get_or_init(GCodePreviewPanelState::default),
            |t| &t.gcode_panel,
        )
    }

    pub fn gcode_panel_mut(&mut self) -> &mut GCodePreviewPanelState {
        &mut self.ensure_active_tab_mut().gcode_panel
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
        self.tab_manager.active_tab().map_or(0, |t| t.undo_len())
    }

    pub fn redo_len(&self) -> usize {
        self.tab_manager.active_tab().map_or(0, |t| t.redo_len())
    }

    pub fn redo_headless(&mut self) -> bool {
        let before = self.redo_len();
        self.perform_redo();
        self.redo_len() < before
    }

    pub fn record_undo_snapshot(&mut self, label: &str) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit(label, None, project);
        }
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
        for tab in &mut self.tab_manager.tabs {
            tab.camera.mouse_preset = preset;
        }
        self.session.prefs.mouse_preset = preset;
    }

    /// Persists a synced snapshot of current desktop preferences (theme, units, layout shares,
    /// navigation, and toggles) strictly to caller-supplied `path` (never `$HOME/.config`).
    pub fn save_prefs_to_path_headless(&self, path: &Path) -> Result<(), String> {
        let mut snap = self.session.prefs.clone();
        snap.theme = self.theme;
        if let Some(tab) = self.tab_manager.active_tab() {
            snap.mouse_preset = tab.camera.mouse_preset;
            snap.orbit_mode = tab.camera.orbit_mode;
            snap.orthographic = tab.camera.projection.is_orthographic();
        }
        snap.layout_shares = extract_workspace_shares(&self.tree);
        save_prefs_to_path(&snap, path)
    }

    /// Returns the currently highlighted 1-based G-code line in standalone Backplot Mode, if any.
    pub fn backplot_active_gcode_line(&self) -> Option<usize> {
        self.tab_manager.active_tab()?.backplot.active_line
    }

    // ── Read-Only Pattern, Sheet Nesting, & Shared-Tab Inspection Helpers (`p47-m5`/`p47-m6`) ──

    /// Read-only access to the active tab's per-setup pattern & 2D sheet nesting UI form state.
    #[must_use]
    pub fn setup_nesting_ui_state(&self, setup_idx: usize) -> Option<&SetupNestingFormState> {
        let tab = self.tab_manager.active_tab()?;
        let setup = tab.project().setups.get(setup_idx)?;
        tab.selection.nesting_ui.for_setup(&setup.id)
    }

    /// Read-only access to the last [`SheetNestReport`] stored in the active tab for `setup_idx`.
    #[must_use]
    pub fn last_sheet_nest_report(&self, setup_idx: usize) -> Option<&SheetNestReport> {
        self.setup_nesting_ui_state(setup_idx)?
            .last_nest_report
            .as_ref()
    }

    /// Returns the formatted utilization + overflow status summary rendered in the Setup Inspector
    /// for the active tab's `setup_idx`, if a sheet nest report is present.
    #[must_use]
    pub fn last_sheet_nest_status_text(&self, setup_idx: usize) -> Option<String> {
        self.setup_nesting_ui_state(setup_idx)?
            .last_nest_status_text()
    }

    /// Read-only snapshot of explicit `part_placements` on the active tab's `setup_idx`.
    #[must_use]
    pub fn setup_part_placements_snapshot(&self, setup_idx: usize) -> Vec<SetupPartPlacement> {
        self.tab_manager
            .active_tab()
            .and_then(|tab| tab.project().setups.get(setup_idx))
            .map(|setup| setup.part_placements.clone())
            .unwrap_or_default()
    }

    /// Read-only inspection of `(tabs.enabled, tabs.shared_tabs, shared_tab_max_gap_mm)` on a
    /// `Contour2D` operation in the active tab.
    #[must_use]
    pub fn contour_shared_tabs_state(
        &self,
        setup_idx: usize,
        op_idx: usize,
    ) -> Option<(bool, bool, Option<f64>)> {
        let op = self
            .tab_manager
            .active_tab()?
            .project()
            .setups
            .get(setup_idx)?
            .operations
            .get(op_idx)?;
        match op.strategy.as_ref() {
            Some(StrategyParams::Contour2D(c)) => Some((
                c.tabs.enabled,
                c.tabs.shared_tabs,
                c.tabs.shared_tab_max_gap_mm.as_ref().map(|v| v.value_mm),
            )),
            _ => None,
        }
    }

    /// Returns `(total_tab_markers, shared_bridge_count)` for the generated toolpath of
    /// `(setup_idx, op_idx)` in the active tab (checks cached toolpaths and viewport highlight).
    #[must_use]
    pub fn operation_tab_markers_summary(&self, setup_idx: usize, op_idx: usize) -> (usize, usize) {
        let Some(tab) = self.tab_manager.active_tab() else {
            return (0, 0);
        };
        let Some(op) = tab
            .project()
            .setups
            .get(setup_idx)
            .and_then(|s| s.operations.get(op_idx))
        else {
            return (0, 0);
        };
        let cad_rev = tab.effective_cad_arc().map_or(0, |(_, rev)| rev);
        if let Some((_, tp)) =
            tab.toolpath_cache
                .get_for_operation(tab.project(), setup_idx, op_idx, cad_rev)
        {
            let total = tp.tab_markers_wcs.len();
            let shared = tp
                .tab_markers_wcs
                .iter()
                .filter(|m| m.is_shared_bridge)
                .count();
            return (total, shared);
        }
        if let Some(entry) = tab.highlight.toolpaths.iter().find(|e| e.op_id == op.id) {
            let total = entry.toolpath.tab_markers_wcs.len();
            let shared = entry
                .toolpath
                .tab_markers_wcs
                .iter()
                .filter(|m| m.is_shared_bridge)
                .count();
            return (total, shared);
        }
        (0, 0)
    }

    // ── Read-Only Tapered Cutter 2D Schematic, 3D Mesh, & Backplot Override Inspection Helpers ──

    /// Read-only access to the currently selected [`chip_tools::Tool`] in the Tool Library modal.
    #[must_use]
    pub fn selected_tool_library_tool(&self) -> Option<&chip_tools::Tool> {
        self.global_tools
            .tools
            .get(self.modals.tool_library.selected_tool_idx)
    }

    /// Returns the canonical 2D schematic revolved half-profile stations (`mm`) for the currently
    /// selected tool in the Tool Library modal.
    #[must_use]
    pub fn selected_tool_schematic_profile_mm(&self) -> Option<Vec<chip_tools::ProfileStation>> {
        let tool = self.selected_tool_library_tool()?;
        Some(crate::panels::tool_library::canonical_2d_schematic_stations_mm(tool))
    }

    /// Builds the canonical 3D viewport cutter assembly mesh for the currently selected tool in
    /// the Tool Library modal.
    #[must_use]
    pub fn selected_tool_viewport_mesh(&self, radial_slices: u32) -> Option<crate::SimToolMesh> {
        let tool = self.selected_tool_library_tool()?;
        Some(crate::build_cutter_assembly_mesh(
            tool,
            radial_slices,
            false,
        ))
    }

    /// Read-only access to an explicit per-`T#` tool override binding in the active tab's
    /// standalone G-code Backplot session.
    #[must_use]
    pub fn backplot_tool_override(
        &self,
        tool_number: u32,
    ) -> Option<&chip_project::BackplotToolBinding> {
        self.tab_manager
            .active_tab()?
            .backplot
            .tool_overrides
            .get(&tool_number)
    }

    /// Returns the effective [`chip_tools::Tool`] currently shown in the Backplot Inspector for
    /// `tool_number` (preferring any active explicit override over the last resolved report).
    #[must_use]
    pub fn backplot_effective_tool(&self, tool_number: u32) -> Option<chip_tools::Tool> {
        let bp = &self.tab_manager.active_tab()?.backplot;
        if let Some(binding) = bp.tool_overrides.get(&tool_number) {
            return Some(binding.into_tool(tool_number));
        }
        bp.last_report
            .as_ref()?
            .resolved_tools
            .get(&tool_number)
            .map(|r| r.tool.clone())
    }
}
