use std::borrow::Cow;

use chip_cam::{
    BoundaryPreviewInput, FixtureKind, GeometrySelectionItem, Operation, ResolvedHeights,
    ResolvedSetup, SharedAvoidPreviewInput, extract_selection_features_with_sketches,
    resolve_sketch_world_frame, resolve_sketch_world_frame_with_doc,
};
use chip_math::{Aabb3, DMat4, DVec3, RigidFrame3};
use chip_sketch::SketchAnchor;

use super::{effective_setup_for_indexed_preview, resolve_effective_viewport_rotary};
use crate::{
    app::ChipCutterApp,
    camera::StandardView,
    panels::{InspectorFocus, OperationTab, SetupTab, ViewportPickMode},
    viewport::{
        FixtureVisualMesh, ProbedPinDatumVisual, SketchLayerVisual, ToolpathRenderEntry,
        ZPlaneVisual,
    },
};

fn extend_aabb_corners(bounds: &mut Aabb3, src: &Aabb3, xf: impl Fn(DVec3) -> DVec3) {
    if !src.is_valid() {
        return;
    }
    for x in [src.min.x, src.max.x] {
        for y in [src.min.y, src.max.y] {
            for z in [src.min.z, src.max.z] {
                bounds.extend_point(xf(DVec3::new(x, y, z)));
            }
        }
    }
}

impl ChipCutterApp {
    /// Returns `true` when the active Setup's stock envelope should be displayed in the 3D
    /// viewport and included in workspace bounds (always true once a 3D model or 2D sketch exists,
    /// or when the user explicitly configured fixed stock dimensions prior to loading a model).
    fn should_display_setup_stock(&self) -> bool {
        if self.has_geometry() {
            return true;
        }
        self.project
            .setups
            .get(self.selection.active_setup_idx)
            .is_some_and(|s| {
                matches!(
                    s.stock,
                    chip_cam::StockConfig::FixedBox { .. }
                        | chip_cam::StockConfig::FixedCylinder { .. }
                )
            })
    }

    /// Computes the combined world-space bounding box (`mm`) of the active workspace:
    /// posed primary 3D model, active Setup stock, all enabled resolved 3D fixtures, and
    /// visible 2D sketches when no 3D model is loaded.
    pub fn compute_active_workspace_bounds_world(&mut self) -> Option<Aabb3> {
        let cached = self.ensure_frame_geo_cached();
        let mut bounds = Aabb3::EMPTY;

        if let Some(m) = &self.assets.model
            && m.doc.aabb_mm.is_valid()
        {
            let pose = self
                .project
                .setups
                .get(self.selection.active_setup_idx)
                .map(|s| s.model_transform)
                .unwrap_or_default();
            if pose.is_identity() {
                bounds.extend_point(m.doc.aabb_mm.min);
                bounds.extend_point(m.doc.aabb_mm.max);
            } else {
                extend_aabb_corners(&mut bounds, &m.doc.aabb_mm, |p| pose.transform_point(p));
            }
        }

        if let Some(Ok(rs)) = &cached.resolved_setup {
            let wcs_posed = rs.wcs_frame_posed();
            if self.should_display_setup_stock() {
                extend_aabb_corners(&mut bounds, &rs.stock.aabb_wcs(), |p| {
                    wcs_posed.local_to_world_point(p)
                });
            }
            for fix in &cached.resolved_fixtures {
                extend_aabb_corners(&mut bounds, &fix.aabb_wcs, |p| {
                    wcs_posed.local_to_world_point(p)
                });
            }
            if self.assets.model.is_none() {
                let pose_xf = if rs.model_pose != RigidFrame3::IDENTITY {
                    Some(rs.model_pose.to_dmat4_local_to_world())
                } else {
                    None
                };
                for sk in &self.project.sketches {
                    if !sk.visible {
                        continue;
                    }
                    let sk_aabb = sk.exact_aabb();
                    if !sk_aabb.is_valid() {
                        continue;
                    }
                    let mut wf = resolve_sketch_world_frame(false, sk, rs);
                    if let Some(pxf) = pose_xf
                        && matches!(sk.anchor, SketchAnchor::SetupXy { .. })
                    {
                        wf = wf.transformed_by(&pxf);
                    }
                    let aabb3 = Aabb3::new(
                        DVec3::new(sk_aabb.min.x, sk_aabb.min.y, 0.0),
                        DVec3::new(sk_aabb.max.x, sk_aabb.max.y, 0.0),
                    );
                    extend_aabb_corners(&mut bounds, &aabb3, |p| wf.local_to_world_point(p));
                }
            }
        }

        bounds.is_valid().then_some(bounds)
    }

    /// Resets the 3D viewport camera unconditionally to `StandardView::Isometric` locked to the
    /// active Setup's posed WCS horizon and frames the full active workspace (posed model, stock,
    /// and all enabled fixtures) without carrying over any previous view's orbit, pan, or zoom.
    pub fn reset_and_fit_isometric_workspace_camera(&mut self) {
        let cached = self.ensure_frame_geo_cached();
        self.camera.turntable_frame = cached
            .resolved_setup
            .as_ref()
            .and_then(|r| r.as_ref().ok())
            .map_or(RigidFrame3::IDENTITY, |rs| rs.wcs_frame_posed());
        self.camera.set_standard_view(StandardView::Isometric);
        if let Some(bounds) = self.compute_active_workspace_bounds_world() {
            self.camera.fit_aabb(&bounds);
        } else if let Some(m) = &self.assets.model
            && m.doc.aabb_mm.is_valid()
        {
            self.camera.fit_aabb(&m.doc.aabb_mm);
        }
    }

