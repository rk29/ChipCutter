//! BDD steps for Drilling cycles (deep peck, chip-breaking, tip breakthrough),
//! deep helical bore milling (inner-arc feed compensation, chip-clear retracts), undersized
//! hole rejection, and internal helical thread milling
//! (`drilling_and_helical_boring.feature`, `helical_thread_milling.feature`).

use chip_cam::{DrillCycleKind, ThreadFormKind, compute_thread_mill_centerline_feed};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{
        measurement_toolpath_inspector::query_toolpath_inspection_ok,
        params::DrillBreakthroughCycle,
    },
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{
    verify_drill_cycles_and_tip_breakthrough, verify_helical_bore_inner_arc_feed,
    verify_thread_mill_helical_entry_exit_and_pitch,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 5: drilling_and_helical_boring.feature assertions
    reg.then_param(
        "the drilling operation emits {cycle:DrillBreakthroughCycle} cycles with tip breakthrough depth past the bottom of the plate",
        then_drilling_emits_cycle_with_tip_breakthrough,
    );
    reg.then(
        "the helical bore toolpath reduces centerline feedrates proportionally to the inner orbit radius",
        then_helical_bore_compensates_inner_arc_feed,
    );
    reg.then(
        "the toolpath performs intermediate chip-clear retracts to the retract plane between deep helical stages",
        then_helical_bore_performs_chip_clear_retracts,
    );

    // File 6: helical_thread_milling.feature assertions
    reg.then(
        "the thread milling toolpath enters and exits tangentially with helical arcs at the configured thread pitch",
        then_thread_mill_has_tangential_helical_passes_at_pitch,
    );
    reg.then(
        "the cutting pass feedrate is scaled by the centerline-to-major-diameter compensation ratio",
        then_thread_mill_scales_centerline_feed,
    );
}

// ── File 5: Drilling & Helical Bore Milling Assertions ───────────────────────────────────────────

fn then_drilling_emits_cycle_with_tip_breakthrough(
    world: &mut BddWorld,
    cycle: DrillBreakthroughCycle,
) -> Result<(), StepError> {
    let point_angle = world.cam_2d.drill_point_angle_deg;
    let drill_dia = world.cam_2d.drill_dia_mm;
    let plate_thick = world.cam_2d.drill_plate_thick_mm;
    let extra_bt = world.cam_2d.drill_breakthrough_extra_mm;
    let expected_holes = world.cam_2d.drill_hole_count;
    let setup_idx = world.active_setup_idx;

    let half_rad = 0.5 * point_angle.to_radians();
    let tip_cone = (0.5 * drill_dia) / half_rad.tan();
    let expected_bt = tip_cone + extra_bt;
    let expected_z = -(plate_thick + expected_bt);
    let expected_kind = match cycle {
        DrillBreakthroughCycle::DeepPeck => DrillCycleKind::DeepPeck,
        DrillBreakthroughCycle::ChipBreaking => DrillCycleKind::ChipBreak,
    };

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    ensure_step!(
        rep.drill_cycle_kinds.contains(&expected_kind),
        "expected drill cycle kind {expected_kind:?}, got {:?}",
        rep.drill_cycle_kinds
    );
    ensure_step!(
        rep.summary.drill_cycle_count == expected_holes,
        "expected {expected_holes} {expected_kind:?} drill cycles, got {}",
        rep.summary.drill_cycle_count
    );
    let min_z = rep.summary.bounds_min_wcs[2];
    ensure_approx_eq!(
        min_z,
        expected_z,
        0.05,
        "drill cycle bottom Z={min_z:.4} mm != expected tip breakthrough Z={expected_z:.4} mm"
    );
    if let Some(bt) = rep.max_drill_tip_breakthrough_mm
        && (bt - expected_bt).abs() > 0.08
    {
        return Err(StepError::Assertion(format!(
            "drill tip breakthrough {bt:.4} mm != expected {expected_bt:.4} mm"
        )));
    }
    world.record_observation(
        "drill.breakthrough",
        format!(
            "kind={expected_kind:?} count={} min_z={min_z:.3} bt={:?}",
            rep.summary.drill_cycle_count, rep.max_drill_tip_breakthrough_mm
        ),
    );
    Ok(())
}

