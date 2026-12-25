//! **Setup Layout & Workholding Clearances** card backed by
//! `ProjectQuery::MeasureSetupClearances` (Tool B3).
//!
//! Displays part-to-part / rectangular & polar pattern / nested sheet gap matrices, stock border
//! margins, vise jaw engagement & base Z clearance, parallels open channel width, V-block
//! tangency seating, clamp spans, 1-2-3 setup block spacing, flip-jig dowel symmetry & part
//! clearance, and multi-body instance poses.

use chip_math::DisplayUnit;
use chip_project::{
    ProjectQuery, ProjectSession, QueryContext, QueryOutcome, SetupClearanceReport,
};

use crate::{
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, badge_pill, grid_row, inline_banner, inspector_grid, section_card,
    },
};

/// Queries `ProjectQuery::MeasureSetupClearances { setup_idx }` against `doc_session`.
pub fn query_setup_clearances(
    doc_session: &ProjectSession,
    setup_idx: usize,
    query_ctx: &QueryContext<'_>,
) -> Result<SetupClearanceReport, String> {
    match doc_session.query(
        ProjectQuery::MeasureSetupClearances { setup_idx },
        query_ctx,
    ) {
        Ok(QueryOutcome::SetupClearances(report)) => Ok(report),
        Ok(_) => Err("unexpected query outcome for MeasureSetupClearances".to_string()),
        Err(err) => Err(format!("[{}] {err}", err.error_code())),
    }
}

