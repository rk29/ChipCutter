//! Stage 5 of mesh 2.5D feature extraction: topological boundary chains, shared `BRepEdge`s,
//! directed `BRepLoop`s, `GeometricSignature`s, and per-face `RenderMesh` construction.

use std::collections::{BTreeMap, HashMap, HashSet};

use chip_math::{Aabb3, DVec3};

use crate::{
    mesh::TriangleMeshBody,
    model::{
        BRepEdge, BRepFace, BRepLoop, CurveKind, EdgeId, EdgePolyline, EntitySignatureKind, FaceId,
        FaceTriangle, GeometricSignature, LoopId, OrientedEdgeUse, RenderMesh, RenderVertex,
        SurfaceKind,
    },
};

use super::{
    cylinder_fit::{fit_circle_2d, orthonormal_basis_from_axis},
    features::{FinalizedFaceSpec, MeshAdjacency},
};

/// Maximum deviation (mm) from a straight chord to classify a boundary chain as `CurveKind::Line`.
const LINE_MAX_DEV_MM: f64 = 0.015;
/// Sharp corner kink threshold (degrees) splitting a 2-face boundary chain into separate edges.
const CHAIN_CORNER_KINK_DEG: f64 = 25.0;
/// RDP polyline simplification tolerance (mm) for `CurveKind::OtherNurbs` edges.
const NURBS_RDP_TOL_MM: f64 = 0.01;

/// Canonical face-pair key identifying the topological interface along a boundary mesh edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum FacePairKey {
    /// Manifold seam between two distinct segmented faces (`f_lo < f_hi`).
    Shared(FaceId, FaceId),
    /// Open mesh boundary or non-manifold boundary owned solely by `face`.
    Open(FaceId),
}

impl FacePairKey {
    fn from_faces(a: FaceId, b: Option<FaceId>) -> Self {
        match b {
            Some(other) if other != a => {
                if a < other {
                    Self::Shared(a, other)
                } else {
                    Self::Shared(other, a)
                }
            }
            _ => Self::Open(a),
        }
    }

    fn adjacent_faces(self) -> Vec<FaceId> {
        match self {
            Self::Shared(a, b) => vec![a, b],
            Self::Open(a) => vec![a],
        }
    }
}

/// Directed boundary half-edge on a specific segmented face.
#[derive(Debug, Clone, Copy)]
struct FaceHalfEdge {
    u: u32,
    v: u32,
    pair_key: FacePairKey,
}

/// Extracted canonical topological chain between corner vertices (or a single closed ring).
struct ExtractedChain {
    pair_key: FacePairKey,
    vertices: Vec<u32>,
    is_closed: bool,
}

/// Output of Stage 5 ready to assemble into a [`crate::CadDocument`].
pub(crate) struct BuiltMeshTopology {
    pub faces: Vec<BRepFace>,
    pub loops: Vec<BRepLoop>,
    pub edges: Vec<BRepEdge>,
    pub render_mesh: RenderMesh,
}

