//! BDD step bindings and pure read-only verifiers for
//! `behavior/gui/dedicated_backplot_tabs_and_workspace.feature` (`p64-m3`).
//!
//! Drives real `egui` desktop workspace tabs, dedicated `[NC]` Backplot layout panes
//! (`G-Code Listing` + docked Playback Scrubber Bar, `3D Backplot Viewport`, `Diagnostics & Log`,
//! `DisplayUnit`-aware collapsible `Backplot Inspector`), stale-config sticky header indicator,
//! opt-in debounced Auto Re-Verify, `ParseOptions` & stock/backend selectors, `Reload from Disk`,
//! `Space`/`Escape` shortcuts, JSON report export, `Open Recent`, and 10-frame Light/Dark stability.

use std::{path::PathBuf, time::Duration};

use chip_cam::ResolvedStockGeometry;
use chip_gcode::{ArcCenterInputMode, UnitsFallback};
use chip_gui::{
    app::{
        ChipCutterApp, PROJECT_TAB_BAR_PANEL_ID, TabKind,
        backplot::BACKPLOT_AUTO_REVERIFY_DEBOUNCE, tabs::TabId,
    },
    panels::backplot_inspector::BACKPLOT_STALE_CONFIG_BANNER,
    theme::AppTheme,
};
use chip_math::DisplayUnit;
use chip_project::{
    BackplotStockSource, BackplotStockSpec, TempExtractGuard, create_private_temp_extract_dir,
    reports::VerifyGcodeReportJson,
};
use chip_sim::SimComputeBackendChoice;
use egui::{Event, Key, Modifiers};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, assert_workspace_tab_stability_and_ascii_glyphs, click_primary,
        find_text_rect, find_text_rect_containing, pump_ui_frame, pump_ui_frame_with_modifiers,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        BackplotComputeBackendParam, BackplotDisplayUnitParam, BackplotParserOptionParam,
        BackplotShortcutActionParam, BackplotStockModeParam, WorkspaceThemeKind,
    },
    world::BddWorld,
};

const WORKSPACE_SCREEN: egui::Vec2 = egui::vec2(1440.0, 960.0);
const INSPECTOR_TALL_SCREEN: egui::Vec2 = egui::vec2(1440.0, 1800.0);
const BACKPLOT_WAIT_TIMEOUT: Duration = Duration::from_secs(30);

/// Sample external G-code program with clean cutting moves (no explicit G20/G21, includes a
/// `/` block-delete line and an absolute-IJK arc so all `ParseOptions` toggles have measurable
/// effects on `BackplotReport`).
const SAMPLE_EXTERNAL_GCODE: &str = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z1.0
G1 Z-0.2 F10
/G1 Y0.5 F30
G1 X1.0 Y0 F30
G2 X2.0 Y0 I1.5 J0 F30
G0 Z1.0
M5
M30
";

/// Clean verified G-code program with explicit G21 millimeter moves and zero diagnostics.
const VERIFIED_CLEAN_GCODE: &str = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15.0
G1 Z-2.0 F300
G1 X25.0 Y0.0 F800
G1 X25.0 Y15.0 F800
G0 Z15.0
M5
M30
";

/// External G-code program containing a deterministic rapid-into-stock crash on line 8.
const CRASH_DIAGNOSTIC_GCODE: &str = "\
(T1 D=6.0 CR=0. - flat end mill)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15.0
G1 Z-2.0 F300
G1 X20.0 Y0.0 F800
G0 X32.0 Y12.0 Z-4.0
G0 Z15.0
M5
M30
";

/// Updated G-code written to disk for Scenario 12 (`Reload from Disk`).
const RELOADED_MODIFIED_GCODE: &str = "\
(T1 D=6.0 CR=0. - flat end mill)
(RELOADED_DISK_MARKER_LINE)
G90 G21 G17 G54
T1 M6
S12000 M3
G0 X0 Y0 Z15.0
G1 Z-3.0 F300
G1 X40.0 Y0.0 F900
G0 Z15.0
M5
M30
";

/// Consolidated read-only capture for all `dedicated_backplot_tabs_and_workspace.feature` scenarios.
#[derive(Debug, Clone, Default)]
pub struct DedicatedBackplotTabsCapture {
    pub frame_time: f64,
    pub sample_gcode_path: Option<PathBuf>,
    pub cam_tab_id: Option<TabId>,
    pub backplot_tab_id: Option<TabId>,
    pub active_tab_id: Option<TabId>,
    pub active_kind: Option<TabKind>,
    pub has_cam_tab: bool,
    pub has_backplot_tab: bool,
    pub backplot_tab_count: usize,
    pub tab_bar_texts: Vec<String>,
    pub top_bar_texts: Vec<String>,
    pub status_setup_name: String,
    pub status_wcs_label: String,
    pub status_sim_summary: String,
    pub closed_immediately: bool,
    pub unsaved_prompt_opened: bool,
    pub left_pane_texts: Vec<String>,
    pub bottom_pane_texts: Vec<String>,
    pub right_pane_texts: Vec<String>,
    pub expected_diag_line: Option<usize>,
    pub highlighted_line_after_step: Option<usize>,
    pub playback_time_before_step: f64,
    pub playback_time_after_step: f64,
    pub cutter_tip_moved: bool,
    pub config_dirty_flag: bool,
    pub stale_banner_visible: bool,
    pub generation_before_edit: u64,
    pub generation_after_edit: u64,
    pub resolved_stock_x_mm: f64,
    pub report_stock_source: Option<BackplotStockSource>,
    pub report_stock_is_box: bool,
    pub report_stock_min_wcs: [f64; 3],
    pub report_stock_max_wcs: [f64; 3],
    pub configured_backend: Option<SimComputeBackendChoice>,
    pub inspector_texts: Vec<String>,
    pub report_initial_units: Option<UnitsFallback>,
    pub report_arc_error_count: usize,
    pub report_block_delete_skipped: bool,
    pub report_segment_count_before: usize,
    pub report_segment_count_after: usize,
    pub reloaded_raw_lines: Vec<String>,
    pub generation_before_reload: u64,
    pub generation_after_reload: u64,
    pub playing_before_space: bool,
    pub playing_after_space: bool,
    pub search_before_escape: String,
    pub search_after_escape: String,
    pub exported_json_path: Option<PathBuf>,
    pub exported_json_exists: bool,
    pub exported_json_diag_count: usize,
    pub active_backplot_diag_count: usize,
    pub recent_files: Vec<PathBuf>,
    pub tab_bar_drift_px: f32,
    pub workspace_drift_px: f32,
    pub missing_glyph_count: usize,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Given steps
    reg.given(
        "an open desktop workspace with an open CAM project tab",
        given_workspace_with_cam_tab,
    );
    reg.given(
        "an open desktop workspace with an open dedicated backplot tab for an external G-code file",
        given_workspace_with_open_backplot_tab,
    );
    reg.given(
        "an open CAM project tab is currently active",
        given_cam_tab_currently_active,
    );
    reg.given(
        "an open desktop workspace with an active dedicated backplot tab",
        given_workspace_with_active_backplot_tab,
    );
    reg.given(
        "an open desktop workspace with an active dedicated backplot tab containing verified toolpaths",
        given_workspace_with_verified_backplot_tab,
    );
    reg.given(
        "an open desktop workspace with an active dedicated backplot tab containing verification diagnostics",
        given_workspace_with_diagnostic_backplot_tab,
    );
    reg.given(
        "an open desktop workspace with an active dedicated backplot tab with auto-reverify enabled",
        given_workspace_with_auto_reverify_backplot_tab,
    );
    reg.given_param(
        "an open desktop workspace configured for {unit:BackplotDisplayUnitParam} display units",
        given_workspace_with_display_unit,
    );
    reg.given(
        "an active dedicated backplot tab is open",
        given_open_active_backplot_tab_on_existing_app,
    );
    reg.given(
        "the external G-code file has been modified on disk",
        given_external_gcode_modified_on_disk,
    );
    reg.given_param(
        "an open desktop workspace with an active dedicated backplot tab prepared for {action:BackplotShortcutActionParam}",
        given_workspace_prepared_for_shortcut,
    );
    reg.given(
        "an open desktop workspace with an active dedicated backplot tab beside a CAM project tab",
        given_workspace_with_backplot_beside_cam_tab,
    );

