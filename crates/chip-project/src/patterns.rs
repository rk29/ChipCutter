//! Parametric patterned model instancing (`Rectangular2D`, `Polar2D`, `Mirror`) for Setups
//! (`chip-project`).
//!
//! All pattern operations validate specifications and source part selectors before mutating
//! `ProjectDocument`, generate deterministic `instance_id`s linked via `pattern_id`, keep
//! updates idempotent, and mark affected Setup operations (plus downstream carryover dependents)
//! `Dirty`.

use std::collections::{BTreeMap, HashSet};

use chip_cad::{BodyId, CadDocument, PartKey, rotation_matrix_to_xyz_euler_deg};
use chip_cam::{
    MirrorPlane, PartPatternSpec, PartSelector, Setup, SetupModelTransform, SetupPartPlacement,
};
use chip_math::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::document::ProjectDocument;

/// Structured error returned by parametric part pattern operations.
#[derive(Debug, Clone, PartialEq, Error)]
pub enum PatternError {
    #[error("setup index {0} is out of bounds")]
    SetupIndexOutOfBounds(usize),
    #[error("invalid part pattern specification: {0}")]
    InvalidSpec(String),
    #[error("unknown source part '{0}'")]
    UnknownSourcePart(String),
    #[error("pattern '{0}' not found in setup '{1}'")]
    PatternNotFound(String, String),
    #[error("duplicate instance key '{0}' generated while expanding pattern '{1}'")]
    DuplicateInstanceKey(String, String),
    #[error("invalid placement transform: {0}")]
    InvalidTransform(String),
}

/// Structured summary returned by [`apply_part_pattern`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartPatternReport {
    pub setup_id: String,
    pub pattern_id: String,
    pub mode: String,
    pub source_part: String,
    pub derived_count: usize,
    pub total_instance_count: usize,
    pub placements: Vec<SetupPartPlacement>,
}

/// Structured summary returned by [`remove_part_pattern`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RemovePatternReport {
    pub setup_id: String,
    pub removed_pattern_ids: Vec<String>,
    pub removed_instance_count: usize,
    pub remaining_placement_count: usize,
}

