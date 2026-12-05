//! Standardized two-column Inspector layout primitives, collapsible section cards, semantic
//! validation banners, form builder (`InspectorForm`), tab bars, and list CRUD rows
//! (`08-ui-viewport.md` §Parametric Input Widgets).

use std::hash::Hash;
use std::ops::RangeInclusive;

#[cfg(test)]
use chip_math::DisplayUnit;
use chip_math::{EvalContext, ParamLength};
use egui::{Align, Color32, CornerRadius, Id, Layout, Margin, Pos2, Rect, Sense, Stroke, Ui, Vec2};

#[cfg(test)]
use crate::widgets::numeric::drag_feed_mm_min;
use crate::{
    theme::ThemeTokens,
    widgets::{
        IconKind, edit_param_length, inline_icon,
        numeric::{drag_angle_deg, drag_area_mm2, drag_length_mm, optional_text_edit},
        small_icon_button,
    },
};

/// Default left-column label minimum width in two-column Inspector property grids.
pub const LABEL_COL_MIN_WIDTH: f32 = 96.0;

/// Standard single-line input width inside two-column Inspector property grids.
pub const INPUT_COL_WIDTH: f32 = 82.0;

/// Standard ComboBox width inside two-column Inspector grids (aligns with `edit_param_length` + pills).
pub const COMBO_COL_WIDTH: f32 = INPUT_COL_WIDTH + 54.0;

/// Semantic severity/tone for inline validation and status callout banners.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BannerKind {
    Clean,
    Dirty,
    Info,
    Warn,
    Error,
}

/// Resolves `(background, border, foreground, icon)` styling from [`ThemeTokens`] for `kind`.
#[inline]
pub(crate) const fn banner_style(
    tok: &ThemeTokens,
    kind: BannerKind,
) -> (Color32, Color32, Color32, IconKind) {
    match kind {
        BannerKind::Clean => (
            tok.clean_bg,
            tok.clean_border,
            tok.clean_fg,
            IconKind::StatusClean,
        ),
        BannerKind::Dirty => (
            tok.dirty_bg,
            tok.dirty_border,
            tok.dirty_fg,
            IconKind::StatusDirty,
        ),
        BannerKind::Info => (
            tok.info_bg,
            tok.info_border,
            tok.info_fg,
            IconKind::InfoCircle,
        ),
        BannerKind::Warn => (
            tok.warn_bg,
            tok.warn_border,
            tok.warn_fg,
            IconKind::StatusNeedsRepick,
        ),
        BannerKind::Error => (
            tok.error_bg,
            tok.error_border,
            tok.error_fg,
            IconKind::StatusError,
        ),
    }
}

/// Renders a consistent bordered semantic status/validation banner with a procedural vector icon.
pub fn inline_banner(ui: &mut Ui, kind: BannerKind, message: impl AsRef<str>) {
    let tok = ThemeTokens::from_ui(ui);
    let (bg, border, fg, icon) = banner_style(&tok, kind);

    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                inline_icon(ui, icon, fg, 14.0);
                ui.colored_label(fg, message.as_ref());
            });
        });
}

