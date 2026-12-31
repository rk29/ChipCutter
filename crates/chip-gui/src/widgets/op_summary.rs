//! Pinned compact **Operation Summary & Health Strip** rendered persistently above the five
//! Operation Inspector tabs (`Tool | Geometry | Heights | Passes | Linking`).
//!
//! Displays a clickable operation status / machinability severity badge, a clickable assigned
//! tool chip (`T# <dia> <kind>` or `"No Tool"`), and a single-line `DisplayUnit`-aware cut
//! telemetry readout (`RPM | Feed | Z range` or rotary `R range`) in strict fixed-height layout
//! with pure `ThemeTokens` colors and pure ASCII glyphs.

use chip_cam::{MachinabilitySeverity, Operation, OperationStatus, ResolvedHeights};
use chip_math::{DisplayUnit, MM_PER_INCH};
use chip_tools::{CutterGeometry, Tool};
use egui::{CornerRadius, FontId, Margin, Pos2, Sense, Stroke, StrokeKind, Ui, Vec2};

use crate::{theme::ThemeTokens, widgets::BadgeTone};

/// Fixed height of the top badge/tool row inside [`show_op_summary_strip`].
pub const OP_SUMMARY_BADGE_ROW_HEIGHT: f32 = 20.0;

/// Fixed height of the bottom telemetry row inside [`show_op_summary_strip`].
pub const OP_SUMMARY_TELEMETRY_ROW_HEIGHT: f32 = 16.0;

/// Click action emitted by [`show_op_summary_strip`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpSummaryStripAction {
    /// No interactive chip was clicked this frame.
    None,
    /// User clicked the assigned tool chip (or `"No Tool"`) -> jump to `[Tool]`.
    JumpToTool,
    /// User clicked a `Needs Re-Pick` status badge -> jump to `[Geometry]`.
    JumpToGeometry,
    /// User clicked a `WARN` / `CRITICAL` machinability badge -> jump to `[Tool]` and expand
    /// `Machinability & Safety`.
    JumpToToolMachinability,
}

/// Read-only snapshot rendered by [`show_op_summary_strip`].
pub struct OpSummaryStripData<'a> {
    pub op: &'a Operation,
    pub active_tool: Option<&'a Tool>,
    pub effective_rpm: Option<f64>,
    pub effective_feed_mm_min: Option<f64>,
    pub resolved_heights: Option<&'a ResolvedHeights>,
    pub rotary_radii: Option<(f64, f64)>,
    pub machinability_severity: Option<MachinabilitySeverity>,
    pub display_unit: DisplayUnit,
}

fn short_cutter_kind(geom: &CutterGeometry) -> &'static str {
    match geom {
        CutterGeometry::FlatEndmill { .. } => "Flat",
        CutterGeometry::BullNoseEndmill { .. } => "Bull",
        CutterGeometry::BallEndmill { .. } => "Ball",
        CutterGeometry::TaperedBallEndmill { .. } => "TaperBall",
        CutterGeometry::ChamferMill { .. } => "Chamfer",
        CutterGeometry::TwistDrill { .. } => "Drill",
        CutterGeometry::FaceMill { .. } => "Face",
        CutterGeometry::ThreadMill { .. } => "Thread",
        CutterGeometry::LollipopEndmill { .. } => "Lollipop",
        CutterGeometry::SlotMill { .. } => "Slot",
        CutterGeometry::DovetailCutter { .. } => "Dovetail",
    }
}

fn format_compact_length(val_mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{val_mm:.1} mm"),
        DisplayUnit::Inch => format!("{:.3} in", val_mm / MM_PER_INCH),
    }
}

fn format_compact_range(prefix: &str, hi_mm: f64, lo_mm: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{prefix} {hi_mm:.1}->{lo_mm:.1} mm"),
        DisplayUnit::Inch => {
            format!(
                "{prefix} {:.3}->{:.3} in",
                hi_mm / MM_PER_INCH,
                lo_mm / MM_PER_INCH
            )
        }
    }
}

fn format_compact_feed(feed_mm_min: f64, unit: DisplayUnit) -> String {
    match unit {
        DisplayUnit::Millimeter => format!("{feed_mm_min:.0} mm/min"),
        DisplayUnit::Inch => format!("{:.1} ipm", feed_mm_min / MM_PER_INCH),
    }
}

