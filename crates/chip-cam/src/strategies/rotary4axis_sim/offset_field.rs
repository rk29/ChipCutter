//! Smooth C1-continuous cross-axis lateral offset field `c_cross(u, θ)` and
//! overhang / eccentric-void auto-tilt computation for simultaneous 4-axis milling.

use rayon::prelude::*;

use crate::{
    params::{Rotary4AxisSimParams, RotaryTiltMode},
    rotary::{
        ResolvedRotaryConfig, RotaryAxisKind, drop_cutter_rotary_z_rel,
        mesh_has_steep_circumferential_overhang,
    },
    surface3d::{SurfaceCutterProfile, SurfaceMesh3D},
};

use super::void_probe::probe_eccentric_void_tangent_c;

/// Smooth cross-axis lateral offset field `c_cross(u, θ)` (`mm`) with optional per-cell
/// under-axis floor `z_floor_rel(u, θ)` (`mm`) for eccentric off-axis voids.
pub(super) enum CrossOffsetField {
    Fixed(f64),
    Grid {
        u_start: f64,
        du: f64,
        n_u: usize,
        start_deg: f64,
        d_theta: f64,
        n_theta: usize,
        is_full_turn: bool,
        c_cross_slices: Vec<Vec<f64>>,
        z_floor_slices: Option<Vec<Vec<f64>>>,
    },
}

impl CrossOffsetField {
    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn sample_grid(
        slices: &[Vec<f64>],
        u_start: f64,
        du: f64,
        n_u: usize,
        start_deg: f64,
        d_theta: f64,
        n_theta: usize,
        is_full_turn: bool,
        u: f64,
        theta_deg: f64,
    ) -> f64 {
        let fu = ((u - u_start) / du).clamp(0.0, n_u as f64);
        let iu0 = (fu.floor() as usize).min(n_u);
        let iu1 = (iu0 + 1).min(n_u);
        let tu = (fu - iu0 as f64).clamp(0.0, 1.0);

        let (it0, it1, tt) = if is_full_turn {
            let wrapped = (theta_deg - start_deg).rem_euclid(360.0);
            let ft = wrapped / d_theta;
            let i0 = (ft.floor() as usize) % n_theta;
            let i1 = (i0 + 1) % n_theta;
            (i0, i1, (ft - ft.floor()).clamp(0.0, 1.0))
        } else {
            let max_idx = slices.len().saturating_sub(1);
            let ft = ((theta_deg - start_deg) / d_theta).clamp(0.0, max_idx as f64);
            let i0 = (ft.floor() as usize).min(max_idx);
            let i1 = (i0 + 1).min(max_idx);
            (i0, i1, (ft - i0 as f64).clamp(0.0, 1.0))
        };

        let c00 = slices[it0][iu0];
        let c01 = slices[it0][iu1];
        let c10 = slices[it1][iu0];
        let c11 = slices[it1][iu1];
        let c0 = c00 + (c01 - c00) * tu;
        let c1 = c10 + (c11 - c10) * tu;
        c0 + (c1 - c0) * tt
    }

    #[inline]
    pub(super) fn sample(&self, u: f64, theta_deg: f64) -> f64 {
        match self {
            Self::Fixed(c) => *c,
            Self::Grid {
                u_start,
                du,
                n_u,
                start_deg,
                d_theta,
                n_theta,
                is_full_turn,
                c_cross_slices,
                ..
            } => Self::sample_grid(
                c_cross_slices,
                *u_start,
                *du,
                *n_u,
                *start_deg,
                *d_theta,
                *n_theta,
                *is_full_turn,
                u,
                theta_deg,
            ),
        }
    }

