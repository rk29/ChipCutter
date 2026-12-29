//! Phase 47 (`p47-m6`) `InProcessDriver` implementations for patterned model instancing,
//! 2D true-shape sheet nesting, and built-in sample zero-warning audits.

use std::collections::BTreeMap;

use chip_cad::{BodyId, CadDocument, PartKey};
use chip_cam::{
    MachinabilityCheckKind, MachinabilitySeverity, StockConfig, SurfaceMesh3D,
    surface3d::project_surface_z_slab_xy,
};
use chip_machines::{builtin_generic_machine, resolve_machine_definition};
use chip_math::{Aabb3, DVec2, DVec3, RigidFrame3};
use chip_project::{
    CommandOutcome, DiagnosticSeverity, ProjectCommand, ProjectDocument, ProjectSession,
    QueryContext, analyze_project_machinability, compose_setup_cad_document, validate_project,
    validate_setup_machine_limits,
};

use super::InProcessDriver;
use crate::{
    driver::{
        load_part_cads_from_files,
        nesting_patterns_types::{
            NestingPatternsOutcome, NestingPatternsRequest, P47ClearPatternOutcome,
            P47ComposedPartSummary, P47PatternOutcome, P47RejectedRequestOutcome,
            P47SampleAuditRecord, P47SheetNestOutcome,
        },
    },
    registry::StepError,
};

pub(crate) fn find_setup_idx_p47(
    project: &ProjectDocument,
    setup_id: &str,
) -> Result<usize, StepError> {
    project
        .setups
        .iter()
        .position(|s| s.id == setup_id || s.name == setup_id)
        .or(if setup_id.is_empty() && !project.setups.is_empty() {
            Some(0)
        } else {
            None
        })
        .ok_or_else(|| StepError::Execution(format!("setup '{setup_id}' not found")))
}

/// Computes signed volume and outward-normal validity for a closed triangle mesh.
fn check_surface_mesh_outward(sm: &SurfaceMesh3D) -> (Aabb3, usize, f64, bool) {
    let tris = &sm.triangles;
    let verts = &sm.vertices;
    if tris.is_empty() || verts.is_empty() {
        return (Aabb3::EMPTY, 0, 0.0, false);
    }
    let mut aabb = Aabb3::EMPTY;
    let mut sum_pos = DVec3::ZERO;
    for &p in verts {
        aabb.extend_point(p);
        sum_pos += p;
    }
    let centroid = sum_pos / (verts.len() as f64);
    let mut signed_vol6 = 0.0_f64;
    let mut consistent_tris = 0usize;
    let mut valid_tris = 0usize;
    for t in tris {
        let v0 = verts[t.indices[0] as usize];
        let v1 = verts[t.indices[1] as usize];
        let v2 = verts[t.indices[2] as usize];
        let cross = (v1 - v0).cross(v2 - v0);
        if cross.length_squared() <= 1e-18 {
            continue;
        }
        valid_tris += 1;
        let a = v0 - centroid;
        let b = v1 - centroid;
        let c = v2 - centroid;
        signed_vol6 += a.dot(b.cross(c));
        if cross.dot(t.normal) > 0.0 {
            consistent_tris += 1;
        }
    }
    let vol = signed_vol6 / 6.0;
    let outward_ok = valid_tris > 0 && vol > 1e-6 && consistent_tris == valid_tris;
    (aabb, tris.len(), vol, outward_ok)
}

