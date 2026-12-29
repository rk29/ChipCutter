//! BDD assertions for 4th-axis rotary surfacing bounds & chuck keep-out, indexed multi-angle
//! stock carryover, and rotary validation (`rotary_4axis_machining.feature`).

#[cfg(test)]
use chip_cam::{
    ClEvent, GeneratedToolpath, MotionRole, SegmentMotion3D,
    validate_toolpath_rotary_chuck_clearance,
};
use chip_cam::{RestMachiningMode, ToolpathInspectionReport};
use chip_project::{DiagnosticSeverity, ProjectValidationReport, ToolpathCache};

#[cfg(test)]
use crate::steps::common::cutting_path_length_mm;
use crate::{
    driver::measurement_queries_types::DriverQueryEnv,
    registry::{StepError, StepRegistry},
    steps::common::generate_for_project,
    world::BddWorld,
};

use super::state::RotaryBoundsState;

pub(super) fn register(reg: &mut StepRegistry) {
    reg.then(
        "every rotary cutting move stays within the configured axial and angular bounds",
        then_rotary_cuts_stay_within_axial_and_angular_bounds,
    );
    reg.then(
        "every rotary move stays outside the rotary chuck keep-out clearance",
        then_rotary_moves_stay_outside_chuck_clearance,
    );
    reg.then(
        "the subsequent indexed rotary roughing pass carries remaining stock from the preceding angle and cuts less material than without stock carryover",
        then_indexed_rotary_carries_stock_and_cuts_less,
    );
    reg.then(
        "project validation reports a wrapped-chuck-intrusion CAM warning",
        then_validation_warns_wrapped_chuck_intrusion,
    );
}

// ── 4th-Axis Rotary Bounds & Chuck Keep-Out ──────────────────────────────────────────────────────

/// Verifies rotary axial cutting bounds and angular span via [`ToolpathInspectionReport`].
pub fn verify_rotary_axial_and_angular_bounds_report(
    rep: &ToolpathInspectionReport,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    if rep.summary.cut_move_count + rep.summary.finish_cut_move_count == 0 {
        return Err(StepError::Assertion(
            "4th-axis rotary operation emitted zero rotary cutting moves".to_string(),
        ));
    }
    let effective_u_min = st.explicit_u_start_mm.max(st.chuck_guard_u_mm);
    let effective_u_max = st.explicit_u_end_mm;
    let u_tol = 0.25;
    let ang_tol = 0.5;
    let cut_u_min = rep.cutting_bounds_min_wcs[0];
    let cut_u_max = rep.cutting_bounds_max_wcs[0];
    if cut_u_min < effective_u_min - u_tol || cut_u_max > effective_u_max + u_tol {
        return Err(StepError::Assertion(format!(
            "rotary cutting axial U [{cut_u_min:.3}, {cut_u_max:.3}] mm violates clamped axial bounds [{effective_u_min:.3}, {effective_u_max:.3}] mm (chuck guard={:.3} mm)",
            st.chuck_guard_u_mm
        )));
    }
    let a_min = rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion("rotary surfacing report missing rotary_angle_min_deg".to_string())
    })?;
    let a_max = rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion("rotary surfacing report missing rotary_angle_max_deg".to_string())
    })?;
    if a_min < st.start_angle_deg - ang_tol || a_max > st.end_angle_deg + ang_tol {
        return Err(StepError::Assertion(format!(
            "rotary angle span [{a_min:.2}°, {a_max:.2}°] violates configured angular span [{:.2}°, {:.2}°]",
            st.start_angle_deg, st.end_angle_deg
        )));
    }
    Ok(())
}

