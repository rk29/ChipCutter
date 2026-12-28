use std::collections::{HashMap, HashSet};

use chip_cad::{
    CadDocument, FaceId, RematchOutcome, SelectionBinding, TopologyGraph,
    expand_coaxial_hole_faces, rematch_edge, rematch_face, rematch_loop,
};
use chip_cam::{
    GeometrySelectionItem, OperationStatus, WcsAxisRef, WcsFeaturePointRef, WcsOrientationMode,
    WcsOriginMode, cad_binding_to_sketch_face, extract_selection_features_with_sketches,
    sketch_face_to_cad_binding,
};
use chip_sketch::SketchAnchor;
use serde::{Deserialize, Serialize};

use crate::document::{ModelEntry, ProjectDocument};

/// Per-operation outcome after reloading a revised STEP model (`02-cad-selection.md` §CAD Reload).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OperationReloadOutcome {
    ReboundDirty {
        setup_name: String,
        op_id: String,
        op_name: String,
        updated_indices: usize,
    },
    NeedsRepick {
        setup_name: String,
        op_id: String,
        op_name: String,
        reason: String,
    },
    SuppressedSkipped {
        setup_name: String,
        op_id: String,
        op_name: String,
    },
}

/// Summary report returned by [`rebind_project_to_reloaded_cad`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CadReloadReport {
    pub model_id: String,
    pub new_sha256: String,
    pub setup_wcs_warnings: Vec<String>,
    pub operation_outcomes: Vec<OperationReloadOutcome>,
    pub rebound_dirty_count: usize,
    pub needs_repick_count: usize,
}

impl CadReloadReport {
    pub fn summary_line(&self) -> String {
        if self.needs_repick_count == 0 && self.setup_wcs_warnings.is_empty() {
            format!(
                "Reloaded CAD & re-bound {} operation(s) cleanly (Dirty — press Ctrl+G to regenerate).",
                self.rebound_dirty_count
            )
        } else {
            format!(
                "Reloaded CAD: {} operation(s) re-bound cleanly, {} need re-pick ({} WCS warning(s)).",
                self.rebound_dirty_count,
                self.needs_repick_count,
                self.setup_wcs_warnings.len()
            )
        }
    }
}

