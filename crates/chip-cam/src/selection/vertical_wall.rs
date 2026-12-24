use chip_cad::{BRepFace, CadDocument, CurveKind, EdgeId, FaceId, SelectionBinding, SurfaceKind};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, DVec3, RigidFrame3};

use crate::{setup::ResolvedSetup, wcs::CamError};

use super::{ExtractedFeature25D, brep::BRepExtractAccum};

/// Maximum `|n_wcs.z|` for a vertical planar or vertical extruded NURBS wall (`~1.15°`).
pub(crate) const VERTICAL_WALL_NORMAL_Z_TOL: f64 = 0.02;

/// Minimum `|axis_wcs.z|` for a vertical cylindrical wall (`~2.56°`).
pub(crate) const VERTICAL_CYLINDER_AXIS_Z_MIN: f64 = 0.999;

/// Attempts to extract every resolved face of `binding` as an [`ExtractedFeature25D::VerticalWall`].
///
/// Returns `Ok(())` when every face resolved by `binding` (excluding any already extracted as a
/// horizontal planar face or modeled chamfer) is a valid vertical wall in Setup WCS:
/// 1. Planar vertical face (`|n_wcs.z| <= 0.02`)
/// 2. Vertical cylindrical face (`|axis_wcs.z| >= 0.999`), convex (external) or concave (internal),
///    preserving exact `ArcSegment2D::Arc` geometry
/// 3. Vertical extruded / ruled NURBS wall whose sampled triangle normals satisfy `|n_wcs.z| <= 0.02`
///
/// Otherwise returns `Err(CamError::FaceNotHorizontalInWcs { face_id, cos_z })` with an informative
/// `cos_z` measuring how far the face departs from horizontal/vertical.
pub(super) fn extract_vertical_wall_binding(
    acc: &mut BRepExtractAccum<'_>,
    binding: &SelectionBinding,
) -> Result<(), CamError> {
    let fids = acc.doc.resolve_face_bindings_all(binding);
    if fids.is_empty() {
        return Err(CamError::MissingSelectedEntity {
            index: binding.last_index,
        });
    }
    for fid in fids {
        if acc.highlight_faces.contains(&fid) {
            continue;
        }
        extract_single_vertical_wall(acc, fid, binding.last_index)?;
    }
    Ok(())
}

fn extract_single_vertical_wall(
    acc: &mut BRepExtractAccum<'_>,
    fid: FaceId,
    binding_index: u32,
) -> Result<(), CamError> {
    let doc = acc.doc;
    let setup = acc.setup;
    let face = doc.face(fid).ok_or(CamError::MissingSelectedEntity {
        index: binding_index,
    })?;

    let (bottom_z_wcs, top_z_wcs) =
        face_z_span_wcs(doc, face, &setup.frame).ok_or(CamError::FaceNotHorizontalInWcs {
            face_id: fid.0,
            cos_z: estimate_face_cos_z(doc, face, &setup.frame),
        })?;

    if top_z_wcs - bottom_z_wcs <= 1e-3 {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: fid.0,
            cos_z: estimate_face_cos_z(doc, face, &setup.frame),
        });
    }

    let extracted = match face.surface {
        SurfaceKind::Plane { origin_mm, normal } => extract_planar_vertical_wall(
            doc,
            face,
            setup,
            origin_mm,
            normal,
            bottom_z_wcs,
            top_z_wcs,
        ),
        SurfaceKind::Cylinder {
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
        } => extract_cylindrical_vertical_wall(
            doc,
            face,
            setup,
            axis_origin_mm,
            axis_dir,
            radius_mm,
            is_internal,
            bottom_z_wcs,
            top_z_wcs,
        ),
        SurfaceKind::OtherNurbs => {
            extract_nurbs_vertical_wall(doc, face, setup, bottom_z_wcs, top_z_wcs)
        }
        SurfaceKind::Cone { half_angle_rad, .. } => Err(CamError::FaceNotHorizontalInWcs {
            face_id: fid.0,
            cos_z: half_angle_rad.abs().sin(),
        }),
        SurfaceKind::Torus { .. } => Err(CamError::FaceNotHorizontalInWcs {
            face_id: fid.0,
            cos_z: estimate_face_cos_z(doc, face, &setup.frame),
        }),
    }?;

    if !acc.highlight_faces.contains(&fid) {
        acc.highlight_faces.push(fid);
    }
    acc.top_candidates.push(top_z_wcs);
    acc.bottom_candidates.push(bottom_z_wcs);
    acc.features.push(extracted);
    Ok(())
}

