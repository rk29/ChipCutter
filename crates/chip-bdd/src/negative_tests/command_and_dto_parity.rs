//! Deterministic negative-assertion unit tests proving every `Then` verifier in
//! `steps::surface_command_parity` accepts valid observations and fails on missing, inverted, or defective
//! state.

use chip_cad::MeshUnitKind;
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
    Operation, OperationKind, StrategyParams,
};
use chip_math::{DVec2, ParamLength};
use chip_project::{
    MachineLibraryDriftReport, ModelEntry, ProjectDocument, ToolDriftEntry,
    reports::{
        AdvisorFixReportJson, BuildFileSummaryJson, BuildSummaryJson, ClExportBundle,
        ClExportOperation, ClExportSetup, GenerateReportJson, ProjectSimReportJson,
        SetupSimReportJson, VerifyGcodeReportJson,
    },
};
use chip_tools::{ToolId, default_starter_tool_library};
use serde_json::Value;

use crate::{
    driver::surface_command_parity_types::{
        AdvisorFixScopeObs, CUSTOM_GLOBAL_TOOL_ID, CanonicalDtoObs, CliCompletenessObs,
        DesktopSafetyGateObs, MachineLibraryObs, McpParityObs,
    },
    steps::{
        params::{
            CanonicalDtoReportKind, CliCompletenessFault, CliKeepoutCompletenessAction,
            CliSketchCompletenessAction, CliWorkholdingCompletenessAction, MachineSetupCatalogKind,
        },
        surface_command_parity::{
            cli_completeness::{
                verify_cli_completeness_fault_rejected, verify_cli_keepout_persisted,
                verify_cli_materialized_preset_present, verify_cli_model_unit_override_persisted,
                verify_cli_op_tabs_persisted, verify_cli_sketch_persisted,
                verify_cli_workholding_persisted,
            },
            dto_advisor_gui::{
                verify_advisor_fix_applied_at_least_one, verify_advisor_fix_applied_zero,
                verify_advisor_fix_has_remaining_warnings, verify_canonical_dto_deserializes,
                verify_desktop_backplot_has_sim_error, verify_desktop_batch_export_blocked,
                verify_desktop_batch_export_emitted_with_warning,
                verify_desktop_validation_reports_travel_limit,
            },
            machine_library_resync::{
                verify_builtin_mutation_rejected_read_only, verify_custom_entry_absent,
                verify_custom_entry_persisted, verify_dependent_desktop_op_dirty,
                verify_loaded_desktop_zero_pending_history,
                verify_non_destructive_drift_identifies_tool, verify_observed_project_tool_dia,
            },
            mcp_parity::{
                verify_mcp_carryover_build_passed, verify_mcp_carryover_provenance_warning,
                verify_mcp_filtered_advisor_single_op, verify_mcp_fixture_clearance_matches,
                verify_mcp_missing_fixture_rejected,
            },
        },
    },
};

fn blank_cli_obs(doc: ProjectDocument, detail_id: &str) -> CliCompletenessObs {
    CliCompletenessObs {
        reloaded_project: doc,
        json_output: Value::Null,
        detail_id: detail_id.to_string(),
        exit_code: 0,
        stderr: String::new(),
    }
}

