use std::collections::BTreeMap;
use std::sync::Arc;

use chip_cad::{CadDocument, PartKey};
use chip_cam::{Setup, SetupModelTransform, SetupPartPlacement};
use chip_math::{Aabb3, DVec3, DisplayUnit};
use chip_project::{
    ArrangePartsOptions, ModelEntry, ModelRole, PartAlignMode, SetupArrangeMode, ZGroundMode,
};

use crate::{
    panels::{AlignEdgeTarget, ViewportPickMode},
    theme::ThemeTokens,
    viewport::gizmos::{PartGizmoMode, PartGizmoPivotMode, PartTransformGizmoState},
    widgets::{
        BadgeTone, COMBO_COL_WIDTH, OrientationPanelEdit, OrientationPanelParams,
        OrientationPickButtons, badge_pill, drag_length_mm, grid_row, inspector_grid,
        render_orientation_panel,
    },
};

pub(super) enum PartPlacementBatchAction {
    Arrange {
        options: ArrangePartsOptions,
        undo_label: &'static str,
    },
    Align {
        mode: PartAlignMode,
        part_selectors: Vec<String>,
        reference_part: Option<String>,
        undo_label: &'static str,
    },
    ApplyPattern {
        request: super::nesting_patterns_card::GuiPatternApplyRequest,
        undo_label: &'static str,
    },
    ClearPatterns {
        undo_label: &'static str,
    },
    NestSheet {
        spec: chip_cam::SheetNestSpec,
        undo_label: &'static str,
    },
    ClearNest {
        undo_label: &'static str,
    },
}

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
    pub(super) batch_action: &'a mut Option<PartPlacementBatchAction>,
}

