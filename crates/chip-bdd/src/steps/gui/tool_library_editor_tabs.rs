//! BDD step bindings and pure read-only verifiers for
//! `behavior/gui/tool_library_editor_tabs.feature` (`p64-m7`).
//!
//! Covers:
//! - First-class `[T]` Tool Library document tabs across all 4 library sources (`project-tools`,
//!   `global-user-tools`, `builtin-starter`, `portable-tools-file`) via the `Edit -> Tool Library`
//!   submenu and `File -> Open` / `open_any_path`.
//! - Copy-on-write built-in starter auto-forking on first edit without mutating built-in tools.
//! - First-time `Save (Ctrl+S)` -> `Save As (.tools.toml)` defaulting to the active project dir.
//! - Per-tab `Ctrl+Z` Undo/Redo, unified dirty close prompt (`cancel`/`discard`/`save`), in-tab
//!   Fusion 360 `.json` import, and Light/Dark `[T]` tab-bar badge stability.
//! - 4-driver (`InProcess`, `CLI`, `GUI`, `MCP`) portable `ProjectDocument::tools_file` loading,
//!   parent-traversal rejection, and `.chipz` `tools/*.tools.toml` pack/unpack round-trips.

use std::path::PathBuf;

use chip_gui::{
    app::{ChipCutterApp, PROJECT_TAB_BAR_PANEL_ID, TabKind, ToolLibrarySourceKind},
    theme::AppTheme,
};
use chip_project::{
    ProjectDocument, TempExtractGuard, create_private_temp_extract_dir, export_chipz_bundle,
};
use chip_tools::{SpindleDirection, ToolId, ToolLibrary, default_starter_tool_library};
use egui::{Event, Vec2};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, assert_workspace_tab_stability_and_ascii_glyphs, click_primary,
        find_text_rect, find_text_rect_containing, pump_ui_frame,
    },
    driver::portable_profiles_types::{
        ChipzPackObs, PortableProfilesOutcome, PortableProfilesRequest, PortableToolsLoadObs,
        ProfileRefRejectObs,
    },
    registry::{StepError, StepRegistry},
    steps::params::{ToolLibraryCloseChoiceParam, ToolLibrarySourceParam, WorkspaceThemeKind},
    world::BddWorld,
};

const WORKSPACE_SCREEN: Vec2 = egui::vec2(1280.0, 1080.0);
const STABILITY_FRAMES: usize = 10;

/// Consolidated read-only capture for all `tool_library_editor_tabs.feature` scenarios.
#[derive(Default)]
pub struct ToolLibraryTabsCapture {
    pub frame_time: f64,
    pub temp_guard: Option<TempExtractGuard>,
    pub work_dir: Option<PathBuf>,
    pub active_project_dir: Option<PathBuf>,
    pub portable_file_path: Option<PathBuf>,
    pub portable_cutter_id: String,
    pub portable_cutter_name: String,
    // Tab opening & source display
    pub active_kind: Option<TabKind>,
    pub active_source: Option<ToolLibrarySourceKind>,
    pub rendered_texts: Vec<String>,
    pub tab_stability_drift_px: f32,
    pub tab_stability_frames: usize,
    // Copy-on-write built-in auto-fork
    pub forked_from_builtin: bool,
    pub tab_is_builtin_readonly: bool,
    pub tab_is_dirty: bool,
    pub tab_file_path: Option<PathBuf>,
    pub header_shows_unsaved_path: bool,
    pub builtin_starter_unmodified: bool,
    // First-time Save -> Save As
    pub save_as_opened: bool,
    pub save_as_default_dir: Option<PathBuf>,
    pub save_as_suggested_name: Option<String>,
    pub saved_file_path: Option<PathBuf>,
    pub saved_file_exists_on_disk: bool,
    pub saved_file_has_edited_cutter: bool,
    pub header_shows_saved_path: bool,
    pub tab_has_unsaved_indicator: bool,
    // Per-tab undo
    pub spindle_before_edit: Option<SpindleDirection>,
    pub spindle_after_edit: Option<SpindleDirection>,
    pub spindle_after_undo: Option<SpindleDirection>,
    // Dirty close prompt
    pub close_prompt_opened: bool,
    pub tab_still_open_after_close: bool,
    pub tab_still_dirty_after_close: bool,
    pub close_saved_file_exists: bool,
    // In-tab Fusion 360 import
    pub fusion_cutter_name: String,
    pub fusion_cutter_listed: bool,
    // Tab-bar [T] badge & theme stability
    pub tab_bar_has_t_badge: bool,
    pub tab_bar_height_drift_px: f32,
    pub tab_bar_frames_measured: usize,
    pub tab_bar_missing_glyph_count: usize,
    // 4-driver portable tools_file & chipz
    pub expected_linked_tool_id: String,
    pub expected_embedded_tool_id: String,
    pub portable_load_obs: Option<PortableToolsLoadObs>,
    pub portable_reject_obs: Option<ProfileRefRejectObs>,
    pub portable_pack_obs: Option<ChipzPackObs>,
}

/// Pure-data snapshot of [`ToolLibraryTabsCapture`] fields used by read-only verifiers and
/// deterministic `assert_rejects_mutations!` unit tests.
#[derive(Debug, Clone, Default)]
pub struct ToolLibraryTabsSnap {
    pub active_kind: Option<TabKind>,
    pub active_source: Option<ToolLibrarySourceKind>,
    pub rendered_texts: Vec<String>,
    pub tab_stability_drift_px: f32,
    pub tab_stability_frames: usize,
    pub forked_from_builtin: bool,
    pub tab_is_builtin_readonly: bool,
    pub tab_is_dirty: bool,
    pub tab_file_path: Option<PathBuf>,
    pub header_shows_unsaved_path: bool,
    pub builtin_starter_unmodified: bool,
    pub save_as_opened: bool,
    pub save_as_default_dir: Option<PathBuf>,
    pub active_project_dir: Option<PathBuf>,
    pub save_as_suggested_name: Option<String>,
    pub saved_file_path: Option<PathBuf>,
    pub saved_file_exists_on_disk: bool,
    pub saved_file_has_edited_cutter: bool,
    pub header_shows_saved_path: bool,
    pub tab_has_unsaved_indicator: bool,
    pub portable_file_path: Option<PathBuf>,
    pub portable_cutter_name: String,
    pub spindle_before_edit: Option<SpindleDirection>,
    pub spindle_after_edit: Option<SpindleDirection>,
    pub spindle_after_undo: Option<SpindleDirection>,
    pub close_prompt_opened: bool,
    pub tab_still_open_after_close: bool,
    pub tab_still_dirty_after_close: bool,
    pub close_saved_file_exists: bool,
    pub fusion_cutter_name: String,
    pub fusion_cutter_listed: bool,
    pub tab_bar_has_t_badge: bool,
    pub tab_bar_height_drift_px: f32,
    pub tab_bar_frames_measured: usize,
    pub tab_bar_missing_glyph_count: usize,
    pub expected_linked_tool_id: String,
    pub expected_embedded_tool_id: String,
    pub portable_load_obs: Option<PortableToolsLoadObs>,
    pub portable_reject_obs: Option<ProfileRefRejectObs>,
    pub portable_pack_obs: Option<ChipzPackObs>,
}

