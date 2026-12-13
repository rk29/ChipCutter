use std::collections::BTreeMap;
use std::sync::Arc;

use chip_cad::{CadDocument, PartKey};
use chip_cam::{Setup, SetupModelTransform, SetupPartPlacement};
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_project::{ModelEntry, ModelRole};

use crate::{
    panels::{AlignEdgeTarget, ViewportPickMode},
    theme::ThemeTokens,
    viewport::gizmos::{PartGizmoMode, PartTransformGizmoState},
    widgets::{
        BadgeTone, COMBO_COL_WIDTH, OrientationPanelEdit, OrientationPanelParams,
        OrientationPickButtons, badge_pill, drag_length_mm, grid_row, inspector_grid,
        render_orientation_panel,
    },
};

pub(super) struct PartPlacementsCardCtx<'a> {
    pub(super) setup: &'a mut Setup,
    pub(super) setup_idx: usize,
    pub(super) part_models: &'a [ModelEntry],
    pub(super) part_cads: &'a BTreeMap<String, Arc<CadDocument>>,
    pub(super) selected_setup_part: &'a mut Option<PartKey>,
    pub(super) part_gizmo: &'a mut PartTransformGizmoState,
    pub(super) display_unit: DisplayUnit,
    pub(super) pick_mode: &'a mut ViewportPickMode,
    pub(super) mutated_label: &'a mut Option<&'static str>,
}

/// Returns `true` when the Setup has multiple part models, a multi-body STEP part,
/// or explicit `part_placements` configured.
pub(super) fn should_show_part_placements_card(
    setup: &Setup,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) -> bool {
    if part_models.len() > 1 || !setup.part_placements.is_empty() {
        return true;
    }
    part_models
        .iter()
        .any(|m| part_cads.get(&m.id).is_some_and(|doc| doc.bodies.len() > 1))
}

/// Computes effective `SetupPartPlacement` entries for the active Setup without mutating it.
pub(crate) fn effective_placements_for_setup(
    setup: &Setup,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) -> Vec<SetupPartPlacement> {
    if !setup.part_placements.is_empty() {
        let mut out = setup.part_placements.clone();
        for entry in part_models {
            if entry.role != ModelRole::Part {
                continue;
            }
            let covered = out.iter().any(|p| p.model_id == entry.id);
            if !covered {
                let doc_opt = part_cads.get(&entry.id);
                let bodies = doc_opt.map_or(0, |d| d.bodies.len());
                if bodies > 1 {
                    for body_idx in 0..bodies {
                        let hint = doc_opt
                            .and_then(|d| d.bodies.get(body_idx))
                            .map(|b| b.name.clone())
                            .filter(|n| !n.trim().is_empty());
                        out.push(SetupPartPlacement {
                            model_id: entry.id.clone(),
                            body_index: Some(body_idx as u32),
                            body_name_hint: hint,
                            included: true,
                            transform: setup.model_transform,
                        });
                    }
                } else {
                    out.push(SetupPartPlacement {
                        model_id: entry.id.clone(),
                        body_index: None,
                        body_name_hint: None,
                        included: true,
                        transform: setup.model_transform,
                    });
                }
            }
        }
        return out;
    }

    let mut out = Vec::new();
    for entry in part_models {
        if entry.role != ModelRole::Part {
            continue;
        }
        let doc_opt = part_cads.get(&entry.id);
        let bodies = doc_opt.map_or(0, |d| d.bodies.len());
        if bodies > 1 {
            for body_idx in 0..bodies {
                let included = if setup.target_bodies.is_empty() {
                    true
                } else {
                    doc_opt
                        .and_then(|d| d.bodies.get(body_idx))
                        .is_none_or(|b| setup.target_bodies.contains(&b.id))
                };
                let hint = doc_opt
                    .and_then(|d| d.bodies.get(body_idx))
                    .map(|b| b.name.clone())
                    .filter(|n| !n.trim().is_empty());
                out.push(SetupPartPlacement {
                    model_id: entry.id.clone(),
                    body_index: Some(body_idx as u32),
                    body_name_hint: hint,
                    included,
                    transform: setup.model_transform,
                });
            }
        } else {
            out.push(SetupPartPlacement {
                model_id: entry.id.clone(),
                body_index: None,
                body_name_hint: None,
                included: true,
                transform: setup.model_transform,
            });
        }
    }
    out
}

