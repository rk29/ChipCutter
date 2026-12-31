//! **Operation Toolpath Inspector** card backed by `ProjectQuery::InspectToolpath` (Tool B2).
//!
//! Surfaces spatial & rotary bounds, boundary containment margins, distinct cutting Z-levels &
//! stepdowns, lateral stepover & theoretical cusp, entry/linking/retract/tab-ramp alignment,
//! minimum clearances (fixtures, keep-outs, rotary chuck/tailstock, islands, walls, relieved
//! cutter neck), climb-vs-conventional cutting share `%`, and corner-slowdown feed modulation.

use chip_cam::ToolpathInspectionReport;
use chip_math::{DisplayUnit, MM_PER_INCH};
use chip_project::{ProjectQuery, ProjectSession, QueryContext, QueryOutcome};

use crate::{
    theme::ThemeTokens,
    widgets::{BannerKind, grid_row, inline_banner, inspector_grid, section_card},
};

/// Queries `ProjectQuery::InspectToolpath { setup_idx, op_idx, include_clearances }` against
/// `doc_session`.
pub fn query_toolpath_inspection(
    doc_session: &ProjectSession,
    setup_idx: usize,
    op_idx: usize,
    include_clearances: bool,
    query_ctx: &QueryContext<'_>,
) -> Result<ToolpathInspectionReport, String> {
    match doc_session.query(
        ProjectQuery::InspectToolpath {
            setup_idx,
            op_idx,
            include_clearances,
        },
        query_ctx,
    ) {
        Ok(QueryOutcome::ToolpathInspection(report)) => Ok(report),
        Ok(_) => Err("unexpected query outcome for InspectToolpath".to_string()),
        Err(err) => Err(format!("[{}] {err}", err.error_code())),
    }
}

/// Renders the collapsible **Toolpath Geometry & Clearance Inspector** card inside the Operation
/// Inspector (Tool B2).
pub fn show_toolpath_inspector_card(
    ui: &mut egui::Ui,
    setup_idx: usize,
    op_idx: usize,
    result: Option<&Result<ToolpathInspectionReport, String>>,
    unit: DisplayUnit,
    default_open: bool,
) {
    show_toolpath_inspector_card_for_op(ui, setup_idx, op_idx, "", result, unit, default_open);
}

