//! Rule 4 negative assertion unit tests for Phase 42 Milestone `p42-m1`:
//! proves every new Model Properties & Setup Properties scope-separation `verify_*` assertion
//! fails deterministically with `StepError::Assertion` when the corresponding defect is injected.

use chip_cad::ModelTransform;
use chip_cam::SetupModelTransform;

use crate::{
    registry::StepError,
    steps::gui::{
        LegacyPoseMigrationCapture, ModelPropertiesInspectCapture, SetupPoseInspectCapture,
        verify_legacy_pose_migration_outcome, verify_model_inspector_omits_setup_pose_controls,
        verify_model_inspector_shows_global_controls,
        verify_setup_inspector_displays_pose_controls,
    },
};

fn baseline_global_model_texts() -> Vec<String> {
    vec![
        "Fit View".into(),
        "Inspect Entities".into(),
        "Size (X × Y × Z)".into(),
        "Z Range".into(),
        "Model Role & Import Units".into(),
        "Model Role".into(),
        "Import Units".into(),
        "Scale & Target Dimensions".into(),
        "Lock Uniform Scale".into(),
        "Uniform Scale".into(),
        "Target Size X".into(),
        "Edit orientation & placement in Setup Inspector".into(),
    ]
}

fn baseline_setup_pose_texts() -> Vec<String> {
    vec![
        "Model Orientation & Placement (This Setup)".into(),
        "Y-Up -> Z-Up (+90 X)".into(),
        "Center XY".into(),
        "Drop Bottom to Z=0".into(),
        "Align Top to Z=0".into(),
        "Lay Flat on Face...".into(),
        "Align Edge -> +X...".into(),
        "Align Edge -> +Y...".into(),
        "Reset Orientation & Placement".into(),
        "Migrate Pose to Active Setup".into(),
        "Clear Legacy Pose".into(),
    ]
}

fn baseline_migration_capture() -> LegacyPoseMigrationCapture {
    let setup_2_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 60.0], [-10.0, 5.0, 0.0]);
    LegacyPoseMigrationCapture {
        expected_legacy_rotate_deg: [45.0, -15.0, 30.0],
        expected_legacy_translate_mm: [8.0, -6.0, 4.0],
        expected_preserved_scale: [1.5, 1.5, 1.5],
        setup_2_pose_before: setup_2_pose,
        model_transform_changed: true,
        fit_camera_requested: true,
        legacy_model_transform_after: ModelTransform {
            rotate_deg: [0.0; 3],
            translate_mm: [0.0; 3],
            scale: [1.5, 1.5, 1.5],
        },
        setup_1_pose_after: SetupModelTransform::with_euler_deg(
            [45.0, -15.0, 30.0],
            [8.0, -6.0, 4.0],
        ),
        setup_2_pose_after: setup_2_pose,
    }
}

