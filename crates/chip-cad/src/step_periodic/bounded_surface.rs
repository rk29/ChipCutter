//! Bounded surface parameter division and out-of-domain UV/trim sanitization wrappers
//! around `monstertruck` STEP surfaces, edge curves, and exact 2D trim boundaries.
//!
//! Guards `monstertruck-meshing`'s `spade` CDT triangulator against three pathological
//! B-spline/NURBS failure modes observed on real-world multi-hundred-megabyte STEP
//! assemblies:
//! 1. Unbounded tensor-product subdivision (`algo::surface::parameter_division`'s
//!    `1 << 23` cell budget emitting `362 × 16,385` = 5.93M grid points on one face).
//! 2. Corrupted out-of-domain trim/projection ranges (`u_min = -1590.14` on `[0, 1]`).
//! 3. Diverged Newton steps (`v_min = -3.967e16` on `[0, 1]`) leaking into `PolyBoundary`
//!    and hanging `spade`'s `robust::incircleadapt` for tens of minutes.

use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, Curve3D, ExactParameterBoundary2D, InnerSpace, MetricSpace, ParameterBoundary2D,
    ParameterDivision1D, ParameterDivision2D, ParameterRange, ParametricCurve, ParametricSurface,
    ParametricSurface3D, Point2, Point3, SearchNearestParameter, SearchParameter,
    SearchParameterHint2D, StepParameterCurve, Surface, SurfaceParameter, Vector3, algo,
};
use monstertruck_meshing::prelude::ExactTrimBoundary2D;

use super::unwrap_chart::PeriodicAxisHint;

/// Maximum number of parameter sample points emitted along a single surface axis
/// (64 intervals per axis).
pub(super) const MAX_AXIS_DIVS: usize = 65;

/// Maximum total surface interior grid points (`udiv.len() * vdiv.len()`) passed into
/// `monstertruck-meshing` for any single face.
pub(super) const MAX_TOTAL_GRID_POINTS: usize = 2_500;

/// Absolute magnitude ceiling above which any surface UV coordinate is treated as
/// diverged/corrupted and rejected.
pub(super) const MAX_SAFE_UV_COORD: f64 = 1e6;

/// Maximum number of parameter samples allowed on any single 3D or 2D boundary curve.
pub(super) const MAX_CURVE_DIVS: usize = 2_048;

/// B-spline / NURBS knot-vector length above which we bypass `monstertruck`'s
/// tensor-product divider and run [`bounded_adaptive_surface_division`] directly.
const HIGH_KNOT_COUNT_THRESHOLD: usize = 64;

/// Tight cell budget used when delegating well-behaved small B-splines to
/// `monstertruck`'s `algo::surface::parameter_division_with_budget` for bit-for-bit
/// golden parity on small CAM parts before falling back to
/// [`bounded_adaptive_surface_division`].
const DELEGATED_DIVISION_CELL_BUDGET: u64 = 2_048;

/// Bounded cell/axis/grid budgets for closed periodic NURBS sweeps on small single-part
/// CAM models (`<= 2,500` STEP faces, sane unclamped range, `<= 64` knots) that require
/// full-turn curvature fidelity for 3-axis drop-cutter gouge verification while remaining
/// strictly bounded (~500x below `monstertruck`'s `1 << 23` cell budget).
pub(super) const SMALL_PART_PERIODIC_CELL_BUDGET: u64 = 16_384;
pub(super) const SMALL_PART_PERIODIC_MAX_AXIS_DIVS: usize = 129;
pub(super) const SMALL_PART_PERIODIC_MAX_GRID_POINTS: usize = 8_192;

/// Maximum 3D residual (in file units) allowed when accepting a clamped out-of-domain
/// `search_nearest_parameter` fallback on a finite-domain B-spline/NURBS surface.
const MAX_CLAMPED_NEAREST_DIST: f64 = 1e-3;

/// Parameter-space UV rectangle `((u_min, u_max), (v_min, v_max))`.
pub(super) type UvRange = ((f64, f64), (f64, f64));

/// Computes the allowed UV overshoot margin beyond a hard finite `[lo, hi]` knot domain.
#[inline]
pub(super) fn domain_margin(lo: f64, hi: f64) -> f64 {
    let span = hi - lo;
    if span.is_finite() && span > 0.0 {
        (span * 0.25).max(1.0)
    } else {
        1.0
    }
}

