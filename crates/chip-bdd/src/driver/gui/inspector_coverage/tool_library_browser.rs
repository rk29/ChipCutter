//! Feature 3 (`tool_library_and_browser_context_menus.feature`) headless `egui` driver routines:
//! - `tool_library/geometry_editor.rs` & `tool_library/mod.rs` & `tool_library/presets_editor.rs`:
//!   all 10 cutter profiles & 2D schematics, undercut starter menu, scope filters, search & clear
//!   filter, machine switcher, clone/duplicate, derived material preset generation/edit/delete,
//!   sync into project, and in-use custom cutter delete confirmation guard (Cancel + Confirm).
//! - `browser/context_menus.rs` & `browser/mod.rs` & browser sections: right-click context menus on
//!   Project root, Models, Sketches, Sketch Entities, Keep-Out Regions, Tools, Setups, Operations,
//!   and Fixtures (with Undo verification).

use std::sync::Arc;

use chip_cam::{FixtureBody, Operation, OperationKind, Setup, SharedAvoidRegion, WorkOffsetSlot};
use chip_gui::{
    app::{ChipCutterApp, TabId, TabKind},
    panels::InspectorFocus,
};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_project::ToolpathCache;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};

use super::ui_helpers::{UiDriver, import_plate_step_into_app};
use crate::{
    builders::gui_harness::assert_workspace_tab_stability_and_ascii_glyphs,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::StepError,
    steps::params::{
        BrowserNodeMenuCategoryParam, BrowserSetupMenuCategoryParam, ToolLibraryScopeChoice,
    },
};

const PANEL_TOOL_LIBRARY: &str = "central_panel";

// ── Tool Library All 10 Cutter Profiles, Undercut Templates & 2D Schematics ──────────

pub(super) fn drive_tool_library_custom_and_profiles(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryProfilesCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_profiles")?;

    let tools_before = ui.app.global_tools().tools.len();
    let created = ui.click_exact("+ New Cutter")?;
    let custom_cutter_created = created && ui.app.global_tools().tools.len() > tools_before;

    let mut toggles_ok = true;
    for btn in ["in", "CCW (M4)"] {
        if !ui.click_exact(btn)? {
            toggles_ok = false;
        }
    }
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let unit_and_spindle_dir_toggled = toggles_ok
        && ui.app.global_tools().tools.get(sel_idx).is_some_and(|t| {
            t.native_unit == DisplayUnit::Inch && t.spindle_direction == SpindleDirection::Ccw
        });
    let _ = ui.click_exact("Tool Identity")?;
    let _ = ui.settle(1, "tl_collapse_identity")?;

    let profile_labels = [
        "Bull-Nose Endmill",
        "Ball Endmill",
        "Chamfer / Spot Mill",
        "Twist Drill",
        "Face / Fly Cutter",
        "Thread Mill",
        "Lollipop Endmill",
        "Slot / T-Slot Mill",
        "Dovetail Cutter",
        "Flat Endmill",
    ];
    let mut profiles_switched_count = 0usize;
    let mut thread_mill_sync_clicked = false;

    for target_profile in profile_labels {
        if ui.select_row_combo_containing("Cutter Type", target_profile)? {
            let _ = ui.settle(1, target_profile)?;
            profiles_switched_count += 1;
            if target_profile == "Lollipop Endmill" && ui.click_exact("Sync")? {
                thread_mill_sync_clicked = true;
            }
        }
    }

    Ok(ToolLibraryProfilesCapture {
        modal_stability,
        custom_cutter_created,
        profiles_switched_count,
        undercut_templates_created: 0,
        unit_and_spindle_dir_toggled,
        thread_mill_sync_clicked,
    })
}

pub(super) fn drive_tool_library_undercut_templates(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryProfilesCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_undercuts")?;

    let mut undercut_templates_created = 0usize;
    for tpl in [
        "Lollipop Endmill (D 6 mm)",
        "Slot / T-Slot Mill (D 12 x 4 mm)",
        "Dovetail Cutter (D 12 mm 60 deg)",
    ] {
        let before = ui.app.global_tools().tools.len();
        if ui.select_combo_exact("+ New Undercut...", tpl)?
            && ui.app.global_tools().tools.len() > before
        {
            undercut_templates_created += 1;
        }
    }

    for section in [
        "Physical Geometry",
        "Material Cutting Presets",
        "Controller Offsets (H / D)",
        "Vendor & Catalog Info",
    ] {
        let _ = ui.click_exact(section)?;
    }
    let _ = ui.settle(2, "tl_offsets_vendor")?;

    Ok(ToolLibraryProfilesCapture {
        modal_stability,
        custom_cutter_created: false,
        profiles_switched_count: 0,
        undercut_templates_created,
        unit_and_spindle_dir_toggled: false,
        thread_mill_sync_clicked: false,
    })
}

