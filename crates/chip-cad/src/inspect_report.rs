//! Canonical CAD Model & Surface Topology Inspection Report (`chip-cad`, Part A1 + Tool B6).
//!
//! Computes exact bounding boxes, detected & applied units, per-body summaries, face/edge counts
//! by analytic kind, coaxial logical holes, mesh watertight/manifold/signed-volume diagnostics,
//! per-face outward normal & periodic seam closure checks, and topology expansion previews.

use std::collections::{HashMap, HashSet};

use chip_math::{Aabb3, DVec3};
use serde::{Deserialize, Serialize};

use crate::{
    CadDocument, CurveKind, EdgeId, FaceId, SurfaceKind, TopologyGraph,
    model::StepUnitKind,
    topology::{expand_coaxial_hole_faces, find_coplanar_faces, group_coaxial_holes},
};

/// Per-body summary inside a [`CadModelInspectionReport`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyInspectionSummary {
    pub body_id: u32,
    pub name: String,
    pub face_count: usize,
    pub edge_count: usize,
    pub aabb_min_mm: [f64; 3],
    pub aabb_max_mm: [f64; 3],
    pub size_mm: [f64; 3],
}

/// Deduplicated coaxial internal bore summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CoaxialHoleSummary {
    pub primary_face_id: u32,
    pub face_ids: Vec<u32>,
    pub diameter_mm: f64,
    pub radius_mm: f64,
    pub depth_mm: f64,
    pub is_through_hole: bool,
    pub axis_origin_mm: [f64; 3],
    pub axis_dir: [f64; 3],
}

/// Aggregated triangle-mesh watertightness, manifoldness, and signed-volume summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MeshInspectionSummary {
    pub mesh_count: usize,
    pub triangle_count: usize,
    pub vertex_count: usize,
    pub is_watertight: bool,
    pub is_manifold: bool,
    pub open_boundary_edge_count: usize,
    pub non_manifold_edge_count: usize,
    pub signed_volume_mm3: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_unit: Option<String>,
    pub applied_unit: String,
}

/// Per-face topological and geometric audit entry populated when `include_topology == true`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FaceTopologyDetail {
    pub face_id: u32,
    pub body_id: u32,
    pub surface_kind: String,
    pub area_mm2: f64,
    pub aabb_min_mm: [f64; 3],
    pub aabb_max_mm: [f64; 3],
    pub normal_or_axis: [f64; 3],
    pub outward_normal_ok: bool,
    pub inner_loop_count: usize,
    pub is_periodic_surface: bool,
    pub periodic_seam_closed: bool,
}

/// Preview of assistive B-Rep topology expansions seeded from a single face.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TopologyExpansionPreview {
    pub seed_face_id: u32,
    pub coplanar_faces: Vec<u32>,
    pub coaxial_hole_faces: Vec<u32>,
    pub tangent_chain_edges: Vec<u32>,
    pub pocket_wall_faces: Vec<u32>,
}

/// Complete canonical CAD model & surface topology inspection report (Part A1 + Tool B6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CadModelInspectionReport {
    pub source_name: String,
    pub detected_unit: StepUnitKind,
    pub detected_unit_label: String,
    pub applied_unit_label: String,
    pub has_3d_geometry: bool,
    pub aabb_min_mm: [f64; 3],
    pub aabb_max_mm: [f64; 3],
    pub size_mm: [f64; 3],
    pub z_range_mm: [f64; 2],
    pub body_count: usize,
    pub bodies: Vec<BodyInspectionSummary>,
    pub face_count: usize,
    pub planar_face_count: usize,
    pub cylindrical_face_count: usize,
    pub internal_cylindrical_face_count: usize,
    pub external_cylindrical_face_count: usize,
    pub conical_face_count: usize,
    pub toroidal_face_count: usize,
    pub freeform_face_count: usize,
    pub logical_coaxial_holes: Vec<CoaxialHoleSummary>,
    pub edge_count: usize,
    pub line_edge_count: usize,
    pub circle_arc_edge_count: usize,
    pub ellipse_arc_edge_count: usize,
    pub freeform_edge_count: usize,
    pub welded_vertex_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh_summary: Option<MeshInspectionSummary>,
    pub all_face_normals_outward: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faces_topology: Option<Vec<FaceTopologyDetail>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topology_expansion: Option<TopologyExpansionPreview>,
}

