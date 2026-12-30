//! Negative assertion unit tests for Phase 45 Milestone `p45-m7` (`chip-gui` Lever C atomic
//! Desktop UX scenarios + `L2` status bar stability + `M5` pocket/waterline inspector parity).

use chip_gui::{
    WorkspaceLayoutShares,
    app::status_bar::STATUS_BAR_HEIGHT,
    camera::{MousePreset, StandardView},
    panels::{
        operation_inspector::{
            linking_tab::LinkingTabVisibility, passes_tab::DepthStockCardVisibility,
        },
        post_profile_inspector::PostProfileTab,
    },
    theme::AppTheme,
};
use chip_math::DisplayUnit;

use super::{assert_assertion_err, valid_stability};
use crate::steps::gui::{
    PocketLinkingInspectCapture, WaterlinePassesInspectCapture,
    desktop_ux::{
        AboutDialogCapture, BackplotDiagnosticJumpCapture, BrowserKeyboardNavCapture,
        CameraViewObservation, CameraViewsProjectionCapture, CommandPaletteAndPostTabsCapture,
        FaceEdgeOrientCapture, FixtureInteractivePlaceCapture, InteractiveSketchDrawCapture,
        MousePresetObservation, MousePresetsCapture, MultiSetupSimCardsCapture,
        PrefsAndLayoutResetCapture, STABILITY_FRAMES,
        navigation::{
            verify_browser_kbd_nav_capture, verify_camera_views_projection_capture,
            verify_face_edge_orient_capture, verify_fixture_interactive_place_capture,
            verify_interactive_sketch_draw_capture, verify_mouse_presets_capture,
        },
        panels::{
            verify_about_dialog_capture, verify_backplot_diagnostic_jump_capture,
            verify_command_palette_and_post_tabs_capture, verify_multi_setup_sim_cards_capture,
            verify_prefs_and_layout_reset_capture,
        },
    },
    verify_pocket_linking_inspector_parity, verify_status_bar_stable_height,
    verify_waterline_passes_inspector_parity,
};

#[test]
fn p45_m7_s01_camera_views_rejects_missing_misaligned_and_stuck_projection() {
    let valid = CameraViewsProjectionCapture {
        views: [
            StandardView::Top,
            StandardView::Bottom,
            StandardView::Front,
            StandardView::Back,
            StandardView::Left,
            StandardView::Right,
            StandardView::Isometric,
        ]
        .into_iter()
        .map(|view| CameraViewObservation {
            view,
            forward_err: 0.0,
            right_err: 0.0,
            up_err: 0.0,
        })
        .collect(),
        started_orthographic: true,
        after_first_toggle_orthographic: false,
        after_second_toggle_orthographic: true,
        projection_params_finite: true,
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_camera_views_projection_capture,
        [
            "missing standard view" => |v| { v.views.pop(); },
            "misaligned forward vector" => |v| v.views[2].forward_err = 0.05,
            "first projection toggle no-op" => |v| v.after_first_toggle_orthographic = v.started_orthographic,
            "second projection toggle failed to restore" => |v| v.after_second_toggle_orthographic = !v.started_orthographic,
            "non-finite camera projection" => |v| v.projection_params_finite = false,
        ]
    );
}

#[test]
fn p45_m7_s02_mouse_presets_rejects_dead_orbit_pan_zoom_or_missing_preset() {
    let valid = MousePresetsCapture {
        presets: MousePreset::ALL
            .into_iter()
            .map(|preset| MousePresetObservation {
                preset,
                orbit_forward_delta: 0.35,
                pan_target_shift_mm: 14.0,
                zoom_relative_delta: 0.12,
            })
            .collect(),
        trackball_orbit_delta: 0.25,
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_mouse_presets_capture,
        [
            "missing preset" => |v| { v.presets.pop(); },
            "dead orbit drag" => |v| v.presets[0].orbit_forward_delta = 0.0,
            "dead pan drag" => |v| v.presets[1].pan_target_shift_mm = 0.01,
            "dead scroll zoom" => |v| v.presets[2].zoom_relative_delta = 0.0,
            "dead FreeTrackball orbit" => |v| v.trackball_orbit_delta = 0.0,
        ]
    );
}

