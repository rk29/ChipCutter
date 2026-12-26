//! Public assertion verification helpers and negative self-tests for fixture and
//! keep-out avoidance behavioral checks.

use chip_cam::ToolpathInspectionReport;
#[cfg(test)]
use chip_cam::{GeneratedToolpath, SegmentMotion3D};

use crate::registry::StepError;

#[cfg(test)]
use super::fixtures::count_cutting_samples_within_rect_clearance;

#[cfg(test)]
pub use self::tests::{verify_drill_skips_blocked_hole, verify_unblocked_cuts_remain};

/// Verifies via [`ToolpathInspectionReport`] that keep-out clearance is non-negative (tool never
/// intrudes inside the configured avoid region).
pub fn verify_keepout_clearance_report(
    label: &str,
    rep: &ToolpathInspectionReport,
) -> Result<(), StepError> {
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected non-empty toolpath for keep-out clearance check"
        )));
    }
    if let Some(clr) = rep.min_keepout_clearance_xy_mm
        && clr < 0.0
    {
        return Err(StepError::Assertion(format!(
            "{label}: negative keep-out clearance {clr:.3} mm"
        )));
    }
    Ok(())
}

/// Verifies a drilling operation skipped exactly 1 hole inside the keep-out region with a warning.
pub fn verify_drill_skips_blocked_hole_report(
    rep: &ToolpathInspectionReport,
    total_holes: usize,
) -> Result<(), StepError> {
    let expected = total_holes.saturating_sub(1);
    if rep.summary.pass_count != expected {
        return Err(StepError::Assertion(format!(
            "expected {expected} of {total_holes} holes drilled, got {}",
            rep.summary.pass_count
        )));
    }
    if !rep
        .summary
        .warnings
        .iter()
        .any(|w| w.contains("Skipped 1 hole(s) inside Avoid / Keep-Out region"))
    {
        return Err(StepError::Assertion(format!(
            "expected structured hole skip warning, got {:?}",
            rep.summary.warnings
        )));
    }
    Ok(())
}

/// Verifies an operation with a partial keep-out still cuts its unblocked area.
pub fn verify_unblocked_cuts_remain_report(
    label: &str,
    rep: &ToolpathInspectionReport,
    min_passes: usize,
) -> Result<(), StepError> {
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: produced 0 toolpath segments on unblocked side"
        )));
    }
    if min_passes > 0 && rep.summary.pass_count < min_passes {
        return Err(StepError::Assertion(format!(
            "{label}: expected at least {min_passes} unblocked pass(es), got {}",
            rep.summary.pass_count
        )));
    }
    Ok(())
}

/// Verifies no cutting segments enter the inflated keep-out rectangle `[rx0, ry0, rx1, ry1]`.
/// Retained strictly for legacy negative unit tests.
#[cfg(test)]
pub fn verify_no_cuts_inside_keepout_rect(
    label: &str,
    tp: &GeneratedToolpath,
    rect: [f64; 4],
    min_clearance_mm: f64,
) -> Result<(), StepError> {
    let hits = count_cutting_samples_within_rect_clearance(tp, rect, min_clearance_mm);
    if hits > 0 {
        return Err(StepError::Assertion(format!(
            "{label}: found {hits} cutting segment(s) inside keep-out rect {rect:?} (clearance {min_clearance_mm:.3} mm)"
        )));
    }
    Ok(())
}

