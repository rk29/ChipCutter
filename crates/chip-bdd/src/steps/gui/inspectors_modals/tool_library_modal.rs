//! Tool Library modal and Project Tool inspector BDD steps.

use chip_gui::{WorkspacePane, panels::InspectorFocus};
use chip_tools::CutterGeometry;

use super::{
    MODAL_STABILITY_FRAMES, ToolLibraryModalCapture, WIN_TOOL_LIBRARY, next_frame_time,
    require_app_and_ctx,
};
#[cfg(test)]
use crate::builders::gui_harness::verify_modal_stability_report;
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_containing, find_text_rect_near_row, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame,
    },
    registry::StepError,
    world::BddWorld,
};

// ── Tool Library Modal + Project Tool Inspector ──────────────────────────────────────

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
