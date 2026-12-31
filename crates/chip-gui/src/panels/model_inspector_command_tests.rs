#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use chip_cad::{MeshImportOptions, MeshUnitKind, ModelTransform, load_mesh_cad_document};
use chip_cam::{
    FixtureBody, FixtureKind, Operation, OperationKind, OperationStatus, PartPatternSpec,
    PartSelector, SetupPartPlacement,
};
use chip_fixtures::{sample_badge_logo_svg, sample_sculpted_dome_stl_bytes};
use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, ModelEntry, ModelRole, ProjectCommand, ProjectDocument, ProjectSession,
    TempExtractGuard, ToolpathCache, create_private_temp_extract_dir,
};
use chip_sketch::{
    SketchEntity, SketchEntityEntry, SketchFontSource, SketchTextSpec, SvgImportOptions,
    import_svg_path,
};

use crate::{
    app::ChipCutterApp,
    panels::{
        InspectorFocus, ViewportPickMode,
        gcode_preview::{GCodePanelCtx, GCodePreviewPanelState, GCodeUiAction},
        model_inspector::{
            ModelInspectorAction, ModelInspectorCtx, apply_model_inspector_actions,
            show_model_inspector,
        },
        simulation::SimulationPanelState,
    },
    theme::{AppTheme, apply_theme},
};

const BANNED_GLYPHS: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];

fn find_text_center(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
    match shape {
        egui::Shape::Text(t) if t.galley.text().contains(needle) => {
            Some(t.pos + t.galley.size() * 0.5)
        }
        egui::Shape::Vec(v) => v.iter().find_map(|s| find_text_center(s, needle)),
        _ => None,
    }
}

fn collect_all_text(shape: &egui::Shape, out: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
        egui::Shape::Vec(v) => {
            for child in v {
                collect_all_text(child, out);
            }
        }
        _ => {}
    }
}

