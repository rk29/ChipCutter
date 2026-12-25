//! Headless GUI unit tests for Tool B2 (`Operation Toolpath Inspector`), Tool B4 (`Sketch
//! Dimension & Topology Inspector`), Part A4 (`Diagnostics` toolpath summary parity), multi-frame
//! layout stability (`<= 1.0 px`), and negative query error banners.
//!
//! Lives in a sibling test file so `operation_inspector/tests.rs` (`2,206` LOC) stays untouched.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use chip_cam::{
    BoxAnchor27, MotionRole, Operation, OperationKind, Setup, StockConfig, ToolpathBuilder,
    WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{
    ProjectDocument, ProjectSession, QueryContext, ToolpathCache, compute_operation_input_hash,
};
use chip_sketch::{RectAnchorMode, SketchEntity, SketchEntityEntry, SketchLayer};
use chip_tools::default_starter_tool_library;

use crate::panels::{
    diagnostics::show_diagnostics_panel_with_session,
    operation_inspector::toolpath_inspector_card::{
        query_toolpath_inspection, show_toolpath_inspector_card,
    },
    sketch_inspector::dimension_inspector_card::{
        query_sketch_inspection, show_sketch_dimension_inspector_card,
    },
};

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

fn sample_project_with_toolpath_and_sketch() -> (ProjectSession, ToolpathCache) {
    let lib = default_starter_tool_library();
    let flat_6mm = lib.tools[0].clone();

    let mut project = ProjectDocument::new("Toolpath & Sketch Inspector Test");
    project.tools = vec![flat_6mm.clone()];

    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(120.0),
        depth_y: ParamLength::from_mm(80.0),
        height_z: ParamLength::from_mm(20.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    let mut op = Operation::new("op_pocket", "Pocket Rough", OperationKind::Pocket2D);
    op.tool_id = Some(flat_6mm.id.clone());
    setup.operations.push(op);
    project.setups = vec![setup];

    let mut sketch = SketchLayer::new("sketch_1", "Front Panel Sketch", "setup_1");
    sketch.entities.push(SketchEntityEntry {
        id: "ent_rect".to_string(),
        name: "Outer Frame".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Rectangle {
            anchor: RectAnchorMode::Center,
            x: ParamLength::from_mm(0.0),
            y: ParamLength::from_mm(0.0),
            width: ParamLength::from_mm(80.0),
            height: ParamLength::from_mm(50.0),
            corner_radius: ParamLength::from_mm(2.0),
            rotation_deg: 0.0,
        },
    });
    sketch.entities.push(SketchEntityEntry {
        id: "ent_hole".to_string(),
        name: "Center Bore".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Circle {
            center_x: ParamLength::from_mm(0.0),
            center_y: ParamLength::from_mm(0.0),
            center_xy: None,
            diameter: ParamLength::from_mm(12.0),
        },
    });
    sketch.rebuild_regions(None);
    project.sketches.push(sketch);

    let mut cache = ToolpathCache::new(8);
    let mut b = ToolpathBuilder::new("pocket");
    b.rapid_to(DVec3::new(-20.0, -10.0, 10.0));
    b.linear_to(DVec3::new(-20.0, -10.0, -2.0), 250.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(20.0, -10.0, -2.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(20.0, 10.0, -2.0), 650.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-20.0, 10.0, -2.0), 800.0, MotionRole::Cut);
    b.linear_to(DVec3::new(-20.0, -10.0, -2.0), 800.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(-20.0, -10.0, 10.0));
    let tp = Arc::new(b.finish());
    let hk = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    cache.insert("op_pocket".to_string(), hk, tp);

    (ProjectSession::new(project), cache)
}

#[test]
fn toolpath_inspector_and_sketch_inspector_cards_render_and_stabilize() {
    let (session, cache) = sample_project_with_toolpath_and_sketch();
    let lib = default_starter_tool_library();
    let qctx = QueryContext::empty()
        .with_toolpath_cache(&cache, 1)
        .with_tool_library(&lib);

    let tp_rep = query_toolpath_inspection(&session, 0, 0, true, &qctx);
    assert!(tp_rep.is_ok(), "InspectToolpath failed: {tp_rep:?}");

    let sk_rep = query_sketch_inspection(&session, "sketch_1", Some((0, 1)), Some(0), &qctx);
    assert!(sk_rep.is_ok(), "InspectSketch failed: {sk_rep:?}");

    let ctx = egui::Context::default();
    let mut heights = Vec::new();
    let mut texts = Vec::new();

    for _ in 0..9 {
        let mut h = 0.0_f32;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(460.0, 920.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let resp = ui.vertical(|ui| {
                        show_toolpath_inspector_card(
                            ui,
                            0,
                            0,
                            Some(&tp_rep),
                            DisplayUnit::Millimeter,
                            true,
                        );
                        show_sketch_dimension_inspector_card(
                            ui,
                            0,
                            Some(&sk_rep),
                            DisplayUnit::Millimeter,
                            true,
                        );
                    });
                    h = resp.response.rect.height();
                });
            },
        );
        out.textures_delta.clear();
        heights.push(h);
        texts.clear();
        collect_texts(&out.shapes, &mut texts);
    }

    let settled = heights[2];
    for &h in &heights[3..] {
        assert!(
            (h - settled).abs() <= 1.0,
            "Toolpath & Sketch inspector cards height crept: {heights:?}"
        );
    }

    assert!(
        texts
            .iter()
            .any(|t| t.contains("Toolpath Geometry & Clearance Inspector")),
        "missing Toolpath Inspector heading: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Climb") && t.contains("Conv")),
        "missing Climb/Conv share readout: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Slowdowns:")),
        "missing Feed Modulation slowdown readout: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Sketch Dimension & Topology Inspector")),
        "missing Sketch Dimension Inspector heading: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("inner island(s)")),
        "missing closed regions & inner islands readout: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Center Bore")),
        "missing evaluated entity Center Bore readout: {texts:?}"
    );
}