#[test]
fn p45_m7_s03_browser_kbd_nav_rejects_broken_rename_collapse_delete_or_short_audit() {
    let valid = BrowserKeyboardNavCapture {
        frames_audited: STABILITY_FRAMES,
        focus_moved_down_and_up: true,
        collapse_hid_child_row: true,
        expand_revealed_child_row: true,
        renamed_item_applied: true,
        deleted_item_count_before: 2,
        deleted_item_count_after: 1,
        nav_resolver_transitions_valid: true,
    };
    assert_rejects_mutations!(
        assertion_fields: valid,
        verify_browser_kbd_nav_capture,
        [
            frames_audited = 3,
            renamed_item_applied = false,
            deleted_item_count_after = 2,
            collapse_hid_child_row = false,
        ]
    );
}

#[test]
fn p45_m7_s04_face_edge_orient_rejects_misaligned_face_edge_or_stock() {
    let valid = FaceEdgeOrientCapture {
        lay_flat_mode_entered: true,
        lay_flat_face_aligned_dot: 1.0,
        align_edge_mode_entered: true,
        align_edge_axis_dot: 1.0,
        align_edge_preserved_z_dot: 1.0,
        stock_align_edge_mode_entered: true,
        stock_align_edge_rotated: true,
    };
    assert_rejects_mutations!(
        assertion_fields: valid,
        verify_face_edge_orient_capture,
        [
            lay_flat_face_aligned_dot = 0.5,
            align_edge_axis_dot = 0.7,
            align_edge_preserved_z_dot = 0.8,
            stock_align_edge_rotated = false,
        ]
    );
}

#[test]
fn p45_m7_s05_fixture_place_rejects_missing_or_off_target_placement() {
    let valid = FixtureInteractivePlaceCapture {
        clamp_mode_entered: true,
        clamp_expected_xy: [28.0, -4.0],
        clamp_placed_xy: Some([28.1, -3.9]),
        pin_mode_entered: true,
        pin_expected_xy: [-26.0, 6.0],
        pin_placed_xy: Some([-26.0, 6.0]),
    };
    assert_rejects_mutations!(
        assertion_fields: valid,
        verify_fixture_interactive_place_capture,
        [
            clamp_placed_xy = None,
            clamp_placed_xy = Some([35.0, -4.0]),
            pin_placed_xy = None,
            pin_placed_xy = Some([-10.0, 6.0]),
        ]
    );
}

#[test]
fn p45_m7_s06_sketch_draw_rejects_missing_primitive_or_short_audit() {
    let valid = InteractiveSketchDrawCapture {
        initial_entity_count: 1,
        final_entity_count: 6,
        has_valid_rectangle: true,
        has_valid_circle: true,
        has_valid_slot: true,
        has_valid_polygon: true,
        has_valid_bolt_circle: true,
        inspector_frames_audited: STABILITY_FRAMES,
    };
    assert_rejects_mutations!(
        assertion_fields: valid,
        verify_interactive_sketch_draw_capture,
        [
            final_entity_count = 4,
            has_valid_slot = false,
            has_valid_bolt_circle = false,
            inspector_frames_audited = 2,
        ]
    );
}

#[test]
fn p45_m7_s07_prefs_and_layout_rejects_mismatched_theme_units_or_unreset_shares() {
    let valid = PrefsAndLayoutResetCapture {
        settings_stability: valid_stability("settings"),
        expected_theme: AppTheme::Light,
        reloaded_theme: AppTheme::Light,
        expected_units: DisplayUnit::Inch,
        reloaded_units: DisplayUnit::Inch,
        perturbed_shares_diverged: true,
        shares_after_reset: WorkspaceLayoutShares::default(),
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_prefs_and_layout_reset_capture,
        [
            "reloaded theme mismatch" => |v| v.reloaded_theme = AppTheme::Dark,
            "reloaded display units mismatch" => |v| v.reloaded_units = DisplayUnit::Millimeter,
            "layout shares not reset" => |v| v.shares_after_reset = WorkspaceLayoutShares {
                browser_share: 0.40,
                viewport_share: 0.30,
                inspector_share: 0.30,
                top_row_share: 0.55,
            },
            "Settings modal drift > 1px" => |v| v.settings_stability.max_width_drift_px = 4.5,
        ]
    );
}

