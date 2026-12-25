//! Pure UI-agnostic [`ProjectDocument`] mutations, Rest Machining / carryover dirty invalidation,
//! slot reordering, shared avoid-region promotion/linking, and workholding wizard plan application
//! (`chip-project`).

use chip_cam::{
    Block123Layout, CamError, FixtureBody, FixtureGridHoleKind, FixtureKind, FixturePlateClamp,
    FixturePlatePin, FixturePlatePreset, GeometrySelectionItem, GridCoord, InceptionJawMode,
    Operation, OperationKind, ParallelsSpec, RestMachiningMode, RotaryFixturePreset, Setup,
    SetupBlock123Spec, SharedAvoidRegion, VBlockSpec, VisePreset, WcsOriginMode, WorkOffsetSlot,
    grid_coord_to_xy_mm, hole_kind_at, nearest_grid_coord_of_kind,
};
use chip_math::{DVec2, DVec3};
use chip_sketch::create_default_sketch_entity;
use chip_tools::{CutterGeometry, Tool, ToolId, ToolLibrary};

use crate::{
    cache::resolve_upstream_rest_op_indices,
    document::{ProjectDocument, initial_preset_id_for_material},
    history::UndoHistory,
    wizards::{FixturePlateApplyReport, FixturePlateWorkflowPlan, FlipJigPlan, SoftJawPlan},
};

/// Valid workholding fixture presets insertable into a Setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickFixturePreset {
    ViseJaws,
    VisePreset(VisePreset),
    VBlock,
    ParallelsPair,
    SetupBlock123,
    ToeClamp,
    Spoilboard,
    BoxKeepOut,
    CylinderKeepOut,
    FixturePlate(FixturePlatePreset),
    RotaryModule(RotaryFixturePreset),
}

impl QuickFixturePreset {
    pub const ALL: [Self; 11] = [
        Self::ViseJaws,
        Self::VisePreset(VisePreset::InceptionLowProfile),
        Self::VBlock,
        Self::ParallelsPair,
        Self::SetupBlock123,
        Self::ToeClamp,
        Self::Spoilboard,
        Self::FixturePlate(FixturePlatePreset::SmwMetric20mm),
        Self::RotaryModule(RotaryFixturePreset::CarveraAir4thAxis),
        Self::BoxKeepOut,
        Self::CylinderKeepOut,
    ];

    pub const fn menu_label(self) -> &'static str {
        match self {
            Self::ViseJaws | Self::VisePreset(VisePreset::Generic) => "Vise Jaws",
            Self::VisePreset(VisePreset::InceptionLowProfile) => "Inception Low Profile Vise",
            Self::VBlock => "Precision V-Block",
            Self::ParallelsPair => "Machinist Parallels Pair",
            Self::SetupBlock123 => "1-2-3 Setup Block",
            Self::ToeClamp => "Toe Clamp",
            Self::Spoilboard => "Spoilboard",
            Self::BoxKeepOut => "Box Keep-Out",
            Self::CylinderKeepOut => "Cylinder Keep-Out",
            Self::FixturePlate(FixturePlatePreset::SmwMetric20mm) => "Fixture Plate (SMW 20 mm)",
            Self::FixturePlate(FixturePlatePreset::SmwCarveraAir20mm) => {
                "Fixture Plate (SMW Carvera Air 20 mm)"
            }
            Self::FixturePlate(FixturePlatePreset::SmwImperialHalfInch) => {
                "Fixture Plate (SMW 1/2\")"
            }
            Self::FixturePlate(FixturePlatePreset::SmwImperialOneInch) => "Fixture Plate (SMW 1\")",
            Self::FixturePlate(FixturePlatePreset::SmwMicro10mm) => "Fixture Plate (Micro 10 mm)",
            Self::FixturePlate(FixturePlatePreset::Custom) => "Fixture Plate (Custom)",
            Self::RotaryModule(RotaryFixturePreset::CarveraAir4thAxis) => {
                "Rotary Module (Carvera Air 4th-Axis)"
            }
            Self::RotaryModule(RotaryFixturePreset::MakeraZ14thAxis) => {
                "Rotary Module (Makera Z1 4th-Axis)"
            }
            Self::RotaryModule(RotaryFixturePreset::Custom) => "Rotary Module (Custom)",
        }
    }
}

