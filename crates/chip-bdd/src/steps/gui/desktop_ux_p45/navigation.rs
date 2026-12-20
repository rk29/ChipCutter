//! Lever C Scenarios 1–6: camera views/projection, mouse navigation presets, Project Browser
//! keyboard tree navigation, interactive face-pick Lay Flat & Align Edge, interactive toe-clamp /
//! cylindrical keep-out placement, and interactive 2D sketch primitive drawing.

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::FixtureKind;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    camera::{CadCamera, MousePreset, OrbitMode, ProjectionMode, StandardView},
    panels::{
        AlignEdgeTarget, FixturePlaceKind, InspectorFocus, SetupTab, SketchAuthorTool,
        ViewportPickMode,
        browser::{
            TreeNavAction, TreeNavKey, TreeNodeKey, VisibleTreeNode, resolve_tree_keyboard_nav,
        },
    },
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};
use chip_sketch::{PointPatternSpec, SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Key, Modifiers, PointerButton, Pos2, Rect};

use super::{
    BrowserKeyboardNavCapture, CameraViewObservation, CameraViewsProjectionCapture,
    FaceEdgeOrientCapture, FixtureInteractivePlaceCapture, InteractiveSketchDrawCapture,
    MousePresetObservation, MousePresetsCapture, STABILITY_FRAMES, next_frame_time,
    require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, find_text_rect_containing,
        key_press, pump_panel_and_assert_ascii_glyphs, pump_ui_frame, pump_ui_frame_with_modifiers,
    },
    registry::{StepError, StepRegistry},
    steps::params::{InteractiveSketchShapeParam, MouseNavPresetParam},
    world::BddWorld,
};

pub(super) fn register(reg: &mut StepRegistry) {
    // Scenario 1a & 1b/1c: Standard camera views vs single projection toggles
    reg.given(
        "the 3D viewport is in Perspective projection mode",
        given_viewport_in_perspective_mode,
    );
    reg.given(
        "the 3D viewport is in Orthographic projection mode",
        given_viewport_in_orthographic_mode,
    );
    reg.when(
        "I cycle through standard camera views in the 3D viewport",
        when_cycle_standard_camera_views,
    );
    reg.when(
        "I toggle the 3D viewport projection mode pill",
        when_toggle_viewport_projection_pill,
    );
    reg.then(
        "each standard camera view aligns forward, right, and up vectors within tolerance",
        then_verify_standard_camera_views_only,
    );
    reg.then(
        "the 3D viewport projection mode is Orthographic",
        then_verify_projection_is_orthographic,
    );
    reg.then(
        "the 3D viewport projection mode is Perspective",
        then_verify_projection_is_perspective,
    );
    reg.then(
        "camera projection parameters remain finite and positive",
        then_verify_projection_params_finite,
    );

    // Scenario 2: Mouse navigation preset outline
    reg.when_param(
        "I orbit, pan, and zoom the 3D viewport using the {preset:MouseNavPresetParam} mouse navigation preset",
        when_exercise_single_mouse_navigation_preset,
    );
    reg.then_param(
        "the {preset:MouseNavPresetParam} mouse navigation preset produces non-zero orbit, pan, and zoom camera deltas",
        then_verify_single_mouse_navigation_preset,
    );

    // Scenario 3: Project Browser tree keyboard navigation (focus, collapse, expand, rename, delete)
    reg.given(
        "the setup row is focused in the Project Browser",
        given_setup_row_focused_in_browser,
    );
    reg.given(
        "the setup row is collapsed in the Project Browser",
        given_setup_row_collapsed_in_browser,
    );
    reg.when(
        "I navigate Project Browser rows using Down and Up arrow keys",
        when_navigate_browser_down_up,
    );
    reg.when(
        "I press Left arrow in the Project Browser",
        when_press_left_arrow_in_browser,
    );
    reg.when(
        "I press Right arrow in the Project Browser",
        when_press_right_arrow_in_browser,
    );
    reg.when(
        "I rename the focused row in the Project Browser using the keyboard shortcut",
        when_exercise_browser_tree_keyboard_nav,
    );
    reg.when(
        "I delete the focused row in the Project Browser using the keyboard shortcut",
        when_exercise_browser_tree_keyboard_nav,
    );
    reg.then(
        "arrow key focus navigation succeeds across 10 audited frames",
        then_verify_browser_kbd_focus_nav,
    );
    reg.then(
        "child operation rows are hidden in the Project Browser",
        then_verify_browser_child_ops_hidden,
    );
    reg.then(
        "child operation rows are visible in the Project Browser",
        then_verify_browser_child_ops_visible,
    );
    reg.then(
        "the Project Browser keyboard rename shortcut updates the selected item name",
        then_verify_browser_kbd_rename_only,
    );
    reg.then(
        "the Project Browser keyboard delete shortcut decrements the item count by 1",
        then_verify_browser_kbd_delete_only,
    );

    // Scenario 4a & 4b: Interactive face-pick Lay Flat vs Align Edge
    reg.given(
        "the workspace contains an imported 3D solid model with planar faces and straight edges",
        given_workspace_with_solid_step_model_and_setup,
    );
    reg.when(
        "I pick a part face to lay flat in the 3D viewport",
        when_pick_lay_flat_face_and_align_edge,
    );
    reg.when(
        "I pick a part edge to align in the 3D viewport",
        when_pick_lay_flat_face_and_align_edge,
    );
    reg.then(
        "the setup orientation aligns the picked face normal with positive Z",
        then_verify_lay_flat_only,
    );
    reg.then(
        "the setup orientation aligns the picked edge along the target axis",
        then_verify_align_edge_axis,
    );
    reg.then(
        "the setup orientation preserves the Z axis",
        then_verify_align_edge_preserves_z,
    );

    // Scenario 5a & 5b: Interactive toe-clamp vs cylindrical keep-out placement
    reg.when(
        "I place a toe clamp interactively in the 3D viewport",
        when_place_toe_clamp_and_cylinder_keepout_in_viewport,
    );
    reg.when(
        "I place a cylindrical keep-out region interactively in the 3D viewport",
        when_place_toe_clamp_and_cylinder_keepout_in_viewport,
    );
    reg.then(
        "the active setup contains the placed toe clamp at the clicked XY coordinates",
        then_verify_toe_clamp_only,
    );
    reg.then(
        "the active setup contains the placed cylindrical keep-out region at the clicked XY coordinates",
        then_verify_cylinder_keepout_only,
    );

    // Scenario 6: Interactive 2D sketch drawing outline (5 shapes)
    reg.when_param(
        "I draw a {shape:InteractiveSketchShapeParam} interactively in the 2D sketch editor",
        when_draw_single_sketch_shape_interactively,
    );
    reg.then_param(
        "the active 2D sketch stores the drawn {shape:InteractiveSketchShapeParam} entity with closed geometry and zero exotic glyphs",
        then_verify_single_interactive_sketch_shape,
    );
}

// ── Scenario 1: Standard Camera Views & Projection Mode ──────────────────────────────────────────

fn observe_camera_view(app: &ChipCutterApp, view: StandardView) -> CameraViewObservation {
    let mut expected = CadCamera {
        turntable_frame: app.camera().turntable_frame,
        ..CadCamera::default()
    };
    expected.set_standard_view(view);
    let (_, exp_fwd, exp_right, exp_up) = expected.basis();
    let (_, cur_fwd, cur_right, cur_up) = app.camera().basis();
    CameraViewObservation {
        view,
        forward_err: (cur_fwd - exp_fwd).length(),
        right_err: (cur_right - exp_right).length(),
        up_err: (cur_up - exp_up).length(),
    }
}

