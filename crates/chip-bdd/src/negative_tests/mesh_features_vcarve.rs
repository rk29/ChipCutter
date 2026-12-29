//! Deterministic negative-assertion unit tests for every Phase 52 (`p52-m5`) `Then` verification
//! helper (per `behavior/RULES.md`), proving each verifier fails deterministically on missing,
//! inverted, gouging, un-cleared, misclassified, or crop-circle-containing state.

use std::collections::BTreeMap;

use chip_cam::{GeneratedToolpath, MotionRole, SegmentMotion3D, ToolpathSegment3D, ToolpathStats};
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_math::{Aabb2, Aabb3, DVec2, DVec3};
use chip_post::PostOutputFile;
use chip_project::BackplotStockSource;

use crate::{
    driver::{
        BackplotParseDiagObs, BackplotRunObservation, DriverRayProbeResult, DriverRaySpan,
        DriverSimResult,
        mesh_features_vcarve_types::{
            P52MeshFeatureSummaryObs, P52ProbeSpec, verify_backplot_reports_arc_warning,
            verify_backplot_zero_arc_warnings, verify_mesh_summary_closed_outer_silhouette,
            verify_mesh_summary_external_boss_dia, verify_mesh_summary_internal_hole_dia,
            verify_mesh_summary_min_horizontal_planes, verify_patterned_drill_hole_spacing,
            verify_posted_cutting_moves_within_bounds, verify_posted_header_g91_1,
            verify_simulated_stock_probes, verify_stl_operation_non_empty_cutting_toolpath,
            verify_unsupported_pocket_face_orientation_error,
            verify_vertical_pocket_free_air_entry, verify_zero_implicit_full_circle_arcs,
        },
    },
    steps::params::{MeshCamStrategy, VcarveArcDiagnosticKind},
};

fn make_post_file(content: &str) -> PostOutputFile {
    PostOutputFile {
        filename: "test.nc".to_string(),
        content: content.to_string(),
        line_count: content.lines().count(),
        max_line_chars: content.lines().map(str::len).max().unwrap_or(0),
        tool_numbers: vec![1],
        operation_names: vec!["op".to_string()],
        est_time_sec: 1.0,
        warnings: vec![],
    }
}

fn make_backplot_obs(parse_diagnostics: Vec<BackplotParseDiagObs>) -> BackplotRunObservation {
    BackplotRunObservation {
        label: "test.nc".to_string(),
        passed: true,
        initial_units: UnitsFallback::Millimeters,
        detected_rotary_axis: None,
        total_segments: 10,
        section_count: 1,
        tool_numbers_used: vec![1],
        stock_source: BackplotStockSource::HeaderComment,
        stock_kind: "box".to_string(),
        stock_size_mm: [40.0, 40.0, 10.0],
        stock_rotary_axis: None,
        header_tool_numbers: vec![1],
        header_tool_diameters_mm: BTreeMap::new(),
        header_wcs_origin_hint: None,
        header_safe_clearance_z_mm: Some(10.0),
        header_safe_retract_z_mm: Some(5.0),
        resolved_tools: BTreeMap::new(),
        resolved_tool_details: BTreeMap::new(),
        total_time_sec: 1.0,
        cutting_distance_mm: 20.0,
        rapid_distance_mm: 10.0,
        removed_volume_mm3: 100.0,
        critical_error_count: 0,
        warning_count: parse_diagnostics.len(),
        machine_warnings: vec![],
        parse_diagnostics,
        sim_diagnostics: vec![],
    }
}

fn make_seg(start_wcs: DVec3, end_wcs: DVec3, motion: SegmentMotion3D) -> ToolpathSegment3D {
    ToolpathSegment3D {
        start_wcs,
        end_wcs,
        start_rotary_deg: 0.0,
        end_rotary_deg: 0.0,
        motion,
    }
}

