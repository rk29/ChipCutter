//! Focused headless UI/loader/viewport observation helpers on [`ChipCutterApp`] for Wave 2.5
//! Remediation `p45-r4`.
//!
//! Every entry point drives real production `app/loader`, `app/backplot`, `app/viewport_controller`,
//! and `app/modals` code paths without bypassing `egui` rendering or mutating `$HOME/.config`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use chip_cad::{MeasureSnapTarget, MeasurementResult, MeshUnitKind, ModelTransform};
use chip_demos::SampleId;
use chip_math::{ArcPolyline2D, DVec2, DVec3, RigidFrame3};

use crate::{
    app::{ChipCutterApp, WorkspaceMode, loader::LoadPurpose},
    panels::{AlignEdgeTarget, GeometryPickTarget},
    viewport::gizmos::{PartGizmoMode, part_transform::GizmoHandle},
};

impl ChipCutterApp {
    /// Starts an asynchronous disk STEP/mesh file load via the production background worker.
    pub fn spawn_step_file_load_headless(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.spawn_step_file_load(path, ctx.clone());
    }

    /// Starts an asynchronous disk model append (`LoadPurpose::AddPartModel`) via the production
    /// background worker.
    pub fn spawn_add_part_model_file_load_headless(&mut self, path: PathBuf, ctx: &egui::Context) {
        self.spawn_model_file_load_with_options(
            path,
            None,
            LoadPurpose::AddPartModel { explicit_id: None },
            ctx.clone(),
        );
    }

    /// Starts an asynchronous in-memory mesh import via the production background worker.
    pub fn spawn_mesh_bytes_load_headless(
        &mut self,
        source_name: String,
        raw_bytes: Vec<u8>,
        source_path: Option<PathBuf>,
        unit_override: Option<MeshUnitKind>,
        initial_transform: ModelTransform,
        ctx: &egui::Context,
    ) {
        self.spawn_mesh_bytes_load(
            source_name,
            raw_bytes,
            source_path,
            unit_override,
            initial_transform,
            ctx.clone(),
        );
    }

    /// Starts an asynchronous mesh unit reload via the production background worker.
    pub fn spawn_mesh_unit_reload_headless(
        &mut self,
        source_name: String,
        raw_bytes: Vec<u8>,
        source_path: Option<PathBuf>,
        unit_override: Option<MeshUnitKind>,
        ctx: &egui::Context,
    ) {
        self.spawn_mesh_unit_reload_from_bytes(
            source_name,
            raw_bytes,
            source_path,
            unit_override,
            ctx.clone(),
        );
    }

    /// Starts an asynchronous built-in sample asset load via the production background worker.
    pub fn spawn_builtin_model_load_headless(&mut self, builtin_uri: String, ctx: &egui::Context) {
        self.spawn_builtin_model_load(
            builtin_uri,
            None,
            LoadPurpose::FreshImport {
                update_model_entry: false,
            },
            ctx.clone(),
        );
    }

    /// Triggers an asynchronous reload of the active on-disk STEP model via `reload_active_step_model`.
    pub fn reload_active_step_headless(&mut self, ctx: &egui::Context) {
        self.reload_active_step_model(ctx);
    }

    /// Unpacks a `.chipz` portable bundle on disk via the production async loader path.
    pub fn open_chipz_async_headless(&mut self, archive_path: &Path, ctx: &egui::Context) {
        self.load_chipz_from_disk(archive_path, ctx.clone());
    }

    /// Opens any supported path (`.chip.toml`, `.chipz`, `.step`, `.stl`, `.nc`, etc.) via
    /// the production `open_any_path` dispatcher.
    pub fn open_any_path_headless(&mut self, path: &Path, ctx: &egui::Context) {
        self.open_any_path(path, ctx.clone());
    }

    /// Returns the most recent asynchronous model-load error banner text, if any.
    #[must_use]
    pub fn last_load_error(&self) -> Option<&str> {
        self.tab_manager
            .active_tab()
            .and_then(|t| t.workers.last_load_error.as_deref())
    }

    /// Returns `true` while a background CAD/mesh load worker is still in flight.
    #[must_use]
    pub fn is_loading_in_flight(&self) -> bool {
        self.tab_manager
            .active_tab()
            .is_some_and(|t| t.workers.loading_in_flight)
    }

