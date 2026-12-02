use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, ElementarySurface, InnerSpace, MetricSpace, ParameterDivision1D,
    ParameterDivision2D, ParametricSurface3D, Point2, Point3, SearchNearestParameter,
    SearchParameter, SearchParameterHint2D, SquareMatrix, Surface, SurfaceParameter, Transform,
    Vector3,
};
use monstertruck_meshing::prelude::{PolygonMesh, PolylineCurve, RobustMeshableShape};
use monstertruck_topology::compress::{
    CompressedEdge, CompressedEdgeIndex, CompressedFace, CompressedShell,
};

use super::periodic_surface::PeriodicStepCurve;
use super::unwrap_near_periodic;
use super::unwrap_types::{UnwrappedPeriodicSurface, UnwrappedUvEdge};

/// Provides a known unit revolution axis for analytic periodic surfaces whose
/// non-periodic parameter varies directly along that axis (cylinders and cones),
/// enabling an O(N) 3D planar-cap pre-filter before running expensive UV projection.
pub(super) trait PeriodicAxisHint {
    fn analytic_axial_unit_dir(&self) -> Option<Vector3>;
}

impl PeriodicAxisHint for Surface {
    fn analytic_axial_unit_dir(&self) -> Option<Vector3> {
        let rev_proc = match self {
            Surface::ElementarySurface(
                ElementarySurface::CylindricalSurface(s) | ElementarySurface::ConicalSurface(s),
            ) => s,
            _ => return None,
        };
        let mat = rev_proc.transform();
        let det = mat.determinant();
        if !det.is_finite() || det.abs() <= 1e-12 {
            return None;
        }
        let raw = mat.transform_vector(rev_proc.entity().axis());
        let len2 = raw.dot(raw);
        if !len2.is_finite() || len2 <= 1e-24 {
            return None;
        }
        Some(raw / len2.sqrt())
    }
}

/// Fast 3D pre-filter for ordinary 2-loop planar-capped analytic cylinders/cones.
///
/// Returns `true` when `boundaries` has exactly 2 wires and every 3D point on both
/// wires lies in a constant-axial plane (`max_z - min_z <= 1e-5` in file units along
/// the surface's unit axis). Such faces have no interior cutout holes and no non-planar
/// 360° end loops, so they can skip full-wire UV projection and go directly to
/// `periodic_shell.robust_triangulation` once.
pub(super) fn is_planar_capped_two_loop_analytic<S: PeriodicAxisHint>(
    surface: &S,
    boundaries: &[Vec<CompressedEdgeIndex>],
    shared_edges: &[CompressedEdge<PeriodicStepCurve>],
    tol_file_units: f64,
) -> bool {
    if boundaries.len() != 2 {
        return false;
    }
    let Some(axis) = surface.analytic_axial_unit_dir() else {
        return false;
    };
    boundaries
        .iter()
        .all(|wire| wire_is_constant_axial_plane(wire, shared_edges, axis, tol_file_units))
}

fn wire_is_constant_axial_plane(
    wire: &[CompressedEdgeIndex],
    shared_edges: &[CompressedEdge<PeriodicStepCurve>],
    axis: Vector3,
    tol_file_units: f64,
) -> bool {
    if wire.is_empty() {
        return false;
    }

    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    let mut count = 0usize;

    let mut visit_pts = |pts: &[Point3]| -> bool {
        if pts.is_empty() {
            return false;
        }
        for &pt in pts {
            if !pt.x.is_finite() || !pt.y.is_finite() || !pt.z.is_finite() {
                return false;
            }
            let z = pt.x * axis.x + pt.y * axis.y + pt.z * axis.z;
            if !z.is_finite() {
                return false;
            }
            z_min = z_min.min(z);
            z_max = z_max.max(z);
            count += 1;
        }
        true
    };

    for edge_use in wire {
        let Some(edge) = shared_edges.get(edge_use.index) else {
            return false;
        };
        let ok = match &edge.curve {
            PeriodicStepCurve::PreMeshed(poly) => visit_pts(&poly.0),
            PeriodicStepCurve::Exact(curve) => {
                let pts = curve
                    .parameter_division(curve.range_tuple(), tol_file_units)
                    .1;
                visit_pts(&pts)
            }
        };
        if !ok {
            return false;
        }
    }

    count >= 2 && z_min.is_finite() && z_max.is_finite() && (z_max - z_min) <= 1e-5
}

