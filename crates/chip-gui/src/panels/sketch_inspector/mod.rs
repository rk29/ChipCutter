//! Parametric 2D Sketch & Entity Inspector (`11-sketches-vectors.md`):
//! - Anchoring (`SetupXy` vs. associative `PlanarFace`), `Look At Sketch` camera button, and 2D Snap Grid controls;
//! - Interactive viewport draw tool toggles (`Rect`, `Circle`, `Slot`, `Polygon`, `Bolt Circle`, `Text`) + 1-click presets;
//! - Full expression-backed parametric editors for all 7 `SketchEntity` variants + TrueType/Hershey typography controls;
//! - Instant `rebuild_regions()` + Undo/Redo snapshot recording.

pub mod dimension_inspector_card;
mod entity_editors;
mod group_transform_card;

use std::{path::Path, sync::Arc};

use chip_cam::{
    ChamferTraceMode, ContourCompensation, GeometrySelectionItem, OperationKind, StrategyParams,
};
use chip_math::{EvalContext, ParamLength};
use chip_project::{
    CommandError, CommandOutcome, ProjectCommand, ProjectSession, QueryContext, SelectionEditMode,
    SelectionTarget, SketchEntityInsert, resolve_model_path,
};
use chip_sketch::{
    FaceSketchOriginMode, SketchAnchor, SketchEntity, SketchFontSource, SketchPlaneRef,
};

use crate::{
    panels::{SketchAuthorTool, ViewportPickMode},
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, CrudRowAction, InspectorForm, active_pick_banner,
        empty_inspector_notice, inline_banner, inspector_grid, inspector_scroll_area, section_card,
        selectable_crud_row, static_card, viewport_pick_toggle,
    },
};

use self::{
    entity_editors::{EntityEditorCtx, show_selected_entity_card},
    group_transform_card::render_group_transform_card,
};

const SNAP_STEPS: [(&str, Option<f64>); 4] = [
    ("Off", None),
    ("1 mm", Some(1.0)),
    ("5 mm", Some(5.0)),
    ("10 mm", Some(10.0)),
];

const QUICK_OPS: [(&str, OperationKind); 5] = [
    ("+ 2D Contour", OperationKind::Contour2D),
    ("+ 2D Pocket", OperationKind::Pocket2D),
    ("+ Drill Holes", OperationKind::DrillBore),
    ("+ 1-Pass Trace", OperationKind::ChamferTrace),
    ("+ V-Carve", OperationKind::VCarve),
];

const QUICK_SPECS: [(u8, &str, &str, Option<&str>); 6] = [
    (0, "Rect", "Add Sketch Rectangle", None),
    (1, "Circle", "Add Sketch Circle", None),
    (2, "Slot", "Add Sketch Slot", None),
    (3, "Hex", "Add Sketch Hexagon", None),
    (4, "Bolt Circle", "Add Bolt Circle", Some("HOLES")),
    (5, "Text", "Add CAM Text", None),
];

fn quick_op_tip(kind: OperationKind) -> &'static str {
    match kind {
        OperationKind::ChamferTrace => "Create a 1-pass 2D Curve Trace / Engraving operation",
        OperationKind::VCarve => "Create a variable-depth 3D V-Carve / Bevel Inlay operation",
        _ => "Create a new CAM operation from this Sketch selection",
    }
}

/// High-level action requested by [`show_sketch_inspector`].
#[derive(Debug, Clone)]
pub enum SketchInspectorAction {
    LookAtSketch(usize),
    InvalidateFrameCache,
    FocusOperation { setup_idx: usize, op_idx: usize },
}

/// Context passed into [`show_sketch_inspector`].
pub struct SketchInspectorCtx<'a> {
    pub doc_session: &'a mut ProjectSession,
    pub sketch_idx: usize,
    pub active_setup_idx: usize,
    pub selected_entity_idx: &'a mut Option<usize>,
    pub snap_grid_mm: &'a mut Option<f64>,
    pub author_start_xy: &'a mut Option<chip_math::DVec2>,
    pub pick_mode: &'a mut ViewportPickMode,
    pub eval_ctx: &'a EvalContext,
    pub has_cad_model: bool,
    pub project_file: Option<&'a Path>,
}

pub(super) struct SketchUiState<'a> {
    pub(super) ctx: SketchInspectorCtx<'a>,
    pub(super) action: Option<SketchInspectorAction>,
}

