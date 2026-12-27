#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use chip_cam::{
    ChamferTraceMode, ContourCompensation, GeometrySelectionItem, Operation, OperationKind,
    OperationStatus, RestMachiningMode, Setup, StrategyParams, WorkOffsetSlot,
};
use chip_math::{Aabb3, DVec3, DisplayUnit, EvalContext, ParamLength, Ray3};
use chip_project::{
    ProjectCommand, ProjectDocument, ProjectSession, SketchEntityInsert,
    create_private_temp_extract_dir,
};
use chip_sketch::{
    BUILTIN_DEJAVU_SANS_BOLD_TTF, FaceSketchOriginMode, SketchAnchor, SketchEntity,
    SketchEntityEntry, SketchFaceBinding, SketchFontSource, SketchLayer, SketchTextSpec,
    SketchTransform2D,
};
use chip_tools::default_starter_tool_library;

use super::{SketchInspectorAction, SketchInspectorCtx, show_sketch_inspector};
use crate::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus, SketchAuthorTool, ViewportPickMode,
        browser::{move_sketch_entity_to_slot, move_sketch_to_slot},
    },
    theme::{AppTheme, apply_theme},
};

struct CleanupDir(PathBuf);

impl CleanupDir {
    fn new(prefix: &str) -> Self {
        Self(create_private_temp_extract_dir(prefix).expect("create temp dir"))
    }
}

impl Drop for CleanupDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()))
            }
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

fn click_at(pt: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pt),
        egui::Event::PointerButton {
            pos: pt,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos: pt,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn sample_sketch_with_circle(id: &str, name: &str, cx: f64) -> SketchLayer {
    let mut sk = SketchLayer::new(id, name, "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "circle_1".to_string(),
        name: "Circle 1".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::new_circle(
            ParamLength::from_mm(cx),
            ParamLength::from_mm(0.0),
            ParamLength::from_mm(20.0),
        ),
    });
    sk.rebuild_regions(None);
    sk
}

#[test]
fn browser_and_sketch_inspector_crud_visibility_reorder_parity_and_unique_ids() {
    let mut session = ProjectSession::new(ProjectDocument::new("Sketch Parity Test"));
    session
        .execute(ProjectCommand::AddSketch {
            sketch: Box::new(sample_sketch_with_circle("sketch_1", "Sketch 1", 0.0)),
            initial_transform: None,
            undo_label: None,
        })
        .expect("add sketch 1");
    session
        .execute(ProjectCommand::AddSketch {
            sketch: Box::new(sample_sketch_with_circle("sketch_2", "Sketch 2", 30.0)),
            initial_transform: None,
            undo_label: None,
        })
        .expect("add sketch 2");

    // Reorder sketches via Browser drag_reorder API (routes through ReorderSketch with Undo)
    let mut focus = InspectorFocus::Sketch { sketch_idx: 0 };
    assert_eq!(move_sketch_to_slot(&mut session, 0, 2, &mut focus), Some(1));
    assert_eq!(session.doc().sketches[0].id, "sketch_2");
    assert_eq!(session.doc().sketches[1].id, "sketch_1");
    assert_eq!(focus, InspectorFocus::Sketch { sketch_idx: 1 });
    assert!(session.undo().is_some());
    assert_eq!(session.doc().sketches[0].id, "sketch_1");

    // Delete sketch 1, then add a new sketch with empty ID -> MUST NOT collide with existing `sketch_2`!
    session
        .execute(ProjectCommand::RemoveSketch { sketch_idx: 0 })
        .expect("remove sketch 1");
    session
        .execute(ProjectCommand::AddSketch {
            sketch: Box::new(SketchLayer::new(String::new(), "Sketch Fresh", "setup_1")),
            initial_transform: None,
            undo_label: None,
        })
        .expect("add fresh sketch");
    assert_ne!(
        session.doc().sketches[0].id,
        session.doc().sketches[1].id,
        "post-deletion AddSketch must never suffer len + 1 ID collision"
    );

    // Add 2 preset entities, reorder them via Browser move_sketch_entity_to_slot, then undo!
    session
        .execute(ProjectCommand::AddSketchEntity {
            sketch_idx: 0,
            entity: SketchEntityInsert::Preset {
                spec: 0,
                sub_layer: None,
            },
            undo_label: None,
        })
        .expect("add rect preset");
    let mut sel_ent = Some(1);
    assert_eq!(
        move_sketch_entity_to_slot(&mut session, 0, 1, 0, &mut sel_ent),
        Some(0)
    );
    assert_eq!(sel_ent, Some(0));
    assert!(session.undo().is_some());
    assert_eq!(session.doc().sketches[0].entities[0].id, "circle_1");
}

