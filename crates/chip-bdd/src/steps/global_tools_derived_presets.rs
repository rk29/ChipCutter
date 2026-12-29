//! Composable BDD steps for material mismatch detection & physics-derived preset
//! upgrades, materialized derived preset persistence with canonical `material_id`, and Global Tool
//! Library cross-machine availability (`behavior/cam/global_tools_and_derived_presets.feature`).

use std::path::PathBuf;

use chip_cam::{MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity, OperationKind};
use chip_machines::{CARVERA_MACHINE_ID, DEFAULT_MACHINE_ID, MachineDefinition};
use chip_project::{
    ProjectDocument, ProjectPresetMatchSummary, TempExtractGuard, create_private_temp_extract_dir,
};
use chip_tools::{
    ALUMINUM_6061_T6_ID, AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID, EPOXY_TOOLING_BOARD_ID,
    MACHINABLE_WAX_ID, PresetMatchQuality, ProjectMaterialSelection, Tool,
    builtin_workpiece_material_by_id, derive_preset_for_material, evaluate_preset_match,
    resolve_workpiece_material,
};

use crate::{
    builders::project::ProjectBuilder,
    driver::DriverGlobalToolCatalogView,
    registry::{StepError, StepRegistry},
    steps::params::UncoveredMaterialScope,
    workflows::tools_and_presets::{
        DerivedPresetMismatchOutcome, DerivedPresetMismatchRequest, GlobalToolCatalogOutcome,
        GlobalToolCatalogRequest, MaterializePresetOutcome, MaterializePresetRequest,
        build_custom_global_tool, build_derived_mismatch_project,
        build_materialize_derived_preset_project,
    },
    world::BddWorld,
};

const MILO_1_5_MACHINE_ID: &str = "milo-1.5";

/// Mutable state for global tool & physics-derived material preset scenarios.
#[derive(Debug, Default)]
pub struct GlobalToolsDerivedPresetsState {
    // Mismatch detection, derived preset upgrade, override, Undo
    pub mismatch_req: Option<DerivedPresetMismatchRequest>,
    pub mismatch_machine: Option<MachineDefinition>,
    pub mismatch_cutter: Option<Tool>,
    pub mismatch_initial_preset_id: Option<String>,
    pub mismatch_summary_before: Option<ProjectPresetMatchSummary>,
    pub mismatch_advisor_warning_before: Option<bool>,
    pub mismatch_advisor_suggested_preset_id: Option<String>,
    pub mismatch_updated_count: Option<usize>,
    pub mismatch_applied_project: Option<ProjectDocument>,

    // Materializing derived preset & project persistence
    pub materialize_req: Option<MaterializePresetRequest>,
    pub materialize_machine: Option<MachineDefinition>,
    pub materialize_cutter: Option<Tool>,
    pub materialize_saved_preset_id: Option<String>,

    // Global tool library cross-machine availability
    pub global_tools_req: Option<GlobalToolCatalogRequest>,
    pub global_tools_temp_guard: Option<TempExtractGuard>,
    pub global_tools_cfg_dir: Option<PathBuf>,
    pub global_tools_custom_tool: Option<Tool>,
    pub global_tools_source_view: Option<DriverGlobalToolCatalogView>,
    pub global_tools_target_view: Option<DriverGlobalToolCatalogView>,
    pub global_tools_foreign_builtin_id: Option<String>,
    pub global_tools_assigned_foreign_on_source: Option<String>,
    pub global_tools_assigned_custom_on_source: Option<String>,
    pub global_tools_assigned_custom_after_switch: Option<String>,
}