/// Captures each `FromPrecedingOperations` Rest Machining operation's current upstream operation IDs
/// prior to an insert/delete/reorder mutation.
pub fn snapshot_rest_upstream_ids(setup: &Setup) -> Vec<(String, Vec<String>)> {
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
pub fn invalidate_changed_rest_dependents(setup: &mut Setup, before: &[(String, Vec<String>)]) {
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
pub fn mark_ops_dirty_with_rest(setup: &mut Setup, changed_op_indices: &[usize]) {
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

/// Marks every operation across all Setups referencing `shared_id` (plus downstream Rest ops) `Dirty`.
pub fn mark_shared_avoid_dependents_dirty(project: &mut ProjectDocument, shared_id: &str) {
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
        mark_ops_dirty_with_rest(setup, &affected);
    }
}

/// Marks every operation across all Setups referencing `sketch_id` (plus downstream Rest ops) `Dirty`.
pub fn mark_sketch_dependent_ops_dirty(project: &mut ProjectDocument, sketch_id: &str) {
    for setup in &mut project.setups {
        let affected: Vec<usize> = setup
            .operations
            .iter()
            .enumerate()
            .filter(|(_, op)| {
                op.selections.iter().any(|s| match s {
                    GeometrySelectionItem::SketchRegion { sketch_id: id, .. }
                    | GeometrySelectionItem::SketchEntity { sketch_id: id, .. }
                    | GeometrySelectionItem::SketchLayerAll { sketch_id: id, .. } => {
                        id == sketch_id
                    }
                    _ => false,
                })
            })
            .map(|(idx, _)| idx)
            .collect();
        mark_ops_dirty_with_rest(setup, &affected);
    }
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
/// returning `(new_idx, invalidated_op_ids)` if its position actually changed.
pub(crate) fn move_operation_to_slot_with_report(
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

/// Moves `setup.operations[from_idx]` to insertion slot `to_slot` (`0..=operations.len()`),
/// returning the new operation index if its position actually changed, and marking any affected
/// `FromPrecedingOperations` Rest Machining dependents `Dirty`.
pub fn move_operation_to_slot(setup: &mut Setup, from_idx: usize, to_slot: usize) -> Option<usize> {
    move_operation_to_slot_with_report(setup, from_idx, to_slot).map(|(dst, _)| dst)
}

/// Moves `project.setups[from_idx]` to insertion slot `to_slot` (`0..=setups.len()`), returning
/// `(dst_idx, invalidated_setup_ids)` for setups whose carryover upstream ordering changed.
pub(crate) fn move_setup_to_slot_with_report(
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

/// Moves `project.setups[from_idx]` to insertion slot `to_slot` (`0..=setups.len()`),
/// marking any Setup using `carryover_from_setup_id` `Dirty` if its upstream setup ordering changed.
pub fn move_setup_to_slot_in_project(
    project: &mut ProjectDocument,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    move_setup_to_slot_with_report(project, from_idx, to_slot).map(|(dst, _)| dst)
}

/// Moves `project.sketches[from_idx]` to insertion slot `to_slot` (`0..=sketches.len()`).
pub fn move_sketch_to_slot_in_project(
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
pub fn move_sketch_entity_to_slot_in_project(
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

/// Moves `project.avoid_regions[from_idx]` to insertion slot `to_slot`.
pub fn move_avoid_region_to_slot_in_project(
    project: &mut ProjectDocument,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let dst_idx = resolve_target_index(project.avoid_regions.len(), from_idx, to_slot)?;
    let moved = project.avoid_regions.remove(from_idx);
    project.avoid_regions.insert(dst_idx, moved);
    Some(dst_idx)
}

/// Moves `project.setups[setup_idx].fixtures[from_idx]` to insertion slot `to_slot`.
pub fn move_fixture_to_slot_in_project(
    project: &mut ProjectDocument,
    setup_idx: usize,
    from_idx: usize,
    to_slot: usize,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let dst_idx = resolve_target_index(setup.fixtures.len(), from_idx, to_slot)?;
    let moved = setup.fixtures.remove(from_idx);
    setup.fixtures.insert(dst_idx, moved);
    Some(dst_idx)
}

/// Duplicates `setup.operations[op_idx]` immediately below `op_idx`, returning
/// `(new_idx, invalidated_op_ids)` for downstream Rest Machining dependents.
pub(crate) fn duplicate_operation_in_setup_with_report(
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
    let invalidated =
        invalidate_changed_rest_dependents_returning_ids(setup, &before_rest, Some(new_idx));
    Some((new_idx, invalidated))
}

/// Duplicates `setup.operations[op_idx]` immediately below `op_idx`, returning the new index and
/// propagating Rest Machining dirty invalidation to downstream dependents.
pub fn duplicate_operation_in_setup(setup: &mut Setup, op_idx: usize) -> Option<usize> {
    duplicate_operation_in_setup_with_report(setup, op_idx).map(|(new_idx, _)| new_idx)
}

/// Removes `setup.operations[op_idx]` and returns the ordered list of downstream Rest Machining
/// operation IDs invalidated by the removal.
pub(crate) fn delete_operation_in_setup_with_report(
    setup: &mut Setup,
    op_idx: usize,
) -> Option<Vec<String>> {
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

/// Removes `setup.operations[op_idx]`, propagating Rest Machining dirty invalidation to downstream
/// dependents.
pub fn delete_operation_in_setup(setup: &mut Setup, op_idx: usize) -> bool {
    delete_operation_in_setup_with_report(setup, op_idx).is_some()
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
pub fn create_default_operation_in_setup(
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
pub fn create_adaptive_2d_operation_in_setup(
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
pub fn next_unique_setup_id(project: &ProjectDocument) -> String {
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
pub fn add_setup_in_project(project: &mut ProjectDocument) -> (usize, usize) {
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
pub fn duplicate_setup_in_project(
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
pub fn duplicate_sketch_in_project(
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
pub fn add_sketch_entity_preset_in_project(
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
pub fn duplicate_sketch_entity_in_sketch(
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

fn next_unique_fixture_id(setup: &Setup, prefix: &str) -> String {
    let mut n = setup.fixtures.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !setup.fixtures.iter().any(|f| f.id == cand) {
            return cand;
        }
        n += 1;
    }
}

/// Adds a default workholding fixture of `preset` into `project.setups[setup_idx]` and marks setup ops Dirty.
pub fn add_fixture_preset_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: QuickFixturePreset,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    match preset {
        QuickFixturePreset::VisePreset(vise_preset) if vise_preset != VisePreset::Generic => {
            return Some(insert_vise_preset_in_setup(
                setup,
                vise_preset,
                InceptionJawMode::Serrated,
            ));
        }
        QuickFixturePreset::VBlock => {
            return Some(insert_vblock_fixture_in_setup(setup, VBlockSpec::default()));
        }
        QuickFixturePreset::ParallelsPair => {
            return Some(insert_parallels_fixture_in_setup(
                setup,
                ParallelsSpec::default(),
            ));
        }
        QuickFixturePreset::SetupBlock123 => {
            return Some(insert_block123_fixture_in_setup(
                setup,
                SetupBlock123Spec::default(),
            ));
        }
        _ => {}
    }
    let body = match preset {
        QuickFixturePreset::ViseJaws | QuickFixturePreset::VisePreset(_) => {
            let id = next_unique_fixture_id(setup, "vise");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
                .count()
                + 1;
            FixtureBody::default_vise(id, format!("Machinist Vise {n}"))
        }
        QuickFixturePreset::VBlock
        | QuickFixturePreset::ParallelsPair
        | QuickFixturePreset::SetupBlock123 => {
            unreachable!("catalog workholding presets handled above")
        }
        QuickFixturePreset::ToeClamp => {
            let id = next_unique_fixture_id(setup, "clamp");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::ToeClamp { .. }))
                .count()
                + 1;
            let yaw = ((n - 1) % 4) as f64 * 90.0;
            FixtureBody::default_toe_clamp(id, format!("Toe Clamp {n}"), DVec2::new(40.0, 0.0), yaw)
        }
        QuickFixturePreset::Spoilboard => {
            let id = next_unique_fixture_id(setup, "spoilboard");
            FixtureBody::default_spoilboard(id, "MDF Spoilboard")
        }
        QuickFixturePreset::BoxKeepOut => {
            let id = next_unique_fixture_id(setup, "keepout");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::BoxKeepOut { .. }))
                .count()
                + 1;
            FixtureBody::default_box_keepout(
                id,
                format!("Keep-Out Box {n}"),
                DVec3::new(50.0, 0.0, 0.0),
            )
        }
        QuickFixturePreset::CylinderKeepOut => {
            let id = next_unique_fixture_id(setup, "pin");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::CylinderKeepOut { .. }))
                .count()
                + 1;
            FixtureBody::default_cylinder_keepout(
                id,
                format!("Keep-Out Pin {n}"),
                DVec2::new(-30.0, 30.0),
                -15.0,
                10.0,
            )
        }
        QuickFixturePreset::FixturePlate(plate_preset) => {
            let id = next_unique_fixture_id(setup, "plate");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::FixturePlate { .. }))
                .count()
                + 1;
            let name = if n == 1 {
                plate_preset.short_name().to_string()
            } else {
                format!("{} {n}", plate_preset.short_name())
            };
            FixtureBody::default_fixture_plate(id, name, plate_preset)
        }
        QuickFixturePreset::RotaryModule(rotary_preset) => {
            let id = next_unique_fixture_id(setup, "rotary");
            let n = setup
                .fixtures
                .iter()
                .filter(|f| matches!(f.kind, FixtureKind::RotaryModule(_)))
                .count()
                + 1;
            let name = if n == 1 {
                rotary_preset.short_name().to_string()
            } else {
                format!("{} {n}", rotary_preset.short_name())
            };
            let mut body = FixtureBody::default_rotary_module(id, name, rotary_preset);
            if let FixtureKind::RotaryModule(rot) = &mut body.kind {
                if setup.rotary.is_enabled() {
                    rot.axis = setup.rotary.axis;
                    rot.chuck_end_positive = setup.rotary.chuck_end_positive;
                    rot.center_offset_wcs = setup.rotary.center_offset_wcs.clone();
                }
                setup.rotary.chuck_diameter = rot.chuck_diameter.clone();
                setup.rotary.chuck_length = rot.chuck_length.clone();
            }
            body
        }
    };
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(setup.fixtures.len() - 1)
}

/// Inserts a modular [`FixtureKind::FixturePlate`] from `preset` into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
pub fn add_fixture_plate_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: FixturePlatePreset,
) -> Option<usize> {
    add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::FixturePlate(preset))
}

/// Inserts a built-in 4th-axis [`FixtureKind::RotaryModule`] from `preset` into
/// `project.setups[setup_idx]`, auto-syncing axis, chuck end, and centerline offset from
/// `setup.rotary` when enabled, marking setup operations Dirty, and returning the new fixture index.
pub fn add_rotary_module_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: RotaryFixturePreset,
) -> Option<usize> {
    add_fixture_preset_in_setup(project, setup_idx, QuickFixturePreset::RotaryModule(preset))
}

/// Inserts a [`FixtureKind::ViseJaws`] from `preset` and `jaw_mode` directly into `setup`,
/// allocating a unique ID and display name, marking setup operations Dirty, and returning the new
/// fixture index.
pub fn insert_vise_preset_in_setup(
    setup: &mut Setup,
    preset: VisePreset,
    jaw_mode: InceptionJawMode,
) -> usize {
    let id = next_unique_fixture_id(setup, "vise");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ViseJaws { .. }))
        .count()
        + 1;
    let name = if n == 1 {
        preset.short_name().to_string()
    } else {
        format!("{} {n}", preset.short_name())
    };
    setup
        .fixtures
        .push(FixtureBody::default_vise_preset(id, name, preset, jaw_mode));
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a [`FixtureKind::ViseJaws`] from `preset` and `jaw_mode` into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
pub fn add_vise_preset_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    preset: VisePreset,
    jaw_mode: InceptionJawMode,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_vise_preset_in_setup(setup, preset, jaw_mode))
}

/// Inserts a configured [`FixtureKind::VBlock`] directly into `setup`, allocating a unique ID and
/// display name, marking setup operations Dirty, and returning the new fixture index.
pub fn insert_vblock_fixture_in_setup(setup: &mut Setup, spec: VBlockSpec) -> usize {
    let id = next_unique_fixture_id(setup, "vblock");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::VBlock(_)))
        .count()
        + 1;
    let name = if n == 1 {
        "Precision V-Block".to_string()
    } else {
        format!("Precision V-Block {n}")
    };
    let mut body = FixtureBody::default_vblock(id, name);
    body.kind = FixtureKind::VBlock(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::VBlock`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
pub fn add_vblock_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: VBlockSpec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_vblock_fixture_in_setup(setup, spec))
}

/// Inserts a configured [`FixtureKind::ParallelsPair`] directly into `setup`, allocating a unique
/// ID and display name, marking setup operations Dirty, and returning the new fixture index.
pub fn insert_parallels_fixture_in_setup(setup: &mut Setup, spec: ParallelsSpec) -> usize {
    let id = next_unique_fixture_id(setup, "parallels");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::ParallelsPair(_)))
        .count()
        + 1;
    let name = if n == 1 {
        spec.preset.short_name().to_string()
    } else {
        format!("{} {n}", spec.preset.short_name())
    };
    let mut body = FixtureBody::default_parallels_pair(id, name, spec.preset);
    body.kind = FixtureKind::ParallelsPair(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::ParallelsPair`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
pub fn add_parallels_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: ParallelsSpec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_parallels_fixture_in_setup(setup, spec))
}