    pub fn sync_viewport_scene_state(&mut self) {
        if self.workspace_mode == crate::app::WorkspaceMode::GCodeBackplot {
            self.sync_backplot_viewport_scene_state();
            return;
        }
        let prev_fixture_count = self.highlight.fixture_meshes.len();
        let show_stock_for_setup = self.should_display_setup_stock();
        self.highlight.theme = self.theme;
        self.highlight.extra_selected_faces.clear();
        self.highlight.extra_selected_edges.clear();
        self.highlight.extra_selected_sketch_regions.clear();
        self.highlight.extra_selected_sketch_entities.clear();
        self.highlight.sketch_visuals.clear();
        self.highlight.fixture_meshes.clear();
        self.highlight.probed_pin_datum = None;
        self.highlight.chain_arrows.clear();
        self.highlight.z_planes_wcs.clear();
        self.highlight.boundary_preview = None;
        self.highlight.part_transform_gizmo = None;
        self.highlight.part_gizmo_preview_box = None;

        // 0. Resolve simulation visuals first so `sim_active` precedence is known before frame-geo
        //    caching, indexed auto-rotate, BoundaryPreviewOverlay, and ZPlaneVisual resolution.
        let mut sim_vis_rotary_deg = 0.0_f64;
        if self.effective_cad_arc().is_some()
            && self
                .project
                .setups
                .get(self.selection.active_setup_idx)
                .is_some()
        {
            let vis = if self.self_test.is_some() {
                self.sim_panel
                    .resolve_viewport_visuals_sync(&self.project, self.selection.active_setup_idx)
            } else {
                self.sim_panel
                    .resolve_viewport_visuals(&self.project, self.selection.active_setup_idx)
            };
            self.highlight.sim_active = vis.sim_active;
            self.highlight.sim_stock_source = vis.stock;
            self.highlight.sim_tool_mesh = vis.cutter;
            self.highlight.sim_trail_limit = vis.trail_limit;
            sim_vis_rotary_deg = vis.rotary_deg;
        } else {
            self.highlight.sim_active = false;
            self.highlight.sim_stock_source = None;
            self.highlight.sim_tool_mesh = None;
            self.highlight.sim_trail_limit = None;
        }
        let sim_active = self.highlight.is_sim_active();

        let cached_geo = self.ensure_frame_geo_cached();
        let resolved_opt = cached_geo
            .resolved_setup
            .as_ref()
            .and_then(|r| r.as_ref().ok());

        let focused_active_op: Option<&Operation> = match self.selection.inspector_focus {
            InspectorFocus::Operation { setup_idx, op_idx }
                if setup_idx == self.selection.active_setup_idx =>
            {
                self.project
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.operations.get(op_idx))
            }
            _ => None,
        };

