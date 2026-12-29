//! Read-only CAD/mesh/2D inspection, exact geometric & simulated-stock measurement, setup layout
//! clearances, toolpath geometry/kinematics/clearance inspection, 2D sketch dimension inspection,
//! and cutter/holder axial profile caliper handlers (`ProjectSession::query`).

use std::collections::BTreeMap;

use chip_cad::{
    CadDocument, CadMeasureTargetSpec, CadModelInspectionReport, CurveKind, FaceId, SurfaceKind,
    TopologyGraph, group_coaxial_holes, load_model_bytes_cad_doc,
};
use chip_cam::{ReachIssueKind, ReachSeverity, analyze_machinability_reach};
use chip_math::RigidFrame3;
use chip_project::{
    ProjectDocument, ProjectQuery, ProjectSession, QueryContext, QueryError, QueryOutcome,
    ToolpathCache,
};
use chip_sim::{SetupSimulationResult, StockCaliperProbe};
use chip_sketch::{DxfImportOptions, SvgImportOptions, import_dxf_path, import_svg_path};
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_f64, arg_str, arg_u32, arg_usize, arg_vec3,
    find_setup_index, find_sketch_index, find_tool_by_filter, load_global_catalog_for_session,
    parse_mesh_unit, project_cad::resolve_input_asset_path, req_str,
    sim_parity::parse_rotary_u_zones_value,
};

/// Formats a [`QueryError`] with its canonical lowercase kebab-case error code for MCP responses.
pub(crate) fn format_query_error(err: &QueryError) -> String {
    format!("[{}] {}", err.error_code(), err)
}

/// Extracts an optional string or integer selector argument as an owned `String`.
pub(crate) fn arg_selector(args: &Value, key: &str) -> Option<String> {
    let val = args.get(key)?;
    if let Some(s) = val.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
        return None;
    }
    if let Some(u) = val.as_u64() {
        return Some(u.to_string());
    }
    if let Some(i) = val.as_i64() {
        return Some(i.to_string());
    }
    None
}

/// Resolves a setup selector (ID, name, or 0-based index) into a `usize` suitable for passing to
/// [`ProjectQuery`]. Numeric indices (even if out of range) are forwarded directly so
/// [`ProjectSession::query`] emits its canonical `out-of-range-setup-index` error.
pub(crate) fn resolve_setup_idx_for_query(
    project: &ProjectDocument,
    raw: Option<&str>,
) -> Result<usize, String> {
    let Some(sel) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    if let Some(pos) = project
        .setups
        .iter()
        .position(|s| s.id.eq_ignore_ascii_case(sel) || s.name.eq_ignore_ascii_case(sel))
    {
        return Ok(pos);
    }
    if let Ok(idx) = sel.parse::<usize>() {
        return Ok(idx);
    }
    Err(format!(
        "[out-of-range-setup-index] setup '{sel}' not found in project"
    ))
}

/// Resolves an operation selector within `setup_idx` (or across all setups when `setup_raw` is
/// omitted). Numeric indices are forwarded directly so [`ProjectSession::query`] emits its
/// canonical `out-of-range-operation-index` / `out-of-range-setup-index` error.
fn resolve_setup_and_op_for_query(
    project: &ProjectDocument,
    setup_raw: Option<&str>,
    op_raw: &str,
) -> Result<(usize, usize), String> {
    let op_trimmed = op_raw.trim();
    if op_trimmed.is_empty() {
        return Err("missing required operation selector 'op'".to_string());
    }

    if let Some(sf) = setup_raw {
        let si = resolve_setup_idx_for_query(project, Some(sf))?;
        let Some(setup) = project.setups.get(si) else {
            let oi = op_trimmed.parse::<usize>().unwrap_or(0);
            return Ok((si, oi));
        };
        if let Some(oi) = setup
            .operations
            .iter()
            .position(|o| o.id.eq_ignore_ascii_case(op_trimmed))
            .or_else(|| {
                setup
                    .operations
                    .iter()
                    .position(|o| o.name.eq_ignore_ascii_case(op_trimmed))
            })
        {
            return Ok((si, oi));
        }
        if let Ok(oi) = op_trimmed.parse::<usize>() {
            return Ok((si, oi));
        }
        return Err(format!(
            "[out-of-range-operation-index] operation '{op_trimmed}' not found in setup '{}'",
            setup.id
        ));
    }

    // No explicit setup filter: search by op ID then op name across all setups.
    for (si, setup) in project.setups.iter().enumerate() {
        if let Some(oi) = setup
            .operations
            .iter()
            .position(|o| o.id.eq_ignore_ascii_case(op_trimmed))
        {
            return Ok((si, oi));
        }
    }
    for (si, setup) in project.setups.iter().enumerate() {
        if let Some(oi) = setup
            .operations
            .iter()
            .position(|o| o.name.eq_ignore_ascii_case(op_trimmed))
        {
            return Ok((si, oi));
        }
    }
    if let Ok(oi) = op_trimmed.parse::<usize>() {
        return Ok((0, oi));
    }
    Err(format!(
        "[out-of-range-operation-index] operation '{op_trimmed}' not found in project"
    ))
}

fn arg_vec2(args: &Value, key: &str) -> Result<Option<[f64; 2]>, String> {
    let Some(val) = args.get(key) else {
        return Ok(None);
    };
    let arr = val
        .as_array()
        .ok_or_else(|| format!("'{key}' must be a 2-element number array [x, y]"))?;
    if arr.len() != 2 {
        return Err(format!("'{key}' must have exactly 2 elements"));
    }
    let mut out = [0.0_f64; 2];
    for (i, item) in arr.iter().enumerate() {
        let v = item
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("'{key}[{i}]' must be a finite number"))?;
        out[i] = v;
    }
    Ok(Some(out))
}

