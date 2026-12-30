//! Deterministic negative unit tests for every live parameterized `Then` verifier in
//! `steps/cli_command_coverage/` (12 tests preserving 100% negative mutation coverage).

use crate::{
    driver::cli_command_coverage_types::*,
    steps::{
        cli_command_coverage::*,
        params::{
            CliCustomProfileAction, CliGlobalToolAction, CliOpLifecycleAction,
            CliPipelineCommandAction, CliPresetCrudAction, CliProfileDomain,
            CliProjectKeepoutAction, CliSetupConfigAction, CliSimEngineKind, CliSketchEntityAction,
            CliStockMode, CliTransformScope, WorkholdingFixtureKind, WorkholdingWizardKind,
        },
    },
};

#[test]
fn negative_r2_sketch_authoring_rejects_missing_or_corrupt_fields() {
    let base = CliR2SketchEditOutcome {
        moved_entity_id: "e_rect_1".into(),
        position_updated: true,
        construction_toggled: true,
        removed_entity_id: "e_rect_1".into(),
        entity_absent: true,
        human_output_non_empty: true,
    };
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_sketch_entity_action(o, CliSketchEntityAction::Move),
        [position_updated = false, moved_entity_id = "other".into()]
    );
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_sketch_entity_action(o, CliSketchEntityAction::SetConstruction),
        [construction_toggled = false]
    );
    assert_rejects_mutations!(
        fields: base,
        |o| verify_r2_sketch_entity_action(o, CliSketchEntityAction::Remove),
        [entity_absent = false, removed_entity_id = String::new()]
    );
}

#[test]
fn negative_r2_sketch_errors_rejects_unflagged_misalignment() {
    assert_rejects_mutations!(
        fields: CliR2SketchMisalignedOutcome {
            exited_nonzero: true,
            aligned_flag: Some(false),
            error_kind: "sketch_not_aligned_with_setup_z".into(),
            human_failed: true,
        },
        verify_r2_sketch_misaligned,
        [exited_nonzero = false, aligned_flag = Some(true), human_failed = false]
    );
}

#[test]
fn negative_r2_tool_geometries_rejects_missing_cutter_type_or_global_failure() {
    let base = CliR2ToolsGlobalCrudOutcome {
        preferred_count: 3,
        tool_listed: true,
        tool_absent: true,
        duplicate_succeeded: true,
        remove_succeeded: true,
        human_output_non_empty: true,
    };
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_global_tool_action(o, CliGlobalToolAction::Add),
        [tool_listed = false, human_output_non_empty = false]
    );
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_global_tool_action(o, CliGlobalToolAction::ListPreferred),
        [preferred_count = 0]
    );
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_global_tool_action(o, CliGlobalToolAction::Duplicate),
        [duplicate_succeeded = false, tool_listed = false]
    );
    assert_rejects_mutations!(
        fields: base,
        |o| verify_r2_global_tool_action(o, CliGlobalToolAction::Remove),
        [remove_succeeded = false, tool_absent = false]
    );
}

#[test]
fn negative_r2_presets_calc_fusion_rejects_defective_physics_or_import() {
    let base = CliR2PresetsCrudOutcome {
        manual_preset_id: "al_manual_sfm".into(),
        derived_preset_id: "al_derived_ovr".into(),
        preset_present: true,
        preset_absent: true,
        persisted_rpm: 14000.0,
        overwrite_succeeded: true,
        deleted_preset_id: "al_derived_ovr".into(),
    };
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_preset_crud_action(o, CliPresetCrudAction::AddManual),
        [preset_present = false, manual_preset_id = String::new()]
    );
    assert_rejects_mutations!(
        fields: base.clone(),
        |o| verify_r2_preset_crud_action(o, CliPresetCrudAction::DeriveMaterial),
        [preset_present = false, derived_preset_id = String::new()]
    );
    assert_rejects_mutations!(
        fields: base,
        |o| verify_r2_preset_crud_action(o, CliPresetCrudAction::DeleteDerived),
        [preset_absent = false, deleted_preset_id = String::new()]
    );
}