/// Ensures `setup.part_placements` is populated for all part models/bodies before mutating a
/// single part placement, transferring any legacy `setup.model_transform` onto each placement.
fn seed_placements_in_place(
    setup: &mut Setup,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) {
    let seeded = effective_placements_for_setup(setup, part_models, part_cads);
    if setup.part_placements.is_empty() {
        setup.model_transform = SetupModelTransform::IDENTITY;
    }
    setup.part_placements = seeded;
}

/// Returns the unposed local bounding box (`mm`) of a specific `PartKey`.
pub(crate) fn part_local_aabb(
    key: &PartKey,
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) -> Aabb3 {
    let Some(doc) = part_cads.get(&key.model_id) else {
        return Aabb3::EMPTY;
    };
    if let Some(body_idx) = key.body_index
        && let Some(body) = doc.bodies.get(body_idx as usize)
        && body.aabb_mm.is_valid()
    {
        return body.aabb_mm;
    }
    doc.aabb_mm
}

/// Transforms a local `Aabb3` by a rigid `SetupModelTransform`.
pub(crate) fn transform_aabb(local: &Aabb3, xf: &SetupModelTransform) -> Aabb3 {
    if !local.is_valid() {
        return Aabb3::EMPTY;
    }
    if xf.is_identity() {
        return *local;
    }
    let mut out = Aabb3::EMPTY;
    for x in [local.min.x, local.max.x] {
        for y in [local.min.y, local.max.y] {
            for z in [local.min.z, local.max.z] {
                out.extend_point(xf.transform_point(DVec3::new(x, y, z)));
            }
        }
    }
    out
}

fn part_display_label(
    key: &PartKey,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
) -> String {
    let model_name = part_models
        .iter()
        .find(|m| m.id == key.model_id)
        .and_then(|m| {
            std::path::Path::new(&m.path)
                .file_name()
                .and_then(|n| n.to_str())
        })
        .unwrap_or(key.model_id.as_str());
    match key.body_index {
        Some(body_idx) => {
            let body_name = part_cads
                .get(&key.model_id)
                .and_then(|d| d.bodies.get(body_idx as usize))
                .map(|b| b.name.trim())
                .filter(|n| !n.is_empty());
            if let Some(bn) = body_name {
                format!("{model_name} : {bn} (#{body_idx})")
            } else {
                format!("{model_name} : Body #{body_idx}")
            }
        }
        None => model_name.to_string(),
    }
}