impl SketchUiState<'_> {
    /// Executes a D6 sketch command with custom fonts (including any newly selected `CustomFile`
    /// font on an incoming `UpdateSketchEntity` payload) and `project_dir` wired into
    /// [`QueryContext`].
    pub(super) fn execute_sketch_cmd(
        &mut self,
        cmd: ProjectCommand,
    ) -> Result<CommandOutcome, CommandError> {
        let proj_dir = self.ctx.project_file.and_then(Path::parent);
        let mut fonts = self.ctx.doc_session.doc().load_custom_fonts(proj_dir);
        if let ProjectCommand::UpdateSketchEntity {
            entity: Some(ent), ..
        } = &cmd
            && let SketchEntity::Text(txt) = ent.as_ref()
            && let SketchFontSource::CustomFile { path, sha256, .. } = &txt.font
            && !fonts.contains_key(path)
        {
            let disk_path = resolve_model_path(proj_dir, path);
            if let Ok(bytes) = std::fs::read(&disk_path) {
                let arc_buf = Arc::new(bytes);
                fonts.insert(path.clone(), Arc::clone(&arc_buf));
                if !sha256.is_empty() {
                    fonts.insert(sha256.clone(), arc_buf);
                }
            }
        }
        let mut qctx = QueryContext::empty();
        if let Some(dir) = proj_dir {
            qctx = qctx.with_project_dir(dir);
        }
        if !fonts.is_empty() {
            qctx = qctx.with_custom_fonts(&fonts);
        }
        let res = self.ctx.doc_session.execute_with_context(cmd, &qctx);
        if res.is_ok() && self.action.is_none() {
            self.action = Some(SketchInspectorAction::InvalidateFrameCache);
        }
        res
    }
}

/// Renders the parametric **2D Sketch & Entity Inspector** pane.
pub fn show_sketch_inspector(
    ui: &mut egui::Ui,
    ctx: SketchInspectorCtx<'_>,
) -> Option<SketchInspectorAction> {
    show_sketch_inspector_with_report(ui, ctx, None)
}

/// Renders the parametric **2D Sketch & Entity Inspector** pane together with the Tool B4
/// [`chip_sketch::SketchInspectionReport`] card queried via `ProjectQuery::InspectSketch`.
pub fn show_sketch_inspector_with_report(
    ui: &mut egui::Ui,
    ctx: SketchInspectorCtx<'_>,
    sketch_inspection: Option<&Result<chip_sketch::SketchInspectionReport, String>>,
) -> Option<SketchInspectorAction> {
    if ctx.sketch_idx >= ctx.doc_session.doc().sketches.len() {
        empty_inspector_notice(ui, "No Sketch Layer selected.");
        return None;
    }

    let mut st = SketchUiState { ctx, action: None };
    let idx = st.ctx.sketch_idx;

    static_card(ui, None, |ui| {
        ui.horizontal(|ui| {
            ui.strong("2D Sketch Layer");
            let mut vis = st.ctx.doc_session.doc().sketches[idx].visible;
            if ui.checkbox(&mut vis, "Visible").changed() {
                let _ = st.execute_sketch_cmd(ProjectCommand::UpdateSketchMetadata {
                    sketch_idx: idx,
                    name: None,
                    visible: Some(vis),
                    cut_depth_default: None,
                    anchor: None,
                    undo_label: Some("Toggle Sketch Visibility".to_string()),
                    undo_coalesce_key: None,
                });
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let tip = "Align orthographic camera perpendicular to this Sketch plane";
                if ui
                    .small_button("Look At Sketch")
                    .on_hover_text(tip)
                    .clicked()
                {
                    st.action = Some(SketchInspectorAction::LookAtSketch(idx));
                }
            });
        });
    });

    let display_unit = st.ctx.doc_session.doc().display_units;
    inspector_scroll_area(ui, ("sketch_inspector_scroll", idx), |ui| {
        render_sketch_scroll_body(ui, &mut st);
        dimension_inspector_card::show_sketch_dimension_inspector_card(
            ui,
            idx,
            sketch_inspection,
            display_unit,
            true,
        );
    });

    st.action
}

fn render_sketch_scroll_body(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let idx = st.ctx.sketch_idx;
    active_pick_banner(ui, st.ctx.pick_mode, |m| is_sketch_pick_mode(*m, idx));

    let c1 = ("sk_anc", idx);
    let t1 = "Sketch Anchor & Snap Grid";
    section_card(ui, c1, t1, true, |ui| render_anchor_card(ui, st));
    let c_grp = ("sk_grp_xform", idx);
    let t_grp = "Layer / Group Transform";
    section_card(ui, c_grp, t_grp, false, |ui| {
        render_group_transform_card(ui, st);
    });
    let c2 = ("sk_auth", idx);
    let t2 = "Interactive Authoring Tools";
    section_card(ui, c2, t2, true, |ui| render_authoring_card(ui, st));

    let ent_len = st.ctx.doc_session.doc().sketches[idx].entities.len();
    if st.ctx.selected_entity_idx.is_some_and(|s| s >= ent_len) {
        *st.ctx.selected_entity_idx = ent_len.checked_sub(1);
    } else if st.ctx.selected_entity_idx.is_none() && ent_len > 0 {
        *st.ctx.selected_entity_idx = Some(0);
    }

    let c3 = ("sk_ents", idx);
    let hdr = format!("Entities & Regions ({ent_len})");
    section_card(ui, c3, &hdr, true, |ui| render_entities_card(ui, st));

    if let Some(ei) = *st.ctx.selected_entity_idx
        && let Some(orig) = st
            .ctx
            .doc_session
            .doc()
            .sketches
            .get(idx)
            .and_then(|s| s.entities.get(ei))
            .cloned()
    {
        let mut draft = orig.clone();
        let (eval_ctx, project_file) = (st.ctx.eval_ctx, st.ctx.project_file);
        let ed = EntityEditorCtx {
            sketch_idx: idx,
            entity_idx: ei,
            entry: &mut draft,
            eval_ctx,
            project_file,
        };
        if let Some((lbl, coal)) = show_selected_entity_card(ui, ed) {
            let id = (draft.id != orig.id).then_some(draft.id);
            let name = (draft.name != orig.name).then_some(draft.name);
            let sub_layer = (draft.sub_layer != orig.sub_layer).then_some(draft.sub_layer);
            let is_construction =
                (draft.is_construction != orig.is_construction).then_some(draft.is_construction);
            let entity = (draft.entity != orig.entity).then(|| Box::new(draft.entity));
            if id.is_some()
                || name.is_some()
                || sub_layer.is_some()
                || is_construction.is_some()
                || entity.is_some()
            {
                let _ = st.execute_sketch_cmd(ProjectCommand::UpdateSketchEntity {
                    sketch_idx: idx,
                    entity_idx: ei,
                    id,
                    name,
                    sub_layer,
                    is_construction,
                    entity,
                    undo_label: Some(lbl.to_string()),
                    undo_coalesce_key: coal,
                });
            }
        }
    }
}

