use std::ops::Bound;

use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, ParameterBoundary2D, ParameterDivision1D, ParameterDivision2D, ParameterRange,
    ParametricCurve, ParametricSurface, ParametricSurface3D, Point2, Point3,
    SearchNearestParameter, SearchParameter, SearchParameterHint2D, SurfaceParameter, Vector3,
};
use monstertruck_meshing::prelude::PolylineCurve;

use super::bounded_surface::{bounded_surface_division_with_budget, sanitize_division_range};
use super::{polyline_parameter_division, unwrap_near_periodic, wrap_periodic_axis};

/// Non-periodic single-chart view of an underlying periodic surface over an explicit
/// unwrapped UV rectangle `[u_min, u_max] × [v_min, v_max]`.
///
/// Wraps incoming `(u, v)` modulo the underlying surface's native periods before
/// evaluating `subs` / derivatives / `normal`, while reporting `period_u() == None`
/// and `period_v() == None` so `monstertruck-meshing` triangulates the exact 2D UV
/// domain directly without invoking periodic seam heuristics.
#[derive(Clone)]
pub(super) struct UnwrappedPeriodicSurface<S> {
    inner: S,
    u_range: (f64, f64),
    v_range: (f64, f64),
    inner_u_origin: f64,
    inner_v_origin: f64,
    inner_u_period: Option<f64>,
    inner_v_period: Option<f64>,
}

impl<S: ParametricSurface> UnwrappedPeriodicSurface<S> {
    pub(super) fn new(inner: S, u_range: (f64, f64), v_range: (f64, f64)) -> Self {
        let (native_u, native_v) = inner.try_range_tuple();
        let inner_u_origin = native_u.map(|(lo, _)| lo).unwrap_or(0.0);
        let inner_v_origin = native_v.map(|(lo, _)| lo).unwrap_or(0.0);
        let inner_u_period = inner.period_u();
        let inner_v_period = inner.period_v();
        Self {
            inner,
            u_range,
            v_range,
            inner_u_origin,
            inner_v_origin,
            inner_u_period,
            inner_v_period,
        }
    }

    #[inline]
    fn map_uv(&self, u: f64, v: f64) -> (f64, f64) {
        (
            wrap_periodic_axis(u, self.inner_u_origin, self.inner_u_period, None),
            wrap_periodic_axis(v, self.inner_v_origin, self.inner_v_period, None),
        )
    }

    #[inline]
    fn lift_uv(&self, u: f64, v: f64) -> (f64, f64) {
        let u_mid = 0.5 * (self.u_range.0 + self.u_range.1);
        let v_mid = 0.5 * (self.v_range.0 + self.v_range.1);
        (
            unwrap_near_periodic(u, u_mid, self.inner_u_period),
            unwrap_near_periodic(v, v_mid, self.inner_v_period),
        )
    }

    #[inline]
    fn map_hint(&self, hint: SearchParameterHint2D) -> SearchParameterHint2D {
        match hint {
            SearchParameterHint2D::Parameter(hu, hv) => {
                let (mu, mv) = self.map_uv(hu, hv);
                SearchParameterHint2D::Parameter(mu, mv)
            }
            _ => SearchParameterHint2D::None,
        }
    }
}

impl<S: ParametricSurface<Point = Point3, Vector = Vector3>> ParametricSurface
    for UnwrappedPeriodicSurface<S>
{
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, u: f64, v: f64) -> Point3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.evaluate(mu, mv)
    }

    #[inline]
    fn derivative_u(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_u(mu, mv)
    }

    #[inline]
    fn derivative_v(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_v(mu, mv)
    }

    #[inline]
    fn derivative_uu(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_uu(mu, mv)
    }

    #[inline]
    fn derivative_uv(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_uv(mu, mv)
    }

    #[inline]
    fn derivative_vv(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_vv(mu, mv)
    }

    #[inline]
    fn derivative_mn(&self, m: usize, n: usize, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.derivative_mn(m, n, mu, mv)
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
        None
    }

    #[inline]
    fn period_v(&self) -> Option<f64> {
        None
    }
}

impl<S: ParametricSurface3D> ParametricSurface3D for UnwrappedPeriodicSurface<S> {
    #[inline]
    fn normal(&self, u: f64, v: f64) -> Vector3 {
        let (mu, mv) = self.map_uv(u, v);
        self.inner.normal(mu, mv)
    }
}

