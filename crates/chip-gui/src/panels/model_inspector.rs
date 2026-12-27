use std::path::Path;

use chip_cad::{
    CadDocument, FaceId, MAX_MODEL_SCALE, MIN_MODEL_SCALE, MeshUnitKind, ModelTransform,
    SurfaceKind, group_coaxial_holes, is_mesh_extension,
};
use chip_math::{DVec3, DisplayUnit, EvalContext};
use chip_project::{CommandOutcome, ModelRole, ProjectCommand, ProjectDocument, ProjectSession};

use crate::{
    panels::{InspectorFocus, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, InspectorForm, drag_length_mm,
        empty_inspector_notice, grid_row, inline_banner, inspector_grid, inspector_scroll_area,
        section_card, static_card,
    },
};

/// Context passed to [`show_model_inspector`].
pub struct ModelInspectorCtx<'a> {
    pub project: &'a ProjectDocument,
    pub model_idx: usize,
    pub cad_doc: Option<&'a CadDocument>,
    pub lock_uniform_scale: &'a mut bool,
    pub pick_mode: &'a mut ViewportPickMode,
    pub focus: &'a mut InspectorFocus,
}

/// Typed mutation actions emitted by [`show_model_inspector`] for the parent `ChipCutterApp` to
/// execute through [`ProjectSession`].
#[derive(Debug, Clone, PartialEq)]
pub enum ModelInspectorAction {
    UpdateMetadata {
        model_idx: usize,
        role: Option<ModelRole>,
        unit_override: Option<Option<MeshUnitKind>>,
        undo_label: &'static str,
    },
    Transform {
        model_idx: usize,
        transform: ModelTransform,
        undo_label: &'static str,
    },
}

/// Actions emitted by [`show_model_inspector`] for the parent `ChipCutterApp`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ModelInspectorResult {
    pub actions: Vec<ModelInspectorAction>,
    pub transform_changed: bool,
    pub open_active_setup_requested: bool,
    pub role_changed: bool,
    pub mesh_reload_requested: bool,
    pub fit_camera_requested: bool,
}

/// Applies typed [`ModelInspectorAction`] values emitted by [`show_model_inspector`] against
/// `session`, returning `(role_changed, mesh_reload_requested, transform_changed)`.
pub fn apply_model_inspector_actions(
    session: &mut ProjectSession,
    actions: &[ModelInspectorAction],
) -> (bool, bool, bool) {
    let mut role_changed = false;
    let mut mesh_reload_requested = false;
    let mut transform_changed = false;
    for action in actions {
        match action {
            ModelInspectorAction::UpdateMetadata {
                model_idx,
                role,
                unit_override,
                undo_label,
            } => {
                if let Ok(CommandOutcome::ModelMetadataUpdated { changed: true, .. }) = session
                    .execute(ProjectCommand::UpdateModelMetadata {
                        model_idx: *model_idx,
                        role: *role,
                        unit_override: *unit_override,
                        undo_label: Some((*undo_label).to_string()),
                    })
                {
                    if role.is_some() {
                        role_changed = true;
                    }
                    if unit_override.is_some() {
                        mesh_reload_requested = true;
                    }
                }
            }
            ModelInspectorAction::Transform {
                model_idx,
                transform,
                undo_label,
            } => {
                if let Ok(CommandOutcome::ModelTransformed { changed: true, .. }) =
                    session.execute(ProjectCommand::TransformModel {
                        model_idx: *model_idx,
                        transform: *transform,
                        undo_label: Some((*undo_label).to_string()),
                    })
                {
                    transform_changed = true;
                }
            }
        }
    }
    (role_changed, mesh_reload_requested, transform_changed)
}