/// Rotated and aligned PQ boundary wires for a single-chart unwrapped periodic face.
struct UnwrappedChart {
    p_seam: f64,
    lower_pq: Vec<(Point2, Point3)>,
    upper_pq: Vec<(Point2, Point3)>,
    shifted_holes_pq: Vec<Vec<(Point2, Point3)>>,
}

/// Attempts to unwrap a periodic face (periodic in exactly one of U or V) that has
/// two 360° full-wrap boundary loops and either a non-planar full-wrap loop or one
/// or more local interior cutout holes onto a single non-periodic UV chart
/// `[p_seam, p_seam + period] × [q_min, q_max]`, then tessellate it via
/// `CompressedShell::robust_triangulation` with exact shared 3D boundary vertices.
///
/// Returns `None` if the face does not match this topology or if any geometric
/// invariant fails, letting the caller fall back safely to the standard periodic path.
pub(super) fn try_tessellate_unwrapped_periodic_face<S>(
    surface: &S,
    boundaries: &[Vec<CompressedEdgeIndex>],
    shared_edges: &[CompressedEdge<PeriodicStepCurve>],
    tol_file_units: f64,
) -> Option<PolygonMesh>
where
    S: ParametricSurface3D
        + ParameterDivision2D
        + SearchParameter<SurfaceParameter, Point = Point3>
        + SearchNearestParameter<SurfaceParameter, Point = Point3>
        + PeriodicAxisHint
        + Clone
        + Send
        + Sync,
{
    let (u_periodic, period) = match (surface.period_u(), surface.period_v()) {
        (Some(p), None) if p.is_finite() && p > 1e-9 => (true, p),
        (None, Some(p)) if p.is_finite() && p > 1e-9 => (false, p),
        _ => return None,
    };

    if boundaries.len() < 2 {
        return None;
    }

    if is_planar_capped_two_loop_analytic(surface, boundaries, shared_edges, tol_file_units) {
        return None;
    }

    let proj_tol = (tol_file_units * 10.0).max(1e-2);
    let mut full_wraps: Vec<Vec<(Point2, Point3)>> = Vec::new();
    let mut local_holes: Vec<Vec<(Point2, Point3)>> = Vec::new();

    for wire in boundaries {
        let pts_3d = extract_closed_wire_polyline(wire, shared_edges, tol_file_units)?;
        let projected =
            project_wire_continuous_pq(surface, &pts_3d, u_periodic, period, tol_file_units)?;
        let first = projected.first()?.0;
        let last = projected.last()?.0;
        let dp = last.x - first.x;
        let dq = last.y - first.y;
        if dq.abs() > proj_tol {
            return None;
        }
        if (dp.abs() - period).abs() < 0.25 * period {
            let mut normalized = projected;
            if dp < 0.0 {
                normalized.reverse();
            }
            // Enforce exact periodic closure on the final vertex so seam rotation has zero drift.
            let first_entry = normalized.first().copied();
            if let (Some((p0, pt0)), Some(end_slot)) = (first_entry, normalized.last_mut()) {
                *end_slot = (Point2::new(p0.x + period, p0.y), pt0);
            }
            full_wraps.push(normalized);
        } else if dp.abs() < 0.25 * period {
            let (p_min, p_max) = axis_bounds(&projected, true)?;
            if p_max - p_min >= 0.95 * period {
                return None;
            }
            let mut normalized = projected;
            let first_entry = normalized.first().copied();
            if let (Some((p0, pt0)), Some(end_slot)) = (first_entry, normalized.last_mut()) {
                *end_slot = (p0, pt0);
            }
            local_holes.push(normalized);
        } else {
            return None;
        }
    }

    if full_wraps.len() != 2 {
        return None;
    }

    let has_non_planar_end = full_wraps.iter().any(|w| {
        axis_bounds(w, false)
            .map(|(lo, hi)| hi - lo > 1e-5)
            .unwrap_or(false)
    });
    if !has_non_planar_end && local_holes.is_empty() {
        return None;
    }

    let seam_candidates = collect_seam_candidates(&local_holes, period)?;
    let UnwrappedChart {
        p_seam,
        lower_pq,
        upper_pq,
        shifted_holes_pq,
    } = seam_candidates.into_iter().find_map(|cand_seam| {
        try_build_unwrapped_chart(
            cand_seam,
            period,
            &full_wraps[0],
            &full_wraps[1],
            &local_holes,
        )
    })?;

    let q_lo = lower_pq.first()?.0.y;
    let q_hi = upper_pq.first()?.0.y;
    let seam_interior_qs =
        subdivide_seam_q(surface, u_periodic, p_seam, q_lo, q_hi, tol_file_units);

    // Stitch `[lower, right_seam, upper_reversed, left_seam]` into one closed outer UV loop.
    let mut outer_uv =
        Vec::with_capacity(lower_pq.len() + upper_pq.len() + 2 * seam_interior_qs.len() + 2);
    let mut outer_3d = Vec::with_capacity(outer_uv.capacity());

    for &(pq, pt) in &lower_pq {
        push_uv_pt(&mut outer_uv, &mut outer_3d, pq_to_uv(pq, u_periodic), pt);
    }
    for &q in &seam_interior_qs {
        let uv_right = pq_to_uv(Point2::new(p_seam + period, q), u_periodic);
        let pt_seam = eval_periodic_surface(surface, u_periodic, p_seam, q);
        push_uv_pt(&mut outer_uv, &mut outer_3d, uv_right, pt_seam);
    }
    for &(pq, pt) in upper_pq.iter().rev() {
        push_uv_pt(&mut outer_uv, &mut outer_3d, pq_to_uv(pq, u_periodic), pt);
    }
    for &q in seam_interior_qs.iter().rev() {
        let uv_left = pq_to_uv(Point2::new(p_seam, q), u_periodic);
        let pt_seam = eval_periodic_surface(surface, u_periodic, p_seam, q);
        push_uv_pt(&mut outer_uv, &mut outer_3d, uv_left, pt_seam);
    }
    close_uv_loop(&mut outer_uv, &mut outer_3d);
    if outer_uv.len() < 4 {
        return None;
    }

    // Orient outer loop CCW (positive signed UV area).
    let outer_area = signed_uv_area(&outer_uv);
    if !outer_area.is_finite() || outer_area.abs() <= 1e-12 {
        return None;
    }
    if outer_area < 0.0 {
        outer_uv.reverse();
        outer_3d.reverse();
    }

    let mut all_loops: Vec<(Vec<Point2>, Vec<Point3>)> =
        Vec::with_capacity(1 + shifted_holes_pq.len());
    all_loops.push((outer_uv, outer_3d));

    for hole_pq in shifted_holes_pq {
        let mut h_uv = Vec::with_capacity(hole_pq.len() + 1);
        let mut h_3d = Vec::with_capacity(hole_pq.len() + 1);
        for &(pq, pt) in &hole_pq {
            push_uv_pt(&mut h_uv, &mut h_3d, pq_to_uv(pq, u_periodic), pt);
        }
        close_uv_loop(&mut h_uv, &mut h_3d);
        if h_uv.len() < 4 {
            return None;
        }
        let area = signed_uv_area(&h_uv);
        if !area.is_finite() || area.abs() <= 1e-12 {
            return None;
        }
        // Orient local hole loops CW (negative signed UV area).
        if area > 0.0 {
            h_uv.reverse();
            h_3d.reverse();
        }
        all_loops.push((h_uv, h_3d));
    }

    let (mut u_min, mut u_max) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut v_min, mut v_max) = (f64::INFINITY, f64::NEG_INFINITY);
    for (uvs, _) in &all_loops {
        for uv in uvs {
            u_min = u_min.min(uv.x);
            u_max = u_max.max(uv.x);
            v_min = v_min.min(uv.y);
            v_max = v_max.max(uv.y);
        }
    }
    if !u_min.is_finite()
        || !u_max.is_finite()
        || !v_min.is_finite()
        || !v_max.is_finite()
        || u_max <= u_min + 1e-9
        || v_max <= v_min + 1e-9
    {
        return None;
    }

    let unwrapped_surface =
        UnwrappedPeriodicSurface::new(surface.clone(), (u_min, u_max), (v_min, v_max));

    // Represent each UV loop as a wire of 2-point `UnwrappedUvEdge` segments so
    // `monstertruck-meshing`'s `resample_boundary` (which otherwise resamples multi-point
    // edges by uniform UV arc length and desynchronizes UV↔3D pairs) maps every vertex
    // 1-to-1 with bit-exact shared 3D coordinates.
    let mut vertices = Vec::new();
    let mut edges = Vec::new();
    let mut face_boundaries = Vec::with_capacity(all_loops.len());

    for (uvs, pts_3d) in all_loops {
        if uvs.len() < 4 || uvs.len() != pts_3d.len() {
            return None;
        }
        let seg_count = uvs.len() - 1;
        let base_v = vertices.len();
        vertices.extend_from_slice(&pts_3d[..seg_count]);
        let mut wire = Vec::with_capacity(seg_count);
        for seg_idx in 0..seg_count {
            let v0 = base_v + seg_idx;
            let v1 = base_v + ((seg_idx + 1) % seg_count);
            let edge_idx = edges.len();
            edges.push(CompressedEdge {
                vertices: (v0, v1),
                curve: UnwrappedUvEdge {
                    polyline: PolylineCurve(vec![pts_3d[seg_idx], pts_3d[seg_idx + 1]]),
                    uvs: vec![uvs[seg_idx], uvs[seg_idx + 1]],
                },
            });
            wire.push(CompressedEdgeIndex {
                index: edge_idx,
                orientation: true,
            });
        }
        face_boundaries.push(wire);
    }

    let shell = CompressedShell {
        vertices,
        edges,
        faces: vec![CompressedFace {
            boundaries: face_boundaries,
            orientation: true,
            surface: unwrapped_surface,
        }],
        vertex_stable_ids: None,
        edge_stable_ids: None,
        face_stable_ids: None,
    };

    let meshed = shell.robust_triangulation(tol_file_units);
    meshed
        .faces
        .into_iter()
        .next()
        .and_then(|f| f.surface)
        .filter(|m| !m.faces().is_empty())
}