    /// Sets the active geometry pick sub-target (`CuttingArea` vs `AvoidKeepOut`).
    pub fn set_geometry_pick_target_headless(&mut self, target: GeometryPickTarget) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.geometry_pick_target = target;
        }
    }

    /// Sets or clears the actively edited shared keep-out region ID for viewport picking.
    pub fn set_editing_shared_avoid_headless(&mut self, avoid_id: Option<String>) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.editing_shared_avoid_id = avoid_id;
        }
    }

    /// Sets translucent Ghost Part mode in the 3D viewport and syncs scene state.
    pub fn set_ghost_part_headless(&mut self, ghost: bool) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.ghost_part = ghost;
        }
        self.sync_viewport_scene_state();
    }

    /// Refreshes 3D viewport highlight/gizmo/overlay state immediately.
    pub fn sync_viewport_scene_state_headless(&mut self) {
        self.sync_viewport_scene_state();
    }

    /// Configures a hovered and/or active 3D Part Transform Gizmo handle state and refreshes
    /// viewport highlight state so offscreen rendering captures handle highlights cleanly.
    pub fn set_part_gizmo_highlight_headless(
        &mut self,
        enabled: bool,
        mode: PartGizmoMode,
        hovered: Option<GizmoHandle>,
    ) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.part_gizmo.enabled = enabled;
            tab.selection.part_gizmo.mode = mode;
            tab.selection.part_gizmo.hovered_handle = hovered;
        }
        self.sync_viewport_scene_state();
    }

    /// Installs a transient 2D sketch snap badge and preview polyline on the active viewport
    /// highlight state for offscreen rendering verification.
    pub fn set_sketch_preview_overlay_headless(
        &mut self,
        polys: Vec<(RigidFrame3, ArcPolyline2D)>,
        snap_marker: Option<(DVec3, &'static str, DVec2)>,
    ) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.sketch_preview_polys = polys;
            tab.highlight.sketch_snap_marker = snap_marker;
        }
    }

    /// Opens inline G-code text in standalone Backplot Mode using the real background worker.
    pub fn open_gcode_backplot_text_headless(
        &mut self,
        source_label: String,
        gcode_text: String,
        ctx: &egui::Context,
    ) {
        self.open_gcode_backplot_text(source_label, None, gcode_text, ctx);
    }

    /// Polls the background G-code backplot worker until completion or `timeout`.
    pub fn wait_for_backplot_settled(
        &mut self,
        ctx: &egui::Context,
        timeout: Duration,
    ) -> Result<(), String> {
        self.poll_until_settled(
            ctx,
            timeout,
            |app| {
                app.tab_manager
                    .active_tab()
                    .is_some_and(|t| t.backplot.worker_in_flight)
            },
            "G-code backplot verification",
        )
    }

    /// Returns `true` when the workspace is currently in standalone G-Code Backplot Mode.
    #[must_use]
    pub fn is_gcode_backplot_mode(&self) -> bool {
        self.tab_manager
            .active_tab()
            .is_some_and(|t| t.workspace_mode == WorkspaceMode::GCodeBackplot)
    }

    /// Exits standalone G-Code Backplot Mode back to the open CAM project.
    pub fn exit_gcode_backplot_mode_headless(&mut self) {
        self.exit_gcode_backplot_mode();
    }

    /// Sets `show_all_setup_toolpaths` overlay preference and syncs viewport state.
    pub fn set_show_all_setup_toolpaths_headless(&mut self, show_all: bool) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.overlay_prefs.show_all_setup_toolpaths = show_all;
        }
        self.sync_viewport_scene_state();
    }

    /// Spawns a background load for a catalog 3D STEP/Mesh sample using the production loader.
    pub fn spawn_catalog_sample_load_headless(
        &mut self,
        sample_id: SampleId,
        seed_demo_ops: bool,
        ctx: &egui::Context,
    ) {
        self.spawn_catalog_sample_load(sample_id, seed_demo_ops, ctx.clone());
    }

    /// Spawns the built-in CAD Revision v1/v2 demo load via the production loader (exercising
    /// associative reload & reload summary banner when `load_v2_rebind == true`).
    pub fn spawn_revision_demo_load_headless(&mut self, load_v2_rebind: bool, ctx: &egui::Context) {
        self.spawn_revision_demo_load(load_v2_rebind, ctx.clone());
    }

    /// Installs an exact-`f64` measurement result in `selection.measure_state` (and mirrors it to
    /// `highlight.measure_state`) so the floating viewport Measurement Readout Card renders in
    /// `Viewport3D`.
    pub fn set_measure_result_headless(
        &mut self,
        anchor1: Option<MeasureSnapTarget>,
        anchor2: Option<MeasureSnapTarget>,
        result: Option<MeasurementResult>,
    ) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if anchor1.is_none() && anchor2.is_none() && result.is_none() {
            tab.selection.measure_state.reset_all();
            tab.highlight.measure_state = None;
        } else {
            let st = crate::viewport::MeasureToolState {
                hovered_snap: None,
                anchor1,
                anchor2,
                result,
                ..Default::default()
            };
            tab.selection.measure_state = st.clone();
            tab.highlight.measure_state = Some(st);
        }
    }

    /// Triggers an asynchronous background generation batch and cancels it immediately via the
    /// production `cancel_generation_with_log` toolbar path.
    pub fn cancel_generation_with_log_headless(&mut self) {
        self.cancel_generation_with_log();
    }

    /// Applies interactive viewport face-pick "Lay Flat" orientation to `setup_idx` (both
    /// single-part and multi-part placement paths in `app/viewport_controller/picking.rs`).
    pub fn apply_lay_flat_face_headless(&mut self, setup_idx: usize, normal_cad: DVec3) {
        self.apply_setup_lay_flat_face_normal(setup_idx, normal_cad);
    }

    /// Applies interactive viewport edge-pick "Align Edge" orientation to `setup_idx` (both
    /// single-part and multi-part placement paths in `app/viewport_controller/picking.rs`).
    pub fn apply_align_edge_headless(
        &mut self,
        setup_idx: usize,
        edge_dir_cad: DVec3,
        target_axis: AlignEdgeTarget,
    ) {
        self.apply_setup_align_edge_dir(setup_idx, edge_dir_cad, target_axis);
    }
}
