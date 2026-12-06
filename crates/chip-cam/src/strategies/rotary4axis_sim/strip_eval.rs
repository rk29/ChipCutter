//! Exact `f64` 4-axis strip evaluation, adaptive gouge-free chord refinement,
//! convex-safe decimation, and safe link/plunge helpers.

use chip_math::DVec3;
use rayon::prelude::*;

use crate::{
    cl_data::MotionRole,
    rotary::{
        ResolvedRotaryConfig, RotaryAxisKind, drop_cutter_rotary_z_rel,
        eval_rotary_stock_z_rel_under_cutter,
    },
    surface3d::{SurfaceCutterProfile, SurfaceMesh3D},
    toolpath::ToolpathBuilder,
};

use super::offset_field::CrossOffsetField;

#[inline]
pub(super) fn off_center_wcs(
    rot: &ResolvedRotaryConfig,
    u_axial: f64,
    c_cross: f64,
    z_rel: f64,
) -> DVec3 {
    let z_wcs = rot.center_wcs.z + z_rel;
    match rot.axis {
        RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => {
            DVec3::new(u_axial, rot.center_wcs.y + c_cross, z_wcs)
        }
        RotaryAxisKind::YAxis => DVec3::new(rot.center_wcs.x + c_cross, u_axial, z_wcs),
    }
}

#[inline]
pub(super) fn clamp_to_shell(c_cross: f64, z_surf: f64, r_ceil: f64) -> f64 {
    let z_shell = if r_ceil < 0.0 {
        r_ceil
    } else {
        (r_ceil * r_ceil - c_cross * c_cross).max(0.0).sqrt()
    };
    z_surf.max(z_shell)
}

