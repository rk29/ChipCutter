#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use chip_cam::{
    ArcDir, ArcPlane, GeneratedToolpath, MachinabilitySeverity, MotionRole, OperationKind,
    SegmentMotion3D, ToolpathSegment3D, ToolpathStats, ToolpathSummaryReport,
};
use chip_math::{Aabb3, DVec3};
use chip_sim::{
    ActiveSimBackendInfo, MultiSetupSimulationMetrics, RotaryUZoneSummary, SimDiagnostic,
    SimDiagnosticCounts, SimEngineKind, SimIssueKind, SimResolution, SimSeverity,
    SimTimingBreakdown, SimulationMetricsReport, StockAirCavity,
};

use crate::{
    BackplotRequest, ProjectMachinabilityReport, SetupToolpathSummaryReport, run_gcode_backplot,
};

use super::*;

fn sample_toolpath() -> GeneratedToolpath {
    GeneratedToolpath {
        op_id: "op_1".to_string(),
        events: Vec::new(),
        segments_wcs: vec![ToolpathSegment3D {
            start_wcs: DVec3::new(0.0, 0.0, 5.0),
            end_wcs: DVec3::new(10.0, 0.0, 2.0),
            motion: SegmentMotion3D::Arc {
                center_wcs: DVec3::new(5.0, 0.0, 5.0),
                radius_mm: 5.0,
                signed_sweep_rad: -std::f64::consts::PI,
                dir: ArcDir::CW,
                plane: ArcPlane::XY,
                feed_mm_min: 600.0,
                role: MotionRole::Ramp,
            },
            start_rotary_deg: 0.0,
            end_rotary_deg: 0.0,
        }],
        stats: ToolpathStats {
            pass_count: 2,
            linear_move_count: 10,
            arc_move_count: 3,
            drill_cycle_count: 0,
            cutting_distance_mm: 120.5,
            rapid_distance_mm: 45.0,
            est_cutting_time_sec: 12.0,
            est_rapid_time_sec: 1.5,
            total_est_time_sec: 13.5,
            bounds_wcs: Aabb3 {
                min: DVec3::new(0.0, 0.0, -5.0),
                max: DVec3::new(50.0, 40.0, 10.0),
            },
        },
        tab_markers_wcs: Vec::new(),
        warnings: vec!["sample warning".to_string()],
        clearing_stage: None,
        rapid_lifts_inserted: 1,
        max_lifted_z_wcs: 15.0,
    }
}

fn sample_summary_report() -> ToolpathSummaryReport {
    ToolpathSummaryReport {
        op_id: "op_1".to_string(),
        op_name: "Rough Pocket".to_string(),
        op_kind: OperationKind::Pocket2D,
        pass_count: 2,
        segment_count: 15,
        rapid_move_count: 2,
        linear_move_count: 10,
        arc_move_count: 3,
        drill_cycle_count: 0,
        plunge_move_count: 1,
        ramp_move_count: 2,
        lead_in_move_count: 1,
        cut_move_count: 8,
        finish_cut_move_count: 1,
        lead_out_move_count: 1,
        tab_ramp_move_count: 0,
        link_transition_move_count: 1,
        cutting_distance_mm: 120.5,
        rapid_distance_mm: 45.0,
        est_cutting_time_sec: 12.0,
        est_rapid_time_sec: 1.5,
        total_est_time_sec: 13.5,
        min_feed_mm_min: 400.0,
        max_feed_mm_min: 1200.0,
        tab_marker_count: 0,
        tab_markers_wcs: Vec::new(),
        rapid_lifts_inserted: 1,
        max_lifted_z_wcs: 15.0,
        bounds_min_wcs: [0.0, 0.0, -5.0],
        bounds_max_wcs: [50.0, 40.0, 10.0],
        warnings: vec!["sample warning".to_string()],
    }
}