impl GlobalToolsDerivedPresetsState {
    #[must_use]
    pub fn clone_pure_snapshot(&self) -> Option<Self> {
        if self.global_tools_temp_guard.is_some() {
            return None;
        }
        Some(Self {
            mismatch_req: self.mismatch_req.clone(),
            mismatch_machine: self.mismatch_machine.clone(),
            mismatch_cutter: self.mismatch_cutter.clone(),
            mismatch_initial_preset_id: self.mismatch_initial_preset_id.clone(),
            mismatch_summary_before: self.mismatch_summary_before,
            mismatch_advisor_warning_before: self.mismatch_advisor_warning_before,
            mismatch_advisor_suggested_preset_id: self.mismatch_advisor_suggested_preset_id.clone(),
            mismatch_updated_count: self.mismatch_updated_count,
            mismatch_applied_project: self.mismatch_applied_project.clone(),
            materialize_req: self.materialize_req.clone(),
            materialize_machine: self.materialize_machine.clone(),
            materialize_cutter: self.materialize_cutter.clone(),
            materialize_saved_preset_id: self.materialize_saved_preset_id.clone(),
            global_tools_req: self.global_tools_req.clone(),
            global_tools_temp_guard: None,
            global_tools_cfg_dir: self.global_tools_cfg_dir.clone(),
            global_tools_custom_tool: self.global_tools_custom_tool.clone(),
            global_tools_source_view: self.global_tools_source_view.clone(),
            global_tools_target_view: self.global_tools_target_view.clone(),
            global_tools_foreign_builtin_id: self.global_tools_foreign_builtin_id.clone(),
            global_tools_assigned_foreign_on_source: self
                .global_tools_assigned_foreign_on_source
                .clone(),
            global_tools_assigned_custom_on_source: self
                .global_tools_assigned_custom_on_source
                .clone(),
            global_tools_assigned_custom_after_switch: self
                .global_tools_assigned_custom_after_switch
                .clone(),
        })
    }
}

/// Registers canonical composable step bindings for `global_tools_and_derived_presets.feature`.
pub fn register(reg: &mut StepRegistry) {
    // Material mismatch detection & physics-derived preset upgrade / materialization
    reg.given_param(
        "a project with an operation using a cutter without an authored cutting preset for the {scope:UncoveredMaterialScope} workpiece material",
        given_project_with_uncovered_material_cutter,
    );
    reg.given(
        "the project workpiece material has been switched to the uncovered target material",
        when_switch_project_to_uncovered_material,
    );
    reg.given(
        "matching cutting presets were applied for the uncovered target workpiece material",
        given_presets_applied_for_uncovered_material,
    );
    reg.when(
        "I inspect the preset match summary and Machinability Advisor",
        when_inspect_preset_summary_and_advisor,
    );
    reg.then(
        "the preset match summary and Machinability Advisor report the material mismatch",
        then_mismatch_reported_by_summary_and_advisor,
    );
    reg.then(
        "the operation uses a safe physics-derived cutting preset",
        then_derived_preset_upgraded,
    );
    reg.then(
        "the operation preserves the manual spindle override",
        then_derived_manual_spindle_override_preserved,
    );

    // Materializing derived preset with canonical material_id persistence
    reg.when(
        "I save the physics-derived cutting preset onto the project tool",
        when_materialize_derived_preset_onto_tool,
    );
    reg.then(
        "the reloaded project preserves the saved cutting preset canonical material ID with Exact match quality",
        then_reloaded_preset_is_exact_match,
    );
    reg.then(
        "the saved cutting preset has safe cutting parameters within the machine limits",
        then_reloaded_preset_has_safe_params,
    );

    // Global tool library cross-machine availability
    reg.given(
        "a global tool library containing custom shop cutters alongside built-in machine tool sets",
        given_global_tool_library_with_custom_and_builtin_tools,
    );
    reg.given(
        "available cutters have been inspected across machine profiles",
        when_inspect_global_tool_library_across_machines,
    );
    reg.when(
        "I inspect available cutters in the global tool library across machine profiles",
        when_inspect_global_tool_library_across_machines,
    );
    reg.when(
        "I assign non-preferred built-in and custom global cutters to operations on the active machine",
        when_assign_non_preferred_global_cutters_on_active_machine,
    );
    reg.when(
        "I switch the project to another machine profile and assign the custom global cutter to a new operation",
        when_switch_machine_and_assign_custom_global_cutter,
    );
    reg.then(
        "preferred tools for each active machine are prioritized in the global tool library",
        then_preferred_tools_prioritized_in_global_library,
    );
    reg.then(
        "non-preferred built-in cutters remain available across machine switches",
        then_non_preferred_builtin_cutters_available,
    );
    reg.then(
        "custom global cutters remain assignable across machine switches",
        then_custom_global_cutters_assignable,
    );
}

// ── Material Mismatch Detection & Derived Preset Upgrade ─────────────────────────────────────────