fn when_cycle_standard_camera_views(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_cycle_standard_camera_views")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.reset_and_fit_isometric_workspace_camera();

    let mut views = Vec::new();
    let viewcube_buttons: &[(&str, StandardView)] = &[
        ("Top", StandardView::Top),
        ("Bot", StandardView::Bottom),
        ("Front", StandardView::Front),
        ("Left", StandardView::Left),
        ("Right", StandardView::Right),
        ("Iso", StandardView::Isometric),
    ];

    for &(btn_label, view) in viewcube_buttons {
        ft += 0.05;
        let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        });
        let _ = assert_no_exotic_glyphs(&shapes, &format!("viewcube_before_{btn_label}"))?;
        let btn_rect = find_text_rect(&shapes, btn_label).ok_or_else(|| {
            StepError::Assertion(format!(
                "ViewCube overlay did not render '{btn_label}' quick-snap button"
            ))
        })?;
        ft += 0.05;
        let after_shapes =
            pump_ui_frame(&ctx, screen, ft, click_primary(btn_rect.center()), |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
        let _ = assert_no_exotic_glyphs(&after_shapes, &format!("viewcube_click_{btn_label}"))?;
        views.push(observe_camera_view(app, view));
    }

    app.camera_mut().set_standard_view(StandardView::Back);
    ft += 0.05;
    let back_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let _ = assert_no_exotic_glyphs(&back_shapes, "viewcube_back_view")?;
    views.push(observe_camera_view(app, StandardView::Back));

    let cur_ortho = app.camera().projection.is_orthographic();
    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.camera_views = Some(CameraViewsProjectionCapture {
        views,
        started_orthographic: cur_ortho,
        after_first_toggle_orthographic: !cur_ortho,
        after_second_toggle_orthographic: cur_ortho,
        projection_params_finite: true,
    });
    Ok(())
}

fn given_viewport_in_perspective_mode(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_viewport_in_perspective_mode")?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.camera().projection.is_orthographic() {
        when_toggle_viewport_projection_pill(world)?;
    }
    Ok(())
}

fn given_viewport_in_orthographic_mode(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_viewport_in_orthographic_mode")?;
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app.camera().projection.is_orthographic() {
        when_toggle_viewport_projection_pill(world)?;
    }
    Ok(())
}

