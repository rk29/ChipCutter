//! Deterministic negative-assertion unit tests for multi-part/rotary gouge attribution,
//! polar centerline-void advisory, rapid/shank fixture collisions, volumetric-to-heightmap &
//! oblique 45° carryover, severed/shared-bridge holding tabs, timeline playback transitions,
//! cancellation, finish-estimate cutters, caliper matrix, stacked ray cavities, and preview shading.

use chip_math::DVec3;
use chip_project::QueryError;
use chip_sim::{
    SimDiagnostic, SimIssueKind, SimSeverity, StockCaliperReport, SurfaceFinishReport,
    TabBridgeCheck, TabVerificationReport,
    chip_stock::{
        StockAirCavity, StockGrooveSectionReport, StockPointProbeReport, StockRayProbeReport,
        StockRaySpan,
    },
};

use super::{assert_step_param_hygiene, make_driver_sim};
use crate::{
    driver::sim_playback_types::{
        SimCancelObservation, SimPlaybackObservation, SimPreviewShadingObservation,
    },
    steps::{
        params::{
            FinishHeatmapCutterKind, SimPlaybackActionKind, StockCaliperMatrixFault,
            StockCaliperMatrixProbe, StockGeometryBlankKind, StockPreviewShadingKind,
        },
        simulation::{
            multipart_gouge_and_tabs::{
                verify_gouge_attributed_to_part, verify_heightmap_carryover_results,
                verify_non_center_cutting_plunge_warning, verify_polar_centerline_void_warning,
                verify_rapid_fixture_collision, verify_severed_tabs_failed,
                verify_shank_fixture_collision, verify_shared_bridge_tabs_intact,
                verify_wide_shank_collision,
            },
            oriented_stock_and_caliper::{
                verify_caliper_matrix_fault_rejected, verify_caliper_matrix_probe_result,
                verify_oblique_45_carryover,
            },
            rotary_tridexel_and_preview::{
                verify_gpu_lru_checkpoint_scrub, verify_oriented_rotary_gouge_and_neck,
                verify_rapid_and_gouge_critical, verify_stacked_ray_cavities,
                verify_stock_preview_shading_obs,
            },
            timeline_playback_and_finish::{
                verify_cutter_surface_finish_report, verify_g4_dwell_snapshot,
                verify_jump_next_operation, verify_m6_tool_change_lift,
                verify_m6_tool_change_lower, verify_restored_checkpoint_volume,
                verify_sim_cancel_preserved, verify_step_backward, verify_step_forward,
            },
        },
    },
};

fn make_diag(
    kind: SimIssueKind,
    severity: SimSeverity,
    part_name: Option<&str>,
    msg: &str,
) -> SimDiagnostic {
    SimDiagnostic {
        severity,
        kind,
        op_idx: 0,
        op_id: "op_1".to_string(),
        op_name: "Op 1".to_string(),
        tool_number: 1,
        global_seg_idx: 0,
        timeline_time_sec: 1.0,
        location_wcs: DVec3::ZERO,
        max_excess_mm: 1.5,
        message: msg.to_string(),
        fixture_id: None,
        fixture_name: None,
        part_name: part_name.map(str::to_string),
        source_line: None,
        source_gcode: None,
    }
}

fn baseline_playback_obs() -> SimPlaybackObservation {
    SimPlaybackObservation {
        motion_code: "M6".to_string(),
        time_sec: 12.0,
        total_time_sec: 40.0,
        global_seg_idx: 5,
        prev_seg_idx: 4,
        op_idx: 1,
        op_name: "Op 2".to_string(),
        second_op_start_sec: 12.0,
        next_tool_change_sec: 10.0,
        tool_number: 2,
        tip_pos_wcs: DVec3::new(0.0, 0.0, 32.0),
        baseline_tip_z_wcs: 12.0,
        commanded_feed_mm_min: 0.0,
        tool_change_from_tool: Some(1),
        tool_change_to_tool: Some(2),
        tool_change_progress_t: Some(0.25),
        distance_sample_time_sec: 18.0,
        restored_volume_mm3: 35_000.0,
        final_volume_mm3: 30_000.0,
        initial_volume_mm3: 42_000.0,
        gpu_checkpoint_hits: 2,
        gpu_checkpoint_cached: 2,
        gpu_mid_volume_mm3: 36_000.0,
    }
}