fn given_project_with_uncovered_material_cutter(
    world: &mut BddWorld,
    scope: UncoveredMaterialScope,
) -> Result<(), StepError> {
    match scope {
        UncoveredMaterialScope::Target => given_project_with_uncovered_target_material(world),
        UncoveredMaterialScope::Active => given_project_with_presetless_cutter_for_material(world),
    }
}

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
    let manual_rpm_override = world.rng.f64_step(
        "derived_preset_manual_rpm_override",
        8_000.0,
        12_000.0,
        500.0,
    );

    let req = DerivedPresetMismatchRequest {
        machine_id,
        initial_material_id: ALUMINUM_6061_T6_ID.to_string(),
        uncovered_material_id,
        cutter_diameter_mm,
        cutter_flutes,
        stickout_mm,
        manual_rpm_override,
    };
    let (project, machine, cutter, initial_preset_id) = build_derived_mismatch_project(&req)?;

    world.install_project(project);
    world.materials.manual_rpm_override = Some(manual_rpm_override);
    world.materials.expected_preset_id_after_undo = Some(initial_preset_id.clone());
    world.global_tools_derived_presets.mismatch_req = Some(req);
    world.global_tools_derived_presets.mismatch_machine = Some(machine);
    world.global_tools_derived_presets.mismatch_cutter = Some(cutter);
    world
        .global_tools_derived_presets
        .mismatch_initial_preset_id = Some(initial_preset_id);
    Ok(())
}

fn given_presets_applied_for_uncovered_material(world: &mut BddWorld) -> Result<(), StepError> {
    when_switch_project_to_uncovered_material(world)?;
    when_apply_matching_presets_to_existing_ops(world)
}