/// Summarizes per-body STEP metadata for `project_models` responses.
pub(crate) fn summarize_cad_bodies(doc: &CadDocument) -> Vec<Value> {
    doc.bodies
        .iter()
        .enumerate()
        .map(|(body_index, body)| {
            let edge_count = doc.edges.iter().filter(|e| e.body_id == body.id).count();
            let sz = body.aabb_mm.size();
            json!({
                "body_index": body_index,
                "body_id": body.id.0,
                "name": body.name,
                "step_entity_id": body.step_entity_id,
                "occurrence_key": body.occurrence_key,
                "face_count": body.faces.len(),
                "edge_count": edge_count,
                "aabb_min_mm": [body.aabb_mm.min.x, body.aabb_mm.min.y, body.aabb_mm.min.z],
                "aabb_max_mm": [body.aabb_mm.max.x, body.aabb_mm.max.y, body.aabb_mm.max.z],
                "aabb_size_mm": [sz.x, sz.y, sz.z],
            })
        })
        .collect()
}

/// Projects a [`CadModelInspectionReport`] into JSON preserving all legacy `cad_inspect` response
/// keys alongside every canonical measurement parity & topology field.
pub(crate) fn cad_inspection_to_json(
    source: &str,
    doc: &CadDocument,
    report: &CadModelInspectionReport,
) -> Result<Value, String> {
    let mut val = serde_json::to_value(report).map_err(|e| e.to_string())?;

    let mut horizontal_planar_faces = 0usize;
    let mut vertical_planar_faces = 0usize;
    let mut internal_holes: Vec<Value> = Vec::new();
    let mut external_cylinders: Vec<Value> = Vec::new();
    for f in &doc.faces {
        match f.surface {
            SurfaceKind::Plane { normal, .. } => {
                if normal.z.abs() >= 0.99 {
                    horizontal_planar_faces += 1;
                } else if normal.z.abs() <= 0.01 {
                    vertical_planar_faces += 1;
                }
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: true,
            } => {
                internal_holes.push(json!({
                    "face_id": f.id.0,
                    "diameter_mm": radius_mm * 2.0,
                    "center_mm": [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    "axis": [axis_dir.x, axis_dir.y, axis_dir.z],
                }));
            }
            SurfaceKind::Cylinder {
                axis_origin_mm,
                axis_dir,
                radius_mm,
                is_internal: false,
            } => {
                external_cylinders.push(json!({
                    "face_id": f.id.0,
                    "diameter_mm": radius_mm * 2.0,
                    "center_mm": [axis_origin_mm.x, axis_origin_mm.y, axis_origin_mm.z],
                    "axis": [axis_dir.x, axis_dir.y, axis_dir.z],
                }));
            }
            _ => {}
        }
    }

    // Preserve legacy per-body metadata keys alongside canonical `BodyInspectionSummary` fields.
    if let Some(bodies_arr) = val.get_mut("bodies").and_then(Value::as_array_mut) {
        for (idx, body_val) in bodies_arr.iter_mut().enumerate() {
            if let Some(obj) = body_val.as_object_mut() {
                obj.insert("body_index".to_string(), json!(idx));
                if let Some(sz) = obj.get("size_mm").cloned() {
                    obj.insert("aabb_size_mm".to_string(), sz);
                }
                if let Some(b) = doc.bodies.get(idx) {
                    obj.insert("step_entity_id".to_string(), json!(b.step_entity_id));
                    obj.insert("occurrence_key".to_string(), json!(b.occurrence_key));
                }
            }
        }
    }

    if let Some(map) = val.as_object_mut() {
        map.insert("source".to_string(), json!(source));
        map.insert("loop_count".to_string(), json!(doc.loops.len()));
        map.insert(
            "arc_edge_count".to_string(),
            json!(report.circle_arc_edge_count),
        );
        map.insert("cone_faces".to_string(), json!(report.conical_face_count));
        map.insert(
            "freeform_faces".to_string(),
            json!(report.freeform_face_count),
        );
        map.insert(
            "horizontal_planar_face_count".to_string(),
            json!(horizontal_planar_faces),
        );
        map.insert(
            "vertical_planar_face_count".to_string(),
            json!(vertical_planar_faces),
        );
        map.insert(
            "internal_hole_face_count".to_string(),
            json!(report.internal_cylindrical_face_count),
        );
        map.insert(
            "external_cylinder_face_count".to_string(),
            json!(report.external_cylindrical_face_count),
        );
        map.insert(
            "logical_hole_count".to_string(),
            json!(report.logical_coaxial_holes.len()),
        );
        map.insert("internal_holes".to_string(), json!(internal_holes));
        map.insert("external_cylinders".to_string(), json!(external_cylinders));
        map.insert(
            "triangle_mesh_count".to_string(),
            json!(report.mesh_summary.as_ref().map_or(0, |m| m.mesh_count)),
        );
        map.insert(
            "triangle_count".to_string(),
            json!(report.mesh_summary.as_ref().map_or(0, |m| m.triangle_count)),
        );
        if let Some(ms) = &report.mesh_summary {
            map.insert("is_watertight".to_string(), json!(ms.is_watertight));
            map.insert("is_manifold".to_string(), json!(ms.is_manifold));
            map.insert("signed_volume_mm3".to_string(), json!(ms.signed_volume_mm3));
        }
    }

    Ok(val)
}

/// Summarizes an arbitrary loaded [`CadDocument`] through [`ProjectSession::query`] (also reused by
/// `cad_import_mesh`).
pub(crate) fn summarize_cad_doc(source: &str, doc: &CadDocument) -> Value {
    let tmp_session = ProjectSession::new(ProjectDocument::new("CAD Inspect"));
    let qctx = QueryContext::empty().with_primary_cad(doc);
    match tmp_session.query(
        ProjectQuery::InspectCadModel {
            model_key: None,
            include_topology: false,
            expansion_seed_face: None,
        },
        &qctx,
    ) {
        Ok(QueryOutcome::CadModelInspection(report)) => {
            cad_inspection_to_json(source, doc, &report)
                .unwrap_or_else(|_| json!({ "source": source }))
        }
        _ => json!({ "source": source }),
    }
}

/// Executes `cad_inspect` via [`ProjectQuery::InspectCadModel`] (or [`ProjectQuery::InspectSketch`]
/// for external `.dxf`/`.svg` vector files).
pub(crate) fn tool_cad_inspect(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let include_topology = arg_bool(args, "include_topology").unwrap_or(false);
    let expansion_seed_face =
        arg_u32(args, "expand_face").or_else(|| arg_u32(args, "expansion_seed_face"));

    if let Some(raw_path) = arg_str(args, "path") {
        let path = resolve_input_asset_path(ctx, raw_path);
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "dxf" {
            let rep = import_dxf_path(&path, DxfImportOptions::default())
                .map_err(|e| format!("failed to inspect DXF '{}': {e}", path.display()))?;
            let aabb = rep.sketch.exact_aabb();
            let sketch_id = rep.sketch.id.clone();
            let mut tmp_session = ProjectSession::new(ProjectDocument::new("DXF Inspect"));
            tmp_session
                .execute(chip_project::ProjectCommand::AddSketch {
                    sketch: Box::new(rep.sketch),
                    initial_transform: None,
                    undo_label: None,
                })
                .map_err(|e| format!("failed to prepare DXF inspection sketch: {e}"))?;
            let QueryOutcome::SketchInspection(sk_rep) = tmp_session
                .query(
                    ProjectQuery::InspectSketch {
                        sketch_id,
                        measure_pair: None,
                        setup_idx: None,
                    },
                    &QueryContext::empty(),
                )
                .map_err(|e| format_query_error(&e))?
            else {
                return Err("unexpected query outcome for DXF inspect".to_string());
            };
            return Ok(json!({
                "format": "dxf",
                "path": path.display().to_string(),
                "detected_unit": rep.detected_dxf_units,
                "unit_scale_to_mm": rep.unit_scale_to_mm,
                "available_layers": rep.available_layers,
                "sub_layers": sk_rep.sub_layers,
                "entity_count": sk_rep.entity_count,
                "region_count": sk_rep.closed_region_count,
                "closed_region_count": sk_rep.closed_region_count,
                "total_inner_island_count": sk_rep.total_inner_island_count,
                "circle_count": sk_rep.circle_count,
                "open_chain_count": sk_rep.open_chain_count,
                "endpoint_healed_count": sk_rep.endpoint_healed_count,
                "has_healed_endpoints": sk_rep.has_healed_endpoints,
                "aabb_min_mm": [aabb.min.x, aabb.min.y],
                "aabb_max_mm": [aabb.max.x, aabb.max.y],
                "size_mm": [aabb.size().x, aabb.size().y],
                "sketch_inspection": sk_rep,
            }));
        }
        if ext == "svg" {
            let rep = import_svg_path(&path, SvgImportOptions::default())
                .map_err(|e| format!("failed to inspect SVG '{}': {e}", path.display()))?;
            let aabb = rep.sketch.exact_aabb();
            let sketch_id = rep.sketch.id.clone();
            let mut tmp_session = ProjectSession::new(ProjectDocument::new("SVG Inspect"));
            tmp_session
                .execute(chip_project::ProjectCommand::AddSketch {
                    sketch: Box::new(rep.sketch),
                    initial_transform: None,
                    undo_label: None,
                })
                .map_err(|e| format!("failed to prepare SVG inspection sketch: {e}"))?;
            let QueryOutcome::SketchInspection(sk_rep) = tmp_session
                .query(
                    ProjectQuery::InspectSketch {
                        sketch_id,
                        measure_pair: None,
                        setup_idx: None,
                    },
                    &QueryContext::empty(),
                )
                .map_err(|e| format_query_error(&e))?
            else {
                return Err("unexpected query outcome for SVG inspect".to_string());
            };
            return Ok(json!({
                "format": "svg",
                "path": path.display().to_string(),
                "scale_description": rep.scale_description,
                "canvas_size_mm": [rep.canvas_size_mm.x, rep.canvas_size_mm.y],
                "sub_layers": sk_rep.sub_layers,
                "entity_count": sk_rep.entity_count,
                "region_count": sk_rep.closed_region_count,
                "closed_region_count": sk_rep.closed_region_count,
                "total_inner_island_count": sk_rep.total_inner_island_count,
                "circle_count": sk_rep.circle_count,
                "open_chain_count": sk_rep.open_chain_count,
                "endpoint_healed_count": sk_rep.endpoint_healed_count,
                "has_healed_endpoints": sk_rep.has_healed_endpoints,
                "aabb_min_mm": [aabb.min.x, aabb.min.y],
                "aabb_max_mm": [aabb.max.x, aabb.max.y],
                "size_mm": [aabb.size().x, aabb.size().y],
                "sketch_inspection": sk_rep,
            }));
        }
        let unit_override = match arg_str(args, "unit_override") {
            Some(u) => Some(parse_mesh_unit(u)?),
            None => None,
        };
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let doc = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, unit_override)
            .map_err(|e| format!("failed to inspect CAD/mesh '{}': {e}", path.display()))?;
        let qctx = QueryContext::empty().with_primary_cad(&doc);
        let QueryOutcome::CadModelInspection(report) = session
            .query(
                ProjectQuery::InspectCadModel {
                    model_key: None,
                    include_topology,
                    expansion_seed_face,
                },
                &qctx,
            )
            .map_err(|e| format_query_error(&e))?
        else {
            return Err("unexpected query outcome for InspectCadModel".to_string());
        };
        return cad_inspection_to_json(&path.display().to_string(), &doc, &report);
    }

    if let Some(mid) = arg_str(args, "model_id") {
        let entry = project
            .models
            .iter()
            .find(|m| m.id.eq_ignore_ascii_case(mid))
            .ok_or_else(|| format!("[model-not-found] model '{mid}' not found in project"))?;
        let doc = if entry.role.is_part() {
            assets.part_cads.get(&entry.id).ok_or_else(|| {
                format!(
                    "[model-not-found] loaded CAD document missing for part model '{}'",
                    entry.id
                )
            })?
        } else {
            assets.fixture_cads.get(&entry.id).ok_or_else(|| {
                format!(
                    "[model-not-found] loaded CAD document missing for fixture model '{}'",
                    entry.id
                )
            })?
        };
        let qctx = QueryContext::empty().with_primary_cad(doc);
        let QueryOutcome::CadModelInspection(report) = session
            .query(
                ProjectQuery::InspectCadModel {
                    model_key: None,
                    include_topology,
                    expansion_seed_face,
                },
                &qctx,
            )
            .map_err(|e| format_query_error(&e))?
        else {
            return Err("unexpected query outcome for InspectCadModel".to_string());
        };
        return cad_inspection_to_json(&entry.path, doc, &report);
    }

    let source = project
        .models
        .iter()
        .find(|m| m.role.is_part())
        .map(|m| m.path.clone())
        .unwrap_or_else(|| "(in-memory primary CAD)".to_string());
    let primary = assets.primary_cad();
    let qctx = QueryContext::empty()
        .with_primary_cad(primary)
        .with_cad_docs(&assets.part_cads);
    let QueryOutcome::CadModelInspection(report) = session
        .query(
            ProjectQuery::InspectCadModel {
                model_key: None,
                include_topology,
                expansion_seed_face,
            },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for InspectCadModel".to_string());
    };
    cad_inspection_to_json(&source, primary, &report)
}