/// Estimates `|n_wcs.z|` for diagnostic reporting when a face is neither horizontal nor vertical.
pub(super) fn estimate_face_cos_z(doc: &CadDocument, face: &BRepFace, frame: &RigidFrame3) -> f64 {
    match face.surface {
        SurfaceKind::Plane { normal, .. } => frame
            .world_to_local_dir(normal.normalize_or_zero())
            .normalize_or_zero()
            .z
            .abs(),
        SurfaceKind::Cylinder { axis_dir, .. } => {
            let a = frame
                .world_to_local_dir(axis_dir.normalize_or_zero())
                .normalize_or_zero();
            // Max |n.z| on a cylinder with unit axis `a` equals `sqrt(1 - a.z^2)`.
            (1.0 - a.z * a.z).max(0.0).sqrt()
        }
        SurfaceKind::Cone { half_angle_rad, .. } => half_angle_rad.abs().sin(),
        SurfaceKind::Torus { .. } | SurfaceKind::OtherNurbs => {
            let mut max_nz = 0.0_f64;
            for tri in &doc.render_mesh.pick_triangles {
                if tri.face_id != face.id {
                    continue;
                }
                let n = (tri.v1_mm - tri.v0_mm).cross(tri.v2_mm - tri.v0_mm);
                if n.length_squared() <= 1e-12 {
                    continue;
                }
                let nz = frame.world_to_local_dir(n.normalize_or_zero()).z.abs();
                if nz > max_nz {
                    max_nz = nz;
                }
            }
            max_nz
        }
    }
}

fn collect_face_points_wcs(doc: &CadDocument, face: &BRepFace, frame: &RigidFrame3) -> Vec<DVec3> {
    let mut pts = Vec::new();
    for tri in &doc.render_mesh.pick_triangles {
        if tri.face_id == face.id {
            pts.push(frame.world_to_local_point(tri.v0_mm));
            pts.push(frame.world_to_local_point(tri.v1_mm));
            pts.push(frame.world_to_local_point(tri.v2_mm));
        }
    }
    for lid in face.outer_loop.iter().chain(face.inner_loops.iter()) {
        let Some(lp) = doc.brep_loop(*lid) else {
            continue;
        };
        for u in &lp.edges {
            if let Some(edge) = doc.edge(u.edge_id) {
                match edge.curve {
                    CurveKind::Line { start_mm, end_mm } => {
                        pts.push(frame.world_to_local_point(start_mm));
                        pts.push(frame.world_to_local_point(end_mm));
                    }
                    CurveKind::CircleArc {
                        start_mm, end_mm, ..
                    } => {
                        pts.push(frame.world_to_local_point(start_mm));
                        pts.push(frame.world_to_local_point(end_mm));
                    }
                    CurveKind::EllipseArc | CurveKind::OtherNurbs => {}
                }
            }
            if let Some(ep) = doc
                .render_mesh
                .edge_polylines
                .iter()
                .find(|ep| ep.edge_id == u.edge_id)
            {
                for &p in &ep.points_mm {
                    pts.push(frame.world_to_local_point(p));
                }
            }
        }
    }
    if pts.is_empty() && face.aabb_mm.is_valid() {
        let mn = face.aabb_mm.min;
        let mx = face.aabb_mm.max;
        for x in [mn.x, mx.x] {
            for y in [mn.y, mx.y] {
                for z in [mn.z, mx.z] {
                    pts.push(frame.world_to_local_point(DVec3::new(x, y, z)));
                }
            }
        }
    }
    pts
}

fn face_z_span_wcs(doc: &CadDocument, face: &BRepFace, frame: &RigidFrame3) -> Option<(f64, f64)> {
    let pts = collect_face_points_wcs(doc, face, frame);
    let mut z_min = f64::INFINITY;
    let mut z_max = f64::NEG_INFINITY;
    for p in pts {
        if p.z.is_finite() {
            z_min = z_min.min(p.z);
            z_max = z_max.max(p.z);
        }
    }
    if z_min.is_finite() && z_max.is_finite() && z_max >= z_min {
        Some((z_min, z_max))
    } else {
        None
    }
}