        if let Some(rs) = resolved_opt {
            let posed_wcs = rs.wcs_frame_posed();
            self.highlight.cad_model_pose = rs.model_pose;
            self.highlight.wcs_frame = posed_wcs;
            self.camera.turntable_frame = posed_wcs;
            self.highlight.stock = show_stock_for_setup.then_some(rs.stock);
            self.highlight.rotary = rs.rotary;
            self.highlight.has_rotary_module_fixture = self
                .project
                .setups
                .get(self.selection.active_setup_idx)
                .is_some_and(|s| {
                    s.fixtures
                        .iter()
                        .any(|f| f.enabled && matches!(f.kind, FixtureKind::RotaryModule(_)))
                });

            let (eff_rotary_deg, _) = resolve_effective_viewport_rotary(
                sim_active,
                sim_vis_rotary_deg,
                self.session.prefs.auto_rotate_indexed_op,
                focused_active_op,
                rs.rotary,
            );
            self.highlight.sim_rotary_deg = eff_rotary_deg;

            let selected_fix_id = if matches!(
                self.selection.inspector_focus,
                InspectorFocus::Setup { setup_idx } if setup_idx == self.selection.active_setup_idx
            ) && self.selection.setup_tab == SetupTab::Fixtures
            {
                self.selection
                    .selected_fixture_idx
                    .and_then(|fi| {
                        self.project
                            .setups
                            .get(self.selection.active_setup_idx)
                            .and_then(|s| s.fixtures.get(fi))
                    })
                    .map(|f| f.id.as_str())
            } else {
                None
            };
            let colliding_fixture_ids: std::collections::HashSet<&str> = self
                .sim_panel
                .active_result
                .as_ref()
                .filter(|_| self.sim_panel.active_setup_idx == self.selection.active_setup_idx)
                .map(|res| res.colliding_fixture_ids().collect())
                .unwrap_or_default();
            let keepout_fixture_ids: &[String] = match self.selection.inspector_focus {
                InspectorFocus::KeepOutRegion { region_idx } => self
                    .project
                    .avoid_regions
                    .get(region_idx)
                    .map_or(&[], |sr| sr.fixture_ids.as_slice()),
                _ => &[],
            };
            for (idx, (sol, mesh_arc)) in cached_geo
                .resolved_fixtures
                .iter()
                .zip(cached_geo.fixture_mesh_arcs.iter())
                .enumerate()
            {
                let is_selected_fixture = selected_fix_id == Some(sol.fixture_id.as_str())
                    || keepout_fixture_ids.iter().any(|id| id == &sol.fixture_id);
                let plate_grid_overlay = cached_geo
                    .fixture_plate_overlays
                    .get(idx)
                    .and_then(|o| o.as_ref().map(std::sync::Arc::clone));
                self.highlight.fixture_meshes.push(FixtureVisualMesh {
                    revision: cached_geo.sig,
                    fixture_id: sol.fixture_id.clone(),
                    mesh: std::sync::Arc::clone(mesh_arc),
                    base_rgba: sol.color_rgba,
                    colliding: colliding_fixture_ids.contains(sol.fixture_id.as_str()),
                    selected: is_selected_fixture,
                    plate_grid_overlay,
                });
            }
            // Dimmed translucent visual context for excluded parts in multi-part/multi-body Setups.
            if let Some(setup) = self.project.setups.get(self.selection.active_setup_idx)
                && !setup.part_placements.is_empty()
            {
                let mut excluded_idx = 0_u64;
                for pl in &setup.part_placements {
                    if pl.included {
                        continue;
                    }
                    let Some(part_state) = self.assets.part_cads.get(&pl.model_id) else {
                        continue;
                    };
                    if let Some(dim_mesh) = build_excluded_part_dimmed_mesh(
                        &part_state.doc,
                        pl.body_index.map(|b| b as usize),
                        &pl.transform,
                        &posed_wcs,
                    ) {
                        excluded_idx += 1;
                        let pk = pl.part_key();
                        let is_sel = self.selection.selected_setup_part.as_ref() == Some(&pk);
                        self.highlight.fixture_meshes.push(FixtureVisualMesh {
                            revision: cached_geo.sig.wrapping_add(excluded_idx * 0x9e37_79b9),
                            fixture_id: format!(
                                "excluded_part::{}:{}",
                                pl.model_id,
                                pl.body_index.unwrap_or(0)
                            ),
                            mesh: std::sync::Arc::new(dim_mesh),
                            base_rgba: [0.45, 0.48, 0.54, 0.24],
                            colliding: false,
                            selected: is_sel,
                            plate_grid_overlay: None,
                        });
                    }
                }
            }
            if let Some(ref datum) = rs.probed_pin_datum {
                let plate_top_z_wcs = cached_geo
                    .resolved_fixtures
                    .iter()
                    .find(|f| f.fixture_id == datum.fixture_id)
                    .and_then(|f| f.plate_grid_overlay.as_ref().map(|ov| ov.z_top_wcs))
                    .unwrap_or_else(|| rs.stock.aabb_wcs().min.z);
                let pin_protrusion_mm = self
                    .project
                    .setups
                    .get(self.selection.active_setup_idx)
                    .and_then(|s| s.fixtures.iter().find(|f| f.id == datum.fixture_id))
                    .and_then(|f| match &f.kind {
                        FixtureKind::FixturePlate { pins, .. } => {
                            pins.iter().find(|p| p.id == datum.pin_id)
                        }
                        _ => None,
                    })
                    .map_or(6.0, |p| p.protrusion.value_mm);
                self.highlight.probed_pin_datum = Some(ProbedPinDatumVisual {
                    summary: datum.clone(),
                    plate_top_z_wcs,
                    pin_top_z_wcs: plate_top_z_wcs + pin_protrusion_mm.max(0.0),
                });
            }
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
            // For `SetupXy` sketches when auto-rotated to an Indexed 3+1 angle, keep the sketch
            // flat & upright in `rs.frame` at the upright indexed stock/model Z height.
            let upright_rs_for_xy: Option<ResolvedSetup> = focused_active_op.and_then(|op| {
                match effective_setup_for_indexed_preview(
                    rs,
                    self.session.prefs.auto_rotate_indexed_op,
                    sim_active,
                    op,
                ) {
                    Cow::Owned(mut v) => {
                        v.frame = rs.frame;
                        Some(v)
                    }
                    Cow::Borrowed(_) => None,
                }
            });
            for (si, sk) in self.project.sketches.iter().enumerate() {
                if sk.visible {
                    let rs_for_sk = match (&sk.anchor, &upright_rs_for_xy) {
                        (SketchAnchor::SetupXy { .. }, Some(u_rs)) => u_rs,
                        _ => rs,
                    };
                    let mut wf = if let Some(m) = &self.assets.model {
                        resolve_sketch_world_frame_with_doc(&m.doc, sk, rs_for_sk)
                    } else {
                        resolve_sketch_world_frame(false, sk, rs_for_sk)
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
                    if matches!(self.selection.inspector_focus, InspectorFocus::Sketch { sketch_idx } if sketch_idx == si)
                        && matches!(sk.anchor, SketchAnchor::PlanarFace { .. })
                    {
                        self.camera.turntable_frame = wf;
                    }
                    let sk_arc = cached_geo
                        .sketch_arcs
                        .get(si)
                        .map(std::sync::Arc::clone)
                        .unwrap_or_else(|| std::sync::Arc::new(sk.clone()));
                    self.highlight.sketch_visuals.push(SketchLayerVisual {
                        revision: cached_geo.sig,
                        sketch: sk_arc,
                        world_frame: wf,
                    });
                }
            }
        } else {
            self.highlight.cad_model_pose = RigidFrame3::IDENTITY;
            self.highlight.wcs_frame = RigidFrame3::IDENTITY;
            self.highlight.stock = None;
            self.highlight.rotary = None;
            self.highlight.has_rotary_module_fixture = false;
            self.highlight.sim_rotary_deg = 0.0;
        }

        match self.selection.inspector_focus {
            InspectorFocus::Setup { setup_idx } => {
                if self.overlay_prefs.show_z_planes
                    && self.selection.setup_tab == SetupTab::Heights
                    && setup_idx == self.selection.active_setup_idx
                    && let Some(rs) = resolved_opt
                {
                    self.highlight.z_planes_wcs.push(ZPlaneVisual {
                        z_wcs: rs.clearance_z_wcs,
                        fill_rgba: [0.24, 0.72, 1.0, 0.11],
                        border_rgba: [0.34, 0.80, 1.0, 0.85],
                    });
                    self.highlight.z_planes_wcs.push(ZPlaneVisual {
                        z_wcs: rs.retract_z_wcs,
                        fill_rgba: [1.0, 0.72, 0.22, 0.10],
                        border_rgba: [1.0, 0.78, 0.28, 0.85],
                    });
                }
            }
            InspectorFocus::Operation { setup_idx, op_idx } => {
                if let Some(rs) = resolved_opt
                    && let Some(setup) = self.project.setups.get(setup_idx)
                    && let Some(op) = setup.operations.get(op_idx)
                {
                    let extracted_opt = cached_geo
                        .focused_extracted
                        .as_ref()
                        .and_then(|r| r.as_ref().ok());
                    if let Some(sum) = extracted_opt {
                        for &fid in &sum.highlight_faces {
                            self.highlight.extra_selected_faces.insert(fid);
                        }
                        for &eid in &sum.highlight_edges {
                            self.highlight.extra_selected_edges.insert(eid);
                        }
                        for rkey in &sum.highlight_sketch_regions {
                            self.highlight
                                .extra_selected_sketch_regions
                                .insert(rkey.clone());
                        }
                        for ekey in &sum.highlight_sketch_entities {
                            self.highlight
                                .extra_selected_sketch_entities
                                .insert(ekey.clone());
                        }
                        self.highlight.chain_arrows = sum.direction_arrows.clone();
                    }

                    let eff_rs = if setup_idx == self.selection.active_setup_idx {
                        effective_setup_for_indexed_preview(
                            rs,
                            self.session.prefs.auto_rotate_indexed_op,
                            sim_active,
                            op,
                        )
                    } else {
                        Cow::Borrowed(rs)
                    };

                    if self.selection.op_tab == OperationTab::Geometry
                        && setup_idx == self.selection.active_setup_idx
                    {
                        let active_tool = op.tool_id.as_ref().and_then(|tid| {
                            self.project
                                .tool(tid)
                                .or_else(|| self.global_tools.tool(tid))
                        });
                        let (doc_opt, cad_rev) = match &self.assets.model {
                            Some(m) => (Some(m.doc.as_ref()), m.revision),
                            None => (None, 0),
                        };
                        self.highlight.boundary_preview = self
                            .workers
                            .boundary_preview_cache
                            .get_or_compute(&BoundaryPreviewInput {
                                active: true,
                                setup_idx,
                                op_idx,
                                cad_rev,
                                frame_geo_sig: cached_geo.sig,
                                display_unit: self.project.display_units,
                                doc: doc_opt,
                                sketches: &self.project.sketches,
                                resolved_setup: eff_rs.as_ref(),
                                fixtures_frame: &rs.frame,
                                resolved_fixtures: &cached_geo.resolved_fixtures,
                                shared_avoid_regions: &self.project.avoid_regions,
                                op,
                                active_tool,
                                extracted: extracted_opt,
                            });
                    }

                    if self.overlay_prefs.show_z_planes
                        && self.selection.op_tab == OperationTab::Heights
                        && let Some(sum) = extracted_opt
                    {
                        let mut ctx = eff_rs.eval_context(self.project.display_units);
                        if let Some(tid) = &op.tool_id
                            && let Some(t) = self.project.tool(tid)
                        {
                            t.populate_eval_context(&mut ctx);
                        }
                        ctx.set_var("feature_top_z", sum.inferred_top_z_wcs);
                        ctx.set_var("feature_bottom_z", sum.inferred_bottom_z_wcs);
                        let mut h_eval = op.heights.clone();
                        h_eval.reevaluate(&ctx);
                        if let Ok(rh) = ResolvedHeights::resolve(
                            &h_eval,
                            &eff_rs.model_aabb_wcs,
                            &eff_rs.stock.aabb_wcs(),
                            eff_rs.clearance_z_wcs,
                            eff_rs.retract_z_wcs,
                            sum.inferred_top_z_wcs,
                            sum.inferred_bottom_z_wcs,
                        ) {
                            self.highlight.z_planes_wcs = vec![
                                ZPlaneVisual {
                                    z_wcs: rh.clearance_z_wcs,
                                    fill_rgba: [0.24, 0.72, 1.0, 0.10],
                                    border_rgba: [0.34, 0.80, 1.0, 0.85],
                                },
                                ZPlaneVisual {
                                    z_wcs: rh.retract_z_wcs,
                                    fill_rgba: [1.0, 0.72, 0.22, 0.09],
                                    border_rgba: [1.0, 0.78, 0.28, 0.85],
                                },
                                ZPlaneVisual {
                                    z_wcs: rh.feed_z_wcs,
                                    fill_rgba: [0.26, 0.90, 0.46, 0.09],
                                    border_rgba: [0.30, 0.94, 0.50, 0.85],
                                },
                                ZPlaneVisual {
                                    z_wcs: rh.top_z_wcs,
                                    fill_rgba: [0.78, 0.52, 1.0, 0.10],
                                    border_rgba: [0.84, 0.60, 1.0, 0.88],
                                },
                                ZPlaneVisual {
                                    z_wcs: rh.bottom_z_wcs,
                                    fill_rgba: [1.0, 0.36, 0.52, 0.12],
                                    border_rgba: [1.0, 0.44, 0.58, 0.92],
                                },
                            ];
                        }
                    }
                }
            }
            InspectorFocus::KeepOutRegion { region_idx } => {
                if let Some(rs) = resolved_opt
                    && let Some(sr) = self.project.avoid_regions.get(region_idx)
                {
                    let (doc_opt, cad_rev) = match &self.assets.model {
                        Some(m) => (Some(m.doc.as_ref()), m.revision),
                        None => (None, 0),
                    };
                    if let Some(doc) = doc_opt
                        && let Ok(sum) = extract_selection_features_with_sketches(
                            doc,
                            &self.project.sketches,
                            rs,
                            &sr.selections,
                        )
                    {
                        for &fid in &sum.highlight_faces {
                            self.highlight.extra_selected_faces.insert(fid);
                        }
                        for &eid in &sum.highlight_edges {
                            self.highlight.extra_selected_edges.insert(eid);
                        }
                        for rkey in &sum.highlight_sketch_regions {
                            self.highlight
                                .extra_selected_sketch_regions
                                .insert(rkey.clone());
                        }
                        for ekey in &sum.highlight_sketch_entities {
                            self.highlight
                                .extra_selected_sketch_entities
                                .insert(ekey.clone());
                        }
                    } else {
                        for sel in &sr.selections {
                            match sel {
                                GeometrySelectionItem::SketchRegion {
                                    sketch_id,
                                    region_id,
                                } => {
                                    self.highlight
                                        .extra_selected_sketch_regions
                                        .insert((sketch_id.clone(), region_id.clone()));
                                }
                                GeometrySelectionItem::SketchEntity {
                                    sketch_id,
                                    entity_id,
                                    ..
                                } => {
                                    self.highlight
                                        .extra_selected_sketch_entities
                                        .insert((sketch_id.clone(), entity_id.clone()));
                                }
                                _ => {}
                            }
                        }
                    }
                    self.highlight.boundary_preview = self
                        .workers
                        .boundary_preview_cache
                        .get_or_compute_shared_avoid(&SharedAvoidPreviewInput {
                            region_idx,
                            cad_rev,
                            frame_geo_sig: cached_geo.sig,
                            display_unit: self.project.display_units,
                            doc: doc_opt,
                            sketches: &self.project.sketches,
                            resolved_setup: rs,
                            resolved_fixtures: &cached_geo.resolved_fixtures,
                            shared_region: sr,
                        });
                }
            }
            InspectorFocus::Project
            | InspectorFocus::ProjectTool { .. }
            | InspectorFocus::CadEntity
            | InspectorFocus::Model { .. }
            | InspectorFocus::Sketch { .. } => {}
        }

        if let ViewportPickMode::OpOpenChain {
            start_edge: Some(se),
            ..
        } = self.selection.pick_mode
        {
            self.highlight.extra_selected_edges.insert(se);
        }

        self.highlight.toolpaths.clear();
        if let Some((_, cad_rev)) = self.effective_cad_arc()
            && let Some(setup) = self.project.setups.get(self.selection.active_setup_idx)
        {
            let hash_snap = self.toolpath_cache.snapshot_hashes(&self.project, cad_rev);
            let focused_op_idx = match self.selection.inspector_focus {
                InspectorFocus::Operation { setup_idx, op_idx }
                    if setup_idx == self.selection.active_setup_idx =>
                {
                    Some(op_idx)
                }
                _ => None,
            };

            for (o_idx, op) in setup.operations.iter().enumerate() {
                if op.suppressed || self.overlay_prefs.hidden_operation_ids.contains(&op.id) {
                    continue;
                }
                let is_focused = focused_op_idx.is_none_or(|f_idx| f_idx == o_idx);
                if !self.overlay_prefs.show_all_setup_toolpaths && !is_focused {
                    continue;
                }
                if let Some((hash, tp)) = self.toolpath_cache.get_for_operation_with_snapshot(
                    &hash_snap,
                    &self.project,
                    self.selection.active_setup_idx,
                    o_idx,
                ) {
                    if let Some(stage) = &tp.clearing_stage {
                        let mut stage_key = hash.0;
                        stage_key[0] ^= 0x53;
                        stage_key[1] ^= 0x31;
                        self.highlight.toolpaths.push(ToolpathRenderEntry {
                            op_id: format!("{}_clear", op.id),
                            cache_key: stage_key,
                            toolpath: std::sync::Arc::new(stage.toolpath.clone()),
                            is_focused,
                        });
                    }
                    self.highlight.toolpaths.push(ToolpathRenderEntry {
                        op_id: op.id.clone(),
                        cache_key: hash.0,
                        toolpath: tp,
                        is_focused,
                    });
                }
            }
        }

        self.highlight.reach_analysis = if self.highlight.show_reach_heatmap {
            self.workers.reach_result.clone()
        } else {
            None
        };
        self.highlight.measure_state = if self.selection.pick_mode == ViewportPickMode::Measure {
            Some(self.selection.measure_state.clone())
        } else {
            None
        };

        // Sync interactive 3D Part Transform Gizmo visuals when enabled in CamProject mode.
        if self.selection.part_gizmo.enabled
            && let Some((sel_key, cur_pose, local_aabb)) = self.active_gizmo_part_context()
        {
            let active_drag_for_sel = self
                .selection
                .part_gizmo
                .active_drag
                .as_ref()
                .filter(|d| d.part_key == sel_key);
            let pose = active_drag_for_sel.map_or(cur_pose, |d| d.current_pose);
            let pivot_world = if let Some(drag) = active_drag_for_sel
                && drag.handle.is_rotation()
            {
                drag.pivot_world
            } else {
                let posed_aabb =
                    crate::panels::setup_inspector::part_placements_card::transform_aabb(
                        &local_aabb,
                        &pose,
                    );
                crate::viewport::gizmos::compute_gizmo_pivot_world(
                    self.selection.part_gizmo.pivot_mode,
                    &posed_aabb,
                    &pose,
                )
            };
            self.highlight.part_transform_gizmo =
                Some(crate::viewport::gizmos::PartTransformGizmoVisual {
                    pivot_world,
                    mode: self.selection.part_gizmo.mode,
                    pivot_mode: self.selection.part_gizmo.pivot_mode,
                    hovered: self.selection.part_gizmo.hovered_handle,
                    active: self
                        .selection
                        .part_gizmo
                        .active_drag
                        .as_ref()
                        .map(|d| d.handle),
                });
            if self.selection.part_gizmo.active_drag.is_some() && local_aabb.is_valid() {
                self.highlight.part_gizmo_preview_box = Some((local_aabb, pose.to_dmat4()));
            }
        }

        // When the user builds a setup bottom-up (adding the first fixture before loading a 3D CAD
        // model or 2D sketch), frame the new fixture immediately in isometric view so large plates
        // or tall vises appear clearly on screen instead of clipped by the empty default camera.
        if prev_fixture_count == 0
            && !self.highlight.fixture_meshes.is_empty()
            && !self.has_geometry()
        {
            self.reset_and_fit_isometric_workspace_camera();
        }
    }

