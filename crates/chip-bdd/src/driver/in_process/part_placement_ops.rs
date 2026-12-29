//! Phase 46 (`p46-m5`) `InProcessDriver` implementations for multi-model arrangement,
//! alignment, part pose parity, and 2D drawing group scaling & transforms.

use std::collections::BTreeMap;

use chip_project::{
    ArrangePartsOptions, CommandOutcome, LayFlatTarget, PartAlignMode, PartPosePatch,
    ProjectCommand, ProjectDocument, ProjectSession, QueryContext, SetupArrangeMode, ZGroundMode,
    parse_part_selector,
};
use chip_sketch::{
    DxfImportOptions, SketchTransform2D, SketchTransformAnchor, SvgImportOptions,
    VectorImportUnits, import_dxf_path, import_svg_path,
};

use super::InProcessDriver;
use crate::{
    driver::part_placement_types::{
        P46AlignMode, P46AlignReport, P46ArrangeMode, P46ArrangeReport, P46Import2dTransformReq,
        P46PoseReport, P46PoseReq, P46SketchTransformReq, P46ZGroundMode, PartPlacementOutcome,
        PartPlacementRequest,
    },
    registry::StepError,
};

pub(crate) use crate::workflows::{
    project_tools_sketches::{find_sketch_idx, summarize_sketch},
    workholding_placement::{
        collect_setup_part_bounds, find_setup_idx, load_raw_part_cads as load_part_cads,
        resolve_setup_stock_bottom_z,
    },
};

pub(crate) fn in_process_p46_execute(
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    req: PartPlacementRequest,
) -> Result<PartPlacementOutcome, StepError> {
    match req {
        PartPlacementRequest::ArrangeParts(r) => {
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
            let mut session =
                ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
            let ctx = QueryContext::empty().with_cad_docs(&part_cads);
            let res = session.execute_with_context(
                ProjectCommand::ArrangeSetupParts {
                    setup_idx,
                    options: opts,
                },
                &ctx,
            );
            *project = session.into_document();
            let rep = match res.map_err(|e| StepError::Execution(e.to_string()))? {
                CommandOutcome::SetupPartsArranged { report, .. } => report,
                other => {
                    return Err(StepError::Execution(format!(
                        "unexpected ArrangeSetupParts outcome: {other:?}"
                    )));
                }
            };
            let stock_bottom_z = resolve_setup_stock_bottom_z(project, setup_idx, &part_cads);
            let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
            Ok(PartPlacementOutcome::Arrange(P46ArrangeReport {
                row_count: rep.row_count,
                stock_bottom_z,
                parts,
            }))
        }
        PartPlacementRequest::AlignParts(r) => {
            let setup_idx = find_setup_idx(project, &r.setup_id)?;
            let part_cads = load_part_cads(project, model_files)?;
            let mode = match r.mode {
                P46AlignMode::Bottoms => PartAlignMode::Bottoms,
                P46AlignMode::Tops => PartAlignMode::Tops,
                P46AlignMode::CenterX => PartAlignMode::CenterX,
                P46AlignMode::CenterY => PartAlignMode::CenterY,
            };
            let mut session =
                ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
            let ctx = QueryContext::empty().with_cad_docs(&part_cads);
            let res = session.execute_with_context(
                ProjectCommand::AlignSetupParts {
                    setup_idx,
                    mode,
                    part_keys: r.part_selectors,
                    reference_part: r.reference,
                },
                &ctx,
            );
            *project = session.into_document();
            res.map_err(|e| StepError::Execution(e.to_string()))?;
            let parts = collect_setup_part_bounds(project, setup_idx, &part_cads);
            Ok(PartPlacementOutcome::Align(P46AlignReport { parts }))
        }
        PartPlacementRequest::SetPartPose(r) => apply_part_pose_in_process(project, model_files, r),
        PartPlacementRequest::InspectSetupParts { setup_id } => {
            let setup_idx = find_setup_idx(project, &setup_id)?;
            let part_cads = load_part_cads(project, model_files)?;
            Ok(PartPlacementOutcome::SetupParts(collect_setup_part_bounds(
                project, setup_idx, &part_cads,
            )))
        }
        PartPlacementRequest::TransformSketch(r) => apply_sketch_transform_in_process(project, r),
        PartPlacementRequest::Import2dTransformed(r) => apply_import_2d_in_process(project, r),
        PartPlacementRequest::InspectSketch { sketch_id } => {
            let idx = find_sketch_idx(project, &sketch_id)?;
            Ok(PartPlacementOutcome::Sketch(summarize_sketch(
                &project.sketches[idx],
            )))
        }
    }
}

