//! Dedicated **Entity & Surface Topology Inspector** extracted out of `app/pane_behavior.rs`
//! (Tool B6).
//!
//! Queries `ProjectQuery::InspectCadModel { include_topology: true, .. }` and
//! `ProjectQuery::MeasureCad` via `ProjectSession::query` to surface per-face surface kind,
//! area, outward normal check, inner hole loops, periodic surface seam closure, topology
//! expansion previews, mesh watertight/manifold/signed-volume diagnostics, and single-entity WCS
//! dimensions alongside the Parametric Expression Scratchpad.

use chip_cad::{
    CadMeasureTargetSpec, CadMeasurementReport, CadModelInspectionReport, PickFilter, PickTarget,
};
use chip_math::{DisplayUnit, EvalContext};
use chip_project::{ProjectQuery, ProjectSession, QueryContext, QueryOutcome};

use crate::{
    app::WorkbenchEvalInputs,
    theme::ThemeTokens,
    widgets::{
        BadgeTone, BannerKind, badge_pill, grid_row, inline_banner, inspector_grid, section_card,
    },
};

/// Borrowed context passed to [`show_entity_inspector`].
pub(crate) struct EntityInspectorCtx<'a> {
    pub doc_session: &'a ProjectSession,
    pub query_ctx: &'a QueryContext<'a>,
    pub active_setup_idx: usize,
    pub selected: Option<&'a PickTarget>,
    pub pick_filter: &'a mut PickFilter,
    pub workbench: &'a mut WorkbenchEvalInputs,
    pub eval_ctx: EvalContext,
}

/// Output emitted by [`show_entity_inspector`] when the scratchpad `tool_d` expression changed.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EntityInspectorResult {
    pub refresh_dependent_expressions: bool,
}

/// Queries `ProjectQuery::InspectCadModel` with topology enabled and optional expansion seed face.
pub fn query_cad_model_topology(
    doc_session: &ProjectSession,
    query_ctx: &QueryContext<'_>,
    model_key: Option<String>,
    expansion_seed_face: Option<u32>,
) -> Result<CadModelInspectionReport, String> {
    match doc_session.query(
        ProjectQuery::InspectCadModel {
            model_key,
            include_topology: true,
            expansion_seed_face,
        },
        query_ctx,
    ) {
        Ok(QueryOutcome::CadModelInspection(report)) => Ok(report),
        Ok(_) => Err("unexpected query outcome for InspectCadModel".to_string()),
        Err(err) => Err(format!("[{}] {err}", err.error_code())),
    }
}

/// Queries `ProjectQuery::MeasureCad` for a single selected [`PickTarget`] in Setup WCS.
pub fn query_selected_cad_entity_measure(
    doc_session: &ProjectSession,
    query_ctx: &QueryContext<'_>,
    setup_idx: Option<usize>,
    selected: &PickTarget,
) -> Option<Result<CadMeasurementReport, String>> {
    let target_a = match selected {
        PickTarget::Face(fid) => CadMeasureTargetSpec::Face { face_id: fid.0 },
        PickTarget::Edge(eid) => CadMeasureTargetSpec::Edge { edge_id: eid.0 },
        PickTarget::Loop { edges, .. } => {
            let first = *edges.first()?;
            CadMeasureTargetSpec::Edge { edge_id: first.0 }
        }
    };
    Some(
        match doc_session.query(
            ProjectQuery::MeasureCad {
                setup_idx,
                target_a,
                target_b: None,
            },
            query_ctx,
        ) {
            Ok(QueryOutcome::CadMeasurement(report)) => Ok(report),
            Ok(_) => Err("unexpected query outcome for MeasureCad".to_string()),
            Err(err) => Err(format!("[{}] {err}", err.error_code())),
        },
    )
}