    // When steps
    reg.when(
        "I open an external G-code file from the desktop workspace",
        when_open_external_gcode_file,
    );
    reg.when(
        "I open the same external G-code file again from the desktop workspace",
        when_reopen_same_external_gcode_file,
    );
    reg.when(
        "I inspect the shell chrome of the active dedicated backplot tab",
        when_inspect_backplot_shell_chrome,
    );
    reg.when(
        "I close the active dedicated backplot tab",
        when_close_active_backplot_tab,
    );
    reg.when(
        "I inspect the panes of the active dedicated backplot workspace",
        when_inspect_backplot_workspace_panes,
    );
    reg.when(
        "I step to the next verification issue in the backplot G-code listing",
        when_step_next_issue_in_listing,
    );
    reg.when(
        "I modify a backplot stock dimension without auto-reverify enabled",
        when_modify_stock_without_auto_reverify,
    );
    reg.when(
        "I modify a backplot stock dimension in the backplot inspector",
        when_modify_stock_with_auto_reverify,
    );
    reg.when_template(
        "I configure backplot stock mode {stock_mode:BackplotStockModeParam} and compute backend {backend_mode:BackplotComputeBackendParam}",
        when_configure_stock_and_backend,
    );
    reg.when(
        "I re-verify the active dedicated backplot tab",
        when_reverify_active_backplot_tab,
    );
    reg.when_param(
        "I configure backplot parser option {parser_option:BackplotParserOptionParam}",
        when_configure_parser_option,
    );
    reg.when(
        "I inspect the backplot configuration inspector",
        when_inspect_backplot_inspector,
    );
    reg.when(
        "I invoke Reload from Disk in the dedicated backplot tab",
        when_invoke_reload_from_disk,
    );
    reg.when_param(
        "I press the keyboard shortcut for {shortcut_action:BackplotShortcutActionParam} in the dedicated backplot tab",
        when_press_backplot_shortcut,
    );
    reg.when(
        "I export the backplot verification JSON report",
        when_export_backplot_report_json,
    );
    reg.when_param(
        "I inspect the dedicated backplot workspace in {theme:WorkspaceThemeKind} theme",
        when_inspect_backplot_workspace_in_theme,
    );

