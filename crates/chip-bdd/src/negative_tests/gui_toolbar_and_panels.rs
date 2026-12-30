//! Deterministic negative assertion unit tests for Milestone `p45-m8` closing GUI
//! verifiers (`desktop_toolbar_overlays_and_panels_p45.feature`).

use super::{valid_render_stats, valid_stability};
use crate::{
    driver::{
        GuiM8BackplotGcodeCapture, GuiM8BridgeFocusJobsCapture, GuiM8BrowserSectionsCapture,
        GuiM8PaletteStatusDiagCapture, GuiM8PickingOrientationCapture,
        GuiM8SettingsPropsPostCapture, GuiM8SpecialtyCardsCapture, GuiM8ToolbarSamplesCapture,
        GuiM8ViewportOverlayCapture, GuiM8WizardsVectorCapture,
    },
    steps::gui::shell_panels_coverage::toolbar_and_viewport_steps::{
        verify_m8_backplot_and_gcode, verify_m8_bridge_focus_jobs, verify_m8_browser_sections,
        verify_m8_palette_status_diag, verify_m8_picking_orientation,
        verify_m8_settings_props_post, verify_m8_specialty_cards, verify_m8_toolbar_and_samples,
        verify_m8_viewport_overlays, verify_m8_wizards_vector,
    },
};

#[test]
fn m8_toolbar_samples_verifier_rejects_missing_banner_and_exotic_glyphs() {
    assert_rejects_mutations!(
        assertion: GuiM8ToolbarSamplesCapture {
            toolbar_ops_created: 3,
            sketch_created_from_toolbar: true,
            pure2d_samples_loaded: 6,
            catalog_3d_samples_loaded: 2,
            revision_v2_rebind_completed: true,
            reload_banner_rendered: true,
            cancel_generation_logged: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_toolbar_and_samples,
        [
            |c| c.reload_banner_rendered = false,
            |c| c.exotic_glyph_violations.push("tofu".into()),
        ]
    );
}

#[test]
fn m8_viewport_overlays_verifier_rejects_unchanged_frame_and_short_cutter_count() {
    assert_rejects_mutations!(
        assertion: GuiM8ViewportOverlayCapture {
            rotary_sector_stats: valid_render_stats(),
            gpu_heightfield_stats: valid_render_stats(),
            gpu_cylindrical_stats: valid_render_stats(),
            specialty_cutters_rendered: 10,
            measure_cards_rendered: 6,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_viewport_overlays,
        [
            |c| c.specialty_cutters_rendered = 9,
            |c| c.gpu_cylindrical_stats.diff_pixels_vs_baseline = 0,
        ]
    );
}

#[test]
fn m8_specialty_cards_verifier_rejects_missing_deburr_or_feed_opt() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8SpecialtyCardsCapture {
            indexed_rotary_card_rendered: true,
            feed_optimization_controls_rendered: true,
            slot_undercut_card_rendered: true,
            dovetail_card_rendered: true,
            deburr3d_card_rendered: true,
            avoid_card_rendered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_specialty_cards,
        [deburr3d_card_rendered = false]
    );
}

#[test]
fn m8_browser_sections_verifier_rejects_missing_badges() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8BrowserSectionsCapture {
            multi_body_rows_rendered: true,
            fixture_badge_rendered: true,
            transform_badge_rendered: true,
            models_add_menu_opened: true,
            tools_sections_rendered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_browser_sections,
        [fixture_badge_rendered = false]
    );
}

#[test]
fn m8_settings_props_post_verifier_rejects_drifting_modal_and_incomplete_tabs() {
    assert_rejects_mutations!(
        assertion: GuiM8SettingsPropsPostCapture {
            mcp_section_guides_rendered: true,
            mcp_token_generated: true,
            custom_material_rendered: true,
            post_tabs_visited: 4,
            post_profile_cloned: true,
            settings_stability: Some(valid_stability("test_modal")),
            post_stability: Some(valid_stability("test_modal")),
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_settings_props_post,
        [
            |c| c.post_tabs_visited = 3,
            |c| { if let Some(rep) = &mut c.settings_stability { rep.max_width_drift_px = 1.5; } },
        ]
    );
}

#[test]
fn m8_backplot_and_gcode_verifier_rejects_missing_stock_mode() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8BackplotGcodeCapture {
            backplot_stock_modes_rendered: 4,
            backplot_banner_rendered: true,
            gcode_preview_split_tabs_rendered: true,
            gcode_export_gate_triggered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_backplot_and_gcode,
        [backplot_stock_modes_rendered = 3]
    );
}

#[test]
fn m8_bridge_focus_jobs_verifier_rejects_partial_focus_or_failed_job() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8BridgeFocusJobsCapture {
            focus_targets_succeeded: 7,
            bridge_generate_ok: true,
            bridge_simulate_ok: true,
            bridge_export_gcode_ok: true,
            sim_finish_breakdown_rendered: true,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_bridge_focus_jobs,
        [focus_targets_succeeded = 6, bridge_simulate_ok = false]
    );
}

#[test]
fn m8_picking_orientation_verifier_rejects_missing_multi_part_align() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8PickingOrientationCapture {
            single_part_lay_flat_applied: true,
            single_part_align_edge_applied: true,
            multi_part_lay_flat_applied: true,
            multi_part_align_edge_applied: true,
            undo_count_after_picks: 4,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_picking_orientation,
        [multi_part_align_edge_applied = false]
    );
}

#[test]
fn m8_palette_status_diag_verifier_rejects_missing_commands_or_status_bar() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8PaletteStatusDiagCapture {
            palette_commands_executed: 45,
            ops_created_via_palette: 19,
            status_bar_rendered: true,
            diagnostics_filters_exercised: 3,
            workspace_modes_rendered: 4,
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_palette_status_diag,
        [status_bar_rendered = false]
    );
}

#[test]
fn m8_wizards_vector_verifier_rejects_missing_stability_or_options() {
    assert_rejects_mutations!(
        assertion_fields: GuiM8WizardsVectorCapture {
            soft_jaw_options_rendered: true,
            fixture_plate_options_rendered: true,
            vector_import_options_rendered: true,
            soft_jaw_stability: Some(valid_stability("test_modal")),
            fixture_plate_stability: Some(valid_stability("test_modal")),
            exotic_glyph_violations: Vec::new(),
        },
        verify_m8_wizards_vector,
        [vector_import_options_rendered = false]
    );
}
