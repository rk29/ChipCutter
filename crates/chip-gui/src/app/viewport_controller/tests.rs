#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    OperationKind, ResolvedRotaryConfig, ResolvedStockGeometry, RotaryAxisKind, RotaryDirection,
    RotaryDriveMode, RotaryUnwindMode,
};
use chip_math::{Aabb3, DVec3, Ray3, RigidFrame3};

use super::*;
use crate::app::ChipCutterApp;
use crate::panels::ViewportPickMode;
use crate::viewport::{HighlightState, gizmos::emit_stock_visuals};

fn sample_x_rotary() -> ResolvedRotaryConfig {
    ResolvedRotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        axis: RotaryAxisKind::XAxis,
        direction: RotaryDirection::RightHandCcw,
        axis_letter: 'A',
        center_wcs: DVec3::new(0.0, 2.0, -3.0),
        stock_u_min: -45.0,
        stock_u_max: 45.0,
        stock_outer_radius_mm: 30.0,
        clearance_radius_mm: 40.0,
        chuck_end_positive: false,
        chuck_u_min: -65.0,
        chuck_u_max: -45.0,
        chuck_radius_mm: 35.0,
        tailstock_tip_u_mm: None,
        unwind_mode: RotaryUnwindMode::ContinuousMultiTurn,
    }
}

#[test]
fn m84_indexed_auto_rotate_precedence_stock_wireframe_and_picking_ray_alignment() {
    let rot = sample_x_rotary();
    let mut op_idx90 = Operation::new("op90", "Index 90", OperationKind::Adaptive3D);
    op_idx90.rotary = OperationRotaryMode::Indexed3Plus1 { angle_deg: 90.0 };

    // 1. Auto-rotate enabled + no active sim -> rotates to 90° with HUD badge
    let (deg, badge) =
        resolve_effective_viewport_rotary(false, 0.0, true, Some(&op_idx90), Some(rot));
    assert!((deg - 90.0).abs() < 1e-9);
    assert_eq!(badge, Some(('A', 90.0)));

    // 2. Auto-rotate disabled -> stays at 0° with no badge
    let (deg_off, badge_off) =
        resolve_effective_viewport_rotary(false, 0.0, false, Some(&op_idx90), Some(rot));
    assert!((deg_off - 0.0).abs() < 1e-9);
    assert_eq!(badge_off, None);

    // 3. Simulation playback active -> strict precedence over auto-rotate!
    let (deg_sim, badge_sim) =
        resolve_effective_viewport_rotary(true, 137.5, true, Some(&op_idx90), Some(rot));
    assert!((deg_sim - 137.5).abs() < 1e-9);
    assert_eq!(badge_sim, None);

    // 4. `emit_stock_visuals` rotates asymmetric raw Box stock in lockstep with `sim_rotary_deg = 90°`
    let stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
        DVec3::new(-45.0, -10.0, -25.0),
        DVec3::new(45.0, 10.0, 25.0),
    ));
    let mut rot_origin = rot;
    rot_origin.center_wcs = DVec3::ZERO;
    let hl90 = HighlightState {
        wcs_frame: RigidFrame3::IDENTITY,
        rotary: Some(rot_origin),
        sim_rotary_deg: 90.0,
        ..HighlightState::default()
    };
    let mut tris = Vec::new();
    let mut edges = Vec::new();
    emit_stock_visuals(
        &stock,
        &hl90.wcs_frame,
        hl90.stock_model_wcs_transform(),
        false,
        &mut tris,
        &mut edges,
    );
    assert_eq!(edges.len(), 12);
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut min_z = f32::INFINITY;
    let mut max_z = f32::NEG_INFINITY;
    for e in &edges {
        for p in [e.p0_mm, e.p1_mm] {
            min_y = min_y.min(p[1]);
            max_y = max_y.max(p[1]);
            min_z = min_z.min(p[2]);
            max_z = max_z.max(p[2]);
        }
    }
    assert!(
        (max_y - min_y - 50.0).abs() < 1e-3 && (max_z - min_z - 20.0).abs() < 1e-3,
        "Box stock rotated by 90° around X must swap Y (50 mm) and Z (20 mm) extents; got Y=[{min_y}, {max_y}], Z=[{min_z}, {max_z}]"
    );

    // 5. `world_ray_to_cad_model_space` keeps picking hits 100% aligned at 90°, 180°, 270°, and 45°
    let wcs_frame = RigidFrame3 {
        origin_mm: DVec3::new(12.0, -5.0, 7.0),
        x_axis: DVec3::X,
        y_axis: DVec3::Y,
        z_axis: DVec3::Z,
    };
    let sample_cad_pt = DVec3::new(18.0, 14.0, -9.0);
    for angle_deg in [45.0_f64, 90.0, 180.0, 270.0] {
        let hl = HighlightState {
            wcs_frame,
            rotary: Some(rot),
            sim_rotary_deg: angle_deg,
            ..HighlightState::default()
        };
        let displayed_world = hl.cad_world_transform().transform_point3(sample_cad_pt);
        // Shoot a ray directly from +Z above the displayed rotated point downward through it
        let ray_world =
            Ray3::new(displayed_world + DVec3::new(0.0, 0.0, 80.0), DVec3::NEG_Z).unwrap();
        let ray_cad = hl.world_ray_to_cad_model_space(&ray_world);
        let hit_on_ray = ray_cad.origin + ray_cad.dir * 80.0;
        assert!(
            hit_on_ray.distance(sample_cad_pt) < 1e-8,
            "picking ray at {angle_deg}° must map displayed point back onto exact unrotated CAD point (err = {:.3e} mm)",
            hit_on_ray.distance(sample_cad_pt)
        );
    }
}

