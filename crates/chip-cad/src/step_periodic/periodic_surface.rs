use std::ops::Bound;

use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, Curve3D, InnerSpace, MetricSpace, ParameterBoundary2D, ParameterDivision1D,
    ParameterDivision2D, ParameterRange, ParametricCurve, ParametricSurface, ParametricSurface3D,
    Point2, Point3, SearchNearestParameter, SearchParameter, SearchParameterHint2D, Surface,
    SurfaceParameter, Vector3,
};
use monstertruck_meshing::prelude::PolylineCurve;

use super::bounded_surface::{
    BoundedDivisionSurface, MAX_AXIS_DIVS, MAX_TOTAL_GRID_POINTS, SMALL_PART_PERIODIC_CELL_BUDGET,
    SMALL_PART_PERIODIC_MAX_AXIS_DIVS, SMALL_PART_PERIODIC_MAX_GRID_POINTS,
    bounded_surface_division_with_limits, is_high_knot_spline, sanitize_periodic_division_range,
};
use super::unwrap_chart::PeriodicAxisHint;
use super::{polyline_parameter_division, unwrap_near_periodic, wrap_periodic_axis};

/// Wrapper around a closed/periodic STEP `BsplineSurface` or `NurbsSurface` that
/// reports its geometric U/V periods to `monstertruck-meshing`, wraps evaluations
/// modulo those periods, and provides reliable multi-start periodic UV projection.
#[derive(Clone, Debug)]
pub(super) struct PeriodicStepSurface {
    inner: Surface,
    u_range: (f64, f64),
    v_range: (f64, f64),
    u_period: Option<f64>,
    v_period: Option<f64>,
    prefer_fast_adaptive_division: bool,
}

impl PeriodicStepSurface {
    /// Returns `Some(PeriodicStepSurface)` only when `surface` is a `BsplineSurface`
    /// or `NurbsSurface` that is geometrically closed in U and/or V.
    pub(super) fn try_from_surface(surface: &Surface) -> Option<Self> {
        if !matches!(
            surface,
            Surface::BsplineSurface(_) | Surface::NurbsSurface(_)
        ) {
            return None;
        }
        let (Some((u0, u1)), Some((v0, v1))) = surface.try_range_tuple() else {
            return None;
        };
        if !u0.is_finite()
            || !u1.is_finite()
            || !v0.is_finite()
            || !v1.is_finite()
            || u1 <= u0 + 1e-9
            || v1 <= v0 + 1e-9
        {
            return None;
        }

        let diam_upper_bound = control_net_diameter_bound(surface);
        if diam_upper_bound.is_some_and(|bound| bound <= 1e-5) {
            return None;
        }

        let u_closed = is_axis_closed(surface, (u0, u1), (v0, v1), true, diam_upper_bound);
        let v_closed = is_axis_closed(surface, (u0, u1), (v0, v1), false, diam_upper_bound);
        if !u_closed && !v_closed {
            return None;
        }

        Some(Self {
            inner: surface.clone(),
            u_range: (u0, u1),
            v_range: (v0, v1),
            u_period: u_closed.then_some(u1 - u0),
            v_period: v_closed.then_some(v1 - v0),
            prefer_fast_adaptive_division: false,
        })
    }

    #[inline]
    pub(super) fn with_fast_adaptive_division(mut self, enabled: bool) -> Self {
        self.prefer_fast_adaptive_division = enabled;
        self
    }

    #[inline]
    fn wrap_uv(&self, u: f64, v: f64) -> (f64, f64) {
        (
            wrap_periodic_axis(u, self.u_range.0, self.u_period, Some(self.u_range)),
            wrap_periodic_axis(v, self.v_range.0, self.v_period, Some(self.v_range)),
        )
    }

