//! Composable BDD steps for `behavior/cam/workpiece_material_presets.feature` plus shared
//! canonical manual-override and cutting-preset Undo steps reused across material preset features.

use chip_cam::{OperationKind, OperationStatus};
use chip_machines::CARVERA_MACHINE_ID;
use chip_tools::{
    ACETAL_DELRIN_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, ALUMINUM_7075_T6_ID,
    HARDWOOD_PLYWOOD_ID, MILD_STEEL_1018_ID, default_starter_tool_library,
};

use crate::{
    builders::project::build_extrusion_bracket_preset_project,
    registry::{StepError, StepRegistry},
    steps::params::MaterialMatchScope,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Shared canonical steps (step-library self-testing — reused across workpiece_material_presets &
    //    global_tools_and_derived_presets) ──
    reg.given(
        "a manual spindle override is applied to the operation",
        given_apply_manual_spindle_override_to_operation,
    );
    reg.then(
        "the operation cutting preset reverts to its prior preset ID",
        then_undo_restores_prior_cutting_preset,
    );

    // ── behavior/cam/workpiece_material_presets.feature ──────────────────────────────────────
    reg.given(
        "a cutting tool from the starter tool library with presets across multiple material families",
        given_starter_library_tool_with_presets,
    );
    reg.when_param(
        "I match cutting presets for {scope:MaterialMatchScope}",
        when_match_cutting_presets_for_scope,
    );
    reg.then(
        "each exact built-in material selects its matching cutting preset",
        then_exact_materials_select_matching_presets,
    );
    reg.then(
        "the related alloy falls back to a preset in the same material family",
        then_related_alloy_falls_back_within_family,
    );

    reg.given(
        "a project configured for an ATC-capable machine with a selected workpiece material",
        given_atc_project_with_workpiece_material,
    );
    reg.given(
        "standard and adaptive operations with a manual spindle override exist in the project",
        given_standard_and_adaptive_ops_with_override,
    );
    reg.given(
        "a mixed workpiece-material project with one unmatched operation with manual overrides and one already-matched operation",
        given_mixed_workpiece_material_project,
    );
    reg.given(
        "matching cutting presets were applied after switching the project workpiece material",
        given_presets_applied_after_material_switch,
    );
    reg.when(
        "I add new standard and adaptive operations to the project",
        when_add_standard_and_adaptive_ops_for_material,
    );
    reg.when(
        "I switch the project workpiece material",
        when_switch_project_workpiece_material,
    );
    reg.when(
        "I apply matching cutting presets to existing operations",
        when_apply_matching_cutting_presets,
    );
    reg.then(
        "newly added operations auto-match the active workpiece material preset",
        then_new_ops_automatch_active_material_preset,
    );
    reg.then(
        "the operation uses the updated matching material preset",
        then_switched_op_uses_updated_matching_preset,
    );
    reg.then(
        "the operation retains its manual spindle override",
        then_switched_op_retains_manual_spindle_override,
    );
    reg.then(
        "unmatched operations use the updated matching material presets",
        then_mixed_project_unmatched_ops_updated,
    );
    reg.then(
        "operations with manual overrides retain their manual overrides",
        then_mixed_project_manual_overrides_retained,
    );
    reg.then(
        "already-matched operations remain up to date",
        then_mixed_project_matched_ops_remain_clean,
    );
}

// ── Shared canonical steps (reusable step library) ──────────────────────────────────────────────────────────────

fn given_apply_manual_spindle_override_to_operation(world: &mut BddWorld) -> Result<(), StepError> {
    let rpm = world
        .materials
        .manual_rpm_override
        .ok_or_else(|| StepError::MissingState("manual_rpm_override".to_string()))?;
    let project = world
        .project
        .as_mut()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let op0 = project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
        .ok_or_else(|| StepError::MissingState("first operation".to_string()))?;
    op0.feed_overrides.spindle_rpm = Some(rpm);
    Ok(())
}

pub(crate) fn when_invoke_undo_to_restore_prior_cutting_preset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let pre_apply = world
        .materials
        .pre_apply_project
        .clone()
        .ok_or_else(|| StepError::MissingState("pre_apply_project".to_string()))?;
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let _ = world
        .driver
        .undo_last_project_edit(&mut project, &pre_apply)?;
    world.mark_driver_exercised();
    let restored_preset = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    world.install_project(project);
    world.materials.preset_id_after_undo = restored_preset;
    Ok(())
}

