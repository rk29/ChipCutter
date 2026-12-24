use chip_geom2d::{PocketRegion2D, find_helical_entry_pole};
use chip_math::{ArcPolyline2D, DVec2, DVec3};

use crate::{
    cl_data::MotionRole,
    params::{EntryStrategy, LeadConfig},
    rest2d::RegionSet2D,
    strategies::StrategyExecContext,
    surface3d::{is_2d_arc_clear_of_avoid, is_2d_segment_clear_of_avoid},
    toolpath::{ToolpathBuilder, XyArcMove},
};

pub(super) struct PocketFinishLeadPlan {
    pub(super) p_arc_start: DVec2,
    pub(super) p_arc_end: DVec2,
    pub(super) center_xy: DVec2,
    pub(super) radius_mm: f64,
    pub(super) ccw: bool,
    pub(super) has_arc: bool,
    pub(super) has_linear: bool,
    pub(super) scale_used: f64,
}

#[inline]
fn is_point_inside_or_on_region(pt: DVec2, region: &PocketRegion2D) -> bool {
    region.contains_interior_point(pt) || region.min_boundary_distance(pt) <= 1e-3
}

fn is_segment_inside_or_on_region(a: DVec2, b: DVec2, region: &PocketRegion2D) -> bool {
    let dist = a.distance(b);
    if dist <= 1e-5 {
        return is_point_inside_or_on_region(a, region);
    }
    let steps = ((dist / 0.25).ceil() as usize).clamp(4, 32);
    for i in 0..=steps {
        let t = (i as f64) / (steps as f64);
        if !is_point_inside_or_on_region(a.lerp(b, t), region) {
            return false;
        }
    }
    true
}

fn is_arc_inside_or_on_region(
    start: DVec2,
    center: DVec2,
    radius: f64,
    signed_sweep_rad: f64,
    region: &PocketRegion2D,
) -> bool {
    if radius <= 1e-6 {
        return is_point_inside_or_on_region(start, region);
    }
    let a0 = (start.y - center.y).atan2(start.x - center.x);
    let arc_len = radius * signed_sweep_rad.abs();
    let n = (arc_len / 0.25).ceil().clamp(8.0, 64.0) as usize;
    for k in 0..=n {
        let theta = a0 + signed_sweep_rad * (k as f64 / n as f64);
        let pt = DVec2::new(
            center.x + radius * theta.cos(),
            center.y + radius * theta.sin(),
        );
        if !is_point_inside_or_on_region(pt, region) {
            return false;
        }
    }
    true
}

fn resolve_finish_wall_inward_normal(
    anchor_pt: DVec2,
    t: DVec2,
    fin_reg: &PocketRegion2D,
) -> Option<(DVec2, bool)> {
    let n_left = DVec2::new(-t.y, t.x);
    let n_right = DVec2::new(t.y, -t.x);
    for eps in [0.05_f64, 0.01] {
        if fin_reg.contains_interior_point(anchor_pt + n_left * eps) {
            return Some((n_left, true));
        }
        if fin_reg.contains_interior_point(anchor_pt + n_right * eps) {
            return Some((n_right, false));
        }
    }
    None
}

