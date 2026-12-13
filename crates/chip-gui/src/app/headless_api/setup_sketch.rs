//! Headless setup, operation, undo, and 2D sketch hooks on [`ChipCutterApp`].

use chip_cam::{
    CamError, GeometrySelectionItem, OperationStatus, ResolvedSetup,
    extract_selection_features_with_sketches,
};
#[cfg(test)]
use chip_cam::{RotaryConfig, StockConfig, WcsConfig};
use chip_math::{ArcPolyline2D, ParamLength};
use chip_project::{mark_ops_dirty_with_rest, mark_sketch_dependent_ops_dirty};
use chip_sketch::{
    PointPatternSpec, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer,
    SketchTextSpec, validate_ttf_font_bytes,
};

use crate::{app::ChipCutterApp, panels::InspectorFocus};

impl ChipCutterApp {
    fn find_setup_op_idx(&self, setup_idx: usize, op_id: &str) -> Result<usize, String> {
        let setup = self.setup_checked(setup_idx)?;
        setup
            .operations
            .iter()
            .position(|o| o.id == op_id)
            .ok_or_else(|| format!("unknown operation '{op_id}' in setup {setup_idx}"))
    }

    /// Refreshes the GUI frame-geometry cache (`ensure_frame_geo_cached`) and resolves the active
    /// setup against the loaded CAD document and sketches, returning typed [`CamError`] on failure.
    pub fn resolve_active_setup_headless(&mut self) -> Result<ResolvedSetup, CamError> {
        let _ = self.ensure_frame_geo_cached();
        let (doc, _) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let setup = self
            .project
            .setups
            .get(self.selection.active_setup_idx)
            .ok_or(CamError::EmptyCadDocument)?;
        setup.resolve_with_sketches(&doc, &self.project.sketches, self.project.display_units)
    }

    /// Updates `stock` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/preview caches.
    #[cfg(test)]
    pub fn set_setup_stock_headless(
        &mut self,
        setup_idx: usize,
        stock: StockConfig,
    ) -> Result<(), String> {
        self.mutate_setup_with_undo(setup_idx, "Set Setup Stock", |setup| {
            setup.stock = stock;
        })
    }

    /// Updates `stock_transform` on `self.project.setups[setup_idx]` with atomic Undo, invalidates
    /// dependent operation/carryover/preview caches, and syncs viewport stock visuals.
    pub fn set_setup_stock_transform_headless(
        &mut self,
        setup_idx: usize,
        stock_transform: chip_cam::StockTransform,
    ) -> Result<(), String> {
        stock_transform.validate().map_err(|e| e.to_string())?;
        if setup_idx >= self.project.setups.len() {
            return Err(format!("invalid setup index {setup_idx}"));
        }
        self.history
            .record_before_edit("Set Setup Stock Transform", None, &self.project);
        self.project
            .apply_setup_stock_transform(setup_idx, stock_transform);
        self.invalidate_headless_preview_caches();
        self.sync_viewport_scene_state();
        Ok(())
    }

    /// Updates `wcs` on `self.project.setups[setup_idx]` with atomic Undo and invalidates
    /// dependent operation/preview caches.
    #[cfg(test)]
    pub fn set_setup_wcs_headless(
        &mut self,
        setup_idx: usize,
        wcs: WcsConfig,
    ) -> Result<(), String> {
        self.mutate_setup_with_undo(setup_idx, "Set Setup WCS", |setup| {
            setup.wcs = wcs;
        })
    }

    /// Updates `rotary` configuration on `self.project.setups[setup_idx]` with atomic Undo and
    /// invalidates dependent operation/preview caches.
    #[cfg(test)]
    pub fn set_setup_rotary_headless(
        &mut self,
        setup_idx: usize,
        rotary: RotaryConfig,
    ) -> Result<(), String> {
        self.mutate_setup_with_undo(setup_idx, "Set Setup Rotary Config", |setup| {
            setup.rotary = rotary;
        })
    }