#[test]
fn cli_workholding_verifiers_accept_valid_and_reject_defective_state() {
    // EditFixture
    let mut doc = ProjectDocument::new("WH");
    let mut f = FixtureBody::default_toe_clamp("c1", "Updated Clamp", DVec2::ZERO, 0.0);
    f.clearance_margin = ParamLength::from_mm(3.25);
    doc.setups[0].fixtures.push(f.clone());
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "c1"),
            CliWorkholdingCompletenessAction::EditFixture
        )
        .is_ok()
    );
    doc.setups[0].fixtures[0].name = "Wrong Name".to_string();
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "c1"),
            CliWorkholdingCompletenessAction::EditFixture
        )
        .is_err()
    );

    // DuplicateFixture
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "c2"),
            CliWorkholdingCompletenessAction::DuplicateFixture
        )
        .is_err()
    );
    doc.setups[0].fixtures.push(f);
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "c2"),
            CliWorkholdingCompletenessAction::DuplicateFixture
        )
        .is_ok()
    );

    // ReorderFixture
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "c1"),
            CliWorkholdingCompletenessAction::ReorderFixture
        )
        .is_ok()
    );
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), "other"),
            CliWorkholdingCompletenessAction::ReorderFixture
        )
        .is_err()
    );

    // SetAutoAvoid
    doc.setups[0].auto_avoid_fixtures_on_rapids = true;
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc.clone(), ""),
            CliWorkholdingCompletenessAction::SetAutoAvoid
        )
        .is_err()
    );
    doc.setups[0].auto_avoid_fixtures_on_rapids = false;
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(doc, ""),
            CliWorkholdingCompletenessAction::SetAutoAvoid
        )
        .is_ok()
    );

    // Plate hardware (remove, edit-pin, edit-clamp)
    let mut pdoc = ProjectDocument::new("Plate");
    let mut plate =
        FixtureBody::default_fixture_plate("p1", "Plate", FixturePlatePreset::SmwMetric20mm);
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin Edited",
            GridCoord::new(0, 0),
            6.0,
            9.5,
            false,
        ));
        let mut cl = FixturePlateClamp::default_at(
            "cl_1",
            "Edited Plate Clamp",
            GridCoord::new(0, 1),
            180.0,
            6.0,
        );
        cl.nose_overhang = ParamLength::from_mm(7.5);
        clamps.push(cl);
    }
    pdoc.setups[0].fixtures.push(plate);
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(pdoc.clone(), "pin_1"),
            CliWorkholdingCompletenessAction::EditPlatePin
        )
        .is_ok()
    );
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(pdoc.clone(), "cl_1"),
            CliWorkholdingCompletenessAction::EditPlateClamp
        )
        .is_ok()
    );
    // Still has 1 pin -> RemovePlateHardware must reject
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(pdoc.clone(), "pin_1"),
            CliWorkholdingCompletenessAction::RemovePlateHardware
        )
        .is_err()
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut pdoc.setups[0].fixtures[0].kind {
        pins.clear();
        clamps[0].name = "Wrong".to_string();
    }
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(pdoc.clone(), "pin_1"),
            CliWorkholdingCompletenessAction::RemovePlateHardware
        )
        .is_ok()
    );
    assert!(
        verify_cli_workholding_persisted(
            &blank_cli_obs(pdoc, "cl_1"),
            CliWorkholdingCompletenessAction::EditPlateClamp
        )
        .is_err()
    );
}