fn extract_closed_wire_polyline(
    wire: &[CompressedEdgeIndex],
    shared_edges: &[CompressedEdge<PeriodicStepCurve>],
    tol_file_units: f64,
) -> Option<Vec<Point3>> {
    if wire.is_empty() {
        return None;
    }
    let mut pts = Vec::new();
    for edge_use in wire {
        let edge = shared_edges.get(edge_use.index)?;
        let mut seg = match &edge.curve {
            PeriodicStepCurve::PreMeshed(poly) => poly.0.clone(),
            PeriodicStepCurve::Exact(curve) => {
                curve
                    .parameter_division(curve.range_tuple(), tol_file_units)
                    .1
            }
        };
        if seg.len() < 2 {
            return None;
        }
        if !edge_use.orientation {
            seg.reverse();
        }
        for pt in seg {
            if pts
                .last()
                .is_none_or(|prev: &Point3| prev.distance(pt) > 1e-9)
            {
                pts.push(pt);
            }
        }
    }
    if pts.len() < 3 {
        return None;
    }
    let first = pts[0];
    if pts.last().is_some_and(|last| last.distance(first) > 1e-9) {
        pts.push(first);
    }
    (pts.len() >= 4).then_some(pts)
}

fn project_wire_continuous_pq<S>(
    surface: &S,
    pts_3d: &[Point3],
    u_periodic: bool,
    period: f64,
    tol_file_units: f64,
) -> Option<Vec<(Point2, Point3)>>
where
    S: ParametricSurface3D
        + SearchParameter<SurfaceParameter, Point = Point3>
        + SearchNearestParameter<SurfaceParameter, Point = Point3>,
{
    let max_proj_tol = (tol_file_units * 10.0).max(1e-2);
    let hint_accept_tol = (tol_file_units * 2.0).max(1e-3);
    let mut out: Vec<(Point2, Point3)> = Vec::with_capacity(pts_3d.len());
    let mut prev_uv: Option<(f64, f64)> = None;

    for (idx, &pt) in pts_3d.iter().enumerate() {
        let (u, v) = project_point_on_surface(surface, pt, prev_uv, hint_accept_tol, max_proj_tol)?;
        let (raw_p, q) = uv_to_pq((u, v), u_periodic);
        let p = if let Some((prev_pq, prev_pt)) = out.last().copied() {
            let mut cand_p = unwrap_near_periodic(raw_p, prev_pq.x, Some(period));
            // Disambiguate chords close to half a period using the chord midpoint.
            if (cand_p - prev_pq.x).abs() > 0.4 * period {
                let mid_pt = Point3::new(
                    0.5 * (prev_pt.x + pt.x),
                    0.5 * (prev_pt.y + pt.y),
                    0.5 * (prev_pt.z + pt.z),
                );
                if let Some((mu, mv)) = project_point_on_surface(
                    surface,
                    mid_pt,
                    None,
                    hint_accept_tol,
                    max_proj_tol * 10.0,
                ) {
                    let (mid_p_raw, _) = uv_to_pq((mu, mv), u_periodic);
                    let mid_p = unwrap_near_periodic(mid_p_raw, prev_pq.x, Some(period));
                    let alt_p = unwrap_near_periodic(raw_p, mid_p, Some(period));
                    if (alt_p - mid_p).abs() < (cand_p - mid_p).abs() {
                        cand_p = alt_p;
                    }
                }
            }
            cand_p
        } else {
            raw_p
        };

        let unwrapped_uv = pq_to_uv(Point2::new(p, q), u_periodic);
        prev_uv = Some((unwrapped_uv.x, unwrapped_uv.y));
        out.push((Point2::new(p, q), pt));

        if idx == 0 && !p.is_finite() {
            return None;
        }
    }

    Some(out)
}

