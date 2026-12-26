//! D3 Keep-Out / Shared Avoid Region command handlers (`AddSharedKeepOut`, `UpdateSharedKeepOut`,
//! `RemoveSharedKeepOut`, `ReorderSharedKeepOut`, `SetOperationKeepOutLink`,
//! `SetSetupKeepOutForAllOps`, `PromoteLocalKeepOutToShared`, `DetachSharedKeepOutToLocal`) and
//! absorbed keep-out helpers (kept `pub` through Wave 2 and locked to `pub(crate)` in `p55-m5`).

use chip_cam::{DEFAULT_AVOID_CLEARANCE_MM, GeometrySelectionItem, SharedAvoidRegion};
use chip_math::ParamLength;

use crate::{
    commands::{
        CommandError, CommandOutcome, validate_finite, validate_op_idx, validate_optional_id,
        validate_optional_name, validate_setup_idx, validate_slot,
    },
    document::ProjectDocument,
    history::UndoHistory,
    mutations::{mark_ops_dirty_with_rest, mark_ops_dirty_with_rest_returning_ids},
};

// ── Absorbed Keep-Out Helpers (locked to `pub(crate)` in `p55-m5`) ─────────────────────────────

fn resolve_target_index(len: usize, from_idx: usize, to_slot: usize) -> Option<usize> {
    if from_idx >= len || to_slot > len || to_slot == from_idx || to_slot == from_idx + 1 {
        return None;
    }
    Some(if to_slot > from_idx {
        to_slot - 1
    } else {
        to_slot
    })
}

/// Marks every operation across all Setups referencing `shared_id` (plus downstream Rest ops)
/// `Dirty`, returning the deduplicated ordered list of invalidated operation IDs.
pub(crate) fn mark_shared_avoid_dependents_dirty_returning_ids(
    project: &mut ProjectDocument,
    shared_id: &str,
) -> Vec<String> {
    let mut invalidated = Vec::new();
    for setup in &mut project.setups {
        let affected: Vec<usize> = setup
            .operations
            .iter()
            .enumerate()
            .filter(|(_, op)| {
                op.avoid
                    .shared_region_ids
                    .iter()
                    .any(|rid| rid == shared_id)
            })
            .map(|(idx, _)| idx)
            .collect();
        for id in mark_ops_dirty_with_rest_returning_ids(setup, &affected) {
            if !invalidated.contains(&id) {
                invalidated.push(id);
            }
        }
    }
    invalidated
}

/// Marks every operation across all Setups referencing `shared_id` (plus downstream Rest ops) `Dirty`.
#[allow(dead_code)]
pub(crate) fn mark_shared_avoid_dependents_dirty(project: &mut ProjectDocument, shared_id: &str) {
    let _ = mark_shared_avoid_dependents_dirty_returning_ids(project, shared_id);
}

/// Moves `project.avoid_regions[from_idx]` to insertion slot `to_slot`.
pub(crate) fn move_avoid_region_to_slot_in_project(
    project: &mut ProjectDocument,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let dst_idx = resolve_target_index(project.avoid_regions.len(), from_idx, to_slot)?;
    let moved = project.avoid_regions.remove(from_idx);
    project.avoid_regions.insert(dst_idx, moved);
    Some(dst_idx)
}

/// Generates a unique `SharedAvoidRegion` ID and default display name for `project`.
pub(crate) fn next_shared_avoid_id_and_name(
    project: &ProjectDocument,
    base_name: Option<&str>,
) -> (String, String) {
    let mut n = project.avoid_regions.len() + 1;
    let id = loop {
        let cand = format!("avoid_{n}");
        if !project.avoid_regions.iter().any(|r| r.id == cand) {
            break cand;
        }
        n += 1;
    };
    let name = match base_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => custom.to_string(),
        None => {
            let mut k = project.avoid_regions.len() + 1;
            loop {
                let cand = format!("Keep-Out {k}");
                if !project.avoid_regions.iter().any(|r| r.name == cand) {
                    break cand;
                }
                k += 1;
            }
        }
    };
    (id, name)
}