/// Returns the hard finite `[u0, u1] × [v0, v1]` knot domain for `BsplineSurface` and
/// `NurbsSurface` surfaces, or `None` for analytic/sweep surfaces whose `try_range_tuple`
/// is only a nominal unit square (e.g. infinite STEP `Plane` or unbounded `ExtrusionSurface`).
pub(super) fn hard_finite_domain(surface: &Surface) -> Option<UvRange> {
    if !matches!(
        surface,
        Surface::BsplineSurface(_) | Surface::NurbsSurface(_)
    ) {
        return None;
    }
    match surface.try_range_tuple() {
        (Some((u0, u1)), Some((v0, v1)))
            if u0.is_finite()
                && u1.is_finite()
                && v0.is_finite()
                && v1.is_finite()
                && u1 > u0
                && v1 > v0 =>
        {
            Some(((u0, u1), (v0, v1)))
        }
        _ => None,
    }
}

/// Returns `true` when `(u, v)` is finite, within `±MAX_SAFE_UV_COORD`, and (when
/// `finite_domain` is `Some`) within the generous margin around the surface's hard
/// finite knot domain.
#[inline]
pub(super) fn is_safe_uv(u: f64, v: f64, finite_domain: Option<UvRange>) -> bool {
    if !u.is_finite()
        || !v.is_finite()
        || u.abs() > MAX_SAFE_UV_COORD
        || v.abs() > MAX_SAFE_UV_COORD
    {
        return false;
    }
    if let Some(((u0, u1), (v0, v1))) = finite_domain {
        let u_margin = domain_margin(u0, u1);
        let v_margin = domain_margin(v0, v1);
        if u < u0 - u_margin || u > u1 + u_margin || v < v0 - v_margin || v > v1 + v_margin {
            return false;
        }
    }
    true
}

/// Sanitizes an incoming `((ru0, ru1), (rv0, rv1))` parameter-division range against
/// `MAX_SAFE_UV_COORD` and `finite_domain`.
///
/// Returns `Some((sanitized_range, was_clamped))` when a safe finite range is available,
/// or `None` when the range is corrupted and no `finite_domain` exists to recover from.
pub(super) fn sanitize_division_range(
    range: UvRange,
    finite_domain: Option<UvRange>,
) -> Option<(UvRange, bool)> {
    let ((mut ru0, mut ru1), (mut rv0, mut rv1)) = range;
    let bad_u = !ru0.is_finite()
        || !ru1.is_finite()
        || ru0.abs() > MAX_SAFE_UV_COORD
        || ru1.abs() > MAX_SAFE_UV_COORD
        || (ru1 - ru0).abs() > MAX_SAFE_UV_COORD;
    let bad_v = !rv0.is_finite()
        || !rv1.is_finite()
        || rv0.abs() > MAX_SAFE_UV_COORD
        || rv1.abs() > MAX_SAFE_UV_COORD
        || (rv1 - rv0).abs() > MAX_SAFE_UV_COORD;

    let mut was_clamped = bad_u || bad_v;
    if bad_u || bad_v {
        let ((u0, u1), (v0, v1)) = finite_domain?;
        if bad_u {
            ru0 = u0;
            ru1 = u1;
        }
        if bad_v {
            rv0 = v0;
            rv1 = v1;
        }
    }

    if ru0 > ru1 {
        std::mem::swap(&mut ru0, &mut ru1);
    }
    if rv0 > rv1 {
        std::mem::swap(&mut rv0, &mut rv1);
    }

    if let Some(((u0, u1), (v0, v1))) = finite_domain {
        const BOUND_EPS: f64 = 1e-6;
        if ru0 < u0 - BOUND_EPS
            || ru1 > u1 + BOUND_EPS
            || rv0 < v0 - BOUND_EPS
            || rv1 > v1 + BOUND_EPS
        {
            was_clamped = true;
        }
        ru0 = ru0.clamp(u0, u1);
        ru1 = ru1.clamp(u0, u1);
        rv0 = rv0.clamp(v0, v1);
        rv1 = rv1.clamp(v0, v1);
        if ru0 > ru1 {
            std::mem::swap(&mut ru0, &mut ru1);
        }
        if rv0 > rv1 {
            std::mem::swap(&mut rv0, &mut rv1);
        }
    }

    Some((((ru0, ru1), (rv0, rv1)), was_clamped))
}