#[test]
fn m88_select_xy_plane_x_edge_pick_mode_metadata() {
    let mode = ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 };
    let banner = mode
        .banner_text()
        .expect("SetupWcsXyPlaneXEdge must provide a viewport pick banner");
    assert!(banner.contains("+X Edge"));
    let (title, instr, done) = mode
        .guidance_info()
        .expect("SetupWcsXyPlaneXEdge must provide guidance HUD info");
    assert!(title.contains("+X Edge"));
    assert!(instr.contains("edge"));
    assert!(!done);
}

#[test]
fn m95_measure_and_reach_hud_cards_render_plain_ascii_across_themes() {
    use chip_cad::{FaceId, MeasureSnapTarget};
    use chip_cam::ReachAnalysisResult;
    use chip_math::DisplayUnit;

    use crate::{
        panels::command_palette::CommandId,
        theme::{AppTheme, apply_theme},
        viewport::{draw_measure_readout_card, draw_reach_legend_overlay},
    };

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_for_test(&ctx);
    assert!(!app.highlight.show_reach_heatmap);
    app.execute_palette_command(CommandId::ToggleReachHeatmap, &ctx);
    assert!(app.highlight.show_reach_heatmap);

    app.selection
        .measure_state
        .on_click_target(MeasureSnapTarget::BRepPlanarFace {
            face_id: FaceId(2),
            point_wcs: DVec3::new(10.0, 10.0, -12.5),
            normal_wcs: DVec3::Z,
            z_wcs: -12.5,
            area_mm2: 200.0,
        });
    let sample_reach = ReachAnalysisResult {
        tool_name: "6mm Flat".to_string(),
        tool_diameter_mm: 6.0,
        tool_flute_length_mm: 12.0,
        tool_effective_reach_mm: 12.0,
        tool_stickout_length_mm: 15.0,
        min_internal_radius_mm: Some(2.0),
        has_sharp_internal_corners: false,
        max_feature_depth_mm: 18.0,
        amber_count: 2,
        crimson_count: 1,
        tight_corner_count: 1,
        narrow_slot_count: 0,
        flute_exceeded_count: 1,
        stickout_exceeded_count: 1,
        highlight_faces: Vec::new(),
        highlight_edges: Vec::new(),
    };

    for theme in [AppTheme::Dark, AppTheme::Light] {
        apply_theme(&ctx, theme);
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 640.0));
        let mut frame_out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| {
                let _ = draw_measure_readout_card(
                    ui,
                    rect,
                    &app.selection.measure_state,
                    DisplayUnit::Millimeter,
                    Some("Pocket 1"),
                );
                draw_reach_legend_overlay(
                    ui,
                    rect,
                    Some(&sample_reach),
                    false,
                    DisplayUnit::Millimeter,
                );
            },
        );
        frame_out.textures_delta.clear();
        for cs in &frame_out.shapes {
            if let egui::Shape::Text(ts) = &cs.shape {
                assert!(
                    ts.galley.text().is_ascii(),
                    "measure/reach HUD text must be plain ASCII, found: {:?}",
                    ts.galley.text()
                );
            }
        }
    }
}