impl ToolLibraryTabsCapture {
    #[must_use]
    pub fn snapshot(&self) -> ToolLibraryTabsSnap {
        ToolLibraryTabsSnap {
            active_kind: self.active_kind,
            active_source: self.active_source,
            rendered_texts: self.rendered_texts.clone(),
            tab_stability_drift_px: self.tab_stability_drift_px,
            tab_stability_frames: self.tab_stability_frames,
            forked_from_builtin: self.forked_from_builtin,
            tab_is_builtin_readonly: self.tab_is_builtin_readonly,
            tab_is_dirty: self.tab_is_dirty,
            tab_file_path: self.tab_file_path.clone(),
            header_shows_unsaved_path: self.header_shows_unsaved_path,
            builtin_starter_unmodified: self.builtin_starter_unmodified,
            save_as_opened: self.save_as_opened,
            save_as_default_dir: self.save_as_default_dir.clone(),
            active_project_dir: self.active_project_dir.clone(),
            save_as_suggested_name: self.save_as_suggested_name.clone(),
            saved_file_path: self.saved_file_path.clone(),
            saved_file_exists_on_disk: self.saved_file_exists_on_disk,
            saved_file_has_edited_cutter: self.saved_file_has_edited_cutter,
            header_shows_saved_path: self.header_shows_saved_path,
            tab_has_unsaved_indicator: self.tab_has_unsaved_indicator,
            portable_file_path: self.portable_file_path.clone(),
            portable_cutter_name: self.portable_cutter_name.clone(),
            spindle_before_edit: self.spindle_before_edit,
            spindle_after_edit: self.spindle_after_edit,
            spindle_after_undo: self.spindle_after_undo,
            close_prompt_opened: self.close_prompt_opened,
            tab_still_open_after_close: self.tab_still_open_after_close,
            tab_still_dirty_after_close: self.tab_still_dirty_after_close,
            close_saved_file_exists: self.close_saved_file_exists,
            fusion_cutter_name: self.fusion_cutter_name.clone(),
            fusion_cutter_listed: self.fusion_cutter_listed,
            tab_bar_has_t_badge: self.tab_bar_has_t_badge,
            tab_bar_height_drift_px: self.tab_bar_height_drift_px,
            tab_bar_frames_measured: self.tab_bar_frames_measured,
            tab_bar_missing_glyph_count: self.tab_bar_missing_glyph_count,
            expected_linked_tool_id: self.expected_linked_tool_id.clone(),
            expected_embedded_tool_id: self.expected_embedded_tool_id.clone(),
            portable_load_obs: self.portable_load_obs.clone(),
            portable_reject_obs: self.portable_reject_obs.clone(),
            portable_pack_obs: self.portable_pack_obs.clone(),
        }
    }
}