/// Verifies every rotary cutting move stays clear of the chuck keep-out zone via
/// [`ToolpathInspectionReport`].
pub fn verify_rotary_chuck_clearance_report(
    rep: &ToolpathInspectionReport,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    let min_chuck = rep.min_chuck_clearance_mm.ok_or_else(|| {
        StepError::Assertion("rotary surfacing report missing min_chuck_clearance_mm".to_string())
    })?;
    if min_chuck < -0.05 {
        return Err(StepError::Assertion(format!(
            "rotary chuck clearance {min_chuck:.3} mm intruded into chuck keep-out zone (guard={:.3} mm)",
            st.chuck_guard_u_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
fn verify_rotary_axial_and_angular_bounds(
    tp: &GeneratedToolpath,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    let effective_u_min = st.explicit_u_start_mm.max(st.chuck_guard_u_mm);
    let effective_u_max = st.explicit_u_end_mm;
    let u_tol = 0.25;
    let ang_tol = 0.5;
    let mut rotary_cut_count = 0usize;

    for seg in &tp.segments_wcs {
        if matches!(
            seg.motion,
            SegmentMotion3D::Linear {
                role: MotionRole::Cut | MotionRole::FinishCut,
                ..
            }
        ) {
            rotary_cut_count += 1;
            for pt in [seg.start_wcs, seg.end_wcs] {
                let u = pt.x; // XAxis rotary
                if u < effective_u_min - u_tol || u > effective_u_max + u_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move axial U={u:.3} mm violates clamped axial bounds [{effective_u_min:.3}, {effective_u_max:.3}] mm (chuck guard={:.3} mm)",
                        st.chuck_guard_u_mm
                    )));
                }
            }
            for ang in [seg.start_rotary_deg, seg.end_rotary_deg] {
                if ang < st.start_angle_deg - ang_tol || ang > st.end_angle_deg + ang_tol {
                    return Err(StepError::Assertion(format!(
                        "rotary cutting move angle {ang:.2}° violates configured angular span [{:.2}°, {:.2}°]",
                        st.start_angle_deg, st.end_angle_deg
                    )));
                }
            }
        }
    }

    if rotary_cut_count == 0 {
        return Err(StepError::Assertion(
            "4th-axis rotary operation emitted zero rotary cutting moves".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
fn verify_rotary_chuck_clearance(
    tp: &GeneratedToolpath,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    validate_toolpath_rotary_chuck_clearance(
        tp,
        &st.resolved_rotary,
        st.tool_d_mm,
        None,
        "4th-Axis Rotary Surfacing",
    )
    .map_err(|e| StepError::Assertion(format!("rotary chuck clearance failed: {e}")))
}

/// Verifies every rotary cutting segment stays within `[effective_u_start, u_end]`, within
/// `[start_angle_deg, end_angle_deg]`, and strictly clears the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_rotary_bounds_and_chuck_clearance(
    tp: &GeneratedToolpath,
    st: &RotaryBoundsState,
) -> Result<(), StepError> {
    verify_rotary_chuck_clearance(tp, st)?;
    verify_rotary_axial_and_angular_bounds(tp, st)
}

fn then_rotary_cuts_stay_within_axial_and_angular_bounds(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_bounds
        .clone()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, false))?
        .map_err(|e| StepError::Assertion(format!("rotary surfacing inspect failed: {e}")))?;
    world.record_observation(
        "rotary_surfacing.u_and_angle",
        format!(
            "U=[{:.3}, {:.3}] mm, A=[{:?}, {:?}] deg",
            rep.cutting_bounds_min_wcs[0],
            rep.cutting_bounds_max_wcs[0],
            rep.rotary_angle_min_deg,
            rep.rotary_angle_max_deg
        ),
    );
    verify_rotary_axial_and_angular_bounds_report(&rep, &st)
}

fn then_rotary_moves_stay_outside_chuck_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_bounds
        .clone()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let setup_idx = world.active_setup_idx;
    let rep = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 0, true))?
        .map_err(|e| StepError::Assertion(format!("rotary chuck clearance inspect failed: {e}")))?;
    world.record_observation(
        "rotary_surfacing.min_chuck_clearance_mm",
        format!("{:?}", rep.min_chuck_clearance_mm),
    );
    verify_rotary_chuck_clearance_report(&rep, &st)
}

// ── Indexed Multi-Angle Rotary Stock Carryover ───────────────────────────────────────────────────

/// Verifies indexed rotary carryover reduction via canonical toolpath inspection/summary metrics.
pub fn verify_indexed_rotary_carryover_reduction_metrics(
    first_len_mm: f64,
    second_with_carryover_len_mm: f64,
    second_without_carryover_len_mm: f64,
    second_rep: &ToolpathInspectionReport,
    angle_first_deg: f64,
    angle_second_deg: f64,
) -> Result<(), StepError> {
    if first_len_mm <= 1.0 {
        return Err(StepError::Assertion(format!(
            "first indexed rotary operation at {angle_first_deg:.1}° emitted negligible cutting length ({first_len_mm:.2} mm)"
        )));
    }
    let a_min = second_rep.rotary_angle_min_deg.ok_or_else(|| {
        StepError::Assertion("second indexed rotary op missing rotary_angle_min_deg".to_string())
    })?;
    let a_max = second_rep.rotary_angle_max_deg.ok_or_else(|| {
        StepError::Assertion("second indexed rotary op missing rotary_angle_max_deg".to_string())
    })?;
    if (a_min - angle_second_deg).abs() >= 0.5 || (a_max - angle_second_deg).abs() >= 0.5 {
        return Err(StepError::Assertion(format!(
            "second indexed rotary toolpath angles [{a_min:.1}°, {a_max:.1}°] did not match expected index angle {angle_second_deg:.1}°"
        )));
    }
    if second_without_carryover_len_mm <= 1.0 {
        return Err(StepError::Assertion(
            "baseline indexed rotary operation without carryover emitted negligible cutting length"
                .to_string(),
        ));
    }
    if second_with_carryover_len_mm >= second_without_carryover_len_mm - 1.0 {
        return Err(StepError::Assertion(format!(
            "indexed rotary carryover did not reduce cutting path length at {angle_second_deg:.1}°: with carryover={second_with_carryover_len_mm:.2} mm vs without carryover={second_without_carryover_len_mm:.2} mm"
        )));
    }
    Ok(())
}

