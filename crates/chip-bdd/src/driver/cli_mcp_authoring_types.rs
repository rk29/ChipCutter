//! Driver request and observation types for MCP authoring/measurement/presets/setup-mode
//! scenarios and CLI human terminal reports, presets, operation controls, and flag options.

use std::collections::BTreeMap;

use crate::steps::params::{
    CliHumanOpCamReportCmd, CliHumanProfileReportCmd, CliHumanProjectReportCmd,
    CliHumanSetupSketchReportCmd, CliHumanToolReportCmd, CliInspectExpandMode,
    CliInvalidPresetFault, CliMeasureDisplayUnit, CliOpEditFlagKind, CliPresetLibraryScope,
    CliSketchCreationOption, CliSpecialtyCutterKind, CliSpecialtyEditKind,
    CliWorkholdingFlagOption, McpCadInspectTarget, McpCadMeasureTarget, McpCatalogResourceUri,
    McpFaceOriginMode, McpFixtureUpdateKind, McpRestSourceMode, McpSelectionEditMode,
    McpSelectionTargetMode, McpSetupModeKind, McpSketchEntityMutation, McpSketchFaultKind,
    McpSketchLayerMutation,
};

// ── MCP Authoring, Measurement, Tool Presets, & Setup Mode Outcomes ──────────────────────────────

/// Observation returned when creating a planar face-anchored 3D sketch via MCP `sketch_manage`.
#[derive(Debug, Clone)]
pub struct McpFaceAnchoredSketchObs {
    pub origin_mode: McpFaceOriginMode,
    pub sketch_id: String,
    pub host_face_id: u32,
    pub plane_origin_wcs: [f64; 3],
    pub plane_normal_wcs: [f64; 3],
    pub expected_origin_mode_persisted: bool,
}

/// Observation returned after a single-action sketch entity mutation via MCP `sketch_manage`.
#[derive(Debug, Clone)]
pub struct McpSketchEntityMutationObs {
    pub mutation: McpSketchEntityMutation,
    pub entity_count: usize,
    pub updated_name: Option<String>,
    pub first_entity_id: String,
    pub second_entity_id: String,
    pub original_first_entity_id: String,
    pub changed: bool,
}

/// Observation returned after a single-action sketch layer lifecycle mutation via MCP.
#[derive(Debug, Clone)]
pub struct McpSketchLayerMutationObs {
    pub mutation: McpSketchLayerMutation,
    pub sketch_count: usize,
    pub first_sketch_id: String,
    pub original_first_sketch_id: String,
    pub updated_name: Option<String>,
    pub updated_visible: Option<bool>,
    pub changed: bool,
}

/// Observation returned by MCP `sketch_inspect`.
#[derive(Debug, Clone)]
pub struct McpSketchInspectObs {
    pub sketch_id: String,
    pub entity_count: usize,
    pub closed_region_count: usize,
    pub bbox_width_mm: f64,
    pub bbox_height_mm: f64,
}

/// Observation returned by a single-fault MCP sketch rejection probe.
#[derive(Debug, Clone)]
pub struct McpSketchFaultObs {
    pub fault: McpSketchFaultKind,
    pub rejected: bool,
    pub error_message: String,
    pub sketch_count_after: usize,
}

/// Observation returned by MCP `measure` across edge/vertex/mesh-point/sketch-pair targets.
#[derive(Debug, Clone)]
pub struct McpCadMeasureObs {
    pub target: McpCadMeasureTarget,
    pub has_measurement_payload: bool,
    pub primary_metric_mm: f64,
    pub distance_mm: Option<f64>,
    pub metric_label: String,
}

/// Observation returned by MCP `toolpath_inspect`.
#[derive(Debug, Clone)]
pub struct McpToolpathInspectObs {
    pub op_id: String,
    pub segment_count: usize,
    pub rapid_move_count: usize,
    pub linear_move_count: usize,
    pub cutting_z_min_wcs: f64,
    pub cutting_z_max_wcs: f64,
    pub clearance_z_wcs: f64,
}