/// Builds a canonical [`CadModelInspectionReport`] for `doc`.
///
/// Returns `Err(seed_face)` if `expansion_seed_face` does not exist in `doc`.
pub fn inspect_cad_document(
    doc: &CadDocument,
    include_topology: bool,
    expansion_seed_face: Option<u32>,
) -> Result<CadModelInspectionReport, FaceId> {
    if let Some(fid) = expansion_seed_face
        && doc.face(FaceId(fid)).is_none()
    {
        return Err(FaceId(fid));
    }

    let topo = TopologyGraph::build(doc);
    let (aabb_min_mm, aabb_max_mm, size_mm, z_range_mm) = aabb3_arrays(doc.aabb_mm);

    let bodies: Vec<BodyInspectionSummary> = if !doc.bodies.is_empty() {
        doc.bodies
            .iter()
            .map(|b| {
                let (bmin, bmax, bsz, _) = aabb3_arrays(b.aabb_mm);
                BodyInspectionSummary {
                    body_id: b.id.0,
                    name: b.name.clone(),
                    face_count: b.faces.len(),
                    edge_count: b.edges.len(),
                    aabb_min_mm: bmin,
                    aabb_max_mm: bmax,
                    size_mm: bsz,
                }
            })
            .collect()
    } else {
        doc.meshes
            .iter()
            .map(|m| {
                let (bmin, bmax, bsz, _) = aabb3_arrays(m.aabb_mm);
                BodyInspectionSummary {
                    body_id: m.id.0,
                    name: m.name.clone(),
                    face_count: 0,
                    edge_count: 0,
                    aabb_min_mm: bmin,
                    aabb_max_mm: bmax,
                    size_mm: bsz,
                }
            })
            .collect()
    };

    let mut planar_face_count = 0usize;
    let mut cylindrical_face_count = 0usize;
    let mut internal_cylindrical_face_count = 0usize;
    let mut external_cylindrical_face_count = 0usize;
    let mut conical_face_count = 0usize;
    let mut toroidal_face_count = 0usize;
    let mut freeform_face_count = 0usize;
    let mut internal_cyl_ids = Vec::new();

    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { .. } => planar_face_count += 1,
            SurfaceKind::Cylinder { is_internal, .. } => {
                cylindrical_face_count += 1;
                if is_internal {
                    internal_cylindrical_face_count += 1;
                    internal_cyl_ids.push(f.id);
                } else {
                    external_cylindrical_face_count += 1;
                }
            }
            SurfaceKind::Cone { .. } => conical_face_count += 1,
            SurfaceKind::Torus { .. } => toroidal_face_count += 1,
            SurfaceKind::OtherNurbs => freeform_face_count += 1,
        }
    }

    let logical_coaxial_holes: Vec<CoaxialHoleSummary> =
        group_coaxial_holes(doc, &internal_cyl_ids, DVec3::Z)
            .into_iter()
            .map(|h| CoaxialHoleSummary {
                primary_face_id: h.primary_face.0,
                face_ids: h.faces.iter().map(|f| f.0).collect(),
                diameter_mm: 2.0 * h.radius_mm,
                radius_mm: h.radius_mm,
                depth_mm: (h.span.top_proj_mm - h.span.bottom_proj_mm).max(0.0),
                is_through_hole: h.span.is_through_hole,
                axis_origin_mm: [h.axis_origin_mm.x, h.axis_origin_mm.y, h.axis_origin_mm.z],
                axis_dir: [h.axis_dir.x, h.axis_dir.y, h.axis_dir.z],
            })
            .collect();

    let mut line_edge_count = 0usize;
    let mut circle_arc_edge_count = 0usize;
    let mut ellipse_arc_edge_count = 0usize;
    let mut freeform_edge_count = 0usize;
    for e in &doc.edges {
        match e.curve {
            CurveKind::Line { .. } => line_edge_count += 1,
            CurveKind::CircleArc { .. } => circle_arc_edge_count += 1,
            CurveKind::EllipseArc => ellipse_arc_edge_count += 1,
            CurveKind::OtherNurbs => freeform_edge_count += 1,
        }
    }

    let mesh_summary = if !doc.meshes.is_empty() {
        let mut tri_count = 0usize;
        let mut vtx_count = 0usize;
        let mut open_edges = 0usize;
        let mut non_manifold = 0usize;
        let mut signed_vol = 0.0_f64;
        let mut all_watertight = true;
        for m in &doc.meshes {
            tri_count += m.triangles.len();
            vtx_count += m.vertices_mm.len();
            open_edges += m.diagnostics.open_boundary_edges;
            non_manifold += m.diagnostics.non_manifold_edges;
            signed_vol += m.diagnostics.signed_volume_mm3;
            all_watertight &= m.diagnostics.is_watertight;
        }
        let first = &doc.meshes[0];
        Some(MeshInspectionSummary {
            mesh_count: doc.meshes.len(),
            triangle_count: tri_count,
            vertex_count: vtx_count,
            is_watertight: all_watertight,
            is_manifold: non_manifold == 0,
            open_boundary_edge_count: open_edges,
            non_manifold_edge_count: non_manifold,
            signed_volume_mm3: signed_vol,
            detected_unit: first.detected_unit.map(|u| format!("{u:?}")),
            applied_unit: format!("{:?}", first.applied_unit),
        })
    } else {
        None
    };

    // Index pick triangles by face_id for O(T) normal & periodic seam checks.
    let mut tris_by_face: HashMap<FaceId, Vec<usize>> = HashMap::new();
    for (idx, tri) in doc.render_mesh.pick_triangles.iter().enumerate() {
        tris_by_face.entry(tri.face_id).or_default().push(idx);
    }

    let mut all_face_normals_outward = true;
    let mut topo_details = if include_topology {
        Some(Vec::with_capacity(doc.faces.len()))
    } else {
        None
    };

    for f in &doc.faces {
        let tri_indices = tris_by_face.get(&f.id).map(Vec::as_slice).unwrap_or(&[]);
        let outward_ok = check_face_outward_normal(doc, f, tri_indices);
        all_face_normals_outward &= outward_ok;

        if let Some(details) = &mut topo_details {
            let (is_periodic, seam_closed) =
                check_face_periodic_closure(doc, f, tri_indices, &topo);
            let (fmin, fmax, _, _) = aabb3_arrays(f.aabb_mm);
            let n = face_normal_or_axis(f);
            details.push(FaceTopologyDetail {
                face_id: f.id.0,
                body_id: f.body_id.0,
                surface_kind: surface_kind_slug(&f.surface).to_string(),
                area_mm2: f.area_mm2,
                aabb_min_mm: fmin,
                aabb_max_mm: fmax,
                normal_or_axis: [n.x, n.y, n.z],
                outward_normal_ok: outward_ok,
                inner_loop_count: f.inner_loops.len(),
                is_periodic_surface: is_periodic,
                periodic_seam_closed: seam_closed,
            });
        }
    }

    let topology_expansion =
        expansion_seed_face.map(|fid| build_topology_expansion_preview(doc, &topo, FaceId(fid)));

    let applied_unit_label = mesh_summary
        .as_ref()
        .map(|m| m.applied_unit.clone())
        .unwrap_or_else(|| "MILLIMETRE (1.0 mm)".to_string());

    Ok(CadModelInspectionReport {
        source_name: doc.source_name.clone(),
        detected_unit: doc.detected_unit,
        detected_unit_label: doc.detected_unit.label().to_string(),
        applied_unit_label,
        has_3d_geometry: doc.has_3d_geometry(),
        aabb_min_mm,
        aabb_max_mm,
        size_mm,
        z_range_mm,
        body_count: bodies.len(),
        bodies,
        face_count: doc.faces.len(),
        planar_face_count,
        cylindrical_face_count,
        internal_cylindrical_face_count,
        external_cylindrical_face_count,
        conical_face_count,
        toroidal_face_count,
        freeform_face_count,
        logical_coaxial_holes,
        edge_count: doc.edges.len(),
        line_edge_count,
        circle_arc_edge_count,
        ellipse_arc_edge_count,
        freeform_edge_count,
        welded_vertex_count: topo.vertices_mm.len(),
        mesh_summary,
        all_face_normals_outward,
        faces_topology: topo_details,
        topology_expansion,
    })
}

