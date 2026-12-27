//! D8 CAD Models, Model Transforms, Metadata, & Associative CAD Reload command handlers
//! (`AddModel`, `ReplacePrimaryPartModel`, `RemoveModel`, `UpdateModelMetadata`,
//! `TransformModel`, `ReloadModelCad`).

use std::collections::HashSet;

use chip_cad::{MeshUnitKind, ModelTransform};
use chip_cam::{FixtureKind, OperationStatus, RestMachiningMode};

use crate::{
    cache::resolve_upstream_rest_op_indices,
    commands::{CommandError, CommandOutcome, validate_trimmed_id},
    document::{ModelEntry, ModelRole, ProjectDocument},
    history::UndoHistory,
    mutations::mark_ops_dirty_with_rest_and_carryover,
    query::QueryContext,
    reload::{CadReloadReport, OperationReloadOutcome, rebind_project_to_reloaded_cad},
};

pub(crate) struct AddModelArgs {
    pub entry: ModelEntry,
    pub explicit_id: Option<String>,
    pub insert_at: Option<usize>,
    pub upsert: bool,
    pub record_undo: bool,
    pub undo_label: Option<String>,
}

pub(crate) struct ReloadModelCadArgs {
    pub model_idx: usize,
    pub new_sha256: String,
    pub new_stored_path: Option<String>,
    pub allow_needs_repick: bool,
    pub undo_label: Option<String>,
}

fn validate_model_idx(doc: &ProjectDocument, model_idx: usize) -> Result<usize, CommandError> {
    let model_count = doc.models.len();
    if model_idx >= model_count {
        return Err(CommandError::ModelOutOfRange {
            model_idx,
            model_count,
        });
    }
    Ok(model_count)
}

/// Validates finite components and scale bounds on `transform` before any mutation or Undo push.
pub(crate) fn validate_model_transform(transform: &ModelTransform) -> Result<(), CommandError> {
    for (field, &val) in ["translate_mm.x", "translate_mm.y", "translate_mm.z"]
        .iter()
        .zip(transform.translate_mm.iter())
    {
        if !val.is_finite() {
            return Err(CommandError::NonFiniteCoordinate { field });
        }
    }
    for (field, &val) in ["rotate_deg.x", "rotate_deg.y", "rotate_deg.z"]
        .iter()
        .zip(transform.rotate_deg.iter())
    {
        if !val.is_finite() {
            return Err(CommandError::NonFiniteCoordinate { field });
        }
    }
    for (field, &val) in ["scale.x", "scale.y", "scale.z"]
        .iter()
        .zip(transform.scale.iter())
    {
        if !val.is_finite() {
            return Err(CommandError::NonFiniteCoordinate { field });
        }
    }
    transform
        .validate()
        .map_err(|e| CommandError::InvalidModelTransform {
            reason: e.to_string(),
        })
}

/// Allocates a globally collision-free `model_<n>` identifier by scanning existing models.
pub(crate) fn next_unique_model_id(doc: &ProjectDocument) -> String {
    let mut n = doc.models.len() + 1;
    loop {
        let cand = format!("model_{n}");
        if doc.model_by_id(&cand).is_none() {
            return cand;
        }
        n += 1;
    }
}

fn merge_unique_ids(dst: &mut Vec<String>, src: Vec<String>) {
    for id in src {
        if !dst.iter().any(|existing| existing == &id) {
            dst.push(id);
        }
    }
}

/// Marks every setup's operations (plus transitive carryover dependents) `Dirty`, returning
/// deduplicated `(invalidated_setup_ids, invalidated_op_ids)`.
fn mark_all_setups_and_carryover_dirty(doc: &mut ProjectDocument) -> (Vec<String>, Vec<String>) {
    let setup_count = doc.setups.len();
    let mut invalidated_setup_ids = Vec::new();
    let mut invalidated_op_ids = Vec::new();
    for s_idx in 0..setup_count {
        let (s_ids, o_ids) = doc.mark_setup_and_carryover_dependents_dirty_returning_ids(s_idx);
        merge_unique_ids(&mut invalidated_setup_ids, s_ids);
        merge_unique_ids(&mut invalidated_op_ids, o_ids);
    }
    (invalidated_setup_ids, invalidated_op_ids)
}

