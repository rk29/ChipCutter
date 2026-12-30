//! Driver-neutral request & capture DTOs for real CLI subcommand coverage across
//! `sketch`, `tools`, `setup`, `op`, `workholding`, `transform-model`, `project`,
//! `keepout`, `posts`, `machines`, `generate`, `advisor`, `reach`, `inspect`,
//! `verify-gcode`, `validate`, `simulate`, `build`, `reload-step`, and `bundle`.

use crate::steps::params::{
    CliInspectFormatKind, CliOpStrategyFamily, CliProfileDomain, CliStockMode, CliTransformScope,
    WorkholdingFixtureKind, WorkholdingWizardKind,
};

/// Focused atomic CLI action dispatched through [`crate::driver::BddDriver::cli_run_command_coverage_action`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CliCommandCoverageAction {
    // ── Sketches & Tools ──
    SketchCreateSetupXy,
    SketchAuthorPrimitives,
    SketchMoveEntity,
    SketchSetConstruction,
    SketchRemoveEntity,
    SketchExtractAlignedFeatures,
    SketchRejectInvalidParams,
    SketchRejectMisalignedSideFace,
    ToolsProjectAddDovetail,
    ToolsProjectEditFlat { diameter_mm: f64, flutes: u32 },
    ToolsGlobalSeedFlat,
    ToolsGlobalAdd,
    ToolsGlobalListPreferred,
    ToolsGlobalDuplicate,
    ToolsGlobalRemove,
    ToolsRejectInvalidAndDuplicate,
    ToolsPresetAddManual,
    ToolsPresetAddDerived,
    ToolsPresetOverwriteManual { rpm: u32 },
    ToolsPresetDeleteDerived,
    ToolsCalcRadialChipThinning,
    ToolsCalcRejectInvalidParams,
    ToolsMatchPresetMaterial,
    ToolsImportFusionLibrary,
    // ── Setup, Transforms, Operations, Workholding ──
    SetupConfigureStock(CliStockMode),
    SetupProbeWcsDatumPin,
    SetupAlignWcsToModelFace,
    SetupCarryoverLink,
    SetupCarryoverClear,
    SetupRejectInvalidStockAndWcs,
    SetupEnableIndexedRotary,
    SetupDisableRotary,
    SetupSetPostGrbl,
    SetupRestrictTargetBodies,
    SetupClearTargetBodies,
    TransformAtScope(CliTransformScope),
    TransformRejectNonRigidSetup,
    OpAddStrategyFamily(CliOpStrategyFamily),
    OpEditStrategyFamily(CliOpStrategyFamily),
    OpSelectCadAndSketch,
    OpSuppressSingle,
    OpDuplicateSingle,
    OpReorderSingle,
    OpRemoveSingle,
    OpRejectInvalidInputs,
    WorkholdingAddParametricKind(WorkholdingFixtureKind),
    WorkholdingRemoveParametricKind(WorkholdingFixtureKind),
    WorkholdingPlatePinAndClamp,
    WorkholdingRunWizard(WorkholdingWizardKind),
    WorkholdingRejectInvalidInputs,
    // ── Project, Keepout, Profiles, Pipeline ──
    ProjectNewPure2d,
    ProjectSetPropertiesMaterial,
    ProjectCanonicalSave,
    ProjectMachineSwapDryRun,
    ProjectMachineSwapApply,
    KeepoutAddBox,
    KeepoutEditClearance { radial_clearance_mm: f64 },
    KeepoutApplyToSetup,
    KeepoutRemoveBox,
    ProfileCustomSeedCloned(CliProfileDomain),
    ProfileCustomSeedExported(CliProfileDomain),
    ProfileCustomClone(CliProfileDomain),
    ProfileCustomEdit(CliProfileDomain),
    ProfileCustomExport(CliProfileDomain),
    ProfileCustomDelete(CliProfileDomain),
    ProfileCustomImport(CliProfileDomain),
    ProfileRejectBuiltinEdit(CliProfileDomain),
    ProfileRejectBuiltinDelete(CliProfileDomain),
    PipelineFilteredGenerateClData,
    PipelineInspectFormat(CliInspectFormatKind),
    PipelineAdvisorStrictCheck,
    PipelineAdvisorAutoFix,
    PipelineReachAnalysis,
    PipelineVerifyGcodeOptions,
    PipelineVerifyGcodeStrictCrash,
    PipelineValidatePhysicsPass,
    PipelineValidateRejectMissingTool,
    PipelineValidateRejectStrictPhysics,
    PipelineSimulateTriDexel,
    PipelineSimulateHeightmap,
    PipelineBuildMultiSetupCarryover,
    PipelineReloadStepInPlace,
    PipelineBundleSeedPacked,
    PipelineBundlePack,
    PipelineBundleUnpack,
}