    /// Refreshes the cached frame geometry (`ensure_frame_geo_cached`) and returns
    /// `(fixture_id, vertex_count, triangle_count, is_closed_watertight)` for every resolved
    /// fixture solid on the active Setup.
    pub fn resolved_fixture_mesh_diagnostics(&mut self) -> Vec<(String, usize, usize, bool)> {
        let cached = self.ensure_frame_geo_cached();
        cached
            .resolved_fixtures
            .iter()
            .map(|sol| {
                let mesh = &sol.mesh_wcs;
                let watertight = is_tri_mesh_closed_manifold(mesh);
                (
                    sol.fixture_id.clone(),
                    mesh.vertices.len(),
                    mesh.triangles.len(),
                    watertight,
                )
            })
            .collect()
    }

    /// Builds the shaded 3D fixture GPU mesh from the current `HighlightState` and returns
    /// `(fixture_count, vertex_count, triangle_count)`.
    pub fn viewport_fixture_geometry_counts(&self) -> (usize, usize, usize) {
        let (verts, indices) =
            crate::viewport::scene_builders::build_fixture_shaded_mesh(&self.highlight);
        (
            self.highlight.fixture_meshes.len(),
            verts.len(),
            indices.len() / 3,
        )
    }

    /// Returns whether the active Setup's stock wireframe/shell is currently queued for rendering.
    pub fn viewport_has_stock_visual(&self) -> bool {
        self.highlight.stock.is_some()
    }

