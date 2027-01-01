#![allow(clippy::unwrap_used, clippy::expect_used)]

use chip_cam::{
    Operation, OperationKind, OperationStatus, RestMachiningMode, RotaryConfig, RotaryDriveMode,
    Setup, StrategyParams, WorkOffsetSlot,
};
use chip_machines::CARVERA_MACHINE_ID;
use chip_math::DisplayUnit;
use chip_project::{CommandError, CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use chip_tools::{ALUMINUM_6061_T6_ID, CuttingPreset, ToolId, default_starter_tool_library};

use super::{ToolLibraryEditorState, ToolLibraryTabHeaderCtx};
use crate::{
    app::ChipCutterApp,
    panels::{
        project_properties::ProjectPropertiesActions,
        vector_import_modal::{VectorImportModalState, VectorModalCtx},
    },
    theme::{AppTheme, apply_theme},
};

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

#[test]
fn modal_machine_switch_records_undo_and_preserves_rotary_post_profile() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let _ = app.ensure_active_tab();

    // Configure Setup 1 as a 4-axis rotary setup with an explicit rotary post profile.
    let rotary = RotaryConfig {
        mode: RotaryDriveMode::Indexed3Plus1,
        ..RotaryConfig::default()
    };
    app.execute_project_command_headless(ProjectCommand::ConfigureSetupRotary {
        setup_idx: 0,
        rotary,
    })
    .expect("enable 4-axis rotary");
    app.execute_project_command_headless(ProjectCommand::SetSetupPostProfile {
        setup_idx: 0,
        post_profile: "grbl_rotary_a".to_string(),
        post_profile_file: None,
    })
    .expect("set rotary post profile");

    let undo_before = app.undo_len();
    let orig_mid = app.project().machine_id.clone();

    // Switch machine via Project Properties actions (sync_setups = false) and then request_machine_switch (sync_setups = true).
    app.apply_project_properties_actions(ProjectPropertiesActions {
        switch_machine_id: Some(CARVERA_MACHINE_ID.to_string()),
        ..Default::default()
    });
    assert_eq!(
        app.project().machine_id.as_deref(),
        Some(CARVERA_MACHINE_ID)
    );
    assert_eq!(
        app.undo_len(),
        undo_before + 1,
        "machine_id switch must record an atomic Undo snapshot"
    );

    // Apply machine defaults with sync_setups = true and verify Carvera's 4-axis rotary post is selected (never clobbered to 3-axis)!
    app.request_machine_switch(CARVERA_MACHINE_ID.to_string(), true);
    assert_eq!(
        app.project().setups[0].post_profile,
        "carvera_4axis",
        "4-axis rotary post profile must be selected/preserved when syncing setups on Carvera switch"
    );

    // Undo reverts machine switch cleanly.
    assert!(app.undo_headless());
    assert!(app.undo_headless());
    assert_eq!(app.project().machine_id, orig_mid);
}

