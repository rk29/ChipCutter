//! Headless GUI unit tests for Part A2/A3, Tools B1/B3/B5, `Set Op Bottom Z` Undo round-trip,
//! multi-frame layout stability (`<= 1.0 px`), and negative query error banners.
//!
//! Lives in a sibling test file so `setup_inspector/tests.rs` (`2,498` LOC) stays untouched.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use chip_cam::{
    BoxAnchor27, FixtureBody, HeightReference, MotionRole, Operation, OperationKind, Setup,
    StockConfig, ToolpathBuilder, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_sculpted_dome_stl_bytes;
use chip_math::{DVec3, DisplayUnit, ParamLength};
use chip_project::{
    ProjectDocument, ProjectSession, QueryContext, ToolpathCache, compute_operation_input_hash,
};
use chip_sim::{
    MachineKinematicsConfig, SetupSimulationInput, SimOperationInput, SimResolution,
    SimVerificationConfig, StockCaliperProbe, run_setup_simulation,
};
use chip_tools::{CutterProfileZone, default_starter_tool_library};

use crate::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus,
        setup_inspector::{
            clearances_card::{query_setup_clearances, show_setup_clearances_card},
            resolved_summary_card::{query_setup_inspection, show_resolved_summary_card},
        },
        simulation::{SimPanelCtx, SimulationPanelState},
        tool_library::{ToolLibraryEditorState, ToolLibraryTabHeaderCtx, query_tool_profile},
    },
    viewport::{
        MeasureSourceMode, StockCaliperMode, StockCaliperState, draw_stock_caliper_overlay_card,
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

#[test]
fn setup_resolved_summary_and_clearances_cards_render_and_are_layout_stable() {
    let mut doc = ProjectDocument::new("Clearances GUI Test");
    let mut setup = Setup::new("setup_1", "Setup 1 - Vise", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(100.0),
        depth_y: ParamLength::from_mm(60.0),
        height_z: ParamLength::from_mm(25.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    setup
        .fixtures
        .push(FixtureBody::default_vise("vise_1", "Kurt 6in Vise"));
    doc.setups = vec![setup];

    let session = ProjectSession::new(doc);
    let qctx = QueryContext::empty();
    let summary = query_setup_inspection(&session, 0, &qctx);
    let clearances = query_setup_clearances(&session, 0, &qctx);
    assert!(summary.is_ok(), "summary query failed: {summary:?}");
    assert!(
        clearances.is_ok(),
        "clearances query failed: {clearances:?}"
    );

    let ctx = egui::Context::default();
    let mut heights = Vec::new();
    let mut texts = Vec::new();

    for _ in 0..9 {
        let mut h = 0.0_f32;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(440.0, 900.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let resp = ui.vertical(|ui| {
                        show_resolved_summary_card(ui, 0, &summary, DisplayUnit::Millimeter, true);
                        show_setup_clearances_card(
                            ui,
                            0,
                            &clearances,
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
            "Setup summary & clearances cards height crept: {heights:?}"
        );
    }
    assert!(
        texts.iter().any(|t| t.contains("Resolved Setup Summary")),
        "missing Resolved Setup Summary card: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Setup Layout & Workholding Clearances")),
        "missing Setup Layout & Workholding Clearances card: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("Vise Jaw Seating")),
        "missing Vise Jaw Seating readout: {texts:?}"
    );
    assert!(
        texts
            .iter()
            .any(|t| t.contains("Parallels Channel & Elevation")),
        "missing built-in Parallels readout: {texts:?}"
    );
}

#[test]
fn setup_clearances_and_summary_render_negative_error_banners() {
    let session = ProjectSession::new(ProjectDocument::new("Negative Setup Test"));
    let qctx = QueryContext::empty();
    let bad_summary = query_setup_inspection(&session, 99, &qctx);
    let bad_clearances = query_setup_clearances(&session, 99, &qctx);
    assert!(bad_summary.is_err());
    assert!(bad_clearances.is_err());

    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(420.0, 600.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                show_resolved_summary_card(ui, 99, &bad_summary, DisplayUnit::Millimeter, true);
                show_setup_clearances_card(ui, 99, &bad_clearances, DisplayUnit::Millimeter, true);
            });
        },
    );
    out.textures_delta.clear();
    let mut texts = Vec::new();
    collect_texts(&out.shapes, &mut texts);
    assert!(
        texts.iter().any(|t| t.contains("out-of-range-setup-index")),
        "expected out-of-range-setup-index error banner, got: {texts:?}"
    );
}

#[test]
fn sim_hud_single_setup_volumes_and_stock_caliper_overlay_render_and_stabilize() {
    let stl = sample_sculpted_dome_stl_bytes();
    let doc = Arc::new(
        chip_cad::load_mesh_cad_document("dome.stl", &stl, &chip_cad::MeshImportOptions::default())
            .unwrap(),
    );
    let lib = default_starter_tool_library();
    let flat_6mm = lib.tools[0].clone();

    let mut project = ProjectDocument::new("Sim Volume & Caliper Test");
    project.tools = lib.tools.clone();
    let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
    setup.wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27::TOP_CENTER,
    };
    setup.stock = StockConfig::FixedBox {
        width_x: ParamLength::from_mm(140.0),
        depth_y: ParamLength::from_mm(140.0),
        height_z: ParamLength::from_mm(45.0),
        xy_align: chip_cam::FixedBoxXyAlign::CenterXy,
        z_align: chip_cam::FixedBoxZAlign::CenterZ,
    };
    let mut op = Operation::new("op_slot", "Slot Pass", OperationKind::Facing);
    op.tool_id = Some(flat_6mm.id.clone());
    setup.operations.push(op);
    project.setups = vec![setup];

    let mut cache = ToolpathCache::new(8);
    let mut b = ToolpathBuilder::new("slot");
    b.rapid_to(DVec3::new(-25.0, 0.0, 15.0));
    b.linear_to(DVec3::new(-25.0, 0.0, -3.0), 300.0, MotionRole::Plunge);
    b.linear_to(DVec3::new(25.0, 0.0, -3.0), 600.0, MotionRole::Cut);
    b.rapid_to(DVec3::new(25.0, 0.0, 15.0));
    let tp = Arc::new(b.finish());
    let hk = compute_operation_input_hash(&project, 0, 0, 1).unwrap();
    cache.insert("op_slot".to_string(), hk, Arc::clone(&tp));

    let resolved = project.setups[0]
        .resolve(&doc, DisplayUnit::Millimeter)
        .unwrap();
    let sim = run_setup_simulation(&SetupSimulationInput {
        doc: &doc,
        setup: &resolved,
        target_bodies: &[],
        fixtures: &[],
        operations: &[SimOperationInput {
            op_id: "op_slot",
            op_name: "Slot Pass",
            tool: &flat_6mm,
            fallback_spindle_rpm: 12_000.0,
            intentional_edge_break_mm: 0.0,
            toolpath: &tp,
            source_provenance: None,
        }],
        resolution: SimResolution::Standard,
        kinematics: MachineKinematicsConfig::default(),
        verify_config: SimVerificationConfig::default(),
        initial_stock: None,
        initial_raw_volume_mm3: None,
        carried_over_from_setup: None,
        cancel: None,
        ..SetupSimulationInput::new(&doc, &resolved, &[])
    })
    .unwrap();

    // 1. Part A2: Single-Setup Volume HUD (`Initial`, `Removed`, `Remaining` mm^3)
    let mut sim_panel = SimulationPanelState::default();
    sim_panel.active_setup_idx = 0;
    sim_panel.active_result = Some(Arc::new(sim.clone()));
    let ctx = egui::Context::default();
    let mut logs = Vec::new();
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 460.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = sim_panel.show_ui(
                    ui,
                    SimPanelCtx {
                        project: &project,
                        setup_idx: 0,
                        cad_doc: Some(&doc),
                        cad_revision: 1,
                        cache: &cache,
                        project_dir: None,
                        preloaded_fixture_models: None,
                        logs: &mut logs,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    let mut hud_texts = Vec::new();
    collect_texts(&out.shapes, &mut hud_texts);
    assert!(
        hud_texts.iter().any(|t| t.contains("Stock Volume:")),
        "missing Stock Volume label in single-setup HUD: {hud_texts:?}"
    );
    assert!(
        hud_texts
            .iter()
            .any(|t| t.contains("Initial") && t.contains("mm^3")),
        "missing Initial Volume (mm^3) readout: {hud_texts:?}"
    );
    assert!(
        hud_texts
            .iter()
            .any(|t| t.contains("Removed") && t.contains("mm^3")),
        "missing Removed Volume (mm^3) readout: {hud_texts:?}"
    );
    assert!(
        hud_texts
            .iter()
            .any(|t| t.contains("Remaining") && t.contains("mm^3")),
        "missing Remaining Volume (mm^3) readout: {hud_texts:?}"
    );

    // 2. Tool B1: Simulated Stock Caliper floating overlay (Point + Zero-length Ray error)
    let mut sim_map = std::collections::BTreeMap::new();
    sim_map.insert("setup_1".to_string(), sim);
    let session = ProjectSession::new(project);
    let qctx = QueryContext::empty().with_sim_results(&sim_map);
    let pt_rep = match session
        .query(
            chip_project::ProjectQuery::ProbeSimulatedStock {
                setup_idx: 0,
                probe: StockCaliperProbe::Point {
                    point_wcs: [0.0, 0.0, 0.0],
                },
            },
            &qctx,
        )
        .unwrap()
    {
        chip_project::QueryOutcome::StockCaliper(r) => r,
        _ => panic!("expected StockCaliper"),
    };

    let mut caliper = StockCaliperState {
        source_mode: MeasureSourceMode::SimulatedStock,
        probe_mode: StockCaliperMode::Point,
        last_report: Some(pt_rep),
        last_error: Some("[zero-length-ray] ray direction must be non-zero".to_string()),
        ..Default::default()
    };
    let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0));
    let mut cal_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(vp_rect),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = draw_stock_caliper_overlay_card(
                    ui,
                    vp_rect,
                    &mut caliper,
                    true,
                    DisplayUnit::Millimeter,
                );
            });
        },
    );
    cal_out.textures_delta.clear();
    let mut cal_texts = Vec::new();
    collect_texts(&cal_out.shapes, &mut cal_texts);
    assert!(
        cal_texts.iter().any(|t| t.contains("Simulated Stock")),
        "expected Simulated Stock source toggle: {cal_texts:?}"
    );
    assert!(
        cal_texts.iter().any(|t| t.contains("Cut Depth:")),
        "expected Cut Depth readout in Stock Caliper card: {cal_texts:?}"
    );
    assert!(
        cal_texts.iter().any(|t| t.contains("zero-length-ray")),
        "expected zero-length-ray error banner: {cal_texts:?}"
    );
}

