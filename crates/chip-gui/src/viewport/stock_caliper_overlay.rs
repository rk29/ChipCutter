//! Floating **Simulated Stock Caliper** viewport overlay card (Tool B1).
//!
//! Keeps [`super::overlays`] compact while providing interactive `CAD` / `Simulated Stock` /
//! `Both` source selection, `Point` / `Ray` / `Verify Tabs` / `Groove` / `Rotary U` caliper
//! probes backed strictly by `ProjectQuery::ProbeSimulatedStock`, live spans/cavity/tab/groove/
//! rotary readouts, and plain-ASCII error banners.

use chip_math::DisplayUnit;
use chip_sim::{StockCaliperProbe, StockCaliperReport};
use chip_stock::RotaryUZoneSpec;

use crate::{
    theme::ThemeTokens,
    viewport::{MeasureSourceMode, StockCaliperMode, StockCaliperState},
    widgets::{BadgeTone, BannerKind, IconKind, badge_pill, inline_banner, inline_icon},
};

/// Action emitted by [`draw_stock_caliper_overlay_card`] back to `ChipCutterApp`.
#[derive(Debug, Clone, PartialEq)]
pub enum StockCaliperOverlayAction {
    /// User toggled `CAD` / `Simulated Stock` / `Both` source mode.
    SetSourceMode(MeasureSourceMode),
    /// User selected a stock caliper probe mode (`Point`, `Ray`, `Verify Tabs`, `Groove`, `Rotary U`).
    SetProbeMode(StockCaliperMode),
    /// Execute a typed [`StockCaliperProbe`] via `ProjectQuery::ProbeSimulatedStock`.
    RunProbe(StockCaliperProbe),
    /// Clear active stock caliper probe readout & 3D span gizmos.
    Clear,
}