/// Executes `measure` across CAD single/pair measurements (`ProjectQuery::MeasureCad`),
/// setup layout clearances (`ProjectQuery::MeasureSetupClearances`), and stateless post-simulation
/// stock caliper probes (`ProjectQuery::ProbeSimulatedStock`).
pub(crate) fn tool_measure(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    sim_results: &BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let source = arg_str(args, "source").unwrap_or("cad");

    // 1. Tool B1: Simulated Stock Caliper (`source = "simulated_stock"`)
    if source.eq_ignore_ascii_case("simulated_stock") {
        return measure_simulated_stock(session, assets, cache, sim_results, ctx, args);
    }
    if !source.eq_ignore_ascii_case("cad") {
        return Err(format!(
            "unsupported measure source '{source}'; expected 'cad' or 'simulated_stock'"
        ));
    }

    let mode = arg_str(args, "mode").unwrap_or_else(|| {
        if args.get("target_a").is_some() {
            "targets"
        } else {
            "entities"
        }
    });

    // 2. Tool B3: Setup Clearances & Layout Measurement (`mode = "layout_clearances"`)
    if mode.eq_ignore_ascii_case("layout_clearances") {
        let setup_idx =
            resolve_setup_idx_for_query(project, arg_selector(args, "setup").as_deref())?;
        let mut qctx = QueryContext::empty()
            .with_primary_cad(assets.primary_cad())
            .with_cad_docs(&assets.part_cads);
        if let Some(dir) = ctx.project_dir.as_deref() {
            qctx = qctx.with_project_dir(dir);
        }
        let QueryOutcome::SetupClearances(report) = session
            .query(ProjectQuery::MeasureSetupClearances { setup_idx }, &qctx)
            .map_err(|e| format_query_error(&e))?
        else {
            return Err("unexpected query outcome for MeasureSetupClearances".to_string());
        };
        return serde_json::to_value(&report).map_err(|e| e.to_string());
    }

    // 3. Tool B6 + Part A1: CAD Entities & Single/Pair Measurement
    let external_doc = if let Some(path_str) = arg_str(args, "path") {
        let path = resolve_input_asset_path(ctx, path_str);
        let bytes = std::fs::read(&path)
            .map_err(|e| format!("failed to read '{}': {e}", path.display()))?;
        let d = load_model_bytes_cad_doc(&path.display().to_string(), &bytes, None)
            .map_err(|e| format!("failed to load '{}': {e}", path.display()))?;
        Some(d)
    } else {
        None
    };

    if mode == "entities" {
        return measure_cad_entities_list(project, assets, external_doc.as_ref(), args);
    }

    let (qctx, setup_idx) = if let Some(ext) = external_doc.as_ref() {
        (QueryContext::empty().with_primary_cad(ext), None)
    } else {
        let mut q = QueryContext::empty()
            .with_primary_cad(assets.primary_cad())
            .with_cad_docs(&assets.part_cads);
        if let Some(dir) = ctx.project_dir.as_deref() {
            q = q.with_project_dir(dir);
        }
        let setup_sel = arg_selector(args, "setup");
        let s_idx = if let Some(sel) = setup_sel.as_deref() {
            Some(resolve_setup_idx_for_query(project, Some(sel))?)
        } else if !project.setups.is_empty() {
            // Only bind Setup 0 frame if it resolves cleanly (same fallback as legacy tool_measure).
            let composed = assets
                .composed_setup_cad(project, 0)
                .unwrap_or_else(|_| assets.primary_cad().clone());
            if project.setups[0]
                .resolve_with_sketches(&composed, &project.sketches, project.display_units)
                .is_ok()
            {
                Some(0)
            } else {
                None
            }
        } else {
            None
        };
        (q, s_idx)
    };

    let (target_a, target_b, compat_fields): (
        CadMeasureTargetSpec,
        Option<CadMeasureTargetSpec>,
        Vec<(&'static str, Value)>,
    ) = match mode {
        "bore" => {
            let fid = arg_u32(args, "face_a")
                .ok_or_else(|| "mode='bore' requires integer 'face_a'".to_string())?;
            (
                CadMeasureTargetSpec::CylindricalFace { face_id: fid },
                None,
                vec![("face_id", json!(fid)), ("face_a", json!(fid))],
            )
        }
        "bores" => {
            let fa = arg_u32(args, "face_a")
                .ok_or_else(|| "mode='bores' requires integer 'face_a'".to_string())?;
            let fb = arg_u32(args, "face_b")
                .ok_or_else(|| "mode='bores' requires integer 'face_b'".to_string())?;
            (
                CadMeasureTargetSpec::CylindricalFace { face_id: fa },
                Some(CadMeasureTargetSpec::CylindricalFace { face_id: fb }),
                vec![("face_a", json!(fa)), ("face_b", json!(fb))],
            )
        }
        "face" => {
            let fid = arg_u32(args, "face_a")
                .ok_or_else(|| "mode='face' requires integer 'face_a'".to_string())?;
            (
                CadMeasureTargetSpec::Face { face_id: fid },
                None,
                vec![("face_id", json!(fid)), ("face_a", json!(fid))],
            )
        }
        "faces" => {
            let fa = arg_u32(args, "face_a")
                .ok_or_else(|| "mode='faces' requires integer 'face_a'".to_string())?;
            let fb = arg_u32(args, "face_b")
                .ok_or_else(|| "mode='faces' requires integer 'face_b'".to_string())?;
            (
                CadMeasureTargetSpec::Face { face_id: fa },
                Some(CadMeasureTargetSpec::Face { face_id: fb }),
                vec![("face_a", json!(fa)), ("face_b", json!(fb))],
            )
        }
        "edge" => {
            let eid = arg_u32(args, "edge_a")
                .ok_or_else(|| "mode='edge' requires integer 'edge_a'".to_string())?;
            (
                CadMeasureTargetSpec::Edge { edge_id: eid },
                None,
                vec![("edge_a", json!(eid))],
            )
        }
        "edges" => {
            let ea = arg_u32(args, "edge_a")
                .ok_or_else(|| "mode='edges' requires integer 'edge_a'".to_string())?;
            let eb = arg_u32(args, "edge_b")
                .ok_or_else(|| "mode='edges' requires integer 'edge_b'".to_string())?;
            (
                CadMeasureTargetSpec::Edge { edge_id: ea },
                Some(CadMeasureTargetSpec::Edge { edge_id: eb }),
                vec![("edge_a", json!(ea)), ("edge_b", json!(eb))],
            )
        }
        "vertex" => {
            let vid = arg_usize(args, "vertex_a")
                .ok_or_else(|| "mode='vertex' requires integer 'vertex_a'".to_string())?;
            (
                CadMeasureTargetSpec::Vertex { vertex_idx: vid },
                None,
                vec![("vertex_a", json!(vid))],
            )
        }
        "vertices" => {
            let va = arg_usize(args, "vertex_a")
                .ok_or_else(|| "mode='vertices' requires integer 'vertex_a'".to_string())?;
            let vb = arg_usize(args, "vertex_b")
                .ok_or_else(|| "mode='vertices' requires integer 'vertex_b'".to_string())?;
            (
                CadMeasureTargetSpec::Vertex { vertex_idx: va },
                Some(CadMeasureTargetSpec::Vertex { vertex_idx: vb }),
                vec![("vertex_a", json!(va)), ("vertex_b", json!(vb))],
            )
        }
        "sketch_pair" => {
            let sk_a_raw = arg_str(args, "sketch_a")
                .or_else(|| arg_str(args, "sketch"))
                .ok_or_else(|| {
                    "mode='sketch_pair' requires 'sketch_a' (or 'sketch')".to_string()
                })?;
            let sk_a = resolve_sketch_id_or_raw(project, sk_a_raw);
            let ent_a = arg_usize(args, "entity_a")
                .ok_or_else(|| "mode='sketch_pair' requires integer 'entity_a'".to_string())?;
            let sk_b_raw = arg_str(args, "sketch_b").unwrap_or(sk_a_raw);
            let sk_b = resolve_sketch_id_or_raw(project, sk_b_raw);
            let tb = arg_usize(args, "entity_b").map(|ent_b| CadMeasureTargetSpec::SketchEntity {
                sketch_id: sk_b,
                entity_idx: ent_b,
            });
            (
                CadMeasureTargetSpec::SketchEntity {
                    sketch_id: sk_a,
                    entity_idx: ent_a,
                },
                tb,
                Vec::new(),
            )
        }
        "mesh_point" => {
            let point_a = arg_vec3(args, "point_a")?
                .ok_or_else(|| "mode='mesh_point' requires 3D 'point_a' [x, y, z]".to_string())?;
            let normal_a = arg_vec3(args, "normal_a")?.unwrap_or([0.0, 0.0, 1.0]);
            let tb = if let Some(point_b) = arg_vec3(args, "point_b")? {
                let normal_b = arg_vec3(args, "normal_b")?.unwrap_or([0.0, 0.0, 1.0]);
                Some(CadMeasureTargetSpec::MeshPoint {
                    point_world: point_b,
                    normal_world: normal_b,
                })
            } else {
                None
            };
            (
                CadMeasureTargetSpec::MeshPoint {
                    point_world: point_a,
                    normal_world: normal_a,
                },
                tb,
                Vec::new(),
            )
        }
        "targets" => {
            let ta_val = args
                .get("target_a")
                .ok_or_else(|| "mode='targets' requires object 'target_a'".to_string())?;
            let ta: CadMeasureTargetSpec = serde_json::from_value(ta_val.clone())
                .map_err(|e| format!("invalid 'target_a': {e}"))?;
            let tb: Option<CadMeasureTargetSpec> = match args.get("target_b") {
                Some(v) if !v.is_null() => Some(
                    serde_json::from_value(v.clone())
                        .map_err(|e| format!("invalid 'target_b': {e}"))?,
                ),
                _ => None,
            };
            (ta, tb, Vec::new())
        }
        other => {
            return Err(format!(
                "unsupported measure mode '{other}'; expected entities, bore, bores, face, faces, edge, edges, vertex, vertices, sketch_pair, mesh_point, targets, or layout_clearances"
            ));
        }
    };

    let QueryOutcome::CadMeasurement(report) = session
        .query(
            ProjectQuery::MeasureCad {
                setup_idx,
                target_a,
                target_b,
            },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for MeasureCad".to_string());
    };

    let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    if let Some(obj) = out.as_object_mut() {
        // Legacy compatibility key (`measurement` == `report.result`)
        let meas_val = serde_json::to_value(&report.result).map_err(|e| e.to_string())?;
        obj.insert("measurement".to_string(), meas_val);
        for (k, v) in compat_fields {
            obj.insert(k.to_string(), v);
        }
    }
    Ok(out)
}

fn measure_simulated_stock(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    sim_results: &BTreeMap<String, SetupSimulationResult>,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let setup_idx = resolve_setup_idx_for_query(project, arg_selector(args, "setup").as_deref())?;
    let probe_kind = arg_str(args, "probe_kind")
        .or_else(|| arg_str(args, "mode"))
        .ok_or_else(|| {
            "measure with source='simulated_stock' requires 'probe_kind' ('point', 'ray', 'verify_tabs', 'groove_section', or 'rotary_u_zones')".to_string()
        })?;

    let probe = match probe_kind.to_ascii_lowercase().as_str() {
        "point" => {
            let point_wcs = arg_vec3(args, "point_wcs")?
                .or(arg_vec3(args, "point")?)
                .ok_or_else(|| "probe_kind='point' requires 'point_wcs' [x, y, z]".to_string())?;
            StockCaliperProbe::Point { point_wcs }
        }
        "ray" => {
            let origin_wcs = arg_vec3(args, "origin_wcs")?
                .or(arg_vec3(args, "origin")?)
                .ok_or_else(|| "probe_kind='ray' requires 'origin_wcs' [x, y, z]".to_string())?;
            let dir_wcs = arg_vec3(args, "dir_wcs")?
                .or(arg_vec3(args, "dir")?)
                .ok_or_else(|| "probe_kind='ray' requires 'dir_wcs' [dx, dy, dz]".to_string())?;
            StockCaliperProbe::Ray {
                origin_wcs,
                dir_wcs,
            }
        }
        "verify_tabs" => StockCaliperProbe::VerifyTabs,
        "groove_section" => {
            let start_xy_wcs = arg_vec2(args, "start_xy_wcs")?
                .or(arg_vec2(args, "start_xy")?)
                .ok_or_else(|| {
                    "probe_kind='groove_section' requires 'start_xy_wcs' [x, y]".to_string()
                })?;
            let end_xy_wcs = arg_vec2(args, "end_xy_wcs")?
                .or(arg_vec2(args, "end_xy")?)
                .ok_or_else(|| {
                    "probe_kind='groove_section' requires 'end_xy_wcs' [x, y]".to_string()
                })?;
            let z_ref_wcs = arg_f64(args, "z_ref_wcs")
                .or_else(|| arg_f64(args, "z_ref"))
                .unwrap_or(0.0);
            StockCaliperProbe::GrooveSection {
                start_xy_wcs,
                end_xy_wcs,
                z_ref_wcs,
            }
        }
        "rotary_u_zones" => {
            let zones_val = args
                .get("zones")
                .or_else(|| args.get("rotary_u_zones"))
                .ok_or_else(|| {
                    "probe_kind='rotary_u_zones' requires 'zones' array of {u_min_mm, u_max_mm}"
                        .to_string()
                })?;
            let zones = parse_rotary_u_zones_value(zones_val)?;
            let tolerance_mm = arg_f64(args, "tolerance_mm")
                .unwrap_or(0.05)
                .abs()
                .max(1e-4);
            StockCaliperProbe::RotaryUZones {
                zones,
                tolerance_mm,
            }
        }
        other => {
            return Err(format!(
                "unsupported simulated_stock probe_kind '{other}'; expected 'point', 'ray', 'verify_tabs', 'groove_section', or 'rotary_u_zones'"
            ));
        }
    };

    let catalog = load_global_catalog_for_session(ctx, Some(project.effective_machine_id()));
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_toolpath_cache(cache, assets.cad_revision)
        .with_sim_results(sim_results)
        .with_tool_library(&catalog.library);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let QueryOutcome::StockCaliper(report) = session
        .query(
            ProjectQuery::ProbeSimulatedStock { setup_idx, probe },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for ProbeSimulatedStock".to_string());
    };

    let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert("source".to_string(), json!("simulated_stock"));
        obj.insert("setup_idx".to_string(), json!(setup_idx));
        if let Some(s) = project.setups.get(setup_idx) {
            obj.insert("setup_id".to_string(), json!(s.id));
        }
    }
    Ok(out)
}