#[test]
fn tool_library_axial_dz_caliper_renders_zones_error_banner_and_stabilizes() {
    let mut lib = default_starter_tool_library();
    let project = ProjectDocument::new("Tool Caliper Test");
    let mut session = ProjectSession::new(project.clone());
    let mut logs = Vec::new();

    let tool_id = lib.tools[0].id.0.clone();
    let ok_rep = query_tool_profile(&project, &lib, &tool_id, &[2.0]).unwrap();
    assert_eq!(ok_rep.probes[0].zone, CutterProfileZone::Flute);
    let err_rep = query_tool_profile(&project, &lib, &tool_id, &[-1.5]);
    assert!(err_rep.unwrap_err().contains("negative-axial-height"));

    let mut editor = ToolLibraryEditorState::new();
    editor.caliper_dz_mm = 2.0;

    let ctx = egui::Context::default();
    let mut panel_sizes = Vec::new();
    let mut texts = Vec::new();

    for frame in 0..9 {
        if frame == 8 {
            editor.caliper_dz_mm = -1.0;
        }
        let mut panel_rect = egui::Rect::NOTHING;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 820.0),
                )),
                ..Default::default()
            },
            |ui| {
                panel_rect = egui::CentralPanel::default()
                    .show(ui, |ui| {
                        let _ = editor.show_tab_ui(
                            ui,
                            &mut lib,
                            &mut session,
                            &mut logs,
                            None,
                            ToolLibraryTabHeaderCtx::default(),
                        );
                    })
                    .response
                    .rect;
            },
        );
        out.textures_delta.clear();
        panel_sizes.push(panel_rect.size());
        if frame == 7 || frame == 8 {
            let mut f_texts = Vec::new();
            collect_texts(&out.shapes, &mut f_texts);
            if frame == 7 {
                texts = f_texts;
            } else {
                assert!(
                    f_texts.iter().any(|t| t.contains("negative-axial-height")),
                    "expected negative-axial-height error banner in Tool Library tab: {f_texts:?}"
                );
            }
        }
    }

    assert!(panel_sizes.len() >= 6);
    let modal_sizes = panel_sizes;
    let settled = modal_sizes[2];
    for sz in &modal_sizes[3..8] {
        assert!(
            (sz.x - settled.x).abs() <= 1.0 && (sz.y - settled.y).abs() <= 1.0,
            "Tool Library modal size crept: {modal_sizes:?}"
        );
    }
    assert!(
        texts.iter().any(|t| t.contains("Zone: Flute")),
        "missing Zone: Flute badge: {texts:?}"
    );
    assert!(
        texts.iter().any(|t| t.contains("R=") && t.contains("Dia=")),
        "missing R(dZ) / Dia(dZ) caliper readout: {texts:?}"
    );
}

