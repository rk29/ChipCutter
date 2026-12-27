//! D5 Part Placements, Model Pose, Arrange/Align, Parametric Patterns, & 2D Sheet Nesting command
//! handlers: `SetSetupModelPose`, `SetSetupPartPlacement`, `ReplaceSetupPartPlacements`,
//! `ArrangeSetupParts`, `AlignSetupParts`, `ApplyPartPattern`, `RemovePartPattern`,
//! `NestSetupSheet`, and `MigrateLegacyModelPose`.

use std::{borrow::Cow, collections::BTreeMap};

use chip_cad::{
    BodyId, CadDocument, FaceId, SurfaceKind, euler_xyz_deg_to_rotation_matrix,
    rotation_matrix_to_xyz_euler_deg,
};
use chip_cam::{
    PartPatternSpec, SetupModelTransform, SetupPartPlacement, SheetNestSpec, StockConfig,
};
use chip_math::{DVec3, RigidFrame3};
use serde::{Deserialize, Serialize};

use crate::{
    bundle::compose_setup_cad_document,
    commands::{
        CommandError, CommandOutcome, validate_finite, validate_setup_idx, validate_trimmed_id,
    },
    document::{ProjectDocument, seed_setup_part_placements_for_parts},
    history::UndoHistory,
    nesting::{SHEET_NEST_PATTERN_ID, nest_setup_sheet},
    patterns::{
        PartPatternReport, RemovePatternReport, apply_part_pattern, next_pattern_id,
        remove_part_pattern,
    },
    placement::{
        ArrangePartsOptions, PartAlignMode, SetupArrangeMode, ZGroundMode, align_setup_parts,
        arrange_setup_parts,
    },
    query::QueryContext,
};

/// Target surface normal for laying a part flat against `-Z` inside [`PartPosePatch`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayFlatTarget {
    /// Planar B-Rep face ID on the target part's [`CadDocument`].
    FaceId { face_id: u32 },
    /// Explicit local-space outward normal vector `[nx, ny, nz]`.
    Direction { normal: [f64; 3] },
}

/// Incremental CAD-aware pose patch applied by [`crate::ProjectCommand::SetSetupModelPose`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelPosePatch {
    #[serde(default)]
    pub reset: bool,
    #[serde(default)]
    pub y_up_to_z_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_axis: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_x_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_y_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_z_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_x_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_y_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_z_mm: Option<f64>,
    #[serde(default)]
    pub center_xy: bool,
    #[serde(default)]
    pub drop_z0: bool,
    #[serde(default)]
    pub align_top_z0: bool,
}

/// Incremental CAD-aware pose patch applied by [`crate::ProjectCommand::SetSetupPartPlacement`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PartPosePatch {
    #[serde(default)]
    pub reset: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lay_flat_face: Option<LayFlatTarget>,
    #[serde(default)]
    pub y_up_to_z_up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_axis: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_x_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_y_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rot_z_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_x_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_y_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub translate_z_mm: Option<f64>,
    #[serde(default)]
    pub center_xy: bool,
    #[serde(default)]
    pub drop_z0: bool,
    #[serde(default)]
    pub align_top_z0: bool,
}

/// Internal parameter bundle for [`handle_set_setup_part_placement`].
pub(crate) struct SetPartPlacementArgs {
    pub setup_idx: usize,
    pub model_id: String,
    pub body_index: Option<u32>,
    pub instance_id: Option<String>,
    pub transform: Option<SetupModelTransform>,
    pub patch: Option<PartPosePatch>,
    pub mirror_x: Option<bool>,
    pub mirror_y: Option<bool>,
    pub included: Option<bool>,
    pub z_ground: Option<ZGroundMode>,
    pub undo_label: Option<String>,
}

fn validate_model_transform(xf: &SetupModelTransform) -> Result<(), CommandError> {
    for (field, val) in [
        ("transform.rotate_deg[0]", xf.rotate_deg[0]),
        ("transform.rotate_deg[1]", xf.rotate_deg[1]),
        ("transform.rotate_deg[2]", xf.rotate_deg[2]),
        ("transform.translate_mm[0]", xf.translate_mm[0]),
        ("transform.translate_mm[1]", xf.translate_mm[1]),
        ("transform.translate_mm[2]", xf.translate_mm[2]),
    ] {
        validate_finite(val, field)?;
    }
    Ok(())
}

fn resolve_part_cads_map<'a>(
    doc: &ProjectDocument,
    ctx: &'a QueryContext<'a>,
) -> Option<Cow<'a, BTreeMap<String, CadDocument>>> {
    if let Some(docs) = ctx.cad_docs
        && !docs.is_empty()
    {
        return Some(Cow::Borrowed(docs));
    }
    if let Some(primary) = ctx.primary_cad
        && primary.has_3d_geometry()
    {
        let mut map = BTreeMap::new();
        let key = doc
            .primary_part_model()
            .map(|m| m.id.clone())
            .unwrap_or_else(|| "primary".to_string());
        map.insert(key, primary.clone());
        return Some(Cow::Owned(map));
    }
    None
}