pub(super) fn register(reg: &mut StepRegistry) {
    // ── Given ─────────────────────────────────────────────────────────────────────────────────
    reg.given(
        "a saved portable tool library file exists on disk",
        given_saved_portable_tool_library_on_disk,
    );
    reg.given(
        "the built-in starter tool library is open in a workspace document tab",
        given_builtin_starter_tool_library_open_in_tab,
    );
    reg.given(
        "an unsaved forked tool library document tab is active",
        given_unsaved_forked_tool_library_tab_active,
    );
    reg.given(
        "a custom tool library document tab has an uncommitted cutter parameter edit",
        given_custom_tool_library_tab_with_uncommitted_edit,
    );
    reg.given(
        "a custom tool library document tab is active",
        given_custom_tool_library_tab_active,
    );
    reg.given(
        "an open tool library document tab beside a CAM project tab",
        given_tool_library_tab_beside_cam_project_tab,
    );
    reg.given(
        "a portable project directory linking an external tool library file via tools_file",
        given_portable_project_linking_tools_file,
    );
    reg.given(
        "a project configuration specifying a parent-traversal path in tools_file",
        given_project_with_parent_traversal_tools_file,
    );
    reg.given(
        "a packed chipz archive containing an embedded external tool library file",
        given_packed_chipz_with_external_tools_file,
    );

    // ── When ──────────────────────────────────────────────────────────────────────────────────
    reg.when_param(
        "I open the {source:ToolLibrarySourceParam} tool library into a workspace document tab",
        when_open_tool_library_source_into_tab,
    );
    reg.when(
        "I edit a cutter parameter in the active tool library document tab",
        when_edit_cutter_parameter_in_active_tab,
    );
    reg.when(
        "I invoke Save on the active unsaved tool library document tab and confirm the Save As file path",
        when_save_unsaved_tool_library_tab_with_save_as,
    );
    reg.when(
        "I open the portable tool library file from the desktop workspace",
        when_open_portable_tool_library_from_workspace,
    );
    reg.when_param(
        "I request to close the active tool library document tab and choose {choice:ToolLibraryCloseChoiceParam}",
        when_request_close_dirty_tool_library_tab_with_choice,
    );
    reg.when(
        "I import a Fusion 360 tool library file inside the active tool library document tab",
        when_import_fusion_inside_tool_library_tab,
    );
    reg.when_param(
        "I inspect the workspace tab bar with a tool library tab in {theme:WorkspaceThemeKind} theme",
        when_inspect_tab_bar_with_tool_library_in_theme,
    );
    reg.when(
        "I load the portable project and inspect its resolved tool library",
        when_load_portable_project_and_inspect_tools,
    );
    reg.when(
        "I validate the portable project tool library reference",
        when_validate_portable_project_tools_ref,
    );
    reg.when(
        "I unpack the chipz archive in an isolated directory and inspect its tool library",
        when_unpack_chipz_and_inspect_tools,
    );

    // ── Then ──────────────────────────────────────────────────────────────────────────────────
    reg.then(
        "the active workspace tab has the tool-library document kind badge",
        |w| verify_active_tab_has_tool_library_badge(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then_param(
        "the active tool library document tab displays the {source:ToolLibrarySourceParam} library source",
        |w, source: ToolLibrarySourceParam| {
            verify_tool_library_displays_source(&w.gui_state.tool_library_tabs.snapshot(), source)
        },
    );
    reg.then(
        "the active tool library document tab stays within 1 px drift across 10 frames",
        |w| verify_tool_library_tab_stability(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library document tab forks into an unsaved custom library marked dirty",
        |w| verify_builtin_starter_forked_dirty(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library tab header displays the Unsaved path indicator",
        |w| verify_header_shows_unsaved_path(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the built-in starter tool library remains read-only and unmodified",
        |w| verify_builtin_starter_unmodified(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the Save As dialog opens for a .tools.toml file defaulting to the active project directory",
        |w| verify_save_as_opened_in_project_dir(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the saved tool library file exists on disk with the edited cutter",
        |w| verify_saved_tools_file_exists(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library tab header displays the saved file path",
        |w| verify_header_displays_saved_path(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library document tab has no unsaved indicator",
        |w| verify_no_unsaved_indicator(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active workspace tab displays the loaded portable tool library cutters",
        |w| verify_loaded_portable_cutters_displayed(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library tab header displays the loaded file path",
        |w| verify_header_displays_loaded_path(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library document tab reverts the cutter parameter to its prior value",
        |w| verify_tool_library_undo_reverted(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then_param(
        "the tool library document tab close prompt resolves according to {choice:ToolLibraryCloseChoiceParam}",
        |w, choice: ToolLibraryCloseChoiceParam| {
            verify_dirty_close_resolution(&w.gui_state.tool_library_tabs.snapshot(), choice)
        },
    );
    reg.then(
        "the active tool library document tab lists the imported Fusion 360 cutters",
        |w| verify_fusion_cutters_listed(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the active tool library document tab is marked dirty",
        |w| verify_tool_library_marked_dirty(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the workspace tab bar displays the T document badge with height drift within 1 px",
        |w| verify_tab_bar_t_badge_and_drift(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the loaded project resolves the cutters from the linked external tool library file",
        |w| {
            verify_portable_project_resolved_linked_cutters(
                &w.gui_state.tool_library_tabs.snapshot(),
            )
        },
    );
    reg.then(
        "the project embedded tool list remains intact for backward compatibility",
        |w| {
            verify_portable_project_embedded_tools_intact(&w.gui_state.tool_library_tabs.snapshot())
        },
    );
    reg.then(
        "the project tool library reference is rejected with a parent-traversal-in-file-ref error",
        |w| verify_tools_file_parent_traversal_rejected(&w.gui_state.tool_library_tabs.snapshot()),
    );
    reg.then(
        "the chipz archive contains the embedded tool library file under tools",
        |w| {
            let mut snap = w.gui_state.tool_library_tabs.snapshot();
            if snap.portable_pack_obs.is_none() {
                snap.portable_pack_obs = w.post_state.portable.pack_obs.clone();
            }
            verify_chipz_contains_tools_entry(&snap)
        },
    );
    reg.then(
        "the unpacked project resolves the embedded tool library cutters from tools",
        |w| verify_unpacked_chipz_resolved_tools(&w.gui_state.tool_library_tabs.snapshot()),
    );
}

// ── Shared Headless Helpers ─────────────────────────────────────────────────────────────────────

fn require_ctx(world: &BddWorld) -> Result<egui::Context, StepError> {
    world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("gui_state.app_ctx".to_string()))
}

fn next_ft(world: &mut BddWorld) -> f64 {
    let ft = world.gui_state.tool_library_tabs.frame_time.max(1.0) + 0.05;
    world.gui_state.tool_library_tabs.frame_time = ft;
    ft
}

fn ensure_temp_work_dir(world: &mut BddWorld) -> Result<PathBuf, StepError> {
    if let Some(dir) = world.gui_state.tool_library_tabs.work_dir.clone() {
        return Ok(dir);
    }
    let dir = create_private_temp_extract_dir("chip_bdd_p64_m7_tl")
        .map_err(|e| StepError::Execution(format!("create temp dir: {e}")))?;
    world.gui_state.tool_library_tabs.temp_guard = Some(TempExtractGuard::new(dir.clone()));
    world.gui_state.tool_library_tabs.work_dir = Some(dir.clone());
    Ok(dir)
}

fn pump_workspace(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    events: Vec<Event>,
) -> Result<(Vec<egui::epaint::ClippedShape>, Vec<String>), StepError> {
    *ft += 0.05;
    let shapes = pump_ui_frame(ctx, WORKSPACE_SCREEN, *ft, events, |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let texts = assert_no_exotic_glyphs(&shapes, "tool_library_editor_tabs")?;
    Ok((shapes, texts))
}

fn click_workspace_label(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    label: &str,
) -> Result<Vec<String>, StepError> {
    let (shapes, _) = pump_workspace(app, ctx, ft, Vec::new())?;
    let rect = find_text_rect(&shapes, label)
        .or_else(|| find_text_rect_containing(&shapes, label))
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "workspace frame missing clickable control '{label}'"
            ))
        })?;
    let (_, _) = pump_workspace(app, ctx, ft, click_primary(rect.center()))?;
    let (_, settled) = pump_workspace(app, ctx, ft, Vec::new())?;
    Ok(settled)
}

fn click_edit_tool_library_submenu(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    item_label: &str,
) -> Result<Vec<String>, StepError> {
    let (shapes0, _) = pump_workspace(app, ctx, ft, Vec::new())?;
    let edit_rect = find_text_rect(&shapes0, "Edit")
        .ok_or_else(|| StepError::Assertion("MenuBar missing 'Edit' menu".to_string()))?;
    let (_, _) = pump_workspace(app, ctx, ft, click_primary(edit_rect.center()))?;
    let (shapes1, _) = pump_workspace(app, ctx, ft, Vec::new())?;
    let tl_menu_rect = find_text_rect(&shapes1, "Tool Library").ok_or_else(|| {
        StepError::Assertion("Edit menu missing 'Tool Library' submenu".to_string())
    })?;
    // Hover + click submenu to expand it cleanly
    let (_, _) = pump_workspace(
        app,
        ctx,
        ft,
        vec![Event::PointerMoved(tl_menu_rect.center())],
    )?;
    let (shapes2, _) = pump_workspace(app, ctx, ft, click_primary(tl_menu_rect.center()))?;
    let item_rect = find_text_rect(&shapes2, item_label)
        .or_else(|| {
            let (s3, _) = pump_workspace(app, ctx, ft, Vec::new()).ok()?;
            find_text_rect(&s3, item_label).or_else(|| find_text_rect_containing(&s3, item_label))
        })
        .ok_or_else(|| {
            StepError::Assertion(format!(
                "Edit -> Tool Library submenu missing item '{item_label}'"
            ))
        })?;
    let (_, _) = pump_workspace(app, ctx, ft, click_primary(item_rect.center()))?;
    let (_, settled) = pump_workspace(app, ctx, ft, Vec::new())?;
    Ok(settled)
}

fn save_active_cam_project_in_temp_dir(world: &mut BddWorld) -> Result<PathBuf, StepError> {
    let work_dir = ensure_temp_work_dir(world)?;
    let proj_dir = work_dir.join("active_cam_job");
    std::fs::create_dir_all(&proj_dir)
        .map_err(|e| StepError::Execution(format!("create project dir: {e}")))?;
    let proj_path = proj_dir.join("shop_job.chip.toml");
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.save_project_file(&proj_path);
    world.gui_state.tool_library_tabs.active_project_dir = Some(proj_dir.clone());
    Ok(proj_dir)
}

// ── Given Steps ─────────────────────────────────────────────────────────────────────────────────

fn given_saved_portable_tool_library_on_disk(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_saved_portable_tool_library_on_disk")?;
    let work_dir = ensure_temp_work_dir(world)?;
    let file_path = work_dir.join("portable_shop.tools.toml");
    let starter = default_starter_tool_library();
    let mut custom = starter.tools[0].clone();
    custom.id = ToolId("portable_carbide_6mm".to_string());
    custom.name = "Portable Carbide 6mm Flat".to_string();
    custom.tool_number = 61;
    custom.length_offset_number = 61;
    custom.diameter_offset_number = 61;
    let lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "Portable Shop Tools".to_string(),
        tools: vec![custom.clone()],
    };
    lib.save_to_path(&file_path)
        .map_err(|e| StepError::Execution(format!("save portable .tools.toml: {e}")))?;

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.portable_file_path = Some(file_path);
    cap.portable_cutter_id = custom.id.0;
    cap.portable_cutter_name = custom.name;
    Ok(())
}

fn given_builtin_starter_tool_library_open_in_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_builtin_starter_tool_library_open_in_tab")?;
    when_open_tool_library_source_into_tab(world, ToolLibrarySourceParam::BuiltInStarter)
}

fn given_unsaved_forked_tool_library_tab_active(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_unsaved_forked_tool_library_tab_active")?;
    let _ = save_active_cam_project_in_temp_dir(world)?;
    given_builtin_starter_tool_library_open_in_tab(world)?;
    when_edit_cutter_parameter_in_active_tab(world)
}

fn given_custom_tool_library_tab_active(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_custom_tool_library_tab_active")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let texts = click_edit_tool_library_submenu(app, &ctx, &mut ft, "New Tool Library")?;
    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.active_source = app.active_tool_library_tab().map(|t| t.source);
    cap.rendered_texts = texts;
    Ok(())
}

fn given_custom_tool_library_tab_with_uncommitted_edit(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_custom_tool_library_tab_with_uncommitted_edit")?;
    given_custom_tool_library_tab_active(world)?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    // Create a cutter, verify initial spindle direction (CW), then switch to CCW.
    let _ = click_workspace_label(app, &ctx, &mut ft, "+ New Cutter")?;
    let before = app
        .active_tool_library_tab()
        .and_then(|tl| tl.library.tools.get(tl.editor.selected_tool_idx))
        .map(|t| t.spindle_direction);
    let _ = click_workspace_label(app, &ctx, &mut ft, "CCW (M4)")?;
    let after = app
        .active_tool_library_tab()
        .and_then(|tl| tl.library.tools.get(tl.editor.selected_tool_idx))
        .map(|t| t.spindle_direction);

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.spindle_before_edit = before;
    cap.spindle_after_edit = after;
    world.gui_state.inspectors_modals.undo_hook = Some(when_undo_active_tool_library_tab);
    Ok(())
}

fn given_tool_library_tab_beside_cam_project_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_tool_library_tab_beside_cam_project_tab")?;
    when_open_tool_library_source_into_tab(world, ToolLibrarySourceParam::GlobalUserTools)
}

fn given_portable_project_linking_tools_file(world: &mut BddWorld) -> Result<(), StepError> {
    let dir = create_private_temp_extract_dir("chip_bdd_p64_m7_portable")
        .map_err(|e| StepError::Execution(format!("create portable dir: {e}")))?;
    std::fs::create_dir_all(dir.join("tools"))
        .map_err(|e| StepError::Execution(format!("create tools subdir: {e}")))?;

    let starter = default_starter_tool_library();
    let embedded_tool = starter.tools[0].clone();
    let mut linked_tool = starter.tools[0].clone();
    linked_tool.id = ToolId("linked_portable_8mm_flat".to_string());
    linked_tool.name = "Linked Portable 8mm Flat".to_string();
    linked_tool.tool_number = 82;
    linked_tool.length_offset_number = 82;
    linked_tool.diameter_offset_number = 82;

    let ext_lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "Linked Shop Library".to_string(),
        tools: vec![linked_tool.clone()],
    };
    ext_lib
        .save_to_path(&dir.join("tools/shop_tools.tools.toml"))
        .map_err(|e| StepError::Execution(format!("save linked .tools.toml: {e}")))?;

    let mut proj = ProjectDocument::new("Portable Tools Project");
    proj.tools.push(embedded_tool.clone());
    proj.set_tools_file(Some("tools/shop_tools.tools.toml".to_string()))
        .map_err(|e| StepError::Execution(format!("set_tools_file: {e}")))?;
    let proj_path = dir.join("project.chip.toml");
    proj.save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save portable project: {e}")))?;

    world.post_state.portable.temp_guard = Some(TempExtractGuard::new(dir.clone()));
    world.post_state.portable.work_dir = Some(dir);
    world.post_state.portable.project_path = Some(proj_path);
    world.gui_state.tool_library_tabs.expected_linked_tool_id = linked_tool.id.0;
    world.gui_state.tool_library_tabs.expected_embedded_tool_id = embedded_tool.id.0;
    Ok(())
}

fn given_project_with_parent_traversal_tools_file(world: &mut BddWorld) -> Result<(), StepError> {
    let dir = create_private_temp_extract_dir("chip_bdd_p64_m7_traversal")
        .map_err(|e| StepError::Execution(format!("create traversal dir: {e}")))?;
    let proj_path = dir.join("traversal_tools.chip.toml");
    let raw = "schema_version = 3\nproject_name = \"Traversal Tools\"\ntools_file = \"../escape.tools.toml\"\n";
    std::fs::write(&proj_path, raw)
        .map_err(|e| StepError::Execution(format!("write traversal project: {e}")))?;

    world.post_state.portable.temp_guard = Some(TempExtractGuard::new(dir.clone()));
    world.post_state.portable.work_dir = Some(dir);
    world.post_state.portable.project_path = Some(proj_path);
    Ok(())
}

fn given_packed_chipz_with_external_tools_file(world: &mut BddWorld) -> Result<(), StepError> {
    given_portable_project_linking_tools_file(world)?;
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let proj = ProjectDocument::load_from_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("load portable project: {e}")))?;
    let archive_path = work_dir.join("packed_tools.chipz");
    let _ = export_chipz_bundle(&proj, proj_path.parent(), &[], &[], &archive_path)
        .map_err(|e| StepError::Execution(format!("export_chipz_bundle: {e}")))?;
    world.post_state.portable.archive_path = Some(archive_path);
    Ok(())
}

// ── When Steps ──────────────────────────────────────────────────────────────────────────────────

fn when_open_tool_library_source_into_tab(
    world: &mut BddWorld,
    source: ToolLibrarySourceParam,
) -> Result<(), StepError> {
    world.require_gui("when_open_tool_library_source_into_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let portable_path = world.gui_state.tool_library_tabs.portable_file_path.clone();
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();

    let item_label = match source {
        ToolLibrarySourceParam::ProjectTools => "Project Tools",
        ToolLibrarySourceParam::GlobalUserTools => "Global User Tools",
        ToolLibrarySourceParam::BuiltInStarter => "Built-In Starter Tools",
        ToolLibrarySourceParam::PortableToolsFile => {
            let p = require_state!(portable_path, "portable_file_path");
            app.queue_headless_file_dialog_response(Some(p));
            "Load Tool Library File (.tools.toml)..."
        }
    };
    let texts = click_edit_tool_library_submenu(app, &ctx, &mut ft, item_label)?;

    let stability = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "tool-library-tab",
        "central_panel",
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
    )?;

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.active_source = app.active_tool_library_tab().map(|t| t.source);
    cap.rendered_texts = if stability.rendered_texts.is_empty() {
        texts
    } else {
        stability.rendered_texts
    };
    cap.tab_stability_drift_px = stability
        .max_width_drift_px
        .max(stability.max_height_drift_px);
    cap.tab_stability_frames = stability.frame_count;
    Ok(())
}

fn when_edit_cutter_parameter_in_active_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_edit_cutter_parameter_in_active_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let baseline_builtin = default_starter_tool_library();
    let app = require_state!(world.gui_state.app.as_mut(), "app");

    // Click the real "CCW (M4)" Spindle Direction toggle in Tool Identity on the active [T] tab.
    let texts = click_workspace_label(app, &ctx, &mut ft, "CCW (M4)")?;
    let tl = require_state!(app.active_tool_library_tab(), "active tool library tab");

    let builtin_after = default_starter_tool_library();
    let builtin_unmodified = builtin_after == baseline_builtin
        && app
            .global_tools()
            .tools
            .iter()
            .filter(|t| baseline_builtin.tool(&t.id).is_some())
            .all(|t| t.spindle_direction == SpindleDirection::Cw);

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.active_source = Some(tl.source);
    cap.forked_from_builtin = tl.forked_from_builtin;
    cap.tab_is_builtin_readonly = tl.is_builtin_readonly_view;
    cap.tab_is_dirty = tl.is_dirty();
    cap.tab_file_path = tl.file_path.clone();
    cap.rendered_texts = texts.clone();
    cap.header_shows_unsaved_path = texts.iter().any(|t| t.contains("Path: Unsaved"));
    cap.builtin_starter_unmodified = builtin_unmodified;
    Ok(())
}

fn when_save_unsaved_tool_library_tab_with_save_as(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_save_unsaved_tool_library_tab_with_save_as")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let proj_dir = require_state!(
        world.gui_state.tool_library_tabs.active_project_dir.clone(),
        "active_project_dir"
    );
    let dest_path = proj_dir.join("forked_starter.tools.toml");

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.clear_last_file_dialog_record();
    app.queue_headless_file_dialog_response(Some(dest_path.clone()));

    let texts = click_workspace_label(app, &ctx, &mut ft, "Save (Ctrl+S)")?;
    let record = app.last_file_dialog_record().cloned();
    let tl = require_state!(app.active_tool_library_tab(), "active tool library tab");

    let loaded_ok = ToolLibrary::load_from_path(&dest_path)
        .ok()
        .is_some_and(|lib| {
            lib.tools
                .iter()
                .any(|t| t.spindle_direction == SpindleDirection::Ccw)
        });
    let expected_path_str = dest_path.display().to_string();

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.save_as_opened = record.as_ref().is_some_and(|r| r.is_save);
    cap.save_as_default_dir = record.as_ref().and_then(|r| r.default_dir.clone());
    cap.save_as_suggested_name = record.as_ref().and_then(|r| r.default_file_name.clone());
    cap.saved_file_path = tl.file_path.clone();
    cap.saved_file_exists_on_disk = dest_path.is_file();
    cap.saved_file_has_edited_cutter = loaded_ok;
    cap.rendered_texts = texts.clone();
    cap.header_shows_saved_path = texts.iter().any(|t| t.contains(&expected_path_str));
    cap.tab_has_unsaved_indicator = texts
        .iter()
        .any(|t| t.contains("Path: Unsaved") || t == "Unsaved *");
    cap.tab_is_dirty = tl.is_dirty();
    Ok(())
}

fn when_open_portable_tool_library_from_workspace(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_portable_tool_library_from_workspace")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let path = require_state!(
        world.gui_state.tool_library_tabs.portable_file_path.clone(),
        "portable_file_path"
    );
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.open_any_path_headless(&path, &ctx);
    let (_, texts) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;
    let tl = require_state!(app.active_tool_library_tab(), "active tool library tab");
    let expected_path_str = path.display().to_string();

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.active_kind = app.active_tab_kind();
    cap.active_source = Some(tl.source);
    cap.tab_file_path = tl.file_path.clone();
    cap.rendered_texts = texts.clone();
    cap.header_shows_saved_path = texts.iter().any(|t| t.contains(&expected_path_str));
    cap.tab_has_unsaved_indicator = texts
        .iter()
        .any(|t| t.contains("Path: Unsaved") || t == "Unsaved *");
    cap.tab_is_dirty = tl.is_dirty();
    Ok(())
}

fn when_undo_active_tool_library_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.undo();
    let after_undo = app
        .active_tool_library_tab()
        .and_then(|tl| tl.library.tools.get(tl.editor.selected_tool_idx))
        .map(|t| t.spindle_direction);
    world.gui_state.tool_library_tabs.spindle_after_undo = after_undo;
    Ok(())
}

fn when_request_close_dirty_tool_library_tab_with_choice(
    world: &mut BddWorld,
    choice: ToolLibraryCloseChoiceParam,
) -> Result<(), StepError> {
    world.require_gui("when_request_close_dirty_tool_library_tab_with_choice")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let proj_dir = require_state!(
        world.gui_state.tool_library_tabs.active_project_dir.clone(),
        "active_project_dir"
    );
    let save_dest = proj_dir.join("close_saved.tools.toml");
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let tab_id = require_state!(app.active_tab_id(), "active tab_id");

    app.request_close_tab(tab_id);
    // Pump 2 frames so auto-sized ModalShell finishes its frame-1 sizing pass.
    let _ = pump_workspace(app, &ctx, &mut ft, Vec::new())?;
    let (modal_shapes, prompt_texts) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;
    let prompt_opened = app.pending_close_action().is_some()
        && (prompt_texts.iter().any(|t| t.contains("Unsaved Changes"))
            || find_text_rect(&modal_shapes, "Save & Close").is_some());

    let btn_label = match choice {
        ToolLibraryCloseChoiceParam::Cancel => "Cancel",
        ToolLibraryCloseChoiceParam::Discard => "Discard",
        ToolLibraryCloseChoiceParam::Save => {
            app.queue_headless_file_dialog_response(Some(save_dest.clone()));
            "Save & Close"
        }
    };
    let btn_rect = find_text_rect(&modal_shapes, btn_label).ok_or_else(|| {
        StepError::Assertion(format!(
            "dirty close prompt modal missing '{btn_label}' button"
        ))
    })?;
    let (_, _) = pump_workspace(app, &ctx, &mut ft, click_primary(btn_rect.center()))?;
    let (_, _) = pump_workspace(app, &ctx, &mut ft, Vec::new())?;

    let still_open = app.tab_summaries().iter().any(|t| t.tab_id == tab_id.0);
    let still_dirty = app
        .tab_summaries()
        .iter()
        .find(|t| t.tab_id == tab_id.0)
        .is_some_and(|t| t.dirty);

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.close_prompt_opened = prompt_opened;
    cap.tab_still_open_after_close = still_open;
    cap.tab_still_dirty_after_close = still_dirty;
    cap.close_saved_file_exists = save_dest.is_file();
    Ok(())
}

fn when_import_fusion_inside_tool_library_tab(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_import_fusion_inside_tool_library_tab")?;
    let ctx = require_ctx(world)?;
    let mut ft = next_ft(world);
    let work_dir = ensure_temp_work_dir(world)?;
    let fusion_path = work_dir.join("shop_fusion.json");
    let fusion_json = r#"{
        "data": [{
            "guid": "p64-m7-fusion-endmill",
            "description": "Fusion Tab 8mm 3F Flat",
            "type": "flat end mill",
            "unit": "millimeters",
            "geometry": { "DC": 8.0, "LCF": 22.0, "SFDM": 8.0, "OAL": 60.0, "NOF": 3 },
            "start-values": { "presets": [{ "name": "Alum 6061", "n": 16000, "v_f": 1600, "v_f_plunge": 400 }] }
        }]
    }"#;
    std::fs::write(&fusion_path, fusion_json)
        .map_err(|e| StepError::Execution(format!("write fusion json: {e}")))?;

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.queue_headless_file_dialog_response(Some(fusion_path));
    let texts = click_workspace_label(app, &ctx, &mut ft, "Import Fusion 360 (.json / .tools)...")?;
    let tl = require_state!(app.active_tool_library_tab(), "active tool library tab");
    let listed = tl
        .library
        .tools
        .iter()
        .any(|t| t.name.contains("Fusion Tab 8mm 3F Flat"))
        && texts.iter().any(|t| t.contains("Fusion Tab 8mm 3F Flat"));

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.fusion_cutter_name = "Fusion Tab 8mm 3F Flat".to_string();
    cap.fusion_cutter_listed = listed;
    cap.tab_is_dirty = tl.is_dirty();
    cap.rendered_texts = texts;
    Ok(())
}

fn when_inspect_tab_bar_with_tool_library_in_theme(
    world: &mut BddWorld,
    theme: WorkspaceThemeKind,
) -> Result<(), StepError> {
    world.require_gui("when_inspect_tab_bar_with_tool_library_in_theme")?;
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
        "tool-library-tab-bar",
        PROJECT_TAB_BAR_PANEL_ID,
        WORKSPACE_SCREEN,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
    )?;

    let cap = &mut world.gui_state.tool_library_tabs;
    cap.frame_time = ft;
    cap.tab_bar_has_t_badge = report.rendered_texts.iter().any(|t| t == "[T]");
    cap.tab_bar_height_drift_px = report.max_height_drift_px;
    cap.tab_bar_frames_measured = report.frame_count;
    cap.tab_bar_missing_glyph_count = report.exotic_glyph_violations.len();
    // Also populate shared tab_bar_exotic_glyph_count for the shared "zero missing glyphs" step.
    world.gui_state.machine_post_tabs.tab_bar_exotic_glyph_count =
        report.exotic_glyph_violations.len();
    Ok(())
}

fn when_load_portable_project_and_inspect_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::LoadPortableToolsProject {
            project_path: proj_path,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::PortableToolsLoaded(obs) = out else {
        return Err(StepError::Execution(
            "unexpected outcome for LoadPortableToolsProject".to_string(),
        ));
    };
    world.gui_state.tool_library_tabs.portable_load_obs = Some(obs);
    Ok(())
}

fn when_validate_portable_project_tools_ref(world: &mut BddWorld) -> Result<(), StepError> {
    let proj_path = require_state!(
        world.post_state.portable.project_path.clone(),
        "project_path"
    );
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::ValidatePortableToolsRef {
            project_path: proj_path,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::RefReject(obs) = out else {
        return Err(StepError::Execution(
            "unexpected outcome for ValidatePortableToolsRef".to_string(),
        ));
    };
    world.gui_state.tool_library_tabs.portable_reject_obs = Some(obs);
    Ok(())
}

fn when_unpack_chipz_and_inspect_tools(world: &mut BddWorld) -> Result<(), StepError> {
    let archive_path = require_state!(
        world.post_state.portable.archive_path.clone(),
        "archive_path"
    );
    let work_dir = require_state!(world.post_state.portable.work_dir.clone(), "work_dir");
    let extract_dir = work_dir.join("isolated_tools_workstation");
    let out = world.driver.portable_profiles_execute(
        PortableProfilesRequest::UnpackChipzAndInspectTools {
            archive_path,
            extract_dir,
        },
    )?;
    world.mark_driver_exercised();
    let PortableProfilesOutcome::PortableToolsLoaded(obs) = out else {
        return Err(StepError::Execution(
            "unexpected outcome for UnpackChipzAndInspectTools".to_string(),
        ));
    };
    world.gui_state.tool_library_tabs.portable_load_obs = Some(obs);
    Ok(())
}

// ── Pure Read-Only Verifiers ────────────────────────────────────────────────────────────────────

pub fn verify_active_tab_has_tool_library_badge(
    snap: &ToolLibraryTabsSnap,
) -> Result<(), StepError> {
    ensure_step!(
        snap.active_kind == Some(TabKind::ToolLibrary),
        "expected active workspace tab kind ToolLibrary, got {:?}",
        snap.active_kind
    );
    ensure_step!(
        snap.rendered_texts.iter().any(|t| t == "[T]"),
        "expected '[T]' document badge in rendered workspace texts"
    );
    Ok(())
}

pub fn verify_tool_library_displays_source(
    snap: &ToolLibraryTabsSnap,
    source: ToolLibrarySourceParam,
) -> Result<(), StepError> {
    let (expected_label, source_matches) = match source {
        ToolLibrarySourceParam::ProjectTools => (
            "Project Tools",
            matches!(
                snap.active_source,
                Some(ToolLibrarySourceKind::ProjectTools { .. })
            ),
        ),
        ToolLibrarySourceParam::GlobalUserTools => (
            "Global User Tools",
            snap.active_source == Some(ToolLibrarySourceKind::GlobalUserTools),
        ),
        ToolLibrarySourceParam::BuiltInStarter => (
            "Built-In Starter Tools",
            snap.active_source == Some(ToolLibrarySourceKind::BuiltInStarter),
        ),
        ToolLibrarySourceParam::PortableToolsFile => (
            "Portable Tool Library",
            snap.active_source == Some(ToolLibrarySourceKind::PortableFile),
        ),
    };
    ensure_step!(
        source_matches,
        "expected active tool library source {source:?}, got {:?}",
        snap.active_source
    );
    ensure_step!(
        snap.rendered_texts.iter().any(|t| t == expected_label),
        "expected header source badge '{expected_label}' in rendered texts"
    );
    Ok(())
}

pub fn verify_tool_library_tab_stability(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.tab_stability_frames >= STABILITY_FRAMES,
        "expected >= {STABILITY_FRAMES} stability frames, measured {}",
        snap.tab_stability_frames
    );
    ensure_step!(
        snap.tab_stability_drift_px <= 1.0,
        "Tool Library tab drifted {:.2} px (> 1.0 px)",
        snap.tab_stability_drift_px
    );
    Ok(())
}

pub fn verify_builtin_starter_forked_dirty(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.forked_from_builtin && !snap.tab_is_builtin_readonly,
        "expected built-in starter tab to fork into an editable custom library"
    );
    ensure_step!(
        snap.tab_is_dirty && snap.tab_file_path.is_none(),
        "expected forked tool library tab to be unsaved (file_path=None) and dirty"
    );
    Ok(())
}