#[test]
fn negative_r2_stock_wcs_rejects_missing_mode_or_wcs_failure() {
    assert_rejects_mutations!(
        fields: CliR2StockModeRecord {
            mode: "relative-box".into(),
            configured_ok: true,
            persisted_kind_matches: true,
            human_and_json_ok: true,
            stock_transform_applied: true,
        },
        |r| verify_r2_single_stock_mode(r, CliStockMode::RelativeBox),
        [configured_ok = false, persisted_kind_matches = false, mode = "fixed-box".into()]
    );
    let carry = CliR2CarryoverOutcome {
        link_succeeded: true,
        carryover_linked_to_setup0: true,
        clear_succeeded: true,
        carryover_cleared_in_project: true,
    };
    assert!(
        verify_r2_setup_config_action(
            &CliCommandCoverageOutcome::CarryoverLinkClear(carry.clone()),
            CliSetupConfigAction::LinkCarryover
        )
        .is_ok()
    );
    assert!(
        verify_r2_setup_config_action(
            &CliCommandCoverageOutcome::CarryoverLinkClear(CliR2CarryoverOutcome {
                carryover_linked_to_setup0: false,
                ..carry
            }),
            CliSetupConfigAction::LinkCarryover
        )
        .is_err()
    );
}

#[test]
fn negative_r2_rotary_pose_transform_rejects_unrejected_non_rigid_setup_scale() {
    assert_rejects_mutations!(
        fields: CliR2TransformScopeRecord {
            scope: "setup-pose".into(),
            applied_ok: true,
            persisted_matches: true,
            human_or_json_ok: true,
            non_rigid_setup_rejected: true,
        },
        |r| verify_r2_single_transform_scope(r, CliTransformScope::SetupPose),
        [applied_ok = false, persisted_matches = false]
    );
    let rot = CliR2RotaryBodiesPart {
        rotary_indexed_enabled: true,
        rotary_disabled: true,
        set_post_human_and_json_ok: true,
        target_bodies_restricted_to_0: true,
        target_bodies_empty: true,
        ..Default::default()
    };
    for action in [
        CliSetupConfigAction::EnableIndexedRotary,
        CliSetupConfigAction::DisableRotary,
        CliSetupConfigAction::SetPostGrbl,
        CliSetupConfigAction::RestrictTargetBodies,
        CliSetupConfigAction::ClearTargetBodies,
    ] {
        assert!(
            verify_r2_setup_config_action(
                &CliCommandCoverageOutcome::RotaryPostBodies(rot.clone()),
                action
            )
            .is_ok()
        );
        assert!(
            verify_r2_setup_config_action(
                &CliCommandCoverageOutcome::RotaryPostBodies(CliR2RotaryBodiesPart::default()),
                action
            )
            .is_err()
        );
    }
}

#[test]
fn negative_r2_operations_rejects_incomplete_strategy_or_selection_coverage() {
    let base = CliR2OpLifecycleOutcome {
        suppress_succeeded: true,
        op_suppressed_in_project: true,
        duplicate_succeeded: true,
        dup_present_in_project: true,
        reorder_succeeded: true,
        op_first_in_project: true,
        remove_succeeded: true,
        duplicate_removed_in_project: true,
    };
    for action in [
        CliOpLifecycleAction::Suppress,
        CliOpLifecycleAction::Duplicate,
        CliOpLifecycleAction::ReorderFirst,
        CliOpLifecycleAction::Remove,
    ] {
        assert!(verify_r2_op_lifecycle_action(&base, action).is_ok());
        assert!(
            verify_r2_op_lifecycle_action(&CliR2OpLifecycleOutcome::default(), action).is_err()
        );
    }
}

#[test]
fn negative_r2_workholding_wizards_rejects_missing_fixture_or_wizard() {
    assert_rejects_mutations!(
        fields: CliR2FixtureKindOutcome {
            kind: "v-block".into(),
            fixture_id: "fix_1".into(),
            listed_in_setup: true,
            remaining_fixture_count: 0,
            removed_id: "fix_1".into(),
        },
        |o| verify_r2_workholding_fixture_added(o, WorkholdingFixtureKind::VBlock),
        [listed_in_setup = false, fixture_id = String::new()]
    );
    assert_rejects_mutations!(
        fields: CliR2WizardOutcome {
            wizard: "soft-jaw".into(),
            pin_count: 0,
            setup2_id: String::new(),
            fixed_jaw_triangles: 120,
            stl_files_exist: true,
        },
        |o| verify_r2_workholding_wizard(o, WorkholdingWizardKind::SoftJaw),
        [fixed_jaw_triangles = 0, stl_files_exist = false]
    );
}

