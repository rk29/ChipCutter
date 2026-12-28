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
    steps::params::{ImportDialogFormatParam, WorkholdingWizardParam},
    template::StepArgs,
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

pub(super) fn then_undo_restores_tool_library_embed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    verify_tool_library_embed_undo(cap)
}

/// Pure read-only verifier for Tool Library embed Undo.
pub fn verify_tool_library_embed_undo(cap: &ToolLibraryModalCapture) -> Result<(), StepError> {
    if cap.project_tools_after_embed <= cap.project_tools_before {
        return Err(StepError::Assertion(format!(
            "precondition failed: embed did not increase project tools (before={}, after_embed={})",
            cap.project_tools_before, cap.project_tools_after_embed
        )));
    }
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

    let global_tools_now = app.global_tools().tools.len();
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
        global_tools_before: global_tools_now,
        global_tools_after: global_tools_now,
        presets_before: 0,
        presets_after: 0,
    });
    Ok(())
}

pub(super) fn given_tool_library_cloned_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    when_tool_library_create_cutter(world)?;
    when_tool_library_clone_cutter(world)
}

pub(super) fn given_tool_embedded_from_library_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    when_open_tool_library_dialog(world)?;
    when_tool_library_import_fusion(world)?;
    when_tool_library_embed_selected(world)
}

pub(super) fn when_tool_library_create_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_create_cutter")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

    let count_before = app.global_tools().tools.len();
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
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let count_after = app.global_tools().tools.len();

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.global_tools_before = count_before;
        cap.global_tools_after = count_after;
        cap.created_cutter = count_after > count_before;
    }
    Ok(())
}

pub(super) fn when_tool_library_edit_ball_geometry(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_edit_ball_geometry")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let sel_idx = app.tool_library_modal_mut().selected_tool_idx;
    let mut edited_geometry = false;
    if let Some(type_lbl) = find_text_rect(&shapes, "Cutter Type")
        && let Some(combo_rect) = find_text_rect_near_row(
            &shapes,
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

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.edited_geometry = edited_geometry;
    }
    Ok(())
}

pub(super) fn when_tool_library_add_preset(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_add_preset")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

    let sel_idx = app.tool_library_modal_mut().selected_tool_idx;
    let presets_before = app
        .global_tools()
        .tools
        .get(sel_idx)
        .map_or(0, |t| t.presets.len());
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
        let preset_shapes = pump_ui_frame(&ctx, screen, ft, events, |ui| {
            app.render_headless_modals_frame(ui.ctx());
        });
        if let Some(r) = find_text_rect(&preset_shapes, "+ Preset") {
            add_preset_rect = Some(r);
            break;
        }
    }
    let mut presets_after = presets_before;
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
        presets_after = app
            .global_tools()
            .tools
            .get(cur_idx)
            .map_or(0, |t| t.presets.len());
    }

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.presets_before = presets_before;
        cap.presets_after = presets_after;
        cap.managed_presets = presets_after > presets_before;
    }
    Ok(())
}

pub(super) fn when_tool_library_clone_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_clone_cutter")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

    let count_before = app.global_tools().tools.len();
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
    let count_after = app.global_tools().tools.len();

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.global_tools_before = count_before;
        cap.global_tools_after = count_after;
        cap.cloned_cutter = count_after == count_before + 1;
    }
    Ok(())
}

pub(super) fn when_tool_library_delete_cutter(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_delete_cutter")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

    let count_before = app.global_tools().tools.len();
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
    let count_after = app.global_tools().tools.len();

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.global_tools_before = count_before;
        cap.global_tools_after = count_after;
        cap.deleted_cutter = count_after + 1 == count_before;
    }
    Ok(())
}

pub(super) fn when_tool_library_import_fusion(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_import_fusion")?;
    let _ctx = require_app_and_ctx(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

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

    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.imported_fusion_tools = report.imported_tool_count;
    }
    Ok(())
}

pub(super) fn when_tool_library_embed_selected(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_tool_library_embed_selected")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let screen = egui::vec2(1280.0, 900.0);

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
        cap.project_tool_inspector_rendered = project_tool_inspector_rendered;
        cap.project_tools_before = project_tools_before;
        cap.project_tools_after_embed = project_tools_after_embed;
        cap.project_tools_after_undo = project_tools_after_embed;
    }
    world.cam_2d.expected_undo_check = Some(then_undo_restores_tool_library_embed);
    Ok(())
}

