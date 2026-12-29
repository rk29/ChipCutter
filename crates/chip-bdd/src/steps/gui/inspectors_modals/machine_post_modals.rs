//! Machine Manager and Post Profile inspector modal BDD steps.

use std::sync::atomic::Ordering;

use chip_gui::panels::machine_manager::MachineEditorTab;
use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

use super::{
    MODAL_STABILITY_FRAMES, MachinePostModalsCapture, TMP_SEQ, WIN_MACHINE_MANAGER,
    WIN_POST_PROFILE_INSPECTOR, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, find_text_rect,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame, verify_modal_stability_report,
    },
    registry::StepError,
    world::BddWorld,
};

// ── Machine Manager & Post Profile Inspector Modals ──────────────────────────────────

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
