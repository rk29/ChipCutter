//! Milestone `p44-m4` Rule 4 negative assertion tests covering every new/extended `StepParam`
//! enum & variant and every domain verifier introduced across the 6 target feature files.

use chip_cad::{
    CadDocument, CadError, CadKernel, EdgeId, MeasureSnapTarget, MeasurementResult,
    MonstertruckKernel,
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec3};
use chip_sim::{SimDiagnostic, SimIssueKind, SimSeverity};

use crate::{
    builders::model_archetypes::encode_torus_cone_fillet_housing_step,
    context::ModelArchetype,
    driver::{
        DriverBundleErrorKind, DriverSimResult, DriverTimelineScrubReport,
        DriverTimelineScrubSample, DriverUnsafeBundleError,
    },
    steps::{
        cad::mesh_formats_p44::{
            verify_bore_to_face_measurement, verify_edge_length_measurement,
            verify_mesh_bounds_size, verify_mesh_hit_distance_measurement,
            verify_oversized_3mf_rejection, verify_periodic_housing_surfaces_and_bounds,
        },
        params::{
            CadMeasurementMetric, ChipzPackFault, ChipzUnpackFault, ImportAssetKind,
            InvalidAssetFault, InvalidAssetFixture, SampleCategoryKind, SimDiagnosticKind,
            SketchEntityEdit, SketchPrimitiveKind, StepRevisionChange, StockSimMode,
            TimelineScrubPoint,
        },
        project_p44::verify_bundle_security_rejection,
        simulation::gpu_and_scrub::{
            verify_critical_shank_collision, verify_gpu_cpu_sim_parity,
            verify_heightmap_undercut_warning, verify_timeline_scrub_monotonic_and_crash,
        },
        sketches_p44::verify_corrupt_font_rejection,
    },
    template::{StepParam, is_valid_kebab_case},
};

fn assert_param_strict_kebab<T: StepParam + std::fmt::Debug>(expected_tokens: &[&str]) {
    for &tok in expected_tokens {
        assert!(
            is_valid_kebab_case(tok),
            "{}: token '{tok}' is not strict kebab-case",
            T::TYPE_NAME
        );
        assert!(
            T::parse(tok).is_some(),
            "{}: expected valid token '{tok}' to parse",
            T::TYPE_NAME
        );
        let snake = tok.replace('-', "_");
        if snake != tok {
            assert!(
                T::parse(&snake).is_none(),
                "{}: snake_case '{snake}' must be rejected",
                T::TYPE_NAME
            );
        }
        let upper = tok.to_ascii_uppercase();
        if upper != tok {
            assert!(
                T::parse(&upper).is_none(),
                "{}: UPPERCASE '{upper}' must be rejected",
                T::TYPE_NAME
            );
        }
    }
    assert!(
        T::parse("").is_none(),
        "{}: empty string must be rejected",
        T::TYPE_NAME
    );
    assert!(
        T::parse("totally-unknown-p44-m4-token").is_none(),
        "{}: unknown token must be rejected",
        T::TYPE_NAME
    );
}

