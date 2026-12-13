//! Headless `egui` Model Properties & Setup Properties scope-separation BDD steps
//! (`behavior/gui/model_inspector_setup_scope.feature`):
//! - Verifies Model Properties renders strictly project-global model details, role, import units,
//!   and uniform scale controls while omitting setup-scoped orientation/placement controls.
//! - Verifies Setup Properties exclusively hosts setup-scoped orientation/placement controls and
//!   migrates a saved legacy project-level model pose into Setup 1 without altering Setup 2.

use std::sync::atomic::{AtomicU64, Ordering};

use chip_cad::{CadDocument, ModelTransform, euler_xyz_deg_to_rotation_matrix};
use chip_cam::{Setup, SetupModelTransform, WorkOffsetSlot};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_gui::panels::{
    InspectorFocus, SetupTab, ViewportPickMode,
    model_inspector::{ModelInspectorCtx, show_model_inspector},
    setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
};
use chip_project::UndoHistory;

use crate::{
    builders::gui_harness::{
        click_primary, collect_texts, find_text_rect_containing, pump_ui_frame,
    },
    registry::{StepError, StepRegistry},
    world::BddWorld,
};

const BANNED_GLYPHS: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Captured rendered texts from the Model Properties inspector.
#[derive(Debug, Clone)]
pub struct ModelPropertiesInspectCapture {
    pub texts: Vec<String>,
}

/// Captured rendered texts from the Setup Properties `[WCS & Post]` inspector.
#[derive(Debug, Clone)]
pub struct SetupPoseInspectCapture {
    pub texts: Vec<String>,
    pub expect_legacy_banner: bool,
}

/// Captured pre- and post-migration state when migrating a saved legacy model pose to Setup 1.
#[derive(Debug, Clone)]
pub struct LegacyPoseMigrationCapture {
    pub expected_legacy_rotate_deg: [f64; 3],
    pub expected_legacy_translate_mm: [f64; 3],
    pub expected_preserved_scale: [f64; 3],
    pub setup_2_pose_before: SetupModelTransform,
    pub model_transform_changed: bool,
    pub fit_camera_requested: bool,
    pub legacy_model_transform_after: ModelTransform,
    pub setup_1_pose_after: SetupModelTransform,
    pub setup_2_pose_after: SetupModelTransform,
}

/// Scenario state for `behavior/gui/model_inspector_setup_scope.feature`.
#[derive(Debug, Default)]
pub struct ModelInspectorScopeCapture {
    pub cad_doc: Option<CadDocument>,
    pub frame_time: f64,
    pub expected_legacy_rotate_deg: [f64; 3],
    pub expected_legacy_translate_mm: [f64; 3],
    pub expected_preserved_scale: [f64; 3],
    pub setup_2_pose_before: SetupModelTransform,
    pub migrate_button_pos: Option<egui::Pos2>,
    pub model_props: Option<ModelPropertiesInspectCapture>,
    pub setup_pose: Option<SetupPoseInspectCapture>,
    pub migration: Option<LegacyPoseMigrationCapture>,
}

pub(super) fn register(reg: &mut StepRegistry) {
    reg.given(
        "the workspace contains an imported 3D model and a setup",
        given_workspace_contains_imported_model_and_setup,
    );
    reg.given(
        "the workspace contains a legacy project with a saved model pose and two setups",
        given_workspace_contains_legacy_project_with_pose_and_two_setups,
    );
    reg.when(
        "I inspect the Model Properties inspector for the selected model",
        when_inspect_model_properties_for_selected_model,
    );
    reg.when(
        "I inspect the Setup Properties inspector for Setup 1",
        when_inspect_setup_properties_for_setup_1,
    );
    reg.when(
        "I apply legacy pose migration to Setup 1",
        when_apply_legacy_pose_migration_to_setup_1,
    );
    reg.then(
        "the Model Properties inspector shows model details, role, import units, and uniform scale controls",
        then_model_inspector_shows_project_level_controls,
    );
    reg.then(
        "the Model Properties inspector omits setup-scoped orientation and placement controls",
        then_model_inspector_omits_setup_pose_controls,
    );
    reg.then(
        "the Setup Properties inspector displays setup-scoped orientation and placement controls for the active setup",
        then_setup_inspector_displays_setup_pose_controls,
    );
    reg.then(
        "migrating the legacy model pose copies the saved orientation and placement into Setup 1 without altering Setup 2",
        then_legacy_pose_migration_copies_to_setup_1_without_altering_setup_2,
    );
}