fn click_events(pt: egui::Pos2) -> Vec<egui::Event> {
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
fn read_only_model_inspector_emits_typed_actions_with_atomic_undo_redo() {
    let stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut project = ProjectDocument::new("Read-Only Model Inspector");
    project
        .models
        .push(ModelEntry::new("model_1", "dome.stl", "0".repeat(64)));
    let mut op = Operation::new("op_1", "Surface", OperationKind::Parallel3D);
    op.runtime_status = OperationStatus::Clean;
    project.setups[0].operations.push(op);

    let mut session = ProjectSession::new(project);
    let mut lock_uniform = true;
    let mut pick_mode = ViewportPickMode::InspectEntity;
    let mut focus = InspectorFocus::Model { model_idx: 0 };
    let ctx = egui::Context::default();

    let run = |events: Vec<egui::Event>,
               session: &ProjectSession,
               lock_uniform: &mut bool,
               pick_mode: &mut ViewportPickMode,
               focus: &mut InspectorFocus| {
        let mut res = Default::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(520.0, 900.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    res = show_model_inspector(
                        ui,
                        ModelInspectorCtx {
                            project: session.doc(),
                            model_idx: 0,
                            cad_doc: Some(&doc),
                            lock_uniform_scale: lock_uniform,
                            pick_mode,
                            focus,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        (out.shapes, res)
    };

    // Frame 1: click "2×" preset while passing strictly read-only `&ProjectDocument`
    let (shapes, _) = run(
        vec![],
        &session,
        &mut lock_uniform,
        &mut pick_mode,
        &mut focus,
    );
    let scale_pt = shapes
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, "2×"))
        .expect("2× scale button should render");
    let (_, res) = run(
        click_events(scale_pt),
        &session,
        &mut lock_uniform,
        &mut pick_mode,
        &mut focus,
    );
    assert!(res.transform_changed);
    assert_eq!(
        res.actions,
        vec![ModelInspectorAction::Transform {
            model_idx: 0,
            transform: ModelTransform::IDENTITY.with_uniform_scale(2.0),
            undo_label: "Apply Model Scale Preset",
        }]
    );
    // Read-only panel must not have mutated session before explicit dispatch
    assert_eq!(session.doc().models[0].transform.scale, [1.0, 1.0, 1.0]);
    assert_eq!(session.undo_len(), 0);

    // Apply emitted action via ProjectSession -> atomic Undo & Redo
    let (role_changed, mesh_reload, xf_changed) =
        apply_model_inspector_actions(&mut session, &res.actions);
    assert!(!role_changed && !mesh_reload && xf_changed);
    assert_eq!(session.doc().models[0].transform.scale, [2.0, 2.0, 2.0]);
    assert_eq!(
        session.doc().setups[0].operations[0].runtime_status,
        OperationStatus::Dirty
    );
    assert_eq!(session.undo().as_deref(), Some("Apply Model Scale Preset"));
    assert_eq!(session.doc().models[0].transform.scale, [1.0, 1.0, 1.0]);
    assert_eq!(session.redo().as_deref(), Some("Apply Model Scale Preset"));
    assert_eq!(session.doc().models[0].transform.scale, [2.0, 2.0, 2.0]);

    // UpdateMetadata action dispatch (role + unit_override)
    let meta_actions = vec![ModelInspectorAction::UpdateMetadata {
        model_idx: 0,
        role: Some(ModelRole::Fixture),
        unit_override: Some(Some(MeshUnitKind::Inch)),
        undo_label: "Update Model Metadata",
    }];
    let (role_changed, mesh_reload, xf_changed) =
        apply_model_inspector_actions(&mut session, &meta_actions);
    assert!(role_changed && mesh_reload && !xf_changed);
    assert_eq!(session.doc().models[0].role, ModelRole::Fixture);
    assert_eq!(
        session.doc().models[0].unit_override,
        Some(MeshUnitKind::Inch)
    );
    assert!(session.undo().is_some());
    assert_eq!(session.doc().models[0].role, ModelRole::Part);
    assert_eq!(session.doc().models[0].unit_override, None);
}

#[test]
fn read_only_gcode_preview_emits_set_setup_post_profile_action_and_dispatches_via_session() {
    let mut project = ProjectDocument::new("Read-Only GCode Panel");
    let mut op = Operation::new("op_1", "Face", OperationKind::Facing);
    op.runtime_status = OperationStatus::Clean;
    project.setups[0].operations.push(op);

    let mut session = ProjectSession::new(project);
    let cache = ToolpathCache::new(8);
    let sim_state = SimulationPanelState::default();
    let mut panel = GCodePreviewPanelState::default();
    panel.ensure_profiles_loaded(None);
    let initial_id = session.doc().setups[0].post_profile.clone();
    let target_profile = panel
        .available_profiles()
        .iter()
        .find(|p| !p.id.eq_ignore_ascii_case(&initial_id))
        .expect("at least two built-in post profiles should exist")
        .clone();

    let mut logs = Vec::new();
    let ctx = egui::Context::default();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(960.0, 520.0));

    let run = |events: Vec<egui::Event>,
               session: &ProjectSession,
               panel: &mut GCodePreviewPanelState,
               logs: &mut Vec<String>| {
        let mut act = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    act = panel.show_ui(
                        ui,
                        GCodePanelCtx {
                            project: session.doc(),
                            setup_idx: 0,
                            cad_doc: None,
                            cad_revision: 0,
                            cache: &cache,
                            project_file_path: None,
                            sim_state: &sim_state,
                            logs,
                        },
                    );
                });
            },
        );
        out.textures_delta.clear();
        (out.shapes, act)
    };

    let current_label = panel
        .available_profiles()
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(&initial_id))
        .map_or(initial_id.as_str(), |p| p.name.as_str())
        .to_string();

    let (shapes1, _) = run(vec![], &session, &mut panel, &mut logs);
    let combo_pt = shapes1
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, &current_label))
        .expect("post profile combo should render");
    let _ = run(click_events(combo_pt), &session, &mut panel, &mut logs);
    let (shapes2, _) = run(vec![], &session, &mut panel, &mut logs);
    let target_pt = shapes2
        .iter()
        .find_map(|cs| find_text_center(&cs.shape, &target_profile.name))
        .expect("target post profile option should appear");
    let (_, action) = run(click_events(target_pt), &session, &mut panel, &mut logs);

    match action {
        Some(GCodeUiAction::SetSetupPostProfile {
            setup_idx,
            profile_id,
        }) => {
            assert_eq!(setup_idx, 0);
            assert_eq!(profile_id, target_profile.id);
            // Panel itself is read-only; session still has the old profile until executed.
            assert_eq!(session.doc().setups[0].post_profile, initial_id);
            let outcome = session
                .execute(ProjectCommand::SetSetupPostProfile {
                    setup_idx,
                    post_profile: profile_id,
                    post_profile_file: None,
                })
                .expect("SetSetupPostProfile should succeed");
            assert!(matches!(
                outcome,
                CommandOutcome::SetupPostProfileUpdated { changed: true, .. }
            ));
            assert_eq!(session.doc().setups[0].post_profile, target_profile.id);
            // Switching post profile preserves Clean operations and records atomic Undo.
            assert_eq!(
                session.doc().setups[0].operations[0].runtime_status,
                OperationStatus::Clean
            );
            assert!(session.undo().is_some());
            assert_eq!(session.doc().setups[0].post_profile, initial_id);
            assert!(session.redo().is_some());
            assert_eq!(session.doc().setups[0].post_profile, target_profile.id);
        }
        other => panic!("expected SetSetupPostProfile action, got {other:?}"),
    }
}