fn extract_planar_vertical_wall(
    doc: &CadDocument,
    face: &BRepFace,
    setup: &ResolvedSetup,
    origin_mm: DVec3,
    normal: DVec3,
    bottom_z_wcs: f64,
    top_z_wcs: f64,
) -> Result<ExtractedFeature25D, CamError> {
    let n_wcs = setup
        .frame
        .world_to_local_dir(normal.normalize_or_zero())
        .normalize_or_zero();
    if n_wcs.z.abs() > VERTICAL_WALL_NORMAL_Z_TOL {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: n_wcs.z.abs(),
        });
    }
    let n_xy = DVec2::new(n_wcs.x, n_wcs.y).normalize_or_zero();
    if n_xy.length_squared() < 0.5 {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: n_wcs.z.abs(),
        });
    }
    // Orient wall tangent so air (`+n_xy`) sits on the LEFT: `N_left(t_xy) = (-t_xy.y, t_xy.x) = n_xy`.
    let t_xy = DVec2::new(n_xy.y, -n_xy.x);

    let origin_wcs = setup.frame.world_to_local_point(origin_mm);
    let d_n = DVec2::new(origin_wcs.x, origin_wcs.y).dot(n_xy);

    let pts = collect_face_points_wcs(doc, face, &setup.frame);
    let mut s_min = f64::INFINITY;
    let mut s_max = f64::NEG_INFINITY;
    for p in pts {
        let p2 = DVec2::new(p.x, p.y);
        let s = p2.dot(t_xy);
        s_min = s_min.min(s);
        s_max = s_max.max(s);
    }
    if !s_min.is_finite() || !s_max.is_finite() || s_max - s_min <= 1e-4 {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: n_wcs.z.abs(),
        });
    }

    let p_start = n_xy * d_n + t_xy * s_min;
    let p_end = n_xy * d_n + t_xy * s_max;
    let wall_curve_wcs = ArcPolyline2D {
        segments: vec![ArcSegment2D::Line {
            start: p_start,
            end: p_end,
        }],
        closed: false,
    };

    Ok(ExtractedFeature25D::VerticalWall {
        source_face_id: Some(face.id),
        wall_curve_wcs,
        start_outward_normal_xy: n_xy,
        end_outward_normal_xy: n_xy,
        is_convex_arc: false,
        top_z_wcs,
        bottom_z_wcs,
        area_mm2: face.area_mm2,
    })
}

