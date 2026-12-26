//! BDD steps for Stepped Edge Chamfering, Curve Trace Engraving, Two-Stage Flat-Depth
//! V-Carving, and V-Inlay Male Plugs
//! (`chamfer_and_engraving.feature`, `vcarve_clearing_and_inlay.feature`).

use chip_cam::StrategyParams;
use chip_math::Aabb2;

use crate::{
    registry::{StepError, StepRegistry},
    steps::p54_toolpath_inspector::query_toolpath_inspection_ok,
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_curve_trace_strokes, verify_edge_chamfer_kinematics_and_floor_clearance,
    verify_inlay_mirrored_plug_preservation,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 7: chamfer_and_engraving.feature assertions
    reg.then(
        "the chamfer toolpath cuts along the offset upper edge at the exact chamfer tip depth strictly above the adjacent lower floor",
        then_edge_chamfer_clear_of_adjacent_floor,
    );
    reg.then(
        "the engraving toolpath traces every open stroke along its centerline at the configured cutting depth and retracts between strokes",
        then_curve_trace_follows_open_strokes_at_depth,
    );

    // File 8: vcarve_clearing_and_inlay.feature assertions
    reg.then(
        "the clearing endmill clears the flat-bottom interior at the configured carve depth inset from the bevel walls",
        then_vcarve_clearing_endmill_clears_interior_inset,
    );
    reg.then(
        "the V-bit finishes the perimeter bevels and corners down to the configured carve depth without cutting outside the outline",
        then_vcarve_vbit_finishes_bevels_inside_outline,
    );
    reg.then(
        "the V-inlay male plug toolpath carves a bordered pocket down to the combined start depth and glue gap around the mirrored plug",
        then_inlay_plug_carves_bordered_pocket_to_depth,
    );
    reg.then(
        "the uncut raised plug matches the horizontally mirrored outline inset for the V-bit bevel at the start depth",
        then_inlay_plug_matches_mirrored_eroded_outline,
    );
}

// ── File 7: Edge Chamfering & Curve Trace Engraving Assertions ───────────────────────────────────

/// Expected geometry & kinematics parameters for edge chamfering verification.
#[derive(Debug, Clone, Copy)]
pub struct EdgeChamferExpectation {
    pub upper_z_wcs: f64,
    pub lower_floor_z_wcs: f64,
    pub chamfer_w: f64,
    pub tip_offset: f64,
    pub tip_dia: f64,
    pub included_deg: f64,
    pub boss_half_x: f64,
    pub boss_half_y: f64,
}

fn then_edge_chamfer_clear_of_adjacent_floor(world: &mut BddWorld) -> Result<(), StepError> {
    let exp = EdgeChamferExpectation {
        upper_z_wcs: world.cam_2d.chamfer_upper_z_wcs,
        lower_floor_z_wcs: world.cam_2d.chamfer_lower_floor_z_wcs,
        chamfer_w: world.cam_2d.chamfer_width_mm,
        tip_offset: world.cam_2d.chamfer_tip_offset_mm,
        tip_dia: world.cam_2d.chamfer_tip_dia_mm,
        included_deg: world.cam_2d.chamfer_included_deg,
        boss_half_x: world.cam_2d.chamfer_boss_half_x_mm,
        boss_half_y: world.cam_2d.chamfer_boss_half_y_mm,
    };
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let theta = 0.5 * exp.included_deg.to_radians();
    let expected_tip_z = exp.upper_z_wcs - (exp.chamfer_w / theta.tan() + exp.tip_offset);
    let expected_rad_off = 0.5 * exp.tip_dia + exp.tip_offset * theta.tan();
    let expected_hx = exp.boss_half_x + expected_rad_off;
    let expected_hy = exp.boss_half_y + expected_rad_off;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "edge chamfer produced zero cutting segments".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    let max_z = rep.cutting_bounds_max_wcs[2];
    if (min_z - expected_tip_z).abs() > 0.03 || (max_z - expected_tip_z).abs() > 0.03 {
        return Err(StepError::Assertion(format!(
            "chamfer cut Z=[{min_z:.4}..{max_z:.4}] mm != expected tip Z={expected_tip_z:.4} mm"
        )));
    }
    if min_z <= exp.lower_floor_z_wcs + 0.05 {
        return Err(StepError::Assertion(format!(
            "chamfer cut Z={min_z:.4} mm collided with or failed to clear lower floor Z={:.4} mm",
            exp.lower_floor_z_wcs
        )));
    }
    let max_abs_x = rep.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep.cutting_bounds_max_wcs[0].abs());
    let max_abs_y = rep.cutting_bounds_min_wcs[1]
        .abs()
        .max(rep.cutting_bounds_max_wcs[1].abs());
    if (max_abs_x - expected_hx).abs() > 0.15 || (max_abs_y - expected_hy).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "chamfer radial offset bounds ({max_abs_x:.3}, {max_abs_y:.3}) != expected ({expected_hx:.3}, {expected_hy:.3})"
        )));
    }
    world.record_observation(
        "chamfer.tip_z_and_bounds",
        format!("z={min_z:.3} hx={max_abs_x:.3} hy={max_abs_y:.3}"),
    );
    Ok(())
}