fn import_generated_mesh_into_workspace(
    world: &mut BddWorld,
    prefix: &str,
) -> Result<CadDocument, StepError> {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = std::env::temp_dir().join(format!(
        "chip_bdd_{prefix}_{}_{}.stl",
        std::process::id(),
        seq
    ));
    let stl_bytes = sample_sculpted_dome_stl_bytes();
    std::fs::write(&tmp_path, &stl_bytes)
        .map_err(|e| StepError::Execution(format!("failed to write temp mesh: {e}")))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let import_res = app.import_mesh_headless(&tmp_path, None);
    let _ = std::fs::remove_file(&tmp_path);
    import_res.map_err(|e| StepError::Execution(format!("import_mesh_headless failed: {e}")))
}

fn given_workspace_contains_imported_model_and_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_contains_imported_model_and_setup")?;
    let scale = world.rng.f64_step("model_insp_scale", 0.75, 2.0, 0.25);
    let _doc = import_generated_mesh_into_workspace(world, "model_insp_scope")?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    let xf = ModelTransform {
        rotate_deg: [0.0; 3],
        translate_mm: [0.0; 3],
        scale: [scale, scale, scale],
    };
    let doc = app
        .apply_model_transform_headless(0, xf)
        .map_err(|e| StepError::Execution(format!("apply_model_transform_headless failed: {e}")))?;

    if app.project().setups.is_empty() {
        app.project_mut()
            .setups
            .push(Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54));
    }

    world.gui_state.model_inspector_scope = ModelInspectorScopeCapture {
        cad_doc: Some(doc),
        frame_time: 2.0,
        ..Default::default()
    };
    Ok(())
}

fn given_workspace_contains_legacy_project_with_pose_and_two_setups(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("given_workspace_contains_legacy_project_with_pose_and_two_setups")?;
    let rot_x = world.rng.f64_step("legacy_rot_x_deg", 15.0, 90.0, 15.0);
    let rot_y = world.rng.f64_step("legacy_rot_y_deg", -45.0, 45.0, 15.0);
    let rot_z = world.rng.f64_step("legacy_rot_z_deg", -60.0, 60.0, 15.0);
    let tx = world.rng.f64_step("legacy_tx_mm", 4.0, 18.0, 2.0);
    let ty = world.rng.f64_step("legacy_ty_mm", -16.0, -4.0, 2.0);
    let tz = world.rng.f64_step("legacy_tz_mm", 2.0, 12.0, 2.0);
    let scale = world.rng.f64_step("legacy_scale", 1.25, 2.5, 0.25);

    let s2_rot_z = world.rng.f64_step("setup2_rot_z_deg", 30.0, 150.0, 30.0);
    let s2_tx = world.rng.f64_step("setup2_tx_mm", -20.0, -5.0, 5.0);
    let s2_ty = world.rng.f64_step("setup2_ty_mm", 5.0, 20.0, 5.0);

    let _doc = import_generated_mesh_into_workspace(world, "legacy_pose_scope")?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let legacy_xf = ModelTransform {
        rotate_deg: [rot_x, rot_y, rot_z],
        translate_mm: [tx, ty, tz],
        scale: [scale, scale, scale],
    };
    let doc = app
        .apply_model_transform_headless(0, legacy_xf)
        .map_err(|e| StepError::Execution(format!("apply_model_transform_headless failed: {e}")))?;

    let setup2_pose =
        SetupModelTransform::with_euler_deg([0.0, 0.0, s2_rot_z], [s2_tx, s2_ty, 0.0]);
    let proj = app.project_mut();
    if proj.setups.is_empty() {
        proj.setups
            .push(Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54));
    }
    proj.setups[0].model_transform = SetupModelTransform::IDENTITY;
    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    setup2.model_transform = setup2_pose;
    proj.setups.push(setup2);

    world.gui_state.model_inspector_scope = ModelInspectorScopeCapture {
        cad_doc: Some(doc),
        frame_time: 2.0,
        expected_legacy_rotate_deg: legacy_xf.rotate_deg,
        expected_legacy_translate_mm: legacy_xf.translate_mm,
        expected_preserved_scale: legacy_xf.scale,
        setup_2_pose_before: setup2_pose,
        ..Default::default()
    };
    Ok(())
}

