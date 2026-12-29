//! JSON DTO schemas and enum/domain converters shared across [`super::McpDriver`] submodules.

use chip_cad::MeshUnitKind;
use chip_cam::{FixturePlatePreset, PinWcsZDatum, ReachIssueKind, ReachSeverity};
use chip_project::{ProjectMachinabilityReport, ValidationDiagnostic};
use chip_sim::{SimEngineKind, SimResolution};
use chip_sketch::{HersheyFontKind, VectorImportUnits};
use chip_tools::FusionImportError;
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub(super) struct ValidateReportMcpJson {
    pub(super) passed: bool,
    pub(super) diagnostics: Vec<ValidationDiagnostic>,
    #[serde(default)]
    pub(super) physics: Option<ProjectMachinabilityReport>,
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
