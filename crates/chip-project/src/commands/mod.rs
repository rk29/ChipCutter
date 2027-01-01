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
//! - `project_tools`: D7 Project Properties, Tool Library, Material Presets, & Machine Swap
//! - `sketches`: D6 2D Sketches, Typography, Vector Import, & Sketch Transforms
//! - `models`: D8 CAD Models, Model Transforms, Metadata, & Associative CAD Reload

pub(crate) mod dispatch;
pub(crate) mod keepout;
pub(crate) mod models;
#[cfg(test)]
mod models_tests;
pub(crate) mod op_config;
pub(crate) mod op_lifecycle;
pub(crate) mod outcome;
pub(crate) mod placement;
#[cfg(test)]
mod placement_tests;
pub(crate) mod project_tools;
#[cfg(test)]
mod project_tools_tests;
pub(crate) mod setup_config;
pub(crate) mod setup_lifecycle;
pub(crate) mod sketches;
#[cfg(test)]
mod sketches_tests;
#[cfg(test)]
mod tests;
pub(crate) mod workholding;
pub(crate) mod workholding_helpers;
#[cfg(test)]
mod workholding_tests;

use std::collections::BTreeMap;

use chip_cad::{BodyId, MeshUnitKind, ModelTransform};
use chip_cam::{
    FixtureBody, FixturePlateClamp, FixturePlatePin, GeometrySelectionItem, MachinabilityFix,
    ManualTabAnchor, Operation, OperationKind, PartPatternSpec, RotaryConfig, SetupHeights,
    SetupModelTransform, SetupPartPlacement, SheetNestSpec, StockConfig, StockTransform,
    TabPlacementMode, WcsConfig, WorkOffsetSlot,
};
use chip_machines::MachineDefinition;
use chip_math::{DisplayUnit, ParamLength};
use chip_sketch::{SketchAnchor, SketchEntity, SketchLayer, SketchTransform2D};
use chip_tools::{CuttingPreset, ProjectMaterialSelection, Tool, ToolId, ToolLibrary};
use serde::{Deserialize, Serialize};

use crate::{
    document::{ModelEntry, ModelRole, ProjectDocument},
    placement::{ArrangePartsOptions, PartAlignMode, ZGroundMode},
    wizards::{FixturePlateWorkflowConfig, FlipJigConfig, SoftJawConfig},
};

pub(crate) use dispatch::execute_project_command;
pub use outcome::{CommandError, CommandOutcome};
pub use placement::{LayFlatTarget, ModelPosePatch, PartPosePatch};
pub use project_tools::SwapToolChoice;
pub use sketches::SketchEntityInsert;