fn status_badge_spec(
    op: &Operation,
    mach_severity: Option<MachinabilitySeverity>,
) -> (&'static str, BadgeTone, OpSummaryStripAction, &'static str) {
    if op.suppressed {
        return (
            "Suppressed",
            BadgeTone::Neutral,
            OpSummaryStripAction::None,
            "Operation is suppressed and excluded from generation and posting",
        );
    }
    match &op.runtime_status {
        OperationStatus::Error { .. } => (
            "Error",
            BadgeTone::Error,
            OpSummaryStripAction::JumpToGeometry,
            "Operation failed generation; inspect Geometry and parameters",
        ),
        OperationStatus::NeedsRepick { .. } => (
            "Needs Re-Pick",
            BadgeTone::Warn,
            OpSummaryStripAction::JumpToGeometry,
            "Click to jump to [Geometry] and re-pick orphaned CAD references",
        ),
        OperationStatus::Generating => (
            "Generating",
            BadgeTone::Info,
            OpSummaryStripAction::None,
            "Toolpath generation is currently in progress",
        ),
        OperationStatus::Clean | OperationStatus::Dirty => match mach_severity {
            Some(MachinabilitySeverity::Critical) => (
                "CRITICAL",
                BadgeTone::Error,
                OpSummaryStripAction::JumpToToolMachinability,
                "Critical machinability hazard detected; click to inspect in [Tool]",
            ),
            Some(MachinabilitySeverity::Warning) => (
                "WARN",
                BadgeTone::Warn,
                OpSummaryStripAction::JumpToToolMachinability,
                "Machinability warning detected; click to inspect in [Tool]",
            ),
            _ => match op.runtime_status {
                OperationStatus::Clean => (
                    "Clean",
                    BadgeTone::Clean,
                    OpSummaryStripAction::None,
                    "Toolpath is up to date",
                ),
                _ => (
                    "Dirty",
                    BadgeTone::Dirty,
                    OpSummaryStripAction::None,
                    "Operation parameters changed; press Ctrl+G to regenerate",
                ),
            },
        },
    }
}

/// Paints a single fixed-height clickable rounded chip using semantic [`ThemeTokens`].
fn paint_clickable_chip(
    ui: &mut Ui,
    text: &str,
    tone: BadgeTone,
    tooltip: &str,
    clickable: bool,
    max_width: f32,
) -> egui::Response {
    let tok = ThemeTokens::from_ui(ui);
    let (bg, border, fg) = tone.colors(&tok);
    let font = FontId::proportional(11.0);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), fg);
    let w = (galley.size().x + 12.0).clamp(32.0, max_width.max(40.0));
    let sense = if clickable {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, OP_SUMMARY_BADGE_ROW_HEIGHT), sense);
    if ui.is_rect_visible(rect) {
        let hovered = clickable && resp.hovered();
        let draw_border = if hovered { tok.accent } else { border };
        ui.painter().rect(
            rect,
            CornerRadius::same(4),
            bg,
            Stroke::new(1.0, draw_border),
            StrokeKind::Inside,
        );
        let clip = ui
            .painter()
            .with_clip_rect(rect.shrink2(Vec2::new(4.0, 0.0)));
        let text_pos = Pos2::new(
            (rect.left() + 6.0).max(rect.center().x - galley.size().x * 0.5),
            rect.center().y - galley.size().y * 0.5,
        );
        clip.galley(text_pos, galley, fg);
    }
    resp.on_hover_text(tooltip)
}

/// Formats the tool chip label (pure ASCII, `DisplayUnit`-aware).
pub fn format_tool_chip_label(tool: Option<&Tool>, unit: DisplayUnit) -> String {
    match tool {
        Some(t) => format!(
            "T{} {} {}",
            t.tool_number,
            format_compact_length(t.geometry.cutting_diameter_mm(), unit),
            short_cutter_kind(&t.geometry)
        ),
        None => "No Tool".to_string(),
    }
}