fn make_toolpath(segments_wcs: Vec<ToolpathSegment3D>, cutting_dist: f64) -> GeneratedToolpath {
    GeneratedToolpath {
        op_id: "op_test".to_string(),
        segments_wcs,
        events: vec![],
        stats: ToolpathStats {
            cutting_distance_mm: cutting_dist,
            ..ToolpathStats::default()
        },
        warnings: vec![],
        tab_markers_wcs: vec![],
        clearing_stage: None,
        rapid_lifts_inserted: 0,
        max_lifted_z_wcs: 0.0,
    }
}

fn make_sim_with_probes(removed_volume_mm3: f64, probe_z_tops: &[Option<f64>]) -> DriverSimResult {
    let ray_probes = probe_z_tops
        .iter()
        .map(|z_top| match z_top {
            Some(z) => DriverRayProbeResult {
                origin_wcs: [0.0, 0.0, 25.0],
                dir_wcs: [0.0, 0.0, -1.0],
                hit: true,
                span_count: 1,
                spans: vec![DriverRaySpan {
                    t_enter: 25.0 - z,
                    t_exit: 25.0,
                    length_mm: *z,
                    entry_wcs: [0.0, 0.0, *z],
                    exit_wcs: [0.0, 0.0, 0.0],
                }],
            },
            None => DriverRayProbeResult {
                origin_wcs: [0.0, 0.0, 25.0],
                dir_wcs: [0.0, 0.0, -1.0],
                hit: false,
                span_count: 0,
                spans: vec![],
            },
        })
        .collect();
    DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "heightfield".to_string(),
        initial_stock_volume_mm3: 10_000.0,
        starting_stock_volume_mm3: 10_000.0,
        remaining_stock_volume_mm3: (10_000.0 - removed_volume_mm3).max(0.0),
        removed_volume_mm3,
        total_time_sec: 10.0,
        critical_error_count: 0,
        warning_count: 0,
        diagnostics: vec![],
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes,
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    }
}

#[test]
fn neg_verify_zero_implicit_full_circle_arcs_rejects_empty_collapsed_and_f32_wraparound() {
    assert!(verify_zero_implicit_full_circle_arcs(&[]).is_err());

    let collapsed = make_post_file(
        "G90 G21 G17\nG0 X10.000 Y10.000\nG1 Z-1.000 F300\nG3 X10.000 Y10.000 I-5.000 J0.000 F600\n",
    );
    assert!(verify_zero_implicit_full_circle_arcs(&[collapsed]).is_err());

    let wraparound = make_post_file(
        "G90 G21 G17\nG0 X5000.000 Y0.000\nG1 Z-1.000 F300\nG3 X5000.000 Y0.002 I-5000.000 J0.000 F600\n",
    );
    assert!(verify_zero_implicit_full_circle_arcs(&[wraparound]).is_err());

    let clean = make_post_file(
        "G90 G21 G17\nG0 X10.000 Y0.000\nG1 Z-1.000 F300\nG3 X0.000 Y10.000 I-10.000 J0.000 F600\n",
    );
    assert!(verify_zero_implicit_full_circle_arcs(&[clean]).is_ok());
}

#[test]
fn neg_verify_posted_cutting_moves_within_bounds_rejects_runaway_line_and_arc_and_no_cuts() {
    let bounds = Aabb2 {
        min: DVec2::new(0.0, 0.0),
        max: DVec2::new(20.0, 20.0),
    };
    assert!(verify_posted_cutting_moves_within_bounds(&[], bounds, 3.0).is_err());

    let no_cuts = make_post_file("G90 G21\nG0 X5.0 Y5.0 Z10.0\n");
    assert!(verify_posted_cutting_moves_within_bounds(&[no_cuts], bounds, 3.0).is_err());

    let runaway_g1 = make_post_file("G90 G21\nG0 X5.0 Y5.0\nG1 Z-1.0 F200\nG1 X50.0 Y5.0 F600\n");
    assert!(verify_posted_cutting_moves_within_bounds(&[runaway_g1], bounds, 3.0).is_err());

    let runaway_arc = make_post_file(
        "G90 G21 G17\nG0 X10.0 Y10.0\nG1 Z-1.0 F200\nG3 X10.0 Y10.0 I20.0 J0.0 F600\n",
    );
    assert!(verify_posted_cutting_moves_within_bounds(&[runaway_arc], bounds, 3.0).is_err());

    let clean = make_post_file("G90 G21\nG0 X5.0 Y5.0\nG1 Z-1.0 F200\nG1 X15.0 Y15.0 F600\n");
    assert!(verify_posted_cutting_moves_within_bounds(&[clean], bounds, 3.0).is_ok());
}

