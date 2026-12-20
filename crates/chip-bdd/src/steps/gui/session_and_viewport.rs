//! BDD steps for `behavior/gui/project_session_and_measurement.feature`.

use std::time::Duration;

use chip_cad::{FaceId, MeasureSnapTarget, MeasurementResult, SurfaceKind};
use chip_cam::{GeometrySelectionItem, HeightReference, Operation, OperationKind, OperationStatus};
use chip_gui::{
    app::ChipCutterApp,
    panels::{InspectorFocus, ViewportPickMode, command_palette::CommandId},
};
use chip_math::DVec3;
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
};

use super::state::{MissingModelCapture, SessionGuardCapture, ViewportMeasureCapture};
use crate::{
    builders::gui_harness::{key_press, pump_ui_frame},
    registry::{StepError, StepRegistry},
    steps::cad::build_parametric_plate_step,
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // ── behavior/gui/project_session_and_measurement.feature ─────────────────────────────────
    reg.given(
        "an open clean project in the desktop application",
        given_open_clean_project_in_app,
    );
    reg.given(
        "the open project has unsaved edits in the desktop application",
        given_open_project_has_unsaved_edits,
    );
    reg.when(
        "I edit the open project in the desktop application",
        when_edit_open_project_in_app,
    );
    reg.when(
        "I request to close the desktop application",
        when_request_close_desktop_app,
    );
    reg.when(
        "I save the open project to disk in the desktop application",
        when_save_open_project_in_app,
    );
    reg.when(
        "I confirm discarding unsaved changes on close",
        when_confirm_discard_on_close,
    );
    reg.then(
        "unsaved edits trigger the close confirmation prompt",
        then_unsaved_edits_trigger_close_prompt,
    );
    reg.then(
        "saving the project clears the unsaved close confirmation prompt",
        then_saving_clears_close_prompt,
    );
    reg.then(
        "confirming discard allows closing without prompting again",
        then_confirming_discard_allows_closing,
    );

    reg.given(
        "a saved project on disk whose referenced STEP model file is missing",
        given_saved_project_with_missing_step,
    );
    reg.given(
        "the project with the missing STEP model has been opened in the desktop application",
        when_open_missing_model_project,
    );
    reg.when(
        "I open the project with the missing STEP model in the desktop application",
        when_open_missing_model_project,
    );
    reg.when(
        "I load a replacement STEP model to recover the missing part",
        when_load_replacement_step_model,
    );
    reg.then(
        "no active CAD model is loaded in the desktop workspace",
        then_no_active_cad_model_loaded,
    );
    reg.then(
        "the missing part entry is retained in the project for recovery",
        then_missing_part_entry_retained,
    );
    reg.then(
        "the primary part model path updates to the replacement STEP file",
        then_primary_part_model_path_updated,
    );
    reg.then(
        "existing operations rebind without NeedsRepick",
        then_operations_rebound_without_needs_repick,
    );

    reg.given(
        "an open project with a focused operation in the desktop application",
        given_open_project_with_focused_op_in_app,
    );
    reg.given(
        "the viewport measurement tool is active",
        when_activate_viewport_measure_tool,
    );
    reg.given(
        "a measured planar face depth has been applied to the focused operation's bottom height",
        given_measured_depth_applied_to_bottom_height,
    );
    reg.given(
        "two parallel planar faces have been measured in the 3D viewport",
        given_two_parallel_faces_measured,
    );
    reg.when(
        "I pick two parallel planar faces at generated heights in the 3D viewport",
        when_pick_two_parallel_planar_faces,
    );
    reg.when(
        "I apply the measured depth to the focused operation's bottom height",
        when_apply_measured_depth_to_bottom_height,
    );
    reg.when(
        "I clear the active viewport measurement",
        when_clear_active_viewport_measurement,
    );
    reg.when(
        "I press Escape during viewport measurement",
        when_press_escape_during_viewport_measurement,
    );
    reg.when(
        "I press the measurement shortcut key M",
        when_press_measurement_shortcut_m,
    );
    reg.then(
        "the measurement tool reports the exact parallel gap",
        then_measure_tool_reports_exact_gap,
    );
    reg.then(
        "the measurement tool suggests the measured floor as bottom height",
        then_measure_tool_suggests_floor_bottom,
    );
    reg.then(
        "applying the measured depth updates the operation's bottom height to the measured floor",
        then_apply_updates_op_bottom_height,
    );
    reg.then(
        "undo restores the operation's prior bottom height reference",
        then_undo_restores_op_bottom_height_reference,
    );
    reg.then(
        "the viewport measurement anchors and result are empty",
        then_viewport_measurement_anchors_and_result_empty,
    );
    reg.then(
        "the viewport pick mode is InspectEntity",
        then_viewport_pick_mode_is_inspect_entity,
    );
    reg.then(
        "the viewport pick mode is Measure",
        then_viewport_pick_mode_is_measure,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S5, S6, S7: Session Guard, Missing Model Recovery, Viewport Measure -> Bottom Z
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_open_clean_project_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_clean_project_in_app")?;
    let suffix = world.rng.u32_range("session_guard_suffix", 100, 999);
    let (ctx, app) = world.open_desktop_session(None)?;
    let clean_initially_dirty = app.has_unsaved_changes();
    let clean_initially_intercept = app.should_prompt_on_close();
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.gui_state.session_guard = Some(SessionGuardCapture {
        suffix,
        edit_count: 0,
        clean_initially_dirty,
        clean_initially_intercept,
        dirty_after_edit: false,
        intercept_after_edit: false,
        modal_open_after_close_req: false,
        dirty_after_save: true,
        intercept_after_save: true,
        intercept_after_second_edit: false,
        intercept_after_discard_confirm: true,
    });
    Ok(())
}

fn given_open_project_has_unsaved_edits(world: &mut BddWorld) -> Result<(), StepError> {
    when_edit_open_project_in_app(world)?;
    let cap = world
        .gui_state
        .session_guard
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    cap.intercept_after_second_edit = cap.intercept_after_edit;
    Ok(())
}

fn when_edit_open_project_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    let (edit_count, suffix) = {
        let cap = world
            .gui_state
            .session_guard
            .as_ref()
            .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
        (cap.edit_count, cap.suffix)
    };
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    if edit_count == 0 {
        app.record_project_rename_edit("Rename Project", format!("Modified Part {suffix}"));
        let dirty = app.has_unsaved_changes();
        let intercept = app.should_prompt_on_close();
        let cap = world
            .gui_state
            .session_guard
            .as_mut()
            .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
        cap.dirty_after_edit = dirty;
        cap.intercept_after_edit = intercept;
        cap.edit_count = 1;
    } else {
        app.record_project_rename_edit("Second Edit", format!("Modified Again {suffix}"));
        let intercept = app.should_prompt_on_close();
        let cap = world
            .gui_state
            .session_guard
            .as_mut()
            .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
        cap.intercept_after_second_edit = intercept;
        cap.edit_count += 1;
    }
    Ok(())
}

