use chip_math::{DVec3, DisplayUnit, MM_PER_INCH};
use chip_sim::{ScrubSnapshot, SetupSimulationResult, StockErrorReport, SurfaceFinishReport};
use chip_stock::{
    cutting_speed_to_heatmap_rgba, deviation_to_heatmap_rgba, finish_estimate_to_heatmap_rgba,
};
use chip_tools::WorkpieceMaterialProfile;

use crate::{
    theme::ThemeTokens,
    widgets::{BadgeTone, badge_pill, drag_length_mm, format_error_report_summary},
};

use super::{SimStockDisplayMode, SimulationUiAction, format_cusp_height, format_surface_speed};

#[inline]
fn rgba_f32_to_color32(rgba: [f32; 4]) -> egui::Color32 {
    egui::Color32::from_rgb(
        (rgba[0].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[1].clamp(0.0, 1.0) * 255.0) as u8,
        (rgba[2].clamp(0.0, 1.0) * 255.0) as u8,
    )
}

/// Renders the quantitative Stock-vs-Target Error-Volume & RMS Metrology dashboard inside the
/// Simulation Timeline pane (`06-simulation.md` / Phase 11 M40, extended M89).
#[allow(clippy::too_many_arguments)]
pub(super) fn show_error_metrics_dashboard(
    ui: &mut egui::Ui,
    res: &SetupSimulationResult,
    rep: &StockErrorReport,
    snap: Option<&ScrubSnapshot>,
    display_unit: DisplayUnit,
    heatmap_tolerance_mm: &mut f64,
    heatmap_max_scale_mm: &mut f64,
    show_error_heatmap: &mut bool,
) -> Option<SimulationUiAction> {
    let mut action = None;
    ui.add_space(1.0);
    let snap_rot_deg = snap.map_or(0.0, |s| s.rotary_deg);
    let locate_wcs = |loc: DVec3| -> DVec3 {
        if let Some(rot) = res.rotary_spec()
            && snap_rot_deg.abs() > 1e-6
        {
            rot.rotate_point_wcs(loc, snap_rot_deg)
        } else {
            loc
        }
    };
    let engine_tag = if res.is_cylindrical() {
        "4-axis polar"
    } else if res.is_rotary() {
        "4-axis tri-dexel"
    } else {
        res.engine.short_slug()
    };

    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(6, 3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal_wrapped(|ui| {
                ui.strong(format!("Error Metrics ({engine_tag})"));
                ui.separator();
                badge_pill(
                    ui,
                    &format!("In-Tol: {:.1}%", rep.in_tolerance_surface_pct),
                    if rep.in_tolerance_surface_pct >= 90.0 {
                        BadgeTone::Clean
                    } else {
                        BadgeTone::Warn
                    },
                );
                if let Some(stub_mm3) = rep.holding_stub_volume_mm3 {
                    let stub_label = match display_unit {
                        DisplayUnit::Millimeter => format!("Holding Stub: {stub_mm3:.0} mm^3"),
                        DisplayUnit::Inch => {
                            let mm3_per_in3 = MM_PER_INCH * MM_PER_INCH * MM_PER_INCH;
                            format!("Holding Stub: {:.3} in^3", stub_mm3 / mm3_per_in3)
                        }
                    };
                    badge_pill(ui, &stub_label, BadgeTone::Info).on_hover_text(
                        "Unmachined rotary chuck/tailstock holding stub outside the target part axial bounds (excluded from part surface RMS, Max Excess, and In-Tol %).",
                    );
                }
                ui.separator();
                ui.label("Tol (±):").on_hover_text(
                    "Tolerance band (+/-) shown in green on the Error Heatmap and used for In-Tol % (updates live)",
                );
                let _ = drag_length_mm(
                    ui,
                    "metrology_heatmap_tol",
                    heatmap_tolerance_mm,
                    display_unit,
                    0.005,
                    5.0,
                    0.005,
                    76.0,
                );
                ui.label("Heatmap Max Scale (±):").on_hover_text(
                    "Full-saturation signed deviation magnitude for the red/blue Error Heatmap color bar (0.05..20.0 mm)",
                );
                let _ = drag_length_mm(
                    ui,
                    "metrology_heatmap_max_scale",
                    heatmap_max_scale_mm,
                    display_unit,
                    0.05,
                    20.0,
                    0.05,
                    76.0,
                );
                ui.separator();
                ui.checkbox(show_error_heatmap, "Heatmap")
                    .on_hover_text(
                        "Enable or disable the 3D Error Heatmap overlay (uncheck for faster stock display)",
                    );
                paint_heatmap_legend(ui, *heatmap_tolerance_mm, *heatmap_max_scale_mm);
            });

            ui.horizontal_wrapped(|ui| {
                ui.monospace(format_error_report_summary(rep, display_unit));
                if let Some(loc) = rep.max_excess_location_wcs
                    && ui
                        .small_button("Locate Excess")
                        .on_hover_text(format!(
                            "Center camera on worst uncut excess at WCS ({:.2}, {:.2}, {:.2})",
                            loc.x, loc.y, loc.z
                        ))
                        .clicked()
                {
                    action = Some(SimulationUiAction::CenterCameraWcs(locate_wcs(loc)));
                }
                if let Some(loc) = rep.max_gouge_location_wcs
                    && rep.max_gouge_mm > 1e-4
                    && ui
                        .small_button("Locate Gouge")
                        .on_hover_text(format!(
                            "Center camera on deepest gouge at WCS ({:.2}, {:.2}, {:.2})",
                            loc.x, loc.y, loc.z
                        ))
                        .clicked()
                {
                    action = Some(SimulationUiAction::CenterCameraWcs(locate_wcs(loc)));
                }
            });

            if !rep.per_operation.is_empty() {
                egui::CollapsingHeader::new(format!(
                    "Per-Operation Error Progression ({} ops)",
                    rep.per_operation.len()
                ))
                .id_salt("sim_per_op_error_table")
                .default_open(false)
                .show(ui, |ui| {
                    egui::Grid::new("sim_per_op_error_grid")
                        .striped(true)
                        .spacing([12.0, 2.0])
                        .show(ui, |ui| {
                            ui.strong("Operation");
                            ui.strong("Removed (mm^3)");
                            ui.strong("Excess (mm^3)");
                            ui.strong("Gouge (mm^3)");
                            ui.strong("Total Err (mm^3)");
                            ui.strong("RMS (mm)");
                            ui.end_row();
                            for (idx, snap_op) in rep.per_operation.iter().enumerate() {
                                ui.label(format!("{}. {}", idx + 1, snap_op.op_name));
                                ui.monospace(format!("{:.1}", snap_op.removed_volume_mm3));
                                ui.monospace(format!("{:.1}", snap_op.excess_volume_mm3));
                                ui.monospace(format!("{:.1}", snap_op.gouge_volume_mm3));
                                ui.monospace(format!("{:.1}", snap_op.total_error_volume_mm3));
                                ui.monospace(format!("{:.4}", snap_op.rms_error_mm));
                                ui.end_row();
                            }
                        });
                });
            }
        });

    action
}

