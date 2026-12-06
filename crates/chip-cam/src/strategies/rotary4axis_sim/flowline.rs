//! Simultaneous 4-axis axial flowline pattern (`Rotary4AxisPattern::HelicalFlowline`),
//! emitting multi-depth roughing and finishing passes with gouge-free ZigZag angular links.

use chip_math::DVec3;

use crate::{
    cl_data::MotionRole,
    params::RotaryCutDirection,
    rotary::{
        ResolvedRotaryConfig, eval_rotary_stock_z_rel_under_cutter,
        extract_padded_merged_rotary_runs,
    },
    strategies::{StrategyExecContext, compute_z_levels},
    surface3d::{SurfaceCutterProfile, SurfaceMesh3D},
    toolpath::ToolpathBuilder,
    wcs::CamError,
};

use super::{
    offset_field::CrossOffsetField,
    strip_eval::{
        clamp_to_shell, decimate_4axis_strip, emit_safe_link_and_plunge_4ax,
        evaluate_and_refine_4axis_strip, off_center_wcs, surface_radius_bounds,
    },
};

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_helical_flowline(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    u_samples: &[f64],
    start_deg: f64,
    end_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    has_eccentric_voids: bool,
    r_ceiling_override: Option<f64>,
    r_outer_est: f64,
    stepover_mm: f64,
    cut_direction: RotaryCutDirection,
    cut_feed: f64,
    plunge_feed: f64,
    smooth_tol: f64,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    let angular_span = end_deg - start_deg;
    let delta_deg = (stepover_mm / r_outer_est.max(2.0))
        .to_degrees()
        .clamp(0.5, 45.0);
    let n_lanes = ((angular_span / delta_deg).ceil() as usize).max(4);
    let lane_step_deg = angular_span / (n_lanes as f64);
    let lane_count = if is_full_turn { n_lanes } else { n_lanes + 1 };

    let refined_lanes: Vec<Vec<(f64, f64, f64, f64)>> = (0..lane_count)
        .map(|lane| {
            let th = start_deg + (lane as f64) * lane_step_deg;
            let reverse = match cut_direction {
                RotaryCutDirection::ZigZag => lane % 2 == 1,
                RotaryCutDirection::Climb => false,
                RotaryCutDirection::Conventional => true,
            };
            let coords: Vec<(f64, f64)> = if reverse {
                u_samples.iter().rev().map(|&u| (u, th)).collect()
            } else {
                u_samples.iter().map(|&u| (u, th)).collect()
            };
            evaluate_and_refine_4axis_strip(
                base_mesh,
                rot,
                cutter,
                c_field,
                &coords,
                r_floor,
                has_eccentric_voids,
                smooth_tol,
            )
        })
        .collect();
    ctx.check_cancel()?;

    let mut r_min_surf = f64::INFINITY;
    let mut r_max_surf = 0.0_f64;
    for lane in &refined_lanes {
        let (lo, hi) = surface_radius_bounds(lane);
        r_min_surf = r_min_surf.min(lo);
        r_max_surf = r_max_surf.max(hi);
    }
    if !r_min_surf.is_finite() {
        return Err(CamError::EmptyToolpath {
            op_name: ctx.op.name.clone(),
        });
    }

    let r_outer = rot.stock_outer_radius_mm.max(r_max_surf);
    let r_rough_top = r_ceiling_override.map_or(r_outer, |c| c.clamp(r_min_surf, r_outer));
    let radial_levels = compute_z_levels(
        r_rough_top,
        r_min_surf,
        ctx.passes.multiple_depths,
        ctx.passes.max_stepdown.value_mm,
        ctx.passes.even_stepdowns,
    )?;
    let safe_z_rel = rot.clearance_radius_mm.max(r_outer + 5.0);
    let safe_z_wcs = rot.center_wcs.z + safe_z_rel;
    let n_levels = radial_levels.len();
    let tool_d = (2.0 * cutter.max_radius_mm()).max(0.1);
    let tool_r = 0.5 * tool_d;
    let rough_tol = smooth_tol.max(0.05);

    // Precompute exact gouge-free ZigZag link transitions between adjacent lanes
    let link_steps = ((lane_step_deg / 1.5).ceil() as usize).clamp(2, 24);
    let lane_links: Vec<Vec<(f64, f64, f64, f64)>> = (0..lane_count)
        .map(|lane| {
            if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                return Vec::new();
            }
            let Some(&(u0, th0, _, _)) = refined_lanes[lane].first() else {
                return Vec::new();
            };
            let prev_th = start_deg + ((lane - 1) as f64) * lane_step_deg;
            let coords: Vec<(f64, f64)> = (0..=link_steps)
                .map(|s| {
                    let t = (s as f64) / (link_steps as f64);
                    (u0, prev_th + t * (th0 - prev_th))
                })
                .collect();
            evaluate_and_refine_4axis_strip(
                base_mesh,
                rot,
                cutter,
                c_field,
                &coords,
                r_floor,
                has_eccentric_voids,
                smooth_tol,
            )
        })
        .collect();

    for (li, &r_ceil) in radial_levels.iter().enumerate() {
        ctx.check_cancel()?;
        let is_finish = li + 1 == n_levels;
        let r_prev_ceil = if li == 0 {
            r_rough_top
        } else {
            radial_levels[li - 1]
        };

        if is_finish {
            for (lane, base_lane) in refined_lanes.iter().enumerate() {
                ctx.check_cancel()?;
                let level_pts: Vec<(f64, f64, f64, f64)> = base_lane
                    .iter()
                    .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                    .collect();
                let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                if let Some(&(u0, th0, c0, z0)) = pts.first() {
                    let p0 = off_center_wcs(rot, u0, c0, z0);
                    if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                        builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                        builder.rotary_linear_to(
                            p0,
                            th0,
                            plunge_feed,
                            c0.hypot(z0).max(1.0),
                            MotionRole::Plunge,
                        );
                    } else {
                        for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                            let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                            builder.rotary_linear_to(
                                off_center_wcs(rot, lu, lc, z_clamped),
                                lth,
                                cut_feed,
                                lc.hypot(z_clamped).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                    }

                    for &(u, theta, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            theta,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::FinishCut,
                        );
                    }

                    if cut_direction != RotaryCutDirection::ZigZag
                        && let Some(&(ul, thl, cl, zl)) = pts.last()
                    {
                        let pl = off_center_wcs(rot, ul, cl, zl);
                        builder.rotary_rapid_to(DVec3::new(pl.x, pl.y, safe_z_wcs), thl);
                    }
                    builder.pass_count += 1;
                }
            }
        } else {
            let has_off_center = !matches!(c_field, CrossOffsetField::Fixed(c) if c.abs() <= 1e-3);
            let r_stock_bound = if li > 0
                && r_ceiling_override.is_none()
                && stepover_mm < tool_d * 0.95
                && !has_off_center
            {
                r_prev_ceil
            } else {
                r_outer
            };
            let mut prev_lane_continuous = false;

            for (lane, base_lane) in refined_lanes.iter().enumerate() {
                ctx.check_cancel()?;
                let lane_coords: Vec<(f64, f64)> =
                    base_lane.iter().map(|&(u, th, _, _)| (u, th)).collect();
                let active: Vec<bool> = base_lane
                    .iter()
                    .map(|&(u, th, c, z)| {
                        let z_prev = clamp_to_shell(c, z, r_prev_ceil);
                        let z_cut = clamp_to_shell(c, z, r_ceil);
                        if z_cut >= z_prev - 0.02 {
                            return false;
                        }
                        z_cut
                            < eval_rotary_stock_z_rel_under_cutter(
                                &ctx.setup.stock,
                                rot,
                                u,
                                c,
                                tool_r,
                                th,
                            ) + 0.05
                    })
                    .collect();
                let runs = extract_padded_merged_rotary_runs(
                    &lane_coords,
                    &active,
                    tool_r.max(0.5),
                    15.0,
                    tool_d,
                    15.0,
                );
                if runs.is_empty() {
                    prev_lane_continuous = false;
                    continue;
                }

                let is_full_lane =
                    runs.len() == 1 && runs[0].0 == 0 && runs[0].1 + 1 == base_lane.len();
                let mut prev_run_end: Option<usize> = None;

                for (ri, &(s, e)) in runs.iter().enumerate() {
                    let level_pts: Vec<(f64, f64, f64, f64)> = base_lane[s..=e]
                        .iter()
                        .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                        .collect();
                    let pts = decimate_4axis_strip(&level_pts, rough_tol);
                    let Some(&(u0, th0, c0, z0)) = pts.first() else {
                        continue;
                    };
                    let can_zigzag = ri == 0
                        && is_full_lane
                        && prev_lane_continuous
                        && lane > 0
                        && cut_direction == RotaryCutDirection::ZigZag;
                    if can_zigzag {
                        for &(lu, lth, lc, lz) in lane_links[lane].iter().skip(1) {
                            let z_clamped = clamp_to_shell(lc, lz, r_ceil);
                            builder.rotary_linear_to(
                                off_center_wcs(rot, lu, lc, z_clamped),
                                lth,
                                cut_feed,
                                lc.hypot(z_clamped).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                    } else {
                        let z_link = if let Some(pe) = prev_run_end {
                            let max_r_gap = base_lane[pe..=s]
                                .iter()
                                .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                            rot.center_wcs.z + (max_r_gap.max(r_stock_bound) + 2.0).min(safe_z_rel)
                        } else {
                            safe_z_wcs
                        };
                        emit_safe_link_and_plunge_4ax(
                            builder,
                            &ctx.setup.stock,
                            rot,
                            u0,
                            th0,
                            c0,
                            z0,
                            z_link,
                            r_stock_bound,
                            tool_r,
                            stepover_mm,
                            tool_d,
                            plunge_feed,
                        );
                    }
                    for &(u, theta, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            theta,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::Cut,
                        );
                    }
                    prev_run_end = Some(e);
                    builder.pass_count += 1;
                }
                prev_lane_continuous = is_full_lane;
            }
        }

        if let Some(last) = builder.current_pos()
            && last.z < safe_z_wcs - 1e-4
        {
            builder.rotary_rapid_to(
                DVec3::new(last.x, last.y, safe_z_wcs),
                builder.current_rotary_deg(),
            );
        }
    }

    Ok(())
}
