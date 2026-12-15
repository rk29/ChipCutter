//! Rule 4 negative assertion unit tests for Phase 45 Milestone `p45-m7` (`chip-gui` Lever C atomic
//! Desktop UX scenarios + `L2` status bar stability + `M5` pocket/waterline inspector parity).
//!
//! Each test proves that the corresponding pure `Then` verifier accepts genuine passing evidence
//! and returns `Err(StepError::Assertion(_))` when fed missing, inverted, drifted, or defective
//! observations.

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
use egui::{Pos2, Rect};

use crate::{
    builders::gui_harness::ModalStabilityReport,
    registry::StepError,
    steps::gui::{
        PocketLinkingInspectCapture, WaterlinePassesInspectCapture,
        desktop_ux_p45::{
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
    },
};

fn assert_assertion_err(res: Result<(), StepError>, label: &str) {
    match res {
        Err(StepError::Assertion(_)) => {}
        other => panic!("{label}: expected Err(StepError::Assertion(_)), got {other:?}"),
    }
}

fn clean_stability(window_id: &str) -> ModalStabilityReport {
    ModalStabilityReport {
        window_id: window_id.to_string(),
        frame_count: STABILITY_FRAMES,
        settled_rect: Rect::from_min_size(Pos2::new(40.0, 40.0), egui::vec2(640.0, 480.0)),
        max_width_drift_px: 0.0,
        max_height_drift_px: 0.0,
        exotic_glyph_violations: Vec::new(),
        rendered_texts: vec!["ChipCutter".to_string()],
    }
}

// ── Scenario 1: Standard Camera Views & Projection Mode ──────────────────────────────────────────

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
    assert!(verify_camera_views_projection_capture(&valid).is_ok());

    let mut missing = valid.clone();
    missing.views.pop();
    assert_assertion_err(
        verify_camera_views_projection_capture(&missing),
        "missing standard view",
    );

    let mut misaligned = valid.clone();
    misaligned.views[2].forward_err = 0.05;
    assert_assertion_err(
        verify_camera_views_projection_capture(&misaligned),
        "misaligned forward vector",
    );

    let mut stuck = valid.clone();
    stuck.after_first_toggle_orthographic = stuck.started_orthographic;
    assert_assertion_err(
        verify_camera_views_projection_capture(&stuck),
        "first projection toggle no-op",
    );

    let mut bad_restore = valid.clone();
    bad_restore.after_second_toggle_orthographic = !bad_restore.started_orthographic;
    assert_assertion_err(
        verify_camera_views_projection_capture(&bad_restore),
        "second projection toggle failed to restore",
    );

    let mut non_finite = valid;
    non_finite.projection_params_finite = false;
    assert_assertion_err(
        verify_camera_views_projection_capture(&non_finite),
        "non-finite camera projection",
    );
}

// ── Scenario 2: Mouse Navigation Presets ─────────────────────────────────────────────────────────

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
    assert!(verify_mouse_presets_capture(&valid).is_ok());

    let mut missing = valid.clone();
    missing.presets.pop();
    assert_assertion_err(verify_mouse_presets_capture(&missing), "missing preset");

    let mut no_orbit = valid.clone();
    no_orbit.presets[0].orbit_forward_delta = 0.0;
    assert_assertion_err(verify_mouse_presets_capture(&no_orbit), "dead orbit drag");

    let mut no_pan = valid.clone();
    no_pan.presets[1].pan_target_shift_mm = 0.01;
    assert_assertion_err(verify_mouse_presets_capture(&no_pan), "dead pan drag");

    let mut no_zoom = valid.clone();
    no_zoom.presets[2].zoom_relative_delta = 0.0;
    assert_assertion_err(verify_mouse_presets_capture(&no_zoom), "dead scroll zoom");

    let mut no_trackball = valid;
    no_trackball.trackball_orbit_delta = 0.0;
    assert_assertion_err(
        verify_mouse_presets_capture(&no_trackball),
        "dead FreeTrackball orbit",
    );
}