#[test]
fn set_op_bottom_z_from_measure_executes_command_with_undo_round_trip() {
    let egui_ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&egui_ctx);
    let setup_idx = 0usize;
    let op_idx = {
        let tab = app.tab_manager.active_tab_mut().unwrap();
        let outcome = tab
            .execute_command(chip_project::ProjectCommand::AddOperation {
                setup_idx,
                kind: OperationKind::Pocket2D,
                adaptive_2d: false,
                name: Some("Pocket Test".to_string()),
                tool_library: None,
                explicit_id: None,
                tool_id: None,
            })
            .unwrap();
        match outcome {
            chip_project::CommandOutcome::OperationAdded { op_idx, .. } => op_idx,
            _ => panic!("expected OperationAdded"),
        }
    };
    let orig_bottom = app.tab_manager.active_tab().unwrap().project().setups[setup_idx].operations
        [op_idx]
        .heights
        .bottom
        .clone();

    // Focus the operation and invoke `apply_measure_bottom_z_to_focused_op` (routes through
    // `ProjectCommand::SetOperationBottomHeightWcs`)
    {
        let tab = app.tab_manager.active_tab_mut().unwrap();
        tab.selection.inspector_focus = InspectorFocus::Operation { setup_idx, op_idx };
    }
    app.apply_measure_bottom_z_to_focused_op(-8.25);

    let after = app.tab_manager.active_tab().unwrap().project().setups[setup_idx].operations
        [op_idx]
        .heights
        .bottom
        .clone();
    assert_eq!(after.reference, HeightReference::WcsOrigin);
    assert!((after.offset.value_mm - (-8.25)).abs() < 1e-9);

    // Atomic Undo restores original bottom height
    assert!(app.undo_headless());
    let undone = app.tab_manager.active_tab().unwrap().project().setups[setup_idx].operations
        [op_idx]
        .heights
        .bottom
        .clone();
    assert_eq!(undone, orig_bottom);

    // Redo restores WCS Z = -8.25
    assert!(app.redo_headless());
    let redone = app.tab_manager.active_tab().unwrap().project().setups[setup_idx].operations
        [op_idx]
        .heights
        .bottom
        .clone();
    assert_eq!(redone.reference, HeightReference::WcsOrigin);
    assert!((redone.offset.value_mm - (-8.25)).abs() < 1e-9);
}
