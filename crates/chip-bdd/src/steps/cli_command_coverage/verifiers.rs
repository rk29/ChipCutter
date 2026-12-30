//! Pure read-only verifiers for CLI remediation R2 outcomes.

use crate::{
    driver::cli_command_coverage_types::*,
    registry::StepError,
    steps::params::{
        CliCustomProfileAction, CliGlobalToolAction, CliInspectFormatKind, CliOpLifecycleAction,
        CliOpStrategyFamily, CliPipelineCommandAction, CliPresetCrudAction, CliProfileDomain,
        CliProjectKeepoutAction, CliSetupConfigAction, CliSimEngineKind, CliSketchEntityAction,
        CliStockMode, CliTransformScope, WorkholdingFixtureKind, WorkholdingWizardKind,
    },
};

// ── Pure Read-Only Single-Scenario Verifiers (public for negative tests) ─────────────────────────

define_capture_verifiers! {
    pub fn verify_r2_reject_batch(out: &CliR2RejectBatchOutcome) =>
        out.expected_count != 0
            && out.rejected_count == out.expected_count
            && out.all_messages_non_empty,
        "CLI rejection batch failed: {out:?}";
    pub fn verify_r2_sketch_primitives(out: &CliR2SketchPrimitivesOutcome) =>
        !out.sketch_id.is_empty()
            && out.json_valid
            && out.entity_count >= 3
            && out.region_count >= 1
            && out.hole_count >= 4,
        "CLI sketch primitives check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_sketch_edit(out: &CliR2SketchEditOutcome) =>
        out.moved_entity_id == "e_rect_1"
            && out.construction_toggled
            && out.removed_entity_id == "e_rect_1"
            && out.human_output_non_empty,
        "CLI sketch edit check failed: {out:?}";
    pub fn verify_r2_sketch_extract(out: &CliR2SketchExtractOutcome) =>
        out.aligned && out.extracted_feature_count != 0 && out.human_output_non_empty,
        "CLI sketch extract check failed: {out:?}";
    pub fn verify_r2_sketch_misaligned(out: &CliR2SketchMisalignedOutcome) =>
        out.exited_nonzero
            && out.aligned_flag == Some(false)
            && out.error_kind == "sketch_not_aligned_with_setup_z"
            && out.human_failed,
        "CLI sketch misaligned check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_tools_project_edit(out: &CliR2ToolsProjectEditOutcome) =>
        out.added_tool_ids.len() >= 2
            && out.edited_tool_id == "t_flat_r2"
            && (out.persisted_diameter_mm - 7.5).abs() <= 1e-6
            && out.persisted_flutes == 4
            && out.inspect_human_non_empty,
        "CLI tools project edit check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_tools_global_crud(out: &CliR2ToolsGlobalCrudOutcome) =>
        out.preferred_count != 0
            && out.duplicate_succeeded
            && out.remove_succeeded
            && out.human_output_non_empty,
        "CLI tools global CRUD check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_presets_crud(out: &CliR2PresetsCrudOutcome) =>
        out.manual_preset_id == "al_manual_sfm"
            && out.derived_preset_id == "al_derived_ovr"
            && out.overwrite_succeeded
            && out.deleted_preset_id == "al_derived_ovr",
        "CLI presets CRUD check failed: {out:?}";
    pub fn verify_r2_calc_thinning(out: &CliR2CalcThinningOutcome) =>
        out.narrow_rpm > 9000.0
            && out.narrow_feed_mm_min > 800.0
            && out.narrow_thinning_active
            && out.narrow_multiplier > 1.05
            && !out.wide_thinning_active
            && (out.wide_multiplier - 1.0).abs() <= 1e-6,
        "CLI calc radial chip thinning check failed: {out:?}";
    pub fn verify_r2_match_preset(out: &CliR2MatchPresetOutcome) =>
        out.human_match_non_empty && out.resolved_preset_present,
        "CLI match-preset check failed: {out:?}";
    pub fn verify_r2_fusion_import(out: &CliR2FusionImportOutcome) =>
        out.imported_tool_count == 2 && out.imported_preset_count == 2 && out.human_output_non_empty,
        "CLI Fusion import check failed: {out:?}";
    pub fn verify_r2_wcs_pin_align(out: &CliR2WcsPinAlignOutcome) =>
        !out.setup_id.is_empty()
            && out.probed_pin_datum_present
            && out.alignment_updated
            && out.human_output_non_empty,
        "CLI WCS pin/align check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_carryover(out: &CliR2CarryoverOutcome) =>
        out.link_succeeded && out.clear_succeeded && out.carryover_cleared_in_project,
        "CLI carryover link/clear check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_rotary_post_bodies(out: &CliR2RotaryBodiesPart) =>
        out.rotary_modes_verified >= 2
            && out.set_post_human_and_json_ok
            && out.target_bodies_set_and_cleared_ok,
        "CLI rotary/post/target-bodies check failed: {out:?}";
    pub fn verify_r2_op_select(out: &CliR2OpSelectOutcome) =>
        out.cad_selection_succeeded && out.sketch_selection_succeeded && out.selection_persisted,
        "CLI operation select check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_op_lifecycle(out: &CliR2OpLifecycleOutcome) =>
        out.suppress_succeeded
            && out.duplicate_succeeded
            && out.reorder_succeeded
            && out.remove_succeeded
            && out.duplicate_removed_in_project,
        "CLI operation lifecycle check failed: {out:?}";
    pub fn verify_r2_workholding_plate(out: &CliR2PlateAssemblyOutcome) =>
        !out.fixture_id.is_empty() && !out.pin_id.is_empty() && !out.clamp_id.is_empty(),
        "CLI fixture plate assembly check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_project_lifecycle(out: &CliR2ProjectLifecycleOutcome) =>
        out.pure_2d && out.material_id == "aluminum-6061-t6" && out.schema_version >= 1,
        "CLI project lifecycle check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_machine_swap(out: &CliR2MachineSwapOutcome) =>
        out.dry_run_human_non_empty && out.target_machine_id == "generic",
        "CLI machine swap check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_keepout_lifecycle(out: &CliR2KeepoutLifecycleOutcome) =>
        out.created_keepout_id == "ko_box_1"
            && !out.applied_setup_id.is_empty()
            && out.removed_keepout_id == "ko_box_1",
        "CLI keep-out lifecycle check failed: {out:?}";
    pub fn verify_r2_filtered_generate_cl(out: &CliR2FilteredGenerateOutcome) =>
        out.passed && out.cl_schema_version == 1 && out.cl_operation_count != 0,
        "CLI filtered generate CL-data check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_inspect_formats(out: &CliR2InspectFormatsOutcome) =>
        out.step_kind == "step"
            && out.mesh_kind == "mesh"
            && out.vector_kind == "vector_2d"
            && out.imperial_human_non_empty,
        "CLI inspect formats check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_advisor_fix(out: &CliR2AdvisorFixOutcome) =>
        out.strict_check_failed && out.strict_human_non_empty && out.applied_fix_count != 0,
        "CLI advisor check/fix failed: {out:?}";
    pub fn verify_r2_reach(out: &CliR2ReachOutcome) =>
        !out.setup_id.is_empty() && out.tool_diameter_mm > 0.0 && out.oversized_tool_human_non_empty,
        "CLI reach analysis check failed: {out:?}";
    pub fn verify_r2_verify_gcode_positive(out: &CliR2VerifyGcodePositiveOutcome) =>
        out.bounds_passed && out.cyl_passed && out.stl_exported,
        "CLI verify-gcode positive check failed: {out:?}";
    pub fn verify_r2_verify_gcode_crash(out: &CliR2VerifyGcodeCrashOutcome) =>
        out.exited_nonzero && out.human_output_non_empty,
        "CLI verify-gcode strict crash check failed: {out:?}";
    pub fn verify_r2_validate_pass(out: &CliR2ValidatePassOutcome) =>
        out.human_passed_banner
            && out.human_physics_section
            && out.json_passed
            && out.json_physics_present,
        "CLI validate physics pass check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_simulate_metrology(out: &CliR2SimulateMetrologyOutcome) =>
        out.tridexel_ray_hits != 0
            && out.heightmap_ray_hits != 0
            && out.smooth_preview_present
            && out.surface_finish_present
            && out.stock_stl_exists,
        "CLI simulate metrology check failed: {out:?}";
    pub fn verify_r2_sim_tridexel_probes(out: &CliR2SimulateMetrologyOutcome) =>
        out.tridexel_ray_hits != 0,
        "CLI tri-dexel simulation reported 0 hit ray probes: {out:?}";
    pub fn verify_r2_sim_heightmap_probes(out: &CliR2SimulateMetrologyOutcome) =>
        out.heightmap_ray_hits != 0,
        "CLI heightmap simulation reported 0 hit ray probes: {out:?}";
    pub fn verify_r2_sim_smooth_preview(out: &CliR2SimulateMetrologyOutcome) =>
        out.smooth_preview_present,
        "CLI simulation missing smooth preview metrics: {out:?}";
    pub fn verify_r2_sim_surface_finish(out: &CliR2SimulateMetrologyOutcome) =>
        out.surface_finish_present,
        "CLI simulation missing surface finish metrics: {out:?}";
    pub fn verify_r2_sim_stock_stl(out: &CliR2SimulateMetrologyOutcome) =>
        out.stock_stl_exists,
        "CLI simulation did not export final stock STL: {out:?}";
    pub fn verify_r2_carryover_build(out: &CliR2CarryoverBuildOutcome) =>
        out.build_succeeded_banner && out.summary_file_count >= 2,
        "CLI carryover build check failed: {out:?}";
    pub fn verify_r2_reload_step(out: &CliR2ReloadStepOutcome) =>
        out.human_banner_present && out.json_passed,
        "CLI reload-step check failed: {out:?}";
    #[cfg(test)]
    pub fn verify_r2_bundle_round_trip(out: &CliR2BundleRoundTripOutcome) =>
        out.pack_banner_present
            && out.unpack_banner_present
            && out.expected_setup_count != 0
            && out.unpacked_setup_count == out.expected_setup_count,
        "CLI bundle round-trip check failed: {out:?}";
    pub fn verify_r2_carryover_linked(out: &CliR2CarryoverOutcome) =>
        out.link_succeeded && out.carryover_linked_to_setup0,
        "CLI carryover link failed: {out:?}";
    pub fn verify_r2_carryover_cleared(out: &CliR2CarryoverOutcome) =>
        out.clear_succeeded && out.carryover_cleared_in_project,
        "CLI carryover clear failed: {out:?}";
    pub fn verify_r2_tools_global_added(out: &CliR2ToolsGlobalCrudOutcome) =>
        out.tool_listed, "CLI global tool add not listed: {out:?}";
    pub fn verify_r2_tools_global_removed(out: &CliR2ToolsGlobalCrudOutcome) =>
        out.remove_succeeded && out.tool_absent,
        "CLI global tool remove failed: {out:?}";
}

