//! Negative assertion unit tests for Phase 45 Milestone `p45-m6` (`chip-gui` Levers A & B:
//! Live Desktop GUI–MCP Bridge workflows and Headless Offscreen `wgpu` 3D Viewport & Gizmo
//! Rendering).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::{assert_step_param_hygiene, valid_render_stats};
use crate::{
    driver::{
        GuiMcpAsyncPipelineCapture, GuiMcpAuthorUndoCapture, GuiMcpInspectionCapture,
        GuiViewportCaptureAudit, gui::mcp_bridge_viewport::analyze_offscreen_render_stats,
    },
    steps::{
        gui::{
            mcp_bridge::{
                verify_live_mcp_async_pipeline, verify_live_mcp_authoring_and_undo_redo,
                verify_live_mcp_inspection_query, verify_workspace_layout_stability_and_ascii,
            },
            viewport_capture::{
                verify_boundaries_keepouts_reach_measure_capture,
                verify_part_stock_fixtures_capture, verify_render_stats_non_blank_and_distinct,
                verify_toolpaths_cutter_sim_capture, verify_transform_wcs_rotary_sketch_capture,
            },
        },
        params::{AutomationServerMode, ViewportCaptureScene},
    },
    template::StepParam,
};

#[test]
fn p45_m6_step_param_tokens_valid_kebab_and_reject_malformed() {
    assert_step_param_hygiene::<ViewportCaptureScene>();
    assert_step_param_hygiene::<AutomationServerMode>();
    assert!(AutomationServerMode::parse("local-read-only").is_none());
    assert!(AutomationServerMode::parse("read-only").is_none());
}

#[test]
fn p45_m6_negative_lever_a_inspection_and_layout_stability_verifiers() {
    let good = GuiMcpInspectionCapture {
        tools_count: 35,
        has_gui_tools: true,
        has_gui_state_resource: true,
        expected_project_name: "Machined Plate".into(),
        expected_setup_id: "setup_1".into(),
        expected_op_id: "op_1".into(),
        gui_state_resource_project_name: "Machined Plate".into(),
        summary_resource_project_name: "Machined Plate".into(),
        session_state_setup_id: Some("setup_1".into()),
        project_info_has_setup_and_op: true,
        camera_set_ok: true,
        visibility_set_ok: true,
        focus_item_ok: true,
        focused_op_matches: true,
        select_model_ok: true,
        focus_setup_part_ok: true,
        capture_viewport_png_ok: true,
        telemetry_total_calls: 10,
        telemetry_recent_count: 10,
        layout_frame_count: 10,
        layout_max_height_drift_px: 0.0,
        layout_exotic_glyph_violations: Vec::new(),
    };
    assert_rejects_mutations!(
        fields: good,
        verify_live_mcp_inspection_query,
        [
            gui_state_resource_project_name = "Wrong Project".into(),
            focused_op_matches = false,
            capture_viewport_png_ok = false,
            telemetry_total_calls = 0,
        ]
    );
    assert!(
        verify_workspace_layout_stability_and_ascii(
            good.layout_frame_count,
            good.layout_max_height_drift_px,
            &good.layout_exotic_glyph_violations
        )
        .is_ok()
    );
    assert!(verify_workspace_layout_stability_and_ascii(9, 0.0, &[]).is_err());
    assert!(verify_workspace_layout_stability_and_ascii(10, 1.5, &[]).is_err());
    assert!(verify_workspace_layout_stability_and_ascii(10, f32::NAN, &[]).is_err());
    assert!(verify_workspace_layout_stability_and_ascii(10, 0.0, &["bad glyph ✓".into()]).is_err());
}