fn default_true_bool() -> bool {
    true
}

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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post_profile_file: Option<String>,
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
    /// Updates `doc.setups[setup_idx]` post-processor reference (mutually exclusive `post_profile`
    /// preset ID vs. `post_profile_file` relative `.post.toml` path) without marking existing
    /// `Clean` toolpaths `Dirty`.
    SetSetupPostProfile {
        setup_idx: usize,
        #[serde(default)]
        post_profile: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post_profile_file: Option<String>,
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
    ///
    /// **Desktop-lifecycle-only command:** Exists exclusively for the desktop GUI's legacy
    /// project-upgrade prompt when opening pre-per-setup `.chip.toml` files; CLI and MCP authoring
    /// surfaces do not expose this migration lifecycle hook.
    MigrateLegacyModelPose {
        setup_idx: usize,
        #[serde(default)]
        clear_only: bool,
    },

    // ── D7: Project Properties, Tool Library, Material Presets, & Machine Swap (11 commands) ──
    /// Updates project name, display units, workpiece material, and/or target CNC machine
    /// definition (preserving 4th-axis rotary posts & syncing chuck dims on `sync_setups = true`,
    /// re-evaluating parametric sketches via `ctx.custom_fonts` when `display_units` changes, and
    /// optionally applying matching material presets with Rest + carryover dirtying).
    UpdateProjectProperties {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        display_units: Option<DisplayUnit>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workpiece_material: Option<ProjectMaterialSelection>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine_file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        machine_definition: Option<Box<MachineDefinition>>,
        #[serde(default)]
        sync_setups: bool,
        #[serde(default)]
        apply_matching_presets: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_coalesce_key: Option<String>,
    },
    /// Optionally updates `doc.workpiece_material` and applies the best matching cutting presets
    /// across both primary `op.tool_id` and V-Carve `clearing_tool_id` references with Rest
    /// Machining + transitive carryover invalidation.
    ApplyMatchingMaterialPresets {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        workpiece_material: Option<ProjectMaterialSelection>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Atomically swaps the project's target CNC machine definition, remapping primary and
    /// V-Carve clearing tool references according to `choices`, syncing setups, optionally pruning
    /// unused cutters (sparing active clearing tools), and invalidating affected ops + Rest +
    /// transitive carryover dependents.
    SwapProjectMachine {
        #[serde(default)]
        target_machine_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_machine_file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_machine_definition: Option<Box<MachineDefinition>>,
        #[serde(default = "default_true_bool")]
        sync_setups: bool,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        choices: BTreeMap<ToolId, SwapToolChoice>,
        #[serde(default)]
        prune_unused: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Adds a validated cutting tool to `doc.tools` in deterministic sorted order with duplicate
    /// ID rejection and without dirtying unrelated operations.
    AddProjectTool {
        tool: Box<Tool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Updates an embedded cutting tool in `doc.tools` (validating geometry, unique sibling ID,
    /// and presets), maintaining deterministic sort order and marking all referencing operations
    /// (primary or V-Carve clearing) + downstream Rest + transitive carryover dependents `Dirty`.
    UpdateProjectTool {
        tool_id: ToolId,
        tool: Box<Tool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_coalesce_key: Option<String>,
    },
    /// Clones an embedded project tool with a collision-free ID and next available tool number in
    /// deterministic sorted order without dirtying existing operations.
    DuplicateProjectTool {
        tool_id: ToolId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_id: Option<ToolId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_tool_number: Option<u32>,
    },
    /// Removes an embedded project tool, protecting both primary and V-Carve clearing references
    /// unless `force == true` (which detaches references and dirties ops + Rest + carryover).
    RemoveProjectTool {
        tool_id: ToolId,
        #[serde(default)]
        force: bool,
    },
    /// Removes all unreferenced embedded project tools (sparing both primary and active V-Carve
    /// clearing tools) under one Undo snapshot, with zero-Undo no-op when none are idle.
    PruneUnusedProjectTools {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Atomically syncs one or more validated tools into `doc.tools` (supporting single-tool sync,
    /// machine-library sync, and Fusion 360 import), optionally overwriting matching IDs and
    /// pruning unused tools, and marking ops referencing updated tools (primary or V-Carve
    /// clearing) + Rest + transitive carryover dependents `Dirty`.
    SyncProjectTools {
        tools: Vec<Tool>,
        #[serde(default = "default_true_bool")]
        overwrite_existing: bool,
        #[serde(default)]
        prune_unused: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Validates and upserts a [`CuttingPreset`] on an embedded project tool, marking referencing
    /// operations (primary or V-Carve clearing) + Rest + transitive carryover dependents `Dirty`.
    UpsertProjectToolPreset {
        tool_id: ToolId,
        preset: Box<CuttingPreset>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Removes a [`CuttingPreset`] from an embedded project tool, clears dangling preset
    /// references, and marks affected ops + Rest + transitive carryover dependents `Dirty`.
    RemoveProjectToolPreset { tool_id: ToolId, preset_id: String },
    /// Links or clears the optional relative portable `.tools.toml` file reference (`tools_file`)
    /// on the project without disturbing embedded `doc.tools` snapshots.
    SetProjectToolsFile {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tools_file: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },

    // ── D6: 2D Sketches, Typography, Vector Import, & Sketch Transforms (13 commands) ─────────
    /// Appends a validated [`SketchLayer`] (covering Setup-XY, Planar-Face, & DXF/SVG imports)
    /// with collision-free ID allocation, optional pre-validated `initial_transform`, expression
    /// evaluation, and custom-font region rebuild via `ctx.custom_fonts`.
    AddSketch {
        sketch: Box<SketchLayer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        initial_transform: Option<SketchTransform2D>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Updates sketch `name`, `visible`, `cut_depth_default`, and/or `anchor` with atomic Undo
    /// (including visibility toggles); pure `name`/`visible` edits preserve clean ops, while
    /// `anchor` (3D face rebind) or `cut_depth_default` edits finalize & dirty ops + Rest + carryover.
    UpdateSketchMetadata {
        sketch_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        visible: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cut_depth_default: Option<ParamLength>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<SketchAnchor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_coalesce_key: Option<String>,
    },
    /// Clones `doc.sketches[sketch_idx]` directly below it with a collision-free ID and custom-font
    /// region rebuild.
    DuplicateSketch { sketch_idx: usize },
    /// Removes `doc.sketches[sketch_idx]` and marks dependent ops + Rest + transitive carryover
    /// setups `Dirty`.
    RemoveSketch { sketch_idx: usize },
    /// Moves `doc.sketches[from_idx]` to insertion slot `to_slot` with zero-Undo no-op detection.
    ReorderSketch { from_idx: usize, to_slot: usize },
    /// Inserts an explicit [`chip_sketch::SketchEntityEntry`] or quick preset into
    /// `doc.sketches[sketch_idx]` with collision-free ID allocation, finite geometry validation,
    /// custom-font region rebuild, and Rest + carryover dirtying.
    AddSketchEntity {
        sketch_idx: usize,
        entity: SketchEntityInsert,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Updates metadata (`id`, `name`, `sub_layer`, `is_construction`) and/or geometry (`entity`)
    /// on `doc.sketches[sketch_idx].entities[entity_idx]`, preserving clean ops on pure renames
    /// and finalizing with `ctx.custom_fonts` + Rest/carryover dirtying on geometric edits.
    UpdateSketchEntity {
        sketch_idx: usize,
        entity_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "double_option::deserialize"
        )]
        sub_layer: Option<Option<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_construction: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<Box<SketchEntity>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_coalesce_key: Option<String>,
    },
    /// Translates `doc.sketches[sketch_idx].entities[entity_idx]` by finite `(dx, dy)` mm,
    /// normalizing legacy `Circle::center_xy`, rebuilding regions with `ctx.custom_fonts`, and
    /// dirtying dependent ops + Rest + transitive carryover setups.
    MoveSketchEntity {
        sketch_idx: usize,
        entity_idx: usize,
        dx: f64,
        dy: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_coalesce_key: Option<String>,
    },
    /// Clones `doc.sketches[sketch_idx].entities[entity_idx]` directly beneath it with a
    /// collision-free ID, custom-font region rebuild, and Rest + carryover dirtying.
    DuplicateSketchEntity {
        sketch_idx: usize,
        entity_idx: usize,
    },
    /// Removes `doc.sketches[sketch_idx].entities[entity_idx]`, rebuilds regions with
    /// `ctx.custom_fonts`, and marks dependent ops + Rest + transitive carryover setups `Dirty`.
    RemoveSketchEntity {
        sketch_idx: usize,
        entity_idx: usize,
    },
    /// Moves `doc.sketches[sketch_idx].entities[from_idx]` to insertion slot `to_slot`, rebuilds
    /// regions with `ctx.custom_fonts`, and marks dependent ops + Rest + carryover setups `Dirty`.
    ReorderSketchEntity {
        sketch_idx: usize,
        from_idx: usize,
        to_slot: usize,
    },
    /// Applies a pre-validated atomic 2D affine [`SketchTransform2D`] across every entity in
    /// `doc.sketches[sketch_idx]` (rejecting zero/non-finite scale before mutating or recording
    /// Undo), rebuilding regions with `ctx.custom_fonts` and dirtying dependent ops + Rest +
    /// transitive carryover setups.
    TransformSketchLayer {
        sketch_idx: usize,
        transform: SketchTransform2D,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Re-evaluates parametric expressions and rebuilds closed regions with `ctx.custom_fonts` for
    /// one targeted sketch or all sketches (`sketch_idx == None`), marking dependent ops + Rest +
    /// transitive carryover setups `Dirty`.
    RebuildSketches {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sketch_idx: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },

    // ── D8: CAD Models, Model Transforms, Metadata, & Associative CAD Reload (6 commands) ─────
    /// Adds (or upserts when `upsert == true`) a validated 3D CAD/mesh [`ModelEntry`], allocating
    /// a globally collision-free `model_<n>` ID when `explicit_id` is `None`, validating optional
    /// `insert_at` and transform bounds pre-mutation, marking affected setups + transitive
    /// carryover dependents `Dirty` for part models, and optionally recording an Undo snapshot.
    AddModel {
        entry: ModelEntry,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        explicit_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        insert_at: Option<usize>,
        #[serde(default)]
        upsert: bool,
        #[serde(default = "default_true_bool")]
        record_undo: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Replaces the project's primary `ModelRole::Part` model at index `0` while preserving all
    /// non-primary `ModelRole::Fixture` entries, pruning stale `part_placements`, `part_patterns`,
    /// and `target_bodies` referencing any retired primary ID, marking all setup ops + carryover
    /// dependents `Dirty`, and optionally recording an Undo snapshot.
    ///
    /// **Desktop-lifecycle-only command:** Exists exclusively for the desktop GUI's interactive
    /// "Replace Primary CAD Model" file-dialog flow; CLI and MCP manage models through explicit
    /// `AddModel` / `RemoveModel` / `ReloadModelCad` commands instead.
    ReplacePrimaryPartModel {
        entry: ModelEntry,
        #[serde(default = "default_true_bool")]
        record_undo: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Removes a 3D model entry by `model_id`, pruning every `part_placements` entry,
    /// `FixtureKind::ImportedModel` fixture (and dangling avoid-fixture references), and
    /// `part_patterns` entry referencing `model_id` across all setups, marking affected setups +
    /// carryover dependents `Dirty`, and recording one atomic Undo snapshot.
    RemoveModel { model_id: String },
    /// Updates `role` and/or `unit_override` on `doc.models[model_idx]` with zero-Undo no-op
    /// detection when unchanged and setup + carryover dirtying when modified.
    UpdateModelMetadata {
        model_idx: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        role: Option<ModelRole>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "double_option::deserialize"
        )]
        unit_override: Option<Option<MeshUnitKind>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Applies a pre-validated [`ModelTransform`] to `doc.models[model_idx]` (rejecting non-finite
    /// coordinates or out-of-range scale before mutating or pushing Undo), with zero-Undo no-op
    /// detection when unchanged and setup + carryover dirtying when modified.
    TransformModel {
        model_idx: usize,
        transform: ModelTransform,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
    /// Associatively rebinds `doc.models[model_idx]` against revised CAD geometry supplied via
    /// [`crate::QueryContext::primary_cad`] and [`crate::QueryContext::reload_topo`], rejecting
    /// atomically (zero mutation, zero Undo) when `!allow_needs_repick && needs_repick_count > 0`.
    ReloadModelCad {
        model_idx: usize,
        new_sha256: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_stored_path: Option<String>,
        #[serde(default)]
        allow_needs_repick: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        undo_label: Option<String>,
    },
}

/// Ergonomic builder for [`ProjectCommand::UpdateProjectProperties`] defaulting all unchanged
/// patch fields to `None` / `false`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UpdateProjectPropertiesBuilder {
    name: Option<String>,
    display_units: Option<DisplayUnit>,
    workpiece_material: Option<ProjectMaterialSelection>,
    machine_id: Option<String>,
    machine_file: Option<String>,
    machine_definition: Option<Box<MachineDefinition>>,
    sync_setups: bool,
    apply_matching_presets: bool,
    undo_label: Option<String>,
    undo_coalesce_key: Option<String>,
}

impl UpdateProjectPropertiesBuilder {
    /// Sets the target project display name.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets the target project display units.
    #[must_use]
    pub fn with_display_units(mut self, display_units: DisplayUnit) -> Self {
        self.display_units = Some(display_units);
        self
    }

    /// Sets the target workpiece material selection.
    #[must_use]
    pub fn with_workpiece_material(mut self, material: ProjectMaterialSelection) -> Self {
        self.workpiece_material = Some(material);
        self
    }

    /// Sets the target CNC machine ID.
    #[must_use]
    pub fn with_machine_id(mut self, machine_id: impl Into<String>) -> Self {
        self.machine_id = Some(machine_id.into());
        self
    }

    /// Sets the target relative external `.machine.toml` path.
    #[must_use]
    pub fn with_machine_file(mut self, machine_file: impl Into<String>) -> Self {
        self.machine_file = Some(machine_file.into());
        self
    }

    /// Sets a pre-resolved [`MachineDefinition`] override.
    #[must_use]
    pub fn with_machine_definition(mut self, machine_definition: MachineDefinition) -> Self {
        self.machine_definition = Some(Box::new(machine_definition));
        self
    }

    /// Sets whether setup post profiles and rotary chuck dimensions sync to the target machine.
    #[must_use]
    pub fn with_sync_setups(mut self, sync_setups: bool) -> Self {
        self.sync_setups = sync_setups;
        self
    }

    /// Sets whether matching material presets are automatically applied across operations.
    #[must_use]
    pub fn with_apply_matching_presets(mut self, apply: bool) -> Self {
        self.apply_matching_presets = apply;
        self
    }

    /// Sets an explicit human-readable Undo label.
    #[must_use]
    pub fn with_undo_label(mut self, label: impl Into<String>) -> Self {
        self.undo_label = Some(label.into());
        self
    }

    /// Sets an optional Undo coalescing key (accepts `String` or `Option<String>`).
    #[must_use]
    pub fn with_undo_coalesce_key(mut self, key: impl Into<Option<String>>) -> Self {
        self.undo_coalesce_key = key.into();
        self
    }

    /// Finalizes the builder into a [`ProjectCommand::UpdateProjectProperties`].
    #[must_use]
    pub fn build(self) -> ProjectCommand {
        ProjectCommand::UpdateProjectProperties {
            name: self.name,
            display_units: self.display_units,
            workpiece_material: self.workpiece_material,
            machine_id: self.machine_id,
            machine_file: self.machine_file,
            machine_definition: self.machine_definition,
            sync_setups: self.sync_setups,
            apply_matching_presets: self.apply_matching_presets,
            undo_label: self.undo_label,
            undo_coalesce_key: self.undo_coalesce_key,
        }
    }
}

impl From<UpdateProjectPropertiesBuilder> for ProjectCommand {
    fn from(builder: UpdateProjectPropertiesBuilder) -> Self {
        builder.build()
    }
}

impl ProjectCommand {
    /// Starts an [`UpdateProjectPropertiesBuilder`] with all optional patch fields defaulted to
    /// `None` / `false`.
    #[must_use]
    pub fn update_project_properties() -> UpdateProjectPropertiesBuilder {
        UpdateProjectPropertiesBuilder::default()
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
