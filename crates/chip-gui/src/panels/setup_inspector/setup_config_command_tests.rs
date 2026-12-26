#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Focused Phase 55 (`p55-m2`) GUI command-adoption tests for Setup Configuration (`D1`) and
//! Keep-Out / Shared Avoid Regions (`D3`), placed in a sibling module to keep
//! `setup_inspector/tests.rs` untouched under the 2,500 LOC guardrail.

use chip_cam::{
    AxisAnchor, BoxAnchor27, Operation, OperationKind, OperationStatus, RestMachiningMode,
    RotaryDriveMode, Setup, SharedAvoidRegion, StockConfig, WcsOriginMode, WorkOffsetSlot,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};

use crate::panels::{
    InspectorFocus, SetupTab, ViewportPickMode,
    browser::{CamBrowserCtx, move_avoid_region_to_slot, show_cam_browser},
    keepout_inspector::{KeepOutInspectorCtx, show_keepout_inspector},
    setup_inspector::{FixtureSafetySummary, SetupInspectorCtx, show_setup_inspector},
};

fn collect_text_rects(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    fn visit(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_owned(), t.visual_bounding_rect()));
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

fn click_events(pos: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(pos),
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        },
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        },
    ]
}

fn make_two_setup_carryover_session() -> ProjectSession {
    let mut doc = ProjectDocument::new("P55 D1 Carryover Test");
    let mut op1 = Operation::new("op_1", "Rough Top", OperationKind::Pocket2D);
    op1.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations = vec![op1];

    let mut setup2 = Setup::new("setup_2", "Setup 2 (Bottom)", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut op2 = Operation::new("op_2", "Face Bottom", OperationKind::Facing);
    op2.runtime_status = OperationStatus::Clean;
    setup2.operations = vec![op2];
    doc.setups.push(setup2);

    ProjectSession::new(doc)
}

fn pump_setup_inspector(
    ctx: &egui::Context,
    doc_session: &mut ProjectSession,
    setup_idx: usize,
    tab: &mut SetupTab,
    time: &mut f64,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    *time += 0.2;
    let mut pick_mode = ViewportPickMode::InspectEntity;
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
                egui::vec2(460.0, 2400.0),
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
                        setup_idx,
                        project_dir: None,
                        cad_doc: None,
                        resolved: None,
                        resolved_fixtures: &[],
                        fixture_safety: FixtureSafetySummary::default(),
                        tab,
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
                        multi_part: None,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    collect_text_rects(&out.shapes)
}

#[test]
fn setup_inspector_wcs_flip_dirties_downstream_carryover_setup_and_undoes_atomically() {
    let ctx = egui::Context::default();
    let mut session = make_two_setup_carryover_session();
    let mut tab = SetupTab::Wcs;
    let mut time = 1.0;

    let _ = pump_setup_inspector(&ctx, &mut session, 0, &mut tab, &mut time, Vec::new());
    let rects = pump_setup_inspector(&ctx, &mut session, 0, &mut tab, &mut time, Vec::new());
    let flip_z_pos = rects
        .iter()
        .find(|(t, _)| t == "Invert Spindle (+Z)")
        .expect("Setup Inspector [WCS & Post] must render 'Invert Spindle (+Z)' toggle")
        .1
        .center();

    let _ = pump_setup_inspector(
        &ctx,
        &mut session,
        0,
        &mut tab,
        &mut time,
        click_events(flip_z_pos),
    );

    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "Active Setup 1 op must become Dirty after WCS orientation edit"
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "Downstream carryover Setup 2 op must be transitively invalidated via ConfigureSetupWcs"
    );
    assert!(session.can_undo());
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn setup_inspector_post_profile_change_preserves_clean_status_and_supports_undo() {
    let ctx = egui::Context::default();
    let mut session = make_two_setup_carryover_session();
    let mut tab = SetupTab::Wcs;
    let mut time = 1.0;

    let _ = pump_setup_inspector(&ctx, &mut session, 0, &mut tab, &mut time, Vec::new());
    let rects = pump_setup_inspector(&ctx, &mut session, 0, &mut tab, &mut time, Vec::new());
    let post_cb = rects
        .iter()
        .find(|(t, _)| t.contains("GRBL 1.1"))
        .expect("Setup Inspector must show active GRBL post profile ComboBox")
        .1
        .center();

    let _ = pump_setup_inspector(
        &ctx,
        &mut session,
        0,
        &mut tab,
        &mut time,
        click_events(post_cb),
    );
    let popup = pump_setup_inspector(&ctx, &mut session, 0, &mut tab, &mut time, Vec::new());
    let linuxcnc_pos = popup
        .iter()
        .find(|(t, _)| t.contains("(linuxcnc)"))
        .expect("Post Profile popup must list LinuxCNC")
        .1
        .center();
    let _ = pump_setup_inspector(
        &ctx,
        &mut session,
        0,
        &mut tab,
        &mut time,
        click_events(linuxcnc_pos),
    );

    assert_eq!(session.doc().setups[0].post_profile, "linuxcnc");
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean,
        "Changing post profile must preserve Clean status on Setup 1"
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean,
        "Changing post profile must preserve Clean status on downstream carryover Setup 2"
    );
    assert!(session.undo().is_some());
    assert_eq!(session.doc().setups[0].post_profile, "grbl");
}

