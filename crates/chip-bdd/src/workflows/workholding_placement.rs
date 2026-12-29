//! Driver-agnostic workholding, fixture-plate, multi-part placement, pattern instancing, and
//! 2D true-shape sheet-nesting geometry/audit workflows shared across all 4 drivers.

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument, PartKey, load_model_bytes_cad_doc};
use chip_cam::{
    MirrorPlane, PartPatternSpec, PartSelector, StockConfig, SurfaceMesh3D,
    surface3d::project_surface_z_slab_xy,
};
use chip_math::{Aabb3, DVec2, DVec3, RigidFrame3};
use chip_project::{
    FixturePlateApplyReport, ProjectDocument, ProjectSession, QueryContext,
    compose_setup_cad_document,
};

use crate::{
    driver::{
        nesting_patterns_types::{P47ComposedPartSummary, P47SheetNestOutcome},
        part_placement_types::P46PartBounds,
    },
    registry::StepError,
};

/// Resolves a setup index by ID or name (defaulting to `0` when `setup_id` is empty).
pub(crate) fn find_setup_idx_flexible(
    project: &ProjectDocument,
    setup_id: &str,
) -> Result<usize, StepError> {
    project
        .setups
        .iter()
        .position(|s| s.id == setup_id || s.name == setup_id)
        .or(if setup_id.is_empty() && !project.setups.is_empty() {
            Some(0)
        } else {
            None
        })
        .ok_or_else(|| StepError::Execution(format!("setup '{setup_id}' not found")))
}

/// Resolves a setup index strictly by setup ID.
pub(crate) fn find_setup_idx(
    project: &ProjectDocument,
    setup_id: &str,
) -> Result<usize, StepError> {
    project
        .setups
        .iter()
        .position(|s| s.id == setup_id)
        .ok_or_else(|| StepError::MissingState(format!("setup '{setup_id}'")))
}

/// Loads all `ModelRole::Part` CAD documents from raw bytes keyed by model path.
pub(crate) fn load_raw_part_cads(
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut part_cads = BTreeMap::new();
    for m in project.models.iter().filter(|m| m.role.is_part()) {
        let bytes = model_files.get(&m.path).ok_or_else(|| {
            StepError::MissingState(format!("missing model bytes for '{}' ({})", m.id, m.path))
        })?;
        let doc = load_model_bytes_cad_doc(&m.path, bytes, m.unit_override)
            .map_err(|e| StepError::Execution(format!("load part CAD '{}': {e}", m.path)))?;
        part_cads.insert(m.id.clone(), doc);
    }
    Ok(part_cads)
}

