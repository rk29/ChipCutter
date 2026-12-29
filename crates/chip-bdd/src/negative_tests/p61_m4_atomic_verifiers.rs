//! Deterministic negative-assertion unit tests for all atomic `Then` verifiers introduced during
//! the Phase 61 `.feature` contract-cleanup pass (`p61-m4`).

use chip_cam::{DetectedEntryMode, RotaryChuckKind, RotaryFixturePreset, RotaryJawOrientation};
use chip_math::{Aabb3, DVec2, DVec3};
use chip_post::PostOutputFile;
use chip_sim::SurfaceFinishReport;

use crate::{
    builders::tools::{ball_endmill, flat_endmill},
    driver::{
        DriverMcpSecurityRejectionOutcome, DriverSimResult, McpHttpChunkedPingCapture,
        cli_command_coverage_types::{
            CliR2InspectFormatsOutcome, CliR2KeepoutLifecycleOutcome, CliR2PresetsCrudOutcome,
            CliR2SimulateMetrologyOutcome, CliR2ToolsProjectEditOutcome,
        },
    },
    steps::{
        cam_2d::verify_fusion_imported_presets,
        cam_3d::{
            verify_adaptive3d_flat_plateau_levels, verify_adaptive3d_intermediate_terrace_levels,
            verify_blind_slot_entry_bore, verify_blind_slot_multipass,
            verify_rotary2linear_step_angular_sector_report,
            verify_rotary2linear_step_u_window_report, verify_waterline_ramped_descents,
            verify_waterline_ramped_inside_silhouette, verify_waterline_ramped_stock_allowance,
        },
        cam_boundaries::{
            verify_report_lollipop_neck_clipping, verify_report_lollipop_open_air_entry,
        },
        cam_rotary::{verify_indexed_rotary_angle_report, verify_indexed_rotary_retract_report},
        cli_command_coverage::{
            verify_r2_inspect_single_format, verify_r2_keepout_clearance,
            verify_r2_preset_overwritten_rpm, verify_r2_sim_heightmap_probes,
            verify_r2_sim_smooth_preview, verify_r2_sim_stock_stl, verify_r2_sim_surface_finish,
            verify_r2_sim_tridexel_probes, verify_r2_tools_project_edit_flat,
        },
        mcp_automation::{
            verify_mcp_cross_origin_edit_403, verify_mcp_simulation_passed,
            verify_mcp_unauthenticated_bind_refused, verify_mcp_unauthorized_edit_401,
            verify_mcp_validation_passed,
        },
        mcp_full_surface::{
            McpGuiFocusCapture, verify_gui_focus_item_ok, verify_gui_frame_setup_part_ok,
            verify_gui_select_model_ok,
        },
        mcp_http_sessions::{
            verify_mcp_http_health_ok, verify_mcp_http_init_accepted, verify_mcp_http_ping_ok,
        },
        orientation_workholding::{
            verify_rotary_fixture_default_four_jaw, verify_rotary_fixture_keepout_geometry,
        },
        params::CliInspectFormatKind,
        post::{
            verify_post_emits_canned_cycles, verify_post_emits_coolant,
            verify_post_emits_cutter_comp, verify_post_emits_line_numbers,
            verify_post_emits_path_blending, verify_post_emits_vertical_arcs,
        },
        setups::{
            verify_setup_stock_encloses_only_included_part,
            verify_setup_toolpath_machines_only_included_part,
        },
        simulation::surface_finish::{
            verify_collision_diagnostics_match, verify_combined_rotary_surface_velocity,
            verify_remaining_stock_metrology_matches, verify_rotary_dwell_and_speed_spikes,
        },
    },
    workflows::orientation_workholding::{RotaryFixtureOutcome, RotaryFixtureRequest},
};

fn mock_post_file(content: &str) -> Vec<PostOutputFile> {
    vec![PostOutputFile {
        filename: "job.nc".to_string(),
        content: content.to_string(),
        line_count: content.lines().count(),
        max_line_chars: 64,
        tool_numbers: vec![1],
        operation_names: vec!["Op1".to_string()],
        est_time_sec: 10.0,
        warnings: Vec::new(),
    }]
}