    // Then steps (pure read-only verifiers)
    reg.then(
        "the desktop workspace has both the CAM project tab and a dedicated NC backplot tab open",
        |w| verify_cam_and_backplot_tabs_coexist(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the desktop workspace focuses the existing dedicated backplot tab",
        |w| verify_focused_existing_backplot_tab(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the total count of dedicated backplot tabs remains 1",
        |w| verify_backplot_tab_count_is_one(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the menu bar and top toolbar expose backplot controls without CAM authoring menus",
        |w| verify_backplot_menu_and_toolbar_chrome(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the status bar displays backplot verification telemetry without CAM setup counts",
        |w| verify_backplot_status_bar_telemetry(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the dedicated backplot tab closes immediately with no unsaved-changes prompt",
        |w| verify_backplot_closed_without_prompt(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the left pane renders the interactive G-code listing and docked playback scrubber bar",
        |w| verify_left_pane_listing_and_scrubber(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the bottom pane renders backplot verification diagnostics",
        |w| verify_bottom_pane_diagnostics(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the right pane renders the collapsible backplot configuration inspector",
        |w| verify_right_pane_collapsible_inspector(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot G-code listing highlights the diagnostic source line",
        |w| verify_listing_highlights_diagnostic_line(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot 3D playback cursor advances to the corresponding toolpath move",
        |w| verify_playback_cursor_advanced_to_issue(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot inspector sticky header displays the stale re-verify indicator",
        |w| verify_stale_reverify_indicator_shown(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot tab automatically re-verifies the G-code against the updated stock",
        |w| verify_auto_reverified_updated_stock(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot inspector clears the stale re-verify indicator",
        |w| verify_stale_reverify_indicator_cleared(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then_param(
        "the backplot verification report records the {stock_mode:BackplotStockModeParam} stock geometry",
        |w, mode| verify_report_stock_mode(&w.gui_state.dedicated_backplot_tabs, mode),
    );
    reg.then_param(
        "the backplot inspector reflects the {backend_mode:BackplotComputeBackendParam} backend selection",
        |w, backend| verify_inspector_backend_selection(&w.gui_state.dedicated_backplot_tabs, backend),
    );
    reg.then_param(
        "the backplot verification report reflects the {parser_option:BackplotParserOptionParam} parser setting",
        |w, opt| verify_report_parser_option(&w.gui_state.dedicated_backplot_tabs, opt),
    );
    reg.then_param(
        "the backplot inspector stock and tool numeric inputs display {unit:BackplotDisplayUnitParam} unit suffixes",
        |w, unit| verify_inspector_unit_suffixes(&w.gui_state.dedicated_backplot_tabs, unit),
    );
    reg.then(
        "the backplot G-code listing displays the updated file lines from disk",
        |w| verify_reloaded_listing_lines(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the backplot tab re-verifies the reloaded G-code program",
        |w| verify_reloaded_program_reverified(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then_param(
        "the dedicated backplot tab reflects the {shortcut_action:BackplotShortcutActionParam} state",
        |w, action| verify_backplot_shortcut_state(&w.gui_state.dedicated_backplot_tabs, action),
    );
    reg.then("the exported JSON report file exists on disk", |w| {
        verify_exported_json_exists(&w.gui_state.dedicated_backplot_tabs)
    });
    reg.then(
        "the exported JSON report diagnostic count matches the active backplot diagnostics",
        |w| verify_exported_json_diag_count_matches(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the Open Recent menu list includes the opened external G-code file entry",
        |w| verify_open_recent_includes_gcode(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the dedicated backplot tab bar and inspector stay within 1 px drift across 10 frames",
        |w| verify_backplot_layout_drift_within_1px(&w.gui_state.dedicated_backplot_tabs),
    );
    reg.then(
        "the dedicated backplot workspace renders zero missing glyphs",
        |w| verify_backplot_zero_missing_glyphs(&w.gui_state.dedicated_backplot_tabs),
    );
}

// ── Shared Helpers ─────────────────────────────────────────────────────────────────────────────

fn require_ctx(world: &BddWorld) -> Result<egui::Context, StepError> {
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("desktop egui::Context not initialized".to_string()))
}

fn next_ft(world: &mut BddWorld) -> f64 {
    world.gui_state.dedicated_backplot_tabs.frame_time += 0.1;
    world.gui_state.dedicated_backplot_tabs.frame_time
}

fn pump_full_workspace(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    screen: egui::Vec2,
    events: Vec<Event>,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    *ft += 0.05;
    let shapes = pump_ui_frame(ctx, screen, *ft, events, |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let texts = assert_no_exotic_glyphs(&shapes, "dedicated_backplot_workspace")?;
    Ok((shapes, texts))
}

fn write_temp_gcode_file(
    world: &mut BddWorld,
    prefix: &str,
    filename: &str,
    content: &str,
) -> Result<PathBuf, StepError> {
    let dir = create_private_temp_extract_dir(prefix)
        .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
    let path = dir.join(filename);
    std::fs::write(&path, content)
        .map_err(|e| StepError::Execution(format!("write temp gcode: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(dir));
    Ok(path)
}

fn init_app_with_backplot_file(
    world: &mut BddWorld,
    keep_cam_tab: bool,
    filename: &str,
    gcode: &str,
) -> Result<(), StepError> {
    world.require_gui("init_app_with_backplot_file")?;
    let (ctx, mut app) = world.open_desktop_session(None)?;
    if !keep_cam_tab {
        app.clear_all_tabs_headless();
    }
    let cam_tab_id = app.active_tab_id();
    let nc_path = write_temp_gcode_file(world, "p64_m3_bp", filename, gcode)?;
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_any_path_headless(&nc_path, &ctx);
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;

    let bp_tab_id = app.active_tab_id();
    world.gui_state.dedicated_backplot_tabs = DedicatedBackplotTabsCapture {
        frame_time: 1.0,
        sample_gcode_path: Some(nc_path),
        cam_tab_id,
        backplot_tab_id: bp_tab_id,
        active_tab_id: bp_tab_id,
        active_kind: app.active_tab_kind(),
        backplot_tab_count: app.backplot_tab_count(),
        ..Default::default()
    };
    world.gui_state.app = Some(app);
    world.gui_state.app_ctx = Some(ctx);
    Ok(())
}

// ── Given Steps ────────────────────────────────────────────────────────────────────────────────

fn given_workspace_with_cam_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_cam_tab")?;
    let (ctx, app) = world.open_desktop_session(None)?;
    let cam_tab_id = app.active_tab_id();
    world.gui_state.dedicated_backplot_tabs = DedicatedBackplotTabsCapture {
        frame_time: 1.0,
        cam_tab_id,
        ..Default::default()
    };
    world.gui_state.app = Some(app);
    world.gui_state.app_ctx = Some(ctx);
    Ok(())
}

fn given_workspace_with_open_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, true, "part_program.nc", VERIFIED_CLEAN_GCODE)
}

fn given_cam_tab_currently_active(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_cam_tab_currently_active")?;
    let cam_id = require_state!(world.gui_state.dedicated_backplot_tabs.cam_tab_id);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let _ = app.switch_to_tab(cam_id);
    world.gui_state.dedicated_backplot_tabs.active_tab_id = app.active_tab_id();
    world.gui_state.dedicated_backplot_tabs.active_kind = app.active_tab_kind();
    Ok(())
}

fn given_workspace_with_active_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, false, "external_prog.nc", SAMPLE_EXTERNAL_GCODE)
}

fn given_workspace_with_verified_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, false, "verified_part.nc", VERIFIED_CLEAN_GCODE)
}

fn given_workspace_with_diagnostic_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, false, "crash_diag.nc", CRASH_DIAGNOSTIC_GCODE)
}

fn given_workspace_with_auto_reverify_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, false, "auto_reverify.nc", VERIFIED_CLEAN_GCODE)?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    // Enable Auto Re-Verify via real checkbox click in the sticky inspector header.
    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let chk_rect = require_step!(
        find_text_rect(&shapes, "Auto Re-Verify"),
        "missing 'Auto Re-Verify' checkbox in Backplot Inspector"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        INSPECTOR_TALL_SCREEN,
        click_primary(chk_rect.center()),
    )?;
    world.gui_state.dedicated_backplot_tabs.frame_time = ft;
    Ok(())
}

fn given_workspace_with_display_unit(
    world: &mut BddWorld,
    unit: BackplotDisplayUnitParam,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_display_unit")?;
    let (ctx, mut app) = world.open_desktop_session(None)?;
    app.clear_all_tabs_headless();
    let du = match unit {
        BackplotDisplayUnitParam::Millimeter => DisplayUnit::Millimeter,
        BackplotDisplayUnitParam::Inch => DisplayUnit::Inch,
    };
    app.set_display_unit_headless(du);
    world.gui_state.dedicated_backplot_tabs = DedicatedBackplotTabsCapture {
        frame_time: 1.0,
        ..Default::default()
    };
    world.gui_state.app = Some(app);
    world.gui_state.app_ctx = Some(ctx);
    Ok(())
}

fn given_open_active_backplot_tab_on_existing_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_active_backplot_tab_on_existing_app")?;
    let ctx = require_ctx(world)?;
    let nc_path =
        write_temp_gcode_file(world, "p64_m3_unit", "units_check.nc", VERIFIED_CLEAN_GCODE)?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_any_path_headless(&nc_path, &ctx);
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;
    world.gui_state.dedicated_backplot_tabs.sample_gcode_path = Some(nc_path);
    world.gui_state.dedicated_backplot_tabs.backplot_tab_id = app.active_tab_id();
    Ok(())
}

fn given_external_gcode_modified_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_external_gcode_modified_on_disk")?;
    let path = require_state!(
        world
            .gui_state
            .dedicated_backplot_tabs
            .sample_gcode_path
            .clone()
    );
    std::fs::write(&path, RELOADED_MODIFIED_GCODE)
        .map_err(|e| StepError::Execution(format!("rewrite modified gcode: {e}")))?;
    Ok(())
}

fn given_workspace_prepared_for_shortcut(
    world: &mut BddWorld,
    action: BackplotShortcutActionParam,
) -> Result<(), StepError> {
    init_app_with_backplot_file(world, false, "shortcut_test.nc", VERIFIED_CLEAN_GCODE)?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    match action {
        BackplotShortcutActionParam::SpaceTogglePlayback => {
            // Rewind to t = 0 so Space starts playback cleanly.
            app.backplot_mut().sim_panel.jump_to_time(0.0);
            let _ = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;
            world.gui_state.dedicated_backplot_tabs.playing_before_space =
                app.backplot().sim_panel.is_playing;
        }
        BackplotShortcutActionParam::EscapeClearSearch => {
            let (shapes, _) =
                pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;
            let search_rect = require_step!(
                find_text_rect_containing(&shapes, "Search G-code"),
                "missing G-code search input"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                WORKSPACE_SCREEN,
                click_primary(search_rect.center()),
            )?;
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                WORKSPACE_SCREEN,
                vec![Event::Text("G1".to_string())],
            )?;
            world.gui_state.dedicated_backplot_tabs.search_before_escape =
                app.backplot().search_query.clone();
        }
    }
    world.gui_state.dedicated_backplot_tabs.frame_time = ft;
    Ok(())
}

fn given_workspace_with_backplot_beside_cam_tab(world: &mut BddWorld) -> Result<(), StepError> {
    init_app_with_backplot_file(world, true, "theme_stability.nc", VERIFIED_CLEAN_GCODE)
}

// ── When Steps ─────────────────────────────────────────────────────────────────────────────────

fn when_open_external_gcode_file(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_external_gcode_file")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let nc_path =
        write_temp_gcode_file(world, "p64_m3_open", "bracket_cut.nc", VERIFIED_CLEAN_GCODE)?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.backplot_mut().backend_choice = SimComputeBackendChoice::Cpu;
    app.open_any_path_headless(&nc_path, &ctx);
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;

    let (_, texts) = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;
    let summaries = app.tab_summaries();
    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.sample_gcode_path = Some(nc_path);
    cap.active_tab_id = app.active_tab_id();
    cap.backplot_tab_id = app.active_tab_id();
    cap.active_kind = app.active_tab_kind();
    cap.has_cam_tab = summaries.iter().any(|s| s.kind == TabKind::CamProject);
    cap.has_backplot_tab = summaries.iter().any(|s| s.kind == TabKind::GCodeBackplot);
    cap.backplot_tab_count = app.backplot_tab_count();
    cap.tab_bar_texts = texts;
    cap.recent_files = app.recent_files_headless().to_vec();
    Ok(())
}

fn when_reopen_same_external_gcode_file(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_reopen_same_external_gcode_file")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let nc_path = require_state!(
        world
            .gui_state
            .dedicated_backplot_tabs
            .sample_gcode_path
            .clone()
    );
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.open_any_path_headless(&nc_path, &ctx);
    let (_, texts) = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.active_tab_id = app.active_tab_id();
    cap.active_kind = app.active_tab_kind();
    cap.backplot_tab_count = app.backplot_tab_count();
    cap.tab_bar_texts = texts;
    Ok(())
}

fn when_inspect_backplot_shell_chrome(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_inspect_backplot_shell_chrome")?;
    let ctx = require_ctx(world)?;
    let ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let shapes = pump_ui_frame(&ctx, WORKSPACE_SCREEN, ft, Vec::new(), |ui| {
        app.render_headless_top_bars(ui);
    });
    let top_texts = assert_no_exotic_glyphs(&shapes, "backplot_top_bars")?;
    let snap = app.status_bar_snapshot();

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.top_bar_texts = top_texts;
    cap.status_setup_name = snap.setup_name;
    cap.status_wcs_label = snap.wcs_label;
    cap.status_sim_summary = snap.sim_summary;
    Ok(())
}

fn when_close_active_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_close_active_backplot_tab")?;
    let ctx = require_ctx(world)?;
    let ft = next_ft(world);
    let bp_id = require_state!(world.gui_state.dedicated_backplot_tabs.backplot_tab_id);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    // Dispatch real Ctrl+W keyboard shortcut into the workspace frame.
    let _ = pump_ui_frame_with_modifiers(
        &ctx,
        WORKSPACE_SCREEN,
        ft,
        Modifiers::CTRL,
        vec![Event::Key {
            key: Key::W,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::CTRL,
        }],
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    );

    let still_open = app.tab_summaries().iter().any(|s| s.tab_id == bp_id.0);
    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.closed_immediately = !still_open;
    cap.unsaved_prompt_opened =
        app.is_unsaved_close_modal_open() || app.pending_close_action().is_some();
    cap.backplot_tab_count = app.backplot_tab_count();
    Ok(())
}

fn when_inspect_backplot_workspace_panes(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_inspect_backplot_workspace_panes")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let mut left_texts = Vec::new();
    let mut bottom_texts = Vec::new();
    let mut right_texts = Vec::new();

    // Partition rendered text shapes spatially by the 4-zone Backplot layout geometry
    // (Left ~0..28% X top 76% Y, Bottom ~76%..100% Y, Right ~74%..100% X top 76% Y).
    fn collect_positioned(shape: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match shape {
            egui::Shape::Text(ts) => {
                out.push((
                    ts.galley.text().to_string(),
                    ts.visual_bounding_rect().center(),
                ));
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    collect_positioned(s, out);
                }
            }
            _ => {}
        }
    }
    let mut positioned = Vec::new();
    for cs in &shapes {
        collect_positioned(&cs.shape, &mut positioned);
    }
    for (text, pos) in positioned {
        if pos.y > INSPECTOR_TALL_SCREEN.y * 0.77 && pos.y < INSPECTOR_TALL_SCREEN.y - 26.0 {
            bottom_texts.push(text);
        } else if pos.y > 70.0
            && pos.y <= INSPECTOR_TALL_SCREEN.y * 0.77
            && pos.x < INSPECTOR_TALL_SCREEN.x * 0.34
        {
            left_texts.push(text);
        } else if pos.y > 70.0
            && pos.y <= INSPECTOR_TALL_SCREEN.y * 0.77
            && pos.x > INSPECTOR_TALL_SCREEN.x * 0.70
        {
            right_texts.push(text);
        }
    }

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.left_pane_texts = left_texts;
    cap.bottom_pane_texts = bottom_texts;
    cap.right_pane_texts = right_texts;
    Ok(())
}

fn when_step_next_issue_in_listing(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_step_next_issue_in_listing")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    // Start at t = 0 so stepping to the crash diagnostic visibly advances playback time & cutter.
    app.backplot_mut().sim_panel.jump_to_time(0.0);
    app.backplot_mut().active_line = Some(1);
    let time_before = app.backplot().sim_panel.current_time_sec;
    let tip_before = app.backplot().active_cutter_tip_wcs();
    let expected_line = app.backplot().diagnostic_source_lines().first().copied();

    // First verify search works too, then click real "Next Issue" button in the left pane.
    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;
    let next_btn = require_step!(
        find_text_rect(&shapes, "Next Issue"),
        "missing 'Next Issue' button in backplot G-code listing"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        WORKSPACE_SCREEN,
        click_primary(next_btn.center()),
    )?;
    let _ = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;

    let time_after = app.backplot().sim_panel.current_time_sec;
    let tip_after = app.backplot().active_cutter_tip_wcs();
    let tip_moved = match (tip_before, tip_after) {
        (Some(a), Some(b)) => (b - a).length() > 1e-3,
        _ => false,
    };

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.expected_diag_line = expected_line;
    cap.highlighted_line_after_step = app.backplot().active_line;
    cap.playback_time_before_step = time_before;
    cap.playback_time_after_step = time_after;
    cap.cutter_tip_moved = tip_moved;
    Ok(())
}

fn edit_box_centered_size_x_via_ui(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    new_x_str: &str,
) -> Result<Vec<String>, StepError> {
    // 1. Click "Box (Centered)" in Raw Stock card
    let (shapes, _) = pump_full_workspace(app, ctx, ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let centered_rect = require_step!(
        find_text_rect(&shapes, "Box (Centered)"),
        "missing 'Box (Centered)' stock mode button"
    );
    let _ = pump_full_workspace(
        app,
        ctx,
        ft,
        INSPECTOR_TALL_SCREEN,
        click_primary(centered_rect.center()),
    )?;
    // 2. Locate the "Size X" row and click its DragValue to type `new_x_str` + Enter
    let (shapes2, _) = pump_full_workspace(app, ctx, ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let sx_lbl = require_step!(
        find_text_rect_containing(&shapes2, "Size X"),
        "missing 'Size X' row in Raw Stock card"
    );
    let dv_pos = egui::pos2(sx_lbl.right() + 45.0, sx_lbl.center().y);
    let _ = pump_full_workspace(app, ctx, ft, INSPECTOR_TALL_SCREEN, click_primary(dv_pos))?;
    let (_, texts) = pump_full_workspace(
        app,
        ctx,
        ft,
        INSPECTOR_TALL_SCREEN,
        vec![
            Event::Text(new_x_str.to_string()),
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ],
    )?;
    let (_, final_texts) = pump_full_workspace(app, ctx, ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let _ = texts;
    Ok(final_texts)
}

fn when_modify_stock_without_auto_reverify(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_modify_stock_without_auto_reverify")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.backplot_mut().auto_reverify = false;

    let texts = edit_box_centered_size_x_via_ui(app, &ctx, &mut ft, "120")?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.config_dirty_flag = app.backplot().is_config_dirty();
    cap.stale_banner_visible = texts
        .iter()
        .any(|t| t.contains(BACKPLOT_STALE_CONFIG_BANNER));
    cap.inspector_texts = texts;
    Ok(())
}

fn when_modify_stock_with_auto_reverify(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_modify_stock_with_auto_reverify")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let gen_before = app.backplot().job_generation;

    let _ = edit_box_centered_size_x_via_ui(app, &ctx, &mut ft, "125")?;

    // Wait just past the 350 ms debounce window and pump workspace so auto-reverify triggers naturally.
    std::thread::sleep(BACKPLOT_AUTO_REVERIFY_DEBOUNCE + Duration::from_millis(40));
    let _ = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;
    let (_, texts) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;

    let resolved_x = app.backplot().last_report.as_ref().map_or(0.0, |r| {
        let b = r.resolved_stock.geometry.aabb_wcs();
        b.max.x - b.min.x
    });

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.generation_before_edit = gen_before;
    cap.generation_after_edit = app.backplot().job_generation;
    cap.resolved_stock_x_mm = resolved_x;
    cap.config_dirty_flag = app.backplot().is_config_dirty();
    cap.stale_banner_visible = texts
        .iter()
        .any(|t| t.contains(BACKPLOT_STALE_CONFIG_BANNER));
    cap.inspector_texts = texts;
    Ok(())
}

fn when_configure_stock_and_backend(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_configure_stock_and_backend")?;
    let stock_mode = args.param::<BackplotStockModeParam>("stock_mode")?;
    let backend_mode = args.param::<BackplotComputeBackendParam>("backend_mode")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let stock_label = match stock_mode {
        BackplotStockModeParam::BoxMinMax => "Box (Min/Max)",
        BackplotStockModeParam::Centered => "Box (Centered)",
    };
    let backend_label = match backend_mode {
        BackplotComputeBackendParam::Auto => "Auto",
        BackplotComputeBackendParam::Cpu => "CPU",
        BackplotComputeBackendParam::Gpu => "GPU",
    };

    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let stock_rect = require_step!(
        find_text_rect(&shapes, stock_label),
        "missing stock mode button '{stock_label}'"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        INSPECTOR_TALL_SCREEN,
        click_primary(stock_rect.center()),
    )?;

    let (shapes2, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let backend_rect = require_step!(
        find_text_rect(&shapes2, backend_label),
        "missing backend button '{backend_label}'"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        INSPECTOR_TALL_SCREEN,
        click_primary(backend_rect.center()),
    )?;

    world.gui_state.dedicated_backplot_tabs.frame_time = ft;
    Ok(())
}

fn when_reverify_active_backplot_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_reverify_active_backplot_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    let reverify_rect = require_step!(
        find_text_rect(&shapes, "Re-Verify"),
        "missing 'Re-Verify' button"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        INSPECTOR_TALL_SCREEN,
        click_primary(reverify_rect.center()),
    )?;
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;
    let (_, texts) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.configured_backend = Some(app.backplot().backend_choice);
    cap.inspector_texts = texts;
    if let Some(rep) = &app.backplot().last_report {
        let aabb = rep.resolved_stock.geometry.aabb_wcs();
        cap.report_stock_source = Some(rep.resolved_stock.source);
        cap.report_stock_is_box = matches!(
            rep.resolved_stock.geometry,
            ResolvedStockGeometry::Box { .. }
        );
        cap.report_stock_min_wcs = [aabb.min.x, aabb.min.y, aabb.min.z];
        cap.report_stock_max_wcs = [aabb.max.x, aabb.max.y, aabb.max.z];
        cap.report_initial_units = Some(rep.parsed.initial_units);
        cap.report_arc_error_count = rep
            .parse_diagnostics
            .iter()
            .filter(|d| d.severity == chip_gcode::ParseSeverity::Error)
            .count();
        cap.report_block_delete_skipped = rep
            .parse_diagnostics
            .iter()
            .any(|d| d.message.to_ascii_lowercase().contains("skipped"));
        cap.report_segment_count_after = rep.parsed.total_segments;
    }
    Ok(())
}

fn when_configure_parser_option(
    world: &mut BddWorld,
    opt: BackplotParserOptionParam,
) -> Result<(), StepError> {
    world.require_gui("when_configure_parser_option")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    world
        .gui_state
        .dedicated_backplot_tabs
        .report_segment_count_before = app
        .backplot()
        .last_report
        .as_ref()
        .map_or(0, |r| r.parsed.total_segments);

    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    match opt {
        BackplotParserOptionParam::UnitsFallbackInch => {
            let combo = require_step!(
                find_text_rect(&shapes, "Millimeters (G21)"),
                "missing Units Fallback combo"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                INSPECTOR_TALL_SCREEN,
                click_primary(combo.center()),
            )?;
            let (open_shapes, _) =
                pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
            let opt_rect = require_step!(
                find_text_rect(&open_shapes, "Inches (G20)"),
                "missing 'Inches (G20)' dropdown option"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                INSPECTOR_TALL_SCREEN,
                click_primary(opt_rect.center()),
            )?;
            ensure_step!(
                app.backplot().parse_options.units_fallback == UnitsFallback::Inches,
                "Units Fallback combo did not update to Inches"
            );
        }
        BackplotParserOptionParam::ArcIjkAbsolute => {
            let combo = require_step!(
                find_text_rect(&shapes, "Incremental (G91.1)"),
                "missing Arc IJK Mode combo"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                INSPECTOR_TALL_SCREEN,
                click_primary(combo.center()),
            )?;
            let (open_shapes, _) =
                pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
            let opt_rect = require_step!(
                find_text_rect(&open_shapes, "Absolute (G90.1)"),
                "missing 'Absolute (G90.1)' dropdown option"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                INSPECTOR_TALL_SCREEN,
                click_primary(opt_rect.center()),
            )?;
            ensure_step!(
                app.backplot().parse_options.arc_ijk_mode == ArcCenterInputMode::Absolute,
                "Arc IJK Mode combo did not update to Absolute"
            );
        }
        BackplotParserOptionParam::BlockDeleteEnabled => {
            let chk = require_step!(
                find_text_rect(&shapes, "Skip '/' lines"),
                "missing Block Delete checkbox"
            );
            let _ = pump_full_workspace(
                app,
                &ctx,
                &mut ft,
                INSPECTOR_TALL_SCREEN,
                click_primary(chk.center()),
            )?;
            ensure_step!(
                app.backplot().parse_options.skip_block_delete,
                "Block Delete checkbox did not toggle skip_block_delete"
            );
        }
    }
    world.gui_state.dedicated_backplot_tabs.frame_time = ft;
    Ok(())
}

fn when_inspect_backplot_inspector(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_inspect_backplot_inspector")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    // Switch stock to Box (Centered) so stock Size X/Y/Z numeric fields render alongside tools.
    app.backplot_mut().stock_spec = BackplotStockSpec::BoxCentered {
        size_mm: chip_math::DVec3::new(100.0, 60.0, 20.0),
        z_top_mm: 0.0,
    };
    let (_, texts) = pump_full_workspace(app, &ctx, &mut ft, INSPECTOR_TALL_SCREEN, Vec::new())?;
    world.gui_state.dedicated_backplot_tabs.frame_time = ft;
    world.gui_state.dedicated_backplot_tabs.inspector_texts = texts;
    Ok(())
}

fn when_invoke_reload_from_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_invoke_reload_from_disk")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let gen_before = app.backplot().job_generation;

    let (shapes, _) = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;
    let reload_rect = require_step!(
        find_text_rect(&shapes, "Reload from Disk"),
        "missing 'Reload from Disk' button in dedicated Backplot tab"
    );
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        WORKSPACE_SCREEN,
        click_primary(reload_rect.center()),
    )?;
    app.wait_for_backplot_settled(&ctx, BACKPLOT_WAIT_TIMEOUT)
        .map_err(StepError::Execution)?;
    let _ = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.generation_before_reload = gen_before;
    cap.generation_after_reload = app.backplot().job_generation;
    cap.reloaded_raw_lines = app.backplot().raw_lines.clone();
    Ok(())
}

fn when_press_backplot_shortcut(
    world: &mut BddWorld,
    action: BackplotShortcutActionParam,
) -> Result<(), StepError> {
    world.require_gui("when_press_backplot_shortcut")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let key = match action {
        BackplotShortcutActionParam::SpaceTogglePlayback => Key::Space,
        BackplotShortcutActionParam::EscapeClearSearch => Key::Escape,
    };
    let _ = pump_full_workspace(
        app,
        &ctx,
        &mut ft,
        WORKSPACE_SCREEN,
        vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
    )?;
    let _ = pump_full_workspace(app, &ctx, &mut ft, WORKSPACE_SCREEN, Vec::new())?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.playing_after_space = app.backplot().sim_panel.is_playing;
    cap.search_after_escape = app.backplot().search_query.clone();
    Ok(())
}

fn when_export_backplot_report_json(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_export_backplot_report_json")?;
    let dir = create_private_temp_extract_dir("p64_m3_export_json")
        .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
    let out_path = dir.join("backplot_report.verify.json");
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(dir));

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let active_diag_count = app.backplot().total_diagnostic_count();
    let _ = app
        .export_backplot_report_json_to_path(&out_path)
        .map_err(StepError::Execution)?;

    let exists = out_path.exists();
    let exported_count = if exists {
        let raw = std::fs::read_to_string(&out_path)
            .map_err(|e| StepError::Execution(format!("read exported JSON: {e}")))?;
        let parsed: VerifyGcodeReportJson = serde_json::from_str(&raw)
            .map_err(|e| StepError::Assertion(format!("invalid exported JSON: {e}")))?;
        parsed.parse_diagnostics.len() + parsed.diagnostics.len()
    } else {
        usize::MAX
    };

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.exported_json_path = Some(out_path);
    cap.exported_json_exists = exists;
    cap.exported_json_diag_count = exported_count;
    cap.active_backplot_diag_count = active_diag_count;
    Ok(())
}

fn when_inspect_backplot_workspace_in_theme(
    world: &mut BddWorld,
    theme: WorkspaceThemeKind,
) -> Result<(), StepError> {
    world.require_gui("when_inspect_backplot_workspace_in_theme")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let app_theme = match theme {
        WorkspaceThemeKind::Light => AppTheme::Light,
        WorkspaceThemeKind::Dark => AppTheme::Dark,
    };
    app.set_theme(&ctx, app_theme);

    let bar_rep = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "backplot_tab_bar",
        PROJECT_TAB_BAR_PANEL_ID,
        WORKSPACE_SCREEN,
        &mut ft,
        10,
        |ui| {
            app.render_headless_top_bars(ui);
        },
    )?;
    let ws_rep = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "backplot_workspace_panels",
        "central_panel",
        WORKSPACE_SCREEN,
        &mut ft,
        10,
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    )?;

    let cap = &mut world.gui_state.dedicated_backplot_tabs;
    cap.frame_time = ft;
    cap.tab_bar_drift_px = bar_rep.max_width_drift_px.max(bar_rep.max_height_drift_px);
    cap.workspace_drift_px = ws_rep.max_width_drift_px.max(ws_rep.max_height_drift_px);
    cap.missing_glyph_count =
        bar_rep.exotic_glyph_violations.len() + ws_rep.exotic_glyph_violations.len();
    Ok(())
}

// ── Pure Read-Only Verifiers ───────────────────────────────────────────────────────────────────

pub fn verify_cam_and_backplot_tabs_coexist(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.has_cam_tab && cap.has_backplot_tab,
        "expected both CAM project tab and dedicated NC backplot tab open (has_cam={}, has_bp={})",
        cap.has_cam_tab,
        cap.has_backplot_tab
    );
    Ok(())
}

pub fn verify_active_backplot_tab_badge(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.active_kind == Some(TabKind::GCodeBackplot),
        "expected active tab kind GCodeBackplot, got {:?}",
        cap.active_kind
    );
    ensure_step!(
        cap.tab_bar_texts.iter().any(|t| t == "[NC]"),
        "expected '[NC]' document kind badge in tab bar, got {:?}",
        cap.tab_bar_texts
    );
    Ok(())
}

pub fn verify_focused_existing_backplot_tab(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.active_kind == Some(TabKind::GCodeBackplot),
        "expected active tab to be GCodeBackplot after reopening, got {:?}",
        cap.active_kind
    );
    ensure_step!(
        cap.backplot_tab_id.is_some() && cap.active_tab_id == cap.backplot_tab_id,
        "expected existing backplot tab {:?} to be focused, got {:?}",
        cap.backplot_tab_id,
        cap.active_tab_id
    );
    Ok(())
}

pub fn verify_backplot_tab_count_is_one(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.backplot_tab_count == 1,
        "expected exactly 1 dedicated backplot tab, got {}",
        cap.backplot_tab_count
    );
    Ok(())
}