fn render_anchor_card(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let idx = st.ctx.sketch_idx;
    let mut name_update: Option<String> = None;
    let mut anchor_update: Option<(SketchAnchor, &'static str, Option<String>)> = None;
    let mut switch_to_setup_xy: Option<String> = None;

    let orig_name = st.ctx.doc_session.doc().sketches[idx].name.clone();
    let mut name_buf = orig_name.clone();
    let mut anchor_draft = st.ctx.doc_session.doc().sketches[idx].anchor.clone();
    let setups_list: Vec<(String, String)> = st
        .ctx
        .doc_session
        .doc()
        .setups
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                format!("{} [{}]", s.name, s.wcs_slot.short_code()),
            )
        })
        .collect();

    inspector_grid(ui, ("sk_anchor_grid", idx), |ui| {
        let mut f = InspectorForm::new(ui, ("sk_anchor_form", idx), st.ctx.eval_ctx);
        if f.set_tip("Display label in the CAM Browser")
            .row("Sketch Name", |ui| {
                ui.add(egui::TextEdit::singleline(&mut name_buf).desired_width(COMBO_COL_WIDTH))
                    .on_hover_text("Display label for this 2D sketch layer in the CAM Browser")
                    .changed()
                    && name_buf != orig_name
            })
        {
            name_update = Some(name_buf);
        }

        if let Some((lbl, coal)) = render_anchor_variant_rows(
            &mut f,
            idx,
            st.ctx.has_cad_model,
            st.ctx.pick_mode,
            &setups_list,
            &mut anchor_draft,
            &mut switch_to_setup_xy,
        ) {
            anchor_update = Some((anchor_draft.clone(), lbl, coal));
        }

        f.set_tip("Cursor grid step during viewport drawing")
            .row("2D Snap Grid", |ui| {
                let snap = &mut *st.ctx.snap_grid_mm;
                for (lbl, val) in SNAP_STEPS {
                    if ui
                        .selectable_label(*snap == val, lbl)
                        .on_hover_text(format!("Set 2D viewport drawing grid snap to {lbl}"))
                        .clicked()
                    {
                        *snap = val;
                    }
                }
            });
    });

    if let Some(new_name) = name_update {
        let _ = st.execute_sketch_cmd(ProjectCommand::UpdateSketchMetadata {
            sketch_idx: idx,
            name: Some(new_name),
            visible: None,
            cut_depth_default: None,
            anchor: None,
            undo_label: Some("Rename Sketch".to_string()),
            undo_coalesce_key: Some(format!("sk_name_{idx}")),
        });
    }
    if let Some(sid) = switch_to_setup_xy {
        anchor_update = Some((
            SketchAnchor::SetupXy {
                setup_id: sid,
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            },
            "Switch Sketch to Setup XY",
            None,
        ));
    }
    if let Some((new_anchor, lbl, coal)) = anchor_update {
        let _ = st.execute_sketch_cmd(ProjectCommand::UpdateSketchMetadata {
            sketch_idx: idx,
            name: None,
            visible: None,
            cut_depth_default: None,
            anchor: Some(new_anchor),
            undo_label: Some(lbl.to_string()),
            undo_coalesce_key: coal,
        });
    }
}

