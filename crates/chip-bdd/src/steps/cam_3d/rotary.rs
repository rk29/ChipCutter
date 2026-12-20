//! BDD assertions for 4th-axis rotary surfacing bounds & chuck keep-out, indexed multi-angle
//! stock carryover, and rotary validation (`rotary_4axis_machining.feature`).

use std::sync::atomic::AtomicBool;

use chip_cam::{
    ClEvent, GeneratedToolpath, MotionRole, RestMachiningMode, SegmentMotion3D,
    generate_operation_toolpath_with_rest, validate_toolpath_rotary_chuck_clearance,
};
use chip_project::{DiagnosticSeverity, ProjectValidationReport};

use crate::{
    registry::{StepError, StepRegistry},
    steps::common::{cached_toolpath, cutting_path_length_mm},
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
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "rotary surfacing")?;
    verify_rotary_axial_and_angular_bounds(&tp, st)
}

fn then_rotary_moves_stay_outside_chuck_clearance(world: &mut BddWorld) -> Result<(), StepError> {
    let st = world
        .cam_3d
        .rotary_bounds
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_bounds".to_string()))?;
    let tp = cached_toolpath(world, world.active_setup_idx, 0, "rotary surfacing")?;
    verify_rotary_chuck_clearance(&tp, st)
}

// ── Indexed Multi-Angle Rotary Stock Carryover ───────────────────────────────────────────────────

/// Verifies that the second indexed rotary roughing pass operates at `angle_second_deg` and cuts
/// strictly less material (shorter cutting path length) with in-setup rotary carryover than without.
/// Exposed publicly for negative unit testing.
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
    let st = world
        .cam_3d
        .rotary_indexed
        .as_ref()
        .ok_or_else(|| StepError::MissingState("rotary_indexed".to_string()))?;
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let cad_doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;

    let tp0 = cached_toolpath(world, world.active_setup_idx, 0, "indexed op 0")?;
    let tp1_carryover = cached_toolpath(world, world.active_setup_idx, 1, "indexed op 1")?;

    let setup = &project.setups[world.active_setup_idx];
    let resolved = setup
        .resolve_with_sketches(cad_doc, &project.sketches, project.display_units)
        .map_err(|e| StepError::Execution(format!("resolve indexed setup for baseline: {e}")))?;
    let mut op1_no_rest = setup.operations[1].clone();
    op1_no_rest.passes.rest_machining.mode = RestMachiningMode::Disabled;
    let tool_id = op1_no_rest
        .tool_id
        .as_ref()
        .ok_or_else(|| StepError::MissingState("indexed tool_id".to_string()))?;
    let tool = project
        .tool(tool_id)
        .ok_or_else(|| StepError::MissingState("indexed tool".to_string()))?;
    let cancel = AtomicBool::new(false);
    let tp1_baseline = generate_operation_toolpath_with_rest(&chip_cam::OperationGenRequest {
        doc: cad_doc,
        sketches: &project.sketches,
        setup: &resolved,
        op: &op1_no_rest,
        tool,
        clearing_tool: None,
        display_unit: project.display_units,
        is_first_tool_in_setup: true,
        upstream_rest: &[],
        carryover_stock: None,
        fixtures: &[],
        shared_avoid_regions: &project.avoid_regions,
        cancel: &cancel,
    })
    .map_err(|e| {
        StepError::Execution(format!("generate indexed baseline without carryover: {e}"))
    })?;

    verify_indexed_rotary_carryover_reduction(
        &tp0,
        &tp1_carryover,
        &tp1_baseline,
        st.angle_first_deg,
        st.angle_second_deg,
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
