use monstertruck_io::step::load::step_geometry::{
    BoundedCurve, Concat, Curve3D, Cut, InnerSpace, Invertible, MetricSpace, ParametricCurve,
    Point3, Surface,
};
use monstertruck_topology::compress::CompressedTrimmedShell;

/// Trims open and closed `BsplineCurve` / `NurbsCurve` edges in `trimmed` to their
/// topological `edge_start` / `edge_end` vertices whenever `monstertruck-io` left the
/// underlying STEP `BOUNDED_CURVE` untrimmed past the vertex endpoints.
pub(crate) fn trim_bounded_step_edges<T>(
    trimmed: &mut CompressedTrimmedShell<Point3, Curve3D, Surface, T>,
    unit_scale: f64,
) {
    // Already-matching endpoint tolerance (~0.1 µm in mm) and maximum allowed snap
    // distance (~0.05 mm) to confirm a vertex actually lies on the curve.
    let match_tol = (1e-4 / unit_scale).max(1e-6);
    let max_snap_tol = (0.05 / unit_scale).max(1e-3);
    let early_accept_d2 = (match_tol * 0.25).powi(2);

    for edge in &mut trimmed.edges {
        let (v0_idx, v1_idx) = edge.vertices;
        if v0_idx == v1_idx {
            continue;
        }
        let (Some(&v_start), Some(&v_end)) =
            (trimmed.vertices.get(v0_idx), trimmed.vertices.get(v1_idx))
        else {
            continue;
        };
        if v_start.distance(v_end) <= match_tol {
            continue;
        }

        if !matches!(
            edge.curve,
            Curve3D::BsplineCurve(_) | Curve3D::NurbsCurve(_)
        ) {
            continue;
        }

        let front = edge.curve.front();
        let back = edge.curve.back();
        let front_dist = front.distance(v_start);
        let back_dist = back.distance(v_end);
        if front_dist <= match_tol && back_dist <= match_tol {
            continue;
        }

        let (t0, t1) = edge.curve.range_tuple();
        let span = t1 - t0;
        if !span.is_finite() || span <= 1e-12 {
            continue;
        }
        let end_eps = span * 1e-9;

        // Closed B-spline / NURBS curves (`front == back`):
        // `monstertruck-io` already applied `same_sense` via `curve.invert()`, so
        // forward traversal `v_start -> v_end` ALWAYS moves in increasing `t`
        // (wrapping modulo `t1 - t0` across the seam if needed). Pinning vertices on
        // the closed seam prevents `find_closest_curve_param` from snapping `v_end` to
        // `t0` and taking the complementary 270° arc.
        if front.distance(back) <= match_tol {
            let (t_start, d_start) = if front_dist <= match_tol {
                (t0, front_dist)
            } else {
                let Some(found) = find_closest_curve_param(&edge.curve, v_start, early_accept_d2)
                else {
                    continue;
                };
                found
            };
            let (t_end, d_end) = if back_dist <= match_tol {
                (t1, back_dist)
            } else {
                let Some(found) = find_closest_curve_param(&edge.curve, v_end, early_accept_d2)
                else {
                    continue;
                };
                found
            };

            if d_start > max_snap_tol || d_end > max_snap_tol {
                continue;
            }

            if t_start < t_end - span * 1e-7 {
                if t_start > t0 + end_eps {
                    edge.curve = edge.curve.cut(t_start);
                }
                if t_end < t1 - end_eps {
                    let _ = edge.curve.cut(t_end);
                }
            } else if t_start > t_end + span * 1e-7 {
                if t_start >= t1 - end_eps {
                    if t_end < t1 - end_eps {
                        let _ = edge.curve.cut(t_end);
                    }
                } else if t_end <= t0 + end_eps {
                    if t_start > t0 + end_eps {
                        edge.curve = edge.curve.cut(t_start);
                    }
                } else {
                    // Arc wraps across the closed seam `t1 -> t0`: split into
                    // `tail = [t_start .. t1]` and `head = [t0 .. t_end]`, translate
                    // `head`'s knots by `+(t1 - t0)`, and concatenate `tail + head`.
                    let mut head = edge.curve.clone();
                    let _ = head.cut(t_end);
                    let mut tail_src = edge.curve.clone();
                    let tail = tail_src.cut(t_start);
                    let shift = tail.range_tuple().1 - head.range_tuple().0;
                    match (tail, head) {
                        (Curve3D::BsplineCurve(t_bsp), Curve3D::BsplineCurve(mut h_bsp)) => {
                            h_bsp.knot_translate(shift);
                            if let Ok(combined) = t_bsp.try_concat(&h_bsp) {
                                edge.curve = Curve3D::BsplineCurve(combined);
                            }
                        }
                        (Curve3D::NurbsCurve(t_nurbs), Curve3D::NurbsCurve(mut h_nurbs)) => {
                            h_nurbs.knot_translate(shift);
                            if let Ok(combined) = t_nurbs.try_concat(&h_nurbs) {
                                edge.curve = Curve3D::NurbsCurve(combined);
                            }
                        }
                        _ => {}
                    }
                }
            }
            continue;
        }

        let Some((t_start, d_start)) =
            find_closest_curve_param(&edge.curve, v_start, early_accept_d2)
        else {
            continue;
        };
        let Some((t_end, d_end)) = find_closest_curve_param(&edge.curve, v_end, early_accept_d2)
        else {
            continue;
        };

        if d_start > max_snap_tol || d_end > max_snap_tol {
            continue;
        }

        if (t_end - t_start).abs() <= span * 1e-7 {
            continue;
        }

        let (lo, hi, reversed) = if t_start <= t_end {
            (t_start, t_end, false)
        } else {
            (t_end, t_start, true)
        };

        if lo > t0 + end_eps {
            edge.curve = edge.curve.cut(lo);
        }
        if hi < t1 - end_eps {
            let _ = edge.curve.cut(hi);
        }
        if reversed {
            edge.curve.invert();
        }
    }
}

