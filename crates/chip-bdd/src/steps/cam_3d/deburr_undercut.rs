//! BDD steps for 3D edge deburring wall clearance, open-air T-slot/dovetail undercut
//! entry/exit, and invalid undercut/deburr validation (`undercuts_and_3d_deburr.feature`).

use chip_cam::DetectedEntryMode;
use chip_project::{DiagnosticSeverity, ProjectValidationReport};

use crate::{
    registry::{StepError, StepRegistry},
    steps::p54_toolpath_inspector::query_toolpath_inspection_ok,
    world::BddWorld,
};

#[cfg(test)]
pub use self::tests::{verify_deburr3d_wall_clearance, verify_undercut_open_air_entry_exit};

pub(super) fn register(reg: &mut StepRegistry) {
    // File 2: undercuts_and_3d_deburr.feature assertions
    reg.then(
        "the 3D deburring cutting pass trims back short of the adjacent wall by at least the generated wall clearance without gouging nearby faces",
        then_deburr3d_trims_clear_of_adjacent_wall,
    );
    reg.then(
        "the undercut toolpath performs all vertical plunges and retracts in open air outside the overhanging roof",
        then_undercut_plunges_and_retracts_in_open_air,
    );
}

// ── 3D Edge Deburring Wall-Clearance Trimming Assertions ─────────────────────────────────────────

fn then_deburr3d_trims_clear_of_adjacent_wall(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .deburr_wall
        .as_ref()
        .ok_or_else(|| StepError::MissingState("deburr_wall".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, true)?;

    let cut_count = rep.summary.cut_move_count + rep.summary.finish_cut_move_count;
    if cut_count == 0 {
        return Err(StepError::Assertion(
            "3D deburr emitted zero cutting segments along the open shelf edge".to_string(),
        ));
    }
    let tool_r = 0.5 * st.cutter_diameter_mm;
    let min_safe_x = st.wall_x_wcs + tool_r + st.wall_clearance_mm - 0.15;
    if rep.cutting_bounds_min_wcs[0] < min_safe_x {
        return Err(StepError::Assertion(format!(
            "3D deburr cutting pass min X ({:.3} mm) intruded toward adjacent wall X={:.3} mm (min safe X={min_safe_x:.3} mm, cutter R={tool_r:.3} mm, wall clearance={:.3} mm)",
            rep.cutting_bounds_min_wcs[0], st.wall_x_wcs, st.wall_clearance_mm
        )));
    }
    Ok(())
}

// ── Undercut T-Slot & Dovetail Open-Air Entry/Exit Assertions ────────────────────────────────────

fn then_undercut_plunges_and_retracts_in_open_air(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .undercut_open_air
        .as_ref()
        .ok_or_else(|| StepError::MissingState("undercut_open_air".to_string()))?
        .clone();
    let setup_idx = world.active_setup_idx;
    let op_kind = world
        .project
        .as_ref()
        .and_then(|p| p.setups.get(setup_idx))
        .and_then(|s| s.operations.first())
        .map(|o| o.kind)
        .ok_or_else(|| StepError::MissingState("undercut operation".to_string()))?;
    let (label, tool_r) = match op_kind {
        chip_cam::OperationKind::SlotUndercut => ("T-Slot undercut", st.tslot_tool_r_mm),
        chip_cam::OperationKind::Dovetail => ("Dovetail undercut", st.dovetail_tool_r_mm),
        other => {
            return Err(StepError::Assertion(format!(
                "expected SlotUndercut or Dovetail op, got {other:?}"
            )));
        }
    };

    let rep = query_toolpath_inspection_ok(world, setup_idx, 0, false)?;
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0
        || rep.cutting_bounds_min_wcs[2] >= st.stock_top_z_wcs - 0.5
    {
        return Err(StepError::Assertion(format!(
            "{label} emitted zero horizontal undercut passes beneath stock top {:.2} mm (min_z={:.2})",
            st.stock_top_z_wcs, rep.cutting_bounds_min_wcs[2]
        )));
    }
    let min_open_air_x = st.stock_half_x_mm + tool_r - 0.05;
    let max_abs_x = rep.summary.bounds_min_wcs[0]
        .abs()
        .max(rep.summary.bounds_max_wcs[0].abs());
    if !rep
        .detected_entry_modes
        .contains(&DetectedEntryMode::OpenAir)
        || max_abs_x < min_open_air_x
    {
        return Err(StepError::Assertion(format!(
            "{label} did not perform open-air entry/exit outside |X| >= {min_open_air_x:.2} mm (max_abs_x={max_abs_x:.2}, modes={:?})",
            rep.detected_entry_modes
        )));
    }
    Ok(())
}

// ── Invalid Undercut / Underside Deburr Validation Error Assertions ──────────────────────────────

/// Verifies `report` rejects a non-lollipop cutter for underside 3D edge deburring.
pub fn verify_incompatible_underside_deburr_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();
    let has_lollipop_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("lollipop") && low.contains("underside")
    });
    if !has_lollipop_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting non-lollipop cutter for underside deburr; errors: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies `report` rejects a mismatched dovetail cutter angle.
