//! BDD steps for material mismatch detection & physics-derived preset
//! upgrades, materialized derived preset persistence with canonical `material_id`, and Global Tool
//! Library cross-machine availability (`behavior/cam/global_tools_and_derived_presets.feature`).

use chip_machines::{CARVERA_MACHINE_ID, DEFAULT_MACHINE_ID};

const MILO_1_5_MACHINE_ID: &str = "milo-1.5";
use chip_tools::{
    ALUMINUM_6061_T6_ID, AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID, EPOXY_TOOLING_BOARD_ID,
    MACHINABLE_WAX_ID, PresetMatchQuality, builtin_workpiece_material_by_id,
};

use crate::{
    driver::{
        DriverDerivedPresetMismatchOutcome, DriverDerivedPresetMismatchRequest,
        DriverGlobalToolCatalogOutcome, DriverGlobalToolCatalogRequest,
        DriverMaterializePresetOutcome, DriverMaterializePresetRequest,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

/// Mutable state for global tool & physics-derived material preset scenarios.
#[derive(Debug, Default)]
pub struct GlobalToolsDerivedPresetsState {
    pub mismatch_req: Option<DriverDerivedPresetMismatchRequest>,
    pub mismatch_out: Option<DriverDerivedPresetMismatchOutcome>,
    pub materialize_req: Option<DriverMaterializePresetRequest>,
    pub materialize_out: Option<DriverMaterializePresetOutcome>,
    pub global_tools_req: Option<DriverGlobalToolCatalogRequest>,
    pub global_tools_out: Option<DriverGlobalToolCatalogOutcome>,
}

/// Registers canonical step bindings for `global_tools_and_derived_presets.feature`.
pub fn register(reg: &mut StepRegistry) {
    // Scenario 1: Material mismatch detection & physics-derived preset upgrade
    reg.given(
        "a project with an operation assigned a cutter whose authored cutting presets do not cover the target workpiece material",
        given_project_with_uncovered_target_material,
    );
    reg.when(
        "I apply a manual spindle override, switch the project to the uncovered workpiece material, inspect the preset match summary and Machinability Advisor, apply matching presets, and invoke Undo",
        when_exercise_mismatch_derived_upgrade_and_undo,
    );
    reg.then(
        "the mismatch is reported accurately by both the project preset summary and the Machinability Advisor",
        then_mismatch_reported_by_summary_and_advisor,
    );
    reg.then(
        "applying matching presets upgrades the operation to a safe physics-derived cutting preset while preserving the manual spindle override, and Undo restores the prior preset",
        then_derived_upgrade_preserves_override_and_undo_restores,
    );

    // Scenario 2: Materializing derived preset with canonical material_id persistence
    reg.given(
        "a project with an operation using a cutter that has no authored cutting preset for the active workpiece material",
        given_project_with_presetless_cutter_for_material,
    );
    reg.when(
        "I save the physics-derived cutting preset onto the project tool, save the project file to disk, and reload it",
        when_materialize_derived_preset_save_and_reload,
    );
    reg.then(
        "the reloaded project preserves the saved concrete cutting preset as an exact match for the active workpiece material with safe cutting parameters",
        then_reloaded_preset_is_exact_match_with_safe_params,
    );

    // Scenario 3: Global tool library cross-machine availability
    reg.given(
        "a global tool library containing custom shop cutters alongside built-in machine tool sets",
        given_global_tool_library_with_custom_and_builtin_tools,
    );
    reg.when(
        "I inspect available cutters for an active machine, assign a non-preferred global cutter to an operation, and switch to another machine profile",
        when_inspect_assign_and_switch_machines_global_tools,
    );
    reg.then(
        "preferred tools for the active machine are prioritized while non-preferred global cutters remain available to assign across machine switches",
        then_preferred_prioritized_and_global_tools_available,
    );
}

// ── Scenario 1 ───────────────────────────────────────────────────────────────────────────────────

fn given_project_with_uncovered_target_material(world: &mut BddWorld) -> Result<(), StepError> {
    let machine_id = (*world
        .rng
        .pick(
            "derived_preset_mismatch_machine",
            &[CARVERA_MACHINE_ID, MILO_1_5_MACHINE_ID, DEFAULT_MACHINE_ID],
        )
        .ok_or_else(|| StepError::Execution("pick mismatch machine".to_string()))?)
    .to_string();
    let uncovered_material_id = (*world
        .rng
        .pick(
            "derived_preset_uncovered_material",
            &[MACHINABLE_WAX_ID, EPOXY_TOOLING_BOARD_ID],
        )
        .ok_or_else(|| StepError::Execution("pick uncovered material".to_string()))?)
    .to_string();
    let cutter_diameter_mm = world
        .rng
        .f64_step("derived_preset_mismatch_dia_mm", 3.0, 8.0, 1.0);
    let cutter_flutes = world.rng.u32_range("derived_preset_mismatch_flutes", 2, 3);
    let stickout_mm = world
        .rng
        .f64_step("derived_preset_mismatch_stickout_mm", 16.0, 24.0, 2.0);
    // Keep manual RPM override comfortably within every picked machine's spindle envelope.
    let manual_rpm_override = world.rng.f64_step(
        "derived_preset_manual_rpm_override",
        8_000.0,
        12_000.0,
        500.0,
    );

    world.global_tools_derived_presets.mismatch_req = Some(DriverDerivedPresetMismatchRequest {
        machine_id,
        initial_material_id: ALUMINUM_6061_T6_ID.to_string(),
        uncovered_material_id,
        cutter_diameter_mm,
        cutter_flutes,
        stickout_mm,
        manual_rpm_override,
    });
    Ok(())
}

fn when_exercise_mismatch_derived_upgrade_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .mismatch_req
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_req".to_string()))?;
    let out = world
        .driver
        .exercise_derived_preset_mismatch_upgrade(&req)?;
    world.mark_driver_exercised();
    world.global_tools_derived_presets.mismatch_out = Some(out);
    Ok(())
}

/// Verifies honest mismatch reporting in both `preset_match_summary()` and Machinability Advisor.
/// Exposed publicly for Rule 4 negative unit testing.
pub fn verify_mismatch_reported_by_summary_and_advisor(
    out: &DriverDerivedPresetMismatchOutcome,
) -> Result<(), StepError> {
    let before = out.summary_before_apply;
    if before.ops_with_tools != 1
        || before.mismatched_count != 1
        || before.needing_update_count != 1
        || before.exact_or_auto_count != 0
    {
        return Err(StepError::Assertion(format!(
            "expected honest mismatch summary (ops=1, mismatched=1, needing_update=1, exact_or_auto=0), got {before:?}"
        )));
    }
    if !out.advisor_mismatch_warning_before {
        return Err(StepError::Assertion(
            "Machinability Advisor must emit a PresetMaterialMismatch warning before applying presets"
                .to_string(),
        ));
    }
    if out.advisor_suggested_preset_id.as_deref() != Some(AUTO_MATERIAL_PRESET_ID) {
        return Err(StepError::Assertion(format!(
            "Machinability Advisor mismatch fix must recommend '{AUTO_MATERIAL_PRESET_ID}', got {:?}",
            out.advisor_suggested_preset_id
        )));
    }
    Ok(())
}

fn then_mismatch_reported_by_summary_and_advisor(world: &mut BddWorld) -> Result<(), StepError> {
    let out = world
        .global_tools_derived_presets
        .mismatch_out
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mismatch_out".to_string()))?;
    verify_mismatch_reported_by_summary_and_advisor(out)
}

/// Verifies derived preset upgrade safety, manual override preservation, advisor clearance, and
/// Undo/rollback restoration. Exposed publicly for Rule 4 negative unit testing.
pub fn verify_derived_upgrade_preserves_override_and_undo(
    req: &DriverDerivedPresetMismatchRequest,
    out: &DriverDerivedPresetMismatchOutcome,
) -> Result<(), StepError> {
    if out.updated_count != 1 {
        return Err(StepError::Assertion(format!(
            "expected 1 updated operation when applying matching presets, got {}",
            out.updated_count
        )));
    }
    if out.preset_id_after_apply.as_deref() != Some(AUTO_MATERIAL_PRESET_ID) {
        return Err(StepError::Assertion(format!(
            "expected operation preset_id to upgrade to '{AUTO_MATERIAL_PRESET_ID}', got {:?}",
            out.preset_id_after_apply
        )));
    }
    let after = out.summary_after_apply;
    if after.exact_or_auto_count != 1
        || after.mismatched_count != 0
        || after.needing_update_count != 0
    {
        return Err(StepError::Assertion(format!(
            "expected clean summary after apply (exact_or_auto=1, mismatched=0, needing_update=0), got {after:?}"
        )));
    }
    if out.advisor_mismatch_warning_after {
        return Err(StepError::Assertion(
            "Machinability Advisor must clear PresetMaterialMismatch after switching to derived preset"
                .to_string(),
        ));
    }
    if out
        .manual_rpm_override_preserved
        .is_none_or(|rpm| (rpm - req.manual_rpm_override).abs() > 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "manual RPM override {:.1} was not preserved: {:?}",
            req.manual_rpm_override, out.manual_rpm_override_preserved
        )));
    }
    if (out.effective_params_with_override.spindle_rpm - req.manual_rpm_override).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "effective spindle RPM {:.1} must honor manual override {:.1}",
            out.effective_params_with_override.spindle_rpm, req.manual_rpm_override
        )));
    }
    let derived = &out.derived_preset_for_uncovered;
    if derived.material_id.as_deref() != Some(req.uncovered_material_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "derived preset material_id {:?} != expected '{}'",
            derived.material_id, req.uncovered_material_id
        )));
    }
    if !derived.spindle_rpm.is_finite()
        || derived.spindle_rpm < 1_000.0
        || derived.spindle_rpm > out.machine_max_rpm + 1e-6
    {
        return Err(StepError::Assertion(format!(
            "derived spindle RPM {:.1} out of safe machine bounds [1000, {:.1}]",
            derived.spindle_rpm, out.machine_max_rpm
        )));
    }
    if !derived.cutting_feed_mm_min.is_finite()
        || derived.cutting_feed_mm_min <= 0.0
        || !derived.default_stepdown_mm.is_finite()
        || derived.default_stepdown_mm <= 0.0
        || !derived.default_stepover_mm.is_finite()
        || derived.default_stepover_mm <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "derived cutting preset parameters must be finite and positive: {derived:?}"
        )));
    }
    if out.preset_id_after_undo.as_deref() != Some(out.initial_preset_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Undo/rollback must restore initial preset '{}', got {:?}",
            out.initial_preset_id, out.preset_id_after_undo
        )));
    }
    Ok(())
}