/// Finds the parameter `t` on `curve` minimizing `||curve(t) - target||` using
/// dense multi-start sampling followed by damped 1D Gauss-Newton + golden-section
/// fallback so high-degree curves never fail or fall into local minima.
fn find_closest_curve_param(
    curve: &Curve3D,
    target: Point3,
    early_accept_d2: f64,
) -> Option<(f64, f64)> {
    let (t0, t1) = curve.range_tuple();
    if !t0.is_finite() || !t1.is_finite() || t1 <= t0 {
        return None;
    }

    const SAMPLES: usize = 128;
    let mut samples = [(0.0_f64, f64::INFINITY); SAMPLES + 1];
    for (i, slot) in samples.iter_mut().enumerate() {
        let t = t0 + (t1 - t0) * (i as f64 / SAMPLES as f64);
        let d2 = curve.subs(t).distance2(target);
        *slot = (t, if d2.is_finite() { d2 } else { f64::INFINITY });
    }

    // Collect local minima indices (including domain endpoints).
    let mut seeds: Vec<(f64, f64)> = Vec::new();
    for i in 0..=SAMPLES {
        let d = samples[i].1;
        let left_ok = i == 0 || d <= samples[i - 1].1;
        let right_ok = i == SAMPLES || d <= samples[i + 1].1;
        if left_ok && right_ok && d.is_finite() {
            seeds.push(samples[i]);
        }
    }
    seeds.sort_by(|a, b| a.1.total_cmp(&b.1));
    seeds.truncate(4);

    let step = (t1 - t0) / SAMPLES as f64;
    let mut best_t = t0;
    let mut best_d2 = f64::INFINITY;

    for (seed_t, _) in seeds {
        let (t_gn, d2_gn) =
            refine_curve_param(curve, target, seed_t, t0, t1, step, early_accept_d2);
        if d2_gn < best_d2 {
            best_d2 = d2_gn;
            best_t = t_gn;
            if best_d2 <= early_accept_d2 {
                break;
            }
        }
    }

    best_d2.is_finite().then_some((best_t, best_d2.sqrt()))
}

fn refine_curve_param(
    curve: &Curve3D,
    target: Point3,
    seed_t: f64,
    t0: f64,
    t1: f64,
    bracket_half: f64,
    early_accept_d2: f64,
) -> (f64, f64) {
    let mut t = seed_t.clamp(t0, t1);
    let mut d2 = curve.subs(t).distance2(target);

    for _ in 0..24 {
        if d2 <= 1e-24 {
            break;
        }
        let diff = curve.subs(t) - target;
        let d1 = curve.der(t);
        let d2_vec = curve.der2(t);
        let grad = diff.dot(d1);
        let hess = d1.dot(d1) + diff.dot(d2_vec);
        let denom = if hess > 1e-12 {
            hess
        } else {
            d1.dot(d1).max(1e-12)
        };
        let delta = -grad / denom;
        if !delta.is_finite() || delta.abs() < 1e-13 {
            break;
        }

        let mut alpha = 1.0_f64;
        let mut accepted = false;
        while alpha >= 1.0 / 64.0 {
            let cand_t = (t + alpha * delta).clamp(t0, t1);
            let cand_d2 = curve.subs(cand_t).distance2(target);
            if cand_d2.is_finite() && cand_d2 < d2 {
                t = cand_t;
                d2 = cand_d2;
                accepted = true;
                break;
            }
            alpha *= 0.5;
        }
        if !accepted {
            break;
        }
    }

    if d2 <= early_accept_d2 {
        return (t, d2);
    }

    // Golden-section polish inside a tight bracket around `t` in case derivatives were flat.
    let mut a = (t - bracket_half).max(t0);
    let mut b = (t + bracket_half).min(t1);
    let phi = 0.618_033_988_749_894_9_f64;
    let mut c = b - phi * (b - a);
    let mut d = a + phi * (b - a);
    let mut fc = curve.subs(c).distance2(target);
    let mut fd = curve.subs(d).distance2(target);
    for _ in 0..32 {
        if (b - a).abs() <= 1e-12 * (t1 - t0).max(1.0) {
            break;
        }
        if fc < fd {
            b = d;
            d = c;
            fd = fc;
            c = b - phi * (b - a);
            fc = curve.subs(c).distance2(target);
        } else {
            a = c;
            c = d;
            fc = fd;
            d = a + phi * (b - a);
            fd = curve.subs(d).distance2(target);
        }
    }
    let mid = 0.5 * (a + b);
    let mid_d2 = curve.subs(mid).distance2(target);
    if mid_d2.is_finite() && mid_d2 < d2 {
        (mid, mid_d2)
    } else {
        (t, d2)
    }
}