pub fn verify_backplot_menu_and_toolbar_chrome(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    for required in ["File", "View", "Help", "Re-Verify", "Reload from Disk"] {
        ensure_step!(
            cap.top_bar_texts.iter().any(|t| t == required),
            "expected backplot chrome control '{required}' in top bars"
        );
    }
    for forbidden in [
        "Setup",
        "Operations",
        "Post",
        "Generate",
        "+ Sketch",
        "+ Adaptive",
        "+ Contour",
        "+ V-Carve",
    ] {
        ensure_step!(
            !cap.top_bar_texts.iter().any(|t| t == forbidden),
            "CAM authoring chrome '{forbidden}' leaked into dedicated Backplot tab"
        );
    }
    Ok(())
}

pub fn verify_backplot_status_bar_telemetry(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.status_setup_name.starts_with("Backplot:") && cap.status_setup_name.contains("lines"),
        "expected backplot filename/line count in status bar, got '{}'",
        cap.status_setup_name
    );
    ensure_step!(
        cap.status_wcs_label.starts_with("[NC]"),
        "expected '[NC]' verification status in status bar, got '{}'",
        cap.status_wcs_label
    );
    ensure_step!(
        !cap.status_setup_name.contains("Setup ") && !cap.status_setup_name.contains("No Setup"),
        "CAM setup label leaked into backplot status bar: '{}'",
        cap.status_setup_name
    );
    Ok(())
}