    /// Renders the current viewport scene state (including fixtures even when no CAD model is
    /// loaded) into an offscreen `RGBA8` buffer via headless `wgpu`.
    pub fn render_viewport_offscreen_rgba_headless(
        &self,
        width: u32,
        height: u32,
        show_fixtures_override: Option<bool>,
    ) -> Result<Vec<u8>, String> {
        let doc_ref = self.assets.model.as_ref().map(|m| m.doc.as_ref());
        let mut hl = self.highlight.clone();
        if let Some(show) = show_fixtures_override {
            hl.show_fixtures = show;
        }
        crate::viewport::render_offscreen_rgba_headless(doc_ref, &self.camera, &hl, width, height)
    }

    /// Auto-selects the sole part (or first included part) in the active Setup when
    /// `selected_setup_part` is `None`, returning `true` if a gizmo target part is available.
    pub(crate) fn ensure_gizmo_part_selected(&mut self) -> bool {
        if self.selection.selected_setup_part.is_some() {
            return true;
        }
        let Some(setup) = self.project.setups.get(self.selection.active_setup_idx) else {
            return false;
        };
        let part_docs: std::collections::BTreeMap<String, std::sync::Arc<chip_cad::CadDocument>> =
            self.assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
        let part_models: Vec<chip_project::ModelEntry> = self
            .project
            .models
            .iter()
            .filter(|m| m.role == chip_project::ModelRole::Part)
            .cloned()
            .collect();
        let effective =
            crate::panels::setup_inspector::part_placements_card::effective_placements_for_setup(
                setup,
                &part_models,
                &part_docs,
            );
        let chosen = if effective.len() == 1 {
            effective.first()
        } else {
            effective
                .iter()
                .find(|p| p.included)
                .or_else(|| effective.first())
        };
        if let Some(pl) = chosen {
            self.selection.selected_setup_part = Some(pl.part_key());
            true
        } else {
            false
        }
    }

