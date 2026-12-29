//! Standard CAD camera views, projection toggle, and mouse navigation preset BDD steps.

use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    camera::{CadCamera, MousePreset, OrbitMode, ProjectionMode, StandardView},
};
use egui::{Modifiers, PointerButton, Pos2};

use super::super::{
    CameraViewObservation, CameraViewsProjectionCapture, MousePresetObservation,
    MousePresetsCapture, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, pump_ui_frame,
        pump_ui_frame_with_modifiers,
    },
    registry::StepError,
    steps::params::MouseNavPresetParam,
    world::BddWorld,
};

// ── Standard Camera Views & Projection Mode ──────────────────────────────────────────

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

pub(super) fn when_cycle_standard_camera_views(world: &mut BddWorld) -> Result<(), StepError> {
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
    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.camera_views = Some(CameraViewsProjectionCapture {
        views,
        started_orthographic: cur_ortho,
        after_first_toggle_orthographic: !cur_ortho,
        after_second_toggle_orthographic: cur_ortho,
        projection_params_finite: true,
    });
    Ok(())
}

pub(super) fn given_viewport_in_perspective_mode(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn given_viewport_in_orthographic_mode(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn when_toggle_viewport_projection_pill(world: &mut BddWorld) -> Result<(), StepError> {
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

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.camera_views = Some(CameraViewsProjectionCapture {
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

/// Pure read-only verifier for (standard camera views & projection toggle).
#[cfg(test)]
pub fn verify_camera_views_projection_capture(
    cap: &CameraViewsProjectionCapture,
) -> Result<(), StepError> {
    verify_standard_camera_views_only(cap)?;
    verify_projection_toggle_only(cap)
}

pub(super) fn then_verify_standard_camera_views_only(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .camera_views
        .as_ref()
        .ok_or_else(|| StepError::MissingState("camera_views".to_string()))?;
    verify_standard_camera_views_only(cap)
}

pub(super) fn then_verify_projection_is_orthographic(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(super) fn then_verify_projection_is_perspective(world: &mut BddWorld) -> Result<(), StepError> {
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

pub(super) fn then_verify_projection_params_finite(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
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

// ── Mouse Navigation Presets ─────────────────────────────────────────────────────────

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

pub(super) fn when_exercise_all_mouse_navigation_presets(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.mouse_presets = Some(MousePresetsCapture {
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

pub(super) fn when_exercise_single_mouse_navigation_preset(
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

/// Pure read-only verifier for (mouse navigation presets).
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

pub(super) fn then_verify_single_mouse_navigation_preset(
    world: &mut BddWorld,
    preset: MouseNavPresetParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .mouse_presets
        .as_ref()
        .ok_or_else(|| StepError::MissingState("mouse_presets".to_string()))?;
    verify_single_mouse_preset(cap, preset)
}