fn measure_cad_entities_list(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    external_doc: Option<&CadDocument>,
    args: &Value,
) -> Result<Value, String> {
    let (doc_owned, wcs_frame) = if let Some(ext) = external_doc {
        (Some(ext.clone()), RigidFrame3::IDENTITY)
    } else if !project.setups.is_empty() {
        let si = resolve_setup_idx_for_query(project, arg_selector(args, "setup").as_deref())?;
        if si >= project.setups.len() {
            return Err(format!(
                "[out-of-range-setup-index] setup index {si} out of range (project has {} setup(s))",
                project.setups.len()
            ));
        }
        let composed = assets.composed_setup_cad(project, si)?;
        let frame = project.setups[si]
            .resolve_with_sketches(&composed, &project.sketches, project.display_units)
            .map(|r| r.frame)
            .unwrap_or(RigidFrame3::IDENTITY);
        (Some(composed), frame)
    } else {
        (None, RigidFrame3::IDENTITY)
    };
    let doc: &CadDocument = doc_owned.as_ref().unwrap_or_else(|| assets.primary_cad());
    let topo = TopologyGraph::build(doc);

    let line_edges = doc
        .edges
        .iter()
        .filter(|e| matches!(e.curve, CurveKind::Line { .. }))
        .count();
    let arc_edges = doc
        .edges
        .iter()
        .filter(|e| matches!(e.curve, CurveKind::CircleArc { .. }))
        .count();
    let faces: Vec<Value> = doc
        .faces
        .iter()
        .map(|f| {
            let c_wcs = wcs_frame.world_to_local_point(f.signature.centroid_mm);
            match f.surface {
                SurfaceKind::Plane { normal, .. } => {
                    let n = wcs_frame.world_to_local_dir(normal);
                    json!({
                        "face_id": f.id.0,
                        "kind": "plane",
                        "area_mm2": f.area_mm2,
                        "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                        "normal_wcs": [n.x, n.y, n.z],
                    })
                }
                SurfaceKind::Cylinder {
                    axis_dir,
                    radius_mm,
                    is_internal,
                    ..
                } => {
                    let ax = wcs_frame.world_to_local_dir(axis_dir);
                    json!({
                        "face_id": f.id.0,
                        "kind": "cylinder",
                        "diameter_mm": radius_mm * 2.0,
                        "is_internal": is_internal,
                        "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                        "axis_wcs": [ax.x, ax.y, ax.z],
                    })
                }
                _ => json!({
                    "face_id": f.id.0,
                    "kind": "other",
                    "area_mm2": f.area_mm2,
                    "centroid_wcs": [c_wcs.x, c_wcs.y, c_wcs.z],
                }),
            }
        })
        .collect();
    let cyl_ids: Vec<FaceId> = doc
        .faces
        .iter()
        .filter(|f| {
            matches!(
                f.surface,
                SurfaceKind::Cylinder {
                    is_internal: true,
                    ..
                }
            )
        })
        .map(|f| f.id)
        .collect();
    let holes: Vec<Value> = group_coaxial_holes(doc, &cyl_ids, wcs_frame.z_axis)
        .into_iter()
        .map(|h| {
            let c = wcs_frame.world_to_local_point(h.axis_origin_mm);
            let ax = wcs_frame.world_to_local_dir(h.axis_dir);
            json!({
                "face_ids": h.faces.iter().map(|id| id.0).collect::<Vec<_>>(),
                "representative_face_id": h.primary_face.0,
                "diameter_mm": h.radius_mm * 2.0,
                "depth_mm": (h.span.top_proj_mm - h.span.bottom_proj_mm).abs(),
                "center_wcs": [c.x, c.y, c.z],
                "axis_wcs": [ax.x, ax.y, ax.z],
            })
        })
        .collect();

    Ok(json!({
        "face_count": doc.faces.len(),
        "edge_count": doc.edges.len(),
        "line_edge_count": line_edges,
        "arc_edge_count": arc_edges,
        "welded_vertex_count": topo.vertices_mm.len(),
        "faces": faces,
        "logical_holes": holes,
    }))
}

