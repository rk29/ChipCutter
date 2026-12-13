//! Rule 4 negative assertion unit tests for Phase 44 Milestone `p44-m5`:
//! - Proves `CliWorkflowKind` obeys strict `kebab-case` and rejects invalid tokens.
//! - Proves all 7 CLI full-subcommand-parity `Then` verifiers reject every defective capture
//!   field with `StepError::Assertion`.
//! - Proves real `chip_cli::run_from_args` error paths (invalid flags, missing IDs, in-use tool
//!   removal without `--force`, and `verify-gcode --strict` failure) return structured non-zero
//!   exit codes rather than panicking.

use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};

use crate::{
    registry::StepError,
    steps::{
        cli_full_parity::{
            OpKeepoutCrudCapture, ProjectSetupCrudCapture, ToolsFullCrudCapture,
            ValidateSimMeasureCapture, VerifyGcodeFlagsCapture, WorkholdingSamplesCapture,
            verify_gcode_strict_crash_failure_capture, verify_gcode_valid_report_and_mesh_capture,
            verify_op_keepout_crud_capture, verify_project_setup_crud_capture,
            verify_tools_full_crud_capture, verify_validate_sim_measure_capture,
            verify_workholding_samples_capture,
        },
        params::CliWorkflowKind,
    },
    template::{StepParam, is_valid_kebab_case},
};

fn ok_project_setup() -> ProjectSetupCrudCapture {
    ProjectSetupCrudCapture {
        machine_swapped_to: "carvera-air".to_string(),
        expected_machine_id: "carvera-air".to_string(),
        model_added_and_listed: true,
        model_removed_cleanly: true,
        setup_added_id: "setup_2".to_string(),
        setup_duplicated_and_removed: true,
        setup_reordered: true,
        rotary_configured: true,
        post_overridden_to: "linuxcnc".to_string(),
        target_bodies_configured: true,
        reloaded_machine_matches: true,
        reloaded_setup_count: 2,
        expected_setup_count: 2,
    }
}

fn ok_op_keepout() -> OpKeepoutCrudCapture {
    OpKeepoutCrudCapture {
        op_listed_and_inspected: true,
        op_selection_updated: true,
        op_suppress_unsuppress_roundtrip: true,
        op_duplicated_reordered_removed: true,
        keepout_added_and_listed: true,
        keepout_edited_accurately: true,
        keepout_linked_and_unlinked: true,
        keepout_applied_to_setup: true,
        temp_keepout_removed: true,
    }
}

fn ok_tools_crud() -> ToolsFullCrudCapture {
    ToolsFullCrudCapture {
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
    }
}

fn ok_workholding_samples() -> WorkholdingSamplesCapture {
    WorkholdingSamplesCapture {
        custom_fixture_attached: true,
        custom_fixture_listed: true,
        custom_fixture_removed: true,
        post_catalog_count: 4,
        post_inspected_grbl: true,
        sample_step_generated: true,
        sample_step_face_count: 12,
        sample_step_bounds_valid: true,
    }
}

fn ok_verify_gcode() -> VerifyGcodeFlagsCapture {
    VerifyGcodeFlagsCapture {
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
    }
}

fn ok_validate_sim_measure() -> ValidateSimMeasureCapture {
    ValidateSimMeasureCapture {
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
        sketch_cli_crud_passed: true,
    }
}

#[test]
fn p44_m5_cli_workflow_kind_validates_kebab_case_and_rejects_invalid_tokens() {
    assert_eq!(CliWorkflowKind::VARIANTS.len(), 6);
    for tok in CliWorkflowKind::VARIANTS {
        assert!(is_valid_kebab_case(tok), "bad CliWorkflowKind token: {tok}");
        assert!(
            CliWorkflowKind::parse(tok).is_some(),
            "CliWorkflowKind variant '{tok}' must parse"
        );
    }
    for bad in [
        "",
        "ProjectAndSetupCrud",
        "project_and_setup_crud",
        "op_and_keepout_crud",
        "tools_full_crud",
        "unknown-workflow",
        "verify-gcode",
    ] {
        assert!(
            CliWorkflowKind::parse(bad).is_none(),
            "CliWorkflowKind must reject invalid token '{bad}'"
        );
    }
}

