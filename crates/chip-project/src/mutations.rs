//! Pure UI-agnostic [`ProjectDocument`] mutations, Rest Machining / carryover dirty invalidation,
//! slot reordering, and tool-selection helpers (`chip-project`).
//!
//! Workholding fixture, fixture-plate hardware, and wizard helpers live encapsulated as
//! `pub(crate)` inside `crate::commands::workholding_helpers` behind `ProjectSession::execute_with_context`.

use chip_cam::{
    GeometrySelectionItem, Operation, OperationKind, RestMachiningMode, Setup, WorkOffsetSlot,
};
use chip_sketch::create_default_sketch_entity;
use chip_tools::{CutterGeometry, Tool, ToolId, ToolLibrary};

use crate::{
    cache::resolve_upstream_rest_op_indices,
    document::{ProjectDocument, initial_preset_id_for_material},
};

pub use crate::commands::workholding_helpers::QuickFixturePreset;

/// Captures each `FromPrecedingOperations` Rest Machining operation's current upstream operation IDs
/// prior to an insert/delete/reorder mutation.
pub(crate) fn snapshot_rest_upstream_ids(setup: &Setup) -> Vec<(String, Vec<String>)> {
    setup
        .operations
        .iter()
        .enumerate()
        .filter(|(_, op)| {
            matches!(
                op.passes.rest_machining.mode,
                RestMachiningMode::FromPrecedingOperations { .. }
            )
        })
        .map(|(idx, op)| {
            let upstream_ids = resolve_upstream_rest_op_indices(setup, idx)
                .into_iter()
                .map(|u| setup.operations[u].id.clone())
                .collect();
            (op.id.clone(), upstream_ids)
        })
        .collect()
}

fn collect_changed_rest_indices(
    setup: &Setup,
    before: &[(String, Vec<String>)],
    ignore_idx: Option<usize>,
) -> Vec<usize> {
    let mut changed = Vec::new();
    for idx in 0..setup.operations.len() {
        if ignore_idx == Some(idx) {
            continue;
        }
        if !matches!(
            setup.operations[idx].passes.rest_machining.mode,
            RestMachiningMode::FromPrecedingOperations { .. }
        ) {
            continue;
        }
        let after_ids: Vec<String> = resolve_upstream_rest_op_indices(setup, idx)
            .into_iter()
            .map(|u| setup.operations[u].id.clone())
            .collect();
        let op_id = &setup.operations[idx].id;
        let unchanged = before
            .iter()
            .find(|(id, _)| id == op_id)
            .is_some_and(|(_, prev)| prev == &after_ids);
        if !unchanged {
            changed.push(idx);
        }
    }
    changed
}

/// Marks any `FromPrecedingOperations` Rest Machining operation `Dirty` if its resolved upstream
/// operation list changed compared to `before` (and propagates transitively to downstream Rest
/// dependents), returning the exact ordered list of invalidated operation IDs.
pub(crate) fn invalidate_changed_rest_dependents_returning_ids(
    setup: &mut Setup,
    before: &[(String, Vec<String>)],
    ignore_idx: Option<usize>,
) -> Vec<String> {
    let changed = collect_changed_rest_indices(setup, before, ignore_idx);
    mark_ops_dirty_with_rest_returning_ids(setup, &changed)
}

/// Marks any `FromPrecedingOperations` Rest Machining operation `Dirty` if its resolved upstream
/// operation list changed compared to `before`.
#[allow(dead_code)]
pub(crate) fn invalidate_changed_rest_dependents(
    setup: &mut Setup,
    before: &[(String, Vec<String>)],
) {
    let _ = invalidate_changed_rest_dependents_returning_ids(setup, before, None);
}

/// Marks `changed_op_indices` in `setup` as `Dirty`, plus any downstream
/// `FromPrecedingOperations` Rest Machining operations whose upstream coverage includes them,
/// returning the exact ordered list of operation IDs marked `Dirty`.
pub(crate) fn mark_ops_dirty_with_rest_returning_ids(
    setup: &mut Setup,
    changed_op_indices: &[usize],
) -> Vec<String> {
    if changed_op_indices.is_empty() {
        return Vec::new();
    }
    let mut dirty_mask = vec![false; setup.operations.len()];
    for &idx in changed_op_indices {
        if idx < setup.operations.len() {
            setup.operations[idx].mark_dirty();
            dirty_mask[idx] = true;
        }
    }
    for idx in 0..setup.operations.len() {
        if dirty_mask[idx] {
            continue;
        }
        if matches!(
            setup.operations[idx].passes.rest_machining.mode,
            RestMachiningMode::FromPrecedingOperations { .. }
        ) {
            let upstream = resolve_upstream_rest_op_indices(setup, idx);
            if upstream
                .iter()
                .any(|&u| dirty_mask.get(u).copied().unwrap_or(false))
            {
                setup.operations[idx].mark_dirty();
                dirty_mask[idx] = true;
            }
        }
    }
    setup
        .operations
        .iter()
        .enumerate()
        .filter(|(idx, _)| dirty_mask[*idx])
        .map(|(_, op)| op.id.clone())
        .collect()
}