fn then_helical_bore_compensates_inner_arc_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let hole_d = world.cam_2d.bore_hole_d_mm;
    let tool_d = world.cam_2d.bore_tool_d_mm;
    let base_cut = world.cam_2d.bore_base_cut_feed;
    let base_ramp = world.cam_2d.bore_base_ramp_feed;
    let setup_idx = world.active_setup_idx;

    let tool_r = 0.5 * tool_d;
    let orbit_r = 0.5 * (hole_d - tool_d);
    let expected_scale = (orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0);
    let expected_cut = base_cut * expected_scale;
    let expected_ramp = base_ramp * expected_scale;

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    ensure_step!(
        rep.summary.ramp_move_count != 0
            && rep.summary.cut_move_count != 0
            && rep.arc_xy_count != 0,
        "expected helical bore Ramp and Cut arcs, found ramp={}, cut={}, arc_xy={}",
        rep.summary.ramp_move_count,
        rep.summary.cut_move_count,
        rep.arc_xy_count
    );
    ensure_step!(
        (rep.feed_max_mm_min - expected_cut).abs() <= 1.0
            && (rep.feed_min_mm_min - expected_cut).abs() <= 1.0,
        "helical bore cut feed [{:.2}..{:.2}] != compensated {expected_cut:.2} (base {base_cut:.2})",
        rep.feed_min_mm_min,
        rep.feed_max_mm_min
    );
    let expected_min_all = expected_ramp.min(expected_cut);
    ensure_approx_eq!(
        rep.summary.min_feed_mm_min,
        expected_min_all,
        1.0,
        "helical bore min feed {:.2} != compensated {expected_min_all:.2} (base ramp {base_ramp:.2})",
        rep.summary.min_feed_mm_min
    );
    world.record_observation(
        "helical_bore.feeds",
        format!(
            "min_all={:.1} cut=[{:.1}..{:.1}] expected_cut={expected_cut:.1}",
            rep.summary.min_feed_mm_min, rep.feed_min_mm_min, rep.feed_max_mm_min
        ),
    );
    Ok(())
}

fn then_helical_bore_performs_chip_clear_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let depth_mm = world.cam_2d.bore_depth_mm;
    let stage_mm = world.cam_2d.bore_chip_clear_depth_mm;
    let r_plane_z = world.cam_2d.bore_r_plane_z_wcs;
    let setup_idx = world.active_setup_idx;
    let expected_stages = (depth_mm / stage_mm).ceil() as usize;
    let expected_retracts = expected_stages.saturating_sub(1);

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    let min_retract = rep.min_retract_z_wcs.unwrap_or(f64::NEG_INFINITY);
    ensure_step!(
        rep.summary.rapid_move_count >= expected_retracts
            && (min_retract - r_plane_z).abs() <= 0.25,
        "expected >= {expected_retracts} chip-clear retracts to r_plane Z={r_plane_z:.2} mm (depth={depth_mm:.1}, stage={stage_mm:.1}), got rapids={} min_retract_z={min_retract:.2}",
        rep.summary.rapid_move_count
    );
    world.record_observation(
        "helical_bore.chip_clear",
        format!(
            "rapids={} min_retract_z={min_retract:.2}",
            rep.summary.rapid_move_count
        ),
    );
    Ok(())
}

pub(crate) fn then_undersized_hole_fails_for_both_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    then_hole_smaller_than_cutter_error(world)
}

pub(crate) fn then_hole_smaller_than_cutter_error(world: &mut BddWorld) -> Result<(), StepError> {
    let matched = world
        .cam_2d
        .last_gen_errors
        .iter()
        .any(|(_, msg)| msg.to_ascii_lowercase().contains("smaller than"));
    ensure_step!(
        matched,
        "expected HoleSmallerThanTool error, got: {:?}",
        world.cam_2d.last_gen_errors
    );
    Ok(())
}

// ── File 6: Helical Thread Milling Assertions ────────────────────────────────────────────────────