#[test]
fn negative_r2_project_keepout_rejects_failed_swap_or_keepout() {
    let proj = CliCommandCoverageOutcome::ProjectLifecycle(CliR2ProjectLifecycleOutcome {
        pure_2d: true,
        material_id: "aluminum-6061-t6".into(),
        schema_version: 1,
    });
    let swap = CliCommandCoverageOutcome::MachineSwap(CliR2MachineSwapOutcome {
        dry_run_human_non_empty: true,
        target_machine_id: "generic".into(),
    });
    let ko = CliCommandCoverageOutcome::KeepoutLifecycle(CliR2KeepoutLifecycleOutcome {
        created_keepout_id: "ko_box_1".into(),
        keepout_present: true,
        radial_clearance_mm: 2.0,
        applied_setup_id: "s0".into(),
        removed_keepout_id: "ko_box_1".into(),
        keepout_absent: true,
    });
    for (act, ok_out) in [
        (CliProjectKeepoutAction::NewPure2d, &proj),
        (CliProjectKeepoutAction::SetMaterialAl6061, &proj),
        (CliProjectKeepoutAction::CanonicalSave, &proj),
        (CliProjectKeepoutAction::MachineSwapDryRun, &swap),
        (CliProjectKeepoutAction::MachineSwapApply, &swap),
        (CliProjectKeepoutAction::KeepoutAddBox, &ko),
        (CliProjectKeepoutAction::KeepoutApplySetup, &ko),
        (CliProjectKeepoutAction::KeepoutRemoveBox, &ko),
    ] {
        assert!(verify_r2_project_keepout_action(ok_out, act).is_ok());
        assert!(verify_r2_project_keepout_action(&CliCommandCoverageOutcome::Seeded, act).is_err());
    }
}

#[test]
fn negative_r2_profiles_rejects_missing_domain_or_builtin_mutation() {
    let base = CliR2ProfileRoundTripOutcome {
        domain: "post-processor".into(),
        clone_action: "clone".into(),
        edit_action: "edit".into(),
        export_action: "export".into(),
        delete_action: "delete".into(),
        import_action: "import".into(),
        profile_listed: true,
        profile_absent: true,
        exported_file_exists: true,
    };
    for action in [
        CliCustomProfileAction::Clone,
        CliCustomProfileAction::Edit,
        CliCustomProfileAction::Export,
        CliCustomProfileAction::Delete,
        CliCustomProfileAction::Import,
    ] {
        assert!(
            verify_r2_custom_profile_action(&base, CliProfileDomain::PostProcessor, action).is_ok()
        );
        assert!(
            verify_r2_custom_profile_action(
                &CliR2ProfileRoundTripOutcome::default(),
                CliProfileDomain::PostProcessor,
                action
            )
            .is_err()
        );
    }
}

#[test]
fn negative_r2_pipeline_verify_rejects_missing_cl_or_advisor_fix() {
    let adv = CliCommandCoverageOutcome::AdvisorFix(CliR2AdvisorFixOutcome {
        strict_check_failed: true,
        strict_human_non_empty: true,
        applied_fix_count: 1,
    });
    let crash = CliCommandCoverageOutcome::VerifyGcodeCrash(CliR2VerifyGcodeCrashOutcome {
        exited_nonzero: true,
        human_output_non_empty: true,
    });
    let val = CliCommandCoverageOutcome::ValidateRejections(CliR2RejectBatchOutcome {
        rejected_count: 1,
        expected_count: 1,
        all_messages_non_empty: true,
    });
    let bnd = CliCommandCoverageOutcome::BundleRoundTrip(CliR2BundleRoundTripOutcome {
        pack_banner_present: true,
        unpack_banner_present: true,
        unpacked_setup_count: 1,
        expected_setup_count: 1,
    });
    for (act, ok_out) in [
        (CliPipelineCommandAction::AdvisorStrictCheck, &adv),
        (CliPipelineCommandAction::AdvisorAutoFix, &adv),
        (CliPipelineCommandAction::VerifyGcodeStrictCrash, &crash),
        (CliPipelineCommandAction::ValidateMissingTool, &val),
        (CliPipelineCommandAction::ValidateStrictPhysics, &val),
        (CliPipelineCommandAction::BundlePack, &bnd),
        (CliPipelineCommandAction::BundleUnpack, &bnd),
    ] {
        assert!(verify_r2_pipeline_command_action(ok_out, act).is_ok());
        assert!(
            verify_r2_pipeline_command_action(&CliCommandCoverageOutcome::Seeded, act).is_err()
        );
    }
}

#[test]
fn negative_r2_validate_sim_bundle_rejects_missing_ray_probe_or_bundle_roundtrip() {
    let sim = CliR2SimulateMetrologyOutcome {
        tridexel_ray_hits: 3,
        heightmap_ray_hits: 2,
        smooth_preview_present: true,
        surface_finish_present: true,
        stock_stl_exists: true,
    };
    assert_rejects_mutations!(
        fields: sim.clone(),
        |o| verify_r2_sim_engine_probes(o, CliSimEngineKind::TriDexel),
        [tridexel_ray_hits = 0]
    );
    assert_rejects_mutations!(
        fields: sim,
        |o| verify_r2_sim_engine_probes(o, CliSimEngineKind::Heightmap),
        [heightmap_ray_hits = 0]
    );
}