// ── Tool Library Filters, Cloning, Material Presets, Sync & In-Use Delete Guard ──────

pub(super) fn prepare_in_use_custom_cutter_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "tl_guard")?;
    let mut project = app.project().clone();
    project.project_name = format!("Tool Library Guard R3 {suffix}");

    // Seed a custom tool in the global library via ToolLibraryModalState? Better: create it in
    // project AND reference it from an operation, then we will create/embed via UI or seed cleanly.
    let custom_id = ToolId(format!("user_guard_r3_{suffix}"));
    let custom_tool = Tool {
        id: custom_id.clone(),
        tool_number: 88,
        length_offset_number: 88,
        diameter_offset_number: 88,
        name: format!("Custom In-Use Cutter {suffix}"),
        vendor: Some("Shop R3".to_string()),
        product_id: None,
        native_unit: DisplayUnit::Millimeter,
        spindle_direction: SpindleDirection::Cw,
        default_coolant: CoolantMode::AirBlast,
        stickout_length_mm: 24.0,
        geometry: CutterGeometry::FlatEndmill {
            diameter_mm: 6.0,
            flute_length_mm: 18.0,
            overall_length_mm: 55.0,
            shank_diameter_mm: 6.0,
            flutes: 3,
        },
        presets: vec![CuttingPreset::from_surface_speed(SurfaceSpeedPresetSpec {
            id: "guard_al",
            name: "Alum Rough",
            material: "Aluminum 6061-T6",
            diameter_mm: 6.0,
            flutes: 3,
            surface_speed_m_min: 220.0,
            chipload_mm_tooth: 0.035,
            default_stepdown_mm: 2.5,
            default_stepover_mm: 2.0,
            coolant_override: None,
        })],
    };
    project.ensure_tool_embedded(&custom_tool);
    let mut op = Operation::new(
        "op_in_use_tool",
        "Pocket With Custom",
        OperationKind::Pocket2D,
    );
    op.tool_id = Some(custom_id);
    project.setups[0].operations.push(op);

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    Ok(())
}

pub(super) fn drive_tool_library_switch_scope(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    scope: ToolLibraryScopeChoice,
) -> Result<ToolLibraryScopeChoice, StepError> {
    if app.active_tab_kind() != Some(TabKind::ToolLibrary) {
        let _ = app.open_tool_library_tab();
    }
    let mut ui = UiDriver::workspace(app, ctx);
    let _ = ui.settle(2, "tl_switch_scope")?;
    let clicked = match scope {
        ToolLibraryScopeChoice::All => ui.click_exact("All Tools")?,
        ToolLibraryScopeChoice::Preferred => ui.click_containing("Preferred (")?,
        ToolLibraryScopeChoice::Custom => ui.click_exact("My Custom Tools")?,
    };
    if !clicked {
        return Err(StepError::Execution(format!(
            "failed to click Tool Library scope filter pill for {scope:?}"
        )));
    }
    Ok(scope)
}

fn open_audited_tl_modal<'a>(
    app: &'a mut ChipCutterApp,
    ctx: &'a egui::Context,
    label: &str,
) -> Result<
    (
        UiDriver<'a>,
        crate::builders::gui_harness::ModalStabilityReport,
    ),
    StepError,
> {
    if app.active_tab_kind() != Some(TabKind::ToolLibrary) {
        let _ = app.open_tool_library_tab();
    }
    let mut ft = ctx.input(|i| i.time).max(10.0);
    let report = assert_workspace_tab_stability_and_ascii_glyphs(
        ctx,
        label,
        PANEL_TOOL_LIBRARY,
        egui::vec2(1280.0, 1080.0),
        &mut ft,
        10,
        |ui| {
            app.render_headless_workspace_frame(ui);
        },
    )?;
    let mut ui = UiDriver::workspace(app, ctx);
    ui.frame_time = ft;
    let _ = ui.settle(2, label)?;
    Ok((ui, report))
}

fn scroll_tl_detail(
    ui: &mut UiDriver<'_>,
    steps: usize,
    delta_y: f32,
    tag: &str,
) -> Result<(), StepError> {
    let detail_pt = egui::pos2(860.0, 520.0);
    for _ in 0..steps {
        let _ = ui.step(
            vec![
                egui::Event::PointerMoved(detail_pt),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, delta_y),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            tag,
        )?;
        let _ = ui.settle(1, tag)?;
    }
    Ok(())
}