/// Inserts a configured [`FixtureKind::SetupBlock123`] directly into `setup`, allocating a unique
/// ID and display name, marking setup operations Dirty, and returning the new fixture index.
pub fn insert_block123_fixture_in_setup(setup: &mut Setup, spec: SetupBlock123Spec) -> usize {
    let id = next_unique_fixture_id(setup, "block123");
    let n = setup
        .fixtures
        .iter()
        .filter(|f| matches!(f.kind, FixtureKind::SetupBlock123(_)))
        .count()
        + 1;
    let base_name = if spec.layout == Block123Layout::RiserPair {
        "1-2-3 Setup Blocks"
    } else {
        "1-2-3 Setup Block"
    };
    let name = if n == 1 {
        base_name.to_string()
    } else {
        format!("{base_name} {n}")
    };
    let mut body = FixtureBody::default_setup_block_123(id, name);
    body.kind = FixtureKind::SetupBlock123(Box::new(spec));
    setup.fixtures.push(body);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    setup.fixtures.len() - 1
}

/// Inserts a configured [`FixtureKind::SetupBlock123`] into `project.setups[setup_idx]`,
/// marking setup operations Dirty and returning the new fixture index.
pub fn add_block123_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    spec: SetupBlock123Spec,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    Some(insert_block123_fixture_in_setup(setup, spec))
}