fn project_point_on_surface<S>(
    surface: &S,
    point: Point3,
    hint: Option<(f64, f64)>,
    hint_accept_tol: f64,
    max_proj_tol: f64,
) -> Option<(f64, f64)>
where
    S: ParametricSurface3D
        + SearchParameter<SurfaceParameter, Point = Point3>
        + SearchNearestParameter<SurfaceParameter, Point = Point3>,
{
    let eval_cand = |cand: Option<(f64, f64)>| -> Option<(f64, f64, f64)> {
        let (u, v) = cand?;
        if !u.is_finite() || !v.is_finite() {
            return None;
        }
        let d = surface.evaluate(u, v).distance(point);
        d.is_finite().then_some((u, v, d))
    };

    let mut best: Option<(f64, f64, f64)> = None;
    let update_best = |best: &mut Option<(f64, f64, f64)>, cand: Option<(f64, f64, f64)>| {
        if let Some(c) = cand
            && best.is_none_or(|b| c.2 < b.2)
        {
            *best = Some(c);
        }
    };

    if let Some((hu, hv)) = hint {
        let h = SearchParameterHint2D::Parameter(hu, hv);
        update_best(
            &mut best,
            eval_cand(surface.search_parameter(point, h, 100)),
        );
        if best.is_none_or(|b| b.2 > hint_accept_tol) {
            update_best(
                &mut best,
                eval_cand(surface.search_nearest_parameter(point, h, 100)),
            );
        }
    }

    if best.is_none_or(|b| b.2 > hint_accept_tol) {
        update_best(
            &mut best,
            eval_cand(surface.search_parameter(point, SearchParameterHint2D::None, 100)),
        );
        if best.is_none_or(|b| b.2 > hint_accept_tol) {
            update_best(
                &mut best,
                eval_cand(surface.search_nearest_parameter(
                    point,
                    SearchParameterHint2D::None,
                    100,
                )),
            );
        }
    }

    best.filter(|b| b.2 <= max_proj_tol).map(|(u, v, _)| (u, v))
}