/// Renders a collapsible `ThemeTokens::card_bg` section card with a procedural disclosure chevron.
pub fn section_card<R>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    default_open: bool,
    add_body: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let tok = ThemeTokens::from_ui(ui);
    let state_id = ui.make_persistent_id(id_salt);
    let mut is_open = ui
        .data_mut(|d| d.get_persisted::<bool>(state_id))
        .unwrap_or(default_open);

    let mut body_out = None;
    egui::Frame::NONE
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let hdr_h = 20.0;
            let hdr_w = ui.available_width().max(64.0);
            let (hdr_rect, hdr_resp) =
                ui.allocate_exact_size(Vec2::new(hdr_w, hdr_h), Sense::click());
            let hdr_resp = hdr_resp.on_hover_text(if is_open {
                "Click to collapse section"
            } else {
                "Click to expand section"
            });
            if hdr_resp.clicked() {
                is_open = !is_open;
                ui.data_mut(|d| d.insert_persisted(state_id, is_open));
            }
            if ui.is_rect_visible(hdr_rect) {
                let hovered = hdr_resp.hovered();
                if hovered {
                    ui.painter().rect_filled(
                        hdr_rect.expand2(Vec2::new(3.0, 1.0)),
                        CornerRadius::same(4),
                        ui.visuals().widgets.hovered.bg_fill.gamma_multiply(0.55),
                    );
                }
                let chev_col = if hovered {
                    tok.accent
                } else {
                    tok.text_secondary
                };
                paint_disclosure_chevron(
                    ui.painter(),
                    Rect::from_center_size(
                        Pos2::new(hdr_rect.left() + 6.0, hdr_rect.center().y),
                        Vec2::splat(10.0),
                    ),
                    is_open,
                    chev_col,
                );
                ui.painter().text(
                    Pos2::new(hdr_rect.left() + 16.0, hdr_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    title,
                    egui::FontId::proportional(12.5),
                    tok.text_primary,
                );
            }

            if is_open {
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(3.0);
                body_out = Some(add_body(ui));
            }
        });
    ui.add_space(5.0);
    body_out
}

/// Renders a non-collapsible `ThemeTokens::card_bg` container card with an optional title header.
pub fn static_card<R>(ui: &mut Ui, title: Option<&str>, add_body: impl FnOnce(&mut Ui) -> R) -> R {
    let tok = ThemeTokens::from_ui(ui);
    let out = egui::Frame::NONE
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(hdr) = title {
                ui.strong(hdr);
                ui.add_space(3.0);
                ui.separator();
                ui.add_space(3.0);
            }
            add_body(ui)
        })
        .inner;
    ui.add_space(5.0);
    out
}

/// Opens a standardized two-column Inspector property grid (`Column 1 = Label`, `Column 2 = Control`).
pub fn inspector_grid<R>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_rows: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::Grid::new(id_salt)
        .num_columns(2)
        .min_col_width(LABEL_COL_MIN_WIDTH)
        .spacing([10.0, 6.0])
        .show(ui, add_rows)
        .inner
}

/// Emits a single aligned two-column row inside [`inspector_grid`] (`label` + optional `tooltip` on
/// the left, `add_control` horizontally laid out on the right, terminated with `ui.end_row()`).
pub fn grid_row<R>(
    ui: &mut Ui,
    label: &str,
    tooltip: Option<&str>,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let tok = ThemeTokens::from_ui(ui);
    let lbl_resp = ui.colored_label(tok.text_secondary, label);
    if let Some(tip) = tooltip {
        lbl_resp.on_hover_text(tip);
    }
    let row_resp = ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            add_control(ui)
        })
        .inner
    });
    if let Some(tip) = tooltip {
        row_resp.response.on_hover_text(tip);
    }
    let out = row_resp.inner;
    ui.end_row();
    out
}

/// Renders standard material-preset override indicator (`*` + `Reset` button) when `is_overridden`
/// is `true`, or a muted `(preset)` hint when inherited. Returns `true` if `Reset` was clicked.
pub fn preset_reset_controls(ui: &mut Ui, is_overridden: bool, preset_summary: &str) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    if is_overridden {
        ui.colored_label(tok.dirty_fg, "*")
            .on_hover_text(format!("Overridden from preset ({preset_summary})"));
        ui.small_button("Reset")
            .on_hover_text(format!("Revert to preset ({preset_summary})"))
            .clicked()
    } else {
        ui.weak("(preset)")
            .on_hover_text(format!("Inherited from preset ({preset_summary})"));
        false
    }
}

/// Ergonomic two-column Inspector form builder operating inside [`inspector_grid`].
///
/// Tracks `changed` and the latest semantic `undo_label` across rows so callers can query
/// [`InspectorForm::changed`] or [`InspectorForm::take_undo_label`] cleanly.
pub struct InspectorForm<'a> {
    ui: &'a mut Ui,
    id_base: Id,
    eval_ctx: &'a EvalContext,
    changed: bool,
    undo_label: Option<&'static str>,
    next_tip: Option<&'static str>,
}