/// Constructs canonical shared `BRepEdge`s, directed `BRepLoop`s, `BRepFace`s with
/// `GeometricSignature`s, and per-face `RenderMesh` geometry for segmented mesh faces.
pub(crate) fn build_mesh_topology_and_render_mesh(
    mesh: &TriangleMeshBody,
    adj: &MeshAdjacency,
    face_specs: &[FinalizedFaceSpec],
    tri_face: &[FaceId],
) -> BuiltMeshTopology {
    let n_faces = face_specs.len();

    // 1. Collect directed boundary half-edges per face and unique undirected boundary mesh edges.
    let mut face_half_edges: Vec<Vec<FaceHalfEdge>> = vec![Vec::new(); n_faces];
    let mut undir_pair_edges: BTreeMap<(FacePairKey, u32, u32), ()> = BTreeMap::new();

    for (ti, tri) in mesh.triangles.iter().enumerate() {
        let fid = tri_face[ti];
        let verts = tri.indices;
        let he = [
            (verts[0], verts[1]),
            (verts[1], verts[2]),
            (verts[2], verts[0]),
        ];
        for (e_idx, (u, v)) in he.into_iter().enumerate() {
            let nbr_face = adj.tri_neighbors[ti][e_idx].map(|nti| tri_face[nti]);
            if nbr_face == Some(fid) {
                continue;
            }
            let pair_key = FacePairKey::from_faces(fid, nbr_face);
            face_half_edges[fid.0 as usize].push(FaceHalfEdge { u, v, pair_key });
            let (lo, hi) = if u < v { (u, v) } else { (v, u) };
            undir_pair_edges.insert((pair_key, lo, hi), ());
        }
    }

    // 2. Build vertex boundary-graph incidence to detect topological corners (`degree != 2`,
    //    different face pairs meeting at a vertex, or sharp 3D corner kinks `> 25°`).
    let mut vert_edges: HashMap<u32, Vec<(FacePairKey, u32)>> = HashMap::new();
    for &(pair_key, lo, hi) in undir_pair_edges.keys() {
        vert_edges.entry(lo).or_default().push((pair_key, hi));
        vert_edges.entry(hi).or_default().push((pair_key, lo));
    }

    let corner_cos = CHAIN_CORNER_KINK_DEG.to_radians().cos();
    let mut corner_verts: HashSet<u32> = HashSet::new();
    for (&v, inc) in &vert_edges {
        if inc.len() != 2 || inc[0].0 != inc[1].0 {
            corner_verts.insert(v);
            continue;
        }
        let pv = mesh.vertices_mm[v as usize];
        let p0 = mesh.vertices_mm[inc[0].1 as usize];
        let p1 = mesh.vertices_mm[inc[1].1 as usize];
        let d0 = (pv - p0).normalize_or_zero();
        let d1 = (p1 - pv).normalize_or_zero();
        if d0.dot(d1) < corner_cos {
            corner_verts.insert(v);
        }
    }

    // 3. Trace maximal canonical chains across undirected boundary edges for each `FacePairKey`.
    let chains = trace_canonical_chains(&undir_pair_edges, &corner_verts);

    // Map each directed mesh step `(pair_key, u, v) -> (EdgeId, forward)` so each face's boundary
    // half-edges resolve directly into canonical `OrientedEdgeUse` records.
    let mut step_to_edge: HashMap<(FacePairKey, u32, u32), (EdgeId, bool)> =
        HashMap::with_capacity(undir_pair_edges.len() * 2);

    let mut edges: Vec<BRepEdge> = Vec::with_capacity(chains.len());
    let mut edge_polylines: Vec<EdgePolyline> = Vec::with_capacity(chains.len());
    let mut edge_end_verts: Vec<(u32, u32, bool)> = Vec::with_capacity(chains.len());

    for (idx, chain) in chains.iter().enumerate() {
        let edge_id = EdgeId(idx as u32);
        let adj_faces = chain.pair_key.adjacent_faces();
        let raw_pts: Vec<DVec3> = chain
            .vertices
            .iter()
            .map(|&vi| mesh.vertices_mm[vi as usize])
            .collect();

        for w in chain.vertices.windows(2) {
            step_to_edge.insert((chain.pair_key, w[0], w[1]), (edge_id, true));
            step_to_edge.insert((chain.pair_key, w[1], w[0]), (edge_id, false));
        }

        let v_start = chain.vertices.first().copied().unwrap_or(0);
        let v_end = chain.vertices.last().copied().unwrap_or(v_start);
        edge_end_verts.push((v_start, v_end, chain.is_closed));

        let (curve, poly_pts, length_mm) =
            classify_chain_curve(&raw_pts, chain.is_closed, &adj_faces, face_specs);
        let aabb_mm = Aabb3::from_points(poly_pts.iter().copied());
        let signature = build_edge_signature(&curve, &poly_pts, length_mm, aabb_mm);

        edge_polylines.push(EdgePolyline {
            edge_id,
            points_mm: poly_pts,
        });
        edges.push(BRepEdge {
            id: edge_id,
            body_id: mesh.id,
            curve,
            length_mm,
            aabb_mm,
            adjacent_faces: adj_faces,
            loops: Vec::new(),
            signature,
        });
    }

    // 4. For each face, collapse its boundary half-edges into unique `OrientedEdgeUse`s and stitch
    //    into closed `BRepLoop` cycles, classifying outer vs inner loops deterministically.
    let mut loops: Vec<BRepLoop> = Vec::new();
    let mut faces: Vec<BRepFace> = Vec::with_capacity(n_faces);

    for (f_idx, spec) in face_specs.iter().enumerate() {
        let face_id = FaceId(f_idx as u32);
        let mut unique_uses: Vec<OrientedEdgeUse> = Vec::new();
        let mut seen_use: HashSet<(EdgeId, bool)> = HashSet::new();

        for he in &face_half_edges[f_idx] {
            if let Some(&(edge_id, forward)) = step_to_edge.get(&(he.pair_key, he.u, he.v))
                && seen_use.insert((edge_id, forward))
            {
                unique_uses.push(OrientedEdgeUse { edge_id, forward });
            }
        }
        unique_uses.sort_by_key(|u| (u.edge_id.0, !u.forward));

        let cycles = stitch_face_edge_cycles(
            mesh,
            &unique_uses,
            &edge_end_verts,
            &edge_polylines,
            spec.surface,
        );

        let outer_cycle_idx =
            select_outer_cycle_index(&cycles, &edge_polylines, &edges, spec.surface);

        let normal_hint = match spec.surface {
            SurfaceKind::Plane { normal, .. } => normal,
            SurfaceKind::Cylinder { axis_dir, .. }
            | SurfaceKind::Cone { axis_dir, .. }
            | SurfaceKind::Torus { axis_dir, .. } => axis_dir,
            SurfaceKind::OtherNurbs => DVec3::Z,
        };

        let mut outer_loop: Option<LoopId> = None;
        let mut inner_loops: Vec<LoopId> = Vec::new();

        for (c_idx, cycle_uses) in cycles.into_iter().enumerate() {
            if cycle_uses.is_empty() {
                continue;
            }
            let loop_id = LoopId(loops.len() as u32);
            let is_outer = Some(c_idx) == outer_cycle_idx;
            let mut loop_aabb = Aabb3::EMPTY;
            let mut loop_len = 0.0_f64;

            for u in &cycle_uses {
                if let Some(edge_rec) = edges.get_mut(u.edge_id.0 as usize) {
                    if !edge_rec.adjacent_faces.contains(&face_id) {
                        edge_rec.adjacent_faces.push(face_id);
                    }
                    if !edge_rec.loops.contains(&loop_id) {
                        edge_rec.loops.push(loop_id);
                    }
                    loop_aabb = loop_aabb.union(&edge_rec.aabb_mm);
                    loop_len += edge_rec.length_mm;
                }
            }

            loops.push(BRepLoop {
                id: loop_id,
                face_id,
                is_outer,
                edges: cycle_uses,
                signature: GeometricSignature {
                    kind: EntitySignatureKind::EdgeLoop,
                    normal_or_axis: normal_hint,
                    centroid_mm: loop_aabb.center(),
                    characteristic_measure: loop_len,
                    aabb_mm: loop_aabb,
                },
            });

            if is_outer {
                outer_loop = Some(loop_id);
            } else {
                inner_loops.push(loop_id);
            }
        }

        let face_sig =
            build_face_signature(&spec.surface, spec.centroid_mm, spec.area_mm2, spec.aabb_mm);
        faces.push(BRepFace {
            id: face_id,
            body_id: mesh.id,
            surface: spec.surface,
            area_mm2: spec.area_mm2,
            aabb_mm: spec.aabb_mm,
            outer_loop,
            inner_loops,
            signature: face_sig,
        });
    }

    // 5. Build per-face `RenderMesh` (exact analytic normals for Plane & Cylinder, crease-angle
    //    smooth normals for OtherNurbs, exact `f64` pick_triangles, and ordered edge_polylines).
    let render_mesh = build_segmented_render_mesh(mesh, face_specs, tri_face, edge_polylines);

    BuiltMeshTopology {
        faces,
        loops,
        edges,
        render_mesh,
    }
}