    /// Suppresses operation `op_id` in `self.project.setups[setup_idx]` with atomic Undo and
    /// invalidates dependent preview caches.
    pub fn suppress_operation_headless(
        &mut self,
        setup_idx: usize,
        op_id: &str,
    ) -> Result<(), String> {
        let op_idx = self.find_setup_op_idx(setup_idx, op_id)?;
        self.history
            .record_before_edit("Suppress Operation", None, &self.project);
        self.project.setups[setup_idx].operations[op_idx].suppressed = true;
        self.invalidate_headless_preview_caches();
        Ok(())
    }

    /// Updates `passes.max_stepdown` on operation `op_id` in `self.project.setups[setup_idx]`
    /// with atomic Undo, propagates dirty status to downstream Rest Machining dependents, and
    /// returns all dirty operation IDs in that setup.
    pub fn edit_operation_stepdown_headless(
        &mut self,
        setup_idx: usize,
        op_id: &str,
        stepdown_mm: f64,
    ) -> Result<Vec<String>, String> {
        let op_idx = self.find_setup_op_idx(setup_idx, op_id)?;
        self.history
            .record_before_edit("Edit Operation Stepdown", None, &self.project);
        let setup = self.setup_mut_checked(setup_idx)?;
        setup.operations[op_idx].passes.max_stepdown = ParamLength::from_mm(stepdown_mm);
        mark_ops_dirty_with_rest(setup, &[op_idx]);
        let dirty_ids = setup
            .operations
            .iter()
            .filter(|o| o.runtime_status == OperationStatus::Dirty)
            .map(|o| o.id.clone())
            .collect();
        self.invalidate_headless_preview_caches();
        Ok(dirty_ids)
    }

    /// Reverts the most recent recorded Undo snapshot headlessly and invalidates viewport caches.
    pub fn undo_headless(&mut self) -> bool {
        if self.history.undo(&mut self.project).is_some() {
            self.invalidate_headless_preview_caches();
            true
        } else {
            false
        }
    }

    /// Appends `sketch` to the active project with atomic Undo, focuses it in the inspector, and
    /// returns its index in `self.project.sketches`.
    pub fn add_sketch_headless(&mut self, sketch: SketchLayer) -> usize {
        self.history
            .record_before_edit("Add 2D Sketch", None, &self.project);
        self.project.sketches.push(sketch);
        let idx = self.project.sketches.len().saturating_sub(1);
        self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
        self.selection.selected_sketch_entity_idx = None;
        self.workers.cached_frame_geo = None;
        idx
    }

