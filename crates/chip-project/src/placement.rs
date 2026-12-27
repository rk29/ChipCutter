//! UI-agnostic multi-model and multi-body STEP placement, arrangement, alignment, and Z-grounding
//! engine (`chip-project`).
//!
//! Every placement mutation updates `Setup.part_placements` deterministically, validates inputs
//! before mutating project state, and marks affected Setup operations (plus downstream carryover
//! dependents) `Dirty` so toolpath caches and composed CAD views stay consistent.

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument};
use chip_cam::{PartSelector, SetupModelTransform, SetupPartPlacement, StockConfig};
use chip_math::{Aabb3, DVec3, RigidFrame3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{bundle::compose_setup_cad_document, document::ProjectDocument};

/// Spatial arrangement layout mode for [`arrange_setup_parts`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SetupArrangeMode {
    /// Pack included parts left-to-right along `+X` with `gap_mm` spacing, centered at `Y = 0`.
    LinearX,
    /// Pack included parts front-to-back along `+Y` with `gap_mm` spacing, centered at `X = 0`.
    LinearY,
    /// Pack included parts into `+X` rows, wrapping to `+Y` rows when row width exceeds
    /// `max_row_width_mm`.
    GridXY { max_row_width_mm: f64 },
}

/// Alignment plane/axis mode for [`align_setup_parts`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartAlignMode {
    /// Align `min.z` of each selected part to the reference part's `min.z`.
    Bottoms,
    /// Align `max.z` of each selected part to the reference part's `max.z`.
    Tops,
    /// Align X midpoint `(min.x + max.x) * 0.5` of each selected part to the reference part.
    CenterX,
    /// Align Y midpoint `(min.y + max.y) * 0.5` of each selected part to the reference part.
    CenterY,
}

/// Z-grounding target for [`arrange_setup_parts`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZGroundMode {
    /// Ground each arranged part's `min.z` to `Z = 0.0`.
    Zero,
    /// Ground each arranged part's `min.z` to the resolved Setup stock bottom Z.
    StockBottom,
    /// Ground each arranged part's `min.z` to an explicit Z coordinate (`mm`).
    CustomZ(f64),
}

/// Options controlling [`arrange_setup_parts`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArrangePartsOptions {
    pub mode: SetupArrangeMode,
    pub gap_mm: f64,
    pub ground_z: ZGroundMode,
    /// Optional subset of part selectors (`<model_id>` or `<model_id>:<body_index>`).
    /// When empty, all included parts in the Setup are arranged.
    #[serde(default)]
    pub part_selectors: Vec<String>,
}

impl Default for ArrangePartsOptions {
    fn default() -> Self {
        Self {
            mode: SetupArrangeMode::LinearX,
            gap_mm: 5.0,
            ground_z: ZGroundMode::Zero,
            part_selectors: Vec::new(),
        }
    }
}

impl ArrangePartsOptions {
    /// Creates linear `+X` arrangement options with the given gap and Z grounding.
    pub fn linear_x(gap_mm: f64, ground_z: ZGroundMode) -> Self {
        Self {
            mode: SetupArrangeMode::LinearX,
            gap_mm,
            ground_z,
            part_selectors: Vec::new(),
        }
    }

    /// Creates linear `+Y` arrangement options with the given gap and Z grounding.
    pub fn linear_y(gap_mm: f64, ground_z: ZGroundMode) -> Self {
        Self {
            mode: SetupArrangeMode::LinearY,
            gap_mm,
            ground_z,
            part_selectors: Vec::new(),
        }
    }

    /// Creates 2D grid arrangement options with the given gap, row width, and Z grounding.
    pub fn grid_xy(gap_mm: f64, max_row_width_mm: f64, ground_z: ZGroundMode) -> Self {
        Self {
            mode: SetupArrangeMode::GridXY { max_row_width_mm },
            gap_mm,
            ground_z,
            part_selectors: Vec::new(),
        }
    }
}

/// Per-part posed bounds and translation summary returned by [`arrange_setup_parts`] and
/// [`align_setup_parts`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArrangedPartSummary {
    pub part_key: String,
    pub model_id: String,
    pub body_index: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    pub bounds_min_mm: [f64; 3],
    pub bounds_max_mm: [f64; 3],
    pub translate_mm: [f64; 3],
}

/// Structured summary returned by [`arrange_setup_parts`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ArrangePartsReport {
    pub setup_id: String,
    pub arranged_parts: Vec<ArrangedPartSummary>,
    pub row_count: usize,
    pub total_bounds_min_mm: [f64; 3],
    pub total_bounds_max_mm: [f64; 3],
}

/// Structured summary returned by [`align_setup_parts`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignPartsReport {
    pub setup_id: String,
    pub align_mode: PartAlignMode,
    pub reference_part_key: String,
    pub target_coord_mm: f64,
    pub aligned_parts: Vec<ArrangedPartSummary>,
}

