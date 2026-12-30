//! Negative assertion unit tests for Phase 42 Milestones `p42-m1`, `p42-m3`, and `p42-m5`:
//! Model/Setup scope separation, Multi-Model/Multi-Body, and Standalone Backplot verifiers.

use chip_cad::{BodyId, CadDocument, FaceId, ModelTransform, PartKey, SolidBody};
use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, OperationStatus, SetupModelTransform,
    SetupPartPlacement,
};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_math::{Aabb3, DVec2, DVec3};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, ValidationDiagnostic,
};
use chip_sim::{SimIssueKind, SimSeverity};

use super::{blank_backplot_obs, make_sim_diag};
use crate::{
    driver::DriverBundleRoundtripOutcome,
    steps::{
        cad::multi_body_step::{
            ExpectedBodySpec, verify_multibody_relative_placements,
            verify_multibody_selectable_entries, verify_reloaded_model_op_rebound_and_dirty,
            verify_sibling_body_undisturbed, verify_sibling_model_preserved_on_reload,
            verify_toolpath_aligned_with_moved_body,
        },
        gui::{
            LegacyPoseMigrationCapture, ModelPropertiesInspectCapture, SetupPoseInspectCapture,
            verify_legacy_pose_migration_outcome, verify_model_inspector_omits_setup_pose_controls,
            verify_model_inspector_shows_global_controls,
            verify_setup_inspector_displays_pose_controls,
        },
        setups::multi_model::{
            verify_carryover_relative_placement_warning, verify_setup_encloses_only_included_part,
            verify_shared_stock_encloses_parts, verify_target_part_gouge_identifies_part,
            verify_unpacked_chipz_multimodel_state,
        },
        simulation::standalone_backplot::{
            BackplotGuiSyncObservation, BackplotParseDiagObs, BackplotSimDiagObs,
            PendingBackplotProgram, verify_backplot_critical_kind_present,
            verify_backplot_diagnostic_exact_line, verify_backplot_diverse_program_accuracy,
            verify_backplot_flute_holder_plunge_present, verify_backplot_gui_cutter_sync,
            verify_backplot_gui_line_highlight, verify_backplot_material_removed,
            verify_backplot_unsupported_and_malformed_diagnostics,
            verify_backplot_zero_critical_crashes,
        },
    },
};

