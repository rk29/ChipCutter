//! Headless measurement, reach analysis, project validation, and machinability advisor hooks on
//! [`ChipCutterApp`].

use std::{path::Path, sync::Arc};

use chip_cad::{
    CadDocument, CadPicker, EdgeId, FaceId, MeasureSnapTarget, MeasurementResult, OrientedEdgeUse,
    PickFilter, PickTarget, TopologyGraph, expand_coaxial_hole_faces, find_coplanar_faces,
    find_same_diameter_holes, snap_brep_face_to_measure_target,
};
use chip_cam::{
    CamError, MachinabilityFix, ReachAnalysisResult, analyze_machinability_reach,
    apply_machinability_fix, compute_reach_cache_key,
};
use chip_machines::{MachineDefinition, builtin_generic_machine};
use chip_math::{DVec3, Ray3, RigidFrame3};
use chip_project::{
    ProjectMachinabilityReport, ProjectValidationReport, analyze_project_machinability,
    mark_ops_dirty_with_rest, validate_project_with_machine,
    validate_project_with_machine_and_parts,
};
use chip_tools::Tool;

use crate::{app::ChipCutterApp, panels::ViewportPickMode, viewport::MeasureToolState};

/// Return type of [`ChipCutterApp::pick_cad_entity_headless`]: `(picked_target, outward_surface_normal)`.
pub type HeadlessCadPickHit = (Option<(PickTarget, DVec3, f64)>, Option<(DVec3, DVec3)>);

impl ChipCutterApp {
    fn snap_brep_face_target(&self, face_id: FaceId) -> Result<MeasureSnapTarget, String> {
        let model = self
            .tab_manager
            .active_tab()
            .and_then(|t| t.assets.model.as_ref())
            .ok_or_else(|| "no loaded CAD model".to_string())?;
        let face = model
            .doc
            .face(face_id)
            .ok_or_else(|| format!("missing face {face_id:?}"))?;
        snap_brep_face_to_measure_target(
            model.doc.as_ref(),
            &model.topo,
            &RigidFrame3::IDENTITY,
            face_id,
            face.signature.centroid_mm,
            0.0,
        )
        .ok_or_else(|| format!("failed to snap face {face_id:?}"))
    }

    /// Measures a single [`MeasureSnapTarget`] through [`MeasureToolState`].
    pub fn measure_single_headless(&self, target: MeasureSnapTarget) -> Option<MeasurementResult> {
        let mut state = MeasureToolState::default();
        state.on_click_target(target);
        state.result
    }

    /// Measures a pair of [`MeasureSnapTarget`]s through [`MeasureToolState`].
    pub fn measure_pair_headless(
        &self,
        a: MeasureSnapTarget,
        b: MeasureSnapTarget,
    ) -> Option<MeasurementResult> {
        let mut state = MeasureToolState::default();
        state.on_click_target(a);
        state.on_click_target(b);
        state.result
    }

    /// Snaps B-Rep `face_id` on the loaded primary model and measures it via [`MeasureToolState`].
    pub fn measure_brep_face_headless(&self, face_id: FaceId) -> Result<MeasurementResult, String> {
        let target = self.snap_brep_face_target(face_id)?;
        self.measure_single_headless(target)
            .ok_or_else(|| "MeasureToolState returned no single-target result".to_string())
    }