fn collect_seam_candidates(local_holes: &[Vec<(Point2, Point3)>], period: f64) -> Option<Vec<f64>> {
    if local_holes.is_empty() {
        return Some(vec![
            0.0,
            0.17 * period,
            0.37 * period,
            0.63 * period,
            0.83 * period,
        ]);
    }

    let mut forbidden: Vec<(f64, f64)> = Vec::new();
    for hole in local_holes {
        let (lo, hi) = axis_bounds(hole, true)?;
        let span = hi - lo;
        if span >= period * (1.0 - 1e-5) {
            return None;
        }
        let lo_m = lo.rem_euclid(period);
        let hi_m = lo_m + span;
        if hi_m <= period {
            forbidden.push((lo_m, hi_m));
        } else {
            forbidden.push((lo_m, period));
            forbidden.push((0.0, hi_m - period));
        }
    }

    forbidden.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f64, f64)> = Vec::new();
    for (a, b) in forbidden {
        if let Some(last) = merged.last_mut()
            && a <= last.1 + 1e-9 * period
        {
            last.1 = last.1.max(b);
        } else {
            merged.push((a, b));
        }
    }

    if merged.is_empty() {
        return Some(vec![0.0]);
    }

    // Collect complementary gaps on `[0, period)` (including the wraparound gap).
    let mut gaps: Vec<(f64, f64)> = Vec::new();
    for pair in merged.windows(2) {
        if pair[1].0 > pair[0].1 {
            gaps.push((pair[0].1, pair[1].0));
        }
    }
    let wrap_start = merged.last()?.1;
    let wrap_end = merged.first()?.0 + period;
    if wrap_end > wrap_start {
        gaps.push((wrap_start, wrap_end));
    }

    // Pick the largest angular gap outside all local hole U-intervals.
    let (gap_lo, gap_hi) = gaps
        .into_iter()
        .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)))?;
    let gap_width = gap_hi - gap_lo;
    if gap_width <= 1e-5 * period {
        return None;
    }

    let fracs = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8];
    Some(
        fracs
            .into_iter()
            .map(|f| (gap_lo + f * gap_width).rem_euclid(period))
            .collect(),
    )
}

