//! Fixed-height top workspace tab bar rendered directly below `chip_toolbar` whenever at least one
//! [`crate::app::tabs::WorkspaceTab`] is open.
//!
//! Guardrails:
//! - Exact fixed height [`PROJECT_TAB_BAR_HEIGHT`] (`28.0 px`) across 1..N tabs of all 4 document
//!   kinds (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`) and both Dark and
//!   Light themes (`<= 1.0 px` drift over 10+ frames).
//! - Hidden automatically when `tabs.is_empty()` so the embedded Welcome View occupies
//!   `egui::CentralPanel` without an empty tab strip.
//! - Strictly zero exotic Unicode glyphs: uses plain ASCII (`[M]`, `[P]`, `[NC]`, `*`, `x`, `+`)
//!   and vector painting.

use egui::{CornerRadius, FontId, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2};

use crate::{
    app::{ChipCutterApp, machine_post_tabs::TabKind, tabs::TabId},
    theme::ThemeTokens,
    widgets::truncate_ellipsis,
};

/// Stable `egui::Id` salt for the docked top project tab bar panel.
pub const PROJECT_TAB_BAR_PANEL_ID: &str = "chip_project_tab_bar";

/// Fixed single-row height of the top project tab bar in logical pixels.
pub const PROJECT_TAB_BAR_HEIGHT: f32 = 28.0;

const MAX_TAB_TITLE_CHARS: usize = 24;
const TAB_PILL_HEIGHT: f32 = 22.0;

#[derive(Debug, Clone, Copy)]
enum TabBarAction {
    Focus(TabId),
    Close(TabId),
    CloseOthers(TabId),
    CloseAll,
    NewTab,
}

impl ChipCutterApp {
    /// Renders the top workspace tab bar directly below `chip_toolbar` whenever at least one tab is
    /// open. Returns without allocating a panel when `tabs.is_empty()` (Welcome View active).
    pub(crate) fn draw_project_tab_bar(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        if self.tab_manager.is_welcome_view() {
            return;
        }

        let tok = ThemeTokens::for_theme(self.theme);
        let tab_count = self.tab_manager.tabs.len();
        let active_idx = self.tab_manager.active_tab_idx;

        let tab_items: Vec<(TabId, TabKind, String, String, bool, bool)> = self
            .tab_manager
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| {
                (
                    tab.id,
                    tab.kind(),
                    truncate_ellipsis(&tab.display_title(), MAX_TAB_TITLE_CHARS),
                    tab.tooltip_text(),
                    tab.is_dirty(),
                    active_idx == Some(idx),
                )
            })
            .collect();

        let mut action: Option<TabBarAction> = None;