/// Formats the single-line cut telemetry readout (`RPM | Feed | Z/R range`, pure ASCII).
pub fn format_cut_telemetry_line(data: &OpSummaryStripData<'_>) -> String {
    let rpm_str = data
        .effective_rpm
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|rpm| format!("{rpm:.0} RPM"))
        .unwrap_or_else(|| "-- RPM".to_string());

    let feed_str = data
        .effective_feed_mm_min
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|f| format_compact_feed(f, data.display_unit))
        .unwrap_or_else(|| "-- feed".to_string());

    let range_str = if let Some((r_max, r_min)) = data.rotary_radii {
        format_compact_range("R", r_max, r_min, data.display_unit)
    } else if let Some(rh) = data.resolved_heights {
        format_compact_range("Z", rh.top_z_wcs, rh.bottom_z_wcs, data.display_unit)
    } else {
        "Z --".to_string()
    };

    format!("{rpm_str} | {feed_str} | {range_str}")
}

/// Renders the fixed-height pinned **Operation Summary & Health Strip** above the five Operation
/// Inspector tabs.
pub fn show_op_summary_strip(ui: &mut Ui, data: &OpSummaryStripData<'_>) -> OpSummaryStripAction {
    let tok = ThemeTokens::from_ui(ui);
    let mut action = OpSummaryStripAction::None;

    let (status_label, status_tone, status_action, status_tip) =
        status_badge_spec(data.op, data.machinability_severity);
    let tool_label = format_tool_chip_label(data.active_tool, data.display_unit);
    let tool_tone = match data.active_tool {
        None => BadgeTone::Warn,
        Some(t) if !data.op.kind.is_compatible_with_tool(t) => BadgeTone::Error,
        Some(_) => BadgeTone::Accent,
    };
    let tool_tip = if data.active_tool.is_some() {
        "Assigned cutter; click to open the [Tool] tab"
    } else {
        "No cutter assigned; click to assign a tool in [Tool]"
    };
    let telemetry_line = format_cut_telemetry_line(data);

    egui::Frame::NONE
        .fill(tok.panel_bg)
        .stroke(Stroke::new(1.0, tok.border))
        .corner_radius(CornerRadius::same(5))
        .inner_margin(Margin::symmetric(6, 5))
        .show(ui, |ui| {
            let full_w = ui.available_width().max(120.0);
            ui.set_min_width(full_w);

            // Row 1: fixed-height status badge + clickable assigned tool chip.
            ui.allocate_ui_with_layout(
                Vec2::new(full_w, OP_SUMMARY_BADGE_ROW_HEIGHT),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let status_clickable = status_action != OpSummaryStripAction::None;
                    let status_resp = paint_clickable_chip(
                        ui,
                        status_label,
                        status_tone,
                        status_tip,
                        status_clickable,
                        (full_w * 0.44).max(68.0),
                    );
                    if status_clickable && status_resp.clicked() {
                        action = status_action;
                    }

                    let rem_w = ui.available_width().max(56.0);
                    let tool_resp =
                        paint_clickable_chip(ui, &tool_label, tool_tone, tool_tip, true, rem_w);
                    if tool_resp.clicked() {
                        action = OpSummaryStripAction::JumpToTool;
                    }
                },
            );

            ui.add_space(3.0);

            // Row 2: fixed-height single-line cut telemetry readout (clipped, never wraps).
            let (tel_rect, _) = ui.allocate_exact_size(
                Vec2::new(full_w, OP_SUMMARY_TELEMETRY_ROW_HEIGHT),
                Sense::hover(),
            );
            if ui.is_rect_visible(tel_rect) {
                let painter = ui.painter().with_clip_rect(tel_rect);
                painter.text(
                    Pos2::new(tel_rect.left() + 1.0, tel_rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    &telemetry_line,
                    FontId::monospace(10.5),
                    tok.text_secondary,
                );
            }
        });

    action
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cam::{OperationKind, ResolvedHeights};
    use chip_tools::default_starter_tool_library;

    use super::*;
    use crate::theme::{AppTheme, apply_theme};

    #[test]
    fn op_summary_strip_renders_ascii_stable_height_and_handles_tool_chip_click() {
        let lib = default_starter_tool_library();
        let tool = lib.tools[0].clone();
        let mut op = Operation::new("op_sum", "Pocket", OperationKind::Pocket2D);
        op.runtime_status = OperationStatus::Clean;
        let rh = ResolvedHeights {
            clearance_z_wcs: 25.0,
            retract_z_wcs: 18.0,
            feed_z_wcs: 16.0,
            top_z_wcs: 15.0,
            bottom_z_wcs: 5.0,
        };

        for theme in AppTheme::ALL {
            let ctx = egui::Context::default();
            apply_theme(&ctx, theme);
            let mut heights = Vec::new();
            let mut tool_chip_rect = egui::Rect::NOTHING;

            for frame in 0..10 {
                let mut h = 0.0_f32;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            Pos2::ZERO,
                            Vec2::new(360.0, 200.0),
                        )),
                        time: Some(frame as f64 * 0.032),
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            let y0 = ui.cursor().min.y;
                            let data = OpSummaryStripData {
                                op: &op,
                                active_tool: Some(&tool),
                                effective_rpm: Some(12_000.0),
                                effective_feed_mm_min: Some(1200.0),
                                resolved_heights: Some(&rh),
                                rotary_radii: None,
                                machinability_severity: Some(MachinabilitySeverity::Ok),
                                display_unit: DisplayUnit::Millimeter,
                            };
                            let _ = show_op_summary_strip(ui, &data);
                            h = ui.cursor().min.y - y0;
                        });
                    },
                );
                out.textures_delta.clear();
                heights.push(h);
                for cs in &out.shapes {
                    if let egui::Shape::Text(t) = &cs.shape {
                        let txt = t.galley.text();
                        assert!(
                            txt.is_ascii(),
                            "summary strip must render pure ASCII, got {txt:?}"
                        );
                        if txt.starts_with("T1 ") {
                            tool_chip_rect = t.visual_bounding_rect();
                        }
                    }
                }
            }

            let base_h = heights[1];
            for (i, &h) in heights.iter().enumerate().skip(2) {
                assert!(
                    (h - base_h).abs() <= 0.5,
                    "{theme:?} frame {i} drifted: {heights:?}"
                );
            }
            assert!(
                tool_chip_rect.width() > 10.0,
                "expected visible assigned tool chip rect"
            );

            // Click the tool chip and verify JumpToTool action fires.
            let mut fired = OpSummaryStripAction::None;
            let click_pos = tool_chip_rect.center();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        Pos2::ZERO,
                        Vec2::new(360.0, 200.0),
                    )),
                    time: Some(1.0),
                    events: vec![
                        egui::Event::PointerMoved(click_pos),
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: egui::Modifiers::NONE,
                        },
                        egui::Event::PointerButton {
                            pos: click_pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: egui::Modifiers::NONE,
                        },
                    ],
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let data = OpSummaryStripData {
                            op: &op,
                            active_tool: Some(&tool),
                            effective_rpm: Some(12_000.0),
                            effective_feed_mm_min: Some(1200.0),
                            resolved_heights: Some(&rh),
                            rotary_radii: None,
                            machinability_severity: Some(MachinabilitySeverity::Ok),
                            display_unit: DisplayUnit::Millimeter,
                        };
                        fired = show_op_summary_strip(ui, &data);
                    });
                },
            );
            out.textures_delta.clear();
            assert_eq!(fired, OpSummaryStripAction::JumpToTool);
        }
    }

    #[test]
    fn op_summary_strip_formats_inch_and_rotary_ranges_cleanly() {
        let mut op = Operation::new("op_rot", "Rotary", OperationKind::Rotary4AxisSim);
        op.runtime_status = OperationStatus::Dirty;
        let data = OpSummaryStripData {
            op: &op,
            active_tool: None,
            effective_rpm: Some(18_000.0),
            effective_feed_mm_min: Some(2540.0),
            resolved_heights: None,
            rotary_radii: Some((25.4, 12.7)),
            machinability_severity: Some(MachinabilitySeverity::Warning),
            display_unit: DisplayUnit::Inch,
        };
        assert_eq!(format_tool_chip_label(None, DisplayUnit::Inch), "No Tool");
        let line = format_cut_telemetry_line(&data);
        assert!(line.contains("18000 RPM"), "line={line}");
        assert!(line.contains("100.0 ipm"), "line={line}");
        assert!(line.contains("R 1.000->0.500 in"), "line={line}");
        assert!(line.is_ascii());
    }
}