pub fn verify_dovetail_angle_mismatch_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();
    let has_angle_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("dovetail") && low.contains("angle") && low.contains("mismatch")
    });
    if !has_angle_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting mismatched dovetail cutter angle; errors: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies `report` rejects insufficient T-slot neck clearance.
pub fn verify_insufficient_neck_clearance_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let errors: Vec<&str> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == DiagnosticSeverity::Error)
        .map(|d| d.message.as_str())
        .collect();
    let has_neck_err = errors.iter().any(|m| {
        let low = m.to_ascii_lowercase();
        low.contains("neck") && (low.contains("throat") || low.contains("collides"))
    });
    if !has_neck_err {
        return Err(StepError::Assertion(format!(
            "missing Error rejecting insufficient T-slot neck clearance; errors: {errors:?}"
        )));
    }
    Ok(())
}

/// Verifies `report` contains clear `Error` diagnostics for the incompatible underside deburr tool,
/// mismatched dovetail angle, and insufficient T-slot neck clearance.
#[cfg(test)]
pub fn verify_invalid_undercut_and_deburr_errors(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    verify_incompatible_underside_deburr_error(report)?;
    verify_dovetail_angle_mismatch_error(report)?;
    verify_insufficient_neck_clearance_error(report)
}

pub(crate) fn then_validation_rejects_invalid_undercut_and_deburr_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_incompatible_underside_deburr_error(report)
        .or_else(|_| verify_dovetail_angle_mismatch_error(report))
        .or_else(|_| verify_insufficient_neck_clearance_error(report))
}

pub(crate) fn then_validation_rejects_incompatible_underside_deburr(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_incompatible_underside_deburr_error(report)
}

pub(crate) fn then_validation_rejects_dovetail_angle_mismatch(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_dovetail_angle_mismatch_error(report)
}

pub(crate) fn then_validation_rejects_insufficient_neck_clearance(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_insufficient_neck_clearance_error(report)
}

#[cfg(test)]
mod tests {
    use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D};

    use super::super::state::DeburrWallClearanceState;
    use crate::{registry::StepError, steps::common::is_cut_or_finish_motion};

    pub fn verify_deburr3d_wall_clearance(
        tp: &GeneratedToolpath,
        st: &DeburrWallClearanceState,
        tol_mm: f64,
    ) -> Result<(), StepError> {
        let tool_r = 0.5 * st.cutter_diameter_mm;
        let min_safe_dist = tool_r + st.wall_clearance_mm - tol_mm;
        let mut cut_count = 0usize;

        for seg in &tp.segments_wcs {
            if !is_cut_or_finish_motion(seg) {
                continue;
            }
            cut_count += 1;
            for k in 0..=4 {
                let pt = seg.sample_point(k as f64 / 4.0);
                if pt.z < st.wall_top_z_wcs - 0.05 {
                    let dx = (pt.x - st.wall_x_wcs).max(0.0);
                    let dy = (0.0 - pt.y).max(0.0);
                    let wall_dist = dx.hypot(dy);
                    if wall_dist < min_safe_dist {
                        return Err(StepError::Assertion(format!(
                            "3D deburr cutting pass intruded toward adjacent wall at ({:.3}, {:.3}): wall distance={wall_dist:.3} mm < min safe {min_safe_dist:.3} mm",
                            pt.x, pt.y
                        )));
                    }
                }
            }
        }

        if cut_count == 0 {
            return Err(StepError::Assertion(
                "3D deburr emitted zero cutting segments along the open shelf edge".to_string(),
            ));
        }
        Ok(())
    }

    pub fn verify_undercut_open_air_entry_exit(
        tp: &GeneratedToolpath,
        stock_half_x_mm: f64,
        stock_top_z_wcs: f64,
        tool_r_mm: f64,
        label: &str,
    ) -> Result<(), StepError> {
        let min_open_air_x = stock_half_x_mm + tool_r_mm - 0.05;
        let mut interior_horizontal_cuts = 0usize;

        for seg in &tp.segments_wcs {
            let dz = (seg.end_wcs.z - seg.start_wcs.z).abs();
            if dz > 1e-4 {
                if (seg.start_wcs.z < stock_top_z_wcs - 1e-3
                    || seg.end_wcs.z < stock_top_z_wcs - 1e-3)
                    && (seg.start_wcs.x.abs() < min_open_air_x
                        || seg.end_wcs.x.abs() < min_open_air_x)
                {
                    return Err(StepError::Assertion(format!(
                        "{label} vertical move {:?} -> {:?} plunged/retracted through overhanging roof inside |X| < {min_open_air_x:.2} mm",
                        seg.start_wcs, seg.end_wcs
                    )));
                }
            } else if matches!(
                seg.motion,
                SegmentMotion3D::Linear {
                    role: MotionRole::Cut | MotionRole::FinishCut,
                    ..
                }
            ) && seg.start_wcs.z < stock_top_z_wcs - 0.5
            {
                let mid = seg.sample_point(0.5);
                if mid.x.abs() < stock_half_x_mm {
                    interior_horizontal_cuts += 1;
                }
            }
        }

        if interior_horizontal_cuts == 0 {
            return Err(StepError::Assertion(format!(
                "{label} emitted zero horizontal undercut passes beneath stock top"
            )));
        }
        Ok(())
    }
}
