//! Sketch listing, `ProjectQuery::InspectSketch` inspection, and 2.5D feature extraction.

use chip_cam::{
    CamError, ExtractedFeature25D, GeometrySelectionItem, extract_selection_features_with_sketches,
};
use chip_project::{
    ProjectCommand, ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome,
};
use chip_sketch::{SketchAnchor, SketchInspectionReport, SketchLayer};
use serde::Serialize;

use super::{
    CliSketchContext,
    args::{SketchExtractFeaturesArgs, SketchInspectArgs, SketchListArgs},
    find_entity_index,
};
use crate::{
    commands::{
        author_util::{find_setup_index, find_sketch_index, print_json},
        load_project_or_chipz, load_project_part_cads, load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[derive(Debug, Serialize)]
struct HoleCenterJson {
    entity_id: String,
    center_xy: [f64; 2],
    diameter_mm: f64,
}

#[derive(Debug, Serialize)]
struct RegionInspectJson {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_layer: Option<String>,
    outer_segment_count: usize,
    island_count: usize,
    area_mm2: f64,
    aabb_min: [f64; 2],
    aabb_max: [f64; 2],
}

#[derive(Debug, Serialize)]
struct EntityInspectJson {
    index: usize,
    id: String,
    name: String,
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_layer: Option<String>,
    is_construction: bool,
    polyline_count: usize,
    aabb_min_xy: [f64; 2],
    aabb_max_xy: [f64; 2],
    size_xy: [f64; 2],
    closed: bool,
    segment_count: usize,
    total_length_mm: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    diameter_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text_mode: Option<String>,
}

#[derive(Debug, Serialize)]
struct SketchInspectJson {
    id: String,
    name: String,
    setup_id: String,
    visible: bool,
    anchor_kind: String,
    entity_count: usize,
    region_count: usize,
    total_island_count: usize,
    open_chain_count: usize,
    hole_count: usize,
    sub_layers: Vec<String>,
    aabb_min: Option<[f64; 2]>,
    aabb_max: Option<[f64; 2]>,
    entities: Vec<EntityInspectJson>,
    regions: Vec<RegionInspectJson>,
    holes: Vec<HoleCenterJson>,
    inspection: SketchInspectionReport,
}

fn emit_query_error(
    err: &QueryError,
    json: bool,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    if json {
        #[derive(Serialize)]
        struct ErrJson<'a> {
            error_code: &'a str,
            error: String,
        }
        print_json(&ErrJson {
            error_code: err.error_code(),
            error: err.to_string(),
        })?;
    }
    crate::cli_eprintln!("error [{}]: {err}", err.error_code());
    Ok(CliExitCode::FAILURE)
}

fn parse_measure_pair_arg(sk: &SketchLayer, raw: &str) -> Result<(usize, usize), String> {
    let parts: Vec<&str> = raw.split(',').map(str::trim).collect();
    if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
        return Err(format!(
            "invalid --measure-pair '{raw}': expected two comma-separated entity IDs or 0-based indices (`a,b`)"
        ));
    }
    let resolve_one = |tok: &str| -> Result<usize, String> {
        if let Ok(idx) = find_entity_index(sk, tok) {
            return Ok(idx);
        }
        // Pass out-of-range numeric indices through so `ProjectQuery::InspectSketch` emits canonical `EntityNotFound`
        if let Ok(raw_idx) = tok.parse::<usize>() {
            return Ok(raw_idx);
        }
        Err(format!("entity '{tok}' not found in sketch '{}'", sk.id))
    };
    Ok((resolve_one(parts[0])?, resolve_one(parts[1])?))
}