fn then_derived_upgrade_preserves_override_and_undo_restores(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .mismatch_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mismatch_req".to_string()))?;
    let out = world
        .global_tools_derived_presets
        .mismatch_out
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mismatch_out".to_string()))?;
    verify_derived_upgrade_preserves_override_and_undo(req, out)
}

// ── Scenario 2 ───────────────────────────────────────────────────────────────────────────────────

fn given_project_with_presetless_cutter_for_material(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let machine_id = (*world
        .rng
        .pick(
            "derived_preset_mat_machine",
            &[CARVERA_MACHINE_ID, MILO_1_5_MACHINE_ID, DEFAULT_MACHINE_ID],
        )
        .ok_or_else(|| StepError::Execution("pick materialize machine".to_string()))?)
    .to_string();
    let material_id = (*world
        .rng
        .pick(
            "derived_preset_mat_target",
            &[EPOXY_TOOLING_BOARD_ID, MACHINABLE_WAX_ID, BRASS_C360_ID],
        )
        .ok_or_else(|| StepError::Execution("pick materialize material".to_string()))?)
    .to_string();
    let cutter_diameter_mm = world
        .rng
        .f64_step("derived_preset_mat_dia_mm", 3.0, 8.0, 1.0);
    let cutter_flutes = world.rng.u32_range("derived_preset_mat_flutes", 2, 4);
    let stickout_mm = world
        .rng
        .f64_step("derived_preset_mat_stickout_mm", 16.0, 26.0, 2.0);

    world.global_tools_derived_presets.materialize_req = Some(DriverMaterializePresetRequest {
        machine_id,
        material_id,
        cutter_diameter_mm,
        cutter_flutes,
        stickout_mm,
    });
    Ok(())
}

