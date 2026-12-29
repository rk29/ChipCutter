//! PartTransformGizmo, KeepoutInspector, Viewport Overlays, and Manual Holding Tabs BDD steps.

use std::sync::atomic::Ordering;

use chip_cad::PartKey;
use chip_cam::{
    BoxAnchor27, GeometrySelectionItem, Operation, OperationKind, ReachAnalysisResult,
    SetupModelTransform, SetupPartPlacement, SharedAvoidRegion, StrategyParams, TabPlacementMode,
    WcsOriginMode,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_gui::{
    PartGizmoMode, WorkspacePane,
    app::ChipCutterApp,
    camera::StandardView,
    gizmo_arm_length_mm,
    panels::{InspectorFocus, SetupTab, ViewportPickMode},
};
use chip_math::{DVec3, ParamLength, Ray3};
use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Modifiers, Pos2, Rect};

use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame, pump_ui_frame_with_modifiers,
    },
    registry::StepError,
    steps::params::ViewportOverlayKindParam,
    template::StepArgs,
    world::BddWorld,
};

use super::{
    PartGizmoKeepoutCapture, TMP_SEQ, ViewportOverlaysCapture, next_frame_time,
    require_app_and_ctx, send_shortcut_key,
};

// ── PartTransformGizmo (G/R Drag + Snap + Shift Bypass + Undo) & KeepoutInspector ───

pub(super) fn given_workspace_with_placed_part_and_keepout(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_placed_part_and_keepout")?;
    let _ctx = require_app_and_ctx(world)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let stl_path = std::env::temp_dir().join(format!(
        "chip_bdd_p44_m6_gizmo_{}_{seq}.stl",
        std::process::id()
    ));
    std::fs::write(&stl_path, sample_sculpted_dome_stl_bytes())
        .map_err(|e| StepError::Execution(format!("write gizmo STL: {e}")))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let import_res = app.import_mesh_headless(&stl_path, None);
    let _ = std::fs::remove_file(&stl_path);
    import_res.map_err(|e| StepError::Execution(format!("import_mesh_headless: {e}")))?;

    let primary_id = app
        .project()
        .primary_part_model()
        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
    let part_key = PartKey::whole_model(primary_id.clone());
    app.set_setup_part_placements_headless(
        0,
        vec![SetupPartPlacement {
            model_id: primary_id,
            body_index: None,
            body_name_hint: Some("Gizmo Part".to_string()),
            included: true,
            transform: SetupModelTransform::IDENTITY,
            ..SetupPartPlacement::default()
        }],
    )
    .map_err(StepError::Execution)?;
    app.add_shared_avoid_region_headless(SharedAvoidRegion::new("avoid_gizmo", "Clamp Keep-Out"));
    app.set_active_setup_idx(0);
    app.set_selected_setup_part(Some(part_key));
    app.reset_and_fit_isometric_workspace_camera();
    Ok(())
}