pub(crate) fn then_undo_restores_prior_cutting_preset(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let expected = world
        .materials
        .expected_preset_id_after_undo
        .as_deref()
        .ok_or_else(|| StepError::MissingState("expected_preset_id_after_undo".to_string()))?;
    let actual = world.materials.preset_id_after_undo.as_deref();
    if actual != Some(expected) {
        return Err(StepError::Assertion(format!(
            "Undo/rollback must restore prior preset '{expected}', got {actual:?}"
        )));
    }
    Ok(())
}

// ── Exact material matching & family fallback ────────────────────────────────────────────────────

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

fn when_match_cutting_presets_for_scope(
    world: &mut BddWorld,
    scope: MaterialMatchScope,
) -> Result<(), StepError> {
    match scope {
        MaterialMatchScope::ExactBuiltinMaterials => {
            when_match_presets_for_exact_builtin_materials(world)
        }
        MaterialMatchScope::RelatedAlloyFallback => {
            when_match_preset_for_related_alloy_fallback(world)
        }
    }
}

fn when_match_presets_for_exact_builtin_materials(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = world
        .materials
        .starter_tool
        .as_ref()
        .ok_or_else(|| StepError::MissingState("starter_tool".to_string()))?;

    let mut cases = vec![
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
    world.materials.exact_material_matches = matches;
    Ok(())
}

fn when_match_preset_for_related_alloy_fallback(world: &mut BddWorld) -> Result<(), StepError> {
    let tool = world
        .materials
        .starter_tool
        .as_ref()
        .ok_or_else(|| StepError::MissingState("starter_tool".to_string()))?;
    let matched = world
        .driver
        .match_material_preset(tool, ALUMINUM_7075_T6_ID)?;
    world.mark_driver_exercised();
    world.materials.fallback_material_match = Some((
        ALUMINUM_7075_T6_ID.to_string(),
        "al6061_rough".to_string(),
        matched,
    ));
    Ok(())
}

fn then_exact_materials_select_matching_presets(world: &mut BddWorld) -> Result<(), StepError> {
    if world.materials.exact_material_matches.is_empty() {
        return Err(StepError::Assertion(
            "no exact material preset matches recorded".to_string(),
        ));
    }
    for (mat_id, expected, actual) in &world.materials.exact_material_matches {
        if actual.as_deref() != Some(expected.as_str()) {
            return Err(StepError::Assertion(format!(
                "material '{mat_id}' expected preset '{expected}', got {actual:?}"
            )));
        }
    }
    Ok(())
}

fn then_related_alloy_falls_back_within_family(world: &mut BddWorld) -> Result<(), StepError> {
    let (mat_id, expected, actual) = world
        .materials
        .fallback_material_match
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fallback_material_match".to_string()))?;
    if actual.as_deref() != Some(expected.as_str()) {
        return Err(StepError::Assertion(format!(
            "related alloy '{mat_id}' expected family fallback preset '{expected}', got {actual:?}"
        )));
    }
    Ok(())
}

// ── Project workpiece material auto-match, selective update, overrides, Undo ─────────────────────

fn given_atc_project_with_workpiece_material(world: &mut BddWorld) -> Result<(), StepError> {
    let manual_rpm_override = world
        .rng
        .f64_step("manual_rpm_override", 9_000.0, 14_500.0, 250.0);
    let expected_doc_rpm = world
        .rng
        .f64_step("doc_rpm_override", 8_500.0, 13_500.0, 250.0);
    let expected_doc_feed = world.rng.f64_step("doc_feed_override", 220.0, 480.0, 20.0);

    world.materials.manual_rpm_override = Some(manual_rpm_override);
    world.materials.expected_doc_rpm = Some(expected_doc_rpm);
    world.materials.expected_doc_feed = Some(expected_doc_feed);
    world.materials.expected_preset_id_after_undo = Some("carvera_atc_al6063".to_string());
    Ok(())
}

fn given_standard_and_adaptive_ops_with_override(world: &mut BddWorld) -> Result<(), StepError> {
    when_add_standard_and_adaptive_ops_for_material(world)?;
    given_apply_manual_spindle_override_to_operation(world)
}

fn given_mixed_workpiece_material_project(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_doc_rpm = world
        .rng
        .f64_step("doc_rpm_override", 8_500.0, 13_500.0, 250.0);
    let expected_doc_feed = world.rng.f64_step("doc_feed_override", 220.0, 480.0, 20.0);
    let doc = build_extrusion_bracket_preset_project(expected_doc_rpm, expected_doc_feed, true)?;
    world.materials.expected_doc_rpm = Some(expected_doc_rpm);
    world.materials.expected_doc_feed = Some(expected_doc_feed);
    world.install_project(doc);
    Ok(())
}

fn given_presets_applied_after_material_switch(world: &mut BddWorld) -> Result<(), StepError> {
    given_standard_and_adaptive_ops_with_override(world)?;
    when_switch_project_workpiece_material(world)?;
    when_apply_matching_cutting_presets(world)
}

fn when_add_standard_and_adaptive_ops_for_material(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world.driver.create_project_and_add_ops_for_material(
        CARVERA_MACHINE_ID,
        ALUMINUM_6063_T5_ID,
        &[OperationKind::Pocket2D, OperationKind::Adaptive3D],
    )?;
    world.mark_driver_exercised();

    world.materials.effective_initial_material_id =
        Some(project.effective_workpiece_material().id.clone());
    world.materials.op0_initial_preset = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    world.materials.op1_initial_preset = project
        .setups
        .first()
        .and_then(|s| s.operations.get(1))
        .and_then(|o| o.preset_id.clone());
    world.install_project(project);
    Ok(())
}

fn when_switch_project_workpiece_material(world: &mut BddWorld) -> Result<(), StepError> {
    if world.global_tools_derived_presets.mismatch_req.is_some() {
        return crate::steps::global_tools_derived_presets::when_switch_project_to_uncovered_material(
            world,
        );
    }
    world.materials.pending_material_switch = true;
    Ok(())
}

fn when_apply_matching_cutting_presets(world: &mut BddWorld) -> Result<(), StepError> {
    if world.global_tools_derived_presets.mismatch_req.is_some() {
        return crate::steps::global_tools_derived_presets::when_apply_matching_presets_to_existing_ops(
            world,
        );
    }
    if world.materials.pending_material_switch {
        world.materials.pending_material_switch = false;
        return when_switch_material_and_apply_matching_presets(world);
    }
    when_apply_matching_presets_to_mixed_project(world)
}

fn when_switch_material_and_apply_matching_presets(world: &mut BddWorld) -> Result<(), StepError> {
    let mut project = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let pre_apply = project.clone();
    let _ =
        world
            .driver
            .apply_workpiece_material_presets(&mut project, ALUMINUM_6061_T6_ID, true)?;
    world.mark_driver_exercised();

    world.materials.pre_apply_project = Some(pre_apply);
    world.materials.op0_preset_after_apply = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    world.materials.op0_rpm_after_apply = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.feed_overrides.spindle_rpm);
    world.install_project(project);
    Ok(())
}