#[test]
fn project_tool_crud_protects_vcarve_clearing_tool_and_dirties_rest_and_carryover() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless(&ctx);
    let lib = default_starter_tool_library();
    let clearing_tool = lib
        .tools
        .iter()
        .find(|t| matches!(t.geometry, chip_tools::CutterGeometry::FlatEndmill { .. }))
        .cloned()
        .expect("starter flat endmill");
    let vbit_tool = lib
        .tools
        .iter()
        .find(|t| OperationKind::VCarve.is_compatible_with_tool(t))
        .cloned()
        .expect("starter v-carve tool");

    // Seed Setup 1 (V-Carve with clearing_tool_id + downstream Rest op) and Setup 2 (carryover).
    let mut doc = ProjectDocument::new("D7 Tool Invalidation Test");
    doc.ensure_tool_embedded(&clearing_tool);
    doc.ensure_tool_embedded(&vbit_tool);

    let mut vcarve_op = Operation::new("op_vcarve", "V-Carve", OperationKind::VCarve);
    vcarve_op.tool_id = Some(vbit_tool.id.clone());
    vcarve_op.preset_id = vbit_tool.presets.first().map(|p| p.id.clone());
    if let StrategyParams::VCarve(p) = vcarve_op.strategy_mut() {
        p.clearing_tool_id = Some(clearing_tool.id.clone());
    }
    vcarve_op.runtime_status = OperationStatus::Clean;

    let mut rest_op = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    rest_op.tool_id = Some(vbit_tool.id.clone());
    rest_op.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    rest_op.runtime_status = OperationStatus::Clean;

    doc.setups[0].operations.push(vcarve_op);
    doc.setups[0].operations.push(rest_op);

    let mut setup2 = Setup::new("setup_2", "Setup 2 Flip", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut carry_op = Operation::new("op_carry", "Carryover Op", OperationKind::Contour2D);
    carry_op.runtime_status = OperationStatus::Clean;
    setup2.operations.push(carry_op);
    doc.setups.push(setup2);

    let tab = app.ensure_active_tab_mut();
    tab.doc_session.replace_document(doc);

    // 1. Add an unused tool + duplicate it; clean ops must stay Clean.
    let mut unused = clearing_tool.clone();
    unused.id = ToolId("unused_mill".to_string());
    unused.name = "Unused Mill".to_string();
    unused.tool_number = 99;
    app.execute_project_command_with_context_headless(ProjectCommand::AddProjectTool {
        tool: Box::new(unused.clone()),
        undo_label: None,
    })
    .expect("add unused tool");
    let dup_out = app
        .execute_project_command_with_context_headless(ProjectCommand::DuplicateProjectTool {
            tool_id: unused.id.clone(),
            new_id: None,
            new_name: None,
            new_tool_number: None,
        })
        .expect("duplicate unused tool");
    assert!(matches!(
        dup_out,
        CommandOutcome::ProjectToolDuplicated { .. }
    ));
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Clean
    );

    // 2. PruneUnusedProjectTools must remove ONLY the 2 unused tools and spare the active V-Carve clearing tool!
    let prune_out = app
        .execute_project_command_with_context_headless(ProjectCommand::PruneUnusedProjectTools {
            undo_label: None,
        })
        .expect("prune unused tools");
    match prune_out {
        CommandOutcome::UnusedProjectToolsPruned {
            removed_tool_ids,
            remaining_tools,
        } => {
            assert_eq!(removed_tool_ids.len(), 2);
            assert_eq!(remaining_tools, 2);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert!(
        app.project().tool(&clearing_tool.id).is_some(),
        "PruneUnusedProjectTools must spare active V-Carve clearing_tool_id"
    );

    // 3. RemoveProjectTool(force = false) MUST reject active V-Carve clearing tool with ToolInUse!
    let undo_before_reject = app.undo_len();
    let err = app
        .execute_project_command_with_context_headless(ProjectCommand::RemoveProjectTool {
            tool_id: clearing_tool.id.clone(),
            force: false,
        })
        .expect_err("must reject removing active clearing tool without force");
    assert!(matches!(
        err,
        CommandError::ToolInUse {
            includes_clearing_ref: true,
            ..
        }
    ));
    assert_eq!(
        app.undo_len(),
        undo_before_reject,
        "rejected RemoveProjectTool must not record Undo"
    );

    // 4. UpsertProjectToolPreset on clearing_tool + UpdateProjectTool must dirty V-Carve + Rest + Setup 2 carryover!
    let custom_preset = CuttingPreset {
        id: "preset_custom_6061".to_string(),
        name: "Custom 6061".to_string(),
        material: "Aluminum 6061-T6".to_string(),
        material_id: Some(ALUMINUM_6061_T6_ID.to_string()),
        spindle_rpm: 12_000.0,
        surface_speed_m_min: 200.0,
        cutting_feed_mm_min: 900.0,
        chipload_mm_tooth: 0.025,
        lead_feed_mm_min: 600.0,
        ramp_feed_mm_min: 450.0,
        plunge_feed_mm_min: 300.0,
        default_stepdown_mm: 1.5,
        default_stepover_mm: 2.0,
        optimal_load_mm: None,
        coolant_override: None,
    };
    app.execute_project_command_with_context_headless(ProjectCommand::UpsertProjectToolPreset {
        tool_id: clearing_tool.id.clone(),
        preset: Box::new(custom_preset),
        undo_label: None,
    })
    .expect("upsert preset");
    app.execute_project_command_with_context_headless(ProjectCommand::RemoveProjectToolPreset {
        tool_id: clearing_tool.id.clone(),
        preset_id: "preset_custom_6061".to_string(),
    })
    .expect("remove preset");

    // 5. Force-removing clearing_tool detaches V-Carve clearing ref and dirties V-Carve + Rest + carryover, with atomic Undo!
    let rm_out = app
        .execute_project_command_with_context_headless(ProjectCommand::RemoveProjectTool {
            tool_id: clearing_tool.id.clone(),
            force: true,
        })
        .expect("force remove clearing tool");
    match rm_out {
        CommandOutcome::ProjectToolRemoved {
            detached_op_ids,
            invalidated_op_ids,
            ..
        } => {
            assert!(detached_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_vcarve".to_string()));
            assert!(invalidated_op_ids.contains(&"op_rest".to_string()));
            assert!(invalidated_op_ids.contains(&"op_carry".to_string()));
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(
        app.project().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        app.project().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(
        app.project().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty
    );

    assert!(app.undo_headless());
    assert!(
        app.project().tool(&clearing_tool.id).is_some(),
        "Undo must restore force-removed clearing tool"
    );
}

#[test]
fn tool_library_modal_sync_into_project_dirties_clearing_rest_carryover_and_undoes() {
    let ctx = egui::Context::default();
    let mut global_lib = default_starter_tool_library();
    let mut edited_flat = global_lib.tools[0].clone();
    edited_flat.name = "Updated Flat Mill".to_string();
    let orig_flat = global_lib.tools[0].clone();
    global_lib.tools[0] = edited_flat.clone();

    let vbit = global_lib
        .tools
        .iter()
        .find(|t| OperationKind::VCarve.is_compatible_with_tool(t))
        .cloned()
        .expect("starter v-carve tool");

    let mut doc = ProjectDocument::new("Tool Library Sync Modal Test");
    doc.ensure_tool_embedded(&orig_flat);
    doc.ensure_tool_embedded(&vbit);

    let mut vcarve = Operation::new("op_vc", "V-Carve", OperationKind::VCarve);
    vcarve.tool_id = Some(vbit.id.clone());
    if let StrategyParams::VCarve(p) = vcarve.strategy_mut() {
        p.clearing_tool_id = Some(orig_flat.id.clone());
    }
    vcarve.runtime_status = OperationStatus::Clean;

    let mut rest = Operation::new("op_rest", "Rest Pocket", OperationKind::Pocket2D);
    rest.passes.rest_machining.mode = RestMachiningMode::FromPrecedingOperations {
        source_op_ids: Vec::new(),
    };
    rest.runtime_status = OperationStatus::Clean;
    doc.setups[0].operations.push(vcarve);
    doc.setups[0].operations.push(rest);

    let mut setup2 = Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55);
    setup2.carryover_from_setup_id = Some("setup_1".to_string());
    let mut carry = Operation::new("op_carry", "Carry", OperationKind::Contour2D);
    carry.runtime_status = OperationStatus::Clean;
    setup2.operations.push(carry);
    doc.setups.push(setup2);

    let mut session = ProjectSession::new(doc);
    let mut editor = ToolLibraryEditorState::new();
    editor.selected_tool_idx = 0;
    let mut logs = Vec::new();
    let mut time = 1.0_f64;

    let mut run = |events: Vec<egui::Event>| {
        time += 0.2;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 900.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = editor.show_tab_ui(
                        ui,
                        &mut global_lib,
                        &mut session,
                        &mut logs,
                        None,
                        ToolLibraryTabHeaderCtx::default(),
                    );
                });
            },
        );
        out.textures_delta.clear();
        collect_text_rects(&out.shapes)
    };

    let _ = run(Vec::new());
    let texts = run(Vec::new());
    let sync_pt = texts
        .iter()
        .find(|(t, _)| t == "Sync / Embed into Active Project")
        .expect("Sync / Embed button must render")
        .1
        .center();
    let _ = run(click_at(sync_pt));

    assert_eq!(
        session.doc().tool(&orig_flat.id).unwrap().name,
        "Updated Flat Mill"
    );
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty,
        "SyncProjectTools must dirty V-Carve op referencing synced clearing_tool_id"
    );
    assert_eq!(
        session.doc().setups[0].operations[1].runtime_status,
        OperationStatus::Dirty,
        "SyncProjectTools must dirty downstream Rest Machining op"
    );
    assert_eq!(
        session.doc().setups[1].operations[0].runtime_status,
        OperationStatus::Dirty,
        "SyncProjectTools must dirty Setup 2 carryover op"
    );
    assert_eq!(session.undo().as_deref(), Some("Sync Tool into Project"));
    assert_eq!(
        session.doc().tool(&orig_flat.id).unwrap().name,
        orig_flat.name
    );
}