fn sample_setup_sim_report() -> SetupSimReportJson {
    let diag = SimDiagnostic {
        severity: SimSeverity::Warning,
        kind: SimIssueKind::UnsafeVerticalPlunge,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Rough Pocket".to_string(),
        tool_number: 1,
        global_seg_idx: 2,
        timeline_time_sec: 1.25,
        location_wcs: DVec3::new(10.0, 10.0, -2.0),
        max_excess_mm: 0.4,
        message: "aggressive plunge".to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: None,
        source_line: None,
        source_gcode: None,
    };
    let counts = SimDiagnosticCounts::from_diagnostics(std::slice::from_ref(&diag));
    let metrics = SimulationMetricsReport {
        setup_id: "s1".to_string(),
        setup_name: "Setup 1".to_string(),
        engine: SimEngineKind::TriDexel,
        backend: ActiveSimBackendInfo {
            is_gpu: false,
            adapter_name: "CPU Exact (Rayon)".to_string(),
            backend_api: "CPU".to_string(),
        },
        stock_kind: "tri_dexel".to_string(),
        carried_over_from_setup: None,
        passed: true,
        initial_stock_volume_mm3: 100_000.0,
        starting_stock_volume_mm3: 100_000.0,
        remaining_stock_volume_mm3: 82_500.0,
        removed_volume_mm3: 17_500.0,
        total_time_sec: 75.5,
        cutting_time_sec: 60.0,
        rapid_time_sec: 10.5,
        dwell_time_sec: 0.0,
        tool_change_time_sec: 5.0,
        total_distance_mm: 1_250.0,
        critical_error_count: counts.critical_errors,
        warning_count: counts.warnings,
        diagnostic_count: counts.total,
        issue_counts: counts,
        diagnostics: vec![diag],
        error_report: None,
        surface_finish_report: None,
        multi_setup: None,
    };
    let timing = SimTimingBreakdown {
        target_setup_ms: 4.5,
        sweep_ms: 12.0,
        metrics_ms: 1.5,
        total_ms: 18.0,
        total_segments: 150,
        segments_per_sec: 8_333.3,
    };

    SetupSimReportJson::from_metrics(metrics, SimResolution::Fine, timing)
        .with_smooth_preview(Some(SmoothPreviewReportJson {
            raw_vertex_count: 100,
            raw_triangle_count: 50,
            raw_non_flat_quad_count: 4,
            smoothed_vertex_count: 120,
            smoothed_triangle_count: 60,
            smoothed_non_flat_quad_count: 0,
            volume_before_mm3: 82_500.0,
            volume_after_mm3: 82_500.0,
            volume_delta_mm3: 0.0,
            metrology_invariant: true,
        }))
        .with_ray_probes(vec![RayProbeResultJson {
            origin_wcs: [0.0, 0.0, 20.0],
            dir_wcs: [0.0, 0.0, -1.0],
            hit: true,
            span_count: 1,
            spans: vec![RaySpanJson {
                t_enter: 20.0,
                t_exit: 30.0,
                length_mm: 10.0,
                entry_wcs: [0.0, 0.0, 0.0],
                exit_wcs: [0.0, 0.0, -10.0],
            }],
            cavities: vec![StockAirCavity {
                t_start: 10.0,
                t_end: 15.0,
                height_mm: 5.0,
                start_wcs: [0.0, 0.0, -2.0],
                end_wcs: [0.0, 0.0, -7.0],
            }],
            max_cavity_height_mm: Some(5.0),
        }])
        .with_tab_verification(Some(TabVerificationJson {
            total_tabs: 1,
            intact_tabs: 1,
            failed_tabs: 0,
            passed: true,
            min_bridge_height_mm: 2.0,
            max_bridge_height_mm: 2.0,
            mean_bridge_height_mm: 2.0,
            max_kerf_bottom_clearance_mm: 0.1,
            checks: vec![TabCheckJson {
                op_id: "op_1".to_string(),
                op_name: "Contour".to_string(),
                tab_index: 0,
                contour_index: 0,
                center_wcs: [10.0, 0.0, -10.0],
                kerf_point_xy: [10.0, -3.0],
                width_mm: 5.0,
                height_mm: 2.0,
                is_triangular: true,
                expected_min_bridge_z_wcs: -9.1,
                actual_bridge_z_wcs: -8.0,
                adjacent_kerf_z_wcs: -10.0,
                bridge_height_above_kerf_mm: 2.0,
                kerf_bottom_clearance_mm: 0.0,
                intact: true,
                detail: None,
            }],
        }))
        .with_rotary_zone_metrics(Some(RotaryZoneMetricsJson {
            zones: vec![RotaryUZoneSummary {
                u_min_mm: -20.0,
                u_max_mm: 20.0,
                sample_count: 64,
                min_radius_mm: 11.98,
                max_radius_mm: 12.02,
                mean_radius_mm: 12.0,
                target_sample_count: 64,
                rms_mm: 0.01,
                signed_bias_mm: 0.002,
                max_gouge_mm: 0.0,
                in_tol_pct: 100.0,
            }],
            sample_count: 64,
            rms_mm: 0.01,
            signed_bias_mm: 0.002,
            max_gouge_mm: 0.0,
            in_tol_pct: 100.0,
        }))
        .with_exported_stock_stl(Some("/tmp/stock.stl".to_string()), Some(50))
}

