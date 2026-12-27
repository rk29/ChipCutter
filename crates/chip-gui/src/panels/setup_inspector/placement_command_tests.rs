#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Focused GUI command-adoption tests for Part Placements, Model Pose, Arrange/Align,
//! Parametric Patterns, 2D Sheet Nesting, and Legacy Pose Migration (`D5`).

use std::{collections::BTreeMap, sync::Arc};

use chip_cad::{
    BodyId, CadDocument, CadKernel as _, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
    ModelTransform, MonstertruckKernel, PartKey, TriangleMeshBody,
};
use chip_cam::{
    GrainDirectionRule, MirrorPlane, Operation, OperationKind, OperationStatus, PartPatternSpec,
    PartSelector, Setup, SetupModelTransform, SheetNestSpec, WorkOffsetSlot,
};
use chip_fixtures::sample_machined_plate_step;
use chip_math::{Aabb3, DVec3, Ray3};
use chip_project::{
    ArrangePartsOptions, ModelEntry, ModelRole, PartAlignMode, ProjectCommand, ProjectDocument,
    ProjectSession, QueryContext, ToolpathCache, ZGroundMode,
};

use crate::{
    GizmoHandle,
    app::ChipCutterApp,
    panels::{
        SetupTab, ViewportPickMode,
        setup_inspector::{
            FixtureSafetySummary, GuiMirrorAxis, GuiPatternMode, SetupInspectorCtx,
            SetupMultiPartCtx, SetupNestingUiState, show_setup_inspector,
            tests::{click_at, find_text_center},
        },
    },
    viewport::gizmos::PartGizmoDrag,
};

fn make_box_doc(w: f64, d: f64, h: f64) -> CadDocument {
    let vertices_mm = vec![
        DVec3::new(0.0, 0.0, 0.0),
        DVec3::new(w, 0.0, 0.0),
        DVec3::new(w, d, 0.0),
        DVec3::new(0.0, d, 0.0),
        DVec3::new(0.0, 0.0, h),
        DVec3::new(w, 0.0, h),
        DVec3::new(w, d, h),
        DVec3::new(0.0, d, h),
    ];
    let tris = [
        [0, 1, 2],
        [0, 2, 3],
        [4, 5, 6],
        [4, 6, 7],
        [0, 1, 5],
        [0, 5, 4],
        [1, 2, 6],
        [1, 6, 5],
        [2, 3, 7],
        [2, 7, 6],
        [3, 0, 4],
        [3, 4, 7],
    ];
    let triangles = tris
        .into_iter()
        .map(|indices| {
            let a = vertices_mm[indices[0] as usize];
            let b = vertices_mm[indices[1] as usize];
            let c = vertices_mm[indices[2] as usize];
            MeshTriangle {
                indices,
                normal: (b - a).cross(c - a).normalize_or_zero(),
                aabb: Aabb3::from_points([a, b, c]),
            }
        })
        .collect();
    let mesh = TriangleMeshBody {
        id: BodyId(0),
        name: "Box".to_string(),
        format: MeshFormat::StlAscii,
        detected_unit: Some(MeshUnitKind::Millimeter),
        applied_unit: MeshUnitKind::Millimeter,
        vertices_mm,
        triangles,
        aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(w, d, h)),
        diagnostics: MeshDiagnostics {
            raw_triangle_count: 12,
            valid_triangle_count: 12,
            degenerate_triangles_removed: 0,
            welded_vertex_count: 8,
            open_boundary_edges: 0,
            non_manifold_edges: 0,
            is_watertight: true,
            signed_volume_mm3: w * d * h,
        },
    };
    CadDocument::from_mesh("box".to_string(), mesh)
}

