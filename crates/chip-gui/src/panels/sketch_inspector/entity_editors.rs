//! Two-column parametric property editors for selected 2D [`SketchEntity`] items, including
//! TrueType/OpenType outline & Hershey single-stroke CAM typography (`11-sketches-vectors.md`).

use std::path::Path;

use chip_math::{EvalContext, ParamLength};
use chip_project::portable_model_path;
use chip_sketch::{
    HersheyFontKind, PointPatternSpec, PolygonSizingMode, RectAnchorMode, SketchEntity,
    SketchEntityEntry, SketchFontSource, SketchTextSpec, SlotLengthMode, TextHAlign, TextVAlign,
    compute_sketch_sha256_hex,
};

use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, COMBO_COL_WIDTH, INPUT_COL_WIDTH, InspectorForm, drag_angle_deg, inline_banner,
        inspector_grid, section_card,
    },
};

pub(super) struct EntityEditorCtx<'a> {
    pub sketch_idx: usize,
    pub entity_idx: usize,
    pub entry: &'a mut SketchEntityEntry,
    pub eval_ctx: &'a EvalContext,
    pub project_file: Option<&'a Path>,
}

type EditOutcome = Option<(&'static str, Option<String>)>;

fn coal(sk_idx: usize, ei: usize, key: &str) -> Option<String> {
    Some(format!("sk_{sk_idx}_e_{ei}_{key}"))
}

#[allow(clippy::too_many_arguments)]
fn len_field(
    f: &mut InspectorForm<'_>,
    changed: &mut EditOutcome,
    sk_idx: usize,
    ei: usize,
    label: &str,
    key: &'static str,
    tip: &'static str,
    p: &mut ParamLength,
    undo: &'static str,
) {
    if f.set_tip(tip).len(label, p, undo) {
        *changed = Some((undo, coal(sk_idx, ei, key)));
    }
}

#[allow(clippy::too_many_arguments)]
fn deg_field(
    f: &mut InspectorForm<'_>,
    changed: &mut EditOutcome,
    sk_idx: usize,
    ei: usize,
    label: &str,
    key: &'static str,
    deg: &mut f64,
    undo: &'static str,
) {
    if f.set_tip("Rotation angle in degrees")
        .angle_deg(label, deg, -3600.0, 3600.0, 1.0, undo)
    {
        *changed = Some((undo, coal(sk_idx, ei, key)));
    }
}

pub(super) fn show_selected_entity_card(
    ui: &mut egui::Ui,
    ctx: EntityEditorCtx<'_>,
) -> EditOutcome {
    let EntityEditorCtx {
        sketch_idx: sk_idx,
        entity_idx: ei,
        entry,
        eval_ctx,
        project_file,
    } = ctx;
    let title = if matches!(entry.entity, SketchEntity::Text(_)) {
        "TrueType & Hershey Typography".to_string()
    } else {
        format!("Parametric {} Editor", entry.entity.kind_label())
    };
    let salt = ("sk_ent_editor_card", sk_idx);
    section_card(ui, salt, &title, true, |ui| {
        render_entity_body(ui, sk_idx, ei, entry, eval_ctx, project_file)
    })
    .flatten()
}

fn render_entity_body(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    entry: &mut SketchEntityEntry,
    eval_ctx: &EvalContext,
    project_file: Option<&Path>,
) -> EditOutcome {
    let meta = render_meta_grid(ui, sk_idx, ei, entry, eval_ctx);
    ui.add_space(3.0);
    ui.separator();
    ui.add_space(3.0);

    let specific = match &mut entry.entity {
        SketchEntity::PointPattern(pat) => {
            render_point_pattern_editor(ui, sk_idx, ei, pat, eval_ctx)
        }
        SketchEntity::Text(txt) => render_text_editor(ui, sk_idx, ei, txt, eval_ctx, project_file),
        other => render_primitive_grid(ui, sk_idx, ei, other, eval_ctx),
    };
    specific.or(meta)
}

fn render_meta_grid(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    entry: &mut SketchEntityEntry,
    eval_ctx: &EvalContext,
) -> EditOutcome {
    let mut changed: EditOutcome = None;
    let ckey = |f: &str| Some(format!("sk_{sk_idx}_ent_{ei}_{f}"));
    inspector_grid(ui, ("sk_ent_meta_grid", sk_idx, ei), |ui| {
        let mut f = InspectorForm::new(ui, ("sk_ent_meta_form", sk_idx, ei), eval_ctx);
        if f.set_tip("Label in the Sketch Entities list")
            .row("Entity Name", |ui| {
                ui.add(egui::TextEdit::singleline(&mut entry.name).desired_width(COMBO_COL_WIDTH))
                    .on_hover_text("Display label for this 2D sketch entity")
                    .changed()
            })
        {
            changed = Some(("Rename Sketch Entity", ckey("name")));
        }
        if f.set_tip("Optional DXF/SVG sub-layer tag used for batch CAM region selection")
            .optional_text(
                "Sub-Layer",
                &mut entry.sub_layer,
                "Optional sub-layer",
                "Edit Entity Sub-Layer",
            )
        {
            changed = Some(("Edit Entity Sub-Layer", ckey("layer")));
        }
        if f.set_tip(
            "Mark as reference/construction geometry (snappable in viewport, excluded from CAM machining regions)",
        )
        .check(
            "Geometry Role",
            &mut entry.is_construction,
            "Construction",
            "Toggle Construction Entity",
        ) {
            changed = Some(("Toggle Construction Entity", None));
        }
    });
    changed
}

fn render_primitive_grid(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    entity: &mut SketchEntity,
    eval_ctx: &EvalContext,
) -> EditOutcome {
    inspector_grid(ui, ("sk_ent_prim_grid", sk_idx, ei), |ui| {
        let mut f = InspectorForm::new(ui, ("sk_ent_prim_form", sk_idx, ei), eval_ctx);
        let mut changed: EditOutcome = None;

        match entity {
            SketchEntity::Rectangle {
                anchor,
                x,
                y,
                width,
                height,
                corner_radius,
                rotation_deg,
            } => {
                if f.set_tip("Reference point controlled by X and Y coordinates")
                    .combo(
                        "Anchor Mode",
                        anchor,
                        &RectAnchorMode::ALL,
                        RectAnchorMode::label,
                        "Change Rect Anchor",
                    )
                {
                    changed = Some(("Change Rect Anchor", None));
                }
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Position X",
                    "rx",
                    "Origin/anchor coordinate on the 2D Sketch plane",
                    x,
                    "Edit Rect X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Position Y",
                    "ry",
                    "Origin/anchor coordinate on the 2D Sketch plane",
                    y,
                    "Edit Rect Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Width",
                    "rw",
                    "Rectangle dimension along local Sketch axes",
                    width,
                    "Edit Rect Width",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Height",
                    "rh",
                    "Rectangle dimension along local Sketch axes",
                    height,
                    "Edit Rect Height",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Fillet R",
                    "rr",
                    "Exact circular corner fillet radius (0 = sharp corners)",
                    corner_radius,
                    "Edit Rect Fillet",
                );
                deg_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Rotation",
                    "rrot",
                    rotation_deg,
                    "Rotate Rect",
                );
            }
            SketchEntity::Circle {
                center_x,
                center_y,
                center_xy,
                diameter,
            } => {
                if let Some(legacy) = center_xy.take() {
                    *center_x = ParamLength::from_mm(legacy.x);
                    *center_y = ParamLength::from_mm(legacy.y);
                }
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center X",
                    "cx",
                    "Center coordinate on Sketch plane",
                    center_x,
                    "Edit Circle X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center Y",
                    "cy",
                    "Center coordinate on Sketch plane",
                    center_y,
                    "Edit Circle Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Diameter Ø",
                    "cd",
                    "Exact circle diameter",
                    diameter,
                    "Edit Circle Diameter",
                );
            }
            SketchEntity::Slot {
                mode,
                x,
                y,
                length,
                width,
                angle_deg,
            } => {
                if f.set_tip("Center-to-center arc distance vs. overall stadium length")
                    .combo(
                        "Length Mode",
                        mode,
                        &SlotLengthMode::ALL,
                        SlotLengthMode::label,
                        "Change Slot Mode",
                    )
                {
                    changed = Some(("Change Slot Mode", None));
                }
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center X",
                    "sx",
                    "Center coordinate on Sketch plane",
                    x,
                    "Edit Slot X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center Y",
                    "sy",
                    "Center coordinate on Sketch plane",
                    y,
                    "Edit Slot Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Slot Length",
                    "sl",
                    "Parametric stadium slot dimension",
                    length,
                    "Edit Slot Length",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Slot Width",
                    "sw",
                    "Parametric stadium slot dimension",
                    width,
                    "Edit Slot Width",
                );
                deg_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Angle",
                    "sang",
                    angle_deg,
                    "Rotate Slot",
                );
            }
            SketchEntity::RegularPolygon {
                center_x,
                center_y,
                sides,
                sizing,
                diameter,
                corner_radius,
                rotation_deg,
            } => {
                if f.set_tip("Number of equal polygon edges (3..=64)").drag(
                    "Polygon Sides",
                    sides,
                    3..=64,
                    0.2,
                    "",
                    "Edit Polygon Sides",
                ) {
                    changed = Some(("Edit Polygon Sides", coal(sk_idx, ei, "psides")));
                }
                if f.set_tip("Across Flats (inscribed) vs. Circumscribed corner circle")
                    .combo(
                        "Sizing Mode",
                        sizing,
                        &PolygonSizingMode::ALL,
                        PolygonSizingMode::label,
                        "Change Polygon Sizing",
                    )
                {
                    changed = Some(("Change Polygon Sizing", None));
                }
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center X",
                    "px",
                    "Center coordinate on Sketch plane",
                    center_x,
                    "Edit Polygon X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center Y",
                    "py",
                    "Center coordinate on Sketch plane",
                    center_y,
                    "Edit Polygon Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Size / AF Ø",
                    "pd",
                    "Across-flats wrench size or circumscribed diameter",
                    diameter,
                    "Edit Polygon Diameter",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Fillet R",
                    "pr",
                    "Exact circular corner fillet radius (0 = sharp corners)",
                    corner_radius,
                    "Edit Polygon Fillet",
                );
                deg_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Rotation",
                    "prot",
                    rotation_deg,
                    "Rotate Polygon",
                );
            }
            SketchEntity::Polyline {
                polyline,
                translate_x,
                translate_y,
                scale,
                rotation_deg,
            } => {
                let kind = if polyline.closed {
                    "Closed Loop"
                } else {
                    "Open Chain"
                };
                let desc = format!("{} segment(s) · {kind}", polyline.segments.len());
                f.set_tip("Imported DXF/SVG topology")
                    .value_row("Topology", desc);
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Translate X",
                    "plx",
                    "2D translation offset applied to imported polyline",
                    translate_x,
                    "Translate Polyline X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Translate Y",
                    "ply",
                    "2D translation offset applied to imported polyline",
                    translate_y,
                    "Translate Polyline Y",
                );
                if f.set_tip("Uniform 2D scale multiplier").drag(
                    "Scale Factor",
                    scale,
                    0.01..=100.0,
                    0.02,
                    "",
                    "Scale Polyline",
                ) {
                    changed = Some(("Scale Polyline", coal(sk_idx, ei, "plsc")));
                }
                deg_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Rotation",
                    "plrot",
                    rotation_deg,
                    "Rotate Polyline",
                );
            }
            SketchEntity::PointPattern(_) | SketchEntity::Text(_) => {}
        }
        changed
    })
}