fn then_thread_mill_has_tangential_helical_passes_at_pitch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let expected_pitch = world.cam_2d.thread_pitch_mm;
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    ensure_step!(
        rep.summary.lead_in_move_count != 0
            && rep.summary.lead_out_move_count != 0
            && cut_count != 0
            && rep.arc_xy_count != 0,
        "missing thread milling helical arcs (lead_in={}, lead_out={}, cut={cut_count}, arc_xy={})",
        rep.summary.lead_in_move_count,
        rep.summary.lead_out_move_count,
        rep.arc_xy_count
    );
    ensure_step!(
        rep.climb_cutting_share_pct >= 95.0,
        "expected CCW internal climb thread helix (>=95% climb), got {:.1}%",
        rep.climb_cutting_share_pct
    );
    if let Some(pitch) = rep.helical_pitch_mm
        && (pitch - expected_pitch).abs() > 0.02
    {
        return Err(StepError::Assertion(format!(
            "thread helix pitch {pitch:.4} mm/rev != expected {expected_pitch:.4} mm/rev"
        )));
    }
    let z_span = (rep.cutting_bounds_max_wcs[2] - rep.cutting_bounds_min_wcs[2]).abs();
    ensure_step!(
        z_span >= expected_pitch * 0.5,
        "thread helix Z span {z_span:.3} mm is shorter than expected helical pitch {expected_pitch:.3} mm"
    );
    world.record_observation(
        "thread_mill.helix",
        format!(
            "arc_xy={} climb={:.1}% z_span={z_span:.3}",
            rep.arc_xy_count, rep.climb_cutting_share_pct
        ),
    );
    Ok(())
}

fn then_thread_mill_scales_centerline_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let edge_feed = world.cam_2d.thread_edge_feed_mm_min;
    let major_d = world.cam_2d.thread_major_d_mm;
    let minor_d = world.cam_2d.thread_minor_d_mm;
    let tool_d = world.cam_2d.thread_tool_d_mm;
    let setup_idx = world.active_setup_idx;

    let expected_feed = compute_thread_mill_centerline_feed(
        ThreadFormKind::InternalHole,
        edge_feed,
        major_d,
        minor_d,
        tool_d,
        true,
    );
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    ensure_step!(
        rep.arc_xy_count != 0
            && rep.summary.cut_move_count + rep.summary.finish_cut_move_count != 0,
        "no cutting arcs found in thread milling toolpath"
    );
    ensure_step!(
        (rep.feed_min_mm_min - expected_feed).abs() <= 1.0
            && (rep.feed_max_mm_min - expected_feed).abs() <= 1.0,
        "thread mill cutting feed [{:.2}..{:.2}] != centerline-compensated {expected_feed:.2} (edge feed {edge_feed:.2})",
        rep.feed_min_mm_min,
        rep.feed_max_mm_min
    );
    ensure_step!(
        rep.feed_max_mm_min < edge_feed,
        "internal thread mill feed {:.2} was not reduced below edge feed {edge_feed:.2}",
        rep.feed_max_mm_min
    );
    Ok(())
}

pub(crate) fn then_invalid_thread_mill_ops_fail(world: &mut BddWorld) -> Result<(), StepError> {
    then_thread_pitch_mismatch_error(world)
        .or_else(|_| then_insufficient_pilot_clearance_error(world))
}

pub(crate) fn then_thread_pitch_mismatch_error(world: &mut BddWorld) -> Result<(), StepError> {
    let pitch_err = world
        .cam_2d
        .last_gen_errors
        .iter()
        .any(|(_, msg)| msg.to_ascii_lowercase().contains("pitch"));
    ensure_step!(
        pitch_err,
        "expected multi-form pitch mismatch error, got: {:?}",
        world.cam_2d.last_gen_errors
    );
    Ok(())
}