/// Verifies that the second indexed rotary roughing pass operates at `angle_second_deg` and cuts
/// strictly less material (shorter cutting path length) with in-setup rotary carryover than without.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_indexed_rotary_carryover_reduction(
    tp_first: &GeneratedToolpath,
    tp_second_with_carryover: &GeneratedToolpath,
    tp_second_without_carryover: &GeneratedToolpath,
    angle_first_deg: f64,
    angle_second_deg: f64,
) -> Result<(), StepError> {
    let first_len = cutting_path_length_mm(tp_first);
    if first_len <= 1.0 {
        return Err(StepError::Assertion(format!(
            "first indexed rotary operation at {angle_first_deg:.1}° emitted negligible cutting length ({first_len:.2} mm)"
        )));
    }

    let has_expected_angle = tp_second_with_carryover.events.iter().any(|ev| {
        matches!(
            ev,
            ClEvent::RotaryIndex { angle_deg, .. }
                if (*angle_deg - angle_second_deg).abs() < 0.5
        )
    }) || tp_second_with_carryover.segments_wcs.iter().any(|seg| {
        (seg.start_rotary_deg - angle_second_deg).abs() < 0.5
            && (seg.end_rotary_deg - angle_second_deg).abs() < 0.5
    });
    if !has_expected_angle {
        return Err(StepError::Assertion(format!(
            "second indexed rotary toolpath did not position to expected index angle {angle_second_deg:.1}°"
        )));
    }

    let with_len = cutting_path_length_mm(tp_second_with_carryover);
    let without_len = cutting_path_length_mm(tp_second_without_carryover);
    if without_len <= 1.0 {
        return Err(StepError::Assertion(
            "baseline indexed rotary operation without carryover emitted negligible cutting length"
                .to_string(),
        ));
    }
    if with_len >= without_len - 1.0 {
        return Err(StepError::Assertion(format!(
            "indexed rotary carryover did not reduce cutting path length at {angle_second_deg:.1}°: with carryover={with_len:.2} mm vs without carryover={without_len:.2} mm"
        )));
    }
    Ok(())
}

