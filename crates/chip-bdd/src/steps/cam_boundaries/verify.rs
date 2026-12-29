//! Public assertion verifiers and negative self-tests (reusable step library) for boundary, overhang,
//! and undercut/thread-verification BDD steps.

use chip_cam::ToolpathInspectionReport;
#[cfg(test)]
use chip_sim::SetupSimulationResult;
use chip_sim::{SimIssueKind, SimSeverity};

use crate::{
    registry::StepError,
    steps::simulation::{verify_diagnostics_contain, verify_diagnostics_lack_kinds},
};

#[cfg(test)]
pub use self::tests::verify_toolpath_has_warning_containing;

/// Verifies `rep` has `> 10` segments and cutting bounds fit within `±max_r_mm` in X and Y.
pub fn verify_report_within_radius(
    rep: &ToolpathInspectionReport,
    max_r_mm: f64,
    label: &str,
) -> Result<(), StepError> {
    if rep.summary.segment_count <= 10 {
        return Err(StepError::Assertion(format!(
            "{label}: expected > 10 toolpath segments, got {}",
            rep.summary.segment_count
        )));
    }
    let max_x = rep.cutting_bounds_min_wcs[0]
        .abs()
        .max(rep.cutting_bounds_max_wcs[0].abs());
    let max_y = rep.cutting_bounds_min_wcs[1]
        .abs()
        .max(rep.cutting_bounds_max_wcs[1].abs());
    if max_x > max_r_mm || max_y > max_r_mm {
        return Err(StepError::Assertion(format!(
            "{label}: cutting bounds ±({max_x:.2}, {max_y:.2}) escaped circular bound max_r={max_r_mm:.2} mm"
        )));
    }
    Ok(())
}

/// Verifies `rep.summary.warnings` contains at least one message matching every required substring.
pub fn verify_report_has_warning_containing(
    rep: &ToolpathInspectionReport,
    needles: &[&str],
    label: &str,
) -> Result<(), StepError> {
    let matched = rep
        .summary
        .warnings
        .iter()
        .any(|w| needles.iter().all(|n| w.contains(n)));
    if !matched {
        return Err(StepError::Assertion(format!(
            "{label}: expected warning containing {needles:?}, got {:?}",
            rep.summary.warnings
        )));
    }
    Ok(())
}

/// Verifies all cutting segments in `rep` have X coordinates within `[min_x_mm, max_x_mm]`.
pub fn verify_report_cut_x_span_within(
    rep: &ToolpathInspectionReport,
    min_x_mm: f64,
    max_x_mm: f64,
    label: &str,
) -> Result<(f64, f64), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(format!(
            "{label}: expected cutting moves, got 0"
        )));
    }
    let obs_min = rep.cutting_bounds_min_wcs[0];
    let obs_max = rep.cutting_bounds_max_wcs[0];
    if obs_min < min_x_mm || obs_max > max_x_mm {
        return Err(StepError::Assertion(format!(
            "{label}: cut X span [{obs_min:.3}, {obs_max:.3}] escaped allowed [{min_x_mm:.3}, {max_x_mm:.3}]"
        )));
    }
    Ok((obs_min, obs_max))
}

/// Verifies lollipop undercut cutting bounds preserve neck clearance `y >= lip_y + r_neck + neck_clr`
/// and vertical entry/exit reaches open air `y >= lip_y + r_sphere + neck_clr`.
pub fn verify_report_lollipop_neck_clipping(
    rep: &ToolpathInspectionReport,
    lip_y_mm: f64,
    r_neck_mm: f64,
    neck_clr_mm: f64,
) -> Result<(), StepError> {
    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count < 5 {
        return Err(StepError::Assertion(format!(
            "expected >= 5 undercut cutting moves, got {cut_count}"
        )));
    }
    let min_allowed_cut_y = lip_y_mm + r_neck_mm + neck_clr_mm - 0.02;
    if rep.cutting_bounds_min_wcs[1] < min_allowed_cut_y {
        return Err(StepError::Assertion(format!(
            "neck-clearance clipping violated: lip at Y={lip_y_mm:.2} requires cut Y >= {min_allowed_cut_y:.3}, got min_y={:.3}",
            rep.cutting_bounds_min_wcs[1]
        )));
    }
    if let Some(neck_clr) = rep.min_relieved_neck_clearance_mm
        && neck_clr <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "expected positive relieved neck clearance, got {neck_clr:.3} mm"
        )));
    }
    Ok(())
}

