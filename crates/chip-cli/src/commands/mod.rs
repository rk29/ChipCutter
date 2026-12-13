pub mod advisor;
pub mod author_util;
pub mod bundle_reload_tools;
pub mod generate;
pub mod generate_sample;
pub mod import_2d;
pub mod import_mesh;
pub mod inspect;
pub mod keepout;
pub mod machines;
pub mod mcp;
pub mod measure;
pub mod op;
pub mod posts;
pub mod project;
pub mod reach;
pub mod setup;
pub mod sketch;
pub mod tools;
pub mod transform_model;
pub mod validate_sim_build;
pub mod verify_gcode;
pub mod workholding;
pub mod workholding_fixtures;
pub mod workholding_plate;

pub use chip_project::{load_primary_cad_for_project, load_project_or_chipz};
use chip_sim::{
    ActiveSimBackendInfo, SimComputeBackendChoice, SimDiagnostic, SimEngineKind, SimResolution,
    SimTimingBreakdown, StockErrorReport, SurfaceFinishReport,
};
use serde::Serialize;

pub fn parse_sim_resolution(raw: &str) -> SimResolution {
    SimResolution::from_str_loose(raw).unwrap_or(SimResolution::Standard)
}

pub fn parse_sim_engine(raw: &str) -> Result<SimEngineKind, String> {
    SimEngineKind::from_str_loose(raw)
}

pub fn parse_sim_backend(raw: &str) -> Result<SimComputeBackendChoice, String> {
    SimComputeBackendChoice::from_str_loose(raw)
}

#[derive(Debug, Serialize)]
pub struct SmoothPreviewReportJson {
    pub raw_vertex_count: usize,
    pub raw_triangle_count: usize,
    pub raw_non_flat_quad_count: usize,
    pub smoothed_vertex_count: usize,
    pub smoothed_triangle_count: usize,
    pub smoothed_non_flat_quad_count: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub volume_delta_mm3: f64,
    pub metrology_invariant: bool,
}

#[derive(Debug, Serialize)]
pub struct RaySpanJson {
    pub t_enter: f64,
    pub t_exit: f64,
    pub length_mm: f64,
    pub entry_wcs: [f64; 3],
    pub exit_wcs: [f64; 3],
}

#[derive(Debug, Serialize)]
pub struct RayProbeResultJson {
    pub origin_wcs: [f64; 3],
    pub dir_wcs: [f64; 3],
    pub hit: bool,
    pub span_count: usize,
    pub spans: Vec<RaySpanJson>,
}

#[derive(Debug, Serialize)]
pub struct TabCheckJson {
    pub op_id: String,
    pub op_name: String,
    pub tab_index: usize,
    pub contour_index: usize,
    pub center_wcs: [f64; 3],
    pub kerf_point_xy: [f64; 2],
    pub width_mm: f64,
    pub height_mm: f64,
    pub is_triangular: bool,
    pub expected_min_bridge_z_wcs: f64,
    pub actual_bridge_z_wcs: f64,
    pub adjacent_kerf_z_wcs: f64,
    pub intact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TabVerificationJson {
    pub total_tabs: usize,
    pub intact_tabs: usize,
    pub failed_tabs: usize,
    pub passed: bool,
    pub checks: Vec<TabCheckJson>,
}

#[derive(Debug, Serialize)]
pub struct RotaryZoneMetricsJson {
    pub sample_count: usize,
    pub rms_mm: f64,
    pub signed_bias_mm: f64,
    pub max_gouge_mm: f64,
    pub in_tol_pct: f64,
}

#[derive(Debug, Serialize)]
pub struct SetupSimReportJson {
    pub setup_id: String,
    pub setup_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub carried_over_from_setup: Option<String>,
    pub engine: SimEngineKind,
    pub stock_kind: String,
    pub resolution: SimResolution,
    pub backend: ActiveSimBackendInfo,
    pub timing: SimTimingBreakdown,
    pub total_time_sec: f64,
    pub total_time_hms: String,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    pub tool_change_time_sec: f64,
    pub initial_stock_volume_mm3: f64,
    pub starting_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_finish_report: Option<SurfaceFinishReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub smooth_preview: Option<SmoothPreviewReportJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ray_probes: Vec<RayProbeResultJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_verification: Option<TabVerificationJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl_triangles: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotary_zone_metrics: Option<RotaryZoneMetricsJson>,
}

#[derive(Debug, Serialize)]
pub struct ProjectSimReportJson {
    pub project_name: String,
    pub passed: bool,
    pub setups: Vec<SetupSimReportJson>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cumulative_error_report: Option<StockErrorReport>,
}

#[derive(Debug, Serialize)]
pub struct BuildFileSummaryJson {
    pub setup_name: String,
    pub post_profile_id: String,
    pub filename: String,
    pub line_count: usize,
    pub max_line_chars: usize,
    pub tool_numbers: Vec<u32>,
    pub operation_names: Vec<String>,
    pub est_time_sec: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct BuildSummaryJson {
    pub project_name: String,
    pub files: Vec<BuildFileSummaryJson>,
    pub simulation: Vec<SetupSimReportJson>,
}
