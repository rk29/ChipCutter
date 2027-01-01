//! Procedural `ThemeTokens`-only `egui::Painter` parameter diagrams for the Operation Inspector.
//!
//! All four diagrams enforce:
//! - Strict fixed vertical height (`<= 1.0 px` drift across 10+ frames).
//! - Zero raw `Color32::from_rgb*` / `Color32::from_gray` calls (exclusively [`ThemeTokens`]).
//! - Pure ASCII callouts (zero exotic Unicode glyphs) with WCAG-AA contrast in Dark and Light.
//! - Non-overlapping label placement even for degenerate or equal parameter values.

use chip_cam::{EntryStrategy, OperationKind};
use chip_math::{DisplayUnit, MM_PER_INCH};
use egui::{
    Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::theme::ThemeTokens;

/// Fixed vertical height of the Z-Height / Rotary Radial Clearance Stack diagram (`px`).
pub const HEIGHT_CLEARANCE_DIAGRAM_H: f32 = 132.0;

/// Fixed vertical height of the Cut Engagement & Stepdown/Stepover schematic (`px`).
pub const CUT_ENGAGEMENT_DIAGRAM_H: f32 = 104.0;

/// Fixed vertical height of the Spindle Load & Tip Deflection meter bars (`px`).
pub const LOAD_DEFLECTION_BARS_H: f32 = 72.0;

/// Fixed vertical height of the Entry & Lead-In mini-schematic (`px`).
pub const ENTRY_LEAD_IN_DIAGRAM_H: f32 = 96.0;

/// Canonical ASCII title stamped inside the planar Z-Height Clearance Stack diagram.
pub const TITLE_Z_HEIGHT_CLEARANCE: &str = "Z-Height Clearance Stack";

/// Canonical ASCII title stamped inside the 4th-axis Rotary Radial Clearance Stack diagram.
pub const TITLE_ROTARY_RADIAL_CLEARANCE: &str = "Rotary Radial Clearance Stack";

/// Canonical ASCII title stamped inside the Cut Engagement & Stepdown schematic.
pub const TITLE_CUT_ENGAGEMENT: &str = "Cut Engagement & Stepdown";

/// Canonical ASCII title stamped inside the Spindle Load & Tip Deflection meter widget.
pub const TITLE_LOAD_DEFLECTION: &str = "Spindle Load & Tip Deflection";

/// Canonical ASCII title stamped inside the Entry & Lead-In mini-schematic.
pub const TITLE_ENTRY_LEAD_IN: &str = "Entry & Lead-In Schematic";

fn fmt_len_compact(val_mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{val_mm:.1} mm"),
        DisplayUnit::Inch => format!("{:.3} in", val_mm / MM_PER_INCH),
    }
}

fn fmt_len_precise(val_mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{val_mm:.2} mm"),
        DisplayUnit::Inch => format!("{:.3} in", val_mm / MM_PER_INCH),
    }
}

fn fmt_len_fine(val_mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{val_mm:.3} mm"),
        DisplayUnit::Inch => format!("{:.4} in", val_mm / MM_PER_INCH),
    }
}

/// Allocates a fixed-height framed diagram canvas filled with `tok.code_bg` and bordered with
/// `tok.border`, stamping `title` at the top-left corner.
fn begin_diagram_canvas(
    ui: &mut Ui,
    height: f32,
    title: &str,
) -> (Rect, egui::Response, egui::Painter, ThemeTokens) {
    let tok = ThemeTokens::from_ui(ui);
    let w = ui.available_width().max(160.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, height), Sense::hover());
    let painter = ui.painter().with_clip_rect(rect);
    if ui.is_rect_visible(rect) {
        painter.rect(
            rect,
            CornerRadius::same(6),
            tok.code_bg,
            Stroke::new(1.0, tok.border),
            StrokeKind::Inside,
        );
        painter.text(
            Pos2::new(rect.left() + 8.0, rect.top() + 10.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(10.5),
            tok.text_muted,
        );
    }
    ui.add_space(5.0);
    (rect, resp, painter, tok)
}

/// Paints a dashed horizontal or arbitrary line segment using `painter`.
fn paint_dashed_line(
    painter: &egui::Painter,
    a: Pos2,
    b: Pos2,
    dash_len: f32,
    gap_len: f32,
    stroke: Stroke,
) {
    let delta = b - a;
    let total = delta.length();
    if total < 1e-3 {
        return;
    }
    let dir = delta / total;
    let step = (dash_len + gap_len).max(2.0);
    let mut t = 0.0_f32;
    while t < total {
        let end = (t + dash_len).min(total);
        painter.line_segment([a + dir * t, a + dir * end], stroke);
        t += step;
    }
}

/// Enforces monotonically increasing Y coordinates with at least `min_gap` px spacing within
/// `[y_min, y_max]` so stacked callout labels never collide.
fn resolve_non_overlapping_ys(raw: &[f32], y_min: f32, y_max: f32, min_gap: f32) -> Vec<f32> {
    let n = raw.len();
    if n == 0 {
        return Vec::new();
    }
    let mut out: Vec<f32> = raw.iter().map(|&y| y.clamp(y_min, y_max)).collect();
    // Forward pass: push down if too close to previous.
    for i in 1..n {
        if out[i] < out[i - 1] + min_gap {
            out[i] = out[i - 1] + min_gap;
        }
    }
    // Backward pass: clamp to y_max and pull earlier items up.
    if out[n - 1] > y_max {
        out[n - 1] = y_max;
        for i in (0..n - 1).rev() {
            if out[i] > out[i + 1] - min_gap {
                out[i] = (out[i + 1] - min_gap).max(y_min);
            }
        }
    }
    out
}

// ── 1. Z-Height Clearance Stack & 4th-Axis Radial Clearance Diagram ──────────────────────────────

/// Input data for [`show_height_clearance_diagram`].
#[derive(Debug, Clone, Copy)]
pub enum HeightClearanceDiagramData {
    Planar {
        clearance_z_mm: f64,
        retract_z_mm: f64,
        feed_z_mm: f64,
        top_z_mm: f64,
        bottom_z_mm: f64,
        stock_min_z_mm: f64,
        stock_max_z_mm: f64,
        model_min_z_mm: f64,
        model_max_z_mm: f64,
        valid: bool,
        display_unit: DisplayUnit,
    },
    Rotary {
        r_clearance_mm: f64,
        r_retract_mm: f64,
        r_feed_mm: f64,
        r_top_mm: f64,
        r_bottom_mm: f64,
        stock_outer_r_mm: f64,
        valid: bool,
        display_unit: DisplayUnit,
    },
}