pub(crate) fn when_switch_project_to_uncovered_material(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let uncovered_id = world
        .global_tools_derived_presets
        .mismatch_req
        .as_ref()
        .map(|r| r.uncovered_material_id.clone())
        .ok_or_else(|| StepError::MissingState("mismatch_req".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let _ = world
        .driver
        .apply_workpiece_material_presets(&mut project, &uncovered_id, false)?;
    world.mark_driver_exercised();
    world.install_project(project);
    Ok(())
}

fn when_inspect_preset_summary_and_advisor(world: &mut BddWorld) -> Result<(), StepError> {
    let project = world
        .project_doc()
        .cloned()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let machine = world
        .global_tools_derived_presets
        .mismatch_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mismatch_machine".to_string()))?;

    let summary_before = project.preset_match_summary();
    let advisor_before = world
        .driver
        .check_machinability_advisor(&project, machine)?;
    world.mark_driver_exercised();

    let mismatch_finding = advisor_before
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| {
            o.findings
                .iter()
                .find(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
        });
    let warning = mismatch_finding.is_some_and(|f| f.severity == MachinabilitySeverity::Warning);
    let suggested = mismatch_finding.and_then(|f| match f.suggested_fix.as_ref() {
        Some(MachinabilityFix::SetPresetId { preset_id, .. }) => Some(preset_id.clone()),
        _ => None,
    });

    world.global_tools_derived_presets.mismatch_summary_before = Some(summary_before);
    world
        .global_tools_derived_presets
        .mismatch_advisor_warning_before = Some(warning);
    world
        .global_tools_derived_presets
        .mismatch_advisor_suggested_preset_id = suggested;
    Ok(())
}

pub(crate) fn when_apply_matching_presets_to_existing_ops(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let uncovered_id = world
        .global_tools_derived_presets
        .mismatch_req
        .as_ref()
        .map(|r| r.uncovered_material_id.clone())
        .ok_or_else(|| StepError::MissingState("mismatch_req".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let pre_apply = project.clone();

    let updated_count =
        world
            .driver
            .apply_workpiece_material_presets(&mut project, &uncovered_id, true)?;
    world.mark_driver_exercised();

    let applied_snapshot = project.clone();
    world.install_project(project);
    world.materials.pre_apply_project = Some(pre_apply);
    world.global_tools_derived_presets.mismatch_updated_count = Some(updated_count);
    world.global_tools_derived_presets.mismatch_applied_project = Some(applied_snapshot);
    Ok(())
}

/// Verifies honest mismatch reporting in both `preset_match_summary()` and Machinability Advisor.
/// Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_mismatch_reported_by_summary_and_advisor(
    out: &DerivedPresetMismatchOutcome,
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
    let summary_before = world
        .global_tools_derived_presets
        .mismatch_summary_before
        .ok_or_else(|| StepError::MissingState("mismatch_summary_before".to_string()))?;
    let advisor_warn = world
        .global_tools_derived_presets
        .mismatch_advisor_warning_before
        .ok_or_else(|| StepError::MissingState("mismatch_advisor_warning_before".to_string()))?;
    let suggested = world
        .global_tools_derived_presets
        .mismatch_advisor_suggested_preset_id
        .clone();

    if summary_before.ops_with_tools != 1
        || summary_before.mismatched_count != 1
        || summary_before.needing_update_count != 1
        || summary_before.exact_or_auto_count != 0
    {
        return Err(StepError::Assertion(format!(
            "expected honest mismatch summary (ops=1, mismatched=1, needing_update=1, exact_or_auto=0), got {summary_before:?}"
        )));
    }
    if !advisor_warn {
        return Err(StepError::Assertion(
            "Machinability Advisor must emit a PresetMaterialMismatch warning before applying presets"
                .to_string(),
        ));
    }
    if suggested.as_deref() != Some(AUTO_MATERIAL_PRESET_ID) {
        return Err(StepError::Assertion(format!(
            "Machinability Advisor mismatch fix must recommend '{AUTO_MATERIAL_PRESET_ID}', got {suggested:?}"
        )));
    }
    Ok(())
}

/// Verifies derived preset upgrade safety, manual override preservation, and advisor clearance.
/// Exposed publicly for negative unit testing.
pub fn verify_derived_preset_upgraded(
    req: &DerivedPresetMismatchRequest,
    out: &DerivedPresetMismatchOutcome,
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
    Ok(())
}

pub fn verify_derived_manual_override_preserved(
    req: &DerivedPresetMismatchRequest,
    out: &DerivedPresetMismatchOutcome,
) -> Result<(), StepError> {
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
    Ok(())
}

#[cfg(test)]
pub fn verify_derived_upgrade_preserves_override(
    req: &DerivedPresetMismatchRequest,
    out: &DerivedPresetMismatchOutcome,
) -> Result<(), StepError> {
    verify_derived_preset_upgraded(req, out)?;
    verify_derived_manual_override_preserved(req, out)
}

/// Verifies derived preset upgrade safety, manual override preservation, advisor clearance, and
/// Undo/rollback restoration. Exposed publicly for negative unit testing.
#[cfg(test)]
pub fn verify_derived_upgrade_preserves_override_and_undo(
    req: &DerivedPresetMismatchRequest,
    out: &DerivedPresetMismatchOutcome,
) -> Result<(), StepError> {
    verify_derived_upgrade_preserves_override(req, out)?;
    if out.preset_id_after_undo.as_deref() != Some(out.initial_preset_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "Undo/rollback must restore initial preset '{}', got {:?}",
            out.initial_preset_id, out.preset_id_after_undo
        )));
    }
    Ok(())
}