fn make_multi_part_carryover_doc() -> (ProjectDocument, BTreeMap<String, Arc<CadDocument>>) {
    let mut proj = ProjectDocument::new("D5 Placement Command Test");
    proj.models.push(ModelEntry {
        id: "part_a".to_string(),
        path: "part_a.stl".to_string(),
        sha256: String::new(),
        role: ModelRole::Part,
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    });
    proj.models.push(ModelEntry {
        id: "part_b".to_string(),
        path: "part_b.stl".to_string(),
        sha256: String::new(),
        role: ModelRole::Part,
        unit_override: None,
        transform: ModelTransform::IDENTITY,
    });
    let mut op1 = Operation::new("op_1", "Rough S1", OperationKind::Pocket2D);
    op1.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations = vec![op1];

    let mut setup2 = Setup::new("setup_2", "Setup 2 (Carryover)", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op_2", "Finish S2", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations = vec![op2];
    proj.setups.push(setup2);

    let mut part_cads = BTreeMap::new();
    part_cads.insert(
        "part_a".to_string(),
        Arc::new(make_box_doc(30.0, 20.0, 10.0)),
    );
    part_cads.insert(
        "part_b".to_string(),
        Arc::new(make_box_doc(24.0, 16.0, 8.0)),
    );
    (proj, part_cads)
}

#[test]
fn setup_inspector_mirrored_part_placement_dirties_carryover_and_undoes() {
    let (proj, part_cads) = make_multi_part_carryover_doc();
    let mut session = ProjectSession::new(proj);
    let ctx = egui::Context::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut sel_part = Some(PartKey {
        model_id: "part_a".to_string(),
        body_index: None,
        instance_id: None,
    });
    let mut gizmo = crate::viewport::gizmos::PartTransformGizmoState::default();
    let mut nesting_ui = SetupNestingUiState::default();

    let mut step = |session: &mut ProjectSession, events: Vec<egui::Event>| {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_m = None;
        let mut imp_f = false;
        let mut fj = false;
        let mut fp = false;
        let mut sj = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 2400.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session: session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc: None,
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
                            machine_changed: &mut m_ch,
                            switch_machine_id: &mut sw_m,
                            import_fixture_requested: &mut imp_f,
                            open_flip_jig_wizard: &mut fj,
                            open_fixture_plate_wizard: &mut fp,
                            open_soft_jaw_wizard: &mut sj,
                            multi_part: Some(SetupMultiPartCtx {
                                part_cads: &part_cads,
                                selected_setup_part: &mut sel_part,
                                part_gizmo: &mut gizmo,
                                nesting_ui: Some(&mut nesting_ui),
                            }),
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    };

    let _ = step(&mut session, Vec::new());
    let shapes = step(&mut session, Vec::new());
    let mx_pt = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Mirror X"))
        .expect("Mirror X checkbox must render for selected part");
    let _ = step(&mut session, click_at(mx_pt));

    let pl_a = session.doc().setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == "part_a")
        .expect("part_a placement must be materialized");
    assert!(
        pl_a.mirror_x,
        "Mirror X must toggle on via SetSetupPartPlacement"
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "carryover Setup 2 must be marked Dirty on part placement edit"
    );

    assert!(session.undo().is_some());
    assert!(session.doc().setups[0].part_placements.is_empty());
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn atomic_mirror_xy_pattern_and_clear_patterns_sheet_nest_parity_via_setup_inspector() {
    let (proj, part_cads) = make_multi_part_carryover_doc();
    let mut session = ProjectSession::new(proj);
    let ctx = egui::Context::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut sel_part = None;
    let mut gizmo = crate::viewport::gizmos::PartTransformGizmoState::default();
    let mut nesting_ui = SetupNestingUiState::default();
    {
        let form = nesting_ui.for_setup_mut("setup_1");
        form.pattern_mode = GuiPatternMode::Mirror;
        form.mirror_axis = GuiMirrorAxis::XY;
        form.mirror_offset_mm = 5.0;
        form.mirror_keep_original = true;
    }

    let mut run_frame = |session: &mut ProjectSession, events: Vec<egui::Event>| {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_m = None;
        let mut imp_f = false;
        let mut fj = false;
        let mut fp = false;
        let mut sj = false;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 2800.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session: session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc: None,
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
                            machine_changed: &mut m_ch,
                            switch_machine_id: &mut sw_m,
                            import_fixture_requested: &mut imp_f,
                            open_flip_jig_wizard: &mut fj,
                            open_fixture_plate_wizard: &mut fp,
                            open_soft_jaw_wizard: &mut sj,
                            multi_part: Some(SetupMultiPartCtx {
                                part_cads: &part_cads,
                                selected_setup_part: &mut sel_part,
                                part_gizmo: &mut gizmo,
                                nesting_ui: Some(&mut nesting_ui),
                            }),
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        out.shapes
    };

    // Expand Patterns & Sheet Nesting card if collapsed, then click Apply Pattern
    let _ = run_frame(&mut session, Vec::new());
    let shapes = run_frame(&mut session, Vec::new());
    let apply_pt = if let Some(pt) = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Apply Pattern"))
    {
        pt
    } else {
        let hdr = shapes
            .iter()
            .find_map(|cs| find_text_center(&cs.shape, "Patterns & 2D Sheet Nesting"))
            .expect("Patterns & 2D Sheet Nesting header must render");
        let _ = run_frame(&mut session, click_at(hdr));
        let s2 = run_frame(&mut session, Vec::new());
        s2.iter()
            .find_map(|cs| find_text_center(&cs.shape, "Apply Pattern"))
            .expect("Apply Pattern button must render after expanding card")
    };

    let _ = run_frame(&mut session, click_at(apply_pt));
    assert_eq!(
        session.doc().setups[0].part_patterns.len(),
        3,
        "4-quadrant MirrorXY must apply 3 mirror pattern specs atomically"
    );
    assert_eq!(
        session.undo_len(),
        1,
        "4-quadrant MirrorXY must record exactly 1 atomic Undo snapshot"
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Single Undo completely restores original empty patterns & placements
    assert!(session.undo().is_some());
    assert!(session.doc().setups[0].part_patterns.is_empty());
    assert!(session.doc().setups[0].part_placements.is_empty());
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Nest sheet via command, then Clear Pattern clears both patterns & sheet_nest
    let owned_cads: BTreeMap<String, CadDocument> = part_cads
        .iter()
        .map(|(k, v)| (k.clone(), (**v).clone()))
        .collect();
    let qctx = QueryContext::empty().with_cad_docs(&owned_cads);
    let spec = SheetNestSpec {
        sheet_width_mm: 200.0,
        sheet_height_mm: 200.0,
        border_margin_mm: 5.0,
        part_spacing_mm: 5.0,
        tool_diameter_mm: None,
        grain_rule: GrainDirectionRule::Orthogonal90,
        allow_mirror: false,
        sync_stock: true,
        quantities: Vec::new(),
    };
    session
        .execute_with_context(
            ProjectCommand::NestSetupSheet {
                setup_idx: 0,
                spec: Box::new(spec),
            },
            &qctx,
        )
        .expect("NestSetupSheet must succeed");
    assert!(session.doc().setups[0].sheet_nest.is_some());

    let shapes = run_frame(&mut session, Vec::new());
    let clear_pt = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Clear Pattern"))
        .expect("Clear Pattern button must render");
    let _ = run_frame(&mut session, click_at(clear_pt));
    assert!(session.doc().setups[0].part_patterns.is_empty());
    assert!(
        session.doc().setups[0].sheet_nest.is_none(),
        "Clear Pattern must clear setup.sheet_nest via RemovePartPattern {{ clear_sheet_nest: true }}"
    );
}

#[test]
fn headless_arrange_align_pattern_nest_errors_record_zero_phantom_undo_entries() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let (proj, part_cads) = make_multi_part_carryover_doc();
    let primary_doc = Arc::clone(part_cads.get("part_a").unwrap());
    app.install_headless_scene(proj, primary_doc, 1, ToolpathCache::new(16), 0);
    let undo_before = app.undo_len();

    // 1. Invalid setup_idx or NaN gap on arrange_setup_parts_headless -> Err & 0 Undo
    let bad_arrange = app.arrange_setup_parts_headless(
        0,
        &ArrangePartsOptions::linear_x(f64::NAN, ZGroundMode::Zero),
    );
    assert!(bad_arrange.is_err());
    assert_eq!(app.undo_len(), undo_before);

    // 2. Unknown selector on align_setup_parts_headless -> Err & 0 Undo
    let bad_align = app.align_setup_parts_headless(
        0,
        PartAlignMode::Bottoms,
        &["nonexistent_part".to_string()],
        None,
    );
    assert!(bad_align.is_err());
    assert_eq!(app.undo_len(), undo_before);

    // 3. Invalid mirror source on apply_part_pattern_headless -> Err & 0 Undo
    let bad_pattern = app.apply_part_pattern_headless(
        0,
        PartPatternSpec::Mirror {
            pattern_id: "bad_mirror".to_string(),
            source: PartSelector::whole_model("missing_model"),
            plane: MirrorPlane::Yz,
            offset_mm: 5.0,
            keep_original: true,
        },
    );
    assert!(bad_pattern.is_err());
    assert_eq!(app.undo_len(), undo_before);

    // 4. Non-positive sheet dimensions on nest_setup_sheet_headless -> Err & 0 Undo
    let bad_nest = app.nest_setup_sheet_headless(
        0,
        &SheetNestSpec {
            sheet_width_mm: 0.0,
            sheet_height_mm: 100.0,
            border_margin_mm: 2.0,
            part_spacing_mm: 2.0,
            tool_diameter_mm: None,
            grain_rule: GrainDirectionRule::Orthogonal90,
            allow_mirror: false,
            sync_stock: true,
            quantities: Vec::new(),
        },
    );
    assert!(bad_nest.is_err());
    assert_eq!(app.undo_len(), undo_before);

    // 5. Unknown part on set_setup_part_pose_headless -> Err & 0 Undo
    let bad_pose = app.set_setup_part_pose_headless(
        0,
        "does_not_exist",
        None,
        Some(true),
        Some(SetupModelTransform::IDENTITY),
    );
    assert!(bad_pose.is_err());
    assert_eq!(app.undo_len(), undo_before);
}

#[test]
fn gizmo_commit_via_viewport_sync_and_legacy_model_pose_migration_undo_cleanly() {
    // 1. Viewport gizmo drag commit routes through SetSetupPartPlacement with carryover dirtying + Undo
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let (proj, part_cads) = make_multi_part_carryover_doc();
    let primary_doc = Arc::clone(part_cads.get("part_a").unwrap());
    app.install_headless_scene(proj, primary_doc, 1, ToolpathCache::new(16), 0);

    app.part_gizmo_state_mut().enabled = true;
    app.part_gizmo_state_mut().mode = crate::viewport::gizmos::PartGizmoMode::Translate;
    assert!(app.ensure_gizmo_part_selected());
    let gizmo = app.active_gizmo_part_context().expect("gizmo part ctx");
    let sel_key = gizmo.placement.part_key();
    let start_pose = gizmo.placement.transform;
    let moved_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 0.0], [18.5, 0.0, 0.0]);
    app.part_gizmo_state_mut().active_drag = Some(PartGizmoDrag {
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
    assert!(run_vp(vec![
        egui::Event::PointerMoved(ptr),
        egui::Event::PointerButton {
            pos: ptr,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]));
    assert!(app.part_gizmo_state().active_drag.is_none());
    let pl_a = app.project().setups[0]
        .part_placements
        .iter()
        .find(|p| p.model_id == "part_a")
        .expect("gizmo commit must populate part_a placement");
    assert!((pl_a.transform.translate_mm[0] - 18.5).abs() < 1e-6);
    assert_eq!(
        app.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "gizmo commit must mark carryover Setup 2 Dirty"
    );
    assert!(app.undo_headless());
    assert_eq!(
        app.project().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 2. MigrateLegacyModelPose via ProjectSession & Undo
    let step = sample_machined_plate_step().unwrap();
    let _doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut leg_proj = ProjectDocument::new("Legacy Pose Migrate");
    leg_proj.models.push(ModelEntry {
        id: "primary".to_string(),
        path: "plate.step".to_string(),
        sha256: String::new(),
        role: ModelRole::Part,
        unit_override: None,
        transform: ModelTransform {
            rotate_deg: [90.0, 0.0, 0.0],
            translate_mm: [10.0, -5.0, 2.0],
            ..ModelTransform::IDENTITY
        },
    });
    let mut op = Operation::new("op_leg", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    leg_proj.setups[0].operations = vec![op];
    let mut session = ProjectSession::new(leg_proj);

    session
        .execute(ProjectCommand::MigrateLegacyModelPose {
            setup_idx: 0,
            clear_only: false,
        })
        .expect("MigrateLegacyModelPose must succeed");
    assert_eq!(session.doc().models[0].transform.rotate_deg, [0.0; 3]);
    assert_eq!(session.doc().models[0].transform.translate_mm, [0.0; 3]);
    assert!(!session.doc().setups[0].model_transform.is_identity());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().models[0].transform.rotate_deg,
        [90.0, 0.0, 0.0]
    );
    assert_eq!(
        session.doc().setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
}