/// Focused single-scenario outcome returned from [`crate::driver::BddDriver::cli_run_command_coverage_action`].
#[derive(Debug, Clone)]
pub enum CliCommandCoverageOutcome {
    Seeded,
    SketchPrimitives(CliR2SketchPrimitivesOutcome),
    SketchEdit(CliR2SketchEditOutcome),
    SketchExtract(CliR2SketchExtractOutcome),
    SketchInvalidParams(CliR2RejectBatchOutcome),
    SketchMisaligned(CliR2SketchMisalignedOutcome),
    ToolsProjectEdit(CliR2ToolsProjectEditOutcome),
    ToolsGlobalCrud(CliR2ToolsGlobalCrudOutcome),
    ToolsRejectInvalid(CliR2RejectBatchOutcome),
    PresetsCrud(CliR2PresetsCrudOutcome),
    CalcThinning(CliR2CalcThinningOutcome),
    CalcRejectInvalid(CliR2RejectBatchOutcome),
    MatchPreset(CliR2MatchPresetOutcome),
    FusionImport(CliR2FusionImportOutcome),
    StockMode(CliR2StockModeRecord),
    WcsPinAlign(CliR2WcsPinAlignOutcome),
    CarryoverLinkClear(CliR2CarryoverOutcome),
    SetupRejectInvalid(CliR2RejectBatchOutcome),
    RotaryPostBodies(CliR2RotaryBodiesPart),
    TransformScope(CliR2TransformScopeRecord),
    TransformNonRigidReject(CliR2RejectBatchOutcome),
    OpStrategyFamily(CliR2OpFamilyOutcome),
    OpSelectBind(CliR2OpSelectOutcome),
    OpLifecycle(CliR2OpLifecycleOutcome),
    OpRejectInvalid(CliR2RejectBatchOutcome),
    WorkholdingFixture(CliR2FixtureKindOutcome),
    WorkholdingPlate(CliR2PlateAssemblyOutcome),
    WorkholdingWizard(CliR2WizardOutcome),
    WorkholdingRejectInvalid(CliR2RejectBatchOutcome),
    ProjectLifecycle(CliR2ProjectLifecycleOutcome),
    MachineSwap(CliR2MachineSwapOutcome),
    KeepoutLifecycle(CliR2KeepoutLifecycleOutcome),
    ProfileRoundTrip(CliR2ProfileRoundTripOutcome),
    ProfileBuiltinReject(CliR2ProfileBuiltinRejectOutcome),
    FilteredGenerateCl(CliR2FilteredGenerateOutcome),
    InspectFormats(CliR2InspectFormatsOutcome),
    AdvisorFix(CliR2AdvisorFixOutcome),
    ReachAnalysis(CliR2ReachOutcome),
    VerifyGcodePositive(CliR2VerifyGcodePositiveOutcome),
    VerifyGcodeCrash(CliR2VerifyGcodeCrashOutcome),
    ValidatePhysicsPass(CliR2ValidatePassOutcome),
    ValidateRejections(CliR2RejectBatchOutcome),
    SimulateMetrology(CliR2SimulateMetrologyOutcome),
    CarryoverBuild(CliR2CarryoverBuildOutcome),
    ReloadStep(CliR2ReloadStepOutcome),
    BundleRoundTrip(CliR2BundleRoundTripOutcome),
}

