use std::path::Path;

use chip_cad::{CadDocument, ModelTransform};
use chip_cam::{
    AxisAnchor, BoxAnchor27, FixtureKind, PinWcsZDatum, ProbedPinDatumSummary, ResolvedSetup,
    Setup, SetupModelTransform, WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode, WcsOriginMode,
};
use chip_math::{DVec3, DisplayUnit, EvalContext};

use crate::{
    panels::{AlignEdgeTarget, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, InspectorForm,
        OrientationPanelEdit, OrientationPanelParams, OrientationPickButtons, badge_pill,
        drag_angle_deg, grid_row, inline_banner, inspector_grid, render_orientation_panel,
        section_card, static_card, viewport_pick_toggle,
    },
};

use super::{
    SetupMultiPartCtx,
    nesting_patterns_card::{NestingPatternsCardCtx, render_nesting_patterns_card},
    part_placements_card::{
        PartPlacementBatchAction, PartPlacementsCardCtx, render_part_gizmo_toolbar,
        render_part_placements_card, should_show_part_placements_card,
    },
    render_post_body, render_work_offset_row, show_27pt_xy_matrix,
};

/// Deferred legacy project-level rigid pose migration action triggered inside `[WCS & Post]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LegacyPoseAction {
    MigrateToSetup,
    ClearLegacy,
}

pub(super) struct WcsTabCtx<'a, 'b> {
    pub(super) setup: &'a mut Setup,
    pub(super) setup_idx: usize,
    pub(super) project_dir: Option<&'a Path>,
    pub(super) cad_doc: Option<&'a CadDocument>,
    pub(super) part_models: &'a [chip_project::ModelEntry],
    pub(super) multi_part: Option<&'a mut SetupMultiPartCtx<'b>>,
    pub(super) eval_ctx: &'a EvalContext,
    pub(super) display_unit: DisplayUnit,
    pub(super) resolved: Option<Result<&'a ResolvedSetup, &'a str>>,
    pub(super) pick_mode: &'a mut ViewportPickMode,
    pub(super) show_27pt_dots: &'a mut bool,
    pub(super) open_post_inspector: &'a mut Option<String>,
    pub(super) legacy_pose: Option<ModelTransform>,
    pub(super) legacy_pose_action: &'a mut Option<LegacyPoseAction>,
    pub(super) mutated_label: &'a mut Option<&'static str>,
    pub(super) batch_action: &'a mut Option<PartPlacementBatchAction>,
}

pub(super) fn show_wcs_tab(ui: &mut egui::Ui, mut ctx: WcsTabCtx<'_, '_>) {
    let idx = ctx.setup_idx;
    let show_multi_part = ctx.multi_part.as_ref().is_some_and(|mp| {
        should_show_part_placements_card(ctx.setup, ctx.part_models, mp.part_cads)
    });
    if show_multi_part && let Some(mp) = ctx.multi_part.as_mut() {
        section_card(
            ui,
            ("setup_part_placements_card", idx),
            "Setup Parts & Placement",
            true,
            |ui| {
                render_part_placements_card(
                    ui,
                    &mut PartPlacementsCardCtx {
                        setup: ctx.setup,
                        setup_idx: idx,
                        part_models: ctx.part_models,
                        part_cads: mp.part_cads,
                        selected_setup_part: mp.selected_setup_part,
                        part_gizmo: mp.part_gizmo,
                        display_unit: ctx.display_unit,
                        pick_mode: ctx.pick_mode,
                        mutated_label: ctx.mutated_label,
                        batch_action: ctx.batch_action,
                    },
                );
            },
        );
    }

    let body_count = ctx.cad_doc.map_or(0, |d| d.bodies.len());
    if !show_multi_part && (body_count > 1 || !ctx.setup.target_bodies.is_empty()) {
        section_card(
            ui,
            ("setup_target_bodies_card", idx),
            "Target Bodies",
            true,
            |ui| {
                render_target_bodies_body(ui, &mut ctx);
            },
        );
    }
    let has_specific_part_selected = show_multi_part
        && ctx
            .multi_part
            .as_ref()
            .is_some_and(|mp| mp.selected_setup_part.is_some());
    if ctx.cad_doc.is_some() && !has_specific_part_selected && ctx.setup.part_placements.is_empty()
    {
        section_card(
            ui,
            ("setup_model_pose_card", idx),
            "Model Orientation & Placement (This Setup)",
            true,
            |ui| {
                render_setup_model_pose_body(ui, &mut ctx);
            },
        );
    }
    if !ctx.part_models.is_empty()
        && let Some(mp) = ctx.multi_part.as_mut()
        && let Some(nesting_ui) = mp.nesting_ui.as_deref_mut()
    {
        section_card(
            ui,
            ("setup_nesting_patterns_card", idx),
            "Patterns & 2D Sheet Nesting",
            true,
            |ui| {
                render_nesting_patterns_card(
                    ui,
                    &mut NestingPatternsCardCtx {
                        setup: ctx.setup,
                        setup_idx: idx,
                        part_models: ctx.part_models,
                        part_cads: mp.part_cads,
                        display_unit: ctx.display_unit,
                        nesting_ui,
                        batch_action: ctx.batch_action,
                    },
                );
            },
        );
    }
    section_card(
        ui,
        ("wcs_orient_card", idx),
        "Work Offset & Orientation",
        true,
        |ui| {
            render_wcs_orient_body(ui, &mut ctx);
        },
    );
    section_card(
        ui,
        ("wcs_origin_card", idx),
        "WCS Origin (X0 Y0 Z0)",
        true,
        |ui| {
            render_wcs_origin_body(ui, &mut ctx);
        },
    );
    section_card(
        ui,
        ("setup_post_card", idx),
        "Post-Processor & Output",
        true,
        |ui| {
            render_post_body(
                ui,
                ctx.setup,
                idx,
                ctx.project_dir,
                ctx.open_post_inspector,
                ctx.mutated_label,
            );
        },
    );
}

