//! BDD step bindings and pure read-only verifiers for
//! `behavior/gui/machine_and_post_editor_tabs.feature` (`p64-m2`).
//!
//! Drives real `egui` document tab widgets, copy-on-write built-in auto-forking, portable file
//! open/save, unified dirty-close prompts, per-tab Undo, Preamble/Postamble editing & reset,
//! bounded post-switch divergence modals, zero-ambiguity source selectors, and multi-kind tab bar
//! layout stability across Light & Dark themes.

use std::path::PathBuf;

use chip_gui::{
    app::{
        ChipCutterApp, PROJECT_TAB_BAR_PANEL_ID, TabKind,
        machine_post_tabs::{PostRefSourceMode, is_machine_file_path, is_post_file_path},
    },
    panels::machine_manager::BUILTIN_AUTO_FORK_BANNER,
    theme::AppTheme,
};
use chip_machines::{
    MachineDefinition, builtin_generic_machine, clone_machine_definition, export_machine_to_path,
};
use chip_post::{
    PostProfile, PostProfileSource, builtin_post_profiles, clone_post_profile,
    export_post_profile_to_path,
};
use chip_project::{TempExtractGuard, create_private_temp_extract_dir};
use egui::{Event, Key, Modifiers};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, assert_workspace_tab_stability_and_ascii_glyphs, click_primary,
        find_text_rect, find_text_rect_containing, find_text_rect_near_row, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    steps::params::{
        DirtyTabCloseChoice, PostDivergenceModalAction, PostRefSourceModeParam, ProfileDocTabKind,
        WorkspaceDocTabKind, WorkspaceThemeKind,
    },
    world::BddWorld,
};

const EDITOR_SCREEN: egui::Vec2 = egui::vec2(1280.0, 2000.0);
const TAB_BAR_SCREEN: egui::Vec2 = egui::vec2(1280.0, 900.0);