#[test]
fn p44_m4_step_params_enforce_strict_kebab_case_and_reject_invalid_tokens() {
    assert_param_strict_kebab::<ImportAssetKind>(&[
        "3mf-native-units",
        "3mf-multi-object",
        "obj-ngon-mesh",
        "dxf-arcs-splines-blocks",
        "svg-nested-transforms",
        "fusion-360-json-library",
    ]);
    assert_param_strict_kebab::<InvalidAssetFixture>(&[
        "3mf-oversized-archive",
        "corrupt-font-file",
    ]);
    assert_param_strict_kebab::<InvalidAssetFault>(&["3mf-oversized-archive", "corrupt-font-file"]);
    assert_param_strict_kebab::<ChipzUnpackFault>(&[
        "chipz-oversized-archive",
        "chipz-missing-manifest",
        "chipz-checksum-mismatch",
    ]);
    assert_param_strict_kebab::<ChipzPackFault>(&["chipz-external-asset", "chipz-missing-model"]);
    assert_param_strict_kebab::<StepRevisionChange>(&["shifted-loop-edge"]);
    assert_param_strict_kebab::<CadMeasurementMetric>(&[
        "edge-length",
        "bore-to-face",
        "mesh-hit-distance",
    ]);
    assert_param_strict_kebab::<SketchPrimitiveKind>(&[
        "slot",
        "regular-polygon",
        "arc-polyline",
        "linear-hole-grid",
    ]);
    assert_param_strict_kebab::<SketchEntityEdit>(&["move", "remove"]);
    assert_param_strict_kebab::<SampleCategoryKind>(&[
        "2d-milling",
        "3d-surfacing",
        "4-axis-rotary",
        "vcarve-inlay",
        "workholding-wizards",
    ]);
    assert_param_strict_kebab::<StockSimMode>(&["gpu-volumetric-3d", "gpu-rotary-4-axis"]);
    assert_param_strict_kebab::<SimDiagnosticKind>(&["shank-collision"]);
    assert_param_strict_kebab::<TimelineScrubPoint>(&["midpoint", "end", "crash-timestamp"]);
    assert_param_strict_kebab::<ModelArchetype>(&["torus-cone-fillet-housing"]);
}

#[test]
fn p44_m4_mesh_bounds_and_oversized_3mf_verifiers_reject_bad_inputs() {
    let empty_doc = CadDocument::empty();
    assert!(verify_mesh_bounds_size(&empty_doc, [10.0, 10.0, 10.0], 0.02, "empty").is_err());

    assert!(verify_oversized_3mf_rejection(None).is_err());
    assert!(verify_oversized_3mf_rejection(Some(&CadError::EmptyInput)).is_err());
    assert!(
        verify_oversized_3mf_rejection(Some(&CadError::ArchiveTooLarge {
            limit_bytes: 128 * 1024 * 1024,
        }))
        .is_ok()
    );
}

#[test]
fn p44_m4_corrupt_font_and_bundle_security_verifiers_reject_bad_inputs() {
    assert!(verify_corrupt_font_rejection(None).is_err());
    assert!(verify_corrupt_font_rejection(Some("   ")).is_err());
    assert!(verify_corrupt_font_rejection(Some("corrupt TTF table header")).is_ok());

    let cases = [
        (
            DriverBundleErrorKind::ArchiveTooLarge,
            "chipz-oversized-archive",
        ),
        (
            DriverBundleErrorKind::ExternalAssetBlocked,
            "chipz-external-asset",
        ),
        (
            DriverBundleErrorKind::MissingProjectToml,
            "chipz-missing-manifest",
        ),
        (
            DriverBundleErrorKind::MissingModelBytes,
            "chipz-missing-model",
        ),
        (
            DriverBundleErrorKind::ModelHashMismatch,
            "chipz-checksum-mismatch",
        ),
    ];
    for (kind, label) in cases {
        assert!(verify_bundle_security_rejection(None, kind, label).is_err());
        let wrong_kind = if kind == DriverBundleErrorKind::ArchiveTooLarge {
            DriverBundleErrorKind::Other
        } else {
            DriverBundleErrorKind::ArchiveTooLarge
        };
        let wrong_err = DriverUnsafeBundleError {
            is_unsafe_path: false,
            kind: wrong_kind,
            message: "wrong kind".to_string(),
        };
        assert!(verify_bundle_security_rejection(Some(&wrong_err), kind, label).is_err());
        let empty_msg_err = DriverUnsafeBundleError {
            is_unsafe_path: false,
            kind,
            message: "   ".to_string(),
        };
        assert!(verify_bundle_security_rejection(Some(&empty_msg_err), kind, label).is_err());
        let valid_err = DriverUnsafeBundleError {
            is_unsafe_path: false,
            kind,
            message: format!("rejected {label}"),
        };
        assert!(verify_bundle_security_rejection(Some(&valid_err), kind, label).is_ok());
    }
}