#[test]
fn generate_report_json_uses_canonical_move_count_and_total_est_time_sec_fields() {
    let tp = sample_toolpath();
    let op_sum = GenerateOpSummaryJson::from_toolpath_summary(
        "s1",
        "Setup 1",
        "ok",
        sample_summary_report(),
        Some(&tp),
    );
    assert_eq!(op_sum.helix_move_count, 1);
    assert!(!op_sum.has_clearing_stage);

    let failed_op = GenerateOpSummaryJson::empty_with_status(
        "s1",
        "Setup 1",
        "op_bad",
        "Broken Op",
        OperationKind::Contour2D,
        "error",
        Some("no tool".to_string()),
    );

    let report = GenerateReportJson {
        project_name: "Bracket".to_string(),
        passed: false,
        generated_count: 1,
        cached_count: 0,
        error_count: 1,
        warning_count: 1,
        total_est_time_sec: 13.5,
        emitted_cl_path: Some("/tmp/cl.json".to_string()),
        operations: vec![op_sum, failed_op],
        setup_summaries: vec![SetupToolpathSummaryReport {
            setup_idx: 0,
            setup_id: "s1".to_string(),
            setup_name: "Setup 1".to_string(),
            operations: vec![sample_summary_report()],
            total_cutting_distance_mm: 120.5,
            total_rapid_distance_mm: 45.0,
            total_est_time_sec: 13.5,
        }],
        executed_op_ids: vec!["op_1".to_string()],
        errors: vec![GenerateErrorJson::new(
            Some("s1".to_string()),
            Some("op_bad".to_string()),
            "Setup 1 -> Broken Op",
            "no tool",
        )],
    };

    let val = serde_json::to_value(&report).unwrap();
    let op0 = &val["operations"][0];
    assert_eq!(op0["setup_id"], "s1");
    assert_eq!(op0["setup_name"], "Setup 1");
    assert_eq!(op0["op_id"], "op_1");
    assert_eq!(op0["rapid_move_count"], 2);
    assert_eq!(op0["linear_move_count"], 10);
    assert_eq!(op0["arc_move_count"], 3);
    assert_eq!(op0["plunge_move_count"], 1);
    assert_eq!(op0["helix_move_count"], 1);
    assert_eq!(op0["total_est_time_sec"], 13.5);
    assert!(op0.get("rapid_count").is_none());
    assert!(op0.get("est_time_sec").is_none());
    assert_eq!(val["errors"][0]["setup_id"], "s1");
    assert_eq!(val["errors"][0]["op_id"], "op_bad");
    assert_eq!(val["errors"][0]["message"], "no tool");

    let rt: GenerateReportJson = serde_json::from_value(val).unwrap();
    assert_eq!(rt, report);

    let err_only = GenerateReportJson::single_error("Bracket", "project", "missing CAD");
    assert!(!err_only.passed);
    assert_eq!(err_only.error_count, 1);
    assert_eq!(err_only.errors.len(), 1);
}

#[test]
fn cl_export_bundle_enforces_canonical_setup_op_keys_and_roundtrips() {
    let mut bundle = ClExportBundle::new("Multi-Setup Part");
    bundle.setups.push(ClExportSetup {
        setup_id: "s1".to_string(),
        setup_name: "Top".to_string(),
        operation_ids: vec!["op_face".to_string()],
    });
    bundle.setups.push(ClExportSetup {
        setup_id: "s2".to_string(),
        setup_name: "Bottom".to_string(),
        operation_ids: vec!["op_face".to_string()],
    });

    let k1 = bundle.insert_operation(ClExportOperation {
        setup_id: "s1".to_string(),
        setup_name: "Top".to_string(),
        op_id: "op_face".to_string(),
        op_name: "Face Top".to_string(),
        op_kind: "Facing".to_string(),
        toolpath: sample_toolpath(),
    });
    let k2 = bundle.insert_operation(ClExportOperation {
        setup_id: "s2".to_string(),
        setup_name: "Bottom".to_string(),
        op_id: "op_face".to_string(),
        op_name: "Face Bottom".to_string(),
        op_kind: "Facing".to_string(),
        toolpath: sample_toolpath(),
    });

    assert_eq!(k1, "s1/op_face");
    assert_eq!(k2, "s2/op_face");
    assert_eq!(bundle.operations.len(), 2);
    assert_eq!(
        bundle.find_operation("s2", "op_face").unwrap().op_name,
        "Face Bottom"
    );

    let json_text = serde_json::to_string_pretty(&bundle).unwrap();
    let rt: ClExportBundle = serde_json::from_str(&json_text).unwrap();
    assert_eq!(rt, bundle);
    assert!(rt.operations.contains_key("s1/op_face"));
    assert!(rt.operations.contains_key("s2/op_face"));
}