// ── Scenario 3: Project Browser Keyboard Tree Navigation ─────────────────────────────────────────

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
    assert!(verify_browser_kbd_nav_capture(&valid).is_ok());

    let mut short_audit = valid.clone();
    short_audit.frames_audited = 3;
    assert_assertion_err(
        verify_browser_kbd_nav_capture(&short_audit),
        "insufficient stability frames",
    );

    let mut no_rename = valid.clone();
    no_rename.renamed_item_applied = false;
    assert_assertion_err(
        verify_browser_kbd_nav_capture(&no_rename),
        "F2 inline rename did not apply",
    );

    let mut no_delete = valid.clone();
    no_delete.deleted_item_count_after = no_delete.deleted_item_count_before;
    assert_assertion_err(
        verify_browser_kbd_nav_capture(&no_delete),
        "Delete key did not remove row",
    );

    let mut no_collapse = valid;
    no_collapse.collapse_hid_child_row = false;
    assert_assertion_err(
        verify_browser_kbd_nav_capture(&no_collapse),
        "ArrowLeft did not collapse children",
    );
}

// ── Scenario 4: Interactive Lay Flat & Align Edge ────────────────────────────────────────────────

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
    assert!(verify_face_edge_orient_capture(&valid).is_ok());

    let mut bad_lay_flat = valid.clone();
    bad_lay_flat.lay_flat_face_aligned_dot = 0.5;
    assert_assertion_err(
        verify_face_edge_orient_capture(&bad_lay_flat),
        "Lay Flat face dot < 0.999",
    );

    let mut bad_edge = valid.clone();
    bad_edge.align_edge_axis_dot = 0.7;
    assert_assertion_err(
        verify_face_edge_orient_capture(&bad_edge),
        "Align Edge axis dot < 0.999",
    );

    let mut broke_z = valid.clone();
    broke_z.align_edge_preserved_z_dot = 0.8;
    assert_assertion_err(
        verify_face_edge_orient_capture(&broke_z),
        "Align Edge tilted prior Z",
    );

    let mut bad_stock = valid;
    bad_stock.stock_align_edge_rotated = false;
    assert_assertion_err(
        verify_face_edge_orient_capture(&bad_stock),
        "Stock Align Edge did not rotate stock",
    );
}

// ── Scenario 5: Interactive Toe-Clamp & Cylindrical Keep-Out Placement ───────────────────────────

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
    assert!(verify_fixture_interactive_place_capture(&valid).is_ok());

    let mut missing_clamp = valid.clone();
    missing_clamp.clamp_placed_xy = None;
    assert_assertion_err(
        verify_fixture_interactive_place_capture(&missing_clamp),
        "missing placed toe clamp",
    );

    let mut drifted_clamp = valid.clone();
    drifted_clamp.clamp_placed_xy = Some([35.0, -4.0]);
    assert_assertion_err(
        verify_fixture_interactive_place_capture(&drifted_clamp),
        "toe clamp diverged > 1mm",
    );

    let mut missing_pin = valid.clone();
    missing_pin.pin_placed_xy = None;
    assert_assertion_err(
        verify_fixture_interactive_place_capture(&missing_pin),
        "missing placed cylinder keep-out",
    );

    let mut drifted_pin = valid;
    drifted_pin.pin_placed_xy = Some([-10.0, 6.0]);
    assert_assertion_err(
        verify_fixture_interactive_place_capture(&drifted_pin),
        "cylinder keep-out diverged > 1mm",
    );
}

