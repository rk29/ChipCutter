//! Negative assertion unit tests for Phase 44 Milestone `p44-m5`:
//! all 7 CLI full-subcommand-parity `Then` verifiers and real `chip_cli::run_from_args` error paths.

use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};

use crate::steps::cli_full_parity::{
    OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture, ValidateSimMeasureCapture,
    VerifyGcodeFlagsCapture, WorkholdingSamplesCapture, verify_gcode_strict_crash_failure_capture,
    verify_gcode_valid_report_and_mesh_capture, verify_op_keepout_crud_capture,
    verify_project_setup_crud_capture, verify_tools_full_crud_capture,
    verify_validate_sim_measure_capture, verify_workholding_samples_capture,
};

#[test]
fn p44_m5_negative_project_setup_crud_verifier() {
    assert_rejects_mutations!(
        assertion: ProjectSetupCrudCapture {
            machine_swapped_to: "carvera-air".into(),
            expected_machine_id: "carvera-air".into(),
            model_added_and_listed: true,
            model_removed_cleanly: true,
            setup_added_id: "setup_2".into(),
            setup_duplicated_and_removed: true,
            setup_reordered: true,
            rotary_configured: true,
            post_overridden_to: "linuxcnc".into(),
            target_bodies_configured: true,
            reloaded_machine_matches: true,
            reloaded_setup_count: 2,
            expected_setup_count: 2,
        },
        verify_project_setup_crud_capture,
        [
            |c| c.machine_swapped_to = "generic".into(),
            |c| c.model_added_and_listed = false,
            |c| c.model_removed_cleanly = false,
            |c| c.setup_added_id.clear(),
            |c| c.setup_duplicated_and_removed = false,
            |c| c.setup_reordered = false,
            |c| c.rotary_configured = false,
            |c| c.post_overridden_to = "grbl".into(),
            |c| c.target_bodies_configured = false,
            |c| c.reloaded_machine_matches = false,
            |c| c.reloaded_setup_count = 1,
        ]
    );
}

#[test]
fn p44_m5_negative_op_keepout_crud_verifier() {
    assert_rejects_mutations!(
        assertion_fields: OpKeepoutCrudCapture {
            op_listed_and_inspected: true,
            op_selection_updated: true,
            op_suppress_unsuppress_roundtrip: true,
            op_duplicated_reordered_removed: true,
            keepout_added_and_listed: true,
            keepout_edited_accurately: true,
            keepout_linked_and_unlinked: true,
            keepout_applied_to_setup: true,
            temp_keepout_removed: true,
            ..Default::default()
        },
        verify_op_keepout_crud_capture,
        [
            op_listed_and_inspected = false,
            op_selection_updated = false,
            op_suppress_unsuppress_roundtrip = false,
            op_duplicated_reordered_removed = false,
            keepout_added_and_listed = false,
            keepout_edited_accurately = false,
            keepout_linked_and_unlinked = false,
            keepout_applied_to_setup = false,
            temp_keepout_removed = false,
        ]
    );
}

#[test]
fn p44_m5_negative_tools_full_crud_verifier() {
    assert_rejects_mutations!(
        assertion_fields: ToolsFullCrudCapture {
            materials_listed_count: 13,
            tool_inspected: true,
            tool_edited: true,
            tool_duplicated: true,
            preset_added_and_deleted: true,
            in_use_remove_refused: true,
            synced_from_machine: true,
            unused_pruned_count: 4,
            forced_remove_succeeded: true,
            forced_remove_detached_op: true,
            ..Default::default()
        },
        verify_tools_full_crud_capture,
        [
            materials_listed_count = 0,
            tool_inspected = false,
            tool_edited = false,
            tool_duplicated = false,
            preset_added_and_deleted = false,
            in_use_remove_refused = false,
            synced_from_machine = false,
            unused_pruned_count = 0,
            forced_remove_succeeded = false,
            forced_remove_detached_op = false,
        ]
    );
}

#[test]
fn p44_m5_negative_workholding_samples_verifier() {
    assert_rejects_mutations!(
        assertion_fields: WorkholdingSamplesCapture {
            custom_fixture_attached: true,
            custom_fixture_listed: true,
            custom_fixture_removed: true,
            post_catalog_count: 4,
            post_inspected_grbl: true,
            sample_step_generated: true,
            sample_step_face_count: 12,
            sample_step_bounds_valid: true,
            ..Default::default()
        },
        verify_workholding_samples_capture,
        [
            custom_fixture_attached = false,
            custom_fixture_listed = false,
            custom_fixture_removed = false,
            post_catalog_count = 0,
            post_inspected_grbl = false,
            sample_step_generated = false,
            sample_step_face_count = 0,
            sample_step_bounds_valid = false,
        ]
    );
}