/// Renders Diagram 1 at the top of `[Heights]`: either the 5-plane planar Z-Height Clearance
/// Stack or the 4th-axis concentric Rotary Radial Clearance Stack.
pub fn show_height_clearance_diagram(ui: &mut Ui, data: HeightClearanceDiagramData) -> Rect {
    match data {
        HeightClearanceDiagramData::Planar {
            clearance_z_mm,
            retract_z_mm,
            feed_z_mm,
            top_z_mm,
            bottom_z_mm,
            stock_min_z_mm,
            stock_max_z_mm,
            model_min_z_mm,
            model_max_z_mm,
            valid,
            display_unit,
        } => {
            let (rect, _resp, painter, tok) =
                begin_diagram_canvas(ui, HEIGHT_CLEARANCE_DIAGRAM_H, TITLE_Z_HEIGHT_CLEARANCE);
            if !ui.is_rect_visible(rect) {
                return rect;
            }

            let inner = Rect::from_min_max(
                Pos2::new(rect.left() + 8.0, rect.top() + 20.0),
                Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
            );
            let label_col_w = (inner.width() * 0.44).clamp(108.0, 150.0);
            let plot_rect = Rect::from_min_max(
                inner.min,
                Pos2::new(
                    (inner.right() - label_col_w - 6.0).max(inner.left() + 60.0),
                    inner.max.y,
                ),
            );

            let all_z = [
                clearance_z_mm,
                retract_z_mm,
                feed_z_mm,
                top_z_mm,
                bottom_z_mm,
                stock_min_z_mm,
                stock_max_z_mm,
                model_min_z_mm,
                model_max_z_mm,
            ];
            let z_max = all_z.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let z_min = all_z.iter().copied().fold(f64::INFINITY, f64::min);
            let span = (z_max - z_min).abs().max(1.0);
            let pad = span * 0.08;
            let lo = z_min - pad;
            let hi = z_max + pad;
            let z_to_y = |z: f64| -> f32 {
                let t = ((hi - z) / (hi - lo)).clamp(0.0, 1.0) as f32;
                plot_rect.top() + t * plot_rect.height()
            };

            // Stock silhouette band.
            let stock_rect = Rect::from_min_max(
                Pos2::new(plot_rect.left() + 10.0, z_to_y(stock_max_z_mm)),
                Pos2::new(
                    plot_rect.right() - 10.0,
                    z_to_y(stock_min_z_mm).max(z_to_y(stock_max_z_mm) + 4.0),
                ),
            );
            painter.rect(
                stock_rect,
                CornerRadius::same(2),
                tok.elevated_bg,
                Stroke::new(1.0, tok.border_strong),
                StrokeKind::Inside,
            );

            // Part / model silhouette band nested inside stock.
            let part_inset = (stock_rect.width() * 0.16).clamp(6.0, 18.0);
            let part_top = z_to_y(model_max_z_mm);
            let part_bot = z_to_y(model_min_z_mm).max(part_top + 4.0);
            let part_rect = Rect::from_min_max(
                Pos2::new(stock_rect.left() + part_inset, part_top),
                Pos2::new(stock_rect.right() - part_inset, part_bot),
            );
            painter.rect(
                part_rect,
                CornerRadius::same(2),
                tok.accent_soft,
                Stroke::new(1.0, tok.accent),
                StrokeKind::Inside,
            );
            if part_rect.height() >= 14.0 && part_rect.width() >= 30.0 {
                painter.text(
                    part_rect.center(),
                    Align2::CENTER_CENTER,
                    "Part",
                    FontId::proportional(9.5),
                    tok.text_secondary,
                );
            }

            let planes: [(&str, f64, Color32, bool); 5] = [
                ("CLR", clearance_z_mm, tok.gcode_rapid, true),
                ("RET", retract_z_mm, tok.dirty_fg, true),
                ("FEED", feed_z_mm, tok.info_fg, true),
                ("TOP", top_z_mm, tok.clean_fg, false),
                (
                    "BOT",
                    bottom_z_mm,
                    if valid { tok.accent } else { tok.error_fg },
                    false,
                ),
            ];
            let raw_ys: Vec<f32> = planes.iter().map(|p| z_to_y(p.1)).collect();
            let label_ys =
                resolve_non_overlapping_ys(&raw_ys, inner.top() + 6.0, inner.bottom() - 6.0, 18.0);

            for (idx, &(tag, z_val, col, dashed)) in planes.iter().enumerate() {
                let py = raw_ys[idx];
                let ly = label_ys[idx];
                let stroke = Stroke::new(1.4, col);
                if dashed {
                    paint_dashed_line(
                        &painter,
                        Pos2::new(plot_rect.left(), py),
                        Pos2::new(plot_rect.right(), py),
                        5.0,
                        3.0,
                        stroke,
                    );
                } else {
                    painter.line_segment(
                        [
                            Pos2::new(plot_rect.left(), py),
                            Pos2::new(plot_rect.right(), py),
                        ],
                        stroke,
                    );
                }
                // Connector leader line to non-overlapping callout on the right.
                let callout_x = plot_rect.right() + 8.0;
                painter.line_segment(
                    [
                        Pos2::new(plot_rect.right(), py),
                        Pos2::new(callout_x - 2.0, ly),
                    ],
                    Stroke::new(1.0, col.gamma_multiply(0.75)),
                );
                painter.circle_filled(Pos2::new(callout_x, ly), 2.5, col);
                let text = format!("{tag:<4} {}", fmt_len_compact(z_val, display_unit));
                painter.text(
                    Pos2::new(callout_x + 6.0, ly),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::monospace(10.0),
                    col,
                );
            }

            if !valid {
                painter.text(
                    Pos2::new(rect.right() - 8.0, rect.top() + 10.0),
                    Align2::RIGHT_CENTER,
                    "INVALID ORDER",
                    FontId::proportional(9.5),
                    tok.error_fg,
                );
            }
            rect
        }
        HeightClearanceDiagramData::Rotary {
            r_clearance_mm,
            r_retract_mm,
            r_feed_mm,
            r_top_mm,
            r_bottom_mm,
            stock_outer_r_mm,
            valid,
            display_unit,
        } => {
            let (rect, _resp, painter, tok) = begin_diagram_canvas(
                ui,
                HEIGHT_CLEARANCE_DIAGRAM_H,
                TITLE_ROTARY_RADIAL_CLEARANCE,
            );
            if !ui.is_rect_visible(rect) {
                return rect;
            }

            let inner = Rect::from_min_max(
                Pos2::new(rect.left() + 8.0, rect.top() + 20.0),
                Pos2::new(rect.right() - 8.0, rect.bottom() - 8.0),
            );
            let label_col_w = (inner.width() * 0.48).clamp(116.0, 162.0);
            let circle_area = Rect::from_min_max(
                inner.min,
                Pos2::new(
                    (inner.right() - label_col_w - 6.0).max(inner.left() + 64.0),
                    inner.max.y,
                ),
            );
            let center = circle_area.center();
            let max_px_r = (circle_area.width().min(circle_area.height()) * 0.46).max(16.0);

            let r_max_val = [
                r_clearance_mm,
                r_retract_mm,
                r_feed_mm,
                r_top_mm,
                r_bottom_mm,
                stock_outer_r_mm,
            ]
            .into_iter()
            .fold(1.0_f64, f64::max);
            let to_px = |r_mm: f64| -> f32 {
                ((r_mm.max(0.0) / r_max_val).clamp(0.12, 1.0) as f32) * max_px_r
            };

            // Stock cylinder shaded ring + core floor disk.
            painter.circle(
                center,
                to_px(stock_outer_r_mm),
                tok.elevated_bg,
                Stroke::new(1.0, tok.border_strong),
            );
            painter.circle(
                center,
                to_px(r_bottom_mm),
                tok.accent_soft,
                Stroke::new(1.4, if valid { tok.accent } else { tok.error_fg }),
            );

            // Concentric radial clearance rings.
            let rings: [(&str, f64, Color32); 5] = [
                ("R_CLR", r_clearance_mm, tok.gcode_rapid),
                ("R_RET", r_retract_mm, tok.dirty_fg),
                ("R_FED", r_feed_mm, tok.info_fg),
                ("R_TOP", r_top_mm, tok.clean_fg),
                (
                    "R_BOT",
                    r_bottom_mm,
                    if valid { tok.accent } else { tok.error_fg },
                ),
            ];
            for &(_, r_val, col) in &rings[..4] {
                painter.circle_stroke(center, to_px(r_val), Stroke::new(1.3, col));
            }
            // Rotary centerline crosshair.
            painter.line_segment(
                [center - Vec2::new(4.0, 0.0), center + Vec2::new(4.0, 0.0)],
                Stroke::new(1.0, tok.text_muted),
            );
            painter.line_segment(
                [center - Vec2::new(0.0, 4.0), center + Vec2::new(0.0, 4.0)],
                Stroke::new(1.0, tok.text_muted),
            );

            // Non-overlapping vertical legend column on the right.
            let legend_x = circle_area.right() + 8.0;
            let step_y = ((inner.height() - 12.0) / 4.0).max(16.0);
            for (idx, &(tag, r_val, col)) in rings.iter().enumerate() {
                let ly = inner.top() + 8.0 + idx as f32 * step_y;
                painter.circle_filled(Pos2::new(legend_x, ly), 3.0, col);
                painter.text(
                    Pos2::new(legend_x + 7.0, ly),
                    Align2::LEFT_CENTER,
                    format!("{tag} {}", fmt_len_compact(r_val, display_unit)),
                    FontId::monospace(10.0),
                    col,
                );
            }
            rect
        }
    }
}