/// Sanitizes a parameter-division range for a surface that may be periodic along U and/or V.
///
/// Non-periodic axes are clamped to their finite `[lo, hi]` range; periodic axes keep
/// valid shifted intervals (e.g. `[-π, π]`) while collapsing absurd spans (`> 2 × period`
/// or `> MAX_SAFE_UV_COORD`) back to the nominal `[lo, hi]` period range.
pub(super) fn sanitize_periodic_division_range(
    range: UvRange,
    u_range: (f64, f64),
    v_range: (f64, f64),
    u_period: Option<f64>,
    v_period: Option<f64>,
) -> (UvRange, bool) {
    let sanitize_axis =
        |r: (f64, f64), dom: (f64, f64), period: Option<f64>| -> ((f64, f64), bool) {
            let (mut a, mut b) = r;
            let bad = !a.is_finite()
                || !b.is_finite()
                || a.abs() > MAX_SAFE_UV_COORD
                || b.abs() > MAX_SAFE_UV_COORD
                || (b - a).abs() > MAX_SAFE_UV_COORD;
            if bad {
                return (dom, true);
            }
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            match period {
                Some(p) if p.is_finite() && p > 0.0 => {
                    if b - a > 2.0 * p + 1e-6 {
                        (dom, true)
                    } else {
                        ((a, b), false)
                    }
                }
                _ => {
                    const BOUND_EPS: f64 = 1e-6;
                    let clamped = a < dom.0 - BOUND_EPS || b > dom.1 + BOUND_EPS;
                    let ca = a.clamp(dom.0, dom.1);
                    let cb = b.clamp(dom.0, dom.1);
                    ((ca.min(cb), ca.max(cb)), clamped)
                }
            }
        };

    let (ur, cu) = sanitize_axis(range.0, u_range, u_period);
    let (vr, cv) = sanitize_axis(range.1, v_range, v_period);
    ((ur, vr), cu || cv)
}

#[inline]
fn minimal_fallback_division(range: ((f64, f64), (f64, f64))) -> (Vec<f64>, Vec<f64>) {
    let safe_pair = |(a, b): (f64, f64)| -> Vec<f64> {
        if a.is_finite()
            && b.is_finite()
            && a.abs() <= MAX_SAFE_UV_COORD
            && b.abs() <= MAX_SAFE_UV_COORD
        {
            if a <= b { vec![a, b] } else { vec![b, a] }
        } else {
            vec![0.0, 1.0]
        }
    };
    (safe_pair(range.0), safe_pair(range.1))
}

/// Uniformly downsamples a monotonic parameter slice to `target_len` elements while
/// preserving the exact first and last endpoints and strict monotonicity.
fn downsample_axis(divs: &mut Vec<f64>, target_len: usize) {
    let n = divs.len();
    if n <= target_len || target_len < 2 {
        return;
    }
    let last_src = n - 1;
    let last_dst = target_len - 1;
    let mut out = Vec::with_capacity(target_len);
    for i in 0..target_len {
        let idx = if i == last_dst {
            last_src
        } else {
            (i * last_src) / last_dst
        };
        out.push(divs[idx]);
    }
    *divs = out;
}

/// Enforces `udiv.len() <= max_axis_divs`, `vdiv.len() <= max_axis_divs`, and
/// `udiv.len() * vdiv.len() <= max_total_points` by uniformly thinning the denser axis
/// while always preserving the exact first and last endpoints and monotonicity.
pub(super) fn downsample_divisions_to_budget(
    udiv: &mut Vec<f64>,
    vdiv: &mut Vec<f64>,
    max_axis_divs: usize,
    max_total_points: usize,
) {
    let max_axis = max_axis_divs.max(2);
    let budget = max_total_points.max(4);

    let mut target_u = udiv.len().min(max_axis);
    let mut target_v = vdiv.len().min(max_axis);

    if target_u.saturating_mul(target_v) > budget {
        if target_u >= target_v {
            let needed_u = budget / target_v.max(1);
            if needed_u >= target_v {
                target_u = needed_u.max(2);
            } else {
                let side = (budget as f64).sqrt().floor() as usize;
                target_u = side.clamp(2, target_u);
                target_v = (budget / target_u).clamp(2, target_v);
            }
        } else {
            let needed_v = budget / target_u.max(1);
            if needed_v >= target_u {
                target_v = needed_v.max(2);
            } else {
                let side = (budget as f64).sqrt().floor() as usize;
                target_v = side.clamp(2, target_v);
                target_u = (budget / target_v).clamp(2, target_u);
            }
        }

        while target_u.saturating_mul(target_v) > budget && (target_u > 2 || target_v > 2) {
            if target_u >= target_v && target_u > 2 {
                target_u -= 1;
            } else if target_v > 2 {
                target_v -= 1;
            }
        }
    }

    if udiv.len() > target_u {
        downsample_axis(udiv, target_u);
    }
    if vdiv.len() > target_v {
        downsample_axis(vdiv, target_v);
    }
}