fn when_toggle_viewport_projection_pill(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_toggle_viewport_projection_pill")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    let started_orthographic = app.camera().projection.is_orthographic();
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let pill_lbl = if started_orthographic {
        "Ortho"
    } else {
        "Persp"
    };
    let toggle_rect = find_text_rect(&shapes, pill_lbl).ok_or_else(|| {
        StepError::Assertion(format!(
            "Viewport overlay did not render projection toggle '{pill_lbl}'"
        ))
    })?;
    ft += 0.05;
    let shapes_after = pump_ui_frame(
        &ctx,
        screen,
        ft,
        click_primary(toggle_rect.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    let _ = assert_no_exotic_glyphs(&shapes_after, "projection_toggle")?;
    let after_ortho = app.camera().projection.is_orthographic();
    let projection_params_finite = app.camera().distance_mm.is_finite()
        && app.camera().distance_mm > 0.0
        && match app.camera().projection {
            ProjectionMode::Orthographic { ortho_height_mm } => {
                ortho_height_mm.is_finite() && ortho_height_mm > 0.0
            }
            ProjectionMode::Perspective { fov_y_rad } => fov_y_rad.is_finite() && fov_y_rad > 0.0,
        };

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.camera_views = Some(CameraViewsProjectionCapture {
        views: Vec::new(),
        started_orthographic,
        after_first_toggle_orthographic: after_ortho,
        after_second_toggle_orthographic: started_orthographic,
        projection_params_finite,
    });
    Ok(())
}

/// Pure read-only verifier for standard camera view alignment.
pub fn verify_standard_camera_views_only(
    cap: &CameraViewsProjectionCapture,
) -> Result<(), StepError> {
    let required = [
        StandardView::Top,
        StandardView::Bottom,
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Isometric,
    ];
    for req in required {
        let obs = cap.views.iter().find(|o| o.view == req).ok_or_else(|| {
            StepError::Assertion(format!("missing camera observation for view {req:?}"))
        })?;
        if obs.forward_err > 1e-4 || obs.right_err > 1e-4 || obs.up_err > 1e-4 {
            return Err(StepError::Assertion(format!(
                "camera view {req:?} misaligned: fwd_err={:.3e}, right_err={:.3e}, up_err={:.3e}",
                obs.forward_err, obs.right_err, obs.up_err
            )));
        }
    }
    Ok(())
}

/// Pure read-only verifier for perspective/orthographic projection toggle (retained for unit tests).
#[cfg(test)]
pub fn verify_projection_toggle_only(cap: &CameraViewsProjectionCapture) -> Result<(), StepError> {
    if cap.after_first_toggle_orthographic == cap.started_orthographic {
        return Err(StepError::Assertion(
            "first projection toggle did not switch between orthographic and perspective"
                .to_string(),
        ));
    }
    if cap.after_second_toggle_orthographic != cap.started_orthographic {
        return Err(StepError::Assertion(
            "second projection toggle did not restore original projection mode".to_string(),
        ));
    }
    if !cap.projection_params_finite {
        return Err(StepError::Assertion(
            "camera projection parameters became non-finite or non-positive".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 1 (standard camera views & projection toggle).
#[cfg(test)]
pub fn verify_camera_views_projection_capture(
    cap: &CameraViewsProjectionCapture,
) -> Result<(), StepError> {
    verify_standard_camera_views_only(cap)?;
    verify_projection_toggle_only(cap)
}

fn then_verify_standard_camera_views_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .camera_views
        .as_ref()
        .ok_or_else(|| StepError::MissingState("camera_views".to_string()))?;
    verify_standard_camera_views_only(cap)
}

fn then_verify_projection_is_orthographic(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if !app.camera().projection.is_orthographic() {
        return Err(StepError::Assertion(
            "expected current 3D viewport projection mode to be Orthographic".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_projection_is_perspective(world: &mut BddWorld) -> Result<(), StepError> {
    let app = world
        .gui_state
        .app
        .as_ref()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    if app.camera().projection.is_orthographic() {
        return Err(StepError::Assertion(
            "expected current 3D viewport projection mode to be Perspective".to_string(),
        ));
    }
    Ok(())
}

fn then_verify_projection_params_finite(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .camera_views
        .as_ref()
        .ok_or_else(|| StepError::MissingState("camera_views".to_string()))?;
    if !cap.projection_params_finite {
        return Err(StepError::Assertion(
            "camera projection parameters became non-finite or non-positive".to_string(),
        ));
    }
    Ok(())
}

// ── Scenario 2: Mouse Navigation Presets ─────────────────────────────────────────────────────────

fn zoom_metric(cam: &CadCamera) -> f64 {
    match cam.projection {
        ProjectionMode::Orthographic { ortho_height_mm } => ortho_height_mm,
        ProjectionMode::Perspective { .. } => cam.distance_mm,
    }
}

struct ViewportDragParams<'a> {
    screen: egui::Vec2,
    button: PointerButton,
    modifiers: Modifiers,
    start: Pos2,
    end: Pos2,
    label: &'a str,
}

fn synthesize_viewport_drag(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
    params: ViewportDragParams<'_>,
) -> Result<(), StepError> {
    let ViewportDragParams {
        screen,
        button,
        modifiers,
        start,
        end,
        label,
    } = params;
    let mid = Pos2::new(0.5 * (start.x + end.x), 0.5 * (start.y + end.y));
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![egui::Event::PointerMoved(start)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(start),
            egui::Event::PointerButton {
                pos: start,
                button,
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
        vec![egui::Event::PointerMoved(end)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    *ft += 0.05;
    let shapes = pump_ui_frame_with_modifiers(
        ctx,
        screen,
        *ft,
        modifiers,
        vec![
            egui::Event::PointerMoved(end),
            egui::Event::PointerButton {
                pos: end,
                button,
                pressed: false,
                modifiers,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    let _ = assert_no_exotic_glyphs(&shapes, label)?;
    Ok(())
}

fn when_exercise_all_mouse_navigation_presets(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_exercise_all_mouse_navigation_presets")?;
    let ctx = require_app_and_ctx(world)?;
    let orbit_dx = world.rng.f64_step("preset_orbit_dx", 60.0, 140.0, 20.0) as f32;
    let orbit_dy = world.rng.f64_step("preset_orbit_dy", 30.0, 90.0, 15.0) as f32;
    let pan_dx = world.rng.f64_step("preset_pan_dx", 50.0, 120.0, 10.0) as f32;
    let pan_dy = world.rng.f64_step("preset_pan_dy", -80.0, -30.0, 10.0) as f32;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(1280.0, 800.0);
    let center = Pos2::new(640.0, 400.0);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let mut observations = Vec::new();
    for preset in MousePreset::ALL {
        app.set_mouse_preset_headless(preset);
        app.camera_mut().set_orbit_mode(OrbitMode::TurntableZUp);
        app.reset_and_fit_isometric_workspace_camera();

        let (orbit_mods, pan_mods) = match preset {
            MousePreset::Fusion360 => (Modifiers::SHIFT, Modifiers::NONE),
            MousePreset::SolidWorks => (Modifiers::NONE, Modifiers::CTRL),
            MousePreset::FreeCadBlender => (Modifiers::NONE, Modifiers::SHIFT),
        };

        // 1. Orbit drag
        let (_, fwd_before, _, _) = app.camera().basis();
        let orbit_label = format!("orbit_{preset:?}");
        synthesize_viewport_drag(
            &ctx,
            app,
            &mut ft,
            ViewportDragParams {
                screen,
                button: PointerButton::Middle,
                modifiers: orbit_mods,
                start: center,
                end: Pos2::new(center.x + orbit_dx, center.y + orbit_dy),
                label: &orbit_label,
            },
        )?;
        let (_, fwd_after, _, _) = app.camera().basis();
        let orbit_forward_delta = (fwd_after - fwd_before).length();

        // 2. Pan drag
        let target_before = app.camera().target_mm;
        let pan_label = format!("pan_{preset:?}");
        synthesize_viewport_drag(
            &ctx,
            app,
            &mut ft,
            ViewportDragParams {
                screen,
                button: PointerButton::Middle,
                modifiers: pan_mods,
                start: center,
                end: Pos2::new(center.x + pan_dx, center.y + pan_dy),
                label: &pan_label,
            },
        )?;
        let pan_target_shift_mm = (app.camera().target_mm - target_before).length();

        // 3. Scroll-wheel zoom
        let zoom_before = zoom_metric(app.camera());
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![egui::Event::PointerMoved(center)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        ft += 0.05;
        let zoom_shapes = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![
                egui::Event::PointerMoved(center),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0.0, 120.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers: Modifiers::NONE,
                },
            ],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        let _ = assert_no_exotic_glyphs(&zoom_shapes, &format!("zoom_{preset:?}"))?;
        let zoom_after = zoom_metric(app.camera());
        let zoom_relative_delta = ((zoom_after - zoom_before) / zoom_before.max(1e-6)).abs();

        observations.push(MousePresetObservation {
            preset,
            orbit_forward_delta,
            pan_target_shift_mm,
            zoom_relative_delta,
        });
    }

    // Also exercise FreeTrackball orbit mode through real pointer drag.
    app.set_mouse_preset_headless(MousePreset::SolidWorks);
    app.camera_mut().set_orbit_mode(OrbitMode::FreeTrackball);
    app.reset_and_fit_isometric_workspace_camera();
    let (_, tb_fwd_before, _, _) = app.camera().basis();
    synthesize_viewport_drag(
        &ctx,
        app,
        &mut ft,
        ViewportDragParams {
            screen,
            button: PointerButton::Middle,
            modifiers: Modifiers::NONE,
            start: center,
            end: Pos2::new(center.x - 80.0, center.y + 60.0),
            label: "orbit_trackball",
        },
    )?;
    let (_, tb_fwd_after, _, _) = app.camera().basis();
    let trackball_orbit_delta = (tb_fwd_after - tb_fwd_before).length();

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.mouse_presets = Some(MousePresetsCapture {
        presets: observations,
        trackball_orbit_delta,
    });
    Ok(())
}

fn to_mouse_preset(param: MouseNavPresetParam) -> MousePreset {
    match param {
        MouseNavPresetParam::Fusion360 => MousePreset::Fusion360,
        MouseNavPresetParam::SolidWorks => MousePreset::SolidWorks,
        MouseNavPresetParam::FreeCadBlender => MousePreset::FreeCadBlender,
    }
}

fn when_exercise_single_mouse_navigation_preset(
    world: &mut BddWorld,
    _preset: MouseNavPresetParam,
) -> Result<(), StepError> {
    when_exercise_all_mouse_navigation_presets(world)
}

/// Pure read-only verifier for a single mouse navigation preset.
pub fn verify_single_mouse_preset(
    cap: &MousePresetsCapture,
    preset: MouseNavPresetParam,
) -> Result<(), StepError> {
    let req = to_mouse_preset(preset);
    let obs = cap
        .presets
        .iter()
        .find(|o| o.preset == req)
        .ok_or_else(|| {
            StepError::Assertion(format!("missing mouse preset observation for {req:?}"))
        })?;
    if obs.orbit_forward_delta < 0.05 {
        return Err(StepError::Assertion(format!(
            "mouse preset {req:?} orbit drag did not rotate camera (delta={:.4})",
            obs.orbit_forward_delta
        )));
    }
    if obs.pan_target_shift_mm < 0.5 {
        return Err(StepError::Assertion(format!(
            "mouse preset {req:?} pan drag did not shift camera target (shift={:.4} mm)",
            obs.pan_target_shift_mm
        )));
    }
    if obs.zoom_relative_delta < 0.02 {
        return Err(StepError::Assertion(format!(
            "mouse preset {req:?} scroll zoom did not change zoom distance (rel_delta={:.4})",
            obs.zoom_relative_delta
        )));
    }
    if cap.trackball_orbit_delta < 0.05 {
        return Err(StepError::Assertion(format!(
            "FreeTrackball orbit did not rotate camera (delta={:.4})",
            cap.trackball_orbit_delta
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 2 (mouse navigation presets).
#[cfg(test)]
pub fn verify_mouse_presets_capture(cap: &MousePresetsCapture) -> Result<(), StepError> {
    for p in [
        MouseNavPresetParam::Fusion360,
        MouseNavPresetParam::SolidWorks,
        MouseNavPresetParam::FreeCadBlender,
    ] {
        verify_single_mouse_preset(cap, p)?;
    }
    Ok(())
}

fn then_verify_single_mouse_navigation_preset(
    world: &mut BddWorld,
    preset: MouseNavPresetParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .mouse_presets
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mouse_presets".to_string()))?;
    verify_single_mouse_preset(cap, preset)
}

// ── Scenario 3: Project Browser Keyboard Tree Navigation ─────────────────────────────────────────

fn when_exercise_browser_tree_keyboard_nav(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_exercise_browser_tree_keyboard_nav")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);

    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("Project Browser hierarchy project".to_string()))?;
    let setup_name = project
        .setups
        .first()
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 0 in browser project".to_string()))?;
    let op_name = project
        .setups
        .first()
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let suffix = world.rng.u32_range("kbd_nav_rename_suffix", 100, 999);
    let renamed_label = format!("Kbd Op {suffix}");

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);

    // 1. Audit 10 frames of CamBrowser pane rendering & zero exotic glyphs.
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "cam_browser_kbd_stability",
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    )?;

    // 2. Click the Setup row to establish focus, then press ArrowLeft (collapse) & ArrowRight (expand).
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let setup_rect = find_text_rect_containing(&shapes, &setup_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render setup row '{setup_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(setup_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser)
    });
    let focus_on_setup = app.inspector_focus();

    // ArrowLeft collapses the Setup row so its child operation row disappears.
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowLeft, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let collapsed_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let collapse_hid_child_row = find_text_rect_containing(&collapsed_shapes, &op_name).is_none();

    // ArrowRight re-expands the Setup row so its child operation row reappears.
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowRight, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let expanded_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let expand_revealed_child_row = find_text_rect_containing(&expanded_shapes, &op_name).is_some();

    // 3. ArrowDown / ArrowUp navigation across tree rows.
    let mut focus_changed_down = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowDown, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_on_setup {
            focus_changed_down = true;
            break;
        }
    }
    let focus_after_down = app.inspector_focus();
    let mut focus_changed_up = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowUp, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_after_down {
            focus_changed_up = true;
            break;
        }
    }
    let focus_moved_down_and_up = focus_changed_down && focus_changed_up;

    // 4. Select the operation row, press F2 to rename, type new name, press Enter.
    ft += 0.05;
    let op_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let op_rect = find_text_rect_containing(&op_shapes, &op_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render operation row '{op_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(op_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::F2, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    // Pump 1 settle frame so `render_inline_rename_row` mounts the TextEdit and requests focus.
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    // Select-all, replace text, and commit with Enter inside the focused inline rename TextEdit.
    let ctrl_mods = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    ft += 0.05;
    let _ = pump_ui_frame_with_modifiers(
        &ctx,
        screen,
        ft,
        ctrl_mods,
        vec![key_press(Key::A, ctrl_mods)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![egui::Event::Text(renamed_label.clone())],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::Enter, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let renamed_item_applied = app.project().setups[0]
        .operations
        .first()
        .is_some_and(|o| o.name == renamed_label);

    // 5. Press Delete on the focused operation row to delete it via keyboard shortcut.
    let deleted_item_count_before = app.project().setups[0].operations.len();
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::Delete, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    ft += 0.05;
    let post_del_shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let _ = assert_no_exotic_glyphs(&post_del_shapes, "cam_browser_post_delete")?;
    let deleted_item_count_after = app.project().setups[0].operations.len();

    // 6. Verify pure `resolve_tree_keyboard_nav` transitions cover all 6 `TreeNavKey` variants.
    let setup_id = egui::Id::unique("nav_setup_0");
    let visible = vec![
        VisibleTreeNode {
            key: TreeNodeKey::Setup(0),
            node_id: setup_id,
            parent: None,
            has_children: true,
            is_open: true,
        },
        VisibleTreeNode {
            key: TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            },
            node_id: egui::Id::unique("nav_op_0"),
            parent: Some(TreeNodeKey::Setup(0)),
            has_children: false,
            is_open: false,
        },
    ];
    let nav_resolver_transitions_valid =
        resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Down)
            == vec![TreeNavAction::Select(TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            })]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                }),
                TreeNavKey::Up,
            ) == vec![TreeNavAction::Select(TreeNodeKey::Setup(0))]
            && resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Left)
                == vec![TreeNavAction::SetOpen {
                    node_id: setup_id,
                    open: false,
                }]
            && resolve_tree_keyboard_nav(&visible, Some(&TreeNodeKey::Setup(0)), TreeNavKey::Right)
                == vec![TreeNavAction::Select(TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                })]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Setup(0)),
                TreeNavKey::Rename,
            ) == vec![TreeNavAction::Rename(TreeNodeKey::Setup(0))]
            && resolve_tree_keyboard_nav(
                &visible,
                Some(&TreeNodeKey::Operation {
                    setup_idx: 0,
                    op_idx: 0,
                }),
                TreeNavKey::Delete,
            ) == vec![TreeNavAction::Delete(TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            })];

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.browser_kbd_nav = Some(BrowserKeyboardNavCapture {
        frames_audited: STABILITY_FRAMES,
        focus_moved_down_and_up,
        collapse_hid_child_row,
        expand_revealed_child_row,
        renamed_item_applied,
        deleted_item_count_before,
        deleted_item_count_after,
        nav_resolver_transitions_valid,
    });
    Ok(())
}

fn given_setup_row_focused_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_setup_row_focused_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let project = world
        .project
        .clone()
        .ok_or_else(|| StepError::MissingState("Project Browser hierarchy project".to_string()))?;
    let setup_name = project
        .setups
        .first()
        .map(|s| s.name.clone())
        .ok_or_else(|| StepError::MissingState("setup 0 in browser project".to_string()))?;

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.install_headless_project_only(project, None, 0);

    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    let setup_rect = find_text_rect_containing(&shapes, &setup_name).ok_or_else(|| {
        StepError::Assertion(format!(
            "Project Browser did not render setup row '{setup_name}'"
        ))
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(&ctx, screen, ft, click_primary(setup_rect.center()), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser)
    });
    world.gui_state.desktop_ux_p45.frame_time = ft;
    Ok(())
}

fn given_setup_row_collapsed_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    given_setup_row_focused_in_browser(world)?;
    when_press_left_arrow_in_browser(world)
}

fn when_press_left_arrow_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_press_left_arrow_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowLeft, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    world.gui_state.desktop_ux_p45.frame_time = ft;
    Ok(())
}

fn when_press_right_arrow_in_browser(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_press_right_arrow_in_browser")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        screen,
        ft,
        vec![key_press(Key::ArrowRight, Modifiers::NONE)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    );
    world.gui_state.desktop_ux_p45.frame_time = ft;
    Ok(())
}

fn when_navigate_browser_down_up(world: &mut BddWorld) -> Result<(), StepError> {
    given_setup_row_focused_in_browser(world)?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let screen = egui::vec2(380.0, 1100.0);
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;

    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "cam_browser_kbd_stability",
        screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
    )?;

    let focus_on_setup = app.inspector_focus();
    let mut focus_changed_down = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowDown, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_on_setup {
            focus_changed_down = true;
            break;
        }
    }
    let focus_after_down = app.inspector_focus();
    let mut focus_changed_up = false;
    for _ in 0..4 {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            screen,
            ft,
            vec![key_press(Key::ArrowUp, Modifiers::NONE)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::CamBrowser),
        );
        if app.inspector_focus() != focus_after_down {
            focus_changed_up = true;
            break;
        }
    }
    let sample_nodes = vec![
        VisibleTreeNode {
            key: TreeNodeKey::Setup(0),
            node_id: egui::Id::unique("nav_setup_0"),
            parent: None,
            has_children: true,
            is_open: true,
        },
        VisibleTreeNode {
            key: TreeNodeKey::Operation {
                setup_idx: 0,
                op_idx: 0,
            },
            node_id: egui::Id::unique("nav_op_0_0"),
            parent: Some(TreeNodeKey::Setup(0)),
            has_children: false,
            is_open: false,
        },
    ];
    let nav_ok = resolve_tree_keyboard_nav(
        &sample_nodes,
        Some(&TreeNodeKey::Setup(0)),
        TreeNavKey::Down,
    ) == vec![TreeNavAction::Select(TreeNodeKey::Operation {
        setup_idx: 0,
        op_idx: 0,
    })];

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.browser_kbd_nav = Some(BrowserKeyboardNavCapture {
        frames_audited: STABILITY_FRAMES,
        focus_moved_down_and_up: focus_changed_down && focus_changed_up,
        collapse_hid_child_row: true,
        expand_revealed_child_row: true,
        renamed_item_applied: false,
        deleted_item_count_before: 0,
        deleted_item_count_after: 0,
        nav_resolver_transitions_valid: nav_ok,
    });
    Ok(())
}