/// Traces all undirected boundary edges grouped by `FacePairKey` into maximal vertex chains.
fn trace_canonical_chains(
    undir_pair_edges: &BTreeMap<(FacePairKey, u32, u32), ()>,
    corner_verts: &HashSet<u32>,
) -> Vec<ExtractedChain> {
    // Group undirected edges by `FacePairKey` in deterministic `BTreeMap` order.
    let mut by_pair: BTreeMap<FacePairKey, Vec<(u32, u32)>> = BTreeMap::new();
    for &(pair_key, lo, hi) in undir_pair_edges.keys() {
        by_pair.entry(pair_key).or_default().push((lo, hi));
    }

    let mut chains: Vec<ExtractedChain> = Vec::new();

    for (pair_key, edge_list) in by_pair {
        let mut adj: BTreeMap<u32, Vec<(u32, usize)>> = BTreeMap::new();
        for (e_idx, &(a, b)) in edge_list.iter().enumerate() {
            adj.entry(a).or_default().push((b, e_idx));
            adj.entry(b).or_default().push((a, e_idx));
        }
        for list in adj.values_mut() {
            list.sort_unstable();
        }

        let mut used = vec![false; edge_list.len()];

        // First trace all open chains starting at corner vertices (or degree != 2 within this pair).
        let start_verts: Vec<u32> = adj
            .iter()
            .filter_map(|(&v, inc)| {
                if corner_verts.contains(&v) || inc.len() != 2 {
                    Some(v)
                } else {
                    None
                }
            })
            .collect();

        for start_v in start_verts {
            let Some(inc) = adj.get(&start_v) else {
                continue;
            };
            for &(next_v, e_idx) in inc {
                if used[e_idx] {
                    continue;
                }
                used[e_idx] = true;
                let mut verts = vec![start_v, next_v];
                let mut cur = next_v;
                while !corner_verts.contains(&cur) {
                    let Some(c_inc) = adj.get(&cur) else {
                        break;
                    };
                    if c_inc.len() != 2 {
                        break;
                    }
                    let next_step = c_inc.iter().find(|&&(_, ei)| !used[ei]).copied();
                    let Some((nv, nei)) = next_step else {
                        break;
                    };
                    used[nei] = true;
                    verts.push(nv);
                    cur = nv;
                    if cur == start_v {
                        break;
                    }
                }
                let is_closed = verts.len() >= 4 && verts.first() == verts.last();
                chains.push(ExtractedChain {
                    pair_key,
                    vertices: verts,
                    is_closed,
                });
            }
        }

        // Next trace any remaining pure closed loops (e.g., full 360° circular cylinder rims!).
        for (e_idx, &(a, b)) in edge_list.iter().enumerate() {
            if used[e_idx] {
                continue;
            }
            used[e_idx] = true;
            let mut verts = vec![a, b];
            let mut cur = b;
            while cur != a {
                let Some(c_inc) = adj.get(&cur) else {
                    break;
                };
                let next_step = c_inc.iter().find(|&&(_, ei)| !used[ei]).copied();
                let Some((nv, nei)) = next_step else {
                    break;
                };
                used[nei] = true;
                verts.push(nv);
                cur = nv;
            }
            let is_closed = verts.len() >= 4 && verts.first() == verts.last();
            chains.push(ExtractedChain {
                pair_key,
                vertices: verts,
                is_closed,
            });
        }
    }

    chains
}