    /// Sets the `is_construction` flag on `self.project.sketches[sketch_idx].entities[entity_idx]`,
    /// rebuilds closed planar regions, and marks sketch-dependent operations dirty.
    pub fn set_sketch_entity_construction_headless(
        &mut self,
        sketch_idx: usize,
        entity_idx: usize,
        is_construction: bool,
    ) -> Result<(), String> {
        let Some(sk) = self.project.sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        if entity_idx >= sk.entities.len() {
            return Err(format!(
                "invalid sketch entity index {entity_idx} for sketch {sketch_idx}"
            ));
        }
        self.history
            .record_before_edit("Set Sketch Entity Construction", None, &self.project);
        self.project.sketches[sketch_idx].entities[entity_idx].is_construction = is_construction;
        self.project.sketches[sketch_idx].rebuild_regions(None);
        let sk_id = self.project.sketches[sketch_idx].id.clone();
        mark_sketch_dependent_ops_dirty(&mut self.project, &sk_id);
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Appends a [`SketchEntityEntry`] to `self.project.sketches[sketch_idx]` with atomic Undo,
    /// reevaluates parametric expressions against the owning setup, and rebuilds closed regions.
    pub fn add_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entry: SketchEntityEntry,
    ) -> Result<(), String> {
        if sketch_idx >= self.project.sketches.len() {
            return Err(format!("invalid sketch index {sketch_idx}"));
        }
        self.history
            .record_before_edit("Add Sketch Entity", None, &self.project);
        self.project.sketches[sketch_idx].entities.push(entry);
        let setup_id = self.project.sketches[sketch_idx]
            .anchor
            .setup_id()
            .to_string();
        let sk_id = self.project.sketches[sketch_idx].id.clone();
        if let Some(s_idx) = self.project.setups.iter().position(|s| s.id == setup_id) {
            self.selection.active_setup_idx = s_idx;
            if let Ok(resolved) = self.resolve_active_setup_headless() {
                let eval_ctx = resolved.eval_context(self.project.display_units);
                self.project.sketches[sketch_idx].reevaluate(&eval_ctx);
            }
        }
        self.project.sketches[sketch_idx].rebuild_regions(None);
        mark_sketch_dependent_ops_dirty(&mut self.project, &sk_id);
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Extracts 2.5D CAM features for a sketch region against `setup_idx`, validating spindle-axis
    /// alignment through the active headless scene.
    pub fn extract_sketch_features_headless(
        &mut self,
        setup_idx: usize,
        sketch_id: &str,
        region_id: &str,
    ) -> Result<(), CamError> {
        if setup_idx >= self.project.setups.len() {
            return Err(CamError::EmptyCadDocument);
        }
        self.selection.active_setup_idx = setup_idx;
        let resolved = self.resolve_active_setup_headless()?;
        let (cad_doc, _) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let sel = GeometrySelectionItem::SketchRegion {
            sketch_id: sketch_id.to_string(),
            region_id: region_id.to_string(),
        };
        extract_selection_features_with_sketches(
            cad_doc.as_ref(),
            &self.project.sketches,
            &resolved,
            &[sel],
        )?;
        Ok(())
    }

    /// Translates an existing sketch entity by `(dx_mm, dy_mm)` with atomic Undo and rebuilds
    /// planar regions.
    pub fn move_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), String> {
        let Some(sk) = self.project.sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        let Some(ent_idx) = sk.entities.iter().position(|e| e.id == entity_id) else {
            return Err(format!(
                "entity '{entity_id}' not found in sketch {sketch_idx}"
            ));
        };
        self.history
            .record_before_edit("Move Sketch Entity", None, &self.project);
        match &mut self.project.sketches[sketch_idx].entities[ent_idx].entity {
            SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => {
                *x = ParamLength::from_mm(x.value_mm + dx_mm);
                *y = ParamLength::from_mm(y.value_mm + dy_mm);
            }
            SketchEntity::Circle {
                center_x,
                center_y,
                center_xy,
                ..
            } => {
                if let Some(legacy) = center_xy.take() {
                    *center_x = ParamLength::from_mm(legacy.x);
                    *center_y = ParamLength::from_mm(legacy.y);
                }
                *center_x = ParamLength::from_mm(center_x.value_mm + dx_mm);
                *center_y = ParamLength::from_mm(center_y.value_mm + dy_mm);
            }
            SketchEntity::RegularPolygon {
                center_x, center_y, ..
            } => {
                *center_x = ParamLength::from_mm(center_x.value_mm + dx_mm);
                *center_y = ParamLength::from_mm(center_y.value_mm + dy_mm);
            }
            SketchEntity::Polyline {
                translate_x,
                translate_y,
                ..
            } => {
                *translate_x = ParamLength::from_mm(translate_x.value_mm + dx_mm);
                *translate_y = ParamLength::from_mm(translate_y.value_mm + dy_mm);
            }
            SketchEntity::PointPattern(PointPatternSpec::Single { x, y, .. }) => {
                *x = ParamLength::from_mm(x.value_mm + dx_mm);
                *y = ParamLength::from_mm(y.value_mm + dy_mm);
            }
            SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                origin_x, origin_y, ..
            }) => {
                *origin_x = ParamLength::from_mm(origin_x.value_mm + dx_mm);
                *origin_y = ParamLength::from_mm(origin_y.value_mm + dy_mm);
            }
            SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                center_x, center_y, ..
            }) => {
                *center_x = ParamLength::from_mm(center_x.value_mm + dx_mm);
                *center_y = ParamLength::from_mm(center_y.value_mm + dy_mm);
            }
            SketchEntity::Text(spec) => {
                spec.x = ParamLength::from_mm(spec.x.value_mm + dx_mm);
                spec.y = ParamLength::from_mm(spec.y.value_mm + dy_mm);
            }
        }
        let sk_id = self.project.sketches[sketch_idx].id.clone();
        self.project.sketches[sketch_idx].rebuild_regions(None);
        mark_sketch_dependent_ops_dirty(&mut self.project, &sk_id);
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Removes `entity_id` from `self.project.sketches[sketch_idx]` with atomic Undo and rebuilds
    /// planar regions.
    pub fn remove_sketch_entity_headless(
        &mut self,
        sketch_idx: usize,
        entity_id: &str,
    ) -> Result<(), String> {
        let Some(sk) = self.project.sketches.get(sketch_idx) else {
            return Err(format!("invalid sketch index {sketch_idx}"));
        };
        if !sk.entities.iter().any(|e| e.id == entity_id) {
            return Err(format!(
                "entity '{entity_id}' not found in sketch {sketch_idx}"
            ));
        }
        self.history
            .record_before_edit("Remove Sketch Entity", None, &self.project);
        self.project.sketches[sketch_idx]
            .entities
            .retain(|e| e.id != entity_id);
        let sk_id = self.project.sketches[sketch_idx].id.clone();
        self.project.sketches[sketch_idx].rebuild_regions(None);
        mark_sketch_dependent_ops_dirty(&mut self.project, &sk_id);
        self.workers.cached_frame_geo = None;
        Ok(())
    }

    /// Adds a typography entity (`SketchEntity::Text`) to sketch `sketch_id` with atomic Undo,
    /// rebuilds closed planar regions, marks sketch-dependent operations dirty, and returns the
    /// evaluated stroke polylines.
    pub fn add_typography_to_sketch_headless(
        &mut self,
        sketch_id: &str,
        spec: SketchTextSpec,
    ) -> Result<Vec<ArcPolyline2D>, String> {
        let Some(sk_idx) = self.project.sketches.iter().position(|s| s.id == sketch_id) else {
            return Err(format!("unknown sketch '{sketch_id}'"));
        };
        if let SketchFontSource::CustomFile {
            ref path,
            face_index,
            ..
        } = spec.font
        {
            let resolved = chip_project::resolve_model_path(self.active_project_dir(), path);
            let bytes = std::fs::read(&resolved)
                .map_err(|e| format!("failed to read custom font '{}': {e}", resolved.display()))?;
            validate_ttf_font_bytes(&bytes, face_index).map_err(|e| {
                format!(
                    "corrupt or unsupported custom font '{}': {e}",
                    resolved.display()
                )
            })?;
        }
        let ent_id = format!(
            "ent_text_{}",
            self.project.sketches[sk_idx].entities.len() + 1
        );
        self.history
            .record_before_edit("Add Typography Sketch Entity", None, &self.project);
        self.project.sketches[sk_idx]
            .entities
            .push(SketchEntityEntry {
                id: ent_id,
                name: "Typography".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Text(spec.clone()),
            });
        let custom_fonts = self.project.load_custom_fonts(self.active_project_dir());
        let font_ref = (!custom_fonts.is_empty()).then_some(&custom_fonts);
        let strokes = spec.evaluate_polylines(font_ref);
        self.project.sketches[sk_idx].rebuild_regions(font_ref);
        mark_sketch_dependent_ops_dirty(&mut self.project, sketch_id);
        self.workers.cached_frame_geo = None;
        Ok(strokes)
    }
}
