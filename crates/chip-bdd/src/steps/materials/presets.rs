//! BDD steps for `behavior/cam/workpiece_material_presets.feature` (S11–S12).

use chip_cam::OperationStatus;
use chip_tools::{
    ACETAL_DELRIN_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ALUMINUM_7075_T6_ID,
    HARDWOOD_PLYWOOD_ID, MILD_STEEL_1018_ID, default_starter_tool_library,
};

use super::state::ProjectMaterialCapture;
use crate::{
    registry::{StepError, StepRegistry},
    workflows::tools_and_presets::run_material_preset_workflow,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/cam/workpiece_material_presets.feature ──────────────────────────────────────
    reg.given(
        "a cutting tool from the starter tool library with presets across multiple material families",
        given_starter_library_tool_with_presets,
    );
    reg.when(
        "I match cutting presets for exact built-in materials and for a related alloy without an exact preset",
        when_match_presets_for_exact_and_fallback_materials,
    );
    reg.then(
        "each exact material selects its matching cutting preset and the related alloy falls back cleanly to a preset in the same material family",
        then_verify_material_preset_matching_and_fallback,
    );

    reg.given(
        "a project configured for an ATC-capable machine with a selected workpiece material",
        given_atc_project_with_workpiece_material,
    );
    reg.when(
        "I add new operations, apply a manual spindle override, switch the project workpiece material, apply matching presets to existing operations, and invoke Undo",
        when_exercise_project_workpiece_material_automatch_and_undo,
    );
    reg.then(
        "newly added operations auto-match the active workpiece material preset, applying matching presets updates unmatched operations while preserving manual overrides and leaving already-matched operations up to date, and Undo restores the prior presets",
        then_verify_project_workpiece_material_automatch_and_undo,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S11 & S12: Workpiece Material Cutting Preset Matching & Project Auto-Match
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_starter_library_tool_with_presets(world: &mut BddWorld) -> Result<(), StepError> {
    let starter = default_starter_tool_library();
    let t1 = starter
        .tools
        .first()
        .cloned()
        .ok_or_else(|| StepError::Execution("starter tool library is empty".to_string()))?;
    world.materials.starter_tool = Some(t1);
    Ok(())
}

fn when_match_presets_for_exact_and_fallback_materials(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let tool = world
        .materials
        .starter_tool
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing starter tool".to_string()))?;

    // Check both exact matches and family fallback (7075-T6 -> 6061 aluminum family preset)
    let mut cases = vec![
        (ALUMINUM_7075_T6_ID, "al6061_rough"),
        (ALUMINUM_6063_T5_ID, "al6063_rough"),
        (HARDWOOD_PLYWOOD_ID, "plywood"),
        (ACETAL_DELRIN_ID, "delrin"),
        (MILD_STEEL_1018_ID, "steel1018"),
        (ALUMINUM_6061_T6_ID, "al6061_rough"),
    ];
    let rot = world
        .rng
        .usize_range("material_case_rotation", 0, cases.len() - 1);
    cases.rotate_left(rot);

    let mut matches = Vec::with_capacity(cases.len());
    for (mat_id, expected_preset) in cases {
        let matched = world.driver.match_material_preset(tool, mat_id)?;
        matches.push((mat_id.to_string(), expected_preset.to_string(), matched));
    }
    world.mark_driver_exercised();
    world.materials.material_matches = matches;
    Ok(())
}

fn then_verify_material_preset_matching_and_fallback(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    if world.materials.material_matches.is_empty() {
        return Err(StepError::Assertion(
            "no material preset matches recorded".to_string(),
        ));
    }
    for (mat_id, expected, actual) in &world.materials.material_matches {
        if actual.as_deref() != Some(expected.as_str()) {
            return Err(StepError::Assertion(format!(
                "material '{mat_id}' expected preset '{expected}', got {actual:?}"
            )));
        }
    }
    Ok(())
}

fn given_atc_project_with_workpiece_material(_world: &mut BddWorld) -> Result<(), StepError> {
    Ok(())
}

fn when_exercise_project_workpiece_material_automatch_and_undo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let manual_rpm_override = world
        .rng
        .f64_step("manual_rpm_override", 9_000.0, 14_500.0, 250.0);
    let expected_doc_rpm = world
        .rng
        .f64_step("doc_rpm_override", 8_500.0, 13_500.0, 250.0);
    let expected_doc_feed = world.rng.f64_step("doc_feed_override", 220.0, 480.0, 20.0);

    let out = run_material_preset_workflow(
        &mut *world.driver,
        manual_rpm_override,
        expected_doc_rpm,
        expected_doc_feed,
    )?;
    world.mark_driver_exercised();

    world.materials.project_material_capture = Some(ProjectMaterialCapture {
        effective_initial_material_id: out.effective_initial_material_id,
        op0_initial_preset: out.op0_initial_preset,
        op1_initial_preset: out.op1_initial_preset,
        manual_rpm_override,
        op0_preset_after_apply: out.op0_preset_after_apply,
        op0_rpm_after_apply: out.op0_rpm_after_apply,
        op0_preset_after_undo: out.op0_preset_after_undo,
        doc_unmatched_before: out.doc_unmatched_before,
        doc_updated_count: out.doc_updated_count,
        doc_op0_preset_after: out.doc_op0_preset_after,
        doc_op0_rpm_after: out.doc_op0_rpm_after,
        doc_op0_feed_after: out.doc_op0_feed_after,
        doc_op0_status_after: out.doc_op0_status_after,
        doc_op1_status_after: out.doc_op1_status_after,
        doc_unmatched_after: out.doc_unmatched_after,
        expected_doc_rpm,
        expected_doc_feed,
    });
    Ok(())
}

fn then_verify_project_workpiece_material_automatch_and_undo(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .materials
        .project_material_capture
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing project_material_capture".to_string()))?;

    if cap.effective_initial_material_id != ALUMINUM_6063_T5_ID {
        return Err(StepError::Assertion(format!(
            "expected initial effective material '{ALUMINUM_6063_T5_ID}', got '{}'",
            cap.effective_initial_material_id
        )));
    }
    if cap.op0_initial_preset.as_deref() != Some("carvera_atc_al6063")
        || cap.op1_initial_preset.as_deref() != Some("carvera_atc_al6063")
    {
        return Err(StepError::Assertion(format!(
            "new standard & adaptive ops must auto-match carvera_atc_al6063: op0={:?}, op1={:?}",
            cap.op0_initial_preset, cap.op1_initial_preset
        )));
    }
    if cap.op0_preset_after_apply.as_deref() != Some("carvera_atc_al6061")
        || cap
            .op0_rpm_after_apply
            .is_none_or(|r| (r - cap.manual_rpm_override).abs() > 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "Apply Matching Presets must update preset to carvera_atc_al6061 while preserving manual RPM override: {cap:?}"
        )));
    }
    if cap.op0_preset_after_undo.as_deref() != Some("carvera_atc_al6063") {
        return Err(StepError::Assertion(format!(
            "Undo must restore prior preset carvera_atc_al6063, got {:?}",
            cap.op0_preset_after_undo
        )));
    }
    if cap.doc_unmatched_before != (1, 2)
        || cap.doc_updated_count != 1
        || cap.doc_unmatched_after != (0, 2)
        || cap.doc_op0_preset_after.as_deref() != Some("carvera_atc_al6063")
        || cap
            .doc_op0_rpm_after
            .is_none_or(|r| (r - cap.expected_doc_rpm).abs() > 1e-6)
        || cap
            .doc_op0_feed_after
            .is_none_or(|f| (f - cap.expected_doc_feed).abs() > 1e-6)
        || cap.doc_op0_status_after != OperationStatus::Dirty
        || cap.doc_op1_status_after != OperationStatus::Clean
    {
        return Err(StepError::Assertion(format!(
            "document-level preset matching must update unmatched op, preserve overrides, and keep matched op Clean: {cap:?}"
        )));
    }
    Ok(())
}
