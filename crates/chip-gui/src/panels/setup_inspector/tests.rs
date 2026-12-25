#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use chip_cad::{
    BodyId, CadDocument, EntitySignatureKind, GeometricSignature, SelectionBinding, SolidBody,
};
use chip_cam::{
    FixtureBody, HeightReference, Operation, OperationKind, OperationStatus, WcsAxisRef,
    WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode,
};
use chip_math::{Aabb3, DVec3, ParamLength};
use chip_project::{ProjectDocument, UndoHistory};

use crate::panels::{
    SetupTab, ViewportPickMode,
    setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
};

fn with_temp_session<R>(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    f: impl FnOnce(&mut chip_project::ProjectSession) -> R,
) -> R {
    let mut doc_session = chip_project::ProjectSession::from_parts(
        std::mem::replace(project, ProjectDocument::new("")),
        std::mem::take(history),
    );
    let out = f(&mut doc_session);
    let (s_doc, s_hist) = doc_session.legacy_doc_and_history_mut();
    std::mem::swap(project, s_doc);
    std::mem::swap(history, s_hist);
    out
}

fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
    fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    for cs in shapes {
        visit(&cs.shape, out);
    }
}

fn find_text_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(t) if t.galley.text() == needle => Some(t.pos + t.galley.size() * 0.5),
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
        _ => None,
    }
}

fn find_text_containing(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(t) if t.galley.text().contains(needle) => {
            Some(t.pos + t.galley.size() * 0.5)
        }
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_containing(s, needle)),
        _ => None,
    }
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

fn dummy_binding(kind: EntitySignatureKind, idx: u32) -> SelectionBinding {
    SelectionBinding {
        model_id: None,
        body_id: BodyId(0),
        last_index: idx,
        signature: GeometricSignature {
            kind,
            normal_or_axis: DVec3::Z,
            centroid_mm: DVec3::ZERO,
            characteristic_measure: 10.0,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(10.0, 10.0, 10.0)),
        },
    }
}

fn two_body_cad_doc() -> CadDocument {
    let mut doc = CadDocument::empty();
    doc.bodies.push(SolidBody {
        id: BodyId(0),
        name: "Base Plate".to_string(),
        step_entity_id: None,
        occurrence_key: None,
        faces: Vec::new(),
        edges: Vec::new(),
        aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(50.0, 50.0, 10.0)),
    });
    doc.bodies.push(SolidBody {
        id: BodyId(1),
        name: "Clamp Bracket".to_string(),
        step_entity_id: None,
        occurrence_key: None,
        faces: Vec::new(),
        edges: Vec::new(),
        aabb_mm: Aabb3::new(DVec3::new(60.0, 0.0, 0.0), DVec3::new(90.0, 40.0, 12.0)),
    });
    doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(90.0, 50.0, 12.0));
    doc
}

#[allow(clippy::too_many_arguments)]
fn run_setup_frame(
    ctx: &egui::Context,
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    tab: &mut SetupTab,
    pick_mode: &mut ViewportPickMode,
    project_dir: Option<&Path>,
    cad_doc: Option<&CadDocument>,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    let mut sel_fix = Some(0);
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post: Option<String> = None;
    let mut m_changed = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_sj = false;
    let mut out = with_temp_session(project, history, |doc_session| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 1400.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session,
                            setup_idx: 0,
                            project_dir,
                            cad_doc,
                            resolved: None,
                            resolved_fixtures: &[],
                            fixture_safety: FixtureSafetySummary::default(),
                            tab,
                            pick_mode,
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
                            open_fixture_plate_wizard: &mut false,
                            open_soft_jaw_wizard: &mut open_sj,
                            multi_part: None,
                        },
                    );
                });
            },
        )
    });
    out.textures_delta.clear();
    out.shapes
}

#[test]
fn m88_setup_inspector_custom_post_profile_selection_and_badge() {
    let tmp =
        std::env::temp_dir().join(format!("chipcutter_m88_custom_post_{}", std::process::id()));
    let posts_dir = tmp.join("posts");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&posts_dir).unwrap();
    let custom_toml = chip_post::BUILTIN_GRBL_TOML
        .replace("id = \"grbl\"", "id = \"shop_custom_mill\"")
        .replace(
            "name = \"GRBL 1.1 / FluidNC (Split by Tool)\"",
            "name = \"Shop Custom Mill\"",
        );
    std::fs::write(posts_dir.join("shop_custom_mill.post.toml"), custom_toml).unwrap();

    let ctx = egui::Context::default();
    let mut proj = ProjectDocument::new("custom_post_test");
    let mut op = Operation::new("op1", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations = vec![op];
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        Some(&tmp),
        None,
        Vec::new(),
    );
    let s1 = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        Some(&tmp),
        None,
        Vec::new(),
    );
    let post_cb_pt = s1
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "GRBL 1.1"))
        .expect("Post Profile combo must display active GRBL profile");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        Some(&tmp),
        None,
        click_at(post_cb_pt),
    );
    let s_open = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        Some(&tmp),
        None,
        Vec::new(),
    );
    let custom_pt = s_open
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "[Custom]"))
        .expect("Custom .post.toml profile must appear with [Custom] badge in Setup Inspector");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        Some(&tmp),
        None,
        click_at(custom_pt),
    );

    assert_eq!(proj.setups[0].post_profile, "shop_custom_mill");
    // Changing post profile is post-only and must not dirty Clean toolpaths
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert!(hist.can_undo());
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(proj.setups[0].post_profile, "grbl");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn m88_setup_inspector_target_bodies_toggle_and_undo() {
    let doc = two_body_cad_doc();
    let ctx = egui::Context::default();
    let mut proj = ProjectDocument::new("multi_body_test");
    let mut op = Operation::new("op1", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations = vec![op];
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s1 = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let all_pt = s1
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "All Part Bodies"))
        .expect("Target Bodies card must render 'All Part Bodies' checkbox for 2-body CAD");

    // Uncheck "All Part Bodies" -> explicit mode with both bodies initially selected
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(all_pt),
    );
    assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0), BodyId(1)]);
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s2 = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let body1_pt = s2
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "Clamp Bracket"))
        .expect("Explicit mode must show per-body checkbox for Clamp Bracket");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(body1_pt),
    );
    assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0)]);

    // Undo restores [0, 1], second Undo restores [] (All Part Bodies)
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(proj.setups[0].target_bodies, vec![BodyId(0), BodyId(1)]);
    assert!(hist.undo(&mut proj).is_some());
    assert!(proj.setups[0].target_bodies.is_empty());
}