/// Uniformly downsamples a `(params, pts)` 1D curve division to at most `max_divs` points,
/// preserving exact start and end elements.
fn downsample_curve_division<P: Copy>(params: &mut Vec<f64>, pts: &mut Vec<P>, max_divs: usize) {
    let n = params.len().min(pts.len());
    let target = max_divs.max(2);
    if n <= target {
        return;
    }
    let last_src = n - 1;
    let last_dst = target - 1;
    let mut out_params = Vec::with_capacity(target);
    let mut out_pts = Vec::with_capacity(target);
    for i in 0..target {
        let idx = if i == last_dst {
            last_src
        } else {
            (i * last_src) / last_dst
        };
        out_params.push(params[idx]);
        out_pts.push(pts[idx]);
    }
    *params = out_params;
    *pts = out_pts;
}

/// Uniformly downsamples a 2D UV polyline to at most `max_divs` points, preserving exact
/// start and end points.
fn downsample_point2_vec(pts: &mut Vec<Point2>, max_divs: usize) {
    let n = pts.len();
    let target = max_divs.max(2);
    if n <= target {
        return;
    }
    let last_src = n - 1;
    let last_dst = target - 1;
    let mut out = Vec::with_capacity(target);
    for i in 0..target {
        let idx = if i == last_dst {
            last_src
        } else {
            (i * last_src) / last_dst
        };
        out.push(pts[idx]);
    }
    *pts = out;
}

#[inline]
fn point_to_segment_dist2(p: Point3, a: Point3, b: Point3) -> f64 {
    let ab = b - a;
    let ap = p - a;
    let ab2 = ab.dot(ab);
    if !ab2.is_finite() || ab2 <= 1e-24 {
        return ap.dot(ap);
    }
    let t = (ap.dot(ab) / ab2).clamp(0.0, 1.0);
    let proj = a + ab * t;
    p.distance2(proj)
}

struct AxisSampleNode {
    param: f64,
    pts: Vec<Point3>,
}

/// Adaptively bisects one parameter axis `[lo, hi]` against chord deviation measured across
/// `cross_probes`, strictly bounded to `<= max_divs` sample points and `O(max_divs)` surface
/// evaluations.
fn refine_axis_adaptive(
    lo: f64,
    hi: f64,
    cross_probes: &[f64],
    eval_fn: impl Fn(f64, f64) -> Point3,
    tol: f64,
    max_divs: usize,
) -> Vec<f64> {
    let max_divs = max_divs.max(2);
    if !lo.is_finite() || !hi.is_finite() || (hi - lo).abs() <= 1e-12 || cross_probes.is_empty() {
        return vec![lo, hi];
    }

    let tol_eff = if tol.is_finite() && tol > 1e-6 {
        tol
    } else {
        1e-3
    };
    // A triangulated quad cell accumulates chord sagitta from both U and V axes
    // (`err_2d <= err_u + err_v`), so budget each axis to half the surface tolerance.
    let axis_tol = 0.5 * tol_eff;
    let tol2 = axis_tol * axis_tol;
    let min_span = 1e-12 * (hi - lo).abs().max(1.0);

    let sample_at = |t: f64| -> AxisSampleNode {
        let pts = cross_probes.iter().map(|&c| eval_fn(t, c)).collect();
        AxisSampleNode { param: t, pts }
    };

    let n_lo = sample_at(lo);
    let n_hi = sample_at(hi);

    // Probe 0.25, 0.50, 0.75 before seeding so straight/ruled axes stay at 2 endpoints while
    // S-curves (inflection at 0.50) and closed loops (n_lo == n_hi) are never missed.
    let q1 = lo + 0.25 * (hi - lo);
    let mid = lo + 0.50 * (hi - lo);
    let q3 = lo + 0.75 * (hi - lo);
    let n_q1 = sample_at(q1);
    let n_mid = sample_at(mid);
    let n_q3 = sample_at(q3);

    let initial_err2 = [&n_q1, &n_mid, &n_q3]
        .iter()
        .flat_map(|node| {
            node.pts
                .iter()
                .zip(n_lo.pts.iter().zip(&n_hi.pts))
                .map(|(&pm, (&pa, &pb))| point_to_segment_dist2(pm, pa, pb))
        })
        .filter(|e2| e2.is_finite())
        .fold(0.0_f64, f64::max);

    if initial_err2 <= tol2 {
        return vec![lo, hi];
    }

    let mut nodes = if max_divs >= 5 {
        vec![n_lo, n_q1, n_mid, n_q3, n_hi]
    } else if max_divs >= 3 {
        vec![n_lo, n_mid, n_hi]
    } else {
        return vec![lo, hi];
    };

    const MAX_REFINEMENT_PASSES: usize = 8;
    for _ in 0..MAX_REFINEMENT_PASSES {
        let remaining = max_divs.saturating_sub(nodes.len());
        if remaining == 0 {
            break;
        }

        let mut candidates: Vec<(usize, f64, AxisSampleNode)> = Vec::new();
        for i in 0..(nodes.len() - 1) {
            let a = nodes[i].param;
            let b = nodes[i + 1].param;
            if (b - a).abs() <= min_span {
                continue;
            }
            let m = 0.5 * (a + b);
            let m_node = sample_at(m);
            let max_err2 = m_node
                .pts
                .iter()
                .zip(nodes[i].pts.iter().zip(&nodes[i + 1].pts))
                .map(|(&pm, (&pa, &pb))| point_to_segment_dist2(pm, pa, pb))
                .filter(|e2| e2.is_finite())
                .fold(0.0_f64, f64::max);
            if max_err2 > tol2 {
                candidates.push((i, max_err2, m_node));
            }
        }

        if candidates.is_empty() {
            break;
        }

        if candidates.len() > remaining {
            candidates.sort_by(|lhs, rhs| rhs.1.total_cmp(&lhs.1).then_with(|| lhs.0.cmp(&rhs.0)));
            candidates.truncate(remaining);
            candidates.sort_by_key(|(idx, _, _)| *idx);
        }

        let mut next_nodes = Vec::with_capacity(nodes.len() + candidates.len());
        let mut cand_iter = candidates.into_iter().peekable();
        for (i, node) in nodes.into_iter().enumerate() {
            next_nodes.push(node);
            if cand_iter.peek().is_some_and(|(idx, _, _)| *idx == i)
                && let Some((_, _, mid_node)) = cand_iter.next()
            {
                next_nodes.push(mid_node);
            }
        }
        nodes = next_nodes;
    }

    nodes.into_iter().map(|n| n.param).collect()
}

