//! JSON DTO schemas and enum/domain converters shared across [`super::McpDriver`] submodules.

use std::collections::BTreeMap;

use chip_cad::MeshUnitKind;
use chip_cam::{
    FixturePlatePreset, GeneratedToolpath, PinWcsZDatum, ProbedPinDatumSummary, ReachIssueKind,
    ReachSeverity, RotaryAxisKind, RotaryDirection, RotaryDriveMode, RotaryUnwindMode, StockAxis,
};
use chip_project::{ProjectMachinabilityReport, ValidationDiagnostic};
use chip_sim::{SimDiagnostic, SimEngineKind, SimResolution};
use chip_sketch::{HersheyFontKind, VectorImportUnits};
use chip_stock::StockErrorReport;
use chip_tools::FusionImportError;
use serde::{Deserialize, Serialize};

use crate::driver::{
    DriverRayProbeResult, DriverRaySpan, DriverRotaryZoneMetrics, DriverSimResult,
    DriverSmoothPreviewSummary, DriverTabCheck, DriverTabVerification,
};

#[derive(Debug, Deserialize)]
pub(super) struct ValidateReportMcpJson {
    pub(super) passed: bool,
    pub(super) diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    pub(super) physics: Option<ProjectMachinabilityReport>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SmoothPreviewMcpJson {
    pub(super) raw_vertex_count: usize,
    pub(super) raw_triangle_count: usize,
    pub(super) raw_non_flat_quad_count: usize,
    pub(super) smoothed_vertex_count: usize,
    pub(super) smoothed_triangle_count: usize,
    pub(super) smoothed_non_flat_quad_count: usize,
    pub(super) volume_before_mm3: f64,
    pub(super) volume_after_mm3: f64,
    pub(super) volume_delta_mm3: f64,
    pub(super) metrology_invariant: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct RaySpanMcpJson {
    pub(super) t_enter: f64,
    pub(super) t_exit: f64,
    pub(super) length_mm: f64,
    pub(super) entry_wcs: [f64; 3],
    pub(super) exit_wcs: [f64; 3],
}

#[derive(Debug, Deserialize)]
pub(super) struct RayProbeResultMcpJson {
    pub(super) origin_wcs: [f64; 3],
    pub(super) dir_wcs: [f64; 3],
    pub(super) hit: bool,
    pub(super) span_count: usize,
    #[serde(default)]
    pub(super) spans: Vec<RaySpanMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TabCheckMcpJson {
    pub(super) op_id: String,
    pub(super) op_name: String,
    pub(super) tab_index: usize,
    pub(super) expected_min_bridge_z_wcs: f64,
    pub(super) actual_bridge_z_wcs: f64,
    pub(super) adjacent_kerf_z_wcs: f64,
    pub(super) intact: bool,
    #[serde(default)]
    pub(super) detail: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TabVerificationMcpJson {
    pub(super) total_tabs: usize,
    pub(super) intact_tabs: usize,
    pub(super) failed_tabs: usize,
    pub(super) passed: bool,
    #[serde(default)]
    pub(super) checks: Vec<TabCheckMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RotaryZoneMetricsMcpJson {
    pub(super) sample_count: usize,
    pub(super) rms_mm: f64,
    pub(super) signed_bias_mm: f64,
    pub(super) max_gouge_mm: f64,
    pub(super) in_tol_pct: f64,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SimBackendMcpJson {
    #[serde(default)]
    pub(super) is_gpu: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct SetupSimReportMcpJson {
    #[serde(default)]
    pub(super) carried_over_from_setup: Option<String>,
    #[serde(default)]
    pub(super) stock_kind: String,
    #[serde(default)]
    pub(super) backend: SimBackendMcpJson,
    pub(super) initial_stock_volume_mm3: f64,
    #[serde(default)]
    pub(super) starting_stock_volume_mm3: Option<f64>,
    pub(super) remaining_stock_volume_mm3: f64,
    #[serde(default)]
    pub(super) removed_volume_mm3: f64,
    #[serde(default)]
    pub(super) total_time_sec: f64,
    pub(super) critical_error_count: usize,
    pub(super) warning_count: usize,
    #[serde(default)]
    pub(super) diagnostics: Vec<SimDiagnostic>,
    #[serde(default)]
    pub(super) error_report: Option<StockErrorReport>,
    #[serde(default)]
    pub(super) surface_finish_report: Option<chip_sim::SurfaceFinishReport>,
    #[serde(default)]
    pub(super) smooth_preview: Option<SmoothPreviewMcpJson>,
    #[serde(default)]
    pub(super) ray_probes: Vec<RayProbeResultMcpJson>,
    #[serde(default)]
    pub(super) tab_verification: Option<TabVerificationMcpJson>,
    #[serde(default)]
    pub(super) rotary_zone_metrics: Option<RotaryZoneMetricsMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ProjectSimReportMcpJson {
    pub(super) passed: bool,
    pub(super) setups: Vec<SetupSimReportMcpJson>,
    #[serde(default)]
    pub(super) cumulative_error_report: Option<StockErrorReport>,
}

#[derive(Debug, Deserialize)]
pub(super) struct BuildFileSummaryMcpJson {
    pub(super) filename: String,
    pub(super) line_count: usize,
    #[serde(default)]
    pub(super) max_line_chars: usize,
    #[serde(default)]
    pub(super) tool_numbers: Vec<u32>,
    #[serde(default)]
    pub(super) operation_names: Vec<String>,
    #[serde(default)]
    pub(super) est_time_sec: f64,
    #[serde(default)]
    pub(super) warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct BuildSummaryMcpJson {
    pub(super) files: Vec<BuildFileSummaryMcpJson>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ClBundleOpMcpJson {
    pub(super) setup_id: String,
    pub(super) op_id: String,
    pub(super) toolpath: GeneratedToolpath,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct ClBundleMcpJson {
    pub(super) schema_version: u32,
    pub(super) project_name: String,
    pub(super) operations: BTreeMap<String, ClBundleOpMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachFaceIssueMcpJson {
    pub(super) face_id: Option<u32>,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) measured_value_mm: f64,
    pub(super) limit_value_mm: f64,
    pub(super) detail: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachEdgeIssueMcpJson {
    pub(super) edge_id: Option<u32>,
    pub(super) kind: String,
    pub(super) severity: String,
    pub(super) measured_value_mm: f64,
    pub(super) limit_value_mm: f64,
    pub(super) detail: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct ReachReportMcpJson {
    pub(super) tool_name: String,
    pub(super) tool_diameter_mm: f64,
    pub(super) tool_flute_length_mm: f64,
    pub(super) tool_effective_reach_mm: f64,
    pub(super) tool_stickout_length_mm: f64,
    #[serde(default)]
    pub(super) min_internal_radius_mm: Option<f64>,
    pub(super) has_sharp_internal_corners: bool,
    pub(super) max_feature_depth_mm: f64,
    pub(super) amber_count: usize,
    pub(super) crimson_count: usize,
    pub(super) tight_corner_count: usize,
    pub(super) narrow_slot_count: usize,
    pub(super) flute_exceeded_count: usize,
    pub(super) stickout_exceeded_count: usize,
    #[serde(default)]
    pub(super) face_issues: Vec<ReachFaceIssueMcpJson>,
    #[serde(default)]
    pub(super) edge_issues: Vec<ReachEdgeIssueMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct FrameMcpJson {
    pub(super) origin_mm: [f64; 3],
    pub(super) x_axis: [f64; 3],
    pub(super) y_axis: [f64; 3],
    pub(super) z_axis: [f64; 3],
}

#[derive(Debug, Deserialize)]
pub(super) struct RotaryEnvelopeMcpJson {
    pub(super) mode: RotaryDriveMode,
    pub(super) axis: RotaryAxisKind,
    pub(super) direction: RotaryDirection,
    pub(super) axis_letter: char,
    pub(super) center_wcs: [f64; 3],
    pub(super) stock_u_min_mm: f64,
    pub(super) stock_u_max_mm: f64,
    pub(super) stock_outer_radius_mm: f64,
    pub(super) clearance_radius_mm: f64,
    pub(super) chuck_end_positive: bool,
    pub(super) chuck_u_min_mm: f64,
    pub(super) chuck_u_max_mm: f64,
    pub(super) chuck_radius_mm: f64,
    #[serde(default)]
    pub(super) tailstock_tip_u_mm: Option<f64>,
    pub(super) unwind_mode: RotaryUnwindMode,
}

#[derive(Debug, Deserialize)]
pub(super) struct StockCylinderMcpJson {
    pub(super) axis: StockAxis,
    pub(super) center_wcs: [f64; 3],
    pub(super) radius_mm: f64,
    pub(super) min_axial_mm: f64,
    pub(super) max_axial_mm: f64,
}

#[derive(Debug, Deserialize)]
pub(super) struct SetupResolvedMcpJson {
    pub(super) wcs_frame: FrameMcpJson,
    pub(super) stock_aabb_min_wcs: [f64; 3],
    pub(super) stock_aabb_max_wcs: [f64; 3],
    #[serde(default)]
    pub(super) stock_cylinder: Option<StockCylinderMcpJson>,
    pub(super) model_aabb_min_wcs: [f64; 3],
    pub(super) model_aabb_max_wcs: [f64; 3],
    pub(super) clearance_z_wcs: f64,
    pub(super) retract_z_wcs: f64,
    #[serde(default)]
    pub(super) rotary_envelope: Option<RotaryEnvelopeMcpJson>,
    #[serde(default)]
    pub(super) probed_pin_datum: Option<ProbedPinDatumSummary>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SetupInspectMcpJson {
    pub(super) resolved: Option<SetupResolvedMcpJson>,
}

#[derive(Debug, Deserialize)]
pub(super) struct PlateFlipWizardMcpJson {
    pub(super) preset: FixturePlatePreset,
    pub(super) grid_pitch_mm: f64,
    pub(super) pin_spacing_mm: f64,
    pub(super) pin_grid_coords: Vec<[i32; 2]>,
    pub(super) setup2_pin_grid_coords: Vec<[i32; 2]>,
    pub(super) clamp_grid_coords: Vec<[i32; 2]>,
    pub(super) max_flip_alignment_error_mm: f64,
    pub(super) probed_pin_wcs: bool,
    pub(super) emit_probe_macro: bool,
    #[serde(default)]
    pub(super) vise_prep_setup_idx: Option<usize>,
    pub(super) setup1_idx: usize,
    pub(super) setup2_idx: usize,
}

pub(super) fn convert_sim_report(s: SetupSimReportMcpJson) -> DriverSimResult {
    DriverSimResult {
        carried_over_from_setup: s.carried_over_from_setup,
        stock_kind: s.stock_kind,
        initial_stock_volume_mm3: s.initial_stock_volume_mm3,
        starting_stock_volume_mm3: s
            .starting_stock_volume_mm3
            .unwrap_or(s.initial_stock_volume_mm3),
        remaining_stock_volume_mm3: s.remaining_stock_volume_mm3,
        removed_volume_mm3: s.removed_volume_mm3,
        total_time_sec: s.total_time_sec,
        critical_error_count: s.critical_error_count,
        warning_count: s.warning_count,
        diagnostics: s.diagnostics,
        error_report: s.error_report,
        surface_finish_report: s.surface_finish_report,
        smooth_preview: s.smooth_preview.map(|sp| DriverSmoothPreviewSummary {
            raw_vertex_count: sp.raw_vertex_count,
            raw_triangle_count: sp.raw_triangle_count,
            raw_non_flat_quad_count: sp.raw_non_flat_quad_count,
            smoothed_vertex_count: sp.smoothed_vertex_count,
            smoothed_triangle_count: sp.smoothed_triangle_count,
            smoothed_non_flat_quad_count: sp.smoothed_non_flat_quad_count,
            volume_before_mm3: sp.volume_before_mm3,
            volume_after_mm3: sp.volume_after_mm3,
            volume_delta_mm3: sp.volume_delta_mm3,
            metrology_invariant: sp.metrology_invariant,
        }),
        ray_probes: s
            .ray_probes
            .into_iter()
            .map(|rp| DriverRayProbeResult {
                origin_wcs: rp.origin_wcs,
                dir_wcs: rp.dir_wcs,
                hit: rp.hit,
                span_count: rp.span_count,
                spans: rp
                    .spans
                    .into_iter()
                    .map(|sp| DriverRaySpan {
                        t_enter: sp.t_enter,
                        t_exit: sp.t_exit,
                        length_mm: sp.length_mm,
                        entry_wcs: sp.entry_wcs,
                        exit_wcs: sp.exit_wcs,
                    })
                    .collect(),
            })
            .collect(),
        tab_verification: s.tab_verification.map(|tv| DriverTabVerification {
            total_tabs: tv.total_tabs,
            intact_tabs: tv.intact_tabs,
            failed_tabs: tv.failed_tabs,
            passed: tv.passed,
            checks: tv
                .checks
                .into_iter()
                .map(|c| DriverTabCheck {
                    op_id: c.op_id,
                    op_name: c.op_name,
                    tab_index: c.tab_index,
                    expected_min_bridge_z_wcs: c.expected_min_bridge_z_wcs,
                    actual_bridge_z_wcs: c.actual_bridge_z_wcs,
                    adjacent_kerf_z_wcs: c.adjacent_kerf_z_wcs,
                    intact: c.intact,
                    detail: c.detail,
                })
                .collect(),
        }),
        rotary_zone_metrics: s.rotary_zone_metrics.map(|m| DriverRotaryZoneMetrics {
            sample_count: m.sample_count,
            rms_mm: m.rms_mm,
            signed_bias_mm: m.signed_bias_mm,
            max_gouge_mm: m.max_gouge_mm,
            in_tol_pct: m.in_tol_pct,
        }),
        full_result: None,
        backend_is_gpu: s.backend.is_gpu,
        exported_stock_stl_bytes: None,
    }
}

pub(super) fn parse_reach_issue_kind(s: &str) -> ReachIssueKind {
    match s {
        "narrow_slot_blocked" => ReachIssueKind::NarrowSlotBlocked,
        "exceeds_flute_length" => ReachIssueKind::ExceedsFluteLength,
        "exceeds_stickout" => ReachIssueKind::ExceedsStickout,
        _ => ReachIssueKind::TightCorner,
    }
}

pub(super) fn parse_reach_severity(s: &str) -> ReachSeverity {
    if s == "critical" {
        ReachSeverity::Critical
    } else {
        ReachSeverity::Warning
    }
}

pub(super) fn hershey_mcp_name(font: HersheyFontKind) -> &'static str {
    match font {
        HersheyFontKind::SimplexSans => "hershey_simplex",
        HersheyFontKind::DuplexRoman => "hershey_duplex",
        HersheyFontKind::Mono => "hershey_mono",
        HersheyFontKind::Script => "hershey_script",
    }
}

pub(super) fn mesh_unit_mcp_arg(unit: Option<MeshUnitKind>) -> Option<&'static str> {
    match unit {
        None => None,
        Some(MeshUnitKind::Millimeter) => Some("mm"),
        Some(MeshUnitKind::Inch) => Some("in"),
        Some(MeshUnitKind::Centimeter) => Some("cm"),
        Some(MeshUnitKind::Meter) => Some("m"),
        Some(MeshUnitKind::Foot) | Some(MeshUnitKind::Micron) => Some("mm"),
    }
}

pub(super) fn sim_engine_mcp_arg(engine: SimEngineKind) -> &'static str {
    match engine {
        SimEngineKind::Heightmap => "heightmap",
        SimEngineKind::TriDexel => "tri-dexel",
    }
}

pub(super) fn sim_resolution_mcp_arg(res: SimResolution) -> &'static str {
    match res {
        SimResolution::Standard => "standard",
        SimResolution::Fine => "fine",
        SimResolution::Ultra => "ultra",
    }
}

pub(super) fn vector_units_mcp_arg(units: VectorImportUnits) -> &'static str {
    match units {
        VectorImportUnits::Millimeters => "mm",
        VectorImportUnits::Inches => "in",
        VectorImportUnits::Centimeters => "cm",
        VectorImportUnits::AutoDetect {
            fallback: chip_math::DisplayUnit::Inch,
        } => "auto_in",
        VectorImportUnits::AutoDetect { .. } => "auto",
    }
}

pub(super) fn plate_preset_mcp_arg(preset: FixturePlatePreset) -> &'static str {
    match preset {
        FixturePlatePreset::SmwMetric20mm => "smw_metric",
        FixturePlatePreset::SmwCarveraAir20mm => "smw_carvera_air",
        FixturePlatePreset::SmwImperialHalfInch => "smw_imperial",
        FixturePlatePreset::SmwImperialOneInch => "smw_imperial_1in",
        FixturePlatePreset::SmwMicro10mm => "smw_micro",
        FixturePlatePreset::Custom => "custom",
    }
}

pub(super) fn pin_z_datum_mcp_arg(z: PinWcsZDatum) -> &'static str {
    match z {
        PinWcsZDatum::StockTop => "stock_top",
        PinWcsZDatum::PlateTop => "plate_top",
        PinWcsZDatum::PinTop => "pin_top",
        PinWcsZDatum::StockBottom => "stock_bottom",
    }
}

pub(super) fn synthetic_fusion_json_error() -> FusionImportError {
    match serde_json::from_str::<serde_json::Value>("{invalid") {
        Err(e) => FusionImportError::Json(e),
        Ok(_) => unreachable!(),
    }
}