#[test]
fn m88_wcs_xy_plane_x_edge_z_and_x_clear_and_edge_origin_segments() {
    let doc = two_body_cad_doc();
    let ctx = egui::Context::default();
    let mut proj = ProjectDocument::new("wcs_picking_test");
    let face_bind = dummy_binding(EntitySignatureKind::PlanarFace, 2);
    let edge_bind = dummy_binding(EntitySignatureKind::LineEdge, 7);

    // 1. SelectXYPlane: Pick X Edge activates SetupWcsXyPlaneXEdge; Clear (Auto) clears x_edge_ref with Undo
    proj.setups[0].wcs.orientation = WcsOrientationMode::SelectXYPlane {
        face_ref: face_bind.clone(),
        flip_z: false,
        x_edge_ref: Some(edge_bind.clone()),
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    proj.setups[0].wcs.origin = WcsOriginMode::SelectedCadFeature {
        feature: WcsFeaturePointRef::EdgeMidpoint(edge_bind.clone()),
    };

    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s1 = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut texts = Vec::new();
    collect_texts(&s1, &mut texts);
    assert!(
        texts.iter().any(|t| t == "Edge #7"),
        "SelectXYPlane must render bound x_edge_ref readout Edge #7"
    );

    let pick_x_pt = s1
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Pick X Edge"))
        .expect("SelectXYPlane must show 'Pick X Edge' button");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(pick_x_pt),
    );
    assert_eq!(
        pick_mode,
        ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx: 0 }
    );

    // Re-render after pick banner appears (banner shifts content down) and click "Clear (Auto)"
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s_after_pick = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let clear_pt = s_after_pick
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Clear (Auto)"))
        .expect("SelectXYPlane with bound x_edge_ref must show 'Clear (Auto)'");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(clear_pt),
    );
    assert!(matches!(
        proj.setups[0].wcs.orientation,
        WcsOrientationMode::SelectXYPlane {
            x_edge_ref: None,
            ..
        }
    ));
    assert_eq!(pick_mode, ViewportPickMode::InspectEntity);
    assert!(hist.undo(&mut proj).is_some());
    assert!(matches!(
        proj.setups[0].wcs.orientation,
        WcsOrientationMode::SelectXYPlane {
            x_edge_ref: Some(_),
            ..
        }
    ));

    // 2. EdgeStart / EdgeMidpoint / EdgeEnd segmented buttons preserve exact SelectionBinding
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s_edge = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let start_pt = s_edge
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Start"))
        .expect("Edge origin must render 'Start' segment");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(start_pt),
    );
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeStart(edge_bind.clone())
        }
    );

    let end_pt = s_edge
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "End"))
        .expect("Edge origin must render 'End' segment");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(end_pt),
    );
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeEnd(edge_bind.clone())
        }
    );
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeStart(edge_bind.clone())
        }
    );

    // 3. SelectZAndX: Clear (Auto) button beside x_ref clears to None with Undo
    proj.setups[0].wcs.orientation = WcsOrientationMode::SelectZAndX {
        z_ref: WcsAxisRef::FaceAxis(face_bind),
        flip_z: false,
        x_ref: Some(WcsAxisRef::EdgeDirection(edge_bind)),
        flip_x: false,
        clock_90: 0,
        extra_z_rot_deg: 0.0,
    };
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s_zx = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let clear_zx_pt = s_zx
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Clear (Auto)"))
        .expect("SelectZAndX with set x_ref must render 'Clear (Auto)'");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(clear_zx_pt),
    );
    assert!(matches!(
        proj.setups[0].wcs.orientation,
        WcsOrientationMode::SelectZAndX { x_ref: None, .. }
    ));
    assert!(hist.undo(&mut proj).is_some());
    assert!(matches!(
        proj.setups[0].wcs.orientation,
        WcsOrientationMode::SelectZAndX { x_ref: Some(_), .. }
    ));
}

#[test]
fn m88_heights_tab_retract_setup_clearance_and_fixtures_tab_color_reset() {
    // 1. Heights tab: Retract Datum offers Setup Clearance and resolves cleanly
    let ctx = egui::Context::default();
    let mut proj = ProjectDocument::new("heights_fixtures_test");
    proj.setups[0].heights.clearance.reference = HeightReference::StockTop;
    proj.setups[0].heights.clearance.offset = ParamLength::from_mm(12.0);
    proj.setups[0].heights.retract.reference = HeightReference::ModelTop;
    proj.setups[0].heights.retract.offset = ParamLength::from_mm(-3.0);
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Heights;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let s_h = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let ret_cb_pt = s_h
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Model Top"))
        .expect("Retract Datum combo must display Model Top");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        click_at(ret_cb_pt),
    );
    let s_h_open = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let sc_pt = s_h_open
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Setup Clearance"))
        .expect("Retract Datum dropdown must include Setup Clearance");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        click_at(sc_pt),
    );
    assert_eq!(
        proj.setups[0].heights.retract.reference,
        HeightReference::SetupClearance
    );
    let aabb = Aabb3::new(DVec3::new(0.0, 0.0, -10.0), DVec3::new(50.0, 50.0, 0.0));
    let (clr_z, ret_z) = proj.setups[0].heights.resolve(&aabb, &aabb).unwrap();
    assert!((clr_z - 12.0).abs() < 1e-6);
    assert!((ret_z - 9.0).abs() < 1e-6);
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(
        proj.setups[0].heights.retract.reference,
        HeightReference::ModelTop
    );

    // 2. Fixtures tab: color swatch row + Reset button clears color_rgba with Undo
    let mut vise = FixtureBody::default_vise("vise_1", "Machinist Vise 1");
    vise.color_rgba = Some([0.2, 0.75, 0.35, 0.5]);
    proj.setups[0].fixtures.push(vise);
    tab = SetupTab::Fixtures;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let s_f = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let mut f_texts = Vec::new();
    collect_texts(&s_f, &mut f_texts);
    assert!(
        f_texts.iter().any(|t| t == "Color"),
        "Fixtures tab must render Color row"
    );
    let reset_pt = s_f
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Reset"))
        .expect("Custom fixture color must show 'Reset' button");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        click_at(reset_pt),
    );
    assert_eq!(proj.setups[0].fixtures[0].color_rgba, None);
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(
        proj.setups[0].fixtures[0].color_rgba,
        Some([0.2, 0.75, 0.35, 0.5])
    );
}

