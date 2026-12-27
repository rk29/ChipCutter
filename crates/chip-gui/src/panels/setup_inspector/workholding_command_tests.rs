#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Focused GUI command-adoption tests for Workholding Fixtures, Modular Fixture-Plate Hardware,
//! and Workholding Automation Wizards (`D4`).

use std::sync::Arc;

use chip_cad::{CadKernel as _, MonstertruckKernel};
use chip_cam::{
    FixtureBody, FixtureKind, FixturePlateClamp, FixturePlatePin, FixturePlatePreset, GridCoord,
    Operation, OperationKind, OperationStatus, PinWcsZDatum, RestMachiningMode, Setup,
    SharedAvoidRegion, WcsOriginMode, WorkOffsetSlot,
};
use chip_fixtures::sample_machined_plate_step;
use chip_math::DEFAULT_TESS_CHORD_TOL_MM;
use chip_project::{
    CommandOutcome, FixturePlateWorkflowConfig, FlipJigConfig, ProjectCommand, ProjectDocument,
    ProjectSession, SoftJawConfig, ToolpathCache,
};

use crate::{
    app::ChipCutterApp,
    panels::{
        SetupTab, ViewportPickMode,
        browser::move_fixture_to_slot,
        setup_inspector::{
            FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector,
            tests::{click_at, find_text_center},
        },
        workholding_wizards::{
            FixturePlateWizardModalState, FlipJigWizardModalState, SoftJawWizardModalState,
        },
    },
    theme::{AppTheme, apply_theme},
};

fn make_workholding_carryover_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("D4 Workholding Command Test");

    let mut plate = FixtureBody::default_fixture_plate(
        "plate_1",
        "SMW 20mm Plate",
        FixturePlatePreset::SmwMetric20mm,
    );
    if let FixtureKind::FixturePlate { pins, clamps, .. } = &mut plate.kind {
        pins.push(FixturePlatePin::new(
            "pin_1",
            "Datum Pin 1",
            GridCoord::new(1, 0),
            6.0,
            6.0,
            true,
        ));
        clamps.push(FixturePlateClamp::default_at(
            "clamp_1",
            "Clamp 1",
            GridCoord::new(0, 0),
            0.0,
            6.0,
        ));
    }
    let vise = FixtureBody::default_vise("vise_1", "Shop Vise");
    doc.setups[0].fixtures = vec![plate, vise];
    doc.setups[0].wcs.origin = WcsOriginMode::FixtureDatumPin {
        fixture_id: "plate_1".to_string(),
        pin_id: "pin_1".to_string(),
        z_datum: PinWcsZDatum::PlateTop,
    };

    let mut op1 = Operation::new("op_1", "Rough Top", OperationKind::Pocket2D);
    op1.avoid.fixture_ids = vec!["plate_1".to_string(), "vise_1".to_string()];
    op1.avoid.shared_region_ids = vec!["ko_shared".to_string()];
    op1.runtime_status = OperationStatus::Clean;

    let mut op1_rest = Operation::new("op_1_rest", "Rest Top", OperationKind::Pocket2D);
    op1_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op1_rest.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations = vec![op1, op1_rest];

    let mut shared = SharedAvoidRegion::new("ko_shared", "Shared Plate Keepout");
    shared.fixture_ids = vec!["plate_1".to_string()];
    doc.avoid_regions.push(shared);

    // Setup 2 carries over from Setup 1 and links the shared keep-out region
    let mut setup2 = Setup::new("setup_2", "Setup 2 (Carryover)", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op_2", "Face Bottom", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations = vec![op2];
    doc.setups.push(setup2);

    // Setup 3 is unrelated to Setup 1 carryover, but links `ko_shared` with a downstream Rest op
    let mut setup3 = Setup::new("setup_3", "Setup 3 (Shared KO)", WorkOffsetSlot::G56);
    let mut op3 = Operation::new("op_3", "Contour S3", OperationKind::Contour2D);
    op3.avoid.shared_region_ids = vec!["ko_shared".to_string()];
    op3.runtime_status = OperationStatus::Clean;
    let mut op3_rest = Operation::new("op_3_rest", "Rest S3", OperationKind::Pocket2D);
    op3_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op3_rest.runtime_status = OperationStatus::Clean;
    setup3.operations = vec![op3, op3_rest];
    doc.setups.push(setup3);

    ProjectSession::new(doc)
}