/// Consolidated read-only capture for all `machine_and_post_editor_tabs.feature` scenarios.
#[derive(Debug, Clone, Default)]
pub struct MachinePostTabsCapture {
    pub frame_time: f64,
    pub active_kind: Option<TabKind>,
    pub tab_bar_texts: Vec<String>,
    pub rendered_texts: Vec<String>,
    pub banner_visible: bool,
    pub sidebar_open_before_toggle: bool,
    pub sidebar_collapsed_after_toggle: bool,
    pub sidebar_expanded_after_toggle: bool,
    pub original_builtin_id: String,
    pub original_builtin_still_readonly: bool,
    pub original_builtin_unmodified: bool,
    pub forked_id: String,
    pub tab_is_builtin: bool,
    pub tab_is_dirty: bool,
    pub edited_param_changed: bool,
    pub saved_portable_path: Option<PathBuf>,
    pub saved_file_exists_with_edit: bool,
    pub loaded_portable_id: String,
    pub loaded_tab_matches_portable: bool,
    pub dirty_indicator_visible: bool,
    pub close_prompt_opened: bool,
    pub tab_still_open_after_close: bool,
    pub pending_close_cleared: bool,
    pub undo_prior_toolsetter: bool,
    pub undo_edited_toolsetter: bool,
    pub undo_reverted_toolsetter: bool,
    pub preamble_badge_custom: bool,
    pub preamble_badge_inherited: bool,
    pub preamble_matches_post_default: bool,
    pub postamble_matches_post_default: bool,
    pub divergence_modal_opened: bool,
    pub divergence_modal_closed_after: bool,
    pub post_id_after_switch: String,
    pub has_custom_override_after_switch: bool,
    pub source_badge_text: String,
    pub serialized_toml: String,
    pub tab_bar_has_m_badge: bool,
    pub tab_bar_has_p_badge: bool,
    pub tab_bar_height_drift_px: f32,
    pub tab_bar_exotic_glyph_count: usize,
}

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 1 & 2: Built-in open, banner, sidebar, and Copy-on-Write auto-fork
    reg.given_param(
        "a built-in {kind:ProfileDocTabKind} preset is open in a workspace document tab",
        given_builtin_preset_open_in_tab,
    );
    reg.when_param(
        "I open a built-in {kind:ProfileDocTabKind} preset into a workspace document tab",
        when_open_builtin_preset_in_tab,
    );
    reg.then_param(
        "the active workspace tab has the {kind:WorkspaceDocTabKind} document kind badge",
        |w, k| match k {
            WorkspaceDocTabKind::MachineDefinition => verify_active_tab_kind_badge(
                &w.gui_state.machine_post_tabs,
                ProfileDocTabKind::MachineDefinition,
            ),
            WorkspaceDocTabKind::PostProcessor => verify_active_tab_kind_badge(
                &w.gui_state.machine_post_tabs,
                ProfileDocTabKind::PostProcessor,
            ),
            WorkspaceDocTabKind::GCodeBackplot => {
                super::dedicated_backplot_tabs::verify_active_backplot_tab_badge(
                    &w.gui_state.dedicated_backplot_tabs,
                )
            }
        },
    );
    reg.then(
        "the active document tab displays the read-only built-in auto-fork banner",
        |w| verify_builtin_autofork_banner(&w.gui_state.machine_post_tabs),
    );
    reg.then_param(
        "the collapsible preset library sidebar is available inside the {kind:ProfileDocTabKind} tab",
        |w, k| verify_collapsible_sidebar_available(&w.gui_state.machine_post_tabs, k),
    );

    reg.when_param(
        "I edit a parameter in the active {kind:ProfileDocTabKind} document tab",
        when_edit_param_in_active_profile_tab,
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} document tab forks into an unsaved custom copy marked dirty",
        |w, k| verify_builtin_forked_dirty_copy(&w.gui_state.machine_post_tabs, k),
    );
    reg.then_param(
        "the original built-in {kind:ProfileDocTabKind} preset remains read-only and unmodified",
        |w, k| verify_original_builtin_unmodified(&w.gui_state.machine_post_tabs, k),
    );

    // Scenario 3 & 4: Portable file save & open
    reg.given_param(
        "an unsaved forked {kind:ProfileDocTabKind} document tab is active",
        given_unsaved_forked_profile_tab_active,
    );
    reg.when_param(
        "I save the active {kind:ProfileDocTabKind} document tab to a portable file path",
        when_save_active_profile_tab_portable,
    );
    reg.then_param(
        "the saved {kind:ProfileDocTabKind} file exists on disk with the edited parameter",
        |w, k| verify_portable_file_saved_with_edit(&w.gui_state.machine_post_tabs, k),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} document tab dirty indicator is cleared",
        |w, k| verify_tab_dirty_cleared(&w.gui_state.machine_post_tabs, k),
    );

    reg.given_param(
        "a saved portable {kind:ProfileDocTabKind} file exists on disk",
        given_saved_portable_profile_file_on_disk,
    );
    reg.when_param(
        "I open the portable {kind:ProfileDocTabKind} file from the desktop workspace",
        when_open_portable_profile_file,
    );
    reg.then_param(
        "the active workspace tab displays the loaded portable {kind:ProfileDocTabKind} document",
        |w, k| verify_loaded_portable_document_tab(&w.gui_state.machine_post_tabs, k),
    );
    reg.then_param(
        "the active {kind:ProfileDocTabKind} document tab has no unsaved dirty indicator",
        |w, k| verify_tab_clean_no_dirty_indicator(&w.gui_state.machine_post_tabs, k),
    );

    // Scenario 5: Unified dirty close prompt
    reg.when_template(
        "I request to close the active {kind:ProfileDocTabKind} document tab and choose {choice:DirtyTabCloseChoice}",
        when_close_dirty_profile_tab_with_choice,
    );
    reg.then_template(
        "the {kind:ProfileDocTabKind} document tab close prompt resolves according to {choice:DirtyTabCloseChoice}",
        |w, args| {
            let kind = args.param::<ProfileDocTabKind>("kind")?;
            let choice = args.param::<DirtyTabCloseChoice>("choice")?;
            verify_dirty_tab_close_resolution(&w.gui_state.machine_post_tabs, kind, choice)
        },
    );

    // Scenario 6: Per-tab Undo inside Machine Definition tab
    reg.given(
        "a custom machine definition document tab has an uncommitted parameter edit",
        given_custom_machine_tab_with_uncommitted_edit,
    );
    reg.then(
        "the active machine definition document tab reverts the parameter to its prior value",
        |w| verify_machine_tab_undo_reverted(&w.gui_state.machine_post_tabs),
    );

    // Scenario 7 & 8: Preamble & Postamble edit + Reset to Post Default
    reg.given(
        "a custom machine definition document tab is active",
        given_custom_machine_tab_active,
    );
    reg.given(
        "a custom machine definition document tab with customized preamble and postamble lines is active",
        given_custom_machine_tab_with_custom_preamble,
    );
    reg.when(
        "I edit the preamble and postamble G-code lines in the active machine definition tab",
        when_edit_preamble_and_postamble_in_machine_tab,
    );
    reg.then(
        "the machine definition tab displays the custom-override preamble badge",
        |w| verify_preamble_custom_badge(&w.gui_state.machine_post_tabs),
    );
    reg.then(
        "the active machine definition document tab is marked dirty",
        |w| verify_machine_tab_marked_dirty(&w.gui_state.machine_post_tabs),
    );
    reg.when(
        "I click Reset to Post Default in the active machine definition tab",
        when_click_reset_to_post_default,
    );
    reg.then(
        "the machine definition tab displays the inherited-from-post preamble badge",
        |w| verify_preamble_inherited_badge(&w.gui_state.machine_post_tabs),
    );
    reg.then(
        "the preamble and postamble editor shows the default post-processor lines",
        |w| verify_preamble_editor_shows_post_defaults(&w.gui_state.machine_post_tabs),
    );

    // Scenario 9: Post-switch divergence modal
    reg.when_param(
        "I switch the default post-processor in the machine tab and choose {action:PostDivergenceModalAction} in the divergence modal",
        when_switch_post_and_resolve_divergence_modal,
    );
    reg.then_param(
        "the machine definition tab post-processor and preamble state match {action:PostDivergenceModalAction}",
        |w, a| verify_divergence_modal_resolution(&w.gui_state.machine_post_tabs, a),
    );

    // Scenario 10: Zero-ambiguity source selector
    reg.when_param(
        "I link the machine tab default post-processor using the {mode:PostRefSourceModeParam} source selector",
        when_select_post_ref_source_mode,
    );
    reg.then_param(
        "the machine definition tab displays the {mode:PostRefSourceModeParam} source badge",
        |w, m| verify_source_selector_badge(&w.gui_state.machine_post_tabs, m),
    );
    reg.then_param(
        "the serialized machine definition emits only the {mode:PostRefSourceModeParam} post-processor key",
        |w, m| verify_serialized_post_key_exclusive(&w.gui_state.machine_post_tabs, m),
    );

    // Scenario 11: Multi-kind tab bar stability & zero exotic glyphs
    reg.given(
        "open machine definition and post-processor document tabs beside a CAM project tab",
        given_multikind_tabs_open,
    );
    reg.when_param(
        "I inspect the multi-kind workspace tab bar in {theme:WorkspaceThemeKind} theme",
        when_inspect_multikind_tab_bar_in_theme,
    );
    reg.then(
        "the workspace tab bar displays distinct M and P document badges with height drift within 1 px",
        |w| verify_multikind_tab_bar_badges_and_drift(&w.gui_state.machine_post_tabs),
    );
    reg.then("the workspace tab bar renders zero missing glyphs", |w| {
        verify_multikind_tab_bar_zero_missing_glyphs(&w.gui_state.machine_post_tabs)
    });
}

// ── Shared Headless Workspace Frame Helpers ──────────────────────────────────────────────────────