fn build_derived_mismatch_outcome(
    world: &mut BddWorld,
) -> Result<(DerivedPresetMismatchRequest, DerivedPresetMismatchOutcome), StepError> {
    let req = world
        .global_tools_derived_presets
        .mismatch_req
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_req".to_string()))?;
    let machine = world
        .global_tools_derived_presets
        .mismatch_machine
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_machine".to_string()))?;
    let cutter = world
        .global_tools_derived_presets
        .mismatch_cutter
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_cutter".to_string()))?;
    let initial_preset_id = world
        .global_tools_derived_presets
        .mismatch_initial_preset_id
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_initial_preset_id".to_string()))?;
    let applied_project = world
        .global_tools_derived_presets
        .mismatch_applied_project
        .clone()
        .ok_or_else(|| StepError::MissingState("mismatch_applied_project".to_string()))?;
    let updated_count = world
        .global_tools_derived_presets
        .mismatch_updated_count
        .ok_or_else(|| StepError::MissingState("mismatch_updated_count".to_string()))?;

    let advisor_after = world
        .driver
        .check_machinability_advisor(&applied_project, &machine)?;
    world.mark_driver_exercised();
    let advisor_mismatch_warning_after = advisor_after.setups.iter().any(|s| {
        s.operations.iter().any(|o| {
            o.findings
                .iter()
                .any(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
        })
    });

    let op_after = applied_project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::MissingState("op_after".to_string()))?;
    let uncovered_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        &req.uncovered_material_id,
    )));
    let effective_params_with_override = op_after.effective_cutting_params_with_material(
        &cutter,
        &uncovered_mat,
        Some(machine.spindle.max_rpm),
    );
    let derived_preset_for_uncovered =
        derive_preset_for_material(&cutter, &uncovered_mat, Some(machine.spindle.max_rpm));

    let out = DerivedPresetMismatchOutcome {
        initial_preset_id,
        machine_max_rpm: machine.spindle.max_rpm,
        summary_before_apply: ProjectPresetMatchSummary::default(),
        advisor_mismatch_warning_before: false,
        advisor_suggested_preset_id: None,
        updated_count,
        preset_id_after_apply: op_after.preset_id.clone(),
        summary_after_apply: applied_project.preset_match_summary(),
        advisor_mismatch_warning_after,
        manual_rpm_override_preserved: op_after.feed_overrides.spindle_rpm,
        effective_params_with_override,
        derived_preset_for_uncovered,
        preset_id_after_undo: None,
    };
    Ok((req, out))
}

fn then_derived_preset_upgraded(world: &mut BddWorld) -> Result<(), StepError> {
    let (req, out) = build_derived_mismatch_outcome(world)?;
    verify_derived_preset_upgraded(&req, &out)
}

fn then_derived_manual_spindle_override_preserved(world: &mut BddWorld) -> Result<(), StepError> {
    let (req, out) = build_derived_mismatch_outcome(world)?;
    verify_derived_manual_override_preserved(&req, &out)
}

// ── Materializing Derived Preset & Project Persistence ───────────────────────────────────────────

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

    let req = MaterializePresetRequest {
        machine_id,
        material_id,
        cutter_diameter_mm,
        cutter_flutes,
        stickout_mm,
    };
    let (project, machine, cutter) = build_materialize_derived_preset_project(&req)?;

    world.install_project(project);
    world.global_tools_derived_presets.materialize_req = Some(req);
    world.global_tools_derived_presets.materialize_machine = Some(machine);
    world.global_tools_derived_presets.materialize_cutter = Some(cutter);
    world.cam_2d.expected_reload_check = Some(then_reloaded_preset_is_exact_match);
    Ok(())
}

fn when_materialize_derived_preset_onto_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let max_rpm = world
        .global_tools_derived_presets
        .materialize_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_machine".to_string()))?
        .spindle
        .max_rpm;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;
    let saved_preset_id =
        world
            .driver
            .materialize_derived_preset(&mut project, 0, 0, Some(max_rpm))?;
    world.mark_driver_exercised();

    world.install_project(project);
    world
        .global_tools_derived_presets
        .materialize_saved_preset_id = Some(saved_preset_id);
    Ok(())
}

fn materialize_outcome_from_world(world: &BddWorld) -> Result<MaterializePresetOutcome, StepError> {
    let machine = world
        .global_tools_derived_presets
        .materialize_machine
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_machine".to_string()))?;
    let cutter = world
        .global_tools_derived_presets
        .materialize_cutter
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_cutter".to_string()))?;
    let saved_preset_id = world
        .global_tools_derived_presets
        .materialize_saved_preset_id
        .clone()
        .ok_or_else(|| StepError::MissingState("materialize_saved_preset_id".to_string()))?;
    let reloaded = world
        .project_state
        .reloaded_project
        .as_ref()
        .ok_or_else(|| StepError::MissingState("reloaded_project".to_string()))?;

    let reloaded_op_preset_id = reloaded
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    let reloaded_tool = reloaded
        .tool(&cutter.id)
        .ok_or_else(|| StepError::Assertion("reloaded tool missing".to_string()))?;
    let reloaded_preset = reloaded_tool
        .presets
        .iter()
        .find(|p| p.id == saved_preset_id)
        .cloned()
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "reloaded tool missing materialized preset '{saved_preset_id}'"
            ))
        })?;
    let mat = reloaded.effective_workpiece_material();
    let match_quality_after_reload = evaluate_preset_match(&reloaded_preset, &mat);
    let summary_after_reload = reloaded.preset_match_summary();

    Ok(MaterializePresetOutcome {
        machine_max_rpm: machine.spindle.max_rpm,
        saved_preset_id,
        reloaded_op_preset_id,
        reloaded_preset,
        match_quality_after_reload,
        summary_after_reload,
    })
}