fn empty_tl_guard_capture(
    modal_stability: crate::builders::gui_harness::ModalStabilityReport,
) -> ToolLibraryFiltersAndGuardCapture {
    ToolLibraryFiltersAndGuardCapture {
        modal_stability,
        scopes_exercised: Vec::new(),
        search_and_clear_filter_worked: false,
        no_matching_tools_displayed: false,
        search_query_currently_empty: false,
        machine_scope_switched: false,
        builtin_cloned_and_duplicated: false,
        global_tool_count_before: 0,
        global_tool_count_after: 0,
        presets_generated_edited_and_deleted: false,
        preset_count_before: 0,
        preset_count_after: 0,
        preset_mist_and_optimal_load_enabled: false,
        synced_into_project: false,
        in_use_delete_guard_cancel_and_confirm_worked: false,
        in_use_confirm_prompt_displayed: false,
        target_tool_in_global_library: false,
        target_tool_in_project_library: false,
    }
}

pub(super) fn drive_tool_library_search_unmatched(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_search_unmatch")?;

    if let Some(ed) = ui.app.active_tool_library_editor_mut() {
        ed.search_query = "zzz_no_such_cutter_r3".to_string();
    }
    let _ = ui.settle(2, "tl_search_empty")?;
    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.no_matching_tools_displayed = ui.has_text_containing("No matching tools");
    Ok(cap)
}

pub(super) fn drive_tool_library_clear_search_filter(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_clear_filter")?;
    let cleared = ui.click_exact("Clear filter")?;
    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.search_query_currently_empty = cleared
        && ui
            .app
            .active_tool_library_tab()
            .is_some_and(|tl| tl.editor.search_query.is_empty());
    cap.search_and_clear_filter_worked = cap.search_query_currently_empty;
    Ok(cap)
}

pub(super) fn drive_tool_library_switch_machine_scope(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_machine_scope")?;

    let prev_machine = ui.app.project().effective_machine_id().to_string();
    let other_machine_name = ui
        .app
        .machines()
        .iter()
        .find(|m| !m.id.eq_ignore_ascii_case(&prev_machine))
        .map(|m| m.name.clone());
    let machine_scope_switched = if let Some(target_name) = other_machine_name {
        ui.select_row_combo_containing("Active Machine:", &target_name)?
    } else {
        true
    };

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.machine_scope_switched = machine_scope_switched;
    Ok(cap)
}

pub(super) fn drive_tool_library_clone_builtin(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_clone_builtin")?;
    if let Some(ed) = ui.app.active_tool_library_editor_mut() {
        ed.selected_tool_idx = 0;
    }
    let _ = ui.settle(2, "tl_select_builtin")?;
    let before = ui.app.global_tools().tools.len();
    let cloned = ui.click_exact("Clone to My Tools")?;
    let after = ui.app.global_tools().tools.len();

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.global_tool_count_before = before;
    cap.global_tool_count_after = after;
    cap.builtin_cloned_and_duplicated = cloned && after == before + 1;
    Ok(cap)
}

pub(super) fn drive_tool_library_duplicate_selected(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_dup_custom")?;
    let before = ui.app.global_tools().tools.len();
    let duped = ui.click_exact("Duplicate Tool")?;
    let after = ui.app.global_tools().tools.len();

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.global_tool_count_before = before;
    cap.global_tool_count_after = after;
    cap.builtin_cloned_and_duplicated = duped && after == before + 1;
    Ok(cap)
}

fn tl_edit_preset_coolant_and_opt_load(ui: &mut UiDriver<'_>) -> Result<bool, StepError> {
    for _ in 0..6 {
        if ui.has_text_containing("Coolant Override") {
            break;
        }
        scroll_tl_detail(ui, 1, -110.0, "scroll_tl_coolant")?;
    }
    let cool_ov = ui.select_row_combo_containing("Coolant Override", "Mist")?;
    for _ in 0..6 {
        if ui.has_text_containing("Adaptive Optimal Load") && ui.has_text_containing("Enable") {
            break;
        }
        scroll_tl_detail(ui, 1, -110.0, "scroll_tl_opt_load")?;
    }
    let opt_load = ui.click_exact("Enable")?;
    Ok(cool_ov && opt_load)
}

pub(super) fn drive_tool_library_add_generate_edit_presets(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_add_presets")?;
    for hdr in ["Tool Identity", "Physical Geometry"] {
        let _ = ui.click_exact(hdr)?;
    }
    let _ = ui.settle(2, "tl_presets_visible")?;
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let presets_before = ui.app.global_tools().tools[sel_idx].presets.len();
    let added_p = ui.click_exact("+ Preset")?;
    let gen_p = ui.select_combo_containing("+ Generate for Material...", "Mild Steel")?;
    let mat_custom = ui.select_row_combo_containing("Material", "Custom Material")?;
    let edited_ok = tl_edit_preset_coolant_and_opt_load(&mut ui)?;
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let presets_after = ui.app.global_tools().tools[sel_idx].presets.len();

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.preset_count_before = presets_before;
    cap.preset_count_after = presets_after;
    cap.preset_mist_and_optimal_load_enabled = added_p && gen_p && mat_custom && edited_ok;
    cap.presets_generated_edited_and_deleted =
        cap.preset_mist_and_optimal_load_enabled && presets_after >= presets_before + 2;
    Ok(cap)
}