fn baseline_global_model_texts() -> Vec<String> {
    [
        "Fit View",
        "Inspect Entities",
        "Size (X × Y × Z)",
        "Z Range",
        "Model Role & Import Units",
        "Model Role",
        "Import Units",
        "Scale & Target Dimensions",
        "Lock Uniform Scale",
        "Uniform Scale",
        "Target Size X",
        "Edit orientation & placement in Setup Inspector",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

fn baseline_setup_pose_texts() -> Vec<String> {
    [
        "Model Orientation & Placement (This Setup)",
        "Y-Up -> Z-Up (+90 X)",
        "Center XY",
        "Drop Bottom to Z=0",
        "Align Top to Z=0",
        "Lay Flat on Face...",
        "Align Edge -> +X...",
        "Align Edge -> +Y...",
        "Reset Orientation & Placement",
        "Migrate Pose to Active Setup",
        "Clear Legacy Pose",
    ]
    .into_iter()
    .map(String::from)
    .collect()
}

#[test]
fn p42_m1_negative_model_inspector_shows_global_controls_rejects_missing_or_banned() {
    let base = ModelPropertiesInspectCapture {
        texts: baseline_global_model_texts(),
    };
    assert_rejects_mutations!(
        assertion: base,
        verify_model_inspector_shows_global_controls,
        [
            "missing Uniform Scale" => |c| c.texts.retain(|t| t != "Uniform Scale"),
            "missing Import Units" => |c| c.texts.retain(|t| t != "Import Units"),
            "banned Unicode glyph" => |c| c.texts.push("✓ Scale OK".into()),
        ]
    );
}

#[test]
fn p42_m1_negative_model_inspector_omits_setup_pose_controls_rejects_leaked_controls() {
    let base = ModelPropertiesInspectCapture {
        texts: baseline_global_model_texts(),
    };
    assert!(verify_model_inspector_omits_setup_pose_controls(&base).is_ok());
    for leaked in [
        "Quick Orientation & Placement (Active Setup)",
        "Lay Flat on Face...",
        "Align Edge -> +X...",
        "Center XY",
        "Drop Bottom to Z=0",
        "Migrate Pose to Active Setup",
        "Clear Legacy Pose",
    ] {
        let mut cap = base.clone();
        cap.texts.push(leaked.into());
        assert_step_assertion_err!(
            verify_model_inspector_omits_setup_pose_controls(&cap),
            leaked
        );
    }
}

#[test]
fn p42_m1_negative_setup_inspector_pose_controls_rejects_missing_pose_or_migration_ui() {
    let base = SetupPoseInspectCapture {
        texts: baseline_setup_pose_texts(),
        expect_legacy_banner: true,
    };
    assert_rejects_mutations!(
        assertion: base,
        verify_setup_inspector_displays_pose_controls,
        [
            "missing Lay Flat" => |c| c.texts.retain(|t| t != "Lay Flat on Face..."),
            "missing Migrate Pose" => |c| c.texts.retain(|t| t != "Migrate Pose to Active Setup"),
        ]
    );
}

#[test]
fn p42_m1_negative_legacy_pose_migration_rejects_wrong_setup1_altered_setup2_or_clobbered_scale() {
    let setup_2_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 60.0], [-10.0, 5.0, 0.0]);
    let base = LegacyPoseMigrationCapture {
        expected_legacy_rotate_deg: [45.0, -15.0, 30.0],
        expected_legacy_translate_mm: [8.0, -6.0, 4.0],
        expected_preserved_scale: [1.5; 3],
        setup_2_pose_before: setup_2_pose,
        model_transform_changed: true,
        fit_camera_requested: true,
        legacy_model_transform_after: ModelTransform {
            rotate_deg: [0.0; 3],
            translate_mm: [0.0; 3],
            scale: [1.5; 3],
            mirror_x: false,
        },
        setup_1_pose_after: SetupModelTransform::with_euler_deg(
            [45.0, -15.0, 30.0],
            [8.0, -6.0, 4.0],
        ),
        setup_2_pose_after: setup_2_pose,
    };
    assert_rejects_mutations!(
        assertion: base,
        verify_legacy_pose_migration_outcome,
        [
            "Setup 1 pose not copied" => |c| c.setup_1_pose_after = SetupModelTransform::IDENTITY,
            "Setup 2 altered" => |c| c.setup_2_pose_after = SetupModelTransform::with_euler_deg([45.0, -15.0, 30.0], [8.0, -6.0, 4.0]),
            "legacy pose not zeroed" => |c| c.legacy_model_transform_after.rotate_deg = [45.0, 0.0, 0.0],
            "scale clobbered" => |c| c.legacy_model_transform_after.scale = [1.0; 3],
            "model_transform_changed false" => |c| c.model_transform_changed = false,
        ]
    );
}