impl<S: ParametricSurface<Point = Point3, Vector = Vector3>> ParameterDivision2D
    for UnwrappedPeriodicSurface<S>
{
    #[inline]
    fn parameter_division(
        &self,
        range: ((f64, f64), (f64, f64)),
        tol: f64,
    ) -> (Vec<f64>, Vec<f64>) {
        let domain = if self.u_range.0.is_finite()
            && self.u_range.1.is_finite()
            && self.v_range.0.is_finite()
            && self.v_range.1.is_finite()
            && self.u_range.1 > self.u_range.0
            && self.v_range.1 > self.v_range.0
        {
            Some((self.u_range, self.v_range))
        } else {
            None
        };
        let Some((clamped_range, was_clamped)) = sanitize_division_range(range, domain) else {
            return (
                vec![self.u_range.0, self.u_range.1],
                vec![self.v_range.0, self.v_range.1],
            );
        };
        bounded_surface_division_with_budget(self, clamped_range, tol, was_clamped)
    }
}

impl<S> SearchParameter<SurfaceParameter> for UnwrappedPeriodicSurface<S>
where
    S: ParametricSurface<Point = Point3, Vector = Vector3>
        + SearchParameter<SurfaceParameter, Point = Point3>,
{
    type Point = Point3;

    #[inline]
    fn search_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        let mapped_hint = self.map_hint(hint.into());
        self.inner
            .search_parameter(point, mapped_hint, trials)
            .map(|(u, v)| self.lift_uv(u, v))
    }
}

impl<S> SearchNearestParameter<SurfaceParameter> for UnwrappedPeriodicSurface<S>
where
    S: ParametricSurface<Point = Point3, Vector = Vector3>
        + SearchNearestParameter<SurfaceParameter, Point = Point3>,
{
    type Point = Point3;

    #[inline]
    fn search_nearest_parameter<H: Into<SearchParameterHint2D>>(
        &self,
        point: Point3,
        hint: H,
        trials: usize,
    ) -> Option<(f64, f64)> {
        let mapped_hint = self.map_hint(hint.into());
        self.inner
            .search_nearest_parameter(point, mapped_hint, trials)
            .map(|(u, v)| self.lift_uv(u, v))
    }
}

/// Synthetic closed boundary loop pairing an exact 2D UV polyline with its 1-to-1
/// shared 3D vertex polyline for [`UnwrappedPeriodicSurface`] tessellation.
#[derive(Clone, Debug)]
pub(super) struct UnwrappedUvEdge {
    pub(super) polyline: PolylineCurve<Point3>,
    pub(super) uvs: Vec<Point2>,
}

impl ParametricCurve for UnwrappedUvEdge {
    type Point = Point3;
    type Vector = Vector3;

    #[inline]
    fn evaluate(&self, t: f64) -> Point3 {
        self.polyline.evaluate(t)
    }

    #[inline]
    fn derivative(&self, t: f64) -> Vector3 {
        self.polyline.derivative(t)
    }

    #[inline]
    fn derivative_2(&self, t: f64) -> Vector3 {
        self.polyline.derivative_2(t)
    }

    #[inline]
    fn derivative_n(&self, n: usize, t: f64) -> Vector3 {
        self.polyline.derivative_n(n, t)
    }

    #[inline]
    fn parameter_range(&self) -> ParameterRange {
        self.polyline.parameter_range()
    }

    #[inline]
    fn period(&self) -> Option<f64> {
        self.polyline.period()
    }
}

impl BoundedCurve for UnwrappedUvEdge {}

impl ParameterDivision1D for UnwrappedUvEdge {
    type Point = Point3;

    #[inline]
    fn parameter_division(&self, _range: (f64, f64), _tol: f64) -> (Vec<f64>, Vec<Point3>) {
        polyline_parameter_division(&self.polyline)
    }
}

impl<S: ParametricSurface> ParameterBoundary2D<UnwrappedPeriodicSurface<S>> for UnwrappedUvEdge {
    #[inline]
    fn parameter_boundary_2d(
        &self,
        _surface: &UnwrappedPeriodicSurface<S>,
        _tolerance: f64,
    ) -> Option<Vec<Point2>> {
        Some(self.uvs.clone())
    }
}