/// Draws the floating **Simulated Stock Caliper** overlay card inside the 3D viewport when
/// `ViewportPickMode::Measure` is active and simulation results are present (or a caliper readout
/// / error is active).
///
/// Positioned cleanly in the bottom-right corner above the bottom HUD bar so it never collides
/// with the bottom-left CAD measurement readout card when `Both` mode is active.
pub fn draw_stock_caliper_overlay_card(
    ui: &mut egui::Ui,
    viewport_rect: egui::Rect,
    caliper: &mut StockCaliperState,
    has_sim_result: bool,
    unit: DisplayUnit,
) -> Option<StockCaliperOverlayAction> {
    if !has_sim_result
        && caliper.source_mode == MeasureSourceMode::Cad
        && caliper.last_report.is_none()
        && caliper.last_error.is_none()
    {
        return None;
    }
    if viewport_rect.width() < 360.0 || viewport_rect.height() < 220.0 {
        return None;
    }

    let tok = ThemeTokens::from_ui(ui);
    let card_w = (viewport_rect.width() - 24.0).clamp(280.0, 368.0);
    let show_controls = has_sim_result && caliper.source_mode != MeasureSourceMode::Cad;
    let card_h = if show_controls || caliper.last_report.is_some() || caliper.last_error.is_some() {
        268.0_f32.min((viewport_rect.height() - 72.0).max(160.0))
    } else {
        76.0
    };
    let card_rect = egui::Rect::from_min_size(
        egui::pos2(
            viewport_rect.right() - card_w - 12.0,
            viewport_rect.bottom() - card_h - 46.0,
        ),
        egui::vec2(card_w, card_h),
    );

    ui.painter_at(viewport_rect).rect(
        card_rect,
        egui::CornerRadius::same(7),
        tok.hud_bg,
        egui::Stroke::new(1.2, tok.info_border),
        egui::StrokeKind::Inside,
    );

    let inner = card_rect.shrink2(egui::vec2(10.0, 8.0));
    let mut card_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    card_ui.spacing_mut().item_spacing = egui::vec2(6.0, 3.0);

    let mut action = None;

    card_ui.horizontal(|ui| {
        inline_icon(ui, IconKind::Crosshair, tok.info_fg, 14.0);
        ui.strong(
            egui::RichText::new("Measure Source & Stock Caliper")
                .size(12.0)
                .color(tok.text_primary),
        );
    });

    // Source toggle row (`CAD` | `Simulated Stock` | `Both`)
    card_ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.label(
            egui::RichText::new("Source:")
                .size(11.0)
                .color(tok.text_muted),
        );
        for mode in MeasureSourceMode::ALL {
            let enabled = mode == MeasureSourceMode::Cad || has_sim_result;
            let selected = caliper.source_mode == mode;
            if ui
                .add_enabled(enabled, egui::Button::selectable(selected, mode.label()))
                .clicked()
                && !selected
            {
                caliper.source_mode = mode;
                action = Some(StockCaliperOverlayAction::SetSourceMode(mode));
            }
        }
    });

    if !show_controls && caliper.last_report.is_none() && caliper.last_error.is_none() {
        card_ui.weak("Switch Source to Simulated Stock or Both to probe post-sim stock.");
        return action;
    }

    card_ui.separator();

    // Probe mode bar
    card_ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        for pm in StockCaliperMode::ALL {
            let selected = caliper.probe_mode == pm;
            if ui.selectable_label(selected, pm.label()).clicked() && !selected {
                caliper.probe_mode = pm;
                action = Some(StockCaliperOverlayAction::SetProbeMode(pm));
            }
        }
    });

    egui::ScrollArea::vertical()
        .id_salt("stock_caliper_overlay_scroll")
        .auto_shrink([false, false])
        .show(&mut card_ui, |ui| {
            // Compact per-mode numeric inputs + trigger button
            match caliper.probe_mode {
                StockCaliperMode::Point => {
                    ui.horizontal(|ui| {
                        ui.label("XYZ:");
                        for (idx, lbl) in [(0, "X"), (1, "Y"), (2, "Z")] {
                            ui.add(
                                egui::DragValue::new(&mut caliper.point_wcs[idx])
                                    .speed(0.5)
                                    .prefix(format!("{lbl}="))
                                    .max_decimals(3),
                            );
                        }
                        if ui.small_button("Probe").clicked() {
                            action = Some(StockCaliperOverlayAction::RunProbe(
                                StockCaliperProbe::Point {
                                    point_wcs: caliper.point_wcs,
                                },
                            ));
                        }
                    });
                }
                StockCaliperMode::Ray => {
                    ui.horizontal(|ui| {
                        ui.label("Orig:");
                        for (idx, lbl) in [(0, "X"), (1, "Y"), (2, "Z")] {
                            ui.add(
                                egui::DragValue::new(&mut caliper.ray_origin_input[idx])
                                    .speed(0.5)
                                    .prefix(format!("{lbl}="))
                                    .max_decimals(2),
                            );
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label("Dir:");
                        for (idx, lbl) in [(0, "X"), (1, "Y"), (2, "Z")] {
                            ui.add(
                                egui::DragValue::new(&mut caliper.ray_dir_input[idx])
                                    .speed(0.1)
                                    .prefix(format!("{lbl}="))
                                    .max_decimals(2),
                            );
                        }
                        if ui.small_button("Cast Ray").clicked() {
                            action = Some(StockCaliperOverlayAction::RunProbe(
                                StockCaliperProbe::Ray {
                                    origin_wcs: caliper.ray_origin_input,
                                    dir_wcs: caliper.ray_dir_input,
                                },
                            ));
                        }
                    });
                }
                StockCaliperMode::VerifyTabs => {
                    ui.horizontal(|ui| {
                        if ui.small_button("Verify All Holding Tabs").clicked() {
                            action = Some(StockCaliperOverlayAction::RunProbe(
                                StockCaliperProbe::VerifyTabs,
                            ));
                        }
                        if caliper.last_report.is_some() && ui.small_button("Clear").clicked() {
                            action = Some(StockCaliperOverlayAction::Clear);
                        }
                    });
                }
                StockCaliperMode::GrooveSection => {
                    ui.horizontal(|ui| {
                        ui.label("A:");
                        ui.add(
                            egui::DragValue::new(&mut caliper.groove_start_xy[0])
                                .speed(0.5)
                                .prefix("X=")
                                .max_decimals(2),
                        );
                        ui.add(
                            egui::DragValue::new(&mut caliper.groove_start_xy[1])
                                .speed(0.5)
                                .prefix("Y=")
                                .max_decimals(2),
                        );
                        ui.label("Z:");
                        ui.add(
                            egui::DragValue::new(&mut caliper.groove_z_ref_wcs)
                                .speed(0.5)
                                .max_decimals(2),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("B:");
                        ui.add(
                            egui::DragValue::new(&mut caliper.groove_end_xy[0])
                                .speed(0.5)
                                .prefix("X=")
                                .max_decimals(2),
                        );
                        ui.add(
                            egui::DragValue::new(&mut caliper.groove_end_xy[1])
                                .speed(0.5)
                                .prefix("Y=")
                                .max_decimals(2),
                        );
                        if ui.small_button("Measure Groove").clicked() {
                            action = Some(StockCaliperOverlayAction::RunProbe(
                                StockCaliperProbe::GrooveSection {
                                    start_xy_wcs: caliper.groove_start_xy,
                                    end_xy_wcs: caliper.groove_end_xy,
                                    z_ref_wcs: caliper.groove_z_ref_wcs,
                                },
                            ));
                        }
                    });
                }
                StockCaliperMode::RotaryUZones => {
                    ui.horizontal(|ui| {
                        ui.label("U:");
                        ui.add(
                            egui::DragValue::new(&mut caliper.rotary_zone_u_min)
                                .speed(0.5)
                                .prefix("min=")
                                .max_decimals(2),
                        );
                        ui.add(
                            egui::DragValue::new(&mut caliper.rotary_zone_u_max)
                                .speed(0.5)
                                .prefix("max=")
                                .max_decimals(2),
                        );
                        if ui.small_button("Probe U").clicked() {
                            action = Some(StockCaliperOverlayAction::RunProbe(
                                StockCaliperProbe::RotaryUZones {
                                    zones: vec![RotaryUZoneSpec {
                                        u_min_mm: caliper.rotary_zone_u_min,
                                        u_max_mm: caliper.rotary_zone_u_max,
                                    }],
                                    tolerance_mm: caliper.rotary_tolerance_mm,
                                },
                            ));
                        }
                    });
                }
            }

            if let Some(err) = &caliper.last_error {
                ui.add_space(2.0);
                inline_banner(ui, BannerKind::Error, err);
            }

            if let Some(report) = &caliper.last_report {
                ui.separator();
                render_stock_caliper_report_body(ui, report, unit, tok);
                ui.add_space(2.0);
                if ui.small_button("Clear Caliper").clicked() {
                    action = Some(StockCaliperOverlayAction::Clear);
                }
            }
        });

    action
}

/// Renders the formatted body of a [`StockCaliperReport`] (shared by the floating viewport
/// overlay card and headless GUI observation tests).
pub fn render_stock_caliper_report_body(
    ui: &mut egui::Ui,
    report: &StockCaliperReport,
    unit: DisplayUnit,
    tok: ThemeTokens,
) {
    let fmt = |v_mm: f64| unit.format_length(v_mm);
    match report {
        StockCaliperReport::Point(pt) => {
            kv_row(
                ui,
                "Stock Hit",
                &format!(
                    "{} ({})",
                    if pt.hit { "Yes" } else { "Miss" },
                    pt.stock_kind
                ),
                tok,
            );
            if let Some(sz) = pt.surface_z_wcs {
                kv_row(ui, "Surface Z", &fmt(sz), tok);
            }
            if let Some(cd) = pt.cut_depth_mm {
                kv_row(ui, "Cut Depth", &fmt(cd), tok);
            }
            if let Some(thk) = pt.remaining_thickness_mm {
                kv_row(ui, "Remaining Thk", &fmt(thk), tok);
            }
            if let Some(dev) = pt.target_deviation_mm {
                kv_row(ui, "Target Dev", &format!("{dev:+.4} mm"), tok);
            }
            if let Some(r) = pt.rotary_radius_mm {
                kv_row(ui, "Rotary Radius", &fmt(r), tok);
            }
            if let Some(rdev) = pt.rotary_target_deviation_mm {
                kv_row(ui, "Rotary Dev", &format!("{rdev:+.4} mm"), tok);
            }
        }
        StockCaliperReport::Ray(ray) => {
            kv_row(
                ui,
                "Ray Spans",
                &format!(
                    "{} solid span(s), {} cavity(ies)",
                    ray.span_count,
                    ray.cavities.len()
                ),
                tok,
            );
            if let Some(max_cav) = ray.max_cavity_height_mm {
                kv_row(ui, "Max Cavity Height", &fmt(max_cav), tok);
            }
            for (idx, sp) in ray.spans.iter().take(4).enumerate() {
                kv_row(
                    ui,
                    &format!("Span #{}", idx + 1),
                    &format!(
                        "{} (Z {:.2}..{:.2})",
                        fmt(sp.length_mm),
                        sp.entry_wcs[2],
                        sp.exit_wcs[2]
                    ),
                    tok,
                );
            }
            for (idx, cav) in ray.cavities.iter().take(3).enumerate() {
                kv_row(
                    ui,
                    &format!("Cavity #{}", idx + 1),
                    &format!(
                        "{} (Z {:.2}..{:.2})",
                        fmt(cav.height_mm),
                        cav.start_wcs[2],
                        cav.end_wcs[2]
                    ),
                    tok,
                );
            }
        }
        StockCaliperReport::VerifyTabs(tabs) => {
            ui.horizontal(|ui| {
                badge_pill(
                    ui,
                    if tabs.passed {
                        "TABS PASS"
                    } else {
                        "TABS FAIL"
                    },
                    if tabs.passed {
                        BadgeTone::Clean
                    } else {
                        BadgeTone::Error
                    },
                );
                ui.monospace(format!("{}/{} intact", tabs.intact_tabs, tabs.total_tabs));
            });
            kv_row(
                ui,
                "Bridge Height",
                &format!(
                    "min {} / mean {} / max {}",
                    fmt(tabs.min_bridge_height_mm),
                    fmt(tabs.mean_bridge_height_mm),
                    fmt(tabs.max_bridge_height_mm)
                ),
                tok,
            );
            kv_row(
                ui,
                "Max Kerf Bottom Clr",
                &fmt(tabs.max_kerf_bottom_clearance_mm),
                tok,
            );
        }
        StockCaliperReport::GrooveSection(gr) => {
            kv_row(ui, "Groove Depth", &fmt(gr.groove_depth_mm), tok);
            kv_row(
                ui,
                "Top / Bottom Width",
                &format!("{} / {}", fmt(gr.top_width_mm), fmt(gr.bottom_width_mm)),
                tok,
            );
            kv_row(
                ui,
                "Z Min / Max",
                &format!("{} .. {}", fmt(gr.min_z_wcs), fmt(gr.max_z_wcs)),
                tok,
            );
        }
        StockCaliperReport::RotaryUZones(rot) => {
            kv_row(
                ui,
                "Aggregate",
                &format!(
                    "RMS {:.4} mm | In-Tol {:.1}% | Gouge {:.4} mm",
                    rot.rms_mm, rot.in_tol_pct, rot.max_gouge_mm
                ),
                tok,
            );
            for (idx, z) in rot.zones.iter().take(4).enumerate() {
                kv_row(
                    ui,
                    &format!("Zone #{} U[{:.1}..{:.1}]", idx + 1, z.u_min_mm, z.u_max_mm),
                    &format!(
                        "R min {} / mean {} / max {}",
                        fmt(z.min_radius_mm),
                        fmt(z.mean_radius_mm),
                        fmt(z.max_radius_mm)
                    ),
                    tok,
                );
            }
        }
    }
}

fn kv_row(ui: &mut egui::Ui, label: &str, value: &str, tok: ThemeTokens) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{label}:"))
                .size(11.0)
                .color(tok.text_muted),
        );
        ui.monospace(
            egui::RichText::new(value)
                .size(11.0)
                .color(tok.text_primary),
        );
    });
}