#[test]
fn active_sim_with_hidden_remaining_stock_suppresses_translucent_setup_stock_shell() {
    use crate::camera::CadCamera;
    use crate::viewport::gizmos::build_edge_and_scene_instances;

    let stock = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
        DVec3::new(-40.0, -20.0, -20.0),
        DVec3::new(40.0, 20.0, 20.0),
    ));
    let cam = CadCamera::default();

    let hl_sim_hidden_stock = HighlightState {
        stock: Some(stock),
        show_stock: true,
        sim_active: true,
        sim_stock_source: None,
        sim_rotary_deg: 90.0,
        ..HighlightState::default()
    };
    let mut sim_overlay_tris = Vec::new();
    let _ = build_edge_and_scene_instances(None, &hl_sim_hidden_stock, &cam, &mut sim_overlay_tris);
    assert!(
        sim_overlay_tris.is_empty(),
        "translucent setup raw stock shell must stay hidden while Show Simulation is active even when Remaining Stock is unchecked"
    );

    let hl_sim_off = HighlightState {
        sim_active: false,
        sim_rotary_deg: 0.0,
        ..hl_sim_hidden_stock
    };
    let mut authoring_overlay_tris = Vec::new();
    let _ = build_edge_and_scene_instances(None, &hl_sim_off, &cam, &mut authoring_overlay_tris);
    assert!(
        !authoring_overlay_tris.is_empty(),
        "translucent setup raw stock shell must reappear when Show Simulation is unchecked"
    );
}

#[test]
fn m130_emit_stock_visuals_emits_oriented_obb_corners_and_tilted_cylinder_rings() {
    use chip_cam::{StockAxis, StockTransform};
    use chip_math::DMat4;

    // 1. 30-deg Z-rotated & translated Box stock
    let base_box = ResolvedStockGeometry::axis_aligned_box(Aabb3::new(
        DVec3::new(-40.0, -20.0, -10.0),
        DVec3::new(40.0, 20.0, 10.0),
    ));
    let xf = StockTransform::with_euler_deg([0.0, 0.0, 30.0], [5.0, -3.0, 2.0]);
    let rot_box = base_box.apply_stock_transform(xf);
    let expected_corners = rot_box.corners_wcs();

    let mut tris = Vec::new();
    let mut edges = Vec::new();
    emit_stock_visuals(
        &rot_box,
        &RigidFrame3::IDENTITY,
        DMat4::IDENTITY,
        false,
        &mut tris,
        &mut edges,
    );
    assert_eq!(edges.len(), 12, "OBB wireframe must emit 12 edges");
    assert_eq!(
        tris.len(),
        36,
        "OBB translucent shell must emit 6 quads = 36 vertices"
    );

    for corner in expected_corners {
        let matched = edges.iter().any(|e| {
            let p0 = DVec3::new(
                f64::from(e.p0_mm[0]),
                f64::from(e.p0_mm[1]),
                f64::from(e.p0_mm[2]),
            );
            let p1 = DVec3::new(
                f64::from(e.p1_mm[0]),
                f64::from(e.p1_mm[1]),
                f64::from(e.p1_mm[2]),
            );
            p0.distance(corner) < 1e-3 || p1.distance(corner) < 1e-3
        });
        assert!(
            matched,
            "oriented OBB wireframe missing expected rotated corner {corner:?}"
        );
    }

    // 2. Tilted Cylinder stock emits rings strictly lying at radius R around the tilted axis
    let base_cyl =
        ResolvedStockGeometry::axis_aligned_cylinder(StockAxis::Z, DVec3::ZERO, 15.0, -25.0, 25.0);
    let cyl_xf = StockTransform::with_euler_deg([25.0, 15.0, 0.0], [3.0, -2.0, 1.0]);
    let tilted_cyl = base_cyl.apply_stock_transform(cyl_xf);
    let (cyl_center, cyl_u) = match tilted_cyl {
        ResolvedStockGeometry::Cylinder {
            center_wcs,
            axis_dir_wcs,
            ..
        } => (center_wcs, axis_dir_wcs),
        _ => panic!("expected cylinder"),
    };

    let mut cyl_tris = Vec::new();
    let mut cyl_edges = Vec::new();
    emit_stock_visuals(
        &tilted_cyl,
        &RigidFrame3::IDENTITY,
        DMat4::IDENTITY,
        true,
        &mut cyl_tris,
        &mut cyl_edges,
    );
    assert!(!cyl_edges.is_empty());
    for e in &cyl_edges {
        for pt in [e.p0_mm, e.p1_mm] {
            let p = DVec3::new(f64::from(pt[0]), f64::from(pt[1]), f64::from(pt[2]));
            let rel = p - cyl_center;
            let axial = rel.dot(cyl_u);
            let radial = (rel - cyl_u * axial).length();
            assert!(
                (axial.abs() - 25.0).abs() < 1e-2,
                "axial {axial} should be ±25"
            );
            assert!((radial - 15.0).abs() < 1e-2, "radial {radial} should be 15");
        }
    }
}

