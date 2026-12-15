//! Rule 4 negative assertion unit tests for Phase 45 Milestone `p45-m6` (`chip-gui` Levers A & B:
//! Live Desktop GUI–MCP Bridge workflows and Headless Offscreen `wgpu` 3D Viewport & Gizmo
//! Rendering).
//!
//! Proves that:
//! - `ViewportCaptureScene` and `AutomationServerMode` (`local-read-only`) accept all registered
//!   kebab-case tokens and reject malformed/camelCase/unknown tokens.
//! - Every Lever A verifier (`verify_live_mcp_inspection_query`,
//!   `verify_workspace_layout_stability_and_ascii`, `verify_live_mcp_authoring_and_undo_redo`,
//!   `verify_live_mcp_async_pipeline`, `verify_live_mcp_read_only_guard`) fails cleanly on
//!   defective/mutated/drifting/tofu-glyph state.
//! - Every Lever B verifier (`analyze_offscreen_render_stats`,
//!   `verify_render_stats_non_blank_and_distinct`, `verify_part_stock_fixtures_capture`,
//!   `verify_toolpaths_cutter_sim_capture`, `verify_boundaries_keepouts_reach_measure_capture`,
//!   `verify_transform_wcs_rotary_sketch_capture`) fails cleanly on blank/uniform frames, corrupt
//!   or empty PNGs, identical-to-baseline captures, or missing scene visual flags.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::{
    driver::{
        GuiMcpAsyncPipelineCapture, GuiMcpAuthorUndoCapture, GuiMcpInspectionCapture,
        GuiMcpReadOnlyGuardCapture, GuiViewportCaptureAudit, GuiViewportRenderStats,
        gui::mcp_bridge_viewport_p45::analyze_offscreen_render_stats,
    },
    steps::{
        gui::{
            mcp_bridge_p45::{
                verify_live_mcp_async_pipeline, verify_live_mcp_authoring_and_undo_redo,
                verify_live_mcp_inspection_query, verify_live_mcp_read_only_guard,
                verify_workspace_layout_stability_and_ascii,
            },
            viewport_capture_p45::{
                verify_boundaries_keepouts_reach_measure_capture,
                verify_part_stock_fixtures_capture, verify_render_stats_non_blank_and_distinct,
                verify_toolpaths_cutter_sim_capture, verify_transform_wcs_rotary_sketch_capture,
            },
        },
        params::{AutomationServerMode, ViewportCaptureScene},
    },
    template::{StepParam, is_valid_kebab_case},
};

fn valid_render_stats() -> GuiViewportRenderStats {
    GuiViewportRenderStats {
        width: 320,
        height: 240,
        png_byte_len: 12_345,
        decoded_width: 320,
        decoded_height: 240,
        total_pixels: 320 * 240,
        non_background_pixels: 12_000,
        distinct_quantized_colors: 28,
        diff_pixels_vs_baseline: 2_400,
        mean_abs_rgb_delta_vs_baseline: 4.5,
    }
}

#[test]
fn p45_m6_step_param_tokens_valid_kebab_and_reject_malformed() {
    for &tok in ViewportCaptureScene::VARIANTS {
        assert!(
            is_valid_kebab_case(tok),
            "ViewportCaptureScene token '{tok}' must be kebab-case"
        );
        assert!(
            ViewportCaptureScene::parse(tok).is_some(),
            "ViewportCaptureScene::parse must accept '{tok}'"
        );
    }
    for bad in [
        "",
        "PartStockAndFixtures",
        "part_stock_and_fixtures",
        "part-stock-and-fixtures ",
        "unknown-scene",
    ] {
        assert!(
            ViewportCaptureScene::parse(bad).is_none(),
            "ViewportCaptureScene::parse must reject '{bad}'"
        );
    }

    assert_eq!(
        AutomationServerMode::parse("local-read-only"),
        Some(AutomationServerMode::LocalReadOnly)
    );
    for &tok in AutomationServerMode::VARIANTS {
        assert!(is_valid_kebab_case(tok));
        assert!(AutomationServerMode::parse(tok).is_some());
    }
    for bad in ["", "LocalReadOnly", "local_read_only", "read-only"] {
        assert!(
            AutomationServerMode::parse(bad).is_none(),
            "AutomationServerMode::parse must reject '{bad}'"
        );
    }
}