#[test]
fn p44_m4_periodic_surfaces_and_extended_measurement_verifiers_reject_bad_inputs() {
    let empty_doc = CadDocument::empty();
    assert!(verify_periodic_housing_surfaces_and_bounds(&empty_doc, 24.0, 18.0).is_err());

    let step = encode_torus_cone_fillet_housing_step(24.0, 9.0, 3.5, 6.0, false);
    let doc = match MonstertruckKernel.load_step_bytes(
        "periodic_neg_test.step",
        step.as_bytes(),
        DEFAULT_TESS_CHORD_TOL_MM,
    ) {
        Ok(d) => d,
        Err(e) => panic!("load valid periodic housing STEP failed: {e}"),
    };
    assert!(verify_periodic_housing_surfaces_and_bounds(&doc, 24.0, 18.5).is_ok());
    // Wrong expected height or radius must fail.
    assert!(verify_periodic_housing_surfaces_and_bounds(&doc, 24.0, 25.0).is_err());
    assert!(verify_periodic_housing_surfaces_and_bounds(&doc, 30.0, 18.5).is_err());

    let edge_res = MeasurementResult::SingleEntity {
        target: MeasureSnapTarget::BRepEdge {
            edge_id: EdgeId(0),
            midpoint_wcs: DVec3::ZERO,
            length_mm: 50.0,
            arc_radius_mm: None,
            arc_center_wcs: None,
        },
        anchor_wcs: DVec3::ZERO,
        primary_value_mm: Some(50.0),
    };
    assert!(verify_edge_length_measurement(&edge_res, 50.0, 0.01).is_ok());
    assert!(verify_edge_length_measurement(&edge_res, 52.0, 0.01).is_err());
    assert!(verify_bore_to_face_measurement(&edge_res, 50.0, 0.01).is_err());
    assert!(verify_mesh_hit_distance_measurement(&edge_res, 50.0, 0.01).is_err());

    let plane_res = MeasurementResult::PointToPlane {
        point_wcs: DVec3::new(20.0, 0.0, 0.0),
        plane_point_wcs: DVec3::ZERO,
        projected_on_plane_wcs: DVec3::ZERO,
        plane_normal_wcs: DVec3::X,
        signed_distance_mm: 20.0,
        abs_distance_mm: 20.0,
        delta_z_wcs: 0.0,
    };
    assert!(verify_bore_to_face_measurement(&plane_res, 20.0, 0.01).is_ok());
    assert!(verify_bore_to_face_measurement(&plane_res, 22.0, 0.01).is_err());

    let pt_res = MeasurementResult::PointToPoint {
        p1_wcs: DVec3::ZERO,
        p2_wcs: DVec3::new(30.0, 40.0, 0.0),
        distance_3d_mm: 50.0,
        delta_wcs: DVec3::new(30.0, 40.0, 0.0),
        distance_xy_mm: 50.0,
    };
    assert!(verify_mesh_hit_distance_measurement(&pt_res, 50.0, 0.01).is_ok());
    assert!(verify_mesh_hit_distance_measurement(&pt_res, 49.0, 0.01).is_err());
}

fn dummy_sim(
    rem_vol: f64,
    rmv_vol: f64,
    backend_is_gpu: bool,
    diagnostics: Vec<SimDiagnostic>,
) -> DriverSimResult {
    let critical_error_count = diagnostics
        .iter()
        .filter(|d| d.severity == SimSeverity::CriticalError)
        .count();
    let warning_count = diagnostics
        .iter()
        .filter(|d| d.severity == SimSeverity::Warning)
        .count();
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "tri_dexel".to_string(),
        initial_stock_volume_mm3: rem_vol + rmv_vol,
        starting_stock_volume_mm3: rem_vol + rmv_vol,
        remaining_stock_volume_mm3: rem_vol,
        removed_volume_mm3: rmv_vol,
        total_time_sec: 10.0,
        critical_error_count,
        warning_count,
        diagnostics,
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu,
        exported_stock_stl_bytes: None,
    }
}

fn make_diag(severity: SimSeverity, kind: SimIssueKind, time_sec: f64, msg: &str) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Op 1".to_string(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: time_sec,
        location_wcs: DVec3::ZERO,
        max_excess_mm: 1.0,
        message: msg.to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    }
}

