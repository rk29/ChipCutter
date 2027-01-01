//! Deterministic negative-assertion unit tests for all `Then` verifiers in
//! `crates/chip-bdd/src/steps/gui/dedicated_backplot_tabs.rs` (`p64-m3`).

use std::path::PathBuf;

use chip_gcode::UnitsFallback;
use chip_gui::{
    app::{TabKind, tabs::TabId},
    panels::backplot_inspector::BACKPLOT_STALE_CONFIG_BANNER,
};
use chip_project::BackplotStockSource;
use chip_sim::SimComputeBackendChoice;

use crate::{
    negative_tests::assert_step_param_hygiene,
    steps::{
        gui::dedicated_backplot_tabs::{
            DedicatedBackplotTabsCapture, verify_active_backplot_tab_badge,
            verify_auto_reverified_updated_stock, verify_backplot_closed_without_prompt,
            verify_backplot_layout_drift_within_1px, verify_backplot_menu_and_toolbar_chrome,
            verify_backplot_shortcut_state, verify_backplot_status_bar_telemetry,
            verify_backplot_tab_count_is_one, verify_backplot_zero_missing_glyphs,
            verify_bottom_pane_diagnostics, verify_cam_and_backplot_tabs_coexist,
            verify_exported_json_diag_count_matches, verify_exported_json_exists,
            verify_focused_existing_backplot_tab, verify_inspector_backend_selection,
            verify_inspector_unit_suffixes, verify_left_pane_listing_and_scrubber,
            verify_listing_highlights_diagnostic_line, verify_open_recent_includes_gcode,
            verify_playback_cursor_advanced_to_issue, verify_reloaded_listing_lines,
            verify_reloaded_program_reverified, verify_report_parser_option,
            verify_report_stock_mode, verify_right_pane_collapsible_inspector,
            verify_stale_reverify_indicator_cleared, verify_stale_reverify_indicator_shown,
        },
        params::{
            BackplotComputeBackendParam, BackplotDisplayUnitParam, BackplotParserOptionParam,
            BackplotShortcutActionParam, BackplotStockModeParam, WorkspaceDocTabKind,
        },
    },
};

fn baseline_capture() -> DedicatedBackplotTabsCapture {
    let nc_path = PathBuf::from("/tmp/part_program.nc");
    DedicatedBackplotTabsCapture {
        frame_time: 2.0,
        sample_gcode_path: Some(nc_path.clone()),
        cam_tab_id: Some(TabId(1)),
        backplot_tab_id: Some(TabId(2)),
        active_tab_id: Some(TabId(2)),
        active_kind: Some(TabKind::GCodeBackplot),
        has_cam_tab: true,
        has_backplot_tab: true,
        backplot_tab_count: 1,
        tab_bar_texts: vec!["[NC]".to_string(), "part_program.nc".to_string()],
        top_bar_texts: vec![
            "File".to_string(),
            "View".to_string(),
            "Help".to_string(),
            "Re-Verify".to_string(),
            "Reload from Disk".to_string(),
        ],
        status_setup_name: "Backplot: part_program.nc (12 lines)".to_string(),
        status_wcs_label: "[NC] PASS".to_string(),
        status_sim_summary: "Tri-Dexel (CPU)".to_string(),
        closed_immediately: true,
        unsaved_prompt_opened: false,
        left_pane_texts: vec![
            "Next Issue".to_string(),
            "Play".to_string(),
            "Prev Move".to_string(),
            "Next Move".to_string(),
        ],
        bottom_pane_texts: vec!["Backplot Parse & Crash Verification Diagnostics".to_string()],
        right_pane_texts: vec![
            "Tool Table".to_string(),
            "Raw Stock".to_string(),
            "Parser & Units".to_string(),
            "Machine & Verification".to_string(),
        ],
        expected_diag_line: Some(8),
        highlighted_line_after_step: Some(8),
        playback_time_before_step: 0.0,
        playback_time_after_step: 1.4,
        cutter_tip_moved: true,
        config_dirty_flag: true,
        stale_banner_visible: true,
        generation_before_edit: 1,
        generation_after_edit: 2,
        resolved_stock_x_mm: 125.0,
        report_stock_source: Some(BackplotStockSource::ExplicitSpec),
        report_stock_is_box: true,
        report_stock_min_wcs: [-50.0, -30.0, -20.0],
        report_stock_max_wcs: [50.0, 30.0, 0.0],
        configured_backend: Some(SimComputeBackendChoice::Cpu),
        inspector_texts: vec![
            "Auto".to_string(),
            "CPU".to_string(),
            "GPU".to_string(),
            "Dia (mm):".to_string(),
            "6 mm".to_string(),
            "100 mm".to_string(),
            "60 mm".to_string(),
            "20 mm".to_string(),
            BACKPLOT_STALE_CONFIG_BANNER.to_string(),
        ],
        report_initial_units: Some(UnitsFallback::Inches),
        report_arc_error_count: 0,
        report_block_delete_skipped: true,
        report_segment_count_before: 7,
        report_segment_count_after: 6,
        reloaded_raw_lines: vec!["(RELOADED_DISK_MARKER_LINE)".to_string()],
        generation_before_reload: 1,
        generation_after_reload: 2,
        playing_before_space: false,
        playing_after_space: true,
        search_before_escape: "G1".to_string(),
        search_after_escape: String::new(),
        exported_json_path: Some(PathBuf::from("/tmp/out.verify.json")),
        exported_json_exists: true,
        exported_json_diag_count: 1,
        active_backplot_diag_count: 1,
        recent_files: vec![nc_path],
        tab_bar_drift_px: 0.0,
        workspace_drift_px: 0.25,
        missing_glyph_count: 0,
    }
}