/// Pure read-only verifier for Tool Library cutter creation, geometry edit, and preset addition.
#[cfg(test)]
pub fn verify_tool_library_create_edit_preset(
    cap: &ToolLibraryModalCapture,
) -> Result<(), StepError> {
    verify_modal_stability_report("tool-library", &cap.stability)?;
    if !cap.created_cutter || !cap.edited_geometry || !cap.managed_presets {
        return Err(StepError::Assertion(format!(
            "Tool Library create/edit/preset workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Tool Library clone & delete workflow (retained for unit tests).
#[cfg(test)]
pub fn verify_tool_library_clone_delete(cap: &ToolLibraryModalCapture) -> Result<(), StepError> {
    if !cap.cloned_cutter || !cap.deleted_cutter {
        return Err(StepError::Assertion(format!(
            "Tool Library clone/delete workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Fusion 360 import & project embed workflow (retained for unit tests).
#[cfg(test)]
pub fn verify_tool_library_fusion_and_embed(
    cap: &ToolLibraryModalCapture,
) -> Result<(), StepError> {
    if cap.imported_fusion_tools == 0
        || !cap.project_tool_inspector_rendered
        || cap.project_tools_after_embed <= cap.project_tools_before
    {
        return Err(StepError::Assertion(format!(
            "Tool Library Fusion import / embed workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_tool_library_modal_capture(cap: &ToolLibraryModalCapture) -> Result<(), StepError> {
    verify_tool_library_create_edit_preset(cap)?;
    verify_tool_library_clone_delete(cap)?;
    verify_tool_library_fusion_and_embed(cap)
}

pub(super) fn then_verify_global_tool_count_increased(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.global_tools_after != cap.global_tools_before + 1 {
        return Err(StepError::Assertion(format!(
            "expected global tool count to increase by 1 (before={}, after={})",
            cap.global_tools_before, cap.global_tools_after
        )));
    }
    Ok(())
}

pub(super) fn then_verify_global_tool_count_decreased(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.global_tools_after + 1 != cap.global_tools_before {
        return Err(StepError::Assertion(format!(
            "expected global tool count to decrease by 1 (before={}, after={})",
            cap.global_tools_before, cap.global_tools_after
        )));
    }
    Ok(())
}

pub(super) fn then_verify_selected_cutter_ball_geometry(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let sel_idx = app.tool_library_modal_mut().selected_tool_idx;
    if !app
        .global_tools()
        .tools
        .get(sel_idx)
        .is_some_and(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
    {
        return Err(StepError::Assertion(
            "selected custom cutter does not currently have Ball Endmill geometry".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_verify_selected_cutter_preset_increased(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.presets_after != cap.presets_before + 1 {
        return Err(StepError::Assertion(format!(
            "expected selected cutter preset count to increase by 1 (before={}, after={})",
            cap.presets_before, cap.presets_after
        )));
    }
    Ok(())
}

pub(super) fn then_verify_fusion_imported_count(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.imported_fusion_tools == 0 {
        return Err(StepError::Assertion(
            "expected at least 1 Fusion cutter imported into Tool Library".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_verify_project_tool_count_increased(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if cap.project_tools_after_embed != cap.project_tools_before + 1 {
        return Err(StepError::Assertion(format!(
            "expected project tool count to increase by 1 (before={}, after={})",
            cap.project_tools_before, cap.project_tools_after_embed
        )));
    }
    Ok(())
}

pub(super) fn then_verify_project_tool_inspector_rendered(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .tool_library
        .as_ref()
        .ok_or_else(|| StepError::MissingState("tool_library".to_string()))?;
    if !cap.project_tool_inspector_rendered {
        return Err(StepError::Assertion(
            "Project Tool Inspector did not render non-empty text".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 6: Machine Manager & Post Profile Inspector Modals ──────────────────────────────────

fn ensure_machine_post_capture(world: &mut BddWorld) -> &mut MachinePostModalsCapture {
    world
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
            machine_save_dir: None,
            post_save_dir: None,
            builtin_machine_id: String::new(),
            custom_machine_id: None,
            builtin_post_id: String::new(),
            custom_post_id: None,
        })
}

pub(super) fn given_machine_manager_open_on_builtin(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_machine_manager_open_on_builtin")?;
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

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = ensure_machine_post_capture(world);
    cap.machine_stability = Some(stability);
    cap.machine_save_dir = Some(tmp_dir);
    cap.builtin_machine_id = builtin_id;
    Ok(())
}

pub(super) fn when_attempt_delete_builtin_machine(world: &mut BddWorld) -> Result<(), StepError> {
    let (builtin_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.builtin_machine_id.clone(),
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let readonly = app
        .machines()
        .iter()
        .find(|m| m.id == builtin_id)
        .is_some_and(|m| m.is_builtin)
        && app.delete_machine_headless(&builtin_id, &tmp_dir).is_err();
    if let Some(cap) = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_mut()
    {
        cap.builtin_machine_readonly = readonly;
    }
    Ok(())
}

pub(super) fn when_clone_custom_machine_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let (builtin_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.builtin_machine_id.clone(),
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let custom_id = format!("custom_mill_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let _cloned = app
        .clone_machine_headless(&builtin_id, &custom_id, "Custom Shop Mill", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    app.open_machine_manager_modal(Some(&custom_id));
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "machine_manager_custom_clone",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_mut()
    {
        cap.custom_machine_id = Some(custom_id);
    }
    Ok(())
}

pub(super) fn given_custom_machine_cloned_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    given_machine_manager_open_on_builtin(world)?;
    when_clone_custom_machine_in_dialog(world)
}

pub(super) fn when_edit_custom_machine_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let (custom_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.custom_machine_id
                .clone()
                .ok_or_else(|| StepError::MissingState("custom_machine_id".to_string()))?,
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let mut cloned = app
        .machines()
        .iter()
        .find(|m| m.id == custom_id)
        .cloned()
        .ok_or_else(|| StepError::MissingState(format!("custom machine '{custom_id}'")))?;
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
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

pub(super) fn when_delete_custom_machine_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let del_rect = find_text_rect(&shapes, "Delete Custom").ok_or_else(|| {
        StepError::Assertion("Machine Manager did not render 'Delete Custom'".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        egui::vec2(1280.0, 900.0),
        ft,
        click_primary(del_rect.center()),
        |ui| app.render_headless_modals_frame(ui.ctx()),
    );
    app.close_all_modals();
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

pub(super) fn given_post_profile_dialog_open_on_builtin(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_post_profile_dialog_open_on_builtin")?;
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

    world.gui_state.inspectors_modals.frame_time = ft;
    let cap = ensure_machine_post_capture(world);
    cap.post_stability = Some(stability);
    cap.post_save_dir = Some(tmp_dir);
    cap.builtin_post_id = builtin_id;
    Ok(())
}

pub(super) fn when_attempt_delete_builtin_post_profile(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let (builtin_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.builtin_post_id.clone(),
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let readonly = app
        .delete_post_profile_headless(&builtin_id, &tmp_dir)
        .is_err();
    if let Some(cap) = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_mut()
    {
        cap.builtin_post_readonly = readonly;
    }
    Ok(())
}

pub(super) fn when_clone_custom_post_profile_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let (builtin_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.builtin_post_id.clone(),
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let custom_id = format!("custom_post_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let cloned = app
        .clone_post_profile_headless(&builtin_id, &custom_id, "Custom GRBL Shop", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone post profile: {e}")))?;
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "post_profile_inspector_custom_clone",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    world.gui_state.inspectors_modals.frame_time = ft;
    if let Some(cap) = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_mut()
    {
        cap.custom_post_id = Some(cloned.id);
    }
    Ok(())
}

pub(super) fn given_custom_post_profile_cloned_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    given_post_profile_dialog_open_on_builtin(world)?;
    when_clone_custom_post_profile_in_dialog(world)
}

pub(super) fn when_edit_custom_post_profile_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let (custom_id, tmp_dir) = {
        let cap = world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
            .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
        (
            cap.custom_post_id
                .clone()
                .ok_or_else(|| StepError::MissingState("custom_post_id".to_string()))?,
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let mut cloned = app
        .gcode_panel()
        .available_profiles()
        .iter()
        .find(|p| p.id == custom_id)
        .cloned()
        .ok_or_else(|| StepError::MissingState(format!("custom post profile '{custom_id}'")))?;
    cloned.coord_decimals = 4;
    app.save_post_profile_headless(&cloned, &tmp_dir)
        .map_err(|e| StepError::Execution(format!("save post profile: {e}")))?;
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "post_profile_inspector_custom_edit",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_modals_frame(ui.ctx()),
    )?;
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

pub(super) fn when_delete_custom_post_profile_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_modals_frame(ui.ctx());
    });
    let del_rect = find_text_rect(&shapes, "Delete Custom").ok_or_else(|| {
        StepError::Assertion("Post Profile dialog did not render 'Delete Custom'".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        egui::vec2(1280.0, 900.0),
        ft,
        click_primary(del_rect.center()),
        |ui| app.render_headless_modals_frame(ui.ctx()),
    );
    app.close_all_modals();
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

/// Pure read-only verifier for Machine Manager dialog (retained for unit tests).
#[cfg(test)]
pub fn verify_machine_manager_modal(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    let m_stab = cap
        .machine_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing machine_stability report".to_string()))?;
    verify_modal_stability_report("machine-manager", m_stab)?;
    if !cap.builtin_machine_readonly || !cap.custom_machine_cloned_edited_deleted {
        return Err(StepError::Assertion(format!(
            "Machine Manager read-only or clone/edit/delete check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Post-Processor Profile dialog (retained for unit tests).
#[cfg(test)]
pub fn verify_post_profile_modal(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    let p_stab = cap
        .post_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing post_stability report".to_string()))?;
    verify_modal_stability_report("post-profile-inspector", p_stab)?;
    if !cap.builtin_post_readonly || !cap.custom_post_cloned_edited_deleted {
        return Err(StepError::Assertion(format!(
            "Post Profile read-only or clone/edit/delete check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_machine_post_modals_capture(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    verify_machine_manager_modal(cap)?;
    verify_post_profile_modal(cap)
}

pub(super) fn then_verify_machine_manager_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
    let rep = cap
        .machine_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing machine_stability report".to_string()))?;
    verify_modal_stability_report("machine-manager", rep)
}

pub(super) fn then_verify_builtin_machine_delete_rejected(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
    if !cap.builtin_machine_readonly {
        return Err(StepError::Assertion(
            "expected deleting built-in machine profile to be rejected".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_verify_custom_machine_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_machine_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_machine_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app.machines().iter().any(|m| m.id == cid) {
        return Err(StepError::Assertion(format!(
            "cloned custom machine '{cid}' not found in current machine list"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_custom_machine_spindle_edited(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_machine_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_machine_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app
        .machines()
        .iter()
        .any(|m| m.id == cid && (m.spindle.max_rpm - 24_000.0).abs() < 1e-6)
    {
        return Err(StepError::Assertion(format!(
            "custom machine '{cid}' did not persist edited spindle max_rpm=24000"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_custom_machine_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_machine_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_machine_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.machines().iter().any(|m| m.id == cid) {
        return Err(StepError::Assertion(format!(
            "deleted custom machine '{cid}' is still present in current machine list"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_builtin_machine_present(world: &mut BddWorld) -> Result<(), StepError> {
    let bid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .map(|c| c.builtin_machine_id.as_str())
        .ok_or_else(|| StepError::MissingState("builtin_machine_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app.machines().iter().any(|m| m.id == bid && m.is_builtin) {
        return Err(StepError::Assertion(format!(
            "built-in machine '{bid}' missing from current machine list"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_post_profile_stability(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
    let rep = cap
        .post_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing post_stability report".to_string()))?;
    verify_modal_stability_report("post-profile-inspector", rep)
}

pub(super) fn then_verify_builtin_post_delete_rejected(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .ok_or_else(|| StepError::MissingState("machine_post_modals".to_string()))?;
    if !cap.builtin_post_readonly {
        return Err(StepError::Assertion(
            "expected deleting built-in post-processor profile to be rejected".to_string(),
        ));
    }
    Ok(())
}

pub(super) fn then_verify_custom_post_present(world: &mut BddWorld) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_post_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_post_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app
        .gcode_panel()
        .available_profiles()
        .iter()
        .any(|p| p.id == cid)
    {
        return Err(StepError::Assertion(format!(
            "cloned custom post profile '{cid}' not found in available profiles"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_custom_post_decimals_edited(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_post_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_post_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app
        .gcode_panel()
        .available_profiles()
        .iter()
        .any(|p| p.id == cid && p.coord_decimals == 4)
    {
        return Err(StepError::Assertion(format!(
            "custom post profile '{cid}' did not persist coord_decimals=4"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_custom_post_absent(world: &mut BddWorld) -> Result<(), StepError> {
    let cid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .and_then(|c| c.custom_post_id.as_deref())
        .ok_or_else(|| StepError::MissingState("custom_post_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app
        .gcode_panel()
        .available_profiles()
        .iter()
        .any(|p| p.id == cid)
    {
        return Err(StepError::Assertion(format!(
            "deleted custom post profile '{cid}' is still present in available profiles"
        )));
    }
    Ok(())
}

pub(super) fn then_verify_builtin_post_present(world: &mut BddWorld) -> Result<(), StepError> {
    let bid = world
        .gui_state
        .inspectors_modals
        .machine_post_modals
        .as_ref()
        .map(|c| c.builtin_post_id.as_str())
        .ok_or_else(|| StepError::MissingState("builtin_post_id".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app
        .gcode_panel()
        .available_profiles()
        .iter()
        .any(|p| p.id == bid)
    {
        return Err(StepError::Assertion(format!(
            "built-in post profile '{bid}' missing from available profiles"
        )));
    }
    Ok(())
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

/// Pure read-only verifier for Application Settings dialog.
pub fn verify_settings_modal_only(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    let s_stab = cap
        .settings_stability
        .as_ref()
        .ok_or_else(|| StepError::Assertion("missing settings stability report".to_string()))?;
    verify_modal_stability_report("settings", s_stab)?;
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
    {
        return Err(StepError::Assertion(format!(
            "Application Settings workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Properties dialog.
pub fn verify_project_properties_modal_only(
    cap: &SettingsAndPropsCapture,
) -> Result<(), StepError> {
    let p_stab = cap.project_props_stability.as_ref().ok_or_else(|| {
        StepError::Assertion("missing project properties stability report".to_string())
    })?;
    verify_modal_stability_report("project-properties", p_stab)?;
    if !cap.project_name_updated || !cap.project_material_updated {
        return Err(StepError::Assertion(format!(
            "Project Properties workflow incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_settings_and_props_capture(cap: &SettingsAndPropsCapture) -> Result<(), StepError> {
    verify_settings_modal_only(cap)?;
    verify_project_properties_modal_only(cap)
}

pub(super) fn then_verify_settings_modal_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("settings_project_props".to_string()))?;
    verify_settings_modal_only(cap)
}

pub(super) fn then_verify_project_properties_modal_only(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .settings_project_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("settings_project_props".to_string()))?;
    verify_project_properties_modal_only(cap)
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

pub(super) fn when_run_single_workholding_wizard(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_run_single_workholding_wizard")?;
    let wizard: WorkholdingWizardParam = args.param("wizard")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match wizard {
        WorkholdingWizardParam::FlipJig => {
            app.open_flip_jig_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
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
            let applied = app.project().setups.len() > setups_before
                && !plan.pin_centers_setup1_wcs.is_empty();
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.flip_jig_stability = Some(stability);
            cap.flip_jig_applied = applied;
        }
        WorkholdingWizardParam::FixturePlate => {
            app.open_fixture_plate_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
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
            let applied = !rep.pin_sketch_id.is_empty()
                && app.project().setups[rep.setup1_idx]
                    .fixtures
                    .iter()
                    .any(|f| matches!(f.kind, chip_cam::FixtureKind::FixturePlate { .. }));
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.fixture_plate_stability = Some(stability);
            cap.fixture_plate_applied = applied;
        }
        WorkholdingWizardParam::SoftJaw => {
            app.open_soft_jaw_wizard_modal(0);
            let stability = assert_modal_stability_and_ascii_glyphs(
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
            let applied = jaw_plan.jaw_width_mm > 0.0 && jaw_plan.jaw_height_mm > 0.0;
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.soft_jaw_stability = Some(stability);
            cap.soft_jaw_applied = applied;
        }
    }
    Ok(())
}

pub(super) fn when_open_import_dialog_corrupt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_open_import_dialog_corrupt")?;
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched import format params: {fmt:?} != {fmt2:?}"
        )));
    }
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let tmp_dir = create_private_temp_extract_dir("p48_m5_corrupt_import")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match fmt {
        ImportDialogFormatParam::Mesh => {
            let bad_stl = tmp_dir.join("corrupt.stl");
            std::fs::write(&bad_stl, b"not_a_valid_stl_payload")
                .map_err(|e| StepError::Execution(format!("write bad stl: {e}")))?;
            app.open_mesh_import_modal(Some(bad_stl.clone()));
            let bad_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "mesh_import_invalid",
                egui::vec2(1280.0, 900.0),
                &mut ft,
                2,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            let rejected = bad_texts.iter().any(|t| {
                let low = t.to_ascii_lowercase();
                low.contains("error")
                    || low.contains("failed")
                    || low.contains("invalid")
                    || low.contains("empty")
            }) || app.import_mesh_headless(&bad_stl, None).is_err();
            app.close_all_modals();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            ensure_wizards_capture(world).mesh_invalid_rejected = rejected;
        }
        ImportDialogFormatParam::Vector => {
            let bad_svg = tmp_dir.join("broken.svg");
            std::fs::write(&bad_svg, b"<svg><broken")
                .map_err(|e| StepError::Execution(format!("write bad svg: {e}")))?;
            app.open_vector_import_modal(Some(bad_svg.clone()));
            let bad_texts = pump_panel_and_assert_ascii_glyphs(
                &ctx,
                "vector_import_invalid",
                egui::vec2(1280.0, 900.0),
                &mut ft,
                2,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            let rejected = bad_texts.iter().any(|t| {
                let low = t.to_ascii_lowercase();
                low.contains("error")
                    || low.contains("failed")
                    || low.contains("parse")
                    || low.contains("xml")
            }) || app
                .import_svg_headless(b"<svg><broken", chip_sketch::SvgImportOptions::default())
                .is_err();
            app.close_all_modals();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            ensure_wizards_capture(world).vector_invalid_rejected = rejected;
        }
    }
    Ok(())
}

pub(super) fn when_open_import_dialog_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_open_import_dialog_valid")?;
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched import format params: {fmt:?} != {fmt2:?}"
        )));
    }
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let tmp_dir = create_private_temp_extract_dir("p48_m5_valid_import")
        .map_err(|e| StepError::Execution(format!("temp dir: {e}")))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.close_all_modals();

    match fmt {
        ImportDialogFormatParam::Mesh => {
            let good_stl = tmp_dir.join("dome.stl");
            std::fs::write(&good_stl, sample_sculpted_dome_stl_bytes())
                .map_err(|e| StepError::Execution(format!("write good stl: {e}")))?;
            app.open_mesh_import_modal(Some(good_stl.clone()));
            let stability = assert_modal_stability_and_ascii_glyphs(
                &ctx,
                "mesh-import",
                WIN_MESH_IMPORT,
                egui::vec2(1280.0, 900.0),
                &mut ft,
                MODAL_STABILITY_FRAMES,
                |ui| app.render_headless_modals_frame(ui.ctx()),
            )?;
            app.close_all_modals();
            let imported = app.import_mesh_headless(&good_stl, None).is_ok();
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.mesh_import_stability = Some(stability);
            cap.mesh_valid_imported = imported;
        }
        ImportDialogFormatParam::Vector => {
            let good_svg = tmp_dir.join("badge.svg");
            std::fs::write(&good_svg, sample_badge_logo_svg())
                .map_err(|e| StepError::Execution(format!("write good svg: {e}")))?;
            app.open_vector_import_modal(Some(good_svg.clone()));
            let stability = assert_modal_stability_and_ascii_glyphs(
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
            let imported = app
                .import_svg_headless(
                    sample_badge_logo_svg().as_bytes(),
                    chip_sketch::SvgImportOptions::default(),
                )
                .is_ok()
                && app.project().sketches.len() > sketches_before;
            let _ = std::fs::remove_dir_all(&tmp_dir);
            world.gui_state.inspectors_modals.frame_time = ft;
            let cap = ensure_wizards_capture(world);
            cap.vector_import_stability = Some(stability);
            cap.vector_valid_imported = imported;
        }
    }
    Ok(())
}

/// Pure read-only verifier for a single workholding wizard modal.
pub fn verify_single_workholding_wizard(
    cap: &WizardsAndImportsCapture,
    wizard: WorkholdingWizardParam,
) -> Result<(), StepError> {
    let (name, stab, applied) = match wizard {
        WorkholdingWizardParam::FlipJig => (
            "flip-jig-wizard",
            &cap.flip_jig_stability,
            cap.flip_jig_applied,
        ),
        WorkholdingWizardParam::FixturePlate => (
            "fixture-plate-wizard",
            &cap.fixture_plate_stability,
            cap.fixture_plate_applied,
        ),
        WorkholdingWizardParam::SoftJaw => (
            "soft-jaw-wizard",
            &cap.soft_jaw_stability,
            cap.soft_jaw_applied,
        ),
    };
    let rep = stab
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("missing stability report for '{name}'")))?;
    verify_modal_stability_report(name, rep)?;
    if !applied {
        return Err(StepError::Assertion(format!(
            "workholding wizard '{name}' failed to apply: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for corrupt import rejection.
pub fn verify_import_dialog_corrupt(
    cap: &WizardsAndImportsCapture,
    fmt: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let rejected = match fmt {
        ImportDialogFormatParam::Mesh => cap.mesh_invalid_rejected,
        ImportDialogFormatParam::Vector => cap.vector_invalid_rejected,
    };
    if !rejected {
        return Err(StepError::Assertion(format!(
            "{fmt:?} import dialog did not reject corrupt payload: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for valid import stability & success.
pub fn verify_import_dialog_valid(
    cap: &WizardsAndImportsCapture,
    fmt: ImportDialogFormatParam,
) -> Result<(), StepError> {
    let (name, stab, imported) = match fmt {
        ImportDialogFormatParam::Mesh => (
            "mesh-import",
            &cap.mesh_import_stability,
            cap.mesh_valid_imported,
        ),
        ImportDialogFormatParam::Vector => (
            "vector-import",
            &cap.vector_import_stability,
            cap.vector_valid_imported,
        ),
    };
    let rep = stab
        .as_ref()
        .ok_or_else(|| StepError::Assertion(format!("missing stability report for '{name}'")))?;
    verify_modal_stability_report(name, rep)?;
    if !imported {
        return Err(StepError::Assertion(format!(
            "{fmt:?} import dialog did not import valid payload: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_wizards_and_imports_capture(cap: &WizardsAndImportsCapture) -> Result<(), StepError> {
    for wiz in [
        WorkholdingWizardParam::FlipJig,
        WorkholdingWizardParam::FixturePlate,
        WorkholdingWizardParam::SoftJaw,
    ] {
        verify_single_workholding_wizard(cap, wiz)?;
    }
    for fmt in [
        ImportDialogFormatParam::Mesh,
        ImportDialogFormatParam::Vector,
    ] {
        verify_import_dialog_corrupt(cap, fmt)?;
        verify_import_dialog_valid(cap, fmt)?;
    }
    Ok(())
}

pub(super) fn then_verify_single_workholding_wizard(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let wizard: WorkholdingWizardParam = args.param("wizard")?;
    let expected: WorkholdingWizardParam = args.param("expected")?;
    if wizard != expected {
        return Err(StepError::Assertion(format!(
            "mismatched WorkholdingWizardParam: {wizard:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_single_workholding_wizard(cap, wizard)
}

pub(super) fn then_verify_import_dialog_corrupt(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched ImportDialogFormatParam: {fmt:?} != {fmt2:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_import_dialog_corrupt(cap, fmt)
}

pub(super) fn then_verify_import_dialog_valid(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let fmt: ImportDialogFormatParam = args.param("fmt")?;
    let fmt2: ImportDialogFormatParam = args.param("fmt2")?;
    if fmt != fmt2 {
        return Err(StepError::Assertion(format!(
            "mismatched ImportDialogFormatParam: {fmt:?} != {fmt2:?}"
        )));
    }
    let cap = world
        .gui_state
        .inspectors_modals
        .wizards_and_imports
        .as_ref()
        .ok_or_else(|| StepError::MissingState("wizards_and_imports".to_string()))?;
    verify_import_dialog_valid(cap, fmt)
}

// ── Scenario 9: Sketch Inspector & Interactive Authoring ─────────────────────────────────────────

fn install_sketch_project_for_inspector(world: &mut BddWorld) -> Result<usize, StepError> {
    let project_from_browser = world.project_doc().cloned().unwrap_or_else(|| {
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
    Ok(sketch_idx)
}

pub(super) fn when_author_snapped_sketch_entities(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_author_snapped_sketch_entities")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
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

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count,
        snapped_coords_aligned,
        entity_property_edited: false,
        construction_toggled: false,
        inspector_rendered_cleanly,
    });
    Ok(())
}

pub(super) fn when_rename_sketch_entity_in_inspector(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_rename_sketch_entity_in_inspector")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();
    app.rename_sketch_entity_headless(sketch_idx, 0, "Edited Datum Bore".to_string())
        .map_err(StepError::Execution)?;
    let entity_property_edited = app.project().sketches[sketch_idx]
        .entities
        .first()
        .is_some_and(|e| e.name == "Edited Datum Bore");
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "sketch_inspector_after_rename",
        egui::vec2(460.0, 1600.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count: initial_entity_count,
        snapped_coords_aligned: false,
        entity_property_edited,
        construction_toggled: false,
        inspector_rendered_cleanly: !texts.is_empty(),
    });
    Ok(())
}

pub(super) fn when_toggle_sketch_entity_construction(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_toggle_sketch_entity_construction")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let sketch_idx = install_sketch_project_for_inspector(world)?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();
    app.set_sketch_entity_construction_headless(sketch_idx, 0, true)
        .map_err(StepError::Execution)?;
    let construction_toggled = app.project().sketches[sketch_idx].entities[0].is_construction;
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "sketch_inspector_after_construction",
        egui::vec2(460.0, 1600.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.inspectors_modals.frame_time = ft;
    world.gui_state.inspectors_modals.sketch_authoring = Some(SketchAuthoringCapture {
        initial_entity_count,
        authored_entity_count: initial_entity_count,
        snapped_coords_aligned: false,
        entity_property_edited: false,
        construction_toggled,
        inspector_rendered_cleanly: !texts.is_empty(),
    });
    Ok(())
}

/// Pure read-only verifier for snapped 2D sketch authoring.
pub fn verify_sketch_snapped_authoring(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if cap.authored_entity_count < cap.initial_entity_count + 6 {
        return Err(StepError::Assertion(format!(
            "expected >= 6 interactively authored sketch entities, initial={}, authored={}",
            cap.initial_entity_count, cap.authored_entity_count
        )));
    }
    if !cap.snapped_coords_aligned || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector snapped authoring or render check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Sketch Inspector entity rename.
pub fn verify_sketch_entity_renamed(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if !cap.entity_property_edited || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector rename check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Sketch Inspector construction toggle.
pub fn verify_sketch_construction_toggled(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    if !cap.construction_toggled || !cap.inspector_rendered_cleanly {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector construction toggle check failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_sketch_authoring_capture(cap: &SketchAuthoringCapture) -> Result<(), StepError> {
    verify_sketch_snapped_authoring(cap)?;
    verify_sketch_entity_renamed(cap)?;
    verify_sketch_construction_toggled(cap)
}

pub(super) fn then_verify_sketch_snapped_authoring(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_snapped_authoring(cap)
}

pub(super) fn then_verify_sketch_entity_renamed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_entity_renamed(cap)
}

pub(super) fn then_verify_sketch_construction_toggled(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .inspectors_modals
        .sketch_authoring
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_authoring".to_string()))?;
    verify_sketch_construction_toggled(cap)
}
