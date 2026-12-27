//! 2D DXF/SVG vector import, group transform, and sketch entity editing/rebuild handlers.

use chip_math::ParamLength;
use chip_project::{
    CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession, portable_model_path,
};
use chip_sketch::{
    DxfImportOptions, PointPatternSpec, SketchEntity, SketchLayer, SketchTransform2D,
    SketchTransformAnchor, SvgImportOptions, VectorImportUnits, import_dxf_path, import_svg_path,
};
use serde::Serialize;

use super::{
    CliSketchContext, EntityMutationJson,
    args::{
        SketchImport2dArgs, SketchMoveEntityArgs, SketchRebuildArgs, SketchRemoveEntityArgs,
        SketchSetConstructionArgs, SketchTransformArgs,
    },
    find_entity_index, sketch_eval_context,
};
use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, find_sketch_index, parse_param_length_deferred,
            print_json, save_project_to_dest,
        },
        load_project_or_chipz,
    },
    io::CliExitCode,
};

fn shift_param(p: &mut ParamLength, delta: f64) {
    *p = ParamLength::from_mm(p.value_mm + delta);
}

fn move_entity_xy(
    entity: &mut SketchEntity,
    dx: Option<f64>,
    dy: Option<f64>,
    to_x: Option<ParamLength>,
    to_y: Option<ParamLength>,
) {
    let apply = |px: &mut ParamLength, py: &mut ParamLength| {
        if let Some(nx) = to_x.clone() {
            *px = nx;
        } else if let Some(d) = dx {
            shift_param(px, d);
        }
        if let Some(ny) = to_y.clone() {
            *py = ny;
        } else if let Some(d) = dy {
            shift_param(py, d);
        }
    };

    match entity {
        SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => apply(x, y),
        SketchEntity::Circle {
            center_x,
            center_y,
            center_xy,
            ..
        } => {
            if let Some(legacy) = center_xy.take() {
                *center_x = ParamLength::from_mm(legacy.x);
                *center_y = ParamLength::from_mm(legacy.y);
            }
            apply(center_x, center_y);
        }
        SketchEntity::RegularPolygon {
            center_x, center_y, ..
        } => apply(center_x, center_y),
        SketchEntity::Polyline {
            translate_x,
            translate_y,
            ..
        } => apply(translate_x, translate_y),
        SketchEntity::PointPattern(pat) => match pat {
            PointPatternSpec::Single { x, y, .. } => apply(x, y),
            PointPatternSpec::LinearGrid {
                origin_x, origin_y, ..
            } => apply(origin_x, origin_y),
            PointPatternSpec::BoltCircle {
                center_x, center_y, ..
            } => apply(center_x, center_y),
        },
        SketchEntity::Text(txt) => apply(&mut txt.x, &mut txt.y),
    }
}

