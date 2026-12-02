//! Theme-token-backed semantic badges, toggle chips, primary/danger action buttons, and rich
//! callout / dismissible banners (WCAG-AA verified in both Dark and Light themes).

use egui::{
    Color32, CornerRadius, FontId, Margin, Pos2, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::{
    theme::ThemeTokens,
    widgets::{BannerKind, inline_icon, inspector::banner_style},
};

/// Semantic visual tone for badges and toggle chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BadgeTone {
    Neutral,
    Accent,
    Clean,
    Dirty,
    Info,
    Warn,
    Error,
}

impl BadgeTone {
    /// Complete set of [`BadgeTone`] variants for exhaustive theme testing.
    #[cfg(test)]
    pub const ALL: [Self; 7] = [
        Self::Neutral,
        Self::Accent,
        Self::Clean,
        Self::Dirty,
        Self::Info,
        Self::Warn,
        Self::Error,
    ];

    /// Resolves `(background, border, foreground)` colors from `tok`.
    #[inline]
    pub const fn colors(self, tok: &ThemeTokens) -> (Color32, Color32, Color32) {
        match self {
            Self::Neutral => (tok.card_bg, tok.border_strong, tok.text_secondary),
            Self::Accent => (tok.accent_soft, tok.accent, tok.text_primary),
            Self::Clean => (tok.clean_bg, tok.clean_border, tok.clean_fg),
            Self::Dirty => (tok.dirty_bg, tok.dirty_border, tok.dirty_fg),
            Self::Info => (tok.info_bg, tok.info_border, tok.info_fg),
            Self::Warn => (tok.warn_bg, tok.warn_border, tok.warn_fg),
            Self::Error => (tok.error_bg, tok.error_border, tok.error_fg),
        }
    }
}

/// Renders a compact painter-drawn rounded pill badge using semantic [`ThemeTokens`] for `tone`.
pub fn badge_pill(ui: &mut Ui, text: &str, tone: BadgeTone) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let (bg, border, fg) = tone.colors(&tok);
    badge_pill_custom(ui, text, bg, border, fg)
}

/// Renders a compact painter-drawn rounded pill badge with explicit `(bg, border, fg)` colors.
///
/// Matches the visual geometry of Project Browser tree pills (`16px` height, `4px` corner radius).
pub fn badge_pill_custom(
    ui: &mut Ui,
    text: &str,
    bg: Color32,
    border: Color32,
    fg: Color32,
) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), FontId::proportional(10.5), fg);
    let pill_w = galley.size().x + 8.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(pill_w, 16.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let stroke = if border == Color32::TRANSPARENT {
            Stroke::NONE
        } else {
            Stroke::new(1.0, border)
        };
        ui.painter()
            .rect(rect, CornerRadius::same(4), bg, stroke, StrokeKind::Inside);
        let text_pos = Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, fg);
    }
    resp
}

/// Renders an interactive rounded toggle chip replacing ad-hoc `[x] Name` / `✓ Name` buttons.
pub fn toggle_chip(
    ui: &mut Ui,
    active: bool,
    label: &str,
    tone: BadgeTone,
    tooltip: Option<&str>,
) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let enabled = ui.is_enabled();
    let (active_bg, active_border, active_fg) = if tone == BadgeTone::Accent {
        (tok.accent, tok.accent_hover, tok.accent_on_fg)
    } else {
        tone.colors(&tok)
    };

    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), active_fg);
    let w = (galley.size().x + 14.0).max(28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let (bg, border, fg) = if !enabled {
            (
                tok.card_bg.gamma_multiply(0.55),
                tok.border.gamma_multiply(0.55),
                tok.text_muted.gamma_multiply(0.65),
            )
        } else if active {
            let b = if hovered {
                tok.accent_hover
            } else {
                active_border
            };
            (active_bg, b, active_fg)
        } else if hovered {
            (
                ui.visuals().widgets.hovered.bg_fill,
                tok.accent,
                tok.text_primary,
            )
        } else {
            (tok.card_bg, tok.border, tok.text_secondary)
        };

        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        let paint_galley = ui.painter().layout_no_wrap(label.to_owned(), font, fg);
        let text_pos = Pos2::new(
            rect.center().x - paint_galley.size().x * 0.5,
            rect.center().y - paint_galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, paint_galley, fg);
    }

    if let Some(tip) = tooltip {
        resp.on_hover_text(tip)
    } else {
        resp
    }
}

/// Renders a high-emphasis primary accent button (`accent` fill + `accent_on_fg` strong text).
pub fn primary_button(ui: &mut Ui, label: &str) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let enabled = ui.is_enabled();
    let (fill, stroke_col, fg) = if enabled {
        (tok.accent, tok.accent_hover, tok.accent_on_fg)
    } else {
        (
            tok.card_bg.gamma_multiply(0.6),
            tok.border.gamma_multiply(0.6),
            tok.text_muted,
        )
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).strong().color(fg))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_col))
            .corner_radius(CornerRadius::same(5)),
    )
}

/// Renders a compact primary accent button suitable for inline bars and dense inspector rows.
pub fn primary_small_button(ui: &mut Ui, label: &str) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let enabled = ui.is_enabled();
    let (fill, stroke_col, fg) = if enabled {
        (tok.accent, tok.accent_hover, tok.accent_on_fg)
    } else {
        (
            tok.card_bg.gamma_multiply(0.6),
            tok.border.gamma_multiply(0.6),
            tok.text_muted,
        )
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).small().strong().color(fg))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_col))
            .corner_radius(CornerRadius::same(4))
            .min_size(Vec2::new(0.0, 18.0)),
    )
}

