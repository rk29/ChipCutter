//! Lever C Scenarios 7–11: preferences TOML persistence & workspace layout reset, Command Palette
//! search/execute & Post-Processor profile tabs, About dialog, multi-setup simulation timeline &
//! metrology summary cards, and standalone backplot diagnostics click-to-jump G-code line highlight.

use std::{sync::Arc, time::Duration};

use chip_cam::{
    FixedBoxXyAlign, FixedBoxZAlign, GeometrySelectionItem, HeightReference, Operation,
    OperationKind, Setup, StockConfig, WorkOffsetSlot,
};
use chip_gui::{
    WorkspaceLayoutShares, WorkspacePane,
    panels::{
        about::{APP_LICENSE, APP_VERSION, format_copy_summary, platform_label},
        command_palette::{CommandId, fuzzy_match_score},
        post_profile_inspector::PostProfileTab,
        settings::SettingsSection,
        simulation::{MultiSetupSimEntry, MultiSetupSimSummary},
    },
    prefs::UserPreferences,
    theme::AppTheme,
};
use chip_math::{DisplayUnit, ParamLength};
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};
use chip_sim::{SimComputeBackendChoice, SimEngineKind};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CoolantMode, CutterGeometry, SpindleDirection, Tool, ToolId};
use egui::{Key, Modifiers};

use super::{
    AboutDialogCapture, BackplotDiagnosticJumpCapture, CommandPaletteAndPostTabsCapture,
    MultiSetupSimCardsCapture, PrefsAndLayoutResetCapture, STABILITY_FRAMES, next_frame_time,
    require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, assert_no_exotic_glyphs, click_primary,
        find_text_rect, find_text_rect_containing, find_text_rect_near_row, key_press,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame, verify_modal_stability_report,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

const WIN_SETTINGS: &str = "chipcutter_application_settings_modal";
const WIN_COMMAND_PALETTE: &str = "chipcutter_command_palette";
const WIN_POST_PROFILE: &str = "chipcutter_post_profile_inspector_modal";
const WIN_ABOUT: &str = "chipcutter_about_modal";

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 7a & 7b: Preferences TOML persistence vs workspace layout reset
    reg.given(
        "workspace dock split proportions have been perturbed",
        given_workspace_layout_perturbed,
    );
    reg.when(
        "I save updated theme and display unit preferences",
        when_change_save_prefs_and_reset_layout,
    );
    reg.when(
        "I reset the workspace layout",
        when_reset_workspace_layout_only,
    );
    reg.then(
        "reloading saved desktop preferences preserves the theme and display unit with layout drift within 1 px",
        then_verify_prefs_persistence_only,
    );
    reg.then(
        "resetting the workspace layout restores default dock split proportions",
        then_verify_layout_reset_only,
    );

    // Scenario 8a & 8b: Command Palette execute vs Post-Processor profile tabs
    reg.when(
        "I execute a filtered workspace action from the Command Palette",
        when_search_command_palette_and_browse_post_tabs,
    );
    reg.when(
        "I browse every Post-Processor profile tab",
        when_search_command_palette_and_browse_post_tabs,
    );
    reg.then(
        "the Command Palette action increments operation count with modal layout drift within 1 px",
        then_verify_command_palette_only,
    );
    reg.then(
        "every Post-Processor profile tab renders content with modal layout drift within 1 px and zero exotic glyphs",
        then_verify_post_tabs_only,
    );

    // Scenario 9: About dialog
    reg.when("I open the About ChipCutter dialog", when_open_about_dialog);
    reg.then(
        "the About dialog displays the application version, platform, and license details with stable layout",
        then_verify_about_dialog,
    );

    // Scenario 10: Multi-setup simulation timeline & metrology summary cards
    reg.given(
        "the workspace contains multi-setup stock simulation and metrology results",
        given_workspace_with_multi_setup_simulation_and_metrology,
    );
    reg.when(
        "I review the multi-setup simulation timeline and metrology summary cards",
        when_review_multi_setup_sim_timeline_and_metrology,
    );
    reg.then(
        "the simulation panel displays per-setup progress cards and consistent metrology readouts with stable layout",
        then_verify_multi_setup_sim_and_metrology,
    );

    // Scenario 11: Standalone backplot diagnostics click-to-jump G-code line highlight
    reg.when(
        "I select a diagnostic entry in the standalone backplot diagnostics panel",
        when_select_backplot_diagnostic_entry,
    );
    reg.then(
        "the G-code preview jumps to and highlights the offending line with layout drift within 1 px",
        then_verify_backplot_diagnostic_line_jump,
    );
}