#[test]
fn p45_m6_negative_lever_a_inspection_and_layout_stability_verifiers() {
    let good = GuiMcpInspectionCapture {
        tools_count: 35,
        has_gui_tools: true,
        has_gui_state_resource: true,
        expected_project_name: "Machined Plate".to_string(),
        expected_setup_id: "setup_1".to_string(),
        expected_op_id: "op_1".to_string(),
        gui_state_resource_project_name: "Machined Plate".to_string(),
        summary_resource_project_name: "Machined Plate".to_string(),
        session_state_setup_id: Some("setup_1".to_string()),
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
    assert!(verify_live_mcp_inspection_query(&good).is_ok());
    assert!(
        verify_workspace_layout_stability_and_ascii(
            good.layout_frame_count,
            good.layout_max_height_drift_px,
            &good.layout_exotic_glyph_violations
        )
        .is_ok()
    );

    let mut bad_proj = good.clone();
    bad_proj.gui_state_resource_project_name = "Wrong Project".to_string();
    assert!(verify_live_mcp_inspection_query(&bad_proj).is_err());

    let mut bad_focus = good.clone();
    bad_focus.focused_op_matches = false;
    assert!(verify_live_mcp_inspection_query(&bad_focus).is_err());

    let mut bad_capture = good.clone();
    bad_capture.capture_viewport_png_ok = false;
    assert!(verify_live_mcp_inspection_query(&bad_capture).is_err());

    let mut bad_telemetry = good.clone();
    bad_telemetry.telemetry_total_calls = 0;
    assert!(verify_live_mcp_inspection_query(&bad_telemetry).is_err());

    // Layout stability & exotic glyph rejection:
    assert!(verify_workspace_layout_stability_and_ascii(9, 0.0, &[]).is_err());
    assert!(verify_workspace_layout_stability_and_ascii(10, 1.5, &[]).is_err());
    assert!(verify_workspace_layout_stability_and_ascii(10, f32::NAN, &[]).is_err());
    assert!(
        verify_workspace_layout_stability_and_ascii(10, 0.0, &["bad glyph ✓".to_string()]).is_err()
    );
}

#[test]
fn p45_m6_negative_lever_a_author_undo_async_and_readonly_verifiers() {
    let good_undo = GuiMcpAuthorUndoCapture {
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
    };
    assert!(verify_live_mcp_authoring_and_undo_redo(&good_undo).is_ok());

    let mut bad_undo = good_undo.clone();
    bad_undo.ops_after_undo = 1;
    assert!(verify_live_mcp_authoring_and_undo_redo(&bad_undo).is_err());

    let mut bad_redo = good_undo.clone();
    bad_redo.keepouts_after_redo = 0;
    assert!(verify_live_mcp_authoring_and_undo_redo(&bad_redo).is_err());

    let good_async = GuiMcpAsyncPipelineCapture {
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
    };
    assert!(verify_live_mcp_async_pipeline(&good_async).is_ok());

    let mut empty_tp = good_async.clone();
    empty_tp.total_segment_count = 0;
    assert!(verify_live_mcp_async_pipeline(&empty_tp).is_err());

    let mut no_cut_sim = good_async.clone();
    no_cut_sim.sim_remaining_volume_mm3 = no_cut_sim.sim_initial_volume_mm3;
    assert!(verify_live_mcp_async_pipeline(&no_cut_sim).is_err());

    let good_ro = GuiMcpReadOnlyGuardCapture {
        read_only_enabled: true,
        session_state_ok: true,
        project_info_ok: true,
        gui_state_resource_ok: true,
        write_op_add_rejected: true,
        write_op_add_mentions_read_only: true,
        write_undo_redo_rejected: true,
        write_undo_redo_mentions_read_only: true,
        write_generate_rejected: true,
        project_unchanged: true,
        undo_len_unchanged: true,
        status_bar_frame_count: 10,
        status_bar_max_height_drift_px: 0.0,
        status_bar_exotic_glyph_violations: Vec::new(),
    };
    assert!(verify_live_mcp_read_only_guard(&good_ro).is_ok());

    let mut mutated_ro = good_ro.clone();
    mutated_ro.project_unchanged = false;
    assert!(verify_live_mcp_read_only_guard(&mutated_ro).is_err());

    let mut allowed_write_ro = good_ro.clone();
    allowed_write_ro.write_op_add_rejected = false;
    assert!(verify_live_mcp_read_only_guard(&allowed_write_ro).is_err());

    let mut drifted_ro = good_ro.clone();
    drifted_ro.status_bar_max_height_drift_px = 2.4;
    assert!(verify_live_mcp_read_only_guard(&drifted_ro).is_err());
}

#[test]
fn p45_m6_negative_lever_b_blank_corrupt_and_missing_overlay_verifiers() {
    // 1. Corrupt / zero-byte PNG rejected by analyze_offscreen_render_stats
    let blank_rgba = vec![24_u8; 64 * 64 * 4];
    assert!(analyze_offscreen_render_stats(&blank_rgba, &[], 64, 64, None).is_err());
    assert!(
        analyze_offscreen_render_stats(&blank_rgba, b"not-a-valid-png-payload", 64, 64, None)
            .is_err()
    );

    // 2. Valid PNG encoding of a completely solid blank frame MUST be rejected as blank/uniform
    let blank_png = chip_gui::encode_rgba_to_png(&blank_rgba, 64, 64).unwrap();
    let blank_stats =
        analyze_offscreen_render_stats(&blank_rgba, &blank_png, 64, 64, Some(&blank_rgba)).unwrap();
    assert!(
        verify_render_stats_non_blank_and_distinct(&blank_stats, "solid-blank", false).is_err()
    );

    // 3. Identical-to-baseline capture MUST be rejected when overlay delta is required
    let mut no_delta = valid_render_stats();
    no_delta.diff_pixels_vs_baseline = 0;
    no_delta.mean_abs_rgb_delta_vs_baseline = 0.0;
    assert!(verify_render_stats_non_blank_and_distinct(&no_delta, "identical", true).is_err());

    // 4. Scene 1 verifier rejects missing stock or fixtures
    let mut s1 = GuiViewportCaptureAudit {
        scene: ViewportCaptureScene::PartStockAndFixtures,
        primary: valid_render_stats(),
        has_stock_visual: true,
        fixture_count: 2,
        fixture_triangle_count: 140,
        ..Default::default()
    };
    assert!(verify_part_stock_fixtures_capture(&s1).is_ok());
    s1.fixture_count = 0;
    assert!(verify_part_stock_fixtures_capture(&s1).is_err());

    // 5. Scene 2 verifier rejects missing cutter mesh or simulated stock
    let mut s2 = GuiViewportCaptureAudit {
        scene: ViewportCaptureScene::ToolpathsCutterAndSimulatedStock,
        primary: valid_render_stats(),
        toolpath_entry_count: 2,
        has_sim_stock_source: true,
        has_sim_cutter_mesh: true,
        ..Default::default()
    };
    assert!(verify_toolpaths_cutter_sim_capture(&s2).is_ok());
    s2.has_sim_cutter_mesh = false;
    assert!(verify_toolpaths_cutter_sim_capture(&s2).is_err());

    // 6. Scene 3 verifier rejects missing boundary/reach/measure/keepout/tab flags
    let mut s3 = GuiViewportCaptureAudit {
        scene: ViewportCaptureScene::BoundariesKeepoutsReachAndMeasure,
        primary: valid_render_stats(),
        secondary: Some(valid_render_stats()),
        has_boundary_preview: true,
        has_keepout_regions: true,
        has_reach_analysis: true,
        has_measure_state: true,
        has_tab_marker: true,
        ..Default::default()
    };
    assert!(verify_boundaries_keepouts_reach_measure_capture(&s3).is_ok());
    s3.has_measure_state = false;
    assert!(verify_boundaries_keepouts_reach_measure_capture(&s3).is_err());

    // 7. Scene 4 verifier rejects missing gizmo, rotary, sketch, or secondary Rotate render
    let mut s4 = GuiViewportCaptureAudit {
        scene: ViewportCaptureScene::TransformWcsRotaryAndSketchGuides,
        primary: valid_render_stats(),
        secondary: Some(valid_render_stats()),
        has_part_transform_gizmo: true,
        has_rotary_gizmo: true,
        sketch_visual_count: 1,
        ..Default::default()
    };
    assert!(verify_transform_wcs_rotary_sketch_capture(&s4).is_ok());
    s4.secondary = None;
    assert!(verify_transform_wcs_rotary_sketch_capture(&s4).is_err());
    s4.secondary = Some(valid_render_stats());
    s4.has_rotary_gizmo = false;
    assert!(verify_transform_wcs_rotary_sketch_capture(&s4).is_err());
}