#[test]
fn create_quick_sketch_op_routes_through_add_operation_with_unique_ids_undo_and_rest_invalidation()
{
    let lib = default_starter_tool_library();
    let mut doc = ProjectDocument::new("Quick Sketch Op Test");
    for t in &lib.tools {
        doc.ensure_tool_embedded(t);
    }
    doc.sketches
        .push(sample_sketch_with_circle("sk_plate", "Plate Sketch", 0.0));

    // Pre-seed a clean op with ID `op_0_2` (which old `format!("op_{s_idx}_{n}")` would collide with!)
    // and a downstream Rest Machining op that must become Dirty.
    let mut existing = Operation::new("op_0_2", "Existing Pocket", OperationKind::Pocket2D);
    existing.runtime_status = OperationStatus::Clean;
    let mut rest_op = Operation::new("op_rest", "Downstream Rest", OperationKind::Pocket2D);
    rest_op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    rest_op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(existing);
    doc.setups[0].operations.push(rest_op);

    let mut session = ProjectSession::new(doc);
    let ctx = egui::Context::default();
    let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
    let mut sel_ent = Some(0);
    let mut snap = Some(1.0);
    let mut author_start = None;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut time = 1.0_f64;

    let mut run_frame = |session: &mut ProjectSession, events: Vec<egui::Event>| {
        time += 0.2;
        let mut action = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(520.0, 1500.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    action = show_sketch_inspector(
                        ui,
                        SketchInspectorCtx {
                            doc_session: session,
                            sketch_idx: 0,
                            active_setup_idx: 0,
                            selected_entity_idx: &mut sel_ent,
                            snap_grid_mm: &mut snap,
                            author_start_xy: &mut author_start,
                            pick_mode: &mut pick_mode,
                            eval_ctx: &eval_ctx,
                            has_cad_model: false,
                            project_file: None,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        (collect_text_rects(&out.shapes), action)
    };

    let (texts, _) = run_frame(&mut session, Vec::new());
    let trace_pt = texts
        .iter()
        .find(|(t, _)| t == "+ 1-Pass Trace")
        .expect("+ 1-Pass Trace button must render")
        .1
        .center();
    let (_, act) = run_frame(&mut session, click_at(trace_pt));
    assert!(matches!(
        act,
        Some(SketchInspectorAction::FocusOperation {
            setup_idx: 0,
            op_idx: 2
        })
    ));

    let ops = &session.doc().setups[0].operations;
    assert_eq!(ops.len(), 3);
    assert_ne!(
        ops[2].id, ops[0].id,
        "created op ID must be globally unique"
    );
    assert_ne!(
        ops[2].id, ops[1].id,
        "created op ID must be globally unique"
    );
    assert!(
        ops[2].tool_id.is_some(),
        "AddOperation must auto-assign a compatible embedded cutter"
    );
    assert_eq!(
        ops[2].selections,
        vec![GeometrySelectionItem::SketchEntity {
            sketch_id: "sk_plate".to_string(),
            entity_id: "circle_1".to_string(),
            reverse: false,
            side_flip: false,
        }]
    );
    match &ops[2].strategy {
        Some(StrategyParams::ChamferTrace(p)) => {
            assert_eq!(p.mode, ChamferTraceMode::CurveTrace);
            assert_eq!(p.trace_compensation, ContourCompensation::CenterOff);
            assert!((p.trace_axial_offset.value_mm - 0.3).abs() < 1e-6);
        }
        other => panic!("expected ChamferTrace params, got {other:?}"),
    }

    // Also test non-ChamferTrace quick op (+ 2D Pocket) routing through AddOperation + SetOperationSelections
    let pocket_pt = texts
        .iter()
        .find(|(t, _)| t == "+ 2D Pocket")
        .expect("+ 2D Pocket button must render")
        .1
        .center();
    let (_, act2) = run_frame(&mut session, click_at(pocket_pt));
    assert!(matches!(
        act2,
        Some(SketchInspectorAction::FocusOperation {
            setup_idx: 0,
            op_idx: 3
        })
    ));
    assert_eq!(session.doc().setups[0].operations.len(), 4);
    assert_eq!(session.doc().setups[0].operations[3].selections.len(), 1);

    // Undo cleanly reverts SetOperationSelections + AddOperation
    assert!(session.undo().is_some());
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].operations.len(), 3);
}

#[test]
fn set_sketch_visibility_headless_records_undo_while_keeping_clean_ops_clean() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let mut doc = ProjectDocument::new("Visibility Undo Test");
    doc.sketches
        .push(sample_sketch_with_circle("sk_vis", "Visible Sketch", 0.0));
    let mut op = Operation::new("op_1", "Sketch Pocket", OperationKind::Pocket2D);
    op.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_vis".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);

    let tab = app.ensure_active_tab_mut();
    tab.doc_session.replace_document(doc);
    let undo_before = app.undo_len();

    app.set_sketch_visibility_headless(0, false)
        .expect("hide sketch");
    assert!(!app.project().sketches[0].visible);
    assert_eq!(
        app.undo_len(),
        undo_before + 1,
        "set_sketch_visibility_headless must record atomic Undo"
    );
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Clean,
        "toggling sketch visibility must keep clean dependent ops Clean"
    );

    assert!(app.undo_headless());
    assert!(app.project().sketches[0].visible);
}

