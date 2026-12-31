use chip_cad::{
    MeasureSnapTarget, PickFilter, snap_brep_pick_to_measure_target,
    snap_mesh_hit_to_measure_target,
};
use chip_cam::{
    analyze_machinability_reach, compute_reach_cache_key, resolve_sketch_world_frame,
    resolve_sketch_world_frame_with_doc, snap_sketch_to_measure_target,
};
use chip_math::{Aabb3, DMat4, DVec2, DVec3, Ray3, RigidFrame3};
use chip_project::{CommandOutcome, ProjectQuery, QueryOutcome};
use chip_sim::StockCaliperProbe;
use chip_sketch::SketchAnchor;

use crate::{
    app::ChipCutterApp,
    panels::{InspectorFocus, ViewportPickMode},
    viewport::{MeasureSourceMode, StockCaliperMode},
};

impl ChipCutterApp {
    /// Toggles [`ViewportPickMode::Measure`] on or off cleanly.
    pub(crate) fn toggle_measure_mode(&mut self) {
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if tab.selection.pick_mode == ViewportPickMode::Measure {
            tab.selection.measure_state.reset_all();
            tab.selection.pick_mode = ViewportPickMode::InspectEntity;
            tab.highlight.measure_state = None;
        } else {
            tab.selection.sketch_author_start_xy = None;
            tab.selection.measure_state.reset_all();
            tab.selection.pick_mode = ViewportPickMode::Measure;
            tab.highlight.hovered = None;
            tab.highlight.hovered_sketch = None;
            tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
        }
    }

    /// Resolves the active cutter used for Minimum-Radius & Reach Heatmap analysis.
    pub(crate) fn active_tool_for_reach(&self) -> Option<chip_tools::Tool> {
        let tab = self.tab_manager.active_tab()?;
        if let InspectorFocus::Operation { setup_idx, op_idx } = tab.selection.inspector_focus
            && let Some(op) = tab
                .project()
                .setups
                .get(setup_idx)
                .and_then(|s| s.operations.get(op_idx))
            && let Some(tid) = &op.tool_id
            && let Some(t) = tab
                .project()
                .tool(tid)
                .or_else(|| self.global_tools.tool(tid))
        {
            return Some(t.clone());
        }
        if let InspectorFocus::ProjectTool { tool_idx } = tab.selection.inspector_focus
            && let Some(t) = tab.project().tools.get(tool_idx)
        {
            return Some(t.clone());
        }
        if let Some(setup) = tab.project().setups.get(tab.selection.active_setup_idx) {
            for op in &setup.operations {
                if let Some(tid) = &op.tool_id
                    && let Some(t) = tab
                        .project()
                        .tool(tid)
                        .or_else(|| self.global_tools.tool(tid))
                {
                    return Some(t.clone());
                }
            }
        }
        tab.project()
            .tools
            .first()
            .or_else(|| self.global_tools.tools.first())
            .cloned()
    }

    /// Dispatches [`analyze_machinability_reach`] on a background `rayon` task when the Reach /
    /// Min-R overlay is enabled and the `(cad_revision, setup_hash, tool_hash)` cache key changed.
    /// Idle frames with a matching cache key do zero work.
    pub(crate) fn sync_reach_heatmap_worker(&mut self, egui_ctx: &egui::Context) {
        if !self
            .tab_manager
            .active_tab()
            .is_some_and(|t| t.highlight.show_reach_heatmap)
        {
            return;
        }
        let Some((cad_doc, cad_rev)) = self.effective_cad_arc() else {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.workers.reach_result = None;
                tab.workers.reach_cache_key = None;
            }
            return;
        };
        let Some(tool) = self.active_tool_for_reach() else {
            if let Some(tab) = self.tab_manager.active_tab_mut() {
                tab.workers.reach_result = None;
                tab.workers.reach_cache_key = None;
            }
            return;
        };
        let Some(Ok(rs)) = self.active_resolved_setup() else {
            return;
        };
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let Some(setup) = tab
            .project()
            .setups
            .get(tab.selection.active_setup_idx)
            .cloned()
        else {
            return;
        };

        let key = compute_reach_cache_key(cad_rev, &setup, &rs, &tool, &tab.project().sketches);
        if tab.workers.reach_cache_key == Some(key) || tab.workers.reach_in_flight_key == Some(key)
        {
            return;
        }

