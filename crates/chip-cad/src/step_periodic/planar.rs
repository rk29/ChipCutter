//! Fast `O(N log N)` Morton-indexed Mapbox `earcut` v3 planar face tessellator.
//!
//! Replaces `monstertruck-meshing`'s `spade` CDT triangulation on STEP `PLANE` faces,
//! preventing catastrophic `legalize_edge` / `incircleadapt` stalls on perforated planar
//! faces with hundreds of regular-lattice cutout holes while preserving bit-exact shared
//! 3D boundary vertices from `meshed_edges` and exact outward-normal parity.

use monstertruck_io::step::load::step_geometry::{InnerSpace, MetricSpace, Plane, Point3, Vector3};
use monstertruck_meshing::prelude::{
    Faces, PolygonMesh, PolylineCurve, StandardAttributes, StandardVertex, Vector2,
};
use monstertruck_topology::compress::{CompressedEdge, CompressedEdgeIndex};

/// Coincident vertex weld tolerance in STEP file units along extracted wire rings.
const RING_COINCIDENCE_TOL: f64 = 1e-9;
/// Squared 2D coincidence tolerance in plane UV coordinates.
const RING_COINCIDENCE_TOL_SQ: f64 = RING_COINCIDENCE_TOL * RING_COINCIDENCE_TOL;
/// Minimum absolute 2D signed area for a non-degenerate planar ring.
const MIN_RING_AREA: f64 = 1e-12;
/// Minimum polygon vertex count above which Morton Z-order spatial indexing is enabled.
const MORTON_HASH_THRESHOLD: usize = 80;
/// Maximum recursion depth for `split_earcut` so degenerate input can never overflow the stack.
const MAX_SPLIT_DEPTH: usize = 64;

/// A cleaned, closed 2D/3D boundary ring projected onto a plane's orthonormal basis.
struct PlanarRing {
    pts_3d: Vec<Point3>,
    pts_2d: Vec<(f64, f64)>,
    signed_area: f64,
    bbox: (f64, f64, f64, f64),
}