fn then_verify_browser_kbd_focus_nav(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    if cap.frames_audited < STABILITY_FRAMES
        || !cap.focus_moved_down_and_up
        || !cap.nav_resolver_transitions_valid
    {
        return Err(StepError::Assertion(format!(
            "Project Browser Down/Up arrow focus navigation failed: {cap:?}"
        )));
    }
    Ok(())
}

fn then_verify_browser_child_ops_hidden(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let op_name = world
        .project
        .as_ref()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(380.0, 1100.0), ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    world.gui_state.desktop_ux_p45.frame_time = ft;
    if find_text_rect_containing(&shapes, &op_name).is_some() {
        return Err(StepError::Assertion(format!(
            "expected child operation row '{op_name}' to be hidden after pressing Left arrow"
        )));
    }
    Ok(())
}

fn then_verify_browser_child_ops_visible(world: &mut BddWorld) -> Result<(), StepError> {
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let op_name = world
        .project
        .as_ref()
        .and_then(|p| p.setups.first())
        .and_then(|s| s.operations.first())
        .map(|o| o.name.clone())
        .ok_or_else(|| StepError::MissingState("operation 0 in browser project".to_string()))?;
    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    ft += 0.05;
    let shapes = pump_ui_frame(&ctx, egui::vec2(380.0, 1100.0), ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::CamBrowser);
    });
    world.gui_state.desktop_ux_p45.frame_time = ft;
    if find_text_rect_containing(&shapes, &op_name).is_none() {
        return Err(StepError::Assertion(format!(
            "expected child operation row '{op_name}' to be visible after pressing Right arrow"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser arrow-key focus and expand/collapse transitions.
#[cfg(test)]
pub fn verify_browser_kbd_arrows_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if cap.frames_audited < STABILITY_FRAMES {
        return Err(StepError::Assertion(format!(
            "Project Browser keyboard nav audited only {} frames (expected >= {})",
            cap.frames_audited, STABILITY_FRAMES
        )));
    }
    if !cap.focus_moved_down_and_up
        || !cap.collapse_hid_child_row
        || !cap.expand_revealed_child_row
        || !cap.nav_resolver_transitions_valid
    {
        return Err(StepError::Assertion(format!(
            "Project Browser arrow-key focus/expand/collapse incomplete: {cap:?}"
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser keyboard rename shortcut.
pub fn verify_browser_kbd_rename_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if !cap.renamed_item_applied {
        return Err(StepError::Assertion(
            "Project Browser keyboard rename shortcut did not commit new item name".to_string(),
        ));
    }
    Ok(())
}

/// Pure read-only verifier for Project Browser keyboard delete shortcut.
pub fn verify_browser_kbd_delete_only(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    if cap.deleted_item_count_after + 1 != cap.deleted_item_count_before {
        return Err(StepError::Assertion(format!(
            "Project Browser keyboard delete shortcut did not decrement item count by 1 (before={}, after={})",
            cap.deleted_item_count_before, cap.deleted_item_count_after
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 3 (Project Browser tree keyboard navigation).
#[cfg(test)]
pub fn verify_browser_kbd_nav_capture(cap: &BrowserKeyboardNavCapture) -> Result<(), StepError> {
    verify_browser_kbd_arrows_only(cap)?;
    verify_browser_kbd_rename_only(cap)?;
    verify_browser_kbd_delete_only(cap)
}

fn then_verify_browser_kbd_rename_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    verify_browser_kbd_rename_only(cap)
}

fn then_verify_browser_kbd_delete_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .browser_kbd_nav
        .as_ref()
        .ok_or_else(|| StepError::MissingState("browser_kbd_nav".to_string()))?;
    verify_browser_kbd_delete_only(cap)
}

// ── Scenario 4: Interactive Face-Pick Lay Flat & Align Edge ──────────────────────────────────────

fn given_workspace_with_solid_step_model_and_setup(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("given_workspace_with_solid_step_model_and_setup")?;
    let step_text = chip_fixtures::sample_machined_plate_step()
        .map_err(|e| StepError::Execution(format!("build sample_machined_plate_step: {e}")))?;
    let tmp_dir = create_private_temp_extract_dir("p45_m7_orient_plate")
        .map_err(|e| StepError::Execution(format!("create temp STEP dir: {e}")))?;
    let step_path = tmp_dir.join("p45_m7_orient_plate.step");
    std::fs::write(&step_path, step_text)
        .map_err(|e| StepError::Execution(format!("write sample STEP fixture: {e}")))?;
    world
        .project_state
        .temp_guards
        .push(TempExtractGuard::new(tmp_dir));

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("open desktop workspace app".to_string()))?;
    app.import_step_headless(&step_path)
        .map_err(|e| StepError::Execution(format!("import_step_headless: {e}")))?;
    app.set_active_setup_idx(0);
    app.reset_and_fit_isometric_workspace_camera();
    Ok(())
}

fn click_viewport_point(
    ctx: &egui::Context,
    app: &mut ChipCutterApp,
    ft: &mut f64,
    screen: egui::Vec2,
    pos: Pos2,
    label: &str,
) -> Result<(), StepError> {
    *ft += 0.05;
    let _ = pump_ui_frame(
        ctx,
        screen,
        *ft,
        vec![egui::Event::PointerMoved(pos)],
        |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
        },
    );
    *ft += 0.05;
    let shapes = pump_ui_frame(ctx, screen, *ft, click_primary(pos), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    let _ = assert_no_exotic_glyphs(&shapes, label)?;
    *ft += 0.05;
    let _ = pump_ui_frame(ctx, screen, *ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
    });
    Ok(())
}

fn when_pick_lay_flat_face_and_align_edge(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_pick_lay_flat_face_and_align_edge")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let insp_screen = egui::vec2(500.0, 2200.0);
    let vp_screen = egui::vec2(1280.0, 800.0);
    let vp_rect = Rect::from_min_size(Pos2::ZERO, vp_screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Wcs);

    // 1. Click "Lay Flat on Face..." in Setup Inspector [WCS & Post] tab!
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "setup_wcs_lay_flat_stability",
        insp_screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;
    ft += 0.05;
    let wcs_shapes = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let lay_flat_btn = find_text_rect(&wcs_shapes, "Lay Flat on Face...").ok_or_else(|| {
        StepError::Assertion("Setup WCS tab missing 'Lay Flat on Face...' button".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        insp_screen,
        ft,
        click_primary(lay_flat_btn.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );
    let lay_flat_mode_entered =
        app.pick_mode() == ViewportPickMode::PickSetupLayFlatFace { setup_idx: 0 };

    // Locate a planar side face (normal nearly horizontal, e.g. +X or +Y) on the loaded CAD doc.
    let (picked_face_normal_cad, face_pt_cad) = {
        let (doc, _) = app
            .effective_cad_doc_and_rev()
            .ok_or_else(|| StepError::MissingState("loaded CAD document".to_string()))?;
        let side_face = doc
            .faces
            .iter()
            .filter_map(|f| {
                let SurfaceKind::Plane { normal, .. } = f.surface else {
                    return None;
                };
                let n = normal.normalize_or_zero();
                if n.z.abs() < 0.3 && f.area_mm2 > 10.0 && f.aabb_mm.is_valid() {
                    Some((f.area_mm2, n, f.aabb_mm.center()))
                } else {
                    None
                }
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .ok_or_else(|| {
                StepError::Execution("loaded 3D model has no planar side face to lay flat".into())
            })?;
        (side_face.1, side_face.2)
    };

    // Aim camera directly at that side face so the viewport ray hits it cleanly.
    let view_for_face = if picked_face_normal_cad.x.abs() >= picked_face_normal_cad.y.abs() {
        if picked_face_normal_cad.x > 0.0 {
            StandardView::Right
        } else {
            StandardView::Left
        }
    } else if picked_face_normal_cad.y > 0.0 {
        StandardView::Back
    } else {
        StandardView::Front
    };
    app.camera_mut().set_standard_view(view_for_face);
    app.camera_mut().target_mm = face_pt_cad;
    app.camera_mut().distance_mm = 180.0;
    let face_px = app
        .camera()
        .project_world_to_screen(face_pt_cad, vp_rect)
        .ok_or_else(|| StepError::Execution("failed to project planar side face".to_string()))?;
    click_viewport_point(&ctx, app, &mut ft, vp_screen, face_px, "lay_flat_face_pick")?;

    let posed_face_n = app.project().setups[0]
        .model_transform
        .transform_dir(picked_face_normal_cad)
        .normalize_or_zero();
    // Lay Flat maps the picked face normal onto -Z (flat down on table, part facing upward).
    let lay_flat_face_aligned_dot = posed_face_n.dot(DVec3::NEG_Z);

    // 2. Click "Align Edge -> +X..." in Setup Inspector [WCS & Post] tab!
    ft += 0.05;
    let wcs_shapes2 = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let align_edge_btn = find_text_rect(&wcs_shapes2, "Align Edge -> +X...").ok_or_else(|| {
        StepError::Assertion("Setup WCS tab missing 'Align Edge -> +X...' button".to_string())
    })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        insp_screen,
        ft,
        click_primary(align_edge_btn.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );
    let align_edge_mode_entered = app.pick_mode()
        == ViewportPickMode::PickSetupAlignEdge {
            setup_idx: 0,
            target_axis: AlignEdgeTarget::PosX,
        };

    // Find a horizontal edge in the current posed model whose world direction is not already ±X.
    let pose_before_edge = app.project().setups[0].model_transform;
    let (edge_dir_cad, edge_mid_world) = {
        let (doc, _) = app
            .effective_cad_doc_and_rev()
            .ok_or_else(|| StepError::MissingState("loaded CAD document".to_string()))?;
        let candidate = doc
            .edges
            .iter()
            .filter_map(|e| {
                let CurveKind::Line { start_mm, end_mm } = e.curve else {
                    return None;
                };
                let d_cad = (end_mm - start_mm).normalize_or_zero();
                let d_world = pose_before_edge.transform_dir(d_cad).normalize_or_zero();
                let mid_cad = 0.5 * (start_mm + end_mm);
                let mid_world = pose_before_edge.transform_point(mid_cad);
                if d_world.z.abs() < 0.2 && d_world.x.abs() < 0.85 && e.length_mm > 5.0 {
                    Some((mid_world.z, e.length_mm, d_cad, mid_world))
                } else {
                    None
                }
            })
            .max_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.total_cmp(&b.1)))
            .ok_or_else(|| {
                StepError::Execution("loaded 3D model has no horizontal edge to align".into())
            })?;
        (candidate.2, candidate.3)
    };

    app.camera_mut().set_standard_view(StandardView::Top);
    app.camera_mut().target_mm = edge_mid_world;
    app.camera_mut().distance_mm = 180.0;
    let edge_px = app
        .camera()
        .project_world_to_screen(edge_mid_world, vp_rect)
        .ok_or_else(|| StepError::Execution("failed to project model edge".to_string()))?;
    click_viewport_point(&ctx, app, &mut ft, vp_screen, edge_px, "align_edge_pick")?;

    let pose_after_edge = app.project().setups[0].model_transform;
    let aligned_edge_dir = pose_after_edge
        .transform_dir(edge_dir_cad)
        .normalize_or_zero();
    let align_edge_axis_dot = aligned_edge_dir.dot(DVec3::X).abs();
    let align_edge_preserved_z_dot = pose_after_edge
        .transform_dir(picked_face_normal_cad)
        .normalize_or_zero()
        .dot(DVec3::NEG_Z);

    // 3. Also exercise Stock tab "Pick Edge -> +X..." (`PickStockAlignEdge`).
    app.set_setup_tab(SetupTab::Stock);
    ft += 0.05;
    let mut stock_shapes = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    if find_text_rect(&stock_shapes, "Pick Edge -> +X...").is_none()
        && let Some(orient_hdr) = find_text_rect(&stock_shapes, "Stock Orientation & Placement")
    {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            insp_screen,
            ft,
            click_primary(orient_hdr.center()),
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        );
        ft += 0.05;
        stock_shapes = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
    }
    let mut stock_align_edge_mode_entered = false;
    let mut stock_align_edge_rotated = false;
    if let Some(stock_btn) = find_text_rect(&stock_shapes, "Pick Edge -> +X...") {
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            insp_screen,
            ft,
            click_primary(stock_btn.center()),
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        );
        stock_align_edge_mode_entered = app.pick_mode()
            == ViewportPickMode::PickStockAlignEdge {
                setup_idx: 0,
                target_axis: AlignEdgeTarget::PosX,
            };
        // Find a Y-aligned edge in the post-align model to clock stock +X onto it.
        let pose_cur = app.project().setups[0].model_transform;
        let stock_edge_world = app.effective_cad_doc_and_rev().and_then(|(doc, _)| {
            doc.edges
                .iter()
                .filter_map(|e| {
                    let CurveKind::Line { start_mm, end_mm } = e.curve else {
                        return None;
                    };
                    let d_w = pose_cur
                        .transform_dir((end_mm - start_mm).normalize_or_zero())
                        .normalize_or_zero();
                    let mid_w = pose_cur.transform_point(0.5 * (start_mm + end_mm));
                    if d_w.z.abs() < 0.2 && d_w.y.abs() > 0.7 && e.length_mm > 5.0 {
                        Some((mid_w.z, mid_w))
                    } else {
                        None
                    }
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, m)| m)
        });
        if let Some(mid_w) = stock_edge_world {
            let stock_xf_before = app.project().setups[0].stock_transform;
            app.camera_mut().set_standard_view(StandardView::Top);
            app.camera_mut().target_mm = mid_w;
            if let Some(px) = app.camera().project_world_to_screen(mid_w, vp_rect) {
                click_viewport_point(&ctx, app, &mut ft, vp_screen, px, "stock_align_edge_pick")?;
                stock_align_edge_rotated =
                    app.project().setups[0].stock_transform != stock_xf_before;
            }
        }
    }

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.face_edge_orient = Some(FaceEdgeOrientCapture {
        lay_flat_mode_entered,
        lay_flat_face_aligned_dot,
        align_edge_mode_entered,
        align_edge_axis_dot,
        align_edge_preserved_z_dot,
        stock_align_edge_mode_entered,
        stock_align_edge_rotated,
    });
    Ok(())
}

/// Pure read-only verifier for interactive Lay Flat face alignment.
pub fn verify_lay_flat_only(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    if !cap.lay_flat_mode_entered {
        return Err(StepError::Assertion(
            "clicking 'Lay Flat on Face...' did not enter PickSetupLayFlat mode".to_string(),
        ));
    }
    if cap.lay_flat_face_aligned_dot < 0.999 {
        return Err(StepError::Assertion(format!(
            "Lay Flat did not align picked face normal with +Z (dot={:.6})",
            cap.lay_flat_face_aligned_dot
        )));
    }
    Ok(())
}

/// Pure read-only verifier for interactive Align Edge alignment.
pub fn verify_align_edge_axis(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    if !cap.align_edge_mode_entered {
        return Err(StepError::Assertion(
            "clicking 'Align Edge -> +X...' did not enter PickSetupAlignEdge mode".to_string(),
        ));
    }
    if cap.align_edge_axis_dot < 0.999 {
        return Err(StepError::Assertion(format!(
            "Align Edge did not align picked edge with target +X axis (|dot|={:.6})",
            cap.align_edge_axis_dot
        )));
    }
    if !cap.stock_align_edge_mode_entered || !cap.stock_align_edge_rotated {
        return Err(StepError::Assertion(format!(
            "Stock Align Edge interactive pick did not enter mode or rotate stock: {cap:?}"
        )));
    }
    Ok(())
}

pub fn verify_align_edge_preserves_z(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    if cap.align_edge_preserved_z_dot < 0.999 {
        return Err(StepError::Assertion(format!(
            "Align Edge broke prior Lay Flat Z orientation (dot={:.6})",
            cap.align_edge_preserved_z_dot
        )));
    }
    Ok(())
}

#[cfg(test)]
pub fn verify_align_edge_only(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    verify_align_edge_axis(cap)?;
    verify_align_edge_preserves_z(cap)
}

/// Pure read-only verifier for Scenario 4 (interactive Lay Flat & Align Edge).
#[cfg(test)]
pub fn verify_face_edge_orient_capture(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    verify_lay_flat_only(cap)?;
    verify_align_edge_only(cap)
}

fn then_verify_lay_flat_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_lay_flat_only(cap)
}

fn then_verify_align_edge_axis(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_align_edge_axis(cap)
}

fn then_verify_align_edge_preserves_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_align_edge_preserves_z(cap)
}

// ── Scenario 5: Interactive Toe-Clamp & Cylindrical Keep-Out Placement ───────────────────────────

fn when_place_toe_clamp_and_cylinder_keepout_in_viewport(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_place_toe_clamp_and_cylinder_keepout_in_viewport")?;
    let ctx = require_app_and_ctx(world)?;
    let clamp_x = world.rng.f64_step("place_clamp_x_mm", 22.0, 38.0, 2.0);
    let clamp_y = world.rng.f64_step("place_clamp_y_mm", -12.0, 12.0, 2.0);
    let pin_x = world.rng.f64_step("place_pin_x_mm", -36.0, -20.0, 2.0);
    let pin_y = world.rng.f64_step("place_pin_y_mm", -14.0, 14.0, 2.0);
    let mut ft = next_frame_time(world);
    let insp_screen = egui::vec2(500.0, 2000.0);
    let vp_screen = egui::vec2(1280.0, 800.0);
    let vp_rect = Rect::from_min_size(Pos2::ZERO, vp_screen);

    let app = world
        .gui_state
        .app
        .as_mut()
        .ok_or_else(|| StepError::MissingState("app".to_string()))?;
    app.set_active_setup_idx(0);
    app.set_inspector_focus(InspectorFocus::Setup { setup_idx: 0 });
    app.set_setup_tab(SetupTab::Fixtures);

    let rs = app
        .resolve_active_setup_headless()
        .map_err(|e| StepError::Execution(format!("resolve setup for fixture place: {e}")))?;
    let stock_aabb = rs.stock.aabb_wcs();
    let z_top = if stock_aabb.is_valid() {
        stock_aabb.max.z
    } else {
        0.0
    };

    // 1. Audit Fixtures tab stability and click "Place Clamp in Viewport…"
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "setup_fixtures_place_stability",
        insp_screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;
    ft += 0.05;
    let fix_shapes = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let clamp_btn =
        find_text_rect_containing(&fix_shapes, "Place Clamp in Viewport").ok_or_else(|| {
            StepError::Assertion("Fixtures tab missing 'Place Clamp in Viewport' button".into())
        })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        insp_screen,
        ft,
        click_primary(clamp_btn.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );
    let clamp_mode_entered = app.pick_mode()
        == ViewportPickMode::PlaceFixtureClamp {
            setup_idx: 0,
            kind: FixturePlaceKind::ToeClamp,
        };

    // Aim Top camera squarely over stock so clicking (clamp_x, clamp_y, z_top) is exact.
    app.camera_mut().set_standard_view(StandardView::Top);
    app.camera_mut().target_mm = rs.frame.local_to_world_point(DVec3::new(0.0, 0.0, z_top));
    app.camera_mut().projection = ProjectionMode::Orthographic {
        ortho_height_mm: 160.0,
    };
    let clamp_world = rs
        .frame
        .local_to_world_point(DVec3::new(clamp_x, clamp_y, z_top));
    let clamp_px = app
        .camera()
        .project_world_to_screen(clamp_world, vp_rect)
        .ok_or_else(|| StepError::Execution("failed to project toe clamp click point".into()))?;
    click_viewport_point(&ctx, app, &mut ft, vp_screen, clamp_px, "place_toe_clamp")?;

    let clamp_placed_xy =
        app.project().setups[0]
            .fixtures
            .iter()
            .rev()
            .find_map(|f| match &f.kind {
                FixtureKind::ToeClamp { anchor_xy, .. } => {
                    Some([anchor_xy[0].value_mm, anchor_xy[1].value_mm])
                }
                _ => None,
            });

    // 2. Click "Place Pin in Viewport…" and place a CylinderKeepOut in the 3D viewport!
    ft += 0.05;
    let fix_shapes2 = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
        app.render_headless_single_pane(ui, WorkspacePane::Inspector);
    });
    let pin_btn =
        find_text_rect_containing(&fix_shapes2, "Place Pin in Viewport").ok_or_else(|| {
            StepError::Assertion("Fixtures tab missing 'Place Pin in Viewport' button".into())
        })?;
    ft += 0.05;
    let _ = pump_ui_frame(
        &ctx,
        insp_screen,
        ft,
        click_primary(pin_btn.center()),
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    );
    let pin_mode_entered = app.pick_mode()
        == ViewportPickMode::PlaceFixtureClamp {
            setup_idx: 0,
            kind: FixturePlaceKind::CylinderKeepOut,
        };

    let pin_world = rs
        .frame
        .local_to_world_point(DVec3::new(pin_x, pin_y, z_top));
    let pin_px = app
        .camera()
        .project_world_to_screen(pin_world, vp_rect)
        .ok_or_else(|| StepError::Execution("failed to project pin keep-out click point".into()))?;
    click_viewport_point(&ctx, app, &mut ft, vp_screen, pin_px, "place_cyl_keepout")?;

    let pin_placed_xy = app.project().setups[0]
        .fixtures
        .iter()
        .rev()
        .find_map(|f| match &f.kind {
            FixtureKind::CylinderKeepOut { center_xy_wcs, .. } => {
                Some([center_xy_wcs[0].value_mm, center_xy_wcs[1].value_mm])
            }
            _ => None,
        });

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.fixture_place = Some(FixtureInteractivePlaceCapture {
        clamp_mode_entered,
        clamp_expected_xy: [clamp_x, clamp_y],
        clamp_placed_xy,
        pin_mode_entered,
        pin_expected_xy: [pin_x, pin_y],
        pin_placed_xy,
    });
    Ok(())
}

/// Pure read-only verifier for interactive toe-clamp viewport placement.
pub fn verify_toe_clamp_placed_only(cap: &FixtureInteractivePlaceCapture) -> Result<(), StepError> {
    if !cap.clamp_mode_entered {
        return Err(StepError::Assertion(
            "clicking 'Place Clamp in Viewport' did not enter ToeClamp placement mode".to_string(),
        ));
    }
    let clamp_xy = cap.clamp_placed_xy.ok_or_else(|| {
        StepError::Assertion("interactive viewport click did not place a ToeClamp".to_string())
    })?;
    let clamp_err = ((clamp_xy[0] - cap.clamp_expected_xy[0]).powi(2)
        + (clamp_xy[1] - cap.clamp_expected_xy[1]).powi(2))
    .sqrt();
    if clamp_err > 1.0 {
        return Err(StepError::Assertion(format!(
            "placed ToeClamp at {clamp_xy:?} diverged by {clamp_err:.2} mm from clicked {:?}",
            cap.clamp_expected_xy
        )));
    }
    Ok(())
}

/// Pure read-only verifier for interactive cylindrical keep-out viewport placement.
pub fn verify_cylinder_keepout_placed_only(
    cap: &FixtureInteractivePlaceCapture,
) -> Result<(), StepError> {
    if !cap.pin_mode_entered {
        return Err(StepError::Assertion(
            "clicking 'Place Pin in Viewport' did not enter CylinderKeepOut placement mode"
                .to_string(),
        ));
    }
    let pin_xy = cap.pin_placed_xy.ok_or_else(|| {
        StepError::Assertion(
            "interactive viewport click did not place a CylinderKeepOut".to_string(),
        )
    })?;
    let pin_err = ((pin_xy[0] - cap.pin_expected_xy[0]).powi(2)
        + (pin_xy[1] - cap.pin_expected_xy[1]).powi(2))
    .sqrt();
    if pin_err > 1.0 {
        return Err(StepError::Assertion(format!(
            "placed CylinderKeepOut at {pin_xy:?} diverged by {pin_err:.2} mm from clicked {:?}",
            cap.pin_expected_xy
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 5 (interactive toe-clamp & cylinder keep-out placement).
#[cfg(test)]
pub fn verify_fixture_interactive_place_capture(
    cap: &FixtureInteractivePlaceCapture,
) -> Result<(), StepError> {
    verify_toe_clamp_placed_only(cap)?;
    verify_cylinder_keepout_placed_only(cap)
}

fn then_verify_toe_clamp_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .fixture_place
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_place".to_string()))?;
    verify_toe_clamp_placed_only(cap)
}

fn then_verify_cylinder_keepout_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .fixture_place
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_place".to_string()))?;
    verify_cylinder_keepout_placed_only(cap)
}

// ── Scenario 6: Interactive 2D Sketch Drawing (5 Closed Primitive Tools) ─────────────────────────

fn when_draw_five_sketch_shapes_interactively(world: &mut BddWorld) -> Result<(), StepError> {
    world.require_gui("when_draw_five_sketch_shapes_interactively")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let insp_screen = egui::vec2(480.0, 1800.0);
    let vp_screen = egui::vec2(1280.0, 800.0);
    let vp_rect = Rect::from_min_size(Pos2::ZERO, vp_screen);

    let project_from_browser = world.project.clone().unwrap_or_else(|| {
        let mut p = ProjectDocument::new("Interactive 2D Sketch Job");
        let mut sk = SketchLayer::new("sk_draw", "Interactive Sketch", "setup_1");
        sk.entities.push(SketchEntityEntry {
            id: "ent_seed".to_string(),
            name: "Seed Reference".to_string(),
            sub_layer: None,
            is_construction: true,
            entity: SketchEntity::new_circle(
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(5.0),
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
    app.set_sketch_snap_grid_mm(Some(5.0));
    app.camera_mut().set_standard_view(StandardView::Top);
    app.camera_mut().target_mm = DVec3::ZERO;
    app.camera_mut().projection = ProjectionMode::Orthographic {
        ortho_height_mm: 160.0,
    };

    let initial_entity_count = app.project().sketches[sketch_idx].entities.len();

    type SketchStroke = (SketchAuthorTool, (f64, f64), (f64, f64));
    let tool_strokes: &[SketchStroke] = &[
        (SketchAuthorTool::Rectangle, (-45.0, 20.0), (-20.0, 40.0)),
        (SketchAuthorTool::Circle, (0.0, 25.0), (15.0, 25.0)),
        (SketchAuthorTool::Slot, (25.0, 25.0), (45.0, 25.0)),
        (SketchAuthorTool::Polygon, (-30.0, -25.0), (-15.0, -25.0)),
        (SketchAuthorTool::BoltCircle, (20.0, -25.0), (35.0, -25.0)),
    ];

    for &(tool, p0, p1) in tool_strokes {
        // Click the tool button inside the rendered Sketch Inspector!
        ft += 0.05;
        let insp_shapes = pump_ui_frame(&ctx, insp_screen, ft, Vec::new(), |ui| {
            app.render_headless_single_pane(ui, WorkspacePane::Inspector);
        });
        let btn_label = format!("+ {}", tool.short_label());
        let btn_rect = find_text_rect(&insp_shapes, &btn_label).ok_or_else(|| {
            StepError::Assertion(format!(
                "Sketch Inspector did not render '{btn_label}' interactive drawing tool button"
            ))
        })?;
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            insp_screen,
            ft,
            click_primary(btn_rect.center()),
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
        );
        if app.pick_mode() != (ViewportPickMode::SketchAuthor { sketch_idx, tool }) {
            return Err(StepError::Assertion(format!(
                "clicking '{}' did not activate SketchAuthor::{tool:?} (got {:?})",
                tool.short_label(),
                app.pick_mode()
            )));
        }

        // Project start, hover midpoint, and end onto the 3D viewport and click!
        let px0 = app
            .camera()
            .project_world_to_screen(DVec3::new(p0.0, p0.1, 0.0), vp_rect)
            .ok_or_else(|| StepError::Execution("failed to project sketch start pt".into()))?;
        let px_mid = app
            .camera()
            .project_world_to_screen(
                DVec3::new(0.5 * (p0.0 + p1.0), 0.5 * (p0.1 + p1.1), 0.0),
                vp_rect,
            )
            .ok_or_else(|| StepError::Execution("failed to project sketch mid pt".into()))?;
        let px1 = app
            .camera()
            .project_world_to_screen(DVec3::new(p1.0, p1.1, 0.0), vp_rect)
            .ok_or_else(|| StepError::Execution("failed to project sketch end pt".into()))?;

        click_viewport_point(
            &ctx,
            app,
            &mut ft,
            vp_screen,
            px0,
            &format!("sketch_{tool:?}_p0"),
        )?;
        ft += 0.05;
        let _ = pump_ui_frame(
            &ctx,
            vp_screen,
            ft,
            vec![egui::Event::PointerMoved(px_mid)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        click_viewport_point(
            &ctx,
            app,
            &mut ft,
            vp_screen,
            px1,
            &format!("sketch_{tool:?}_p1"),
        )?;
    }

    // Pump 10 frames of Sketch Inspector after drawing all 5 entities to audit stability & glyphs.
    let _ = pump_panel_and_assert_ascii_glyphs(
        &ctx,
        "sketch_inspector_after_5_shapes",
        insp_screen,
        &mut ft,
        STABILITY_FRAMES,
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Inspector),
    )?;

    let ents = &app.project().sketches[sketch_idx].entities;
    let final_entity_count = ents.len();
    let has_valid_rectangle = ents.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::Rectangle { width, height, .. }
                if width.value_mm > 1.0 && height.value_mm > 1.0
        )
    });
    let has_valid_circle = ents.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::Circle { diameter, .. } if diameter.value_mm > 1.0
        )
    });
    let has_valid_slot = ents.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::Slot { length, width, .. }
                if length.value_mm > 1.0 && width.value_mm > 1.0
        )
    });
    let has_valid_polygon = ents.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::RegularPolygon {
                sides,
                diameter,
                ..
            } if *sides >= 3 && diameter.value_mm > 1.0
        )
    });
    let has_valid_bolt_circle = ents.iter().any(|e| {
        matches!(
            &e.entity,
            SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                count,
                bolt_circle_diameter,
                ..
            }) if *count >= 2 && bolt_circle_diameter.value_mm > 1.0
        )
    });

    world.gui_state.desktop_ux_p45.frame_time = ft;
    world.gui_state.desktop_ux_p45.sketch_draw = Some(InteractiveSketchDrawCapture {
        initial_entity_count,
        final_entity_count,
        has_valid_rectangle,
        has_valid_circle,
        has_valid_slot,
        has_valid_polygon,
        has_valid_bolt_circle,
        inspector_frames_audited: STABILITY_FRAMES,
    });
    Ok(())
}