/// Re-binds all Setup WCS references and Operation geometry selections in `project` against a
/// revised [`CadDocument`] (`02-cad-selection.md` §Re-Matching Algorithm).
///
/// 1. Updates `project.models[model_idx].sha256`.
/// 2. Re-binds Setup WCS alignment & feature origin entities first.
/// 3. Re-binds every Operation's `GeometrySelectionItem`s (including `OpenChain` healing via `topo`),
///    marking matched operations `Dirty` and flagging missing/ambiguous selections `NeedsRepick`
///    without losing tool, feed/speed, height, pass, or holding-tab parameters!
pub(crate) fn rebind_project_to_reloaded_cad(
    project: &mut ProjectDocument,
    model_idx: usize,
    new_doc: &CadDocument,
    topo: &TopologyGraph,
    new_sha256: &str,
    new_stored_path: Option<String>,
) -> CadReloadReport {
    if project.models.is_empty() {
        project.models.push(ModelEntry {
            id: "model_1".to_string(),
            path: new_stored_path.unwrap_or_else(|| new_doc.source_name.clone()),
            sha256: new_sha256.to_string(),
            role: Default::default(),
            unit_override: None,
            transform: chip_cad::ModelTransform::IDENTITY,
        });
    } else if let Some(entry) = project.models.get_mut(model_idx) {
        entry.sha256 = new_sha256.to_string();
        if let Some(p) = new_stored_path {
            entry.path = p;
        }
    }

    let model_id = project
        .models
        .get(model_idx)
        .map_or_else(|| "model_1".to_string(), |m| m.id.clone());
    let is_primary_part_model = project.primary_part_model_index() == Some(model_idx);

    let mut report = CadReloadReport {
        model_id: model_id.clone(),
        new_sha256: new_sha256.to_string(),
        ..CadReloadReport::default()
    };

    // Step 0: Re-bind associative `SketchAnchor::PlanarFace` sketches on revised STEP geometry
    // (scoped to primary part model since `SketchFaceBinding` targets the primary model).
    let mut broken_sketch_reasons: HashMap<String, String> = HashMap::new();
    let mut updated_sketch_indices: HashSet<String> = HashSet::new();
    if is_primary_part_model {
        for sk in &mut project.sketches {
            if let SketchAnchor::PlanarFace { face_binding, .. } = &mut sk.anchor {
                let cad_bind = sketch_face_to_cad_binding(face_binding);
                match rematch_face(new_doc, &cad_bind) {
                    RematchOutcome::Matched {
                        updated_binding,
                        index_changed,
                        ..
                    } => {
                        *face_binding = cad_binding_to_sketch_face(&updated_binding);
                        if index_changed {
                            updated_sketch_indices.insert(sk.id.clone());
                        }
                    }
                    RematchOutcome::Ambiguous { message, .. }
                    | RematchOutcome::Missing { message } => {
                        let msg = format!(
                            "Sketch '{}' host planar face could not re-bind: {message}",
                            sk.name
                        );
                        report.setup_wcs_warnings.push(msg.clone());
                        broken_sketch_reasons.insert(sk.id.clone(), msg);
                    }
                }
            }
        }
    }

    // Step 0b: Re-bind associative 3D/2D selections inside reusable `ProjectDocument::avoid_regions`
    let mut broken_shared_avoid_reasons: HashMap<String, String> = HashMap::new();
    let mut updated_shared_avoid_ids: HashSet<String> = HashSet::new();
    let mut touched_shared_avoid_ids: HashSet<String> = HashSet::new();
    for shared in &mut project.avoid_regions {
        if shared.selections.is_empty() {
            continue;
        }
        let res = rebind_selection_list(
            &shared.selections,
            new_doc,
            topo,
            &model_id,
            is_primary_part_model,
            &broken_sketch_reasons,
            &updated_sketch_indices,
        );
        if !res.touched_by_model {
            continue;
        }
        touched_shared_avoid_ids.insert(shared.id.clone());
        if !res.updated_selections.is_empty() {
            shared.selections = res.updated_selections;
        }
        if res.changed_index_count > 0 {
            updated_shared_avoid_ids.insert(shared.id.clone());
        }
        if !res.failure_reasons.is_empty() {
            let msg = format!(
                "Shared Avoid / Keep-Out '{}' failed to re-bind: {}",
                shared.name,
                res.failure_reasons.join(" ")
            );
            report.setup_wcs_warnings.push(msg.clone());
            broken_shared_avoid_reasons.insert(shared.id.clone(), msg);
        }
    }

    let display_unit = project.display_units;
    let project_tools = project.tools.clone();
    let project_sketches = project.sketches.clone();
    let shared_suppressed_map: HashMap<String, bool> = project
        .avoid_regions
        .iter()
        .map(|r| (r.id.clone(), r.suppressed))
        .collect();

    for setup in &mut project.setups {
        // Clamp legacy target_bodies only when reloading the primary part model in single-pose mode
        if is_primary_part_model && setup.part_placements.is_empty() {
            setup
                .target_bodies
                .retain(|b| (b.0 as usize) < new_doc.bodies.len());
        }

        // Step 1: Re-bind Setup WCS orientation & origin feature references targeting `model_id`
        rebind_setup_wcs(
            setup,
            new_doc,
            &model_id,
            is_primary_part_model,
            &mut report.setup_wcs_warnings,
        );

        let setup_includes_model = setup.part_placements.is_empty()
            || setup
                .part_placements
                .iter()
                .any(|p| p.included && p.model_id == model_id);

        let resolved_setup_opt = if is_primary_part_model && setup.part_placements.is_empty() {
            setup
                .resolve_with_sketches(new_doc, &project_sketches, display_unit)
                .ok()
        } else {
            None
        };

        // Step 2: Re-bind Operation geometry selections scoped to `model_id`
        for op in &mut setup.operations {
            if op.suppressed {
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::SuppressedSkipped {
                        setup_name: setup.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                    });
                continue;
            }

            let mut changed_index_count = 0usize;
            let mut failure_reasons: Vec<String> = Vec::new();
            let mut touched_by_reload = false;

            if !op.selections.is_empty() {
                let res = rebind_selection_list(
                    &op.selections,
                    new_doc,
                    topo,
                    &model_id,
                    is_primary_part_model,
                    &broken_sketch_reasons,
                    &updated_sketch_indices,
                );
                if res.touched_by_model {
                    touched_by_reload = true;
                    if !res.updated_selections.is_empty() {
                        op.selections = res.updated_selections;
                    }
                    changed_index_count += res.changed_index_count;
                    failure_reasons.extend(res.failure_reasons);
                }
            } else if setup_includes_model {
                // Operations with no explicit face/edge selections (e.g., 3D surface finishing over
                // the full Setup target solid) depend on every included model in the Setup.
                touched_by_reload = true;
            }

            if !op.avoid.selections.is_empty() {
                let res = rebind_selection_list(
                    &op.avoid.selections,
                    new_doc,
                    topo,
                    &model_id,
                    is_primary_part_model,
                    &broken_sketch_reasons,
                    &updated_sketch_indices,
                );
                if res.touched_by_model {
                    touched_by_reload = true;
                    if !res.updated_selections.is_empty() {
                        op.avoid.selections = res.updated_selections;
                    }
                    changed_index_count += res.changed_index_count;
                    for f in res.failure_reasons {
                        failure_reasons.push(format!("Avoid / Keep-Out: {f}"));
                    }
                }
            }

            for sid in &op.avoid.shared_region_ids {
                if shared_suppressed_map.get(sid).copied().unwrap_or(false) {
                    continue;
                }
                if touched_shared_avoid_ids.contains(sid) {
                    touched_by_reload = true;
                }
                if updated_shared_avoid_ids.contains(sid) {
                    changed_index_count += 1;
                }
                if let Some(reason) = broken_shared_avoid_reasons.get(sid) {
                    failure_reasons.push(reason.clone());
                }
            }

            // Operations whose selections belong exclusively to sibling models remain completely
            // untouched (`Clean` stays `Clean`, zero spurious `NeedsRepick`!).
            if !touched_by_reload {
                continue;
            }

            if failure_reasons.is_empty() {
                if let Some(rs) = &resolved_setup_opt {
                    let mut eval_ctx = rs.eval_context(display_unit);
                    if let Some(tid) = &op.tool_id
                        && let Some(t) = project_tools.iter().find(|t| &t.id == tid)
                    {
                        t.populate_eval_context(&mut eval_ctx);
                    }
                    if !op.selections.is_empty()
                        && let Ok(sum) = extract_selection_features_with_sketches(
                            new_doc,
                            &project_sketches,
                            rs,
                            &op.selections,
                        )
                    {
                        eval_ctx.set_var("feature_top_z", sum.inferred_top_z_wcs);
                        eval_ctx.set_var("feature_bottom_z", sum.inferred_bottom_z_wcs);
                        if let Some(hd) = sum.primary_hole_diameter_mm {
                            eval_ctx.set_var("hole_d", hd);
                        }
                    }
                    op.reevaluate_all(&eval_ctx);
                }
                op.runtime_status = OperationStatus::Dirty;
                report.rebound_dirty_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::ReboundDirty {
                        setup_name: setup.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                        updated_indices: changed_index_count,
                    });
            } else {
                let reason = failure_reasons.join(" ");
                op.runtime_status = OperationStatus::NeedsRepick {
                    message: reason.clone(),
                };
                report.needs_repick_count += 1;
                report
                    .operation_outcomes
                    .push(OperationReloadOutcome::NeedsRepick {
                        setup_name: setup.name.clone(),
                        op_id: op.id.clone(),
                        op_name: op.name.clone(),
                        reason,
                    });
            }
        }
    }

    report
}

