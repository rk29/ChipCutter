//! BDD steps for `behavior/gui/project_session_and_measurement.feature` (S5–S7).

use std::time::Duration;

use chip_cad::{
    CadKernel, FaceId, MeasureSnapTarget, MeasurementResult, MonstertruckKernel, SurfaceKind,
};
use chip_cam::{GeometrySelectionItem, HeightReference, Operation, OperationKind, OperationStatus};
use chip_gui::{
    app::ChipCutterApp,
    panels::{InspectorFocus, ViewportPickMode, command_palette::CommandId},
};
use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DVec3};
use chip_project::{
    ModelEntry, ProjectDocument, compute_sha256_hex, create_private_temp_extract_dir,
};

use super::{
    browser_harness::key_press,
    state::{MissingModelCapture, SessionGuardCapture, ViewportMeasureCapture},
};
use crate::{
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
    reg.when(
        "I edit the project, request to close, save the project to disk, and make another edit followed by confirming discard",
        when_exercise_unsaved_changes_guard_lifecycle,
    );
    reg.then(
        "unsaved edits trigger the close confirmation prompt, saving clears the unsaved prompt, and confirming discard allows closing without prompting",
        then_verify_unsaved_changes_guard_lifecycle,
    );

    reg.given(
        "a saved project on disk whose referenced STEP model file is missing",
        given_saved_project_with_missing_step,
    );
    reg.when(
        "I open the project and load a replacement STEP model to recover the missing part",
        when_open_missing_model_and_recover_with_replacement,
    );
    reg.then(
        "the application initially retains the missing part entry for recovery and rebinds the replacement STEP model with its updated path",
        then_verify_missing_model_recovery_and_rebind,
    );

    reg.given(
        "an open project with a focused operation in the desktop application",
        given_open_project_with_focused_op_in_app,
    );
    reg.when(
        "I activate the viewport measurement tool, pick two parallel planar faces at generated heights, apply the measured depth to the operation's bottom height, and invoke Undo",
        when_measure_two_faces_apply_bottom_z_and_undo,
    );
    reg.then(
        "the measurement tool reports the exact parallel gap and suggested bottom height, applies the depth to the operation's bottom height, and restores the prior height reference on Undo",
        then_verify_viewport_measure_and_apply_bottom_z,
    );
    reg.then(
        "pressing Escape or toggling the measurement shortcut cleanly enters and exits measurement mode",
        then_verify_measure_mode_shortcuts,
    );
}

// ════════════════════════════════════════════════════════════════════════════════════════════════
// S5, S6, S7: Session Guard, Missing Model Recovery, Viewport Measure -> Bottom Z
// ════════════════════════════════════════════════════════════════════════════════════════════════

fn given_open_clean_project_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_clean_project_in_app")?;
    let ctx = egui::Context::default();
    let app = ChipCutterApp::new_headless(&ctx);
    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    Ok(())
}

fn when_exercise_unsaved_changes_guard_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let suffix = world.rng.u32_range("session_guard_suffix", 100, 999);
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing headless app".to_string()))?;

    let clean_initially_dirty = app.has_unsaved_changes();
    let clean_initially_intercept = app.should_prompt_on_close();

    app.record_project_rename_edit("Rename Project", format!("Modified Part {suffix}"));
    let dirty_after_edit = app.has_unsaved_changes();
    let intercept_after_edit = app.should_prompt_on_close();

    app.trigger_app_close(&ctx);
    let modal_open_after_close_req = app.is_unsaved_close_modal_open();

    let tmp = create_private_temp_extract_dir("chipcutter_bdd_unsaved_guard")
        .map_err(|e| StepError::Execution(format!("temp dir creation failed: {e}")))?;
    let save_path = tmp.join(format!("saved_{suffix}.chip.toml"));
    app.save_project_file(&save_path);
    let dirty_after_save = app.has_unsaved_changes();
    let intercept_after_save = app.should_prompt_on_close();

    app.record_project_rename_edit("Second Edit", format!("Modified Again {suffix}"));
    let intercept_after_second_edit = app.should_prompt_on_close();
    app.confirm_discard_on_close();
    let intercept_after_discard_confirm = app.should_prompt_on_close();

    let _ = std::fs::remove_dir_all(&tmp);

    world.gui_domain_mig.session_guard = Some(SessionGuardCapture {
        clean_initially_dirty,
        clean_initially_intercept,
        dirty_after_edit,
        intercept_after_edit,
        modal_open_after_close_req,
        dirty_after_save,
        intercept_after_save,
        intercept_after_second_edit,
        intercept_after_discard_confirm,
    });
    Ok(())
}

