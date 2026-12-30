//! Deterministic negative-assertion unit tests for CLI human terminal reports,
//! tool preset CRUD/faults, operation suppression/edit flags, `inspect --expand`, specialty
//! cutters, profile `--from-file` edits, workholding flags, keep-out clear/unlink, and sketches.

use super::assert_step_param_hygiene;
use crate::{
    driver::cli_mcp_authoring_types::{
        CliInspectExpandObs, CliKeepoutFlagObs, CliMachineEditObs, CliOpEditFlagsObs,
        CliOpSuppressedObs, CliPostEditObs, CliPresetFaultObs, CliPresetMutationObs,
        CliSetupWcsEditObs, CliSketchOptionObs, CliSpecialtyCutterObs, CliSpecialtyEditObs,
        CliTerminalReportObs, CliWorkholdingFlagObs,
    },
    steps::{
        cli_reports_and_options::{
            verify_cli_inspect_expand, verify_cli_keepout_cleared, verify_cli_keepout_unlinked,
            verify_cli_machine_edit, verify_cli_measure_unit_report,
            verify_cli_op_cam_human_report, verify_cli_op_edit_flags, verify_cli_op_suppressed,
            verify_cli_op_unsuppressed, verify_cli_post_edit, verify_cli_preset_added,
            verify_cli_preset_deleted, verify_cli_preset_fault, verify_cli_profile_human_report,
            verify_cli_project_human_report, verify_cli_setup_sketch_human_report,
            verify_cli_setup_wcs_edit, verify_cli_sketch_option, verify_cli_specialty_cutter,
            verify_cli_specialty_edit, verify_cli_tool_human_report, verify_cli_workholding_flag,
        },
        params::{
            CliHumanOpCamReportCmd, CliHumanProfileReportCmd, CliHumanProjectReportCmd,
            CliHumanSetupSketchReportCmd, CliHumanToolReportCmd, CliInspectExpandMode,
            CliInvalidPresetFault, CliMeasureDisplayUnit, CliOpEditFlagKind, CliPresetLibraryScope,
            CliSketchCreationOption, CliSpecialtyCutterKind, CliSpecialtyEditKind,
            CliWorkholdingFlagOption,
        },
    },
};

#[test]
fn cli_reports_and_flags_step_param_enums_satisfy_kebab_hygiene() {
    assert_step_param_hygiene::<CliHumanProjectReportCmd>();
    assert_step_param_hygiene::<CliHumanProfileReportCmd>();
    assert_step_param_hygiene::<CliHumanToolReportCmd>();
    assert_step_param_hygiene::<CliHumanSetupSketchReportCmd>();
    assert_step_param_hygiene::<CliHumanOpCamReportCmd>();
    assert_step_param_hygiene::<CliMeasureDisplayUnit>();
    assert_step_param_hygiene::<CliPresetLibraryScope>();
    assert_step_param_hygiene::<CliInvalidPresetFault>();
    assert_step_param_hygiene::<CliOpEditFlagKind>();
    assert_step_param_hygiene::<CliInspectExpandMode>();
    assert_step_param_hygiene::<CliSpecialtyCutterKind>();
    assert_step_param_hygiene::<CliSpecialtyEditKind>();
    assert_step_param_hygiene::<CliWorkholdingFlagOption>();
    assert_step_param_hygiene::<CliSketchCreationOption>();
}

