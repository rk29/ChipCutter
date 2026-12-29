//! Deterministic deterministic negative unit tests for every `Then` verifier added in
//! Phase 45 Wave 2.5 Remediation `p45-r2` (`steps/cli_command_coverage.rs`).

use std::collections::BTreeSet;

use crate::{driver::cli_command_coverage_types::*, steps::cli_command_coverage::*};

fn ok_set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_string()).collect()
}

fn valid_sketch_authoring() -> CliR2SketchAuthoringCapture {
    CliR2SketchAuthoringCapture {
        layers: Some(CliR2SketchLayersPart {
            setup_xy_sketch_id: "sk_xy".to_string(),
            planar_face_sketch_id: "sk_face".to_string(),
            plane_refs_created: 4,
            human_output_non_empty: true,
            json_output_valid: true,
        }),
        entities: Some(CliR2SketchEntitiesPart {
            added_entity_kinds: ok_set(&[
                "rectangle",
                "circle",
                "slot",
                "polygon",
                "polyline",
                "bolt-circle",
                "text",
            ]),
            entity_count: 8,
            region_count: 4,
            hole_count: 7,
            human_and_json_ok: true,
        }),
        edit_extract: Some(CliR2SketchEditExtractPart {
            moved_entity_kinds: 6,
            reordered_entity_ok: true,
            construction_toggled_ok: true,
            removed_entity_ok: true,
            rebuilt_single_and_all_ok: true,
            list_human_and_json_ok: true,
            inspect_human_and_json_ok: true,
            extracted_feature_count: 3,
            extract_human_and_json_ok: true,
        }),
    }
}

#[test]
fn negative_r2_sketch_authoring_rejects_missing_or_corrupt_fields() {
    assert!(verify_r2_sketch_authoring(&valid_sketch_authoring()).is_ok());

    let mut c = valid_sketch_authoring();
    c.layers = None;
    assert!(verify_r2_sketch_authoring(&c).is_err());

    let mut c = valid_sketch_authoring();
    if let Some(ref mut ents) = c.entities {
        ents.added_entity_kinds.remove("bolt-circle");
    }
    assert!(verify_r2_sketch_authoring(&c).is_err());

    let mut c = valid_sketch_authoring();
    if let Some(ref mut edit) = c.edit_extract {
        edit.extracted_feature_count = 0;
    }
    assert!(verify_r2_sketch_authoring(&c).is_err());
}

#[test]
fn negative_r2_sketch_errors_rejects_unflagged_misalignment() {
    let ok = CliR2SketchErrorsCapture {
        rejected_error_cases: 10,
        expected_error_cases: 10,
        misaligned_json_flagged: true,
        misaligned_human_failed: true,
        all_messages_non_empty: true,
    };
    assert!(verify_r2_sketch_errors(&ok).is_ok());

    let mut bad = ok.clone();
    bad.misaligned_json_flagged = false;
    assert!(verify_r2_sketch_errors(&bad).is_err());

    let mut bad = ok;
    bad.rejected_error_cases = 5;
    assert!(verify_r2_sketch_errors(&bad).is_err());
}

#[test]
fn negative_r2_tool_geometries_rejects_missing_cutter_type_or_global_failure() {
    let ok = CliR2ToolGeometriesCapture {
        added_geometry_types: ok_set(&[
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
        ]),
        edited_geometry_groups: 6,
        global_library_crud_ok: true,
        preferred_filter_ok: true,
        human_and_json_outputs_ok: true,
        invalid_type_rejected: true,
        duplicate_id_rejected: true,
    };
    assert!(verify_r2_tool_geometries(&ok).is_ok());

    let mut bad = ok.clone();
    bad.added_geometry_types.remove("dovetail");
    assert!(verify_r2_tool_geometries(&bad).is_err());

    let mut bad = ok;
    bad.invalid_type_rejected = false;
    assert!(verify_r2_tool_geometries(&bad).is_err());
}