#[test]
fn cli_op_keepout_sketch_model_and_fault_verifiers_reject_defective_state() {
    // Tabs
    let mut doc = ProjectDocument::new("Tabs");
    let mut op = Operation::new("c1", "Contour", OperationKind::Contour2D);
    if let Some(StrategyParams::Contour2D(ref mut c)) = op.strategy {
        c.tabs.enabled = true;
        c.tabs.placement = chip_cam::TabPlacementMode::Automatic {
            count: 4,
            by_spacing: true,
            target_spacing: ParamLength::from_mm(25.0),
        };
    }
    doc.setups[0].operations.push(op);
    assert!(verify_cli_op_tabs_persisted(&blank_cli_obs(doc.clone(), "c1"), 25.0).is_ok());
    assert!(verify_cli_op_tabs_persisted(&blank_cli_obs(doc.clone(), "c1"), 40.0).is_err());

    // Materialized preset
    doc.tools = default_starter_tool_library().tools;
    let real_pid = doc.tools[0].presets[0].id.clone();
    assert!(verify_cli_materialized_preset_present(&blank_cli_obs(doc.clone(), &real_pid)).is_ok());
    assert!(
        verify_cli_materialized_preset_present(&blank_cli_obs(doc.clone(), "missing")).is_err()
    );

    // Keepout
    assert!(
        verify_cli_keepout_persisted(
            &blank_cli_obs(doc.clone(), "ko_1"),
            CliKeepoutCompletenessAction::PromoteToShared
        )
        .is_err()
    );
    assert!(
        verify_cli_keepout_persisted(
            &blank_cli_obs(doc.clone(), "ko_1"),
            CliKeepoutCompletenessAction::DetachToLocal
        )
        .is_err()
    );
    assert!(
        verify_cli_keepout_persisted(
            &blank_cli_obs(doc.clone(), "ko_1"),
            CliKeepoutCompletenessAction::ReorderShared
        )
        .is_err()
    );

    // Sketch
    assert!(
        verify_cli_sketch_persisted(
            &blank_cli_obs(doc.clone(), "sk1"),
            CliSketchCompletenessAction::RemoveSketch
        )
        .is_ok()
    );
    assert!(
        verify_cli_sketch_persisted(
            &blank_cli_obs(doc.clone(), "sk1"),
            CliSketchCompletenessAction::DuplicateSketch
        )
        .is_err()
    );
    assert!(
        verify_cli_sketch_persisted(
            &blank_cli_obs(doc.clone(), "sk1"),
            CliSketchCompletenessAction::ReorderSketch
        )
        .is_err()
    );
    assert!(
        verify_cli_sketch_persisted(
            &blank_cli_obs(doc.clone(), "sk1"),
            CliSketchCompletenessAction::EditSketch
        )
        .is_err()
    );
    assert!(
        verify_cli_sketch_persisted(
            &blank_cli_obs(doc.clone(), "e1"),
            CliSketchCompletenessAction::DuplicateEntity
        )
        .is_err()
    );

    // Model unit override
    let mut m = ModelEntry::new("m1", "a.step", "abc");
    doc.models.push(m.clone());
    assert!(verify_cli_model_unit_override_persisted(&blank_cli_obs(doc.clone(), "m1")).is_err());
    m.unit_override = Some(MeshUnitKind::Inch);
    doc.models[0] = m;
    assert!(verify_cli_model_unit_override_persisted(&blank_cli_obs(doc.clone(), "m1")).is_ok());

    // Fault exit code
    let mut fault_obs = blank_cli_obs(doc, "");
    assert!(
        verify_cli_completeness_fault_rejected(&fault_obs, CliCompletenessFault::UnknownModelEdit)
            .is_err()
    );
    fault_obs.exit_code = 1;
    fault_obs.stderr = "model not found".to_string();
    assert!(
        verify_cli_completeness_fault_rejected(&fault_obs, CliCompletenessFault::UnknownModelEdit)
            .is_ok()
    );
}

#[test]
fn mcp_parity_verifiers_accept_valid_and_reject_defective_state() {
    let good = McpParityObs {
        fixture_clearance_mm: Some(3.5),
        carryover_setups_passed: 2,
        carryover_used_tridexel: true,
        provenance_warnings: vec!["Untrusted custom_proj_grbl post profile".to_string()],
        filtered_op_count: Some(1),
        rejected: true,
        error_message: "fixture not found".to_string(),
    };
    assert!(verify_mcp_fixture_clearance_matches(&good, 3.5).is_ok());
    assert!(verify_mcp_fixture_clearance_matches(&good, 1.0).is_err());
    assert!(verify_mcp_carryover_build_passed(&good).is_ok());
    assert!(verify_mcp_carryover_provenance_warning(&good).is_ok());
    assert!(verify_mcp_filtered_advisor_single_op(&good).is_ok());
    assert!(verify_mcp_missing_fixture_rejected(&good).is_ok());

    let bad = McpParityObs::default();
    assert!(verify_mcp_fixture_clearance_matches(&bad, 3.5).is_err());
    assert!(verify_mcp_carryover_build_passed(&bad).is_err());
    assert!(verify_mcp_carryover_provenance_warning(&bad).is_err());
    assert!(verify_mcp_filtered_advisor_single_op(&bad).is_err());
    assert!(verify_mcp_missing_fixture_rejected(&bad).is_err());
}

