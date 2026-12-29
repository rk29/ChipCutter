//! Deterministic negative assertion unit tests for Milestone `p45-m8` closing GUI
//! verifiers (`desktop_toolbar_overlays_and_panels_p45.feature`).

use crate::{
    builders::gui_harness::ModalStabilityReport,
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture, GuiViewportRenderStats,
    },
    registry::StepError,
    steps::gui::shell_panels_coverage::toolbar_and_viewport_steps::{
        verify_m8_backplot_and_gcode, verify_m8_bridge_focus_jobs, verify_m8_browser_sections,
        verify_m8_palette_status_diag, verify_m8_picking_orientation,
        verify_m8_settings_props_post, verify_m8_specialty_cards, verify_m8_toolbar_and_samples,
        verify_m8_viewport_overlays, verify_m8_wizards_vector,
    },
};

fn ok_stats() -> GuiViewportRenderStats {
    GuiViewportRenderStats {
        width: 320,
        height: 240,
        png_byte_len: 12_000,
        decoded_width: 320,
        decoded_height: 240,
        total_pixels: 76_800,
        non_background_pixels: 4000,
        distinct_quantized_colors: 32,
        diff_pixels_vs_baseline: 1200,
        mean_abs_rgb_delta_vs_baseline: 12.0,
    }
}

fn ok_stability() -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: "test_modal".to_string(),
        frame_count: 10,
        settled_rect: egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(640.0, 480.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["Settings".to_string()],
    }
}

#[test]
fn m8_toolbar_samples_verifier_rejects_missing_banner_and_exotic_glyphs() {
    let mut cap = GuiM8ToolbarSamplesCapture {
        toolbar_ops_created: 3,
        sketch_created_from_toolbar: true,
        pure2d_samples_loaded: 6,
        catalog_3d_samples_loaded: 2,
        revision_v2_rebind_completed: true,
        reload_banner_rendered: false,
        cancel_generation_logged: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_toolbar_and_samples(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.reload_banner_rendered = true;
    assert!(verify_m8_toolbar_and_samples(&cap).is_ok());
    cap.exotic_glyph_violations.push("tofu".to_string());
    assert!(matches!(
        verify_m8_toolbar_and_samples(&cap),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn m8_viewport_overlays_verifier_rejects_unchanged_frame_and_short_cutter_count() {
    let mut cap = GuiM8ViewportOverlayCapture {
        rotary_sector_stats: ok_stats(),
        gpu_heightfield_stats: ok_stats(),
        gpu_cylindrical_stats: ok_stats(),
        specialty_cutters_rendered: 9,
        measure_cards_rendered: 6,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_viewport_overlays(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.specialty_cutters_rendered = 10;
    assert!(verify_m8_viewport_overlays(&cap).is_ok());
    cap.gpu_cylindrical_stats.diff_pixels_vs_baseline = 0;
    assert!(matches!(
        verify_m8_viewport_overlays(&cap),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn m8_specialty_cards_verifier_rejects_missing_deburr_or_feed_opt() {
    let mut cap = GuiM8SpecialtyCardsCapture {
        indexed_rotary_card_rendered: true,
        feed_optimization_controls_rendered: true,
        slot_undercut_card_rendered: true,
        dovetail_card_rendered: true,
        deburr3d_card_rendered: false,
        avoid_card_rendered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_specialty_cards(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.deburr3d_card_rendered = true;
    assert!(verify_m8_specialty_cards(&cap).is_ok());
}

#[test]
fn m8_browser_sections_verifier_rejects_missing_badges() {
    let mut cap = GuiM8BrowserSectionsCapture {
        multi_body_rows_rendered: true,
        fixture_badge_rendered: false,
        transform_badge_rendered: true,
        models_add_menu_opened: true,
        tools_sections_rendered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_browser_sections(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.fixture_badge_rendered = true;
    assert!(verify_m8_browser_sections(&cap).is_ok());
}

#[test]
fn m8_settings_props_post_verifier_rejects_drifting_modal_and_incomplete_tabs() {
    let mut cap = GuiM8SettingsPropsPostCapture {
        mcp_section_guides_rendered: true,
        mcp_token_generated: true,
        custom_material_rendered: true,
        post_tabs_visited: 3,
        post_profile_cloned: true,
        settings_stability: Some(ok_stability()),
        post_stability: Some(ok_stability()),
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_settings_props_post(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.post_tabs_visited = 4;
    assert!(verify_m8_settings_props_post(&cap).is_ok());
    if let Some(ref mut rep) = cap.settings_stability {
        rep.max_width_drift_px = 1.5;
    }
    assert!(matches!(
        verify_m8_settings_props_post(&cap),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn m8_backplot_and_gcode_verifier_rejects_missing_stock_mode() {
    let mut cap = GuiM8BackplotGcodeCapture {
        backplot_stock_modes_rendered: 3,
        backplot_banner_rendered: true,
        gcode_preview_split_tabs_rendered: true,
        gcode_export_gate_triggered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_backplot_and_gcode(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.backplot_stock_modes_rendered = 4;
    assert!(verify_m8_backplot_and_gcode(&cap).is_ok());
}

#[test]
fn m8_bridge_focus_jobs_verifier_rejects_partial_focus_or_failed_job() {
    let mut cap = GuiM8BridgeFocusJobsCapture {
        focus_targets_succeeded: 6,
        bridge_generate_ok: true,
        bridge_simulate_ok: true,
        bridge_export_gcode_ok: true,
        sim_finish_breakdown_rendered: true,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_bridge_focus_jobs(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.focus_targets_succeeded = 7;
    assert!(verify_m8_bridge_focus_jobs(&cap).is_ok());
    cap.bridge_simulate_ok = false;
    assert!(matches!(
        verify_m8_bridge_focus_jobs(&cap),
        Err(StepError::Assertion(_))
    ));
}

#[test]
fn m8_picking_orientation_verifier_rejects_missing_multi_part_align() {
    let mut cap = GuiM8PickingOrientationCapture {
        single_part_lay_flat_applied: true,
        single_part_align_edge_applied: true,
        multi_part_lay_flat_applied: true,
        multi_part_align_edge_applied: false,
        undo_count_after_picks: 4,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_picking_orientation(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.multi_part_align_edge_applied = true;
    assert!(verify_m8_picking_orientation(&cap).is_ok());
}

#[test]
fn m8_palette_status_diag_verifier_rejects_missing_commands_or_status_bar() {
    let mut cap = GuiM8PaletteStatusDiagCapture {
        palette_commands_executed: 45,
        ops_created_via_palette: 19,
        status_bar_rendered: false,
        diagnostics_filters_exercised: 3,
        workspace_modes_rendered: 4,
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_palette_status_diag(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.status_bar_rendered = true;
    assert!(verify_m8_palette_status_diag(&cap).is_ok());
}

#[test]
fn m8_wizards_vector_verifier_rejects_missing_stability_or_options() {
    let mut cap = GuiM8WizardsVectorCapture {
        soft_jaw_options_rendered: true,
        fixture_plate_options_rendered: true,
        vector_import_options_rendered: false,
        soft_jaw_stability: Some(ok_stability()),
        fixture_plate_stability: Some(ok_stability()),
        exotic_glyph_violations: Vec::new(),
    };
    assert!(matches!(
        verify_m8_wizards_vector(&cap),
        Err(StepError::Assertion(_))
    ));
    cap.vector_import_options_rendered = true;
    assert!(verify_m8_wizards_vector(&cap).is_ok());
}