#[test]
fn m109_setup_inspector_fixture_plate_editor_and_probed_pin_wcs_callout() {
    use chip_cad::{CadKernel as _, MonstertruckKernel};
    use chip_cam::{
        FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
        PinWcsZDatum,
    };
    use chip_fixtures::sample_machined_plate_step;
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit};

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let mut proj = ProjectDocument::new("m109_inspector");
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW 20mm Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin 1",
            GridCoord::new(-3, 0),
            6.0,
            6.0,
            true,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "clamp_1",
            "Clamp 1",
            GridCoord::new(-4, -2),
            0.0,
            6.0,
        ));
    }
    proj.setups[0].fixtures.push(plate);

    let mut hist = UndoHistory::default();
    let ctx = egui::Context::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;

    // 1. Fixtures tab renders + Fixture Plate, Dowel Pins table, Bolt-Down Clamps table, and + Pin / + Clamp
    let mut tab = SetupTab::Fixtures;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let s_fix = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut fix_texts = Vec::new();
    collect_texts(&s_fix, &mut fix_texts);
    assert!(
        fix_texts.iter().any(|t| t.contains("+ Fixture Plate")),
        "Fixtures tab must render '+ Fixture Plate' menu button"
    );
    assert!(
        fix_texts.iter().any(|t| t.contains("Dowel Pins (1)")),
        "Fixtures tab must render Dowel Pins table for FixturePlate"
    );
    assert!(
        fix_texts.iter().any(|t| t.contains("Bolt-Down Clamps (1)")),
        "Fixtures tab must render Bolt-Down Clamps table for FixturePlate"
    );

    // 2. WCS tab renders live Probed-Pin Datum Callout card in mm & in, and Fixture Datum Pin origin mode
    proj.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };
    proj.setups[0].emit_probe_datum_macro = true;

    for (unit, expected_suffix) in [(DisplayUnit::Millimeter, "mm"), (DisplayUnit::Inch, "in")] {
        proj.display_units = unit;
        let resolved = proj.setups[0]
            .resolve_with_sketches(&doc, &proj.sketches, unit)
            .unwrap();
        let mut wcs_tab = SetupTab::Wcs;
        let mut sel_fix = Some(0usize);
        let mut show_fix = true;
        let mut show_27 = true;
        let mut show_z = true;
        let mut open_mm = false;
        let mut open_post: Option<String> = None;
        let mut m_ch = false;
        let mut sw_mid: Option<String> = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 1400.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(&resolved)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut wcs_tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_ch,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        let mut wcs_texts = Vec::new();
        collect_texts(&out.shapes, &mut wcs_texts);
        assert!(
            wcs_texts.iter().any(|t| t == "Fixture Datum Pin"),
            "WCS tab must show 'Fixture Datum Pin' origin source"
        );
        assert!(
            wcs_texts.iter().any(|t| t == "Emit Probe Macro Header"),
            "WCS tab must render 'Emit Probe Macro Header' checkbox"
        );
        assert!(
            wcs_texts.iter().any(|t| t == "Probed-Pin Datum Callout"),
            "WCS tab must render live 'Probed-Pin Datum Callout' card"
        );
        assert!(
            wcs_texts
                .iter()
                .any(|t| { t.contains("WCS Offset from Pin:") && t.contains(expected_suffix) }),
            "Probed-Pin Datum Callout must display WCS Offset in active display unit '{expected_suffix}'"
        );
        assert!(
            wcs_texts
                .iter()
                .any(|t| { t.contains("Part Center from Pin:") && t.contains(expected_suffix) }),
            "Probed-Pin Datum Callout must display Part Center offset in active display unit '{expected_suffix}'"
        );
    }
}

#[test]
fn fixtures_tab_scroll_position_persists_after_releasing_scroll() {
    use chip_cad::{CadKernel as _, MonstertruckKernel};
    use chip_cam::{
        FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
    };
    use chip_fixtures::sample_machined_plate_step;
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit};

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();
    let mut proj = ProjectDocument::new("scroll_regression");
    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW 20mm Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin 1",
            GridCoord::new(-3, 0),
            6.0,
            6.0,
            true,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "clamp_1",
            "Clamp 1",
            GridCoord::new(-4, -2),
            0.0,
            6.0,
        ));
    }
    proj.setups[0].fixtures.push(plate);
    let resolved = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, DisplayUnit::Millimeter)
        .unwrap();

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Fixtures;
    let mut sel_fix = Some(0usize);
    let mut show_fix = true;
    let mut show_27 = true;
    let mut show_z = true;
    let mut open_mm = false;
    let mut open_post: Option<String> = None;
    let mut m_ch = false;
    let mut sw_mid: Option<String> = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;

    let mut run_frame = |events: Vec<egui::Event>, time: f64| -> f32 {
        let mut scroll_id = egui::Id::NULL;
        let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 420.0),
                    )),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        scroll_id = ui.make_persistent_id(egui::IdSalt::new((
                            "setup_inspector_scroll",
                            0usize,
                            tab as u8,
                        )));
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(&resolved)),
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
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        egui::scroll_area::State::load(&ctx, scroll_id)
            .map(|s| s.clamped_offset().y)
            .unwrap_or(0.0)
    };

    // Prime initial layout frames so the one-shot initial selection scroll completes
    let _ = run_frame(
        vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
        0.0,
    );
    let _ = run_frame(
        vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
        0.05,
    );

    // Scroll down with mouse wheel inside the Fixtures tab ScrollArea
    let scrolled_y = run_frame(
        vec![
            egui::Event::PointerMoved(egui::pos2(200.0, 260.0)),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -240.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        0.10,
    );

    // Run several idle frames after releasing scroll — offset must stay down (not snap back to top)
    let mut settled_y = scrolled_y;
    for step in 1..=6 {
        settled_y = run_frame(
            vec![egui::Event::PointerMoved(egui::pos2(200.0, 260.0))],
            0.10 + step as f64 * 0.1,
        );
    }
    assert!(
        settled_y >= 100.0,
        "Fixtures tab ScrollArea snapped back to top after release (scrolled={scrolled_y:.1}, settled={settled_y:.1}); expected >= 100.0"
    );
}

#[test]
fn m128_fixtures_and_rotary_tabs_render_rotary_module_editor_and_quick_add() {
    use chip_cam::{FixtureKind, RotaryDriveMode, RotaryFixturePreset};

    let mut proj = ProjectDocument::new("m128_rotary_ui");
    proj.machine_id = Some("carvera-z1".to_string());
    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;

    // 1. Rotary tab renders "Add 4th-Axis Rotary Fixture..." and adds MakeraZ14thAxis on click
    let mut tab = SetupTab::Rotary;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let add_btn = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Add 4th-Axis Rotary Fixture..."))
        .expect("Rotary tab must render 'Add 4th-Axis Rotary Fixture...' button");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        click_at(add_btn),
    );
    assert_eq!(proj.setups[0].fixtures.len(), 1);
    assert!(matches!(
        &proj.setups[0].fixtures[0].kind,
        FixtureKind::RotaryModule(rot) if rot.preset == RotaryFixturePreset::MakeraZ14thAxis
    ));

    // 2. Fixtures tab renders "+ Rotary Module" and the RotaryModule 2-column inspector editor
    tab = SetupTab::Fixtures;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let fix_shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        None,
        Vec::new(),
    );
    let mut texts = Vec::new();
    collect_texts(&fix_shapes, &mut texts);
    for expected in [
        "+ Rotary Module",
        "Rotary Preset",
        "Chuck Type",
        "Jaw Orientation",
        "Headstock Length",
        "Tailstock",
        "Base Plate",
    ] {
        assert!(
            texts.iter().any(|t| t.contains(expected)),
            "Fixtures tab missing '{expected}' in rendered labels"
        );
    }
}