fn resolve_sketch_id_or_raw(project: &ProjectDocument, raw: &str) -> String {
    match find_sketch_index(project, raw) {
        Ok(idx) => project.sketches[idx].id.clone(),
        Err(_) => raw.trim().to_string(),
    }
}

/// Executes `toolpath_inspect` via [`ProjectQuery::InspectToolpath`] (Tool B2).
pub(crate) fn tool_toolpath_inspect(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    cache: &ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let op_sel = arg_selector(args, "op").ok_or_else(|| {
        "missing required argument 'op' (operation ID, name, or index)".to_string()
    })?;
    let setup_sel = arg_selector(args, "setup");
    let (setup_idx, op_idx) =
        resolve_setup_and_op_for_query(project, setup_sel.as_deref(), &op_sel)?;
    let include_clearances = arg_bool(args, "include_clearances").unwrap_or(false);

    let catalog = load_global_catalog_for_session(ctx, Some(project.effective_machine_id()));
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_toolpath_cache(cache, assets.cad_revision)
        .with_tool_library(&catalog.library);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let QueryOutcome::ToolpathInspection(report) = session
        .query(
            ProjectQuery::InspectToolpath {
                setup_idx,
                op_idx,
                include_clearances,
            },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for InspectToolpath".to_string());
    };

    let mut out = serde_json::to_value(&report).map_err(|e| e.to_string())?;
    if let Some(obj) = out.as_object_mut() {
        obj.insert("setup_idx".to_string(), json!(setup_idx));
        obj.insert("op_idx".to_string(), json!(op_idx));
        if let Some(s) = project.setups.get(setup_idx) {
            obj.insert("setup_id".to_string(), json!(s.id));
        }
    }
    Ok(out)
}