pub(super) fn plan_pocket_finish_lead_in(
    anchor_pt: DVec2,
    anchor_tan: DVec2,
    lead: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> Option<PocketFinishLeadPlan> {
    if !lead.enabled {
        return None;
    }
    let t = anchor_tan.normalize_or_zero();
    if t.length_squared() < 0.5 {
        return None;
    }
    let (n_safe, ccw) = resolve_finish_wall_inward_normal(anchor_pt, t, fin_reg)?;

    let base_r = lead.horizontal_radius.value_mm.max(0.0);
    let base_lin = lead.linear_length.value_mm.max(0.0);
    let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();
    if (base_r <= 1e-4 || sweep_rad <= 1e-3) && base_lin <= 1e-4 {
        return None;
    }

    for &scale in &[1.0_f64, 0.75, 0.5, 0.25] {
        let r_h = base_r * scale;
        let l_lin = base_lin * scale;
        let has_arc = r_h > 1e-4 && sweep_rad > 1e-3;
        let has_linear = l_lin > 1e-4;
        if !has_arc && !has_linear {
            continue;
        }
        if base_r > 0.15 && has_arc && r_h < 0.15 {
            continue;
        }

        let p_arc_end = anchor_pt - t * l_lin;
        let c_in = p_arc_end + n_safe * r_h;
        let p_arc_start = if has_arc {
            p_arc_end + n_safe * (r_h * (1.0 - sweep_rad.cos())) - t * (r_h * sweep_rad.sin())
        } else {
            p_arc_end
        };
        let signed_sweep = if ccw { sweep_rad } else { -sweep_rad };

        if has_arc {
            if !fin_reg.contains_interior_point(p_arc_start) {
                continue;
            }
            if !is_arc_inside_or_on_region(p_arc_start, c_in, r_h, signed_sweep, fin_reg) {
                continue;
            }
        }
        if has_linear && !is_segment_inside_or_on_region(p_arc_end, anchor_pt, fin_reg) {
            continue;
        }
        if let Some(av) = combined_avoid {
            if has_arc && !is_2d_arc_clear_of_avoid(p_arc_start, c_in, r_h, signed_sweep, av) {
                continue;
            }
            if has_linear && !is_2d_segment_clear_of_avoid(p_arc_end, anchor_pt, av) {
                continue;
            }
        }

        return Some(PocketFinishLeadPlan {
            p_arc_start,
            p_arc_end,
            center_xy: c_in,
            radius_mm: r_h,
            ccw,
            has_arc,
            has_linear,
            scale_used: scale,
        });
    }
    None
}

pub(super) fn plan_pocket_finish_lead_out(
    anchor_pt: DVec2,
    anchor_tan: DVec2,
    lead: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> Option<PocketFinishLeadPlan> {
    if !lead.enabled {
        return None;
    }
    let t = anchor_tan.normalize_or_zero();
    if t.length_squared() < 0.5 {
        return None;
    }
    let (n_safe, ccw) = resolve_finish_wall_inward_normal(anchor_pt, t, fin_reg)?;

    let base_r = lead.horizontal_radius.value_mm.max(0.0);
    let base_lin = lead.linear_length.value_mm.max(0.0);
    let sweep_rad = lead.horizontal_sweep_deg.clamp(0.0, 180.0).to_radians();
    if (base_r <= 1e-4 || sweep_rad <= 1e-3) && base_lin <= 1e-4 {
        return None;
    }

    for &scale in &[1.0_f64, 0.75, 0.5, 0.25] {
        let r_h = base_r * scale;
        let l_lin = base_lin * scale;
        let has_arc = r_h > 1e-4 && sweep_rad > 1e-3;
        let has_linear = l_lin > 1e-4;
        if !has_arc && !has_linear {
            continue;
        }
        if base_r > 0.15 && has_arc && r_h < 0.15 {
            continue;
        }

        let p_arc_start = anchor_pt + t * l_lin;
        let c_out = p_arc_start + n_safe * r_h;
        let p_arc_end = if has_arc {
            p_arc_start + n_safe * (r_h * (1.0 - sweep_rad.cos())) + t * (r_h * sweep_rad.sin())
        } else {
            p_arc_start
        };
        let signed_sweep = if ccw { sweep_rad } else { -sweep_rad };

        if has_linear && !is_segment_inside_or_on_region(anchor_pt, p_arc_start, fin_reg) {
            continue;
        }
        if has_arc {
            if !fin_reg.contains_interior_point(p_arc_end) {
                continue;
            }
            if !is_arc_inside_or_on_region(p_arc_start, c_out, r_h, signed_sweep, fin_reg) {
                continue;
            }
        }
        if let Some(av) = combined_avoid {
            if has_linear && !is_2d_segment_clear_of_avoid(anchor_pt, p_arc_start, av) {
                continue;
            }
            if has_arc && !is_2d_arc_clear_of_avoid(p_arc_start, c_out, r_h, signed_sweep, av) {
                continue;
            }
        }

        return Some(PocketFinishLeadPlan {
            p_arc_start,
            p_arc_end,
            center_xy: c_out,
            radius_mm: r_h,
            ccw,
            has_arc,
            has_linear,
            scale_used: scale,
        });
    }
    None
}

pub(super) fn choose_lead_safe_finish_seam(
    span: &ArcPolyline2D,
    cur_xy: Option<DVec2>,
    lead_in: &LeadConfig,
    fin_reg: &PocketRegion2D,
    combined_avoid: Option<&RegionSet2D>,
) -> ArcPolyline2D {
    if !span.closed || !lead_in.enabled || span.segments.is_empty() {
        return span.clone();
    }
    if let Some((s_xy, s_tan)) = span.sample_at_fraction(0.0)
        && let Some(plan) =
            plan_pocket_finish_lead_in(s_xy, s_tan, lead_in, fin_reg, combined_avoid)
        && (plan.scale_used - 1.0).abs() <= 1e-6
    {
        return span.clone();
    }

    let mut best: Option<(f64, f64, f64)> = None;
    let mut accum = 0.0_f64;
    for seg in &span.segments {
        let seg_len = seg.length();
        if seg_len > 1e-4
            && let Some((mid_pt, mid_tan)) = seg.eval_at(0.5)
            && let Some(plan) =
                plan_pocket_finish_lead_in(mid_pt, mid_tan, lead_in, fin_reg, combined_avoid)
        {
            let metric = cur_xy.map_or(-seg_len, |c| c.distance_squared(plan.p_arc_start));
            let s_mid = accum + 0.5 * seg_len;
            let is_better = match best {
                None => true,
                Some((prev_scale, prev_metric, _)) => {
                    plan.scale_used > prev_scale + 1e-6
                        || ((plan.scale_used - prev_scale).abs() <= 1e-6 && metric < prev_metric)
                }
            };
            if is_better {
                best = Some((plan.scale_used, metric, s_mid));
            }
        }
        accum += seg_len;
    }

    if let Some((_, _, best_s)) = best {
        span.rotate_closed_seam(best_s)
    } else {
        span.clone()
    }
}

pub(super) fn is_chord_inside_region(a: DVec2, b: DVec2, region: &PocketRegion2D) -> bool {
    let dist = a.distance(b);
    if dist <= 1e-5 {
        return true;
    }
    let steps = ((dist / 0.5).ceil() as usize).clamp(4, 32);
    for i in 1..steps {
        let t = (i as f64) / (steps as f64);
        if !region.contains_interior_point(a.lerp(b, t)) {
            return false;
        }
    }
    true
}

pub(super) fn retract_and_plunge(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    xy: DVec2,
    z_cut: f64,
    retract_z: f64,
) {
    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-6
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
    builder.rapid_to(DVec3::new(xy.x, xy.y, retract_z));
    builder.rapid_to(DVec3::new(xy.x, xy.y, ctx.heights.feed_z_wcs));
    builder.linear_to(
        DVec3::new(xy.x, xy.y, z_cut),
        ctx.cutting.plunge_feed_mm_min,
        MotionRole::Plunge,
    );
}

pub(super) struct PocketCavityEntrySpec<'a> {
    pub(super) entry_region: &'a PocketRegion2D,
    /// Full collision-free eroded pocket cavity containing `entry_region` (used when an inside-out
    /// innermost leaf sliver is narrower than `min_ramp_diameter` despite the cavity being wide).
    pub(super) cavity_region: &'a PocketRegion2D,
    pub(super) first_ring: &'a mut ArcPolyline2D,
    pub(super) ring_start_xy: DVec2,
    pub(super) prev_level_z: f64,
    pub(super) z_cut: f64,
    pub(super) retract_z: f64,
}

struct RingLinearRampSpec<'a> {
    ring: &'a ArcPolyline2D,
    ring_start_xy: DVec2,
    ramp_top_z: f64,
    z_cut: f64,
    angle_rad: f64,
    retract_z: f64,
}