fn try_build_unwrapped_chart(
    p_seam: f64,
    period: f64,
    wrap_a: &[(Point2, Point3)],
    wrap_b: &[(Point2, Point3)],
    local_holes: &[Vec<(Point2, Point3)>],
) -> Option<UnwrappedChart> {
    if wire_has_vertical_segment_near_seam(wrap_a, p_seam, period)
        || wire_has_vertical_segment_near_seam(wrap_b, p_seam, period)
    {
        return None;
    }

    let rot_a = rotate_full_wrap_wire(wrap_a, p_seam, period)?;
    let rot_b = rotate_full_wrap_wire(wrap_b, p_seam, period)?;

    let q_a = rot_a.first()?.0.y;
    let q_b = rot_b.first()?.0.y;
    let mean_a = mean_q(&rot_a);
    let mean_b = mean_q(&rot_b);

    let (lower_pq, upper_pq) = if q_a < q_b - 1e-7 && mean_a < mean_b {
        (rot_a, rot_b)
    } else if q_b < q_a - 1e-7 && mean_b < mean_a {
        (rot_b, rot_a)
    } else {
        return None;
    };

    let margin = 1e-7 * period;
    let mut shifted_holes_pq = Vec::with_capacity(local_holes.len());
    for hole in local_holes {
        let (h_min, h_max) = axis_bounds(hole, true)?;
        let mid = 0.5 * (h_min + h_max);
        let target_mid = p_seam + 0.5 * period;
        let shift = ((target_mid - mid) / period).round() * period;
        if h_min + shift <= p_seam + margin || h_max + shift >= p_seam + period - margin {
            return None;
        }
        let shifted = hole
            .iter()
            .map(|&(pq, pt)| (Point2::new(pq.x + shift, pq.y), pt))
            .collect();
        shifted_holes_pq.push(shifted);
    }

    Some(UnwrappedChart {
        p_seam,
        lower_pq,
        upper_pq,
        shifted_holes_pq,
    })
}