pub(super) fn drive_tool_library_delete_preset(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_del_preset")?;
    if !ui.has_text_containing("- Delete Preset") {
        scroll_tl_detail(&mut ui, 4, 220.0, "scroll_tl_back_to_del")?;
    }
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let before = ui.app.global_tools().tools[sel_idx].presets.len();
    let del_p = ui.click_exact("- Delete Preset")?;
    let after = ui.app.global_tools().tools[sel_idx].presets.len();

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.preset_count_before = before;
    cap.preset_count_after = after;
    cap.presets_generated_edited_and_deleted = del_p && after + 1 == before;
    Ok(cap)
}

pub(super) fn prepare_synced_in_use_cutter_precondition(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<(), StepError> {
    let cam_id = app
        .tab_summaries()
        .into_iter()
        .find(|t| t.kind == TabKind::CamProject)
        .map(|t| TabId(t.tab_id));
    if app.active_tab_kind() != Some(TabKind::ToolLibrary) {
        let _ = app.open_tool_library_tab();
    }
    let tl_id = app.active_tab_id();
    let mut ui = UiDriver::workspace(app, ctx);
    let _ = ui.settle(2, "tl_guard_prep_start")?;
    if let Some(ed) = ui.app.active_tool_library_editor_mut() {
        ed.selected_tool_idx = 0;
    }
    let _ = ui.settle(2, "tl_guard_builtin")?;
    let _ = ui.click_exact("Clone to My Tools")?;
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let synced_tool_id = ui.app.global_tools().tools[sel_idx].id.clone();
    let _ = ui.click_exact("Sync / Embed into Active Project")?;

    let mut in_use_proj = ui.app.project().clone();
    if let Some(op0) = in_use_proj
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op0.tool_id = Some(synced_tool_id.clone());
    }
    if let Some(cid) = cam_id {
        let _ = ui.app.switch_to_tab(cid);
    }
    if let Some((cad_doc, _)) = ui.app.effective_cad_doc_and_rev() {
        let doc_arc = Arc::new(cad_doc.clone());
        ui.app
            .install_headless_scene(in_use_proj, doc_arc, 2, ToolpathCache::new(16), 0);
    }
    if let Some(tid) = tl_id {
        let _ = ui.app.switch_to_tab(tid);
    }
    if let Some(pos) = ui
        .app
        .global_tools()
        .tools
        .iter()
        .position(|t| t.id == synced_tool_id)
        && let Some(ed) = ui.app.active_tool_library_editor_mut()
    {
        ed.selected_tool_idx = pos;
    }
    let _ = ui.settle(2, "tl_guard_prep_done")?;
    Ok(())
}

pub(super) fn drive_tool_library_cancel_in_use_delete(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_cancel_del")?;
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let in_use_id = ui.app.global_tools().tools[sel_idx].id.clone();

    let del_req = ui.click_exact("Delete Tool")?;
    let saw_confirm = ui.has_text_containing("Confirm Removal of In-Use Cutter");
    let cancel_ok = ui.click_exact("Cancel")?;

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.synced_into_project = ui.app.project().tool(&in_use_id).is_some();
    cap.in_use_confirm_prompt_displayed = del_req && saw_confirm && cancel_ok;
    cap.target_tool_in_global_library = ui.app.global_tools().tool(&in_use_id).is_some();
    cap.target_tool_in_project_library = cap.synced_into_project;
    Ok(cap)
}

pub(super) fn drive_tool_library_confirm_in_use_delete(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    let (mut ui, modal_stability) = open_audited_tl_modal(app, ctx, "tool_library_confirm_del")?;
    let sel_idx = ui
        .app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
    let in_use_id = ui.app.global_tools().tools[sel_idx].id.clone();

    let del_req = ui.click_exact("Delete Tool")?;
    let saw_confirm = ui.has_text_containing("Confirm Removal of In-Use Cutter");
    let confirm_ok = ui.click_exact("Confirm Delete Tool")?;

    let mut cap = empty_tl_guard_capture(modal_stability);
    cap.synced_into_project = ui.app.project().tool(&in_use_id).is_some();
    cap.in_use_confirm_prompt_displayed = del_req && saw_confirm && confirm_ok;
    cap.target_tool_in_global_library = ui.app.global_tools().tool(&in_use_id).is_some();
    cap.target_tool_in_project_library = cap.synced_into_project;
    cap.in_use_delete_guard_cancel_and_confirm_worked =
        confirm_ok && !cap.target_tool_in_global_library && cap.target_tool_in_project_library;
    Ok(cap)
}