struct ResolvedHelicalEntry {
    center_xy: DVec2,
    radius_mm: f64,
    target_ring_xy: DVec2,
    rotate_ring_seam_s_mm: Option<f64>,
}

/// Resolves a collision-free helical entry pole for `entry_region`, falling back to the full
/// collision-free `cavity_region` when an inside-out innermost leaf ring is narrower than
/// `min_helix_r` due to stepover remainder while still verifying a collision-free transition into
/// `first_ring`.
fn resolve_helical_entry_in_cavity(
    entry_region: &PocketRegion2D,
    cavity_region: &PocketRegion2D,
    first_ring: &ArcPolyline2D,
    ring_start_xy: DVec2,
    min_helix_r: f64,
    max_helix_r: f64,
) -> Option<ResolvedHelicalEntry> {
    let leaf_pole = find_helical_entry_pole(entry_region);
    if let Some(pole) = leaf_pole
        && pole.max_helix_radius_mm >= min_helix_r
    {
        let r_helix = pole.max_helix_radius_mm.min(max_helix_r).max(min_helix_r);
        let h_start = pole.center_xy + DVec2::new(r_helix, 0.0);
        if is_chord_inside_region(h_start, ring_start_xy, cavity_region) {
            return Some(ResolvedHelicalEntry {
                center_xy: pole.center_xy,
                radius_mm: r_helix,
                target_ring_xy: ring_start_xy,
                rotate_ring_seam_s_mm: None,
            });
        }
    }

    let eval_candidate = |c: DVec2| -> Option<(ResolvedHelicalEntry, f64, f64)> {
        if !cavity_region.contains_interior_point(c) {
            return None;
        }
        let clr = cavity_region.min_boundary_distance(c);
        if clr < min_helix_r {
            return None;
        }
        let r_helix = clr.min(max_helix_r).max(min_helix_r);
        let h_start = c + DVec2::new(r_helix, 0.0);
        let (target_ring_xy, rotate_ring_seam_s_mm) =
            if is_chord_inside_region(h_start, ring_start_xy, cavity_region) {
                (ring_start_xy, None)
            } else if first_ring.closed
                && let Some(proj) = first_ring.project_point(h_start)
                && is_chord_inside_region(h_start, proj.point, cavity_region)
            {
                (proj.point, Some(proj.s_mm))
            } else {
                return None;
            };
        let link_dist = h_start.distance(target_ring_xy);
        Some((
            ResolvedHelicalEntry {
                center_xy: c,
                radius_mm: r_helix,
                target_ring_xy,
                rotate_ring_seam_s_mm,
            },
            clr,
            link_dist,
        ))
    };

    let mut local_candidates: Vec<DVec2> = Vec::with_capacity(18);
    if let Some(pole) = leaf_pole {
        local_candidates.push(pole.center_xy);
    }
    let leaf_aabb = entry_region.exact_aabb();
    if leaf_aabb.is_valid() {
        local_candidates.push(leaf_aabb.center());
    }
    for i in 0..16 {
        let frac = (i as f64 + 0.5) / 16.0;
        if let Some((pt, _)) = first_ring.sample_at_fraction(frac) {
            local_candidates.push(pt);
        }
    }

    let mut best_local: Option<(ResolvedHelicalEntry, f64, f64)> = None;
    for cand in local_candidates {
        if let Some(res) = eval_candidate(cand) {
            let better = match &best_local {
                None => true,
                Some((prev, prev_clr, prev_dist)) => {
                    if (res.0.radius_mm - prev.radius_mm).abs() > 1e-3 {
                        res.0.radius_mm > prev.radius_mm
                    } else if (res.1 - *prev_clr).abs() > 1e-3 {
                        res.1 > *prev_clr
                    } else {
                        res.2 < *prev_dist
                    }
                }
            };
            if better {
                best_local = Some(res);
            }
        }
    }
    if let Some((entry, _, _)) = best_local {
        return Some(entry);
    }

    find_helical_entry_pole(cavity_region)
        .and_then(|pole| eval_candidate(pole.center_xy))
        .map(|(entry, _, _)| entry)
}