fn pump_fixtures_tab(
    ctx: &egui::Context,
    doc_session: &mut ProjectSession,
    selected_fixture_idx: &mut Option<usize>,
    time: &mut f64,
    events: Vec<egui::Event>,
) -> Vec<egui::epaint::ClippedShape> {
    *time += 0.1;
    let mut tab = SetupTab::Fixtures;
    let mut pick_mode = ViewportPickMode::InspectEntity;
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
                egui::vec2(480.0, 2200.0),
            )),
            time: Some(*time),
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
                        cad_doc: None,
                        resolved: None,
                        resolved_fixtures: &[],
                        fixture_safety: FixtureSafetySummary::default(),
                        tab: &mut tab,
                        pick_mode: &mut pick_mode,
                        selected_fixture_idx,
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
                        multi_part: None,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    out.shapes
}

#[test]
fn remove_fixture_prunes_op_keepout_and_wcs_datum_pin_with_carryover_dirtying_and_undo() {
    let mut session = make_workholding_carryover_session();

    let out = session
        .execute(ProjectCommand::RemoveFixture {
            setup_idx: 0,
            fixture_idx: 0,
        })
        .expect("RemoveFixture must succeed");
    assert!(matches!(
        out,
        CommandOutcome::FixtureRemoved {
            cleared_wcs_pin_datum: true,
            remaining_fixtures: 1,
            ..
        }
    ));

    // Verify op.avoid, shared keep-out, WCS origin reset, carryover dirtying, and cross-setup Rest dirtying
    assert_eq!(session.doc().setups[0].fixtures.len(), 1);
    assert_eq!(session.doc().setups[0].fixtures[0].id, "vise_1");
    assert_eq!(
        session.doc().setups[0].operations[0].avoid.fixture_ids,
        vec!["vise_1".to_string()]
    );
    assert!(session.doc().avoid_regions[0].fixture_ids.is_empty());
    assert!(
        matches!(
            session.doc().setups[0].wcs.origin,
            WcsOriginMode::StockBoxPoint { .. }
        ),
        "WCS origin referencing deleted fixture plate must reset to StockBoxPoint"
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "downstream carryover Setup 2 must be marked Dirty"
    );
    assert_eq!(
        session.doc().setups[2].operations[0].runtime_status,
        OperationStatus::Dirty,
        "cross-setup op linked to pruned shared keep-out must be marked Dirty"
    );
    assert_eq!(
        session.doc().setups[2].operations[1].runtime_status,
        OperationStatus::Dirty,
        "downstream Rest Machining dependent on cross-setup op must be marked Dirty"
    );

    // Single Undo restores fixture, WCS datum pin, op/keepout refs, and Clean states
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].fixtures.len(), 2);
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { ref fixture_id, .. } if fixture_id == "plate_1"
    ));
    assert_eq!(
        session.doc().avoid_regions[0].fixture_ids,
        vec!["plate_1".to_string()]
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn fixtures_tab_and_browser_duplicate_fixture_unify_insertion_at_idx_plus_1_and_naming() {
    let mut session = make_workholding_carryover_session();
    let ctx = egui::Context::default();
    let mut sel = Some(1usize);
    let mut time = 1.0;

    // Duplicate fixture 0 via ProjectCommand::DuplicateFixture (matching Browser & Fixtures Tab)
    let out = session
        .execute(ProjectCommand::DuplicateFixture {
            setup_idx: 0,
            fixture_idx: 0,
        })
        .expect("DuplicateFixture must succeed");
    let CommandOutcome::FixtureDuplicated {
        new_idx, new_name, ..
    } = out
    else {
        panic!("expected FixtureDuplicated");
    };
    assert_eq!(
        new_idx, 1,
        "duplicate must insert deterministically at idx + 1"
    );
    assert_eq!(new_name, "SMW 20mm Plate (Copy)");
    assert_eq!(session.doc().setups[0].fixtures.len(), 3);
    assert_eq!(
        session.doc().setups[0].fixtures[1].name,
        "SMW 20mm Plate (Copy)"
    );
    assert_eq!(session.doc().setups[0].fixtures[2].id, "vise_1");
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "duplicating fixture must mark downstream carryover setup Dirty"
    );

    // Reorder via `move_fixture_to_slot` (browser/drag_reorder.rs) updates selection & Undo
    let moved = move_fixture_to_slot(&mut session, 0, 1, 3, &mut sel);
    assert_eq!(moved, Some(2));
    assert_eq!(sel, Some(2));
    assert_eq!(
        session.doc().setups[0].fixtures[2].name,
        "SMW 20mm Plate (Copy)"
    );

    // Undo reorder, then Undo duplicate
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].fixtures[1].name,
        "SMW 20mm Plate (Copy)"
    );
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].fixtures.len(), 2);

    // Verify Fixtures Tab "+ Spoilboard" quick-add executes AddFixture cleanly via UI click
    let _ = pump_fixtures_tab(&ctx, &mut session, &mut sel, &mut time, Vec::new());
    let shapes = pump_fixtures_tab(&ctx, &mut session, &mut sel, &mut time, Vec::new());
    let add_pt = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "+ Spoilboard"))
        .expect("+ Spoilboard button must render in Fixtures tab");
    let _ = pump_fixtures_tab(&ctx, &mut session, &mut sel, &mut time, click_at(add_pt));
    assert_eq!(session.doc().setups[0].fixtures.len(), 3);
    assert_eq!(sel, Some(2));
    assert_eq!(session.undo_len(), 1);
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
}