fn render_target_bodies_body(ui: &mut egui::Ui, ctx: &mut WcsTabCtx<'_, '_>) {
    let bodies = ctx.cad_doc.map_or(&[][..], |d| d.bodies.as_slice());
    let mut all_bodies = ctx.setup.target_bodies.is_empty();
    let can_select_explicit = !bodies.is_empty();

    ui.horizontal_wrapped(|ui| {
        let resp = ui
            .add_enabled(
                !all_bodies || can_select_explicit,
                egui::Checkbox::new(&mut all_bodies, "All Part Bodies"),
            )
            .on_hover_text(
                "Machine all solid part bodies in this Setup (uncheck to select specific bodies for stock bounds, 3D surfacing, and simulation)",
            );
        if resp.changed() {
            if all_bodies {
                ctx.setup.target_bodies.clear();
                *ctx.mutated_label = Some("Target All Part Bodies");
            } else if !bodies.is_empty() {
                ctx.setup.target_bodies = bodies.iter().map(|b| b.id).collect();
                ctx.setup.target_bodies.sort_by_key(|b| b.0);
                ctx.setup.target_bodies.dedup();
                *ctx.mutated_label = Some("Select Target Part Bodies");
            }
        }
        if !ctx.setup.target_bodies.is_empty() {
            ui.weak(format!(
                "({} of {} selected)",
                ctx.setup.target_bodies.len(),
                bodies.len()
            ));
        }
    });

    if !ctx.setup.target_bodies.is_empty() {
        ui.add_space(3.0);
        for body in bodies {
            let mut included = ctx.setup.target_bodies.contains(&body.id);
            let is_last_checked = included && ctx.setup.target_bodies.len() <= 1;
            let body_lbl = if body.name.trim().is_empty() {
                format!("Body #{}", body.id.0)
            } else {
                format!("{} (#{})", body.name.trim(), body.id.0)
            };
            let tip = if is_last_checked {
                "At least one body must remain checked; enable 'All Part Bodies' above to include all"
            } else {
                "Include or exclude this solid body from Setup stock bounds, 3D surfacing, and simulation"
            };
            if ui
                .add_enabled(
                    !is_last_checked,
                    egui::Checkbox::new(&mut included, body_lbl),
                )
                .on_hover_text(tip)
                .changed()
            {
                if included {
                    if !ctx.setup.target_bodies.contains(&body.id) {
                        ctx.setup.target_bodies.push(body.id);
                        ctx.setup.target_bodies.sort_by_key(|b| b.0);
                    }
                } else {
                    ctx.setup.target_bodies.retain(|id| *id != body.id);
                }
                *ctx.mutated_label = Some("Change Setup Target Bodies");
            }
        }

        let stale_count = ctx
            .setup
            .target_bodies
            .iter()
            .filter(|bid| !bodies.iter().any(|b| b.id == **bid))
            .count();
        if stale_count > 0 {
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                ui.weak(format!(
                    "{stale_count} target body ID(s) not found in loaded CAD model."
                ));
                if ui
                    .small_button("Reset to All")
                    .on_hover_text("Clear explicit body filter and target all part bodies")
                    .clicked()
                {
                    ctx.setup.target_bodies.clear();
                    *ctx.mutated_label = Some("Target All Part Bodies");
                }
            });
        }
    }
}

fn render_setup_model_pose_body(ui: &mut egui::Ui, ctx: &mut WcsTabCtx<'_, '_>) {
    let Some(doc) = ctx.cad_doc else {
        return;
    };
    let setup_idx = ctx.setup_idx;
    let tok = ThemeTokens::from_ui(ui);
    ui.colored_label(
        tok.text_muted,
        format!(
            "Applies only to {} ({}) - other Setups keep their own orientation.",
            ctx.setup.name,
            ctx.setup.wcs_slot.label()
        ),
    );
    ui.add_space(4.0);

    let posed_aabb = ctx
        .setup
        .model_transform
        .posed_aabb_for_doc(doc, &ctx.setup.target_bodies);
    let pivot = if posed_aabb.is_valid() {
        posed_aabb.center()
    } else {
        DVec3::ZERO
    };

    // Quick preset + placement row
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .small_button("Y-Up -> Z-Up (+90 X)")
            .on_hover_text("Rotate model +90 deg around X for this Setup only")
            .clicked()
        {
            if ctx.setup.model_transform.is_identity() {
                ctx.setup.model_transform = SetupModelTransform::y_up_to_z_up();
                *ctx.mutated_label = Some("Convert Setup Model Y-Up to Z-Up");
            } else if let Ok(next) =
                ctx.setup
                    .model_transform
                    .rotated_axis_angle_deg(DVec3::X, 90.0, pivot)
            {
                ctx.setup.model_transform = next;
                *ctx.mutated_label = Some("Convert Setup Model Y-Up to Z-Up");
            }
        }
        if ui
            .small_button("Center XY")
            .on_hover_text("Center posed model XY bounding box at X=0, Y=0 for this Setup")
            .clicked()
        {
            ctx.setup.model_transform = ctx.setup.model_transform.centered_xy_for_aabb(posed_aabb);
            *ctx.mutated_label = Some("Center Setup Model XY");
        }
        if ui
            .small_button("Drop Bottom to Z=0")
            .on_hover_text("Shift posed model vertically so its bottom rests at Z=0 for this Setup")
            .clicked()
        {
            ctx.setup.model_transform = ctx
                .setup
                .model_transform
                .dropped_bottom_to_z0_for_aabb(posed_aabb);
            *ctx.mutated_label = Some("Drop Setup Model Bottom to Z=0");
        }
        if ui
            .small_button("Align Top to Z=0")
            .on_hover_text(
                "Shift posed model vertically so its top face sits at Z=0 for this Setup",
            )
            .clicked()
        {
            ctx.setup.model_transform = ctx
                .setup
                .model_transform
                .aligned_top_to_z0_for_aabb(posed_aabb);
            *ctx.mutated_label = Some("Align Setup Model Top to Z=0");
        }
    });

    if let Some(mp) = ctx.multi_part.as_deref_mut() {
        ui.add_space(4.0);
        let setup_ref = &*ctx.setup;
        let part_models = ctx.part_models;
        render_part_gizmo_toolbar(ui, setup_idx, mp.part_gizmo, ctx.display_unit, || {
            if mp.selected_setup_part.is_none() {
                let effective = chip_project::effective_placements_for_setup_parts(
                    setup_ref,
                    part_models,
                    mp.part_cads,
                );
                let chosen = if effective.len() == 1 {
                    effective.first()
                } else {
                    effective
                        .iter()
                        .find(|p| p.included)
                        .or_else(|| effective.first())
                };
                if let Some(pl) = chosen {
                    *mp.selected_setup_part = Some(pl.part_key());
                }
            }
        });
    }

    if let Some(pre_transform) = ctx.legacy_pose {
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
                ctx.setup.name,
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
                *ctx.legacy_pose_action = Some(LegacyPoseAction::MigrateToSetup);
            }
            if ui
                .small_button("Clear Legacy Pose")
                .on_hover_text(
                    "Zero legacy project-level rotation/translation while preserving project Scale",
                )
                .clicked()
            {
                *ctx.legacy_pose_action = Some(LegacyPoseAction::ClearLegacy);
            }
        });
    }

    ui.add_space(4.0);

    let edit = render_orientation_panel(
        ui,
        ("setup_model_pose_panel", setup_idx),
        OrientationPanelParams {
            rotate_deg: ctx.setup.model_transform.rotate_deg,
            translate_mm: ctx.setup.model_transform.translate_mm,
            display_unit: ctx.display_unit,
            is_identity: ctx.setup.model_transform.is_identity(),
            show_translation: true,
            reset_label: "Reset Orientation & Placement",
            reset_tooltip: "Restore this Setup's model orientation and placement to identity",
            pick_buttons: Some(OrientationPickButtons {
                face_mode: ViewportPickMode::PickSetupLayFlatFace { setup_idx },
                face_label: "Lay Flat on Face...",
                face_active_label: "Picking Face...",
                face_tooltip: "Click any planar STEP face or mesh triangle to orient its normal to -Z for this Setup",
                edge_x_mode: ViewportPickMode::PickSetupAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosX,
                },
                edge_x_label: "Align Edge -> +X...",
                edge_x_active_label: "Picking +X Edge...",
                edge_x_tooltip: "Click a straight 3D edge to clock the part along +X without disturbing Z",
                edge_y_mode: Some(ViewportPickMode::PickSetupAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosY,
                }),
                edge_y_label: "Align Edge -> +Y...",
                edge_y_active_label: "Picking +Y Edge...",
                edge_y_tooltip: "Click a straight 3D edge to clock the part along +Y without disturbing Z",
                enabled: doc.has_3d_geometry(),
            }),
        },
        Some(ctx.pick_mode),
    );

    match edit {
        OrientationPanelEdit::None => {}
        OrientationPanelEdit::ApplyAxisAngle { axis, angle_deg } => {
            if let Ok(next) = ctx
                .setup
                .model_transform
                .rotated_axis_angle_deg(axis, angle_deg, pivot)
            {
                ctx.setup.model_transform = next;
                *ctx.mutated_label = Some("Rotate Setup Model");
            }
        }
        OrientationPanelEdit::EulerChanged { rotate_deg } => {
            let next = SetupModelTransform::with_euler_deg(
                rotate_deg,
                ctx.setup.model_transform.translate_mm,
            );
            if next.validate().is_ok() {
                ctx.setup.model_transform = next;
                *ctx.mutated_label = Some("Edit Setup Model Rotation");
            }
        }
        OrientationPanelEdit::TranslateChanged { translate_mm } => {
            let next = SetupModelTransform::with_euler_deg(
                ctx.setup.model_transform.rotate_deg,
                translate_mm,
            );
            if next.validate().is_ok() {
                ctx.setup.model_transform = next;
                *ctx.mutated_label = Some("Edit Setup Model Placement");
            }
        }
        OrientationPanelEdit::Reset => {
            ctx.setup.model_transform = SetupModelTransform::IDENTITY;
            *ctx.mutated_label = Some("Reset Setup Model Pose");
        }
    }

    if matches!(
        ctx.setup.wcs.origin,
        WcsOriginMode::ModelBoxPoint { .. } | WcsOriginMode::StockBoxPoint { .. }
    ) {
        ui.add_space(4.0);
        ui.colored_label(
            tok.text_muted,
            "Note: Rigid model translation moves with model-anchored WCS/stock -- use Stock -> Stock Offsets to shift the part inside a fixed blank, or WCS Origin Offset to shift the datum.",
        );
    }
}