#[test]
fn p42_m1_negative_model_inspector_shows_global_controls_rejects_missing_or_banned() {
    // Baseline passes
    assert!(
        verify_model_inspector_shows_global_controls(&ModelPropertiesInspectCapture {
            texts: baseline_global_model_texts(),
        })
        .is_ok()
    );

    // Defect 1: missing Uniform Scale
    let mut missing_scale = baseline_global_model_texts();
    missing_scale.retain(|t| t != "Uniform Scale");
    assert!(matches!(
        verify_model_inspector_shows_global_controls(&ModelPropertiesInspectCapture {
            texts: missing_scale,
        }),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: missing Import Units
    let mut missing_units = baseline_global_model_texts();
    missing_units.retain(|t| t != "Import Units");
    assert!(matches!(
        verify_model_inspector_shows_global_controls(&ModelPropertiesInspectCapture {
            texts: missing_units,
        }),
        Err(StepError::Assertion(_))
    ));

    // Defect 3: banned Unicode glyph rendered
    let mut with_banned = baseline_global_model_texts();
    with_banned.push("✓ Scale OK".into());
    assert!(matches!(
        verify_model_inspector_shows_global_controls(&ModelPropertiesInspectCapture {
            texts: with_banned,
        }),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p42_m1_negative_model_inspector_omits_setup_pose_controls_rejects_leaked_controls() {
    // Baseline passes
    assert!(
        verify_model_inspector_omits_setup_pose_controls(&ModelPropertiesInspectCapture {
            texts: baseline_global_model_texts(),
        })
        .is_ok()
    );

    for leaked in [
        "Quick Orientation & Placement (Active Setup)",
        "Lay Flat on Face...",
        "Align Edge -> +X...",
        "Center XY",
        "Drop Bottom to Z=0",
        "Migrate Pose to Active Setup",
        "Clear Legacy Pose",
    ] {
        let mut texts = baseline_global_model_texts();
        texts.push(leaked.to_string());
        assert!(
            matches!(
                verify_model_inspector_omits_setup_pose_controls(&ModelPropertiesInspectCapture {
                    texts,
                }),
                Err(StepError::Assertion(_))
            ),
            "verifier must reject leaked setup control '{leaked}'"
        );
    }
}

#[test]
fn p42_m1_negative_setup_inspector_pose_controls_rejects_missing_pose_or_migration_ui() {
    // Baseline passes
    assert!(
        verify_setup_inspector_displays_pose_controls(&SetupPoseInspectCapture {
            texts: baseline_setup_pose_texts(),
            expect_legacy_banner: true,
        })
        .is_ok()
    );

    // Defect 1: Setup Inspector drops Lay Flat on Face button
    let mut missing_lay_flat = baseline_setup_pose_texts();
    missing_lay_flat.retain(|t| t != "Lay Flat on Face...");
    assert!(matches!(
        verify_setup_inspector_displays_pose_controls(&SetupPoseInspectCapture {
            texts: missing_lay_flat,
            expect_legacy_banner: true,
        }),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: Setup Inspector omits conditional Migrate Pose to Active Setup button when expected
    let mut missing_migrate = baseline_setup_pose_texts();
    missing_migrate.retain(|t| t != "Migrate Pose to Active Setup");
    assert!(matches!(
        verify_setup_inspector_displays_pose_controls(&SetupPoseInspectCapture {
            texts: missing_migrate,
            expect_legacy_banner: true,
        }),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn p42_m1_negative_legacy_pose_migration_rejects_wrong_setup1_altered_setup2_or_clobbered_scale() {
    // Baseline passes
    assert!(verify_legacy_pose_migration_outcome(&baseline_migration_capture()).is_ok());

    // Defect 1: Setup 1 pose was not copied
    let mut bad_s1 = baseline_migration_capture();
    bad_s1.setup_1_pose_after = SetupModelTransform::IDENTITY;
    assert!(matches!(
        verify_legacy_pose_migration_outcome(&bad_s1),
        Err(StepError::Assertion(_))
    ));

    // Defect 2: Setup 2 was altered by Setup 1 migration
    let mut bad_s2 = baseline_migration_capture();
    bad_s2.setup_2_pose_after =
        SetupModelTransform::with_euler_deg([45.0, -15.0, 30.0], [8.0, -6.0, 4.0]);
    assert!(matches!(
        verify_legacy_pose_migration_outcome(&bad_s2),
        Err(StepError::Assertion(_))
    ));

    // Defect 3: legacy project rigid pose was not zeroed
    let mut unzeroed_legacy = baseline_migration_capture();
    unzeroed_legacy.legacy_model_transform_after.rotate_deg = [45.0, 0.0, 0.0];
    assert!(matches!(
        verify_legacy_pose_migration_outcome(&unzeroed_legacy),
        Err(StepError::Assertion(_))
    ));

    // Defect 4: project-level scale was clobbered back to 1.0
    let mut clobbered_scale = baseline_migration_capture();
    clobbered_scale.legacy_model_transform_after.scale = [1.0, 1.0, 1.0];
    assert!(matches!(
        verify_legacy_pose_migration_outcome(&clobbered_scale),
        Err(StepError::Assertion(_))
    ));

    // Defect 5: model_transform_changed flag was not emitted
    let mut no_flag = baseline_migration_capture();
    no_flag.model_transform_changed = false;
    assert!(matches!(
        verify_legacy_pose_migration_outcome(&no_flag),
        Err(StepError::Assertion(_))
    ));
}

// ─────────────────────────────────────────────────────────────────────────────
// Phase 42 Milestone p42-m5 Rule 4 Negative Assertion Tests (Standalone Backplot)
// ─────────────────────────────────────────────────────────────────────────────

#[test]
fn p42_m5_negative_backplot_verifiers_reject_defective_observations() {
    use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
    use chip_math::DVec3;
    use chip_sim::{SimIssueKind, SimSeverity};

    use crate::steps::simulation::standalone_backplot::{
        BackplotGuiSyncObservation, BackplotParseDiagObs, BackplotRunObservation,
        BackplotSimDiagObs, PendingBackplotProgram, verify_backplot_critical_kind_present,
        verify_backplot_diagnostic_exact_line, verify_backplot_diverse_program_accuracy,
        verify_backplot_flute_holder_plunge_present, verify_backplot_gui_cutter_sync,
        verify_backplot_gui_line_highlight, verify_backplot_material_removed,
        verify_backplot_unsupported_and_malformed_diagnostics,
        verify_backplot_zero_critical_crashes,
    };

    let clean_obs = BackplotRunObservation {
        label: "clean".into(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 12,
        removed_volume_mm3: 450.0,
        critical_error_count: 0,
        warning_count: 0,
        parse_diagnostics: Vec::new(),
        sim_diagnostics: Vec::new(),
    };
    assert!(verify_backplot_material_removed(&clean_obs).is_ok());
    assert!(verify_backplot_zero_critical_crashes(&clean_obs).is_ok());

    // 1. Material removed rejects zero segments and zero volume
    let mut no_vol = clean_obs.clone();
    no_vol.removed_volume_mm3 = 0.0;
    assert!(matches!(
        verify_backplot_material_removed(&no_vol),
        Err(StepError::Assertion(_))
    ));
    let mut no_segs = clean_obs.clone();
    no_segs.total_segments = 0;
    assert!(matches!(
        verify_backplot_material_removed(&no_segs),
        Err(StepError::Assertion(_))
    ));

    // 2. Zero critical crashes rejects passed=false or critical_error_count > 0
    let mut crashed = clean_obs.clone();
    crashed.passed = false;
    crashed.critical_error_count = 1;
    assert!(matches!(
        verify_backplot_zero_critical_crashes(&crashed),
        Err(StepError::Assertion(_))
    ));

    // 3. Rapid crash / target gouge verifiers reject missing diagnostic, passed=true, or wrong source_line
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
    assert!(matches!(
        verify_backplot_diagnostic_exact_line(&rapid_obs, SimIssueKind::RapidIntoStock, &[99]),
        Err(StepError::Assertion(_))
    ));
    assert!(matches!(
        verify_backplot_critical_kind_present(&clean_obs, SimIssueKind::TargetModelGouge),
        Err(StepError::Assertion(_))
    ));

    // 4. Flute/holder/plunge verifier rejects when any of the 3 hazards is omitted
    assert!(matches!(
        verify_backplot_flute_holder_plunge_present(&rapid_obs),
        Err(StepError::Assertion(_))
    ));

    // 5. Diverse program accuracy rejects unit mismatch or missing rotary detection
    let bad_batch = vec![
        (
            PendingBackplotProgram {
                label: "inch".into(),
                gcode_text: String::new(),
                expected_units: Some(UnitsFallback::Inches),
                expected_rotary_axis: None,
            },
            clean_obs.clone(), // reports Millimeters instead of Inches!
        ),
        (
            PendingBackplotProgram {
                label: "a".into(),
                gcode_text: String::new(),
                expected_units: None,
                expected_rotary_axis: None,
            },
            clean_obs.clone(),
        ),
        (
            PendingBackplotProgram {
                label: "b".into(),
                gcode_text: String::new(),
                expected_units: None,
                expected_rotary_axis: None,
            },
            clean_obs.clone(),
        ),
        (
            PendingBackplotProgram {
                label: "c".into(),
                gcode_text: String::new(),
                expected_units: None,
                expected_rotary_axis: Some('A'),
            },
            clean_obs.clone(),
        ),
    ];
    assert!(matches!(
        verify_backplot_diverse_program_accuracy(&bad_batch),
        Err(StepError::Assertion(_))
    ));

    // 6. Unsupported / malformed arc verifier rejects silently ignored lines
    let mut parse_obs = crashed.clone();
    parse_obs.parse_diagnostics.push(BackplotParseDiagObs {
        line: 2,
        severity: ParseSeverity::Error,
        kind: ParseDiagnosticKind::UnsupportedCode,
        message: "G41 unsupported".into(),
        raw_line: "G41 D1".into(),
    });
    assert!(matches!(
        verify_backplot_unsupported_and_malformed_diagnostics(&parse_obs, &[2, 3], &[8]),
        Err(StepError::Assertion(_))
    ));

    // 7. GUI cutter sync & active-line highlight verifiers reject mutated project, stale tip, or mismatched highlight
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
    assert!(verify_backplot_gui_cutter_sync(&good_gui).is_ok());
    assert!(verify_backplot_gui_line_highlight(&good_gui).is_ok());

    let mut mutated_proj = good_gui.clone();
    mutated_proj.project_unmutated = false;
    assert!(matches!(
        verify_backplot_gui_cutter_sync(&mutated_proj),
        Err(StepError::Assertion(_))
    ));

    let mut stale_tip = good_gui.clone();
    stale_tip.picked_cutter_tip_wcs = stale_tip.diag_cutter_tip_wcs;
    assert!(matches!(
        verify_backplot_gui_cutter_sync(&stale_tip),
        Err(StepError::Assertion(_))
    ));

    let mut wrong_line = good_gui.clone();
    wrong_line.picked_active_line = Some(99);
    assert!(matches!(
        verify_backplot_gui_line_highlight(&wrong_line),
        Err(StepError::Assertion(_))
    ));
}