fn surface_kind_slug(kind: &SurfaceKind) -> &'static str {
    match kind {
        SurfaceKind::Plane { .. } => "plane",
        SurfaceKind::Cylinder { .. } => "cylinder",
        SurfaceKind::Cone { .. } => "cone",
        SurfaceKind::Torus { .. } => "torus",
        SurfaceKind::OtherNurbs => "nurbs",
    }
}

fn face_normal_or_axis(f: &crate::BRepFace) -> DVec3 {
    match f.surface {
        SurfaceKind::Plane { normal, .. } => normal.normalize_or_zero(),
        SurfaceKind::Cylinder { axis_dir, .. }
        | SurfaceKind::Cone { axis_dir, .. }
        | SurfaceKind::Torus { axis_dir, .. } => axis_dir.normalize_or_zero(),
        SurfaceKind::OtherNurbs => f.signature.normal_or_axis.normalize_or_zero(),
    }
}

fn aabb3_arrays(b: Aabb3) -> ([f64; 3], [f64; 3], [f64; 3], [f64; 2]) {
    if b.is_valid() {
        let s = b.size();
        (
            [b.min.x, b.min.y, b.min.z],
            [b.max.x, b.max.y, b.max.z],
            [s.x, s.y, s.z],
            [b.min.z, b.max.z],
        )
    } else {
        ([0.0; 3], [0.0; 3], [0.0; 3], [0.0; 2])
    }
}

