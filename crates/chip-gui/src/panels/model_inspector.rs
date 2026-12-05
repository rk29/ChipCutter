use std::path::Path;

use chip_cad::{
    CadDocument, MAX_MODEL_SCALE, MIN_MODEL_SCALE, MeshUnitKind, euler_xyz_deg_to_rotation_matrix,
    is_mesh_extension, rotation_matrix_to_xyz_euler_deg,
};
use chip_cam::SetupModelTransform;
use chip_math::{DVec3, DisplayUnit, EvalContext};
use chip_project::{ModelRole, ProjectDocument, UndoHistory};

use crate::{
    panels::{AlignEdgeTarget, InspectorFocus, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, InspectorForm, OrientationPanelEdit,
        OrientationPanelParams, OrientationPickButtons, active_pick_banner, drag_length_mm,
        empty_inspector_notice, grid_row, inline_banner, inspector_grid, inspector_scroll_area,
        render_orientation_panel, section_card, static_card,
    },
};

/// Context passed to [`show_model_inspector`].
pub struct ModelInspectorCtx<'a> {
    pub project: &'a mut ProjectDocument,
    pub model_idx: usize,
    pub active_setup_idx: usize,
    pub history: &'a mut UndoHistory,
    pub cad_doc: Option<&'a CadDocument>,
    pub lock_uniform_scale: &'a mut bool,
    pub pick_mode: &'a mut ViewportPickMode,
    pub focus: &'a mut InspectorFocus,
}

/// Actions emitted by [`show_model_inspector`] for the parent `ChipCutterApp`.
#[derive(Debug, Default, Clone, Copy)]
pub struct ModelInspectorResult {
    pub transform_changed: bool,
    pub setup_pose_changed: bool,
    pub role_changed: bool,
    pub mesh_reload_requested: bool,
    pub fit_camera_requested: bool,
}