#[test]
fn negative_cli_r2_parameterized_and_split_verifiers_reject_defects() {
    let ok_insp = CliR2InspectFormatsOutcome {
        inspected_kind: "vector_2d".to_string(),
        imperial_human_non_empty: true,
        ..Default::default()
    };
    assert!(verify_r2_inspect_single_format(&ok_insp, CliInspectFormatKind::Vector2d).is_ok());
    assert!(verify_r2_inspect_single_format(&ok_insp, CliInspectFormatKind::Step).is_err());

    let ok_tool = CliR2ToolsProjectEditOutcome {
        edited_tool_id: "t_flat_r2".to_string(),
        persisted_diameter_mm: 6.25,
        persisted_flutes: 3,
        inspect_human_non_empty: true,
        ..Default::default()
    };
    assert!(verify_r2_tools_project_edit_flat(&ok_tool, 6.25, 3).is_ok());
    assert!(verify_r2_tools_project_edit_flat(&ok_tool, 8.0, 3).is_err());
    assert!(verify_r2_tools_project_edit_flat(&ok_tool, 6.25, 4).is_err());

    let ok_preset = CliR2PresetsCrudOutcome {
        overwrite_succeeded: true,
        persisted_rpm: 14_200.0,
        ..Default::default()
    };
    assert!(verify_r2_preset_overwritten_rpm(&ok_preset, 14_200.0).is_ok());
    assert!(verify_r2_preset_overwritten_rpm(&ok_preset, 12_000.0).is_err());

    let ok_ko = CliR2KeepoutLifecycleOutcome {
        radial_clearance_mm: 2.75,
        ..Default::default()
    };
    assert!(verify_r2_keepout_clearance(&ok_ko, 2.75).is_ok());
    assert!(verify_r2_keepout_clearance(&ok_ko, 1.5).is_err());

    let ok_sim = CliR2SimulateMetrologyOutcome {
        tridexel_ray_hits: 1,
        heightmap_ray_hits: 1,
        smooth_preview_present: true,
        surface_finish_present: true,
        stock_stl_exists: true,
    };
    assert!(verify_r2_sim_tridexel_probes(&ok_sim).is_ok());
    assert!(verify_r2_sim_heightmap_probes(&ok_sim).is_ok());
    assert!(verify_r2_sim_smooth_preview(&ok_sim).is_ok());
    assert!(verify_r2_sim_surface_finish(&ok_sim).is_ok());
    assert!(verify_r2_sim_stock_stl(&ok_sim).is_ok());

    let empty_sim = CliR2SimulateMetrologyOutcome::default();
    assert!(verify_r2_sim_tridexel_probes(&empty_sim).is_err());
    assert!(verify_r2_sim_heightmap_probes(&empty_sim).is_err());
    assert!(verify_r2_sim_smooth_preview(&empty_sim).is_err());
    assert!(verify_r2_sim_surface_finish(&empty_sim).is_err());
    assert!(verify_r2_sim_stock_stl(&empty_sim).is_err());
}

