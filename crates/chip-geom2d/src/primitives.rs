//! Pure 2D geometric predicates and distance helpers (`circumcircle_through_three_points`,
//! `point_in_triangle_2d`, segment distance queries).

use chip_math::{DVec2, closest_point_on_segment_2d};

/// Computes `(center, radius, ccw)` of the 2D circle passing through `a -> m -> b`.
pub fn circumcircle_through_three_points(
    a: DVec2,
    m: DVec2,
    b: DVec2,
) -> Option<(DVec2, f64, bool)> {
    let d1 = m - a;
    let d2 = b - m;
    let cross = d1.x * d2.y - d1.y * d2.x;
    if cross.abs() <= 1e-9 {
        return None;
    }

    let ax = a.x;
    let ay = a.y;
    let bx = m.x - ax;
    let by = m.y - ay;
    let cx = b.x - ax;
    let cy = b.y - ay;

    let denom = 2.0 * (bx * cy - by * cx);
    if denom.abs() <= 1e-11 {
        return None;
    }
    let b2 = bx * bx + by * by;
    let c2 = cx * cx + cy * cy;
    let ux = (cy * b2 - by * c2) / denom;
    let uy = (bx * c2 - cx * b2) / denom;
    let center = DVec2::new(ax + ux, ay + uy);
    let radius = center.distance(a);
    let ccw = cross > 0.0;
    Some((center, radius, ccw))
}

/// Exact `f64` 2D point-in-triangle test (orientation-independent, inclusive of edges within `1e-10`).
#[inline]
pub fn point_in_triangle_2d(p: DVec2, a: DVec2, b: DVec2, c: DVec2) -> bool {
    let area2 = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area2.abs() <= 1e-14 {
        return false;
    }
    let inv = 1.0 / area2;
    let w0 = ((b.x - p.x) * (c.y - p.y) - (b.y - p.y) * (c.x - p.x)) * inv;
    let w1 = ((c.x - p.x) * (a.y - p.y) - (c.y - p.y) * (a.x - p.x)) * inv;
    let w2 = 1.0 - w0 - w1;
    w0 >= -1e-10 && w1 >= -1e-10 && w2 >= -1e-10
}

/// Exact squared Euclidean distance from 2D point `p` to 2D segment `(a, b)`.
#[inline]
pub fn point_to_segment_dist_sq_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    p.distance_squared(closest_point_on_segment_2d(p, a, b))
}

/// Exact Euclidean distance from 2D point `p` to 2D segment `(a, b)`.
#[inline]
pub fn point_to_segment_dist_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    p.distance(closest_point_on_segment_2d(p, a, b))
}

/// Exact minimum 2D distance between segments `(p0, p1)` and `(q0, q1)`, returning
/// `(distance, u_on_q)` where `q0.lerp(q1, u_on_q)` achieves the minimum distance.
pub fn segment_to_segment_dist_2d(p0: DVec2, p1: DVec2, q0: DVec2, q1: DVec2) -> (f64, f64) {
    let dp = p1 - p0;
    let dq = q1 - q0;
    let denom = dp.x * dq.y - dp.y * dq.x;
    if denom.abs() > 1e-12 {
        let r = q0 - p0;
        let t = (r.x * dq.y - r.y * dq.x) / denom;
        let u = (r.x * dp.y - r.y * dp.x) / denom;
        if (-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u) {
            return (0.0, u.clamp(0.0, 1.0));
        }
    }

    let mut best_d = f64::INFINITY;
    let mut best_u = 0.0;

    // 1. Endpoints of `p` projected onto `q`
    let q_len2 = dq.length_squared();
    for &ep in &[p0, p1] {
        let u = if q_len2 <= 1e-18 {
            0.0
        } else {
            ((ep - q0).dot(dq) / q_len2).clamp(0.0, 1.0)
        };
        let d = ep.distance(q0 + dq * u);
        if d < best_d {
            best_d = d;
            best_u = u;
        }
    }

    // 2. Endpoints of `q` projected onto `p`
    let p_len2 = dp.length_squared();
    for &(eq, u_fixed) in &[(q0, 0.0), (q1, 1.0)] {
        let t = if p_len2 <= 1e-18 {
            0.0
        } else {
            ((eq - p0).dot(dp) / p_len2).clamp(0.0, 1.0)
        };
        let d = eq.distance(p0 + dp * t);
        if d < best_d {
            best_d = d;
            best_u = u_fixed;
        }
    }

    (best_d, best_u)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_math::approx_eq;

    use super::*;

    #[test]
    fn circumcircle_triangle_and_segment_helpers_are_accurate() {
        let (cc, cr, ccw) = circumcircle_through_three_points(
            DVec2::new(10.0, 0.0),
            DVec2::new(0.0, 10.0),
            DVec2::new(-10.0, 0.0),
        )
        .unwrap();
        assert!(cc.distance(DVec2::ZERO) < 1e-12);
        assert!(approx_eq(cr, 10.0, 1e-12));
        assert!(ccw);

        assert!(point_in_triangle_2d(
            DVec2::new(1.0, 1.0),
            DVec2::ZERO,
            DVec2::new(4.0, 0.0),
            DVec2::new(0.0, 4.0)
        ));
        assert!(!point_in_triangle_2d(
            DVec2::new(3.0, 3.0),
            DVec2::ZERO,
            DVec2::new(4.0, 0.0),
            DVec2::new(0.0, 4.0)
        ));
        assert!(approx_eq(
            point_to_segment_dist_2d(DVec2::new(5.0, 3.0), DVec2::ZERO, DVec2::new(10.0, 0.0)),
            3.0,
            1e-12
        ));
        let (d, u) = segment_to_segment_dist_2d(
            DVec2::new(0.0, 0.0),
            DVec2::new(10.0, 0.0),
            DVec2::new(5.0, -2.0),
            DVec2::new(5.0, 2.0),
        );
        assert!(approx_eq(d, 0.0, 1e-12));
        assert!(approx_eq(u, 0.5, 1e-12));
    }
}