// ── Focused Single-Scenario Outcomes ─────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2RejectBatchOutcome {
    pub rejected_count: usize,
    pub expected_count: usize,
    pub all_messages_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchPrimitivesOutcome {
    pub sketch_id: String,
    pub entity_count: usize,
    pub region_count: usize,
    pub hole_count: usize,
    pub json_valid: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchEditOutcome {
    pub moved_entity_id: String,
    pub position_updated: bool,
    pub construction_toggled: bool,
    pub removed_entity_id: String,
    pub entity_absent: bool,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchExtractOutcome {
    pub aligned: bool,
    pub extracted_feature_count: usize,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchMisalignedOutcome {
    pub exited_nonzero: bool,
    pub aligned_flag: Option<bool>,
    pub error_kind: String,
    pub human_failed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ToolsProjectEditOutcome {
    pub added_tool_ids: Vec<String>,
    pub edited_tool_id: String,
    pub persisted_diameter_mm: f64,
    pub persisted_flutes: u32,
    pub inspect_human_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ToolsGlobalCrudOutcome {
    pub preferred_count: usize,
    pub tool_listed: bool,
    pub tool_absent: bool,
    pub duplicate_succeeded: bool,
    pub remove_succeeded: bool,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2PresetsCrudOutcome {
    pub manual_preset_id: String,
    pub derived_preset_id: String,
    pub preset_present: bool,
    pub preset_absent: bool,
    pub persisted_rpm: f64,
    pub overwrite_succeeded: bool,
    pub deleted_preset_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2CalcThinningOutcome {
    pub narrow_rpm: f64,
    pub narrow_feed_mm_min: f64,
    pub narrow_thinning_active: bool,
    pub narrow_multiplier: f64,
    pub wide_thinning_active: bool,
    pub wide_multiplier: f64,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2MatchPresetOutcome {
    pub human_match_non_empty: bool,
    pub resolved_preset_present: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2FusionImportOutcome {
    pub imported_tool_count: usize,
    pub imported_preset_count: usize,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2WcsPinAlignOutcome {
    pub setup_id: String,
    pub probed_pin_datum_present: bool,
    pub alignment_updated: bool,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2CarryoverOutcome {
    pub link_succeeded: bool,
    pub carryover_linked_to_setup0: bool,
    pub clear_succeeded: bool,
    pub carryover_cleared_in_project: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2OpFamilyOutcome {
    pub family: String,
    pub op_id: String,
    pub strategy_added: bool,
    pub edit_json_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2OpSelectOutcome {
    pub cad_selection_succeeded: bool,
    pub sketch_selection_succeeded: bool,
    pub selection_persisted: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2OpLifecycleOutcome {
    pub suppress_succeeded: bool,
    pub op_suppressed_in_project: bool,
    pub duplicate_succeeded: bool,
    pub dup_present_in_project: bool,
    pub reorder_succeeded: bool,
    pub op_first_in_project: bool,
    pub remove_succeeded: bool,
    pub duplicate_removed_in_project: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2FixtureKindOutcome {
    pub kind: String,
    pub fixture_id: String,
    pub listed_in_setup: bool,
    pub remaining_fixture_count: usize,
    pub removed_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2PlateAssemblyOutcome {
    pub fixture_id: String,
    pub pin_id: String,
    pub clamp_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2WizardOutcome {
    pub wizard: String,
    pub pin_count: usize,
    pub setup2_id: String,
    pub fixed_jaw_triangles: usize,
    pub stl_files_exist: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ProjectLifecycleOutcome {
    pub pure_2d: bool,
    pub material_id: String,
    pub schema_version: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2MachineSwapOutcome {
    pub dry_run_human_non_empty: bool,
    pub target_machine_id: String,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2KeepoutLifecycleOutcome {
    pub created_keepout_id: String,
    pub keepout_present: bool,
    pub radial_clearance_mm: f64,
    pub applied_setup_id: String,
    pub removed_keepout_id: String,
    pub keepout_absent: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ProfileRoundTripOutcome {
    pub domain: String,
    pub clone_action: String,
    pub edit_action: String,
    pub export_action: String,
    pub delete_action: String,
    pub import_action: String,
    pub profile_listed: bool,
    pub profile_absent: bool,
    pub exported_file_exists: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ProfileBuiltinRejectOutcome {
    pub domain: String,
    pub edit_rejected: bool,
    pub delete_rejected: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2FilteredGenerateOutcome {
    pub passed: bool,
    pub cl_schema_version: u64,
    pub cl_operation_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2InspectFormatsOutcome {
    pub inspected_kind: String,
    pub step_kind: String,
    pub mesh_kind: String,
    pub vector_kind: String,
    pub imperial_human_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2AdvisorFixOutcome {
    pub strict_check_failed: bool,
    pub strict_human_non_empty: bool,
    pub applied_fix_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ReachOutcome {
    pub setup_id: String,
    pub tool_diameter_mm: f64,
    pub oversized_tool_human_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2VerifyGcodePositiveOutcome {
    pub bounds_passed: bool,
    pub cyl_passed: bool,
    pub stl_exported: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2VerifyGcodeCrashOutcome {
    pub exited_nonzero: bool,
    pub human_output_non_empty: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ValidatePassOutcome {
    pub human_passed_banner: bool,
    pub human_physics_section: bool,
    pub json_passed: bool,
    pub json_physics_present: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SimulateMetrologyOutcome {
    pub tridexel_ray_hits: usize,
    pub heightmap_ray_hits: usize,
    pub smooth_preview_present: bool,
    pub surface_finish_present: bool,
    pub stock_stl_exists: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2CarryoverBuildOutcome {
    pub build_succeeded_banner: bool,
    pub summary_file_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ReloadStepOutcome {
    pub human_banner_present: bool,
    pub json_passed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2BundleRoundTripOutcome {
    pub pack_banner_present: bool,
    pub unpack_banner_present: bool,
    pub unpacked_setup_count: usize,
    pub expected_setup_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2StockModeRecord {
    pub mode: String,
    pub configured_ok: bool,
    pub persisted_kind_matches: bool,
    pub human_and_json_ok: bool,
    pub stock_transform_applied: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2RotaryBodiesPart {
    pub rotary_modes_verified: usize,
    pub rotary_indexed_enabled: bool,
    pub rotary_disabled: bool,
    pub rotary_axes_and_unwinds_ok: bool,
    pub set_post_human_and_json_ok: bool,
    pub target_bodies_restricted_to_0: bool,
    pub target_bodies_empty: bool,
    pub target_bodies_set_and_cleared_ok: bool,
    pub rotary_invalid_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2TransformScopeRecord {
    pub scope: String,
    pub applied_ok: bool,
    pub persisted_matches: bool,
    pub human_or_json_ok: bool,
    pub non_rigid_setup_rejected: bool,
}