pub fn verify_header_shows_unsaved_path(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.header_shows_unsaved_path,
        "expected active tool library tab header to display 'Path: Unsaved'"
    );
    Ok(())
}

pub fn verify_builtin_starter_unmodified(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.builtin_starter_unmodified,
        "expected built-in starter tool library to remain strictly read-only and unmodified"
    );
    Ok(())
}

pub fn verify_save_as_opened_in_project_dir(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.save_as_opened,
        "expected first-time Save on unsaved tool library tab to open Save As dialog"
    );
    ensure_step!(
        snap.save_as_suggested_name
            .as_deref()
            .is_some_and(|n| n.ends_with(".tools.toml")),
        "expected Save As suggested filename ending with '.tools.toml', got {:?}",
        snap.save_as_suggested_name
    );
    ensure_step!(
        snap.active_project_dir.is_some() && snap.save_as_default_dir == snap.active_project_dir,
        "expected Save As default_dir {:?} to match active project dir {:?}",
        snap.save_as_default_dir,
        snap.active_project_dir
    );
    Ok(())
}

pub fn verify_saved_tools_file_exists(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.saved_file_exists_on_disk && snap.saved_file_has_edited_cutter,
        "expected saved .tools.toml file on disk with the edited cutter"
    );
    Ok(())
}