// ── Parameterized Action Verifiers ───────────────────────────────────────────────────────────────

pub fn verify_r2_sketch_entity_action(
    out: &CliR2SketchEditOutcome,
    action: CliSketchEntityAction,
) -> Result<(), StepError> {
    let ok = match action {
        CliSketchEntityAction::Move => out.moved_entity_id == "e_rect_1" && out.position_updated,
        CliSketchEntityAction::SetConstruction => out.construction_toggled,
        CliSketchEntityAction::Remove => out.removed_entity_id == "e_rect_1" && out.entity_absent,
    };
    ensure_step!(
        ok,
        "CLI sketch entity action '{}' failed: {out:?}",
        action.as_str()
    );
    Ok(())
}

pub fn verify_r2_global_tool_action(
    out: &CliR2ToolsGlobalCrudOutcome,
    action: CliGlobalToolAction,
) -> Result<(), StepError> {
    match action {
        CliGlobalToolAction::Add => {
            ensure_step!(
                out.human_output_non_empty,
                "CLI global tool list returned empty output: {out:?}"
            );
            verify_r2_tools_global_added(out)
        }
        CliGlobalToolAction::ListPreferred => {
            ensure_step!(
                out.preferred_count != 0,
                "CLI global preferred-only list reported 0 tools"
            );
            Ok(())
        }
        CliGlobalToolAction::Duplicate => {
            ensure_step!(
                out.duplicate_succeeded && out.tool_listed,
                "CLI global tool duplicate missing from library: {out:?}"
            );
            Ok(())
        }
        CliGlobalToolAction::Remove => verify_r2_tools_global_removed(out),
    }
}