#[test]
fn cli_human_terminal_report_verifiers_reject_defects() {
    let base_proj = CliTerminalReportObs {
        command_label: "project info".to_string(),
        exit_code: 0,
        stdout: "Project: Job 1 | Schema v3 | 1 setup".to_string(),
        stderr: String::new(),
        unit: None,
    };
    assert_rejects_mutations!(
        assertion: base_proj,
        |o| verify_cli_project_human_report(o, CliHumanProjectReportCmd::ProjectInfo),
        [
            "nonzero exit" => |o| o.exit_code = 1,
            "empty stdout" => |o| o.stdout.clear(),
            "json stdout" => |o| o.stdout = "{\"project\":\"Job 1\"}".to_string(),
            "unrelated text" => |o| o.stdout = "done".to_string(),
        ]
    );

    let base_prof = CliTerminalReportObs {
        command_label: "machines list".to_string(),
        exit_code: 0,
        stdout: "ID Travel (mm)\ngeneric 300x300x100".to_string(),
        stderr: String::new(),
        unit: None,
    };
    assert_rejects_mutations!(
        assertion: base_prof,
        |o| verify_cli_profile_human_report(o, CliHumanProfileReportCmd::MachinesList),
        [
            "missing generic" => |o| o.stdout = "Travel (mm)".to_string(),
            "json output" => |o| o.stdout = "[{\"id\":\"generic\"}]".to_string(),
        ]
    );

    let base_tool = CliTerminalReportObs {
        command_label: "tools calc".to_string(),
        exit_code: 0,
        stdout: "RPM: 9549 | Feed: 859 mm/min | Thinning: 1.4x".to_string(),
        stderr: String::new(),
        unit: None,
    };
    assert_rejects_mutations!(
        assertion: base_tool,
        |o| verify_cli_tool_human_report(o, CliHumanToolReportCmd::Calc),
        [
            "missing rpm" => |o| o.stdout = "Feed: 859 mm/min".to_string(),
            "nonzero exit" => |o| o.exit_code = 2,
        ]
    );

    let base_sk = CliTerminalReportObs {
        command_label: "sketch inspect".to_string(),
        exit_code: 0,
        stdout: "Sketch sk_report: 1 entity, 1 region".to_string(),
        stderr: String::new(),
        unit: None,
    };
    assert_rejects_mutations!(
        assertion: base_sk,
        |o| verify_cli_setup_sketch_human_report(o, CliHumanSetupSketchReportCmd::SketchInspect),
        [
            "missing sketch id" => |o| o.stdout = "1 entity, 1 region".to_string(),
        ]
    );

    let base_cam = CliTerminalReportObs {
        command_label: "op inspect-toolpath".to_string(),
        exit_code: 0,
        stdout: "=== Toolpath Inspection: Face [op_1] ===\nSegments: 12".to_string(),
        stderr: String::new(),
        unit: None,
    };
    assert_rejects_mutations!(
        assertion: base_cam,
        |o| verify_cli_op_cam_human_report(o, CliHumanOpCamReportCmd::OpInspectToolpath),
        [
            "missing segments" => |o| o.stdout = "Toolpath Inspection".to_string(),
        ]
    );

    let base_meas = CliTerminalReportObs {
        command_label: "measure".to_string(),
        exit_code: 0,
        stdout: "Bore diameter: 0.3937 in".to_string(),
        stderr: String::new(),
        unit: Some(CliMeasureDisplayUnit::Inch),
    };
    assert_rejects_mutations!(
        assertion: base_meas,
        |o| verify_cli_measure_unit_report(o, CliMeasureDisplayUnit::Inch),
        [
            "wrong unit tag" => |o| o.unit = Some(CliMeasureDisplayUnit::Mm),
            "missing in suffix" => |o| o.stdout = "Bore diameter: 10.0 mm".to_string(),
        ]
    );
}