/// Summarizes composed CAD parts (per-part bounds, triangle count, and outward-normal validity)
/// from `compose_setup_cad_document`.
pub(crate) fn summarize_composed_setup_parts(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
) -> Result<(Vec<P47ComposedPartSummary>, bool), StepError> {
    let composed = compose_setup_cad_document(project, setup_idx, part_cads)
        .map_err(|e| StepError::Execution(format!("compose_setup_cad_document: {e}")))?;

    let mut body_ids_by_part: BTreeMap<String, Vec<BodyId>> = BTreeMap::new();
    for b in &composed.doc.bodies {
        if let Some((pk, local_bid)) = composed.provenance.body_to_local.get(&b.id) {
            if composed
                .provenance
                .resolve_composed_body_for_key(pk, *local_bid)
                != Some(b.id)
            {
                return Err(StepError::Assertion(format!(
                    "composed body provenance round-trip mismatch for {}",
                    pk.selector_string()
                )));
            }
            if pk.instance_id.is_some() && pk.instance_suffix().is_none() {
                return Err(StepError::Assertion(
                    "instanced PartKey returned None from instance_suffix".into(),
                ));
            }
            if let Some(src_doc) = part_cads.get(&pk.model_id) {
                if let Some(local_face) = src_doc.faces.iter().find(|f| f.body_id == *local_bid) {
                    if composed
                        .provenance
                        .resolve_composed_face_for_key(pk, local_face.id)
                        .is_none()
                    {
                        return Err(StepError::Assertion(format!(
                            "composed face provenance missing for {}",
                            pk.selector_string()
                        )));
                    }
                    if let Some(local_loop) =
                        src_doc.loops.iter().find(|l| l.face_id == local_face.id)
                        && composed
                            .provenance
                            .resolve_composed_loop_for_key(pk, local_loop.id)
                            .is_none()
                    {
                        return Err(StepError::Assertion(format!(
                            "composed loop provenance missing for {}",
                            pk.selector_string()
                        )));
                    }
                }
                if let Some(local_edge) = src_doc.edges.iter().find(|e| e.body_id == *local_bid)
                    && composed
                        .provenance
                        .resolve_composed_edge_for_key(pk, local_edge.id)
                        .is_none()
                {
                    return Err(StepError::Assertion(format!(
                        "composed edge provenance missing for {}",
                        pk.selector_string()
                    )));
                }
            }
        }
        let key_str = composed
            .provenance
            .body_to_part
            .get(&b.id)
            .map(PartKey::selector_string)
            .unwrap_or_else(|| format!("body_{}", b.id.0));
        body_ids_by_part.entry(key_str).or_default().push(b.id);
    }
    for m in &composed.doc.meshes {
        let key_str = composed
            .provenance
            .body_to_part
            .get(&m.id)
            .map(PartKey::selector_string)
            .unwrap_or_else(|| format!("mesh_{}", m.id.0));
        let vec = body_ids_by_part.entry(key_str).or_default();
        if !vec.contains(&m.id) {
            vec.push(m.id);
        }
    }

    let mut summaries = Vec::with_capacity(body_ids_by_part.len());
    let mut all_ok = !body_ids_by_part.is_empty();
    for (part_key, body_ids) in body_ids_by_part {
        let sm = SurfaceMesh3D::from_cad_document(&composed.doc, &body_ids, &RigidFrame3::IDENTITY);
        let (aabb, triangle_count, signed_vol, outward_normals_valid) =
            check_surface_mesh_outward(&sm);
        if !outward_normals_valid {
            all_ok = false;
        }
        summaries.push(P47ComposedPartSummary {
            part_key,
            min_mm: [aabb.min.x, aabb.min.y, aabb.min.z],
            max_mm: [aabb.max.x, aabb.max.y, aabb.max.z],
            triangle_count,
            signed_volume_mm3: signed_vol,
            outward_normals_valid,
        });
    }

    Ok((summaries, all_ok))
}

