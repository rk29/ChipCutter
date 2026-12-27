use chip_cad::{
    CurveKind, EdgeId, FaceId, LoopId, PartKey, PickFilter, PickTarget, SelectionBinding,
    SurfaceKind, rotation_matrix_to_xyz_euler_deg,
};
use chip_cam::{
    GeometrySelectionItem, OperationStatus, StockTransform, WcsAxisRef, WcsFeaturePointRef,
    WcsOrientationMode, WcsOriginMode, cad_binding_to_sketch_face, resolve_sketch_world_frame,
    resolve_sketch_world_frame_with_doc,
};
use chip_math::{DMat3, DMat4, DQuat, DVec2, DVec3, ParamLength, Ray3};
use chip_project::{CommandOutcome, ProjectCommand, SelectionEditMode, SelectionTarget};
use chip_sketch::{
    FaceSketchOriginMode, SketchAnchor, SketchLayer, SketchPickHit, pick_sketch_layer_2d,
};

use crate::{
    app::{ChipCutterApp, tabs::ProjectTab},
    panels::{AlignEdgeTarget, GeometryPickTarget, InspectorFocus, ViewportPickMode},
};

#[derive(Default)]
pub(super) struct PickPostAction {
    sync_viewport: bool,
    fit_scene: bool,
    align_sketch: Option<usize>,
}

impl ChipCutterApp {
    pub(crate) fn effective_pick_filter(&self) -> PickFilter {
        self.tab_manager
            .active_tab()
            .map_or(PickFilter::Any, ProjectTab::effective_pick_filter)
    }

    /// Ray-plane hit-testing against visible 2D [`chip_sketch::SketchLayer`]s in the active Setup.
    pub(crate) fn pick_sketch_in_viewport(
        &mut self,
        ray: &Ray3,
        mm_per_px: f64,
    ) -> Option<SketchPickHit> {
        let auto_rot = self.session.prefs.auto_rotate_indexed_op;
        self.tab_manager
            .active_tab_mut()?
            .pick_sketch_in_viewport(ray, mm_per_px, auto_rot)
    }

    pub(crate) fn handle_viewport_sketch_click(&mut self, hit: SketchPickHit) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.handle_viewport_sketch_click(hit);
        }
    }

    pub(crate) fn handle_viewport_pick_click(&mut self, picked: Option<PickTarget>) {
        let Some(action) = self
            .tab_manager
            .active_tab_mut()
            .map(|tab| tab.handle_viewport_pick_click(picked))
        else {
            return;
        };
        if let Some(sk_idx) = action.align_sketch {
            self.align_camera_to_sketch(sk_idx);
        }
        if action.sync_viewport {
            self.sync_viewport_scene_state();
        }
        if action.fit_scene {
            self.fit_scene_to_viewport();
        }
    }

    pub(crate) fn apply_setup_lay_flat_face_normal(&mut self, setup_idx: usize, normal_cad: DVec3) {
        let Some(action) = self
            .tab_manager
            .active_tab_mut()
            .map(|tab| tab.apply_setup_lay_flat_face_normal(setup_idx, normal_cad))
        else {
            return;
        };
        if action.sync_viewport {
            self.sync_viewport_scene_state();
        }
        if action.fit_scene {
            self.fit_scene_to_viewport();
        }
    }

    pub(crate) fn apply_setup_align_edge_dir(
        &mut self,
        setup_idx: usize,
        edge_dir_cad: DVec3,
        target_axis: AlignEdgeTarget,
    ) {
        let Some(action) = self
            .tab_manager
            .active_tab_mut()
            .map(|tab| tab.apply_setup_align_edge_dir(setup_idx, edge_dir_cad, target_axis))
        else {
            return;
        };
        if action.sync_viewport {
            self.sync_viewport_scene_state();
        }
    }

    pub(crate) fn apply_stock_align_face_normal(&mut self, setup_idx: usize, normal_cad: DVec3) {
        let Some(action) = self
            .tab_manager
            .active_tab_mut()
            .map(|tab| tab.apply_stock_align_face_normal(setup_idx, normal_cad))
        else {
            return;
        };
        if action.sync_viewport {
            self.sync_viewport_scene_state();
        }
    }

    #[cfg(test)]
    pub(crate) fn apply_stock_align_edge_dir(
        &mut self,
        setup_idx: usize,
        edge_dir_cad: DVec3,
        target_axis: AlignEdgeTarget,
    ) {
        let Some(action) = self
            .tab_manager
            .active_tab_mut()
            .map(|tab| tab.apply_stock_align_edge_dir(setup_idx, edge_dir_cad, target_axis))
        else {
            return;
        };
        if action.sync_viewport {
            self.sync_viewport_scene_state();
        }
    }
}

impl ProjectTab {
    pub(crate) fn effective_pick_filter(&self) -> PickFilter {
        match self.selection.pick_mode {
            ViewportPickMode::InspectEntity => self.selection.pick_filter,
            ViewportPickMode::SetupWcsZ { .. } | ViewportPickMode::SetupWcsX { .. } => {
                PickFilter::Any
            }
            ViewportPickMode::SetupWcsXyPlane { .. }
            | ViewportPickMode::OpPlanarFaces { .. }
            | ViewportPickMode::PickSketchHostFace { .. }
            | ViewportPickMode::RebindSketchHostFace { .. }
            | ViewportPickMode::PickSetupLayFlatFace { .. }
            | ViewportPickMode::PickStockAlignFace { .. } => PickFilter::FacesOnly,
            ViewportPickMode::SetupWcsOriginFeature { .. } => PickFilter::Any,
            ViewportPickMode::OpClosedLoops { .. } => PickFilter::EdgeLoops,
            ViewportPickMode::OpOpenChain { .. }
            | ViewportPickMode::PlaceContourTab { .. }
            | ViewportPickMode::SetupWcsXyPlaneXEdge { .. }
            | ViewportPickMode::PickSetupAlignEdge { .. }
            | ViewportPickMode::PickStockAlignEdge { .. } => PickFilter::EdgesOnly,
            ViewportPickMode::OpCylindricalHoles { .. } => PickFilter::CylindricalHolesOnly,
            ViewportPickMode::SketchAuthor { .. }
            | ViewportPickMode::PlaceFixtureClamp { .. }
            | ViewportPickMode::PickKeepOutGeometry { .. }
            | ViewportPickMode::Measure => PickFilter::Any,
        }
    }

