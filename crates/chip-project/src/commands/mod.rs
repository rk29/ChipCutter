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
//! - `workholding`: D4 Workholding Fixtures, Modular Fixture-Plate Hardware, & Workholding Wizards
//! - `placement`: D5 Part Placements, Model Pose, Arrange/Align, Patterns, & 2D Sheet Nesting

pub(crate) mod keepout;
pub(crate) mod op_config;
pub(crate) mod op_lifecycle;
pub(crate) mod outcome;
pub(crate) mod placement;
#[cfg(test)]
mod placement_tests;
pub(crate) mod setup_config;
pub(crate) mod setup_lifecycle;
#[cfg(test)]
mod tests;
pub(crate) mod workholding;
pub(crate) mod workholding_helpers;
#[cfg(test)]
mod workholding_tests;

use chip_cad::BodyId;
use chip_cam::{
    FixtureBody, FixturePlateClamp, FixturePlatePin, GeometrySelectionItem, MachinabilityFix,
    ManualTabAnchor, Operation, OperationKind, PartPatternSpec, RotaryConfig, SetupHeights,
    SetupModelTransform, SetupPartPlacement, SheetNestSpec, StockConfig, StockTransform,
    TabPlacementMode, WcsConfig, WorkOffsetSlot,
};
use chip_math::ParamLength;
use chip_tools::{Tool, ToolId, ToolLibrary};
use serde::{Deserialize, Serialize};

use crate::{
    document::{ModelEntry, ProjectDocument},
    history::UndoHistory,
    placement::{ArrangePartsOptions, PartAlignMode, ZGroundMode},
    query::QueryContext,
    wizards::{FixturePlateWorkflowConfig, FlipJigConfig, SoftJawConfig},
};