#[test]
fn negative_r2_presets_calc_fusion_rejects_defective_physics_or_import() {
    let ok = CliR2PresetsCalcFusionCapture {
        presets: Some(CliR2PresetsPart {
            manual_presets_saved: 2,
            derived_presets_saved: 2,
            preset_overwritten_ok: true,
            preset_deleted_ok: true,
            human_and_json_ok: true,
            rejected_invalid_cases: 6,
        }),
        calc_match_fusion: Some(CliR2CalcMatchFusionPart {
            calc_sfm_chipload_ok: true,
            calc_rpm_feed_ok: true,
            calc_thinning_active_boosted: true,
            calc_thinning_inactive_unity: true,
            calc_human_and_json_ok: true,
            calc_errors_rejected: 5,
            match_preset_project_and_global_ok: true,
            match_preset_derived_fallback_ok: true,
            fusion_imported_tool_count: 2,
            fusion_imported_preset_count: 2,
        }),
    };
    assert!(verify_r2_presets_calc_fusion(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut p) = bad.presets {
        p.preset_deleted_ok = false;
    }
    assert!(verify_r2_presets_calc_fusion(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut c) = bad.calc_match_fusion {
        c.fusion_imported_tool_count = 0;
    }
    assert!(verify_r2_presets_calc_fusion(&bad).is_err());
}

#[test]
fn negative_r2_stock_wcs_rejects_missing_mode_or_wcs_failure() {
    let mode = |m: &str| CliR2StockModeRecord {
        mode: m.to_string(),
        configured_ok: true,
        persisted_kind_matches: true,
        human_and_json_ok: true,
        stock_transform_applied: true,
    };
    let ok = CliR2StockWcsCapture {
        stock_modes: vec![
            mode("relative-box"),
            mode("fixed-box"),
            mode("relative-cylinder"),
            mode("fixed-cylinder"),
        ],
        wcs_carryover: Some(CliR2WcsCarryoverPart {
            wcs_slots_verified: 6,
            box_anchors_verified: 6,
            feature_origins_verified: 6,
            fixture_pin_origin_verified: true,
            orientation_modes_verified: 3,
            carryover_set_and_cleared_ok: true,
            invalid_inputs_rejected: 6,
            human_and_json_ok: true,
        }),
    };
    assert!(verify_r2_stock_wcs(&ok).is_ok());

    let mut bad = ok.clone();
    bad.stock_modes.pop();
    assert!(verify_r2_stock_wcs(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut w) = bad.wcs_carryover {
        w.fixture_pin_origin_verified = false;
    }
    assert!(verify_r2_stock_wcs(&bad).is_err());
}

#[test]
fn negative_r2_rotary_pose_transform_rejects_unrejected_non_rigid_setup_scale() {
    let tr = |s: &str, nr: bool| CliR2TransformScopeRecord {
        scope: s.to_string(),
        applied_ok: true,
        persisted_matches: true,
        human_or_json_ok: true,
        non_rigid_setup_rejected: nr,
    };
    let ok = CliR2RotaryPoseTransformCapture {
        rotary_bodies: Some(CliR2RotaryBodiesPart {
            rotary_modes_verified: 4,
            rotary_axes_and_unwinds_ok: true,
            set_post_human_and_json_ok: true,
            target_bodies_set_and_cleared_ok: true,
            rotary_invalid_inputs_rejected: 5,
            ..Default::default()
        }),
        transforms: vec![
            tr("project-model", false),
            tr("setup-pose", true),
            tr("part-placement", false),
        ],
    };
    assert!(verify_r2_rotary_pose_transform(&ok).is_ok());

    let mut bad = ok.clone();
    bad.transforms[1].non_rigid_setup_rejected = false;
    assert!(verify_r2_rotary_pose_transform(&bad).is_err());

    let mut bad = ok;
    bad.rotary_bodies = None;
    assert!(verify_r2_rotary_pose_transform(&bad).is_err());
}

#[test]
fn negative_r2_operations_rejects_incomplete_strategy_or_selection_coverage() {
    let ok = CliR2OperationsCapture {
        strategies: Some(CliR2OpStrategiesPart {
            added_strategy_count: 19,
            heights_and_passes_verified: true,
            boundaries_and_tabs_verified: true,
            rest_and_feed_opt_verified: true,
            rotary_op_modes_verified: true,
            json_patches_and_overrides_cleared: true,
            invalid_op_inputs_rejected: 6,
        }),
        select_lifecycle: Some(CliR2OpSelectLifecyclePart {
            cad_face_edge_hole_bound: true,
            sketch_specs_bound: 5,
            list_and_inspect_human_json_ok: true,
            suppress_duplicate_reorder_remove_ok: true,
            invalid_selection_inputs_rejected: 4,
        }),
    };
    assert!(verify_r2_operations(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut s) = bad.strategies {
        s.added_strategy_count = 10;
    }
    assert!(verify_r2_operations(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut l) = bad.select_lifecycle {
        l.cad_face_edge_hole_bound = false;
    }
    assert!(verify_r2_operations(&bad).is_err());
}

#[test]
fn negative_r2_workholding_wizards_rejects_missing_fixture_or_wizard() {
    let ok = CliR2WorkholdingWizardsCapture {
        parametric: Some(CliR2WorkholdingParametricPart {
            fixture_kinds_added: ok_set(&[
                "vise",
                "clamp",
                "spoilboard",
                "vblock",
                "parallels",
                "block-123",
                "rotary",
            ]),
            list_human_and_json_ok: true,
            remove_human_and_json_ok: true,
            invalid_workholding_inputs_rejected: 6,
        }),
        plate_wizards: Some(CliR2WorkholdingPlateWizardsPart {
            plate_presets_verified: 5,
            pin_and_clamp_snapped_ok: true,
            flip_jig_wizard_ok: true,
            plate_flip_wizard_ok: true,
            soft_jaws_setup_and_stl_ok: true,
            human_and_json_ok: true,
            invalid_plate_inputs_rejected: 5,
        }),
    };
    assert!(verify_r2_workholding_wizards(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut p) = bad.parametric {
        p.fixture_kinds_added.remove("vblock");
    }
    assert!(verify_r2_workholding_wizards(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut w) = bad.plate_wizards {
        w.soft_jaws_setup_and_stl_ok = false;
    }
    assert!(verify_r2_workholding_wizards(&bad).is_err());
}

#[test]
fn negative_r2_project_keepout_rejects_failed_swap_or_keepout() {
    let ok = CliR2ProjectKeepoutCapture {
        project: Some(CliR2ProjectManagePart {
            created_3d_and_pure_2d_ok: true,
            info_human_and_json_ok: true,
            set_properties_ok: true,
            swap_machine_dry_run_and_apply_ok: true,
            model_add_list_remove_ok: true,
            canonical_save_ok: true,
            invalid_project_inputs_rejected: 4,
        }),
        keepout: Some(CliR2KeepoutManagePart {
            added_box_and_geom_keepouts: true,
            edited_and_cleared_ok: true,
            linked_unlinked_applied_ok: true,
            list_and_remove_human_json_ok: true,
            invalid_keepout_inputs_rejected: 4,
        }),
    };
    assert!(verify_r2_project_keepout(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut p) = bad.project {
        p.canonical_save_ok = false;
    }
    assert!(verify_r2_project_keepout(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut k) = bad.keepout {
        k.linked_unlinked_applied_ok = false;
    }
    assert!(verify_r2_project_keepout(&bad).is_err());
}

#[test]
fn negative_r2_profiles_rejects_missing_domain_or_builtin_mutation() {
    let rec = |d: &str| CliR2ProfileDomainRecord {
        domain: d.to_string(),
        list_and_inspect_human_json_ok: true,
        cloned_ok: true,
        edited_all_fields_ok: true,
        exported_and_imported_ok: true,
        deleted_ok: true,
        builtin_edit_and_delete_rejected: true,
        invalid_flag_inputs_rejected: 3,
    };
    let ok = CliR2ProfilesCapture {
        records: vec![rec("post-processor"), rec("machine-definition")],
    };
    assert!(verify_r2_profiles(&ok).is_ok());

    let mut bad = ok.clone();
    bad.records[0].builtin_edit_and_delete_rejected = false;
    assert!(verify_r2_profiles(&bad).is_err());

    let mut bad = ok;
    bad.records.pop();
    assert!(verify_r2_profiles(&bad).is_err());
}

#[test]
fn negative_r2_pipeline_verify_rejects_missing_cl_or_advisor_fix() {
    let ok = CliR2PipelineVerifyCapture {
        gen_inspect: Some(CliR2PipelineGenInspectPart {
            filtered_generate_passed: true,
            emitted_cl_bundle_valid: true,
            suppressed_op_reported: true,
            generate_filter_errors_rejected: 3,
            inspect_step_mesh_vector_ok: true,
            measure_faces_and_units_ok: true,
        }),
        advisor_reach_verify: Some(CliR2PipelineAdvisorReachVerifyPart {
            advisor_check_strict_failed_on_aggressive: true,
            advisor_fix_applied_count: 1,
            advisor_fix_human_and_json_ok: true,
            reach_tool_op_default_ok: true,
            reach_human_and_json_ok: true,
            verify_gcode_box_bounds_cyl_ok: true,
            verify_gcode_tool_specs_and_lib_ok: true,
            verify_gcode_human_warnings_and_errors_ok: true,
            invalid_pipeline_inputs_rejected: 6,
        }),
    };
    assert!(verify_r2_pipeline_verify(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut g) = bad.gen_inspect {
        g.emitted_cl_bundle_valid = false;
    }
    assert!(verify_r2_pipeline_verify(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut a) = bad.advisor_reach_verify {
        a.advisor_fix_applied_count = 0;
    }
    assert!(verify_r2_pipeline_verify(&bad).is_err());
}

#[test]
fn negative_r2_validate_sim_bundle_rejects_missing_ray_probe_or_bundle_roundtrip() {
    let ok = CliR2ValidateSimBundleCapture {
        validate_physics: Some(CliR2ValidatePhysicsPart {
            human_generate_physics_ok: true,
            json_physics_ok: true,
            strict_physics_rejected_aggressive: true,
            invalid_project_validation_failed: true,
        }),
        sim_build_reload_bundle: Some(CliR2SimBuildReloadBundlePart {
            tridexel_oblique_probe_and_human_metrics_ok: true,
            heightmap_oblique_probe_and_json_ok: true,
            initial_stock_from_part_ok: true,
            all_setups_carryover_human_ok: true,
            filtered_and_carryover_builds_ok: true,
            reload_step_inplace_human_and_json_ok: true,
            bundle_pack_and_unpack_ok: true,
            invalid_sim_and_build_inputs_rejected: 7,
        }),
    };
    assert!(verify_r2_validate_sim_bundle(&ok).is_ok());

    let mut bad = ok.clone();
    if let Some(ref mut v) = bad.validate_physics {
        v.strict_physics_rejected_aggressive = false;
    }
    assert!(verify_r2_validate_sim_bundle(&bad).is_err());

    let mut bad = ok;
    if let Some(ref mut s) = bad.sim_build_reload_bundle {
        s.bundle_pack_and_unpack_ok = false;
    }
    assert!(verify_r2_validate_sim_bundle(&bad).is_err());
}
