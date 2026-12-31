//! Shared `BddDriver` trait-method delegation macros eliminating 4x identical
//! `fn foo(...) { self.foo_impl(...) }` forwarding boilerplate across
//! `InProcessDriver`, `CliDriver`, `McpDriver`, and `GuiDriver`.

macro_rules! delegate_fns {
    ($($(#[$meta:meta])* fn $name:ident => $target:ident ($($arg:ident : $ty:ty),* $(,)?) -> $ret:ty;)*) => {
        $(
            $(#[$meta])*
            fn $name(&mut self, $($arg: $ty),*) -> $ret {
                self.$target($($arg),*)
            }
        )*
    };
}

/// Generates the 90 core `BddDriver` trait methods that delegate 1-to-1 to `self.<name>_impl(...)`.
macro_rules! delegate_bdd_driver_core {
    () => {
        crate::driver::delegates::delegate_fns! {
            fn import_step => import_step_impl(file_name: &str, step_bytes: &[u8]) -> Result<chip_cad::CadDocument, crate::registry::StepError>;
            fn attempt_import_step_file => attempt_import_step_file_impl(path: &std::path::Path) -> Result<Result<chip_cad::CadDocument, chip_cad::CadError>, crate::registry::StepError>;
            fn reload_step => reload_step_impl(project: &mut chip_project::ProjectDocument, v1_file_name: &str, v1_step_bytes: &[u8], v2_file_name: &str, v2_step_bytes: &[u8], expect_needs_repick: bool) -> Result<crate::driver::DriverReloadOutcome, crate::registry::StepError>;
            fn import_mesh => import_mesh_impl(file_name: &str, bytes: &[u8], unit_override: Option<chip_cad::MeshUnitKind>) -> Result<Result<chip_cad::CadDocument, chip_cad::CadError>, crate::registry::StepError>;
            fn transform_model => transform_model_impl(model_path: &std::path::Path, xf: &chip_cad::ModelTransform) -> Result<Result<chip_cad::CadDocument, chip_cad::CadError>, crate::registry::StepError>;
            fn import_dxf => import_dxf_impl(dxf_bytes: &[u8], units: chip_sketch::VectorImportUnits, join_tol_mm: f64) -> Result<Result<chip_sketch::DxfImportReport, String>, crate::registry::StepError>;
            fn import_svg => import_svg_impl(svg_bytes: &[u8], dpi: f64) -> Result<Result<chip_sketch::SvgImportReport, String>, crate::registry::StepError>;
            fn add_workholding_fixtures => add_workholding_fixtures_impl(project: &mut chip_project::ProjectDocument, cad_doc: &chip_cad::CadDocument, part_step_bytes: Option<(&str, &[u8])>, clamp_xy: chip_math::DVec2, fixture_model_id: &str) -> Result<chip_project::ProjectValidationReport, crate::registry::StepError>;
            fn run_flip_jig_wizard => run_flip_jig_wizard_impl(project: &chip_project::ProjectDocument, cad_doc: &chip_cad::CadDocument, part_step_bytes: Option<(&str, &[u8])>, config: &chip_project::FlipJigConfig) -> Result<crate::driver::DriverFlipJigOutcome, crate::registry::StepError>;
            fn run_soft_jaw_wizard => run_soft_jaw_wizard_impl(project: &chip_project::ProjectDocument, cad_doc: &chip_cad::CadDocument, part_step_bytes: Option<(&str, &[u8])>, config: &chip_project::SoftJawConfig) -> Result<crate::driver::DriverSoftJawOutcome, crate::registry::StepError>;
            fn validate_project => validate_project_impl(project: &chip_project::ProjectDocument, project_dir: Option<&std::path::Path>, cad_doc: Option<&chip_cad::CadDocument>, model_bytes: Option<(&str, &[u8])>, machine_override: Option<&chip_machines::MachineDefinition>) -> Result<chip_project::ProjectValidationReport, crate::registry::StepError>;
            fn analyze_machinability => analyze_machinability_impl(project: &chip_project::ProjectDocument, machine: &chip_machines::MachineDefinition, cad_doc: Option<&chip_cad::CadDocument>) -> Result<chip_project::ProjectMachinabilityReport, crate::registry::StepError>;
            fn open_project_file => open_project_file_impl(path: &std::path::Path) -> Result<crate::driver::DriverProjectOpenOutcome, crate::registry::StepError>;
            fn simulate_setup => simulate_setup_impl(req: crate::driver::DriverSimSetupRequest<'_>) -> Result<crate::driver::DriverSimResult, crate::registry::StepError>;
            fn simulate_all_setups => simulate_all_setups_impl(req: crate::driver::DriverAllSetupsSimRequest<'_>) -> Result<Vec<crate::driver::DriverSimResult>, crate::registry::StepError>;
            fn post_project_setup => post_project_setup_impl(req: crate::driver::DriverPostRequest<'_>) -> Result<Result<Vec<chip_post::PostOutputFile>, String>, crate::registry::StepError>;
            fn pack_and_unpack_bundle => pack_and_unpack_bundle_impl(project: &chip_project::ProjectDocument, src_dir: &std::path::Path, archive_path: &std::path::Path, extract_dir: &std::path::Path) -> Result<crate::driver::DriverBundleRoundtripOutcome, crate::registry::StepError>;
            fn attempt_unpack_bundle => attempt_unpack_bundle_impl(archive_path: &std::path::Path, extract_dir: &std::path::Path) -> Result<Result<(), crate::driver::DriverUnsafeBundleError>, crate::registry::StepError>;
            fn import_fusion_tools => import_fusion_tools_impl(file_ext: &str, raw_bytes: &[u8], lib_name: &str) -> Result<Result<chip_tools::FusionImportReport, chip_tools::FusionImportError>, crate::registry::StepError>;
            fn generate_project => generate_project_impl(req: crate::driver::DriverGenerateRequest<'_>) -> Result<crate::driver::DriverGenerateOutcome, crate::registry::StepError>;
            fn suppress_operation => suppress_operation_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, op_id: &str, model_bytes: Option<(&str, &[u8])>) -> Result<(), crate::registry::StepError>;
            fn edit_operation_stepdown => edit_operation_stepdown_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, op_id: &str, stepdown_mm: f64, model_bytes: Option<(&str, &[u8])>) -> Result<Vec<String>, crate::registry::StepError>;
            fn measure_single_bore => measure_single_bore_impl(cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, face_id: chip_cad::FaceId) -> Result<chip_cad::MeasurementResult, crate::registry::StepError>;
            fn measure_bore_pair => measure_bore_pair_impl(cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, face_a: chip_cad::FaceId, face_b: chip_cad::FaceId) -> Result<chip_cad::MeasurementResult, crate::registry::StepError>;
            fn measure_face_pair => measure_face_pair_impl(cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, face_a: chip_cad::FaceId, face_b: chip_cad::FaceId) -> Result<chip_cad::MeasurementResult, crate::registry::StepError>;
            fn analyze_tool_reach => analyze_tool_reach_impl(project: &chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, tool: &chip_tools::Tool) -> Result<chip_cam::ReachAnalysisResult, crate::registry::StepError>;
            fn apply_machinability_fixes => apply_machinability_fixes_impl(project: &mut chip_project::ProjectDocument, machine: &chip_machines::MachineDefinition, cad_doc: Option<&chip_cad::CadDocument>, model_bytes: Option<(&str, &[u8])>, apply_all: bool) -> Result<crate::driver::DriverAdvisorFixOutcome, crate::registry::StepError>;
            fn calculate_feeds_and_speeds => calculate_feeds_and_speeds_impl(req: &crate::driver::DriverFeedsCalcRequest) -> Result<crate::driver::DriverFeedsCalcResult, crate::registry::StepError>;
            fn match_material_preset => match_material_preset_impl(tool: &chip_tools::Tool, material_id: &str) -> Result<Option<String>, crate::registry::StepError>;
            fn run_post_profile_action => run_post_profile_action_impl(config_dir: &std::path::Path, action: crate::driver::DriverPostProfileAction<'_>) -> Result<Result<(), chip_post::PostError>, crate::registry::StepError>;
            fn list_post_profiles => list_post_profiles_impl(config_dir: &std::path::Path) -> Result<Vec<chip_post::PostProfile>, crate::registry::StepError>;
            fn run_machine_profile_action => run_machine_profile_action_impl(config_dir: &std::path::Path, action: crate::driver::DriverMachineProfileAction<'_>) -> Result<Result<(), String>, crate::registry::StepError>;
            fn list_machine_profiles => list_machine_profiles_impl(config_dir: &std::path::Path) -> Result<Vec<chip_machines::MachineDefinition>, crate::registry::StepError>;
            fn author_parametric_sketch => author_parametric_sketch_impl(project: &mut chip_project::ProjectDocument, spec: &crate::driver::DriverParametricSketchSpec) -> Result<(), crate::registry::StepError>;
            fn set_sketch_entity_construction => set_sketch_entity_construction_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, entity_id: &str, is_construction: bool) -> Result<(), crate::registry::StepError>;
            fn extract_sketch_features => extract_sketch_features_impl(project: &chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, sketch_id: &str, region_id: &str) -> Result<Result<(), chip_cam::CamError>, crate::registry::StepError>;
            fn add_typography_sketch => add_typography_sketch_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, spec: &chip_sketch::SketchTextSpec) -> Result<Vec<chip_math::ArcPolyline2D>, crate::registry::StepError>;
            fn link_shared_keepout => link_shared_keepout_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, keepout_id: &str, op_ids: &[String], model_bytes: Option<(&str, &[u8])>) -> Result<(), crate::registry::StepError>;
            fn add_fixture_plate_with_hardware => add_fixture_plate_with_hardware_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, req: &crate::driver::DriverFixturePlateRequest) -> Result<crate::driver::DriverFixturePlateSummary, crate::registry::StepError>;
            fn set_probed_pin_wcs => set_probed_pin_wcs_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, anchor_to_pin: Option<(&str, &str, chip_cam::PinWcsZDatum)>, emit_probe_datum_macro: bool) -> Result<crate::driver::DriverProbedPinDatum, crate::registry::StepError>;
            fn run_fixture_plate_flip_wizard => run_fixture_plate_flip_wizard_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, config: &chip_project::FixturePlateWorkflowConfig) -> Result<crate::driver::DriverPlateFlipOutcome, crate::registry::StepError>;
            fn add_rotary_module_fixture => add_rotary_module_fixture_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, preset: chip_cam::RotaryFixturePreset, chuck_override: Option<chip_cam::RotaryChuckKind>, jaw_override: Option<chip_cam::RotaryJawOrientation>, include_tailstock: bool) -> Result<usize, crate::registry::StepError>;
            fn add_vise_preset => add_vise_preset_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, preset: chip_cam::VisePreset, jaw_mode: chip_cam::InceptionJawMode) -> Result<usize, crate::registry::StepError>;
            fn add_vblock_fixture => add_vblock_fixture_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, spec: &chip_cam::VBlockSpec) -> Result<usize, crate::registry::StepError>;
            fn add_parallels_fixture => add_parallels_fixture_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, spec: &chip_cam::ParallelsSpec) -> Result<usize, crate::registry::StepError>;
            fn add_block123_fixture => add_block123_fixture_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, spec: &chip_cam::SetupBlock123Spec) -> Result<usize, crate::registry::StepError>;
            fn resolve_machine_profile => resolve_machine_profile_impl(id_or_alias: &str) -> Result<chip_machines::MachineDefinition, crate::registry::StepError>;
            fn set_setup_model_pose => set_setup_model_pose_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, spec: &crate::driver::DriverModelPoseSpec) -> Result<(), crate::registry::StepError>;
            fn revert_setup_model_pose => revert_setup_model_pose_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>) -> Result<bool, crate::registry::StepError>;
            fn set_setup_stock_transform => set_setup_stock_transform_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, transform: chip_cam::StockTransform) -> Result<(), crate::registry::StepError>;
            fn save_and_reload_project => save_and_reload_project_impl(project: &chip_project::ProjectDocument) -> Result<chip_project::ProjectDocument, crate::registry::StepError>;
            fn create_project_and_add_ops_for_material => create_project_and_add_ops_for_material_impl(machine_id: &str, material_id: &str, op_kinds: &[chip_cam::OperationKind]) -> Result<chip_project::ProjectDocument, crate::registry::StepError>;
            fn apply_workpiece_material_presets => apply_workpiece_material_presets_impl(project: &mut chip_project::ProjectDocument, material_id: &str, apply_matching_presets: bool) -> Result<usize, crate::registry::StepError>;
            fn undo_last_project_edit => undo_last_project_edit_impl(project: &mut chip_project::ProjectDocument, fallback_snapshot: &chip_project::ProjectDocument) -> Result<bool, crate::registry::StepError>;
            fn check_machinability_advisor => check_machinability_advisor_impl(project: &chip_project::ProjectDocument, machine: &chip_machines::MachineDefinition) -> Result<chip_project::ProjectMachinabilityReport, crate::registry::StepError>;
            fn materialize_derived_preset => materialize_derived_preset_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, op_idx: usize, machine_max_rpm: Option<f64>) -> Result<String, crate::registry::StepError>;
            fn register_and_list_global_tools => register_and_list_global_tools_impl(config_dir: &std::path::Path, custom_tool: &chip_tools::Tool, machine_ids: &[&str]) -> Result<Vec<crate::driver::DriverGlobalToolCatalogView>, crate::registry::StepError>;
            fn assign_global_tool_to_new_op => assign_global_tool_to_new_op_impl(project: &mut chip_project::ProjectDocument, config_dir: &std::path::Path, custom_tool: &chip_tools::Tool, switch_machine_id: Option<&str>, op_kind: chip_cam::OperationKind, op_id: &str, tool_id: &str) -> Result<Option<String>, crate::registry::StepError>;
            fn run_mcp_tool_sequence => run_mcp_tool_sequence_impl(config_dir: &std::path::Path, calls: &[(&str, serde_json::Value)], validate_project_path: Option<&std::path::Path>) -> Result<Vec<serde_json::Value>, crate::registry::StepError>;
            fn probe_mcp_security_rejections => probe_mcp_security_rejections_impl(bearer_token: &str, authorized_op_name: &str) -> Result<crate::driver::DriverMcpSecurityRejectionOutcome, crate::registry::StepError>;
            fn apply_authorized_mcp_edit_and_undo => apply_authorized_mcp_edit_and_undo_impl(bearer_token: &str, authorized_op_name: &str) -> Result<crate::driver::DriverMcpAuthorizedUndoOutcome, crate::registry::StepError>;
            fn attempt_pack_bundle => attempt_pack_bundle_impl(project_path: &std::path::Path, archive_path: &std::path::Path, allow_external_assets: bool) -> Result<Result<(), crate::driver::DriverUnsafeBundleError>, crate::registry::StepError>;
            fn author_sketch_entity => author_sketch_entity_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, entry: &chip_sketch::SketchEntityEntry) -> Result<(), crate::registry::StepError>;
            fn move_sketch_entity => move_sketch_entity_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, entity_id: &str, dx_mm: f64, dy_mm: f64) -> Result<(), crate::registry::StepError>;
            fn remove_sketch_entity => remove_sketch_entity_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, entity_id: &str) -> Result<(), crate::registry::StepError>;
            fn attempt_add_typography_sketch => attempt_add_typography_sketch_impl(project: &mut chip_project::ProjectDocument, sketch_id: &str, spec: &chip_sketch::SketchTextSpec) -> Result<Result<Vec<chip_math::ArcPolyline2D>, String>, crate::registry::StepError>;
            fn load_builtin_sample => load_builtin_sample_impl(sample_id: chip_demos::SampleId) -> Result<crate::driver::DriverLoadedSample, crate::registry::StepError>;
            fn load_builtin_sample_by_slug => load_builtin_sample_by_slug_impl(slug: &str, empty_project: bool) -> Result<Result<crate::driver::DriverLoadedSample, String>, crate::registry::StepError>;
            fn probe_builtin_uri_project_load => probe_builtin_uri_project_load_impl(path: &std::path::Path) -> Result<crate::driver::DriverBuiltinUriLoadOutcome, crate::registry::StepError>;
            fn measure_entity_targets => measure_entity_targets_impl(cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, edge_id: chip_cad::EdgeId, bore_face_id: chip_cad::FaceId, plane_face_id: chip_cad::FaceId, mesh_p1: chip_math::DVec3, mesh_p2: chip_math::DVec3) -> Result<crate::driver::DriverExtendedMeasurements, crate::registry::StepError>;
            fn scrub_simulation_timeline => scrub_simulation_timeline_impl(req: crate::driver::DriverSimSetupRequest<'_>, scrub_fractions: &[(&str, f64)], scrub_crash_timestamp: bool) -> Result<crate::driver::DriverTimelineScrubReport, crate::registry::StepError>;
            fn run_standalone_backplot => run_standalone_backplot_impl(req: &crate::driver::DriverBackplotRequest<'_>) -> Result<crate::driver::BackplotRunObservation, crate::registry::StepError>;
            fn attempt_open_invalid_gcode_file => attempt_open_invalid_gcode_file_impl(path: &std::path::Path) -> Result<Option<String>, crate::registry::StepError>;
            fn measure_extended_pair_targets => measure_extended_pair_targets_impl(cad_doc: &chip_cad::CadDocument, model_bytes: Option<(&str, &[u8])>, v1_edge: chip_cad::EdgeId, v1_hint: chip_math::DVec3, v2_edge: chip_cad::EdgeId, v2_hint: chip_math::DVec3, plane_face: chip_cad::FaceId, coax_bore_1: chip_cad::FaceId, coax_bore_2: chip_cad::FaceId) -> Result<crate::driver::DriverExtendedPairMeasureOutcome, crate::registry::StepError>;
            fn reorder_project_sketches_and_ops => reorder_project_sketches_and_ops_impl(project: &mut chip_project::ProjectDocument, setup_idx: usize, sketch_from: usize, sketch_to: usize, op_from: usize, op_to: usize) -> Result<(), crate::registry::StepError>;
            fn part_placement_execute => p46_execute_impl(project: &mut chip_project::ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, req: crate::driver::part_placement_types::PartPlacementRequest) -> Result<crate::driver::part_placement_types::PartPlacementOutcome, crate::registry::StepError>;
            fn nesting_patterns_execute => p47_execute_impl(project: &mut chip_project::ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, req: crate::driver::nesting_patterns_types::NestingPatternsRequest) -> Result<crate::driver::nesting_patterns_types::NestingPatternsOutcome, crate::registry::StepError>;
            fn tapered_cutters_execute => p49_execute_impl(project: &mut chip_project::ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, req: crate::driver::tapered_cutters_types::TaperedCuttersRequest) -> Result<crate::driver::tapered_cutters_types::TaperedCuttersOutcome, crate::registry::StepError>;
            fn cross_surface_parity_execute => p50_execute_impl(project: &mut chip_project::ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, req: crate::driver::cross_surface_parity_types::CrossSurfaceParityRequest) -> Result<crate::driver::cross_surface_parity_types::CrossSurfaceParityOutcome, crate::registry::StepError>;
            fn mesh_features_vcarve_execute => p52_execute_impl(project: &mut chip_project::ProjectDocument, model_files: &std::collections::BTreeMap<String, Vec<u8>>, req: crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveRequest) -> Result<crate::driver::mesh_features_vcarve_types::MeshFeaturesVcarveOutcome, crate::registry::StepError>;
            fn query_cad_inspection => query_cad_inspection_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, model_key: Option<&str>, include_topology: bool, expansion_seed_face: Option<u32>) -> Result< Result< crate::driver::measurement_queries_types::CadModelInspectionReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_cad_measure => query_cad_measure_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: Option<usize>, target_a: crate::driver::measurement_queries_types::CadMeasureTargetSpec, target_b: Option<crate::driver::measurement_queries_types::CadMeasureTargetSpec>) -> Result< Result< crate::driver::measurement_queries_types::CadMeasurementReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_setup_inspection => query_setup_inspection_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: usize) -> Result< Result< crate::driver::measurement_queries_types::SetupInspectionReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_toolpath_summary => query_toolpath_summary_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: usize, op_idx: Option<usize>) -> Result< Result< crate::driver::measurement_queries_types::SetupToolpathSummaryReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_toolpath_inspection => query_toolpath_inspection_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: usize, op_idx: usize, include_clearances: bool) -> Result< Result< crate::driver::measurement_queries_types::ToolpathInspectionReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_simulation_metrics => query_simulation_metrics_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: Option<usize>, include_multi_setup: bool, include_surface_finish: bool) -> Result< Result< crate::driver::measurement_queries_types::SimulationMetricsReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn probe_simulated_stock => probe_simulated_stock_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: usize, probe: crate::driver::measurement_queries_types::StockCaliperProbe) -> Result< Result< crate::driver::measurement_queries_types::StockCaliperReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_setup_clearances => query_setup_clearances_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, setup_idx: usize) -> Result< Result< crate::driver::measurement_queries_types::SetupClearanceReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_sketch_inspection => query_sketch_inspection_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, sketch_id: &str, measure_pair: Option<(usize, usize)>, setup_idx: Option<usize>) -> Result< Result< crate::driver::measurement_queries_types::SketchInspectionReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn query_tool_profile => query_tool_profile_impl(env: &crate::driver::measurement_queries_types::DriverQueryEnv<'_>, tool_id: &str, probe_dz_mm: &[f64]) -> Result< Result< crate::driver::measurement_queries_types::ToolProfileReport, crate::driver::measurement_queries_types::QueryError, >, crate::registry::StepError, >;
            fn apply_measured_operation_bottom_height => apply_measured_operation_bottom_height_impl(project: &mut chip_project::ProjectDocument, cad_doc: Option<&chip_cad::CadDocument>, cad_revision: u64, cache: &chip_project::ToolpathCache, req: crate::driver::measurement_queries_types::SetOperationBottomHeightRequest) -> Result< Result< crate::driver::measurement_queries_types::CommandOutcome, crate::driver::measurement_queries_types::CommandError, >, crate::registry::StepError, >;
            fn undo_measured_operation_bottom_height => undo_measured_operation_bottom_height_impl(project: &mut chip_project::ProjectDocument) -> Result<Option<String>, crate::registry::StepError>;
            fn portable_profiles_execute => portable_profiles_execute_impl(req: crate::driver::portable_profiles_types::PortableProfilesRequest) -> Result<crate::driver::portable_profiles_types::PortableProfilesOutcome, crate::registry::StepError>;
        }
    };
}

