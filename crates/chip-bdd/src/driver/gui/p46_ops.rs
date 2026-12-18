//! Phase 46 (`p46-m5`) `GuiDriver` implementations for both cross-driver `p46_execute`
//! parity and `@gui`-only viewport gizmo, Setup Inspector grid, Vector Import modal, and
//! Sketch Inspector group transform workflows.

use std::collections::BTreeMap;

use chip_cam::OperationStatus;
use chip_gui::{PartGizmoMode, PartGizmoPivotMode, app::ChipCutterApp};
use chip_math::DVec3;
use chip_project::ProjectDocument;
use chip_sketch::{SketchTransform2D, SketchTransformAnchor};

use super::{GuiDriver, mcp_bridge_viewport_p45::analyze_offscreen_render_stats};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, key_press, pump_panel_and_assert_ascii_glyphs,
        pump_ui_frame,
    },
    driver::{
        in_process::p46_ops::{collect_setup_part_bounds, in_process_p46_execute},
        p46_types::{
            P46CoreOutcome, P46CoreRequest, P46GuiOutcome, P46GuiRequest, P46GuiSeedKind,
            P46PartBounds,
        },
    },
    registry::StepError,
};

const OFFSCREEN_WIDTH: u32 = 320;
const OFFSCREEN_HEIGHT: u32 = 240;
const SCREEN: egui::Vec2 = egui::vec2(1280.0, 800.0);

fn collect_app_setup_bounds(app: &ChipCutterApp, setup_idx: usize) -> Vec<P46PartBounds> {
    let part_cads = app.part_cad_docs_headless();
    collect_setup_part_bounds(app.project(), setup_idx, &part_cads)
}

