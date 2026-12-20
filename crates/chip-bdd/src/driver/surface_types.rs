//! Driver-neutral request & capture types for CLI surface parity, CLI human-readable terminal
//! outputs / negative error exits / custom fixture persistence, MCP full surface, and MCP HTTP
//! session lifecycle / transport rejection / executor error scenarios (`p45-m5`).

use std::collections::{BTreeMap, BTreeSet};

use crate::steps::params::{
    CliErrorCase, CliHumanCatalogCmd, CliHumanInspectCmd, CliHumanPipelineCmd,
    McpExecutorErrorCase, McpHttpRejectCase, ViewportCaptureScene,
};

// ── CLI Full-Parity Captures (`cli_full_subcommand_parity.feature`) ──────────────────────────────

/// Captured outcome of `cli_full_subcommand_parity` Scenario 1 (`project` & `setup` CRUD).
#[derive(Debug, Clone, Default)]
pub struct ProjectSetupCrudCapture {
    pub machine_swapped_to: String,
    pub expected_machine_id: String,
    pub model_added_and_listed: bool,
    pub model_removed_cleanly: bool,
    pub setup_added_id: String,
    pub setup_duplicated_and_removed: bool,
    pub setup_reordered: bool,
    pub rotary_configured: bool,
    pub post_overridden_to: String,
    pub target_bodies_configured: bool,
    pub reloaded_machine_matches: bool,
    pub reloaded_setup_count: usize,
    pub expected_setup_count: usize,
}

/// Captured outcome of `cli_full_subcommand_parity` Scenario 2 (`op` & `keepout` CRUD).
#[derive(Debug, Clone, Default)]
pub struct OpKeepoutCrudCapture {
    pub op_listed_and_inspected: bool,
    pub op_selection_updated: bool,
    pub op_suppress_unsuppress_roundtrip: bool,
    pub op_is_suppressed: bool,
    pub op_is_active: bool,
    pub op_duplicated_reordered_removed: bool,
    pub op_duplicated_present: bool,
    pub op_reordered_first: bool,
    pub keepout_id: String,
    pub keepout_added_and_listed: bool,
    pub keepout_edited_accurately: bool,
    pub keepout_linked_and_unlinked: bool,
    pub keepout_applied_to_setup: bool,
    pub temp_keepout_removed: bool,
}

/// Captured outcome of `cli_full_subcommand_parity` Scenario 3 (`tools` full CRUD).
#[derive(Debug, Clone, Default)]
pub struct ToolsFullCrudCapture {
    pub materials_listed_count: usize,
    pub tool_inspected: bool,
    pub tool_edited: bool,
    pub tool_duplicated: bool,
    pub duplicated_tool_present: bool,
    pub preset_added_and_deleted: bool,
    pub preset_present: bool,
    pub preset_absent: bool,
    pub in_use_remove_refused: bool,
    pub remove_exited_nonzero: bool,
    pub in_use_tool_retained: bool,
    pub spare_tool_absent: bool,
    pub synced_from_machine: bool,
    pub unused_pruned_count: usize,
    pub forced_remove_succeeded: bool,
    pub forced_remove_detached_op: bool,
}

/// Captured outcome of `cli_full_subcommand_parity` Scenario 4 (`workholding`, `posts`, `sample`).
#[derive(Debug, Clone, Default)]
pub struct WorkholdingSamplesCapture {
    pub custom_fixture_id: String,
    pub custom_fixture_attached: bool,
    pub custom_fixture_listed: bool,
    pub custom_fixture_removed: bool,
    pub post_catalog_count: usize,
    pub post_inspected_grbl: bool,
    pub sample_step_generated: bool,
    pub sample_step_face_count: usize,
    pub sample_step_bounds_valid: bool,
}