/// Generates the desktop-GUI-capable `BddDriver` methods shared by `InProcessDriver` and `GuiDriver`.
macro_rules! delegate_bdd_driver_desktop_shared {
    () => {
        crate::driver::delegates::delegate_fns! {
            fn pick_cad_entity => pick_cad_entity_impl(cad_doc: &chip_cad::CadDocument, ray: chip_math::Ray3, mm_per_pixel: f64, filter: chip_cad::PickFilter) -> Result<crate::driver::DriverCadPickOutcome, crate::registry::StepError>;
            fn expand_cad_topology => expand_cad_topology_impl(cad_doc: &chip_cad::CadDocument, req: &crate::driver::DriverTopologyExpandRequest) -> Result<crate::driver::DriverTopologyExpandOutcome, crate::registry::StepError>;
            fn run_background_generation => run_background_generation_impl(project: &mut chip_project::ProjectDocument, cad_doc: &chip_cad::CadDocument, cad_revision: u64, cache: &mut chip_project::ToolpathCache, setup_filter: Option<usize>) -> Result<crate::driver::DriverBackgroundGenOutcome, crate::registry::StepError>;
            fn start_and_cancel_background_generation => start_and_cancel_background_generation_impl(project: &mut chip_project::ProjectDocument, cad_doc: &chip_cad::CadDocument, cad_revision: u64, cache: &mut chip_project::ToolpathCache, setup_idx: usize) -> Result<crate::driver::DriverBackgroundCancelOutcome, crate::registry::StepError>;
            fn run_sim_playback_action => run_sim_playback_action_impl(req: crate::driver::DriverSimSetupRequest<'_>, action: crate::steps::params::SimPlaybackActionKind) -> Result<crate::driver::sim_playback_types::SimPlaybackObservation, crate::registry::StepError>;
            fn run_cancelled_simulation => run_cancelled_simulation_impl(req: crate::driver::DriverSimSetupRequest<'_>) -> Result<crate::driver::sim_playback_types::SimCancelObservation, crate::registry::StepError>;
            fn generate_stock_preview_mesh => generate_stock_preview_mesh_impl(req: crate::driver::DriverSimSetupRequest<'_>, shading: crate::steps::params::StockPreviewShadingKind) -> Result<crate::driver::sim_playback_types::SimPreviewShadingObservation, crate::registry::StepError>;
        }
        fn open_desktop_session(
        &mut self,
        theme: Option<chip_gui::theme::AppTheme>,
    ) -> Result<(egui::Context, chip_gui::app::ChipCutterApp), crate::registry::StepError> {
        let (ctx, mut app) = match theme {
            Some(t) => crate::builders::gui_harness::new_headless_app_with_theme(t),
            None => crate::builders::gui_harness::new_headless_app(),
        };
        app.sim_panel_mut().backend_choice = chip_sim::SimComputeBackendChoice::Cpu;
        Ok((ctx, app))
    }
        fn export_catalog_sample_project_file(
        &mut self,
        sample_id: chip_demos::SampleId,
        dest: &std::path::Path,
    ) -> Result<(), crate::registry::StepError> {
        let (ctx, mut app) = crate::builders::gui_harness::new_headless_app();
        app.load_catalog_sample_headless(&ctx, sample_id)
            .map_err(crate::registry::StepError::Execution)?;
        app.save_project_headless(dest)
            .map_err(|e| crate::registry::StepError::Execution(format!("save sample project file: {e}")))
    }
        fn gui_viewport_prepare_scene(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<(), crate::registry::StepError> {
        crate::driver::gui::mcp_bridge_viewport::gui_viewport_prepare_scene_impl(app, ctx, scene)
    }
        fn gui_viewport_capture_scene(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        scene: crate::steps::params::ViewportCaptureScene,
    ) -> Result<crate::driver::GuiViewportCaptureAudit, crate::registry::StepError> {
        crate::driver::gui::mcp_bridge_viewport::gui_viewport_capture_scene_impl(app, ctx, scene)
    }
        fn drive_gui_r3(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::GuiInspectorCoverageRequest,
    ) -> Result<crate::driver::GuiInspectorCoverageOutcome, crate::registry::StepError> {
        crate::driver::gui::inspector_coverage::drive_gui_r3_impl(app, ctx, req)
    }
        fn gui_shell_panels_execute(
        &mut self,
        app: &mut chip_gui::app::ChipCutterApp,
        ctx: &egui::Context,
        req: crate::driver::GuiShellPanelsRequest,
    ) -> Result<crate::driver::GuiShellPanelsOutcome, crate::registry::StepError> {
        crate::driver::gui::shell_panels_coverage::execute(app, ctx, req)
    }
    };
}

pub(crate) use {delegate_bdd_driver_core, delegate_bdd_driver_desktop_shared, delegate_fns};