#[test]
fn face_rebind_and_viewport_place_text_dirty_ops_and_preserve_custom_fonts() {
    let tmp = CleanupDir::new("chipcutter_p57_m2_custom_font");
    let font_path = tmp.0.join("brand_custom.ttf");
    std::fs::write(&font_path, BUILTIN_DEJAVU_SANS_BOLD_TTF).expect("write temp font");

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let mut doc = ProjectDocument::new("Custom Font & Rebind Dirty Test");

    let mut sk = SketchLayer::new("sk_brand", "Brand Sketch", "setup_1");
    sk.entities.push(SketchEntityEntry {
        id: "txt_brand".to_string(),
        name: "Brand Text".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "CNC".to_string(),
            font: SketchFontSource::CustomFile {
                path: font_path.display().to_string(),
                sha256: String::new(),
                face_index: 0,
            },
            cap_height: ParamLength::from_mm(14.0),
            ..SketchTextSpec::default()
        }),
    });
    let fonts = doc.load_custom_fonts(None);
    sk.rebuild_regions((!fonts.is_empty()).then_some(&fonts));
    doc.sketches.push(sk);
    let initial_regions = {
        let fonts = doc.load_custom_fonts(None);
        doc.sketches[0].rebuild_regions((!fonts.is_empty()).then_some(&fonts));
        doc.sketches[0].regions.len()
    };
    assert!(
        initial_regions >= 3,
        "expected >= 3 custom TTF letter regions for 'CNC', got {initial_regions}"
    );

    // Dependent op + Rest op in Setup 1, plus carryover op in Setup 2.
    let mut op1 = Operation::new("op_engrave", "Engrave", OperationKind::VCarve);
    op1.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_brand".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op1.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest", OperationKind::Pocket2D);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op_rest.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op1);
    doc.setups[0].operations.push(op_rest);

    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op_carry = Operation::new("op_carry", "Carry", OperationKind::Contour2D);
    op_carry.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op_carry);
    doc.setups.push(setup2);

    let tab = app.ensure_active_tab_mut();
    tab.doc_session.replace_document(doc);

    // 1. 3D face rebind via UpdateSketchMetadata { anchor: Some(...) } must dirty dependent + Rest + carryover ops
    //    AND preserve custom-font lettering regions!
    let new_anchor = SketchAnchor::PlanarFace {
        setup_id: "setup_1".to_string(),
        face_binding: SketchFaceBinding {
            body_id: 0,
            last_face_index: 3,
            centroid_world_mm: DVec3::new(0.0, 0.0, 10.0),
            normal_world: DVec3::Z,
            area_mm2: 1000.0,
            aabb_mm: Aabb3::from_points([
                DVec3::new(-20.0, -20.0, 10.0),
                DVec3::new(20.0, 20.0, 10.0),
            ]),
        },
        origin_mode: FaceSketchOriginMode::FaceCentroid,
        x_axis_clock_deg: 0.0,
        z_offset: ParamLength::from_mm(0.0),
    };
    app.execute_project_command_with_context_headless(ProjectCommand::UpdateSketchMetadata {
        sketch_idx: 0,
        name: None,
        visible: None,
        cut_depth_default: None,
        anchor: Some(new_anchor),
        undo_label: Some("Attach Sketch to 3D Face".to_string()),
        undo_coalesce_key: None,
    })
    .expect("rebind sketch anchor");

    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "3D face rebind must dirty dependent op"
    );
    assert_eq!(
        app.project().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "3D face rebind must dirty downstream Rest op"
    );
    assert_eq!(
        app.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "3D face rebind must dirty Setup 2 carryover op"
    );
    assert!(
        app.project().sketches[0].regions.len() >= 3,
        "3D face rebind must preserve custom TTF font regions"
    );

    // Undo face rebind back to SetupXy (so ops return to Clean), then drive viewport PlaceText click!
    assert!(app.undo_headless());
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    let undo_before_text = app.undo_len();
    let ray = Ray3::new(DVec3::new(10.0, 15.0, 100.0), DVec3::NEG_Z).expect("valid ray");
    app.trigger_sketch_author_click_headless(
        0,
        SketchAuthorTool::PlaceText,
        ray,
        0.25,
        true,
        false,
    );

    assert_eq!(app.project().sketches[0].entities.len(), 2);
    assert_eq!(app.undo_len(), undo_before_text + 1);
    assert!(
        app.project().sketches[0].regions.len() >= 3,
        "viewport PlaceText must preserve existing custom TTF font regions"
    );
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "viewport PlaceText must dirty dependent op"
    );
    assert_eq!(
        app.project().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "viewport PlaceText must dirty downstream Rest op"
    );
    assert_eq!(
        app.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "viewport PlaceText must dirty Setup 2 carryover op"
    );
}

