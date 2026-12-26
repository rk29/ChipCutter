//! Modular typed Command Boundary (`ProjectSession::execute`) for ChipCutter (`chip-project`).
//!
//! Organizes all transactional [`ProjectCommand`] definitions, structured [`CommandOutcome`]
//! reports, [`CommandError`] validation errors, and domain-scoped execution handlers mirroring
//! [`crate::query`]:
//! - `setup_lifecycle`: Setup Add / Duplicate / Remove / Reorder / Rename
//! - `op_lifecycle`: Operation Add / Duplicate / Remove / Reorder / Suppress / Bottom Z
//! - `setup_config`: D1 Setup Configuration (Stock, WCS, Rotary, Post Profile, Target Bodies, Carryover)
//! - `keepout`: D3 Keep-Out / Shared Avoid Regions (CRUD, Reorder, Link, Batch, Promote, Detach)
//! - `op_config`: D2 Operation Configuration, Tool Assignment, Selections, Holding Tabs, Advisor Fixes, & Derived Presets

pub(crate) mod keepout;
pub(crate) mod op_config;
pub(crate) mod op_lifecycle;
pub(crate) mod outcome;
pub(crate) mod setup_config;
pub(crate) mod setup_lifecycle;
#[cfg(test)]
mod tests;

use chip_cad::BodyId;
use chip_cam::{
    GeometrySelectionItem, MachinabilityFix, ManualTabAnchor, Operation, OperationKind,
    RotaryConfig, SetupHeights, StockConfig, StockTransform, TabPlacementMode, WcsConfig,
    WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_tools::{Tool, ToolId, ToolLibrary};
use serde::{Deserialize, Serialize};

use crate::{document::ProjectDocument, history::UndoHistory};

pub use outcome::{CommandError, CommandOutcome};

/// Serde helper preserving the distinction between an omitted field (`None`) and an explicit
/// `null` (`Some(None)`) for `Option<Option<T>>` patch fields in JSON round-trips.
pub(crate) mod double_option {
    use serde::{Deserialize, Deserializer};

    pub fn deserialize<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
    where
        T: Deserialize<'de>,
        D: Deserializer<'de>,
    {
        Deserialize::deserialize(deserializer).map(Some)
    }
}

/// Target geometry list modified by [`ProjectCommand::SetOperationSelections`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionTarget {
    /// Primary operation machining geometry (`op.selections`).
    Machining,
    /// Operation-local keep-out / avoid geometry (`op.avoid.selections`).
    LocalAvoid,
}

/// Edit semantics applied by [`ProjectCommand::SetOperationSelections`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelectionEditMode {
    /// Replaces the entire target selection list with deduplicated `items`.
    Replace,
    /// Appends any entries from `items` not already present.
    Add,
    /// Removes each item already present and appends each item not yet present.
    Toggle,
    /// Removes all occurrences matching any entry in `items`.
    Remove,
    /// Clears all entries from the target selection list.
    Clear,
}