// ── Scenario 6: Interactive 2D Sketch Primitive Drawing ──────────────────────────────────────────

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
    assert!(verify_interactive_sketch_draw_capture(&valid).is_ok());

    let mut too_few = valid.clone();
    too_few.final_entity_count = 4;
    assert_assertion_err(
        verify_interactive_sketch_draw_capture(&too_few),
        "fewer than 5 new entities",
    );

    let mut missing_slot = valid.clone();
    missing_slot.has_valid_slot = false;
    assert_assertion_err(
        verify_interactive_sketch_draw_capture(&missing_slot),
        "invalid/missing slot entity",
    );

    let mut missing_bc = valid.clone();
    missing_bc.has_valid_bolt_circle = false;
    assert_assertion_err(
        verify_interactive_sketch_draw_capture(&missing_bc),
        "invalid/missing bolt circle entity",
    );

    let mut short_audit = valid;
    short_audit.inspector_frames_audited = 2;
    assert_assertion_err(
        verify_interactive_sketch_draw_capture(&short_audit),
        "insufficient inspector frames",
    );
}

// ── Scenario 7: Preferences TOML Persistence & Workspace Layout Reset ────────────────────────────

#[test]
fn p45_m7_s07_prefs_and_layout_rejects_mismatched_theme_units_or_unreset_shares() {
    let valid = PrefsAndLayoutResetCapture {
        settings_stability: clean_stability("settings"),
        expected_theme: AppTheme::Light,
        reloaded_theme: AppTheme::Light,
        expected_units: DisplayUnit::Inch,
        reloaded_units: DisplayUnit::Inch,
        perturbed_shares_diverged: true,
        shares_after_reset: WorkspaceLayoutShares::default(),
    };
    assert!(verify_prefs_and_layout_reset_capture(&valid).is_ok());

    let mut wrong_theme = valid.clone();
    wrong_theme.reloaded_theme = AppTheme::Dark;
    assert_assertion_err(
        verify_prefs_and_layout_reset_capture(&wrong_theme),
        "reloaded theme mismatch",
    );

    let mut wrong_units = valid.clone();
    wrong_units.reloaded_units = DisplayUnit::Millimeter;
    assert_assertion_err(
        verify_prefs_and_layout_reset_capture(&wrong_units),
        "reloaded display units mismatch",
    );

    let mut unreset = valid.clone();
    unreset.shares_after_reset = WorkspaceLayoutShares {
        browser_share: 0.40,
        viewport_share: 0.30,
        inspector_share: 0.30,
        top_row_share: 0.55,
    };
    assert_assertion_err(
        verify_prefs_and_layout_reset_capture(&unreset),
        "layout shares not reset to defaults",
    );

    let mut drifted = valid;
    drifted.settings_stability.max_width_drift_px = 4.5;
    assert_assertion_err(
        verify_prefs_and_layout_reset_capture(&drifted),
        "Settings modal layout drift > 1px",
    );
}

// ── Scenario 8: Command Palette Search/Execute & Post-Processor Profile Tabs ─────────────────────

#[test]
fn p45_m7_s08_command_palette_and_post_tabs_rejects_unexecuted_cmd_or_missing_tab() {
    let valid = CommandPaletteAndPostTabsCapture {
        palette_stability: clean_stability("command_palette"),
        fuzzy_matched_top_command: true,
        ops_before_command: 0,
        ops_after_command: 1,
        post_modal_stability: clean_stability("post_profile"),
        visited_tabs: vec![
            PostProfileTab::GeneralFormat,
            PostProfileTab::ArcsCyclesComp,
            PostProfileTab::TemplatesBlocks,
            PostProfileTab::Rotary,
        ],
        all_tabs_rendered_text: true,
    };
    assert!(verify_command_palette_and_post_tabs_capture(&valid).is_ok());

    let mut no_op = valid.clone();
    no_op.ops_after_command = no_op.ops_before_command;
    assert_assertion_err(
        verify_command_palette_and_post_tabs_capture(&no_op),
        "Command Palette did not add operation",
    );

    let mut missing_tab = valid.clone();
    missing_tab.visited_tabs.pop();
    assert_assertion_err(
        verify_command_palette_and_post_tabs_capture(&missing_tab),
        "Post Profile missing Rotary tab",
    );

    let mut tofu = valid;
    tofu.post_modal_stability
        .exotic_glyph_violations
        .push("exotic glyph '✓'".to_string());
    assert_assertion_err(
        verify_command_palette_and_post_tabs_capture(&tofu),
        "Post Profile rendered exotic glyph",
    );
}