#[allow(clippy::too_many_arguments)]
fn extract_cylindrical_vertical_wall(
    doc: &CadDocument,
    face: &BRepFace,
    setup: &ResolvedSetup,
    axis_origin_mm: DVec3,
    axis_dir: DVec3,
    radius_mm: f64,
    is_internal: bool,
    bottom_z_wcs: f64,
    top_z_wcs: f64,
) -> Result<ExtractedFeature25D, CamError> {
    let axis_wcs = setup
        .frame
        .world_to_local_dir(axis_dir.normalize_or_zero())
        .normalize_or_zero();
    if axis_wcs.z.abs() < VERTICAL_CYLINDER_AXIS_Z_MIN
        || !radius_mm.is_finite()
        || radius_mm <= 1e-4
    {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: (1.0 - axis_wcs.z * axis_wcs.z).max(0.0).sqrt(),
        });
    }

    let c3 = setup.frame.world_to_local_point(axis_origin_mm);
    let center_xy = DVec2::new(c3.x, c3.y);

    // 1. Inspect coaxial horizontal `CircleArc` rim edges for exact full-circle detection & analytic endpoints.
    let mut has_full_circle_rim = false;
    let mut analytic_endpoint_angles: Vec<f64> = Vec::new();
    let mut covered_intervals: Vec<(f64, f64)> = Vec::new();

    for lid in face.outer_loop.iter().chain(face.inner_loops.iter()) {
        let Some(lp) = doc.brep_loop(*lid) else {
            continue;
        };
        for u in &lp.edges {
            let Some(edge) = doc.edge(u.edge_id) else {
                continue;
            };
            if let CurveKind::CircleArc {
                center_mm,
                normal,
                radius_mm: r_edge,
                start_mm,
                end_mm,
                is_full_circle,
            } = edge.curve
            {
                let en_wcs = setup
                    .frame
                    .world_to_local_dir(normal.normalize_or_zero())
                    .normalize_or_zero();
                if en_wcs.z.abs() < 0.98 {
                    continue;
                }
                let ec3 = setup.frame.world_to_local_point(center_mm);
                let ec2 = DVec2::new(ec3.x, ec3.y);
                let rad_tol = (0.02 * radius_mm).max(0.05);
                if ec2.distance(center_xy) > rad_tol || (r_edge - radius_mm).abs() > rad_tol {
                    continue;
                }
                if is_full_circle {
                    has_full_circle_rim = true;
                    continue;
                }
                let s3 = setup.frame.world_to_local_point(start_mm);
                let e3 = setup.frame.world_to_local_point(end_mm);
                let a_start = (s3.y - center_xy.y).atan2(s3.x - center_xy.x);
                let a_end = (e3.y - center_xy.y).atan2(e3.x - center_xy.x);
                analytic_endpoint_angles.push(a_start);
                analytic_endpoint_angles.push(a_end);

                // Sample intermediate angles along this rim edge polyline if available, otherwise
                // determine CCW span directly from the `CircleArc`'s `normal` sign in WCS Z.
                if let Some(ep) = doc
                    .render_mesh
                    .edge_polylines
                    .iter()
                    .find(|ep| ep.edge_id == u.edge_id)
                    && ep.points_mm.len() >= 2
                {
                    let mut prev_a: Option<f64> = None;
                    for &pt in &ep.points_mm {
                        let p3 = setup.frame.world_to_local_point(pt);
                        let a = (p3.y - center_xy.y).atan2(p3.x - center_xy.x);
                        if let Some(pa) = prev_a {
                            push_shortest_angle_interval(&mut covered_intervals, pa, a);
                        }
                        prev_a = Some(a);
                    }
                } else {
                    let ccw = en_wcs.z >= 0.0;
                    push_directed_angle_interval(&mut covered_intervals, a_start, a_end, ccw);
                }
            }
        }
    }

    // 2. Collect angular coverage from tessellated `pick_triangles` (robust even when rims are NURBS/polygonal).
    for tri in &doc.render_mesh.pick_triangles {
        if tri.face_id != face.id {
            continue;
        }
        let mut angs = [0.0_f64; 3];
        let verts = [tri.v0_mm, tri.v1_mm, tri.v2_mm];
        let mut valid = true;
        for (k, v) in verts.iter().enumerate() {
            let p3 = setup.frame.world_to_local_point(*v);
            let d = DVec2::new(p3.x - center_xy.x, p3.y - center_xy.y);
            if d.length_squared() <= 1e-10 {
                valid = false;
                break;
            }
            angs[k] = d.y.atan2(d.x);
        }
        if !valid {
            continue;
        }
        push_shortest_angle_interval(&mut covered_intervals, angs[0], angs[1]);
        push_shortest_angle_interval(&mut covered_intervals, angs[1], angs[2]);
        push_shortest_angle_interval(&mut covered_intervals, angs[2], angs[0]);
    }

    let is_convex_arc = !is_internal;
    let tau = std::f64::consts::TAU;

    if has_full_circle_rim {
        return Ok(build_full_cylinder_wall_feature(
            face,
            center_xy,
            radius_mm,
            is_convex_arc,
            bottom_z_wcs,
            top_z_wcs,
        ));
    }

    let Some(span) = merge_circle_angular_span(&covered_intervals) else {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: 0.0,
        });
    };

    if span.is_full_circle || span.ccw_sweep >= tau - 0.04 {
        return Ok(build_full_cylinder_wall_feature(
            face,
            center_xy,
            radius_mm,
            is_convex_arc,
            bottom_z_wcs,
            top_z_wcs,
        ));
    }

    // Snap tessellation endpoints to exact analytic `CircleArc` endpoints when within 2 degrees.
    let mut theta_ccw_start = span.ccw_start;
    let mut theta_ccw_end = span.ccw_start + span.ccw_sweep;
    if let Some(snapped) = snap_angle_to_candidates(theta_ccw_start, &analytic_endpoint_angles) {
        theta_ccw_start = snapped;
    }
    if let Some(snapped) = snap_angle_to_candidates(theta_ccw_end, &analytic_endpoint_angles) {
        let mut sweep = (snapped - theta_ccw_start).rem_euclid(tau);
        if sweep < 1e-4 {
            sweep = span.ccw_sweep;
        }
        theta_ccw_end = theta_ccw_start + sweep;
    }

    let sweep = (theta_ccw_end - theta_ccw_start).clamp(0.0, tau);
    if sweep <= 1e-4 {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: 0.0,
        });
    }

    // Orient arc with air (`+n_xy`) on the LEFT:
    // - Convex external cylinder (`is_internal == false`, air = `+radial`): travel CW (`ccw = false`)
    //   from `theta_ccw_end` down to `theta_ccw_start`.
    // - Concave internal cylinder (`is_internal == true`, air = `-radial`): travel CCW (`ccw = true`)
    //   from `theta_ccw_start` up to `theta_ccw_end`.
    let (a0, a1, ccw, radial_sign) = if is_convex_arc {
        (theta_ccw_end, theta_ccw_start, false, 1.0)
    } else {
        (theta_ccw_start, theta_ccw_end, true, -1.0)
    };

    let segments = build_arc_segments(center_xy, radius_mm, a0, a1, ccw);
    let start_outward_normal_xy = DVec2::new(a0.cos(), a0.sin()) * radial_sign;
    let end_outward_normal_xy = DVec2::new(a1.cos(), a1.sin()) * radial_sign;

    Ok(ExtractedFeature25D::VerticalWall {
        source_face_id: Some(face.id),
        wall_curve_wcs: ArcPolyline2D {
            segments,
            closed: false,
        },
        start_outward_normal_xy,
        end_outward_normal_xy,
        is_convex_arc,
        top_z_wcs,
        bottom_z_wcs,
        area_mm2: face.area_mm2,
    })
}