#[test]
fn m131_setup_model_and_stock_orientation_panels_edit_reset_and_undo() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{
        Operation, OperationKind, OperationStatus, Setup, SetupModelTransform, StockTransform,
        WorkOffsetSlot,
    };
    use chip_fixtures::sample_machined_plate_step;

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("m131_setup_orient");
    let mut op0 = Operation::new("op0", "Face", OperationKind::Facing);
    op0.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(op0);
    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let mut op1 = Operation::new("op1", "Face2", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op1);
    proj.setups.push(setup2);

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Wcs;

    // 1. Setup Inspector [WCS & Post] renders Model Orientation & Placement (This Setup)
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let plus90 = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+90"))
        .expect("+90 quick rotate button must render in Setup Model Orientation card");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(plus90),
    );
    assert!(
        !proj.setups[0].model_transform.is_identity(),
        "Setup 1 model_transform must update on +90 click"
    );
    assert!(
        proj.setups[1].model_transform.is_identity(),
        "Setup 2 model_transform must remain untouched"
    );
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        proj.setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // Undo restores identity
    assert!(hist.undo(&mut proj).is_some());
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );

    // 2. Setup Inspector [Stock] auto-expands Stock Orientation & Placement when non-identity
    //    and displays the volumetric Tri-Dexel banner when X/Y tilt is active.
    proj.setups[0].stock_transform =
        StockTransform::with_euler_deg([12.0, 0.0, 0.0], [5.0, 0.0, 0.0]);
    tab = SetupTab::Stock;
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let stock_shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut stock_texts = Vec::new();
    collect_texts(&stock_shapes, &mut stock_texts);
    assert!(
        stock_texts
            .iter()
            .any(|t| t.contains("Stock Orientation & Placement")),
        "Stock tab must render Stock Orientation & Placement card"
    );
    assert!(
        stock_texts
            .iter()
            .any(|t| t.contains("volumetric Tri-Dexel")),
        "Tilted stock must display volumetric Tri-Dexel info banner"
    );

    let reset_btn = stock_shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Reset Stock Orientation & Placement"))
        .expect("Reset Stock Orientation & Placement button must render");
    let _ = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        click_at(reset_btn),
    );
    assert_eq!(proj.setups[0].stock_transform, StockTransform::IDENTITY);
    assert!(hist.undo(&mut proj).is_some());
    assert!(proj.setups[0].stock_transform.has_xy_tilt());
}

#[test]
fn m131_setup_inspector_10_frame_layout_stability_and_zero_exotic_unicode() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{RotaryDriveMode, RotaryFixturePreset, SetupModelTransform, StockTransform};
    use chip_fixtures::sample_machined_plate_step;
    use chip_project::add_rotary_module_fixture_in_setup;

    use crate::theme::{AppTheme, apply_theme};

    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("m131_stability");
    proj.setups[0].model_transform =
        SetupModelTransform::with_euler_deg([15.0, -10.0, 22.5], [4.0, -3.0, 1.5]);
    proj.setups[0].stock_transform =
        StockTransform::with_euler_deg([10.0, 5.0, 15.0], [2.0, -1.0, 0.5]);
    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    let _ = add_rotary_module_fixture_in_setup(&mut proj, 0, RotaryFixturePreset::MakeraZ14thAxis);
    let resolved = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();

    for theme in [AppTheme::Dark, AppTheme::Light] {
        for target_tab in [
            SetupTab::Wcs,
            SetupTab::Stock,
            SetupTab::Fixtures,
            SetupTab::Rotary,
        ] {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut hist = UndoHistory::default();
            let mut tab = target_tab;
            let mut pick_mode = ViewportPickMode::InspectEntity;
            let mut sel_fix = Some(0);
            let mut show_fix = true;
            let mut show_27 = false;
            let mut show_z = false;
            let mut open_mm = false;
            let mut open_post = None;
            let mut m_ch = false;
            let mut sw_mid = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;

            let mut settled_size: Option<egui::Vec2> = None;
            for frame in 0..10 {
                let mut panel_rect = egui::Rect::NOTHING;
                let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
                    ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp =
                                egui::Window::new(format!("setup_stability_{}", target_tab as u8))
                                    .default_width(390.0)
                                    .max_width(400.0)
                                    .max_height(880.0)
                                    .show(ui.ctx(), |ui| {
                                        let _ = show_setup_inspector(
                                            ui,
                                            SetupInspectorCtx {
                                                doc_session,
                                                setup_idx: 0,
                                                project_dir: None,
                                                cad_doc: Some(&doc),
                                                resolved: Some(Ok(&resolved)),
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
                                                switch_machine_id: &mut sw_mid,
                                                import_fixture_requested: &mut imp_fix,
                                                open_flip_jig_wizard: &mut open_fj,
                                                open_fixture_plate_wizard: &mut open_fp,
                                                open_soft_jaw_wizard: &mut open_sj,
                                                multi_part: None,
                                            },
                                        );
                                    });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    )
                });
                out.textures_delta.clear();

                if frame == 9 {
                    let mut texts = Vec::new();
                    collect_texts(&out.shapes, &mut texts);
                    for txt in &texts {
                        for ch in BANNED {
                            assert!(
                                !txt.contains(ch),
                                "Setup tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                            );
                        }
                    }
                }

                if frame >= 2 {
                    let sz = panel_rect.size();
                    if let Some(base) = settled_size {
                        assert!(
                            (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                            "Setup tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                            sz.x,
                            sz.y,
                            base.x,
                            base.y
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
    }
}

fn find_text_rect(shape: &egui::Shape, needle: &str) -> Option<egui::Rect> {
    match shape {
        egui::Shape::Text(t) if t.galley.text() == needle => {
            Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
        }
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_rect(s, needle)),
        _ => None,
    }
}

#[test]
fn phase34_wcs_27pt_matrix_zero_overlap_and_unambiguous_labels() {
    use chip_cam::{AxisAnchor, BoxAnchor27};

    let ctx = egui::Context::default();
    let doc = two_body_cad_doc();
    let mut proj = ProjectDocument::new("phase34_27pt_overlap");
    proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    const MATRIX_LABELS: [&str; 12] = [
        "Back +Y", "Mid Y", "Front -Y", "BL", "BC", "BR", "ML", "MC", "MR", "FL", "FC", "FR",
    ];

    let mut last_shapes = Vec::new();
    for frame in 1..=10 {
        let mut sel_fix = None;
        let mut show_fix = true;
        let mut show_27 = false;
        let mut show_z = false;
        let mut open_mm = false;
        let mut open_post = None;
        let mut m_ch = false;
        let mut sw_mid = None;
        let mut imp_fix = false;
        let mut open_fj = false;
        let mut open_fp = false;
        let mut open_sj = false;
        let mut out = with_temp_session(&mut proj, &mut hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 1600.0),
                    )),
                    time: Some(frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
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
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();

        // Check strict vertical separation: max_y of every 3x3 matrix cell/label <= min_y of "3D Origin Dots"
        let dots_lbl_rect = out
            .shapes
            .iter()
            .find_map(|cs| find_text_rect(&cs.shape, "3D Origin Dots"))
            .expect("'3D Origin Dots' label must render on frame");
        let dots_cb_rect = out
            .shapes
            .iter()
            .find_map(|cs| find_text_rect(&cs.shape, "Show 27-pt overlay"))
            .expect("'Show 27-pt overlay' checkbox must render on frame");
        let next_row_top = dots_lbl_rect.min.y.min(dots_cb_rect.min.y);

        let mut matrix_max_y = f32::NEG_INFINITY;
        for lbl in MATRIX_LABELS {
            let r = out
                .shapes
                .iter()
                .find_map(|cs| find_text_rect(&cs.shape, lbl))
                .unwrap_or_else(|| panic!("3x3 matrix label '{lbl}' must render on frame {frame}"));
            matrix_max_y = matrix_max_y.max(r.max.y);
        }
        assert!(
            matrix_max_y <= next_row_top + 0.5,
            "Frame {frame}: 3x3 XY matrix bottom ({matrix_max_y:.2}) overlapped '3D Origin Dots' top ({next_row_top:.2})"
        );
        last_shapes = out.shapes;
    }

    // Verify muted translation hint in Model Orientation card
    let mut all_texts = Vec::new();
    collect_texts(&last_shapes, &mut all_texts);
    assert!(
        all_texts
            .iter()
            .any(|t| t.contains("Stock -> Stock Offsets") && t.contains("WCS Origin Offset")),
        "Model Orientation card must display muted WCS/stock translation hint"
    );

    // Clicking 'BR' updates anchor to Back (+Y), Right (+X)
    let br_pt = last_shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "BR"))
        .expect("BR button must render");
    let mut sel_fix = None;
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post = None;
    let mut m_ch = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;
    let _ = with_temp_session(&mut proj, &mut hist, |doc_session| {
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1600.0),
                )),
                events: click_at(br_pt),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_setup_inspector(
                        ui,
                        SetupInspectorCtx {
                            doc_session,
                            setup_idx: 0,
                            project_dir: None,
                            cad_doc: Some(&doc),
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
                            switch_machine_id: &mut sw_mid,
                            import_fixture_requested: &mut imp_fix,
                            open_flip_jig_wizard: &mut open_fj,
                            open_fixture_plate_wizard: &mut open_fp,
                            open_soft_jaw_wizard: &mut open_sj,
                            multi_part: None,
                        },
                    );
                });
            },
        )
    });
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Max,
                y: AxisAnchor::Max,
                z: AxisAnchor::Max,
            }
        }
    );
}

