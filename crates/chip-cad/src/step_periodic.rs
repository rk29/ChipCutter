//! Workarounds for ISO 10303-21 STEP B-spline / NURBS edge trimming and periodic
//! (closed-seam) surface tessellation on top of `monstertruck`.
//!
//! Three gaps in `monstertruck 0.4` affect periodic and freeform STEP solids
//! (such as FreeCAD/OpenCASCADE cylinders, cones, revolutions, and helical sweeps):
//! 1. `EDGE_CURVE` parsing leaves `CurveAny::BoundedCurve` (`B_SPLINE_CURVE` /
//!    `RATIONAL_B_SPLINE_CURVE`) untrimmed when `edge_start` / `edge_end` lie in the
//!    interior of the curve domain (e.g., seam edges shortened by a Boolean union).
//! 2. `BsplineSurface` and `NurbsSurface` report `period_u() == None` and
//!    `period_v() == None` even when geometrically closed (`u_closed = .T.` /
//!    `v_closed = .T.`), causing seam-split boundary wires to collapse onto a single
//!    seam coordinate during UV projection and producing missing or inverted face
//!    tessellations.
//! 3. `CompressedTrimmedShell::robust_triangulation` corrupts seam-split boundary
//!    loops on natively periodic analytic/sweep surfaces (`CylindricalSurface`,
//!    `ConicalSurface`, `Sphere`, `ToroidalSurface`, `RevolutionSurface`, etc.):
//!    - `PolyBoundaryPiece::try_new_from_aligned_trimmed` resets its periodic UV
//!      hint to `None` at every edge boundary and projects onto unbounded 2D trim
//!      lines, causing seam-vertex collisions and half-circle reversal;
//!    - `PolyBoundaryPiece::try_new_from_trimmed` calls `orient_boundary_to_edge`,
//!      which returns early when `edge_front == edge_back` (every closed full-circle
//!      edge), leaving closed trim curves un-reversed whenever `face.orientation` is
//!      `false`. The resulting `4π`-wide or zero-area UV loop causes `PolyBoundary`
//!      to either fall back to the placeholder `[0, 2π] × [0, 1]` surface rectangle
//!      (overshooting axial bounds) or drop valid sleeves due to inverted winding.

use std::collections::HashMap;
use std::ops::Bound;

use monstertruck_io::step::load::{
    DirectionHolder, Table,
    step_geometry::{
        BoundedCurve, Concat, Curve3D, Cut, InnerSpace, Invertible, MetricSpace,
        ParameterBoundary2D, ParameterDivision1D, ParameterDivision2D, ParameterRange,
        ParametricCurve, ParametricSurface, ParametricSurface3D, Point2, Point3,
        SearchNearestParameter, SearchParameter, SearchParameterHint2D, Surface, SurfaceParameter,
        Vector3, algo,
    },
    step_p21::{ast::Name, tables::PlaceHolder},
};
use monstertruck_meshing::prelude::{
    ExactTrimBoundary2D, Parallelizable, PolygonMesh, PolylineCurve, RobustMeshableShape,
};
use monstertruck_topology::compress::{
    CompressedEdge, CompressedEdgeIndex, CompressedEdgeUse, CompressedFace, CompressedShell,
    CompressedTrimmedShell,
};

/// Sanitizes `AXIS2_PLACEMENT_3D` entries in `table` before `monstertruck-io` converts
/// them into 4×4 transforms.
///
/// `monstertruck-io 0.4.2` (`step/load/step_types/placement.rs`) checks only
/// `z.near(&Vector3::unit_x())` (`+X`) when `ref_direction` is omitted (`$`), so an
/// axis of `(-1, 0, 0)` picks `fallback = (+1, 0, 0)` and produces `NaN` basis vectors
/// (dropping the entire face). Likewise, an explicit `ref_direction` collinear with `axis`
/// degenerates to `NaN` when `axis` is anti-parallel to `+X`.
///
/// Injecting an explicit orthogonal `DirectionHolder` in sorted placement-ID order
/// guarantees deterministic, orthonormal frames for every placement.
pub(crate) fn sanitize_step_axis2_placements(table: &mut Table) {
    let mut placement_ids: Vec<u64> = table.axis2_placement_3d.keys().copied().collect();
    placement_ids.sort_unstable();

    let mut next_dir_id = table
        .direction
        .keys()
        .copied()
        .max()
        .unwrap_or(0)
        .saturating_add(1);

    for pid in placement_ids {
        let Some((axis_ph, ref_ph)) = table
            .axis2_placement_3d
            .get(&pid)
            .map(|p| (p.axis.clone(), p.ref_direction.clone()))
        else {
            continue;
        };

        let z = match &axis_ph {
            Some(ph) => match resolve_step_direction(ph, &table.direction) {
                Some(unit) => unit,
                None => continue,
            },
            None => Vector3::new(0.0, 0.0, 1.0),
        };

        let needs_synth = match &ref_ph {
            None => z.x.abs() > 0.99,
            Some(ph) => match resolve_step_direction(ph, &table.direction) {
                Some(x) => x.dot(z).abs() > 0.9999,
                None => z.x.abs() > 0.99,
            },
        };

        if !needs_synth {
            continue;
        }

        while table.direction.contains_key(&next_dir_id) {
            next_dir_id = next_dir_id.saturating_add(1);
        }
        let synth_id = next_dir_id;
        next_dir_id = next_dir_id.saturating_add(1);

        let ortho = if z.y.abs() < 0.9 {
            vec![0.0, 1.0, 0.0]
        } else {
            vec![0.0, 0.0, 1.0]
        };

        table.direction.insert(
            synth_id,
            DirectionHolder {
                label: String::new(),
                direction_ratios: ortho,
            },
        );
        if let Some(placement) = table.axis2_placement_3d.get_mut(&pid) {
            placement.ref_direction = Some(PlaceHolder::Ref(Name::Entity(synth_id)));
        }
    }
}