pub fn verify_r2_preset_crud_action(
    out: &CliR2PresetsCrudOutcome,
    action: CliPresetCrudAction,
) -> Result<(), StepError> {
    let ok = match action {
        CliPresetCrudAction::AddManual => {
            out.manual_preset_id == "al_manual_sfm" && out.preset_present
        }
        CliPresetCrudAction::DeriveMaterial => {
            out.derived_preset_id == "al_derived_ovr" && out.preset_present
        }
        CliPresetCrudAction::DeleteDerived => {
            out.deleted_preset_id == "al_derived_ovr" && out.preset_absent
        }
    };
    ensure_step!(
        ok,
        "CLI preset action '{}' failed: {out:?}",
        action.as_str()
    );
    Ok(())
}

pub fn verify_r2_setup_config_action(
    outcome: &CliCommandCoverageOutcome,
    action: CliSetupConfigAction,
) -> Result<(), StepError> {
    match (action, outcome) {
        (CliSetupConfigAction::LinkCarryover, CliCommandCoverageOutcome::CarryoverLinkClear(o)) => {
            verify_r2_carryover_linked(o)
        }
        (
            CliSetupConfigAction::ClearCarryover,
            CliCommandCoverageOutcome::CarryoverLinkClear(o),
        ) => verify_r2_carryover_cleared(o),
        (
            CliSetupConfigAction::EnableIndexedRotary,
            CliCommandCoverageOutcome::RotaryPostBodies(o),
        ) => {
            ensure_step!(
                o.rotary_indexed_enabled,
                "setup 0 did not persist indexed rotary kinematics"
            );
            Ok(())
        }
        (CliSetupConfigAction::DisableRotary, CliCommandCoverageOutcome::RotaryPostBodies(o)) => {
            ensure_step!(
                o.rotary_disabled,
                "setup 0 did not disable rotary kinematics"
            );
            Ok(())
        }
        (CliSetupConfigAction::SetPostGrbl, CliCommandCoverageOutcome::RotaryPostBodies(o)) => {
            ensure_step!(
                o.set_post_human_and_json_ok,
                "setup 0 did not persist post profile grbl"
            );
            Ok(())
        }
        (
            CliSetupConfigAction::RestrictTargetBodies,
            CliCommandCoverageOutcome::RotaryPostBodies(o),
        ) => {
            ensure_step!(
                o.target_bodies_restricted_to_0,
                "setup 0 did not restrict target bodies to index 0"
            );
            Ok(())
        }
        (
            CliSetupConfigAction::ClearTargetBodies,
            CliCommandCoverageOutcome::RotaryPostBodies(o),
        ) => {
            ensure_step!(
                o.target_bodies_empty,
                "setup 0 did not clear target body restrictions"
            );
            Ok(())
        }
        _ => Err(StepError::MissingState(format!(
            "cli_r2.setup_config.{}",
            action.as_str()
        ))),
    }
}