pub fn verify_report_lollipop_open_air_entry(
    rep: &ToolpathInspectionReport,
    lip_y_mm: f64,
    r_sphere_mm: f64,
    neck_clr_mm: f64,
) -> Result<(), StepError> {
    let min_allowed_vert_y = lip_y_mm + r_sphere_mm + neck_clr_mm - 0.02;
    if rep.summary.bounds_max_wcs[1] < min_allowed_vert_y {
        return Err(StepError::Assertion(format!(
            "vertical plunge/retract must reach open air past overhang lip (Y >= {min_allowed_vert_y:.3}), got max_y={:.3}",
            rep.summary.bounds_max_wcs[1]
        )));
    }
    Ok(())
}

/// Verifies `diagnostics` contains zero entries of any kind in `forbidden_kinds`.
pub fn verify_diagnostics_have_none_of_kinds(
    diagnostics: &[chip_sim::SimDiagnostic],
    forbidden_kinds: &[SimIssueKind],
    label: &str,
) -> Result<(), StepError> {
    verify_diagnostics_lack_kinds(diagnostics, forbidden_kinds, label)
}

/// Verifies `sim` contains zero diagnostics of any kind in `forbidden_kinds`.
#[cfg(test)]
pub fn verify_sim_has_none_of_kinds(
    sim: &SetupSimulationResult,
    forbidden_kinds: &[SimIssueKind],
    label: &str,
) -> Result<(), StepError> {
    verify_diagnostics_have_none_of_kinds(&sim.diagnostics, forbidden_kinds, label)
}

/// Verifies `diagnostics` reports a diagnostic of `kind` (and optional `severity` and `op_id`).
pub fn verify_diagnostics_report_issue(
    diagnostics: &[chip_sim::SimDiagnostic],
    kind: SimIssueKind,
    severity: Option<SimSeverity>,
    op_id: Option<&str>,
    label: &str,
) -> Result<(), StepError> {
    verify_diagnostics_contain(diagnostics, kind, severity, op_id, false, label)
}

/// Verifies `sim` reports a diagnostic of `kind` (and optional `severity` and `op_id`).
#[cfg(test)]
pub fn verify_sim_reports_issue(
    sim: &SetupSimulationResult,
    kind: SimIssueKind,
    severity: Option<SimSeverity>,
    op_id: Option<&str>,
    label: &str,
) -> Result<(), StepError> {
    verify_diagnostics_report_issue(&sim.diagnostics, kind, severity, op_id, label)
}

// ── Negative Assertion Unit Tests (Zero .unwrap() / .expect()) ───────────────────────────

#[cfg(test)]
mod tests {
    use chip_cad::CadDocument;
    use chip_cam::{
        GeneratedToolpath, MotionRole, ResolvedSetup, ResolvedStockGeometry, SegmentMotion3D,
        ToolpathBuilder,
    };
    use chip_math::{Aabb3, DVec3, RigidFrame3};
    use chip_sim::{
        SetupSimulationInput, SimDiagnostic, SimIssueKind, SimSeverity, run_setup_simulation,
    };

    use super::*;
    use crate::steps::common::is_cut_or_finish_motion;