pub fn verify_backplot_closed_without_prompt(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.closed_immediately,
        "expected dedicated backplot tab to close immediately"
    );
    ensure_step!(
        !cap.unsaved_prompt_opened,
        "closing a dedicated backplot tab must never open an unsaved-changes prompt"
    );
    Ok(())
}

pub fn verify_left_pane_listing_and_scrubber(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.left_pane_texts.iter().any(|t| t.contains("Next Issue"))
            && cap
                .left_pane_texts
                .iter()
                .any(|t| t == "Play" || t == "Pause")
            && cap.left_pane_texts.iter().any(|t| t == "Prev Move")
            && cap.left_pane_texts.iter().any(|t| t == "Next Move"),
        "left pane missing interactive G-code listing or docked playback scrubber bar: {:?}",
        cap.left_pane_texts
    );
    Ok(())
}

pub fn verify_bottom_pane_diagnostics(cap: &DedicatedBackplotTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.bottom_pane_texts
            .iter()
            .any(|t| t.contains("Backplot Parse & Crash Verification Diagnostics")),
        "bottom pane missing backplot verification diagnostics header: {:?}",
        cap.bottom_pane_texts
    );
    Ok(())
}

pub fn verify_right_pane_collapsible_inspector(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    for section in [
        "Tool Table",
        "Raw Stock",
        "Parser & Units",
        "Machine & Verification",
    ] {
        ensure_step!(
            cap.right_pane_texts.iter().any(|t| t == section),
            "right pane backplot inspector missing collapsible card '{section}'"
        );
    }
    Ok(())
}