/// Executes `sketch_inspect` via [`ProjectQuery::InspectSketch`] (Part A5 + Tool B4).
pub(crate) fn tool_sketch_inspect(
    session: &ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let sketch_raw = arg_selector(args, "sketch").ok_or_else(|| {
        "missing required argument 'sketch' (sketch ID, name, or index)".to_string()
    })?;
    let sketch_id = resolve_sketch_id_or_raw(project, &sketch_raw);

    let setup_idx = match arg_selector(args, "setup") {
        Some(sel) => Some(resolve_setup_idx_for_query(project, Some(&sel))?),
        None => None,
    };

    let measure_pair = if let Some(pair_val) = args.get("measure_pair") {
        let arr = pair_val
            .as_array()
            .ok_or_else(|| "'measure_pair' must be a 2-element integer array [a, b]".to_string())?;
        if arr.len() != 2 {
            return Err("'measure_pair' must have exactly 2 integer elements".to_string());
        }
        let a = arr[0]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| "'measure_pair[0]' must be a non-negative integer".to_string())?;
        let b = arr[1]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .ok_or_else(|| "'measure_pair[1]' must be a non-negative integer".to_string())?;
        Some((a, b))
    } else {
        match (arg_usize(args, "entity_a"), arg_usize(args, "entity_b")) {
            (Some(a), Some(b)) => Some((a, b)),
            (Some(_), None) | (None, Some(_)) => {
                return Err(
                    "both 'entity_a' and 'entity_b' must be supplied for inter-entity measurement"
                        .to_string(),
                );
            }
            (None, None) => None,
        }
    };

    let custom_fonts = project.load_custom_fonts(ctx.project_dir.as_deref());
    let mut qctx = QueryContext::empty()
        .with_primary_cad(assets.primary_cad())
        .with_cad_docs(&assets.part_cads)
        .with_custom_fonts(&custom_fonts);
    if let Some(dir) = ctx.project_dir.as_deref() {
        qctx = qctx.with_project_dir(dir);
    }

    let QueryOutcome::SketchInspection(report) = session
        .query(
            ProjectQuery::InspectSketch {
                sketch_id,
                measure_pair,
                setup_idx,
            },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for InspectSketch".to_string());
    };

    serde_json::to_value(&report).map_err(|e| e.to_string())
}