    fn damped_gauss_newton(
        &self,
        point: Point3,
        start: (f64, f64),
        trials: usize,
    ) -> (f64, f64, f64) {
        let (mut u, mut v) = self.wrap_uv(start.0, start.1);
        let mut best_d2 = self.inner.evaluate(u, v).distance2(point);
        let max_iters = trials.clamp(16, 80);

        for _ in 0..max_iters {
            if best_d2 <= 1e-22 {
                break;
            }
            let r = self.inner.evaluate(u, v) - point;
            let su = self.inner.derivative_u(u, v);
            let sv = self.inner.derivative_v(u, v);

            // Normal equations J^T J delta = -J^T r with Levenberg-Marquardt damping.
            let a00 = su.dot(su);
            let a01 = su.dot(sv);
            let a11 = sv.dot(sv);
            let b0 = -r.dot(su);
            let b1 = -r.dot(sv);

            let scale = (a00 + a11).max(1e-12);
            let damp = 1e-9 * scale;
            let d00 = a00 + damp;
            let d11 = a11 + damp;
            let det = d00 * d11 - a01 * a01;
            if !det.is_finite() || det.abs() <= 1e-24 {
                break;
            }

            let mut du = (d11 * b0 - a01 * b1) / det;
            let mut dv = (-a01 * b0 + d00 * b1) / det;
            if !du.is_finite() || !dv.is_finite() {
                break;
            }

            // Cap single-step jump to 25% of the domain span so Newton stays local.
            let max_du = 0.25 * (self.u_range.1 - self.u_range.0);
            let max_dv = 0.25 * (self.v_range.1 - self.v_range.0);
            let ratio = (du.abs() / max_du).max(dv.abs() / max_dv);
            if ratio > 1.0 {
                du /= ratio;
                dv /= ratio;
            }

            if du.abs() < 1e-13 && dv.abs() < 1e-13 {
                break;
            }

            let mut alpha = 1.0_f64;
            let mut accepted = false;
            while alpha >= 1.0 / 64.0 {
                let (cu, cv) = self.wrap_uv(u + alpha * du, v + alpha * dv);
                let cand_d2 = self.inner.evaluate(cu, cv).distance2(point);
                if cand_d2.is_finite() && cand_d2 < best_d2 {
                    u = cu;
                    v = cv;
                    best_d2 = cand_d2;
                    accepted = true;
                    break;
                }
                alpha *= 0.5;
            }
            if !accepted {
                break;
            }
        }

        (u, v, best_d2)
    }

    fn global_project(&self, point: Point3, trials: usize) -> (f64, f64, f64) {
        const NU: usize = 20;
        const NV: usize = 24;
        let (u0, u1) = self.u_range;
        let (v0, v1) = self.v_range;

        // Avoid duplicating the seam at u1 / v1 when that axis is periodic.
        let u_steps = if self.u_period.is_some() { NU } else { NU + 1 };
        let v_steps = if self.v_period.is_some() { NV } else { NV + 1 };

        let mut top: [(f64, f64, f64); 4] = [(u0, v0, f64::INFINITY); 4];
        for iu in 0..u_steps {
            let u = u0 + (u1 - u0) * (iu as f64 / NU as f64);
            for iv in 0..v_steps {
                let v = v0 + (v1 - v0) * (iv as f64 / NV as f64);
                let d2 = self.inner.evaluate(u, v).distance2(point);
                if d2.is_finite() && d2 < top[3].2 {
                    top[3] = (u, v, d2);
                    top.sort_by(|a, b| a.2.total_cmp(&b.2));
                }
            }
        }

        let mut best = (u0, v0, f64::INFINITY);
        for &(su, sv, _) in &top {
            let cand = self.damped_gauss_newton(point, (su, sv), trials);
            if cand.2 < best.2 {
                best = cand;
            }
        }
        best
    }