#[test]
fn advisor_dto_and_desktop_safety_gate_verifiers_reject_defective_state() {
    let zero_adv = AdvisorFixScopeObs {
        applied_count: 0,
        remaining_warning_count: 2,
        remaining_critical_count: 0,
    };
    assert!(verify_advisor_fix_applied_zero(&zero_adv).is_ok());
    assert!(verify_advisor_fix_has_remaining_warnings(&zero_adv).is_ok());
    assert!(verify_advisor_fix_applied_at_least_one(&zero_adv).is_err());

    let fixed_adv = AdvisorFixScopeObs {
        applied_count: 2,
        remaining_warning_count: 0,
        remaining_critical_count: 0,
    };
    assert!(verify_advisor_fix_applied_zero(&fixed_adv).is_err());
    assert!(verify_advisor_fix_has_remaining_warnings(&fixed_adv).is_err());
    assert!(verify_advisor_fix_applied_at_least_one(&fixed_adv).is_ok());

    // Canonical DTO rejection on malformed JSON or empty required fields
    let bad_dto = CanonicalDtoObs {
        kind: CanonicalDtoReportKind::GenerateReport,
        raw_json: "{}".to_string(),
        adapter_name_present: false,
    };
    assert!(
        verify_canonical_dto_deserializes(&bad_dto, CanonicalDtoReportKind::GenerateReport)
            .is_err()
    );
    assert!(
        verify_canonical_dto_deserializes(&bad_dto, CanonicalDtoReportKind::BuildSummary).is_err()
    );

    let gen_json = serde_json::to_string(&GenerateReportJson {
        project_name: "Test".to_string(),
        passed: true,
        generated_count: 1,
        cached_count: 0,
        error_count: 0,
        warning_count: 0,
        total_est_time_sec: 1.0,
        emitted_cl_path: None,
        operations: Vec::new(),
        setup_summaries: Vec::new(),
        executed_op_ids: Vec::new(),
        errors: Vec::new(),
    })
    .unwrap_or_default();
    assert!(
        verify_canonical_dto_deserializes(
            &CanonicalDtoObs {
                kind: CanonicalDtoReportKind::GenerateReport,
                raw_json: gen_json,
                adapter_name_present: false,
            },
            CanonicalDtoReportKind::GenerateReport
        )
        .is_ok()
    );

    // Ensure all 6 DTO types are covered against invalid payloads
    for kind in [
        CanonicalDtoReportKind::ClExportBundle,
        CanonicalDtoReportKind::BuildSummary,
        CanonicalDtoReportKind::AdvisorFixReport,
        CanonicalDtoReportKind::VerifyGcodeReport,
        CanonicalDtoReportKind::ProjectSimReport,
    ] {
        let broken = CanonicalDtoObs {
            kind,
            raw_json: "{\"broken\":true}".to_string(),
            adapter_name_present: false,
        };
        assert!(verify_canonical_dto_deserializes(&broken, kind).is_err());
    }
    let _type_refs = (
        std::any::type_name::<ClExportBundle>(),
        std::any::type_name::<ClExportSetup>(),
        std::any::type_name::<ClExportOperation>(),
        std::any::type_name::<BuildSummaryJson>(),
        std::any::type_name::<BuildFileSummaryJson>(),
        std::any::type_name::<AdvisorFixReportJson>(),
        std::any::type_name::<VerifyGcodeReportJson>(),
        std::any::type_name::<ProjectSimReportJson>(),
        std::any::type_name::<SetupSimReportJson>(),
    );

    // Desktop safety gates
    let bad_gate = DesktopSafetyGateObs::default();
    assert!(verify_desktop_backplot_has_sim_error(&bad_gate).is_err());
    assert!(verify_desktop_validation_reports_travel_limit(&bad_gate).is_err());
    assert!(verify_desktop_batch_export_blocked(&bad_gate).is_err());
    assert!(verify_desktop_batch_export_emitted_with_warning(&bad_gate).is_err());

    let good_gate = DesktopSafetyGateObs {
        backplot_sim_error_count: 2,
        validation_messages: vec!["setup_1: exceeds machine travel envelope".to_string()],
        export_blocked: true,
        export_unverified_warning_recorded: true,
        exported_file_count: 1,
    };
    assert!(verify_desktop_backplot_has_sim_error(&good_gate).is_ok());
    assert!(verify_desktop_validation_reports_travel_limit(&good_gate).is_ok());
    assert!(verify_desktop_batch_export_blocked(&good_gate).is_ok());
    assert!(verify_desktop_batch_export_emitted_with_warning(&good_gate).is_ok());
}