fn next_unique_plate_hw_id(
    pins: &[FixturePlatePin],
    clamps: &[FixturePlateClamp],
    prefix: &str,
) -> String {
    let mut n = pins.len() + clamps.len() + 1;
    loop {
        let cand = format!("{prefix}_{n}");
        if !pins.iter().any(|p| p.id == cand) && !clamps.iter().any(|c| c.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn snap_plate_coord_if_needed(
    origin_xy: DVec2,
    pitch_mm: f64,
    pattern: chip_cam::FixtureGridPattern,
    plate_size_xy: DVec2,
    hole_dia_mm: f64,
    coord: GridCoord,
    required: FixtureGridHoleKind,
) -> GridCoord {
    let r = 0.5 * hole_dia_mm.max(0.0);
    let bounds_half = DVec2::new(
        (0.5 * plate_size_xy.x - r).max(0.0),
        (0.5 * plate_size_xy.y - r).max(0.0),
    );
    let local_xy = grid_coord_to_xy_mm(DVec2::ZERO, pitch_mm, pattern, coord);
    let in_bounds =
        local_xy.x.abs() <= bounds_half.x + 1e-6 && local_xy.y.abs() <= bounds_half.y + 1e-6;
    if in_bounds && hole_kind_at(pattern, coord).satisfies(required) {
        return coord;
    }
    let xy = origin_xy + local_xy;
    nearest_grid_coord_of_kind(origin_xy, pitch_mm, pattern, xy, required, bounds_half)
        .unwrap_or(coord)
}

/// Adds a grid-snapped [`FixturePlatePin`] to `project.setups[setup_idx].fixtures[fixture_idx]`.
///
/// When `snap_to_nearest_valid` is `true`, snaps `pin.grid` to the nearest in-bounds reamed-dowel
/// (or combined) hole if needed. Enforces single `is_reference_datum` uniqueness per fixture plate
/// and marks setup operations Dirty.
pub fn add_plate_dowel_pin(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    mut pin: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let fixture = setup.fixtures.get_mut(fixture_idx)?;
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        dowel_hole_dia,
        pins,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return None;
    };

    if pin.id.trim().is_empty()
        || pins.iter().any(|p| p.id == pin.id)
        || clamps.iter().any(|c| c.id == pin.id)
    {
        pin.id = next_unique_plate_hw_id(pins, clamps, "pin");
    }
    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        pin.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(pin.diameter.value_mm),
            pin.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }
    if pin.is_reference_datum {
        for existing in pins.iter_mut() {
            existing.is_reference_datum = false;
        }
    }
    pins.push(pin);
    let new_idx = pins.len() - 1;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(new_idx)
}

/// Updates an existing [`FixturePlatePin`] at `pin_idx`, optionally snapping its grid coordinate
/// to the nearest valid reamed dowel hole and preserving single `is_reference_datum` uniqueness.
pub fn update_plate_dowel_pin(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    pin_idx: usize,
    mut updated: FixturePlatePin,
    snap_to_nearest_valid: bool,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        dowel_hole_dia,
        pins,
        ..
    } = &mut fixture.kind
    else {
        return false;
    };
    if pin_idx >= pins.len() {
        return false;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        updated.grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            dowel_hole_dia.value_mm.max(updated.diameter.value_mm),
            updated.grid,
            FixtureGridHoleKind::ReamedDowel,
        );
    }
    if updated.is_reference_datum {
        for (i, existing) in pins.iter_mut().enumerate() {
            if i != pin_idx {
                existing.is_reference_datum = false;
            }
        }
    }
    pins[pin_idx] = updated;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    true
}