fn when_inspect_model_properties_for_selected_model(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("egui context".to_string()))?;
    let doc = world
        .gui_state
        .model_inspector_scope
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("imported model cad_doc".to_string()))?;
    let mut frame_time = world.gui_state.model_inspector_scope.frame_time;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let mut history = UndoHistory::default();
    let mut lock_uniform = true;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut focus = InspectorFocus::Model { model_idx: 0 };

    let mut last_shapes = Vec::new();
    for _ in 0..2 {
        frame_time += 0.05;
        last_shapes = pump_ui_frame(
            &ctx,
            egui::vec2(480.0, 1100.0),
            frame_time,
            Vec::new(),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_model_inspector(
                        ui,
                        ModelInspectorCtx {
                            project: app.project_mut(),
                            model_idx: 0,
                            history: &mut history,
                            cad_doc: Some(&doc),
                            lock_uniform_scale: &mut lock_uniform,
                            pick_mode: &mut pick_mode,
                            focus: &mut focus,
                        },
                    );
                });
            },
        );
    }

    let mut texts = Vec::new();
    for cs in &last_shapes {
        collect_texts(&cs.shape, &mut texts);
    }

    world.gui_state.model_inspector_scope.frame_time = frame_time;
    world.gui_state.model_inspector_scope.model_props =
        Some(ModelPropertiesInspectCapture { texts });
    Ok(())
}

fn step_setup_inspector_frame(
    ctx: &egui::Context,
    project: &mut chip_project::ProjectDocument,
    history: &mut UndoHistory,
    doc: &CadDocument,
    frame_time: &mut f64,
    events: Vec<egui::Event>,
) -> (
    Vec<egui::epaint::ClippedShape>,
    chip_gui::panels::setup_inspector::SetupInspectorResult,
) {
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut sel_fix = None;
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post: Option<String> = None;
    let mut m_changed = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;
    let mut res = Default::default();

    *frame_time += 0.05;
    let shapes = pump_ui_frame(ctx, egui::vec2(500.0, 1400.0), *frame_time, events, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            res = show_setup_inspector(
                ui,
                SetupInspectorCtx {
                    project,
                    setup_idx: 0,
                    history,
                    project_dir: None,
                    cad_doc: Some(doc),
                    resolved: None,
                    resolved_fixtures: &[],
                    fixture_safety: FixtureSafetySummary::default(),
                    tab: &mut tab,
                    pick_mode: &mut pick_mode,
                    selected_fixture_idx: &mut sel_fix,
                    show_fixtures: &mut show_fix,
                    show_27pt_dots: &mut show_27,
                    show_z_planes: &mut show_z,
                    machines: &[],
                    open_machine_manager: &mut open_mm,
                    open_post_inspector: &mut open_post,
                    machine_changed: &mut m_changed,
                    switch_machine_id: &mut sw_mid,
                    import_fixture_requested: &mut imp_fix,
                    open_flip_jig_wizard: &mut open_fj,
                    open_fixture_plate_wizard: &mut open_fp,
                    open_soft_jaw_wizard: &mut open_sj,
                    multi_part: None,
                },
            );
        });
    });
    (shapes, res)
}