fn when_request_close_desktop_app(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    app.trigger_app_close(&ctx);
    let modal_open = app.is_unsaved_close_modal_open();
    let cap = world
        .gui_state
        .session_guard
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    cap.modal_open_after_close_req = modal_open;
    Ok(())
}

fn when_save_open_project_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world
        .gui_state
        .session_guard
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?
        .suffix;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    let tmp = create_private_temp_extract_dir("chipcutter_bdd_unsaved_guard")
        .map_err(|e| StepError::Execution(format!("temp dir creation failed: {e}")))?;
    let save_path = tmp.join(format!("saved_{suffix}.chip.toml"));
    app.save_project_file(&save_path);
    let dirty_after_save = app.has_unsaved_changes();
    let intercept_after_save = app.should_prompt_on_close();
    let _ = std::fs::remove_dir_all(&tmp);

    let cap = world
        .gui_state
        .session_guard
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    cap.dirty_after_save = dirty_after_save;
    cap.intercept_after_save = intercept_after_save;
    Ok(())
}

fn when_confirm_discard_on_close(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    app.confirm_discard_on_close();
    let intercept_after_discard = app.should_prompt_on_close();

    let cap = world
        .gui_state
        .session_guard
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    cap.intercept_after_discard_confirm = intercept_after_discard;
    Ok(())
}