fn require_ctx(world: &BddWorld) -> Result<egui::Context, StepError> {
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".to_string()))
}

fn next_ft(world: &mut BddWorld) -> f64 {
    let ft = world.gui_state.machine_post_tabs.frame_time.max(1.0) + 0.05;
    world.gui_state.machine_post_tabs.frame_time = ft;
    ft
}

fn pump_workspace(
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
    let texts = assert_no_exotic_glyphs(&shapes, "machine_post_editor_tabs")?;
    Ok((shapes, texts))
}

fn click_workspace_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    label: &str,
) -> Result<Vec<String>, StepError> {
    let (shapes, _) = pump_workspace(app, ctx, ft, EDITOR_SCREEN, Vec::new())?;
    let rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "workspace frame missing clickable control '{label}'"
            ))
        })?;
    let (_, texts) = pump_workspace(app, ctx, ft, EDITOR_SCREEN, click_primary(rect.center()))?;
    let (_, settled_texts) = pump_workspace(app, ctx, ft, EDITOR_SCREEN, Vec::new())?;
    Ok(if settled_texts.is_empty() {
        texts
    } else {
        settled_texts
    })
}

// ── Scenario 1 & 2 Steps ─────────────────────────────────────────────────────────────────────────

fn when_open_builtin_preset_in_tab(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("when_open_builtin_preset_in_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();

    let builtin_id = match kind {
        ProfileDocTabKind::MachineDefinition => {
            let _ = app.open_machine_editor_tab(Some("desktop_3018_pro"));
            "desktop_3018_pro".to_string()
        }
        ProfileDocTabKind::PostProcessor => {
            let _ = app.open_post_editor_tab(Some("grbl"));
            "grbl".to_string()
        }
    };

    let (_, texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let sidebar_before = match kind {
        ProfileDocTabKind::MachineDefinition => {
            app.active_machine_tab().is_some_and(|t| t.sidebar_open)
        }
        ProfileDocTabKind::PostProcessor => app.active_post_tab().is_some_and(|t| t.sidebar_open),
    };
    let _ = click_workspace_label(app, &ctx, &mut ft, "Hide Library")?;
    let sidebar_after_hide = match kind {
        ProfileDocTabKind::MachineDefinition => {
            app.active_machine_tab().is_some_and(|t| !t.sidebar_open)
        }
        ProfileDocTabKind::PostProcessor => app.active_post_tab().is_some_and(|t| !t.sidebar_open),
    };
    let _ = click_workspace_label(app, &ctx, &mut ft, "Show Library")?;
    let sidebar_after_show = match kind {
        ProfileDocTabKind::MachineDefinition => {
            app.active_machine_tab().is_some_and(|t| t.sidebar_open)
        }
        ProfileDocTabKind::PostProcessor => app.active_post_tab().is_some_and(|t| t.sidebar_open),
    };

    let active_kind = app.active_tab_kind();
    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.active_kind = active_kind;
    cap.original_builtin_id = builtin_id;
    cap.rendered_texts = texts.clone();
    cap.tab_bar_texts = texts;
    cap.banner_visible = cap
        .rendered_texts
        .iter()
        .any(|t| t == BUILTIN_AUTO_FORK_BANNER);
    cap.sidebar_open_before_toggle = sidebar_before;
    cap.sidebar_collapsed_after_toggle = sidebar_after_hide;
    cap.sidebar_expanded_after_toggle = sidebar_after_show;
    Ok(())
}

fn given_builtin_preset_open_in_tab(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    when_open_builtin_preset_in_tab(world, kind)
}

fn when_edit_param_in_active_profile_tab(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("when_edit_param_in_active_profile_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    match kind {
        ProfileDocTabKind::MachineDefinition => {
            let orig_id = app
                .active_machine_tab()
                .map(|t| t.machine.id.clone())
                .ok_or_else(|| StepError::MissingState("active machine tab".to_string()))?;
            let orig_toolsetter = app
                .machines()
                .iter()
                .find(|m| m.id == orig_id)
                .map(|m| m.has_toolsetter)
                .unwrap_or(false);
            let texts = click_workspace_label(app, &ctx, &mut ft, "Machine has fixed toolsetter")?;
            let mt = require_state!(app.active_machine_tab(), "active machine tab");
            let orig_entry = app.machines().iter().find(|m| m.id == orig_id);

            let cap = &mut world.gui_state.machine_post_tabs;
            cap.frame_time = ft;
            cap.active_kind = app.active_tab_kind();
            cap.original_builtin_id = orig_id;
            cap.forked_id = mt.machine.id.clone();
            cap.tab_is_builtin = mt.machine.is_builtin || mt.is_builtin_readonly_view;
            cap.tab_is_dirty = mt.is_dirty();
            cap.edited_param_changed = mt.machine.has_toolsetter != orig_toolsetter;
            cap.original_builtin_still_readonly = orig_entry.is_some_and(|m| m.is_builtin);
            cap.original_builtin_unmodified =
                orig_entry.is_some_and(|m| m.has_toolsetter == orig_toolsetter);
            cap.rendered_texts = texts;
        }
        ProfileDocTabKind::PostProcessor => {
            let orig_id = app
                .active_post_tab()
                .map(|t| t.profile.id.clone())
                .ok_or_else(|| StepError::MissingState("active post tab".to_string()))?;
            let orig_suppress = app
                .post_profiles_snapshot()
                .into_iter()
                .find(|p| p.id == orig_id)
                .map(|p| p.suppress_trailing_zeros)
                .unwrap_or(true);
            let texts = click_workspace_label(app, &ctx, &mut ft, "Suppress trailing zeros")?;
            let pt = require_state!(app.active_post_tab(), "active post tab");
            let orig_entry = app
                .post_profiles_snapshot()
                .into_iter()
                .find(|p| p.id == orig_id);

            let cap = &mut world.gui_state.machine_post_tabs;
            cap.frame_time = ft;
            cap.active_kind = app.active_tab_kind();
            cap.original_builtin_id = orig_id;
            cap.forked_id = pt.profile.id.clone();
            cap.tab_is_builtin = pt.profile.is_builtin || pt.is_builtin_readonly_view;
            cap.tab_is_dirty = pt.is_dirty();
            cap.edited_param_changed = pt.profile.suppress_trailing_zeros != orig_suppress;
            cap.original_builtin_still_readonly = orig_entry.as_ref().is_some_and(|p| p.is_builtin);
            cap.original_builtin_unmodified = orig_entry
                .as_ref()
                .is_some_and(|p| p.suppress_trailing_zeros == orig_suppress);
            cap.rendered_texts = texts;
        }
    }
    Ok(())
}

// ── Scenario 3 & 4 Steps ─────────────────────────────────────────────────────────────────────────

fn given_unsaved_forked_profile_tab_active(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    given_builtin_preset_open_in_tab(world, kind)?;
    when_edit_param_in_active_profile_tab(world, kind)
}

fn when_save_active_profile_tab_portable(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("when_save_active_profile_tab_portable")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let tmp_dir = create_private_temp_extract_dir("p64_m2_portable_save")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir.clone()));

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    match kind {
        ProfileDocTabKind::MachineDefinition => {
            let dest = tmp_dir.join("shop_custom.machine.toml");
            let expected_ts = app
                .active_machine_tab()
                .map(|t| t.machine.has_toolsetter)
                .ok_or_else(|| StepError::MissingState("active machine tab".to_string()))?;
            let saved_path = app
                .save_active_machine_tab(Some(&dest))
                .map_err(StepError::Execution)?;
            let (_, texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
            let reloaded = MachineDefinition::load_from_path(&saved_path)
                .map_err(|e| StepError::Execution(format!("reload machine: {e}")))?;
            let mt = require_state!(app.active_machine_tab(), "active machine tab");

            let cap = &mut world.gui_state.machine_post_tabs;
            cap.frame_time = ft;
            cap.active_kind = app.active_tab_kind();
            cap.saved_portable_path = mt.file_path.clone();
            cap.saved_file_exists_with_edit = saved_path.exists()
                && is_machine_file_path(&saved_path)
                && reloaded.has_toolsetter == expected_ts
                && mt.file_path.as_deref() == Some(saved_path.as_path());
            cap.tab_is_dirty = mt.is_dirty();
            cap.dirty_indicator_visible = texts.iter().any(|t| t == "Unsaved *");
            cap.rendered_texts = texts;
        }
        ProfileDocTabKind::PostProcessor => {
            let dest = tmp_dir.join("shop_custom.post.toml");
            let expected_sup = app
                .active_post_tab()
                .map(|t| t.profile.suppress_trailing_zeros)
                .ok_or_else(|| StepError::MissingState("active post tab".to_string()))?;
            let saved_path = app
                .save_active_post_tab(Some(&dest))
                .map_err(StepError::Execution)?;
            let (_, texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
            let reloaded = PostProfile::load_from_path(&saved_path)
                .map_err(|e| StepError::Execution(format!("reload post: {e}")))?;
            let pt = require_state!(app.active_post_tab(), "active post tab");

            let cap = &mut world.gui_state.machine_post_tabs;
            cap.frame_time = ft;
            cap.active_kind = app.active_tab_kind();
            cap.saved_portable_path = pt.file_path.clone();
            cap.saved_file_exists_with_edit = saved_path.exists()
                && is_post_file_path(&saved_path)
                && reloaded.suppress_trailing_zeros == expected_sup
                && pt.file_path.as_deref() == Some(saved_path.as_path());
            cap.tab_is_dirty = pt.is_dirty();
            cap.dirty_indicator_visible = texts.iter().any(|t| t == "Unsaved *");
            cap.rendered_texts = texts;
        }
    }
    Ok(())
}

fn given_saved_portable_profile_file_on_disk(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("given_saved_portable_profile_file_on_disk")?;
    let tmp_dir = create_private_temp_extract_dir("p64_m2_portable_open")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir.clone()));

    let (path, id) = match kind {
        ProfileDocTabKind::MachineDefinition => {
            let mut m = clone_machine_definition(
                &builtin_generic_machine(),
                "portable_mill",
                "Portable Shop Mill",
            )
            .map_err(|e| StepError::Execution(format!("{e}")))?;
            m.spindle.max_rpm = 18_500.0;
            let p = tmp_dir.join("portable_mill.machine.toml");
            export_machine_to_path(&m, &p).map_err(|e| StepError::Execution(format!("{e}")))?;
            (p, m.id)
        }
        ProfileDocTabKind::PostProcessor => {
            let base = builtin_post_profiles()
                .into_iter()
                .find(|p| p.id == "grbl")
                .ok_or_else(|| StepError::Execution("missing grbl builtin".to_string()))?;
            let mut prof = clone_post_profile(&base, "portable_grbl", "Portable GRBL")
                .map_err(|e| StepError::Execution(format!("{e}")))?;
            prof.coord_decimals = 4;
            prof.source = PostProfileSource::ExplicitFile;
            let p = tmp_dir.join("portable_grbl.post.toml");
            export_post_profile_to_path(&prof, &p)
                .map_err(|e| StepError::Execution(format!("{e}")))?;
            (p, prof.id)
        }
    };
    world.gui_state.machine_post_tabs.saved_portable_path = Some(path);
    world.gui_state.machine_post_tabs.loaded_portable_id = id;
    Ok(())
}