fn when_materialize_derived_preset_save_and_reload(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .materialize_req
        .clone()
        .ok_or_else(|| StepError::MissingState("materialize_req".to_string()))?;
    let out = world
        .driver
        .exercise_materialize_derived_preset_persistence(&req)?;
    world.mark_driver_exercised();
    world.global_tools_derived_presets.materialize_out = Some(out);
    Ok(())
}

/// Verifies materialized preset canonical `material_id`, exact match quality, and safe cutting
/// parameters after `.chip.toml` reload. Exposed publicly for Rule 4 negative unit testing.
pub fn verify_materialized_preset_persistence(
    req: &DriverMaterializePresetRequest,
    out: &DriverMaterializePresetOutcome,
) -> Result<(), StepError> {
    if out.saved_preset_id.trim().is_empty() || out.saved_preset_id == AUTO_MATERIAL_PRESET_ID {
        return Err(StepError::Assertion(format!(
            "saved materialized preset must have a concrete ID, got '{}'",
            out.saved_preset_id
        )));
    }
    if out.reloaded_op_preset_id.as_deref() != Some(out.saved_preset_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "reloaded op preset_id {:?} != saved '{}'",
            out.reloaded_op_preset_id, out.saved_preset_id
        )));
    }
    let expected_profile = builtin_workpiece_material_by_id(&req.material_id).ok_or_else(|| {
        StepError::Execution(format!("unknown built-in material '{}'", req.material_id))
    })?;
    let preset = &out.reloaded_preset;
    if preset.material_id.as_deref() != Some(req.material_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "reloaded preset canonical material_id {:?} != expected '{}'",
            preset.material_id, req.material_id
        )));
    }
    if preset.material != expected_profile.name {
        return Err(StepError::Assertion(format!(
            "reloaded preset material label '{}' != expected '{}'",
            preset.material, expected_profile.name
        )));
    }
    if out.match_quality_after_reload != PresetMatchQuality::Exact {
        return Err(StepError::Assertion(format!(
            "reloaded materialized preset must classify as Exact match, got {:?}",
            out.match_quality_after_reload
        )));
    }
    if out.summary_after_reload.exact_or_auto_count != 1
        || out.summary_after_reload.mismatched_count != 0
        || out.summary_after_reload.needing_update_count != 0
    {
        return Err(StepError::Assertion(format!(
            "reloaded project summary must show 1 exact match and 0 mismatches, got {:?}",
            out.summary_after_reload
        )));
    }
    if !preset.spindle_rpm.is_finite()
        || preset.spindle_rpm < 1_000.0
        || preset.spindle_rpm > out.machine_max_rpm + 1e-6
        || !preset.cutting_feed_mm_min.is_finite()
        || preset.cutting_feed_mm_min <= 0.0
        || !preset.default_stepdown_mm.is_finite()
        || preset.default_stepdown_mm <= 0.0
        || !preset.default_stepover_mm.is_finite()
        || preset.default_stepover_mm <= 0.0
    {
        return Err(StepError::Assertion(format!(
            "reloaded materialized preset has unsafe parameters (max_rpm={:.1}): {preset:?}",
            out.machine_max_rpm
        )));
    }
    Ok(())
}

