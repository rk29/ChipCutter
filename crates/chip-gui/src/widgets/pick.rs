//! Standardized 3D viewport pick-mode toggle button and active-pick guidance banner.

use egui::{CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::{
    panels::ViewportPickMode,
    theme::ThemeTokens,
    widgets::{BannerKind, IconKind, inline_banner, paint_icon},
};

/// Renders a consistent crosshair toggle button that switches `pick_mode` between `target` and
/// [`ViewportPickMode::InspectEntity`].
///
/// Returns `true` when toggled.
pub fn viewport_pick_toggle(
    ui: &mut Ui,
    pick_mode: &mut ViewportPickMode,
    target: ViewportPickMode,
    idle_label: &str,
    active_label: &str,
    tooltip: &str,
) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let is_active = *pick_mode == target;
    let enabled = ui.is_enabled();
    let label = if is_active { active_label } else { idle_label };

    let font = FontId::proportional(12.0);
    let icon_sz = 13.0_f32;
    let pad_x = 7.0_f32;
    let height = 22.0_f32;
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), tok.text_primary);
    let total_w = pad_x * 2.0 + icon_sz + 5.0 + galley.size().x;

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, height), sense);

    let mut toggled = false;
    if enabled && resp.clicked() {
        *pick_mode = if is_active {
            ViewportPickMode::InspectEntity
        } else {
            target
        };
        toggled = true;
    }

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let (bg, border, fg) = if !enabled {
            (
                tok.card_bg.gamma_multiply(0.55),
                tok.border.gamma_multiply(0.55),
                tok.text_muted.gamma_multiply(0.65),
            )
        } else if is_active {
            let fill = if hovered {
                tok.accent_hover
            } else {
                tok.accent
            };
            (fill, tok.accent_hover, tok.accent_on_fg)
        } else if hovered {
            (
                ui.visuals().widgets.hovered.bg_fill,
                tok.accent,
                tok.text_primary,
            )
        } else {
            (tok.card_bg, tok.border, tok.text_primary)
        };

        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + pad_x, rect.center().y - icon_sz * 0.5),
            Vec2::splat(icon_sz),
        );
        paint_icon(ui.painter(), icon_rect, IconKind::Crosshair, fg);

        ui.painter().text(
            Pos2::new(icon_rect.right() + 5.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }

    if !tooltip.is_empty() {
        let _ = resp.on_hover_text(tooltip);
    }
    toggled
}

/// Renders an inline informational guidance banner whenever `is_relevant(pick_mode)` is `true`
/// and `pick_mode.banner_text()` returns a message.
pub fn active_pick_banner(
    ui: &mut Ui,
    pick_mode: &ViewportPickMode,
    is_relevant: impl FnOnce(&ViewportPickMode) -> bool,
) {
    if is_relevant(pick_mode)
        && let Some(msg) = pick_mode.banner_text()
    {
        inline_banner(ui, BannerKind::Info, msg);
        ui.add_space(5.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};
    use egui::{Event, Modifiers, PointerButton};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(420.0, 200.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn viewport_pick_toggle_switches_modes_and_banner_renders_when_active() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let target = ViewportPickMode::OpPlanarFaces {
            setup_idx: 0,
            op_idx: 1,
        };
        let mut mode = ViewportPickMode::InspectEntity;
        let mut btn_rect = Rect::NOTHING;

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

        // Frame 1: idle — capture tight button rect via ui.min_rect()
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                active_pick_banner(ui, &mode, |m| *m == target);
                ui.horizontal(|ui| {
                    assert!(!viewport_pick_toggle(
                        ui,
                        &mut mode,
                        target,
                        "Pick Faces",
                        "Picking Faces…",
                        "Click planar faces in 3D",
                    ));
                    btn_rect = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();
        assert_eq!(mode, ViewportPickMode::InspectEntity);

        // Frame 2: click -> enters target pick mode
        let mut toggled = false;
        let mut out = ctx.run_ui(headless_input(click(btn_rect.center())), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                active_pick_banner(ui, &mode, |m| *m == target);
                ui.horizontal(|ui| {
                    toggled = viewport_pick_toggle(
                        ui,
                        &mut mode,
                        target,
                        "Pick Faces",
                        "Picking Faces…",
                        "Click planar faces in 3D",
                    );
                });
            });
        });
        out.textures_delta.clear();
        assert!(toggled);
        assert_eq!(mode, target);

        // Frame 3: banner renders while active; capture updated button rect below banner
        let mut active_btn_rect = Rect::NOTHING;
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                active_pick_banner(ui, &mode, |m| *m == target);
                ui.horizontal(|ui| {
                    viewport_pick_toggle(
                        ui,
                        &mut mode,
                        target,
                        "Pick Faces",
                        "Picking Faces…",
                        "Click planar faces in 3D",
                    );
                    active_btn_rect = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());

        // Frame 4: click again -> returns to InspectEntity
        let mut toggled_off = false;
        let mut out = ctx.run_ui(headless_input(click(active_btn_rect.center())), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                active_pick_banner(ui, &mode, |m| *m == target);
                ui.horizontal(|ui| {
                    toggled_off = viewport_pick_toggle(
                        ui,
                        &mut mode,
                        target,
                        "Pick Faces",
                        "Picking Faces…",
                        "Click planar faces in 3D",
                    );
                });
            });
        });
        out.textures_delta.clear();
        assert!(toggled_off);
        assert_eq!(mode, ViewportPickMode::InspectEntity);
    }
}