/// Renders a destructive/danger action button styled with semantic error tokens.
pub fn danger_button(ui: &mut Ui, label: &str) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let enabled = ui.is_enabled();
    let (fill, stroke_col, fg) = if enabled {
        (tok.error_bg, tok.error_border, tok.error_fg)
    } else {
        (
            tok.card_bg.gamma_multiply(0.6),
            tok.border.gamma_multiply(0.6),
            tok.text_muted,
        )
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).strong().color(fg))
            .fill(fill)
            .stroke(Stroke::new(1.0, stroke_col))
            .corner_radius(CornerRadius::same(5)),
    )
}

/// Renders a bordered semantic callout frame with a procedural vector icon, optional bold title,
/// and arbitrary body/action controls.
pub fn callout_banner<R>(
    ui: &mut Ui,
    kind: BannerKind,
    title: Option<&str>,
    add_body: impl FnOnce(&mut Ui) -> R,
) -> R {
    let tok = ThemeTokens::from_ui(ui);
    let (bg, border, fg, icon) = banner_style(&tok, kind);

    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            if let Some(title_text) = title {
                ui.horizontal_wrapped(|ui| {
                    inline_icon(ui, icon, fg, 14.0);
                    ui.label(egui::RichText::new(title_text).strong().color(fg));
                });
                ui.add_space(3.0);
                add_body(ui)
            } else {
                ui.horizontal_top(|ui| {
                    inline_icon(ui, icon, fg, 14.0);
                    ui.vertical(add_body).inner
                })
                .inner
            }
        })
        .inner
}

/// Renders a semantic callout banner with a message, optional inline action buttons, and a
/// trailing `Dismiss` button. Returns `true` if `Dismiss` was clicked.
pub fn dismissible_banner(
    ui: &mut Ui,
    kind: BannerKind,
    message: &str,
    add_actions: impl FnOnce(&mut Ui),
) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let (_, _, fg, _) = banner_style(&tok, kind);
    let mut dismissed = false;
    callout_banner(ui, kind, None, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(fg, message);
            add_actions(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("Dismiss")
                    .on_hover_text("Dismiss this notice")
                    .clicked()
                {
                    dismissed = true;
                }
            });
        });
    });
    dismissed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme, wcag_contrast_ratio};
    use egui::{Event, Modifiers, PointerButton, Rect};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 400.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn all_badge_tones_satisfy_wcag_aa_contrast_in_dark_and_light_themes() {
        for theme in AppTheme::ALL {
            let tok = ThemeTokens::for_theme(theme);
            for tone in BadgeTone::ALL {
                let (bg, _border, fg) = tone.colors(&tok);
                let ratio = wcag_contrast_ratio(fg, bg);
                assert!(
                    ratio >= 4.5,
                    "{theme:?} BadgeTone::{tone:?} contrast {ratio:.2} < 4.5"
                );
            }
        }
    }

    #[test]
    fn pills_buttons_and_callout_banners_render_cleanly_in_dark_and_light_themes() {
        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for tone in BadgeTone::ALL {
                            badge_pill(ui, "G54", tone);
                            toggle_chip(ui, true, "Active", tone, Some("Toggle active"));
                            toggle_chip(ui, false, "Idle", tone, None);
                        }
                        badge_pill_custom(
                            ui,
                            "Custom",
                            ThemeTokens::from_ui(ui).info_bg,
                            ThemeTokens::from_ui(ui).info_border,
                            ThemeTokens::from_ui(ui).info_fg,
                        );
                    });

                    ui.horizontal(|ui| {
                        let _ = primary_button(ui, "Apply");
                        let _ = primary_small_button(ui, "OK");
                        let _ = danger_button(ui, "Delete");
                    });

                    for kind in [
                        BannerKind::Clean,
                        BannerKind::Dirty,
                        BannerKind::Info,
                        BannerKind::Warn,
                        BannerKind::Error,
                    ] {
                        callout_banner(ui, kind, Some("Banner Title"), |ui| {
                            ui.label("Banner body detail.");
                        });
                        let _ = dismissible_banner(ui, kind, "Dismissible notice", |ui| {
                            let _ = ui.small_button("Action");
                        });
                    }
                });
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty(), "expected shapes for {theme:?}");
        }
    }

    #[test]
    fn toggle_chip_and_dismissible_banner_respond_to_clicks() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let mut active = false;
        let mut chip_pos = Pos2::ZERO;
        let mut dismiss_pos = Pos2::ZERO;

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let chip_resp = toggle_chip(ui, active, "Clamp", BadgeTone::Accent, None);
                chip_pos = chip_resp.rect.center();
                let banner_rect = ui
                    .vertical(|ui| {
                        let _ = dismissible_banner(ui, BannerKind::Info, "Saved!", |_| {});
                    })
                    .response
                    .rect;
                dismiss_pos = Pos2::new(banner_rect.right() - 28.0, banner_rect.center().y);
            });
        });
        out.textures_delta.clear();

        // Click chip
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(chip_pos),
                Event::PointerButton {
                    pos: chip_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: chip_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    if toggle_chip(ui, active, "Clamp", BadgeTone::Accent, None).clicked() {
                        active = !active;
                    }
                    let _ = dismissible_banner(ui, BannerKind::Info, "Saved!", |_| {});
                });
            },
        );
        out.textures_delta.clear();
        assert!(active, "expected toggle_chip click to flip active");

        // Click dismiss
        let mut dismissed = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(dismiss_pos),
                Event::PointerButton {
                    pos: dismiss_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: dismiss_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = toggle_chip(ui, active, "Clamp", BadgeTone::Accent, None);
                    dismissed = dismissible_banner(ui, BannerKind::Info, "Saved!", |_| {});
                });
            },
        );
        out.textures_delta.clear();
        assert!(
            dismissed,
            "expected dismissible_banner Dismiss click to return true"
        );
    }
}