/// Adds a grid-snapped [`FixturePlateClamp`] to `project.setups[setup_idx].fixtures[fixture_idx]`.
///
/// When `snap_to_nearest_valid` is `true`, snaps `clamp.bolt_grid` to the nearest in-bounds
/// threaded (or combined) hole if needed, and marks setup operations Dirty.
pub fn add_plate_clamp(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    mut clamp: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let fixture = setup.fixtures.get_mut(fixture_idx)?;
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        pins,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return None;
    };

    if clamp.id.trim().is_empty()
        || pins.iter().any(|p| p.id == clamp.id)
        || clamps.iter().any(|c| c.id == clamp.id)
    {
        clamp.id = next_unique_plate_hw_id(pins, clamps, "clamp");
    }
    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        clamp.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            clamp.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }
    clamps.push(clamp);
    let new_idx = clamps.len() - 1;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(new_idx)
}

/// Updates an existing [`FixturePlateClamp`] at `clamp_idx`, optionally snapping `bolt_grid` to the
/// nearest valid threaded hole, and marks setup operations Dirty.
pub fn update_plate_clamp(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    clamp_idx: usize,
    mut updated: FixturePlateClamp,
    snap_to_nearest_valid: bool,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate {
        hole_pattern,
        grid_pitch,
        origin_xy_wcs,
        plate_width_x,
        plate_depth_y,
        threaded_hole_dia,
        clamps,
        ..
    } = &mut fixture.kind
    else {
        return false;
    };
    if clamp_idx >= clamps.len() {
        return false;
    }

    if snap_to_nearest_valid {
        let origin = DVec2::new(origin_xy_wcs[0].value_mm, origin_xy_wcs[1].value_mm);
        updated.bolt_grid = snap_plate_coord_if_needed(
            origin,
            grid_pitch.value_mm,
            *hole_pattern,
            DVec2::new(plate_width_x.value_mm, plate_depth_y.value_mm),
            threaded_hole_dia.value_mm,
            updated.bolt_grid,
            FixtureGridHoleKind::Threaded,
        );
    }
    clamps[clamp_idx] = updated;
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    true
}