fn render_point_pattern_editor(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    pat: &mut PointPatternSpec,
    eval_ctx: &EvalContext,
) -> EditOutcome {
    let kind_idx = match pat {
        PointPatternSpec::Single { .. } => 0,
        PointPatternSpec::LinearGrid { .. } => 1,
        PointPatternSpec::BoltCircle { .. } => 2,
    };

    inspector_grid(ui, ("sk_ent_pat_grid", sk_idx, ei), |ui| {
        let mut f = InspectorForm::new(ui, ("sk_ent_pat_form", sk_idx, ei), eval_ctx);
        let mut changed = None;
        if let Some(idx) =
            f.set_tip("Single hole, grid, or bolt circle")
                .row("Pattern Type", |ui| {
                    [(0, "Single"), (1, "Grid"), (2, "Bolt Circle")]
                        .into_iter()
                        .find(|&(i, lbl)| {
                            ui.selectable_label(kind_idx == i, lbl)
                                .on_hover_text(format!("Switch hole pattern type to {lbl}"))
                                .clicked()
                                && kind_idx != i
                        })
                        .map(|(i, _)| i)
                })
        {
            *pat = default_point_pattern_for_idx(idx);
            changed = Some(("Switch Point Pattern Kind", None));
        }

        match pat {
            PointPatternSpec::Single {
                x,
                y,
                hole_diameter,
            } => {
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Hole X",
                    "psx",
                    "Hole reference coordinate on the 2D Sketch plane",
                    x,
                    "Edit Hole X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Hole Y",
                    "psy",
                    "Hole reference coordinate on the 2D Sketch plane",
                    y,
                    "Edit Hole Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Hole Ø",
                    "psd",
                    "Nominal hole diameter (populates hole_d)",
                    hole_diameter,
                    "Edit Hole Diameter",
                );
            }
            PointPatternSpec::LinearGrid {
                origin_x,
                origin_y,
                count_x,
                count_y,
                spacing_x,
                spacing_y,
                angle_deg,
                hole_diameter,
            } => {
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Origin X",
                    "pgx",
                    "Hole reference coordinate on the 2D Sketch plane",
                    origin_x,
                    "Edit Grid X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Origin Y",
                    "pgy",
                    "Hole reference coordinate on the 2D Sketch plane",
                    origin_y,
                    "Edit Grid Y",
                );
                let (cx, cy) = f.set_tip("Columns × rows").row("Count (X × Y)", |ui| {
                    let a = ui
                        .add(egui::DragValue::new(count_x).range(1..=128))
                        .on_hover_text("Number of hole columns along X")
                        .changed();
                    ui.label("×");
                    (
                        a,
                        ui.add(egui::DragValue::new(count_y).range(1..=128))
                            .on_hover_text("Number of hole rows along Y")
                            .changed(),
                    )
                });
                if cx {
                    changed = Some(("Edit Grid Count X", coal(sk_idx, ei, "pgnx")));
                } else if cy {
                    changed = Some(("Edit Grid Count Y", coal(sk_idx, ei, "pgny")));
                }
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Pitch X",
                    "pgsx",
                    "Center-to-center hole pitch along grid axis",
                    spacing_x,
                    "Edit Grid Pitch X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Pitch Y",
                    "pgsy",
                    "Center-to-center hole pitch along grid axis",
                    spacing_y,
                    "Edit Grid Pitch Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Hole Ø",
                    "pgd",
                    "Nominal hole diameter (populates hole_d)",
                    hole_diameter,
                    "Edit Grid Hole Ø",
                );
                deg_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Grid Angle",
                    "pga",
                    angle_deg,
                    "Rotate Hole Grid",
                );
            }
            PointPatternSpec::BoltCircle {
                center_x,
                center_y,
                bolt_circle_diameter,
                hole_diameter,
                count,
                start_angle_deg,
            } => {
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center X",
                    "bcx",
                    "Center coordinate on Sketch plane",
                    center_x,
                    "Edit Bolt Circle X",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Center Y",
                    "bcy",
                    "Center coordinate on Sketch plane",
                    center_y,
                    "Edit Bolt Circle Y",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "BCD Ø",
                    "bcd",
                    "Bolt circle pitch diameter (BCD / PCD)",
                    bolt_circle_diameter,
                    "Edit Bolt Circle Ø",
                );
                len_field(
                    &mut f,
                    &mut changed,
                    sk_idx,
                    ei,
                    "Hole Ø",
                    "bchd",
                    "Nominal hole diameter (populates hole_d)",
                    hole_diameter,
                    "Edit Bolt Hole Ø",
                );
                let (cnt, sa) =
                    f.set_tip("Hole count and start angle")
                        .row("Count & Start °", |ui| {
                            let a = ui
                                .add(egui::DragValue::new(count).range(1..=180))
                                .on_hover_text(
                                    "Number of equally spaced holes around the bolt circle",
                                )
                                .changed();
                            let b = drag_angle_deg(
                                ui,
                                ("bcsa", sk_idx, ei),
                                start_angle_deg,
                                -3600.0,
                                3600.0,
                                1.0,
                                64.0,
                            );
                            (a, b)
                        });
                if cnt {
                    changed = Some(("Edit Bolt Count", coal(sk_idx, ei, "bcn")));
                } else if sa {
                    changed = Some(("Edit Bolt Start Angle", coal(sk_idx, ei, "bcsa")));
                }
            }
        }
        changed
    })
}