// ── Scenario 9: About ChipCutter Dialog ──────────────────────────────────────────────────────────

#[test]
fn p45_m7_s09_about_dialog_rejects_missing_version_platform_or_license() {
    let valid = AboutDialogCapture {
        stability: clean_stability("about"),
        rendered_texts: vec![
            "ChipCutter v0.44.0".to_string(),
            "linux/x86_64".to_string(),
            "MIT / Apache-2.0".to_string(),
        ],
        copy_summary: "ChipCutter v0.44.0 (linux/x86_64) — MIT / Apache-2.0".to_string(),
        expected_version: "0.44.0".to_string(),
        expected_platform: "linux/x86_64".to_string(),
        expected_license: "MIT / Apache-2.0".to_string(),
    };
    assert!(verify_about_dialog_capture(&valid).is_ok());

    let mut missing_ver = valid.clone();
    missing_ver.rendered_texts.remove(0);
    assert_assertion_err(
        verify_about_dialog_capture(&missing_ver),
        "About dialog missing version",
    );

    let mut missing_license = valid.clone();
    missing_license.copy_summary = "ChipCutter v0.44.0 (linux/x86_64)".to_string();
    assert_assertion_err(
        verify_about_dialog_capture(&missing_license),
        "About copy summary missing license",
    );

    let mut drifted = valid;
    drifted.stability.max_height_drift_px = 3.0;
    assert_assertion_err(
        verify_about_dialog_capture(&drifted),
        "About dialog height drifted > 1px",
    );
}

// ── Scenario 10: Multi-Setup Stock Simulation Timeline & Metrology Cards ─────────────────────────

#[test]
fn p45_m7_s10_multi_setup_sim_rejects_single_setup_missing_card_or_inconsistent_metrology() {
    let valid = MultiSetupSimCardsCapture {
        setup_names: vec!["Setup 1 (Top)".to_string(), "Setup 2 (Bottom)".to_string()],
        rendered_texts: vec![
            "Multi-Setup Verification Summary".to_string(),
            "Setup 1 (Top)".to_string(),
            "Setup 2 (Bottom)".to_string(),
        ],
        timeline_frames_audited: STABILITY_FRAMES,
        summary_setup_count: 2,
        metrology_removed_volumes_positive: true,
        metrology_cycle_time_consistent: true,
    };
    assert!(verify_multi_setup_sim_cards_capture(&valid).is_ok());

    let mut single = valid.clone();
    single.summary_setup_count = 1;
    assert_assertion_err(
        verify_multi_setup_sim_cards_capture(&single),
        "fewer than 2 setups in summary",
    );

    let mut missing_setup_label = valid.clone();
    missing_setup_label.rendered_texts.pop();
    assert_assertion_err(
        verify_multi_setup_sim_cards_capture(&missing_setup_label),
        "missing Setup 2 label in rendered card",
    );

    let mut bad_metrology = valid;
    bad_metrology.metrology_cycle_time_consistent = false;
    assert_assertion_err(
        verify_multi_setup_sim_cards_capture(&bad_metrology),
        "inconsistent multi-setup cycle time",
    );
}

// ── Scenario 11: Standalone Backplot Diagnostics & G-Code Line Jump ──────────────────────────────

#[test]
fn p45_m7_s11_backplot_diagnostic_jump_rejects_unmatched_line_or_missing_highlight() {
    let valid = BackplotDiagnosticJumpCapture {
        diagnostics_frames_audited: STABILITY_FRAMES,
        gcode_frames_audited: STABILITY_FRAMES,
        expected_diagnostic_lines: vec![5, 12],
        jumped_active_line: Some(5),
        gcode_preview_rendered_line: true,
    };
    assert!(verify_backplot_diagnostic_jump_capture(&valid).is_ok());

    let mut no_jump = valid.clone();
    no_jump.jumped_active_line = None;
    assert_assertion_err(
        verify_backplot_diagnostic_jump_capture(&no_jump),
        "active line not set on jump",
    );

    let mut wrong_line = valid.clone();
    wrong_line.jumped_active_line = Some(99);
    assert_assertion_err(
        verify_backplot_diagnostic_jump_capture(&wrong_line),
        "active line not in reported diagnostics",
    );

    let mut not_rendered = valid;
    not_rendered.gcode_preview_rendered_line = false;
    assert_assertion_err(
        verify_backplot_diagnostic_jump_capture(&not_rendered),
        "G-code preview did not render target line",
    );
}