fn then_unsaved_edits_trigger_close_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .session_guard
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    if cap.clean_initially_dirty || cap.clean_initially_intercept {
        return Err(StepError::Assertion(format!(
            "fresh project must be clean and not intercept close: {cap:?}"
        )));
    }
    if !cap.dirty_after_edit || !cap.intercept_after_edit || !cap.modal_open_after_close_req {
        return Err(StepError::Assertion(format!(
            "unsaved edit must mark project dirty and open close confirmation prompt: {cap:?}"
        )));
    }
    Ok(())
}

fn then_saving_clears_close_prompt(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .session_guard
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    if cap.dirty_after_save || cap.intercept_after_save {
        return Err(StepError::Assertion(format!(
            "saving project must clear dirty state and close guard: {cap:?}"
        )));
    }
    Ok(())
}

fn then_confirming_discard_allows_closing(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .session_guard
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing session_guard capture".to_string()))?;
    if !cap.intercept_after_second_edit || cap.intercept_after_discard_confirm {
        return Err(StepError::Assertion(format!(
            "confirming discard must clear close guard after subsequent edit: {cap:?}"
        )));
    }
    Ok(())
}

fn given_saved_project_with_missing_step(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_saved_project_with_missing_step")?;
    let suffix = world.rng.u32_range("missing_step_suffix", 100, 999);
    let lx = world.rng.f64_step("rec_plate_lx_mm", 70.0, 100.0, 5.0);
    let ly = world.rng.f64_step("rec_plate_ly_mm", 55.0, 80.0, 5.0);
    let lz = world.rng.f64_step("rec_plate_lz_mm", 12.0, 20.0, 2.0);
    let bore_x = 0.5 * lx;
    let bore_y = 0.5 * ly;
    let bore_r = world.rng.f64_step("rec_bore_r_mm", 3.5, 5.5, 0.5);
    let shift_x = world.rng.f64_step("rec_bore_shift_x_mm", 0.5, 1.5, 0.5);

    let v1_step = build_parametric_plate_step(
        "original_part.step",
        [lx, ly, lz],
        0.0,
        &[(bore_x, bore_y, bore_r)],
        &[],
        false,
    )?;
    let v1_doc = crate::steps::common::load_step_doc("original_part.step", v1_step.as_bytes())?;
    let bore_face = v1_doc
        .faces
        .iter()
        .find(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .ok_or_else(|| StepError::Execution("missing internal bore face in v1 STEP".to_string()))?;
    let binding = v1_doc
        .bind_face(bore_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind bore face".to_string()))?;

    let v2_step = build_parametric_plate_step(
        &format!("recovered_part_{suffix}.step"),
        [lx, ly, lz],
        0.0,
        &[(bore_x + shift_x, bore_y, bore_r)],
        &[],
        true,
    )?;

    let tmp = create_private_temp_extract_dir("chipcutter_bdd_missing_model")
        .map_err(|e| StepError::Execution(format!("temp dir failed: {e}")))?;
    let toml_path = tmp.join(format!("missing_step_{suffix}.chip.toml"));
    let recovered_filename = format!("recovered_part_{suffix}.step");
    let recovered_step_path = tmp.join(&recovered_filename);
    std::fs::write(&recovered_step_path, v2_step.as_bytes())
        .map_err(|e| StepError::Execution(format!("write recovered STEP failed: {e}")))?;

    let mut proj = ProjectDocument::new(format!("Missing STEP Job {suffix}"));
    proj.models.push(ModelEntry {
        id: "model_1".to_string(),
        path: format!("missing_original_{suffix}.step"),
        sha256: compute_sha256_hex(v1_step.as_bytes()),
        role: Default::default(),
        unit_override: None,
        transform: chip_cad::ModelTransform::IDENTITY,
    });
    let mut op = Operation::new("op_drill_1", "Bore Drill", OperationKind::DrillBore);
    op.selections
        .push(GeometrySelectionItem::CylindricalHole { binding });
    op.runtime_status = OperationStatus::Clean;
    if let Some(setup) = proj.setups.first_mut() {
        setup.operations.push(op);
    }
    proj.save_to_path(&toml_path)
        .map_err(|e| StepError::Execution(format!("save project failed: {e}")))?;

    let (ctx, app) = world.open_desktop_session(None)?;
    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.gui_state.missing_model = Some(MissingModelCapture {
        temp_dir: tmp,
        toml_path,
        recovered_step_path,
        recovered_filename,
        model_none_initially: false,
        primary_entry_retained_initially: false,
        recovered_source_name: None,
        updated_entry_path: None,
        op_rebound_cleanly: false,
        op_status_after_rebind: None,
    });
    Ok(())
}

fn when_open_missing_model_project(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .missing_model
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing missing_model state".to_string()))?;

    app.open_project_file(&cap.toml_path, ctx.clone());
    if !app.wait_for_model_load_settled(&ctx, Duration::from_secs(15)) {
        let _ = std::fs::remove_dir_all(&cap.temp_dir);
        return Err(StepError::Execution(
            "initial missing-model load did not settle".to_string(),
        ));
    }
    cap.model_none_initially = app.effective_cad_doc_and_rev().is_none();
    cap.primary_entry_retained_initially = app.project().primary_part_model().is_some();
    Ok(())
}

fn when_load_replacement_step_model(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .missing_model
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing missing_model state".to_string()))?;

    app.replace_step_model_with_rebind(cap.recovered_step_path.clone(), ctx.clone());
    let settled = app.wait_for_model_load_settled(&ctx, Duration::from_secs(15));
    let _ = std::fs::remove_dir_all(&cap.temp_dir);
    if !settled {
        return Err(StepError::Execution(
            "replacement STEP model load did not settle".to_string(),
        ));
    }

    cap.recovered_source_name = app
        .effective_cad_doc_and_rev()
        .map(|(doc, _)| doc.source_name.clone());
    cap.updated_entry_path = app.project().primary_part_model().map(|m| m.path.clone());
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_status_after_rebind = Some(op.runtime_status.clone());
        cap.op_rebound_cleanly = !op.selections.is_empty()
            && !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. });
    }
    Ok(())
}