fn then_reloaded_preset_is_exact_match_with_safe_params(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .materialize_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_req".to_string()))?;
    let out = world
        .global_tools_derived_presets
        .materialize_out
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_out".to_string()))?;
    verify_materialized_preset_persistence(req, out)
}

// ── Scenario 3 ───────────────────────────────────────────────────────────────────────────────────

fn given_global_tool_library_with_custom_and_builtin_tools(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let pairs = [
        (CARVERA_MACHINE_ID, MILO_1_5_MACHINE_ID),
        (MILO_1_5_MACHINE_ID, CARVERA_MACHINE_ID),
    ];
    let &(src, tgt) = world
        .rng
        .pick("global_tool_machine_pair", &pairs)
        .ok_or_else(|| StepError::Execution("pick machine pair".to_string()))?;
    let custom_tool_number = world.rng.u32_range("global_tool_custom_num", 60, 95);
    let custom_tool_diameter_mm = world
        .rng
        .f64_step("global_tool_custom_dia_mm", 3.0, 6.0, 0.5);
    let custom_tool_flutes = world.rng.u32_range("global_tool_custom_flutes", 2, 3);

    world.global_tools_derived_presets.global_tools_req = Some(DriverGlobalToolCatalogRequest {
        source_machine_id: src.to_string(),
        target_machine_id: tgt.to_string(),
        custom_tool_id: format!("bdd_shop_custom_t{custom_tool_number}"),
        custom_tool_number,
        custom_tool_diameter_mm,
        custom_tool_flutes,
    });
    Ok(())
}