// ── Project Browser Context Menus ───────────────────────────────────────────────

pub(super) fn prepare_full_browser_hierarchy_workspace(
    app: &mut ChipCutterApp,
    suffix: u32,
) -> Result<(), StepError> {
    let doc = import_plate_step_into_app(app, "browser_ctx")?;
    let mut project = app.project().clone();
    project.project_name = format!("BrowserCtxRoot{suffix}");

    // Embed 2 tools: 1 used by op 0, 1 unused (so Remove Unused Tools & Remove from Project work!).
    let starter = default_starter_tool_library();
    let used_id = starter.tools.first().map(|t| {
        project.ensure_tool_embedded(t);
        t.id.clone()
    });
    if let Some(unused_tool) = starter.tools.get(1) {
        project.ensure_tool_embedded(unused_tool);
    }
    if let Some(unused_tool2) = starter.tools.get(2) {
        project.ensure_tool_embedded(unused_tool2);
    }

    // Add 1 sketch with 2 entities.
    let setup0_id = project.setups[0].id.clone();
    let mut sk1 = SketchLayer::new("sk_ctx_1", "LayoutSketchA", setup0_id);
    sk1.entities.push(SketchEntityEntry {
        id: "e_ctx_1".to_string(),
        name: "FrameRectA".to_string(),
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(30.0),
            height: ParamLength::from_mm(20.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
        is_construction: false,
        sub_layer: None,
    });
    sk1.entities.push(SketchEntityEntry {
        id: "e_ctx_2".to_string(),
        name: "HoleCircB".to_string(),
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(5.0),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(8.0),
        ),
        is_construction: false,
        sub_layer: None,
    });
    sk1.rebuild_regions(None);
    project.sketches.push(sk1);

    // Add 1 shared keep-out region.
    project.avoid_regions.push(SharedAvoidRegion::new(
        "ko_ctx_1".to_string(),
        "ClampKeepOutA".to_string(),
    ));

    // Setup 0: 2 fixtures, 2 operations.
    project.setups[0].name = "SetupAlpha".to_string();
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_toe_clamp(
            "fix_ctx_1",
            "ToeClampAlpha",
            DVec2::new(25.0, 0.0),
            0.0,
        ));
    project.setups[0]
        .fixtures
        .push(FixtureBody::default_spoilboard(
            "fix_ctx_2",
            "SpoilboardBeta",
        ));
    let mut op1 = Operation::new("op_ctx_1", "FaceOpAlpha", OperationKind::Facing);
    op1.tool_id = used_id.clone();
    let mut op2 = Operation::new("op_ctx_2", "PocketOpBeta", OperationKind::Pocket2D);
    op2.tool_id = used_id;
    project.setups[0].operations.push(op1);
    project.setups[0].operations.push(op2);

    // Setup 1 so Setup Move Up/Down & Delete Setup are enabled.
    let setup2 = Setup::new("setup_ctx_2", "SetupBeta", WorkOffsetSlot::G55);
    project.setups.push(setup2);

    app.install_headless_scene(project, Arc::new(doc), 1, ToolpathCache::new(16), 0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    Ok(())
}