/// Executes `tools_inspect` via [`ProjectQuery::InspectToolProfile`] (Tool B5).
pub(crate) fn tool_tools_inspect(
    session: &ProjectSession,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let project = session.doc();
    let tool_raw = req_str(args, "tool")?;
    let scope = arg_str(args, "scope").unwrap_or("auto");

    let mut probe_dz_mm = Vec::new();
    if let Some(val) = args.get("probe_dz_mm") {
        let arr = val
            .as_array()
            .ok_or_else(|| "'probe_dz_mm' must be an array of numbers".to_string())?;
        for (i, item) in arr.iter().enumerate() {
            let dz = item
                .as_f64()
                .ok_or_else(|| format!("'probe_dz_mm[{i}]' must be a number"))?;
            probe_dz_mm.push(dz);
        }
    }

    let catalog = load_global_catalog_for_session(ctx, Some(project.effective_machine_id()));
    let (resolved_tool_id, attach_global) = match scope.to_ascii_lowercase().as_str() {
        "project" => {
            let tid = find_tool_by_filter(&project.tools, tool_raw)
                .map(|t| t.id.0.clone())
                .unwrap_or_else(|| tool_raw.to_string());
            (tid, false)
        }
        "global" => {
            let tid = find_tool_by_filter(&catalog.library.tools, tool_raw)
                .map(|t| t.id.0.clone())
                .unwrap_or_else(|| tool_raw.to_string());
            (tid, true)
        }
        "auto" => {
            if let Some(t) = find_tool_by_filter(&project.tools, tool_raw) {
                (t.id.0.clone(), false)
            } else if let Some(t) = find_tool_by_filter(&catalog.library.tools, tool_raw) {
                (t.id.0.clone(), true)
            } else {
                (tool_raw.to_string(), false)
            }
        }
        other => {
            return Err(format!(
                "invalid scope '{other}'; expected 'project', 'global', or 'auto'"
            ));
        }
    };

    let mut qctx = QueryContext::empty();
    if attach_global {
        qctx = qctx.with_tool_library(&catalog.library);
    }

    let QueryOutcome::ToolProfile(report) = session
        .query(
            ProjectQuery::InspectToolProfile {
                tool_id: resolved_tool_id,
                probe_dz_mm,
            },
            &qctx,
        )
        .map_err(|e| format_query_error(&e))?
    else {
        return Err("unexpected query outcome for InspectToolProfile".to_string());
    };

    serde_json::to_value(&report).map_err(|e| e.to_string())
}