/// Promotes `project.setups[setup_idx].operations[op_idx]`'s local `avoid.selections` and
/// `avoid.fixture_ids` into a new named [`SharedAvoidRegion`], clears those promoted local fields,
/// and links the operation to the new shared ID in one atomic Undo step.
#[allow(dead_code)]
pub(crate) fn promote_local_avoid_to_shared(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    requested_name: Option<&str>,
) -> Option<String> {
    let op = project
        .setups
        .get(setup_idx)
        .and_then(|s| s.operations.get(op_idx))?;
    if op.avoid.selections.is_empty() && op.avoid.fixture_ids.is_empty() {
        return None;
    }
    history.record_before_edit("Save Local Keep-Out as Shared", None, project);
    let (id, name) = next_shared_avoid_id_and_name(project, requested_name);
    let mut shared = SharedAvoidRegion::new(id.clone(), name);
    {
        let op_mut = &mut project.setups[setup_idx].operations[op_idx];
        shared.selections = std::mem::take(&mut op_mut.avoid.selections);
        shared.fixture_ids = std::mem::take(&mut op_mut.avoid.fixture_ids);
        if !op_mut.avoid.shared_region_ids.contains(&id) {
            op_mut.avoid.shared_region_ids.push(id.clone());
        }
    }
    project.avoid_regions.push(shared);
    mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
    Some(id)
}

/// Creates a new empty [`SharedAvoidRegion`], links it to `(setup_idx, op_idx)`, and records Undo.
#[allow(dead_code)]
pub(crate) fn create_and_link_shared_avoid(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    requested_name: Option<&str>,
) -> Option<String> {
    if setup_idx >= project.setups.len() || op_idx >= project.setups[setup_idx].operations.len() {
        return None;
    }
    history.record_before_edit("New Shared Keep-Out Region", None, project);
    let (id, name) = next_shared_avoid_id_and_name(project, requested_name);
    project
        .avoid_regions
        .push(SharedAvoidRegion::new(id.clone(), name));
    project.setups[setup_idx].operations[op_idx]
        .avoid
        .shared_region_ids
        .push(id.clone());
    mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
    Some(id)
}

/// Copies a linked [`SharedAvoidRegion`]'s selections & fixture IDs into `op.avoid` and unlinks `shared_id`
/// in one atomic Undo step.
#[allow(dead_code)]
pub(crate) fn detach_shared_avoid_to_local(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    shared_id: &str,
) -> bool {
    let Some(shared_clone) = project.avoid_region(shared_id).cloned() else {
        return false;
    };
    if setup_idx >= project.setups.len() || op_idx >= project.setups[setup_idx].operations.len() {
        return false;
    }
    history.record_before_edit("Detach Shared Keep-Out to Local", None, project);
    let op_mut = &mut project.setups[setup_idx].operations[op_idx];
    for sel in shared_clone.selections {
        if !op_mut.avoid.selections.contains(&sel) {
            op_mut.avoid.selections.push(sel);
        }
    }
    for fid in shared_clone.fixture_ids {
        if !op_mut.avoid.fixture_ids.contains(&fid) {
            op_mut.avoid.fixture_ids.push(fid);
        }
    }
    op_mut.avoid.shared_region_ids.retain(|id| id != shared_id);
    mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[op_idx]);
    true
}