struct RebindListResult {
    updated_selections: Vec<GeometrySelectionItem>,
    changed_index_count: usize,
    failure_reasons: Vec<String>,
    touched_by_model: bool,
}

#[inline]
fn binding_targets_model(
    binding: &SelectionBinding,
    target_model_id: &str,
    is_primary_part_model: bool,
) -> bool {
    match binding.model_id.as_deref() {
        Some(mid) => mid == target_model_id,
        None => is_primary_part_model,
    }
}

fn rebind_selection_list(
    selections: &[GeometrySelectionItem],
    new_doc: &CadDocument,
    topo: &TopologyGraph,
    target_model_id: &str,
    is_primary_part_model: bool,
    broken_sketch_reasons: &HashMap<String, String>,
    updated_sketch_indices: &HashSet<String>,
) -> RebindListResult {
    let mut updated_selections: Vec<GeometrySelectionItem> = Vec::with_capacity(selections.len());
    let mut claimed_faces: HashSet<FaceId> = HashSet::new();
    let mut claimed_coaxial_reps: HashSet<FaceId> = HashSet::new();
    let mut changed_index_count = 0usize;
    let mut failure_reasons: Vec<String> = Vec::new();
    let mut touched_by_model = false;

    for item in selections {
        match item {
            GeometrySelectionItem::PlanarFace { binding } => {
                if !binding_targets_model(binding, target_model_id, is_primary_part_model) {
                    updated_selections.push(item.clone());
                    continue;
                }
                touched_by_model = true;
                match rematch_face(new_doc, binding) {
                    RematchOutcome::Matched {
                        id,
                        updated_binding,
                        index_changed,
                        ..
                    } => {
                        if !claimed_faces.insert(id) {
                            failure_reasons.push(format!(
                                "Planar Face #{} merged into an already-selected face #{}.",
                                binding.last_index, id.0
                            ));
                        } else {
                            if index_changed {
                                changed_index_count += 1;
                            }
                            updated_selections.push(GeometrySelectionItem::PlanarFace {
                                binding: updated_binding,
                            });
                        }
                    }
                    RematchOutcome::Ambiguous { message, .. }
                    | RematchOutcome::Missing { message } => {
                        failure_reasons.push(message);
                    }
                }
            }
            GeometrySelectionItem::ClosedLoop {
                binding,
                reverse,
                side_flip,
            } => {
                if !binding_targets_model(binding, target_model_id, is_primary_part_model) {
                    updated_selections.push(item.clone());
                    continue;
                }
                touched_by_model = true;
                match rematch_loop(new_doc, binding) {
                    RematchOutcome::Matched {
                        updated_binding,
                        index_changed,
                        ..
                    } => {
                        if index_changed {
                            changed_index_count += 1;
                        }
                        updated_selections.push(GeometrySelectionItem::ClosedLoop {
                            binding: updated_binding,
                            reverse: *reverse,
                            side_flip: *side_flip,
                        });
                    }
                    RematchOutcome::Ambiguous { message, .. }
                    | RematchOutcome::Missing { message } => {
                        failure_reasons.push(message);
                    }
                }
            }
            GeometrySelectionItem::OpenChain {
                start_edge,
                end_edge,
                reverse,
                side_flip,
                ..
            } => {
                if !binding_targets_model(start_edge, target_model_id, is_primary_part_model)
                    && !binding_targets_model(end_edge, target_model_id, is_primary_part_model)
                {
                    updated_selections.push(item.clone());
                    continue;
                }
                touched_by_model = true;
                let s_out = rematch_edge(new_doc, start_edge);
                let e_out = rematch_edge(new_doc, end_edge);
                match (s_out, e_out) {
                    (
                        RematchOutcome::Matched {
                            id: s_eid,
                            updated_binding: s_bind,
                            index_changed: s_chg,
                            ..
                        },
                        RematchOutcome::Matched {
                            id: e_eid,
                            updated_binding: e_bind,
                            index_changed: e_chg,
                            ..
                        },
                    ) => {
                        if let Some(chained) = topo.find_open_edge_chain(new_doc, s_eid, e_eid) {
                            if s_chg || e_chg {
                                changed_index_count += 1;
                            }
                            updated_selections.push(GeometrySelectionItem::OpenChain {
                                body_id: s_bind.body_id,
                                start_edge: s_bind,
                                end_edge: e_bind,
                                resolved_edges: chained,
                                reverse: *reverse,
                                side_flip: *side_flip,
                            });
                        } else {
                            failure_reasons.push(format!(
                                "Open chain between re-matched Edge #{} and Edge #{} is no longer connected.",
                                s_eid.0, e_eid.0
                            ));
                        }
                    }
                    (
                        RematchOutcome::Ambiguous { message, .. }
                        | RematchOutcome::Missing { message },
                        _,
                    )
                    | (
                        _,
                        RematchOutcome::Ambiguous { message, .. }
                        | RematchOutcome::Missing { message },
                    ) => {
                        failure_reasons.push(message);
                    }
                }
            }
            GeometrySelectionItem::CylindricalHole { binding } => {
                if !binding_targets_model(binding, target_model_id, is_primary_part_model) {
                    updated_selections.push(item.clone());
                    continue;
                }
                touched_by_model = true;
                match rematch_face(new_doc, binding) {
                    RematchOutcome::Matched {
                        id,
                        updated_binding,
                        index_changed,
                        ..
                    } => {
                        let group = expand_coaxial_hole_faces(new_doc, id);
                        let rep = group.iter().copied().min().unwrap_or(id);
                        let was_same_coaxial_in_old = selections.iter().any(|other| {
                            if let GeometrySelectionItem::CylindricalHole { binding: ob } = other {
                                binding_targets_model(ob, target_model_id, is_primary_part_model)
                                    && ob.last_index != binding.last_index
                                    && (ob.signature.centroid_mm - binding.signature.centroid_mm)
                                        .length()
                                        <= 0.25
                            } else {
                                false
                            }
                        });

                        if !was_same_coaxial_in_old && !claimed_coaxial_reps.insert(rep) {
                            failure_reasons.push(format!(
                                "Hole #{} collided onto already-matched Hole #{}; original hole was likely deleted.",
                                binding.last_index, id.0
                            ));
                        } else {
                            claimed_coaxial_reps.insert(rep);
                            if index_changed {
                                changed_index_count += 1;
                            }
                            updated_selections.push(GeometrySelectionItem::CylindricalHole {
                                binding: updated_binding,
                            });
                        }
                    }
                    RematchOutcome::Ambiguous { message, .. }
                    | RematchOutcome::Missing { message } => {
                        failure_reasons.push(message);
                    }
                }
            }
            GeometrySelectionItem::SketchRegion { sketch_id, .. }
            | GeometrySelectionItem::SketchEntity { sketch_id, .. }
            | GeometrySelectionItem::SketchLayerAll { sketch_id, .. } => {
                if let Some(err) = broken_sketch_reasons.get(sketch_id) {
                    touched_by_model = true;
                    failure_reasons.push(err.clone());
                } else {
                    if updated_sketch_indices.contains(sketch_id) {
                        touched_by_model = true;
                        changed_index_count += 1;
                    }
                    updated_selections.push(item.clone());
                }
            }
            GeometrySelectionItem::PartOuterSilhouettes { .. } => {
                updated_selections.push(item.clone());
            }
        }
    }

    RebindListResult {
        updated_selections,
        changed_index_count,
        failure_reasons,
        touched_by_model,
    }
}