/// Marks `changed_op_indices` in `setup` as `Dirty`, plus any downstream
/// `FromPrecedingOperations` Rest Machining operations whose upstream coverage includes them.
pub(crate) fn mark_ops_dirty_with_rest(setup: &mut Setup, changed_op_indices: &[usize]) {
    let _ = mark_ops_dirty_with_rest_returning_ids(setup, changed_op_indices);
}

/// Updates `suppressed` on `setup.operations[op_idx]`, snapshots upstream Rest IDs beforehand,
/// runs both changed-upstream and transitive Rest Machining invalidation, and returns the exact
/// ordered list of invalidated operation IDs.
pub(crate) fn set_operation_suppressed_with_report(
    setup: &mut Setup,
    op_idx: usize,
    suppressed: bool,
) -> Option<Vec<String>> {
    if op_idx >= setup.operations.len() {
        return None;
    }
    let before_rest = snapshot_rest_upstream_ids(setup);
    setup.operations[op_idx].suppressed = suppressed;
    let mut dirty_seeds = collect_changed_rest_indices(setup, &before_rest, None);
    dirty_seeds.push(op_idx);
    Some(mark_ops_dirty_with_rest_returning_ids(setup, &dirty_seeds))
}

/// Marks `affected_by_setup` operations `Dirty` together with any downstream
/// `FromPrecedingOperations` Rest Machining operations in the same setup AND all operations in
/// transitive downstream `carryover_from_setup_id` setups, returning deduplicated
/// `(invalidated_setup_ids, invalidated_op_ids)`.
pub(crate) fn mark_ops_dirty_with_rest_and_carryover(
    project: &mut ProjectDocument,
    affected_by_setup: &[(usize, Vec<usize>)],
) -> (Vec<String>, Vec<String>) {
    let mut dirty_setup_ids: Vec<String> = Vec::new();
    let mut dirty_op_ids: Vec<String> = Vec::new();

    for (setup_idx, op_indices) in affected_by_setup {
        if op_indices.is_empty() {
            continue;
        }
        let Some(setup) = project.setups.get_mut(*setup_idx) else {
            continue;
        };
        let setup_dirty_ops = mark_ops_dirty_with_rest_returning_ids(setup, op_indices);
        if !setup_dirty_ops.is_empty() {
            if !dirty_setup_ids.iter().any(|id| id == &setup.id) {
                dirty_setup_ids.push(setup.id.clone());
            }
            for oid in setup_dirty_ops {
                if !dirty_op_ids.iter().any(|id| id == &oid) {
                    dirty_op_ids.push(oid);
                }
            }
        }
    }

    if dirty_setup_ids.is_empty() {
        return (dirty_setup_ids, dirty_op_ids);
    }

    // Propagate transitively to downstream setups carrying over in-process stock from any dirty setup.
    let mut changed = true;
    while changed {
        changed = false;
        for setup in &mut project.setups {
            if let Some(ref src_id) = setup.carryover_from_setup_id
                && dirty_setup_ids.iter().any(|id| id == src_id)
                && !dirty_setup_ids.iter().any(|id| id == &setup.id)
            {
                dirty_setup_ids.push(setup.id.clone());
                for op in &mut setup.operations {
                    op.mark_dirty();
                    if !dirty_op_ids.iter().any(|id| id == &op.id) {
                        dirty_op_ids.push(op.id.clone());
                    }
                }
                changed = true;
            }
        }
    }

    (dirty_setup_ids, dirty_op_ids)
}

fn selection_references_sketch(sel: &GeometrySelectionItem, sketch_id: &str) -> bool {
    match sel {
        GeometrySelectionItem::SketchRegion { sketch_id: id, .. }
        | GeometrySelectionItem::SketchEntity { sketch_id: id, .. }
        | GeometrySelectionItem::SketchLayerAll { sketch_id: id, .. } => id == sketch_id,
        _ => false,
    }
}

