//! Collapsible **Layer / Group Transform** card for [`super::show_sketch_inspector`].

use std::path::Path;

use chip_sketch::{SketchTransform2D, SketchTransformAnchor};

use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, INPUT_COL_WIDTH, drag_length_mm, grid_row, inline_banner, inspector_grid,
        primary_button,
    },
};

use super::SketchUiState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum GroupFitMode {
    #[default]
    UniformScale,
    FitWidth,
    FitHeight,
}

#[derive(Debug, Clone, PartialEq)]
struct GroupTransformCardState {
    scale: f64,
    fit_mode: GroupFitMode,
    fit_target_mm: f64,
    dx_mm: f64,
    dy_mm: f64,
    rotation_deg: f64,
    anchor: SketchTransformAnchor,
    error: Option<String>,
}

impl Default for GroupTransformCardState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            fit_mode: GroupFitMode::UniformScale,
            fit_target_mm: 100.0,
            dx_mm: 0.0,
            dy_mm: 0.0,
            rotation_deg: 0.0,
            anchor: SketchTransformAnchor::GroupCenter,
            error: None,
        }
    }
}

impl GroupTransformCardState {
    fn reset_deltas(&mut self) {
        self.scale = 1.0;
        self.fit_mode = GroupFitMode::UniformScale;
        self.dx_mm = 0.0;
        self.dy_mm = 0.0;
        self.rotation_deg = 0.0;
        self.error = None;
    }

    fn has_non_identity_deltas(&self) -> bool {
        (self.scale - 1.0).abs() > 1e-9
            || self.fit_mode != GroupFitMode::UniformScale
            || self.dx_mm.abs() > 1e-9
            || self.dy_mm.abs() > 1e-9
            || self.rotation_deg.abs() > 1e-9
    }

    fn to_transform(&self) -> SketchTransform2D {
        let mut xform = match self.fit_mode {
            GroupFitMode::UniformScale => SketchTransform2D::uniform_scale(self.scale),
            GroupFitMode::FitWidth => SketchTransform2D::fit_width(self.fit_target_mm),
            GroupFitMode::FitHeight => SketchTransform2D::fit_height(self.fit_target_mm),
        };
        xform = xform
            .with_translate_mm(self.dx_mm, self.dy_mm)
            .with_rotation_deg(self.rotation_deg)
            .with_anchor(self.anchor);
        xform
    }
}

