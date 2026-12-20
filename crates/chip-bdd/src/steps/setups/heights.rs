//! Operation Z height hierarchy validation BDD steps.

use chip_cam::{HeightReference, HeightSpec};

use super::{
    expanded_workholding::then_validation_reports_jaw_opening_error,
    fixtures_keepout::then_validation_fails_with_keepout_clearance_error,
    helpers::verify_validation_report_has_error_matching,
    rotary::then_validation_fails_with_rotary_requirement_error,
    wcs::then_validation_fails_with_wcs_error,
};
use crate::{
    registry::{StepError, StepRegistry},
    steps::params::SetupConfigValidationErrorKind,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Height hierarchy validation ────────────────────────────────────────────────────────────
    reg.given(
        "inverted operation Z height planes",
        given_inverted_height_planes,
    );
    reg.then_param(
        "project validation reports a {reason:SetupConfigValidationErrorKind} setup error",
        then_validation_reports_setup_config_error,
    );
    reg.then(
        "toolpath generation fails with a inverted-z-height-planes error",
        then_toolpath_generation_failed_without_toolpath,
    );
}

// ── Operation Z Height Hierarchy Validation ──────────────────────────────────────────────────────

fn given_inverted_height_planes(world: &mut BddWorld) -> Result<(), StepError> {
    world.cam_2d.expected_validation_error = Some(then_validation_rejects_inverted_heights);
    world.cam_2d.expected_gen_error = Some(then_toolpath_generation_failed_without_toolpath);
    let inversion_kind = world.rng.usize_range("height_inversion_pair", 0, 3);
    let delta_mm = world
        .rng
        .f64_step("height_inversion_delta_mm", 1.5, 6.0, 0.5);

    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let op = project.setups[0]
        .operations
        .first_mut()
        .ok_or_else(|| StepError::MissingState("operation".to_string()))?;

    // Explicitly anchor all 5 planes to StockTop and invert the chosen adjacent pair
    op.heights.clearance = HeightSpec::new(HeightReference::StockTop, 10.0);
    op.heights.retract = HeightSpec::new(HeightReference::StockTop, 5.0);
    op.heights.feed = HeightSpec::new(HeightReference::StockTop, 2.0);
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::StockTop, -1.0);

    match inversion_kind {
        0 => {
            // Retract > Clearance
            op.heights.retract = HeightSpec::new(HeightReference::StockTop, 10.0 + delta_mm);
        }
        1 => {
            // Feed > Retract
            op.heights.feed = HeightSpec::new(HeightReference::StockTop, 5.0 + delta_mm);
        }
        2 => {
            // Top > Feed
            op.heights.top = HeightSpec::new(HeightReference::StockTop, 2.0 + delta_mm);
        }
        _ => {
            // Bottom > Top
            op.heights.bottom = HeightSpec::new(HeightReference::StockTop, delta_mm);
        }
    }
    Ok(())
}

fn then_validation_reports_setup_config_error(
    world: &mut BddWorld,
    reason: SetupConfigValidationErrorKind,
) -> Result<(), StepError> {
    match reason {
        SetupConfigValidationErrorKind::StockExceedsViseJawCapacity => {
            then_validation_reports_jaw_opening_error(world)
        }
        SetupConfigValidationErrorKind::InvertedZHeightPlanes => {
            then_validation_rejects_inverted_heights(world)
        }
        SetupConfigValidationErrorKind::RotaryOpOn3AxisSetup => {
            then_validation_fails_with_rotary_requirement_error(world)
        }
        SetupConfigValidationErrorKind::CadFeatureWcsOnPure2d => {
            then_validation_fails_with_wcs_error(world)
        }
        SetupConfigValidationErrorKind::NegativeKeepoutClearance => {
            then_validation_fails_with_keepout_clearance_error(world)
        }
    }
}

pub fn verify_inverted_heights_validation_error(
    report: &chip_project::ProjectValidationReport,
) -> Result<(), StepError> {
    verify_validation_report_has_error_matching(
        report,
        &["height hierarchy", "must be >="],
        "inverted Z height planes",
    )
}

fn then_validation_rejects_inverted_heights(world: &mut BddWorld) -> Result<(), StepError> {
    let report = world
        .cam_2d
        .validation_report
        .as_ref()
        .ok_or_else(|| StepError::MissingState("validation_report".to_string()))?;
    verify_inverted_heights_validation_error(report)
}

fn then_toolpath_generation_failed_without_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    if world.cam_2d.last_gen_errors.is_empty() {
        return Err(StepError::Assertion(
            "expected toolpath generation to fail on inverted Z heights, but it succeeded"
                .to_string(),
        ));
    }
    let has_height_err = world.cam_2d.last_gen_errors.iter().any(|(_, e)| {
        let lo = e.to_ascii_lowercase();
        lo.contains("height hierarchy") || lo.contains("must be >=")
    });
    if !has_height_err {
        return Err(StepError::Assertion(format!(
            "toolpath generation errors did not mention height hierarchy: {:?}",
            world.cam_2d.last_gen_errors
        )));
    }
    let project = world
        .project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    if world
        .toolpath_cache
        .get_for_operation(project, 0, 0, world.cad_revision)
        .is_some()
    {
        return Err(StepError::Assertion(
            "toolpath cache unexpectedly contains a toolpath after inverted-height failure"
                .to_string(),
        ));
    }
    Ok(())
}
