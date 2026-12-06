//! Operation Z height hierarchy validation BDD steps (Domain 3, Scenario 6).

use chip_cam::{HeightReference, HeightSpec, Operation, OperationKind};

use super::{
    helpers::verify_validation_report_has_error_matching, wcs::given_3d_part_in_raw_stock,
};
use crate::{
    builders::tools::find_flat_endmill_id,
    driver::DriverGenerateRequest,
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Height hierarchy validation ────────────────────────────────────────────────────────────
    reg.given(
        "a setup with a 3D part model and a machining operation",
        given_setup_with_3d_part_and_operation,
    );
    reg.when(
        "I invert an operation Z height plane order and validate and attempt toolpath generation",
        when_invert_height_planes_validate_and_generate,
    );
    reg.then(
        "project validation rejects the inverted Z height planes",
        then_validation_rejects_inverted_heights,
    );
    reg.then(
        "toolpath generation fails before producing a toolpath",
        then_toolpath_generation_failed_without_toolpath,
    );
}

// ── Scenario 6: Operation Z Height Hierarchy Validation ──────────────────────────────────────────

fn given_setup_with_3d_part_and_operation(world: &mut BddWorld) -> Result<(), StepError> {
    given_3d_part_in_raw_stock(world)?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let tool_id = find_flat_endmill_id(project)?;
    let preset_id = project
        .tool(&tool_id)
        .and_then(|t| t.presets.first().map(|p| p.id.clone()));

    let mut op = Operation::new("op_face", "Face Top", OperationKind::Facing);
    op.tool_id = Some(tool_id);
    op.preset_id = preset_id;
    op.heights.top = HeightSpec::new(HeightReference::StockTop, 0.0);
    op.heights.bottom = HeightSpec::new(HeightReference::ModelTop, 0.0);
    project.setups[0].operations.push(op);
    Ok(())
}

fn when_invert_height_planes_validate_and_generate(world: &mut BddWorld) -> Result<(), StepError> {
    let inversion_kind = world.rng.usize_range("height_inversion_pair", 0, 3);
    let delta_mm = world
        .rng
        .f64_step("height_inversion_delta_mm", 1.5, 6.0, 0.5);

    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let doc = world
        .cad_doc
        .as_ref()
        .ok_or_else(|| StepError::MissingState("cad_doc".to_string()))?;
    let model_bytes = world.primary_model_bytes.clone();
    let model_ref = model_bytes
        .as_ref()
        .map(|(n, b)| (n.as_str(), b.as_slice()));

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

    let report = world
        .driver
        .validate_project(&project, None, Some(doc), model_ref, None)?;
    let outcome = world.driver.generate_project(DriverGenerateRequest {
        project: &mut project,
        cad_doc: doc,
        cad_revision: world.cad_revision,
        cache: &mut world.toolpath_cache,
        model_bytes: model_ref,
        setup_filter: None,
        op_filter: None,
    })?;
    world.mark_driver_exercised();

    world.project = Some(project);
    world.setups_state.validation_reports.clear();
    world
        .setups_state
        .validation_reports
        .push(("inverted_heights".to_string(), report));
    world.setups_state.last_generation_failed = Some(!outcome.errors.is_empty());
    world.setups_state.last_generation_errors =
        outcome.errors.into_iter().map(|(_, msg)| msg).collect();
    Ok(())
}

fn then_validation_rejects_inverted_heights(world: &mut BddWorld) -> Result<(), StepError> {
    let (_, report) = world
        .setups_state
        .validation_reports
        .last()
        .ok_or_else(|| StepError::MissingState("validation_reports".to_string()))?;
    verify_validation_report_has_error_matching(
        report,
        &["height hierarchy", "must be >="],
        "inverted Z height planes",
    )
}

fn then_toolpath_generation_failed_without_toolpath(world: &mut BddWorld) -> Result<(), StepError> {
    let failed = world
        .setups_state
        .last_generation_failed
        .ok_or_else(|| StepError::MissingState("last_generation_failed".to_string()))?;
    if !failed {
        return Err(StepError::Assertion(
            "expected toolpath generation to fail on inverted Z heights, but it succeeded"
                .to_string(),
        ));
    }
    let has_height_err = world.setups_state.last_generation_errors.iter().any(|e| {
        let lo = e.to_ascii_lowercase();
        lo.contains("height hierarchy") || lo.contains("must be >=")
    });
    if !has_height_err {
        return Err(StepError::Assertion(format!(
            "toolpath generation errors did not mention height hierarchy: {:?}",
            world.setups_state.last_generation_errors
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