impl<'a> InspectorForm<'a> {
    /// Creates a new form builder bound to an active two-column [`inspector_grid`] `Ui`.
    pub fn new(
        ui: &'a mut Ui,
        id_salt: impl Hash + std::fmt::Debug,
        eval_ctx: &'a EvalContext,
    ) -> Self {
        let id_base = ui.make_persistent_id(id_salt);
        Self {
            ui,
            id_base,
            eval_ctx,
            changed: false,
            undo_label: None,
            next_tip: None,
        }
    }

    /// Direct access to the underlying [`Ui`].
    #[inline]
    pub fn ui(&mut self) -> &mut Ui {
        self.ui
    }

    /// Returns `true` if any row emitted a committed change.
    #[cfg(test)]
    #[inline]
    pub const fn changed(&self) -> bool {
        self.changed
    }

    /// Returns the recorded undo label, if any row changed.
    #[cfg(test)]
    #[inline]
    pub const fn undo_label(&self) -> Option<&'static str> {
        self.undo_label
    }

    /// Takes the recorded undo label (leaving `None` in its place).
    #[inline]
    pub fn take_undo_label(&mut self) -> Option<&'static str> {
        self.undo_label.take()
    }

    /// Manually records a change with `undo_label`.
    #[inline]
    pub fn mark_changed(&mut self, undo_label: &'static str) {
        self.changed = true;
        self.undo_label = Some(undo_label);
    }

    /// Attaches a tooltip to the next emitted row.
    #[inline]
    pub fn set_tip(&mut self, tooltip: &'static str) -> &mut Self {
        self.next_tip = Some(tooltip);
        self
    }

    /// Parametric [`ParamLength`] expression row via [`edit_param_length`].
    pub fn len(&mut self, label: &str, param: &mut ParamLength, undo_label: &'static str) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let ctx = self.eval_ctx;
        let changed = grid_row(self.ui, label, tip, |ui| {
            edit_param_length(ui, row_id, param, ctx, INPUT_COL_WIDTH)
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Unit-aware plain `f64` length row (`mm` / `in`).
    pub fn length_mm(
        &mut self,
        label: &str,
        value_mm: &mut f64,
        min_mm: f64,
        max_mm: f64,
        speed_mm: f64,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let unit = self.eval_ctx.default_unit;
        let changed = grid_row(self.ui, label, tip, |ui| {
            drag_length_mm(
                ui,
                row_id,
                value_mm,
                unit,
                min_mm,
                max_mm,
                speed_mm,
                INPUT_COL_WIDTH,
            )
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Unit-aware plain `f64` feedrate row (`mm/min` / `in/min`).
    #[cfg(test)]
    pub fn feed_mm_min(
        &mut self,
        label: &str,
        feed_mm_min: &mut f64,
        min_mm_min: f64,
        max_mm_min: f64,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let unit = self.eval_ctx.default_unit;
        let changed = grid_row(self.ui, label, tip, |ui| {
            drag_feed_mm_min(
                ui,
                row_id,
                feed_mm_min,
                unit,
                min_mm_min,
                max_mm_min,
                INPUT_COL_WIDTH + 16.0,
            )
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Unit-aware plain `f64` area row (`mm²` / `in²`).
    pub fn area_mm2(
        &mut self,
        label: &str,
        area_mm2: &mut f64,
        min_mm2: f64,
        max_mm2: f64,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let unit = self.eval_ctx.default_unit;
        let changed = grid_row(self.ui, label, tip, |ui| {
            drag_area_mm2(
                ui,
                row_id,
                area_mm2,
                unit,
                min_mm2,
                max_mm2,
                INPUT_COL_WIDTH + 16.0,
            )
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Plain `f64` angular degree row (`°`).
    pub fn angle_deg(
        &mut self,
        label: &str,
        angle_deg: &mut f64,
        min_deg: f64,
        max_deg: f64,
        speed_deg: f64,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let changed = grid_row(self.ui, label, tip, |ui| {
            drag_angle_deg(
                ui,
                row_id,
                angle_deg,
                min_deg,
                max_deg,
                speed_deg,
                INPUT_COL_WIDTH,
            )
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Generic numeric `DragValue` row.
    pub fn drag<N: egui::emath::Numeric>(
        &mut self,
        label: &str,
        value: &mut N,
        range: RangeInclusive<N>,
        speed: f64,
        suffix: &str,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let changed = grid_row(self.ui, label, tip, |ui| {
            ui.push_id(row_id, |ui| {
                let mut dv = egui::DragValue::new(value).range(range).speed(speed);
                if !suffix.is_empty() {
                    dv = dv.suffix(suffix);
                }
                let mut resp = ui.add(dv);
                if let Some(t) = tip {
                    resp = resp.on_hover_text(t);
                }
                resp.changed()
            })
            .inner
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Checkbox row with an explicit checkbox caption.
    pub fn check(
        &mut self,
        label: &str,
        flag: &mut bool,
        checkbox_text: &str,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let changed = grid_row(self.ui, label, tip, |ui| {
            let mut resp = ui.checkbox(flag, checkbox_text);
            if let Some(t) = tip {
                resp = resp.on_hover_text(t);
            }
            resp.changed()
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Boolean toggle row using `"Enabled"` as the checkbox caption.
    pub fn toggle(&mut self, label: &str, flag: &mut bool, undo_label: &'static str) -> bool {
        self.check(label, flag, "Enabled", undo_label)
    }

    /// Standard ComboBox row sized to [`COMBO_COL_WIDTH`] with truncation enabled.
    pub fn combo<T: Copy + PartialEq>(
        &mut self,
        label: &str,
        value: &mut T,
        options: &[T],
        label_fn: impl Fn(T) -> &'static str,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let mut changed = false;
        grid_row(self.ui, label, tip, |ui| {
            let resp = egui::ComboBox::from_id_salt(row_id)
                .width(COMBO_COL_WIDTH)
                .truncate()
                .selected_text(label_fn(*value))
                .show_ui(ui, |ui| {
                    for &cand in options {
                        if ui.selectable_value(value, cand, label_fn(cand)).changed() {
                            changed = true;
                        }
                    }
                })
                .response;
            if let Some(t) = tip {
                resp.on_hover_text(t);
            }
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Single-line optional text row collapsing empty input to `None`.
    pub fn optional_text(
        &mut self,
        label: &str,
        value: &mut Option<String>,
        hint: &str,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let changed = grid_row(self.ui, label, tip, |ui| {
            optional_text_edit(ui, value, hint, COMBO_COL_WIDTH)
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Read-only proportional text value row.
    pub fn value_row(&mut self, label: &str, value: impl AsRef<str>) {
        let tip = self.next_tip.take();
        grid_row(self.ui, label, tip, |ui| {
            ui.label(value.as_ref());
        });
    }

    /// Read-only monospace value row (ideal for coordinates, hashes, or numeric readouts).
    pub fn mono_row(&mut self, label: &str, value: impl AsRef<str>) {
        let tip = self.next_tip.take();
        grid_row(self.ui, label, tip, |ui| {
            ui.monospace(value.as_ref());
        });
    }

    /// Custom two-column control row.
    pub fn row<R>(&mut self, label: &str, add_control: impl FnOnce(&mut Ui) -> R) -> R {
        let tip = self.next_tip.take();
        grid_row(self.ui, label, tip, add_control)
    }

    /// Checkbox + optional [`ParamLength`] override row (unchecked inherits with `inherit_label`).
    pub fn override_length_row(
        &mut self,
        label: &str,
        slot: &mut Option<ParamLength>,
        default_mm: f64,
        inherit_label: &str,
        undo_label: &'static str,
    ) -> bool {
        let tip = self.next_tip.take();
        let row_id = self.id_base.with(label);
        let ctx = self.eval_ctx;
        let changed = grid_row(self.ui, label, tip, |ui| {
            let mut row_changed = false;
            let mut enabled = slot.is_some();
            if ui
                .checkbox(&mut enabled, "")
                .on_hover_text("Toggle explicit override")
                .changed()
            {
                *slot = enabled.then(|| ParamLength::from_mm(default_mm));
                row_changed = true;
            }
            if let Some(param) = slot {
                if edit_param_length(ui, row_id, param, ctx, (INPUT_COL_WIDTH - 16.0).max(52.0)) {
                    row_changed = true;
                }
            } else {
                ui.weak(inherit_label);
            }
            row_changed
        });
        if changed {
            self.mark_changed(undo_label);
        }
        changed
    }

    /// Delegates to [`preset_reset_controls`] (`*` + `Reset` when overridden, or `(preset)` hint).
    #[cfg(test)]
    #[inline]
    pub fn preset_reset_controls(ui: &mut Ui, is_overridden: bool, preset_summary: &str) -> bool {
        preset_reset_controls(ui, is_overridden, preset_summary)
    }
}

/// Renders a wrapping horizontal inspector tab strip (`ui.horizontal_wrapped`) so sub-tabs never
/// clip on narrow sidebars. Returns `true` if `current` changed.
pub fn inspector_tab_bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    tabs: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for &(tab_val, tab_lbl) in tabs {
            if ui.selectable_value(current, tab_val, tab_lbl).changed() {
                changed = true;
            }
        }
    });
    changed
}

/// Renders a standardized vertical inspector scroll container (`auto_shrink([false, false])`).
pub fn inspector_scroll_area<R>(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    egui::ScrollArea::vertical()
        .id_salt(id_salt)
        .auto_shrink([false, false])
        .show(ui, add_contents)
        .inner
}

/// Renders a consistent muted empty-state notice inside an inspector pane.
pub fn empty_inspector_notice(ui: &mut Ui, message: &str) {
    ui.add_space(6.0);
    ui.weak(message);
}

/// Renders a compact removable list item row with a right-aligned `Trash` icon button, optional
/// extra trailing actions, and a truncated `• label` on the left (zero fragile pixel subtraction).
///
/// Returns `true` if the `Trash` delete button was clicked.
pub fn removable_list_row(
    ui: &mut Ui,
    label: &str,
    tooltip: Option<&str>,
    add_extra_actions: impl FnOnce(&mut Ui),
) -> bool {
    let mut removed = false;
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if small_icon_button(ui, IconKind::Trash, "Remove").clicked() {
                removed = true;
            }
            add_extra_actions(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let w = ui.available_width().max(24.0);
                let resp =
                    ui.add_sized([w, 18.0], egui::Label::new(format!("• {label}")).truncate());
                let tip = tooltip.unwrap_or(label);
                if !tip.is_empty() {
                    let _ = resp.on_hover_text(tip);
                }
            });
        });
    });
    removed
}

/// Action emitted by [`selectable_crud_row`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrudRowAction {
    None,
    Select,
    ToggledEnabled,
    Duplicate,
    Delete,
}

/// Renders a selectable CRUD list row with optional leading enabled checkbox, truncated selectable
/// label, and trailing `Duplicate` / `Trash` icon buttons without magic width subtraction.
pub fn selectable_crud_row(
    ui: &mut Ui,
    selected: bool,
    label: &str,
    enabled_check: Option<&mut bool>,
    allow_duplicate: bool,
) -> CrudRowAction {
    let mut action = CrudRowAction::None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(flag) = enabled_check
            && ui
                .checkbox(flag, "")
                .on_hover_text("Enable or disable this item")
                .changed()
        {
            action = CrudRowAction::ToggledEnabled;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if small_icon_button(ui, IconKind::Trash, "Delete").clicked() {
                action = CrudRowAction::Delete;
            }
            if allow_duplicate
                && small_icon_button(ui, IconKind::Duplicate, "Duplicate").clicked()
                && action == CrudRowAction::None
            {
                action = CrudRowAction::Duplicate;
            }

            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let w = ui.available_width().max(24.0);
                let resp = ui
                    .add_sized(
                        [w, 20.0],
                        egui::Button::selectable(selected, label).truncate(),
                    )
                    .on_hover_text(label);
                if resp.clicked() && action == CrudRowAction::None {
                    action = CrudRowAction::Select;
                }
            });
        });
    });
    action
}

fn paint_disclosure_chevron(painter: &egui::Painter, rect: Rect, open: bool, color: egui::Color32) {
    let stroke = Stroke::new(1.5, color);
    let c = rect.center();
    let r = rect.width() * 0.34;
    if open {
        painter.add(egui::Shape::line(
            vec![
                Pos2::new(c.x - r, c.y - r * 0.55),
                Pos2::new(c.x, c.y + r * 0.55),
                Pos2::new(c.x + r, c.y - r * 0.55),
            ],
            stroke,
        ));
    } else {
        painter.add(egui::Shape::line(
            vec![
                Pos2::new(c.x - r * 0.55, c.y - r),
                Pos2::new(c.x + r * 0.55, c.y),
                Pos2::new(c.x - r * 0.55, c.y + r),
            ],
            stroke,
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};
    use egui::{Event, Modifiers, PointerButton};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum DemoTab {
        First,
        Second,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum DemoChoice {
        Climb,
        Conventional,
    }

    impl DemoChoice {
        const ALL: [Self; 2] = [Self::Climb, Self::Conventional];
        const fn label(self) -> &'static str {
            match self {
                Self::Climb => "Climb",
                Self::Conventional => "Conventional",
            }
        }
    }

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 520.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn inspector_form_all_row_types_and_dirty_banner_render_cleanly() {
        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let eval_ctx = EvalContext::new(DisplayUnit::Millimeter).with_var("tool_d", 6.0);
            let mut param = ParamLength::from_mm(3.0);
            let mut len_mm = 12.0;
            let mut feed = 1200.0;
            let mut area = 450.0;
            let mut angle = 30.0;
            let mut count = 4usize;
            let mut flag = true;
            let mut choice = DemoChoice::Climb;
            let mut notes = Some("Roughing".to_string());
            let mut opt_clr = Some(ParamLength::from_mm(2.0));
            let mut opt_inherit: Option<ParamLength> = None;

            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    inline_banner(ui, BannerKind::Dirty, "Operation needs regeneration");
                    empty_inspector_notice(ui, "Nothing selected.");

                    inspector_scroll_area(ui, "test_insp_scroll", |ui| {
                        section_card(ui, "test_form_card", "Parameters", true, |ui| {
                            inspector_grid(ui, "test_form_grid", |ui| {
                                let mut form = InspectorForm::new(ui, "demo_form", &eval_ctx);
                                form.set_tip("Stepdown depth").len(
                                    "Stepdown",
                                    &mut param,
                                    "Edit Stepdown",
                                );
                                form.length_mm(
                                    "Length",
                                    &mut len_mm,
                                    0.0,
                                    100.0,
                                    0.5,
                                    "Edit Length",
                                );
                                form.feed_mm_min("Feed", &mut feed, 1.0, 10_000.0, "Edit Feed");
                                form.area_mm2("Area", &mut area, 0.0, 50_000.0, "Edit Area");
                                form.angle_deg(
                                    "Angle",
                                    &mut angle,
                                    -360.0,
                                    360.0,
                                    1.0,
                                    "Edit Angle",
                                );
                                form.drag("Passes", &mut count, 1..=20, 1.0, "", "Edit Passes");
                                form.toggle("Enabled", &mut flag, "Toggle Enabled");
                                form.combo(
                                    "Direction",
                                    &mut choice,
                                    &DemoChoice::ALL,
                                    DemoChoice::label,
                                    "Edit Direction",
                                );
                                form.optional_text("Notes", &mut notes, "Optional…", "Edit Notes");
                                form.value_row("Summary", "OK");
                                form.mono_row("WCS", "G54");
                                form.override_length_row(
                                    "Radial Override",
                                    &mut opt_clr,
                                    2.0,
                                    "Inherit",
                                    "Edit Override",
                                );
                                form.override_length_row(
                                    "Axial Override",
                                    &mut opt_inherit,
                                    2.0,
                                    "Inherit",
                                    "Edit Axial Override",
                                );
                                form.row("Preset", |ui| {
                                    let _ = InspectorForm::preset_reset_controls(
                                        ui,
                                        true,
                                        "1200 mm/min",
                                    );
                                    let _ = InspectorForm::preset_reset_controls(
                                        ui,
                                        false,
                                        "1200 mm/min",
                                    );
                                });
                                assert!(!form.changed());
                                assert_eq!(form.undo_label(), None);
                            });
                        });
                    });
                });
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }

    #[test]
    fn inspector_tab_bar_switches_tabs_on_click() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let mut tab = DemoTab::First;
        let tabs = [(DemoTab::First, "First"), (DemoTab::Second, "Second")];
        let mut tight_bar = Rect::NOTHING;

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    assert!(!inspector_tab_bar(ui, &mut tab, &tabs));
                    tight_bar = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();

        let second_pos = Pos2::new(tight_bar.right() - 16.0, tight_bar.center().y);
        let mut changed = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(second_pos),
                Event::PointerButton {
                    pos: second_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: second_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        changed = inspector_tab_bar(ui, &mut tab, &tabs);
                    });
                });
            },
        );
        out.textures_delta.clear();
        assert!(changed);
        assert_eq!(tab, DemoTab::Second);
    }

    #[test]
    fn removable_list_row_and_selectable_crud_row_emit_actions() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Light);
        let mut rem_rect = Rect::NOTHING;
        let mut crud_rect = Rect::NOTHING;
        let mut enabled = true;

        let click = |pos: Pos2| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]
        };

        // Frame 1: measure exact row rects with identical layout used in click frames
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                rem_rect = ui
                    .vertical(|ui| {
                        assert!(!removable_list_row(
                            ui,
                            "Planar Face #12 (Top Boss)",
                            Some("Full tooltip"),
                            |_| {},
                        ));
                    })
                    .response
                    .rect;
                crud_rect = ui
                    .vertical(|ui| {
                        assert_eq!(
                            selectable_crud_row(
                                ui,
                                false,
                                "Machinist Vise 1 [Vise]",
                                Some(&mut enabled),
                                true,
                            ),
                            CrudRowAction::None
                        );
                    })
                    .response
                    .rect;
            });
        });
        out.textures_delta.clear();

        // Click Trash icon on removable_list_row (rightmost 20px button)
        let rem_trash = Pos2::new(rem_rect.right() - 10.0, rem_rect.center().y);
        let mut removed = false;
        let mut out = ctx.run_ui(headless_input(click(rem_trash)), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.vertical(|ui| {
                    removed = removable_list_row(
                        ui,
                        "Planar Face #12 (Top Boss)",
                        Some("Full tooltip"),
                        |_| {},
                    );
                });
                ui.vertical(|ui| {
                    let _ = selectable_crud_row(
                        ui,
                        false,
                        "Machinist Vise 1 [Vise]",
                        Some(&mut enabled),
                        true,
                    );
                });
            });
        });
        out.textures_delta.clear();
        assert!(
            removed,
            "expected Trash click at {rem_trash:?} in {rem_rect:?} to remove row"
        );

        // Click Delete (rightmost 20px), Duplicate (next 20px), and Select (middle) on selectable_crud_row
        let crud_trash = Pos2::new(crud_rect.right() - 10.0, crud_rect.center().y);
        let crud_dup = Pos2::new(crud_rect.right() - 33.0, crud_rect.center().y);
        let crud_select = Pos2::new(crud_rect.center().x, crud_rect.center().y);

        for (pos, expected) in [
            (crud_trash, CrudRowAction::Delete),
            (crud_dup, CrudRowAction::Duplicate),
            (crud_select, CrudRowAction::Select),
        ] {
            let mut got = CrudRowAction::None;
            let mut out = ctx.run_ui(headless_input(click(pos)), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.vertical(|ui| {
                        let _ = removable_list_row(
                            ui,
                            "Planar Face #12 (Top Boss)",
                            Some("Full tooltip"),
                            |_| {},
                        );
                    });
                    ui.vertical(|ui| {
                        got = selectable_crud_row(
                            ui,
                            false,
                            "Machinist Vise 1 [Vise]",
                            Some(&mut enabled),
                            true,
                        );
                    });
                });
            });
            out.textures_delta.clear();
            assert_eq!(
                got, expected,
                "expected {expected:?} at {pos:?} in {crud_rect:?}"
            );
        }
    }
}
