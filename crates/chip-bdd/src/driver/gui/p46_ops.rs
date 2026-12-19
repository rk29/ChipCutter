//! Phase 46 (`p46-m5`) `GuiDriver` implementations for both cross-driver `p46_execute`
//! parity (executed through a real headless `ChipCutterApp` instance + `egui` frames) and
//! `@gui`-only viewport gizmo, Setup Inspector grid, Vector Import modal, and Sketch Inspector
//! group transform workflows driven through real rendered `egui` widgets and viewport pointer events.

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument};
use chip_cam::{OperationStatus, SetupPartPlacement};
use chip_gui::{
    GizmoHandle, PartGizmoMode, PartGizmoPivotMode, WorkspacePane, app::ChipCutterApp,
    gizmo_arm_length_mm, panels::InspectorFocus,
};
use chip_math::DVec3;
use chip_project::{
    ArrangePartsOptions, PartAlignMode, ProjectDocument, SetupArrangeMode, ToolpathCache,
    ZGroundMode, parse_part_selector,
};
use chip_sketch::{SketchTransform2D, SketchTransformAnchor};

use super::{GuiDriver, mcp_bridge_viewport_p45::analyze_offscreen_render_stats};
use crate::{
    builders::gui_harness::{
        assert_modal_stability_and_ascii_glyphs, click_primary, collect_texts,
        find_exotic_glyph_violations, find_text_rect, find_text_rect_containing, key_press,
        pump_panel_and_assert_ascii_glyphs, pump_ui_frame,
    },
    driver::{
        TempWorkspacePool,
        in_process::p46_ops::{
            collect_setup_part_bounds, find_setup_idx, find_sketch_idx, load_part_cads,
            resolve_setup_stock_bottom_z, summarize_sketch,
        },
        p46_types::{
            P46AlignMode, P46AlignReport, P46ArrangeMode, P46ArrangeReport, P46CoreOutcome,
            P46CoreRequest, P46GuiOutcome, P46GuiRequest, P46GuiSeedKind, P46PartBounds,
            P46PoseReport, P46ZGroundMode,
        },
    },
    registry::StepError,
};

const OFFSCREEN_WIDTH: u32 = 320;
const OFFSCREEN_HEIGHT: u32 = 240;
const SCREEN: egui::Vec2 = egui::vec2(1280.0, 800.0);
const INSPECTOR_SCREEN: egui::Vec2 = egui::vec2(480.0, 1400.0);

fn collect_app_setup_bounds(app: &ChipCutterApp, setup_idx: usize) -> Vec<P46PartBounds> {
    let part_cads = app.part_cad_docs_headless();
    collect_setup_part_bounds(app.project(), setup_idx, &part_cads)
}

fn shapes_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
    let mut out = Vec::new();
    for cs in shapes {
        collect_texts(&cs.shape, &mut out);
    }
    out
}

/// Finds the first drawn text rect matching `pred` located to the right of `min_x` and within
/// `max_dy` vertical pixels of `row_y`.
fn find_text_rect_matching_near_row(
    shapes: &[egui::epaint::ClippedShape],
    row_y: f32,
    min_x: f32,
    max_dy: f32,
    pred: &impl Fn(&str) -> bool,
) -> Option<egui::Rect> {
    fn visit(
        shape: &egui::Shape,
        row_y: f32,
        min_x: f32,
        max_dy: f32,
        pred: &impl Fn(&str) -> bool,
    ) -> Option<egui::Rect> {
        match shape {
            egui::Shape::Text(t) if pred(t.galley.text()) => {
                let r = t.visual_bounding_rect();
                if r.left() >= min_x && (r.center().y - row_y).abs() <= max_dy {
                    Some(r)
                } else {
                    None
                }
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| visit(s, row_y, min_x, max_dy, pred)),
            _ => None,
        }
    }
    shapes
        .iter()
        .find_map(|cs| visit(&cs.shape, row_y, min_x, max_dy, pred))
}

/// Clicks an `egui::DragValue` at `pos` to enter inline text-edit mode, replaces its text with
/// `value_text`, presses Enter, and settles one frame.
fn edit_drag_value_at(
    ctx: &egui::Context,
    screen: egui::Vec2,
    ft: &mut f64,
    pos: egui::Pos2,
    value_text: String,
    mut render_fn: impl FnMut(&mut egui::Ui),
) -> Vec<egui::epaint::ClippedShape> {
    *ft += 0.016;
    let _ = pump_ui_frame(ctx, screen, *ft, click_primary(pos), &mut render_fn);
    *ft += 0.016;
    let events = vec![
        key_press(egui::Key::A, egui::Modifiers::COMMAND),
        egui::Event::Text(value_text),
        key_press(egui::Key::Enter, egui::Modifiers::NONE),
    ];
    let _ = pump_ui_frame(ctx, screen, *ft, events, &mut render_fn);
    *ft += 0.016;
    pump_ui_frame(ctx, screen, *ft, vec![], &mut render_fn)
}

/// Counts distinct Y rows in arranged part bounds by grouping parts whose `min_mm[1]` values are
/// within `0.5 mm`.
fn count_distinct_grid_rows(parts: &[P46PartBounds]) -> usize {
    let mut row_ys: Vec<f64> = Vec::new();
    for p in parts {
        if !row_ys.iter().any(|&y| (y - p.min_mm[1]).abs() < 0.5) {
            row_ys.push(p.min_mm[1]);
        }
    }
    row_ys.len()
}

