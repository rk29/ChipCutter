//! 2D DXF/SVG vector import, group transform, and sketch entity editing/rebuild handlers.

use chip_math::ParamLength;
use chip_project::{
    ProjectDocument, mark_sketch_dependent_ops_dirty, move_sketch_entity_to_slot_in_project,
    portable_model_path,
};
use chip_sketch::{
    DxfImportOptions, PointPatternSpec, SketchEntity, SketchLayer, SketchTransform2D,
    SketchTransformAnchor, SvgImportOptions, VectorImportUnits, import_dxf_path, import_svg_path,
};
use serde::Serialize;

use super::{
    EntityMutationJson,
    args::{
        SketchImport2dArgs, SketchMoveEntityArgs, SketchRebuildArgs, SketchRemoveEntityArgs,
        SketchSetConstructionArgs, SketchTransformArgs,
    },
    finalize_sketch_mutation, find_entity_index, sketch_eval_context,
};
use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, find_sketch_index, parse_param_length_deferred,
            print_json, save_project_to_dest,
        },
        load_project_or_chipz, load_setup_cad_doc,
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
    let mut doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ctx = sketch_eval_context(&doc, sk_idx, args.project.parent());
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;

    let to_x = match &args.to_x {
        Some(s) => Some(parse_param_length_deferred(s, &ctx)?),
        None => None,
    };
    let to_y = match &args.to_y {
        Some(s) => Some(parse_param_length_deferred(s, &ctx)?),
        None => None,
    };
    if args.dx.is_some() || args.dy.is_some() || to_x.is_some() || to_y.is_some() {
        move_entity_xy(
            &mut doc.sketches[sk_idx].entities[ent_idx].entity,
            args.dx,
            args.dy,
            to_x,
            to_y,
        );
    }

    let mut final_idx = ent_idx;
    if let Some(dst) = args.to_slot {
        let len = doc.sketches[sk_idx].entities.len();
        let slot = dest_index_to_slot(len, ent_idx, dst)?;
        final_idx = move_sketch_entity_to_slot_in_project(&mut doc, sk_idx, ent_idx, slot)
            .unwrap_or(ent_idx);
    }

    let entity_id = doc.sketches[sk_idx].entities[final_idx].id.clone();
    let entity_name = doc.sketches[sk_idx].entities[final_idx].name.clone();
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut doc, sk_idx, &args.project, args.output)?;
    let sketch_id = doc.sketches[sk_idx].id.clone();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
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
    let mut doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;
    doc.sketches[sk_idx].entities[ent_idx].is_construction = args.value;
    let entity_id = doc.sketches[sk_idx].entities[ent_idx].id.clone();
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut doc, sk_idx, &args.project, args.output)?;
    let sketch_id = doc.sketches[sk_idx].id.clone();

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
    let mut doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;
    let removed = doc.sketches[sk_idx].entities.remove(ent_idx);
    let (dest, entity_count, region_count) =
        finalize_sketch_mutation(&mut doc, sk_idx, &args.project, args.output)?;
    let sketch_id = doc.sketches[sk_idx].id.clone();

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
            removed_entity_id: removed.id,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed entity '{}' from sketch '{}' ({entity_count} entity(ies), {region_count} region(s)) -> {}",
            removed.id,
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
    let mut doc = ProjectDocument::load_from_path(&args.project)?;
    let cad_doc = load_setup_cad_doc(&doc, 0, args.project.parent())?;
    let custom_fonts = doc.load_custom_fonts(args.project.parent());

    let indices: Vec<usize> = if let Some(ref sf) = args.sketch {
        vec![find_sketch_index(&doc, sf)?]
    } else {
        (0..doc.sketches.len()).collect()
    };

    #[derive(Serialize)]
    struct RebuiltRow {
        sketch_id: String,
        entity_count: usize,
        region_count: usize,
        open_chain_count: usize,
    }
    let mut rows = Vec::with_capacity(indices.len());

    if args.sketch.is_none() {
        doc.reevaluate_sketches(&cad_doc, Some(&custom_fonts));
        for sk in &doc.sketches {
            rows.push(RebuiltRow {
                sketch_id: sk.id.clone(),
                entity_count: sk.entities.len(),
                region_count: sk.regions.len(),
                open_chain_count: sk.open_chain_count(),
            });
        }
    } else {
        for sk_idx in indices {
            let ctx = sketch_eval_context(&doc, sk_idx, args.project.parent());
            doc.sketches[sk_idx].reevaluate(&ctx);
            doc.sketches[sk_idx].rebuild_regions(Some(&custom_fonts));
            let sk_id = doc.sketches[sk_idx].id.clone();
            mark_sketch_dependent_ops_dirty(&mut doc, &sk_id);
            rows.push(RebuiltRow {
                sketch_id: sk_id,
                entity_count: doc.sketches[sk_idx].entities.len(),
                region_count: doc.sketches[sk_idx].regions.len(),
                open_chain_count: doc.sketches[sk_idx].open_chain_count(),
            });
        }
    }

    let dest = save_project_to_dest(&doc, &args.project, args.output)?;
    if args.json {
        #[derive(Serialize)]
        struct Resp {
            output_path: String,
            sketches: Vec<RebuiltRow>,
        }
        print_json(&Resp {
            output_path: dest.display().to_string(),
            sketches: rows,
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
    let mut doc = loaded.proj;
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

    let custom_fonts = doc.load_custom_fonts(args.project.parent());
    let sk_id = doc.sketches[sk_idx].id.clone();
    let bbox = doc.sketches[sk_idx].transform_entities(&xform, Some(&custom_fonts))?;
    let entity_count = doc.sketches[sk_idx].entities.len();
    let region_count = doc.sketches[sk_idx].regions.len();
    mark_sketch_dependent_ops_dirty(&mut doc, &sk_id);
    let dest = save_project_to_dest(&doc, &args.project, args.output)?;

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
    }
    let out = TransformOut {
        sketch_id: sk_id,
        width_mm: bbox.size().x,
        height_mm: bbox.size().y,
        min_xy: [bbox.min.x, bbox.min.y],
        max_xy: [bbox.max.x, bbox.max.y],
        entity_count,
        region_count,
        output_path: dest.display().to_string(),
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
    let mut doc = loaded.proj;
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

    let next_idx = doc.sketches.len() + 1;
    let mut sk_id = format!("sketch_{next_idx}");
    let mut suffix = next_idx;
    while doc.sketches.iter().any(|s| s.id == sk_id) {
        suffix += 1;
        sk_id = format!("sketch_{suffix}");
    }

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
                    sketch_id: sk_id.clone(),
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
                    sketch_id: sk_id.clone(),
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
    let bbox = if needs_transform {
        let scale = args.scale.unwrap_or(1.0);
        let xform = SketchTransform2D {
            scale_xy: (scale, scale),
            fit_width_mm: args.fit_width,
            fit_height_mm: args.fit_height,
            rotation_deg: args.rotate,
            translate_mm: (0.0, 0.0),
            center_at_origin: args.center_origin,
            anchor: SketchTransformAnchor::GroupCenter,
        };
        let custom_fonts = doc.load_custom_fonts(args.project.parent());
        sketch.transform_entities(&xform, Some(&custom_fonts))?
    } else {
        sketch.bounding_box_2d().unwrap_or(chip_math::Aabb2::EMPTY)
    };

    let entity_count = sketch.entities.len();
    let region_count = sketch.regions.len();
    let circle_count = sketch.circle_count();
    let open_chain_count = sketch.open_chain_count();
    doc.sketches.push(sketch);
    mark_sketch_dependent_ops_dirty(&mut doc, &sk_id);
    let dest = save_project_to_dest(&doc, &args.project, args.output)?;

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
    let valid = bbox.is_valid();
    let out = Import2dOut {
        sketch_id: sk_id,
        width_mm: if valid { bbox.size().x } else { 0.0 },
        height_mm: if valid { bbox.size().y } else { 0.0 },
        min_xy: valid.then_some([bbox.min.x, bbox.min.y]),
        max_xy: valid.then_some([bbox.max.x, bbox.max.y]),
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
