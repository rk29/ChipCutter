//! Simultaneous 4-axis spiral pattern (`Rotary4AxisPattern::SimultaneousSpiral`),
//! covering both full-turn continuous spirals (with box-corner roughing) and partial-sector lanes.

use chip_math::DVec3;
use rayon::prelude::*;

use crate::{
    cl_data::MotionRole,
    params::RotaryCutDirection,
    rotary::{
        ResolvedRotaryConfig, eval_rotary_stock_z_rel_under_cutter,
        extract_padded_merged_rotary_runs, find_box_corner_active_angular_bands,
        next_monotonic_rotary_deg,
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
        evaluate_and_refine_4axis_strip, mesh_max_radius_clear, off_center_wcs,
        surface_radius_bounds,
    },
};

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_simultaneous_spiral(
    ctx: &StrategyExecContext<'_>,
    base_mesh: &SurfaceMesh3D,
    rot: &ResolvedRotaryConfig,
    cutter: &SurfaceCutterProfile,
    c_field: &CrossOffsetField,
    u_start: f64,
    u_end: f64,
    start_deg: f64,
    end_deg: f64,
    is_full_turn: bool,
    r_floor: f64,
    has_eccentric_voids: bool,
    r_ceiling_override: Option<f64>,
    stepover_mm: f64,
    d_theta: f64,
    cut_direction: RotaryCutDirection,
    cut_feed: f64,
    plunge_feed: f64,
    smooth_tol: f64,
    builder: &mut ToolpathBuilder,
) -> Result<(), CamError> {
    if is_full_turn {
        let n_turns = ((u_end - u_start) / stepover_mm).ceil().max(1.0);
        let steps_per_rev = ((360.0 / d_theta).ceil() as usize).clamp(48, 720);
        let rev_step_deg = 360.0 / (steps_per_rev as f64);

        let helix_steps = ((n_turns * (steps_per_rev as f64)).round() as usize).max(steps_per_rev);
        let th_helix_start = start_deg + 360.0;
        let th_helix_span = n_turns * 360.0;
        let th_end_start = th_helix_start + th_helix_span;

        let mut base_coords: Vec<(f64, f64)> =
            Vec::with_capacity(2 * steps_per_rev + helix_steps + 2);
        // 1. Start 360° cleanup ring at u_start
        for k in 0..=steps_per_rev {
            base_coords.push((u_start, start_deg + (k as f64) * rev_step_deg));
        }
        // 2. Continuous simultaneous 4-axis helix
        for k in 1..=helix_steps {
            let t = (k as f64) / (helix_steps as f64);
            let u = u_start + t * (u_end - u_start);
            let th = th_helix_start + t * th_helix_span;
            base_coords.push((u, th));
        }
        // 3. End 360° cleanup ring at u_end
        for k in 1..=steps_per_rev {
            base_coords.push((u_end, th_end_start + (k as f64) * rev_step_deg));
        }

        let base_refined = evaluate_and_refine_4axis_strip(
            base_mesh,
            rot,
            cutter,
            c_field,
            &base_coords,
            r_floor,
            has_eccentric_voids,
            smooth_tol,
        );
        ctx.check_cancel()?;

        let (r_min_surf, r_max_surf) = surface_radius_bounds(&base_refined);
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
        let mesh_max_r_clear = mesh_max_radius_clear(
            base_mesh,
            rot,
            cutter,
            ctx.passes.stock_to_leave_radial.value_mm,
        )
        .max(r_max_surf);
        let base_coords_refined: Vec<(f64, f64)> =
            base_refined.iter().map(|&(u, th, _, _)| (u, th)).collect();
        let mut cur_th = start_deg;
        let mut has_emitted = false;
        let mut last_u = u_start;

        for (li, &r_ceil) in radial_levels.iter().enumerate() {
            ctx.check_cancel()?;
            let is_finish = li + 1 == n_levels;
            let r_prev_ceil = if li == 0 {
                r_rough_top
            } else {
                radial_levels[li - 1]
            };

            if is_finish {
                // Keep final FinishCut pass 100% continuous over the full window at tight smooth_tol.
                // When n_levels == 1 (!has_emitted), level_th_offset == 0.0 for bit-exact golden parity.
                let level_th_offset = if has_emitted {
                    let base_th0 = base_refined.first().map_or(start_deg, |p| p.1);
                    next_monotonic_rotary_deg(cur_th, base_th0) - base_th0
                } else {
                    0.0
                };
                let level_pts: Vec<(f64, f64, f64, f64)> = base_refined
                    .iter()
                    .map(|&(u, th, c, z)| {
                        (u, th + level_th_offset, c, clamp_to_shell(c, z, r_ceil))
                    })
                    .collect();

                let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                if let Some(&(u0, th0, c0, z0)) = pts.first() {
                    let p0 = off_center_wcs(rot, u0, c0, z0);
                    builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                    builder.rotary_linear_to(
                        p0,
                        th0,
                        plunge_feed,
                        c0.hypot(z0).max(1.0),
                        MotionRole::Plunge,
                    );
                    for &(u, th, c, z) in pts.iter().skip(1) {
                        builder.rotary_linear_to(
                            off_center_wcs(rot, u, c, z),
                            th,
                            cut_feed,
                            c.hypot(z).max(1.0),
                            MotionRole::FinishCut,
                        );
                    }
                    if let Some(&(ul, thl, cl, zl)) = pts.last() {
                        let pl = off_center_wcs(rot, ul, cl, zl);
                        builder.rotary_rapid_to(DVec3::new(pl.x, pl.y, safe_z_wcs), thl);
                        cur_th = thl;
                        last_u = ul;
                        has_emitted = true;
                    }
                    builder.pass_count += 1;
                }
                continue;
            }

            // Roughing level (`li + 1 < n_levels`): stock-aware air-cut & already-cleared skipping.
            // Never assume stock is cleared below `r_outer` on `li == 0` or when a lowered radial
            // top ceiling override skipped outer stock, so approach/link rapids never enter uncut stock.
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
            let pad_deg = (tool_r / r_ceil.max(2.0)).to_degrees().clamp(3.0, 15.0);

            // Fast axial corner-clearing on box-stock levels strictly above the entire target mesh
            if r_ceil >= mesh_max_r_clear + 0.05 && n_turns >= 3.0 {
                let delta_deg = (stepover_mm.min(tool_d * 0.75) / r_ceil.max(2.0))
                    .to_degrees()
                    .clamp(0.5, 15.0);
                let (active_frac, bands) = find_box_corner_active_angular_bands(
                    &ctx.setup.stock,
                    rot,
                    u_start,
                    u_end,
                    start_deg,
                    tool_r,
                    r_ceil,
                    delta_deg.max(pad_deg * 0.5),
                    15.0,
                );
                if active_frac <= 0.0 || bands.is_empty() {
                    continue;
                }
                if active_frac < 0.75 {
                    let r_corner_bound =
                        if li > 0 && r_ceiling_override.is_none() && stepover_mm < tool_d * 0.95 {
                            r_prev_ceil
                        } else {
                            r_outer
                        };
                    let r_link = (r_corner_bound + 2.0).min(safe_z_rel);
                    let z_link = rot.center_wcs.z + r_link;
                    for (th_lo, th_hi) in bands {
                        ctx.check_cancel()?;
                        let span_deg = (th_hi - th_lo).max(0.0);
                        let n_band_lanes = ((span_deg / delta_deg).ceil() as usize).max(1);
                        let band_step = span_deg / (n_band_lanes as f64);
                        let band_start_th = if has_emitted {
                            next_monotonic_rotary_deg(cur_th, th_lo)
                        } else {
                            start_deg + (th_lo - start_deg).rem_euclid(360.0)
                        };
                        let (mut u_cur, mut u_other) =
                            if (last_u - u_end).abs() < (last_u - u_start).abs() {
                                (u_end, u_start)
                            } else {
                                (u_start, u_end)
                            };
                        let z_travel_req = if has_emitted { z_link } else { safe_z_wcs };
                        emit_safe_link_and_plunge_4ax(
                            builder,
                            &ctx.setup.stock,
                            rot,
                            u_cur,
                            band_start_th,
                            0.0,
                            r_ceil,
                            z_travel_req,
                            r_corner_bound,
                            tool_r,
                            stepover_mm,
                            tool_d,
                            plunge_feed,
                        );
                        for k in 0..=n_band_lanes {
                            let th_k = band_start_th + (k as f64) * band_step;
                            if k > 0 {
                                builder.rotary_linear_to(
                                    off_center_wcs(rot, u_cur, 0.0, r_ceil),
                                    th_k,
                                    cut_feed,
                                    r_ceil.max(1.0),
                                    MotionRole::LinkTransition,
                                );
                            }
                            builder.rotary_linear_to(
                                off_center_wcs(rot, u_other, 0.0, r_ceil),
                                th_k,
                                cut_feed,
                                r_ceil.max(1.0),
                                MotionRole::Cut,
                            );
                            std::mem::swap(&mut u_cur, &mut u_other);
                            cur_th = th_k;
                            last_u = u_cur;
                        }
                        has_emitted = true;
                        builder.pass_count += 1;
                    }
                    if let Some(last) = builder.current_pos()
                        && last.z < z_link - 1e-4
                    {
                        builder.rotary_rapid_to(
                            DVec3::new(last.x, last.y, z_link),
                            builder.current_rotary_deg(),
                        );
                    }
                    continue;
                }
            }

            let active: Vec<bool> = base_refined
                .par_iter()
                .map(|&(u, th, c, z)| {
                    let z_prev = clamp_to_shell(c, z, r_prev_ceil);
                    let z_cut = clamp_to_shell(c, z, r_ceil);
                    if z_cut >= z_prev - 0.02 {
                        return false;
                    }
                    let z_stock = eval_rotary_stock_z_rel_under_cutter(
                        &ctx.setup.stock,
                        rot,
                        u,
                        c,
                        tool_r,
                        th,
                    );
                    z_cut < z_stock + 0.05
                })
                .collect();

            // Merge intra-revolution cleared-crest gaps (< 270°) within the same axial pass so
            // eccentric parts (e.g., crankshafts) skim smoothly over a single-turn crest at
            // `clamp_to_shell(c, z, r_ceil)` without per-revolution lift/plunge thrashing, while
            // still lifting and skipping multi-turn completely cleared axial bands.
            let runs = extract_padded_merged_rotary_runs(
                &base_coords_refined,
                &active,
                tool_r.max(0.5),
                pad_deg,
                stepover_mm.max(tool_d),
                270.0,
            );
            if runs.is_empty() {
                continue;
            }

            let mut prev_run_end_idx: Option<usize> = None;
            for (s, e) in runs {
                ctx.check_cancel()?;
                let base_th0 = base_refined[s].1;
                let th_start_actual = if has_emitted {
                    next_monotonic_rotary_deg(cur_th, base_th0)
                } else {
                    start_deg + (base_th0 - start_deg).rem_euclid(360.0)
                };
                let th_shift = th_start_actual - base_th0;
                let level_pts: Vec<(f64, f64, f64, f64)> = base_refined[s..=e]
                    .iter()
                    .map(|&(u, th, c, z)| (u, th + th_shift, c, clamp_to_shell(c, z, r_ceil)))
                    .collect();
                let pts = decimate_4axis_strip(&level_pts, rough_tol);
                let Some(&(u0, th0, c0, z0)) = pts.first() else {
                    continue;
                };

                let z_link = if !has_emitted {
                    safe_z_wcs
                } else if let Some(prev_end) = prev_run_end_idx {
                    if base_refined[s].1 - base_refined[prev_end].1 >= 360.0 {
                        safe_z_wcs
                    } else {
                        let max_r_gap = base_refined[prev_end..=s]
                            .iter()
                            .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                        let max_stock_gap = if has_off_center {
                            base_refined[prev_end..=s]
                                .iter()
                                .fold(0.0_f64, |acc, &(u, th, c, _)| {
                                    acc.max(eval_rotary_stock_z_rel_under_cutter(
                                        &ctx.setup.stock,
                                        rot,
                                        u,
                                        c,
                                        tool_r,
                                        th,
                                    ))
                                })
                                .min(r_outer)
                        } else {
                            r_stock_bound
                        };
                        let r_link = (max_r_gap.max(max_stock_gap) + 2.0).min(safe_z_rel);
                        rot.center_wcs.z + r_link
                    }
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
                for &(u, th, c, z) in pts.iter().skip(1) {
                    builder.rotary_linear_to(
                        off_center_wcs(rot, u, c, z),
                        th,
                        cut_feed,
                        c.hypot(z).max(1.0),
                        MotionRole::Cut,
                    );
                }
                if let Some(&(ul, thl, _, _)) = pts.last() {
                    cur_th = thl;
                    last_u = ul;
                    has_emitted = true;
                }
                prev_run_end_idx = Some(e);
                builder.pass_count += 1;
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
    } else {
        let n_lanes = (((u_end - u_start) / stepover_mm).ceil() as usize).max(1);
        let lane_du = (u_end - u_start) / (n_lanes as f64);
        let n_ang = (((end_deg - start_deg) / d_theta).ceil() as usize).max(4);
        let ang_step = (end_deg - start_deg) / (n_ang as f64);

        let refined_lanes: Vec<Vec<(f64, f64, f64, f64)>> = (0..=n_lanes)
            .map(|lane| {
                let u = u_start + (lane as f64) * lane_du;
                let reverse = match cut_direction {
                    RotaryCutDirection::ZigZag => lane % 2 == 1,
                    RotaryCutDirection::Climb => false,
                    RotaryCutDirection::Conventional => true,
                };
                let coords: Vec<(f64, f64)> = (0..=n_ang)
                    .map(|k| {
                        let kk = if reverse { n_ang - k } else { k };
                        (u, start_deg + (kk as f64) * ang_step)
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
        ctx.check_cancel()?;

        // Precompute exact gouge-free ZigZag axial link transitions (`u_prev -> u_cur`) at the
        // shared sector endpoint angle `th0` so diagonal helical crests are never clipped.
        let link_steps = ((lane_du / 0.25).ceil() as usize).clamp(2, 64);
        let lane_links: Vec<Vec<(f64, f64, f64, f64)>> = (0..=n_lanes)
            .map(|lane| {
                if lane == 0 || cut_direction != RotaryCutDirection::ZigZag {
                    return Vec::new();
                }
                let Some(&(u0, th0, _, _)) = refined_lanes[lane].first() else {
                    return Vec::new();
                };
                let u_prev = u_start + ((lane - 1) as f64) * lane_du;
                let coords: Vec<(f64, f64)> = (0..=link_steps)
                    .map(|s| {
                        let t = (s as f64) / (link_steps as f64);
                        (u_prev + t * (u0 - u_prev), th0)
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
        ctx.check_cancel()?;

        let mut r_min_surf = f64::INFINITY;
        let mut r_max_surf = 0.0_f64;
        for lane in &refined_lanes {
            let (lo, hi) = surface_radius_bounds(lane);
            r_min_surf = r_min_surf.min(lo);
            r_max_surf = r_max_surf.max(hi);
        }
        for link in &lane_links {
            let (lo, hi) = surface_radius_bounds(link);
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
                    let level_pts: Vec<(f64, f64, f64, f64)> = base_lane
                        .iter()
                        .map(|&(u, th, c, z)| (u, th, c, clamp_to_shell(c, z, r_ceil)))
                        .collect();
                    let pts = decimate_4axis_strip(&level_pts, smooth_tol);
                    if let Some(&(u0, th0, c0, z0)) = pts.first() {
                        let p0 = off_center_wcs(rot, u0, c0, z0);
                        let need_retract = lane == 0 || cut_direction != RotaryCutDirection::ZigZag;
                        if need_retract {
                            builder.rotary_rapid_to(DVec3::new(p0.x, p0.y, safe_z_wcs), th0);
                            builder.rotary_linear_to(
                                p0,
                                th0,
                                plunge_feed,
                                c0.hypot(z0).max(1.0),
                                MotionRole::Plunge,
                            );
                        } else if lane_links[lane].len() >= 2 {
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
                            builder.rotary_linear_to(
                                p0,
                                th0,
                                cut_feed,
                                c0.hypot(z0).max(1.0),
                                MotionRole::LinkTransition,
                            );
                        }
                        for &(uu, th, c, z) in pts.iter().skip(1) {
                            builder.rotary_linear_to(
                                off_center_wcs(rot, uu, c, z),
                                th,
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
                let has_off_center =
                    !matches!(c_field, CrossOffsetField::Fixed(c) if c.abs() <= 1e-3);
                let r_stock_bound = if li > 0
                    && r_ceiling_override.is_none()
                    && stepover_mm < tool_d * 0.95
                    && !has_off_center
                {
                    r_prev_ceil
                } else {
                    r_outer
                };
                let pad_deg = (tool_r / r_ceil.max(2.0)).to_degrees().clamp(3.0, 15.0);
                let mut prev_lane_continuous = false;

                for (lane, base_lane) in refined_lanes.iter().enumerate() {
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
                        pad_deg,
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
                            if lane_links[lane].len() >= 2 {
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
                                builder.rotary_linear_to(
                                    off_center_wcs(rot, u0, c0, z0),
                                    th0,
                                    cut_feed,
                                    c0.hypot(z0).max(1.0),
                                    MotionRole::LinkTransition,
                                );
                            }
                        } else {
                            let z_link = if let Some(pe) = prev_run_end {
                                let max_r_gap = base_lane[pe..=s]
                                    .iter()
                                    .fold(0.0_f64, |acc, &(_, _, c, z)| acc.max(z.hypot(c)));
                                rot.center_wcs.z
                                    + (max_r_gap.max(r_stock_bound) + 2.0).min(safe_z_rel)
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
                        for &(uu, th, c, z) in pts.iter().skip(1) {
                            builder.rotary_linear_to(
                                off_center_wcs(rot, uu, c, z),
                                th,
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
    }

    Ok(())
}
