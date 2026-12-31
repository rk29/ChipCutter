//! Interactive G-Code Listing & docked compact Playback Scrubber Bar for dedicated `[NC]`
//! Backplot workspace tabs (`panels/backplot_listing.rs`).
//!
//! Features:
//! - Case-insensitive G-code text search with match counter, `Prev`/`Next` match jump, and clear
//! - `Prev Issue` / `Next Issue` navigation synchronized with Diagnostics and 3D playback cursor
//! - Virtualized `ScrollArea::show_rows` listing with line numbers, ASCII gutter severity badges
//!   (`[!]`, `[WRN]`, `-->`), `ThemeTokens`-only syntax-accented G/M/axis/comment words, and
//!   click-line-to-scrub
//! - Docked bottom Playback Scrubber & Display Bar (`Play/Pause`, `Prev Move`, `Next Move`,
//!   timeline slider, speed selector `0.25x-16x`, and `Stock` / `Heatmap` / `Trail` toggles)

use std::collections::{HashMap, HashSet};

use egui::{CornerRadius, FontId, Margin, Sense, Stroke, TextFormat, text::LayoutJob};

use crate::{
    app::backplot::BackplotSessionState,
    panels::simulation::SimStockDisplayMode,
    theme::ThemeTokens,
    widgets::{BadgeTone, badge_pill, code_frame, truncate_ellipsis},
};

/// Playback speed presets available in the docked Backplot playback bar (`0.25x` to `16x`).
pub const BACKPLOT_SPEED_PRESETS: &[(f64, &str)] = &[
    (0.25, "0.25x"),
    (0.5, "0.5x"),
    (1.0, "1x"),
    (2.0, "2x"),
    (4.0, "4x"),
    (8.0, "8x"),
    (16.0, "16x"),
];

/// Actions emitted by [`show_backplot_listing_ui`] back to the owning workspace controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackplotListingAction {
    /// User clicked a 1-based G-code line to scrub the 3D cutter & stock to that move.
    SelectLine(usize),
    /// User stepped to the previous (`-1`) or next (`+1`) verification diagnostic issue.
    StepIssue(isize),
    /// User stepped the playback cursor to the previous (`-1`) or next (`+1`) motion segment.
    StepMove(isize),
    /// User toggled playback Play / Pause.
    TogglePlay,
}