/// Observation returned by MCP `tools_calc`.
#[derive(Debug, Clone)]
pub struct McpToolsCalcObs {
    pub diameter_mm: f64,
    pub rpm: f64,
    pub surface_speed_m_min: f64,
    pub sfm: f64,
    pub chipload_mm: f64,
    pub base_feed_mm_min: f64,
    pub thinning_active: bool,
    pub compensated_feed_mm_min: f64,
    pub applied_multiplier: f64,
}

/// Observation returned by MCP `tools_match_preset`.
#[derive(Debug, Clone)]
pub struct McpToolsMatchPresetObs {
    pub tool_id: String,
    pub material_id: String,
    pub derived_rpm: f64,
    pub derived_feed_mm_min: f64,
    pub derived_chipload_mm: f64,
}

/// Observation returned by MCP `tools_manage(action="remove_preset")`.
#[derive(Debug, Clone)]
pub struct McpRemovePresetObs {
    pub tool_id: String,
    pub removed_preset_id: String,
    pub remaining_preset_ids: Vec<String>,
}

/// Observation returned by MCP `tools_manage(action="sync_from_machine")`.
#[derive(Debug, Clone)]
pub struct McpSyncMachineToolsObs {
    pub machine_id: String,
    pub expected_machine_tool_count: usize,
    pub total_project_tools: usize,
    pub added_or_updated_count: usize,
}

/// Observation returned when reading a static MCP catalog resource URI.
#[derive(Debug, Clone)]
pub struct McpStaticCatalogResourceObs {
    pub resource: McpCatalogResourceUri,
    pub uri: String,
    pub item_count: usize,
    pub contains_expected_builtin: bool,
}

/// Observation returned after applying MCP `op_select` in `append` or `toggle` mode.
#[derive(Debug, Clone)]
pub struct McpFaceSelectModeObs {
    pub mode: McpSelectionEditMode,
    pub selection_count: usize,
    pub expected_count: usize,
    pub changed: bool,
}

/// Observation returned after assigning `local_avoid` or `machining` targets via MCP `op_select`.
#[derive(Debug, Clone)]
pub struct McpBoundaryTargetObs {
    pub target: McpSelectionTargetMode,
    pub local_avoid_count: usize,
    pub machining_count: usize,
    pub changed: bool,
}

/// Observation returned after configuring `preceding` or `reference_tool` rest machining via MCP.
#[derive(Debug, Clone)]
pub struct McpRestSourceObs {
    pub mode: McpRestSourceMode,
    pub persisted_is_preceding: bool,
    pub persisted_is_prev_tool: bool,
    pub prev_tool_dia_mm: Option<f64>,
}

/// Observation returned after configuring `relative_box` or `indexed_3plus1` setup modes via MCP.
#[derive(Debug, Clone)]
pub struct McpSetupModeObs {
    pub mode: McpSetupModeKind,
    pub is_relative_box: bool,
    pub is_indexed_3plus1: bool,
    pub is_fixed_box: bool,
    pub is_relative_cylinder: bool,
    pub changed: bool,
}

/// Observation returned by MCP `cad_inspect` on external DXF/SVG/STL or project model_id.
#[derive(Debug, Clone)]
pub struct McpCadInspectAssetObs {
    pub target: McpCadInspectTarget,
    pub format_label: String,
    pub geometry_count: usize,
}

/// Observation returned by MCP `measure(mode="layout_clearances")`.
#[derive(Debug, Clone)]
pub struct McpLayoutClearancesObs {
    pub stock_margin_count: usize,
    pub all_margins_finite: bool,
}

/// Observation returned by MCP `tools_inspect` with `probe_dz_mm`.
#[derive(Debug, Clone)]
pub struct McpToolProfileProbeObs {
    pub tool_id: String,
    pub probe_count: usize,
    pub max_probed_diameter_mm: f64,
}