/// Classifies a 3D boundary vertex chain into `CurveKind::Line`, `CurveKind::CircleArc`, or
/// RDP-simplified `CurveKind::OtherNurbs`.
fn classify_chain_curve(
    raw_pts: &[DVec3],
    is_closed: bool,
    adj_faces: &[FaceId],
    face_specs: &[FinalizedFaceSpec],
) -> (CurveKind, Vec<DVec3>, f64) {
    if raw_pts.len() < 2 {
        let p = raw_pts.first().copied().unwrap_or(DVec3::ZERO);
        return (
            CurveKind::Line {
                start_mm: p,
                end_mm: p,
            },
            vec![p],
            0.0,
        );
    }

    // 1. Straight line check (open chain with all interior vertices within `0.015 mm` of chord).
    if !is_closed {
        let p0 = raw_pts[0];
        let p1 = raw_pts[raw_pts.len() - 1];
        let chord = p1 - p0;
        let chord_len = chord.length();
        if chord_len > 1e-6 {
            let dir = chord / chord_len;
            let mut max_dev = 0.0_f64;
            let mut prev_t = 0.0_f64;
            let mut monotonic = true;
            for &p in &raw_pts[1..raw_pts.len() - 1] {
                let rel = p - p0;
                let t = rel.dot(dir);
                if t < prev_t - 0.02 || t > chord_len + 0.02 {
                    monotonic = false;
                    break;
                }
                prev_t = t;
                let dev = (rel - dir * t).length();
                if dev > max_dev {
                    max_dev = dev;
                }
            }
            if monotonic && max_dev <= LINE_MAX_DEV_MM {
                return (
                    CurveKind::Line {
                        start_mm: p0,
                        end_mm: p1,
                    },
                    vec![p0, p1],
                    chord_len,
                );
            }
        }
    }

    // 2A. Analytic CircleArc check against any adjacent `SurfaceKind::Cylinder` face.
    for &fid in adj_faces {
        let Some(spec) = face_specs.get(fid.0 as usize) else {
            continue;
        };
        let SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            ..
        } = spec.surface
        else {
            continue;
        };
        if let Some((curve, len)) =
            try_fit_cylinder_rim_arc(raw_pts, is_closed, axis_origin_mm, axis_dir, radius_mm)
        {
            return (curve, raw_pts.to_vec(), len);
        }
    }

    // 2B. General planar circle/arc fit for chains on planar faces without an adjacent cylinder.
    if raw_pts.len() >= 4
        && let Some((curve, len)) =
            try_fit_planar_circle_arc(raw_pts, is_closed, adj_faces, face_specs)
    {
        return (curve, raw_pts.to_vec(), len);
    }

    // 3. Fallback: RDP-simplified 3D polyline classified as `CurveKind::OtherNurbs`.
    let simplified = simplify_rdp_3d(raw_pts, is_closed, NURBS_RDP_TOL_MM);
    let len = polyline_length_3d(&simplified);
    (CurveKind::OtherNurbs, simplified, len)
}

/// Verifies whether `raw_pts` forms a planar circular rim perpendicular to a known cylinder axis.
fn try_fit_cylinder_rim_arc(
    raw_pts: &[DVec3],
    is_closed: bool,
    axis_origin_mm: DVec3,
    axis_dir: DVec3,
    radius_mm: f64,
) -> Option<(CurveKind, f64)> {
    let u = axis_dir.normalize_or_zero();
    if u.length_squared() < 0.5 || radius_mm < 0.2 {
        return None;
    }
    let sample_slice = if is_closed && raw_pts.len() >= 2 {
        &raw_pts[..raw_pts.len() - 1]
    } else {
        raw_pts
    };
    if sample_slice.len() < 3 {
        return None;
    }

    let z_mean = sample_slice.iter().map(|p| p.dot(u)).sum::<f64>() / (sample_slice.len() as f64);
    let radial_tol = (0.02 * radius_mm).clamp(0.05, 0.20);
    for &p in sample_slice {
        if (p.dot(u) - z_mean).abs() > 0.04 {
            return None;
        }
        let rel = p - axis_origin_mm;
        let r = (rel - u * rel.dot(u)).length();
        if (r - radius_mm).abs() > radial_tol {
            return None;
        }
    }

    let center_mm = axis_origin_mm + u * (z_mean - axis_origin_mm.dot(u));
    let normal = oriented_arc_normal(raw_pts, center_mm, u);
    let start_mm = raw_pts[0];
    let end_mm = if is_closed {
        start_mm
    } else {
        raw_pts[raw_pts.len() - 1]
    };

    let arc_len = if is_closed {
        std::f64::consts::TAU * radius_mm
    } else {
        let sweep = chain_signed_sweep_rad(raw_pts, center_mm, normal).abs();
        if sweep < 5.0_f64.to_radians() {
            return None;
        }
        sweep * radius_mm
    };

    Some((
        CurveKind::CircleArc {
            center_mm,
            normal,
            radius_mm,
            start_mm,
            end_mm,
            is_full_circle: is_closed,
        },
        arc_len,
    ))
}

