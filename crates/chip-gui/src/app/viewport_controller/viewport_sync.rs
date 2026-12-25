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
    app::{ChipCutterApp, tabs::ProjectTab},
    camera::StandardView,
    panels::{InspectorFocus, OperationTab, SetupTab, ViewportPickMode},
    viewport::{
        FixtureVisualMesh, ProbedPinDatumVisual, SketchLayerVisual, ToolpathRenderEntry,
        ZPlaneVisual,
    },
};

/// Active gizmo target placement paired with its backing CAD document for canonical mirrored
/// posed-AABB evaluation.
pub(crate) struct ActiveGizmoPartCtx {
    pub(crate) placement: chip_cam::SetupPartPlacement,
    pub(crate) doc: std::sync::Arc<chip_cad::CadDocument>,
}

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

fn should_display_setup_stock_for_tab(tab: &ProjectTab) -> bool {
    if tab.has_geometry() {
        return true;
    }
    tab.project()
        .setups
        .get(tab.selection.active_setup_idx)
        .is_some_and(|s| {
            matches!(
                s.stock,
                chip_cam::StockConfig::FixedBox { .. }
                    | chip_cam::StockConfig::FixedCylinder { .. }
            )
        })
}

pub(crate) fn compute_tab_workspace_bounds_world(
    tab: &mut ProjectTab,
    auto_rotate_indexed_op: bool,
) -> Option<Aabb3> {
    let cached = tab.ensure_frame_geo_cached(auto_rotate_indexed_op);
    let mut bounds = Aabb3::EMPTY;

    if let Some(m) = &tab.assets.model
        && m.doc.aabb_mm.is_valid()
    {
        let pose = tab
            .project()
            .setups
            .get(tab.selection.active_setup_idx)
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
        if should_display_setup_stock_for_tab(tab) {
            extend_aabb_corners(&mut bounds, &rs.stock.aabb_wcs(), |p| {
                wcs_posed.local_to_world_point(p)
            });
        }
        for fix in &cached.resolved_fixtures {
            extend_aabb_corners(&mut bounds, &fix.aabb_wcs, |p| {
                wcs_posed.local_to_world_point(p)
            });
        }
        if tab.assets.model.is_none() {
            let pose_xf = if rs.model_pose != RigidFrame3::IDENTITY {
                Some(rs.model_pose.to_dmat4_local_to_world())
            } else {
                None
            };
            for sk in &tab.project().sketches {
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

pub(crate) fn fit_tab_camera(tab: &mut ProjectTab, auto_rotate_indexed_op: bool) {
    if let Some(bounds) = compute_tab_workspace_bounds_world(tab, auto_rotate_indexed_op) {
        tab.camera.fit_aabb(&bounds);
    } else if let Some(m) = &tab.assets.model
        && m.doc.aabb_mm.is_valid()
    {
        tab.camera.fit_aabb(&m.doc.aabb_mm);
    }
}

pub(crate) fn reset_and_fit_tab_isometric_camera(
    tab: &mut ProjectTab,
    auto_rotate_indexed_op: bool,
) {
    let cached = tab.ensure_frame_geo_cached(auto_rotate_indexed_op);
    tab.camera.turntable_frame = cached
        .resolved_setup
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .map_or(RigidFrame3::IDENTITY, |rs| rs.wcs_frame_posed());
    tab.camera.set_standard_view(StandardView::Isometric);
    fit_tab_camera(tab, auto_rotate_indexed_op);
}

impl ChipCutterApp {
    /// Computes the combined world-space bounding box (`mm`) of the active workspace:
    /// posed primary 3D model, active Setup stock, all enabled resolved 3D fixtures, and
    /// visible 2D sketches when no 3D model is loaded.
    pub fn compute_active_workspace_bounds_world(&mut self) -> Option<Aabb3> {
        let auto_rot = self.session.prefs.auto_rotate_indexed_op;
        let tab = self.tab_manager.active_tab_mut()?;
        compute_tab_workspace_bounds_world(tab, auto_rot)
    }

    /// Resets the 3D viewport camera unconditionally to `StandardView::Isometric` locked to the
    /// active Setup's posed WCS horizon and frames the full active workspace.
    pub fn reset_and_fit_isometric_workspace_camera(&mut self) {
        let auto_rot = self.session.prefs.auto_rotate_indexed_op;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            reset_and_fit_tab_isometric_camera(tab, auto_rot);
        }
    }

    pub fn sync_viewport_scene_state(&mut self) {
        if self.tab_manager.is_welcome_view() {
            return;
        }
        if self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.workspace_mode == crate::app::WorkspaceMode::GCodeBackplot)
        {
            self.sync_backplot_viewport_scene_state();
            return;
        }
        let theme = self.theme;
        let is_self_test = self.self_test.is_some();
        let auto_rotate_indexed_op = self.session.prefs.auto_rotate_indexed_op;
        let gizmo_ctx = self.active_gizmo_part_context();

        let mut should_auto_fit = false;
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            let prev_fixture_count = tab.highlight.fixture_meshes.len();
            let show_stock_for_setup = should_display_setup_stock_for_tab(tab);
            tab.highlight.theme = theme;
            tab.highlight.extra_selected_faces.clear();
            tab.highlight.extra_selected_edges.clear();
            tab.highlight.extra_selected_sketch_regions.clear();
            tab.highlight.extra_selected_sketch_entities.clear();
            tab.highlight.sketch_visuals.clear();
            tab.highlight.fixture_meshes.clear();
            tab.highlight.probed_pin_datum = None;
            tab.highlight.chain_arrows.clear();
            tab.highlight.z_planes_wcs.clear();
            tab.highlight.boundary_preview = None;
            tab.highlight.part_transform_gizmo = None;
            tab.highlight.part_gizmo_preview_box = None;

            let mut sim_vis_rotary_deg = 0.0_f64;
            if tab.effective_cad_arc().is_some()
                && tab
                    .project()
                    .setups
                    .get(tab.selection.active_setup_idx)
                    .is_some()
            {
                let vis = if is_self_test {
                    tab.sim_panel.resolve_viewport_visuals_sync(
                        tab.doc_session.doc(),
                        tab.selection.active_setup_idx,
                    )
                } else {
                    tab.sim_panel.resolve_viewport_visuals(
                        tab.doc_session.doc(),
                        tab.selection.active_setup_idx,
                    )
                };
                tab.highlight.sim_active = vis.sim_active;
                tab.highlight.sim_stock_source = vis.stock;
                tab.highlight.sim_tool_mesh = vis.cutter;
                tab.highlight.sim_trail_limit = vis.trail_limit;
                sim_vis_rotary_deg = vis.rotary_deg;
            } else {
                tab.highlight.sim_active = false;
                tab.highlight.sim_stock_source = None;
                tab.highlight.sim_tool_mesh = None;
                tab.highlight.sim_trail_limit = None;
            }
            let sim_active = tab.highlight.is_sim_active();

            let cached_geo = tab.ensure_frame_geo_cached(auto_rotate_indexed_op);
            let resolved_opt = cached_geo
                .resolved_setup
                .as_ref()
                .and_then(|r| r.as_ref().ok());

            let focused_active_op: Option<&Operation> = match tab.selection.inspector_focus {
                InspectorFocus::Operation { setup_idx, op_idx }
                    if setup_idx == tab.selection.active_setup_idx =>
                {
                    tab.doc_session
                        .doc()
                        .setups
                        .get(setup_idx)
                        .and_then(|s| s.operations.get(op_idx))
                }
                _ => None,
            };

            if let Some(rs) = resolved_opt {
                let posed_wcs = rs.wcs_frame_posed();
                tab.highlight.cad_model_pose = rs.model_pose;
                tab.highlight.wcs_frame = posed_wcs;
                tab.camera.turntable_frame = posed_wcs;
                tab.highlight.stock = show_stock_for_setup.then_some(rs.stock);
                tab.highlight.rotary = rs.rotary;
                tab.highlight.has_rotary_module_fixture = tab
                    .project()
                    .setups
                    .get(tab.selection.active_setup_idx)
                    .is_some_and(|s| {
                        s.fixtures
                            .iter()
                            .any(|f| f.enabled && matches!(f.kind, FixtureKind::RotaryModule(_)))
                    });

                let (eff_rotary_deg, _) = resolve_effective_viewport_rotary(
                    sim_active,
                    sim_vis_rotary_deg,
                    auto_rotate_indexed_op,
                    focused_active_op,
                    rs.rotary,
                );
                tab.highlight.sim_rotary_deg = eff_rotary_deg;

                let selected_fix_id = if matches!(
                    tab.selection.inspector_focus,
                    InspectorFocus::Setup { setup_idx } if setup_idx == tab.selection.active_setup_idx
                ) && tab.selection.setup_tab == SetupTab::Fixtures
                {
                    tab.selection
                        .selected_fixture_idx
                        .and_then(|fi| {
                            tab.doc_session
                                .doc()
                                .setups
                                .get(tab.selection.active_setup_idx)
                                .and_then(|s| s.fixtures.get(fi))
                        })
                        .map(|f| f.id.as_str())
                } else {
                    None
                };
                let colliding_fixture_ids: std::collections::HashSet<&str> = tab
                    .sim_panel
                    .active_result
                    .as_ref()
                    .filter(|_| tab.sim_panel.active_setup_idx == tab.selection.active_setup_idx)
                    .map(|res| res.colliding_fixture_ids().collect())
                    .unwrap_or_default();
                let keepout_fixture_ids: &[String] = match tab.selection.inspector_focus {
                    InspectorFocus::KeepOutRegion { region_idx } => tab
                        .doc_session
                        .doc()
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
                    tab.highlight.fixture_meshes.push(FixtureVisualMesh {
                        revision: cached_geo.sig,
                        fixture_id: sol.fixture_id.clone(),
                        mesh: std::sync::Arc::clone(mesh_arc),
                        base_rgba: sol.color_rgba,
                        colliding: colliding_fixture_ids.contains(sol.fixture_id.as_str()),
                        selected: is_selected_fixture,
                        plate_grid_overlay,
                    });
                }
                if let Some(setup) = tab
                    .doc_session
                    .doc()
                    .setups
                    .get(tab.selection.active_setup_idx)
                    && !setup.part_placements.is_empty()
                {
                    let mut excluded_idx = 0_u64;
                    for pl in &setup.part_placements {
                        if pl.included {
                            continue;
                        }
                        let Some(part_state) = tab.assets.part_cads.get(&pl.model_id) else {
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
                            let is_sel = tab.selection.selected_setup_part.as_ref() == Some(&pk);
                            tab.highlight.fixture_meshes.push(FixtureVisualMesh {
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
                    let pin_protrusion_mm = tab
                        .project()
                        .setups
                        .get(tab.selection.active_setup_idx)
                        .and_then(|s| s.fixtures.iter().find(|f| f.id == datum.fixture_id))
                        .and_then(|f| match &f.kind {
                            FixtureKind::FixturePlate { pins, .. } => {
                                pins.iter().find(|p| p.id == datum.pin_id)
                            }
                            _ => None,
                        })
                        .map_or(6.0, |p| p.protrusion.value_mm);
                    tab.highlight.probed_pin_datum = Some(ProbedPinDatumVisual {
                        summary: datum.clone(),
                        plate_top_z_wcs,
                        pin_top_z_wcs: plate_top_z_wcs + pin_protrusion_mm.max(0.0),
                    });
                }
                let has_cad_xf = tab.highlight.has_active_cad_world_transform();
                let cad_xf = if has_cad_xf {
                    tab.highlight.cad_world_transform()
                } else {
                    DMat4::IDENTITY
                };
                let has_cad_pose = tab.highlight.has_active_cad_model_pose();
                let pose_xf = if has_cad_pose {
                    tab.highlight.cad_model_pose.to_dmat4_local_to_world()
                } else {
                    DMat4::IDENTITY
                };
                let upright_rs_for_xy: Option<ResolvedSetup> = focused_active_op.and_then(|op| {
                    match effective_setup_for_indexed_preview(
                        rs,
                        auto_rotate_indexed_op,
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
                for (si, sk) in tab.doc_session.doc().sketches.iter().enumerate() {
                    if sk.visible {
                        let rs_for_sk = match (&sk.anchor, &upright_rs_for_xy) {
                            (SketchAnchor::SetupXy { .. }, Some(u_rs)) => u_rs,
                            _ => rs,
                        };
                        let mut wf = if let Some(m) = &tab.assets.model {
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
                        if matches!(tab.selection.inspector_focus, InspectorFocus::Sketch { sketch_idx } if sketch_idx == si)
                            && matches!(sk.anchor, SketchAnchor::PlanarFace { .. })
                        {
                            tab.camera.turntable_frame = wf;
                        }
                        let sk_arc = cached_geo
                            .sketch_arcs
                            .get(si)
                            .map(std::sync::Arc::clone)
                            .unwrap_or_else(|| std::sync::Arc::new(sk.clone()));
                        tab.highlight.sketch_visuals.push(SketchLayerVisual {
                            revision: cached_geo.sig,
                            sketch: sk_arc,
                            world_frame: wf,
                        });
                    }
                }
            } else {
                tab.highlight.cad_model_pose = RigidFrame3::IDENTITY;
                tab.highlight.wcs_frame = RigidFrame3::IDENTITY;
                tab.highlight.stock = None;
                tab.highlight.rotary = None;
                tab.highlight.has_rotary_module_fixture = false;
                tab.highlight.sim_rotary_deg = 0.0;
            }

            match tab.selection.inspector_focus {
                InspectorFocus::Setup { setup_idx } => {
                    if tab.overlay_prefs.show_z_planes
                        && tab.selection.setup_tab == SetupTab::Heights
                        && setup_idx == tab.selection.active_setup_idx
                        && let Some(rs) = resolved_opt
                    {
                        tab.highlight.z_planes_wcs.push(ZPlaneVisual {
                            z_wcs: rs.clearance_z_wcs,
                            fill_rgba: [0.24, 0.72, 1.0, 0.11],
                            border_rgba: [0.34, 0.80, 1.0, 0.85],
                        });
                        tab.highlight.z_planes_wcs.push(ZPlaneVisual {
                            z_wcs: rs.retract_z_wcs,
                            fill_rgba: [1.0, 0.72, 0.22, 0.10],
                            border_rgba: [1.0, 0.78, 0.28, 0.85],
                        });
                    }
                }
                InspectorFocus::Operation { setup_idx, op_idx } => {
                    if let Some(rs) = resolved_opt
                        && let Some(setup) = tab.doc_session.doc().setups.get(setup_idx)
                        && let Some(op) = setup.operations.get(op_idx)
                    {
                        let extracted_opt = cached_geo
                            .focused_extracted
                            .as_ref()
                            .and_then(|r| r.as_ref().ok());
                        if let Some(sum) = extracted_opt {
                            for &fid in &sum.highlight_faces {
                                tab.highlight.extra_selected_faces.insert(fid);
                            }
                            for &eid in &sum.highlight_edges {
                                tab.highlight.extra_selected_edges.insert(eid);
                            }
                            for rkey in &sum.highlight_sketch_regions {
                                tab.highlight
                                    .extra_selected_sketch_regions
                                    .insert(rkey.clone());
                            }
                            for ekey in &sum.highlight_sketch_entities {
                                tab.highlight
                                    .extra_selected_sketch_entities
                                    .insert(ekey.clone());
                            }
                            tab.highlight.chain_arrows = sum.direction_arrows.clone();
                        }

                        let eff_rs = if setup_idx == tab.selection.active_setup_idx {
                            effective_setup_for_indexed_preview(
                                rs,
                                auto_rotate_indexed_op,
                                sim_active,
                                op,
                            )
                        } else {
                            Cow::Borrowed(rs)
                        };

                        if tab.selection.op_tab == OperationTab::Geometry
                            && setup_idx == tab.selection.active_setup_idx
                        {
                            let active_tool = op.tool_id.as_ref().and_then(|tid| {
                                tab.doc_session
                                    .doc()
                                    .tool(tid)
                                    .or_else(|| self.global_tools.tool(tid))
                            });
                            let (doc_opt, cad_rev) = match &tab.assets.model {
                                Some(m) => (Some(m.doc.as_ref()), m.revision),
                                None => (None, 0),
                            };
                            tab.highlight.boundary_preview = tab
                                .workers
                                .boundary_preview_cache
                                .get_or_compute(&BoundaryPreviewInput {
                                    active: true,
                                    setup_idx,
                                    op_idx,
                                    cad_rev,
                                    frame_geo_sig: cached_geo.sig,
                                    display_unit: tab.doc_session.doc().display_units,
                                    doc: doc_opt,
                                    sketches: &tab.doc_session.doc().sketches,
                                    resolved_setup: eff_rs.as_ref(),
                                    fixtures_frame: &rs.frame,
                                    resolved_fixtures: &cached_geo.resolved_fixtures,
                                    shared_avoid_regions: &tab.doc_session.doc().avoid_regions,
                                    op,
                                    active_tool,
                                    extracted: extracted_opt,
                                });
                        }

                        if tab.overlay_prefs.show_z_planes
                            && tab.selection.op_tab == OperationTab::Heights
                            && let Some(sum) = extracted_opt
                        {
                            let mut ctx = eff_rs.eval_context(tab.doc_session.doc().display_units);
                            if let Some(tid) = &op.tool_id
                                && let Some(t) = tab.doc_session.doc().tool(tid)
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
                                tab.highlight.z_planes_wcs = vec![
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
                        && let Some(sr) = tab.doc_session.doc().avoid_regions.get(region_idx)
                    {
                        let (doc_opt, cad_rev) = match &tab.assets.model {
                            Some(m) => (Some(m.doc.as_ref()), m.revision),
                            None => (None, 0),
                        };
                        if let Some(doc) = doc_opt
                            && let Ok(sum) = extract_selection_features_with_sketches(
                                doc,
                                &tab.doc_session.doc().sketches,
                                rs,
                                &sr.selections,
                            )
                        {
                            for &fid in &sum.highlight_faces {
                                tab.highlight.extra_selected_faces.insert(fid);
                            }
                            for &eid in &sum.highlight_edges {
                                tab.highlight.extra_selected_edges.insert(eid);
                            }
                            for rkey in &sum.highlight_sketch_regions {
                                tab.highlight
                                    .extra_selected_sketch_regions
                                    .insert(rkey.clone());
                            }
                            for ekey in &sum.highlight_sketch_entities {
                                tab.highlight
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
                                        tab.highlight
                                            .extra_selected_sketch_regions
                                            .insert((sketch_id.clone(), region_id.clone()));
                                    }
                                    GeometrySelectionItem::SketchEntity {
                                        sketch_id,
                                        entity_id,
                                        ..
                                    } => {
                                        tab.highlight
                                            .extra_selected_sketch_entities
                                            .insert((sketch_id.clone(), entity_id.clone()));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        tab.highlight.boundary_preview = tab
                            .workers
                            .boundary_preview_cache
                            .get_or_compute_shared_avoid(&SharedAvoidPreviewInput {
                                region_idx,
                                cad_rev,
                                frame_geo_sig: cached_geo.sig,
                                display_unit: tab.doc_session.doc().display_units,
                                doc: doc_opt,
                                sketches: &tab.doc_session.doc().sketches,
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
            } = tab.selection.pick_mode
            {
                tab.highlight.extra_selected_edges.insert(se);
            }

            tab.highlight.toolpaths.clear();
            if let Some((_, cad_rev)) = tab.effective_cad_arc()
                && let Some(setup) = tab
                    .doc_session
                    .doc()
                    .setups
                    .get(tab.selection.active_setup_idx)
            {
                let hash_snap = tab
                    .toolpath_cache
                    .snapshot_hashes(tab.doc_session.doc(), cad_rev);
                let focused_op_idx = match tab.selection.inspector_focus {
                    InspectorFocus::Operation { setup_idx, op_idx }
                        if setup_idx == tab.selection.active_setup_idx =>
                    {
                        Some(op_idx)
                    }
                    _ => None,
                };

                for (o_idx, op) in setup.operations.iter().enumerate() {
                    if op.suppressed || tab.overlay_prefs.hidden_operation_ids.contains(&op.id) {
                        continue;
                    }
                    let is_focused = focused_op_idx.is_none_or(|f_idx| f_idx == o_idx);
                    if !tab.overlay_prefs.show_all_setup_toolpaths && !is_focused {
                        continue;
                    }
                    if let Some((hash, tp)) = tab.toolpath_cache.get_for_operation_with_snapshot(
                        &hash_snap,
                        tab.doc_session.doc(),
                        tab.selection.active_setup_idx,
                        o_idx,
                    ) {
                        if let Some(stage) = &tp.clearing_stage {
                            let mut stage_key = hash.0;
                            stage_key[0] ^= 0x53;
                            stage_key[1] ^= 0x31;
                            tab.highlight.toolpaths.push(ToolpathRenderEntry {
                                op_id: format!("{}_clear", op.id),
                                cache_key: stage_key,
                                toolpath: std::sync::Arc::new(stage.toolpath.clone()),
                                is_focused,
                            });
                        }
                        tab.highlight.toolpaths.push(ToolpathRenderEntry {
                            op_id: op.id.clone(),
                            cache_key: hash.0,
                            toolpath: tp,
                            is_focused,
                        });
                    }
                }
            }

            tab.highlight.reach_analysis = if tab.highlight.show_reach_heatmap {
                tab.workers.reach_result.clone()
            } else {
                None
            };
            tab.highlight.measure_state = if tab.selection.pick_mode == ViewportPickMode::Measure {
                Some(tab.selection.measure_state.clone())
            } else {
                None
            };

            if tab.selection.part_gizmo.enabled
                && let Some(gizmo) = gizmo_ctx
            {
                let sel_key = gizmo.placement.part_key();
                let cur_pose = gizmo.placement.transform;
                let active_drag_for_sel = tab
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
                    let active_pl = chip_cam::SetupPartPlacement {
                        transform: pose,
                        ..gizmo.placement.clone()
                    };
                    let posed_aabb = active_pl.posed_aabb_for_own_body(&gizmo.doc);
                    crate::viewport::gizmos::compute_gizmo_pivot_world(
                        tab.selection.part_gizmo.pivot_mode,
                        &posed_aabb,
                        &pose,
                    )
                };
                tab.highlight.part_transform_gizmo =
                    Some(crate::viewport::gizmos::PartTransformGizmoVisual {
                        pivot_world,
                        mode: tab.selection.part_gizmo.mode,
                        pivot_mode: tab.selection.part_gizmo.pivot_mode,
                        hovered: tab.selection.part_gizmo.hovered_handle,
                        active: tab
                            .selection
                            .part_gizmo
                            .active_drag
                            .as_ref()
                            .map(|d| d.handle),
                    });
                if tab.selection.part_gizmo.active_drag.is_some() {
                    let local_mirrored = chip_cam::SetupPartPlacement {
                        transform: chip_cam::SetupModelTransform::IDENTITY,
                        ..gizmo.placement.clone()
                    }
                    .posed_aabb_for_own_body(&gizmo.doc);
                    if local_mirrored.is_valid() {
                        tab.highlight.part_gizmo_preview_box =
                            Some((local_mirrored, pose.to_dmat4()));
                    }
                }
            }

            if prev_fixture_count == 0
                && !tab.highlight.fixture_meshes.is_empty()
                && !tab.has_geometry()
            {
                should_auto_fit = true;
            }
        }

        if should_auto_fit {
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

    /// Builds the shaded 3D fixture GPU mesh from the active tab's `HighlightState` and returns
    /// `(fixture_count, vertex_count, triangle_count)`.
    pub fn viewport_fixture_geometry_counts(&self) -> (usize, usize, usize) {
        let hl = self.highlight();
        let (verts, indices) = crate::viewport::scene_builders::build_fixture_shaded_mesh(hl);
        (hl.fixture_meshes.len(), verts.len(), indices.len() / 3)
    }

    /// Returns whether the active Setup's stock wireframe/shell is currently queued for rendering.
    pub fn viewport_has_stock_visual(&self) -> bool {
        self.highlight().stock.is_some()
    }

    /// Renders the active tab's viewport scene state into an offscreen `RGBA8` buffer via headless `wgpu`.
    pub fn render_viewport_offscreen_rgba_headless(
        &self,
        width: u32,
        height: u32,
        show_fixtures_override: Option<bool>,
    ) -> Result<Vec<u8>, String> {
        let Some(tab) = self.tab_manager.active_tab() else {
            return Err("No project tab open".to_string());
        };
        let doc_ref = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
        let mut hl = tab.highlight.clone();
        if let Some(show) = show_fixtures_override {
            hl.show_fixtures = show;
        }
        crate::viewport::render_offscreen_rgba_headless(doc_ref, &tab.camera, &hl, width, height)
    }

    /// Auto-selects the sole part (or first included part) in the active Setup when
    /// `selected_setup_part` is `None`, returning `true` if a gizmo target part is available.
    pub(crate) fn ensure_gizmo_part_selected(&mut self) -> bool {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return false;
        };
        if tab.selection.selected_setup_part.is_some() {
            return true;
        }
        let setup_idx = tab.selection.active_setup_idx;
        if setup_idx >= tab.project().setups.len() {
            return false;
        }
        let part_docs: std::collections::BTreeMap<String, std::sync::Arc<chip_cad::CadDocument>> =
            tab.assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
        let effective = tab
            .project()
            .effective_setup_part_placements(setup_idx, &part_docs);
        let chosen = if effective.len() == 1 {
            effective.first()
        } else {
            effective
                .iter()
                .find(|p| p.included)
                .or_else(|| effective.first())
        };
        if let Some(pl) = chosen {
            tab.selection.selected_setup_part = Some(pl.part_key());
            true
        } else {
            false
        }
    }

    /// Resolves the canonical [`chip_cam::SetupPartPlacement`] and backing [`chip_cad::CadDocument`]
    /// for the active gizmo target so gizmo pivots and previews honor `mirror_x` / `mirror_y` and
    /// `body_index` identically to `SetupPartPlacement::posed_aabb_for_doc`.
    pub(crate) fn active_gizmo_part_context(&self) -> Option<ActiveGizmoPartCtx> {
        let tab = self.tab_manager.active_tab()?;
        let setup_idx = tab.selection.active_setup_idx;
        if setup_idx >= tab.project().setups.len() {
            return None;
        }
        let sel_key = tab.selection.selected_setup_part.clone()?;
        let part_docs: std::collections::BTreeMap<String, std::sync::Arc<chip_cad::CadDocument>> =
            tab.assets
                .part_cads
                .iter()
                .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                .collect();
        let effective = tab
            .project()
            .effective_setup_part_placements(setup_idx, &part_docs);
        let placement = effective.into_iter().find(|p| p.part_key() == sel_key)?;
        let doc = part_docs
            .get(&placement.model_id)
            .cloned()
            .unwrap_or_else(|| std::sync::Arc::new(chip_cad::CadDocument::empty()));
        Some(ActiveGizmoPartCtx { placement, doc })
    }

    /// Processes pointer hover, press, drag, and release against the 3D Part Transform Gizmo.
    pub(crate) fn handle_part_gizmo_viewport_interaction(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        avail: egui::Rect,
    ) -> bool {
        let gizmo_eligible = self.tab_manager.active_tab().is_some_and(|t| {
            t.selection.part_gizmo.enabled
                && t.workspace_mode == crate::app::WorkspaceMode::CamProject
                && t.selection.pick_mode == ViewportPickMode::InspectEntity
        });
        if !gizmo_eligible {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.selection.part_gizmo.hovered_handle = None;
            }
            return false;
        }
        let Some(gizmo) = self.active_gizmo_part_context() else {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.selection.part_gizmo.hovered_handle = None;
                tab.selection.part_gizmo.active_drag = None;
            }
            return false;
        };
        let sel_key = gizmo.placement.part_key();
        let cur_pose = gizmo.placement.transform;

        let pointer_pos = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos());
        let Some(cursor_pos) = pointer_pos else {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.selection.part_gizmo.hovered_handle = None;
                return tab.selection.part_gizmo.active_drag.is_some();
            }
            return false;
        };
        let shift_held = ui.input(|i| i.modifiers.shift);
        let primary_down = ui.input(|i| i.pointer.primary_down());
        let primary_pressed = ui.input(|i| i.pointer.primary_pressed()) && response.hovered();
        let primary_released = ui.input(|i| i.pointer.primary_released());

        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return false;
        };
        let Some(ray) = tab.camera.screen_ray(cursor_pos, avail) else {
            return tab.selection.part_gizmo.active_drag.is_some();
        };

        // Active drag continuation / completion
        if let Some(mut drag) = tab.selection.part_gizmo.active_drag.take() {
            if primary_down && !primary_released {
                let snap_linear = (tab.selection.part_gizmo.snap_enabled && !shift_held)
                    .then_some(tab.selection.part_gizmo.snap_linear_mm);
                let snap_angle = (tab.selection.part_gizmo.snap_enabled && !shift_held)
                    .then_some(tab.selection.part_gizmo.snap_angle_deg);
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
                tab.selection.part_gizmo.active_drag = Some(drag);
                self.sync_viewport_scene_state();
                return true;
            }
            let final_pose = drag.current_pose;
            if final_pose != drag.start_pose
                && final_pose.validate().is_ok()
                && drag.setup_idx < tab.project().setups.len()
            {
                let part_docs: std::collections::BTreeMap<
                    String,
                    std::sync::Arc<chip_cad::CadDocument>,
                > = tab
                    .assets
                    .part_cads
                    .iter()
                    .map(|(k, v)| (k.clone(), std::sync::Arc::clone(&v.doc)))
                    .collect();
                {
                    let (project, history) = tab.legacy_doc_and_history_mut();
                    history.record_before_edit("Transform Setup Part (Gizmo)", None, project);
                    project.seed_setup_part_placements(
                        drag.setup_idx,
                        &part_docs,
                        drag.part_key
                            .body_index
                            .map(|_| drag.part_key.model_id.as_str()),
                    );
                    if let Some(pl) = project.setups[drag.setup_idx]
                        .part_placements
                        .iter_mut()
                        .find(|p| p.part_key() == drag.part_key)
                    {
                        pl.transform = final_pose;
                    } else {
                        let eff =
                            project.effective_setup_part_placements(drag.setup_idx, &part_docs);
                        if let Some(mut pl) =
                            eff.into_iter().find(|p| p.part_key() == drag.part_key)
                        {
                            pl.transform = final_pose;
                            project.setups[drag.setup_idx].part_placements.push(pl);
                        }
                    }
                    project.mark_setup_and_carryover_dependents_dirty(drag.setup_idx);
                }
                tab.assets.invalidate_composed_cache();
                tab.assets
                    .sync_active_setup_composed_model(tab.doc_session.doc(), drag.setup_idx);
                tab.workers.cached_frame_geo = None;
            }
            self.sync_viewport_scene_state();
            return true;
        }

        // Hover / drag start check
        let posed_aabb = gizmo.placement.posed_aabb_for_own_body(&gizmo.doc);
        let pivot_world = crate::viewport::gizmos::compute_gizmo_pivot_world(
            tab.selection.part_gizmo.pivot_mode,
            &posed_aabb,
            &cur_pose,
        );
        let arm_len_mm = crate::viewport::gizmos::gizmo_arm_length_mm(&tab.camera, pivot_world);
        let hit = crate::viewport::gizmos::pick_part_gizmo_handle(
            &ray,
            pivot_world,
            arm_len_mm,
            tab.selection.part_gizmo.mode,
        );
        tab.selection.part_gizmo.hovered_handle = hit;

        if primary_pressed && let Some(handle) = hit {
            tab.selection.part_gizmo.active_drag = Some(crate::viewport::gizmos::PartGizmoDrag {
                setup_idx: tab.selection.active_setup_idx,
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
