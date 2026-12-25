//! Unified read-only **Resolved Setup Summary** card backed by `ProjectQuery::InspectSetup`
//! (Part A3).
//!
//! Displays resolved WCS origin/axes, Stock AABB/OBB/cylinder dimensions, Model AABB in WCS,
//! Clearance/Retract heights, 4th-axis rotary envelope, and Probed Pin Datum XY offsets.

use chip_math::DisplayUnit;
use chip_project::{
    ProjectQuery, ProjectSession, QueryContext, QueryOutcome, SetupInspectionReport,
};

use crate::{
    theme::ThemeTokens,
    widgets::{BannerKind, grid_row, inline_banner, inspector_grid, section_card},
};

/// Queries `ProjectQuery::InspectSetup { setup_idx }` against `doc_session` and returns either
/// the canonical [`SetupInspectionReport`] or a user-facing error message.
pub fn query_setup_inspection(
    doc_session: &ProjectSession,
    setup_idx: usize,
    query_ctx: &QueryContext<'_>,
) -> Result<SetupInspectionReport, String> {
    match doc_session.query(ProjectQuery::InspectSetup { setup_idx }, query_ctx) {
        Ok(QueryOutcome::SetupInspection(report)) => Ok(report),
        Ok(_) => Err("unexpected query outcome for InspectSetup".to_string()),
        Err(err) => Err(format!("[{}] {err}", err.error_code())),
    }
}

/// Renders the collapsible **Resolved Setup Summary** card from a pre-queried
/// [`SetupInspectionReport`] (or error banner when `Err`).
pub fn show_resolved_summary_card(
    ui: &mut egui::Ui,
    setup_idx: usize,
    result: &Result<SetupInspectionReport, String>,
    unit: DisplayUnit,
    default_open: bool,
) {
    section_card(
        ui,
        ("setup_resolved_summary_card", setup_idx),
        "Resolved Setup Summary",
        default_open,
        |ui| match result {
            Err(err_msg) => {
                inline_banner(ui, BannerKind::Error, err_msg);
            }
            Ok(rep) => {
                let tok = ThemeTokens::from_ui(ui);
                let fmt = |v_mm: f64| unit.format_length(v_mm);
                let fmt_vec3 =
                    |v: [f64; 3]| format!("({}, {}, {})", fmt(v[0]), fmt(v[1]), fmt(v[2]));
                let fmt_size =
                    |v: [f64; 3]| format!("{} x {} x {}", fmt(v[0]), fmt(v[1]), fmt(v[2]));

                inspector_grid(ui, ("setup_resolved_summary_grid", setup_idx), |ui| {
                    grid_row(ui, "WCS / Post", None, |ui| {
                        ui.monospace(format!(
                            "{} | {}",
                            rep.wcs_slot.short_code(),
                            rep.post_profile
                        ));
                    });
                    grid_row(ui, "WCS Origin (World)", None, |ui| {
                        ui.monospace(fmt_vec3(rep.wcs_origin_world_mm));
                    });
                    grid_row(ui, "WCS Axes (X / Y / Z)", None, |ui| {
                        ui.monospace(format!(
                            "X({:+.2},{:+.2},{:+.2}) Z({:+.2},{:+.2},{:+.2})",
                            rep.wcs_x_axis[0],
                            rep.wcs_x_axis[1],
                            rep.wcs_x_axis[2],
                            rep.wcs_z_axis[0],
                            rep.wcs_z_axis[1],
                            rep.wcs_z_axis[2],
                        ));
                    });
                    grid_row(ui, "Stock Kind / Size", None, |ui| {
                        let extra =
                            match (rep.stock_cylinder_radius_mm, rep.stock_cylinder_length_mm) {
                                (Some(r), Some(len)) => {
                                    format!(" (R {}, L {})", fmt(r), fmt(len))
                                }
                                _ => String::new(),
                            };
                        ui.monospace(format!(
                            "{}: {}{}",
                            rep.stock_kind,
                            fmt_size(rep.stock_size_mm),
                            extra
                        ));
                    });
                    grid_row(ui, "Stock AABB (WCS)", None, |ui| {
                        ui.monospace(format!(
                            "{} .. {}",
                            fmt_vec3(rep.stock_aabb_min_wcs),
                            fmt_vec3(rep.stock_aabb_max_wcs)
                        ));
                    });
                    grid_row(ui, "Model Size (WCS)", None, |ui| {
                        ui.monospace(fmt_size(rep.model_size_mm));
                    });
                    grid_row(ui, "Model AABB (WCS)", None, |ui| {
                        ui.monospace(format!(
                            "{} .. {}",
                            fmt_vec3(rep.model_aabb_min_wcs),
                            fmt_vec3(rep.model_aabb_max_wcs)
                        ));
                    });
                    grid_row(ui, "Clearance / Retract Z", None, |ui| {
                        ui.monospace(format!(
                            "Clear {} | Retract {}",
                            fmt(rep.clearance_z_wcs),
                            fmt(rep.retract_z_wcs)
                        ));
                    });
                    grid_row(ui, "Items", None, |ui| {
                        ui.monospace(format!(
                            "{} op(s) | {} fixture(s) | {} placement(s)",
                            rep.operation_count, rep.enabled_fixture_count, rep.placement_count
                        ));
                    });

                    if let Some(rot) = &rep.rotary {
                        grid_row(ui, "Rotary Envelope", None, |ui| {
                            ui.monospace(format!(
                                "{:?} ({:?}) | R_stock {} | R_clear {}",
                                rot.axis,
                                rot.drive_mode,
                                fmt(rot.stock_outer_radius_mm),
                                fmt(rot.clearance_radius_mm)
                            ));
                        });
                        grid_row(ui, "Rotary Axial U / Guards", None, |ui| {
                            let tail = rot
                                .tailstock_guard_u_mm
                                .map(|u| format!(" | Tail {}", fmt(u)))
                                .unwrap_or_default();
                            ui.monospace(format!(
                                "U [{} .. {}] | Chuck {}{}",
                                fmt(rot.stock_u_min),
                                fmt(rot.stock_u_max),
                                fmt(rot.chuck_guard_u_mm),
                                tail
                            ));
                        });
                    }

                    if let Some(pin) = &rep.probed_pin_datum {
                        grid_row(ui, "Probed Pin Datum", None, |ui| {
                            ui.colored_label(
                                tok.info_fg,
                                egui::RichText::new(format!(
                                    "{} | Pin XY ({}, {}) | WCS Offset ({}, {})",
                                    pin.pin_name,
                                    fmt(pin.pin_xy_wcs_mm[0]),
                                    fmt(pin.pin_xy_wcs_mm[1]),
                                    fmt(pin.wcs_origin_from_pin_xy_mm[0]),
                                    fmt(pin.wcs_origin_from_pin_xy_mm[1]),
                                ))
                                .monospace(),
                            );
                        });
                    }
                });
            }
        },
    );
}
