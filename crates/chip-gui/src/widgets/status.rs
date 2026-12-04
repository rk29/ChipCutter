//! Simulation verification status badge, diagnostic status rows, quantitative metrology summary
//! formatting, monospace code frames, timed clipboard copy feedback, and Unicode ellipsis truncation.

use std::fmt::Debug;
use std::hash::Hash;
use std::time::{Duration, Instant};

use chip_math::{DisplayUnit, MM_PER_INCH};
use egui::{
    CornerRadius, FontId, Margin, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::{
    theme::ThemeTokens,
    widgets::{IconKind, StatusBadgeKind, paint_icon, status_badge_icon},
};

/// Renders a clickable semantic simulation verification status pill covering all three states:
/// - Critical crashes/gouges (`critical_error_count > 0`) — Error tone
/// - Stale simulation (`!is_verified_up_to_date`) — Dirty tone
/// - Clean & current (`is_verified_up_to_date && critical_error_count == 0`) — Clean tone
pub fn sim_verification_badge(
    ui: &mut Ui,
    is_verified_up_to_date: bool,
    critical_error_count: usize,
    on_click_tooltip: Option<&str>,
) -> Response {
    let tok = ThemeTokens::from_ui(ui);
    let (status_kind, bg, border, fg, label) = if critical_error_count > 0 {
        let noun = if critical_error_count == 1 {
            "Crash/Gouge"
        } else {
            "Crashes/Gouges"
        };
        (
            StatusBadgeKind::Error,
            tok.error_bg,
            tok.error_border,
            tok.error_fg,
            format!("{critical_error_count} {noun}"),
        )
    } else if !is_verified_up_to_date {
        (
            StatusBadgeKind::Dirty,
            tok.dirty_bg,
            tok.dirty_border,
            tok.dirty_fg,
            "Sim Stale".to_string(),
        )
    } else {
        (
            StatusBadgeKind::Clean,
            tok.clean_bg,
            tok.clean_border,
            tok.clean_fg,
            "Verified Crash-Free".to_string(),
        )
    };

    let font = FontId::proportional(11.5);
    let icon_sz = 13.0_f32;
    let pad_x = 7.0_f32;
    let height = 21.0_f32;
    let galley = ui.painter().layout_no_wrap(label.clone(), font.clone(), fg);
    let total_w = pad_x * 2.0 + icon_sz + 5.0 + galley.size().x;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(total_w, height), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let draw_border = if hovered { fg } else { border };
        ui.painter().rect(
            rect,
            CornerRadius::same(5),
            bg,
            Stroke::new(1.0, draw_border),
            StrokeKind::Inside,
        );
        let icon_rect = Rect::from_min_size(
            Pos2::new(rect.left() + pad_x, rect.center().y - icon_sz * 0.5),
            Vec2::splat(icon_sz),
        );
        paint_icon(
            ui.painter(),
            icon_rect,
            IconKind::for_status(status_kind),
            fg,
        );
        ui.painter().text(
            Pos2::new(icon_rect.right() + 5.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            font,
            fg,
        );
    }

    if let Some(tip) = on_click_tooltip {
        resp.on_hover_text(tip)
    } else {
        resp
    }
}

/// Renders a single diagnostic status row with a procedural status badge icon and themed label.
pub fn status_row(ui: &mut Ui, kind: StatusBadgeKind, text: &str) {
    let tok = ThemeTokens::from_ui(ui);
    let fg = match kind {
        StatusBadgeKind::Clean => tok.clean_fg,
        StatusBadgeKind::Dirty => tok.dirty_fg,
        StatusBadgeKind::Error => tok.error_fg,
        StatusBadgeKind::NeedsRepick => tok.warn_fg,
        StatusBadgeKind::Suppressed => tok.suppressed_fg,
    };
    ui.horizontal_wrapped(|ui| {
        status_badge_icon(ui, kind, None);
        ui.colored_label(fg, text);
    });
}

/// Formats a concise single-line quantitative metrology summary for a [`chip_stock::StockErrorReport`]
/// in `unit` (`mm`/`mm³` or `in`/`in³`).
pub fn format_error_report_summary(
    report: &chip_stock::StockErrorReport,
    unit: DisplayUnit,
) -> String {
    if let Some(stub_mm3) = report.holding_stub_volume_mm3 {
        let part_ex_mm3 = report
            .part_excess_volume_mm3
            .unwrap_or_else(|| (report.excess_volume_mm3 - stub_mm3).max(0.0));
        let part_err_vol_mm3 = part_ex_mm3 + report.gouge_volume_mm3;
        let part_err_pct = if report.target_volume_mm3 > 1e-6 {
            100.0 * part_err_vol_mm3 / report.target_volume_mm3
        } else {
            0.0
        };
        return match unit {
            DisplayUnit::Millimeter => format!(
                "Part Err Vol: {:.1} mm³ ({:.2}%) | Holding Stub: {:.1} mm³ | RMS: {:.4} mm | P95: {:.3} mm | Max Excess: +{:.3} mm | Max Gouge: -{:.3} mm | In-Tol (±{:.3} mm): {:.1}%",
                part_err_vol_mm3,
                part_err_pct,
                stub_mm3,
                report.rms_error_mm,
                report.p95_abs_error_mm,
                report.max_excess_mm,
                report.max_gouge_mm,
                report.tolerance_mm,
                report.in_tolerance_surface_pct,
            ),
            DisplayUnit::Inch => {
                let mm3_per_in3 = MM_PER_INCH * MM_PER_INCH * MM_PER_INCH;
                format!(
                    "Part Err Vol: {:.4} in³ ({:.2}%) | Holding Stub: {:.4} in³ | RMS: {:.4} in | P95: {:.4} in | Max Excess: +{:.4} in | Max Gouge: -{:.4} in | In-Tol (±{:.4} in): {:.1}%",
                    part_err_vol_mm3 / mm3_per_in3,
                    part_err_pct,
                    stub_mm3 / mm3_per_in3,
                    unit.from_mm(report.rms_error_mm),
                    unit.from_mm(report.p95_abs_error_mm),
                    unit.from_mm(report.max_excess_mm),
                    unit.from_mm(report.max_gouge_mm),
                    unit.from_mm(report.tolerance_mm),
                    report.in_tolerance_surface_pct,
                )
            }
        };
    }

    match unit {
        DisplayUnit::Millimeter => format!(
            "Err Vol: {:.1} mm³ ({:.2}%) | RMS: {:.4} mm | P95: {:.3} mm | Max Excess: +{:.3} mm | Max Gouge: -{:.3} mm | In-Tol (±{:.3} mm): {:.1}%",
            report.total_error_volume_mm3,
            report.error_volume_pct_of_target,
            report.rms_error_mm,
            report.p95_abs_error_mm,
            report.max_excess_mm,
            report.max_gouge_mm,
            report.tolerance_mm,
            report.in_tolerance_surface_pct,
        ),
        DisplayUnit::Inch => {
            let mm3_per_in3 = MM_PER_INCH * MM_PER_INCH * MM_PER_INCH;
            format!(
                "Err Vol: {:.4} in³ ({:.2}%) | RMS: {:.4} in | P95: {:.4} in | Max Excess: +{:.4} in | Max Gouge: -{:.4} in | In-Tol (±{:.4} in): {:.1}%",
                report.total_error_volume_mm3 / mm3_per_in3,
                report.error_volume_pct_of_target,
                unit.from_mm(report.rms_error_mm),
                unit.from_mm(report.p95_abs_error_mm),
                unit.from_mm(report.max_excess_mm),
                unit.from_mm(report.max_gouge_mm),
                unit.from_mm(report.tolerance_mm),
                report.in_tolerance_surface_pct,
            )
        }
    }
}

/// Renders a themed monospace code / log container frame (`code_bg`, `1px border`, `4px` radius,
/// `4px` inner margin).
pub fn code_frame<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let tok = ThemeTokens::from_ui(ui);
    egui::Frame::NONE
        .fill(tok.code_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(Margin::same(4))
        .show(ui, add_contents)
        .inner
}

/// Renders a compact copy button with stateless `ctx.data`-backed 2-second green `"Copied!"`
/// confirmation feedback and automatic repaint scheduling.
///
/// Returns `true` on the frame the button was clicked.
pub fn copy_with_feedback_button(
    ui: &mut Ui,
    id_salt: impl Hash + Debug,
    label: &str,
    tooltip: &str,
    build_text: impl FnOnce() -> String,
) -> bool {
    let tok = ThemeTokens::from_ui(ui);
    let feedback_id = ui.make_persistent_id(id_salt).with("copied_until");
    let now = Instant::now();
    let copied_until = ui.ctx().data(|d| d.get_temp::<Instant>(feedback_id));
    let mut show_copied = if let Some(until) = copied_until {
        if now < until {
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            true
        } else {
            ui.ctx().data_mut(|d| d.remove::<Instant>(feedback_id));
            false
        }
    } else {
        false
    };

    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        let mut btn = ui.small_button(label);
        if !tooltip.is_empty() {
            btn = btn.on_hover_text(tooltip);
        }
        if btn.clicked() {
            ui.ctx().copy_text(build_text());
            ui.ctx()
                .data_mut(|d| d.insert_temp(feedback_id, now + Duration::from_secs(2)));
            ui.ctx().request_repaint_after(Duration::from_millis(250));
            show_copied = true;
            clicked = true;
        }
        if show_copied {
            ui.colored_label(tok.clean_fg, "Copied!");
        }
    });
    clicked
}

