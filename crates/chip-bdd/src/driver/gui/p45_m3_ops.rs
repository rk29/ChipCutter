//! Milestone `p45-m3` `GuiDriver` implementations for filtered 3D viewport picking, topology
//! expansion, extended pair measurement + copyable readout, live `JobDispatcher` background
//! generation & cancellation, and pure-2D sketch/operation reordering.

use std::path::Path;

use chip_cad::{
    CadDocument, EdgeId, FaceId, PickFilter, TopologyGraph, snap_brep_edge_to_measure_target,
    snap_brep_face_to_measure_target,
};
use chip_cam::{FixturePlateClamp, FixturePlatePin};
use chip_math::{DVec3, DisplayUnit, Ray3, RigidFrame3};
use chip_project::{ProjectDocument, ToolpathCache};

use super::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT};
use crate::{
    driver::{
        DriverBackgroundCancelOutcome, DriverBackgroundGenOutcome, DriverBatchExportOutcome,
        DriverCadPickOutcome, DriverExtendedPairMeasureOutcome, DriverKeepoutPlateMutationOutcome,
        DriverTopologyExpandOutcome, DriverTopologyExpandRequest,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn pick_cad_entity_impl(
        &mut self,
        cad_doc: &CadDocument,
        ray: Ray3,
        mm_per_pixel: f64,
        filter: PickFilter,
    ) -> Result<DriverCadPickOutcome, StepError> {
        let (hit, surface_normal) =
            self.app
                .pick_cad_entity_headless(cad_doc, ray, mm_per_pixel, filter);
        Ok(DriverCadPickOutcome {
            target: hit.as_ref().map(|(t, _, _)| t.clone()),
            hit_point_mm: hit.as_ref().map(|(_, p, _)| *p),
            ray_t: hit.as_ref().map(|(_, _, t)| *t),
            surface_normal,
        })
    }

    pub(super) fn expand_cad_topology_impl(
        &mut self,
        cad_doc: &CadDocument,
        req: &DriverTopologyExpandRequest,
    ) -> Result<DriverTopologyExpandOutcome, StepError> {
        let mut out = DriverTopologyExpandOutcome::default();
        match *req {
            DriverTopologyExpandRequest::OpenEdgeChain {
                start_edge,
                end_edge,
            } => {
                out.open_chain = self
                    .app
                    .expand_open_edge_chain_headless(cad_doc, start_edge, end_edge);
            }
            DriverTopologyExpandRequest::CoplanarFaces {
                seed_face,
                normal_tol_rad,
                height_tol_mm,
            } => {
                out.faces = self.app.expand_coplanar_faces_headless(
                    cad_doc,
                    seed_face,
                    normal_tol_rad,
                    height_tol_mm,
                );
            }
            DriverTopologyExpandRequest::MatchingDiameterHoles {
                seed_face,
                axis_tol_rad,
                radius_tol_mm,
            } => {
                out.faces = self.app.expand_same_diameter_holes_headless(
                    cad_doc,
                    seed_face,
                    axis_tol_rad,
                    radius_tol_mm,
                );
            }
            DriverTopologyExpandRequest::CoaxialBores { seed_face } => {
                out.faces = self.app.expand_coaxial_bores_headless(cad_doc, seed_face);
            }
        }
        Ok(out)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure_extended_pair_targets_impl(
        &mut self,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        v1_edge: EdgeId,
        v1_hint: DVec3,
        v2_edge: EdgeId,
        v2_hint: DVec3,
        plane_face: FaceId,
        coax_bore_1: FaceId,
        coax_bore_2: FaceId,
    ) -> Result<DriverExtendedPairMeasureOutcome, StepError> {
        let topo = TopologyGraph::build(cad_doc);
        let frame = RigidFrame3::IDENTITY;

        let t_v1 = snap_brep_edge_to_measure_target(cad_doc, &frame, v1_edge, v1_hint, 2.0)
            .ok_or_else(|| StepError::Execution(format!("GUI snap vertex 1 on {v1_edge:?}")))?;
        let t_v2 = snap_brep_edge_to_measure_target(cad_doc, &frame, v2_edge, v2_hint, 2.0)
            .ok_or_else(|| StepError::Execution(format!("GUI snap vertex 2 on {v2_edge:?}")))?;
        let plane_centroid = cad_doc
            .face(plane_face)
            .map(|f| f.signature.centroid_mm)
            .ok_or_else(|| StepError::Execution(format!("missing plane face {plane_face:?}")))?;
        let t_plane = snap_brep_face_to_measure_target(
            cad_doc,
            &topo,
            &frame,
            plane_face,
            plane_centroid,
            0.0,
        )
        .ok_or_else(|| StepError::Execution(format!("GUI snap plane {plane_face:?}")))?;
        let c1_centroid = cad_doc
            .face(coax_bore_1)
            .map(|f| f.signature.centroid_mm)
            .ok_or_else(|| StepError::Execution(format!("missing bore face {coax_bore_1:?}")))?;
        let t_coax1 =
            snap_brep_face_to_measure_target(cad_doc, &topo, &frame, coax_bore_1, c1_centroid, 0.0)
                .ok_or_else(|| StepError::Execution(format!("GUI snap bore 1 {coax_bore_1:?}")))?;
        let c2_centroid = cad_doc
            .face(coax_bore_2)
            .map(|f| f.signature.centroid_mm)
            .ok_or_else(|| StepError::Execution(format!("missing bore face {coax_bore_2:?}")))?;
        let t_coax2 =
            snap_brep_face_to_measure_target(cad_doc, &topo, &frame, coax_bore_2, c2_centroid, 0.0)
                .ok_or_else(|| StepError::Execution(format!("GUI snap bore 2 {coax_bore_2:?}")))?;

        let vertex_to_vertex = self
            .app
            .measure_pair_headless(t_v1.clone(), t_v2)
            .ok_or_else(|| StepError::Execution("GUI vertex-to-vertex measure failed".into()))?;
        let point_to_plane = self
            .app
            .measure_pair_headless(t_v1, t_plane)
            .ok_or_else(|| StepError::Execution("GUI point-to-plane measure failed".into()))?;
        let coaxial_bore_alignment = self
            .app
            .measure_pair_headless(t_coax1, t_coax2)
            .ok_or_else(|| StepError::Execution("GUI coaxial bore measure failed".into()))?;

        let copy_text_v2v_mm = vertex_to_vertex.format_copy_text(DisplayUnit::Millimeter);
        let copy_text_p2p_mm = point_to_plane.format_copy_text(DisplayUnit::Millimeter);
        let copy_text_coax_mm = coaxial_bore_alignment.format_copy_text(DisplayUnit::Millimeter);
        let copy_text_v2v_in = vertex_to_vertex.format_copy_text(DisplayUnit::Inch);

        Ok(DriverExtendedPairMeasureOutcome {
            vertex_to_vertex,
            point_to_plane,
            coaxial_bore_alignment,
            copy_text_v2v_mm,
            copy_text_p2p_mm,
            copy_text_coax_mm,
            copy_text_v2v_in,
        })
    }

    pub(super) fn run_background_generation_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_filter: Option<usize>,
    ) -> Result<DriverBackgroundGenOutcome, StepError> {
        let _permit = GuiWorkerPermit::acquire();
        self.install_scene_for_driver(
            project,
            cad_doc,
            cad_revision,
            cache,
            setup_filter.unwrap_or(0),
        );
        let obs = self
            .app
            .run_background_generation_with_progress_headless(setup_filter, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;

        *project = self.app.project().clone();
        *cache = self.app.toolpath_cache().clone();
        Ok(DriverBackgroundGenOutcome {
            queued_count: obs.queued_count,
            progress_snapshots: obs.progress_snapshots,
            event_logs: obs.event_logs,
            elapsed_ms: obs.elapsed_ms,
            idle_at_end: obs.idle_at_end,
        })
    }

    pub(super) fn start_and_cancel_background_generation_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        setup_idx: usize,
    ) -> Result<DriverBackgroundCancelOutcome, StepError> {
        let _permit = GuiWorkerPermit::acquire();
        self.install_scene_for_driver(project, cad_doc, cad_revision, cache, setup_idx);
        let obs = self
            .app
            .start_and_cancel_background_generation_headless(setup_idx)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        *cache = self.app.toolpath_cache().clone();
        Ok(DriverBackgroundCancelOutcome {
            queued_count: obs.queued_count,
            in_flight_before_cancel: obs.in_flight_before_cancel,
            cancelled_count: obs.cancelled_count,
            idle_after_cancel: obs.idle_after_cancel,
            event_logs: obs.event_logs,
        })
    }

    pub(super) fn reorder_project_sketches_and_ops_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        sketch_from: usize,
        sketch_to: usize,
        op_from: usize,
        op_to: usize,
    ) -> Result<(), StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        self.app
            .reorder_sketches_and_ops_headless(setup_idx, sketch_from, sketch_to, op_from, op_to)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn export_all_setups_gcode_impl(
        &mut self,
        project: &mut ProjectDocument,
        cad_doc: &CadDocument,
        cad_revision: u64,
        cache: &mut ToolpathCache,
        output_dir: &Path,
    ) -> Result<DriverBatchExportOutcome, StepError> {
        let _permit = GuiWorkerPermit::acquire();
        self.install_scene_for_driver(project, cad_doc, cad_revision, cache, 0);
        let batch = self
            .app
            .generate_filtered_and_wait_headless(&self.ctx, None, None, HEADLESS_GUI_TIMEOUT)
            .map_err(StepError::Execution)?;
        if !batch.errors.is_empty() {
            return Err(StepError::Execution(format!(
                "GUI generate before batch export failed: {:?}",
                batch.errors
            )));
        }
        let summary = self
            .app
            .export_all_setups_headless(output_dir)
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        *cache = self.app.toolpath_cache().clone();
        let written_files = summary
            .setups
            .iter()
            .flat_map(|s| s.files_written.iter().cloned())
            .collect();
        Ok(DriverBatchExportOutcome {
            setup_count: summary.setups.len(),
            succeeded_setups: summary.succeeded_setup_count(),
            failed_setups: summary.failed_setup_count(),
            written_files,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn mutate_keepout_and_plate_hardware_impl(
        &mut self,
        project: &mut ProjectDocument,
        setup_idx: usize,
        op_idx: usize,
        fixture_idx: usize,
        updated_pin: FixturePlatePin,
        updated_clamp: FixturePlateClamp,
        remove_hardware_id: &str,
    ) -> Result<DriverKeepoutPlateMutationOutcome, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, setup_idx);
        let (
            promoted_shared_id,
            created_shared_id,
            detached_ok,
            pin_updated,
            clamp_updated,
            hardware_removed,
        ) = self
            .app
            .mutate_keepout_and_plate_hardware_headless(
                setup_idx,
                op_idx,
                fixture_idx,
                updated_pin,
                updated_clamp,
                remove_hardware_id,
            )
            .map_err(StepError::Execution)?;
        *project = self.app.project().clone();
        Ok(DriverKeepoutPlateMutationOutcome {
            promoted_shared_id,
            created_shared_id,
            detached_ok,
            pin_updated,
            clamp_updated,
            hardware_removed,
        })
    }
}