#[test]
fn dedicated_backplot_step_params_satisfy_hygiene() {
    assert_step_param_hygiene::<WorkspaceDocTabKind>();
    assert_step_param_hygiene::<BackplotStockModeParam>();
    assert_step_param_hygiene::<BackplotComputeBackendParam>();
    assert_step_param_hygiene::<BackplotParserOptionParam>();
    assert_step_param_hygiene::<BackplotDisplayUnitParam>();
    assert_step_param_hygiene::<BackplotShortcutActionParam>();
}

#[test]
fn dedicated_backplot_tab_lifecycle_and_chrome_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(fields: base, verify_cam_and_backplot_tabs_coexist, [
        has_cam_tab = false,
        has_backplot_tab = false,
    ]);
    assert_rejects_mutations!(
        base,
        verify_active_backplot_tab_badge,
        [
            |c| c.active_kind = Some(TabKind::CamProject),
            |c| c.tab_bar_texts.clear(),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_focused_existing_backplot_tab,
        [
            |c| c.active_kind = Some(TabKind::CamProject),
            |c| c.active_tab_id = Some(TabId(99)),
            |c| c.backplot_tab_id = None,
        ]
    );
    assert_rejects_mutations!(fields: base, verify_backplot_tab_count_is_one, [
        backplot_tab_count = 0,
        backplot_tab_count = 2,
    ]);
    assert_rejects_mutations!(
        base,
        verify_backplot_menu_and_toolbar_chrome,
        [
            |c| c.top_bar_texts.retain(|t| t != "Re-Verify"),
            |c| c.top_bar_texts.push("Setup".to_string()),
            |c| c.top_bar_texts.push("Generate".to_string()),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_backplot_status_bar_telemetry,
        [
            |c| c.status_setup_name = "Setup 1".to_string(),
            |c| c.status_wcs_label = "G54".to_string(),
        ]
    );
    assert_rejects_mutations!(fields: base, verify_backplot_closed_without_prompt, [
        closed_immediately = false,
        unsaved_prompt_opened = true,
    ]);
}

#[test]
fn dedicated_backplot_workspace_panes_and_inspector_verifiers_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        verify_left_pane_listing_and_scrubber,
        [
            |c| c.left_pane_texts.retain(|t| t != "Next Issue"),
            |c| c.left_pane_texts.retain(|t| t != "Play"),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_bottom_pane_diagnostics,
        [|c| c.bottom_pane_texts.clear(),]
    );
    assert_rejects_mutations!(
        base,
        verify_right_pane_collapsible_inspector,
        [
            |c| c.right_pane_texts.retain(|t| t != "Parser & Units"),
            |c| c.right_pane_texts.retain(|t| t != "Raw Stock"),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_listing_highlights_diagnostic_line,
        [
            |c| c.highlighted_line_after_step = Some(1),
            |c| c.expected_diag_line = None,
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_playback_cursor_advanced_to_issue,
        [
            |c| c.playback_time_after_step = 0.0,
            |c| c.cutter_tip_moved = false,
        ]
    );
    assert_rejects_mutations!(fields: base, verify_stale_reverify_indicator_shown, [
        config_dirty_flag = false,
        stale_banner_visible = false,
    ]);
    assert_rejects_mutations!(fields: base, verify_auto_reverified_updated_stock, [
        generation_after_edit = 1,
        resolved_stock_x_mm = 80.0,
    ]);
    let mut cleared = base.clone();
    cleared.config_dirty_flag = false;
    cleared.stale_banner_visible = false;
    assert_rejects_mutations!(fields: cleared, verify_stale_reverify_indicator_cleared, [
        config_dirty_flag = true,
        stale_banner_visible = true,
    ]);
}

#[test]
fn dedicated_backplot_stock_parser_units_reload_shortcuts_export_and_stability_reject_mutations() {
    let base = baseline_capture();

    assert_rejects_mutations!(
        base,
        |c| verify_report_stock_mode(c, BackplotStockModeParam::Centered),
        [
            |c| c.report_stock_source = Some(BackplotStockSource::AutoFitFromToolpath),
            |c| c.report_stock_is_box = false,
            |c| c.report_stock_min_wcs = [10.0, 0.0, -20.0],
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_inspector_backend_selection(c, BackplotComputeBackendParam::Cpu),
        [
            |c| c.configured_backend = Some(SimComputeBackendChoice::Auto),
            |c| c.inspector_texts.retain(|t| t != "CPU"),
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_report_parser_option(c, BackplotParserOptionParam::UnitsFallbackInch),
        [|c| c.report_initial_units = Some(UnitsFallback::Millimeters)]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_report_parser_option(c, BackplotParserOptionParam::ArcIjkAbsolute),
        [|c| c.report_arc_error_count = 1]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_report_parser_option(c, BackplotParserOptionParam::BlockDeleteEnabled),
        [
            |c| c.report_block_delete_skipped = false,
            |c| c.report_segment_count_after = c.report_segment_count_before,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_inspector_unit_suffixes(c, BackplotDisplayUnitParam::Millimeter),
        [
            |c| c.inspector_texts.push("1.000 in".to_string()),
            |c| c.inspector_texts.clear(),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_reloaded_listing_lines,
        [|c| c.reloaded_raw_lines.clear(),]
    );
    assert_rejects_mutations!(fields: base, verify_reloaded_program_reverified, [
        generation_after_reload = 1,
    ]);
    assert_rejects_mutations!(
        base,
        |c| verify_backplot_shortcut_state(c, BackplotShortcutActionParam::SpaceTogglePlayback),
        [
            |c| c.playing_after_space = false,
            |c| c.playing_before_space = true,
        ]
    );
    assert_rejects_mutations!(
        base,
        |c| verify_backplot_shortcut_state(c, BackplotShortcutActionParam::EscapeClearSearch),
        [
            |c| c.search_before_escape.clear(),
            |c| c.search_after_escape = "G1".to_string(),
        ]
    );
    assert_rejects_mutations!(
        base,
        verify_exported_json_exists,
        [
            |c| c.exported_json_exists = false,
            |c| c.exported_json_path = None,
        ]
    );
    assert_rejects_mutations!(fields: base, verify_exported_json_diag_count_matches, [
        exported_json_diag_count = 99,
        exported_json_exists = false,
    ]);
    assert_rejects_mutations!(
        base,
        verify_open_recent_includes_gcode,
        [|c| c.recent_files.clear(),]
    );
    assert_rejects_mutations!(fields: base, verify_backplot_layout_drift_within_1px, [
        tab_bar_drift_px = 1.5,
        workspace_drift_px = 2.0,
    ]);
    assert_rejects_mutations!(fields: base, verify_backplot_zero_missing_glyphs, [
        missing_glyph_count = 1,
    ]);
}

#[test]
fn verify_open_recent_handles_windows_verbatim_and_unix_symlink_aliases() -> std::io::Result<()> {
    // Windows verbatim prefix (`\\?\C:\...`) vs plain / slash-normalized path.
    let mut win_cap = baseline_capture();
    win_cap.sample_gcode_path = Some(PathBuf::from(
        r"C:\Users\runneradmin\AppData\Local\Temp\p64_m3_open\bracket_cut.nc",
    ));
    win_cap.recent_files = vec![PathBuf::from(
        r"\\?\C:\Users\runneradmin\AppData\Local\Temp\p64_m3_open\bracket_cut.nc",
    )];
    assert!(
        verify_open_recent_includes_gcode(&win_cap).is_ok(),
        "Windows verbatim Open Recent path must match non-verbatim path"
    );

    win_cap.recent_files = vec![PathBuf::from(
        r"\\?\C:\Users\runneradmin\AppData\Local\Temp\p64_m3_open\different.nc",
    )];
    assert!(
        verify_open_recent_includes_gcode(&win_cap).is_err(),
        "unrelated Windows verbatim path must still be rejected"
    );

    // Unix symlinked directory alias (same path class as macOS `/var` -> `/private/var`).
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;

        let base = std::env::temp_dir().join(format!(
            "chip_bdd_open_recent_symlink_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let real_dir = base.join("private_var_target");
        let link_dir = base.join("var_link");
        std::fs::create_dir_all(&real_dir)?;
        symlink(&real_dir, &link_dir)?;

        let real_nc = real_dir.join("bracket_cut.nc");
        let link_nc = link_dir.join("bracket_cut.nc");
        std::fs::write(&real_nc, "G21\nM30\n")?;

        let mut sym_cap = baseline_capture();
        sym_cap.sample_gcode_path = Some(link_nc);
        sym_cap.recent_files = vec![std::fs::canonicalize(&real_nc)?];
        assert!(
            verify_open_recent_includes_gcode(&sym_cap).is_ok(),
            "canonical Open Recent path must match symlinked expected path"
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    Ok(())
}