/// Truncates `s` to at most `max_chars` Unicode scalar values, appending `"…"` when shortened.
pub fn truncate_ellipsis(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    if s.chars().count() <= max_chars {
        return s.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let prefix: String = s.chars().take(max_chars - 1).collect();
    format!("{prefix}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};
    use egui::{Event, Modifiers, PointerButton};

    fn headless_input(events: Vec<Event>) -> egui::RawInput {
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(500.0, 300.0))),
            events,
            ..Default::default()
        }
    }

    fn sample_report() -> chip_stock::StockErrorReport {
        chip_stock::StockErrorReport {
            tolerance_mm: 0.05,
            target_volume_mm3: 10_000.0,
            excess_volume_mm3: 120.0,
            gouge_volume_mm3: 5.0,
            total_error_volume_mm3: 125.0,
            error_volume_pct_of_target: 1.25,
            material_removal_efficiency_pct: 98.5,
            sample_count: 2048,
            rms_error_mm: 0.0254,
            excess_rms_mm: 0.025,
            gouge_rms_mm: 0.005,
            mean_abs_error_mm: 0.018,
            mean_signed_error_mm: 0.012,
            p95_abs_error_mm: 0.0508,
            p99_abs_error_mm: 0.080,
            max_excess_mm: 0.254,
            max_excess_location_wcs: None,
            max_gouge_mm: 0.0127,
            max_gouge_location_wcs: None,
            in_tolerance_surface_pct: 96.4,
            per_operation: Vec::new(),
            holding_stub_volume_mm3: None,
            part_excess_volume_mm3: None,
        }
    }

    #[test]
    fn sim_verification_badge_renders_all_three_states_and_status_rows() {
        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let r_clean = sim_verification_badge(ui, true, 0, Some("All clear"));
                    let r_stale = sim_verification_badge(ui, false, 0, Some("Re-run simulation"));
                    let r_err = sim_verification_badge(ui, true, 3, Some("Inspect crashes"));
                    assert!(r_clean.rect.width() > 20.0);
                    assert!(r_stale.rect.width() > 20.0);
                    assert!(r_err.rect.width() > 20.0);

                    for kind in [
                        StatusBadgeKind::Clean,
                        StatusBadgeKind::Dirty,
                        StatusBadgeKind::Error,
                        StatusBadgeKind::NeedsRepick,
                        StatusBadgeKind::Suppressed,
                    ] {
                        status_row(ui, kind, "Diagnostic status line");
                    }

                    let inner = code_frame(ui, |ui| {
                        ui.monospace("G0 X0 Y0 Z10");
                        99usize
                    });
                    assert_eq!(inner, 99);
                });
            });
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        }
    }

    #[test]
    fn copy_with_feedback_button_sets_copied_state_on_click() {
        let ctx = egui::Context::default();
        apply_theme(&ctx, AppTheme::Dark);
        let mut btn_rect = Rect::NOTHING;

        // Frame 1: locate tight button rect
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    assert!(!copy_with_feedback_button(
                        ui,
                        "copy_test",
                        "Copy",
                        "Copy text",
                        || "hello".to_string(),
                    ));
                    btn_rect = ui.min_rect();
                });
            });
        });
        out.textures_delta.clear();
        let initial_w = btn_rect.width();

        // Frame 2: click button
        let btn_center = btn_rect.center();
        let mut clicked = false;
        let mut built = false;
        let mut out = ctx.run_ui(
            headless_input(vec![
                Event::PointerMoved(btn_center),
                Event::PointerButton {
                    pos: btn_center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
                Event::PointerButton {
                    pos: btn_center,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        clicked =
                            copy_with_feedback_button(ui, "copy_test", "Copy", "Copy text", || {
                                built = true;
                                "copied payload".to_string()
                            });
                    });
                });
            },
        );
        out.textures_delta.clear();
        assert!(clicked);
        assert!(built);

        // Frame 3: feedback persists ("Copied!" widens the horizontal row)
        let mut row_w_after = 0.0;
        let mut out = ctx.run_ui(headless_input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    copy_with_feedback_button(ui, "copy_test", "Copy", "Copy text", || {
                        String::new()
                    });
                    row_w_after = ui.min_rect().width();
                });
            });
        });
        out.textures_delta.clear();
        assert!(
            row_w_after > initial_w + 20.0,
            "expected 'Copied!' feedback label ({row_w_after}) to widen row beyond {initial_w}"
        );
    }

    #[test]
    fn error_report_summary_and_truncate_ellipsis_format_cleanly() {
        let rep = sample_report();
        let mm = format_error_report_summary(&rep, DisplayUnit::Millimeter);
        assert!(mm.contains("mm³"));
        assert!(mm.contains("0.0254 mm"));
        assert!(mm.contains("96.4%"));

        let inch = format_error_report_summary(&rep, DisplayUnit::Inch);
        assert!(inch.contains("in³"));
        assert!(inch.contains("0.0010 in"));
        assert!(inch.contains("0.0100 in"));

        let mut stub_rep = sample_report();
        stub_rep.excess_volume_mm3 = 10_380.0;
        stub_rep.total_error_volume_mm3 = 10_385.0;
        stub_rep.holding_stub_volume_mm3 = Some(10_260.0);
        stub_rep.part_excess_volume_mm3 = Some(120.0);
        let stub_mm = format_error_report_summary(&stub_rep, DisplayUnit::Millimeter);
        assert!(stub_mm.contains("Part Err Vol: 125.0 mm³ (1.25%)"));
        assert!(stub_mm.contains("Holding Stub: 10260.0 mm³"));
        let stub_in = format_error_report_summary(&stub_rep, DisplayUnit::Inch);
        assert!(stub_in.contains("Part Err Vol:"));
        assert!(stub_in.contains("Holding Stub:"));

        assert_eq!(truncate_ellipsis("short", 10), "short");
        assert_eq!(truncate_ellipsis("exact", 5), "exact");
        assert_eq!(truncate_ellipsis("Contour2D Roughing", 10), "Contour2D…");
        assert_eq!(truncate_ellipsis("hello", 1), "…");
        assert_eq!(truncate_ellipsis("hello", 0), "");
        assert_eq!(truncate_ellipsis("αβγδεζηθ", 4), "αβγ…");
    }
}