fn when_inspect_setup_properties_for_setup_1(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("egui context".to_string()))?;
    let doc = world
        .gui_state
        .model_inspector_scope
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("imported model cad_doc".to_string()))?;
    let mut frame_time = world.gui_state.model_inspector_scope.frame_time;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let mut history = UndoHistory::default();
    let _ = step_setup_inspector_frame(
        &ctx,
        app.project_mut(),
        &mut history,
        &doc,
        &mut frame_time,
        Vec::new(),
    );
    let (shapes, _) = step_setup_inspector_frame(
        &ctx,
        app.project_mut(),
        &mut history,
        &doc,
        &mut frame_time,
        Vec::new(),
    );

    let mut texts = Vec::new();
    for cs in &shapes {
        collect_texts(&cs.shape, &mut texts);
    }
    let migrate_btn =
        find_text_rect_containing(&shapes, "Migrate Pose to Active Setup").map(|r| r.center());

    world.gui_state.model_inspector_scope.frame_time = frame_time;
    world.gui_state.model_inspector_scope.migrate_button_pos = migrate_btn;
    world.gui_state.model_inspector_scope.setup_pose = Some(SetupPoseInspectCapture {
        texts,
        expect_legacy_banner: true,
    });
    Ok(())
}

fn when_apply_legacy_pose_migration_to_setup_1(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = world
        .gui_state
        .app_ctx
        .clone()
        .ok_or_else(|| StepError::MissingState("egui context".to_string()))?;
    let doc = world
        .gui_state
        .model_inspector_scope
        .cad_doc
        .clone()
        .ok_or_else(|| StepError::MissingState("imported model cad_doc".to_string()))?;
    let migrate_pos = world
        .gui_state
        .model_inspector_scope
        .migrate_button_pos
        .ok_or_else(|| {
            StepError::Assertion(
                "Setup Properties inspector did not render 'Migrate Pose to Active Setup' button"
                    .to_string(),
            )
        })?;
    let mut frame_time = world.gui_state.model_inspector_scope.frame_time;
    let expected_legacy_rotate_deg = world
        .gui_state
        .model_inspector_scope
        .expected_legacy_rotate_deg;
    let expected_legacy_translate_mm = world
        .gui_state
        .model_inspector_scope
        .expected_legacy_translate_mm;
    let expected_preserved_scale = world
        .gui_state
        .model_inspector_scope
        .expected_preserved_scale;
    let setup_2_pose_before = world.gui_state.model_inspector_scope.setup_2_pose_before;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;

    let mut history = UndoHistory::default();
    let (_, res) = step_setup_inspector_frame(
        &ctx,
        app.project_mut(),
        &mut history,
        &doc,
        &mut frame_time,
        click_primary(migrate_pos),
    );

    let proj = app.project();
    let legacy_model_transform_after = proj
        .models
        .first()
        .ok_or_else(|| StepError::MissingState("project model 0".to_string()))?
        .transform;
    let setup_1_pose_after = proj
        .setups
        .first()
        .ok_or_else(|| StepError::MissingState("project setup 0".to_string()))?
        .model_transform;
    let setup_2_pose_after = proj
        .setups
        .get(1)
        .ok_or_else(|| StepError::MissingState("project setup 1".to_string()))?
        .model_transform;

    world.gui_state.model_inspector_scope.frame_time = frame_time;
    world.gui_state.model_inspector_scope.migration = Some(LegacyPoseMigrationCapture {
        expected_legacy_rotate_deg,
        expected_legacy_translate_mm,
        expected_preserved_scale,
        setup_2_pose_before,
        model_transform_changed: res.model_transform_changed,
        fit_camera_requested: res.fit_camera_requested,
        legacy_model_transform_after,
        setup_1_pose_after,
        setup_2_pose_after,
    });
    Ok(())
}

fn check_no_tofu_or_banned_glyphs(surface: &str, joined: &str) -> Result<(), StepError> {
    if joined.contains('\u{FFFD}') {
        return Err(StepError::Assertion(format!(
            "{surface} rendered tofu replacement glyph U+FFFD"
        )));
    }
    for ch in BANNED_GLYPHS {
        if joined.contains(ch) {
            return Err(StepError::Assertion(format!(
                "{surface} rendered banned Unicode glyph '{ch}'"
            )));
        }
    }
    Ok(())
}