fn when_apply_matching_presets_to_mixed_project(world: &mut BddWorld) -> Result<(), StepError> {
    let mut doc = world
        .project
        .take()
        .ok_or_else(|| StepError::MissingState("mixed project".to_string()))?;
    let doc_unmatched_before = doc.count_operations_needing_preset_match();
    let doc_updated_count =
        world
            .driver
            .apply_workpiece_material_presets(&mut doc, ALUMINUM_6063_T5_ID, true)?;
    world.mark_driver_exercised();
    let doc_unmatched_after = doc.count_operations_needing_preset_match();

    let doc_op0 = doc
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::Execution("doc op0 missing".to_string()))?;
    let doc_op1 = doc
        .setups
        .first()
        .and_then(|s| s.operations.get(1))
        .ok_or_else(|| StepError::Execution("doc op1 missing".to_string()))?;

    world.materials.doc_unmatched_before = Some(doc_unmatched_before);
    world.materials.doc_updated_count = Some(doc_updated_count);
    world.materials.doc_unmatched_after = Some(doc_unmatched_after);
    world.materials.doc_op0_preset_after = doc_op0.preset_id.clone();
    world.materials.doc_op0_rpm_after = doc_op0.feed_overrides.spindle_rpm;
    world.materials.doc_op0_feed_after = doc_op0.feed_overrides.cutting_feed_mm_min;
    world.materials.doc_op0_status_after = Some(doc_op0.runtime_status.clone());
    world.materials.doc_op1_status_after = Some(doc_op1.runtime_status.clone());
    world.install_project(doc);
    Ok(())
}