/// Builds a strictly bounded adaptive `(udiv, vdiv)` grid for `surface` over `clamped_range`
/// in `O(max_axis_divs)` surface evaluations, guaranteeing `udiv.len() <= max_axis_divs`,
/// `vdiv.len() <= max_axis_divs`, and `udiv.len() * vdiv.len() <= max_total_points`.
pub(super) fn bounded_adaptive_surface_division<S>(
    surface: &S,
    clamped_range: ((f64, f64), (f64, f64)),
    tol: f64,
    max_axis_divs: usize,
    max_total_points: usize,
) -> (Vec<f64>, Vec<f64>)
where
    S: ParametricSurface<Point = Point3, Vector = Vector3>,
{
    let ((u0, u1), (v0, v1)) = clamped_range;
    if !u0.is_finite() || !u1.is_finite() || !v0.is_finite() || !v1.is_finite() {
        return minimal_fallback_division(clamped_range);
    }

    let v_probes = if (v1 - v0).abs() <= 1e-12 {
        vec![v0]
    } else {
        vec![
            v0,
            v0 + 0.25 * (v1 - v0),
            v0 + 0.50 * (v1 - v0),
            v0 + 0.75 * (v1 - v0),
            v1,
        ]
    };

    let mut udiv = refine_axis_adaptive(
        u0,
        u1,
        &v_probes,
        |u, v| surface.evaluate(u, v),
        tol,
        max_axis_divs,
    );

    let u_probes: Vec<f64> = if (u1 - u0).abs() <= 1e-12 || udiv.len() < 2 {
        vec![u0]
    } else if udiv.len() <= 5 {
        udiv.clone()
    } else {
        let last = udiv.len() - 1;
        vec![
            udiv[0],
            udiv[last / 4],
            udiv[last / 2],
            udiv[(3 * last) / 4],
            udiv[last],
        ]
    };

    let mut vdiv = refine_axis_adaptive(
        v0,
        v1,
        &u_probes,
        |v, u| surface.evaluate(u, v),
        tol,
        max_axis_divs,
    );

    downsample_divisions_to_budget(&mut udiv, &mut vdiv, max_axis_divs, max_total_points);
    (udiv, vdiv)
}

/// Runs a budgeted `monstertruck` division with automatic fallback to
/// [`bounded_adaptive_surface_division`] and strict [`downsample_divisions_to_budget`] capping.
///
/// Used by both [`BoundedDivisionSurface`] and periodic surface wrappers so normal small
/// faces preserve exact `monstertruck` divisions while pathological faces finish in `< 5 ms`.
pub(super) fn bounded_surface_division_with_budget<S>(
    surface: &S,
    clamped_range: UvRange,
    tol: f64,
    force_direct_adaptive: bool,
) -> (Vec<f64>, Vec<f64>)
where
    S: ParametricSurface<Point = Point3, Vector = Vector3>,
{
    bounded_surface_division_with_limits(
        surface,
        clamped_range,
        tol,
        force_direct_adaptive,
        DELEGATED_DIVISION_CELL_BUDGET,
        MAX_AXIS_DIVS,
        MAX_TOTAL_GRID_POINTS,
    )
}

