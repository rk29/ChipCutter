//! Under-axis tip dip reach budgeting and eccentric centerline void tangent probing
//! for simultaneous 4-axis milling.

use crate::{
    rotary::{ResolvedRotaryConfig, drop_cutter_rotary_z_rel},
    strategies::StrategyExecContext,
    surface3d::{SurfaceCutterProfile, SurfaceCutterShape, SurfaceMesh3D},
};

use super::strip_eval::mesh_max_radius_clear;

#[inline]
fn cutter_corner_radius_mm(cutter: &SurfaceCutterProfile) -> f64 {
    match cutter.shape {
        SurfaceCutterShape::Ball { radius_mm } => radius_mm,
        SurfaceCutterShape::TaperedBall { ball_radius_mm, .. } => ball_radius_mm,
        SurfaceCutterShape::BullNose {
            corner_radius_mm, ..
        } => corner_radius_mm,
        SurfaceCutterShape::Flat { .. } | SurfaceCutterShape::TaperedVBit { .. } => 0.0,
    }
}

/// Computes the collision-checked negative tip height allowance `z_rel_min <= r_floor` (`mm`
/// relative to `rot.center_wcs.z`) for off-axis / eccentric centerline voids so ball- and
/// bull-nose cutters can bring their cutting equator down to `Z = rot.center_wcs.z` without
/// holder or shank interference.
pub(super) fn compute_under_axis_z_rel_min(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    r_floor: f64,
) -> f64 {
    if ctx.heights.bottom_z_wcs >= rot.center_wcs.z - 1e-4 {
        return r_floor;
    }
    let desired_dip = cutter_corner_radius_mm(cutter).max(0.5 * cutter.max_radius_mm());
    let bottom_budget = (rot.center_wcs.z - ctx.heights.bottom_z_wcs).max(0.0);
    let asm_prof = SurfaceCutterProfile::from_tool(
        ctx.tool,
        ctx.passes.stock_to_leave_radial.value_mm,
        ctx.passes.stock_to_leave_axial.value_mm,
        0.5,
    );
    let r_part_max = mesh_max_radius_clear(
        base_mesh,
        rot,
        cutter,
        ctx.passes.stock_to_leave_radial.value_mm,
    );
    let reach_budget = if let Some(asm) = asm_prof.assembly {
        let holder_margin =
            (asm.stickout_length_mm - asm.holder_clearance_mm - r_part_max).max(0.0);
        let shank_margin = if asm.effective_shank_radius_mm() > cutter.max_radius_mm() + 1e-4 {
            (asm.flute_length_mm - r_part_max).max(0.0)
        } else {
            (asm.flute_length_mm - cutter.max_radius_mm()).max(0.0)
        };
        holder_margin.min(shank_margin)
    } else {
        (cutter.flute_length_mm - cutter.max_radius_mm()).max(0.0)
    };
    let safe_dip = desired_dip.min(bottom_budget).min(reach_budget);
    if safe_dip > 1e-4 { -safe_dip } else { r_floor }
}

/// Probes a symmetric lateral fan `c ∈ [-c_void_lim, +c_void_lim]` at an eccentric centerline void
/// cell (`r_center <= r_floor + 1e-4`) using exact `drop_cutter_rotary_z_rel` at `z_void_floor`,
/// bisecting the nearest air-to-part tangent contact boundary along the off-axis flank/underside.
///
/// Returns `(c_target, dip_weight)` where `dip_weight ∈ [0.0, 1.0]` activates under-axis tip dip
/// only when an asymmetric off-axis flank is present, keeping open empty-air cells and symmetric
/// multi-prong open channels centered at `(c = 0, z = r_floor)` so no center stem is ever left.
pub(super) fn probe_eccentric_void_tangent_c(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    u_val: f64,
    theta_deg: f64,
    z_void_floor: f64,
    c_void_lim: f64,
) -> (f64, f64) {
    const SCAN_STEPS: usize = 8;
    const BISECT_ITERS: usize = 7;
    let hit_thresh = z_void_floor + 1e-3;
    let tool_r = cutter.max_radius_mm().max(0.25);

    let mut side_hits: [Option<(f64, f64, f64)>; 2] = [None, None]; // (abs_c_air, c_target, weight)
    for (side_idx, sign) in [-1.0_f64, 1.0_f64].into_iter().enumerate() {
        let mut prev_c = 0.0_f64;
        let mut hit_c: Option<f64> = None;
        for step in 1..=SCAN_STEPS {
            let c_cand = sign * ((step as f64) / (SCAN_STEPS as f64)) * c_void_lim;
            let z_cand = drop_cutter_rotary_z_rel(
                base_mesh,
                rot,
                cutter,
                u_val,
                c_cand,
                theta_deg,
                z_void_floor,
            );
            if z_cand > hit_thresh {
                hit_c = Some(c_cand);
                break;
            }
            prev_c = c_cand;
        }
        let Some(mut c_part) = hit_c else {
            continue;
        };
        let mut c_air = prev_c;
        for _ in 0..BISECT_ITERS {
            let c_mid = 0.5 * (c_air + c_part);
            let z_mid = drop_cutter_rotary_z_rel(
                base_mesh,
                rot,
                cutter,
                u_val,
                c_mid,
                theta_deg,
                z_void_floor,
            );
            if z_mid > hit_thresh {
                c_part = c_mid;
            } else {
                c_air = c_mid;
            }
        }
        // Hold full tangent reach along substantial vertical/underside flanks and taper smoothly
        // to `0.0` as the off-axis cylinder drops beneath `z_void_floor` on the far side.
        let probe_step = (0.35 * tool_r).clamp(0.25, 0.75);
        let c_in = (c_part + sign * probe_step).clamp(-c_void_lim, c_void_lim);
        let z_in =
            drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_val, c_in, theta_deg, z_void_floor);
        let wall_rise = (z_in - z_void_floor).max(0.0);
        let weight = (wall_rise / (0.8 * tool_r)).clamp(0.0, 1.0);
        let c_target = (c_air * weight).clamp(-c_void_lim, c_void_lim);
        side_hits[side_idx] = Some((c_air.abs(), c_target, weight));
    }

    match side_hits {
        [Some((an, cn, wn)), Some((ap, cp, wp))] => {
            // Symmetric two-sided open channel (e.g. twin prongs straddling the rotary axis):
            // keep cutter centered on `(c = 0, z = r_floor)` so centerline stock clears cleanly.
            if (an - ap).abs() <= 0.5 * tool_r {
                (0.0, 0.0)
            } else if an < ap {
                (cn, wn)
            } else {
                (cp, wp)
            }
        }
        [Some((_, cn, wn)), None] => (cn, wn),
        [None, Some((_, cp, wp))] => (cp, wp),
        [None, None] => (0.0, 0.0),
    }
}
