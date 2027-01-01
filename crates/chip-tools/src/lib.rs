//! Tool geometry, per-material cutting presets, coupled SFM/chipload calculator,
//! `.tools.toml` persistence, and Fusion 360 JSON / `.tools` importer (`chip-tools`).

pub mod builtin;
pub mod caliper;
pub mod commands;
pub(crate) mod envelope;
pub(crate) mod feeds_speeds;
#[cfg(feature = "fusion-import")]
pub(crate) mod fusion_import;
pub(crate) mod materials;
pub(crate) mod model;
#[cfg(feature = "user-config")]
pub mod preset_store;
pub mod profile_ref;
pub(crate) mod storage;
pub(crate) mod thread_tables;

pub use builtin::{
    default_starter_tool_library, starter_dovetail_60deg_12mm, starter_lollipop_6mm,
    starter_tslot_12mm, starter_undercut_tools,
};
pub use caliper::{
    AxialProfileProbe, CutterProfileZone, HolderStepEntry, ToolCaliperError, ToolProfileReport,
    inspect_tool_profile,
};
pub use commands::{
    ToolLibraryCommand, ToolLibraryError, ToolLibraryOutcome, ToolLibrarySession,
    validate_cutting_preset,
};
pub use envelope::{
    AnalyticCutterEnvelope, CutterEnvelopeShape, HolderProfile, ProfileExtent, ProfileStation,
    ProfileZone, ToolAssemblyEnvelope, ToolAssemblyPart,
};
pub use feeds_speeds::{
    ChipThinningHint, CuttingPreset, SurfaceCutFlags, SurfaceFinishEstimate,
    SurfaceSpeedPresetSpec, chipload_from_feed, classify_surface_cut,
    compute_adaptive_thinning_feed, compute_radial_chip_thinning, effective_chipload_mm_tooth,
    effective_cutting_speed_m_min, estimate_surface_finish, feed_from_chipload,
    rpm_from_surface_speed, surface_speed_from_rpm,
};
#[cfg(feature = "fusion-import")]
pub use fusion_import::{
    FusionImportError, FusionImportReport, MAX_FUSION_JSON_BYTES, import_fusion_library_bytes,
    import_fusion_library_path,
};
pub use materials::{
    ACETAL_DELRIN_ID, ACRYLIC_PMMA_ID, ALUMINUM_6061_T6_ID, ALUMINUM_6063_T5_ID,
    ALUMINUM_7075_T6_ID, AUTO_MATERIAL_PRESET_ID, BRASS_C360_ID, CUSTOM_WORKPIECE_MATERIAL_ID,
    DEFAULT_WORKPIECE_MATERIAL_ID, EPOXY_TOOLING_BOARD_ID, G10_CARBON_FIBER_ID,
    HARDWOOD_PLYWOOD_ID, HDPE_PLASTIC_ID, MACHINABLE_WAX_ID, MDF_ID, MILD_STEEL_1018_ID,
    MaterialCategory, PresetMatchQuality, PresetMatchResult, ProjectMaterialSelection,
    WorkpieceMaterialProfile, builtin_workpiece_material_by_id, builtin_workpiece_materials,
    derive_preset_for_material, evaluate_preset_match, infer_material_id_for_preset,
    is_auto_material_preset_id, match_best_preset_for_material, match_best_preset_with_quality,
    resolve_workpiece_material,
};
pub use model::{
    CHAMFER_INCLUDED_ANGLE_DEG_RANGE, CoolantMode, CutterGeometry, CutterKind,
    DOVETAIL_SIDE_ANGLE_DEG_RANGE, DRILL_POINT_ANGLE_DEG_RANGE, SPINDLE_RPM_RANGE,
    SpindleDirection, TAPER_ANGLE_DEG_RANGE, THREAD_ANGLE_DEG_RANGE, Tool, ToolId,
    ToolValidationError, is_exact_tool_match, rank_replacement_tools,
};
pub use profile_ref::{
    MACHINE_FILE_SUFFIX, MachineRef, POST_FILE_SUFFIX, PostProfileRef, ProfileRefError,
    TOOLS_FILE_SUFFIX, lexically_normalize_profile_path, resolve_contained_profile_path,
    validate_explicit_profile_file_arg, validate_explicit_tools_file_arg,
    validate_machine_relative_post_file_path, validate_preset_id_not_path,
    validate_relative_profile_file_path, validate_relative_tools_file_path,
};
pub use storage::{
    ToolLibrary, ToolStorageError, load_user_global_tool_library_from,
    save_user_global_tool_library_to,
};
#[cfg(feature = "user-config")]
pub use storage::{
    default_global_tool_library_path, load_or_default_global_library,
    load_user_global_tool_library, save_user_global_tool_library,
};
pub use thread_tables::{
    ThreadSpecEntry, ThreadStandardKind, find_thread_spec, iso60_pitch_diameter_mm,
    suggest_thread_for_hole_diameter, thread_specs_for_standard,
};