/// Marks every operation across all Setups referencing `sketch_id` (via primary selections,
/// local avoid selections, or linked shared keep-out regions), plus downstream Rest Machining
/// operations and transitive carryover-dependent setups `Dirty`, returning
/// `(invalidated_setup_ids, invalidated_op_ids)`.
pub(crate) fn mark_sketch_dependent_ops_dirty_with_carryover(
    project: &mut ProjectDocument,
    sketch_id: &str,
) -> (Vec<String>, Vec<String>) {
    let sketch_region_ids: Vec<String> = project
        .avoid_regions
        .iter()
        .filter(|r| {
            r.selections
                .iter()
                .any(|s| selection_references_sketch(s, sketch_id))
        })
        .map(|r| r.id.clone())
        .collect();

    let mut affected_by_setup: Vec<(usize, Vec<usize>)> = Vec::new();
    for (setup_idx, setup) in project.setups.iter().enumerate() {
        let affected: Vec<usize> = setup
            .operations
            .iter()
            .enumerate()
            .filter(|(_, op)| {
                op.selections
                    .iter()
                    .any(|s| selection_references_sketch(s, sketch_id))
                    || op
                        .avoid
                        .selections
                        .iter()
                        .any(|s| selection_references_sketch(s, sketch_id))
                    || op
                        .avoid
                        .shared_region_ids
                        .iter()
                        .any(|rid| sketch_region_ids.iter().any(|sr| sr == rid))
            })
            .map(|(idx, _)| idx)
            .collect();
        if !affected.is_empty() {
            affected_by_setup.push((setup_idx, affected));
        }
    }

    mark_ops_dirty_with_rest_and_carryover(project, &affected_by_setup)
}

/// Marks every operation across all Setups referencing `sketch_id` (plus downstream Rest ops) `Dirty`.
#[allow(dead_code)]
pub(crate) fn mark_sketch_dependent_ops_dirty(project: &mut ProjectDocument, sketch_id: &str) {
    let _ = mark_sketch_dependent_ops_dirty_with_carryover(project, sketch_id);
}

/// Remaps an existing item index `idx` after moving `from_idx` to `dst_idx` within a slice.
pub const fn remap_index_after_slot_move(idx: usize, from_idx: usize, dst_idx: usize) -> usize {
    if idx == from_idx {
        dst_idx
    } else if from_idx < dst_idx && idx > from_idx && idx <= dst_idx {
        idx - 1
    } else if dst_idx < from_idx && idx >= dst_idx && idx < from_idx {
        idx + 1
    } else {
        idx
    }
}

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

/// Moves `setup.operations[from_idx]` to insertion slot `to_slot` (`0..=operations.len()`),
/// returning `(new_idx, invalidated_op_ids)` if its position actually changed, and marking any
/// affected `FromPrecedingOperations` Rest Machining dependents `Dirty`.
pub(crate) fn move_operation_to_slot(
    setup: &mut Setup,
    from_idx: usize,
    to_slot: usize,
) -> Option<(usize, Vec<String>)> {
    let dst_idx = resolve_target_index(setup.operations.len(), from_idx, to_slot)?;
    let before_rest = snapshot_rest_upstream_ids(setup);
    let moved = setup.operations.remove(from_idx);
    setup.operations.insert(dst_idx, moved);
    let invalidated = invalidate_changed_rest_dependents_returning_ids(setup, &before_rest, None);
    Some((dst_idx, invalidated))
}

/// Moves `project.setups[from_idx]` to insertion slot `to_slot` (`0..=setups.len()`), returning
/// `(dst_idx, invalidated_setup_ids)` for setups whose carryover upstream ordering changed.
pub(crate) fn move_setup_to_slot_in_project(
    project: &mut ProjectDocument,
    from_idx: usize,
    to_slot: usize,
) -> Option<(usize, Vec<String>)> {
    let dst_idx = resolve_target_index(project.setups.len(), from_idx, to_slot)?;
    let before_carryover: Vec<(String, Vec<String>)> = project
        .setups
        .iter()
        .enumerate()
        .filter(|(_, s)| s.carryover_from_setup_id.is_some())
        .map(|(idx, s)| {
            let upstream = project.setups[..idx].iter().map(|u| u.id.clone()).collect();
            (s.id.clone(), upstream)
        })
        .collect();

    let moved = project.setups.remove(from_idx);
    project.setups.insert(dst_idx, moved);

    let setup_ids: Vec<String> = project.setups.iter().map(|s| s.id.clone()).collect();
    let mut invalidated_setup_ids = Vec::new();
    for (idx, setup) in project.setups.iter_mut().enumerate() {
        if setup.carryover_from_setup_id.is_none() {
            continue;
        }
        let after_upstream: Vec<String> = setup_ids[..idx].to_vec();
        let unchanged = before_carryover
            .iter()
            .find(|(id, _)| id == &setup.id)
            .is_some_and(|(_, prev)| prev == &after_upstream);
        if !unchanged {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
            invalidated_setup_ids.push(setup.id.clone());
        }
    }

    Some((dst_idx, invalidated_setup_ids))
}

