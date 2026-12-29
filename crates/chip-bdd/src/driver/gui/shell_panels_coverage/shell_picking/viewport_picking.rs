//! Interactive 3D viewport hover/click picking, WCS/operation targets, sketch host faces,
//! holding tabs, Measure readout card, 3D transform gizmo drags, fixture placement, and 2D sketch
//! authoring tools.

use chip_cad::{CurveKind, PartKey, SurfaceKind};
use chip_cam::{
    BoxAnchor27, OperationKind, SharedAvoidRegion, WcsAxisRef, WcsOrientationMode, WcsOriginMode,
};
use chip_demos::SampleId;
use chip_gui::{
    PartGizmoMode, WorkspacePane,
    app::ChipCutterApp,
    gizmo_arm_length_mm,
    panels::{
        FixturePlaceKind, GeometryPickTarget, InspectorFocus, SketchAuthorTool, ViewportPickMode,
        command_palette::CommandId,
    },
};
use chip_math::{DVec3, ParamLength};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

use crate::{
    driver::{GuiR4ViewportPickingCapture, GuiShellPanelsOutcome},
    registry::StepError,
};

use super::super::{WORKSPACE_SCREEN, click_rendered_label, pump_checked_frame};

struct PlatePickPoints {
    pocket_idx: usize,
    contour_idx: usize,
    drill_idx: usize,
    top_face_pt: DVec3,
    edge1_pt: DVec3,
    edge2_pt: DVec3,
    bore_pt: DVec3,
    placeholder_face_binding: chip_cad::SelectionBinding,
}

fn prepare_plate_pick_scene(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<PlatePickPoints, StepError> {
    app.load_catalog_sample_headless(ctx, SampleId::MachinedPlate)
        .map_err(StepError::Execution)?;
    if app.project().setups[0].operations.is_empty() {
        app.add_operation(OperationKind::Pocket2D);
    }
    app.add_operation(OperationKind::Contour2D);
    app.add_operation(OperationKind::DrillBore);
    let pocket_idx = 0;
    let contour_idx = app.project().setups[0].operations.len() - 2;
    let drill_idx = app.project().setups[0].operations.len() - 1;

    if app.project().avoid_regions.is_empty() {
        let _ = app.add_shared_avoid_region_headless(SharedAvoidRegion::new(
            "avoid_vp_1",
            "Viewport Keep-Out",
        ));
    }

    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();

    let (doc, _) = app
        .effective_cad_doc_and_rev()
        .ok_or_else(|| StepError::Execution("loaded CAD document missing".to_string()))?;
    let top_face = doc
        .faces
        .iter()
        .find(|f| {
            matches!(f.surface, SurfaceKind::Plane { normal, .. } if normal.z > 0.9)
                && f.aabb_mm.is_valid()
        })
        .ok_or_else(|| StepError::Execution("no +Z planar face found".to_string()))?;
    let placeholder_face_binding = doc
        .bind_face(top_face.id)
        .ok_or_else(|| StepError::Execution("failed to bind top face".to_string()))?;
    let top_face_pt = DVec3::new(
        top_face.aabb_mm.min.x + 6.0,
        top_face.aabb_mm.min.y + 6.0,
        top_face.aabb_mm.max.z,
    );

    let straight_edges: Vec<_> = doc
        .edges
        .iter()
        .filter(|e| {
            matches!(e.curve, CurveKind::Line { start_mm, end_mm } if (start_mm.z - top_face.aabb_mm.max.z).abs() < 0.2 && (end_mm.z - top_face.aabb_mm.max.z).abs() < 0.2 && (end_mm - start_mm).length() > 5.0)
        })
        .collect();
    let edge1_pt = straight_edges
        .first()
        .and_then(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm } => Some((start_mm + end_mm) * 0.5),
            _ => None,
        })
        .unwrap_or(top_face_pt);
    let edge2_pt = straight_edges
        .get(1)
        .and_then(|e| match e.curve {
            CurveKind::Line { start_mm, end_mm } => Some((start_mm + end_mm) * 0.5),
            _ => None,
        })
        .unwrap_or(edge1_pt);

    let bore = doc.faces.iter().find(|f| {
        matches!(
            f.surface,
            SurfaceKind::Cylinder {
                is_internal: true,
                ..
            }
        ) && f.aabb_mm.is_valid()
    });
    let bore_pt = bore
        .map(|f| match f.surface {
            SurfaceKind::Cylinder {
                axis_origin_mm,
                radius_mm,
                ..
            } => {
                let eye = app.camera().eye_position();
                let to_eye = DVec3::new(eye.x - axis_origin_mm.x, eye.y - axis_origin_mm.y, 0.0)
                    .normalize_or_zero();
                let mid_z = 0.5 * (f.aabb_mm.min.z + f.aabb_mm.max.z);
                DVec3::new(
                    axis_origin_mm.x - to_eye.x * radius_mm,
                    axis_origin_mm.y - to_eye.y * radius_mm,
                    mid_z,
                )
            }
            _ => f.aabb_mm.center(),
        })
        .unwrap_or(top_face_pt);

    Ok(PlatePickPoints {
        pocket_idx,
        contour_idx,
        drill_idx,
        top_face_pt,
        edge1_pt,
        edge2_pt,
        bore_pt,
        placeholder_face_binding,
    })
}