#[test]
fn negative_mcp_atomic_verifiers_reject_defects() {
    let mut cap = McpHttpChunkedPingCapture {
        health_http_status: 200,
        health_status_ok: true,
        ping_http_status: 200,
        ping_has_result: true,
        stateless_ping_count: 1,
        init_http_status: 200,
        init_minted_session_id: "chipmcp-123".to_string(),
        initialized_notif_http_status: 202,
        ..Default::default()
    };
    assert!(verify_mcp_http_health_ok(&cap).is_ok());
    assert!(verify_mcp_http_ping_ok(&cap).is_ok());
    assert!(verify_mcp_http_init_accepted(&cap).is_ok());

    cap.health_status_ok = false;
    assert!(verify_mcp_http_health_ok(&cap).is_err());
    cap.ping_http_status = 500;
    assert!(verify_mcp_http_ping_ok(&cap).is_err());
    cap.initialized_notif_http_status = 200;
    assert!(verify_mcp_http_init_accepted(&cap).is_err());

    assert!(verify_mcp_validation_passed(true).is_ok());
    assert!(verify_mcp_validation_passed(false).is_err());
    assert!(verify_mcp_simulation_passed(true, 0).is_ok());
    assert!(verify_mcp_simulation_passed(true, 1).is_err());

    let mut rej = DriverMcpSecurityRejectionOutcome {
        unauthenticated_network_bind_refused: true,
        missing_token_status: 401,
        wrong_token_status: 401,
        cross_origin_status: 403,
        project_untouched_after_rejections: true,
    };
    assert!(verify_mcp_unauthenticated_bind_refused(&rej).is_ok());
    assert!(verify_mcp_unauthorized_edit_401(&rej).is_ok());
    assert!(verify_mcp_cross_origin_edit_403(&rej).is_ok());

    rej.unauthenticated_network_bind_refused = false;
    assert!(verify_mcp_unauthenticated_bind_refused(&rej).is_err());
    rej.missing_token_status = 200;
    assert!(verify_mcp_unauthorized_edit_401(&rej).is_err());
    rej.cross_origin_status = 200;
    assert!(verify_mcp_cross_origin_edit_403(&rej).is_err());

    let mut focus = McpGuiFocusCapture {
        focus_item_ok: true,
        select_model_ok: true,
        focus_setup_part_ok: true,
        target_model_id: "m1".to_string(),
        reported_model_id: "m1".to_string(),
        gizmo_enabled: true,
    };
    assert!(verify_gui_focus_item_ok(&focus).is_ok());
    assert!(verify_gui_select_model_ok(&focus).is_ok());
    assert!(verify_gui_frame_setup_part_ok(&focus).is_ok());

    focus.focus_item_ok = false;
    assert!(verify_gui_focus_item_ok(&focus).is_err());
    focus.select_model_ok = false;
    assert!(verify_gui_select_model_ok(&focus).is_err());
    focus.gizmo_enabled = false;
    assert!(verify_gui_frame_setup_part_ok(&focus).is_err());
}

#[test]
fn negative_cam_and_rotary_atomic_verifiers_reject_defects() {
    assert!(
        verify_adaptive3d_intermediate_terrace_levels(
            &[-2.0, -8.0],
            &[-2.0, -4.0, -6.0, -8.0],
            0.0,
            -10.0,
        )
        .is_ok()
    );
    assert!(
        verify_adaptive3d_intermediate_terrace_levels(&[-2.0, -8.0], &[-2.0, -8.0], 0.0, -10.0)
            .is_err()
    );
    assert!(
        verify_adaptive3d_flat_plateau_levels(&[-2.0, -8.0], &[-2.0, -5.0, -8.0], -5.0).is_ok()
    );
    assert!(
        verify_adaptive3d_flat_plateau_levels(&[-2.0, -5.0], &[-2.0, -5.0, -8.0], -5.0).is_err()
    );
    assert!(
        verify_adaptive3d_flat_plateau_levels(&[-2.0, -8.0], &[-2.0, -6.0, -8.0], -5.0).is_err()
    );

    assert!(
        verify_waterline_ramped_inside_silhouette([-10.0, -10.0, -5.0], [10.0, 10.0, 0.0], 12.0)
            .is_ok()
    );
    assert!(
        verify_waterline_ramped_inside_silhouette([-15.0, -10.0, -5.0], [10.0, 10.0, 0.0], 12.0)
            .is_err()
    );
    assert!(verify_waterline_ramped_stock_allowance(2, 10).is_ok());
    assert!(verify_waterline_ramped_stock_allowance(1, 10).is_err());
    assert!(verify_waterline_ramped_descents(3, &[DetectedEntryMode::LinearRamp]).is_ok());
    assert!(verify_waterline_ramped_descents(2, &[DetectedEntryMode::LinearRamp]).is_err());

    assert!(verify_blind_slot_entry_bore(2).is_ok());
    assert!(verify_blind_slot_entry_bore(0).is_err());
    assert!(verify_blind_slot_multipass(2, 1.0, 4, -11.0, -11.0).is_ok());
    assert!(verify_blind_slot_multipass(1, 1.0, 4, -11.0, -11.0).is_err());
    assert!(verify_blind_slot_multipass(2, 0.1, 4, -11.0, -11.0).is_err());

    let mut rep = super::measurement_queries::empty_toolpath_report();
    rep.summary.segment_count = 12;
    rep.summary.cut_move_count = 10;
    rep.cutting_bounds_min_wcs = [0.0, 15.0, -5.0];
    rep.cutting_bounds_max_wcs = [20.0, 25.0, 0.0];
    rep.summary.bounds_max_wcs = [20.0, 30.0, 5.0];
    rep.rotary_angle_min_deg = Some(30.0);
    rep.rotary_angle_max_deg = Some(120.0);
    rep.rapid_bounds_max_wcs = [20.0, 25.0, 40.0];
    rep.min_retract_z_wcs = Some(40.0);
    assert!(verify_rotary2linear_step_u_window_report(&rep, (0.0, 20.0)).is_ok());
    assert!(verify_rotary2linear_step_u_window_report(&rep, (5.0, 15.0)).is_err());
    assert!(verify_rotary2linear_step_angular_sector_report(&rep, (30.0, 120.0)).is_ok());
    assert!(verify_rotary2linear_step_angular_sector_report(&rep, (45.0, 90.0)).is_err());

    assert!(verify_report_lollipop_neck_clipping(&rep, 10.0, 2.0, 1.0).is_ok());
    assert!(verify_report_lollipop_neck_clipping(&rep, 14.0, 2.0, 1.0).is_err());
    assert!(verify_report_lollipop_open_air_entry(&rep, 10.0, 5.0, 1.0).is_ok());
    assert!(verify_report_lollipop_open_air_entry(&rep, 28.0, 5.0, 1.0).is_err());

    rep.rotary_angle_min_deg = Some(90.0);
    rep.rotary_angle_max_deg = Some(90.0);
    assert!(verify_indexed_rotary_angle_report(&rep, 90.0).is_ok());
    assert!(verify_indexed_rotary_angle_report(&rep, 180.0).is_err());
    assert!(verify_indexed_rotary_retract_report(&rep, 35.0).is_ok());
    assert!(verify_indexed_rotary_retract_report(&rep, 45.0).is_err());

    let flat = flat_endmill("f1", 1, 6.0).build();
    let ball = ball_endmill("b1", 2, 6.35).build();
    assert!(verify_fusion_imported_presets(1, 2, &[flat, ball], 10_000.0, 0.03, 400.0).is_err());
}