/// Evaluates exact `(u, theta_deg, c_cross, z_rel)` in parallel along a sequence of `(u, theta_deg)`
/// coordinates, then recursively refines every chord whose midpoint deviates from exact `f64`
/// off-centerline drop-cutter contact (guarding both convex peaks `> 4 µm` and concave valleys).
#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_and_refine_4axis_strip(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    coords: &[(f64, f64)],
    r_floor: f64,
    has_eccentric_voids: bool,
    smooth_tol: f64,
) -> Vec<(f64, f64, f64, f64)> {
    if coords.is_empty() {
        return Vec::new();
    }

    let evaluated: Vec<(f64, f64, f64, f64)> = coords
        .par_iter()
        .map(|&(u, th)| {
            let c = c_field.sample(u, th);
            let z_floor = c_field.z_floor_at(u, th, r_floor);
            let z = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u, c, th, z_floor);
            (u, th, c, z)
        })
        .collect();

    if evaluated.len() <= 1 {
        return evaluated;
    }

    let concave_tol = smooth_tol.clamp(0.004, 0.015);
    let inserted: Vec<Vec<(f64, f64, f64, f64)>> = (0..(evaluated.len() - 1))
        .into_par_iter()
        .map(|i| {
            let mut mid_pts = Vec::new();
            refine_4axis_segment(
                base_mesh,
                rot,
                cutter,
                c_field,
                r_floor,
                has_eccentric_voids,
                evaluated[i],
                evaluated[i + 1],
                concave_tol,
                0,
                &mut mid_pts,
            );
            mid_pts
        })
        .collect();

    let extra: usize = inserted.iter().map(Vec::len).sum();
    let mut out = Vec::with_capacity(evaluated.len() + extra);
    for (i, seg_mids) in inserted.into_iter().enumerate() {
        out.push(evaluated[i]);
        out.extend(seg_mids);
    }
    if let Some(&last) = evaluated.last() {
        out.push(last);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn refine_4axis_segment(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    r_floor: f64,
    has_eccentric_voids: bool,
    a: (f64, f64, f64, f64),
    b: (f64, f64, f64, f64),
    concave_tol: f64,
    depth: u8,
    out: &mut Vec<(f64, f64, f64, f64)>,
) {
    let max_depth = if (b.3 - a.3).abs() > 0.25 || (has_eccentric_voids && (b.2 - a.2).abs() > 0.25)
    {
        8
    } else {
        4
    };
    if depth >= max_depth {
        return;
    }
    let d_u = (b.0 - a.0).abs();
    let d_th = (b.1 - a.1).abs();
    let d_z = (b.3 - a.3).abs();
    let d_c = (b.2 - a.2).abs();
    if d_th <= 0.35 && d_z <= 0.015 && d_c <= 0.02 && (d_th > 1e-6 || d_u <= 0.05) {
        return;
    }

    let u_mid = 0.5 * (a.0 + b.0);
    let th_mid = 0.5 * (a.1 + b.1);
    let c_mid = c_field.sample(u_mid, th_mid);
    let z_floor_mid = c_field.z_floor_at(u_mid, th_mid, r_floor);
    let z_mid = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_mid, c_mid, th_mid, z_floor_mid);

    let c_chord = 0.5 * (a.2 + b.2);
    let z_chord = 0.5 * (a.3 + b.3);
    // Also verify exact contact at the linearly interpolated cross-axis offset `c_chord`
    let z_at_chord_c = if (c_mid - c_chord).abs() > 1e-4 {
        drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_mid, c_chord, th_mid, z_floor_mid)
    } else {
        z_mid
    };

    let convex_err = (z_mid - z_chord).max(z_at_chord_c - z_chord);
    let concave_err = z_chord - z_mid;
    let cross_err = (c_mid - c_chord).abs();

    let mut needs_split =
        convex_err > 0.0025 || concave_err > concave_tol || cross_err > concave_tol.min(0.006);
    // On pure-axial strips/links (`d_th == 0`) crossing steep vertical cliffs, or on eccentric
    // multi-throw transitions (`|d_z| > 0.25` or `|d_c| > 0.25`), also check quarter-points so
    // asymmetric crank-web walls and off-axis shoulders never clip or bridge (leaves centered
    // full-turn spirals 100% bit-identical).
    if !needs_split
        && ((d_th <= 1e-6 && d_z > 0.25) || (has_eccentric_voids && (d_z > 0.25 || d_c > 0.25)))
    {
        for t in [0.25_f64, 0.75] {
            let u_q = a.0 + t * (b.0 - a.0);
            let th_q = a.1 + t * (b.1 - a.1);
            let c_q = a.2 + t * (b.2 - a.2);
            let z_floor_q = c_field.z_floor_at(u_q, th_q, r_floor);
            let z_q = drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_q, c_q, th_q, z_floor_q);
            let z_c = a.3 + t * (b.3 - a.3);
            if (z_q - z_c) > 0.0025 || (has_eccentric_voids && (z_c - z_q) > concave_tol) {
                needs_split = true;
                break;
            }
        }
    }

    if needs_split {
        let mid = (u_mid, th_mid, c_mid, z_mid);
        refine_4axis_segment(
            base_mesh,
            rot,
            cutter,
            c_field,
            r_floor,
            has_eccentric_voids,
            a,
            mid,
            concave_tol,
            depth + 1,
            out,
        );
        out.push(mid);
        refine_4axis_segment(
            base_mesh,
            rot,
            cutter,
            c_field,
            r_floor,
            has_eccentric_voids,
            mid,
            b,
            concave_tol,
            depth + 1,
            out,
        );
    }
}

pub(super) fn surface_radius_bounds(pts: &[(f64, f64, f64, f64)]) -> (f64, f64) {
    let mut r_min = f64::INFINITY;
    let mut r_max = 0.0_f64;
    for &(_, _, c, z) in pts {
        let r_mag = z.hypot(c);
        let r_eff = if z < 0.0 { z } else { r_mag };
        r_min = r_min.min(r_eff);
        r_max = r_max.max(r_mag);
    }
    (r_min, r_max)
}

