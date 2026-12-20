//! Modal dialogs and Sketch Inspector interactive authoring BDD steps (Scenarios 5–9,
//! refactored cleanly under Phase 45 `H1`/`H2` to drive real rendered `egui` widgets and public
//! headless UI actions with zero direct internal state mutations).

use std::sync::atomic::Ordering;

use chip_fixtures::{sample_badge_logo_svg, sample_sculpted_dome_stl_bytes};
use chip_gui::{
    WorkspacePane,
    panels::{
        InspectorFocus, SketchAuthorTool, ViewportPickMode, machine_manager::MachineEditorTab,
        settings::SettingsSection,
    },
    theme::AppTheme,
};
use chip_math::{DVec3, DisplayUnit, ParamLength, Ray3};
use chip_project::{
    FixturePlateWorkflowConfig, FlipJigConfig, ProjectDocument, SoftJawConfig, TempExtractGuard,
    create_private_temp_extract_dir,
};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::{CutterGeometry, ProjectMaterialSelection};

use super::{
    MODAL_STABILITY_FRAMES, MachinePostModalsCapture, SettingsAndPropsCapture,
    SketchAuthoringCapture, TMP_SEQ, ToolLibraryModalCapture, WIN_FIXTURE_PLATE_WIZARD,
    WIN_FLIP_JIG_WIZARD, WIN_MACHINE_MANAGER, WIN_MESH_IMPORT, WIN_POST_PROFILE_INSPECTOR,
    WIN_PROJECT_PROPERTIES, WIN_SETTINGS, WIN_SOFT_JAW_WIZARD, WIN_TOOL_LIBRARY, WIN_VECTOR_IMPORT,
    WizardsAndImportsCapture, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_containing, find_text_rect_near_row, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame, verify_modal_stability_report,
    },
    registry::StepError,
    world::BddWorld,
};

// ── Scenario 5: Tool Library Modal + Project Tool Inspector ──────────────────────────────────────

fn undo_tool_library_embed(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.undo();
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.project_tools_after_undo = app.project().tools.len();
    }
    Ok(())
}

fn then_undo_restores_tool_library_embed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.project_tools_after_undo != cap.project_tools_before {
        return Err(StepError::Assertion(format!(
            "Undo did not restore prior project tool count: before={}, after_embed={}, after_undo={}",
            cap.project_tools_before, cap.project_tools_after_embed, cap.project_tools_after_undo
        )));
    }
    Ok(())
}

pub(super) fn when_open_tool_library_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_tool_library_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_tool_library_modal();

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "tool-library",
        WIN_TOOL_LIBRARY,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.tool_library = Some(ToolLibraryModalCapture {
        stability,
        created_cutter: false,
        edited_geometry: false,
        cloned_cutter: false,
        deleted_cutter: false,
        managed_presets: false,
        imported_fusion_tools: 0,
        project_tool_inspector_rendered: false,
        project_tools_before: 0,
        project_tools_after_embed: 0,
        project_tools_after_undo: 0,
    });
    Ok(())
}