fn when_open_portable_profile_file(
    world: &mut BddWorld,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    world.require_gui("when_open_portable_profile_file")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let path = world
        .gui_state
        .machine_post_tabs
        .saved_portable_path
        .clone()
        .ok_or_else(|| StepError::MissingState("saved_portable_path".to_string()))?;
    let expected_id = world.gui_state.machine_post_tabs.loaded_portable_id.clone();

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.open_any_path_headless(&path, &ctx);
    let (_, texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;

    let (matches_doc, is_dirty) = match kind {
        ProfileDocTabKind::MachineDefinition => {
            app.active_machine_tab().map_or((false, true), |t| {
                (
                    t.machine.id == expected_id
                        && t.file_path.as_deref() == Some(path.as_path())
                        && !t.is_builtin_readonly_view,
                    t.is_dirty(),
                )
            })
        }
        ProfileDocTabKind::PostProcessor => app.active_post_tab().map_or((false, true), |t| {
            (
                t.profile.id == expected_id
                    && t.file_path.as_deref() == Some(path.as_path())
                    && !t.is_builtin_readonly_view,
                t.is_dirty(),
            )
        }),
    };

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.loaded_tab_matches_portable = matches_doc;
    cap.tab_is_dirty = is_dirty;
    cap.dirty_indicator_visible = texts.iter().any(|t| t == "Unsaved *");
    cap.rendered_texts = texts;
    Ok(())
}

// ── Scenario 5: Unified Dirty Close Prompt ───────────────────────────────────────────────────────

fn when_close_dirty_profile_tab_with_choice(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_close_dirty_profile_tab_with_choice")?;
    let _kind = args.param::<ProfileDocTabKind>("kind")?;
    let choice = args.param::<DirtyTabCloseChoice>("choice")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let target_tab_id = app
        .active_tab_id()
        .ok_or_else(|| StepError::MissingState("active_tab_id".to_string()))?;

    app.request_close_tab(target_tab_id);
    // Pump 2 frames so auto-sized ModalShell finishes its frame-1 sizing pass.
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let (_, prompt_texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let prompt_opened = app.pending_close_action().is_some()
        && prompt_texts.iter().any(|t| t.contains("Unsaved Changes"));

    let btn_label = match choice {
        DirtyTabCloseChoice::Cancel => "Cancel",
        DirtyTabCloseChoice::Discard => "Discard",
    };
    let _ = click_workspace_label(app, &ctx, &mut ft, btn_label)?;
    let tab_still_open = app
        .tab_summaries()
        .iter()
        .any(|s| s.tab_id == target_tab_id.0);
    let pending_cleared = app.pending_close_action().is_none();

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.close_prompt_opened = prompt_opened;
    cap.tab_still_open_after_close = tab_still_open;
    cap.pending_close_cleared = pending_cleared;
    Ok(())
}

// ── Scenario 6: Per-Tab Undo in Machine Definition Tab ───────────────────────────────────────────

fn given_custom_machine_tab_with_uncommitted_edit(world: &mut BddWorld) -> Result<(), StepError> {
    given_custom_machine_tab_active(world)?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let prior = app
        .active_machine_tab()
        .map(|t| t.machine.has_toolsetter)
        .ok_or_else(|| StepError::MissingState("active machine tab".to_string()))?;
    let _ = click_workspace_label(app, &ctx, &mut ft, "Machine has fixed toolsetter")?;
    let after = app
        .active_machine_tab()
        .map(|t| t.machine.has_toolsetter)
        .ok_or_else(|| StepError::MissingState("active machine tab".to_string()))?;

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.undo_prior_toolsetter = prior;
    cap.undo_edited_toolsetter = after;
    world.gui_state.inspectors_modals.undo_hook = Some(when_undo_active_machine_tab);
    Ok(())
}

fn when_undo_active_machine_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.invoke_undo_headless();
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let reverted = app
        .active_machine_tab()
        .map(|t| t.machine.has_toolsetter)
        .ok_or_else(|| StepError::MissingState("active machine tab".to_string()))?;
    world.gui_state.machine_post_tabs.frame_time = ft;
    world.gui_state.machine_post_tabs.undo_reverted_toolsetter = reverted;
    Ok(())
}

// ── Scenarios 7, 8, 9, 10: Custom Machine Tab, Preamble/Postamble, Divergence, & Source Selector ─

fn given_custom_machine_tab_active(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_custom_machine_tab_active")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let _ = app.open_new_machine_editor_tab();
    if let Some(mt) = app.active_machine_tab_mut() {
        mt.dirty = false;
        mt.clean_snapshot = mt.machine.clone();
    }
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    world.gui_state.machine_post_tabs.frame_time = ft;
    Ok(())
}

fn given_custom_machine_tab_with_custom_preamble(world: &mut BddWorld) -> Result<(), StepError> {
    given_custom_machine_tab_active(world)?;
    when_edit_preamble_and_postamble_in_machine_tab(world)
}

fn when_edit_preamble_and_postamble_in_machine_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_edit_preamble_and_postamble_in_machine_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    // Focus Preamble multiline editor via real click next to the "Preamble (Header)" label
    // and type a custom G-code block.
    let (shapes, _) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let pre_lbl = require_step!(
        find_text_rect(&shapes, "Preamble (Header)"),
        "missing 'Preamble (Header)' row"
    );
    let pre_click = egui::pos2(pre_lbl.right() + 90.0, pre_lbl.center().y);
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, click_primary(pre_click))?;
    let _ = pump_workspace(
        app,
        &ctx,
        &mut ft,
        EDITOR_SCREEN,
        vec![
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("M7 (CUSTOM PREAMBLE)".to_string()),
        ],
    )?;

    let (shapes2, _) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let post_lbl = require_step!(
        find_text_rect(&shapes2, "Postamble (Footer)"),
        "missing 'Postamble (Footer)' row"
    );
    let post_click = egui::pos2(post_lbl.right() + 90.0, post_lbl.center().y);
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, click_primary(post_click))?;
    let (_, texts) = pump_workspace(
        app,
        &ctx,
        &mut ft,
        EDITOR_SCREEN,
        vec![
            Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Text("M9 (CUSTOM POSTAMBLE)".to_string()),
        ],
    )?;
    let (_, settled) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let all_texts = if settled.is_empty() { texts } else { settled };
    let mt = require_state!(app.active_machine_tab(), "active machine tab");

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.preamble_badge_custom = all_texts.iter().any(|t| t == "[Custom Override]");
    cap.tab_is_dirty = mt.is_dirty();
    cap.rendered_texts = all_texts;
    Ok(())
}

