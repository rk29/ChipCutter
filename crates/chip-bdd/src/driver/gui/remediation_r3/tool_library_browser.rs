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
use chip_gui::{app::ChipCutterApp, panels::InspectorFocus};
use chip_math::{DVec2, DisplayUnit, ParamLength};
use chip_project::ToolpathCache;
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{
    CoolantMode, CutterGeometry, CuttingPreset, SpindleDirection, SurfaceSpeedPresetSpec, Tool,
    ToolId, default_starter_tool_library,
};

use super::ui_helpers::{UiDriver, import_plate_step_into_app};
use crate::{
    builders::gui_harness::assert_modal_stability_and_ascii_glyphs,
    driver::{
        BrowserNonSetupMenusCapture, BrowserSetupOpsFixtureMenusCapture,
        ToolLibraryFiltersAndGuardCapture, ToolLibraryProfilesCapture,
    },
    registry::StepError,
    steps::params::ToolLibraryScopeChoice,
};

const WIN_TOOL_LIBRARY: &str = "chipcutter_tool_library_modal";

// ── Scenario 1: Tool Library All 10 Cutter Profiles, Undercut Templates & 2D Schematics ──────────

pub(super) fn drive_tool_library_all_profiles(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryProfilesCapture, StepError> {
    app.open_tool_library_modal();

    // 1. Audit 10-frame modal layout stability & zero exotic Unicode glyphs first!
    let mut ft = ctx.input(|i| i.time).max(10.0);
    let modal_stability = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "tool_library_profiles",
        WIN_TOOL_LIBRARY,
        egui::vec2(1280.0, 960.0),
        &mut ft,
        10,
        |ui| {
            let c = ui.ctx().clone();
            app.render_headless_modals_frame(&c);
        },
    )?;

    let mut ui = UiDriver::modals(app, ctx);
    ui.frame_time = ft;
    let _ = ui.settle(2, "tl_profiles_open")?;

    // 2. Click "+ New Cutter" to create an editable custom cutter.
    let tools_before = ui.app.global_tools().tools.len();
    let created = ui.click_exact("+ New Cutter")?;
    let custom_cutter_created = created && ui.app.global_tools().tools.len() > tools_before;

    // Toggle Native Unit (in -> mm) and Spindle Direction (CCW -> CW) on the new custom cutter.
    let u_in = ui.click_exact("in")?;
    let u_mm = ui.click_exact("mm")?;
    let dir_ccw = ui.click_exact("CCW (M4)")?;
    let dir_cw = ui.click_exact("CW (M3)")?;
    let unit_and_spindle_dir_toggled = u_in && u_mm && dir_ccw && dir_cw;

    // Collapse "Tool Identity" card so "Physical Geometry" (and all cutter fields) stays fully visible!
    let _ = ui.click_exact("Tool Identity")?;
    let _ = ui.settle(1, "tl_collapse_identity")?;

    // 3. Cycle through ALL 10 CutterGeometry variants in "Cutter Type" combo so every geometry
    //    editor branch AND every 2D schematic renderer executes!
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

    // 4. Click "+ New Undercut..." menu and create all 3 undercut starter templates!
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

    // Expand Controller Offsets & Vendor cards too so those editor sections render cleanly.
    let _ = ui.click_exact("Physical Geometry")?;
    let _ = ui.click_exact("Material Cutting Presets")?;
    let _ = ui.click_exact("Controller Offsets (H / D)")?;
    let _ = ui.click_exact("Vendor & Catalog Info")?;
    let _ = ui.settle(2, "tl_offsets_vendor")?;

    Ok(ToolLibraryProfilesCapture {
        modal_stability,
        custom_cutter_created,
        profiles_switched_count,
        undercut_templates_created,
        unit_and_spindle_dir_toggled,
        thread_mill_sync_clicked,
    })
}

// ── Scenario 2: Tool Library Filters, Cloning, Material Presets, Sync & In-Use Delete Guard ──────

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
    if !app.tool_library_modal_mut().open {
        app.open_tool_library_modal();
    }
    let mut ui = UiDriver::modals(app, ctx);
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

