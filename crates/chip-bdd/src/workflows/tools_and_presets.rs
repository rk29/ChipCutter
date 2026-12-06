//! Driver-agnostic workpiece material preset, physics-derived preset upgrade/materialization, and
//! Global Tool Library cross-machine availability workflows.

use chip_cam::{
    EffectiveCuttingParams, MachinabilityCheckKind, MachinabilityFix, MachinabilitySeverity,
    OperationKind, OperationStatus,
};
use chip_machines::{CARVERA_MACHINE_ID, builtin_machine_definitions};
use chip_project::ProjectPresetMatchSummary;
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CuttingPreset,
    PresetMatchQuality, ProjectMaterialSelection, derive_preset_for_material,
    evaluate_preset_match, resolve_workpiece_material,
};

use crate::{
    builders::{
        project::{ProjectBuilder, build_extrusion_bracket_preset_project, pocket_op},
        tools::{flat_endmill, presetless_flat_endmill},
    },
    driver::{BddDriver, TempWorkspacePool},
    registry::StepError,
};

/// Outcome of [`run_material_preset_workflow`].
#[derive(Debug, Clone)]
pub struct MaterialWorkflowOutcome {
    pub effective_initial_material_id: String,
    pub op0_initial_preset: Option<String>,
    pub op1_initial_preset: Option<String>,
    pub op0_preset_after_apply: Option<String>,
    pub op0_rpm_after_apply: Option<f64>,
    pub op0_preset_after_undo: Option<String>,
    pub doc_unmatched_before: (usize, usize),
    pub doc_updated_count: usize,
    pub doc_op0_preset_after: Option<String>,
    pub doc_op0_rpm_after: Option<f64>,
    pub doc_op0_feed_after: Option<f64>,
    pub doc_op0_status_after: OperationStatus,
    pub doc_op1_status_after: OperationStatus,
    pub doc_unmatched_after: (usize, usize),
}

/// Request parameters for verifying mismatch detection, Machinability Advisor warning,
/// physics-derived preset upgrade, manual override preservation, and Undo/rollback.
#[derive(Debug, Clone)]
pub struct DerivedPresetMismatchRequest {
    pub machine_id: String,
    pub initial_material_id: String,
    pub uncovered_material_id: String,
    pub cutter_diameter_mm: f64,
    pub cutter_flutes: u32,
    pub stickout_mm: f64,
    pub manual_rpm_override: f64,
}

/// Outcome of [`run_derived_preset_mismatch_upgrade`].
#[derive(Debug, Clone)]
pub struct DerivedPresetMismatchOutcome {
    pub initial_preset_id: String,
    pub machine_max_rpm: f64,
    pub summary_before_apply: ProjectPresetMatchSummary,
    pub advisor_mismatch_warning_before: bool,
    pub advisor_suggested_preset_id: Option<String>,
    pub updated_count: usize,
    pub preset_id_after_apply: Option<String>,
    pub summary_after_apply: ProjectPresetMatchSummary,
    pub advisor_mismatch_warning_after: bool,
    pub manual_rpm_override_preserved: Option<f64>,
    pub effective_params_with_override: EffectiveCuttingParams,
    pub derived_preset_for_uncovered: CuttingPreset,
    pub preset_id_after_undo: Option<String>,
}

/// Request parameters for materializing a physics-derived preset onto a project tool and
/// verifying canonical `material_id` persistence across `.chip.toml` save/reload.
#[derive(Debug, Clone)]
pub struct MaterializePresetRequest {
    pub machine_id: String,
    pub material_id: String,
    pub cutter_diameter_mm: f64,
    pub cutter_flutes: u32,
    pub stickout_mm: f64,
}

/// Outcome of [`run_materialize_derived_preset_persistence`].
#[derive(Debug, Clone)]
pub struct MaterializePresetOutcome {
    pub machine_max_rpm: f64,
    pub saved_preset_id: String,
    pub reloaded_op_preset_id: Option<String>,
    pub reloaded_preset: CuttingPreset,
    pub match_quality_after_reload: PresetMatchQuality,
    pub summary_after_reload: ProjectPresetMatchSummary,
}