/// Removes a dowel pin or bolt-down clamp with `hardware_id` from a modular fixture plate,
/// marking setup operations Dirty when an item was removed.
pub fn remove_plate_hardware(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
    hardware_id: &str,
) -> bool {
    let Some(setup) = project.setups.get_mut(setup_idx) else {
        return false;
    };
    let Some(fixture) = setup.fixtures.get_mut(fixture_idx) else {
        return false;
    };
    let FixtureKind::FixturePlate { pins, clamps, .. } = &mut fixture.kind else {
        return false;
    };

    let before_pins = pins.len();
    let before_clamps = clamps.len();
    pins.retain(|p| p.id != hardware_id);
    clamps.retain(|c| c.id != hardware_id);
    let removed = pins.len() != before_pins || clamps.len() != before_clamps;
    if removed {
        for op in &mut setup.operations {
            op.mark_dirty();
        }
    }
    removed
}

/// Duplicates `project.setups[setup_idx].fixtures[fixture_idx]` directly beneath it and marks ops Dirty.
pub fn duplicate_fixture_in_setup(
    project: &mut ProjectDocument,
    setup_idx: usize,
    fixture_idx: usize,
) -> Option<usize> {
    let setup = project.setups.get_mut(setup_idx)?;
    let mut copy = setup.fixtures.get(fixture_idx)?.clone();
    copy.id = next_unique_fixture_id(setup, "fixture");
    copy.name = format!("{} (Copy)", copy.name);
    copy.offset_for_duplicate();
    let dst = fixture_idx + 1;
    setup.fixtures.insert(dst, copy);
    for op in &mut setup.operations {
        op.mark_dirty();
    }
    Some(dst)
}