    /// Ray-plane hit-testing against visible 2D [`chip_sketch::SketchLayer`]s in the active Setup.
    pub(crate) fn pick_sketch_in_viewport(
        &mut self,
        ray: &Ray3,
        mm_per_px: f64,
        auto_rotate_indexed_op: bool,
    ) -> Option<SketchPickHit> {
        if self.project().sketches.is_empty() {
            return None;
        }
        let Some(Ok(rs)) = self.active_resolved_setup(auto_rotate_indexed_op) else {
            return None;
        };
        let doc_has_bodies = self.assets.model.is_some();
        let edge_tol_mm = (10.0 * mm_per_px).clamp(0.4, 8.0);
        let prefer_regions = matches!(
            self.selection.pick_mode,
            ViewportPickMode::OpPlanarFaces { .. }
        );

        let mut best_t = f64::INFINITY;
        let mut best_hit: Option<SketchPickHit> = None;

        let has_cad_xf = self.highlight.has_active_cad_world_transform();
        let cad_xf = if has_cad_xf {
            self.highlight.cad_world_transform()
        } else {
            DMat4::IDENTITY
        };
        let has_cad_pose = self.highlight.has_active_cad_model_pose();
        let pose_xf = if has_cad_pose {
            self.highlight.cad_model_pose.to_dmat4_local_to_world()
        } else {
            DMat4::IDENTITY
        };
        for sk in &self.project().sketches {
            if !sk.visible {
                continue;
            }
            let mut wf = if let Some(m) = &self.assets.model {
                resolve_sketch_world_frame_with_doc(&m.doc, sk, &rs)
            } else {
                resolve_sketch_world_frame(doc_has_bodies, sk, &rs)
            };
            match sk.anchor {
                SketchAnchor::PlanarFace { .. } if has_cad_xf => {
                    wf = wf.transformed_by(&cad_xf);
                }
                SketchAnchor::SetupXy { .. } if has_cad_pose => {
                    wf = wf.transformed_by(&pose_xf);
                }
                _ => {}
            }
            let denom = ray.dir.dot(wf.z_axis);
            if denom.abs() <= 1e-6 {
                continue;
            }
            let t = (wf.origin_mm - ray.origin).dot(wf.z_axis) / denom;
            if t <= 0.0 || t >= best_t {
                continue;
            }
            let hit_world = ray.origin + ray.dir * t;
            let hit_local = wf.world_to_local_point(hit_world);
            let query_xy = DVec2::new(hit_local.x, hit_local.y);
            if let Some(hit) = pick_sketch_layer_2d(sk, query_xy, edge_tol_mm, prefer_regions) {
                best_t = t;
                best_hit = Some(hit);
            }
        }
        best_hit
    }

    /// Toggles (or appends for `OpenChain`) a picked `GeometrySelectionItem` into either:
    /// 1. the actively edited [`chip_cam::SharedAvoidRegion`] (`editing_shared_avoid_id`),
    /// 2. the operation's local `op.avoid.selections` (`GeometryPickTarget::AvoidKeepOut`), or
    /// 3. the operation's primary `op.selections` (`GeometryPickTarget::CuttingArea`).
    ///
    /// Records an atomic Undo step and marks affected + downstream Rest operations `Dirty`.
    fn apply_geometry_pick_toggle<F>(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        _undo_label: &str,
        new_item: GeometrySelectionItem,
        toggle_match: Option<F>,
    ) where
        F: Fn(&GeometrySelectionItem) -> bool,
    {
        if let Some(eid) = self.selection.editing_shared_avoid_id.clone()
            && let Some(sr) = self.project().avoid_region(&eid)
        {
            let mut next_sels = sr.selections.clone();
            if let Some(pred) = toggle_match
                && let Some(pos) = next_sels.iter().position(pred)
            {
                next_sels.remove(pos);
            } else {
                next_sels.push(new_item);
            }
            let _ = self.execute_command(ProjectCommand::UpdateSharedKeepOut {
                region_id: eid,
                name: None,
                selections: Some(next_sels),
                fixture_ids: None,
                radial_clearance: None,
                axial_clearance: None,
                suppressed: None,
            });
            return;
        }

        if setup_idx >= self.project().setups.len()
            || op_idx >= self.project().setups[setup_idx].operations.len()
        {
            return;
        }

        let target = if self.selection.geometry_pick_target == GeometryPickTarget::AvoidKeepOut {
            SelectionTarget::LocalAvoid
        } else {
            SelectionTarget::Machining
        };
        let op = &self.project().setups[setup_idx].operations[op_idx];
        let clears_stale_repick = target == SelectionTarget::Machining
            && matches!(op.runtime_status, OperationStatus::NeedsRepick { .. });
        let cur_sels = match target {
            SelectionTarget::Machining => &op.selections,
            SelectionTarget::LocalAvoid => &op.avoid.selections,
        };
        let (mode, items) = if clears_stale_repick {
            (SelectionEditMode::Add, vec![new_item])
        } else if let Some(pred) = toggle_match
            && let Some(existing) = cur_sels.iter().find(|s| pred(s)).cloned()
        {
            (SelectionEditMode::Remove, vec![existing])
        } else {
            (SelectionEditMode::Add, vec![new_item])
        };
        let _ = self.execute_command(ProjectCommand::SetOperationSelections {
            setup_idx,
            op_idx,
            target,
            mode,
            items,
        });
    }

    /// Toggles `new_item` directly inside `project.avoid_regions[region_idx]` with atomic Undo
    /// and dependent operation dirty propagation (used by `ViewportPickMode::PickKeepOutGeometry`).
    fn apply_keepout_region_pick_toggle<F>(
        &mut self,
        region_idx: usize,
        _undo_label: &str,
        new_item: GeometrySelectionItem,
        toggle_match: F,
    ) where
        F: Fn(&GeometrySelectionItem) -> bool,
    {
        let Some(sr) = self.project().avoid_regions.get(region_idx) else {
            return;
        };
        let rid = sr.id.clone();
        let mut next_sels = sr.selections.clone();
        if let Some(pos) = next_sels.iter().position(toggle_match) {
            next_sels.remove(pos);
        } else {
            next_sels.push(new_item);
        }
        let _ = self.execute_command(ProjectCommand::UpdateSharedKeepOut {
            region_id: rid,
            name: None,
            selections: Some(next_sels),
            fixture_ids: None,
            radial_clearance: None,
            axial_clearance: None,
            suppressed: None,
        });
        self.workers.cached_frame_geo = None;
    }