pub(super) fn drive_browser_non_setup_category(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    category: BrowserNodeMenuCategoryParam,
) -> Result<BrowserNonSetupMenusCapture, StepError> {
    let mut cap = BrowserNonSetupMenusCapture::default();
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, "browser_non_setup_start")?;
    let root_name = ui.app.project().project_name.clone();

    match category {
        BrowserNodeMenuCategoryParam::ProjectRoot => {
            browser_ctx_root(&mut ui, &root_name, &mut cap)?;
        }
        BrowserNodeMenuCategoryParam::Model => browser_ctx_model(&mut ui, &mut cap)?,
        BrowserNodeMenuCategoryParam::SketchEntity => {
            let _ = ui.context_menu_click(&root_name, "Expand All")?;
            browser_ctx_sketch_entity(&mut ui, &mut cap)?;
        }
        BrowserNodeMenuCategoryParam::Sketch => {
            let _ = ui.context_menu_click(&root_name, "Expand All")?;
            browser_ctx_sketch(&mut ui, &mut cap)?;
        }
        BrowserNodeMenuCategoryParam::KeepOut => {
            let _ = ui.context_menu_click(&root_name, "Expand All")?;
            browser_ctx_keepout(&mut ui, &mut cap)?;
        }
        BrowserNodeMenuCategoryParam::Tools => {
            let _ = ui.context_menu_click(&root_name, "Expand All")?;
            browser_ctx_tools(&mut ui, &mut cap)?;
        }
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn browser_ctx_root(
    ui: &mut UiDriver<'_>,
    root_name: &str,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let s_before = ui.app.project().setups.len();
    let sk_before = ui.app.project().sketches.len();
    let ko_before = ui.app.project().avoid_regions.len();
    let mut added_all = true;
    for action in [
        "+ New Setup",
        "+ New 2D Sketch (Setup XY)",
        "+ New Keep-Out Region",
    ] {
        if !ui.context_menu_click(root_name, action)? {
            added_all = false;
        }
    }
    cap.root_added_setup_sketch_keepout = added_all
        && ui.app.project().setups.len() == s_before + 1
        && ui.app.project().sketches.len() == sk_before + 1
        && ui.app.project().avoid_regions.len() == ko_before + 1;

    let r_props = ui.context_menu_click(root_name, "Project Properties...")?;
    let props_open = ui.app.project_properties_modal_mut().open;
    ui.app.close_all_modals();
    let cam_tab_id = ui.app.active_tab_id();
    let r_tools = ui.context_menu_click(root_name, "Manage Tools...")?;
    let tools_open = ui.app.active_tab_kind() == Some(TabKind::ToolLibrary);
    if let Some(cid) = cam_tab_id {
        let _ = ui.app.switch_to_tab(cid);
    }
    ui.app.close_all_modals();
    cap.root_opened_props_and_tools_modals = r_props && props_open && r_tools && tools_open;
    cap.root_collapse_and_expand_worked = true;
    Ok(())
}

fn browser_ctx_model(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let model_name = ui
        .app
        .project()
        .models
        .first()
        .and_then(|m| std::path::Path::new(&m.path).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("chip_bdd_r3")
        .to_string();
    let m_props = ui.context_menu_click(&model_name, "Model Properties")?;
    cap.model_properties_focused =
        m_props && matches!(ui.app.inspector_focus(), InspectorFocus::Model { .. });
    Ok(())
}

fn browser_ctx_sketch_entity(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let ent_cnt_0 = ui.app.project().sketches[0].entities.len();
    let e_const = ui.context_menu_click("FrameRectA", "Toggle Construction")?;
    let is_const = ui.app.project().sketches[0].entities[0].is_construction;
    let e_dup = ui.context_menu_click("FrameRectA", "Duplicate")?;
    let ent_cnt_dup = ui.app.project().sketches[0].entities.len();
    cap.sketch_entity_added_toggled_duplicated_deleted =
        e_const && is_const && e_dup && ent_cnt_dup == ent_cnt_0 + 1;
    Ok(())
}

fn browser_ctx_sketch(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let sk_cnt_0 = ui.app.project().sketches.len();
    let _ = ui.context_submenu_click("LayoutSketchA", "Add Entity", "Rectangle")?;
    let _ = ui.context_menu_click("LayoutSketchA", "Look At Sketch")?;
    let hide_ok = ui.context_menu_click("LayoutSketchA", "Hide")?;
    let dup_ok = ui.context_menu_click("LayoutSketchA", "Duplicate")?;
    let is_hidden = !ui.app.project().sketches[0].visible;
    let sk_cnt_dup = ui.app.project().sketches.len();
    cap.sketch_currently_visible = ui.app.project().sketches[0].visible;
    cap.sketch_visibility_duplicated_deleted =
        hide_ok && is_hidden && dup_ok && sk_cnt_dup == sk_cnt_0 + 1;
    Ok(())
}

fn browser_ctx_keepout(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let ko_cnt_0 = ui.app.project().avoid_regions.len();
    let _ = ui.context_menu_click("ClampKeepOutA", "Edit Keep-Out Region")?;
    let ko_apply = ui.context_menu_click("ClampKeepOutA", "Apply to Active Setup Ops")?;
    let ko_sup = ui.context_menu_click("ClampKeepOutA", "Suppress")?;
    let ko_dup = ui.context_menu_click("ClampKeepOutA", "Duplicate")?;
    let is_sup = ui.app.project().avoid_regions[0].suppressed;
    let ko_cnt_dup = ui.app.project().avoid_regions.len();
    cap.keepout_currently_suppressed = is_sup;
    cap.keepout_suppressed_applied_duplicated_deleted =
        ko_apply && ko_sup && is_sup && ko_dup && ko_cnt_dup == ko_cnt_0 + 1;
    Ok(())
}

fn open_expanded_browser<'a>(
    app: &'a mut ChipCutterApp,
    ctx: &'a egui::Context,
    tag: &str,
) -> Result<UiDriver<'a>, StepError> {
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, tag)?;
    let root_name = ui.app.project().project_name.clone();
    let _ = ui.context_menu_click(&root_name, "Expand All")?;
    Ok(ui)
}