    /// Resolves `(PartKey, current SetupModelTransform, local_aabb)` for the active gizmo target.
    pub(crate) fn active_gizmo_part_context(
        &self,
    ) -> Option<(chip_cad::PartKey, chip_cam::SetupModelTransform, Aabb3)> {
        let setup_idx = self.selection.active_setup_idx;
        let setup = self.project.setups.get(setup_idx)?;
        let sel_key = self.selection.selected_setup_part.clone()?;
        let part_docs: std::collections::BTreeMap<String, std::sync::Arc<chip_cad::CadDocument>> =
            self.assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
        let part_models: Vec<chip_project::ModelEntry> = self
            .project
            .models
            .iter()
            .filter(|m| m.role == chip_project::ModelRole::Part)
            .cloned()
            .collect();
        let effective =
            crate::panels::setup_inspector::part_placements_card::effective_placements_for_setup(
                setup,
                &part_models,
                &part_docs,
            );
        let pl = effective.iter().find(|p| p.part_key() == sel_key)?;
        let local_aabb = crate::panels::setup_inspector::part_placements_card::part_local_aabb(
            &sel_key, &part_docs,
        );
        Some((sel_key, pl.transform, local_aabb))
    }

    /// Processes pointer hover, press, drag, and release against the 3D Part Transform Gizmo.
    /// Returns `true` when the gizmo owns the current pointer gesture (blocking orbit/CAD pick).
    pub(crate) fn handle_part_gizmo_viewport_interaction(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        avail: egui::Rect,
    ) -> bool {
        if !self.selection.part_gizmo.enabled
            || self.workspace_mode != crate::app::WorkspaceMode::CamProject
            || self.selection.pick_mode != ViewportPickMode::InspectEntity
        {
            self.selection.part_gizmo.hovered_handle = None;
            return false;
        }
        let Some((sel_key, cur_pose, local_aabb)) = self.active_gizmo_part_context() else {
            self.selection.part_gizmo.hovered_handle = None;
            self.selection.part_gizmo.active_drag = None;
            return false;
        };

        let pointer_pos = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos());
        let Some(cursor_pos) = pointer_pos else {
            self.selection.part_gizmo.hovered_handle = None;
            return self.selection.part_gizmo.active_drag.is_some();
        };
        let Some(ray) = self.camera.screen_ray(cursor_pos, avail) else {
            return self.selection.part_gizmo.active_drag.is_some();
        };
        let shift_held = ui.input(|i| i.modifiers.shift);
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let primary_pressed = ui.input(|i| i.pointer.primary_pressed()) && response.hovered();
        let primary_released = ui.input(|i| i.pointer.primary_released());

