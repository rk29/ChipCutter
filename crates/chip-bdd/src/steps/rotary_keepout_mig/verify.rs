//! Public assertion verification helpers and Rule 4 negative self-tests for rotary,
//! keep-out, and surface-accuracy behavioral checks.

use chip_cam::{ClEvent, GeneratedToolpath, RotaryAxisKind, SegmentMotion3D};
use chip_math::DVec3;
use chip_stock::StockErrorReport;

use crate::registry::StepError;

use super::{
    fixtures::count_cutting_samples_within_rect_clearance, state::RotaryZoneQualityMetrics,
};

/// Verifies every segment in `tp` stays strictly locked on the cross-axis centerline.
pub fn verify_rotary_centerline_lock(
    tp: &GeneratedToolpath,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
    tol_mm: f64,
) -> Result<(), StepError> {
    if tp.segments_wcs.is_empty() {
        return Err(StepError::Assertion(
            "rotary toolpath contains zero segments".to_string(),
        ));
    }
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        let (d0, d1) = match axis {
            RotaryAxisKind::XAxis => (
                (seg.start_wcs.y - center_wcs.y).abs(),
                (seg.end_wcs.y - center_wcs.y).abs(),
            ),
            RotaryAxisKind::YAxis => (
                (seg.start_wcs.x - center_wcs.x).abs(),
                (seg.end_wcs.x - center_wcs.x).abs(),
            ),
            RotaryAxisKind::ZAxis => (
                (seg.start_wcs.x - center_wcs.x).hypot(seg.start_wcs.y - center_wcs.y),
                (seg.end_wcs.x - center_wcs.x).hypot(seg.end_wcs.y - center_wcs.y),
            ),
        };
        if d0 > tol_mm || d1 > tol_mm {
            return Err(StepError::Assertion(format!(
                "segment {idx} violated {axis:?} centerline lock: offsets ({d0:.6}, {d1:.6}) > {tol_mm}"
            )));
        }
    }
    Ok(())
}

/// Verifies an indexed 3+1 toolpath emits its index event, enters/exits at clearance Z,
/// and maintains a constant rotary angle on all segments.
pub fn verify_indexed_rotary_retract_and_angle(
    tp: &GeneratedToolpath,
    expected_angle_deg: f64,
    safe_z_wcs: f64,
) -> Result<(), StepError> {
    if !tp.events.iter().any(|e| {
        matches!(
            e,
            ClEvent::RotaryIndex { angle_deg, .. } if (angle_deg - expected_angle_deg).abs() < 1e-6
        )
    }) {
        return Err(StepError::Assertion(format!(
            "indexed toolpath missing RotaryIndex event for {expected_angle_deg:.2}°"
        )));
    }
    let first = tp
        .segments_wcs
        .first()
        .ok_or_else(|| StepError::Assertion("indexed toolpath has zero segments".to_string()))?;
    let last = tp
        .segments_wcs
        .last()
        .ok_or_else(|| StepError::Assertion("indexed toolpath has zero segments".to_string()))?;
    if first.start_wcs.z < safe_z_wcs - 1e-3 || last.end_wcs.z < safe_z_wcs - 1e-3 {
        return Err(StepError::Assertion(format!(
            "indexed toolpath entry/exit Z ({:.3}, {:.3}) fell below rotary clearance Z {safe_z_wcs:.3}",
            first.start_wcs.z, last.end_wcs.z
        )));
    }
    for (idx, seg) in tp.segments_wcs.iter().enumerate() {
        if (seg.start_rotary_deg - expected_angle_deg).abs() > 1e-6
            || (seg.end_rotary_deg - expected_angle_deg).abs() > 1e-6
        {
            return Err(StepError::Assertion(format!(
                "indexed segment {idx} rotary angle ({:.3}->{:.3}) diverged from {expected_angle_deg:.3}°",
                seg.start_rotary_deg, seg.end_rotary_deg
            )));
        }
    }
    Ok(())
}

/// Verifies no cutting segments enter the inflated keep-out rectangle `[rx0, ry0, rx1, ry1]`.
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

/// Verifies machined-zone rotary surface accuracy metrics against tolerances.
pub fn verify_rotary_zone_quality_metrics(
    label: &str,
    m: &RotaryZoneQualityMetrics,
    max_rms_mm: f64,
    max_abs_bias_mm: f64,
    max_gouge_mm: f64,
    min_in_tol_pct: f64,
) -> Result<(), StepError> {
    if m.critical_count != 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected 0 critical simulation errors, got {} ({})",
            m.critical_count, m.critical_summary
        )));
    }
    if m.sample_count < 10_000 {
        return Err(StepError::Assertion(format!(
            "{label}: insufficient machined-zone samples ({})",
            m.sample_count
        )));
    }
    if m.rms_mm > max_rms_mm {
        return Err(StepError::Assertion(format!(
            "{label}: RMS {:.4} mm exceeded {max_rms_mm:.4} mm",
            m.rms_mm
        )));
    }
    if m.signed_bias_mm.abs() >= max_abs_bias_mm {
        return Err(StepError::Assertion(format!(
            "{label}: |bias| {:.4} mm >= {max_abs_bias_mm:.4} mm",
            m.signed_bias_mm.abs()
        )));
    }
    if m.max_gouge_mm > max_gouge_mm {
        return Err(StepError::Assertion(format!(
            "{label}: max_gouge {:.4} mm exceeded {max_gouge_mm:.4} mm",
            m.max_gouge_mm
        )));
    }
    if m.in_tol_pct < min_in_tol_pct {
        return Err(StepError::Assertion(format!(
            "{label}: in-tolerance coverage {:.1}% fell below {min_in_tol_pct:.1}%",
            m.in_tol_pct
        )));
    }
    Ok(())
}