/// Verifies materialized preset canonical `material_id`, exact match quality, and safe cutting
/// parameters after `.chip.toml` reload. Exposed publicly for negative unit testing.
pub fn verify_materialized_preset_persistence(
    req: &MaterializePresetRequest,
    out: &MaterializePresetOutcome,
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

fn then_reloaded_preset_is_exact_match(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .materialize_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_req".to_string()))?;
    let out = materialize_outcome_from_world(world)?;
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
    if out.reloaded_preset.material_id.as_deref() != Some(req.material_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "reloaded preset canonical material_id {:?} != expected '{}'",
            out.reloaded_preset.material_id, req.material_id
        )));
    }
    if out.reloaded_preset.material != expected_profile.name {
        return Err(StepError::Assertion(format!(
            "reloaded preset material label '{}' != expected '{}'",
            out.reloaded_preset.material, expected_profile.name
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
    Ok(())
}

fn then_reloaded_preset_has_safe_params(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .materialize_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("materialize_req".to_string()))?;
    let out = materialize_outcome_from_world(world)?;
    verify_materialized_preset_persistence(req, &out)
}

// ── Global Tool Library Cross-Machine Availability ───────────────────────────────────────────────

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

    let req = GlobalToolCatalogRequest {
        source_machine_id: src.to_string(),
        target_machine_id: tgt.to_string(),
        custom_tool_id: format!("bdd_shop_custom_t{custom_tool_number}"),
        custom_tool_number,
        custom_tool_diameter_mm,
        custom_tool_flutes,
    };
    let custom_tool = build_custom_global_tool(&req);
    let cfg_dir = create_private_temp_extract_dir("bdd_global_tools")
        .map_err(|e| StepError::Execution(format!("create global tools temp dir: {e}")))?;
    let project = ProjectBuilder::new("Global Tool Library")
        .machine_id(req.source_machine_id.clone())
        .build();

    world.install_project(project);
    world.global_tools_derived_presets.global_tools_temp_guard =
        Some(TempExtractGuard::new(cfg_dir.clone()));
    world.global_tools_derived_presets.global_tools_cfg_dir = Some(cfg_dir);
    world.global_tools_derived_presets.global_tools_custom_tool = Some(custom_tool);
    world.global_tools_derived_presets.global_tools_req = Some(req);
    Ok(())
}

fn when_inspect_global_tool_library_across_machines(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let cfg_dir = world
        .global_tools_derived_presets
        .global_tools_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_cfg_dir".to_string()))?;
    let custom_tool = world
        .global_tools_derived_presets
        .global_tools_custom_tool
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_custom_tool".to_string()))?;

    let mut views = world.driver.register_and_list_global_tools(
        &cfg_dir,
        &custom_tool,
        &[&req.source_machine_id, &req.target_machine_id],
    )?;
    world.mark_driver_exercised();
    if views.len() != 2 {
        return Err(StepError::Execution(format!(
            "expected 2 global tool catalog views, got {}",
            views.len()
        )));
    }
    let target_view = views.remove(1);
    let source_view = views.remove(0);

    let foreign_entry = target_view
        .entries
        .iter()
        .find(|e| {
            e.is_preferred
                && e.is_flat_endmill
                && source_view
                    .entries
                    .iter()
                    .any(|s| s.id == e.id && !s.is_preferred)
        })
        .ok_or_else(|| {
            StepError::Execution(format!(
                "no flat endmill preferred on '{}' and non-preferred on '{}'",
                req.target_machine_id, req.source_machine_id
            ))
        })?;
    let foreign_builtin_id = foreign_entry.id.clone();

    world.global_tools_derived_presets.global_tools_source_view = Some(source_view);
    world.global_tools_derived_presets.global_tools_target_view = Some(target_view);
    world
        .global_tools_derived_presets
        .global_tools_foreign_builtin_id = Some(foreign_builtin_id);
    Ok(())
}

fn when_assign_non_preferred_global_cutters_on_active_machine(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let cfg_dir = world
        .global_tools_derived_presets
        .global_tools_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_cfg_dir".to_string()))?;
    let custom_tool = world
        .global_tools_derived_presets
        .global_tools_custom_tool
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_custom_tool".to_string()))?;
    let foreign_builtin_id = world
        .global_tools_derived_presets
        .global_tools_foreign_builtin_id
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_foreign_builtin_id".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let assigned_foreign = world.driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        None,
        OperationKind::Pocket2D,
        "op_foreign",
        &foreign_builtin_id,
    )?;
    let assigned_custom = world.driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        None,
        OperationKind::Contour2D,
        "op_custom",
        &req.custom_tool_id,
    )?;
    world.mark_driver_exercised();

    world.install_project(project);
    world
        .global_tools_derived_presets
        .global_tools_assigned_foreign_on_source = assigned_foreign;
    world
        .global_tools_derived_presets
        .global_tools_assigned_custom_on_source = assigned_custom;
    Ok(())
}