fn when_click_reset_to_post_default(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_click_reset_to_post_default")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let texts = click_workspace_label(app, &ctx, &mut ft, "Reset to Post Default")?;
    let mt = require_state!(app.active_machine_tab(), "active machine tab");
    let grbl = builtin_post_profiles()
        .into_iter()
        .find(|p| p.id == "grbl")
        .ok_or_else(|| StepError::Execution("missing grbl profile".to_string()))?;

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.preamble_badge_inherited = texts.iter().any(|t| t.starts_with("[Inherited from "));
    cap.preamble_matches_post_default = mt.machine.program_header_override.is_none()
        && mt.preamble_draft == grbl.program_header.join("\n");
    cap.postamble_matches_post_default = mt.machine.program_footer_override.is_none()
        && mt.postamble_draft == grbl.program_footer.join("\n");
    cap.rendered_texts = texts;
    Ok(())
}

fn when_switch_post_and_resolve_divergence_modal(
    world: &mut BddWorld,
    action: PostDivergenceModalAction,
) -> Result<(), StepError> {
    world.require_gui("when_switch_post_and_resolve_divergence_modal")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    // Open the Default Post Profile ComboBox specifically on its row, then click the (linuxcnc) item!
    let (shapes, _) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let row_rect = require_step!(
        find_text_rect(&shapes, "Default Post Profile"),
        "machine tab missing 'Default Post Profile' row"
    );
    let combo_rect = require_step!(
        find_text_rect_near_row(&shapes, "grbl", row_rect.center().y, row_rect.right(), 24.0),
        "machine tab missing 'grbl' combo box on 'Default Post Profile' row"
    );
    let _ = pump_workspace(
        app,
        &ctx,
        &mut ft,
        EDITOR_SCREEN,
        click_primary(combo_rect.center()),
    )?;
    let (popup_shapes, _) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let linux_rect = require_step!(
        find_text_rect_containing(&popup_shapes, "(linuxcnc)"),
        "post-processor ComboBox popup missing '(linuxcnc)' option"
    );
    let _ = pump_workspace(
        app,
        &ctx,
        &mut ft,
        EDITOR_SCREEN,
        click_primary(linux_rect.center()),
    )?;
    // Pump 2 frames so auto-sized divergence ModalShell finishes its frame-1 sizing pass.
    let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let (_, modal_texts) = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
    let modal_opened = app.pending_post_switch_divergence().is_some()
        && modal_texts
            .iter()
            .any(|t| t == "Overwrite with New Post G-Code");

    let btn_label = match action {
        PostDivergenceModalAction::OverwriteWithNewPost => "Overwrite with New Post G-Code",
        PostDivergenceModalAction::KeepCustomGcode => "Keep Custom G-Code",
        PostDivergenceModalAction::Cancel => "Cancel",
    };
    let _ = click_workspace_label(app, &ctx, &mut ft, btn_label)?;
    let modal_closed = app.pending_post_switch_divergence().is_none();
    let mt = require_state!(app.active_machine_tab(), "active machine tab");

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.divergence_modal_opened = modal_opened;
    cap.divergence_modal_closed_after = modal_closed;
    cap.post_id_after_switch = mt.machine.default_post_profile.clone();
    cap.has_custom_override_after_switch = mt.machine.has_custom_program_gcode();
    Ok(())
}