/// Renders the collapsible **Setup Layout & Workholding Clearances** card (Tool B3).
pub fn show_setup_clearances_card(
    ui: &mut egui::Ui,
    setup_idx: usize,
    result: &Result<SetupClearanceReport, String>,
    unit: DisplayUnit,
    default_open: bool,
) {
    section_card(
        ui,
        ("setup_layout_clearances_card", setup_idx),
        "Setup Layout & Workholding Clearances",
        default_open,
        |ui| match result {
            Err(err_msg) => {
                inline_banner(ui, BannerKind::Error, err_msg);
            }
            Ok(rep) => {
                let tok = ThemeTokens::from_ui(ui);
                let fmt = |v_mm: f64| unit.format_length(v_mm);

                // 1. Summary & Stock Border Margins
                inspector_grid(ui, ("setup_clearances_overview_grid", setup_idx), |ui| {
                    grid_row(ui, "Placed Instances", None, |ui| {
                        ui.monospace(format!("{}", rep.placed_instance_count));
                    });
                    if let Some(min_gap) = rep.min_part_to_part_gap_mm {
                        grid_row(ui, "Min Part-to-Part Gap", None, |ui| {
                            let tone = if min_gap < 0.05 {
                                BadgeTone::Warn
                            } else {
                                BadgeTone::Clean
                            };
                            badge_pill(ui, &fmt(min_gap), tone);
                        });
                    }
                    if let Some(ang) = rep.polar_angular_spacing_deg {
                        grid_row(ui, "Polar Angular Spacing", None, |ui| {
                            ui.monospace(format!("{ang:.2} deg"));
                        });
                    }
                    let m = rep.stock_border_margins;
                    grid_row(ui, "Min XY Border Margin", None, |ui| {
                        ui.monospace(fmt(m.min_xy_margin_mm));
                    });
                    grid_row(ui, "Stock Borders (X / Y / Z)", None, |ui| {
                        ui.monospace(format!(
                            "X [{}, {}] | Y [{}, {}] | Z [{}, {}]",
                            fmt(m.min_x_mm),
                            fmt(m.max_x_mm),
                            fmt(m.min_y_mm),
                            fmt(m.max_y_mm),
                            fmt(m.min_z_mm),
                            fmt(m.max_z_mm),
                        ));
                    });
                    if let Some(ff) = rep.min_fixture_to_fixture_gap_mm {
                        grid_row(ui, "Min Fixture-to-Fixture", None, |ui| {
                            ui.monospace(fmt(ff));
                        });
                    }
                    if let Some(sf) = rep.min_stock_to_fixture_gap_mm {
                        grid_row(ui, "Min Stock-to-Fixture", None, |ui| {
                            ui.monospace(fmt(sf));
                        });
                    }
                });

                // 2. Pairwise Part Gap Matrix
                if !rep.part_pair_gaps.is_empty() {
                    ui.add_space(4.0);
                    ui.strong(format!(
                        "Part-to-Part Gap Matrix ({} pair(s))",
                        rep.part_pair_gaps.len()
                    ));
                    egui::Grid::new(("setup_part_gap_matrix", setup_idx))
                        .striped(true)
                        .spacing([8.0, 2.0])
                        .show(ui, |ui| {
                            ui.strong("Pair");
                            ui.strong("XY Gap");
                            ui.strong("3D Gap");
                            ui.end_row();
                            for g in rep.part_pair_gaps.iter().take(12) {
                                ui.monospace(format!("{} <-> {}", g.part_a, g.part_b));
                                ui.monospace(fmt(g.gap_xy_mm));
                                ui.monospace(fmt(g.gap_3d_mm));
                                ui.end_row();
                            }
                        });
                }

                // 3. Workholding Seating & Clearances
                if !rep.vise_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("Vise Jaw Seating");
                    for v in &rep.vise_readouts {
                        let ch_str = v
                            .built_in_parallels_channel_width_mm
                            .map(|w| format!(" | Channel {}", fmt(w)))
                            .unwrap_or_default();
                        ui.monospace(format!(
                            "{}: Grip {} | Base Z Clr {} | Opening {}{}",
                            v.fixture_name,
                            fmt(v.jaw_engagement_height_mm),
                            fmt(v.stock_bottom_to_base_z_mm),
                            fmt(v.jaw_opening_mm),
                            ch_str
                        ));
                    }
                }

                if !rep.parallels_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("Parallels Channel & Elevation");
                    for p in &rep.parallels_readouts {
                        ui.monospace(format!(
                            "{}: Open Channel {} | Thru Clr {} | Stock Bot Z {} | Bed Z {}",
                            p.fixture_name,
                            fmt(p.clear_channel_width_mm),
                            fmt(p.through_cut_clearance_mm),
                            fmt(p.stock_bottom_z_wcs_mm),
                            fmt(p.bed_z_wcs_mm),
                        ));
                    }
                }

                if !rep.vblock_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("V-Block Seating");
                    for vb in &rep.vblock_readouts {
                        let contact = if vb.contacts_v_walls {
                            "Wall Contact OK"
                        } else {
                            "No V-Wall Contact"
                        };
                        ui.monospace(format!(
                            "{}: Vertex Z {} | Top Z {} | Center+ {} | {contact}",
                            vb.fixture_name,
                            fmt(vb.v_vertex_z_wcs_mm),
                            fmt(vb.block_top_z_wcs_mm),
                            fmt(vb.stock_center_above_vertex_mm),
                        ));
                    }
                }

                if !rep.clamp_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("Clamp Spans & Top Z");
                    for cl in &rep.clamp_readouts {
                        ui.monospace(format!(
                            "{}: Span {} | Overhang {} | Top Z {}",
                            cl.fixture_name,
                            fmt(cl.strap_span_mm),
                            fmt(cl.nose_overhang_mm),
                            fmt(cl.top_z_wcs),
                        ));
                    }
                }

                if !rep.block123_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("1-2-3 Setup Blocks");
                    for b in &rep.block123_readouts {
                        let sp = b
                            .pair_spacing_mm
                            .map(|s| format!(" | Pair Spacing {}", fmt(s)))
                            .unwrap_or_default();
                        ui.monospace(format!(
                            "{}: Height {}{}",
                            b.fixture_name,
                            fmt(b.height_mm),
                            sp
                        ));
                    }
                }

                if !rep.flip_jig_dowel_readouts.is_empty() {
                    ui.add_space(4.0);
                    ui.strong("Flip-Jig / Fixture Plate Dowels");
                    for d in &rep.flip_jig_dowel_readouts {
                        let col = if d.symmetry_error_mm <= 0.05 {
                            tok.clean_fg
                        } else {
                            tok.warn_fg
                        };
                        ui.colored_label(
                            col,
                            egui::RichText::new(format!(
                                "{}: {} pin(s) | Symmetry Err {} | Min Dowel-Part Clr {}",
                                d.fixture_name,
                                d.pin_count,
                                fmt(d.symmetry_error_mm),
                                fmt(d.min_dowel_to_part_clearance_mm),
                            ))
                            .monospace(),
                        );
                    }
                }

                // 4. Multi-Body / Instance Poses
                if !rep.instances.is_empty() {
                    ui.add_space(4.0);
                    ui.strong(format!("Instance Poses ({})", rep.instances.len()));
                    for inst in rep.instances.iter().take(12) {
                        let mir = match (inst.mirror_x, inst.mirror_y) {
                            (true, true) => " [Mirror XY]",
                            (true, false) => " [Mirror X]",
                            (false, true) => " [Mirror Y]",
                            (false, false) => "",
                        };
                        ui.monospace(format!(
                            "{}: Ctr ({}, {}, {}) | Size {}x{}x{} | Rot ({:.1},{:.1},{:.1}) deg{mir}",
                            inst.part_key,
                            fmt(inst.center_wcs[0]),
                            fmt(inst.center_wcs[1]),
                            fmt(inst.center_wcs[2]),
                            fmt(inst.size_mm[0]),
                            fmt(inst.size_mm[1]),
                            fmt(inst.size_mm[2]),
                            inst.rotate_deg[0],
                            inst.rotate_deg[1],
                            inst.rotate_deg[2],
                        ));
                    }
                }
            }
        },
    );
}