        tab.workers.reach_in_flight_key = Some(key);
        let sketches = tab.project().sketches.clone();
        let tx = tab.workers.reach_job_tx.clone();
        let repaint_ctx = egui_ctx.clone();
        rayon::spawn(move || {
            let res = analyze_machinability_reach(&cad_doc, &sketches, &setup, &rs, &tool);
            let _ = tx.send((key, std::sync::Arc::new(res)));
            repaint_ctx.request_repaint();
        });
    }

    /// Handles 3D viewport hover snapping and click progression inside [`ViewportPickMode::Measure`].
    pub(crate) fn handle_measure_viewport_interaction(
        &mut self,
        ray: &Ray3,
        mm_per_px: f64,
        primary_click: bool,
        right_click: bool,
    ) {
        if right_click {
            let has_res = self
                .tab_manager
                .active_tab()
                .is_some_and(|t| t.selection.measure_state.result.is_some());
            if has_res {
                if let Some(tab) = self.tab_manager.active_tab_mut() {
                    tab.selection.measure_state.clear_measurement();
                    tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                }
            } else {
                self.toggle_measure_mode();
            }
            return;
        }

        let resolved_opt = self.active_resolved_setup().and_then(Result::ok);
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        let setup_frame = resolved_opt
            .as_ref()
            .map_or(RigidFrame3::IDENTITY, |rs| rs.frame);
        let snap_radius_mm = (mm_per_px * 10.0).clamp(0.3, 6.0);

        let mut best_t = f64::INFINITY;
        let mut best_target = None;

        // 1. Exact B-Rep pick + vertex/edge/plane/cylinder snap
        if let Some(m) = &tab.assets.model {
            let pick_ray = tab.highlight.world_ray_to_cad_model_space(ray);
            if let Some(hit) = m.picker.pick(&m.doc, &pick_ray, mm_per_px, PickFilter::Any)
                && let Some(t) = snap_brep_pick_to_measure_target(
                    &m.doc,
                    &m.topo,
                    &setup_frame,
                    &hit,
                    snap_radius_mm,
                )
            {
                best_t = hit.ray_t;
                best_target = Some(t);
            }
        }

        // 2. Exact 2D Sketch vertex / circle center snap (wins if closer along camera ray)
        if let Some(rs) = &resolved_opt {
            let doc_has_bodies = tab.assets.model.is_some();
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
            let posed_wcs_frame = rs.wcs_frame_posed();
            for sk in &tab.project().sketches {
                if !sk.visible {
                    continue;
                }
                let mut wf = if let Some(m) = &tab.assets.model {
                    resolve_sketch_world_frame_with_doc(&m.doc, sk, rs)
                } else {
                    resolve_sketch_world_frame(doc_has_bodies, sk, rs)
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
                if t <= 0.0 || t >= best_t + snap_radius_mm {
                    continue;
                }
                let hit_world = ray.origin + ray.dir * t;
                let hit_local = wf.world_to_local_point(hit_world);
                if let Some(sk_target) = snap_sketch_to_measure_target(
                    sk,
                    &wf,
                    &posed_wcs_frame,
                    DVec2::new(hit_local.x, hit_local.y),
                    snap_radius_mm,
                ) {
                    best_t = t;
                    best_target = Some(sk_target);
                }
            }
        }

        // 3. Fallback to triangle mesh surface point for STL/OBJ/3MF when no B-Rep/Sketch target hit
        if best_target.is_none()
            && let Some(m) = &tab.assets.model
        {
            let pick_ray = tab.highlight.world_ray_to_cad_model_space(ray);
            if let Some((pt_world, normal_world)) = m.picker.pick_surface_normal(&m.doc, &pick_ray)
            {
                best_target = Some(snap_mesh_hit_to_measure_target(
                    pt_world,
                    normal_world,
                    &setup_frame,
                ));
            }
        }

        // 4. Tool B3 Measure-mode snapping: enabled Fixture AABBs & Setup Stock box corners/faces
        if let Some(rs) = &resolved_opt
            && let Some(ray_wcs) = Ray3::new(
                setup_frame.world_to_local_point(ray.origin),
                setup_frame.world_to_local_dir(ray.dir),
            )
        {
            let try_aabb =
                |aabb: Aabb3, best_t: &mut f64, best_target: &mut Option<MeasureSnapTarget>| {
                    if !aabb.is_valid() {
                        return;
                    }
                    if let Some((t_hit, pt_wcs)) = intersect_ray_aabb(&ray_wcs, aabb)
                        && t_hit > 0.0
                        && t_hit < *best_t
                    {
                        let snapped =
                            snap_point_to_aabb_corner_or_face(pt_wcs, aabb, snap_radius_mm);
                        *best_t = t_hit;
                        *best_target = Some(MeasureSnapTarget::BRepVertex { pos_wcs: snapped });
                    }
                };
            if tab.highlight.show_fixtures
                && let Some(fg) = &tab.workers.cached_frame_geo
            {
                for rf in &fg.resolved_fixtures {
                    try_aabb(rf.aabb_wcs, &mut best_t, &mut best_target);
                }
            }
            if best_target.is_none() && tab.highlight.show_stock {
                try_aabb(rs.stock.aabb_wcs(), &mut best_t, &mut best_target);
            }
        }

        let source_mode = tab.selection.measure_state.stock_caliper.source_mode;
        let has_sim_for_setup = tab.sim_panel.active_result.is_some()
            && tab.sim_panel.active_setup_idx == tab.selection.active_setup_idx;

        if source_mode != MeasureSourceMode::SimulatedStock {
            tab.selection.measure_state.hovered_snap = best_target.clone();
            if primary_click && let Some(target) = best_target.clone() {
                tab.selection.measure_state.on_click_target(target);
            }
        } else {
            tab.selection.measure_state.hovered_snap = best_target.clone();
        }

        // Tool B1: Interactive Simulated Stock Caliper viewport click probing
        if primary_click
            && has_sim_for_setup
            && matches!(
                source_mode,
                MeasureSourceMode::SimulatedStock | MeasureSourceMode::Both
            )
        {
            let click_pt_wcs = best_target
                .as_ref()
                .map(MeasureSnapTarget::anchor_wcs)
                .or_else(|| {
                    let rs = resolved_opt.as_ref()?;
                    let ray_wcs = Ray3::new(
                        setup_frame.world_to_local_point(ray.origin),
                        setup_frame.world_to_local_dir(ray.dir),
                    )?;
                    intersect_ray_aabb(&ray_wcs, rs.stock.aabb_wcs()).map(|(_, pt)| pt)
                });
            if let Some(pt_wcs) = click_pt_wcs {
                let pt_arr = [pt_wcs.x, pt_wcs.y, pt_wcs.z];
                let probe_to_run = match tab.selection.measure_state.stock_caliper.probe_mode {
                    StockCaliperMode::Point => {
                        tab.selection.measure_state.stock_caliper.point_wcs = pt_arr;
                        Some(StockCaliperProbe::Point { point_wcs: pt_arr })
                    }
                    StockCaliperMode::Ray => {
                        let cal = &mut tab.selection.measure_state.stock_caliper;
                        if cal.ray_start_wcs.is_none() || cal.ray_end_wcs.is_some() {
                            cal.ray_start_wcs = Some(pt_arr);
                            cal.ray_end_wcs = None;
                            cal.ray_origin_input = pt_arr;
                            None
                        } else if let Some(start) = cal.ray_start_wcs {
                            cal.ray_end_wcs = Some(pt_arr);
                            let dir = [
                                pt_arr[0] - start[0],
                                pt_arr[1] - start[1],
                                pt_arr[2] - start[2],
                            ];
                            cal.ray_origin_input = start;
                            cal.ray_dir_input = dir;
                            Some(StockCaliperProbe::Ray {
                                origin_wcs: start,
                                dir_wcs: dir,
                            })
                        } else {
                            None
                        }
                    }
                    StockCaliperMode::GrooveSection => {
                        let cal = &mut tab.selection.measure_state.stock_caliper;
                        if let Some(start_xy) = cal.groove_first_click_xy.take() {
                            cal.groove_start_xy = start_xy;
                            cal.groove_end_xy = [pt_arr[0], pt_arr[1]];
                            cal.groove_z_ref_wcs = pt_arr[2];
                            Some(StockCaliperProbe::GrooveSection {
                                start_xy_wcs: start_xy,
                                end_xy_wcs: [pt_arr[0], pt_arr[1]],
                                z_ref_wcs: pt_arr[2],
                            })
                        } else {
                            cal.groove_first_click_xy = Some([pt_arr[0], pt_arr[1]]);
                            cal.groove_start_xy = [pt_arr[0], pt_arr[1]];
                            cal.groove_z_ref_wcs = pt_arr[2];
                            None
                        }
                    }
                    StockCaliperMode::VerifyTabs => Some(StockCaliperProbe::VerifyTabs),
                    StockCaliperMode::RotaryUZones => None,
                };
                if let Some(probe) = probe_to_run {
                    let _ = self.run_stock_caliper_probe_active_setup(probe);
                    return;
                }
            }
        }

        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
        }
    }

    /// Executes a [`StockCaliperProbe`] against the active tab's active Setup via
    /// [`ProjectQuery::ProbeSimulatedStock`], storing the report or error in
    /// `tab.selection.measure_state.stock_caliper` and syncing the 3D caliper gizmo.
    pub(crate) fn run_stock_caliper_probe_active_setup(
        &mut self,
        probe: StockCaliperProbe,
    ) -> Result<chip_sim::StockCaliperReport, String> {
        let Some(tab_idx) = self.tab_manager.active_project_tab_idx() else {
            return Err("no active project tab".to_string());
        };
        let (setup_idx, res) = {
            let Some(tab) = self.tab_manager.project_tab_at(tab_idx) else {
                return Err("no active project tab".to_string());
            };
            let s_idx = tab.selection.active_setup_idx;
            let query = ProjectQuery::ProbeSimulatedStock {
                setup_idx: s_idx,
                probe,
            };
            (s_idx, tab.query_project(query, Some(&self.global_tools)))
        };
        let _ = setup_idx;
        let Some(tab) = self.tab_manager.project_tab_at_mut(tab_idx) else {
            return Err("no active project tab".to_string());
        };
        match res {
            Ok(QueryOutcome::StockCaliper(report)) => {
                tab.selection.measure_state.stock_caliper.last_report = Some(report.clone());
                tab.selection.measure_state.stock_caliper.last_error = None;
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Ok(report)
            }
            Ok(_) => {
                let msg = "unexpected query outcome for ProbeSimulatedStock".to_string();
                tab.selection.measure_state.stock_caliper.last_error = Some(msg.clone());
                Err(msg)
            }
            Err(err) => {
                let msg = format!("[{}] {err}", err.error_code());
                tab.selection.measure_state.stock_caliper.last_error = Some(msg.clone());
                tab.highlight.measure_state = Some(tab.selection.measure_state.clone());
                Err(msg)
            }
        }
    }

    /// Applies a measured WCS Z coordinate to the focused Operation's Bottom Height with atomic
    /// Undo and Rest Machining invalidation via [`ProjectCommand::SetOperationBottomHeightWcs`].
    pub(crate) fn apply_measure_bottom_z_to_focused_op(&mut self, z_wcs: f64) {
        if !z_wcs.is_finite() {
            return;
        }
        let Some(tab) = self.tab_manager.active_tab_mut() else {
            return;
        };
        if let InspectorFocus::Operation { setup_idx, op_idx } = tab.selection.inspector_focus
            && setup_idx < tab.project().setups.len()
            && op_idx < tab.project().setups[setup_idx].operations.len()
        {
            let op_name = tab.project().setups[setup_idx].operations[op_idx]
                .name
                .clone();
            let fmt_z = tab.project().display_units.format_length(z_wcs);
            match tab.set_op_bottom_height_wcs(setup_idx, op_idx, z_wcs) {
                Ok(CommandOutcome::OperationBottomHeightUpdated { .. }) => {
                    tab.workers.cached_frame_geo = None;
                    tab.logs.push(format!(
                        "Set Bottom Height of '{op_name}' to WCS Z = {fmt_z}."
                    ));
                }
                Ok(_) => {}
                Err(err) => {
                    tab.logs
                        .push(format!("Failed to set Bottom Height of '{op_name}': {err}"));
                }
            }
        }
    }
}