pub(super) fn render_part_placements_card(ui: &mut egui::Ui, ctx: &mut PartPlacementsCardCtx<'_>) {
    let tok = ThemeTokens::from_ui(ui);
    let setup_idx = ctx.setup_idx;
    let effective = effective_placements_for_setup(ctx.setup, ctx.part_models, ctx.part_cads);

    if effective.is_empty() {
        ui.colored_label(tok.text_muted, "No part models loaded in this project.");
        return;
    }

    if let Some(sel) = ctx.selected_setup_part.as_ref()
        && !effective.iter().any(|p| p.part_key() == *sel)
    {
        *ctx.selected_setup_part = None;
    }

    let included_count = effective.iter().filter(|p| p.included).count();

    ui.colored_label(
        tok.text_muted,
        format!(
            "Independent per-part inclusion and placement for {} ({} of {} included).",
            ctx.setup.name,
            included_count,
            effective.len()
        ),
    );
    ui.add_space(4.0);

    // 1. Active part target selector
    inspector_grid(ui, ("setup_parts_sel_grid", setup_idx), |ui| {
        grid_row(
            ui,
            "Active Part",
            Some(
                "Choose a specific part or STEP solid body to pose independently, or All Parts for uniform editing",
            ),
            |ui| {
                let selected_text = match ctx.selected_setup_part.as_ref() {
                    Some(pk) => part_display_label(pk, ctx.part_models, ctx.part_cads),
                    None => "All Parts (Uniform)".to_string(),
                };
                egui::ComboBox::from_id_salt(("setup_part_selector_cb", setup_idx))
                    .width(COMBO_COL_WIDTH)
                    .truncate()
                    .selected_text(selected_text)
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(
                                ctx.selected_setup_part.is_none(),
                                "All Parts (Uniform)",
                            )
                            .clicked()
                        {
                            *ctx.selected_setup_part = None;
                            ctx.part_gizmo.enabled = false;
                            ctx.part_gizmo.active_drag = None;
                        }
                        for pl in &effective {
                            let pk = pl.part_key();
                            let is_sel = ctx.selected_setup_part.as_ref() == Some(&pk);
                            let lbl = part_display_label(&pk, ctx.part_models, ctx.part_cads);
                            let tag = if pl.included { "[In]" } else { "[Excluded]" };
                            if ui
                                .selectable_label(is_sel, format!("{lbl} {tag}"))
                                .clicked()
                            {
                                *ctx.selected_setup_part = Some(pk);
                            }
                        }
                    });
            },
        );
    });

    ui.add_space(4.0);

    // 2. Compact include/exclude & selection list for every part/body
    let mut toggle_include: Option<(PartKey, bool)> = None;
    for pl in &effective {
        let pk = pl.part_key();
        let mut inc = pl.included;
        let is_last_included = inc && included_count <= 1;
        let is_sel = ctx.selected_setup_part.as_ref() == Some(&pk);
        let label = part_display_label(&pk, ctx.part_models, ctx.part_cads);

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let cb_tip = if is_last_included {
                "At least one part must remain included in this Setup"
            } else {
                "Include or exclude this part from stock bounds, toolpaths, and simulation"
            };
            if ui
                .add_enabled(!is_last_included, egui::Checkbox::without_text(&mut inc))
                .on_hover_text(cb_tip)
                .changed()
            {
                toggle_include = Some((pk.clone(), inc));
            }
            if ui.selectable_label(is_sel, label).clicked() {
                *ctx.selected_setup_part = Some(pk);
            }
            if !pl.included {
                badge_pill(ui, "Excluded", BadgeTone::Neutral);
            } else if !pl.transform.is_identity() {
                let t = pl.transform.translate_mm;
                ui.weak(format!("[{:.1}, {:.1}, {:.1}]", t[0], t[1], t[2]));
            }
        });
    }

    if let Some((key, new_inc)) = toggle_include {
        seed_placements_in_place(ctx.setup, ctx.part_models, ctx.part_cads);
        if let Some(pl) = ctx
            .setup
            .part_placements
            .iter_mut()
            .find(|p| p.part_key() == key)
        {
            pl.included = new_inc;
            *ctx.mutated_label = Some(if new_inc {
                "Include Part in Setup"
            } else {
                "Exclude Part from Setup"
            });
        }
    }

    ui.add_space(4.0);

    // 3. Quick Arrange helper (side-by-side along +X, bottom on Z=0)
    let spacing_id = ui.make_persistent_id(("setup_part_arrange_spacing_mm", setup_idx));
    let mut spacing_mm: f64 = ui.data_mut(|d| *d.get_temp_mut_or(spacing_id, 10.0));
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label("Arrange Gap");
        if drag_length_mm(
            ui,
            ("setup_part_arrange_gap", setup_idx),
            &mut spacing_mm,
            ctx.display_unit,
            0.0,
            500.0,
            0.5,
            82.0,
        ) {
            ui.data_mut(|d| d.insert_temp(spacing_id, spacing_mm));
        }
        if ui
            .small_button("Arrange Parts in XY")
            .on_hover_text(
                "Lay out all included parts side-by-side along +X with the configured gap, centered in Y with bottoms on Z=0",
            )
            .clicked()
        {
            seed_placements_in_place(ctx.setup, ctx.part_models, ctx.part_cads);
            let mut cursor_x = 0.0_f64;
            let mut any_arranged = false;
            for pl in &mut ctx.setup.part_placements {
                if !pl.included {
                    continue;
                }
                let local_bb = part_local_aabb(&pl.part_key(), ctx.part_cads);
                if !local_bb.is_valid() {
                    continue;
                }
                let cur_bb = transform_aabb(&local_bb, &pl.transform);
                let dx = cursor_x - cur_bb.min.x;
                let dy = -(cur_bb.min.y + cur_bb.max.y) * 0.5;
                let dz = -cur_bb.min.z;
                let next_t = [
                    pl.transform.translate_mm[0] + dx,
                    pl.transform.translate_mm[1] + dy,
                    pl.transform.translate_mm[2] + dz,
                ];
                let next_xf =
                    SetupModelTransform::with_euler_deg(pl.transform.rotate_deg, next_t);
                if next_xf.validate().is_ok() {
                    pl.transform = next_xf;
                    cursor_x += cur_bb.size().x + spacing_mm;
                    any_arranged = true;
                }
            }
            if any_arranged {
                *ctx.mutated_label = Some("Arrange Setup Parts in XY");
            }
        }
    });

    // 4. Per-part orientation, placement, & 3D gizmo controls when a specific part is selected
    let Some(sel_key) = ctx.selected_setup_part.clone() else {
        return;
    };
    let effective_after = effective_placements_for_setup(ctx.setup, ctx.part_models, ctx.part_cads);
    let Some(cur_pl) = effective_after.iter().find(|p| p.part_key() == sel_key) else {
        return;
    };
    let cur_xf = cur_pl.transform;
    let local_aabb = part_local_aabb(&sel_key, ctx.part_cads);
    let posed_aabb = transform_aabb(&local_aabb, &cur_xf);
    let pivot = if posed_aabb.is_valid() {
        posed_aabb.center()
    } else {
        DVec3::ZERO
    };
    let part_has_3d = ctx
        .part_cads
        .get(&sel_key.model_id)
        .is_some_and(|d| d.has_3d_geometry());

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(4.0);

    ui.horizontal_wrapped(|ui| {
        ui.strong(part_display_label(&sel_key, ctx.part_models, ctx.part_cads));
        if !cur_pl.included {
            badge_pill(ui, "Excluded", BadgeTone::Neutral);
        }
    });

    // 3D Transform Gizmo bar
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label("3D Gizmo:");
        if ui
            .selectable_label(!ctx.part_gizmo.enabled, "Off")
            .on_hover_text("Hide 3D part transform gizmo")
            .clicked()
        {
            ctx.part_gizmo.enabled = false;
            ctx.part_gizmo.active_drag = None;
        }
        if ui
            .selectable_label(
                ctx.part_gizmo.enabled && ctx.part_gizmo.mode == PartGizmoMode::Translate,
                "Move (G)",
            )
            .on_hover_text("Show interactive 3D X/Y/Z translate arrows and XY plane handle")
            .clicked()
        {
            ctx.part_gizmo.enabled = true;
            ctx.part_gizmo.mode = PartGizmoMode::Translate;
        }
        if ui
            .selectable_label(
                ctx.part_gizmo.enabled && ctx.part_gizmo.mode == PartGizmoMode::Rotate,
                "Rotate (R)",
            )
            .on_hover_text("Show interactive 3D X/Y/Z rotation rings")
            .clicked()
        {
            ctx.part_gizmo.enabled = true;
            ctx.part_gizmo.mode = PartGizmoMode::Rotate;
        }
        ui.checkbox(&mut ctx.part_gizmo.snap_enabled, "Snap")
            .on_hover_text(
                "Quantize gizmo drag increments (hold Shift in viewport to temporarily bypass)",
            );
        if ctx.part_gizmo.snap_enabled {
            match ctx.part_gizmo.mode {
                PartGizmoMode::Translate => {
                    let _ = drag_length_mm(
                        ui,
                        ("setup_part_gizmo_snap_lin", setup_idx),
                        &mut ctx.part_gizmo.snap_linear_mm,
                        ctx.display_unit,
                        0.05,
                        100.0,
                        0.25,
                        76.0,
                    );
                }
                PartGizmoMode::Rotate => {
                    ui.add(
                        egui::DragValue::new(&mut ctx.part_gizmo.snap_angle_deg)
                            .speed(0.5)
                            .range(0.5..=90.0)
                            .suffix(" deg")
                            .fixed_decimals(1),
                    );
                }
            }
        }
    });

    // Quick per-part placement presets
    ui.add_space(4.0);
    let mut updated_xf: Option<(SetupModelTransform, &'static str)> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui
            .small_button("Y-Up -> Z-Up (+90 X)")
            .on_hover_text("Rotate selected part +90 deg around X for this Setup")
            .clicked()
        {
            if cur_xf.is_identity() {
                updated_xf = Some((
                    SetupModelTransform::y_up_to_z_up(),
                    "Rotate Setup Part Y-Up to Z-Up",
                ));
            } else if let Ok(next) = cur_xf.rotated_axis_angle_deg(DVec3::X, 90.0, pivot) {
                updated_xf = Some((next, "Rotate Setup Part Y-Up to Z-Up"));
            }
        }
        if ui
            .small_button("Center XY")
            .on_hover_text("Center selected part XY bounding box at X=0, Y=0")
            .clicked()
        {
            updated_xf = Some((
                cur_xf.centered_xy_for_aabb(posed_aabb),
                "Center Setup Part XY",
            ));
        }
        if ui
            .small_button("Drop Bottom to Z=0")
            .on_hover_text("Shift selected part vertically so its bottom rests at Z=0")
            .clicked()
        {
            updated_xf = Some((
                cur_xf.dropped_bottom_to_z0_for_aabb(posed_aabb),
                "Drop Setup Part Bottom to Z=0",
            ));
        }
        if ui
            .small_button("Align Top to Z=0")
            .on_hover_text("Shift selected part vertically so its top sits at Z=0")
            .clicked()
        {
            updated_xf = Some((
                cur_xf.aligned_top_to_z0_for_aabb(posed_aabb),
                "Align Setup Part Top to Z=0",
            ));
        }
    });

    ui.add_space(4.0);
    let edit = render_orientation_panel(
        ui,
        ("setup_part_pose_panel", setup_idx, &sel_key),
        OrientationPanelParams {
            rotate_deg: cur_xf.rotate_deg,
            translate_mm: cur_xf.translate_mm,
            display_unit: ctx.display_unit,
            is_identity: cur_xf.is_identity(),
            show_translation: true,
            reset_label: "Reset Part Placement",
            reset_tooltip: "Restore this part's orientation and placement to identity",
            pick_buttons: Some(OrientationPickButtons {
                face_mode: ViewportPickMode::PickSetupLayFlatFace { setup_idx },
                face_label: "Lay Flat on Face...",
                face_active_label: "Picking Face...",
                face_tooltip: "Click any planar face on the selected part to orient its normal to -Z",
                edge_x_mode: ViewportPickMode::PickSetupAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosX,
                },
                edge_x_label: "Align Edge -> +X...",
                edge_x_active_label: "Picking +X Edge...",
                edge_x_tooltip: "Click a straight 3D edge on the selected part to clock it along +X",
                edge_y_mode: Some(ViewportPickMode::PickSetupAlignEdge {
                    setup_idx,
                    target_axis: AlignEdgeTarget::PosY,
                }),
                edge_y_label: "Align Edge -> +Y...",
                edge_y_active_label: "Picking +Y Edge...",
                edge_y_tooltip: "Click a straight 3D edge on the selected part to clock it along +Y",
                enabled: part_has_3d,
            }),
        },
        Some(ctx.pick_mode),
    );

    match edit {
        OrientationPanelEdit::None => {}
        OrientationPanelEdit::ApplyAxisAngle { axis, angle_deg } => {
            if let Ok(next) = cur_xf.rotated_axis_angle_deg(axis, angle_deg, pivot) {
                updated_xf = Some((next, "Rotate Setup Part"));
            }
        }
        OrientationPanelEdit::EulerChanged { rotate_deg } => {
            let next = SetupModelTransform::with_euler_deg(rotate_deg, cur_xf.translate_mm);
            if next.validate().is_ok() {
                updated_xf = Some((next, "Edit Setup Part Rotation"));
            }
        }
        OrientationPanelEdit::TranslateChanged { translate_mm } => {
            let next = SetupModelTransform::with_euler_deg(cur_xf.rotate_deg, translate_mm);
            if next.validate().is_ok() {
                updated_xf = Some((next, "Edit Setup Part Placement"));
            }
        }
        OrientationPanelEdit::Reset => {
            updated_xf = Some((SetupModelTransform::IDENTITY, "Reset Setup Part Pose"));
        }
    }

    if let Some((next_xf, label)) = updated_xf {
        seed_placements_in_place(ctx.setup, ctx.part_models, ctx.part_cads);
        if let Some(pl) = ctx
            .setup
            .part_placements
            .iter_mut()
            .find(|p| p.part_key() == sel_key)
        {
            pl.transform = next_xf;
            *ctx.mutated_label = Some(label);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::{
        SetupTab,
        setup_inspector::{
            FixtureSafetySummary, SetupInspectorCtx, SetupMultiPartCtx, show_setup_inspector,
        },
    };
    use chip_cad::{BodyId, SolidBody};
    use chip_project::{ModelEntry, ProjectDocument, UndoHistory};

    fn make_box_doc(w: f64, d: f64, h: f64) -> CadDocument {
        let mut doc = CadDocument::empty();
        doc.aabb_mm = Aabb3::new(DVec3::ZERO, DVec3::new(w, d, h));
        doc.bodies.push(SolidBody {
            id: BodyId(0),
            name: "Block".to_string(),
            step_entity_id: None,
            occurrence_key: None,
            faces: Vec::new(),
            edges: Vec::new(),
            aabb_mm: doc.aabb_mm,
        });
        doc
    }

    fn collect_text_rects_and_strings(
        shapes: &[egui::epaint::ClippedShape],
    ) -> (Vec<(String, egui::Rect)>, Vec<String>) {
        let mut entries = Vec::new();
        let mut texts = Vec::new();
        for cs in shapes {
            if let egui::epaint::Shape::Text(ts) = &cs.shape {
                let s = ts.galley.job.text.clone();
                let r = egui::Rect::from_min_size(ts.pos, ts.galley.size());
                entries.push((s.clone(), r));
                texts.push(s);
            }
        }
        (entries, texts)
    }

    #[test]
    fn p42_m3_setup_parts_inspector_10_frame_layout_stability_and_no_banned_glyphs() {
        let mut project = ProjectDocument::new("MultiPartUI");
        project.models = vec![
            ModelEntry {
                id: "part_a".to_string(),
                path: "part_a.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
            ModelEntry {
                id: "part_b".to_string(),
                path: "part_b.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
        ];
        let mut part_cads = BTreeMap::new();
        let doc_a = Arc::new(make_box_doc(40.0, 30.0, 15.0));
        let doc_b = Arc::new(make_box_doc(25.0, 20.0, 12.0));
        part_cads.insert("part_a".to_string(), Arc::clone(&doc_a));
        part_cads.insert("part_b".to_string(), Arc::clone(&doc_b));

        let mut history = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut selected_part = Some(PartKey::whole_model("part_a"));
        let mut gizmo = PartTransformGizmoState {
            enabled: true,
            ..Default::default()
        };

        let ctx = egui::Context::default();
        let mut baseline_rects: Option<Vec<(String, egui::Rect)>> = None;
        let mut arrange_btn_center: Option<egui::Pos2> = None;

        for frame in 0..10 {
            let mut sel_fix = None;
            let mut show_fix = true;
            let mut show_27 = false;
            let mut show_z = false;
            let mut open_mm = false;
            let mut open_post = None;
            let mut m_changed = false;
            let mut sw_mid = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;

            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 1600.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: &mut project,
                                setup_idx: 0,
                                history: &mut history,
                                project_dir: None,
                                cad_doc: Some(&doc_a),
                                resolved: None,
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_changed,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: Some(SetupMultiPartCtx {
                                    part_cads: &part_cads,
                                    selected_setup_part: &mut selected_part,
                                    part_gizmo: &mut gizmo,
                                }),
                            },
                        );
                    });
                },
            );

            out.textures_delta.clear();
            let (entries, texts) = collect_text_rects_and_strings(&out.shapes);
            // Verify zero banned Unicode glyphs in rendered Setup Parts & Placement UI
            const BANNED: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓', '✕', '⚠', '●', '○', '◆'];
            for t in &texts {
                for ch in BANNED {
                    assert!(
                        !t.contains(*ch),
                        "Banned Unicode glyph {ch:?} found in rendered text: {t:?}"
                    );
                }
            }
            if let Some((_, r)) = entries.iter().find(|(s, _)| s == "Arrange Parts in XY") {
                arrange_btn_center = Some(r.center());
            }

            if frame == 2 {
                baseline_rects = Some(entries);
            } else if frame > 2
                && let Some(base) = &baseline_rects
            {
                assert_eq!(
                    base.len(),
                    entries.len(),
                    "Frame {frame} widget count drifted from steady-state frame 2"
                );
                for ((b_txt, b_rect), (c_txt, c_rect)) in base.iter().zip(entries.iter()) {
                    assert_eq!(b_txt, c_txt);
                    let dx = (b_rect.min.x - c_rect.min.x).abs();
                    let dy = (b_rect.min.y - c_rect.min.y).abs();
                    let dw = (b_rect.width() - c_rect.width()).abs();
                    let dh = (b_rect.height() - c_rect.height()).abs();
                    assert!(
                        dx <= 1.0 && dy <= 1.0 && dw <= 1.0 && dh <= 1.0,
                        "Frame {frame} drifted > 1.0 px on {b_txt:?}: dx={dx} dy={dy} dw={dw} dh={dh}"
                    );
                }
            }
        }

        // Click "Arrange Parts in XY" and verify atomic Undo + non-overlapping placement
        let Some(btn_pos) = arrange_btn_center else {
            panic!("Arrange Parts in XY button should render");
        };
        for pressed in [true, false] {
            let mut sel_fix = None;
            let mut show_fix = true;
            let mut show_27 = false;
            let mut show_z = false;
            let mut open_mm = false;
            let mut open_post = None;
            let mut m_changed = false;
            let mut sw_mid = None;
            let mut imp_fix = false;
            let mut open_fj = false;
            let mut open_fp = false;
            let mut open_sj = false;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(460.0, 1600.0),
                    )),
                    events: vec![
                        egui::Event::PointerMoved(btn_pos),
                        egui::Event::PointerButton {
                            pos: btn_pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_setup_inspector(
                            ui,
                            SetupInspectorCtx {
                                project: &mut project,
                                setup_idx: 0,
                                history: &mut history,
                                project_dir: None,
                                cad_doc: Some(&doc_a),
                                resolved: None,
                                resolved_fixtures: &[],
                                fixture_safety: FixtureSafetySummary::default(),
                                tab: &mut tab,
                                pick_mode: &mut pick_mode,
                                selected_fixture_idx: &mut sel_fix,
                                show_fixtures: &mut show_fix,
                                show_27pt_dots: &mut show_27,
                                show_z_planes: &mut show_z,
                                machines: &[],
                                open_machine_manager: &mut open_mm,
                                open_post_inspector: &mut open_post,
                                machine_changed: &mut m_changed,
                                switch_machine_id: &mut sw_mid,
                                import_fixture_requested: &mut imp_fix,
                                open_flip_jig_wizard: &mut open_fj,
                                open_fixture_plate_wizard: &mut open_fp,
                                open_soft_jaw_wizard: &mut open_sj,
                                multi_part: Some(SetupMultiPartCtx {
                                    part_cads: &part_cads,
                                    selected_setup_part: &mut selected_part,
                                    part_gizmo: &mut gizmo,
                                }),
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
        }

        assert_eq!(project.setups[0].part_placements.len(), 2);
        let pa = &project.setups[0].part_placements[0];
        let pb = &project.setups[0].part_placements[1];
        assert!(
            (pb.transform.translate_mm[0] - 50.0).abs() < 1e-6,
            "Part B should be arranged at X = 40 + 10 = 50 mm, got {:?}",
            pb.transform.translate_mm
        );
        assert!(
            pa.transform.translate_mm[0].abs() < 1e-6,
            "Part A should start at X = 0 mm, got {:?}",
            pa.transform.translate_mm
        );
        assert!(
            history.can_undo(),
            "Quick Arrange should record an atomic Undo snapshot"
        );
    }
}