fn render_wcs_orient_body(ui: &mut egui::Ui, ctx: &mut WcsTabCtx<'_, '_>) {
    let setup_idx = ctx.setup_idx;
    let tok = ThemeTokens::from_ui(ui);
    let is_model = matches!(
        ctx.setup.wcs.orientation,
        WcsOrientationMode::ModelOrientation { .. }
    );
    let is_zx = matches!(
        ctx.setup.wcs.orientation,
        WcsOrientationMode::SelectZAndX { .. }
    );
    let is_xy = matches!(
        ctx.setup.wcs.orientation,
        WcsOrientationMode::SelectXYPlane { .. }
    );

    inspector_grid(ui, ("wcs_orient_grid", setup_idx), |ui| {
        render_work_offset_row(
            ui,
            ("wcs_slot_cb", setup_idx),
            &mut ctx.setup.wcs_slot,
            ctx.mutated_label,
        );

        grid_row(
            ui,
            "Orientation",
            Some("Align spindle +Z and table +X to CAD geometry"),
            |ui| {
                let orient_lbl = if is_model {
                    "Model XYZ"
                } else if is_zx {
                    "Select Z & X Axes"
                } else {
                    "Select XY Plane"
                };
                let has_cad = ctx.cad_doc.is_some();
                egui::ComboBox::from_id_salt(("wcs_orient_mode_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(orient_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(is_model, "Model XYZ")
                            .on_hover_text("Use the model's native X, Y, Z axes directly")
                            .clicked()
                            && !is_model
                        {
                            ctx.setup.wcs.orientation = WcsOrientationMode::default();
                            *ctx.pick_mode = ViewportPickMode::InspectEntity;
                            *ctx.mutated_label = Some("Reset WCS to Model Orientation");
                        }
                        if ui
                            .add_enabled_ui(has_cad, |ui| {
                                ui.selectable_label(is_zx, "Select Z & X Axes")
                                    .on_hover_text(
                                        "Align +Z spindle and +X table axis to picked B-Rep faces or edges",
                                    )
                            })
                            .inner
                            .clicked()
                            && !is_zx
                            && let Some(bind) = ctx
                                .cad_doc
                                .and_then(|d| d.faces.first().and_then(|f| d.bind_face(f.id)))
                        {
                            ctx.setup.wcs.orientation = WcsOrientationMode::SelectZAndX {
                                z_ref: WcsAxisRef::FaceAxis(bind),
                                flip_z: false,
                                x_ref: None,
                                flip_x: false,
                                clock_90: 0,
                                extra_z_rot_deg: 0.0,
                            };
                            *ctx.pick_mode = ViewportPickMode::SetupWcsZ { setup_idx };
                            *ctx.mutated_label = Some("Switch WCS to Select Z & X");
                        }
                        if ui
                            .add_enabled_ui(has_cad, |ui| {
                                ui.selectable_label(is_xy, "Select XY Plane")
                                    .on_hover_text(
                                        "Align Setup XY plane directly onto a picked planar B-Rep face",
                                    )
                            })
                            .inner
                            .clicked()
                            && !is_xy
                            && let Some(bind) = ctx
                                .cad_doc
                                .and_then(|d| d.faces.first().and_then(|f| d.bind_face(f.id)))
                        {
                            ctx.setup.wcs.orientation = WcsOrientationMode::SelectXYPlane {
                                face_ref: bind,
                                flip_z: false,
                                x_edge_ref: None,
                                clock_90: 0,
                                extra_z_rot_deg: 0.0,
                            };
                            *ctx.pick_mode = ViewportPickMode::SetupWcsXyPlane { setup_idx };
                            *ctx.mutated_label = Some("Switch WCS to Select XY Plane");
                        }
                    })
                    .response
                    .on_hover_text("Choose how Setup +Z spindle and +X table axes are oriented");
            },
        );

        let extra_z_rot = match &mut ctx.setup.wcs.orientation {
            WcsOrientationMode::ModelOrientation {
                flip_z,
                flip_x,
                clock_90,
                extra_z_rot_deg,
            } => {
                grid_row(
                    ui,
                    "Flip +Z",
                    Some("Invert spindle +Z 180 degrees (e.g., flip part upside down for Op 2)"),
                    |ui| {
                        if ui
                            .checkbox(flip_z, "Invert Spindle (+Z)")
                            .on_hover_text(
                                "Flip the part upside down relative to the spindle +Z axis",
                            )
                            .changed()
                        {
                            *ctx.mutated_label = Some("Flip WCS Z Axis");
                        }
                    },
                );
                grid_row(
                    ui,
                    "Flip +X",
                    Some("Invert table +X direction 180 degrees"),
                    |ui| {
                        if ui
                            .checkbox(flip_x, "Invert Table (+X)")
                            .on_hover_text("Reverse Setup +X direction by 180 degrees")
                            .changed()
                        {
                            *ctx.mutated_label = Some("Flip WCS X Axis");
                        }
                    },
                );
                grid_row(
                    ui,
                    "X Clocking",
                    Some("Rotate Setup +X/+Y around +Z in 90-degree increments"),
                    |ui| {
                        if ui
                            .small_button("Clock +90°")
                            .on_hover_text("Rotate Setup +X/+Y by 90 degrees around +Z")
                            .clicked()
                        {
                            *clock_90 = (*clock_90 + 1) % 4;
                            *ctx.mutated_label = Some("Clock WCS X Axis 90°");
                        }
                        ui.colored_label(tok.text_muted, format!("{}°", u16::from(*clock_90) * 90));
                    },
                );
                extra_z_rot_deg
            }
            WcsOrientationMode::SelectZAndX {
                z_ref,
                flip_z,
                x_ref,
                flip_x,
                clock_90,
                extra_z_rot_deg,
            } => {
                let z_desc = describe_axis_ref(Some(z_ref));
                let mut unused_clear = false;
                render_axis_pick_spec_row(
                    ui,
                    AxisPickSpec {
                        label: "+Z Axis",
                        desc: &z_desc,
                        pick_btn: "Pick Z",
                        target_mode: ViewportPickMode::SetupWcsZ { setup_idx },
                        flip_lbl: "Flip Z",
                        flip_undo: "Flip WCS Z Axis",
                        show_clear: false,
                    },
                    ctx.pick_mode,
                    flip_z,
                    &mut unused_clear,
                    ctx.mutated_label,
                );
                let x_desc = describe_axis_ref(x_ref.as_ref());
                let x_is_set = x_ref.is_some();
                let mut clear_x_ref = false;
                render_axis_pick_spec_row(
                    ui,
                    AxisPickSpec {
                        label: "+X Axis",
                        desc: &x_desc,
                        pick_btn: "Pick X",
                        target_mode: ViewportPickMode::SetupWcsX { setup_idx },
                        flip_lbl: "Flip X",
                        flip_undo: "Flip WCS X Axis",
                        show_clear: x_is_set,
                    },
                    ctx.pick_mode,
                    flip_x,
                    &mut clear_x_ref,
                    ctx.mutated_label,
                );
                if clear_x_ref {
                    *x_ref = None;
                    if *ctx.pick_mode == (ViewportPickMode::SetupWcsX { setup_idx }) {
                        *ctx.pick_mode = ViewportPickMode::InspectEntity;
                    }
                    *ctx.mutated_label = Some("Clear WCS +X Axis");
                }
                grid_row(
                    ui,
                    "X Clocking",
                    Some("Rotate +X in 90° steps around +Z"),
                    |ui| {
                        if ui
                            .small_button("Clock X 90°")
                            .on_hover_text(
                                "Rotate Setup +X/+Y by 90 degrees around the +Z spindle axis",
                            )
                            .clicked()
                        {
                            *clock_90 = (*clock_90 + 1) % 4;
                            *ctx.mutated_label = Some("Clock WCS X Axis 90°");
                        }
                        ui.colored_label(tok.text_muted, format!("{}°", u16::from(*clock_90) * 90));
                    },
                );
                extra_z_rot_deg
            }
            WcsOrientationMode::SelectXYPlane {
                face_ref,
                flip_z,
                x_edge_ref,
                clock_90,
                extra_z_rot_deg,
            } => {
                let target = ViewportPickMode::SetupWcsXyPlane { setup_idx };
                grid_row(
                    ui,
                    "XY Plane Face",
                    Some("Planar B-Rep face defining Setup XY"),
                    |ui| {
                        ui.label(format!("Face #{}", face_ref.last_index));
                        viewport_pick_toggle(
                            ui,
                            ctx.pick_mode,
                            target,
                            "Pick Face",
                            "Picking Face…",
                            "Click a planar 3D CAD face in the viewport to define the Setup XY plane",
                        );
                    },
                );
                let x_edge_target = ViewportPickMode::SetupWcsXyPlaneXEdge { setup_idx };
                grid_row(
                    ui,
                    "+X Edge",
                    Some("Optional straight B-Rep edge aligning Setup +X within the XY plane"),
                    |ui| {
                        let desc = match x_edge_ref {
                            Some(eb) => format!("Edge #{}", eb.last_index),
                            None => "Auto".to_string(),
                        };
                        ui.label(desc);
                        viewport_pick_toggle(
                            ui,
                            ctx.pick_mode,
                            x_edge_target,
                            "Pick X Edge",
                            "Picking X Edge…",
                            "Click a straight 3D CAD edge in the viewport to align Setup +X",
                        );
                        if x_edge_ref.is_some()
                            && ui
                                .small_button("Clear (Auto)")
                                .on_hover_text(
                                    "Clear explicit +X edge reference and derive +X automatically from the XY plane",
                                )
                                .clicked()
                        {
                            *x_edge_ref = None;
                            if *ctx.pick_mode == x_edge_target {
                                *ctx.pick_mode = ViewportPickMode::InspectEntity;
                            }
                            *ctx.mutated_label = Some("Clear WCS XY Plane +X Edge");
                        }
                    },
                );
                grid_row(
                    ui,
                    "Flip +Z",
                    Some("Invert the picked plane's +Z spindle normal 180 degrees"),
                    |ui| {
                        if ui
                            .checkbox(flip_z, "Invert Spindle (+Z)")
                            .on_hover_text("Flip the spindle +Z normal 180 degrees")
                            .changed()
                        {
                            *ctx.mutated_label = Some("Flip WCS Z Axis");
                        }
                    },
                );
                grid_row(
                    ui,
                    "X Clocking",
                    Some("Rotate Setup +X/+Y around +Z in 90-degree increments"),
                    |ui| {
                        if ui
                            .small_button("Clock +90°")
                            .on_hover_text("Rotate Setup +X/+Y by 90 degrees around +Z")
                            .clicked()
                        {
                            *clock_90 = (*clock_90 + 1) % 4;
                            *ctx.mutated_label = Some("Clock WCS X Axis 90°");
                        }
                        ui.colored_label(tok.text_muted, format!("{}°", u16::from(*clock_90) * 90));
                    },
                );
                extra_z_rot_deg
            }
        };

        grid_row(
            ui,
            "Fine Z Rot (°)",
            Some("Additional arbitrary rotation around Setup +Z (e.g., 15° or 45° vise clocking)"),
            |ui| {
                if drag_angle_deg(
                    ui,
                    ("wcs_fine_z", setup_idx),
                    extra_z_rot,
                    -360.0,
                    360.0,
                    0.5,
                    INPUT_COL_WIDTH,
                ) {
                    *ctx.mutated_label = Some("Adjust WCS Fine Z Rotation");
                }
                if extra_z_rot.abs() > 1e-6
                    && ui
                        .small_button("0°")
                        .on_hover_text("Reset fine Z rotation back to 0 degrees")
                        .clicked()
                {
                    *extra_z_rot = 0.0;
                    *ctx.mutated_label = Some("Reset WCS Fine Z Rotation");
                }
            },
        );
    });
}