/// Renders the Interactive G-Code Listing paired at the bottom with the docked compact
/// Playback Scrubber & Display Bar.
pub fn show_backplot_listing_ui(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    show_toolpath_trail: Option<&mut bool>,
) -> Option<BackplotListingAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action: Option<BackplotListingAction> = None;

    // 1. Header: filename, line count, active line indicator
    ui.horizontal_wrapped(|ui| {
        ui.strong(truncate_ellipsis(&backplot.source_label, 28));
        ui.weak(format!("({} lines)", backplot.raw_lines.len()));
        if let Some(ln) = backplot.active_line {
            ui.monospace(format!("Active: Line {ln}"));
        }
    });

    // 2. Search input + match navigation + Prev/Next Issue buttons
    let matching_lines = backplot.search_matching_lines();
    let match_set: HashSet<usize> = matching_lines.iter().copied().collect();
    let issue_lines = backplot.diagnostic_source_lines();

    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        let search_id = ui.make_persistent_id("backplot_listing_search_input");
        let search_resp = ui.add(
            egui::TextEdit::singleline(&mut backplot.search_query)
                .id(search_id)
                .desired_width(136.0)
                .hint_text("Search G-code..."),
        );
        if backplot.clear_search_focus_request {
            backplot.clear_search_focus_request = false;
            if search_resp.has_focus() {
                search_resp.surrender_focus();
            }
        }
        backplot.search_has_focus = search_resp.has_focus();

        if search_resp.changed() {
            backplot.search_match_idx = 0;
            if let Some(&first_ln) = matching_lines.first() {
                backplot.scroll_to_line_request = Some(first_ln);
            }
        }

        if !backplot.search_query.trim().is_empty() {
            let match_count = matching_lines.len();
            if match_count > 0 {
                let idx = backplot.search_match_idx.min(match_count - 1);
                backplot.search_match_idx = idx;
                ui.weak(format!("{}/{match_count}", idx + 1));
                if ui
                    .small_button("<")
                    .on_hover_text("Previous Search Match")
                    .clicked()
                {
                    let next_idx = if idx == 0 { match_count - 1 } else { idx - 1 };
                    backplot.search_match_idx = next_idx;
                    backplot.scroll_to_line_request = Some(matching_lines[next_idx]);
                }
                if ui
                    .small_button(">")
                    .on_hover_text("Next Search Match")
                    .clicked()
                {
                    let next_idx = (idx + 1) % match_count;
                    backplot.search_match_idx = next_idx;
                    backplot.scroll_to_line_request = Some(matching_lines[next_idx]);
                }
            } else {
                ui.weak("0 matches");
            }
            if ui
                .small_button("Clear")
                .on_hover_text("Clear G-code search (Esc)")
                .clicked()
            {
                backplot.clear_search();
            }
        }
    });

    ui.horizontal_wrapped(|ui| {
        let has_issues = !issue_lines.is_empty();
        if ui
            .add_enabled(has_issues, egui::Button::new("Prev Issue").small())
            .on_hover_text("Jump to previous parse or volumetric verification diagnostic")
            .clicked()
        {
            action = Some(BackplotListingAction::StepIssue(-1));
        }
        if ui
            .add_enabled(has_issues, egui::Button::new("Next Issue").small())
            .on_hover_text("Jump to next parse or volumetric verification diagnostic")
            .clicked()
        {
            action = Some(BackplotListingAction::StepIssue(1));
        }
        if has_issues {
            badge_pill(
                ui,
                &format!("{} issue(s)", issue_lines.len()),
                if backplot.critical_error_count() > 0 {
                    BadgeTone::Error
                } else {
                    BadgeTone::Warn
                },
            );
        } else if backplot.last_report.is_some() {
            badge_pill(ui, "0 issues", BadgeTone::Clean);
        }
    });

    ui.separator();

    // Reserve fixed height at the bottom for the docked Playback Scrubber & Display Bar
    let scrubber_bar_h = 96.0_f32;
    let listing_h = (ui.available_height() - scrubber_bar_h - 6.0).max(80.0);

    // 3. Virtualized interactive G-code listing
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), listing_h),
        egui::Layout::top_down(egui::Align::LEFT),
        |ui| {
            ui.set_max_height(listing_h);
            if backplot.raw_lines.is_empty() {
                ui.weak("No G-code lines loaded.");
                return;
            }

            let line_severity = build_line_severity_map(backplot);
            let row_h = ui.text_style_height(&egui::TextStyle::Monospace).max(16.0) + 2.0;
            let total_rows = backplot.raw_lines.len();
            let scroll_target = backplot.scroll_to_line_request.take();

            code_frame(ui, |ui| {
                let mut scroll = egui::ScrollArea::both()
                    .id_salt("backplot_interactive_listing_scroll")
                    .max_height((listing_h - 12.0).max(48.0))
                    .auto_shrink([false, false]);
                if let Some(target_line) = scroll_target {
                    let row_idx = target_line
                        .saturating_sub(1)
                        .min(total_rows.saturating_sub(1));
                    let offset_y = (row_idx.saturating_sub(3) as f32) * row_h;
                    scroll = scroll.vertical_scroll_offset(offset_y);
                }

                scroll.show_rows(ui, row_h, total_rows, |ui, range| {
                    for idx in range {
                        let line_num = idx + 1;
                        let line_text = &backplot.raw_lines[idx];
                        let is_active = backplot.active_line == Some(line_num);
                        let is_match = match_set.contains(&line_num);
                        let diag_info = line_severity.get(&line_num);

                        let desired = egui::vec2(ui.available_width().max(240.0), row_h);
                        let (row_rect, resp) = ui.allocate_exact_size(desired, Sense::click());
                        if ui.is_rect_visible(row_rect) {
                            if is_active {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(2),
                                    tok.accent_soft,
                                );
                            } else if is_match {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(2),
                                    tok.info_bg,
                                );
                            } else if let Some((is_err, _)) = diag_info {
                                let bg = if *is_err { tok.error_bg } else { tok.warn_bg };
                                ui.painter()
                                    .rect_filled(row_rect, CornerRadius::same(2), bg);
                            } else if resp.hovered() {
                                ui.painter().rect_filled(
                                    row_rect,
                                    CornerRadius::same(2),
                                    tok.elevated_bg,
                                );
                            }

                            let font = FontId::monospace(12.0);
                            let gutter_x = row_rect.left() + 4.0;
                            let text_y = row_rect.center().y;

                            let (badge, badge_color) = match diag_info {
                                Some((true, _)) => ("[!]  ", tok.error_fg),
                                Some((false, _)) => ("[WRN]", tok.warn_fg),
                                None if is_active => ("-->  ", tok.accent),
                                None => ("     ", tok.text_muted),
                            };
                            ui.painter().text(
                                egui::pos2(gutter_x, text_y),
                                egui::Align2::LEFT_CENTER,
                                badge,
                                font.clone(),
                                badge_color,
                            );

                            let lnum_str = format!("{line_num:>5} ");
                            ui.painter().text(
                                egui::pos2(gutter_x + 42.0, text_y),
                                egui::Align2::LEFT_CENTER,
                                lnum_str,
                                font.clone(),
                                tok.text_muted,
                            );

                            let job = syntax_accent_gcode_line(line_text, &tok, font, is_active);
                            let galley = ui.painter().layout_job(job);
                            let code_pos = egui::pos2(
                                gutter_x + 92.0,
                                row_rect.center().y - galley.size().y * 0.5,
                            );
                            ui.painter().galley(code_pos, galley, tok.text_primary);
                        }

                        if let Some((_, msg)) = diag_info {
                            resp.clone().on_hover_text(msg);
                        }
                        if resp.clicked() {
                            action = Some(BackplotListingAction::SelectLine(line_num));
                        }
                    }
                });
            });
        },
    );

    ui.add_space(4.0);

    // 4. Docked compact Playback Scrubber & Display Bar
    let playback_act = draw_backplot_playback_scrubber_bar(ui, backplot, show_toolpath_trail);
    if action.is_none() {
        action = playback_act;
    }

    action
}