/// Captured outcome of `cli_full_subcommand_parity` Scenario 5 (`verify-gcode` flags).
#[derive(Debug, Clone, Default)]
pub struct VerifyGcodeFlagsCapture {
    pub valid_exit_zero: bool,
    pub valid_report_written: bool,
    pub valid_report_passed: bool,
    pub stock_stl_exported: bool,
    pub stock_stl_triangle_count: usize,
    pub tool_library_resolved: bool,
    pub target_comparison_ran: bool,
    pub units_fallback_inches_detected: bool,
    pub arc_ijk_absolute_passed: bool,
    pub strict_warning_exit_nonzero: bool,
    pub strict_warning_mode_active: bool,
    pub strict_warning_count: usize,
    pub strict_crash_exit_nonzero: bool,
    pub strict_crash_critical_count: usize,
}

/// Captured outcome of `cli_full_subcommand_parity` Scenario 6 (`validate`, `simulate`, `measure`).
#[derive(Debug, Clone, Default)]
pub struct ValidateSimMeasureCapture {
    pub validate_generate_passed: bool,
    pub sim_benchmark_passed: bool,
    pub sim_benchmark_has_timing: bool,
    pub sim_stock_stl_exported: bool,
    pub sim_stock_stl_triangle_count: usize,
    pub measure_entities_hole_count: usize,
    pub measured_bore1_dia_mm: f64,
    pub expected_bore1_dia_mm: f64,
    pub measured_bore2_dia_mm: f64,
    pub expected_bore2_dia_mm: f64,
    pub measured_spacing_mm: f64,
    pub expected_spacing_mm: f64,
}

/// Focused capture for `setup` CLI parity scenarios.
#[derive(Debug, Clone, Default)]
pub struct CliParitySetupCrudCapture {
    pub added_setup_id: String,
    pub duplicated_setup_id: String,
    pub wcs_slot_g55_persisted: bool,
    pub fixed_box_stock_persisted: bool,
    pub post_override_linuxcnc: bool,
    pub duplicate_removed: bool,
}