pub fn verify_listing_highlights_diagnostic_line(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    let expected = require_state!(cap.expected_diag_line);
    ensure_step!(
        cap.highlighted_line_after_step == Some(expected),
        "expected backplot listing active line {expected}, got {:?}",
        cap.highlighted_line_after_step
    );
    Ok(())
}

pub fn verify_playback_cursor_advanced_to_issue(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.playback_time_after_step > cap.playback_time_before_step + 1e-6 && cap.cutter_tip_moved,
        "expected 3D playback cursor to advance to diagnostic move (t: {} -> {}, moved={})",
        cap.playback_time_before_step,
        cap.playback_time_after_step,
        cap.cutter_tip_moved
    );
    Ok(())
}

pub fn verify_stale_reverify_indicator_shown(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.config_dirty_flag && cap.stale_banner_visible,
        "expected stale re-verify banner '{}' in sticky header (dirty={}, visible={})",
        BACKPLOT_STALE_CONFIG_BANNER,
        cap.config_dirty_flag,
        cap.stale_banner_visible
    );
    Ok(())
}

pub fn verify_auto_reverified_updated_stock(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.generation_after_edit > cap.generation_before_edit,
        "expected auto-reverify to increment job generation ({} -> {})",
        cap.generation_before_edit,
        cap.generation_after_edit
    );
    ensure_step!(
        (cap.resolved_stock_x_mm - 125.0).abs() < 1e-3,
        "expected updated stock X ~125.0 mm after auto-reverify, got {:.3}",
        cap.resolved_stock_x_mm
    );
    Ok(())
}