fn default_point_pattern_for_idx(idx: usize) -> PointPatternSpec {
    let mm = ParamLength::from_mm;
    match idx {
        0 => PointPatternSpec::Single {
            x: mm(0.0),
            y: mm(0.0),
            hole_diameter: mm(6.0),
        },
        1 => PointPatternSpec::LinearGrid {
            origin_x: mm(-20.0),
            origin_y: mm(-15.0),
            count_x: 3,
            count_y: 2,
            spacing_x: mm(20.0),
            spacing_y: mm(30.0),
            angle_deg: 0.0,
            hole_diameter: mm(6.0),
        },
        _ => PointPatternSpec::BoltCircle {
            center_x: mm(0.0),
            center_y: mm(0.0),
            bolt_circle_diameter: mm(40.0),
            hole_diameter: mm(6.0),
            count: 6,
            start_angle_deg: 0.0,
        },
    }
}

fn render_text_editor(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    txt: &mut SketchTextSpec,
    eval_ctx: &EvalContext,
    project_file: Option<&Path>,
) -> EditOutcome {
    let tok = ThemeTokens::from_ui(ui);
    ui.colored_label(tok.text_secondary, "Text Content (multi-line):");
    let ml = egui::TextEdit::multiline(&mut txt.content)
        .desired_rows(2)
        .desired_width(f32::INFINITY);
    let changed = ui
        .add(ml)
        .on_hover_text(
            "Multi-line text string converted into outline or single-stroke CAM engraving vectors",
        )
        .changed()
        .then(|| {
            (
                "Edit CAM Text Content",
                Some(format!("sk_{sk_idx}_txt_{ei}_content")),
            )
        });
    ui.add_space(4.0);

    let grid_changed = inspector_grid(ui, ("sk_ent_txt_grid", sk_idx, ei), |ui| {
        let mut f = InspectorForm::new(ui, ("sk_ent_txt_form", sk_idx, ei), eval_ctx);
        let mut out: EditOutcome = f
            .set_tip("TrueType/OpenType or Hershey font")
            .row("Font Family", |ui| {
                render_font_picker_controls(ui, sk_idx, ei, &mut txt.font, project_file)
            })
            .map(|lbl| (lbl, None));

        if let SketchFontSource::CustomFile { face_index, .. } = &mut txt.font
            && f.set_tip(
                "Face index inside multi-face .ttc / OpenType font collections (0 = first face)",
            )
            .drag(
                "Font Face Index",
                face_index,
                0..=64,
                0.2,
                "",
                "Edit Custom Font Face Index",
            )
        {
            out = Some(("Edit Custom Font Face Index", coal(sk_idx, ei, "tface")));
        }

        if f.set_tip("Uppercase letter cap height").len(
            "Cap Height",
            &mut txt.cap_height,
            "Edit Text Cap Height",
        ) {
            out = Some(("Edit Text Cap Height", coal(sk_idx, ei, "tcap")));
        }
        if f.set_tip("Extra tracking spacing between adjacent glyphs")
            .len("Spacing", &mut txt.letter_spacing, "Edit Letter Spacing")
        {
            out = Some(("Edit Letter Spacing", coal(sk_idx, ei, "tlsp")));
        }
        if f.set_tip("Origin/anchor coordinate on the 2D Sketch plane")
            .len("Origin X", &mut txt.x, "Edit Text X")
        {
            out = Some(("Edit Text X", coal(sk_idx, ei, "tx")));
        }
        if f.set_tip("Origin/anchor coordinate on the 2D Sketch plane")
            .len("Origin Y", &mut txt.y, "Edit Text Y")
        {
            out = Some(("Edit Text Y", coal(sk_idx, ei, "ty")));
        }
        if f.set_tip("Horizontal text alignment relative to Origin X")
            .combo(
                "H-Align",
                &mut txt.h_align,
                &TextHAlign::ALL,
                TextHAlign::label,
                "Change Text H-Align",
            )
        {
            out = Some(("Change Text H-Align", None));
        }
        if f.set_tip("Vertical text alignment relative to Origin Y")
            .combo(
                "V-Align",
                &mut txt.v_align,
                &TextVAlign::ALL,
                TextVAlign::label,
                "Change Text V-Align",
            )
        {
            out = Some(("Change Text V-Align", None));
        }
        if f.set_tip("Multi-line baseline step multiplier (0.8..=4.0)")
            .drag(
                "Line Spacing ×",
                &mut txt.line_spacing_factor,
                0.8..=4.0,
                0.05,
                "",
                "Edit Text Line Spacing",
            )
        {
            out = Some(("Edit Text Line Spacing", coal(sk_idx, ei, "tls")));
        }
        if !txt.font.is_single_line()
            && f.set_tip(
                "Maximum biarc chord error when fitting TrueType/OpenType glyph curves to G2/G3 arcs",
            )
            .length_mm(
                "Arc-Fit Tolerance",
                &mut txt.arc_fit_tolerance_mm,
                0.002,
                0.5,
                0.002,
                "Edit Text Arc-Fit Tolerance",
            )
        {
            out = Some(("Edit Text Arc-Fit Tolerance", coal(sk_idx, ei, "tafit")));
        }
        let orient_change = f
            .set_tip("Rotation angle and reverse-engraving Mirror X")
            .row("Orientation", |ui| {
                if drag_angle_deg(
                    ui,
                    ("trot", sk_idx, ei),
                    &mut txt.rotation_deg,
                    -3600.0,
                    3600.0,
                    1.0,
                    INPUT_COL_WIDTH - 12.0,
                ) {
                    return Some(("Rotate Text", coal(sk_idx, ei, "trot")));
                }
                let tip = "Mirror horizontally for reverse-side acrylic engraving or V-inlays";
                ui.checkbox(&mut txt.mirror_x, "Mirror X")
                    .on_hover_text(tip)
                    .changed()
                    .then_some(("Toggle Text Mirror X", None))
            });
        if orient_change.is_some() {
            out = orient_change;
        }
        out
    });

    if matches!(txt.font, SketchFontSource::Hershey { .. }) {
        ui.add_space(4.0);
        inline_banner(
            ui,
            BannerKind::Info,
            "Single-stroke Hershey font active: pair with '+ 1-Pass Trace' for centerline engraving.",
        );
    }
    grid_changed.or(changed)
}