/// Attempts a planar 2D circle/arc fit on a boundary chain (e.g., an open circular cutout).
fn try_fit_planar_circle_arc(
    raw_pts: &[DVec3],
    is_closed: bool,
    adj_faces: &[FaceId],
    face_specs: &[FinalizedFaceSpec],
) -> Option<(CurveKind, f64)> {
    // Require a known adjacent planar face normal to define the circle plane cleanly.
    let plane_normal = adj_faces.iter().find_map(|&fid| {
        face_specs
            .get(fid.0 as usize)
            .and_then(|s| match s.surface {
                SurfaceKind::Plane { normal, .. } => Some(normal.normalize_or_zero()),
                _ => None,
            })
    })?;
    if plane_normal.length_squared() < 0.5 {
        return None;
    }

    let sample_slice = if is_closed && raw_pts.len() >= 2 {
        &raw_pts[..raw_pts.len() - 1]
    } else {
        raw_pts
    };
    if sample_slice.len() < 4 {
        return None;
    }

    let z_mean = sample_slice
        .iter()
        .map(|p| p.dot(plane_normal))
        .sum::<f64>()
        / (sample_slice.len() as f64);
    for &p in sample_slice {
        if (p.dot(plane_normal) - z_mean).abs() > 0.025 {
            return None;
        }
    }

    let (e1, e2) = orthonormal_basis_from_axis(plane_normal);
    let pts_2d: Vec<(f64, f64)> = sample_slice
        .iter()
        .map(|p| (p.dot(e1), p.dot(e2)))
        .collect();
    let fit = fit_circle_2d(&pts_2d)?;
    if !(0.25..=5_000.0).contains(&fit.radius) {
        return None;
    }
    let max_tol = (0.01 * fit.radius).clamp(0.02, 0.06);
    if fit.max_err > max_tol {
        return None;
    }

    let center_mm = e1 * fit.cx + e2 * fit.cy + plane_normal * z_mean;
    let normal = oriented_arc_normal(raw_pts, center_mm, plane_normal);
    let sweep = chain_signed_sweep_rad(raw_pts, center_mm, normal).abs();
    if !is_closed && sweep < 20.0_f64.to_radians() {
        return None;
    }

    let start_mm = raw_pts[0];
    let end_mm = if is_closed {
        start_mm
    } else {
        raw_pts[raw_pts.len() - 1]
    };
    let arc_len = if is_closed {
        std::f64::consts::TAU * fit.radius
    } else {
        sweep * fit.radius
    };

    Some((
        CurveKind::CircleArc {
            center_mm,
            normal,
            radius_mm: fit.radius,
            start_mm,
            end_mm,
            is_full_circle: is_closed,
        },
        arc_len,
    ))
}

/// Aligns `±axis` with the right-handed traversal sense of `raw_pts` around `center_mm`.
fn oriented_arc_normal(raw_pts: &[DVec3], center_mm: DVec3, axis: DVec3) -> DVec3 {
    let mut vote = 0.0_f64;
    for w in raw_pts.windows(2) {
        let r0 = w[0] - center_mm;
        let step = w[1] - w[0];
        vote += r0.cross(step).dot(axis);
    }
    if vote < 0.0 { -axis } else { axis }
}

/// Sums signed incremental turning angles along `raw_pts` around `(center_mm, normal)`.
fn chain_signed_sweep_rad(raw_pts: &[DVec3], center_mm: DVec3, normal: DVec3) -> f64 {
    let mut total = 0.0_f64;
    for w in raw_pts.windows(2) {
        let a = w[0] - center_mm;
        let b = w[1] - center_mm;
        let a_p = a - normal * a.dot(normal);
        let b_p = b - normal * b.dot(normal);
        let sin_v = a_p.cross(b_p).dot(normal);
        let cos_v = a_p.dot(b_p);
        total += sin_v.atan2(cos_v);
    }
    total
}

/// Stitches directed `OrientedEdgeUse`s of a single face into head-to-tail closed cycles.
fn stitch_face_edge_cycles(
    mesh: &TriangleMeshBody,
    uses: &[OrientedEdgeUse],
    edge_end_verts: &[(u32, u32, bool)],
    edge_polylines: &[EdgePolyline],
    surface: SurfaceKind,
) -> Vec<Vec<OrientedEdgeUse>> {
    let mut cycles: Vec<Vec<OrientedEdgeUse>> = Vec::new();
    let mut open_uses: Vec<OrientedEdgeUse> = Vec::new();

    for &u in uses {
        let (_, _, is_closed) = edge_end_verts[u.edge_id.0 as usize];
        if is_closed {
            cycles.push(vec![u]);
        } else {
            open_uses.push(u);
        }
    }

    if open_uses.is_empty() {
        return cycles;
    }

    let endpoints_of = |u: OrientedEdgeUse| -> (u32, u32) {
        let (vs, ve, _) = edge_end_verts[u.edge_id.0 as usize];
        if u.forward { (vs, ve) } else { (ve, vs) }
    };

    let mut outgoing: HashMap<u32, Vec<usize>> = HashMap::new();
    for (idx, &u) in open_uses.iter().enumerate() {
        let (vs, _) = endpoints_of(u);
        outgoing.entry(vs).or_default().push(idx);
    }

    let face_normal_opt = match surface {
        SurfaceKind::Plane { normal, .. } => Some(normal.normalize_or_zero()),
        _ => None,
    };

    let mut used = vec![false; open_uses.len()];
    for seed_idx in 0..open_uses.len() {
        if used[seed_idx] {
            continue;
        }
        used[seed_idx] = true;
        let seed_use = open_uses[seed_idx];
        let (start_v, mut cur_v) = endpoints_of(seed_use);
        let mut cycle = vec![seed_use];
        let mut prev_use = seed_use;

        let mut guard = 0usize;
        while cur_v != start_v && guard <= open_uses.len() {
            guard += 1;
            let Some(cands) = outgoing.get(&cur_v) else {
                break;
            };
            let next_idx_opt = pick_next_outgoing_edge(
                mesh,
                prev_use,
                cands,
                &open_uses,
                &used,
                edge_polylines,
                face_normal_opt,
            );
            let Some(next_idx) = next_idx_opt else {
                break;
            };
            used[next_idx] = true;
            let next_use = open_uses[next_idx];
            let (_, next_end) = endpoints_of(next_use);
            cycle.push(next_use);
            prev_use = next_use;
            cur_v = next_end;
        }
        cycles.push(cycle);
    }

    cycles
}