fn then_verify_unsaved_changes_guard_lifecycle(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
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
    if cap.dirty_after_save || cap.intercept_after_save {
        return Err(StepError::Assertion(format!(
            "saving project must clear dirty state and close guard: {cap:?}"
        )));
    }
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
    let v1_doc = MonstertruckKernel
        .load_step_bytes(
            "original_part.step",
            v1_step.as_bytes(),
            DEFAULT_TESS_CHORD_TOL_MM,
        )
        .map_err(|e| StepError::Execution(format!("load v1 STEP failed: {e}")))?;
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

    let ctx = egui::Context::default();
    let app = ChipCutterApp::new_headless(&ctx);
    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    world.gui_domain_mig.missing_model = Some(MissingModelCapture {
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

fn when_open_missing_model_and_recover_with_replacement(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_domain_mig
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

fn then_verify_missing_model_recovery_and_rebind(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .missing_model
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing missing_model capture".to_string()))?;
    if !cap.model_none_initially || !cap.primary_entry_retained_initially {
        return Err(StepError::Assertion(format!(
            "missing STEP project must load with no active CAD model while retaining primary entry: {cap:?}"
        )));
    }
    if cap.recovered_source_name.as_deref() != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected recovered source '{}', got {:?}",
            cap.recovered_filename, cap.recovered_source_name
        )));
    }
    if cap.updated_entry_path.as_deref() != Some(cap.recovered_filename.as_str()) {
        return Err(StepError::Assertion(format!(
            "expected updated model entry path '{}', got {:?}",
            cap.recovered_filename, cap.updated_entry_path
        )));
    }
    if !cap.op_rebound_cleanly {
        return Err(StepError::Assertion(format!(
            "existing operation must rebind cleanly on recovery (not NeedsRepick): status={:?}",
            cap.op_status_after_rebind
        )));
    }
    Ok(())
}