/// Structured validation and execution errors for multi-part placement operations.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum PlacementError {
    #[error("setup index {0} is out of bounds")]
    SetupIndexOutOfBounds(usize),
    #[error("invalid gap_mm ({0}): must be finite and >= 0.0")]
    InvalidGap(f64),
    #[error("invalid max_row_width_mm ({0}): must be finite and > 0.0")]
    InvalidMaxRowWidth(f64),
    #[error("invalid custom Z ({0}): must be finite")]
    InvalidCustomZ(f64),
    #[error("unknown part selector '{0}'")]
    UnknownPart(String),
    #[error("part '{0}' is excluded in setup '{1}'")]
    ExcludedPart(String, String),
    #[error("no included parts with valid 3D geometry found in setup '{0}'")]
    NoIncludedParts(String),
    #[error("CAD document missing for part model '{0}'")]
    MissingPartCad(String),
    #[error("part '{0}' has invalid or empty bounding box")]
    InvalidPartBounds(String),
    #[error("invalid part selector '{0}': {1}")]
    InvalidPartSelector(String, String),
    #[error("invalid placement transform: {0}")]
    InvalidTransform(String),
}

/// Parses a full part selector of the form `<model_id>[:<body_index>][#<instance_id>]`.
pub fn parse_part_key_selector(raw: &str) -> Result<PartSelector, PlacementError> {
    PartSelector::parse(raw)
        .map_err(|msg| PlacementError::InvalidPartSelector(raw.to_string(), msg))
}

/// Parses a part selector of the form `<model_id>` or `<model_id>:<body_index>` (ignoring any
/// optional `#<instance_id>` suffix for legacy callers).
pub fn parse_part_selector(raw: &str) -> Result<(String, Option<u32>), PlacementError> {
    let sel = parse_part_key_selector(raw)?;
    Ok((sel.model_id, sel.body_index))
}

fn format_part_key(pl: &SetupPartPlacement) -> String {
    pl.part_key().selector_string()
}

fn resolve_target_indices(
    placements: &[SetupPartPlacement],
    selectors: &[String],
    setup_id: &str,
) -> Result<Vec<usize>, PlacementError> {
    if selectors.is_empty() {
        let indices: Vec<usize> = placements
            .iter()
            .enumerate()
            .filter_map(|(i, p)| if p.included { Some(i) } else { None })
            .collect();
        if indices.is_empty() {
            return Err(PlacementError::NoIncludedParts(setup_id.to_string()));
        }
        return Ok(indices);
    }

    let mut indices = Vec::with_capacity(selectors.len());
    for sel in selectors {
        let parsed = parse_part_key_selector(sel)?;
        let mut matched_any = false;
        for (i, p) in placements.iter().enumerate() {
            let is_match = if parsed.instance_id.is_some() {
                p.matches_full_key(
                    &parsed.model_id,
                    parsed.body_index,
                    parsed.instance_id.as_deref(),
                )
            } else if parsed.body_index.is_some() {
                p.model_id == parsed.model_id && p.body_index == parsed.body_index
            } else {
                p.matches_key(&parsed.model_id, None) || p.model_id == parsed.model_id
            };
            if is_match {
                matched_any = true;
                if !p.included {
                    return Err(PlacementError::ExcludedPart(
                        sel.clone(),
                        setup_id.to_string(),
                    ));
                }
                if !indices.contains(&i) {
                    indices.push(i);
                }
            }
        }
        if !matched_any {
            return Err(PlacementError::UnknownPart(sel.clone()));
        }
    }
    Ok(indices)
}

fn resolve_reference_index(
    placements: &[SetupPartPlacement],
    reference_part: Option<&str>,
    target_indices: &[usize],
    setup_id: &str,
) -> Result<usize, PlacementError> {
    let Some(ref_sel) = reference_part else {
        return target_indices
            .first()
            .copied()
            .ok_or_else(|| PlacementError::NoIncludedParts(setup_id.to_string()));
    };
    let parsed = parse_part_key_selector(ref_sel)?;
    let pos = if parsed.instance_id.is_some() {
        placements.iter().position(|p| {
            p.matches_full_key(
                &parsed.model_id,
                parsed.body_index,
                parsed.instance_id.as_deref(),
            )
        })
    } else if parsed.body_index.is_some() {
        placements
            .iter()
            .position(|p| p.matches_key(&parsed.model_id, parsed.body_index))
    } else {
        placements
            .iter()
            .position(|p| p.matches_key(&parsed.model_id, None))
            .or_else(|| {
                placements
                    .iter()
                    .position(|p| p.model_id == parsed.model_id)
            })
    };
    let idx = pos.ok_or_else(|| PlacementError::UnknownPart(ref_sel.to_string()))?;
    if !placements[idx].included {
        return Err(PlacementError::ExcludedPart(
            ref_sel.to_string(),
            setup_id.to_string(),
        ));
    }
    Ok(idx)
}