#[test]
fn p44_m5_negative_verify_gcode_verifiers() {
    let base = VerifyGcodeFlagsCapture {
        valid_exit_zero: true,
        valid_report_written: true,
        valid_report_passed: true,
        stock_stl_exported: true,
        stock_stl_triangle_count: 400,
        tool_library_resolved: true,
        target_comparison_ran: true,
        units_fallback_inches_detected: true,
        arc_ijk_absolute_passed: true,
        strict_warning_exit_nonzero: true,
        strict_crash_exit_nonzero: true,
        strict_crash_critical_count: 1,
        ..Default::default()
    };
    assert_rejects_mutations!(
        assertion_fields: base,
        verify_gcode_valid_report_and_mesh_capture,
        [
            valid_exit_zero = false,
            valid_report_written = false,
            valid_report_passed = false,
            stock_stl_exported = false,
            stock_stl_triangle_count = 0,
            tool_library_resolved = false,
            target_comparison_ran = false,
            units_fallback_inches_detected = false,
            arc_ijk_absolute_passed = false,
        ]
    );
    assert_rejects_mutations!(
        assertion_fields: base,
        verify_gcode_strict_crash_failure_capture,
        [
            strict_warning_exit_nonzero = false,
            strict_crash_exit_nonzero = false,
            strict_crash_critical_count = 0,
        ]
    );
}

#[test]
fn p44_m5_negative_validate_sim_measure_verifier() {
    assert_rejects_mutations!(
        assertion_fields: ValidateSimMeasureCapture {
            validate_generate_passed: true,
            sim_benchmark_passed: true,
            sim_benchmark_has_timing: true,
            sim_stock_stl_exported: true,
            sim_stock_stl_triangle_count: 256,
            measure_entities_hole_count: 2,
            measured_bore1_dia_mm: 10.0,
            expected_bore1_dia_mm: 10.0,
            measured_bore2_dia_mm: 8.0,
            expected_bore2_dia_mm: 8.0,
            measured_spacing_mm: 32.0,
            expected_spacing_mm: 32.0,
        },
        verify_validate_sim_measure_capture,
        [
            validate_generate_passed = false,
            sim_benchmark_passed = false,
            sim_benchmark_has_timing = false,
            sim_stock_stl_exported = false,
            sim_stock_stl_triangle_count = 0,
            measure_entities_hole_count = 1,
            measured_bore1_dia_mm = 11.5,
            measured_bore2_dia_mm = 6.5,
            measured_spacing_mm = 35.0,
        ]
    );
}

#[test]
fn p44_m5_cli_negative_error_exit_codes() {
    let Ok(dir) = create_private_temp_extract_dir("bdd_p44_m5_neg_cli") else {
        panic!("create temp dir failed");
    };
    let _guard = TempExtractGuard::new(dir.clone());
    let proj_path = dir.join("neg.chip.toml");
    if let Err(err) = ProjectDocument::new("Negative CLI Test").save_to_path(&proj_path) {
        panic!("save neg project failed: {err}");
    }
    let proj_arg = proj_path.to_string_lossy().into_owned();

    for args in [
        &[
            "chipcutter",
            "setup",
            "remove",
            proj_arg.as_str(),
            "--setup",
            "nonexistent_setup_id",
        ][..],
        &[
            "chipcutter",
            "op",
            "inspect",
            proj_arg.as_str(),
            "--op",
            "nonexistent_op_id",
        ][..],
        &[
            "chipcutter",
            "keepout",
            "remove",
            proj_arg.as_str(),
            "--id",
            "nonexistent_keepout_id",
        ][..],
        &[
            "chipcutter",
            "workholding",
            "remove",
            proj_arg.as_str(),
            "--id",
            "nonexistent_fixture_id",
        ][..],
        &[
            "chipcutter",
            "verify-gcode",
            proj_arg.as_str(),
            "--units-fallback",
            "furlongs",
        ][..],
    ] {
        assert!(!chip_cli::run_from_args(args.iter().copied()).success());
    }
}
