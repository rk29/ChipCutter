//! Tool Library document tab and Project Tool inspector BDD steps.

use chip_gui::{WorkspacePane, app::TabKind, panels::InspectorFocus};
use chip_tools::CutterGeometry;

use super::{
    MODAL_STABILITY_FRAMES, ToolLibraryModalCapture, next_frame_time, require_app_and_ctx,
};
#[cfg(test)]
use crate::builders::gui_harness::verify_modal_stability_report;
use crate::{
    builders::gui_harness::{
        assert_workspace_tab_stability_and_ascii_glyphs, click_primary, find_text_rect,
        find_text_rect_containing, find_text_rect_near_row, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame,
    },
    registry::StepError,
    world::BddWorld,
};

// ── Tool Library Modal + Project Tool Inspector ──────────────────────────────────────

fn undo_tool_library_embed(world: &mut BddWorld) -> Result<(), StepError> {
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.undo();
    if let Some(cap) = world.gui_state.inspectors_modals.tool_library.as_mut() {
        cap.project_tools_after_undo = app.project().tools.len();
    }
    Ok(())
}

pub(super) fn then_undo_restores_tool_library_embed(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
    verify_tool_library_embed_undo(cap)
}

define_multi_verifiers! {
    pub fn verify_tool_library_embed_undo(cap: &ToolLibraryModalCapture) {
        cap.project_tools_after_embed > cap.project_tools_before => "precondition failed: embed did not increase project tools (before={}, after_embed={})",
        cap.project_tools_before,
        cap.project_tools_after_embed;
        cap.project_tools_after_undo == cap.project_tools_before => "Undo did not restore prior project tool count: before={}, after_embed={}, after_undo={}",
        cap.project_tools_before,
        cap.project_tools_after_embed,
        cap.project_tools_after_undo;
    }
}

