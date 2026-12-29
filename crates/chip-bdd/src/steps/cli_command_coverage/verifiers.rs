//! Pure read-only verifiers for CLI remediation R2 outcomes.

use crate::{
    driver::cli_command_coverage_types::*,
    registry::StepError,
    steps::params::{
        CliOpStrategyFamily, CliProfileDomain, CliStockMode, CliTransformScope,
        WorkholdingFixtureKind, WorkholdingWizardKind,
    },
};

// ── Pure Read-Only Single-Scenario Verifiers (public for negative tests) ─────────────────────────

pub fn verify_r2_reject_batch(out: &CliR2RejectBatchOutcome) -> Result<(), StepError> {
    if out.expected_count == 0
        || out.rejected_count != out.expected_count
        || !out.all_messages_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI rejection batch failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_primitives(out: &CliR2SketchPrimitivesOutcome) -> Result<(), StepError> {
    if out.sketch_id.is_empty()
        || !out.json_valid
        || out.entity_count < 3
        || out.region_count < 1
        || out.hole_count < 4
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch primitives check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_sketch_edit(out: &CliR2SketchEditOutcome) -> Result<(), StepError> {
    if out.moved_entity_id != "e_rect_1"
        || !out.construction_toggled
        || out.removed_entity_id != "e_rect_1"
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch edit check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_extract(out: &CliR2SketchExtractOutcome) -> Result<(), StepError> {
    if !out.aligned || out.extracted_feature_count == 0 || !out.human_output_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI sketch extract check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sketch_misaligned(out: &CliR2SketchMisalignedOutcome) -> Result<(), StepError> {
    if !out.exited_nonzero
        || out.aligned_flag != Some(false)
        || out.error_kind != "sketch_not_aligned_with_setup_z"
        || !out.human_failed
    {
        return Err(StepError::Assertion(format!(
            "CLI sketch misaligned check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_tools_project_edit(out: &CliR2ToolsProjectEditOutcome) -> Result<(), StepError> {
    if out.added_tool_ids.len() < 2
        || out.edited_tool_id != "t_flat_r2"
        || (out.persisted_diameter_mm - 7.5).abs() > 1e-6
        || out.persisted_flutes != 4
        || !out.inspect_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI tools project edit check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_tools_global_crud(out: &CliR2ToolsGlobalCrudOutcome) -> Result<(), StepError> {
    if out.preferred_count == 0
        || !out.duplicate_succeeded
        || !out.remove_succeeded
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI tools global CRUD check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_presets_crud(out: &CliR2PresetsCrudOutcome) -> Result<(), StepError> {
    if out.manual_preset_id != "al_manual_sfm"
        || out.derived_preset_id != "al_derived_ovr"
        || !out.overwrite_succeeded
        || out.deleted_preset_id != "al_derived_ovr"
    {
        return Err(StepError::Assertion(format!(
            "CLI presets CRUD check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_calc_thinning(out: &CliR2CalcThinningOutcome) -> Result<(), StepError> {
    if out.narrow_rpm <= 9000.0
        || out.narrow_feed_mm_min <= 800.0
        || !out.narrow_thinning_active
        || out.narrow_multiplier <= 1.05
        || out.wide_thinning_active
        || (out.wide_multiplier - 1.0).abs() > 1e-6
    {
        return Err(StepError::Assertion(format!(
            "CLI calc radial chip thinning check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_match_preset(out: &CliR2MatchPresetOutcome) -> Result<(), StepError> {
    if !out.human_match_non_empty || !out.resolved_preset_present {
        return Err(StepError::Assertion(format!(
            "CLI match-preset check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_fusion_import(out: &CliR2FusionImportOutcome) -> Result<(), StepError> {
    if out.imported_tool_count != 2 || out.imported_preset_count != 2 || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI Fusion import check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_single_stock_mode(
    rec: &CliR2StockModeRecord,
    mode: CliStockMode,
) -> Result<(), StepError> {
    if rec.mode != mode.as_str()
        || !rec.configured_ok
        || !rec.persisted_kind_matches
        || !rec.human_and_json_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI stock mode '{}' check failed: {rec:?}",
            mode.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_wcs_pin_align(out: &CliR2WcsPinAlignOutcome) -> Result<(), StepError> {
    if out.setup_id.is_empty()
        || !out.probed_pin_datum_present
        || !out.alignment_updated
        || !out.human_output_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI WCS pin/align check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_carryover(out: &CliR2CarryoverOutcome) -> Result<(), StepError> {
    if !out.link_succeeded || !out.clear_succeeded || !out.carryover_cleared_in_project {
        return Err(StepError::Assertion(format!(
            "CLI carryover link/clear check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_rotary_post_bodies(out: &CliR2RotaryBodiesPart) -> Result<(), StepError> {
    if out.rotary_modes_verified < 2
        || !out.set_post_human_and_json_ok
        || !out.target_bodies_set_and_cleared_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI rotary/post/target-bodies check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_single_transform_scope(
    rec: &CliR2TransformScopeRecord,
    scope: CliTransformScope,
) -> Result<(), StepError> {
    if rec.scope != scope.as_str()
        || !rec.applied_ok
        || !rec.persisted_matches
        || !rec.human_or_json_ok
    {
        return Err(StepError::Assertion(format!(
            "CLI transform scope '{}' check failed: {rec:?}",
            scope.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_op_family(
    out: &CliR2OpFamilyOutcome,
    family: CliOpStrategyFamily,
) -> Result<(), StepError> {
    if out.family != family.as_str()
        || !out.strategy_added
        || out.op_id.is_empty()
        || out.edit_json_id != out.op_id
    {
        return Err(StepError::Assertion(format!(
            "CLI operation strategy family '{}' check failed: {out:?}",
            family.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_op_select(out: &CliR2OpSelectOutcome) -> Result<(), StepError> {
    if !out.cad_selection_succeeded || !out.sketch_selection_succeeded || !out.selection_persisted {
        return Err(StepError::Assertion(format!(
            "CLI operation select check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_op_lifecycle(out: &CliR2OpLifecycleOutcome) -> Result<(), StepError> {
    if !out.suppress_succeeded
        || !out.duplicate_succeeded
        || !out.reorder_succeeded
        || !out.remove_succeeded
        || !out.duplicate_removed_in_project
    {
        return Err(StepError::Assertion(format!(
            "CLI operation lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_workholding_fixture(
    out: &CliR2FixtureKindOutcome,
    fixture: WorkholdingFixtureKind,
) -> Result<(), StepError> {
    if out.kind != fixture.as_str()
        || out.fixture_id.is_empty()
        || !out.listed_in_setup
        || out.removed_id != out.fixture_id
    {
        return Err(StepError::Assertion(format!(
            "CLI parametric workholding '{}' check failed: {out:?}",
            fixture.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_plate(out: &CliR2PlateAssemblyOutcome) -> Result<(), StepError> {
    if out.fixture_id.is_empty() || out.pin_id.is_empty() || out.clamp_id.is_empty() {
        return Err(StepError::Assertion(format!(
            "CLI fixture plate assembly check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_wizard(
    out: &CliR2WizardOutcome,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    if out.wizard != wizard.as_str() {
        return Err(StepError::Assertion(format!(
            "CLI workholding wizard mismatch: expected {}, got {}",
            wizard.as_str(),
            out.wizard
        )));
    }
    match wizard {
        WorkholdingWizardKind::FlipJig => {
            if out.pin_count != 4 {
                return Err(StepError::Assertion(format!(
                    "CLI flip-jig expected 4 pins: {out:?}"
                )));
            }
        }
        WorkholdingWizardKind::FixturePlate => {
            if out.setup2_id.is_empty() {
                return Err(StepError::Assertion(format!(
                    "CLI plate-flip missing setup2_id: {out:?}"
                )));
            }
        }
        WorkholdingWizardKind::SoftJaw => {
            if out.fixed_jaw_triangles == 0 || !out.stl_files_exist {
                return Err(StepError::Assertion(format!(
                    "CLI soft-jaws missing jaw STL output: {out:?}"
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_project_lifecycle(out: &CliR2ProjectLifecycleOutcome) -> Result<(), StepError> {
    if !out.pure_2d || out.material_id != "aluminum-6061-t6" || out.schema_version < 1 {
        return Err(StepError::Assertion(format!(
            "CLI project lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_machine_swap(out: &CliR2MachineSwapOutcome) -> Result<(), StepError> {
    if !out.dry_run_human_non_empty || out.target_machine_id != "generic" {
        return Err(StepError::Assertion(format!(
            "CLI machine swap check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_keepout_lifecycle(out: &CliR2KeepoutLifecycleOutcome) -> Result<(), StepError> {
    if out.created_keepout_id != "ko_box_1"
        || out.applied_setup_id.is_empty()
        || out.removed_keepout_id != "ko_box_1"
    {
        return Err(StepError::Assertion(format!(
            "CLI keep-out lifecycle check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_profile_round_trip(
    out: &CliR2ProfileRoundTripOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str()
        || out.clone_action != "clone"
        || out.edit_action != "edit"
        || out.export_action != "export"
        || out.delete_action != "delete"
        || out.import_action != "import"
    {
        return Err(StepError::Assertion(format!(
            "CLI profile round-trip '{}' check failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_profile_builtin_reject(
    out: &CliR2ProfileBuiltinRejectOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str() || !out.edit_rejected || !out.delete_rejected {
        return Err(StepError::Assertion(format!(
            "CLI built-in profile protection '{}' check failed: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_filtered_generate_cl(out: &CliR2FilteredGenerateOutcome) -> Result<(), StepError> {
    if !out.passed || out.cl_schema_version != 1 || out.cl_operation_count == 0 {
        return Err(StepError::Assertion(format!(
            "CLI filtered generate CL-data check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_inspect_formats(out: &CliR2InspectFormatsOutcome) -> Result<(), StepError> {
    if out.step_kind != "step"
        || out.mesh_kind != "mesh"
        || out.vector_kind != "vector_2d"
        || !out.imperial_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI inspect formats check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_inspect_single_format(
    out: &CliR2InspectFormatsOutcome,
    format: crate::steps::params::CliInspectFormatKind,
) -> Result<(), StepError> {
    let expected = format.expected_json_kind();
    if out.inspected_kind != expected || !out.imperial_human_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI inspect format expected '{expected}' (imperial ok={}), got {out:?}",
            out.imperial_human_non_empty
        )));
    }
    Ok(())
}

pub fn verify_r2_tools_project_edit_flat(
    out: &CliR2ToolsProjectEditOutcome,
    expected_dia_mm: f64,
    expected_flutes: u32,
) -> Result<(), StepError> {
    if out.edited_tool_id != "t_flat_r2"
        || (out.persisted_diameter_mm - expected_dia_mm).abs() > 1e-2
        || out.persisted_flutes != expected_flutes
        || !out.inspect_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI tools project edit expected dia={expected_dia_mm:.3} flutes={expected_flutes}, got {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_preset_overwritten_rpm(
    out: &CliR2PresetsCrudOutcome,
    expected_rpm: f64,
) -> Result<(), StepError> {
    if !out.overwrite_succeeded || (out.persisted_rpm - expected_rpm).abs() > 1.0 {
        return Err(StepError::Assertion(format!(
            "CLI overwritten preset RPM mismatch (expected {expected_rpm:.1}): {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_keepout_clearance(
    out: &CliR2KeepoutLifecycleOutcome,
    expected_radial_mm: f64,
) -> Result<(), StepError> {
    if (out.radial_clearance_mm - expected_radial_mm).abs() > 1e-2 {
        return Err(StepError::Assertion(format!(
            "CLI keepout radial clearance {:.3} != expected {:.3}",
            out.radial_clearance_mm, expected_radial_mm
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_advisor_fix(out: &CliR2AdvisorFixOutcome) -> Result<(), StepError> {
    if !out.strict_check_failed || !out.strict_human_non_empty || out.applied_fix_count == 0 {
        return Err(StepError::Assertion(format!(
            "CLI advisor check/fix failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_reach(out: &CliR2ReachOutcome) -> Result<(), StepError> {
    if out.setup_id.is_empty() || out.tool_diameter_mm <= 0.0 || !out.oversized_tool_human_non_empty
    {
        return Err(StepError::Assertion(format!(
            "CLI reach analysis check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_verify_gcode_positive(
    out: &CliR2VerifyGcodePositiveOutcome,
) -> Result<(), StepError> {
    if !out.bounds_passed || !out.cyl_passed || !out.stl_exported {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode positive check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_verify_gcode_crash(out: &CliR2VerifyGcodeCrashOutcome) -> Result<(), StepError> {
    if !out.exited_nonzero || !out.human_output_non_empty {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode strict crash check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_validate_pass(out: &CliR2ValidatePassOutcome) -> Result<(), StepError> {
    if !out.human_passed_banner
        || !out.human_physics_section
        || !out.json_passed
        || !out.json_physics_present
    {
        return Err(StepError::Assertion(format!(
            "CLI validate physics pass check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_simulate_metrology(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if out.tridexel_ray_hits == 0
        || out.heightmap_ray_hits == 0
        || !out.smooth_preview_present
        || !out.surface_finish_present
        || !out.stock_stl_exists
    {
        return Err(StepError::Assertion(format!(
            "CLI simulate metrology check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sim_tridexel_probes(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if out.tridexel_ray_hits == 0 {
        return Err(StepError::Assertion(format!(
            "CLI tri-dexel simulation reported 0 hit ray probes: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sim_heightmap_probes(
    out: &CliR2SimulateMetrologyOutcome,
) -> Result<(), StepError> {
    if out.heightmap_ray_hits == 0 {
        return Err(StepError::Assertion(format!(
            "CLI heightmap simulation reported 0 hit ray probes: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sim_smooth_preview(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if !out.smooth_preview_present {
        return Err(StepError::Assertion(format!(
            "CLI simulation missing smooth preview metrics: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sim_surface_finish(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if !out.surface_finish_present {
        return Err(StepError::Assertion(format!(
            "CLI simulation missing surface finish metrics: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_sim_stock_stl(out: &CliR2SimulateMetrologyOutcome) -> Result<(), StepError> {
    if !out.stock_stl_exists {
        return Err(StepError::Assertion(format!(
            "CLI simulation did not export final stock STL: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_carryover_build(out: &CliR2CarryoverBuildOutcome) -> Result<(), StepError> {
    if !out.build_succeeded_banner || out.summary_file_count < 2 {
        return Err(StepError::Assertion(format!(
            "CLI carryover build check failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_reload_step(out: &CliR2ReloadStepOutcome) -> Result<(), StepError> {
    if !out.human_banner_present || !out.json_passed {
        return Err(StepError::Assertion(format!(
            "CLI reload-step check failed: {out:?}"
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_r2_bundle_round_trip(out: &CliR2BundleRoundTripOutcome) -> Result<(), StepError> {
    if !out.pack_banner_present
        || !out.unpack_banner_present
        || out.expected_setup_count == 0
        || out.unpacked_setup_count != out.expected_setup_count
    {
        return Err(StepError::Assertion(format!(
            "CLI bundle round-trip check failed: {out:?}"
        )));
    }
    Ok(())
}

// ── Single-Action Current-State Focused Verifiers ────────────────────────────────────────────────

pub fn verify_r2_carryover_linked(out: &CliR2CarryoverOutcome) -> Result<(), StepError> {
    if !out.link_succeeded || !out.carryover_linked_to_setup0 {
        return Err(StepError::Assertion(format!(
            "CLI carryover link failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_carryover_cleared(out: &CliR2CarryoverOutcome) -> Result<(), StepError> {
    if !out.clear_succeeded || !out.carryover_cleared_in_project {
        return Err(StepError::Assertion(format!(
            "CLI carryover clear failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_fixture_added(
    out: &CliR2FixtureKindOutcome,
    fixture: WorkholdingFixtureKind,
) -> Result<(), StepError> {
    if out.kind != fixture.as_str() || out.fixture_id.is_empty() || !out.listed_in_setup {
        return Err(StepError::Assertion(format!(
            "CLI workholding add '{}' failed: {out:?}",
            fixture.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_workholding_fixture_removed(
    out: &CliR2FixtureKindOutcome,
    fixture: WorkholdingFixtureKind,
) -> Result<(), StepError> {
    if out.kind != fixture.as_str() || out.removed_id.is_empty() || out.remaining_fixture_count != 0
    {
        return Err(StepError::Assertion(format!(
            "CLI workholding remove '{}' failed: {out:?}",
            fixture.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_tools_global_added(out: &CliR2ToolsGlobalCrudOutcome) -> Result<(), StepError> {
    if !out.tool_listed {
        return Err(StepError::Assertion(format!(
            "CLI global tool add not listed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_tools_global_removed(out: &CliR2ToolsGlobalCrudOutcome) -> Result<(), StepError> {
    if !out.remove_succeeded || !out.tool_absent {
        return Err(StepError::Assertion(format!(
            "CLI global tool remove failed: {out:?}"
        )));
    }
    Ok(())
}

pub fn verify_r2_profile_listed(
    out: &CliR2ProfileRoundTripOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str() || !out.profile_listed {
        return Err(StepError::Assertion(format!(
            "CLI profile '{}' not listed in catalog: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

pub fn verify_r2_profile_absent(
    out: &CliR2ProfileRoundTripOutcome,
    domain: CliProfileDomain,
) -> Result<(), StepError> {
    if out.domain != domain.as_str() || !out.profile_absent {
        return Err(StepError::Assertion(format!(
            "CLI profile '{}' still present after deletion: {out:?}",
            domain.as_str()
        )));
    }
    Ok(())
}

// ── Legacy Aggregate Verifiers (retained for p45_r2_negative_tests compatibility) ────────────────

#[cfg(test)]
pub use legacy_verifiers::*;

#[cfg(test)]
mod legacy_verifiers {
    use super::*;

    pub fn verify_r2_sketch_authoring(cap: &CliR2SketchAuthoringCapture) -> Result<(), StepError> {
        let layers = cap.layers.as_ref().ok_or_else(|| {
            StepError::Assertion("missing sketch layer creation capture".to_string())
        })?;
        if layers.setup_xy_sketch_id.is_empty()
            || layers.planar_face_sketch_id.is_empty()
            || layers.plane_refs_created < 4
            || !layers.human_output_non_empty
            || !layers.json_output_valid
        {
            return Err(StepError::Assertion(format!(
                "sketch layer creation incomplete: {layers:?}"
            )));
        }
        let ents = cap
            .entities
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing sketch entities capture".to_string()))?;
        for required in [
            "rectangle",
            "circle",
            "slot",
            "polygon",
            "polyline",
            "bolt-circle",
            "text",
        ] {
            if !ents.added_entity_kinds.contains(required) {
                return Err(StepError::Assertion(format!(
                    "missing authored sketch entity kind '{required}'"
                )));
            }
        }
        if ents.entity_count < 7
            || ents.region_count == 0
            || ents.hole_count == 0
            || !ents.human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "sketch entities did not rebuild expected regions/holes: {ents:?}"
            )));
        }
        let edit = cap.edit_extract.as_ref().ok_or_else(|| {
            StepError::Assertion("missing sketch edit/inspect/extract capture".to_string())
        })?;
        if edit.moved_entity_kinds < 6
            || !edit.reordered_entity_ok
            || !edit.construction_toggled_ok
            || !edit.removed_entity_ok
            || !edit.rebuilt_single_and_all_ok
            || !edit.list_human_and_json_ok
            || !edit.inspect_human_and_json_ok
            || edit.extracted_feature_count == 0
            || !edit.extract_human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "sketch edit/inspect/extract incomplete: {edit:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_sketch_errors(cap: &CliR2SketchErrorsCapture) -> Result<(), StepError> {
        if cap.expected_error_cases < 8
            || cap.rejected_error_cases < cap.expected_error_cases
            || !cap.misaligned_json_flagged
            || !cap.misaligned_human_failed
            || !cap.all_messages_non_empty
        {
            return Err(StepError::Assertion(format!(
                "sketch validation/misalignment verification failed: {cap:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_tool_geometries(cap: &CliR2ToolGeometriesCapture) -> Result<(), StepError> {
        for kind in [
            "flat",
            "bull-nose",
            "ball",
            "chamfer",
            "drill",
            "face-mill",
            "thread-mill",
            "lollipop",
            "slot-mill",
            "dovetail",
        ] {
            if !cap.added_geometry_types.contains(kind) {
                return Err(StepError::Assertion(format!(
                    "missing cutter geometry type '{kind}' in CLI tool library test"
                )));
            }
        }
        if cap.edited_geometry_groups < 6
            || !cap.global_library_crud_ok
            || !cap.preferred_filter_ok
            || !cap.human_and_json_outputs_ok
            || !cap.invalid_type_rejected
            || !cap.duplicate_id_rejected
        {
            return Err(StepError::Assertion(format!(
                "tool geometry/global library check failed: {cap:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_presets_calc_fusion(
        cap: &CliR2PresetsCalcFusionCapture,
    ) -> Result<(), StepError> {
        let presets = cap
            .presets
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing presets capture".to_string()))?;
        if presets.manual_presets_saved < 2
            || presets.derived_presets_saved < 2
            || !presets.preset_overwritten_ok
            || !presets.preset_deleted_ok
            || !presets.human_and_json_ok
            || presets.rejected_invalid_cases < 6
        {
            return Err(StepError::Assertion(format!(
                "cutting preset workflow failed: {presets:?}"
            )));
        }
        let cmf = cap
            .calc_match_fusion
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing calc/match/fusion capture".to_string()))?;
        if !cmf.calc_sfm_chipload_ok
            || !cmf.calc_rpm_feed_ok
            || !cmf.calc_thinning_active_boosted
            || !cmf.calc_thinning_inactive_unity
            || !cmf.calc_human_and_json_ok
            || cmf.calc_errors_rejected < 5
            || !cmf.match_preset_project_and_global_ok
            || !cmf.match_preset_derived_fallback_ok
            || cmf.fusion_imported_tool_count == 0
            || cmf.fusion_imported_preset_count == 0
        {
            return Err(StepError::Assertion(format!(
                "speeds/feeds calc, match-preset, or Fusion import failed: {cmf:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_stock_wcs(cap: &CliR2StockWcsCapture) -> Result<(), StepError> {
        for expected in [
            "relative-box",
            "fixed-box",
            "relative-cylinder",
            "fixed-cylinder",
        ] {
            let rec = cap
                .stock_modes
                .iter()
                .find(|r| r.mode == expected)
                .ok_or_else(|| StepError::Assertion(format!("missing stock mode '{expected}'")))?;
            if !rec.configured_ok
                || !rec.persisted_kind_matches
                || !rec.human_and_json_ok
                || !rec.stock_transform_applied
            {
                return Err(StepError::Assertion(format!(
                    "stock mode '{expected}' check failed: {rec:?}"
                )));
            }
        }
        let wcs = cap
            .wcs_carryover
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing WCS/carryover capture".to_string()))?;
        if wcs.wcs_slots_verified < 6
            || wcs.box_anchors_verified < 6
            || wcs.feature_origins_verified < 5
            || !wcs.fixture_pin_origin_verified
            || wcs.orientation_modes_verified < 3
            || !wcs.carryover_set_and_cleared_ok
            || wcs.invalid_inputs_rejected < 5
            || !wcs.human_and_json_ok
        {
            return Err(StepError::Assertion(format!(
                "WCS/carryover verification failed: {wcs:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_rotary_pose_transform(
        cap: &CliR2RotaryPoseTransformCapture,
    ) -> Result<(), StepError> {
        let rb = cap.rotary_bodies.as_ref().ok_or_else(|| {
            StepError::Assertion("missing rotary/target-bodies capture".to_string())
        })?;
        if rb.rotary_modes_verified < 4
            || !rb.rotary_axes_and_unwinds_ok
            || !rb.set_post_human_and_json_ok
            || !rb.target_bodies_set_and_cleared_ok
            || rb.rotary_invalid_inputs_rejected < 5
        {
            return Err(StepError::Assertion(format!(
                "rotary/target-bodies check failed: {rb:?}"
            )));
        }
        for scope in ["project-model", "setup-pose", "part-placement"] {
            let rec = cap
                .transforms
                .iter()
                .find(|r| r.scope == scope)
                .ok_or_else(|| {
                    StepError::Assertion(format!("missing transform scope '{scope}'"))
                })?;
            if !rec.applied_ok || !rec.persisted_matches || !rec.human_or_json_ok {
                return Err(StepError::Assertion(format!(
                    "transform scope '{scope}' failed: {rec:?}"
                )));
            }
            if scope == "setup-pose" && !rec.non_rigid_setup_rejected {
                return Err(StepError::Assertion(
                    "non-rigid scaling on --setup transform-model was not rejected".to_string(),
                ));
            }
        }
        Ok(())
    }

    pub fn verify_r2_operations(cap: &CliR2OperationsCapture) -> Result<(), StepError> {
        let strats = cap
            .strategies
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing op strategies capture".to_string()))?;
        if strats.added_strategy_count < 19
            || !strats.heights_and_passes_verified
            || !strats.boundaries_and_tabs_verified
            || !strats.rest_and_feed_opt_verified
            || !strats.rotary_op_modes_verified
            || !strats.json_patches_and_overrides_cleared
            || strats.invalid_op_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "operation strategies check failed: {strats:?}"
            )));
        }
        let sel = cap.select_lifecycle.as_ref().ok_or_else(|| {
            StepError::Assertion("missing op select/lifecycle capture".to_string())
        })?;
        if !sel.cad_face_edge_hole_bound
            || sel.sketch_specs_bound < 5
            || !sel.list_and_inspect_human_json_ok
            || !sel.suppress_duplicate_reorder_remove_ok
            || sel.invalid_selection_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "operation select/lifecycle check failed: {sel:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_workholding_wizards(
        cap: &CliR2WorkholdingWizardsCapture,
    ) -> Result<(), StepError> {
        let param = cap.parametric.as_ref().ok_or_else(|| {
            StepError::Assertion("missing parametric workholding capture".to_string())
        })?;
        for kind in [
            "vise",
            "clamp",
            "spoilboard",
            "vblock",
            "parallels",
            "block-123",
            "rotary",
        ] {
            if !param.fixture_kinds_added.contains(kind) {
                return Err(StepError::Assertion(format!(
                    "missing parametric fixture kind '{kind}'"
                )));
            }
        }
        if !param.list_human_and_json_ok
            || !param.remove_human_and_json_ok
            || param.invalid_workholding_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "parametric workholding check failed: {param:?}"
            )));
        }
        let pw = cap
            .plate_wizards
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing plate/wizards capture".to_string()))?;
        if pw.plate_presets_verified < 5
            || !pw.pin_and_clamp_snapped_ok
            || !pw.flip_jig_wizard_ok
            || !pw.plate_flip_wizard_ok
            || !pw.soft_jaws_setup_and_stl_ok
            || !pw.human_and_json_ok
            || pw.invalid_plate_inputs_rejected < 5
        {
            return Err(StepError::Assertion(format!(
                "fixture plate / wizards check failed: {pw:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_project_keepout(cap: &CliR2ProjectKeepoutCapture) -> Result<(), StepError> {
        let proj = cap.project.as_ref().ok_or_else(|| {
            StepError::Assertion("missing project management capture".to_string())
        })?;
        if !proj.created_3d_and_pure_2d_ok
            || !proj.info_human_and_json_ok
            || !proj.set_properties_ok
            || !proj.swap_machine_dry_run_and_apply_ok
            || !proj.model_add_list_remove_ok
            || !proj.canonical_save_ok
            || proj.invalid_project_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "project management check failed: {proj:?}"
            )));
        }
        let ko = cap
            .keepout
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing keep-out capture".to_string()))?;
        if !ko.added_box_and_geom_keepouts
            || !ko.edited_and_cleared_ok
            || !ko.linked_unlinked_applied_ok
            || !ko.list_and_remove_human_json_ok
            || ko.invalid_keepout_inputs_rejected < 4
        {
            return Err(StepError::Assertion(format!(
                "keep-out management check failed: {ko:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_profiles(cap: &CliR2ProfilesCapture) -> Result<(), StepError> {
        for domain in ["post-processor", "machine-definition"] {
            let rec = cap
                .records
                .iter()
                .find(|r| r.domain == domain)
                .ok_or_else(|| {
                    StepError::Assertion(format!("missing profile record '{domain}'"))
                })?;
            if !rec.list_and_inspect_human_json_ok
                || !rec.cloned_ok
                || !rec.edited_all_fields_ok
                || !rec.exported_and_imported_ok
                || !rec.deleted_ok
                || !rec.builtin_edit_and_delete_rejected
                || rec.invalid_flag_inputs_rejected < 3
            {
                return Err(StepError::Assertion(format!(
                    "profile management check failed for '{domain}': {rec:?}"
                )));
            }
        }
        Ok(())
    }

    pub fn verify_r2_pipeline_verify(cap: &CliR2PipelineVerifyCapture) -> Result<(), StepError> {
        let gi = cap
            .gen_inspect
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing generate/inspect capture".to_string()))?;
        if !gi.filtered_generate_passed
            || !gi.emitted_cl_bundle_valid
            || !gi.suppressed_op_reported
            || gi.generate_filter_errors_rejected < 3
            || !gi.inspect_step_mesh_vector_ok
            || !gi.measure_faces_and_units_ok
        {
            return Err(StepError::Assertion(format!(
                "generate/inspect/measure check failed: {gi:?}"
            )));
        }
        let arv = cap.advisor_reach_verify.as_ref().ok_or_else(|| {
            StepError::Assertion("missing advisor/reach/verify-gcode capture".to_string())
        })?;
        if !arv.advisor_check_strict_failed_on_aggressive
            || arv.advisor_fix_applied_count == 0
            || !arv.advisor_fix_human_and_json_ok
            || !arv.reach_tool_op_default_ok
            || !arv.reach_human_and_json_ok
            || !arv.verify_gcode_box_bounds_cyl_ok
            || !arv.verify_gcode_tool_specs_and_lib_ok
            || !arv.verify_gcode_human_warnings_and_errors_ok
            || arv.invalid_pipeline_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "advisor/reach/verify-gcode check failed: {arv:?}"
            )));
        }
        Ok(())
    }

    pub fn verify_r2_validate_sim_bundle(
        cap: &CliR2ValidateSimBundleCapture,
    ) -> Result<(), StepError> {
        let vp = cap
            .validate_physics
            .as_ref()
            .ok_or_else(|| StepError::Assertion("missing validate/physics capture".to_string()))?;
        if !vp.human_generate_physics_ok
            || !vp.json_physics_ok
            || !vp.strict_physics_rejected_aggressive
            || !vp.invalid_project_validation_failed
        {
            return Err(StepError::Assertion(format!(
                "validate/physics check failed: {vp:?}"
            )));
        }
        let sb = cap.sim_build_reload_bundle.as_ref().ok_or_else(|| {
            StepError::Assertion("missing simulate/build/reload/bundle capture".to_string())
        })?;
        if !sb.tridexel_oblique_probe_and_human_metrics_ok
            || !sb.heightmap_oblique_probe_and_json_ok
            || !sb.initial_stock_from_part_ok
            || !sb.all_setups_carryover_human_ok
            || !sb.filtered_and_carryover_builds_ok
            || !sb.reload_step_inplace_human_and_json_ok
            || !sb.bundle_pack_and_unpack_ok
            || sb.invalid_sim_and_build_inputs_rejected < 6
        {
            return Err(StepError::Assertion(format!(
                "simulate/build/reload/bundle check failed: {sb:?}"
            )));
        }
        Ok(())
    }
}