/// Renders the right-hand **B-Rep / Mesh Entity & Surface Topology Inspector** pane (Tool B6).
pub(crate) fn show_entity_inspector(
    ui: &mut egui::Ui,
    ctx: EntityInspectorCtx<'_>,
) -> EntityInspectorResult {
    let EntityInspectorCtx {
        doc_session,
        query_ctx,
        active_setup_idx,
        selected,
        pick_filter,
        workbench,
        mut eval_ctx,
    } = ctx;

    let mut out = EntityInspectorResult::default();
    let unit = doc_session.doc().display_units;
    let seed_face_id = match selected {
        Some(PickTarget::Face(fid)) => Some(fid.0),
        _ => None,
    };

    type CachedEntityTopo = (
        u64,
        Result<CadModelInspectionReport, String>,
        Option<Result<CadMeasurementReport, String>>,
    );
    let (model_report, entity_measure) = {
        use std::hash::{Hash as _, Hasher as _};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        query_ctx.primary_cad.map(std::ptr::from_ref).hash(&mut h);
        query_ctx.cad_revision.hash(&mut h);
        active_setup_idx.hash(&mut h);
        seed_face_id.hash(&mut h);
        format!("{selected:?}").hash(&mut h);
        let sig = h.finish();
        let cache_id = ui.make_persistent_id("entity_p54_topo_cache");
        let cached: Option<CachedEntityTopo> = ui.ctx().data_mut(|d| d.get_temp(cache_id));
        if let Some((csig, rep, meas)) = cached
            && csig == sig
        {
            (rep, meas)
        } else {
            let rep = query_cad_model_topology(doc_session, query_ctx, None, seed_face_id);
            let setup_opt =
                (active_setup_idx < doc_session.doc().setups.len()).then_some(active_setup_idx);
            let meas = selected.and_then(|sel| {
                query_selected_cad_entity_measure(doc_session, query_ctx, setup_opt, sel)
            });
            ui.ctx()
                .data_mut(|d| d.insert_temp(cache_id, (sig, rep.clone(), meas.clone())));
            (rep, meas)
        }
    };

    egui::ScrollArea::vertical()
        .id_salt("entity_inspector_scroll")
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Entity & Surface Topology Inspector");
                egui::ComboBox::from_id_salt("cad_pick_filter")
                    .selected_text(pick_filter.label())
                    .show_ui(ui, |ui| {
                        for f in PickFilter::ALL {
                            ui.selectable_value(pick_filter, f, f.label())
                                .on_hover_text(format!(
                                    "Restrict 3D inspection picking to {}",
                                    f.label()
                                ));
                        }
                    })
                    .response
                    .on_hover_text(
                        "Filter which B-Rep entity types are highlighted and picked in inspection mode",
                    );
            });
            ui.separator();

            show_cad_topology_report_sections(
                ui,
                &model_report,
                selected,
                entity_measure.as_ref(),
                unit,
            );

            ui.add_space(12.0);
            ui.heading("Parametric Expression Scratchpad");
            ui.separator();

            ui.label("Tool Diameter (`tool_d`):");
            if workbench.wb_tool_dia.show(ui, "wb_tool_dia", &eval_ctx) {
                out.refresh_dependent_expressions = true;
                let td = workbench.wb_tool_dia.value_mm();
                eval_ctx.set_var("tool_d", td);
                eval_ctx.set_var("tool_r", 0.5 * td);
            }
            ui.add_space(4.0);
            ui.label("Stepover (`ae`):");
            let _ = workbench.wb_stepover.show(ui, "wb_stepover", &eval_ctx);
            ui.add_space(4.0);
            ui.label("Clearance Height (`Z`):");
            let _ = workbench
                .wb_clearance_z
                .show(ui, "wb_clearance_z", &eval_ctx);
        });

    out
}