#[test]
fn sim_timeline_and_stock_step_param_enums_satisfy_kebab_hygiene() {
    assert_step_param_hygiene::<SimPlaybackActionKind>();
    assert_step_param_hygiene::<FinishHeatmapCutterKind>();
    assert_step_param_hygiene::<StockGeometryBlankKind>();
    assert_step_param_hygiene::<StockCaliperMatrixProbe>();
    assert_step_param_hygiene::<StockCaliperMatrixFault>();
    assert_step_param_hygiene::<StockPreviewShadingKind>();
}

#[test]
fn multipart_gouge_polar_and_fixture_verifiers_reject_defects() {
    let base_gouge = vec![make_diag(
        SimIssueKind::TargetModelGouge,
        SimSeverity::CriticalError,
        Some("Right Bracket (#1400)"),
        "gouged Right Bracket",
    )];
    assert_rejects_mutations!(
        assertion: base_gouge,
        |d| verify_gouge_attributed_to_part(d, "Right Bracket"),
        [
            "wrong part name" => |d| d[0].part_name = Some("Left Bracket (#1200)".to_string()),
            "missing part name" => |d| d[0].part_name = None,
            "warning severity" => |d| d[0].severity = SimSeverity::Warning,
            "wrong kind" => |d| d[0].kind = SimIssueKind::RapidIntoStock,
        ]
    );

    let base_polar = vec![make_diag(
        SimIssueKind::PolarRotaryCenterlineVoid,
        SimSeverity::Warning,
        None,
        "polar void",
    )];
    assert_rejects_mutations!(
        assertion: base_polar,
        verify_polar_centerline_void_warning,
        [
            "empty" => |d| d.clear(),
            "critical severity" => |d| d[0].severity = SimSeverity::CriticalError,
            "wrong kind" => |d| d[0].kind = SimIssueKind::HeightmapUndercutAdvisory,
        ]
    );

    let rapid_sim = make_driver_sim(vec![make_diag(
        SimIssueKind::FixtureCollision,
        SimSeverity::CriticalError,
        None,
        "G0 rapid move collided with clamp",
    )]);
    assert_rejects_mutations!(
        assertion: rapid_sim,
        verify_rapid_fixture_collision,
        [
            "non-rapid message" => |s| s.diagnostics[0].message = "Cutter flutes cut into clamp".to_string(),
            "warning severity" => |s| s.diagnostics[0].severity = SimSeverity::Warning,
            "empty" => |s| s.diagnostics.clear(),
        ]
    );

    let shank_sim = make_driver_sim(vec![make_diag(
        SimIssueKind::FixtureCollision,
        SimSeverity::CriticalError,
        None,
        "Non-cutting shank collided with Tall Shank Clamp",
    )]);
    assert_rejects_mutations!(
        assertion: shank_sim,
        verify_shank_fixture_collision,
        [
            "flute message" => |s| s.diagnostics[0].message = "Cutter flutes cut into clamp".to_string(),
            "wrong kind" => |s| s.diagnostics[0].kind = SimIssueKind::FluteLengthExceeded,
        ]
    );

    let ncc_plunge = vec![make_diag(
        SimIssueKind::UnsafeVerticalPlunge,
        SimSeverity::Warning,
        None,
        "non-center-cutting plunge",
    )];
    assert_rejects_mutations!(
        assertion: ncc_plunge,
        verify_non_center_cutting_plunge_warning,
        [
            "empty" => |d| d.clear(),
            "wrong kind" => |d| d[0].kind = SimIssueKind::RapidIntoStock,
            "below threshold excess" => |d| d[0].max_excess_mm = 0.2,
            "zero excess" => |d| d[0].max_excess_mm = 0.0,
        ]
    );

    let wide_shank = vec![make_diag(
        SimIssueKind::FluteLengthExceeded,
        SimSeverity::CriticalError,
        None,
        "Non-cutting oversized shank collided with uncut stock",
    )];
    assert_rejects_mutations!(
        assertion: wide_shank,
        verify_wide_shank_collision,
        [
            "empty" => |d| d.clear(),
            "warning severity" => |d| d[0].severity = SimSeverity::Warning,
            "missing shank word" => |d| d[0].message = "flute depth exceeded".to_string(),
        ]
    );

    let gpu_faults = vec![
        make_diag(
            SimIssueKind::RapidIntoStock,
            SimSeverity::CriticalError,
            None,
            "rapid crash",
        ),
        make_diag(
            SimIssueKind::TargetModelGouge,
            SimSeverity::CriticalError,
            None,
            "target gouge",
        ),
    ];
    assert_rejects_mutations!(
        assertion: gpu_faults,
        verify_rapid_and_gouge_critical,
        [
            "missing gouge" => |d| { d.pop(); },
            "missing rapid" => |d| { d.remove(0); },
            "warning severity" => |d| d[0].severity = SimSeverity::Warning,
        ]
    );

    let rot_neck = vec![
        make_diag(
            SimIssueKind::TargetModelGouge,
            SimSeverity::CriticalError,
            None,
            "rotary gouge",
        ),
        make_diag(
            SimIssueKind::FluteLengthExceeded,
            SimSeverity::CriticalError,
            None,
            "relieved neck collision",
        ),
    ];
    assert_rejects_mutations!(
        assertion: rot_neck,
        verify_oriented_rotary_gouge_and_neck,
        [
            "missing neck" => |d| { d.pop(); },
            "missing gouge" => |d| { d.remove(0); },
            "warning gouge" => |d| d[0].severity = SimSeverity::Warning,
        ]
    );
}