#[test]
fn gui_remove_project_model_prunes_placements_fixtures_and_patterns_with_undo() {
    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_for_test(&ctx);

    let mut project = ProjectDocument::new("RemoveModel Prune Test");
    project
        .models
        .push(ModelEntry::new("part_1", "part.step", "a".repeat(64)));
    project.models.push(ModelEntry::new_fixture(
        "fix_model",
        "vise.step",
        "b".repeat(64),
    ));
    project.setups[0]
        .part_placements
        .push(SetupPartPlacement::new("part_1"));
    project.setups[0]
        .part_patterns
        .push(PartPatternSpec::Rectangular2D {
            pattern_id: "pat_1".to_string(),
            source: PartSelector {
                model_id: "part_1".to_string(),
                body_index: None,
                instance_id: None,
            },
            count_x: 3,
            count_y: 1,
            spacing_x_mm: 20.0,
            spacing_y_mm: 20.0,
            alternating_mirror_x: false,
        });
    project.setups[0].fixtures.push(FixtureBody {
        id: "fix_1".to_string(),
        name: "Imported Vise".to_string(),
        enabled: true,
        clearance_margin: ParamLength::from_mm(2.0),
        allowed_overcut: ParamLength::from_mm(0.0),
        kind: FixtureKind::ImportedModel {
            model_id: "part_1".to_string(),
            offset_wcs: [
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
                ParamLength::from_mm(0.0),
            ],
            rotate_deg: [0.0; 3],
        },
        color_rgba: None,
    });

    app.active_tab_mut()
        .expect("active tab")
        .doc_session
        .replace_document(project);

    app.remove_project_model(0);
    assert_eq!(app.project().models.len(), 1);
    assert_eq!(app.project().models[0].id, "fix_model");
    assert!(app.project().setups[0].part_placements.is_empty());
    assert!(app.project().setups[0].fixtures.is_empty());
    assert!(app.project().setups[0].part_patterns.is_empty());

    assert!(app.undo_headless());
    assert_eq!(app.project().models.len(), 2);
    assert_eq!(app.project().models[0].id, "part_1");
    assert_eq!(app.project().setups[0].part_placements.len(), 1);
    assert_eq!(app.project().setups[0].fixtures.len(), 1);
    assert_eq!(app.project().setups[0].part_patterns.len(), 1);
}

#[test]
fn gui_save_as_normalizes_models_sketches_and_custom_fonts_without_undo() {
    let tmp = create_private_temp_extract_dir("p58_m2_save_as_norm").unwrap();
    let _guard = TempExtractGuard::new(tmp.clone());

    let dir_a = tmp.join("folder_a");
    let dir_b = tmp.join("nested").join("folder_b");
    let assets_dir = tmp.join("assets");
    std::fs::create_dir_all(&dir_a).unwrap();
    std::fs::create_dir_all(&dir_b).unwrap();
    std::fs::create_dir_all(&assets_dir).unwrap();

    let model_file = assets_dir.join("part.step");
    let svg_file = assets_dir.join("logo.svg");
    let font_file = assets_dir.join("shop_font.ttf");
    std::fs::write(&model_file, b"STEP").unwrap();
    std::fs::write(&svg_file, sample_badge_logo_svg().as_bytes()).unwrap();
    std::fs::write(&font_file, b"TTF").unwrap();

    let ctx = egui::Context::default();
    let mut app = ChipCutterApp::new_headless_for_test(&ctx);

    let mut project = ProjectDocument::new("Save As Normalization");
    project.models.push(ModelEntry::new(
        "model_1",
        "../assets/part.step",
        "0".repeat(64),
    ));
    let mut sketch = import_svg_path(&svg_file, SvgImportOptions::default())
        .expect("SVG import should succeed")
        .sketch;
    sketch.id = "sk_1".to_string();
    sketch.name = "Signage".to_string();
    if let Some(asset) = &mut sketch.source_asset {
        asset.path = "../assets/logo.svg".to_string();
    }
    sketch.entities.clear();
    sketch.entities.push(SketchEntityEntry {
        id: "txt_1".to_string(),
        name: "Title".to_string(),
        sub_layer: None,
        is_construction: false,
        entity: SketchEntity::Text(SketchTextSpec {
            content: "TEST".to_string(),
            font: SketchFontSource::CustomFile {
                path: "../assets/shop_font.ttf".to_string(),
                sha256: "2".repeat(64),
                face_index: 0,
            },
            ..SketchTextSpec::default()
        }),
    });
    project.sketches.push(sketch);

    {
        let tab = app.active_tab_mut().expect("active tab");
        tab.doc_session.replace_document(project);
        tab.session.project_file_path = Some(dir_a.join("job.chip.toml"));
    }
    assert_eq!(app.undo_len(), 0);

    let save_as_path = dir_b.join("relocated.chip.toml");
    app.save_project_headless(&save_as_path)
        .expect("Save As via save_to_path should succeed");

    // Zero Undo pushed by Save As
    assert_eq!(app.undo_len(), 0);
    assert!(!app.has_unsaved_changes());

    // All three relative paths were re-rooted from `folder_a` to `nested/folder_b`
    let saved = app.project();
    assert_eq!(
        PathBuf::from(&saved.models[0].path),
        PathBuf::from("../../assets/part.step")
    );
    assert_eq!(
        PathBuf::from(&saved.sketches[0].source_asset.as_ref().unwrap().path),
        PathBuf::from("../../assets/logo.svg")
    );
    match &saved.sketches[0].entities[0].entity {
        SketchEntity::Text(spec) => match &spec.font {
            SketchFontSource::CustomFile { path, .. } => {
                assert_eq!(
                    PathBuf::from(path),
                    PathBuf::from("../../assets/shop_font.ttf")
                );
            }
            other => panic!("expected CustomFile font, got {other:?}"),
        },
        other => panic!("expected Text entity, got {other:?}"),
    }
}