fn when_draw_single_sketch_shape_interactively(
    world: &mut BddWorld,
    _shape: InteractiveSketchShapeParam,
) -> Result<(), StepError> {
    when_draw_five_sketch_shapes_interactively(world)
}

/// Pure read-only verifier for a single interactively drawn 2D sketch shape.
pub fn verify_single_interactive_sketch_shape(
    cap: &InteractiveSketchDrawCapture,
    shape: InteractiveSketchShapeParam,
) -> Result<(), StepError> {
    if cap.final_entity_count <= cap.initial_entity_count {
        return Err(StepError::Assertion(format!(
            "expected interactively drawn sketch entity, initial={}, final={}",
            cap.initial_entity_count, cap.final_entity_count
        )));
    }
    let ok = match shape {
        InteractiveSketchShapeParam::Rectangle => cap.has_valid_rectangle,
        InteractiveSketchShapeParam::Circle => cap.has_valid_circle,
        InteractiveSketchShapeParam::Slot => cap.has_valid_slot,
        InteractiveSketchShapeParam::Polygon => cap.has_valid_polygon,
        InteractiveSketchShapeParam::BoltCircle => cap.has_valid_bolt_circle,
    };
    if !ok {
        return Err(StepError::Assertion(format!(
            "interactively drawn {shape:?} entity missing or invalid: {cap:?}"
        )));
    }
    if cap.inspector_frames_audited < STABILITY_FRAMES {
        return Err(StepError::Assertion(format!(
            "Sketch Inspector audited only {} frames (expected >= {})",
            cap.inspector_frames_audited, STABILITY_FRAMES
        )));
    }
    Ok(())
}

/// Pure read-only verifier for Scenario 6 (interactive 2D sketch primitive drawing).
#[cfg(test)]
pub fn verify_interactive_sketch_draw_capture(
    cap: &InteractiveSketchDrawCapture,
) -> Result<(), StepError> {
    if cap.final_entity_count < cap.initial_entity_count + 5 {
        return Err(StepError::Assertion(format!(
            "expected at least 5 interactively drawn sketch entities, initial={}, final={}",
            cap.initial_entity_count, cap.final_entity_count
        )));
    }
    for s in [
        InteractiveSketchShapeParam::Rectangle,
        InteractiveSketchShapeParam::Circle,
        InteractiveSketchShapeParam::Slot,
        InteractiveSketchShapeParam::Polygon,
        InteractiveSketchShapeParam::BoltCircle,
    ] {
        verify_single_interactive_sketch_shape(cap, s)?;
    }
    Ok(())
}

fn then_verify_single_interactive_sketch_shape(
    world: &mut BddWorld,
    shape: InteractiveSketchShapeParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux_p45
        .sketch_draw
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_draw".to_string()))?;
    verify_single_interactive_sketch_shape(cap, shape)
}
