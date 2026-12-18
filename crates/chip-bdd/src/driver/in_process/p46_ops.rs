//! Phase 46 (`p46-m5`) `InProcessDriver` implementations for multi-model arrangement,
//! alignment, part pose parity, and 2D drawing group scaling & transforms.

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument, load_model_bytes_cad_doc};
use chip_cam::SetupPartPlacement;
use chip_math::DVec3;
use chip_project::{
    ArrangePartsOptions, PartAlignMode, ProjectDocument, SetupArrangeMode, ZGroundMode,
    align_setup_parts, arrange_setup_parts, compose_setup_cad_document,
    mark_sketch_dependent_ops_dirty, parse_part_selector,
};
use chip_sketch::{
    DxfImportOptions, SketchEntity, SketchLayer, SketchTransform2D, SketchTransformAnchor,
    SvgImportOptions, VectorImportUnits, import_dxf_path, import_svg_path,
};

use super::InProcessDriver;
use crate::{
    driver::p46_types::{
        P46AlignMode, P46AlignReport, P46ArrangeMode, P46ArrangeReport, P46CoreOutcome,
        P46CoreRequest, P46Import2dTransformReq, P46PartBounds, P46PoseReport, P46PoseReq,
        P46SketchTransformReport, P46SketchTransformReq, P46ZGroundMode,
    },
    registry::StepError,
};

pub(crate) fn load_part_cads(
    project: &ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
) -> Result<BTreeMap<String, CadDocument>, StepError> {
    let mut part_cads = BTreeMap::new();
    for m in project.models.iter().filter(|m| m.role.is_part()) {
        let bytes = model_files.get(&m.path).ok_or_else(|| {
            StepError::MissingState(format!("missing model bytes for '{}' ({})", m.id, m.path))
        })?;
        let doc = load_model_bytes_cad_doc(&m.path, bytes, m.unit_override)
            .map_err(|e| StepError::Execution(format!("load part CAD '{}': {e}", m.path)))?;
        part_cads.insert(m.id.clone(), doc);
    }
    Ok(part_cads)
}