#[test]
fn p44_m4_gpu_parity_timeline_scrub_and_shank_advisory_verifiers_reject_bad_inputs() {
    // 1. GPU parity verifier
    let cpu = dummy_sim(10_000.0, 2_000.0, false, Vec::new());
    let gpu_ok = dummy_sim(10_050.0, 1_950.0, true, Vec::new());
    assert!(verify_gpu_cpu_sim_parity(&cpu, &gpu_ok, "volumetric").is_ok());

    // Silent CPU fallback must fail!
    let gpu_fallback = dummy_sim(10_000.0, 2_000.0, false, Vec::new());
    assert!(verify_gpu_cpu_sim_parity(&cpu, &gpu_fallback, "volumetric").is_err());

    // Volume divergence > 3% must fail!
    let gpu_diverged = dummy_sim(8_500.0, 3_500.0, true, Vec::new());
    assert!(verify_gpu_cpu_sim_parity(&cpu, &gpu_diverged, "volumetric").is_err());

    // Critical error count mismatch must fail!
    let crit_diag = make_diag(
        SimSeverity::CriticalError,
        SimIssueKind::HolderCollision,
        2.0,
        "holder hit",
    );
    let gpu_extra_crit = dummy_sim(10_000.0, 2_000.0, true, vec![crit_diag.clone()]);
    assert!(verify_gpu_cpu_sim_parity(&cpu, &gpu_extra_crit, "volumetric").is_err());

    // 2. Timeline scrub verifier
    let base_report = DriverTimelineScrubReport {
        total_time_sec: 10.0,
        initial_volume_mm3: 10_000.0,
        final_volume_mm3: 8_000.0,
        samples: vec![
            DriverTimelineScrubSample {
                label: "midpoint".to_string(),
                time_sec: 5.0,
                remaining_volume_mm3: 9_000.0,
                global_seg_idx: 10,
                op_id: "op_1".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
            DriverTimelineScrubSample {
                label: "end".to_string(),
                time_sec: 10.0,
                remaining_volume_mm3: 8_000.0,
                global_seg_idx: 20,
                op_id: "op_2".to_string(),
                tip_pos_wcs: DVec3::ZERO,
            },
        ],
        crash_diagnostic: Some(crit_diag),
        crash_sample: Some(DriverTimelineScrubSample {
            label: "crash-timestamp".to_string(),
            time_sec: 2.0,
            remaining_volume_mm3: 9_500.0,
            global_seg_idx: 4,
            op_id: "op_2".to_string(),
            tip_pos_wcs: DVec3::ZERO,
        }),
    };
    assert!(verify_timeline_scrub_monotonic_and_crash(&base_report).is_ok());

    // Non-monotonic end > midpoint must fail!
    let mut non_mono = base_report.clone();
    non_mono.samples[1].remaining_volume_mm3 = 9_500.0;
    assert!(verify_timeline_scrub_monotonic_and_crash(&non_mono).is_err());

    // Missing crash diagnostic must fail!
    let mut no_crash = base_report.clone();
    no_crash.crash_diagnostic = None;
    assert!(verify_timeline_scrub_monotonic_and_crash(&no_crash).is_err());

    // 3. Wide-shank critical collision verifier (must reject warning-only!)
    let warn_flute = make_diag(
        SimSeverity::Warning,
        SimIssueKind::FluteLengthExceeded,
        1.0,
        "equal shank rub",
    );
    assert!(
        verify_critical_shank_collision(&dummy_sim(1000.0, 100.0, false, vec![warn_flute]))
            .is_err()
    );
    let crit_shank = make_diag(
        SimSeverity::CriticalError,
        SimIssueKind::FluteLengthExceeded,
        1.0,
        "wide shank collision",
    );
    assert!(
        verify_critical_shank_collision(&dummy_sim(1000.0, 100.0, false, vec![crit_shank])).is_ok()
    );

    // 4. Heightmap undercut advisory verifier
    assert!(
        verify_heightmap_undercut_warning(&dummy_sim(1000.0, 100.0, false, Vec::new())).is_err()
    );
    let undercut_adv = SimDiagnostic::heightmap_undercut_advisory(DVec3::ZERO);
    assert!(
        verify_heightmap_undercut_warning(&dummy_sim(1000.0, 100.0, false, vec![undercut_adv]))
            .is_ok()
    );
}