/// Moves `project.sketches[from_idx]` to insertion slot `to_slot` (`0..=sketches.len()`).
pub(crate) fn move_sketch_to_slot_in_project(
    project: &mut ProjectDocument,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let dst_idx = resolve_target_index(project.sketches.len(), from_idx, to_slot)?;
    let moved = project.sketches.remove(from_idx);
    project.sketches.insert(dst_idx, moved);
    Some(dst_idx)
}

/// Moves `project.sketches[sketch_idx].entities[from_idx]` to insertion slot `to_slot`,
/// rebuilding sketch regions and dirtying dependent ops.
#[allow(dead_code)]
pub(crate) fn move_sketch_entity_to_slot_in_project(
    project: &mut ProjectDocument,
    sketch_idx: usize,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let sk = project.sketches.get_mut(sketch_idx)?;
    let dst_idx = resolve_target_index(sk.entities.len(), from_idx, to_slot)?;
    let moved = sk.entities.remove(from_idx);
    sk.entities.insert(dst_idx, moved);
    sk.rebuild_regions(None);
    let sk_id = sk.id.clone();
    mark_sketch_dependent_ops_dirty(project, &sk_id);
    Some(dst_idx)
}

/// Duplicates `setup.operations[op_idx]` immediately below `op_idx`, returning
/// `(new_idx, invalidated_op_ids)` for downstream Rest Machining dependents.
pub(crate) fn duplicate_operation_in_setup(
    setup: &mut Setup,
    op_idx: usize,
) -> Option<(usize, Vec<String>)> {
    if op_idx >= setup.operations.len() {
        return None;
    }
    let before_rest = snapshot_rest_upstream_ids(setup);
    let mut dup = setup.operations[op_idx].clone();
    let mut n = setup.operations.len() + 1;
    let base_id = dup.id.clone();
    dup.id = loop {
        let cand = format!("{base_id}_copy_{n}");
        if !setup.operations.iter().any(|o| o.id == cand) {
            break cand;
        }
        n += 1;
    };
    dup.name = format!("{} (Copy)", dup.name);
    dup.mark_dirty();
    let new_idx = op_idx + 1;
    setup.operations.insert(new_idx, dup);
    let mut invalidated =
        invalidate_changed_rest_dependents_returning_ids(setup, &before_rest, Some(new_idx));
    let mut direct_rest_dependents = Vec::new();
    for idx in (new_idx + 1)..setup.operations.len() {
        if matches!(
            setup.operations[idx].passes.rest_machining.mode,
            RestMachiningMode::FromPrecedingOperations { .. }
        ) && resolve_upstream_rest_op_indices(setup, idx).contains(&op_idx)
        {
            direct_rest_dependents.push(idx);
        }
    }
    for id in mark_ops_dirty_with_rest_returning_ids(setup, &direct_rest_dependents) {
        if !invalidated.contains(&id) {
            invalidated.push(id);
        }
    }
    Some((new_idx, invalidated))
}

/// Removes `setup.operations[op_idx]` and returns the ordered list of downstream Rest Machining
/// operation IDs invalidated by the removal.
pub(crate) fn delete_operation_in_setup(setup: &mut Setup, op_idx: usize) -> Option<Vec<String>> {
    if op_idx >= setup.operations.len() {
        return None;
    }
    let before_rest = snapshot_rest_upstream_ids(setup);
    setup.operations.remove(op_idx);
    Some(invalidate_changed_rest_dependents_returning_ids(
        setup,
        &before_rest,
        None,
    ))
}