/// Toggles whether `project.setups[setup_idx].operations[target_op_idx]` links `shared_id`,
/// pushing an atomic Undo snapshot and marking affected + downstream Rest operations `Dirty`.
#[allow(dead_code)]
pub(crate) fn toggle_shared_avoid_link(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    target_op_idx: usize,
    shared_id: &str,
) -> bool {
    if setup_idx >= project.setups.len()
        || target_op_idx >= project.setups[setup_idx].operations.len()
    {
        return false;
    }
    let currently_linked = project.setups[setup_idx].operations[target_op_idx]
        .avoid
        .shared_region_ids
        .iter()
        .any(|id| id == shared_id);
    let label = if currently_linked {
        "Unlink Shared Keep-Out Region"
    } else {
        "Link Shared Keep-Out Region"
    };
    history.record_before_edit(label, None, project);
    let op_mut = &mut project.setups[setup_idx].operations[target_op_idx];
    if currently_linked {
        op_mut.avoid.shared_region_ids.retain(|id| id != shared_id);
    } else {
        op_mut.avoid.shared_region_ids.push(shared_id.to_string());
    }
    mark_ops_dirty_with_rest(&mut project.setups[setup_idx], &[target_op_idx]);
    true
}

/// Links or unlinks `shared_id` across every operation in `project.setups[setup_idx]`.
#[allow(dead_code)]
pub(crate) fn set_shared_avoid_for_all_setup_ops(
    project: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    shared_id: &str,
    link: bool,
) -> bool {
    let Some(setup) = project.setups.get(setup_idx) else {
        return false;
    };
    let changed_indices: Vec<usize> = setup
        .operations
        .iter()
        .enumerate()
        .filter(|(_, op)| {
            let has = op.avoid.shared_region_ids.iter().any(|id| id == shared_id);
            has != link
        })
        .map(|(idx, _)| idx)
        .collect();
    if changed_indices.is_empty() {
        return false;
    }
    let label = if link {
        "Apply Shared Keep-Out to Setup Operations"
    } else {
        "Remove Shared Keep-Out from Setup Operations"
    };
    history.record_before_edit(label, None, project);
    let setup_mut = &mut project.setups[setup_idx];
    for &idx in &changed_indices {
        if link {
            setup_mut.operations[idx]
                .avoid
                .shared_region_ids
                .push(shared_id.to_string());
        } else {
            setup_mut.operations[idx]
                .avoid
                .shared_region_ids
                .retain(|id| id != shared_id);
        }
    }
    mark_ops_dirty_with_rest(setup_mut, &changed_indices);
    true
}

// ── Command Handlers ───────────────────────────────────────────────────────────────────────────

pub(crate) struct AddKeepOutArgs {
    pub id: Option<String>,
    pub name: Option<String>,
    pub selections: Vec<GeometrySelectionItem>,
    pub fixture_ids: Vec<String>,
    pub radial_clearance: Option<ParamLength>,
    pub axial_clearance: Option<ParamLength>,
    pub suppressed: bool,
    pub insert_at: Option<usize>,
    pub link_to_op: Option<(usize, usize)>,
}

pub(crate) struct UpdateKeepOutArgs {
    pub region_id: String,
    pub name: Option<String>,
    pub selections: Option<Vec<GeometrySelectionItem>>,
    pub fixture_ids: Option<Vec<String>>,
    pub radial_clearance: Option<Option<ParamLength>>,
    pub axial_clearance: Option<Option<ParamLength>>,
    pub suppressed: Option<bool>,
}

fn validate_optional_clearance(
    clearance: Option<&ParamLength>,
    field: &'static str,
) -> Result<(), CommandError> {
    if let Some(c) = clearance {
        validate_finite(c.value_mm, field)?;
        if c.value_mm < 0.0 {
            return Err(CommandError::NegativeClearance { field });
        }
    }
    Ok(())
}