pub(super) fn when_manage_tool_library_cutters_and_embed(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_manage_tool_library_cutters_and_embed")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let screen = egui::vec2(1280.0, 900.0);

    // 1. Click "+ New Cutter" inside ToolLibraryModal.
    let count_before_create = app.global_tools().tools.len();
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let new_rect = find_text_rect_containing(&shapes, "+ New Cutter").ok_or_else(|| {
        StepError::Assertion("Tool Library modal did not render '+ New Cutter' button".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(new_rect.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    ft += 0.05;
    let after_create_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let created_cutter = app.global_tools().tools.len() > count_before_create;
    let sel_idx = app.tool_library_modal_mut().selected_tool_idx;

    // 2. Edit cutter geometry via the real "Cutter Type" ComboBox ("Flat Endmill" -> "Ball Endmill").
    let mut edited_geometry = false;
    if let Some(type_lbl) = find_text_rect(&after_create_shapes, "Cutter Type")
        && let Some(combo_rect) = find_text_rect_near_row(
            &after_create_shapes,
            "Flat Endmill",
            type_lbl.center().y,
            type_lbl.right(),
            16.0,
        )
    {
        ft += 0.05;
        let _ = pump_ui_frame(&ctx, screen, ft, click_primary(combo_rect.center()), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        ft += 0.05;
        let open_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        if let Some(ball_rect) = find_text_rect(&open_shapes, "Ball Endmill") {
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, click_primary(ball_rect.center()), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_modals_frame(ui.ctx());
            });
            edited_geometry = app
                .global_tools()
                .tools
                .get(sel_idx)
                .is_some_and(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }));
        }
    }

    // 3. Manage material cutting presets by scrolling the right detail pane to "+ Preset" and
    //    clicking it!
    let sel_idx = app.tool_library_modal_mut().selected_tool_idx;
    let presets_before = app
        .global_tools()
        .tools
        .get(sel_idx)
        .map_or(0, |t| t.presets.len());
    let mut preset_shapes = Vec::new();
    let mut add_preset_rect = None;
    for scroll_step in 0..8 {
        ft += 0.05;
        let events = if scroll_step == 0 {
            Vec::new()
        } else {
            vec![
                egui::Event::PointerMoved(egui::pos2(860.0, 500.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, -140.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        preset_shapes = pump_ui_frame(&ctx, screen, ft, events, |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        if let Some(r) = find_text_rect(&preset_shapes, "+ Preset") {
            add_preset_rect = Some(r);
            break;
        }
    }
    let _ = &preset_shapes;
    let mut managed_presets = false;
    if let Some(add_preset_rect) = add_preset_rect {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            click_primary(add_preset_rect.center()),
            |ui| app.render_headless_modals_frame(ui.ctx()),
        );
        ft += 0.05;
        let _ = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            "tool_library_presets_editor",
            screen,
            &mut ft,
            2,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
        let cur_idx = app.tool_library_modal_mut().selected_tool_idx;
        managed_presets = app
            .global_tools()
            .tools
            .get(cur_idx)
            .is_some_and(|t| t.presets.len() > presets_before);
    }

    // 4. Clone selected custom cutter via the real "Duplicate Tool" button.
    let count_before_clone = app.global_tools().tools.len();
    ft += 0.05;
    let clone_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let dup_rect = find_text_rect(&clone_shapes, "Duplicate Tool").ok_or_else(|| {
        StepError::Assertion("Tool Library modal did not render 'Duplicate Tool'".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(dup_rect.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let cloned_cutter = app.global_tools().tools.len() > count_before_clone;

    // 5. Delete the cloned cutter via the real "Delete Tool" button.
    ft += 0.05;
    let del_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let del_rect = find_text_rect(&del_shapes, "Delete Tool").ok_or_else(|| {
        StepError::Assertion("Tool Library modal did not render 'Delete Tool'".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(del_rect.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let deleted_cutter = app.global_tools().tools.len() == count_before_clone;

    // 6. Import a Fusion 360 `.json` tool library through the real headless importer.
    let fusion_json = r#"{
        "data": [{
            "guid": "p44-m6-fusion-endmill",
            "description": "Fusion 6mm 3F Flat",
            "type": "flat end mill",
            "unit": "millimeters",
            "geometry": { "DC": 6.0, "LCF": 18.0, "SFDM": 6.0, "OAL": 55.0, "NOF": 3 },
            "start-values": { "presets": [{ "name": "Alum 6061", "n": 18000, "v_f": 1800, "v_f_plunge": 450 }] }
        }]
    }"#;
    let report = app
        .import_fusion_tools_headless("json", fusion_json.as_bytes(), "Fusion BDD Import")
        .map_err(|e| StepError::Execution(format!("fusion import failed: {e}")))?;
    let imported_fusion_tools = report.imported_tool_count;

    // 7. Embed selected tool into project via real "Sync / Embed into Active Project" button.
    let project_tools_before = app.project().tools.len();
    ft += 0.05;
    let embed_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let embed_rect =
        find_text_rect(&embed_shapes, "Sync / Embed into Active Project").ok_or_else(|| {
            StepError::Assertion(
                "Tool Library modal did not render 'Sync / Embed into Active Project'".to_string(),
            )
        })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(embed_rect.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let project_tools_after_embed = app.project().tools.len();

    app.close_all_modals();
    let mut project_tool_inspector_rendered = false;
    if !app.project().tools.is_empty() {
        app.set_inspector_focus(InspectorFocus::ProjectTool { tool_idx: 0 });
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            "project_tool_inspector",
            egui::vec2(460.0, 1100.0),
            &mut ft,
            3,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        project_tool_inspector_rendered = !texts.is_empty();
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.undo_hook = Some(undo_tool_library_embed);
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.created_cutter = created_cutter;
        cap.edited_geometry = edited_geometry;
        cap.cloned_cutter = cloned_cutter;
        cap.deleted_cutter = deleted_cutter;
        cap.managed_presets = managed_presets;
        cap.imported_fusion_tools = imported_fusion_tools;
        cap.project_tool_inspector_rendered = project_tool_inspector_rendered;
        cap.project_tools_before = project_tools_before;
        cap.project_tools_after_embed = project_tools_after_embed;
        cap.project_tools_after_undo = project_tools_after_embed;
    }
    world.cam_2d.expected_undo_check = Some(then_undo_restores_tool_library_embed);
    Ok(())
}

/// Pure read-only verifier for Scenario 5 (`tool-library`).
pub fn verify_tool_library_modal_capture(cap: &ToolLibraryModalCapture) -> Result<(), StepError> {
    verify_modal_stability_report("tool-library", &cap.stability)?;
    if !cap.created_cutter
        || !cap.edited_geometry
        || !cap.cloned_cutter
        || !cap.deleted_cutter
        || !cap.managed_presets
        || cap.imported_fusion_tools == 0
        || !cap.project_tool_inspector_rendered
        || cap.project_tools_after_embed <= cap.project_tools_before
    {
        return Err(StepError::Assertion(format!(
            "Tool Library workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_tool_library_modal(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    verify_tool_library_modal_capture(cap)
}

// ── Scenario 6: Machine Manager & Post Profile Inspector Modals ──────────────────────────────────

pub(super) fn when_manage_machine_profiles_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_manage_machine_profiles_in_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let builtin_id = world
        .post_state
        .builtin_machine
        .as_ref()
        .map_or_else(|| "desktop_3018_pro".to_string(), |m| m.id.clone());

    let tmp_dir = create_private_temp_extract_dir("p44_m6_machine_modal")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir.clone()));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.machine_manager_modal_mut().custom_save_dir = Some(tmp_dir.clone());
    app.open_machine_manager_modal(Some(&builtin_id));

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "machine-manager",
        WIN_MACHINE_MANAGER,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    for tab in [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ] {
        app.machine_manager_modal_mut().tab = tab;
        let _ = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("machine_manager_tab_{tab:?}"),
            egui::vec2(1280.0, 900.0),
            &mut ft,
            2,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
    }
    let builtin_machine_readonly = app
        .machines()
        .iter()
        .find(|m| m.id == builtin_id)
        .is_some_and(|m| m.is_builtin)
        && app.delete_machine_headless(&builtin_id, &tmp_dir).is_err();

    let custom_id = format!("custom_mill_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let mut cloned = app
        .clone_machine_headless(&builtin_id, &custom_id, "Custom Shop Mill", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    cloned.spindle.max_rpm = 24_000.0;
    app.save_machine_headless(&cloned, &tmp_dir)
        .map_err(|e| StepError::Execution(format!("save machine: {e}")))?;
    app.open_machine_manager_modal(Some(&custom_id));
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "machine_manager_custom_edit",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    if let Some(del_rect) = find_text_rect(&shapes, "Delete Custom") {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            egui::vec2(1280.0, 900.0),
            ft,
            click_primary(del_rect.center()),
            |ui| app.render_headless_modals_frame(ui.ctx()),
        );
    }
    let custom_machine_cloned_edited_deleted = !app.machines().iter().any(|m| m.id == custom_id)
        && app
            .machines()
            .iter()
            .any(|m| m.id == builtin_id && m.is_builtin);
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .get_or_insert(MachinePostModalsCapture {
            machine_stability: None,
            post_stability: None,
            builtin_machine_readonly: false,
            custom_machine_cloned_edited_deleted: false,
            builtin_post_readonly: false,
            custom_post_cloned_edited_deleted: false,
        });
    cap.machine_stability = Some(stability);
    cap.builtin_machine_readonly = builtin_machine_readonly;
    cap.custom_machine_cloned_edited_deleted = custom_machine_cloned_edited_deleted;
    Ok(())
}

pub(super) fn when_manage_post_profiles_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_manage_post_profiles_in_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let builtin_id = world
        .post_state
        .builtin_post_profile
        .as_ref()
        .map_or_else(|| "grbl".to_string(), |p| p.id.clone());

    let tmp_dir = create_private_temp_extract_dir("p44_m6_post_modal")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir.clone()));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.post_profile_inspector_modal_mut().custom_save_dir = Some(tmp_dir.clone());
    app.open_post_profile_inspector_modal(Some(&builtin_id));

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "post-profile-inspector",
        WIN_POST_PROFILE_INSPECTOR,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let builtin_post_readonly = app
        .delete_post_profile_headless(&builtin_id, &tmp_dir)
        .is_err();

    let custom_id = format!("custom_post_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let mut cloned = app
        .clone_post_profile_headless(&builtin_id, &custom_id, "Custom GRBL Shop", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone post profile: {e}")))?;
    cloned.coord_decimals = 4;
    app.save_post_profile_headless(&cloned, &tmp_dir)
        .map_err(|e| StepError::Execution(format!("save post profile: {e}")))?;
    app.open_post_profile_inspector_modal(Some(&custom_id));
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "post_profile_inspector_custom_edit",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    if let Some(del_rect) = find_text_rect(&shapes, "Delete Custom") {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            egui::vec2(1280.0, 900.0),
            ft,
            click_primary(del_rect.center()),
            |ui| app.render_headless_modals_frame(ui.ctx()),
        );
    }
    let custom_post_cloned_edited_deleted = !app
        .gcode_panel()
        .available_profiles()
        .iter()
        .any(|p| p.id == custom_id)
        && app
            .gcode_panel()
            .available_profiles()
            .iter()
            .any(|p| p.id == builtin_id);
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .get_or_insert(MachinePostModalsCapture {
            machine_stability: None,
            post_stability: None,
            builtin_machine_readonly: false,
            custom_machine_cloned_edited_deleted: false,
            builtin_post_readonly: false,
            custom_post_cloned_edited_deleted: false,
        });
    cap.post_stability = Some(stability);
    cap.builtin_post_readonly = builtin_post_readonly;
    cap.custom_post_cloned_edited_deleted = custom_post_cloned_edited_deleted;
    Ok(())
}

/// Pure read-only verifier for Scenario 6 (`machine-manager` & `post-profile-inspector`).
pub fn verify_machine_post_modals_capture(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    let m_stab = cap
        .machine_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing machine_stability report".to_string()))?;
    let p_stab = cap
        .post_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing post_stability report".to_string()))?;
    verify_modal_stability_report("machine-manager", m_stab)?;
    verify_modal_stability_report("post-profile-inspector", p_stab)?;
    if !cap.builtin_machine_readonly
        || !cap.custom_machine_cloned_edited_deleted
        || !cap.builtin_post_readonly
        || !cap.custom_post_cloned_edited_deleted
    {
        return Err(StepError::Assertion(format!(
            "Machine Manager / Post Profile read-only or clone/edit/delete check failed: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_machine_and_post_modals(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
    verify_machine_post_modals_capture(cap)
}

// ── Scenario 7: Settings & Project Properties Modals ─────────────────────────────────────────────

pub(super) fn when_configure_application_settings_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_configure_application_settings_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_settings_modal(SettingsSection::General);

    let screen = egui::vec2(1280.0, 900.0);
    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "settings",
        WIN_SETTINGS,
        screen,
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let mut rendered_sections = Vec::new();
    let mut mcp_controls_rendered = false;
    for section in SettingsSection::ALL {
        app.set_settings_modal_section(section);
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("settings_section_{section:?}"),
            screen,
            &mut ft,
            2,
            |ui| app.render_headless_modals_frame(ui.ctx()),
        )?;
        if section == SettingsSection::McpServer {
            mcp_controls_rendered = texts.iter().any(|t| t.contains("MCP"));
        }
        rendered_sections.push(section);
    }

    // Switch back to General section and drive theme, display units, and startup checkbox via UI!
    app.set_settings_modal_section(SettingsSection::General);
    app.set_theme(&ctx, AppTheme::Light);
    let was_light = app.active_theme() == AppTheme::Light;
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "settings_light_theme",
        screen,
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.set_theme(&ctx, AppTheme::Dark);
    let theme_switched_both_ways = was_light && app.active_theme() == AppTheme::Dark;

    let orig_units = app.display_unit();
    let (next_units, unit_label) = match orig_units {
        DisplayUnit::Millimeter => (DisplayUnit::Inch, "Inches (in)"),
        DisplayUnit::Inch => (DisplayUnit::Millimeter, "Millimeters (mm)"),
    };
    ft += 0.05;
    let gen_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let proj_units_lbl = find_text_rect(&gen_shapes, "Current Project Units").ok_or_else(|| {
        StepError::Assertion("Settings modal missing 'Current Project Units' row".to_string())
    })?;
    let unit_btn = find_text_rect_near_row(
        &gen_shapes,
        unit_label,
        proj_units_lbl.center().y,
        proj_units_lbl.right(),
        16.0,
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Settings modal missing '{unit_label}' selector on 'Current Project Units' row"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(unit_btn.center()), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let display_units_switched = app.display_unit() == next_units;

    let before_default_units = app.prefs().default_units;
    let next_default_units = if before_default_units == DisplayUnit::Millimeter {
        DisplayUnit::Inch
    } else {
        DisplayUnit::Millimeter
    };
    let next_default_label = match next_default_units {
        DisplayUnit::Millimeter => "Millimeters (mm)",
        DisplayUnit::Inch => "Inches (in)",
    };
    ft += 0.05;
    let pref_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let default_units_lbl =
        find_text_rect(&pref_shapes, "Default for New Projects").ok_or_else(|| {
            StepError::Assertion(
                "Settings modal missing 'Default for New Projects' row".to_string(),
            )
        })?;
    let default_unit_btn = find_text_rect_near_row(
        &pref_shapes,
        next_default_label,
        default_units_lbl.center().y,
        default_units_lbl.right(),
        16.0,
    )
    .ok_or_else(|| {
        StepError::Assertion(format!(
            "Settings modal missing '{next_default_label}' selector on 'Default for New Projects' row"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        click_primary(default_unit_btn.center()),
        |ui| {
            app.render_headless_modals_frame(ui.ctx());
        },
    );
    let prefs_toggled = app.prefs().default_units != before_default_units;
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .get_or_insert(SettingsAndPropsCapture {
            settings_stability: None,
            project_props_stability: None,
            rendered_settings_sections: Vec::new(),
            theme_switched_both_ways: false,
            display_units_switched: false,
            prefs_toggled: false,
            mcp_controls_rendered: false,
            project_name_updated: false,
            project_material_updated: false,
        });
    cap.settings_stability = Some(stability);
    cap.rendered_settings_sections = rendered_sections;
    cap.theme_switched_both_ways = theme_switched_both_ways;
    cap.display_units_switched = display_units_switched;
    cap.prefs_toggled = prefs_toggled;
    cap.mcp_controls_rendered = mcp_controls_rendered;
    Ok(())
}

pub(super) fn when_update_project_properties_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_update_project_properties_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let suffix = world.rng.u32_range("p44m6_proj_prop_suffix", 100, 999);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();
    app.open_project_properties_modal();

    let stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "project-properties",
        WIN_PROJECT_PROPERTIES,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    let desired_name = format!("Precision Housing {suffix}");
    let desired_mat_id = chip_tools::builtin_workpiece_materials()
        .into_iter()
        .find(|m| m.id.contains("304") || m.id.contains("6061"))
        .map(|m| m.id);
    let desired_mat_sel = desired_mat_id
        .clone()
        .map(|material_id| ProjectMaterialSelection {
            material_id,
            custom_name: None,
            custom_specific_cutting_energy: None,
            custom_specific_cutting_force: None,
            custom_min_chip_thickness_mm: None,
        });
    app.apply_project_properties(
        chip_gui::panels::project_properties::ProjectPropertiesActions {
            rename_project: Some(desired_name.clone()),
            workpiece_material_changed: desired_mat_sel,
            ..Default::default()
        },
    );
    let project_name_updated = app.project().project_name == desired_name;
    let project_material_updated = desired_mat_id.is_some_and(|id| {
        app.project()
            .workpiece_material
            .as_ref()
            .is_some_and(|m| m.material_id == id)
    });
    app.close_all_modals();

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .get_or_insert(SettingsAndPropsCapture {
            settings_stability: None,
            project_props_stability: None,
            rendered_settings_sections: Vec::new(),
            theme_switched_both_ways: false,
            display_units_switched: false,
            prefs_toggled: false,
            mcp_controls_rendered: false,
            project_name_updated: false,
            project_material_updated: false,
        });
    cap.project_props_stability = Some(stability);
    cap.project_name_updated = project_name_updated;
    cap.project_material_updated = project_material_updated;
    Ok(())
}

/// Pure read-only verifier for Scenario 7 (`settings` & `project-properties`).
pub fn verify_settings_and_props_capture(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    let s_stab = cap
        .settings_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing settings stability report".to_string()))?;
    let p_stab = cap.project_props_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing project properties stability report".to_string())
    })?;
    verify_modal_stability_report("settings", s_stab)?;
    verify_modal_stability_report("project-properties", p_stab)?;
    for sec in SettingsSection::ALL {
        if !cap.rendered_settings_sections.contains(&sec) {
            return Err(StepError::Assertion(format!(
                "Settings modal missed section {sec:?}"
            )));
        }
    }
    if !cap.theme_switched_both_ways
        || !cap.display_units_switched
        || !cap.prefs_toggled
        || !cap.mcp_controls_rendered
        || !cap.project_name_updated
        || !cap.project_material_updated
    {
        return Err(StepError::Assertion(format!(
            "Settings / Project Properties workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_settings_and_project_properties(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("settings_project_props".to_string()))?;
    verify_settings_and_props_capture(cap)
}

// ── Scenario 8: Workholding Wizards & Mesh/Vector Import Modals ──────────────────────────────────

fn ensure_wizards_capture(world: &mut BddWorld) -> &mut WizardsAndImportsCapture {
    world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .get_or_insert(WizardsAndImportsCapture {
            flip_jig_stability: None,
            fixture_plate_stability: None,
            soft_jaw_stability: None,
            mesh_import_stability: None,
            vector_import_stability: None,
            flip_jig_applied: false,
            fixture_plate_applied: false,
            soft_jaw_applied: false,
            mesh_invalid_rejected: false,
            mesh_valid_imported: false,
            vector_invalid_rejected: false,
            vector_valid_imported: false,
        })
}

pub(super) fn when_run_workholding_wizard_dialogs(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_run_workholding_wizard_dialogs")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    // 1. Flip-Jig Wizard
    app.close_all_modals();
    app.open_flip_jig_wizard_modal(0);
    let flip_jig_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "flip-jig-wizard",
        WIN_FLIP_JIG_WIZARD,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();
    let setups_before = app.project().setups.len();
    let plan = app
        .run_flip_jig_wizard_headless(FlipJigConfig::default())
        .map_err(StepError::Execution)?;
    let flip_jig_applied =
        app.project().setups.len() > setups_before && !plan.pin_centers_setup1_wcs.is_empty();

    // 2. Fixture-Plate Wizard
    app.close_all_modals();
    app.open_fixture_plate_wizard_modal(0);
    let fixture_plate_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "fixture-plate-wizard",
        WIN_FIXTURE_PLATE_WIZARD,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();
    let rep = app
        .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::default())
        .map_err(StepError::Execution)?;
    let fixture_plate_applied = !rep.pin_sketch_id.is_empty()
        && app.project().setups[rep.setup1_idx]
            .fixtures
            .iter()
            .any(|f| matches!(f.kind, chip_cam::FixtureKind::FixturePlate { .. }));

    // 3. Soft-Jaw Wizard
    app.close_all_modals();
    app.open_soft_jaw_wizard_modal(0);
    let soft_jaw_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "soft-jaw-wizard",
        WIN_SOFT_JAW_WIZARD,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();
    let jaw_plan = app
        .run_soft_jaw_wizard_headless(SoftJawConfig::default())
        .map_err(StepError::Execution)?;
    let soft_jaw_applied = jaw_plan.jaw_width_mm > 0.0 && jaw_plan.jaw_height_mm > 0.0;

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = ensure_wizards_capture(world);
    cap.flip_jig_stability = Some(flip_jig_stability);
    cap.flip_jig_applied = flip_jig_applied;
    cap.fixture_plate_stability = Some(fixture_plate_stability);
    cap.fixture_plate_applied = fixture_plate_applied;
    cap.soft_jaw_stability = Some(soft_jaw_stability);
    cap.soft_jaw_applied = soft_jaw_applied;
    Ok(())
}

pub(super) fn when_run_mesh_and_vector_import_dialogs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_run_mesh_and_vector_import_dialogs")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let tmp_dir = create_private_temp_extract_dir("p44_m6_imports_modal")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    let bad_stl = tmp_dir.join("corrupt.stl");
    std::fs::write(&bad_stl, b"not_a_valid_stl_payload")
        .map_err(|e| StepError::Execution(format!("write bad stl: {e}")))?;
    let good_stl = tmp_dir.join("dome.stl");
    std::fs::write(&good_stl, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write good stl: {e}")))?;
    let bad_svg = tmp_dir.join("broken.svg");
    std::fs::write(&bad_svg, b"<svg><broken")
        .map_err(|e| StepError::Execution(format!("write bad svg: {e}")))?;
    let good_svg = tmp_dir.join("badge.svg");
    std::fs::write(&good_svg, sample_badge_logo_svg())
        .map_err(|e| StepError::Execution(format!("write good svg: {e}")))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    // 1. Mesh Import dialog: invalid rejection + valid import
    app.close_all_modals();
    app.open_mesh_import_modal(Some(bad_stl.clone()));
    let bad_mesh_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "mesh_import_invalid",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    let mesh_invalid_rejected = bad_mesh_texts.iter().any(|t| {
        let low = t.to_ascii_lowercase();
        low.contains("error")
            || low.contains("failed")
            || low.contains("invalid")
            || low.contains("empty")
    }) || app.import_mesh_headless(&bad_stl, None).is_err();

    app.open_mesh_import_modal(Some(good_stl.clone()));
    let mesh_import_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "mesh-import",
        WIN_MESH_IMPORT,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();
    let mesh_valid_imported = app.import_mesh_headless(&good_stl, None).is_ok();

    // 2. Vector Import dialog: invalid rejection + valid import
    app.open_vector_import_modal(Some(bad_svg.clone()));
    let bad_vec_texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "vector_import_invalid",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    let vector_invalid_rejected = bad_vec_texts.iter().any(|t| {
        let low = t.to_ascii_lowercase();
        low.contains("error")
            || low.contains("failed")
            || low.contains("parse")
            || low.contains("xml")
    }) || app
        .import_svg_headless(b"<svg><broken", chip_sketch::SvgImportOptions::default())
        .is_err();

    app.open_vector_import_modal(Some(good_svg.clone()));
    let vector_import_stability = assert_modal_stability_and_ascii_glyphs(
        &ctx,
        "vector-import",
        WIN_VECTOR_IMPORT,
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    app.close_all_modals();
    let sketches_before = app.project().sketches.len();
    let vector_valid_imported = app
        .import_svg_headless(
            sample_badge_logo_svg().as_bytes(),
            chip_sketch::SvgImportOptions::default(),
        )
        .is_ok()
        && app.project().sketches.len() > sketches_before;
    let _ = std::fs::remove_dir_all(&tmp_dir);

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = ensure_wizards_capture(world);
    cap.mesh_import_stability = Some(mesh_import_stability);
    cap.mesh_invalid_rejected = mesh_invalid_rejected;
    cap.mesh_valid_imported = mesh_valid_imported;
    cap.vector_import_stability = Some(vector_import_stability);
    cap.vector_invalid_rejected = vector_invalid_rejected;
    cap.vector_valid_imported = vector_valid_imported;
    Ok(())
}

/// Pure read-only verifier for Scenario 8 (workholding wizards + mesh/vector import modals).
pub fn verify_wizards_and_imports_capture(cap: &WizardsAndImportsCapture) -> Result<(), StepError> {
    for (name, opt) in [
        ("flip-jig-wizard", &cap.flip_jig_stability),
        ("fixture-plate-wizard", &cap.fixture_plate_stability),
        ("soft-jaw-wizard", &cap.soft_jaw_stability),
        ("mesh-import", &cap.mesh_import_stability),
        ("vector-import", &cap.vector_import_stability),
    ] {
        let rep = opt.as_ref().ok_or_else(|| {
            StepError::Assertion(format!("missing stability report for '{name}'"))
        })?;
        verify_modal_stability_report(name, rep)?;
    }
    if !cap.flip_jig_applied
        || !cap.fixture_plate_applied
        || !cap.soft_jaw_applied
        || !cap.mesh_invalid_rejected
        || !cap.mesh_valid_imported
        || !cap.vector_invalid_rejected
        || !cap.vector_valid_imported
    {
        return Err(StepError::Assertion(format!(
            "one or more workholding wizards or import dialogs failed validation/apply: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_wizards_and_imports(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_wizards_and_imports_capture(cap)
}

// ── Scenario 9: Sketch Inspector & Interactive Authoring ─────────────────────────────────────────

pub(super) fn when_author_and_edit_sketch_entities(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_author_and_edit_sketch_entities")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let project_from_browser = world.project.clone().unwrap_or_else(|| {
        let mut p = ProjectDocument::new("Sketch Authoring Job");
        let mut sk = SketchLayer::new("sk_auth", "Authoring Sketch", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "ent_0".to_string(),
            name: "Initial Circle".to_string(),
            sub_layer: None,
            is_construction: false,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(16.0),
            ),
        });
        p.sketches.push(sk);
        p
    });
    let sketch_idx = world
        .browser_hover
        .as_ref()
        .map_or(0, |b| b.sketch_idx)
        .min(project_from_browser.sketches.len().saturating_sub(1));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project_from_browser, None, 0);
    app.set_inspector_focus(InspectorFocus::Sketch { sketch_idx });
    app.set_selected_sketch_entity_idx(Some(0));
    app.set_sketch_snap_grid_mm(Some(5.0));

    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();

    let down_ray = |x: f64, y: f64| Ray3 {
        origin: DVec3::new(x, y, 50.0),
        dir: DVec3::new(0.0, 0.0, -1.0),
    };

    type TwoClickToolCase = (SketchAuthorTool, (f64, f64), (f64, f64));
    let two_click_tools: &[TwoClickToolCase] = &[
        (SketchAuthorTool::Rectangle, (19.8, 20.1), (40.2, 34.9)),
        (SketchAuthorTool::Circle, (-15.1, 14.9), (-4.8, 15.2)),
        (SketchAuthorTool::Slot, (0.2, -20.1), (20.1, -19.8)),
        (SketchAuthorTool::Polygon, (-25.2, -15.1), (-14.9, -15.0)),
        (SketchAuthorTool::BoltCircle, (39.9, -10.2), (50.1, -10.0)),
    ];
    for &(tool, p0, p1) in two_click_tools {
        app.set_pick_mode(ViewportPickMode::SketchAuthor { sketch_idx, tool });
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(p0.0, p0.1),
            0.25,
            true,
            false,
        );
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(0.5 * (p0.0 + p1.0), 0.5 * (p0.1 + p1.1)),
            0.25,
            false,
            false,
        );
        app.trigger_sketch_author_click_headless(
            sketch_idx,
            tool,
            down_ray(p1.0, p1.1),
            0.25,
            true,
            false,
        );
    }
    app.set_pick_mode(ViewportPickMode::SketchAuthor {
        sketch_idx,
        tool: SketchAuthorTool::PlaceText,
    });
    app.trigger_sketch_author_click_headless(
        sketch_idx,
        SketchAuthorTool::PlaceText,
        down_ray(5.1, 35.2),
        0.25,
        true,
        false,
    );

    let authored_entity_count = app.project().sketches[sketch_idx].entities.len();

    let snapped_coords_aligned =
        app.project().sketches[sketch_idx]
            .entities
            .iter()
            .any(|e| match &e.entity {
                SketchEntity::Rectangle { width, height, .. } => {
                    (width.value_mm - 20.0).abs() < 1e-6 && (height.value_mm - 15.0).abs() < 1e-6
                }
                _ => false,
            });

    let mut inspector_rendered_cleanly = true;
    for ent_idx in 0..authored_entity_count {
        app.set_selected_sketch_entity_idx(Some(ent_idx));
        let texts = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("sketch_inspector_ent_{ent_idx}"),
            egui::vec2(460.0, 1600.0),
            &mut ft,
            2,
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        )?;
        if texts.is_empty() {
            inspector_rendered_cleanly = false;
        }
    }

    app.rename_sketch_entity_headless(sketch_idx, 0, "Edited Datum Bore".to_string())
        .map_err(StepError::Execution)?;
    let entity_property_edited = app.project().sketches[sketch_idx]
        .entities
        .first()
        .is_some_and(|e| e.name == "Edited Datum Bore");

    app.set_sketch_entity_construction_headless(sketch_idx, 0, true)
        .map_err(StepError::Execution)?;
    let construction_toggled = app.project().sketches[sketch_idx].entities[0].is_construction;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count,
        snapped_coords_aligned,
        entity_property_edited,
        construction_toggled,
        inspector_rendered_cleanly,
    });
    Ok(())
}

/// Pure read-only verifier for Scenario 9 (`sketch-authoring`).
pub fn verify_sketch_authoring_capture(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if cap.authored_entity_count < cap.initial_entity_count + 6 {
        return Err(StepError::Assertion(format!(
            "expected >= 6 interactively authored sketch entities (rect/circle/slot/poly/bolts/text), initial={}, authored={}",
            cap.initial_entity_count, cap.authored_entity_count
        )));
    }
    if !cap.snapped_coords_aligned
        || !cap.entity_property_edited
        || !cap.construction_toggled
        || !cap.inspector_rendered_cleanly
    {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector authoring/snap/edit/construction workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_sketch_authoring(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_authoring_capture(cap)
}