/// Renders the compact two-row 3D gizmo toolbar:
/// Row 1: `3D Gizmo: Off | Move (G) | Rotate (R)`
/// Row 2: `Pivot: <mode> | Snap [step]`
pub(super) fn render_part_gizmo_toolbar(
    ui: &mut egui::Ui,
    setup_idx: usize,
    part_gizmo: &mut PartTransformGizmoState,
    display_unit: DisplayUnit,
    on_enable: impl FnOnce(),
) {
    let mut on_enable = Some(on_enable);
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label("3D Gizmo:");
            if ui
                .selectable_label(!part_gizmo.enabled, "Off")
                .on_hover_text("Hide 3D part transform gizmo (Esc)")
                .clicked()
            {
                part_gizmo.enabled = false;
                part_gizmo.active_drag = None;
            }
            if ui
                .selectable_label(
                    part_gizmo.enabled && part_gizmo.mode == PartGizmoMode::Translate,
                    "Move (G)",
                )
                .on_hover_text(
                    "Show interactive 3D X/Y/Z translate arrows and XY/XZ/YZ plane handles",
                )
                .clicked()
            {
                part_gizmo.enabled = true;
                part_gizmo.mode = PartGizmoMode::Translate;
                if let Some(cb) = on_enable.take() {
                    cb();
                }
            }
            if ui
                .selectable_label(
                    part_gizmo.enabled && part_gizmo.mode == PartGizmoMode::Rotate,
                    "Rotate (R)",
                )
                .on_hover_text("Show interactive 3D X/Y/Z rotation rings")
                .clicked()
            {
                part_gizmo.enabled = true;
                part_gizmo.mode = PartGizmoMode::Rotate;
                if let Some(cb) = on_enable.take() {
                    cb();
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label("Pivot:");
            egui::ComboBox::from_id_salt(("setup_part_gizmo_pivot_cb", setup_idx))
                .width(104.0)
                .selected_text(part_gizmo.pivot_mode.label())
                .show_ui(ui, |ui| {
                    for pm in PartGizmoPivotMode::ALL {
                        ui.selectable_value(&mut part_gizmo.pivot_mode, pm, pm.label());
                    }
                });
            ui.checkbox(&mut part_gizmo.snap_enabled, "Snap")
                .on_hover_text(
                    "Quantize gizmo drag increments (hold Shift in viewport to temporarily bypass)",
                );
            if part_gizmo.snap_enabled {
                match part_gizmo.mode {
                    PartGizmoMode::Translate => {
                        let _ = drag_length_mm(
                            ui,
                            ("setup_part_gizmo_snap_lin", setup_idx),
                            &mut part_gizmo.snap_linear_mm,
                            display_unit,
                            0.05,
                            100.0,
                            0.25,
                            68.0,
                        );
                    }
                    PartGizmoMode::Rotate => {
                        ui.add(
                            egui::DragValue::new(&mut part_gizmo.snap_angle_deg)
                                .speed(0.5)
                                .range(0.5..=90.0)
                                .suffix(" deg")
                                .fixed_decimals(1),
                        );
                    }
                }
            }
        });
    });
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
                            ..SetupPartPlacement::default()
                        });
                    }
                } else {
                    out.push(SetupPartPlacement {
                        model_id: entry.id.clone(),
                        body_index: None,
                        body_name_hint: None,
                        included: true,
                        transform: setup.model_transform,
                        ..SetupPartPlacement::default()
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
                    ..SetupPartPlacement::default()
                });
            }
        } else {
            out.push(SetupPartPlacement {
                model_id: entry.id.clone(),
                body_index: None,
                body_name_hint: None,
                included: true,
                transform: setup.model_transform,
                ..SetupPartPlacement::default()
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

/// Computes a row-width threshold that packs `included` parts into `ceil(sqrt(N))` columns
/// (clamped to `< N` for `N >= 2`) so clicking `2D Grid` always produces a multi-row layout.
fn compute_auto_grid_row_width_mm(
    setup: &Setup,
    part_models: &[ModelEntry],
    part_cads: &BTreeMap<String, Arc<CadDocument>>,
    gap_mm: f64,
) -> f64 {
    let effective = effective_placements_for_setup(setup, part_models, part_cads);
    let widths: Vec<f64> = effective
        .iter()
        .filter(|pl| pl.included)
        .filter_map(|pl| {
            let local = part_local_aabb(&pl.part_key(), part_cads);
            let posed = transform_aabb(&local, &pl.transform);
            posed.is_valid().then(|| posed.size().x.max(0.01))
        })
        .collect();
    let n = widths.len();
    if n <= 1 {
        return widths.first().copied().unwrap_or(100.0).max(0.05);
    }
    let cols = ((n as f64).sqrt().ceil() as usize).clamp(1, n - 1);
    let row_w: f64 =
        widths.iter().take(cols).sum::<f64>() + (cols.saturating_sub(1) as f64) * gap_mm.max(0.0);
    (row_w + 0.05).max(0.05)
}

pub(super) fn part_display_label(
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
                    Some(pk) => {
                        let base = part_display_label(pk, ctx.part_models, ctx.part_cads);
                        match &pk.instance_id {
                            Some(inst) => format!("{base} [#{inst}]"),
                            None => base,
                        }
                    }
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
                            let inst_tag = match &pl.instance_id {
                                Some(inst) => format!(" [#{inst}]"),
                                None => String::new(),
                            };
                            let mirror_tag = match (pl.mirror_x, pl.mirror_y) {
                                (true, true) => " [MX MY]",
                                (true, false) => " [MX]",
                                (false, true) => " [MY]",
                                (false, false) => "",
                            };
                            let tag = if pl.included { "[In]" } else { "[Excluded]" };
                            if ui
                                .selectable_label(
                                    is_sel,
                                    format!("{lbl}{inst_tag}{mirror_tag} {tag}"),
                                )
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

    // 2. Compact include/exclude, instance badges, inline MX/MY mirror toggles, & selection list
    let mut toggle_include: Option<(PartKey, bool)> = None;
    let mut toggle_mirror: Option<(PartKey, bool, bool)> = None;
    for (pl_idx, pl) in effective.iter().enumerate() {
        let pk = pl.part_key();
        let mut inc = pl.included;
        let is_last_included = inc && included_count <= 1;
        let is_sel = ctx.selected_setup_part.as_ref() == Some(&pk);
        let label = part_display_label(&pk, ctx.part_models, ctx.part_cads);

        ui.push_id(("setup_part_row", setup_idx, pl_idx), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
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
                    *ctx.selected_setup_part = Some(pk.clone());
                }
                if let Some(inst) = &pl.instance_id {
                    badge_pill(ui, &format!("#{inst}"), BadgeTone::Info);
                }
                if ui
                    .selectable_label(pl.mirror_x, "MX")
                    .on_hover_text("Mirror part across local X (YZ plane)")
                    .clicked()
                {
                    toggle_mirror = Some((pk.clone(), !pl.mirror_x, pl.mirror_y));
                }
                if ui
                    .selectable_label(pl.mirror_y, "MY")
                    .on_hover_text("Mirror part across local Y (XZ plane)")
                    .clicked()
                {
                    toggle_mirror = Some((pk.clone(), pl.mirror_x, !pl.mirror_y));
                }
                if !pl.included {
                    badge_pill(ui, "Excluded", BadgeTone::Neutral);
                } else if !pl.transform.is_identity() {
                    let t = pl.transform.translate_mm;
                    ui.weak(format!("[{:.1}, {:.1}, {:.1}]", t[0], t[1], t[2]));
                }
            });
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
    } else if let Some((key, new_mx, new_my)) = toggle_mirror {
        seed_placements_in_place(ctx.setup, ctx.part_models, ctx.part_cads);
        if let Some(pl) = ctx
            .setup
            .part_placements
            .iter_mut()
            .find(|p| p.part_key() == key)
        {
            let x_changed = pl.mirror_x != new_mx;
            pl.mirror_x = new_mx;
            pl.mirror_y = new_my;
            *ctx.mutated_label = Some(if x_changed {
                "Toggle Part Mirror X"
            } else {
                "Toggle Part Mirror Y"
            });
        }
    }

    ui.add_space(4.0);

    // 3. Quick Arrange (+X Row / +Y Col / 2D Grid) & Align controls backed by chip_project
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum GuiArrangeLayoutMode {
        LinearX,
        LinearY,
        GridXY,
    }

    let arrange_mode_id = ui.make_persistent_id(("setup_part_arrange_layout_mode", setup_idx));
    let spacing_id = ui.make_persistent_id(("setup_part_arrange_spacing_mm", setup_idx));
    let auto_row_w_id = ui.make_persistent_id(("setup_part_arrange_auto_row_w", setup_idx));
    let row_w_id = ui.make_persistent_id(("setup_part_arrange_row_width_mm", setup_idx));
    let z_ground_id = ui.make_persistent_id(("setup_part_arrange_z_stock_bottom", setup_idx));
    let mut layout_mode: GuiArrangeLayoutMode =
        ui.data_mut(|d| *d.get_temp_mut_or(arrange_mode_id, GuiArrangeLayoutMode::LinearX));
    let mut spacing_mm: f64 = ui.data_mut(|d| *d.get_temp_mut_or(spacing_id, 10.0));
    let mut auto_row_width: bool = ui.data_mut(|d| *d.get_temp_mut_or(auto_row_w_id, true));
    let mut max_row_width_mm: f64 = ui.data_mut(|d| *d.get_temp_mut_or(row_w_id, 150.0));
    let mut ground_stock_bottom: bool = ui.data_mut(|d| *d.get_temp_mut_or(z_ground_id, false));

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        ui.label("Arrange:");
        if ui
            .selectable_label(layout_mode == GuiArrangeLayoutMode::LinearX, "+X Row")
            .on_hover_text("Pack included parts left-to-right along +X")
            .clicked()
        {
            layout_mode = GuiArrangeLayoutMode::LinearX;
            ui.data_mut(|d| d.insert_temp(arrange_mode_id, layout_mode));
        }
        if ui
            .selectable_label(layout_mode == GuiArrangeLayoutMode::LinearY, "+Y Col")
            .on_hover_text("Pack included parts front-to-back along +Y")
            .clicked()
        {
            layout_mode = GuiArrangeLayoutMode::LinearY;
            ui.data_mut(|d| d.insert_temp(arrange_mode_id, layout_mode));
        }
        if ui
            .selectable_label(layout_mode == GuiArrangeLayoutMode::GridXY, "2D Grid")
            .on_hover_text(
                "Pack included parts into +X rows, wrapping along +Y (auto ~sqrt(N) columns or explicit Row Width)",
            )
            .clicked()
        {
            layout_mode = GuiArrangeLayoutMode::GridXY;
            ui.data_mut(|d| d.insert_temp(arrange_mode_id, layout_mode));
        }
        ui.label("Gap");
        if drag_length_mm(
            ui,
            ("setup_part_arrange_gap", setup_idx),
            &mut spacing_mm,
            ctx.display_unit,
            0.0,
            500.0,
            0.5,
            72.0,
        ) {
            ui.data_mut(|d| d.insert_temp(spacing_id, spacing_mm));
        }
        if layout_mode == GuiArrangeLayoutMode::GridXY {
            ui.label("Row W");
            if ui
                .selectable_label(auto_row_width, "Auto")
                .on_hover_text("Automatically wrap into ~ceil(sqrt(N)) columns")
                .clicked()
            {
                auto_row_width = !auto_row_width;
                ui.data_mut(|d| d.insert_temp(auto_row_w_id, auto_row_width));
            }
            if !auto_row_width
                && drag_length_mm(
                    ui,
                    ("setup_part_arrange_row_w", setup_idx),
                    &mut max_row_width_mm,
                    ctx.display_unit,
                    10.0,
                    5000.0,
                    1.0,
                    76.0,
                )
            {
                ui.data_mut(|d| d.insert_temp(row_w_id, max_row_width_mm));
            }
        }
        egui::ComboBox::from_id_salt(("setup_part_arrange_z_cb", setup_idx))
            .width(96.0)
            .selected_text(if ground_stock_bottom {
                "Stock Bottom"
            } else {
                "Z = 0"
            })
            .show_ui(ui, |ui| {
                if ui.selectable_label(!ground_stock_bottom, "Z = 0").clicked() {
                    ground_stock_bottom = false;
                    ui.data_mut(|d| d.insert_temp(z_ground_id, false));
                }
                if ui
                    .selectable_label(ground_stock_bottom, "Stock Bottom")
                    .clicked()
                {
                    ground_stock_bottom = true;
                    ui.data_mut(|d| d.insert_temp(z_ground_id, true));
                }
            });
        if ui
            .small_button("Arrange Parts in XY")
            .on_hover_text(
                "Lay out all included parts using the selected +X Row, +Y Col, or 2D Grid layout",
            )
            .clicked()
        {
            let mode = match layout_mode {
                GuiArrangeLayoutMode::LinearX => SetupArrangeMode::LinearX,
                GuiArrangeLayoutMode::LinearY => SetupArrangeMode::LinearY,
                GuiArrangeLayoutMode::GridXY => {
                    let resolved_w = if auto_row_width {
                        compute_auto_grid_row_width_mm(
                            ctx.setup,
                            ctx.part_models,
                            ctx.part_cads,
                            spacing_mm.max(0.0),
                        )
                    } else {
                        max_row_width_mm.max(1.0)
                    };
                    SetupArrangeMode::GridXY {
                        max_row_width_mm: resolved_w,
                    }
                }
            };
            let ground_z = if ground_stock_bottom {
                ZGroundMode::StockBottom
            } else {
                ZGroundMode::Zero
            };
            *ctx.batch_action = Some(PartPlacementBatchAction::Arrange {
                options: ArrangePartsOptions {
                    mode,
                    gap_mm: spacing_mm.max(0.0),
                    ground_z,
                    part_selectors: Vec::new(),
                },
                undo_label: "Arrange Setup Parts in XY",
            });
        }
    });

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label("Align:");
        let ref_sel = ctx
            .selected_setup_part
            .as_ref()
            .map(PartKey::selector_string);
        for (mode, label, undo_label, tip) in [
            (
                PartAlignMode::Bottoms,
                "Bottoms",
                "Align Setup Part Bottoms",
                "Align min Z of all included parts to the active/reference part bottom",
            ),
            (
                PartAlignMode::Tops,
                "Tops",
                "Align Setup Part Tops",
                "Align max Z of all included parts to the active/reference part top",
            ),
            (
                PartAlignMode::CenterX,
                "Center X",
                "Align Setup Parts Center X",
                "Align X midpoint of all included parts to the active/reference part",
            ),
            (
                PartAlignMode::CenterY,
                "Center Y",
                "Align Setup Parts Center Y",
                "Align Y midpoint of all included parts to the active/reference part",
            ),
        ] {
            if ui.small_button(label).on_hover_text(tip).clicked() {
                *ctx.batch_action = Some(PartPlacementBatchAction::Align {
                    mode,
                    part_selectors: Vec::new(),
                    reference_part: ref_sel.clone(),
                    undo_label,
                });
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
    let cur_mx = cur_pl.mirror_x;
    let cur_my = cur_pl.mirror_y;
    let local_aabb = part_local_aabb(&sel_key, ctx.part_cads);
    let posed_aabb = ctx
        .part_cads
        .get(&sel_key.model_id)
        .map(|doc| {
            let body_filter: Vec<chip_cad::BodyId> = sel_key
                .body_index
                .map(chip_cad::BodyId)
                .into_iter()
                .collect();
            cur_pl.posed_aabb_for_doc(doc, &body_filter)
        })
        .unwrap_or_else(|| transform_aabb(&local_aabb, &cur_xf));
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
        if let Some(inst) = &cur_pl.instance_id {
            badge_pill(ui, &format!("#{inst}"), BadgeTone::Info);
        }
        if cur_mx {
            badge_pill(ui, "MX", BadgeTone::Accent);
        }
        if cur_my {
            badge_pill(ui, "MY", BadgeTone::Accent);
        }
        if !cur_pl.included {
            badge_pill(ui, "Excluded", BadgeTone::Neutral);
        }
    });

    // Per-placement Mirror X / Mirror Y checkboxes
    let mut next_mx = cur_mx;
    let mut next_my = cur_my;
    let mut mirror_edited: Option<&'static str> = None;
    ui.add_space(3.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if ui
            .checkbox(&mut next_mx, "Mirror X")
            .on_hover_text("Reflect this part placement across its local X axis (YZ plane)")
            .changed()
        {
            mirror_edited = Some("Toggle Part Mirror X");
        }
        if ui
            .checkbox(&mut next_my, "Mirror Y")
            .on_hover_text("Reflect this part placement across its local Y axis (XZ plane)")
            .changed()
        {
            mirror_edited = Some("Toggle Part Mirror Y");
        }
    });
    if let Some(lbl) = mirror_edited {
        seed_placements_in_place(ctx.setup, ctx.part_models, ctx.part_cads);
        if let Some(pl) = ctx
            .setup
            .part_placements
            .iter_mut()
            .find(|p| p.part_key() == sel_key)
        {
            pl.mirror_x = next_mx;
            pl.mirror_y = next_my;
            *ctx.mutated_label = Some(lbl);
        }
    }

    // 3D Transform Gizmo bar
    ui.add_space(4.0);
    render_part_gizmo_toolbar(ui, setup_idx, ctx.part_gizmo, ctx.display_unit, || {});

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
    use chip_cad::BodyId;
    use chip_project::{ModelEntry, ProjectDocument, UndoHistory};

    fn make_box_doc(w: f64, d: f64, h: f64) -> CadDocument {
        use chip_cad::{MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, TriangleMeshBody};
        let vertices_mm = vec![
            DVec3::new(0.0, 0.0, 0.0),
            DVec3::new(w, 0.0, 0.0),
            DVec3::new(w, d, 0.0),
            DVec3::new(0.0, d, 0.0),
            DVec3::new(0.0, 0.0, h),
            DVec3::new(w, 0.0, h),
            DVec3::new(w, d, h),
            DVec3::new(0.0, d, h),
        ];
        let tris = [
            [0, 1, 2],
            [0, 2, 3],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let triangles = tris
            .into_iter()
            .map(|indices| {
                let a = vertices_mm[indices[0] as usize];
                let b = vertices_mm[indices[1] as usize];
                let c = vertices_mm[indices[2] as usize];
                MeshTriangle {
                    indices,
                    normal: (b - a).cross(c - a).normalize_or_zero(),
                    aabb: Aabb3::from_points([a, b, c]),
                }
            })
            .collect();
        let mesh = TriangleMeshBody {
            id: BodyId(0),
            name: "Block".to_string(),
            format: MeshFormat::StlAscii,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm,
            triangles,
            aabb_mm: Aabb3::new(DVec3::ZERO, DVec3::new(w, d, h)),
            diagnostics: MeshDiagnostics {
                raw_triangle_count: 12,
                valid_triangle_count: 12,
                degenerate_triangles_removed: 0,
                welded_vertex_count: 8,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: w * d * h,
            },
        };
        CadDocument::from_mesh("box".to_string(), mesh)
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
                                    nesting_ui: None,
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
                                    nesting_ui: None,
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

    #[test]
    fn p46_m3_single_model_setup_shows_gizmo_bar_and_10_frame_stability() {
        let mut project = ProjectDocument::new("SingleModelGizmoUI");
        project.models = vec![ModelEntry {
            id: "part_single".to_string(),
            path: "part_single.step".to_string(),
            sha256: String::new(),
            role: ModelRole::Part,
            unit_override: None,
            transform: chip_cad::ModelTransform::default(),
        }];
        let mut part_cads = BTreeMap::new();
        let doc = Arc::new(make_box_doc(40.0, 30.0, 15.0));
        part_cads.insert("part_single".to_string(), Arc::clone(&doc));

        let mut history = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut selected_part: Option<PartKey> = None;
        let mut gizmo = PartTransformGizmoState::default();

        let ctx = egui::Context::default();
        let mut baseline_rects: Option<Vec<(String, egui::Rect)>> = None;
        let mut move_btn_center: Option<egui::Pos2> = None;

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
                                cad_doc: Some(&doc),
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
                                    nesting_ui: None,
                                }),
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let (entries, texts) = collect_text_rects_and_strings(&out.shapes);
            const BANNED: &[char] = &['☑', '☐', '▾', '▸', '↳', '✓', '✕', '⚠', '●', '○', '◆'];
            for t in &texts {
                for ch in BANNED {
                    assert!(
                        !t.contains(*ch),
                        "Banned Unicode glyph {ch:?} found in single-model Setup Inspector: {t:?}"
                    );
                }
            }
            if let Some((_, r)) = entries.iter().find(|(s, _)| s == "Move (G)") {
                move_btn_center = Some(r.center());
            }
            if frame == 2 {
                baseline_rects = Some(entries);
            } else if frame > 2
                && let Some(base) = &baseline_rects
            {
                assert_eq!(base.len(), entries.len());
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

        let Some(btn_pos) = move_btn_center else {
            panic!("Move (G) button must render on single-model setup");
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
                                cad_doc: Some(&doc),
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
                                    nesting_ui: None,
                                }),
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
        }
        assert!(gizmo.enabled, "Clicking Move (G) must enable the 3D gizmo");
        assert_eq!(gizmo.mode, PartGizmoMode::Translate);
        assert_eq!(
            selected_part,
            Some(PartKey::whole_model("part_single")),
            "Enabling 3D gizmo on single-model setup must auto-select the sole part"
        );
    }

    #[test]
    fn p46_m3_multi_model_grid_arrange_and_align_with_atomic_undo() {
        let mut project = ProjectDocument::new("MultiModelGridAlign");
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
            ModelEntry {
                id: "part_c".to_string(),
                path: "part_c.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
        ];
        let mut part_cads = BTreeMap::new();
        let doc_a = Arc::new(make_box_doc(60.0, 30.0, 15.0));
        let doc_b = Arc::new(make_box_doc(60.0, 30.0, 25.0));
        let doc_c = Arc::new(make_box_doc(60.0, 30.0, 10.0));
        part_cads.insert("part_a".to_string(), Arc::clone(&doc_a));
        part_cads.insert("part_b".to_string(), Arc::clone(&doc_b));
        part_cads.insert("part_c".to_string(), Arc::clone(&doc_c));

        let mut history = UndoHistory::default();
        let mut tab = SetupTab::Wcs;
        let mut pick_mode = ViewportPickMode::InspectEntity;
        let mut selected_part = Some(PartKey::whole_model("part_a"));
        let mut gizmo = PartTransformGizmoState::default();
        let ctx = egui::Context::default();

        let mut click_label = |label: &str,
                               project: &mut ProjectDocument,
                               history: &mut UndoHistory,
                               selected_part: &mut Option<PartKey>,
                               gizmo: &mut PartTransformGizmoState| {
            let mut target_pos = None;
            let mut run_frame = |events: Vec<egui::Event>| {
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
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            let _ = show_setup_inspector(
                                ui,
                                SetupInspectorCtx {
                                    project,
                                    setup_idx: 0,
                                    history,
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
                                        selected_setup_part: selected_part,
                                        part_gizmo: gizmo,
                                        nesting_ui: None,
                                    }),
                                },
                            );
                        });
                    },
                );
                out.textures_delta.clear();
                collect_text_rects_and_strings(&out.shapes).0
            };
            let entries = run_frame(Vec::new());
            if let Some((_, r)) = entries.iter().find(|(s, _)| s == label) {
                target_pos = Some(r.center());
            }
            let pos = target_pos.unwrap_or_else(|| panic!("Missing button {label:?}"));
            for pressed in [true, false] {
                let _ = run_frame(vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ]);
            }
        };

        // Switch to 2D Grid (default max_row_width = 150 mm -> 40 + 10 + 40 = 90 fits 2 per row; 3rd wraps to +Y)
        click_label(
            "2D Grid",
            &mut project,
            &mut history,
            &mut selected_part,
            &mut gizmo,
        );
        click_label(
            "Arrange Parts in XY",
            &mut project,
            &mut history,
            &mut selected_part,
            &mut gizmo,
        );
        assert_eq!(project.setups[0].part_placements.len(), 3);
        let pc = &project.setups[0].part_placements[2];
        assert!(
            pc.transform.translate_mm[1] > 35.0,
            "3rd part should wrap to +Y row in 2D Grid, got {:?}",
            pc.transform.translate_mm
        );
        assert!(history.can_undo());

        // Align Tops to part_a (height = 15.0)
        click_label(
            "Tops",
            &mut project,
            &mut history,
            &mut selected_part,
            &mut gizmo,
        );
        let pb_after = &project.setups[0].part_placements[1];
        assert!(
            (pb_after.transform.translate_mm[2] - (-10.0)).abs() < 1e-6,
            "part_b (h=25) aligned to part_a (top=15) should shift Z by -10, got {:?}",
            pb_after.transform.translate_mm
        );

        // Switch to +Y Col and arrange
        click_label(
            "+Y Col",
            &mut project,
            &mut history,
            &mut selected_part,
            &mut gizmo,
        );
        click_label(
            "Arrange Parts in XY",
            &mut project,
            &mut history,
            &mut selected_part,
            &mut gizmo,
        );
        let pa_y = &project.setups[0].part_placements[0];
        let pb_y = &project.setups[0].part_placements[1];
        let pc_y = &project.setups[0].part_placements[2];
        assert!(
            pb_y.transform.translate_mm[1] > pa_y.transform.translate_mm[1] + 25.0
                && pc_y.transform.translate_mm[1] > pb_y.transform.translate_mm[1] + 25.0,
            "parts should stack along +Y in +Y Col mode, got {:?}, {:?}, {:?}",
            pa_y.transform.translate_mm,
            pb_y.transform.translate_mm,
            pc_y.transform.translate_mm
        );
    }

    #[test]
    fn small_parts_2d_grid_auto_wraps_into_multiple_rows() {
        let mut setup = Setup::new("setup_1", "Setup 1", chip_cam::WorkOffsetSlot::G54);
        let part_models = vec![
            ModelEntry {
                id: "s1".to_string(),
                path: "s1.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
            ModelEntry {
                id: "s2".to_string(),
                path: "s2.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
            ModelEntry {
                id: "s3".to_string(),
                path: "s3.step".to_string(),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            },
        ];
        let mut part_cads = BTreeMap::new();
        for id in ["s1", "s2", "s3"] {
            part_cads.insert(id.to_string(), Arc::new(make_box_doc(30.0, 20.0, 10.0)));
        }
        setup.part_placements = effective_placements_for_setup(&setup, &part_models, &part_cads);

        let auto_w = compute_auto_grid_row_width_mm(&setup, &part_models, &part_cads, 10.0);
        // 3 parts of width 30, gap 10 -> cols = 2 -> row_w = 30 + 10 + 30 + 0.05 = 70.05 (< 150!)
        assert!(
            (auto_w - 70.05).abs() < 1e-6,
            "expected auto_w = 70.05, got {auto_w}"
        );
    }

    #[test]
    fn sub_mm_micro_parts_auto_grid_row_width_wraps_cleanly() {
        let mut setup = Setup::new("setup_1", "Setup 1", chip_cam::WorkOffsetSlot::G54);
        let part_models: Vec<ModelEntry> = ["u1", "u2", "u3"]
            .into_iter()
            .map(|id| ModelEntry {
                id: id.to_string(),
                path: format!("{id}.step"),
                sha256: String::new(),
                role: ModelRole::Part,
                unit_override: None,
                transform: chip_cad::ModelTransform::default(),
            })
            .collect();
        let mut part_cads = BTreeMap::new();
        for id in ["u1", "u2", "u3"] {
            part_cads.insert(id.to_string(), Arc::new(make_box_doc(0.2, 0.2, 0.1)));
        }
        setup.part_placements = effective_placements_for_setup(&setup, &part_models, &part_cads);

        let auto_w = compute_auto_grid_row_width_mm(&setup, &part_models, &part_cads, 0.05);
        // 3 sub-mm parts of width 0.2, gap 0.05 -> cols = 2 -> row_w = 0.2 + 0.05 + 0.2 + 0.05 = 0.50 (< 1.0!)
        assert!(
            (auto_w - 0.50).abs() < 1e-6,
            "expected sub-mm auto_w = 0.50, got {auto_w}"
        );

        let mut proj = ProjectDocument::new("micro-grid");
        proj.models = part_models;
        proj.setups = vec![setup];
        let owned_cads: BTreeMap<String, CadDocument> = part_cads
            .iter()
            .map(|(k, v)| (k.clone(), (**v).clone()))
            .collect();
        let Ok(report) = chip_project::arrange_setup_parts(
            &mut proj,
            0,
            &owned_cads,
            &ArrangePartsOptions::grid_xy(0.05, auto_w, ZGroundMode::Zero),
        ) else {
            panic!("sub-mm grid_xy arrange must succeed");
        };
        assert_eq!(
            report.row_count, 2,
            "sub-mm micro-parts must wrap into 2 rows instead of clamping row width to 1.0 mm"
        );
    }

    #[test]
    fn gizmo_toolbar_fits_within_narrow_inspector_panel_without_clipping_and_is_stable() {
        let ctx = egui::Context::default();
        let panel_width = 320.0_f32;
        let mut gizmo = PartTransformGizmoState {
            enabled: true,
            mode: PartGizmoMode::Translate,
            snap_enabled: true,
            ..Default::default()
        };

        let mut frame_rects: Vec<Vec<(String, egui::Rect)>> = Vec::new();
        let mut panel_rect = egui::Rect::NOTHING;

        for frame_idx in 0..10 {
            let mut rects_this_frame = Vec::new();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(panel_width, 400.0),
                    )),
                    time: Some(frame_idx as f64 * 0.016),
                    ..Default::default()
                },
                |ui| {
                    let resp = egui::CentralPanel::default().show(ui, |ui| {
                        render_part_gizmo_toolbar(
                            ui,
                            0,
                            &mut gizmo,
                            DisplayUnit::Millimeter,
                            || {},
                        );
                    });
                    panel_rect = resp.response.rect;
                },
            );
            out.textures_delta.clear();
            for clipped in &out.shapes {
                if let egui::epaint::Shape::Text(t) = &clipped.shape {
                    let text = t.galley.text().to_string();
                    let rect = t.galley.rect.translate(t.pos.to_vec2());
                    rects_this_frame.push((text, rect));
                }
            }
            for (label, rect) in &rects_this_frame {
                assert!(
                    rect.max.x <= panel_rect.max.x + 0.5,
                    "control '{label}' clipped right edge on frame {frame_idx}: rect.max.x={} > panel_rect.max.x={}",
                    rect.max.x,
                    panel_rect.max.x
                );
            }
            assert!(
                rects_this_frame.iter().any(|(s, _)| s == "Snap"),
                "Snap control must render inside panel"
            );
            frame_rects.push(rects_this_frame);
        }

        // Verify 10-frame layout stability (<= 1.0 px drift after first frame)
        let baseline = &frame_rects[1];
        for (f_idx, rects) in frame_rects.iter().enumerate().skip(2) {
            assert_eq!(
                rects.len(),
                baseline.len(),
                "frame {f_idx} label count changed"
            );
            for ((l0, r0), (l1, r1)) in baseline.iter().zip(rects.iter()) {
                assert_eq!(l0, l1);
                let dx = (r0.min.x - r1.min.x).abs();
                let dy = (r0.min.y - r1.min.y).abs();
                assert!(
                    dx <= 1.0 && dy <= 1.0,
                    "control '{l0}' drifted by ({dx}, {dy}) px on frame {f_idx}"
                );
            }
        }
    }
}