/// Renders the compact Playback Scrubber & Display Bar docked below the G-code listing
/// (also reusable inside `WorkspacePane::SimulationTimeline` for pre-existing backplot pane
/// queries).
pub fn draw_backplot_playback_scrubber_bar(
    ui: &mut egui::Ui,
    backplot: &mut BackplotSessionState,
    show_toolpath_trail: Option<&mut bool>,
) -> Option<BackplotListingAction> {
    let tok = ThemeTokens::from_ui(ui);
    let mut action = None;
    let has_sim = backplot.sim_panel.active_result.is_some();
    let total_sec = backplot
        .sim_panel
        .active_result
        .as_ref()
        .map_or(0.0, |r| r.timeline.total_time_sec);

    egui::Frame::NONE
        .fill(tok.card_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 5))
        .show(ui, |ui| {
            // Row 1: Transport controls + Speed selector + Time readout
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let play_lbl = if backplot.sim_panel.is_playing {
                    "Pause"
                } else {
                    "Play"
                };
                if ui
                    .add_enabled(has_sim, egui::Button::new(play_lbl).small())
                    .on_hover_text("Toggle playback (Space)")
                    .clicked()
                {
                    action = Some(BackplotListingAction::TogglePlay);
                }
                if ui
                    .add_enabled(has_sim, egui::Button::new("Prev Move").small())
                    .on_hover_text("Step back one toolpath move (Left Arrow)")
                    .clicked()
                {
                    action = Some(BackplotListingAction::StepMove(-1));
                }
                if ui
                    .add_enabled(has_sim, egui::Button::new("Next Move").small())
                    .on_hover_text("Step forward one toolpath move (Right Arrow)")
                    .clicked()
                {
                    action = Some(BackplotListingAction::StepMove(1));
                }

                let cur_speed_lbl = BACKPLOT_SPEED_PRESETS
                    .iter()
                    .min_by(|a, b| {
                        (a.0 - backplot.sim_panel.speed_multiplier)
                            .abs()
                            .total_cmp(&(b.0 - backplot.sim_panel.speed_multiplier).abs())
                    })
                    .map_or("1x", |(_, lbl)| *lbl);
                egui::ComboBox::from_id_salt("bp_playback_speed_combo")
                    .width(56.0)
                    .selected_text(cur_speed_lbl)
                    .show_ui(ui, |ui| {
                        for &(mult, lbl) in BACKPLOT_SPEED_PRESETS {
                            ui.selectable_value(
                                &mut backplot.sim_panel.speed_multiplier,
                                mult,
                                lbl,
                            );
                        }
                    });

                ui.monospace(format!(
                    "{:.1}s / {:.1}s",
                    backplot.sim_panel.current_time_sec, total_sec
                ));
            });

            // Row 2: Scrubber slider
            if total_sec > 1e-6 {
                let resp = ui.add(
                    egui::Slider::new(&mut backplot.sim_panel.current_time_sec, 0.0..=total_sec)
                        .show_value(false),
                );
                if resp.changed() {
                    backplot.sim_panel.is_playing = false;
                    backplot.sync_active_line_from_scrubber();
                }
            } else if backplot.worker_in_flight {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak("Verifying G-code...");
                });
            } else {
                ui.weak("No simulated motion spans.");
            }

            // Row 3: Compact display toggles (Stock, Heatmap, Trail)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.checkbox(&mut backplot.sim_panel.show_machined_stock, "Stock")
                    .on_hover_text("Show simulated remaining 3D stock");

                let mut heatmap_on =
                    backplot.sim_panel.stock_display_mode == SimStockDisplayMode::ErrorHeatmap;
                if ui
                    .checkbox(&mut heatmap_on, "Heatmap")
                    .on_hover_text("Toggle signed deviation error heatmap against Target CAD")
                    .changed()
                {
                    backplot.sim_panel.stock_display_mode = if heatmap_on {
                        SimStockDisplayMode::ErrorHeatmap
                    } else {
                        SimStockDisplayMode::ByOperation
                    };
                }

                if let Some(show_tp) = show_toolpath_trail {
                    let mut trail_on = *show_tp && backplot.sim_panel.trail_up_to_cutter;
                    if ui
                        .checkbox(&mut trail_on, "Trail")
                        .on_hover_text("Limit visible 3D toolpath trail up to the active cutter")
                        .changed()
                    {
                        backplot.sim_panel.trail_up_to_cutter = trail_on;
                        if trail_on {
                            *show_tp = true;
                        }
                    }
                } else {
                    ui.checkbox(&mut backplot.sim_panel.trail_up_to_cutter, "Trail")
                        .on_hover_text("Limit visible 3D toolpath trail up to the active cutter");
                }
            });
        });

    action
}