pub fn verify_r2_op_lifecycle_action(
    out: &CliR2OpLifecycleOutcome,
    action: CliOpLifecycleAction,
) -> Result<(), StepError> {
    let ok = match action {
        CliOpLifecycleAction::Suppress => out.suppress_succeeded && out.op_suppressed_in_project,
        CliOpLifecycleAction::Duplicate => out.duplicate_succeeded && out.dup_present_in_project,
        CliOpLifecycleAction::ReorderFirst => out.reorder_succeeded && out.op_first_in_project,
        CliOpLifecycleAction::Remove => out.remove_succeeded && out.duplicate_removed_in_project,
    };
    ensure_step!(ok, "CLI op lifecycle '{}' failed: {out:?}", action.as_str());
    Ok(())
}

pub fn verify_r2_project_keepout_action(
    outcome: &CliCommandCoverageOutcome,
    action: CliProjectKeepoutAction,
) -> Result<(), StepError> {
    match (action, outcome) {
        (CliProjectKeepoutAction::NewPure2d, CliCommandCoverageOutcome::ProjectLifecycle(o)) => {
            ensure_step!(o.pure_2d, "CLI project new did not report pure_2d true");
            Ok(())
        }
        (
            CliProjectKeepoutAction::SetMaterialAl6061,
            CliCommandCoverageOutcome::ProjectLifecycle(o),
        ) => {
            ensure_step!(
                o.material_id == "aluminum-6061-t6",
                "CLI project material mismatch: '{}'",
                o.material_id
            );
            Ok(())
        }
        (
            CliProjectKeepoutAction::CanonicalSave,
            CliCommandCoverageOutcome::ProjectLifecycle(o),
        ) => {
            ensure_step!(
                o.schema_version >= 1,
                "CLI project save schema_version < 1: {}",
                o.schema_version
            );
            Ok(())
        }
        (CliProjectKeepoutAction::MachineSwapDryRun, CliCommandCoverageOutcome::MachineSwap(o)) => {
            ensure_step!(
                o.dry_run_human_non_empty,
                "CLI machine swap dry-run output was empty"
            );
            Ok(())
        }
        (CliProjectKeepoutAction::MachineSwapApply, CliCommandCoverageOutcome::MachineSwap(o)) => {
            ensure_step!(
                o.target_machine_id == "generic",
                "CLI machine swap target mismatch: '{}'",
                o.target_machine_id
            );
            Ok(())
        }
        (
            CliProjectKeepoutAction::KeepoutAddBox,
            CliCommandCoverageOutcome::KeepoutLifecycle(o),
        ) => {
            ensure_step!(
                o.created_keepout_id == "ko_box_1" && o.keepout_present,
                "CLI keepout ko_box_1 missing after add: {o:?}"
            );
            Ok(())
        }
        (
            CliProjectKeepoutAction::KeepoutApplySetup,
            CliCommandCoverageOutcome::KeepoutLifecycle(o),
        ) => {
            ensure_step!(
                !o.applied_setup_id.is_empty(),
                "CLI keepout apply-to-setup missing setup_id"
            );
            Ok(())
        }
        (
            CliProjectKeepoutAction::KeepoutRemoveBox,
            CliCommandCoverageOutcome::KeepoutLifecycle(o),
        ) => {
            ensure_step!(
                o.removed_keepout_id == "ko_box_1" && o.keepout_absent,
                "CLI keepout ko_box_1 still present after remove: {o:?}"
            );
            Ok(())
        }
        _ => Err(StepError::MissingState(format!(
            "cli_r2.project_keepout.{}",
            action.as_str()
        ))),
    }
}