/// Safe index-arena node for Mapbox `earcut` v3 doubly-linked polygon + Morton Z-order lists.
#[derive(Clone, Copy)]
struct EarNode {
    pt_idx: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
    z: u32,
    prev_z: Option<usize>,
    next_z: Option<usize>,
    steiner: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PointInRingStatus {
    Inside,
    Outside,
    OnBoundary,
}

/// Tessellates a STEP `PLANE` face directly from its pre-meshed 3D shell boundary polylines
/// using an `O(N log N)` Morton-indexed `earcut` v3 triangulator.
///
/// The returned [`PolygonMesh`] is always wound **CCW when viewed from `+plane.normal()`**
/// (with vertex normals equal to `+plane.normal()`) and uses the exact shared 3D `Point3`
/// coordinates from `meshed_edges` so adjacent shell faces stitch watertightly. When a
/// STEP `ADVANCED_FACE` has `orientation == false`, the caller (`monstertruck_kernel.rs`)
/// invokes `PolygonMesh::invert()` to flip both triangle winding and normals to `-n`.
///
/// Returns `None` if the plane basis is degenerate, any referenced edge is invalid, or no
/// valid triangles can be produced.
pub(super) fn try_tessellate_planar_face(
    plane: &Plane,
    boundaries: &[Vec<CompressedEdgeIndex>],
    meshed_edges: &[CompressedEdge<PolylineCurve<Point3>>],
) -> Option<PolygonMesh> {
    if boundaries.is_empty() {
        return None;
    }

    let (origin, u_axis, v_axis, normal) = plane_orthonormal_basis(plane)?;

    let mut rings: Vec<PlanarRing> = Vec::with_capacity(boundaries.len());
    for wire in boundaries {
        if wire.is_empty() {
            continue;
        }
        let ring = extract_planar_ring(wire, meshed_edges, origin, u_axis, v_axis)?;
        if let Some(valid) = ring {
            rings.push(valid);
        }
    }

    if rings.is_empty() {
        return None;
    }

    let total_verts: usize = rings.iter().map(|r| r.pts_3d.len()).sum();
    let mut positions: Vec<Point3> = Vec::with_capacity(total_verts);
    let mut uv_coords: Vec<Vector2> = Vec::with_capacity(total_verts);
    let mut tri_indices: Vec<[usize; 3]> = Vec::with_capacity(total_verts);

    if rings.len() == 1 {
        let mut outer = rings.swap_remove(0);
        if outer.signed_area < 0.0 {
            outer.pts_3d.reverse();
            outer.pts_2d.reverse();
            outer.signed_area = -outer.signed_area;
        }
        let base = positions.len();
        push_ring_vertices(&outer, &mut positions, &mut uv_coords);
        triangulate_single_outer_no_holes(&outer.pts_2d, base, &mut tri_indices);
    } else {
        // Sort largest |area| first so any enclosing ring strictly precedes its children.
        rings.sort_by(|a, b| b.signed_area.abs().total_cmp(&a.signed_area.abs()));

        let ring_count = rings.len();
        let mut parent: Vec<Option<usize>> = vec![None; ring_count];
        let mut depth: Vec<usize> = vec![0; ring_count];

        for j in 1..ring_count {
            // Walk backward from j-1 down to 0 so the first enclosing ring found is the smallest.
            let mut found_parent = None;
            for i in (0..j).rev() {
                if bbox_contains(rings[i].bbox, rings[j].bbox)
                    && ring_contains_ring(&rings[i].pts_2d, &rings[j].pts_2d)
                {
                    found_parent = Some(i);
                    break;
                }
            }
            if let Some(p) = found_parent {
                parent[j] = Some(p);
                depth[j] = depth[p] + 1;
            }
        }

        // Group each odd-depth hole ring under its direct even-depth parent outer ring.
        let mut holes_by_outer: Vec<Vec<usize>> = vec![Vec::new(); ring_count];
        for j in 0..ring_count {
            if !depth[j].is_multiple_of(2)
                && let Some(p) = parent[j]
            {
                holes_by_outer[p].push(j);
            }
        }

        // Orient every even-depth outer ring CCW and every odd-depth hole ring CW.
        for (idx, ring) in rings.iter_mut().enumerate() {
            let want_ccw = depth[idx].is_multiple_of(2);
            if (want_ccw && ring.signed_area < 0.0) || (!want_ccw && ring.signed_area > 0.0) {
                ring.pts_3d.reverse();
                ring.pts_2d.reverse();
                ring.signed_area = -ring.signed_area;
            }
        }

        for outer_idx in 0..ring_count {
            if !depth[outer_idx].is_multiple_of(2) {
                continue;
            }
            let outer_base = positions.len();
            push_ring_vertices(&rings[outer_idx], &mut positions, &mut uv_coords);

            let hole_indices = &holes_by_outer[outer_idx];
            if hole_indices.is_empty() {
                triangulate_single_outer_no_holes(
                    &rings[outer_idx].pts_2d,
                    outer_base,
                    &mut tri_indices,
                );
            } else {
                let mut hole_slices: Vec<(&[(f64, f64)], usize)> =
                    Vec::with_capacity(hole_indices.len());
                for &h_idx in hole_indices {
                    let h_base = positions.len();
                    push_ring_vertices(&rings[h_idx], &mut positions, &mut uv_coords);
                    hole_slices.push((&rings[h_idx].pts_2d, h_base));
                }
                earcut_polygon_with_holes(
                    &rings[outer_idx].pts_2d,
                    outer_base,
                    &hole_slices,
                    &mut tri_indices,
                );
            }
        }
    }

    if tri_indices.is_empty() || positions.is_empty() {
        return None;
    }

    let normals = vec![normal; positions.len()];
    let tri_faces: Vec<[StandardVertex; 3]> = tri_indices
        .into_iter()
        .map(|[a, b, c]| {
            [
                StandardVertex {
                    pos: a,
                    uv: Some(a),
                    nor: Some(a),
                },
                StandardVertex {
                    pos: b,
                    uv: Some(b),
                    nor: Some(b),
                },
                StandardVertex {
                    pos: c,
                    uv: Some(c),
                    nor: Some(c),
                },
            ]
        })
        .collect();

    PolygonMesh::try_new(
        StandardAttributes {
            positions,
            uv_coords,
            normals,
        },
        Faces::from_tri_and_quad_faces(tri_faces, Vec::new()),
    )
    .ok()
}

/// Computes a right-handed orthonormal basis `(origin, u_axis, v_axis, n)` with
/// `u_axis × v_axis = n` aligned with `+plane.normal()`.
fn plane_orthonormal_basis(plane: &Plane) -> Option<(Point3, Vector3, Vector3, Vector3)> {
    let origin = plane.origin();
    if !point_is_finite(origin) {
        return None;
    }
    let raw_u = plane.axis_u();
    let raw_v = plane.axis_v();
    let raw_n = raw_u.cross(raw_v);
    let n_len_sq = raw_n.dot(raw_n);
    if !n_len_sq.is_finite() || n_len_sq <= 1e-24 {
        return None;
    }
    let normal = raw_n / n_len_sq.sqrt();
    if !vec_is_finite(normal) {
        return None;
    }

    let u_proj = raw_u - normal * raw_u.dot(normal);
    let u_len_sq = u_proj.dot(u_proj);
    let u_axis = if u_len_sq.is_finite() && u_len_sq > 1e-24 {
        u_proj / u_len_sq.sqrt()
    } else {
        let ref_vec = if normal.x.abs() < 0.9 {
            Vector3::new(1.0, 0.0, 0.0)
        } else {
            Vector3::new(0.0, 1.0, 0.0)
        };
        let u_fb = normal.cross(ref_vec);
        let fb_len_sq = u_fb.dot(u_fb);
        if !fb_len_sq.is_finite() || fb_len_sq <= 1e-24 {
            return None;
        }
        u_fb / fb_len_sq.sqrt()
    };

    let v_raw = normal.cross(u_axis);
    let v_len_sq = v_raw.dot(v_raw);
    if !v_len_sq.is_finite() || v_len_sq <= 1e-24 {
        return None;
    }
    let v_axis = v_raw / v_len_sq.sqrt();
    if !vec_is_finite(u_axis) || !vec_is_finite(v_axis) {
        return None;
    }

    Some((origin, u_axis, v_axis, normal))
}

/// Stitches a wire's oriented edge polylines into a closed 3D/2D ring.
///
/// Returns:
/// - `None` if an edge index is out of bounds, empty, or contains non-finite coordinates
///   (signaling an invalid face wire).
/// - `Some(None)` if the wire is valid but geometrically degenerate (`< 3` vertices or
///   `|signed_area| <= MIN_RING_AREA`), allowing degenerate sliver wires to be ignored.
/// - `Some(Some(ring))` for a valid non-degenerate ring.
fn extract_planar_ring(
    wire: &[CompressedEdgeIndex],
    meshed_edges: &[CompressedEdge<PolylineCurve<Point3>>],
    origin: Point3,
    u_axis: Vector3,
    v_axis: Vector3,
) -> Option<Option<PlanarRing>> {
    let mut pts_3d: Vec<Point3> = Vec::new();
    let mut pts_2d: Vec<(f64, f64)> = Vec::new();

    for edge_use in wire {
        let edge = meshed_edges.get(edge_use.index)?;
        let seg = &edge.curve.0;
        if seg.len() < 2 {
            return None;
        }
        let mut push_point = |pt: Point3| -> Option<()> {
            if !point_is_finite(pt) {
                return None;
            }
            let rel = pt - origin;
            let u = rel.dot(u_axis);
            let v = rel.dot(v_axis);
            if !u.is_finite() || !v.is_finite() {
                return None;
            }
            let is_dup = pts_3d
                .last()
                .zip(pts_2d.last())
                .is_some_and(|(&prev3, &(pu, pv))| {
                    let du = u - pu;
                    let dv = v - pv;
                    prev3.distance(pt) <= RING_COINCIDENCE_TOL
                        || (du * du + dv * dv) <= RING_COINCIDENCE_TOL_SQ
                });
            if !is_dup {
                pts_3d.push(pt);
                pts_2d.push((u, v));
            }
            Some(())
        };

        if edge_use.orientation {
            for &pt in seg {
                push_point(pt)?;
            }
        } else {
            for &pt in seg.iter().rev() {
                push_point(pt)?;
            }
        }
    }

    // Drop closing duplicate(s) coinciding with vertex 0.
    while pts_3d.len() > 1 {
        let is_close = pts_3d
            .last()
            .zip(pts_2d.last())
            .is_some_and(|(&last3, &(lu, lv))| {
                let du = lu - pts_2d[0].0;
                let dv = lv - pts_2d[0].1;
                last3.distance(pts_3d[0]) <= RING_COINCIDENCE_TOL
                    || (du * du + dv * dv) <= RING_COINCIDENCE_TOL_SQ
            });
        if is_close {
            pts_3d.pop();
            pts_2d.pop();
        } else {
            break;
        }
    }

    if pts_2d.len() < 3 {
        return Some(None);
    }

    let signed_area = signed_area_ccw(&pts_2d);
    if !signed_area.is_finite() || signed_area.abs() <= MIN_RING_AREA {
        return Some(None);
    }

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(x, y) in &pts_2d {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    Some(Some(PlanarRing {
        pts_3d,
        pts_2d,
        signed_area,
        bbox: (min_x, min_y, max_x, max_y),
    }))
}

fn push_ring_vertices(
    ring: &PlanarRing,
    positions: &mut Vec<Point3>,
    uv_coords: &mut Vec<Vector2>,
) {
    positions.extend_from_slice(&ring.pts_3d);
    uv_coords.extend(ring.pts_2d.iter().map(|&(u, v)| Vector2::new(u, v)));
}

/// Fast path for a single hole-free CCW ring (handles triangles and convex/concave quads in `O(1)`).
fn triangulate_single_outer_no_holes(
    pts: &[(f64, f64)],
    base_idx: usize,
    triangles: &mut Vec<[usize; 3]>,
) {
    match pts.len() {
        0..=2 => {}
        3 => {
            if cross_2d(pts[0], pts[1], pts[2]) > 0.0 {
                triangles.push([base_idx, base_idx + 1, base_idx + 2]);
            }
        }
        4 => {
            // For any simple quad (convex or concave), at least one diagonal splits it into
            // two strictly positive-area CCW triangles.
            if cross_2d(pts[0], pts[1], pts[2]) > 0.0 && cross_2d(pts[0], pts[2], pts[3]) > 0.0 {
                triangles.push([base_idx, base_idx + 1, base_idx + 2]);
                triangles.push([base_idx, base_idx + 2, base_idx + 3]);
            } else if cross_2d(pts[1], pts[2], pts[3]) > 0.0
                && cross_2d(pts[1], pts[3], pts[0]) > 0.0
            {
                triangles.push([base_idx + 1, base_idx + 2, base_idx + 3]);
                triangles.push([base_idx + 1, base_idx + 3, base_idx]);
            } else {
                earcut_polygon_with_holes(pts, base_idx, &[], triangles);
            }
        }
        _ => {
            earcut_polygon_with_holes(pts, base_idx, &[], triangles);
        }
    }
}

/// Triangulates a single CCW outer ring with zero or more CW hole rings using the
/// Mapbox `earcut` v3 algorithm with Morton Z-order spatial indexing.
fn earcut_polygon_with_holes(
    outer: &[(f64, f64)],
    outer_base: usize,
    holes: &[(&[(f64, f64)], usize)],
    triangles: &mut Vec<[usize; 3]>,
) {
    let total_verts: usize = outer.len() + holes.iter().map(|(h, _)| h.len()).sum::<usize>();
    if total_verts < 3 {
        return;
    }

    // Reserve extra capacity for hole bridge duplicates and occasional `split_earcut` cuts.
    let mut arena: Vec<EarNode> = Vec::with_capacity(total_verts + holes.len() * 2 + 16);
    let Some(mut outer_node) = build_ring_list(&mut arena, outer, outer_base, true) else {
        return;
    };

    if arena[outer_node].next == arena[outer_node].prev {
        return;
    }

    // Bridge all holes into the outer ring in deterministic `(x, y, slope)` order.
    if !holes.is_empty() {
        outer_node = match eliminate_holes(&mut arena, outer_node, holes) {
            Some(node) => node,
            None => return,
        };
    }

    let mut min_x = 0.0_f64;
    let mut min_y = 0.0_f64;
    let mut inv_size = 0.0_f64;

    if total_verts > MORTON_HASH_THRESHOLD {
        min_x = f64::INFINITY;
        min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;
        for &(x, y) in outer {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let size = (max_x - min_x).max(max_y - min_y);
        if size > 0.0 && size.is_finite() {
            inv_size = 32767.0 / size;
            index_curve(&mut arena, outer_node, min_x, min_y, inv_size);
        }
    }

    let ring_nodes = arena.len();
    let mut budget = ring_nodes
        .saturating_mul(ring_nodes.min(256))
        .saturating_add(4096);
    earcut_linked(
        &mut arena,
        outer_node,
        triangles,
        min_x,
        min_y,
        inv_size,
        0,
        0,
        &mut budget,
    );
}

/// Inserts a polygon ring into `arena` as a circular doubly-linked list, enforcing
/// CCW orientation when `want_ccw == true` and CW when `want_ccw == false`.
fn build_ring_list(
    arena: &mut Vec<EarNode>,
    pts: &[(f64, f64)],
    base_idx: usize,
    want_ccw: bool,
) -> Option<usize> {
    if pts.len() < 3 {
        return None;
    }
    let area = signed_area_ccw(pts);
    let forward = want_ccw == (area > 0.0);

    let mut last: Option<usize> = None;
    if forward {
        for (i, &(x, y)) in pts.iter().enumerate() {
            last = Some(insert_node(arena, base_idx + i, x, y, last));
        }
    } else {
        for (i, &(x, y)) in pts.iter().enumerate().rev() {
            last = Some(insert_node(arena, base_idx + i, x, y, last));
        }
    }

    let mut last = last?;
    if nodes_equal(arena, last, arena[last].next) {
        let next = arena[last].next;
        if next == last {
            return None;
        }
        remove_node(arena, last);
        last = next;
    }
    Some(last)
}

#[inline]
fn insert_node(
    arena: &mut Vec<EarNode>,
    pt_idx: usize,
    x: f64,
    y: f64,
    last: Option<usize>,
) -> usize {
    let idx = arena.len();
    match last {
        None => {
            arena.push(EarNode {
                pt_idx,
                x,
                y,
                prev: idx,
                next: idx,
                z: 0,
                prev_z: None,
                next_z: None,
                steiner: false,
            });
        }
        Some(l) => {
            let ln = arena[l].next;
            arena.push(EarNode {
                pt_idx,
                x,
                y,
                prev: l,
                next: ln,
                z: 0,
                prev_z: None,
                next_z: None,
                steiner: false,
            });
            arena[ln].prev = idx;
            arena[l].next = idx;
        }
    }
    idx
}

#[inline]
fn remove_node(arena: &mut [EarNode], p: usize) {
    let prev = arena[p].prev;
    let next = arena[p].next;
    arena[prev].next = next;
    arena[next].prev = prev;

    if let Some(pz) = arena[p].prev_z {
        arena[pz].next_z = arena[p].next_z;
    }
    if let Some(nz) = arena[p].next_z {
        arena[nz].prev_z = arena[p].prev_z;
    }
    arena[p].prev_z = None;
    arena[p].next_z = None;
}

/// Links all holes into `outer_node` by sorting holes left-to-right and finding visible
/// non-crossing bridge segments (Mapbox `earcut` v3 `eliminateHoles`).
fn eliminate_holes(
    arena: &mut Vec<EarNode>,
    mut outer_node: usize,
    holes: &[(&[(f64, f64)], usize)],
) -> Option<usize> {
    let mut queue: Vec<usize> = Vec::with_capacity(holes.len());
    for &(hole_pts, hole_base) in holes {
        if let Some(mut list) = build_ring_list(arena, hole_pts, hole_base, false) {
            if arena[list].next == arena[list].prev {
                arena[list].steiner = true;
            }
            list = get_leftmost(arena, list);
            queue.push(list);
        }
    }

    queue.sort_by(|&a, &b| compare_xy_slope(arena, a, b));

    for hole in queue {
        outer_node = eliminate_hole(arena, hole, outer_node)?;
    }

    Some(outer_node)
}

fn compare_xy_slope(arena: &[EarNode], a: usize, b: usize) -> std::cmp::Ordering {
    let x_ord = arena[a].x.total_cmp(&arena[b].x);
    if x_ord != std::cmp::Ordering::Equal {
        return x_ord;
    }
    let y_ord = arena[a].y.total_cmp(&arena[b].y);
    if y_ord != std::cmp::Ordering::Equal {
        return y_ord;
    }
    let an = arena[a].next;
    let bn = arena[b].next;
    let a_slope = (arena[an].y - arena[a].y) / (arena[an].x - arena[a].x);
    let b_slope = (arena[bn].y - arena[b].y) / (arena[bn].x - arena[b].x);
    a_slope.total_cmp(&b_slope)
}

fn eliminate_hole(arena: &mut Vec<EarNode>, hole: usize, outer_node: usize) -> Option<usize> {
    let Some(bridge) = find_hole_bridge(arena, hole, outer_node) else {
        return Some(outer_node);
    };
    let bridge_reverse = split_polygon(arena, bridge, hole);

    // Filter collinear points around both sides of the cut.
    let rev_next = arena[bridge_reverse].next;
    let rev_surviving = filter_points(arena, bridge_reverse, Some(rev_next));
    if arena[arena[bridge].prev].next == bridge {
        let bridge_next = arena[bridge].next;
        filter_points(arena, bridge, Some(bridge_next)).or(rev_surviving)
    } else {
        rev_surviving
    }
}

/// David Eberly's algorithm for finding a bridge between a hole's leftmost vertex and the
/// outer polygon, enhanced with Mapbox `earcut` v3 collinear & sector tie-breaking.
fn find_hole_bridge(arena: &[EarNode], hole: usize, outer_node: usize) -> Option<usize> {
    let hx = arena[hole].x;
    let hy = arena[hole].y;
    let mut qx = f64::NEG_INFINITY;
    let mut m: Option<usize> = None;

    // 1. Find a segment intersected by a ray from `hole` pointing left (`-x`);
    //    the segment's endpoint with lesser x is the initial bridge candidate `m`,
    //    unless the hole directly touches an existing outer vertex.
    let mut p = outer_node;
    if nodes_equal(arena, hole, p) {
        return Some(p);
    }
    loop {
        let pn = arena[p].next;
        if nodes_equal(arena, hole, pn) {
            return Some(pn);
        }
        let py = arena[p].y;
        let pny = arena[pn].y;
        if hy <= py && hy >= pny && pny != py {
            let x = arena[p].x + (hy - py) * (arena[pn].x - arena[p].x) / (pny - py);
            if x <= hx && x > qx {
                qx = x;
                m = Some(if arena[p].x < arena[pn].x { p } else { pn });
                if x >= hx {
                    // Hole touches outer segment directly; pick leftmost endpoint.
                    return m;
                }
            }
        }
        p = pn;
        if p == outer_node {
            break;
        }
    }

    let mut m = m?;
    let stop = m;
    let mx = arena[m].x;
    let my = arena[m].y;
    let mut tan_min = f64::INFINITY;

    // 2. Look for reflex vertices strictly inside the triangle `(hole, (qx, hy), m)`:
    //    if found, pick the one forming the smallest angle with the horizontal ray.
    p = m;
    loop {
        let px = arena[p].x;
        let py = arena[p].y;
        if hx >= px
            && px >= mx
            && hx != px
            && point_in_triangle(
                if hy < my { hx } else { qx },
                hy,
                mx,
                my,
                if hy < my { qx } else { hx },
                hy,
                px,
                py,
            )
        {
            let tan = (hy - py).abs() / (hx - px);
            if locally_inside(arena, p, hole)
                && (tan < tan_min
                    || (tan == tan_min
                        && (px > arena[m].x
                            || (px == arena[m].x && sector_contains_sector(arena, m, p)))))
            {
                m = p;
                tan_min = tan;
            }
        }
        p = arena[p].next;
        if p == stop {
            break;
        }
    }

    Some(m)
}

/// Finds the leftmost vertex of a hole ring (tie-breaking by lowest `y`).
fn get_leftmost(arena: &[EarNode], start: usize) -> usize {
    let mut p = start;
    let mut leftmost = start;
    loop {
        if arena[p].x < arena[leftmost].x
            || (arena[p].x == arena[leftmost].x && arena[p].y < arena[leftmost].y)
        {
            leftmost = p;
        }
        p = arena[p].next;
        if p == start {
            break;
        }
    }
    leftmost
}

/// Builds the doubly-linked Morton Z-order spatial index over all vertices in `start`'s ring.
fn index_curve(arena: &mut [EarNode], start: usize, min_x: f64, min_y: f64, inv_size: f64) {
    let mut ring_nodes: Vec<usize> = Vec::new();
    let mut p = start;
    loop {
        arena[p].z = z_order(arena[p].x, arena[p].y, min_x, min_y, inv_size);
        ring_nodes.push(p);
        p = arena[p].next;
        if p == start {
            break;
        }
    }

    ring_nodes.sort_unstable_by_key(|&idx| arena[idx].z);

    for (pos, &idx) in ring_nodes.iter().enumerate() {
        arena[idx].prev_z = if pos > 0 {
            Some(ring_nodes[pos - 1])
        } else {
            None
        };
        arena[idx].next_z = ring_nodes.get(pos + 1).copied();
    }
}

/// Computes a 30-bit Morton Z-order code for `(x, y)` normalized into `[0, 32767]²`.
#[inline]
fn z_order(x: f64, y: f64, min_x: f64, min_y: f64, inv_size: f64) -> u32 {
    let mut xi = ((x - min_x) * inv_size).clamp(0.0, 32767.0) as u32;
    let mut yi = ((y - min_y) * inv_size).clamp(0.0, 32767.0) as u32;

    xi = (xi | (xi << 8)) & 0x00FF_00FF;
    xi = (xi | (xi << 4)) & 0x0F0F_0F0F;
    xi = (xi | (xi << 2)) & 0x3333_3333;
    xi = (xi | (xi << 1)) & 0x5555_5555;

    yi = (yi | (yi << 8)) & 0x00FF_00FF;
    yi = (yi | (yi << 4)) & 0x0F0F_0F0F;
    yi = (yi | (yi << 2)) & 0x3333_3333;
    yi = (yi | (yi << 1)) & 0x5555_5555;

    xi | (yi << 1)
}

/// Main 3-pass ear clipping loop with strict iteration budget so corrupt wires never hang.
#[allow(clippy::too_many_arguments)]
fn earcut_linked(
    arena: &mut Vec<EarNode>,
    mut ear: usize,
    triangles: &mut Vec<[usize; 3]>,
    min_x: f64,
    min_y: f64,
    inv_size: f64,
    pass: u8,
    depth: usize,
    budget: &mut usize,
) {
    let mut stop = ear;

    while arena[ear].prev != arena[ear].next {
        if *budget == 0 {
            return;
        }
        *budget -= 1;

        let prev = arena[ear].prev;
        let next = arena[ear].next;

        let ear_ok = if inv_size > 0.0 {
            is_ear_hashed(arena, ear, min_x, min_y, inv_size)
        } else {
            is_ear(arena, ear)
        };

        if ear_ok {
            push_triangle_if_valid(arena, prev, ear, next, triangles);
            remove_node(arena, ear);

            // Skipping the next vertex produces fewer sliver triangles.
            ear = arena[next].next;
            stop = arena[next].next;
            continue;
        }

        ear = next;

        if ear == stop {
            match pass {
                0 => {
                    if let Some(filtered) = filter_points(arena, ear, None) {
                        earcut_linked(
                            arena, filtered, triangles, min_x, min_y, inv_size, 1, depth, budget,
                        );
                    }
                }
                1 => {
                    if let Some(filtered) = filter_points(arena, ear, None)
                        && let Some(cured) = cure_local_intersections(arena, filtered, triangles)
                    {
                        earcut_linked(
                            arena, cured, triangles, min_x, min_y, inv_size, 2, depth, budget,
                        );
                    }
                }
                _ => {
                    if depth < MAX_SPLIT_DEPTH {
                        split_earcut(
                            arena,
                            ear,
                            triangles,
                            min_x,
                            min_y,
                            inv_size,
                            depth + 1,
                            budget,
                        );
                    }
                }
            }
            break;
        }
    }
}

/// Checks whether `(ear.prev, ear, ear.next)` is a valid ear via linear scan (small polygons).
fn is_ear(arena: &[EarNode], ear: usize) -> bool {
    let a = arena[ear].prev;
    let b = ear;
    let c = arena[ear].next;

    if earcut_area(arena, a, b, c) >= 0.0 {
        return false; // reflex or collinear
    }

    let ax = arena[a].x;
    let ay = arena[a].y;
    let bx = arena[b].x;
    let by = arena[b].y;
    let cx = arena[c].x;
    let cy = arena[c].y;

    let x0 = ax.min(bx).min(cx);
    let y0 = ay.min(by).min(cy);
    let x1 = ax.max(bx).max(cx);
    let y1 = ay.max(by).max(cy);

    let mut p = arena[c].next;
    while p != a {
        let px = arena[p].x;
        let py = arena[p].y;
        if px >= x0
            && px <= x1
            && py >= y0
            && py <= y1
            && point_in_triangle_except_first(ax, ay, bx, by, cx, cy, px, py)
            && earcut_area(arena, arena[p].prev, p, arena[p].next) >= 0.0
        {
            return false;
        }
        p = arena[p].next;
    }

    true
}

/// Checks whether `(ear.prev, ear, ear.next)` is a valid ear using the Morton Z-order index.
fn is_ear_hashed(arena: &[EarNode], ear: usize, min_x: f64, min_y: f64, inv_size: f64) -> bool {
    let a = arena[ear].prev;
    let b = ear;
    let c = arena[ear].next;

    if earcut_area(arena, a, b, c) >= 0.0 {
        return false; // reflex or collinear
    }

    let ax = arena[a].x;
    let ay = arena[a].y;
    let bx = arena[b].x;
    let by = arena[b].y;
    let cx = arena[c].x;
    let cy = arena[c].y;

    let x0 = ax.min(bx).min(cx);
    let y0 = ay.min(by).min(cy);
    let x1 = ax.max(bx).max(cx);
    let y1 = ay.max(by).max(cy);

    let min_z = z_order(x0, y0, min_x, min_y, inv_size);
    let max_z = z_order(x1, y1, min_x, min_y, inv_size);

    let mut p = arena[ear].prev_z;
    let mut n = arena[ear].next_z;

    let blocks_ear = |v: usize| -> bool {
        if v == a || v == c {
            return false;
        }
        let vx = arena[v].x;
        let vy = arena[v].y;
        vx >= x0
            && vx <= x1
            && vy >= y0
            && vy <= y1
            && point_in_triangle_except_first(ax, ay, bx, by, cx, cy, vx, vy)
            && earcut_area(arena, arena[v].prev, v, arena[v].next) >= 0.0
    };

    while let (Some(pi), Some(ni)) = (p, n) {
        if arena[pi].z < min_z || arena[ni].z > max_z {
            break;
        }
        if blocks_ear(pi) || blocks_ear(ni) {
            return false;
        }
        p = arena[pi].prev_z;
        n = arena[ni].next_z;
    }

    while let Some(pi) = p {
        if arena[pi].z < min_z {
            break;
        }
        if blocks_ear(pi) {
            return false;
        }
        p = arena[pi].prev_z;
    }

    while let Some(ni) = n {
        if arena[ni].z > max_z {
            break;
        }
        if blocks_ear(ni) {
            return false;
        }
        n = arena[ni].next_z;
    }

    true
}

/// Eliminates duplicate and collinear nodes around `start..end` (or the whole ring if `end == None`).
fn filter_points(arena: &mut [EarNode], start: usize, end: Option<usize>) -> Option<usize> {
    let mut end = end.unwrap_or(start);
    let mut p = start;

    loop {
        let mut again = false;
        if !arena[p].steiner
            && (nodes_equal(arena, p, arena[p].next)
                || earcut_area(arena, arena[p].prev, p, arena[p].next) == 0.0)
        {
            let prev = arena[p].prev;
            let next = arena[p].next;
            if prev == p || next == p || prev == next {
                return None;
            }
            remove_node(arena, p);
            p = prev;
            end = prev;
            if p == arena[p].next {
                return None;
            }
            again = true;
        } else {
            p = arena[p].next;
        }
        if !again && p == end {
            break;
        }
    }

    Some(end)
}

/// Resolves small local self-intersections along the polygon ring (pass 1 -> pass 2).
fn cure_local_intersections(
    arena: &mut [EarNode],
    mut start: usize,
    triangles: &mut Vec<[usize; 3]>,
) -> Option<usize> {
    let mut p = start;
    loop {
        let a = arena[p].prev;
        let pn = arena[p].next;
        let b = arena[pn].next;

        if a == b || pn == a {
            return None;
        }

        if !nodes_equal(arena, a, b)
            && segments_intersect(arena, a, p, pn, b)
            && locally_inside(arena, a, b)
            && locally_inside(arena, b, a)
        {
            push_triangle_if_valid(arena, a, p, b, triangles);
            remove_node(arena, p);
            remove_node(arena, pn);
            if arena[b].prev == arena[b].next {
                return None;
            }
            p = b;
            start = b;
        }
        p = arena[p].next;
        if p == start {
            break;
        }
    }
    filter_points(arena, p, None)
}

/// Splits a remaining polygon along a valid internal diagonal and triangulates both halves.
#[allow(clippy::too_many_arguments)]
fn split_earcut(
    arena: &mut Vec<EarNode>,
    start: usize,
    triangles: &mut Vec<[usize; 3]>,
    min_x: f64,
    min_y: f64,
    inv_size: f64,
    depth: usize,
    budget: &mut usize,
) {
    let mut a = start;
    loop {
        if *budget == 0 {
            return;
        }
        let mut b = arena[arena[a].next].next;
        while b != arena[a].prev {
            if *budget == 0 {
                return;
            }
            if arena[a].pt_idx != arena[b].pt_idx && is_valid_diagonal(arena, a, b) {
                let c = split_polygon(arena, a, b);
                let a_next = arena[a].next;
                let a_clean = filter_points(arena, a, Some(a_next));
                let c_next = arena[c].next;
                let c_clean = filter_points(arena, c, Some(c_next));

                if let Some(a_node) = a_clean {
                    let sub_inv = reindex_if_hashed(arena, a_node, min_x, min_y, inv_size);
                    earcut_linked(
                        arena, a_node, triangles, min_x, min_y, sub_inv, 0, depth, budget,
                    );
                }
                if let Some(c_node) = c_clean {
                    let sub_inv = reindex_if_hashed(arena, c_node, min_x, min_y, inv_size);
                    earcut_linked(
                        arena, c_node, triangles, min_x, min_y, sub_inv, 0, depth, budget,
                    );
                }
                return;
            }
            b = arena[b].next;
        }
        a = arena[a].next;
        if a == start {
            break;
        }
    }
}

/// Rebuilds the Z-order chain for a split sub-ring if it is large enough to benefit from hashing.
fn reindex_if_hashed(
    arena: &mut [EarNode],
    start: usize,
    min_x: f64,
    min_y: f64,
    inv_size: f64,
) -> f64 {
    if inv_size <= 0.0 {
        return 0.0;
    }
    let mut count = 0usize;
    let mut p = start;
    loop {
        count += 1;
        p = arena[p].next;
        if p == start || count > MORTON_HASH_THRESHOLD {
            break;
        }
    }
    if count > MORTON_HASH_THRESHOLD {
        index_curve(arena, start, min_x, min_y, inv_size);
        inv_size
    } else {
        0.0
    }
}

/// Links two vertices `a` and `b` with a bridge (splitting one ring into two, or merging a
/// hole ring into an outer ring). Returns the newly created duplicate of `b`.
fn split_polygon(arena: &mut Vec<EarNode>, a: usize, b: usize) -> usize {
    let a2 = arena.len();
    arena.push(EarNode {
        pt_idx: arena[a].pt_idx,
        x: arena[a].x,
        y: arena[a].y,
        prev: a2,
        next: a2,
        z: 0,
        prev_z: None,
        next_z: None,
        steiner: false,
    });
    let b2 = arena.len();
    arena.push(EarNode {
        pt_idx: arena[b].pt_idx,
        x: arena[b].x,
        y: arena[b].y,
        prev: b2,
        next: b2,
        z: 0,
        prev_z: None,
        next_z: None,
        steiner: false,
    });

    let an = arena[a].next;
    let bp = arena[b].prev;

    arena[a].next = b;
    arena[b].prev = a;

    arena[a2].next = an;
    arena[an].prev = a2;

    arena[b2].next = a2;
    arena[a2].prev = b2;

    arena[bp].next = b2;
    arena[b2].prev = bp;

    b2
}

#[inline]
fn push_triangle_if_valid(
    arena: &[EarNode],
    a: usize,
    b: usize,
    c: usize,
    triangles: &mut Vec<[usize; 3]>,
) {
    let ia = arena[a].pt_idx;
    let ib = arena[b].pt_idx;
    let ic = arena[c].pt_idx;
    if ia == ib || ib == ic || ia == ic {
        return;
    }
    // `det = -earcut_area(a, b, c) = 2 * signed_area_ccw`.
    // Reject near-collinear floating-point sliver artifacts (altitude < 0.5e-12 * longest_edge)
    // that can arise across collinear hole bridges on regular lattices.
    let det = -earcut_area(arena, a, b, c);
    if det <= 0.0 {
        return;
    }
    let abx = arena[b].x - arena[a].x;
    let aby = arena[b].y - arena[a].y;
    let bcx = arena[c].x - arena[b].x;
    let bcy = arena[c].y - arena[b].y;
    let cax = arena[a].x - arena[c].x;
    let cay = arena[a].y - arena[c].y;
    let max_edge_sq = (abx * abx + aby * aby)
        .max(bcx * bcx + bcy * bcy)
        .max(cax * cax + cay * cay);
    if det > 1e-12 * max_edge_sq && det > 1e-24 {
        triangles.push([ia, ib, ic]);
    }
}

/// Mapbox `earcut` signed triangle determinant:
/// `< 0` for a CCW (convex) turn in Cartesian `+Y`-up coordinates, `> 0` for CW (reflex).
#[inline]
fn earcut_area(arena: &[EarNode], p: usize, q: usize, r: usize) -> f64 {
    let px = arena[p].x;
    let py = arena[p].y;
    let qx = arena[q].x;
    let qy = arena[q].y;
    let rx = arena[r].x;
    let ry = arena[r].y;
    (qy - py) * (rx - qx) - (qx - px) * (ry - qy)
}

#[inline]
fn nodes_equal(arena: &[EarNode], a: usize, b: usize) -> bool {
    arena[a].x == arena[b].x && arena[a].y == arena[b].y
}

/// Checks if point `(px, py)` lies inside or on CCW triangle `(a, b, c)`.
#[inline]
#[allow(clippy::too_many_arguments)]
fn point_in_triangle(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    px: f64,
    py: f64,
) -> bool {
    (cx - px) * (ay - py) >= (ax - px) * (cy - py)
        && (ax - px) * (by - py) >= (bx - px) * (ay - py)
        && (bx - px) * (cy - py) >= (cx - px) * (by - py)
}

#[inline]
#[allow(clippy::too_many_arguments)]
fn point_in_triangle_except_first(
    ax: f64,
    ay: f64,
    bx: f64,
    by: f64,
    cx: f64,
    cy: f64,
    px: f64,
    py: f64,
) -> bool {
    !(ax == px && ay == py) && point_in_triangle(ax, ay, bx, by, cx, cy, px, py)
}

#[inline]
fn locally_inside(arena: &[EarNode], a: usize, b: usize) -> bool {
    let ap = arena[a].prev;
    let an = arena[a].next;
    if earcut_area(arena, ap, a, an) < 0.0 {
        earcut_area(arena, a, b, an) >= 0.0 && earcut_area(arena, a, ap, b) >= 0.0
    } else {
        earcut_area(arena, a, b, ap) < 0.0 || earcut_area(arena, a, an, b) < 0.0
    }
}

#[inline]
fn sector_contains_sector(arena: &[EarNode], m: usize, p: usize) -> bool {
    earcut_area(arena, arena[m].prev, m, arena[p].prev) < 0.0
        && earcut_area(arena, arena[p].next, m, arena[m].next) < 0.0
}

fn is_valid_diagonal(arena: &[EarNode], a: usize, b: usize) -> bool {
    arena[arena[a].next].pt_idx != arena[b].pt_idx
        && arena[arena[a].prev].pt_idx != arena[b].pt_idx
        && !intersects_polygon(arena, a, b)
        && ((locally_inside(arena, a, b)
            && locally_inside(arena, b, a)
            && middle_inside(arena, a, b)
            && (earcut_area(arena, arena[a].prev, a, arena[b].prev) != 0.0
                || earcut_area(arena, a, arena[b].prev, b) != 0.0))
            || (nodes_equal(arena, a, b)
                && earcut_area(arena, arena[a].prev, a, arena[a].next) > 0.0
                && earcut_area(arena, arena[b].prev, b, arena[b].next) > 0.0))
}

fn intersects_polygon(arena: &[EarNode], a: usize, b: usize) -> bool {
    let mut p = a;
    loop {
        let pn = arena[p].next;
        if arena[p].pt_idx != arena[a].pt_idx
            && arena[pn].pt_idx != arena[a].pt_idx
            && arena[p].pt_idx != arena[b].pt_idx
            && arena[pn].pt_idx != arena[b].pt_idx
            && segments_intersect(arena, p, pn, a, b)
        {
            return true;
        }
        p = pn;
        if p == a {
            break;
        }
    }
    false
}

fn middle_inside(arena: &[EarNode], a: usize, b: usize) -> bool {
    let mut p = a;
    let mut inside = false;
    let px = 0.5 * (arena[a].x + arena[b].x);
    let py = 0.5 * (arena[a].y + arena[b].y);
    loop {
        let pn = arena[p].next;
        let py0 = arena[p].y;
        let py1 = arena[pn].y;
        if ((py0 > py) != (py1 > py))
            && (py1 != py0)
            && (px < (arena[pn].x - arena[p].x) * (py - py0) / (py1 - py0) + arena[p].x)
        {
            inside = !inside;
        }
        p = pn;
        if p == a {
            break;
        }
    }
    inside
}

#[inline]
fn sign_f64(val: f64) -> i8 {
    if val > 0.0 {
        1
    } else if val < 0.0 {
        -1
    } else {
        0
    }
}

#[inline]
fn on_segment(arena: &[EarNode], p: usize, q: usize, r: usize) -> bool {
    arena[q].x <= arena[p].x.max(arena[r].x)
        && arena[q].x >= arena[p].x.min(arena[r].x)
        && arena[q].y <= arena[p].y.max(arena[r].y)
        && arena[q].y >= arena[p].y.min(arena[r].y)
}

fn segments_intersect(arena: &[EarNode], p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
    let o1 = sign_f64(earcut_area(arena, p1, q1, p2));
    let o2 = sign_f64(earcut_area(arena, p1, q1, q2));
    let o3 = sign_f64(earcut_area(arena, p2, q2, p1));
    let o4 = sign_f64(earcut_area(arena, p2, q2, q1));

    if o1 != o2 && o3 != o4 {
        return true;
    }
    if o1 == 0 && on_segment(arena, p1, p2, q1) {
        return true;
    }
    if o2 == 0 && on_segment(arena, p1, q2, q1) {
        return true;
    }
    if o3 == 0 && on_segment(arena, p2, p1, q2) {
        return true;
    }
    if o4 == 0 && on_segment(arena, p2, q1, q2) {
        return true;
    }
    false
}

/// Standard Cartesian `+Y`-up signed polygon area (`> 0` for CCW, `< 0` for CW).
fn signed_area_ccw(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    let mut j = n - 1;
    for i in 0..n {
        sum += (pts[j].0 - pts[i].0) * (pts[j].1 + pts[i].1);
        j = i;
    }
    0.5 * sum
}

#[inline]
fn cross_2d(a: (f64, f64), b: (f64, f64), c: (f64, f64)) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

#[inline]
fn bbox_contains(outer: (f64, f64, f64, f64), inner: (f64, f64, f64, f64)) -> bool {
    const EPS: f64 = 1e-7;
    outer.0 <= inner.0 + EPS
        && outer.1 <= inner.1 + EPS
        && outer.2 >= inner.2 - EPS
        && outer.3 >= inner.3 - EPS
}

/// Determines whether `inner` lies inside `outer` via 2D ray casting, falling back to
/// alternate vertices/midpoints if the first sample happens to lie on `outer`'s boundary.
fn ring_contains_ring(outer: &[(f64, f64)], inner: &[(f64, f64)]) -> bool {
    for &pt in inner {
        match point_in_ring_status(pt, outer) {
            PointInRingStatus::Inside => return true,
            PointInRingStatus::Outside => return false,
            PointInRingStatus::OnBoundary => {}
        }
    }
    let n = inner.len();
    for i in 0..n {
        let a = inner[i];
        let b = inner[(i + 1) % n];
        let mid = (0.5 * (a.0 + b.0), 0.5 * (a.1 + b.1));
        match point_in_ring_status(mid, outer) {
            PointInRingStatus::Inside => return true,
            PointInRingStatus::Outside => return false,
            PointInRingStatus::OnBoundary => {}
        }
    }
    false
}

fn point_in_ring_status(pt: (f64, f64), ring: &[(f64, f64)]) -> PointInRingStatus {
    let n = ring.len();
    if n < 3 {
        return PointInRingStatus::Outside;
    }
    let (px, py) = pt;
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (ax, ay) = ring[j];
        let (bx, by) = ring[i];
        if point_on_segment_2d(px, py, ax, ay, bx, by) {
            return PointInRingStatus::OnBoundary;
        }
        if ((ay > py) != (by > py)) && (px < (bx - ax) * (py - ay) / (by - ay) + ax) {
            inside = !inside;
        }
        j = i;
    }
    if inside {
        PointInRingStatus::Inside
    } else {
        PointInRingStatus::Outside
    }
}

#[inline]
fn point_on_segment_2d(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> bool {
    const EPS: f64 = 1e-9;
    if px < ax.min(bx) - EPS
        || px > ax.max(bx) + EPS
        || py < ay.min(by) - EPS
        || py > ay.max(by) + EPS
    {
        return false;
    }
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    if len_sq <= 1e-24 {
        return (px - ax).hypot(py - ay) <= EPS;
    }
    let cross = (px - ax) * dy - (py - ay) * dx;
    (cross * cross) <= EPS * EPS * len_sq
}

#[inline]
fn point_is_finite(p: Point3) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.z.is_finite()
}

#[inline]
fn vec_is_finite(v: Vector3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::f64::consts::TAU;
    use std::time::Instant;

    use monstertruck_io::step::load::step_geometry::Invertible;

    use super::*;

    /// Helper: builds a closed-loop `CompressedEdge<PolylineCurve<Point3>>` list and wire from 3D rings.
    fn build_edges_and_boundaries(
        rings: &[Vec<Point3>],
    ) -> (
        Vec<CompressedEdge<PolylineCurve<Point3>>>,
        Vec<Vec<CompressedEdgeIndex>>,
    ) {
        let mut edges = Vec::new();
        let mut boundaries = Vec::new();
        for ring in rings {
            let mut wire = Vec::with_capacity(ring.len());
            for i in 0..ring.len() {
                let p0 = ring[i];
                let p1 = ring[(i + 1) % ring.len()];
                let idx = edges.len();
                edges.push(CompressedEdge {
                    vertices: (0, 0),
                    curve: PolylineCurve(vec![p0, p1]),
                });
                wire.push(CompressedEdgeIndex {
                    index: idx,
                    orientation: true,
                });
            }
            boundaries.push(wire);
        }
        (edges, boundaries)
    }

    fn mesh_area_and_normal_stats(mesh: &PolygonMesh, expected_normal: Vector3) -> (f64, usize) {
        let pos = mesh.positions();
        let nors = mesh.normals();
        let mut total_area = 0.0_f64;
        let mut tri_count = 0usize;
        for tri in mesh.faces().triangle_iter() {
            tri_count += 1;
            let p0 = pos[tri[0].pos];
            let p1 = pos[tri[1].pos];
            let p2 = pos[tri[2].pos];
            let cross = (p1 - p0).cross(p2 - p0);
            let area = 0.5 * cross.magnitude();
            assert!(area > 1e-12, "degenerate triangle detected: area={area}");
            let tri_n = cross.normalize();
            let dot = tri_n.dot(expected_normal);
            assert!(
                dot > 1.0 - 1e-6,
                "inverted or misaligned triangle normal: dot={dot}, tri_n={tri_n:?}, expected={expected_normal:?}"
            );
            for v in tri {
                let vn = nors[v.nor.expect("vertex normal present")];
                assert!(
                    vn.dot(expected_normal) > 1.0 - 1e-6,
                    "vertex normal mismatch: vn={vn:?}, expected={expected_normal:?}"
                );
            }
            total_area += area;
        }
        (total_area, tri_count)
    }

    #[test]
    fn simple_convex_and_concave_planar_polygons_have_exact_area_and_normal() {
        let plane = Plane::xy();
        let normal = Vector3::new(0.0, 0.0, 1.0);

        // 1. Convex rectangle (10 x 4 -> area = 40, 2 triangles)
        let rect = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(10.0, 0.0, 0.0),
            Point3::new(10.0, 4.0, 0.0),
            Point3::new(0.0, 4.0, 0.0),
        ];
        let (edges, bounds) = build_edges_and_boundaries(&[rect]);
        let mesh = try_tessellate_planar_face(&plane, &bounds, &edges).expect("rect mesh");
        let (area, tris) = mesh_area_and_normal_stats(&mesh, normal);
        assert_eq!(tris, 2);
        assert!((area - 40.0).abs() < 1e-9, "got area {area}");

        // 2. Concave L-shape (10x10 minus 6x6 top-right -> area = 64, 4 triangles)
        // Intentionally supply CW input to prove automatic CCW normalization!
        let l_shape_cw = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(0.0, 10.0, 0.0),
            Point3::new(4.0, 10.0, 0.0),
            Point3::new(4.0, 4.0, 0.0),
            Point3::new(10.0, 4.0, 0.0),
            Point3::new(10.0, 0.0, 0.0),
        ];
        let (edges, bounds) = build_edges_and_boundaries(&[l_shape_cw]);
        let mesh = try_tessellate_planar_face(&plane, &bounds, &edges).expect("L-shape mesh");
        let (area, tris) = mesh_area_and_normal_stats(&mesh, normal);
        assert_eq!(tris, 4);
        assert!((area - 64.0).abs() < 1e-9, "got area {area}");

        // 3. Concave dart quad (4-vertex non-convex fast path -> area = 10, 2 triangles)
        let dart = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(10.0, 0.0, 0.0),
            Point3::new(2.0, 2.0, 0.0),
            Point3::new(0.0, 10.0, 0.0),
        ];
        let (edges, bounds) = build_edges_and_boundaries(&[dart]);
        let mesh = try_tessellate_planar_face(&plane, &bounds, &edges).expect("dart quad mesh");
        let (area, tris) = mesh_area_and_normal_stats(&mesh, normal);
        assert_eq!(tris, 2);
        assert!((area - 20.0).abs() < 1e-9, "got area {area}");
    }

    #[test]
    fn planar_face_with_hole_and_inverted_face_orientation_preserves_area_and_outward_normal() {
        // Tilted plane in 3D at z = 5 with +normal = (0, 0, 1)
        let plane = Plane::new(
            Point3::new(0.0, 0.0, 5.0),
            Point3::new(1.0, 0.0, 5.0),
            Point3::new(0.0, 1.0, 5.0),
        );
        // Outer 20x10 = 200, hole 6x4 = 24 -> expected area = 176
        let outer = vec![
            Point3::new(0.0, 0.0, 5.0),
            Point3::new(20.0, 0.0, 5.0),
            Point3::new(20.0, 10.0, 5.0),
            Point3::new(0.0, 10.0, 5.0),
        ];
        let hole = vec![
            Point3::new(4.0, 3.0, 5.0),
            Point3::new(10.0, 3.0, 5.0),
            Point3::new(10.0, 7.0, 5.0),
            Point3::new(4.0, 7.0, 5.0),
        ];
        let (edges, mut bounds) = build_edges_and_boundaries(&[outer, hole]);
        // Flip an edge orientation and reverse its polyline to exercise `orientation == false` stitching.
        let mut flipped_edges = edges;
        flipped_edges[1].curve.0.reverse();
        bounds[0][1].orientation = false;

        let mut mesh =
            try_tessellate_planar_face(&plane, &bounds, &flipped_edges).expect("holed face mesh");
        let (area_pos, _) = mesh_area_and_normal_stats(&mesh, Vector3::new(0.0, 0.0, 1.0));
        assert!((area_pos - 176.0).abs() < 1e-9, "got area {area_pos}");

        // Simulate `monstertruck_kernel.rs` handling `comp_face.orientation == false`.
        mesh.invert();
        let (area_neg, _) = mesh_area_and_normal_stats(&mesh, Vector3::new(0.0, 0.0, -1.0));
        assert!((area_neg - 176.0).abs() < 1e-9, "got area {area_neg}");
    }

    #[test]
    fn stress_test_700_regular_lattice_hex_holes_is_exact_and_fast() {
        // Mimics `siboor-trident.step` perforated panels (#3410561) with 28 x 25 = 700
        // regular hexagonal lattice holes (4,204 total vertices) on a tilted 3D plane.
        let cols = 28usize;
        let rows = 25usize;
        let hole_count = cols * rows;
        let pitch_x = 10.0_f64;
        let pitch_y = 10.0_f64;
        let hex_r = 3.2_f64;
        let width = (cols as f64) * pitch_x + 20.0;
        let height = (rows as f64) * pitch_y + 20.0;

        let plane = Plane::new(
            Point3::new(10.0, -20.0, 5.0),
            Point3::new(11.0, -20.0, 5.0),
            Point3::new(10.0, -19.0, 5.0),
        );
        let z = 5.0_f64;

        let mut rings: Vec<Vec<Point3>> = Vec::with_capacity(1 + hole_count);
        rings.push(vec![
            Point3::new(0.0, 0.0, z),
            Point3::new(width, 0.0, z),
            Point3::new(width, height, z),
            Point3::new(0.0, height, z),
        ]);

        for r in 0..rows {
            for c in 0..cols {
                let cx = 15.0 + (c as f64) * pitch_x;
                let cy = 15.0 + (r as f64) * pitch_y;
                let mut hex = Vec::with_capacity(6);
                for k in 0..6 {
                    let ang = (k as f64) * TAU / 6.0;
                    hex.push(Point3::new(
                        cx + hex_r * ang.cos(),
                        cy + hex_r * ang.sin(),
                        z,
                    ));
                }
                rings.push(hex);
            }
        }

        let (edges, bounds) = build_edges_and_boundaries(&rings);

        let t0 = Instant::now();
        let mesh = try_tessellate_planar_face(&plane, &bounds, &edges)
            .expect("700-hole lattice panel must tessellate cleanly");
        let elapsed = t0.elapsed();

        let single_hex_area = 1.5 * 3.0_f64.sqrt() * hex_r * hex_r;
        let expected_area = width * height - (hole_count as f64) * single_hex_area;
        let (actual_area, tri_count) =
            mesh_area_and_normal_stats(&mesh, Vector3::new(0.0, 0.0, 1.0));

        assert!(
            (actual_area - expected_area).abs() < 1e-4,
            "expected area {expected_area:.6}, got {actual_area:.6} (diff={:.6e})",
            (actual_area - expected_area).abs()
        );
        // Euler formula upper bound for 1 outer (4 verts) + 700 holes (6 verts each):
        // V = 4204, H = 700 => at most V + 2*H - 2 = 5602 non-degenerate triangles
        // (collinear bridge slivers along shared horizontal lattice rows are filtered cleanly).
        assert!(
            tri_count > 4_000 && tri_count <= 5602,
            "unexpected triangle count {tri_count}"
        );
        eprintln!(
            "700-hole hex lattice planar tessellation: {tri_count} tris, area_err={:.3e}, elapsed={elapsed:?}",
            (actual_area - expected_area).abs()
        );
        let budget_ms = if cfg!(debug_assertions) { 2_000 } else { 250 };
        assert!(
            elapsed.as_millis() < budget_ms,
            "700-hole planar tessellation took {elapsed:?} (budget < {budget_ms} ms)"
        );
    }

    #[test]
    fn multi_island_planar_face_with_nested_holes_has_exact_total_area() {
        let plane = Plane::xy();
        // Island A: [0..10] x [0..10] (area 100) with hole [2..4] x [2..4] (area 4) -> 96
        // Island B: [20..32] x [0..10] (area 120) with hole [23..29] x [3..7] (area 24) -> 96
        // Total expected area = 192
        let island_a = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(10.0, 0.0, 0.0),
            Point3::new(10.0, 10.0, 0.0),
            Point3::new(0.0, 10.0, 0.0),
        ];
        let hole_a = vec![
            Point3::new(2.0, 2.0, 0.0),
            Point3::new(4.0, 2.0, 0.0),
            Point3::new(4.0, 4.0, 0.0),
            Point3::new(2.0, 4.0, 0.0),
        ];
        let island_b = vec![
            Point3::new(20.0, 0.0, 0.0),
            Point3::new(32.0, 0.0, 0.0),
            Point3::new(32.0, 10.0, 0.0),
            Point3::new(20.0, 10.0, 0.0),
        ];
        let hole_b = vec![
            Point3::new(23.0, 3.0, 0.0),
            Point3::new(29.0, 3.0, 0.0),
            Point3::new(29.0, 7.0, 0.0),
            Point3::new(23.0, 7.0, 0.0),
        ];

        // Pass rings in scrambled order to verify area-sorting & containment grouping.
        let (edges, bounds) = build_edges_and_boundaries(&[hole_b, island_a, hole_a, island_b]);
        let mesh = try_tessellate_planar_face(&plane, &bounds, &edges)
            .expect("multi-island planar face mesh");
        let (area, _) = mesh_area_and_normal_stats(&mesh, Vector3::new(0.0, 0.0, 1.0));
        assert!((area - 192.0).abs() < 1e-9, "expected 192.0, got {area}");
    }

    #[test]
    fn stress_test_700_axis_aligned_square_holes_and_self_intersecting_guard() {
        let plane = Plane::xy();
        let cols = 28usize;
        let rows = 25usize;
        let pitch = 10.0_f64;
        let hole_side = 5.0_f64;
        let width = (cols as f64) * pitch + 20.0;
        let height = (rows as f64) * pitch + 20.0;

        let mut rings = Vec::with_capacity(1 + cols * rows);
        rings.push(vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(width, 0.0, 0.0),
            Point3::new(width, height, 0.0),
            Point3::new(0.0, height, 0.0),
        ]);
        for r in 0..rows {
            for c in 0..cols {
                let x0 = 12.0 + (c as f64) * pitch;
                let y0 = 12.0 + (r as f64) * pitch;
                rings.push(vec![
                    Point3::new(x0, y0, 0.0),
                    Point3::new(x0 + hole_side, y0, 0.0),
                    Point3::new(x0 + hole_side, y0 + hole_side, 0.0),
                    Point3::new(x0, y0 + hole_side, 0.0),
                ]);
            }
        }

        let (edges, bounds) = build_edges_and_boundaries(&rings);
        let t0 = Instant::now();
        let mesh =
            try_tessellate_planar_face(&plane, &bounds, &edges).expect("700 square holes mesh");
        let elapsed = t0.elapsed();
        let expected_area = width * height - (cols * rows) as f64 * hole_side * hole_side;
        let (actual_area, _) = mesh_area_and_normal_stats(&mesh, Vector3::new(0.0, 0.0, 1.0));
        assert!(
            (actual_area - expected_area).abs() < 1e-4,
            "expected {expected_area}, got {actual_area}"
        );
        let budget_ms = if cfg!(debug_assertions) { 2_000 } else { 250 };
        assert!(
            elapsed.as_millis() < budget_ms,
            "700 square-hole lattice took {elapsed:?} (budget < {budget_ms} ms)"
        );

        // Self-intersecting bowtie wire must terminate immediately without panicking or hanging.
        let bowtie = vec![
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(10.0, 10.0, 0.0),
            Point3::new(10.0, 0.0, 0.0),
            Point3::new(0.0, 10.0, 0.0),
        ];
        let (b_edges, b_bounds) = build_edges_and_boundaries(&[bowtie]);
        let _ = try_tessellate_planar_face(&plane, &b_bounds, &b_edges);
    }
}