fn rebind_setup_wcs(
    setup: &mut chip_cam::Setup,
    new_doc: &CadDocument,
    target_model_id: &str,
    is_primary_part_model: bool,
    warnings: &mut Vec<String>,
) {
    match &mut setup.wcs.orientation {
        WcsOrientationMode::ModelOrientation { .. } => {}
        WcsOrientationMode::SelectZAndX { z_ref, x_ref, .. } => {
            rebind_axis_ref(
                z_ref,
                new_doc,
                target_model_id,
                is_primary_part_model,
                &setup.name,
                "+Z axis",
                warnings,
            );
            if let Some(xr) = x_ref {
                rebind_axis_ref(
                    xr,
                    new_doc,
                    target_model_id,
                    is_primary_part_model,
                    &setup.name,
                    "+X axis",
                    warnings,
                );
            }
        }
        WcsOrientationMode::SelectXYPlane {
            face_ref,
            x_edge_ref,
            ..
        } => {
            rebind_face_binding(
                face_ref,
                new_doc,
                target_model_id,
                is_primary_part_model,
                &setup.name,
                "XY plane face",
                warnings,
            );
            if let Some(er) = x_edge_ref {
                rebind_edge_binding(
                    er,
                    new_doc,
                    target_model_id,
                    is_primary_part_model,
                    &setup.name,
                    "X alignment edge",
                    warnings,
                );
            }
        }
    }

    if let WcsOriginMode::SelectedCadFeature { feature } = &mut setup.wcs.origin {
        match feature {
            WcsFeaturePointRef::EdgeStart(b)
            | WcsFeaturePointRef::EdgeMidpoint(b)
            | WcsFeaturePointRef::EdgeEnd(b)
            | WcsFeaturePointRef::CircleCenter(b) => {
                rebind_edge_binding(
                    b,
                    new_doc,
                    target_model_id,
                    is_primary_part_model,
                    &setup.name,
                    "WCS origin edge",
                    warnings,
                );
            }
            WcsFeaturePointRef::HoleAxisCenter { hole_face, .. } => {
                rebind_face_binding(
                    hole_face,
                    new_doc,
                    target_model_id,
                    is_primary_part_model,
                    &setup.name,
                    "WCS origin hole",
                    warnings,
                );
            }
        }
    }
}