#[test]
fn carryover_and_tab_verifiers_reject_defects() {
    let mut s1 = make_driver_sim(Vec::new());
    s1.stock_kind = "tri_dexel".to_string();
    s1.remaining_stock_volume_mm3 = 20_000.0;
    s1.removed_volume_mm3 = 4_000.0;

    let mut s2_hf = make_driver_sim(Vec::new());
    s2_hf.stock_kind = "heightfield".to_string();
    s2_hf.carried_over_from_setup = Some("Top Side".to_string());
    s2_hf.remaining_stock_volume_mm3 = 16_000.0;
    s2_hf.removed_volume_mm3 = 8_000.0;

    let hf_pair = vec![s1.clone(), s2_hf];
    assert_rejects_mutations!(
        assertion: hf_pair,
        verify_heightmap_carryover_results,
        [
            "only one setup" => |v| { v.pop(); },
            "missing carryover" => |v| v[1].carried_over_from_setup = None,
            "wrong stock kind" => |v| v[1].stock_kind = "tri_dexel".to_string(),
            "no extra removal" => |v| { v[1].removed_volume_mm3 = 4_000.0; v[1].remaining_stock_volume_mm3 = 20_000.0; },
        ]
    );

    let mut s2_obl = make_driver_sim(Vec::new());
    s2_obl.stock_kind = "tri_dexel".to_string();
    s2_obl.carried_over_from_setup = Some("Setup 1".to_string());
    s2_obl.remaining_stock_volume_mm3 = 17_000.0;
    let obl_pair = vec![s1, s2_obl];
    assert_rejects_mutations!(
        assertion: obl_pair,
        verify_oblique_45_carryover,
        [
            "missing carryover" => |v| v[1].carried_over_from_setup = None,
            "wrong stock kind" => |v| v[1].stock_kind = "heightfield".to_string(),
            "not reduced" => |v| v[1].remaining_stock_volume_mm3 = 20_500.0,
        ]
    );

    let failed_tabs = TabVerificationReport {
        total_tabs: 2,
        intact_tabs: 0,
        failed_tabs: 2,
        passed: false,
        min_bridge_height_mm: 0.0,
        max_bridge_height_mm: 0.0,
        mean_bridge_height_mm: 0.0,
        max_kerf_bottom_clearance_mm: 0.0,
        checks: vec![TabBridgeCheck {
            op_id: "op1".to_string(),
            op_name: "Contour".to_string(),
            tab_index: 0,
            contour_index: 0,
            center_wcs: [0.0; 3],
            kerf_point_xy: [0.0; 2],
            width_mm: 6.0,
            height_mm: 2.5,
            is_triangular: false,
            expected_min_bridge_z_wcs: -6.5,
            actual_bridge_z_wcs: -8.0,
            adjacent_kerf_z_wcs: -8.0,
            bridge_height_above_kerf_mm: 0.0,
            kerf_bottom_clearance_mm: 0.0,
            intact: false,
            detail: Some("severed".to_string()),
        }],
    };
    assert_rejects_mutations!(
        assertion: failed_tabs,
        verify_severed_tabs_failed,
        [
            "passed true" => |r| r.passed = true,
            "zero failed" => |r| r.failed_tabs = 0,
            "missing detail" => |r| r.checks[0].detail = None,
        ]
    );

    let intact_tabs = TabVerificationReport {
        total_tabs: 2,
        intact_tabs: 2,
        failed_tabs: 0,
        passed: true,
        min_bridge_height_mm: 2.1,
        max_bridge_height_mm: 2.3,
        mean_bridge_height_mm: 2.2,
        max_kerf_bottom_clearance_mm: 0.05,
        checks: Vec::new(),
    };
    assert_rejects_mutations!(
        assertion: intact_tabs,
        verify_shared_bridge_tabs_intact,
        [
            "zero total" => |r| r.total_tabs = 0,
            "failed tab" => |r| { r.failed_tabs = 1; r.passed = false; },
            "too low bridge" => |r| r.min_bridge_height_mm = 0.1,
        ]
    );
}