fn then_no_active_cad_model_loaded(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    if app.effective_cad_doc_and_rev().is_some() {
        return Err(StepError::Assertion(
            "expected no active CAD model loaded when referenced STEP file is missing".to_string(),
        ));
    }
    Ok(())
}

fn then_missing_part_entry_retained(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    if app.project().primary_part_model().is_none() {
        return Err(StepError::Assertion(
            "missing STEP project must retain the primary part entry for recovery".to_string(),
        ));
    }
    if let Some(cap) = world.gui_state.missing_model.as_ref() {
        let _ = std::fs::remove_dir_all(&cap.temp_dir);
    }
    Ok(())
}

fn then_primary_part_model_path_updated(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .missing_model
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing missing_model capture".to_string()))?;
    let current_source = app
        .effective_cad_doc_and_rev()
        .map(|(doc, _)| doc.source_name.as_str());
    let current_path = app.project().primary_part_model().map(|m| m.path.as_str());
    if current_source != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected recovered source '{}', got {:?}",
            cap.recovered_filename, current_source
        )));
    }
    if current_path != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected updated model entry path '{}', got {:?}",
            cap.recovered_filename, current_path
        )));
    }
    Ok(())
}

fn then_operations_rebound_without_needs_repick(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let op = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::Execution("missing rebound operation".to_string()))?;
    if op.selections.is_empty() || matches!(op.runtime_status, OperationStatus::NeedsRepick { .. })
    {
        return Err(StepError::Assertion(format!(
            "existing operation must rebind cleanly on recovery (not NeedsRepick): status={:?}, selections={}",
            op.runtime_status,
            op.selections.len()
        )));
    }
    Ok(())
}