#[test]
fn tool_library_and_vector_import_modals_dark_light_10_frame_stability() {
    let forbidden = ['☑', '☐', '▾', '▸', '↳', '✓', '\u{FFFD}'];

    for theme in [AppTheme::Dark, AppTheme::Light] {
        // 1. Tool Library Tab stability across 10 frames
        let ctx_tl = egui::Context::default();
        apply_theme(&ctx_tl, theme);
        let mut lib = default_starter_tool_library();
        let mut session = ProjectSession::new(ProjectDocument::new("TL Stability"));
        let mut editor = ToolLibraryEditorState::new();
        let mut logs = Vec::new();
        let mut settled_tl: Option<egui::Vec2> = None;

        for frame in 0..10 {
            let mut panel_rect = egui::Rect::NOTHING;
            let mut out = ctx_tl.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 900.0),
                    )),
                    time: Some(frame as f64 * 0.05),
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
            for (txt, _) in collect_text_rects(&out.shapes) {
                for ch in forbidden {
                    assert!(
                        !txt.contains(ch),
                        "forbidden glyph {ch:?} in ToolLibrary ({theme:?}, frame {frame}): {txt:?}"
                    );
                }
            }
            {
                let sz = panel_rect.size();
                if frame >= 2 {
                    if let Some(prev) = settled_tl {
                        assert!(
                            (sz.x - prev.x).abs() <= 1.0 && (sz.y - prev.y).abs() <= 1.0,
                            "ToolLibrary ({theme:?}) drifted on frame {frame}: prev={prev:?}, cur={sz:?}"
                        );
                    } else {
                        settled_tl = Some(sz);
                    }
                }
            }
        }
        assert!(settled_tl.is_some());

        // 2. Vector Import Modal stability across 10 frames
        let ctx_vec = egui::Context::default();
        apply_theme(&ctx_vec, theme);
        let mut vec_modal = VectorImportModalState::default();
        vec_modal.open = true;
        let mut doc = ProjectDocument::new("Vector Modal Stability");
        doc.display_units = DisplayUnit::Millimeter;
        let mut vec_session = ProjectSession::new(doc);
        let mut vec_logs = Vec::new();
        #[allow(deprecated)]
        let vec_win_id = egui::Id::new("chipcutter_vector_import_modal");
        let mut settled_vec: Option<egui::Vec2> = None;

        for frame in 0..10 {
            let mut out = ctx_vec.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(960.0, 760.0),
                    )),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    let _ = vec_modal.show(
                        ui.ctx(),
                        VectorModalCtx {
                            doc_session: &mut vec_session,
                            project_file_path: None,
                            active_setup_idx: 0,
                            global_tools: &lib,
                            logs: &mut vec_logs,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            for (txt, _) in collect_text_rects(&out.shapes) {
                for ch in forbidden {
                    assert!(
                        !txt.contains(ch),
                        "forbidden glyph {ch:?} in VectorImportModal ({theme:?}, frame {frame}): {txt:?}"
                    );
                }
            }
            if let Some(rect) = ctx_vec.memory(|m| m.area_rect(vec_win_id)) {
                let sz = rect.size();
                if frame >= 2 {
                    if let Some(prev) = settled_vec {
                        assert!(
                            (sz.x - prev.x).abs() <= 1.0 && (sz.y - prev.y).abs() <= 1.0,
                            "VectorImportModal ({theme:?}) drifted on frame {frame}: prev={prev:?}, cur={sz:?}"
                        );
                    } else {
                        settled_vec = Some(sz);
                    }
                }
            }
        }
        assert!(settled_vec.is_some());
    }
}