fn require_part_cads_map<'a>(
    doc: &ProjectDocument,
    ctx: &'a QueryContext<'a>,
    command: &'static str,
) -> Result<Cow<'a, BTreeMap<String, CadDocument>>, CommandError> {
    resolve_part_cads_map(doc, ctx).ok_or(CommandError::MissingCadContext { command })
}

fn resolve_setup_cad_for_pose<'a>(
    doc: &ProjectDocument,
    setup_idx: usize,
    ctx: &'a QueryContext<'a>,
) -> Option<Cow<'a, CadDocument>> {
    if let Some(cad_docs) = ctx.cad_docs
        && !cad_docs.is_empty()
    {
        if let Ok(composed) = compose_setup_cad_document(doc, setup_idx, cad_docs)
            && composed.doc.has_3d_geometry()
        {
            return Some(Cow::Owned(composed.doc));
        }
        if let Some(first_part) = doc
            .models
            .iter()
            .find(|m| m.role.is_part())
            .and_then(|m| cad_docs.get(&m.id))
            && first_part.has_3d_geometry()
        {
            return Some(Cow::Borrowed(first_part));
        }
    }
    if let Some(primary) = ctx.primary_cad
        && primary.has_3d_geometry()
    {
        return Some(Cow::Borrowed(primary));
    }
    None
}

fn validate_axis_angle(axis: [f64; 3], angle_deg: f64) -> Result<DVec3, CommandError> {
    validate_finite(axis[0], "rot_axis[0]")?;
    validate_finite(axis[1], "rot_axis[1]")?;
    validate_finite(axis[2], "rot_axis[2]")?;
    validate_finite(angle_deg, "rot_angle_deg")?;
    let v = DVec3::from_array(axis);
    if v.length_squared() <= 1e-18 {
        return Err(CommandError::PlacementFailed {
            reason: "rotation axis must be non-zero".to_string(),
        });
    }
    Ok(v)
}