fn when_select_post_ref_source_mode(
    world: &mut BddWorld,
    mode: PostRefSourceModeParam,
) -> Result<(), StepError> {
    world.require_gui("when_select_post_ref_source_mode")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    let texts = match mode {
        PostRefSourceModeParam::ExternalFile => {
            let _ = click_workspace_label(app, &ctx, &mut ft, "Link .post.toml File...")?;
            if let Some(mt) = app.active_machine_tab_mut() {
                mt.external_post_path_draft = "../posts/shop_custom.post.toml".to_string();
            }
            click_workspace_label(app, &ctx, &mut ft, "Apply File Link")?
        }
        PostRefSourceModeParam::LibraryPreset => {
            // Start from an external file link so switching back to Select Preset... proves clearing
            if let Some(mt) = app.active_machine_tab_mut() {
                mt.machine.default_post_profile.clear();
                mt.machine.default_post_profile_file =
                    Some("../posts/shop_custom.post.toml".to_string());
                mt.post_source_mode = PostRefSourceMode::ExternalFile;
            }
            let _ = pump_workspace(app, &ctx, &mut ft, EDITOR_SCREEN, Vec::new())?;
            click_workspace_label(app, &ctx, &mut ft, "Select Preset...")?
        }
    };

    let mt = require_state!(app.active_machine_tab(), "active machine tab");
    let toml_text = mt
        .machine
        .to_toml_string()
        .map_err(|e| StepError::Execution(format!("serialize machine: {e}")))?;
    let badge = texts
        .iter()
        .find(|t| {
            t.starts_with("[External File:")
                || *t == "[Built-in Preset]"
                || *t == "[Library Preset]"
        })
        .cloned()
        .unwrap_or_default();

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.source_badge_text = badge;
    cap.serialized_toml = toml_text;
    cap.rendered_texts = texts;
    Ok(())
}

// ── Scenario 11: Multi-Kind Tab Bar Drift & Glyphs ───────────────────────────────────────────────

fn given_multikind_tabs_open(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_multikind_tabs_open")?;
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let _ = app.open_machine_editor_tab(Some("desktop_3018_pro"));
    let _ = app.open_post_editor_tab(Some("grbl"));
    Ok(())
}