#[test]
fn p42_m5_negative_backplot_verifiers_reject_defective_observations() {
    let mut clean_obs = blank_backplot_obs();
    clean_obs.label = "clean".into();
    clean_obs.total_segments = 12;
    clean_obs.section_count = 1;
    clean_obs.tool_numbers_used = vec![1];
    clean_obs.stock_size_mm = [80.0, 60.0, 20.0];
    clean_obs.total_time_sec = 12.0;
    clean_obs.cutting_distance_mm = 100.0;
    clean_obs.rapid_distance_mm = 50.0;
    clean_obs.removed_volume_mm3 = 450.0;

    assert_rejects_mutations!(
        assertion_fields: clean_obs,
        verify_backplot_material_removed,
        [removed_volume_mm3 = 0.0, total_segments = 0]
    );
    assert_rejects_mutations!(
        assertion: clean_obs,
        verify_backplot_zero_critical_crashes,
        [|c| { c.passed = false; c.critical_error_count = 1; }]
    );

    let mut crashed = clean_obs.clone();
    crashed.passed = false;
    crashed.critical_error_count = 1;

    let mut rapid_obs = crashed.clone();
    rapid_obs.sim_diagnostics.push(BackplotSimDiagObs {
        severity: SimSeverity::CriticalError,
        kind: SimIssueKind::RapidIntoStock,
        source_line: Some(8),
        source_gcode: Some("G0 X30 Y10 Z-4".into()),
        location_wcs: DVec3::new(30.0, 10.0, -4.0),
        message: "rapid crash".into(),
    });
    assert!(
        verify_backplot_critical_kind_present(&rapid_obs, SimIssueKind::RapidIntoStock).is_ok()
    );
    assert!(
        verify_backplot_diagnostic_exact_line(&rapid_obs, SimIssueKind::RapidIntoStock, &[8])
            .is_ok()
    );
    assert_step_assertion_err!(verify_backplot_diagnostic_exact_line(
        &rapid_obs,
        SimIssueKind::RapidIntoStock,
        &[99]
    ));
    assert_step_assertion_err!(verify_backplot_critical_kind_present(
        &clean_obs,
        SimIssueKind::TargetModelGouge
    ));
    assert_step_assertion_err!(verify_backplot_flute_holder_plunge_present(&rapid_obs));

    let prog = |label: &str, expected_units, expected_rotary_axis| PendingBackplotProgram {
        label: label.into(),
        gcode_text: String::new(),
        expected_units,
        expected_rotary_axis,
    };
    let bad_batch = vec![
        (
            prog("inch", Some(UnitsFallback::Inches), None),
            clean_obs.clone(),
        ),
        (prog("a", None, None), clean_obs.clone()),
        (prog("b", None, None), clean_obs.clone()),
        (prog("c", None, Some('A')), clean_obs),
    ];
    assert_step_assertion_err!(verify_backplot_diverse_program_accuracy(&bad_batch));

    let mut parse_obs = crashed;
    parse_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::UnsupportedCode,
        code: Some("G41".into()),
        message: "G41 unsupported".into(),
        raw_line: "G41 D1".into(),
    });
    assert_step_assertion_err!(verify_backplot_unsupported_and_malformed_diagnostics(
        &parse_obs,
        &[2, 3],
        &[8]
    ));

    let good_gui = BackplotGuiSyncObservation {
        expected_diag_line: 8,
        expected_picked_line: 7,
        diag_active_line: Some(8),
        picked_active_line: Some(7),
        diag_cutter_tip_wcs: Some(DVec3::new(32.0, 12.0, -4.0)),
        picked_cutter_tip_wcs: Some(DVec3::new(20.0, 0.0, -2.0)),
        expected_diag_tip_wcs: DVec3::new(32.0, 12.0, -4.0),
        expected_picked_tip_wcs: DVec3::new(20.0, 0.0, -2.0),
        preview_highlighted_diag_line: true,
        preview_highlighted_picked_line: true,
        project_unmutated: true,
    };
    assert_rejects_mutations!(
        assertion: good_gui,
        verify_backplot_gui_cutter_sync,
        [
            "project mutated" => |g| g.project_unmutated = false,
            "stale tip" => |g| g.picked_cutter_tip_wcs = g.diag_cutter_tip_wcs,
        ]
    );
    assert_rejects_mutations!(
        assertion_fields: good_gui,
        verify_backplot_gui_line_highlight,
        [picked_active_line = Some(99)]
    );
}