fn next_unique_op_id(setup: &Setup, setup_idx: usize, suffix: &str) -> String {
    let mut n = setup.operations.len() + 1;
    loop {
        let cand = format!("op_{setup_idx}_{n}_{suffix}");
        if !setup.operations.iter().any(|o| o.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Creates a default [`Operation`] of `kind` inside `project.setups[setup_idx]`, automatically
/// selecting and embedding the first compatible cutter from `project.tools` or `global_tools`.
pub(crate) fn create_default_operation_in_setup(
    project: &mut ProjectDocument,
    global_tools: &ToolLibrary,
    setup_idx: usize,
    kind: OperationKind,
) -> Option<usize> {
    if setup_idx >= project.setups.len() {
        return None;
    }
    let next_op_num = project.setups[setup_idx].operations.len() + 1;
    let op_id = next_unique_op_id(
        &project.setups[setup_idx],
        setup_idx,
        &next_op_num.to_string(),
    );
    let mut op = Operation::new(
        op_id,
        format!("{} {next_op_num}", kind.default_name()),
        kind,
    );
    if let Some(compat) = project
        .tools
        .iter()
        .chain(global_tools.tools.iter())
        .find(|t| kind.is_compatible_with_tool(t))
        .cloned()
    {
        let material = project.effective_workpiece_material();
        project.ensure_tool_embedded(&compat);
        op.preset_id = Some(initial_preset_id_for_material(&compat, &material));
        op.tool_id = Some(compat.id);
    }
    project.setups[setup_idx].operations.push(op);
    Some(project.setups[setup_idx].operations.len() - 1)
}

/// Creates a **2D Adaptive Clearing** operation inside `project.setups[setup_idx]`.
pub(crate) fn create_adaptive_2d_operation_in_setup(
    project: &mut ProjectDocument,
    global_tools: &ToolLibrary,
    setup_idx: usize,
) -> Option<usize> {
    if setup_idx >= project.setups.len() {
        return None;
    }
    let next_op_num = project.setups[setup_idx].operations.len() + 1;
    let op_id = next_unique_op_id(&project.setups[setup_idx], setup_idx, "adaptive");
    let mut op = Operation::new_adaptive_2d(op_id, format!("2D Adaptive {next_op_num}"));
    if let Some(compat) = project
        .tools
        .iter()
        .chain(global_tools.tools.iter())
        .find(|t| OperationKind::Pocket2D.is_compatible_with_tool(t))
        .cloned()
    {
        let material = project.effective_workpiece_material();
        project.ensure_tool_embedded(&compat);
        op.preset_id = Some(initial_preset_id_for_material(&compat, &material));
        op.tool_id = Some(compat.id);
    }
    project.setups[setup_idx].operations.push(op);
    Some(project.setups[setup_idx].operations.len() - 1)
}

/// Allocates a unique Setup ID starting from `base` (`base`, `base_2`, `base_3`, ...).
pub fn next_unique_setup_id_with_base(project: &ProjectDocument, base: &str) -> String {
    if !project.setups.iter().any(|s| s.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !project.setups.iter().any(|s| s.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Allocates a unique numbered Setup ID (`setup_<n>`).
pub(crate) fn next_unique_setup_id(project: &ProjectDocument) -> String {
    let mut n = project.setups.len() + 1;
    loop {
        let cand = format!("setup_{n}");
        if !project.setups.iter().any(|s| s.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Picks the next unused secondary [`WorkOffsetSlot`] (`G55`..=`G59`), falling back to `G55`.
pub fn next_work_offset_slot(project: &ProjectDocument) -> WorkOffsetSlot {
    for slot in [
        WorkOffsetSlot::G55,
        WorkOffsetSlot::G56,
        WorkOffsetSlot::G57,
        WorkOffsetSlot::G58,
        WorkOffsetSlot::G59,
    ] {
        if !project.setups.iter().any(|s| s.wcs_slot == slot) {
            return slot;
        }
    }
    WorkOffsetSlot::G55
}

/// Scans `[G54, G55, G56, G57, G58, G59]` in order and returns the first [`WorkOffsetSlot`]
/// not used by any existing setup in `project`, falling back to [`WorkOffsetSlot::G59`] when all
/// six standard slots are already occupied.
pub(crate) fn next_unused_work_offset_slot(project: &ProjectDocument) -> WorkOffsetSlot {
    for slot in [
        WorkOffsetSlot::G54,
        WorkOffsetSlot::G55,
        WorkOffsetSlot::G56,
        WorkOffsetSlot::G57,
        WorkOffsetSlot::G58,
        WorkOffsetSlot::G59,
    ] {
        if !project.setups.iter().any(|s| s.wcs_slot == slot) {
            return slot;
        }
    }
    WorkOffsetSlot::G59
}

/// Appends a new default clamping [`Setup`] to `project` using the first unused `G54..=G59`
/// work offset slot and returns `(new_idx, setup_number)`.
pub(crate) fn add_setup_in_project(project: &mut ProjectDocument) -> (usize, usize) {
    let next_n = project.setups.len() + 1;
    let slot = next_unused_work_offset_slot(project);
    let id = next_unique_setup_id(project);
    project.setups.push(Setup::new(
        id,
        format!("Setup {next_n} - Op {next_n}"),
        slot,
    ));
    (project.setups.len() - 1, next_n)
}

/// Duplicates `project.setups[setup_idx]` immediately below it with a unique ID, the first unused
/// `G54..=G59` work offset slot, and all cloned operations marked `Dirty`.
pub(crate) fn duplicate_setup_in_project(
    project: &mut ProjectDocument,
    setup_idx: usize,
) -> Option<usize> {
    let mut copy = project.setups.get(setup_idx)?.clone();
    copy.id = next_unique_setup_id(project);
    copy.name = format!("{} (Copy)", copy.name);
    copy.wcs_slot = next_unused_work_offset_slot(project);
    for op in &mut copy.operations {
        op.mark_dirty();
    }
    let dst = setup_idx + 1;
    project.setups.insert(dst, copy);
    Some(dst)
}

/// Metadata returned by [`remove_setup_in_project`] after removing a setup and cleaning up
/// downstream stock carryover references.
pub(crate) struct RemovedSetupInfo {
    pub removed_id: String,
    pub removed_name: String,
    pub cleared_carryover_setup_ids: Vec<String>,
    pub remaining_setups: usize,
}

/// Removes `project.setups[setup_idx]`, clears any downstream `carryover_from_setup_id`
/// references pointing to the removed setup, and marks all operations in affected setups `Dirty`.
/// Returns `None` if `setup_idx` is out of range or `project.setups.len() <= 1`.
pub(crate) fn remove_setup_in_project(
    project: &mut ProjectDocument,
    setup_idx: usize,
) -> Option<RemovedSetupInfo> {
    if project.setups.len() <= 1 || setup_idx >= project.setups.len() {
        return None;
    }
    let removed = project.setups.remove(setup_idx);
    let mut cleared_carryover_setup_ids = Vec::new();
    for setup in &mut project.setups {
        if setup.carryover_from_setup_id.as_deref() == Some(removed.id.as_str()) {
            setup.carryover_from_setup_id = None;
            for op in &mut setup.operations {
                op.mark_dirty();
            }
            cleared_carryover_setup_ids.push(setup.id.clone());
        }
    }
    Some(RemovedSetupInfo {
        removed_id: removed.id,
        removed_name: removed.name,
        cleared_carryover_setup_ids,
        remaining_setups: project.setups.len(),
    })
}

/// Duplicates `project.sketches[sketch_idx]` immediately below it with a unique ID.
#[allow(dead_code)]
pub(crate) fn duplicate_sketch_in_project(
    project: &mut ProjectDocument,
    sketch_idx: usize,
) -> Option<usize> {
    let mut copy = project.sketches.get(sketch_idx)?.clone();
    let mut n = project.sketches.len() + 1;
    copy.id = loop {
        let cand = format!("sketch_{n}");
        if !project.sketches.iter().any(|s| s.id == cand) {
            break cand;
        }
        n += 1;
    };
    copy.name = format!("{} (Copy)", copy.name);
    let dst = sketch_idx + 1;
    project.sketches.insert(dst, copy);
    Some(dst)
}

/// Inserts a preset entity into `project.sketches[sketch_idx]`, rebuilds regions, and dirties ops.
#[allow(dead_code)]
pub(crate) fn add_sketch_entity_preset_in_project(
    project: &mut ProjectDocument,
    sketch_idx: usize,
    spec: u8,
    sub_layer: Option<&str>,
) -> Option<usize> {
    let sk = project.sketches.get_mut(sketch_idx)?;
    let mut n = sk.entities.len() + 1;
    let entry = loop {
        let cand = create_default_sketch_entity(n, spec, sub_layer);
        if !sk.entities.iter().any(|e| e.id == cand.id) {
            break cand;
        }
        n += 1;
    };
    sk.entities.push(entry);
    sk.rebuild_regions(None);
    let sk_id = sk.id.clone();
    let new_idx = sk.entities.len() - 1;
    mark_sketch_dependent_ops_dirty(project, &sk_id);
    Some(new_idx)
}

/// Duplicates `project.sketches[sketch_idx].entities[entity_idx]` directly beneath it.
#[allow(dead_code)]
pub(crate) fn duplicate_sketch_entity_in_sketch(
    project: &mut ProjectDocument,
    sketch_idx: usize,
    entity_idx: usize,
) -> Option<usize> {
    let sk = project.sketches.get_mut(sketch_idx)?;
    let mut copy = sk.entities.get(entity_idx)?.clone();
    let base_id = copy.id.clone();
    let mut n = sk.entities.len() + 1;
    copy.id = loop {
        let cand = format!("{base_id}_copy_{n}");
        if !sk.entities.iter().any(|e| e.id == cand) {
            break cand;
        }
        n += 1;
    };
    copy.name = format!("{} (Copy)", copy.name);
    let dst = entity_idx + 1;
    sk.entities.insert(dst, copy);
    sk.rebuild_regions(None);
    let sk_id = sk.id.clone();
    mark_sketch_dependent_ops_dirty(project, &sk_id);
    Some(dst)
}

/// Selects the best dowel-pin drill or helical-boring endmill for `hole_dia_mm`.
pub fn pick_pin_tool(tools: &[Tool], hole_dia_mm: f64) -> (Option<ToolId>, Option<f64>) {
    if let Some(drill) = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::TwistDrill { diameter_mm, .. }
            if (diameter_mm - hole_dia_mm).abs() <= 0.15
        )
    }) {
        return (
            Some(drill.id.clone()),
            Some(drill.geometry.cutting_diameter_mm()),
        );
    }
    if let Some(em) = tools.iter().find(|t| {
        matches!(
            t.geometry,
            CutterGeometry::FlatEndmill { diameter_mm, .. }
            if diameter_mm < hole_dia_mm - 0.2
        )
    }) {
        return (Some(em.id.clone()), Some(em.geometry.cutting_diameter_mm()));
    }
    if let Some(first) = tools.first() {
        return (
            Some(first.id.clone()),
            Some(first.geometry.cutting_diameter_mm()),
        );
    }
    (None, None)
}

/// Selects the first Flat Endmill (or fallback first tool) for soft-jaw pocket machining.
pub fn pick_flat_endmill_id(tools: &[Tool]) -> Option<ToolId> {
    tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        .or_else(|| tools.first())
        .map(|t| t.id.clone())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::commands::workholding_helpers::{
        add_rotary_module_fixture_in_setup, duplicate_fixture_in_setup,
    };
    use chip_cam::{
        FixtureBody, FixtureKind, RotaryAxisKind, RotaryDriveMode, RotaryFixturePreset,
    };
    use chip_math::ParamLength;

    #[test]
    fn add_rotary_module_fixture_syncs_chuck_diameter_and_length_onto_setup_rotary() {
        let mut proj = ProjectDocument::new("Rotary Sync Test");
        proj.setups[0].rotary.mode = RotaryDriveMode::Simultaneous4Axis;
        proj.setups[0].rotary.axis = RotaryAxisKind::YAxis;
        proj.setups[0].rotary.chuck_end_positive = true;
        proj.setups[0].rotary.chuck_diameter = ParamLength::from_mm(65.0);
        proj.setups[0].rotary.chuck_length = ParamLength::from_mm(30.0);

        let idx = add_rotary_module_fixture_in_setup(
            &mut proj,
            0,
            RotaryFixturePreset::CarveraAir4thAxis,
        )
        .unwrap();

        assert!((proj.setups[0].rotary.chuck_diameter.value_mm - 50.0).abs() < 1e-6);
        assert!((proj.setups[0].rotary.chuck_length.value_mm - 20.0).abs() < 1e-6);
        match &proj.setups[0].fixtures[idx].kind {
            FixtureKind::RotaryModule(spec) => {
                assert_eq!(spec.axis, RotaryAxisKind::YAxis);
                assert!(spec.chuck_end_positive);
                assert!((spec.chuck_diameter.value_mm - 50.0).abs() < 1e-6);
                assert!((spec.chuck_length.value_mm - 20.0).abs() < 1e-6);
                assert!((spec.stock_grip_depth.value_mm - 10.0).abs() < 1e-6);
            }
            other => panic!("expected RotaryModule, got {other:?}"),
        }
    }

    #[test]
    fn fixed_box_per_axis_and_rotary_grip_depth_toml_roundtrip_and_compat() {
        use chip_cam::{FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, StockConfig};

        let mut proj = ProjectDocument::new("TOML Compat");
        proj.setups[0].stock = StockConfig::FixedBox {
            width_x: ParamLength::from_mm(80.0),
            depth_y: ParamLength::from_mm(40.0),
            height_z: ParamLength::from_mm(40.0),
            xy_align: FixedBoxXyAlign::PerAxis {
                x: FixedBoxAxisAlign::OffsetFromMin {
                    offset: ParamLength::from_mm(20.0),
                },
                y: FixedBoxAxisAlign::Center,
            },
            z_align: FixedBoxZAlign::CenterZ,
        };
        let f_idx = add_rotary_module_fixture_in_setup(
            &mut proj,
            0,
            RotaryFixturePreset::CarveraAir4thAxis,
        )
        .unwrap();
        if let FixtureKind::RotaryModule(spec) = &mut proj.setups[0].fixtures[f_idx].kind {
            spec.stock_grip_depth = ParamLength::from_mm(11.5);
            spec.chuck_axial_offset = ParamLength::from_mm(-2.0);
            spec.tailstock_axial_offset = ParamLength::from_mm(1.5);
        }

        let toml_text = proj.to_toml_string().unwrap();
        let reloaded = ProjectDocument::from_toml_str(&toml_text).unwrap();
        assert_eq!(reloaded.setups[0].stock, proj.setups[0].stock);
        assert_eq!(reloaded.setups[0].fixtures, proj.setups[0].fixtures);

        let crank_path = std::path::Path::new(
            "/workspace/models/CrankShaft/CrankShaft3-with-fixtures.chip.toml",
        );
        if crank_path.exists() {
            let legacy = ProjectDocument::load_from_path(crank_path).unwrap();
            let rot_fix = legacy.setups[0]
                .fixtures
                .iter()
                .find_map(|f| match &f.kind {
                    FixtureKind::RotaryModule(spec) => Some(spec),
                    _ => None,
                })
                .expect("CrankShaft3 fixture should deserialize as RotaryModule");
            assert!((rot_fix.stock_grip_depth.value_mm - 10.0).abs() < 1e-6);
            assert!((rot_fix.chuck_axial_offset.value_mm).abs() < 1e-6);
            assert!((rot_fix.tailstock_axial_offset.value_mm).abs() < 1e-6);
        }
    }

    #[test]
    fn duplicate_fixture_in_setup_matches_gui_offset_for_yawed_setup_block_123() {
        let mut proj = ProjectDocument::new("Duplicate 123 Parity");
        let mut orig = FixtureBody::default_setup_block_123("b123_1", "1-2-3 Block");
        if let FixtureKind::SetupBlock123(spec) = &mut orig.kind {
            spec.yaw_deg = 30.0;
            spec.anchor_xy = [ParamLength::from_mm(5.0), ParamLength::from_mm(-4.0)];
        }
        proj.setups[0].fixtures.push(orig.clone());

        let dst_idx = duplicate_fixture_in_setup(&mut proj, 0, 0).expect("duplicate succeeds");
        assert_eq!(dst_idx, 1);
        assert_eq!(proj.setups[0].fixtures.len(), 2);

        let mut gui_copy = orig;
        gui_copy.offset_for_duplicate();

        match (
            &proj.setups[0].fixtures[1].kind,
            &gui_copy.kind,
            &proj.setups[0].fixtures[0].kind,
        ) {
            (
                FixtureKind::SetupBlock123(mut_spec),
                FixtureKind::SetupBlock123(gui_spec),
                FixtureKind::SetupBlock123(orig_spec),
            ) => {
                assert!(
                    (mut_spec.anchor_xy[0].value_mm - gui_spec.anchor_xy[0].value_mm).abs() < 1e-9,
                    "mutations duplicate X ({}) != GUI offset_for_duplicate X ({})",
                    mut_spec.anchor_xy[0].value_mm,
                    gui_spec.anchor_xy[0].value_mm
                );
                assert!(
                    (mut_spec.anchor_xy[1].value_mm - gui_spec.anchor_xy[1].value_mm).abs() < 1e-9
                );
                let [dx, dy, _] = orig_spec.block_dimensions_mm();
                let (s, c) = orig_spec.yaw_deg.to_radians().sin_cos();
                let expected_shift = dx * c.abs() + dy * s.abs() + 10.0;
                assert!(
                    (mut_spec.anchor_xy[0].value_mm
                        - orig_spec.anchor_xy[0].value_mm
                        - expected_shift)
                        .abs()
                        < 1e-6
                );
            }
            _ => panic!("expected SetupBlock123 fixtures"),
        }
    }
}
