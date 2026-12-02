//! Creep-safe split master-detail layout, inline clone bar, read-only built-in banner, and
//! search input widget for Machine Manager, Tool Library, and Settings dialogs.

use std::fmt::Debug;
use std::hash::Hash;

use egui::{Align, CornerRadius, Layout, Margin, Stroke, Ui, Vec2};

use crate::{
    theme::ThemeTokens,
    widgets::{
        BannerKind, IconKind, inline_icon,
        pills::{callout_banner, primary_small_button},
    },
};

/// Renders a creep-safe horizontal master-detail split pane with explicit left/right widths and
/// independent `ScrollArea`s (`auto_shrink([false, false])`).
pub fn split_pane_layout<L, R>(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    left_width: f32,
    min_height: f32,
    add_left: impl FnOnce(&mut Ui) -> L,
    add_right: impl FnOnce(&mut Ui) -> R,
) -> (L, R) {
    let gap_w = 10.0_f32;
    let total_w = ui.available_width().max(left_width + gap_w + 180.0);
    let left_w = left_width.min((total_w - gap_w - 140.0).max(120.0));
    let right_w = (total_w - left_w - gap_w - 2.0).max(140.0);
    let pane_h = ui.available_height().max(min_height);
    let base_id = ui.make_persistent_id(id_salt);

    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap_w;

        let left_out = ui
            .allocate_ui_with_layout(
                Vec2::new(left_w, pane_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(base_id.with("left"))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((left_w - 12.0).max(80.0));
                            add_left(ui)
                        })
                        .inner
                },
            )
            .inner;

        let right_out = ui
            .allocate_ui_with_layout(
                Vec2::new(right_w, pane_h),
                Layout::top_down(Align::LEFT),
                |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(base_id.with("right"))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.set_width((right_w - 12.0).max(120.0));
                            add_right(ui)
                        })
                        .inner
                },
            )
            .inner;

        (left_out, right_out)
    })
    .inner
}

/// Persistent draft state for [`inline_clone_bar`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct InlineCloneState {
    pub open: bool,
    pub new_id: String,
    pub new_name: String,
}

impl InlineCloneState {
    /// Opens the inline clone prompt pre-populated with `id` and `name`.
    pub fn open_with(&mut self, id: impl Into<String>, name: impl Into<String>) {
        self.new_id = id.into();
        self.new_name = name.into();
        self.open = true;
    }

    /// Closes the inline clone prompt.
    pub fn close(&mut self) {
        self.open = false;
    }
}

/// Action emitted by [`inline_clone_bar`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InlineCloneAction {
    None,
    Confirm { id: String, name: String },
    Cancel,
}

/// Renders an inline clone-prompt bar when `state.open == true`, returning [`InlineCloneAction`].
pub fn inline_clone_bar(
    ui: &mut Ui,
    state: &mut InlineCloneState,
    noun: &str,
) -> InlineCloneAction {
    if !state.open {
        return InlineCloneAction::None;
    }

    let tok = ThemeTokens::from_ui(ui);
    let mut action = InlineCloneAction::None;

    egui::Frame::NONE
        .fill(tok.elevated_bg)
        .stroke(Stroke::new(1.0, tok.border_strong))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Clone {noun}:"));
                ui.label("ID:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_id)
                        .desired_width(150.0)
                        .hint_text("unique_id"),
                )
                .on_hover_text(format!(
                    "Unique filesystem-safe identifier for the cloned {noun}"
                ));
                ui.label("Name:");
                ui.add(
                    egui::TextEdit::singleline(&mut state.new_name)
                        .desired_width(210.0)
                        .hint_text("Display name"),
                )
                .on_hover_text(format!("Display name for the cloned {noun}"));

                let can_confirm =
                    !state.new_id.trim().is_empty() && !state.new_name.trim().is_empty();
                let confirm_resp = ui
                    .add_enabled_ui(can_confirm, |ui| primary_small_button(ui, "Create Clone"))
                    .inner
                    .on_hover_text(format!("Save the cloned editable {noun}"))
                    .on_disabled_hover_text("Enter both an ID and a Name to create a clone");
                if confirm_resp.clicked() {
                    action = InlineCloneAction::Confirm {
                        id: state.new_id.trim().to_string(),
                        name: state.new_name.trim().to_string(),
                    };
                    state.open = false;
                }

                if ui
                    .small_button("Cancel")
                    .on_hover_text("Dismiss clone prompt")
                    .clicked()
                {
                    state.open = false;
                    action = InlineCloneAction::Cancel;
                }
            });
        });

    action
}

/// Renders a theme-tokenized read-only built-in preset warning callout with a Clone action button.
///
/// Returns `true` if the Clone button was clicked.
pub fn read_only_builtin_banner(ui: &mut Ui, noun: &str, clone_button_label: &str) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let mut clicked = false;
    callout_banner(ui, BannerKind::Warn, None, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(format!("Built-in {noun} (read-only)"))
                    .strong()
                    .color(tok.warn_fg),
            );
            ui.label("— updated cleanly on app upgrades. Clone to customize.");
            if ui
                .small_button(clone_button_label)
                .on_hover_text(format!(
                    "Create an editable user copy of this built-in {noun}"
                ))
                .clicked()
            {
                clicked = true;
            }
        });
    });
    clicked
}