    fn project_with_hint(
        &self,
        point: Point3,
        hint: SearchParameterHint2D,
        trials: usize,
        strict_tol: Option<f64>,
    ) -> Option<(f64, f64)> {
        let hint_uv = match hint {
            SearchParameterHint2D::Parameter(hu, hv) if hu.is_finite() && hv.is_finite() => {
                Some((hu, hv))
            }
            SearchParameterHint2D::Range((ua, ub), (va, vb)) => {
                Some((0.5 * (ua + ub), 0.5 * (va + vb)))
            }
            _ => None,
        };

        let accept_hint_d2 = 1e-8_f64;
        let (u, v, d2) = if let Some((hu, hv)) = hint_uv {
            let cand = self.damped_gauss_newton(point, (hu, hv), trials);
            if cand.2 <= accept_hint_d2 {
                cand
            } else {
                let glob = self.global_project(point, trials);
                if glob.2 < cand.2 { glob } else { cand }
            }
        } else {
            self.global_project(point, trials)
        };

        if !u.is_finite() || !v.is_finite() || !d2.is_finite() {
            return None;
        }
        if let Some(tol) = strict_tol
            && d2 > tol * tol
        {
            return None;
        }

        let (out_u, out_v) = if let Some((hu, hv)) = hint_uv {
            (
                unwrap_near_periodic(u, hu, self.u_period),
                unwrap_near_periodic(v, hv, self.v_period),
            )
        } else {
            (u, v)
        };

        Some((out_u, out_v))
    }
}

/// Computes a mathematically sound upper bound on the surface diameter over its valid
/// evaluation domain using the convex-hull property of B-spline and positive-weight NURBS
/// control nets. Returns `None` if any control point is non-finite or any NURBS weight is `<= 0`.
fn control_net_diameter_bound(surface: &Surface) -> Option<f64> {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut min_z = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    let mut max_z = f64::NEG_INFINITY;
    let mut count = 0usize;

    let mut extend = |x: f64, y: f64, z: f64| -> bool {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return false;
        }
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        min_z = min_z.min(z);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
        max_z = max_z.max(z);
        count += 1;
        true
    };

    match surface {
        Surface::BsplineSurface(bsp) => {
            for row in bsp.control_points() {
                for pt in row {
                    if !extend(pt.x, pt.y, pt.z) {
                        return None;
                    }
                }
            }
        }
        Surface::NurbsSurface(nurbs) => {
            for row in nurbs.control_points() {
                for v in row {
                    if !v.w.is_finite() || v.w <= 0.0 {
                        return None;
                    }
                    let inv_w = 1.0 / v.w;
                    if !extend(v.x * inv_w, v.y * inv_w, v.z * inv_w) {
                        return None;
                    }
                }
            }
        }
        _ => return None,
    }

    if count == 0 {
        return None;
    }
    let dx = max_x - min_x;
    let dy = max_y - min_y;
    let dz = max_z - min_z;
    let diag = (dx * dx + dy * dy + dz * dz).sqrt();
    // Slight cushion absorbs floating-point rounding during De Boor evaluation.
    diag.is_finite().then_some(diag * (1.0 + 1e-9))
}

fn is_axis_closed(
    surface: &Surface,
    (u0, u1): (f64, f64),
    (v0, v1): (f64, f64),
    check_u: bool,
    diam_upper_bound: Option<f64>,
) -> bool {
    let max_allowed_gap = diam_upper_bound.map(|bound| (1e-4 * bound).max(1e-5));

    // Sound O(1) fast-reject for open faces using the convex-hull diameter bound:
    // if the seam gap at any anchor (s = 0.0, 0.5, 1.0) already exceeds the largest
    // tolerance the full 17-sample check could ever allow, the axis cannot be closed.
    if let Some(limit) = max_allowed_gap {
        for s in [0.0_f64, 0.5_f64, 1.0_f64] {
            let (p0, p1) = if check_u {
                let v = v0 + (v1 - v0) * s;
                (surface.evaluate(u0, v), surface.evaluate(u1, v))
            } else {
                let u = u0 + (u1 - u0) * s;
                (surface.evaluate(u, v0), surface.evaluate(u, v1))
            };
            let gap = p0.distance(p1);
            if !gap.is_finite() || gap > limit {
                return false;
            }
        }
    }

    const SAMPLES: usize = 16;
    let mut max_seam_gap = 0.0_f64;
    let mut max_diameter = 0.0_f64;

    for i in 0..=SAMPLES {
        let s = i as f64 / SAMPLES as f64;
        let (p0, p1) = if check_u {
            let v = v0 + (v1 - v0) * s;
            (surface.evaluate(u0, v), surface.evaluate(u1, v))
        } else {
            let u = u0 + (u1 - u0) * s;
            (surface.evaluate(u, v0), surface.evaluate(u, v1))
        };
        let gap = p0.distance(p1);
        if !gap.is_finite() || max_allowed_gap.is_some_and(|limit| gap > limit) {
            return false;
        }
        let (p_q1, p_mid, p_q3) = if check_u {
            let v = v0 + (v1 - v0) * s;
            (
                surface.evaluate(u0 + 0.25 * (u1 - u0), v),
                surface.evaluate(u0 + 0.50 * (u1 - u0), v),
                surface.evaluate(u0 + 0.75 * (u1 - u0), v),
            )
        } else {
            let u = u0 + (u1 - u0) * s;
            (
                surface.evaluate(u, v0 + 0.25 * (v1 - v0)),
                surface.evaluate(u, v0 + 0.50 * (v1 - v0)),
                surface.evaluate(u, v0 + 0.75 * (v1 - v0)),
            )
        };
        let diam = p0
            .distance(p_q1)
            .max(p0.distance(p_mid))
            .max(p0.distance(p_q3));
        if !diam.is_finite() {
            return false;
        }
        max_seam_gap = max_seam_gap.max(gap);
        max_diameter = max_diameter.max(diam);
    }

    max_diameter > 1e-5 && max_seam_gap <= (1e-4 * max_diameter).max(1e-5)
}