/// Verifies a rotary toolpath stays outside the axial band `(-excluded_half_x, +excluded_half_x)`,
/// cuts both sides, and only crosses the band via rapid moves at `Z >= safe_retract_z_min`.
/// Retained strictly for legacy negative unit tests.
#[cfg(test)]
pub fn verify_rotary_axial_keepout_band(
    label: &str,
    tp: &GeneratedToolpath,
    excluded_half_x_mm: f64,
    safe_retract_z_min_mm: f64,
) -> Result<(), StepError> {
    let tol_x = excluded_half_x_mm - 0.05;
    let cross_x = excluded_half_x_mm - 0.5;
    let mut cut_left = false;
    let mut cut_right = false;
    let mut crossed_at_safe_z = false;

    for seg in &tp.segments_wcs {
        let x0 = seg.start_wcs.x;
        let x1 = seg.end_wcs.x;
        if matches!(seg.motion, SegmentMotion3D::Rapid) {
            if (x0 < -cross_x && x1 > cross_x) || (x0 > cross_x && x1 < -cross_x) {
                if seg.start_wcs.z < safe_retract_z_min_mm || seg.end_wcs.z < safe_retract_z_min_mm
                {
                    return Err(StepError::Assertion(format!(
                        "{label}: rapid across excluded band dropped below safe radial retract Z >= {safe_retract_z_min_mm:.2} (got {:.2} -> {:.2})",
                        seg.start_wcs.z, seg.end_wcs.z
                    )));
                }
                crossed_at_safe_z = true;
            }
        } else {
            let x_lo = x0.min(x1);
            let x_hi = x0.max(x1);
            if !(x_hi <= -tol_x || x_lo >= tol_x) {
                return Err(StepError::Assertion(format!(
                    "{label}: cutting segment [{x0:.2}..{x1:.2}] intruded into excluded axial band (-{excluded_half_x_mm:.2}, +{excluded_half_x_mm:.2})"
                )));
            }
            if x_hi <= -tol_x {
                cut_left = true;
            }
            if x_lo >= tol_x {
                cut_right = true;
            }
        }
    }
    if !(cut_left && cut_right) {
        return Err(StepError::Assertion(format!(
            "{label}: expected cuts on both sides of keep-out band (left={cut_left}, right={cut_right})"
        )));
    }
    if !crossed_at_safe_z {
        return Err(StepError::Assertion(format!(
            "{label}: expected safe radial rapid retract across excluded band"
        )));
    }
    Ok(())
}

// ── Negative assertion unit tests (step-library self-testing) ──────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, ToolpathBuilder};
    use chip_math::DVec3;

    use super::*;

    pub fn verify_drill_skips_blocked_hole(
        tp: &GeneratedToolpath,
        total_holes: usize,
    ) -> Result<(), StepError> {
        let expected = total_holes.saturating_sub(1);
        if tp.stats.pass_count != expected {
            return Err(StepError::Assertion(format!(
                "expected {expected} of {total_holes} holes drilled, got {}",
                tp.stats.pass_count
            )));
        }
        if !tp
            .warnings
            .iter()
            .any(|w| w.contains("Skipped 1 hole(s) inside Avoid / Keep-Out region"))
        {
            return Err(StepError::Assertion(format!(
                "expected structured hole skip warning, got {:?}",
                tp.warnings
            )));
        }
        Ok(())
    }

    pub fn verify_unblocked_cuts_remain(
        label: &str,
        tp: &GeneratedToolpath,
        min_passes: usize,
    ) -> Result<(), StepError> {
        if tp.segments_wcs.is_empty() {
            return Err(StepError::Assertion(format!(
                "{label}: produced 0 toolpath segments on unblocked side"
            )));
        }
        if min_passes > 0 && tp.stats.pass_count < min_passes {
            return Err(StepError::Assertion(format!(
                "{label}: expected at least {min_passes} unblocked pass(es), got {}",
                tp.stats.pass_count
            )));
        }
        Ok(())
    }

    #[test]
    fn negative_keepout_rect_rejects_intruding_cutting_segment() {
        let mut b = ToolpathBuilder::new("op_intrude");
        b.rapid_to(DVec3::new(-10.0, 0.0, 5.0));
        b.linear_to(DVec3::new(-10.0, 0.0, -2.0), 300.0, MotionRole::Plunge);
        b.linear_to(DVec3::new(10.0, 0.0, -2.0), 800.0, MotionRole::Cut);
        let tp = b.finish();
        let err = verify_no_cuts_inside_keepout_rect("TestOp", &tp, [-2.0, -2.0, 2.0, 2.0], 1.0);
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_rotary_axial_keepout_rejects_low_rapid_and_intrusion() {
        let mut b = ToolpathBuilder::new("op_low_rapid");
        b.rotary_linear_to(
            DVec3::new(-15.0, 0.0, 15.0),
            0.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        b.rotary_linear_to(
            DVec3::new(-10.0, 0.0, 15.0),
            30.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        b.rotary_rapid_to(DVec3::new(10.0, 0.0, 18.0), 30.0);
        b.rotary_linear_to(
            DVec3::new(15.0, 0.0, 15.0),
            60.0,
            600.0,
            15.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        assert!(matches!(
            verify_rotary_axial_keepout_band("TestRotary", &tp, 8.0, 25.0),
            Err(StepError::Assertion(_))
        ));
    }
}
