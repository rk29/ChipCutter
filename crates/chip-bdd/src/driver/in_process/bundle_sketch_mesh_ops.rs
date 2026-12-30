//! Milestone `p44-m4` In-Process driver implementations: bundle security pack, extended sketch
//! CRUD & custom font validation, built-in catalog sample materialization, entity-to-entity
//! measurement, and multi-checkpoint simulation timeline scrubbing.

use std::{collections::BTreeMap, path::Path};

use chip_cad::{
    CadDocument, EdgeId, FaceId, TopologyGraph, load_model_bytes_cad_doc, measure_pair,
    measure_single, snap_brep_edge_to_measure_target, snap_brep_face_to_measure_target,
    snap_mesh_hit_to_measure_target,
};
use chip_demos::{SampleAssetKind, SampleBuildContext, SampleId};
use chip_math::{ArcPolyline2D, DVec3, RigidFrame3};
use chip_project::{
    BundleError, ProjectCommand, ProjectDocument, ProjectSession, QueryContext, SketchEntityInsert,
    compute_sha256_hex, export_chipz_bundle, external_or_suspicious_assets_referenced,
    resolve_model_path,
};
use chip_sim::SetupSimulationResult;
use chip_sketch::{
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchTextSpec, validate_ttf_font_bytes,
};
use chip_tools::{default_starter_tool_library, starter_undercut_tools};

use crate::{
    driver::{
        DriverBuiltinUriLoadOutcome, DriverBundleErrorKind, DriverExtendedMeasurements,
        DriverLoadedSample, DriverSimSetupRequest, DriverTimelineScrubReport,
        DriverTimelineScrubSample, DriverUnsafeBundleError, in_process::InProcessDriver,
    },
    registry::StepError,
};

pub(crate) fn in_process_measure_entity_targets(
    cad_doc: &CadDocument,
    edge_id: EdgeId,
    bore_face_id: FaceId,
    plane_face_id: FaceId,
    mesh_p1: DVec3,
    mesh_p2: DVec3,
) -> Result<DriverExtendedMeasurements, StepError> {
    let topo = TopologyGraph::build(cad_doc);
    let edge = cad_doc
        .edge(edge_id)
        .ok_or_else(|| StepError::Execution(format!("edge #{edge_id:?} not found in CAD doc")))?;
    let edge_hit = edge.aabb_mm.center();
    let edge_target =
        snap_brep_edge_to_measure_target(cad_doc, &RigidFrame3::IDENTITY, edge_id, edge_hit, 0.0)
            .ok_or_else(|| StepError::Execution(format!("failed to snap edge #{edge_id:?}")))?;
    let edge_result = measure_single(&edge_target);

    let bore_face = cad_doc
        .face(bore_face_id)
        .ok_or_else(|| StepError::Execution(format!("bore face #{bore_face_id:?} not found")))?;
    let plane_face = cad_doc
        .face(plane_face_id)
        .ok_or_else(|| StepError::Execution(format!("plane face #{plane_face_id:?} not found")))?;
    let bore_target = snap_brep_face_to_measure_target(
        cad_doc,
        &topo,
        &RigidFrame3::IDENTITY,
        bore_face_id,
        bore_face.aabb_mm.center(),
        0.0,
    )
    .ok_or_else(|| StepError::Execution("failed to snap cylindrical bore face".to_string()))?;
    let plane_target = snap_brep_face_to_measure_target(
        cad_doc,
        &topo,
        &RigidFrame3::IDENTITY,
        plane_face_id,
        plane_face.aabb_mm.center(),
        0.0,
    )
    .ok_or_else(|| StepError::Execution("failed to snap planar face".to_string()))?;
    let bore_to_face_result = measure_pair(&bore_target, &plane_target);

    let m1 = snap_mesh_hit_to_measure_target(mesh_p1, DVec3::Z, &RigidFrame3::IDENTITY);
    let m2 = snap_mesh_hit_to_measure_target(mesh_p2, DVec3::Z, &RigidFrame3::IDENTITY);
    let mesh_hit_result = measure_pair(&m1, &m2);

    Ok(DriverExtendedMeasurements {
        edge_result,
        bore_to_face_result,
        mesh_hit_result,
    })
}