#[test]
fn transform_sketch_layer_rejects_zero_scale_with_zero_undo_and_zero_mutation() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let mut doc = ProjectDocument::new("Transform Rejection Test");
    doc.sketches
        .push(sample_sketch_with_circle("sk_xf", "Transform Sketch", 10.0));
    let mut op = Operation::new("op_1", "Contour", OperationKind::Contour2D);
    op.selections.push(GeometrySelectionItem::SketchLayerAll {
        sketch_id: "sk_xf".to_string(),
        sub_layer: None,
        reverse: false,
        side_flip: false,
    });
    op.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(op);

    let tab = app.ensure_active_tab_mut();
    tab.doc_session.replace_document(doc);

    let before_bbox = app.sketch_bounding_box_mm_headless(0).unwrap();
    let undo_before = app.undo_len();

    let err = app
        .transform_sketch_layer_headless(0, SketchTransform2D::uniform_scale(0.0))
        .expect_err("zero scale must be rejected");
    assert!(!err.is_empty());
    assert_eq!(
        app.undo_len(),
        undo_before,
        "rejected TransformSketchLayer must record zero Undo snapshots"
    );
    assert_eq!(
        app.sketch_bounding_box_mm_headless(0).unwrap(),
        before_bbox,
        "rejected TransformSketchLayer must leave sketch geometry unchanged"
    );
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Clean,
        "rejected TransformSketchLayer must leave clean dependent ops Clean"
    );
}

#[test]
fn sketch_inspector_10_frame_dark_and_light_layout_stability() {
    let forbidden = ['☑', '☐', '▾', '▸', '↳', '✓', '\u{FFFD}'];

    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut doc = ProjectDocument::new("Sketch Stability");
        doc.sketches.push(sample_sketch_with_circle(
            "sk_stab",
            "Stability Sketch",
            5.0,
        ));
        let mut session = ProjectSession::new(doc);
        let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
        let mut sel_ent = Some(0);
        let mut snap = Some(1.0);
        let mut author_start = None;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut settled: Option<egui::Vec2> = None;

        for frame in 0..10 {
            let mut win_rect = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 900.0),
                    )),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    if let Some(ir) = egui::Window::new("sketch_inspector_dark_light_stability")
                        .default_size([460.0, 720.0])
                        .show(ui.ctx(), |ui| {
                            let _ = show_sketch_inspector(
                                ui,
                                SketchInspectorCtx {
                                    doc_session: &mut session,
                                    sketch_idx: 0,
                                    active_setup_idx: 0,
                                    selected_entity_idx: &mut sel_ent,
                                    snap_grid_mm: &mut snap,
                                    author_start_xy: &mut author_start,
                                    pick_mode: &mut pick_mode,
                                    eval_ctx: &eval_ctx,
                                    has_cad_model: false,
                                    project_file: None,
                                },
                            );
                        })
                    {
                        win_rect = Some(ir.response.rect);
                    }
                },
            );
            out.textures_delta.clear();

            for (txt, _) in collect_text_rects(&out.shapes) {
                for ch in forbidden {
                    assert!(
                        !txt.contains(ch),
                        "forbidden glyph {ch:?} in SketchInspector ({theme:?}, frame {frame}): {txt:?}"
                    );
                }
            }
            if let Some(rect) = win_rect {
                let sz = rect.size();
                if frame >= 2 {
                    if let Some(prev) = settled {
                        assert!(
                            (sz.x - prev.x).abs() <= 1.0 && (sz.y - prev.y).abs() <= 1.0,
                            "SketchInspector ({theme:?}) drifted on frame {frame}: prev={prev:?}, cur={sz:?}"
                        );
                    } else {
                        settled = Some(sz);
                    }
                }
            }
        }
        assert!(settled.is_some());
    }
}