#[test]
fn build_summary_json_uses_single_byte_count_without_byte_len_and_canonical_stem() {
    assert_eq!(
        build_gcode_file_stem("My Widget v2.0", "setup 1"),
        "My_Widget_v2_0_setup_1"
    );
    assert_eq!(build_gcode_file_stem("   ", ""), "program_setup");
    let long_s1 = build_gcode_file_stem("Batch Export Multi-Setup Project", "setup_1");
    let long_s2 = build_gcode_file_stem("Batch Export Multi-Setup Project", "setup_2");
    assert!(long_s1.len() <= 24 && long_s2.len() <= 24);
    assert_ne!(long_s1, long_s2);
    assert!(long_s1.ends_with("setup_1") && long_s2.ends_with("setup_2"));

    let file = BuildFileSummaryJson {
        setup_id: "s1".to_string(),
        setup_name: "Setup 1".to_string(),
        post_profile_id: "grbl".to_string(),
        filename: "My_Widget_s1.nc".to_string(),
        path: "/tmp/out/My_Widget_s1.nc".to_string(),
        line_count: 142,
        byte_count: 3048,
        max_line_chars: 48,
        tool_numbers: vec![1, 2],
        operation_names: vec!["Face".to_string(), "Pocket".to_string()],
        est_time_sec: 75.5,
        warnings: vec!["tool change pause".to_string()],
    };
    let summary = BuildSummaryJson::new(
        "My Widget",
        "/tmp/out",
        vec![file],
        vec![sample_setup_sim_report()],
        vec!["non-critical build note".to_string()],
    );
    assert_eq!(summary.file_count, 1);

    let val = serde_json::to_value(&summary).unwrap();
    assert_eq!(val["files"][0]["byte_count"], 3048);
    assert!(
        val["files"][0].get("byte_len").is_none(),
        "canonical BuildFileSummaryJson must not emit duplicate byte_len"
    );
    assert_eq!(val["files"][0]["setup_id"], "s1");
    assert_eq!(val["output_dir"], "/tmp/out");
    assert_eq!(val["file_count"], 1);

    let rt: BuildSummaryJson = serde_json::from_value(val).unwrap();
    assert_eq!(rt, summary);
}

#[test]
fn advisor_fix_report_json_uses_canonical_field_names_and_roundtrips() {
    let empty_report = ProjectMachinabilityReport {
        project_name: "Bracket".to_string(),
        machine_id: "carvera-air".to_string(),
        machine_name: "Carvera Air".to_string(),
        material_id: "al6061".to_string(),
        material_name: "Aluminum 6061-T6".to_string(),
        severity: MachinabilitySeverity::Ok,
        critical_count: 0,
        warning_count: 0,
        info_count: 0,
        setups: Vec::new(),
    };
    let report = AdvisorFixReportJson {
        project_name: "Bracket".to_string(),
        output_path: Some("/tmp/bracket.chip.toml".to_string()),
        applied_count: 1,
        skipped_count: 2,
        before_critical_count: 1,
        after_critical_count: 0,
        before_warning_count: 1,
        after_warning_count: 1,
        applied_fixes: vec![AppliedFixRecordJson {
            setup_id: "s1".to_string(),
            setup_name: "Setup 1".to_string(),
            op_id: "op_1".to_string(),
            op_name: "Rough Pocket".to_string(),
            finding_title: "Tool deflection exceeds limit".to_string(),
            finding_severity: MachinabilitySeverity::Critical,
            fix_label: "Set max stepdown to 1.50 mm".to_string(),
        }],
        invalidated_op_ids: vec!["op_1".to_string(), "op_2".to_string()],
        before_report: Some(empty_report.clone()),
        after_report: Some(empty_report),
    };

    let val = serde_json::to_value(&report).unwrap();
    let fix0 = &val["applied_fixes"][0];
    assert_eq!(fix0["finding_title"], "Tool deflection exceeds limit");
    assert_eq!(fix0["fix_label"], "Set max stepdown to 1.50 mm");
    assert_eq!(fix0["finding_severity"], "critical");
    assert!(fix0.get("finding").is_none());
    assert!(fix0.get("fix").is_none());

    let rt: AdvisorFixReportJson = serde_json::from_value(val).unwrap();
    assert_eq!(rt, report);
}