        // Active drag continuation / completion
        if let Some(mut drag) = self.selection.part_gizmo.active_drag.take() {
            if primary_down && !primary_released {
                let snap_linear = (self.selection.part_gizmo.snap_enabled && !shift_held)
                    .then_some(self.selection.part_gizmo.snap_linear_mm);
                let snap_angle = (self.selection.part_gizmo.snap_enabled && !shift_held)
                    .then_some(self.selection.part_gizmo.snap_angle_deg);
                let (next_pose, drag_angle_deg) =
                    crate::viewport::gizmos::evaluate_gizmo_drag_with_delta(
                        drag.start_pose,
                        drag.pivot_world,
                        drag.handle,
                        &drag.start_ray,
                        &ray,
                        snap_linear,
                        snap_angle,
                    );
                if next_pose.validate().is_ok() {
                    drag.current_pose = next_pose;
                    drag.drag_angle_deg = drag_angle_deg;
                }
                self.selection.part_gizmo.active_drag = Some(drag);
                self.sync_viewport_scene_state();
                return true;
            }
            // Drag released -> commit ONE atomic Undo snapshot + rebuild composed Setup CAD
            let final_pose = drag.current_pose;
            if final_pose != drag.start_pose
                && final_pose.validate().is_ok()
                && drag.setup_idx < self.project.setups.len()
            {
                let part_docs_owned: std::collections::BTreeMap<String, chip_cad::CadDocument> =
                    self.assets
                        .part_cads
                        .iter()
                        .map(|(k, v)| (k.clone(), (*v.doc).clone()))
                        .collect();
                self.history.record_before_edit(
                    "Transform Setup Part (Gizmo)",
                    None,
                    &self.project,
                );
                self.project.seed_setup_part_placements(
                    drag.setup_idx,
                    &part_docs_owned,
                    drag.part_key
                        .body_index
                        .map(|_| drag.part_key.model_id.as_str()),
                );
                if let Some(pl) = self.project.setups[drag.setup_idx]
                    .part_placements
                    .iter_mut()
                    .find(|p| p.part_key() == drag.part_key)
                {
                    pl.transform = final_pose;
                }
                self.project
                    .mark_setup_and_carryover_dependents_dirty(drag.setup_idx);
                self.assets.invalidate_composed_cache();
                self.assets
                    .sync_active_setup_composed_model(&self.project, drag.setup_idx);
                self.workers.cached_frame_geo = None;
            }
            self.sync_viewport_scene_state();
            return true;
        }