#[test]
fn cli_presets_op_controls_and_specialty_cutter_verifiers_reject_defects() {
    let base_add = CliPresetMutationObs {
        scope: CliPresetLibraryScope::Project,
        exit_code: 0,
        stdout: "Saved preset 'p1'".to_string(),
        preset_id: "p1".to_string(),
        present_after: true,
    };
    assert_rejects_mutations!(
        assertion: base_add,
        |o| verify_cli_preset_added(o, CliPresetLibraryScope::Project),
        [
            "wrong scope" => |o| o.scope = CliPresetLibraryScope::Global,
            "nonzero exit" => |o| o.exit_code = 1,
            "absent after reload" => |o| o.present_after = false,
            "empty stdout" => |o| o.stdout.clear(),
        ]
    );

    let base_del = CliPresetMutationObs {
        scope: CliPresetLibraryScope::Global,
        exit_code: 0,
        stdout: "Deleted preset 'p1'".to_string(),
        preset_id: "p1".to_string(),
        present_after: false,
    };
    assert_rejects_mutations!(
        assertion: base_del,
        |o| verify_cli_preset_deleted(o, CliPresetLibraryScope::Global),
        [
            "wrong scope" => |o| o.scope = CliPresetLibraryScope::Project,
            "still present" => |o| o.present_after = true,
        ]
    );

    let base_fault = CliPresetFaultObs {
        fault: CliInvalidPresetFault::UnknownPresetId,
        exit_code: 1,
        stderr: "error: preset 'no_such_preset_999' not found".to_string(),
        stdout: String::new(),
    };
    assert_rejects_mutations!(
        assertion: base_fault,
        |o| verify_cli_preset_fault(o, CliInvalidPresetFault::UnknownPresetId),
        [
            "zero exit" => |o| o.exit_code = 0,
            "wrong fault" => |o| o.fault = CliInvalidPresetFault::MissingMaterial,
            "unrelated error" => |o| o.stderr = "disk full".to_string(),
        ]
    );

    let base_sup = CliOpSuppressedObs {
        exit_code: 0,
        stdout: "Suppressed operation 'op_1'".to_string(),
        persisted_suppressed: true,
    };
    assert_rejects_mutations!(
        assertion: base_sup,
        verify_cli_op_suppressed,
        [
            "not suppressed" => |o| o.persisted_suppressed = false,
            "missing stdout word" => |o| o.stdout = "ok".to_string(),
        ]
    );
    let base_unsup = CliOpSuppressedObs {
        exit_code: 0,
        stdout: "Unsuppressed operation 'op_1'".to_string(),
        persisted_suppressed: false,
    };
    assert_rejects_mutations!(
        assertion: base_unsup,
        verify_cli_op_unsuppressed,
        [
            "still suppressed" => |o| o.persisted_suppressed = true,
            "missing stdout word" => |o| o.stdout = "ok".to_string(),
        ]
    );

    let base_flags = CliOpEditFlagsObs {
        flag_group: CliOpEditFlagKind::MachiningBoundary,
        exit_code: 0,
        rest_is_prev_tool: false,
        rest_prev_dia_mm: None,
        boundary_is_silhouette: true,
        containment_is_inside: true,
        feed_opt_enabled: false,
        feed_opt_chip_thinning: false,
    };
    assert_rejects_mutations!(
        assertion: base_flags,
        |o| verify_cli_op_edit_flags(o, CliOpEditFlagKind::MachiningBoundary),
        [
            "not silhouette" => |o| o.boundary_is_silhouette = false,
            "not inside" => |o| o.containment_is_inside = false,
            "nonzero exit" => |o| o.exit_code = 1,
        ]
    );

    let base_exp = CliInspectExpandObs {
        mode: CliInspectExpandMode::CoaxialHoles,
        exit_code: 0,
        expand_mode_slug: "coaxial_holes".to_string(),
        has_topology_expansion: true,
        stdout: "Topology expansion: coaxial_holes".to_string(),
    };
    assert_rejects_mutations!(
        assertion: base_exp,
        |o| verify_cli_inspect_expand(o, CliInspectExpandMode::CoaxialHoles),
        [
            "wrong slug" => |o| o.expand_mode_slug = "coplanar".to_string(),
            "missing expansion" => |o| o.has_topology_expansion = false,
            "empty stdout" => |o| o.stdout.clear(),
        ]
    );

    let base_cut = CliSpecialtyCutterObs {
        cutter: CliSpecialtyCutterKind::TaperedBall,
        exit_code: 0,
        added_tool_id: "spec_tapered_ball".to_string(),
        cutting_diameter_mm: 1.5,
        geometry_kind_matches: true,
    };
    assert_rejects_mutations!(
        assertion: base_cut,
        |o| verify_cli_specialty_cutter(o, CliSpecialtyCutterKind::TaperedBall),
        [
            "wrong kind" => |o| o.geometry_kind_matches = false,
            "zero diameter" => |o| o.cutting_diameter_mm = 0.0,
        ]
    );
}