fn check_face_outward_normal(
    doc: &CadDocument,
    face: &crate::BRepFace,
    tri_indices: &[usize],
) -> bool {
    match face.surface {
        SurfaceKind::Plane { normal, .. } => {
            let n = normal.normalize_or_zero();
            if n.length_squared() < 0.5 || !n.is_finite() {
                return false;
            }
            if tri_indices.is_empty() {
                return true;
            }
            let mut dot_sum = 0.0_f64;
            for &ti in tri_indices {
                let t = doc.render_mesh.pick_triangles[ti];
                let cross = (t.v1_mm - t.v0_mm).cross(t.v2_mm - t.v0_mm);
                dot_sum += cross.dot(n);
            }
            dot_sum >= -1e-6
        }
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            is_internal,
            ..
        } => {
            let u = axis_dir.normalize_or_zero();
            if u.length_squared() < 0.5 || !u.is_finite() {
                return false;
            }
            if tri_indices.is_empty() {
                return true;
            }
            let mut dot_sum = 0.0_f64;
            for &ti in tri_indices {
                let t = doc.render_mesh.pick_triangles[ti];
                let c = (t.v0_mm + t.v1_mm + t.v2_mm) / 3.0;
                let rel = c - axis_origin_mm;
                let rad = rel - u * rel.dot(u);
                let expected = if is_internal { -rad } else { rad };
                let cross = (t.v1_mm - t.v0_mm).cross(t.v2_mm - t.v0_mm);
                dot_sum += cross.dot(expected);
            }
            dot_sum >= -1e-6
        }
        SurfaceKind::Cone { .. } | SurfaceKind::Torus { .. } | SurfaceKind::OtherNurbs => {
            if tri_indices.is_empty() {
                return face.signature.normal_or_axis.is_finite();
            }
            tri_indices.iter().any(|&ti| {
                let t = doc.render_mesh.pick_triangles[ti];
                (t.v1_mm - t.v0_mm)
                    .cross(t.v2_mm - t.v0_mm)
                    .length_squared()
                    > 1e-12
            })
        }
    }
}

fn check_face_periodic_closure(
    doc: &CadDocument,
    face: &crate::BRepFace,
    tri_indices: &[usize],
    topo: &TopologyGraph,
) -> (bool, bool) {
    let is_periodic = matches!(
        face.surface,
        SurfaceKind::Cylinder { .. } | SurfaceKind::Cone { .. } | SurfaceKind::Torus { .. }
    );
    if !is_periodic {
        return (false, false);
    }

    // Verify all topological loops on this face form closed wires (every edge either closed
    // itself or every incident vertex inside the loop has degree >= 2).
    let mut loops_closed = true;
    for lid in face
        .outer_loop
        .into_iter()
        .chain(face.inner_loops.iter().copied())
    {
        let Some(lp) = doc.brep_loop(lid) else {
            continue;
        };
        if lp.edges.is_empty() {
            continue;
        }
        let mut deg: HashMap<u32, usize> = HashMap::new();
        for u in &lp.edges {
            if let Some(ep) = topo.endpoint_info(u.edge_id) {
                if ep.is_closed {
                    continue;
                }
                *deg.entry(ep.start_vertex.0).or_insert(0) += 1;
                *deg.entry(ep.end_vertex.0).or_insert(0) += 1;
            }
        }
        if deg.values().any(|&d| d < 2) {
            loops_closed = false;
        }
    }

    // If pick triangles exist for this periodic surface, check that its welded triangles are
    // non-empty and its boundary loops closed cleanly.
    let seam_closed = loops_closed && !tri_indices.is_empty();
    (true, seam_closed)
}