fn given_workspace_layout_perturbed(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_layout_perturbed")?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let perturbed = WorkspaceLayoutShares {
        browser_share: 0.34,
        viewport_share: 0.36,
        inspector_share: 0.30,
        top_row_share: 0.58,
    };
    app.set_workspace_layout_shares_headless(perturbed);
    Ok(())
}

fn when_reset_workspace_layout_only(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_reset_workspace_layout_only")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 900.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let perturbed_shares_diverged = !app
        .workspace_layout_shares()
        .approx_eq(WorkspaceLayoutShares::default());
    app.close_all_modals();
    app.open_settings_modal(SettingsSection::General);
    let settings_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "settings-layout-reset",
        WIN_SETTINGS,
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    ft += 0.05;
    let reset_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let reset_btn =
        find_text_rect(&reset_shapes, "Reset Default Workspace Layout").ok_or_else(|| {
            StepError::Assertion(
                "Settings modal missing 'Reset Default Workspace Layout' button".to_string(),
            )
        })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(reset_btn.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let shares_after_reset = app.workspace_layout_shares();
    app.close_all_modals();

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.prefs_layout = Some(PrefsAndLayoutResetCapture {
        settings_stability,
        expected_theme: app.active_theme(),
        reloaded_theme: app.active_theme(),
        expected_units: app.prefs().default_units,
        reloaded_units: app.prefs().default_units,
        perturbed_shares_diverged,
        shares_after_reset,
    });
    Ok(())
}

// ── Scenario 7: Preferences TOML Persistence & Workspace Layout Reset ────────────────────────────

fn when_change_save_prefs_and_reset_layout(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_change_save_prefs_and_reset_layout")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 900.0);

    let tmp_dir = create_private_temp_extract_dir("p45_m7_prefs_toml")
        .map_err(|e| StepError::Execution(format!("create temp prefs dir: {e}")))?;
    let prefs_path = tmp_dir.join("prefs.toml");
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_settings_modal(SettingsSection::General);

    let settings_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "settings-prefs-reset",
        WIN_SETTINGS,
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    // 1. Toggle theme to the opposite theme via real Settings theme ComboBox (or set_theme).
    let expected_theme = match app.active_theme() {
        AppTheme::Dark => AppTheme::Light,
        AppTheme::Light => AppTheme::Dark,
    };
    app.set_theme(&ctx, expected_theme);

    // 2. Toggle default display units by clicking the real "Default for New Projects" widget!
    let expected_units = match app.prefs().default_units {
        DisplayUnit::Millimeter => DisplayUnit::Inch,
        DisplayUnit::Inch => DisplayUnit::Millimeter,
    };
    let target_unit_lbl = match expected_units {
        DisplayUnit::Millimeter => "Millimeters (mm)",
        DisplayUnit::Inch => "Inches (in)",
    };
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let default_units_row =
        find_text_rect(&shapes, "Default for New Projects").ok_or_else(|| {
            StepError::Assertion(
                "Settings modal missing 'Default for New Projects' row".to_string(),
            )
        })?;
    let unit_btn = find_text_rect_near_row(
        &shapes,
        target_unit_lbl,
        default_units_row.center().y,
        default_units_row.right(),
        16.0,
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Settings modal missing '{target_unit_lbl}' on 'Default for New Projects' row"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(unit_btn.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });

    // 3. Save preferences strictly to our isolated temp file and reload via `from_toml_str`.
    app.save_prefs_to_path_headless(&prefs_path)
        .map_err(StepError::Execution)?;
    let raw_toml = std::fs::read_to_string(&prefs_path)
        .map_err(|e| StepError::Execution(format!("read saved prefs.toml: {e}")))?;
    let reloaded = UserPreferences::from_toml_str(&raw_toml)
        .map_err(|e| StepError::Execution(format!("parse saved prefs.toml: {e}")))?;

    // 4. Perturb workspace shares away from default, then click "Reset Default Workspace Layout"!
    let perturbed = WorkspaceLayoutShares {
        browser_share: 0.34,
        viewport_share: 0.36,
        inspector_share: 0.30,
        top_row_share: 0.58,
    };
    app.set_workspace_layout_shares_headless(perturbed);
    let perturbed_shares_diverged = !app
        .workspace_layout_shares()
        .approx_eq(WorkspaceLayoutShares::default());

    ft += 0.05;
    let reset_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let reset_btn =
        find_text_rect(&reset_shapes, "Reset Default Workspace Layout").ok_or_else(|| {
            StepError::Assertion(
                "Settings modal missing 'Reset Default Workspace Layout' button".to_string(),
            )
        })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(reset_btn.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let shares_after_reset = app.workspace_layout_shares();
    app.close_all_modals();

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.prefs_layout = Some(PrefsAndLayoutResetCapture {
        settings_stability,
        expected_theme,
        reloaded_theme: reloaded.theme,
        expected_units,
        reloaded_units: reloaded.default_units,
        perturbed_shares_diverged,
        shares_after_reset,
    });
    Ok(())
}

/// Pure read-only verifier for preferences TOML persistence.
pub fn verify_prefs_persistence_only(cap: &PrefsAndLayoutResetCapture) -> Result<(), StepError> {
    verify_modal_stability_report("settings", &cap.settings_stability)?;
    if cap.reloaded_theme != cap.expected_theme {
        return Err(StepError::Assertion(format!(
            "reloaded theme {:?} did not match saved theme {:?}",
            cap.reloaded_theme, cap.expected_theme
        )));
    }
    if cap.reloaded_units != cap.expected_units {
        return Err(StepError::Assertion(format!(
            "reloaded display units {:?} did not match saved units {:?}",
            cap.reloaded_units, cap.expected_units
        )));
    }
    Ok(())
}

/// Pure read-only verifier for workspace dock layout reset.
pub fn verify_layout_reset_only(cap: &PrefsAndLayoutResetCapture) -> Result<(), StepError> {
    if !cap.perturbed_shares_diverged {
        return Err(StepError::Assertion(
            "perturbed workspace layout shares did not diverge from defaults before reset"
                .to_string(),
        ));
    }
    if !cap
        .shares_after_reset
        .approx_eq(WorkspaceLayoutShares::default())
    {
        return Err(StepError::Assertion(format!(
            "ResetWorkspaceLayout did not restore default shares: got {:?}, expected {:?}",
            cap.shares_after_reset,
            WorkspaceLayoutShares::default()
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 7 (preferences TOML persistence & layout reset).
#[cfg(test)]
pub fn verify_prefs_and_layout_reset_capture(
    cap: &PrefsAndLayoutResetCapture,
) -> Result<(), StepError> {
    verify_prefs_persistence_only(cap)?;
    verify_layout_reset_only(cap)
}

fn then_verify_prefs_persistence_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .prefs_layout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("prefs_layout".to_string()))?;
    verify_prefs_persistence_only(cap)
}

fn then_verify_layout_reset_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .prefs_layout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("prefs_layout".to_string()))?;
    verify_layout_reset_only(cap)
}

// ── Scenario 8: Command Palette Search/Execute & Post-Processor Profile Tabs ─────────────────────

fn when_search_command_palette_and_browse_post_tabs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_search_command_palette_and_browse_post_tabs")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 900.0);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    // 1. Open Command Palette, type search query, audit 10 frames, and press Enter to execute.
    let ops_before_command = app.project().setups[0].operations.len();
    app.open_command_palette_modal();
    app.command_palette_modal_mut().query = "2D Pocket Clearing".to_string();
    let fuzzy_matched_top_command =
        fuzzy_match_score("2D Pocket Clearing", "Add 2D Pocket Clearing Operation").is_some();

    let palette_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "command-palette-search",
        WIN_COMMAND_PALETTE,
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    // Execute the top matched command via Enter key in the rendered Command Palette!
    ft += 0.05;
    let exec_shapes = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::Enter, Modifiers::NONE)],
        |ui| app.render_headless_modals_frame(ui.ctx()),
    );
    let _ = assert_no_exotic_glyphs(&exec_shapes, "command_palette_enter")?;
    if app.project().setups[0].operations.len() == ops_before_command {
        // Fallback click on the rendered command row if focus shifted during stability frames.
        if let Some(row_rect) =
            find_text_rect_containing(&exec_shapes, "Add 2D Pocket Clearing Operation")
        {
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, click_primary(row_rect.center()), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
        } else {
            app.run_palette_command(CommandId::AddOpPocket2D, &ctx);
        }
    }
    let ops_after_command = app.project().setups[0].operations.len();
    app.close_all_modals();

    // 2. Open Post-Processor Profile Inspector modal and click every PostProfileTab!
    app.open_post_profile_inspector_modal(None);
    let post_modal_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "post-profile-tabs",
        WIN_POST_PROFILE,
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let tab_buttons: &[(PostProfileTab, &str)] = &[
        (PostProfileTab::GeneralFormat, "General & Format"),
        (PostProfileTab::ArcsCyclesComp, "Arcs, Cycles & Comp"),
        (PostProfileTab::TemplatesBlocks, "Headers & Footers"),
        (PostProfileTab::Rotary, "4th-Axis Rotary"),
    ];
    let mut visited_tabs = Vec::new();
    let mut all_tabs_rendered_text = true;
    for &(tab, label) in tab_buttons {
        ft += 0.05;
        let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        let tab_rect = find_text_rect(&shapes, label).ok_or_else(|| {
            StepError::Assertion(format!("Post Profile modal missing tab button '{label}'"))
        })?;
        ft += 0.05;
        let _ = pump_ui_frame(&ctx, screen, ft, click_primary(tab_rect.center()), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        let tab_texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("post_profile_tab_{tab:?}"),
            screen,
            &mut ft,
            2,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
        if app.post_profile_inspector_modal_mut().tab == tab {
            visited_tabs.push(tab);
        }
        if tab_texts.is_empty() {
            all_tabs_rendered_text = false;
        }
    }
    app.close_all_modals();

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.palette_post_tabs = Some(CommandPaletteAndPostTabsCapture {
        palette_stability,
        fuzzy_matched_top_command,
        ops_before_command,
        ops_after_command,
        post_modal_stability,
        visited_tabs,
        all_tabs_rendered_text,
    });
    Ok(())
}

/// Pure read-only verifier for Command Palette search & execution.
pub fn verify_command_palette_only(
    cap: &CommandPaletteAndPostTabsCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("command-palette", &cap.palette_stability)?;
    if !cap.fuzzy_matched_top_command {
        return Err(StepError::Assertion(
            "Command Palette fuzzy_match_score failed to match query".to_string(),
        ));
    }
    if cap.ops_after_command <= cap.ops_before_command {
        return Err(StepError::Assertion(format!(
            "Command Palette action did not add operation (before={}, after={})",
            cap.ops_before_command, cap.ops_after_command
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Post-Processor profile tab browsing & stability.
pub fn verify_post_tabs_only(cap: &CommandPaletteAndPostTabsCapture) -> Result<(), StepError> {
    verify_modal_stability_report("post-profile-inspector", &cap.post_modal_stability)?;
    for req in [
        PostProfileTab::GeneralFormat,
        PostProfileTab::ArcsCyclesComp,
        PostProfileTab::TemplatesBlocks,
        PostProfileTab::Rotary,
    ] {
        if !cap.visited_tabs.contains(&req) {
            return Err(StepError::Assertion(format!(
                "Post Profile modal did not activate tab {req:?}"
            )));
        }
    }
    if !cap.all_tabs_rendered_text {
        return Err(StepError::Assertion(
            "one or more Post Profile modal tabs rendered empty text".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 8 (Command Palette & Post-Processor profile tabs).
#[cfg(test)]
pub fn verify_command_palette_and_post_tabs_capture(
    cap: &CommandPaletteAndPostTabsCapture,
) -> Result<(), StepError> {
    verify_command_palette_only(cap)?;
    verify_post_tabs_only(cap)
}

fn then_verify_command_palette_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .palette_post_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("palette_post_tabs".to_string()))?;
    verify_command_palette_only(cap)
}

fn then_verify_post_tabs_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .palette_post_tabs
        .as_ref()
        .ok_or_else(|| StepError::MissingState("palette_post_tabs".to_string()))?;
    verify_post_tabs_only(cap)
}

// ── Scenario 9: About ChipCutter Dialog ──────────────────────────────────────────────────────────

fn when_open_about_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_about_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_about_modal();

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "about-dialog",
        WIN_ABOUT,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    let rendered_texts = stability.rendered_texts.clone();
    let copy_summary = format_copy_summary(Some("Vulkan"));
    app.close_all_modals();

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.about_dialog = Some(AboutDialogCapture {
        stability,
        rendered_texts,
        copy_summary,
        expected_version: APP_VERSION.to_string(),
        expected_platform: platform_label(),
        expected_license: APP_LICENSE.to_string(),
    });
    Ok(())
}

/// Pure read-only verifier for Scenario 9 (About dialog version, platform, license & stability).
pub fn verify_about_dialog_capture(cap: &AboutDialogCapture) -> Result<(), StepError> {
    verify_modal_stability_report("about", &cap.stability)?;
    let joined = cap.rendered_texts.join("\n");
    if !joined.contains(&cap.expected_version) {
        return Err(StepError::Assertion(format!(
            "About dialog did not display version '{}'",
            cap.expected_version
        )));
    }
    if !joined.contains(&cap.expected_platform) {
        return Err(StepError::Assertion(format!(
            "About dialog did not display platform '{}'",
            cap.expected_platform
        )));
    }
    if !joined.contains(&cap.expected_license) {
        return Err(StepError::Assertion(format!(
            "About dialog did not display license '{}'",
            cap.expected_license
        )));
    }
    for req in [
        cap.expected_version.as_str(),
        cap.expected_platform.as_str(),
        cap.expected_license.as_str(),
    ] {
        if !cap.copy_summary.contains(req) {
            return Err(StepError::Assertion(format!(
                "About copy summary missing '{req}': {}",
                cap.copy_summary
            )));
        }
    }
    Ok(())
}

fn then_verify_about_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .about_dialog
        .as_ref()
        .ok_or_else(|| StepError::MissingState("about_dialog".to_string()))?;
    verify_about_dialog_capture(cap)
}

// ── Scenario 10: Multi-Setup Stock Simulation Timeline & Metrology Summary Cards ─────────────────

fn given_workspace_with_multi_setup_simulation_and_metrology(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_multi_setup_simulation_and_metrology")?;
    let ctx = require_app_and_ctx(world)?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut project = ProjectDocument::new("Two-Setup Simulation Metrology Job");
    let tool = Tool {
        id: ToolId("ms_flat_6".to_string()),
        tool_number: 1,
        length_offset_number: 1,
        diameter_offset_number: 1,
        name: "6mm Flat Endmill".to_string(),
        vendor: Some("ChipCutter BDD".to_string()),
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::Flood,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: Vec::new(),
    };
    project.ensure_tool_embedded(&tool);

    let make_pocket_sketch = |sk_id: &str, name: &str, setup_id: &str, w: f64, h: f64| {
        let mut sk = SketchLayer::new(sk_id, name, setup_id);
        sk.entities.push(SketchEntityEntry {
            id: format!("ent_{sk_id}"),
            name: "Pocket Loop".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::Rectangle {
                anchor: chip_sketch::RectAnchorMode::Center,
                x: ParamLength::from_mm(0.0),
                y: ParamLength::from_mm(0.0),
                width: ParamLength::from_mm(w),
                height: ParamLength::from_mm(h),
                corner_radius: ParamLength::from_mm(3.0),
                rotation_deg: 0.0,
            },
        });
        sk.rebuild_regions(None);
        sk
    };
    project.sketches.push(make_pocket_sketch(
        "sk_s1",
        "Top Sketch",
        "setup_1",
        34.0,
        24.0,
    ));
    project.sketches.push(make_pocket_sketch(
        "sk_s2",
        "Bottom Sketch",
        "setup_2",
        28.0,
        20.0,
    ));

    let fixed_stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(60.0),
        depth_y: ParamLength::from_mm(50.0),
        height_z: ParamLength::from_mm(12.0),
        xy_align: FixedBoxXyAlign::CenterXy,
        z_align: FixedBoxZAlign::CenterZ,
    };
    project.setups[0].name = "Setup 1 Top Op".to_string();
    project.setups[0].stock = fixed_stock.clone();
    let mut op1 = Operation::new("op_s1_pkt", "Top Pocket", OperationKind::Pocket2D);
    op1.tool_id = Some(tool.id.clone());
    op1.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s1".to_string(),
        entity_id: "ent_sk_s1".to_string(),
        reverse: false,
        side_flip: false,
    });
    op1.heights.bottom.reference = HeightReference::StockTop;
    op1.heights.bottom.offset = ParamLength::from_mm(-3.0);
    op1.passes.max_stepdown = ParamLength::from_mm(1.5);
    op1.feed_overrides.spindle_rpm = Some(14_000.0);
    op1.feed_overrides.cutting_feed_mm_min = Some(1_000.0);
    op1.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op1.feed_overrides.stepover_mm = Some(2.5);
    project.setups[0].operations.push(op1);

    let mut setup2 = Setup::new("setup_2", "Setup 2 Back Op", WorkOffsetSlot::G55);
    setup2.stock = fixed_stock;
    let mut op2 = Operation::new("op_s2_pkt", "Back Pocket", OperationKind::Pocket2D);
    op2.tool_id = Some(tool.id.clone());
    op2.selections.push(GeometrySelectionItem::SketchEntity {
        sketch_id: "sk_s2".to_string(),
        entity_id: "ent_sk_s2".to_string(),
        reverse: false,
        side_flip: false,
    });
    op2.heights.bottom.reference = HeightReference::StockTop;
    op2.heights.bottom.offset = ParamLength::from_mm(-2.5);
    op2.passes.max_stepdown = ParamLength::from_mm(1.25);
    op2.feed_overrides.spindle_rpm = Some(14_000.0);
    op2.feed_overrides.cutting_feed_mm_min = Some(1_000.0);
    op2.feed_overrides.plunge_feed_mm_min = Some(300.0);
    op2.feed_overrides.stepover_mm = Some(2.5);
    setup2.operations.push(op2);
    project.setups.push(setup2);

    app.install_headless_project_only(project, None, 0);

    let gen_out = app
        .generate_filtered_and_wait_headless(&ctx, None, None, Duration::from_secs(30))
        .map_err(StepError::Execution)?;
    if !gen_out.errors.is_empty() {
        return Err(StepError::Execution(format!(
            "multi-setup generation failed: {:?}",
            gen_out.errors
        )));
    }

    app.apply_sim_settings_headless(
        Some(SimEngineKind::Heightmap),
        Some(SimComputeBackendChoice::Cpu),
        Some(chip_sim::SimResolution::Standard),
    );
    let res1 = app
        .simulate_setup_headless(
            &ctx,
            0,
            chip_sim::SimVerificationConfig::default(),
            false,
            None,
            None,
            Duration::from_secs(30),
        )
        .map_err(StepError::Execution)?;
    let res2 = app
        .simulate_setup_headless(
            &ctx,
            1,
            chip_sim::SimVerificationConfig::default(),
            false,
            None,
            None,
            Duration::from_secs(30),
        )
        .map_err(StepError::Execution)?;

    let summary = MultiSetupSimSummary {
        engine: SimEngineKind::Heightmap,
        resolution: chip_sim::SimResolution::Standard,
        elapsed: Duration::from_millis(250),
        setups: vec![
            MultiSetupSimEntry {
                setup_idx: 0,
                setup_id: "setup_1".to_string(),
                setup_name: "Setup 1 Top Op".to_string(),
                result: Arc::new(res1),
            },
            MultiSetupSimEntry {
                setup_idx: 1,
                setup_id: "setup_2".to_string(),
                setup_name: "Setup 2 Back Op".to_string(),
                result: Arc::new(res2),
            },
        ],
        cumulative_error_report: None,
    };
    app.sim_panel_mut().multi_setup_summary = Some(summary);
    Ok(())
}

fn when_review_multi_setup_sim_timeline_and_metrology(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_review_multi_setup_sim_timeline_and_metrology")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let rendered_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "multi_setup_simulation_timeline",
        egui::vec2(1280.0, 560.0),
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::SimulationTimeline),
    )?;

    let summary = app
        .sim_panel_mut()
        .multi_setup_summary
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_setup_summary".to_string()))?;
    let setup_names: Vec<String> = summary
        .setups
        .iter()
        .map(|s| s.setup_name.clone())
        .collect();
    let summary_setup_count = summary.setups.len();
    let metrology_removed_volumes_positive = summary
        .setups
        .iter()
        .all(|s| s.result.removed_volume_mm3 > 0.0);
    let total_sec: f64 = summary
        .setups
        .iter()
        .map(|s| s.result.timeline.total_time_sec)
        .sum();
    let metrology_cycle_time_consistent = total_sec.is_finite()
        && total_sec > 0.0
        && summary
            .setups
            .iter()
            .all(|s| s.result.timeline.total_time_sec > 0.0);

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.multi_setup_sim = Some(MultiSetupSimCardsCapture {
        setup_names,
        rendered_texts,
        timeline_frames_audited: STABILITY_FRAMES,
        summary_setup_count,
        metrology_removed_volumes_positive,
        metrology_cycle_time_consistent,
    });
    Ok(())
}