#[test]
fn p42_m3_negative_multibody_and_multimodel_verifiers_reject_defective_states() {
    let mut doc = CadDocument::empty();
    doc.bodies.push(SolidBody {
        id: BodyId(0),
        name: "B1".into(),
        step_entity_id: None,
        occurrence_key: None,
        faces: vec![FaceId(0)],
        edges: Vec::new(),
        aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 5.0)),
    });
    let one_pl = vec![SetupPartPlacement::for_body(
        "model_1",
        0,
        Some("B1".into()),
    )];
    assert_step_assertion_err!(verify_multibody_selectable_entries(&doc, &one_pl, 2));
    assert_step_assertion_err!(verify_multibody_relative_placements(
        &doc,
        &[ExpectedBodySpec {
            name: "B1".into(),
            expected_min: DVec3::new(20.0, 0.0, 0.0),
            expected_max: DVec3::new(30.0, 10.0, 5.0),
        }],
        0.05,
    ));
    assert_step_assertion_err!(verify_sibling_body_undisturbed(
        &doc,
        &PartKey::model_body("model_1", 1),
        &Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 5.0)),
        0.05,
    ));

    assert!(
        verify_toolpath_aligned_with_moved_body(
            DVec2::new(-10.0, 25.0),
            DVec2::new(-10.0, 25.0),
            DVec2::new(10.0, 10.0),
            1.0
        )
        .is_ok()
    );
    assert_step_assertion_err!(verify_toolpath_aligned_with_moved_body(
        DVec2::new(10.0, 10.0),
        DVec2::new(-10.0, 25.0),
        DVec2::new(10.0, 10.0),
        1.0
    ));

    let mut op_a = Operation::new("op_a", "Drill A", OperationKind::DrillBore);
    op_a.runtime_status = OperationStatus::Clean;
    assert_step_assertion_err!(verify_reloaded_model_op_rebound_and_dirty(
        &op_a,
        &doc,
        DVec2::new(5.0, 5.0),
        0.05
    ));

    let mut proj = ProjectDocument::new("Test");
    let sib_pl = SetupPartPlacement::new("part_b");
    proj.setups[0].part_placements = vec![sib_pl.clone()];
    let mut op_b = Operation::new("op_b", "Drill B", OperationKind::DrillBore);
    op_b.runtime_status = OperationStatus::Clean;
    assert!(verify_sibling_model_preserved_on_reload(&proj, "part_b", &sib_pl, &op_b, &[]).is_ok());
    op_b.runtime_status = OperationStatus::Dirty;
    assert_step_assertion_err!(verify_sibling_model_preserved_on_reload(
        &proj,
        "part_b",
        &sib_pl,
        &op_b,
        &[]
    ));
    let mut altered_pl = sib_pl;
    altered_pl.included = false;
    op_b.runtime_status = OperationStatus::Clean;
    assert_step_assertion_err!(verify_sibling_model_preserved_on_reload(
        &proj,
        "part_b",
        &altered_pl,
        &op_b,
        &[]
    ));

    let bb_a = Aabb3::new(DVec3::ZERO, DVec3::new(30.0, 20.0, 10.0));
    let bb_b = Aabb3::new(DVec3::new(80.0, 0.0, 0.0), DVec3::new(110.0, 20.0, 10.0));
    let stock_only_a = Aabb3::new(DVec3::new(-2.0, -2.0, 0.0), DVec3::new(32.0, 22.0, 11.0));
    let stock_both = Aabb3::new(DVec3::new(-2.0, -2.0, 0.0), DVec3::new(112.0, 22.0, 11.0));
    assert!(
        verify_shared_stock_encloses_parts(&stock_both, &[bb_a, bb_b], 2.0, 1.0, 0.0, 0.05).is_ok()
    );
    assert_step_assertion_err!(verify_shared_stock_encloses_parts(
        &stock_only_a,
        &[bb_a, bb_b],
        2.0,
        1.0,
        0.0,
        0.05
    ));
    assert!(
        verify_setup_encloses_only_included_part(
            "Setup 1",
            &stock_only_a,
            (DVec2::ZERO, DVec2::new(30.0, 20.0)),
            &bb_a,
            &bb_b,
            [2.0, 1.0, 0.0]
        )
        .is_ok()
    );
    assert_step_assertion_err!(verify_setup_encloses_only_included_part(
        "Setup 1",
        &stock_both,
        (DVec2::ZERO, DVec2::new(110.0, 20.0)),
        &bb_a,
        &bb_b,
        [2.0, 1.0, 0.0]
    ));

    let mut orig_p = ProjectDocument::new("Orig");
    orig_p
        .models
        .push(ModelEntry::new("part_a", "part_a.step", "aaa"));
    orig_p
        .models
        .push(ModelEntry::new("part_b", "part_b.step", "bbb"));
    let mut bad_unpacked = orig_p.clone();
    bad_unpacked.models.pop();
    let bad_rt = DriverBundleRoundtripOutcome {
        model_count: 1,
        custom_post_count: 0,
        custom_machine_count: 0,
        unpacked_project: bad_unpacked,
        extract_dir: std::env::temp_dir(),
    };
    assert_step_assertion_err!(verify_unpacked_chipz_multimodel_state(&orig_p, &bad_rt));

    let mut gouge = make_sim_diag(
        SimIssueKind::TargetModelGouge,
        SimSeverity::CriticalError,
        "op_1",
    );
    gouge.part_name = Some("PartB".into());
    assert_rejects_mutations!(
        assertion_fields: gouge,
        |g| verify_target_part_gouge_identifies_part(std::slice::from_ref(g), "PartB"),
        [part_name = None, part_name = Some("PartA".into())]
    );

    let rep = |msg: &str| ProjectValidationReport {
        diagnostics: vec![ValidationDiagnostic {
            severity: DiagnosticSeverity::Warning,
            scope: "setup_2".into(),
            message: msg.into(),
        }],
    };
    assert!(
        verify_carryover_relative_placement_warning(&rep(
            "Stock carryover from setup_1 to setup_2 has mismatched relative part placements"
        ))
        .is_ok()
    );
    assert_step_assertion_err!(verify_carryover_relative_placement_warning(&rep(
        "Tool flute length is short"
    )));
    let _unused_sel: Option<GeometrySelectionItem> = None;
}
