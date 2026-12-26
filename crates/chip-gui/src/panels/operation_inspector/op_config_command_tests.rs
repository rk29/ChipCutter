#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Focused Phase 55 (`p55-m2`) GUI command-adoption tests for Operation Configuration, Tool
//! Assignment, Holding Tabs, Machinability Advisor Fixes, and Derived Material Presets (`D2`),
//! placed in a sibling module to keep `operation_inspector/tests.rs` non-appended.

use chip_cam::{
    MachinabilityFix, ManualTabAnchor, Operation, OperationKind, OperationStatus,
    RestMachiningMode, StrategyParams, TabPlacementMode,
};
use chip_machines::builtin_carvera_machine;
use chip_math::{DVec3, ParamLength};
use chip_project::{CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use chip_tools::{
    ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID, AUTO_MATERIAL_PRESET_ID, CutterGeometry,
    ProjectMaterialSelection, Tool, ToolId, ToolLibrary, default_starter_tool_library,
};

use super::{
    OperationInspectorCtx, show_operation_inspector,
    tests::{click_pos_events, make_resolved_box_setup},
};
use crate::panels::{GeometryPickTarget, OperationTab, ViewportPickMode};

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

fn pump_op_inspector(
    ctx: &egui::Context,
    doc_session: &mut ProjectSession,
    global_tools: &ToolLibrary,
    active_machine: Option<&chip_machines::MachineDefinition>,
    tab: &mut OperationTab,
    time: &mut f64,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    *time += 0.2;
    let rs = make_resolved_box_setup();
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut pick_target = GeometryPickTarget::CuttingArea;
    let mut editing_shared_avoid_id = None;
    let mut lock_chipload = true;
    let mut show_z_planes = false;
    let mut show_reach_heatmap = false;
    let mut auto_rotate_indexed_op = true;
    let mut open_tool_manager = false;
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(460.0, 1400.0),
            )),
            time: Some(*time),
            events,
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = show_operation_inspector(
                    ui,
                    OperationInspectorCtx {
                        doc_session,
                        setup_idx: 0,
                        op_idx: 0,
                        global_tools,
                        active_machine,
                        cad_doc: None,
                        resolved_setup: Some(&rs),
                        surface_mesh: None,
                        boundary_preview: None,
                        selected_face_normal_wcs: None,
                        extracted: None,
                        tab,
                        pick_mode: &mut pick_mode,
                        pick_target: &mut pick_target,
                        editing_shared_avoid_id: &mut editing_shared_avoid_id,
                        lock_chipload: &mut lock_chipload,
                        show_z_planes: &mut show_z_planes,
                        show_reach_heatmap: &mut show_reach_heatmap,
                        force_expand_machinability: false,
                        auto_rotate_indexed_op: &mut auto_rotate_indexed_op,
                        open_tool_manager: &mut open_tool_manager,
                        sim_engine: chip_sim::SimEngineKind::TriDexel,
                    },
                );
            });
        },
    );
    out.textures_delta.clear();
    collect_text_rects(&out.shapes)
}

