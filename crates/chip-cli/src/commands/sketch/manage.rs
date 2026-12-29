//! Sketch lifecycle & metadata authoring (`sketch remove`, `sketch duplicate`, `sketch reorder`,
//! `sketch edit`, `sketch duplicate-entity`).

use chip_cad::{FaceId, SurfaceKind};
use chip_cam::cad_binding_to_sketch_face;
use chip_math::EvalContext;
use chip_project::{CommandOutcome, ProjectCommand, ProjectDocument, ProjectSession};
use chip_sketch::{FaceSketchOriginMode, SketchAnchor, SketchPlaneRef};
use serde::Serialize;

use super::{
    CliSketchContext, EntityMutationJson,
    args::{
        SketchDuplicateArgs, SketchDuplicateEntityArgs, SketchEditArgs, SketchRemoveArgs,
        SketchReorderArgs,
    },
    find_entity_index,
};
use crate::{
    commands::{
        author_util::{
            dest_index_to_slot, find_setup_index, find_sketch_index, parse_param_length_deferred,
            print_json, save_project_to_dest,
        },
        load_setup_cad_doc,
    },
    io::CliExitCode,
};

#[inline(never)]
pub fn run_sketch_remove(
    args: SketchRemoveArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();

    let mut session = ProjectSession::new(doc);
    let CommandOutcome::SketchRemoved {
        removed_sketch_id,
        removed_name,
        remaining_sketches,
        invalidated_setup_ids,
        invalidated_op_ids,
    } = session.execute_with_context(ProjectCommand::RemoveSketch { sketch_idx: sk_idx }, &qctx)?
    else {
        return Err("unexpected command outcome for RemoveSketch".into());
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            removed_sketch_id: String,
            removed_name: String,
            remaining_sketches: usize,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            removed_sketch_id,
            removed_name,
            remaining_sketches,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Removed sketch '{}' ({}) -> {}",
            removed_sketch_id,
            removed_name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_duplicate(
    args: SketchDuplicateArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();

    let mut session = ProjectSession::new(doc);
    let CommandOutcome::SketchDuplicated {
        source_idx,
        new_idx,
        new_sketch_id,
        new_name,
    } = session.execute_with_context(
        ProjectCommand::DuplicateSketch { sketch_idx: sk_idx },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for DuplicateSketch".into());
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
    let sk = &session.doc().sketches[new_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            source_index: usize,
            sketch_index: usize,
            sketch_id: String,
            name: String,
            entity_count: usize,
            region_count: usize,
            output_path: String,
        }
        print_json(&Resp {
            source_index: source_idx,
            sketch_index: new_idx,
            sketch_id: new_sketch_id,
            name: new_name,
            entity_count: sk.entities.len(),
            region_count: sk.regions.len(),
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Duplicated sketch #{source_idx} -> #{new_idx} '{}' ({}) -> {}",
            new_sketch_id,
            new_name,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_reorder(
    args: SketchReorderArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let from_idx = find_sketch_index(&doc, &args.sketch)?;
    let to_slot = dest_index_to_slot(doc.sketches.len(), from_idx, args.to)?;

    let mut session = ProjectSession::new(doc);
    let CommandOutcome::SketchReordered {
        to_idx, changed, ..
    } = session.execute(ProjectCommand::ReorderSketch { from_idx, to_slot })?
    else {
        return Err("unexpected command outcome for ReorderSketch".into());
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
    let sketch_id = session.doc().sketches[to_idx].id.clone();
    let sketch_order: Vec<String> = session
        .doc()
        .sketches
        .iter()
        .map(|s| s.id.clone())
        .collect();

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            from_index: usize,
            to_index: usize,
            changed: bool,
            sketch_order: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            from_index: from_idx,
            to_index: to_idx,
            changed,
            sketch_order,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Reordered sketch '{}' from #{from_idx} to #{to_idx} -> {}",
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_edit(args: SketchEditArgs) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ctx = EvalContext::new(doc.display_units);

    let cut_depth_default = args
        .cut_depth
        .as_deref()
        .map(|raw| parse_param_length_deferred(raw, &ctx))
        .transpose()?;

    let anchor_flag_set = args.anchor.is_some()
        || args.setup.is_some()
        || args.plane_ref.is_some()
        || args.face.is_some()
        || args.origin_mode.is_some()
        || args.clock_deg.is_some()
        || args.z_offset.is_some();

    let anchor = if anchor_flag_set {
        let cur_anchor = &doc.sketches[sk_idx].anchor;
        let setup_id = match args.setup.as_deref() {
            Some(sf) => {
                let s_idx = find_setup_index(&doc, Some(sf))?;
                doc.setups[s_idx].id.clone()
            }
            None => cur_anchor.setup_id().to_string(),
        };
        let z_offset = match args.z_offset.as_deref() {
            Some(raw) => parse_param_length_deferred(raw, &ctx)?,
            None => match cur_anchor {
                SketchAnchor::SetupXy { z_offset, .. }
                | SketchAnchor::PlanarFace { z_offset, .. } => z_offset.clone(),
            },
        };
        let mode_str = args
            .anchor
            .as_deref()
            .map(|s| s.trim().to_ascii_lowercase().replace('_', "-"))
            .unwrap_or_else(|| match cur_anchor {
                SketchAnchor::SetupXy { .. } => "setup-xy".to_string(),
                SketchAnchor::PlanarFace { .. } => "planar-face".to_string(),
            });
        match mode_str.as_str() {
            "setup-xy" | "xy" => {
                let plane_ref = match args.plane_ref.as_deref() {
                    Some(pr) => match pr.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                        "stock-top" => SketchPlaneRef::StockTop,
                        "model-top" => SketchPlaneRef::ModelTop,
                        "stock-bottom" => SketchPlaneRef::StockBottom,
                        "wcs-origin" | "wcs" | "z0" => SketchPlaneRef::WcsOrigin,
                        other => {
                            return Err(format!(
                                "invalid --plane-ref '{other}'; expected stock-top, model-top, stock-bottom, or wcs-origin"
                            )
                            .into());
                        }
                    },
                    None => match cur_anchor {
                        SketchAnchor::SetupXy { plane_ref, .. } => *plane_ref,
                        SketchAnchor::PlanarFace { .. } => SketchPlaneRef::StockTop,
                    },
                };
                Some(SketchAnchor::SetupXy {
                    setup_id,
                    plane_ref,
                    z_offset,
                })
            }
            "planar-face" | "face" => {
                let face_binding = match args.face {
                    Some(fid) => {
                        let s_idx = doc
                            .setups
                            .iter()
                            .position(|s| s.id == setup_id)
                            .unwrap_or(0);
                        let cad_doc = load_setup_cad_doc(&doc, s_idx, args.project.parent())?;
                        let face = cad_doc
                            .face(FaceId(fid))
                            .ok_or_else(|| format!("face #{fid} not found in CAD model"))?;
                        if !matches!(face.surface, SurfaceKind::Plane { .. }) {
                            return Err(format!("face #{fid} is not a planar face").into());
                        }
                        let binding = cad_doc
                            .bind_face(FaceId(fid))
                            .ok_or_else(|| format!("failed to bind planar face #{fid}"))?;
                        cad_binding_to_sketch_face(&binding)
                    }
                    None => match cur_anchor {
                        SketchAnchor::PlanarFace { face_binding, .. } => face_binding.clone(),
                        SketchAnchor::SetupXy { .. } => {
                            return Err("--anchor planar-face requires --face <face_id>".into());
                        }
                    },
                };
                let origin_mode = match args.origin_mode.as_deref() {
                    Some(om) => match om.trim().to_ascii_lowercase().replace('_', "-").as_str() {
                        "face-centroid" | "centroid" => FaceSketchOriginMode::FaceCentroid,
                        "setup-wcs-projected" | "wcs" => FaceSketchOriginMode::SetupWcsProjected,
                        other => {
                            return Err(format!(
                                "invalid --origin-mode '{other}'; expected face-centroid or setup-wcs-projected"
                            )
                            .into());
                        }
                    },
                    None => match cur_anchor {
                        SketchAnchor::PlanarFace { origin_mode, .. } => *origin_mode,
                        SketchAnchor::SetupXy { .. } => FaceSketchOriginMode::FaceCentroid,
                    },
                };
                let x_axis_clock_deg = args.clock_deg.unwrap_or(match cur_anchor {
                    SketchAnchor::PlanarFace {
                        x_axis_clock_deg, ..
                    } => *x_axis_clock_deg,
                    SketchAnchor::SetupXy { .. } => 0.0,
                });
                Some(SketchAnchor::PlanarFace {
                    setup_id,
                    face_binding,
                    origin_mode,
                    x_axis_clock_deg,
                    z_offset,
                })
            }
            other => {
                return Err(format!(
                    "invalid --anchor '{other}'; expected setup-xy or planar-face"
                )
                .into());
            }
        }
    } else {
        None
    };

    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();
    let mut session = ProjectSession::new(doc);
    let CommandOutcome::SketchMetadataUpdated {
        sketch_id,
        changed,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::UpdateSketchMetadata {
            sketch_idx: sk_idx,
            name: args.name,
            visible: args.visible,
            cut_depth_default,
            anchor,
            undo_label: Some("CLI Edit Sketch Metadata".to_string()),
            undo_coalesce_key: None,
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for UpdateSketchMetadata".into());
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
    let sk = &session.doc().sketches[sk_idx];

    if args.json {
        #[derive(Serialize)]
        struct Resp {
            sketch_id: String,
            name: String,
            visible: bool,
            cut_depth_default_mm: f64,
            setup_id: String,
            changed: bool,
            invalidated_setup_ids: Vec<String>,
            invalidated_op_ids: Vec<String>,
            output_path: String,
        }
        print_json(&Resp {
            sketch_id,
            name: sk.name.clone(),
            visible: sk.visible,
            cut_depth_default_mm: sk.cut_depth_default.value_mm,
            setup_id: sk.anchor.setup_id().to_string(),
            changed,
            invalidated_setup_ids,
            invalidated_op_ids,
            output_path: dest.display().to_string(),
        })?;
    } else {
        crate::cli_println!(
            "Updated sketch '{}' ({}) (visible={}, cut_depth={:.2} mm, changed={changed}) -> {}",
            sk.id,
            sk.name,
            sk.visible,
            sk.cut_depth_default.value_mm,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}

#[inline(never)]
pub fn run_sketch_duplicate_entity(
    args: SketchDuplicateEntityArgs,
) -> Result<CliExitCode, Box<dyn std::error::Error>> {
    let doc = ProjectDocument::load_from_path(&args.project)?;
    let sk_idx = find_sketch_index(&doc, &args.sketch)?;
    let ent_idx = find_entity_index(&doc.sketches[sk_idx], &args.entity)?;
    let sctx = CliSketchContext::load(&doc, args.project.parent());
    let qctx = sctx.as_query_context();

    let mut session = ProjectSession::new(doc);
    let CommandOutcome::SketchEntityDuplicated {
        sketch_id,
        new_idx,
        new_entity_id,
        invalidated_setup_ids,
        invalidated_op_ids,
        ..
    } = session.execute_with_context(
        ProjectCommand::DuplicateSketchEntity {
            sketch_idx: sk_idx,
            entity_idx: ent_idx,
        },
        &qctx,
    )?
    else {
        return Err("unexpected command outcome for DuplicateSketchEntity".into());
    };
    let dest = save_project_to_dest(session.doc(), &args.project, args.output)?;
    let sk = &session.doc().sketches[sk_idx];
    let entity_name = sk.entities[new_idx].name.clone();
    let entity_count = sk.entities.len();
    let region_count = sk.regions.len();

    if args.json {
        print_json(&EntityMutationJson {
            sketch_id,
            entity_id: new_entity_id,
            entity_name,
            entity_count,
            region_count,
            output_path: dest.display().to_string(),
            invalidated_setup_ids,
            invalidated_op_ids,
        })?;
    } else {
        crate::cli_println!(
            "Duplicated entity #{ent_idx} -> #{new_idx} '{}' ({}) in sketch '{}' ({region_count} region(s)) -> {}",
            new_entity_id,
            entity_name,
            sketch_id,
            dest.display()
        );
    }
    Ok(CliExitCode::SUCCESS)
}