pub(super) fn render_group_transform_card(ui: &mut egui::Ui, st: &mut SketchUiState<'_>) {
    let idx = st.ctx.sketch_idx;
    let display_unit = st.ctx.project.display_units;
    let state_id = ui.make_persistent_id(("sk_grp_xform_state", idx));
    let mut card = ui
        .data_mut(|d| d.get_temp::<GroupTransformCardState>(state_id))
        .unwrap_or_default();

    let (bbox_opt, ent_count, reg_count) = {
        let sk = &st.ctx.project.sketches[idx];
        (sk.bounding_box_2d(), sk.entities.len(), sk.regions.len())
    };

    let tok = ThemeTokens::from_ui(ui);
    if let Some(bbox) = bbox_opt {
        let sz = bbox.size();
        ui.label(format!(
            "Layer Bounds: {} x {}",
            display_unit.format_length(sz.x),
            display_unit.format_length(sz.y)
        ));
    } else {
        ui.colored_label(tok.text_secondary, "Layer Bounds: Empty");
    }
    ui.colored_label(
        tok.text_secondary,
        format!("Entities: {ent_count} | Regions: {reg_count}"),
    );
    ui.add_space(4.0);

    inspector_grid(ui, ("sk_grp_xform_grid", idx), |ui| {
        grid_row(
            ui,
            "Size / Scale",
            Some("Uniform scale factor or exact target width/height for the entire layer"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(card.fit_mode == GroupFitMode::UniformScale, "Scale")
                        .on_hover_text("Uniform scale multiplier (> 0.0)")
                        .clicked()
                    {
                        card.fit_mode = GroupFitMode::UniformScale;
                    }
                    if ui
                        .selectable_label(card.fit_mode == GroupFitMode::FitWidth, "Fit W")
                        .on_hover_text("Scale uniformly to target group width")
                        .clicked()
                    {
                        if card.fit_mode == GroupFitMode::UniformScale
                            && let Some(b) = bbox_opt
                            && b.size().x > 1e-6
                        {
                            card.fit_target_mm = b.size().x;
                        }
                        card.fit_mode = GroupFitMode::FitWidth;
                    }
                    if ui
                        .selectable_label(card.fit_mode == GroupFitMode::FitHeight, "Fit H")
                        .on_hover_text("Scale uniformly to target group height")
                        .clicked()
                    {
                        if card.fit_mode == GroupFitMode::UniformScale
                            && let Some(b) = bbox_opt
                            && b.size().y > 1e-6
                        {
                            card.fit_target_mm = b.size().y;
                        }
                        card.fit_mode = GroupFitMode::FitHeight;
                    }

                    match card.fit_mode {
                        GroupFitMode::UniformScale => {
                            ui.add_sized(
                                [INPUT_COL_WIDTH, 20.0],
                                egui::DragValue::new(&mut card.scale)
                                    .speed(0.05)
                                    .max_decimals(4)
                                    .suffix("x"),
                            )
                            .on_hover_text("Uniform scale factor (> 0.0)");
                        }
                        GroupFitMode::FitWidth | GroupFitMode::FitHeight => {
                            drag_length_mm(
                                ui,
                                ("sk_grp_fit_target", idx),
                                &mut card.fit_target_mm,
                                display_unit,
                                -10_000.0,
                                100_000.0,
                                0.5,
                                INPUT_COL_WIDTH,
                            );
                        }
                    }
                });
            },
        );

        grid_row(
            ui,
            "Move dX / dY",
            Some("Translate the entire sketch layer along X and Y"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("dX:");
                    drag_length_mm(
                        ui,
                        ("sk_grp_dx", idx),
                        &mut card.dx_mm,
                        display_unit,
                        -10_000.0,
                        10_000.0,
                        0.5,
                        INPUT_COL_WIDTH,
                    );
                    ui.label("dY:");
                    drag_length_mm(
                        ui,
                        ("sk_grp_dy", idx),
                        &mut card.dy_mm,
                        display_unit,
                        -10_000.0,
                        10_000.0,
                        0.5,
                        INPUT_COL_WIDTH,
                    );
                });
            },
        );

        grid_row(
            ui,
            "Rotate (deg)",
            Some("Counter-clockwise rotation around the selected anchor (degrees)"),
            |ui| {
                ui.add_sized(
                    [INPUT_COL_WIDTH, 20.0],
                    egui::DragValue::new(&mut card.rotation_deg)
                        .speed(1.0)
                        .range(-360.0..=360.0)
                        .max_decimals(2)
                        .suffix(" deg"),
                )
                .on_hover_text("CCW rotation in degrees");
            },
        );

        grid_row(
            ui,
            "Anchor",
            Some("Pivot point for scaling and rotation"),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(
                        &mut card.anchor,
                        SketchTransformAnchor::GroupCenter,
                        "Group Center",
                    )
                    .on_hover_text("Scale and rotate around the layer's bounding-box center");
                    ui.selectable_value(
                        &mut card.anchor,
                        SketchTransformAnchor::Origin,
                        "Origin (0,0)",
                    )
                    .on_hover_text("Scale and rotate around world sketch origin (0, 0)");
                });
            },
        );
    });

    ui.add_space(4.0);
    let mut apply_xform: Option<SketchTransform2D> = None;
    let mut reset_after = false;

    ui.horizontal_wrapped(|ui| {
        if primary_button(ui, "Apply")
            .on_hover_text("Apply scale, move, and rotation to the entire sketch layer")
            .clicked()
        {
            apply_xform = Some(card.to_transform());
            reset_after = true;
        }
        if ui
            .button("Center at Origin")
            .on_hover_text("Translate the layer's group bounding-box center to (0, 0)")
            .clicked()
        {
            apply_xform = Some(SketchTransform2D::default().with_center_at_origin(true));
        }
        if card.has_non_identity_deltas()
            && ui
                .small_button("Reset")
                .on_hover_text("Reset pending transform inputs back to identity")
                .clicked()
        {
            card.reset_deltas();
        }
    });

    if let Some(xform) = apply_xform {
        let dir = st.ctx.project_file.and_then(Path::parent);
        let fonts = st.ctx.project.load_custom_fonts(dir);
        let fonts_opt = (!fonts.is_empty()).then_some(&fonts);
        match st.ctx.project.sketches[idx].transform_entities(&xform, fonts_opt) {
            Ok(_) => {
                if reset_after {
                    card.reset_deltas();
                } else {
                    card.error = None;
                }
                st.undo_info = Some(("Transform Sketch Layer", None));
                st.rebuild_needed = true;
            }
            Err(e) => {
                card.error = Some(e.to_string());
            }
        }
    }

    if let Some(err) = &card.error {
        ui.add_space(4.0);
        inline_banner(ui, BannerKind::Error, err);
    }

    ui.data_mut(|d| d.insert_temp(state_id, card));
}