/// Pure Rule-4 verifier proving the Model Properties inspector exposes project-level model
/// details, role, import units, uniform scale controls, and the Setup Inspector navigation link.
pub fn verify_model_inspector_shows_global_controls(
    cap: &ModelPropertiesInspectCapture,
) -> Result<(), StepError> {
    let joined = cap.texts.join("\n");
    check_no_tofu_or_banned_glyphs("Model Properties inspector", &joined)?;

    for required in [
        "Fit View",
        "Inspect Entities",
        "Size (X × Y × Z)",
        "Z Range",
        "Model Role & Import Units",
        "Model Role",
        "Import Units",
        "Scale & Target Dimensions",
        "Lock Uniform Scale",
        "Uniform Scale",
        "Target Size X",
        "Edit orientation & placement in Setup Inspector",
    ] {
        if !cap.texts.iter().any(|t| t == required) {
            return Err(StepError::Assertion(format!(
                "Model Properties inspector missing required project-level control '{required}'"
            )));
        }
    }

    Ok(())
}

/// Pure Rule-4 verifier proving the Model Properties inspector omits setup-scoped orientation,
/// placement, and legacy pose migration controls.
pub fn verify_model_inspector_omits_setup_pose_controls(
    cap: &ModelPropertiesInspectCapture,
) -> Result<(), StepError> {
    let joined = cap.texts.join("\n");
    check_no_tofu_or_banned_glyphs("Model Properties inspector", &joined)?;

    for forbidden in [
        "Quick Orientation & Placement",
        "Lay Flat on Face",
        "Align Edge",
        "Center XY",
        "Drop Bottom to Z=0",
        "Align Top to Z=0",
        "Y-Up -> Z-Up",
        "Reset Orientation & Placement",
        "Migrate Pose to Active Setup",
        "Clear Legacy Pose",
    ] {
        if joined.contains(forbidden) {
            return Err(StepError::Assertion(format!(
                "Model Properties inspector unexpectedly leaked setup-scoped control '{forbidden}'"
            )));
        }
    }

    Ok(())
}

/// Pure Rule-4 verifier proving the Setup Properties `[WCS & Post]` inspector hosts setup-scoped
/// orientation and placement controls (plus conditional legacy pose migration controls).
pub fn verify_setup_inspector_displays_pose_controls(
    cap: &SetupPoseInspectCapture,
) -> Result<(), StepError> {
    let joined = cap.texts.join("\n");
    check_no_tofu_or_banned_glyphs("Setup Properties inspector", &joined)?;

    for required in [
        "Model Orientation & Placement (This Setup)",
        "Y-Up -> Z-Up (+90 X)",
        "Center XY",
        "Drop Bottom to Z=0",
        "Align Top to Z=0",
        "Lay Flat on Face...",
        "Align Edge -> +X...",
        "Align Edge -> +Y...",
        "Reset Orientation & Placement",
    ] {
        if !cap.texts.iter().any(|t| t == required) {
            return Err(StepError::Assertion(format!(
                "Setup Properties inspector missing expected setup-scoped pose control '{required}'"
            )));
        }
    }

    if cap.expect_legacy_banner {
        for legacy_lbl in ["Migrate Pose to Active Setup", "Clear Legacy Pose"] {
            if !cap.texts.iter().any(|t| t == legacy_lbl) {
                return Err(StepError::Assertion(format!(
                    "Setup Properties inspector missing conditional legacy migration control '{legacy_lbl}'"
                )));
            }
        }
    }

    Ok(())
}