fn compute_part_posed_aabb(
    pl: &SetupPartPlacement,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<Aabb3, PlacementError> {
    let doc = part_cads
        .get(&pl.model_id)
        .ok_or_else(|| PlacementError::MissingPartCad(pl.model_id.clone()))?;
    let body_filter: Vec<BodyId> = pl.body_index.map(BodyId).into_iter().collect();
    let aabb = pl.posed_aabb_for_doc(doc, &body_filter);
    if !aabb.is_valid() {
        return Err(PlacementError::InvalidPartBounds(format_part_key(pl)));
    }
    Ok(aabb)
}

enum GroundZPlan {
    WorldMinZ(f64),
    WcsMinZ {
        wcs_frame: RigidFrame3,
        target_z_wcs: f64,
    },
}

fn resolve_ground_z(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    ground_z: ZGroundMode,
) -> Result<GroundZPlan, PlacementError> {
    match ground_z {
        ZGroundMode::Zero => Ok(GroundZPlan::WorldMinZ(0.0)),
        ZGroundMode::CustomZ(z) => {
            if !z.is_finite() {
                return Err(PlacementError::InvalidCustomZ(z));
            }
            Ok(GroundZPlan::WorldMinZ(z))
        }
        ZGroundMode::StockBottom => {
            let composed = compose_setup_cad_document(project, setup_idx, part_cads)
                .map_err(PlacementError::InvalidTransform)?;
            let resolved = project.setups[setup_idx]
                .resolve_with_sketches(&composed.doc, &project.sketches, project.display_units)
                .map_err(|e| PlacementError::InvalidTransform(e.to_string()))?;
            let wcs_frame = resolved.wcs_frame_posed();
            match &project.setups[setup_idx].stock {
                // Relative stock floats around the composed parts; grounding to `model_min_z - bottom_offset`
                // would ratchet parts downward on every repeated call. Ground along setup WCS Z to a
                // stable common origin plane (`0.0`) so repeated calls are strictly idempotent.
                StockConfig::RelativeBox { .. } | StockConfig::RelativeCylinder { .. } => {
                    Ok(GroundZPlan::WcsMinZ {
                        wcs_frame: RigidFrame3 {
                            origin_mm: DVec3::ZERO,
                            ..wcs_frame
                        },
                        target_z_wcs: 0.0,
                    })
                }
                StockConfig::FixedBox { .. } | StockConfig::FixedCylinder { .. } => {
                    let stock_min_z_wcs = resolved.stock.aabb_wcs().min.z;
                    if !stock_min_z_wcs.is_finite() {
                        return Err(PlacementError::InvalidCustomZ(stock_min_z_wcs));
                    }
                    Ok(GroundZPlan::WcsMinZ {
                        wcs_frame,
                        target_z_wcs: stock_min_z_wcs,
                    })
                }
            }
        }
    }
}

fn compute_ground_shift_world(xy_bb: &Aabb3, plan: &GroundZPlan) -> Result<DVec3, PlacementError> {
    match plan {
        GroundZPlan::WorldMinZ(target_z) => Ok(DVec3::new(0.0, 0.0, target_z - xy_bb.min.z)),
        GroundZPlan::WcsMinZ {
            wcs_frame,
            target_z_wcs,
        } => {
            let z_axis = wcs_frame.z_axis;
            let min_dot = (if z_axis.x >= 0.0 {
                xy_bb.min.x
            } else {
                xy_bb.max.x
            }) * z_axis.x
                + (if z_axis.y >= 0.0 {
                    xy_bb.min.y
                } else {
                    xy_bb.max.y
                }) * z_axis.y
                + (if z_axis.z >= 0.0 {
                    xy_bb.min.z
                } else {
                    xy_bb.max.z
                }) * z_axis.z;
            let part_min_z_wcs = min_dot - wcs_frame.origin_mm.dot(z_axis);
            let delta_wcs_z = target_z_wcs - part_min_z_wcs;
            if !delta_wcs_z.is_finite() {
                return Err(PlacementError::InvalidCustomZ(delta_wcs_z));
            }
            if z_axis.z.abs() > 1e-6 {
                Ok(DVec3::new(0.0, 0.0, delta_wcs_z / z_axis.z))
            } else {
                Ok(z_axis * delta_wcs_z)
            }
        }
    }
}

fn make_summary(pl: &SetupPartPlacement, aabb: &Aabb3) -> ArrangedPartSummary {
    ArrangedPartSummary {
        part_key: format_part_key(pl),
        model_id: pl.model_id.clone(),
        body_index: pl.body_index,
        instance_id: pl.instance_id.clone(),
        bounds_min_mm: [aabb.min.x, aabb.min.y, aabb.min.z],
        bounds_max_mm: [aabb.max.x, aabb.max.y, aabb.max.z],
        translate_mm: pl.transform.translate_mm,
    }
}

/// Arranges included (or explicitly selected) parts in `project.setups[setup_idx]` in linear `+X`
/// or 2D row-wrapped `+X/+Y` grid order, grounding each part's `min.z` per `options.ground_z`.
///
/// Validates all options, selectors, and CAD bounds before mutating `project`, then updates
/// `Setup.part_placements` and marks Setup operations (plus downstream carryover dependents)
/// `Dirty`.
pub(crate) fn arrange_setup_parts(
    project: &mut ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    options: &ArrangePartsOptions,
) -> Result<ArrangePartsReport, PlacementError> {
    if setup_idx >= project.setups.len() {
        return Err(PlacementError::SetupIndexOutOfBounds(setup_idx));
    }
    if !options.gap_mm.is_finite() || options.gap_mm < 0.0 {
        return Err(PlacementError::InvalidGap(options.gap_mm));
    }
    if let SetupArrangeMode::GridXY { max_row_width_mm } = options.mode
        && (!max_row_width_mm.is_finite() || max_row_width_mm <= 0.0)
    {
        return Err(PlacementError::InvalidMaxRowWidth(max_row_width_mm));
    }

    let setup_id = project.setups[setup_idx].id.clone();
    let ground_plan = resolve_ground_z(project, setup_idx, part_cads, options.ground_z)?;

    let mut working = project.effective_setup_part_placements(setup_idx, part_cads);
    let target_indices = resolve_target_indices(&working, &options.part_selectors, &setup_id)?;

    // Pre-compute all current posed AABBs so any missing CAD / empty bounds fails cleanly
    // before mutating `project`.
    let mut aabbs: Vec<(usize, Aabb3)> = Vec::with_capacity(target_indices.len());
    for &idx in &target_indices {
        let aabb = compute_part_posed_aabb(&working[idx], part_cads)?;
        aabbs.push((idx, aabb));
    }

    let mut cursor_x = 0.0_f64;
    let mut cursor_y = 0.0_f64;
    let mut row_max_depth_y = 0.0_f64;
    let mut row_count = match options.mode {
        SetupArrangeMode::LinearY => aabbs.len().max(1),
        SetupArrangeMode::LinearX | SetupArrangeMode::GridXY { .. } => 1_usize,
    };
    let mut summaries = Vec::with_capacity(aabbs.len());
    let mut total_aabb = Aabb3::EMPTY;

    for (idx, cur_bb) in aabbs {
        let size = cur_bb.size();
        let (dx, dy) = match options.mode {
            SetupArrangeMode::LinearX => {
                let dx = cursor_x - cur_bb.min.x;
                let dy = -(cur_bb.min.y + cur_bb.max.y) * 0.5;
                cursor_x += size.x + options.gap_mm;
                (dx, dy)
            }
            SetupArrangeMode::LinearY => {
                let dx = -(cur_bb.min.x + cur_bb.max.x) * 0.5;
                let dy = cursor_y - cur_bb.min.y;
                cursor_y += size.y + options.gap_mm;
                (dx, dy)
            }
            SetupArrangeMode::GridXY { max_row_width_mm } => {
                if cursor_x > 0.0 && cursor_x + size.x > max_row_width_mm {
                    cursor_x = 0.0;
                    cursor_y += row_max_depth_y + options.gap_mm;
                    row_max_depth_y = 0.0;
                    row_count += 1;
                }
                let dx = cursor_x - cur_bb.min.x;
                let dy = cursor_y - cur_bb.min.y;
                cursor_x += size.x + options.gap_mm;
                row_max_depth_y = row_max_depth_y.max(size.y);
                (dx, dy)
            }
        };
        let xy_bb = Aabb3::new(
            cur_bb.min + DVec3::new(dx, dy, 0.0),
            cur_bb.max + DVec3::new(dx, dy, 0.0),
        );
        let ground_shift = compute_ground_shift_world(&xy_bb, &ground_plan)?;
        let total_shift = DVec3::new(dx, dy, 0.0) + ground_shift;

        let pl = &mut working[idx];
        let next_t = [
            pl.transform.translate_mm[0] + total_shift.x,
            pl.transform.translate_mm[1] + total_shift.y,
            pl.transform.translate_mm[2] + total_shift.z,
        ];
        let next_xf = SetupModelTransform::with_euler_deg(pl.transform.rotate_deg, next_t);
        next_xf
            .validate()
            .map_err(|e| PlacementError::InvalidTransform(e.to_string()))?;
        pl.transform = next_xf;

        let new_bb = Aabb3::new(cur_bb.min + total_shift, cur_bb.max + total_shift);
        total_aabb = total_aabb.union(&new_bb);
        summaries.push(make_summary(pl, &new_bb));
    }

    let setup = &mut project.setups[setup_idx];
    setup.part_placements = working;
    setup.model_transform = SetupModelTransform::IDENTITY;
    project.mark_setup_and_carryover_dependents_dirty(setup_idx);

    Ok(ArrangePartsReport {
        setup_id,
        arranged_parts: summaries,
        row_count,
        total_bounds_min_mm: [total_aabb.min.x, total_aabb.min.y, total_aabb.min.z],
        total_bounds_max_mm: [total_aabb.max.x, total_aabb.max.y, total_aabb.max.z],
    })
}

/// Aligns selected (or all included) parts in `project.setups[setup_idx]` to a shared reference
/// plane/axis (`Bottoms`, `Tops`, `CenterX`, `CenterY`) without disturbing non-selected parts.
pub(crate) fn align_setup_parts(
    project: &mut ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    mode: PartAlignMode,
    part_selectors: &[String],
    reference_part: Option<&str>,
) -> Result<AlignPartsReport, PlacementError> {
    if setup_idx >= project.setups.len() {
        return Err(PlacementError::SetupIndexOutOfBounds(setup_idx));
    }

    let setup_id = project.setups[setup_idx].id.clone();
    let mut working = project.effective_setup_part_placements(setup_idx, part_cads);
    let target_indices = resolve_target_indices(&working, part_selectors, &setup_id)?;
    let ref_idx = resolve_reference_index(&working, reference_part, &target_indices, &setup_id)?;

    let ref_aabb = compute_part_posed_aabb(&working[ref_idx], part_cads)?;
    let ref_key = format_part_key(&working[ref_idx]);
    let target_coord = match mode {
        PartAlignMode::Bottoms => ref_aabb.min.z,
        PartAlignMode::Tops => ref_aabb.max.z,
        PartAlignMode::CenterX => (ref_aabb.min.x + ref_aabb.max.x) * 0.5,
        PartAlignMode::CenterY => (ref_aabb.min.y + ref_aabb.max.y) * 0.5,
    };

    let mut cur_aabbs: Vec<(usize, Aabb3)> = Vec::with_capacity(target_indices.len());
    for &idx in &target_indices {
        let aabb = compute_part_posed_aabb(&working[idx], part_cads)?;
        cur_aabbs.push((idx, aabb));
    }

    let mut summaries = Vec::with_capacity(cur_aabbs.len());
    for (idx, cur_bb) in cur_aabbs {
        let delta = match mode {
            PartAlignMode::Bottoms => DVec3::new(0.0, 0.0, target_coord - cur_bb.min.z),
            PartAlignMode::Tops => DVec3::new(0.0, 0.0, target_coord - cur_bb.max.z),
            PartAlignMode::CenterX => {
                DVec3::new(target_coord - (cur_bb.min.x + cur_bb.max.x) * 0.5, 0.0, 0.0)
            }
            PartAlignMode::CenterY => {
                DVec3::new(0.0, target_coord - (cur_bb.min.y + cur_bb.max.y) * 0.5, 0.0)
            }
        };

        let pl = &mut working[idx];
        let next_t = [
            pl.transform.translate_mm[0] + delta.x,
            pl.transform.translate_mm[1] + delta.y,
            pl.transform.translate_mm[2] + delta.z,
        ];
        let next_xf = SetupModelTransform::with_euler_deg(pl.transform.rotate_deg, next_t);
        next_xf
            .validate()
            .map_err(|e| PlacementError::InvalidTransform(e.to_string()))?;
        pl.transform = next_xf;

        let new_bb = Aabb3::new(cur_bb.min + delta, cur_bb.max + delta);
        summaries.push(make_summary(pl, &new_bb));
    }

    let setup = &mut project.setups[setup_idx];
    setup.part_placements = working;
    setup.model_transform = SetupModelTransform::IDENTITY;
    project.mark_setup_and_carryover_dependents_dirty(setup_idx);

    Ok(AlignPartsReport {
        setup_id,
        align_mode: mode,
        reference_part_key: ref_key,
        target_coord_mm: target_coord,
        aligned_parts: summaries,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chip_cad::{
        BodyId, CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind,
        TriangleMeshBody,
    };
    use chip_cam::{
        FixedBoxXyAlign, FixedBoxZAlign, Operation, OperationStatus, Setup, StockConfig,
        WorkOffsetSlot,
    };
    use chip_math::ParamLength;

    fn make_box_cad(min: [f64; 3], max: [f64; 3]) -> CadDocument {
        let vertices_mm = vec![
            DVec3::new(min[0], min[1], min[2]),
            DVec3::new(max[0], min[1], min[2]),
            DVec3::new(max[0], max[1], min[2]),
            DVec3::new(min[0], max[1], min[2]),
            DVec3::new(min[0], min[1], max[2]),
            DVec3::new(max[0], min[1], max[2]),
            DVec3::new(max[0], max[1], max[2]),
            DVec3::new(min[0], max[1], max[2]),
        ];
        let tris = [
            [0, 1, 2],
            [0, 2, 3],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let triangles = tris
            .into_iter()
            .map(|indices| {
                let a = vertices_mm[indices[0] as usize];
                let b = vertices_mm[indices[1] as usize];
                let c = vertices_mm[indices[2] as usize];
                let normal = (b - a).cross(c - a).normalize_or_zero();
                let aabb = Aabb3::from_points([a, b, c]);
                MeshTriangle {
                    indices,
                    normal,
                    aabb,
                }
            })
            .collect();
        let mesh = TriangleMeshBody {
            id: BodyId(0),
            name: "Body0".to_string(),
            format: MeshFormat::StlAscii,
            detected_unit: Some(MeshUnitKind::Millimeter),
            applied_unit: MeshUnitKind::Millimeter,
            vertices_mm,
            triangles,
            aabb_mm: Aabb3::new(DVec3::from_array(min), DVec3::from_array(max)),
            diagnostics: MeshDiagnostics {
                raw_triangle_count: 12,
                valid_triangle_count: 12,
                degenerate_triangles_removed: 0,
                welded_vertex_count: 8,
                open_boundary_edges: 0,
                non_manifold_edges: 0,
                is_watertight: true,
                signed_volume_mm3: 1.0,
            },
        };
        CadDocument::from_mesh("test-box".to_string(), mesh)
    }

    fn make_three_part_project() -> (ProjectDocument, BTreeMap<String, CadDocument>) {
        let mut proj = ProjectDocument::new("multi-part-test");
        for i in 1..=3 {
            proj.models.push(crate::ModelEntry::new(
                format!("m{i}"),
                format!("part{i}.stl"),
                "0".repeat(64),
            ));
        }
        let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
        let mut op = Operation::new_adaptive_2d("op_1", "Adaptive");
        op.runtime_status = OperationStatus::Clean;
        setup.operations.push(op);
        proj.setups = vec![setup];

        let mut cads = BTreeMap::new();
        cads.insert(
            "m1".to_string(),
            make_box_cad([0.0, 0.0, 5.0], [40.0, 20.0, 15.0]),
        );
        cads.insert(
            "m2".to_string(),
            make_box_cad([0.0, 0.0, 10.0], [30.0, 30.0, 25.0]),
        );
        cads.insert(
            "m3".to_string(),
            make_box_cad([0.0, 0.0, 2.0], [50.0, 15.0, 12.0]),
        );
        (proj, cads)
    }

    #[test]
    fn linear_x_arranges_with_gap_and_grounds_z() {
        let (mut proj, cads) = make_three_part_project();
        let report = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::linear_x(10.0, ZGroundMode::Zero),
        )
        .expect("linear_x arrange succeeds");

        assert_eq!(report.row_count, 1);
        assert_eq!(report.arranged_parts.len(), 3);
        // m1: x=[0, 40], m2: x=[50, 80], m3: x=[90, 140]
        assert!((report.arranged_parts[0].bounds_min_mm[0] - 0.0).abs() < 1e-6);
        assert!((report.arranged_parts[1].bounds_min_mm[0] - 50.0).abs() < 1e-6);
        assert!((report.arranged_parts[2].bounds_min_mm[0] - 90.0).abs() < 1e-6);
        for p in &report.arranged_parts {
            assert!((p.bounds_min_mm[2] - 0.0).abs() < 1e-6);
        }
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );
    }

    #[test]
    fn grid_xy_wraps_rows_and_grounds_to_stock_bottom() {
        let (mut proj, cads) = make_three_part_project();
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(200.0),
            depth_y: ParamLength::from_mm(200.0),
            height_z: ParamLength::from_mm(25.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::default(),
        };
        // Max row width = 80mm -> m1(40) + 10 + m2(30) = 80 fits in row 1; m3(50) wraps to row 2.
        let report = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::grid_xy(10.0, 80.0, ZGroundMode::StockBottom),
        )
        .expect("grid_xy arrange succeeds");

        assert_eq!(report.row_count, 2);
        assert!((report.arranged_parts[2].bounds_min_mm[0] - 0.0).abs() < 1e-6);
        // Row 1 max depth Y = max(20, 30) = 30, plus gap 10 = 40.
        assert!((report.arranged_parts[2].bounds_min_mm[1] - 40.0).abs() < 1e-6);
        let z0 = report.arranged_parts[0].bounds_min_mm[2];
        assert!((report.arranged_parts[1].bounds_min_mm[2] - z0).abs() < 1e-6);
        assert!((report.arranged_parts[2].bounds_min_mm[2] - z0).abs() < 1e-6);
    }

    #[test]
    fn align_parts_leaves_non_selected_parts_undisturbed() {
        let (mut proj, cads) = make_three_part_project();
        arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::linear_x(10.0, ZGroundMode::Zero),
        )
        .expect("seed arrange");

        // Move m2 up in Z and m3 to a distinct Z.
        proj.setups[0].part_placements[1].transform.translate_mm[2] += 15.0;
        let m3_before = proj.setups[0].part_placements[2].transform;

        let report = align_setup_parts(
            &mut proj,
            0,
            &cads,
            PartAlignMode::Tops,
            &["m1".to_string(), "m2".to_string()],
            Some("m2"),
        )
        .expect("align tops");

        assert_eq!(report.aligned_parts.len(), 2);
        assert!(
            (report.aligned_parts[0].bounds_max_mm[2] - report.aligned_parts[1].bounds_max_mm[2])
                .abs()
                < 1e-6
        );
        // m3 must be completely untouched.
        assert_eq!(proj.setups[0].part_placements[2].transform, m3_before);
    }

    #[test]
    fn invalid_inputs_reject_without_mutating_placements() {
        let (mut proj, cads) = make_three_part_project();
        let before = proj.setups[0].part_placements.clone();

        let err = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::linear_x(-1.0, ZGroundMode::Zero),
        )
        .expect_err("negative gap must fail");
        assert!(matches!(err, PlacementError::InvalidGap(_)));

        let err_width = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::grid_xy(5.0, 0.0, ZGroundMode::Zero),
        )
        .expect_err("zero max_row_width must fail");
        assert!(matches!(err_width, PlacementError::InvalidMaxRowWidth(_)));

        let mut opts = ArrangePartsOptions::linear_x(5.0, ZGroundMode::Zero);
        opts.part_selectors = vec!["nonexistent_part".to_string()];
        let err_part =
            arrange_setup_parts(&mut proj, 0, &cads, &opts).expect_err("unknown part must fail");
        assert!(matches!(err_part, PlacementError::UnknownPart(_)));

        assert_eq!(proj.setups[0].part_placements, before);
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Clean
        );
    }

    #[test]
    fn linear_y_arranges_with_gap_centers_x_and_grounds_z() {
        let (mut proj, cads) = make_three_part_project();
        let report = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::linear_y(10.0, ZGroundMode::Zero),
        )
        .expect("linear_y arrange succeeds");

        assert_eq!(report.arranged_parts.len(), 3);
        assert_eq!(report.row_count, 3);
        // Boxes have Y sizes 20, 30, 15: centered at X=0, packed along +Y with gap 10 (0, 30, 70).
        assert!((report.arranged_parts[0].bounds_min_mm[1] - 0.0).abs() < 1e-6);
        assert!((report.arranged_parts[1].bounds_min_mm[1] - 30.0).abs() < 1e-6);
        assert!((report.arranged_parts[2].bounds_min_mm[1] - 70.0).abs() < 1e-6);
        for p in &report.arranged_parts {
            let cx = 0.5 * (p.bounds_min_mm[0] + p.bounds_max_mm[0]);
            assert!(cx.abs() < 1e-6, "expected X centered at 0, got {cx}");
            assert!((p.bounds_min_mm[2] - 0.0).abs() < 1e-6);
        }
    }

    #[test]
    fn stock_bottom_on_relative_box_is_strictly_idempotent_with_zero_drift() {
        let (mut proj, cads) = make_three_part_project();
        proj.setups[0].stock = StockConfig::RelativeBox {
            side_pos_x: ParamLength::from_mm(5.0),
            side_neg_x: ParamLength::from_mm(5.0),
            side_pos_y: ParamLength::from_mm(5.0),
            side_neg_y: ParamLength::from_mm(5.0),
            symmetric_xy: true,
            top_offset_z: ParamLength::from_mm(2.0),
            bottom_offset_z: ParamLength::from_mm(6.0),
            sheet_thickness_z: ParamLength::from_mm(12.0),
            round_increment_mm: None,
        };

        let opts = ArrangePartsOptions::linear_x(10.0, ZGroundMode::StockBottom);
        let first = arrange_setup_parts(&mut proj, 0, &cads, &opts).expect("first arrange");
        let placements_after_first = proj.setups[0].part_placements.clone();
        let second = arrange_setup_parts(&mut proj, 0, &cads, &opts).expect("second arrange");

        assert_eq!(first.arranged_parts.len(), 3);
        for (a, b) in first
            .arranged_parts
            .iter()
            .zip(second.arranged_parts.iter())
        {
            assert!(
                (a.bounds_min_mm[2] - 0.0).abs() < 1e-6,
                "expected stable Z=0 bottom plane, got {}",
                a.bounds_min_mm[2]
            );
            for axis in 0..3 {
                assert!(
                    (a.bounds_min_mm[axis] - b.bounds_min_mm[axis]).abs() < 1e-9,
                    "repeat arrange drifted on axis {axis}: first={} second={}",
                    a.bounds_min_mm[axis],
                    b.bounds_min_mm[axis]
                );
                assert!(
                    (a.translate_mm[axis] - b.translate_mm[axis]).abs() < 1e-9,
                    "repeat translate drifted on axis {axis}"
                );
            }
        }
        assert_eq!(proj.setups[0].part_placements, placements_after_first);
    }

    #[test]
    fn stock_bottom_on_flipped_op2_wcs_places_parts_at_wcs_stock_bottom() {
        let (mut proj, cads) = make_three_part_project();
        proj.setups[0].wcs.orientation = chip_cam::WcsOrientationMode::ModelOrientation {
            flip_z: true,
            flip_x: false,
            clock_90: 0,
            extra_z_rot_deg: 0.0,
        };
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(200.0),
            depth_y: ParamLength::from_mm(200.0),
            height_z: ParamLength::from_mm(25.0),
            xy_align: FixedBoxXyAlign::CenterXy,
            z_align: FixedBoxZAlign::OffsetFromBottom {
                bottom_allowance: ParamLength::from_mm(0.0),
            },
        };

        let composed_before = compose_setup_cad_document(&proj, 0, &cads).expect("compose before");
        let resolved_before = proj.setups[0]
            .resolve_with_sketches(&composed_before.doc, &proj.sketches, proj.display_units)
            .expect("resolve before");
        let wcs_before = resolved_before.wcs_frame_posed();
        assert!(
            wcs_before.z_axis.z < -0.99,
            "flipped Op-2 WCS must point -Z in world space, got {:?}",
            wcs_before.z_axis
        );
        let stock_aabb_wcs_before = resolved_before.stock.aabb_wcs();

        let report = arrange_setup_parts(
            &mut proj,
            0,
            &cads,
            &ArrangePartsOptions::grid_xy(10.0, 80.0, ZGroundMode::StockBottom),
        )
        .expect("flipped Op-2 arrange succeeds");

        for p in &report.arranged_parts {
            // For flipped WCS (`z_axis = -Z`), world `max.z` is the part's WCS bottom (`min_z_wcs`),
            // and world `min.z` is its WCS top (`max_z_wcs`).
            let part_wcs_bottom = wcs_before
                .world_to_local_point(DVec3::new(0.0, 0.0, p.bounds_max_mm[2]))
                .z;
            let part_wcs_top = wcs_before
                .world_to_local_point(DVec3::new(0.0, 0.0, p.bounds_min_mm[2]))
                .z;
            assert!(
                (part_wcs_bottom - stock_aabb_wcs_before.min.z).abs() < 1e-6,
                "part {} WCS bottom {} must match stock bottom {}",
                p.part_key,
                part_wcs_bottom,
                stock_aabb_wcs_before.min.z
            );
            assert!(
                part_wcs_top <= stock_aabb_wcs_before.max.z + 1e-6
                    && part_wcs_top > part_wcs_bottom,
                "part {} must lie inside stock [{}, {}], got WCS Z [{}, {}]",
                p.part_key,
                stock_aabb_wcs_before.min.z,
                stock_aabb_wcs_before.max.z,
                part_wcs_bottom,
                part_wcs_top
            );
        }
    }

    #[test]
    fn instance_selector_and_mirrored_aabb_align_accurately() {
        let (mut proj, cads) = make_three_part_project();
        let mut mir = SetupPartPlacement::new("m1");
        mir.instance_id = Some("mir_x".to_string());
        mir.mirror_x = true;
        // m1 local x=[0, 40]; with mirror_x=true -> x=[-40, 0]
        proj.setups[0].part_placements = vec![SetupPartPlacement::new("m1"), mir];

        let sel = parse_part_key_selector("m1#mir_x").unwrap();
        assert_eq!(sel.model_id, "m1");
        assert_eq!(sel.body_index, None);
        assert_eq!(sel.instance_id.as_deref(), Some("mir_x"));

        // Align m1#mir_x CenterX to m1 (center X = 20.0)
        let rep = align_setup_parts(
            &mut proj,
            0,
            &cads,
            PartAlignMode::CenterX,
            &["m1#mir_x".to_string()],
            Some("m1"),
        )
        .unwrap();
        assert_eq!(rep.aligned_parts.len(), 1);
        assert_eq!(rep.aligned_parts[0].part_key, "m1#mir_x");
        assert_eq!(rep.aligned_parts[0].instance_id.as_deref(), Some("mir_x"));
        let cx =
            0.5 * (rep.aligned_parts[0].bounds_min_mm[0] + rep.aligned_parts[0].bounds_max_mm[0]);
        assert!((cx - 20.0).abs() < 1e-6, "expected CenterX=20, got {cx}");
    }
}