#[inline(never)]
pub fn run_sketch_move_entity(
    args: SketchMoveEntityArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let eval_ctx = sketch_eval_context(&doc, sk_idx, args.project.parent());
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;

    let to_x = match &args.to_x {
        Some(s) => Some(parse_param_length_deferred(s, &eval_ctx)?),
        None => None,
    };
    let to_y = match &args.to_y {
        Some(s) => Some(parse_param_length_deferred(s, &eval_ctx)?),
        None => None,
    };

    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let mut invalidated_setup_ids = Vec::new();
    let mut invalidated_op_ids = Vec::new();
    if to_x.is_some() || to_y.is_some() {
        if let Some(dx) = args.dx
            && !dx.is_finite()
        {
            return Err("invalid --dx: must be finite".into());
        }
        if let Some(dy) = args.dy
            && !dy.is_finite()
        {
            return Err("invalid --dy: must be finite".into());
        }
        let mut updated_entity = session.doc().sketches[sk_idx].entities[ent_idx]
            .entity
            .clone();
        move_entity_xy(&mut updated_entity, args.dx, args.dy, to_x, to_y);
        if let CommandOutcome::SketchEntityUpdated {
            invalidated_setup_ids: s,
            invalidated_op_ids: o,
            ..
        } = session.execute_with_context(
            ProjectCommand::UpdateSketchEntity {
                sketch_idx: sk_idx,
                entity_idx: ent_idx,
                id: None,
                name: None,
                sub_layer: None,
                is_construction: None,
                entity: Some(Box::new(updated_entity)),
                undo_label: Some("Move Sketch Entity".to_string()),
                undo_coalesce_key: None,
            },
            &qctx,
        )? {
            invalidated_setup_ids = s;
            invalidated_op_ids = o;
        }
    } else if (args.dx.is_some() || args.dy.is_some())
        && let CommandOutcome::SketchEntityMoved {
            invalidated_setup_ids: s,
            invalidated_op_ids: o,
            ..
        } = session.execute_with_context(
            ProjectCommand::MoveSketchEntity {
                sketch_idx: sk_idx,
                entity_idx: ent_idx,
                dx: args.dx.unwrap_or(0.0),
                dy: args.dy.unwrap_or(0.0),
                undo_label: None,
                undo_coalesce_key: None,
            },
            &qctx,
        )?
    {
        invalidated_setup_ids = s;
        invalidated_op_ids = o;
    }

    let mut final_idx = ent_idx;
    if let Some(dst) = args.to_slot {
        let len = session.doc().sketches[sk_idx].entities.len();
        let slot = dest_index_to_slot(len, ent_idx, dst)?;
        if let CommandOutcome::SketchEntityReordered {
            to_idx,
            invalidated_setup_ids: s,
            invalidated_op_ids: o,
            ..
        } = session.execute_with_context(
            ProjectCommand::ReorderSketchEntity {
                sketch_idx: sk_idx,
                from_idx: ent_idx,
                to_slot: slot,
            },
            &qctx,
        )? {
            final_idx = to_idx;
            for id in s {
                if !invalidated_setup_ids.contains(&id) {
                    invalidated_setup_ids.push(id);
                }
            }
            for id in o {
                if !invalidated_op_ids.contains(&id) {
                    invalidated_op_ids.push(id);
                }
            }
        }
    }

    let sk = &session.doc().sketches[sk_idx];
    let entity_id = sk.entities[final_idx].id.clone();
    let entity_name = sk.entities[final_idx].name.clone();
    let entity_count = sk.entities.len();
    let region_count = sk.regions.len();
    let sketch_id = sk.id.clone();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        crate::cli_println!(
            "Moved entity '{}' in sketch '{}' (index #{final_idx}) -> {}",
            entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_set_construction(
    args: SketchSetConstructionArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let (sketch_id, entity_id, region_count) = match session.execute_with_context(
        ProjectCommand::UpdateSketchEntity {
            sketch_idx: sk_idx,
            entity_idx: ent_idx,
            id: None,
            name: None,
            sub_layer: None,
            is_construction: Some(args.value),
            entity: None,
            undo_label: Some("Toggle Sketch Construction".to_string()),
            undo_coalesce_key: None,
        },
        &qctx,
    )? {
        CommandOutcome::SketchEntityUpdated {
            sketch_id,
            entity_id,
            region_count,
            ..
        } => (sketch_id, entity_id, region_count),
        _ => return Err("unexpected command outcome for UpdateSketchEntity".into()),
    };

    let entity_count = session.doc().sketches[sk_idx].entities.len();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            entity_id: String,
            is_construction: bool,
            entity_count: usize,
            region_count: usize,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            entity_id,
            is_construction: args.value,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Set entity '{}' in sketch '{}' construction={} ({region_count} region(s)) -> {}",
            entity_id,
            sketch_id,
            args.value,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_remove_entity(
    args: SketchRemoveEntityArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let (sketch_id, removed_entity_id, entity_count) = match session.execute_with_context(
        ProjectCommand::RemoveSketchEntity {
            sketch_idx: sk_idx,
            entity_idx: ent_idx,
        },
        &qctx,
    )? {
        CommandOutcome::SketchEntityRemoved {
            sketch_id,
            removed_entity_id,
            remaining_entities,
            ..
        } => (sketch_id, removed_entity_id, remaining_entities),
        _ => return Err("unexpected command outcome for RemoveSketchEntity".into()),
    };

    let region_count = session.doc().sketches[sk_idx].regions.len();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            removed_entity_id: String,
            entity_count: usize,
            region_count: usize,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            removed_entity_id,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed entity '{}' from sketch '{}' ({entity_count} entity(ies), {region_count} region(s)) -> {}",
            removed_entity_id,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_rebuild(
    args: SketchRebuildArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let target_idx = args
        .sketch
        .as_deref()
        .map(|sf| find_sketch_index(&doc, sf))
        .transpose()?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let (invalidated_setup_ids, invalidated_op_ids) = match session.execute_with_context(
        ProjectCommand::RebuildSketches {
            sketch_idx: target_idx,
            undo_label: None,
        },
        &qctx,
    )? {
        CommandOutcome::SketchesRebuilt {
            invalidated_setup_ids,
            invalidated_op_ids,
            ..
        } => (invalidated_setup_ids, invalidated_op_ids),
        _ => (Vec::new(), Vec::new()),
    };

    #[derive(Serialize)]
    struct RebuiltRow {
        sketch_id: String,
        entity_count: usize,
        region_count: usize,
        open_chain_count: usize,
    }
    let indices: Vec<usize> = match target_idx {
        Some(idx) => vec![idx],
        None => (0..session.doc().sketches.len()).collect(),
    };
    let rows: Vec<RebuiltRow> = indices
        .into_iter()
        .map(|idx| {
            let sk = &session.doc().sketches[idx];
            RebuiltRow {
                sketch_id: sk.id.clone(),
                entity_count: sk.entities.len(),
                region_count: sk.regions.len(),
                open_chain_count: sk.open_chain_count(),
            }
        })
        .collect();

    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            sketches: Vec<RebuiltRow>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_setup_ids: Vec<String>,
            #[serde(default, skip_serializing_if = "Vec::is_empty")]
            invalidated_op_ids: Vec<String>,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            sketches: rows,
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        crate::cli_println!("Rebuilt {} sketch(es) -> {}", rows.len(), dest.display());
    }
    Ok(CliExitCode::SUCCESS)
}

fn parse_transform_anchor(raw: &str) -> Result<SketchTransformAnchor, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "group-center" | "group_center" | "center" => Ok(SketchTransformAnchor::GroupCenter),
        "origin" | "wcs-origin" | "wcs_origin" => Ok(SketchTransformAnchor::Origin),
        other => Err(format!(
            "unsupported --anchor '{other}' (expected group-center or origin)"
        )),
    }
}

#[inline(never)]
pub fn run_sketch_transform(
    args: SketchTransformArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let doc = loaded.proj;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let anchor = parse_transform_anchor(&args.anchor)?;
    let scale = args.scale.unwrap_or(1.0);
    let xform = SketchTransform2D {
        scale_xy: (scale, scale),
        fit_width_mm: args.fit_width,
        fit_height_mm: args.fit_height,
        rotation_deg: args.rotate,
        translate_mm: (args.dx, args.dy),
        center_at_origin: args.center_origin,
        anchor,
    };

    let project_dir = loaded.dir.as_deref().or_else(|| args.project.parent());
    let sctx = CliSketchContext::load(&doc, project_dir);
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let (sk_id, entity_count, region_count, bounds_mm, invalidated_setup_ids, invalidated_op_ids) =
        match session.execute_with_context(
            ProjectCommand::TransformSketchLayer {
                sketch_idx: sk_idx,
                transform: xform,
                undo_label: None,
            },
            &qctx,
        )? {
            CommandOutcome::SketchLayerTransformed {
                sketch_id,
                entity_count,
                region_count,
                bounds_mm,
                invalidated_setup_ids,
                invalidated_op_ids,
                ..
            } => (
                sketch_id,
                entity_count,
                region_count,
                bounds_mm,
                invalidated_setup_ids,
                invalidated_op_ids,
            ),
            _ => return Err("unexpected command outcome for TransformSketchLayer".into()),
        };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    #[derive(Serialize)]
    struct TransformOut {
        sketch_id: String,
        width_mm: f64,
        height_mm: f64,
        min_xy: [f64; 2],
        max_xy: [f64; 2],
        entity_count: usize,
        region_count: usize,
        output_path: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        invalidated_setup_ids: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        invalidated_op_ids: Vec<String>,
    }
    let out = TransformOut {
        sketch_id: sk_id,
        width_mm: bounds_mm[2] - bounds_mm[0],
        height_mm: bounds_mm[3] - bounds_mm[1],
        min_xy: [bounds_mm[0], bounds_mm[1]],
        max_xy: [bounds_mm[2], bounds_mm[3]],
        entity_count,
        region_count,
        output_path: dest.display().to_string(),
        invalidated_setup_ids,
        invalidated_op_ids,
    };
    if args.json {
        print_json(&out)?;
    } else {
        crate::cli_println!(
            "Transformed sketch '{}' -> {:.3} x {:.3} mm ({} entities, {} regions); saved to {}",
            out.sketch_id,
            out.width_mm,
            out.height_mm,
            out.entity_count,
            out.region_count,
            out.output_path
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_import_2d(
    args: SketchImport2dArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let loaded = load_project_or_chipz(&args.project)?;
    let doc = loaded.proj;
    let setup_id = match &args.setup {
        Some(sel) => {
            let idx = find_setup_index(&doc, Some(sel))?;
            doc.setups[idx].id.clone()
        }
        None => doc
            .setups
            .first()
            .map_or_else(|| "setup_1".to_string(), |s| s.id.clone()),
    };

    let dest_ref = args.output.as_deref().unwrap_or(args.project.as_path());
    let rel_vec = portable_model_path(Some(dest_ref), &args.input);
    let v_units = VectorImportUnits::parse(&args.units)?;
    let ext = args
        .input
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    let mut sketch: SketchLayer = match ext.as_str() {
        "dxf" => {
            import_dxf_path(
                &args.input,
                DxfImportOptions {
                    sketch_id: String::new(),
                    setup_id,
                    source_path: Some(rel_vec),
                    units: v_units,
                    join_tolerance_mm: args.join_tol,
                    ..DxfImportOptions::default()
                },
            )?
            .sketch
        }
        "svg" => {
            import_svg_path(
                &args.input,
                SvgImportOptions {
                    sketch_id: String::new(),
                    setup_id,
                    source_path: Some(rel_vec),
                    svg_dpi: args.svg_dpi,
                    units_override: v_units.explicit_override(),
                    join_tolerance_mm: args.join_tol,
                    ..SvgImportOptions::default()
                },
            )?
            .sketch
        }
        _ => {
            return Err(format!(
                "unsupported 2D vector file extension '{}' (expected .dxf or .svg)",
                args.input.display()
            )
            .into());
        }
    };

    if let Some(name) = args.name.filter(|s| !s.trim().is_empty()) {
        sketch.name = name;
    }

    let needs_transform = args.scale.is_some()
        || args.fit_width.is_some()
        || args.fit_height.is_some()
        || args.center_origin
        || args.rotate.abs() > 1e-9;
    let initial_transform = if needs_transform {
        let scale = args.scale.unwrap_or(1.0);
        Some(SketchTransform2D {
            scale_xy: (scale, scale),
            fit_width_mm: args.fit_width,
            fit_height_mm: args.fit_height,
            rotation_deg: args.rotate,
            translate_mm: (0.0, 0.0),
            center_at_origin: args.center_origin,
            anchor: SketchTransformAnchor::GroupCenter,
        })
    } else {
        None
    };

    let project_dir = loaded.dir.as_deref().or_else(|| args.project.parent());
    let sctx = CliSketchContext::load(&doc, project_dir);
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);

    let (sketch_idx, sk_id, entity_count, region_count, bounds_mm) = match session
        .execute_with_context(
            ProjectCommand::AddSketch {
                sketch: Box::new(sketch),
                initial_transform,
                undo_label: None,
            },
            &qctx,
        )? {
        CommandOutcome::SketchAdded {
            sketch_idx,
            sketch_id,
            entity_count,
            region_count,
            bounds_mm,
            ..
        } => (sketch_idx, sketch_id, entity_count, region_count, bounds_mm),
        _ => return Err("unexpected command outcome for AddSketch".into()),
    };

    let added = &session.doc().sketches[sketch_idx];
    let circle_count = added.circle_count();
    let open_chain_count = added.open_chain_count();
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    #[derive(Serialize)]
    struct Import2dOut {
        sketch_id: String,
        width_mm: f64,
        height_mm: f64,
        min_xy: Option<[f64; 2]>,
        max_xy: Option<[f64; 2]>,
        entity_count: usize,
        region_count: usize,
        circle_count: usize,
        open_chain_count: usize,
        output_path: String,
    }
    let (width_mm, height_mm, min_xy, max_xy) = match bounds_mm {
        Some(b) => (
            b[2] - b[0],
            b[3] - b[1],
            Some([b[0], b[1]]),
            Some([b[2], b[3]]),
        ),
        None => (0.0, 0.0, None, None),
    };
    let out = Import2dOut {
        sketch_id: sk_id,
        width_mm,
        height_mm,
        min_xy,
        max_xy,
        entity_count,
        region_count,
        circle_count,
        open_chain_count,
        output_path: dest.display().to_string(),
    };
    if args.json {
        print_json(&out)?;
    } else {
        crate::cli_println!(
            "Imported '{}' -> Sketch '{}' ({:.3} x {:.3} mm, {} entities, {} regions); saved to {}",
            args.input.display(),
            out.sketch_id,
            out.width_mm,
            out.height_mm,
            out.entity_count,
            out.region_count,
            out.output_path
        );
    }
    Ok(CliExitCode::SUCCESS)
}