pub(super) fn emit_pocket_cavity_entry(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    spec: &mut PocketCavityEntrySpec<'_>,
) {
    let entry_region = spec.entry_region;
    let cavity_region = spec.cavity_region;
    let ring_start_xy = spec.ring_start_xy;
    let prev_level_z = spec.prev_level_z;
    let z_cut = spec.z_cut;
    let retract_z = spec.retract_z;

    let tool_d = ctx.tool.geometry.cutting_diameter_mm();
    let ramp_top_z = (prev_level_z + 0.5).min(ctx.heights.feed_z_wcs);
    let angle_rad = ctx.linking.ramp_angle_deg.clamp(0.5, 25.0).to_radians();

    match ctx.linking.entry_mode {
        EntryStrategy::Plunge => {
            retract_and_plunge(ctx, builder, ring_start_xy, z_cut, retract_z);
        }
        EntryStrategy::PreDrilled { point_wcs } => {
            retract_and_plunge(ctx, builder, point_wcs, z_cut, retract_z);
            builder.linear_to(
                DVec3::new(ring_start_xy.x, ring_start_xy.y, z_cut),
                ctx.cutting.lead_feed_mm_min,
                MotionRole::LeadIn,
            );
        }
        EntryStrategy::HelicalRamp => {
            let max_helix_r = (0.42 * tool_d).max(0.05);
            let min_helix_r =
                (0.5 * ctx.linking.min_ramp_diameter.value_mm.max(0.2)).min(max_helix_r);
            if let Some(resolved) = resolve_helical_entry_in_cavity(
                entry_region,
                cavity_region,
                spec.first_ring,
                ring_start_xy,
                min_helix_r,
                max_helix_r,
            ) {
                if let Some(rot_s) = resolved.rotate_ring_seam_s_mm {
                    *spec.first_ring = spec.first_ring.rotate_closed_seam(rot_s);
                }
                let r_helix = resolved.radius_mm;
                let c = resolved.center_xy;
                let target_ring_xy = resolved.target_ring_xy;
                let h_start = c + DVec2::new(r_helix, 0.0);
                let h_opp = c - DVec2::new(r_helix, 0.0);

                if let Some(cur) = builder.current_pos()
                    && cur.z < retract_z - 1e-6
                {
                    builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
                }
                builder.rapid_to(DVec3::new(h_start.x, h_start.y, retract_z));
                builder.rapid_to(DVec3::new(h_start.x, h_start.y, ctx.heights.feed_z_wcs));
                builder.linear_to(
                    DVec3::new(h_start.x, h_start.y, ramp_top_z),
                    ctx.cutting.plunge_feed_mm_min,
                    MotionRole::Plunge,
                );

                let drop = (ramp_top_z - z_cut).max(0.0);
                let pitch = (std::f64::consts::TAU * r_helix * angle_rad.tan())
                    .clamp(0.15, ctx.passes.max_stepdown.value_mm.max(0.5));
                let n_revs = (drop / pitch).ceil().max(1.0) as usize;
                let dz = drop / (n_revs as f64);

                for rev in 1..=n_revs {
                    let z_end = if rev == n_revs {
                        z_cut
                    } else {
                        ramp_top_z - dz * (rev as f64)
                    };
                    let z_mid = 0.5 * (builder.current_pos().map_or(ramp_top_z, |p| p.z) + z_end);
                    builder.arc_xy_to(XyArcMove {
                        end_wcs: DVec3::new(h_opp.x, h_opp.y, z_mid),
                        center_xy: c,
                        radius_mm: r_helix,
                        ccw: true,
                        turns: 0,
                        feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                        role: MotionRole::Ramp,
                    });
                    builder.arc_xy_to(XyArcMove {
                        end_wcs: DVec3::new(h_start.x, h_start.y, z_end),
                        center_xy: c,
                        radius_mm: r_helix,
                        ccw: true,
                        turns: 0,
                        feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                        role: MotionRole::Ramp,
                    });
                }
                builder.arc_xy_to(XyArcMove {
                    end_wcs: DVec3::new(h_opp.x, h_opp.y, z_cut),
                    center_xy: c,
                    radius_mm: r_helix,
                    ccw: true,
                    turns: 0,
                    feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                    role: MotionRole::Ramp,
                });
                builder.arc_xy_to(XyArcMove {
                    end_wcs: DVec3::new(h_start.x, h_start.y, z_cut),
                    center_xy: c,
                    radius_mm: r_helix,
                    ccw: true,
                    turns: 0,
                    feed_mm_min: ctx.cutting.ramp_feed_mm_min,
                    role: MotionRole::Ramp,
                });
                builder.linear_to(
                    DVec3::new(target_ring_xy.x, target_ring_xy.y, z_cut),
                    ctx.cutting.lead_feed_mm_min,
                    MotionRole::LeadIn,
                );
                return;
            }

            if builder.warnings.is_empty() {
                builder.warnings.push(
                    "Pocket sub-region narrower than min helix diameter; fell back to linear profile ramp."
                        .to_string(),
                );
            }
            emit_linear_ramp_on_ring(
                ctx,
                builder,
                &RingLinearRampSpec {
                    ring: spec.first_ring,
                    ring_start_xy,
                    ramp_top_z,
                    z_cut,
                    angle_rad,
                    retract_z,
                },
            );
        }
        EntryStrategy::LinearRamp => {
            emit_linear_ramp_on_ring(
                ctx,
                builder,
                &RingLinearRampSpec {
                    ring: spec.first_ring,
                    ring_start_xy,
                    ramp_top_z,
                    z_cut,
                    angle_rad,
                    retract_z,
                },
            );
        }
    }
}