/// Typed transactional CAM editing commands executed by [`crate::ProjectSession::execute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ProjectCommand {
    // ── Setup Lifecycle ────────────────────────────────────────────────────────────────────────
    /// Appends a new clamping Setup with a unique ID (`explicit_id` or `setup_<n>`), optional
    /// display title, optional post profile, and either `work_offset` or the first unused slot
    /// in `G54..=G59`.
    AddSetup {
        name: Option<String>,
        work_offset: Option<WorkOffsetSlot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        explicit_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post_profile: Option<String>,
    },
    /// Duplicates `doc.setups[setup_idx]` directly below it with a unique ID, the first unused
    /// `G54..=G59` work offset slot, and all cloned operations marked `Dirty`.
    DuplicateSetup {
        setup_idx: usize,
        name: Option<String>,
    },
    /// Removes `doc.setups[setup_idx]` (rejecting removal of the last remaining setup), clears any
    /// downstream `carryover_from_setup_id` references pointing to it, and marks affected ops `Dirty`.
    RemoveSetup { setup_idx: usize },
    /// Moves `doc.setups[from_idx]` to insertion slot `to_slot` (`0..=setups.len()`), marking
    /// carryover-dependent setups `Dirty` whenever their upstream setup ordering changes.
    ReorderSetup { from_idx: usize, to_slot: usize },
    /// Renames `doc.setups[setup_idx]` to a trimmed non-empty display title without dirtying clean ops.
    RenameSetup { setup_idx: usize, name: String },

    // ── Operation Lifecycle ────────────────────────────────────────────────────────────────────
    /// Creates a new standard or 2D Adaptive Clearing operation in `doc.setups[setup_idx]`,
    /// validating optional `explicit_id` and `tool_id` (or auto-embedding the first compatible
    /// cutter from `doc.tools` then `tool_library`).
    AddOperation {
        setup_idx: usize,
        kind: OperationKind,
        adaptive_2d: bool,
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_library: Option<ToolLibrary>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        explicit_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_id: Option<ToolId>,
    },
    /// Duplicates `doc.setups[setup_idx].operations[op_idx]` directly below it with a unique ID
    /// and propagates Rest Machining dirty invalidation to downstream dependents.
    DuplicateOperation {
        setup_idx: usize,
        op_idx: usize,
        name: Option<String>,
    },
    /// Removes `doc.setups[setup_idx].operations[op_idx]` and propagates Rest Machining dirty
    /// invalidation to downstream dependents.
    RemoveOperation { setup_idx: usize, op_idx: usize },
    /// Moves `doc.setups[setup_idx].operations[from_idx]` to insertion slot `to_slot`
    /// (`0..=operations.len()`) and propagates Rest Machining dirty invalidation.
    ReorderOperation {
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    },
    /// Updates `suppressed` on `doc.setups[setup_idx].operations[op_idx]` and invalidates the
    /// operation and downstream `FromPrecedingOperations` Rest Machining dependents.
    SetOperationSuppressed {
        setup_idx: usize,
        op_idx: usize,
        suppressed: bool,
    },
    /// Sets `doc.setups[setup_idx].operations[op_idx].heights.bottom` to an explicit WCS Z
    /// elevation (`HeightReference::WcsOrigin`, `z_wcs`), with atomic Undo and Rest Machining
    /// dependency invalidation.
    SetOperationBottomHeightWcs {
        setup_idx: usize,
        op_idx: usize,
        z_wcs: f64,
    },

    // ── D1: Setup Configuration (6 commands) ───────────────────────────────────────────────────
    /// Configures `stock` and/or `stock_transform` on `doc.setups[setup_idx]`, validating positive
    /// finite dimensions and non-negative offsets, with transitive carryover invalidation.
    ConfigureSetupStock {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stock: Option<StockConfig>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stock_transform: Option<StockTransform>,
    },
    /// Configures `wcs_slot`, `wcs`, `heights`, and/or `emit_probe_datum_macro` on
    /// `doc.setups[setup_idx]`, validating `FixtureDatumPin` references and finite values, with
    /// transitive carryover invalidation whenever geometry/datum fields change.
    ConfigureSetupWcs {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wcs_slot: Option<WorkOffsetSlot>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wcs: Option<Box<WcsConfig>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        heights: Option<SetupHeights>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        emit_probe_datum_macro: Option<bool>,
    },
    /// Configures 4th-axis `rotary` kinematics on `doc.setups[setup_idx]`, validating chuck and
    /// radial clearance dimensions, syncing `RotaryModule` fixtures, and invalidating carryover
    /// dependents transitively.
    ConfigureSetupRotary {
        setup_idx: usize,
        rotary: RotaryConfig,
    },
    /// Updates `doc.setups[setup_idx].post_profile` to a trimmed non-empty post profile ID
    /// without marking existing `Clean` toolpaths `Dirty`.
    SetSetupPostProfile {
        setup_idx: usize,
        post_profile: String,
    },
    /// Sets canonicalized (sorted & deduplicated) `target_bodies` on `doc.setups[setup_idx]`
    /// with transitive carryover invalidation.
    SetSetupTargetBodies {
        setup_idx: usize,
        target_bodies: Vec<BodyId>,
    },
    /// Sets or clears `carryover_from_setup_id` on `doc.setups[setup_idx]`, rejecting missing
    /// upstream setups, self-carryover, and transitive carryover cycles before mutating.
    SetSetupCarryover {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        carryover_from_setup_id: Option<String>,
    },

    // ── D3: Keep-Out / Shared Avoid Regions (8 commands) ───────────────────────────────────────
    /// Adds a reusable [`chip_cam::SharedAvoidRegion`] with unique non-empty ID, non-empty name,
    /// non-negative finite clearances, optional insertion slot, and optional immediate op link.
    AddSharedKeepOut {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        selections: Vec<GeometrySelectionItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        fixture_ids: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radial_clearance: Option<ParamLength>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        axial_clearance: Option<ParamLength>,
        #[serde(default)]
        suppressed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insert_at: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link_to_op: Option<(usize, usize)>,
    },
    /// Updates fields on an existing shared keep-out region by `region_id`, invalidating strictly
    /// referencing operations and their downstream Rest Machining dependents.
    UpdateSharedKeepOut {
        region_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selections: Option<Vec<GeometrySelectionItem>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fixture_ids: Option<Vec<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "double_option::deserialize"
        )]
        radial_clearance: Option<Option<ParamLength>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "double_option::deserialize"
        )]
        axial_clearance: Option<Option<ParamLength>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        suppressed: Option<bool>,
    },
    /// Removes a shared keep-out region by `region_id`, prunes stale `shared_region_ids` across
    /// all setups, and marks strictly affected operations + downstream Rest dependents `Dirty`.
    RemoveSharedKeepOut { region_id: String },
    /// Moves `doc.avoid_regions[from_idx]` to insertion slot `to_slot` (`0..=avoid_regions.len()`).
    ReorderSharedKeepOut { from_idx: usize, to_slot: usize },
    /// Idempotently links or unlinks `region_id` on `doc.setups[setup_idx].operations[op_idx]`.
    SetOperationKeepOutLink {
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
        linked: bool,
    },
    /// Atomically links/unlinks a shared keep-out region and/or sets `avoid_all_fixtures` across
    /// every operation in `doc.setups[setup_idx]`.
    SetSetupKeepOutForAllOps {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region_id: Option<String>,
        #[serde(default)]
        linked: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        avoid_all_fixtures: Option<bool>,
    },
    /// Promotes non-empty local keep-out geometry/fixtures from `(setup_idx, op_idx)` into a new
    /// named shared keep-out region and links the operation to it in one atomic Undo step.
    PromoteLocalKeepOutToShared {
        setup_idx: usize,
        op_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Copies a linked shared keep-out region into `op.avoid` and unlinks `region_id` from
    /// `(setup_idx, op_idx)` while leaving the shared region intact.
    DetachSharedKeepOutToLocal {
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
    },

    // ── D2: Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (6 commands) ────
    /// Commits a validated edited [`Operation`] draft to `doc.setups[setup_idx].operations[op_idx]`,
    /// embedding any supplied `embed_tools`, preserving unrelated operations' `runtime_status`,
    /// and propagating scoped Rest Machining invalidation.
    UpdateOperationConfig {
        setup_idx: usize,
        op_idx: usize,
        operation: Box<Operation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        embed_tools: Vec<Tool>,
    },
    /// Assigns a compatible cutting [`Tool`] to `(setup_idx, op_idx)`, embedding it in `doc.tools`,
    /// choosing `preset_id` or the best workpiece material preset match, optionally clearing
    /// `feed_overrides`, and propagating Rest Machining invalidation.
    AssignOperationTool {
        setup_idx: usize,
        op_idx: usize,
        tool: Tool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        preset_id: Option<String>,
        #[serde(default)]
        clear_feed_overrides: bool,
    },
    /// Edits machining (`op.selections`) or local keep-out (`op.avoid.selections`) geometry on
    /// `(setup_idx, op_idx)` with deduplication, `NeedsRepick` clearing, zero-Undo no-op detection,
    /// and Rest Machining invalidation.
    SetOperationSelections {
        setup_idx: usize,
        op_idx: usize,
        target: SelectionTarget,
        mode: SelectionEditMode,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        items: Vec<GeometrySelectionItem>,
    },
    /// Updates holding-tab configuration (`enabled`, `placement`, `manual_anchors`) on a
    /// `Contour2D` operation, validating anchor normalization and finite coordinates, with Rest
    /// Machining invalidation.
    SetOperationHoldingTabs {
        setup_idx: usize,
        op_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placement: Option<TabPlacementMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        manual_anchors: Option<Vec<ManualTabAnchor>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Applies a deterministic 1-click [`MachinabilityFix`] to a non-suppressed operation with
    /// atomic Undo (only when applied) and Rest Machining invalidation.
    ApplyMachinabilityFix {
        setup_idx: usize,
        op_idx: usize,
        fix: MachinabilityFix,
    },
    /// Materializes a physics-derived cutting preset onto the operation's embedded cutter (using
    /// `tool_fallback` if not yet embedded), clears `feed_overrides`, and invalidates with Rest
    /// propagation.
    MaterializeOperationDerivedPreset {
        setup_idx: usize,
        op_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_fallback: Option<Tool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_spindle_rpm: Option<f64>,
    },
}

/// Validates and dispatches `cmd` transactionally against `doc` and `history`.
pub(crate) fn execute_project_command(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    cmd: ProjectCommand,
) -> Result<CommandOutcome, CommandError> {
    match cmd {
        // Setup Lifecycle
        ProjectCommand::AddSetup {
            name,
            work_offset,
            explicit_id,
            post_profile,
        } => setup_lifecycle::handle_add_setup(
            doc,
            history,
            name,
            work_offset,
            explicit_id,
            post_profile,
        ),
        ProjectCommand::DuplicateSetup { setup_idx, name } => {
            setup_lifecycle::handle_duplicate_setup(doc, history, setup_idx, name)
        }
        ProjectCommand::RemoveSetup { setup_idx } => {
            setup_lifecycle::handle_remove_setup(doc, history, setup_idx)
        }
        ProjectCommand::ReorderSetup { from_idx, to_slot } => {
            setup_lifecycle::handle_reorder_setup(doc, history, from_idx, to_slot)
        }
        ProjectCommand::RenameSetup { setup_idx, name } => {
            setup_lifecycle::handle_rename_setup(doc, history, setup_idx, name)
        }

        // Operation Lifecycle
        ProjectCommand::AddOperation {
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library,
            explicit_id,
            tool_id,
        } => op_lifecycle::handle_add_operation(
            doc,
            history,
            setup_idx,
            kind,
            adaptive_2d,
            name,
            tool_library,
            explicit_id,
            tool_id,
        ),
        ProjectCommand::DuplicateOperation {
            setup_idx,
            op_idx,
            name,
        } => op_lifecycle::handle_duplicate_operation(doc, history, setup_idx, op_idx, name),
        ProjectCommand::RemoveOperation { setup_idx, op_idx } => {
            op_lifecycle::handle_remove_operation(doc, history, setup_idx, op_idx)
        }
        ProjectCommand::ReorderOperation {
            setup_idx,
            from_idx,
            to_slot,
        } => op_lifecycle::handle_reorder_operation(doc, history, setup_idx, from_idx, to_slot),
        ProjectCommand::SetOperationSuppressed {
            setup_idx,
            op_idx,
            suppressed,
        } => op_lifecycle::handle_set_operation_suppressed(
            doc, history, setup_idx, op_idx, suppressed,
        ),
        ProjectCommand::SetOperationBottomHeightWcs {
            setup_idx,
            op_idx,
            z_wcs,
        } => op_lifecycle::handle_set_operation_bottom_height_wcs(
            doc, history, setup_idx, op_idx, z_wcs,
        ),

        // D1: Setup Configuration
        ProjectCommand::ConfigureSetupStock {
            setup_idx,
            stock,
            stock_transform,
        } => setup_config::handle_configure_setup_stock(
            doc,
            history,
            setup_idx,
            stock,
            stock_transform,
        ),
        ProjectCommand::ConfigureSetupWcs {
            setup_idx,
            wcs_slot,
            wcs,
            heights,
            emit_probe_datum_macro,
        } => setup_config::handle_configure_setup_wcs(
            doc,
            history,
            setup_idx,
            wcs_slot,
            wcs.map(|b| *b),
            heights,
            emit_probe_datum_macro,
        ),
        ProjectCommand::ConfigureSetupRotary { setup_idx, rotary } => {
            setup_config::handle_configure_setup_rotary(doc, history, setup_idx, rotary)
        }
        ProjectCommand::SetSetupPostProfile {
            setup_idx,
            post_profile,
        } => setup_config::handle_set_setup_post_profile(doc, history, setup_idx, post_profile),
        ProjectCommand::SetSetupTargetBodies {
            setup_idx,
            target_bodies,
        } => setup_config::handle_set_setup_target_bodies(doc, history, setup_idx, target_bodies),
        ProjectCommand::SetSetupCarryover {
            setup_idx,
            carryover_from_setup_id,
        } => setup_config::handle_set_setup_carryover(
            doc,
            history,
            setup_idx,
            carryover_from_setup_id,
        ),

        // D3: Keep-Out / Shared Avoid Regions
        ProjectCommand::AddSharedKeepOut {
            id,
            name,
            selections,
            fixture_ids,
            radial_clearance,
            axial_clearance,
            suppressed,
            insert_at,
            link_to_op,
        } => keepout::handle_add_shared_keepout(
            doc,
            history,
            keepout::AddKeepOutArgs {
                id,
                name,
                selections,
                fixture_ids,
                radial_clearance,
                axial_clearance,
                suppressed,
                insert_at,
                link_to_op,
            },
        ),
        ProjectCommand::UpdateSharedKeepOut {
            region_id,
            name,
            selections,
            fixture_ids,
            radial_clearance,
            axial_clearance,
            suppressed,
        } => keepout::handle_update_shared_keepout(
            doc,
            history,
            keepout::UpdateKeepOutArgs {
                region_id,
                name,
                selections,
                fixture_ids,
                radial_clearance,
                axial_clearance,
                suppressed,
            },
        ),
        ProjectCommand::RemoveSharedKeepOut { region_id } => {
            keepout::handle_remove_shared_keepout(doc, history, region_id)
        }
        ProjectCommand::ReorderSharedKeepOut { from_idx, to_slot } => {
            keepout::handle_reorder_shared_keepout(doc, history, from_idx, to_slot)
        }
        ProjectCommand::SetOperationKeepOutLink {
            setup_idx,
            op_idx,
            region_id,
            linked,
        } => keepout::handle_set_operation_keepout_link(
            doc, history, setup_idx, op_idx, region_id, linked,
        ),
        ProjectCommand::SetSetupKeepOutForAllOps {
            setup_idx,
            region_id,
            linked,
            avoid_all_fixtures,
        } => keepout::handle_set_setup_keepout_for_all_ops(
            doc,
            history,
            setup_idx,
            region_id,
            linked,
            avoid_all_fixtures,
        ),
        ProjectCommand::PromoteLocalKeepOutToShared {
            setup_idx,
            op_idx,
            name,
        } => keepout::handle_promote_local_keepout_to_shared(doc, history, setup_idx, op_idx, name),
        ProjectCommand::DetachSharedKeepOutToLocal {
            setup_idx,
            op_idx,
            region_id,
        } => keepout::handle_detach_shared_keepout_to_local(
            doc, history, setup_idx, op_idx, region_id,
        ),

        // D2: Operation Configuration, Selections, Holding Tabs, & Advisor Fixes
        ProjectCommand::UpdateOperationConfig {
            setup_idx,
            op_idx,
            operation,
            undo_label,
            embed_tools,
        } => op_config::handle_update_operation_config(
            doc,
            history,
            setup_idx,
            op_idx,
            *operation,
            undo_label,
            embed_tools,
        ),
        ProjectCommand::AssignOperationTool {
            setup_idx,
            op_idx,
            tool,
            preset_id,
            clear_feed_overrides,
        } => op_config::handle_assign_operation_tool(
            doc,
            history,
            setup_idx,
            op_idx,
            tool,
            preset_id,
            clear_feed_overrides,
        ),
        ProjectCommand::SetOperationSelections {
            setup_idx,
            op_idx,
            target,
            mode,
            items,
        } => op_config::handle_set_operation_selections(
            doc, history, setup_idx, op_idx, target, mode, items,
        ),
        ProjectCommand::SetOperationHoldingTabs {
            setup_idx,
            op_idx,
            enabled,
            placement,
            manual_anchors,
            undo_label,
        } => op_config::handle_set_operation_holding_tabs(
            doc,
            history,
            setup_idx,
            op_idx,
            enabled,
            placement,
            manual_anchors,
            undo_label,
        ),
        ProjectCommand::ApplyMachinabilityFix {
            setup_idx,
            op_idx,
            fix,
        } => op_config::handle_apply_machinability_fix(doc, history, setup_idx, op_idx, fix),
        ProjectCommand::MaterializeOperationDerivedPreset {
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm,
        } => op_config::handle_materialize_operation_derived_preset(
            doc,
            history,
            setup_idx,
            op_idx,
            tool_fallback,
            max_spindle_rpm,
        ),
    }
}

pub(crate) fn validate_setup_idx(
    doc: &ProjectDocument,
    setup_idx: usize,
) -> Result<usize, CommandError> {
    let setup_count = doc.setups.len();
    if setup_idx >= setup_count {
        return Err(CommandError::SetupOutOfRange {
            setup_idx,
            setup_count,
        });
    }
    Ok(setup_count)
}

pub(crate) fn validate_op_idx(
    doc: &ProjectDocument,
    setup_idx: usize,
    op_idx: usize,
) -> Result<usize, CommandError> {
    validate_setup_idx(doc, setup_idx)?;
    let op_count = doc.setups[setup_idx].operations.len();
    if op_idx >= op_count {
        return Err(CommandError::OperationOutOfRange {
            setup_idx,
            op_idx,
            op_count,
        });
    }
    Ok(op_count)
}

pub(crate) fn validate_slot(slot: usize, max_slot: usize) -> Result<(), CommandError> {
    if slot > max_slot {
        return Err(CommandError::SlotOutOfRange { slot, max_slot });
    }
    Ok(())
}

pub(crate) fn validate_trimmed_name(
    raw: &str,
    entity: &'static str,
) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::EmptyName { entity });
    }
    Ok(trimmed.to_string())
}

pub(crate) fn validate_optional_name(
    raw: Option<String>,
    entity: &'static str,
) -> Result<Option<String>, CommandError> {
    raw.map(|s| validate_trimmed_name(&s, entity)).transpose()
}

pub(crate) fn validate_trimmed_id(raw: &str, entity: &'static str) -> Result<String, CommandError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CommandError::EmptyId { entity });
    }
    Ok(trimmed.to_string())
}

pub(crate) fn validate_optional_id(
    raw: Option<String>,
    entity: &'static str,
) -> Result<Option<String>, CommandError> {
    raw.map(|s| validate_trimmed_id(&s, entity)).transpose()
}

pub(crate) fn validate_finite(val: f64, field: &'static str) -> Result<(), CommandError> {
    if !val.is_finite() {
        return Err(CommandError::NonFiniteCoordinate { field });
    }
    Ok(())
}

pub(crate) fn empty_tool_library() -> ToolLibrary {
    ToolLibrary {
        schema_version: ToolLibrary::CURRENT_SCHEMA_VERSION,
        name: String::new(),
        tools: Vec::new(),
    }
}