struct AxisPickSpec<'a> {
    label: &'static str,
    desc: &'a str,
    pick_btn: &'static str,
    target_mode: ViewportPickMode,
    flip_lbl: &'static str,
    flip_undo: &'static str,
    show_clear: bool,
}

fn render_axis_pick_spec_row(
    ui: &mut egui::Ui,
    spec: AxisPickSpec<'_>,
    pick_mode: &mut ViewportPickMode,
    flip: &mut bool,
    clear_clicked: &mut bool,
    mutated: &mut Option<&'static str>,
) {
    grid_row(
        ui,
        spec.label,
        Some("Reference B-Rep face normal or straight edge"),
        |ui| {
            ui.label(spec.desc);
            let active_lbl = format!("{}…", spec.pick_btn);
            viewport_pick_toggle(
                ui,
                pick_mode,
                spec.target_mode,
                spec.pick_btn,
                &active_lbl,
                "Click a 3D face or straight edge in the viewport to align this WCS axis",
            );
            if ui
                .checkbox(flip, spec.flip_lbl)
                .on_hover_text("Invert the direction of this WCS axis 180 degrees")
                .changed()
            {
                *mutated = Some(spec.flip_undo);
            }
            if spec.show_clear
                && ui
                    .small_button("Clear (Auto)")
                    .on_hover_text(
                        "Clear explicit +X reference and derive +X automatically from +Z",
                    )
                    .clicked()
            {
                *clear_clicked = true;
            }
        },
    );
}