impl GuiDriver {
    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: P46CoreRequest,
    ) -> Result<P46CoreOutcome, StepError> {
        in_process_p46_execute(project, model_files, req)
    }

    pub(super) fn p46_gui_execute_impl(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        req: P46GuiRequest,
    ) -> Result<P46GuiOutcome, StepError> {
        let mut ft = 1.0_f64;
        match req {
            P46GuiRequest::SeedWorkspace(kind) => {
                seed_gui_workspace(app, ctx, kind, &mut ft)?;
                Ok(P46GuiOutcome::Seeded)
            }
            P46GuiRequest::GizmoToggleAndEscape => {
                app.set_selected_setup_part(None);
                let _ = pump_ui_frame(
                    ctx,
                    SCREEN,
                    ft,
                    vec![key_press(egui::Key::G, egui::Modifiers::NONE)],
                    |ui| app.render_headless_workspace_frame(ui),
                );
                let activated_translate = app.part_gizmo_state().enabled
                    && app.part_gizmo_state().mode == PartGizmoMode::Translate;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    SCREEN,
                    ft,
                    vec![key_press(egui::Key::R, egui::Modifiers::NONE)],
                    |ui| app.render_headless_workspace_frame(ui),
                );
                let activated_rotate = app.part_gizmo_state().enabled
                    && app.part_gizmo_state().mode == PartGizmoMode::Rotate;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    SCREEN,
                    ft,
                    vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                    |ui| app.render_headless_workspace_frame(ui),
                );
                let dismissed_on_escape = !app.part_gizmo_state().enabled;
                Ok(P46GuiOutcome::GizmoToggleAndEscape {
                    activated_translate,
                    activated_rotate,
                    dismissed_on_escape,
                })
            }
            P46GuiRequest::GizmoDragSnappedHandles { snap_step_mm } => {
                let [
                    pre_drag_translate,
                    post_axial_translate,
                    post_planar_xz_translate,
                    post_planar_yz_translate,
                ] = app
                    .p46_drag_gizmo_handles_headless(snap_step_mm)
                    .map_err(StepError::Execution)?;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                Ok(P46GuiOutcome::GizmoDragSnappedHandles {
                    pre_drag_translate,
                    post_axial_translate,
                    post_planar_xz_translate,
                    post_planar_yz_translate,
                })
            }
            P46GuiRequest::GizmoPivotSwitchAndGridArrange {
                gap_mm,
                max_row_width_mm,
            } => {
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::PartCenter);
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let pivot_part_center = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                ft += 0.016;
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::BottomCenter);
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let pivot_bottom_center = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                ft += 0.016;
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::WcsOrigin);
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let pivot_wcs_origin = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                let setup_idx = app.active_setup_idx();
                let opts = chip_project::ArrangePartsOptions::grid_xy(
                    gap_mm,
                    max_row_width_mm,
                    chip_project::ZGroundMode::Zero,
                );
                let rep = app
                    .arrange_setup_parts_headless(setup_idx, &opts)
                    .map_err(StepError::Execution)?;
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let grid_part_bounds = collect_app_setup_bounds(app, setup_idx);

                Ok(P46GuiOutcome::GizmoPivotSwitchAndGridArrange {
                    pivot_part_center,
                    pivot_bottom_center,
                    pivot_wcs_origin,
                    grid_part_bounds,
                    grid_row_count: rep.row_count,
                })
            }
            P46GuiRequest::GizmoViewportCapture => {
                app.set_part_gizmo_mode_headless(false, PartGizmoMode::Translate);
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let (base_rgba, _base_png) = app
                    .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                    .map_err(StepError::Execution)?;

                let hud_text = app.p46_prepare_gizmo_hud_capture_headless();
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                app.focus_active_setup_wcs_inspector_headless();
                let inspector_screen = egui::vec2(340.0, 800.0);
                let frame_out = pump_ui_frame(ctx, inspector_screen, ft + 0.016, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let mut found_controls = [false; 4];
                let mut any_clipped = false;
                for clipped in &frame_out {
                    if let egui::epaint::Shape::Text(t) = &clipped.shape {
                        let txt = t.galley.text();
                        let idx_opt = match txt {
                            "Off" => Some(0),
                            "Move (G)" => Some(1),
                            "Rotate (R)" => Some(2),
                            "Snap" => Some(3),
                            _ => None,
                        };
                        if let Some(idx) = idx_opt {
                            found_controls[idx] = true;
                            let rect = t.galley.rect.translate(t.pos.to_vec2());
                            if rect.max.x > clipped.clip_rect.max.x + 0.5
                                || rect.max.x > inspector_screen.x + 0.5
                            {
                                any_clipped = true;
                            }
                        }
                    }
                }
                let inspector_gizmo_controls_unclipped =
                    found_controls.iter().all(|&b| b) && !any_clipped;

                let (rgba, png) = app
                    .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                    .map_err(StepError::Execution)?;
                let mut occluded_center_gizmo_pixels = 0_usize;
                for y in (OFFSCREEN_HEIGHT / 2 - 60)..(OFFSCREEN_HEIGHT / 2 + 60) {
                    for x in (OFFSCREEN_WIDTH / 2 - 60)..(OFFSCREEN_WIDTH / 2 + 60) {
                        let idx = ((y * OFFSCREEN_WIDTH + x) * 4) as usize;
                        let dr = (rgba[idx] as i32 - base_rgba[idx] as i32).abs();
                        let dg = (rgba[idx + 1] as i32 - base_rgba[idx + 1] as i32).abs();
                        let db = (rgba[idx + 2] as i32 - base_rgba[idx + 2] as i32).abs();
                        let max_c = rgba[idx].max(rgba[idx + 1]).max(rgba[idx + 2]);
                        let min_c = rgba[idx].min(rgba[idx + 1]).min(rgba[idx + 2]);
                        if (dr + dg + db) > 60 && (max_c - min_c) > 70 {
                            occluded_center_gizmo_pixels += 1;
                        }
                    }
                }
                let stats = analyze_offscreen_render_stats(
                    &rgba,
                    &png,
                    OFFSCREEN_WIDTH,
                    OFFSCREEN_HEIGHT,
                    Some(&base_rgba),
                )?;
                Ok(P46GuiOutcome::GizmoViewportCapture {
                    png_len: png.len(),
                    width: OFFSCREEN_WIDTH,
                    height: OFFSCREEN_HEIGHT,
                    non_bg_pixels: stats.non_background_pixels,
                    unique_colors: stats.distinct_quantized_colors,
                    delta_vs_baseline_pixels: stats.diff_pixels_vs_baseline,
                    occluded_center_gizmo_pixels,
                    inspector_gizmo_controls_unclipped,
                    hud_readout_present: !hud_text.trim().is_empty(),
                })
            }
            P46GuiRequest::VectorImportPreview {
                vector_path,
                uniform_scale,
                center_at_origin,
            } => {
                app.open_vector_import_modal_headless(vector_path);
                let base_dims_mm = app
                    .preview_vector_import_transform_headless(1.0, None, None, false, 0.0)
                    .map_err(StepError::Execution)?;
                let scaled_dims_mm = app
                    .preview_vector_import_transform_headless(
                        uniform_scale,
                        None,
                        None,
                        center_at_origin,
                        0.0,
                    )
                    .map_err(StepError::Execution)?;
                let centered_bbox_center = app.vector_import_preview_center_headless();
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_modals_frame(ui.ctx())
                });
                Ok(P46GuiOutcome::VectorImportPreview {
                    base_dims_mm,
                    scaled_dims_mm,
                    centered_bbox_center,
                })
            }
            P46GuiRequest::SketchInspectorGroupTransform {
                scale,
                dx_mm,
                dy_mm,
                rotation_deg,
            } => {
                let pre_bb = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .ok_or_else(|| StepError::MissingState("sketch bounding box".into()))?;
                let xf = SketchTransform2D::uniform_scale(scale)
                    .with_translate_mm(dx_mm, dy_mm)
                    .with_rotation_deg(rotation_deg)
                    .with_anchor(SketchTransformAnchor::GroupCenter);
                let _ = app
                    .transform_sketch_layer_headless(0, xf)
                    .map_err(StepError::Execution)?;
                let post_bb = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .ok_or_else(|| StepError::MissingState("post sketch bounding box".into()))?;
                let dependent_op_dirty = app
                    .project()
                    .setups
                    .iter()
                    .flat_map(|s| s.operations.iter())
                    .any(|op| matches!(op.runtime_status, OperationStatus::Dirty));
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                Ok(P46GuiOutcome::SketchInspectorGroupTransform {
                    pre_bbox_min: [pre_bb.min.x, pre_bb.min.y],
                    pre_bbox_max: [pre_bb.max.x, pre_bb.max.y],
                    post_bbox_min: [post_bb.min.x, post_bb.min.y],
                    post_bbox_max: [post_bb.max.x, post_bb.max.y],
                    dependent_op_dirty,
                })
            }
            P46GuiRequest::InspectUiStability { vector_path } => {
                app.open_vector_import_modal_headless(vector_path);
                let _ = app.preview_vector_import_transform_headless(1.0, None, None, false, 0.0);
                let import_modal_stability = assert_modal_stability_and_ascii_glyphs(
                    ctx,
                    "vector_import_modal_p46",
                    "chipcutter_vector_import_modal",
                    SCREEN,
                    &mut ft,
                    10,
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                )?;
                let mut exotic_glyph_violations =
                    import_modal_stability.exotic_glyph_violations.clone();
                app.close_vector_import_modal_headless();
                app.focus_first_sketch_inspector_headless();
                let sketch_inspector_texts = pump_panel_and_assert_ascii_glyphs(
                    ctx,
                    "sketch_inspector_group_transform_p46",
                    SCREEN,
                    &mut ft,
                    10,
                    |ui| app.render_headless_inspector_pane(ui),
                )?;
                exotic_glyph_violations.extend(
                    crate::builders::gui_harness::find_exotic_glyph_violations(
                        &sketch_inspector_texts,
                    ),
                );
                Ok(P46GuiOutcome::UiStability {
                    import_modal_stability,
                    sketch_inspector_texts,
                    exotic_glyph_violations,
                })
            }
            P46GuiRequest::Undo => {
                let _ = app.undo_headless();
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let setup_idx = app.active_setup_idx();
                let part_translate = app
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.part_placements.first())
                    .map(|p| p.transform.translate_mm);
                let (sketch_bbox_min, sketch_bbox_max) = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .map_or((None, None), |bb| {
                        (Some([bb.min.x, bb.min.y]), Some([bb.max.x, bb.max.y]))
                    });
                Ok(P46GuiOutcome::UndoRestored {
                    part_translate,
                    sketch_bbox_min,
                    sketch_bbox_max,
                })
            }
        }
    }
}