/// Request parameters for verifying Global Tool Library cross-machine availability and
/// machine-preferred prioritization.
#[derive(Debug, Clone)]
pub struct GlobalToolCatalogRequest {
    pub source_machine_id: String,
    pub target_machine_id: String,
    pub custom_tool_id: String,
    pub custom_tool_number: u32,
    pub custom_tool_diameter_mm: f64,
    pub custom_tool_flutes: u32,
}

/// Outcome of [`run_global_tool_cross_machine_availability`].
#[derive(Debug, Clone)]
pub struct GlobalToolCatalogOutcome {
    pub source_preferred_count: usize,
    pub source_total_count: usize,
    pub custom_tool_present_on_source: bool,
    pub custom_tool_preferred_on_source: bool,
    pub foreign_builtin_tool_id: String,
    pub foreign_builtin_present_on_source: bool,
    pub foreign_builtin_preferred_on_source: bool,
    pub assigned_foreign_tool_id_on_source: Option<String>,
    pub assigned_custom_tool_id_on_source: Option<String>,
    pub target_preferred_count: usize,
    pub foreign_builtin_preferred_on_target: bool,
    pub custom_tool_present_on_target: bool,
    pub assigned_custom_tool_id_after_switch: Option<String>,
}

/// Executes the ATC workpiece material auto-match, manual override preservation, Undo/rollback,
/// and document-level selective preset update workflow.
pub(crate) fn run_material_preset_workflow(
    driver: &mut dyn BddDriver,
    manual_rpm_override: f64,
    expected_doc_rpm: f64,
    expected_doc_feed: f64,
) -> Result<MaterialWorkflowOutcome, StepError> {
    // 1. Create Carvera ATC project with Al 6063-T5 and add standard + adaptive ops.
    let mut project = driver.create_project_and_add_ops_for_material(
        CARVERA_MACHINE_ID,
        ALUMINUM_6063_T5_ID,
        &[OperationKind::Pocket2D, OperationKind::Adaptive3D],
    )?;
    let effective_initial_material_id = project.effective_workpiece_material().id.clone();
    let op0_initial_preset = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    let op1_initial_preset = project
        .setups
        .first()
        .and_then(|s| s.operations.get(1))
        .and_then(|o| o.preset_id.clone());

    if let Some(op0) = project
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op0.feed_overrides.spindle_rpm = Some(manual_rpm_override);
    }

    // 2. Switch material to 6061-T6, apply matching presets, verify override preserved, then Undo.
    let pre_apply = project.clone();
    let _ = driver.apply_workpiece_material_presets(&mut project, ALUMINUM_6061_T6_ID, true)?;
    let op0_preset_after_apply = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());
    let op0_rpm_after_apply = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.feed_overrides.spindle_rpm);

    let _ = driver.undo_last_project_edit(&mut project, &pre_apply)?;
    let op0_preset_after_undo = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());

    // 3. Document-level selective matching (1 unmatched op with overrides + 1 already-matched op).
    let mut doc =
        build_extrusion_bracket_preset_project(expected_doc_rpm, expected_doc_feed, true)?;
    let doc_unmatched_before = doc.count_operations_needing_preset_match();
    let doc_updated_count =
        driver.apply_workpiece_material_presets(&mut doc, ALUMINUM_6063_T5_ID, true)?;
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

    Ok(MaterialWorkflowOutcome {
        effective_initial_material_id,
        op0_initial_preset,
        op1_initial_preset,
        op0_preset_after_apply,
        op0_rpm_after_apply,
        op0_preset_after_undo,
        doc_unmatched_before,
        doc_updated_count,
        doc_op0_preset_after: doc_op0.preset_id.clone(),
        doc_op0_rpm_after: doc_op0.feed_overrides.spindle_rpm,
        doc_op0_feed_after: doc_op0.feed_overrides.cutting_feed_mm_min,
        doc_op0_status_after: doc_op0.runtime_status.clone(),
        doc_op1_status_after: doc_op1.runtime_status.clone(),
        doc_unmatched_after,
    })
}