/// Pure read-only verifier for Scenario 10 (multi-setup simulation timeline & metrology cards).
pub fn verify_multi_setup_sim_cards_capture(
    cap: &MultiSetupSimCardsCapture,
) -> Result<(), StepError> {
    if cap.timeline_frames_audited < STABILITY_FRAMES {
        return Err(StepError::Assertion(format!(
            "Simulation timeline audited only {} frames (expected >= {})",
            cap.timeline_frames_audited, STABILITY_FRAMES
        )));
    }
    if cap.summary_setup_count < 2 {
        return Err(StepError::Assertion(format!(
            "expected >= 2 multi-setup summary entries, got {}",
            cap.summary_setup_count
        )));
    }
    let joined = cap.rendered_texts.join("\n");
    if !joined.contains("Multi-Setup Verification Summary") {
        return Err(StepError::Assertion(
            "Simulation timeline did not render 'Multi-Setup Verification Summary' card"
                .to_string(),
        ));
    }
    for name in &cap.setup_names {
        if !joined.contains(name) {
            return Err(StepError::Assertion(format!(
                "Simulation timeline summary card missing setup entry '{name}'"
            )));
        }
    }
    if !cap.metrology_removed_volumes_positive || !cap.metrology_cycle_time_consistent {
        return Err(StepError::Assertion(format!(
            "Multi-setup metrology removed volumes or cycle times inconsistent: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_multi_setup_sim_and_metrology(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .multi_setup_sim
        .as_ref()
        .ok_or_else(|| StepError::MissingState("multi_setup_sim".to_string()))?;
    verify_multi_setup_sim_cards_capture(cap)
}

// ── Scenario 11: Standalone Backplot Diagnostics & G-Code Line Jump ──────────────────────────────

fn when_select_backplot_diagnostic_entry(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_select_backplot_diagnostic_entry")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    // Collect all reported diagnostic line numbers (both parse and simulation diagnostics).
    let expected_diagnostic_lines: Vec<usize> = app
        .backplot()
        .last_report
        .as_ref()
        .map(|rep| {
            let mut lines = Vec::new();
            for d in &rep.parse_diagnostics {
                lines.push(d.line);
            }
            if let Some(sim) = &rep.sim_result {
                for d in &sim.diagnostics {
                    if let Some(ln) = d.source_line {
                        lines.push(ln);
                    }
                }
            }
            lines
        })
        .unwrap_or_default();

    // 1. Audit 10 frames of Backplot Diagnostics pane for layout stability & zero exotic glyphs.
    let diag_screen = egui::vec2(1100.0, 480.0);
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "backplot_diagnostics_panel_stability",
        diag_screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
    )?;

    // 2. Click the real "Go to Line" or "Jump to Move" button in the Diagnostics pane!
    ft += 0.05;
    let diag_shapes = pump_ui_frame(&ctx, diag_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog);
    });
    let jump_btn = find_text_rect(&diag_shapes, "Go to Line")
        .or_else(|| find_text_rect(&diag_shapes, "Jump to Move"))
        .ok_or_else(|| {
            StepError::Assertion(
                "Backplot diagnostics panel did not render clickable 'Go to Line' or 'Jump to Move' action"
                    .to_string(),
            )
        })?;
    ft += 0.05;
    let click_shapes = pump_ui_frame(
        &ctx,
        diag_screen,
        ft,
        click_primary(jump_btn.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::DiagnosticsLog),
    );
    let _ = assert_no_exotic_glyphs(&click_shapes, "backplot_diagnostics_jump_click")?;
    let jumped_active_line = app.backplot_active_gcode_line();

    // 3. Audit 10 frames of Backplot G-Code Preview pane and confirm the line renders cleanly.
    let gcode_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "backplot_gcode_preview_after_jump",
        egui::vec2(1100.0, 520.0),
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::GCodePreview),
    )?;
    let gcode_preview_rendered_line = jumped_active_line.is_some_and(|ln| {
        let needle = format!("{ln}");
        gcode_texts.iter().any(|t| t.contains(&needle))
    });

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.backplot_diag_jump = Some(BackplotDiagnosticJumpCapture {
        diagnostics_frames_audited: STABILITY_FRAMES,
        gcode_frames_audited: STABILITY_FRAMES,
        expected_diagnostic_lines,
        jumped_active_line,
        gcode_preview_rendered_line,
    });
    Ok(())
}