    pub fn verify_toolpath_within_radius(
        tp: &GeneratedToolpath,
        max_r_mm: f64,
        label: &str,
    ) -> Result<(), StepError> {
        if tp.segments_wcs.len() <= 10 {
            return Err(StepError::Assertion(format!(
                "{label}: expected > 10 toolpath segments, got {}",
                tp.segments_wcs.len()
            )));
        }
        for seg in &tp.segments_wcs {
            if !matches!(seg.motion, SegmentMotion3D::Rapid) {
                let r_s = seg.start_wcs.x.hypot(seg.start_wcs.y);
                let r_e = seg.end_wcs.x.hypot(seg.end_wcs.y);
                if r_s > max_r_mm || r_e > max_r_mm {
                    return Err(StepError::Assertion(format!(
                        "{label}: cutting move escaped circular bound max_r={max_r_mm:.2} mm (r_s={r_s:.2}, r_e={r_e:.2})"
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn verify_toolpath_has_warning_containing(
        tp: &GeneratedToolpath,
        needles: &[&str],
        label: &str,
    ) -> Result<(), StepError> {
        let matched = tp
            .warnings
            .iter()
            .any(|w| needles.iter().all(|n| w.contains(n)));
        if !matched {
            return Err(StepError::Assertion(format!(
                "{label}: expected warning containing {needles:?}, got {:?}",
                tp.warnings
            )));
        }
        Ok(())
    }

    pub fn verify_cut_x_span_within(
        tp: &GeneratedToolpath,
        min_x_mm: f64,
        max_x_mm: f64,
        label: &str,
    ) -> Result<(f64, f64), StepError> {
        let (mut obs_min, mut obs_max) = (f64::INFINITY, f64::NEG_INFINITY);
        let mut count = 0usize;
        for seg in &tp.segments_wcs {
            if is_cut_or_finish_motion(seg) {
                count += 1;
                obs_min = obs_min.min(seg.start_wcs.x).min(seg.end_wcs.x);
                obs_max = obs_max.max(seg.start_wcs.x).max(seg.end_wcs.x);
            }
        }
        if count == 0 {
            return Err(StepError::Assertion(format!(
                "{label}: expected cutting moves, got 0"
            )));
        }
        if obs_min < min_x_mm || obs_max > max_x_mm {
            return Err(StepError::Assertion(format!(
                "{label}: cut X span [{obs_min:.3}, {obs_max:.3}] escaped allowed [{min_x_mm:.3}, {max_x_mm:.3}]"
            )));
        }
        Ok((obs_min, obs_max))
    }

    pub fn verify_lollipop_neck_clipping_and_open_air(
        tp: &GeneratedToolpath,
        lip_y_mm: f64,
        r_sphere_mm: f64,
        r_neck_mm: f64,
        neck_clr_mm: f64,
    ) -> Result<(), StepError> {
        let min_allowed_cut_y = lip_y_mm + r_neck_mm + neck_clr_mm - 0.02;
        let min_allowed_vert_y = lip_y_mm + r_sphere_mm + neck_clr_mm - 0.02;
        let mut cut_count = 0usize;
        for seg in &tp.segments_wcs {
            if is_cut_or_finish_motion(seg) {
                cut_count += 1;
                if seg.start_wcs.y < min_allowed_cut_y || seg.end_wcs.y < min_allowed_cut_y {
                    return Err(StepError::Assertion(format!(
                        "neck-clearance clipping violated: lip at Y={lip_y_mm:.2} requires cut Y >= {min_allowed_cut_y:.3}, got ({:.3} -> {:.3})",
                        seg.start_wcs.y, seg.end_wcs.y
                    )));
                }
            }
            if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-4
                && seg.start_wcs.y < min_allowed_vert_y
            {
                return Err(StepError::Assertion(format!(
                    "vertical plunge/retract must occur in open air past overhang lip (Y >= {min_allowed_vert_y:.3}), got Y={:.3}",
                    seg.start_wcs.y
                )));
            }
        }
        if cut_count < 5 {
            return Err(StepError::Assertion(format!(
                "expected >= 5 undercut cutting moves, got {cut_count}"
            )));
        }
        Ok(())
    }

    #[test]
    fn negative_circular_radius_verifier_rejects_corner_air_cut() {
        let mut b = ToolpathBuilder::new("corner_escape");
        b.rapid_to(DVec3::new(0.0, 0.0, 10.0));
        for i in 0..12 {
            let x = f64::from(i);
            b.linear_to(DVec3::new(x, 0.0, -2.0), 600.0, MotionRole::Cut);
        }
        b.linear_to(DVec3::new(18.0, 18.0, -2.0), 600.0, MotionRole::Cut);
        let tp = b.finish();

        let err = verify_toolpath_within_radius(&tp, 17.0, "test_circle");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected corner air-cut to fail radius assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_warning_verifier_rejects_missing_expected_warning() {
        let mut b = ToolpathBuilder::new("no_warn");
        b.warnings.push("unrelated info notice".to_string());
        let tp = b.finish();

        let err = verify_toolpath_has_warning_containing(&tp, &["Reach-limit", "shank"], "test");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected missing warning to fail assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_cut_x_span_verifier_rejects_overtravel() {
        let mut b = ToolpathBuilder::new("overtravel");
        b.linear_to(DVec3::new(-5.0, 10.0, -2.0), 600.0, MotionRole::Cut);
        b.linear_to(DVec3::new(55.0, 10.0, -2.0), 600.0, MotionRole::Cut);
        let tp = b.finish();

        let err = verify_cut_x_span_within(&tp, 0.0, 50.0, "clip_bounds");
        assert!(
            matches!(err, Err(StepError::Assertion(_))),
            "expected overtravel outside [0..50] to fail assertion, got {err:?}"
        );
    }

    #[test]
    fn negative_lollipop_neck_clipping_verifier_rejects_neck_intrusion_and_roof_plunge() {
        let mut b_neck = ToolpathBuilder::new("neck_rub");
        for i in 0..6 {
            b_neck.linear_to(
                DVec3::new(f64::from(i) * 5.0, 21.0, 14.0),
                400.0,
                MotionRole::FinishCut,
            );
        }
        let tp_neck = b_neck.finish();
        let err_neck = verify_lollipop_neck_clipping_and_open_air(&tp_neck, 20.0, 3.0, 1.5, 0.25);
        assert!(
            matches!(err_neck, Err(StepError::Assertion(_))),
            "expected neck intrusion to fail assertion, got {err_neck:?}"
        );

        let mut b_plunge = ToolpathBuilder::new("roof_plunge");
        b_plunge.rapid_to(DVec3::new(0.0, 22.0, 25.0));
        b_plunge.linear_to(DVec3::new(0.0, 22.0, 14.0), 200.0, MotionRole::Plunge);
        for i in 0..6 {
            b_plunge.linear_to(
                DVec3::new(f64::from(i) * 5.0, 22.0, 14.0),
                400.0,
                MotionRole::FinishCut,
            );
        }
        let tp_plunge = b_plunge.finish();
        let err_plunge =
            verify_lollipop_neck_clipping_and_open_air(&tp_plunge, 20.0, 3.0, 1.5, 0.25);
        assert!(
            matches!(err_plunge, Err(StepError::Assertion(_))),
            "expected vertical plunge inside overhang shadow to fail assertion, got {err_plunge:?}"
        );
    }

    #[test]
    fn negative_sim_diagnostic_verifiers_catch_unexpected_and_missing_issues() {
        let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(20.0, 20.0, 0.0));
        let resolved = ResolvedSetup {
            frame: RigidFrame3::IDENTITY,
            model_pose: RigidFrame3::IDENTITY,
            model_aabb_wcs: aabb,
            stock: ResolvedStockGeometry::axis_aligned_box(aabb),
            rotary: None,
            clearance_z_wcs: 10.0,
            retract_z_wcs: 5.0,
            fixture_plate_wcs_shift_xy_mm: chip_math::DVec2::ZERO,
            probed_pin_datum: None,
        };
        let doc = CadDocument::empty();
        let mut sim = match run_setup_simulation(&SetupSimulationInput::new(&doc, &resolved, &[])) {
            Ok(s) => s,
            Err(e) => panic!("empty baseline simulation failed: {e}"),
        };

        let missing_err = verify_sim_reports_issue(
            &sim,
            SimIssueKind::UnsafeVerticalPlunge,
            Some(SimSeverity::CriticalError),
            Some("op_no_pilot"),
            "missing_plunge",
        );
        assert!(
            matches!(missing_err, Err(StepError::Assertion(_))),
            "expected missing diagnostic to fail, got {missing_err:?}"
        );

        sim.diagnostics.push(SimDiagnostic {
            severity: SimSeverity::CriticalError,
            kind: SimIssueKind::HolderCollision,
            op_idx: 0,
            op_id: "op_bad".to_string(),
            op_name: "Bad Op".to_string(),
            tool_number: 1,
            global_seg_idx: 0,
            timeline_time_sec: 0.1,
            location_wcs: DVec3::ZERO,
            max_excess_mm: 1.5,
            message: "injected holder crash".to_string(),
            fixture_id: None,
            fixture_name: None,
            part_name: None,
            source_line: None,
            source_gcode: None,
        });
        let forbidden_err =
            verify_sim_has_none_of_kinds(&sim, &[SimIssueKind::HolderCollision], "holder_guard");
        assert!(
            matches!(forbidden_err, Err(StepError::Assertion(_))),
            "expected injected HolderCollision to fail guard, got {forbidden_err:?}"
        );
    }
}