fn build_full_cylinder_wall_feature(
    face: &BRepFace,
    center_xy: DVec2,
    radius_mm: f64,
    is_convex_arc: bool,
    bottom_z_wcs: f64,
    top_z_wcs: f64,
) -> ExtractedFeature25D {
    let ccw = !is_convex_arc;
    let radial_sign = if is_convex_arc { 1.0 } else { -1.0 };
    let p_r = center_xy + DVec2::new(radius_mm, 0.0);
    let p_l = center_xy - DVec2::new(radius_mm, 0.0);
    let segments = vec![
        ArcSegment2D::Arc {
            start: p_r,
            end: p_l,
            center: center_xy,
            radius: radius_mm,
            ccw,
        },
        ArcSegment2D::Arc {
            start: p_l,
            end: p_r,
            center: center_xy,
            radius: radius_mm,
            ccw,
        },
    ];
    let n = DVec2::new(radial_sign, 0.0);
    ExtractedFeature25D::VerticalWall {
        source_face_id: Some(face.id),
        wall_curve_wcs: ArcPolyline2D {
            segments,
            closed: true,
        },
        start_outward_normal_xy: n,
        end_outward_normal_xy: n,
        is_convex_arc,
        top_z_wcs,
        bottom_z_wcs,
        area_mm2: face.area_mm2,
    }
}

/// Splits an arc from angle `a0` to `a1` into equal sub-arcs of at most `180°` each (`<= PI`).
fn build_arc_segments(
    center: DVec2,
    radius: f64,
    a0: f64,
    a1: f64,
    ccw: bool,
) -> Vec<ArcSegment2D> {
    let tau = std::f64::consts::TAU;
    let signed_sweep = if ccw {
        let s = (a1 - a0).rem_euclid(tau);
        if s < 1e-9 { tau } else { s }
    } else {
        let s = (a0 - a1).rem_euclid(tau);
        if s < 1e-9 { -tau } else { -s }
    };
    let n_segs = (signed_sweep.abs() / (std::f64::consts::PI * 0.99))
        .ceil()
        .max(1.0) as usize;
    let da = signed_sweep / (n_segs as f64);
    let mut segs = Vec::with_capacity(n_segs);
    for k in 0..n_segs {
        let th0 = a0 + da * (k as f64);
        let th1 = if k + 1 == n_segs {
            a0 + signed_sweep
        } else {
            a0 + da * ((k + 1) as f64)
        };
        segs.push(ArcSegment2D::Arc {
            start: center + DVec2::new(radius * th0.cos(), radius * th0.sin()),
            end: center + DVec2::new(radius * th1.cos(), radius * th1.sin()),
            center,
            radius,
            ccw,
        });
    }
    segs
}

fn push_shortest_angle_interval(intervals: &mut Vec<(f64, f64)>, a: f64, b: f64) {
    let tau = std::f64::consts::TAU;
    let a = a.rem_euclid(tau);
    let b = b.rem_euclid(tau);
    let diff = (b - a).rem_euclid(tau);
    if diff <= 1e-9 || (tau - diff) <= 1e-9 {
        return;
    }
    if diff <= std::f64::consts::PI {
        push_wrapped_interval(intervals, a, a + diff);
    } else {
        push_wrapped_interval(intervals, b, b + (tau - diff));
    }
}

fn push_directed_angle_interval(
    intervals: &mut Vec<(f64, f64)>,
    a_start: f64,
    a_end: f64,
    ccw: bool,
) {
    let tau = std::f64::consts::TAU;
    let a0 = a_start.rem_euclid(tau);
    let a1 = a_end.rem_euclid(tau);
    if ccw {
        let sweep = (a1 - a0).rem_euclid(tau);
        if sweep > 1e-6 {
            push_wrapped_interval(intervals, a0, a0 + sweep);
        }
    } else {
        let sweep = (a0 - a1).rem_euclid(tau);
        if sweep > 1e-6 {
            push_wrapped_interval(intervals, a1, a1 + sweep);
        }
    }
}

fn push_wrapped_interval(intervals: &mut Vec<(f64, f64)>, lo: f64, hi: f64) {
    let tau = std::f64::consts::TAU;
    if hi <= tau {
        intervals.push((lo, hi));
    } else {
        intervals.push((lo, tau));
        intervals.push((0.0, hi - tau));
    }
}

struct MergedCircleSpan {
    ccw_start: f64,
    ccw_sweep: f64,
    is_full_circle: bool,
}