/// Verifies monotonic in-tolerance surface coverage when tolerance is loosened.
pub fn verify_monotonic_tolerance_coverage(
    tight: &StockErrorReport,
    loose: &StockErrorReport,
) -> Result<(), StepError> {
    if loose.in_tolerance_surface_pct + 1e-6 < tight.in_tolerance_surface_pct {
        return Err(StepError::Assertion(format!(
            "loose tolerance coverage ({:.2}%) dropped below tight tolerance coverage ({:.2}%)",
            loose.in_tolerance_surface_pct, tight.in_tolerance_surface_pct
        )));
    }
    Ok(())
}

// ── Negative assertion unit tests (Rule 4 self-testing) ──────────────────────────────────────────

#[cfg(test)]
mod tests {
    use chip_cam::{MotionRole, ToolpathBuilder};

    use super::*;

    #[test]
    fn negative_centerline_lock_rejects_off_centerline_move() {
        let mut b = ToolpathBuilder::new("op_bad_rot");
        b.rotary_rapid_to(DVec3::new(0.0, 0.0, 25.0), 0.0);
        b.rotary_linear_to(
            DVec3::new(10.0, 1.25, 18.0),
            90.0,
            600.0,
            18.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        let err = verify_rotary_centerline_lock(&tp, RotaryAxisKind::XAxis, DVec3::ZERO, 1e-6);
        assert!(matches!(err, Err(StepError::Assertion(_))));
    }

    #[test]
    fn negative_indexed_retract_rejects_low_entry_or_missing_index_event() {
        let mut b = ToolpathBuilder::new("op_bad_idx");
        b.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 90.0);
        b.rotary_linear_to(
            DVec3::new(10.0, 0.0, 16.0),
            90.0,
            500.0,
            16.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        // Missing RotaryIndex event -> must fail
        assert!(matches!(
            verify_indexed_rotary_retract_and_angle(&tp, 90.0, 30.0),
            Err(StepError::Assertion(_))
        ));

        // With RotaryIndex event but Z below safe clearance -> must fail
        let mut b2 = ToolpathBuilder::new("op_low_z");
        b2.events.push(ClEvent::RotaryIndex {
            angle_deg: 90.0,
            rapid: true,
            feed_deg_min: None,
        });
        b2.rotary_rapid_to(DVec3::new(0.0, 0.0, 22.0), 90.0);
        b2.rotary_rapid_to(DVec3::new(0.0, 0.0, 32.0), 90.0);
        let tp2 = b2.finish();
        assert!(matches!(
            verify_indexed_rotary_retract_and_angle(&tp2, 90.0, 30.0),
            Err(StepError::Assertion(_))
        ));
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
        // Low rapid across band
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

    #[test]
    fn negative_rotary_quality_and_monotonic_coverage_reject_regressions() {
        let bad_gouge = RotaryZoneQualityMetrics {
            critical_count: 0,
            critical_summary: String::new(),
            sample_count: 15_000,
            rms_mm: 0.03,
            signed_bias_mm: 0.005,
            max_gouge_mm: 0.04, // exceeds 0.015
            in_tol_pct: 95.0,
        };
        assert!(matches!(
            verify_rotary_zone_quality_metrics("BadGouge", &bad_gouge, 0.08, 0.03, 0.015, 85.0),
            Err(StepError::Assertion(_))
        ));

        let mk_rep = |in_tol_pct: f64| StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 1000.0,
            excess_volume_mm3: 10.0,
            gouge_volume_mm3: 0.0,
            total_error_volume_mm3: 10.0,
            error_volume_pct_of_target: 1.0,
            material_removal_efficiency_pct: 99.0,
            sample_count: 1000,
            rms_error_mm: 0.02,
            excess_rms_mm: 0.02,
            gouge_rms_mm: 0.0,
            mean_abs_error_mm: 0.01,
            mean_signed_error_mm: 0.01,
            p95_abs_error_mm: 0.03,
            p99_abs_error_mm: 0.04,
            max_excess_mm: 0.05,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.0,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: in_tol_pct,
            per_operation: Vec::new(),
            holding_stub_volume_mm3: None,
            part_excess_volume_mm3: None,
        };
        let tight = mk_rep(80.0);
        let loose = mk_rep(70.0); // non-monotonic regression!
        assert!(matches!(
            verify_monotonic_tolerance_coverage(&tight, &loose),
            Err(StepError::Assertion(_))
        ));
    }
}