fn render_anchor_variant_rows(
    f: &mut InspectorForm<'_>,
    sketch_idx: usize,
    has_cad: bool,
    pick_mode: &mut ViewportPickMode,
    setups_list: &[(String, String)],
    anchor: &mut SketchAnchor,
    switch_to_setup_xy: &mut Option<String>,
) -> Option<(&'static str, Option<String>)> {
    let mut edited: Option<(&'static str, Option<String>)> = None;
    let rebind = ViewportPickMode::RebindSketchHostFace { sketch_idx };
    let z_undo = || {
        Some((
            "Edit Sketch Z Offset",
            Some(format!("sk_zoff_{sketch_idx}")),
        ))
    };

    if setups_list.len() > 1 {
        let cur_setup_id = anchor.setup_id().to_string();
        let cur_label = setups_list
            .iter()
            .find(|(id, _)| id == &cur_setup_id)
            .map_or(cur_setup_id.as_str(), |(_, lbl)| lbl.as_str());
        let mut chosen_setup_id = cur_setup_id.clone();
        f.set_tip(
            "Reassign this 2D Sketch layer to another clamping Setup's WCS frame & variable scope",
        )
        .row("Setup", |ui| {
            egui::ComboBox::from_id_salt(("sk_setup_reassign", sketch_idx))
                .width(COMBO_COL_WIDTH)
                .truncate()
                .selected_text(cur_label)
                .show_ui(ui, |ui| {
                    for (sid, slbl) in setups_list {
                        ui.selectable_value(&mut chosen_setup_id, sid.clone(), slbl)
                            .on_hover_text(format!("Anchor this 2D Sketch to {slbl}"));
                    }
                })
                .response
                .on_hover_text("Choose which Setup WCS frame hosts this 2D Sketch");
        });
        if chosen_setup_id != cur_setup_id {
            anchor.set_setup_id(chosen_setup_id);
            edited = Some(("Reassign Sketch Setup", None));
        }
    }

    match anchor {
        SketchAnchor::SetupXy {
            plane_ref,
            z_offset,
            ..
        } => {
            if f.set_tip("Reference Z plane within the Setup for this 2D sketch")
                .combo(
                    "Anchor Plane",
                    plane_ref,
                    &SketchPlaneRef::ALL,
                    SketchPlaneRef::label,
                    "Change Sketch Plane",
                )
            {
                edited = Some(("Change Sketch Plane", None));
            }
            if f.set_tip("Signed normal offset from host plane").len(
                "Z Offset",
                z_offset,
                "Edit Sketch Z Offset",
            ) {
                edited = z_undo();
            }
            if has_cad {
                f.set_tip("Click a planar STEP face to anchor")
                    .row("3D Host Face", |ui| {
                        viewport_pick_toggle(
                            ui,
                            pick_mode,
                            rebind,
                            "Attach to 3D Face…",
                            "Picking Host Face…",
                            "Click a planar 3D CAD face in the viewport to anchor this sketch onto it",
                        );
                    });
            }
        }
        SketchAnchor::PlanarFace {
            setup_id,
            face_binding,
            origin_mode,
            x_axis_clock_deg,
            z_offset,
        } => {
            f.set_tip("Associative planar B-Rep face")
                .row("Host 3D Face", |ui| {
                    ui.strong(format!("Face #{}", face_binding.last_face_index));
                    if has_cad {
                        viewport_pick_toggle(
                            ui,
                            pick_mode,
                            rebind,
                            "Re-Pick…",
                            "Picking Face…",
                            "Select a different planar 3D face to host this sketch",
                        );
                    }
                    if ui
                        .small_button("Use Setup XY")
                        .on_hover_text(
                            "Detach from the 3D face and anchor this sketch to the Setup XY plane",
                        )
                        .clicked()
                    {
                        *switch_to_setup_xy = Some(setup_id.clone());
                    }
                });
            if f.set_tip("2D (0, 0) coordinate datum on the host 3D face")
                .combo(
                    "Face Origin",
                    origin_mode,
                    &FaceSketchOriginMode::ALL,
                    FaceSketchOriginMode::label,
                    "Change Face Sketch Origin",
                )
            {
                edited = Some(("Change Face Sketch Origin", None));
            }
            if f.set_tip("Rotate the sketch +X axis in-plane around the host face normal (degrees)")
                .angle_deg(
                    "+X Clocking",
                    x_axis_clock_deg,
                    -180.0,
                    180.0,
                    1.0,
                    "Clock Face Sketch +X",
                )
            {
                edited = Some(("Clock Face Sketch +X", Some(format!("sk_clk_{sketch_idx}"))));
            }
            if f.set_tip("Signed normal offset from host plane").len(
                "Z Offset",
                z_offset,
                "Edit Sketch Z Offset",
            ) {
                edited = z_undo();
            }
        }
    }
    edited
}

fn render_authoring_card(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let sketch_idx = st.ctx.sketch_idx;
    let tok = ThemeTokens::from_ui(ui);

    ui.colored_label(tok.text_secondary, "Draw in Viewport (2D Snap Enabled):");
    ui.horizontal_wrapped(|ui| {
        for tool in SketchAuthorTool::ALL {
            let target = ViewportPickMode::SketchAuthor { sketch_idx, tool };
            let lbl = format!("+ {}", tool.short_label());
            if viewport_pick_toggle(ui, st.ctx.pick_mode, target, &lbl, &lbl, tool.tooltip()) {
                *st.ctx.author_start_xy = None;
            }
        }
    });

    ui.add_space(4.0);
    ui.colored_label(tok.text_secondary, "Quick Insert at (0, 0):");
    let mut clicked_preset: Option<(u8, &'static str, Option<&'static str>)> = None;
    ui.horizontal_wrapped(|ui| {
        for (spec, btn_lbl, undo_lbl, sub_layer) in QUICK_SPECS {
            if ui
                .small_button(btn_lbl)
                .on_hover_text(format!(
                    "Insert a default {btn_lbl} entity centered at (0, 0)"
                ))
                .clicked()
            {
                clicked_preset = Some((spec, undo_lbl, sub_layer));
            }
        }
    });
    if let Some((spec, undo_lbl, sub_layer)) = clicked_preset
        && let Ok(CommandOutcome::SketchEntityAdded { entity_idx, .. }) =
            st.execute_sketch_cmd(ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity: SketchEntityInsert::Preset {
                    spec,
                    sub_layer: sub_layer.map(str::to_string),
                },
                undo_label: Some(undo_lbl.to_string()),
            })
    {
        *st.ctx.selected_entity_idx = Some(entity_idx);
    }
}