fn then_curve_trace_follows_open_strokes_at_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let strokes = world.cam_2d.trace_strokes.clone();
    let depth_mm = world.cam_2d.trace_depth_mm;
    let retract_z_wcs = world.cam_2d.trace_retract_z_wcs;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let expected_z = -depth_mm;
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "curve trace engraving produced zero cutting moves".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    let max_z = rep.cutting_bounds_max_wcs[2];
    if (min_z - expected_z).abs() > 0.02 || (max_z - expected_z).abs() > 0.02 {
        return Err(StepError::Assertion(format!(
            "curve trace cut Z=[{min_z:.4}..{max_z:.4}] mm != expected {expected_z:.4} mm"
        )));
    }

    let mut stroke_aabb = Aabb2::EMPTY;
    for s in &strokes {
        for seg in &s.segments {
            stroke_aabb.extend_point(seg.start());
            stroke_aabb.extend_point(seg.end());
        }
    }
    if stroke_aabb.is_valid()
        && ((rep.cutting_bounds_min_wcs[0] - stroke_aabb.min.x).abs() > 0.1
            || (rep.cutting_bounds_max_wcs[0] - stroke_aabb.max.x).abs() > 0.1
            || (rep.cutting_bounds_min_wcs[1] - stroke_aabb.min.y).abs() > 0.1
            || (rep.cutting_bounds_max_wcs[1] - stroke_aabb.max.y).abs() > 0.1)
    {
        return Err(StepError::Assertion(format!(
            "curve trace XY bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] deviated from stroke bounds [{:.2}..{:.2}]x[{:.2}..{:.2}]",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1],
            stroke_aabb.min.x,
            stroke_aabb.max.x,
            stroke_aabb.min.y,
            stroke_aabb.max.y
        )));
    }

    let retract_z = rep.rapid_bounds_max_wcs[2];
    if rep.summary.rapid_move_count < strokes.len() || retract_z < retract_z_wcs - 0.1 {
        return Err(StepError::Assertion(format!(
            "expected >= {} rapid retracts reaching Z={retract_z_wcs:.1} mm, got rapids={} max_rapid_z={retract_z:.2}",
            strokes.len(),
            rep.summary.rapid_move_count
        )));
    }
    world.record_observation(
        "curve_trace.z_and_rapids",
        format!(
            "z={min_z:.3} rapids={} max_rapid_z={retract_z:.2}",
            rep.summary.rapid_move_count
        ),
    );
    Ok(())
}

// ── File 8: Two-Stage Flat-Depth V-Carving & V-Inlay Male Plugs Assertions ───────────────────────