/// Generates the next deterministic unused `pattern_id` on `setup` (e.g., `"pat_1"`, `"pat_2"`).
pub(crate) fn next_pattern_id(setup: &Setup, prefix: &str) -> String {
    let base = if prefix.trim().is_empty() {
        "pat"
    } else {
        prefix.trim()
    };
    let mut n = 1_u32;
    loop {
        let candidate = format!("{base}_{n}");
        let used_in_specs = setup
            .part_patterns
            .iter()
            .any(|p| p.pattern_id() == candidate);
        let used_in_placements = setup
            .part_placements
            .iter()
            .any(|p| p.pattern_id.as_deref() == Some(candidate.as_str()));
        if !used_in_specs && !used_in_placements {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

#[inline]
fn clean_pose_scalar(v: f64) -> f64 {
    if v.abs() <= 1e-9 { 0.0 } else { v }
}

fn reflect_placement_across_plane(
    source: &SetupPartPlacement,
    plane: MirrorPlane,
    offset_mm: f64,
) -> Result<(SetupModelTransform, bool, bool), PatternError> {
    let r0 = source.transform.rotation_matrix();
    let t0 = source.transform.translate_mm;
    let (m_mat, new_t, new_mx, new_my) = match plane {
        MirrorPlane::Yz => (
            DMat3::from_diagonal(DVec3::new(-1.0, 1.0, 1.0)),
            [
                clean_pose_scalar(2.0 * offset_mm - t0[0]),
                clean_pose_scalar(t0[1]),
                clean_pose_scalar(t0[2]),
            ],
            !source.mirror_x,
            source.mirror_y,
        ),
        MirrorPlane::Xz => (
            DMat3::from_diagonal(DVec3::new(1.0, -1.0, 1.0)),
            [
                clean_pose_scalar(t0[0]),
                clean_pose_scalar(2.0 * offset_mm - t0[1]),
                clean_pose_scalar(t0[2]),
            ],
            source.mirror_x,
            !source.mirror_y,
        ),
    };
    // R1 = M * R0 * M is proper right-handed (det = +1) and satisfies R1 * (M * S0) = M * R0 * S0!
    let r1 = m_mat * r0 * m_mat;
    let xf = SetupModelTransform::with_euler_deg(rotation_matrix_to_xyz_euler_deg(r1), new_t);
    xf.validate()
        .map_err(|e| PatternError::InvalidTransform(e.to_string()))?;
    Ok((xf, new_mx, new_my))
}

fn posed_center_xy_for_placement(
    pl: &SetupPartPlacement,
    part_cads: &BTreeMap<String, CadDocument>,
) -> [f64; 2] {
    if let Some(doc) = part_cads.get(&pl.model_id) {
        let body_filter: Vec<BodyId> = pl.body_index.map(BodyId).into_iter().collect();
        let aabb = pl.posed_aabb_for_doc(doc, &body_filter);
        if aabb.is_valid() {
            let c = aabb.center();
            return [c.x, c.y];
        }
    }
    [pl.transform.translate_mm[0], pl.transform.translate_mm[1]]
}

fn validate_source_part_exists(
    project: &ProjectDocument,
    source: &PartSelector,
    part_cads: &BTreeMap<String, CadDocument>,
    working: &[SetupPartPlacement],
) -> Result<usize, PatternError> {
    if !project
        .models
        .iter()
        .any(|m| m.role.is_part() && m.id == source.model_id)
    {
        return Err(PatternError::UnknownSourcePart(source.to_selector_string()));
    }
    if let Some(bi) = source.body_index
        && let Some(doc) = part_cads.get(&source.model_id)
        && doc.body_display_name(BodyId(bi)).is_none()
    {
        return Err(PatternError::UnknownSourcePart(source.to_selector_string()));
    }

    if let Some(pos) = working.iter().position(|p| {
        p.matches_full_key(
            &source.model_id,
            source.body_index,
            source.instance_id.as_deref(),
        )
    }) {
        return Ok(pos);
    }

    // If selector omitted body_index on a single-body or multi-body model, match the first base placement
    if source.body_index.is_none()
        && source.instance_id.is_none()
        && let Some(pos) = working
            .iter()
            .position(|p| p.model_id == source.model_id && p.instance_id.is_none())
    {
        return Ok(pos);
    }

    Err(PatternError::UnknownSourcePart(source.to_selector_string()))
}

fn expand_single_pattern(
    working: &mut [SetupPartPlacement],
    source_idx: usize,
    spec: &PartPatternSpec,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<Vec<SetupPartPlacement>, PatternError> {
    let pattern_id = spec.pattern_id().to_string();
    let mut derived: Vec<SetupPartPlacement> = Vec::new();

    match *spec {
        PartPatternSpec::Rectangular2D {
            count_x,
            count_y,
            spacing_x_mm,
            spacing_y_mm,
            alternating_mirror_x,
            ..
        } => {
            let source = working[source_idx].clone();
            let src_cx = posed_center_xy_for_placement(&source, part_cads)[0];
            for r in 0..count_y {
                for c in 0..count_x {
                    if r == 0 && c == 0 {
                        continue;
                    }
                    let dx = f64::from(c) * spacing_x_mm;
                    let dy = f64::from(r) * spacing_y_mm;
                    let (mut xf, mx, my) = if alternating_mirror_x && (c % 2 == 1) {
                        reflect_placement_across_plane(&source, MirrorPlane::Yz, src_cx)?
                    } else {
                        (source.transform, source.mirror_x, source.mirror_y)
                    };
                    xf.translate_mm[0] = clean_pose_scalar(xf.translate_mm[0] + dx);
                    xf.translate_mm[1] = clean_pose_scalar(xf.translate_mm[1] + dy);
                    xf.validate()
                        .map_err(|e| PatternError::InvalidTransform(e.to_string()))?;
                    derived.push(SetupPartPlacement {
                        model_id: source.model_id.clone(),
                        body_index: source.body_index,
                        body_name_hint: source.body_name_hint.clone(),
                        instance_id: Some(format!("{pattern_id}_r{r}_c{c}")),
                        pattern_id: Some(pattern_id.clone()),
                        included: source.included,
                        transform: xf,
                        mirror_x: mx,
                        mirror_y: my,
                    });
                }
            }
        }
        PartPatternSpec::Polar2D {
            count,
            center_xy_mm,
            radius_mm,
            start_angle_deg,
            sweep_deg,
            rotate_instances,
            ..
        } => {
            let step_deg = if (sweep_deg.abs() - 360.0).abs() <= 1e-6 {
                sweep_deg / f64::from(count)
            } else {
                sweep_deg / f64::from(count - 1)
            };
            let cx = center_xy_mm[0];
            let cy = center_xy_mm[1];

            // When an explicit orbit radius > 0 is requested, place the source part at angle `start_angle_deg`
            // on the orbit circle so all `count` instances lie evenly on that circle (idempotent on updates!).
            if radius_mm > 1e-9 {
                let cur_c = posed_center_xy_for_placement(&working[source_idx], part_cads);
                let start_rad = start_angle_deg.to_radians();
                let target_x = cx + radius_mm * start_rad.cos();
                let target_y = cy + radius_mm * start_rad.sin();
                let mut src_xf = working[source_idx].transform;
                src_xf.translate_mm[0] =
                    clean_pose_scalar(src_xf.translate_mm[0] + (target_x - cur_c[0]));
                src_xf.translate_mm[1] =
                    clean_pose_scalar(src_xf.translate_mm[1] + (target_y - cur_c[1]));
                src_xf
                    .validate()
                    .map_err(|e| PatternError::InvalidTransform(e.to_string()))?;
                working[source_idx].transform = src_xf;
            }

            let source = working[source_idx].clone();
            let src_center_xy = posed_center_xy_for_placement(&source, part_cads);
            let pivot = DVec3::new(cx, cy, 0.0);

            for i in 1..count {
                let delta_deg = f64::from(i) * step_deg;
                let xf = if rotate_instances {
                    source
                        .transform
                        .rotated_axis_angle_deg(DVec3::Z, delta_deg, pivot)
                        .map_err(|e| PatternError::InvalidTransform(e.to_string()))?
                } else {
                    let rad = delta_deg.to_radians();
                    let (sin_a, cos_a) = rad.sin_cos();
                    let vx = src_center_xy[0] - cx;
                    let vy = src_center_xy[1] - cy;
                    let rx = cx + vx * cos_a - vy * sin_a;
                    let ry = cy + vx * sin_a + vy * cos_a;
                    let mut moved = source.transform;
                    moved.translate_mm[0] =
                        clean_pose_scalar(moved.translate_mm[0] + (rx - src_center_xy[0]));
                    moved.translate_mm[1] =
                        clean_pose_scalar(moved.translate_mm[1] + (ry - src_center_xy[1]));
                    moved
                };
                xf.validate()
                    .map_err(|e| PatternError::InvalidTransform(e.to_string()))?;
                derived.push(SetupPartPlacement {
                    model_id: source.model_id.clone(),
                    body_index: source.body_index,
                    body_name_hint: source.body_name_hint.clone(),
                    instance_id: Some(format!("{pattern_id}_i{i}")),
                    pattern_id: Some(pattern_id.clone()),
                    included: source.included,
                    transform: xf,
                    mirror_x: source.mirror_x,
                    mirror_y: source.mirror_y,
                });
            }
        }
        PartPatternSpec::Mirror {
            plane,
            offset_mm,
            keep_original,
            ..
        } => {
            let source = working[source_idx].clone();
            let (xf, mx, my) = reflect_placement_across_plane(&source, plane, offset_mm)?;
            if !keep_original {
                working[source_idx].included = false;
            }
            let axis_tag = match plane {
                MirrorPlane::Yz => "mirror_x",
                MirrorPlane::Xz => "mirror_y",
            };
            derived.push(SetupPartPlacement {
                model_id: source.model_id.clone(),
                body_index: source.body_index,
                body_name_hint: source.body_name_hint.clone(),
                instance_id: Some(format!("{pattern_id}_{axis_tag}")),
                pattern_id: Some(pattern_id.clone()),
                included: true,
                transform: xf,
                mirror_x: mx,
                mirror_y: my,
            });
        }
    }

    Ok(derived)
}

fn check_unique_part_keys(
    placements: &[SetupPartPlacement],
    pattern_id: &str,
) -> Result<(), PatternError> {
    let mut seen: HashSet<PartKey> = HashSet::with_capacity(placements.len());
    for pl in placements {
        let key = pl.part_key();
        if !seen.insert(key.clone()) {
            return Err(PatternError::DuplicateInstanceKey(
                key.selector_string(),
                pattern_id.to_string(),
            ));
        }
    }
    Ok(())
}

/// Applies (or idempotently updates) a parametric [`PartPatternSpec`] on `project.setups[setup_idx]`.
///
/// Validates all counts, spacings, angles, and source selectors **before** mutating `project`.
/// Any prior derived placements carrying the same `pattern_id` are replaced cleanly, the updated
/// spec is recorded in `Setup.part_patterns`, and affected/downstream Setup operations are marked
/// `Dirty`.
pub(crate) fn apply_part_pattern(
    project: &mut ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    spec: PartPatternSpec,
) -> Result<PartPatternReport, PatternError> {
    if setup_idx >= project.setups.len() {
        return Err(PatternError::SetupIndexOutOfBounds(setup_idx));
    }
    spec.validate()
        .map_err(|e| PatternError::InvalidSpec(e.to_string()))?;

    let setup_id = project.setups[setup_idx].id.clone();
    let pattern_id = spec.pattern_id().to_string();
    let source_sel = spec.source().clone();

    // Seed working placements cleanly without mutating `project` yet.
    let mut working = project.effective_setup_part_placements(setup_idx, part_cads);
    // If targeting a specific body_index of a multi-body model currently represented as whole-model,
    // expand it in `working` first.
    if source_sel.body_index.is_some()
        && let Some(doc) = part_cads.get(&source_sel.model_id)
        && doc.bodies.len() > 1
        && let Some(pos) = working.iter().position(|p| {
            p.model_id == source_sel.model_id && p.body_index.is_none() && p.instance_id.is_none()
        })
    {
        let base = working.remove(pos);
        for (offset, body) in doc.bodies.iter().enumerate() {
            working.insert(
                pos + offset,
                SetupPartPlacement {
                    model_id: source_sel.model_id.clone(),
                    body_index: Some(body.id.0),
                    body_name_hint: if body.name.is_empty() {
                        None
                    } else {
                        Some(body.name.clone())
                    },
                    instance_id: None,
                    pattern_id: None,
                    included: base.included,
                    transform: base.transform,
                    mirror_x: base.mirror_x,
                    mirror_y: base.mirror_y,
                },
            );
        }
    }

    // Remove previous derived placements belonging to this `pattern_id` so updates are idempotent.
    working.retain(|p| p.pattern_id.as_deref() != Some(pattern_id.as_str()));

    let source_idx = validate_source_part_exists(project, &source_sel, part_cads, &working)?;
    let derived = expand_single_pattern(&mut working, source_idx, &spec, part_cads)?;
    let source_after = working[source_idx].clone();
    working.extend(derived.iter().cloned());

    check_unique_part_keys(&working, &pattern_id)?;

    let mut report_placements = Vec::with_capacity(1 + derived.len());
    if source_after.included {
        report_placements.push(source_after);
    }
    report_placements.extend(derived.iter().cloned());
    let derived_count = derived.len();
    let total_instance_count = report_placements.len();

    // Commit atomically after every check has succeeded!
    let setup = &mut project.setups[setup_idx];
    setup.part_placements = working;
    setup.model_transform = SetupModelTransform::IDENTITY;
    if let Some(existing_spec) = setup
        .part_patterns
        .iter_mut()
        .find(|p| p.pattern_id() == pattern_id)
    {
        *existing_spec = spec.clone();
    } else {
        setup.part_patterns.push(spec.clone());
    }
    project.mark_setup_and_carryover_dependents_dirty(setup_idx);

    Ok(PartPatternReport {
        setup_id,
        pattern_id,
        mode: spec.mode_label().to_string(),
        source_part: source_sel.to_selector_string(),
        derived_count,
        total_instance_count,
        placements: report_placements,
    })
}

/// Removes derived placements and pattern spec(s) for `pattern_id` (or all patterns when `None`),
/// preserving all non-pattern source part placements and marking Setup operations `Dirty`.
pub(crate) fn remove_part_pattern(
    project: &mut ProjectDocument,
    setup_idx: usize,
    pattern_id: Option<&str>,
) -> Result<RemovePatternReport, PatternError> {
    if setup_idx >= project.setups.len() {
        return Err(PatternError::SetupIndexOutOfBounds(setup_idx));
    }
    let setup_id = project.setups[setup_idx].id.clone();

    let mut removed_pattern_ids: Vec<String> = Vec::new();
    let mut sources_to_reinclude: Vec<PartSelector> = Vec::new();

    if let Some(pid) = pattern_id {
        let trimmed = pid.trim();
        let has_spec = project.setups[setup_idx]
            .part_patterns
            .iter()
            .any(|p| p.pattern_id() == trimmed);
        let has_placements = project.setups[setup_idx]
            .part_placements
            .iter()
            .any(|p| p.pattern_id.as_deref() == Some(trimmed));
        if !has_spec && !has_placements {
            return Err(PatternError::PatternNotFound(trimmed.to_string(), setup_id));
        }
        removed_pattern_ids.push(trimmed.to_string());
        for spec in &project.setups[setup_idx].part_patterns {
            if let PartPatternSpec::Mirror {
                pattern_id: spid,
                source,
                keep_original: false,
                ..
            } = spec
                && spid == trimmed
            {
                sources_to_reinclude.push(source.clone());
            }
        }
    } else {
        for spec in &project.setups[setup_idx].part_patterns {
            let pid = spec.pattern_id().to_string();
            if !removed_pattern_ids.contains(&pid) {
                removed_pattern_ids.push(pid);
            }
            if let PartPatternSpec::Mirror {
                source,
                keep_original: false,
                ..
            } = spec
            {
                sources_to_reinclude.push(source.clone());
            }
        }
        for pl in &project.setups[setup_idx].part_placements {
            if let Some(ref pid) = pl.pattern_id
                && !removed_pattern_ids.contains(pid)
            {
                removed_pattern_ids.push(pid.clone());
            }
        }
    }

    let setup = &mut project.setups[setup_idx];
    let before_count = setup.part_placements.len();
    if let Some(pid) = pattern_id {
        let trimmed = pid.trim();
        setup.part_patterns.retain(|p| p.pattern_id() != trimmed);
        setup
            .part_placements
            .retain(|p| p.pattern_id.as_deref() != Some(trimmed));
    } else {
        setup.part_patterns.clear();
        setup.part_placements.retain(|p| p.pattern_id.is_none());
    }
    let removed_instance_count = before_count.saturating_sub(setup.part_placements.len());

    for src in &sources_to_reinclude {
        if let Some(pl) = setup
            .part_placements
            .iter_mut()
            .find(|p| p.matches_full_key(&src.model_id, src.body_index, src.instance_id.as_deref()))
        {
            pl.included = true;
        }
    }
    let remaining_placement_count = setup.part_placements.len();

    if removed_instance_count > 0 || !removed_pattern_ids.is_empty() {
        project.mark_setup_and_carryover_dependents_dirty(setup_idx);
    }

    Ok(RemovePatternReport {
        setup_id,
        removed_pattern_ids,
        removed_instance_count,
        remaining_placement_count,
    })
}

/// Re-expands every [`PartPatternSpec`] recorded in `project.setups[setup_idx].part_patterns`
/// from the current source part placements and returns the total number of derived instances.
#[allow(dead_code)]
pub(crate) fn rebuild_pattern_placements(
    project: &mut ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<usize, PatternError> {
    if setup_idx >= project.setups.len() {
        return Err(PatternError::SetupIndexOutOfBounds(setup_idx));
    }
    let specs = project.setups[setup_idx].part_patterns.clone();
    if specs.is_empty() {
        return Ok(0);
    }

    let mut working = project.effective_setup_part_placements(setup_idx, part_cads);
    let managed_ids: HashSet<&str> = specs.iter().map(PartPatternSpec::pattern_id).collect();
    working.retain(|p| {
        p.pattern_id
            .as_deref()
            .is_none_or(|pid| !managed_ids.contains(pid))
    });

    let mut total_derived = 0usize;
    for spec in &specs {
        spec.validate()
            .map_err(|e| PatternError::InvalidSpec(e.to_string()))?;
        let source_idx = validate_source_part_exists(project, spec.source(), part_cads, &working)?;
        let derived = expand_single_pattern(&mut working, source_idx, spec, part_cads)?;
        total_derived += derived.len();
        working.extend(derived);
        check_unique_part_keys(&working, spec.pattern_id())?;
    }

    let setup = &mut project.setups[setup_idx];
    setup.part_placements = working;
    setup.model_transform = SetupModelTransform::IDENTITY;
    project.mark_setup_and_carryover_dependents_dirty(setup_idx);
    Ok(total_derived)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::{
        ModelEntry, bundle::compose_setup_cad_document, cache::compute_operation_input_hash,
    };
    use chip_cad::{
        CadDocument, MeshDiagnostics, MeshFormat, MeshTriangle, MeshUnitKind, TriangleMeshBody,
    };
    use chip_cam::{Operation, OperationKind, OperationStatus, Setup, WorkOffsetSlot};
    use chip_math::Aabb3;

    fn make_asym_box_cad(min: [f64; 3], max: [f64; 3]) -> CadDocument {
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
        // Outward CCW faces
        let tris = [
            [0, 2, 1],
            [0, 3, 2],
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
                MeshTriangle {
                    indices,
                    normal: (b - a).cross(c - a).normalize_or_zero(),
                    aabb: Aabb3::from_points([a, b, c]),
                }
            })
            .collect();
        let mesh = TriangleMeshBody {
            id: BodyId(0),
            name: "Part".to_string(),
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
                signed_volume_mm3: (max[0] - min[0]) * (max[1] - min[1]) * (max[2] - min[2]),
            },
        };
        CadDocument::from_mesh("part.stl".to_string(), mesh)
    }

    fn make_single_part_project() -> (ProjectDocument, BTreeMap<String, CadDocument>) {
        let mut proj = ProjectDocument::new("pattern-test");
        proj.models
            .push(ModelEntry::new("m1", "part.stl", "0".repeat(64)));
        let mut setup = Setup::new("setup_1", "Setup 1", WorkOffsetSlot::G54);
        let mut op = Operation::new("op_1", "Outer", OperationKind::Contour2D);
        op.runtime_status = OperationStatus::Clean;
        setup.operations.push(op);
        proj.setups = vec![setup];

        let mut cads = BTreeMap::new();
        cads.insert(
            "m1".to_string(),
            make_asym_box_cad([10.0, 0.0, 0.0], [40.0, 20.0, 10.0]),
        );
        (proj, cads)
    }

    #[test]
    fn rectangular_pattern_creates_grid_and_marks_ops_dirty() {
        let (mut proj, cads) = make_single_part_project();
        let spec = PartPatternSpec::Rectangular2D {
            pattern_id: "pat_1".to_string(),
            source: PartSelector::whole_model("m1"),
            count_x: 3,
            count_y: 2,
            spacing_x_mm: 50.0,
            spacing_y_mm: 35.0,
            alternating_mirror_x: false,
        };
        let rep = apply_part_pattern(&mut proj, 0, &cads, spec).unwrap();
        assert_eq!(rep.derived_count, 5);
        assert_eq!(rep.total_instance_count, 6);
        assert_eq!(proj.setups[0].part_placements.len(), 6);
        assert_eq!(
            proj.setups[0].operations[0].runtime_status,
            OperationStatus::Dirty
        );

        let inst_r1_c2 = proj.setups[0]
            .part_placements
            .iter()
            .find(|p| p.instance_id.as_deref() == Some("pat_1_r1_c2"))
            .unwrap();
        assert!((inst_r1_c2.transform.translate_mm[0] - 100.0).abs() < 1e-6);
        assert!((inst_r1_c2.transform.translate_mm[1] - 35.0).abs() < 1e-6);

        // Compose into unified CAD document -> 6 distinct meshes!
        let composed = compose_setup_cad_document(&proj, 0, &cads).unwrap();
        assert_eq!(composed.doc.meshes.len(), 6);
        assert!((composed.doc.aabb_mm.min.x - 10.0).abs() < 1e-6);
        assert!((composed.doc.aabb_mm.max.x - 140.0).abs() < 1e-6);
        assert!((composed.doc.aabb_mm.max.y - 55.0).abs() < 1e-6);
    }

    #[test]
    fn polar_pattern_creates_updates_and_clears_cleanly() {
        let (mut proj, cads) = make_single_part_project();
        let spec1 = PartPatternSpec::Polar2D {
            pattern_id: "polar_1".to_string(),
            source: PartSelector::whole_model("m1"),
            count: 4,
            center_xy_mm: [0.0, 0.0],
            radius_mm: 60.0,
            start_angle_deg: 0.0,
            sweep_deg: 360.0,
            rotate_instances: true,
        };
        let rep1 = apply_part_pattern(&mut proj, 0, &cads, spec1).unwrap();
        assert_eq!(rep1.total_instance_count, 4);
        assert_eq!(proj.setups[0].part_placements.len(), 4);

        // Update count to 3 and sweep to 180 deg (0, 90, 180)
        let spec2 = PartPatternSpec::Polar2D {
            pattern_id: "polar_1".to_string(),
            source: PartSelector::whole_model("m1"),
            count: 3,
            center_xy_mm: [0.0, 0.0],
            radius_mm: 60.0,
            start_angle_deg: 0.0,
            sweep_deg: 180.0,
            rotate_instances: true,
        };
        let rep2 = apply_part_pattern(&mut proj, 0, &cads, spec2).unwrap();
        assert_eq!(rep2.total_instance_count, 3);
        assert_eq!(proj.setups[0].part_placements.len(), 3);
        let inst2 = proj.setups[0]
            .part_placements
            .iter()
            .find(|p| p.instance_id.as_deref() == Some("polar_1_i2"))
            .unwrap();
        assert!((inst2.transform.rotate_deg[2].abs() - 180.0).abs() < 1e-4);

        // Clear pattern -> source preserved, derived removed
        let rem = remove_part_pattern(&mut proj, 0, Some("polar_1")).unwrap();
        assert_eq!(rem.removed_instance_count, 2);
        assert_eq!(rem.remaining_placement_count, 1);
        assert!(proj.setups[0].part_patterns.is_empty());
        assert!(proj.setups[0].part_placements[0].instance_id.is_none());
    }

    #[test]
    fn mirror_pattern_reflects_across_axis_and_invalidates_toolpath_cache() {
        let (mut proj, cads) = make_single_part_project();
        let hash_before = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();

        let spec = PartPatternSpec::Mirror {
            pattern_id: "mir_1".to_string(),
            source: PartSelector::whole_model("m1"),
            plane: MirrorPlane::Yz,
            offset_mm: 0.0,
            keep_original: true,
        };
        let rep = apply_part_pattern(&mut proj, 0, &cads, spec).unwrap();
        assert_eq!(rep.total_instance_count, 2);

        let hash_after_mirror = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
        assert_ne!(hash_before, hash_after_mirror);

        // Toggling mirror_x on the derived placement must change operation input hash!
        proj.setups[0].part_placements[1].mirror_x = false;
        let hash_unmirrored = compute_operation_input_hash(&proj, 0, 0, 1).unwrap();
        assert_ne!(hash_after_mirror, hash_unmirrored);
        proj.setups[0].part_placements[1].mirror_x = true;

        // Composed CAD has source [10..40] and mirrored [-40..-10] with positive signed volume
        let composed = compose_setup_cad_document(&proj, 0, &cads).unwrap();
        assert_eq!(composed.doc.meshes.len(), 2);
        let mirrored_mesh = &composed.doc.meshes[1];
        assert!((mirrored_mesh.aabb_mm.min.x - (-40.0)).abs() < 1e-6);
        assert!((mirrored_mesh.aabb_mm.max.x - (-10.0)).abs() < 1e-6);

        let mut vol6 = 0.0;
        for tri in &mirrored_mesh.triangles {
            let v0 = mirrored_mesh.vertices_mm[tri.indices[0] as usize];
            let v1 = mirrored_mesh.vertices_mm[tri.indices[1] as usize];
            let v2 = mirrored_mesh.vertices_mm[tri.indices[2] as usize];
            vol6 += v0.dot(v1.cross(v2));
        }
        assert!(vol6 / 6.0 > 5999.0, "mirrored volume must stay positive");
    }

    #[test]
    fn invalid_pattern_inputs_reject_without_mutating_project() {
        let (mut proj, cads) = make_single_part_project();
        let snapshot = proj.setups[0].clone();

        // 1. count_x == 0
        let err = apply_part_pattern(
            &mut proj,
            0,
            &cads,
            PartPatternSpec::Rectangular2D {
                pattern_id: "bad1".into(),
                source: PartSelector::whole_model("m1"),
                count_x: 0,
                count_y: 2,
                spacing_x_mm: 50.0,
                spacing_y_mm: 30.0,
                alternating_mirror_x: false,
            },
        );
        assert!(err.is_err());
        assert_eq!(proj.setups[0], snapshot);

        // 2. negative spacing
        let err = apply_part_pattern(
            &mut proj,
            0,
            &cads,
            PartPatternSpec::Rectangular2D {
                pattern_id: "bad2".into(),
                source: PartSelector::whole_model("m1"),
                count_x: 2,
                count_y: 2,
                spacing_x_mm: -10.0,
                spacing_y_mm: 30.0,
                alternating_mirror_x: false,
            },
        );
        assert!(err.is_err());
        assert_eq!(proj.setups[0], snapshot);

        // 3. zero polar sweep
        let err = apply_part_pattern(
            &mut proj,
            0,
            &cads,
            PartPatternSpec::Polar2D {
                pattern_id: "bad3".into(),
                source: PartSelector::whole_model("m1"),
                count: 4,
                center_xy_mm: [0.0, 0.0],
                radius_mm: 50.0,
                start_angle_deg: 0.0,
                sweep_deg: 0.0,
                rotate_instances: true,
            },
        );
        assert!(err.is_err());
        assert_eq!(proj.setups[0], snapshot);

        // 4. unknown source model
        let err = apply_part_pattern(
            &mut proj,
            0,
            &cads,
            PartPatternSpec::Mirror {
                pattern_id: "bad4".into(),
                source: PartSelector::whole_model("nonexistent"),
                plane: MirrorPlane::Yz,
                offset_mm: 0.0,
                keep_original: true,
            },
        );
        assert!(matches!(err, Err(PatternError::UnknownSourcePart(_))));
        assert_eq!(proj.setups[0], snapshot);
    }

    #[test]
    fn rebuild_pattern_placements_tracks_moved_source() {
        let (mut proj, cads) = make_single_part_project();
        apply_part_pattern(
            &mut proj,
            0,
            &cads,
            PartPatternSpec::Rectangular2D {
                pattern_id: "pat_1".into(),
                source: PartSelector::whole_model("m1"),
                count_x: 2,
                count_y: 1,
                spacing_x_mm: 50.0,
                spacing_y_mm: 0.0,
                alternating_mirror_x: false,
            },
        )
        .unwrap();

        // Shift source by +25 in X, rebuild
        proj.setups[0].part_placements[0].transform.translate_mm[0] = 25.0;
        let rebuilt = rebuild_pattern_placements(&mut proj, 0, &cads).unwrap();
        assert_eq!(rebuilt, 1);
        let derived = proj.setups[0]
            .part_placements
            .iter()
            .find(|p| p.instance_id.as_deref() == Some("pat_1_r0_c1"))
            .unwrap();
        assert!((derived.transform.translate_mm[0] - 75.0).abs() < 1e-6);
    }
}
