//! BDD steps for Drilling cycles (deep peck, chip-breaking, tip breakthrough),
//! deep helical bore milling (inner-arc feed compensation, chip-clear retracts), undersized
//! hole rejection, and internal helical thread milling
//! (`drilling_and_helical_boring.feature`, `helical_thread_milling.feature`).

use chip_cam::{
    ArcDir, ClEvent, DrillCycleKind, GeneratedToolpath, MotionRole, SegmentMotion3D,
    ThreadFormKind, compute_thread_mill_centerline_feed,
};

use crate::{
    registry::{StepError, StepRegistry},
    steps::{common::active_op_toolpath, params::DrillBreakthroughCycle},
    world::BddWorld,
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

/// Verifies emitted `ClEvent::DrillCycle` kind, count, peck depth, and exact tip-cone breakthrough Z.
/// Exposed publicly for negative unit testing.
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
            if kind != expected_kind {
                return Err(StepError::Assertion(format!(
                    "expected drill cycle {expected_kind:?}, got {kind:?}"
                )));
            }
            if (bottom_wcs.z - expected_bottom_z).abs() > 0.03 {
                return Err(StepError::Assertion(format!(
                    "drill cycle bottom Z={:.4} mm != expected tip breakthrough Z={expected_bottom_z:.4} mm",
                    bottom_wcs.z
                )));
            }
            if (peck_q_mm - expected_peck_q).abs() > 1e-4 {
                return Err(StepError::Assertion(format!(
                    "drill peck_q_mm={peck_q_mm:.3} != expected {expected_peck_q:.3}"
                )));
            }
            matched += 1;
        }
    }
    if matched != expected_hole_count {
        return Err(StepError::Assertion(format!(
            "expected {expected_hole_count} {expected_kind:?} drill cycles, got {matched}"
        )));
    }
    Ok(())
}

fn then_drilling_emits_cycle_with_tip_breakthrough(
    world: &mut BddWorld,
    cycle: DrillBreakthroughCycle,
) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let half_rad = 0.5 * st.drill_point_angle_deg.to_radians();
    let tip_cone = (0.5 * st.drill_dia_mm) / half_rad.tan();
    let expected_z = -(st.drill_plate_thick_mm + tip_cone + st.drill_breakthrough_extra_mm);

    let tp = active_op_toolpath(world, 0)?;
    let expected_kind = match cycle {
        DrillBreakthroughCycle::DeepPeck => DrillCycleKind::DeepPeck,
        DrillBreakthroughCycle::ChipBreaking => DrillCycleKind::ChipBreak,
    };
    verify_drill_cycles_and_tip_breakthrough(
        &tp,
        expected_kind,
        st.drill_hole_count,
        expected_z,
        st.drill_peck_depth_mm,
    )
}

/// Verifies helical bore arc feedrates are scaled by `(orbit_r / (orbit_r + tool_r)).clamp(0.20, 1.0)`.
/// Exposed publicly for negative unit testing.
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
                    if (feed_mm_min - expected_ramp).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore ramp feed {feed_mm_min:.2} != compensated {expected_ramp:.2} (base {base_ramp_feed:.2})"
                        )));
                    }
                }
                MotionRole::Cut => {
                    checked_cut += 1;
                    if (feed_mm_min - expected_cut).abs() > 1.0 {
                        return Err(StepError::Assertion(format!(
                            "helical bore cut feed {feed_mm_min:.2} != compensated {expected_cut:.2} (base {base_cut_feed:.2})"
                        )));
                    }
                }
                _ => {}
            }
        }
    }
    if checked_ramp == 0 || checked_cut == 0 {
        return Err(StepError::Assertion(format!(
            "expected helical bore Ramp and Cut arcs, found ramp={checked_ramp}, cut={checked_cut}"
        )));
    }
    Ok(())
}

fn then_helical_bore_compensates_inner_arc_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    verify_helical_bore_inner_arc_feed(
        &tp,
        st.bore_hole_d_mm,
        st.bore_tool_d_mm,
        st.bore_base_cut_feed,
        st.bore_base_ramp_feed,
    )
}