fn render_entities_card(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let idx = st.ctx.sketch_idx;
    let tok = ThemeTokens::from_ui(ui);
    let u = st.ctx.doc_session.doc().display_units;

    if st.ctx.doc_session.doc().sketches[idx].entities.is_empty() {
        inline_banner(
            ui,
            BannerKind::Info,
            "Click a Draw tool or Quick Insert button above to add 2D primitives or CAM text.",
        );
    } else {
        render_entity_scroll_list(ui, st);
    }

    ui.add_space(4.0);
    {
        let sk = &st.ctx.doc_session.doc().sketches[idx];
        let sz = sk.exact_aabb().size();
        let islands: usize = sk.regions.iter().map(|r| r.islands_cw.len()).sum();
        let (sx, sy, nr) = (
            u.format_length(sz.x),
            u.format_length(sz.y),
            sk.regions.len(),
        );
        inline_banner(
            ui,
            BannerKind::Info,
            format!("Bounds: {sx} × {sy}  ·  {nr} region(s) ({islands} island(s))"),
        );
        if !sk.diagnostics.is_empty() {
            ui.add_space(3.0);
            let joined = sk
                .diagnostics
                .iter()
                .map(|d| format!("• {}", d.message))
                .collect::<Vec<_>>()
                .join("\n");
            inline_banner(ui, BannerKind::Warn, joined);
        }
    }

    ui.add_space(5.0);
    ui.colored_label(tok.text_secondary, "1-Click CAM Operation from Sketch:");
    ui.horizontal_wrapped(|ui| {
        for (lbl, kind) in QUICK_OPS {
            if ui
                .small_button(lbl)
                .on_hover_text(quick_op_tip(kind))
                .clicked()
            {
                st.action = create_quick_sketch_op(&mut st.ctx, kind);
            }
        }
    });
}

fn render_entity_scroll_list(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let idx = st.ctx.sketch_idx;
    let (mut remove_idx, mut dup_idx) = (None, None);

    egui::ScrollArea::vertical()
        .id_salt(("sk_ent_scroll", idx))
        .max_height(155.0)
        .show(ui, |ui| {
            for (ei, entry) in st.ctx.doc_session.doc().sketches[idx]
                .entities
                .iter()
                .enumerate()
            {
                let tag = if entry.is_construction { "[C] " } else { "" };
                let lbl = format!("{tag}[{}] {}", entry.entity.kind_label(), entry.name);
                match selectable_crud_row(
                    ui,
                    *st.ctx.selected_entity_idx == Some(ei),
                    &lbl,
                    None,
                    true,
                ) {
                    CrudRowAction::Select => *st.ctx.selected_entity_idx = Some(ei),
                    CrudRowAction::Duplicate => dup_idx = Some(ei),
                    CrudRowAction::Delete => remove_idx = Some(ei),
                    CrudRowAction::None | CrudRowAction::ToggledEnabled => {}
                }
            }
        });

    if let Some(di) = dup_idx
        && let Ok(CommandOutcome::SketchEntityDuplicated { new_idx, .. }) =
            st.execute_sketch_cmd(ProjectCommand::DuplicateSketchEntity {
                sketch_idx: idx,
                entity_idx: di,
            })
    {
        *st.ctx.selected_entity_idx = Some(new_idx);
    }
    if let Some(ri) = remove_idx
        && let Ok(CommandOutcome::SketchEntityRemoved {
            remaining_entities, ..
        }) = st.execute_sketch_cmd(ProjectCommand::RemoveSketchEntity {
            sketch_idx: idx,
            entity_idx: ri,
        })
    {
        *st.ctx.selected_entity_idx = remaining_entities.checked_sub(1);
    }
}

fn is_sketch_pick_mode(mode: ViewportPickMode, sketch_idx: usize) -> bool {
    matches!(
        mode,
        ViewportPickMode::RebindSketchHostFace { sketch_idx: s }
            | ViewportPickMode::SketchAuthor { sketch_idx: s, .. }
            if s == sketch_idx
    )
}