/// Resolves the next outgoing edge at `cur_v`, breaking rare pinch-vertex ties cleanly via
/// right-most / tightest interior turn around the face normal.
fn pick_next_outgoing_edge(
    _mesh: &TriangleMeshBody,
    prev_use: OrientedEdgeUse,
    cands: &[usize],
    open_uses: &[OrientedEdgeUse],
    used: &[bool],
    edge_polylines: &[EdgePolyline],
    face_normal: Option<DVec3>,
) -> Option<usize> {
    let available: Vec<usize> = cands.iter().copied().filter(|&i| !used[i]).collect();
    if available.len() <= 1 {
        return available.first().copied();
    }
    let Some(n) = face_normal else {
        return available.first().copied();
    };
    let in_tan = edge_end_tangent(prev_use, edge_polylines);
    if in_tan.length_squared() < 0.25 {
        return available.first().copied();
    }

    // For CCW outer / CW inner planar loops, taking the most-left turn keeps disjoint pinch loops
    // separate without self-crossing.
    let mut best_idx = available[0];
    let mut best_turn = f64::NEG_INFINITY;
    for &ci in &available {
        let out_tan = edge_start_tangent(open_uses[ci], edge_polylines);
        let sin_a = in_tan.cross(out_tan).dot(n);
        let cos_a = in_tan.dot(out_tan);
        let turn = sin_a.atan2(cos_a);
        if turn > best_turn {
            best_turn = turn;
            best_idx = ci;
        }
    }
    Some(best_idx)
}

fn edge_start_tangent(u: OrientedEdgeUse, polylines: &[EdgePolyline]) -> DVec3 {
    let Some(ep) = polylines.get(u.edge_id.0 as usize) else {
        return DVec3::ZERO;
    };
    if ep.points_mm.len() < 2 {
        return DVec3::ZERO;
    }
    if u.forward {
        (ep.points_mm[1] - ep.points_mm[0]).normalize_or_zero()
    } else {
        let last = ep.points_mm.len() - 1;
        (ep.points_mm[last - 1] - ep.points_mm[last]).normalize_or_zero()
    }
}

fn edge_end_tangent(u: OrientedEdgeUse, polylines: &[EdgePolyline]) -> DVec3 {
    let Some(ep) = polylines.get(u.edge_id.0 as usize) else {
        return DVec3::ZERO;
    };
    if ep.points_mm.len() < 2 {
        return DVec3::ZERO;
    }
    if u.forward {
        let last = ep.points_mm.len() - 1;
        (ep.points_mm[last] - ep.points_mm[last - 1]).normalize_or_zero()
    } else {
        (ep.points_mm[0] - ep.points_mm[1]).normalize_or_zero()
    }
}

/// Identifies which stitched cycle is the face's outer boundary loop.
fn select_outer_cycle_index(
    cycles: &[Vec<OrientedEdgeUse>],
    edge_polylines: &[EdgePolyline],
    edges: &[BRepEdge],
    surface: SurfaceKind,
) -> Option<usize> {
    if cycles.is_empty() {
        return None;
    }
    if cycles.len() == 1 {
        return Some(0);
    }

    // For planar faces, project each cycle to the face's 2D plane: the outer boundary has the
    // largest positive signed area (falling back to largest `|area|` if orientation is inverted).
    if let SurfaceKind::Plane { normal, .. } = surface {
        let n = normal.normalize_or_zero();
        let (e1, e2) = orthonormal_basis_from_axis(n);
        let mut best_pos: Option<(usize, f64)> = None;
        let mut best_abs: Option<(usize, f64)> = None;

        for (c_idx, cycle) in cycles.iter().enumerate() {
            let mut pts2 = Vec::new();
            for u in cycle {
                if let Some(ep) = edge_polylines.get(u.edge_id.0 as usize) {
                    if u.forward {
                        for &p in ep
                            .points_mm
                            .iter()
                            .take(ep.points_mm.len().saturating_sub(1))
                        {
                            pts2.push((p.dot(e1), p.dot(e2)));
                        }
                    } else {
                        for &p in ep
                            .points_mm
                            .iter()
                            .rev()
                            .take(ep.points_mm.len().saturating_sub(1))
                        {
                            pts2.push((p.dot(e1), p.dot(e2)));
                        }
                    }
                }
            }
            let signed_a = polygon_signed_area_2d(&pts2);
            if signed_a > 0.0 && best_pos.is_none_or(|(_, ba)| signed_a > ba) {
                best_pos = Some((c_idx, signed_a));
            }
            let abs_a = signed_a.abs();
            if best_abs.is_none_or(|(_, ba)| abs_a > ba) {
                best_abs = Some((c_idx, abs_a));
            }
        }
        return best_pos.or(best_abs).map(|(idx, _)| idx);
    }

    // For cylinders & freeform faces, select the loop with the largest AABB diagonal.
    let mut best_idx = 0usize;
    let mut best_diag = -1.0_f64;
    for (c_idx, cycle) in cycles.iter().enumerate() {
        let mut aabb = Aabb3::EMPTY;
        for u in cycle {
            if let Some(edge) = edges.get(u.edge_id.0 as usize) {
                aabb = aabb.union(&edge.aabb_mm);
            }
        }
        let diag = aabb.diagonal();
        if diag > best_diag {
            best_diag = diag;
            best_idx = c_idx;
        }
    }
    Some(best_idx)
}