    pub(crate) fn handle_viewport_sketch_click(&mut self, hit: SketchPickHit) {
        match self.selection.pick_mode {
            ViewportPickMode::InspectEntity => {
                let sk_id = match &hit {
                    SketchPickHit::Entity { sketch_id, .. }
                    | SketchPickHit::Region { sketch_id, .. } => sketch_id.clone(),
                };
                if let Some(idx) = self.project().sketches.iter().position(|s| s.id == sk_id) {
                    self.selection.inspector_focus = InspectorFocus::Sketch { sketch_idx: idx };
                }
                self.highlight.selected_sketch = Some(hit);
            }
            ViewportPickMode::PickKeepOutGeometry { region_idx } => {
                let new_item = match hit {
                    SketchPickHit::Region {
                        sketch_id,
                        region_id,
                        ..
                    } => GeometrySelectionItem::SketchRegion {
                        sketch_id,
                        region_id,
                    },
                    SketchPickHit::Entity {
                        sketch_id,
                        entity_id,
                        ..
                    } => GeometrySelectionItem::SketchEntity {
                        sketch_id,
                        entity_id,
                        reverse: false,
                        side_flip: false,
                    },
                };
                let match_item = new_item.clone();
                self.apply_keepout_region_pick_toggle(
                    region_idx,
                    "Toggle 2D Sketch Selection",
                    new_item,
                    move |existing| match (existing, &match_item) {
                        (
                            GeometrySelectionItem::SketchRegion {
                                sketch_id: a,
                                region_id: ra,
                            },
                            GeometrySelectionItem::SketchRegion {
                                sketch_id: b,
                                region_id: rb,
                            },
                        ) => a == b && ra == rb,
                        (
                            GeometrySelectionItem::SketchEntity {
                                sketch_id: a,
                                entity_id: ea,
                                ..
                            },
                            GeometrySelectionItem::SketchEntity {
                                sketch_id: b,
                                entity_id: eb,
                                ..
                            },
                        ) => a == b && ea == eb,
                        _ => false,
                    },
                );
            }
            ViewportPickMode::OpPlanarFaces { setup_idx, op_idx }
            | ViewportPickMode::OpClosedLoops { setup_idx, op_idx }
            | ViewportPickMode::OpCylindricalHoles { setup_idx, op_idx }
            | ViewportPickMode::OpOpenChain {
                setup_idx, op_idx, ..
            } => {
                let new_item = match hit {
                    SketchPickHit::Region {
                        sketch_id,
                        region_id,
                        ..
                    } => GeometrySelectionItem::SketchRegion {
                        sketch_id,
                        region_id,
                    },
                    SketchPickHit::Entity {
                        sketch_id,
                        entity_id,
                        ..
                    } => GeometrySelectionItem::SketchEntity {
                        sketch_id,
                        entity_id,
                        reverse: false,
                        side_flip: false,
                    },
                };
                let match_item = new_item.clone();
                self.apply_geometry_pick_toggle(
                    setup_idx,
                    op_idx,
                    "Toggle 2D Sketch Selection",
                    new_item,
                    Some(
                        move |existing: &GeometrySelectionItem| match (existing, &match_item) {
                            (
                                GeometrySelectionItem::SketchRegion {
                                    sketch_id: a,
                                    region_id: ra,
                                },
                                GeometrySelectionItem::SketchRegion {
                                    sketch_id: b,
                                    region_id: rb,
                                },
                            ) => a == b && ra == rb,
                            (
                                GeometrySelectionItem::SketchEntity {
                                    sketch_id: a,
                                    entity_id: ea,
                                    ..
                                },
                                GeometrySelectionItem::SketchEntity {
                                    sketch_id: b,
                                    entity_id: eb,
                                    ..
                                },
                            ) => a == b && ea == eb,
                            _ => false,
                        },
                    ),
                );
            }
            _ => {}
        }
    }

