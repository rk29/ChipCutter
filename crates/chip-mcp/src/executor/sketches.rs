//! 2D vector import (`cad_import_2d`) and 2D Sketch Layer CRUD, typography, parametric entities,
//! & affine layer transforms (`sketch_list`, `sketch_manage`) — routed exclusively through D6
//! [`ProjectCommand`]s on [`ProjectSession::execute_with_context`] with `QueryContext::custom_fonts`.

use std::sync::Arc;

use chip_cad::FaceId;
use chip_cam::{cad_binding_to_sketch_face, extract_selection_features_with_sketches};
use chip_math::{ArcPolyline2D, ArcSegment2D, DVec2, EvalContext, ParamLength};
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, SketchEntityInsert,
    ToolpathCache, compute_sha256_hex,
};
use chip_sketch::{
    CustomFontMap, DxfImportOptions, FaceSketchOriginMode, HersheyFontKind, PointPatternSpec,
    PolygonSizingMode, RectAnchorMode, SketchAnchor, SketchEntity, SketchEntityEntry,
    SketchFontSource, SketchLayer, SketchPlaneRef, SketchTextSpec, SketchTransform2D,
    SketchTransformAnchor, SlotLengthMode, SvgImportOptions, TextHAlign, TextVAlign,
    VectorImportUnits, import_dxf_path, import_svg_path,
};
use chip_tools::default_starter_tool_library;
use serde_json::{Value, json};

use super::{
    LoadedCadAssets, McpSessionContext, arg_bool, arg_param_length, arg_str, arg_u32, arg_usize,
    build_command_query_context, find_setup_index, find_sketch_index,
    project_cad::{portable_path_for_session, resolve_input_asset_path},
    req_str,
    workholding_helpers::{explicit_string_arg, opt_f64_strict},
};

fn bbox_2d_to_json(bbox: Option<chip_math::Aabb2>) -> Value {
    match bbox {
        Some(b) if b.is_valid() => json!({
            "min_x": b.min.x,
            "min_y": b.min.y,
            "max_x": b.max.x,
            "max_y": b.max.y,
            "width_mm": b.size().x,
            "height_mm": b.size().y,
        }),
        _ => Value::Null,
    }
}

fn bounds_array_to_json(bounds: Option<[f64; 4]>) -> Value {
    match bounds {
        Some([min_x, min_y, max_x, max_y]) => json!({
            "min_x": min_x,
            "min_y": min_y,
            "max_x": max_x,
            "max_y": max_y,
            "width_mm": max_x - min_x,
            "height_mm": max_y - min_y,
        }),
        None => Value::Null,
    }
}

fn sketch_eval_context_for_setup(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    setup_idx: usize,
) -> EvalContext {
    let composed = assets
        .composed_setup_cad(project, setup_idx)
        .unwrap_or_else(|_| assets.primary_cad().clone());
    if let Some(setup) = project.setups.get(setup_idx)
        && let Ok(resolved) =
            setup.resolve_with_sketches(&composed, &project.sketches, project.display_units)
    {
        return resolved.eval_context(project.display_units);
    }
    EvalContext::new(project.display_units)
}

fn sketch_eval_context_for_sketch(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    sketch_idx: usize,
) -> EvalContext {
    let target_setup = project.sketches[sketch_idx].anchor.setup_id();
    let setup_idx = project
        .setups
        .iter()
        .position(|s| s.id == target_setup)
        .unwrap_or(0);
    sketch_eval_context_for_setup(project, assets, setup_idx)
}

fn find_entity_index(sketch: &SketchLayer, filter: &str) -> Result<usize, String> {
    let raw = filter.trim();
    if let Some(i) = sketch
        .entities
        .iter()
        .position(|e| e.id.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Some(i) = sketch
        .entities
        .iter()
        .position(|e| e.name.eq_ignore_ascii_case(raw))
    {
        return Ok(i);
    }
    if let Ok(i) = raw.parse::<usize>()
        && i < sketch.entities.len()
    {
        return Ok(i);
    }
    Err(format!("entity '{raw}' not found"))
}

fn resolve_reorder_slot(
    args: &Value,
    from_idx: usize,
    count: usize,
    entity_label: &str,
) -> Result<usize, String> {
    if let Some(slot) = arg_usize(args, "to_slot") {
        return Ok(slot);
    }
    let to = arg_usize(args, "to_index").ok_or_else(|| {
        format!("reorder requires integer 'to_index' or 'to_slot' for {entity_label}")
    })?;
    if to >= count {
        return Err(format!(
            "to_index {to} out of range ({count} {entity_label}(s))"
        ));
    }
    Ok(if to > from_idx { to + 1 } else { to })
}

fn build_planar_face_anchor(
    project: &ProjectDocument,
    assets: &LoadedCadAssets,
    setup_idx: usize,
    face_id: u32,
    eval_ctx: &EvalContext,
    args: &Value,
) -> Result<SketchAnchor, String> {
    let setup_id = project.setups[setup_idx].id.clone();
    let composed = assets.composed_setup_cad(project, setup_idx)?;
    let binding = composed
        .bind_face(FaceId(face_id))
        .or_else(|| assets.primary_cad().bind_face(FaceId(face_id)))
        .ok_or_else(|| format!("planar face #{face_id} not found in loaded CAD model"))?;
    let origin_mode = match arg_str(args, "origin_mode")
        .unwrap_or("face_centroid")
        .trim()
        .to_ascii_lowercase()
        .replace('-', "_")
        .as_str()
    {
        "face_centroid" | "centroid" => FaceSketchOriginMode::FaceCentroid,
        "setup_wcs_projected" | "wcs_projected" | "projected" => {
            FaceSketchOriginMode::SetupWcsProjected
        }
        other => {
            return Err(format!(
                "invalid origin_mode '{other}'; expected 'face_centroid' or 'setup_wcs_projected'"
            ));
        }
    };
    Ok(SketchAnchor::PlanarFace {
        setup_id,
        face_binding: cad_binding_to_sketch_face(&binding),
        origin_mode,
        x_axis_clock_deg: opt_f64_strict(args, "x_axis_clock_deg")?.unwrap_or(0.0),
        z_offset: arg_param_length(args, "z_offset_mm", eval_ctx)?
            .unwrap_or_else(|| ParamLength::from_mm(0.0)),
    })
}

fn parse_sketch_transform_args(args: &Value) -> Result<SketchTransform2D, String> {
    let base_scale = opt_f64_strict(args, "scale")?.unwrap_or(1.0);
    let sx = opt_f64_strict(args, "scale_x")?.unwrap_or(base_scale);
    let sy = opt_f64_strict(args, "scale_y")?.unwrap_or(base_scale);
    let anchor = match arg_str(args, "anchor")
        .unwrap_or("group_center")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "group_center" | "group-center" | "center" => SketchTransformAnchor::GroupCenter,
        "origin" | "wcs_origin" | "wcs-origin" => SketchTransformAnchor::Origin,
        other => {
            return Err(format!(
                "invalid anchor '{other}'; expected 'group_center' or 'origin'"
            ));
        }
    };
    Ok(SketchTransform2D {
        scale_xy: (sx, sy),
        fit_width_mm: opt_f64_strict(args, "fit_width_mm")?,
        fit_height_mm: opt_f64_strict(args, "fit_height_mm")?,
        rotation_deg: opt_f64_strict(args, "rotation_deg")?.unwrap_or(0.0),
        translate_mm: (
            opt_f64_strict(args, "dx_mm")?.unwrap_or(0.0),
            opt_f64_strict(args, "dy_mm")?.unwrap_or(0.0),
        ),
        center_at_origin: arg_bool(args, "center_origin").unwrap_or(false),
        anchor,
    })
}