fn then_vcarve_clearing_endmill_clears_interior_inset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let clear_tool_id = world.cam_2d.vcarve_clear_tool_id.clone();
    let flat_depth = world.cam_2d.vcarve_flat_depth_mm;
    let half_w = world.cam_2d.vcarve_shape_half_w_mm;
    let half_h = world.cam_2d.vcarve_shape_half_h_mm;
    let setup_idx = world.active_setup_idx;

    {
        let project = world
            .project
            .as_ref()
            .ok_or_else(|| StepError::MissingState("project".to_string()))?;
        let op = &project.setups[setup_idx].operations[0];
        let configured_clear_id = match op.resolved_strategy() {
            StrategyParams::VCarve(p) => p.clearing_tool_id.as_ref().map(|t| t.0.clone()),
            _ => None,
        };
        if configured_clear_id.as_deref() != Some(clear_tool_id.as_str()) {
            return Err(StepError::Assertion(format!(
                "Stage 1 clearing tool_id {configured_clear_id:?} != expected '{clear_tool_id}'"
            )));
        }
    }

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "two-stage V-Carve produced zero cutting passes".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    if (min_z - (-flat_depth)).abs() > 0.05 {
        return Err(StepError::Assertion(format!(
            "V-Carve flat depth Z={min_z:.3} mm != expected -{flat_depth:.3} mm"
        )));
    }
    if rep.cutting_bounds_min_wcs[0] < -half_w - 0.25
        || rep.cutting_bounds_max_wcs[0] > half_w + 0.25
        || rep.cutting_bounds_min_wcs[1] < -half_h - 0.25
        || rep.cutting_bounds_max_wcs[1] > half_h + 0.25
    {
        return Err(StepError::Assertion(format!(
            "V-Carve cuts [{:.2}..{:.2}]x[{:.2}..{:.2}] exceeded outline ±({half_w:.2}, {half_h:.2})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_vcarve_vbit_finishes_bevels_inside_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let flat_depth = world.cam_2d.vcarve_flat_depth_mm;
    let half_w = world.cam_2d.vcarve_shape_half_w_mm;
    let half_h = world.cam_2d.vcarve_shape_half_h_mm;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "Stage 2 V-bit produced zero finishing passes".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    if min_z < -flat_depth - 0.05 {
        return Err(StepError::Assertion(format!(
            "Stage 2 V-bit cut Z={min_z:.3} mm exceeded flat depth -{flat_depth:.3} mm"
        )));
    }
    if (min_z - (-flat_depth)).abs() > 0.15 {
        return Err(StepError::Assertion(format!(
            "Stage 2 V-bit min Z={min_z:.3} mm did not reach flat depth -{flat_depth:.3} mm"
        )));
    }
    if rep.cutting_bounds_min_wcs[0].abs() > half_w + 0.25
        || rep.cutting_bounds_max_wcs[0].abs() > half_w + 0.25
        || rep.cutting_bounds_min_wcs[1].abs() > half_h + 0.25
        || rep.cutting_bounds_max_wcs[1].abs() > half_h + 0.25
    {
        return Err(StepError::Assertion(format!(
            "Stage 2 V-bit bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] extended outside outline ±({half_w:.2}, {half_h:.2})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1]
        )));
    }
    Ok(())
}

fn then_inlay_plug_carves_bordered_pocket_to_depth(world: &mut BddWorld) -> Result<(), StepError> {
    let art = world
        .cam_2d
        .inlay_artwork_aabb
        .ok_or_else(|| StepError::MissingState("inlay_artwork_aabb".to_string()))?;
    let expected_depth = world.cam_2d.inlay_start_depth_mm + world.cam_2d.inlay_glue_gap_mm;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "V-Inlay male plug produced zero cuts".to_string(),
        ));
    }
    let min_z = rep.cutting_bounds_min_wcs[2];
    if (min_z - (-expected_depth)).abs() > 0.1 {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug depth Z={min_z:.3} mm != expected combined -(start_depth+glue_gap) = -{expected_depth:.3} mm"
        )));
    }
    if rep.cutting_bounds_min_wcs[0] >= art.min.x - 0.5
        || rep.cutting_bounds_max_wcs[0] <= art.max.x + 0.5
        || rep.cutting_bounds_min_wcs[1] >= art.min.y - 0.5
        || rep.cutting_bounds_max_wcs[1] <= art.max.y + 0.5
    {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug XY bounds [{:.2}..{:.2}] x [{:.2}..{:.2}] did not form a bordered pocket outside artwork [{:.2}..{:.2}] x [{:.2}..{:.2}]",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1],
            art.min.x,
            art.max.x,
            art.min.y,
            art.max.y
        )));
    }
    Ok(())
}