fn polygon_signed_area_2d(pts: &[(f64, f64)]) -> f64 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    let n = pts.len();
    for i in 0..n {
        let (x0, y0) = pts[i];
        let (x1, y1) = pts[(i + 1) % n];
        sum += x0 * y1 - x1 * y0;
    }
    0.5 * sum
}

fn polyline_length_3d(pts: &[DVec3]) -> f64 {
    pts.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// 3D Ramer-Douglas-Peucker simplification preserving start & end vertices cleanly.
fn simplify_rdp_3d(pts: &[DVec3], is_closed: bool, tol_mm: f64) -> Vec<DVec3> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    if is_closed && pts.len() >= 4 {
        let mid = pts.len() / 2;
        let mut first_half = simplify_rdp_open(&pts[..=mid], tol_mm);
        let second_half = simplify_rdp_open(&pts[mid..], tol_mm);
        first_half.pop();
        first_half.extend(second_half);
        return first_half;
    }
    simplify_rdp_open(pts, tol_mm)
}

fn simplify_rdp_open(pts: &[DVec3], tol_mm: f64) -> Vec<DVec3> {
    if pts.len() <= 2 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;

    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((lo, hi)) = stack.pop() {
        if hi <= lo + 1 {
            continue;
        }
        let a = pts[lo];
        let b = pts[hi];
        let ab = b - a;
        let ab_len_sq = ab.length_squared();

        let mut max_dist = -1.0_f64;
        let mut split_idx = lo;
        for (i, &p) in pts.iter().enumerate().take(hi).skip(lo + 1) {
            let d = if ab_len_sq <= 1e-18 {
                p.distance(a)
            } else {
                let t = ((p - a).dot(ab) / ab_len_sq).clamp(0.0, 1.0);
                p.distance(a + ab * t)
            };
            if d > max_dist {
                max_dist = d;
                split_idx = i;
            }
        }
        if max_dist > tol_mm {
            keep[split_idx] = true;
            stack.push((lo, split_idx));
            stack.push((split_idx, hi));
        }
    }

    pts.iter()
        .enumerate()
        .filter_map(|(i, &p)| keep[i].then_some(p))
        .collect()
}