pub fn verify_r2_custom_profile_action(
    out: &CliR2ProfileRoundTripOutcome,
    domain: CliProfileDomain,
    action: CliCustomProfileAction,
) -> Result<(), StepError> {
    match action {
        CliCustomProfileAction::Clone | CliCustomProfileAction::Import => {
            verify_r2_profile_listed(out, domain)
        }
        CliCustomProfileAction::Edit => {
            ensure_step!(
                out.domain == domain.as_str() && out.edit_action == "edit",
                "CLI custom '{}' profile edit failed: {out:?}",
                domain.as_str()
            );
            Ok(())
        }
        CliCustomProfileAction::Export => {
            ensure_step!(
                out.domain == domain.as_str()
                    && out.export_action == "export"
                    && out.exported_file_exists,
                "CLI custom '{}' profile export failed: {out:?}",
                domain.as_str()
            );
            Ok(())
        }
        CliCustomProfileAction::Delete => {
            ensure_step!(
                out.delete_action == "delete",
                "CLI custom '{}' profile delete action mismatch: {out:?}",
                domain.as_str()
            );
            verify_r2_profile_absent(out, domain)
        }
    }
}

pub fn verify_r2_pipeline_command_action(
    outcome: &CliCommandCoverageOutcome,
    action: CliPipelineCommandAction,
) -> Result<(), StepError> {
    match (action, outcome) {
        (
            CliPipelineCommandAction::AdvisorStrictCheck,
            CliCommandCoverageOutcome::AdvisorFix(o),
        ) => {
            ensure_step!(
                o.strict_check_failed && o.strict_human_non_empty,
                "CLI strict advisor check did not fail: {o:?}"
            );
            Ok(())
        }
        (CliPipelineCommandAction::AdvisorAutoFix, CliCommandCoverageOutcome::AdvisorFix(o)) => {
            ensure_step!(o.applied_fix_count != 0, "CLI advisor fix applied 0 fixes");
            Ok(())
        }
        (
            CliPipelineCommandAction::VerifyGcodeStrictCrash,
            CliCommandCoverageOutcome::VerifyGcodeCrash(o),
        ) => verify_r2_verify_gcode_crash(o),
        (
            CliPipelineCommandAction::ValidateMissingTool
            | CliPipelineCommandAction::ValidateStrictPhysics,
            CliCommandCoverageOutcome::ValidateRejections(o),
        ) => verify_r2_reject_batch(o),
        (CliPipelineCommandAction::BundlePack, CliCommandCoverageOutcome::BundleRoundTrip(o)) => {
            ensure_step!(
                o.pack_banner_present,
                "CLI bundle pack did not produce chipz archive"
            );
            Ok(())
        }
        (CliPipelineCommandAction::BundleUnpack, CliCommandCoverageOutcome::BundleRoundTrip(o)) => {
            ensure_step!(
                o.unpack_banner_present
                    && o.expected_setup_count != 0
                    && o.unpacked_setup_count == o.expected_setup_count,
                "CLI bundle unpack setup count mismatch: {o:?}"
            );
            Ok(())
        }
        _ => Err(StepError::MissingState(format!(
            "cli_r2.pipeline.{}",
            action.as_str()
        ))),
    }
}