/// Generalized budgeted surface divider allowing small-part closed periodic NURBS sweeps to
/// use a modestly higher (still strictly bounded) cell/grid cap than large assemblies.
pub(super) fn bounded_surface_division_with_limits<S>(
    surface: &S,
    clamped_range: UvRange,
    tol: f64,
    force_direct_adaptive: bool,
    cell_budget: u64,
    max_axis_divs: usize,
    max_total_points: usize,
) -> (Vec<f64>, Vec<f64>)
where
    S: ParametricSurface<Point = Point3, Vector = Vector3>,
{
    let use_direct = force_direct_adaptive || !tol.is_finite() || tol <= 1e-5;
    let (mut udiv, mut vdiv) = if use_direct {
        bounded_adaptive_surface_division(
            surface,
            clamped_range,
            tol,
            max_axis_divs,
            max_total_points,
        )
    } else {
        let budgeted =
            algo::surface::parameter_division_with_budget(surface, clamped_range, tol, cell_budget);
        if budgeted.truncated && (budgeted.division.0.len() < 5 || budgeted.division.1.len() < 5) {
            bounded_adaptive_surface_division(
                surface,
                clamped_range,
                tol,
                max_axis_divs,
                max_total_points,
            )
        } else {
            budgeted.division
        }
    };

    downsample_divisions_to_budget(&mut udiv, &mut vdiv, max_axis_divs, max_total_points);
    (udiv, vdiv)
}

#[inline]
fn is_bspline_or_nurbs(surface: &Surface) -> bool {
    matches!(
        surface,
        Surface::BsplineSurface(_) | Surface::NurbsSurface(_)
    )
}

#[inline]
pub(super) fn is_high_knot_spline(surface: &Surface) -> bool {
    match surface {
        Surface::BsplineSurface(bsp) => {
            bsp.knot_vector_u().len() > HIGH_KNOT_COUNT_THRESHOLD
                || bsp.knot_vector_v().len() > HIGH_KNOT_COUNT_THRESHOLD
        }
        Surface::NurbsSurface(nurbs) => {
            nurbs.knot_vector_u().len() > HIGH_KNOT_COUNT_THRESHOLD
                || nurbs.knot_vector_v().len() > HIGH_KNOT_COUNT_THRESHOLD
        }
        _ => false,
    }
}

/// Wrapper around a STEP [`Surface`] enforcing bounded `ParameterDivision2D` budgets and
/// out-of-domain UV sanitization on projection queries so no pathological B-spline or
/// diverged Newton step can exhaust RAM or stall `spade` CDT.
#[derive(Clone, Debug)]
pub(super) struct BoundedDivisionSurface {
    pub(super) inner: Surface,
    pub(super) finite_domain: Option<((f64, f64), (f64, f64))>,
    prefer_fast_adaptive_division: bool,
}

impl BoundedDivisionSurface {
    pub(super) fn new(inner: Surface) -> Self {
        let finite_domain = hard_finite_domain(&inner);
        Self {
            inner,
            finite_domain,
            prefer_fast_adaptive_division: false,
        }
    }

    #[inline]
    pub(super) fn with_fast_adaptive_division(mut self, enabled: bool) -> Self {
        self.prefer_fast_adaptive_division = enabled;
        self
    }

    #[inline]
    pub(super) fn finite_domain(&self) -> Option<((f64, f64), (f64, f64))> {
        self.finite_domain
    }

    #[inline]
    fn sanitize_exact_uv(&self, u: f64, v: f64) -> Option<(f64, f64)> {
        is_safe_uv(u, v, self.finite_domain).then_some((u, v))
    }

    fn sanitize_nearest_uv(&self, point: Point3, u: f64, v: f64) -> Option<(f64, f64)> {
        if !u.is_finite()
            || !v.is_finite()
            || u.abs() > MAX_SAFE_UV_COORD
            || v.abs() > MAX_SAFE_UV_COORD
        {
            return None;
        }
        if let Some(((u0, u1), (v0, v1))) = self.finite_domain {
            let u_margin = domain_margin(u0, u1);
            let v_margin = domain_margin(v0, v1);
            if u < u0 - u_margin || u > u1 + u_margin || v < v0 - v_margin || v > v1 + v_margin {
                let cu = u.clamp(u0, u1);
                let cv = v.clamp(v0, v1);
                let p_clamped = self.inner.evaluate(cu, cv);
                let dist = p_clamped.distance(point);
                if dist.is_finite() && dist <= MAX_CLAMPED_NEAREST_DIST {
                    return Some((cu, cv));
                }
                return None;
            }
        }
        Some((u, v))
    }
}