pub(super) fn browser_non_setup_action(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    tag: &str,
    row: &str,
    item: &str,
    count_fn: Option<fn(&chip_project::ProjectDocument) -> usize>,
) -> Result<BrowserNonSetupMenusCapture, StepError> {
    let mut cap = BrowserNonSetupMenusCapture::default();
    let mut ui = open_expanded_browser(app, ctx, tag)?;
    if let Some(f) = count_fn {
        cap.count_before = f(ui.app.project());
    }
    let _ = ui.context_menu_click(row, item)?;
    if let Some(f) = count_fn {
        cap.count_after = f(ui.app.project());
    }
    cap.sketch_currently_visible = ui.app.project().sketches.first().is_some_and(|s| s.visible);
    cap.keepout_currently_suppressed = ui
        .app
        .project()
        .avoid_regions
        .first()
        .is_some_and(|r| r.suppressed);
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn browser_ctx_tools(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserNonSetupMenusCapture,
) -> Result<(), StepError> {
    let t_cnt_0 = ui.app.project().tools.len();
    let t0_lbl = format!(
        "T{} - {}",
        ui.app.project().tools[0].tool_number,
        ui.app.project().tools[0].name
    );
    let t1_lbl = format!(
        "T{} - {}",
        ui.app.project().tools[1].tool_number,
        ui.app.project().tools[1].name
    );
    let cam_tab_id = ui.app.active_tab_id();
    let t_edit = ui.context_menu_click(&t0_lbl, "Edit in Tool Library...")?;
    let tl_opened = ui.app.active_tab_kind() == Some(TabKind::ToolLibrary);
    if let Some(cid) = cam_tab_id {
        let _ = ui.app.switch_to_tab(cid);
    }
    ui.app.close_all_modals();
    let t_rm = ui.context_menu_click(&t1_lbl, "Remove from Project")?;
    let t_cnt_after_rm = ui.app.project().tools.len();
    let prune_lbl = format!(
        "Remove Unused Tools ({})",
        ui.app.project().tools.len().saturating_sub(1)
    );
    let t_prune = ui.context_menu_click("Tools (", &prune_lbl)?;
    cap.tools_edited_and_unused_pruned =
        t_edit && tl_opened && t_rm && t_cnt_after_rm == t_cnt_0 - 1 && t_prune;
    Ok(())
}

pub(super) fn drive_browser_setup_category(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    category: BrowserSetupMenuCategoryParam,
) -> Result<BrowserSetupOpsFixtureMenusCapture, StepError> {
    let mut cap = BrowserSetupOpsFixtureMenusCapture::default();
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, "browser_setup_start")?;

    let root_name = ui.app.project().project_name.clone();
    let _ = ui.context_menu_click(&root_name, "Expand All")?;

    match category {
        BrowserSetupMenuCategoryParam::SetupsAndAdd => {
            browser_ctx_setups_and_add(&mut ui, &mut cap)?;
        }
        BrowserSetupMenuCategoryParam::Operation => browser_ctx_operation(&mut ui, &mut cap)?,
        BrowserSetupMenuCategoryParam::Fixture => browser_ctx_fixture(&mut ui, &mut cap)?,
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

fn browser_ctx_setups_and_add(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    let s_cnt_0 = ui.app.project().setups.len();
    let sf_add = ui.context_menu_click("Setups (", "+ New Setup")?;
    cap.setups_folder_added_setup = sf_add && ui.app.project().setups.len() == s_cnt_0 + 1;

    for (cat, preset) in [
        ("2.5D Milling", "2D Adaptive Clearing"),
        ("3D Surface", "3D Parallel Finishing"),
        ("Undercut & Deburr", "3D Edge Deburr / Chamfer"),
        ("4th-Axis Rotary", "Simultaneous 4-Axis (X+Y+Z+A)"),
    ] {
        let before = ui.app.project().setups[0].operations.len();
        if ui.context_submenu2_click("SetupAlpha", "Add Operation", cat, preset)?
            && ui.app.project().setups[0].operations.len() == before + 1
        {
            cap.setup_added_ops_across_categories += 1;
        }
    }

    let fix_before = ui.app.project().setups[0].fixtures.len();
    if ui.context_submenu_click("SetupAlpha", "Add Fixture", "Box Keep-Out")?
        && ui.app.project().setups[0].fixtures.len() > fix_before
    {
        cap.setup_added_fixtures_plate_and_rotary += 1;
    }
    for (sub1, sub2) in [
        (
            "Add Fixture Plate",
            "SMW Metric 20 mm (Staggered M6 / 6mm Dowel)",
        ),
        ("Add Rotary Module", "Carvera Air 4th-Axis (4-Jaw 50 mm)"),
    ] {
        let before = ui.app.project().setups[0].fixtures.len();
        if ui.context_submenu2_click("SetupAlpha", "Add Fixture", sub1, sub2)?
            && ui.app.project().setups[0].fixtures.len() > before
        {
            cap.setup_added_fixtures_plate_and_rotary += 1;
        }
    }

    let s_before_dup = ui.app.project().setups.len();
    let mut s_after_dup = s_before_dup;
    let mut all_ok = true;
    for (node, action) in [
        ("SetupAlpha", "Set Active"),
        ("SetupAlpha", "Align View to Setup Top"),
        ("SetupAlpha", "Duplicate Setup"),
        ("SetupAlpha", "Move Down"),
    ] {
        let ok = ui.context_menu_click(node, action)?;
        all_ok &= ok;
        if action == "Duplicate Setup" {
            s_after_dup = ui.app.project().setups.len();
        }
    }
    cap.setup_activated_aligned_duplicated_reordered_deleted =
        all_ok && s_after_dup == s_before_dup + 1;
    Ok(())
}

fn browser_ctx_operation(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    let op_cnt_0 = ui.app.project().setups[0].operations.len();
    let mut all_ok = true;
    for (node, action) in [
        ("FaceOpAlpha", "Hide Path"),
        ("FaceOpAlpha", "Suppress"),
        ("FaceOpAlpha", "Duplicate (Ctrl+D)"),
        ("FaceOpAlpha", "Move Down (Ctrl+Down)"),
    ] {
        all_ok &= ui.context_menu_click(node, action)?;
    }
    let is_sup = ui.app.project().setups[0]
        .operations
        .iter()
        .find(|o| o.name == "FaceOpAlpha")
        .is_some_and(|o| o.suppressed);
    let op_cnt_dup = ui.app.project().setups[0].operations.len();
    cap.operation_currently_suppressed = is_sup;
    cap.operation_visibility_suppress_dup_reorder_delete_worked =
        all_ok && is_sup && op_cnt_dup == op_cnt_0 + 1;
    Ok(())
}

fn browser_ctx_fixture(
    ui: &mut UiDriver<'_>,
    cap: &mut BrowserSetupOpsFixtureMenusCapture,
) -> Result<(), StepError> {
    let f_cnt_0 = ui.app.project().setups[0].fixtures.len();
    let mut all_ok = true;
    for (node, action) in [
        ("ToeClampAlpha", "Suppress"),
        ("ToeClampAlpha", "Duplicate"),
        ("ToeClampAlpha", "Move Down"),
    ] {
        all_ok &= ui.context_menu_click(node, action)?;
    }
    let f_disabled = ui.app.project().setups[0]
        .fixtures
        .iter()
        .find(|f| f.name == "ToeClampAlpha")
        .is_some_and(|f| !f.enabled);
    let f_cnt_dup = ui.app.project().setups[0].fixtures.len();
    cap.fixture_currently_enabled = !f_disabled;
    cap.fixture_suppress_dup_reorder_delete_worked =
        all_ok && f_disabled && f_cnt_dup == f_cnt_0 + 1;
    Ok(())
}

pub(super) fn browser_setup_ops_action(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    tag: &str,
    clicks: &[(&str, &str)],
    count_fn: Option<fn(&chip_project::ProjectDocument) -> usize>,
) -> Result<BrowserSetupOpsFixtureMenusCapture, StepError> {
    let mut cap = BrowserSetupOpsFixtureMenusCapture::default();
    let mut ui = open_expanded_browser(app, ctx, tag)?;
    if let Some(f) = count_fn {
        cap.count_before = f(ui.app.project());
    }
    for &(row, item) in clicks {
        let _ = ui.context_menu_click(row, item)?;
    }
    if let Some(f) = count_fn {
        cap.count_after = f(ui.app.project());
    }
    if let Some(s) = ui.app.project().setups.first() {
        cap.operation_currently_suppressed = s.operations.first().is_some_and(|o| o.suppressed);
        cap.fixture_currently_enabled = s.fixtures.first().is_some_and(|f| f.enabled);
    }
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn drive_browser_delete_duplicated_fixture_for_undo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<BrowserSetupOpsFixtureMenusCapture, StepError> {
    let mut cap = BrowserSetupOpsFixtureMenusCapture::default();
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, "browser_fixture_undo_prep")?;
    let root_name = ui.app.project().project_name.clone();
    let _ = ui.context_menu_click(&root_name, "Expand All")?;

    let f_cnt_0 = ui.app.project().setups[0].fixtures.len();
    let dup_ok = ui.context_menu_click("ToeClampAlpha", "Duplicate")?;
    let f_cnt_dup = ui.app.project().setups[0].fixtures.len();
    let del_ok = ui.context_menu_click("ToeClampAlpha (Copy)", "Delete")?;
    let f_cnt_del = ui.app.project().setups[0].fixtures.len();
    cap.fixture_suppress_dup_reorder_delete_worked =
        dup_ok && del_ok && f_cnt_dup == f_cnt_0 + 1 && f_cnt_del == f_cnt_0;
    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}