pub fn verify_r2_sim_engine_probes(
    out: &CliR2SimulateMetrologyOutcome,
    engine: CliSimEngineKind,
) -> Result<(), StepError> {
    match engine {
        CliSimEngineKind::TriDexel => verify_r2_sim_tridexel_probes(out),
        CliSimEngineKind::Heightmap => verify_r2_sim_heightmap_probes(out),
    }
}

define_capture_verifiers! {
    pub fn verify_r2_single_stock_mode(rec: &CliR2StockModeRecord, mode: CliStockMode) => rec.mode == mode.as_str()
            && rec.configured_ok
            && rec.persisted_kind_matches
            && rec.human_and_json_ok, "CLI stock mode '{}' check failed: {rec:?}",
        mode.as_str();
    pub fn verify_r2_single_transform_scope(rec: &CliR2TransformScopeRecord, scope: CliTransformScope) => rec.scope == scope.as_str()
            && rec.applied_ok
            && rec.persisted_matches
            && rec.human_or_json_ok, "CLI transform scope '{}' check failed: {rec:?}",
        scope.as_str();
    pub fn verify_r2_op_family(out: &CliR2OpFamilyOutcome, family: CliOpStrategyFamily) => out.family == family.as_str()
            && out.strategy_added
            && !out.op_id.is_empty()
            && out.edit_json_id == out.op_id, "CLI operation strategy family '{}' check failed: {out:?}",
        family.as_str();
    #[cfg(test)]
    pub fn verify_r2_workholding_fixture(out: &CliR2FixtureKindOutcome, fixture: WorkholdingFixtureKind) => out.kind == fixture.as_str()
            && !out.fixture_id.is_empty()
            && out.listed_in_setup
            && out.removed_id == out.fixture_id, "CLI parametric workholding '{}' check failed: {out:?}",
        fixture.as_str();
    pub fn verify_r2_workholding_fixture_added(out: &CliR2FixtureKindOutcome, fixture: WorkholdingFixtureKind) => out.kind == fixture.as_str() && !out.fixture_id.is_empty() && out.listed_in_setup, "CLI workholding add '{}' failed: {out:?}",
        fixture.as_str();
    pub fn verify_r2_workholding_fixture_removed(out: &CliR2FixtureKindOutcome, fixture: WorkholdingFixtureKind) => out.kind == fixture.as_str()
            && !out.removed_id.is_empty()
            && out.remaining_fixture_count == 0, "CLI workholding remove '{}' failed: {out:?}",
        fixture.as_str();
}