impl PeriodicAxisHint for BoundedDivisionSurface {
    #[inline]
    fn analytic_axial_unit_dir(&self) -> Option<Vector3> {
        self.inner.analytic_axial_unit_dir()
    }
}

impl ParametricSurface for BoundedDivisionSurface {
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, u: f64, v: f64) -> Point3 {
        // Reject wildly out-of-domain UV queries (e.g. `v = -3.967e16` during
        // `monstertruck-meshing`'s `verified_footpoint` Newton loop) so an internal
        // B-spline boundary clamp cannot masquerade as a converged footpoint.
        if !is_safe_uv(u, v, self.finite_domain) {
            return Point3::new(f64::NAN, f64::NAN, f64::NAN);
        }
        self.inner.evaluate(u, v)
    }

    #[inline]
    fn derivative_u(&self, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_u(u, v)
    }

    #[inline]
    fn derivative_v(&self, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_v(u, v)
    }

    #[inline]
    fn derivative_uu(&self, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_uu(u, v)
    }

    #[inline]
    fn derivative_uv(&self, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_uv(u, v)
    }

    #[inline]
    fn derivative_vv(&self, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_vv(u, v)
    }

    #[inline]
    fn derivative_mn(&self, m: usize, n: usize, u: f64, v: f64) -> Vector3 {
        self.inner.derivative_mn(m, n, u, v)
    }

    #[inline]
    fn parameter_range(&self) -> (ParameterRange, ParameterRange) {
        self.inner.parameter_range()
    }

    #[inline]
    fn period_u(&self) -> Option<f64> {
        self.inner.period_u()
    }

    #[inline]
    fn period_v(&self) -> Option<f64> {
        self.inner.period_v()
    }
}

impl ParametricSurface3D for BoundedDivisionSurface {
    #[inline]
    fn normal(&self, u: f64, v: f64) -> Vector3 {
        self.inner.normal(u, v)
    }
}

impl SearchParameter<SurfaceParameter> for BoundedDivisionSurface {
    type Point = Point3;

    #[inline]
    fn search_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        let (u, v) = self.inner.search_parameter(point, hint, trials)?;
        self.sanitize_exact_uv(u, v)
    }
}

impl SearchNearestParameter<SurfaceParameter> for BoundedDivisionSurface {
    type Point = Point3;

    #[inline]
    fn search_nearest_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        let (u, v) = self.inner.search_nearest_parameter(point, hint, trials)?;
        self.sanitize_nearest_uv(point, u, v)
    }
}

impl ParameterDivision2D for BoundedDivisionSurface {
    fn parameter_division(
        &self,
        range: ((f64, f64), (f64, f64)),
        tol: f64,
    ) -> (Vec<f64>, Vec<f64>) {
        let Some((clamped_range, was_clamped)) = sanitize_division_range(range, self.finite_domain)
        else {
            return minimal_fallback_division(range);
        };

        if is_bspline_or_nurbs(&self.inner) {
            let force_direct = self.prefer_fast_adaptive_division
                || was_clamped
                || is_high_knot_spline(&self.inner);
            bounded_surface_division_with_budget(&self.inner, clamped_range, tol, force_direct)
        } else {
            let (mut udiv, mut vdiv) = self.inner.parameter_division(clamped_range, tol);
            downsample_divisions_to_budget(
                &mut udiv,
                &mut vdiv,
                MAX_AXIS_DIVS,
                MAX_TOTAL_GRID_POINTS,
            );
            (udiv, vdiv)
        }
    }
}

/// Wrapper around [`Curve3D`] that caps pathological 1D curve tessellations and validates
/// exact 2D boundary curves against [`BoundedDivisionSurface`]'s finite UV domain.
#[derive(Clone, Debug)]
pub(super) struct BoundedStepCurve(pub(super) Curve3D);

impl ParametricCurve for BoundedStepCurve {
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, t: f64) -> Point3 {
        self.0.evaluate(t)
    }

    #[inline]
    fn derivative(&self, t: f64) -> Vector3 {
        self.0.derivative(t)
    }

    #[inline]
    fn derivative_2(&self, t: f64) -> Vector3 {
        self.0.derivative_2(t)
    }

    #[inline]
    fn derivative_n(&self, n: usize, t: f64) -> Vector3 {
        self.0.derivative_n(n, t)
    }

    #[inline]
    fn parameter_range(&self) -> ParameterRange {
        self.0.parameter_range()
    }

    #[inline]
    fn period(&self) -> Option<f64> {
        self.0.period()
    }
}