fn given_open_project_with_focused_op_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_project_with_focused_op_in_app")?;
    let top_z_mm = world.rng.f64_step("measure_top_z_mm", 0.0, 20.0, 0.5);
    let depth_mm = world.rng.f64_step("measure_depth_mm", 4.0, 24.0, 0.5);
    let floor_z_mm = top_z_mm - depth_mm;

    let (ctx, mut app) = world.open_desktop_session(None)?;
    app.add_operation(OperationKind::Pocket2D);
    let initial_focus_matches_op = app.inspector_focus()
        == InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0,
        };

    world.gui_state.app_ctx = Some(ctx);
    world.gui_state.app = Some(app);
    world.gui_state.vp_measure = Some(ViewportMeasureCapture {
        top_z_mm,
        depth_mm,
        floor_z_mm,
        initial_focus_matches_op,
        mode_after_palette: ViewportPickMode::InspectEntity,
        banner_contains_measure: false,
        single_pick_is_single_entity: false,
        single_pick_anchor2_none: false,
        pair_result: None,
        suggested_bottom_z: None,
        op_bottom_ref_after_apply: HeightReference::FromSelection,
        op_bottom_offset_after_apply: 0.0,
        op_bottom_ref_after_undo: HeightReference::WcsOrigin,
        third_click_restarts_single: false,
        clear_resets_state: false,
        mode_after_escape: ViewportPickMode::Measure,
        mode_after_first_m: ViewportPickMode::InspectEntity,
        mode_after_second_m: ViewportPickMode::Measure,
    });
    world.cam_2d.expected_undo_check = Some(then_undo_restores_op_bottom_height_reference);
    Ok(())
}

fn run_shortcut_frame(app: &mut ChipCutterApp, ctx: &egui::Context, key: egui::Key) {
    let _ = pump_ui_frame(
        ctx,
        egui::vec2(1280.0, 800.0),
        1.0,
        vec![key_press(key, egui::Modifiers::NONE)],
        |ui| {
            let c = ui.ctx().clone();
            app.process_global_shortcuts(&c);
        },
    );
}

fn given_two_parallel_faces_measured(world: &mut BddWorld) -> Result<(), StepError> {
    when_activate_viewport_measure_tool(world)?;
    when_pick_two_parallel_planar_faces(world)
}

fn given_measured_depth_applied_to_bottom_height(world: &mut BddWorld) -> Result<(), StepError> {
    given_two_parallel_faces_measured(world)?;
    when_apply_measured_depth_to_bottom_height(world)
}

fn when_activate_viewport_measure_tool(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    app.run_palette_command(CommandId::ToggleMeasureTool, &ctx);
    cap.mode_after_palette = app.pick_mode();
    cap.banner_contains_measure = app
        .pick_mode()
        .banner_text()
        .is_some_and(|b| b.contains("Measure"));
    Ok(())
}

fn when_pick_two_parallel_planar_faces(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    let top_plane = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(1),
        point_wcs: DVec3::new(10.0, 10.0, cap.top_z_mm),
        normal_wcs: DVec3::Z,
        z_wcs: cap.top_z_mm,
        area_mm2: 500.0,
    };
    let floor_plane = MeasureSnapTarget::BRepPlanarFace {
        face_id: FaceId(2),
        point_wcs: DVec3::new(10.0, 10.0, cap.floor_z_mm),
        normal_wcs: DVec3::Z,
        z_wcs: cap.floor_z_mm,
        area_mm2: 200.0,
    };

    app.measure_state_mut().on_click_target(top_plane);
    cap.single_pick_is_single_entity = matches!(
        app.measure_state().result,
        Some(MeasurementResult::SingleEntity { .. })
    );
    cap.single_pick_anchor2_none = app.measure_state().anchor2.is_none();

    app.measure_state_mut().on_click_target(floor_plane);
    cap.pair_result = app.measure_state().result.clone();
    cap.suggested_bottom_z = app.measure_state().suggested_bottom_z_wcs();
    Ok(())
}

fn when_apply_measured_depth_to_bottom_height(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    if let Some(suggested_z) = cap.suggested_bottom_z {
        app.apply_measured_bottom_z(suggested_z);
    }
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_bottom_ref_after_apply = op.heights.bottom.reference;
        cap.op_bottom_offset_after_apply = op.heights.bottom.offset.value_mm;
    }
    Ok(())
}