fn apply_optional_axis_overrides(
    target: &mut [f64; 3],
    vals: [Option<f64>; 3],
    fields: [&'static str; 3],
) -> Result<(), CommandError> {
    for i in 0..3 {
        if let Some(v) = vals[i] {
            validate_finite(v, fields[i])?;
            target[i] = v;
        }
    }
    Ok(())
}

// ── 16. SetSetupModelPose ──────────────────────────────────────────────────────────────────────

pub(crate) fn handle_set_setup_model_pose(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    transform: Option<SetupModelTransform>,
    patch: Option<ModelPosePatch>,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    if transform.is_none() && patch.is_none() {
        return Err(CommandError::EmptyUpdate {
            command: "SetSetupModelPose",
        });
    }

    let mut pose = transform.unwrap_or(doc.setups[setup_idx].model_transform);
    validate_model_transform(&pose)?;

    if let Some(p) = patch {
        if p.drop_z0 && p.align_top_z0 {
            return Err(CommandError::PlacementFailed {
                reason: "'drop_z0' and 'align_top_z0' cannot both be true".to_string(),
            });
        }
        if p.reset {
            pose = SetupModelTransform::IDENTITY;
        }
        let needs_aabb = p.center_xy || p.drop_z0 || p.align_top_z0;
        let cad_opt = resolve_setup_cad_for_pose(doc, setup_idx, ctx);
        if needs_aabb && cad_opt.is_none() {
            return Err(CommandError::MissingCadContext {
                command: "SetSetupModelPose",
            });
        }
        let target_bodies = doc.setups[setup_idx].target_bodies.clone();
        let pivot_for = |cur_pose: &SetupModelTransform| -> DVec3 {
            cad_opt
                .as_deref()
                .map(|c| cur_pose.posed_aabb_for_doc(c, &target_bodies))
                .filter(|bb| bb.is_valid())
                .map_or(DVec3::ZERO, |bb| bb.center())
        };

        if p.y_up_to_z_up {
            let pivot = pivot_for(&pose);
            pose = pose
                .rotated_axis_angle_deg(DVec3::X, 90.0, pivot)
                .map_err(|e| CommandError::PlacementFailed {
                    reason: e.to_string(),
                })?;
        }
        if p.rot_axis.is_some() != p.rot_angle_deg.is_some() {
            return Err(CommandError::PlacementFailed {
                reason: "'rot_axis' and 'rot_angle_deg' must be specified together".to_string(),
            });
        }
        if let (Some(axis), Some(angle_deg)) = (p.rot_axis, p.rot_angle_deg) {
            let axis_vec = validate_axis_angle(axis, angle_deg)?;
            let pivot = pivot_for(&pose);
            pose = pose
                .rotated_axis_angle_deg(axis_vec, angle_deg, pivot)
                .map_err(|e| CommandError::PlacementFailed {
                    reason: e.to_string(),
                })?;
        }
        apply_optional_axis_overrides(
            &mut pose.rotate_deg,
            [p.rot_x_deg, p.rot_y_deg, p.rot_z_deg],
            ["rotate_deg[0]", "rotate_deg[1]", "rotate_deg[2]"],
        )?;
        apply_optional_axis_overrides(
            &mut pose.translate_mm,
            [p.translate_x_mm, p.translate_y_mm, p.translate_z_mm],
            ["translate_mm[0]", "translate_mm[1]", "translate_mm[2]"],
        )?;
        validate_model_transform(&pose)?;

        if let Some(cad_doc) = cad_opt.as_deref() {
            if p.center_xy {
                let aabb = pose.posed_aabb_for_doc(cad_doc, &target_bodies);
                pose = pose.centered_xy_for_aabb(aabb);
            }
            if p.drop_z0 {
                let aabb = pose.posed_aabb_for_doc(cad_doc, &target_bodies);
                pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
            } else if p.align_top_z0 {
                let aabb = pose.posed_aabb_for_doc(cad_doc, &target_bodies);
                pose = pose.aligned_top_to_z0_for_aabb(aabb);
            }
        }
        validate_model_transform(&pose)?;
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    if pose == doc.setups[setup_idx].model_transform {
        return Ok(CommandOutcome::SetupModelPoseUpdated {
            setup_idx,
            setup_id,
            transform: pose,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.as_deref().unwrap_or("Set Setup Model Pose");
    history.record_before_edit(label, None, doc);
    doc.setups[setup_idx].model_transform = pose;
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupModelPoseUpdated {
        setup_idx,
        setup_id,
        transform: pose,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 17. SetSetupPartPlacement ──────────────────────────────────────────────────────────────────

struct PartGroundCtx<'a> {
    doc: &'a ProjectDocument,
    setup_idx: usize,
    part_cads: &'a BTreeMap<String, CadDocument>,
    part_doc: &'a CadDocument,
    body_filter: &'a [BodyId],
    mirror_x: bool,
    mirror_y: bool,
}

fn ground_part_z_for_mode(
    gctx: &PartGroundCtx<'_>,
    pose: &mut SetupModelTransform,
    mode: ZGroundMode,
) -> Result<(), CommandError> {
    let aabb = pose.posed_aabb_for_doc_mirrored(
        gctx.part_doc,
        gctx.body_filter,
        gctx.mirror_x,
        gctx.mirror_y,
    );
    if !aabb.is_valid() {
        return Err(CommandError::PlacementFailed {
            reason: "part has invalid or empty bounding box".to_string(),
        });
    }
    match mode {
        ZGroundMode::Zero => {
            *pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
        }
        ZGroundMode::CustomZ(z) => {
            validate_finite(z, "z_ground.custom_z")?;
            pose.translate_mm[2] += z - aabb.min.z;
        }
        ZGroundMode::StockBottom => {
            let composed = compose_setup_cad_document(gctx.doc, gctx.setup_idx, gctx.part_cads)
                .map_err(|e| CommandError::PlacementFailed { reason: e })?;
            let resolved = gctx.doc.setups[gctx.setup_idx]
                .resolve_with_sketches(&composed.doc, &gctx.doc.sketches, gctx.doc.display_units)
                .map_err(|e| CommandError::PlacementFailed {
                    reason: e.to_string(),
                })?;
            let wcs_frame = resolved.wcs_frame_posed();
            let (frame, target_z_wcs) = match &gctx.doc.setups[gctx.setup_idx].stock {
                StockConfig::RelativeBox { .. } | StockConfig::RelativeCylinder { .. } => (
                    RigidFrame3 {
                        origin_mm: DVec3::ZERO,
                        ..wcs_frame
                    },
                    0.0,
                ),
                StockConfig::FixedBox { .. } | StockConfig::FixedCylinder { .. } => {
                    let min_z = resolved.stock.aabb_wcs().min.z;
                    validate_finite(min_z, "stock.min_z")?;
                    (wcs_frame, min_z)
                }
            };
            let z_axis = frame.z_axis;
            let min_dot = (if z_axis.x >= 0.0 {
                aabb.min.x
            } else {
                aabb.max.x
            }) * z_axis.x
                + (if z_axis.y >= 0.0 {
                    aabb.min.y
                } else {
                    aabb.max.y
                }) * z_axis.y
                + (if z_axis.z >= 0.0 {
                    aabb.min.z
                } else {
                    aabb.max.z
                }) * z_axis.z;
            let part_min_z_wcs = min_dot - frame.origin_mm.dot(z_axis);
            let delta_wcs_z = target_z_wcs - part_min_z_wcs;
            validate_finite(delta_wcs_z, "z_ground.delta_wcs_z")?;
            let shift = if z_axis.z.abs() > 1e-6 {
                DVec3::new(0.0, 0.0, delta_wcs_z / z_axis.z)
            } else {
                z_axis * delta_wcs_z
            };
            pose.translate_mm[0] += shift.x;
            pose.translate_mm[1] += shift.y;
            pose.translate_mm[2] += shift.z;
        }
    }
    validate_model_transform(pose)
}

pub(crate) fn handle_set_setup_part_placement(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: SetPartPlacementArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let SetPartPlacementArgs {
        setup_idx,
        model_id,
        body_index,
        instance_id,
        transform,
        patch,
        mirror_x,
        mirror_y,
        included,
        z_ground,
        undo_label,
    } = args;

    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();
    let model_id = validate_trimmed_id(&model_id, "part model")?;

    if !doc
        .models
        .iter()
        .any(|m| m.role.is_part() && m.id == model_id)
    {
        return Err(CommandError::PartNotFound {
            setup_id,
            selector: model_id,
        });
    }

    let part_cads_opt = resolve_part_cads_map(doc, ctx);
    let empty_cads = BTreeMap::new();
    let part_cads: &BTreeMap<String, CadDocument> = part_cads_opt.as_deref().unwrap_or(&empty_cads);
    let part_doc = part_cads.get(&model_id);

    if let Some(bi) = body_index
        && let Some(pdoc) = part_doc
        && pdoc.body_display_name(BodyId(bi)).is_none()
    {
        return Err(CommandError::PartNotFound {
            setup_id,
            selector: format!("{model_id}:{bi}"),
        });
    }

    // Work on a cloned Setup candidate so any validation error leaves `doc` untouched & pushes 0 Undo.
    let mut cand_setup = doc.setups[setup_idx].clone();
    seed_setup_part_placements_for_parts(
        &mut cand_setup,
        &doc.models,
        part_cads,
        body_index.map(|_| model_id.as_str()),
    );

    let existing = if let Some(found) = cand_setup
        .part_placements
        .iter()
        .find(|p| p.matches_full_key(&model_id, body_index, instance_id.as_deref()))
        .cloned()
    {
        found
    } else if let Some(ref inst) = instance_id {
        return Err(CommandError::PartNotFound {
            setup_id,
            selector: format!("{model_id}#{inst}"),
        });
    } else {
        match body_index {
            Some(bi) => SetupPartPlacement::for_body(
                model_id.clone(),
                bi,
                part_doc
                    .and_then(|d| d.body_display_name(BodyId(bi)))
                    .filter(|s| !s.is_empty())
                    .map(str::to_string),
            ),
            None => SetupPartPlacement::new(model_id.clone()),
        }
    };

    let reset = patch.as_ref().is_some_and(|p| p.reset);
    let next_included = included.unwrap_or(existing.included);
    let next_mirror_x = mirror_x.unwrap_or(if reset { false } else { existing.mirror_x });
    let next_mirror_y = mirror_y.unwrap_or(if reset { false } else { existing.mirror_y });

    let mut pose = transform.unwrap_or(if reset {
        SetupModelTransform::IDENTITY
    } else {
        existing.transform
    });
    validate_model_transform(&pose)?;

    let body_filter: Vec<BodyId> = body_index.map(BodyId).into_iter().collect();

    if let Some(p) = patch {
        if p.drop_z0 && p.align_top_z0 {
            return Err(CommandError::PlacementFailed {
                reason: "'drop_z0' and 'align_top_z0' cannot both be true".to_string(),
            });
        }
        let mirrored_pivot = |cur_pose: &SetupModelTransform| -> DVec3 {
            part_doc
                .map(|d| {
                    cur_pose.posed_aabb_for_doc_mirrored(
                        d,
                        &body_filter,
                        next_mirror_x,
                        next_mirror_y,
                    )
                })
                .filter(|bb| bb.is_valid())
                .map_or(DVec3::ZERO, |bb| bb.center())
        };

        if let Some(lay_target) = p.lay_flat_face {
            let local_normal = match lay_target {
                LayFlatTarget::FaceId { face_id } => {
                    let pdoc = part_doc.ok_or(CommandError::MissingCadContext {
                        command: "SetSetupPartPlacement",
                    })?;
                    let face = pdoc.face(FaceId(face_id)).ok_or_else(|| {
                        CommandError::PlacementFailed {
                            reason: format!("face ID {face_id} not found in model '{model_id}'"),
                        }
                    })?;
                    let SurfaceKind::Plane { normal, .. } = face.surface else {
                        return Err(CommandError::PlacementFailed {
                            reason: format!(
                                "face ID {face_id} in model '{model_id}' is not planar"
                            ),
                        });
                    };
                    normal
                }
                LayFlatTarget::Direction { normal } => {
                    validate_finite(normal[0], "lay_flat_face.normal[0]")?;
                    validate_finite(normal[1], "lay_flat_face.normal[1]")?;
                    validate_finite(normal[2], "lay_flat_face.normal[2]")?;
                    let v = DVec3::from_array(normal);
                    if v.length_squared() <= 1e-18 {
                        return Err(CommandError::PlacementFailed {
                            reason: "lay_flat_face normal must be non-zero".to_string(),
                        });
                    }
                    v.normalize()
                }
            };
            let posed_normal = pose.transform_dir(local_normal);
            let pivot = mirrored_pivot(&pose);
            pose = pose.laid_flat_normal_to_neg_z(posed_normal, pivot);
        }

        if p.y_up_to_z_up {
            let pivot = mirrored_pivot(&pose);
            pose = pose
                .rotated_axis_angle_deg(DVec3::X, 90.0, pivot)
                .map_err(|e| CommandError::PlacementFailed {
                    reason: e.to_string(),
                })?;
        }

        if p.rot_axis.is_some() != p.rot_angle_deg.is_some() {
            return Err(CommandError::PlacementFailed {
                reason: "'rot_axis' and 'rot_angle_deg' must be specified together".to_string(),
            });
        }
        if let (Some(axis), Some(angle_deg)) = (p.rot_axis, p.rot_angle_deg) {
            let axis_vec = validate_axis_angle(axis, angle_deg)?;
            let pivot = mirrored_pivot(&pose);
            pose = pose
                .rotated_axis_angle_deg(axis_vec, angle_deg, pivot)
                .map_err(|e| CommandError::PlacementFailed {
                    reason: e.to_string(),
                })?;
        }

        apply_optional_axis_overrides(
            &mut pose.rotate_deg,
            [p.rot_x_deg, p.rot_y_deg, p.rot_z_deg],
            ["rotate_deg[0]", "rotate_deg[1]", "rotate_deg[2]"],
        )?;
        apply_optional_axis_overrides(
            &mut pose.translate_mm,
            [p.translate_x_mm, p.translate_y_mm, p.translate_z_mm],
            ["translate_mm[0]", "translate_mm[1]", "translate_mm[2]"],
        )?;
        validate_model_transform(&pose)?;

        if p.center_xy || p.drop_z0 || p.align_top_z0 {
            let pdoc = part_doc.ok_or(CommandError::MissingCadContext {
                command: "SetSetupPartPlacement",
            })?;
            if p.center_xy {
                let aabb = pose.posed_aabb_for_doc_mirrored(
                    pdoc,
                    &body_filter,
                    next_mirror_x,
                    next_mirror_y,
                );
                pose = pose.centered_xy_for_aabb(aabb);
            }
            if p.drop_z0 {
                let aabb = pose.posed_aabb_for_doc_mirrored(
                    pdoc,
                    &body_filter,
                    next_mirror_x,
                    next_mirror_y,
                );
                pose = pose.dropped_bottom_to_z0_for_aabb(aabb);
            } else if p.align_top_z0 {
                let aabb = pose.posed_aabb_for_doc_mirrored(
                    pdoc,
                    &body_filter,
                    next_mirror_x,
                    next_mirror_y,
                );
                pose = pose.aligned_top_to_z0_for_aabb(aabb);
            }
        }
        validate_model_transform(&pose)?;
    }

    if let Some(ground_mode) = z_ground {
        let pdoc = part_doc.ok_or(CommandError::MissingCadContext {
            command: "SetSetupPartPlacement",
        })?;
        let gctx = PartGroundCtx {
            doc,
            setup_idx,
            part_cads,
            part_doc: pdoc,
            body_filter: &body_filter,
            mirror_x: next_mirror_x,
            mirror_y: next_mirror_y,
        };
        ground_part_z_for_mode(&gctx, &mut pose, ground_mode)?;
    }

    let updated = SetupPartPlacement {
        model_id: model_id.clone(),
        body_index,
        body_name_hint: existing.body_name_hint,
        instance_id: instance_id.clone(),
        pattern_id: existing.pattern_id,
        included: next_included,
        transform: pose,
        mirror_x: next_mirror_x,
        mirror_y: next_mirror_y,
    };

    if let Some(slot) = cand_setup.part_placements.iter_mut().find(|p| {
        p.matches_full_key(
            &updated.model_id,
            updated.body_index,
            updated.instance_id.as_deref(),
        )
    }) {
        *slot = updated.clone();
    } else {
        cand_setup.part_placements.push(updated.clone());
    }

    if cand_setup.part_placements == doc.setups[setup_idx].part_placements
        && cand_setup.model_transform == doc.setups[setup_idx].model_transform
    {
        return Ok(CommandOutcome::SetupPartPlacementUpdated {
            setup_idx,
            setup_id,
            placement: updated,
            model_id,
            body_index,
            instance_id,
            mirror_x: next_mirror_x,
            mirror_y: next_mirror_y,
            included: next_included,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label
        .as_deref()
        .unwrap_or("Update Setup Part Placement");
    history.record_before_edit(label, None, doc);
    doc.setups[setup_idx].part_placements = cand_setup.part_placements;
    doc.setups[setup_idx].model_transform = cand_setup.model_transform;
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupPartPlacementUpdated {
        setup_idx,
        setup_id,
        placement: updated,
        model_id,
        body_index,
        instance_id,
        mirror_x: next_mirror_x,
        mirror_y: next_mirror_y,
        included: next_included,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 18. ReplaceSetupPartPlacements ─────────────────────────────────────────────────────────────

pub(crate) fn handle_replace_setup_part_placements(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    placements: Vec<SetupPartPlacement>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    for pl in &placements {
        let _ = validate_trimmed_id(&pl.model_id, "part model")?;
        validate_model_transform(&pl.transform)?;
    }

    let setup_id = doc.setups[setup_idx].id.clone();
    if doc.setups[setup_idx].part_placements == placements {
        return Ok(CommandOutcome::SetupPartPlacementsReplaced {
            setup_idx,
            setup_id,
            placement_count: placements.len(),
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label
        .as_deref()
        .unwrap_or("Update Setup Part Placements");
    history.record_before_edit(label, None, doc);
    let placement_count = placements.len();
    doc.setups[setup_idx].part_placements = placements;
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupPartPlacementsReplaced {
        setup_idx,
        setup_id,
        placement_count,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 19. ArrangeSetupParts ──────────────────────────────────────────────────────────────────────

pub(crate) fn handle_arrange_setup_parts(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    options: ArrangePartsOptions,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    validate_finite(options.gap_mm, "arrange.gap_mm")?;
    if let SetupArrangeMode::GridXY { max_row_width_mm } = options.mode {
        validate_finite(max_row_width_mm, "arrange.max_row_width_mm")?;
    }
    if let ZGroundMode::CustomZ(z) = options.ground_z {
        validate_finite(z, "arrange.ground_z")?;
    }
    let part_cads = require_part_cads_map(doc, ctx, "ArrangeSetupParts")?;

    let mut candidate = doc.clone();
    let report =
        arrange_setup_parts(&mut candidate, setup_idx, &part_cads, &options).map_err(|e| {
            CommandError::PlacementFailed {
                reason: e.to_string(),
            }
        })?;

    history.record_before_edit("Arrange Setup Parts", None, doc);
    let cand_setup = candidate.setups.swap_remove(setup_idx);
    doc.setups[setup_idx].part_placements = cand_setup.part_placements;
    doc.setups[setup_idx].model_transform = cand_setup.model_transform;
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupPartsArranged {
        setup_idx,
        setup_id,
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 20. AlignSetupParts ────────────────────────────────────────────────────────────────────────

pub(crate) fn handle_align_setup_parts(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    mode: PartAlignMode,
    part_keys: Vec<String>,
    reference_part: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let part_cads = require_part_cads_map(doc, ctx, "AlignSetupParts")?;

    let mut candidate = doc.clone();
    let report = align_setup_parts(
        &mut candidate,
        setup_idx,
        &part_cads,
        mode,
        &part_keys,
        reference_part.as_deref(),
    )
    .map_err(|e| CommandError::PlacementFailed {
        reason: e.to_string(),
    })?;

    history.record_before_edit("Align Setup Parts", None, doc);
    let cand_setup = candidate.setups.swap_remove(setup_idx);
    doc.setups[setup_idx].part_placements = cand_setup.part_placements;
    doc.setups[setup_idx].model_transform = cand_setup.model_transform;
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupPartsAligned {
        setup_idx,
        setup_id,
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 21. ApplyPartPattern ───────────────────────────────────────────────────────────────────────

fn validate_pattern_spec_finiteness(spec: &PartPatternSpec) -> Result<(), CommandError> {
    match *spec {
        PartPatternSpec::Rectangular2D {
            spacing_x_mm,
            spacing_y_mm,
            ..
        } => {
            validate_finite(spacing_x_mm, "pattern.spacing_x_mm")?;
            validate_finite(spacing_y_mm, "pattern.spacing_y_mm")?;
        }
        PartPatternSpec::Polar2D {
            center_xy_mm,
            radius_mm,
            start_angle_deg,
            sweep_deg,
            ..
        } => {
            validate_finite(center_xy_mm[0], "pattern.center_xy_mm[0]")?;
            validate_finite(center_xy_mm[1], "pattern.center_xy_mm[1]")?;
            validate_finite(radius_mm, "pattern.radius_mm")?;
            validate_finite(start_angle_deg, "pattern.start_angle_deg")?;
            validate_finite(sweep_deg, "pattern.sweep_deg")?;
        }
        PartPatternSpec::Mirror { offset_mm, .. } => {
            validate_finite(offset_mm, "pattern.offset_mm")?;
        }
    }
    Ok(())
}

fn ensure_pattern_spec_id(setup: &chip_cam::Setup, spec: &mut PartPatternSpec) {
    let prefix = match spec {
        PartPatternSpec::Rectangular2D { .. } => "rect",
        PartPatternSpec::Polar2D { .. } => "polar",
        PartPatternSpec::Mirror { .. } => "mirror",
    };
    let needs_id = spec.pattern_id().trim().is_empty();
    if needs_id {
        let generated = next_pattern_id(setup, prefix);
        match spec {
            PartPatternSpec::Rectangular2D { pattern_id, .. }
            | PartPatternSpec::Polar2D { pattern_id, .. }
            | PartPatternSpec::Mirror { pattern_id, .. } => *pattern_id = generated,
        }
    }
}

pub(crate) fn handle_apply_part_pattern(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    specs: Vec<PartPatternSpec>,
    undo_label: Option<String>,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    if specs.is_empty() {
        return Err(CommandError::EmptyPatternBatch);
    }
    for spec in &specs {
        validate_pattern_spec_finiteness(spec)?;
    }
    let part_cads = require_part_cads_map(doc, ctx, "ApplyPartPattern")?;

    let mut candidate = doc.clone();
    let mut reports: Vec<PartPatternReport> = Vec::with_capacity(specs.len());
    let mut pattern_ids: Vec<String> = Vec::with_capacity(specs.len());
    let mut total_generated_instances = 0usize;

    for mut spec in specs {
        ensure_pattern_spec_id(&candidate.setups[setup_idx], &mut spec);
        let rep = apply_part_pattern(&mut candidate, setup_idx, &part_cads, spec).map_err(|e| {
            CommandError::PatternFailed {
                reason: e.to_string(),
            }
        })?;
        pattern_ids.push(rep.pattern_id.clone());
        total_generated_instances += rep.derived_count;
        reports.push(rep);
    }

    let label = undo_label.as_deref().unwrap_or("Apply Part Pattern");
    history.record_before_edit(label, None, doc);
    let cand_setup = candidate.setups.swap_remove(setup_idx);
    doc.setups[setup_idx].part_placements = cand_setup.part_placements;
    doc.setups[setup_idx].part_patterns = cand_setup.part_patterns;
    doc.setups[setup_idx].model_transform = cand_setup.model_transform;
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PartPatternApplied {
        setup_idx,
        setup_id,
        pattern_ids,
        total_generated_instances,
        reports,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 22. RemovePartPattern ──────────────────────────────────────────────────────────────────────

pub(crate) fn handle_remove_part_pattern(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    pattern_id: Option<String>,
    clear_sheet_nest: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();

    let target_pid = match pattern_id {
        Some(raw) => Some(validate_trimmed_id(&raw, "pattern")?),
        None => None,
    };

    let setup_ref = &doc.setups[setup_idx];
    let had_sheet_nest = setup_ref.sheet_nest.is_some();

    if let Some(ref pid) = target_pid {
        let has_spec = setup_ref
            .part_patterns
            .iter()
            .any(|p| p.pattern_id() == pid);
        let has_placements = setup_ref
            .part_placements
            .iter()
            .any(|p| p.pattern_id.as_deref() == Some(pid.as_str()));
        let clearing_nest_only = pid == SHEET_NEST_PATTERN_ID && clear_sheet_nest && had_sheet_nest;
        if !has_spec && !has_placements && !clearing_nest_only {
            return Err(CommandError::PatternNotFound {
                setup_id,
                pattern_id: pid.clone(),
            });
        }
    }

    let has_any_pattern_state = !setup_ref.part_patterns.is_empty()
        || setup_ref
            .part_placements
            .iter()
            .any(|p| p.pattern_id.is_some());
    let will_clear_nest = clear_sheet_nest && had_sheet_nest;
    if target_pid.is_none() && !has_any_pattern_state && !will_clear_nest {
        return Ok(CommandOutcome::PartPatternRemoved {
            setup_idx,
            setup_id: setup_id.clone(),
            report: RemovePatternReport {
                setup_id,
                removed_pattern_ids: Vec::new(),
                removed_instance_count: 0,
                remaining_placement_count: setup_ref.part_placements.len(),
            },
            sheet_nest_cleared: false,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let undo_label = if target_pid.as_deref() == Some(SHEET_NEST_PATTERN_ID) && clear_sheet_nest {
        "Clear Sheet Nest"
    } else if target_pid.is_none() {
        "Clear Part Patterns"
    } else {
        "Remove Part Pattern"
    };
    history.record_before_edit(undo_label, None, doc);

    let report = match remove_part_pattern(doc, setup_idx, target_pid.as_deref()) {
        Ok(rep) => rep,
        Err(_) if target_pid.as_deref() == Some(SHEET_NEST_PATTERN_ID) && will_clear_nest => {
            RemovePatternReport {
                setup_id: setup_id.clone(),
                removed_pattern_ids: vec![SHEET_NEST_PATTERN_ID.to_string()],
                removed_instance_count: 0,
                remaining_placement_count: doc.setups[setup_idx].part_placements.len(),
            }
        }
        Err(e) => {
            return Err(CommandError::PatternFailed {
                reason: e.to_string(),
            });
        }
    };

    let sheet_nest_cleared = if will_clear_nest {
        doc.setups[setup_idx].sheet_nest = None;
        true
    } else {
        false
    };

    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::PartPatternRemoved {
        setup_idx,
        setup_id,
        report,
        sheet_nest_cleared,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 23. NestSetupSheet ─────────────────────────────────────────────────────────────────────────

pub(crate) fn handle_nest_setup_sheet(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    spec: SheetNestSpec,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    validate_finite(spec.sheet_width_mm, "sheet_nest.sheet_width_mm")?;
    validate_finite(spec.sheet_height_mm, "sheet_nest.sheet_height_mm")?;
    validate_finite(spec.border_margin_mm, "sheet_nest.border_margin_mm")?;
    validate_finite(spec.part_spacing_mm, "sheet_nest.part_spacing_mm")?;
    if let Some(td) = spec.tool_diameter_mm {
        validate_finite(td, "sheet_nest.tool_diameter_mm")?;
    }
    let part_cads = require_part_cads_map(doc, ctx, "NestSetupSheet")?;

    let mut candidate = doc.clone();
    let report = nest_setup_sheet(&mut candidate, setup_idx, &part_cads, &spec).map_err(|e| {
        CommandError::NestFailed {
            reason: e.to_string(),
        }
    })?;

    history.record_before_edit("Nest Parts on Sheet", None, doc);
    let cand_setup = candidate.setups.swap_remove(setup_idx);
    doc.setups[setup_idx].part_placements = cand_setup.part_placements;
    doc.setups[setup_idx].part_patterns = cand_setup.part_patterns;
    doc.setups[setup_idx].sheet_nest = cand_setup.sheet_nest;
    doc.setups[setup_idx].stock = cand_setup.stock;
    doc.setups[setup_idx].model_transform = cand_setup.model_transform;
    let setup_id = doc.setups[setup_idx].id.clone();
    let (invalidated_setup_ids, invalidated_op_ids) =
        doc.mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx);

    Ok(CommandOutcome::SetupSheetNested {
        setup_idx,
        setup_id,
        report,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

// ── 24. MigrateLegacyModelPose ─────────────────────────────────────────────────────────────────

pub(crate) fn handle_migrate_legacy_model_pose(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    clear_only: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let setup_id = doc.setups[setup_idx].id.clone();

    let legacy_entry = doc.primary_part_model_index().and_then(|m_idx| {
        let xf = doc.models.get(m_idx)?.transform;
        let has_legacy_rigid_pose = xf.rotate_deg.iter().any(|v| v.abs() > 1e-9)
            || xf.translate_mm.iter().any(|v| v.abs() > 1e-9);
        has_legacy_rigid_pose.then_some((m_idx, xf))
    });

    let Some((model_idx, legacy_xf)) = legacy_entry else {
        return Ok(CommandOutcome::LegacyModelPoseMigrated {
            setup_idx,
            setup_id,
            migrated: false,
            cleared_only: clear_only,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    };

    let migrated_pose = if !clear_only {
        for (field, val) in [
            ("legacy_transform.rotate_deg[0]", legacy_xf.rotate_deg[0]),
            ("legacy_transform.rotate_deg[1]", legacy_xf.rotate_deg[1]),
            ("legacy_transform.rotate_deg[2]", legacy_xf.rotate_deg[2]),
            (
                "legacy_transform.translate_mm[0]",
                legacy_xf.translate_mm[0],
            ),
            (
                "legacy_transform.translate_mm[1]",
                legacy_xf.translate_mm[1],
            ),
            (
                "legacy_transform.translate_mm[2]",
                legacy_xf.translate_mm[2],
            ),
        ] {
            validate_finite(val, field)?;
        }
        let pre_setup_pose = doc.setups[setup_idx].model_transform;
        let legacy_r = euler_xyz_deg_to_rotation_matrix(legacy_xf.rotate_deg);
        let legacy_t = DVec3::from_array(legacy_xf.translate_mm);
        let cur_r = pre_setup_pose.rotation_matrix();
        let cur_t = DVec3::from_array(pre_setup_pose.translate_mm);
        let composed_r = cur_r * legacy_r;
        let composed_t = cur_r * legacy_t + cur_t;
        let pose = SetupModelTransform::with_euler_deg(
            rotation_matrix_to_xyz_euler_deg(composed_r),
            [composed_t.x, composed_t.y, composed_t.z],
        );
        validate_model_transform(&pose)?;
        Some(pose)
    } else {
        None
    };

    let label = if clear_only {
        "Clear Legacy Model Pose"
    } else {
        "Migrate Legacy Model Pose to Active Setup"
    };
    history.record_before_edit(label, None, doc);

    doc.models[model_idx].transform.rotate_deg = [0.0; 3];
    doc.models[model_idx].transform.translate_mm = [0.0; 3];
    if let Some(pose) = migrated_pose {
        doc.setups[setup_idx].model_transform = pose;
    }

    let mut invalidated_setup_ids = Vec::with_capacity(doc.setups.len());
    let mut invalidated_op_ids = Vec::new();
    for setup in &mut doc.setups {
        invalidated_setup_ids.push(setup.id.clone());
        for op in &mut setup.operations {
            op.mark_dirty();
            invalidated_op_ids.push(op.id.clone());
        }
    }

    Ok(CommandOutcome::LegacyModelPoseMigrated {
        setup_idx,
        setup_id,
        migrated: true,
        cleared_only: clear_only,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}
