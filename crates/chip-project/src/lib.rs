//! Project document state, deterministic `.chip.toml` serialization, CAD SHA-256 verification,
//! project invariant validation, and instant Undo/Redo history (`chip-project`).

pub mod backplot;
pub(crate) mod bundle;
pub(crate) mod cache;
pub mod commands;
pub(crate) mod dispatcher;
pub(crate) mod document;
pub(crate) mod history;
pub(crate) mod mutations;
pub(crate) mod nesting;
pub(crate) mod patterns;
pub(crate) mod pipeline;
pub(crate) mod placement;
pub mod query;
pub(crate) mod reload;
pub(crate) mod session;
pub(crate) mod toml_io;
pub(crate) mod validation;
pub(crate) mod wizards;

pub use backplot::{
    BackplotReport, BackplotRequest, BackplotResolvedStock, BackplotStockSource, BackplotStockSpec,
    BackplotToolBinding, BackplotToolResolution, BackplotToolSource, resolve_backplot_stock,
    resolve_backplot_tools, run_gcode_backplot, validate_backplot_machine_limits,
};
pub use bundle::{
    BundleError, ChipzExportSummary, ChipzPackOptions, MAX_CHIPZ_ENTRIES, TempExtractGuard,
    compose_setup_cad_document, create_private_temp_extract_dir, export_chipz_bundle,
    external_or_suspicious_assets_referenced, is_chipz_path, load_primary_cad_for_project,
    load_project_or_chipz, load_project_part_cads, pack_chipz_bundle_bytes,
    pack_chipz_bundle_with_options, unpack_chipz_bundle, unpack_chipz_bytes,
};
pub use cache::{
    OperationInputHash, ToolpathCache, compute_operation_input_hash,
    compute_setup_carryover_digest, hash_serde, op_needs_in_setup_rotary_carryover,
    resolve_upstream_rest_op_indices,
};
pub use chip_fixtures::{
    BUILTIN_ASSET_URI_SCHEME, BUILTIN_SAMPLE_URI_PREFIX, builtin_sample_asset_filename,
    builtin_sample_asset_uri, format_builtin_sample_uri, is_builtin_asset_uri,
    is_builtin_sample_uri, is_valid_builtin_sample_uri, parse_builtin_sample_uri,
    resolve_builtin_sample_asset_bytes,
};
pub use dispatcher::{
    BatchGenerationReport, GenerationProgressSnapshot, JobDispatcher, format_exec_duration,
    generate_project_blocking, generate_project_blocking_in_dir,
    generate_project_blocking_with_parts,
};
pub use document::{
    MachineToolSwapPlan, MachineToolSwapSummary, ModelEntry, ModelRole, ProjectDocument,
    ProjectPresetMatchSummary, ToolSwapChoice, compute_sha256_hex,
    effective_placements_for_setup_parts, is_flatpak_document_portal_path,
    load_model_entry_cad_doc_from_project, load_raw_model_entry_cad_doc_from_project,
    portable_model_path, read_project_asset_bytes, resolve_model_path,
    seed_setup_part_placements_for_parts, setup_requires_volumetric_sim,
};
pub use history::UndoHistory;
pub use mutations::{
    QuickFixturePreset, add_block123_fixture_in_setup, add_fixture_plate_in_setup,
    add_fixture_preset_in_setup, add_parallels_fixture_in_setup, add_plate_clamp,
    add_plate_dowel_pin, add_rotary_module_fixture_in_setup, add_sketch_entity_preset_in_project,
    add_vblock_fixture_in_setup, add_vise_preset_in_setup, apply_fixture_plate_workflow_plan,
    apply_flip_jig_plan, apply_soft_jaw_plan, create_and_link_shared_avoid,
    detach_shared_avoid_to_local, duplicate_fixture_in_setup, duplicate_sketch_entity_in_sketch,
    duplicate_sketch_in_project, insert_block123_fixture_in_setup,
    insert_parallels_fixture_in_setup, insert_vblock_fixture_in_setup, insert_vise_preset_in_setup,
    invalidate_changed_rest_dependents, mark_ops_dirty_with_rest,
    mark_shared_avoid_dependents_dirty, mark_sketch_dependent_ops_dirty,
    move_avoid_region_to_slot_in_project, move_fixture_to_slot_in_project,
    move_sketch_entity_to_slot_in_project, move_sketch_to_slot_in_project,
    next_shared_avoid_id_and_name, next_unique_setup_id_with_base, next_work_offset_slot,
    pick_flat_endmill_id, pick_pin_tool, promote_local_avoid_to_shared,
    remap_index_after_slot_move, remove_plate_hardware, set_shared_avoid_for_all_setup_ops,
    snapshot_rest_upstream_ids, toggle_shared_avoid_link, update_plate_clamp,
    update_plate_dowel_pin,
};
pub use nesting::{NestError, SHEET_NEST_PATTERN_ID, nest_setup_sheet};
pub use patterns::{
    PartPatternReport, PatternError, RemovePatternReport, apply_part_pattern, next_pattern_id,
    rebuild_pattern_placements, remove_part_pattern,
};
pub use pipeline::{
    AllSetupsSimRequest, BatchExportSummary, BatchSetupExportItem, ReadySetupOperation,
    SetupPostRequest, SetupSimRequest, build_post_fixture_datum, collect_ready_setup_operations,
    compute_in_setup_carryover_stock_with_parts, compute_setup_carryover_stock_with_parts,
    export_all_setups_to_dir, kinematics_for_post_profile, post_process_project_setup,
    resolve_kinematics_for_key, resolve_setup_kinematics, simulate_all_setups,
    simulate_all_setups_with_parts, simulate_project_setup, simulate_project_setup_with_parts,
};
pub use placement::{
    AlignPartsReport, ArrangePartsOptions, ArrangePartsReport, ArrangedPartSummary, PartAlignMode,
    PlacementError, SetupArrangeMode, ZGroundMode, align_setup_parts, arrange_setup_parts,
    parse_part_key_selector, parse_part_selector,
};
pub use query::{
    Block123ClearanceReadout, ClampClearanceReadout, FlipJigDowelReadout,
    ParallelsClearanceReadout, PartInstancePoseSummary, PartPairGap, ProjectQuery, QueryContext,
    QueryError, QueryOutcome, SetupClearanceReport, SetupFixtureSummary, SetupInspectionReport,
    SetupRotaryInspection, SetupToolpathSummaryReport, StockBorderMargins, VBlockClearanceReadout,
    ViseClearanceReadout,
};
pub use reload::{CadReloadReport, OperationReloadOutcome, rebind_project_to_reloaded_cad};
pub use session::{
    CommandError, CommandOutcome, ProjectCommand, ProjectSession, SelectionEditMode,
    SelectionTarget,
};
pub use toml_io::ProjectIoError;
pub use validation::{
    DiagnosticSeverity, ProjectMachinabilityReport, ProjectValidationReport, ValidationDiagnostic,
    analyze_project_machinability, evaluate_operation_machinability, evaluate_setup_machinability,
    validate_project, validate_project_with_machine, validate_project_with_machine_and_parts,
    validate_project_with_parts, validate_setup_machine_limits,
};
pub use wizards::{
    FixturePlateApplyReport, FixturePlateWorkflowConfig, FixturePlateWorkflowPlan, FlipAxis,
    FlipJigConfig, FlipJigPinCount, FlipJigPlan, STANDARD_PIN_DIAMETERS_MM, SoftJawBoltPattern,
    SoftJawConfig, SoftJawOutputMode, SoftJawPlan, build_fixture_plate_workflow,
    build_soft_jaw_plan, build_two_sided_flip_jig, extract_part_silhouette_2d, is_valid_dowel_hole,
    mirror_grid_coord,
};