// ── 2. Cut Engagement & Stepdown / Stepover / Cusp / Chamfer Schematic ─────────────────────────

/// Input data for [`show_cut_engagement_diagram`].
#[derive(Debug, Clone, Copy)]
pub struct CutEngagementDiagramData {
    pub op_kind: OperationKind,
    pub tool_diameter_mm: f64,
    pub ball_radius_mm: Option<f64>,
    pub stepdown_ap_mm: f64,
    pub stepover_ae_mm: f64,
    pub stock_axial_mm: f64,
    pub stock_radial_mm: f64,
    pub finish_stepdown_mm: Option<f64>,
    pub finish_passes: u32,
    pub chamfer_width_mm: Option<f64>,
    pub chamfer_angle_deg: Option<f64>,
    pub cutter_included_angle_deg: Option<f64>,
    pub cusp_height_mm: Option<f64>,
    pub display_unit: DisplayUnit,
}

/// Visual clamp bounds (degrees from vertical) keeping extreme chamfer angles readable while
/// preserving exact angles across the full practical range (15..=75 deg, including 30..=60 deg).
const CHAMFER_VISUAL_MIN_HALF_ANGLE_DEG: f64 = 15.0;
const CHAMFER_VISUAL_MAX_HALF_ANGLE_DEG: f64 = 75.0;

#[derive(Debug, Clone, Copy)]
struct ChamferDiagramGeometry {
    workpiece: [Pos2; 5],
    bevel_top: Pos2,
    bevel_bot: Pos2,
    cutter_tip: Pos2,
    cutter_left_top: Pos2,
    cutter_right_top: Pos2,
}

fn compute_chamfer_diagram_geometry(
    r_plot: Rect,
    bevel_angle_deg: f64,
    cutter_half_angle_deg: f64,
) -> ChamferDiagramGeometry {
    let bevel_deg = bevel_angle_deg
        .clamp(
            CHAMFER_VISUAL_MIN_HALF_ANGLE_DEG,
            CHAMFER_VISUAL_MAX_HALF_ANGLE_DEG,
        )
        .to_radians();
    let cutter_deg = cutter_half_angle_deg
        .clamp(
            CHAMFER_VISUAL_MIN_HALF_ANGLE_DEG,
            CHAMFER_VISUAL_MAX_HALF_ANGLE_DEG,
        )
        .to_radians();
    let tan_b = bevel_deg.tan() as f32;
    let tan_c = cutter_deg.tan() as f32;

    let work_left = r_plot.left() + 6.0;
    let work_bottom = r_plot.bottom() - 3.0;
    let bevel_top_y = r_plot.top() + 10.0;
    let tip_offset_y = 4.0_f32;
    let max_dy = (work_bottom - bevel_top_y - tip_offset_y - 4.0).clamp(10.0, 24.0);
    let max_dx = (r_plot.width() * 0.28).clamp(10.0, 34.0);
    let bevel_dy = max_dy.min(max_dx / tan_b.max(0.1)).max(6.0);
    let bevel_dx = bevel_dy * tan_b;

    let min_p3_x = work_left + 10.0 + bevel_dx;
    let max_p3_x = (r_plot.right() - 24.0).max(min_p3_x);
    let p3_x = (r_plot.center().x + bevel_dx * 0.25).clamp(min_p3_x, max_p3_x);

    let p0 = Pos2::new(work_left, work_bottom);
    let p1 = Pos2::new(work_left, bevel_top_y);
    let p2 = Pos2::new(p3_x - bevel_dx, bevel_top_y);
    let p3 = Pos2::new(p3_x, bevel_top_y + bevel_dy);
    let p4 = Pos2::new(p3_x, work_bottom);

    let cutter_tip = Pos2::new(p3.x + tip_offset_y * tan_c, p3.y + tip_offset_y);
    let cutter_top_y = r_plot.top() + 1.0;
    let cutter_h = (cutter_tip.y - cutter_top_y).max(10.0);
    let flank_dx = cutter_h * tan_c;
    let cutter_left_top = Pos2::new(cutter_tip.x - flank_dx, cutter_top_y);
    let cutter_right_top = Pos2::new(cutter_tip.x + flank_dx, cutter_top_y);

    ChamferDiagramGeometry {
        workpiece: [p0, p1, p2, p3, p4],
        bevel_top: p2,
        bevel_bot: p3,
        cutter_tip,
        cutter_left_top,
        cutter_right_top,
    }
}