#[test]
fn m130_set_setup_stock_transform_headless_updates_and_undoes_cleanly() {
    use chip_cam::StockTransform;

    let ctx = egui::Context::default();
    let mut app = crate::app::ChipCutterApp::new_headless_for_test(&ctx);
    let xf = StockTransform::with_euler_deg([10.0, 5.0, 30.0], [4.0, -2.0, 1.0]);
    app.set_setup_stock_transform_headless(0, xf).unwrap();
    assert_eq!(app.project.setups[0].stock_transform, xf);
    assert!(app.undo_headless());
    assert_eq!(
        app.project.setups[0].stock_transform,
        StockTransform::IDENTITY
    );
}

#[test]
fn m131_viewport_face_and_edge_picking_for_setup_model_and_stock_pose_with_undo() {
    use chip_cam::{Setup, SetupModelTransform, StockTransform, WorkOffsetSlot};
    use chip_fixtures::sample_machined_plate_step;
    use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

    use crate::panels::AlignEdgeTarget;

    let ctx = egui::Context::default();
    let mut app = crate::app::ChipCutterApp::new_headless_for_test(&ctx);
    let tmp = create_private_temp_extract_dir("m131_vp_pick").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let step_path = tmp.join("plate.step");
    std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();
    app.import_step_headless(&step_path).unwrap();
    app.project
        .setups
        .push(Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55));

    // 1. Setup Model face pick (Lay Flat on +X face -> rotates +X to -Z and drops bottom to Z=0)
    app.selection.pick_mode = ViewportPickMode::PickSetupLayFlatFace { setup_idx: 0 };
    app.apply_setup_lay_flat_face_normal(0, DVec3::X);
    assert_eq!(app.selection.pick_mode, ViewportPickMode::InspectEntity);
    let posed_n = app.project.setups[0]
        .model_transform
        .transform_dir(DVec3::X)
        .normalize();
    assert!(
        posed_n.dot(DVec3::NEG_Z) > 1.0 - 1e-6,
        "picked +X face must map to -Z, got {posed_n:?}"
    );
    assert_eq!(
        app.project.setups[1].model_transform,
        SetupModelTransform::IDENTITY
    );
    assert!(app.undo_headless());
    assert_eq!(
        app.project.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );

    // 2. Setup Model edge pick (Align +Y edge -> +X via pure Z yaw)
    app.selection.pick_mode = ViewportPickMode::PickSetupAlignEdge {
        setup_idx: 0,
        target_axis: AlignEdgeTarget::PosX,
    };
    app.apply_setup_align_edge_dir(0, DVec3::Y, AlignEdgeTarget::PosX);
    assert_eq!(app.selection.pick_mode, ViewportPickMode::InspectEntity);
    let aligned_e = app.project.setups[0]
        .model_transform
        .transform_dir(DVec3::Y)
        .normalize();
    assert!(
        aligned_e.dot(DVec3::X) > 1.0 - 1e-6,
        "picked +Y edge must align with +X, got {aligned_e:?}"
    );
    let preserved_z = app.project.setups[0]
        .model_transform
        .transform_dir(DVec3::Z)
        .normalize();
    assert!(preserved_z.dot(DVec3::Z) > 1.0 - 1e-6);
    assert!(app.undo_headless());
    assert_eq!(
        app.project.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );

    // 3. Setup Stock face pick (Align stock +Z to tilted normal) + edge pick (clock stock +X)
    let tilted_normal = DVec3::new(0.0, 0.25, 1.0).normalize();
    app.selection.pick_mode = ViewportPickMode::PickStockAlignFace { setup_idx: 0 };
    app.apply_stock_align_face_normal(0, tilted_normal);
    assert_eq!(app.selection.pick_mode, ViewportPickMode::InspectEntity);
    assert!(app.project.setups[0].stock_transform.has_xy_tilt());
    let stock_z = app.project.setups[0].stock_transform.rotation_matrix() * DVec3::Z;
    assert!(
        stock_z.dot(tilted_normal) > 1.0 - 1e-6,
        "stock +Z must align to clicked face normal, got {stock_z:?}"
    );

    app.selection.pick_mode = ViewportPickMode::PickStockAlignEdge {
        setup_idx: 0,
        target_axis: AlignEdgeTarget::PosX,
    };
    app.apply_stock_align_edge_dir(0, DVec3::Y, AlignEdgeTarget::PosX);
    assert_eq!(app.selection.pick_mode, ViewportPickMode::InspectEntity);
    let stock_z_after = app.project.setups[0].stock_transform.rotation_matrix() * DVec3::Z;
    assert!(
        stock_z_after.dot(tilted_normal) > 1.0 - 1e-6,
        "clocking stock +X must preserve tilted stock +Z normal"
    );
    assert!(app.undo_headless());
    assert!(app.undo_headless());
    assert_eq!(
        app.project.setups[0].stock_transform,
        StockTransform::IDENTITY
    );
}