#[test]
fn plate_hardware_remove_resets_wcs_datum_pin_and_pipeline_records_undo() {
    let mut session = make_workholding_carryover_session();

    // Removing pin_1 via RemovePlateHardware resets FixtureDatumPin WCS origin to StockBoxPoint
    let out = session
        .execute(ProjectCommand::RemovePlateHardware {
            setup_idx: 0,
            fixture_idx: 0,
            hardware_id: "pin_1".to_string(),
        })
        .expect("RemovePlateHardware must succeed");
    assert!(matches!(
        out,
        CommandOutcome::PlateHardwareRemoved {
            cleared_wcs_pin_datum: true,
            ..
        }
    ));
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::StockBoxPoint { .. }
    ));
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert!(matches!(
        session.doc().setups[0].wcs.origin,
        WcsOriginMode::FixtureDatumPin { ref pin_id, .. } if pin_id == "pin_1"
    ));

    // Verify headless_api/fixture_plate.rs & pipeline.rs plate mutations record Undo (no dropped _history!)
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let f_idx = app
        .add_fixture_plate_headless(0, FixturePlatePreset::SmwMetric20mm)
        .expect("add_fixture_plate_headless must succeed");
    let _ = app
        .add_plate_pin_headless(
            0,
            f_idx,
            FixturePlatePin::new("pin_a", "Pin A", GridCoord::new(1, 0), 6.0, 6.0, true),
            true,
        )
        .expect("add_plate_pin_headless must succeed");
    let _ = app
        .add_plate_clamp_headless(
            0,
            f_idx,
            FixturePlateClamp::default_at("clamp_a", "Clamp A", GridCoord::new(0, 0), 0.0, 6.0),
            true,
        )
        .expect("add_plate_clamp_headless must succeed");
    // Seed an operation with a local keep-out fixture so PromoteLocalKeepOutToShared succeeds
    app.add_operation(OperationKind::Facing);
    let mut op = app.project().setups[0].operations[0].clone();
    op.avoid
        .fixture_ids
        .push(app.project().setups[0].fixtures[f_idx].id.clone());
    app.tab_manager
        .active_tab_mut()
        .unwrap()
        .execute_command(ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 0,
            operation: Box::new(op),
            undo_label: None,
            embed_tools: Vec::new(),
        })
        .expect("UpdateOperationConfig must succeed");
    let undo_before = app.undo_len();
    let (_, _, _, pin_ok, clamp_ok, rm_ok) = app
        .mutate_keepout_and_plate_hardware_headless(
            0,
            0,
            f_idx,
            FixturePlatePin::new("pin_a", "Pin A Moved", GridCoord::new(3, 0), 6.0, 6.0, true),
            FixturePlateClamp::default_at(
                "clamp_a",
                "Clamp A Rot",
                GridCoord::new(2, 0),
                90.0,
                6.0,
            ),
            "clamp_a",
        )
        .expect("plate hardware mutations must succeed");
    assert!(pin_ok && clamp_ok && rm_ok);
    assert!(
        app.undo_len() > undo_before,
        "headless_api/pipeline.rs plate hardware updates & removal must record Undo snapshots"
    );
}