#[test]
fn diagnostics_panel_renders_extended_toolpath_summary_via_project_query() {
    let (session, cache) = sample_project_with_toolpath_and_sketch();
    let lib = default_starter_tool_library();
    let ctx = egui::Context::default();
    let logs = vec!["Generated 1 operation.".to_string()];

    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280.0, 520.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_diagnostics_panel_with_session(
                    ui, &session, 0, &lib, &cache, 1, None, None, None, &logs, None,
                );
            });
        },
    );
    out.textures_delta.clear();
    let mut texts = Vec::new();
    collect_texts(&out.shapes, &mut texts);

    assert!(
        texts.iter().any(|t| t.contains("G0") && t.contains("G1")),
        "expected G0/G1 move-type counts in Diagnostics: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Feed ") && t.contains("Lifts ")),
        "expected min/max Feed & rapid Lifts in Diagnostics: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Bounds X[")),
        "expected XYZ Bounds row in Diagnostics: {texts:?}"
    );
}

#[test]
fn toolpath_and_sketch_inspector_cards_render_negative_error_banners() {
    let (session, _cache) = sample_project_with_toolpath_and_sketch();
    let empty_qctx = QueryContext::empty();
    let bad_tp = query_toolpath_inspection(&session, 0, 0, true, &empty_qctx);
    let bad_sk = query_sketch_inspection(&session, "does_not_exist", None, Some(0), &empty_qctx);
    assert!(bad_tp.is_err());
    assert!(bad_sk.is_err());

    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(460.0, 500.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_toolpath_inspector_card(
                    ui,
                    0,
                    0,
                    Some(&bad_tp),
                    DisplayUnit::Millimeter,
                    true,
                );
                show_sketch_dimension_inspector_card(
                    ui,
                    0,
                    Some(&bad_sk),
                    DisplayUnit::Millimeter,
                    true,
                );
            });
        },
    );
    out.textures_delta.clear();
    let mut texts = Vec::new();
    collect_texts(&out.shapes, &mut texts);
    assert!(
        texts.iter().any(|t| t.contains("ungenerated-operation")),
        "expected ungenerated-operation error banner: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("sketch-not-found")),
        "expected sketch-not-found error banner: {texts:?}"
    );
}