pub fn verify_header_displays_saved_path(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.saved_file_path.is_some() && snap.header_shows_saved_path,
        "expected active tool library tab header to display saved file path {:?}",
        snap.saved_file_path
    );
    Ok(())
}

pub fn verify_no_unsaved_indicator(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        !snap.tab_is_dirty && !snap.tab_has_unsaved_indicator,
        "expected active tool library tab to be clean with no unsaved indicator"
    );
    Ok(())
}

pub fn verify_loaded_portable_cutters_displayed(
    snap: &ToolLibraryTabsSnap,
) -> Result<(), StepError> {
    ensure_step!(
        snap.active_kind == Some(TabKind::ToolLibrary)
            && !snap.portable_cutter_name.is_empty()
            && snap
                .rendered_texts
                .iter()
                .any(|t| t.contains(&snap.portable_cutter_name)),
        "expected loaded portable cutter '{}' to render in active Tool Library tab",
        snap.portable_cutter_name
    );
    Ok(())
}

pub fn verify_header_displays_loaded_path(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.tab_file_path.is_some()
            && snap.tab_file_path == snap.portable_file_path
            && snap.header_shows_saved_path,
        "expected active tool library tab header to display loaded path {:?}",
        snap.portable_file_path
    );
    Ok(())
}

pub fn verify_tool_library_undo_reverted(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.spindle_before_edit.is_some()
            && snap.spindle_after_edit != snap.spindle_before_edit
            && snap.spindle_after_undo == snap.spindle_before_edit,
        "expected Undo to revert cutter spindle direction (before={:?}, after_edit={:?}, after_undo={:?})",
        snap.spindle_before_edit,
        snap.spindle_after_edit,
        snap.spindle_after_undo
    );
    Ok(())
}