/// Atomic single-action CLI parity request dispatched through [`crate::driver::BddDriver::cli_run_parity_action`].
#[derive(Debug)]
pub enum CliParityAction<'a> {
    MachineSwap {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ModelAdd {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        secondary_step_bytes: &'a [u8],
    },
    ModelRemove {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        model_id: &'a str,
    },
    SetupAddG55 {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    SetupSetFixedBoxStock {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        setup_id: &'a str,
    },
    SetupSetPostLinuxcnc {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        setup_id: &'a str,
    },
    SetupDuplicate {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        setup_id: &'a str,
    },
    SetupRemove {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        setup_id: &'a str,
    },
    OpSelectFace {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        face_id: u32,
    },
    OpSuppress {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    OpUnsuppress {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    OpDuplicate {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    OpReorderSecondFirst {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    KeepoutAdd {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    KeepoutEdit {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        keepout_id: &'a str,
    },
    KeepoutLink {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        keepout_id: &'a str,
    },
    KeepoutApplyToSetup {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        keepout_id: &'a str,
    },
    ToolsRefuseInUse {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ToolsForceRemove {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ToolsEdit {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ToolsDuplicate {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ToolsPruneUnused {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        spare_tool_id: &'a str,
    },
    ToolsPresetAdd {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    ToolsPresetDelete {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        preset_id: &'a str,
    },
    ToolsSyncFromMachine {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    PostsList,
    PostsInspectGrbl,
    SamplesGenerate,
    FixtureAttach {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        fixture_step_bytes: &'a [u8],
    },
    FixtureRemove {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
        fixture_id: &'a str,
    },
    VerifyGcodeValidReportMesh {
        gcode: &'a str,
    },
    VerifyGcodeStrictCrash {
        gcode: &'a str,
    },
    VerifyGcodeInchFallback {
        gcode: &'a str,
    },
    VerifyGcodeAbsArc {
        gcode: &'a str,
    },
    VerifyGcodeStrictWarning {
        gcode: &'a str,
    },
    ValidateGenerate {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    SimBenchmarkExport {
        project: &'a chip_project::ProjectDocument,
        model_bytes: Option<(&'a str, &'a [u8])>,
        extra_model_files: &'a BTreeMap<String, Vec<u8>>,
    },
    MeasureBores {
        expected_d1: f64,
        expected_d2: f64,
        expected_spacing: f64,
    },
}

/// Outcome returned by [`crate::driver::BddDriver::cli_run_parity_action`].
#[derive(Debug)]
pub enum CliParityOutcome {
    ProjectSetup(ProjectSetupCrudCapture, chip_project::ProjectDocument),
    SetupCrud(CliParitySetupCrudCapture, chip_project::ProjectDocument),
    OpKeepout(OpKeepoutCrudCapture, chip_project::ProjectDocument),
    ToolsCrud(ToolsFullCrudCapture, chip_project::ProjectDocument),
    WorkholdingSamples(
        WorkholdingSamplesCapture,
        Option<chip_project::ProjectDocument>,
    ),
    VerifyGcode(VerifyGcodeFlagsCapture),
    ValidateSimMeasure(
        ValidateSimMeasureCapture,
        Option<chip_project::ProjectValidationReport>,
    ),
}

// ── CLI Human-Readable Output, Error Exits, & Custom Fixture Captures (`p45-m5`) ─────────────────

/// Captured human-readable terminal output for a single non-`--json` CLI invocation.
#[derive(Debug, Clone, Default)]
pub struct CliHumanOutputRecord {
    pub command_label: String,
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
}

/// Aggregated human-readable inspection outputs (`CliHumanInspectCmd`).
#[derive(Debug, Clone, Default)]
pub struct CliHumanInspectCapture {
    pub outputs: BTreeMap<CliHumanInspectCmd, CliHumanOutputRecord>,
    pub expected_setup_id: String,
    pub expected_op_id: String,
}

/// Aggregated human-readable catalog outputs (`CliHumanCatalogCmd`).
#[derive(Debug, Clone, Default)]
pub struct CliHumanCatalogCapture {
    pub outputs: BTreeMap<CliHumanCatalogCmd, CliHumanOutputRecord>,
}

/// Aggregated human-readable pipeline outputs (`CliHumanPipelineCmd`).
#[derive(Debug, Clone, Default)]
pub struct CliHumanPipelineCapture {
    pub outputs: BTreeMap<CliHumanPipelineCmd, CliHumanOutputRecord>,
}

/// Captured non-zero error exit for a single invalid CLI invocation (`CliErrorCase`).
#[derive(Debug, Clone, Default)]
pub struct CliErrorExitRecord {
    pub command_label: String,
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
}

/// Aggregated CLI error exit outcomes across all 6 `CliErrorCase` variants.
#[derive(Debug, Clone, Default)]
pub struct CliErrorExitsCapture {
    pub records: BTreeMap<CliErrorCase, CliErrorExitRecord>,
}

/// Outcome of `workholding add-model` + `workholding remove` persistence verification.
#[derive(Debug, Clone, Default)]
pub struct CliCustomFixtureLifecycleCapture {
    pub added_fixture_id: String,
    pub add_exit_zero: bool,
    pub add_stdout_human: String,
    pub persisted_after_add: bool,
    pub listed_in_human_output: bool,
    pub remove_exit_zero: bool,
    pub remove_stdout_human: String,
    pub cleared_after_remove: bool,
}

// ── MCP Full Surface Captures (`mcp_full_surface_and_resources.feature`) ─────────────────────────

/// Captured outcome of focused MCP core tool domain scenarios (`H3` decomposed).
#[cfg(test)]
#[derive(Debug, Clone, Default)]
pub struct McpDomainToolsCapture {
    pub completed_tools: BTreeSet<String>,
    pub bundle_unpacked_exists: bool,
    pub verify_gcode_passed: bool,
    pub project_valid: bool,
}

/// Focused single-action MCP surface action (`<= 3` tool calls per action).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpSurfaceAction {
    ProjectNewPure2d,
    ProjectSave,
    ProjectSwapMachine,
    CadInspect,
    MeasureEntities,
    ReachAnalysis,
    SampleCatalogList,
    SetupInspect,
    SetupDuplicate,
    SetupRenameSecondary,
    SetupRemoveSecondary,
    SketchCreateAndList,
    WorkholdingViseAdd,
    WorkholdingViseRemove,
    KeepoutAdd,
    KeepoutRemove,
    ShopCatalogsList,
    ProjectToolAdd,
    ProjectToolRemoveSpare,
    OperationAddFacing,
    OperationEditFacing,
    OperationRemoveFacing,
    AdvisorAndValidate,
    VerifyGcodeValid,
    BundleSeedPacked,
    BundlePack,
    BundleUnpack,
    ProbeReadOnlyMutations,
    ProbePathTraversalEscapes,
}

/// Focused outcome from [`crate::driver::BddDriver::mcp_run_surface_action`].
#[derive(Debug, Clone, Default)]
pub struct McpSurfaceActionCapture {
    pub completed_tools: BTreeSet<String>,
    pub detail: String,
    pub passed: bool,
    pub cad_face_count: u64,
    pub model_count: usize,
    pub material_count: usize,
    pub machine_count: usize,
    pub post_count: usize,
    pub advisor_ok: bool,
    pub validation_report: Option<chip_project::ProjectValidationReport>,
    pub readonly_security: Option<McpReadOnlySecurityCapture>,
}

/// Captured outcome of MCP resource catalog & reads (`7` static + `2` template URIs).
#[derive(Debug, Clone, Default)]
pub struct McpResourcesCapture {
    pub listed_static_uris: BTreeSet<String>,
    pub listed_template_uris: BTreeSet<String>,
    pub read_static_uris: BTreeSet<String>,
    pub manifest_parsed_ok: bool,
    pub summary_has_project_name: bool,
    pub material_count: usize,
    pub machine_count: usize,
    pub post_count: usize,
    pub global_tool_count: usize,
    pub sample_count: usize,
    pub setup_resource_id_matched: bool,
    pub operation_resource_id_matched: bool,
}

/// Captured outcome of MCP guided machining prompt templates (`4` prompts).
#[derive(Debug, Clone, Default)]
pub struct McpPromptsCapture {
    pub listed_prompt_names: BTreeSet<String>,
    pub rendered_prompt_messages: Vec<(String, String)>,
    pub parameter_echo_checks_passed: bool,
}

/// Captured outcome of read-only MCP write-gate & workspace-escape security probes.
#[derive(Debug, Clone, Default)]
pub struct McpReadOnlySecurityCapture {
    pub mutating_calls_refused: bool,
    pub refused_with_write_guidance: bool,
    pub traversal_path_refused: bool,
    pub sibling_escape_path_refused: bool,
    pub project_unmodified: bool,
}

/// Captured outcome of `stdio` newline-delimited JSON-RPC transport queries.
#[derive(Debug, Clone, Default)]
pub struct McpStdioTransportCapture {
    pub initialize_ok: bool,
    pub tools_count: usize,
    pub resources_count: usize,
    pub prompts_count: usize,
    pub project_info_name: String,
    pub summary_resource_name: String,
    pub expected_project_name: String,
}

// ── MCP HTTP Session Lifecycle, Transport, & Executor Error Captures (`p45-m5`) ──────────────────

/// Tracked identity summary for one active MCP HTTP client session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpTrackedClientSummary {
    pub session_id: String,
    pub client_name: String,
    pub client_version: Option<String>,
    pub display_name: String,
    pub request_count: u64,
    pub tool_call_count: u64,
}

/// Captured outcome of Scenario 1 (multi-client connect + explicit HTTP `DELETE` disconnect).
#[derive(Debug, Clone, Default)]
pub struct McpHttpMultiSessionCapture {
    pub connected_session_ids: Vec<String>,
    pub expected_client_names: Vec<String>,
    pub active_count_while_connected: usize,
    pub tracked_while_connected: Vec<McpTrackedClientSummary>,
    pub disconnected_session_id: String,
    pub delete_http_status: u16,
    pub active_count_after_delete: usize,
    pub remaining_session_ids: Vec<String>,
    pub session_change_callbacks: usize,
}

/// Captured outcome of Scenario 2 (idle TTL session expiry & follow-up identity revival).
#[derive(Debug, Clone, Default)]
pub struct McpHttpIdleExpiryCapture {
    pub session_id: String,
    pub original_client_name: String,
    pub original_client_version: Option<String>,
    pub active_count_before_expiry: usize,
    pub active_count_after_expiry: usize,
    pub expiry_callback_fired: bool,
    pub followup_http_status: u16,
    pub followup_returned_session_id: String,
    pub active_count_after_followup: usize,
    pub revived_client_name: String,
    pub revived_client_version: Option<String>,
}

/// Captured outcome of Scenario 3 (chunked HTTP framing, `/health` + JSON-RPC `ping`, and
/// `notifications/initialized`).
#[derive(Debug, Clone, Default)]
pub struct McpHttpChunkedPingCapture {
    pub chunked_http_status: u16,
    pub chunked_response_has_result: bool,
    pub chunked_project_name_matched: bool,
    pub health_http_status: u16,
    pub health_status_ok: bool,
    pub ping_http_status: u16,
    pub ping_has_result: bool,
    pub stateless_ping_count: u64,
    pub init_http_status: u16,
    pub init_minted_session_id: String,
    pub initialized_notif_http_status: u16,
}

/// Captured outcome of a single HTTP/protocol security rejection probe (`McpHttpRejectCase`).
#[derive(Debug, Clone, Default)]
pub struct McpHttpRejectRecord {
    pub http_status: u16,
    pub jsonrpc_error_code: Option<i64>,
    pub error_message: String,
}

/// Aggregated HTTP security & protocol rejection outcomes across all 5 `McpHttpRejectCase` probes.
#[derive(Debug, Clone, Default)]
pub struct McpHttpRejectionsCapture {
    pub probes: BTreeMap<McpHttpRejectCase, McpHttpRejectRecord>,
    pub project_manifest_unchanged: bool,
}

/// Captured outcome of a single structured MCP executor/resource/prompt negative error probe.
#[derive(Debug, Clone, Default)]
pub struct McpExecutorErrorRecord {
    pub rejected_count: usize,
    pub total_probes: usize,
    pub error_messages: Vec<String>,
    pub state_unchanged: bool,
}

/// Aggregated MCP executor/resource/prompt negative error outcomes across all 5 cases.
#[derive(Debug, Clone, Default)]
pub struct McpExecutorErrorsCapture {
    pub records: BTreeMap<McpExecutorErrorCase, McpExecutorErrorRecord>,
}

// ── Live Desktop GUI–MCP Bridge & Offscreen Viewport Capture (`p45-m6`) ──────────────────────────

/// Captured outcome of Lever A Scenario 1 (live desktop GUI–MCP inspection, resources, camera/
/// visibility/focus tools, and 10-frame workspace layout stability).
#[derive(Debug, Clone, Default)]
pub struct GuiMcpInspectionCapture {
    pub tools_count: usize,
    pub has_gui_tools: bool,
    pub has_gui_state_resource: bool,
    pub expected_project_name: String,
    pub expected_setup_id: String,
    pub expected_op_id: String,
    pub gui_state_resource_project_name: String,
    pub summary_resource_project_name: String,
    pub session_state_setup_id: Option<String>,
    pub project_info_has_setup_and_op: bool,
    pub camera_set_ok: bool,
    pub visibility_set_ok: bool,
    pub focus_item_ok: bool,
    pub focused_op_matches: bool,
    pub select_model_ok: bool,
    pub focus_setup_part_ok: bool,
    pub capture_viewport_png_ok: bool,
    pub telemetry_total_calls: u64,
    pub telemetry_recent_count: usize,
    pub layout_frame_count: usize,
    pub layout_max_height_drift_px: f32,
    pub layout_exotic_glyph_violations: Vec<String>,
}

/// Captured outcome of Lever A Scenario 2 (live HTTP authoring of operation, fixture, and keep-out
/// region plus atomic `gui_undo_redo`).
#[derive(Debug, Clone, Default)]
pub struct GuiMcpAuthorUndoCapture {
    pub ops_before: usize,
    pub fixtures_before: usize,
    pub keepouts_before: usize,
    pub ops_after_add: usize,
    pub fixtures_after_add: usize,
    pub keepouts_after_add: usize,
    pub undo_len_after_add: usize,
    pub ops_after_undo: usize,
    pub fixtures_after_undo: usize,
    pub keepouts_after_undo: usize,
    pub ops_after_redo: usize,
    pub fixtures_after_redo: usize,
    pub keepouts_after_redo: usize,
    pub all_add_calls_ok: bool,
    pub undo_calls_applied: usize,
    pub redo_calls_applied: usize,
}

/// Captured outcome of Lever A Scenario 3 (non-blocking live HTTP `generate` and `simulate`
/// dispatched via `PendingMcpJob` and polled across headless UI frames).
#[derive(Debug, Clone, Default)]
pub struct GuiMcpAsyncPipelineCapture {
    pub generate_http_status: u16,
    pub generate_is_error: bool,
    pub generate_passed: bool,
    pub generated_op_count: usize,
    pub total_segment_count: usize,
    pub simulate_http_status: u16,
    pub simulate_is_error: bool,
    pub simulate_passed: bool,
    pub sim_total_time_sec: f64,
    pub sim_initial_volume_mm3: f64,
    pub sim_remaining_volume_mm3: f64,
    pub app_has_active_sim_result: bool,
}

/// Captured outcome of Lever A Scenario 4 (desktop `local-read-only` write-policy guard and status
/// bar telemetry stability).
#[derive(Debug, Clone, Default)]
pub struct GuiMcpReadOnlyGuardCapture {
    pub read_only_enabled: bool,
    pub session_state_ok: bool,
    pub project_info_ok: bool,
    pub gui_state_resource_ok: bool,
    pub write_op_add_rejected: bool,
    pub write_op_add_mentions_read_only: bool,
    pub write_undo_redo_rejected: bool,
    pub write_undo_redo_mentions_read_only: bool,
    pub write_generate_rejected: bool,
    pub project_unchanged: bool,
    pub undo_len_unchanged: bool,
    pub status_bar_frame_count: usize,
    pub status_bar_max_height_drift_px: f32,
    pub status_bar_exotic_glyph_violations: Vec<String>,
}

/// Decoded RGBA/PNG render diagnostics for a single headless offscreen `wgpu` viewport capture.
#[derive(Debug, Clone, Default)]
pub struct GuiViewportRenderStats {
    pub width: u32,
    pub height: u32,
    pub png_byte_len: usize,
    pub decoded_width: u32,
    pub decoded_height: u32,
    pub total_pixels: usize,
    pub non_background_pixels: usize,
    pub distinct_quantized_colors: usize,
    pub diff_pixels_vs_baseline: usize,
    pub mean_abs_rgb_delta_vs_baseline: f64,
}

/// Aggregated offscreen `wgpu` viewport & gizmo capture audit for Lever B (`p45-m6`).
#[derive(Debug, Clone)]
pub struct GuiViewportCaptureAudit {
    pub scene: ViewportCaptureScene,
    pub primary: GuiViewportRenderStats,
    pub secondary: Option<GuiViewportRenderStats>,
    pub has_stock_visual: bool,
    pub fixture_count: usize,
    pub fixture_triangle_count: usize,
    pub has_probed_pin_datum: bool,
    pub toolpath_entry_count: usize,
    pub has_sim_stock_source: bool,
    pub used_gpu_direct_stock: bool,
    pub has_sim_cutter_mesh: bool,
    pub has_boundary_preview: bool,
    pub has_keepout_regions: bool,
    pub has_reach_analysis: bool,
    pub has_measure_state: bool,
    pub has_tab_marker: bool,
    pub has_part_transform_gizmo: bool,
    pub has_rotary_gizmo: bool,
    pub sketch_visual_count: usize,
}

impl Default for GuiViewportCaptureAudit {
    fn default() -> Self {
        Self {
            scene: ViewportCaptureScene::PartStockAndFixtures,
            primary: GuiViewportRenderStats::default(),
            secondary: None,
            has_stock_visual: false,
            fixture_count: 0,
            fixture_triangle_count: 0,
            has_probed_pin_datum: false,
            toolpath_entry_count: 0,
            has_sim_stock_source: false,
            used_gpu_direct_stock: false,
            has_sim_cutter_mesh: false,
            has_boundary_preview: false,
            has_keepout_regions: false,
            has_reach_analysis: false,
            has_measure_state: false,
            has_tab_marker: false,
            has_part_transform_gizmo: false,
            has_rotary_gizmo: false,
            sketch_visual_count: 0,
        }
    }
}