#[test]
fn negative_post_setups_and_sim_atomic_verifiers_reject_defects() {
    let files =
        mock_post_file("N10 G41 G42 G40 G18 G19\nN20 M8 M7 M9 G81 G82 P0.5 G73 G80 G64 P0.05\n");
    assert!(verify_post_emits_cutter_comp(&files).is_ok());
    assert!(verify_post_emits_vertical_arcs(&files).is_ok());
    assert!(verify_post_emits_coolant(&files).is_ok());
    assert!(verify_post_emits_canned_cycles(&files).is_ok());
    assert!(verify_post_emits_line_numbers(&files).is_ok());
    assert!(verify_post_emits_path_blending(&files).is_ok());

    let empty = mock_post_file("G0 Z10\n");
    assert!(verify_post_emits_cutter_comp(&empty).is_err());
    assert!(verify_post_emits_vertical_arcs(&empty).is_err());
    assert!(verify_post_emits_coolant(&empty).is_err());
    assert!(verify_post_emits_canned_cycles(&empty).is_err());
    assert!(verify_post_emits_line_numbers(&empty).is_err());
    assert!(verify_post_emits_path_blending(&empty).is_err());

    let bb_a = Aabb3::new(DVec3::new(0.0, 0.0, 0.0), DVec3::new(30.0, 20.0, 10.0));
    let bb_b = Aabb3::new(DVec3::new(60.0, 0.0, 0.0), DVec3::new(90.0, 20.0, 10.0));
    let stock_a = Aabb3::new(DVec3::new(-2.0, -2.0, -1.0), DVec3::new(32.0, 22.0, 11.0));
    assert!(
        verify_setup_stock_encloses_only_included_part(
            "S1",
            &stock_a,
            &bb_a,
            &bb_b,
            [2.0, 1.0, 1.0],
        )
        .is_ok()
    );
    let stock_both = Aabb3::new(DVec3::new(-2.0, -2.0, -1.0), DVec3::new(92.0, 22.0, 11.0));
    assert!(
        verify_setup_stock_encloses_only_included_part(
            "S1",
            &stock_both,
            &bb_a,
            &bb_b,
            [2.0, 1.0, 1.0],
        )
        .is_err()
    );
    assert!(
        verify_setup_toolpath_machines_only_included_part(
            "S1",
            (DVec2::new(2.0, 2.0), DVec2::new(28.0, 18.0)),
            &bb_a,
            &bb_b,
        )
        .is_ok()
    );
    assert!(
        verify_setup_toolpath_machines_only_included_part(
            "S1",
            (DVec2::new(2.0, 2.0), DVec2::new(70.0, 18.0)),
            &bb_a,
            &bb_b,
        )
        .is_err()
    );

    let req = RotaryFixtureRequest {
        preset: RotaryFixturePreset::CarveraAir4thAxis,
        chuck_kind: RotaryChuckKind::FourJaw,
        jaw_orientation: RotaryJawOrientation::Forward,
        include_tailstock: true,
        stock_length_mm: 60.0,
        stock_diameter_mm: 30.0,
    };
    let mut out = RotaryFixtureOutcome {
        default_chuck_is_four_jaw: true,
        applied_chuck_kind: RotaryChuckKind::FourJaw,
        applied_jaw_orientation: RotaryJawOrientation::Forward,
        has_tailstock: true,
        resolved_triangle_count: 48,
        resolved_span_u_mm: 120.0,
        encroaching_fixture_collisions: 0,
        safe_fixture_collisions: 0,
    };
    assert!(verify_rotary_fixture_default_four_jaw(&out).is_ok());
    assert!(verify_rotary_fixture_keepout_geometry(&req, &out).is_ok());
    out.default_chuck_is_four_jaw = false;
    assert!(verify_rotary_fixture_default_four_jaw(&out).is_err());
    out.resolved_triangle_count = 4;
    assert!(verify_rotary_fixture_keepout_geometry(&req, &out).is_err());

    let mut sf = SurfaceFinishReport {
        analyzed_vertex_count: 100,
        min_vc_m_min: 50.0,
        median_vc_m_min: 100.0,
        p95_vc_m_min: 150.0,
        max_vc_m_min: 200.0,
        min_surface_feed_mm_min: 200.0,
        median_surface_feed_mm_min: 400.0,
        max_surface_feed_mm_min: 600.0,
        rubbing_area_pct: 5.0,
        dwell_area_pct: 2.0,
        speed_spike_area_pct: 1.0,
        median_estimated_cusp_um: 3.0,
        p95_estimated_cusp_um: 6.0,
        estimated_finish_score: 0.85,
        material_recommended_vc_range_m_min: (80.0, 220.0),
        per_operation: Vec::new(),
    };
    assert!(verify_combined_rotary_surface_velocity(&sf).is_ok());
    assert!(verify_rotary_dwell_and_speed_spikes(&sf).is_ok());
    sf.median_surface_feed_mm_min = 0.0;
    assert!(verify_combined_rotary_surface_velocity(&sf).is_err());
    sf.dwell_area_pct = 150.0;
    assert!(verify_rotary_dwell_and_speed_spikes(&sf).is_err());

    let base = DriverSimResult {
        carried_over_from_setup: None,
        stock_kind: "box".to_string(),
        initial_stock_volume_mm3: 1000.0,
        starting_stock_volume_mm3: 1000.0,
        remaining_stock_volume_mm3: 800.0,
        removed_volume_mm3: 200.0,
        total_time_sec: 10.0,
        critical_error_count: 0,
        warning_count: 0,
        diagnostics: Vec::new(),
        error_report: None,
        surface_finish_report: None,
        smooth_preview: None,
        ray_probes: Vec::new(),
        tab_verification: None,
        rotary_zone_metrics: None,
        full_result: None,
        backend_is_gpu: false,
        exported_stock_stl_bytes: None,
    };
    let mut rerun = base.clone();
    rerun.surface_finish_report = Some(sf);
    assert!(verify_remaining_stock_metrology_matches(&base, &rerun).is_ok());
    assert!(verify_collision_diagnostics_match(&base, &rerun).is_ok());
    rerun.removed_volume_mm3 = 250.0;
    assert!(verify_remaining_stock_metrology_matches(&base, &rerun).is_err());
    rerun.critical_error_count = 1;
    assert!(verify_collision_diagnostics_match(&base, &rerun).is_err());
}