/// Renders the read-only CAD model summary, selected face/edge surface topology & measurement
/// readouts, and topology expansion preview (Tool B6).
pub fn show_cad_topology_report_sections(
    ui: &mut egui::Ui,
    model_report: &Result<CadModelInspectionReport, String>,
    selected: Option<&PickTarget>,
    entity_measure: Option<&Result<CadMeasurementReport, String>>,
    unit: DisplayUnit,
) {
    let tok = ThemeTokens::from_ui(ui);
    let fmt = |v_mm: f64| unit.format_length(v_mm);

    match model_report {
        Err(err_msg) => {
            inline_banner(ui, BannerKind::Error, err_msg);
        }
        Ok(rep) => {
            // 1. Model & Mesh Summary Card
            section_card(
                ui,
                "entity_model_summary_card",
                "CAD Model & Surface Summary",
                true,
                |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(&rep.source_name);
                        badge_pill(
                            ui,
                            if rep.all_face_normals_outward {
                                "Normals Outward OK"
                            } else {
                                "Normal Inversion Detected"
                            },
                            if rep.all_face_normals_outward {
                                BadgeTone::Clean
                            } else {
                                BadgeTone::Warn
                            },
                        );
                    });
                    inspector_grid(ui, "entity_model_summary_grid", |ui| {
                        grid_row(ui, "Units", None, |ui| {
                            ui.monospace(format!(
                                "Detected: {} | Applied: {}",
                                rep.detected_unit_label, rep.applied_unit_label
                            ));
                        });
                        grid_row(ui, "Dimensions", None, |ui| {
                            ui.monospace(format!(
                                "{} x {} x {} (Z {} .. {})",
                                fmt(rep.size_mm[0]),
                                fmt(rep.size_mm[1]),
                                fmt(rep.size_mm[2]),
                                fmt(rep.z_range_mm[0]),
                                fmt(rep.z_range_mm[1]),
                            ));
                        });
                        grid_row(ui, "Bodies / Faces", None, |ui| {
                            ui.monospace(format!(
                                "{} body(s) | {} face(s) ({} plane, {} cyl, {} cone, {} torus, {} nurbs)",
                                rep.body_count,
                                rep.face_count,
                                rep.planar_face_count,
                                rep.cylindrical_face_count,
                                rep.conical_face_count,
                                rep.toroidal_face_count,
                                rep.freeform_face_count,
                            ));
                        });
                        grid_row(ui, "Edges / Vertices", None, |ui| {
                            ui.monospace(format!(
                                "{} edge(s) ({} line, {} arc, {} ellipse, {} nurbs) | {} vtx",
                                rep.edge_count,
                                rep.line_edge_count,
                                rep.circle_arc_edge_count,
                                rep.ellipse_arc_edge_count,
                                rep.freeform_edge_count,
                                rep.welded_vertex_count,
                            ));
                        });
                        grid_row(ui, "Coaxial Holes", None, |ui| {
                            ui.monospace(format!(
                                "{} logical hole(s) ({} internal / {} external cyl)",
                                rep.logical_coaxial_holes.len(),
                                rep.internal_cylindrical_face_count,
                                rep.external_cylindrical_face_count,
                            ));
                        });
                        if let Some(ms) = &rep.mesh_summary {
                            grid_row(ui, "Mesh Manifold", None, |ui| {
                                let status = if ms.is_watertight && ms.is_manifold {
                                    "Watertight & Manifold".to_string()
                                } else {
                                    format!(
                                        "{} open, {} non-manifold",
                                        ms.open_boundary_edge_count, ms.non_manifold_edge_count
                                    )
                                };
                                ui.monospace(format!(
                                    "{} tri / {} vtx | {status} | Vol {:.2} cm^3",
                                    ms.triangle_count,
                                    ms.vertex_count,
                                    ms.signed_volume_mm3 / 1000.0
                                ));
                            });
                        }
                    });
                    if rep.mesh_summary.is_some() {
                        let (horiz_planar, vert_planar) =
                            rep.faces_topology
                                .as_ref()
                                .map_or((0usize, 0usize), |list| {
                                    let mut h = 0usize;
                                    let mut v = 0usize;
                                    for f in list {
                                        if f.surface_kind == "plane" {
                                            if f.normal_or_axis[2].abs() >= 0.99 {
                                                h += 1;
                                            } else if f.normal_or_axis[2].abs() <= 0.01 {
                                                v += 1;
                                            }
                                        }
                                    }
                                    (h, v)
                                });
                        let hole_dias: Vec<f64> = rep
                            .logical_coaxial_holes
                            .iter()
                            .map(|h| h.diameter_mm)
                            .collect();
                        ui.add_space(6.0);
                        ui.strong("Extracted 2.5D Features");
                        ui.add_space(2.0);
                        egui::Grid::new("mesh_extracted_features_grid")
                            .num_columns(2)
                            .spacing([12.0, 4.0])
                            .show(ui, |ui| {
                                ui.label("Planar Faces:");
                                ui.monospace(format!(
                                    "{} ({horiz_planar} horiz, {vert_planar} vert)",
                                    rep.planar_face_count
                                ));
                                ui.end_row();

                                ui.label("Internal Holes:");
                                let hole_text = if hole_dias.is_empty() {
                                    format!("{}", rep.internal_cylindrical_face_count)
                                } else {
                                    let list = hole_dias
                                        .iter()
                                        .take(4)
                                        .map(|d| fmt(*d))
                                        .collect::<Vec<_>>()
                                        .join(", ");
                                    let suffix = if hole_dias.len() > 4 { ", ..." } else { "" };
                                    format!("{} (D: {list}{suffix})", hole_dias.len())
                                };
                                ui.monospace(hole_text);
                                ui.end_row();

                                ui.label("External Bosses:");
                                ui.monospace(format!("{}", rep.external_cylindrical_face_count));
                                ui.end_row();

                                ui.label("Selectable Edges:");
                                ui.monospace(format!(
                                    "{} ({} lines, {} arcs)",
                                    rep.edge_count, rep.line_edge_count, rep.circle_arc_edge_count
                                ));
                                ui.end_row();
                            });
                    }
                },
            );

            // 2. Selected Face / Edge Surface Topology & Measurement
            section_card(
                ui,
                "entity_selected_topology_card",
                "Selected Entity & Surface Topology",
                true,
                |ui| {
                    match selected {
                        Some(PickTarget::Face(fid)) => {
                            let detail = rep
                                .faces_topology
                                .as_ref()
                                .and_then(|list| list.iter().find(|f| f.face_id == fid.0));
                            if let Some(ft) = detail {
                                ui.horizontal_wrapped(|ui| {
                                    ui.strong(format!(
                                        "Face #{} - {} (Body #{})",
                                        ft.face_id, ft.surface_kind, ft.body_id
                                    ));
                                    badge_pill(
                                        ui,
                                        if ft.outward_normal_ok {
                                            "Outward OK"
                                        } else {
                                            "Inverted Normal"
                                        },
                                        if ft.outward_normal_ok {
                                            BadgeTone::Clean
                                        } else {
                                            BadgeTone::Warn
                                        },
                                    );
                                });
                                inspector_grid(ui, "selected_face_topo_grid", |ui| {
                                    grid_row(ui, "Surface Area", None, |ui| {
                                        ui.monospace(format!(
                                            "{:.2} {}^2",
                                            unit.area_from_mm2(ft.area_mm2),
                                            unit.suffix()
                                        ));
                                    });
                                    grid_row(ui, "Normal / Axis", None, |ui| {
                                        ui.monospace(format!(
                                            "({:+.4}, {:+.4}, {:+.4})",
                                            ft.normal_or_axis[0],
                                            ft.normal_or_axis[1],
                                            ft.normal_or_axis[2],
                                        ));
                                    });
                                    grid_row(ui, "Inner Hole Loops", None, |ui| {
                                        ui.monospace(format!("{}", ft.inner_loop_count));
                                    });
                                    grid_row(ui, "Periodic Surface", None, |ui| {
                                        let seam = if !ft.is_periodic_surface {
                                            "No (non-periodic)"
                                        } else if ft.periodic_seam_closed {
                                            "Yes - Seam Closed"
                                        } else {
                                            "Yes - Seam Open"
                                        };
                                        ui.monospace(seam);
                                    });
                                });
                            } else {
                                ui.weak(format!("Face #{} topology details unavailable.", fid.0));
                            }
                        }
                        Some(PickTarget::Edge(eid)) => {
                            ui.strong(format!("Edge #{}", eid.0));
                        }
                        Some(PickTarget::Loop { loop_id, edges, .. }) => {
                            ui.strong(format!(
                                "Edge Loop #{} ({} chained edges)",
                                loop_id.0,
                                edges.len()
                            ));
                        }
                        None => {
                            ui.weak(
                                "Click any B-Rep face, edge, loop, or cylindrical bore in the 3D viewport.",
                            );
                        }
                    }

                    if let Some(meas) = entity_measure {
                        ui.add_space(4.0);
                        match meas {
                            Ok(m) => {
                                ui.colored_label(
                                    tok.info_fg,
                                    egui::RichText::new(format!("WCS Measure: {}", m.summary_mm))
                                        .monospace(),
                                );
                            }
                            Err(e) => {
                                inline_banner(ui, BannerKind::Error, e);
                            }
                        }
                    }
                },
            );

            // 3. Topology Expansion Preview (when a face is selected)
            if let Some(exp) = &rep.topology_expansion {
                section_card(
                    ui,
                    "entity_topology_expansion_card",
                    "Topology Expansion Preview",
                    true,
                    |ui| {
                        inspector_grid(ui, "entity_topo_exp_grid", |ui| {
                            grid_row(ui, "Seed Face", None, |ui| {
                                ui.monospace(format!("#{}", exp.seed_face_id));
                            });
                            grid_row(ui, "Coplanar Faces", None, |ui| {
                                ui.monospace(format!(
                                    "{} face(s): {:?}",
                                    exp.coplanar_faces.len(),
                                    &exp.coplanar_faces[..exp.coplanar_faces.len().min(8)]
                                ));
                            });
                            grid_row(ui, "Coaxial Hole Faces", None, |ui| {
                                ui.monospace(format!(
                                    "{} face(s): {:?}",
                                    exp.coaxial_hole_faces.len(),
                                    &exp.coaxial_hole_faces[..exp.coaxial_hole_faces.len().min(8)]
                                ));
                            });
                            grid_row(ui, "Tangent Chain Edges", None, |ui| {
                                ui.monospace(format!("{} edge(s)", exp.tangent_chain_edges.len()));
                            });
                            grid_row(ui, "Pocket Wall Faces", None, |ui| {
                                ui.monospace(format!("{} face(s)", exp.pocket_wall_faces.len()));
                            });
                        });
                    },
                );
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use chip_cad::{CadKernel, FaceId, MonstertruckKernel, PickFilter, PickTarget};
    use chip_fixtures::sample_multi_feature_bracket_step;
    use chip_math::{DEFAULT_TESS_CHORD_TOL_MM, DisplayUnit, EvalContext};
    use chip_project::{ProjectDocument, ProjectSession, QueryContext};

    use super::*;
    use crate::app::WorkbenchEvalInputs;

    fn collect_texts(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn visit(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => {
                    for s in v {
                        visit(s, out);
                    }
                }
                _ => {}
            }
        }
        for cs in shapes {
            visit(&cs.shape, out);
        }
    }

    #[test]
    fn entity_inspector_renders_topology_expansion_and_is_layout_stable() {
        let step = sample_multi_feature_bracket_step(false).unwrap();
        let cad = MonstertruckKernel
            .load_step_bytes("bracket.step", step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
            .unwrap();
        let first_face = cad.faces.first().unwrap().id;
        let session = ProjectSession::new(ProjectDocument::new("Entity Topo Test"));
        let qctx = QueryContext::empty().with_primary_cad(&cad);

        let ctx = egui::Context::default();
        let mut pick_filter = PickFilter::Any;
        let mut workbench = WorkbenchEvalInputs::default();
        let mut panel_heights = Vec::new();
        let mut last_texts = Vec::new();

        for _ in 0..9 {
            let mut inner_h = 0.0_f32;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(420.0, 900.0),
                    )),
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        let resp = ui.vertical(|ui| {
                            let _ = show_entity_inspector(
                                ui,
                                EntityInspectorCtx {
                                    doc_session: &session,
                                    query_ctx: &qctx,
                                    active_setup_idx: 0,
                                    selected: Some(&PickTarget::Face(first_face)),
                                    pick_filter: &mut pick_filter,
                                    workbench: &mut workbench,
                                    eval_ctx: EvalContext::new(DisplayUnit::Millimeter),
                                },
                            );
                        });
                        inner_h = resp.response.rect.height();
                    });
                },
            );
            out.textures_delta.clear();
            panel_heights.push(inner_h);
            last_texts.clear();
            collect_texts(&out.shapes, &mut last_texts);
        }

        // Layout stability over frames 3..9 (<= 1.0 px drift)
        let settled = panel_heights[2];
        for &h in &panel_heights[3..] {
            assert!(
                (h - settled).abs() <= 1.0,
                "entity inspector height crept: {panel_heights:?}"
            );
        }

        assert!(
            last_texts
                .iter()
                .any(|t| t.contains("Entity & Surface Topology Inspector")),
            "expected Entity & Surface Topology Inspector heading, got: {last_texts:?}"
        );
        assert!(
            last_texts.iter().any(|t| t.contains("Normals Outward OK")),
            "expected outward normal status badge"
        );
        assert!(
            last_texts
                .iter()
                .any(|t| t.contains("Topology Expansion Preview")),
            "expected Topology Expansion Preview section"
        );
        assert!(
            last_texts.iter().any(|t| t.contains("WCS Measure:")),
            "expected single-entity MeasureCad readout"
        );
    }

    #[test]
    fn entity_inspector_renders_error_banner_on_negative_query_error() {
        let session = ProjectSession::new(ProjectDocument::new("Empty Project"));
        let qctx = QueryContext::empty();
        let err = query_cad_model_topology(&session, &qctx, Some("missing.step".to_string()), None);
        assert!(err.is_err());

        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 500.0),
                )),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    show_cad_topology_report_sections(
                        ui,
                        &err,
                        Some(&PickTarget::Face(FaceId(999))),
                        None,
                        DisplayUnit::Millimeter,
                    );
                });
            },
        );
        out.textures_delta.clear();
        let mut texts = Vec::new();
        collect_texts(&out.shapes, &mut texts);
        assert!(
            texts.iter().any(|t| t.contains("model-not-found")),
            "expected model-not-found error banner, got: {texts:?}"
        );
    }
}