    #[inline]
    pub(super) fn z_floor_at(&self, u: f64, theta_deg: f64, default_r_floor: f64) -> f64 {
        match self {
            Self::Grid {
                u_start,
                du,
                n_u,
                start_deg,
                d_theta,
                n_theta,
                is_full_turn,
                z_floor_slices: Some(z_slices),
                ..
            } => Self::sample_grid(
                z_slices,
                *u_start,
                *du,
                *n_u,
                *start_deg,
                *d_theta,
                *n_theta,
                *is_full_turn,
                u,
                theta_deg,
            ),
            _ => default_r_floor,
        }
    }
}

/// Samples the centerline drop-cutter radius grid `r_center[it][iu]` over the rotary window.
#[allow(clippy::too_many_arguments)]
fn sample_centerline_radius_grid(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    params: &Rotary4AxisSimParams,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    angular_span_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
) -> (usize, f64, usize, f64, Vec<Vec<f64>>) {
    let axial_tilt = params.axial_sample_step.value_mm.clamp(0.20, 0.40);
    let n_u = (((u_end - u_start) / axial_tilt).ceil() as usize).clamp(4, 1_000);
    let du = (u_end - u_start) / (n_u as f64);
    let u_samples: Vec<f64> = (0..=n_u).map(|i| u_start + (i as f64) * du).collect();

    let d_theta_req = params.angular_sample_deg.clamp(1.0, 2.0);
    let n_theta = ((angular_span_deg / d_theta_req).ceil() as usize).clamp(8, 360);
    let d_theta = angular_span_deg / (n_theta as f64);
    let theta_count = if is_full_turn { n_theta } else { n_theta + 1 };

    let r_center: Vec<Vec<f64>> = (0..theta_count)
        .into_par_iter()
        .map(|it| {
            let theta_deg = start_deg + (it as f64) * d_theta;
            u_samples
                .iter()
                .map(|&u_val| {
                    drop_cutter_rotary_z_rel(base_mesh, rot, cutter, u_val, 0.0, theta_deg, r_floor)
                })
                .collect()
        })
        .collect();

    (n_u, du, n_theta, d_theta, r_center)
}

/// Applies `smooth_passes` of bounded 5-point stencil smoothing to a `(theta, u)` cross-offset grid.
///
/// On centered (non-eccentric) slices, enforces `|c_cross| <= min(r_center, max_safe_cross)` at
/// every cell so smoothing never bleeds non-zero lateral offsets into empty-center voids. On
/// detected eccentric off-axis slices (`eccentric_void_lim[iu] > 0.0`), relaxes the per-cell bound
/// to `max(r_center, eccentric_void_lim[iu]).min(max_safe_cross)` so the cutter can smoothly shift
/// into collision-free underside tangent contact.
fn smooth_cross_offset_grid(
    mut cur: Vec<Vec<f64>>,
    r_center: &[Vec<f64>],
    eccentric_void_lim: Option<&[f64]>,
    is_full_turn: bool,
    smooth_passes: usize,
    max_safe_cross: f64,
) -> Vec<Vec<f64>> {
    let theta_count = cur.len();
    let nu = cur.first().map_or(0, Vec::len);
    if theta_count == 0 || nu == 0 || smooth_passes == 0 {
        return cur;
    }
    let mut next = vec![vec![0.0_f64; nu]; theta_count];
    for _ in 0..smooth_passes {
        for it in 0..theta_count {
            let itp = if is_full_turn {
                (it + theta_count - 1) % theta_count
            } else {
                it.saturating_sub(1)
            };
            let itn = if is_full_turn {
                (it + 1) % theta_count
            } else {
                (it + 1).min(theta_count - 1)
            };
            for iu in 0..nu {
                let iup = iu.saturating_sub(1);
                let iun = (iu + 1).min(nu - 1);
                let val = 0.40 * cur[it][iu]
                    + 0.20 * cur[itp][iu]
                    + 0.20 * cur[itn][iu]
                    + 0.10 * cur[it][iup]
                    + 0.10 * cur[it][iun];
                let r_bound = match eccentric_void_lim {
                    Some(void_lims) if void_lims[iu] > 0.0 => r_center[it][iu].max(void_lims[iu]),
                    _ => r_center[it][iu].max(0.0),
                };
                let cell_limit = r_bound.min(max_safe_cross);
                next[it][iu] = val.clamp(-cell_limit, cell_limit);
            }
        }
        std::mem::swap(&mut cur, &mut next);
    }
    cur
}

