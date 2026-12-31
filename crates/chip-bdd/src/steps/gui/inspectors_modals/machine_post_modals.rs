//! Machine Manager and Post Profile inspector modal BDD steps.

use std::sync::atomic::Ordering;

use chip_gui::panels::machine_manager::MachineEditorTab;
use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

use super::{
    MODAL_STABILITY_FRAMES, MachinePostModalsCapture, TMP_SEQ, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_workspace_tab_stability_and_ascii_glyphs, click_primary, find_text_rect,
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let _ = app.open_machine_editor_tab(Some(&builtin_id));
    if let Some(mt) = app.active_machine_tab_mut() {
        mt.custom_save_dir = Some(tmp_dir.clone());
    }

    let stability = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "machine-manager",
        "central_panel",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
    )?;

    for tab in [
        MachineEditorTab::SpecsKinematics,
        MachineEditorTab::Rotary,
        MachineEditorTab::Tools,
    ] {
        if let Some(mt) = app.active_machine_tab_mut() {
            mt.active_sub_tab = tab;
        }
        let _ = pump_panel_and_assert_ascii_glyphs(
            &ctx,
            &format!("machine_manager_tab_{tab:?}"),
            egui::vec2(1280.0, 900.0),
            &mut ft,
            2,
            |ui| app.render_headless_workspace_frame(ui),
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.builtin_machine_id.clone(),
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.builtin_machine_id.clone(),
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let custom_id = format!("custom_mill_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let _cloned = app
        .clone_machine_headless(&builtin_id, &custom_id, "Custom Shop Mill", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone machine: {e}")))?;
    let _ = app.open_machine_editor_tab(Some(&custom_id));
    if let Some(mt) = app.active_machine_tab_mut() {
        mt.custom_save_dir = Some(tmp_dir);
    }
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "machine_manager_custom_clone",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_workspace_frame(ui),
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.custom_machine_id
                .clone()
                .ok_or_else(|| StepError::MissingState("custom_machine_id".to_string()))?,
            cap.machine_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("machine_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let mut cloned = require_state!(
        app.machines().iter().find(|m| m.id == custom_id).cloned(),
        "custom machine '{custom_id}'"
    );
    cloned.spindle.max_rpm = 24_000.0;
    app.save_machine_headless(&cloned, &tmp_dir)
        .map_err(|e| StepError::Execution(format!("save machine: {e}")))?;
    let _ = app.open_machine_editor_tab(Some(&custom_id));
    if let Some(mt) = app.active_machine_tab_mut() {
        mt.machine = cloned;
        mt.custom_save_dir = Some(tmp_dir);
    }
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "machine_manager_custom_edit",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_workspace_frame(ui),
    )?;
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

pub(super) fn when_delete_custom_machine_in_dialog(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let del_rect = require_step!(
        find_text_rect(&shapes, "Delete Custom"),
        "Machine editor tab did not render 'Delete Custom'"
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        egui::vec2(1280.0, 900.0),
        ft,
        click_primary(del_rect.center()),
        |ui| app.render_headless_workspace_frame(ui),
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

    let app = require_state!(world.gui_state.app.as_mut(), "app");
    app.close_all_modals();
    let _ = app.open_post_editor_tab(Some(&builtin_id));
    if let Some(pt) = app.active_post_tab_mut() {
        pt.custom_save_dir = Some(tmp_dir.clone());
    }

    let stability = assert_workspace_tab_stability_and_ascii_glyphs(
        &ctx,
        "post-profile-inspector",
        "central_panel",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        MODAL_STABILITY_FRAMES,
        |ui| app.render_headless_workspace_frame(ui),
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.builtin_post_id.clone(),
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.builtin_post_id.clone(),
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let custom_id = format!("custom_post_{}", TMP_SEQ.fetch_add(1, Ordering::Relaxed));
    let cloned = app
        .clone_post_profile_headless(&builtin_id, &custom_id, "Custom GRBL Shop", &tmp_dir)
        .map_err(|e| StepError::Execution(format!("clone post profile: {e}")))?;
    let _ = app.open_post_editor_tab(Some(&cloned.id));
    if let Some(pt) = app.active_post_tab_mut() {
        pt.custom_save_dir = Some(tmp_dir);
    }
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "post_profile_inspector_custom_clone",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_workspace_frame(ui),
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
        let cap = require_state!(
            world
                .gui_state
                .inspectors_modals
                .machine_post_modals
                .as_ref()
        );
        (
            cap.custom_post_id
                .clone()
                .ok_or_else(|| StepError::MissingState("custom_post_id".to_string()))?,
            cap.post_save_dir
                .clone()
                .ok_or_else(|| StepError::MissingState("post_save_dir".to_string()))?,
        )
    };
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    let mut cloned = require_state!(
        app.post_profiles_snapshot()
            .into_iter()
            .find(|p| p.id == custom_id),
        "custom post profile '{custom_id}'"
    );
    cloned.coord_decimals = 4;
    app.save_post_profile_headless(&cloned, &tmp_dir)
        .map_err(|e| StepError::Execution(format!("save post profile: {e}")))?;
    let _ = app.open_post_editor_tab(Some(&custom_id));
    if let Some(pt) = app.active_post_tab_mut() {
        pt.profile = cloned;
        pt.custom_save_dir = Some(tmp_dir);
    }
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "post_profile_inspector_custom_edit",
        egui::vec2(1280.0, 900.0),
        &mut ft,
        2,
        |ui| app.render_headless_workspace_frame(ui),
    )?;
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

pub(super) fn when_delete_custom_post_profile_in_dialog(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let app = require_state!(world.gui_state.app.as_mut(), "app");
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(1280.0, 900.0), ft, Vec::new(), |ui| {
        app.render_headless_workspace_frame(ui);
    });
    let del_rect = require_step!(
        find_text_rect(&shapes, "Delete Custom"),
        "Post Profile editor tab did not render 'Delete Custom'"
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        egui::vec2(1280.0, 900.0),
        ft,
        click_primary(del_rect.center()),
        |ui| app.render_headless_workspace_frame(ui),
    );
    app.close_all_modals();
    world.gui_state.inspectors_modals.frame_time = ft;
    Ok(())
}

/// Pure read-only verifier for Machine Manager dialog (retained for unit tests).
#[cfg(test)]
pub fn verify_machine_manager_modal(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    let m_stab = require_step!(
        cap.machine_stability.as_ref(),
        "missing machine_stability report"
    );
    verify_modal_stability_report("machine-manager", m_stab)?;
    ensure_step!(
        cap.builtin_machine_readonly && cap.custom_machine_cloned_edited_deleted,
        "Machine Manager read-only or clone/edit/delete check failed: {cap:?}"
    );
    Ok(())
}

/// Pure read-only verifier for Post-Processor Profile dialog (retained for unit tests).
#[cfg(test)]
pub fn verify_post_profile_modal(cap: &MachinePostModalsCapture) -> Result<(), StepError> {
    let p_stab = require_step!(cap.post_stability.as_ref(), "missing post_stability report");
    verify_modal_stability_report("post-profile-inspector", p_stab)?;
    ensure_step!(
        cap.builtin_post_readonly && cap.custom_post_cloned_edited_deleted,
        "Post Profile read-only or clone/edit/delete check failed: {cap:?}"
    );
    Ok(())
}

define_composite_verifiers! {
    #[cfg(test)]
    pub fn verify_machine_post_modals_capture(cap: &MachinePostModalsCapture) => [verify_machine_manager_modal, verify_post_profile_modal];
}

pub(super) fn given_profile_modal_open_on_builtin(
    world: &mut BddWorld,
    kind: crate::steps::params::ProfileModalKind,
) -> Result<(), StepError> {
    match kind {
        crate::steps::params::ProfileModalKind::Machine => {
            given_machine_manager_open_on_builtin(world)
        }
        crate::steps::params::ProfileModalKind::PostProcessor => {
            given_post_profile_dialog_open_on_builtin(world)
        }
    }
}

pub(super) fn given_custom_profile_cloned_in_dialog(
    world: &mut BddWorld,
    kind: crate::steps::params::ProfileModalKind,
) -> Result<(), StepError> {
    match kind {
        crate::steps::params::ProfileModalKind::Machine => {
            given_custom_machine_cloned_in_dialog(world)
        }
        crate::steps::params::ProfileModalKind::PostProcessor => {
            given_custom_post_profile_cloned_in_dialog(world)
        }
    }
}

pub(super) fn when_profile_modal_action(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    use crate::steps::params::{ProfileModalAction as A, ProfileModalKind as K};
    match (args.param::<K>("kind")?, args.param::<A>("action")?) {
        (K::Machine, A::DeleteBuiltin) => when_attempt_delete_builtin_machine(world),
        (K::Machine, A::CloneCustom) => when_clone_custom_machine_in_dialog(world),
        (K::Machine, A::EditCustom) => when_edit_custom_machine_in_dialog(world),
        (K::Machine, A::DeleteCustom) => when_delete_custom_machine_in_dialog(world),
        (K::PostProcessor, A::DeleteBuiltin) => when_attempt_delete_builtin_post_profile(world),
        (K::PostProcessor, A::CloneCustom) => when_clone_custom_post_profile_in_dialog(world),
        (K::PostProcessor, A::EditCustom) => when_edit_custom_post_profile_in_dialog(world),
        (K::PostProcessor, A::DeleteCustom) => when_delete_custom_post_profile_in_dialog(world),
    }
}

pub(super) fn then_verify_profile_modal_stability(
    world: &mut BddWorld,
    kind: crate::steps::params::ProfileModalKind,
) -> Result<(), StepError> {
    let cap = require_state!(
        world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
    );
    match kind {
        crate::steps::params::ProfileModalKind::Machine => verify_modal_stability_report(
            "machine-manager",
            require_step!(
                cap.machine_stability.as_ref(),
                "missing machine_stability report"
            ),
        ),
        crate::steps::params::ProfileModalKind::PostProcessor => verify_modal_stability_report(
            "post-profile-inspector",
            require_step!(cap.post_stability.as_ref(), "missing post_stability report"),
        ),
    }
}

pub(super) fn then_verify_profile_modal_action(
    world: &mut BddWorld,
    args: &crate::template::StepArgs,
) -> Result<(), StepError> {
    use crate::steps::params::{ProfileModalAction as A, ProfileModalKind as K};
    let (kind, action) = (args.param::<K>("kind")?, args.param::<A>("action")?);
    let cap = require_state!(
        world
            .gui_state
            .inspectors_modals
            .machine_post_modals
            .as_ref()
    );
    let app = require_state!(world.gui_state.app.as_ref(), "app");
    match (kind, action) {
        (K::Machine, A::DeleteBuiltin) => ensure_step!(
            cap.builtin_machine_readonly,
            "expected deleting built-in machine profile to be rejected"
        ),
        (K::Machine, A::CloneCustom) => {
            let cid = require_state!(cap.custom_machine_id.as_deref(), "custom_machine_id");
            ensure_step!(
                app.machines().iter().any(|m| m.id == cid),
                "cloned custom machine '{cid}' not found in current machine list"
            );
        }
        (K::Machine, A::EditCustom) => {
            let cid = require_state!(cap.custom_machine_id.as_deref(), "custom_machine_id");
            ensure_step!(
                app.machines()
                    .iter()
                    .any(|m| m.id == cid && (m.spindle.max_rpm - 24_000.0).abs() < 1e-6),
                "custom machine '{cid}' did not persist edited spindle max_rpm=24000"
            );
        }
        (K::Machine, A::DeleteCustom) => {
            let cid = require_state!(cap.custom_machine_id.as_deref(), "custom_machine_id");
            let bid = cap.builtin_machine_id.as_str();
            ensure_step!(
                !app.machines().iter().any(|m| m.id == cid),
                "deleted custom machine '{cid}' is still present in current machine list"
            );
            ensure_step!(
                app.machines().iter().any(|m| m.id == bid && m.is_builtin),
                "built-in machine '{bid}' missing from current machine list"
            );
        }
        (K::PostProcessor, A::DeleteBuiltin) => ensure_step!(
            cap.builtin_post_readonly,
            "expected deleting built-in post-processor profile to be rejected"
        ),
        (K::PostProcessor, A::CloneCustom) => {
            let cid = require_state!(cap.custom_post_id.as_deref(), "custom_post_id");
            ensure_step!(
                app.post_profiles_snapshot().iter().any(|p| p.id == cid),
                "cloned custom post profile '{cid}' not found in available profiles"
            );
        }
        (K::PostProcessor, A::EditCustom) => {
            let cid = require_state!(cap.custom_post_id.as_deref(), "custom_post_id");
            ensure_step!(
                app.post_profiles_snapshot()
                    .iter()
                    .any(|p| p.id == cid && p.coord_decimals == 4),
                "custom post profile '{cid}' did not persist coord_decimals=4"
            );
        }
        (K::PostProcessor, A::DeleteCustom) => {
            let cid = require_state!(cap.custom_post_id.as_deref(), "custom_post_id");
            let bid = cap.builtin_post_id.as_str();
            let snaps = app.post_profiles_snapshot();
            ensure_step!(
                !snaps.iter().any(|p| p.id == cid),
                "deleted custom post profile '{cid}' is still present in available profiles"
            );
            ensure_step!(
                snaps.iter().any(|p| p.id == bid),
                "built-in post profile '{bid}' missing from available profiles"
            );
        }
    }
    Ok(())
}