pub(crate) fn then_insufficient_pilot_clearance_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let clear_err = world.cam_2d.last_gen_errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("too large") || lower.contains("minor")
    });
    ensure_step!(
        clear_err,
        "expected pilot-hole clearance error, got: {:?}",
        world.cam_2d.last_gen_errors
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use chip_cam::{
        ArcDir, ClEvent, DrillCycleKind, GeneratedToolpath, MotionRole, SegmentMotion3D,
    };

    use crate::registry::StepError;

    pub fn verify_drill_cycles_and_tip_breakthrough(
        tp: &GeneratedToolpath,
        expected_kind: DrillCycleKind,
        expected_hole_count: usize,
        expected_bottom_z: f64,
        expected_peck_q: f64,
    ) -> Result<(), StepError> {
        let mut matched = 0usize;
        for ev in &tp.events {
            if let ClEvent::DrillCycle {
                kind,
                bottom_wcs,
                peck_q_mm,
                ..
            } = *ev
            {
                ensure_step!(
                    kind == expected_kind,
                    "expected drill cycle {expected_kind:?}, got {kind:?}"
                );
                ensure_approx_eq!(
                    bottom_wcs.z,
                    expected_bottom_z,
                    0.03,
                    "drill cycle bottom Z={:.4} mm != expected tip breakthrough Z={expected_bottom_z:.4} mm",
                    bottom_wcs.z
                );
                ensure_approx_eq!(
                    peck_q_mm,
                    expected_peck_q,
                    1e-4,
                    "drill peck_q_mm={peck_q_mm:.3} != expected {expected_peck_q:.3}"
                );
                matched += 1;
            }
        }
        ensure_step!(
            matched == expected_hole_count,
            "expected {expected_hole_count} {expected_kind:?} drill cycles, got {matched}"
        );
        Ok(())
    }

    pub fn verify_helical_bore_inner_arc_feed(
        tp: &GeneratedToolpath,
        hole_d: f64,
        tool_d: f64,
        base_cut_feed: f64,
        base_ramp_feed: f64,
    ) -> Result<(), StepError> {
        let tool_r = 0.5 * tool_d;
        let orbit_r = 0.5 * (hole_d - tool_d);
        let expected_scale = (orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0);
        let expected_cut = base_cut_feed * expected_scale;
        let expected_ramp = base_ramp_feed * expected_scale;

        let mut checked_ramp = 0usize;
        let mut checked_cut = 0usize;
        for seg in &tp.segments_wcs {
            if let SegmentMotion3D::Arc {
                feed_mm_min, role, ..
            } = seg.motion
            {
                match role {
                    MotionRole::Ramp => {
                        checked_ramp += 1;
                        ensure_approx_eq!(
                            feed_mm_min,
                            expected_ramp,
                            1.0,
                            "helical bore ramp feed {feed_mm_min:.2} != compensated {expected_ramp:.2} (base {base_ramp_feed:.2})"
                        );
                    }
                    MotionRole::Cut => {
                        checked_cut += 1;
                        ensure_approx_eq!(
                            feed_mm_min,
                            expected_cut,
                            1.0,
                            "helical bore cut feed {feed_mm_min:.2} != compensated {expected_cut:.2} (base {base_cut_feed:.2})"
                        );
                    }
                    _ => {}
                }
            }
        }
        ensure_step!(
            checked_ramp != 0 && checked_cut != 0,
            "expected helical bore Ramp and Cut arcs, found ramp={checked_ramp}, cut={checked_cut}"
        );
        Ok(())
    }

    pub fn verify_thread_mill_helical_entry_exit_and_pitch(
        tp: &GeneratedToolpath,
        expected_pitch_mm: f64,
    ) -> Result<(), StepError> {
        let mut lead_in_arcs = 0usize;
        let mut lead_out_arcs = 0usize;
        let mut helical_cut_arcs = 0usize;

        for seg in &tp.segments_wcs {
            if let SegmentMotion3D::Arc {
                dir,
                signed_sweep_rad,
                role,
                ..
            } = seg.motion
            {
                let dz = seg.end_wcs.z - seg.start_wcs.z;
                match role {
                    MotionRole::LeadIn if dz > 1e-4 => lead_in_arcs += 1,
                    MotionRole::LeadOut if dz > 1e-4 => lead_out_arcs += 1,
                    MotionRole::Cut | MotionRole::FinishCut => {
                        ensure_step!(
                            dir == ArcDir::CCW,
                            "expected CCW (G3) internal climb thread helix, got {dir:?}"
                        );
                        let turns = signed_sweep_rad.abs() / std::f64::consts::TAU;
                        if turns > 0.2 {
                            let actual_pitch = dz / turns;
                            ensure_approx_eq!(
                                actual_pitch,
                                expected_pitch_mm,
                                0.02,
                                "thread helix pitch {actual_pitch:.4} mm/rev != expected {expected_pitch_mm:.4} mm/rev"
                            );
                            helical_cut_arcs += 1;
                        }
                    }
                    _ => {}
                }
            }
        }

        ensure_step!(
            lead_in_arcs != 0 && lead_out_arcs != 0 && helical_cut_arcs != 0,
            "missing thread milling helical arcs (lead_in={lead_in_arcs}, lead_out={lead_out_arcs}, cut={helical_cut_arcs})"
        );
        Ok(())
    }
}