#[test]
fn p45_m7_s08_command_palette_and_post_tabs_rejects_unexecuted_cmd_or_missing_tab() {
    let valid = CommandPaletteAndPostTabsCapture {
        palette_stability: valid_stability("command_palette"),
        fuzzy_matched_top_command: true,
        ops_before_command: 0,
        ops_after_command: 1,
        post_modal_stability: valid_stability("post_profile"),
        visited_tabs: vec![
            PostProfileTab::GeneralFormat,
            PostProfileTab::ArcsCyclesComp,
            PostProfileTab::TemplatesBlocks,
            PostProfileTab::Rotary,
        ],
        all_tabs_rendered_text: true,
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_command_palette_and_post_tabs_capture,
        [
            "Command Palette did not add operation" => |v| v.ops_after_command = v.ops_before_command,
            "Post Profile missing Rotary tab" => |v| { v.visited_tabs.pop(); },
            "Post Profile rendered exotic glyph" => |v| v.post_modal_stability.exotic_glyph_violations.push("exotic glyph '✓'".into()),
        ]
    );
}

#[test]
fn p45_m7_s09_about_dialog_rejects_missing_version_platform_or_license() {
    let valid = AboutDialogCapture {
        stability: valid_stability("about"),
        rendered_texts: vec![
            "ChipCutter v0.44.0".into(),
            "linux/x86_64".into(),
            "MIT / Apache-2.0".into(),
        ],
        copy_summary: "ChipCutter v0.44.0 (linux/x86_64) — MIT / Apache-2.0".into(),
        expected_version: "0.44.0".into(),
        expected_platform: "linux/x86_64".into(),
        expected_license: "MIT / Apache-2.0".into(),
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_about_dialog_capture,
        [
            "About dialog missing version" => |v| { v.rendered_texts.remove(0); },
            "About copy summary missing license" => |v| v.copy_summary = "ChipCutter v0.44.0 (linux/x86_64)".into(),
            "About dialog height drifted > 1px" => |v| v.stability.max_height_drift_px = 3.0,
        ]
    );
}

#[test]
fn p45_m7_s10_multi_setup_sim_rejects_single_setup_missing_card_or_inconsistent_metrology() {
    let valid = MultiSetupSimCardsCapture {
        setup_names: vec!["Setup 1 (Top)".into(), "Setup 2 (Bottom)".into()],
        rendered_texts: vec![
            "Multi-Setup Verification Summary".into(),
            "Setup 1 (Top)".into(),
            "Setup 2 (Bottom)".into(),
        ],
        timeline_frames_audited: STABILITY_FRAMES,
        summary_setup_count: 2,
        metrology_removed_volumes_positive: true,
        metrology_cycle_time_consistent: true,
    };
    assert_rejects_mutations!(
        assertion: valid,
        verify_multi_setup_sim_cards_capture,
        [
            "fewer than 2 setups" => |v| v.summary_setup_count = 1,
            "missing Setup 2 label" => |v| { v.rendered_texts.pop(); },
            "inconsistent multi-setup cycle time" => |v| v.metrology_cycle_time_consistent = false,
        ]
    );
}

#[test]
fn p45_m7_s11_backplot_diagnostic_jump_rejects_unmatched_line_or_missing_highlight() {
    let valid = BackplotDiagnosticJumpCapture {
        diagnostics_frames_audited: STABILITY_FRAMES,
        gcode_frames_audited: STABILITY_FRAMES,
        expected_diagnostic_lines: vec![5, 12],
        jumped_active_line: Some(5),
        gcode_preview_rendered_line: true,
    };
    assert_rejects_mutations!(
        assertion_fields: valid,
        verify_backplot_diagnostic_jump_capture,
        [
            jumped_active_line = None,
            jumped_active_line = Some(99),
            gcode_preview_rendered_line = false,
        ]
    );
}