/// Observation returned after MCP `tools_manage(action="edit")` on a specialty cutter.
#[derive(Debug, Clone)]
pub struct McpSpecialtyCutterEditObs {
    pub cutter: CliSpecialtyCutterKind,
    pub updated_tool_id: String,
    pub changed: bool,
    pub diameter_or_tip_mm: f64,
}

/// Observation returned after MCP global tool clone or sync from global catalog.
#[derive(Debug, Clone)]
pub struct McpGlobalToolActionObs {
    pub duplicated_tool_id: Option<String>,
    pub tool_count: usize,
    pub synced_count: usize,
}

/// Observation returned after MCP contour holding tabs or part-outer-silhouette selection.
#[derive(Debug, Clone)]
pub struct McpContourTabsOrSilObs {
    pub tabs_enabled: bool,
    pub shared_tabs_enabled: bool,
    pub has_outer_silhouette: bool,
    pub selection_count: usize,
}

/// Observation returned after MCP `workholding_add(action="update")` across fixture archetypes.
#[derive(Debug, Clone)]
pub struct McpFixtureUpdateObs {
    pub kind: McpFixtureUpdateKind,
    pub fixture_id: String,
    pub changed: bool,
    pub verified_override: bool,
}

/// Observation returned after MCP `workholding_add(action="set_auto_avoid")`.
#[derive(Debug, Clone)]
pub struct McpAutoAvoidObs {
    pub enabled_in_response: bool,
    pub persisted_enabled: bool,
}

/// Observation returned after MCP `workholding_add(action="update_clamp")`.
#[derive(Debug, Clone)]
pub struct McpUpdateClampObs {
    pub clamp_id: String,
    pub grid_col: i32,
    pub grid_row: i32,
    pub expected_col: i32,
    pub expected_row: i32,
    pub bolt_diameter_mm: f64,
    pub expected_bolt_diameter_mm: f64,
    pub changed: bool,
}

// ── CLI Human Terminal Reports, Tool Presets, Operation Controls, & Flag Options ─────────────────

/// Captured stdout/stderr/exit code for a human-readable CLI terminal report command.
#[derive(Debug, Clone)]
pub struct CliTerminalReportObs {
    pub command_label: String,
    pub exit_code: u8,
    pub stdout: String,
    pub stderr: String,
    pub unit: Option<CliMeasureDisplayUnit>,
}

/// Observation returned after CLI `tools preset add` or `tools preset delete`.
#[derive(Debug, Clone)]
pub struct CliPresetMutationObs {
    pub scope: CliPresetLibraryScope,
    pub exit_code: u8,
    pub stdout: String,
    pub preset_id: String,
    pub present_after: bool,
}

/// Observation returned after a single-fault CLI `tools preset` rejection probe.
#[derive(Debug, Clone)]
pub struct CliPresetFaultObs {
    pub fault: CliInvalidPresetFault,
    pub exit_code: u8,
    pub stderr: String,
    pub stdout: String,
}

/// Observation returned after CLI `op suppress` / `op unsuppress`.
#[derive(Debug, Clone)]
pub struct CliOpSuppressedObs {
    pub exit_code: u8,
    pub stdout: String,
    pub persisted_suppressed: bool,
}

/// Observation returned after CLI `op edit` flag-group mutations.
#[derive(Debug, Clone)]
pub struct CliOpEditFlagsObs {
    pub flag_group: CliOpEditFlagKind,
    pub exit_code: u8,
    pub rest_is_prev_tool: bool,
    pub rest_prev_dia_mm: Option<f64>,
    pub boundary_is_silhouette: bool,
    pub containment_is_inside: bool,
    pub feed_opt_enabled: bool,
    pub feed_opt_chip_thinning: bool,
}

/// Observation returned after CLI `inspect --expand <mode>:<face_id>`.
#[derive(Debug, Clone)]
pub struct CliInspectExpandObs {
    pub mode: CliInspectExpandMode,
    pub exit_code: u8,
    pub expand_mode_slug: String,
    pub has_topology_expansion: bool,
    pub stdout: String,
}