fn merge_circle_angular_span(raw: &[(f64, f64)]) -> Option<MergedCircleSpan> {
    if raw.is_empty() {
        return None;
    }
    let tau = std::f64::consts::TAU;
    let mut sorted: Vec<(f64, f64)> = raw
        .iter()
        .copied()
        .filter(|(a, b)| a.is_finite() && b.is_finite() && *b > *a)
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut merged: Vec<(f64, f64)> = Vec::with_capacity(sorted.len());
    for (lo, hi) in sorted {
        if let Some(last) = merged.last_mut()
            && lo <= last.1 + 0.02
        {
            last.1 = last.1.max(hi);
        } else {
            merged.push((lo, hi));
        }
    }
    if merged.len() >= 2 {
        let first_lo = merged[0].0;
        let last_hi = merged[merged.len() - 1].1;
        if first_lo <= 0.02 && last_hi >= tau - 0.02 {
            // Wrap-around merge: join last interval with first interval.
            let last_lo = merged.pop().map_or(0.0, |v| v.0);
            if let Some(first) = merged.first_mut() {
                first.0 = last_lo - tau;
            }
        }
    }

    if merged.len() == 1 {
        let (lo, hi) = merged[0];
        let sweep = (hi - lo).clamp(0.0, tau);
        return Some(MergedCircleSpan {
            ccw_start: lo.rem_euclid(tau),
            ccw_sweep: sweep,
            is_full_circle: sweep >= tau - 0.04,
        });
    }

    // Multiple disjoint intervals (e.g. minor numerical seam gap): find the LARGEST empty gap on S^1.
    let mut best_gap = -1.0_f64;
    let mut best_gap_end = 0.0_f64;
    for i in 0..merged.len() {
        let cur_end = merged[i].1;
        let next_start = if i + 1 < merged.len() {
            merged[i + 1].0
        } else {
            merged[0].0 + tau
        };
        let gap = (next_start - cur_end).max(0.0);
        if gap > best_gap {
            best_gap = gap;
            best_gap_end = next_start.rem_euclid(tau);
        }
    }
    let sweep = (tau - best_gap).clamp(0.0, tau);
    Some(MergedCircleSpan {
        ccw_start: best_gap_end,
        ccw_sweep: sweep,
        is_full_circle: best_gap <= 0.04,
    })
}

fn snap_angle_to_candidates(angle: f64, candidates: &[f64]) -> Option<f64> {
    let tau = std::f64::consts::TAU;
    let a = angle.rem_euclid(tau);
    let mut best: Option<(f64, f64)> = None;
    for &c in candidates {
        let cn = c.rem_euclid(tau);
        let d = (a - cn).rem_euclid(tau);
        let err = d.min(tau - d);
        if err <= 2.5_f64.to_radians() && best.is_none_or(|(prev, _)| err < prev) {
            best = Some((err, cn));
        }
    }
    best.map(|(_, c)| c)
}