fn seed_gui_workspace(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    kind: P46GuiSeedKind,
    ft: &mut f64,
) -> Result<(), StepError> {
    use chip_cam::{
        Operation, OperationKind, Setup, SetupModelTransform, SetupPartPlacement, WorkOffsetSlot,
    };
    use chip_math::{DisplayUnit, ParamLength};
    use chip_project::{ModelEntry, compute_sha256_hex};
    use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

    use crate::{
        builders::{geometry::build_parametric_plate_step, tools::flat_endmill},
        driver::TempWorkspacePool,
    };

    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("chip_bdd_gui_p46_{}_{ts}", std::process::id()));
    std::fs::create_dir_all(&dir)
        .map_err(|e| StepError::Execution(format!("create gui seed dir: {e}")))?;
    let project = match kind {
        P46GuiSeedKind::SingleModelSetup { .. } => {
            let bytes = build_parametric_plate_step(
                "part_a.step",
                [36.0, 24.0, 14.0],
                0.0,
                &[],
                &[],
                false,
            )?
            .into_bytes();
            TempWorkspacePool::write_file(&dir, "part_a.step", &bytes)?;
            let mut p = ProjectDocument::new("GUI Single Model");
            p.setups.clear();
            p.models.push(ModelEntry::new(
                "part_a",
                "part_a.step",
                compute_sha256_hex(&bytes),
            ));
            let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
            setup.part_placements.push(SetupPartPlacement {
                model_id: "part_a".into(),
                body_index: None,
                body_name_hint: None,
                included: true,
                transform: SetupModelTransform::IDENTITY,
            });
            p.setups.push(setup);
            p
        }
        P46GuiSeedKind::MultiModelSetup => {
            let bytes_a = build_parametric_plate_step(
                "part_a.step",
                [30.0, 22.0, 12.0],
                0.0,
                &[],
                &[],
                false,
            )?
            .into_bytes();
            let bytes_b = build_parametric_plate_step(
                "part_b.step",
                [28.0, 20.0, 12.0],
                0.0,
                &[],
                &[],
                false,
            )?
            .into_bytes();
            let bytes_c = build_parametric_plate_step(
                "part_c.step",
                [26.0, 18.0, 12.0],
                0.0,
                &[],
                &[],
                false,
            )?
            .into_bytes();
            TempWorkspacePool::write_file(&dir, "part_a.step", &bytes_a)?;
            TempWorkspacePool::write_file(&dir, "part_b.step", &bytes_b)?;
            TempWorkspacePool::write_file(&dir, "part_c.step", &bytes_c)?;
            let mut p = ProjectDocument::new("GUI Multi Model");
            p.setups.clear();
            p.models.push(ModelEntry::new(
                "part_a",
                "part_a.step",
                compute_sha256_hex(&bytes_a),
            ));
            p.models.push(ModelEntry::new(
                "part_b",
                "part_b.step",
                compute_sha256_hex(&bytes_b),
            ));
            p.models.push(ModelEntry::new(
                "part_c",
                "part_c.step",
                compute_sha256_hex(&bytes_c),
            ));
            let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
            setup.part_placements = vec![
                SetupPartPlacement {
                    model_id: "part_a".into(),
                    body_index: None,
                    body_name_hint: None,
                    included: true,
                    transform: SetupModelTransform::with_euler_deg(
                        [0.0, 0.0, 0.0],
                        [0.0, 0.0, 0.0],
                    ),
                },
                SetupPartPlacement {
                    model_id: "part_b".into(),
                    body_index: None,
                    body_name_hint: None,
                    included: true,
                    transform: SetupModelTransform::with_euler_deg(
                        [0.0, 0.0, 0.0],
                        [50.0, 0.0, 0.0],
                    ),
                },
                SetupPartPlacement {
                    model_id: "part_c".into(),
                    body_index: None,
                    body_name_hint: None,
                    included: true,
                    transform: SetupModelTransform::with_euler_deg(
                        [0.0, 0.0, 0.0],
                        [100.0, 0.0, 0.0],
                    ),
                },
            ];
            p.setups.push(setup);
            p
        }
        P46GuiSeedKind::Pure2dSketchWithOp => {
            let mut p = ProjectDocument::new_pure_2d_sheet(
                "GUI Pure2D Group",
                12.0,
                DisplayUnit::Millimeter,
                &[],
            );
            let tool = flat_endmill("em_6mm", 1, 6.0).build();
            let tool_id = tool.id.clone();
            p.ensure_tool_embedded(&tool);
            let mut sk = SketchLayer::new("sketch_1", "Imported Drawing", "setup_1");
            sk.entities.push(SketchEntityEntry {
                id: "rect_1".into(),
                name: "rect_1".into(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    anchor: Default::default(),
                    x: ParamLength::from_mm(40.0),
                    y: ParamLength::from_mm(30.0),
                    width: ParamLength::from_mm(60.0),
                    height: ParamLength::from_mm(40.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                },
            });
            sk.entities.push(SketchEntityEntry {
                id: "rect_2".into(),
                name: "rect_2".into(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Rectangle {
                    anchor: Default::default(),
                    x: ParamLength::from_mm(95.0),
                    y: ParamLength::from_mm(25.0),
                    width: ParamLength::from_mm(30.0),
                    height: ParamLength::from_mm(30.0),
                    corner_radius: ParamLength::from_mm(0.0),
                    rotation_deg: 0.0,
                },
            });
            sk.rebuild_regions(None);
            p.sketches.push(sk);

            let mut op = Operation::new("op_pock", "Pocket Sketch", OperationKind::Pocket2D);
            op.tool_id = Some(tool_id);
            op.selections
                .push(chip_cam::GeometrySelectionItem::SketchLayerAll {
                    sketch_id: "sketch_1".into(),
                    sub_layer: None,
                    reverse: false,
                    side_flip: false,
                });
            op.runtime_status = OperationStatus::Clean;
            p.setups[0].operations.push(op);
            p
        }
    };

    let proj_path = dir.join("gui_seed.chip.toml");
    project
        .save_to_path(&proj_path)
        .map_err(|e| StepError::Execution(format!("save seed project: {e}")))?;
    app.open_project_headless(&proj_path)
        .map_err(|e| StepError::Execution(format!("open_project_headless: {e}")))?;
    if let P46GuiSeedKind::SingleModelSetup {
        activate_gizmo: true,
    } = kind
    {
        app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
    }
    *ft += 0.016;
    let _ = pump_ui_frame(ctx, SCREEN, *ft, vec![], |ui| {
        app.render_headless_workspace_frame(ui)
    });
    Ok(())
}