/// Renders the **Model Properties (Role, Import Units, & Scale)** Inspector panel for both STEP
/// solids and STL/OBJ/3MF triangle meshes.
pub fn show_model_inspector(ui: &mut egui::Ui, ctx: ModelInspectorCtx<'_>) -> ModelInspectorResult {
    let ModelInspectorCtx {
        project,
        model_idx,
        cad_doc,
        lock_uniform_scale,
        pick_mode,
        focus,
    } = ctx;

    let mut result = ModelInspectorResult::default();
    let Some(doc) = cad_doc else {
        empty_inspector_notice(ui, "No 3D STEP or mesh model loaded.");
        return result;
    };
    if model_idx >= project.models.len() {
        empty_inspector_notice(ui, "Model entry not found in project.");
        return result;
    }

    let unit = project.display_units;
    let eval_ctx = EvalContext::new(unit);
    let tok = ThemeTokens::from_ui(ui);
    let is_mesh_only = !doc.meshes.is_empty() && doc.bodies.is_empty();
    let is_mesh_entry = Path::new(&project.models[model_idx].path)
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(is_mesh_extension)
        || !doc.meshes.is_empty();
    let cur_aabb = doc.aabb_mm;
    let cur_size = cur_aabb.size();
    let pre_role = project.models[model_idx].role;
    let pre_unit_override = project.models[model_idx].unit_override;
    let pre_transform = project.models[model_idx].transform;
    let mut new_role = pre_role;
    let mut new_unit_override = pre_unit_override;
    let mut new_transform = pre_transform;
    let mut undo_label: Option<&'static str> = None;

    // 1. Model Info & Live Bounding Box header card
    static_card(ui, None, |ui| {
        ui.strong(&doc.source_name);
        let fmt_summary = if let Some(mesh) = doc.meshes.first() {
            format!(
                "{} · {} triangles · {} vertices",
                mesh.format.label(),
                mesh.diagnostics.valid_triangle_count,
                mesh.diagnostics.welded_vertex_count
            )
        } else {
            format!(
                "STEP B-Rep Solid · {} faces · {} loops · {} edges",
                doc.faces.len(),
                doc.loops.len(),
                doc.edges.len()
            )
        };
        ui.colored_label(tok.text_muted, fmt_summary);
        ui.add_space(3.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .small_button("Fit View")
                .on_hover_text("Frame transformed model in 3D viewport (F)")
                .clicked()
            {
                result.fit_camera_requested = true;
            }
            if ui
                .small_button("Inspect Entities")
                .on_hover_text("Switch to B-Rep / Mesh Entity Inspector")
                .clicked()
            {
                *focus = InspectorFocus::CadEntity;
                *pick_mode = ViewportPickMode::InspectEntity;
            }
        });
        ui.add_space(4.0);
        let prec = match unit {
            DisplayUnit::Millimeter => 1usize,
            DisplayUnit::Inch => 3usize,
        };
        let u_sfx = unit.suffix();
        inspector_grid(ui, ("model_bbox_grid", model_idx), |ui| {
            let mut f = InspectorForm::new(ui, ("model_bbox_form", model_idx), &eval_ctx);
            f.set_tip("Live transformed bounding box in active display units")
                .mono_row(
                    "Size (X × Y × Z)",
                    format!(
                        "{:.prec$}×{:.prec$}×{:.prec$} {u_sfx}",
                        unit.from_mm(cur_size.x),
                        unit.from_mm(cur_size.y),
                        unit.from_mm(cur_size.z),
                    ),
                );
            f.set_tip("Lowest to highest Z coordinates of the transformed model")
                .mono_row(
                    "Z Range",
                    format!(
                        "[{:.prec$} .. {:.prec$}] {u_sfx}",
                        unit.from_mm(cur_aabb.min.z),
                        unit.from_mm(cur_aabb.max.z),
                    ),
                );
            if is_mesh_only && (!doc.faces.is_empty() || !doc.edges.is_empty()) {
                let planar_faces = doc
                    .faces
                    .iter()
                    .filter(|fc| matches!(fc.surface, SurfaceKind::Plane { .. }))
                    .count();
                let hole_ids: Vec<FaceId> = doc
                    .faces
                    .iter()
                    .filter(|fc| {
                        matches!(
                            fc.surface,
                            SurfaceKind::Cylinder {
                                is_internal: true,
                                ..
                            }
                        )
                    })
                    .map(|fc| fc.id)
                    .collect();
                let hole_count = group_coaxial_holes(doc, &hole_ids, DVec3::Z).len();
                let ext_cyl_count = doc
                    .faces
                    .iter()
                    .filter(|fc| {
                        matches!(
                            fc.surface,
                            SurfaceKind::Cylinder {
                                is_internal: false,
                                ..
                            }
                        )
                    })
                    .count();
                f.set_tip(
                    "Automatically segmented selectable 2.5D faces, holes, bosses, and edges",
                )
                .mono_row(
                    "2.5D Features",
                    format!(
                        "{planar_faces} planar, {hole_count} holes, {ext_cyl_count} bosses, {} edges",
                        doc.edges.len()
                    ),
                );
            }
        });
    });

    ui.add_space(5.0);

    inspector_scroll_area(ui, ("model_inspector_scroll", model_idx), |ui| {
        // 1b. Model Role & Mesh Import Units card (M89)
        section_card(
            ui,
            ("model_role_units_card", model_idx),
            "Model Role & Import Units",
            true,
            |ui| {
                inspector_grid(ui, ("model_role_units_grid", model_idx), |ui| {
                    grid_row(
                        ui,
                        "Model Role",
                        Some(
                            "Target Part drives stock bounds & gouge checks; Fixture / Workholding represents vises & clamps",
                        ),
                        |ui| {
                            egui::ComboBox::from_id_salt(("model_role_cb", model_idx))
                                .width(COMBO_COL_WIDTH)
                                .truncate()
                                .selected_text(new_role.label())
                                .show_ui(ui, |ui| {
                                    for role in [ModelRole::Part, ModelRole::Fixture] {
                                        ui.selectable_value(&mut new_role, role, role.label())
                                            .on_hover_text(match role {
                                                ModelRole::Part => "Treat this model as a machined target part solid",
                                                ModelRole::Fixture => "Treat this model as imported workholding hardware (excluded from stock bounds & target gouge checks)",
                                            });
                                    }
                                })
                                .response
                                .on_hover_text("Select whether this 3D model is a Target Part or Fixture / Workholding");
                        },
                    );

                    if is_mesh_entry {
                        grid_row(
                            ui,
                            "Import Units",
                            Some(
                                "Physical unit override applied when loading unitless triangle meshes (.stl / .obj / .3mf)",
                            ),
                            |ui| {
                                let cur_lbl = match new_unit_override {
                                    None => match doc.meshes.first() {
                                        Some(m) => {
                                            format!(
                                                "Auto-Detect ({})",
                                                m.applied_unit.short_label()
                                            )
                                        }
                                        None => "Auto-Detect".to_string(),
                                    },
                                    Some(u) => u.label().to_string(),
                                };
                                egui::ComboBox::from_id_salt(("model_unit_override_cb", model_idx))
                                    .width(COMBO_COL_WIDTH)
                                    .truncate()
                                    .selected_text(cur_lbl)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut new_unit_override,
                                            None,
                                            "Auto-Detect",
                                        )
                                        .on_hover_text("Use file header units (3MF) or heuristic mm/in detection");
                                        for u in MeshUnitKind::ALL {
                                            ui.selectable_value(
                                                &mut new_unit_override,
                                                Some(u),
                                                u.label(),
                                            )
                                            .on_hover_text(format!(
                                                "Reload triangle mesh interpreting raw coordinates in {}",
                                                u.label()
                                            ));
                                        }
                                    })
                                    .response
                                    .on_hover_text("Override physical coordinates unit and cleanly reload this triangle mesh");
                            },
                        );
                    }
                });
            },
        );

        // 2. Scale & Target Dimensions card
        section_card(
            ui,
            ("model_scale_card", model_idx),
            "Scale & Target Dimensions",
            true,
            |ui| {
                ui.horizontal(|ui| {
                        if ui
                            .checkbox(lock_uniform_scale, "Lock Uniform Scale")
                            .on_hover_text(
                                "Scale X, Y, and Z proportionally (recommended for STEP solids with cylindrical holes)",
                            )
                            .changed()
                            && *lock_uniform_scale
                            && new_transform.uniform_scale().is_none()
                        {
                            let u_scale = new_transform.scale[0];
                            new_transform = new_transform.with_uniform_scale(u_scale);
                            undo_label = Some("Lock Uniform Model Scale");
                        }
                    });

                ui.add_space(3.0);
                inspector_grid(ui, ("model_scale_grid", model_idx), |ui| {
                    if *lock_uniform_scale {
                        grid_row(
                            ui,
                            "Uniform Scale",
                            Some("Proportional scale multiplier (1.0 = 100%)"),
                            |ui| {
                                let mut s = new_transform.scale[0];
                                let resp = ui
                                        .add(
                                            egui::DragValue::new(&mut s)
                                                .speed(0.01)
                                                .range(MIN_MODEL_SCALE..=MAX_MODEL_SCALE)
                                                .suffix("×")
                                                .max_decimals(4),
                                        )
                                        .on_hover_text("Proportional scale multiplier across X, Y, and Z (1.0x = original size)");
                                if resp.changed() && s.is_finite() {
                                    new_transform = new_transform.with_uniform_scale(s);
                                    undo_label = Some("Scale Model Uniformly");
                                }
                                ui.colored_label(tok.text_muted, format!("{:.1}%", s * 100.0));
                            },
                        );
                    } else {
                        for (axis_idx, lbl) in [(0, "Scale X"), (1, "Scale Y"), (2, "Scale Z")] {
                            grid_row(
                                ui,
                                lbl,
                                Some("Independent scale factor along this local model axis"),
                                |ui| {
                                    let mut s = new_transform.scale[axis_idx];
                                    let resp = ui
                                        .add(
                                            egui::DragValue::new(&mut s)
                                                .speed(0.01)
                                                .range(MIN_MODEL_SCALE..=MAX_MODEL_SCALE)
                                                .suffix("×")
                                                .max_decimals(4),
                                        )
                                        .on_hover_text(format!(
                                            "Independent scale factor along {lbl}"
                                        ));
                                    if resp.changed() && s.is_finite() {
                                        new_transform.scale[axis_idx] =
                                            s.clamp(MIN_MODEL_SCALE, MAX_MODEL_SCALE);
                                        undo_label = Some("Scale Model Non-Uniformly");
                                    }
                                },
                            );
                        }
                    }

                    grid_row(
                        ui,
                        "Presets",
                        Some("Quick uniform scale multipliers & inch/mm unit rescue"),
                        |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                for (lbl, tip, factor, is_abs) in [
                                    ("0.5×", "Half size (×0.5)", 0.5, false),
                                    ("2×", "Double size (×2.0)", 2.0, false),
                                    (
                                        "×25.4",
                                        "Convert inches to millimeters (×25.4)",
                                        25.4,
                                        false,
                                    ),
                                    (
                                        "/25.4",
                                        "Convert millimeters to inches (÷25.4)",
                                        1.0 / 25.4,
                                        false,
                                    ),
                                    ("1×", "Reset scale to 1.0× (100%)", 1.0, true),
                                ] {
                                    if ui.small_button(lbl).on_hover_text(tip).clicked() {
                                        if is_abs {
                                            new_transform = new_transform.with_uniform_scale(1.0);
                                        } else {
                                            new_transform.scale = [
                                                (new_transform.scale[0] * factor)
                                                    .clamp(MIN_MODEL_SCALE, MAX_MODEL_SCALE),
                                                (new_transform.scale[1] * factor)
                                                    .clamp(MIN_MODEL_SCALE, MAX_MODEL_SCALE),
                                                (new_transform.scale[2] * factor)
                                                    .clamp(MIN_MODEL_SCALE, MAX_MODEL_SCALE),
                                            ];
                                        }
                                        undo_label = Some("Apply Model Scale Preset");
                                        result.fit_camera_requested = true;
                                    }
                                }
                            });
                        },
                    );

                    // Target Size X / Y / Z (auto-computes exact uniform scale to fit stock)
                    for (axis_idx, lbl, cur_mm) in [
                        (0, "Target Size X", cur_size.x),
                        (1, "Target Size Y", cur_size.y),
                        (2, "Target Size Z", cur_size.z),
                    ] {
                        grid_row(
                            ui,
                            lbl,
                            Some(
                                "Type a desired finished dimension to automatically scale the model to fit",
                            ),
                            |ui| {
                                let mut target_mm = cur_mm.max(0.01);
                                if drag_length_mm(
                                    ui,
                                    ("model_target_sz", model_idx, axis_idx),
                                    &mut target_mm,
                                    unit,
                                    0.01,
                                    100_000.0,
                                    0.5,
                                    INPUT_COL_WIDTH,
                                ) && target_mm > 1e-4
                                {
                                    let fitted = pre_transform.scaled_uniformly_to_fit_axis(
                                        cur_aabb, axis_idx, target_mm,
                                    );
                                    if fitted != pre_transform {
                                        new_transform = fitted;
                                        undo_label = Some("Scale Model to Target Size");
                                    }
                                }
                            },
                        );
                    }
                });

                if !is_mesh_only && new_transform.uniform_scale().is_none() {
                    ui.add_space(4.0);
                    inline_banner(
                        ui,
                        BannerKind::Warn,
                        "Non-uniform scaling on a STEP solid stretches circular holes & arcs into general NURBS surfaces. Keep 'Lock Uniform Scale' enabled if you plan to drill or bore circular features.",
                    );
                }
            },
        );

        ui.add_space(4.0);
        inline_banner(
            ui,
            BannerKind::Info,
            "Model Role, Import Units, and Scale apply at the project level (preserved on Ctrl+R reload). Rigid orientation and placement live per-Setup so Op 1 (G54) and Op 2 (G55) can orient the same model independently.",
        );
        ui.add_space(4.0);
        if ui
            .add_enabled_ui(!project.setups.is_empty(), |ui| {
                ui.small_button("Edit orientation & placement in Setup Inspector")
                    .on_hover_text(
                        "Open the active Setup Inspector WCS & Model Orientation tab to adjust per-Setup orientation and placement",
                    )
            })
            .inner
            .clicked()
        {
            result.open_active_setup_requested = true;
        }
    });

    if new_role != pre_role {
        result.actions.push(ModelInspectorAction::UpdateMetadata {
            model_idx,
            role: Some(new_role),
            unit_override: None,
            undo_label: "Change Model Role",
        });
        result.role_changed = true;
    }

    if new_unit_override != pre_unit_override {
        result.actions.push(ModelInspectorAction::UpdateMetadata {
            model_idx,
            role: None,
            unit_override: Some(new_unit_override),
            undo_label: "Change Mesh Import Units",
        });
        result.mesh_reload_requested = true;
    }

    if let Some(action_lbl) = undo_label
        && new_transform != pre_transform
        && new_transform.validate().is_ok()
    {
        result.actions.push(ModelInspectorAction::Transform {
            model_idx,
            transform: new_transform,
            undo_label: action_lbl,
        });
        result.transform_changed = true;
    }

    result
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{MeshImportOptions, MeshUnitKind, load_mesh_cad_document};
    use chip_cam::{Operation, OperationKind, OperationStatus};
    use chip_fixtures::sample_sculpted_dome_stl_bytes;
    use chip_project::{ModelEntry, ModelRole, ProjectDocument, ProjectSession};

    use crate::panels::{
        InspectorFocus, ViewportPickMode,
        model_inspector::{ModelInspectorCtx, apply_model_inspector_actions, show_model_inspector},
    };

    fn find_text(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(t) if t.galley.text().contains(needle) => {
                Some(t.pos + t.galley.size() * 0.5)
            }
            egui::Shape::Vec(v) => v.iter().find_map(|s| find_text(s, needle)),
            _ => None,
        }
    }

    fn click(pt: egui::Pos2) -> Vec<egui::Event> {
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
    fn model_inspector_edits_role_and_mesh_unit_override_with_undo_and_dirty_invalidation() {
        let stl = sample_sculpted_dome_stl_bytes();
        let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

        let mut project = ProjectDocument::new("Mesh Role Unit Test");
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

        let run_frame = |events: Vec<egui::Event>,
                         session: &mut ProjectSession,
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
            let _ = apply_model_inspector_actions(session, &res.actions);
            out.textures_delta.clear();
            (out, res)
        };

        // 1. Open Model Role combo ("Target Part") and select "Fixture / Workholding"
        let (out1, _) = run_frame(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let role_pt = out1
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Target Part"))
            .expect("Target Part role combo must render");
        let _ = run_frame(
            click(role_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let (out2, _) = run_frame(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let fixture_pt = out2
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Fixture / Workholding"))
            .expect("Fixture / Workholding option must appear in Model Role combo");
        let (_, res_role) = run_frame(
            click(fixture_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        assert!(res_role.role_changed);
        assert_eq!(session.doc().models[0].role, ModelRole::Fixture);
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(session.undo().as_deref(), Some("Change Model Role"));
        assert_eq!(session.doc().models[0].role, ModelRole::Part);

        // 2. Open Import Units combo ("Auto-Detect") and select "Inches (in)"
        session.set_operation_runtime_status(0, 0, OperationStatus::Clean);
        let (out3, _) = run_frame(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let unit_pt = out3
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Auto-Detect"))
            .expect("Auto-Detect import units combo must render for mesh model");
        let _ = run_frame(
            click(unit_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let (out4, _) = run_frame(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let inch_pt = out4
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Inches (in)"))
            .expect("Inches (in) option must appear in Import Units combo");
        let (_, res_unit) = run_frame(
            click(inch_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        assert!(res_unit.mesh_reload_requested);
        assert_eq!(
            session.doc().models[0].unit_override,
            Some(MeshUnitKind::Inch)
        );
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(session.undo().as_deref(), Some("Change Mesh Import Units"));
        assert_eq!(session.doc().models[0].unit_override, None);
    }

    #[test]
    fn p42_m1_model_inspector_is_strictly_global_with_10_frame_stability_and_no_banned_glyphs() {
        use chip_cad::ModelTransform;
        use chip_cam::{Setup, SetupModelTransform, WorkOffsetSlot};

        const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
        let stl = sample_sculpted_dome_stl_bytes();
        let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

        let mut project = ProjectDocument::new("P42 M1 Model Inspector");
        let mut entry = ModelEntry::new("model_1", "dome.stl", "0".repeat(64));
        // Even with a legacy project-level rigid pose, Model Properties must remain strictly global.
        entry.transform = ModelTransform {
            rotate_deg: [90.0, 0.0, 0.0],
            translate_mm: [5.0, -3.0, 2.0],
            scale: [1.0, 1.0, 1.0],
            mirror_x: false,
        };
        project.models.push(entry);
        let mut op = Operation::new("op_1", "Surface", OperationKind::Parallel3D);
        op.runtime_status = OperationStatus::Clean;
        project.setups[0].operations.push(op);
        project
            .setups
            .push(Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55));

        let mut session = ProjectSession::new(project);
        let mut lock_uniform = true;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut focus = InspectorFocus::Model { model_idx: 0 };
        let ctx = egui::Context::default();

        let run = |events: Vec<egui::Event>,
                   session: &mut ProjectSession,
                   lock_uniform: &mut bool,
                   pick_mode: &mut ViewportPickMode,
                   focus: &mut InspectorFocus,
                   time: f64| {
            let mut res = Default::default();
            let mut win_rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 960.0),
                    )),
                    events,
                    time: Some(time),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::Window::new("model_insp_stability")
                        .default_width(420.0)
                        .default_height(860.0)
                        .max_width(440.0)
                        .max_height(880.0)
                        .show(ui.ctx(), |ui| {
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
                    if let Some(ir) = resp {
                        win_rect = ir.response.rect;
                    }
                },
            );
            let _ = apply_model_inspector_actions(session, &res.actions);
            out.textures_delta.clear();
            (out.shapes, res, win_rect)
        };

        let _ = run(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.0,
        );
        let (shapes, _, _) = run(
            vec![],
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.016,
        );

        fn collect_all_texts(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        collect_all_texts(s, out);
                    }
                }
                _ => {}
            }
        }
        let mut texts = Vec::new();
        for cs in &shapes {
            collect_all_texts(&cs.shape, &mut texts);
        }
        let joined = texts.join("\n");

        for required in [
            "Model Role & Import Units",
            "Scale & Target Dimensions",
            "Fit View",
            "Inspect Entities",
            "Edit orientation & placement in Setup Inspector",
        ] {
            assert!(
                joined.contains(required),
                "Model Properties inspector missing expected text '{required}'"
            );
        }
        for forbidden in [
            "Quick Orientation & Placement",
            "Lay Flat on Face",
            "Align Edge",
            "Center XY",
            "Drop Bottom to Z=0",
            "Align Top to Z=0",
            "Y-Up -> Z-Up",
            "Reset Orientation & Placement",
            "Migrate Pose to Active Setup",
        ] {
            assert!(
                !joined.contains(forbidden),
                "Model Properties inspector unexpectedly rendered setup-scoped text '{forbidden}'"
            );
        }

        // 1. Clicking footer Setup Inspector pointer sets open_active_setup_requested without mutating any Setup
        let open_setup_pt = shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Edit orientation & placement in Setup Inspector"))
            .expect("Footer Setup Inspector button must render");
        let (_, res_open, _) = run(
            click(open_setup_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.032,
        );
        assert!(res_open.open_active_setup_requested);
        assert!(!res_open.transform_changed);
        assert_eq!(
            session.doc().setups[0].model_transform,
            SetupModelTransform::IDENTITY
        );
        assert_eq!(
            session.doc().setups[1].model_transform,
            SetupModelTransform::IDENTITY
        );
        assert!(!session.can_undo());

        // 2. Clicking Scale preset "2×" updates project.models[0].transform.scale with atomic Undo and dirty invalidation
        let scale_2x_pt = shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "2×"))
            .expect("2× scale preset button must render");
        let (_, res_scale, _) = run(
            click(scale_2x_pt),
            &mut session,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.048,
        );
        assert!(res_scale.transform_changed);
        assert_eq!(session.doc().models[0].transform.scale, [2.0, 2.0, 2.0]);
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(session.undo().as_deref(), Some("Apply Model Scale Preset"));
        assert_eq!(session.doc().models[0].transform.scale, [1.0, 1.0, 1.0]);

        // 3. 10-frame layout stability check (<= 1.0 px drift across frames 2..10) + zero banned glyphs
        let mut settled: Option<egui::Vec2> = None;
        for frame in 0..10 {
            let (fr_shapes, _, rect) = run(
                vec![],
                &mut session,
                &mut lock_uniform,
                &mut pick_mode,
                &mut focus,
                0.1 + frame as f64 * 0.016,
            );
            if frame == 9 {
                fn check_shape(shape: &egui::Shape, banned: &[char]) {
                    match shape {
                        egui::Shape::Text(t) => {
                            let s = t.galley.text();
                            for &ch in banned {
                                assert!(
                                    !s.contains(ch),
                                    "Model Inspector rendered banned glyph '{ch}' in '{s}'"
                                );
                            }
                        }
                        egui::Shape::Vec(v) => {
                            for child in v {
                                check_shape(child, banned);
                            }
                        }
                        _ => {}
                    }
                }
                for cs in &fr_shapes {
                    check_shape(&cs.shape, &BANNED);
                }
            }
            if frame >= 2 {
                let sz = rect.size();
                if let Some(base) = settled {
                    assert!(
                        (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                        "Model Inspector drifted on frame {frame}: ({:.2}, {:.2}) vs settled ({:.2}, {:.2})",
                        sz.x,
                        sz.y,
                        base.x,
                        base.y
                    );
                } else {
                    settled = Some(sz);
                }
            }
        }
    }

    #[test]
    fn segmented_stl_model_inspector_shows_25d_features_with_10_frame_stability_and_no_banned_glyphs()
     {
        use chip_cad::encode_binary_stl;
        use chip_math::DVec3;

        const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
        // Simple watertight prismatic box [0..60] x [0..40] x [0..15]
        let v = [
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(60.0, 0.0, 0.0),
            DVec3::new(60.0, 40.0, 0.0),
            DVec3::new(0.0, 40.0, 0.0),
            DVec3::new(0.0, 0.0, 15.0),
            DVec3::new(60.0, 0.0, 15.0),
            DVec3::new(60.0, 40.0, 15.0),
            DVec3::new(0.0, 40.0, 15.0),
        ];
        let tris = vec![
            [v[0], v[2], v[1]],
            [v[0], v[3], v[2]],
            [v[4], v[5], v[6]],
            [v[4], v[6], v[7]],
            [v[0], v[1], v[5]],
            [v[0], v[5], v[4]],
            [v[2], v[3], v[7]],
            [v[2], v[7], v[6]],
            [v[0], v[4], v[7]],
            [v[0], v[7], v[3]],
            [v[1], v[2], v[6]],
            [v[1], v[6], v[5]],
        ];
        let stl = encode_binary_stl("prismatic_box", &tris);
        let doc = load_mesh_cad_document("box.stl", &stl, &MeshImportOptions::default()).unwrap();
        assert_eq!(doc.faces.len(), 6);

        let mut project = ProjectDocument::new("Segmented STL Model Inspector");
        project
            .models
            .push(ModelEntry::new("model_1", "box.stl", "0".repeat(64)));
        let mut lock_uniform = true;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut focus = InspectorFocus::Model { model_idx: 0 };
        let ctx = egui::Context::default();

        let mut settled: Option<egui::Vec2> = None;
        let mut last_joined = String::new();
        for frame in 0..10 {
            let mut win_rect = egui::Rect::NOTHING;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 960.0),
                    )),
                    time: Some(0.1 + frame as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    if let Some(ir) = egui::Window::new("seg_stl_model_insp")
                        .default_width(420.0)
                        .default_height(860.0)
                        .max_width(440.0)
                        .max_height(880.0)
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
                        win_rect = ir.response.rect;
                    }
                },
            );
            out.textures_delta.clear();
            if frame == 9 {
                fn collect(shape: &egui::Shape, out: &mut Vec<String>) {
                    match shape {
                        egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                        egui::Shape::Vec(v) => {
                            for s in v {
                                collect(s, out);
                            }
                        }
                        _ => {}
                    }
                }
                let mut texts = Vec::new();
                for cs in &out.shapes {
                    collect(&cs.shape, &mut texts);
                }
                for t in &texts {
                    for &ch in &BANNED {
                        assert!(!t.contains(ch), "banned glyph '{ch}' in '{t}'");
                    }
                }
                last_joined = texts.join("\n");
            }
            if frame >= 2 {
                let sz = win_rect.size();
                if let Some(base) = settled {
                    assert!(
                        (sz.x - base.x).abs() <= 1.0 && (sz.y - base.y).abs() <= 1.0,
                        "Segmented STL Model Inspector drifted on frame {frame}: {sz:?} vs {base:?}"
                    );
                } else {
                    settled = Some(sz);
                }
            }
        }
        assert!(
            last_joined.contains("2.5D Features") && last_joined.contains("6 planar"),
            "expected extracted 2.5D Features summary in Model Inspector, got:\n{last_joined}"
        );
    }
}