#[test]
fn neg_verify_backplot_zero_arc_warnings_and_expected_arc_warning() {
    let mut zero_seg = make_backplot_obs(vec![]);
    zero_seg.total_segments = 0;
    assert!(verify_backplot_zero_arc_warnings(&zero_seg).is_err());

    let warn_obs = make_backplot_obs(vec![BackplotParseDiagObs {
        line: 8,
        severity: ParseSeverity::Warning,
        kind: ParseDiagnosticKind::MalformedArc,
        code: Some("G3".to_string()),
        message: "arc-radius-mismatch: delta=0.015 mm".to_string(),
        raw_line: "G3 X0 Y10.015 I-10 J0".to_string(),
    }]);
    assert!(verify_backplot_zero_arc_warnings(&warn_obs).is_err());
    assert!(
        verify_backplot_reports_arc_warning(&warn_obs, VcarveArcDiagnosticKind::ArcRadiusMismatch)
            .is_ok()
    );
    assert!(
        verify_backplot_reports_arc_warning(&warn_obs, VcarveArcDiagnosticKind::ArcWraparoundRisk)
            .is_err()
    );
    assert!(
        verify_backplot_reports_arc_warning(
            &warn_obs,
            VcarveArcDiagnosticKind::ImplicitFullCircleArc
        )
        .is_err()
    );

    let clean_obs = make_backplot_obs(vec![]);
    assert!(verify_backplot_zero_arc_warnings(&clean_obs).is_ok());
    assert!(
        verify_backplot_reports_arc_warning(&clean_obs, VcarveArcDiagnosticKind::ArcRadiusMismatch)
            .is_err()
    );
}

#[test]
fn neg_verify_posted_header_g91_1_rejects_inverted_and_comment_only_files() {
    assert!(verify_posted_header_g91_1(&[], true).is_err());
    assert!(verify_posted_header_g91_1(&[], false).is_err());

    let comment_only = make_post_file("(G91.1 inside comment only)\n");
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&comment_only), true).is_err());
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&comment_only), false).is_err());

    let with_g91_1 = make_post_file("G90 G21 G17 G91.1 G54\nG0 X0 Y0\n");
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&with_g91_1), true).is_ok());
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&with_g91_1), false).is_err());

    let without_g91_1 = make_post_file("G90 G21 G17 G54\nG0 X0 Y0\n");
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&without_g91_1), false).is_ok());
    assert!(verify_posted_header_g91_1(std::slice::from_ref(&without_g91_1), true).is_err());
}

#[test]
fn neg_verify_vertical_pocket_free_air_entry_rejects_missing_plunge_and_interior_plunge() {
    let stock = Aabb3 {
        min: DVec3::new(0.0, -15.0, 0.0),
        max: DVec3::new(55.0, 15.0, 12.0),
    };
    let empty_tp = make_toolpath(vec![], 0.0);
    assert!(verify_vertical_pocket_free_air_entry(&empty_tp, stock, 3.0).is_err());

    let interior_plunge = make_toolpath(
        vec![make_seg(
            DVec3::new(30.0, 0.0, 15.0),
            DVec3::new(30.0, 0.0, 6.0),
            SegmentMotion3D::Linear {
                feed_mm_min: 300.0,
                role: MotionRole::Plunge,
            },
        )],
        9.0,
    );
    assert!(verify_vertical_pocket_free_air_entry(&interior_plunge, stock, 3.0).is_err());

    let outside_plunge = make_toolpath(
        vec![make_seg(
            DVec3::new(60.0, 0.0, 15.0),
            DVec3::new(60.0, 0.0, 6.0),
            SegmentMotion3D::Linear {
                feed_mm_min: 300.0,
                role: MotionRole::Plunge,
            },
        )],
        9.0,
    );
    assert!(verify_vertical_pocket_free_air_entry(&outside_plunge, stock, 3.0).is_ok());
}

