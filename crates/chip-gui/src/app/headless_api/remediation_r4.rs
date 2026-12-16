//! Focused headless UI/loader/viewport observation helpers on [`ChipCutterApp`] for Wave 2.5
//! Remediation `p45-r4`.
//!
//! Every entry point drives real production `app/loader`, `app/backplot`, `app/viewport_controller`,
//! and `app/modals` code paths without bypassing `egui` rendering or mutating `$HOME/.config`.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use chip_cad::{MeshUnitKind, ModelTransform};
use chip_math::{ArcPolyline2D, DVec2, DVec3, RigidFrame3};

use crate::{
    app::{ChipCutterApp, WorkspaceMode, loader::LoadPurpose},
    panels::GeometryPickTarget,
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
        self.spawn_model_file_load_with_options(path, None, LoadPurpose::AddPartModel, ctx.clone());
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
        self.workers.last_load_error.as_deref()
    }

    /// Returns `true` while a background CAD/mesh load worker is still in flight.
    #[must_use]
    pub fn is_loading_in_flight(&self) -> bool {
        self.workers.loading_in_flight
    }

    /// Sets the active geometry pick sub-target (`CuttingArea` vs `AvoidKeepOut`).
    pub fn set_geometry_pick_target_headless(&mut self, target: GeometryPickTarget) {
        self.selection.geometry_pick_target = target;
    }

    /// Sets or clears the actively edited shared keep-out region ID for viewport picking.
    pub fn set_editing_shared_avoid_headless(&mut self, avoid_id: Option<String>) {
        self.selection.editing_shared_avoid_id = avoid_id;
    }

    /// Sets translucent Ghost Part mode in the 3D viewport and syncs scene state.
    pub fn set_ghost_part_headless(&mut self, ghost: bool) {
        self.highlight.ghost_part = ghost;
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
        self.selection.part_gizmo.enabled = enabled;
        self.selection.part_gizmo.mode = mode;
        self.selection.part_gizmo.hovered_handle = hovered;
        self.sync_viewport_scene_state();
    }

    /// Installs a transient 2D sketch snap badge and preview polyline on the active viewport
    /// highlight state for offscreen rendering verification.
    pub fn set_sketch_preview_overlay_headless(
        &mut self,
        polys: Vec<(RigidFrame3, ArcPolyline2D)>,
        snap_marker: Option<(DVec3, &'static str, DVec2)>,
    ) {
        self.highlight.sketch_preview_polys = polys;
        self.highlight.sketch_snap_marker = snap_marker;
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
            |app| app.backplot.worker_in_flight,
            "G-code backplot verification",
        )
    }

    /// Returns `true` when the workspace is currently in standalone G-Code Backplot Mode.
    #[must_use]
    pub fn is_gcode_backplot_mode(&self) -> bool {
        self.workspace_mode == WorkspaceMode::GCodeBackplot
    }

    /// Exits standalone G-Code Backplot Mode back to the open CAM project.
    pub fn exit_gcode_backplot_mode_headless(&mut self) {
        self.exit_gcode_backplot_mode();
    }

    /// Sets `show_all_setup_toolpaths` overlay preference and syncs viewport state.
    pub fn set_show_all_setup_toolpaths_headless(&mut self, show_all: bool) {
        self.overlay_prefs.show_all_setup_toolpaths = show_all;
        self.sync_viewport_scene_state();
    }
}