impl PeriodicAxisHint for PeriodicStepSurface {
    #[inline]
    fn analytic_axial_unit_dir(&self) -> Option<Vector3> {
        None
    }
}

impl ParametricSurface for PeriodicStepSurface {
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, u: f64, v: f64) -> Point3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.evaluate(u, v)
    }

    #[inline]
    fn derivative_u(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_u(u, v)
    }

    #[inline]
    fn derivative_v(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_v(u, v)
    }

    #[inline]
    fn derivative_uu(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_uu(u, v)
    }

    #[inline]
    fn derivative_uv(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_uv(u, v)
    }

    #[inline]
    fn derivative_vv(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_vv(u, v)
    }

    #[inline]
    fn derivative_mn(&self, m: usize, n: usize, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.derivative_mn(m, n, u, v)
    }

    #[inline]
    fn parameter_range(&self) -> (ParameterRange, ParameterRange) {
        (
            (
                Bound::Included(self.u_range.0),
                Bound::Included(self.u_range.1),
            ),
            (
                Bound::Included(self.v_range.0),
                Bound::Included(self.v_range.1),
            ),
        )
    }

    #[inline]
    fn period_u(&self) -> Option<f64> {
        self.u_period
    }

    #[inline]
    fn period_v(&self) -> Option<f64> {
        self.v_period
    }
}

impl ParametricSurface3D for PeriodicStepSurface {
    #[inline]
    fn normal(&self, u: f64, v: f64) -> Vector3 {
        let (u, v) = self.wrap_uv(u, v);
        self.inner.normal(u, v)
    }
}

impl ParameterDivision2D for PeriodicStepSurface {
    #[inline]
    fn parameter_division(
        &self,
        range: ((f64, f64), (f64, f64)),
        tol: f64,
    ) -> (Vec<f64>, Vec<f64>) {
        let (clamped_range, was_clamped) = sanitize_periodic_division_range(
            range,
            self.u_range,
            self.v_range,
            self.u_period,
            self.v_period,
        );
        let force_direct =
            self.prefer_fast_adaptive_division || was_clamped || is_high_knot_spline(&self.inner);
        if force_direct {
            bounded_surface_division_with_limits(
                self,
                clamped_range,
                tol,
                true,
                SMALL_PART_PERIODIC_CELL_BUDGET,
                MAX_AXIS_DIVS,
                MAX_TOTAL_GRID_POINTS,
            )
        } else {
            bounded_surface_division_with_limits(
                self,
                clamped_range,
                tol,
                false,
                SMALL_PART_PERIODIC_CELL_BUDGET,
                SMALL_PART_PERIODIC_MAX_AXIS_DIVS,
                SMALL_PART_PERIODIC_MAX_GRID_POINTS,
            )
        }
    }
}