/// Marks the specified setup indices and all their transitive carryover dependents `Dirty`,
/// returning deduplicated `(invalidated_setup_ids, invalidated_op_ids)`.
fn mark_setups_and_carryover_dirty(
    doc: &mut ProjectDocument,
    setup_indices: &[usize],
) -> (Vec<String>, Vec<String>) {
    let mut invalidated_setup_ids = Vec::new();
    let mut invalidated_op_ids = Vec::new();
    for &s_idx in setup_indices {
        let (s_ids, o_ids) = doc.mark_setup_and_carryover_dependents_dirty_returning_ids(s_idx);
        merge_unique_ids(&mut invalidated_setup_ids, s_ids);
        merge_unique_ids(&mut invalidated_op_ids, o_ids);
    }
    (invalidated_setup_ids, invalidated_op_ids)
}

pub(crate) fn handle_add_model(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: AddModelArgs,
) -> Result<CommandOutcome, CommandError> {
    let AddModelArgs {
        mut entry,
        explicit_id,
        insert_at,
        upsert,
        record_undo,
        undo_label,
    } = args;

    validate_model_transform(&entry.transform)?;

    if let Some(slot) = insert_at
        && slot > doc.models.len()
    {
        return Err(CommandError::IndexOutOfRange {
            entity: "model",
            index: slot,
            len: doc.models.len(),
        });
    }

    let (target_id, existing_idx) = match explicit_id {
        Some(raw) => {
            let trimmed = validate_trimmed_id(&raw, "model")?;
            let existing = doc.models.iter().position(|m| m.id == trimmed);
            if existing.is_some() && !upsert {
                return Err(CommandError::DuplicateId {
                    entity: "model",
                    id: trimmed,
                });
            }
            (trimmed, existing)
        }
        None => (next_unique_model_id(doc), None),
    };

    let replaced_existing = existing_idx.is_some();
    let previous_was_part = existing_idx
        .and_then(|idx| doc.models.get(idx))
        .is_some_and(|m| m.role.is_part());
    let new_is_part = entry.role.is_part();

    if record_undo {
        let label = undo_label.as_deref().unwrap_or(if replaced_existing {
            "Update Model"
        } else {
            "Add Model"
        });
        history.record_before_edit(label, None, doc);
    }

    entry.id = target_id.clone();

    let model_idx = if let Some(idx) = existing_idx {
        doc.models[idx] = entry;
        idx
    } else if let Some(slot) = insert_at {
        doc.models.insert(slot, entry);
        slot
    } else {
        let idx = doc.models.len();
        doc.models.push(entry);
        idx
    };

    let (invalidated_setup_ids, invalidated_op_ids) = if new_is_part || previous_was_part {
        mark_all_setups_and_carryover_dirty(doc)
    } else if replaced_existing {
        let affected_setups: Vec<usize> = doc
            .setups
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.fixtures.iter().any(|f| {
                    matches!(
                        &f.kind,
                        FixtureKind::ImportedModel { model_id, .. } if model_id == &target_id
                    )
                })
            })
            .map(|(idx, _)| idx)
            .collect();
        mark_setups_and_carryover_dirty(doc, &affected_setups)
    } else {
        (Vec::new(), Vec::new())
    };

    Ok(CommandOutcome::ModelAdded {
        model_idx,
        model_id: target_id,
        replaced_existing,
        model_count: doc.models.len(),
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_replace_primary_part_model(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    mut entry: ModelEntry,
    record_undo: bool,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_model_transform(&entry.transform)?;
    entry.role = ModelRole::Part;

    let desired_id = if entry.id.trim().is_empty() {
        let mut n = 1usize;
        loop {
            let cand = format!("model_{n}");
            let collides_fixture = doc
                .models
                .iter()
                .any(|m| m.role.is_fixture() && m.id == cand);
            if !collides_fixture {
                break cand;
            }
            n += 1;
        }
    } else {
        let trimmed = entry.id.trim().to_string();
        if doc
            .models
            .iter()
            .any(|m| m.role.is_fixture() && m.id == trimmed)
        {
            return Err(CommandError::DuplicateId {
                entity: "model",
                id: trimmed,
            });
        }
        trimmed
    };
    entry.id = desired_id.clone();

    if record_undo {
        let label = undo_label
            .as_deref()
            .unwrap_or("Replace Primary Part Model");
        history.record_before_edit(label, None, doc);
    }

    let retired_part_ids: HashSet<String> = doc
        .models
        .iter()
        .filter(|m| m.role.is_part())
        .map(|m| m.id.clone())
        .collect();

    doc.models.retain(|m| m.role.is_fixture());
    doc.models.insert(0, entry);

    if !retired_part_ids.is_empty() {
        for setup in &mut doc.setups {
            setup
                .part_placements
                .retain(|p| !retired_part_ids.contains(&p.model_id));
            setup
                .part_patterns
                .retain(|pat| !retired_part_ids.contains(&pat.source().model_id));
            setup.target_bodies.clear();
        }
    }

    let (invalidated_setup_ids, invalidated_op_ids) = mark_all_setups_and_carryover_dirty(doc);

    Ok(CommandOutcome::PrimaryPartModelReplaced {
        model_id: desired_id,
        model_count: doc.models.len(),
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_remove_model(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    model_id: String,
) -> Result<CommandOutcome, CommandError> {
    let trimmed_id = validate_trimmed_id(&model_id, "model")?;
    let Some(idx) = doc.models.iter().position(|m| m.id == trimmed_id) else {
        return Err(CommandError::ModelNotFound {
            model_id: trimmed_id,
        });
    };

    let was_primary_part = doc.primary_part_model_index() == Some(idx);
    let was_part = doc.models[idx].role.is_part();

    history.record_before_edit("Remove Model", None, doc);

    doc.models.remove(idx);

    let mut removed_placements = 0usize;
    let mut removed_fixtures = 0usize;
    let mut removed_patterns = 0usize;
    let mut removed_fixture_ids: HashSet<String> = HashSet::new();
    let mut directly_affected_setups: Vec<usize> = Vec::new();

    for (s_idx, setup) in doc.setups.iter_mut().enumerate() {
        let mut setup_touched = was_part;

        let before_pl = setup.part_placements.len();
        setup.part_placements.retain(|p| p.model_id != trimmed_id);
        let pl_delta = before_pl - setup.part_placements.len();
        if pl_delta > 0 {
            removed_placements += pl_delta;
            setup_touched = true;
        }

        let before_fix = setup.fixtures.len();
        setup.fixtures.retain(|f| {
            let matches_removed = matches!(
                &f.kind,
                FixtureKind::ImportedModel { model_id, .. } if model_id == &trimmed_id
            );
            if matches_removed {
                removed_fixture_ids.insert(f.id.clone());
            }
            !matches_removed
        });
        let fix_delta = before_fix - setup.fixtures.len();
        if fix_delta > 0 {
            removed_fixtures += fix_delta;
            setup_touched = true;
        }

        let before_pat = setup.part_patterns.len();
        setup
            .part_patterns
            .retain(|pat| pat.source().model_id != trimmed_id);
        let pat_delta = before_pat - setup.part_patterns.len();
        if pat_delta > 0 {
            removed_patterns += pat_delta;
            setup_touched = true;
        }

        if was_primary_part && !setup.target_bodies.is_empty() {
            setup.target_bodies.clear();
            setup_touched = true;
        }

        if setup_touched {
            directly_affected_setups.push(s_idx);
        }
    }

    // Prune any dangling avoid-fixture references pointing to removed imported-model fixtures.
    let mut extra_affected_ops: Vec<(usize, Vec<usize>)> = Vec::new();
    if !removed_fixture_ids.is_empty() {
        let mut touched_shared_region_ids: HashSet<String> = HashSet::new();
        for region in &mut doc.avoid_regions {
            let before = region.fixture_ids.len();
            region
                .fixture_ids
                .retain(|fid| !removed_fixture_ids.contains(fid));
            if region.fixture_ids.len() < before {
                touched_shared_region_ids.insert(region.id.clone());
            }
        }
        for (s_idx, setup) in doc.setups.iter_mut().enumerate() {
            let mut ops = Vec::new();
            for (o_idx, op) in setup.operations.iter_mut().enumerate() {
                let before = op.avoid.fixture_ids.len();
                op.avoid
                    .fixture_ids
                    .retain(|fid| !removed_fixture_ids.contains(fid));
                let linked_touched = op
                    .avoid
                    .shared_region_ids
                    .iter()
                    .any(|rid| touched_shared_region_ids.contains(rid));
                if op.avoid.fixture_ids.len() < before || linked_touched {
                    ops.push(o_idx);
                }
            }
            if !ops.is_empty() {
                extra_affected_ops.push((s_idx, ops));
            }
        }
    }

    let (mut invalidated_setup_ids, mut invalidated_op_ids) =
        mark_setups_and_carryover_dirty(doc, &directly_affected_setups);
    if !extra_affected_ops.is_empty() {
        let (extra_setups, extra_ops) =
            mark_ops_dirty_with_rest_and_carryover(doc, &extra_affected_ops);
        merge_unique_ids(&mut invalidated_setup_ids, extra_setups);
        merge_unique_ids(&mut invalidated_op_ids, extra_ops);
    }

    Ok(CommandOutcome::ModelRemoved {
        model_id: trimmed_id,
        removed_placements,
        removed_fixtures,
        removed_patterns,
        remaining_models: doc.models.len(),
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_update_model_metadata(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    model_idx: usize,
    role: Option<ModelRole>,
    unit_override: Option<Option<MeshUnitKind>>,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_model_idx(doc, model_idx)?;

    let model_id = doc.models[model_idx].id.clone();
    let old_role = doc.models[model_idx].role;
    let old_unit = doc.models[model_idx].unit_override;
    let new_role = role.unwrap_or(old_role);
    let new_unit = unit_override.unwrap_or(old_unit);

    if new_role == old_role && new_unit == old_unit {
        return Ok(CommandOutcome::ModelMetadataUpdated {
            model_idx,
            model_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.as_deref().unwrap_or("Update Model Metadata");
    history.record_before_edit(label, None, doc);

    doc.models[model_idx].role = new_role;
    doc.models[model_idx].unit_override = new_unit;

    let (invalidated_setup_ids, invalidated_op_ids) = mark_all_setups_and_carryover_dirty(doc);

    Ok(CommandOutcome::ModelMetadataUpdated {
        model_idx,
        model_id,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_transform_model(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    model_idx: usize,
    transform: ModelTransform,
    undo_label: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_model_idx(doc, model_idx)?;
    validate_model_transform(&transform)?;

    let model_id = doc.models[model_idx].id.clone();
    if doc.models[model_idx].transform == transform {
        return Ok(CommandOutcome::ModelTransformed {
            model_idx,
            model_id,
            changed: false,
            invalidated_setup_ids: Vec::new(),
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = undo_label.as_deref().unwrap_or("Transform Model");
    history.record_before_edit(label, None, doc);

    let _ = doc.apply_model_transform(model_idx, transform);
    let (invalidated_setup_ids, invalidated_op_ids) = mark_all_setups_and_carryover_dirty(doc);

    Ok(CommandOutcome::ModelTransformed {
        model_idx,
        model_id,
        changed: true,
        invalidated_setup_ids,
        invalidated_op_ids,
    })
}

/// Propagates in-setup Rest Machining and cross-setup carryover dirtying on `candidate` after
/// associative CAD reload without overwriting any `OperationStatus::NeedsRepick` diagnostics.
fn propagate_reload_dirtying(
    before: &ProjectDocument,
    candidate: &mut ProjectDocument,
    report: &CadReloadReport,
) {
    let mut touched_op_ids: HashSet<&str> = HashSet::new();
    for outcome in &report.operation_outcomes {
        match outcome {
            OperationReloadOutcome::ReboundDirty { op_id, .. }
            | OperationReloadOutcome::NeedsRepick { op_id, .. } => {
                touched_op_ids.insert(op_id.as_str());
            }
            OperationReloadOutcome::SuppressedSkipped { .. } => {}
        }
    }

    let mut dirty_setup_ids: Vec<String> = Vec::new();
    for (s_idx, setup) in candidate.setups.iter_mut().enumerate() {
        let mut dirty_mask = vec![false; setup.operations.len()];
        let mut setup_dirty = before
            .setups
            .get(s_idx)
            .is_some_and(|prev| prev.wcs != setup.wcs || prev.target_bodies != setup.target_bodies);

        for (o_idx, op) in setup.operations.iter().enumerate() {
            if touched_op_ids.contains(op.id.as_str()) {
                dirty_mask[o_idx] = true;
                setup_dirty = true;
            }
        }

        // Propagate downstream Rest Machining invalidation within the setup while preserving
        // any `NeedsRepick` status.
        for o_idx in 0..setup.operations.len() {
            if dirty_mask[o_idx] {
                continue;
            }
            if matches!(
                setup.operations[o_idx].passes.rest_machining.mode,
                RestMachiningMode::FromPrecedingOperations { .. }
            ) {
                let upstream = resolve_upstream_rest_op_indices(setup, o_idx);
                if upstream
                    .iter()
                    .any(|&u| dirty_mask.get(u).copied().unwrap_or(false))
                {
                    if !matches!(
                        setup.operations[o_idx].runtime_status,
                        OperationStatus::NeedsRepick { .. }
                    ) {
                        setup.operations[o_idx].mark_dirty();
                    }
                    dirty_mask[o_idx] = true;
                    setup_dirty = true;
                }
            }
        }

        if setup_dirty {
            dirty_setup_ids.push(setup.id.clone());
        }
    }

    if dirty_setup_ids.is_empty() {
        return;
    }

    let mut changed = true;
    while changed {
        changed = false;
        for setup in &mut candidate.setups {
            if let Some(ref src_id) = setup.carryover_from_setup_id
                && dirty_setup_ids.iter().any(|id| id == src_id)
                && !dirty_setup_ids.iter().any(|id| id == &setup.id)
            {
                dirty_setup_ids.push(setup.id.clone());
                for op in &mut setup.operations {
                    if !matches!(op.runtime_status, OperationStatus::NeedsRepick { .. }) {
                        op.mark_dirty();
                    }
                }
                changed = true;
            }
        }
    }
}

pub(crate) fn handle_reload_model_cad(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: ReloadModelCadArgs,
    ctx: &QueryContext<'_>,
) -> Result<CommandOutcome, CommandError> {
    let ReloadModelCadArgs {
        model_idx,
        new_sha256,
        new_stored_path,
        allow_needs_repick,
        undo_label,
    } = args;

    validate_model_idx(doc, model_idx)?;

    let (Some(new_doc), Some(topo)) = (ctx.primary_cad, ctx.reload_topo) else {
        return Err(CommandError::MissingCadContext {
            command: "ReloadModelCad",
        });
    };

    let mut candidate = doc.clone();
    let report = rebind_project_to_reloaded_cad(
        &mut candidate,
        model_idx,
        new_doc,
        topo,
        &new_sha256,
        new_stored_path,
    );

    if !allow_needs_repick && report.needs_repick_count > 0 {
        return Err(CommandError::ReloadNeedsRepickRejected {
            model_id: report.model_id.clone(),
            needs_repick_count: report.needs_repick_count,
            report: Box::new(report),
        });
    }

    propagate_reload_dirtying(doc, &mut candidate, &report);

    let label = undo_label.as_deref().unwrap_or("Reload CAD Model");
    history.record_before_edit(label, None, doc);

    let model_id = report.model_id.clone();
    *doc = candidate;

    Ok(CommandOutcome::ModelCadReloaded {
        model_idx,
        model_id,
        report,
    })
}