// ── L2 & M5 Cleanup Verifiers ────────────────────────────────────────────────────────────────────

#[test]
fn p45_m7_l2_status_bar_stable_height_rejects_drift_nan_and_short_history() {
    let valid = vec![STATUS_BAR_HEIGHT; 6];
    assert!(verify_status_bar_stable_height(&valid).is_ok());

    assert_assertion_err(
        verify_status_bar_stable_height(&[STATUS_BAR_HEIGHT, STATUS_BAR_HEIGHT]),
        "fewer than 3 frames",
    );
    assert_assertion_err(
        verify_status_bar_stable_height(&[
            STATUS_BAR_HEIGHT,
            STATUS_BAR_HEIGHT + 5.0,
            STATUS_BAR_HEIGHT + 5.0,
        ]),
        "baseline diverged from STATUS_BAR_HEIGHT",
    );
    assert_assertion_err(
        verify_status_bar_stable_height(&[
            STATUS_BAR_HEIGHT,
            STATUS_BAR_HEIGHT,
            STATUS_BAR_HEIGHT + 2.5,
        ]),
        "status bar drifted > 1.0 px",
    );
    assert_assertion_err(
        verify_status_bar_stable_height(&[STATUS_BAR_HEIGHT, STATUS_BAR_HEIGHT, f32::NAN]),
        "non-finite status bar height",
    );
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
            "Maximum Stepdown".to_string(),
            "Min Stepdown".to_string(),
            "Max Cusp Height".to_string(),
        ],
        fixed_texts: vec![
            "Maximum Stepdown".to_string(),
            "Even Stepdowns".to_string(),
            "Equalize Z Levels".to_string(),
        ],
    };
    assert!(verify_waterline_passes_inspector_parity(&wl_valid).is_ok());

    let mut wl_hidden = wl_valid.clone();
    wl_hidden.adaptive_vis.show_multiple_depths = true;
    assert_assertion_err(
        verify_waterline_passes_inspector_parity(&wl_hidden),
        "Waterline3D hid stepdown behind Multiple Depths",
    );

    let mut wl_tofu = wl_valid;
    wl_tofu.fixed_texts.push("\u{FFFD}".to_string());
    assert_assertion_err(
        verify_waterline_passes_inspector_parity(&wl_tofu),
        "Waterline3D rendered tofu glyph",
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
            "Retract & Stay-Down Policy".to_string(),
            "Ramp & Cavity Entry".to_string(),
            "Finish Wall Lead-In / Lead-Out & Seam".to_string(),
            "Tangent Lead-In".to_string(),
            "Lead-Out".to_string(),
            "Seam Overlap".to_string(),
        ],
        finish_off_texts: vec![
            "Retract & Stay-Down Policy".to_string(),
            "Ramp & Cavity Entry".to_string(),
        ],
    };
    assert!(verify_pocket_linking_inspector_parity(&pkt_valid).is_ok());

    let mut pkt_leaked = pkt_valid.clone();
    pkt_leaked.finish_off_texts.push("Seam Overlap".to_string());
    assert_assertion_err(
        verify_pocket_linking_inspector_parity(&pkt_leaked),
        "Pocket2D leaked Seam Overlap when finish_wall_pass=false",
    );

    let mut pkt_missing = pkt_valid;
    pkt_missing.finish_on_vis.show_lead_card = false;
    assert_assertion_err(
        verify_pocket_linking_inspector_parity(&pkt_missing),
        "Pocket2D hid lead card when finish_wall_pass=true",
    );
}