pub fn verify_dirty_close_resolution(
    snap: &ToolLibraryTabsSnap,
    choice: ToolLibraryCloseChoiceParam,
) -> Result<(), StepError> {
    ensure_step!(
        snap.close_prompt_opened,
        "expected unified dirty close confirmation prompt to open"
    );
    match choice {
        ToolLibraryCloseChoiceParam::Cancel => {
            ensure_step!(
                snap.tab_still_open_after_close && snap.tab_still_dirty_after_close,
                "Cancel must keep the dirty Tool Library tab open and dirty"
            );
        }
        ToolLibraryCloseChoiceParam::Discard => {
            ensure_step!(
                !snap.tab_still_open_after_close && !snap.close_saved_file_exists,
                "Discard must close the Tool Library tab without writing to disk"
            );
        }
        ToolLibraryCloseChoiceParam::Save => {
            ensure_step!(
                !snap.tab_still_open_after_close && snap.close_saved_file_exists,
                "Save must write the .tools.toml file to disk and close the Tool Library tab"
            );
        }
    }
    Ok(())
}

pub fn verify_fusion_cutters_listed(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        !snap.fusion_cutter_name.is_empty() && snap.fusion_cutter_listed,
        "expected imported Fusion 360 cutter '{}' to be listed in active Tool Library tab",
        snap.fusion_cutter_name
    );
    Ok(())
}

