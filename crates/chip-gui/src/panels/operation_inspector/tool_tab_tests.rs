#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{Operation, OperationKind};
use chip_project::{ProjectDocument, UndoHistory};

use super::tests::{click_pos_events, make_resolved_box_setup};
use super::*;

#[test]
fn tool_tab_shows_readonly_project_material_pill_and_automatch_on_tool_switch() {
    use chip_machines::builtin_carvera_machine;
    use chip_tools::{ALUMINUM_6063_T5_ID, ProjectMaterialSelection};

    let ctx = egui::Context::default();
    let carvera = builtin_carvera_machine();
    let carvera_lib = carvera.to_tool_library();
    let t1 = carvera.tools.iter().find(|t| t.tool_number == 1).unwrap();
    let t2 = carvera.tools.iter().find(|t| t.tool_number == 2).unwrap();

    let mut proj = ProjectDocument::new("M93 Tool Tab Test");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6063_T5_ID));
    proj.ensure_tool_embedded(t1);
    let mut op = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
    op.tool_id = Some(t1.id.clone());
    op.preset_id = Some("carvera_atc_al6063".to_string());
    proj.setups[0].operations = vec![op];

    let rs = make_resolved_box_setup();
    let mut history = UndoHistory::default();
    let mut time = 1.0;

    let run_tool_tab = |events: Vec<egui::Event>,
                        proj: &mut ProjectDocument,
                        history: &mut UndoHistory,
                        t: &mut f64| {
        *t += 0.2;
        let mut cur_tab = OperationTab::Tool;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut pick_target = GeometryPickTarget::CuttingArea;
        let mut editing_shared_avoid_id: Option<String> = None;
        let mut lock_chipload = true;
        let mut show_z_planes = false;
        let mut show_reach_heatmap = false;
        let mut auto_rotate_indexed_op = true;
        let mut open_tool_manager = false;
        let mut action = None;

        let mut doc_session = ProjectSession::from_parts(
            std::mem::replace(proj, ProjectDocument::new("")),
            std::mem::take(history),
        );
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 1100.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    action = show_operation_inspector(
                        ui,
                        OperationInspectorCtx {
                            doc_session: &mut doc_session,
                            setup_idx: 0,
                            op_idx: 0,
                            global_tools: &carvera_lib,
                            active_machine: None,
                            cad_doc: None,
                            resolved_setup: Some(&rs),
                            surface_mesh: None,
                            boundary_preview: None,
                            selected_face_normal_wcs: None,
                            extracted: None,
                            tab: &mut cur_tab,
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
        *history = std::mem::take(doc_session.legacy_history_mut());
        *proj = doc_session.into_document();
        out.textures_delta.clear();
        fn visit_rects(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit_rects(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut rects = Vec::new();
        for cs in &out.shapes {
            visit_rects(&cs.shape, &mut rects);
        }
        (rects, action)
    };

    let (rects, _) = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    let pill_label = "Project Material: Aluminum 6063-T5 Extrusion";
    let pill_pos = rects
        .iter()
        .find(|(txt, _)| txt == pill_label)
        .expect("Operation Inspector [Tool] must render read-only Project Material pill")
        .1
        .center();
    assert!(
        !rects.iter().any(|(txt, _)| txt == "Stock Material"),
        "Operation Inspector [Tool] must never render a per-operation Stock Material picker"
    );

    // Clicking the read-only pill emits OpenProjectMaterial
    let (_, act) = run_tool_tab(
        click_pos_events(pill_pos),
        &mut proj,
        &mut history,
        &mut time,
    );
    assert_eq!(act, Some(OperationInspectorAction::OpenProjectMaterial));

    // Switching tool from T1 to T2 (3.175x25 1FL) must auto-select 6063-T5 Deep preset!
    let (rects2, _) = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    let tool_cb_pos = rects2
        .iter()
        .find(|(txt, _)| txt.contains("T1"))
        .expect("Active Cutter ComboBox must render T1")
        .1
        .center();
    let _ = run_tool_tab(
        click_pos_events(tool_cb_pos),
        &mut proj,
        &mut history,
        &mut time,
    );
    let (popup_rects, _) = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    let t2_opt = popup_rects
        .iter()
        .find(|(txt, _)| txt.contains("25mm 1FL"))
        .expect("T2 25mm 1FL O-flute must appear in Active Cutter popup")
        .1
        .center();
    let _ = run_tool_tab(click_pos_events(t2_opt), &mut proj, &mut history, &mut time);
    assert_eq!(proj.setups[0].operations[0].tool_id.as_ref(), Some(&t2.id));
    assert_eq!(
        proj.setups[0].operations[0].preset_id.as_deref(),
        Some("carvera_atc_al6063_deep"),
        "Tool switch must auto-select matching 6063-T5 preset for project workpiece material"
    );
}

#[test]
fn m127_operation_inspector_material_presets_badges_inline_actions_and_global_grouping() {
    use chip_machines::{build_global_tool_catalog, builtin_carvera_machine};
    use chip_tools::{
        ALUMINUM_6061_T6_ID, ALUMINUM_7075_T6_ID, AUTO_MATERIAL_PRESET_ID, MACHINABLE_WAX_ID,
        ProjectMaterialSelection, ToolId,
    };

    let ctx = egui::Context::default();
    let mut carvera = builtin_carvera_machine();
    // Keep 1 preferred flat endmill on the test machine so Project Tools, Preferred, and Global Tool Library
    // sections all appear simultaneously inside the Active Cutter dropdown viewport.
    carvera.tools.truncate(1);
    let machines = vec![carvera.clone(), chip_machines::builtin_milo_1_5_machine()];
    let catalog = build_global_tool_catalog(None, &machines, Some(&carvera.id));
    let global_lib = catalog.library;

    // Build a custom tool with only a single Aluminum 6061-T6 preset so we can test:
    // Exact (6061-T6), Family (7075-T6), Mismatch (Machinable Wax), Auto, Use Derived, & + Save Preset!
    let mut al_only_tool = carvera.tools[0].clone();
    al_only_tool.id = ToolId("test_al_only_t99".to_string());
    al_only_tool.tool_number = 99;
    al_only_tool.name = "99 Test 3mm Al-Only Flat".to_string();
    al_only_tool
        .presets
        .retain(|p| p.material_id.as_deref() == Some(ALUMINUM_6061_T6_ID));
    assert_eq!(al_only_tool.presets.len(), 1);
    let al_preset_id = al_only_tool.presets[0].id.clone();

    let mut proj = ProjectDocument::new("M127 Tool Tab Test");
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_6061_T6_ID));
    proj.ensure_tool_embedded(&al_only_tool);
    let mut op = Operation::new("op1", "Pocket 1", OperationKind::Pocket2D);
    op.tool_id = Some(al_only_tool.id.clone());
    op.preset_id = Some(al_preset_id.clone());
    proj.setups[0].operations = vec![op];

    let rs = make_resolved_box_setup();
    let mut history = UndoHistory::default();
    let mut time = 1.0;

    let run_tool_tab = |events: Vec<egui::Event>,
                        proj: &mut ProjectDocument,
                        history: &mut UndoHistory,
                        t: &mut f64| {
        *t += 0.2;
        let mut cur_tab = OperationTab::Tool;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut pick_target = GeometryPickTarget::CuttingArea;
        let mut editing_shared_avoid_id: Option<String> = None;
        let mut lock_chipload = true;
        let mut show_z_planes = false;
        let mut show_reach_heatmap = false;
        let mut auto_rotate_indexed_op = true;
        let mut open_tool_manager = false;

        let mut doc_session = ProjectSession::from_parts(
            std::mem::replace(proj, ProjectDocument::new("")),
            std::mem::take(history),
        );
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(460.0, 1100.0),
                )),
                time: Some(*t),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_operation_inspector(
                        ui,
                        OperationInspectorCtx {
                            doc_session: &mut doc_session,
                            setup_idx: 0,
                            op_idx: 0,
                            global_tools: &global_lib,
                            active_machine: Some(&carvera),
                            cad_doc: None,
                            resolved_setup: Some(&rs),
                            surface_mesh: None,
                            boundary_preview: None,
                            selected_face_normal_wcs: None,
                            extracted: None,
                            tab: &mut cur_tab,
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
        *history = std::mem::take(doc_session.legacy_history_mut());
        *proj = doc_session.into_document();
        out.textures_delta.clear();
        fn visit_rects(shape: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Text(ts) => {
                    out.push((ts.galley.text().to_string(), ts.visual_bounding_rect()));
                }
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit_rects(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut rects = Vec::new();
        for cs in &out.shapes {
            visit_rects(&cs.shape, &mut rects);
        }
        rects
    };

    // 1. Exact match -> shows "Matches" badge, and Active Cutter popup groups Project / Preferred / Global
    let _ = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    let rects_exact = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    assert!(
        rects_exact.iter().any(|(t, _)| t == "Matches"),
        "Exact preset must render 'Matches' badge"
    );

    let cutter_cb_pos = rects_exact
        .iter()
        .find(|(t, _)| t.contains("T99"))
        .expect("Active Cutter ComboBox must render T99")
        .1
        .center();
    let _ = run_tool_tab(
        click_pos_events(cutter_cb_pos),
        &mut proj,
        &mut history,
        &mut time,
    );
    let cutter_popup = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    let pref_hdr = format!("Preferred for {}", carvera.name);
    assert!(
        cutter_popup.iter().any(|(t, _)| t == "Project Tools"),
        "Active Cutter popup must show 'Project Tools' group"
    );
    assert!(
        cutter_popup.iter().any(|(t, _)| t == &pref_hdr),
        "Active Cutter popup must show '{pref_hdr}' group"
    );
    assert!(
        cutter_popup.iter().any(|(t, _)| t == "Global Tool Library"),
        "Active Cutter popup must show 'Global Tool Library' group"
    );
    // Close popup by pressing Escape
    let _ = run_tool_tab(
        vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        &mut proj,
        &mut history,
        &mut time,
    );

    // 2. FamilyFallback (7075-T6 project with 6061-T6 preset) -> shows "Family" badge + Use Derived & + Save Preset
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(ALUMINUM_7075_T6_ID));
    let rects_family = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    assert!(
        rects_family.iter().any(|(t, _)| t == "Family"),
        "FamilyFallback preset must render 'Family' badge"
    );
    assert!(rects_family.iter().any(|(t, _)| t == "Use Derived"));
    assert!(rects_family.iter().any(|(t, _)| t == "+ Save Preset"));

    // 3. Mismatch (Machinable Wax project with 6061-T6 preset) -> shows "Mismatch" badge
    proj.workpiece_material = Some(ProjectMaterialSelection::builtin(MACHINABLE_WAX_ID));
    let rects_mismatch = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    assert!(
        rects_mismatch.iter().any(|(t, _)| t == "Mismatch"),
        "Mismatched preset must render 'Mismatch' badge"
    );

    // Click inline "Use Derived" -> switches op.preset_id to AUTO_MATERIAL_PRESET_ID (undoable!)
    let use_derived_pos = rects_mismatch
        .iter()
        .find(|(t, _)| t == "Use Derived")
        .expect("Use Derived button must render on Mismatch")
        .1
        .center();
    let _ = run_tool_tab(
        click_pos_events(use_derived_pos),
        &mut proj,
        &mut history,
        &mut time,
    );
    assert_eq!(
        proj.setups[0].operations[0].preset_id.as_deref(),
        Some(AUTO_MATERIAL_PRESET_ID)
    );
    assert_eq!(
        history.peek_undo_label(),
        Some("Use Derived Material Preset")
    );

    // Auto mode renders "Auto" badge and "+ Save Preset" button
    let rects_auto = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    assert!(
        rects_auto.iter().any(|(t, _)| t == "Auto"),
        "Auto preset mode must render 'Auto' badge"
    );

    // Click inline "+ Save Preset" -> materializes derived Wax preset onto tool & assigns it (undoable!)
    let save_preset_pos = rects_auto
        .iter()
        .find(|(t, _)| t == "+ Save Preset")
        .expect("+ Save Preset button must render in Auto mode when tool lacks Exact preset")
        .1
        .center();
    let _ = run_tool_tab(
        click_pos_events(save_preset_pos),
        &mut proj,
        &mut history,
        &mut time,
    );
    assert_eq!(
        history.peek_undo_label(),
        Some("Save Derived Material Preset")
    );
    let updated_tool = proj.tool(&al_only_tool.id).expect("tool embedded");
    assert_eq!(
        updated_tool.presets.len(),
        2,
        "+ Save Preset must append materialized preset onto embedded tool"
    );
    let new_pid = proj.setups[0].operations[0]
        .preset_id
        .as_deref()
        .expect("op must point to materialized preset");
    assert_ne!(new_pid, AUTO_MATERIAL_PRESET_ID);
    assert_eq!(
        updated_tool
            .presets
            .iter()
            .find(|p| p.id == new_pid)
            .and_then(|p| p.material_id.as_deref()),
        Some(MACHINABLE_WAX_ID)
    );

    // Atomic Undo reverts BOTH the materialized tool preset AND op.preset_id!
    assert_eq!(
        history.undo(&mut proj).as_deref(),
        Some("Save Derived Material Preset")
    );
    assert_eq!(
        proj.tool(&al_only_tool.id).expect("tool").presets.len(),
        1,
        "Undo of + Save Preset must remove the materialized preset from the tool"
    );
    assert_eq!(
        proj.setups[0].operations[0].preset_id.as_deref(),
        Some(AUTO_MATERIAL_PRESET_ID)
    );

    // Second Undo reverts Use Derived back to original Aluminum preset
    assert_eq!(
        history.undo(&mut proj).as_deref(),
        Some("Use Derived Material Preset")
    );
    assert_eq!(
        proj.setups[0].operations[0].preset_id.as_deref(),
        Some(al_preset_id.as_str())
    );

    // 4. Tool with empty presets STILL renders Material Preset row in Auto mode!
    let mut empty_presets_tool = al_only_tool.clone();
    empty_presets_tool.id = ToolId("test_empty_presets".to_string());
    empty_presets_tool.presets.clear();
    proj.ensure_tool_embedded(&empty_presets_tool);
    proj.setups[0].operations[0].tool_id = Some(empty_presets_tool.id.clone());
    proj.setups[0].operations[0].preset_id = None;
    let rects_empty = run_tool_tab(Vec::new(), &mut proj, &mut history, &mut time);
    assert!(
        rects_empty.iter().any(|(t, _)| t == "Material Preset"),
        "Material Preset row must render even when active_tool.presets is empty"
    );
    assert!(rects_empty.iter().any(|(t, _)| t == "Auto"));
}