fn apply_part_pose_in_process(
    project: &mut ProjectDocument,
    model_files: &BTreeMap<String, Vec<u8>>,
    r: P46PoseReq,
) -> Result<PartPlacementOutcome, StepError> {
    let setup_idx = find_setup_idx(project, &r.setup_id)?;
    let part_cads = load_part_cads(project, model_files)?;
    let (model_id, body_index) =
        parse_part_selector(&r.part_selector).map_err(|e| StepError::Execution(e.to_string()))?;
    let patch = PartPosePatch {
        lay_flat_face: r
            .lay_flat_face
            .map(|face_id| LayFlatTarget::FaceId { face_id }),
        rot_axis: r.rot_axis,
        rot_angle_deg: r.rot_angle_deg,
        drop_z0: r.drop_z0,
        ..PartPosePatch::default()
    };
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let ctx = QueryContext::empty().with_cad_docs(&part_cads);
    let res = session.execute_with_context(
        ProjectCommand::SetSetupPartPlacement {
            setup_idx,
            model_id,
            body_index,
            instance_id: None,
            transform: None,
            patch: Some(patch),
            mirror_x: None,
            mirror_y: None,
            included: None,
            z_ground: None,
            undo_label: None,
        },
        &ctx,
    );
    *project = session.into_document();
    res.map_err(|e| StepError::Execution(e.to_string()))?;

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
    Ok(PartPlacementOutcome::Pose(P46PoseReport {
        part,
        other_setup_poses,
    }))
}

fn apply_sketch_transform_in_process(
    project: &mut ProjectDocument,
    r: P46SketchTransformReq,
) -> Result<PartPlacementOutcome, StepError> {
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
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let res = session.execute(ProjectCommand::TransformSketchLayer {
        sketch_idx: idx,
        transform: xf,
        undo_label: None,
    });
    *project = session.into_document();
    res.map_err(|e| StepError::Execution(e.to_string()))?;
    Ok(PartPlacementOutcome::Sketch(summarize_sketch(
        &project.sketches[idx],
    )))
}

fn apply_import_2d_in_process(
    project: &mut ProjectDocument,
    r: P46Import2dTransformReq,
) -> Result<PartPlacementOutcome, StepError> {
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
                units_override: None,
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
    let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
    let res = session.execute(ProjectCommand::AddSketch {
        sketch: Box::new(sketch),
        initial_transform: Some(xf),
        undo_label: None,
    });
    *project = session.into_document();
    let idx = match res {
        Ok(CommandOutcome::SketchAdded { sketch_idx, .. }) => sketch_idx,
        Ok(other) => {
            return Err(StepError::Execution(format!(
                "unexpected AddSketch outcome: {other:?}"
            )));
        }
        Err(e) => return Err(StepError::Execution(e.to_string())),
    };
    let report = summarize_sketch(&project.sketches[idx]);
    Ok(PartPlacementOutcome::Sketch(report))
}

impl InProcessDriver {
    pub(super) fn p46_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: PartPlacementRequest,
    ) -> Result<PartPlacementOutcome, StepError> {
        in_process_p46_execute(project, model_files, req)
    }
}