#[test]
fn read_only_model_and_gcode_panels_layout_stability_dark_and_light_10_frames() {
    let stl = sample_sculpted_dome_stl_bytes();
    let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

    let mut project = ProjectDocument::new("Stability Project");
    project
        .models
        .push(ModelEntry::new("model_1", "dome.stl", "0".repeat(64)));
    let cache = ToolpathCache::new(4);
    let sim_state = SimulationPanelState::default();

    for theme in [AppTheme::Dark, AppTheme::Light] {
        let ctx = egui::Context::default();
        apply_theme(&ctx, theme);
        let mut lock_uniform = true;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut focus = InspectorFocus::Model { model_idx: 0 };
        let mut gcode_panel = GCodePreviewPanelState::default();
        let mut logs = Vec::new();

        let mut model_settled: Option<egui::Vec2> = None;
        let mut gcode_settled: Option<egui::Vec2> = None;

        for frame in 0..10 {
            let mut model_rect = egui::Rect::NOTHING;
            let mut gcode_rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1280.0, 960.0),
                    )),
                    time: Some(0.1 + frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    if let Some(ir) = egui::Window::new("p58_model_stability")
                        .default_pos(egui::pos2(16.0, 16.0))
                        .default_width(420.0)
                        .default_height(840.0)
                        .max_width(440.0)
                        .max_height(860.0)
                        .show(ui.ctx(), |ui| {
                            let _ = show_model_inspector(
                                ui,
                                ModelInspectorCtx {
                                    project: &project,
                                    model_idx: 0,
                                    cad_doc: Some(&doc),
                                    lock_uniform_scale: &mut lock_uniform,
                                    pick_mode: &mut pick_mode,
                                    focus: &mut focus,
                                },
                            );
                        })
                    {
                        model_rect = ir.response.rect;
                    }

                    if let Some(ir) = egui::Window::new("p58_gcode_stability")
                        .default_pos(egui::pos2(480.0, 16.0))
                        .default_width(760.0)
                        .default_height(460.0)
                        .max_width(780.0)
                        .max_height(480.0)
                        .show(ui.ctx(), |ui| {
                            let _ = gcode_panel.show_ui(
                                ui,
                                GCodePanelCtx {
                                    project: &project,
                                    setup_idx: 0,
                                    cad_doc: None,
                                    cad_revision: 0,
                                    cache: &cache,
                                    project_file_path: None,
                                    sim_state: &sim_state,
                                    logs: &mut logs,
                                },
                            );
                        })
                    {
                        gcode_rect = ir.response.rect;
                    }
                },
            );
            out.textures_delta.clear();

            if frame == 9 {
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect_all_text(&cs.shape, &mut texts);
                }
                for text in &texts {
                    for &ch in &BANNED_GLYPHS {
                        assert!(
                            !text.contains(ch),
                            "{theme:?}: rendered banned glyph '{ch}' in '{text}'"
                        );
                    }
                }
            }

            if frame >= 2 {
                let m_sz = model_rect.size();
                if let Some(base) = model_settled {
                    assert!(
                        (m_sz.x - base.x).abs() <= 1.0 && (m_sz.y - base.y).abs() <= 1.0,
                        "{theme:?} model inspector drifted on frame {frame}: {m_sz:?} vs {base:?}"
                    );
                } else {
                    model_settled = Some(m_sz);
                }

                let g_sz = gcode_rect.size();
                if let Some(base) = gcode_settled {
                    assert!(
                        (g_sz.x - base.x).abs() <= 1.0 && (g_sz.y - base.y).abs() <= 1.0,
                        "{theme:?} gcode preview drifted on frame {frame}: {g_sz:?} vs {base:?}"
                    );
                } else {
                    gcode_settled = Some(g_sz);
                }
            }
        }
    }
}