fn extract_nurbs_vertical_wall(
    doc: &CadDocument,
    face: &BRepFace,
    setup: &ResolvedSetup,
    bottom_z_wcs: f64,
    top_z_wcs: f64,
) -> Result<ExtractedFeature25D, CamError> {
    // Verify verticality across tessellated triangles of this NURBS face:
    // require area-weighted mean `|n_wcs.z| <= 0.02` AND at most 1% of face area exceeding `0.05`
    // (tolerating microscopic boundary-stitching slivers on curved STEP tessellations while cleanly
    // rejecting every genuinely sloped or drafted surface).
    let mut tri_samples: Vec<(DVec2, DVec2)> = Vec::new(); // (centroid_xy, outward_normal_xy)
    let mut max_nz = 0.0_f64;
    let mut weighted_nz_sum = 0.0_f64;
    let mut sloped_area_sum = 0.0_f64;
    let mut total_area = 0.0_f64;
    for tri in &doc.render_mesh.pick_triangles {
        if tri.face_id != face.id {
            continue;
        }
        let n_world = (tri.v1_mm - tri.v0_mm).cross(tri.v2_mm - tri.v0_mm);
        let double_area = n_world.length();
        if double_area <= 1e-6 {
            continue;
        }
        let n_wcs = setup
            .frame
            .world_to_local_dir(n_world / double_area)
            .normalize_or_zero();
        let nz = n_wcs.z.abs();
        max_nz = max_nz.max(nz);
        if nz > 0.05 {
            sloped_area_sum += double_area;
        }
        weighted_nz_sum += nz * double_area;
        total_area += double_area;
        let c3 = setup
            .frame
            .world_to_local_point((tri.v0_mm + tri.v1_mm + tri.v2_mm) / 3.0);
        let n_xy = DVec2::new(n_wcs.x, n_wcs.y).normalize_or_zero();
        if n_xy.length_squared() > 0.5 && nz <= 0.05 {
            tri_samples.push((DVec2::new(c3.x, c3.y), n_xy));
        }
    }
    if tri_samples.is_empty()
        || total_area <= 1e-6
        || (weighted_nz_sum / total_area) > VERTICAL_WALL_NORMAL_Z_TOL
        || (sloped_area_sum / total_area) > 0.01
    {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: if total_area > 1e-6 {
                (weighted_nz_sum / total_area).max(max_nz)
            } else {
                max_nz
            },
        });
    }

    // Prefer slicing `pick_triangles` at mid-Z so the extracted NURBS wall curve matches the
    // full tessellation resolution of the solid surface (avoiding coarser `edge_polylines` chords
    // clipping surface vertices); fall back to horizontal rim edges when no mid-Z slice exists.
    let band = (0.05 * (top_z_wcs - bottom_z_wcs)).clamp(0.02, 0.25);
    let mut wall_curve =
        slice_face_triangles_at_z_xy(doc, face.id, &setup.frame, 0.5 * (bottom_z_wcs + top_z_wcs))
            .or_else(|| extract_nurbs_rim_curve_xy(doc, face, &setup.frame, top_z_wcs, band))
            .or_else(|| extract_nurbs_rim_curve_xy(doc, face, &setup.frame, bottom_z_wcs, band))
            .ok_or(CamError::FaceNotHorizontalInWcs {
                face_id: face.id.0,
                cos_z: max_nz,
            })?;

    if wall_curve.segments.is_empty() || wall_curve.perimeter() <= 1e-3 {
        return Err(CamError::FaceNotHorizontalInWcs {
            face_id: face.id.0,
            cos_z: max_nz,
        });
    }

    // Orient `wall_curve` so air (`+n_xy`) is on the LEFT (`N_left · n_tri_xy > 0`).
    let mut dot_sum = 0.0_f64;
    for seg in &wall_curve.segments {
        if let Some((mid, tan)) = seg.eval_at(0.5) {
            let n_left = DVec2::new(-tan.y, tan.x);
            if let Some((_, tri_n)) = tri_samples.iter().min_by(|(ca, _), (cb, _)| {
                ca.distance_squared(mid)
                    .total_cmp(&cb.distance_squared(mid))
            }) {
                dot_sum += n_left.dot(*tri_n) * seg.length();
            }
        }
    }
    if dot_sum < 0.0 {
        wall_curve = wall_curve.reverse();
    }

    let start_outward_normal_xy = wall_curve
        .sample_at_fraction(0.0)
        .map(|(_, t)| DVec2::new(-t.y, t.x).normalize_or_zero())
        .unwrap_or(DVec2::X);
    let end_outward_normal_xy = wall_curve
        .sample_at_fraction(1.0)
        .map(|(_, t)| DVec2::new(-t.y, t.x).normalize_or_zero())
        .unwrap_or(start_outward_normal_xy);

    Ok(ExtractedFeature25D::VerticalWall {
        source_face_id: Some(face.id),
        wall_curve_wcs: wall_curve,
        start_outward_normal_xy,
        end_outward_normal_xy,
        is_convex_arc: false,
        top_z_wcs,
        bottom_z_wcs,
        area_mm2: face.area_mm2,
    })
}

fn extract_nurbs_rim_curve_xy(
    doc: &CadDocument,
    face: &BRepFace,
    frame: &RigidFrame3,
    target_z_wcs: f64,
    band: f64,
) -> Option<ArcPolyline2D> {
    let mut raw_segs: Vec<(DVec2, DVec2)> = Vec::new();
    for lid in face.outer_loop.iter().chain(face.inner_loops.iter()) {
        let Some(lp) = doc.brep_loop(*lid) else {
            continue;
        };
        for u in &lp.edges {
            let Some(pts2) = horizontal_edge_points_xy(doc, u.edge_id, frame, target_z_wcs, band)
            else {
                continue;
            };
            for pair in pts2.windows(2) {
                if pair[0].distance(pair[1]) > 1e-4 {
                    raw_segs.push((pair[0], pair[1]));
                }
            }
        }
    }
    chain_2d_segments_to_polyline(raw_segs)
}

fn horizontal_edge_points_xy(
    doc: &CadDocument,
    edge_id: EdgeId,
    frame: &RigidFrame3,
    target_z_wcs: f64,
    band: f64,
) -> Option<Vec<DVec2>> {
    if let Some(ep) = doc
        .render_mesh
        .edge_polylines
        .iter()
        .find(|ep| ep.edge_id == edge_id)
        && ep.points_mm.len() >= 2
    {
        let mut pts2 = Vec::with_capacity(ep.points_mm.len());
        for &p in &ep.points_mm {
            let p3 = frame.world_to_local_point(p);
            if (p3.z - target_z_wcs).abs() > band {
                return None;
            }
            pts2.push(DVec2::new(p3.x, p3.y));
        }
        return Some(pts2);
    }
    let edge = doc.edge(edge_id)?;
    if let CurveKind::Line { start_mm, end_mm } = edge.curve {
        let a = frame.world_to_local_point(start_mm);
        let b = frame.world_to_local_point(end_mm);
        if (a.z - target_z_wcs).abs() <= band && (b.z - target_z_wcs).abs() <= band {
            return Some(vec![DVec2::new(a.x, a.y), DVec2::new(b.x, b.y)]);
        }
    }
    None
}