#[test]
fn p45_m6_negative_lever_a_author_undo_async_and_readonly_verifiers() {
    assert_rejects_mutations!(
        fields: GuiMcpAuthorUndoCapture {
            ops_before: 0,
            fixtures_before: 0,
            keepouts_before: 0,
            ops_after_add: 1,
            fixtures_after_add: 1,
            keepouts_after_add: 1,
            undo_len_after_add: 3,
            ops_after_undo: 0,
            fixtures_after_undo: 0,
            keepouts_after_undo: 0,
            ops_after_redo: 1,
            fixtures_after_redo: 1,
            keepouts_after_redo: 1,
            all_add_calls_ok: true,
            undo_calls_applied: 3,
            redo_calls_applied: 3,
        },
        verify_live_mcp_authoring_and_undo_redo,
        [ops_after_undo = 1, keepouts_after_redo = 0]
    );
    assert_rejects_mutations!(
        GuiMcpAsyncPipelineCapture {
            generate_http_status: 200,
            generate_is_error: false,
            generate_passed: true,
            generated_op_count: 2,
            total_segment_count: 120,
            simulate_http_status: 200,
            simulate_is_error: false,
            simulate_passed: true,
            sim_total_time_sec: 14.2,
            sim_initial_volume_mm3: 25_000.0,
            sim_remaining_volume_mm3: 18_000.0,
            app_has_active_sim_result: true,
        },
        verify_live_mcp_async_pipeline,
        [
            |c| c.total_segment_count = 0,
            |c| c.sim_remaining_volume_mm3 = c.sim_initial_volume_mm3,
        ]
    );
}

#[test]
fn p45_m6_negative_lever_b_blank_corrupt_and_missing_overlay_verifiers() {
    let blank_rgba = vec![24_u8; 64 * 64 * 4];
    assert!(analyze_offscreen_render_stats(&blank_rgba, &[], 64, 64, None).is_err());
    assert!(
        analyze_offscreen_render_stats(&blank_rgba, b"not-a-valid-png-payload", 64, 64, None)
            .is_err()
    );

    let blank_png = chip_gui::encode_rgba_to_png(&blank_rgba, 64, 64).unwrap();
    let blank_stats =
        analyze_offscreen_render_stats(&blank_rgba, &blank_png, 64, 64, Some(&blank_rgba)).unwrap();
    assert!(
        verify_render_stats_non_blank_and_distinct(&blank_stats, "solid-blank", false).is_err()
    );

    let mut no_delta = valid_render_stats();
    no_delta.diff_pixels_vs_baseline = 0;
    no_delta.mean_abs_rgb_delta_vs_baseline = 0.0;
    assert!(verify_render_stats_non_blank_and_distinct(&no_delta, "identical", true).is_err());

    assert_rejects_mutations!(
        fields: GuiViewportCaptureAudit {
            scene: ViewportCaptureScene::PartStockAndFixtures,
            primary: valid_render_stats(),
            has_stock_visual: true,
            fixture_count: 2,
            fixture_triangle_count: 140,
            ..Default::default()
        },
        verify_part_stock_fixtures_capture,
        [fixture_count = 0]
    );
    assert_rejects_mutations!(
        fields: GuiViewportCaptureAudit {
            scene: ViewportCaptureScene::ToolpathsCutterAndSimulatedStock,
            primary: valid_render_stats(),
            toolpath_entry_count: 2,
            has_sim_stock_source: true,
            has_sim_cutter_mesh: true,
            ..Default::default()
        },
        verify_toolpaths_cutter_sim_capture,
        [has_sim_cutter_mesh = false]
    );
    assert_rejects_mutations!(
        fields: GuiViewportCaptureAudit {
            scene: ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure,
            primary: valid_render_stats(),
            secondary: Some(valid_render_stats()),
            has_boundary_preview: true,
            has_keepout_regions: true,
            has_reach_analysis: true,
            has_measure_state: true,
            has_tab_marker: true,
            ..Default::default()
        },
        verify_boundaries_keepouts_reach_measure_capture,
        [has_measure_state = false]
    );
    assert_rejects_mutations!(
        fields: GuiViewportCaptureAudit {
            scene: ViewportCaptureScene::TransformWcsRotaryAndSketchGuides,
            primary: valid_render_stats(),
            secondary: Some(valid_render_stats()),
            has_part_transform_gizmo: true,
            has_rotary_gizmo: true,
            sketch_visual_count: 1,
            ..Default::default()
        },
        verify_transform_wcs_rotary_sketch_capture,
        [secondary = None, has_rotary_gizmo = false]
    );
}