#[test]
fn cli_profile_workholding_keepout_and_sketch_verifiers_reject_defects() {
    let base_mach = CliMachineEditObs {
        exit_code: 0,
        machine_id: "bdd_shop_mill".to_string(),
        expected_max_rpm: 20000.0,
        observed_max_rpm: 20000.0,
        observed_travel_x_mm: 340.0,
        observed_accel_mm_s2: 650.0,
    };
    assert_rejects_mutations!(
        assertion: base_mach,
        |o| verify_cli_machine_edit(o, 20000.0),
        [
            "wrong rpm" => |o| o.observed_max_rpm = 12000.0,
            "wrong travel" => |o| o.observed_travel_x_mm = 200.0,
            "wrong accel" => |o| o.observed_accel_mm_s2 = 300.0,
        ]
    );

    let base_post = CliPostEditObs {
        exit_code: 0,
        post_id: "bdd_shop_post".to_string(),
        expand_drill_cycles: true,
        expected_max_line_length: 80,
        observed_max_line_length: Some(80),
    };
    assert_rejects_mutations!(
        assertion: base_post,
        |o| verify_cli_post_edit(o, 80),
        [
            "drill cycles false" => |o| o.expand_drill_cycles = false,
            "wrong line length" => |o| o.observed_max_line_length = Some(120),
            "missing line length" => |o| o.observed_max_line_length = None,
        ]
    );

    let base_wh = CliWorkholdingFlagObs {
        option: CliWorkholdingFlagOption::JawThickness,
        exit_code: 0,
        rotary_has_base_plate: None,
        rotary_chuck_end_positive: None,
        setup_count_after_flip: Some(1),
        vise_jaw_thickness_mm: Some(22.5),
    };
    assert_rejects_mutations!(
        assertion: base_wh,
        |o| verify_cli_workholding_flag(o, CliWorkholdingFlagOption::JawThickness),
        [
            "wrong jaw thickness" => |o| o.vise_jaw_thickness_mm = Some(18.0),
            "missing jaw thickness" => |o| o.vise_jaw_thickness_mm = None,
        ]
    );

    let base_ko = CliKeepoutFlagObs {
        exit_code: 0,
        selection_count: 0,
        fixture_id_count: 0,
        linked_keepout_count: 0,
    };
    assert_rejects_mutations!(
        assertion: base_ko,
        verify_cli_keepout_cleared,
        [
            "non-zero selections" => |o| o.selection_count = 1,
            "non-zero fixtures" => |o| o.fixture_id_count = 1,
        ]
    );
    assert_rejects_mutations!(
        assertion: base_ko,
        verify_cli_keepout_unlinked,
        [
            "still linked" => |o| o.linked_keepout_count = 1,
        ]
    );

    let base_sk = CliSketchOptionObs {
        option: CliSketchCreationOption::FaceAnchor,
        exit_code: 0,
        has_planar_face_anchor: true,
        is_wcs_projected_origin: true,
        has_polyline_entity: false,
        has_text_entity: false,
        region_or_stroke_count: 0,
    };
    assert_rejects_mutations!(
        assertion: base_sk,
        |o| verify_cli_sketch_option(o, CliSketchCreationOption::FaceAnchor),
        [
            "not planar face" => |o| o.has_planar_face_anchor = false,
            "wrong origin mode" => |o| o.is_wcs_projected_origin = false,
        ]
    );

    let base_sp_edit = CliSpecialtyEditObs {
        cutter: CliSpecialtyEditKind::TaperedBall,
        exit_code: 0,
        updated_flutes: 4,
        updated_diameter_or_tip_mm: 2.5,
    };
    assert_rejects_mutations!(
        assertion: base_sp_edit,
        |o| verify_cli_specialty_edit(o, CliSpecialtyEditKind::TaperedBall),
        [
            "wrong cutter" => |o| o.cutter = CliSpecialtyEditKind::Ball,
            "wrong flutes" => |o| o.updated_flutes = 2,
            "zero diameter" => |o| o.updated_diameter_or_tip_mm = 0.0,
        ]
    );

    let base_wcs = CliSetupWcsEditObs {
        exit_code: 0,
        wcs_slot_label: "G55".to_string(),
        flip_z: true,
        clock_deg: 90.0,
        stdout: "Updated setup 0 WCS".to_string(),
    };
    assert_rejects_mutations!(
        assertion: base_wcs,
        verify_cli_setup_wcs_edit,
        [
            "wrong slot" => |o| o.wcs_slot_label = "G54".to_string(),
            "flip_z false" => |o| o.flip_z = false,
            "wrong clock" => |o| o.clock_deg = 0.0,
            "empty stdout" => |o| o.stdout.clear(),
        ]
    );
}