fn slice_face_triangles_at_z_xy(
    doc: &CadDocument,
    face_id: FaceId,
    frame: &RigidFrame3,
    z_slice: f64,
) -> Option<ArcPolyline2D> {
    let mut raw_segs: Vec<(DVec2, DVec2)> = Vec::new();
    for tri in &doc.render_mesh.pick_triangles {
        if tri.face_id != face_id {
            continue;
        }
        let v = [
            frame.world_to_local_point(tri.v0_mm),
            frame.world_to_local_point(tri.v1_mm),
            frame.world_to_local_point(tri.v2_mm),
        ];
        let mut hits = [DVec2::ZERO; 2];
        let mut count = 0usize;
        for &(i, j) in &[(0, 1), (1, 2), (2, 0)] {
            let za = v[i].z - z_slice;
            let zb = v[j].z - z_slice;
            if (za >= 0.0 && zb < 0.0) || (za < 0.0 && zb >= 0.0) {
                let t = za / (za - zb);
                let p = v[i].lerp(v[j], t);
                if count < 2 {
                    hits[count] = DVec2::new(p.x, p.y);
                    count += 1;
                }
            }
        }
        if count == 2 && hits[0].distance(hits[1]) > 1e-4 {
            raw_segs.push((hits[0], hits[1]));
        }
    }
    chain_2d_segments_to_polyline(raw_segs)
}

fn chain_2d_segments_to_polyline(mut segs: Vec<(DVec2, DVec2)>) -> Option<ArcPolyline2D> {
    if segs.is_empty() {
        return None;
    }
    let tol = 0.05_f64;
    let mut used = vec![false; segs.len()];
    let mut best_chain: Vec<DVec2> = Vec::new();

    for start_idx in 0..segs.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let mut chain = vec![segs[start_idx].0, segs[start_idx].1];

        // Extend forward from chain end.
        loop {
            let cur_end = *chain.last()?;
            let mut next_match: Option<(usize, bool, f64)> = None;
            for (i, &(a, b)) in segs.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let da = cur_end.distance(a);
                if da <= tol && next_match.is_none_or(|(_, _, prev)| da < prev) {
                    next_match = Some((i, false, da));
                }
                let db = cur_end.distance(b);
                if db <= tol && next_match.is_none_or(|(_, _, prev)| db < prev) {
                    next_match = Some((i, true, db));
                }
            }
            if let Some((i, flip, _)) = next_match {
                used[i] = true;
                let next_pt = if flip { segs[i].0 } else { segs[i].1 };
                if cur_end.distance(next_pt) > 1e-5 {
                    chain.push(next_pt);
                }
            } else {
                break;
            }
        }

        // Extend backward from chain start.
        loop {
            let cur_start = chain[0];
            let mut prev_match: Option<(usize, bool, f64)> = None;
            for (i, &(a, b)) in segs.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let db = cur_start.distance(b);
                if db <= tol && prev_match.is_none_or(|(_, _, prev)| db < prev) {
                    prev_match = Some((i, false, db));
                }
                let da = cur_start.distance(a);
                if da <= tol && prev_match.is_none_or(|(_, _, prev)| da < prev) {
                    prev_match = Some((i, true, da));
                }
            }
            if let Some((i, flip, _)) = prev_match {
                used[i] = true;
                let prev_pt = if flip { segs[i].1 } else { segs[i].0 };
                if cur_start.distance(prev_pt) > 1e-5 {
                    chain.insert(0, prev_pt);
                }
            } else {
                break;
            }
        }

        if chain.len() > best_chain.len() {
            best_chain = chain;
        }
    }
    let _ = &mut segs;
    if best_chain.len() < 2 {
        return None;
    }

    let closed = best_chain.len() >= 4
        && best_chain
            .first()
            .zip(best_chain.last())
            .is_some_and(|(a, b)| a.distance(*b) <= tol);
    if closed
        && let Some(&first) = best_chain.first()
        && let Some(last) = best_chain.last_mut()
    {
        *last = first;
    }

    let mut segments = Vec::with_capacity(best_chain.len().saturating_sub(1));
    for w in best_chain.windows(2) {
        if w[0].distance(w[1]) > 1e-5 {
            segments.push(ArcSegment2D::Line {
                start: w[0],
                end: w[1],
            });
        }
    }
    if segments.is_empty() {
        return None;
    }
    Some(ArcPolyline2D { segments, closed })
}