/// Renders the collapsible **Toolpath Geometry & Clearance Inspector** card keyed by `(op_id,
/// "toolpath_clearance_inspector")` so per-operation disclosure state persists cleanly.
pub fn show_toolpath_inspector_card_for_op(
    ui: &mut egui::Ui,
    setup_idx: usize,
    op_idx: usize,
    op_id: &str,
    result: Option<&Result<ToolpathInspectionReport, String>>,
    unit: DisplayUnit,
    default_open: bool,
) {
    let Some(res) = result else {
        return;
    };
    section_card(
        ui,
        ("op_toolpath_inspector_card", setup_idx, op_idx, op_id),
        "Toolpath Geometry & Clearance Inspector",
        default_open,
        |ui| match res {
            Err(err_msg) => {
                inline_banner(ui, BannerKind::Error, err_msg);
            }
            Ok(rep) => {
                let tok = ThemeTokens::from_ui(ui);
                let fmt = |v_mm: f64| unit.format_length(v_mm);
                let fmt_feed = |f_mm_min: f64| match unit {
                    DisplayUnit::Millimeter => format!("{f_mm_min:.0} mm/min"),
                    DisplayUnit::Inch => format!("{:.1} ipm", f_mm_min / MM_PER_INCH),
                };

                inspector_grid(ui, ("op_tp_inspect_grid", setup_idx, op_idx), |ui| {
                    // 1. Spatial & Rotary Envelope
                    grid_row(ui, "Cutting Bounds (WCS)", None, |ui| {
                        ui.monospace(format!(
                            "X[{}..{}] Y[{}..{}] Z[{}..{}]",
                            fmt(rep.cutting_bounds_min_wcs[0]),
                            fmt(rep.cutting_bounds_max_wcs[0]),
                            fmt(rep.cutting_bounds_min_wcs[1]),
                            fmt(rep.cutting_bounds_max_wcs[1]),
                            fmt(rep.cutting_bounds_min_wcs[2]),
                            fmt(rep.cutting_bounds_max_wcs[2]),
                        ));
                    });
                    if let (Some(rmin), Some(rmax)) = (rep.min_rapid_z_wcs, rep.max_rapid_z_wcs) {
                        grid_row(ui, "Rapid / Retract Z", None, |ui| {
                            let ret = rep
                                .min_retract_z_wcs
                                .map(|z| format!(" | Min Retract {}", fmt(z)))
                                .unwrap_or_default();
                            ui.monospace(format!(
                                "Rapid [{}..{}] | Lifts: {}{ret}",
                                fmt(rmin),
                                fmt(rmax),
                                rep.summary.rapid_lifts_inserted
                            ));
                        });
                    }
                    if let (Some(amin), Some(amax)) =
                        (rep.rotary_angle_min_deg, rep.rotary_angle_max_deg)
                    {
                        grid_row(ui, "Rotary Envelope", None, |ui| {
                            let r_str = match (rep.rotary_r_min_mm, rep.rotary_r_max_mm) {
                                (Some(lo), Some(hi)) => {
                                    format!(" | R[{}..{}]", fmt(lo), fmt(hi))
                                }
                                _ => String::new(),
                            };
                            let u_str = match (rep.rotary_u_min_mm, rep.rotary_u_max_mm) {
                                (Some(lo), Some(hi)) => {
                                    format!(" | U[{}..{}]", fmt(lo), fmt(hi))
                                }
                                _ => String::new(),
                            };
                            ui.monospace(format!(
                                "Angle [{amin:.1}..{amax:.1}] deg (span {:.1} deg){r_str}{u_str}",
                                rep.rotary_angular_span_deg
                            ));
                        });
                    }

                    // 2. Boundary Containment
                    grid_row(ui, "Stock Boundary Margin", None, |ui| {
                        ui.monospace(format!(
                            "Min Margin {} | Max Outside {}",
                            fmt(rep.stock_min_margin_xy_mm),
                            fmt(rep.stock_max_outside_xy_mm),
                        ));
                    });

                    // 3. Z-Levels & Stepdowns
                    grid_row(ui, "Z-Levels & Stepdowns", None, |ui| {
                        let sd = match (rep.min_stepdown_mm, rep.max_stepdown_mm) {
                            (Some(lo), Some(hi)) => {
                                let uni = if rep.stepdown_uniform {
                                    "uniform"
                                } else {
                                    "variable"
                                };
                                format!(" | dZ {}..{} ({uni})", fmt(lo), fmt(hi))
                            }
                            _ => String::new(),
                        };
                        ui.monospace(format!("{} level(s){sd}", rep.distinct_z_level_count));
                    });

                    // 4. Lateral Stepover & Cusp
                    if rep.median_stepover_mm.is_some() || rep.theoretical_cusp_mm.is_some() {
                        grid_row(ui, "Stepover & Cusp", None, |ui| {
                            let ae = match (
                                rep.min_stepover_mm,
                                rep.median_stepover_mm,
                                rep.max_stepover_mm,
                            ) {
                                (Some(lo), Some(med), Some(hi)) => {
                                    format!("ae med {} [{}..{}]", fmt(med), fmt(lo), fmt(hi))
                                }
                                _ => "ae n/a".to_string(),
                            };
                            let cusp = rep
                                .theoretical_cusp_mm
                                .map(|c| format!(" | Cusp {}", fmt(c)))
                                .unwrap_or_default();
                            ui.monospace(format!("{ae}{cusp}"));
                        });
                    }

                    // 5. Entry / Linking / Tabs
                    grid_row(ui, "Entry & Linking", None, |ui| {
                        let modes = if rep.detected_entry_modes.is_empty() {
                            "none".to_string()
                        } else {
                            rep.detected_entry_modes
                                .iter()
                                .map(|m| m.slug())
                                .collect::<Vec<_>>()
                                .join(", ")
                        };
                        let helix = match (rep.helical_pitch_mm, rep.helical_orbit_radius_mm) {
                            (Some(p), Some(r)) => {
                                format!(" | Helix pitch {}, R {}", fmt(p), fmt(r))
                            }
                            _ => String::new(),
                        };
                        ui.monospace(format!("{modes}{helix}"));
                    });

                    if rep.summary.tab_marker_count > 0 || rep.min_tab_bridge_height_mm.is_some() {
                        grid_row(ui, "Tab Alignment", None, |ui| {
                            let err = rep
                                .tab_marker_vs_ramp_center_err_mm
                                .map(|e| format!(" | Err {}", fmt(e)))
                                .unwrap_or_default();
                            let bh = rep
                                .min_tab_bridge_height_mm
                                .map(|h| format!(" | Min Bridge {}", fmt(h)))
                                .unwrap_or_default();
                            ui.monospace(format!(
                                "{} tab(s), {} ramp(s){bh}{err}",
                                rep.summary.tab_marker_count, rep.summary.tab_ramp_move_count
                            ));
                        });
                    }

                    // 6. Minimum Clearances
                    let mut clr_parts = Vec::new();
                    if let Some(c) = rep.min_fixture_clearance_3d_mm {
                        clr_parts.push(format!("Fixture 3D {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_rapid_over_fixture_z_clearance_mm {
                        clr_parts.push(format!("Rapid-Over-Fix Z {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_keepout_clearance_xy_mm {
                        clr_parts.push(format!("Keep-Out XY {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_chuck_clearance_mm {
                        clr_parts.push(format!("Chuck {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_tailstock_clearance_mm {
                        clr_parts.push(format!("Tailstock {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_island_clearance_xy_mm {
                        clr_parts.push(format!("Island XY {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_wall_clearance_xy_mm {
                        clr_parts.push(format!("Wall XY {}", fmt(c)));
                    }
                    if let Some(c) = rep.min_relieved_neck_clearance_mm {
                        clr_parts.push(format!("Neck {}", fmt(c)));
                    }
                    if !clr_parts.is_empty() {
                        grid_row(ui, "Min Clearances", None, |ui| {
                            ui.colored_label(
                                tok.info_fg,
                                egui::RichText::new(clr_parts.join(" | ")).monospace(),
                            );
                        });
                    }

                    // 7. Kinematics: Climb Share & Corner Feed Modulation
                    grid_row(ui, "Climb / Conv Share", None, |ui| {
                        ui.monospace(format!(
                            "Climb {:.1}% | Conv {:.1}%",
                            rep.climb_cutting_share_pct, rep.conventional_cutting_share_pct
                        ));
                    });
                    grid_row(ui, "Feed Modulation", None, |ui| {
                        ui.monospace(format!(
                            "{} .. {} (med {}) | Slowdowns: {}",
                            fmt_feed(rep.feed_min_mm_min),
                            fmt_feed(rep.feed_max_mm_min),
                            fmt_feed(rep.feed_median_mm_min),
                            rep.corner_slowdown_count
                        ));
                    });
                });
            }
        },
    );
}