pub(crate) fn resolve_setup_stock_bottom_z(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> f64 {
    let Ok(composed) = compose_setup_cad_document(project, setup_idx, part_cads) else {
        return 0.0;
    };
    let Ok(resolved) = project.setups[setup_idx].resolve_with_sketches(
        &composed.doc,
        &project.sketches,
        project.display_units,
    ) else {
        return 0.0;
    };
    let stock_min_z_wcs = resolved.stock.aabb_wcs().min.z;
    resolved
        .wcs_frame_posed()
        .local_to_world_point(DVec3::new(0.0, 0.0, stock_min_z_wcs))
        .z
}

pub(crate) fn collect_setup_part_bounds(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Vec<P46PartBounds> {
    let placements = project.effective_setup_part_placements(setup_idx, part_cads);
    let mut out = Vec::new();
    for pl in placements.iter().filter(|p| p.included) {
        let Some(doc) = part_cads.get(&pl.model_id) else {
            continue;
        };
        let body_filter: Vec<BodyId> = pl.body_index.map(BodyId).into_iter().collect();
        let aabb = pl.transform.posed_aabb_for_doc(doc, &body_filter);
        let key = match pl.body_index {
            Some(bi) => format!("{}:{bi}", pl.model_id),
            None => pl.model_id.clone(),
        };
        out.push(P46PartBounds {
            part_key: key,
            model_id: pl.model_id.clone(),
            min_mm: [aabb.min.x, aabb.min.y, aabb.min.z],
            max_mm: [aabb.max.x, aabb.max.y, aabb.max.z],
            translate_mm: pl.transform.translate_mm,
            rotate_deg: pl.transform.rotate_deg,
        });
    }
    out
}

pub(crate) fn summarize_sketch(sk: &SketchLayer) -> P46SketchTransformReport {
    let (bbox_min_mm, bbox_max_mm) = sk.bounding_box_2d().map_or(([0.0, 0.0], [0.0, 0.0]), |bb| {
        ([bb.min.x, bb.min.y], [bb.max.x, bb.max.y])
    });
    let mut entity_centers = Vec::with_capacity(sk.entities.len());
    let mut circle_radii = Vec::new();
    for entry in &sk.entities {
        let c = match &entry.entity {
            SketchEntity::Circle {
                center_x,
                center_y,
                diameter,
                ..
            } => {
                circle_radii.push(diameter.value_mm * 0.5);
                [center_x.value_mm, center_y.value_mm]
            }
            SketchEntity::Rectangle { x, y, .. } | SketchEntity::Slot { x, y, .. } => {
                [x.value_mm, y.value_mm]
            }
            SketchEntity::RegularPolygon {
                center_x, center_y, ..
            } => [center_x.value_mm, center_y.value_mm],
            SketchEntity::Text(t) => {
                let o = t.origin_mm();
                [o.x, o.y]
            }
            SketchEntity::PointPattern(pp) => {
                let holes = pp.evaluate_holes();
                if holes.is_empty() {
                    [0.0, 0.0]
                } else {
                    let sum = holes
                        .iter()
                        .fold(chip_math::DVec2::ZERO, |a, h| a + h.center_xy);
                    [sum.x / holes.len() as f64, sum.y / holes.len() as f64]
                }
            }
            SketchEntity::Polyline {
                polyline,
                translate_x,
                translate_y,
                ..
            } => {
                let mut min_x = f64::INFINITY;
                let mut min_y = f64::INFINITY;
                let mut max_x = f64::NEG_INFINITY;
                let mut max_y = f64::NEG_INFINITY;
                for seg in &polyline.segments {
                    for pt in [seg.start(), seg.end()] {
                        min_x = min_x.min(pt.x);
                        min_y = min_y.min(pt.y);
                        max_x = max_x.max(pt.x);
                        max_y = max_y.max(pt.y);
                    }
                }
                if min_x.is_finite() {
                    [
                        (min_x + max_x) * 0.5 + translate_x.value_mm,
                        (min_y + max_y) * 0.5 + translate_y.value_mm,
                    ]
                } else {
                    [translate_x.value_mm, translate_y.value_mm]
                }
            }
        };
        entity_centers.push(c);
    }
    P46SketchTransformReport {
        sketch_id: sk.id.clone(),
        bbox_min_mm,
        bbox_max_mm,
        entity_count: sk.entities.len(),
        region_count: sk.regions.len(),
        entity_centers,
        circle_radii,
    }
}

pub(crate) fn find_setup_idx(
    project: &ProjectDocument,
    setup_id: &str,
) -> Result<usize, StepError> {
    project
        .setups
        .iter()
        .position(|s| s.id == setup_id)
        .ok_or_else(|| StepError::MissingState(format!("setup '{setup_id}'")))
}

pub(crate) fn find_sketch_idx(
    project: &ProjectDocument,
    sketch_id: &str,
) -> Result<usize, StepError> {
    project
        .sketches
        .iter()
        .position(|s| s.id == sketch_id)
        .ok_or_else(|| StepError::MissingState(format!("sketch '{sketch_id}'")))
}

pub(crate) fn in_process_p46_execute(
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    req: P46CoreRequest,
) -> Result<P46CoreOutcome, StepError> {
    match req {
        P46CoreRequest::ArrangeParts(r) => {
            let setup_idx = find_setup_idx(project, &r.setup_id)?;
            let part_cads = load_part_cads(project, model_files)?;
            let opts = ArrangePartsOptions {
                mode: match r.mode {
                    P46ArrangeMode::LinearX => SetupArrangeMode::LinearX,
                    P46ArrangeMode::LinearY => SetupArrangeMode::LinearY,
                    P46ArrangeMode::GridXY { max_row_width_mm } => {
                        SetupArrangeMode::GridXY { max_row_width_mm }
                    }
                },
                gap_mm: r.gap_mm,
                ground_z: match r.ground_z {
                    P46ZGroundMode::Zero => ZGroundMode::Zero,
                    P46ZGroundMode::StockBottom => ZGroundMode::StockBottom,
                    P46ZGroundMode::CustomZ(z) => ZGroundMode::CustomZ(z),
                },
                part_selectors: r.part_selectors,
            };
            let rep = arrange_setup_parts(project, setup_idx, &part_cads, &opts)
                .map_err(|e| StepError::Execution(e.to_string()))?;
            let stock_bottom_z = resolve_setup_stock_bottom_z(project, setup_idx, &part_cads);
            let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
            Ok(P46CoreOutcome::Arrange(P46ArrangeReport {
                row_count: rep.row_count,
                stock_bottom_z,
                parts,
            }))
        }
        P46CoreRequest::AlignParts(r) => {
            let setup_idx = find_setup_idx(project, &r.setup_id)?;
            let part_cads = load_part_cads(project, model_files)?;
            let mode = match r.mode {
                P46AlignMode::Bottoms => PartAlignMode::Bottoms,
                P46AlignMode::Tops => PartAlignMode::Tops,
                P46AlignMode::CenterX => PartAlignMode::CenterX,
                P46AlignMode::CenterY => PartAlignMode::CenterY,
            };
            align_setup_parts(
                project,
                setup_idx,
                &part_cads,
                mode,
                &r.part_selectors,
                r.reference.as_deref(),
            )
            .map_err(|e| StepError::Execution(e.to_string()))?;
            let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
            Ok(P46CoreOutcome::Align(P46AlignReport { parts }))
        }
        P46CoreRequest::SetPartPose(r) => apply_part_pose_in_process(project, model_files, r),
        P46CoreRequest::InspectSetupParts { setup_id } => {
            let setup_idx = find_setup_idx(project, &setup_id)?;
            let part_cads = load_part_cads(project, model_files)?;
            Ok(P46CoreOutcome::SetupParts(collect_setup_part_bounds(
                project, setup_idx, &part_cads,
            )))
        }
        P46CoreRequest::TransformSketch(r) => apply_sketch_transform_in_process(project, r),
        P46CoreRequest::Import2dTransformed(r) => apply_import_2d_in_process(project, r),
        P46CoreRequest::InspectSketch { sketch_id } => {
            let idx = find_sketch_idx(project, &sketch_id)?;
            Ok(P46CoreOutcome::Sketch(summarize_sketch(
                &project.sketches[idx],
            )))
        }
    }
}

fn apply_part_pose_in_process(
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    r: P46PoseReq,
) -> Result<P46CoreOutcome, StepError> {
    let setup_idx = find_setup_idx(project, &r.setup_id)?;
    let part_cads = load_part_cads(project, model_files)?;
    let (model_id, body_index) =
        parse_part_selector(&r.part_selector).map_err(|e| StepError::Execution(e.to_string()))?;
    let part_doc = part_cads
        .get(&model_id)
        .ok_or_else(|| StepError::MissingState(format!("part CAD '{model_id}'")))?;

    let expand_mid = body_index.map(|_| model_id.as_str());
    project.seed_setup_part_placements(setup_idx, &part_cads, expand_mid);

    let existing = project.setups[setup_idx]
        .part_placements
        .iter()
        .find(|p| p.matches_key(&model_id, body_index))
        .cloned()
        .unwrap_or_else(|| match body_index {
            Some(bi) => SetupPartPlacement::for_body(model_id.clone(), bi, None),
            None => SetupPartPlacement::new(model_id.clone()),
        });

    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();
    let mut pose = existing.transform;

    if let Some(face_raw) = r.lay_flat_face {
        let face_id = chip_cad::FaceId(face_raw);
        let face = part_doc
            .face(face_id)
            .ok_or_else(|| StepError::Execution(format!("missing face {face_raw}")))?;
        let posed_normal = pose.transform_dir(face.signature.normal_or_axis);
        let cur_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose.laid_flat_normal_to_neg_z(posed_normal, pivot);
    }

    if let (Some(axis_arr), Some(angle_deg)) = (r.rot_axis, r.rot_angle_deg) {
        let axis = DVec3::from_array(axis_arr);
        let cur_aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        let pivot = if cur_aabb.is_valid() {
            cur_aabb.center()
        } else {
            DVec3::ZERO
        };
        pose = pose
            .rotated_axis_angle_deg(axis, angle_deg, pivot)
            .map_err(|e| StepError::Execution(e.to_string()))?;
    }

    if r.drop_z0 {
        let aabb = pose.posed_aabb_for_doc(part_doc, &body_filter);
        pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
    }

    let mut updated = existing;
    updated.transform = pose;
    project.apply_setup_part_placement(setup_idx, updated);

    let all_bounds = collect_setup_part_bounds(project, setup_idx, &part_cads);
    let part = all_bounds
        .into_iter()
        .find(|p| p.part_key == r.part_selector)
        .ok_or_else(|| StepError::MissingState(format!("part '{}'", r.part_selector)))?;
    let other_setup_poses = project
        .setups
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != setup_idx)
        .map(|(_, s)| (s.model_transform.translate_mm, s.model_transform.rotate_deg))
        .collect();
    Ok(P46CoreOutcome::Pose(P46PoseReport {
        part,
        other_setup_poses,
    }))
}

fn apply_sketch_transform_in_process(
    project: &mut ProjectDocument,
    r: P46SketchTransformReq,
) -> Result<P46CoreOutcome, StepError> {
    let idx = find_sketch_idx(project, &r.sketch_id)?;
    let xf = SketchTransform2D {
        scale_xy: r.scale_xy,
        fit_width_mm: r.fit_width_mm,
        fit_height_mm: r.fit_height_mm,
        rotation_deg: r.rotation_deg,
        translate_mm: r.translate_mm,
        center_at_origin: r.center_at_origin,
        anchor: if r.anchor_origin {
            SketchTransformAnchor::Origin
        } else {
            SketchTransformAnchor::GroupCenter
        },
    };
    project.sketches[idx]
        .transform_entities(&xf, None)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    mark_sketch_dependent_ops_dirty(project, &r.sketch_id);
    Ok(P46CoreOutcome::Sketch(summarize_sketch(
        &project.sketches[idx],
    )))
}

fn apply_import_2d_in_process(
    project: &mut ProjectDocument,
    r: P46Import2dTransformReq,
) -> Result<P46CoreOutcome, StepError> {
    let ext = r
        .file_path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    let mut sketch = match ext.as_str() {
        "dxf" => {
            let opts = DxfImportOptions {
                units: VectorImportUnits::Millimeters,
                ..DxfImportOptions::default()
            };
            import_dxf_path(&r.file_path, opts)
                .map_err(|e| StepError::Execution(format!("import DXF: {e}")))?
                .sketch
        }
        "svg" => {
            let opts = SvgImportOptions {
                units_override: Some(VectorImportUnits::Millimeters),
                ..SvgImportOptions::default()
            };
            import_svg_path(&r.file_path, opts)
                .map_err(|e| StepError::Execution(format!("import SVG: {e}")))?
                .sketch
        }
        _ => {
            return Err(StepError::Execution(format!(
                "unsupported 2D extension '.{ext}'"
            )));
        }
    };
    sketch.anchor = chip_sketch::SketchAnchor::SetupXy {
        setup_id: r.setup_id,
        plane_ref: Default::default(),
        z_offset: chip_math::ParamLength::from_mm(0.0),
    };
    let xf = SketchTransform2D {
        scale_xy: r.scale.map_or((1.0, 1.0), |s| (s, s)),
        fit_width_mm: r.fit_width_mm,
        fit_height_mm: r.fit_height_mm,
        rotation_deg: r.rotation_deg,
        translate_mm: (0.0, 0.0),
        center_at_origin: r.center_at_origin,
        anchor: SketchTransformAnchor::GroupCenter,
    };
    sketch
        .transform_entities(&xf, None)
        .map_err(|e| StepError::Execution(e.to_string()))?;
    let report = summarize_sketch(&sketch);
    project.sketches.push(sketch);
    Ok(P46CoreOutcome::Sketch(report))
}

impl InProcessDriver {
    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: P46CoreRequest,
    ) -> Result<P46CoreOutcome, StepError> {
        in_process_p46_execute(project, model_files, req)
    }
}