fn when_inspect_assign_and_switch_machines_global_tools(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let out = world
        .driver
        .exercise_global_tool_cross_machine_availability(&req)?;
    world.mark_driver_exercised();
    world.global_tools_derived_presets.global_tools_out = Some(out);
    Ok(())
}

/// Verifies preferred-tool prioritization and cross-machine global tool availability.
/// Exposed publicly for Rule 4 negative unit testing.
pub fn verify_global_tool_cross_machine_availability(
    req: &DriverGlobalToolCatalogRequest,
    out: &DriverGlobalToolCatalogOutcome,
) -> Result<(), StepError> {
    if out.source_preferred_count == 0 || out.target_preferred_count == 0 {
        return Err(StepError::Assertion(format!(
            "both machines must prioritize non-empty preferred tool sets (source={}, target={})",
            out.source_preferred_count, out.target_preferred_count
        )));
    }
    if out.source_total_count <= out.source_preferred_count {
        return Err(StepError::Assertion(format!(
            "global catalog total ({}) must exceed source preferred set ({})",
            out.source_total_count, out.source_preferred_count
        )));
    }
    if !out.custom_tool_present_on_source || out.custom_tool_preferred_on_source {
        return Err(StepError::Assertion(format!(
            "custom shop tool must be present (={}) and non-preferred (={}) on source machine",
            out.custom_tool_present_on_source, out.custom_tool_preferred_on_source
        )));
    }
    if !out.foreign_builtin_present_on_source || out.foreign_builtin_preferred_on_source {
        return Err(StepError::Assertion(format!(
            "foreign built-in tool '{}' must be present (={}) and non-preferred (={}) on source machine",
            out.foreign_builtin_tool_id,
            out.foreign_builtin_present_on_source,
            out.foreign_builtin_preferred_on_source
        )));
    }
    if out.assigned_foreign_tool_id_on_source.as_deref()
        != Some(out.foreign_builtin_tool_id.as_str())
    {
        return Err(StepError::Assertion(format!(
            "assigning non-preferred built-in global tool '{}' on source machine failed: got {:?}",
            out.foreign_builtin_tool_id, out.assigned_foreign_tool_id_on_source
        )));
    }
    if out.assigned_custom_tool_id_on_source.as_deref() != Some(req.custom_tool_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "assigning custom global tool '{}' on source machine failed: got {:?}",
            req.custom_tool_id, out.assigned_custom_tool_id_on_source
        )));
    }
    if !out.foreign_builtin_preferred_on_target {
        return Err(StepError::Assertion(format!(
            "foreign built-in tool '{}' must be prioritized as preferred after switching to '{}'",
            out.foreign_builtin_tool_id, req.target_machine_id
        )));
    }
    if !out.custom_tool_present_on_target
        || out.assigned_custom_tool_id_after_switch.as_deref() != Some(req.custom_tool_id.as_str())
    {
        return Err(StepError::Assertion(format!(
            "custom global tool '{}' must remain available and assignable after switching machines (present={}, assigned={:?})",
            req.custom_tool_id,
            out.custom_tool_present_on_target,
            out.assigned_custom_tool_id_after_switch
        )));
    }
    Ok(())
}

fn then_preferred_prioritized_and_global_tools_available(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let out = world
        .global_tools_derived_presets
        .global_tools_out
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_out".to_string()))?;
    verify_global_tool_cross_machine_availability(req, out)
}

#[cfg(test)]
mod tests {
    use chip_cam::EffectiveCuttingParams;
    use chip_project::ProjectPresetMatchSummary;
    use chip_tools::{CoolantMode, CuttingPreset};

    use super::*;

