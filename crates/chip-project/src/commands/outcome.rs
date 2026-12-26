//! Structured [`CommandOutcome`] results and transactional [`CommandError`] validation errors
//! returned by [`crate::ProjectSession::execute`].

use chip_cad::BodyId;
use chip_cam::{HeightSpec, RotaryDriveMode, WorkOffsetSlot};
use chip_tools::ToolId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured post-mutation result returned by [`crate::ProjectSession::execute`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum CommandOutcome {
    // ── Setup Lifecycle ────────────────────────────────────────────────────────────────────────
    SetupAdded {
        setup_idx: usize,
        setup_id: String,
        wcs_slot: WorkOffsetSlot,
    },
    SetupDuplicated {
        source_idx: usize,
        setup_idx: usize,
        setup_id: String,
        wcs_slot: WorkOffsetSlot,
    },
    SetupRemoved {
        removed_id: String,
        removed_name: String,
        cleared_carryover_setup_ids: Vec<String>,
        remaining_setups: usize,
    },
    SetupReordered {
        from_idx: usize,
        to_idx: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
    },
    SetupRenamed {
        setup_idx: usize,
        setup_id: String,
        old_name: String,
        new_name: String,
        changed: bool,
    },

    // ── Operation Lifecycle ────────────────────────────────────────────────────────────────────
    OperationAdded {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        tool_id: Option<ToolId>,
        invalidated_op_ids: Vec<String>,
    },
    OperationDuplicated {
        setup_idx: usize,
        source_idx: usize,
        op_idx: usize,
        op_id: String,
        invalidated_op_ids: Vec<String>,
    },
    OperationRemoved {
        setup_idx: usize,
        removed_id: String,
        removed_name: String,
        remaining_ops: usize,
        invalidated_op_ids: Vec<String>,
    },
    OperationReordered {
        setup_idx: usize,
        from_idx: usize,
        to_idx: usize,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationSuppressedChanged {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        suppressed: bool,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationBottomHeightUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        old_bottom_height: HeightSpec,
        new_bottom_height: HeightSpec,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },

    // ── D1: Setup Configuration ────────────────────────────────────────────────────────────────
    SetupStockConfigured {
        setup_idx: usize,
        setup_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupWcsConfigured {
        setup_idx: usize,
        setup_id: String,
        wcs_slot: WorkOffsetSlot,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupRotaryConfigured {
        setup_idx: usize,
        setup_id: String,
        mode: RotaryDriveMode,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupPostProfileUpdated {
        setup_idx: usize,
        setup_id: String,
        old_post_profile: String,
        new_post_profile: String,
        changed: bool,
    },
    SetupTargetBodiesUpdated {
        setup_idx: usize,
        setup_id: String,
        target_bodies: Vec<BodyId>,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupCarryoverUpdated {
        setup_idx: usize,
        setup_id: String,
        carryover_from_setup_id: Option<String>,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },

    // ── D3: Keep-Out / Shared Avoid Regions ────────────────────────────────────────────────────
    SharedKeepOutAdded {
        region_idx: usize,
        region_id: String,
        name: String,
        linked_op_id: Option<String>,
        invalidated_op_ids: Vec<String>,
    },
    SharedKeepOutUpdated {
        region_id: String,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    SharedKeepOutRemoved {
        removed_id: String,
        removed_name: String,
        remaining_regions: usize,
        invalidated_op_ids: Vec<String>,
    },
    SharedKeepOutReordered {
        from_idx: usize,
        to_idx: usize,
        changed: bool,
    },
    OperationKeepOutLinkUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        region_id: String,
        linked: bool,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    SetupKeepOutAppliedToAllOps {
        setup_idx: usize,
        setup_id: String,
        region_id: Option<String>,
        linked: bool,
        avoid_all_fixtures: Option<bool>,
        changed_op_count: usize,
        invalidated_op_ids: Vec<String>,
    },
    LocalKeepOutPromotedToShared {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        region_id: String,
        name: String,
        invalidated_op_ids: Vec<String>,
    },
    SharedKeepOutDetachedToLocal {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        region_id: String,
        invalidated_op_ids: Vec<String>,
    },

    // ── D2: Operation Configuration, Selections, Holding Tabs, & Advisor Fixes ─────────────────
    OperationConfigUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationToolAssigned {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        tool_id: ToolId,
        preset_id: String,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationSelectionsUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        selection_count: usize,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationHoldingTabsUpdated {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        tab_count: usize,
        changed: bool,
        invalidated_op_ids: Vec<String>,
    },
    MachinabilityFixApplied {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        fix_label: String,
        applied: bool,
        invalidated_op_ids: Vec<String>,
    },
    OperationDerivedPresetMaterialized {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
        tool_id: ToolId,
        preset_id: String,
        invalidated_op_ids: Vec<String>,
    },
}

/// Validation errors returned by [`crate::ProjectSession::execute`] before any document or
/// Undo history mutation occurs.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandError {
    #[error("setup index {setup_idx} out of range (project has {setup_count} setup(s))")]
    SetupOutOfRange {
        setup_idx: usize,
        setup_count: usize,
    },
    #[error(
        "operation index {op_idx} out of range in setup #{setup_idx} (setup has {op_count} operation(s))"
    )]
    OperationOutOfRange {
        setup_idx: usize,
        op_idx: usize,
        op_count: usize,
    },
    #[error("insertion slot {slot} out of range (valid range is 0..={max_slot})")]
    SlotOutOfRange { slot: usize, max_slot: usize },
    #[error("cannot remove the last remaining setup in a project")]
    LastSetupCannotBeRemoved,
    #[error("{entity} name must not be empty")]
    EmptyName { entity: &'static str },
    #[error("{entity} ID must not be empty")]
    EmptyId { entity: &'static str },
    #[error("duplicate {entity} ID '{id}'")]
    DuplicateId { entity: &'static str, id: String },
    #[error("coordinate '{field}' must be finite")]
    NonFiniteCoordinate { field: &'static str },
    #[error("{command} requires at least one field to update")]
    EmptyUpdate { command: &'static str },
    #[error("unknown setup ID '{setup_id}'")]
    UnknownSetupId { setup_id: String },
    #[error("stock carryover from '{source_setup_id}' into '{setup_id}' would create a cycle")]
    CarryoverCycle {
        setup_id: String,
        source_setup_id: String,
    },
    #[error("invalid stock configuration: {reason}")]
    InvalidStockConfig { reason: String },
    #[error(
        "fixture datum pin '{pin_id}' not found on fixture plate '{fixture_id}' in setup '{setup_id}'"
    )]
    FixturePinNotFound {
        setup_id: String,
        fixture_id: String,
        pin_id: String,
    },
    #[error("invalid rotary configuration: {reason}")]
    InvalidRotaryConfig { reason: String },
    #[error("shared keep-out region '{region_id}' not found")]
    KeepOutNotFound { region_id: String },
    #[error(
        "shared keep-out index {region_idx} out of range (project has {region_count} region(s))"
    )]
    KeepOutIndexOutOfRange {
        region_idx: usize,
        region_count: usize,
    },
    #[error("invalid batch keep-out update: {reason}")]
    InvalidKeepOutBatch { reason: String },
    #[error("clearance '{field}' must be non-negative")]
    NegativeClearance { field: &'static str },
    #[error(
        "operation #{op_idx} in setup #{setup_idx} has no local keep-out geometry or fixtures to promote"
    )]
    EmptyLocalKeepOut { setup_idx: usize, op_idx: usize },
    #[error(
        "shared keep-out region '{region_id}' is not linked to operation #{op_idx} in setup #{setup_idx}"
    )]
    KeepOutNotLinked {
        setup_idx: usize,
        op_idx: usize,
        region_id: String,
    },
    #[error("cutting tool '{tool_id}' not found in project or supplied tool library")]
    ToolNotFound { tool_id: String },
    #[error("cutting tool '{tool_name}' ({tool_id}) is incompatible with {op_kind}")]
    IncompatibleTool {
        op_kind: &'static str,
        tool_id: String,
        tool_name: String,
    },
    #[error("invalid feed override '{field}': {reason}")]
    InvalidFeedOverride {
        field: &'static str,
        reason: &'static str,
    },
    #[error("{command} requires {expected} strategy (operation uses {actual})")]
    UnsupportedOperationStrategy {
        command: &'static str,
        expected: &'static str,
        actual: &'static str,
    },
    #[error("invalid manual holding tab anchor #{index}: {reason}")]
    InvalidTabAnchor { index: usize, reason: &'static str },
    #[error(
        "cannot apply machinability fix to suppressed operation '{op_id}' (#{op_idx} in setup #{setup_idx})"
    )]
    OperationSuppressed {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
    },
    #[error("operation '{op_id}' (#{op_idx} in setup #{setup_idx}) has no embedded cutting tool")]
    MissingOperationTool {
        setup_idx: usize,
        op_idx: usize,
        op_id: String,
    },
}