#[test]
fn gizmo_release_marks_setup_and_carryover_dependents_dirty() {
    use chip_cam::{
        Operation, OperationKind, OperationStatus, Setup, SetupModelTransform, WorkOffsetSlot,
    };
    use chip_fixtures::sample_machined_plate_step;
    use chip_math::Ray3;
    use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

    use crate::{
        GizmoHandle,
        viewport::gizmos::{PartGizmoDrag, PartGizmoMode},
    };

    let ctx = egui::Context::default();
    let mut app = crate::app::ChipCutterApp::new_headless_for_test(&ctx);
    let tmp = create_private_temp_extract_dir("gizmo_carryover_dirty").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let step_path = tmp.join("plate.step");
    std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();
    app.import_step_headless(&step_path).unwrap();

    let mut op1 = Operation::new("op_1", "Face 1", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    app.project.setups[0].operations.push(op1);

    let mut setup2 = Setup::new("setup_2", "Setup 2 (Carryover)", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some(app.project.setups[0].id.clone());
    let mut op2 = Operation::new("op_2", "Face 2", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op2);
    app.project.setups.push(setup2);

    let mut setup3 = Setup::new("setup_3", "Setup 3 (Independent)", WorkOffsetSlot::G56);
    let mut op3 = Operation::new("op_3", "Face 3", OperationKind::Facing);
    op3.runtime_status = OperationStatus::Clean;
    setup3.operations.push(op3);
    app.project.setups.push(setup3);

    app.selection.part_gizmo.enabled = true;
    app.selection.part_gizmo.mode = PartGizmoMode::Translate;
    assert!(app.ensure_gizmo_part_selected());
    let (sel_key, start_pose, _) = app.active_gizmo_part_context().expect("gizmo part ctx");
    let moved_pose = SetupModelTransform::with_euler_deg(
        start_pose.rotate_deg,
        [
            start_pose.translate_mm[0] + 15.0,
            start_pose.translate_mm[1],
            start_pose.translate_mm[2],
        ],
    );
    app.selection.part_gizmo.active_drag = Some(PartGizmoDrag {
        setup_idx: 0,
        part_key: sel_key,
        handle: GizmoHandle::TranslateX,
        pivot_world: DVec3::ZERO,
        start_pose,
        start_ray: Ray3 {
            origin: DVec3::new(0.0, 0.0, 200.0),
            dir: DVec3::NEG_Z,
        },
        current_pose: moved_pose,
        drag_angle_deg: 0.0,
    });

    // Warm up one frame so the viewport response rect is registered, then release the pointer.
    let ptr = egui::pos2(200.0, 200.0);
    let mut run_vp = |events: Vec<egui::Event>| {
        let mut handled = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(640.0, 480.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let avail = ui.available_rect_before_wrap();
                    let resp = ui.allocate_rect(avail, egui::Sense::click_and_drag());
                    handled = app.handle_part_gizmo_viewport_interaction(ui, &resp, avail);
                });
            },
        );
        out.textures_delta.clear();
        handled
    };
    let _ = run_vp(vec![egui::Event::PointerMoved(ptr)]);
    let handled = run_vp(vec![
        egui::Event::PointerMoved(ptr),
        egui::Event::PointerButton {
            pos: ptr,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    assert!(handled, "active gizmo drag release must be handled");

    assert!(app.selection.part_gizmo.active_drag.is_none());
    assert_eq!(
        app.project.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "dragged Setup 1 operation must be marked Dirty"
    );
    assert_eq!(
        app.project.setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "downstream carryover Setup 2 operation must be marked Dirty on gizmo release"
    );
    assert_eq!(
        app.project.setups[2].operations[0].runtime_status,
        OperationStatus::Clean,
        "unrelated Setup 3 operation must remain Clean"
    );
}

#[test]
fn gizmo_rotation_drag_keeps_bottom_center_visual_pivot_anchored() {
    use chip_fixtures::sample_machined_plate_step;
    use chip_math::Ray3;
    use chip_project::{TempExtractGuard, create_private_temp_extract_dir};

    use crate::{
        GizmoHandle,
        panels::setup_inspector::part_placements_card::transform_aabb,
        viewport::gizmos::{
            PartGizmoDrag, PartGizmoMode, PartGizmoPivotMode, compute_gizmo_pivot_world,
        },
    };

    let ctx = egui::Context::default();
    let mut app = crate::app::ChipCutterApp::new_headless_for_test(&ctx);
    let tmp = create_private_temp_extract_dir("gizmo_rot_pivot").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());
    let step_path = tmp.join("plate.step");
    std::fs::write(&step_path, sample_machined_plate_step().unwrap()).unwrap();
    app.import_step_headless(&step_path).unwrap();

    app.selection.part_gizmo.enabled = true;
    app.selection.part_gizmo.mode = PartGizmoMode::Rotate;
    app.selection.part_gizmo.pivot_mode = PartGizmoPivotMode::BottomCenter;
    assert!(app.ensure_gizmo_part_selected());
    app.sync_viewport_scene_state();

    let pivot0 = app
        .highlight
        .part_transform_gizmo
        .as_ref()
        .expect("gizmo visual must be active")
        .pivot_world;
    let (sel_key, start_pose, local_aabb) = app.active_gizmo_part_context().expect("gizmo ctx");
    let rot_pose = start_pose
        .rotated_axis_angle_deg(DVec3::X, 45.0, pivot0)
        .expect("rotate around bottom-center pivot");

    // Sanity check: recomputing BottomCenter from the rotated AABB would jump away from pivot0.
    let rotated_aabb = transform_aabb(&local_aabb, &rot_pose);
    let recomputed_bottom =
        compute_gizmo_pivot_world(PartGizmoPivotMode::BottomCenter, &rotated_aabb, &rot_pose);
    assert!(
        (recomputed_bottom - pivot0).length() > 1.0,
        "rotated AABB BottomCenter should differ from fixed drag pivot"
    );

    app.selection.part_gizmo.active_drag = Some(PartGizmoDrag {
        setup_idx: 0,
        part_key: sel_key,
        handle: GizmoHandle::RotateX,
        pivot_world: pivot0,
        start_pose,
        start_ray: Ray3 {
            origin: DVec3::new(200.0, 0.0, 0.0),
            dir: DVec3::NEG_X,
        },
        current_pose: rot_pose,
        drag_angle_deg: 45.0,
    });
    app.sync_viewport_scene_state();

    let visual_pivot = app
        .highlight
        .part_transform_gizmo
        .as_ref()
        .expect("gizmo visual during rotation drag")
        .pivot_world;
    assert!(
        (visual_pivot - pivot0).length() < 1e-9,
        "visual gizmo must stay anchored at drag.pivot_world ({pivot0:?}) during rotation, got {visual_pivot:?}"
    );
}