fn paint_heatmap_legend(ui: &mut egui::Ui, tol_mm: f64, max_scale_mm: f64) {
    let scale = max_scale_mm.max(tol_mm * 2.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.small("Gouge (-)");
        let bar_w = 84.0;
        let bar_h = 10.0;
        let (rect, _resp) = ui.allocate_exact_size(egui::vec2(bar_w, bar_h), egui::Sense::hover());
        let painter = ui.painter();
        let steps = 21usize;
        let sw = rect.width() / steps as f32;
        for s in 0..steps {
            let u = (s as f64 + 0.5) / steps as f64;
            let dev = (u * 2.0 - 1.0) * scale;
            let col = rgba_f32_to_color32(deviation_to_heatmap_rgba(dev, tol_mm, scale));
            let r = egui::Rect::from_min_max(
                egui::pos2(rect.left() + s as f32 * sw, rect.top()),
                egui::pos2(rect.left() + (s + 1) as f32 * sw + 0.5, rect.bottom()),
            );
            painter.rect_filled(r, 0.0, col);
        }
        let tok = ThemeTokens::from_ui(ui);
        painter.rect_stroke(
            rect,
            1.0,
            egui::Stroke::new(1.0, tok.border),
            egui::StrokeKind::Outside,
        );
        ui.small("Excess (+)");
    });
}