#[test]
fn neg_verify_simulated_stock_probes_rejects_uncut_cusps_gouges_and_zero_removal() {
    let probes = vec![
        P52ProbeSpec {
            label: "corner cleared".to_string(),
            x_wcs: 53.5,
            y_wcs: 13.5,
            z_start_wcs: 18.0,
            expect_cleared_below_z: Some(0.35),
            expect_intact_above_z: None,
        },
        P52ProbeSpec {
            label: "part intact".to_string(),
            x_wcs: 40.0,
            y_wcs: 0.0,
            z_start_wcs: 18.0,
            expect_cleared_below_z: None,
            expect_intact_above_z: Some(11.75),
        },
    ];

    assert!(
        verify_simulated_stock_probes(&make_sim_with_probes(500.0, &[None, Some(12.0)]), &[])
            .is_err()
    );
    assert!(
        verify_simulated_stock_probes(&make_sim_with_probes(0.0, &[None, Some(12.0)]), &probes)
            .is_err()
    );
    // Residual cusp at corner (Z = 6.0 > 0.35)
    assert!(
        verify_simulated_stock_probes(
            &make_sim_with_probes(500.0, &[Some(6.0), Some(12.0)]),
            &probes
        )
        .is_err()
    );
    // Gouged part interior (Z = 8.0 < 11.75)
    assert!(
        verify_simulated_stock_probes(&make_sim_with_probes(500.0, &[None, Some(8.0)]), &probes)
            .is_err()
    );
    // Missing intact hit
    assert!(
        verify_simulated_stock_probes(&make_sim_with_probes(500.0, &[None, None]), &probes)
            .is_err()
    );
    // Clean pass
    assert!(
        verify_simulated_stock_probes(&make_sim_with_probes(500.0, &[None, Some(12.0)]), &probes)
            .is_ok()
    );
}

#[test]
fn neg_verify_unsupported_pocket_face_orientation_error_rejects_empty_and_unrelated_errors() {
    assert!(verify_unsupported_pocket_face_orientation_error(&[]).is_err());
    assert!(
        verify_unsupported_pocket_face_orientation_error(&[(
            "op1".to_string(),
            "tool diameter too large for narrow slot".to_string()
        )])
        .is_err()
    );
    assert!(
        verify_unsupported_pocket_face_orientation_error(&[(
            "op1".to_string(),
            "selected pocket face is sloped (45 deg) and neither horizontal nor vertical"
                .to_string()
        )])
        .is_ok()
    );
}