#[test]
fn viewport_27pt_wcs_anchor_click_command_invalidates_active_and_carryover_setups() {
    let mut session = make_two_setup_carryover_session();
    let mut next_wcs = session.doc().setups[0].wcs.clone();
    next_wcs.origin = WcsOriginMode::StockBoxPoint {
        anchor: BoxAnchor27 {
            x: AxisAnchor::Center,
            y: AxisAnchor::Center,
            z: AxisAnchor::Max,
        },
    };
    let out = session
        .execute(ProjectCommand::ConfigureSetupWcs {
            setup_idx: 0,
            wcs_slot: None,
            wcs: Some(Box::new(next_wcs)),
            heights: None,
            emit_probe_datum_macro: None,
        })
        .expect("27-point WCS anchor update must succeed");

    match out {
        CommandOutcome::SetupWcsConfigured {
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert!(invalidated_setup_ids.contains(&"setup_1".to_string()));
            assert!(invalidated_setup_ids.contains(&"setup_2".to_string()));
            assert!(invalidated_op_ids.contains(&"op_1".to_string()));
            assert!(invalidated_op_ids.contains(&"op_2".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn setup_d1_commands_reject_invalid_stock_and_carryover_cycle_without_undo() {
    let mut session = make_two_setup_carryover_session();

    // Negative stock offset rejected with zero Undo
    let bad_stock = StockConfig::RelativeBox {
        side_pos_x: ParamLength::from_mm(-1.0),
        side_neg_x: ParamLength::from_mm(0.0),
        side_pos_y: ParamLength::from_mm(0.0),
        side_neg_y: ParamLength::from_mm(0.0),
        top_offset_z: ParamLength::from_mm(0.0),
        bottom_offset_z: ParamLength::from_mm(0.0),
        symmetric_xy: false,
        sheet_thickness_z: ParamLength::from_mm(12.0),
        round_increment_mm: None,
    };
    assert!(matches!(
        session.execute(ProjectCommand::ConfigureSetupStock {
            setup_idx: 0,
            stock: Some(bad_stock),
            stock_transform: None,
        }),
        Err(CommandError::InvalidStockConfig { .. })
    ));
    assert!(!session.can_undo());

    // Carryover cycle (setup_1 -> setup_2 -> setup_1) rejected with zero Undo
    assert!(matches!(
        session.execute(ProjectCommand::SetSetupCarryover {
            setup_idx: 0,
            carryover_from_setup_id: Some("setup_2".to_string()),
        }),
        Err(CommandError::CarryoverCycle { .. })
    ));
    assert!(!session.can_undo());
    assert_eq!(session.doc().setups[0].carryover_from_setup_id, None);

    // Rotary Simultaneous4Axis succeeds & invalidates carryover Setup 2
    let mut rot = session.doc().setups[0].rotary.clone();
    rot.mode = RotaryDriveMode::Simultaneous4Axis;
    assert!(
        session
            .execute(ProjectCommand::ConfigureSetupRotary {
                setup_idx: 0,
                rotary: rot,
            })
            .is_ok()
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );
}

#[test]
fn keepout_inspector_and_browser_scope_rest_invalidation_and_undo_atomically() {
    let ctx = egui::Context::default();
    let mut doc = ProjectDocument::new("P55 D3 Keep-Out GUI Test");

    // Setup 1: op_rough (links avoid_1), op_rest (Rest FromPrecedingOperations), op_unlinked (stays Clean!)
    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.avoid.shared_region_ids.push("avoid_1".to_string());
    op_rough.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op_rest.runtime_status = OperationStatus::Clean;

    let mut op_other_setup = Operation::new("op_s2", "Setup 2 Face", OperationKind::Facing);
    op_other_setup.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op_rough, op_rest];
    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    setup2.operations = vec![op_other_setup];
    doc.setups.push(setup2);

    doc.avoid_regions
        .push(SharedAvoidRegion::new("avoid_1", "Toe Clamp"));
    doc.avoid_regions
        .push(SharedAvoidRegion::new("avoid_2", "Vise Stop"));

    let mut session = ProjectSession::new(doc);
    let eval_ctx = EvalContext::new(session.doc().display_units);
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut editing_id = Some("avoid_1".to_string());
    let mut focus = InspectorFocus::KeepOutRegion { region_idx: 0 };
    let mut time = 1.0_f64;

    let run_keepout = |sess: &mut ProjectSession,
                       pick_mode: &mut ViewportPickMode,
                       editing_id: &mut Option<String>,
                       focus: &mut InspectorFocus,
                       t: &mut f64,
                       events: Vec<egui::Event>| {
        *t += 0.2;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1200.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_keepout_inspector(
                        ui,
                        KeepOutInspectorCtx {
                            doc_session: sess,
                            region_idx: 0,
                            active_setup_idx: 0,
                            eval_ctx: &eval_ctx,
                            pick_mode,
                            editing_shared_avoid_id: editing_id,
                            focus,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        collect_text_rects(&out.shapes)
    };

    // 1. Toggle "Suppress region" in Keep-Out Inspector -> marks op_rough + op_rest Dirty, leaves Setup 2 Clean!
    let _ = run_keepout(
        &mut session,
        &mut pick_mode,
        &mut editing_id,
        &mut focus,
        &mut time,
        Vec::new(),
    );
    let rects = run_keepout(
        &mut session,
        &mut pick_mode,
        &mut editing_id,
        &mut focus,
        &mut time,
        Vec::new(),
    );
    let suppress_pos = rects
        .iter()
        .find(|(t, _)| t == "Suppress region")
        .expect("Keep-Out Inspector must render 'Suppress region' checkbox")
        .1
        .center();
    let _ = run_keepout(
        &mut session,
        &mut pick_mode,
        &mut editing_id,
        &mut focus,
        &mut time,
        click_events(suppress_pos),
    );
    assert!(session.doc().avoid_regions[0].suppressed);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "Downstream Rest Machining op must be marked Dirty when linked keep-out changes"
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean,
        "Unrelated Setup 2 must stay Clean"
    );
    assert!(session.undo().is_some());
    assert!(!session.doc().avoid_regions[0].suppressed);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 2. Reorder shared keep-out via Browser drag helper -> atomic Undo + focus remap
    let moved = move_avoid_region_to_slot(&mut session, 1, 0, &mut focus);
    assert_eq!(moved, Some(0));
    assert_eq!(session.doc().avoid_regions[0].id, "avoid_2");
    assert_eq!(focus, InspectorFocus::KeepOutRegion { region_idx: 1 });
    assert!(session.undo().is_some());
    assert_eq!(session.doc().avoid_regions[0].id, "avoid_1");

    // 3. Delete shared keep-out from Keep-Out Inspector -> prunes links, dirties op_rough + op_rest, leaves Setup 2 Clean
    focus = InspectorFocus::KeepOutRegion { region_idx: 0 };
    let rects_del = run_keepout(
        &mut session,
        &mut pick_mode,
        &mut editing_id,
        &mut focus,
        &mut time,
        Vec::new(),
    );
    let del_pos = rects_del
        .iter()
        .find(|(t, _)| t == "Delete")
        .expect("Keep-Out Inspector must render 'Delete' button")
        .1
        .center();
    let _ = run_keepout(
        &mut session,
        &mut pick_mode,
        &mut editing_id,
        &mut focus,
        &mut time,
        click_events(del_pos),
    );
    assert_eq!(session.doc().avoid_regions.len(), 1);
    assert!(
        session.doc().setups[0].operations[0]
            .avoid
            .shared_region_ids
            .is_empty()
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Clean
    );
    assert!(session.undo().is_some());
    assert_eq!(session.doc().avoid_regions.len(), 2);

    // 4. Verify CAM Browser renders Keep-Out Regions cleanly with ProjectSession
    let tools = chip_tools::default_starter_tool_library();
    let tp_cache = chip_project::ToolpathCache::new(4);
    let empty_parts = std::collections::BTreeMap::new();
    let mut active_setup_idx = 0;
    let mut setup_tab = SetupTab::Wcs;
    let mut op_tab = crate::panels::OperationTab::Tool;
    let mut hidden_ops = std::collections::HashSet::new();
    let mut sel_ent = None;
    let mut sel_fix = None;
    let mut sel_part = None;
    let mut browser_out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320.0, 900.0),
            )),
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_cam_browser(
                    ui,
                    CamBrowserCtx {
                        doc_session: &mut session,
                        global_tools: &tools,
                        active_machine: None,
                        resolved_active_setup: None,
                        toolpath_cache: &tp_cache,
                        cad_doc: None,
                        part_cads: &empty_parts,
                        cad_revision: 0,
                        active_setup_idx: &mut active_setup_idx,
                        focus: &mut focus,
                        setup_tab: &mut setup_tab,
                        op_tab: &mut op_tab,
                        pick_mode: &mut pick_mode,
                        hidden_operation_ids: &mut hidden_ops,
                        editing_shared_avoid_id: &mut editing_id,
                        selected_sketch_entity_idx: &mut sel_ent,
                        selected_fixture_idx: &mut sel_fix,
                        selected_setup_part: &mut sel_part,
                    },
                );
            });
        },
    );
    browser_out.textures_delta.clear();
    let browser_texts = collect_text_rects(&browser_out.shapes);
    assert!(
        browser_texts
            .iter()
            .any(|(t, _)| t.contains("Keep-Out Regions (2)")),
        "Browser must list both Keep-Out Regions"
    );
}
