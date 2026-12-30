//! Milestone `p44-m4` Headless GUI driver implementations: bundle security pack, extended sketch
//! CRUD & custom font validation, built-in catalog sample materialization, entity-to-entity
//! measurement, and multi-checkpoint simulation timeline scrubbing.

use std::{collections::BTreeMap, path::Path};

use chip_cad::{
    CadDocument, EdgeId, FaceId, snap_brep_edge_to_measure_target, snap_mesh_hit_to_measure_target,
};
use chip_demos::SampleId;
use chip_math::{ArcPolyline2D, DVec3, RigidFrame3};
use chip_project::{BundleError, ProjectDocument};
use chip_sketch::{SketchEntityEntry, SketchTextSpec};

use crate::{
    driver::{
        DriverBuiltinUriLoadOutcome, DriverBundleErrorKind, DriverExtendedMeasurements,
        DriverLoadedSample, DriverSimSetupRequest, DriverTimelineScrubReport,
        DriverUnsafeBundleError,
        gui::{GuiDriver, GuiWorkerPermit, HEADLESS_GUI_TIMEOUT},
        in_process::bundle_sketch_mesh_ops::scrub_sim_result_checkpoints,
    },
    registry::StepError,
};

impl GuiDriver {
    pub(super) fn attempt_pack_bundle_impl(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let project = ProjectDocument::load_from_path(project_path)
            .map_err(|e| StepError::Execution(format!("load project for GUI pack: {e}")))?;
        self.app
            .install_headless_project_only(project, project_path.parent(), 0);
        match self
            .app
            .export_chipz_summary_headless(archive_path, allow_external_assets)
        {
            Ok(_) => Ok(Ok(())),
            Err(err) => Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: matches!(err, BundleError::UnsafeEntryPath { .. }),
                kind: DriverBundleErrorKind::from_bundle_error(&err),
                message: err.to_string(),
            })),
        }
    }

    pub(super) fn author_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entry: &SketchEntityEntry,
    ) -> Result<(), StepError> {
        let sk_idx = project
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        self.app
            .add_sketch_entity_headless(sk_idx, entry.clone())
            .map_err(|e| StepError::Execution(format!("GUI add_sketch_entity: {e}")))?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn move_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
        dx_mm: f64,
        dy_mm: f64,
    ) -> Result<(), StepError> {
        let sk_idx = project
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        self.app
            .move_sketch_entity_headless(sk_idx, entity_id, dx_mm, dy_mm)
            .map_err(|e| StepError::Execution(format!("GUI move_sketch_entity: {e}")))?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn remove_sketch_entity_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        entity_id: &str,
    ) -> Result<(), StepError> {
        let sk_idx = project
            .sketches
            .iter()
            .position(|s| s.id == sketch_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))?;
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        self.app
            .remove_sketch_entity_headless(sk_idx, entity_id)
            .map_err(|e| StepError::Execution(format!("GUI remove_sketch_entity: {e}")))?;
        *project = self.app.project().clone();
        Ok(())
    }

    pub(super) fn attempt_add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError> {
        self.app
            .install_headless_project_only(project.clone(), None, 0);
        match self
            .app
            .add_typography_to_sketch_headless(sketch_id, spec.clone())
        {
            Ok(strokes) => {
                *project = self.app.project().clone();
                Ok(Ok(strokes))
            }
            Err(err) => Ok(Err(err)),
        }
    }

    pub(super) fn load_builtin_sample_by_slug_impl(
        &mut self,
        slug: &str,
        empty_project: bool,
    ) -> Result<Result<DriverLoadedSample, String>, StepError> {
        let sample_id = match SampleId::from_cli_slug(slug) {
            Ok(id) => id,
            Err(err) => return Ok(Err(err)),
        };
        if !empty_project {
            return self.load_builtin_sample_impl(sample_id).map(Ok);
        }
        let _permit = GuiWorkerPermit::acquire();
        self.app
            .spawn_catalog_sample_load_headless(sample_id, false, &self.ctx);
        if !self
            .app
            .wait_for_model_load_settled(&self.ctx, HEADLESS_GUI_TIMEOUT)
        {
            return Err(StepError::Execution(format!(
                "GUI empty starter sample '{}' timed out while loading",
                sample_id.spec().canonical_slug
            )));
        }
        if let Some(err) = self.app.last_load_error() {
            return Ok(Err(err.to_string()));
        }
        let project = self.app.project().clone();
        let cad_doc = self
            .app
            .effective_cad_doc_and_rev()
            .map(|(doc, _)| doc.clone())
            .unwrap_or_else(CadDocument::empty);
        let mut extra_model_files = BTreeMap::new();
        let mut model_bytes = None;
        if let Ok(Some(raw)) = sample_id.generate_asset_bytes() {
            let fname = sample_id.spec().default_filename.to_string();
            extra_model_files.insert(fname.clone(), raw.clone());
            model_bytes = Some((fname, raw));
        }
        Ok(Ok(DriverLoadedSample {
            project,
            cad_doc,
            project_dir: None,
            model_bytes,
            extra_model_files,
        }))
    }

    pub(super) fn probe_builtin_uri_project_load_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverBuiltinUriLoadOutcome, StepError> {
        let _permit = GuiWorkerPermit::acquire();
        match self.app.open_project_headless(path) {
            Ok(_) => {
                let rejected_error = self.app.last_load_error().map(str::to_string);
                let loaded_model_count = usize::from(
                    self.app
                        .effective_cad_doc_and_rev()
                        .is_some_and(|(doc, _)| doc.has_3d_geometry()),
                );
                Ok(DriverBuiltinUriLoadOutcome {
                    rejected_error,
                    loaded_model_count,
                })
            }
            Err(err) => Ok(DriverBuiltinUriLoadOutcome {
                rejected_error: Some(err.to_string()),
                loaded_model_count: 0,
            }),
        }
    }

    pub(super) fn load_builtin_sample_impl(
        &mut self,
        sample_id: SampleId,
    ) -> Result<DriverLoadedSample, StepError> {
        let _permit = GuiWorkerPermit::acquire();
        self.app
            .load_catalog_sample_headless(&self.ctx, sample_id)
            .map_err(|e| {
                StepError::Execution(format!(
                    "GUI load_catalog_sample_headless '{}' failed: {e}",
                    sample_id.spec().canonical_slug
                ))
            })?;
        let project = self.app.project().clone();
        let cad_doc = self
            .app
            .effective_cad_doc_and_rev()
            .map(|(doc, _)| doc.clone())
            .unwrap_or_else(CadDocument::empty);
        let mut extra_model_files = BTreeMap::new();
        let mut model_bytes = None;
        if let Ok(Some(raw)) = sample_id.generate_asset_bytes() {
            let fname = sample_id.spec().default_filename.to_string();
            extra_model_files.insert(fname.clone(), raw.clone());
            model_bytes = Some((fname, raw));
        }
        if let Ok(fixtures) = sample_id.generate_fixture_assets() {
            for (_id, fname, bytes) in fixtures {
                extra_model_files.insert(fname, bytes);
            }
        }
        Ok(DriverLoadedSample {
            project,
            cad_doc,
            project_dir: None,
            model_bytes,
            extra_model_files,
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn measure_entity_targets_impl(
        &mut self,
        cad_doc: &CadDocument,
        _model_bytes: Option<(&str, &[u8])>,
        edge_id: EdgeId,
        bore_face_id: FaceId,
        plane_face_id: FaceId,
        mesh_p1: DVec3,
        mesh_p2: DVec3,
    ) -> Result<DriverExtendedMeasurements, StepError> {
        let project = ProjectDocument::new("GUI Measure Extended");
        self.install_scene_for_driver(
            &project,
            cad_doc,
            1,
            &chip_project::ToolpathCache::new(4),
            0,
        );
        let edge = cad_doc
            .edge(edge_id)
            .ok_or_else(|| StepError::Execution(format!("edge #{edge_id:?} not found")))?;
        let edge_target = snap_brep_edge_to_measure_target(
            cad_doc,
            &RigidFrame3::IDENTITY,
            edge_id,
            edge.aabb_mm.center(),
            0.0,
        )
        .ok_or_else(|| StepError::Execution("GUI snap edge failed".to_string()))?;
        let edge_result = self
            .app
            .measure_single_headless(edge_target)
            .ok_or_else(|| {
                StepError::Execution("GUI measure_single_headless returned None".to_string())
            })?;

        let bore_to_face_result = self
            .app
            .measure_brep_face_pair_headless(bore_face_id, plane_face_id)
            .map_err(|e| StepError::Execution(format!("GUI measure bore-to-face: {e}")))?;

        let m1 = snap_mesh_hit_to_measure_target(mesh_p1, DVec3::Z, &RigidFrame3::IDENTITY);
        let m2 = snap_mesh_hit_to_measure_target(mesh_p2, DVec3::Z, &RigidFrame3::IDENTITY);
        let mesh_hit_result = self.app.measure_pair_headless(m1, m2).ok_or_else(|| {
            StepError::Execution("GUI measure_pair_headless returned None".to_string())
        })?;

        Ok(DriverExtendedMeasurements {
            edge_result,
            bore_to_face_result,
            mesh_hit_result,
        })
    }

    pub(super) fn scrub_simulation_timeline_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<DriverTimelineScrubReport, StepError> {
        let primary = self.simulate_setup_impl(req)?;
        let full = primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("GUI simulation missing full_result".to_string())
        })?;
        // Drive the real GUI SimulationPanelState scrubber cursor through every requested timestamp.
        let total_t = full.timeline.total_time_sec;
        for &(_, frac) in scrub_fractions {
            let t = (total_t * frac.clamp(0.0, 1.0)).clamp(0.0, total_t);
            self.app.sim_panel_mut().current_time_sec = t;
            let _ = self.app.sim_panel_mut().is_busy();
        }
        if scrub_crash_timestamp
            && let Some(diag) = full
                .critical_diagnostics()
                .next()
                .or_else(|| full.diagnostics.first())
        {
            self.app.sim_panel_mut().current_time_sec = diag.timeline_time_sec;
        }
        scrub_sim_result_checkpoints(full, scrub_fractions, scrub_crash_timestamp)
    }
}