fn describe_axis_ref(axis_ref: Option<&WcsAxisRef>) -> String {
    match axis_ref {
        Some(WcsAxisRef::FaceAxis(b)) => format!("Face #{}", b.last_index),
        Some(WcsAxisRef::EdgeDirection(b)) => format!("Edge #{}", b.last_index),
        None => "Auto".to_string(),
    }
}

fn render_wcs_origin_body(ui: &mut egui::Ui, ctx: &mut WcsTabCtx<'_, '_>) {
    let setup_idx = ctx.setup_idx;
    let is_stock_pt = matches!(ctx.setup.wcs.origin, WcsOriginMode::StockBoxPoint { .. });
    let is_model_pt = matches!(ctx.setup.wcs.origin, WcsOriginMode::ModelBoxPoint { .. });
    let is_cad_pt = matches!(
        ctx.setup.wcs.origin,
        WcsOriginMode::SelectedCadFeature { .. }
    );
    let is_fixture_pin = matches!(ctx.setup.wcs.origin, WcsOriginMode::FixtureDatumPin { .. });

    // Collect available modular fixture plates & their dowel pins so the origin selector
    // can offer Fixture Datum Pin without borrow conflicts against `ctx.setup.wcs`.
    struct PlateChoice {
        fixture_id: String,
        fixture_name: String,
        enabled: bool,
        pins: Vec<(String, String, i32, i32, bool)>,
    }
    let plate_choices: Vec<PlateChoice> = ctx
        .setup
        .fixtures
        .iter()
        .filter_map(|f| {
            let FixtureKind::FixturePlate { pins, .. } = &f.kind else {
                return None;
            };
            Some(PlateChoice {
                fixture_id: f.id.clone(),
                fixture_name: f.name.clone(),
                enabled: f.enabled,
                pins: pins
                    .iter()
                    .map(|p| {
                        (
                            p.id.clone(),
                            p.name.clone(),
                            p.grid.col,
                            p.grid.row,
                            p.is_reference_datum,
                        )
                    })
                    .collect(),
            })
        })
        .collect();
    let default_pin_target: Option<(String, String)> = plate_choices
        .iter()
        .filter(|p| p.enabled)
        .chain(plate_choices.iter().filter(|p| !p.enabled))
        .find_map(|plate| {
            plate
                .pins
                .iter()
                .find(|(_, _, _, _, is_ref)| *is_ref)
                .or_else(|| plate.pins.first())
                .map(|(pid, _, _, _, _)| (plate.fixture_id.clone(), pid.clone()))
        });
    let has_plate_pin = default_pin_target.is_some();

    inspector_grid(ui, ("wcs_origin_top_grid", setup_idx), |ui| {
        grid_row(
            ui,
            "Origin Source",
            Some("Datum probed for X0 Y0 Z0 on the machine"),
            |ui| {
                let origin_lbl = if is_stock_pt {
                    "Stock Box (27-Pt)"
                } else if is_model_pt {
                    "Model Box (27-Pt)"
                } else if is_fixture_pin {
                    "Fixture Datum Pin"
                } else {
                    "CAD Feature"
                };
                let has_cad = ctx.cad_doc.is_some();
                egui::ComboBox::from_id_salt(("wcs_origin_mode_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(origin_lbl)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(is_stock_pt, "Stock Box (27-Pt)")
                            .on_hover_text("Place X0 Y0 Z0 on any corner, edge, face center, or center of the raw stock box")
                            .clicked()
                            && !is_stock_pt
                        {
                            ctx.setup.wcs.origin = WcsOriginMode::StockBoxPoint {
                                anchor: BoxAnchor27::TOP_FRONT_LEFT,
                            };
                            *ctx.mutated_label = Some("Set WCS Origin to Stock Box");
                        }
                        if ui
                            .selectable_label(is_model_pt, "Model Box (27-Pt)")
                            .on_hover_text("Place X0 Y0 Z0 on any of the 27 bounding-box points of the target CAD model")
                            .clicked()
                            && !is_model_pt
                        {
                            ctx.setup.wcs.origin = WcsOriginMode::ModelBoxPoint {
                                anchor: BoxAnchor27::TOP_FRONT_LEFT,
                            };
                            *ctx.mutated_label = Some("Set WCS Origin to Model Box");
                        }
                        if ui
                            .add_enabled_ui(has_cad, |ui| {
                                ui.selectable_label(is_cad_pt, "CAD Feature")
                                    .on_hover_text("Anchor X0 Y0 Z0 directly to a B-Rep hole center or edge point")
                            })
                            .inner
                            .clicked()
                            && !is_cad_pt
                            && let Some(doc) = ctx.cad_doc
                        {
                            select_default_cad_origin_feature(doc, &mut ctx.setup.wcs.origin);
                            *ctx.pick_mode = ViewportPickMode::SetupWcsOriginFeature { setup_idx };
                            *ctx.mutated_label = Some("Set WCS Origin to CAD Feature");
                        }
                        if ui
                            .add_enabled_ui(has_plate_pin || is_fixture_pin, |ui| {
                                ui.selectable_label(is_fixture_pin, "Fixture Datum Pin")
                                    .on_hover_text(
                                        "Anchor X0 Y0 directly to a probed dowel pin on a modular fixture plate (with selectable Z datum)",
                                    )
                                    .on_disabled_hover_text(
                                        "Add a Fixture Plate with at least one Dowel Pin in the Fixtures tab first",
                                    )
                            })
                            .inner
                            .clicked()
                            && !is_fixture_pin
                            && let Some((fid, pid)) = default_pin_target.clone()
                        {
                            ctx.setup.wcs.origin = WcsOriginMode::FixtureDatumPin {
                                fixture_id: fid,
                                pin_id: pid,
                                z_datum: PinWcsZDatum::StockTop,
                            };
                            *ctx.pick_mode = ViewportPickMode::InspectEntity;
                            *ctx.mutated_label = Some("Set WCS Origin to Fixture Datum Pin");
                        }
                    })
                    .response
                    .on_hover_text("Choose whether WCS zero (X0 Y0 Z0) is anchored to Stock bounds, Model bounds, a CAD feature, or a Fixture Datum Pin");
            },
        );

        match &mut ctx.setup.wcs.origin {
            WcsOriginMode::StockBoxPoint { anchor } | WcsOriginMode::ModelBoxPoint { anchor } => {
                grid_row(
                    ui,
                    "Active Anchor",
                    Some("Selected 27-point bounding-box datum"),
                    |ui| {
                        ui.strong(anchor.label());
                    },
                );
                grid_row(
                    ui,
                    "Z Anchor",
                    Some("Select Top, Mid-Z, or Bottom plane of the 27-point datum box"),
                    |ui| {
                        for (lbl, z_a) in [
                            ("Top", AxisAnchor::Max),
                            ("Mid", AxisAnchor::Center),
                            ("Bot", AxisAnchor::Min),
                        ] {
                            if ui
                                .selectable_label(anchor.z == z_a, lbl)
                                .on_hover_text(format!("Set WCS Z0 plane to {lbl}"))
                                .clicked()
                                && anchor.z != z_a
                            {
                                anchor.z = z_a;
                                *ctx.mutated_label = Some("Change 27-Point WCS Origin");
                            }
                        }
                    },
                );
                grid_row(
                    ui,
                    "XY Anchor",
                    Some("Pick any of the 9 XY positions (Left/Center/Right x Back/Center/Front)"),
                    |ui| {
                        if show_27pt_xy_matrix(ui, anchor) {
                            *ctx.mutated_label = Some("Change 27-Point WCS Origin");
                        }
                    },
                );
                grid_row(
                    ui,
                    "3D Origin Dots",
                    Some("Show clickable 27-point origin dots directly in the 3D viewport"),
                    |ui| {
                        ui.checkbox(ctx.show_27pt_dots, "Show 27-pt overlay")
                            .on_hover_text(
                                "Display clickable 27-point WCS anchor spheres in the 3D viewport",
                            );
                    },
                );
            }
            WcsOriginMode::SelectedCadFeature { feature } => {
                let target = ViewportPickMode::SetupWcsOriginFeature { setup_idx };
                let desc = describe_origin_feature(feature);
                grid_row(
                    ui,
                    "CAD Anchor",
                    Some("Associative B-Rep hole or edge datum"),
                    |ui| {
                        ui.label(desc);
                    },
                );
                grid_row(
                    ui,
                    "Feature Pick",
                    Some("Click a hole wall or edge in 3D viewport"),
                    |ui| {
                        viewport_pick_toggle(
                            ui,
                            ctx.pick_mode,
                            target,
                            "Pick CAD Feature",
                            "Picking CAD Feature…",
                            "Click a cylindrical hole or edge in the 3D viewport to anchor WCS zero",
                        );
                    },
                );
                if let WcsFeaturePointRef::HoleAxisCenter { top_rim, .. } = feature {
                    grid_row(
                        ui,
                        "Bore Rim",
                        Some(
                            "Anchor WCS Z0 at the top rim or bottom floor of the cylindrical bore",
                        ),
                        |ui| {
                            if ui
                                .checkbox(top_rim, "Top Rim")
                                .on_hover_text(
                                    "Checked = top rim of bore; unchecked = bottom of bore",
                                )
                                .changed()
                            {
                                *ctx.mutated_label = Some("Toggle Bore Top/Bottom Origin");
                            }
                        },
                    );
                }
                let edge_anchor = match feature {
                    WcsFeaturePointRef::EdgeStart(b) => Some((0u8, b.clone())),
                    WcsFeaturePointRef::EdgeMidpoint(b) => Some((1u8, b.clone())),
                    WcsFeaturePointRef::EdgeEnd(b) => Some((2u8, b.clone())),
                    _ => None,
                };
                if let Some((cur_pos, binding)) = edge_anchor {
                    grid_row(
                        ui,
                        "Edge Point",
                        Some(
                            "Choose whether WCS zero sits at the start, midpoint, or end of the bound edge",
                        ),
                        |ui| {
                            for (pos_id, lbl, tip) in [
                                (
                                    0u8,
                                    "Start",
                                    "Anchor WCS origin at the start vertex of the bound edge",
                                ),
                                (
                                    1u8,
                                    "Midpoint",
                                    "Anchor WCS origin at the midpoint of the bound edge",
                                ),
                                (
                                    2u8,
                                    "End",
                                    "Anchor WCS origin at the end vertex of the bound edge",
                                ),
                            ] {
                                if ui
                                    .selectable_label(cur_pos == pos_id, lbl)
                                    .on_hover_text(tip)
                                    .clicked()
                                    && cur_pos != pos_id
                                {
                                    *feature = match pos_id {
                                        0 => WcsFeaturePointRef::EdgeStart(binding.clone()),
                                        1 => WcsFeaturePointRef::EdgeMidpoint(binding.clone()),
                                        _ => WcsFeaturePointRef::EdgeEnd(binding.clone()),
                                    };
                                    *ctx.mutated_label = Some("Change WCS Edge Origin Point");
                                }
                            }
                        },
                    );
                }
            }
            WcsOriginMode::FixtureDatumPin {
                fixture_id,
                pin_id,
                z_datum,
            } => {
                grid_row(
                    ui,
                    "Fixture Plate",
                    Some("Modular fixture plate holding the probed locating dowel pin"),
                    |ui| {
                        let sel_plate_lbl = plate_choices
                            .iter()
                            .find(|p| p.fixture_id == *fixture_id)
                            .map_or(fixture_id.as_str(), |p| p.fixture_name.as_str());
                        let prev_fid = fixture_id.clone();
                        egui::ComboBox::from_id_salt(("wcs_pin_plate_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(sel_plate_lbl)
                            .show_ui(ui, |ui| {
                                for plate in &plate_choices {
                                    let lbl = if plate.enabled {
                                        plate.fixture_name.clone()
                                    } else {
                                        format!("{} [Disabled]", plate.fixture_name)
                                    };
                                    ui.selectable_value(fixture_id, plate.fixture_id.clone(), lbl)
                                        .on_hover_text(format!(
                                            "Use dowel pins from fixture plate '{}'",
                                            plate.fixture_name
                                        ));
                                }
                            })
                            .response
                            .on_hover_text("Select modular fixture plate");
                        if *fixture_id != prev_fid {
                            if let Some(plate) =
                                plate_choices.iter().find(|p| p.fixture_id == *fixture_id)
                                && !plate.pins.iter().any(|(pid, _, _, _, _)| pid == pin_id)
                                && let Some((first_pid, _, _, _, _)) = plate
                                    .pins
                                    .iter()
                                    .find(|(_, _, _, _, is_ref)| *is_ref)
                                    .or_else(|| plate.pins.first())
                            {
                                *pin_id = first_pid.clone();
                            }
                            *ctx.mutated_label = Some("Change WCS Fixture Plate");
                        }
                    },
                );

                grid_row(
                    ui,
                    "Datum Pin",
                    Some("Probed locating dowel pin defining WCS X0 Y0"),
                    |ui| {
                        let active_pins = plate_choices
                            .iter()
                            .find(|p| p.fixture_id == *fixture_id)
                            .map_or(&[][..], |p| p.pins.as_slice());
                        let sel_pin_lbl = active_pins
                            .iter()
                            .find(|(pid, _, _, _, _)| pid == pin_id)
                            .map(|(_, pname, c, r, is_ref)| {
                                if *is_ref {
                                    format!("{pname} ({c}, {r}) [Ref]")
                                } else {
                                    format!("{pname} ({c}, {r})")
                                }
                            })
                            .unwrap_or_else(|| pin_id.clone());
                        let prev_pid = pin_id.clone();
                        egui::ComboBox::from_id_salt(("wcs_pin_id_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(sel_pin_lbl)
                            .show_ui(ui, |ui| {
                                for (pid, pname, c, r, is_ref) in active_pins {
                                    let lbl = if *is_ref {
                                        format!("{pname} ({c}, {r}) [Ref]")
                                    } else {
                                        format!("{pname} ({c}, {r})")
                                    };
                                    ui.selectable_value(pin_id, pid.clone(), lbl)
                                        .on_hover_text(format!(
                                            "Anchor WCS X0 Y0 to dowel pin '{pname}' at grid ({c}, {r})"
                                        ));
                                }
                            })
                            .response
                            .on_hover_text("Select probed dowel pin");
                        if *pin_id != prev_pid {
                            *ctx.mutated_label = Some("Change WCS Datum Pin");
                        }
                    },
                );

                grid_row(
                    ui,
                    "Z Datum",
                    Some("Z = 0 reference surface paired with the probed dowel pin XY center"),
                    |ui| {
                        let prev_z = *z_datum;
                        egui::ComboBox::from_id_salt(("wcs_pin_zdatum_cb", setup_idx))
                            .width(COMBO_COL_WIDTH)
                            .truncate()
                            .selected_text(z_datum.label())
                            .show_ui(ui, |ui| {
                                for zd in PinWcsZDatum::ALL {
                                    ui.selectable_value(z_datum, zd, zd.label()).on_hover_text(
                                        format!("Set WCS Z0 plane to {}", zd.label()),
                                    );
                                }
                            })
                            .response
                            .on_hover_text("Select Z0 touch-off surface");
                        if *z_datum != prev_z {
                            *ctx.mutated_label = Some("Change WCS Pin Z Datum");
                        }
                    },
                );

                grid_row(
                    ui,
                    "Probe Header",
                    Some(
                        "Emit opt-in controller probing macro instructions in post-processed G-code header",
                    ),
                    |ui| {
                        if ui
                            .checkbox(
                                &mut ctx.setup.emit_probe_datum_macro,
                                "Emit Probe Macro Header",
                            )
                            .on_hover_text(
                                "Emit optional probing macro comments/header for this reference datum pin in G-code output",
                            )
                            .changed()
                        {
                            *ctx.mutated_label = Some("Toggle Emit Probe Macro Header");
                        }
                    },
                );
            }
        }
    });

    ui.add_space(4.0);
    ui.separator();
    ui.add_space(3.0);

    inspector_grid(ui, ("wcs_origin_offset_grid", setup_idx), |ui| {
        let mut f = InspectorForm::new(ui, ("wcs_origin_offset_form", setup_idx), ctx.eval_ctx);
        f.set_tip("Additional WCS shift from anchor datum").len(
            "ΔX Offset",
            &mut ctx.setup.wcs.additional_offset_wcs[0],
            "Edit WCS Origin Offset",
        );
        f.set_tip("Additional WCS shift from anchor datum").len(
            "ΔY Offset",
            &mut ctx.setup.wcs.additional_offset_wcs[1],
            "Edit WCS Origin Offset",
        );
        f.set_tip("Additional WCS shift from anchor datum").len(
            "ΔZ Offset",
            &mut ctx.setup.wcs.additional_offset_wcs[2],
            "Edit WCS Origin Offset",
        );
        if let Some(lbl) = f.take_undo_label() {
            *ctx.mutated_label = Some(lbl);
        }
    });

    if let Some(datum) = ctx
        .resolved
        .and_then(Result::ok)
        .and_then(|rs| rs.probed_pin_datum.as_ref())
    {
        ui.add_space(6.0);
        render_probed_pin_datum_callout(
            ui,
            datum,
            ctx.display_unit,
            !is_fixture_pin,
            &mut ctx.setup.emit_probe_datum_macro,
            ctx.mutated_label,
        );
    }
}

fn format_signed_length(unit: DisplayUnit, val_mm: f64) -> String {
    let cleaned = if val_mm.abs() <= 1e-9 { 0.0 } else { val_mm };
    if cleaned >= 0.0 {
        format!("+{}", unit.format_length(cleaned))
    } else {
        unit.format_length(cleaned)
    }
}

fn render_probed_pin_datum_callout(
    ui: &mut egui::Ui,
    datum: &ProbedPinDatumSummary,
    unit: DisplayUnit,
    show_probe_macro_toggle: bool,
    emit_probe_datum_macro: &mut bool,
    mutated_label: &mut Option<&'static str>,
) {
    let badge = if datum.wcs_anchored_to_pin {
        "WCS Anchored to Pin"
    } else {
        "Reference Pin Callout"
    };
    static_card(ui, Some("Probed-Pin Datum Callout"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!(
                "{} · Grid ({}, {}) · Ø{}",
                datum.pin_name,
                datum.grid_coord.col,
                datum.grid_coord.row,
                unit.format_length(datum.pin_diameter_mm),
            ));
            badge_pill(ui, badge, BadgeTone::Info);
        });
        ui.small(format!(
            "Plate: {} · Pitch {} · Z Datum: {}",
            datum.fixture_name,
            unit.format_length(datum.grid_pitch_mm),
            datum.z_datum.label(),
        ));
        ui.add_space(3.0);
        ui.monospace(format!(
            "WCS Offset from Pin:  DX {},  DY {}",
            format_signed_length(unit, datum.wcs_origin_from_pin_xy_mm[0]),
            format_signed_length(unit, datum.wcs_origin_from_pin_xy_mm[1]),
        ));
        ui.monospace(format!(
            "Part Center from Pin: DX {},  DY {}",
            format_signed_length(unit, datum.part_center_from_pin_xy_mm[0]),
            format_signed_length(unit, datum.part_center_from_pin_xy_mm[1]),
        ));
        ui.monospace(format!(
            "Stock Center from Pin:DX {},  DY {}",
            format_signed_length(unit, datum.stock_center_from_pin_xy_mm[0]),
            format_signed_length(unit, datum.stock_center_from_pin_xy_mm[1]),
        ));
        if !datum.secondary_pins.is_empty() {
            ui.add_space(2.0);
            for sec in &datum.secondary_pins {
                ui.small(format!(
                    "Secondary '{}': ({}, {}) · dist {} @ {:.1}°",
                    sec.pin_name,
                    sec.grid_coord.col,
                    sec.grid_coord.row,
                    unit.format_length(sec.distance_from_primary_mm),
                    sec.angle_from_primary_deg,
                ));
            }
        }
        if show_probe_macro_toggle {
            ui.add_space(3.0);
            if ui
                .checkbox(emit_probe_datum_macro, "Emit Probe Macro Header")
                .on_hover_text(
                    "Emit optional probing macro comments/header for this reference datum pin in G-code output",
                )
                .changed()
            {
                *mutated_label = Some("Toggle Emit Probe Macro Header");
            }
        }
    });
}

fn select_default_cad_origin_feature(doc: &CadDocument, origin: &mut WcsOriginMode) {
    if let Some(hole) = doc.faces.iter().find(|f| {
        matches!(
            f.surface,
            chip_cad::SurfaceKind::Cylinder {
                is_internal: true,
                ..
            }
        )
    }) && let Some(b) = doc.bind_face(hole.id)
    {
        *origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::HoleAxisCenter {
                hole_face: b,
                top_rim: true,
            },
        };
    } else if let Some(edge) = doc.edges.first()
        && let Some(b) = doc.bind_edge(edge.id)
    {
        *origin = WcsOriginMode::SelectedCadFeature {
            feature: WcsFeaturePointRef::EdgeMidpoint(b),
        };
    }
}

fn describe_origin_feature(feature: &WcsFeaturePointRef) -> String {
    match feature {
        WcsFeaturePointRef::HoleAxisCenter { hole_face, top_rim } => format!(
            "Bore #{} ({})",
            hole_face.last_index,
            if *top_rim {
                "Top Center"
            } else {
                "Bottom Center"
            }
        ),
        WcsFeaturePointRef::CircleCenter(b) => format!("Circle Edge #{} Center", b.last_index),
        WcsFeaturePointRef::EdgeStart(b) => format!("Edge #{} Start", b.last_index),
        WcsFeaturePointRef::EdgeMidpoint(b) => format!("Edge #{} Midpoint", b.last_index),
        WcsFeaturePointRef::EdgeEnd(b) => format!("Edge #{} End", b.last_index),
    }
}