pub(super) fn when_open_tool_library_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_open_tool_library_dialog")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let _ = app.open_tool_library_tab();

    let stability = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "tool-library",
        "central_panel",
        egui::vec2(1280.0, 1080.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    let count_before = app.global_tools().tools.len();
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let new_rect = require_step!(
        find_text_rect_containing(&shapes, "+ New Cutter"),
        "Tool Library tab did not render '+ New Cutter' button"
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(new_rect.center()), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let sel_idx = app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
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
            app.render_headless_workspace_frame(ui);
        });
        ft += 0.05;
        let open_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
            app.render_headless_workspace_frame(ui);
        });
        if let Some(ball_rect) = find_text_rect(&open_shapes, "Ball Endmill") {
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, click_primary(ball_rect.center()), |ui| {
                app.render_headless_workspace_frame(ui);
            });
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_workspace_frame(ui);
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    let sel_idx = app
        .active_tool_library_tab()
        .map_or(0, |tl| tl.editor.selected_tool_idx);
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
            app.render_headless_workspace_frame(ui);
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
            |ui| app.render_headless_workspace_frame(ui),
        );
        ft += 0.05;
        let _ = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            "tool_library_presets_editor",
            screen,
            &mut ft,
            2,
            |ui| app.render_headless_workspace_frame(ui),
        )?;
        let cur_idx = app
            .active_tool_library_tab()
            .map_or(0, |tl| tl.editor.selected_tool_idx);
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    let count_before = app.global_tools().tools.len();
    ft += 0.05;
    let clone_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let dup_rect = require_step!(
        find_text_rect(&clone_shapes, "Duplicate Tool"),
        "Tool Library tab did not render 'Duplicate Tool'"
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(dup_rect.center()), |ui| {
        app.render_headless_workspace_frame(ui);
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    let count_before = app.global_tools().tools.len();
    ft += 0.05;
    let del_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let del_rect = require_step!(
        find_text_rect(&del_shapes, "Delete Tool"),
        "Tool Library tab did not render 'Delete Tool'"
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(del_rect.center()), |ui| {
        app.render_headless_workspace_frame(ui);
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");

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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let screen = egui::vec2(1280.0, 1080.0);

    let project_tools_before = app.project().tools.len();
    ft += 0.05;
    let embed_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let embed_rect = require_step!(
        find_text_rect(&embed_shapes, "Sync / Embed into Active Project"),
        "Tool Library tab did not render 'Sync / Embed into Active Project'"
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(embed_rect.center()), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let project_tools_after_embed = app.project().tools.len();

    // Switch back to the CAM project tab so Project Tool Inspector and subsequent Undo operate on it.
    if let Some(cam_id) = app
        .tab_summaries()
        .into_iter()
        .find(|t| t.kind == TabKind::CamProject)
        .map(|t| chip_gui::app::TabId(t.tab_id))
    {
        let _ = app.switch_to_tab(cam_id);
    }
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
    ensure_step!(
        cap.created_cutter && cap.edited_geometry && cap.managed_presets,
        "Tool Library create/edit/preset workflow incomplete: {cap:?}"
    );
    Ok(())
}

define_capture_verifiers! {
    #[cfg(test)]
    pub fn verify_tool_library_clone_delete(cap: &ToolLibraryModalCapture) => cap.cloned_cutter && cap.deleted_cutter, "Tool Library clone/delete workflow incomplete: {cap:?}";
    #[cfg(test)]
    pub fn verify_tool_library_fusion_and_embed(cap: &ToolLibraryModalCapture) => cap.imported_fusion_tools != 0
            && cap.project_tool_inspector_rendered
            && cap.project_tools_after_embed > cap.project_tools_before, "Tool Library Fusion import / embed workflow incomplete: {cap:?}";
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_tool_library_modal_capture(cap: &ToolLibraryModalCapture) => [verify_tool_library_create_edit_preset, verify_tool_library_clone_delete, verify_tool_library_fusion_and_embed];
}

pub(super) fn when_tool_library_modal_action(
    world: &mut BddWorld,
    action: crate::steps::params::ToolLibraryModalAction,
) -> Result<(), StepError> {
    use crate::steps::params::ToolLibraryModalAction as A;
    match action {
        A::CreateCutter => when_tool_library_create_cutter(world),
        A::EditBallGeometry => when_tool_library_edit_ball_geometry(world),
        A::AddPreset => when_tool_library_add_preset(world),
        A::CloneCutter => when_tool_library_clone_cutter(world),
        A::DeleteCutter => when_tool_library_delete_cutter(world),
        A::ImportFusion => when_tool_library_import_fusion(world),
        A::EmbedCutter => when_tool_library_embed_selected(world),
    }
}

pub(super) fn then_tool_library_modal_action(
    world: &mut BddWorld,
    action: crate::steps::params::ToolLibraryModalAction,
) -> Result<(), StepError> {
    use crate::steps::params::ToolLibraryModalAction as A;
    match action {
        A::CreateCutter | A::CloneCutter => {
            let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
            ensure_step!(
                cap.global_tools_after == cap.global_tools_before + 1,
                "expected global tool count to increase by 1 (before={}, after={})",
                cap.global_tools_before,
                cap.global_tools_after
            );
        }
        A::DeleteCutter => {
            let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
            ensure_step!(
                cap.global_tools_after + 1 == cap.global_tools_before,
                "expected global tool count to decrease by 1 (before={}, after={})",
                cap.global_tools_before,
                cap.global_tools_after
            );
        }
        A::EditBallGeometry => {
            let app = require_state!(world.gui_state.app.as_mut(), "app");
            let sel_idx = app
                .active_tool_library_tab()
                .map_or(0, |tl| tl.editor.selected_tool_idx);
            ensure_step!(
                app.global_tools()
                    .tools
                    .get(sel_idx)
                    .is_some_and(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. })),
                "selected custom cutter does not currently have Ball Endmill geometry"
            );
        }
        A::AddPreset => {
            let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
            ensure_step!(
                cap.presets_after == cap.presets_before + 1,
                "expected selected cutter preset count to increase by 1 (before={}, after={})",
                cap.presets_before,
                cap.presets_after
            );
        }
        A::ImportFusion => {
            let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
            ensure_step!(
                cap.imported_fusion_tools != 0,
                "expected at least 1 Fusion cutter imported into Tool Library"
            );
        }
        A::EmbedCutter => {
            let cap = require_state!(world.gui_state.inspectors_modals.tool_library.as_ref());
            ensure_step!(
                cap.project_tools_after_embed == cap.project_tools_before + 1,
                "expected project tool count to increase by 1 (before={}, after={})",
                cap.project_tools_before,
                cap.project_tools_after_embed
            );
            ensure_step!(
                cap.project_tool_inspector_rendered,
                "Project Tool Inspector did not render non-empty text"
            );
        }
    }
    Ok(())
}