#[test]
fn operation_config_edit_preserves_unrelated_op_status_and_propagates_rest_invalidation() {
    let mut doc = ProjectDocument::new("P55 D2 Op Config Test");
    let tools = default_starter_tool_library();
    let flat = tools
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .unwrap()
        .clone();
    doc.ensure_tool_embedded(&flat);

    // op_unrelated stays Dirty; op_clean stays Clean; op_rough is edited; op_rest depends on op_rough!
    let mut op_unrelated_dirty = Operation::new("op_unrel_dirty", "Face", OperationKind::Facing);
    op_unrelated_dirty.tool_id = Some(flat.id.clone());
    op_unrelated_dirty.runtime_status = OperationStatus::Dirty;

    let mut op_rough = Operation::new("op_rough", "Rough Pocket", OperationKind::Pocket2D);
    op_rough.tool_id = Some(flat.id.clone());
    op_rough.runtime_status = OperationStatus::Clean;

    let mut op_unrelated_clean = Operation::new(
        "op_unrel_clean",
        "Independent Contour",
        OperationKind::Contour2D,
    );
    op_unrelated_clean.tool_id = Some(flat.id.clone());
    op_unrelated_clean.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.tool_id = Some(flat.id.clone());
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op_rest.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op_unrelated_dirty, op_rough, op_unrelated_clean, op_rest];
    let mut session = ProjectSession::new(doc);

    let mut edited = session.doc().setups[0].operations[1].clone();
    edited.passes.max_stepdown = ParamLength::from_mm(0.75);
    let out = session
        .execute(ProjectCommand::UpdateOperationConfig {
            setup_idx: 0,
            op_idx: 1,
            operation: Box::new(edited),
            undo_label: Some("Edit Stepdown".to_string()),
            embed_tools: Vec::new(),
        })
        .expect("UpdateOperationConfig must succeed");

    match out {
        CommandOutcome::OperationConfigUpdated {
            changed,
            invalidated_op_ids,
            ..
        } => {
            assert!(changed);
            assert_eq!(invalidated_op_ids, vec!["op_rough", "op_rest"]);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "Unrelated Dirty operation must not have its status wiped"
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Clean,
        "Unrelated Clean operation must stay Clean"
    );
    assert_eq!(
        session.doc().setups[0].operations[3].runtime_status,
        OperationStatus::Dirty,
        "Downstream Rest Machining op must become Dirty"
    );

    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
    assert_eq!(
        session.doc().setups[0].operations[3].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn operation_inspector_tool_assignment_embeds_matches_preset_and_rejects_incompatible_cutter() {
    let ctx = egui::Context::default();
    let carvera = builtin_carvera_machine();
    let carvera_lib = carvera.to_tool_library();
    let t1 = carvera.tools.iter().find(|t| t.tool_number == 1).unwrap();
    let t2 = carvera.tools.iter().find(|t| t.tool_number == 2).unwrap();
    let drill = carvera
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::TwistDrill { .. }))
        .expect("Carvera library must contain a TwistDrill");

    let mut doc = ProjectDocument::new("P55 D2 Tool Assignment Test");
    doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    doc.ensure_tool_embedded(t1);
    let mut op1 = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
    op1.tool_id = Some(t1.id.clone());
    op1.preset_id = Some("carvera_atc_al6063".to_string());
    op1.feed_overrides.spindle_rpm = Some(14_000.0);
    op1.runtime_status = OperationStatus::Clean;

    let mut op2 = Operation::new("op2", "Rest Pocket", OperationKind::Pocket2D);
    op2.tool_id = Some(t1.id.clone());
    op2.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op2.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op1, op2];
    let mut session = ProjectSession::new(doc);

    // 1. Incompatible cutter rejected cleanly with zero Undo and zero mutation
    assert!(matches!(
        session.execute(ProjectCommand::AssignOperationTool {
            setup_idx: 0,
            op_idx: 0,
            tool: drill.clone(),
            preset_id: None,
            clear_feed_overrides: true,
        }),
        Err(CommandError::IncompatibleTool { .. })
    ));
    assert!(!session.can_undo());
    assert_eq!(
        session.doc().setups[0].operations[0].tool_id.as_ref(),
        Some(&t1.id)
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 2. Compatible cutter via Operation Inspector UI embeds T2, picks 6063-T5 Deep preset, clears overrides, and dirties Rest op!
    let mut tab = OperationTab::Tool;
    let mut time = 1.0;
    let rects = pump_op_inspector(
        &ctx,
        &mut session,
        &carvera_lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        Vec::new(),
    );
    let cb_pos = rects
        .iter()
        .find(|(t, _)| t.contains("T1"))
        .expect("Active Cutter ComboBox must show T1")
        .1
        .center();
    let _ = pump_op_inspector(
        &ctx,
        &mut session,
        &carvera_lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        click_pos_events(cb_pos),
    );
    let popup = pump_op_inspector(
        &ctx,
        &mut session,
        &carvera_lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        Vec::new(),
    );
    let t2_pos = popup
        .iter()
        .find(|(t, _)| t.contains("25mm 1FL"))
        .expect("T2 must appear in Active Cutter popup")
        .1
        .center();
    let _ = pump_op_inspector(
        &ctx,
        &mut session,
        &carvera_lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        click_pos_events(t2_pos),
    );

    assert!(session.doc().tool(&t2.id).is_some(), "T2 must be embedded");
    assert_eq!(
        session.doc().setups[0].operations[0].tool_id.as_ref(),
        Some(&t2.id)
    );
    assert_eq!(
        session.doc().setups[0].operations[0].preset_id.as_deref(),
        Some("carvera_atc_al6063_deep")
    );
    assert!(
        session.doc().setups[0].operations[0]
            .feed_overrides
            .is_all_inherited()
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "Downstream Rest Machining op must be invalidated on tool assignment"
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[0].tool_id.as_ref(),
        Some(&t1.id)
    );
}