        egui::Panel::top(PROJECT_TAB_BAR_PANEL_ID)
            .exact_size(PROJECT_TAB_BAR_HEIGHT)
            .resizable(false)
            .frame(
                egui::Frame::NONE
                    .fill(tok.menubar_bg)
                    .stroke(Stroke::new(1.0, tok.border))
                    .inner_margin(Margin::symmetric(6, 3)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);

                    let new_btn_w = 26.0_f32;
                    let scroll_max_w = (ui.available_width() - new_btn_w - 6.0).max(80.0);

                    egui::ScrollArea::horizontal()
                        .id_salt("chip_project_tab_scroll")
                        .max_width(scroll_max_w)
                        .max_height(TAB_PILL_HEIGHT)
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 0.0);
                                for (id, kind, title, tooltip, dirty, is_active) in &tab_items {
                                    if let Some(act) = draw_tab_pill(
                                        ui, &tok, *id, *kind, title, tooltip, *dirty, *is_active,
                                        tab_count,
                                    ) {
                                        action = Some(act);
                                    }
                                }
                            });
                        });

                    // Trailing `+` New Tab button (plain ASCII `+`, fixed height).
                    let new_btn = ui
                        .add_sized(
                            Vec2::new(22.0, TAB_PILL_HEIGHT),
                            egui::Button::new(
                                egui::RichText::new("+")
                                    .strong()
                                    .size(13.0)
                                    .color(tok.text_primary),
                            )
                            .fill(tok.toolbar_bg)
                            .stroke(Stroke::new(1.0, tok.border))
                            .corner_radius(CornerRadius::same(4)),
                        )
                        .on_hover_text("New Project Tab (Ctrl+T)");
                    if new_btn.clicked() {
                        action = Some(TabBarAction::NewTab);
                    }
                });
            });

        if let Some(act) = action {
            match act {
                TabBarAction::Focus(id) => {
                    let _ = self.switch_to_tab(id);
                }
                TabBarAction::Close(id) => {
                    self.request_close_tab(id);
                }
                TabBarAction::CloseOthers(id) => {
                    self.request_close_other_tabs(id);
                }
                TabBarAction::CloseAll => {
                    self.request_close_all_tabs();
                }
                TabBarAction::NewTab => {
                    self.open_new_blank_tab("Untitled Job");
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tab_pill(
    ui: &mut egui::Ui,
    tok: &ThemeTokens,
    id: TabId,
    kind: TabKind,
    title: &str,
    tooltip: &str,
    dirty: bool,
    is_active: bool,
    tab_count: usize,
) -> Option<TabBarAction> {
    let mut action = None;
    let display_label = if dirty {
        format!("{title} *")
    } else {
        title.to_string()
    };

    let font_id = FontId::proportional(11.5);
    let text_color = if is_active {
        tok.text_primary
    } else {
        tok.text_muted
    };
    let galley = ui
        .painter()
        .layout_no_wrap(display_label, font_id, text_color);
    let close_galley =
        ui.painter()
            .layout_no_wrap("x".to_string(), FontId::proportional(10.5), tok.text_muted);

    let badge_galley = kind.badge_label().map(|badge| {
        let badge_fg = match kind {
            TabKind::MachineDefinition => tok.info_fg,
            TabKind::PostProfile => tok.clean_fg,
            TabKind::ToolLibrary => tok.accent,
            TabKind::GCodeBackplot => tok.warn_fg,
            TabKind::CamProject => tok.text_secondary,
        };
        (
            ui.painter()
                .layout_no_wrap(badge.to_string(), FontId::monospace(10.0), badge_fg),
            badge_fg,
        )
    });

    let pad_l = 7.0_f32;
    let pad_r = 5.0_f32;
    let gap = 6.0_f32;
    let close_box = 15.0_f32;
    let badge_w = badge_galley.as_ref().map_or(0.0, |(g, _)| g.size().x + 5.0);
    let total_w = (pad_l + badge_w + galley.size().x + gap + close_box + pad_r).clamp(80.0, 260.0);

    let (pill_rect, pill_resp) =
        ui.allocate_exact_size(Vec2::new(total_w, TAB_PILL_HEIGHT), Sense::click());

    let close_rect = Rect::from_center_size(
        Pos2::new(
            pill_rect.right() - pad_r - close_box * 0.5,
            pill_rect.center().y,
        ),
        Vec2::splat(close_box),
    );
    let close_resp = ui.interact(
        close_rect,
        ui.scope_id().with(("chip_tab_close", id.0)),
        Sense::click(),
    );

    let bg = if is_active {
        tok.panel_bg
    } else if pill_resp.hovered() || close_resp.hovered() {
        tok.elevated_bg
    } else {
        tok.toolbar_bg
    };
    let border_col = if is_active { tok.accent } else { tok.border };

    let painter = ui.painter();
    painter.rect(
        pill_rect,
        CornerRadius::same(4),
        bg,
        Stroke::new(1.0, border_col),
        StrokeKind::Inside,
    );

    if is_active {
        let accent_bar = Rect::from_min_max(
            Pos2::new(pill_rect.left() + 2.0, pill_rect.top()),
            Pos2::new(pill_rect.right() - 2.0, pill_rect.top() + 2.0),
        );
        painter.rect_filled(accent_bar, CornerRadius::same(1), tok.accent);
    }

    let mut cursor_x = pill_rect.left() + pad_l;
    if let Some((bg_galley, badge_fg)) = badge_galley {
        let badge_pos = Pos2::new(cursor_x, pill_rect.center().y - bg_galley.size().y * 0.5);
        let bw = bg_galley.size().x;
        painter.galley(badge_pos, bg_galley, badge_fg);
        cursor_x += bw + 5.0;
    }

    let text_pos = Pos2::new(cursor_x, pill_rect.center().y - galley.size().y * 0.5);
    painter.galley(text_pos, galley, text_color);

    if close_resp.hovered() {
        painter.rect_filled(close_rect, CornerRadius::same(3), tok.error_bg);
    }
    let close_color = if close_resp.hovered() {
        tok.error_fg
    } else {
        tok.text_muted
    };
    let close_pos = Pos2::new(
        close_rect.center().x - close_galley.size().x * 0.5,
        close_rect.center().y - close_galley.size().y * 0.5 - 0.5,
    );
    painter.galley(close_pos, close_galley, close_color);

    let close_resp = close_resp.on_hover_text("Close Tab (Ctrl+W)");
    let pill_resp = pill_resp.on_hover_text(tooltip);

    if close_resp.clicked() || pill_resp.middle_clicked() {
        action = Some(TabBarAction::Close(id));
    } else if pill_resp.clicked() {
        action = Some(TabBarAction::Focus(id));
    }

    pill_resp.context_menu(|ui| {
        if ui.button("Close Tab").clicked() {
            action = Some(TabBarAction::Close(id));
            ui.close();
        }
        if ui
            .add_enabled(tab_count > 1, egui::Button::new("Close Other Tabs"))
            .clicked()
        {
            action = Some(TabBarAction::CloseOthers(id));
            ui.close();
        }
        if ui.button("Close All Tabs").clicked() {
            action = Some(TabBarAction::CloseAll);
            ui.close();
        }
    });

    action
}