#[inline(never)]
pub fn run_sketch_list(args: SketchListArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let proj = loaded.proj;
    let custom_fonts = proj.load_custom_fonts(loaded.dir.as_deref());
    let part_cads = load_project_part_cads(&proj, loaded.dir.as_deref()).unwrap_or_default();
    let project_name = proj.project_name.clone();
    let session = ProjectSession::new(proj);
    let mut ctx = QueryContext::empty().with_custom_fonts(&custom_fonts);
    if !part_cads.is_empty() {
        ctx = ctx.with_cad_docs(&part_cads);
    }

    #[derive(Serialize)]
    struct Row {
        index: usize,
        id: String,
        name: String,
        setup_id: String,
        anchor_kind: String,
        visible: bool,
        entity_count: usize,
        region_count: usize,
        open_chain_count: usize,
        circle_count: usize,
    }

    let mut rows = Vec::with_capacity(session.doc().sketches.len());
    for (i, s) in session.doc().sketches.iter().enumerate() {
        let inspected = session
            .query(
                ProjectQuery::InspectSketch {
                    sketch_id: s.id.clone(),
                    measure_pair: None,
                    setup_idx: None,
                },
                &ctx,
            )
            .ok()
            .and_then(|o| match o {
                QueryOutcome::SketchInspection(rep) => Some(rep),
                _ => None,
            });
        rows.push(Row {
            index: i,
            id: s.id.clone(),
            name: s.name.clone(),
            setup_id: s.anchor.setup_id().to_string(),
            anchor_kind: match s.anchor {
                SketchAnchor::SetupXy { .. } => "setup_xy".to_string(),
                SketchAnchor::PlanarFace { .. } => "planar_face".to_string(),
            },
            visible: s.visible,
            entity_count: inspected
                .as_ref()
                .map_or(s.entities.len(), |r| r.entity_count),
            region_count: inspected
                .as_ref()
                .map_or(s.regions.len(), |r| r.closed_region_count),
            open_chain_count: inspected
                .as_ref()
                .map_or_else(|| s.open_chain_count(), |r| r.open_chain_count),
            circle_count: inspected
                .as_ref()
                .map_or_else(|| s.circle_count(), |r| r.circle_count),
        });
    }

    if args.json {
        print_json(&rows)?;
    } else {
        crate::cli_println!("=== Sketches in '{}' ({}) ===", project_name, rows.len());
        for r in &rows {
            crate::cli_println!(
                "  #{}: [{}] {} | setup={} ({}) | {} entity(ies), {} region(s), {} open chain(s), {} circle/hole(s)",
                r.index,
                r.id,
                r.name,
                r.setup_id,
                r.anchor_kind,
                r.entity_count,
                r.region_count,
                r.open_chain_count,
                r.circle_count
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_inspect(
    args: SketchInspectArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let sctx = CliSketchContext::load(&loaded.proj, loaded.dir.as_deref());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(loaded.proj);

    let (sk_id, sk_idx_opt) = match find_sketch_index(session.doc(), &args.sketch) {
        Ok(idx) => {
            session.execute_with_context(
                ProjectCommand::RebuildSketches {
                    sketch_idx: Some(idx),
                    undo_label: None,
                },
                &qctx,
            )?;
            (session.doc().sketches[idx].id.clone(), Some(idx))
        }
        Err(_) => (args.sketch.clone(), None),
    };

    let setup_idx = match args.setup.as_deref() {
        Some(sf) => match find_setup_index(session.doc(), Some(sf)) {
            Ok(i) => Some(i),
            Err(_) => {
                if let Ok(raw_idx) = sf.trim().parse::<usize>() {
                    Some(raw_idx)
                } else {
                    return Err(format!("No Setup matched filter '{sf}'").into());
                }
            }
        },
        None => None,
    };

    let measure_pair = match (&args.measure_pair, sk_idx_opt) {
        (Some(raw), Some(idx)) => Some(parse_measure_pair_arg(&session.doc().sketches[idx], raw)?),
        (Some(_), None) => None,
        (None, _) => None,
    };

    let inspection = match session.query(
        ProjectQuery::InspectSketch {
            sketch_id: sk_id,
            measure_pair,
            setup_idx,
        },
        &qctx,
    ) {
        Ok(QueryOutcome::SketchInspection(rep)) => rep,
        Ok(_) => return Err("unexpected query outcome for InspectSketch".into()),
        Err(err) => return emit_query_error(&err, args.json),
    };

    let sk = &session.doc().sketches[sk_idx_opt.unwrap_or(0)];
    let mut holes = Vec::new();
    let mut entities = Vec::with_capacity(inspection.entities.len());
    for (ent_rep, ent_entry) in inspection.entities.iter().zip(sk.entities.iter()) {
        let polys = ent_entry.entity.to_arc_polylines(Some(&sctx.custom_fonts));
        entities.push(EntityInspectJson {
            index: ent_rep.index,
            id: ent_rep.id.clone(),
            name: ent_rep.name.clone(),
            kind: ent_rep.kind.clone(),
            sub_layer: ent_rep.sub_layer.clone(),
            is_construction: ent_rep.is_construction,
            polyline_count: polys.len(),
            aabb_min_xy: ent_rep.aabb_min_xy,
            aabb_max_xy: ent_rep.aabb_max_xy,
            size_xy: ent_rep.size_xy,
            closed: ent_rep.closed,
            segment_count: ent_rep.segment_count,
            total_length_mm: ent_rep.total_length_mm,
            diameter_mm: ent_rep.diameter_mm,
            text_mode: ent_rep.text_mode.clone(),
        });
        if !ent_rep.is_construction {
            for (&c, &d) in ent_rep
                .hole_centers_xy
                .iter()
                .zip(ent_rep.hole_diameters_mm.iter())
            {
                holes.push(HoleCenterJson {
                    entity_id: ent_rep.id.clone(),
                    center_xy: c,
                    diameter_mm: d,
                });
            }
        }
    }

    let regions: Vec<RegionInspectJson> = inspection
        .regions
        .iter()
        .zip(sk.regions.iter())
        .map(|(r_rep, r_raw)| RegionInspectJson {
            id: r_rep.id.clone(),
            sub_layer: r_rep.sub_layer.clone(),
            outer_segment_count: r_raw.outer_ccw.segments.len(),
            island_count: r_rep.island_count,
            area_mm2: r_rep.area_mm2,
            aabb_min: r_rep.aabb_min_xy,
            aabb_max: r_rep.aabb_max_xy,
        })
        .collect();

    let (aabb_min, aabb_max) = if inspection.has_geometry {
        (Some(inspection.aabb_min_xy), Some(inspection.aabb_max_xy))
    } else {
        (None, None)
    };

    let report = SketchInspectJson {
        id: inspection.sketch_id.clone(),
        name: inspection.sketch_name.clone(),
        setup_id: sk.anchor.setup_id().to_string(),
        visible: inspection.visible,
        anchor_kind: match sk.anchor {
            SketchAnchor::SetupXy { .. } => "setup_xy".to_string(),
            SketchAnchor::PlanarFace { .. } => "planar_face".to_string(),
        },
        entity_count: inspection.entity_count,
        region_count: inspection.closed_region_count,
        total_island_count: inspection.total_inner_island_count,
        open_chain_count: inspection.open_chain_count,
        hole_count: holes.len(),
        sub_layers: inspection.sub_layers.clone(),
        aabb_min,
        aabb_max,
        entities,
        regions,
        holes,
        inspection,
    };

    if args.json {
        print_json(&report)?;
    } else {
        crate::cli_println!(
            "=== Sketch '{}' ({}) | setup={} ({}) ===",
            report.id,
            report.name,
            report.setup_id,
            report.anchor_kind
        );
        crate::cli_println!(
            "Entities: {} | Regions: {} (islands: {}) | Open chains: {} | Holes: {} | Healed endpoints: {}",
            report.entity_count,
            report.region_count,
            report.total_island_count,
            report.open_chain_count,
            report.hole_count,
            report.inspection.endpoint_healed_count
        );
        if let Some(plane) = &report.inspection.resolved_plane_wcs {
            crate::cli_println!(
                "Plane WCS: Z={:.3} mm | Origin=({:.3}, {:.3}, {:.3}) | Normal=({:.3}, {:.3}, {:.3}) | face_anchored={}",
                plane.z_wcs,
                plane.origin_wcs[0],
                plane.origin_wcs[1],
                plane.origin_wcs[2],
                plane.normal_wcs[0],
                plane.normal_wcs[1],
                plane.normal_wcs[2],
                plane.is_face_anchored
            );
        }
        if let Some(pair) = &report.inspection.pair_distance {
            crate::cli_println!(
                "Pair [{} <-> {}]: center_dist={:.4} mm | dX={:+.4} mm | dY={:+.4} mm | min_edge_dist={:.4} mm",
                pair.entity_a_id,
                pair.entity_b_id,
                pair.center_distance_mm,
                pair.delta_xy_mm[0],
                pair.delta_xy_mm[1],
                pair.min_edge_distance_mm
            );
        }
        for r in &report.regions {
            crate::cli_println!(
                "  Region [{}]: area={:.2} mm^2, {} segs, {} island(s)",
                r.id,
                r.area_mm2,
                r.outer_segment_count,
                r.island_count
            );
        }
        for h in &report.holes {
            crate::cli_println!(
                "  Hole ({}): ({:.3}, {:.3}) Ø{:.3} mm",
                h.entity_id,
                h.center_xy[0],
                h.center_xy[1],
                h.diameter_mm
            );
        }
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_extract_features(
    args: SketchExtractFeaturesArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let sctx = CliSketchContext::load(&loaded.proj, loaded.dir.as_deref());
    let mut session = ProjectSession::new(loaded.proj);
    let sk_idx = find_sketch_index(session.doc(), &args.sketch)?;
    let setup_filter = args
        .setup
        .as_deref()
        .or_else(|| Some(session.doc().sketches[sk_idx].anchor.setup_id()));
    let setup_idx = find_setup_index(session.doc(), setup_filter)?;
    let cad_doc = load_setup_cad_doc(session.doc(), setup_idx, loaded.dir.as_deref())?;
    let qctx = sctx.as_query_context().with_primary_cad(&cad_doc);
    session.execute_with_context(
        ProjectCommand::RebuildSketches {
            sketch_idx: None,
            undo_label: None,
        },
        &qctx,
    )?;

    let doc = session.doc();
    let resolved =
        doc.setups[setup_idx].resolve_with_sketches(&cad_doc, &doc.sketches, doc.display_units)?;
    let sk_id = doc.sketches[sk_idx].id.clone();
    let setup_id = doc.setups[setup_idx].id.clone();

    let sel = [GeometrySelectionItem::SketchLayerAll {
        sketch_id: sk_id.clone(),
        sub_layer: args.sub_layer.clone(),
        reverse: false,
        side_flip: false,
    }];

    match extract_selection_features_with_sketches(&cad_doc, &doc.sketches, &resolved, &sel) {
        Ok(summary) => {
            #[derive(Serialize)]
            struct ExtractedFeatureJson {
                kind: String,
                #[serde(skip_serializing_if = "Option::is_none")]
                area_mm2: Option<f64>,
                #[serde(skip_serializing_if = "Option::is_none")]
                island_count: Option<usize>,
                #[serde(skip_serializing_if = "Option::is_none")]
                segment_count: Option<usize>,
                #[serde(skip_serializing_if = "Option::is_none")]
                closed: Option<bool>,
                #[serde(skip_serializing_if = "Option::is_none")]
                center_wcs: Option<[f64; 2]>,
                #[serde(skip_serializing_if = "Option::is_none")]
                diameter_mm: Option<f64>,
            }
            #[derive(Serialize)]
            struct ExtractOkJson {
                aligned: bool,
                sketch_id: String,
                setup_id: String,
                inferred_top_z_wcs: f64,
                inferred_bottom_z_wcs: f64,
                feature_count: usize,
                features: Vec<ExtractedFeatureJson>,
            }

            let features: Vec<ExtractedFeatureJson> = summary
                .features
                .iter()
                .map(|f| match f {
                    ExtractedFeature25D::PlanarFace {
                        outer_boundary_wcs,
                        inner_islands_wcs,
                        area_mm2,
                        ..
                    } => ExtractedFeatureJson {
                        kind: "planar_region".to_string(),
                        area_mm2: Some(*area_mm2),
                        island_count: Some(inner_islands_wcs.len()),
                        segment_count: Some(outer_boundary_wcs.segments.len()),
                        closed: Some(outer_boundary_wcs.closed),
                        center_wcs: None,
                        diameter_mm: None,
                    },
                    ExtractedFeature25D::Contour { polyline_wcs, .. } => ExtractedFeatureJson {
                        kind: "contour".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: Some(polyline_wcs.segments.len()),
                        closed: Some(polyline_wcs.closed),
                        center_wcs: None,
                        diameter_mm: None,
                    },
                    ExtractedFeature25D::CylindricalHole {
                        center_wcs,
                        diameter_mm,
                        ..
                    } => ExtractedFeatureJson {
                        kind: "hole".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: None,
                        closed: None,
                        center_wcs: Some([center_wcs.x, center_wcs.y]),
                        diameter_mm: Some(*diameter_mm),
                    },
                    ExtractedFeature25D::ModeledChamfer { .. } => ExtractedFeatureJson {
                        kind: "modeled_chamfer".to_string(),
                        area_mm2: None,
                        island_count: None,
                        segment_count: None,
                        closed: None,
                        center_wcs: None,
                        diameter_mm: None,
                    },
                    ExtractedFeature25D::VerticalWall {
                        wall_curve_wcs,
                        area_mm2,
                        ..
                    } => ExtractedFeatureJson {
                        kind: "vertical_wall".to_string(),
                        area_mm2: Some(*area_mm2),
                        island_count: None,
                        segment_count: Some(wall_curve_wcs.segments.len()),
                        closed: Some(wall_curve_wcs.closed),
                        center_wcs: None,
                        diameter_mm: None,
                    },
                })
                .collect();

            let payload = ExtractOkJson {
                aligned: true,
                sketch_id: sk_id,
                setup_id,
                inferred_top_z_wcs: summary.inferred_top_z_wcs,
                inferred_bottom_z_wcs: summary.inferred_bottom_z_wcs,
                feature_count: features.len(),
                features,
            };

            if args.json {
                print_json(&payload)?;
            } else {
                crate::cli_println!(
                    "Extracted {} feature(s) from sketch '{}' in setup '{}' (Z=[{:.2}..{:.2}] mm).",
                    payload.feature_count,
                    payload.sketch_id,
                    payload.setup_id,
                    payload.inferred_bottom_z_wcs,
                    payload.inferred_top_z_wcs
                );
            }
            Ok(CliExitCode::SUCCESS)
        }
        Err(CamError::SketchNotAlignedWithSetupZ { sketch_name, cos_z }) => {
            let msg = CamError::SketchNotAlignedWithSetupZ {
                sketch_name: sketch_name.clone(),
                cos_z,
            }
            .to_string();
            if args.json {
                #[derive(Serialize)]
                struct MisalignedJson {
                    aligned: bool,
                    sketch_id: String,
                    setup_id: String,
                    cos_z: f64,
                    error_kind: String,
                    error: String,
                }
                print_json(&MisalignedJson {
                    aligned: false,
                    sketch_id: sk_id,
                    setup_id,
                    cos_z,
                    error_kind: "sketch_not_aligned_with_setup_z".to_string(),
                    error: msg,
                })?;
                Ok(CliExitCode::FAILURE)
            } else {
                Err(msg.into())
            }
        }
        Err(other) => Err(other.into()),
    }
}