fn rebind_axis_ref(
    axis_ref: &mut WcsAxisRef,
    new_doc: &CadDocument,
    target_model_id: &str,
    is_primary_part_model: bool,
    setup_name: &str,
    label: &str,
    warnings: &mut Vec<String>,
) {
    match axis_ref {
        WcsAxisRef::FaceAxis(b) => rebind_face_binding(
            b,
            new_doc,
            target_model_id,
            is_primary_part_model,
            setup_name,
            label,
            warnings,
        ),
        WcsAxisRef::EdgeDirection(b) => rebind_edge_binding(
            b,
            new_doc,
            target_model_id,
            is_primary_part_model,
            setup_name,
            label,
            warnings,
        ),
    }
}

fn rebind_face_binding(
    binding: &mut SelectionBinding,
    new_doc: &CadDocument,
    target_model_id: &str,
    is_primary_part_model: bool,
    setup_name: &str,
    label: &str,
    warnings: &mut Vec<String>,
) {
    if !binding_targets_model(binding, target_model_id, is_primary_part_model) {
        return;
    }
    match rematch_face(new_doc, binding) {
        RematchOutcome::Matched {
            updated_binding, ..
        } => {
            *binding = updated_binding;
        }
        RematchOutcome::Ambiguous { message, .. } | RematchOutcome::Missing { message } => {
            warnings.push(format!("Setup '{setup_name}' {label}: {message}"));
        }
    }
}

fn rebind_edge_binding(
    binding: &mut SelectionBinding,
    new_doc: &CadDocument,
    target_model_id: &str,
    is_primary_part_model: bool,
    setup_name: &str,
    label: &str,
    warnings: &mut Vec<String>,
) {
    if !binding_targets_model(binding, target_model_id, is_primary_part_model) {
        return;
    }
    match rematch_edge(new_doc, binding) {
        RematchOutcome::Matched {
            updated_binding, ..
        } => {
            *binding = updated_binding;
        }
        RematchOutcome::Ambiguous { message, .. } | RematchOutcome::Missing { message } => {
            warnings.push(format!("Setup '{setup_name}' {label}: {message}"));
        }
    }
}
