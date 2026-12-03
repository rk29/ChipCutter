//! Standardized desktop modal shell (`ModalShell`) and footer conventions.
//!
//! Enforces consistent Escape-to-close behavior, centered layout, optional scrollable body for
//! tall wizards on compact displays, and the Standard Desktop Footer Convention
//! (`[Cancel]  [Primary]` right-aligned).

use std::fmt::Debug;
use std::hash::Hash;

use egui::{Align, Align2, Id, Key, Layout, Ui};

use crate::widgets::pills::primary_button;

/// Standard action returned by [`modal_standard_footer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModalFooterAction {
    None,
    Primary,
    Cancel,
}

/// Builder for a standardized modal dialog window with consistent chrome, Escape handling,
/// optional scrollable body, and separated footer row.
pub struct ModalShell<'a> {
    id: Id,
    title: &'a str,
    default_size: Option<[f32; 2]>,
    min_size: Option<[f32; 2]>,
    max_size: Option<[f32; 2]>,
    fixed_width: Option<f32>,
    resizable: bool,
    close_on_escape: bool,
    scrollable_body: Option<Option<f32>>,
}

impl<'a> ModalShell<'a> {
    /// Creates a new modal shell with `close_on_escape = true` and `resizable = true`.
    pub fn new(id_salt: impl Hash + Debug, title: &'a str) -> Self {
        Self {
            id: Id::unique(id_salt),
            title,
            default_size: None,
            min_size: None,
            max_size: None,
            fixed_width: None,
            resizable: true,
            close_on_escape: true,
            scrollable_body: None,
        }
    }

    /// Sets the initial `[width, height]` of the modal window.
    pub fn default_size(mut self, size: [f32; 2]) -> Self {
        self.default_size = Some(size);
        self
    }

    /// Sets the minimum `[width, height]` of the modal window.
    pub fn min_size(mut self, size: [f32; 2]) -> Self {
        self.min_size = Some(size);
        self
    }

    /// Sets the maximum `[width, height]` of the modal window.
    #[cfg(test)]
    pub fn max_size(mut self, size: [f32; 2]) -> Self {
        self.max_size = Some(size);
        self
    }

    /// Fixes the inner content width to `width` pixels.
    pub fn fixed_width(mut self, width: f32) -> Self {
        self.fixed_width = Some(width);
        self
    }

    /// Controls whether the modal window is user-resizable.
    pub fn resizable(mut self, resizable: bool) -> Self {
        self.resizable = resizable;
        self
    }

    /// Controls whether pressing `Escape` closes the modal (defaults to `true`).
    #[cfg(test)]
    pub fn close_on_escape(mut self, close: bool) -> Self {
        self.close_on_escape = close;
        self
    }

    /// Wraps the modal body in a vertical `ScrollArea` (`auto_shrink([false, false])`) so tall
    /// forms and wizards never clip offscreen on 720p displays.
    pub fn scrollable_body(mut self, max_height: Option<f32>) -> Self {
        self.scrollable_body = Some(max_height);
        self
    }

    /// Renders the modal when `*open == true`, returning `Some((body_out, footer_out))`.
    ///
    /// Automatically handles the `keep_open` close-button dance and `Escape`-to-close (deferred
    /// when a text widget currently holds keyboard focus so Escape first cancels text editing).
    pub fn show<B, F>(
        self,
        ctx: &egui::Context,
        open: &mut bool,
        add_body: impl FnOnce(&mut Ui) -> B,
        add_footer: impl FnOnce(&mut Ui) -> F,
    ) -> Option<(B, F)> {
        if !*open {
            return None;
        }

        if self.close_on_escape
            && !ctx.egui_wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(Key::Escape))
        {
            *open = false;
            return None;
        }

        let mut keep_open = *open;
        let mut window = egui::Window::new(self.title)
            .id(self.id)
            .open(&mut keep_open)
            .collapsible(false)
            .resizable(self.resizable)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0]);

        if let Some(sz) = self.default_size {
            window = window.default_size(sz);
        }
        if let Some(sz) = self.min_size {
            window = window.min_size(sz);
        }
        if let Some(sz) = self.max_size {
            window = window.max_size(sz);
        }
        if let Some(w) = self.fixed_width {
            window = window.default_width(w);
        }

        let scroll_id = self.id.with("modal_body_scroll");
        let fixed_w = self.fixed_width;
        let scrollable_body = self.scrollable_body;

        let inner = window.show(ctx, |ui| {
            if let Some(w) = fixed_w {
                ui.set_min_width(w);
                ui.set_max_width(w);
            }

            let body_out = if let Some(max_h) = scrollable_body {
                let mut sa = egui::ScrollArea::vertical()
                    .id_salt(scroll_id)
                    .auto_shrink([false, false]);
                if let Some(h) = max_h {
                    sa = sa.max_height(h);
                }
                sa.show(ui, add_body).inner
            } else {
                add_body(ui)
            };

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(2.0);
            let footer_out = add_footer(ui);
            (body_out, footer_out)
        });

        *open = keep_open;
        inner.and_then(|r| r.inner)
    }
}

/// Renders a standardized horizontal modal footer with optional left-aligned info/secondary controls
/// and a right-aligned action cluster.
///
/// Note: `add_right` runs in `Layout::right_to_left(Align::Center)`, so emit the rightmost
/// (Primary) action first and secondary/Cancel buttons after it.
pub fn modal_footer(ui: &mut Ui, add_left: impl FnOnce(&mut Ui), add_right: impl FnOnce(&mut Ui)) {
    ui.horizontal(|ui| {
        add_left(ui);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add_right(ui);
        });
    });
}