fn given_open_project_with_focused_op_in_app(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_open_project_with_focused_op_in_app")?;
    let top_z_mm = world.rng.f64_step("measure_top_z_mm", 0.0, 20.0, 0.5);
    let depth_mm = world.rng.f64_step("measure_depth_mm", 4.0, 24.0, 0.5);
    let floor_z_mm = top_z_mm - depth_mm;

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    app.add_operation(OperationKind::Pocket2D);
    let initial_focus_matches_op = app.inspector_focus()
        == InspectorFocus::Operation {
            setup_idx: 0,
            op_idx: 0,
        };

    world.gui_domain_mig.app_ctx = Some(ctx);
    world.gui_domain_mig.app = Some(app);
    world.gui_domain_mig.vp_measure = Some(ViewportMeasureCapture {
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
    Ok(())
}

fn run_shortcut_frame(app: &mut ChipCutterApp, ctx: &egui::Context, key: egui::Key) {
    let mut out = ctx.run_ui(
        egui::RawInput {
            events: vec![key_press(key, egui::Modifiers::NONE)],
            ..Default::default()
        },
        |ui| {
            let c = ui.ctx().clone();
            app.process_global_shortcuts(&c);
        },
    );
    out.textures_delta.clear();
}

fn when_measure_two_faces_apply_bottom_z_and_undo(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_domain_mig
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::Execution("missing egui context".to_string()))?;
    let app = world
        .gui_domain_mig
        .app
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing app".to_string()))?;
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_mut()
        .ok_or_else(|| StepError::Execution("missing vp_measure state".to_string()))?;

    app.run_palette_command(CommandId::ToggleMeasureTool, &ctx);
    cap.mode_after_palette = app.pick_mode();
    cap.banner_contains_measure = app
        .pick_mode()
        .banner_text()
        .is_some_and(|b| b.contains("Measure"));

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

    app.measure_state_mut().on_click_target(top_plane.clone());
    cap.single_pick_is_single_entity = matches!(
        app.measure_state().result,
        Some(MeasurementResult::SingleEntity { .. })
    );
    cap.single_pick_anchor2_none = app.measure_state().anchor2.is_none();

    app.measure_state_mut().on_click_target(floor_plane);
    cap.pair_result = app.measure_state().result.clone();
    cap.suggested_bottom_z = app.measure_state().suggested_bottom_z_wcs();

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

    app.undo();
    if let Some(op) = app
        .project()
        .setups
        .first()
        .and_then(|s| s.operations.first())
    {
        cap.op_bottom_ref_after_undo = op.heights.bottom.reference;
    }

    // Third click restarts single-entity pick; clear resets anchors & result
    app.measure_state_mut().on_click_target(top_plane);
    cap.third_click_restarts_single = matches!(
        app.measure_state().result,
        Some(MeasurementResult::SingleEntity { .. })
    ) && app.measure_state().anchor2.is_none();
    app.measure_state_mut().clear_measurement();
    cap.clear_resets_state =
        app.measure_state().anchor1.is_none() && app.measure_state().result.is_none();

    // Global shortcuts: Escape exits, M toggles on then off
    run_shortcut_frame(app, &ctx, egui::Key::Escape);
    cap.mode_after_escape = app.pick_mode();
    run_shortcut_frame(app, &ctx, egui::Key::M);
    cap.mode_after_first_m = app.pick_mode();
    run_shortcut_frame(app, &ctx, egui::Key::M);
    cap.mode_after_second_m = app.pick_mode();
    Ok(())
}

fn then_verify_viewport_measure_and_apply_bottom_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    if !cap.initial_focus_matches_op {
        return Err(StepError::Assertion(
            "newly added operation must be focused in inspector".to_string(),
        ));
    }
    if cap.mode_after_palette != ViewportPickMode::Measure || !cap.banner_contains_measure {
        return Err(StepError::Assertion(format!(
            "ToggleMeasureTool must activate Measure mode with banner: {cap:?}"
        )));
    }
    if !cap.single_pick_is_single_entity || !cap.single_pick_anchor2_none {
        return Err(StepError::Assertion(
            "first face pick must produce SingleEntity with empty anchor2".to_string(),
        ));
    }
    match &cap.pair_result {
        Some(MeasurementResult::ParallelPlanes {
            perpendicular_gap_mm,
            ..
        }) if (*perpendicular_gap_mm - cap.depth_mm).abs() < 1e-9 => {}
        other => {
            return Err(StepError::Assertion(format!(
                "expected ParallelPlanes gap {:.4} mm, got {other:?}",
                cap.depth_mm
            )));
        }
    }
    if cap
        .suggested_bottom_z
        .is_none_or(|z| (z - cap.floor_z_mm).abs() > 1e-9)
    {
        return Err(StepError::Assertion(format!(
            "expected suggested bottom Z {:.4} mm, got {:?}",
            cap.floor_z_mm, cap.suggested_bottom_z
        )));
    }
    if cap.op_bottom_ref_after_apply != HeightReference::WcsOrigin
        || (cap.op_bottom_offset_after_apply - cap.floor_z_mm).abs() > 1e-9
    {
        return Err(StepError::Assertion(format!(
            "applying measured bottom Z must set WcsOrigin at {:.4} mm, got ref={:?}, offset={:.4}",
            cap.floor_z_mm, cap.op_bottom_ref_after_apply, cap.op_bottom_offset_after_apply
        )));
    }
    if cap.op_bottom_ref_after_undo != HeightReference::FromSelection {
        return Err(StepError::Assertion(format!(
            "Undo must restore prior bottom height reference FromSelection, got {:?}",
            cap.op_bottom_ref_after_undo
        )));
    }
    if !cap.third_click_restarts_single || !cap.clear_resets_state {
        return Err(StepError::Assertion(format!(
            "third click restart / clear_measurement failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_measure_mode_shortcuts(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_domain_mig
        .vp_measure
        .as_ref()
        .ok_or_else(|| StepError::Execution("missing vp_measure capture".to_string()))?;
    if cap.mode_after_escape != ViewportPickMode::InspectEntity
        || cap.mode_after_first_m != ViewportPickMode::Measure
        || cap.mode_after_second_m != ViewportPickMode::InspectEntity
    {
        return Err(StepError::Assertion(format!(
            "Escape/M shortcuts failed: esc={:?}, m1={:?}, m2={:?}",
            cap.mode_after_escape, cap.mode_after_first_m, cap.mode_after_second_m
        )));
    }
    Ok(())
}