/// Builds a `GeometricSignature` for a segmented face matching canonical B-Rep conventions.
fn build_face_signature(
    surface: &SurfaceKind,
    centroid_mm: DVec3,
    area_mm2: f64,
    aabb_mm: Aabb3,
) -> GeometricSignature {
    match *surface {
        SurfaceKind::Plane { normal, .. } => GeometricSignature {
            kind: EntitySignatureKind::PlanarFace,
            normal_or_axis: normal,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
        } => {
            let u = axis_dir.normalize_or_zero();
            let axis_mid_mm = axis_origin_mm + u * (centroid_mm - axis_origin_mm).dot(u);
            GeometricSignature {
                kind: if is_internal {
                    EntitySignatureKind::InternalCylinderFace
                } else {
                    EntitySignatureKind::ExternalCylinderFace
                },
                normal_or_axis: axis_dir,
                centroid_mm: axis_mid_mm,
                characteristic_measure: radius_mm,
                aabb_mm,
            }
        }
        SurfaceKind::Cone { axis_dir, .. } => GeometricSignature {
            kind: EntitySignatureKind::ConicalFace,
            normal_or_axis: axis_dir,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
        SurfaceKind::Torus {
            axis_dir,
            minor_radius_mm,
            ..
        } => GeometricSignature {
            kind: EntitySignatureKind::OtherFace,
            normal_or_axis: axis_dir,
            centroid_mm,
            characteristic_measure: minor_radius_mm,
            aabb_mm,
        },
        SurfaceKind::OtherNurbs => GeometricSignature {
            kind: EntitySignatureKind::OtherFace,
            normal_or_axis: DVec3::Z,
            centroid_mm,
            characteristic_measure: area_mm2,
            aabb_mm,
        },
    }
}

/// Builds a `GeometricSignature` for a segmented edge matching canonical B-Rep conventions.
fn build_edge_signature(
    curve: &CurveKind,
    poly_pts: &[DVec3],
    length_mm: f64,
    aabb_mm: Aabb3,
) -> GeometricSignature {
    let centroid_mm = if poly_pts.is_empty() {
        aabb_mm.center()
    } else {
        poly_pts.iter().copied().sum::<DVec3>() / (poly_pts.len() as f64)
    };
    match *curve {
        CurveKind::Line { start_mm, end_mm } => {
            let dir = (end_mm - start_mm).try_normalize().unwrap_or(DVec3::X);
            GeometricSignature {
                kind: EntitySignatureKind::LineEdge,
                normal_or_axis: dir,
                centroid_mm,
                characteristic_measure: length_mm,
                aabb_mm,
            }
        }
        CurveKind::CircleArc {
            normal, radius_mm, ..
        } => GeometricSignature {
            kind: EntitySignatureKind::CircleEdge,
            normal_or_axis: normal,
            centroid_mm,
            characteristic_measure: radius_mm,
            aabb_mm,
        },
        CurveKind::EllipseArc | CurveKind::OtherNurbs => GeometricSignature {
            kind: EntitySignatureKind::OtherEdge,
            normal_or_axis: DVec3::Z,
            centroid_mm,
            characteristic_measure: length_mm,
            aabb_mm,
        },
    }
}

/// Builds a per-face `RenderMesh` with crisp analytic normals on planar/cylindrical faces and
/// crease-angle smooth normals on freeform faces.
fn build_segmented_render_mesh(
    mesh: &TriangleMeshBody,
    face_specs: &[FinalizedFaceSpec],
    tri_face: &[FaceId],
    edge_polylines: Vec<EdgePolyline>,
) -> RenderMesh {
    let tri_count = mesh.triangles.len();
    let cos_crease = 35.0_f64.to_radians().cos();

    // Only build per-vertex incidence lists if at least one `OtherNurbs` face exists.
    let has_freeform = face_specs
        .iter()
        .any(|s| matches!(s.surface, SurfaceKind::OtherNurbs));
    let mut vert_tris: Vec<Vec<usize>> = if has_freeform {
        let mut vt = vec![Vec::new(); mesh.vertices_mm.len()];
        for (ti, tri) in mesh.triangles.iter().enumerate() {
            if matches!(
                face_specs.get(tri_face[ti].0 as usize).map(|s| s.surface),
                Some(SurfaceKind::OtherNurbs)
            ) {
                for &vi in &tri.indices {
                    if let Some(list) = vt.get_mut(vi as usize) {
                        list.push(ti);
                    }
                }
            }
        }
        vt
    } else {
        Vec::new()
    };

    let mut vertices = Vec::with_capacity(tri_count * 3);
    let mut indices = Vec::with_capacity(tri_count * 3);
    let mut pick_triangles = Vec::with_capacity(tri_count);

    for (ti, tri) in mesh.triangles.iter().enumerate() {
        let fid = tri_face[ti];
        let surface = face_specs
            .get(fid.0 as usize)
            .map_or(SurfaceKind::OtherNurbs, |s| s.surface);
        let [i0, i1, i2] = tri.indices;
        let v0 = mesh.vertices_mm[i0 as usize];
        let v1 = mesh.vertices_mm[i1 as usize];
        let v2 = mesh.vertices_mm[i2 as usize];

        let base = vertices.len() as u32;
        for &vi in &[i0, i1, i2] {
            let pos = mesh.vertices_mm[vi as usize];
            let norm = match surface {
                SurfaceKind::Plane { normal, .. } => normal,
                SurfaceKind::Cylinder {
                    axis_origin_mm,
                    axis_dir,
                    is_internal,
                    ..
                } => {
                    let rel = pos - axis_origin_mm;
                    let radial = (rel - axis_dir * rel.dot(axis_dir)).normalize_or_zero();
                    if radial.length_squared() > 0.5 {
                        if is_internal { -radial } else { radial }
                    } else {
                        tri.normal
                    }
                }
                _ => {
                    let mut acc_n = DVec3::ZERO;
                    if let Some(inc) = vert_tris.get(vi as usize) {
                        for &other_ti in inc {
                            if tri_face[other_ti] != fid {
                                continue;
                            }
                            let other_n = mesh.triangles[other_ti].normal;
                            if tri.normal.dot(other_n) >= cos_crease {
                                acc_n += other_n;
                            }
                        }
                    }
                    if acc_n.length_squared() > 1e-12 {
                        acc_n.normalize()
                    } else {
                        tri.normal
                    }
                }
            };
            vertices.push(RenderVertex {
                position_mm: [pos.x as f32, pos.y as f32, pos.z as f32],
                normal: [norm.x as f32, norm.y as f32, norm.z as f32],
                face_id: fid.0,
            });
        }
        indices.push(base);
        indices.push(base + 1);
        indices.push(base + 2);

        pick_triangles.push(FaceTriangle {
            face_id: fid,
            v0_mm: v0,
            v1_mm: v1,
            v2_mm: v2,
        });
    }

    // Drop scratch incidence memory explicitly
    vert_tris.clear();

    RenderMesh {
        vertices,
        indices,
        pick_triangles,
        edge_polylines,
    }
}
