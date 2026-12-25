//! CAD model inspection & single/pair entity measurement query handlers (`ProjectQuery::InspectCadModel`,
//! `ProjectQuery::MeasureCad`).

use chip_cad::{
    CadDocument, CadMeasureResolveError, CadMeasureTargetSpec, CadMeasurementReport,
    CadModelInspectionReport, MeasureSnapTarget, TopologyGraph, build_cad_measurement_report,
    inspect_cad_document, resolve_cad_measure_target,
};
use chip_cam::resolve_sketch_world_frame_with_doc;
use chip_math::{DVec3, RigidFrame3};
use chip_sketch::SketchEntity;

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError, get_setup, resolve_effective_cad_for_setup};

pub(crate) fn handle_inspect_cad_model(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    model_key: Option<&str>,
    include_topology: bool,
    expansion_seed_face: Option<u32>,
) -> Result<CadModelInspectionReport, QueryError> {
    let cad_doc = select_cad_document(doc, ctx, model_key)?;
    inspect_cad_document(cad_doc, include_topology, expansion_seed_face)
        .map_err(|fid| QueryError::FaceNotFound { face_id: fid.0 })
}

pub(crate) fn handle_measure_cad(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    setup_idx: Option<usize>,
    target_a: &CadMeasureTargetSpec,
    target_b: Option<&CadMeasureTargetSpec>,
) -> Result<CadMeasurementReport, QueryError> {
    let (cad_cow, setup_frame, resolved_setup) = if let Some(s_idx) = setup_idx {
        let setup = get_setup(doc, s_idx)?;
        let cad = resolve_effective_cad_for_setup(doc, s_idx, ctx);
        let resolved = setup
            .resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
            .map_err(|e| QueryError::SetupResolutionFailed {
                setup_id: setup.id.clone(),
                reason: e.to_string(),
            })?;
        let frame = resolved.frame;
        (cad, frame, Some(resolved))
    } else {
        let cad = select_cad_document(doc, ctx, None)
            .map(std::borrow::Cow::Borrowed)
            .unwrap_or_else(|_| std::borrow::Cow::Owned(CadDocument::empty()));
        (cad, RigidFrame3::IDENTITY, None)
    };

    let topo = TopologyGraph::build(&cad_cow);
    let snap_a = resolve_target(
        doc,
        &cad_cow,
        &topo,
        &setup_frame,
        resolved_setup.as_ref(),
        target_a,
    )?;
    let snap_b = match target_b {
        Some(tb) => Some(resolve_target(
            doc,
            &cad_cow,
            &topo,
            &setup_frame,
            resolved_setup.as_ref(),
            tb,
        )?),
        None => None,
    };

    Ok(build_cad_measurement_report(snap_a, snap_b))
}

fn select_cad_document<'a>(
    doc: &ProjectDocument,
    ctx: &'a QueryContext<'a>,
    model_key: Option<&str>,
) -> Result<&'a CadDocument, QueryError> {
    if let Some(key) = model_key {
        if let Some(docs) = ctx.cad_docs
            && let Some(found) = docs.get(key)
        {
            return Ok(found);
        }
        if let Some(primary) = ctx.primary_cad
            && (primary.source_name == key
                || doc
                    .models
                    .first()
                    .is_some_and(|m| m.id == key || m.path == key))
        {
            return Ok(primary);
        }
        return Err(QueryError::ModelNotFound {
            model_key: Some(key.to_string()),
        });
    }

    if let Some(primary) = ctx.primary_cad {
        return Ok(primary);
    }
    if let Some(docs) = ctx.cad_docs {
        if let Some(part) = doc
            .models
            .iter()
            .find(|m| m.role.is_part())
            .and_then(|m| docs.get(&m.id))
        {
            return Ok(part);
        }
        if let Some(any) = docs.values().next() {
            return Ok(any);
        }
    }
    Err(QueryError::ModelNotFound { model_key: None })
}

fn resolve_target(
    doc: &ProjectDocument,
    cad_doc: &CadDocument,
    topo: &TopologyGraph,
    setup_frame: &RigidFrame3,
    resolved_setup: Option<&chip_cam::ResolvedSetup>,
    spec: &CadMeasureTargetSpec,
) -> Result<MeasureSnapTarget, QueryError> {
    if let CadMeasureTargetSpec::SketchEntity {
        sketch_id,
        entity_idx,
    } = spec
    {
        let sketch = doc
            .sketches
            .iter()
            .find(|s| s.id == *sketch_id)
            .ok_or_else(|| QueryError::SketchNotFound {
                sketch_id: sketch_id.clone(),
            })?;
        let entry = sketch
            .entities
            .get(*entity_idx)
            .ok_or_else(|| QueryError::EntityNotFound {
                detail: format!(
                    "sketch '{}' entity index {} out of range ({})",
                    sketch_id,
                    entity_idx,
                    sketch.entities.len()
                ),
            })?;
        let to_wcs = |p2: chip_math::DVec2| -> DVec3 {
            if let Some(rs) = resolved_setup {
                let wf = resolve_sketch_world_frame_with_doc(cad_doc, sketch, rs);
                let pw = wf.local_to_world_point(DVec3::new(p2.x, p2.y, 0.0));
                setup_frame.world_to_local_point(pw)
            } else {
                DVec3::new(p2.x, p2.y, 0.0)
            }
        };
        return match &entry.entity {
            SketchEntity::Circle { diameter, .. } => {
                let c2 = entry
                    .entity
                    .circle_center_mm()
                    .unwrap_or(chip_math::DVec2::ZERO);
                Ok(MeasureSnapTarget::SketchCircle {
                    sketch_id: sketch_id.clone(),
                    center_wcs: to_wcs(c2),
                    diameter_mm: diameter.value_mm,
                })
            }
            _ => {
                let b = entry.entity.to_arc_polyline().exact_aabb();
                let c2 = if b.is_valid() {
                    b.center()
                } else {
                    chip_math::DVec2::ZERO
                };
                Ok(MeasureSnapTarget::SketchPoint {
                    sketch_id: sketch_id.clone(),
                    pos_wcs: to_wcs(c2),
                })
            }
        };
    }

    resolve_cad_measure_target(cad_doc, topo, setup_frame, spec).map_err(|e| match e {
        CadMeasureResolveError::FaceNotFound { face_id } => QueryError::FaceNotFound { face_id },
        CadMeasureResolveError::EdgeNotFound { edge_id } => QueryError::EdgeNotFound { edge_id },
        CadMeasureResolveError::FaceNotPlanar { face_id } => QueryError::IncompatibleMeasurePair {
            reason: format!("CAD face #{face_id} is not planar"),
        },
        CadMeasureResolveError::FaceNotCylindrical { face_id } => {
            QueryError::IncompatibleMeasurePair {
                reason: format!("CAD face #{face_id} is not cylindrical"),
            }
        }
        CadMeasureResolveError::VertexNotFound {
            vertex_idx,
            vertex_count,
        } => QueryError::EntityNotFound {
            detail: format!(
                "CAD vertex #{vertex_idx} out of range (model has {vertex_count} welded vertices)"
            ),
        },
        CadMeasureResolveError::UnresolvedSketchTarget { sketch_id } => {
            QueryError::SketchNotFound { sketch_id }
        }
        CadMeasureResolveError::NonFiniteCoordinates => QueryError::IncompatibleMeasurePair {
            reason: "measurement target coordinates must be finite".to_string(),
        },
    })
}