fn then_indexed_rotary_carries_stock_and_cuts_less(world: &mut BddWorld) -> Result<(), StepError> {
    let (angle_first_deg, angle_second_deg) = {
        let st = world
            .cam_3d
            .rotary_indexed
            .as_ref()
            .ok_or_else(|| StepError::MissingState("rotary_indexed".to_string()))?;
        (st.angle_first_deg, st.angle_second_deg)
    };
    let setup_idx = world.active_setup_idx;

    // Query full-setup summary so carryover from op 0 -> op 1 is preserved across all 4 drivers.
    let setup_sum = world
        .query_with_driver(|drv, env| drv.query_toolpath_summary(env, setup_idx, None))?
        .map_err(|e| StepError::Assertion(format!("indexed setup summary failed: {e}")))?;
    if setup_sum.operations.len() < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 indexed operations in summary, got {}",
            setup_sum.operations.len()
        )));
    }
    let first_len_mm = setup_sum.operations[0].cutting_distance_mm;
    let with_carryover_len_mm = setup_sum.operations[1].cutting_distance_mm;

    let rep1 = world
        .query_with_driver(|drv, env| drv.query_toolpath_inspection(env, setup_idx, 1, false))?
        .map_err(|e| StepError::Assertion(format!("indexed op 1 inspect failed: {e}")))?;

    // Generate baseline without carryover through the active BddDriver and inspect it.
    let mut baseline_proj = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));
    let mut op1_no_rest = baseline_proj.setups[setup_idx].operations[1].clone();
    op1_no_rest.passes.rest_machining.mode = RestMachiningMode::Disabled;
    baseline_proj.setups[setup_idx].operations = vec![op1_no_rest];

    let mut baseline_cache = ToolpathCache::new(8);
    let gen_out = generate_for_project(
        world,
        &mut baseline_proj,
        &cad_doc,
        world.cad_revision,
        &mut baseline_cache,
        model_ref,
    )?;
    if !gen_out.is_ok() {
        return Err(StepError::Execution(format!(
            "generate indexed baseline without carryover failed: {:?}",
            gen_out.errors
        )));
    }
    let empty_files = std::collections::BTreeMap::new();
    let baseline_env = DriverQueryEnv {
        project: Some(&baseline_proj),
        cad_doc: Some(&cad_doc),
        primary_model_bytes: model_ref,
        model_files: &empty_files,
        cad_revision: world.cad_revision,
        toolpath_cache: &baseline_cache,
        sim_results: &[],
        tool_library: None,
        project_dir: None,
        has_simulated_setup: false,
    };
    let baseline_rep = world
        .driver
        .query_toolpath_inspection(&baseline_env, setup_idx, 0, false)?
        .map_err(|e| StepError::Assertion(format!("indexed baseline inspect failed: {e}")))?;
    world.mark_driver_exercised();
    let without_carryover_len_mm = baseline_rep.summary.cutting_distance_mm;

    world.record_observation(
        "indexed_carryover.cut_len_mm",
        format!(
            "op0={first_len_mm:.2}, op1_carryover={with_carryover_len_mm:.2}, op1_baseline={without_carryover_len_mm:.2}"
        ),
    );
    verify_indexed_rotary_carryover_reduction_metrics(
        first_len_mm,
        with_carryover_len_mm,
        without_carryover_len_mm,
        &rep1,
        angle_first_deg,
        angle_second_deg,
    )
}

// ── Inverted Rotary Angular Span Error & Wrapped Chuck Intrusion Warning ─────────────────────────

/// Verifies `report` contains an `Error` for an inverted rotary angular span.
/// Exposed publicly for negative unit testing.
pub fn verify_inverted_rotary_span_error(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        d.severity == DiagnosticSeverity::Error
            && d.message.to_ascii_lowercase().contains("angular span")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Error diagnostic for inverted rotary angular span; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

/// Verifies `report` contains a `Warning` for wrapped 2D geometry intruding into the rotary chuck keep-out zone.
/// Exposed publicly for negative unit testing.
pub fn verify_wrapped_chuck_intrusion_warning(
    report: &ProjectValidationReport,
) -> Result<(), StepError> {
    let found = report.diagnostics.iter().any(|d| {
        let low = d.message.to_ascii_lowercase();
        d.severity == DiagnosticSeverity::Warning
            && low.contains("wrapped")
            && low.contains("chuck")
    });
    if !found {
        return Err(StepError::Assertion(format!(
            "expected Warning diagnostic for wrapped geometry intruding into rotary chuck; got: {:?}",
            report.diagnostics
        )));
    }
    Ok(())
}

pub(crate) fn then_validation_fails_for_inverted_rotary_span(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_inverted_rotary_span_error(report)
}

pub(crate) fn then_validation_warns_wrapped_chuck_intrusion(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_wrapped_chuck_intrusion_warning(report)
}

#[cfg(test)]
mod p54_m7_tests {
    use chip_cam::{
        Operation, OperationKind, ToolpathBuilder, ToolpathInspectContext, inspect_toolpath,
    };
    use chip_math::{DVec3, DisplayUnit};

    use super::*;

    #[test]
    fn negative_indexed_carryover_report_verifier_rejects_wrong_angle() {
        let op = Operation::new("op_idx", "Idx", OperationKind::Adaptive3D);
        let mut b = ToolpathBuilder::new("op_idx");
        b.rotary_linear_to(
            DVec3::new(10.0, 0.0, 10.0),
            45.0,
            500.0,
            10.0,
            MotionRole::Cut,
        );
        let rep = inspect_toolpath(&ToolpathInspectContext {
            op: &op,
            toolpath: &b.finish(),
            resolved_setup: None,
            tool: None,
            doc: None,
            sketches: &[],
            shared_avoid_regions: &[],
            fixtures: &[],
            display_unit: DisplayUnit::Millimeter,
            include_clearances: false,
        });
        assert!(
            verify_indexed_rotary_carryover_reduction_metrics(100.0, 80.0, 120.0, &rep, 0.0, 90.0)
                .is_err()
        );
    }
}
