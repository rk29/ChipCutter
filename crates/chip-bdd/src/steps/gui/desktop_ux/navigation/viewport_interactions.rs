//! Interactive face-pick Lay Flat / Align Edge, fixture placement, and 2D sketch drawing BDD steps.

use chip_cad::{CurveKind, SurfaceKind};
use chip_cam::FixtureKind;
use chip_gui::{
    WorkspacePane,
    app::ChipCutterApp,
    camera::{ProjectionMode, StandardView},
    panels::{
        AlignEdgeTarget, FixturePlaceKind, InspectorFocus, SetupTab, SketchAuthorTool,
        ViewportPickMode,
    },
};
use chip_math::{DVec3, ParamLength};
use chip_project::{ProjectDocument, TempExtractGuard, create_private_temp_extract_dir};
use chip_sketch::{PointPatternSpec, SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Pos2, Rect};

use super::super::{
    FaceEdgeOrientCapture, FixtureInteractivePlaceCapture, InteractiveSketchDrawCapture,
    STABILITY_FRAMES, next_frame_time, require_app_and_ctx,
};
use crate::{
    builders::gui_harness::{
        assert_no_exotic_glyphs, click_primary, find_text_rect, find_text_rect_containing,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
    },
    registry::StepError,
    steps::params::InteractiveSketchShapeParam,
    world::BddWorld,
};

// ── Interactive Face-Pick Lay Flat & Align Edge ──────────────────────────────────────

pub(super) fn given_workspace_with_solid_step_model_and_setup(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

pub(super) fn when_pick_lay_flat_face_and_align_edge(
    world: &mut BddWorld,
) -> Result<(), StepError> {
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

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.face_edge_orient = Some(FaceEdgeOrientCapture {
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

/// Pure read-only verifier for (interactive Lay Flat & Align Edge).
#[cfg(test)]
pub fn verify_face_edge_orient_capture(cap: &FaceEdgeOrientCapture) -> Result<(), StepError> {
    verify_lay_flat_only(cap)?;
    verify_align_edge_only(cap)
}

pub(super) fn then_verify_lay_flat_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_lay_flat_only(cap)
}

pub(super) fn then_verify_align_edge_axis(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_align_edge_axis(cap)
}

pub(super) fn then_verify_align_edge_preserves_z(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .face_edge_orient
        .as_ref()
        .ok_or_else(|| StepError::MissingState("face_edge_orient".to_string()))?;
    verify_align_edge_preserves_z(cap)
}

// ── Interactive Toe-Clamp & Cylindrical Keep-Out Placement ───────────────────────────

pub(super) fn when_place_toe_clamp_and_cylinder_keepout_in_viewport(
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

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.fixture_place = Some(FixtureInteractivePlaceCapture {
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

/// Pure read-only verifier for (interactive toe-clamp & cylinder keep-out placement).
#[cfg(test)]
pub fn verify_fixture_interactive_place_capture(
    cap: &FixtureInteractivePlaceCapture,
) -> Result<(), StepError> {
    verify_toe_clamp_placed_only(cap)?;
    verify_cylinder_keepout_placed_only(cap)
}

pub(super) fn then_verify_toe_clamp_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .fixture_place
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_place".to_string()))?;
    verify_toe_clamp_placed_only(cap)
}

pub(super) fn then_verify_cylinder_keepout_only(world: &mut BddWorld) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .fixture_place
        .as_ref()
        .ok_or_else(|| StepError::MissingState("fixture_place".to_string()))?;
    verify_cylinder_keepout_placed_only(cap)
}

// ── Interactive 2D Sketch Drawing (5 Closed Primitive Tools) ─────────────────────────

pub(super) fn when_draw_five_sketch_shapes_interactively(
    world: &mut BddWorld,
) -> Result<(), StepError> {
    world.require_gui("when_draw_five_sketch_shapes_interactively")?;
    let ctx = require_app_and_ctx(world)?;
    let mut ft = next_frame_time(world);
    let insp_screen = egui::vec2(480.0, 1800.0);
    let vp_screen = egui::vec2(1280.0, 800.0);
    let vp_rect = Rect::from_min_size(Pos2::ZERO, vp_screen);

    let project_from_browser = world.project_doc().cloned().unwrap_or_else(|| {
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

    world.gui_state.desktop_ux.frame_time = ft;
    world.gui_state.desktop_ux.sketch_draw = Some(InteractiveSketchDrawCapture {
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

pub(super) fn when_draw_single_sketch_shape_interactively(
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

/// Pure read-only verifier for (interactive 2D sketch primitive drawing).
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

pub(super) fn then_verify_single_interactive_sketch_shape(
    world: &mut BddWorld,
    shape: InteractiveSketchShapeParam,
) -> Result<(), StepError> {
    let cap = world
        .gui_state
        .desktop_ux
        .sketch_draw
        .as_ref()
        .ok_or_else(|| StepError::MissingState("sketch_draw".to_string()))?;
    verify_single_interactive_sketch_shape(cap, shape)
}