impl BoundedCurve for BoundedStepCurve {}

impl ParameterDivision1D for BoundedStepCurve {
    type Point = Point3;

    fn try_parameter_division(
        &self,
        range: (f64, f64),
        tol: f64,
    ) -> Option<(Vec<f64>, Vec<Point3>)> {
        let (mut params, mut pts) = self.0.try_parameter_division(range, tol)?;
        if pts.len() > MAX_CURVE_DIVS {
            downsample_curve_division(&mut params, &mut pts, MAX_CURVE_DIVS);
        }
        Some((params, pts))
    }

    fn parameter_division(&self, range: (f64, f64), tol: f64) -> (Vec<f64>, Vec<Point3>) {
        let (mut params, mut pts) = self.0.parameter_division(range, tol);
        if pts.len() > MAX_CURVE_DIVS {
            downsample_curve_division(&mut params, &mut pts, MAX_CURVE_DIVS);
        }
        (params, pts)
    }
}

impl ParameterBoundary2D<BoundedDivisionSurface> for BoundedStepCurve {
    fn parameter_boundary_2d(
        &self,
        surface: &BoundedDivisionSurface,
        tolerance: f64,
    ) -> Option<Vec<Point2>> {
        let mut pts = self.0.parameter_boundary_2d(&surface.inner, tolerance)?;
        if pts.is_empty()
            || pts
                .iter()
                .any(|p| !is_safe_uv(p.x, p.y, surface.finite_domain))
        {
            return None;
        }
        if pts.len() > MAX_CURVE_DIVS {
            downsample_point2_vec(&mut pts, MAX_CURVE_DIVS);
        }
        Some(pts)
    }
}

fn is_step_parameter_curve_safe(
    curve: &StepParameterCurve,
    finite_domain: Option<((f64, f64), (f64, f64))>,
) -> bool {
    let (t0, t1) = curve.curve().range_tuple();
    if !t0.is_finite() || !t1.is_finite() {
        return false;
    }
    const SAMPLES: usize = 16;
    for i in 0..=SAMPLES {
        let s = i as f64 / SAMPLES as f64;
        let t = t0 + (t1 - t0) * s;
        let uv = curve.curve().evaluate(t);
        if !is_safe_uv(uv.x, uv.y, finite_domain) {
            return false;
        }
    }
    true
}

impl ExactParameterBoundary2D<BoundedDivisionSurface> for BoundedStepCurve {
    type BoundaryCurve = StepParameterCurve;

    fn exact_parameter_boundary_2d(
        &self,
        surface: &BoundedDivisionSurface,
    ) -> Option<Self::BoundaryCurve> {
        let boundary_curve = self.0.exact_parameter_boundary_2d(&surface.inner)?;
        is_step_parameter_curve_safe(&boundary_curve, surface.finite_domain)
            .then_some(boundary_curve)
    }
}

/// Wrapper around an [`ExactTrimBoundary2D`] trim curve that rejects non-finite,
/// astronomical (`|u|, |v| > MAX_SAFE_UV_COORD`), or wildly out-of-domain UV trim
/// curves so `monstertruck-meshing` falls back cleanly to 3D projection.
#[derive(Clone, Debug)]
pub(super) struct SanitizedTrimCurve<T> {
    inner: T,
    valid_domain: Option<((f64, f64), (f64, f64))>,
}

impl<T> SanitizedTrimCurve<T> {
    #[inline]
    pub(super) fn new(inner: T, valid_domain: Option<((f64, f64), (f64, f64))>) -> Self {
        Self {
            inner,
            valid_domain,
        }
    }
}

impl<T: ExactTrimBoundary2D> ExactTrimBoundary2D for SanitizedTrimCurve<T> {
    fn exact_trim_boundary_2d(&self, tolerance: f64) -> Vec<Point2> {
        let mut pts = self.inner.exact_trim_boundary_2d(tolerance);
        if pts.iter().any(|p| !is_safe_uv(p.x, p.y, self.valid_domain)) {
            return Vec::new();
        }
        if pts.len() > MAX_CURVE_DIVS {
            downsample_point2_vec(&mut pts, MAX_CURVE_DIVS);
        }
        pts
    }

    fn project_boundary_point(&self, point: Point3, hint: Option<f64>) -> Option<(f64, Point2)> {
        let (t, uv) = self.inner.project_boundary_point(point, hint)?;
        if !t.is_finite() || !is_safe_uv(uv.x, uv.y, self.valid_domain) {
            return None;
        }
        Some((t, uv))
    }
}