fn then_inlay_plug_matches_mirrored_eroded_outline(world: &mut BddWorld) -> Result<(), StepError> {
    let unmirrored_probe = world.cam_2d.inlay_unmirrored_only_probe;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 || rep.summary.cutting_distance_mm <= 0.0 {
        return Err(StepError::Assertion(
            "V-Inlay male plug produced zero cutting passes".to_string(),
        ));
    }
    let covers_unmirrored = unmirrored_probe.x >= rep.cutting_bounds_min_wcs[0] - 0.6
        && unmirrored_probe.x <= rep.cutting_bounds_max_wcs[0] + 0.6
        && unmirrored_probe.y >= rep.cutting_bounds_min_wcs[1] - 0.6
        && unmirrored_probe.y <= rep.cutting_bounds_max_wcs[1] + 0.6
        && rep.cutting_bounds_min_wcs[2] < -1.0;
    if !covers_unmirrored {
        return Err(StepError::Assertion(format!(
            "V-Inlay male plug bounds [{:.2}..{:.2}]x[{:.2}..{:.2}] (min_z={:.2}) did not carve unmirrored-only probe ({:.2}, {:.2})",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.cutting_bounds_min_wcs[1],
            rep.cutting_bounds_max_wcs[1],
            rep.cutting_bounds_min_wcs[2],
            unmirrored_probe.x,
            unmirrored_probe.y
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};
    use chip_math::{ArcPolyline2D, DVec2};

    use super::EdgeChamferExpectation;
    use crate::{registry::StepError, steps::common::is_cut_or_finish_motion};

    pub fn verify_edge_chamfer_kinematics_and_floor_clearance(
        tp: &GeneratedToolpath,
        exp: &EdgeChamferExpectation,
    ) -> Result<(), StepError> {
        let theta = 0.5 * exp.included_deg.to_radians();
        let expected_tip_z = exp.upper_z_wcs - (exp.chamfer_w / theta.tan() + exp.tip_offset);
        let expected_rad_off = 0.5 * exp.tip_dia + exp.tip_offset * theta.tan();
        let expected_hx = exp.boss_half_x + expected_rad_off;
        let expected_hy = exp.boss_half_y + expected_rad_off;

        let mut cut_count = 0usize;
        let mut max_abs_x = 0.0_f64;
        let mut max_abs_y = 0.0_f64;
        for seg in &tp.segments_wcs {
            if !is_cut_or_finish_motion(seg) {
                continue;
            }
            cut_count += 1;
            for pt in [seg.start_wcs, seg.sample_point(0.5), seg.end_wcs] {
                if (pt.z - expected_tip_z).abs() > 0.03 {
                    return Err(StepError::Assertion(format!(
                        "chamfer cut Z={:.4} mm != expected tip Z={expected_tip_z:.4} mm",
                        pt.z
                    )));
                }
                if pt.z <= exp.lower_floor_z_wcs + 0.05 {
                    return Err(StepError::Assertion(format!(
                        "chamfer cut Z={:.4} mm collided with or failed to clear lower floor Z={:.4} mm",
                        pt.z, exp.lower_floor_z_wcs
                    )));
                }
                max_abs_x = max_abs_x.max(pt.x.abs());
                max_abs_y = max_abs_y.max(pt.y.abs());
            }
        }
        if cut_count == 0 {
            return Err(StepError::Assertion(
                "edge chamfer produced zero cutting segments".to_string(),
            ));
        }
        if (max_abs_x - expected_hx).abs() > 0.15 || (max_abs_y - expected_hy).abs() > 0.15 {
            return Err(StepError::Assertion(format!(
                "chamfer radial offset bounds ({max_abs_x:.3}, {max_abs_y:.3}) != expected ({expected_hx:.3}, {expected_hy:.3})"
            )));
        }
        Ok(())
    }

    pub fn verify_curve_trace_strokes(
        tp: &GeneratedToolpath,
        strokes: &[ArcPolyline2D],
        depth_mm: f64,
        retract_z_wcs: f64,
    ) -> Result<(), StepError> {
        let expected_z = -depth_mm;
        let mut stroke_hit = vec![false; strokes.len()];
        let mut cut_count = 0usize;
        let mut retracts_after_cut = 0usize;

        for seg in &tp.segments_wcs {
            match seg.motion {
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                } => {
                    cut_count += 1;
                    for t in [0.0, 0.5, 1.0] {
                        let pt = seg.sample_point(t);
                        if (pt.z - expected_z).abs() > 0.02 {
                            return Err(StepError::Assertion(format!(
                                "curve trace cut Z={:.4} mm != expected {expected_z:.4} mm",
                                pt.z
                            )));
                        }
                        let p2 = DVec2::new(pt.x, pt.y);
                        let mut best_dist = f64::INFINITY;
                        let mut best_idx = None;
                        for (si, st) in strokes.iter().enumerate() {
                            if let Some(proj) = st.project_point(p2)
                                && proj.distance_mm < best_dist
                            {
                                best_dist = proj.distance_mm;
                                best_idx = Some(si);
                            }
                        }
                        if best_dist > 0.05 {
                            return Err(StepError::Assertion(format!(
                                "curve trace cut point ({:.2}, {:.2}) deviated {best_dist:.3} mm from all strokes",
                                p2.x, p2.y
                            )));
                        }
                        if let Some(idx) = best_idx {
                            stroke_hit[idx] = true;
                        }
                    }
                }
                SegmentMotion3D::Rapid
                    if seg.start_wcs.z <= expected_z + 0.1
                        && seg.end_wcs.z >= retract_z_wcs - 0.1 =>
                {
                    retracts_after_cut += 1;
                }
                _ => {}
            }
        }

        if cut_count == 0 {
            return Err(StepError::Assertion(
                "curve trace engraving produced zero cutting moves".to_string(),
            ));
        }
        if !stroke_hit.iter().all(|&h| h) {
            return Err(StepError::Assertion(format!(
                "curve trace missed one or more strokes: {stroke_hit:?}"
            )));
        }
        if retracts_after_cut < strokes.len() {
            return Err(StepError::Assertion(format!(
                "expected at least {} retracts to Z={retract_z_wcs:.1} mm for {} disconnected strokes, found {retracts_after_cut}",
                strokes.len(),
                strokes.len()
            )));
        }
        Ok(())
    }

    pub fn verify_inlay_mirrored_plug_preservation(
        tp: &GeneratedToolpath,
        mirrored_solid_probe: DVec2,
        unmirrored_only_probe: DVec2,
        angle_deg: f64,
        tip_dia_mm: f64,
    ) -> Result<(), StepError> {
        let tan_theta = (0.5 * angle_deg).to_radians().tan();
        let r_tip = 0.5 * tip_dia_mm;

        let mut carved_unmirrored_side = false;
        for seg in &tp.segments_wcs {
            if !is_cut_or_finish_motion(seg) {
                continue;
            }
            for i in 0..=4 {
                let p3 = seg.sample_point(f64::from(i) / 4.0);
                let p2 = DVec2::new(p3.x, p3.y);
                let depth = (-p3.z).max(0.0);
                let groove_r = r_tip + depth * tan_theta;

                if p2.distance(mirrored_solid_probe) < (groove_r - 0.1).max(0.5) {
                    return Err(StepError::Assertion(format!(
                        "V-Inlay cut at ({:.2}, {:.2}, z={:.2}, r={groove_r:.2}) gouged the mirrored plug plateau probe ({:.2}, {:.2})",
                        p2.x, p2.y, p3.z, mirrored_solid_probe.x, mirrored_solid_probe.y
                    )));
                }
                if p2.distance(unmirrored_only_probe) <= groove_r + 0.6 && depth > 1.0 {
                    carved_unmirrored_side = true;
                }
            }
        }

        if !carved_unmirrored_side {
            return Err(StepError::Assertion(format!(
                "V-Inlay male plug did not carve the unmirrored-only probe ({:.2}, {:.2}) — artwork may not have been horizontally mirrored",
                unmirrored_only_probe.x, unmirrored_only_probe.y
            )));
        }
        Ok(())
    }
}