#[test]
fn neg_verify_mesh_feature_summary_helpers_reject_missing_or_out_of_tolerance_features() {
    let empty = P52MeshFeatureSummaryObs::default();
    assert!(verify_mesh_summary_min_horizontal_planes(&empty, 3).is_err());
    assert!(verify_mesh_summary_internal_hole_dia(&empty, 8.0, 0.05).is_err());
    assert!(verify_mesh_summary_external_boss_dia(&empty, 18.0, 0.05).is_err());
    assert!(verify_mesh_summary_closed_outer_silhouette(&empty).is_err());

    let wrong = P52MeshFeatureSummaryObs {
        planar_faces: 4,
        horizontal_planar_faces: 2,
        vertical_planar_faces: 2,
        internal_hole_diameters_mm: vec![8.25],
        external_boss_diameters_mm: vec![17.5],
        loop_count: 2,
        edge_count: 0,
        has_closed_outer_silhouette: false,
        inspector_rendered_text: None,
    };
    assert!(verify_mesh_summary_min_horizontal_planes(&wrong, 3).is_err());
    assert!(verify_mesh_summary_internal_hole_dia(&wrong, 8.0, 0.05).is_err());
    assert!(verify_mesh_summary_external_boss_dia(&wrong, 18.0, 0.05).is_err());
    assert!(verify_mesh_summary_closed_outer_silhouette(&wrong).is_err());

    let valid = P52MeshFeatureSummaryObs {
        planar_faces: 8,
        horizontal_planar_faces: 4,
        vertical_planar_faces: 4,
        internal_hole_diameters_mm: vec![8.01],
        external_boss_diameters_mm: vec![17.99],
        loop_count: 6,
        edge_count: 24,
        has_closed_outer_silhouette: true,
        inspector_rendered_text: None,
    };
    assert!(verify_mesh_summary_min_horizontal_planes(&valid, 3).is_ok());
    assert!(verify_mesh_summary_internal_hole_dia(&valid, 8.0, 0.05).is_ok());
    assert!(verify_mesh_summary_external_boss_dia(&valid, 18.0, 0.05).is_ok());
    assert!(verify_mesh_summary_closed_outer_silhouette(&valid).is_ok());
}

#[test]
fn neg_verify_stl_operation_non_empty_and_patterned_drill_spacing() {
    let rapid_only = make_toolpath(
        vec![make_seg(
            DVec3::new(0.0, 0.0, 20.0),
            DVec3::new(10.0, 0.0, 20.0),
            SegmentMotion3D::Rapid,
        )],
        0.0,
    );
    assert!(
        verify_stl_operation_non_empty_cutting_toolpath(&rapid_only, MeshCamStrategy::Facing)
            .is_err()
    );
    assert!(verify_patterned_drill_hole_spacing(&rapid_only, 55.0, 0.05).is_err());

    let single_hole = make_toolpath(
        vec![make_seg(
            DVec3::new(10.0, 20.0, 16.0),
            DVec3::new(10.0, 20.0, 4.0),
            SegmentMotion3D::Linear {
                feed_mm_min: 200.0,
                role: MotionRole::Plunge,
            },
        )],
        12.0,
    );
    assert!(
        verify_stl_operation_non_empty_cutting_toolpath(&single_hole, MeshCamStrategy::DrillBore)
            .is_ok()
    );
    assert!(verify_patterned_drill_hole_spacing(&single_hole, 55.0, 0.05).is_err());

    let wrong_pitch = make_toolpath(
        vec![
            make_seg(
                DVec3::new(10.0, 20.0, 16.0),
                DVec3::new(10.0, 20.0, 4.0),
                SegmentMotion3D::Linear {
                    feed_mm_min: 200.0,
                    role: MotionRole::Plunge,
                },
            ),
            make_seg(
                DVec3::new(62.0, 20.0, 16.0),
                DVec3::new(62.0, 20.0, 4.0),
                SegmentMotion3D::Linear {
                    feed_mm_min: 200.0,
                    role: MotionRole::Plunge,
                },
            ),
        ],
        24.0,
    );
    assert!(verify_patterned_drill_hole_spacing(&wrong_pitch, 55.0, 0.05).is_err());

    let exact_pitch = make_toolpath(
        vec![
            make_seg(
                DVec3::new(10.0, 20.0, 16.0),
                DVec3::new(10.0, 20.0, 4.0),
                SegmentMotion3D::Linear {
                    feed_mm_min: 200.0,
                    role: MotionRole::Plunge,
                },
            ),
            make_seg(
                DVec3::new(65.0, 20.0, 16.0),
                DVec3::new(65.0, 20.0, 4.0),
                SegmentMotion3D::Linear {
                    feed_mm_min: 200.0,
                    role: MotionRole::Plunge,
                },
            ),
        ],
        24.0,
    );
    assert!(verify_patterned_drill_hole_spacing(&exact_pitch, 55.0, 0.05).is_ok());
}