impl SearchParameter<SurfaceParameter> for PeriodicStepSurface {
    type Point = Point3;

    #[inline]
    fn search_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        self.project_with_hint(point, hint.into(), trials, Some(1e-4))
    }
}

impl SearchNearestParameter<SurfaceParameter> for PeriodicStepSurface {
    type Point = Point3;

    #[inline]
    fn search_nearest_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        self.project_with_hint(point, hint.into(), trials, None)
    }
}

/// Wrapper around a STEP edge curve or its already-tessellated shared 3D polyline
/// so `CompressedShell` delegates boundary projection directly to
/// `PolyBoundaryPiece::try_new` with continuous periodic UV unwrapping along each
/// loop while keeping exact vertex sharing with adjacent non-periodic faces.
#[derive(Clone, Debug)]
pub(super) enum PeriodicStepCurve {
    PreMeshed(PolylineCurve<Point3>),
    Exact(Curve3D),
}

impl ParametricCurve for PeriodicStepCurve {
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, t: f64) -> Point3 {
        match self {
            Self::PreMeshed(poly) => poly.evaluate(t),
            Self::Exact(curve) => curve.evaluate(t),
        }
    }

    #[inline]
    fn derivative(&self, t: f64) -> Vector3 {
        match self {
            Self::PreMeshed(poly) => poly.derivative(t),
            Self::Exact(curve) => curve.derivative(t),
        }
    }

    #[inline]
    fn derivative_2(&self, t: f64) -> Vector3 {
        match self {
            Self::PreMeshed(poly) => poly.derivative_2(t),
            Self::Exact(curve) => curve.derivative_2(t),
        }
    }

    #[inline]
    fn derivative_n(&self, n: usize, t: f64) -> Vector3 {
        match self {
            Self::PreMeshed(poly) => poly.derivative_n(n, t),
            Self::Exact(curve) => curve.derivative_n(n, t),
        }
    }

    #[inline]
    fn parameter_range(&self) -> ParameterRange {
        match self {
            Self::PreMeshed(poly) => poly.parameter_range(),
            Self::Exact(curve) => curve.parameter_range(),
        }
    }

    #[inline]
    fn period(&self) -> Option<f64> {
        match self {
            Self::PreMeshed(poly) => poly.period(),
            Self::Exact(curve) => curve.period(),
        }
    }
}

impl BoundedCurve for PeriodicStepCurve {}

impl ParameterDivision1D for PeriodicStepCurve {
    type Point = Point3;

    #[inline]
    fn parameter_division(&self, range: (f64, f64), tol: f64) -> (Vec<f64>, Vec<Point3>) {
        match self {
            Self::PreMeshed(poly) => polyline_parameter_division(poly),
            Self::Exact(curve) => curve.parameter_division(range, tol),
        }
    }
}

impl ParameterBoundary2D<Surface> for PeriodicStepCurve {
    #[inline]
    fn parameter_boundary_2d(&self, _surface: &Surface, _tolerance: f64) -> Option<Vec<Point2>> {
        // Defer to `PolyBoundaryPiece::try_new`, which projects the entire
        // concatenated 3D wire sequentially with continuous periodic hints.
        None
    }
}

impl ParameterBoundary2D<PeriodicStepSurface> for PeriodicStepCurve {
    #[inline]
    fn parameter_boundary_2d(
        &self,
        _surface: &PeriodicStepSurface,
        _tolerance: f64,
    ) -> Option<Vec<Point2>> {
        // Defer to `PolyBoundaryPiece::try_new`, which projects the entire
        // concatenated 3D wire sequentially with continuous periodic hints.
        None
    }
}

impl ParameterBoundary2D<BoundedDivisionSurface> for PeriodicStepCurve {
    #[inline]
    fn parameter_boundary_2d(
        &self,
        _surface: &BoundedDivisionSurface,
        _tolerance: f64,
    ) -> Option<Vec<Point2>> {
        // Defer to `PolyBoundaryPiece::try_new`, which projects the entire
        // concatenated 3D wire sequentially with continuous periodic hints.
        None
    }
}