        // Hover / drag start check
        let posed_aabb = crate::panels::setup_inspector::part_placements_card::transform_aabb(
            &local_aabb,
            &cur_pose,
        );
        let pivot_world = crate::viewport::gizmos::compute_gizmo_pivot_world(
            self.selection.part_gizmo.pivot_mode,
            &posed_aabb,
            &cur_pose,
        );
        let arm_len_mm = crate::viewport::gizmos::gizmo_arm_length_mm(&self.camera, pivot_world);
        let hit = crate::viewport::gizmos::pick_part_gizmo_handle(
            &ray,
            pivot_world,
            arm_len_mm,
            self.selection.part_gizmo.mode,
        );
        self.selection.part_gizmo.hovered_handle = hit;

        if primary_pressed && let Some(handle) = hit {
            self.selection.part_gizmo.active_drag = Some(crate::viewport::gizmos::PartGizmoDrag {
                setup_idx: self.selection.active_setup_idx,
                part_key: sel_key,
                handle,
                pivot_world,
                start_pose: cur_pose,
                start_ray: ray,
                current_pose: cur_pose,
                drag_angle_deg: 0.0,
            });
            self.sync_viewport_scene_state();
            return true;
        }
        false
    }
}

fn build_excluded_part_dimmed_mesh(
    doc: &chip_cad::CadDocument,
    body_index: Option<usize>,
    transform: &chip_cam::SetupModelTransform,
    posed_wcs: &RigidFrame3,
) -> Option<chip_cam::TriMesh3D> {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let filter_bid = body_index.and_then(|bi| doc.bodies.get(bi).map(|b| b.id));
    let allowed_faces: Option<std::collections::HashSet<u32>> = filter_bid.map(|bid| {
        doc.faces
            .iter()
            .filter(|f| f.body_id == bid)
            .map(|f| f.id.0)
            .collect()
    });

    for tri in &doc.render_mesh.pick_triangles {
        if let Some(ref allowed) = allowed_faces
            && !allowed.contains(&tri.face_id.0)
        {
            continue;
        }
        let base = vertices.len() as u32;
        for p in [tri.v0_mm, tri.v1_mm, tri.v2_mm] {
            let w = transform.transform_point(p);
            vertices.push(posed_wcs.world_to_local_point(w));
        }
        indices.push([base, base + 1, base + 2]);
    }
    if indices.is_empty() {
        return None;
    }
    Some(chip_cam::TriMesh3D::from_indexed(vertices, &indices))
}

fn is_tri_mesh_closed_manifold(mesh: &chip_cam::TriMesh3D) -> bool {
    if mesh.triangles.is_empty() {
        return false;
    }
    let quant = |p: DVec3| -> [i64; 3] {
        [
            (p.x * 1_000.0).round() as i64,
            (p.y * 1_000.0).round() as i64,
            (p.z * 1_000.0).round() as i64,
        ]
    };
    let mut directed_edges: std::collections::HashMap<([i64; 3], [i64; 3]), usize> =
        std::collections::HashMap::with_capacity(mesh.triangles.len() * 3);
    for tri in &mesh.triangles {
        let (Some(&a), Some(&b), Some(&c)) = (
            mesh.vertices.get(tri.indices[0] as usize),
            mesh.vertices.get(tri.indices[1] as usize),
            mesh.vertices.get(tri.indices[2] as usize),
        ) else {
            return false;
        };
        let qa = quant(a);
        let qb = quant(b);
        let qc = quant(c);
        for (u, v) in [(qa, qb), (qb, qc), (qc, qa)] {
            *directed_edges.entry((u, v)).or_insert(0) += 1;
        }
    }
    directed_edges
        .iter()
        .all(|(&(u, v), &cnt)| directed_edges.get(&(v, u)).copied() == Some(cnt))
}