pub(crate) fn handle_add_shared_keepout(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: AddKeepOutArgs,
) -> Result<CommandOutcome, CommandError> {
    let explicit_id = validate_optional_id(args.id, "keep-out region")?;
    if let Some(ref rid) = explicit_id
        && doc.avoid_regions.iter().any(|r| r.id == *rid)
    {
        return Err(CommandError::DuplicateId {
            entity: "keep-out region",
            id: rid.clone(),
        });
    }
    let explicit_name = validate_optional_name(args.name, "keep-out region")?;
    validate_optional_clearance(args.radial_clearance.as_ref(), "radial_clearance")?;
    validate_optional_clearance(args.axial_clearance.as_ref(), "axial_clearance")?;
    if let Some(slot) = args.insert_at {
        validate_slot(slot, doc.avoid_regions.len())?;
    }
    if let Some((setup_idx, op_idx)) = args.link_to_op {
        validate_op_idx(doc, setup_idx, op_idx)?;
    }

    let (auto_id, auto_name) = next_shared_avoid_id_and_name(doc, explicit_name.as_deref());
    let region_id = explicit_id.unwrap_or(auto_id);
    let region_name = explicit_name.unwrap_or(auto_name);
    let region_idx = args.insert_at.unwrap_or(doc.avoid_regions.len());

    history.record_before_edit("Add Shared Keep-Out Region", None, doc);
    doc.avoid_regions.insert(
        region_idx,
        SharedAvoidRegion {
            id: region_id.clone(),
            name: region_name.clone(),
            selections: args.selections,
            fixture_ids: args.fixture_ids,
            radial_clearance: args.radial_clearance,
            axial_clearance: args.axial_clearance,
            suppressed: args.suppressed,
        },
    );

    let (linked_op_id, invalidated_op_ids) = if let Some((setup_idx, op_idx)) = args.link_to_op {
        let op = &mut doc.setups[setup_idx].operations[op_idx];
        if !op.avoid.shared_region_ids.contains(&region_id) {
            op.avoid.shared_region_ids.push(region_id.clone());
        }
        let op_id = op.id.clone();
        let inv = mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);
        (Some(op_id), inv)
    } else {
        (None, Vec::new())
    };

    Ok(CommandOutcome::SharedKeepOutAdded {
        region_idx,
        region_id,
        name: region_name,
        linked_op_id,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_update_shared_keepout(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    args: UpdateKeepOutArgs,
) -> Result<CommandOutcome, CommandError> {
    let region_idx = doc
        .avoid_regions
        .iter()
        .position(|r| r.id == args.region_id)
        .ok_or_else(|| CommandError::KeepOutNotFound {
            region_id: args.region_id.clone(),
        })?;
    let new_name = validate_optional_name(args.name, "keep-out region")?;
    if let Some(ref opt_r) = args.radial_clearance {
        validate_optional_clearance(opt_r.as_ref(), "radial_clearance")?;
    }
    if let Some(ref opt_a) = args.axial_clearance {
        validate_optional_clearance(opt_a.as_ref(), "axial_clearance")?;
    }

    let cur = &doc.avoid_regions[region_idx];
    let changed = new_name.as_ref().is_some_and(|n| *n != cur.name)
        || args
            .selections
            .as_ref()
            .is_some_and(|s| *s != cur.selections)
        || args
            .fixture_ids
            .as_ref()
            .is_some_and(|f| *f != cur.fixture_ids)
        || args
            .radial_clearance
            .as_ref()
            .is_some_and(|r| *r != cur.radial_clearance)
        || args
            .axial_clearance
            .as_ref()
            .is_some_and(|a| *a != cur.axial_clearance)
        || args.suppressed.is_some_and(|sup| sup != cur.suppressed);

    if !changed {
        return Ok(CommandOutcome::SharedKeepOutUpdated {
            region_id: args.region_id,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    let only_suppressed_changed = new_name.is_none()
        && args.selections.is_none()
        && args.fixture_ids.is_none()
        && args.radial_clearance.is_none()
        && args.axial_clearance.is_none()
        && args.suppressed.is_some();
    let undo_label = if only_suppressed_changed {
        "Toggle Shared Keep-Out Suppress"
    } else {
        "Update Shared Keep-Out Region"
    };
    history.record_before_edit(undo_label, None, doc);
    let region = &mut doc.avoid_regions[region_idx];
    if let Some(n) = new_name {
        region.name = n;
    }
    if let Some(s) = args.selections {
        region.selections = s;
    }
    if let Some(f) = args.fixture_ids {
        region.fixture_ids = f;
    }
    if let Some(r) = args.radial_clearance {
        region.radial_clearance = r;
    }
    if let Some(a) = args.axial_clearance {
        region.axial_clearance = a;
    }
    if let Some(sup) = args.suppressed {
        region.suppressed = sup;
    }

    let invalidated_op_ids = mark_shared_avoid_dependents_dirty_returning_ids(doc, &args.region_id);
    Ok(CommandOutcome::SharedKeepOutUpdated {
        region_id: args.region_id,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_remove_shared_keepout(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    region_id: String,
) -> Result<CommandOutcome, CommandError> {
    let region_idx = doc
        .avoid_regions
        .iter()
        .position(|r| r.id == region_id)
        .ok_or_else(|| CommandError::KeepOutNotFound {
            region_id: region_id.clone(),
        })?;
    let removed_name = doc.avoid_regions[region_idx].name.clone();

    history.record_before_edit("Delete Shared Keep-Out Region", None, doc);
    doc.avoid_regions.remove(region_idx);

    let mut invalidated_op_ids = Vec::new();
    for setup in &mut doc.setups {
        let mut affected = Vec::new();
        for (op_idx, op) in setup.operations.iter_mut().enumerate() {
            let before = op.avoid.shared_region_ids.len();
            op.avoid.shared_region_ids.retain(|id| id != &region_id);
            if op.avoid.shared_region_ids.len() < before {
                affected.push(op_idx);
            }
        }
        for id in mark_ops_dirty_with_rest_returning_ids(setup, &affected) {
            if !invalidated_op_ids.contains(&id) {
                invalidated_op_ids.push(id);
            }
        }
    }

    Ok(CommandOutcome::SharedKeepOutRemoved {
        removed_id: region_id,
        removed_name,
        remaining_regions: doc.avoid_regions.len(),
        invalidated_op_ids,
    })
}

pub(crate) fn handle_reorder_shared_keepout(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    from_idx: usize,
    to_slot: usize,
) -> Result<CommandOutcome, CommandError> {
    let region_count = doc.avoid_regions.len();
    if from_idx >= region_count {
        return Err(CommandError::KeepOutIndexOutOfRange {
            region_idx: from_idx,
            region_count,
        });
    }
    validate_slot(to_slot, region_count)?;
    if to_slot == from_idx || to_slot == from_idx + 1 {
        return Ok(CommandOutcome::SharedKeepOutReordered {
            from_idx,
            to_idx: from_idx,
            changed: false,
        });
    }
    history.record_before_edit("Reorder Shared Keep-Out Region", None, doc);
    let to_idx = move_avoid_region_to_slot_in_project(doc, from_idx, to_slot).ok_or(
        CommandError::SlotOutOfRange {
            slot: to_slot,
            max_slot: region_count,
        },
    )?;
    Ok(CommandOutcome::SharedKeepOutReordered {
        from_idx,
        to_idx,
        changed: true,
    })
}

pub(crate) fn handle_set_operation_keepout_link(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    region_id: String,
    linked: bool,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    if doc.avoid_region(&region_id).is_none() {
        return Err(CommandError::KeepOutNotFound { region_id });
    }
    let op_id = doc.setups[setup_idx].operations[op_idx].id.clone();
    let currently_linked = doc.setups[setup_idx].operations[op_idx]
        .avoid
        .shared_region_ids
        .iter()
        .any(|id| id == &region_id);
    if currently_linked == linked {
        return Ok(CommandOutcome::OperationKeepOutLinkUpdated {
            setup_idx,
            op_idx,
            op_id,
            region_id,
            linked,
            changed: false,
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = if linked {
        "Link Shared Keep-Out Region"
    } else {
        "Unlink Shared Keep-Out Region"
    };
    history.record_before_edit(label, None, doc);
    let op_mut = &mut doc.setups[setup_idx].operations[op_idx];
    if linked {
        op_mut.avoid.shared_region_ids.push(region_id.clone());
    } else {
        op_mut.avoid.shared_region_ids.retain(|id| id != &region_id);
    }
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);
    Ok(CommandOutcome::OperationKeepOutLinkUpdated {
        setup_idx,
        op_idx,
        op_id,
        region_id,
        linked,
        changed: true,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_set_setup_keepout_for_all_ops(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    region_id: Option<String>,
    linked: bool,
    avoid_all_fixtures: Option<bool>,
) -> Result<CommandOutcome, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    if region_id.is_none() && avoid_all_fixtures.is_none() {
        return Err(CommandError::InvalidKeepOutBatch {
            reason: "specify at least one of region_id or avoid_all_fixtures".into(),
        });
    }
    if let Some(ref rid) = region_id
        && doc.avoid_region(rid).is_none()
    {
        return Err(CommandError::KeepOutNotFound {
            region_id: rid.clone(),
        });
    }

    let setup = &doc.setups[setup_idx];
    let setup_id = setup.id.clone();
    let changed_indices: Vec<usize> = setup
        .operations
        .iter()
        .enumerate()
        .filter(|(_, op)| {
            let link_diff = region_id
                .as_ref()
                .is_some_and(|rid| op.avoid.shared_region_ids.iter().any(|id| id == rid) != linked);
            let fixtures_diff =
                avoid_all_fixtures.is_some_and(|flag| op.avoid.avoid_all_fixtures != flag);
            link_diff || fixtures_diff
        })
        .map(|(idx, _)| idx)
        .collect();

    if changed_indices.is_empty() {
        return Ok(CommandOutcome::SetupKeepOutAppliedToAllOps {
            setup_idx,
            setup_id,
            region_id,
            linked,
            avoid_all_fixtures,
            changed_op_count: 0,
            invalidated_op_ids: Vec::new(),
        });
    }

    let label = match (&region_id, linked, avoid_all_fixtures) {
        (Some(_), true, _) => "Apply Shared Keep-Out to Setup Operations",
        (Some(_), false, _) => "Remove Shared Keep-Out from Setup Operations",
        (None, _, Some(true)) => "Enable Avoid All Fixtures for Setup Operations",
        (None, _, Some(false)) => "Disable Avoid All Fixtures for Setup Operations",
        _ => "Update Setup Keep-Out Operations",
    };
    history.record_before_edit(label, None, doc);
    let setup_mut = &mut doc.setups[setup_idx];
    for &idx in &changed_indices {
        let op = &mut setup_mut.operations[idx];
        if let Some(ref rid) = region_id {
            if linked {
                if !op.avoid.shared_region_ids.iter().any(|id| id == rid) {
                    op.avoid.shared_region_ids.push(rid.clone());
                }
            } else {
                op.avoid.shared_region_ids.retain(|id| id != rid);
            }
        }
        if let Some(flag) = avoid_all_fixtures {
            op.avoid.avoid_all_fixtures = flag;
        }
    }
    let changed_op_count = changed_indices.len();
    let invalidated_op_ids = mark_ops_dirty_with_rest_returning_ids(setup_mut, &changed_indices);
    Ok(CommandOutcome::SetupKeepOutAppliedToAllOps {
        setup_idx,
        setup_id,
        region_id,
        linked,
        avoid_all_fixtures,
        changed_op_count,
        invalidated_op_ids,
    })
}

fn is_non_default_clearance(p: &ParamLength) -> bool {
    p.expr.as_deref().is_some_and(|s| !s.trim().is_empty())
        || (p.value_mm - DEFAULT_AVOID_CLEARANCE_MM).abs() > 1e-9
}

pub(crate) fn handle_promote_local_keepout_to_shared(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    name: Option<String>,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let explicit_name = validate_optional_name(name, "keep-out region")?;
    let op = &doc.setups[setup_idx].operations[op_idx];
    if op.avoid.selections.is_empty() && op.avoid.fixture_ids.is_empty() {
        return Err(CommandError::EmptyLocalKeepOut { setup_idx, op_idx });
    }
    let op_id = op.id.clone();
    let (region_id, region_name) = next_shared_avoid_id_and_name(doc, explicit_name.as_deref());

    history.record_before_edit("Save Local Keep-Out as Shared", None, doc);
    let mut shared = SharedAvoidRegion::new(region_id.clone(), region_name.clone());
    {
        let op_mut = &mut doc.setups[setup_idx].operations[op_idx];
        shared.selections = std::mem::take(&mut op_mut.avoid.selections);
        shared.fixture_ids = std::mem::take(&mut op_mut.avoid.fixture_ids);
        if is_non_default_clearance(&op_mut.avoid.radial_clearance) {
            shared.radial_clearance = Some(op_mut.avoid.radial_clearance.clone());
            op_mut.avoid.radial_clearance = ParamLength::from_mm(DEFAULT_AVOID_CLEARANCE_MM);
        }
        if is_non_default_clearance(&op_mut.avoid.axial_clearance) {
            shared.axial_clearance = Some(op_mut.avoid.axial_clearance.clone());
            op_mut.avoid.axial_clearance = ParamLength::from_mm(DEFAULT_AVOID_CLEARANCE_MM);
        }
        if !op_mut.avoid.shared_region_ids.contains(&region_id) {
            op_mut.avoid.shared_region_ids.push(region_id.clone());
        }
    }
    doc.avoid_regions.push(shared);
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);
    Ok(CommandOutcome::LocalKeepOutPromotedToShared {
        setup_idx,
        op_idx,
        op_id,
        region_id,
        name: region_name,
        invalidated_op_ids,
    })
}

pub(crate) fn handle_detach_shared_keepout_to_local(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    setup_idx: usize,
    op_idx: usize,
    region_id: String,
) -> Result<CommandOutcome, CommandError> {
    validate_op_idx(doc, setup_idx, op_idx)?;
    let shared_clone =
        doc.avoid_region(&region_id)
            .cloned()
            .ok_or_else(|| CommandError::KeepOutNotFound {
                region_id: region_id.clone(),
            })?;
    let op = &doc.setups[setup_idx].operations[op_idx];
    if !op.avoid.shared_region_ids.iter().any(|id| id == &region_id) {
        return Err(CommandError::KeepOutNotLinked {
            setup_idx,
            op_idx,
            region_id,
        });
    }
    let op_id = op.id.clone();

    history.record_before_edit("Detach Shared Keep-Out to Local", None, doc);
    let op_mut = &mut doc.setups[setup_idx].operations[op_idx];
    for sel in shared_clone.selections {
        if !op_mut.avoid.selections.contains(&sel) {
            op_mut.avoid.selections.push(sel);
        }
    }
    for fid in shared_clone.fixture_ids {
        if !op_mut.avoid.fixture_ids.contains(&fid) {
            op_mut.avoid.fixture_ids.push(fid);
        }
    }
    if let Some(rc) = shared_clone.radial_clearance {
        op_mut.avoid.radial_clearance = rc;
    }
    if let Some(ac) = shared_clone.axial_clearance {
        op_mut.avoid.axial_clearance = ac;
    }
    op_mut.avoid.shared_region_ids.retain(|id| id != &region_id);
    let invalidated_op_ids =
        mark_ops_dirty_with_rest_returning_ids(&mut doc.setups[setup_idx], &[op_idx]);
    Ok(CommandOutcome::SharedKeepOutDetachedToLocal {
        setup_idx,
        op_idx,
        op_id,
        region_id,
        invalidated_op_ids,
    })
}

#[cfg(test)]
#[path = "keepout_tests.rs"]
mod tests;
