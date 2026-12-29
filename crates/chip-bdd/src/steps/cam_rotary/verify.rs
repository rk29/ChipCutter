//! Public assertion verification helpers and negative self-tests for 4th-axis rotary
//! toolpaths and surface-accuracy behavioral checks.

#[cfg(test)]
use chip_cam::{ClEvent, GeneratedToolpath};
use chip_cam::{RotaryAxisKind, ToolpathInspectionReport};
use chip_math::DVec3;
use chip_stock::StockErrorReport;

use crate::registry::StepError;

use super::state::RotaryZoneQualityMetrics;

/// Verifies every segment in `rep` stays strictly locked on the cross-axis centerline using
/// canonical [`ToolpathInspectionReport`] bounds.
pub fn verify_rotary_centerline_lock_report(
    rep: &ToolpathInspectionReport,
    axis: RotaryAxisKind,
    center_wcs: DVec3,
    tol_mm: f64,
) -> Result<(), StepError> {
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "rotary toolpath contains zero segments".to_string(),
        ));
    }
    let bmin = rep.summary.bounds_min_wcs;
    let bmax = rep.summary.bounds_max_wcs;
    let (d0, d1) = match axis {
        RotaryAxisKind::XAxis => (
            (bmin[1] - center_wcs.y).abs(),
            (bmax[1] - center_wcs.y).abs(),
        ),
        RotaryAxisKind::YAxis => (
            (bmin[0] - center_wcs.x).abs(),
            (bmax[0] - center_wcs.x).abs(),
        ),
        RotaryAxisKind::ZAxis => {
            let mut max_r = 0.0_f64;
            for x in [bmin[0], bmax[0]] {
                for y in [bmin[1], bmax[1]] {
                    max_r = max_r.max((x - center_wcs.x).hypot(y - center_wcs.y));
                }
            }
            (max_r, max_r)
        }
    };
    if d0 > tol_mm || d1 > tol_mm {
        return Err(StepError::Assertion(format!(
            "toolpath violated {axis:?} centerline lock: offsets ({d0:.6}, {d1:.6}) > {tol_mm}"
        )));
    }
    Ok(())
}

/// Verifies an indexed 3+1 toolpath report stays at `expected_angle_deg` across all segments and
/// retracts/rapids to at least `safe_z_wcs`.
pub fn verify_indexed_rotary_angle_report(
    rep: &ToolpathInspectionReport,
    expected_angle_deg: f64,
) -> Result<(), StepError> {
    if rep.summary.segment_count == 0 {
        return Err(StepError::Assertion(
            "indexed toolpath has zero segments".to_string(),
        ));
    }
    let a_min = rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "indexed toolpath missing rotary angle min for {expected_angle_deg:.2}°"
        ))
    })?;
    let a_max = rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion(format!(
            "indexed toolpath missing rotary angle max for {expected_angle_deg:.2}°"
        ))
    })?;
    if (a_min - expected_angle_deg).abs() > 1e-6 || (a_max - expected_angle_deg).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "indexed rotary angle span [{a_min:.3}°, {a_max:.3}°] diverged from {expected_angle_deg:.3}°"
        )));
    }
    Ok(())
}

pub fn verify_indexed_rotary_retract_report(
    rep: &ToolpathInspectionReport,
    safe_z_wcs: f64,
) -> Result<(), StepError> {
    let rapid_max_z = rep.rapid_bounds_max_wcs[2];
    if rapid_max_z < safe_z_wcs - 1e-3 {
        return Err(StepError::Assertion(format!(
            "indexed toolpath rapid/retract max Z ({rapid_max_z:.3}) fell below rotary clearance Z {safe_z_wcs:.3}"
        )));
    }
    if let Some(retract_z) = rep.min_retract_z_wcs
        && retract_z < safe_z_wcs - 1e-3
    {
        return Err(StepError::Assertion(format!(
            "indexed toolpath min retract Z ({retract_z:.3}) fell below rotary clearance Z {safe_z_wcs:.3}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_indexed_rotary_retract_and_angle_report(
    rep: &ToolpathInspectionReport,
    expected_angle_deg: f64,
    safe_z_wcs: f64,
) -> Result<(), StepError> {
    verify_indexed_rotary_angle_report(rep, expected_angle_deg)?;
    verify_indexed_rotary_retract_report(rep, safe_z_wcs)
}

/// Verifies every segment in `tp` stays strictly locked on the cross-axis centerline.
#[cfg(test)]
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
#[cfg(test)]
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

// ── Negative assertion unit tests (step-library self-testing) ──────────────────────────────────────────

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

    #[test]
    fn negative_report_centerline_and_indexed_verifiers_reject_defects() {
        let mut b = ToolpathBuilder::new("op_bad_rot_rep");
        b.rotary_rapid_to(DVec3::new(0.0, 0.0, 25.0), 0.0);
        b.rotary_linear_to(
            DVec3::new(10.0, 1.25, 18.0),
            90.0,
            600.0,
            18.0,
            MotionRole::Cut,
        );
        let tp = b.finish();
        let op = chip_cam::Operation::new("op_bad", "Bad", chip_cam::OperationKind::Rotary2Linear);
        let rep = chip_cam::inspect_toolpath(&chip_cam::ToolpathInspectContext {
            op: &op,
            toolpath: &tp,
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: chip_math::DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(
            verify_rotary_centerline_lock_report(&rep, RotaryAxisKind::XAxis, DVec3::ZERO, 1e-6)
                .is_err()
        );
        assert!(verify_indexed_rotary_retract_and_angle_report(&rep, 90.0, 30.0).is_err());
    }
}