fn point_to_segment_dist_2d(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let len2 = ab.length_squared();
    if len2 <= 1e-18 {
        return (p - a).length();
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    (p - (a + ab * t)).length()
}

fn segments_intersect_2d(a0: DVec2, a1: DVec2, b0: DVec2, b1: DVec2) -> bool {
    let orient =
        |p: DVec2, q: DVec2, r: DVec2| (q.x - p.x) * (r.y - p.y) - (q.y - p.y) * (r.x - p.x);
    let o1 = orient(a0, a1, b0);
    let o2 = orient(a0, a1, b1);
    let o3 = orient(b0, b1, a0);
    let o4 = orient(b0, b1, a1);
    (o1 * o2 < 0.0) && (o3 * o4 < 0.0)
}

fn segment_to_segment_dist_2d(a0: DVec2, a1: DVec2, b0: DVec2, b1: DVec2) -> f64 {
    if segments_intersect_2d(a0, a1, b0, b1) {
        return 0.0;
    }
    point_to_segment_dist_2d(a0, b0, b1)
        .min(point_to_segment_dist_2d(a1, b0, b1))
        .min(point_to_segment_dist_2d(b0, a0, a1))
        .min(point_to_segment_dist_2d(b1, a0, a1))
}

fn ring_distance_2d(a: &[DVec2], b: &[DVec2]) -> f64 {
    if a.len() < 3 || b.len() < 3 {
        return f64::INFINITY;
    }
    let mut min_d = f64::INFINITY;
    for i in 0..a.len() {
        let a0 = a[i];
        let a1 = a[(i + 1) % a.len()];
        for j in 0..b.len() {
            let b0 = b[j];
            let b1 = b[(j + 1) % b.len()];
            let d = segment_to_segment_dist_2d(a0, a1, b0, b1);
            if d < min_d {
                min_d = d;
            }
        }
    }
    min_d
}

/// Computes exact 2D polygon inter-part clearance, border-margin compliance, and stock box
/// dimensions after a sheet-nesting run.
pub(crate) fn build_sheet_nest_outcome(
    project: &ProjectDocument,
    setup_idx: usize,
    part_cads: &BTreeMap<String, CadDocument>,
    report: chip_cam::SheetNestReport,
) -> P47SheetNestOutcome {
    let setup = &project.setups[setup_idx];
    let stock_box_dims_mm = match &setup.stock {
        StockConfig::FixedBox {
            width_x,
            depth_y,
            height_z,
            ..
        } => Some([width_x.value_mm, depth_y.value_mm, height_z.value_mm]),
        _ => None,
    };

    let eps = 0.05;
    let margin = report.border_margin_mm;
    let mut placed_2d_aabbs = Vec::with_capacity(report.placed_instances.len());
    let mut all_within_border_margin = true;
    for rec in &report.placed_instances {
        placed_2d_aabbs.push((rec.bounds_min_xy_mm, rec.bounds_max_xy_mm));
        if rec.bounds_min_xy_mm[0] < margin - eps
            || rec.bounds_min_xy_mm[1] < margin - eps
            || rec.bounds_max_xy_mm[0] > report.sheet_width_mm - margin + eps
            || rec.bounds_max_xy_mm[1] > report.sheet_height_mm - margin + eps
        {
            all_within_border_margin = false;
        }
    }

    // Compose the placed setup so every placed instance is transformed/mirrored accurately, then
    // extract each placed part's 2D outer silhouette rings to compute exact pairwise clearance.
    let mut posed_rings: Vec<Vec<Vec<DVec2>>> = Vec::new();
    if let Ok(composed) = compose_setup_cad_document(project, setup_idx, part_cads) {
        let mut by_part: BTreeMap<String, Vec<BodyId>> = BTreeMap::new();
        for b in &composed.doc.bodies {
            let k = composed
                .provenance
                .body_to_part
                .get(&b.id)
                .map(PartKey::selector_string)
                .unwrap_or_else(|| format!("body_{}", b.id.0));
            by_part.entry(k).or_default().push(b.id);
        }
        for m in &composed.doc.meshes {
            let k = composed
                .provenance
                .body_to_part
                .get(&m.id)
                .map(PartKey::selector_string)
                .unwrap_or_else(|| format!("mesh_{}", m.id.0));
            let v = by_part.entry(k).or_default();
            if !v.contains(&m.id) {
                v.push(m.id);
            }
        }
        for body_ids in by_part.values() {
            let sm =
                SurfaceMesh3D::from_cad_document(&composed.doc, body_ids, &RigidFrame3::IDENTITY);
            let z_lo = sm.bounds.min.z - 1.0;
            let z_hi = sm.bounds.max.z + 1.0;
            let slab = project_surface_z_slab_xy(&sm, z_lo, z_hi, 0.25);
            let mut rings = Vec::new();
            for reg in &slab.regions {
                let pts: Vec<DVec2> = reg.outer_ccw.segments.iter().map(|s| s.start()).collect();
                if pts.len() >= 3 {
                    rings.push(pts);
                }
            }
            if !rings.is_empty() {
                posed_rings.push(rings);
            }
        }
    }

    let mut min_clearance: Option<f64> = None;
    for i in 0..posed_rings.len() {
        for j in (i + 1)..posed_rings.len() {
            let mut pair_d = f64::INFINITY;
            for ra in &posed_rings[i] {
                for rb in &posed_rings[j] {
                    let d = ring_distance_2d(ra, rb);
                    if d < pair_d {
                        pair_d = d;
                    }
                }
            }
            if pair_d.is_finite() {
                min_clearance = Some(min_clearance.map_or(pair_d, |cur| cur.min(pair_d)));
            }
        }
    }

    P47SheetNestOutcome {
        report,
        placements: setup.part_placements.clone(),
        stock_box_dims_mm,
        placed_2d_aabbs,
        min_inter_part_clearance_mm: min_clearance,
        all_within_border_margin,
    }
}

/// Builds a [`P47SampleAuditRecord`] from a project, validation report, and machinability report.
pub(crate) fn assemble_sample_audit_record(
    slug: &str,
    project: &ProjectDocument,
    val_report: &chip_project::ProjectValidationReport,
    mach_report: &chip_project::ProjectMachinabilityReport,
    cad_opt: Option<&CadDocument>,
) -> P47SampleAuditRecord {
    let mat = project.effective_workpiece_material();
    let machine = resolve_machine_definition(project.effective_machine_id(), None)
        .unwrap_or_else(|_| builtin_generic_machine());

    let mut validation_errors = Vec::new();
    let mut validation_warnings = Vec::new();
    for d in &val_report.diagnostics {
        let msg = format!("[{}] {}", d.scope, d.message);
        match d.severity {
            DiagnosticSeverity::Error => validation_errors.push(msg),
            DiagnosticSeverity::Warning => validation_warnings.push(msg),
        }
    }

    let preset_summary = project.preset_match_summary();

    let mut machine_limit_warnings = Vec::new();
    for (s_idx, setup) in project.setups.iter().enumerate() {
        for w in validate_setup_machine_limits(project, setup, &machine, cad_opt) {
            machine_limit_warnings.push(format!("setup {s_idx} '{}': {w}", setup.name));
        }
    }

    let mut material_mismatch_findings = Vec::new();
    let mut machinability_warnings = Vec::new();
    let mut machinability_criticals = Vec::new();
    for setup_rep in &mach_report.setups {
        for op_rep in &setup_rep.operations {
            if op_rep.suppressed {
                continue;
            }
            for f in &op_rep.findings {
                let text = format!(
                    "[setup='{}' op='{}' {:?}] {}: {}",
                    setup_rep.setup_name, op_rep.op_name, f.kind, f.title, f.detail
                );
                if f.kind == MachinabilityCheckKind::PresetMaterialMismatch {
                    material_mismatch_findings.push(text.clone());
                }
                match f.severity {
                    MachinabilitySeverity::Warning => machinability_warnings.push(text),
                    MachinabilitySeverity::Critical => machinability_criticals.push(text),
                    MachinabilitySeverity::Info | MachinabilitySeverity::Ok => {}
                }
            }
        }
    }

    P47SampleAuditRecord {
        slug: slug.to_string(),
        workpiece_material_id: mat.id.clone(),
        workpiece_material_name: mat.name.clone(),
        validation_errors,
        validation_warnings,
        preset_mismatched_count: preset_summary.mismatched_count,
        preset_needing_update_count: preset_summary.needing_update_count,
        machine_limit_warnings,
        material_mismatch_findings,
        machinability_warnings,
        machinability_criticals,
    }
}

impl InProcessDriver {
    pub(super) fn p47_execute_impl(
        &mut self,
        project: &mut ProjectDocument,
        model_files: &BTreeMap<String, Vec<u8>>,
        req: NestingPatternsRequest,
    ) -> Result<NestingPatternsOutcome, StepError> {
        match req {
            NestingPatternsRequest::ApplyPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs: vec![spec],
                        undo_label: None,
                    },
                    &ctx,
                );
                *project = session.into_document();
                let rep = match res
                    .map_err(|e| StepError::Execution(format!("ApplyPartPattern: {e}")))?
                {
                    CommandOutcome::PartPatternApplied { mut reports, .. } => reports.remove(0),
                    other => {
                        return Err(StepError::Execution(format!(
                            "unexpected ApplyPartPattern outcome: {other:?}"
                        )));
                    }
                };
                let (composed_parts, all_outward_normals_valid) =
                    summarize_composed_setup_parts(project, setup_idx, &part_cads)?;
                Ok(NestingPatternsOutcome::PatternApplied(P47PatternOutcome {
                    pattern_id: rep.pattern_id,
                    placements: rep.placements,
                    composed_parts,
                    all_outward_normals_valid,
                }))
            }
            NestingPatternsRequest::ClearPartPattern {
                setup_id,
                pattern_id,
            } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let res = session.execute(ProjectCommand::RemovePartPattern {
                    setup_idx,
                    pattern_id,
                    clear_sheet_nest: false,
                });
                *project = session.into_document();
                let rep = match res
                    .map_err(|e| StepError::Execution(format!("RemovePartPattern: {e}")))?
                {
                    CommandOutcome::PartPatternRemoved { report, .. } => report,
                    other => {
                        return Err(StepError::Execution(format!(
                            "unexpected RemovePartPattern outcome: {other:?}"
                        )));
                    }
                };
                Ok(NestingPatternsOutcome::PatternCleared(
                    P47ClearPatternOutcome {
                        removed_instance_count: rep.removed_instance_count,
                        remaining_placements: project.setups[setup_idx].part_placements.clone(),
                    },
                ))
            }
            NestingPatternsRequest::AttemptInvalidPartPattern { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let before = project.setups[setup_idx].part_placements.clone();
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::ApplyPartPattern {
                        setup_idx,
                        specs: vec![spec],
                        undo_label: None,
                    },
                    &ctx,
                );
                *project = session.into_document();
                let after = project.setups[setup_idx].part_placements.clone();
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e.to_string(),
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::NestSheet { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &ctx,
                );
                *project = session.into_document();
                let report =
                    match res.map_err(|e| StepError::Execution(format!("NestSetupSheet: {e}")))? {
                        CommandOutcome::SetupSheetNested { report, .. } => report,
                        other => {
                            return Err(StepError::Execution(format!(
                                "unexpected NestSetupSheet outcome: {other:?}"
                            )));
                        }
                    };
                Ok(NestingPatternsOutcome::SheetNested(
                    build_sheet_nest_outcome(project, setup_idx, &part_cads, report),
                ))
            }
            NestingPatternsRequest::AttemptInvalidSheetNest { setup_id, spec } => {
                let setup_idx = find_setup_idx_p47(project, &setup_id)?;
                let part_cads = load_part_cads_from_files(project, model_files)?;
                let before = project.setups[setup_idx].part_placements.clone();
                let mut session =
                    ProjectSession::new(std::mem::replace(project, ProjectDocument::new("")));
                let ctx = QueryContext::empty().with_cad_docs(&part_cads);
                let res = session.execute_with_context(
                    ProjectCommand::NestSetupSheet {
                        setup_idx,
                        spec: Box::new(spec),
                    },
                    &ctx,
                );
                *project = session.into_document();
                let after = project.setups[setup_idx].part_placements.clone();
                match res {
                    Ok(_) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: false,
                            error_message: String::new(),
                            placements_unchanged: before == after,
                        },
                    )),
                    Err(e) => Ok(NestingPatternsOutcome::Rejected(
                        P47RejectedRequestOutcome {
                            rejected: true,
                            error_message: e.to_string(),
                            placements_unchanged: before == after,
                        },
                    )),
                }
            }
            NestingPatternsRequest::AuditSample { slug, project_dir } => {
                let part_cads = if model_files.is_empty() {
                    BTreeMap::new()
                } else {
                    load_part_cads_from_files(project, model_files).unwrap_or_default()
                };
                let primary_cad = project
                    .primary_part_model()
                    .and_then(|m| part_cads.get(&m.id));
                let machine = resolve_machine_definition(project.effective_machine_id(), None)
                    .unwrap_or_else(|_| builtin_generic_machine());
                let val_report = validate_project(project, project_dir.as_deref(), primary_cad);
                let mach_report = analyze_project_machinability(project, &machine, primary_cad);
                Ok(NestingPatternsOutcome::SampleAudited(
                    assemble_sample_audit_record(
                        &slug,
                        project,
                        &val_report,
                        &mach_report,
                        primary_cad,
                    ),
                ))
            }
        }
    }
}
