//! Driver-neutral request & capture DTOs for Phase 45 Wave 2.5 Remediation `p45-r2`
//! real CLI subcommand coverage across `sketch`, `tools`, `setup`, `op`, `workholding`,
//! `transform-model`, `project`, `keepout`, `posts`, `machines`, `generate`, `advisor`,
//! `reach`, `inspect`, and `verify-gcode`.

use std::collections::BTreeSet;

use crate::steps::params::{CliProfileDomain, CliStockMode, CliTransformScope};

/// Atomic CLI action dispatched through [`crate::driver::BddDriver::cli_run_r2_action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliR2Action {
    SketchCreateLayers,
    SketchAddEntities,
    SketchEditInspectExtract,
    SketchInvalidAndMisaligned,
    ToolsAllGeometriesAndGlobal,
    ToolsPresetsAuthorAndDelete,
    ToolsCalcMatchAndFusion,
    SetupConfigureStock(CliStockMode),
    SetupConfigureWcsAndCarryover,
    SetupRotaryAndTargetBodies,
    TransformAtScope(CliTransformScope),
    OpAddEditAllStrategies,
    OpSelectAndLifecycle,
    WorkholdingParametricFixtures,
    WorkholdingPlateAndWizards,
    ProjectLifecycleAndMachineSwap,
    KeepoutAuthorAndApply,
    ProfileManage(CliProfileDomain),
    PipelineGenerateAndInspect,
    PipelineAdvisorReachVerify,
    PipelineValidatePhysics,
    PipelineSimulateBuildReloadBundle,
}

/// Outcome returned from [`crate::driver::BddDriver::cli_run_r2_action`].
#[derive(Debug, Clone)]
pub enum CliR2Outcome {
    SketchLayers(CliR2SketchLayersPart),
    SketchEntities(CliR2SketchEntitiesPart),
    SketchEditExtract(CliR2SketchEditExtractPart),
    SketchErrors(CliR2SketchErrorsCapture),
    ToolGeometries(CliR2ToolGeometriesCapture),
    Presets(CliR2PresetsPart),
    CalcMatchFusion(CliR2CalcMatchFusionPart),
    StockMode(CliR2StockModeRecord),
    WcsCarryover(CliR2WcsCarryoverPart),
    RotaryBodies(CliR2RotaryBodiesPart),
    TransformScope(CliR2TransformScopeRecord),
    OpStrategies(CliR2OpStrategiesPart),
    OpSelectLifecycle(CliR2OpSelectLifecyclePart),
    WorkholdingParametric(CliR2WorkholdingParametricPart),
    WorkholdingPlateWizards(CliR2WorkholdingPlateWizardsPart),
    ProjectManage(CliR2ProjectManagePart),
    KeepoutManage(CliR2KeepoutManagePart),
    ProfileDomain(CliR2ProfileDomainRecord),
    PipelineGenInspect(CliR2PipelineGenInspectPart),
    PipelineAdvisorReachVerify(CliR2PipelineAdvisorReachVerifyPart),
    ValidatePhysics(CliR2ValidatePhysicsPart),
    SimBuildReloadBundle(CliR2SimBuildReloadBundlePart),
}

// ── Scenario 1: Sketch Authoring ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchLayersPart {
    pub setup_xy_sketch_id: String,
    pub planar_face_sketch_id: String,
    pub plane_refs_created: usize,
    pub human_output_non_empty: bool,
    pub json_output_valid: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchEntitiesPart {
    pub added_entity_kinds: BTreeSet<String>,
    pub entity_count: usize,
    pub region_count: usize,
    pub hole_count: usize,
    pub human_and_json_ok: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchEditExtractPart {
    pub moved_entity_kinds: usize,
    pub reordered_entity_ok: bool,
    pub construction_toggled_ok: bool,
    pub removed_entity_ok: bool,
    pub rebuilt_single_and_all_ok: bool,
    pub list_human_and_json_ok: bool,
    pub inspect_human_and_json_ok: bool,
    pub extracted_feature_count: usize,
    pub extract_human_and_json_ok: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchAuthoringCapture {
    pub layers: Option<CliR2SketchLayersPart>,
    pub entities: Option<CliR2SketchEntitiesPart>,
    pub edit_extract: Option<CliR2SketchEditExtractPart>,
}

// ── Scenario 2: Sketch Validation Errors & Misalignment ──────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2SketchErrorsCapture {
    pub rejected_error_cases: usize,
    pub expected_error_cases: usize,
    pub misaligned_json_flagged: bool,
    pub misaligned_human_failed: bool,
    pub all_messages_non_empty: bool,
}

// ── Scenario 3: Tool Geometries & Global Library ─────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2ToolGeometriesCapture {
    pub added_geometry_types: BTreeSet<String>,
    pub edited_geometry_groups: usize,
    pub global_library_crud_ok: bool,
    pub preferred_filter_ok: bool,
    pub human_and_json_outputs_ok: bool,
    pub invalid_type_rejected: bool,
    pub duplicate_id_rejected: bool,
}