fn wire_has_vertical_segment_near_seam(
    wire: &[(Point2, Point3)],
    p_seam: f64,
    period: f64,
) -> bool {
    let p_tol = 1e-5 * period;
    wire.windows(2).any(|w| {
        let dp = (w[1].0.x - w[0].0.x).abs();
        let dq = (w[1].0.y - w[0].0.y).abs();
        if dp < 1e-6 * period && dq > 1e-5 {
            let d_seam = ((w[0].0.x - p_seam) / period).round() * period;
            (w[0].0.x - (p_seam + d_seam)).abs() < p_tol
        } else {
            false
        }
    })
}

fn rotate_full_wrap_wire(
    wire: &[(Point2, Point3)],
    p_seam: f64,
    period: f64,
) -> Option<Vec<(Point2, Point3)>> {
    if wire.len() < 4 {
        return None;
    }
    let n = wire.len() - 1;
    let p0 = wire[0].0.x;
    let mut k = ((p0 - p_seam) / period).ceil();
    let mut p_cut = p_seam + k * period;
    if p_cut >= p0 + period - 1e-12 * period {
        k -= 1.0;
        p_cut = p_seam + k * period;
    }

    let eps = 1e-9 * period;
    let mut rotated = Vec::with_capacity(wire.len() + 2);

    // Case 1: an existing vertex already lies on `p_cut`.
    if let Some(v_idx) = (0..n).find(|&i| (wire[i].0.x - p_cut).abs() <= eps) {
        let offset = p_seam - wire[v_idx].0.x;
        for item in &wire[v_idx..=n] {
            rotated.push((Point2::new(item.0.x + offset, item.0.y), item.1));
        }
        for item in &wire[1..=v_idx] {
            rotated.push((Point2::new(item.0.x + offset + period, item.0.y), item.1));
        }
    } else {
        // Case 2: find a forward crossing segment `wire[i].p < p_cut < wire[i+1].p`.
        let cross_idx = (0..n)
            .find(|&i| wire[i].0.x < p_cut && wire[i + 1].0.x > p_cut)
            .or_else(|| {
                (0..n).find(|&i| (wire[i].0.x - p_cut) * (wire[i + 1].0.x - p_cut) < 0.0)
            })?;
        let (a_pq, a_pt) = wire[cross_idx];
        let (b_pq, b_pt) = wire[cross_idx + 1];
        let denom = b_pq.x - a_pq.x;
        if denom.abs() <= 1e-12 * period {
            return None;
        }
        let alpha = ((p_cut - a_pq.x) / denom).clamp(0.0, 1.0);
        let q_cross = a_pq.y + alpha * (b_pq.y - a_pq.y);
        let pt_cross = a_pt + (b_pt - a_pt) * alpha;
        let offset = p_seam - p_cut;

        rotated.push((Point2::new(p_seam, q_cross), pt_cross));
        for item in &wire[(cross_idx + 1)..=n] {
            rotated.push((Point2::new(item.0.x + offset, item.0.y), item.1));
        }
        for item in &wire[1..=cross_idx] {
            rotated.push((Point2::new(item.0.x + offset + period, item.0.y), item.1));
        }
        rotated.push((Point2::new(p_seam + period, q_cross), pt_cross));
    }

    // Verify the rotated wire stays strictly within `[p_seam, p_seam + period]` (no
    // multi-crossing S-wobble across the seam) and clamp tiny floating-point drift.
    let bound_tol = 1e-5 * period;
    for (pq, _) in &mut rotated {
        if pq.x < p_seam - bound_tol || pq.x > p_seam + period + bound_tol {
            return None;
        }
        pq.x = pq.x.clamp(p_seam, p_seam + period);
    }
    if let Some(first) = rotated.first_mut() {
        first.0.x = p_seam;
    }
    if let Some(last) = rotated.last_mut() {
        last.0.x = p_seam + period;
    }

    Some(rotated)
}