fn build_line_severity_map(backplot: &BackplotSessionState) -> HashMap<usize, (bool, String)> {
    let mut line_severity: HashMap<usize, (bool, String)> = HashMap::new();
    let Some(rep) = &backplot.last_report else {
        return line_severity;
    };
    for d in &rep.parse_diagnostics {
        let is_err = matches!(d.severity, chip_gcode::ParseSeverity::Error);
        let entry = line_severity
            .entry(d.line)
            .or_insert_with(|| (is_err, String::new()));
        entry.0 |= is_err;
        if !entry.1.is_empty() {
            entry.1.push('\n');
        }
        entry.1.push_str(&format!(
            "[{}] {}",
            d.severity.label().to_ascii_uppercase(),
            d.message
        ));
    }
    if let Some(sim) = &rep.sim_result {
        for d in &sim.diagnostics {
            if let Some(ln) = d.source_line {
                let is_err = matches!(d.severity, chip_sim::SimSeverity::CriticalError);
                let entry = line_severity
                    .entry(ln)
                    .or_insert_with(|| (is_err, String::new()));
                entry.0 |= is_err;
                if !entry.1.is_empty() {
                    entry.1.push('\n');
                }
                entry.1.push_str(&format!(
                    "{} {}: {}",
                    d.severity.badge(),
                    d.kind.label(),
                    d.message
                ));
            }
        }
    }
    line_severity
}

/// Builds a `ThemeTokens`-colored [`LayoutJob`] highlighting G/M words, axis coordinates,
/// feed/spindle/tool words, and comments (`(...)` / `; ...`) without any raw RGB colors.
fn syntax_accent_gcode_line(
    line: &str,
    tok: &ThemeTokens,
    font_id: FontId,
    is_active: bool,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;

    let default_col = if is_active {
        tok.text_primary
    } else {
        tok.text_secondary
    };

    while i < len {
        let b = bytes[i];
        // Semicolon comment to end of line
        if b == b';' {
            job.append(
                &line[i..],
                0.0,
                TextFormat::simple(font_id.clone(), tok.text_muted),
            );
            break;
        }
        // Parenthetical comment `(...)`
        if b == b'(' {
            let start = i;
            i += 1;
            while i < len && bytes[i] != b')' {
                i += 1;
            }
            if i < len {
                i += 1;
            }
            job.append(
                &line[start..i],
                0.0,
                TextFormat::simple(font_id.clone(), tok.text_muted),
            );
            continue;
        }
        // Whitespace
        if b.is_ascii_whitespace() {
            let start = i;
            while i < len && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            job.append(
                &line[start..i],
                0.0,
                TextFormat::simple(font_id.clone(), default_col),
            );
            continue;
        }
        // Word token (letter followed by digits/sign/dot)
        if b.is_ascii_alphabetic() {
            let start = i;
            let letter = b.to_ascii_uppercase();
            i += 1;
            while i < len
                && (bytes[i].is_ascii_digit()
                    || bytes[i] == b'.'
                    || bytes[i] == b'+'
                    || bytes[i] == b'-')
            {
                i += 1;
            }
            let color = match letter {
                b'G' => tok.accent,
                b'M' => tok.warn_fg,
                b'T' | b'S' | b'F' => tok.clean_fg,
                b'X' | b'Y' | b'Z' | b'A' | b'B' | b'C' | b'I' | b'J' | b'K' | b'R' => tok.info_fg,
                b'N' => tok.text_muted,
                _ => default_col,
            };
            job.append(
                &line[start..i],
                0.0,
                TextFormat::simple(font_id.clone(), color),
            );
            continue;
        }
        // Fallback single UTF-8 character
        let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
        job.append(
            &line[i..i + ch_len],
            0.0,
            TextFormat::simple(font_id.clone(), default_col),
        );
        i += ch_len;
    }

    job
}