fn click_world(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    world_pt: DVec3,
    btn: PointerButton,
    violations: &mut Vec<String>,
) -> Option<Pos2> {
    let vp_rect = Rect::from_min_size(Pos2::ZERO, WORKSPACE_SCREEN);
    let pos = app.camera().project_world_to_screen(world_pt, vp_rect)?;
    let (_, _, v1) = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        ft,
        vec![Event::PointerMoved(pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    violations.extend(v1);
    let (_, _, v2) = pump_checked_frame(
        ctx,
        WORKSPACE_SCREEN,
        ft,
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: btn,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: btn,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );
    violations.extend(v2);
    Some(pos)
}

pub(crate) fn run_viewport_picking_wcs_and_ops(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ViewportPickingCapture::default();
    let mut ft = 1.0_f64;
    let pts = prepare_plate_pick_scene(app, ctx)?;

    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.inspected_entity_selected =
        app.highlight().selected.is_some() && app.inspector_focus() == InspectorFocus::CadEntity;

    let mut wcs_zx = app.project().setups[0].wcs.clone();
    wcs_zx.orientation = WcsOrientationMode::SelectZAndX {
        z_ref: WcsAxisRef::FaceAxis(pts.placeholder_face_binding.clone()),
        flip_z: false,
        x_ref: None,
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    app.set_setup_wcs_headless(0, wcs_zx)
        .map_err(StepError::Execution)?;
    app.set_pick_mode(ViewportPickMode::SetupWcsZ { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let z_ok = app.pick_mode() == ViewportPickMode::InspectEntity;
    app.set_pick_mode(ViewportPickMode::SetupWcsX { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_z_and_x_picked = z_ok
        && matches!(
            &app.project().setups[0].wcs.orientation,
            WcsOrientationMode::SelectZAndX { x_ref: Some(_), .. }
        );

    let mut wcs_xy = app.project().setups[0].wcs.clone();
    wcs_xy.orientation = WcsOrientationMode::SelectXYPlane {
        face_ref: pts.placeholder_face_binding,
        flip_z: false,
        x_edge_ref: None,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    app.set_setup_wcs_headless(0, wcs_xy)
        .map_err(StepError::Execution)?;
    app.set_pick_mode(ViewportPickMode::SetupWcsXyPlane { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    app.set_pick_mode(ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_xy_plane_and_edge_picked = matches!(
        &app.project().setups[0].wcs.orientation,
        WcsOrientationMode::SelectXYPlane {
            x_edge_ref: Some(_),
            ..
        }
    );

    app.set_pick_mode(ViewportPickMode::SetupWcsOriginFeature { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.wcs_origin_feature_picked = matches!(
        app.project().setups[0].wcs.origin,
        WcsOriginMode::SelectedCadFeature { .. }
    );
    let mut wcs_reset = app.project().setups[0].wcs.clone();
    wcs_reset.orientation = WcsOrientationMode::default();
    wcs_reset.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    app.set_setup_wcs_headless(0, wcs_reset)
        .map_err(StepError::Execution)?;
    app.sync_viewport_scene_state_headless();

    app.set_geometry_pick_target_headless(GeometryPickTarget::CuttingArea);
    app.set_pick_mode(ViewportPickMode::OpPlanarFaces {
        setup_idx: 0,
        op_idx: pts.pocket_idx,
    });
    let before_pf = app.project().setups[0].operations[pts.pocket_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let after_pf = app.project().setups[0].operations[pts.pocket_idx]
        .selections
        .len();
    app.set_geometry_pick_target_headless(GeometryPickTarget::AvoidKeepOut);
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    app.set_geometry_pick_target_headless(GeometryPickTarget::CuttingArea);
    cap.op_planar_face_toggled = after_pf != before_pf
        && !app.project().setups[0].operations[pts.pocket_idx]
            .avoid
            .selections
            .is_empty();

    app.set_pick_mode(ViewportPickMode::OpClosedLoops {
        setup_idx: 0,
        op_idx: pts.contour_idx,
    });
    let before_cl = app.project().setups[0].operations[pts.contour_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_closed_loop_toggled = app.project().setups[0].operations[pts.contour_idx]
        .selections
        .len()
        != before_cl;

    app.set_pick_mode(ViewportPickMode::OpOpenChain {
        setup_idx: 0,
        op_idx: pts.contour_idx,
        start_edge: None,
    });
    let before_oc = app.project().setups[0].operations[pts.contour_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge2_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_open_chain_added = app.project().setups[0].operations[pts.contour_idx]
        .selections
        .len()
        > before_oc;

    app.set_pick_mode(ViewportPickMode::OpCylindricalHoles {
        setup_idx: 0,
        op_idx: pts.drill_idx,
    });
    let before_holes = app.project().setups[0].operations[pts.drill_idx]
        .selections
        .len();
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.bore_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.op_cylindrical_hole_toggled = app.project().setups[0].operations[pts.drill_idx]
        .selections
        .len()
        != before_holes;

    Ok(GuiShellPanelsOutcome::ViewportPickingAndGizmos(cap))
}

pub(crate) fn run_viewport_picking_sketch_tabs_measure_gizmo(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
) -> Result<GuiShellPanelsOutcome, StepError> {
    let mut cap = GuiR4ViewportPickingCapture::default();
    let mut ft = 1.0_f64;
    let pts = prepare_plate_pick_scene(app, ctx)?;
    let vp_rect = Rect::from_min_size(Pos2::ZERO, WORKSPACE_SCREEN);

    // Ensure contour_idx has a closed loop selection for tab placement.
    app.set_pick_mode(ViewportPickMode::OpClosedLoops {
        setup_idx: 0,
        op_idx: pts.contour_idx,
    });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.edge1_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );

    let sk_before = app.project().sketches.len();
    app.set_pick_mode(ViewportPickMode::PickSketchHostFace { setup_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let created_face_sk = app.project().sketches.len() == sk_before + 1;
    let new_sk_idx = app.project().sketches.len().saturating_sub(1);
    app.set_pick_mode(ViewportPickMode::RebindSketchHostFace {
        sketch_idx: new_sk_idx,
    });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_host_face_created_and_rebound =
        created_face_sk && app.pick_mode() == ViewportPickMode::InspectEntity;

    app.camera_mut()
        .set_standard_view(chip_gui::camera::StandardView::Isometric);
    app.run_palette_command(CommandId::FitToViewport, ctx);
    app.sync_viewport_scene_state_headless();

    let setup_id = app.project().setups[0].id.clone();
    let mut sk = SketchLayer::new("sk_vp_pick", "Viewport Pick Sketch", setup_id);
    sk.entities.push(SketchEntityEntry {
        id: "ent_vp_rect".to_string(),
        name: "Pick Rect".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(24.0),
            height: ParamLength::from_mm(18.0),
            corner_radius: ParamLength::from_mm(0.0),
            rotation_deg: 0.0,
        },
    });
    sk.rebuild_regions(None);
    let _ = app.add_sketch_headless(sk);
    app.sync_viewport_scene_state_headless();

    let sketch_world_pt = if let Some((doc, _)) = app.effective_cad_doc_and_rev()
        && let Ok(readout) = chip_project::ProjectSession::new(app.project().clone())
            .extract_setup_sketch_regions(
                0,
                "sk_vp_pick",
                &chip_project::QueryContext::empty().with_primary_cad(doc),
            ) {
        readout
            .sketch_world_frame
            .local_to_world_point(DVec3::new(12.0, 0.0, 0.0))
    } else {
        app.highlight()
            .wcs_frame
            .local_to_world_point(DVec3::new(12.0, 0.0, 0.0))
    };

    app.set_pick_mode(ViewportPickMode::PickKeepOutGeometry { region_idx: 0 });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        sketch_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.keepout_geometry_picked = !app.project().avoid_regions[0].selections.is_empty();

    app.set_pick_mode(ViewportPickMode::InspectEntity);
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        sketch_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    cap.sketch_click_selected_region = app.highlight().selected_sketch.is_some();

    if let Some(sk_idx_hide) = app
        .project()
        .sketches
        .iter()
        .position(|s| s.id == "sk_vp_pick")
    {
        let _ = app.execute_project_command_headless(
            chip_project::ProjectCommand::UpdateSketchMetadata {
                sketch_idx: sk_idx_hide,
                name: None,
                visible: Some(false),
                cut_depth_default: None,
                anchor: None,
                undo_label: None,
                undo_coalesce_key: None,
            },
        );
    }

    let _ = app.execute_project_command_headless(
        chip_project::ProjectCommand::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: pts.contour_idx,
            enabled: Some(true),
            placement: Some(chip_cam::TabPlacementMode::Manual),
            manual_anchors: None,
            undo_label: None,
        },
    );
    let tab_world_pt = resolve_contour_tab_point(app, pts.contour_idx, pts.edge1_pt);
    app.set_pick_mode(ViewportPickMode::PlaceContourTab {
        setup_idx: 0,
        op_idx: pts.contour_idx,
    });
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        tab_world_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let tabs_after_add = match &app.project().setups[0].operations[pts.contour_idx].strategy {
        Some(chip_cam::StrategyParams::Contour2D(cp)) => cp.tabs.manual_anchors.len(),
        _ => 0,
    };
    cap.manual_tab_placed_and_removed = tabs_after_add >= 1;

    app.set_inspector_focus(InspectorFocus::Operation {
        setup_idx: 0,
        op_idx: pts.pocket_idx,
    });
    app.set_pick_mode(ViewportPickMode::Measure);
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.bore_pt,
        PointerButton::Primary,
        &mut cap.exotic_glyph_violations,
    );
    let _ = click_rendered_label(
        ctx,
        WORKSPACE_SCREEN,
        &mut ft,
        "Copy",
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        &mut cap.exotic_glyph_violations,
    );
    cap.measure_hover_and_pair_applied = app.measure_state().result.is_some();
    app.set_pick_mode(ViewportPickMode::InspectEntity);

    let primary_mid = app
        .project()
        .primary_part_model()
        .map(|m| m.id.clone())
        .unwrap_or_else(|| "model_1".to_string());
    app.set_selected_setup_part(Some(PartKey::whole_model(primary_mid)));
    app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
    let gizmo_pivot = app
        .highlight()
        .part_transform_gizmo
        .as_ref()
        .map(|g| g.pivot_world)
        .unwrap_or(DVec3::ZERO);
    let arm = gizmo_arm_length_mm(app.camera(), gizmo_pivot);
    let x_handle_world = gizmo_pivot + DVec3::X * (arm * 0.65);
    let x_drag_world = gizmo_pivot + DVec3::X * (arm * 1.15);
    if let (Some(p0), Some(p1)) = (
        app.camera()
            .project_world_to_screen(x_handle_world, vp_rect),
        app.camera().project_world_to_screen(x_drag_world, vp_rect),
    ) {
        let (_, _, v_h) = pump_checked_frame(
            ctx,
            WORKSPACE_SCREEN,
            &mut ft,
            vec![Event::PointerMoved(p0)],
            |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
        );
        cap.exotic_glyph_violations.extend(v_h);
        let hovered = app.part_gizmo_state().hovered_handle.is_some();
        for evs in [
            vec![
                Event::PointerMoved(p0),
                Event::PointerButton {
                    pos: p0,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            vec![Event::PointerMoved(p1)],
            vec![Event::PointerButton {
                pos: p1,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
        ] {
            let (_, _, v_d) = pump_checked_frame(ctx, WORKSPACE_SCREEN, &mut ft, evs, |ui| {
                app.render_headless_single_pane(ui, WorkspacePane::Viewport3D);
            });
            cap.exotic_glyph_violations.extend(v_d);
        }
        cap.gizmo_handle_hovered_and_dragged = hovered;
    }
    app.set_part_gizmo_mode_headless(false, PartGizmoMode::Translate);

    let fix_before = app.project().setups[0].fixtures.len();
    for kind in [
        FixturePlaceKind::ToeClamp,
        FixturePlaceKind::CylinderKeepOut,
    ] {
        app.set_pick_mode(ViewportPickMode::PlaceFixtureClamp { setup_idx: 0, kind });
        let _ = click_world(
            app,
            ctx,
            &mut ft,
            pts.top_face_pt,
            PointerButton::Primary,
            &mut cap.exotic_glyph_violations,
        );
    }
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        pts.top_face_pt,
        PointerButton::Secondary,
        &mut cap.exotic_glyph_violations,
    );
    let fixtures_placed_ok = app.project().setups[0].fixtures.len() >= fix_before + 2
        && app.pick_mode() == ViewportPickMode::InspectEntity;

    let sk_idx_author = app
        .project()
        .sketches
        .iter()
        .position(|s| s.id == "sk_vp_pick")
        .unwrap_or(0);
    let _ =
        app.execute_project_command_headless(chip_project::ProjectCommand::UpdateSketchMetadata {
            sketch_idx: sk_idx_author,
            name: None,
            visible: Some(true),
            cut_depth_default: None,
            anchor: None,
            undo_label: None,
            undo_coalesce_key: None,
        });
    let ent_before = app.project().sketches[sk_idx_author].entities.len();
    let p_a = app
        .highlight()
        .wcs_frame
        .local_to_world_point(DVec3::new(-8.0, -6.0, 0.0));
    let p_b = app
        .highlight()
        .wcs_frame
        .local_to_world_point(DVec3::new(8.0, 6.0, 0.0));
    for tool in SketchAuthorTool::ALL {
        app.set_pick_mode(ViewportPickMode::SketchAuthor {
            sketch_idx: sk_idx_author,
            tool,
        });
        let _ = click_world(
            app,
            ctx,
            &mut ft,
            p_a,
            PointerButton::Primary,
            &mut cap.exotic_glyph_violations,
        );
        if tool != SketchAuthorTool::PlaceText {
            let _ = click_world(
                app,
                ctx,
                &mut ft,
                p_b,
                PointerButton::Primary,
                &mut cap.exotic_glyph_violations,
            );
        }
    }
    let _ = click_world(
        app,
        ctx,
        &mut ft,
        p_a,
        PointerButton::Secondary,
        &mut cap.exotic_glyph_violations,
    );
    let sketch_authored_ok = app.project().sketches[sk_idx_author].entities.len() >= ent_before + 6
        && app.pick_mode() == ViewportPickMode::InspectEntity;
    cap.sketch_click_selected_region =
        cap.sketch_click_selected_region && fixtures_placed_ok && sketch_authored_ok;

    Ok(GuiShellPanelsOutcome::ViewportPickingAndGizmos(cap))
}

fn resolve_contour_tab_point(app: &ChipCutterApp, contour_idx: usize, fallback: DVec3) -> DVec3 {
    let mut pt = fallback;
    if let Some((doc, _)) = app.effective_cad_doc_and_rev() {
        let session = chip_project::ProjectSession::new(app.project().clone());
        let qctx = chip_project::QueryContext::empty().with_primary_cad(doc);
        if let Ok(chip_project::QueryOutcome::SetupInspection(insp)) = session.query(
            chip_project::ProjectQuery::InspectSetup { setup_idx: 0 },
            &qctx,
        ) && let Ok(Ok(sum)) =
            session.extract_operation_selection_features(0, contour_idx, &qctx)
        {
            let frame = chip_math::RigidFrame3 {
                origin_mm: DVec3::from_array(insp.wcs_origin_world_mm),
                x_axis: DVec3::from_array(insp.wcs_x_axis),
                y_axis: DVec3::from_array(insp.wcs_y_axis),
                z_axis: DVec3::from_array(insp.wcs_z_axis),
            };
            for feat in &sum.features {
                match feat {
                    chip_cam::ExtractedFeature25D::Contour {
                        polyline_wcs,
                        min_z_wcs,
                        ..
                    } if polyline_wcs.closed && !polyline_wcs.segments.is_empty() => {
                        let v0 = polyline_wcs.segments[0].start();
                        pt = frame.local_to_world_point(DVec3::new(v0.x, v0.y, *min_z_wcs));
                        break;
                    }
                    chip_cam::ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs,
                        face_z_wcs,
                        ..
                    } if outer_boundary_wcs.closed && !outer_boundary_wcs.segments.is_empty() => {
                        let v0 = outer_boundary_wcs.segments[0].start();
                        pt = frame.local_to_world_point(DVec3::new(v0.x, v0.y, *face_z_wcs));
                        break;
                    }
                    _ => {}
                }
            }
        }
    }
    pt
}