fn when_inspect_multikind_tab_bar_in_theme(
    world: &mut BddWorld,
    theme: WorkspaceThemeKind,
) -> Result<(), StepError> {
    world.require_gui("when_inspect_multikind_tab_bar_in_theme")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let app_theme = match theme {
        WorkspaceThemeKind::Light => AppTheme::Light,
        WorkspaceThemeKind::Dark => AppTheme::Dark,
    };
    app.set_theme(&ctx, app_theme);

    let report = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "multi-kind-tab-bar",
        PROJECT_TAB_BAR_PANEL_ID,
        TAB_BAR_SCREEN,
        &mut ft,
        10,
        |ui| app.render_headless_workspace_frame(ui),
    )?;

    let cap = &mut world.gui_state.machine_post_tabs;
    cap.frame_time = ft;
    cap.tab_bar_has_m_badge = report.rendered_texts.iter().any(|t| t == "[M]");
    cap.tab_bar_has_p_badge = report.rendered_texts.iter().any(|t| t == "[P]");
    cap.tab_bar_height_drift_px = report.max_height_drift_px;
    cap.tab_bar_exotic_glyph_count = report.exotic_glyph_violations.len();
    Ok(())
}

// ── Pure Read-Only Verifiers (Backed by `assert_rejects_mutations!`) ─────────────────────────────

pub fn verify_active_tab_kind_badge(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let (expected_kind, expected_badge) = match kind {
        ProfileDocTabKind::MachineDefinition => (TabKind::MachineDefinition, "[M]"),
        ProfileDocTabKind::PostProcessor => (TabKind::PostProfile, "[P]"),
    };
    ensure_step!(
        cap.active_kind == Some(expected_kind),
        "expected active tab kind {:?}, got {:?}",
        expected_kind,
        cap.active_kind
    );
    ensure_step!(
        cap.tab_bar_texts.iter().any(|t| t == expected_badge),
        "expected tab bar to render document badge '{expected_badge}'"
    );
    Ok(())
}

pub fn verify_builtin_autofork_banner(cap: &MachinePostTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.banner_visible,
        "expected read-only built-in auto-fork banner '{BUILTIN_AUTO_FORK_BANNER}' to be visible"
    );
    Ok(())
}

pub fn verify_collapsible_sidebar_available(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected_heading = match kind {
        ProfileDocTabKind::MachineDefinition => "Machine Library",
        ProfileDocTabKind::PostProcessor => "Post Library",
    };
    ensure_step!(
        cap.sidebar_open_before_toggle
            && cap.sidebar_collapsed_after_toggle
            && cap.sidebar_expanded_after_toggle,
        "collapsible sidebar failed toggle lifecycle (before={}, collapsed={}, expanded={})",
        cap.sidebar_open_before_toggle,
        cap.sidebar_collapsed_after_toggle,
        cap.sidebar_expanded_after_toggle
    );
    ensure_step!(
        cap.rendered_texts
            .iter()
            .any(|t| t.starts_with(expected_heading)),
        "expected sidebar heading starting with '{expected_heading}'"
    );
    Ok(())
}

pub fn verify_builtin_forked_dirty_copy(
    cap: &MachinePostTabsCapture,
    _kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    ensure_step!(
        !cap.forked_id.is_empty() && cap.forked_id != cap.original_builtin_id,
        "expected forked custom ID distinct from built-in '{}', got '{}'",
        cap.original_builtin_id,
        cap.forked_id
    );
    ensure_step!(
        !cap.tab_is_builtin,
        "forked custom tab must have is_builtin=false"
    );
    ensure_step!(
        cap.tab_is_dirty,
        "forked custom tab must be marked dirty after first edit"
    );
    ensure_step!(
        cap.edited_param_changed,
        "expected edited parameter to take effect on forked custom tab"
    );
    Ok(())
}

pub fn verify_original_builtin_unmodified(
    cap: &MachinePostTabsCapture,
    _kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.original_builtin_still_readonly && cap.original_builtin_unmodified,
        "original built-in '{}' must remain strictly read-only and unmodified (readonly={}, unmodified={})",
        cap.original_builtin_id,
        cap.original_builtin_still_readonly,
        cap.original_builtin_unmodified
    );
    Ok(())
}

pub fn verify_portable_file_saved_with_edit(
    cap: &MachinePostTabsCapture,
    _kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    ensure_step!(
        cap.saved_portable_path.is_some() && cap.saved_file_exists_with_edit,
        "expected portable profile file saved on disk with edited parameter (path={:?}, verified={})",
        cap.saved_portable_path,
        cap.saved_file_exists_with_edit
    );
    Ok(())
}

pub fn verify_tab_dirty_cleared(
    cap: &MachinePostTabsCapture,
    _kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    ensure_step!(
        !cap.tab_is_dirty && !cap.dirty_indicator_visible,
        "expected dirty indicator cleared after save (dirty={}, badge_visible={})",
        cap.tab_is_dirty,
        cap.dirty_indicator_visible
    );
    Ok(())
}

pub fn verify_loaded_portable_document_tab(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    let expected_kind = match kind {
        ProfileDocTabKind::MachineDefinition => TabKind::MachineDefinition,
        ProfileDocTabKind::PostProcessor => TabKind::PostProfile,
    };
    ensure_step!(
        cap.active_kind == Some(expected_kind) && cap.loaded_tab_matches_portable,
        "expected active {:?} tab matching loaded portable file (actual={:?}, matched={})",
        expected_kind,
        cap.active_kind,
        cap.loaded_tab_matches_portable
    );
    Ok(())
}

pub fn verify_tab_clean_no_dirty_indicator(
    cap: &MachinePostTabsCapture,
    kind: ProfileDocTabKind,
) -> Result<(), StepError> {
    verify_tab_dirty_cleared(cap, kind)
}

pub fn verify_dirty_tab_close_resolution(
    cap: &MachinePostTabsCapture,
    _kind: ProfileDocTabKind,
    choice: DirtyTabCloseChoice,
) -> Result<(), StepError> {
    ensure_step!(
        cap.close_prompt_opened,
        "closing a dirty profile document tab must open the unified Unsaved Changes prompt"
    );
    ensure_step!(
        cap.pending_close_cleared,
        "pending_close must clear after resolving the prompt"
    );
    match choice {
        DirtyTabCloseChoice::Cancel => ensure_step!(
            cap.tab_still_open_after_close,
            "choosing Cancel must keep the dirty document tab open"
        ),
        DirtyTabCloseChoice::Discard => ensure_step!(
            !cap.tab_still_open_after_close,
            "choosing Discard must close the dirty document tab"
        ),
    }
    Ok(())
}