fn subdivide_seam_q<S: ParametricSurface3D>(
    surface: &S,
    u_periodic: bool,
    p_seam: f64,
    q_lo: f64,
    q_hi: f64,
    tol: f64,
) -> Vec<f64> {
    struct SeamCtx<'a, S> {
        surface: &'a S,
        u_periodic: bool,
        p_seam: f64,
        tol2: f64,
    }

    fn recurse<S: ParametricSurface3D>(
        ctx: &SeamCtx<'_, S>,
        a: (f64, Point3),
        b: (f64, Point3),
        depth: usize,
        out: &mut Vec<f64>,
    ) {
        if depth >= 8 || (b.0 - a.0).abs() <= 1e-6 {
            return;
        }
        let qm = 0.5 * (a.0 + b.0);
        let pm = eval_periodic_surface(ctx.surface, ctx.u_periodic, ctx.p_seam, qm);
        let ab = b.1 - a.1;
        let ab_len2 = ab.dot(ab);
        let dist2 = if ab_len2 > 1e-24 {
            let t = ((pm - a.1).dot(ab) / ab_len2).clamp(0.0, 1.0);
            let proj = a.1 + ab * t;
            pm.distance2(proj)
        } else {
            pm.distance2(a.1)
        };
        if dist2 > ctx.tol2 {
            recurse(ctx, a, (qm, pm), depth + 1, out);
            out.push(qm);
            recurse(ctx, (qm, pm), b, depth + 1, out);
        }
    }

    let ctx = SeamCtx {
        surface,
        u_periodic,
        p_seam,
        tol2: tol * tol,
    };
    let mut interior = Vec::new();
    let pa = eval_periodic_surface(surface, u_periodic, p_seam, q_lo);
    let pb = eval_periodic_surface(surface, u_periodic, p_seam, q_hi);
    recurse(&ctx, (q_lo, pa), (q_hi, pb), 0, &mut interior);
    interior
}

#[inline]
fn eval_periodic_surface<S: ParametricSurface3D>(
    surface: &S,
    u_periodic: bool,
    p: f64,
    q: f64,
) -> Point3 {
    let uv = pq_to_uv(Point2::new(p, q), u_periodic);
    surface.evaluate(uv.x, uv.y)
}

#[inline]
fn uv_to_pq((u, v): (f64, f64), u_periodic: bool) -> (f64, f64) {
    if u_periodic { (u, v) } else { (v, u) }
}

#[inline]
fn pq_to_uv(pq: Point2, u_periodic: bool) -> Point2 {
    if u_periodic {
        pq
    } else {
        Point2::new(pq.y, pq.x)
    }
}

fn axis_bounds(wire: &[(Point2, Point3)], periodic_axis: bool) -> Option<(f64, f64)> {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for &(pq, _) in wire {
        let val = if periodic_axis { pq.x } else { pq.y };
        if !val.is_finite() {
            return None;
        }
        lo = lo.min(val);
        hi = hi.max(val);
    }
    (lo.is_finite() && hi.is_finite()).then_some((lo, hi))
}

fn mean_q(wire: &[(Point2, Point3)]) -> f64 {
    let n = wire.len().saturating_sub(1);
    if n == 0 {
        return 0.0;
    }
    let sum: f64 = wire[..n].iter().map(|(pq, _)| pq.y).sum();
    sum / (n as f64)
}

fn push_uv_pt(uvs: &mut Vec<Point2>, pts: &mut Vec<Point3>, uv: Point2, pt: Point3) {
    if uvs.last().is_none_or(|prev| prev.distance(uv) > 1e-9) {
        uvs.push(uv);
        pts.push(pt);
    }
}

fn close_uv_loop(uvs: &mut Vec<Point2>, pts: &mut Vec<Point3>) {
    if let (Some(&first_uv), Some(&first_pt), Some(&last_uv)) =
        (uvs.first(), pts.first(), uvs.last())
    {
        if last_uv.distance(first_uv) > 1e-9 {
            uvs.push(first_uv);
            pts.push(first_pt);
        } else if let (Some(lu), Some(lp)) = (uvs.last_mut(), pts.last_mut()) {
            *lu = first_uv;
            *lp = first_pt;
        }
    }
}

fn signed_uv_area(uvs: &[Point2]) -> f64 {
    let n = uvs.len();
    if n < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..(n - 1) {
        let p = uvs[i];
        let q = uvs[i + 1];
        sum += p.x * q.y - q.x * p.y;
    }
    0.5 * sum
}