fn when_switch_machine_and_assign_custom_global_cutter(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let cfg_dir = world
        .global_tools_derived_presets
        .global_tools_cfg_dir
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_cfg_dir".to_string()))?;
    let custom_tool = world
        .global_tools_derived_presets
        .global_tools_custom_tool
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_custom_tool".to_string()))?;
    let mut project = world
        .take_project_doc()
        .ok_or_else(|| StepError::MissingState("project".to_string()))?;

    let assigned_after_switch = world.driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        Some(&req.target_machine_id),
        OperationKind::Pocket2D,
        "op_after_switch",
        &req.custom_tool_id,
    )?;
    world.mark_driver_exercised();

    world.install_project(project);
    world
        .global_tools_derived_presets
        .global_tools_assigned_custom_after_switch = assigned_after_switch;
    Ok(())
}

fn global_tool_outcome_from_world(world: &BddWorld) -> Result<GlobalToolCatalogOutcome, StepError> {
    let st = &world.global_tools_derived_presets;
    let req = st
        .global_tools_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let source_view = st
        .global_tools_source_view
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_source_view".to_string()))?;
    let target_view = st
        .global_tools_target_view
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_target_view".to_string()))?;
    let foreign_builtin_tool_id = st
        .global_tools_foreign_builtin_id
        .clone()
        .ok_or_else(|| StepError::MissingState("global_tools_foreign_builtin_id".to_string()))?;

    let custom_on_source = source_view
        .entries
        .iter()
        .find(|e| e.id == req.custom_tool_id && e.is_user);
    let foreign_on_source = source_view
        .entries
        .iter()
        .find(|e| e.id == foreign_builtin_tool_id);
    let foreign_builtin_preferred_on_target = target_view
        .entries
        .iter()
        .any(|e| e.id == foreign_builtin_tool_id && e.is_preferred);
    let custom_tool_present_on_target = target_view
        .entries
        .iter()
        .any(|e| e.id == req.custom_tool_id);

    Ok(GlobalToolCatalogOutcome {
        source_preferred_count: source_view.preferred_count,
        source_total_count: source_view.entries.len(),
        custom_tool_present_on_source: custom_on_source.is_some(),
        custom_tool_preferred_on_source: custom_on_source.is_some_and(|e| e.is_preferred),
        foreign_builtin_tool_id,
        foreign_builtin_present_on_source: foreign_on_source.is_some(),
        foreign_builtin_preferred_on_source: foreign_on_source.is_some_and(|e| e.is_preferred),
        assigned_foreign_tool_id_on_source: st.global_tools_assigned_foreign_on_source.clone(),
        assigned_custom_tool_id_on_source: st.global_tools_assigned_custom_on_source.clone(),
        target_preferred_count: target_view.preferred_count,
        foreign_builtin_preferred_on_target,
        custom_tool_present_on_target,
        assigned_custom_tool_id_after_switch: st.global_tools_assigned_custom_after_switch.clone(),
    })
}