/// Renders an inline search field with vector `IconKind::Search` prefix and a clear `×` button
/// whenever `query` is non-empty. Returns `true` if `query` changed.
pub fn search_input(ui: &mut Ui, query: &mut String, placeholder: &str, width: f32) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        inline_icon(ui, IconKind::Search, tok.text_muted, 13.0);
        let clear_reserve = if query.is_empty() { 0.0 } else { 22.0 };
        let edit_w = (width - 18.0 - clear_reserve).max(48.0);
        if ui
            .add(
                egui::TextEdit::singleline(query)
                    .hint_text(placeholder)
                    .desired_width(edit_w),
            )
            .changed()
        {
            changed = true;
        }
        if !query.is_empty() && ui.small_button("×").on_hover_text("Clear search").clicked() {
            query.clear();
            changed = true;
        }
    });
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(760.0, 480.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn split_pane_and_read_only_banner_render_and_trigger_clone() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let (l, r) = split_pane_layout(
                    ui,
                    "test_split",
                    200.0,
                    240.0,
                    |ui| {
                        ui.label("Left list item");
                        1u8
                    },
                    |ui| {
                        assert!(!read_only_builtin_banner(
                            ui,
                            "machine preset",
                            "Clone to Customize",
                        ));
                        2u8
                    },
                );
                assert_eq!((l, r), (1, 2));
            });
        });
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());

        // Measure the exact Clone button center in a matching callout_banner layout
        let mut clone_btn_pos = Pos2::ZERO;
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let tok = ThemeTokens::from_ui(ui);
                callout_banner(ui, BannerKind::Warn, None, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new("Built-in machine (read-only)")
                                .strong()
                                .color(tok.warn_fg),
                        );
                        ui.label("— updated cleanly on app upgrades. Clone to customize.");
                        clone_btn_pos = ui.small_button("Clone").rect.center();
                    });
                });
            });
        });
        out.textures_delta.clear();

        // Warm-up frame with real read_only_builtin_banner, then click the exact button center
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                assert!(!read_only_builtin_banner(ui, "machine", "Clone"));
            });
        });
        out.textures_delta.clear();

        let mut clicked = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(clone_btn_pos),
                Event::PointerButton {
                    pos: clone_btn_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: clone_btn_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    clicked = read_only_builtin_banner(ui, "machine", "Clone");
                });
            },
        );
        out.textures_delta.clear();
        assert!(
            clicked,
            "expected clicking Clone button at {clone_btn_pos:?} in read_only_builtin_banner to return true"
        );
    }

    #[test]
    fn inline_clone_bar_handles_confirm_and_cancel() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Light);

        // Measure button centers with identical layout to inline_clone_bar
        let mut state = InlineCloneState::default();
        state.open_with("  custom_mill  ", "  Custom Mill  ");
        let mut confirm_pos = Pos2::ZERO;
        let mut cancel_pos = Pos2::ZERO;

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

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let tok = ThemeTokens::from_ui(ui);
                egui::Frame::NONE
                    .fill(tok.elevated_bg)
                    .stroke(Stroke::new(1.0, tok.border_strong))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.strong("Clone Machine:");
                            ui.label("ID:");
                            let mut id = state.new_id.clone();
                            ui.add(
                                egui::TextEdit::singleline(&mut id)
                                    .desired_width(150.0)
                                    .hint_text("unique_id"),
                            );
                            ui.label("Name:");
                            let mut nm = state.new_name.clone();
                            ui.add(
                                egui::TextEdit::singleline(&mut nm)
                                    .desired_width(210.0)
                                    .hint_text("Display name"),
                            );
                            confirm_pos = ui
                                .add_enabled_ui(true, |ui| primary_small_button(ui, "Create Clone"))
                                .inner
                                .rect
                                .center();
                            cancel_pos = ui.small_button("Cancel").rect.center();
                        });
                    });
            });
        });
        out.textures_delta.clear();

        // Warm-up frame on the real inline_clone_bar so egui registers its widget rects
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                assert_eq!(
                    inline_clone_bar(ui, &mut state, "Machine"),
                    InlineCloneAction::None
                );
            });
        });
        out.textures_delta.clear();

        // Click Confirm
        let mut observed = InlineCloneAction::None;
        let mut out = ctx.run_ui(headless_input(click(confirm_pos)), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                observed = inline_clone_bar(ui, &mut state, "Machine");
            });
        });
        out.textures_delta.clear();
        assert_eq!(
            observed,
            InlineCloneAction::Confirm {
                id: "custom_mill".to_string(),
                name: "Custom Mill".to_string(),
            }
        );
        assert!(!state.open);

        // Re-open and click Cancel
        state.open_with("m2", "Mill 2");
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let _ = inline_clone_bar(ui, &mut state, "Machine");
            });
        });
        out.textures_delta.clear();

        let mut cancel_obs = InlineCloneAction::None;
        let mut out = ctx.run_ui(headless_input(click(cancel_pos)), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                cancel_obs = inline_clone_bar(ui, &mut state, "Machine");
            });
        });
        out.textures_delta.clear();
        assert_eq!(cancel_obs, InlineCloneAction::Cancel);
        assert!(!state.open);
    }

    #[test]
    fn search_input_clear_button_clears_query() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let mut query = "endmill".to_string();
        let mut tight_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    let changed = search_input(ui, &mut query, "Filter tools…", 200.0);
                    assert!(!changed);
                    tight_rect = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();

        // Click clear '×' button at the tight right edge of search_input
        let clear_pos = Pos2::new(tight_rect.right() - 8.0, tight_rect.center().y);
        let mut changed = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(clear_pos),
                Event::PointerButton {
                    pos: clear_pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: clear_pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        changed = search_input(ui, &mut query, "Filter tools…", 200.0);
                    });
                });
            },
        );
        out.textures_delta.clear();
        assert!(changed, "expected Clear button click to report changed");
        assert!(query.is_empty(), "expected query to be cleared");
    }
}