/// Generates a unique `SharedAvoidRegion` ID and default display name for `project`.
pub fn next_shared_avoid_id_and_name(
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
pub fn promote_local_avoid_to_shared(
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
pub fn create_and_link_shared_avoid(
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
pub fn detach_shared_avoid_to_local(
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
pub fn toggle_shared_avoid_link(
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
pub fn set_shared_avoid_for_all_setup_ops(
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

/// Applies a computed [`FlipJigPlan`] to `project` against `project.setups[setup_idx]`, returning
/// the index of the newly appended `setup2_flip`.
pub fn apply_flip_jig_plan(
    project: &mut ProjectDocument,
    setup_idx: usize,
    plan: FlipJigPlan,
) -> Option<usize> {
    if setup_idx >= project.setups.len() {
        return None;
    }
    if let Some(new_stock) = plan.updated_setup1_stock {
        project.setups[setup_idx].stock = new_stock;
    }
    project.sketches.push(plan.pin_sketch);
    project.setups[setup_idx]
        .operations
        .insert(0, plan.setup1_pin_op);
    for op in &mut project.setups[setup_idx].operations {
        op.mark_dirty();
    }
    let new_setup_idx = project.setups.len();
    project.setups.push(plan.setup2_flip);
    if let Some(sb_sk) = plan.spoilboard_sketch {
        project.sketches.push(sb_sk);
    }
    if let Some(sb_setup) = plan.spoilboard_setup {
        project.setups.push(sb_setup);
    }
    Some(new_setup_idx)
}

/// Applies a computed [`SoftJawPlan`]'s machining setup and pocket sketch to `project`, returning
/// the index of the newly appended soft-jaw Setup when present.
pub fn apply_soft_jaw_plan(project: &mut ProjectDocument, mut plan: SoftJawPlan) -> Option<usize> {
    let sj_setup = plan.machining_setup.take()?;
    if let Some(sk) = plan.pocket_sketch.take() {
        project.sketches.push(sk);
    }
    let new_setup_idx = project.setups.len();
    project.setups.push(sj_setup);
    Some(new_setup_idx)
}

fn next_unique_sketch_id(project: &ProjectDocument, base: &str) -> String {
    if !project.sketches.iter().any(|s| s.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !project.sketches.iter().any(|s| s.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn next_unique_shared_avoid_id(project: &ProjectDocument, base: &str) -> String {
    if !project.avoid_regions.iter().any(|r| r.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !project.avoid_regions.iter().any(|r| r.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn next_unique_op_id_with_base(setup: &Setup, base: &str) -> String {
    if !setup.operations.iter().any(|o| o.id == base) {
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !setup.operations.iter().any(|o| o.id == cand) {
            return cand;
        }
        n += 1;
    }
}

fn remap_sketch_id_in_op(op: &mut Operation, old_id: &str, new_id: &str) {
    if old_id == new_id {
        return;
    }
    for sel in &mut op.selections {
        match sel {
            GeometrySelectionItem::SketchEntity { sketch_id, .. }
            | GeometrySelectionItem::SketchRegion { sketch_id, .. }
            | GeometrySelectionItem::SketchLayerAll { sketch_id, .. }
                if sketch_id == old_id =>
            {
                *sketch_id = new_id.to_string();
            }
            _ => {}
        }
    }
}

fn assign_material_preset_if_missing(project: &ProjectDocument, op: &mut Operation) {
    if op.preset_id.is_some() {
        return;
    }
    let Some(ref tid) = op.tool_id else {
        return;
    };
    let Some(tool) = project.tools.iter().find(|t| &t.id == tid) else {
        return;
    };
    let material = project.effective_workpiece_material();
    op.preset_id = Some(initial_preset_id_for_material(tool, &material));
}

/// Atomically applies a computed [`FixturePlateWorkflowPlan`] onto `project` against
/// `project.setups[target_setup_idx]`:
/// - Inserts optional Setup 0 (`vise_prep_setup`) immediately before Setup 1 and wires
///   `Setup 0 -> Setup 1 -> Setup 2` volumetric carryover (`carryover_from_setup_id`).
/// - Appends `pin_sketch`, optional `facing_window_sketch`, optional `perimeter_sketch`, and
///   `setup1_shared_avoid`.
/// - Updates Setup 1 stock, fixture plate, WCS override, rapid fixture avoidance, probe macro flag,
///   and generated localized facing / tabbed perimeter operations.
/// - Inserts `setup2_flip_setup` immediately after Setup 1 and marks all affected operations and
///   downstream carryover dependents `Dirty`.
pub fn apply_fixture_plate_workflow_plan(
    project: &mut ProjectDocument,
    target_setup_idx: usize,
    mut plan: FixturePlateWorkflowPlan,
) -> Result<FixturePlateApplyReport, CamError> {
    if target_setup_idx >= project.setups.len() {
        return Err(CamError::InvalidFixture {
            fixture_name: "Fixture-Plate Dowel Flip Wizard".to_string(),
            reason: format!(
                "target_setup_idx {target_setup_idx} out of range (project has {} setups)",
                project.setups.len()
            ),
        });
    }

    let setup1_id = project.setups[target_setup_idx].id.clone();

    // 1. Ensure unique shared avoid region ID & remap links in extra ops if needed
    let old_avoid_id = plan.setup1_shared_avoid.id.clone();
    let new_avoid_id = next_unique_shared_avoid_id(project, &old_avoid_id);
    plan.setup1_shared_avoid.id = new_avoid_id.clone();
    if old_avoid_id != new_avoid_id {
        for op in &mut plan.setup1_extra_ops {
            for sid in &mut op.avoid.shared_region_ids {
                if sid == &old_avoid_id {
                    *sid = new_avoid_id.clone();
                }
            }
        }
    }

    // 2. Ensure unique Setup 1 fixture plate ID & remap WCS + shared avoid references if needed
    let old_plate1_id = plan.setup1_plate_fixture.id.clone();
    let new_plate1_id = if project.setups[target_setup_idx]
        .fixtures
        .iter()
        .any(|f| f.id == old_plate1_id)
    {
        next_unique_fixture_id(&project.setups[target_setup_idx], &old_plate1_id)
    } else {
        old_plate1_id.clone()
    };
    plan.setup1_plate_fixture.id = new_plate1_id.clone();
    if old_plate1_id != new_plate1_id {
        for fid in &mut plan.setup1_shared_avoid.fixture_ids {
            if fid == &old_plate1_id {
                *fid = new_plate1_id.clone();
            }
        }
        if let WcsOriginMode::FixtureDatumPin { fixture_id, .. } =
            &mut plan.setup1_wcs_override.origin
            && fixture_id == &old_plate1_id
        {
            *fixture_id = new_plate1_id.clone();
        }
    }

    // 3. Ensure unique Setup 0 ID (when present) and wire `pin_sketch`
    let mut vise_prep_setup = plan.vise_prep_setup.take();
    if let Some(ref mut vise) = vise_prep_setup {
        let old_vise_id = vise.id.clone();
        let new_vise_id = next_unique_setup_id_with_base(project, &old_vise_id);
        if new_vise_id != old_vise_id {
            vise.id = new_vise_id.clone();
            plan.pin_sketch.anchor.set_setup_id(new_vise_id);
        }
    }

    let old_pin_sk_id = plan.pin_sketch.id.clone();
    let new_pin_sk_id = next_unique_sketch_id(project, &old_pin_sk_id);
    plan.pin_sketch.id = new_pin_sk_id.clone();
    if let Some(ref mut vise) = vise_prep_setup {
        for op in &mut vise.operations {
            remap_sketch_id_in_op(op, &old_pin_sk_id, &new_pin_sk_id);
            assign_material_preset_if_missing(project, op);
            op.mark_dirty();
        }
    }

    // 4. Ensure unique Setup 1 sketch IDs and remap op selections
    let facing_window_sketch_id = if let Some(ref mut fsk) = plan.facing_window_sketch {
        let old_id = fsk.id.clone();
        let new_id = next_unique_sketch_id(project, &old_id);
        fsk.id = new_id.clone();
        for op in &mut plan.setup1_extra_ops {
            remap_sketch_id_in_op(op, &old_id, &new_id);
        }
        Some(new_id)
    } else {
        None
    };

    let perimeter_sketch_id = if let Some(ref mut psk) = plan.perimeter_sketch {
        let old_id = psk.id.clone();
        let new_id = next_unique_sketch_id(project, &old_id);
        psk.id = new_id.clone();
        for op in &mut plan.setup1_extra_ops {
            remap_sketch_id_in_op(op, &old_id, &new_id);
        }
        Some(new_id)
    } else {
        None
    };

    // 5. Ensure unique Setup 2 ID and match presets on Setup 2 ops
    let mut setup2 = plan.setup2_flip_setup;
    let new_setup2_id = {
        let base = setup2.id.clone();
        let reserved_vise = vise_prep_setup.as_ref().map(|v| v.id.as_str());
        if !project.setups.iter().any(|s| s.id == base) && reserved_vise != Some(base.as_str()) {
            base
        } else {
            let mut n = 2usize;
            loop {
                let cand = format!("{base}_{n}");
                if !project.setups.iter().any(|s| s.id == cand)
                    && reserved_vise != Some(cand.as_str())
                {
                    break cand;
                }
                n += 1;
            }
        }
    };
    setup2.id = new_setup2_id;
    setup2.carryover_from_setup_id = Some(setup1_id.clone());
    for op in &mut setup2.operations {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }

    // 6. Assign presets on Setup 1 extra ops before taking mutable borrow on setup1
    for op in &mut plan.setup1_extra_ops {
        assign_material_preset_if_missing(project, op);
        op.mark_dirty();
    }

    // 7. Update Setup 1 in place
    let mut setup1_extra_op_ids = Vec::with_capacity(plan.setup1_extra_ops.len());
    {
        let setup1 = &mut project.setups[target_setup_idx];
        if let Some(expanded) = plan.expanded_stock {
            setup1.stock = expanded;
        }
        setup1.fixtures.push(plan.setup1_plate_fixture);
        setup1.wcs = plan.setup1_wcs_override;
        setup1.auto_avoid_fixtures_on_rapids = true;
        setup1.emit_probe_datum_macro = plan.setup1_emit_probe_datum_macro;
        if let Some(ref vise) = vise_prep_setup {
            setup1.carryover_from_setup_id = Some(vise.id.clone());
        }
        for mut op in plan.setup1_extra_ops {
            let unique_id = next_unique_op_id_with_base(setup1, &op.id);
            op.id = unique_id.clone();
            op.mark_dirty();
            setup1_extra_op_ids.push(unique_id);
            setup1.operations.push(op);
        }
        for op in &mut setup1.operations {
            op.mark_dirty();
        }
    }

    // 8. Push sketches & shared avoid region
    project.sketches.push(plan.pin_sketch);
    if let Some(fsk) = plan.facing_window_sketch {
        project.sketches.push(fsk);
    }
    if let Some(psk) = plan.perimeter_sketch {
        project.sketches.push(psk);
    }
    project.avoid_regions.push(plan.setup1_shared_avoid);

    // 9. Insert Setup 0 (before Setup 1) and Setup 2 (after Setup 1)
    let (vise_prep_setup_idx, setup1_idx) = if let Some(vise) = vise_prep_setup {
        project.setups.insert(target_setup_idx, vise);
        (Some(target_setup_idx), target_setup_idx + 1)
    } else {
        (None, target_setup_idx)
    };
    let setup2_idx = setup1_idx + 1;
    project.setups.insert(setup2_idx, setup2);

    // 10. Dirty any downstream setups carrying over from Setup 1
    for setup in project.setups.iter_mut().skip(setup2_idx + 1) {
        if setup.carryover_from_setup_id.is_some() {
            for op in &mut setup.operations {
                op.mark_dirty();
            }
        }
    }

    Ok(FixturePlateApplyReport {
        vise_prep_setup_idx,
        setup1_idx,
        setup2_idx,
        pin_sketch_id: new_pin_sk_id,
        facing_window_sketch_id,
        perimeter_sketch_id,
        shared_avoid_id: new_avoid_id,
        setup1_plate_fixture_id: new_plate1_id,
        setup1_extra_op_ids,
        warnings: plan.warnings,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use chip_cam::{RotaryAxisKind, RotaryDriveMode};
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

        // Setup.rotary inherits exact 50 mm x 20 mm chuck dimensions from Carvera Air preset
        assert!((proj.setups[0].rotary.chuck_diameter.value_mm - 50.0).abs() < 1e-6);
        assert!((proj.setups[0].rotary.chuck_length.value_mm - 20.0).abs() < 1e-6);
        // Added fixture inherits axis & chuck end from Setup.rotary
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
    fn phase34_fixed_box_per_axis_and_rotary_grip_depth_toml_roundtrip_and_compat() {
        use chip_cam::{FixedBoxAxisAlign, FixedBoxXyAlign, FixedBoxZAlign, StockConfig};

        let mut proj = ProjectDocument::new("Phase 34 TOML Compat");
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

        // Verify real CrankShaft3-with-fixtures.chip.toml (legacy schema without stock_grip_depth)
        // deserializes cleanly with default stock_grip_depth = 10.0 mm if present on disk!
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