pub fn verify_stale_reverify_indicator_cleared(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        !cap.config_dirty_flag && !cap.stale_banner_visible,
        "expected stale re-verify indicator to clear after re-verification (dirty={}, visible={})",
        cap.config_dirty_flag,
        cap.stale_banner_visible
    );
    Ok(())
}

pub fn verify_report_stock_mode(
    cap: &DedicatedBackplotTabsCapture,
    mode: BackplotStockModeParam,
) -> Result<(), StepError> {
    ensure_step!(
        cap.report_stock_source == Some(BackplotStockSource::ExplicitSpec)
            && cap.report_stock_is_box,
        "expected explicit box stock in backplot report (source={:?}, is_box={})",
        cap.report_stock_source,
        cap.report_stock_is_box
    );
    let sx = cap.report_stock_max_wcs[0] - cap.report_stock_min_wcs[0];
    let sy = cap.report_stock_max_wcs[1] - cap.report_stock_min_wcs[1];
    ensure_step!(
        sx > 1.0 && sy > 1.0,
        "expected positive box stock dimensions for {:?}, got ({sx:.3}, {sy:.3})",
        mode
    );
    if mode == BackplotStockModeParam::Centered {
        let cx = 0.5 * (cap.report_stock_min_wcs[0] + cap.report_stock_max_wcs[0]);
        let cy = 0.5 * (cap.report_stock_min_wcs[1] + cap.report_stock_max_wcs[1]);
        ensure_step!(
            cx.abs() < 1e-3 && cy.abs() < 1e-3,
            "expected centered box stock around XY=0, got center=({cx:.3}, {cy:.3})"
        );
    }
    Ok(())
}