pub(crate) fn scrub_sim_result_checkpoints(
    sim: &SetupSimulationResult,
    scrub_fractions: &[(&str, f64)],
    scrub_crash_timestamp: bool,
) -> Result<DriverTimelineScrubReport, StepError> {
    let total_t = sim.timeline.total_time_sec;
    let init_vol = sim.reconstruct_stock_at_time(0.0).compute_volume_mm3();
    let final_vol = sim.remaining_stock_volume_mm3;

    let mut samples = Vec::with_capacity(scrub_fractions.len());
    for &(label, frac) in scrub_fractions {
        let t = (total_t * frac.clamp(0.0, 1.0)).clamp(0.0, total_t);
        let snap = sim.timeline.sample_at_time(t).ok_or_else(|| {
            StepError::Assertion(format!("timeline.sample_at_time({t:.3}) returned None"))
        })?;
        let stock = sim.reconstruct_stock_at_time(t);
        let vol = stock.compute_volume_mm3();
        samples.push(DriverTimelineScrubSample {
            label: label.to_string(),
            time_sec: snap.time_sec,
            remaining_volume_mm3: vol,
            global_seg_idx: snap.global_seg_idx,
            op_id: snap.op_id,
            tip_pos_wcs: snap.tip_pos_wcs,
        });
    }

    let (crash_diagnostic, crash_sample) = if scrub_crash_timestamp {
        let diag = sim
            .critical_diagnostics()
            .next()
            .or_else(|| sim.diagnostics.first())
            .cloned();
        let sample = if let Some(ref d) = diag {
            let t = d.timeline_time_sec;
            let snap = sim.timeline.sample_at_time(t).ok_or_else(|| {
                StepError::Assertion(format!(
                    "crash timeline.sample_at_time({t:.3}) returned None"
                ))
            })?;
            let vol = sim.reconstruct_stock_at_time(t).compute_volume_mm3();
            Some(DriverTimelineScrubSample {
                label: "crash-timestamp".to_string(),
                time_sec: snap.time_sec,
                remaining_volume_mm3: vol,
                global_seg_idx: snap.global_seg_idx,
                op_id: snap.op_id,
                tip_pos_wcs: snap.tip_pos_wcs,
            })
        } else {
            None
        };
        (diag, sample)
    } else {
        (None, None)
    };

    Ok(DriverTimelineScrubReport {
        total_time_sec: total_t,
        initial_volume_mm3: init_vol,
        final_volume_mm3: final_vol,
        samples,
        crash_diagnostic,
        crash_sample,
    })
}

