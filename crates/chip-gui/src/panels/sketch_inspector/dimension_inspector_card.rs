//! **Sketch Dimension & Topology Inspector** card backed by `ProjectQuery::InspectSketch`
//! (Tool B4 + Part A5).
//!
//! Displays evaluated per-entity dimensions, bolt/linear pattern hole centers, typography mode &
//! cap-height/mirror status, closed regions & preserved inner islands, open chains/healed status,
//! resolved face-anchored 3D WCS plane, and optional inter-entity 2D center/edge distances.

use chip_math::DisplayUnit;
use chip_project::{ProjectQuery, ProjectSession, QueryContext, QueryOutcome};
use chip_sketch::SketchInspectionReport;

use crate::{
    theme::ThemeTokens,
    widgets::{BannerKind, grid_row, inline_banner, inspector_grid, section_card},
};

/// Queries `ProjectQuery::InspectSketch` against `doc_session`.
pub fn query_sketch_inspection(
    doc_session: &ProjectSession,
    sketch_id: &str,
    measure_pair: Option<(usize, usize)>,
    setup_idx: Option<usize>,
    query_ctx: &QueryContext<'_>,
) -> Result<SketchInspectionReport, String> {
    match doc_session.query(
        ProjectQuery::InspectSketch {
            sketch_id: sketch_id.to_string(),
            measure_pair,
            setup_idx,
        },
        query_ctx,
    ) {
        Ok(QueryOutcome::SketchInspection(report)) => Ok(report),
        Ok(_) => Err("unexpected query outcome for InspectSketch".to_string()),
        Err(err) => Err(format!("[{}] {err}", err.error_code())),
    }
}

/// Renders the collapsible **Sketch Dimension & Topology Inspector** card (Tool B4).
pub fn show_sketch_dimension_inspector_card(
    ui: &mut egui::Ui,
    sketch_idx: usize,
    result: Option<&Result<SketchInspectionReport, String>>,
    unit: DisplayUnit,
    default_open: bool,
) {
    let Some(res) = result else {
        return;
    };
    section_card(
        ui,
        ("sketch_dimension_inspector_card", sketch_idx),
        "Sketch Dimension & Topology Inspector",
        default_open,
        |ui| match res {
            Err(err_msg) => {
                inline_banner(ui, BannerKind::Error, err_msg);
            }
            Ok(rep) => {
                let tok = ThemeTokens::from_ui(ui);
                let fmt = |v_mm: f64| unit.format_length(v_mm);

                inspector_grid(ui, ("sketch_dim_inspect_grid", sketch_idx), |ui| {
                    grid_row(ui, "2D Bounds", None, |ui| {
                        if rep.has_geometry {
                            ui.monospace(format!(
                                "{} x {} [({}, {}) .. ({}, {})]",
                                fmt(rep.size_xy[0]),
                                fmt(rep.size_xy[1]),
                                fmt(rep.aabb_min_xy[0]),
                                fmt(rep.aabb_min_xy[1]),
                                fmt(rep.aabb_max_xy[0]),
                                fmt(rep.aabb_max_xy[1]),
                            ));
                        } else {
                            ui.weak("(empty)");
                        }
                    });
                    grid_row(ui, "Regions & Islands", None, |ui| {
                        ui.monospace(format!(
                            "{} closed region(s) | {} inner island(s)",
                            rep.closed_region_count, rep.total_inner_island_count
                        ));
                    });
                    grid_row(ui, "Chains & Healing", None, |ui| {
                        ui.monospace(format!(
                            "{} open chain(s) | {} healed gap(s) | {} circle(s)",
                            rep.open_chain_count, rep.endpoint_healed_count, rep.circle_count
                        ));
                    });
                    if let Some(plane) = &rep.resolved_plane_wcs {
                        grid_row(ui, "3D WCS Plane", None, |ui| {
                            let tag = if plane.is_face_anchored {
                                "Face-Anchored"
                            } else {
                                "Setup XY"
                            };
                            ui.colored_label(
                                tok.info_fg,
                                egui::RichText::new(format!(
                                    "[{tag}] Z={} | Origin ({}, {}, {}) | N({:+.2},{:+.2},{:+.2})",
                                    fmt(plane.z_wcs),
                                    fmt(plane.origin_wcs[0]),
                                    fmt(plane.origin_wcs[1]),
                                    fmt(plane.origin_wcs[2]),
                                    plane.normal_wcs[0],
                                    plane.normal_wcs[1],
                                    plane.normal_wcs[2],
                                ))
                                .monospace(),
                            );
                        });
                    }
                    if let Some(pair) = &rep.pair_distance {
                        grid_row(ui, "Inter-Entity Distance", None, |ui| {
                            ui.monospace(format!(
                                "#{} <-> #{}: Center {} (dX {}, dY {}) | Min Edge {}",
                                pair.entity_a_idx,
                                pair.entity_b_idx,
                                fmt(pair.center_distance_mm),
                                fmt(pair.delta_xy_mm[0]),
                                fmt(pair.delta_xy_mm[1]),
                                fmt(pair.min_edge_distance_mm),
                            ));
                        });
                    }
                });

                if !rep.entities.is_empty() {
                    ui.add_space(4.0);
                    ui.strong(format!("Evaluated Entities ({})", rep.entities.len()));
                    for ent in rep.entities.iter().take(16) {
                        let mut parts = vec![
                            format!("#{} {} ({})", ent.index, ent.name, ent.kind),
                            format!("{}x{}", fmt(ent.size_xy[0]), fmt(ent.size_xy[1])),
                            format!("L {}", fmt(ent.total_length_mm)),
                        ];
                        if let Some(d) = ent.diameter_mm {
                            parts.push(format!("Dia {}", fmt(d)));
                        }
                        if let Some(bcr) = ent.bolt_circle_radius_mm {
                            parts.push(format!("BC R {}", fmt(bcr)));
                        }
                        if !ent.hole_centers_xy.is_empty() {
                            parts.push(format!("{} hole(s)", ent.hole_centers_xy.len()));
                        }
                        if let Some(mode) = &ent.text_mode {
                            let cap = ent
                                .text_cap_height_mm
                                .map(|h| format!(", cap {}", fmt(h)))
                                .unwrap_or_default();
                            let mir = if ent.text_mirror_x == Some(true) {
                                ", mirrorX"
                            } else {
                                ""
                            };
                            parts.push(format!("Text {mode}{cap}{mir}"));
                        }
                        ui.monospace(parts.join(" | "));
                    }
                }
            }
        },
    );
}