#[test]
fn workholding_wizards_execute_via_session_with_unique_ids_undo_and_layout_stability() {
    let step = sample_machined_plate_step().unwrap();
    let doc = MonstertruckKernel
        .load_step_bytes("plate.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .unwrap();

    // 1. Repeated headless wizard execution via ChipCutterApp yields unique IDs + clean Undo
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    app.install_headless_scene(
        ProjectDocument::new("D4 Wizard Commands"),
        Arc::new(doc.clone()),
        1,
        ToolpathCache::new(16),
        0,
    );

    let _ = app
        .run_flip_jig_wizard_headless(FlipJigConfig::default())
        .expect("Flip-Jig wizard #1 must succeed");
    let count_after_fj1 = app.project().setups.len();
    assert!(count_after_fj1 >= 2);
    let _ = app
        .run_soft_jaw_wizard_headless(SoftJawConfig::default())
        .expect("Soft-Jaw wizard must succeed");
    assert_eq!(app.project().setups.len(), count_after_fj1 + 1);
    let _ = app
        .run_fixture_plate_wizard_headless(FixturePlateWorkflowConfig::default())
        .expect("Fixture-Plate wizard must succeed");
    // Verify all setup IDs across all 3 wizards are strictly unique
    let ids: Vec<&str> = app.project().setups.iter().map(|s| s.id.as_str()).collect();
    let uniq: std::collections::BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(
        ids.len(),
        uniq.len(),
        "wizard setup IDs must never collide: {ids:?}"
    );

    // Undo unwinds wizard applications cleanly
    let before_undo = app.project().setups.len();
    assert!(app.undo_headless());
    assert!(app.project().setups.len() < before_undo);

    // 2. Multi-frame headless egui stability check (<= 1.0 px drift over 10 frames) for all 3 wizards
    for theme in [AppTheme::Dark, AppTheme::Light] {
        let mut session = ProjectSession::new(ProjectDocument::new("Wizard Layout Stability"));

        for kind in 0..3u8 {
            let wctx = egui::Context::default();
            apply_theme(&wctx, theme);
            let mut fj = FlipJigWizardModalState::default();
            let mut sj = SoftJawWizardModalState::default();
            let mut fp = FixturePlateWizardModalState::default();
            match kind {
                0 => fj.open_for_setup(0),
                1 => sj.open_for_setup(0),
                _ => fp.open_for_setup(0),
            }
            let expected_id = match kind {
                0 => "chipcutter_flip_jig_wizard_modal",
                1 => "chipcutter_soft_jaw_wizard_modal",
                _ => "chipcutter_fixture_plate_wizard_modal",
            };
            let mut settled: Option<egui::Vec2> = None;
            for frame in 0..10 {
                let mut out = wctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(1200.0, 960.0),
                        )),
                        time: Some(frame as f64 * 0.016),
                        ..Default::default()
                    },
                    |ui| match kind {
                        0 => {
                            let _ = fj.show(ui.ctx(), &mut session, &doc);
                        }
                        1 => {
                            let _ = sj.show(ui.ctx(), &mut session, &doc);
                        }
                        _ => {
                            let _ = fp.show(ui.ctx(), &mut session, &doc);
                        }
                    },
                );
                out.textures_delta.clear();
                let rect = wctx.memory(|m| m.area_rect(egui::Id::unique(expected_id)));
                let sz = rect.expect("wizard modal area rect must exist").size();
                if frame == 3 {
                    settled = Some(sz);
                } else if frame > 3
                    && let Some(base) = settled
                {
                    let dx = (sz.x - base.x).abs();
                    let dy = (sz.y - base.y).abs();
                    assert!(
                        dx <= 1.0 && dy <= 1.0,
                        "wizard modal {expected_id} ({theme:?}) frame {frame} drifted ({dx:.2}, {dy:.2}) px"
                    );
                }
            }
        }
    }
}