fn render_font_picker_controls(
    ui: &mut egui::Ui,
    sk_idx: usize,
    ei: usize,
    font: &mut SketchFontSource,
    project_file: Option<&Path>,
) -> Option<&'static str> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        egui::ComboBox::from_id_salt(("txt_font", sk_idx, ei))
            .width(COMBO_COL_WIDTH)
            .truncate()
            .selected_text(font.label())
            .show_ui(ui, |ui| {
                if ui
                    .selectable_value(
                        font,
                        SketchFontSource::BuiltinSansBold,
                        "DejaVu Sans Bold (Outline)",
                    )
                    .on_hover_text(
                        "Built-in TrueType outline font suitable for V-Carve and 2D Pocket lettering",
                    )
                    .changed()
                {
                    out = Some("Switch CAM Font");
                }
                for hf in HersheyFontKind::ALL {
                    if ui
                        .selectable_value(font, SketchFontSource::Hershey { font: hf }, hf.label())
                        .on_hover_text(
                            "Single-stroke Hershey engraving font for fast 1-pass trace engraving",
                        )
                        .changed()
                    {
                        out = Some("Switch Hershey Engraving Font");
                    }
                }
            })
            .response
            .on_hover_text("Select built-in outline font or single-stroke Hershey engraving font");
        let tip = "Load a custom TrueType or OpenType font file (.ttf, .otf, .ttc; packed into .chipz under fonts/)";
        if ui.small_button(".ttf/.otf…").on_hover_text(tip).clicked()
            && let Some(picked) = rfd::FileDialog::new()
                .add_filter("TrueType / OpenType Font", &["ttf", "otf", "ttc"])
                .pick_file()
            && let Ok(bytes) = std::fs::read(&picked)
        {
            *font = SketchFontSource::CustomFile {
                path: portable_model_path(project_file, &picked),
                sha256: compute_sketch_sha256_hex(&bytes),
                face_index: 0,
            };
            out = Some("Load Custom TTF/OTF Font");
        }
    });
    out
}