#[test]
fn playback_cancel_finish_and_preview_verifiers_reject_defects() {
    let lift = baseline_playback_obs();
    assert_rejects_mutations!(
        assertion: lift,
        verify_m6_tool_change_lift,
        [
            "wrong code" => |o| o.motion_code = "G1".to_string(),
            "second half" => |o| o.tool_change_progress_t = Some(0.75),
            "not lifted" => |o| o.tip_pos_wcs.z = 12.0,
            "wrong to_tool" => |o| o.tool_change_to_tool = Some(1),
        ]
    );

    let mut lower = baseline_playback_obs();
    lower.tool_change_progress_t = Some(0.75);
    assert_rejects_mutations!(
        assertion: lower,
        verify_m6_tool_change_lower,
        [
            "first half" => |o| o.tool_change_progress_t = Some(0.25),
            "wrong active tool" => |o| o.tool_number = 1,
        ]
    );

    let mut dwell = baseline_playback_obs();
    dwell.motion_code = "G4".to_string();
    dwell.tool_change_to_tool = None;
    assert_rejects_mutations!(
        assertion: dwell,
        verify_g4_dwell_snapshot,
        [
            "wrong code" => |o| o.motion_code = "M6".to_string(),
            "non-zero feed" => |o| o.commanded_feed_mm_min = 200.0,
            "has tool_change" => |o| o.tool_change_to_tool = Some(2),
        ]
    );

    let step_fwd = baseline_playback_obs();
    assert_rejects_mutations!(
        assertion: step_fwd,
        verify_step_forward,
        [
            "did not advance" => |o| o.global_seg_idx = 4,
            "zero time" => |o| o.time_sec = 0.0,
        ]
    );

    let mut step_back = baseline_playback_obs();
    step_back.prev_seg_idx = 6;
    step_back.global_seg_idx = 5;
    assert_rejects_mutations!(
        assertion: step_back,
        verify_step_backward,
        [
            "did not step back" => |o| o.global_seg_idx = 6,
        ]
    );

    let jump = baseline_playback_obs();
    assert_rejects_mutations!(
        assertion: jump,
        verify_jump_next_operation,
        [
            "off target time" => |o| o.time_sec = 5.0,
            "zero next_tool_change" => |o| o.next_tool_change_sec = 0.0,
        ]
    );

    assert_rejects_mutations!(
        assertion: jump,
        verify_restored_checkpoint_volume,
        [
            "equals final" => |o| o.restored_volume_mm3 = o.final_volume_mm3,
            "equals initial" => |o| o.restored_volume_mm3 = o.initial_volume_mm3,
        ]
    );

    assert_rejects_mutations!(
        assertion: jump,
        verify_gpu_lru_checkpoint_scrub,
        [
            "zero hits" => |o| o.gpu_checkpoint_hits = 0,
            "zero cached" => |o| o.gpu_checkpoint_cached = 0,
            "non-monotonic vol" => |o| o.gpu_mid_volume_mm3 = o.final_volume_mm3,
        ]
    );

    let cancel = SimCancelObservation {
        cancelled: true,
        error_message: "simulation cancelled".to_string(),
        prior_setup_count: 1,
        prior_op_count: 1,
    };
    assert_rejects_mutations!(
        assertion: cancel,
        |c| verify_sim_cancel_preserved(c, 1, 1),
        [
            "not cancelled" => |c| c.cancelled = false,
            "lost setup" => |c| c.prior_setup_count = 0,
            "lost op" => |c| c.prior_op_count = 0,
        ]
    );

    let finish = SurfaceFinishReport {
        material_recommended_vc_range_m_min: (150.0, 350.0),
        analyzed_vertex_count: 240,
        min_vc_m_min: 60.0,
        median_vc_m_min: 180.0,
        p95_vc_m_min: 240.0,
        max_vc_m_min: 260.0,
        rubbing_area_pct: 2.0,
        min_surface_feed_mm_min: 300.0,
        median_surface_feed_mm_min: 900.0,
        max_surface_feed_mm_min: 900.0,
        dwell_area_pct: 0.0,
        speed_spike_area_pct: 0.0,
        median_estimated_cusp_um: 4.2,
        p95_estimated_cusp_um: 8.5,
        estimated_finish_score: 0.88,
        per_operation: Vec::new(),
    };
    assert_rejects_mutations!(
        assertion: finish,
        verify_cutter_surface_finish_report,
        [
            "zero vertices" => |r| r.analyzed_vertex_count = 0,
            "zero Vc" => |r| r.median_vc_m_min = 0.0,
            "negative cusp" => |r| r.median_estimated_cusp_um = -1.0,
            "score > 1" => |r| r.estimated_finish_score = 1.5,
        ]
    );

    let preview = SimPreviewShadingObservation {
        stock_kind: "tri_dexel".to_string(),
        vertex_count: 1200,
        triangle_count: 600,
        non_flat_quad_count: 40,
        distinct_color_count: 4,
        volume_before_mm3: 15_000.0,
        volume_after_mm3: 15_000.0,
        volume_delta_mm3: 0.0,
        metrology_invariant: true,
    };
    assert_rejects_mutations!(
        assertion: preview,
        verify_stock_preview_shading_obs,
        [
            "zero triangles" => |p| p.triangle_count = 0,
            "zero colors" => |p| p.distinct_color_count = 0,
            "not invariant" => |p| p.metrology_invariant = false,
            "volume drifted" => |p| p.volume_delta_mm3 = 1.0,
        ]
    );
}