pub(crate) fn tool_reach_analyze(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    args: &Value,
) -> Result<Value, String> {
    let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
    let setup = &project.setups[setup_idx];
    let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
    let resolved = setup
        .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
        .map_err(|e| format!("failed to resolve setup '{}': {e}", setup.name))?;

    let tool = if let Some(tf) = arg_str(args, "tool") {
        find_tool_by_filter(&project.tools, tf)
            .ok_or_else(|| format!("tool '{tf}' not found in project"))?
    } else if let Some(of) = arg_str(args, "op") {
        let op = setup
            .operations
            .iter()
            .find(|o| o.id.eq_ignore_ascii_case(of) || o.name.eq_ignore_ascii_case(of))
            .ok_or_else(|| format!("operation '{of}' not found in setup '{}'", setup.name))?;
        let tid = op
            .tool_id
            .as_ref()
            .ok_or_else(|| format!("operation '{}' has no tool assigned", op.name))?;
        project
            .tools
            .iter()
            .find(|t| &t.id == tid)
            .ok_or_else(|| format!("tool '{}' missing from project", tid.0))?
    } else {
        project
            .tools
            .first()
            .ok_or_else(|| "project has no tools to analyze".to_string())?
    };

    let result =
        analyze_machinability_reach(&composed_doc, &project.sketches, setup, &resolved, tool);
    let face_issues: Vec<Value> = result
        .highlight_faces
        .iter()
        .map(|h| {
            json!({
                "face_id": h.face_id.map(|f| f.0),
                "kind": reach_kind_slug(h.kind),
                "severity": reach_sev_slug(h.severity),
                "measured_value_mm": h.measured_value_mm,
                "limit_value_mm": h.limit_value_mm,
                "detail": h.detail,
            })
        })
        .collect();
    let edge_issues: Vec<Value> = result
        .highlight_edges
        .iter()
        .map(|h| {
            json!({
                "edge_id": h.edge_id.map(|e| e.0),
                "kind": reach_kind_slug(h.kind),
                "severity": reach_sev_slug(h.severity),
                "measured_value_mm": h.measured_value_mm,
                "limit_value_mm": h.limit_value_mm,
                "detail": h.detail,
            })
        })
        .collect();

    let total_issues = result.tight_corner_count
        + result.narrow_slot_count
        + result.flute_exceeded_count
        + result.stickout_exceeded_count;
    Ok(json!({
        "setup_id": setup.id,
        "tool_id": tool.id.0,
        "tool_name": tool.name,
        "tool_diameter_mm": result.tool_diameter_mm,
        "tool_flute_length_mm": result.tool_flute_length_mm,
        "tool_effective_reach_mm": result.tool_effective_reach_mm,
        "tool_stickout_length_mm": result.tool_stickout_length_mm,
        "min_internal_radius_mm": result.min_internal_radius_mm,
        "has_sharp_internal_corners": result.has_sharp_internal_corners,
        "max_feature_depth_mm": result.max_feature_depth_mm,
        "amber_count": result.amber_count,
        "crimson_count": result.crimson_count,
        "tight_corner_count": result.tight_corner_count,
        "narrow_slot_count": result.narrow_slot_count,
        "flute_exceeded_count": result.flute_exceeded_count,
        "stickout_exceeded_count": result.stickout_exceeded_count,
        "issue_counts": {
            "tight_corner": result.tight_corner_count,
            "narrow_slot_blocked": result.narrow_slot_count,
            "exceeds_flute_length": result.flute_exceeded_count,
            "exceeds_stickout": result.stickout_exceeded_count,
            "total": total_issues,
        },
        "has_critical_issues": result.crimson_count > 0,
        "face_issues": face_issues,
        "edge_issues": edge_issues,
    }))
}

fn reach_kind_slug(k: ReachIssueKind) -> &'static str {
    match k {
        ReachIssueKind::TightCorner => "tight_corner",
        ReachIssueKind::NarrowSlotBlocked => "narrow_slot_blocked",
        ReachIssueKind::ExceedsFluteLength => "exceeds_flute_length",
        ReachIssueKind::ExceedsStickout => "exceeds_stickout",
    }
}

fn reach_sev_slug(s: ReachSeverity) -> &'static str {
    match s {
        ReachSeverity::Warning => "warning",
        ReachSeverity::Critical => "critical",
    }
}