/// Observation returned after CLI `tools add --type <specialty>`.
#[derive(Debug, Clone)]
pub struct CliSpecialtyCutterObs {
    pub cutter: CliSpecialtyCutterKind,
    pub exit_code: u8,
    pub added_tool_id: String,
    pub cutting_diameter_mm: f64,
    pub geometry_kind_matches: bool,
}

/// Observation returned after CLI `machines edit --from-file ...`.
#[derive(Debug, Clone)]
pub struct CliMachineEditObs {
    pub exit_code: u8,
    pub machine_id: String,
    pub expected_max_rpm: f64,
    pub observed_max_rpm: f64,
    pub observed_travel_x_mm: f64,
    pub observed_accel_mm_s2: f64,
}

/// Observation returned after CLI `posts edit --from-file ...`.
#[derive(Debug, Clone)]
pub struct CliPostEditObs {
    pub exit_code: u8,
    pub post_id: String,
    pub expand_drill_cycles: bool,
    pub expected_max_line_length: usize,
    pub observed_max_line_length: Option<usize>,
}

/// Observation returned after CLI workholding geometry/omission flags.
#[derive(Debug, Clone)]
pub struct CliWorkholdingFlagObs {
    pub option: CliWorkholdingFlagOption,
    pub exit_code: u8,
    pub rotary_has_base_plate: Option<bool>,
    pub rotary_chuck_end_positive: Option<bool>,
    pub setup_count_after_flip: Option<usize>,
    pub vise_jaw_thickness_mm: Option<f64>,
}

/// Observation returned after CLI `keepout edit --clear-geometry` or `keepout apply-to-setup --unlink`.
#[derive(Debug, Clone)]
pub struct CliKeepoutFlagObs {
    pub exit_code: u8,
    pub selection_count: usize,
    pub fixture_id_count: usize,
    pub linked_keepout_count: usize,
}

/// Observation returned after CLI sketch creation (`face-anchor`, `polyline`, `text`).
#[derive(Debug, Clone)]
pub struct CliSketchOptionObs {
    pub option: CliSketchCreationOption,
    pub exit_code: u8,
    pub has_planar_face_anchor: bool,
    pub is_wcs_projected_origin: bool,
    pub has_polyline_entity: bool,
    pub has_text_entity: bool,
    pub region_or_stroke_count: usize,
}

/// Observation returned after CLI `tools edit` on a specialty cutter.
#[derive(Debug, Clone)]
pub struct CliSpecialtyEditObs {
    pub cutter: CliSpecialtyEditKind,
    pub exit_code: u8,
    pub updated_diameter_or_tip_mm: f64,
    pub updated_flutes: u32,
}

/// Observation returned after CLI `setup set-wcs` flags.
#[derive(Debug, Clone)]
pub struct CliSetupWcsEditObs {
    pub exit_code: u8,
    pub wcs_slot_label: String,
    pub flip_z: bool,
    pub clock_deg: f64,
    pub stdout: String,
}

/// Typed CLI human report request selector routed through `BddDriver`.
#[derive(Debug, Clone, Copy)]
pub enum CliHumanReportTarget {
    Project(CliHumanProjectReportCmd),
    Profile(CliHumanProfileReportCmd),
    Tool(CliHumanToolReportCmd),
    SetupSketch(CliHumanSetupSketchReportCmd),
    OpCam(CliHumanOpCamReportCmd),
    MeasureUnit(CliMeasureDisplayUnit),
}

/// Context bundle passed into CLI/MCP authoring driver methods.
pub struct SurfaceProjectEnv<'a> {
    pub project: &'a chip_project::ProjectDocument,
    pub model_bytes: Option<(&'a str, &'a [u8])>,
    pub extra_model_files: &'a BTreeMap<String, Vec<u8>>,
}