/// Renders a standard desktop modal footer with `Cancel` immediately to the left of the rightmost
/// accent `Primary` button.
pub fn modal_standard_footer(
    ui: &mut Ui,
    primary_label: &str,
    primary_enabled: bool,
    cancel_label: &str,
) -> ModalFooterAction {
    let mut action = ModalFooterAction::None;
    modal_footer(
        ui,
        |_| {},
        |ui| {
            let primary_resp = ui
                .add_enabled_ui(primary_enabled, |ui| primary_button(ui, primary_label))
                .inner;
            if primary_resp.clicked() {
                action = ModalFooterAction::Primary;
            }
            if ui.button(cancel_label).clicked() {
                action = ModalFooterAction::Cancel;
            }
        },
    );
    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};
    use egui::{Event, Modifiers, PointerButton, Pos2, Rect, Vec2};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events,
            ..Default::default()
        }
    }

    #[test]
    fn modal_shell_closes_on_escape_and_renders_scrollable_body() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let mut open = true;

        // Frame 1: open with scrollable body
        let mut body_ran = false;
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            let res = ModalShell::new("test_modal_esc", "Test Wizard")
                .default_size([480.0, 320.0])
                .min_size([360.0, 240.0])
                .max_size([640.0, 520.0])
                .fixed_width(440.0)
                .resizable(false)
                .scrollable_body(Some(220.0))
                .show(
                    ui.ctx(),
                    &mut open,
                    |ui| {
                        body_ran = true;
                        for i in 0..25 {
                            ui.label(format!("Wizard item {i}"));
                        }
                        42usize
                    },
                    |ui| modal_standard_footer(ui, "Apply", true, "Cancel"),
                );
            assert_eq!(res, Some((42usize, ModalFooterAction::None)));
        });
        out.textures_delta.clear();
        assert!(open);
        assert!(body_ran);
        assert!(!out.shapes.is_empty());

        // Frame 2: Escape ignored when close_on_escape(false)
        let esc = vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }];
        let mut out = ctx.run_ui(headless_input(esc.clone()), |ui| {
            let res = ModalShell::new("test_modal_esc", "Test Wizard")
                .close_on_escape(false)
                .show(
                    ui.ctx(),
                    &mut open,
                    |_| (),
                    |ui| modal_standard_footer(ui, "Apply", true, "Cancel"),
                );
            assert!(res.is_some());
        });
        out.textures_delta.clear();
        assert!(open, "expected close_on_escape(false) to keep modal open");

        // Frame 3: press Escape with default close_on_escape(true) -> closes modal
        let mut out = ctx.run_ui(headless_input(esc), |ui| {
            let res = ModalShell::new("test_modal_esc", "Test Wizard").show(
                ui.ctx(),
                &mut open,
                |_| (),
                |ui| modal_standard_footer(ui, "Apply", true, "Cancel"),
            );
            assert_eq!(res, None);
        });
        out.textures_delta.clear();
        assert!(!open, "expected Escape to close ModalShell");
    }

    #[test]
    fn modal_standard_footer_fires_primary_and_cancel_actions() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Light);
        let mut open = true;
        let mut footer_rect = Rect::NOTHING;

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

        // Run 2 warm-up frames so anchored Window settles its exact position
        for _ in 0..2 {
            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                ModalShell::new("test_modal_footer", "Confirm Action")
                    .fixed_width(360.0)
                    .resizable(false)
                    .show(
                        ui.ctx(),
                        &mut open,
                        |ui| {
                            ui.label("Proceed with operation?");
                        },
                        |ui| {
                            let r = ui.horizontal(|ui| {
                                modal_standard_footer(ui, "Confirm", true, "Cancel")
                            });
                            footer_rect = r.response.rect;
                            r.inner
                        },
                    );
            });
            out.textures_delta.clear();
        }

        // Rightmost button is "Confirm" (~64px wide), immediately to its left is "Cancel" (~58px)
        let primary_pos = Pos2::new(footer_rect.right() - 24.0, footer_rect.center().y);
        let cancel_pos = Pos2::new(footer_rect.right() - 96.0, footer_rect.center().y);
        assert!(primary_pos.x > cancel_pos.x);

        // Click Primary
        let mut observed = ModalFooterAction::None;
        let mut out = ctx.run_ui(headless_input(click(primary_pos)), |ui| {
            if let Some((_, act)) = ModalShell::new("test_modal_footer", "Confirm Action")
                .fixed_width(360.0)
                .resizable(false)
                .show(
                    ui.ctx(),
                    &mut open,
                    |ui| {
                        ui.label("Proceed with operation?");
                    },
                    |ui| {
                        ui.horizontal(|ui| modal_standard_footer(ui, "Confirm", true, "Cancel"))
                            .inner
                    },
                )
            {
                observed = act;
            }
        });
        out.textures_delta.clear();
        assert_eq!(observed, ModalFooterAction::Primary);

        // Click Cancel
        observed = ModalFooterAction::None;
        let mut out = ctx.run_ui(headless_input(click(cancel_pos)), |ui| {
            if let Some((_, act)) = ModalShell::new("test_modal_footer", "Confirm Action")
                .fixed_width(360.0)
                .resizable(false)
                .show(
                    ui.ctx(),
                    &mut open,
                    |ui| {
                        ui.label("Proceed with operation?");
                    },
                    |ui| {
                        ui.horizontal(|ui| modal_standard_footer(ui, "Confirm", true, "Cancel"))
                            .inner
                    },
                )
            {
                observed = act;
            }
        });
        out.textures_delta.clear();
        assert_eq!(observed, ModalFooterAction::Cancel);
    }
}