/// Executes Scenario 1 of `global_tools_and_derived_presets.feature`: mismatch detection,
/// Machinability Advisor warning, physics-derived preset upgrade, manual override preservation,
/// and Undo/rollback.
pub(crate) fn run_derived_preset_mismatch_upgrade(
    driver: &mut dyn BddDriver,
    req: &DerivedPresetMismatchRequest,
) -> Result<DerivedPresetMismatchOutcome, StepError> {
    let machine = lookup_builtin_machine(&req.machine_id)?;
    let init_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        &req.initial_material_id,
    )));
    let uncovered_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        &req.uncovered_material_id,
    )));

    let mut cutter = presetless_flat_endmill(
        "bdd_custom_cutter",
        42,
        "BDD Custom Flat Endmill",
        req.cutter_diameter_mm,
        req.cutter_flutes,
        req.stickout_mm,
    );
    let mut init_preset =
        derive_preset_for_material(&cutter, &init_mat, Some(machine.spindle.max_rpm));
    let initial_preset_id = "bdd_init_preset".to_string();
    init_preset.id = initial_preset_id.clone();
    cutter.presets.push(init_preset);

    let mut op = pocket_op("op_pocket", "Pocket 1", cutter.id.clone());
    op.preset_id = Some(initial_preset_id.clone());
    op.feed_overrides.spindle_rpm = Some(req.manual_rpm_override);

    let mut project = ProjectBuilder::new("Derived Preset Mismatch")
        .machine_id(machine.id.clone())
        .builtin_material(&req.initial_material_id)
        .with_tool(&cutter)
        .with_operation(op)
        .build();

    // 1. Switch to uncovered material WITHOUT applying presets yet.
    let _ =
        driver.apply_workpiece_material_presets(&mut project, &req.uncovered_material_id, false)?;
    let summary_before_apply = project.preset_match_summary();

    // 2. Inspect Machinability Advisor before applying presets.
    let advisor_before = driver.check_machinability_advisor(&project, &machine)?;
    let mismatch_finding = advisor_before
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| {
            o.findings
                .iter()
                .find(|f| f.kind == MachinabilityCheckKind::PresetMaterialMismatch)
        });
    let advisor_mismatch_warning_before =
        mismatch_finding.is_some_and(|f| f.severity == MachinabilitySeverity::Warning);
    let advisor_suggested_preset_id =
        mismatch_finding.and_then(|f| match f.suggested_fix.as_ref() {
            Some(MachinabilityFix::SetPresetId { preset_id, .. }) => Some(preset_id.clone()),
            _ => None,
        });

    // 3. Apply matching presets and immediately exercise Undo before running advisor_after so
    //    stateful drivers (InProcess/GUI) preserve the exact Undo frame.
    let pre_apply = project.clone();
    let updated_count =
        driver.apply_workpiece_material_presets(&mut project, &req.uncovered_material_id, true)?;
    let applied_project = project.clone();

    let _ = driver.undo_last_project_edit(&mut project, &pre_apply)?;
    let preset_id_after_undo = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .and_then(|o| o.preset_id.clone());

    // 4. Inspect applied project summary, advisor clearance, manual override, and derived params.
    let summary_after_apply = applied_project.preset_match_summary();
    let advisor_after = driver.check_machinability_advisor(&applied_project, &machine)?;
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
    let preset_id_after_apply = op_after.preset_id.clone();
    let manual_rpm_override_preserved = op_after.feed_overrides.spindle_rpm;
    let effective_params_with_override = op_after.effective_cutting_params_with_material(
        &cutter,
        &uncovered_mat,
        Some(machine.spindle.max_rpm),
    );
    let derived_preset_for_uncovered =
        derive_preset_for_material(&cutter, &uncovered_mat, Some(machine.spindle.max_rpm));

    Ok(DerivedPresetMismatchOutcome {
        initial_preset_id,
        machine_max_rpm: machine.spindle.max_rpm,
        summary_before_apply,
        advisor_mismatch_warning_before,
        advisor_suggested_preset_id,
        updated_count,
        preset_id_after_apply,
        summary_after_apply,
        advisor_mismatch_warning_after,
        manual_rpm_override_preserved,
        effective_params_with_override,
        derived_preset_for_uncovered,
        preset_id_after_undo,
    })
}