fn build_topology_expansion_preview(
    doc: &CadDocument,
    topo: &TopologyGraph,
    seed: FaceId,
) -> TopologyExpansionPreview {
    let coplanar_faces: Vec<u32> = find_coplanar_faces(doc, seed, 1e-3, 1e-2)
        .into_iter()
        .map(|f| f.0)
        .collect();
    let coaxial_hole_faces: Vec<u32> = expand_coaxial_hole_faces(doc, seed)
        .into_iter()
        .map(|f| f.0)
        .collect();

    let mut tangent_chain_edges = Vec::new();
    let mut pocket_wall_faces = Vec::new();
    if let Some(face) = doc.face(seed) {
        let mut loop_edge_set = HashSet::new();
        for lid in face
            .outer_loop
            .into_iter()
            .chain(face.inner_loops.iter().copied())
        {
            if let Some(lp) = doc.brep_loop(lid) {
                for u in &lp.edges {
                    if loop_edge_set.insert(u.edge_id) {
                        tangent_chain_edges.push(u.edge_id.0);
                    }
                }
            }
        }

        // Expand tangent-continuous neighbor edges from outer loop vertices (if any).
        let base_edges: Vec<EdgeId> = loop_edge_set.iter().copied().collect();
        for eid in base_edges {
            let Some(ep) = topo.endpoint_info(eid) else {
                continue;
            };
            for (vid, tan) in [
                (ep.start_vertex, ep.start_tangent),
                (ep.end_vertex, ep.end_tangent),
            ] {
                if let Some(inc) = topo.vertex_edges.get(vid.0 as usize) {
                    for &next_eid in inc {
                        if loop_edge_set.contains(&next_eid) {
                            continue;
                        }
                        if let Some(nep) = topo.endpoint_info(next_eid) {
                            let ntan = if nep.start_vertex == vid {
                                nep.start_tangent
                            } else {
                                nep.end_tangent
                            };
                            if tan.dot(ntan).abs() >= 0.995 && loop_edge_set.insert(next_eid) {
                                tangent_chain_edges.push(next_eid.0);
                            }
                        }
                    }
                }
            }
        }

        if let SurfaceKind::Plane { normal, .. } = face.surface {
            let floor_n = normal.normalize_or_zero();
            let mut wall_set = HashSet::new();
            for &eid in &loop_edge_set {
                let Some(edge) = doc.edge(eid) else {
                    continue;
                };
                for &adj_fid in &edge.adjacent_faces {
                    if adj_fid == seed || !wall_set.insert(adj_fid) {
                        continue;
                    }
                    if let Some(adj_face) = doc.face(adj_fid) {
                        let is_wall = match adj_face.surface {
                            SurfaceKind::Plane { normal: wn, .. } => {
                                wn.normalize_or_zero().dot(floor_n).abs() <= 0.15
                            }
                            SurfaceKind::Cylinder { axis_dir, .. } => {
                                axis_dir.normalize_or_zero().dot(floor_n).abs() >= 0.95
                            }
                            _ => false,
                        };
                        if is_wall {
                            pocket_wall_faces.push(adj_fid.0);
                        }
                    }
                }
            }
            pocket_wall_faces.sort_unstable();
        }
    }
    tangent_chain_edges.sort_unstable();

    TopologyExpansionPreview {
        seed_face_id: seed.0,
        coplanar_faces,
        coaxial_hole_faces,
        tangent_chain_edges,
        pocket_wall_faces,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_math::DEFAULT_TESS_CHORD_TOL_MM;

    use super::*;
    use crate::{CadKernel, MonstertruckKernel};

    #[test]
    fn inspects_step_bracket_dimensions_holes_normals_and_topology_expansion() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let doc = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let seed = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Plane { .. }) && !f.inner_loops.is_empty())
            .unwrap()
            .id
            .0;
        let rep = inspect_cad_document(&doc, true, Some(seed)).unwrap();
        assert!(rep.has_3d_geometry);
        assert!(rep.planar_face_count >= 6);
        assert!(!rep.logical_coaxial_holes.is_empty());
        assert!(rep.all_face_normals_outward);
        let details = rep.faces_topology.as_ref().unwrap();
        assert_eq!(details.len(), doc.faces.len());
        assert!(details.iter().any(|d| d.inner_loop_count >= 1));
        assert!(
            details
                .iter()
                .any(|d| d.is_periodic_surface && d.periodic_seam_closed)
        );
        let exp = rep.topology_expansion.as_ref().unwrap();
        assert_eq!(exp.seed_face_id, seed);
        assert!(!exp.pocket_wall_faces.is_empty());

        assert_eq!(
            inspect_cad_document(&doc, false, Some(999_999)),
            Err(FaceId(999_999))
        );
    }
}