struct AddedEntityResult {
    sketch_id: String,
    entity_id: String,
    entity_idx: usize,
    region_count: usize,
    invalidated_setup_ids: Vec<String>,
    invalidated_op_ids: Vec<String>,
}

fn execute_add_entity(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    sketch_idx: usize,
    entry: SketchEntityEntry,
    extra_font: Option<(String, String, Vec<u8>)>,
) -> Result<AddedEntityResult, String> {
    let mut custom_fonts: CustomFontMap =
        session.doc().load_custom_fonts(ctx.project_dir.as_deref());
    if let Some((path_key, sha256, bytes)) = extra_font {
        let arc_buf = Arc::new(bytes);
        custom_fonts.insert(path_key, Arc::clone(&arc_buf));
        if !sha256.is_empty() {
            custom_fonts.insert(sha256, arc_buf);
        }
    }
    let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
    let out = session
        .execute_with_context(
            ProjectCommand::AddSketchEntity {
                sketch_idx,
                entity: SketchEntityInsert::Entry {
                    entry: Box::new(entry),
                },
                undo_label: None,
            },
            &qctx,
        )
        .map_err(|e| e.to_string())?;
    let CommandOutcome::SketchEntityAdded {
        sketch_id,
        entity_idx,
        entity_id,
        region_count,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = out
    else {
        unreachable!("AddSketchEntity always yields SketchEntityAdded");
    };
    Ok(AddedEntityResult {
        sketch_id,
        entity_id,
        entity_idx,
        region_count,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

fn added_entity_json(res: AddedEntityResult) -> Value {
    json!({
        "sketch_id": res.sketch_id,
        "entity_id": res.entity_id,
        "entity_idx": res.entity_idx,
        "region_count": res.region_count,
        "invalidated_setup_ids": res.invalidated_setup_ids,
        "invalidated_op_ids": res.invalidated_op_ids,
    })
}

pub(crate) fn tool_cad_import_2d(
    session: &mut ProjectSession,
    assets: &mut LoadedCadAssets,
    cache: &mut ToolpathCache,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let path = resolve_input_asset_path(ctx, req_str(args, "path")?);
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let thickness = opt_f64_strict(args, "sheet_thickness_mm")?
        .unwrap_or(12.0)
        .max(0.5);
    let units_override = match arg_str(args, "units") {
        Some("in") => VectorImportUnits::Inches,
        Some("mm") => VectorImportUnits::Millimeters,
        Some("cm") => VectorImportUnits::Centimeters,
        Some("auto_in") => VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        },
        Some("auto") | None => VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Millimeter,
        },
        Some(other) => {
            return Err(format!(
                "invalid units '{other}'; expected 'mm', 'in', 'cm', 'auto', or 'auto_in'"
            ));
        }
    };
    let join_tol_mm = opt_f64_strict(args, "join_tol_mm")?;
    let svg_dpi = opt_f64_strict(args, "svg_dpi")?;
    let stored_path = portable_path_for_session(ctx, &path);

    let mut available_layers: Option<Vec<String>> = None;
    let mut detected_dxf_units: Option<String> = None;
    let mut unit_scale_to_mm: Option<f64> = None;
    let mut canvas_size_mm: Option<[f64; 2]> = None;
    let mut scale_description: Option<String> = None;

    let mut sketch = match ext.as_str() {
        "dxf" => {
            let mut opts = DxfImportOptions {
                source_path: Some(stored_path),
                units: units_override,
                ..DxfImportOptions::default()
            };
            if let Some(jt) = join_tol_mm {
                if !jt.is_finite() || jt < 0.0 {
                    return Err("join_tol_mm must be finite and >= 0".to_string());
                }
                opts.join_tolerance_mm = jt;
            }
            let rep = import_dxf_path(&path, opts)
                .map_err(|e| format!("failed to import DXF '{}': {e}", path.display()))?;
            available_layers = Some(rep.available_layers);
            detected_dxf_units = Some(rep.detected_dxf_units);
            unit_scale_to_mm = Some(rep.unit_scale_to_mm);
            rep.sketch
        }
        "svg" => {
            let svg_units = match arg_str(args, "units") {
                Some("in") => Some(VectorImportUnits::Inches),
                Some("mm") => Some(VectorImportUnits::Millimeters),
                Some("cm") => Some(VectorImportUnits::Centimeters),
                _ => None,
            };
            let mut opts = SvgImportOptions {
                source_path: Some(stored_path),
                units_override: svg_units,
                ..SvgImportOptions::default()
            };
            if let Some(dpi) = svg_dpi {
                if !dpi.is_finite() || dpi <= 0.0 {
                    return Err("svg_dpi must be finite and > 0".to_string());
                }
                opts.svg_dpi = dpi;
            }
            if let Some(jt) = join_tol_mm {
                if !jt.is_finite() || jt < 0.0 {
                    return Err("join_tol_mm must be finite and >= 0".to_string());
                }
                opts.join_tolerance_mm = jt;
            }
            let rep = import_svg_path(&path, opts)
                .map_err(|e| format!("failed to import SVG '{}': {e}", path.display()))?;
            canvas_size_mm = Some([rep.canvas_size_mm.x, rep.canvas_size_mm.y]);
            scale_description = Some(rep.scale_description);
            rep.sketch
        }
        _ => {
            return Err(format!(
                "unsupported 2D vector extension '.{ext}'; expected .dxf or .svg"
            ));
        }
    };

    let scale_opt = opt_f64_strict(args, "scale")?;
    let fit_w_opt = opt_f64_strict(args, "fit_width_mm")?;
    let fit_h_opt = opt_f64_strict(args, "fit_height_mm")?;
    let center_origin = arg_bool(args, "center_origin").unwrap_or(false);
    let rotation_deg = opt_f64_strict(args, "rotation_deg")?.unwrap_or(0.0);
    let initial_transform = if scale_opt.is_some()
        || fit_w_opt.is_some()
        || fit_h_opt.is_some()
        || center_origin
        || rotation_deg.abs() > 1e-9
    {
        let s = scale_opt.unwrap_or(1.0);
        Some(SketchTransform2D {
            scale_xy: (s, s),
            fit_width_mm: fit_w_opt,
            fit_height_mm: fit_h_opt,
            rotation_deg,
            translate_mm: (0.0, 0.0),
            center_at_origin: center_origin,
            anchor: SketchTransformAnchor::GroupCenter,
        })
    } else {
        None
    };

    if let Some(sname) = explicit_string_arg(args, "sketch_name")? {
        sketch.name = sname;
    }
    // Leave ID empty unless explicitly requested so `AddSketch` allocates a collision-free ID.
    sketch.id = explicit_string_arg(args, "id")?.unwrap_or_default();
    sketch.cut_depth_default = ParamLength::from_mm(thickness);

    let new_project = arg_bool(args, "new_project").unwrap_or(false);
    let outcome = if new_project {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported 2D Sheet");
        let tools = default_starter_tool_library().tools;
        let fresh_doc = ProjectDocument::new_pure_2d_sheet(
            name,
            thickness,
            chip_math::DisplayUnit::Millimeter,
            &tools,
        );
        let setup_idx = find_setup_index(&fresh_doc, arg_str(args, "setup"))?;
        let setup_id = fresh_doc.setups[setup_idx].id.clone();
        sketch.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        let mut staged = ProjectSession::new(fresh_doc);
        let empty_assets = LoadedCadAssets::default();
        let custom_fonts = staged.doc().load_custom_fonts(ctx.project_dir.as_deref());
        let qctx = build_command_query_context(&empty_assets, ctx, None, Some(&custom_fonts));
        let out = staged
            .execute_with_context(
                ProjectCommand::AddSketch {
                    sketch: Box::new(sketch),
                    initial_transform,
                    undo_label: Some("Import 2D Vector Sketch".to_string()),
                },
                &qctx,
            )
            .map_err(|e| format!("failed to import 2D drawing: {e}"))?;
        session.replace_document(staged.into_document());
        *assets = LoadedCadAssets::default();
        *cache = ToolpathCache::new(256);
        out
    } else {
        let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
        let setup_id = session.doc().setups[setup_idx].id.clone();
        sketch.anchor = SketchAnchor::SetupXy {
            setup_id,
            plane_ref: SketchPlaneRef::StockTop,
            z_offset: ParamLength::from_mm(0.0),
        };
        let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
        let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
        session
            .execute_with_context(
                ProjectCommand::AddSketch {
                    sketch: Box::new(sketch),
                    initial_transform,
                    undo_label: Some("Import 2D Vector Sketch".to_string()),
                },
                &qctx,
            )
            .map_err(|e| format!("failed to import 2D drawing: {e}"))?
    };

    let CommandOutcome::SketchAdded {
        sketch_idx,
        sketch_id,
        name: sketch_name,
        region_count,
        entity_count,
        bounds_mm,
    } = outcome
    else {
        unreachable!("AddSketch always yields SketchAdded");
    };

    let source_path = session.doc().sketches[sketch_idx]
        .source_asset
        .as_ref()
        .map(|a| a.path.clone());
    let mut summary = json!({
        "sketch_id": sketch_id,
        "sketch_name": sketch_name,
        "sketch_idx": sketch_idx,
        "source_path": source_path,
        "entity_count": entity_count,
        "region_count": region_count,
        "bounding_box_2d": bounds_array_to_json(bounds_mm),
    });
    if let Some(map) = summary.as_object_mut() {
        if let Some(layers) = available_layers {
            map.insert("available_layers".to_string(), json!(layers));
        }
        if let Some(det) = detected_dxf_units {
            map.insert("detected_dxf_units".to_string(), json!(det));
        }
        if let Some(scale) = unit_scale_to_mm {
            map.insert("unit_scale_to_mm".to_string(), json!(scale));
        }
        if let Some(cs) = canvas_size_mm {
            map.insert("canvas_size_mm".to_string(), json!(cs));
        }
        if let Some(sd) = scale_description {
            map.insert("scale_description".to_string(), json!(sd));
        }
    }
    Ok(summary)
}

pub(crate) fn tool_sketch_list(project: &ProjectDocument) -> Result<Value, String> {
    let list: Vec<Value> = project
        .sketches
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "visible": s.visible,
                "entity_count": s.entities.len(),
                "region_count": s.regions.len(),
                "cut_depth_mm": s.cut_depth_default.value_mm,
                "anchor": s.anchor,
            })
        })
        .collect();
    Ok(json!({ "sketches": list }))
}