pub(super) fn when_undo_measured_bottom_height(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_state
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    app.undo();
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_bottom_ref_after_undo = op.heights.bottom.reference;
    }
    Ok(())
}

fn when_clear_active_viewport_measurement(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    app.measure_state_mut().clear_measurement();
    Ok(())
}

fn when_press_escape_during_viewport_measurement(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    run_shortcut_frame(app, &ctx, egui::Key::Escape);
    Ok(())
}

fn when_press_measurement_shortcut_m(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    run_shortcut_frame(app, &ctx, egui::Key::M);
    Ok(())
}

fn then_measure_tool_reports_exact_gap(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    if !cap.initial_focus_matches_op {
        return Err(StepError::Assertion(
            "newly added operation must be focused in inspector".to_string(),
        ));
    }
    if app.pick_mode() != ViewportPickMode::Measure || !cap.banner_contains_measure {
        return Err(StepError::Assertion(format!(
            "ToggleMeasureTool must activate Measure mode with banner: pick_mode={:?}",
            app.pick_mode()
        )));
    }
    match &app.measure_state().result {
        Some(MeasurementResult::ParallelPlanes {
            perpendicular_gap_mm,
            ..
        }) if (*perpendicular_gap_mm - cap.depth_mm).abs() < 1e-9 => Ok(()),
        other => Err(StepError::Assertion(format!(
            "expected ParallelPlanes gap {:.4} mm, got {other:?}",
            cap.depth_mm
        ))),
    }
}

fn then_measure_tool_suggests_floor_bottom(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let suggested = app.measure_state().suggested_bottom_z_wcs();
    if suggested.is_none_or(|z| (z - cap.floor_z_mm).abs() > 1e-9) {
        return Err(StepError::Assertion(format!(
            "expected suggested bottom Z {:.4} mm, got {suggested:?}",
            cap.floor_z_mm
        )));
    }
    Ok(())
}

fn then_apply_updates_op_bottom_height(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let op = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::Execution("missing focused op".to_string()))?;
    if op.heights.bottom.reference != HeightReference::WcsOrigin
        || (op.heights.bottom.offset.value_mm - cap.floor_z_mm).abs() > 1e-9
    {
        return Err(StepError::Assertion(format!(
            "applying measured bottom Z must set WcsOrigin at {:.4} mm, got ref={:?}, offset={:.4}",
            cap.floor_z_mm, op.heights.bottom.reference, op.heights.bottom.offset.value_mm
        )));
    }
    Ok(())
}

fn then_undo_restores_op_bottom_height_reference(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let op = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .ok_or_else(|| StepError::Execution("missing focused op".to_string()))?;
    if op.heights.bottom.reference != HeightReference::FromSelection {
        return Err(StepError::Assertion(format!(
            "Undo must restore prior bottom height reference FromSelection, got {:?}",
            op.heights.bottom.reference
        )));
    }
    Ok(())
}

fn then_viewport_measurement_anchors_and_result_empty(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let ms = app.measure_state();
    if ms.anchor1.is_some() || ms.anchor2.is_some() || ms.result.is_some() {
        return Err(StepError::Assertion(format!(
            "clearing viewport measurement must leave anchors and result empty: a1={} a2={} res={}",
            ms.anchor1.is_some(),
            ms.anchor2.is_some(),
            ms.result.is_some()
        )));
    }
    Ok(())
}

fn then_viewport_pick_mode_is_inspect_entity(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    if app.pick_mode() != ViewportPickMode::InspectEntity {
        return Err(StepError::Assertion(format!(
            "expected current viewport pick mode InspectEntity, got {:?}",
            app.pick_mode()
        )));
    }
    Ok(())
}

fn then_viewport_pick_mode_is_measure(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    if app.pick_mode() != ViewportPickMode::Measure {
        return Err(StepError::Assertion(format!(
            "expected current viewport pick mode Measure, got {:?}",
            app.pick_mode()
        )));
    }
    Ok(())
}