// ── Scenario 4: Presets, Calc, Match-Preset, Fusion Import ───────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2PresetsPart {
    pub manual_presets_saved: usize,
    pub derived_presets_saved: usize,
    pub preset_overwritten_ok: bool,
    pub preset_deleted_ok: bool,
    pub human_and_json_ok: bool,
    pub rejected_invalid_cases: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2CalcMatchFusionPart {
    pub calc_sfm_chipload_ok: bool,
    pub calc_rpm_feed_ok: bool,
    pub calc_thinning_active_boosted: bool,
    pub calc_thinning_inactive_unity: bool,
    pub calc_human_and_json_ok: bool,
    pub calc_errors_rejected: usize,
    pub match_preset_project_and_global_ok: bool,
    pub match_preset_derived_fallback_ok: bool,
    pub fusion_imported_tool_count: usize,
    pub fusion_imported_preset_count: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2PresetsCalcFusionCapture {
    pub presets: Option<CliR2PresetsPart>,
    pub calc_match_fusion: Option<CliR2CalcMatchFusionPart>,
}

// ── Scenario 5: Setup Stock Modes, WCS, Carryover ────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2StockModeRecord {
    pub mode: String,
    pub configured_ok: bool,
    pub persisted_kind_matches: bool,
    pub human_and_json_ok: bool,
    pub stock_transform_applied: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2WcsCarryoverPart {
    pub wcs_slots_verified: usize,
    pub box_anchors_verified: usize,
    pub feature_origins_verified: usize,
    pub fixture_pin_origin_verified: bool,
    pub orientation_modes_verified: usize,
    pub carryover_set_and_cleared_ok: bool,
    pub invalid_inputs_rejected: usize,
    pub human_and_json_ok: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2StockWcsCapture {
    pub stock_modes: Vec<CliR2StockModeRecord>,
    pub wcs_carryover: Option<CliR2WcsCarryoverPart>,
}

// ── Scenario 6: Setup Rotary, Model Pose, Part Placement, Transform-Model ────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2RotaryBodiesPart {
    pub rotary_modes_verified: usize,
    pub rotary_axes_and_unwinds_ok: bool,
    pub set_post_human_and_json_ok: bool,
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

#[derive(Debug, Clone, Default)]
pub struct CliR2RotaryPoseTransformCapture {
    pub rotary_bodies: Option<CliR2RotaryBodiesPart>,
    pub transforms: Vec<CliR2TransformScopeRecord>,
}

// ── Scenario 7: Operations All Strategies, Flags, Selections, Lifecycle ──────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2OpStrategiesPart {
    pub added_strategy_count: usize,
    pub heights_and_passes_verified: bool,
    pub boundaries_and_tabs_verified: bool,
    pub rest_and_feed_opt_verified: bool,
    pub rotary_op_modes_verified: bool,
    pub json_patches_and_overrides_cleared: bool,
    pub invalid_op_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2OpSelectLifecyclePart {
    pub cad_face_edge_hole_bound: bool,
    pub sketch_specs_bound: usize,
    pub list_and_inspect_human_json_ok: bool,
    pub suppress_duplicate_reorder_remove_ok: bool,
    pub invalid_selection_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2OperationsCapture {
    pub strategies: Option<CliR2OpStrategiesPart>,
    pub select_lifecycle: Option<CliR2OpSelectLifecyclePart>,
}

// ── Scenario 8: Workholding Fixtures, Plate, Wizards ─────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2WorkholdingParametricPart {
    pub fixture_kinds_added: BTreeSet<String>,
    pub list_human_and_json_ok: bool,
    pub remove_human_and_json_ok: bool,
    pub invalid_workholding_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2WorkholdingPlateWizardsPart {
    pub plate_presets_verified: usize,
    pub pin_and_clamp_snapped_ok: bool,
    pub flip_jig_wizard_ok: bool,
    pub plate_flip_wizard_ok: bool,
    pub soft_jaws_setup_and_stl_ok: bool,
    pub human_and_json_ok: bool,
    pub invalid_plate_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2WorkholdingWizardsCapture {
    pub parametric: Option<CliR2WorkholdingParametricPart>,
    pub plate_wizards: Option<CliR2WorkholdingPlateWizardsPart>,
}

// ── Scenario 9: Project Lifecycle, Machine Swap, Keepout ─────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2ProjectManagePart {
    pub created_3d_and_pure_2d_ok: bool,
    pub info_human_and_json_ok: bool,
    pub set_properties_ok: bool,
    pub swap_machine_dry_run_and_apply_ok: bool,
    pub model_add_list_remove_ok: bool,
    pub canonical_save_ok: bool,
    pub invalid_project_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2KeepoutManagePart {
    pub added_box_and_geom_keepouts: bool,
    pub edited_and_cleared_ok: bool,
    pub linked_unlinked_applied_ok: bool,
    pub list_and_remove_human_json_ok: bool,
    pub invalid_keepout_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ProjectKeepoutCapture {
    pub project: Option<CliR2ProjectManagePart>,
    pub keepout: Option<CliR2KeepoutManagePart>,
}

// ── Scenario 10: Posts & Machines Custom Profiles ────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2ProfileDomainRecord {
    pub domain: String,
    pub list_and_inspect_human_json_ok: bool,
    pub cloned_ok: bool,
    pub edited_all_fields_ok: bool,
    pub exported_and_imported_ok: bool,
    pub deleted_ok: bool,
    pub builtin_edit_and_delete_rejected: bool,
    pub invalid_flag_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ProfilesCapture {
    pub records: Vec<CliR2ProfileDomainRecord>,
}

// ── Scenario 11: Generate Filter/CL, Inspect, Advisor, Reach, Verify-Gcode ───────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2PipelineGenInspectPart {
    pub filtered_generate_passed: bool,
    pub emitted_cl_bundle_valid: bool,
    pub suppressed_op_reported: bool,
    pub generate_filter_errors_rejected: usize,
    pub inspect_step_mesh_vector_ok: bool,
    pub measure_faces_and_units_ok: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2PipelineAdvisorReachVerifyPart {
    pub advisor_check_strict_failed_on_aggressive: bool,
    pub advisor_fix_applied_count: usize,
    pub advisor_fix_human_and_json_ok: bool,
    pub reach_tool_op_default_ok: bool,
    pub reach_human_and_json_ok: bool,
    pub verify_gcode_box_bounds_cyl_ok: bool,
    pub verify_gcode_tool_specs_and_lib_ok: bool,
    pub verify_gcode_human_warnings_and_errors_ok: bool,
    pub invalid_pipeline_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2PipelineVerifyCapture {
    pub gen_inspect: Option<CliR2PipelineGenInspectPart>,
    pub advisor_reach_verify: Option<CliR2PipelineAdvisorReachVerifyPart>,
}

// ── Scenario 12: Validate, Simulate, Build, Reload-Step, Bundle ──────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct CliR2ValidatePhysicsPart {
    pub human_generate_physics_ok: bool,
    pub json_physics_ok: bool,
    pub strict_physics_rejected_aggressive: bool,
    pub invalid_project_validation_failed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2SimBuildReloadBundlePart {
    pub tridexel_oblique_probe_and_human_metrics_ok: bool,
    pub heightmap_oblique_probe_and_json_ok: bool,
    pub initial_stock_from_part_ok: bool,
    pub all_setups_carryover_human_ok: bool,
    pub filtered_and_carryover_builds_ok: bool,
    pub reload_step_inplace_human_and_json_ok: bool,
    pub bundle_pack_and_unpack_ok: bool,
    pub invalid_sim_and_build_inputs_rejected: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CliR2ValidateSimBundleCapture {
    pub validate_physics: Option<CliR2ValidatePhysicsPart>,
    pub sim_build_reload_bundle: Option<CliR2SimBuildReloadBundlePart>,
}