pub(crate) fn tool_sketch_manage(
    session: &mut ProjectSession,
    assets: &LoadedCadAssets,
    ctx: &McpSessionContext,
    args: &Value,
) -> Result<Value, String> {
    let action = req_str(args, "action")?;
    let eval_ctx = {
        let project = session.doc();
        if let Some(sk_sel) = arg_str(args, "sketch")
            && let Ok(si) = find_sketch_index(project, sk_sel)
        {
            sketch_eval_context_for_sketch(project, assets, si)
        } else if let Ok(setup_idx) = find_setup_index(project, arg_str(args, "setup")) {
            sketch_eval_context_for_setup(project, assets, setup_idx)
        } else {
            EvalContext::new(project.display_units)
        }
    };
    let sub_layer_opt = arg_str(args, "sub_layer").map(ToOwned::to_owned);

    match action {
        "list" => tool_sketch_list(session.doc()),
        "inspect" => {
            let project = session.doc();
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let custom_fonts = project.load_custom_fonts(ctx.project_dir.as_deref());
            let sk = &project.sketches[si];
            Ok(json!({
                "id": sk.id,
                "name": sk.name,
                "visible": sk.visible,
                "anchor": sk.anchor,
                "cut_depth_mm": sk.cut_depth_default.value_mm,
                "bounding_box_2d": bbox_2d_to_json(sk.bounding_box_2d_with_fonts(Some(&custom_fonts))),
                "entities": sk.entities.iter().map(|e| json!({
                    "id": e.id,
                    "name": e.name,
                    "sub_layer": e.sub_layer,
                    "is_construction": e.is_construction,
                })).collect::<Vec<_>>(),
                "regions": sk.regions.iter().map(|r| json!({
                    "id": r.id,
                    "island_count": r.islands_cw.len(),
                })).collect::<Vec<_>>(),
            }))
        }
        "extract_features" => {
            let project = session.doc();
            let si = find_sketch_index(project, req_str(args, "sketch")?)?;
            let setup_idx = find_setup_index(project, arg_str(args, "setup"))?;
            let composed_doc = assets.composed_setup_cad(project, setup_idx)?;
            let resolved = project.setups[setup_idx]
                .resolve_with_sketches(&composed_doc, &project.sketches, project.display_units)
                .map_err(|e| format!("failed to resolve setup: {e}"))?;
            let sel = vec![chip_cam::GeometrySelectionItem::SketchLayerAll {
                sketch_id: project.sketches[si].id.clone(),
                sub_layer: None,
                reverse: false,
                side_flip: false,
            }];
            match extract_selection_features_with_sketches(
                &composed_doc,
                &project.sketches,
                &resolved,
                &sel,
            ) {
                Ok(summary) => Ok(json!({
                    "aligned": true,
                    "sketch_id": project.sketches[si].id,
                    "feature_count": summary.features.len(),
                    "inferred_top_z_wcs": summary.inferred_top_z_wcs,
                    "inferred_bottom_z_wcs": summary.inferred_bottom_z_wcs,
                })),
                Err(chip_cam::CamError::SketchNotAlignedWithSetupZ { sketch_name, cos_z }) => {
                    Ok(json!({
                        "aligned": false,
                        "sketch_id": project.sketches[si].id,
                        "setup_id": project.setups[setup_idx].id,
                        "sketch_name": sketch_name,
                        "cos_z": cos_z,
                        "error_kind": "sketch_not_aligned_with_setup_z",
                    }))
                }
                Err(e) => Err(format!("feature extraction failed: {e}")),
            }
        }
        "create" | "add_sketch" => {
            let setup_idx = find_setup_index(session.doc(), arg_str(args, "setup"))?;
            let setup_id = session.doc().setups[setup_idx].id.clone();
            let id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let name = match explicit_string_arg(args, "name")? {
                Some(explicit) => explicit,
                None => format!("Sketch {}", session.doc().sketches.len() + 1),
            };
            let mut sk = SketchLayer::new(id, name, setup_id.clone());
            if let Some(vis) = arg_bool(args, "visible") {
                sk.visible = vis;
            }
            if let Some(depth) = arg_param_length(args, "cut_depth_mm", &eval_ctx)? {
                sk.cut_depth_default = depth;
            }
            if let Some(face_id) = arg_u32(args, "face_id") {
                sk.anchor = build_planar_face_anchor(
                    session.doc(),
                    assets,
                    setup_idx,
                    face_id,
                    &eval_ctx,
                    args,
                )?;
            } else if let Some(z_off) = arg_param_length(args, "z_offset_mm", &eval_ctx)? {
                sk.anchor = SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref: SketchPlaneRef::StockTop,
                    z_offset: z_off,
                };
            }
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::AddSketch {
                        sketch: Box::new(sk),
                        initial_transform: None,
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchAdded {
                sketch_idx,
                sketch_id,
                name,
                region_count,
                entity_count,
                ..
            } = out
            else {
                unreachable!("AddSketch always yields SketchAdded");
            };
            Ok(json!({
                "created_sketch_id": sketch_id,
                "sketch_id": sketch_id,
                "sketch_idx": sketch_idx,
                "name": name,
                "entity_count": entity_count,
                "region_count": region_count,
            }))
        }
        "update_sketch" | "rename" | "rename_sketch" | "set_visibility" | "rebind_face" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let name = explicit_string_arg(args, "name")?;
            let visible = arg_bool(args, "visible");
            let cut_depth_default = arg_param_length(args, "cut_depth_mm", &eval_ctx)?;
            let anchor =
                if action == "rebind_face" || args.get("face_id").is_some_and(|v| !v.is_null()) {
                    let face_id = arg_u32(args, "face_id")
                        .ok_or_else(|| "rebind_face requires integer 'face_id'".to_string())?;
                    let setup_idx = if let Some(sf) = arg_str(args, "setup") {
                        find_setup_index(session.doc(), Some(sf))?
                    } else {
                        let existing_sid = session.doc().sketches[sketch_idx].anchor.setup_id();
                        session
                            .doc()
                            .setups
                            .iter()
                            .position(|s| s.id == existing_sid)
                            .unwrap_or(0)
                    };
                    Some(build_planar_face_anchor(
                        session.doc(),
                        assets,
                        setup_idx,
                        face_id,
                        &eval_ctx,
                        args,
                    )?)
                } else if let Some(anchor_val) = args.get("anchor").filter(|v| v.is_object()) {
                    Some(
                        serde_json::from_value::<SketchAnchor>(anchor_val.clone())
                            .map_err(|e| format!("invalid 'anchor' payload: {e}"))?,
                    )
                } else if let Some(z_off) = arg_param_length(args, "z_offset_mm", &eval_ctx)? {
                    let setup_id = if let Some(sf) = arg_str(args, "setup") {
                        let si = find_setup_index(session.doc(), Some(sf))?;
                        session.doc().setups[si].id.clone()
                    } else {
                        session.doc().sketches[sketch_idx]
                            .anchor
                            .setup_id()
                            .to_string()
                    };
                    Some(SketchAnchor::SetupXy {
                        setup_id,
                        plane_ref: SketchPlaneRef::StockTop,
                        z_offset: z_off,
                    })
                } else {
                    None
                };
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::UpdateSketchMetadata {
                        sketch_idx,
                        name,
                        visible,
                        cut_depth_default,
                        anchor,
                        undo_label: None,
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchMetadataUpdated {
                sketch_idx,
                sketch_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("UpdateSketchMetadata always yields SketchMetadataUpdated");
            };
            Ok(json!({
                "sketch_idx": sketch_idx,
                "sketch_id": sketch_id,
                "changed": changed,
                "visible": session.doc().sketches[sketch_idx].visible,
                "name": session.doc().sketches[sketch_idx].name,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "duplicate_sketch" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(ProjectCommand::DuplicateSketch { sketch_idx }, &qctx)
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchDuplicated {
                source_idx,
                new_idx,
                new_sketch_id,
                new_name,
            } = out
            else {
                unreachable!("DuplicateSketch always yields SketchDuplicated");
            };
            Ok(json!({
                "source_idx": source_idx,
                "new_idx": new_idx,
                "new_sketch_id": new_sketch_id,
                "name": new_name,
            }))
        }
        "remove_sketch" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let out = session
                .execute(ProjectCommand::RemoveSketch { sketch_idx })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchRemoved {
                removed_sketch_id,
                removed_name,
                remaining_sketches,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("RemoveSketch always yields SketchRemoved");
            };
            Ok(json!({
                "removed_sketch_id": removed_sketch_id,
                "removed_name": removed_name,
                "remaining_sketches": remaining_sketches,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "reorder_sketch" => {
            let from_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let count = session.doc().sketches.len();
            let to_slot = resolve_reorder_slot(args, from_idx, count, "sketch")?;
            let out = session
                .execute(ProjectCommand::ReorderSketch { from_idx, to_slot })
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchReordered {
                from_idx,
                to_idx,
                changed,
            } = out
            else {
                unreachable!("ReorderSketch always yields SketchReordered");
            };
            Ok(json!({
                "from_idx": from_idx,
                "to_idx": to_idx,
                "changed": changed,
            }))
        }
        "transform" | "transform_layer" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let xform = parse_sketch_transform_args(args)?;
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::TransformSketchLayer {
                        sketch_idx,
                        transform: xform,
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| format!("sketch transform failed: {e}"))?;
            let CommandOutcome::SketchLayerTransformed {
                sketch_id,
                entity_count,
                region_count,
                bounds_mm,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("TransformSketchLayer always yields SketchLayerTransformed");
            };
            Ok(json!({
                "sketch_id": sketch_id,
                "bounding_box_2d": bounds_array_to_json(Some(bounds_mm)),
                "entity_count": entity_count,
                "region_count": region_count,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "add_entity" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let entry = if let Some(entry_val) = args.get("entry") {
                serde_json::from_value::<SketchEntityEntry>(entry_val.clone())
                    .map_err(|e| format!("invalid 'entry' payload: {e}"))?
            } else if let Some(ent_val) = args.get("entity_spec").or_else(|| args.get("entity")) {
                let entity = serde_json::from_value::<SketchEntity>(ent_val.clone())
                    .map_err(|e| format!("invalid 'entity' payload: {e}"))?;
                SketchEntityEntry {
                    id: explicit_string_arg(args, "id")?.unwrap_or_default(),
                    name: explicit_string_arg(args, "name")?
                        .unwrap_or_else(|| entity.kind_label().to_string()),
                    sub_layer: sub_layer_opt,
                    is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                    entity,
                }
            } else {
                return Err("add_entity requires 'entry' or 'entity' JSON object".to_string());
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_rect" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let width = arg_param_length(args, "width", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(50.0));
            let height = arg_param_length(args, "height", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(30.0));
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let cr = arg_param_length(args, "corner_radius", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let anchor = match arg_str(args, "anchor").unwrap_or("center") {
                "front_left" | "front-left" | "bottom_left" | "bottom-left" => {
                    RectAnchorMode::FrontLeft
                }
                _ => RectAnchorMode::Center,
            };
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let ent_name = match explicit_string_arg(args, "name")? {
                Some(n) => n,
                None => format!(
                    "Rectangle {}",
                    session.doc().sketches[si].entities.len() + 1
                ),
            };
            let entry = SketchEntityEntry {
                id: ent_id,
                name: ent_name,
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::Rectangle {
                    anchor,
                    x,
                    y,
                    width,
                    height,
                    corner_radius: cr,
                    rotation_deg: opt_f64_strict(args, "rotation_deg")?.unwrap_or(0.0),
                },
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_circle" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let diameter = arg_param_length(args, "diameter", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let ent_name = match explicit_string_arg(args, "name")? {
                Some(n) => n,
                None => format!("Circle {}", session.doc().sketches[si].entities.len() + 1),
            };
            let entry = SketchEntityEntry {
                id: ent_id,
                name: ent_name,
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::new_circle(x, y, diameter),
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_slot" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let length = arg_param_length(args, "length", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(24.0));
            let width = arg_param_length(args, "width", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(8.0));
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?.unwrap_or_else(|| "Slot".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::Slot {
                    mode: SlotLengthMode::OverallLength,
                    x,
                    y,
                    length,
                    width,
                    angle_deg: opt_f64_strict(args, "angle_deg")?.unwrap_or(0.0),
                },
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_polygon" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let sides = arg_u32(args, "sides").unwrap_or(6).max(3);
            let diameter = arg_param_length(args, "diameter", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(20.0));
            let cr = arg_param_length(args, "corner_radius", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?.unwrap_or_else(|| "Polygon".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::RegularPolygon {
                    center_x: x,
                    center_y: y,
                    sides,
                    sizing: PolygonSizingMode::AcrossFlats,
                    diameter,
                    corner_radius: cr,
                    rotation_deg: opt_f64_strict(args, "rotation_deg")?.unwrap_or(0.0),
                },
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_polyline" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let polyline = if let Some(poly_val) = args.get("polyline") {
                serde_json::from_value::<ArcPolyline2D>(poly_val.clone())
                    .map_err(|e| format!("invalid 'polyline' payload: {e}"))?
            } else {
                let raw_pts = args
                    .get("points")
                    .and_then(Value::as_array)
                    .ok_or_else(|| {
                        "add_polyline requires 'points' array of [x, y] pairs or 'polyline' object"
                            .to_string()
                    })?;
                if raw_pts.len() < 2 {
                    return Err("add_polyline requires at least 2 points".to_string());
                }
                let mut pts = Vec::with_capacity(raw_pts.len());
                for pt in raw_pts {
                    let pair = pt
                        .as_array()
                        .ok_or_else(|| "each point must be [x, y]".to_string())?;
                    if pair.len() != 2 {
                        return Err("each point must have exactly 2 numbers [x, y]".to_string());
                    }
                    let x = pair[0].as_f64().ok_or_else(|| "invalid x".to_string())?;
                    let y = pair[1].as_f64().ok_or_else(|| "invalid y".to_string())?;
                    pts.push(DVec2::new(x, y));
                }
                let closed = arg_bool(args, "closed").unwrap_or(false);
                let mut segments = Vec::new();
                for win in pts.windows(2) {
                    segments.push(ArcSegment2D::Line {
                        start: win[0],
                        end: win[1],
                    });
                }
                if closed && pts.len() >= 3 && pts[0].distance(pts[pts.len() - 1]) > 1e-6 {
                    segments.push(ArcSegment2D::Line {
                        start: pts[pts.len() - 1],
                        end: pts[0],
                    });
                }
                ArcPolyline2D { segments, closed }
            };
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?.unwrap_or_else(|| "Polyline".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::Polyline {
                    polyline,
                    translate_x: ParamLength::from_mm(0.0),
                    translate_y: ParamLength::from_mm(0.0),
                    scale: 1.0,
                    rotation_deg: 0.0,
                },
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_linear_grid" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let origin_x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let origin_y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let count_x = arg_u32(args, "count_x").unwrap_or(2).clamp(1, 256);
            let count_y = arg_u32(args, "count_y").unwrap_or(2).clamp(1, 256);
            let spacing_x = arg_param_length(args, "spacing_x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let spacing_y = arg_param_length(args, "spacing_y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let angle_deg = opt_f64_strict(args, "angle_deg")?.unwrap_or(0.0);
            let hole_diameter = match arg_param_length(args, "hole_diameter", &eval_ctx)? {
                Some(v) => v,
                None => arg_param_length(args, "diameter", &eval_ctx)?
                    .unwrap_or_else(|| ParamLength::from_mm(5.0)),
            };
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?
                    .unwrap_or_else(|| "Linear Hole Grid".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::PointPattern(PointPatternSpec::LinearGrid {
                    origin_x,
                    origin_y,
                    count_x,
                    count_y,
                    spacing_x,
                    spacing_y,
                    angle_deg,
                    hole_diameter,
                }),
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_bolt_circle" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let x = arg_param_length(args, "x", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let y = arg_param_length(args, "y", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(0.0));
            let bcd = arg_param_length(args, "bcd", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(40.0));
            let hole_d = match arg_param_length(args, "hole_diameter", &eval_ctx)? {
                Some(v) => v,
                None => arg_param_length(args, "diameter", &eval_ctx)?
                    .unwrap_or_else(|| ParamLength::from_mm(5.0)),
            };
            let count = arg_u32(args, "count").unwrap_or(4).max(1);
            let start_angle_deg = opt_f64_strict(args, "start_angle_deg")?.unwrap_or(0.0);
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?
                    .unwrap_or_else(|| "Bolt Circle".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::PointPattern(PointPatternSpec::BoltCircle {
                    center_x: x,
                    center_y: y,
                    bolt_circle_diameter: bcd,
                    hole_diameter: hole_d,
                    count,
                    start_angle_deg,
                }),
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, None)?;
            Ok(added_entity_json(res))
        }
        "add_text" => {
            let si = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let content = req_str(args, "text")?.to_string();
            let height = arg_param_length(args, "height", &eval_ctx)?
                .unwrap_or_else(|| ParamLength::from_mm(10.0));
            let font_raw = arg_str(args, "font").unwrap_or("sans_bold");
            let mut extra_font: Option<(String, String, Vec<u8>)> = None;
            let font = if let Some(custom_path) = font_raw.strip_prefix('@') {
                let resolved_path = resolve_input_asset_path(ctx, custom_path);
                let bytes = std::fs::read(&resolved_path)
                    .or_else(|_| std::fs::read(custom_path))
                    .map_err(|e| format!("failed to read custom font '{custom_path}': {e}"))?;
                chip_sketch::validate_ttf_font_bytes(&bytes, 0).map_err(|e| {
                    format!("corrupt or unsupported custom font '{custom_path}': {e}")
                })?;
                let sha256 = compute_sha256_hex(&bytes);
                let stored = custom_path.to_string();
                extra_font = Some((stored.clone(), sha256.clone(), bytes));
                SketchFontSource::CustomFile {
                    path: stored,
                    sha256,
                    face_index: 0,
                }
            } else {
                match font_raw
                    .trim()
                    .to_ascii_lowercase()
                    .replace('-', "_")
                    .as_str()
                {
                    "hershey_simplex" => SketchFontSource::Hershey {
                        font: HersheyFontKind::SimplexSans,
                    },
                    "hershey_duplex" => SketchFontSource::Hershey {
                        font: HersheyFontKind::DuplexRoman,
                    },
                    "hershey_mono" => SketchFontSource::Hershey {
                        font: HersheyFontKind::Mono,
                    },
                    "hershey_script" => SketchFontSource::Hershey {
                        font: HersheyFontKind::Script,
                    },
                    _ => SketchFontSource::BuiltinSansBold,
                }
            };
            let h_align = match arg_str(args, "h_align").unwrap_or("left") {
                "center" => TextHAlign::Center,
                "right" => TextHAlign::Right,
                _ => TextHAlign::Left,
            };
            let v_align = match arg_str(args, "v_align").unwrap_or("baseline") {
                "middle" => TextVAlign::Middle,
                "top" => TextVAlign::Top,
                _ => TextVAlign::Baseline,
            };
            let ent_id = explicit_string_arg(args, "id")?.unwrap_or_default();
            let mut spec = SketchTextSpec {
                content,
                font,
                cap_height: height,
                h_align,
                v_align,
                ..SketchTextSpec::default()
            };
            if let Some(x) = arg_param_length(args, "x", &eval_ctx)? {
                spec.x = x;
            }
            if let Some(y) = arg_param_length(args, "y", &eval_ctx)? {
                spec.y = y;
            }
            if let Some(rot) = opt_f64_strict(args, "rotation_deg")? {
                spec.rotation_deg = rot;
            }
            if let Some(spacing) = arg_param_length(args, "letter_spacing", &eval_ctx)? {
                spec.letter_spacing = spacing;
            }
            if let Some(mirror_x) = arg_bool(args, "mirror_x") {
                spec.mirror_x = mirror_x;
            }
            let entry = SketchEntityEntry {
                id: ent_id,
                name: explicit_string_arg(args, "name")?.unwrap_or_else(|| "Text".to_string()),
                sub_layer: sub_layer_opt,
                is_construction: arg_bool(args, "is_construction").unwrap_or(false),
                entity: SketchEntity::Text(spec),
            };
            let res = execute_add_entity(session, assets, ctx, si, entry, extra_font)?;
            Ok(added_entity_json(res))
        }
        "update_entity" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let entity_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let id = explicit_string_arg(args, "new_id")?.or(explicit_string_arg(args, "id")?);
            let name = explicit_string_arg(args, "name")?;
            let sub_layer = args.get("sub_layer").map(|v| {
                if v.is_null() {
                    None
                } else {
                    v.as_str().map(ToOwned::to_owned)
                }
            });
            let is_construction = arg_bool(args, "is_construction");
            let entity = if let Some(ent_val) = args.get("entity_spec").filter(|v| !v.is_null()) {
                Some(Box::new(
                    serde_json::from_value::<SketchEntity>(ent_val.clone())
                        .map_err(|e| format!("invalid 'entity_spec' payload: {e}"))?,
                ))
            } else {
                None
            };
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::UpdateSketchEntity {
                        sketch_idx,
                        entity_idx,
                        id,
                        name,
                        sub_layer,
                        is_construction,
                        entity,
                        undo_label: None,
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityUpdated {
                sketch_id,
                entity_idx,
                entity_id,
                changed,
                region_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("UpdateSketchEntity always yields SketchEntityUpdated");
            };
            Ok(json!({
                "sketch_id": sketch_id,
                "entity_idx": entity_idx,
                "entity_id": entity_id,
                "changed": changed,
                "region_count": region_count,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "move_entity" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let entity_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let dx = opt_f64_strict(args, "dx")?.unwrap_or(0.0);
            let dy = opt_f64_strict(args, "dy")?.unwrap_or(0.0);
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::MoveSketchEntity {
                        sketch_idx,
                        entity_idx,
                        dx,
                        dy,
                        undo_label: None,
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityMoved {
                sketch_id,
                entity_id,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("MoveSketchEntity always yields SketchEntityMoved");
            };
            Ok(json!({
                "moved": true,
                "changed": changed,
                "sketch_id": sketch_id,
                "entity": ent_sel,
                "entity_id": entity_id,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "set_construction" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let entity_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let val = arg_bool(args, "is_construction").unwrap_or(true);
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::UpdateSketchEntity {
                        sketch_idx,
                        entity_idx,
                        id: None,
                        name: None,
                        sub_layer: None,
                        is_construction: Some(val),
                        entity: None,
                        undo_label: Some("Toggle Construction Geometry".to_string()),
                        undo_coalesce_key: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityUpdated {
                sketch_id,
                entity_id,
                changed,
                region_count,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("UpdateSketchEntity always yields SketchEntityUpdated");
            };
            Ok(json!({
                "sketch_id": sketch_id,
                "entity": ent_sel,
                "entity_id": entity_id,
                "is_construction": val,
                "changed": changed,
                "region_count": region_count,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "duplicate_entity" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let entity_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::DuplicateSketchEntity {
                        sketch_idx,
                        entity_idx,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityDuplicated {
                sketch_id,
                source_idx,
                new_idx,
                new_entity_id,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("DuplicateSketchEntity always yields SketchEntityDuplicated");
            };
            Ok(json!({
                "sketch_id": sketch_id,
                "source_idx": source_idx,
                "new_idx": new_idx,
                "new_entity_id": new_entity_id,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "remove_entity" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let entity_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::RemoveSketchEntity {
                        sketch_idx,
                        entity_idx,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityRemoved {
                sketch_id,
                removed_entity_id,
                remaining_entities,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("RemoveSketchEntity always yields SketchEntityRemoved");
            };
            Ok(json!({
                "removed": true,
                "sketch_id": sketch_id,
                "entity": ent_sel,
                "removed_entity_id": removed_entity_id,
                "remaining_entities": remaining_entities,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "reorder_entity" => {
            let sketch_idx = find_sketch_index(session.doc(), req_str(args, "sketch")?)?;
            let ent_sel = req_str(args, "entity")?;
            let from_idx = find_entity_index(&session.doc().sketches[sketch_idx], ent_sel)?;
            let count = session.doc().sketches[sketch_idx].entities.len();
            let to_slot = resolve_reorder_slot(args, from_idx, count, "sketch entity")?;
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::ReorderSketchEntity {
                        sketch_idx,
                        from_idx,
                        to_slot,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchEntityReordered {
                sketch_id,
                from_idx,
                to_idx,
                changed,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } = out
            else {
                unreachable!("ReorderSketchEntity always yields SketchEntityReordered");
            };
            Ok(json!({
                "sketch_id": sketch_id,
                "from_idx": from_idx,
                "to_idx": to_idx,
                "changed": changed,
                "invalidated_setup_ids": invalidated_setup_ids,
                "invalidated_op_ids": invalidated_op_ids,
            }))
        }
        "rebuild" => {
            let sketch_idx = if let Some(sk_sel) = arg_str(args, "sketch") {
                Some(find_sketch_index(session.doc(), sk_sel)?)
            } else {
                None
            };
            let custom_fonts = session.doc().load_custom_fonts(ctx.project_dir.as_deref());
            let qctx = build_command_query_context(assets, ctx, None, Some(&custom_fonts));
            let out = session
                .execute_with_context(
                    ProjectCommand::RebuildSketches {
                        sketch_idx,
                        undo_label: None,
                    },
                    &qctx,
                )
                .map_err(|e| e.to_string())?;
            let CommandOutcome::SketchesRebuilt {
                rebuilt_sketch_ids,
                total_entity_count,
                total_region_count,
                invalidated_setup_ids,
                invalidated_op_ids,
            } = out
            else {
                unreachable!("RebuildSketches always yields SketchesRebuilt");
            };
            if let Some(si) = sketch_idx {
                let sk = &session.doc().sketches[si];
                Ok(json!({
                    "sketch_id": sk.id,
                    "entity_count": sk.entities.len(),
                    "region_count": sk.regions.len(),
                    "rebuilt_sketch_ids": rebuilt_sketch_ids,
                    "invalidated_setup_ids": invalidated_setup_ids,
                    "invalidated_op_ids": invalidated_op_ids,
                }))
            } else {
                Ok(json!({
                    "rebuilt_sketch_ids": rebuilt_sketch_ids,
                    "entity_count": total_entity_count,
                    "region_count": total_region_count,
                    "invalidated_setup_ids": invalidated_setup_ids,
                    "invalidated_op_ids": invalidated_op_ids,
                }))
            }
        }
        other => Err(format!("unsupported sketch_manage action '{other}'")),
    }
}