#[test]
fn p45_m7_l2_status_bar_stable_height_rejects_drift_nan_and_short_history() {
    assert!(verify_status_bar_stable_height(&[STATUS_BAR_HEIGHT; 6]).is_ok());
    for (heights, label) in [
        (
            &[STATUS_BAR_HEIGHT, STATUS_BAR_HEIGHT][..],
            "fewer than 3 frames",
        ),
        (
            &[
                STATUS_BAR_HEIGHT,
                STATUS_BAR_HEIGHT + 5.0,
                STATUS_BAR_HEIGHT + 5.0,
            ][..],
            "baseline diverged from STATUS_BAR_HEIGHT",
        ),
        (
            &[
                STATUS_BAR_HEIGHT,
                STATUS_BAR_HEIGHT,
                STATUS_BAR_HEIGHT + 2.5,
            ][..],
            "status bar drifted > 1.0 px",
        ),
        (
            &[STATUS_BAR_HEIGHT, STATUS_BAR_HEIGHT, f32::NAN][..],
            "non-finite status bar height",
        ),
    ] {
        assert_assertion_err(verify_status_bar_stable_height(heights), label);
    }
}

#[test]
fn p45_m7_m5_waterline_and_pocket_inspector_parity_rejects_regressions() {
    let wl_valid = WaterlinePassesInspectCapture {
        adaptive_vis: DepthStockCardVisibility {
            show_card: true,
            show_multiple_depths: false,
            show_radial_stock: true,
            show_axial_stock: true,
        },
        fixed_vis: DepthStockCardVisibility {
            show_card: true,
            show_multiple_depths: false,
            show_radial_stock: true,
            show_axial_stock: true,
        },
        adaptive_texts: vec![
            "Maximum Stepdown".into(),
            "Min Stepdown".into(),
            "Max Cusp Height".into(),
        ],
        fixed_texts: vec![
            "Maximum Stepdown".into(),
            "Even Stepdowns".into(),
            "Equalize Z Levels".into(),
        ],
    };
    assert_rejects_mutations!(
        assertion: wl_valid,
        verify_waterline_passes_inspector_parity,
        [
            "hid stepdown behind Multiple Depths" => |v| v.adaptive_vis.show_multiple_depths = true,
            "rendered tofu glyph" => |v| v.fixed_texts.push("\u{FFFD}".into()),
        ]
    );

    let pkt_valid = PocketLinkingInspectCapture {
        finish_on_vis: LinkingTabVisibility {
            show_retract_card: true,
            show_entry_card: true,
            show_lead_card: true,
            lead_card_title: "Finish Wall Lead-In / Lead-Out & Seam",
        },
        finish_off_vis: LinkingTabVisibility {
            show_retract_card: true,
            show_entry_card: true,
            show_lead_card: false,
            lead_card_title: "",
        },
        finish_on_texts: vec![
            "Retract & Stay-Down Policy".into(),
            "Ramp & Cavity Entry".into(),
            "Finish Wall Lead-In / Lead-Out & Seam".into(),
            "Tangent Lead-In".into(),
            "Lead-Out".into(),
            "Seam Overlap".into(),
        ],
        finish_off_texts: vec![
            "Retract & Stay-Down Policy".into(),
            "Ramp & Cavity Entry".into(),
        ],
    };
    assert_rejects_mutations!(
        assertion: pkt_valid,
        verify_pocket_linking_inspector_parity,
        [
            "leaked Seam Overlap when finish_wall_pass=false" => |v| v.finish_off_texts.push("Seam Overlap".into()),
            "hid lead card when finish_wall_pass=true" => |v| v.finish_on_vis.show_lead_card = false,
        ]
    );
}