pub fn verify_r2_workholding_wizard(
    out: &CliR2WizardOutcome,
    wizard: WorkholdingWizardKind,
) -> Result<(), StepError> {
    ensure_step!(
        out.wizard == wizard.as_str(),
        "CLI workholding wizard mismatch: expected {}, got {}",
        wizard.as_str(),
        out.wizard
    );
    match wizard {
        WorkholdingWizardKind::FlipJig => {
            ensure_step!(out.pin_count == 4, "CLI flip-jig expected 4 pins: {out:?}");
        }
        WorkholdingWizardKind::FixturePlate => {
            ensure_step!(
                !out.setup2_id.is_empty(),
                "CLI plate-flip missing setup2_id: {out:?}"
            );
        }
        WorkholdingWizardKind::SoftJaw => {
            ensure_step!(
                out.fixed_jaw_triangles != 0 && out.stl_files_exist,
                "CLI soft-jaws missing jaw STL output: {out:?}"
            );
        }
    }
    Ok(())
}

define_capture_verifiers! {
    #[cfg(test)]
    pub fn verify_r2_profile_round_trip(out: &CliR2ProfileRoundTripOutcome, domain: CliProfileDomain) => out.domain == domain.as_str()
            && out.clone_action == "clone"
            && out.edit_action == "edit"
            && out.export_action == "export"
            && out.delete_action == "delete"
            && out.import_action == "import", "CLI profile round-trip '{}' check failed: {out:?}",
        domain.as_str();
    #[cfg(test)]
    pub fn verify_r2_profile_builtin_reject(out: &CliR2ProfileBuiltinRejectOutcome, domain: CliProfileDomain) => out.domain == domain.as_str() && out.edit_rejected && out.delete_rejected, "CLI built-in profile protection '{}' check failed: {out:?}",
        domain.as_str();
    pub fn verify_r2_profile_listed(out: &CliR2ProfileRoundTripOutcome, domain: CliProfileDomain) => out.domain == domain.as_str() && out.profile_listed, "CLI profile '{}' not listed in catalog: {out:?}",
        domain.as_str();
    pub fn verify_r2_profile_absent(out: &CliR2ProfileRoundTripOutcome, domain: CliProfileDomain) => out.domain == domain.as_str() && out.profile_absent, "CLI profile '{}' still present after deletion: {out:?}",
        domain.as_str();
}

pub fn verify_r2_inspect_single_format(
    out: &CliR2InspectFormatsOutcome,
    format: CliInspectFormatKind,
) -> Result<(), StepError> {
    let expected = format.expected_json_kind();
    ensure_step!(
        out.inspected_kind == expected && out.imperial_human_non_empty,
        "CLI inspect format expected '{expected}' (imperial ok={}), got {out:?}",
        out.imperial_human_non_empty
    );
    Ok(())
}

define_capture_verifiers! {
    pub fn verify_r2_tools_project_edit_flat(out: &CliR2ToolsProjectEditOutcome, expected_dia_mm: f64, expected_flutes: u32) => out.edited_tool_id == "t_flat_r2"
            && (out.persisted_diameter_mm - expected_dia_mm).abs() <= 1e-2
            && out.persisted_flutes == expected_flutes
            && out.inspect_human_non_empty, "CLI tools project edit expected dia={expected_dia_mm:.3} flutes={expected_flutes}, got {out:?}";
    pub fn verify_r2_preset_overwritten_rpm(out: &CliR2PresetsCrudOutcome, expected_rpm: f64) => out.overwrite_succeeded && (out.persisted_rpm - expected_rpm).abs() <= 1.0, "CLI overwritten preset RPM mismatch (expected {expected_rpm:.1}): {out:?}";
}

pub fn verify_r2_keepout_clearance(
    out: &CliR2KeepoutLifecycleOutcome,
    expected_radial_mm: f64,
) -> Result<(), StepError> {
    ensure_approx_eq!(
        out.radial_clearance_mm,
        expected_radial_mm,
        1e-2,
        "CLI keepout radial clearance {:.3} != expected {:.3}",
        out.radial_clearance_mm,
        expected_radial_mm
    );
    Ok(())
}