#[test]
fn phase34_rotary_sync_center_wcs_actionable_readouts_and_10frame_stability() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::{
        AxisAnchor, BoxAnchor27, FixtureKind, RotaryAxisKind, RotaryDriveMode, RotaryFixturePreset,
        RotaryJawOrientation, StockConfig,
    };
    use chip_fixtures::sample_machined_plate_step;
    use chip_project::add_rotary_module_fixture_in_setup;

    use crate::theme::{AppTheme, apply_theme};

    const BANNED: [char; 15] = [
        '✓', '☑', '☐', '▾', '▸', '↳', '↖', '↑', '↗', '←', '•', '→', '↙', '↓', '↘',
    ];

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("phase34_rotary_sync");
    proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
    proj.setups[0].rotary.axis = RotaryAxisKind::XAxis;
    proj.setups[0].rotary.center_offset_wcs =
        [ParamLength::from_mm(4.5), ParamLength::from_mm(-3.0)];
    proj.setups[0].wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_FRONT_LEFT,
    };
    proj.setups[0].wcs.additional_offset_wcs = [
        ParamLength::from_mm(5.0),
        ParamLength::from_mm(2.0),
        ParamLength::from_mm(-1.5),
    ];
    let f_idx =
        add_rotary_module_fixture_in_setup(&mut proj, 0, RotaryFixturePreset::CarveraAir4thAxis)
            .unwrap();

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Rotary;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    // 1. On [4th Axis] tab: off-center warning banner shows; clicking "+End" syncs RotaryModule fixture;
    //    clicking "Center WCS on Rotary Axis" centers Y/Z anchors, zeroes transverse offsets, & syncs fixture!
    let rs0 = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    let mut sel_fix_rot = Some(f_idx);
    let mut show_fix_rot = true;
    let mut show_27_rot = false;
    let mut show_z_rot = false;
    let mut open_mm_rot = false;
    let mut open_post_rot = None;
    let mut m_ch_rot = false;
    let mut sw_mid_rot = None;
    let mut imp_fix_rot = false;
    let mut open_fj_rot = false;
    let mut open_fp_rot = false;
    let mut open_sj_rot = false;
    let mut run_rot = |proj: &mut ProjectDocument,
                       hist: &mut UndoHistory,
                       rs: &chip_cam::ResolvedSetup,
                       events: Vec<egui::Event>| {
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 1600.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix_rot,
                                show_fixtures: &mut show_fix_rot,
                                show_27pt_dots: &mut show_27_rot,
                                show_z_planes: &mut show_z_rot,
                                machines: &[],
                                open_machine_manager: &mut open_mm_rot,
                                open_post_inspector: &mut open_post_rot,
                                machine_changed: &mut m_ch_rot,
                                switch_machine_id: &mut sw_mid_rot,
                                import_fixture_requested: &mut imp_fix_rot,
                                open_flip_jig_wizard: &mut open_fj_rot,
                                open_fixture_plate_wizard: &mut open_fp_rot,
                                open_soft_jaw_wizard: &mut open_sj_rot,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        out.shapes
    };

    let _ = run_rot(&mut proj, &mut hist, &rs0, vec![]);
    let s_rot = run_rot(&mut proj, &mut hist, &rs0, vec![]);
    let mut rot_texts = Vec::new();
    collect_texts(&s_rot, &mut rot_texts);
    let rot_joined = rot_texts.join("\n");
    assert!(
        rot_joined.contains("off the rotary centerline"),
        "Off-center rotary setup must show inline warning banner; got:\n{rot_joined}"
    );

    let plus_end_pt = s_rot
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+End"))
        .expect("+End chuck side toggle must render on [4th Axis]");
    let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(plus_end_pt));
    assert!(proj.setups[0].rotary.chuck_end_positive);
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(
                spec.chuck_end_positive,
                "Editing Chuck Side in [4th Axis] must immediately sync RotaryModule fixture"
            );
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    let center_btn = s_rot
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Center WCS on Rotary Axis"))
        .expect("'Center WCS on Rotary Axis' button must render");
    let _ = run_rot(&mut proj, &mut hist, &rs0, click_at(center_btn));
    drop(run_rot);
    assert_eq!(
        proj.setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint {
            anchor: BoxAnchor27 {
                x: AxisAnchor::Min,
                y: AxisAnchor::Center,
                z: AxisAnchor::Center,
            }
        }
    );
    // Axial X additional_offset_wcs[0] preserved (5.0 mm), transverse Y/Z zeroed
    assert!((proj.setups[0].wcs.additional_offset_wcs[0].value_mm - 5.0).abs() < 1e-6);
    assert!(proj.setups[0].wcs.additional_offset_wcs[1].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].wcs.additional_offset_wcs[2].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].rotary.center_offset_wcs[0].value_mm.abs() < 1e-6);
    assert!(proj.setups[0].rotary.center_offset_wcs[1].value_mm.abs() < 1e-6);
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(spec.center_offset_wcs[0].value_mm.abs() < 1e-6);
            assert!(spec.center_offset_wcs[1].value_mm.abs() < 1e-6);
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    // 2. On [Fixtures] tab: verify Stock Grip Depth, axis-aware Chuck/Tailstock Offset (X),
    //    Resolved Rotary Placement callouts, radial capacity warning, legacy override reset,
    //    and reverse sync (fixture -> Setup.rotary)!
    tab = SetupTab::Fixtures;
    // Make stock larger than forward jaw capacity of 50 mm chuck (max forward R = 22.5 mm)
    proj.setups[0].stock = StockConfig::FixedCylinder {
        axis: chip_cam::StockAxis::X,
        diameter: ParamLength::from_mm(70.0),
        length: ParamLength::from_mm(120.0),
        axial_top_offset: ParamLength::from_mm(2.0),
    };
    if let FixtureKind::RotaryModule(spec) = &mut proj.setups[0].fixtures[f_idx].kind {
        spec.jaw_orientation = RotaryJawOrientation::Forward;
        spec.chuck_face_u = Some(ParamLength::from_mm(50.0));
    }
    let rs_fix = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    let mut sel_fix = Some(f_idx);
    let mut show_fix = true;
    let mut show_27 = false;
    let mut show_z = false;
    let mut open_mm = false;
    let mut open_post = None;
    let mut m_ch = false;
    let mut sw_mid = None;
    let mut imp_fix = false;
    let mut open_fj = false;
    let mut open_fp = false;
    let mut open_sj = false;
    let mut run_fix = |proj: &mut ProjectDocument,
                       hist: &mut UndoHistory,
                       rs: &chip_cam::ResolvedSetup,
                       events: Vec<egui::Event>| {
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(440.0, 2200.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                doc_session,
                                setup_idx: 0,
                                project_dir: None,
                                cad_doc: Some(&doc),
                                resolved: Some(Ok(rs)),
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
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: None,
                            },
                        );
                    });
                },
            )
        });
        out.textures_delta.clear();
        out.shapes
    };

    let _ = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
    let s_fix = run_fix(&mut proj, &mut hist, &rs_fix, vec![]);
    let mut fix_texts = Vec::new();
    collect_texts(&s_fix, &mut fix_texts);
    let fix_joined = fix_texts.join("\n");
    assert!(
        fix_joined.contains("Stock Grip Depth")
            && fix_joined.contains("Chuck Offset (X)")
            && fix_joined.contains("Tailstock Offset (X)"),
        "RotaryModule editor must expose Stock Grip Depth and axis-aware X offsets; got:\n{fix_joined}"
    );
    assert!(
        !fix_joined.contains("Chuck Face U") && !fix_joined.contains("Tailstock Tip U"),
        "RotaryModule editor must not expose raw U labels; got:\n{fix_joined}"
    );
    assert!(
        fix_joined.contains("exceeds chuck jaw capacity"),
        "Oversized stock must display radial jaw capacity warning; got:\n{fix_joined}"
    );
    assert!(
        fix_joined.contains("Resolved Rotary Placement")
            && fix_joined.contains("Chuck Face (X):")
            && fix_joined.contains("Jaw Tips (X):")
            && fix_joined.contains("Tailstock Tip (X):")
            && fix_joined.contains("Safe Cut Span (X):"),
        "RotaryModule editor must render axis-aware Resolved Rotary Placement callouts; got:\n{fix_joined}"
    );

    // Click "Reset to Stock-Relative" to clear legacy chuck_face_u
    let reset_rel_pt = s_fix
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "Reset to Stock-Relative"))
        .expect("Legacy chuck_face_u must show 'Reset to Stock-Relative' button");
    let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(reset_rel_pt));
    match &proj.setups[0].fixtures[f_idx].kind {
        FixtureKind::RotaryModule(spec) => {
            assert!(
                spec.chuck_face_u.is_none(),
                "Reset must clear legacy chuck_face_u"
            );
        }
        other => panic!("expected RotaryModule, got {other:?}"),
    }

    // Click "-End" on [Fixtures] -> must reverse-sync Setup.rotary.chuck_end_positive to false!
    let neg_end_pt = s_fix
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "-End"))
        .expect("-End toggle must render in RotaryModule editor");
    let _ = run_fix(&mut proj, &mut hist, &rs_fix, click_at(neg_end_pt));
    assert!(
        !proj.setups[0].rotary.chuck_end_positive,
        "Editing Chuck Side in [Fixtures] must reverse-sync Setup.rotary"
    );

    // 3. 10-frame layout stability (<= 1.0 px drift) + ZERO of all 15 banned glyphs across
    //    [WCS & Post], [Stock], [Fixtures], and [4th Axis] in Dark & Light themes!
    let rs_final = proj.setups[0]
        .resolve_with_sketches(&doc, &proj.sketches, proj.display_units)
        .unwrap();
    for theme in [AppTheme::Dark, AppTheme::Light] {
        for target_tab in [
            SetupTab::Wcs,
            SetupTab::Stock,
            SetupTab::Fixtures,
            SetupTab::Rotary,
        ] {
            let s_ctx = egui::Context::default();
            apply_theme(&s_ctx, theme);
            let mut t_hist = UndoHistory::default();
            let mut cur_tab = target_tab;
            let mut t_pick = ViewportPickMode::InspectEntity;
            let mut t_sel = Some(f_idx);
            let mut t_sfix = true;
            let mut t_27 = false;
            let mut t_z = false;
            let mut t_mm = false;
            let mut t_post = None;
            let mut t_mch = false;
            let mut t_sw = None;
            let mut t_imp = false;
            let mut t_fj = false;
            let mut t_fp = false;
            let mut t_sj = false;
            let mut settled_size: Option<egui::Vec2> = None;

            for frame in 0..10 {
                let mut panel_rect = egui::Rect::NOTHING;
                let mut out = with_temp_session(&mut proj, &mut t_hist, |doc_session| {
                    s_ctx.run_ui(
                        egui::RawInput {
                            screen_rect: Some(egui::Rect::from_min_size(
                                egui::Pos2::ZERO,
                                egui::vec2(420.0, 960.0),
                            )),
                            time: Some(frame as f64 * 0.016),
                            ..Default::default()
                        },
                        |ui| {
                            let resp = egui::Window::new(format!(
                                "phase34_stability_{}",
                                target_tab as u8
                            ))
                            .default_width(390.0)
                            .max_width(400.0)
                            .max_height(880.0)
                            .show(ui.ctx(), |ui| {
                                let _ = show_setup_inspector(
                                    ui,
                                    SetupInspectorCtx {
                                        doc_session,
                                        setup_idx: 0,
                                        project_dir: None,
                                        cad_doc: Some(&doc),
                                        resolved: Some(Ok(&rs_final)),
                                        resolved_fixtures: &[],
                                        fixture_safety: FixtureSafetySummary::default(),
                                        tab: &mut cur_tab,
                                        pick_mode: &mut t_pick,
                                        selected_fixture_idx: &mut t_sel,
                                        show_fixtures: &mut t_sfix,
                                        show_27pt_dots: &mut t_27,
                                        show_z_planes: &mut t_z,
                                        machines: &[],
                                        open_machine_manager: &mut t_mm,
                                        open_post_inspector: &mut t_post,
                                        machine_changed: &mut t_mch,
                                        switch_machine_id: &mut t_sw,
                                        import_fixture_requested: &mut t_imp,
                                        open_flip_jig_wizard: &mut t_fj,
                                        open_fixture_plate_wizard: &mut t_fp,
                                        open_soft_jaw_wizard: &mut t_sj,
                                        multi_part: None,
                                    },
                                );
                            });
                            if let Some(ir) = resp {
                                panel_rect = ir.response.rect;
                            }
                        },
                    )
                });
                out.textures_delta.clear();

                if frame == 9 {
                    let mut texts = Vec::new();
                    collect_texts(&out.shapes, &mut texts);
                    for txt in &texts {
                        for ch in BANNED {
                            assert!(
                                !txt.contains(ch),
                                "Phase 34 tab {target_tab:?} ({theme:?}) rendered banned glyph '{ch}' in '{txt}'"
                            );
                        }
                    }
                }

                if frame >= 2 {
                    let sz = panel_rect.size();
                    if let Some(base) = settled_size {
                        assert!(
                            (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                            "Phase 34 tab {target_tab:?} ({theme:?}) drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                            sz.x,
                            sz.y,
                            base.x,
                            base.y
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
    }
}

#[test]
fn p42_m1_setup_inspector_legacy_pose_migration_clear_undo_and_10_frame_stability() {
    use chip_cad::{MeshImportOptions, ModelTransform, load_mesh_cad_document};
    use chip_cam::{Setup, SetupModelTransform, WorkOffsetSlot};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_project::ModelEntry;

    const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
    let stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut proj = ProjectDocument::new("P42 M1 Setup Legacy Pose");
    let mut entry = ModelEntry::new("model_1", "dome.stl", "0".repeat(64));
    entry.transform = ModelTransform {
        rotate_deg: [0.0; 3],
        translate_mm: [0.0; 3],
        scale: [2.0, 2.0, 2.0],
        mirror_x: false,
    };
    proj.models.push(entry);
    let mut op1 = Operation::new("op_1", "Face 1", OperationKind::Facing);
    op1.runtime_status = OperationStatus::Clean;
    proj.setups[0].operations.push(op1);

    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    let setup2_pose = SetupModelTransform::with_euler_deg([0.0, 0.0, 45.0], [-10.0, 6.0, 0.0]);
    setup2.model_transform = setup2_pose;
    let mut op2 = Operation::new("op_2", "Face 2", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations.push(op2);
    proj.setups.push(setup2);

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut tab = SetupTab::Wcs;
    let mut pick_mode = ViewportPickMode::InspectEntity;

    let run = |events: Vec<egui::Event>,
               proj: &mut ProjectDocument,
               hist: &mut UndoHistory,
               tab: &mut SetupTab,
               pick_mode: &mut ViewportPickMode,
               time: f64| {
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
        let mut win_rect = egui::Rect::NOTHING;
        let mut out = with_temp_session(proj, hist, |doc_session| {
            ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 1200.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::Window::new("p42_m1_setup_legacy_win")
                        .default_width(420.0)
                        .default_height(1000.0)
                        .max_width(440.0)
                        .max_height(1080.0)
                        .show(ui.ctx(), |ui| {
                            res = show_setup_inspector(
                                ui,
                                SetupInspectorCtx {
                                    doc_session,
                                    setup_idx: 0,
                                    project_dir: None,
                                    cad_doc: Some(&doc),
                                    resolved: None,
                                    resolved_fixtures: &[],
                                    fixture_safety: FixtureSafetySummary::default(),
                                    tab,
                                    pick_mode,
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
                    if let Some(ir) = resp {
                        win_rect = ir.response.rect;
                    }
                },
            )
        });
        out.textures_delta.clear();
        (out.shapes, res, win_rect)
    };

    // 1. Clean modern project (zero rigid pose) must NOT show the legacy pose migration banner
    let _ = run(vec![], &mut proj, &mut hist, &mut tab, &mut pick_mode, 0.0);
    let (clean_shapes, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.016,
    );
    let mut clean_texts = Vec::new();
    collect_texts(&clean_shapes, &mut clean_texts);
    let clean_joined = clean_texts.join("\n");
    assert!(
        !clean_joined.contains("Migrate Pose to Active Setup")
            && !clean_joined.contains("Clear Legacy Pose"),
        "Clean modern project must not render legacy rigid pose migration chrome"
    );

    // 2. Inject legacy project-level rigid pose while preserving scale = [2.0; 3]
    proj.models[0].transform.rotate_deg = [90.0, 0.0, 0.0];
    proj.models[0].transform.translate_mm = [5.0, -3.0, 2.0];

    let _ = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.032,
    );
    let (legacy_shapes, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.048,
    );
    let migrate_pt = legacy_shapes
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "Migrate Pose to Active Setup"))
        .expect(
            "Setup Inspector WCS tab must render 'Migrate Pose to Active Setup' for legacy pose",
        );

    let (_, res_mig, _) = run(
        click_at(migrate_pt),
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.064,
    );
    assert!(res_mig.model_transform_changed);
    assert!(res_mig.fit_camera_requested);
    assert_eq!(proj.models[0].transform.rotate_deg, [0.0; 3]);
    assert_eq!(proj.models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert!((proj.setups[0].model_transform.rotate_deg[0] - 90.0).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[0] - 5.0).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[1] - (-3.0)).abs() < 1e-6);
    assert!((proj.setups[0].model_transform.translate_mm[2] - 2.0).abs() < 1e-6);
    assert_eq!(proj.setups[1].model_transform, setup2_pose);
    assert_eq!(
        proj.setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    // Atomic Undo restores both ModelEntry rigid pose and Setup 1 identity pose
    assert_eq!(
        hist.undo(&mut proj).as_deref(),
        Some("Migrate Legacy Model Pose to Active Setup")
    );
    assert_eq!(proj.models[0].transform.rotate_deg, [90.0, 0.0, 0.0]);
    assert_eq!(proj.models[0].transform.translate_mm, [5.0, -3.0, 2.0]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
    assert_eq!(proj.setups[1].model_transform, setup2_pose);

    // 3. Click "Clear Legacy Pose" -> clears legacy pose while preserving scale & Setup poses, with Undo
    let _ = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.080,
    );
    let (legacy_shapes_2, _, _) = run(
        vec![],
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.096,
    );
    let clear_pt = legacy_shapes_2
        .iter()
        .find_map(|cs| find_text_containing(&cs.shape, "Clear Legacy Pose"))
        .expect("Setup Inspector WCS tab must render 'Clear Legacy Pose' for legacy pose");
    let (_, res_clear, _) = run(
        click_at(clear_pt),
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        0.112,
    );
    assert!(res_clear.model_transform_changed);
    assert_eq!(proj.models[0].transform.rotate_deg, [0.0; 3]);
    assert_eq!(proj.models[0].transform.translate_mm, [0.0; 3]);
    assert_eq!(proj.models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert_eq!(
        proj.setups[0].model_transform,
        SetupModelTransform::IDENTITY
    );
    assert_eq!(proj.setups[1].model_transform, setup2_pose);
    assert_eq!(
        hist.undo(&mut proj).as_deref(),
        Some("Clear Legacy Model Pose")
    );
    assert_eq!(proj.models[0].transform.rotate_deg, [90.0, 0.0, 0.0]);

    // 4. 10-frame layout stability (<= 1.0 px drift across frames 2..10) + zero banned glyphs
    let mut settled: Option<egui::Vec2> = None;
    for frame in 0..10 {
        let (fr_shapes, _, rect) = run(
            vec![],
            &mut proj,
            &mut hist,
            &mut tab,
            &mut pick_mode,
            0.2 + frame as f64 * 0.016,
        );
        if frame == 9 {
            let mut texts = Vec::new();
            collect_texts(&fr_shapes, &mut texts);
            for txt in &texts {
                for ch in BANNED {
                    assert!(
                        !txt.contains(ch),
                        "Setup Inspector legacy banner rendered banned glyph '{ch}' in '{txt}'"
                    );
                }
            }
        }
        if frame >= 2 {
            let sz = rect.size();
            if let Some(base) = settled {
                assert!(
                    (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                    "Setup Inspector legacy banner drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                    sz.x,
                    sz.y,
                    base.x,
                    base.y
                );
            } else {
                settled = Some(sz);
            }
        }
    }
}

#[test]
fn wcs_tab_hides_stale_model_pose_card_when_part_placements_active() {
    use chip_cad::{CadKernel, MonstertruckKernel};
    use chip_cam::SetupPartPlacement;
    use chip_fixtures::sample_machined_plate_step;

    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), 0.05)
        .unwrap();
    let mut proj = ProjectDocument::new("stale_card_guard");
    proj.setups[0]
        .part_placements
        .push(SetupPartPlacement::new("model_1"));

    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Wcs;

    let shapes = run_setup_frame(
        &ctx,
        &mut proj,
        &mut hist,
        &mut tab,
        &mut pick_mode,
        None,
        Some(&doc),
        Vec::new(),
    );
    let mut texts = Vec::new();
    collect_texts(&shapes, &mut texts);
    assert!(
        !texts
            .iter()
            .any(|t| t.contains("Model Orientation & Placement (This Setup)")),
        "stale Model Orientation & Placement card must not render when part_placements is non-empty"
    );
}

#[test]
fn setup_name_edit_commits_via_rename_command_and_rejects_blank() {
    let mut proj = ProjectDocument::new("rename_guard");
    let orig_name = proj.setups[0].name.clone();
    let ctx = egui::Context::default();
    let mut hist = UndoHistory::default();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut tab = SetupTab::Wcs;
    let key = |k, modifiers| egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    };
    let replace_enter = |txt: &str| {
        vec![
            key(egui::Key::A, egui::Modifiers::COMMAND),
            egui::Event::Text(txt.to_string()),
            key(egui::Key::Enter, egui::Modifiers::NONE),
        ]
    };

    let mut step = |proj: &mut ProjectDocument, hist: &mut UndoHistory, events| {
        run_setup_frame(
            &ctx,
            proj,
            hist,
            &mut tab,
            &mut pick_mode,
            None,
            None,
            events,
        )
    };
    let shapes = step(&mut proj, &mut hist, vec![]);
    let name_pt = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, &orig_name))
        .expect("setup name TextEdit must render");

    let _ = step(&mut proj, &mut hist, click_at(name_pt));
    let _ = step(&mut proj, &mut hist, replace_enter("   "));
    let blank_shapes = step(&mut proj, &mut hist, vec![]);
    assert_eq!(proj.setups[0].name, orig_name);
    assert_eq!(hist.undo_len(), 0);
    let mut err_texts = Vec::new();
    collect_texts(&blank_shapes, &mut err_texts);
    assert!(
        err_texts
            .iter()
            .any(|t| t.contains("Setup name must not be empty")),
        "expected inline error banner on blank setup name; got {err_texts:?}"
    );

    let _ = step(&mut proj, &mut hist, click_at(name_pt));
    let _ = step(&mut proj, &mut hist, replace_enter("  Op 10 — Top  "));
    assert_eq!(proj.setups[0].name, "Op 10 — Top");
    assert_eq!(hist.undo_len(), 1);
    assert_eq!(hist.undo(&mut proj).as_deref(), Some("Rename Setup"));
    assert_eq!(proj.setups[0].name, orig_name);
}