fn intersect_ray_aabb(ray: &Ray3, aabb: Aabb3) -> Option<(f64, DVec3)> {
    let mut tmin = 0.0_f64;
    let mut tmax = f64::INFINITY;
    let orig = [ray.origin.x, ray.origin.y, ray.origin.z];
    let dir = [ray.dir.x, ray.dir.y, ray.dir.z];
    let bmin = [aabb.min.x, aabb.min.y, aabb.min.z];
    let bmax = [aabb.max.x, aabb.max.y, aabb.max.z];
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if orig[i] < bmin[i] || orig[i] > bmax[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir[i];
            let mut t1 = (bmin[i] - orig[i]) * inv;
            let mut t2 = (bmax[i] - orig[i]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some((tmin, ray.origin + ray.dir * tmin))
}

fn snap_point_to_aabb_corner_or_face(pt: DVec3, aabb: Aabb3, snap_radius_mm: f64) -> DVec3 {
    let mut best_corner = pt;
    let mut best_d = snap_radius_mm;
    for x in [aabb.min.x, aabb.max.x] {
        for y in [aabb.min.y, aabb.max.y] {
            for z in [aabb.min.z, aabb.max.z] {
                let c = DVec3::new(x, y, z);
                let d = pt.distance(c);
                if d < best_d {
                    best_d = d;
                    best_corner = c;
                }
            }
        }
    }
    best_corner
}