/// Counts pixels where two RGBA buffers differ by more than a small per-channel threshold.
fn count_rgba_diff_pixels(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0.iter())
        .filter(|(pa, pb)| {
            (pa[0] as i32 - pb[0] as i32).abs()
                + (pa[1] as i32 - pb[1] as i32).abs()
                + (pa[2] as i32 - pb[2] as i32).abs()
                > 12
        })
        .count()
}

/// Runs a real viewport pointer press -> drag -> release sequence on `WorkspacePane::Viewport3D`
/// (driving `handle_part_gizmo_viewport_interaction`), verifying `expected_handle` was grabbed and
/// returning the committed part translation.
fn perform_viewport_gizmo_drag(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
    expected_handle: GizmoHandle,
    start_world: DVec3,
    end_world: DVec3,
) -> Result<[f64; 3], StepError> {
    let vp_rect = egui::Rect::from_min_size(egui::Pos2::ZERO, SCREEN);
    let start_pos = app
        .camera()
        .project_world_to_screen(start_world, vp_rect)
        .ok_or_else(|| StepError::Execution(format!("project start for {expected_handle:?}")))?;
    let end_pos = app
        .camera()
        .project_world_to_screen(end_world, vp_rect)
        .ok_or_else(|| StepError::Execution(format!("project end for {expected_handle:?}")))?;

    // 1. Hover over the handle
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        SCREEN,
        *ft,
        vec![egui::Event::PointerMoved(start_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );

    // 2. Press primary button on the handle
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        SCREEN,
        *ft,
        vec![
            egui::Event::PointerMoved(start_pos),
            egui::Event::PointerButton {
                pos: start_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );

    let grabbed = app
        .part_gizmo_state()
        .active_drag
        .as_ref()
        .map(|d| d.handle);
    if grabbed != Some(expected_handle) {
        return Err(StepError::Assertion(format!(
            "viewport pointer press expected gizmo handle {expected_handle:?}, got {grabbed:?} (start_pos={start_pos:?})"
        )));
    }

    // 3. Drag pointer while primary button remains held
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        SCREEN,
        *ft,
        vec![egui::Event::PointerMoved(end_pos)],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );

    // 4. Release primary button -> commits single atomic Undo snapshot
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        SCREEN,
        *ft,
        vec![
            egui::Event::PointerMoved(end_pos),
            egui::Event::PointerButton {
                pos: end_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ],
        |ui| app.render_headless_single_pane(ui, WorkspacePane::Viewport3D),
    );

    if app.part_gizmo_state().active_drag.is_some() {
        return Err(StepError::Assertion(
            "active gizmo drag did not clear on pointer release".into(),
        ));
    }

    let setup_idx = app.active_setup_idx();
    app.project()
        .setups
        .get(setup_idx)
        .and_then(|s| s.part_placements.first())
        .map(|p| p.transform.translate_mm)
        .ok_or_else(|| StepError::MissingState("committed gizmo part placement".into()))
}

/// Expands the `"Layer / Group Transform"` collapsible card in the rendered Sketch Inspector and
/// returns the shapes of the expanded frame (asserting `"Layer Bounds:"` is visible).
fn expand_sketch_group_transform_card(
    app: &mut ChipCutterApp,
    ctx: &egui::Context,
    ft: &mut f64,
) -> Result<Vec<egui::epaint::ClippedShape>, StepError> {
    app.focus_first_sketch_inspector_headless();
    *ft += 0.016;
    let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
        app.render_headless_inspector_pane(ui)
    });
    if find_text_rect_containing(&shapes, "Layer Bounds:").is_some() {
        return Ok(shapes);
    }
    let header_rect =
        find_text_rect_containing(&shapes, "Layer / Group Transform").ok_or_else(|| {
            StepError::Assertion("Sketch Inspector missing 'Layer / Group Transform' header".into())
        })?;
    *ft += 0.016;
    let _ = pump_ui_frame(
        ctx,
        INSPECTOR_SCREEN,
        *ft,
        click_primary(header_rect.center()),
        |ui| app.render_headless_inspector_pane(ui),
    );
    *ft += 0.016;
    let expanded = pump_ui_frame(ctx, INSPECTOR_SCREEN, *ft, vec![], |ui| {
        app.render_headless_inspector_pane(ui)
    });
    if find_text_rect_containing(&expanded, "Layer Bounds:").is_none() {
        return Err(StepError::Assertion(
            "'Layer Bounds:' did not render after expanding 'Layer / Group Transform'".into(),
        ));
    }
    Ok(expanded)
}

