//! Headless 2D vector import preview & sketch layer group transform hooks on [`ChipCutterApp`].

use chip_project::{mark_sketch_dependent_ops_dirty, portable_model_path};
use chip_sketch::SketchTransform2D;

use crate::app::ChipCutterApp;

impl ChipCutterApp {
    /// Updates the 2D vector import modal's group transform fields, recomputes the live preview,
    /// and returns the resulting preview bounding box `(width_mm, height_mm)` or inline error.
    pub fn preview_vector_import_transform_headless(
        &mut self,
        uniform_scale: f64,
        fit_width_mm: Option<f64>,
        fit_height_mm: Option<f64>,
        center_at_origin: bool,
        rotation_deg: f64,
    ) -> Result<(f64, f64), String> {
        let setup_id = self
            .tab_manager
            .active_tab()
            .and_then(|tab| {
                tab.project()
                    .setups
                    .get(tab.selection.active_setup_idx)
                    .or_else(|| tab.project().setups.first())
                    .map(|s| s.id.clone())
            })
            .unwrap_or_else(|| "setup_1".to_string());
        let proj_path = self.virtual_project_file_path();
        let stored_path = proj_path.as_deref().and_then(|p| {
            self.modals
                .vector_import
                .preview_sketch()
                .and_then(|s| s.source_asset.as_ref())
                .map(|a| portable_model_path(Some(p), std::path::Path::new(&a.path)))
        });

        let modal = &mut self.modals.vector_import;
        modal.uniform_scale = uniform_scale;
        modal.fit_width_mm = fit_width_mm;
        modal.fit_height_mm = fit_height_mm;
        modal.center_at_origin = center_at_origin;
        modal.rotation_deg = rotation_deg;
        modal.recompute_preview_for_setup(&setup_id, stored_path);

        if let Some(err) = modal.preview_error() {
            return Err(err.to_string());
        }
        modal
            .preview_bounding_box_mm()
            .ok_or_else(|| "Vector import preview has no measurable bounding box".to_string())
    }

    /// Returns the 2D bounding box `(width_mm, height_mm)` of `self.project.sketches[sketch_idx]`,
    /// or `None` if the layer is empty.
    pub fn sketch_bounding_box_mm_headless(
        &self,
        sketch_idx: usize,
    ) -> Result<Option<(f64, f64)>, String> {
        let sk = self
            .tab_manager
            .active_tab()
            .ok_or_else(|| "no active project tab".to_string())?
            .project()
            .sketches
            .get(sketch_idx)
            .ok_or_else(|| format!("invalid sketch index {sketch_idx}"))?;
        Ok(sk.bounding_box_2d().map(|b| (b.size().x, b.size().y)))
    }

    /// Applies a whole-layer [`SketchTransform2D`] to the active tab's `project.sketches[sketch_idx]` with a
    /// single atomic `"Transform Sketch Layer"` Undo snapshot, marks sketch-dependent CAM
    /// operations dirty, and returns the post-transform `(width_mm, height_mm)`.
    pub fn transform_sketch_layer_headless(
        &mut self,
        sketch_idx: usize,
        transform: SketchTransform2D,
    ) -> Result<(f64, f64), String> {
        let proj_file = self.virtual_project_file_path();
        let dir = proj_file.as_deref().and_then(std::path::Path::parent);
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        if sketch_idx >= tab.project().sketches.len() {
            return Err(format!("invalid sketch index {sketch_idx}"));
        }
        let fonts = tab.project().load_custom_fonts(dir);
        let fonts_opt = (!fonts.is_empty()).then_some(&fonts);

        let mut candidate = tab.project().sketches[sketch_idx].clone();
        let post_bbox = candidate
            .transform_entities(&transform, fonts_opt)
            .map_err(|e| e.to_string())?;

        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            history.record_before_edit("Transform Sketch Layer", None, project);
            let sk_id = project.sketches[sketch_idx].id.clone();
            project.sketches[sketch_idx] = candidate;
            mark_sketch_dependent_ops_dirty(project, &sk_id);
        }
        self.invalidate_headless_preview_caches();

        let sz = post_bbox.size();
        Ok((sz.x, sz.y))
    }

    /// Opens the 2D vector import modal for `path` in headless tests.
    pub fn open_vector_import_modal_headless(&mut self, path: std::path::PathBuf) {
        self.modals.vector_import.open = true;
        self.modals.vector_import.load_from_disk_path(path);
    }

    /// Closes the 2D vector import modal in headless tests.
    pub fn close_vector_import_modal_headless(&mut self) {
        self.modals.vector_import.open = false;
    }

    /// Returns the 2D center `(x, y)` of the current vector import preview sketch's bounding box.
    #[must_use]
    pub fn vector_import_preview_center_headless(&self) -> [f64; 2] {
        self.modals
            .vector_import
            .preview_sketch()
            .and_then(|s| s.bounding_box_2d())
            .map_or([0.0, 0.0], |bb| {
                let c = bb.center();
                [c.x, c.y]
            })
    }

    /// Focuses the first sketch in the Inspector for headless UI stability checks.
    pub fn focus_first_sketch_inspector_headless(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut()
            && !tab.project().sketches.is_empty()
        {
            tab.selection.inspector_focus = crate::app::InspectorFocus::Sketch { sketch_idx: 0 };
        }
    }

    /// Focuses the active Setup's WCS tab in the Inspector for headless UI checks.
    pub fn focus_active_setup_wcs_inspector_headless(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.inspector_focus = crate::app::InspectorFocus::Setup {
                setup_idx: tab.selection.active_setup_idx,
            };
            tab.selection.setup_tab = crate::panels::SetupTab::Wcs;
        }
    }

    /// Renders the Inspector pane in a headless `egui::Ui` frame.
    pub fn render_headless_inspector_pane(&mut self, ui: &mut egui::Ui) {
        self.render_headless_single_pane(ui, crate::app::WorkspacePane::Inspector);
    }
}