    #[test]
    fn negative_preset_and_tool_verifiers_reject_defective_outcomes() {
        let mismatch_req = DriverDerivedPresetMismatchRequest {
            machine_id: CARVERA_MACHINE_ID.to_string(),
            initial_material_id: ALUMINUM_6061_T6_ID.to_string(),
            uncovered_material_id: MACHINABLE_WAX_ID.to_string(),
            cutter_diameter_mm: 6.0,
            cutter_flutes: 3,
            stickout_mm: 20.0,
            manual_rpm_override: 10_000.0,
        };
        let bad_mismatch = DriverDerivedPresetMismatchOutcome {
            initial_preset_id: "init".to_string(),
            machine_max_rpm: 15_000.0,
            summary_before_apply: ProjectPresetMatchSummary {
                ops_with_tools: 1,
                exact_or_auto_count: 1,
                family_fallback_count: 0,
                mismatched_count: 0,
                needing_update_count: 0,
            },
            advisor_mismatch_warning_before: false,
            advisor_suggested_preset_id: None,
            updated_count: 0,
            preset_id_after_apply: Some("init".to_string()),
            summary_after_apply: ProjectPresetMatchSummary::default(),
            advisor_mismatch_warning_after: true,
            manual_rpm_override_preserved: None,
            effective_params_with_override: EffectiveCuttingParams {
                spindle_rpm: 15_000.0,
                cutting_feed_mm_min: 100.0,
                lead_feed_mm_min: 80.0,
                ramp_feed_mm_min: 50.0,
                plunge_feed_mm_min: 30.0,
                stepdown_mm: 1.0,
                stepover_mm: 1.0,
                coolant: CoolantMode::AirBlast,
            },
            derived_preset_for_uncovered: CuttingPreset {
                id: "derived".to_string(),
                name: "Derived".to_string(),
                material: "Machinable Wax".to_string(),
                material_id: None,
                spindle_rpm: 20_000.0,
                surface_speed_m_min: 200.0,
                cutting_feed_mm_min: 500.0,
                chipload_mm_tooth: 0.02,
                lead_feed_mm_min: 400.0,
                ramp_feed_mm_min: 250.0,
                plunge_feed_mm_min: 150.0,
                default_stepdown_mm: 2.0,
                default_stepover_mm: 2.0,
                optimal_load_mm: None,
                coolant_override: None,
            },
            preset_id_after_undo: Some(AUTO_MATERIAL_PRESET_ID.to_string()),
        };
        assert!(matches!(
            verify_mismatch_reported_by_summary_and_advisor(&bad_mismatch),
            Err(StepError::Assertion(_))
        ));
        assert!(matches!(
            verify_derived_upgrade_preserves_override_and_undo(&mismatch_req, &bad_mismatch),
            Err(StepError::Assertion(_))
        ));

        let mat_req = DriverMaterializePresetRequest {
            machine_id: CARVERA_MACHINE_ID.to_string(),
            material_id: EPOXY_TOOLING_BOARD_ID.to_string(),
            cutter_diameter_mm: 6.0,
            cutter_flutes: 3,
            stickout_mm: 20.0,
        };
        let bad_mat = DriverMaterializePresetOutcome {
            machine_max_rpm: 15_000.0,
            saved_preset_id: AUTO_MATERIAL_PRESET_ID.to_string(),
            reloaded_op_preset_id: None,
            reloaded_preset: bad_mismatch.derived_preset_for_uncovered.clone(),
            match_quality_after_reload: PresetMatchQuality::Mismatch,
            summary_after_reload: ProjectPresetMatchSummary::default(),
        };
        assert!(matches!(
            verify_materialized_preset_persistence(&mat_req, &bad_mat),
            Err(StepError::Assertion(_))
        ));

        let global_req = DriverGlobalToolCatalogRequest {
            source_machine_id: CARVERA_MACHINE_ID.to_string(),
            target_machine_id: MILO_1_5_MACHINE_ID.to_string(),
            custom_tool_id: "custom_t70".to_string(),
            custom_tool_number: 70,
            custom_tool_diameter_mm: 4.0,
            custom_tool_flutes: 2,
        };
        let bad_global = DriverGlobalToolCatalogOutcome {
            source_preferred_count: 5,
            source_total_count: 5,
            custom_tool_present_on_source: false,
            custom_tool_preferred_on_source: false,
            foreign_builtin_tool_id: "milo_t1".to_string(),
            foreign_builtin_present_on_source: false,
            foreign_builtin_preferred_on_source: false,
            assigned_foreign_tool_id_on_source: None,
            assigned_custom_tool_id_on_source: None,
            target_preferred_count: 5,
            foreign_builtin_preferred_on_target: false,
            custom_tool_present_on_target: false,
            assigned_custom_tool_id_after_switch: None,
        };
        assert!(matches!(
            verify_global_tool_cross_machine_availability(&global_req, &bad_global),
            Err(StepError::Assertion(_))
        ));
    }
}