impl GuiDriver {
    fn install_p46_project_into_app(
        &mut self,
        project: &ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        active_setup_idx: usize,
        ft: &mut f64,
    ) -> Result<BTreeMap<String, CadDocument>, StepError> {
        let part_cads = load_part_cads(project, model_files)?;
        if !part_cads.is_empty() {
            self.app.install_headless_multimodel_scene(
                project.clone(),
                part_cads.clone(),
                1,
                ToolpathCache::new(8),
                active_setup_idx,
            );
        } else {
            self.app
                .install_headless_project_only(project.clone(), None, active_setup_idx);
        }
        *ft += 0.016;
        let _ = pump_ui_frame(&self.ctx, SCREEN, *ft, vec![], |ui| {
            self.app.render_headless_workspace_frame(ui)
        });
        Ok(part_cads)
    }

    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: P46CoreRequest,
    ) -> Result<P46CoreOutcome, StepError> {
        let mut ft = self.ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            P46CoreRequest::ArrangeParts(r) => {
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let _ =
                    self.install_p46_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let opts = ArrangePartsOptions {
                    mode: match r.mode {
                        P46ArrangeMode::LinearX => SetupArrangeMode::LinearX,
                        P46ArrangeMode::LinearY => SetupArrangeMode::LinearY,
                        P46ArrangeMode::GridXY { max_row_width_mm } => {
                            SetupArrangeMode::GridXY { max_row_width_mm }
                        }
                    },
                    gap_mm: r.gap_mm,
                    ground_z: match r.ground_z {
                        P46ZGroundMode::Zero => ZGroundMode::Zero,
                        P46ZGroundMode::StockBottom => ZGroundMode::StockBottom,
                        P46ZGroundMode::CustomZ(z) => ZGroundMode::CustomZ(z),
                    },
                    part_selectors: r.part_selectors,
                };
                let rep = self
                    .app
                    .arrange_setup_parts_headless(setup_idx, &opts)
                    .map_err(StepError::Execution)?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui)
                });
                *project = self.app.project().clone();
                let part_cads = self.app.part_cad_docs_headless();
                let stock_bottom_z =
                    resolve_setup_stock_bottom_z(self.app.project(), setup_idx, &part_cads);
                let parts = collect_setup_part_bounds(self.app.project(), setup_idx, &part_cads);
                Ok(P46CoreOutcome::Arrange(P46ArrangeReport {
                    row_count: rep.row_count,
                    stock_bottom_z,
                    parts,
                }))
            }
            P46CoreRequest::AlignParts(r) => {
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let _ =
                    self.install_p46_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let mode = match r.mode {
                    P46AlignMode::Bottoms => PartAlignMode::Bottoms,
                    P46AlignMode::Tops => PartAlignMode::Tops,
                    P46AlignMode::CenterX => PartAlignMode::CenterX,
                    P46AlignMode::CenterY => PartAlignMode::CenterY,
                };
                let _ = self
                    .app
                    .align_setup_parts_headless(
                        setup_idx,
                        mode,
                        &r.part_selectors,
                        r.reference.as_deref(),
                    )
                    .map_err(StepError::Execution)?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui)
                });
                *project = self.app.project().clone();
                let parts = collect_app_setup_bounds(&self.app, setup_idx);
                Ok(P46CoreOutcome::Align(P46AlignReport { parts }))
            }
            P46CoreRequest::SetPartPose(r) => {
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let _ =
                    self.install_p46_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let (model_id, body_index) = parse_part_selector(&r.part_selector)
                    .map_err(|e| StepError::Execution(e.to_string()))?;
                let part_doc = self
                    .app
                    .part_model_doc_headless(&model_id)
                    .cloned()
                    .ok_or_else(|| StepError::MissingState(format!("part CAD '{model_id}'")))?;
                let existing = self
                    .app
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| {
                        s.part_placements
                            .iter()
                            .find(|p| p.matches_key(&model_id, body_index))
                            .cloned()
                    })
                    .unwrap_or_else(|| match body_index {
                        Some(bi) => SetupPartPlacement::for_body(model_id.clone(), bi, None),
                        None => SetupPartPlacement::new(model_id.clone()),
                    });
                let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
                let mut pose = existing.transform;

                if let Some(face_raw) = r.lay_flat_face {
                    let face = part_doc
                        .face(chip_cad::FaceId(face_raw))
                        .ok_or_else(|| StepError::Execution(format!("missing face {face_raw}")))?;
                    let posed_normal = pose.transform_dir(face.signature.normal_or_axis);
                    let cur_aabb = pose.posed_aabb_for_doc(&part_doc, &body_filter);
                    let pivot = if cur_aabb.is_valid() {
                        cur_aabb.center()
                    } else {
                        DVec3::ZERO
                    };
                    pose = pose.laid_flat_normal_to_neg_z(posed_normal, pivot);
                }

                if let (Some(axis_arr), Some(angle_deg)) = (r.rot_axis, r.rot_angle_deg) {
                    let axis = DVec3::from_array(axis_arr);
                    let cur_aabb = pose.posed_aabb_for_doc(&part_doc, &body_filter);
                    let pivot = if cur_aabb.is_valid() {
                        cur_aabb.center()
                    } else {
                        DVec3::ZERO
                    };
                    pose = pose
                        .rotated_axis_angle_deg(axis, angle_deg, pivot)
                        .map_err(|e| StepError::Execution(e.to_string()))?;
                }

                if r.drop_z0 {
                    let aabb = pose.posed_aabb_for_doc(&part_doc, &body_filter);
                    pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
                }

                let _ = self
                    .app
                    .set_setup_part_pose_headless(
                        setup_idx,
                        &model_id,
                        body_index,
                        None,
                        Some(pose),
                    )
                    .map_err(StepError::Execution)?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui)
                });
                *project = self.app.project().clone();
                let all_bounds = collect_app_setup_bounds(&self.app, setup_idx);
                let part = all_bounds
                    .into_iter()
                    .find(|p| p.part_key == r.part_selector)
                    .ok_or_else(|| {
                        StepError::MissingState(format!("part '{}'", r.part_selector))
                    })?;
                let other_setup_poses = self
                    .app
                    .project()
                    .setups
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != setup_idx)
                    .map(|(_, s)| (s.model_transform.translate_mm, s.model_transform.rotate_deg))
                    .collect();
                Ok(P46CoreOutcome::Pose(P46PoseReport {
                    part,
                    other_setup_poses,
                }))
            }
            P46CoreRequest::InspectSetupParts { setup_id } => {
                let setup_idx = find_setup_idx(project, &setup_id)?;
                let _ =
                    self.install_p46_project_into_app(project, model_files, setup_idx, &mut ft)?;
                Ok(P46CoreOutcome::SetupParts(collect_app_setup_bounds(
                    &self.app, setup_idx,
                )))
            }
            P46CoreRequest::TransformSketch(r) => {
                let idx = find_sketch_idx(project, &r.sketch_id)?;
                let _ = self.install_p46_project_into_app(project, model_files, 0, &mut ft)?;
                self.app
                    .set_inspector_focus(InspectorFocus::Sketch { sketch_idx: idx });
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_inspector_pane(ui)
                });
                let xf = SketchTransform2D {
                    scale_xy: r.scale_xy,
                    fit_width_mm: r.fit_width_mm,
                    fit_height_mm: r.fit_height_mm,
                    rotation_deg: r.rotation_deg,
                    translate_mm: r.translate_mm,
                    center_at_origin: r.center_at_origin,
                    anchor: if r.anchor_origin {
                        SketchTransformAnchor::Origin
                    } else {
                        SketchTransformAnchor::GroupCenter
                    },
                };
                let _ = self
                    .app
                    .transform_sketch_layer_headless(idx, xf)
                    .map_err(StepError::Execution)?;
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_inspector_pane(ui)
                });
                *project = self.app.project().clone();
                Ok(P46CoreOutcome::Sketch(summarize_sketch(
                    &self.app.project().sketches[idx],
                )))
            }
            P46CoreRequest::Import2dTransformed(r) => {
                let setup_idx = find_setup_idx(project, &r.setup_id)?;
                let _ =
                    self.install_p46_project_into_app(project, model_files, setup_idx, &mut ft)?;
                let pre_count = self.app.project().sketches.len();
                self.app.open_vector_import_modal_headless(r.file_path);
                let _ = self
                    .app
                    .preview_vector_import_transform_headless(
                        r.scale.unwrap_or(1.0),
                        r.fit_width_mm,
                        r.fit_height_mm,
                        r.center_at_origin,
                        r.rotation_deg,
                    )
                    .map_err(StepError::Execution)?;
                let mut modal_shapes = Vec::new();
                for _ in 0..2 {
                    ft += 0.016;
                    modal_shapes = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                        self.app.render_headless_modals_frame(ui.ctx())
                    });
                }
                let commit_rect = find_text_rect(&modal_shapes, "Add Sketch to Current Project")
                    .ok_or_else(|| {
                        StepError::Assertion(
                            "VectorImportModal missing 'Add Sketch to Current Project' button"
                                .into(),
                        )
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    &self.ctx,
                    SCREEN,
                    ft,
                    click_primary(commit_rect.center()),
                    |ui| self.app.render_headless_modals_frame(ui.ctx()),
                );
                ft += 0.016;
                let _ = pump_ui_frame(&self.ctx, SCREEN, ft, vec![], |ui| {
                    self.app.render_headless_workspace_frame(ui)
                });
                if self.app.project().sketches.len() <= pre_count {
                    return Err(StepError::Assertion(
                        "clicking 'Add Sketch to Current Project' did not commit sketch".into(),
                    ));
                }
                *project = self.app.project().clone();
                let sk =
                    self.app.project().sketches.last().ok_or_else(|| {
                        StepError::MissingState("committed imported sketch".into())
                    })?;
                Ok(P46CoreOutcome::Sketch(summarize_sketch(sk)))
            }
            P46CoreRequest::InspectSketch { sketch_id } => {
                let idx = find_sketch_idx(project, &sketch_id)?;
                let _ = self.install_p46_project_into_app(project, model_files, 0, &mut ft)?;
                Ok(P46CoreOutcome::Sketch(summarize_sketch(
                    &self.app.project().sketches[idx],
                )))
            }
        }
    }

    pub(super) fn p46_gui_execute_impl(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        req: P46GuiRequest,
    ) -> Result<P46GuiOutcome, StepError> {
        let mut ft = ctx.input(|i| i.time).max(1.0) + 0.016;
        match req {
            P46GuiRequest::SeedWorkspace(kind) => {
                self.seed_gui_workspace(app, ctx, kind, &mut ft)?;
                Ok(P46GuiOutcome::Seeded)
            }
            P46GuiRequest::GizmoActivateAndSwitchMode => {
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
                Ok(P46GuiOutcome::GizmoActivated {
                    activated_translate,
                    activated_rotate,
                })
            }
            P46GuiRequest::GizmoDismissWithEscape => {
                let was_enabled = app.part_gizmo_state().enabled;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    SCREEN,
                    ft,
                    vec![key_press(egui::Key::Escape, egui::Modifiers::NONE)],
                    |ui| app.render_headless_workspace_frame(ui),
                );
                let dismissed_on_escape = was_enabled && !app.part_gizmo_state().enabled;
                Ok(P46GuiOutcome::GizmoDismissed {
                    dismissed_on_escape,
                })
            }
            P46GuiRequest::GizmoDragSnappedHandles { snap_step_mm } => {
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
                app.part_gizmo_state_mut().snap_enabled = true;
                app.part_gizmo_state_mut().snap_linear_mm = snap_step_mm;

                let setup_idx = app.active_setup_idx();
                let pre_drag_translate = app
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.part_placements.first())
                    .map(|p| p.transform.translate_mm)
                    .ok_or_else(|| StepError::MissingState("initial part placement".into()))?;
                let pivot = app.part_gizmo_pivot_world_headless().unwrap_or(DVec3::ZERO);

                // Position camera in the (+X, +Y, +Z) octant looking cleanly at `pivot` so the
                // axial X arrow and planar XZ / YZ squares are completely disjoint on screen
                // and well above the grazing-angle rejection threshold.
                {
                    let cam = app.camera_mut();
                    cam.target_mm = pivot;
                    cam.yaw_rad = 42.0_f64.to_radians();
                    cam.pitch_rad = 34.0_f64.to_radians();
                    cam.distance_mm = 110.0;
                }
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D)
                });

                let arm_len = gizmo_arm_length_mm(app.camera(), pivot);
                let approx_eq = |a: [f64; 3], b: [f64; 3]| -> bool {
                    (0..3).all(|k| (a[k] - b[k]).abs() < 0.05)
                };

                // 1. Axial X handle drag through real viewport pointer interaction + atomic Undo
                let x_start = pivot + DVec3::X * (arm_len * 0.78);
                let x_end = x_start + DVec3::X * (snap_step_mm * 2.3);
                let post_axial_translate = perform_viewport_gizmo_drag(
                    app,
                    ctx,
                    &mut ft,
                    GizmoHandle::TranslateX,
                    x_start,
                    x_end,
                )?;
                let _ = app.undo_headless();
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D)
                });
                let axial_undo_restored = app
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.part_placements.first())
                    .is_some_and(|p| approx_eq(p.transform.translate_mm, pre_drag_translate));

                // 2. Planar XZ handle drag through real viewport pointer interaction + atomic Undo
                let xz_start = pivot + DVec3::new(arm_len * 0.32, 0.0, arm_len * 0.32);
                let xz_end = xz_start + DVec3::new(snap_step_mm * 1.4, 0.0, snap_step_mm * 1.7);
                let post_planar_xz_translate = perform_viewport_gizmo_drag(
                    app,
                    ctx,
                    &mut ft,
                    GizmoHandle::TranslateXZ,
                    xz_start,
                    xz_end,
                )?;
                let _ = app.undo_headless();
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D)
                });
                let planar_xz_undo_restored = app
                    .project()
                    .setups
                    .get(setup_idx)
                    .and_then(|s| s.part_placements.first())
                    .is_some_and(|p| approx_eq(p.transform.translate_mm, pre_drag_translate));

                // 3. Planar YZ handle drag left committed for the scenario's `And I invoke undo`
                let yz_start = pivot + DVec3::new(0.0, arm_len * 0.32, arm_len * 0.32);
                let yz_end = yz_start + DVec3::new(0.0, snap_step_mm * 1.8, snap_step_mm * 1.3);
                let post_planar_yz_translate = perform_viewport_gizmo_drag(
                    app,
                    ctx,
                    &mut ft,
                    GizmoHandle::TranslateYZ,
                    yz_start,
                    yz_end,
                )?;

                Ok(P46GuiOutcome::GizmoDragSnappedHandles {
                    pre_drag_translate,
                    post_axial_translate,
                    post_planar_xz_translate,
                    post_planar_yz_translate,
                    axial_undo_restored,
                    planar_xz_undo_restored,
                })
            }
            P46GuiRequest::GizmoSwitchPivotModes => {
                app.focus_active_setup_wcs_inspector_headless();
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Translate);
                app.set_part_gizmo_pivot_headless(PartGizmoPivotMode::PartCenter);
                ft += 0.016;
                let mut shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                // Click "Move (G)" in the rendered Setup Inspector toolbar to verify UI binding
                if let Some(move_rect) = find_text_rect(&shapes, "Move (G)") {
                    ft += 0.016;
                    shapes = pump_ui_frame(
                        ctx,
                        INSPECTOR_SCREEN,
                        ft,
                        click_primary(move_rect.center()),
                        |ui| app.render_headless_inspector_pane(ui),
                    );
                }
                let pivot_part_center = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                // Click Pivot ComboBox ("Part Center") -> select "Bottom Center"
                let cb_rect = find_text_rect(&shapes, "Part Center").ok_or_else(|| {
                    StepError::Assertion("Pivot ComboBox 'Part Center' not rendered".into())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(cb_rect.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let popup_shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let bottom_rect =
                    find_text_rect(&popup_shapes, "Bottom Center").ok_or_else(|| {
                        StepError::Assertion("Pivot ComboBox option 'Bottom Center' missing".into())
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(bottom_rect.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let pivot_bottom_center = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                // Click Pivot ComboBox ("Bottom Center") -> select "WCS Origin"
                let cb_rect2 = find_text_rect(&shapes, "Bottom Center").ok_or_else(|| {
                    StepError::Assertion("Pivot ComboBox 'Bottom Center' not rendered".into())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(cb_rect2.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let popup_shapes2 = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let wcs_rect = find_text_rect(&popup_shapes2, "WCS Origin").ok_or_else(|| {
                    StepError::Assertion("Pivot ComboBox option 'WCS Origin' missing".into())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(wcs_rect.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let pivot_wcs_origin = app
                    .part_gizmo_pivot_world_headless()
                    .unwrap_or(DVec3::ZERO)
                    .to_array();

                Ok(P46GuiOutcome::GizmoPivotSwitched {
                    pivot_part_center,
                    pivot_bottom_center,
                    pivot_wcs_origin,
                })
            }
            P46GuiRequest::InspectorArrangeGrid => {
                app.focus_active_setup_wcs_inspector_headless();
                ft += 0.016;
                let shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let grid_btn = find_text_rect(&shapes, "2D Grid").ok_or_else(|| {
                    StepError::Assertion("PartPlacementsCard missing '2D Grid' toggle".into())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(grid_btn.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let shapes2 = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let arrange_btn =
                    find_text_rect(&shapes2, "Arrange Parts in XY").ok_or_else(|| {
                        StepError::Assertion(
                            "PartPlacementsCard missing 'Arrange Parts in XY' button".into(),
                        )
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(arrange_btn.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let setup_idx = app.active_setup_idx();
                let grid_part_bounds = collect_app_setup_bounds(app, setup_idx);
                let grid_row_count = count_distinct_grid_rows(&grid_part_bounds);
                Ok(P46GuiOutcome::InspectorGridArranged {
                    grid_part_bounds,
                    grid_row_count,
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

                // 1. Translate mode (axial + planar XY/XZ/YZ handles) + active drag HUD overlay
                let hud_text = app.p46_prepare_gizmo_hud_capture_headless();
                ft += 0.016;
                let vp_shapes = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_single_pane(ui, WorkspacePane::Viewport3D)
                });
                let vp_texts = shapes_texts(&vp_shapes);
                let hud_rendered_texts_matched = !hud_text.trim().is_empty()
                    && vp_texts
                        .iter()
                        .any(|t| t.contains("dX") && t.contains("Pivot:"));

                app.focus_active_setup_wcs_inspector_headless();
                let narrow_inspector = egui::vec2(340.0, 800.0);
                ft += 0.016;
                let frame_out = pump_ui_frame(ctx, narrow_inspector, ft, vec![], |ui| {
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
                                || rect.max.x > narrow_inspector.x + 0.5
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

                // 2. Rotate mode (X/Y/Z rotation rings) offscreen render capture & delta check
                app.part_gizmo_state_mut().active_drag = None;
                app.set_part_gizmo_mode_headless(true, PartGizmoMode::Rotate);
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let (rot_rgba, rot_png) = app
                    .capture_viewport_offscreen_headless(OFFSCREEN_WIDTH, OFFSCREEN_HEIGHT)
                    .map_err(StepError::Execution)?;
                let rot_stats = analyze_offscreen_render_stats(
                    &rot_rgba,
                    &rot_png,
                    OFFSCREEN_WIDTH,
                    OFFSCREEN_HEIGHT,
                    Some(&base_rgba),
                )?;
                let rotate_vs_translate_delta_pixels = count_rgba_diff_pixels(&rot_rgba, &rgba);

                Ok(P46GuiOutcome::GizmoViewportCapture {
                    png_len: png.len(),
                    width: OFFSCREEN_WIDTH,
                    height: OFFSCREEN_HEIGHT,
                    non_bg_pixels: stats.non_background_pixels,
                    unique_colors: stats.distinct_quantized_colors,
                    delta_vs_baseline_pixels: stats.diff_pixels_vs_baseline,
                    rotate_delta_vs_baseline_pixels: rot_stats.diff_pixels_vs_baseline,
                    rotate_vs_translate_delta_pixels,
                    occluded_center_gizmo_pixels,
                    inspector_gizmo_controls_unclipped,
                    hud_readout_present: !hud_text.trim().is_empty(),
                    hud_rendered_texts_matched,
                })
            }
            P46GuiRequest::VectorImportPreview {
                vector_path,
                uniform_scale,
                center_at_origin,
            } => {
                app.open_vector_import_modal_headless(vector_path);
                let mut shapes = Vec::new();
                for _ in 0..2 {
                    ft += 0.016;
                    shapes = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                        app.render_headless_modals_frame(ui.ctx())
                    });
                }
                let base_dims_mm = app
                    .vector_import_modal_mut()
                    .preview_bounding_box_mm()
                    .ok_or_else(|| StepError::MissingState("vector import base preview".into()))?;

                // Click "Scale" selectable label in the rendered modal
                let scale_btn = find_text_rect(&shapes, "Scale").ok_or_else(|| {
                    StepError::Assertion("VectorImportModal missing 'Scale' toggle".into())
                })?;
                ft += 0.016;
                shapes = pump_ui_frame(ctx, SCREEN, ft, click_primary(scale_btn.center()), |ui| {
                    app.render_headless_modals_frame(ui.ctx())
                });

                // Edit the uniform scale DragValue ("1x") on the Scale row
                let scale_dv = find_text_rect_matching_near_row(
                    &shapes,
                    scale_btn.center().y,
                    scale_btn.right(),
                    14.0,
                    &|t| t.ends_with('x'),
                )
                .ok_or_else(|| {
                    StepError::Assertion("VectorImportModal missing uniform scale DragValue".into())
                })?;
                shapes = edit_drag_value_at(
                    ctx,
                    SCREEN,
                    &mut ft,
                    scale_dv.center(),
                    format!("{uniform_scale}"),
                    |ui| app.render_headless_modals_frame(ui.ctx()),
                );

                // Click "Center at (0,0)" checkbox when requested
                if center_at_origin {
                    let center_cb = find_text_rect_containing(&shapes, "Center at (0,0)")
                        .ok_or_else(|| {
                            StepError::Assertion(
                                "VectorImportModal missing 'Center at (0,0)' checkbox".into(),
                            )
                        })?;
                    ft += 0.016;
                    let _ =
                        pump_ui_frame(ctx, SCREEN, ft, click_primary(center_cb.center()), |ui| {
                            app.render_headless_modals_frame(ui.ctx())
                        });
                }

                // Settle modal frames so `dirty_preview` recomputes live Group Bounds text
                for _ in 0..2 {
                    ft += 0.016;
                    shapes = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                        app.render_headless_modals_frame(ui.ctx())
                    });
                }

                let scaled_dims_mm = app
                    .vector_import_modal_mut()
                    .preview_bounding_box_mm()
                    .ok_or_else(|| {
                        StepError::MissingState("vector import scaled preview".into())
                    })?;
                let centered_bbox_center = app.vector_import_preview_center_headless();
                let modal_texts = shapes_texts(&shapes);
                let expected_w_str = app.project().display_units.format_length(scaled_dims_mm.0);
                let expected_h_str = app.project().display_units.format_length(scaled_dims_mm.1);
                let preview_group_bounds_rendered = modal_texts.iter().any(|t| {
                    t.contains("Group Bounds:")
                        && t.contains(&expected_w_str)
                        && t.contains(&expected_h_str)
                });

                // Click "Add Sketch to Current Project" to commit the previewed sketch
                let pre_sketch_count = app.project().sketches.len();
                let commit_btn = find_text_rect(&shapes, "Add Sketch to Current Project")
                    .ok_or_else(|| {
                        StepError::Assertion(
                            "VectorImportModal missing 'Add Sketch to Current Project' button"
                                .into(),
                        )
                    })?;
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, click_primary(commit_btn.center()), |ui| {
                    app.render_headless_modals_frame(ui.ctx())
                });
                ft += 0.016;
                let _ = pump_ui_frame(ctx, SCREEN, ft, vec![], |ui| {
                    app.render_headless_workspace_frame(ui)
                });
                let committed_sketch_count = app
                    .project()
                    .sketches
                    .len()
                    .saturating_sub(pre_sketch_count);
                let (committed_bbox_dims_mm, committed_bbox_center) = app
                    .project()
                    .sketches
                    .last()
                    .and_then(|s| s.bounding_box_2d())
                    .map_or(((0.0, 0.0), [0.0, 0.0]), |bb| {
                        let sz = bb.size();
                        let c = bb.center();
                        ((sz.x, sz.y), [c.x, c.y])
                    });

                Ok(P46GuiOutcome::VectorImportPreview {
                    base_dims_mm,
                    scaled_dims_mm,
                    centered_bbox_center,
                    preview_group_bounds_rendered,
                    committed_sketch_count,
                    committed_bbox_dims_mm,
                    committed_bbox_center,
                })
            }
            P46GuiRequest::SketchInspectorGroupTransform {
                scale,
                dx_mm,
                dy_mm,
                rotation_deg,
            } => {
                let mut shapes = expand_sketch_group_transform_card(app, ctx, &mut ft)?;
                let layer_bounds_rendered =
                    find_text_rect_containing(&shapes, "Layer Bounds:").is_some();

                let pre_bb = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .ok_or_else(|| StepError::MissingState("sketch bounding box".into()))?;

                // 1. Click "Center at Origin" button in the rendered card, verify, then Undo back
                //    to `pre_bb` so the subsequent `Apply` is tested from the exact initial state.
                let center_btn = find_text_rect(&shapes, "Center at Origin").ok_or_else(|| {
                    StepError::Assertion(
                        "Sketch Inspector missing 'Center at Origin' button".into(),
                    )
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(center_btn.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                let center_origin_verified = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .is_some_and(|bb| {
                        let c = bb.center();
                        c.x.abs() < 0.05 && c.y.abs() < 0.05
                    });
                let _ = app.undo_headless();
                ft += 0.016;
                shapes = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });

                // 2. Drive rendered Scale, dX, dY, and Rotate DragValues inside the expanded card
                let scale_row = find_text_rect(&shapes, "Size / Scale").ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing 'Size / Scale' row".into())
                })?;
                let scale_dv = find_text_rect_matching_near_row(
                    &shapes,
                    scale_row.center().y,
                    scale_row.right(),
                    14.0,
                    &|t| t.ends_with('x'),
                )
                .ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing scale DragValue".into())
                })?;
                shapes = edit_drag_value_at(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    scale_dv.center(),
                    format!("{scale}"),
                    |ui| app.render_headless_inspector_pane(ui),
                );

                let dx_lbl = find_text_rect(&shapes, "dX:").ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing 'dX:' label".into())
                })?;
                let dx_dv = find_text_rect_matching_near_row(
                    &shapes,
                    dx_lbl.center().y,
                    dx_lbl.right(),
                    14.0,
                    &|t| t.contains("mm"),
                )
                .ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing dX DragValue".into())
                })?;
                shapes = edit_drag_value_at(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    dx_dv.center(),
                    format!("{dx_mm}"),
                    |ui| app.render_headless_inspector_pane(ui),
                );

                let dy_lbl = find_text_rect(&shapes, "dY:").ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing 'dY:' label".into())
                })?;
                let dy_dv = find_text_rect_matching_near_row(
                    &shapes,
                    dy_lbl.center().y,
                    dy_lbl.right(),
                    14.0,
                    &|t| t.contains("mm"),
                )
                .ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing dY DragValue".into())
                })?;
                shapes = edit_drag_value_at(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    dy_dv.center(),
                    format!("{dy_mm}"),
                    |ui| app.render_headless_inspector_pane(ui),
                );

                let rot_row = find_text_rect(&shapes, "Rotate (deg)").ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing 'Rotate (deg)' row".into())
                })?;
                let rot_dv = find_text_rect_matching_near_row(
                    &shapes,
                    rot_row.center().y,
                    rot_row.right(),
                    14.0,
                    &|t| t.contains("deg"),
                )
                .ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing Rotate DragValue".into())
                })?;
                shapes = edit_drag_value_at(
                    ctx,
                    INSPECTOR_SCREEN,
                    &mut ft,
                    rot_dv.center(),
                    format!("{rotation_deg}"),
                    |ui| app.render_headless_inspector_pane(ui),
                );

                // 3. Click "Apply" button in the rendered card
                let apply_btn = find_text_rect(&shapes, "Apply").ok_or_else(|| {
                    StepError::Assertion("Sketch Inspector missing 'Apply' button".into())
                })?;
                ft += 0.016;
                let _ = pump_ui_frame(
                    ctx,
                    INSPECTOR_SCREEN,
                    ft,
                    click_primary(apply_btn.center()),
                    |ui| app.render_headless_inspector_pane(ui),
                );
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });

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

                // 4. Verify Undo + Redo roundtrip (leaving post-Apply active for `And I invoke undo`)
                let _ = app.undo_headless();
                let _ = app.redo_headless();
                ft += 0.016;
                let _ = pump_ui_frame(ctx, INSPECTOR_SCREEN, ft, vec![], |ui| {
                    app.render_headless_inspector_pane(ui)
                });
                let redo_restored_post_bbox = app
                    .project()
                    .sketches
                    .first()
                    .and_then(|s| s.bounding_box_2d())
                    .is_some_and(|bb| {
                        (bb.min.x - post_bb.min.x).abs() < 0.05
                            && (bb.min.y - post_bb.min.y).abs() < 0.05
                            && (bb.max.x - post_bb.max.x).abs() < 0.05
                            && (bb.max.y - post_bb.max.y).abs() < 0.05
                    });

                Ok(P46GuiOutcome::SketchInspectorGroupTransform {
                    pre_bbox_min: [pre_bb.min.x, pre_bb.min.y],
                    pre_bbox_max: [pre_bb.max.x, pre_bb.max.y],
                    post_bbox_min: [post_bb.min.x, post_bb.min.y],
                    post_bbox_max: [post_bb.max.x, post_bb.max.y],
                    dependent_op_dirty,
                    layer_bounds_rendered,
                    center_origin_verified,
                    redo_restored_post_bbox,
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

                // C1: Expand "Layer / Group Transform" BEFORE running the 10-frame Sketch
                // Inspector layout-stability & zero-exotic-glyph check so all card widgets are
                // genuinely rendered and audited.
                let _ = expand_sketch_group_transform_card(app, ctx, &mut ft)?;
                let sketch_inspector_texts = pump_panel_and_assert_ascii_glyphs(
                    ctx,
                    "sketch_inspector_group_transform_p46",
                    INSPECTOR_SCREEN,
                    &mut ft,
                    10,
                    |ui| app.render_headless_inspector_pane(ui),
                )?;
                if !sketch_inspector_texts
                    .iter()
                    .any(|t| t.contains("Layer Bounds:"))
                {
                    return Err(StepError::Assertion(
                        "expanded Sketch Inspector stability run missing 'Layer Bounds:' text"
                            .into(),
                    ));
                }
                exotic_glyph_violations
                    .extend(find_exotic_glyph_violations(&sketch_inspector_texts));
                Ok(P46GuiOutcome::UiStability {
                    import_modal_stability,
                    sketch_inspector_texts,
                    exotic_glyph_violations,
                })
            }
            P46GuiRequest::Undo => {
                let _ = app.undo_headless();
                ft += 0.016;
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

    fn seed_gui_workspace(
        &mut self,
        app: &mut ChipCutterApp,
        ctx: &egui::Context,
        kind: P46GuiSeedKind,
        ft: &mut f64,
    ) -> Result<(), StepError> {
        use chip_cam::{
            Operation, OperationKind, Setup, SetupModelTransform, SetupPartPlacement,
            WorkOffsetSlot,
        };
        use chip_math::{DisplayUnit, ParamLength};
        use chip_project::{ModelEntry, compute_sha256_hex};
        use chip_sketch::{SketchEntity, SketchEntityEntry, SketchLayer};

        use crate::builders::{geometry::build_parametric_plate_step, tools::flat_endmill};

        let dir = self.workspaces.alloc_dir("bdd_gui_p46_seed")?;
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
                    ..SetupPartPlacement::default()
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
                        ..SetupPartPlacement::default()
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
                        ..SetupPartPlacement::default()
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
                        ..SetupPartPlacement::default()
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
}