#[test]
fn machine_library_and_drift_verifiers_accept_valid_and_reject_defective_state() {
    let empty = MachineLibraryObs::default();
    assert!(verify_custom_entry_persisted(&empty, MachineSetupCatalogKind::GlobalTool).is_err());
    assert!(
        verify_builtin_mutation_rejected_read_only(&empty, MachineSetupCatalogKind::UserMachine)
            .is_err()
    );
    assert!(verify_custom_entry_absent(&empty, MachineSetupCatalogKind::UserPost).is_err());
    assert!(verify_observed_project_tool_dia(&empty, 6.0).is_err());
    assert!(verify_dependent_desktop_op_dirty(&empty).is_err());
    assert!(verify_loaded_desktop_zero_pending_history(&empty).is_err());
    assert!(verify_non_destructive_drift_identifies_tool(&empty).is_err());

    let good = MachineLibraryObs {
        catalog_kind: Some(MachineSetupCatalogKind::GlobalTool),
        entry_id: CUSTOM_GLOBAL_TOOL_ID.to_string(),
        entry_present: true,
        rejected_read_only: true,
        error_message: "read-only".to_string(),
        observed_project_tool_dia_mm: Some(5.25),
        dependent_op_dirty: true,
        pending_edit_history_len: 0,
        drift_report: Some(MachineLibraryDriftReport {
            machine_id: "generic".to_string(),
            tool_drifts: vec![ToolDriftEntry {
                tool_id: ToolId(CUSTOM_GLOBAL_TOOL_ID.to_string()),
                tool_name: "Shop Custom".to_string(),
                changed_fields: vec!["diameter_mm".to_string()],
                details: vec!["diameter_mm: 5.25 -> 8.00".to_string()],
            }],
            machine_field_drifts: Vec::new(),
        }),
        drift_prompt_shown: true,
    };
    assert!(verify_custom_entry_persisted(&good, MachineSetupCatalogKind::GlobalTool).is_ok());
    assert!(verify_custom_entry_persisted(&good, MachineSetupCatalogKind::UserPost).is_err());
    assert!(
        verify_builtin_mutation_rejected_read_only(&good, MachineSetupCatalogKind::GlobalTool)
            .is_ok()
    );
    assert!(verify_observed_project_tool_dia(&good, 5.25).is_ok());
    assert!(verify_observed_project_tool_dia(&good, 8.0).is_err());
    assert!(verify_dependent_desktop_op_dirty(&good).is_ok());
    assert!(verify_loaded_desktop_zero_pending_history(&good).is_ok());
    assert!(verify_non_destructive_drift_identifies_tool(&good).is_ok());

    let deleted = MachineLibraryObs {
        catalog_kind: Some(MachineSetupCatalogKind::UserPost),
        entry_present: false,
        ..Default::default()
    };
    assert!(verify_custom_entry_absent(&deleted, MachineSetupCatalogKind::UserPost).is_ok());
}