/// Resolves `setup_idx`'s stock bottom Z in world coordinates.
#[must_use]
pub(crate) fn resolve_setup_stock_bottom_z(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> f64 {
    let qctx = QueryContext::empty().with_cad_docs(part_cads);
    ProjectSession::new(project.clone())
        .setup_stock_bottom_z_world(setup_idx, &qctx)
        .unwrap_or(0.0)
}

/// Collects posed AABB bounds for every included part placement on `setup_idx`.
#[must_use]
pub(crate) fn collect_setup_part_bounds(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Vec<P46PartBounds> {
    let placements = project.effective_setup_part_placements(setup_idx, part_cads);
    let mut out = Vec::new();
    for pl in placements.iter().filter(|p| p.included) {
        let Some(doc) = part_cads.get(&pl.model_id) else {
            continue;
        };
        let body_filter: Vec<BodyId> = pl.body_index.map(BodyId).into_iter().collect();
        let aabb = pl.transform.posed_aabb_for_doc(doc, &body_filter);
        let key = match pl.body_index {
            Some(bi) => format!("{}:{bi}", pl.model_id),
            None => pl.model_id.clone(),
        };
        out.push(P46PartBounds {
            part_key: key,
            model_id: pl.model_id.clone(),
            min_mm: [aabb.min.x, aabb.min.y, aabb.min.z],
            max_mm: [aabb.max.x, aabb.max.y, aabb.max.z],
            translate_mm: pl.transform.translate_mm,
            rotate_deg: pl.transform.rotate_deg,
        });
    }
    out
}

/// Computes signed volume and outward-normal validity for a closed triangle mesh.
fn check_surface_mesh_outward(sm: &SurfaceMesh3D) -> (Aabb3, usize, f64, bool) {
    let tris = &sm.triangles;
    let verts = &sm.vertices;
    if tris.is_empty() || verts.is_empty() {
        return (Aabb3::EMPTY, 0, 0.0, false);
    }
    let mut aabb = Aabb3::EMPTY;
    let mut sum_pos = DVec3::ZERO;
    for &p in verts {
        aabb.extend_point(p);
        sum_pos += p;
    }
    let centroid = sum_pos / (verts.len() as f64);
    let mut signed_vol6 = 0.0_f64;
    let mut consistent_tris = 0usize;
    let mut valid_tris = 0usize;
    for t in tris {
        let v0 = verts[t.indices[0] as usize];
        let v1 = verts[t.indices[1] as usize];
        let v2 = verts[t.indices[2] as usize];
        let cross = (v1 - v0).cross(v2 - v0);
        if cross.length_squared() <= 1e-18 {
            continue;
        }
        valid_tris += 1;
        let a = v0 - centroid;
        let b = v1 - centroid;
        let c = v2 - centroid;
        signed_vol6 += a.dot(b.cross(c));
        if cross.dot(t.normal) > 0.0 {
            consistent_tris += 1;
        }
    }
    let vol = signed_vol6 / 6.0;
    let outward_ok = valid_tris > 0 && vol > 1e-6 && consistent_tris == valid_tris;
    (aabb, tris.len(), vol, outward_ok)
}

/// Summarizes composed CAD parts (per-part bounds, triangle count, provenance round-trip, and
/// outward-normal validity) from `compose_setup_cad_document`.
pub(crate) fn summarize_composed_setup_parts(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<(Vec<P47ComposedPartSummary>, bool), StepError> {
    let composed = compose_setup_cad_document(project, setup_idx, part_cads)
        .map_err(|e| StepError::Execution(format!("compose_setup_cad_document: {e}")))?;

    let mut body_ids_by_part: BTreeMap<String, Vec<BodyId>> = BTreeMap::new();
    for b in &composed.doc.bodies {
        if let Some((pk, local_bid)) = composed.provenance.body_to_local.get(&b.id) {
            if composed
                .provenance
                .resolve_composed_body_for_key(pk, *local_bid)
                != Some(b.id)
            {
                return Err(StepError::Assertion(format!(
                    "composed body provenance round-trip mismatch for {}",
                    pk.selector_string()
                )));
            }
            if pk.instance_id.is_some() && pk.instance_suffix().is_none() {
                return Err(StepError::Assertion(
                    "instanced PartKey returned None from instance_suffix".into(),
                ));
            }
            if let Some(src_doc) = part_cads.get(&pk.model_id) {
                if let Some(local_face) = src_doc.faces.iter().find(|f| f.body_id == *local_bid) {
                    if composed
                        .provenance
                        .resolve_composed_face_for_key(pk, local_face.id)
                        .is_none()
                    {
                        return Err(StepError::Assertion(format!(
                            "composed face provenance missing for {}",
                            pk.selector_string()
                        )));
                    }
                    if let Some(local_loop) =
                        src_doc.loops.iter().find(|l| l.face_id == local_face.id)
                        && composed
                            .provenance
                            .resolve_composed_loop_for_key(pk, local_loop.id)
                            .is_none()
                    {
                        return Err(StepError::Assertion(format!(
                            "composed loop provenance missing for {}",
                            pk.selector_string()
                        )));
                    }
                }
                if let Some(local_edge) = src_doc.edges.iter().find(|e| e.body_id == *local_bid)
                    && composed
                        .provenance
                        .resolve_composed_edge_for_key(pk, local_edge.id)
                        .is_none()
                {
                    return Err(StepError::Assertion(format!(
                        "composed edge provenance missing for {}",
                        pk.selector_string()
                    )));
                }
            }
        }
        let key_str = composed
            .provenance
            .body_to_part
            .get(&b.id)
            .map(PartKey::selector_string)
            .unwrap_or_else(|| format!("body_{}", b.id.0));
        body_ids_by_part.entry(key_str).or_default().push(b.id);
    }
    for m in &composed.doc.meshes {
        let key_str = composed
            .provenance
            .body_to_part
            .get(&m.id)
            .map(PartKey::selector_string)
            .unwrap_or_else(|| format!("mesh_{}", m.id.0));
        let vec = body_ids_by_part.entry(key_str).or_default();
        if !vec.contains(&m.id) {
            vec.push(m.id);
        }
    }

    let mut summaries = Vec::with_capacity(body_ids_by_part.len());
    let mut all_ok = !body_ids_by_part.is_empty();
    for (part_key, body_ids) in body_ids_by_part {
        let sm = SurfaceMesh3D::from_cad_document(&composed.doc, &body_ids, &RigidFrame3::IDENTITY);
        let (aabb, triangle_count, signed_vol, outward_normals_valid) =
            check_surface_mesh_outward(&sm);
        if !outward_normals_valid {
            all_ok = false;
        }
        summaries.push(P47ComposedPartSummary {
            part_key,
            min_mm: [aabb.min.x, aabb.min.y, aabb.min.z],
            max_mm: [aabb.max.x, aabb.max.y, aabb.max.z],
            triangle_count,
            signed_volume_mm3: signed_vol,
            outward_normals_valid,
        });
    }

    Ok((summaries, all_ok))
}

fn point_to_segment_dist_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-18 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn segments_intersect_2d(a0: DVec2, a1: DVec2, b0: DVec2, b1: DVec2) -> bool {
    let orient =
        |p: DVec2, q: DVec2, r: DVec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let o1 = orient(a0, a1, b0);
    let o2 = orient(a0, a1, b1);
    let o3 = orient(b0, b1, a0);
    let o4 = orient(b0, b1, a1);
    (o1 * o2 < 0.0) && (o3 * o4 < 0.0)
}

fn segment_to_segment_dist_2d(a0: DVec2, a1: DVec2, b0: DVec2, b1: DVec2) -> f64 {
    if segments_intersect_2d(a0, a1, b0, b1) {
        return 0.0;
    }
    point_to_segment_dist_2d(a0, b0, b1)
        .min(point_to_segment_dist_2d(a1, b0, b1))
        .min(point_to_segment_dist_2d(b0, a0, a1))
        .min(point_to_segment_dist_2d(b1, a0, a1))
}

fn ring_distance_2d(a: &[DVec2], b: &[DVec2]) -> f64 {
    if a.len() < 3 || b.len() < 3 {
        return f64::INFINITY;
    }
    let mut min_d = f64::INFINITY;
    for i in 0..a.len() {
        let a0 = a[i];
        let a1 = a[(i + 1) % a.len()];
        for j in 0..b.len() {
            let b0 = b[j];
            let b1 = b[(j + 1) % b.len()];
            let d = segment_to_segment_dist_2d(a0, a1, b0, b1);
            if d < min_d {
                min_d = d;
            }
        }
    }
    min_d
}

/// Computes exact 2D polygon inter-part clearance, border-margin compliance, and stock box
/// dimensions after a sheet-nesting run.
pub(crate) fn build_sheet_nest_outcome(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    report: chip_cam::SheetNestReport,
) -> P47SheetNestOutcome {
    let setup = &project.setups[setup_idx];
    let stock_box_dims_mm = match &setup.stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            ..
        } => Some([width_x.value_mm, depth_y.value_mm, height_z.value_mm]),
        _ => None,
    };

    let eps = 0.05;
    let margin = report.border_margin_mm;
    let mut placed_2d_aabbs = Vec::with_capacity(report.placed_instances.len());
    let mut all_within_border_margin = true;
    for rec in &report.placed_instances {
        placed_2d_aabbs.push((rec.bounds_min_xy_mm, rec.bounds_max_xy_mm));
        if rec.bounds_min_xy_mm[0] < margin - eps
            || rec.bounds_min_xy_mm[1] < margin - eps
            || rec.bounds_max_xy_mm[0] > report.sheet_width_mm - margin + eps
            || rec.bounds_max_xy_mm[1] > report.sheet_height_mm - margin + eps
        {
            all_within_border_margin = false;
        }
    }

    let mut posed_rings: Vec<Vec<Vec<DVec2>>> = Vec::new();
    if let Ok(composed) = compose_setup_cad_document(project, setup_idx, part_cads) {
        let mut by_part: BTreeMap<String, Vec<BodyId>> = BTreeMap::new();
        for b in &composed.doc.bodies {
            let k = composed
                .provenance
                .body_to_part
                .get(&b.id)
                .map(PartKey::selector_string)
                .unwrap_or_else(|| format!("body_{}", b.id.0));
            by_part.entry(k).or_default().push(b.id);
        }
        for m in &composed.doc.meshes {
            let k = composed
                .provenance
                .body_to_part
                .get(&m.id)
                .map(PartKey::selector_string)
                .unwrap_or_else(|| format!("mesh_{}", m.id.0));
            let v = by_part.entry(k).or_default();
            if !v.contains(&m.id) {
                v.push(m.id);
            }
        }
        for body_ids in by_part.values() {
            let sm =
                SurfaceMesh3D::from_cad_document(&composed.doc, body_ids, &RigidFrame3::IDENTITY);
            let z_lo = sm.bounds.min.z - 1.0;
            let z_hi = sm.bounds.max.z + 1.0;
            let slab = project_surface_z_slab_xy(&sm, z_lo, z_hi, 0.25);
            let mut rings = Vec::new();
            for reg in &slab.regions {
                let pts: Vec<DVec2> = reg.outer_ccw.segments.iter().map(|s| s.start()).collect();
                if pts.len() >= 3 {
                    rings.push(pts);
                }
            }
            if !rings.is_empty() {
                posed_rings.push(rings);
            }
        }
    }

    let mut min_clearance: Option<f64> = None;
    for i in 0..posed_rings.len() {
        for j in (i + 1)..posed_rings.len() {
            let mut pair_d = f64::INFINITY;
            for ra in &posed_rings[i] {
                for rb in &posed_rings[j] {
                    let d = ring_distance_2d(ra, rb);
                    if d < pair_d {
                        pair_d = d;
                    }
                }
            }
            if pair_d.is_finite() {
                min_clearance = Some(min_clearance.map_or(pair_d, |cur| cur.min(pair_d)));
            }
        }
    }

    P47SheetNestOutcome {
        report,
        placements: setup.part_placements.clone(),
        stock_box_dims_mm,
        placed_2d_aabbs,
        min_inter_part_clearance_mm: min_clearance,
        all_within_border_margin,
    }
}

/// Builds 4-quadrant mirror-XY pattern specs (`Yz`, `Xz`, and chained `Xz` on `Yz` mirror).
#[must_use]
pub(crate) fn build_mirror_xy_pattern_specs(
    setup: &chip_cam::Setup,
    model_id: &str,
    offset_mm: f64,
) -> Vec<PartPatternSpec> {
    let source = PartSelector::whole_model(model_id);
    let mut n = 1usize;
    let (pid_x, pid_y, pid_xy) = loop {
        let x = format!("mirror_x_{n}");
        let y = format!("mirror_y_{n}");
        let xy = format!("mirror_xy_{n}");
        let used = setup.part_patterns.iter().any(|p| {
            let id = p.pattern_id();
            id == x || id == y || id == xy
        });
        if !used {
            break (x, y, xy);
        }
        n += 1;
    };
    vec![
        PartPatternSpec::Mirror {
            pattern_id: pid_x.clone(),
            source: source.clone(),
            plane: MirrorPlane::Yz,
            offset_mm,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: pid_y,
            source: source.clone(),
            plane: MirrorPlane::Xz,
            offset_mm,
            keep_original: true,
        },
        PartPatternSpec::Mirror {
            pattern_id: pid_xy,
            source: source.with_instance(format!("{pid_x}_mirror_x")),
            plane: MirrorPlane::Xz,
            offset_mm,
            keep_original: true,
        },
    ]
}

/// Collects unique operation IDs created across the setups reported by a fixture-plate wizard run.
#[must_use]
pub(crate) fn collect_plate_wizard_op_ids(
    project: &ProjectDocument,
    report: &FixturePlateApplyReport,
) -> Vec<String> {
    let mut ids = Vec::new();
    for s_idx in [
        report.vise_prep_setup_idx,
        Some(report.setup1_idx),
        Some(report.setup2_idx),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(setup) = project.setups.get(s_idx) {
            for op in &setup.operations {
                if !ids.contains(&op.id) {
                    ids.push(op.id.clone());
                }
            }
        }
    }
    ids
}