/// Executes Scenario 2 of `global_tools_and_derived_presets.feature`: materializing a physics-
/// derived preset onto a project tool with canonical `material_id` and verifying `.chip.toml`
/// save/reload persistence.
pub(crate) fn run_materialize_derived_preset_persistence(
    driver: &mut dyn BddDriver,
    req: &MaterializePresetRequest,
) -> Result<MaterializePresetOutcome, StepError> {
    let machine = lookup_builtin_machine(&req.machine_id)?;
    let cutter = presetless_flat_endmill(
        "bdd_custom_no_preset_cutter",
        55,
        "BDD Presetless Endmill",
        req.cutter_diameter_mm,
        req.cutter_flutes,
        req.stickout_mm,
    );

    let mut op = pocket_op("op_mat", "Pocket 1", cutter.id.clone());
    op.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    let mut project = ProjectBuilder::new("Materialize Derived Preset")
        .machine_id(machine.id.clone())
        .builtin_material(&req.material_id)
        .with_tool(&cutter)
        .with_operation(op)
        .build();

    let saved_preset_id =
        driver.materialize_derived_preset(&mut project, 0, 0, Some(machine.spindle.max_rpm))?;
    let reloaded = driver.save_and_reload_project(&project)?;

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

/// Executes Scenario 3 of `global_tools_and_derived_presets.feature`: Global Tool Library
/// machine-preferred prioritization and cross-machine tool assignment.
pub(crate) fn run_global_tool_cross_machine_availability(
    driver: &mut dyn BddDriver,
    req: &GlobalToolCatalogRequest,
) -> Result<GlobalToolCatalogOutcome, StepError> {
    let mut pool = TempWorkspacePool::default();
    let cfg_dir = pool.alloc_dir("bdd_global_tools")?;

    let custom_tool = flat_endmill(
        &req.custom_tool_id,
        req.custom_tool_number,
        req.custom_tool_diameter_mm,
    )
    .name(format!("Custom Global Flat {}", req.custom_tool_number))
    .vendor("Shop Custom")
    .flutes(req.custom_tool_flutes)
    .flute_length(14.0)
    .stickout(20.0)
    .overall_length(50.0)
    .without_presets()
    .build();

    let views = driver.register_and_list_global_tools(
        &cfg_dir,
        &custom_tool,
        &[&req.source_machine_id, &req.target_machine_id],
    )?;
    if views.len() != 2 {
        return Err(StepError::Execution(format!(
            "expected 2 global tool catalog views, got {}",
            views.len()
        )));
    }
    let source_view = &views[0];
    let target_view = &views[1];

    let custom_on_source = source_view
        .entries
        .iter()
        .find(|e| e.id == req.custom_tool_id && e.is_user);
    let custom_tool_present_on_source = custom_on_source.is_some();
    let custom_tool_preferred_on_source = custom_on_source.is_some_and(|e| e.is_preferred);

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
    let foreign_builtin_tool_id = foreign_entry.id.clone();
    let foreign_on_source = source_view
        .entries
        .iter()
        .find(|e| e.id == foreign_builtin_tool_id);
    let foreign_builtin_present_on_source = foreign_on_source.is_some();
    let foreign_builtin_preferred_on_source = foreign_on_source.is_some_and(|e| e.is_preferred);

    let mut project = ProjectBuilder::new("Global Tool Library")
        .machine_id(req.source_machine_id.clone())
        .build();
    let assigned_foreign_tool_id_on_source = driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        None,
        OperationKind::Pocket2D,
        "op_foreign",
        &foreign_builtin_tool_id,
    )?;
    let assigned_custom_tool_id_on_source = driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        None,
        OperationKind::Contour2D,
        "op_custom",
        &req.custom_tool_id,
    )?;
    let assigned_custom_tool_id_after_switch = driver.assign_global_tool_to_new_op(
        &mut project,
        &cfg_dir,
        &custom_tool,
        Some(&req.target_machine_id),
        OperationKind::Pocket2D,
        "op_after_switch",
        &req.custom_tool_id,
    )?;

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
        custom_tool_present_on_source,
        custom_tool_preferred_on_source,
        foreign_builtin_tool_id,
        foreign_builtin_present_on_source,
        foreign_builtin_preferred_on_source,
        assigned_foreign_tool_id_on_source,
        assigned_custom_tool_id_on_source,
        target_preferred_count: target_view.preferred_count,
        foreign_builtin_preferred_on_target,
        custom_tool_present_on_target,
        assigned_custom_tool_id_after_switch,
    })
}

fn lookup_builtin_machine(machine_id: &str) -> Result<chip_machines::MachineDefinition, StepError> {
    builtin_machine_definitions()
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(machine_id))
        .ok_or_else(|| StepError::Execution(format!("unknown machine '{machine_id}'")))
}