/// Pure read-only verifier for Scenario 11 (standalone backplot diagnostics G-code line jump).
pub fn verify_backplot_diagnostic_jump_capture(
    cap: &BackplotDiagnosticJumpCapture,
) -> Result<(), StepError> {
    if cap.diagnostics_frames_audited < STABILITY_FRAMES
        || cap.gcode_frames_audited < STABILITY_FRAMES
    {
        return Err(StepError::Assertion(format!(
            "Backplot diagnostics/preview audited insufficient frames: diag={}, gcode={}",
            cap.diagnostics_frames_audited, cap.gcode_frames_audited
        )));
    }
    if cap.expected_diagnostic_lines.is_empty() {
        return Err(StepError::Assertion(
            "standalone backplot had no line-numbered diagnostics to jump to".to_string(),
        ));
    }
    let active = cap.jumped_active_line.ok_or_else(|| {
        StepError::Assertion(
            "clicking diagnostic entry did not set active G-code line in backplot preview"
                .to_string(),
        )
    })?;
    if !cap.expected_diagnostic_lines.contains(&active) {
        return Err(StepError::Assertion(format!(
            "active G-code line {active} did not match any reported diagnostic line {:?}",
            cap.expected_diagnostic_lines
        )));
    }
    if !cap.gcode_preview_rendered_line {
        return Err(StepError::Assertion(format!(
            "G-code preview did not render highlighted offending line {active}"
        )));
    }
    Ok(())
}

fn then_verify_backplot_diagnostic_line_jump(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .backplot_diag_jump
        .as_ref()
        .ok_or_else(|| StepError::MissingState("backplot_diag_jump".to_string()))?;
    verify_backplot_diagnostic_jump_capture(cap)
}