/// Pure Rule-4 verifier proving legacy pose migration copies the saved rigid pose into Setup 1,
/// clears project-level rigid pose while preserving project scale, and leaves Setup 2 untouched.
pub fn verify_legacy_pose_migration_outcome(
    cap: &LegacyPoseMigrationCapture,
) -> Result<(), StepError> {
    if !cap.model_transform_changed || !cap.fit_camera_requested {
        return Err(StepError::Assertion(format!(
            "legacy pose migration must flag model_transform_changed and fit_camera_requested, got changed={} fit={}",
            cap.model_transform_changed, cap.fit_camera_requested
        )));
    }

    // Legacy project-level rigid pose must be cleared while preserving project-level scale verbatim
    for (axis, (r, t)) in cap
        .legacy_model_transform_after
        .rotate_deg
        .iter()
        .zip(cap.legacy_model_transform_after.translate_mm.iter())
        .enumerate()
    {
        if r.abs() > 1e-9 || t.abs() > 1e-9 {
            return Err(StepError::Assertion(format!(
                "legacy project model rigid pose axis {axis} was not cleared after migration: rot={r}, trans={t}"
            )));
        }
    }
    for (axis, (actual_s, expected_s)) in cap
        .legacy_model_transform_after
        .scale
        .iter()
        .zip(cap.expected_preserved_scale.iter())
        .enumerate()
    {
        if (actual_s - expected_s).abs() > 1e-9 {
            return Err(StepError::Assertion(format!(
                "project model scale axis {axis} drifted during legacy pose migration: actual={actual_s}, expected={expected_s}"
            )));
        }
    }

    // Setup 1 must receive the exact migrated rotation matrix and translation
    let expected_rot = euler_xyz_deg_to_rotation_matrix(cap.expected_legacy_rotate_deg);
    let actual_rot = cap.setup_1_pose_after.rotation_matrix();
    let max_rot_err = (actual_rot.x_axis - expected_rot.x_axis)
        .abs()
        .max((actual_rot.y_axis - expected_rot.y_axis).abs())
        .max((actual_rot.z_axis - expected_rot.z_axis).abs())
        .max_element();
    if max_rot_err > 1e-6 {
        return Err(StepError::Assertion(format!(
            "Setup 1 migrated rotation matrix mismatch (max err {max_rot_err:.3e}): actual={:?}, expected={:?}",
            cap.setup_1_pose_after.rotate_deg, cap.expected_legacy_rotate_deg
        )));
    }
    for (axis, (actual_t, expected_t)) in cap
        .setup_1_pose_after
        .translate_mm
        .iter()
        .zip(cap.expected_legacy_translate_mm.iter())
        .enumerate()
    {
        if (actual_t - expected_t).abs() > 1e-6 {
            return Err(StepError::Assertion(format!(
                "Setup 1 migrated translation axis {axis} mismatch: actual={actual_t}, expected={expected_t}"
            )));
        }
    }

    // Setup 2 must remain completely untouched
    if cap.setup_2_pose_after != cap.setup_2_pose_before {
        return Err(StepError::Assertion(format!(
            "Setup 2 pose was unexpectedly altered during Setup 1 legacy migration: before={:?}, after={:?}",
            cap.setup_2_pose_before, cap.setup_2_pose_after
        )));
    }

    Ok(())
}

fn then_model_inspector_shows_project_level_controls(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .model_inspector_scope
        .model_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("model_props capture".to_string()))?;
    verify_model_inspector_shows_global_controls(cap)
}

fn then_model_inspector_omits_setup_pose_controls(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .model_inspector_scope
        .model_props
        .as_ref()
        .ok_or_else(|| StepError::MissingState("model_props capture".to_string()))?;
    verify_model_inspector_omits_setup_pose_controls(cap)
}

fn then_setup_inspector_displays_setup_pose_controls(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .model_inspector_scope
        .setup_pose
        .as_ref()
        .ok_or_else(|| StepError::MissingState("setup_pose capture".to_string()))?;
    verify_setup_inspector_displays_pose_controls(cap)
}

fn then_legacy_pose_migration_copies_to_setup_1_without_altering_setup_2(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .model_inspector_scope
        .migration
        .as_ref()
        .ok_or_else(|| StepError::MissingState("legacy pose migration capture".to_string()))?;
    verify_legacy_pose_migration_outcome(cap)
}
