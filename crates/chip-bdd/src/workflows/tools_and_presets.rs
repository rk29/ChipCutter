//! Driver-agnostic workpiece material preset, physics-derived preset, and Global Tool Library
//! project/tool builders and typed request/outcome contracts shared by composable BDD steps.

use chip_cam::EffectiveCuttingParams;
use chip_machines::{MachineDefinition, builtin_machine_definitions};
use chip_project::{ProjectDocument, ProjectPresetMatchSummary};
use chip_tools::{
    AUTO_MATERIAL_PRESET_ID, CuttingPreset, PresetMatchQuality, ProjectMaterialSelection, Tool,
    derive_preset_for_material, resolve_workpiece_material,
};

use crate::{
    builders::{
        project::{ProjectBuilder, pocket_op},
        tools::{flat_endmill, presetless_flat_endmill},
    },
    registry::StepError,
};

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

/// Captured metrics for mismatch detection, derived preset upgrade, override preservation, and Undo.
#[allow(dead_code)]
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

/// Captured metrics for materialized derived preset persistence after `.chip.toml` save/reload.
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

/// Captured metrics for Global Tool Library prioritization and cross-machine availability.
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

/// Looks up a built-in [`MachineDefinition`] by case-insensitive ID.
pub(crate) fn lookup_builtin_machine(machine_id: &str) -> Result<MachineDefinition, StepError> {
    builtin_machine_definitions()
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(machine_id))
        .ok_or_else(|| StepError::Execution(format!("unknown machine '{machine_id}'")))
}

/// Builds the mismatch scenario project, machine, cutter, and initial authored preset ID.
pub(crate) fn build_derived_mismatch_project(
    req: &DerivedPresetMismatchRequest,
) -> Result<(ProjectDocument, MachineDefinition, Tool, String), StepError> {
    let machine = lookup_builtin_machine(&req.machine_id)?;
    let init_mat = resolve_workpiece_material(Some(&ProjectMaterialSelection::builtin(
        &req.initial_material_id,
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

    let project = ProjectBuilder::new("Derived Preset Mismatch")
        .machine_id(machine.id.clone())
        .builtin_material(&req.initial_material_id)
        .with_tool(&cutter)
        .with_operation(op)
        .build();

    Ok((project, machine, cutter, initial_preset_id))
}

/// Builds a project with an operation using a presetless cutter in automatic derived-preset mode.
pub(crate) fn build_materialize_derived_preset_project(
    req: &MaterializePresetRequest,
) -> Result<(ProjectDocument, MachineDefinition, Tool), StepError> {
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
    let project = ProjectBuilder::new("Materialize Derived Preset")
        .machine_id(machine.id.clone())
        .builtin_material(&req.material_id)
        .with_tool(&cutter)
        .with_operation(op)
        .build();

    Ok((project, machine, cutter))
}

/// Builds the custom shop global cutter for cross-machine availability scenarios.
pub(crate) fn build_custom_global_tool(req: &GlobalToolCatalogRequest) -> Tool {
    flat_endmill(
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
    .build()
}
