//! 2D Sketch dimension, entity, topology & plane inspection query handler
//! (`ProjectQuery::InspectSketch`, Part A5 + Tool B4).

use chip_cam::resolve_sketch_world_frame_with_doc;
use chip_sketch::{
    SketchAnchor, SketchInspectError, SketchInspectionReport, SketchResolvedPlane,
    inspect_sketch_layer,
};

use crate::document::ProjectDocument;

use super::{QueryContext, QueryError, get_setup, resolve_effective_cad_for_setup};

pub(crate) fn handle_inspect_sketch(
    doc: &ProjectDocument,
    ctx: &QueryContext<'_>,
    sketch_id: &str,
    measure_pair: Option<(usize, usize)>,
    setup_idx: Option<usize>,
) -> Result<SketchInspectionReport, QueryError> {
    let sketch = doc
        .sketches
        .iter()
        .find(|s| s.id == sketch_id)
        .ok_or_else(|| QueryError::SketchNotFound {
            sketch_id: sketch_id.to_string(),
        })?;

    let target_setup_idx = match setup_idx {
        Some(idx) => {
            get_setup(doc, idx)?;
            Some(idx)
        }
        None => doc
            .setups
            .iter()
            .position(|s| s.id == sketch.anchor.setup_id())
            .or_else(|| (!doc.setups.is_empty()).then_some(0)),
    };

    let resolved_plane_wcs = target_setup_idx.and_then(|s_idx| {
        let setup = doc.setups.get(s_idx)?;
        let cad = resolve_effective_cad_for_setup(doc, s_idx, ctx);
        let rs = setup
            .resolve_with_sketches(&cad, &doc.sketches, doc.display_units)
            .ok()?;
        let wf = resolve_sketch_world_frame_with_doc(cad.as_ref(), sketch, &rs);
        let origin_wcs = rs.frame.world_to_local_point(wf.origin_mm);
        let normal_wcs = rs.frame.world_to_local_dir(wf.z_axis).normalize_or_zero();
        Some(SketchResolvedPlane {
            origin_wcs: [origin_wcs.x, origin_wcs.y, origin_wcs.z],
            normal_wcs: [normal_wcs.x, normal_wcs.y, normal_wcs.z],
            z_wcs: origin_wcs.z,
            is_face_anchored: matches!(sketch.anchor, SketchAnchor::PlanarFace { .. }),
        })
    });

    inspect_sketch_layer(sketch, ctx.custom_fonts, measure_pair, resolved_plane_wcs).map_err(|e| {
        match e {
            SketchInspectError::EntityOutOfRange {
                entity_idx,
                entity_count,
            } => QueryError::EntityNotFound {
                detail: format!(
                    "sketch '{}' entity index {} out of range ({} entit(ies))",
                    sketch_id, entity_idx, entity_count
                ),
            },
        }
    })
}