fn create_quick_sketch_op(
    ctx: &mut SketchInspectorCtx<'_>,
    kind: OperationKind,
) -> Option<SketchInspectorAction> {
    let (s_idx, sk_idx) = (ctx.active_setup_idx, ctx.sketch_idx);
    let (sketch_id, sk_name, sel_item, op_label) = {
        let doc = ctx.doc_session.doc();
        let setup = doc.setups.get(s_idx)?;
        let sk = doc.sketches.get(sk_idx)?;
        let sketch_id = sk.id.clone();
        let sk_name = sk.name.clone();
        let sel_item = if let Some(ei) = *ctx.selected_entity_idx
            && let Some(ent) = sk.entities.get(ei)
        {
            GeometrySelectionItem::SketchEntity {
                sketch_id: sketch_id.clone(),
                entity_id: ent.id.clone(),
                reverse: false,
                side_flip: false,
            }
        } else {
            GeometrySelectionItem::SketchLayerAll {
                sketch_id: sketch_id.clone(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            }
        };
        let n = setup.operations.len() + 1;
        let op_label = match kind {
            OperationKind::ChamferTrace => format!("2D Trace {n} ({sk_name})"),
            _ => format!("{} {n} ({sk_name})", kind.default_name()),
        };
        (sketch_id, sk_name, sel_item, op_label)
    };
    let _ = (sketch_id, sk_name);

    let Ok(CommandOutcome::OperationAdded { op_idx, .. }) =
        ctx.doc_session.execute(ProjectCommand::AddOperation {
            setup_idx: s_idx,
            kind,
            adaptive_2d: false,
            name: Some(op_label),
            tool_library: None,
            explicit_id: None,
            tool_id: None,
        })
    else {
        return None;
    };

    if kind == OperationKind::ChamferTrace {
        if let Some(mut op) = ctx
            .doc_session
            .doc()
            .setups
            .get(s_idx)
            .and_then(|s| s.operations.get(op_idx))
            .cloned()
        {
            op.selections.push(sel_item);
            if let StrategyParams::ChamferTrace(p) = op.strategy_mut() {
                p.mode = ChamferTraceMode::CurveTrace;
                p.trace_compensation = ContourCompensation::CenterOff;
                p.trace_axial_offset = ParamLength::from_mm(0.3);
            }
            let _ = ctx
                .doc_session
                .execute(ProjectCommand::UpdateOperationConfig {
                    setup_idx: s_idx,
                    op_idx,
                    operation: Box::new(op),
                    undo_label: Some("Configure 2D Trace from Sketch".to_string()),
                    embed_tools: Vec::new(),
                });
        }
    } else {
        let _ = ctx
            .doc_session
            .execute(ProjectCommand::SetOperationSelections {
                setup_idx: s_idx,
                op_idx,
                target: SelectionTarget::Machining,
                mode: SelectionEditMode::Replace,
                items: vec![sel_item],
            });
    }

    Some(SketchInspectorAction::FocusOperation {
        setup_idx: s_idx,
        op_idx,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{
        GeometrySelectionItem, Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot,
    };
    use chip_math::{DisplayUnit, EvalContext, ParamLength};
    use chip_project::{ProjectDocument, ProjectSession};
    use chip_sketch::{
        SketchAnchor, SketchEntity, SketchEntityEntry, SketchFontSource, SketchLayer,
        SketchPlaneRef, SketchTextSpec,
    };

    use super::{SketchInspectorCtx, show_sketch_inspector};
    use crate::panels::ViewportPickMode;

    fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            visit(&cs.shape, out);
        }
    }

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
    fn sketch_inspector_reassigns_setup_and_exposes_text_arc_fit_and_face_index() {
        let mut project = ProjectDocument::new("Sketch Inspector Test");
        project.setups.push(Setup::new(
            "setup_2",
            "Setup 2 — Flip Op",
            WorkOffsetSlot::G55,
        ));

        let mut op = Operation::new("op_1", "Engrave", OperationKind::VCarve);
        op.runtime_status = OperationStatus::Clean;
        op.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_1".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        project.setups[0].operations.push(op);

        let mut sk = SketchLayer {
            id: "sk_1".to_string(),
            name: "Logo Sketch".to_string(),
            visible: true,
            anchor: SketchAnchor::SetupXy {
                setup_id: "setup_1".to_string(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            },
            source_asset: None,
            cut_depth_default: ParamLength::from_mm(3.0),
            entities: vec![SketchEntityEntry {
                id: "txt_1".to_string(),
                name: "Label Text".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::Text(SketchTextSpec {
                    font: SketchFontSource::CustomFile {
                        path: "fonts/custom_collection.ttc".to_string(),
                        sha256: String::new(),
                        face_index: 2,
                    },
                    arc_fit_tolerance_mm: 0.02,
                    ..SketchTextSpec::default()
                }),
            }],
            regions: Vec::new(),
            diagnostics: Vec::new(),
        };
        sk.rebuild_regions(None);
        project.sketches.push(sk);

        let ctx = egui::Context::default();
        let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
        let mut session = ProjectSession::new(project);
        let mut sel_ent = Some(0);
        let mut snap = Some(1.0);
        let mut author_start = None;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let mut run_frame = |events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 1500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_sketch_inspector(
                            ui,
                            SketchInspectorCtx {
                                doc_session: &mut session,
                                sketch_idx: 0,
                                active_setup_idx: 0,
                                selected_entity_idx: &mut sel_ent,
                                snap_grid_mm: &mut snap,
                                author_start_xy: &mut author_start,
                                pick_mode: &mut pick_mode,
                                eval_ctx: &eval_ctx,
                                has_cad_model: false,
                                project_file: None,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            out
        };

        let out1 = run_frame(vec![]);
        let mut texts = Vec::new();
        collect_texts(&out1.shapes, &mut texts);
        assert!(
            texts.iter().any(|t| t.contains("Font Face Index")),
            "expected Font Face Index control for CustomFile font, got: {texts:?}"
        );
        assert!(
            texts.iter().any(|t| t.contains("Arc-Fit Tolerance")),
            "expected Arc-Fit Tolerance control for outline text, got: {texts:?}"
        );

        // Open Setup reassignment ComboBox ("Setup 1 — Top Op [G54]") and pick Setup 2
        let setup_cb_pt = out1
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Setup 1"))
            .expect("Setup reassignment combo must render when project.setups.len() > 1");
        let _ = run_frame(click(setup_cb_pt));
        let out2 = run_frame(vec![]);
        let setup2_pt = out2
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Setup 2"))
            .expect("Setup 2 must appear in reassignment dropdown");
        let _ = run_frame(click(setup2_pt));

        assert_eq!(session.doc().sketches[0].anchor.setup_id(), "setup_2");
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty,
            "sketch-dependent operation must be marked Dirty after Setup reassignment"
        );
        assert_eq!(session.undo().as_deref(), Some("Reassign Sketch Setup"));
        assert_eq!(session.doc().sketches[0].anchor.setup_id(), "setup_1");
    }

    #[test]
    fn sketch_inspector_group_transform_center_at_origin_marks_dirty_and_undoes_atomically() {
        let mut project = ProjectDocument::new("Group Transform Test");
        let mut op = Operation::new("op_1", "Contour", OperationKind::Contour2D);
        op.runtime_status = OperationStatus::Clean;
        op.selections.push(GeometrySelectionItem::SketchLayerAll {
            sketch_id: "sk_1".to_string(),
            sub_layer: None,
            reverse: false,
            side_flip: false,
        });
        project.setups[0].operations.push(op);

        let mut sk = SketchLayer {
            id: "sk_1".to_string(),
            name: "Imported Group".to_string(),
            visible: true,
            anchor: SketchAnchor::SetupXy {
                setup_id: "setup_1".to_string(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            },
            source_asset: None,
            cut_depth_default: ParamLength::from_mm(3.0),
            entities: vec![
                SketchEntityEntry {
                    id: "c_1".to_string(),
                    name: "Outer Circle".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(40.0),
                        ParamLength::from_mm(20.0),
                        ParamLength::from_mm(30.0),
                    ),
                },
                SketchEntityEntry {
                    id: "c_2".to_string(),
                    name: "Hole".to_string(),
                    sub_layer: None,
                    is_construction: false,
                    entity: SketchEntity::new_circle(
                        ParamLength::from_mm(65.0),
                        ParamLength::from_mm(20.0),
                        ParamLength::from_mm(10.0),
                    ),
                },
            ],
            regions: Vec::new(),
            diagnostics: Vec::new(),
        };
        sk.rebuild_regions(None);
        let orig_center = sk.bounding_box_2d().unwrap().center();
        assert!(orig_center.x > 30.0);
        project.sketches.push(sk);

        let ctx = egui::Context::default();
        let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
        let mut session = ProjectSession::new(project);
        let mut sel_ent = Some(0);
        let mut snap = Some(1.0);
        let mut author_start = None;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let mut run_frame = |events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(520.0, 1500.0),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_sketch_inspector(
                            ui,
                            SketchInspectorCtx {
                                doc_session: &mut session,
                                sketch_idx: 0,
                                active_setup_idx: 0,
                                selected_entity_idx: &mut sel_ent,
                                snap_grid_mm: &mut snap,
                                author_start_xy: &mut author_start,
                                pick_mode: &mut pick_mode,
                                eval_ctx: &eval_ctx,
                                has_cad_model: false,
                                project_file: None,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            out
        };

        let out1 = run_frame(vec![]);
        let mut texts = Vec::new();
        collect_texts(&out1.shapes, &mut texts);
        assert!(texts.iter().any(|t| t.contains("Layer / Group Transform")));
        assert!(
            !texts.iter().any(|t| t.contains("Layer Bounds:")),
            "Layer / Group Transform card must start collapsed so entity editor stays above the fold"
        );

        // Expand the "Layer / Group Transform" collapsible card before interacting with it.
        let grp_hdr = out1
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Layer / Group Transform"))
            .expect("Layer / Group Transform header must render");
        let _ = run_frame(click(grp_hdr));
        let out_open = run_frame(vec![]);
        let mut open_texts = Vec::new();
        collect_texts(&out_open.shapes, &mut open_texts);
        assert!(
            open_texts.iter().any(|t| t.contains("Layer Bounds:")),
            "Layer Bounds must render once Layer / Group Transform is expanded"
        );

        let center_btn = out_open
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Center at Origin"))
            .expect("Center at Origin button must render");
        let _ = run_frame(click(center_btn));

        let centered = session.doc().sketches[0]
            .bounding_box_2d()
            .unwrap()
            .center();
        assert!(
            centered.length() < 1e-4,
            "expected centered at (0,0), got {centered:?}"
        );
        assert_eq!(
            session.doc().setups[0].operations[0].runtime_status,
            OperationStatus::Dirty,
            "sketch-dependent operation must be marked Dirty"
        );
        assert_eq!(session.undo().as_deref(), Some("Transform Sketch Layer"));
        let restored = session.doc().sketches[0]
            .bounding_box_2d()
            .unwrap()
            .center();
        assert!((restored - orig_center).length() < 1e-4);
        assert_eq!(session.redo().as_deref(), Some("Transform Sketch Layer"));
        let re_centered = session.doc().sketches[0]
            .bounding_box_2d()
            .unwrap()
            .center();
        assert!(re_centered.length() < 1e-4);
    }

    #[test]
    fn sketch_inspector_10_frame_layout_stability_and_no_missing_glyphs() {
        let mut project = ProjectDocument::new("Sketch Stability Test");
        let mut sk = SketchLayer {
            id: "sk_1".to_string(),
            name: "Stability Sketch".to_string(),
            visible: true,
            anchor: SketchAnchor::SetupXy {
                setup_id: "setup_1".to_string(),
                plane_ref: SketchPlaneRef::StockTop,
                z_offset: ParamLength::from_mm(0.0),
            },
            source_asset: None,
            cut_depth_default: ParamLength::from_mm(3.0),
            entities: vec![SketchEntityEntry {
                id: "c_1".to_string(),
                name: "Box Circle".to_string(),
                sub_layer: None,
                is_construction: false,
                entity: SketchEntity::new_circle(
                    ParamLength::from_mm(10.0),
                    ParamLength::from_mm(10.0),
                    ParamLength::from_mm(50.0),
                ),
            }],
            regions: Vec::new(),
            diagnostics: Vec::new(),
        };
        sk.rebuild_regions(None);
        project.sketches.push(sk);

        let ctx = egui::Context::default();
        let eval_ctx = EvalContext::new(DisplayUnit::Millimeter);
        let mut session = ProjectSession::new(project);
        let mut sel_ent = Some(0);
        let mut snap = Some(1.0);
        let mut author_start = None;
        let mut pick_mode = ViewportPickMode::InspectEntity;

        let forbidden = ['☑', '☐', '▾', '▸', '↳', '✓', '\u{FFFD}'];
        let mut settled_size: Option<egui::Vec2> = None;

        // Render an initial frame and expand "Layer / Group Transform" so all widgets inside it
        // are layout- and glyph-checked across the 10-frame stability run.
        let mut run_window_frame = |events: Vec<egui::Event>| {
            let mut win_rect_opt = None;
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
                    if let Some(ir) = egui::Window::new("sketch_inspector_stability_host")
                        .default_size([460.0, 720.0])
                        .show(ui.ctx(), |ui| {
                            let _ = show_sketch_inspector(
                                ui,
                                SketchInspectorCtx {
                                    doc_session: &mut session,
                                    sketch_idx: 0,
                                    active_setup_idx: 0,
                                    selected_entity_idx: &mut sel_ent,
                                    snap_grid_mm: &mut snap,
                                    author_start_xy: &mut author_start,
                                    pick_mode: &mut pick_mode,
                                    eval_ctx: &eval_ctx,
                                    has_cad_model: false,
                                    project_file: None,
                                },
                            );
                        })
                    {
                        win_rect_opt = Some(ir.response.rect);
                    }
                },
            );
            out.textures_delta.clear();
            (out, win_rect_opt)
        };

        let _ = run_window_frame(vec![]);
        let (init_out, _) = run_window_frame(vec![]);
        let grp_hdr = init_out
            .shapes
            .iter()
            .find_map(|cs| find_text(&cs.shape, "Layer / Group Transform"))
            .expect("Layer / Group Transform header must render");
        let _ = run_window_frame(click(grp_hdr));

        for frame in 0..10 {
            let (out, win_rect_opt) = run_window_frame(vec![]);

            let mut texts = Vec::new();
            collect_texts(&out.shapes, &mut texts);
            assert!(
                texts.iter().any(|t| t.contains("Layer Bounds:")),
                "expanded Layer / Group Transform card must render its contents on frame {frame}"
            );
            for t in &texts {
                for ch in forbidden {
                    assert!(
                        !t.contains(ch),
                        "forbidden/missing glyph {ch:?} found in frame {frame}: {t:?}"
                    );
                }
            }

            if let Some(win_rect) = win_rect_opt {
                let sz = win_rect.size();
                if frame >= 2 {
                    if let Some(prev) = settled_size {
                        assert!(
                            (sz.x - prev.x).abs() <= 1.0 && (sz.y - prev.y).abs() <= 1.0,
                            "sketch inspector layout crept on frame {frame}: prev={prev:?}, cur={sz:?}"
                        );
                    } else {
                        settled_size = Some(sz);
                    }
                }
            }
        }
        assert!(settled_size.is_some());
    }
}

#[cfg(test)]
mod sketch_command_tests;