/// Renders the quantitative **Surface Speed & Finish Estimate** diagnostics card inside the
/// Simulation Timeline pane (`p38-m2`) with perceptual gradient colorbars, unit-aware cutting
/// speed (`m/min` / `SFM`) and cusp-height (`um` / `uin`) readouts, and per-operation alerts.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_surface_finish_card(
    ui: &mut egui::Ui,
    active_mode: SimStockDisplayMode,
    report: Option<&SurfaceFinishReport>,
    material: &WorkpieceMaterialProfile,
    display_unit: DisplayUnit,
    target_cusp_um: f64,
    max_cusp_um: f64,
    is_remeshing: bool,
) {
    let tok = ThemeTokens::from_ui(ui);
    ui.add_space(2.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            egui::CollapsingHeader::new("Surface Speed & Finish Estimate")
                .id_salt("sim_surface_finish_diagnostics_card")
                .default_open(true)
                .show(ui, |ui| {
                    let lo_vc = material.recommended_sfm_range_m_min.0.max(1.0);
                    let hi_vc = material.recommended_sfm_range_m_min.1.max(lo_vc + 1.0);
                    let target_vc = 0.5 * (lo_vc + hi_vc);

                    ui.horizontal_wrapped(|ui| {
                        let mode_badge = match active_mode {
                            SimStockDisplayMode::CuttingSpeedHeatmap => "Mode: Cutting Speed",
                            SimStockDisplayMode::FinishEstimateHeatmap => "Mode: Finish Estimate",
                            _ => "Surface Analysis",
                        };
                        badge_pill(ui, mode_badge, BadgeTone::Info);

                        if let Some(rep) = report {
                            let score_pct = (rep.estimated_finish_score * 100.0).clamp(0.0, 100.0);
                            let score_tone = if score_pct >= 80.0 && rep.rubbing_area_pct < 5.0 {
                                BadgeTone::Clean
                            } else if score_pct >= 55.0 {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Error
                            };
                            badge_pill(ui, &format!("Finish: {score_pct:.0}%"), score_tone);

                            if rep.rubbing_area_pct > 0.05 {
                                badge_pill(
                                    ui,
                                    &format!("Rubbing: {:.1}%", rep.rubbing_area_pct),
                                    if rep.rubbing_area_pct >= 10.0 {
                                        BadgeTone::Error
                                    } else {
                                        BadgeTone::Warn
                                    },
                                );
                            }
                            if rep.dwell_area_pct > 0.05 {
                                badge_pill(
                                    ui,
                                    &format!("Dwell: {:.1}%", rep.dwell_area_pct),
                                    BadgeTone::Warn,
                                );
                            }
                            if rep.speed_spike_area_pct > 0.05 {
                                badge_pill(
                                    ui,
                                    &format!("Spike: {:.1}%", rep.speed_spike_area_pct),
                                    BadgeTone::Error,
                                );
                            }
                        } else if is_remeshing {
                            ui.weak("Computing surface speed & finish metrics...");
                        }

                        ui.separator();
                        if active_mode == SimStockDisplayMode::FinishEstimateHeatmap {
                            paint_finish_estimate_legend(
                                ui,
                                target_cusp_um,
                                max_cusp_um,
                                display_unit,
                            );
                        } else {
                            paint_cutting_speed_legend(ui, lo_vc, target_vc, hi_vc, display_unit);
                        }
                    });

                    if let Some(rep) = report {
                        let vc_unit = display_unit.surface_speed_suffix();
                        let rec_lo = display_unit.surface_speed_from_m_min(lo_vc);
                        let rec_hi = display_unit.surface_speed_from_m_min(hi_vc);
                        ui.horizontal_wrapped(|ui| {
                            ui.monospace(format!(
                                "Vc Min {} | Med {} | Max {} (Rec {:.0}-{:.0} {})",
                                format_surface_speed(rep.min_vc_m_min, display_unit),
                                format_surface_speed(rep.median_vc_m_min, display_unit),
                                format_surface_speed(rep.max_vc_m_min, display_unit),
                                rec_lo,
                                rec_hi,
                                vc_unit,
                            ));
                            ui.separator();
                            ui.monospace(format!(
                                "Rub {:.1}% | Dwell {:.1}% | Spike {:.1}% | Cusp Med {} (P95 {})",
                                rep.rubbing_area_pct,
                                rep.dwell_area_pct,
                                rep.speed_spike_area_pct,
                                format_cusp_height(rep.median_estimated_cusp_um, display_unit),
                                format_cusp_height(rep.p95_estimated_cusp_um, display_unit),
                            ));
                        });

                        if !rep.per_operation.is_empty() {
                            egui::CollapsingHeader::new(format!(
                                "Per-Operation Surface Finish ({} ops)",
                                rep.per_operation.len()
                            ))
                            .id_salt("sim_per_op_surface_finish_table")
                            .default_open(false)
                            .show(ui, |ui| {
                                egui::Grid::new("sim_per_op_surface_finish_grid")
                                    .striped(true)
                                    .spacing([12.0, 2.0])
                                    .show(ui, |ui| {
                                        ui.strong("Operation");
                                        ui.strong(format!("Med Vc ({vc_unit})"));
                                        ui.strong("Rub %");
                                        ui.strong("Dwell %");
                                        ui.strong("Spike %");
                                        ui.strong("Med Cusp");
                                        ui.strong("Score");
                                        ui.end_row();
                                        for op in &rep.per_operation {
                                            ui.label(format!(
                                                "{}. {} (T{})",
                                                op.op_idx + 1,
                                                op.op_name,
                                                op.tool_number
                                            ));
                                            ui.monospace(format!(
                                                "{:.1}",
                                                display_unit
                                                    .surface_speed_from_m_min(op.median_vc_m_min)
                                            ));
                                            if op.rubbing_area_pct > 0.05 {
                                                ui.colored_label(
                                                    tok.warn_fg,
                                                    format!("{:.1}%", op.rubbing_area_pct),
                                                );
                                            } else {
                                                ui.monospace("0.0%");
                                            }
                                            if op.dwell_area_pct > 0.05 {
                                                ui.colored_label(
                                                    tok.warn_fg,
                                                    format!("{:.1}%", op.dwell_area_pct),
                                                );
                                            } else {
                                                ui.monospace("0.0%");
                                            }
                                            if op.speed_spike_area_pct > 0.05 {
                                                ui.colored_label(
                                                    tok.error_fg,
                                                    format!("{:.1}%", op.speed_spike_area_pct),
                                                );
                                            } else {
                                                ui.monospace("0.0%");
                                            }
                                            ui.monospace(format_cusp_height(
                                                op.median_estimated_cusp_um,
                                                display_unit,
                                            ));
                                            ui.monospace(format!(
                                                "{:.0}%",
                                                (op.estimated_finish_score * 100.0)
                                                    .clamp(0.0, 100.0)
                                            ));
                                            ui.end_row();
                                        }
                                    });
                            });
                        }
                    } else if !is_remeshing {
                        ui.weak(
                            "Switch Stock mode to Speed or Finish to compute per-surface cutting speed and cusp estimates.",
                        );
                    }
                });
        });
}