/// Renders Diagram 2 at the top of `[Passes]`: axial stepdown cross-section (with optional finish
/// pass band and floor stock) on the left paired with radial stepover engagement, 3D ball-nose
/// cusp height, or angle-accurate chamfer bevel preview on the right.
pub fn show_cut_engagement_diagram(ui: &mut Ui, data: &CutEngagementDiagramData) -> Rect {
    let (rect, _resp, painter, tok) =
        begin_diagram_canvas(ui, CUT_ENGAGEMENT_DIAGRAM_H, TITLE_CUT_ENGAGEMENT);
    if !ui.is_rect_visible(rect) {
        return rect;
    }

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 20.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0),
    );
    let mid_x = inner.center().x;
    let left_box = Rect::from_min_max(inner.min, Pos2::new(mid_x - 5.0, inner.max.y));
    let right_box = Rect::from_min_max(Pos2::new(mid_x + 5.0, inner.min.y), inner.max);

    painter.line_segment(
        [
            Pos2::new(mid_x, inner.top() + 2.0),
            Pos2::new(mid_x, inner.bottom() - 2.0),
        ],
        Stroke::new(1.0, tok.border),
    );

    // Left half: Axial Stepdown + optional Finish-Pass band + Floor Stock to Leave cross-section.
    let block = Rect::from_min_max(
        Pos2::new(left_box.left() + 6.0, left_box.top() + 8.0),
        Pos2::new(left_box.right() - 6.0, left_box.bottom() - 16.0),
    );
    painter.rect(
        block,
        CornerRadius::same(2),
        tok.elevated_bg,
        Stroke::new(1.0, tok.border_strong),
        StrokeKind::Inside,
    );

    let pass_count = 3usize;
    let finish_step_opt = data
        .finish_stepdown_mm
        .filter(|&v| v.is_finite() && v > 1e-4);
    let has_finish_band = finish_step_opt.is_some() || data.finish_passes > 0;
    let floor_band_h = if data.stock_axial_mm > 1e-4 { 7.0 } else { 0.0 };
    let finish_band_h = if has_finish_band { 8.0 } else { 0.0 };
    let rough_cut_h = (block.height() - floor_band_h - finish_band_h).max(12.0);
    let step_h = rough_cut_h / pass_count as f32;
    let total_cut_h = rough_cut_h + finish_band_h;

    // Carved stepdown zone inside workpiece.
    let cavity = Rect::from_min_max(
        Pos2::new(block.left() + block.width() * 0.18, block.top()),
        Pos2::new(
            block.right() - block.width() * 0.18,
            block.top() + total_cut_h,
        ),
    );
    painter.rect_filled(cavity, CornerRadius::ZERO, tok.code_bg);
    for i in 1..=pass_count {
        let y = cavity.top() + i as f32 * step_h;
        painter.line_segment(
            [
                Pos2::new(cavity.left() + 2.0, y),
                Pos2::new(cavity.right() - 2.0, y),
            ],
            Stroke::new(1.3, tok.gcode_feed),
        );
    }
    if has_finish_band {
        let fin_rect = Rect::from_min_max(
            Pos2::new(cavity.left(), cavity.top() + rough_cut_h),
            Pos2::new(cavity.right(), cavity.top() + total_cut_h),
        );
        painter.rect_filled(fin_rect, CornerRadius::ZERO, tok.clean_bg);
        painter.line_segment(
            [
                Pos2::new(fin_rect.left() + 1.0, fin_rect.bottom()),
                Pos2::new(fin_rect.right() - 1.0, fin_rect.bottom()),
            ],
            Stroke::new(1.6, tok.clean_fg),
        );
    }
    if floor_band_h > 0.0 {
        let stk_rect = Rect::from_min_max(
            Pos2::new(cavity.left(), cavity.bottom()),
            Pos2::new(cavity.right(), block.bottom()),
        );
        painter.rect_filled(stk_rect, CornerRadius::ZERO, tok.dirty_bg);
        painter.line_segment(
            [stk_rect.left_top(), stk_rect.right_top()],
            Stroke::new(1.0, tok.dirty_fg),
        );
    }
    // Endmill silhouette entering first stepdown.
    let tool_w = (cavity.width() * 0.32).clamp(8.0, 18.0);
    let tool_rect = Rect::from_min_max(
        Pos2::new(cavity.center().x - tool_w * 0.5, block.top() - 6.0),
        Pos2::new(cavity.center().x + tool_w * 0.5, cavity.top() + step_h),
    );
    painter.rect(
        tool_rect,
        CornerRadius::same(1),
        tok.accent_soft,
        Stroke::new(1.2, tok.accent),
        StrokeKind::Inside,
    );

    let stepdown_txt = match (finish_step_opt, data.stock_axial_mm > 1e-4) {
        (Some(fin_mm), true) => format!(
            "Stepdown {} | Finish {} | Floor {}",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit),
            fmt_len_precise(fin_mm, data.display_unit),
            fmt_len_compact(data.stock_axial_mm, data.display_unit)
        ),
        (Some(fin_mm), false) => format!(
            "Stepdown {} | Finish {}",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit),
            fmt_len_precise(fin_mm, data.display_unit)
        ),
        (None, true) if data.finish_passes > 0 => format!(
            "Stepdown {} | {} Fin | Floor {}",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit),
            data.finish_passes,
            fmt_len_compact(data.stock_axial_mm, data.display_unit)
        ),
        (None, false) if data.finish_passes > 0 => format!(
            "Stepdown {} | {} Fin",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit),
            data.finish_passes
        ),
        (None, true) => format!(
            "Stepdown {} | Floor {}",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit),
            fmt_len_compact(data.stock_axial_mm, data.display_unit)
        ),
        (None, false) => format!(
            "Stepdown {}",
            fmt_len_compact(data.stepdown_ap_mm, data.display_unit)
        ),
    };
    painter.text(
        Pos2::new(left_box.center().x, left_box.bottom() - 6.0),
        Align2::CENTER_CENTER,
        stepdown_txt,
        FontId::monospace(9.0),
        tok.text_secondary,
    );

    // Right half: Strategy-specific preview (Chamfer bevel, 3D ball cusp, or radial Stepover).
    let r_plot = Rect::from_min_max(
        Pos2::new(right_box.left() + 6.0, right_box.top() + 6.0),
        Pos2::new(right_box.right() - 6.0, right_box.bottom() - 16.0),
    );
    if matches!(
        data.op_kind,
        OperationKind::ChamferTrace | OperationKind::Deburr3D
    ) {
        let ch_w = data.chamfer_width_mm.unwrap_or(0.5);
        let ch_ang = data.chamfer_angle_deg.unwrap_or(45.0);
        let cutter_half_ang = data
            .cutter_included_angle_deg
            .map(|inc| 0.5 * inc)
            .unwrap_or(ch_ang);
        let geom = compute_chamfer_diagram_geometry(r_plot, ch_ang, cutter_half_ang);

        painter.add(egui::Shape::convex_polygon(
            geom.workpiece.to_vec(),
            tok.elevated_bg,
            Stroke::new(1.2, tok.border_strong),
        ));
        painter.line_segment(
            [geom.bevel_top, geom.bevel_bot],
            Stroke::new(2.0, tok.warn_fg),
        );
        // Blue tapered V-cutter body & flanks lying flush along the configured bevel angle.
        painter.add(egui::Shape::convex_polygon(
            vec![geom.cutter_left_top, geom.cutter_tip, geom.cutter_right_top],
            tok.accent_soft,
            Stroke::NONE,
        ));
        painter.line_segment(
            [geom.cutter_tip, geom.cutter_left_top],
            Stroke::new(1.6, tok.accent),
        );
        painter.line_segment(
            [geom.cutter_tip, geom.cutter_right_top],
            Stroke::new(1.6, tok.accent),
        );
        painter.text(
            Pos2::new(right_box.center().x, right_box.bottom() - 6.0),
            Align2::CENTER_CENTER,
            format!(
                "Bevel {} @ {:.0} deg",
                fmt_len_compact(ch_w, data.display_unit),
                ch_ang
            ),
            FontId::monospace(9.0),
            tok.warn_fg,
        );
    } else if data.cusp_height_mm.is_some()
        || (data.ball_radius_mm.is_some()
            && matches!(
                data.op_kind,
                OperationKind::Parallel3D
                    | OperationKind::Scallop3D
                    | OperationKind::Waterline3D
                    | OperationKind::Pencil3D
                    | OperationKind::Rotary2Linear
                    | OperationKind::Rotary4AxisSim
            ))
    {
        // Two adjacent ball-nose scallops highlighting theoretical cusp height.
        let rad = (r_plot.height() * 0.42).clamp(12.0, 22.0);
        let sep = rad * 1.15;
        let cy = r_plot.top() + rad + 2.0;
        let c1 = Pos2::new(r_plot.center().x - sep * 0.5, cy);
        let c2 = Pos2::new(r_plot.center().x + sep * 0.5, cy);
        painter.circle(
            c1,
            rad,
            tok.accent_soft.gamma_multiply(0.75),
            Stroke::new(1.3, tok.accent),
        );
        painter.circle(
            c2,
            rad,
            tok.accent_soft.gamma_multiply(0.75),
            Stroke::new(1.3, tok.accent),
        );
        let floor_y = cy + rad;
        painter.line_segment(
            [
                Pos2::new(r_plot.left() + 4.0, floor_y),
                Pos2::new(r_plot.right() - 4.0, floor_y),
            ],
            Stroke::new(1.0, tok.border_strong),
        );
        // Cusp peak indicator.
        let dx = sep * 0.5;
        let dy = (rad * rad - dx * dx).max(0.0).sqrt();
        let cusp_y = cy + dy;
        painter.line_segment(
            [
                Pos2::new(r_plot.center().x, floor_y),
                Pos2::new(r_plot.center().x, cusp_y),
            ],
            Stroke::new(2.0, tok.warn_fg),
        );
        let cusp_mm = data.cusp_height_mm.unwrap_or_else(|| {
            let r = data
                .ball_radius_mm
                .unwrap_or(data.tool_diameter_mm * 0.5)
                .max(0.25);
            let step = data.stepover_ae_mm.min(2.0 * r);
            r - (r * r - 0.25 * step * step).max(0.0).sqrt()
        });
        painter.text(
            Pos2::new(right_box.center().x, right_box.bottom() - 6.0),
            Align2::CENTER_CENTER,
            format!(
                "Stepover {} | Cusp {}",
                fmt_len_compact(data.stepover_ae_mm, data.display_unit),
                fmt_len_fine(cusp_mm, data.display_unit)
            ),
            FontId::monospace(9.0),
            tok.info_fg,
        );
    } else {
        // Radial Stepover engagement schematic.
        let d = data.tool_diameter_mm.max(0.1);
        let ratio = (data.stepover_ae_mm / d).clamp(0.05, 1.0);
        let pct = ratio * 100.0;
        let eng_col = if pct > 75.0 {
            tok.error_fg
        } else if pct > 45.0 {
            tok.warn_fg
        } else {
            tok.clean_fg
        };

        let r_px = (r_plot.height() * 0.44).clamp(13.0, 24.0);
        let cx = r_plot.center().x;
        let cy = r_plot.center().y;
        // Workpiece stock on the right overlapped by radial stepover.
        let mat_left = cx + r_px - (2.0 * r_px * ratio as f32);
        let mat_rect = Rect::from_min_max(
            Pos2::new(mat_left.clamp(cx - r_px, cx + r_px), cy - r_px),
            Pos2::new((cx + r_px + 20.0).min(r_plot.right() - 2.0), cy + r_px),
        );
        painter.rect(
            mat_rect,
            CornerRadius::same(2),
            tok.elevated_bg,
            Stroke::new(1.0, tok.border_strong),
            StrokeKind::Inside,
        );
        painter.circle(
            Pos2::new(cx, cy),
            r_px,
            tok.accent_soft,
            Stroke::new(1.4, eng_col),
        );
        // Highlighted radial engagement chord width.
        painter.line_segment(
            [Pos2::new(mat_left, cy), Pos2::new(cx + r_px, cy)],
            Stroke::new(2.2, eng_col),
        );

        let stepover_txt = if data.stock_radial_mm > 1e-4 {
            format!(
                "Stepover {pct:.0}% | Wall {}",
                fmt_len_compact(data.stock_radial_mm, data.display_unit)
            )
        } else {
            format!(
                "Stepover {} ({pct:.0}%)",
                fmt_len_compact(data.stepover_ae_mm, data.display_unit)
            )
        };
        painter.text(
            Pos2::new(right_box.center().x, right_box.bottom() - 6.0),
            Align2::CENTER_CENTER,
            stepover_txt,
            FontId::monospace(9.0),
            eng_col,
        );
    }

    rect
}