/// Renders the **Model Transform, Orientation, & Scaling** Inspector panel for both STEP solids
/// and STL/OBJ/3MF triangle meshes.
pub fn show_model_inspector(ui: &mut egui::Ui, ctx: ModelInspectorCtx<'_>) -> ModelInspectorResult {
    let ModelInspectorCtx {
        project,
        model_idx,
        active_setup_idx,
        history,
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

    let valid_setup_idx = (!project.setups.is_empty())
        .then(|| active_setup_idx.min(project.setups.len().saturating_sub(1)));
    let pre_setup_pose = valid_setup_idx
        .map(|si| project.setups[si].model_transform)
        .unwrap_or(SetupModelTransform::IDENTITY);
    let mut new_setup_pose = pre_setup_pose;
    let mut setup_pose_undo_label: Option<&'static str> = None;
    let mut migrate_legacy_pose_clicked = false;
    let has_legacy_rigid_pose = pre_transform.rotate_deg.iter().any(|v| v.abs() > 1e-9)
        || pre_transform.translate_mm.iter().any(|v| v.abs() > 1e-9);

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
        });
    });

    ui.add_space(5.0);

    inspector_scroll_area(ui, ("model_inspector_scroll", model_idx), |ui| {
        active_pick_banner(ui, pick_mode, |m| {
            *m == ViewportPickMode::PickModelLayFlatFace { model_idx }
                || valid_setup_idx.is_some_and(|si| {
                    matches!(
                        *m,
                        ViewportPickMode::PickSetupLayFlatFace { setup_idx }
                            | ViewportPickMode::PickSetupAlignEdge { setup_idx, .. }
                            if setup_idx == si
                    )
                })
        });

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

        // 2. Per-Setup Orientation & Placement card (edits active Setup.model_transform)
        if let Some(si) = valid_setup_idx {
            let setup_name = project.setups[si].name.clone();
            let setup_slot = project.setups[si].wcs_slot.label();
            let target_bodies = project.setups[si].target_bodies.clone();
            let posed_aabb = pre_setup_pose.posed_aabb_for_doc(doc, &target_bodies);
            let pivot = if posed_aabb.is_valid() {
                posed_aabb.center()
            } else {
                DVec3::ZERO
            };

            section_card(
                ui,
                ("model_orient_card", model_idx, si),
                "Quick Orientation & Placement (Active Setup)",
                true,
                |ui| {
                    inline_banner(
                        ui,
                        BannerKind::Info,
                        format!(
                            "Editing pose for active Setup: {setup_name} ({setup_slot}). Other Setups keep their own orientation."
                        ),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui
                            .small_button("Jump to Setup Inspector")
                            .on_hover_text("Open the active Setup Inspector WCS & Model Orientation tab")
                            .clicked()
                        {
                            *focus = InspectorFocus::Setup { setup_idx: si };
                        }
                        if ui
                            .small_button("Y-Up -> Z-Up (+90 X)")
                            .on_hover_text(
                                "Convert Y-up exports to CNC Z-up (+90 deg around X) for the active Setup",
                            )
                            .clicked()
                        {
                            if pre_setup_pose.is_identity() {
                                new_setup_pose = SetupModelTransform::y_up_to_z_up();
                                setup_pose_undo_label = Some("Convert Setup Model Y-Up to Z-Up");
                                result.fit_camera_requested = true;
                            } else if let Ok(next) =
                                pre_setup_pose.rotated_axis_angle_deg(DVec3::X, 90.0, pivot)
                            {
                                new_setup_pose = next;
                                setup_pose_undo_label = Some("Convert Setup Model Y-Up to Z-Up");
                                result.fit_camera_requested = true;
                            }
                        }
                        if ui
                            .small_button("Center XY")
                            .on_hover_text("Center posed model XY at (0, 0) for the active Setup")
                            .clicked()
                        {
                            new_setup_pose = pre_setup_pose.centered_xy_for_aabb(posed_aabb);
                            setup_pose_undo_label = Some("Center Setup Model XY");
                            result.fit_camera_requested = true;
                        }
                        if ui
                            .small_button("Drop Bottom to Z=0")
                            .on_hover_text("Shift posed model bottom to Z = 0 for the active Setup")
                            .clicked()
                        {
                            new_setup_pose = pre_setup_pose.dropped_bottom_to_z0_for_aabb(posed_aabb);
                            setup_pose_undo_label = Some("Drop Setup Model Bottom to Z=0");
                            result.fit_camera_requested = true;
                        }
                        if ui
                            .small_button("Align Top to Z=0")
                            .on_hover_text("Shift posed model top to Z = 0 for the active Setup")
                            .clicked()
                        {
                            new_setup_pose = pre_setup_pose.aligned_top_to_z0_for_aabb(posed_aabb);
                            setup_pose_undo_label = Some("Align Setup Model Top to Z=0");
                            result.fit_camera_requested = true;
                        }
                    });
                    if has_legacy_rigid_pose {
                        ui.add_space(4.0);
                        inline_banner(
                            ui,
                            BannerKind::Warn,
                            format!(
                                "Legacy project-level model pose detected (Rot [{:.1}, {:.1}, {:.1}] deg, Move [{:.2}, {:.2}, {:.2}] mm). Migrate it onto '{}' so each Setup owns an independent pose while keeping project-level Scale.",
                                pre_transform.rotate_deg[0],
                                pre_transform.rotate_deg[1],
                                pre_transform.rotate_deg[2],
                                pre_transform.translate_mm[0],
                                pre_transform.translate_mm[1],
                                pre_transform.translate_mm[2],
                                setup_name,
                            ),
                        );
                        ui.add_space(4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if ui
                                .small_button("Migrate Pose to Active Setup")
                                .on_hover_text(
                                    "Move legacy project-level rotation/translation onto the active Setup (preserving project Scale)",
                                )
                                .clicked()
                            {
                                migrate_legacy_pose_clicked = true;
                            }
                            if ui
                                .small_button("Clear Legacy Pose")
                                .on_hover_text(
                                    "Zero legacy project-level rotation/translation while preserving project Scale",
                                )
                                .clicked()
                            {
                                new_transform.rotate_deg = [0.0; 3];
                                new_transform.translate_mm = [0.0; 3];
                                undo_label = Some("Clear Legacy Model Pose");
                                result.fit_camera_requested = true;
                            }
                        });
                    }

                    ui.add_space(4.0);

                    let edit = render_orientation_panel(
                        ui,
                        ("model_insp_setup_pose", model_idx, si),
                        OrientationPanelParams {
                            rotate_deg: new_setup_pose.rotate_deg,
                            translate_mm: new_setup_pose.translate_mm,
                            display_unit: unit,
                            is_identity: new_setup_pose.is_identity(),
                            show_translation: true,
                            reset_label: "Reset Orientation & Placement",
                            reset_tooltip: "Restore active Setup model orientation and placement to identity",
                            pick_buttons: Some(OrientationPickButtons {
                                face_mode: ViewportPickMode::PickSetupLayFlatFace { setup_idx: si },
                                face_label: "Lay Flat on Face...",
                                face_active_label: "Picking Face...",
                                face_tooltip: "Click any planar STEP face or mesh triangle to orient it to -Z for the active Setup",
                                edge_x_mode: ViewportPickMode::PickSetupAlignEdge {
                                    setup_idx: si,
                                    target_axis: AlignEdgeTarget::PosX,
                                },
                                edge_x_label: "Align Edge -> +X...",
                                edge_x_active_label: "Picking +X Edge...",
                                edge_x_tooltip: "Click a straight 3D edge to clock the part along +X for the active Setup",
                                edge_y_mode: Some(ViewportPickMode::PickSetupAlignEdge {
                                    setup_idx: si,
                                    target_axis: AlignEdgeTarget::PosY,
                                }),
                                edge_y_label: "Align Edge -> +Y...",
                                edge_y_active_label: "Picking +Y Edge...",
                                edge_y_tooltip: "Click a straight 3D edge to clock the part along +Y for the active Setup",
                                enabled: doc.has_3d_geometry(),
                            }),
                        },
                        Some(pick_mode),
                    );
                    match edit {
                        OrientationPanelEdit::None => {}
                        OrientationPanelEdit::ApplyAxisAngle { axis, angle_deg } => {
                            if let Ok(next) =
                                pre_setup_pose.rotated_axis_angle_deg(axis, angle_deg, pivot)
                            {
                                new_setup_pose = next;
                                setup_pose_undo_label = Some("Rotate Setup Model");
                            }
                        }
                        OrientationPanelEdit::EulerChanged { rotate_deg } => {
                            let next = SetupModelTransform::with_euler_deg(
                                rotate_deg,
                                new_setup_pose.translate_mm,
                            );
                            if next.validate().is_ok() {
                                new_setup_pose = next;
                                setup_pose_undo_label = Some("Edit Setup Model Rotation");
                            }
                        }
                        OrientationPanelEdit::TranslateChanged { translate_mm } => {
                            let next = SetupModelTransform::with_euler_deg(
                                new_setup_pose.rotate_deg,
                                translate_mm,
                            );
                            if next.validate().is_ok() {
                                new_setup_pose = next;
                                setup_pose_undo_label = Some("Edit Setup Model Placement");
                            }
                        }
                        OrientationPanelEdit::Reset => {
                            new_setup_pose = SetupModelTransform::IDENTITY;
                            setup_pose_undo_label = Some("Reset Setup Model Pose");
                            result.fit_camera_requested = true;
                        }
                    }
                },
            );
        }

        // 3. Scale & Target Dimensions card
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
    });

    if new_role != pre_role {
        history.record_before_edit("Change Model Role", None, project);
        project.models[model_idx].role = new_role;
        for setup in &mut project.setups {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        result.role_changed = true;
    }

    if new_unit_override != pre_unit_override {
        history.record_before_edit("Change Mesh Import Units", None, project);
        project.models[model_idx].unit_override = new_unit_override;
        for setup in &mut project.setups {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
        result.mesh_reload_requested = true;
    }

    if migrate_legacy_pose_clicked && let Some(si) = valid_setup_idx {
        let legacy_r = euler_xyz_deg_to_rotation_matrix(pre_transform.rotate_deg);
        let legacy_t = DVec3::from_array(pre_transform.translate_mm);
        let cur_r = pre_setup_pose.rotation_matrix();
        let cur_t = DVec3::from_array(pre_setup_pose.translate_mm);
        let composed_r = cur_r * legacy_r;
        let composed_t = cur_r * legacy_t + cur_t;
        let migrated_pose = SetupModelTransform::with_euler_deg(
            rotation_matrix_to_xyz_euler_deg(composed_r),
            [composed_t.x, composed_t.y, composed_t.z],
        );
        if migrated_pose.validate().is_ok() {
            history.record_before_edit("Migrate Legacy Model Pose to Active Setup", None, project);
            project.models[model_idx].transform.rotate_deg = [0.0; 3];
            project.models[model_idx].transform.translate_mm = [0.0; 3];
            project.apply_setup_model_transform(si, migrated_pose);
            for setup in &mut project.setups {
                for op in &mut setup.operations {
                    op.mark_dirty();
                }
            }
            result.transform_changed = true;
            result.setup_pose_changed = true;
            result.fit_camera_requested = true;
        }
    } else if let Some(action_lbl) = setup_pose_undo_label
        && let Some(si) = valid_setup_idx
        && new_setup_pose != pre_setup_pose
        && new_setup_pose.validate().is_ok()
    {
        history.record_before_edit(action_lbl, None, project);
        project.apply_setup_model_transform(si, new_setup_pose);
        result.setup_pose_changed = true;
    }

    if let Some(action_lbl) = undo_label
        && new_transform != pre_transform
        && new_transform.validate().is_ok()
    {
        history.record_before_edit(action_lbl, None, project);
        project.models[model_idx].transform = new_transform;
        for setup in &mut project.setups {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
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
    use chip_project::{ModelEntry, ModelRole, ProjectDocument, UndoHistory};

    use crate::panels::{
        InspectorFocus, ViewportPickMode,
        model_inspector::{ModelInspectorCtx, show_model_inspector},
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

        let mut history = UndoHistory::default();
        let mut lock_uniform = true;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut focus = InspectorFocus::Model { model_idx: 0 };
        let ctx = egui::Context::default();

        let run_frame = |events: Vec<egui::Event>,
                         project: &mut ProjectDocument,
                         history: &mut UndoHistory,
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
                                project,
                                model_idx: 0,
                                active_setup_idx: 0,
                                history,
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
            (out, res)
        };

        // 1. Open Model Role combo ("Target Part") and select "Fixture / Workholding"
        let (out1, _) = run_frame(
            vec![],
            &mut project,
            &mut history,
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
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let (out2, _) = run_frame(
            vec![],
            &mut project,
            &mut history,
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
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        assert!(res_role.role_changed);
        assert_eq!(project.models[0].role, ModelRole::Fixture);
        assert_eq!(
            project.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            history.undo(&mut project).as_deref(),
            Some("Change Model Role")
        );
        assert_eq!(project.models[0].role, ModelRole::Part);

        // 2. Open Import Units combo ("Auto-Detect") and select "Inches (in)"
        project.setups[0].operations[0].runtime_status = OperationStatus::Clean;
        let (out3, _) = run_frame(
            vec![],
            &mut project,
            &mut history,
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
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        let (out4, _) = run_frame(
            vec![],
            &mut project,
            &mut history,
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
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
        );
        assert!(res_unit.mesh_reload_requested);
        assert_eq!(project.models[0].unit_override, Some(MeshUnitKind::Inch));
        assert_eq!(
            project.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
        assert_eq!(
            history.undo(&mut project).as_deref(),
            Some("Change Mesh Import Units")
        );
        assert_eq!(project.models[0].unit_override, None);
    }

    #[test]
    fn m131_model_inspector_edits_active_setup_pose_migrates_legacy_pose_and_10_frame_stability() {
        use chip_cad::ModelTransform;
        use chip_cam::{Setup, SetupModelTransform, WorkOffsetSlot};

        const BANNED: [char; 6] = ['✓', '☑', '☐', '▾', '▸', '↳'];
        let stl = sample_sculpted_dome_stl_bytes();
        let doc = load_mesh_cad_document("dome.stl", &stl, &MeshImportOptions::default()).unwrap();

        let mut project = ProjectDocument::new("M131 Model Inspector");
        let mut entry = ModelEntry::new("model_1", "dome.stl", "0".repeat(64));
        entry.transform = ModelTransform {
            rotate_deg: [90.0, 0.0, 0.0],
            translate_mm: [5.0, -3.0, 2.0],
            scale: [2.0, 2.0, 2.0],
        };
        project.models.push(entry);
        project
            .setups
            .push(Setup::new("setup_2", "Setup 2", WorkOffsetSlot::G55));

        let mut history = UndoHistory::default();
        let mut lock_uniform = true;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut focus = InspectorFocus::Model { model_idx: 0 };
        let ctx = egui::Context::default();

        // 1. Prime and click "Migrate Pose to Active Setup" (active_setup_idx = 0)
        let run = |events: Vec<egui::Event>,
                   project: &mut ProjectDocument,
                   history: &mut UndoHistory,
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
                                    project,
                                    model_idx: 0,
                                    active_setup_idx: 0,
                                    history,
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
            out.textures_delta.clear();
            (out.shapes, res, win_rect)
        };

        let _ = run(
            vec![],
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.0,
        );
        let (shapes, _, _) = run(
            vec![],
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.016,
        );
        let migrate_pt = shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Migrate Pose to Active Setup"))
            .expect("Migrate Pose to Active Setup button must render for legacy pose");
        let (_, res_mig, _) = run(
            click(migrate_pt),
            &mut project,
            &mut history,
            &mut lock_uniform,
            &mut pick_mode,
            &mut focus,
            0.032,
        );
        assert!(res_mig.transform_changed && res_mig.setup_pose_changed);
        assert_eq!(project.models[0].transform.rotate_deg, [0.0; 3]);
        assert_eq!(project.models[0].transform.translate_mm, [0.0; 3]);
        assert_eq!(project.models[0].transform.scale, [2.0, 2.0, 2.0]);
        assert!((project.setups[0].model_transform.rotate_deg[0] - 90.0).abs() < 1e-6);
        assert!((project.setups[0].model_transform.translate_mm[0] - 5.0).abs() < 1e-6);
        assert_eq!(
            project.setups[1].model_transform,
            SetupModelTransform::IDENTITY
        );

        // Undo restores legacy ModelEntry pose & identity Setup pose atomically
        assert_eq!(
            history.undo(&mut project).as_deref(),
            Some("Migrate Legacy Model Pose to Active Setup")
        );
        assert_eq!(project.models[0].transform.rotate_deg, [90.0, 0.0, 0.0]);
        assert_eq!(
            project.setups[0].model_transform,
            SetupModelTransform::IDENTITY
        );

        // 2. 10-frame layout stability check (<= 1.0 px drift across frames 2..10) + zero banned glyphs
        let mut settled: Option<egui::Vec2> = None;
        for frame in 0..10 {
            let (fr_shapes, _, rect) = run(
                vec![],
                &mut project,
                &mut history,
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
}