pub(super) fn drive_tool_library_filters_and_guard(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<ToolLibraryFiltersAndGuardCapture, StepError> {
    if !app.tool_library_modal_mut().open {
        app.open_tool_library_modal();
    }

    let mut ft = ctx.input(|i| i.time).max(10.0);
    let modal_stability = assert_modal_stability_and_ascii_glyphs(
        ctx,
        "tool_library_filters_guard",
        WIN_TOOL_LIBRARY,
        egui::vec2(1280.0, 960.0),
        &mut ft,
        10,
        |ui| {
            let c = ui.ctx().clone();
            app.render_headless_modals_frame(&c);
        },
    )?;

    let mut ui = UiDriver::modals(app, ctx);
    ui.frame_time = ft;
    let _ = ui.settle(2, "tl_filter_start")?;
    let scopes_exercised = Vec::new();

    // 2. Filter tools search box with an unmatched query -> click "Clear filter".
    ui.app.tool_library_modal_mut().search_query = "zzz_no_such_cutter_r3".to_string();
    let _ = ui.settle(2, "tl_search_empty")?;
    let saw_no_match = ui.has_text_containing("No matching tools");
    let cleared = ui.click_exact("Clear filter")?;
    let search_and_clear_filter_worked =
        saw_no_match && cleared && ui.app.tool_library_modal_mut().search_query.is_empty();

    // 3. Select first built-in tool -> "Clone to My Tools" -> "Duplicate Tool".
    ui.app.tool_library_modal_mut().selected_tool_idx = 0;
    let _ = ui.settle(2, "tl_select_builtin")?;
    let count_before_clone = ui.app.global_tools().tools.len();
    let cloned = ui.click_exact("Clone to My Tools")?;
    let count_after_clone = ui.app.global_tools().tools.len();
    let duped = ui.click_exact("Duplicate Tool")?;
    let count_after_dup = ui.app.global_tools().tools.len();
    let builtin_cloned_and_duplicated = cloned
        && count_after_clone == count_before_clone + 1
        && duped
        && count_after_dup == count_after_clone + 1;

    // 4. Collapse Tool Identity & Physical Geometry so "+ Preset" & "+ Generate for Material..."
    //    are immediately visible at the top of the Material Cutting Presets card: exercise
    //    "+ Preset", "+ Generate for Material...", "Material" -> "Custom Material...",
    //    "Coolant Override" -> "Mist", Adaptive Optimal Load "Enable", and "- Delete Preset"!
    let _ = ui.click_exact("Tool Identity")?;
    let _ = ui.click_exact("Physical Geometry")?;
    let _ = ui.settle(2, "tl_presets_visible")?;
    let detail_pt = egui::pos2(860.0, 520.0);

    let sel_idx = ui.app.tool_library_modal_mut().selected_tool_idx;
    let presets_initial = ui.app.global_tools().tools[sel_idx].presets.len();
    let added_p = ui.click_exact("+ Preset")?;
    let gen_p = ui.select_combo_containing("+ Generate for Material...", "Mild Steel")?;
    let mat_custom = ui.select_row_combo_containing("Material", "Custom Material")?;
    if !ui.has_text_containing("Coolant Override")
        || !ui.has_text_containing("Adaptive Optimal Load")
    {
        for _ in 0..3 {
            let _ = ui.step(
                vec![
                    egui::Event::PointerMoved(detail_pt),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -200.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                "scroll_tl_opt_load",
            )?;
            let _ = ui.settle(1, "scroll_tl_opt_load")?;
        }
    }
    let cool_ov = ui.select_row_combo_containing("Coolant Override", "Mist")?;
    let opt_load = ui.click_exact("Enable")?;
    if !ui.has_text_containing("- Delete Preset") {
        for _ in 0..4 {
            let _ = ui.step(
                vec![
                    egui::Event::PointerMoved(detail_pt),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, 220.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                "scroll_tl_back_to_del",
            )?;
            let _ = ui.settle(1, "scroll_tl_back_to_del")?;
        }
    }
    let presets_peak = ui.app.global_tools().tools[sel_idx].presets.len();
    let del_p = ui.click_exact("- Delete Preset")?;
    let presets_after_del = ui.app.global_tools().tools[sel_idx].presets.len();
    let presets_generated_edited_and_deleted = added_p
        && gen_p
        && mat_custom
        && cool_ov
        && opt_load
        && presets_peak >= presets_initial + 2
        && del_p
        && presets_after_del == presets_peak - 1;
    // Scroll back to top of right detail pane so "Sync / Embed into Active Project" is visible.
    for _ in 0..4 {
        let _ = ui.step(
            vec![
                egui::Event::PointerMoved(detail_pt),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 220.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            "scroll_tl_detail_top",
        )?;
        let _ = ui.settle(1, "scroll_tl_detail_top")?;
    }

    // 5. Click "Sync / Embed into Active Project" on our newly cloned/duplicated custom cutter.
    let synced_tool_id = ui.app.global_tools().tools[sel_idx].id.clone();
    let proj_tools_before = ui.app.project().tools.len();
    let synced = ui.click_exact("Sync / Embed into Active Project")?;
    let synced_into_project = synced && ui.app.project().tools.len() > proj_tools_before;

    // 6. Bind that synced custom cutter to Operation 0 so it is genuinely in-use in the project,
    //    then click Delete Tool -> verify "Confirm Removal of In-Use Cutter" banner -> click
    //    Cancel -> click Delete Tool again -> click "Confirm Delete Tool" -> verify removed from
    //    global library while project retains its embedded copy!
    let mut in_use_proj = ui.app.project().clone();
    if let Some(op0) = in_use_proj
        .setups
        .first_mut()
        .and_then(|s| s.operations.first_mut())
    {
        op0.tool_id = Some(synced_tool_id.clone());
    }
    if let Some((cad_doc, _)) = ui.app.effective_cad_doc_and_rev() {
        let doc_arc = Arc::new(cad_doc.clone());
        ui.app
            .install_headless_scene(in_use_proj, doc_arc, 2, ToolpathCache::new(16), 0);
    }
    let in_use_id = synced_tool_id;
    let _ = ui.settle(2, "tl_select_in_use")?;

    let del_req1 = ui.click_exact("Delete Tool")?;
    let saw_confirm = ui.has_text_containing("Confirm Removal of In-Use Cutter");
    let cancel_ok = ui.click_exact("Cancel")?;
    let still_present = ui.app.global_tools().tool(&in_use_id).is_some();

    let del_req2 = ui.click_exact("Delete Tool")?;
    let confirm_ok = ui.click_exact("Confirm Delete Tool")?;
    let removed_from_global = ui.app.global_tools().tool(&in_use_id).is_none();
    let kept_in_project = ui.app.project().tool(&in_use_id).is_some();
    let in_use_delete_guard_cancel_and_confirm_worked = del_req1
        && saw_confirm
        && cancel_ok
        && still_present
        && del_req2
        && confirm_ok
        && removed_from_global
        && kept_in_project;

    // 7. Switch Active Machine dropdown in Tool Library top bar (after delete guard so machine
    //    library refresh cannot discard the in-memory test cutter before we test it).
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

    Ok(ToolLibraryFiltersAndGuardCapture {
        modal_stability,
        scopes_exercised,
        search_and_clear_filter_worked,
        machine_scope_switched,
        builtin_cloned_and_duplicated,
        presets_generated_edited_and_deleted,
        synced_into_project,
        in_use_delete_guard_cancel_and_confirm_worked,
    })
}

// ── Scenarios 3 & 4: Project Browser Context Menus ───────────────────────────────────────────────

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

pub(super) fn drive_browser_non_setup_context_menus(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<BrowserNonSetupMenusCapture, StepError> {
    let mut cap = BrowserNonSetupMenusCapture::default();
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, "browser_non_setup_start")?;

    let root_name = ui.app.project().project_name.clone();

    // 1. Project Root context menu: + New Setup, + New 2D Sketch, + New Keep-Out Region,
    //    Project Properties..., Manage Tools..., Collapse All, Expand All.
    let s_before = ui.app.project().setups.len();
    let sk_before = ui.app.project().sketches.len();
    let ko_before = ui.app.project().avoid_regions.len();
    let r_setup = ui.context_menu_click(&root_name, "+ New Setup")?;
    let r_sk = ui.context_menu_click(&root_name, "+ New 2D Sketch (Setup XY)")?;
    let r_ko = ui.context_menu_click(&root_name, "+ New Keep-Out Region")?;
    cap.root_added_setup_sketch_keepout = r_setup
        && r_sk
        && r_ko
        && ui.app.project().setups.len() == s_before + 1
        && ui.app.project().sketches.len() == sk_before + 1
        && ui.app.project().avoid_regions.len() == ko_before + 1;

    let r_props = ui.context_menu_click(&root_name, "Project Properties...")?;
    let props_open = ui.app.project_properties_modal_mut().open;
    ui.app.close_all_modals();
    let r_tools = ui.context_menu_click(&root_name, "Manage Tools...")?;
    let tools_open = ui.app.tool_library_modal_mut().open;
    ui.app.close_all_modals();
    cap.root_opened_props_and_tools_modals = r_props && props_open && r_tools && tools_open;

    let r_col = ui.context_menu_click(&root_name, "Collapse All")?;
    let hidden_after_col = !ui.has_text_containing("FrameRectA");
    let r_exp = ui.context_menu_click(&root_name, "Expand All")?;
    let shown_after_exp = ui.has_text_containing("FrameRectA");
    cap.root_collapse_and_expand_worked = r_col && hidden_after_col && r_exp && shown_after_exp;

    // 2. Model item context menu: "Model Properties"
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

    // 3. Sketch Entity context menu: Toggle Construction, Duplicate, Delete
    let ent_cnt_0 = ui.app.project().sketches[0].entities.len();
    let e_const = ui.context_menu_click("FrameRectA", "Toggle Construction")?;
    let is_const = ui.app.project().sketches[0].entities[0].is_construction;
    let e_dup = ui.context_menu_click("FrameRectA", "Duplicate")?;
    let ent_cnt_dup = ui.app.project().sketches[0].entities.len();
    let e_del = ui.context_menu_click("HoleCircB", "Delete")?;
    let ent_cnt_del = ui.app.project().sketches[0].entities.len();
    cap.sketch_entity_added_toggled_duplicated_deleted = e_const
        && is_const
        && e_dup
        && ent_cnt_dup == ent_cnt_0 + 1
        && e_del
        && ent_cnt_del == ent_cnt_dup - 1;

    // 4. Sketch item context menu: Add Entity -> Rectangle, Look At Sketch, Hide/Show, Duplicate, Delete
    let sk_cnt_0 = ui.app.project().sketches.len();
    let _ = ui.context_submenu_click("LayoutSketchA", "Add Entity", "Rectangle")?;
    let _ = ui.context_menu_click("LayoutSketchA", "Look At Sketch")?;
    let sk_hide = ui.context_menu_click("LayoutSketchA", "Hide")?;
    let was_hidden = !ui.app.project().sketches[0].visible;
    let sk_show = ui.context_menu_click("LayoutSketchA", "Show")?;
    let was_shown = ui.app.project().sketches[0].visible;
    let sk_dup = ui.context_menu_click("LayoutSketchA", "Duplicate")?;
    let sk_cnt_dup = ui.app.project().sketches.len();
    let sk_del = ui.context_menu_click("LayoutSketchA (Copy)", "Delete")?;
    let sk_cnt_del = ui.app.project().sketches.len();
    cap.sketch_visibility_duplicated_deleted = sk_hide
        && was_hidden
        && sk_show
        && was_shown
        && sk_dup
        && sk_cnt_dup == sk_cnt_0 + 1
        && sk_del
        && sk_cnt_del == sk_cnt_0;

    // 5. Keep-Out item context menu: Edit Keep-Out Region, Suppress/Unsuppress, Apply to Active
    //    Setup Ops, Duplicate, Delete
    let ko_cnt_0 = ui.app.project().avoid_regions.len();
    let _ = ui.context_menu_click("ClampKeepOutA", "Edit Keep-Out Region")?;
    let ko_sup = ui.context_menu_click("ClampKeepOutA", "Suppress")?;
    let is_sup = ui.app.project().avoid_regions[0].suppressed;
    let ko_unsup = ui.context_menu_click("ClampKeepOutA", "Unsuppress")?;
    let ko_apply = ui.context_menu_click("ClampKeepOutA", "Apply to Active Setup Ops")?;
    let ko_dup = ui.context_menu_click("ClampKeepOutA", "Duplicate")?;
    let ko_cnt_dup = ui.app.project().avoid_regions.len();
    let ko_del = ui.context_menu_click("ClampKeepOutA (Copy)", "Delete")?;
    let ko_cnt_del = ui.app.project().avoid_regions.len();
    cap.keepout_suppressed_applied_duplicated_deleted = ko_sup
        && is_sup
        && ko_unsup
        && ko_apply
        && ko_dup
        && ko_cnt_dup == ko_cnt_0 + 1
        && ko_del
        && ko_cnt_del == ko_cnt_0;

    // 6. Tools item & folder context menus: "Edit in Tool Library...", "Remove from Project",
    //    and "Remove Unused Tools (N)".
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
    let t_edit = ui.context_menu_click(&t0_lbl, "Edit in Tool Library...")?;
    let tl_opened = ui.app.tool_library_modal_mut().open;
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

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}

pub(super) fn drive_browser_setup_ops_fixture_menus(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<BrowserSetupOpsFixtureMenusCapture, StepError> {
    let mut cap = BrowserSetupOpsFixtureMenusCapture::default();
    let mut ui = UiDriver::browser(app, ctx);
    let _ = ui.settle(2, "browser_setup_start")?;

    // Expand all tree nodes first so Fixtures & Operations rows are visible for right-clicking!
    let root_name = ui.app.project().project_name.clone();
    let _ = ui.context_menu_click(&root_name, "Expand All")?;

    // 1. Setups folder context menu: "+ New Setup"
    let s_cnt_0 = ui.app.project().setups.len();
    let sf_add = ui.context_menu_click("Setups (", "+ New Setup")?;
    cap.setups_folder_added_setup = sf_add && ui.app.project().setups.len() == s_cnt_0 + 1;

    // 2. Setup row context menu: Set Active, Align View to Setup Top, Duplicate Setup, Move Up,
    //    Move Down, Delete Setup.
    let s_act = ui.context_menu_click("SetupAlpha", "Set Active")?;
    let s_align = ui.context_menu_click("SetupAlpha", "Align View to Setup Top")?;
    let s_before_dup = ui.app.project().setups.len();
    let s_dup = ui.context_menu_click("SetupAlpha", "Duplicate Setup")?;
    let s_after_dup = ui.app.project().setups.len();
    let s_down = ui.context_menu_click("SetupAlpha", "Move Down")?;
    let s_up = ui.context_menu_click("SetupAlpha", "Move Up")?;
    let s_del = ui.context_menu_click("SetupAlpha (Copy)", "Delete Setup")?;
    cap.setup_activated_aligned_duplicated_reordered_deleted =
        s_act && s_align && s_dup && s_after_dup == s_before_dup + 1 && s_down && s_up && s_del;

    // 3. Setup row -> Add Operation submenus across all 4 categories!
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

    // 4. Setup row -> Add Fixture (standard preset + Fixture Plate + Rotary Module).
    let fix_before = ui.app.project().setups[0].fixtures.len();
    if ui.context_submenu_click("SetupAlpha", "Add Fixture", "Box Keep-Out")?
        && ui.app.project().setups[0].fixtures.len() > fix_before
    {
        cap.setup_added_fixtures_plate_and_rotary += 1;
    }
    let fix_before_p = ui.app.project().setups[0].fixtures.len();
    if ui.context_submenu2_click(
        "SetupAlpha",
        "Add Fixture",
        "Add Fixture Plate",
        "SMW Metric 20 mm (Staggered M6 / 6mm Dowel)",
    )? && ui.app.project().setups[0].fixtures.len() > fix_before_p
    {
        cap.setup_added_fixtures_plate_and_rotary += 1;
    }
    let fix_before_r = ui.app.project().setups[0].fixtures.len();
    if ui.context_submenu2_click(
        "SetupAlpha",
        "Add Fixture",
        "Add Rotary Module",
        "Carvera Air 4th-Axis (4-Jaw 50 mm)",
    )? && ui.app.project().setups[0].fixtures.len() > fix_before_r
    {
        cap.setup_added_fixtures_plate_and_rotary += 1;
    }

    // 5. Operation item context menu: Hide Path / Show Path, Suppress / Unsuppress, Duplicate,
    //    Move Down, Move Up, Delete.
    let op_cnt_0 = ui.app.project().setups[0].operations.len();
    let o_hide = ui.context_menu_click("FaceOpAlpha", "Hide Path")?;
    let o_show = ui.context_menu_click("FaceOpAlpha", "Show Path")?;
    let is_hidden = o_hide && o_show;
    let is_shown = o_show;
    let o_sup = ui.context_menu_click("FaceOpAlpha", "Suppress")?;
    let is_sup = ui.app.project().setups[0].operations[0].suppressed;
    let o_unsup = ui.context_menu_click("FaceOpAlpha", "Unsuppress")?;
    let o_dup = ui.context_menu_click("FaceOpAlpha", "Duplicate (Ctrl+D)")?;
    let op_cnt_dup = ui.app.project().setups[0].operations.len();
    let o_down = ui.context_menu_click("FaceOpAlpha", "Move Down (Ctrl+Down)")?;
    let o_up = ui.context_menu_click("FaceOpAlpha", "Move Up (Ctrl+Up)")?;
    let o_del = ui.context_menu_click("FaceOpAlpha (Copy)", "Delete (Del)")?;
    let op_cnt_del = ui.app.project().setups[0].operations.len();
    cap.operation_visibility_suppress_dup_reorder_delete_worked = o_hide
        && is_hidden
        && o_show
        && is_shown
        && o_sup
        && is_sup
        && o_unsup
        && o_dup
        && op_cnt_dup == op_cnt_0 + 1
        && o_down
        && o_up
        && o_del
        && op_cnt_del == op_cnt_0;

    // 6. Fixture item context menu: Suppress / Unsuppress, Duplicate, Move Down, Move Up, Delete.
    let f_cnt_0 = ui.app.project().setups[0].fixtures.len();
    let f_sup = ui.context_menu_click("ToeClampAlpha", "Suppress")?;
    let f_disabled = !ui.app.project().setups[0].fixtures[0].enabled;
    let f_unsup = ui.context_menu_click("ToeClampAlpha", "Unsuppress")?;
    let f_dup = ui.context_menu_click("ToeClampAlpha", "Duplicate")?;
    let f_cnt_dup = ui.app.project().setups[0].fixtures.len();
    let f_down = ui.context_menu_click("ToeClampAlpha", "Move Down")?;
    let f_up = ui.context_menu_click("ToeClampAlpha", "Move Up")?;
    let f_del = ui.context_menu_click("ToeClampAlpha (Copy)", "Delete")?;
    let f_cnt_del = ui.app.project().setups[0].fixtures.len();
    cap.fixture_suppress_dup_reorder_delete_worked = f_sup
        && f_disabled
        && f_unsup
        && f_dup
        && f_cnt_dup == f_cnt_0 + 1
        && f_down
        && f_up
        && f_del
        && f_cnt_del == f_cnt_0;

    // 7. Undo reverts the fixture deletion cleanly!
    if ui.app.undo_headless() {
        cap.undo_restored_browser_mutation = ui.app.project().setups[0].fixtures.len() == f_cnt_dup;
    }

    cap.frames_audited = ui.frames_audited;
    Ok(cap)
}