// ── 3. Compact Spindle Load & Tip Deflection Meter Bars ────────────────────────────────────────

/// Input data for [`show_spindle_load_deflection_bars`].
#[derive(Debug, Clone, Copy)]
pub struct LoadDeflectionBarsData {
    /// Estimated cutting power as a percentage of available spindle power (`0..150+ %`).
    pub spindle_load_pct: Option<f64>,
    /// Lateral tip deflection as a percentage of cutter diameter (`0..3+ %D`).
    pub deflection_pct_diameter: Option<f64>,
    /// Tip deflection in micrometers for tooltip / secondary readout.
    pub tip_deflection_um: Option<f64>,
}

struct MeterBarRowSpec<'a> {
    row_rect: Rect,
    label: &'a str,
    value: Option<f64>,
    max_scale: f64,
    warn_thresh: f64,
    crit_thresh: f64,
    readout: &'a str,
}

fn paint_meter_bar_row(painter: &egui::Painter, tok: &ThemeTokens, spec: &MeterBarRowSpec<'_>) {
    let row_rect = spec.row_rect;
    let label_w = 88.0_f32;
    let readout_w = 54.0_f32;
    let bar_left = row_rect.left() + label_w;
    let bar_right = (row_rect.right() - readout_w).max(bar_left + 32.0);
    let bar_rect = Rect::from_min_max(
        Pos2::new(bar_left, row_rect.center().y - 5.0),
        Pos2::new(bar_right, row_rect.center().y + 5.0),
    );

    painter.text(
        Pos2::new(row_rect.left(), row_rect.center().y),
        Align2::LEFT_CENTER,
        spec.label,
        FontId::proportional(10.5),
        tok.text_secondary,
    );

    painter.rect(
        bar_rect,
        CornerRadius::same(3),
        tok.input_bg,
        Stroke::new(1.0, tok.border),
        StrokeKind::Inside,
    );

    let fill_col = match spec.value {
        Some(v) if v >= spec.crit_thresh => tok.error_fg,
        Some(v) if v >= spec.warn_thresh => tok.warn_fg,
        Some(_) => tok.clean_fg,
        None => tok.text_muted,
    };

    if let Some(v) = spec.value
        && v.is_finite()
        && spec.max_scale > 0.0
    {
        let frac = (v / spec.max_scale).clamp(0.0, 1.0) as f32;
        if frac > 0.01 {
            let fill_rect = Rect::from_min_max(
                bar_rect.min + Vec2::new(1.0, 1.0),
                Pos2::new(
                    (bar_rect.left() + 1.0 + (bar_rect.width() - 2.0) * frac)
                        .min(bar_rect.right() - 1.0),
                    bar_rect.bottom() - 1.0,
                ),
            );
            painter.rect_filled(fill_rect, CornerRadius::same(2), fill_col);
        }
    }

    // Threshold tick markers (warning & critical).
    for (thresh, tick_col) in [
        (spec.warn_thresh, tok.warn_fg),
        (spec.crit_thresh, tok.error_fg),
    ] {
        let t = (thresh / spec.max_scale).clamp(0.0, 1.0) as f32;
        let tx = bar_rect.left() + bar_rect.width() * t;
        painter.line_segment(
            [
                Pos2::new(tx, bar_rect.top() - 1.0),
                Pos2::new(tx, bar_rect.bottom() + 1.0),
            ],
            Stroke::new(1.0, tick_col.gamma_multiply(0.8)),
        );
    }

    painter.text(
        Pos2::new(row_rect.right(), row_rect.center().y),
        Align2::RIGHT_CENTER,
        spec.readout,
        FontId::monospace(10.0),
        fill_col,
    );
}