fn then_new_ops_automatch_active_material_preset(world: &mut BddWorld) -> Result<(), StepError> {
    let mat_id = world
        .materials
        .effective_initial_material_id
        .as_deref()
        .ok_or_else(|| StepError::MissingState("effective_initial_material_id".to_string()))?;
    if mat_id != ALUMINUM_6063_T5_ID {
        return Err(StepError::Assertion(format!(
            "expected initial effective material '{ALUMINUM_6063_T5_ID}', got '{mat_id}'"
        )));
    }
    if world.materials.op0_initial_preset.as_deref() != Some("carvera_atc_al6063")
        || world.materials.op1_initial_preset.as_deref() != Some("carvera_atc_al6063")
    {
        return Err(StepError::Assertion(format!(
            "new standard & adaptive ops must auto-match carvera_atc_al6063: op0={:?}, op1={:?}",
            world.materials.op0_initial_preset, world.materials.op1_initial_preset
        )));
    }
    Ok(())
}

fn then_switched_op_uses_updated_matching_preset(world: &mut BddWorld) -> Result<(), StepError> {
    if world.materials.op0_preset_after_apply.as_deref() != Some("carvera_atc_al6061") {
        return Err(StepError::Assertion(format!(
            "Apply Matching Presets must update preset to carvera_atc_al6061, got {:?}",
            world.materials.op0_preset_after_apply
        )));
    }
    Ok(())
}

fn then_switched_op_retains_manual_spindle_override(world: &mut BddWorld) -> Result<(), StepError> {
    let manual_rpm = world
        .materials
        .manual_rpm_override
        .ok_or_else(|| StepError::MissingState("manual_rpm_override".to_string()))?;
    if world
        .materials
        .op0_rpm_after_apply
        .is_none_or(|r| (r - manual_rpm).abs() > 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "Apply Matching Presets must preserve manual RPM override {manual_rpm}, got {:?}",
            world.materials.op0_rpm_after_apply
        )));
    }
    Ok(())
}

fn then_mixed_project_unmatched_ops_updated(world: &mut BddWorld) -> Result<(), StepError> {
    if world.materials.doc_unmatched_before != Some((1, 2))
        || world.materials.doc_updated_count != Some(1)
        || world.materials.doc_unmatched_after != Some((0, 2))
        || world.materials.doc_op0_preset_after.as_deref() != Some("carvera_atc_al6063")
        || world.materials.doc_op0_status_after != Some(OperationStatus::Dirty)
    {
        return Err(StepError::Assertion(
            "document-level preset matching must update the unmatched operation to carvera_atc_al6063 and mark it Dirty"
                .to_string(),
        ));
    }
    Ok(())
}

fn then_mixed_project_manual_overrides_retained(world: &mut BddWorld) -> Result<(), StepError> {
    let expected_doc_rpm = world
        .materials
        .expected_doc_rpm
        .ok_or_else(|| StepError::MissingState("expected_doc_rpm".to_string()))?;
    let expected_doc_feed = world
        .materials
        .expected_doc_feed
        .ok_or_else(|| StepError::MissingState("expected_doc_feed".to_string()))?;
    if world
        .materials
        .doc_op0_rpm_after
        .is_none_or(|r| (r - expected_doc_rpm).abs() > 1e-6)
        || world
            .materials
            .doc_op0_feed_after
            .is_none_or(|f| (f - expected_doc_feed).abs() > 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "document-level preset matching must preserve manual overrides (expected rpm={expected_doc_rpm}, feed={expected_doc_feed}; got rpm={:?}, feed={:?})",
            world.materials.doc_op0_rpm_after, world.materials.doc_op0_feed_after
        )));
    }
    Ok(())
}

fn then_mixed_project_matched_ops_remain_clean(world: &mut BddWorld) -> Result<(), StepError> {
    if world.materials.doc_op1_status_after != Some(OperationStatus::Clean) {
        return Err(StepError::Assertion(format!(
            "already-matched operation must remain Clean, got {:?}",
            world.materials.doc_op1_status_after
        )));
    }
    Ok(())
}