#[test]
fn verify_gcode_report_json_builds_from_backplot_report_and_roundtrips() {
    let gcode = "\
G90 G21 G17
T1 M6
S12000 M3
G0 X0 Y0 Z10
G1 Z-2 F300
G1 X25 F1000
G0 Z10
M5
M30
";
    let mut req = BackplotRequest::new(gcode);
    req.source_name = Some("test_cut.nc".to_string());
    let mut backplot = run_gcode_backplot(&req).unwrap();

    let non_strict = VerifyGcodeReportJson::from_report(&backplot, false);
    assert!(non_strict.passed);
    assert!(!non_strict.strict);
    assert!(!non_strict.passed_strict);
    assert_eq!(non_strict.fallback_warning_count, 1);
    assert_eq!(non_strict.warning_count, backplot.warning_count());
    assert_eq!(non_strict.critical_error_count, 0);
    assert!(non_strict.removed_volume_mm3 > 0.0);

    let strict = VerifyGcodeReportJson::from_report(&backplot, true);
    assert!(!strict.passed);
    assert!(strict.strict);

    let val = serde_json::to_value(&non_strict).unwrap();
    assert!(val["backend"]["adapter_name"].is_string());
    assert!(val["backend"]["backend_api"].is_string());
    assert!(val["backend"]["is_gpu"].is_boolean());
    let rt: VerifyGcodeReportJson = serde_json::from_value(val).unwrap();
    assert_eq!(rt, non_strict);

    // Verify `sim_error` increments `critical_error_count` by +1 in the DTO too.
    backplot.sim_error = Some("GPU device lost".to_string());
    backplot.passed = false;
    let errored = VerifyGcodeReportJson::from_report(&backplot, false);
    assert!(!errored.passed);
    assert_eq!(errored.critical_error_count, 1);
    assert_eq!(errored.sim_error.as_deref(), Some("GPU device lost"));
}

#[test]
fn project_sim_report_json_embeds_active_backend_info_and_roundtrips() {
    let setup_rep = sample_setup_sim_report();
    let multi = MultiSetupSimulationMetrics {
        setup_count: 1,
        setup_ids: vec!["s1".to_string()],
        all_passed: true,
        total_time_sec: 75.5,
        total_cutting_time_sec: 60.0,
        total_rapid_time_sec: 10.5,
        total_tool_change_time_sec: 5.0,
        initial_stock_volume_mm3: 100_000.0,
        final_remaining_volume_mm3: 82_500.0,
        cumulative_removed_volume_mm3: 17_500.0,
        total_critical_errors: 0,
        total_warnings: 1,
        final_max_gouge_mm: None,
        final_rms_error_mm: None,
        final_in_tolerance_surface_pct: None,
        final_error_report: None,
    };
    let proj_rep = ProjectSimReportJson::from_setups("Bracket", vec![setup_rep], true, Some(multi));
    assert!(proj_rep.passed);
    assert!(proj_rep.all_setups);

    let val = serde_json::to_value(&proj_rep).unwrap();
    let s0 = &val["setups"][0];
    assert_eq!(s0["backend"]["adapter_name"], "CPU Exact (Rayon)");
    assert_eq!(s0["backend"]["backend_api"], "CPU");
    assert_eq!(s0["backend"]["is_gpu"], false);
    assert_eq!(s0["resolution"], "fine");
    assert!(s0["total_time_hms"].is_string());
    assert!(s0["timing"]["total_segments"].is_number());
    assert_eq!(s0["smooth_preview"]["metrology_invariant"], true);
    assert_eq!(s0["ray_probes"][0]["span_count"], 1);
    assert_eq!(s0["tab_verification"]["intact_tabs"], 1);
    assert_eq!(s0["rotary_zone_metrics"]["sample_count"], 64);

    let rt: ProjectSimReportJson = serde_json::from_value(val).unwrap();
    assert_eq!(rt, proj_rep);

    // Ensure `BTreeMap` key compatibility for legacy CL bundle lookup too.
    let legacy_bundle = ClExportBundle {
        schema_version: 1,
        project_name: "Legacy".to_string(),
        setups: Vec::new(),
        operations: BTreeMap::from([(
            "op_legacy".to_string(),
            ClExportOperation {
                setup_id: "s1".to_string(),
                setup_name: "Setup 1".to_string(),
                op_id: "op_legacy".to_string(),
                op_name: "Legacy Op".to_string(),
                op_kind: "Facing".to_string(),
                toolpath: sample_toolpath(),
            },
        )]),
    };
    assert!(legacy_bundle.find_operation("s1", "op_legacy").is_some());
}