/// Renders Diagram 3 on `[Tool]` / `Machinability`: compact thresholded horizontal meter bars
/// for **Spindle Load %** and **Tip Deflection (%D)**.
pub fn show_spindle_load_deflection_bars(ui: &mut Ui, data: LoadDeflectionBarsData) -> Rect {
    let (rect, resp, painter, tok) =
        begin_diagram_canvas(ui, LOAD_DEFLECTION_BARS_H, TITLE_LOAD_DEFLECTION);
    if let Some(um) = data.tip_deflection_um.filter(|v| v.is_finite()) {
        resp.on_hover_text(format!("Estimated lateral tip deflection: {um:.1} um"));
    }
    if !ui.is_rect_visible(rect) {
        return rect;
    }

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 22.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0),
    );
    let row_h = (inner.height() * 0.5).max(16.0);
    let row1 = Rect::from_min_size(inner.min, Vec2::new(inner.width(), row_h));
    let row2 = Rect::from_min_size(
        Pos2::new(inner.left(), inner.top() + row_h),
        Vec2::new(inner.width(), row_h),
    );

    let load_txt = data
        .spindle_load_pct
        .filter(|v| v.is_finite())
        .map(|pct| format!("{pct:.0}%"))
        .unwrap_or_else(|| "--".to_string());
    let defl_txt = data
        .deflection_pct_diameter
        .filter(|v| v.is_finite())
        .map(|pct| format!("{pct:.2}% D"))
        .unwrap_or_else(|| "--".to_string());

    paint_meter_bar_row(
        &painter,
        &tok,
        &MeterBarRowSpec {
            row_rect: row1,
            label: "Spindle Load",
            value: data.spindle_load_pct,
            max_scale: 120.0,
            warn_thresh: 70.0,
            crit_thresh: 100.0,
            readout: &load_txt,
        },
    );
    paint_meter_bar_row(
        &painter,
        &tok,
        &MeterBarRowSpec {
            row_rect: row2,
            label: "Tip Deflection",
            value: data.deflection_pct_diameter,
            max_scale: 2.5,
            warn_thresh: 0.8,
            crit_thresh: 2.0,
            readout: &defl_txt,
        },
    );
    rect
}

// ── 4. Entry & Lead-In Mini-Schematic ──────────────────────────────────────────────────────────

/// Input data for [`show_entry_lead_in_schematic`].
#[derive(Debug, Clone, Copy)]
pub struct EntryLeadInDiagramData {
    pub entry_mode: EntryStrategy,
    pub ramp_angle_deg: f64,
    pub lead_in_enabled: bool,
    pub lead_in_radius_mm: f64,
    pub lead_out_enabled: bool,
    pub seam_overlap_mm: f64,
    pub display_unit: DisplayUnit,
}