pub fn verify_tool_library_marked_dirty(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.tab_is_dirty,
        "expected active tool library document tab to be marked dirty"
    );
    Ok(())
}

pub fn verify_tab_bar_t_badge_and_drift(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    ensure_step!(
        snap.tab_bar_has_t_badge,
        "expected workspace tab bar to display '[T]' document badge"
    );
    ensure_step!(
        snap.tab_bar_frames_measured >= STABILITY_FRAMES && snap.tab_bar_height_drift_px <= 1.0,
        "expected tab bar height drift <= 1.0 px across {STABILITY_FRAMES} frames (got {:.2} px over {} frames)",
        snap.tab_bar_height_drift_px,
        snap.tab_bar_frames_measured
    );
    Ok(())
}

pub fn verify_portable_project_resolved_linked_cutters(
    snap: &ToolLibraryTabsSnap,
) -> Result<(), StepError> {
    let obs = require_state!(snap.portable_load_obs.as_ref(), "portable_load_obs");
    ensure_step!(
        obs.tools_file
            .as_deref()
            .is_some_and(|p| p.ends_with(".tools.toml")),
        "expected loaded project to preserve tools_file link, got {:?}",
        obs.tools_file
    );
    ensure_step!(
        !snap.expected_linked_tool_id.is_empty()
            && obs
                .resolved_tool_ids
                .iter()
                .any(|id| id == &snap.expected_linked_tool_id),
        "expected resolved tools {:?} to include linked cutter '{}'",
        obs.resolved_tool_ids,
        snap.expected_linked_tool_id
    );
    Ok(())
}