fn resolve_step_direction(
    ph: &PlaceHolder<DirectionHolder>,
    directions: &HashMap<u64, DirectionHolder>,
) -> Option<Vector3> {
    let ratios = match ph {
        PlaceHolder::Owned(dir) => &dir.direction_ratios,
        PlaceHolder::Ref(Name::Entity(id)) => &directions.get(id)?.direction_ratios,
        PlaceHolder::Ref(_) => return None,
    };
    let v = match ratios.len() {
        0 => Vector3::new(0.0, 0.0, 0.0),
        1 => Vector3::new(ratios[0], 0.0, 0.0),
        2 => Vector3::new(ratios[0], ratios[1], 0.0),
        _ => Vector3::new(ratios[0], ratios[1], ratios[2]),
    };
    let mag2 = v.dot(v);
    if !mag2.is_finite() || mag2 <= 1e-24 {
        return None;
    }
    Some(v / mag2.sqrt())
}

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
                let Some(found) = find_closest_curve_param(&edge.curve, v_start) else {
                    continue;
                };
                found
            };
            let (t_end, d_end) = if back_dist <= match_tol {
                (t1, back_dist)
            } else {
                let Some(found) = find_closest_curve_param(&edge.curve, v_end) else {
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

        let Some((t_start, d_start)) = find_closest_curve_param(&edge.curve, v_start) else {
            continue;
        };
        let Some((t_end, d_end)) = find_closest_curve_param(&edge.curve, v_end) else {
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

/// Tessellates `trimmed` cleanly, routing both natively periodic surfaces
/// (`CylindricalSurface`, `ConicalSurface`, `Sphere`, `ToroidalSurface`,
/// `RevolutionSurface`, etc.) and geometrically closed `BsplineSurface` /
/// `NurbsSurface` faces through `PolyBoundaryPiece::try_new` (via
/// [`PeriodicStepCurve`]) using the shared 3D edge polylines produced for the
/// shell so seam-split and closed-circle boundary loops unwrap continuously and
/// stitch watertightly to adjacent faces.
pub(crate) fn tessellate_step_shell<T>(
    trimmed: &CompressedTrimmedShell<Point3, Curve3D, Surface, T>,
    tol_file_units: f64,
) -> CompressedShell<Point3, PolylineCurve<Point3>, Option<PolygonMesh>>
where
    T: Clone + ExactTrimBoundary2D + Parallelizable,
{
    let mut non_periodic_indices = Vec::new();
    let mut non_periodic_faces = Vec::new();
    let mut native_periodic_indices = Vec::new();
    let mut native_periodic_faces = Vec::new();
    let mut closed_nurbs_indices = Vec::new();
    let mut closed_nurbs_faces = Vec::new();

    for (face_idx, face) in trimmed.faces.iter().enumerate() {
        if let Some(ps) = PeriodicStepSurface::try_from_surface(&face.surface) {
            closed_nurbs_indices.push(face_idx);
            closed_nurbs_faces.push(CompressedFace {
                boundaries: strip_trim_curves(&face.boundaries),
                orientation: face.orientation,
                surface: ps,
            });
        } else if face.surface.period_u().is_some() || face.surface.period_v().is_some() {
            native_periodic_indices.push(face_idx);
            native_periodic_faces.push(CompressedFace {
                boundaries: strip_trim_curves(&face.boundaries),
                orientation: face.orientation,
                surface: face.surface.clone(),
            });
        } else {
            non_periodic_indices.push(face_idx);
            non_periodic_faces.push(face.clone());
        }
    }

    if native_periodic_faces.is_empty() && closed_nurbs_faces.is_empty() {
        return trimmed.robust_triangulation(tol_file_units);
    }

    // 1. Tessellate all non-periodic faces AND all shell edges once so every face
    //    (periodic or non-periodic) shares identical boundary polylines along shared edges.
    let non_periodic_shell = CompressedTrimmedShell {
        vertices: trimmed.vertices.clone(),
        edges: trimmed.edges.clone(),
        faces: non_periodic_faces,
    };
    let meshed_base = non_periodic_shell.robust_triangulation(tol_file_units);

    let shared_periodic_edges: Vec<CompressedEdge<PeriodicStepCurve>> = trimmed
        .edges
        .iter()
        .enumerate()
        .map(|(edge_idx, src_edge)| {
            let curve = meshed_base
                .edges
                .get(edge_idx)
                .filter(|me| me.curve.len() >= 2)
                .map(|me| PeriodicStepCurve::PreMeshed(me.curve.clone()))
                .unwrap_or_else(|| PeriodicStepCurve::Exact(src_edge.curve.clone()));
            CompressedEdge {
                vertices: src_edge.vertices,
                curve,
            }
        })
        .collect();

    let mut ordered_faces: Vec<Option<CompressedFace<Option<PolygonMesh>>>> =
        vec![None; trimmed.faces.len()];

    for (face_idx, meshed_face) in non_periodic_indices.into_iter().zip(meshed_base.faces) {
        ordered_faces[face_idx] = Some(meshed_face);
    }

    // 2. Tessellate natively periodic faces:
    //    - First attempt clean single-chart UV unwrapping for periodic faces with
    //      two full-wrap ends and either a non-planar 360° end loop or interior cutout
    //      holes (avoiding `monstertruck-meshing`'s planar-only `periodic_open_axis_full_span`
    //      rejection and `[0, 2π] × [0, 1]` placeholder fallback).
    //    - Route all other natively periodic faces through `CompressedShell::robust_triangulation`
    //      with `PeriodicStepCurve`.
    if !native_periodic_faces.is_empty() {
        let mut remaining_indices = Vec::new();
        let mut remaining_faces = Vec::new();
        for (face_idx, face) in native_periodic_indices
            .into_iter()
            .zip(native_periodic_faces)
        {
            if let Some(poly) = try_tessellate_unwrapped_periodic_face(
                &face.surface,
                &face.boundaries,
                &shared_periodic_edges,
                tol_file_units,
            ) {
                ordered_faces[face_idx] = Some(CompressedFace {
                    boundaries: face.boundaries,
                    orientation: face.orientation,
                    surface: Some(poly),
                });
            } else {
                remaining_indices.push(face_idx);
                remaining_faces.push(face);
            }
        }

        if !remaining_faces.is_empty() {
            let native_shell = CompressedShell {
                vertices: trimmed.vertices.clone(),
                edges: shared_periodic_edges.clone(),
                faces: remaining_faces,
                vertex_stable_ids: None,
                edge_stable_ids: None,
                face_stable_ids: None,
            };
            let meshed_native = native_shell.robust_triangulation(tol_file_units);

            let mut failed_indices = Vec::new();
            let mut failed_faces = Vec::new();
            for (face_idx, meshed_face) in remaining_indices.into_iter().zip(meshed_native.faces) {
                let non_empty = meshed_face.surface.filter(|m| !m.faces().is_empty());
                if let Some(poly) = non_empty {
                    ordered_faces[face_idx] = Some(CompressedFace {
                        boundaries: meshed_face.boundaries,
                        orientation: meshed_face.orientation,
                        surface: Some(poly),
                    });
                } else {
                    failed_indices.push(face_idx);
                    failed_faces.push(trimmed.faces[face_idx].clone());
                }
            }

            // Safety fallback: if a degenerate periodic face failed 3D wire projection,
            // retry it through the standard trimmed tessellator so no face is ever dropped.
            if !failed_faces.is_empty() {
                let fallback_shell = CompressedTrimmedShell {
                    vertices: trimmed.vertices.clone(),
                    edges: trimmed.edges.clone(),
                    faces: failed_faces,
                };
                let meshed_fallback = fallback_shell.robust_triangulation(tol_file_units);
                for (face_idx, meshed_face) in failed_indices.into_iter().zip(meshed_fallback.faces)
                {
                    ordered_faces[face_idx] = Some(meshed_face);
                }
            }
        }
    }

    // 3. Tessellate geometrically closed B-spline / NURBS faces via `PeriodicStepSurface`.
    if !closed_nurbs_faces.is_empty() {
        let mut remaining_indices = Vec::new();
        let mut remaining_faces = Vec::new();
        for (face_idx, face) in closed_nurbs_indices.into_iter().zip(closed_nurbs_faces) {
            if let Some(poly) = try_tessellate_unwrapped_periodic_face(
                &face.surface,
                &face.boundaries,
                &shared_periodic_edges,
                tol_file_units,
            ) {
                ordered_faces[face_idx] = Some(CompressedFace {
                    boundaries: face.boundaries,
                    orientation: face.orientation,
                    surface: Some(poly),
                });
            } else {
                remaining_indices.push(face_idx);
                remaining_faces.push(face);
            }
        }

        if !remaining_faces.is_empty() {
            let closed_shell = CompressedShell {
                vertices: trimmed.vertices.clone(),
                edges: shared_periodic_edges,
                faces: remaining_faces,
                vertex_stable_ids: None,
                edge_stable_ids: None,
                face_stable_ids: None,
            };
            let meshed_closed = closed_shell.robust_triangulation(tol_file_units);
            for (face_idx, meshed_face) in remaining_indices.into_iter().zip(meshed_closed.faces) {
                ordered_faces[face_idx] = Some(CompressedFace {
                    boundaries: meshed_face.boundaries,
                    orientation: meshed_face.orientation,
                    surface: meshed_face.surface.filter(|m| !m.faces().is_empty()),
                });
            }
        }
    }

    let faces = ordered_faces
        .into_iter()
        .enumerate()
        .map(|(face_idx, slot)| {
            slot.unwrap_or_else(|| CompressedFace {
                boundaries: Vec::new(),
                orientation: trimmed.faces[face_idx].orientation,
                surface: None,
            })
        })
        .collect();

    CompressedShell {
        vertices: meshed_base.vertices,
        edges: meshed_base.edges,
        faces,
        vertex_stable_ids: meshed_base.vertex_stable_ids,
        edge_stable_ids: meshed_base.edge_stable_ids,
        face_stable_ids: meshed_base.face_stable_ids,
    }
}

fn strip_trim_curves<T>(boundaries: &[Vec<CompressedEdgeUse<T>>]) -> Vec<Vec<CompressedEdgeIndex>> {
    boundaries
        .iter()
        .map(|wire| {
            wire.iter()
                .map(|eu| CompressedEdgeIndex {
                    index: eu.index,
                    orientation: eu.orientation,
                })
                .collect()
        })
        .collect()
}

/// Finds the parameter `t` on `curve` minimizing `||curve(t) - target||` using
/// dense multi-start sampling followed by damped 1D Gauss-Newton + golden-section
/// fallback so high-degree curves never fail or fall into local minima.
fn find_closest_curve_param(curve: &Curve3D, target: Point3) -> Option<(f64, f64)> {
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
        let (t_gn, d2_gn) = refine_curve_param(curve, target, seed_t, t0, t1, step);
        if d2_gn < best_d2 {
            best_d2 = d2_gn;
            best_t = t_gn;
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
) -> (f64, f64) {
    let mut t = seed_t.clamp(t0, t1);
    let mut d2 = curve.subs(t).distance2(target);

    for _ in 0..24 {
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

/// Wrapper around a closed/periodic STEP `BsplineSurface` or `NurbsSurface` that
/// reports its geometric U/V periods to `monstertruck-meshing`, wraps evaluations
/// modulo those periods, and provides reliable multi-start periodic UV projection.
#[derive(Clone, Debug)]
struct PeriodicStepSurface {
    inner: Surface,
    u_range: (f64, f64),
    v_range: (f64, f64),
    u_period: Option<f64>,
    v_period: Option<f64>,
}

impl PeriodicStepSurface {
    /// Returns `Some(PeriodicStepSurface)` only when `surface` is a `BsplineSurface`
    /// or `NurbsSurface` that is geometrically closed in U and/or V.
    fn try_from_surface(surface: &Surface) -> Option<Self> {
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

        let u_closed = is_axis_closed(surface, (u0, u1), (v0, v1), true);
        let v_closed = is_axis_closed(surface, (u0, u1), (v0, v1), false);
        if !u_closed && !v_closed {
            return None;
        }

        Some(Self {
            inner: surface.clone(),
            u_range: (u0, u1),
            v_range: (v0, v1),
            u_period: u_closed.then_some(u1 - u0),
            v_period: v_closed.then_some(v1 - v0),
        })
    }

    #[inline]
    fn wrap_axis(val: f64, (lo, hi): (f64, f64), period: Option<f64>) -> f64 {
        if let Some(p) = period {
            if val >= lo && val <= hi {
                val
            } else {
                lo + (val - lo).rem_euclid(p)
            }
        } else {
            val.clamp(lo, hi)
        }
    }

    #[inline]
    fn wrap_uv(&self, u: f64, v: f64) -> (f64, f64) {
        (
            Self::wrap_axis(u, self.u_range, self.u_period),
            Self::wrap_axis(v, self.v_range, self.v_period),
        )
    }

    #[inline]
    fn unwrap_axis_near(val: f64, hint: f64, period: Option<f64>) -> f64 {
        if let Some(p) = period {
            let k = ((hint - val) / p).round();
            val + k * p
        } else {
            val
        }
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
                Self::unwrap_axis_near(u, hu, self.u_period),
                Self::unwrap_axis_near(v, hv, self.v_period),
            )
        } else {
            (u, v)
        };

        Some((out_u, out_v))
    }
}

fn is_axis_closed(
    surface: &Surface,
    (u0, u1): (f64, f64),
    (v0, v1): (f64, f64),
    check_u: bool,
) -> bool {
    const SAMPLES: usize = 16;
    let mut max_seam_gap = 0.0_f64;
    let mut max_diameter = 0.0_f64;

    for i in 0..=SAMPLES {
        let s = i as f64 / SAMPLES as f64;
        let (p0, p1, p_q1, p_mid, p_q3) = if check_u {
            let v = v0 + (v1 - v0) * s;
            (
                surface.evaluate(u0, v),
                surface.evaluate(u1, v),
                surface.evaluate(u0 + 0.25 * (u1 - u0), v),
                surface.evaluate(u0 + 0.50 * (u1 - u0), v),
                surface.evaluate(u0 + 0.75 * (u1 - u0), v),
            )
        } else {
            let u = u0 + (u1 - u0) * s;
            (
                surface.evaluate(u, v0),
                surface.evaluate(u, v1),
                surface.evaluate(u, v0 + 0.25 * (v1 - v0)),
                surface.evaluate(u, v0 + 0.50 * (v1 - v0)),
                surface.evaluate(u, v0 + 0.75 * (v1 - v0)),
            )
        };
        let gap = p0.distance(p1);
        let diam = p0
            .distance(p_q1)
            .max(p0.distance(p_mid))
            .max(p0.distance(p_q3));
        if !gap.is_finite() || !diam.is_finite() {
            return false;
        }
        max_seam_gap = max_seam_gap.max(gap);
        max_diameter = max_diameter.max(diam);
    }

    max_diameter > 1e-5 && max_seam_gap <= (1e-4 * max_diameter).max(1e-5)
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
        algo::surface::parameter_division(self, range, tol)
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
enum PeriodicStepCurve {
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
            Self::PreMeshed(poly) => {
                let pts = poly.0.clone();
                let params = (0..pts.len()).map(|i| i as f64).collect();
                (params, pts)
            }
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

/// Attempts to unwrap a periodic face (periodic in exactly one of U or V) that has
/// two 360° full-wrap boundary loops and either a non-planar full-wrap loop or one
/// or more local interior cutout holes onto a single non-periodic UV chart
/// `[p_seam, p_seam + period] × [q_min, q_max]`, then tessellate it via
/// `CompressedShell::robust_triangulation` with exact shared 3D boundary vertices.
///
/// Returns `None` if the face does not match this topology or if any geometric
/// invariant fails, letting the caller fall back safely to the standard periodic path.
fn try_tessellate_unwrapped_periodic_face<S>(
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
    let (p_seam, lower_pq, upper_pq, shifted_holes_pq) =
        seam_candidates.into_iter().find_map(|cand_seam| {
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
            let k = ((prev_pq.x - raw_p) / period).round();
            let mut cand_p = raw_p + k * period;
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
                    let mid_p = mid_p_raw + ((prev_pq.x - mid_p_raw) / period).round() * period;
                    let k_mid = ((mid_p - raw_p) / period).round();
                    let alt_p = raw_p + k_mid * period;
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

#[allow(clippy::type_complexity)]
fn try_build_unwrapped_chart(
    p_seam: f64,
    period: f64,
    wrap_a: &[(Point2, Point3)],
    wrap_b: &[(Point2, Point3)],
    local_holes: &[Vec<(Point2, Point3)>],
) -> Option<(
    f64,
    Vec<(Point2, Point3)>,
    Vec<(Point2, Point3)>,
    Vec<Vec<(Point2, Point3)>>,
)> {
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

    let (lower, upper) = if q_a < q_b - 1e-7 && mean_a < mean_b {
        (rot_a, rot_b)
    } else if q_b < q_a - 1e-7 && mean_b < mean_a {
        (rot_b, rot_a)
    } else {
        return None;
    };

    let margin = 1e-7 * period;
    let mut shifted_holes = Vec::with_capacity(local_holes.len());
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
        shifted_holes.push(shifted);
    }

    Some((p_seam, lower, upper, shifted_holes))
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

/// Non-periodic single-chart view of an underlying periodic surface over an explicit
/// unwrapped UV rectangle `[u_min, u_max] × [v_min, v_max]`.
///
/// Wraps incoming `(u, v)` modulo the underlying surface's native periods before
/// evaluating `subs` / derivatives / `normal`, while reporting `period_u() == None`
/// and `period_v() == None` so `monstertruck-meshing` triangulates the exact 2D UV
/// domain directly without invoking periodic seam heuristics.
#[derive(Clone)]
struct UnwrappedPeriodicSurface<S> {
    inner: S,
    u_range: (f64, f64),
    v_range: (f64, f64),
    inner_u_origin: f64,
    inner_v_origin: f64,
    inner_u_period: Option<f64>,
    inner_v_period: Option<f64>,
}

impl<S: ParametricSurface> UnwrappedPeriodicSurface<S> {
    fn new(inner: S, u_range: (f64, f64), v_range: (f64, f64)) -> Self {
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
        let mu = match self.inner_u_period {
            Some(p) => self.inner_u_origin + (u - self.inner_u_origin).rem_euclid(p),
            None => u,
        };
        let mv = match self.inner_v_period {
            Some(p) => self.inner_v_origin + (v - self.inner_v_origin).rem_euclid(p),
            None => v,
        };
        (mu, mv)
    }

    #[inline]
    fn lift_uv(&self, u: f64, v: f64) -> (f64, f64) {
        let lu = match self.inner_u_period {
            Some(p) => {
                let mid = 0.5 * (self.u_range.0 + self.u_range.1);
                u + ((mid - u) / p).round() * p
            }
            None => u,
        };
        let lv = match self.inner_v_period {
            Some(p) => {
                let mid = 0.5 * (self.v_range.0 + self.v_range.1);
                v + ((mid - v) / p).round() * p
            }
            None => v,
        };
        (lu, lv)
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
        algo::surface::parameter_division(self, range, tol)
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
        let mapped_hint = match hint.into() {
            SearchParameterHint2D::Parameter(hu, hv) => {
                let (mu, mv) = self.map_uv(hu, hv);
                SearchParameterHint2D::Parameter(mu, mv)
            }
            _ => SearchParameterHint2D::None,
        };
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
        let mapped_hint = match hint.into() {
            SearchParameterHint2D::Parameter(hu, hv) => {
                let (mu, mv) = self.map_uv(hu, hv);
                SearchParameterHint2D::Parameter(mu, mv)
            }
            _ => SearchParameterHint2D::None,
        };
        self.inner
            .search_nearest_parameter(point, mapped_hint, trials)
            .map(|(u, v)| self.lift_uv(u, v))
    }
}

/// Synthetic closed boundary loop pairing an exact 2D UV polyline with its 1-to-1
/// shared 3D vertex polyline for [`UnwrappedPeriodicSurface`] tessellation.
#[derive(Clone, Debug)]
struct UnwrappedUvEdge {
    polyline: PolylineCurve<Point3>,
    uvs: Vec<Point2>,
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
        let pts = self.polyline.0.clone();
        let params = (0..pts.len()).map(|i| i as f64).collect();
        (params, pts)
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::f64::consts::PI;

    use chip_fixtures::sample_periodic_helical_sweep_step;
    use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
    use monstertruck_io::step::load::step_geometry::{BsplineSurface, KnotVector};

    use super::*;
    use crate::{CadKernel, MonstertruckKernel, SurfaceKind};

    #[test]
    fn periodic_helical_sweep_step_trims_seam_edge_and_tessellates_full_watertight_solid() {
        let step = sample_periodic_helical_sweep_step();
        let doc = MonstertruckKernel
            .load_step_bytes(
                "helical_sweep.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .expect("load periodic helical sweep STEP");

        assert_eq!(doc.bodies.len(), 1);
        assert_eq!(
            doc.faces.len(),
            3,
            "expected 1 helical wall + 2 planar end caps"
        );

        // Seam edge must be trimmed to Z ∈ [0, 40] (not protruding to untrimmed [-5, 45]).
        let seam_edge = doc
            .edges
            .iter()
            .find(|e| matches!(e.curve, crate::CurveKind::OtherNurbs))
            .expect("helical B-spline seam edge present");
        assert!(
            seam_edge.aabb_mm.min.z >= -0.05 && seam_edge.aabb_mm.max.z <= 40.05,
            "seam edge must be trimmed to Z ∈ [0, 40], got [{:.3}, {:.3}]",
            seam_edge.aabb_mm.min.z,
            seam_edge.aabb_mm.max.z
        );

        // Helical periodic NURBS face must cover the full Z ∈ [0, 40] span and full area
        // (arc length of helix centerline ≈ sqrt((12*π)² + 40²) ≈ 54.9 mm -> area ≈ 2π*4*54.9 ≈ 1380 mm²).
        let helix_face = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::OtherNurbs))
            .expect("helical NURBS face present");
        assert!(
            helix_face.area_mm2 > 1100.0 && helix_face.area_mm2 < 1700.0,
            "expected full helical tube area ~1380 mm², got {:.2} mm²",
            helix_face.area_mm2
        );
        assert!(
            helix_face.aabb_mm.min.z >= -0.1 && helix_face.aabb_mm.min.z <= 0.1,
            "helical face min Z should be ~0, got {:.3}",
            helix_face.aabb_mm.min.z
        );
        assert!(
            helix_face.aabb_mm.max.z >= 39.9 && helix_face.aabb_mm.max.z <= 40.1,
            "helical face max Z should be ~40, got {:.3}",
            helix_face.aabb_mm.max.z
        );

        // Divergence-theorem signed volume must be positive and match Cavalieri volume
        // π * r² * H = π * 16 * 40 ≈ 2010.62 mm³!
        let signed_vol_mm3: f64 = doc
            .render_mesh
            .pick_triangles
            .iter()
            .map(|t| t.v0_mm.dot(t.v1_mm.cross(t.v2_mm)) / 6.0)
            .sum();
        let expected_vol = PI * 16.0 * 40.0;
        let rel_err = (signed_vol_mm3 - expected_vol).abs() / expected_vol;
        assert!(
            rel_err < 0.03,
            "expected watertight signed volume ≈ {expected_vol:.2} mm³, got {signed_vol_mm3:.2} mm³ (rel_err={rel_err:.4})"
        );
    }

    #[test]
    fn open_bspline_surface_is_not_classified_as_periodic() {
        let ku = KnotVector::bezier_knot(1);
        let kv = KnotVector::bezier_knot(1);
        let ctrl = vec![
            vec![Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 10.0, 0.0)],
            vec![Point3::new(10.0, 0.0, 0.0), Point3::new(10.0, 10.0, 2.0)],
        ];
        let bsp = BsplineSurface::new((ku, kv), ctrl);
        let surf = Surface::BsplineSurface(bsp);
        assert!(
            PeriodicStepSurface::try_from_surface(&surf).is_none(),
            "open B-spline patch must not be treated as periodic"
        );
    }

    #[test]
    fn short_offset_origin_cylinder_stays_strictly_within_boundary_z_bounds() {
        // Reproduces the counterbore cylinder failure mode:
        // - R = 3.0 mm internal CYLINDRICAL_SURFACE with origin at Z = -0.25 (so placeholder
        //   v ∈ [0, 1] maps to Z ∈ [-0.25, +0.75]).
        // - ADVANCED_FACE same_sense = .F., FACE_BOUND orientation = .F.
        // - Single 5-edge seam-split wire bounded strictly to Z ∈ [0.0, 0.3], with two top
        //   semicircles at Z = 0.3, seam line traversed forward & backward at x = 7, and a
        //   closed full-circle bottom edge at Z = 0.0 shared with a planar bottom face.
        let step = "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Short Offset-Origin Cylinder Regression'),'2;1');
FILE_NAME('short_cyl.step','2026-11-29T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('ShortCyl','ShortCyl','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('',#16);
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21),#40,.F.);
#21 = FACE_BOUND('',#22,.F.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26,#27));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.F.);
#25 = ORIENTED_EDGE('',*,*,#32,.F.);
#26 = ORIENTED_EDGE('',*,*,#30,.F.);
#27 = ORIENTED_EDGE('',*,*,#33,.T.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#52,#51,#61,.T.);
#32 = EDGE_CURVE('',#51,#52,#62,.T.);
#33 = EDGE_CURVE('',#50,#50,#63,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,3.);
#41 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#42 = CARTESIAN_POINT('',(10.,10.,-0.25));
#50 = VERTEX_POINT('',#53);
#51 = VERTEX_POINT('',#54);
#52 = VERTEX_POINT('',#55);
#53 = CARTESIAN_POINT('',(7.,10.,0.));
#54 = CARTESIAN_POINT('',(7.,10.,0.3));
#55 = CARTESIAN_POINT('',(13.,10.,0.3));
#60 = LINE('',#64,#65);
#64 = CARTESIAN_POINT('',(7.,10.,-0.25));
#65 = VECTOR('',#13,1.);
#61 = CIRCLE('',#66,3.);
#66 = AXIS2_PLACEMENT_3D('',#67,#13,#14);
#67 = CARTESIAN_POINT('',(10.,10.,0.3));
#62 = CIRCLE('',#68,3.);
#68 = AXIS2_PLACEMENT_3D('',#67,#13,#14);
#63 = CIRCLE('',#69,3.);
#69 = AXIS2_PLACEMENT_3D('',#70,#13,#14);
#70 = CARTESIAN_POINT('',(10.,10.,0.));
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.F.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#33,.T.);
#84 = PLANE('',#69);
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
";

        let doc = MonstertruckKernel
            .load_step_bytes("short_cyl.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .expect("load short offset-origin cylinder STEP");

        assert!(
            doc.aabb_mm.min.z.abs() <= 1e-4,
            "document min Z must be 0.000 (no -0.250 placeholder overshoot), got {:.6}",
            doc.aabb_mm.min.z
        );
        assert!(
            (doc.aabb_mm.max.z - 0.3).abs() <= 1e-4,
            "document max Z must be 0.300 (no +0.750 placeholder overshoot), got {:.6}",
            doc.aabb_mm.max.z
        );

        let cyl_face = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
            .expect("cylindrical face present");

        assert!(
            cyl_face.aabb_mm.min.z.abs() <= 1e-4 && (cyl_face.aabb_mm.max.z - 0.3).abs() <= 1e-4,
            "cylinder face Z bounds must stay strictly in [0.000, 0.300], got [{:.6}, {:.6}]",
            cyl_face.aabb_mm.min.z,
            cyl_face.aabb_mm.max.z
        );

        let expected_area = 2.0 * PI * 3.0 * 0.3;
        let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
        assert!(
            rel_err < 0.02,
            "expected cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
            cyl_face.area_mm2
        );
    }

    #[test]
    fn notched_split_cylinder_sleeve_tessellates_full_boundary_span_watertightly() {
        // Reproduces the notched hole sleeve failure mode:
        // - R = 1.55 mm internal CYLINDRICAL_SURFACE at (-10, -10, 5), axis (0, 0, -1),
        //   ref_dir (-1, 0, 0), same_sense = .F., FACE_BOUND orientation = .F.
        // - Single 7-edge seam-split loop spanning Z ∈ [1.75, 5.0]: a half-cylinder notch
        //   from Z = 4.4 to Z = 5.0 plus a full-circumference lower sleeve from Z = 1.75
        //   to Z = 4.4 with the seam edge at u = π traversed down and back up.
        let step = "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Notched Split Cylinder Sleeve Regression'),'2;1');
FILE_NAME('notched_cyl.step','2026-11-29T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('NotchedCyl','NotchedCyl','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('',#16);
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21),#40,.F.);
#21 = FACE_BOUND('',#22,.F.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26,#27,#28,#29));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.T.);
#25 = ORIENTED_EDGE('',*,*,#32,.F.);
#26 = ORIENTED_EDGE('',*,*,#31,.F.);
#27 = ORIENTED_EDGE('',*,*,#33,.T.);
#28 = ORIENTED_EDGE('',*,*,#34,.F.);
#29 = ORIENTED_EDGE('',*,*,#35,.F.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#52,#62,.T.);
#33 = EDGE_CURVE('',#51,#53,#63,.T.);
#34 = EDGE_CURVE('',#54,#53,#64,.T.);
#35 = EDGE_CURVE('',#50,#54,#65,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,1.55);
#41 = AXIS2_PLACEMENT_3D('',#42,#43,#44);
#42 = CARTESIAN_POINT('',(-10.,-10.,5.));
#43 = DIRECTION('',(0.,0.,-1.));
#44 = DIRECTION('',(-1.,0.,0.));
#50 = VERTEX_POINT('',#55);
#51 = VERTEX_POINT('',#56);
#52 = VERTEX_POINT('',#57);
#53 = VERTEX_POINT('',#58);
#54 = VERTEX_POINT('',#59);
#55 = CARTESIAN_POINT('',(-11.55,-10.,4.4));
#56 = CARTESIAN_POINT('',(-8.45,-10.,4.4));
#57 = CARTESIAN_POINT('',(-8.45,-10.,1.75));
#58 = CARTESIAN_POINT('',(-8.45,-10.,5.));
#59 = CARTESIAN_POINT('',(-11.55,-10.,5.));
#60 = CIRCLE('',#66,1.55);
#66 = AXIS2_PLACEMENT_3D('',#67,#43,#44);
#67 = CARTESIAN_POINT('',(-10.,-10.,4.4));
#61 = LINE('',#68,#69);
#68 = CARTESIAN_POINT('',(-8.45,-10.,5.));
#69 = VECTOR('',#43,1.);
#62 = CIRCLE('',#70,1.55);
#70 = AXIS2_PLACEMENT_3D('',#71,#43,#14);
#71 = CARTESIAN_POINT('',(-10.,-10.,1.75));
#63 = LINE('',#72,#73);
#72 = CARTESIAN_POINT('',(-8.45,-10.,0.8));
#73 = VECTOR('',#13,1.);
#64 = CIRCLE('',#74,1.55);
#74 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#65 = LINE('',#75,#73);
#75 = CARTESIAN_POINT('',(-11.55,-10.,0.8));
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.F.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#32,.T.);
#84 = PLANE('',#70);
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
";

        let doc = MonstertruckKernel
            .load_step_bytes(
                "notched_cyl.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .expect("load notched split cylinder STEP");

        let cyl_face = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
            .expect("cylindrical face present");

        assert!(
            (cyl_face.aabb_mm.min.z - 1.75).abs() <= 1e-4
                && (cyl_face.aabb_mm.max.z - 5.0).abs() <= 1e-4,
            "notched cylinder must cover full Z ∈ [1.750, 5.000], got [{:.6}, {:.6}]",
            cyl_face.aabb_mm.min.z,
            cyl_face.aabb_mm.max.z
        );

        let expected_area = 2.0 * PI * 1.55 * (4.4 - 1.75) + PI * 1.55 * (5.0 - 4.4);
        let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
        assert!(
            rel_err < 0.02,
            "expected notched cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
            cyl_face.area_mm2
        );

        // Verify both the lower sleeve (Z < 4.4) and upper notch (Z > 4.4) have triangles.
        let lower_tris = doc
            .render_mesh
            .pick_triangles
            .iter()
            .filter(|t| t.face_id == cyl_face.id)
            .filter(|t| (t.v0_mm.z + t.v1_mm.z + t.v2_mm.z) / 3.0 < 4.4)
            .count();
        let upper_tris = doc
            .render_mesh
            .pick_triangles
            .iter()
            .filter(|t| t.face_id == cyl_face.id)
            .filter(|t| (t.v0_mm.z + t.v1_mm.z + t.v2_mm.z) / 3.0 > 4.4)
            .count();
        assert!(
            lower_tris > 100 && upper_tris > 20,
            "expected triangles in both lower sleeve ({lower_tris}) and upper notch ({upper_tris})"
        );
    }

    #[test]
    fn axis2_placement_3d_neg_x_omitted_ref_direction_preserves_face_and_normal() {
        // Reproduces the `-X` plane drop bug: `AXIS2_PLACEMENT_3D` with `axis = (-1, 0, 0)`
        // and omitted `ref_direction = $` previously caused `monstertruck-io 0.4.2` to pick
        // `fallback = (+1, 0, 0)` and emit `NaN` basis vectors, dropping the face.
        let step = "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Neg-X Axis2Placement3D Regression'),'2;1');
FILE_NAME('neg_x_plane.step','2026-12-01T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('NegXPlane','NegXPlane','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('',#16);
#16 = CLOSED_SHELL('',(#20));
#20 = ADVANCED_FACE('',(#21),#40,.T.);
#21 = FACE_BOUND('',#22,.T.);
#22 = EDGE_LOOP('',(#23,#24,#25,#26));
#23 = ORIENTED_EDGE('',*,*,#30,.T.);
#24 = ORIENTED_EDGE('',*,*,#31,.T.);
#25 = ORIENTED_EDGE('',*,*,#32,.T.);
#26 = ORIENTED_EDGE('',*,*,#33,.T.);
#30 = EDGE_CURVE('',#50,#51,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#53,#62,.T.);
#33 = EDGE_CURVE('',#53,#50,#63,.T.);
#40 = PLANE('',#41);
#41 = AXIS2_PLACEMENT_3D('',#42,#43,$);
#42 = CARTESIAN_POINT('',(-22.5,0.,-5.));
#43 = DIRECTION('',(-1.,0.,0.));
#50 = VERTEX_POINT('',#54);
#51 = VERTEX_POINT('',#55);
#52 = VERTEX_POINT('',#56);
#53 = VERTEX_POINT('',#57);
#54 = CARTESIAN_POINT('',(-22.5,-5.,-10.));
#55 = CARTESIAN_POINT('',(-22.5,-5.,0.));
#56 = CARTESIAN_POINT('',(-22.5,5.,0.));
#57 = CARTESIAN_POINT('',(-22.5,5.,-10.));
#60 = LINE('',#54,#64);
#64 = VECTOR('',#13,1.);
#61 = LINE('',#55,#65);
#65 = VECTOR('',#68,1.);
#62 = LINE('',#56,#66);
#66 = VECTOR('',#69,1.);
#63 = LINE('',#57,#67);
#67 = VECTOR('',#70,1.);
#68 = DIRECTION('',(0.,1.,0.));
#69 = DIRECTION('',(0.,0.,-1.));
#70 = DIRECTION('',(0.,-1.,0.));
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
";

        let doc = MonstertruckKernel
            .load_step_bytes(
                "neg_x_plane.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .expect("load -X plane STEP with omitted ref_direction");

        assert_eq!(doc.faces.len(), 1);
        let face = &doc.faces[0];
        let tri_count = doc
            .render_mesh
            .pick_triangles
            .iter()
            .filter(|t| t.face_id == face.id)
            .count();
        assert!(
            tri_count >= 2,
            "expected tessellated -X plane, got {tri_count} tris"
        );
        assert!(
            (face.area_mm2 - 100.0).abs() < 0.05,
            "expected 10×10 = 100.0 mm² plane area, got {:.3}",
            face.area_mm2
        );
        assert!(
            (face.aabb_mm.min.x + 22.5).abs() < 1e-4 && (face.aabb_mm.max.x + 22.5).abs() < 1e-4,
            "expected plane at X = -22.5, got [{:.4}, {:.4}]",
            face.aabb_mm.min.x,
            face.aabb_mm.max.x
        );
        match face.surface {
            SurfaceKind::Plane { normal, .. } => {
                assert!(
                    (normal.x + 1.0).abs() < 1e-5 && normal.y.abs() < 1e-5 && normal.z.abs() < 1e-5,
                    "expected outward normal (-1, 0, 0), got {normal:?}"
                );
            }
            other => panic!("expected SurfaceKind::Plane, got {other:?}"),
        }
    }

    #[test]
    fn closed_bspline_edge_with_v1_on_seam_and_seam_wrap_trims_forward_arc() {
        use monstertruck_io::step::load::step_geometry::BsplineCurve;

        // Closed degree-1 B-spline polygon around the unit square in XY, t ∈ [0.0, 4.0]:
        // t=0: (1,0,0), t=1: (0,1,0), t=2: (-1,0,0), t=3: (0,-1,0), t=4: (1,0,0).
        let kv = KnotVector::from(vec![0.0, 0.0, 1.0, 2.0, 3.0, 4.0, 4.0]);
        let ctrl = vec![
            Point3::new(1.0, 0.0, 0.0),
            Point3::new(0.0, 1.0, 0.0),
            Point3::new(-1.0, 0.0, 0.0),
            Point3::new(0.0, -1.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
        ];
        let closed_curve = Curve3D::BsplineCurve(BsplineCurve::new(kv, ctrl));

        // Edge 0: v0 at t=3.0 (0,-1,0), v1 on closed seam t=0.0==4.0 (1,0,0).
        // Must trim forward [3.0 .. 4.0] (1 segment in quadrant IV), NOT reversed [0.0 .. 3.0].
        // Edge 1: v0 at t=3.0 (0,-1,0), v1 at t=1.0 (0,1,0) — wraps across seam t=4.0 -> 0.0.
        // Must concatenate [3.0 .. 4.0] + [0.0 .. 1.0] passing through (1,0,0), NOT (-1,0,0).
        let mut shell: CompressedTrimmedShell<Point3, Curve3D, Surface, ()> =
            CompressedTrimmedShell {
                vertices: vec![
                    Point3::new(0.0, -1.0, 0.0),
                    Point3::new(1.0, 0.0, 0.0),
                    Point3::new(0.0, 1.0, 0.0),
                ],
                edges: vec![
                    CompressedEdge {
                        vertices: (0, 1),
                        curve: closed_curve.clone(),
                    },
                    CompressedEdge {
                        vertices: (0, 2),
                        curve: closed_curve,
                    },
                ],
                faces: Vec::new(),
            };

        trim_bounded_step_edges(&mut shell, 1.0);

        // Verify edge 0 (v1 on seam): starts at (0,-1,0), ends at (1,0,0), midpoint in quadrant IV.
        let e0 = &shell.edges[0].curve;
        assert!(
            e0.front().distance(Point3::new(0.0, -1.0, 0.0)) < 1e-6,
            "edge 0 front mismatch: {:?}",
            e0.front()
        );
        assert!(
            e0.back().distance(Point3::new(1.0, 0.0, 0.0)) < 1e-6,
            "edge 0 back mismatch: {:?}",
            e0.back()
        );
        let (a0, b0) = e0.range_tuple();
        let mid0 = e0.subs(0.5 * (a0 + b0));
        assert!(
            mid0.x > 0.4 && mid0.y < -0.4,
            "edge 0 midpoint must stay in quadrant IV (~(0.5, -0.5, 0)), got {mid0:?}"
        );

        // Verify edge 1 (wraps across seam): starts at (0,-1,0), passes through (1,0,0), ends at (0,1,0).
        let e1 = &shell.edges[1].curve;
        assert!(
            e1.front().distance(Point3::new(0.0, -1.0, 0.0)) < 1e-6,
            "edge 1 front mismatch: {:?}",
            e1.front()
        );
        assert!(
            e1.back().distance(Point3::new(0.0, 1.0, 0.0)) < 1e-6,
            "edge 1 back mismatch: {:?}",
            e1.back()
        );
        let (a1, b1) = e1.range_tuple();
        let mid1 = e1.subs(0.5 * (a1 + b1));
        assert!(
            mid1.distance(Point3::new(1.0, 0.0, 0.0)) < 1e-6,
            "seam-wrapping edge 1 midpoint must pass through seam (1,0,0), got {mid1:?}"
        );
    }

    #[test]
    fn periodic_cylinder_with_non_planar_end_and_interior_hole_unwraps_cleanly() {
        // Internal R = 10 mm cylindrical bore with origin offset at Z = -5.0:
        // - Flat bottom circle at Z = 0.0
        // - Non-planar 360° stepped top loop (Z = 10.0 on Y >= 0 half, Z = 6.0 on Y <= 0 half)
        // - Local interior rectangular window cutout on the wall (θ ∈ [60°, 120°], Z ∈ [2.0, 5.0])
        // Expected net area = 2π·10·8 - (π/3·10)·3 = 150π ≈ 471.239 mm².
        let step = "\
ISO-10303-21;
HEADER;
FILE_DESCRIPTION(('Non-Planar Periodic Cylinder With Cutout Hole'),'2;1');
FILE_NAME('stepped_holed_cyl.step','2026-12-01T00:00:00',(''),(''),'ChipCutter','ChipCutter','');
FILE_SCHEMA(('AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'));
ENDSEC;
DATA;
#1 = APPLICATION_PROTOCOL_DEFINITION('international standard','automotive_design',2000,#2);
#2 = APPLICATION_CONTEXT('core data for automotive mechanical design processes');
#3 = SHAPE_DEFINITION_REPRESENTATION(#4,#10);
#4 = PRODUCT_DEFINITION_SHAPE('','',#5);
#5 = PRODUCT_DEFINITION('design','',#6,#9);
#6 = PRODUCT_DEFINITION_FORMATION('','',#7);
#7 = PRODUCT('SteppedHoledCyl','SteppedHoledCyl','',(#8));
#8 = PRODUCT_CONTEXT('',#2,'mechanical');
#9 = PRODUCT_DEFINITION_CONTEXT('part definition',#2,'design');
#10 = ADVANCED_BREP_SHAPE_REPRESENTATION('',(#11,#15),#900);
#11 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#12 = CARTESIAN_POINT('',(0.,0.,0.));
#13 = DIRECTION('',(0.,0.,1.));
#14 = DIRECTION('',(1.,0.,0.));
#15 = MANIFOLD_SOLID_BREP('',#16);
#16 = CLOSED_SHELL('',(#20,#80));
#20 = ADVANCED_FACE('',(#21,#22,#23),#40,.F.);
#21 = FACE_BOUND('',#24,.T.);
#22 = FACE_BOUND('',#25,.T.);
#23 = FACE_BOUND('',#26,.T.);
#24 = EDGE_LOOP('',(#100));
#25 = EDGE_LOOP('',(#101,#102,#103,#104));
#26 = EDGE_LOOP('',(#105,#106,#107,#108));
#100 = ORIENTED_EDGE('',*,*,#30,.T.);
#101 = ORIENTED_EDGE('',*,*,#31,.T.);
#102 = ORIENTED_EDGE('',*,*,#32,.T.);
#103 = ORIENTED_EDGE('',*,*,#33,.T.);
#104 = ORIENTED_EDGE('',*,*,#34,.T.);
#105 = ORIENTED_EDGE('',*,*,#35,.T.);
#106 = ORIENTED_EDGE('',*,*,#36,.T.);
#107 = ORIENTED_EDGE('',*,*,#37,.F.);
#108 = ORIENTED_EDGE('',*,*,#38,.F.);
#30 = EDGE_CURVE('',#50,#50,#60,.T.);
#31 = EDGE_CURVE('',#51,#52,#61,.T.);
#32 = EDGE_CURVE('',#52,#53,#62,.T.);
#33 = EDGE_CURVE('',#53,#54,#63,.T.);
#34 = EDGE_CURVE('',#54,#51,#64,.T.);
#35 = EDGE_CURVE('',#55,#56,#65,.T.);
#36 = EDGE_CURVE('',#56,#57,#66,.T.);
#37 = EDGE_CURVE('',#58,#57,#67,.T.);
#38 = EDGE_CURVE('',#55,#58,#68,.T.);
#40 = CYLINDRICAL_SURFACE('',#41,10.);
#41 = AXIS2_PLACEMENT_3D('',#42,#13,#14);
#42 = CARTESIAN_POINT('',(0.,0.,-5.));
#50 = VERTEX_POINT('',#200);
#51 = VERTEX_POINT('',#201);
#52 = VERTEX_POINT('',#202);
#53 = VERTEX_POINT('',#203);
#54 = VERTEX_POINT('',#204);
#55 = VERTEX_POINT('',#205);
#56 = VERTEX_POINT('',#206);
#57 = VERTEX_POINT('',#207);
#58 = VERTEX_POINT('',#208);
#200 = CARTESIAN_POINT('',(10.,0.,0.));
#201 = CARTESIAN_POINT('',(10.,0.,10.));
#202 = CARTESIAN_POINT('',(-10.,0.,10.));
#203 = CARTESIAN_POINT('',(-10.,0.,6.));
#204 = CARTESIAN_POINT('',(10.,0.,6.));
#205 = CARTESIAN_POINT('',(5.,8.660254037844387,2.));
#206 = CARTESIAN_POINT('',(-5.,8.660254037844387,2.));
#207 = CARTESIAN_POINT('',(-5.,8.660254037844387,5.));
#208 = CARTESIAN_POINT('',(5.,8.660254037844387,5.));
#60 = CIRCLE('',#210,10.);
#210 = AXIS2_PLACEMENT_3D('',#12,#13,#14);
#61 = CIRCLE('',#211,10.);
#211 = AXIS2_PLACEMENT_3D('',#212,#13,#14);
#212 = CARTESIAN_POINT('',(0.,0.,10.));
#62 = LINE('',#202,#213);
#213 = VECTOR('',#214,1.);
#214 = DIRECTION('',(0.,0.,-1.));
#63 = CIRCLE('',#215,10.);
#215 = AXIS2_PLACEMENT_3D('',#216,#13,#14);
#216 = CARTESIAN_POINT('',(0.,0.,6.));
#64 = LINE('',#204,#217);
#217 = VECTOR('',#13,1.);
#65 = CIRCLE('',#218,10.);
#218 = AXIS2_PLACEMENT_3D('',#219,#13,#14);
#219 = CARTESIAN_POINT('',(0.,0.,2.));
#66 = LINE('',#206,#217);
#67 = CIRCLE('',#220,10.);
#220 = AXIS2_PLACEMENT_3D('',#221,#13,#14);
#221 = CARTESIAN_POINT('',(0.,0.,5.));
#68 = LINE('',#205,#217);
#80 = ADVANCED_FACE('',(#81),#84,.F.);
#81 = FACE_BOUND('',#82,.T.);
#82 = EDGE_LOOP('',(#83));
#83 = ORIENTED_EDGE('',*,*,#30,.T.);
#84 = PLANE('',#210);
#900 = ( GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#904)) GLOBAL_UNIT_ASSIGNED_CONTEXT((#901,#902,#903)) REPRESENTATION_CONTEXT('Context #1','3D Context') );
#901 = ( LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.MILLI.,.METRE.) );
#902 = ( NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.) );
#903 = ( NAMED_UNIT(*) SI_UNIT($,.STERADIAN.) SOLID_ANGLE_UNIT() );
#904 = UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-07),#901,'distance_accuracy_value','accuracy');
ENDSEC;
END-ISO-10303-21;
";

        let doc = MonstertruckKernel
            .load_step_bytes(
                "stepped_holed_cyl.step",
                step.as_bytes(),
                DEFAULT_TESS_CHORD_TOL_MM,
            )
            .expect("load stepped holed periodic cylinder STEP");

        let cyl_face = doc
            .faces
            .iter()
            .find(|f| matches!(f.surface, SurfaceKind::Cylinder { .. }))
            .expect("cylindrical face present");

        assert!(
            cyl_face.aabb_mm.min.z.abs() <= 1e-4 && (cyl_face.aabb_mm.max.z - 10.0).abs() <= 1e-4,
            "cylinder Z bounds must stay strictly in [0.0, 10.0] (no -5.0 overshoot), got [{:.5}, {:.5}]",
            cyl_face.aabb_mm.min.z,
            cyl_face.aabb_mm.max.z
        );

        let expected_area = 150.0 * PI;
        let rel_err = (cyl_face.area_mm2 - expected_area).abs() / expected_area;
        assert!(
            rel_err < 0.02,
            "expected net cylinder area ≈ {expected_area:.3} mm², got {:.3} mm² (rel_err={rel_err:.4})",
            cyl_face.area_mm2
        );

        // Verify no triangles lie inside the interior cutout hole (θ ∈ (65°, 115°), Z ∈ (2.3, 4.7)).
        let hole_tris = doc
            .render_mesh
            .pick_triangles
            .iter()
            .filter(|t| t.face_id == cyl_face.id)
            .filter(|t| {
                let c = (t.v0_mm + t.v1_mm + t.v2_mm) / 3.0;
                let theta = c.y.atan2(c.x);
                c.z > 2.3
                    && c.z < 4.7
                    && theta > 65.0_f64.to_radians()
                    && theta < 115.0_f64.to_radians()
            })
            .count();
        assert_eq!(
            hole_tris, 0,
            "interior cutout window must be empty, found {hole_tris} triangles inside"
        );

        // Verify internal bore classification and inward-pointing normals + consistent winding.
        match cyl_face.surface {
            SurfaceKind::Cylinder {
                radius_mm,
                is_internal,
                ..
            } => {
                assert!((radius_mm - 10.0).abs() < 1e-3);
                assert!(is_internal, "same_sense = .F. cylinder must be internal");
            }
            other => panic!("expected Cylinder, got {other:?}"),
        }
        let mut checked = 0usize;
        for chunk in doc.render_mesh.indices.as_chunks::<3>().0 {
            let v0 = &doc.render_mesh.vertices[chunk[0] as usize];
            if v0.face_id != cyl_face.id.0 {
                continue;
            }
            let v1 = &doc.render_mesh.vertices[chunk[1] as usize];
            let v2 = &doc.render_mesh.vertices[chunk[2] as usize];
            let p0 = chip_math::DVec3::new(
                v0.position_mm[0] as f64,
                v0.position_mm[1] as f64,
                v0.position_mm[2] as f64,
            );
            let p1 = chip_math::DVec3::new(
                v1.position_mm[0] as f64,
                v1.position_mm[1] as f64,
                v1.position_mm[2] as f64,
            );
            let p2 = chip_math::DVec3::new(
                v2.position_mm[0] as f64,
                v2.position_mm[1] as f64,
                v2.position_mm[2] as f64,
            );
            let n0 = chip_math::DVec3::new(
                v0.normal[0] as f64,
                v0.normal[1] as f64,
                v0.normal[2] as f64,
            );
            let radial = chip_math::DVec3::new(p0.x, p0.y, 0.0).normalize();
            assert!(
                n0.dot(radial) < -0.99,
                "internal bore normal must point inward toward axis, got n·r = {:.4}",
                n0.dot(radial)
            );
            let geo = (p1 - p0).cross(p2 - p0).normalize_or_zero();
            if geo.length_squared() > 0.5 {
                assert!(
                    geo.dot(n0) > 0.9,
                    "triangle winding must agree with vertex normal, got geo·n = {:.4}",
                    geo.dot(n0)
                );
                checked += 1;
            }
        }
        assert!(
            checked > 100,
            "expected > 100 checked triangles, got {checked}"
        );
    }
}