fn emit_linear_ramp_on_ring(
    ctx: &StrategyExecContext<'_>,
    builder: &mut ToolpathBuilder,
    spec: &RingLinearRampSpec<'_>,
) {
    let &RingLinearRampSpec {
        ring,
        ring_start_xy,
        ramp_top_z,
        z_cut,
        angle_rad,
        retract_z,
    } = spec;
    if ring.perimeter() <= 1e-3 {
        retract_and_plunge(ctx, builder, ring_start_xy, z_cut, retract_z);
        return;
    }
    if let Some(cur) = builder.current_pos()
        && cur.z < retract_z - 1e-6
    {
        builder.rapid_to(DVec3::new(cur.x, cur.y, retract_z));
    }
    builder.rapid_to(DVec3::new(ring_start_xy.x, ring_start_xy.y, retract_z));
    builder.rapid_to(DVec3::new(
        ring_start_xy.x,
        ring_start_xy.y,
        ctx.heights.feed_z_wcs,
    ));
    builder.linear_to(
        DVec3::new(ring_start_xy.x, ring_start_xy.y, ramp_top_z),
        ctx.cutting.plunge_feed_mm_min,
        MotionRole::Plunge,
    );

    let drop = (ramp_top_z - z_cut).max(0.0);
    let perim = ring.perimeter();
    let needed_len = drop / angle_rad.tan();
    let n_laps = (needed_len / perim).ceil().max(1.0) as usize;
    let dz = drop / (n_laps as f64);
    let mut cur_z = ramp_top_z;
    for lap in 1..=n_laps {
        let next_z = if lap == n_laps {
            z_cut
        } else {
            ramp_top_z - dz * (lap as f64)
        };
        builder.emit_polyline_2d_z_interp(
            ring,
            cur_z,
            next_z,
            ctx.cutting.ramp_feed_mm_min,
            MotionRole::Ramp,
        );
        cur_z = next_z;
    }
    if builder
        .current_pos()
        .is_some_and(|p| DVec2::new(p.x, p.y).distance(ring_start_xy) > 1e-4)
    {
        builder.linear_to(
            DVec3::new(ring_start_xy.x, ring_start_xy.y, z_cut),
            ctx.cutting.lead_feed_mm_min,
            MotionRole::LeadIn,
        );
    }
}