/// Verifies preferred-tool prioritization and cross-machine global tool availability.
/// Exposed publicly for negative unit testing.
/// Verifies non-preferred built-in global cutters remain available and assignable across machines.
pub fn verify_non_preferred_builtin_cutters_available(
    req: &GlobalToolCatalogRequest,
    out: &GlobalToolCatalogOutcome,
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
    if !out.foreign_builtin_preferred_on_target {
        return Err(StepError::Assertion(format!(
            "foreign built-in tool '{}' must be prioritized as preferred after switching to '{}'",
            out.foreign_builtin_tool_id, req.target_machine_id
        )));
    }
    Ok(())
}

/// Verifies custom global cutters remain available and assignable across machine switches.
pub fn verify_custom_global_cutters_assignable(
    req: &GlobalToolCatalogRequest,
    out: &GlobalToolCatalogOutcome,
) -> Result<(), StepError> {
    if !out.custom_tool_present_on_source || out.custom_tool_preferred_on_source {
        return Err(StepError::Assertion(format!(
            "custom shop tool must be present (={}) and non-preferred (={}) on source machine",
            out.custom_tool_present_on_source, out.custom_tool_preferred_on_source
        )));
    }
    if out.assigned_custom_tool_id_on_source.as_deref() != Some(req.custom_tool_id.as_str()) {
        return Err(StepError::Assertion(format!(
            "assigning custom global tool '{}' on source machine failed: got {:?}",
            req.custom_tool_id, out.assigned_custom_tool_id_on_source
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

#[cfg(test)]
pub fn verify_global_tool_cross_machine_availability(
    req: &GlobalToolCatalogRequest,
    out: &GlobalToolCatalogOutcome,
) -> Result<(), StepError> {
    verify_non_preferred_builtin_cutters_available(req, out)?;
    verify_custom_global_cutters_assignable(req, out)
}

fn then_preferred_tools_prioritized_in_global_library(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let out = global_tool_outcome_from_world(world)?;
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
    if !out.foreign_builtin_preferred_on_target {
        return Err(StepError::Assertion(format!(
            "foreign built-in tool '{}' must be prioritized as preferred after switching to '{}'",
            out.foreign_builtin_tool_id, req.target_machine_id
        )));
    }
    Ok(())
}

fn then_non_preferred_builtin_cutters_available(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let out = global_tool_outcome_from_world(world)?;
    verify_non_preferred_builtin_cutters_available(req, &out)
}

fn then_custom_global_cutters_assignable(world: &mut BddWorld) -> Result<(), StepError> {
    let req = world
        .global_tools_derived_presets
        .global_tools_req
        .as_ref()
        .ok_or_else(|| StepError::MissingState("global_tools_req".to_string()))?;
    let out = global_tool_outcome_from_world(world)?;
    verify_custom_global_cutters_assignable(req, &out)
}

#[cfg(test)]
mod tests {
    use chip_cam::EffectiveCuttingParams;
    use chip_project::ProjectPresetMatchSummary;
    use chip_tools::{CoolantMode, CuttingPreset};

    use super::*;

    #[test]
    fn negative_preset_and_tool_verifiers_reject_defective_outcomes() {
        let mismatch_req = DerivedPresetMismatchRequest {
            machine_id: CARVERA_MACHINE_ID.to_string(),
            initial_material_id: ALUMINUM_6061_T6_ID.to_string(),
            uncovered_material_id: MACHINABLE_WAX_ID.to_string(),
            cutter_diameter_mm: 6.0,
            cutter_flutes: 3,
            stickout_mm: 20.0,
            manual_rpm_override: 10_000.0,
        };
        let bad_mismatch = DerivedPresetMismatchOutcome {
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

        let mat_req = MaterializePresetRequest {
            machine_id: CARVERA_MACHINE_ID.to_string(),
            material_id: EPOXY_TOOLING_BOARD_ID.to_string(),
            cutter_diameter_mm: 6.0,
            cutter_flutes: 3,
            stickout_mm: 20.0,
        };
        let bad_mat = MaterializePresetOutcome {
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

        let global_req = GlobalToolCatalogRequest {
            source_machine_id: CARVERA_MACHINE_ID.to_string(),
            target_machine_id: MILO_1_5_MACHINE_ID.to_string(),
            custom_tool_id: "custom_t70".to_string(),
            custom_tool_number: 70,
            custom_tool_diameter_mm: 4.0,
            custom_tool_flutes: 2,
        };
        let bad_global = GlobalToolCatalogOutcome {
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