#[test]
fn manual_holding_tabs_and_advisor_fix_propagate_rest_invalidation_and_skip_suppressed() {
    let mut doc = ProjectDocument::new("P55 D2 Tabs & Advisor Test");
    let mut contour = Operation::new("op_contour", "Outer Contour", OperationKind::Contour2D);
    contour.runtime_status = OperationStatus::Clean;

    let mut rest_op = Operation::new("op_rest", "Rest Cleanup", OperationKind::Pocket2D);
    rest_op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    rest_op.runtime_status = OperationStatus::Clean;

    let mut suppressed_op = Operation::new("op_supp", "Suppressed Pocket", OperationKind::Pocket2D);
    suppressed_op.suppressed = true;
    suppressed_op.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![contour, rest_op, suppressed_op];
    let mut session = ProjectSession::new(doc);

    // 1. SetOperationHoldingTabs invalidates Contour + downstream Rest op
    let anchor = ManualTabAnchor {
        contour_index: 0,
        s_norm: 0.25,
        world_point_mm: DVec3::new(10.0, 0.0, 0.0),
    };
    let tab_out = session
        .execute(ProjectCommand::SetOperationHoldingTabs {
            setup_idx: 0,
            op_idx: 0,
            enabled: Some(true),
            placement: Some(TabPlacementMode::Manual),
            manual_anchors: Some(vec![anchor]),
            undo_label: Some("Add Manual Holding Tab".to_string()),
        })
        .expect("SetOperationHoldingTabs must succeed");
    assert!(matches!(
        tab_out,
        CommandOutcome::OperationHoldingTabsUpdated {
            changed: true,
            tab_count: 1,
            ..
        }
    ));
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "Manual holding tab placement must invalidate downstream Rest Machining ops"
    );
    assert!(matches!(
        session.doc().setups[0].operations[0].resolved_strategy(),
        StrategyParams::Contour2D(p) if p.tabs.enabled && p.tabs.manual_anchors.len() == 1
    ));
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );

    // 2. ApplyMachinabilityFix refuses suppressed operations without modifying them or Undo
    let fix = MachinabilityFix::SetMaxStepdown { stepdown_mm: 0.8 };
    assert!(matches!(
        session.execute(ProjectCommand::ApplyMachinabilityFix {
            setup_idx: 0,
            op_idx: 2,
            fix: fix.clone(),
        }),
        Err(CommandError::OperationSuppressed { .. })
    ));
    assert!(!session.can_undo());
    assert_eq!(
        session.doc().setups[0].operations[2].runtime_status,
        OperationStatus::Clean
    );

    // 3. ApplyMachinabilityFix on active op updates stepdown + flags downstream Rest op Dirty + atomic Undo
    let fix_out = session
        .execute(ProjectCommand::ApplyMachinabilityFix {
            setup_idx: 0,
            op_idx: 0,
            fix,
        })
        .expect("ApplyMachinabilityFix on active op must succeed");
    assert!(matches!(
        fix_out,
        CommandOutcome::MachinabilityFixApplied { applied: true, .. }
    ));
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert!(session.undo().is_some());
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
}

#[test]
fn operation_inspector_save_preset_materializes_derived_preset_clears_overrides_and_dirties_rest() {
    let ctx = egui::Context::default();
    let carvera = builtin_carvera_machine();
    let mut al_only: Tool = carvera.tools[0].clone();
    al_only.id = ToolId("p55_al_only".to_string());
    al_only.presets.clear();
    let mut lib = ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: "Test".to_string(),
        tools: vec![al_only.clone()],
    };
    lib.tools[0].presets.clear();

    let mut doc = ProjectDocument::new("P55 D2 Derived Preset Test");
    doc.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    doc.ensure_tool_embedded(&al_only);

    let mut op1 = Operation::new("op_1", "Pocket 1", OperationKind::Pocket2D);
    op1.tool_id = Some(al_only.id.clone());
    op1.preset_id = Some(AUTO_MATERIAL_PRESET_ID.to_string());
    op1.feed_overrides.spindle_rpm = Some(13_500.0);
    op1.runtime_status = OperationStatus::Clean;

    let mut op_rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    op_rest.tool_id = Some(al_only.id.clone());
    op_rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    op_rest.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations = vec![op1, op_rest];
    let mut session = ProjectSession::new(doc);
    let mut tab = OperationTab::Tool;
    let mut time = 1.0;

    let _ = pump_op_inspector(
        &ctx,
        &mut session,
        &lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        Vec::new(),
    );
    let rects = pump_op_inspector(
        &ctx,
        &mut session,
        &lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        Vec::new(),
    );
    let save_pos = rects
        .iter()
        .find(|(t, _)| t == "+ Save Preset")
        .expect("Operation Inspector [Tool] must render '+ Save Preset' button")
        .1
        .center();
    let _ = pump_op_inspector(
        &ctx,
        &mut session,
        &lib,
        Some(&carvera),
        &mut tab,
        &mut time,
        click_pos_events(save_pos),
    );

    let embedded = session.doc().tool(&al_only.id).unwrap();
    assert_eq!(
        embedded.presets.len(),
        1,
        "+ Save Preset must materialize a new cutting preset onto the embedded cutter"
    );
    assert_eq!(
        session.doc().setups[0].operations[0].preset_id.as_deref(),
        Some(embedded.presets[0].id.as_str())
    );
    assert!(
        session.doc().setups[0].operations[0]
            .feed_overrides
            .is_all_inherited(),
        "Materializing a derived preset must clear local feed overrides"
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "Materializing a derived preset must invalidate downstream Rest Machining ops"
    );

    assert!(session.undo().is_some());
    assert!(session.doc().tool(&al_only.id).unwrap().presets.is_empty());
    assert_eq!(
        session.doc().setups[0].operations[0]
            .feed_overrides
            .spindle_rpm,
        Some(13_500.0)
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Clean
    );
}