    /// Snaps a pair of B-Rep faces on the loaded primary model and measures them via
    /// [`MeasureToolState`].
    pub fn measure_brep_face_pair_headless(
        &self,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, String> {
        let ta = self.snap_brep_face_target(face_a)?;
        let tb = self.snap_brep_face_target(face_b)?;
        self.measure_pair_headless(ta, tb)
            .ok_or_else(|| "MeasureToolState returned no pair-target result".to_string())
    }

    /// Activates interactive viewport Measure mode (`ViewportPickMode::Measure`), snaps the pair
    /// of B-Rep faces into `self.selection.measure_state`, synchronizes viewport highlight state,
    /// and returns the resulting [`MeasurementResult`].
    pub fn activate_measure_face_pair_headless(
        &mut self,
        face_a: FaceId,
        face_b: FaceId,
    ) -> Result<MeasurementResult, String> {
        let ta = self.snap_brep_face_target(face_a)?;
        let tb = self.snap_brep_face_target(face_b)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        tab.selection.pick_mode = ViewportPickMode::Measure;
        tab.selection.measure_state.reset_all();
        tab.selection.measure_state.on_click_target(ta);
        tab.selection.measure_state.on_click_target(tb);
        let result = tab
            .selection
            .measure_state
            .result
            .clone()
            .ok_or_else(|| "MeasureToolState returned no pair-target result".to_string())?;
        self.sync_viewport_scene_state();
        Ok(result)
    }

    /// Exits interactive Measure mode and clears active measurement anchors.
    pub fn clear_measure_mode_headless(&mut self) {
        if let Some(tab) = self.tab_manager.active_tab_mut() {
            tab.selection.measure_state.reset_all();
            tab.selection.pick_mode = ViewportPickMode::InspectEntity;
        }
        self.sync_viewport_scene_state();
    }

    /// Performs filtered 3D viewport ray-picking (`CadPicker::pick` + `pick_surface_normal`)
    /// against `cad_doc` in canonical `f64` millimeters.
    pub fn pick_cad_entity_headless(
        &self,
        cad_doc: &CadDocument,
        ray: Ray3,
        mm_per_pixel: f64,
        filter: PickFilter,
    ) -> HeadlessCadPickHit {
        let picker = CadPicker::build(cad_doc);
        let hit = picker
            .pick(cad_doc, &ray, mm_per_pixel, filter)
            .map(|h| (h.target, h.point_mm, h.ray_t));
        let surface_normal = picker.pick_surface_normal(cad_doc, &ray);
        (hit, surface_normal)
    }

    /// Expands a 3D selection along a connected open edge chain via `TopologyGraph`.
    pub fn expand_open_edge_chain_headless(
        &self,
        cad_doc: &CadDocument,
        start_edge: EdgeId,
        end_edge: EdgeId,
    ) -> Option<Vec<OrientedEdgeUse>> {
        let topo = TopologyGraph::build(cad_doc);
        topo.find_open_edge_chain(cad_doc, start_edge, end_edge)
    }

    /// Expands a planar face selection to all coplanar faces on the same body.
    pub fn expand_coplanar_faces_headless(
        &self,
        cad_doc: &CadDocument,
        seed_face: FaceId,
        normal_tol_rad: f64,
        height_tol_mm: f64,
    ) -> Vec<FaceId> {
        find_coplanar_faces(cad_doc, seed_face, normal_tol_rad, height_tol_mm)
    }

    /// Expands an internal cylindrical bore face to all matching-diameter holes on the same body.
    pub fn expand_same_diameter_holes_headless(
        &self,
        cad_doc: &CadDocument,
        seed_face: FaceId,
        axis_tol_rad: f64,
        radius_tol_mm: f64,
    ) -> Vec<FaceId> {
        find_same_diameter_holes(cad_doc, seed_face, axis_tol_rad, radius_tol_mm)
    }

    /// Expands an internal cylindrical bore face to all coaxial split/stepped bore faces.
    pub fn expand_coaxial_bores_headless(
        &self,
        cad_doc: &CadDocument,
        seed_face: FaceId,
    ) -> Vec<FaceId> {
        expand_coaxial_hole_faces(cad_doc, seed_face)
    }

    /// Runs Minimum-Radius & Reach analysis for `setup_idx` and `tool`, caching the result on the
    /// app's reach-analysis worker state.
    pub fn run_reach_analysis_headless(
        &mut self,
        setup_idx: usize,
        tool: &Tool,
    ) -> Result<ReachAnalysisResult, CamError> {
        let (cad_doc, cad_rev) = self.effective_cad_arc().ok_or(CamError::EmptyCadDocument)?;
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or(CamError::EmptyCadDocument)?;
        let setup = tab
            .project()
            .setups
            .get(setup_idx)
            .ok_or(CamError::EmptyCadDocument)?;
        let rs = setup.resolve_with_sketches(
            &cad_doc,
            &tab.project().sketches,
            tab.project().display_units,
        )?;
        let key = compute_reach_cache_key(cad_rev, setup, &rs, tool, &tab.project().sketches);
        let res = analyze_machinability_reach(&cad_doc, &tab.project().sketches, setup, &rs, tool);
        tab.workers.reach_cache_key = Some(key);
        tab.workers.reach_in_flight_key = None;
        tab.workers.reach_result = Some(Arc::new(res.clone()));
        Ok(res)
    }

    /// Validates the active project against loaded CAD geometry, optional `project_dir`, and
    /// optional `machine_override`.
    pub fn validate_active_project_headless(
        &self,
        project_dir: Option<&Path>,
        machine_override: Option<&MachineDefinition>,
    ) -> ProjectValidationReport {
        let dir = project_dir.or_else(|| self.active_project_dir());
        let Some(tab) = self.tab_manager.active_tab() else {
            let empty = chip_project::ProjectDocument::new("Untitled");
            return validate_project_with_machine(&empty, dir, None, machine_override);
        };
        if !tab.assets.part_cads.is_empty() {
            let parts = tab.assets.part_cad_docs(tab.project());
            validate_project_with_machine_and_parts(
                tab.project(),
                dir,
                Some(&parts),
                machine_override,
            )
        } else {
            let cad_doc = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
            validate_project_with_machine(tab.project(), dir, cad_doc, machine_override)
        }
    }

    /// Runs physics-backed Machinability Advisor analysis across the active project.
    pub fn analyze_machinability_headless(
        &self,
        machine: Option<&MachineDefinition>,
    ) -> ProjectMachinabilityReport {
        let fallback_machine;
        let resolved_machine = if let Some(m) = machine {
            m
        } else if let Some(active) = self.active_machine() {
            active
        } else {
            fallback_machine = builtin_generic_machine();
            &fallback_machine
        };
        let Some(tab) = self.tab_manager.active_tab() else {
            let empty = chip_project::ProjectDocument::new("Untitled");
            return analyze_project_machinability(&empty, resolved_machine, None);
        };
        let cad_doc = tab.assets.model.as_ref().map(|m| m.doc.as_ref());
        analyze_project_machinability(tab.project(), resolved_machine, cad_doc)
    }

    /// Applies a one-click safe [`MachinabilityFix`] to
    /// the active tab's `project.setups[setup_idx].operations[op_idx]` with atomic Undo and marks
    /// affected operations (plus downstream Rest operations) dirty.
    pub fn apply_machinability_fix_headless(
        &mut self,
        setup_idx: usize,
        op_idx: usize,
        fix: &MachinabilityFix,
    ) -> Result<(), String> {
        let (_, op) = self.setup_op_checked(setup_idx, op_idx)?;
        let op_name = op.name.clone();
        let fix_desc = fix.label();
        let tab = self
            .tab_manager
            .active_tab_mut()
            .ok_or_else(|| "no active project tab".to_string())?;
        let pre_doc = tab.project().clone();
        {
            let (project, history) = tab.legacy_doc_and_history_mut();
            if !apply_machinability_fix(&mut project.setups[setup_idx].operations[op_idx], fix) {
                return Err(format!(
                    "machinability fix '{fix_desc}' was not applicable to operation '{op_name}'"
                ));
            }
            history.record_before_edit("Apply Safe Machinability Fix", None, &pre_doc);
            mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
        }
        tab.logs
            .push(format!("Applied safe fix to '{op_name}': {fix_desc}."));
        tab.workers.cached_frame_geo = None;
        Ok(())
    }
}