pub use outcome::{CommandError, CommandOutcome};
pub use placement::{LayFlatTarget, ModelPosePatch, PartPosePatch};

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

    // ── D4: Workholding Fixtures, Modular Fixture-Plate Hardware, & Wizards (15 commands) ──────
    /// Appends a validated [`FixtureBody`] to `doc.setups[setup_idx].fixtures`, allocating a
    /// collision-free fixture ID when empty, optionally registering a fixture [`ModelEntry`],
    /// syncing `setup.rotary.{chuck_diameter, chuck_length}` for rotary fixtures, and running
    /// transitive carryover invalidation.
    AddFixture {
        setup_idx: usize,
        fixture: Box<FixtureBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        register_fixture_model: Option<ModelEntry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Updates `doc.setups[setup_idx].fixtures[fixture_idx]` with validated name, sibling-unique
    /// ID, finite dimensions, rotary chuck sync, zero-Undo no-op detection, and carryover dirtying.
    UpdateFixture {
        setup_idx: usize,
        fixture_idx: usize,
        fixture: Box<FixtureBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Replaces `doc.setups[setup_idx].fixtures` atomically, pruning dangling op/keep-out/WCS
    /// datum-pin references for removed fixtures, syncing rotary chuck dimensions, and running
    /// transitive carryover invalidation.
    ReplaceSetupFixtures {
        setup_idx: usize,
        fixtures: Vec<FixtureBody>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Removes `doc.setups[setup_idx].fixtures[fixture_idx]`, pruning `op.avoid.fixture_ids` and
    /// `doc.avoid_regions[*].fixture_ids` (dirtying linked ops + Rest dependents), resetting
    /// matching `WcsOriginMode::FixtureDatumPin` to `StockBoxPoint`, and dirtying carryover setups.
    RemoveFixture {
        setup_idx: usize,
        fixture_idx: usize,
    },
    /// Duplicates `doc.setups[setup_idx].fixtures[fixture_idx]` deterministically at
    /// `fixture_idx + 1` with a collision-free ID, `"{name} (Copy)"` display title, duplicate
    /// spatial offset, and transitive carryover invalidation.
    DuplicateFixture {
        setup_idx: usize,
        fixture_idx: usize,
    },
    /// Moves `doc.setups[setup_idx].fixtures[from_idx]` to insertion slot `to_slot`
    /// (`0..=fixtures.len()`) with zero-Undo no-op detection and without dirtying unrelated setups.
    ReorderFixture {
        setup_idx: usize,
        from_idx: usize,
        to_slot: usize,
    },
    /// Sets `setup.auto_avoid_fixtures_on_rapids` with zero-Undo no-op detection and transitive
    /// carryover invalidation.
    SetSetupAutoAvoidFixtures { setup_idx: usize, enabled: bool },
    /// Adds a grid-validated [`FixturePlatePin`] to a `FixturePlate` fixture, enforcing slot kind,
    /// occupancy, unique hardware ID, single `is_reference_datum`, and positive finite dimensions
    /// before mutating or recording Undo.
    AddPlateDowelPin {
        setup_idx: usize,
        fixture_idx: usize,
        pin: FixturePlatePin,
        #[serde(default)]
        snap_to_nearest_valid: bool,
    },
    /// Updates an existing [`FixturePlatePin`] at `pin_idx` with pre-mutation slot & uniqueness
    /// validation, zero-Undo no-op detection, and transitive carryover invalidation.
    UpdatePlateDowelPin {
        setup_idx: usize,
        fixture_idx: usize,
        pin_idx: usize,
        pin: FixturePlatePin,
        #[serde(default)]
        snap_to_nearest_valid: bool,
    },
    /// Adds a grid-validated [`FixturePlateClamp`] to a `FixturePlate` fixture, validating tapped
    /// slot occupancy, unique ID, and distinct positive finite bolt/strap dimensions pre-mutation.
    AddPlateClamp {
        setup_idx: usize,
        fixture_idx: usize,
        clamp: FixturePlateClamp,
        #[serde(default)]
        snap_to_nearest_valid: bool,
    },
    /// Updates an existing [`FixturePlateClamp`] at `clamp_idx` with pre-mutation slot & dimension
    /// validation, zero-Undo no-op detection, and transitive carryover invalidation.
    UpdatePlateClamp {
        setup_idx: usize,
        fixture_idx: usize,
        clamp_idx: usize,
        clamp: FixturePlateClamp,
        #[serde(default)]
        snap_to_nearest_valid: bool,
    },
    /// Removes a dowel pin or bolt-down clamp by `hardware_id` from a `FixturePlate` fixture,
    /// resetting `WcsOriginMode::FixtureDatumPin` if the deleted pin was the WCS datum, and
    /// running transitive carryover invalidation.
    RemovePlateHardware {
        setup_idx: usize,
        fixture_idx: usize,
        hardware_id: String,
    },
    /// Runs the Two-Sided Flip-Jig Dowel-Pin Wizard against loaded CAD in [`QueryContext`],
    /// auto-picking compatible tools and globally unique IDs / WCS slots under one atomic Undo.
    ApplyFlipJigWizard {
        setup_idx: usize,
        config: Box<FlipJigConfig>,
    },
    /// Runs the Auto Soft-Jaw Generator Wizard against loaded CAD in [`QueryContext`], returning
    /// generated STL bytes & metrics and applying any CNC machining setup under one atomic Undo.
    ApplySoftJawWizard {
        setup_idx: usize,
        config: Box<SoftJawConfig>,
    },
    /// Runs the Vise-to-Fixture-Plate Dowel Flip Wizard against loaded CAD in [`QueryContext`],
    /// auto-picking compatible tools and globally unique IDs / WCS slots under one atomic Undo.
    ApplyFixturePlateWizard {
        setup_idx: usize,
        config: Box<FixturePlateWorkflowConfig>,
    },

    // ── D5: Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (9 commands) ─
    /// Updates `doc.setups[setup_idx].model_transform` via a direct [`SetupModelTransform`] and/or
    /// incremental CAD-aware [`ModelPosePatch`] (`reset`, `y_up_to_z_up`, `rot_axis_angle`,
    /// `center_xy`, `drop_z0`, `align_top_z0`) with zero-Undo no-op detection & carryover dirtying.
    SetSetupModelPose {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transform: Option<SetupModelTransform>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        patch: Option<ModelPosePatch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Updates or seeds a per-part/per-body/per-instance [`SetupPartPlacement`] using direct
    /// transform overrides, CAD-aware [`PartPosePatch`] ops, mirror/inclusion flags, and optional
    /// [`ZGroundMode`], strictly computing mirrored AABBs via `posed_aabb_for_doc_mirrored`.
    SetSetupPartPlacement {
        setup_idx: usize,
        model_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        body_index: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        instance_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transform: Option<SetupModelTransform>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        patch: Option<PartPosePatch>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mirror_x: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mirror_y: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        included: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        z_ground: Option<ZGroundMode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Replaces `doc.setups[setup_idx].part_placements` atomically (e.g., viewport gizmo drag
    /// commit) with finite transform validation, zero-Undo no-op detection, and carryover dirtying.
    ReplaceSetupPartPlacements {
        setup_idx: usize,
        placements: Vec<SetupPartPlacement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Arranges included or selected parts in `doc.setups[setup_idx]` transactionally against
    /// `ctx.cad_docs` (zero Undo / zero mutation on error) with carryover invalidation.
    ArrangeSetupParts {
        setup_idx: usize,
        options: ArrangePartsOptions,
    },
    /// Aligns included or selected parts in `doc.setups[setup_idx]` to a shared plane/axis
    /// transactionally against `ctx.cad_docs` (zero Undo / zero mutation on error).
    AlignSetupParts {
        setup_idx: usize,
        mode: PartAlignMode,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        part_keys: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reference_part: Option<String>,
    },
    /// Applies one or more [`PartPatternSpec`] entries atomically (supporting single patterns and
    /// 4-quadrant `MirrorXY` batches) under one Undo snapshot, rolling back cleanly on any failure.
    ApplyPartPattern {
        setup_idx: usize,
        specs: Vec<PartPatternSpec>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Removes a specific `pattern_id` or all patterns from `doc.setups[setup_idx]`, optionally
    /// clearing `setup.sheet_nest` in the same atomic Undo step with carryover invalidation.
    RemovePartPattern {
        setup_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pattern_id: Option<String>,
        #[serde(default)]
        clear_sheet_nest: bool,
    },
    /// Runs deterministic true-shape 2D sheet nesting against `ctx.cad_docs` on a transactional
    /// candidate before committing (zero phantom Undo on error) with carryover invalidation.
    NestSetupSheet {
        setup_idx: usize,
        spec: Box<SheetNestSpec>,
    },
    /// Migrates (or clears when `clear_only == true`) a legacy project-level model transform onto
    /// `doc.setups[setup_idx]` under one atomic Undo step and invalidates affected setups.
    MigrateLegacyModelPose {
        setup_idx: usize,
        #[serde(default)]
        clear_only: bool,
    },
}

/// Validates and dispatches `cmd` transactionally against `doc`, `history`, and `ctx`.
pub(crate) fn execute_project_command(
    doc: &mut ProjectDocument,
    history: &mut UndoHistory,
    cmd: ProjectCommand,
    ctx: &QueryContext<'_>,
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

        // D4: Workholding Fixtures, Modular Fixture-Plate Hardware, & Wizards
        ProjectCommand::AddFixture {
            setup_idx,
            fixture,
            register_fixture_model,
            undo_label,
        } => workholding::handle_add_fixture(
            doc,
            history,
            setup_idx,
            *fixture,
            register_fixture_model,
            undo_label,
        ),
        ProjectCommand::UpdateFixture {
            setup_idx,
            fixture_idx,
            fixture,
            undo_label,
        } => workholding::handle_update_fixture(
            doc,
            history,
            setup_idx,
            fixture_idx,
            *fixture,
            undo_label,
        ),
        ProjectCommand::ReplaceSetupFixtures {
            setup_idx,
            fixtures,
            undo_label,
        } => workholding::handle_replace_setup_fixtures(
            doc, history, setup_idx, fixtures, undo_label,
        ),
        ProjectCommand::RemoveFixture {
            setup_idx,
            fixture_idx,
        } => workholding::handle_remove_fixture(doc, history, setup_idx, fixture_idx),
        ProjectCommand::DuplicateFixture {
            setup_idx,
            fixture_idx,
        } => workholding::handle_duplicate_fixture(doc, history, setup_idx, fixture_idx),
        ProjectCommand::ReorderFixture {
            setup_idx,
            from_idx,
            to_slot,
        } => workholding::handle_reorder_fixture(doc, history, setup_idx, from_idx, to_slot),
        ProjectCommand::SetSetupAutoAvoidFixtures { setup_idx, enabled } => {
            workholding::handle_set_setup_auto_avoid_fixtures(doc, history, setup_idx, enabled)
        }
        ProjectCommand::AddPlateDowelPin {
            setup_idx,
            fixture_idx,
            pin,
            snap_to_nearest_valid,
        } => workholding::handle_add_plate_dowel_pin(
            doc,
            history,
            setup_idx,
            fixture_idx,
            pin,
            snap_to_nearest_valid,
        ),
        ProjectCommand::UpdatePlateDowelPin {
            setup_idx,
            fixture_idx,
            pin_idx,
            pin,
            snap_to_nearest_valid,
        } => workholding::handle_update_plate_dowel_pin(
            doc,
            history,
            setup_idx,
            fixture_idx,
            pin_idx,
            pin,
            snap_to_nearest_valid,
        ),
        ProjectCommand::AddPlateClamp {
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        } => workholding::handle_add_plate_clamp(
            doc,
            history,
            setup_idx,
            fixture_idx,
            clamp,
            snap_to_nearest_valid,
        ),
        ProjectCommand::UpdatePlateClamp {
            setup_idx,
            fixture_idx,
            clamp_idx,
            clamp,
            snap_to_nearest_valid,
        } => workholding::handle_update_plate_clamp(
            doc,
            history,
            setup_idx,
            fixture_idx,
            clamp_idx,
            clamp,
            snap_to_nearest_valid,
        ),
        ProjectCommand::RemovePlateHardware {
            setup_idx,
            fixture_idx,
            hardware_id,
        } => workholding::handle_remove_plate_hardware(
            doc,
            history,
            setup_idx,
            fixture_idx,
            hardware_id,
        ),
        ProjectCommand::ApplyFlipJigWizard { setup_idx, config } => {
            workholding::handle_apply_flip_jig_wizard(doc, history, setup_idx, *config, ctx)
        }
        ProjectCommand::ApplySoftJawWizard { setup_idx, config } => {
            workholding::handle_apply_soft_jaw_wizard(doc, history, setup_idx, *config, ctx)
        }
        ProjectCommand::ApplyFixturePlateWizard { setup_idx, config } => {
            workholding::handle_apply_fixture_plate_wizard(doc, history, setup_idx, *config, ctx)
        }

        // D5: Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting
        ProjectCommand::SetSetupModelPose {
            setup_idx,
            transform,
            patch,
            undo_label,
        } => placement::handle_set_setup_model_pose(
            doc, history, setup_idx, transform, patch, undo_label, ctx,
        ),
        ProjectCommand::SetSetupPartPlacement {
            setup_idx,
            model_id,
            body_index,
            instance_id,
            transform,
            patch,
            mirror_x,
            mirror_y,
            included,
            z_ground,
            undo_label,
        } => placement::handle_set_setup_part_placement(
            doc,
            history,
            placement::SetPartPlacementArgs {
                setup_idx,
                model_id,
                body_index,
                instance_id,
                transform,
                patch,
                mirror_x,
                mirror_y,
                included,
                z_ground,
                undo_label,
            },
            ctx,
        ),
        ProjectCommand::ReplaceSetupPartPlacements {
            setup_idx,
            placements,
            undo_label,
        } => placement::handle_replace_setup_part_placements(
            doc, history, setup_idx, placements, undo_label,
        ),
        ProjectCommand::ArrangeSetupParts { setup_idx, options } => {
            placement::handle_arrange_setup_parts(doc, history, setup_idx, options, ctx)
        }
        ProjectCommand::AlignSetupParts {
            setup_idx,
            mode,
            part_keys,
            reference_part,
        } => placement::handle_align_setup_parts(
            doc,
            history,
            setup_idx,
            mode,
            part_keys,
            reference_part,
            ctx,
        ),
        ProjectCommand::ApplyPartPattern {
            setup_idx,
            specs,
            undo_label,
        } => placement::handle_apply_part_pattern(doc, history, setup_idx, specs, undo_label, ctx),
        ProjectCommand::RemovePartPattern {
            setup_idx,
            pattern_id,
            clear_sheet_nest,
        } => placement::handle_remove_part_pattern(
            doc,
            history,
            setup_idx,
            pattern_id,
            clear_sheet_nest,
        ),
        ProjectCommand::NestSetupSheet { setup_idx, spec } => {
            placement::handle_nest_setup_sheet(doc, history, setup_idx, *spec, ctx)
        }
        ProjectCommand::MigrateLegacyModelPose {
            setup_idx,
            clear_only,
        } => placement::handle_migrate_legacy_model_pose(doc, history, setup_idx, clear_only),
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