fn paint_cutting_speed_legend(
    ui: &mut egui::Ui,
    min_m_min: f64,
    target_m_min: f64,
    max_m_min: f64,
    display_unit: DisplayUnit,
) {
    let spike = 1.35 * max_m_min.max(min_m_min + 1.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.small("0 (Rub)");
        let bar_w = 104.0;
        let bar_h = 10.0;
        let (rect, _resp) = ui.allocate_exact_size(egui::vec2(bar_w, bar_h), egui::Sense::hover());
        let painter = ui.painter();
        let steps = 24usize;
        let sw = rect.width() / steps as f32;
        for s in 0..steps {
            let u = (s as f64 + 0.5) / steps as f64;
            let vc = u * spike;
            let col = rgba_f32_to_color32(cutting_speed_to_heatmap_rgba(
                vc,
                min_m_min,
                target_m_min,
                max_m_min,
            ));
            let r = egui::Rect::from_min_max(
                egui::pos2(rect.left() + s as f32 * sw, rect.top()),
                egui::pos2(rect.left() + (s + 1) as f32 * sw + 0.5, rect.bottom()),
            );
            painter.rect_filled(r, 0.0, col);
        }
        let tok = ThemeTokens::from_ui(ui);
        painter.rect_stroke(
            rect,
            1.0,
            egui::Stroke::new(1.0, tok.border),
            egui::StrokeKind::Outside,
        );
        ui.small(format!(
            "{} (Spike)",
            format_surface_speed(spike, display_unit)
        ));
    });
}

fn paint_finish_estimate_legend(
    ui: &mut egui::Ui,
    target_cusp_um: f64,
    max_cusp_um: f64,
    display_unit: DisplayUnit,
) {
    let hi = max_cusp_um.max(target_cusp_um + 1.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.small("Smooth (0)");
        let bar_w = 104.0;
        let bar_h = 10.0;
        let (rect, _resp) = ui.allocate_exact_size(egui::vec2(bar_w, bar_h), egui::Sense::hover());
        let painter = ui.painter();
        let steps = 24usize;
        let sw = rect.width() / steps as f32;
        for s in 0..steps {
            let u = (s as f64 + 0.5) / steps as f64;
            let cusp = u * hi;
            let col =
                rgba_f32_to_color32(finish_estimate_to_heatmap_rgba(cusp, target_cusp_um, hi));
            let r = egui::Rect::from_min_max(
                egui::pos2(rect.left() + s as f32 * sw, rect.top()),
                egui::pos2(rect.left() + (s + 1) as f32 * sw + 0.5, rect.bottom()),
            );
            painter.rect_filled(r, 0.0, col);
        }
        let tok = ThemeTokens::from_ui(ui);
        painter.rect_stroke(
            rect,
            1.0,
            egui::Stroke::new(1.0, tok.border),
            egui::StrokeKind::Outside,
        );
        ui.small(format!("{} (Rough)", format_cusp_height(hi, display_unit)));
    });
}