pub fn verify_machine_tab_undo_reverted(cap: &MachinePostTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.undo_edited_toolsetter != cap.undo_prior_toolsetter,
        "test edit must mutate parameter before undo"
    );
    ensure_step!(
        cap.undo_reverted_toolsetter == cap.undo_prior_toolsetter,
        "undo inside machine definition tab did not revert parameter (prior={}, after_undo={})",
        cap.undo_prior_toolsetter,
        cap.undo_reverted_toolsetter
    );
    Ok(())
}

pub fn verify_preamble_custom_badge(cap: &MachinePostTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.preamble_badge_custom,
        "expected '[Custom Override]' preamble badge to render"
    );
    Ok(())
}

pub fn verify_machine_tab_marked_dirty(cap: &MachinePostTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.tab_is_dirty,
        "expected active machine definition document tab to be marked dirty"
    );
    Ok(())
}

pub fn verify_preamble_inherited_badge(cap: &MachinePostTabsCapture) -> Result<(), StepError> {
    ensure_step!(
        cap.preamble_badge_inherited,
        "expected '[Inherited from <post>]' preamble badge to render after reset"
    );
    Ok(())
}

pub fn verify_preamble_editor_shows_post_defaults(
    cap: &MachinePostTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.preamble_matches_post_default && cap.postamble_matches_post_default,
        "expected preamble and postamble editors to show default post-processor lines (pre={}, post={})",
        cap.preamble_matches_post_default,
        cap.postamble_matches_post_default
    );
    Ok(())
}

pub fn verify_divergence_modal_resolution(
    cap: &MachinePostTabsCapture,
    action: PostDivergenceModalAction,
) -> Result<(), StepError> {
    ensure_step!(
        cap.divergence_modal_opened && cap.divergence_modal_closed_after,
        "post-switch divergence modal must open and close cleanly (opened={}, closed={})",
        cap.divergence_modal_opened,
        cap.divergence_modal_closed_after
    );
    match action {
        PostDivergenceModalAction::OverwriteWithNewPost => {
            ensure_step!(
                cap.post_id_after_switch == "linuxcnc" && !cap.has_custom_override_after_switch,
                "overwrite-with-new-post must switch to linuxcnc and clear custom override (post={}, custom={})",
                cap.post_id_after_switch,
                cap.has_custom_override_after_switch
            );
        }
        PostDivergenceModalAction::KeepCustomGcode => {
            ensure_step!(
                cap.post_id_after_switch == "linuxcnc" && cap.has_custom_override_after_switch,
                "keep-custom-gcode must switch to linuxcnc while retaining custom override (post={}, custom={})",
                cap.post_id_after_switch,
                cap.has_custom_override_after_switch
            );
        }
        PostDivergenceModalAction::Cancel => {
            ensure_step!(
                cap.post_id_after_switch == "grbl" && cap.has_custom_override_after_switch,
                "cancel must keep grbl and retain custom override (post={}, custom={})",
                cap.post_id_after_switch,
                cap.has_custom_override_after_switch
            );
        }
    }
    Ok(())
}

pub fn verify_source_selector_badge(
    cap: &MachinePostTabsCapture,
    mode: PostRefSourceModeParam,
) -> Result<(), StepError> {
    match mode {
        PostRefSourceModeParam::LibraryPreset => ensure_step!(
            cap.source_badge_text == "[Built-in Preset]"
                || cap.source_badge_text == "[Library Preset]",
            "expected preset source badge, got '{}'",
            cap.source_badge_text
        ),
        PostRefSourceModeParam::ExternalFile => ensure_step!(
            cap.source_badge_text.starts_with("[External File:"),
            "expected external file source badge, got '{}'",
            cap.source_badge_text
        ),
    }
    Ok(())
}

pub fn verify_serialized_post_key_exclusive(
    cap: &MachinePostTabsCapture,
    mode: PostRefSourceModeParam,
) -> Result<(), StepError> {
    let has_preset_key = cap.serialized_toml.contains("default_post_profile =");
    let has_file_key = cap.serialized_toml.contains("default_post_profile_file =");
    match mode {
        PostRefSourceModeParam::LibraryPreset => ensure_step!(
            has_preset_key && !has_file_key,
            "library-preset serialization must emit only default_post_profile (preset={has_preset_key}, file={has_file_key})"
        ),
        PostRefSourceModeParam::ExternalFile => ensure_step!(
            has_file_key && !has_preset_key,
            "external-file serialization must emit only default_post_profile_file (preset={has_preset_key}, file={has_file_key})"
        ),
    }
    Ok(())
}

pub fn verify_multikind_tab_bar_badges_and_drift(
    cap: &MachinePostTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.tab_bar_has_m_badge && cap.tab_bar_has_p_badge,
        "expected workspace tab bar to display both [M] and [P] badges (M={}, P={})",
        cap.tab_bar_has_m_badge,
        cap.tab_bar_has_p_badge
    );
    ensure_step!(
        cap.tab_bar_height_drift_px <= 1.0,
        "tab bar height drifted {:.2} px (> 1.0 px)",
        cap.tab_bar_height_drift_px
    );
    Ok(())
}

pub fn verify_multikind_tab_bar_zero_missing_glyphs(
    cap: &MachinePostTabsCapture,
) -> Result<(), StepError> {
    ensure_step!(
        cap.tab_bar_exotic_glyph_count == 0,
        "expected 0 exotic/missing glyph violations in workspace tab bar, got {}",
        cap.tab_bar_exotic_glyph_count
    );
    Ok(())
}