pub(super) fn mesh_max_radius_clear(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    stock_to_leave_radial_mm: f64,
) -> f64 {
    let (e1, e2, _) = rot.axis.basis();
    let mesh_r = base_mesh.vertices.iter().fold(0.0_f64, |acc, &v| {
        let rel = v - rot.center_wcs;
        acc.max(rel.dot(e1).hypot(rel.dot(e2)))
    });
    mesh_r + cutter.stock_axial_mm.max(stock_to_leave_radial_mm).max(0.0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_safe_link_and_plunge_4ax(
    builder: &mut ToolpathBuilder,
    stock: &crate::stock::ResolvedStockGeometry,
    rot: &ResolvedRotaryConfig,
    u0: f64,
    th0: f64,
    c0: f64,
    z0: f64,
    z_link: f64,
    r_stock_bound: f64,
    tool_r: f64,
    stepover_mm: f64,
    tool_d: f64,
    plunge_feed: f64,
) {
    let p0 = off_center_wcs(rot, u0, c0, z0);
    let z_travel = builder
        .current_pos()
        .map_or(z_link, |last| last.z.max(z_link));
    if let Some(last) = builder.current_pos()
        && last.z < z_travel - 1e-4
    {
        builder.rotary_rapid_to(
            DVec3::new(last.x, last.y, z_travel),
            builder.current_rotary_deg(),
        );
    }
    builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, z_travel), th0);

    let z_stock_entry =
        eval_rotary_stock_z_rel_under_cutter(stock, rot, u0, c0, tool_r, th0).min(r_stock_bound);
    let approach_margin = 2.0
        + if stepover_mm < tool_d * 0.95 {
            tool_r.min(0.5 * stepover_mm)
        } else {
            0.0
        };
    let z_approach = rot.center_wcs.z + (z0.max(z_stock_entry) + approach_margin);
    if z_travel > z_approach + 0.5 {
        builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, z_approach), th0);
    }
    builder.rotary_linear_to(
        p0,
        th0,
        plunge_feed,
        c0.hypot(z0).max(1.0),
        MotionRole::Plunge,
    );
}

/// Conservative 4-axis chord decimation in `(u, theta_deg, c_cross, z_rel)` space:
/// never dips `> 2 µm` below convex ridges in `z`, preserves cross-axis `c_cross` accuracy within
/// `tol_mm`, and keeps angular spans `<= 1.5°` on curved contours (`<= 4.0°` on constant-radius zones).
pub(super) fn decimate_4axis_strip(
    pts: &[(f64, f64, f64, f64)],
    tol_mm: f64,
) -> Vec<(f64, f64, f64, f64)> {
    if pts.len() <= 2 || tol_mm <= 1e-7 {
        return pts.to_vec();
    }
    let mut out = Vec::with_capacity(pts.len());
    out.push(pts[0]);
    let mut anchor_idx = 0usize;

    let is_roughing = tol_mm >= 0.04;
    let convex_tol = if is_roughing { 0.002 } else { 0.0015 };
    let cross_tol = if is_roughing {
        tol_mm.min(0.05)
    } else {
        tol_mm.min(0.005)
    };
    let max_ang_curved = if is_roughing { 5.0 } else { 1.5 };
    let max_ang_flat = if is_roughing { 10.0 } else { 4.0 };
    for i in 1..(pts.len() - 1) {
        let a = pts[anchor_idx];
        let b = pts[i + 1];
        let curved = (b.3 - a.3).abs() > 1e-3 || (b.2 - a.2).abs() > 1e-3 || a.2.abs() > 0.5;
        let max_ang = if curved { max_ang_curved } else { max_ang_flat };
        if (b.1 - a.1).abs() > max_ang {
            out.push(pts[i]);
            anchor_idx = i;
            continue;
        }
        let du = b.0 - a.0;
        let dth = b.1 - a.1;
        let denom = du.hypot(dth);
        let mut exceeds = false;
        for &(pu, pth, pc, pz) in &pts[(anchor_idx + 1)..=i] {
            let t = if denom > 1e-12 {
                (((pu - a.0) * du + (pth - a.1) * dth) / (denom * denom)).clamp(0.0, 1.0)
            } else {
                0.5
            };
            let c_interp = a.2 + t * (b.2 - a.2);
            let z_interp = a.3 + t * (b.3 - a.3);
            if (pz - z_interp) > convex_tol
                || (z_interp - pz) > tol_mm
                || (pc - c_interp).abs() > cross_tol
            {
                exceeds = true;
                break;
            }
        }
        if exceeds {
            out.push(pts[i]);
            anchor_idx = i;
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}
