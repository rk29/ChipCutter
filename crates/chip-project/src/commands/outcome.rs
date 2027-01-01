//! Structured [`CommandOutcome`] results and transactional [`CommandError`] validation errors
//! returned by [`crate::ProjectSession::execute`].

use chip_cad::BodyId;
use chip_cam::{
    HeightSpec, RotaryDriveMode, SetupModelTransform, SetupPartPlacement, SheetNestReport,
    WorkOffsetSlot,
};
use chip_tools::ToolId;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{
    document::MachineToolSwapSummary,
    patterns::{PartPatternReport, RemovePatternReport},
    placement::{AlignPartsReport, ArrangePartsReport},
    reload::CadReloadReport,
    wizards::{FixturePlateApplyReport, FlipAxis},
};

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

    // ── D4: Workholding Fixtures, Modular Fixture-Plate Hardware, & Wizards ────────────────────
    FixtureAdded {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        name: String,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    FixtureUpdated {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupFixturesReplaced {
        setup_idx: usize,
        setup_id: String,
        fixture_count: usize,
        changed: bool,
        cleared_wcs_pin_datum: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    FixtureRemoved {
        setup_idx: usize,
        setup_id: String,
        removed_fixture_id: String,
        removed_name: String,
        remaining_fixtures: usize,
        cleared_wcs_pin_datum: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    FixtureDuplicated {
        setup_idx: usize,
        setup_id: String,
        source_idx: usize,
        new_idx: usize,
        new_fixture_id: String,
        new_name: String,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    FixtureReordered {
        setup_idx: usize,
        setup_id: String,
        from_idx: usize,
        to_idx: usize,
        changed: bool,
    },
    SetupAutoAvoidFixturesUpdated {
        setup_idx: usize,
        setup_id: String,
        enabled: bool,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PlateDowelPinAdded {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        pin_idx: usize,
        pin_id: String,
        col: i32,
        row: i32,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PlateDowelPinUpdated {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        pin_idx: usize,
        pin_id: String,
        col: i32,
        row: i32,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PlateClampAdded {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        clamp_idx: usize,
        clamp_id: String,
        col: i32,
        row: i32,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PlateClampUpdated {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        clamp_idx: usize,
        clamp_id: String,
        col: i32,
        row: i32,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PlateHardwareRemoved {
        setup_idx: usize,
        setup_id: String,
        fixture_idx: usize,
        fixture_id: String,
        hardware_id: String,
        cleared_wcs_pin_datum: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    FlipJigWizardApplied {
        setup_idx: usize,
        flip_setup_idx: usize,
        flip_setup_id: String,
        flip_setup_name: String,
        spoilboard_setup_idx: Option<usize>,
        spoilboard_setup_id: Option<String>,
        pin_sketch_id: String,
        pin_sketch_entity_count: usize,
        flip_axis: FlipAxis,
        flip_centerline_mm: f64,
        hole_diameter_mm: f64,
        pin_centers_setup1_wcs: Vec<[f64; 2]>,
        pin_centers_setup2_wcs: Vec<[f64; 2]>,
        max_symmetry_error_mm: f64,
        min_part_clearance_mm: f64,
        created_op_ids: Vec<String>,
        invalidated_setup_ids: Vec<String>,
    },
    SoftJawWizardApplied {
        setup_idx: usize,
        jaw_setup_idx: Option<usize>,
        jaw_setup_id: Option<String>,
        jaw_setup_name: Option<String>,
        sketch_id: Option<String>,
        jaw_width_mm: f64,
        jaw_depth_mm: f64,
        jaw_height_mm: f64,
        grip_depth_mm: f64,
        part_clearance_mm: f64,
        corner_relief_count: usize,
        has_both_pockets: bool,
        fixed_jaw_triangle_count: usize,
        movable_jaw_triangle_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fixed_jaw_stl: Option<Vec<u8>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        movable_jaw_stl: Option<Vec<u8>>,
        created_op_ids: Vec<String>,
        invalidated_setup_ids: Vec<String>,
    },
    FixturePlateWizardApplied {
        setup_idx: usize,
        report: FixturePlateApplyReport,
        fixture_id: String,
        flip_setup_idx: usize,
        flip_setup_id: String,
        grid_pitch_mm: f64,
        pin_spacing_mm: f64,
        max_flip_alignment_error_mm: f64,
        pin_grid_coords: Vec<[i32; 2]>,
        setup2_pin_grid_coords: Vec<[i32; 2]>,
        clamp_grid_coords: Vec<[i32; 2]>,
        pin_count: usize,
        clamp_count: usize,
        invalidated_setup_ids: Vec<String>,
    },

    // ── D5: Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting ──────────────
    SetupModelPoseUpdated {
        setup_idx: usize,
        setup_id: String,
        transform: SetupModelTransform,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupPartPlacementUpdated {
        setup_idx: usize,
        setup_id: String,
        placement: SetupPartPlacement,
        model_id: String,
        body_index: Option<u32>,
        instance_id: Option<String>,
        mirror_x: bool,
        mirror_y: bool,
        included: bool,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupPartPlacementsReplaced {
        setup_idx: usize,
        setup_id: String,
        placement_count: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupPartsArranged {
        setup_idx: usize,
        setup_id: String,
        report: ArrangePartsReport,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupPartsAligned {
        setup_idx: usize,
        setup_id: String,
        report: AlignPartsReport,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PartPatternApplied {
        setup_idx: usize,
        setup_id: String,
        pattern_ids: Vec<String>,
        total_generated_instances: usize,
        reports: Vec<PartPatternReport>,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PartPatternRemoved {
        setup_idx: usize,
        setup_id: String,
        report: RemovePatternReport,
        sheet_nest_cleared: bool,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SetupSheetNested {
        setup_idx: usize,
        setup_id: String,
        report: SheetNestReport,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    LegacyModelPoseMigrated {
        setup_idx: usize,
        setup_id: String,
        migrated: bool,
        cleared_only: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },

    // ── D7: Project Properties, Tool Library, Material Presets, & Machine Swap ────────────────
    ProjectPropertiesUpdated {
        changed: bool,
        setups_synced: bool,
        presets_updated: usize,
        sketches_reevaluated: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    MaterialPresetsApplied {
        material_id: String,
        material_name: String,
        updated_op_count: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectMachineSwapped {
        target_machine_id: String,
        target_machine_name: String,
        summary: MachineToolSwapSummary,
        pruned_tool_ids: Vec<ToolId>,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectToolAdded {
        tool_id: ToolId,
        tool_name: String,
        tool_count: usize,
    },
    ProjectToolUpdated {
        tool_id: ToolId,
        new_tool_id: ToolId,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectToolDuplicated {
        source_tool_id: ToolId,
        new_tool_id: ToolId,
        new_name: String,
        new_tool_number: u32,
        tool_count: usize,
    },
    ProjectToolRemoved {
        tool_id: ToolId,
        detached_op_ids: Vec<String>,
        remaining_tools: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    UnusedProjectToolsPruned {
        removed_tool_ids: Vec<ToolId>,
        remaining_tools: usize,
    },
    ProjectToolsSynced {
        added_ids: Vec<ToolId>,
        updated_ids: Vec<ToolId>,
        pruned_ids: Vec<ToolId>,
        tool_count: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectToolPresetUpserted {
        tool_id: ToolId,
        preset_id: String,
        created: bool,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectToolPresetRemoved {
        tool_id: ToolId,
        preset_id: String,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ProjectToolsFileUpdated {
        tools_file: Option<String>,
        changed: bool,
    },

    // ── D6: 2D Sketches, Typography, Vector Import, & Sketch Transforms ───────────────────────
    SketchAdded {
        sketch_idx: usize,
        sketch_id: String,
        name: String,
        region_count: usize,
        entity_count: usize,
        bounds_mm: Option<[f64; 4]>,
    },
    SketchMetadataUpdated {
        sketch_idx: usize,
        sketch_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchDuplicated {
        source_idx: usize,
        new_idx: usize,
        new_sketch_id: String,
        new_name: String,
    },
    SketchRemoved {
        removed_sketch_id: String,
        removed_name: String,
        remaining_sketches: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchReordered {
        from_idx: usize,
        to_idx: usize,
        changed: bool,
    },
    SketchEntityAdded {
        sketch_idx: usize,
        sketch_id: String,
        entity_idx: usize,
        entity_id: String,
        region_count: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchEntityUpdated {
        sketch_idx: usize,
        sketch_id: String,
        entity_idx: usize,
        entity_id: String,
        changed: bool,
        region_count: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchEntityMoved {
        sketch_idx: usize,
        sketch_id: String,
        entity_idx: usize,
        entity_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchEntityDuplicated {
        sketch_idx: usize,
        sketch_id: String,
        source_idx: usize,
        new_idx: usize,
        new_entity_id: String,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchEntityRemoved {
        sketch_idx: usize,
        sketch_id: String,
        removed_entity_id: String,
        remaining_entities: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchEntityReordered {
        sketch_idx: usize,
        sketch_id: String,
        from_idx: usize,
        to_idx: usize,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchLayerTransformed {
        sketch_idx: usize,
        sketch_id: String,
        entity_count: usize,
        region_count: usize,
        bounds_mm: [f64; 4],
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    SketchesRebuilt {
        rebuilt_sketch_ids: Vec<String>,
        total_entity_count: usize,
        total_region_count: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },

    // ── D8: CAD Models, Model Transforms, Metadata, & Associative CAD Reload ──────────────────
    ModelAdded {
        model_idx: usize,
        model_id: String,
        replaced_existing: bool,
        model_count: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    PrimaryPartModelReplaced {
        model_id: String,
        model_count: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ModelRemoved {
        model_id: String,
        removed_placements: usize,
        removed_fixtures: usize,
        removed_patterns: usize,
        remaining_models: usize,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ModelMetadataUpdated {
        model_idx: usize,
        model_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ModelTransformed {
        model_idx: usize,
        model_id: String,
        changed: bool,
        invalidated_setup_ids: Vec<String>,
        invalidated_op_ids: Vec<String>,
    },
    ModelCadReloaded {
        model_idx: usize,
        model_id: String,
        report: CadReloadReport,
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
    #[error(
        "fixture index {fixture_idx} out of range in setup #{setup_idx} (setup has {fixture_count} fixture(s))"
    )]
    FixtureOutOfRange {
        setup_idx: usize,
        fixture_idx: usize,
        fixture_count: usize,
    },
    #[error("fixture '{fixture_id}' (#{fixture_idx} in setup #{setup_idx}) is not a fixture plate")]
    NotAFixturePlate {
        setup_idx: usize,
        fixture_idx: usize,
        fixture_id: String,
    },
    #[error(
        "plate hardware '{hardware_id}' not found on fixture #{fixture_idx} in setup #{setup_idx}"
    )]
    PlateHardwareNotFound {
        setup_idx: usize,
        fixture_idx: usize,
        hardware_id: String,
    },
    #[error("invalid fixture plate slot: {reason}")]
    InvalidPlateSlot { reason: String },
    #[error("invalid fixture configuration: {reason}")]
    InvalidFixtureConfig { reason: String },
    #[error("{command} requires loaded CAD geometry in QueryContext")]
    MissingCadContext { command: &'static str },
    #[error("{wizard} wizard failed: {reason}")]
    WizardFailed {
        wizard: &'static str,
        reason: String,
    },
    #[error("part '{selector}' not found in setup '{setup_id}'")]
    PartNotFound { setup_id: String, selector: String },
    #[error("part placement failed: {reason}")]
    PlacementFailed { reason: String },
    #[error("part pattern batch must contain at least one pattern specification")]
    EmptyPatternBatch,
    #[error("part pattern '{pattern_id}' not found in setup '{setup_id}'")]
    PatternNotFound {
        setup_id: String,
        pattern_id: String,
    },
    #[error("part pattern failed: {reason}")]
    PatternFailed { reason: String },
    #[error("sheet nesting failed: {reason}")]
    NestFailed { reason: String },
    #[error("unknown machine definition '{machine_id}'")]
    UnknownMachine { machine_id: String },
    #[error("invalid property '{field}': {reason}")]
    InvalidProperty { field: &'static str, reason: String },
    #[error(transparent)]
    ProfileRef(#[from] chip_tools::ProfileRefError),
    #[error("missing external {kind} '{path}'")]
    MissingExternalProfileFile { kind: &'static str, path: String },
    #[error(
        "cutting tool '{tool_id}' is referenced by {op_count} operation(s); pass force=true to detach and remove"
    )]
    ToolInUse {
        tool_id: String,
        op_count: usize,
        includes_clearing_ref: bool,
    },
    #[error("invalid geometry on cutting tool '{tool_id}': {reason}")]
    InvalidToolGeometry { tool_id: String, reason: String },
    #[error("invalid cutting parameter '{field}': {reason}")]
    InvalidCuttingParams {
        field: &'static str,
        reason: &'static str,
    },
    #[error("cutting preset '{preset_id}' not found on tool '{tool_id}'")]
    PresetNotFound { tool_id: String, preset_id: String },
    #[error("invalid machine tool swap choice for '{tool_id}': {reason}")]
    InvalidSwapChoice { tool_id: String, reason: String },
    #[error("sketch index {sketch_idx} out of range (project has {sketch_count} sketch(es))")]
    SketchOutOfRange {
        sketch_idx: usize,
        sketch_count: usize,
    },
    #[error(
        "entity index {entity_idx} out of range in sketch #{sketch_idx} (sketch has {entity_count} entity(ies))"
    )]
    EntityOutOfRange {
        sketch_idx: usize,
        entity_idx: usize,
        entity_count: usize,
    },
    #[error("invalid sketch entity: {reason}")]
    InvalidSketchEntity { reason: String },
    #[error("invalid 2D sketch transform: {reason}")]
    InvalidSketchTransform { reason: String },
    #[error("model '{model_id}' not found in project")]
    ModelNotFound { model_id: String },
    #[error("model index {model_idx} out of range (project has {model_count} model(s))")]
    ModelOutOfRange {
        model_idx: usize,
        model_count: usize,
    },
    #[error("invalid model transform: {reason}")]
    InvalidModelTransform { reason: String },
    #[error(
        "reload of model '{model_id}' blocked: {needs_repick_count} operation(s) require geometry re-picking"
    )]
    ReloadNeedsRepickRejected {
        model_id: String,
        needs_repick_count: usize,
        report: Box<CadReloadReport>,
    },
    #[error("{entity} index {index} out of range (valid range is 0..={len})")]
    IndexOutOfRange {
        entity: &'static str,
        index: usize,
        len: usize,
    },
    #[error("operation '{op_id}' not found in project")]
    OperationNotFound { op_id: String },
}