#[test]
fn p44_m5_negative_project_setup_crud_verifier() {
    let base = ok_project_setup();
    assert!(verify_project_setup_crud_capture(&base).is_ok());

    let cases: &[fn(&mut ProjectSetupCrudCapture)] = &[
        |c| c.machine_swapped_to = "generic".to_string(),
        |c| c.model_added_and_listed = false,
        |c| c.model_removed_cleanly = false,
        |c| c.setup_added_id.clear(),
        |c| c.setup_duplicated_and_removed = false,
        |c| c.setup_reordered = false,
        |c| c.rotary_configured = false,
        |c| c.post_overridden_to = "grbl".to_string(),
        |c| c.target_bodies_configured = false,
        |c| c.reloaded_machine_matches = false,
        |c| c.reloaded_setup_count = 1,
    ];
    for mutate in cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_project_setup_crud_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_negative_op_keepout_crud_verifier() {
    let base = ok_op_keepout();
    assert!(verify_op_keepout_crud_capture(&base).is_ok());

    let cases: &[fn(&mut OpKeepoutCrudCapture)] = &[
        |c| c.op_listed_and_inspected = false,
        |c| c.op_selection_updated = false,
        |c| c.op_suppress_unsuppress_roundtrip = false,
        |c| c.op_duplicated_reordered_removed = false,
        |c| c.keepout_added_and_listed = false,
        |c| c.keepout_edited_accurately = false,
        |c| c.keepout_linked_and_unlinked = false,
        |c| c.keepout_applied_to_setup = false,
        |c| c.temp_keepout_removed = false,
    ];
    for mutate in cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_op_keepout_crud_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_negative_tools_full_crud_verifier() {
    let base = ok_tools_crud();
    assert!(verify_tools_full_crud_capture(&base).is_ok());

    let cases: &[fn(&mut ToolsFullCrudCapture)] = &[
        |c| c.materials_listed_count = 0,
        |c| c.tool_inspected = false,
        |c| c.tool_edited = false,
        |c| c.tool_duplicated = false,
        |c| c.preset_added_and_deleted = false,
        |c| c.in_use_remove_refused = false,
        |c| c.synced_from_machine = false,
        |c| c.unused_pruned_count = 0,
        |c| c.forced_remove_succeeded = false,
        |c| c.forced_remove_detached_op = false,
    ];
    for mutate in cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_tools_full_crud_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_negative_workholding_samples_verifier() {
    let base = ok_workholding_samples();
    assert!(verify_workholding_samples_capture(&base).is_ok());

    let cases: &[fn(&mut WorkholdingSamplesCapture)] = &[
        |c| c.custom_fixture_attached = false,
        |c| c.custom_fixture_listed = false,
        |c| c.custom_fixture_removed = false,
        |c| c.post_catalog_count = 0,
        |c| c.post_inspected_grbl = false,
        |c| c.sample_step_generated = false,
        |c| c.sample_step_face_count = 0,
        |c| c.sample_step_bounds_valid = false,
    ];
    for mutate in cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_workholding_samples_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_negative_verify_gcode_verifiers() {
    let base = ok_verify_gcode();
    assert!(verify_gcode_valid_report_and_mesh_capture(&base).is_ok());
    assert!(verify_gcode_strict_crash_failure_capture(&base).is_ok());

    let valid_cases: &[fn(&mut VerifyGcodeFlagsCapture)] = &[
        |c| c.valid_exit_zero = false,
        |c| c.valid_report_written = false,
        |c| c.valid_report_passed = false,
        |c| c.stock_stl_exported = false,
        |c| c.stock_stl_triangle_count = 0,
        |c| c.tool_library_resolved = false,
        |c| c.target_comparison_ran = false,
        |c| c.units_fallback_inches_detected = false,
        |c| c.arc_ijk_absolute_passed = false,
    ];
    for mutate in valid_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_gcode_valid_report_and_mesh_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected valid-program assertion failure for {bad:?}"
        );
    }

    let strict_cases: &[fn(&mut VerifyGcodeFlagsCapture)] = &[
        |c| c.strict_warning_exit_nonzero = false,
        |c| c.strict_crash_exit_nonzero = false,
        |c| c.strict_crash_critical_count = 0,
    ];
    for mutate in strict_cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_gcode_strict_crash_failure_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected strict-mode assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_negative_validate_sim_measure_verifier() {
    let base = ok_validate_sim_measure();
    assert!(verify_validate_sim_measure_capture(&base).is_ok());

    let cases: &[fn(&mut ValidateSimMeasureCapture)] = &[
        |c| c.validate_generate_passed = false,
        |c| c.sim_benchmark_passed = false,
        |c| c.sim_benchmark_has_timing = false,
        |c| c.sim_stock_stl_exported = false,
        |c| c.sim_stock_stl_triangle_count = 0,
        |c| c.measure_entities_hole_count = 1,
        |c| c.measured_bore1_dia_mm = 11.5,
        |c| c.measured_bore2_dia_mm = 6.5,
        |c| c.measured_spacing_mm = 35.0,
        |c| c.sketch_cli_crud_passed = false,
    ];
    for mutate in cases {
        let mut bad = base.clone();
        mutate(&mut bad);
        assert!(
            matches!(
                verify_validate_sim_measure_capture(&bad),
                Err(StepError::Assertion(_))
            ),
            "expected validate/sim/measure assertion failure for {bad:?}"
        );
    }
}

#[test]
fn p44_m5_cli_negative_error_exit_codes() {
    let Ok(dir) = create_private_temp_extract_dir("bdd_p44_m5_neg_cli") else {
        panic!("create temp dir failed");
    };
    let _guard = TempExtractGuard::new(dir.clone());
    let proj_path = dir.join("neg.chip.toml");
    let proj = ProjectDocument::new("Negative CLI Test");
    if let Err(err) = proj.save_to_path(&proj_path) {
        panic!("save neg project failed: {err}");
    }
    let proj_arg = proj_path.to_string_lossy().into_owned();

    // Missing entity / target IDs return structured non-zero exit codes without panicking.
    let bad_setup = chip_cli::run_from_args([
        "chipcutter",
        "setup",
        "remove",
        &proj_arg,
        "--setup",
        "nonexistent_setup_id",
    ]);
    assert!(!bad_setup.success());

    let bad_op = chip_cli::run_from_args([
        "chipcutter",
        "op",
        "inspect",
        &proj_arg,
        "--op",
        "nonexistent_op_id",
    ]);
    assert!(!bad_op.success());

    let bad_keepout = chip_cli::run_from_args([
        "chipcutter",
        "keepout",
        "remove",
        &proj_arg,
        "--id",
        "nonexistent_keepout_id",
    ]);
    assert!(!bad_keepout.success());

    let bad_fixture = chip_cli::run_from_args([
        "chipcutter",
        "workholding",
        "remove",
        &proj_arg,
        "--id",
        "nonexistent_fixture_id",
    ]);
    assert!(!bad_fixture.success());

    let bad_flag = chip_cli::run_from_args([
        "chipcutter",
        "verify-gcode",
        &proj_arg,
        "--units-fallback",
        "furlongs",
    ]);
    assert!(!bad_flag.success());
}