fn perform_gizmo_viewport_drag(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
    screen: egui::Vec2,
    start_pos: Pos2,
    end_pos: Pos2,
    modifiers: Modifiers,
) -> Result<(), StepError> {
    let mid = Pos2::new(
        0.5 * (start_pos.x + end_pos.x),
        0.5 * (start_pos.y + end_pos.y),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(start_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(start_pos),
            egui::Event::PointerButton {
                pos: start_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(mid)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(end_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let shapes = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(end_pos),
            egui::Event::PointerButton {
                pos: end_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    let _ = assert_no_exotic_glyphs(&shapes, "part_gizmo_viewport_drag")?;
    Ok(())
}

pub(super) fn when_drag_part_gizmo_with_snap(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_drag_part_gizmo_with_snap")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    // Activate Translate mode via global `G` shortcut.
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::G, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Translate {
        return Err(StepError::Assertion(
            "pressing G with a selected part must enable PartTransformGizmo in Translate mode"
                .to_string(),
        ));
    }

    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_linear_mm = 5.0;
    app.part_gizmo_state_mut().snap_angle_deg = 15.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });

    let initial_pose = app.project().setups[0].part_placements[0].transform;
    let pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let arm_len = gizmo_arm_length_mm(app.camera(), pivot);

    let x_handle_world = pivot + DVec3::X * (arm_len * 0.6);
    let x_target_world = x_handle_world + DVec3::X * 12.3;
    let start_px = app
        .camera()
        .project_world_to_screen(x_handle_world, viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project X gizmo handle".to_string()))?;
    let end_px = app
        .camera()
        .project_world_to_screen(x_target_world, viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project X gizmo drag target".to_string()))?;

    let undo_len_before_drag = app.undo_len();
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        start_px,
        end_px,
        Modifiers::NONE,
    )?;
    let snapped_translate_x_mm = app.project().setups[0].part_placements[0]
        .transform
        .translate_mm[0];
    let undo_len_after_drag = app.undo_len();

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.inspectors_modals.undo_hook = Some(invoke_part_gizmo_undo);
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm,
        bypass_translate_x_mm: snapped_translate_x_mm,
        rotated_z_deg: initial_pose.rotate_deg[2],
        undo_len_before_drag,
        undo_len_after_drag,
        translate_x_after_undo_mm: snapped_translate_x_mm,
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

fn invoke_part_gizmo_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.undo();
    if let Some(cap) = world.gui_state.workspace_gizmos.part_gizmo_keepout.as_mut()
        && let Some(p) = app.project().setups[0].part_placements.first()
    {
        cap.translate_x_after_undo_mm = p.transform.translate_mm[0];
    }
    Ok(())
}

pub(super) fn when_drag_part_gizmo_shift_bypass(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_drag_part_gizmo_shift_bypass")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    send_shortcut_key(&ctx, app, &mut ft, egui::Key::G, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Translate {
        return Err(StepError::Assertion(
            "pressing G with a selected part must enable PartTransformGizmo in Translate mode"
                .to_string(),
        ));
    }
    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_linear_mm = 5.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let initial_pose = app.project().setups[0].part_placements[0].transform;
    let base_pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let cur_pivot = base_pivot + DVec3::X * initial_pose.translate_mm[0];
    let cur_arm = gizmo_arm_length_mm(app.camera(), cur_pivot);

    let bypass_start_px = app
        .camera()
        .project_world_to_screen(cur_pivot + DVec3::X * (cur_arm * 0.6), viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project bypass X handle".to_string()))?;
    let bypass_end_px = app
        .camera()
        .project_world_to_screen(cur_pivot + DVec3::X * (cur_arm * 0.6 + 2.37), viewport_rect)
        .ok_or_else(|| StepError::Execution("failed to project bypass X target".to_string()))?;
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        bypass_start_px,
        bypass_end_px,
        Modifiers::SHIFT,
    )?;
    let bypass_translate_x_mm = app.project().setups[0].part_placements[0]
        .transform
        .translate_mm[0];

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm: initial_pose.translate_mm[0],
        bypass_translate_x_mm,
        rotated_z_deg: initial_pose.rotate_deg[2],
        undo_len_before_drag: 0,
        undo_len_after_drag: 0,
        translate_x_after_undo_mm: initial_pose.translate_mm[0],
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

pub(super) fn when_rotate_part_gizmo_z(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_rotate_part_gizmo_z")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let part_key = app.project().setups[0]
        .part_placements
        .first()
        .map(SetupPartPlacement::part_key)
        .ok_or_else(|| StepError::MissingState("setup part placement".to_string()))?;
    app.set_selected_setup_part(Some(part_key));

    let initial_pose = app.project().setups[0].part_placements[0].transform;
    send_shortcut_key(&ctx, app, &mut ft, egui::Key::R, Modifiers::NONE);
    if !app.part_gizmo_state().enabled || app.part_gizmo_state().mode != PartGizmoMode::Rotate {
        return Err(StepError::Assertion(
            "pressing R must switch PartTransformGizmo to Rotate mode".to_string(),
        ));
    }
    app.part_gizmo_state_mut().snap_enabled = true;
    app.part_gizmo_state_mut().snap_angle_deg = 15.0;

    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let rot_pivot = app
        .effective_cad_doc_and_rev()
        .map_or(DVec3::ZERO, |(d, _)| d.aabb_mm.center());
    let rot_arm = gizmo_arm_length_mm(app.camera(), rot_pivot);
    let ring_r = rot_arm * 0.85;
    let ang0 = 45.0_f64.to_radians();
    let ang1 = 75.0_f64.to_radians();
    let r_start_px = app
        .camera()
        .project_world_to_screen(
            rot_pivot + DVec3::new(ring_r * ang0.cos(), ring_r * ang0.sin(), 0.0),
            viewport_rect,
        )
        .ok_or_else(|| StepError::Execution("failed to project Z rotate ring start".to_string()))?;
    let r_end_px = app
        .camera()
        .project_world_to_screen(
            rot_pivot + DVec3::new(ring_r * ang1.cos(), ring_r * ang1.sin(), 0.0),
            viewport_rect,
        )
        .ok_or_else(|| StepError::Execution("failed to project Z rotate ring end".to_string()))?;
    perform_gizmo_viewport_drag(
        &ctx,
        app,
        &mut ft,
        screen,
        r_start_px,
        r_end_px,
        Modifiers::NONE,
    )?;
    let rotated_z_deg = app.project().setups[0].part_placements[0]
        .transform
        .rotate_deg[2];

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.part_gizmo_keepout = Some(PartGizmoKeepoutCapture {
        initial_translate_x_mm: initial_pose.translate_mm[0],
        initial_rotate_z_deg: initial_pose.rotate_deg[2],
        snapped_translate_x_mm: initial_pose.translate_mm[0],
        bypass_translate_x_mm: initial_pose.translate_mm[0],
        rotated_z_deg,
        undo_len_before_drag: 0,
        undo_len_after_drag: 0,
        translate_x_after_undo_mm: initial_pose.translate_mm[0],
        keepout_inspector_rendered: false,
        keepout_clearance_updated: false,
    });
    Ok(())
}

pub(super) fn when_edit_keepout_inspector_clearances(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_edit_keepout_inspector_clearances")?;
    let ctx = require_app_and_ctx(world)?;
    let new_radial = world
        .rng
        .f64_step("p44m6_keepout_radial_mm", 4.0, 12.0, 2.0);
    let mut ft = next_frame_time(world);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_inspector_focus(InspectorFocus::KeepOutRegion { region_idx: 0 });
    let texts = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "keepout_inspector_pane",
        egui::vec2(460.0, 1200.0),
        &mut ft,
        3,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    app.set_shared_avoid_clearances_headless(0, Some(new_radial), Some(new_radial * 0.5))
        .map_err(StepError::Execution)?;
    let keepout_clearance_updated = app.project().avoid_regions.first().is_some_and(|r| {
        r.radial_clearance
            .as_ref()
            .is_some_and(|c| (c.value_mm - new_radial).abs() < 1e-6)
    });
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "keepout_inspector_post_edit",
        egui::vec2(460.0, 1200.0),
        &mut ft,
        2,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    world.gui_state.workspace_gizmos.frame_time = ft;
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .get_or_insert(PartGizmoKeepoutCapture {
            initial_translate_x_mm: 0.0,
            initial_rotate_z_deg: 0.0,
            snapped_translate_x_mm: 0.0,
            bypass_translate_x_mm: 0.0,
            rotated_z_deg: 0.0,
            undo_len_before_drag: 0,
            undo_len_after_drag: 0,
            translate_x_after_undo_mm: 0.0,
            keepout_inspector_rendered: false,
            keepout_clearance_updated: false,
        });
    cap.keepout_inspector_rendered = !texts.is_empty();
    cap.keepout_clearance_updated = keepout_clearance_updated;
    Ok(())
}

/// Pure read-only verifier for snapped 3D part gizmo quantized translation.
pub fn verify_part_gizmo_snapped_translation(
    cap: &PartGizmoKeepoutCapture,
) -> Result<(), StepError> {
    let snapped_delta = (cap.snapped_translate_x_mm - cap.initial_translate_x_mm).abs();
    let snapped_rem = (snapped_delta % 5.0).min(5.0 - (snapped_delta % 5.0));
    if snapped_delta < 4.5 || snapped_rem > 1e-4 {
        return Err(StepError::Assertion(format!(
            "snapped gizmo translate delta {snapped_delta:.4} mm was not quantized to 5 mm grid"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for snapped 3D part gizmo single Undo snapshot recording.
pub fn verify_part_gizmo_undo_snapshot(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    if cap.undo_len_after_drag != cap.undo_len_before_drag + 1 {
        return Err(StepError::Assertion(format!(
            "gizmo drag must record exactly 1 atomic Undo snapshot (before={}, after={})",
            cap.undo_len_before_drag, cap.undo_len_after_drag
        )));
    }
    Ok(())
}

/// Pure read-only verifier for snapped 3D part gizmo translate drag.
#[cfg(test)]
pub fn verify_part_gizmo_snapped_drag(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    verify_part_gizmo_snapped_translation(cap)?;
    verify_part_gizmo_undo_snapshot(cap)
}

/// Pure read-only verifier for standalone Undo of a snapped 3D part gizmo drag.
pub fn verify_part_gizmo_undo(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    if (cap.snapped_translate_x_mm - cap.initial_translate_x_mm).abs() < 4.5 {
        return Err(StepError::Assertion(format!(
            "precondition failed: snapped drag did not move part (initial={:.4}, snapped={:.4})",
            cap.initial_translate_x_mm, cap.snapped_translate_x_mm
        )));
    }
    if (cap.translate_x_after_undo_mm - cap.initial_translate_x_mm).abs() > 1e-6 {
        return Err(StepError::Assertion(format!(
            "single atomic Undo did not restore part translate X: initial={:.4}, after_undo={:.4}",
            cap.initial_translate_x_mm, cap.translate_x_after_undo_mm
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Shift snap-bypass translation.
pub fn verify_part_gizmo_shift_bypass(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    let bypass_delta = (cap.bypass_translate_x_mm - cap.snapped_translate_x_mm).abs();
    let bypass_rem = (bypass_delta % 5.0).min(5.0 - (bypass_delta % 5.0));
    if bypass_delta < 0.25 || bypass_rem < 0.05 {
        return Err(StepError::Assertion(format!(
            "Shift snap-bypass delta {bypass_delta:.4} mm did not bypass 5 mm grid snap"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Z rotation gizmo drag.
pub fn verify_part_gizmo_rotate_z(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    let rot_delta = (cap.rotated_z_deg - cap.initial_rotate_z_deg).abs();
    if rot_delta < 10.0 {
        return Err(StepError::Assertion(format!(
            "Rotate gizmo drag did not rotate part around Z (delta={rot_delta:.2} deg)"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_part_gizmo_shift_and_rotate(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    verify_part_gizmo_shift_bypass(cap)?;
    verify_part_gizmo_rotate_z(cap)
}

/// Pure read-only verifier for Keep-Out Inspector clearance edits.
pub fn verify_keepout_inspector_clearances(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    if !cap.keepout_inspector_rendered || !cap.keepout_clearance_updated {
        return Err(StepError::Assertion(format!(
            "KeepoutInspector render/clearance edit failed: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_part_gizmo_keepout_capture(cap: &PartGizmoKeepoutCapture) -> Result<(), StepError> {
    verify_part_gizmo_snapped_drag(cap)?;
    verify_part_gizmo_shift_and_rotate(cap)?;
    verify_part_gizmo_undo(cap)?;
    verify_keepout_inspector_clearances(cap)
}

pub(super) fn then_verify_part_gizmo_snapped_translation(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_snapped_translation(cap)
}

pub(super) fn then_verify_part_gizmo_undo_snapshot(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_undo_snapshot(cap)
}

pub(super) fn then_verify_part_gizmo_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_undo(cap)
}

pub(super) fn then_verify_part_gizmo_shift_bypass(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_shift_bypass(cap)
}

pub(super) fn then_verify_part_gizmo_rotate_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_part_gizmo_rotate_z(cap)
}

pub(super) fn then_verify_keepout_inspector_clearances(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .workspace_gizmos
        .part_gizmo_keepout
        .as_ref()
        .ok_or_else(|| StepError::MissingState("part_gizmo_keepout".to_string()))?;
    verify_keepout_inspector_clearances(cap)
}

// ── Viewport Overlays Outline (27-pt WCS, ViewCube, Reach Legend, Manual Holding Tabs) ──────────

pub(super) fn when_exercise_single_viewport_overlay(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    world.require_gui("when_exercise_single_viewport_overlay")?;
    let overlay: ViewportOverlayKindParam = args.param("overlay")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let viewport_rect = Rect::from_min_size(Pos2::ZERO, screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let wcs_default = app.project().setups[0].wcs.origin.clone();
    let mut cap = ViewportOverlaysCapture {
        wcs_origin_before: wcs_default.clone(),
        wcs_origin_after: wcs_default,
        viewcube_snapped_camera: false,
        reach_legend_rendered: false,
        manual_tabs_after_place: 0,
        manual_tabs_after_remove: 0,
    };

    match overlay {
        ViewportOverlayKindParam::Wcs27pt => {
            app.set_active_setup_idx(0);
            app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
            app.set_setup_tab(SetupTab::Wcs);
            app.set_show_27pt_dots(true);
            app.reset_and_fit_isometric_workspace_camera();

            let wcs_origin_before = app.project().setups[0].wcs.origin.clone();
            ft += 0.05;
            let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });

            let target_anchor = match &wcs_origin_before {
                WcsOriginMode::StockBoxPoint { anchor }
                    if *anchor == BoxAnchor27::TOP_FRONT_LEFT =>
                {
                    BoxAnchor27::TOP_CENTER
                }
                _ => BoxAnchor27::TOP_FRONT_LEFT,
            };
            let rs = app
                .resolve_active_setup_headless()
                .map_err(|e| StepError::Execution(format!("resolve setup: {e}")))?;
            let p_wcs = target_anchor.eval_on_stock(&rs.stock);
            let p_world = rs.frame.local_to_world_point(p_wcs);
            let corner_px = app
                .camera()
                .project_world_to_screen(p_world, viewport_rect)
                .ok_or_else(|| {
                    StepError::Execution("failed to project 27pt WCS corner".to_string())
                })?;

            ft += 0.05;
            let dot_shapes = pump_ui_frame(&ctx, screen, ft, click_primary(corner_px), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let _ = assert_no_exotic_glyphs(&dot_shapes, "wcs_27pt_corner_click")?;
            cap.wcs_origin_before = wcs_origin_before;
            cap.wcs_origin_after = app.project().setups[0].wcs.origin.clone();
        }
        ViewportOverlayKindParam::ViewCubeTop => {
            app.reset_and_fit_isometric_workspace_camera();
            ft += 0.05;
            let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let (_, fwd_before, _, _) = app.camera().basis();
            let top_btn = find_text_rect(&shapes, "Top").ok_or_else(|| {
                StepError::Assertion(
                    "ViewCube 'Top' quick-snap button was not rendered".to_string(),
                )
            })?;
            ft += 0.05;
            let vc_shapes =
                pump_ui_frame(&ctx, screen, ft, click_primary(top_btn.center()), |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
                });
            let _ = assert_no_exotic_glyphs(&vc_shapes, "viewcube_top_click")?;
            let (_, fwd_after, _, _) = app.camera().basis();
            let mut expected_top = app.camera().clone();
            expected_top.set_standard_view(StandardView::Top);
            let (_, exp_top_fwd, _, _) = expected_top.basis();
            cap.viewcube_snapped_camera = (fwd_after - exp_top_fwd).length() < 1e-5
                && (fwd_after - fwd_before).length() > 0.1;
        }
        ViewportOverlayKindParam::ReachLegend => {
            app.install_reach_result_headless(ReachAnalysisResult {
                tool_name: "6mm Flat Endmill".to_string(),
                tool_diameter_mm: 6.0,
                tool_flute_length_mm: 14.0,
                tool_effective_reach_mm: 18.0,
                tool_stickout_length_mm: 24.0,
                min_internal_radius_mm: Some(2.5),
                has_sharp_internal_corners: true,
                max_feature_depth_mm: 18.0,
                amber_count: 2,
                crimson_count: 1,
                tight_corner_count: 2,
                narrow_slot_count: 0,
                flute_exceeded_count: 1,
                stickout_exceeded_count: 0,
                highlight_faces: Vec::new(),
                highlight_edges: Vec::new(),
            });
            ft += 0.05;
            let reach_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            let reach_texts = assert_no_exotic_glyphs(&reach_shapes, "reach_legend_overlay")?;
            cap.reach_legend_rendered = reach_texts.iter().any(|t| {
                t.contains("Reach")
                    || t.contains("Reachable")
                    || t.contains("Stickout")
                    || t.contains("Flute")
            });
        }
    }

    world.gui_state.workspace_gizmos.frame_time = ft;
    world.gui_state.workspace_gizmos.viewport_overlays = Some(cap);
    Ok(())
}

pub(super) fn given_tabbed_contour_op_ready_for_manual_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_tabbed_contour_op_ready_for_manual_tabs")?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut sk = SketchLayer::new("sk_tabs", "Tab Contour Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "ent_tab_rect".to_string(),
        name: "Outer Contour".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: chip_sketch::RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(40.0),
            height: ParamLength::from_mm(30.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let _ = app.add_sketch_headless(sk);

    let mut contour_op = Operation::new(
        "op_contour_tabs",
        "Tabbed Contour",
        OperationKind::Contour2D,
    );
    contour_op
        .selections
        .push(GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_tabs".to_string(),
            entity_id: "ent_tab_rect".to_string(),
            reverse: false,
            side_flip: false,
        });
    if let StrategyParams::Contour2D(ref mut p) = *contour_op.strategy_mut() {
        p.tabs.enabled = true;
        p.tabs.placement = TabPlacementMode::Manual;
    }
    let op_idx = app
        .add_operation_with_config_headless(0, contour_op)
        .map_err(StepError::Execution)?;
    app.set_pick_mode(ViewportPickMode::PlaceContourTab {
        setup_idx: 0,
        op_idx,
    });

    let rs2 = app
        .resolve_active_setup_headless()
        .map_err(|e| StepError::Execution(format!("resolve setup for tabs: {e}")))?;
    let tab_pt_world = rs2.frame.local_to_world_point(DVec3::new(0.0, 15.0, 0.0));
    let ray_origin = rs2.frame.local_to_world_point(DVec3::new(0.0, 15.0, 60.0));
    let tab_ray = Ray3 {
        origin: ray_origin,
        dir: (tab_pt_world - ray_origin).normalize(),
    };
    world.gui_state.workspace_gizmos.manual_tab_op_idx = Some(op_idx);
    world.gui_state.workspace_gizmos.manual_tab_ray = Some(tab_ray);
    Ok(())
}

pub(super) fn when_place_manual_holding_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let tab_ray = world
        .gui_state
        .workspace_gizmos
        .manual_tab_ray
        .ok_or_else(|| StepError::MissingState("manual_tab_ray".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.trigger_manual_tab_click_headless(0, op_idx, tab_ray, 0.25, true, false);
    Ok(())
}

pub(super) fn when_remove_manual_holding_tab(world: &mut BddWorld) -> Result<(), StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let tab_ray = world
        .gui_state
        .workspace_gizmos
        .manual_tab_ray
        .ok_or_else(|| StepError::MissingState("manual_tab_ray".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.trigger_manual_tab_click_headless(0, op_idx, tab_ray, 0.25, false, true);
    Ok(())
}

/// Pure read-only verifier for current contour manual holding tab count.
pub fn verify_manual_holding_tab_count(actual: usize, expected: usize) -> Result<(), StepError> {
    if actual != expected {
        return Err(StepError::Assertion(format!(
            "expected {expected} manual holding tab(s) on contour operation, got {actual}"
        )));
    }
    Ok(())
}

fn current_manual_holding_tab_count(world: &BddWorld) -> Result<usize, StepError> {
    let op_idx = world
        .gui_state
        .workspace_gizmos
        .manual_tab_op_idx
        .ok_or_else(|| StepError::MissingState("manual_tab_op_idx".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let count = match app.project().setups[0].operations[op_idx].resolved_strategy() {
        StrategyParams::Contour2D(p) => p.tabs.manual_anchors.len(),
        _ => 0,
    };
    Ok(count)
}

pub(super) fn then_contour_has_one_manual_holding_tab(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_manual_holding_tab_count(current_manual_holding_tab_count(world)?, 1)
}

pub(super) fn then_contour_has_zero_manual_holding_tabs(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    verify_manual_holding_tab_count(current_manual_holding_tab_count(world)?, 0)
}

/// Pure read-only verifier for a single viewport overlay interaction.
pub fn verify_single_viewport_overlay(
    cap: &ViewportOverlaysCapture,
    overlay: ViewportOverlayKindParam,
) -> Result<(), StepError> {
    match overlay {
        ViewportOverlayKindParam::Wcs27pt => {
            if cap.wcs_origin_after == cap.wcs_origin_before {
                return Err(StepError::Assertion(format!(
                    "picking a 27-point stock corner did not update WCS origin (still {:?})",
                    cap.wcs_origin_after
                )));
            }
        }
        ViewportOverlayKindParam::ViewCubeTop => {
            if !cap.viewcube_snapped_camera {
                return Err(StepError::Assertion(
                    "clicking ViewCube 'Top' button did not snap camera to Top orientation"
                        .to_string(),
                ));
            }
        }
        ViewportOverlayKindParam::ReachLegend => {
            if !cap.reach_legend_rendered {
                return Err(StepError::Assertion(
                    "tool reach legend overlay did not render in viewport".to_string(),
                ));
            }
        }
    }
    Ok(())
}

/// Pure read-only composite verifier retained for unit tests.
#[cfg(test)]
pub fn verify_viewport_overlays_capture(cap: &ViewportOverlaysCapture) -> Result<(), StepError> {
    for ov in [
        ViewportOverlayKindParam::Wcs27pt,
        ViewportOverlayKindParam::ViewCubeTop,
        ViewportOverlayKindParam::ReachLegend,
    ] {
        verify_single_viewport_overlay(cap, ov)?;
    }
    verify_manual_holding_tab_count(cap.manual_tabs_after_place, 1)?;
    verify_manual_holding_tab_count(cap.manual_tabs_after_remove, 0)
}

pub(super) fn then_verify_single_viewport_overlay(
    world: &mut BddWorld,
    args: &StepArgs,
) -> Result<(), StepError> {
    let overlay: ViewportOverlayKindParam = args.param("overlay")?;
    let expected: ViewportOverlayKindParam = args.param("expected")?;
    if overlay != expected {
        return Err(StepError::Assertion(format!(
            "mismatched ViewportOverlayKindParam: {overlay:?} != {expected:?}"
        )));
    }
    let cap = world
        .gui_state
        .workspace_gizmos
        .viewport_overlays
        .as_ref()
        .ok_or_else(|| StepError::MissingState("viewport_overlays".to_string()))?;
    verify_single_viewport_overlay(cap, overlay)
}