pub fn verify_inspector_backend_selection(
    cap: &DedicatedBackplotTabsCapture,
    backend: BackplotComputeBackendParam,
) -> Result<(), StepError> {
    let expected = match backend {
        BackplotComputeBackendParam::Auto => SimComputeBackendChoice::Auto,
        BackplotComputeBackendParam::Cpu => SimComputeBackendChoice::Cpu,
        BackplotComputeBackendParam::Gpu => SimComputeBackendChoice::Gpu,
    };
    let expected_lbl = match backend {
        BackplotComputeBackendParam::Auto => "Auto",
        BackplotComputeBackendParam::Cpu => "CPU",
        BackplotComputeBackendParam::Gpu => "GPU",
    };
    ensure_step!(
        cap.configured_backend == Some(expected),
        "expected configured backend {:?}, got {:?}",
        expected,
        cap.configured_backend
    );
    ensure_step!(
        cap.inspector_texts.iter().any(|t| t == expected_lbl),
        "expected backend selector button '{expected_lbl}' in inspector"
    );
    Ok(())
}

pub fn verify_report_parser_option(
    cap: &DedicatedBackplotTabsCapture,
    opt: BackplotParserOptionParam,
) -> Result<(), StepError> {
    match opt {
        BackplotParserOptionParam::UnitsFallbackInch => {
            ensure_step!(
                cap.report_initial_units == Some(UnitsFallback::Inches),
                "expected Inches initial_units with Units Fallback = Inches, got {:?}",
                cap.report_initial_units
            );
        }
        BackplotParserOptionParam::ArcIjkAbsolute => {
            ensure_step!(
                cap.report_arc_error_count == 0,
                "expected 0 parse errors with Arc IJK Mode = Absolute, got {}",
                cap.report_arc_error_count
            );
        }
        BackplotParserOptionParam::BlockDeleteEnabled => {
            ensure_step!(
                cap.report_block_delete_skipped
                    && cap.report_segment_count_after < cap.report_segment_count_before,
                "expected '/' block-delete line skipped (skipped={}, segs: {} -> {})",
                cap.report_block_delete_skipped,
                cap.report_segment_count_before,
                cap.report_segment_count_after
            );
        }
    }
    Ok(())
}

pub fn verify_inspector_unit_suffixes(
    cap: &DedicatedBackplotTabsCapture,
    unit: BackplotDisplayUnitParam,
) -> Result<(), StepError> {
    let (expected_suffix, unexpected_suffix) = match unit {
        BackplotDisplayUnitParam::Millimeter => (" mm", " in"),
        BackplotDisplayUnitParam::Inch => (" in", " mm"),
    };
    let expected_label_unit = match unit {
        BackplotDisplayUnitParam::Millimeter => "(mm):",
        BackplotDisplayUnitParam::Inch => "(in):",
    };
    let matching_inputs = cap
        .inspector_texts
        .iter()
        .filter(|t| t.ends_with(expected_suffix))
        .count();
    let mismatching_inputs = cap
        .inspector_texts
        .iter()
        .filter(|t| t.ends_with(unexpected_suffix))
        .count();
    ensure_step!(
        matching_inputs >= 4,
        "expected >= 4 numeric inputs formatted with '{expected_suffix}', got {matching_inputs}"
    );
    ensure_step!(
        mismatching_inputs == 0,
        "found {mismatching_inputs} numeric input(s) with wrong unit suffix '{unexpected_suffix}'"
    );
    ensure_step!(
        cap.inspector_texts
            .iter()
            .any(|t| t.contains(expected_label_unit)),
        "expected inspector field labels containing '{expected_label_unit}'"
    );
    Ok(())
}

pub fn verify_reloaded_listing_lines(cap: &DedicatedBackplotTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.reloaded_raw_lines
            .iter()
            .any(|l| l.contains("RELOADED_DISK_MARKER_LINE")),
        "reloaded backplot listing missing updated disk content: {:?}",
        cap.reloaded_raw_lines
    );
    Ok(())
}

pub fn verify_reloaded_program_reverified(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.generation_after_reload > cap.generation_before_reload,
        "expected Reload from Disk to re-verify program ({} -> {})",
        cap.generation_before_reload,
        cap.generation_after_reload
    );
    Ok(())
}

pub fn verify_backplot_shortcut_state(
    cap: &DedicatedBackplotTabsCapture,
    action: BackplotShortcutActionParam,
) -> Result<(), StepError> {
    match action {
        BackplotShortcutActionParam::SpaceTogglePlayback => {
            ensure_step!(
                !cap.playing_before_space && cap.playing_after_space,
                "expected Space shortcut to start playback (before={}, after={})",
                cap.playing_before_space,
                cap.playing_after_space
            );
        }
        BackplotShortcutActionParam::EscapeClearSearch => {
            ensure_step!(
                !cap.search_before_escape.is_empty() && cap.search_after_escape.is_empty(),
                "expected Escape shortcut to clear listing search ('{}' -> '{}')",
                cap.search_before_escape,
                cap.search_after_escape
            );
        }
    }
    Ok(())
}

pub fn verify_exported_json_exists(cap: &DedicatedBackplotTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.exported_json_path.is_some() && cap.exported_json_exists,
        "expected exported verification report JSON file to exist on disk"
    );
    Ok(())
}

pub fn verify_exported_json_diag_count_matches(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.exported_json_exists && cap.exported_json_diag_count == cap.active_backplot_diag_count,
        "exported JSON diagnostic count ({}) does not match active diagnostics ({})",
        cap.exported_json_diag_count,
        cap.active_backplot_diag_count
    );
    Ok(())
}

pub fn verify_open_recent_includes_gcode(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    let expected = require_state!(cap.sample_gcode_path.as_ref());
    ensure_step!(
        cap.recent_files
            .iter()
            .any(|p| chip_gui::prefs::recent_paths_match(p, expected)),
        "expected Open Recent list {:?} to contain '{}'",
        cap.recent_files,
        expected.display()
    );
    Ok(())
}

pub fn verify_backplot_layout_drift_within_1px(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.tab_bar_drift_px <= 1.0 && cap.workspace_drift_px <= 1.0,
        "dedicated backplot layout drifted beyond 1 px (tab_bar={:.2} px, workspace={:.2} px)",
        cap.tab_bar_drift_px,
        cap.workspace_drift_px
    );
    Ok(())
}

pub fn verify_backplot_zero_missing_glyphs(
    cap: &DedicatedBackplotTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.missing_glyph_count == 0,
        "dedicated backplot workspace rendered {} missing/exotic glyph(s)",
        cap.missing_glyph_count
    );
    Ok(())
}