/// Computes the smooth cross-axis lateral offset field `c_cross(u, θ)` (`mm`) using direct
/// exact `f64` centerline drop-cutter queries, together with a flag indicating whether any axial
/// slice exhibits an eccentric off-axis centerline void.
#[allow(clippy::too_many_arguments)]
pub(super) fn compute_cross_offset_field(
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    params: &Rotary4AxisSimParams,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    angular_span_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    z_rel_min: f64,
    max_safe_cross: f64,
) -> (CrossOffsetField, bool) {
    let smooth_passes = params.tilt_smoothing_window.clamp(0, 12) as usize;
    match params.tilt_mode {
        RotaryTiltMode::FixedLateralOffset => {
            let c_fixed = params
                .lateral_offset
                .value_mm
                .clamp(-max_safe_cross, max_safe_cross);
            if c_fixed.abs() <= 1e-6 {
                return (CrossOffsetField::Fixed(0.0), false);
            }

            let (n_u, du, n_theta, d_theta, r_center) = sample_centerline_radius_grid(
                base_mesh,
                rot,
                cutter,
                params,
                u_start,
                u_end,
                start_deg,
                angular_span_deg,
                is_full_turn,
                r_floor,
            );
            let c_abs = c_fixed.abs();
            let needs_center_taper = r_center
                .iter()
                .any(|row| row.iter().any(|&r| r < c_abs - 1e-4));
            if !needs_center_taper {
                return (CrossOffsetField::Fixed(c_fixed), false);
            }

            let raw: Vec<Vec<f64>> = r_center
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|&r| c_fixed * (r.max(0.0) / c_abs).clamp(0.0, 1.0))
                        .collect()
                })
                .collect();
            let cur =
                smooth_cross_offset_grid(raw, &r_center, None, is_full_turn, smooth_passes, c_abs);

            (
                CrossOffsetField::Grid {
                    u_start,
                    du,
                    n_u,
                    start_deg,
                    d_theta,
                    n_theta,
                    is_full_turn,
                    c_cross_slices: cur,
                    z_floor_slices: None,
                },
                false,
            )
        }
        RotaryTiltMode::SurfaceNormalAutoTilt => {
            let max_tilt_rad = params.max_tilt_deg.clamp(0.0, 40.0).to_radians();
            if max_tilt_rad <= 1e-4 {
                return (CrossOffsetField::Fixed(0.0), false);
            }

            // Exact centerline drop-cutter pass to estimate local circumferential flank slope `dr/(r*dθ)`
            let (n_u, du, n_theta, d_theta, r_center) = sample_centerline_radius_grid(
                base_mesh,
                rot,
                cutter,
                params,
                u_start,
                u_end,
                start_deg,
                angular_span_deg,
                is_full_turn,
                r_floor,
            );
            let theta_count = r_center.len();
            let nu = n_u + 1;

            // Detect eccentric axial slices where some angles have an empty centerline void
            // (`r_center <= r_floor`) while other angles at the same `iu` have off-axis material
            // (`r_center > r_floor + 0.5 mm`). Centered slices keep `eccentric_void_lim[iu] == 0.0`.
            let sin_max_tilt = max_tilt_rad.sin();
            let tool_r = cutter.max_radius_mm();
            let mut eccentric_void_lim = vec![0.0_f64; nu];
            let mut has_eccentric_voids = false;
            for iu in 0..nu {
                let mut r_slice_max = 0.0_f64;
                let mut has_void = false;
                for row in &r_center {
                    let r = row[iu].max(0.0);
                    r_slice_max = r_slice_max.max(r);
                    if r <= r_floor + 1e-4 {
                        has_void = true;
                    }
                }
                if has_void && r_slice_max > r_floor + 0.5 {
                    eccentric_void_lim[iu] =
                        max_safe_cross.min(r_slice_max * sin_max_tilt + tool_r);
                    has_eccentric_voids = true;
                }
            }
            let z_void_floor = if has_eccentric_voids {
                z_rel_min
            } else {
                r_floor
            };

            // Convert circumferential slope into bounded cross-axis offset aligning cutter with flank normal
            let d_th_rad = d_theta.to_radians().max(1e-4);
            let axis_cross_sign = match rot.axis {
                // XAxis: e2 = -Y -> +theta moves toward -Y (for CCW); positive dr/dθ faces -theta (+Y)
                RotaryAxisKind::XAxis | RotaryAxisKind::ZAxis => rot.direction.sign(),
                // YAxis: e2 = +X -> +theta moves toward +X (for CCW); positive dr/dθ faces -theta (-X)
                RotaryAxisKind::YAxis => -rot.direction.sign(),
            };

            let mut raw = vec![vec![0.0_f64; nu]; theta_count];
            let mut local_slope = vec![vec![0.0_f64; nu]; theta_count];
            for it in 0..theta_count {
                let it_prev = if is_full_turn {
                    (it + theta_count - 1) % theta_count
                } else {
                    it.saturating_sub(1)
                };
                let it_next = if is_full_turn {
                    (it + 1) % theta_count
                } else {
                    (it + 1).min(theta_count - 1)
                };
                let span_rad = if !is_full_turn && (it == 0 || it + 1 == theta_count) {
                    d_th_rad
                } else {
                    2.0 * d_th_rad
                };
                for iu in 0..nu {
                    let r_raw = r_center[it][iu].max(0.0);
                    let r_denom = r_raw.max(1.0);
                    let dr_dtheta = (r_center[it_next][iu] - r_center[it_prev][iu]) / span_rad;
                    let slope = dr_dtheta / r_denom;
                    local_slope[it][iu] = slope;
                    let slope_angle = slope.atan();
                    let clamped_alpha = slope_angle.clamp(-max_tilt_rad, max_tilt_rad);
                    let c_val = (axis_cross_sign * r_raw * clamped_alpha.sin())
                        .clamp(-max_safe_cross, max_safe_cross);
                    raw[it][iu] = c_val;
                }
            }

            let mut raw_dip_weights = if has_eccentric_voids && z_void_floor < r_floor - 1e-4 {
                Some(vec![vec![0.0_f64; nu]; theta_count])
            } else {
                None
            };

            // Overhang-aware multi-offset circumferential flank probing: activates strictly when
            // the target mesh contains steep (>70°) or overhanging circumferential blade walls so
            // non-overhanging flutes/cams (and baseline rotary goldens) remain 100% bit-identical.
            let probed_overhangs = mesh_has_steep_circumferential_overhang(
                base_mesh,
                rot,
                u_start,
                u_end,
                cutter.max_radius_mm(),
            );
            if probed_overhangs || has_eccentric_voids {
                const CLIFF_SLOPE_THRESH: f64 = 0.700_207_538_209_709_7; // tan(35°)
                let look_steps =
                    ((params.max_tilt_deg.clamp(5.0, 40.0) * 0.90) / d_theta).ceil() as usize;
                let look_steps = look_steps.clamp(2, 24);

                let probed: Vec<(Vec<f64>, Vec<f64>)> = (0..theta_count)
                    .into_par_iter()
                    .map(|it| {
                        let theta_deg = start_deg + (it as f64) * d_theta;
                        let mut row = raw[it].clone();
                        let mut dip_row = vec![0.0_f64; nu];

                        for (iu, c_out) in row.iter_mut().enumerate() {
                            let r_raw = r_center[it][iu].max(0.0);
                            let c_void_lim = eccentric_void_lim[iu];

                            // Eccentric off-axis slice: probe void cells directly for collision-free
                            // side-wall/underside tangent contact and preserve smooth slope offsets
                            // on non-void angles without dropping off the cliff into empty air.
                            if c_void_lim > 0.0 {
                                if r_raw <= r_floor + 1e-4 {
                                    let u_val = u_start + (iu as f64) * du;
                                    let (c_void, dip_w) = probe_eccentric_void_tangent_c(
                                        base_mesh,
                                        rot,
                                        cutter,
                                        u_val,
                                        theta_deg,
                                        z_void_floor,
                                        c_void_lim,
                                    );
                                    *c_out = c_void;
                                    dip_row[iu] = dip_w;
                                }
                                continue;
                            }

                            if !probed_overhangs || r_raw <= r_floor + 1e-4 {
                                continue;
                            }
                            let c_lim = (r_raw * sin_max_tilt).min(r_raw).min(max_safe_cross);
                            if c_lim <= 0.05 {
                                continue;
                            }

                            let c_slope = *c_out;
                            let is_cliff = local_slope[it][iu].abs() > CLIFF_SLOPE_THRESH;

                            // Local crest check + nearby overhanging cliff search within ±look_steps
                            let mut r_local_max = r_raw;
                            for delta in 1..=3usize {
                                if is_full_turn {
                                    let im = (it + theta_count - delta % theta_count) % theta_count;
                                    let ip = (it + delta) % theta_count;
                                    r_local_max =
                                        r_local_max.max(r_center[im][iu]).max(r_center[ip][iu]);
                                } else {
                                    if it >= delta {
                                        r_local_max = r_local_max.max(r_center[it - delta][iu]);
                                    }
                                    if it + delta < theta_count {
                                        r_local_max = r_local_max.max(r_center[it + delta][iu]);
                                    }
                                }
                            }

                            let mut neg_dist: Option<usize> = None;
                            let mut pos_dist: Option<usize> = None;
                            for step in 1..=look_steps {
                                if neg_dist.is_none() {
                                    let im_opt = if is_full_turn {
                                        Some((it + theta_count - step % theta_count) % theta_count)
                                    } else {
                                        it.checked_sub(step)
                                    };
                                    if let Some(im) = im_opt
                                        && local_slope[im][iu].abs() > CLIFF_SLOPE_THRESH
                                        && r_center[im][iu] > r_raw + 0.5
                                    {
                                        neg_dist = Some(step);
                                    }
                                }
                                if pos_dist.is_none() {
                                    let ip_opt = if is_full_turn {
                                        Some((it + step) % theta_count)
                                    } else if it + step < theta_count {
                                        Some(it + step)
                                    } else {
                                        None
                                    };
                                    if let Some(ip) = ip_opt
                                        && local_slope[ip][iu].abs() > CLIFF_SLOPE_THRESH
                                        && r_center[ip][iu] > r_raw + 0.5
                                    {
                                        pos_dist = Some(step);
                                    }
                                }
                                if neg_dist.is_some() && pos_dist.is_some() {
                                    break;
                                }
                            }

                            let has_nearby_cliff = neg_dist.is_some() || pos_dist.is_some();
                            if !is_cliff && !has_nearby_cliff {
                                continue;
                            }

                            // Symmetric 7-sample lateral probe fan c ∈ [-c_lim, +c_lim]
                            let u_val = u_start + (iu as f64) * du;
                            let mut samples = [(0.0_f64, r_raw, r_raw); 7];
                            let mut r_eff_min = r_raw;
                            for (idx, &k) in [-3_i32, -2, -1, 0, 1, 2, 3].iter().enumerate() {
                                if k == 0 {
                                    samples[idx] = (0.0, r_raw, r_raw);
                                } else {
                                    let c_cand = (f64::from(k) / 3.0) * c_lim;
                                    let z_cand = drop_cutter_rotary_z_rel(
                                        base_mesh, rot, cutter, u_val, c_cand, theta_deg, r_floor,
                                    );
                                    let r_eff = z_cand.hypot(c_cand);
                                    samples[idx] = (c_cand, z_cand, r_eff);
                                    if z_cand >= r_floor {
                                        r_eff_min = r_eff_min.min(r_eff);
                                    }
                                }
                            }

                            let on_blade_crest = r_raw >= r_local_max - 0.75;
                            let mut c_target = c_slope;

                            if !on_blade_crest && r_eff_min < r_raw - 0.12 {
                                // Flank or narrow overhanging groove: pick candidate reaching deepest
                                // into the groove while preferring smoothness with `c_slope`.
                                let mut best_c = c_slope;
                                let mut best_cost = f64::INFINITY;
                                for &(c_cand, z_cand, r_eff) in &samples {
                                    if z_cand < r_floor || r_eff > r_eff_min + 0.08 {
                                        continue;
                                    }
                                    let cost =
                                        (r_eff - r_eff_min) + 0.02 * (c_cand - c_slope).abs();
                                    if cost < best_cost {
                                        best_cost = cost;
                                        best_c = c_cand;
                                    }
                                }
                                c_target = 0.75 * best_c + 0.25 * c_slope;
                            } else if has_nearby_cliff {
                                // Recessed groove floor beside an overhanging helical crest: tilt
                                // toward the closer overhanging cliff as far as stays clear of the
                                // overhanging blade tip (`r_eff <= r_eff_min + 0.35 mm`).
                                let (overhang_dir, dist) = match (neg_dist, pos_dist) {
                                    (Some(dn), Some(dp)) => {
                                        if dn <= dp {
                                            (-axis_cross_sign, dn)
                                        } else {
                                            (axis_cross_sign, dp)
                                        }
                                    }
                                    (Some(dn), None) => (-axis_cross_sign, dn),
                                    (None, Some(dp)) => (axis_cross_sign, dp),
                                    (None, None) => (0.0, look_steps),
                                };
                                if overhang_dir.abs() > 0.5 {
                                    let mut best_reach_c = 0.0_f64;
                                    for &(c_cand, z_cand, r_eff) in &samples {
                                        if z_cand >= r_floor
                                            && c_cand * overhang_dir > 0.0
                                            && r_eff <= r_eff_min + 0.35
                                            && c_cand.abs() > best_reach_c.abs()
                                        {
                                            best_reach_c = c_cand;
                                        }
                                    }
                                    let prox = (1.0 - (dist as f64) / ((look_steps + 2) as f64))
                                        .clamp(0.25, 1.0);
                                    let c_reach = best_reach_c * prox;
                                    c_target = if is_cliff {
                                        0.75 * c_reach + 0.25 * c_slope
                                    } else {
                                        c_reach
                                    };
                                }
                            }

                            *c_out = c_target.clamp(-c_lim, c_lim);
                        }
                        (row, dip_row)
                    })
                    .collect();
                let (probed_c, probed_dip): (Vec<Vec<f64>>, Vec<Vec<f64>>) =
                    probed.into_iter().unzip();
                raw = probed_c;
                if raw_dip_weights.is_some() {
                    raw_dip_weights = Some(probed_dip);
                }
            }

            // Smooth cross-axis tilt field so simultaneous Y/X & rotary motion stays C1-smooth
            // with zero sudden cross-axis jerks across steep overhang or eccentric transitions.
            let cur = if probed_overhangs || has_eccentric_voids {
                let void_lims_opt = has_eccentric_voids.then_some(eccentric_void_lim.as_slice());
                let pre_passes = if has_eccentric_voids {
                    smooth_passes.max(4)
                } else {
                    smooth_passes.max(8)
                };
                let mut g = smooth_cross_offset_grid(
                    raw,
                    &r_center,
                    void_lims_opt,
                    is_full_turn,
                    pre_passes,
                    max_safe_cross,
                );
                // Enforce a strict angular & axial rate-of-change bound (`<= 0.45 mm/deg`) via
                // iterative projection so steep overhang reversals never create cross-axis jerks.
                let max_dc_th = (0.45 * d_theta).max(0.15);
                let max_dc_u = if has_eccentric_voids {
                    (1.0 * du).max(0.25)
                } else {
                    (0.60 * du).max(0.15)
                };
                for _ in 0..8 {
                    let mut changed = false;
                    for it in 0..theta_count {
                        let it_next = if is_full_turn {
                            (it + 1) % theta_count
                        } else if it + 1 < theta_count {
                            it + 1
                        } else {
                            continue;
                        };
                        for iu in 0..nu {
                            let diff = g[it_next][iu] - g[it][iu];
                            if diff.abs() > max_dc_th {
                                let excess = 0.5 * (diff.abs() - max_dc_th) * diff.signum();
                                g[it][iu] += excess;
                                g[it_next][iu] -= excess;
                                changed = true;
                            }
                        }
                    }
                    for row in &mut g {
                        for iu in 0..(nu.saturating_sub(1)) {
                            let diff = row[iu + 1] - row[iu];
                            if diff.abs() > max_dc_u {
                                let excess = 0.5 * (diff.abs() - max_dc_u) * diff.signum();
                                row[iu] += excess;
                                row[iu + 1] -= excess;
                                changed = true;
                            }
                        }
                    }
                    if !changed {
                        break;
                    }
                }
                smooth_cross_offset_grid(
                    g,
                    &r_center,
                    void_lims_opt,
                    is_full_turn,
                    2,
                    max_safe_cross,
                )
            } else {
                smooth_cross_offset_grid(
                    raw,
                    &r_center,
                    None,
                    is_full_turn,
                    smooth_passes,
                    max_safe_cross,
                )
            };

            let z_floor_slices = raw_dip_weights.map(|raw_dip| {
                let mut dip = raw_dip.clone();
                let mut next = vec![vec![0.0_f64; nu]; theta_count];
                for _ in 0..3 {
                    for it in 0..theta_count {
                        let itp = if is_full_turn {
                            (it + theta_count - 1) % theta_count
                        } else {
                            it.saturating_sub(1)
                        };
                        let itn = if is_full_turn {
                            (it + 1) % theta_count
                        } else {
                            (it + 1).min(theta_count - 1)
                        };
                        for iu in 0..nu {
                            if eccentric_void_lim[iu] <= 0.0
                                || (raw_dip[it][iu] <= 1e-6 && cur[it][iu].abs() < 0.05)
                            {
                                next[it][iu] = 0.0;
                                continue;
                            }
                            let iup = iu.saturating_sub(1);
                            let iun = (iu + 1).min(nu - 1);
                            let val = 0.40 * dip[it][iu]
                                + 0.20 * dip[itp][iu]
                                + 0.20 * dip[itn][iu]
                                + 0.10 * dip[it][iup]
                                + 0.10 * dip[it][iun];
                            next[it][iu] = val.clamp(0.0, 1.0);
                        }
                    }
                    std::mem::swap(&mut dip, &mut next);
                }
                for it in 0..theta_count {
                    for iu in 0..nu {
                        let w = if eccentric_void_lim[iu] <= 0.0
                            || (raw_dip[it][iu] <= 1e-6 && cur[it][iu].abs() < 0.05)
                        {
                            0.0
                        } else {
                            dip[it][iu].max(raw_dip[it][iu]).clamp(0.0, 1.0)
                        };
                        dip[it][iu] = r_floor + (z_void_floor - r_floor) * w;
                    }
                }
                dip
            });

            (
                CrossOffsetField::Grid {
                    u_start,
                    du,
                    n_u,
                    start_deg,
                    d_theta,
                    n_theta,
                    is_full_turn,
                    c_cross_slices: cur,
                    z_floor_slices,
                },
                has_eccentric_voids,
            )
        }
    }
}