impl InProcessDriver {
    pub(super) fn attempt_pack_bundle_impl(
        &mut self,
        project_path: &Path,
        archive_path: &Path,
        allow_external_assets: bool,
    ) -> Result<Result<(), DriverUnsafeBundleError>, StepError> {
        let project = ProjectDocument::load_from_path(project_path)
            .map_err(|e| StepError::Execution(format!("load project for pack: {e}")))?;
        let proj_dir = project_path.parent();
        let flagged = external_or_suspicious_assets_referenced(&project, proj_dir);
        if !allow_external_assets && let Some(first) = flagged.first() {
            let err = BundleError::ExternalAssetBlocked {
                path: first.display().to_string(),
            };
            return Ok(Err(DriverUnsafeBundleError {
                is_unsafe_path: false,
                kind: DriverBundleErrorKind::from_bundle_error(&err),
                message: err.to_string(),
            }));
        }
        match export_chipz_bundle(&project, proj_dir, &[], &[], archive_path) {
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
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let res = session.execute(ProjectCommand::AddSketchEntity {
            sketch_idx: sk_idx,
            entity: SketchEntityInsert::Entry {
                entry: Box::new(entry.clone()),
            },
            undo_label: None,
        });
        *project = session.into_document();
        res.map(|_| ())
            .map_err(|e| StepError::Execution(format!("AddSketchEntity failed: {e}")))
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
        let ent_idx = project.sketches[sk_idx]
            .entities
            .iter()
            .position(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch entity '{entity_id}'")))?;
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let res = session.execute(ProjectCommand::MoveSketchEntity {
            sketch_idx: sk_idx,
            entity_idx: ent_idx,
            dx: dx_mm,
            dy: dy_mm,
            undo_label: None,
            undo_coalesce_key: None,
        });
        *project = session.into_document();
        res.map(|_| ())
            .map_err(|e| StepError::Execution(format!("MoveSketchEntity failed: {e}")))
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
        let ent_idx = project.sketches[sk_idx]
            .entities
            .iter()
            .position(|e| e.id == entity_id)
            .ok_or_else(|| StepError::MissingState(format!("sketch entity '{entity_id}'")))?;
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let res = session.execute(ProjectCommand::RemoveSketchEntity {
            sketch_idx: sk_idx,
            entity_idx: ent_idx,
        });
        *project = session.into_document();
        res.map(|_| ())
            .map_err(|e| StepError::Execution(format!("RemoveSketchEntity failed: {e}")))
    }

    pub(super) fn attempt_add_typography_sketch_impl(
        &mut self,
        project: &mut ProjectDocument,
        sketch_id: &str,
        spec: &SketchTextSpec,
    ) -> Result<Result<Vec<ArcPolyline2D>, String>, StepError> {
        if let SketchFontSource::CustomFile {
            ref path,
            face_index,
            ..
        } = spec.font
        {
            let resolved = resolve_model_path(None, path);
            let bytes = match std::fs::read(&resolved) {
                Ok(b) => b,
                Err(e) => {
                    return Ok(Err(format!(
                        "failed to read custom font '{}': {e}",
                        resolved.display()
                    )));
                }
            };
            if let Err(e) = validate_ttf_font_bytes(&bytes, face_index) {
                return Ok(Err(format!(
                    "corrupt or unsupported custom font '{}': {e}",
                    resolved.display()
                )));
            }
        }
        let Some(sk_idx) = project.sketches.iter().position(|s| s.id == sketch_id) else {
            return Err(StepError::MissingState(format!("sketch '{sketch_id}'")));
        };
        let entry = SketchEntityEntry {
            id: String::new(),
            name: "Typography".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Text(spec.clone()),
        };
        let mut custom_fonts = project.load_custom_fonts(None);
        if let SketchFontSource::CustomFile {
            ref path,
            ref sha256,
            ..
        } = spec.font
            && !custom_fonts.contains_key(path)
        {
            let resolved = resolve_model_path(None, path);
            if let Ok(bytes) = std::fs::read(&resolved) {
                let arc = std::sync::Arc::new(bytes);
                custom_fonts.insert(path.clone(), std::sync::Arc::clone(&arc));
                if !sha256.is_empty() {
                    custom_fonts.insert(sha256.clone(), arc);
                }
            }
        }
        let font_ref = (!custom_fonts.is_empty()).then_some(&custom_fonts);
        let strokes = spec.evaluate_polylines(font_ref);
        let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
        let qctx = QueryContext {
            custom_fonts: font_ref,
            ..QueryContext::default()
        };
        let res = session.execute_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx: sk_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(entry),
                },
                undo_label: None,
            },
            &qctx,
        );
        *project = session.into_document();
        res.map_err(|e| StepError::Execution(format!("AddSketchEntity typography failed: {e}")))?;
        Ok(Ok(strokes))
    }

    pub(super) fn load_builtin_sample_impl(
        &mut self,
        sample_id: SampleId,
    ) -> Result<DriverLoadedSample, StepError> {
        self.load_builtin_sample_inner(sample_id, false)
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
        self.load_builtin_sample_inner(sample_id, empty_project)
            .map(Ok)
    }

    pub(super) fn probe_builtin_uri_project_load_impl(
        &mut self,
        path: &Path,
    ) -> Result<DriverBuiltinUriLoadOutcome, StepError> {
        let project = ProjectDocument::load_from_path(path).map_err(|e| {
            StepError::Execution(format!(
                "load builtin-URI project '{}': {e}",
                path.display()
            ))
        })?;
        let mut rejected_error = None;
        let mut loaded_model_count = 0usize;
        for m in &project.models {
            match chip_project::load_model_entry_cad_doc_from_project(path.parent(), m) {
                Ok(_) => loaded_model_count += 1,
                Err(err) => {
                    if rejected_error.is_none() {
                        rejected_error = Some(err);
                    }
                }
            }
        }
        Ok(DriverBuiltinUriLoadOutcome {
            rejected_error,
            loaded_model_count,
        })
    }

    fn load_builtin_sample_inner(
        &mut self,
        sample_id: SampleId,
        empty_project: bool,
    ) -> Result<DriverLoadedSample, StepError> {
        let spec = sample_id.spec();
        let mut available_tools = default_starter_tool_library().tools;
        for t in starter_undercut_tools() {
            if !available_tools.iter().any(|x| x.id == t.id) {
                available_tools.push(t);
            }
        }

        let raw_opt = sample_id.generate_asset_bytes().map_err(|e| {
            StepError::Execution(format!(
                "generate sample '{}' asset: {e}",
                spec.canonical_slug
            ))
        })?;

        let (sha, loaded_doc, model_bytes) = if let Some(bytes) = raw_opt {
            let sha = compute_sha256_hex(&bytes);
            let doc = if spec.asset_kind == SampleAssetKind::Step || spec.asset_kind.is_3d_mesh() {
                load_model_bytes_cad_doc(spec.default_filename, &bytes, None).map_err(|e| {
                    StepError::Execution(format!("load sample '{}' CAD: {e}", spec.canonical_slug))
                })?
            } else {
                CadDocument::empty()
            };
            let mb = if spec.asset_kind == SampleAssetKind::Step || spec.asset_kind.is_3d_mesh() {
                Some((spec.default_filename.to_string(), bytes))
            } else {
                None
            };
            (sha, doc, mb)
        } else {
            (String::new(), CadDocument::empty(), None)
        };

        let asset_path = model_bytes.as_ref().map(|(fname, _)| fname.clone());
        let project = sample_id
            .build_project(&SampleBuildContext {
                doc: loaded_doc.has_3d_geometry().then_some(&loaded_doc),
                topo: None,
                asset_path,
                sha256_hex: &sha,
                available_tools: &available_tools,
                empty_project,
            })
            .map_err(|e| {
                StepError::Execution(format!(
                    "build sample '{}' project: {e}",
                    spec.canonical_slug
                ))
            })?;

        let mut extra_model_files = BTreeMap::new();
        if let Some((ref name, ref bytes)) = model_bytes {
            extra_model_files.insert(name.clone(), bytes.clone());
        }
        let fixture_assets = sample_id.generate_fixture_assets().map_err(|e| {
            StepError::Execution(format!(
                "generate sample '{}' fixture assets: {e}",
                spec.canonical_slug
            ))
        })?;
        for (_id, fname, bytes) in fixture_assets {
            extra_model_files.insert(fname, bytes);
        }

        let effective_doc = if loaded_doc.has_3d_geometry() {
            if let Some(m) = project.primary_part_model() {
                if !m.transform.is_identity() {
                    loaded_doc.transformed(&m.transform)
                } else {
                    loaded_doc
                }
            } else {
                loaded_doc
            }
        } else {
            loaded_doc
        };

        Ok(DriverLoadedSample {
            project,
            cad_doc: effective_doc,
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
        in_process_measure_entity_targets(
            cad_doc,
            edge_id,
            bore_face_id,
            plane_face_id,
            mesh_p1,
            mesh_p2,
        )
    }

    pub(super) fn scrub_simulation_timeline_impl(
        &mut self,
        req: DriverSimSetupRequest<'_>,
        scrub_fractions: &[(&str, f64)],
        scrub_crash_timestamp: bool,
    ) -> Result<DriverTimelineScrubReport, StepError> {
        let primary = self.simulate_setup_impl(req)?;
        let full = primary.full_result.as_ref().ok_or_else(|| {
            StepError::Execution("in-process simulation missing full_result".to_string())
        })?;
        scrub_sim_result_checkpoints(full, scrub_fractions, scrub_crash_timestamp)
    }
}