#[test]
fn caliper_matrix_and_stacked_cavities_verifiers_reject_defects() {
    let pt_hit = Ok(StockCaliperReport::Point(StockPointProbeReport {
        query_point_wcs: [0.0, 0.0, -3.0],
        stock_kind: "tri_dexel".to_string(),
        hit: true,
        surface_z_wcs: Some(-3.0),
        bottom_z_wcs: Some(-14.0),
        initial_top_z_wcs: Some(0.0),
        remaining_thickness_mm: Some(11.0),
        cut_depth_mm: Some(3.0),
        target_z_wcs: None,
        target_deviation_mm: None,
        rotary_u_mm: None,
        rotary_theta_deg: None,
        rotary_radius_mm: None,
        rotary_initial_radius_mm: None,
        rotary_target_radius_mm: None,
        rotary_target_deviation_mm: None,
    }));
    assert!(verify_caliper_matrix_probe_result(StockCaliperMatrixProbe::PointHit, &pt_hit).is_ok());
    assert!(
        verify_caliper_matrix_probe_result(StockCaliperMatrixProbe::PointMiss, &pt_hit).is_err()
    );

    let groove = Ok(StockCaliperReport::GrooveSection(
        StockGrooveSectionReport {
            start_xy_wcs: [0.0, -14.0],
            end_xy_wcs: [0.0, 14.0],
            z_ref_wcs: 0.0,
            sample_count: 100,
            min_z_wcs: -3.0,
            max_z_wcs: 0.0,
            groove_depth_mm: 3.0,
            top_width_mm: 6.0,
            bottom_width_mm: 1.0,
        },
    ));
    assert!(
        verify_caliper_matrix_probe_result(StockCaliperMatrixProbe::GrooveHit, &groove).is_ok()
    );

    let err_unsup: Result<StockCaliperReport, QueryError> = Err(QueryError::InvalidProbeGeometry {
        reason: "probe requires heightfield or tri_dexel stock, got cylindrical".to_string(),
    });
    assert!(
        verify_caliper_matrix_fault_rejected(
            StockCaliperMatrixFault::GrooveOnCylindrical,
            &err_unsup
        )
        .is_ok()
    );
    assert!(
        verify_caliper_matrix_fault_rejected(StockCaliperMatrixFault::GrooveZeroLength, &err_unsup)
            .is_err()
    );
    assert!(
        verify_caliper_matrix_fault_rejected(StockCaliperMatrixFault::GrooveOnCylindrical, &pt_hit)
            .is_err()
    );

    let stacked_ray = StockCaliperReport::Ray(StockRayProbeReport {
        origin_wcs: [0.0, 4.5, 10.0],
        dir_wcs: [0.0, 0.0, -1.0],
        hit: true,
        span_count: 3,
        spans: vec![
            StockRaySpan {
                t_enter: 10.0,
                t_exit: 14.0,
                length_mm: 4.0,
                entry_wcs: [0.0, 4.5, 0.0],
                exit_wcs: [0.0, 4.5, -4.0],
            },
            StockRaySpan {
                t_enter: 17.0,
                t_exit: 22.0,
                length_mm: 5.0,
                entry_wcs: [0.0, 4.5, -7.0],
                exit_wcs: [0.0, 4.5, -12.0],
            },
            StockRaySpan {
                t_enter: 25.0,
                t_exit: 32.0,
                length_mm: 7.0,
                entry_wcs: [0.0, 4.5, -15.0],
                exit_wcs: [0.0, 4.5, -22.0],
            },
        ],
        cavities: vec![
            StockAirCavity {
                t_start: 14.0,
                t_end: 17.0,
                height_mm: 3.0,
                start_wcs: [0.0, 4.5, -4.0],
                end_wcs: [0.0, 4.5, -7.0],
            },
            StockAirCavity {
                t_start: 22.0,
                t_end: 25.0,
                height_mm: 3.0,
                start_wcs: [0.0, 4.5, -12.0],
                end_wcs: [0.0, 4.5, -15.0],
            },
        ],
        max_cavity_height_mm: Some(3.0),
    });
    assert!(verify_stacked_ray_cavities(&stacked_ray, 2).is_ok());
    assert!(verify_stacked_ray_cavities(&stacked_ray, 3).is_err());
}