pub fn verify_portable_project_embedded_tools_intact(
    snap: &ToolLibraryTabsSnap,
) -> Result<(), StepError> {
    let obs = require_state!(snap.portable_load_obs.as_ref(), "portable_load_obs");
    ensure_step!(
        !snap.expected_embedded_tool_id.is_empty()
            && obs
                .embedded_tool_ids
                .iter()
                .any(|id| id == &snap.expected_embedded_tool_id),
        "expected embedded project tools {:?} to remain intact with '{}'",
        obs.embedded_tool_ids,
        snap.expected_embedded_tool_id
    );
    Ok(())
}

pub fn verify_tools_file_parent_traversal_rejected(
    snap: &ToolLibraryTabsSnap,
) -> Result<(), StepError> {
    let obs = require_state!(snap.portable_reject_obs.as_ref(), "portable_reject_obs");
    ensure_step!(
        obs.rejected && obs.error_code == "parent-traversal-in-file-ref",
        "expected parent-traversal-in-file-ref rejection, got rejected={} code='{}' msg='{}'",
        obs.rejected,
        obs.error_code,
        obs.error_message
    );
    Ok(())
}

pub fn verify_chipz_contains_tools_entry(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    let obs = require_state!(snap.portable_pack_obs.as_ref(), "portable_pack_obs");
    ensure_step!(
        obs.archive_entries
            .iter()
            .any(|e| e.starts_with("tools/") && e.ends_with(".tools.toml")),
        "expected .chipz archive entries {:?} to contain tools/*.tools.toml",
        obs.archive_entries
    );
    Ok(())
}

pub fn verify_unpacked_chipz_resolved_tools(snap: &ToolLibraryTabsSnap) -> Result<(), StepError> {
    let obs = require_state!(snap.portable_load_obs.as_ref(), "portable_load_obs");
    ensure_step!(
        obs.tools_file
            .as_deref()
            .is_some_and(|p| p.starts_with("tools/") && p.ends_with(".tools.toml")),
        "expected unpacked project tools_file under tools/*.tools.toml, got {:?}",
        obs.tools_file
    );
    ensure_step!(
        !snap.expected_linked_tool_id.is_empty()
            && obs
                .resolved_tool_ids
                .iter()
                .any(|id| id == &snap.expected_linked_tool_id),
        "expected unpacked project tools {:?} to resolve '{}'",
        obs.resolved_tool_ids,
        snap.expected_linked_tool_id
    );
    Ok(())
}