    /// Resolves the [`PartKey`] corresponding to a picked target on the active Setup's CAD document.
    pub(crate) fn part_key_for_pick_target(&self, target: &PickTarget) -> Option<PartKey> {
        let doc = &self.assets.model.as_ref()?.doc;
        if let Some(prov) = &doc.composed_provenance {
            match *target {
                PickTarget::Face(fid) => {
                    if let Some((pk, _)) = prov.face_to_local.get(&fid) {
                        return Some(pk.clone());
                    }
                    if let Some(pk) = prov.mesh_sentinel_to_part.get(&fid) {
                        return Some(pk.clone());
                    }
                }
                PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                    if let Some((pk, _)) = prov.edge_to_local.get(&eid) {
                        return Some(pk.clone());
                    }
                }
            }
            return None;
        }
        let primary_id = self.project().primary_part_model()?.id.clone();
        if doc.bodies.len() > 1 {
            let bid = match *target {
                PickTarget::Face(fid) => doc.face(fid).map(|f| f.body_id),
                PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                    doc.edge(eid).map(|e| e.body_id)
                }
            }?;
            let bidx = doc.bodies.iter().position(|b| b.id == bid)?;
            return Some(PartKey::model_body(primary_id, bidx as u32));
        }
        Some(PartKey::whole_model(primary_id))
    }

    fn bind_picked_face(&self, fid: FaceId) -> Option<SelectionBinding> {
        let doc = &self.assets.model.as_ref()?.doc;
        if let Some(prov) = &doc.composed_provenance
            && let Some((part_key, local_fid)) = prov.face_to_local.get(&fid)
            && let Some(part_state) = self.assets.part_cads.get(&part_key.model_id)
        {
            return part_state
                .doc
                .bind_face_for_model(Some(part_key.model_id.as_str()), *local_fid);
        }
        doc.bind_face(fid)
    }

    fn bind_picked_edge(&self, eid: EdgeId) -> Option<SelectionBinding> {
        let doc = &self.assets.model.as_ref()?.doc;
        if let Some(prov) = &doc.composed_provenance
            && let Some((part_key, local_eid)) = prov.edge_to_local.get(&eid)
            && let Some(part_state) = self.assets.part_cads.get(&part_key.model_id)
        {
            return part_state
                .doc
                .bind_edge_for_model(Some(part_key.model_id.as_str()), *local_eid);
        }
        doc.bind_edge(eid)
    }

    fn bind_picked_loop(&self, lid: LoopId) -> Option<SelectionBinding> {
        let doc = &self.assets.model.as_ref()?.doc;
        if let Some(prov) = &doc.composed_provenance
            && let Some((part_key, local_lid)) = prov.loop_to_local.get(&lid)
            && let Some(part_state) = self.assets.part_cads.get(&part_key.model_id)
        {
            return part_state
                .doc
                .bind_loop_for_model(Some(part_key.model_id.as_str()), *local_lid);
        }
        doc.bind_loop(lid)
    }

    fn handle_viewport_pick_click(&mut self, picked: Option<PickTarget>) -> PickPostAction {
        let mut post = PickPostAction::default();
        let Some(target) = picked else {
            if self.selection.pick_mode == ViewportPickMode::InspectEntity {
                self.highlight.selected = None;
            }
            return post;
        };

        let Some(m) = &self.assets.model else {
            return post;
        };
        let doc = std::sync::Arc::clone(&m.doc);
        let topo = std::sync::Arc::clone(&m.topo);

        match self.selection.pick_mode {
            ViewportPickMode::InspectEntity => {
                if let Some(pk) = self.part_key_for_pick_target(&target) {
                    self.selection.selected_setup_part = Some(pk);
                }
                self.highlight.selected = Some(target);
                self.selection.inspector_focus = InspectorFocus::CadEntity;
            }
            ViewportPickMode::SetupWcsZ { setup_idx } => {
                if setup_idx < self.project().setups.len() {
                    let axis_opt = match target {
                        PickTarget::Face(fid) => {
                            self.bind_picked_face(fid).map(WcsAxisRef::FaceAxis)
                        }
                        PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                            self.bind_picked_edge(eid).map(WcsAxisRef::EdgeDirection)
                        }
                    };
                    if let Some(z_axis_ref) = axis_opt {
                        let mut next_wcs = self.project().setups[setup_idx].wcs.clone();
                        if let WcsOrientationMode::SelectZAndX { z_ref, .. } =
                            &mut next_wcs.orientation
                        {
                            *z_ref = z_axis_ref;
                        }
                        let _ = self.execute_command(ProjectCommand::ConfigureSetupWcs {
                            setup_idx,
                            wcs_slot: None,
                            wcs: Some(Box::new(next_wcs)),
                            heights: None,
                            emit_probe_datum_macro: None,
                        });
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                    }
                }
            }
            ViewportPickMode::SetupWcsX { setup_idx } => {
                if setup_idx < self.project().setups.len() {
                    let axis_opt = match target {
                        PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                            self.bind_picked_edge(eid).map(WcsAxisRef::EdgeDirection)
                        }
                        PickTarget::Face(fid) => {
                            self.bind_picked_face(fid).map(WcsAxisRef::FaceAxis)
                        }
                    };
                    if let Some(x_axis_ref) = axis_opt {
                        let mut next_wcs = self.project().setups[setup_idx].wcs.clone();
                        if let WcsOrientationMode::SelectZAndX { x_ref, .. } =
                            &mut next_wcs.orientation
                        {
                            *x_ref = Some(x_axis_ref);
                        }
                        let _ = self.execute_command(ProjectCommand::ConfigureSetupWcs {
                            setup_idx,
                            wcs_slot: None,
                            wcs: Some(Box::new(next_wcs)),
                            heights: None,
                            emit_probe_datum_macro: None,
                        });
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                    }
                }
            }
            ViewportPickMode::SetupWcsXyPlane { setup_idx } => {
                if let PickTarget::Face(fid) = target
                    && setup_idx < self.project().setups.len()
                    && let Some(bind) = self.bind_picked_face(fid)
                {
                    let mut next_wcs = self.project().setups[setup_idx].wcs.clone();
                    if let WcsOrientationMode::SelectXYPlane { face_ref, .. } =
                        &mut next_wcs.orientation
                    {
                        *face_ref = bind;
                    }
                    let _ = self.execute_command(ProjectCommand::ConfigureSetupWcs {
                        setup_idx,
                        wcs_slot: None,
                        wcs: Some(Box::new(next_wcs)),
                        heights: None,
                        emit_probe_datum_macro: None,
                    });
                    self.selection.pick_mode = ViewportPickMode::InspectEntity;
                }
            }
            ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx } => {
                if setup_idx < self.project().setups.len() {
                    let edge_opt = match target {
                        PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                            self.bind_picked_edge(eid)
                        }
                        PickTarget::Face(_) => None,
                    };
                    if let Some(bind) = edge_opt {
                        let mut next_wcs = self.project().setups[setup_idx].wcs.clone();
                        if let WcsOrientationMode::SelectXYPlane { x_edge_ref, .. } =
                            &mut next_wcs.orientation
                        {
                            *x_edge_ref = Some(bind);
                        }
                        let _ = self.execute_command(ProjectCommand::ConfigureSetupWcs {
                            setup_idx,
                            wcs_slot: None,
                            wcs: Some(Box::new(next_wcs)),
                            heights: None,
                            emit_probe_datum_macro: None,
                        });
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                    }
                }
            }
            ViewportPickMode::SetupWcsOriginFeature { setup_idx } => {
                if setup_idx < self.project().setups.len() {
                    let feat_opt = match target {
                        PickTarget::Face(fid) => {
                            if let Some(f) = doc.face(fid)
                                && matches!(
                                    f.surface,
                                    SurfaceKind::Cylinder {
                                        is_internal: true,
                                        ..
                                    }
                                )
                            {
                                self.bind_picked_face(fid).map(|b| {
                                    WcsFeaturePointRef::HoleAxisCenter {
                                        hole_face: b,
                                        top_rim: true,
                                    }
                                })
                            } else {
                                None
                            }
                        }
                        PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => {
                            doc.edge(eid).and_then(|e| {
                                let b = self.bind_picked_edge(eid)?;
                                if matches!(e.curve, CurveKind::CircleArc { .. }) {
                                    Some(WcsFeaturePointRef::CircleCenter(b))
                                } else {
                                    Some(WcsFeaturePointRef::EdgeMidpoint(b))
                                }
                            })
                        }
                    };
                    if let Some(feature) = feat_opt {
                        let mut next_wcs = self.project().setups[setup_idx].wcs.clone();
                        next_wcs.origin = WcsOriginMode::SelectedCadFeature { feature };
                        let _ = self.execute_command(ProjectCommand::ConfigureSetupWcs {
                            setup_idx,
                            wcs_slot: None,
                            wcs: Some(Box::new(next_wcs)),
                            heights: None,
                            emit_probe_datum_macro: None,
                        });
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                    }
                }
            }
            ViewportPickMode::OpPlanarFaces { setup_idx, op_idx } => {
                if let PickTarget::Face(fid) = target
                    && let Some(bind) = self.bind_picked_face(fid)
                {
                    let match_idx = bind.last_index;
                    let match_mid = bind.model_id.clone();
                    self.apply_geometry_pick_toggle(
                        setup_idx,
                        op_idx,
                        "Toggle Planar Face Selection",
                        GeometrySelectionItem::PlanarFace { binding: bind },
                        Some(move |s: &GeometrySelectionItem| {
                            matches!(s, GeometrySelectionItem::PlanarFace { binding } if binding.last_index == match_idx && binding.model_id == match_mid)
                        }),
                    );
                }
            }
            ViewportPickMode::OpClosedLoops { setup_idx, op_idx } => {
                let lid_opt = match target {
                    PickTarget::Loop { loop_id, .. } => Some(loop_id),
                    PickTarget::Edge(eid) => doc.edge(eid).and_then(|e| e.loops.first().copied()),
                    _ => None,
                };
                if let Some(lid) = lid_opt
                    && let Some(bind) = self.bind_picked_loop(lid)
                {
                    let match_idx = bind.last_index;
                    let match_mid = bind.model_id.clone();
                    self.apply_geometry_pick_toggle(
                        setup_idx,
                        op_idx,
                        "Toggle Closed Loop Selection",
                        GeometrySelectionItem::ClosedLoop {
                            binding: bind,
                            reverse: false,
                            side_flip: false,
                        },
                        Some(move |s: &GeometrySelectionItem| {
                            matches!(s, GeometrySelectionItem::ClosedLoop { binding, .. } if binding.last_index == match_idx && binding.model_id == match_mid)
                        }),
                    );
                }
            }
            ViewportPickMode::OpOpenChain {
                setup_idx,
                op_idx,
                start_edge,
            } => {
                let eid_opt = match target {
                    PickTarget::Edge(eid) => Some(eid),
                    PickTarget::Loop { seed_edge, .. } => Some(seed_edge),
                    _ => None,
                };
                if let Some(eid) = eid_opt {
                    match start_edge {
                        None => {
                            self.selection.pick_mode = ViewportPickMode::OpOpenChain {
                                setup_idx,
                                op_idx,
                                start_edge: Some(eid),
                            };
                        }
                        Some(se) => {
                            if let Some(chain_uses) = topo.find_open_edge_chain(&doc, se, eid)
                                && let (Some(sb), Some(eb), Some(s_rec)) = (
                                    self.bind_picked_edge(se),
                                    self.bind_picked_edge(eid),
                                    doc.edge(se),
                                )
                            {
                                let body_id = s_rec.body_id;
                                self.apply_geometry_pick_toggle(
                                    setup_idx,
                                    op_idx,
                                    "Add Open Edge Chain",
                                    GeometrySelectionItem::OpenChain {
                                        body_id,
                                        start_edge: sb,
                                        end_edge: eb,
                                        resolved_edges: chain_uses,
                                        reverse: false,
                                        side_flip: false,
                                    },
                                    Option::<fn(&GeometrySelectionItem) -> bool>::None,
                                );
                            } else {
                                self.logs.push(format!(
                                    "Could not find connected open edge path from Edge #{} to Edge #{}.",
                                    se.0, eid.0
                                ));
                            }
                            self.selection.pick_mode = ViewportPickMode::OpOpenChain {
                                setup_idx,
                                op_idx,
                                start_edge: None,
                            };
                        }
                    }
                }
            }
            ViewportPickMode::OpCylindricalHoles { setup_idx, op_idx } => {
                if let PickTarget::Face(fid) = target
                    && let Some(bind) = self.bind_picked_face(fid)
                {
                    let match_idx = bind.last_index;
                    let match_mid = bind.model_id.clone();
                    self.apply_geometry_pick_toggle(
                        setup_idx,
                        op_idx,
                        "Toggle Cylindrical Hole",
                        GeometrySelectionItem::CylindricalHole { binding: bind },
                        Some(move |s: &GeometrySelectionItem| {
                            matches!(s, GeometrySelectionItem::CylindricalHole { binding } if binding.last_index == match_idx && binding.model_id == match_mid)
                        }),
                    );
                }
            }
            ViewportPickMode::PlaceContourTab { .. } | ViewportPickMode::SketchAuthor { .. } => {}
            ViewportPickMode::PickSketchHostFace { setup_idx } => {
                if let PickTarget::Face(fid) = target
                    && let Some(face) = doc.face(fid)
                    && matches!(face.surface, SurfaceKind::Plane { .. })
                    && let Some(bind) = self.bind_picked_face(fid)
                {
                    let setup_id = self
                        .project()
                        .setups
                        .get(setup_idx)
                        .map_or_else(|| "setup_1".to_string(), |s| s.id.clone());
                    let n = self.project().sketches.len() + 1;
                    let mut sk = SketchLayer::new(
                        String::new(),
                        format!("Sketch {n} (Face #{})", fid.0),
                        setup_id.clone(),
                    );
                    sk.anchor = SketchAnchor::PlanarFace {
                        setup_id,
                        face_binding: cad_binding_to_sketch_face(&bind),
                        origin_mode: FaceSketchOriginMode::FaceCentroid,
                        x_axis_clock_deg: 0.0,
                        z_offset: ParamLength::from_mm(0.0),
                    };
                    if let Ok(CommandOutcome::SketchAdded {
                        sketch_idx: sk_idx,
                        name: sk_name,
                        ..
                    }) = self.execute_command_with_context(
                        ProjectCommand::AddSketch {
                            sketch: Box::new(sk),
                            initial_transform: None,
                            undo_label: Some("Create Sketch on 3D Face".to_string()),
                        },
                        None,
                    ) {
                        self.selection.inspector_focus =
                            InspectorFocus::Sketch { sketch_idx: sk_idx };
                        self.selection.selected_sketch_entity_idx = None;
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                        self.workers.cached_frame_geo = None;
                        post.align_sketch = Some(sk_idx);
                        self.logs.push(format!(
                            "Attached associative 2D Sketch '{sk_name}' to planar B-Rep Face #{}.",
                            fid.0
                        ));
                    }
                } else {
                    self.logs.push(
                        "Sketch on 3D Face requires clicking a planar B-Rep face.".to_string(),
                    );
                }
            }
            ViewportPickMode::RebindSketchHostFace { sketch_idx } => {
                if let PickTarget::Face(fid) = target
                    && sketch_idx < self.project().sketches.len()
                    && let Some(face) = doc.face(fid)
                    && matches!(face.surface, SurfaceKind::Plane { .. })
                    && let Some(bind) = self.bind_picked_face(fid)
                {
                    let setup_id = self.project().sketches[sketch_idx]
                        .anchor
                        .setup_id()
                        .to_string();
                    let new_anchor = SketchAnchor::PlanarFace {
                        setup_id,
                        face_binding: cad_binding_to_sketch_face(&bind),
                        origin_mode: FaceSketchOriginMode::FaceCentroid,
                        x_axis_clock_deg: 0.0,
                        z_offset: ParamLength::from_mm(0.0),
                    };
                    if self
                        .execute_command_with_context(
                            ProjectCommand::UpdateSketchMetadata {
                                sketch_idx,
                                name: None,
                                visible: None,
                                cut_depth_default: None,
                                anchor: Some(new_anchor),
                                undo_label: Some("Attach Sketch to 3D Face".to_string()),
                                undo_coalesce_key: None,
                            },
                            None,
                        )
                        .is_ok()
                    {
                        self.selection.pick_mode = ViewportPickMode::InspectEntity;
                        self.workers.cached_frame_geo = None;
                        post.align_sketch = Some(sketch_idx);
                    }
                }
            }
            ViewportPickMode::PickKeepOutGeometry { region_idx } => match target {
                PickTarget::Face(fid) => {
                    let is_cyl_hole = doc.face(fid).is_some_and(|f| {
                        matches!(
                            f.surface,
                            SurfaceKind::Cylinder {
                                is_internal: true,
                                ..
                            }
                        )
                    });
                    if let Some(bind) = self.bind_picked_face(fid) {
                        let match_idx = bind.last_index;
                        let match_mid = bind.model_id.clone();
                        if is_cyl_hole {
                            self.apply_keepout_region_pick_toggle(
                                region_idx,
                                "Toggle Cylindrical Hole",
                                GeometrySelectionItem::CylindricalHole { binding: bind },
                                move |s| {
                                    matches!(s, GeometrySelectionItem::CylindricalHole { binding } if binding.last_index == match_idx && binding.model_id == match_mid)
                                },
                            );
                        } else {
                            self.apply_keepout_region_pick_toggle(
                                region_idx,
                                "Toggle Planar Face",
                                GeometrySelectionItem::PlanarFace { binding: bind },
                                move |s| {
                                    matches!(s, GeometrySelectionItem::PlanarFace { binding } if binding.last_index == match_idx && binding.model_id == match_mid)
                                },
                            );
                        }
                    }
                }
                PickTarget::Loop { loop_id, .. } => {
                    if let Some(bind) = self.bind_picked_loop(loop_id) {
                        let match_idx = bind.last_index;
                        let match_mid = bind.model_id.clone();
                        self.apply_keepout_region_pick_toggle(
                            region_idx,
                            "Toggle Closed Loop",
                            GeometrySelectionItem::ClosedLoop {
                                binding: bind,
                                reverse: false,
                                side_flip: false,
                            },
                            move |s| {
                                matches!(s, GeometrySelectionItem::ClosedLoop { binding, .. } if binding.last_index == match_idx && binding.model_id == match_mid)
                            },
                        );
                    }
                }
                PickTarget::Edge(eid) => {
                    if let Some(lid) = doc.edge(eid).and_then(|e| e.loops.first().copied())
                        && let Some(bind) = self.bind_picked_loop(lid)
                    {
                        let match_idx = bind.last_index;
                        let match_mid = bind.model_id.clone();
                        self.apply_keepout_region_pick_toggle(
                            region_idx,
                            "Toggle Closed Loop",
                            GeometrySelectionItem::ClosedLoop {
                                binding: bind,
                                reverse: false,
                                side_flip: false,
                            },
                            move |s| {
                                matches!(s, GeometrySelectionItem::ClosedLoop { binding, .. } if binding.last_index == match_idx && binding.model_id == match_mid)
                            },
                        );
                    }
                }
            },
            ViewportPickMode::PickSetupAlignEdge {
                setup_idx,
                target_axis,
            } => {
                let eid_opt = match target {
                    PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => Some(eid),
                    PickTarget::Face(_) => None,
                };
                if let Some(eid) = eid_opt
                    && let Some(edge_dir_cad) = Self::extract_edge_direction_cad(&doc, eid)
                {
                    let sub = self.apply_setup_align_edge_dir(setup_idx, edge_dir_cad, target_axis);
                    post.sync_viewport |= sub.sync_viewport;
                } else {
                    self.logs.push(
                        "Align Setup Model Edge requires clicking a straight 3D edge.".to_string(),
                    );
                }
            }
            ViewportPickMode::PickStockAlignEdge {
                setup_idx,
                target_axis,
            } => {
                let eid_opt = match target {
                    PickTarget::Edge(eid) | PickTarget::Loop { seed_edge: eid, .. } => Some(eid),
                    PickTarget::Face(_) => None,
                };
                if let Some(eid) = eid_opt
                    && let Some(edge_dir_cad) = Self::extract_edge_direction_cad(&doc, eid)
                {
                    let sub = self.apply_stock_align_edge_dir(setup_idx, edge_dir_cad, target_axis);
                    post.sync_viewport |= sub.sync_viewport;
                } else {
                    self.logs
                        .push("Align Stock Edge requires clicking a straight 3D edge.".to_string());
                }
            }
            ViewportPickMode::PickSetupLayFlatFace { .. }
            | ViewportPickMode::PickStockAlignFace { .. }
            | ViewportPickMode::PlaceFixtureClamp { .. }
            | ViewportPickMode::Measure => {}
        }
        post
    }

    fn extract_edge_direction_cad(doc: &chip_cad::CadDocument, eid: EdgeId) -> Option<DVec3> {
        let edge = doc.edge(eid)?;
        let raw = match edge.curve {
            CurveKind::Line { start_mm, end_mm } => end_mm - start_mm,
            CurveKind::CircleArc {
                start_mm,
                end_mm,
                is_full_circle: false,
                ..
            } => end_mm - start_mm,
            _ => edge.signature.normal_or_axis,
        };
        if raw.is_finite() && raw.length_squared() > 1e-12 {
            Some(raw.normalize())
        } else {
            None
        }
    }

    pub(super) fn apply_setup_lay_flat_face_normal(
        &mut self,
        setup_idx: usize,
        normal_cad: DVec3,
    ) -> PickPostAction {
        let mut post = PickPostAction::default();
        if setup_idx >= self.project().setups.len() {
            return post;
        }
        let Some(m) = &self.assets.model else {
            return post;
        };
        let is_composed = m.doc.composed_provenance.is_some();
        if let Some(sel_key) = self.selection.selected_setup_part.clone()
            && (is_composed
                || !self.project().setups[setup_idx].part_placements.is_empty()
                || self.assets.part_cads.len() > 1
                || self
                    .assets
                    .part_cads
                    .values()
                    .any(|p| p.doc.bodies.len() > 1))
        {
            let part_docs: std::collections::BTreeMap<
                String,
                std::sync::Arc<chip_cad::CadDocument>,
            > = self
                .assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
            let effective = self
                .project()
                .effective_setup_part_placements(setup_idx, &part_docs);
            let cur_pl = effective
                .iter()
                .find(|p| p.part_key() == sel_key)
                .cloned()
                .unwrap_or_else(|| chip_cam::SetupPartPlacement {
                    model_id: sel_key.model_id.clone(),
                    body_index: sel_key.body_index,
                    instance_id: sel_key.instance_id.clone(),
                    ..chip_cam::SetupPartPlacement::default()
                });
            let old_pose = cur_pl.transform;
            let normal_posed = if is_composed {
                normal_cad.normalize_or_zero()
            } else {
                let sx = if cur_pl.mirror_x { -1.0 } else { 1.0 };
                let sy = if cur_pl.mirror_y { -1.0 } else { 1.0 };
                old_pose
                    .transform_dir(DVec3::new(
                        normal_cad.x * sx,
                        normal_cad.y * sy,
                        normal_cad.z,
                    ))
                    .normalize_or_zero()
            };
            if normal_posed.length_squared() <= 1e-12 {
                return post;
            }
            let posed_aabb = cur_pl.posed_aabb_in_map(&part_docs);
            let pivot = if posed_aabb.is_valid() {
                posed_aabb.center()
            } else {
                DVec3::ZERO
            };
            let laid = old_pose.laid_flat_normal_to_neg_z(normal_posed, pivot);
            let laid_pl = chip_cam::SetupPartPlacement {
                transform: laid,
                ..cur_pl
            };
            let laid_aabb = laid_pl.posed_aabb_in_map(&part_docs);
            let final_pose = if laid_aabb.is_valid() {
                laid.dropped_bottom_to_z0_for_aabb(laid_aabb)
            } else {
                laid
            };
            if final_pose.validate().is_err() {
                return post;
            }
            let part_cads_owned: std::collections::BTreeMap<String, chip_cad::CadDocument> =
                part_docs
                    .iter()
                    .map(|(k, v)| (k.clone(), (**v).clone()))
                    .collect();
            let qctx = chip_project::QueryContext::empty().with_cad_docs(&part_cads_owned);
            let _ = self.doc_session.execute_with_context(
                ProjectCommand::SetSetupPartPlacement {
                    setup_idx,
                    model_id: sel_key.model_id.clone(),
                    body_index: sel_key.body_index,
                    instance_id: sel_key.instance_id.clone(),
                    transform: Some(final_pose),
                    patch: None,
                    mirror_x: None,
                    mirror_y: None,
                    included: None,
                    z_ground: None,
                    undo_label: Some("Lay Setup Part Flat on Face".to_string()),
                },
                &qctx,
            );
            self.assets.invalidate_composed_cache();
            self.assets
                .sync_active_setup_composed_model(self.doc_session.doc(), setup_idx);
            self.selection.pick_mode = ViewportPickMode::InspectEntity;
            self.workers.cached_frame_geo = None;
            post.sync_viewport = true;
            self.logs.push(format!(
                "Laid part '{}' flat on clicked face in Setup '{}' and dropped bottom to Z = 0.",
                sel_key.model_id,
                self.project().setups[setup_idx].name
            ));
            return post;
        }
        let setup = &self.project().setups[setup_idx];
        let old_pose = setup.model_transform;
        let normal_posed = old_pose.transform_dir(normal_cad).normalize_or_zero();
        if normal_posed.length_squared() <= 1e-12 {
            return post;
        }
        let posed_aabb = old_pose.posed_aabb_for_doc(&m.doc, &setup.target_bodies);
        let pivot = if posed_aabb.is_valid() {
            posed_aabb.center()
        } else {
            DVec3::ZERO
        };
        let laid = old_pose.laid_flat_normal_to_neg_z(normal_posed, pivot);
        let laid_aabb = laid.posed_aabb_for_doc(&m.doc, &setup.target_bodies);
        let final_pose = if laid_aabb.is_valid() {
            laid.dropped_bottom_to_z0_for_aabb(laid_aabb)
        } else {
            laid
        };
        if final_pose.validate().is_err() {
            return post;
        }
        let _ = self.doc_session.execute(ProjectCommand::SetSetupModelPose {
            setup_idx,
            transform: Some(final_pose),
            patch: None,
            undo_label: Some("Lay Setup Model Flat on Face".to_string()),
        });
        self.selection.pick_mode = ViewportPickMode::InspectEntity;
        self.workers.cached_frame_geo = None;
        post.sync_viewport = true;
        post.fit_scene = true;
        self.logs.push(format!(
            "Laid Setup '{}' model flat on clicked face (normal {:+.3}, {:+.3}, {:+.3}) and dropped bottom to Z = 0.",
            self.project().setups[setup_idx].name, normal_posed.x, normal_posed.y, normal_posed.z
        ));
        post
    }

    pub(super) fn apply_setup_align_edge_dir(
        &mut self,
        setup_idx: usize,
        edge_dir_cad: DVec3,
        target_axis: AlignEdgeTarget,
    ) -> PickPostAction {
        let mut post = PickPostAction::default();
        if setup_idx >= self.project().setups.len() {
            return post;
        }
        let Some(m) = &self.assets.model else {
            return post;
        };
        let is_composed = m.doc.composed_provenance.is_some();
        if let Some(sel_key) = self.selection.selected_setup_part.clone()
            && (is_composed
                || !self.project().setups[setup_idx].part_placements.is_empty()
                || self.assets.part_cads.len() > 1
                || self
                    .assets
                    .part_cads
                    .values()
                    .any(|p| p.doc.bodies.len() > 1))
        {
            let part_docs: std::collections::BTreeMap<
                String,
                std::sync::Arc<chip_cad::CadDocument>,
            > = self
                .assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
            let effective = self
                .project()
                .effective_setup_part_placements(setup_idx, &part_docs);
            let cur_pl = effective
                .iter()
                .find(|p| p.part_key() == sel_key)
                .cloned()
                .unwrap_or_else(|| chip_cam::SetupPartPlacement {
                    model_id: sel_key.model_id.clone(),
                    body_index: sel_key.body_index,
                    instance_id: sel_key.instance_id.clone(),
                    ..chip_cam::SetupPartPlacement::default()
                });
            let old_pose = cur_pl.transform;
            let edge_dir_posed = if is_composed {
                edge_dir_cad.normalize_or_zero()
            } else {
                let sx = if cur_pl.mirror_x { -1.0 } else { 1.0 };
                let sy = if cur_pl.mirror_y { -1.0 } else { 1.0 };
                old_pose
                    .transform_dir(DVec3::new(
                        edge_dir_cad.x * sx,
                        edge_dir_cad.y * sy,
                        edge_dir_cad.z,
                    ))
                    .normalize_or_zero()
            };
            let posed_aabb = cur_pl.posed_aabb_in_map(&part_docs);
            let pivot = if posed_aabb.is_valid() {
                posed_aabb.center()
            } else {
                DVec3::ZERO
            };
            match old_pose.aligned_edge_to_axis(edge_dir_posed, target_axis.unit_vec(), pivot) {
                Ok(next_pose) => {
                    let part_cads_owned: std::collections::BTreeMap<String, chip_cad::CadDocument> =
                        part_docs
                            .iter()
                            .map(|(k, v)| (k.clone(), (**v).clone()))
                            .collect();
                    let qctx = chip_project::QueryContext::empty().with_cad_docs(&part_cads_owned);
                    let _ = self.doc_session.execute_with_context(
                        ProjectCommand::SetSetupPartPlacement {
                            setup_idx,
                            model_id: sel_key.model_id.clone(),
                            body_index: sel_key.body_index,
                            instance_id: sel_key.instance_id.clone(),
                            transform: Some(next_pose),
                            patch: None,
                            mirror_x: None,
                            mirror_y: None,
                            included: None,
                            z_ground: None,
                            undo_label: Some("Align Setup Part Edge".to_string()),
                        },
                        &qctx,
                    );
                    self.assets.invalidate_composed_cache();
                    self.assets
                        .sync_active_setup_composed_model(self.doc_session.doc(), setup_idx);
                    self.selection.pick_mode = ViewportPickMode::InspectEntity;
                    self.workers.cached_frame_geo = None;
                    post.sync_viewport = true;
                    self.logs.push(format!(
                        "Aligned part '{}' edge along {} in Setup '{}'.",
                        sel_key.model_id,
                        target_axis.label(),
                        self.project().setups[setup_idx].name
                    ));
                }
                Err(err) => {
                    self.logs
                        .push(format!("Could not align Setup part edge: {err}"));
                }
            }
            return post;
        }
        let setup = &self.project().setups[setup_idx];
        let old_pose = setup.model_transform;
        let edge_dir_posed = old_pose.transform_dir(edge_dir_cad).normalize_or_zero();
        let posed_aabb = old_pose.posed_aabb_for_doc(&m.doc, &setup.target_bodies);
        let pivot = if posed_aabb.is_valid() {
            posed_aabb.center()
        } else {
            DVec3::ZERO
        };
        match old_pose.aligned_edge_to_axis(edge_dir_posed, target_axis.unit_vec(), pivot) {
            Ok(next_pose) => {
                let _ = self.doc_session.execute(ProjectCommand::SetSetupModelPose {
                    setup_idx,
                    transform: Some(next_pose),
                    patch: None,
                    undo_label: Some("Align Setup Model Edge".to_string()),
                });
                self.selection.pick_mode = ViewportPickMode::InspectEntity;
                self.workers.cached_frame_geo = None;
                post.sync_viewport = true;
                self.logs.push(format!(
                    "Aligned Setup '{}' model edge along {}.",
                    self.project().setups[setup_idx].name,
                    target_axis.label()
                ));
            }
            Err(err) => {
                self.logs
                    .push(format!("Could not align Setup model edge: {err}"));
            }
        }
        post
    }

    fn apply_stock_align_face_normal(
        &mut self,
        setup_idx: usize,
        normal_cad: DVec3,
    ) -> PickPostAction {
        let mut post = PickPostAction::default();
        if setup_idx >= self.project().setups.len() {
            return post;
        }
        let Some(m) = &self.assets.model else {
            return post;
        };
        let setup = &self.project().setups[setup_idx];
        let Ok(rs) = setup.resolve_with_sketches(
            &m.doc,
            &self.project().sketches,
            self.project().display_units,
        ) else {
            return post;
        };
        let target_z_wcs = rs.frame.world_to_local_dir(normal_cad).normalize_or_zero();
        if target_z_wcs.length_squared() <= 1e-12 {
            return post;
        }
        let old_xf = setup.stock_transform;
        let old_r = old_xf.rotation_matrix();
        let cur_z_wcs = (old_r * DVec3::Z).normalize_or_zero();
        let dot = cur_z_wcs.dot(target_z_wcs).clamp(-1.0, 1.0);
        let delta = if dot > 1.0 - 1e-9 {
            DMat3::IDENTITY
        } else if dot < -1.0 + 1e-9 {
            let perp = if cur_z_wcs.dot(DVec3::X).abs() < 0.9 {
                cur_z_wcs.cross(DVec3::X).normalize()
            } else {
                cur_z_wcs.cross(DVec3::Y).normalize()
            };
            DMat3::from_axis_angle(perp, std::f64::consts::PI)
        } else {
            DMat3::from_quat(DQuat::from_rotation_arc(cur_z_wcs, target_z_wcs))
        };
        let new_r = delta * old_r;
        let next_xf = StockTransform::with_euler_deg(
            rotation_matrix_to_xyz_euler_deg(new_r),
            old_xf.translate_mm,
        );
        if next_xf.validate().is_err() {
            return post;
        }
        if self
            .execute_command(ProjectCommand::ConfigureSetupStock {
                setup_idx,
                stock: None,
                stock_transform: Some(next_xf),
            })
            .is_err()
        {
            return post;
        }
        self.selection.pick_mode = ViewportPickMode::InspectEntity;
        self.workers.cached_frame_geo = None;
        post.sync_viewport = true;
        self.logs.push(format!(
            "Aligned Setup '{}' stock +Z to clicked face normal ({:+.3}, {:+.3}, {:+.3}).",
            self.project().setups[setup_idx].name,
            target_z_wcs.x,
            target_z_wcs.y,
            target_z_wcs.z
        ));
        post
    }

    fn apply_stock_align_edge_dir(
        &mut self,
        setup_idx: usize,
        edge_dir_cad: DVec3,
        target_axis: AlignEdgeTarget,
    ) -> PickPostAction {
        let mut post = PickPostAction::default();
        if setup_idx >= self.project().setups.len() {
            return post;
        }
        let Some(m) = &self.assets.model else {
            return post;
        };
        let setup = &self.project().setups[setup_idx];
        let Ok(rs) = setup.resolve_with_sketches(
            &m.doc,
            &self.project().sketches,
            self.project().display_units,
        ) else {
            return post;
        };
        let edge_dir_wcs = rs
            .frame
            .world_to_local_dir(edge_dir_cad)
            .normalize_or_zero();
        if edge_dir_wcs.length_squared() <= 1e-12 {
            return post;
        }
        let old_xf = setup.stock_transform;
        let old_r = old_xf.rotation_matrix();
        let stock_z_wcs = (old_r * DVec3::Z).normalize_or_zero();
        let stock_axis_wcs = (old_r * target_axis.unit_vec()).normalize_or_zero();
        let proj = edge_dir_wcs - stock_z_wcs * edge_dir_wcs.dot(stock_z_wcs);
        if proj.length_squared() <= 1e-10 {
            self.logs.push(
                "Selected edge is parallel to stock +Z axis and cannot clock stock XY.".to_string(),
            );
            return post;
        }
        let proj_u = proj.normalize();
        let sin_a = stock_axis_wcs.cross(proj_u).dot(stock_z_wcs);
        let cos_a = stock_axis_wcs.dot(proj_u);
        let angle_deg = sin_a.atan2(cos_a).to_degrees();
        if let Ok(next_xf) = old_xf.rotated_axis_angle_deg(stock_z_wcs, angle_deg)
            && self
                .execute_command(ProjectCommand::ConfigureSetupStock {
                    setup_idx,
                    stock: None,
                    stock_transform: Some(next_xf),
                })
                .is_ok()
        {
            self.selection.pick_mode = ViewportPickMode::InspectEntity;
            self.workers.cached_frame_geo = None;
            post.sync_viewport = true;
            self.logs.push(format!(
                "Aligned Setup '{}' stock {} axis to clicked edge ({:+.2} deg).",
                self.project().setups[setup_idx].name,
                target_axis.label(),
                angle_deg
            ));
        }
        post
    }
}