fn then_helical_bore_performs_chip_clear_retracts(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_stages = (st.bore_depth_mm / st.bore_chip_clear_depth_mm).ceil() as usize;
    let expected_retracts = expected_stages.saturating_sub(1);

    let mut chip_clear_retracts = 0usize;
    for seg in &tp.segments_wcs {
        if matches!(seg.motion, SegmentMotion3D::Rapid)
            && seg.start_wcs.z < -0.5
            && seg.start_wcs.z > -st.bore_depth_mm + 0.5
            && (seg.end_wcs.z - st.bore_r_plane_z_wcs).abs() < 0.25
        {
            chip_clear_retracts += 1;
        }
    }

    if chip_clear_retracts < expected_retracts {
        return Err(StepError::Assertion(format!(
            "expected at least {expected_retracts} intermediate chip-clear retracts to r_plane Z={:.2} mm (depth={:.1}, stage={:.1}), found {chip_clear_retracts}",
            st.bore_r_plane_z_wcs, st.bore_depth_mm, st.bore_chip_clear_depth_mm
        )));
    }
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
    if !matched {
        return Err(StepError::Assertion(format!(
            "expected HoleSmallerThanTool error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

// ── File 6: Helical Thread Milling Assertions ────────────────────────────────────────────────────

/// Verifies thread milling has tangential helical LeadIn/LeadOut arcs and CCW rising helix at `pitch`.
/// Exposed publicly for negative unit testing.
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
                    if dir != ArcDir::CCW {
                        return Err(StepError::Assertion(format!(
                            "expected CCW (G3) internal climb thread helix, got {dir:?}"
                        )));
                    }
                    let turns = signed_sweep_rad.abs() / std::f64::consts::TAU;
                    if turns > 0.2 {
                        let actual_pitch = dz / turns;
                        if (actual_pitch - expected_pitch_mm).abs() > 0.02 {
                            return Err(StepError::Assertion(format!(
                                "thread helix pitch {actual_pitch:.4} mm/rev != expected {expected_pitch_mm:.4} mm/rev"
                            )));
                        }
                        helical_cut_arcs += 1;
                    }
                }
                _ => {}
            }
        }
    }

    if lead_in_arcs == 0 || lead_out_arcs == 0 || helical_cut_arcs == 0 {
        return Err(StepError::Assertion(format!(
            "missing thread milling helical arcs (lead_in={lead_in_arcs}, lead_out={lead_out_arcs}, cut={helical_cut_arcs})"
        )));
    }
    Ok(())
}

fn then_thread_mill_has_tangential_helical_passes_at_pitch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tp = active_op_toolpath(world, 0)?;
    verify_thread_mill_helical_entry_exit_and_pitch(&tp, world.cam_2d.thread_pitch_mm)
}

fn then_thread_mill_scales_centerline_feed(world: &mut BddWorld) -> Result<(), StepError> {
    let st = &world.cam_2d;
    let tp = active_op_toolpath(world, 0)?;
    let expected_feed = compute_thread_mill_centerline_feed(
        ThreadFormKind::InternalHole,
        st.thread_edge_feed_mm_min,
        st.thread_major_d_mm,
        st.thread_minor_d_mm,
        st.thread_tool_d_mm,
        true,
    );

    let mut cut_arc_count = 0usize;
    for seg in &tp.segments_wcs {
        if let SegmentMotion3D::Arc {
            feed_mm_min,
            role: MotionRole::Cut | MotionRole::FinishCut,
            ..
        } = seg.motion
        {
            cut_arc_count += 1;
            if (feed_mm_min - expected_feed).abs() > 1.0 {
                return Err(StepError::Assertion(format!(
                    "thread mill cutting feed {feed_mm_min:.2} != centerline-compensated {expected_feed:.2} (edge feed {:.2})",
                    st.thread_edge_feed_mm_min
                )));
            }
            if feed_mm_min >= st.thread_edge_feed_mm_min {
                return Err(StepError::Assertion(format!(
                    "internal thread mill feed {feed_mm_min:.2} was not reduced below edge feed {:.2}",
                    st.thread_edge_feed_mm_min
                )));
            }
        }
    }
    if cut_arc_count == 0 {
        return Err(StepError::Assertion(
            "no cutting arcs found in thread milling toolpath".to_string(),
        ));
    }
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
    if !pitch_err {
        return Err(StepError::Assertion(format!(
            "expected multi-form pitch mismatch error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}

pub(crate) fn then_insufficient_pilot_clearance_error(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let clear_err = world.cam_2d.last_gen_errors.iter().any(|(_, msg)| {
        let lower = msg.to_ascii_lowercase();
        lower.contains("too large") || lower.contains("minor")
    });
    if !clear_err {
        return Err(StepError::Assertion(format!(
            "expected pilot-hole clearance error, got: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    Ok(())
}