/// Renders Diagram 4 at the top of `[Linking]`: active cavity entry strategy (helical coil,
/// zig-zag ramp, straight plunge, or pre-drilled pilot) paired with tangent lead-in arc and
/// finish-wall seam overlap.
pub fn show_entry_lead_in_schematic(ui: &mut Ui, data: &EntryLeadInDiagramData) -> Rect {
    let (rect, _resp, painter, tok) =
        begin_diagram_canvas(ui, ENTRY_LEAD_IN_DIAGRAM_H, TITLE_ENTRY_LEAD_IN);
    if !ui.is_rect_visible(rect) {
        return rect;
    }

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 8.0, rect.top() + 20.0),
        Pos2::new(rect.right() - 8.0, rect.bottom() - 6.0),
    );
    let mid_x = inner.center().x;
    let left_box = Rect::from_min_max(inner.min, Pos2::new(mid_x - 5.0, inner.max.y));
    let right_box = Rect::from_min_max(Pos2::new(mid_x + 5.0, inner.min.y), inner.max);

    painter.line_segment(
        [
            Pos2::new(mid_x, inner.top() + 2.0),
            Pos2::new(mid_x, inner.bottom() - 2.0),
        ],
        Stroke::new(1.0, tok.border),
    );

    // Left half: Entry mode (XZ schematic).
    let e_plot = Rect::from_min_max(
        Pos2::new(left_box.left() + 8.0, left_box.top() + 4.0),
        Pos2::new(left_box.right() - 8.0, left_box.bottom() - 16.0),
    );
    // Floor line.
    painter.line_segment(
        [
            Pos2::new(e_plot.left(), e_plot.bottom()),
            Pos2::new(e_plot.right(), e_plot.bottom()),
        ],
        Stroke::new(1.2, tok.border_strong),
    );
    let entry_label = match data.entry_mode {
        EntryStrategy::HelicalRamp => {
            let mut pts = Vec::with_capacity(32);
            let rx = (e_plot.width() * 0.28).clamp(10.0, 26.0);
            let turns = 2.5_f32;
            for i in 0..=30 {
                let t = i as f32 / 30.0;
                let ang = t * turns * std::f32::consts::TAU;
                let x = e_plot.center().x + rx * ang.cos();
                let y = e_plot.top() + 4.0 + t * (e_plot.height() - 6.0);
                pts.push(Pos2::new(x, y));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(1.8, tok.gcode_arc)));
            format!("Helix {:.1} deg", data.ramp_angle_deg)
        }
        EntryStrategy::LinearRamp => {
            let x0 = e_plot.left() + 8.0;
            let x1 = e_plot.right() - 8.0;
            let y0 = e_plot.top() + 4.0;
            let y_mid = e_plot.center().y;
            let y1 = e_plot.bottom() - 2.0;
            painter.add(egui::Shape::line(
                vec![Pos2::new(x0, y0), Pos2::new(x1, y_mid), Pos2::new(x0, y1)],
                Stroke::new(1.8, tok.info_fg),
            ));
            format!("Ramp {:.1} deg", data.ramp_angle_deg)
        }
        EntryStrategy::Plunge => {
            let cx = e_plot.center().x;
            let top = Pos2::new(cx, e_plot.top() + 4.0);
            let bot = Pos2::new(cx, e_plot.bottom() - 2.0);
            painter.line_segment([top, bot], Stroke::new(2.0, tok.warn_fg));
            painter.line_segment(
                [bot, bot + Vec2::new(-4.0, -5.0)],
                Stroke::new(1.6, tok.warn_fg),
            );
            painter.line_segment(
                [bot, bot + Vec2::new(4.0, -5.0)],
                Stroke::new(1.6, tok.warn_fg),
            );
            "Direct Plunge".to_string()
        }
        EntryStrategy::PreDrilled { .. } => {
            let cx = e_plot.center().x;
            let hw = 8.0_f32;
            paint_dashed_line(
                &painter,
                Pos2::new(cx - hw, e_plot.top() + 2.0),
                Pos2::new(cx - hw, e_plot.bottom()),
                3.0,
                2.0,
                Stroke::new(1.0, tok.text_muted),
            );
            paint_dashed_line(
                &painter,
                Pos2::new(cx + hw, e_plot.top() + 2.0),
                Pos2::new(cx + hw, e_plot.bottom()),
                3.0,
                2.0,
                Stroke::new(1.0, tok.text_muted),
            );
            painter.line_segment(
                [
                    Pos2::new(cx, e_plot.top() + 4.0),
                    Pos2::new(cx, e_plot.bottom() - 2.0),
                ],
                Stroke::new(1.8, tok.clean_fg),
            );
            "Pilot Entry".to_string()
        }
    };
    painter.text(
        Pos2::new(left_box.center().x, left_box.bottom() - 6.0),
        Align2::CENTER_CENTER,
        entry_label,
        FontId::monospace(9.5),
        tok.text_secondary,
    );

    // Right half: Tangent Lead-In / Lead-Out & Seam Overlap (XY top-down).
    let l_plot = Rect::from_min_max(
        Pos2::new(right_box.left() + 8.0, right_box.top() + 4.0),
        Pos2::new(right_box.right() - 8.0, right_box.bottom() - 16.0),
    );
    let wall_y = l_plot.top() + l_plot.height() * 0.32;
    // Wall contour line.
    painter.line_segment(
        [
            Pos2::new(l_plot.left() + 2.0, wall_y),
            Pos2::new(l_plot.right() - 2.0, wall_y),
        ],
        Stroke::new(1.8, tok.gcode_feed),
    );
    let entry_x = l_plot.left() + l_plot.width() * 0.36;
    let exit_x = l_plot.right() - l_plot.width() * 0.24;

    if data.lead_in_enabled {
        let arc_r = (l_plot.height() * 0.45).clamp(8.0, 18.0);
        let arc_c = Pos2::new(entry_x, wall_y + arc_r);
        let mut pts = Vec::with_capacity(14);
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            let ang = std::f32::consts::PI - t * std::f32::consts::FRAC_PI_2;
            pts.push(Pos2::new(
                arc_c.x + arc_r * ang.cos(),
                arc_c.y - arc_r * ang.sin(),
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.8, tok.gcode_arc)));
    }
    if data.lead_out_enabled {
        let arc_r = (l_plot.height() * 0.40).clamp(7.0, 16.0);
        let arc_c = Pos2::new(exit_x, wall_y + arc_r);
        let mut pts = Vec::with_capacity(14);
        for i in 0..=12 {
            let t = i as f32 / 12.0;
            let ang = std::f32::consts::FRAC_PI_2 - t * std::f32::consts::FRAC_PI_2;
            pts.push(Pos2::new(
                arc_c.x + arc_r * ang.cos(),
                arc_c.y - arc_r * ang.sin(),
            ));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.5, tok.info_fg)));
    }
    if data.seam_overlap_mm > 1e-4 {
        let overlap_end = (entry_x + 18.0).min(exit_x);
        painter.line_segment(
            [
                Pos2::new(entry_x, wall_y - 3.0),
                Pos2::new(overlap_end, wall_y - 3.0),
            ],
            Stroke::new(2.0, tok.warn_fg),
        );
    }

    let lead_lbl = if data.lead_in_enabled {
        format!(
            "R {} | Seam {}",
            fmt_len_compact(data.lead_in_radius_mm, data.display_unit),
            fmt_len_compact(data.seam_overlap_mm, data.display_unit)
        )
    } else {
        format!(
            "Lead Off | Seam {}",
            fmt_len_compact(data.seam_overlap_mm, data.display_unit)
        )
    };
    painter.text(
        Pos2::new(right_box.center().x, right_box.bottom() - 6.0),
        Align2::CENTER_CENTER,
        lead_lbl,
        FontId::monospace(9.5),
        tok.text_secondary,
    );

    rect
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::theme::{AppTheme, apply_theme};

    fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        let mut out = Vec::new();
        for cs in shapes {
            if let egui::Shape::Text(t) = &cs.shape {
                out.push(t.galley.text().to_owned());
            }
        }
        out
    }

    #[test]
    fn all_four_diagrams_render_fixed_height_ascii_in_dark_and_light_themes() {
        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut rects_per_frame: Vec<[Rect; 5]> = Vec::new();

            for frame in 0..10 {
                let mut rects = [Rect::NOTHING; 5];
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(380.0, 900.0))),
                        time: Some(frame as f64 * 0.032),
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            rects[0] = show_height_clearance_diagram(
                                ui,
                                HeightClearanceDiagramData::Planar {
                                    clearance_z_mm: 25.0,
                                    retract_z_mm: 18.0,
                                    feed_z_mm: 17.0,
                                    top_z_mm: 15.0,
                                    bottom_z_mm: 5.0,
                                    stock_min_z_mm: 0.0,
                                    stock_max_z_mm: 16.0,
                                    model_min_z_mm: 0.0,
                                    model_max_z_mm: 15.0,
                                    valid: true,
                                    display_unit: DisplayUnit::Millimeter,
                                },
                            );
                            rects[1] = show_height_clearance_diagram(
                                ui,
                                HeightClearanceDiagramData::Rotary {
                                    r_clearance_mm: 24.0,
                                    r_retract_mm: 20.0,
                                    r_feed_mm: 17.0,
                                    r_top_mm: 14.1,
                                    r_bottom_mm: 5.0,
                                    stock_outer_r_mm: 14.1,
                                    valid: true,
                                    display_unit: DisplayUnit::Millimeter,
                                },
                            );
                            rects[2] = show_cut_engagement_diagram(
                                ui,
                                &CutEngagementDiagramData {
                                    op_kind: OperationKind::Pocket2D,
                                    tool_diameter_mm: 6.0,
                                    ball_radius_mm: None,
                                    stepdown_ap_mm: 2.0,
                                    stepover_ae_mm: 2.4,
                                    stock_axial_mm: 0.2,
                                    stock_radial_mm: 0.2,
                                    finish_stepdown_mm: None,
                                    finish_passes: 0,
                                    chamfer_width_mm: None,
                                    chamfer_angle_deg: None,
                                    cutter_included_angle_deg: None,
                                    cusp_height_mm: None,
                                    display_unit: DisplayUnit::Millimeter,
                                },
                            );
                            rects[3] = show_spindle_load_deflection_bars(
                                ui,
                                LoadDeflectionBarsData {
                                    spindle_load_pct: Some(58.0),
                                    deflection_pct_diameter: Some(0.45),
                                    tip_deflection_um: Some(27.0),
                                },
                            );
                            rects[4] = show_entry_lead_in_schematic(
                                ui,
                                &EntryLeadInDiagramData {
                                    entry_mode: EntryStrategy::HelicalRamp,
                                    ramp_angle_deg: 2.5,
                                    lead_in_enabled: true,
                                    lead_in_radius_mm: 2.0,
                                    lead_out_enabled: true,
                                    seam_overlap_mm: 0.5,
                                    display_unit: DisplayUnit::Millimeter,
                                },
                            );
                        });
                    },
                );
                out.textures_delta.clear();
                for txt in collect_texts(&out.shapes) {
                    assert!(
                        txt.is_ascii(),
                        "{theme:?} diagram emitted non-ASCII text: {txt:?}"
                    );
                }
                rects_per_frame.push(rects);
            }

            let base = rects_per_frame[1];
            let expected_h = [
                HEIGHT_CLEARANCE_DIAGRAM_H,
                HEIGHT_CLEARANCE_DIAGRAM_H,
                CUT_ENGAGEMENT_DIAGRAM_H,
                LOAD_DEFLECTION_BARS_H,
                ENTRY_LEAD_IN_DIAGRAM_H,
            ];
            for (idx, r) in base.iter().enumerate() {
                assert!(r.width() > 120.0, "diagram {idx} width too small: {r:?}");
                assert!(
                    (r.height() - expected_h[idx]).abs() <= 0.5,
                    "diagram {idx} height mismatch: got {}, expected {}",
                    r.height(),
                    expected_h[idx]
                );
            }
            for (f_idx, frame_rects) in rects_per_frame.iter().enumerate().skip(2) {
                for idx in 0..5 {
                    let dh = (frame_rects[idx].height() - base[idx].height()).abs();
                    let dy = (frame_rects[idx].min.y - base[idx].min.y).abs();
                    assert!(
                        dh <= 1.0 && dy <= 1.0,
                        "{theme:?} frame {f_idx} diagram {idx} drifted: dh={dh}, dy={dy}"
                    );
                }
            }
        }
    }

    #[test]
    fn non_overlapping_ys_separates_equal_plane_values() {
        let equal = [40.0_f32, 40.0, 40.0, 40.0, 40.0];
        let ys = resolve_non_overlapping_ys(&equal, 10.0, 120.0, 18.0);
        for pair in ys.windows(2) {
            assert!(
                pair[1] - pair[0] >= 17.9,
                "labels overlapped despite clamping: {ys:?}"
            );
        }
    }

    #[test]
    fn cut_engagement_chamfer_bevel_and_cutter_flank_align_to_configured_angle() {
        let plot = Rect::from_min_max(Pos2::new(200.0, 26.0), Pos2::new(365.0, 82.0));
        for angle_deg in [30.0_f64, 45.0, 60.0] {
            let geom = compute_chamfer_diagram_geometry(plot, angle_deg, angle_deg);
            let bevel_vec = geom.bevel_bot - geom.bevel_top;
            let bevel_actual = (bevel_vec.x.atan2(bevel_vec.y) as f64).to_degrees();
            assert!(
                (bevel_actual - angle_deg).abs() < 0.05,
                "expected bevel angle {angle_deg:.2} deg, got {bevel_actual:.2} deg"
            );

            let flank_vec = geom.cutter_tip - geom.cutter_left_top;
            let flank_actual = (flank_vec.x.atan2(flank_vec.y) as f64).to_degrees();
            assert!(
                (flank_actual - angle_deg).abs() < 0.05,
                "expected cutter flank angle {angle_deg:.2} deg, got {flank_actual:.2} deg"
            );

            // Both bevel endpoints must lie flush (zero perpendicular offset) on the left flank.
            let dir = flank_vec.normalized();
            for pt in [geom.bevel_top, geom.bevel_bot] {
                let rel = pt - geom.cutter_left_top;
                let perp = (rel.x * dir.y - rel.y * dir.x).abs();
                assert!(
                    perp < 0.1,
                    "bevel point {pt:?} not flush with left cutter flank (perp={perp:.4} px)"
                );
            }
        }
    }

    #[test]
    fn cut_engagement_uses_plain_english_labels_and_finish_band() {
        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 400.0))),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let _ = show_cut_engagement_diagram(
                            ui,
                            &CutEngagementDiagramData {
                                op_kind: OperationKind::Facing,
                                tool_diameter_mm: 6.0,
                                ball_radius_mm: None,
                                stepdown_ap_mm: 2.0,
                                stepover_ae_mm: 3.0,
                                stock_axial_mm: 0.2,
                                stock_radial_mm: 0.1,
                                finish_stepdown_mm: Some(0.25),
                                finish_passes: 1,
                                chamfer_width_mm: None,
                                chamfer_angle_deg: None,
                                cutter_included_angle_deg: None,
                                cusp_height_mm: None,
                                display_unit: DisplayUnit::Millimeter,
                            },
                        );
                    });
                },
            );
            out.textures_delta.clear();
            let texts = collect_texts(&out.shapes);
            assert!(texts.iter().any(|t| t.contains("Stepdown")));
            assert!(texts.iter().any(|t| t.contains("Finish 0.25 mm")));
            assert!(texts.iter().any(|t| t.contains("Floor")));
            assert!(texts.iter().any(|t| t.contains("Stepover")));
            assert!(texts.iter().any(|t| t.contains("Wall")));
            for t in &texts {
                assert!(
                    !t.contains("ap ") && !t.contains("ae ") && !t.contains("ae/D"),
                    "diagram emitted forbidden shorthand: {t:?}"
                );
            }
        }
    }
}
