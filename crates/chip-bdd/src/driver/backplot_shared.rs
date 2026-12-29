//! Shared standalone G-code backplot observation DTOs and report normalizers used uniformly
//! across `InProcessDriver`, `CliDriver`, `GuiDriver`, and `McpDriver` (`M3`).

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use chip_cam::ResolvedStockGeometry;
use chip_gcode::{ParseDiagnosticKind, ParseSeverity, UnitsFallback};
use chip_math::DVec3;
use chip_project::{
    BackplotReport, BackplotStockSource, BackplotStockSpec, BackplotToolBinding,
    BackplotToolSource, VerifyGcodeReportJson,
};
use chip_sim::{SimComputeBackendChoice, SimEngineKind, SimIssueKind, SimResolution, SimSeverity};
use chip_tools::ToolLibrary;
use serde_json::Value;

use crate::registry::StepError;

static BACKPLOT_TMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Normalized parse diagnostic record returned uniformly across all four [`crate::driver::BddDriver`] backends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackplotParseDiagObs {
    pub line: usize,
    pub severity: ParseSeverity,
    pub kind: ParseDiagnosticKind,
    pub code: Option<String>,
    pub message: String,
    pub raw_line: String,
}

/// Normalized simulation diagnostic record returned uniformly across all four [`crate::driver::BddDriver`] backends.
#[derive(Debug, Clone, PartialEq)]
pub struct BackplotSimDiagObs {
    pub severity: SimSeverity,
    pub kind: SimIssueKind,
    pub source_line: Option<usize>,
    pub source_gcode: Option<String>,
    pub location_wcs: DVec3,
    pub message: String,
}

/// Resolved cutter geometry details captured per `T#` slot during standalone backplot verification.
#[derive(Debug, Clone, PartialEq)]
pub struct BackplotResolvedToolDetail {
    pub source: BackplotToolSource,
    pub kind: String,
    pub diameter_mm: f64,
    pub tip_diameter_mm: Option<f64>,
    pub included_angle_deg: Option<f64>,
    pub taper_angle_deg: Option<f64>,
}

/// Unified outcome of running standalone external G-code backplot across any [`crate::driver::DriverKind`].
#[derive(Debug, Clone)]
pub struct BackplotRunObservation {
    pub label: String,
    pub passed: bool,
    pub initial_units: UnitsFallback,
    pub detected_rotary_axis: Option<char>,
    pub total_segments: usize,
    pub section_count: usize,
    pub tool_numbers_used: Vec<u32>,
    pub stock_source: BackplotStockSource,
    pub stock_kind: String,
    pub stock_size_mm: [f64; 3],
    pub stock_rotary_axis: Option<char>,
    pub header_tool_numbers: Vec<u32>,
    pub header_tool_diameters_mm: BTreeMap<u32, f64>,
    pub header_wcs_origin_hint: Option<String>,
    pub header_safe_clearance_z_mm: Option<f64>,
    pub header_safe_retract_z_mm: Option<f64>,
    pub resolved_tools: BTreeMap<u32, (BackplotToolSource, f64)>,
    pub resolved_tool_details: BTreeMap<u32, BackplotResolvedToolDetail>,
    pub total_time_sec: f64,
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub machine_warnings: Vec<String>,
    pub parse_diagnostics: Vec<BackplotParseDiagObs>,
    pub sim_diagnostics: Vec<BackplotSimDiagObs>,
}

/// Parameters for [`crate::driver::BddDriver::run_standalone_backplot`].
pub struct DriverBackplotRequest<'a> {
    pub label: &'a str,
    pub gcode_text: &'a str,
    pub tool_overrides: &'a BTreeMap<u32, BackplotToolBinding>,
    pub cli_tool_specs: &'a [String],
    pub tool_library: Option<&'a ToolLibrary>,
    pub stock: BackplotStockSpec,
    pub machine_id: Option<&'a str>,
    pub target_stl_bytes: Option<&'a [u8]>,
    pub engine: SimEngineKind,
    pub backend_choice: SimComputeBackendChoice,
    pub resolution: SimResolution,
}

/// Scoped temporary workspace directory for driver-level standalone backplot files.
pub(crate) struct ScopedBackplotTempDir(pub(crate) PathBuf);

impl ScopedBackplotTempDir {
    pub(crate) fn new(tag: &str) -> Result<Self, StepError> {
        let id = BACKPLOT_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "chipbdd_backplot_{tag}_{}_{id}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| StepError::Execution(format!("failed to create temp dir: {e}")))?;
        Ok(Self(dir))
    }
}

impl Drop for ScopedBackplotTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Converts a domain [`BackplotReport`] into a normalized [`BackplotRunObservation`].
pub(crate) fn observe_backplot_report(label: &str, rep: &BackplotReport) -> BackplotRunObservation {
    let parse_diagnostics: Vec<BackplotParseDiagObs> = rep
        .parse_diagnostics
        .iter()
        .map(|d| BackplotParseDiagObs {
            line: d.line,
            severity: d.severity,
            kind: d.kind,
            code: d.code.clone(),
            message: d.message.clone(),
            raw_line: d.raw_line.clone(),
        })
        .collect();
    let cutting_distance_mm: f64 = rep
        .parsed
        .sections
        .iter()
        .map(|s| s.toolpath.stats.cutting_distance_mm)
        .sum();
    let rapid_distance_mm: f64 = rep
        .parsed
        .sections
        .iter()
        .map(|s| s.toolpath.stats.rapid_distance_mm)
        .sum();
    let (total_time_sec, sim_diagnostics) = if let Some(sim) = &rep.sim_result {
        let diags = sim
            .diagnostics
            .iter()
            .map(|d| BackplotSimDiagObs {
                severity: d.severity,
                kind: d.kind,
                source_line: d.source_line,
                source_gcode: d.source_gcode.clone(),
                location_wcs: d.location_wcs,
                message: d.message.clone(),
            })
            .collect();
        (sim.timeline.total_time_sec, diags)
    } else {
        (0.0, Vec::new())
    };
    let header_tool_numbers: Vec<u32> = rep
        .resolved_tools
        .values()
        .filter(|r| r.source == BackplotToolSource::HeaderComment)
        .map(|r| r.tool_number)
        .collect();
    let header_tool_diameters_mm: BTreeMap<u32, f64> = rep
        .resolved_tools
        .values()
        .filter(|r| r.source == BackplotToolSource::HeaderComment)
        .map(|r| (r.tool_number, r.tool.geometry.cutting_diameter_mm()))
        .collect();
    let resolved_tools: BTreeMap<u32, (BackplotToolSource, f64)> = rep
        .resolved_tools
        .values()
        .map(|r| {
            (
                r.tool_number,
                (r.source, r.tool.geometry.cutting_diameter_mm()),
            )
        })
        .collect();
    let resolved_tool_details: BTreeMap<u32, BackplotResolvedToolDetail> = rep
        .resolved_tools
        .values()
        .map(|r| {
            let (tip_diameter_mm, included_angle_deg, taper_angle_deg) = match r.tool.geometry {
                chip_tools::CutterGeometry::ChamferMill {
                    tip_diameter_mm,
                    included_angle_deg,
                    ..
                } => (Some(tip_diameter_mm), Some(included_angle_deg), None),
                chip_tools::CutterGeometry::TaperedBallEndmill {
                    tip_diameter_mm,
                    taper_angle_deg,
                    ..
                } => (Some(tip_diameter_mm), None, Some(taper_angle_deg)),
                _ => (None, None, None),
            };
            (
                r.tool_number,
                BackplotResolvedToolDetail {
                    source: r.source,
                    kind: r.tool.geometry.kind_label().to_string(),
                    diameter_mm: r.tool.geometry.cutting_diameter_mm(),
                    tip_diameter_mm,
                    included_angle_deg,
                    taper_angle_deg,
                },
            )
        })
        .collect();
    let stock_aabb = rep.resolved_stock.geometry.aabb_wcs();
    let stock_sz = stock_aabb.max - stock_aabb.min;
    let stock_kind = match rep.resolved_stock.geometry {
        ResolvedStockGeometry::Box { .. } => "box",
        ResolvedStockGeometry::Cylinder { .. } => "cylinder",
    }
    .to_string();
    let stock_rotary_axis = rep.resolved_stock.rotary.map(|r| r.axis_letter);
    BackplotRunObservation {
        label: label.to_string(),
        passed: rep.passed,
        initial_units: rep.parsed.initial_units,
        detected_rotary_axis: rep.parsed.detected_rotary_axis,
        total_segments: rep.parsed.total_segments,
        section_count: rep.parsed.sections.len(),
        tool_numbers_used: rep.parsed.tool_numbers_used.clone(),
        stock_source: rep.resolved_stock.source,
        stock_kind,
        stock_size_mm: [stock_sz.x, stock_sz.y, stock_sz.z],
        stock_rotary_axis,
        header_tool_numbers,
        header_tool_diameters_mm,
        header_wcs_origin_hint: rep.parsed.header.wcs_origin_hint.clone(),
        header_safe_clearance_z_mm: rep.parsed.header.safe_clearance_z_mm,
        header_safe_retract_z_mm: rep.parsed.header.safe_retract_z_mm,
        resolved_tools,
        resolved_tool_details,
        total_time_sec,
        cutting_distance_mm,
        rapid_distance_mm,
        removed_volume_mm3: rep.removed_volume_mm3(),
        critical_error_count: rep.critical_error_count(),
        warning_count: rep.warning_count(),
        machine_warnings: rep.machine_warnings.clone(),
        parse_diagnostics,
        sim_diagnostics,
    }
}

/// Converts a `verify-gcode --json` / MCP `verify_gcode` JSON payload into a normalized
/// [`BackplotRunObservation`] via the canonical [`VerifyGcodeReportJson`] DTO.
pub(crate) fn parse_cli_json_observation(
    label: &str,
    json: &Value,
    exit_code: u8,
) -> Result<BackplotRunObservation, StepError> {
    let dto: VerifyGcodeReportJson = serde_json::from_value(json.clone())
        .map_err(|e| StepError::Execution(format!("invalid VerifyGcodeReportJson payload: {e}")))?;
    if dto.passed && exit_code != 0 {
        return Err(StepError::Assertion(format!(
            "CLI verify-gcode reported passed=true but exited {exit_code}"
        )));
    }
    if !dto.passed && exit_code == 0 {
        return Err(StepError::Assertion(
            "CLI verify-gcode reported passed=false but exited 0".to_string(),
        ));
    }

    let initial_units = match dto.parse_summary.initial_units.as_str() {
        "in" => UnitsFallback::Inches,
        _ => UnitsFallback::Millimeters,
    };
    let header_tool_numbers: Vec<u32> = dto
        .resolved_tools
        .iter()
        .filter(|t| t.source == BackplotToolSource::HeaderComment)
        .map(|t| t.tool_number)
        .collect();
    let header_tool_diameters_mm: BTreeMap<u32, f64> = dto
        .resolved_tools
        .iter()
        .filter(|t| t.source == BackplotToolSource::HeaderComment)
        .map(|t| (t.tool_number, t.diameter_mm))
        .collect();
    let resolved_tools: BTreeMap<u32, (BackplotToolSource, f64)> = dto
        .resolved_tools
        .iter()
        .map(|t| (t.tool_number, (t.source, t.diameter_mm)))
        .collect();
    let resolved_tool_details: BTreeMap<u32, BackplotResolvedToolDetail> = dto
        .resolved_tools
        .into_iter()
        .map(|t| {
            (
                t.tool_number,
                BackplotResolvedToolDetail {
                    source: t.source,
                    kind: t.kind,
                    diameter_mm: t.diameter_mm,
                    tip_diameter_mm: t.tip_diameter_mm,
                    included_angle_deg: t.included_angle_deg,
                    taper_angle_deg: t.taper_angle_deg,
                },
            )
        })
        .collect();
    let (total_time_sec, cutting_distance_mm, rapid_distance_mm) =
        dto.timeline.as_ref().map_or((0.0, 0.0, 0.0), |tl| {
            (
                tl.total_time_sec,
                tl.cutting_distance_mm,
                tl.rapid_distance_mm,
            )
        });
    let parse_diagnostics: Vec<BackplotParseDiagObs> = dto
        .parse_diagnostics
        .into_iter()
        .map(|diag| BackplotParseDiagObs {
            line: diag.line,
            severity: diag.severity,
            kind: diag.kind,
            code: diag.code,
            message: diag.message,
            raw_line: diag.raw_line,
        })
        .collect();
    let sim_diagnostics: Vec<BackplotSimDiagObs> = dto
        .diagnostics
        .into_iter()
        .map(|diag| BackplotSimDiagObs {
            severity: diag.severity,
            kind: diag.kind,
            source_line: diag.source_line,
            source_gcode: diag.source_gcode,
            location_wcs: diag.location_wcs,
            message: diag.message,
        })
        .collect();

    Ok(BackplotRunObservation {
        label: label.to_string(),
        passed: dto.passed,
        initial_units,
        detected_rotary_axis: dto.parse_summary.detected_rotary_axis,
        total_segments: dto.parse_summary.total_segments,
        section_count: dto.parse_summary.section_count,
        tool_numbers_used: dto.parse_summary.tool_numbers_used,
        stock_source: dto.resolved_stock.source,
        stock_kind: dto.resolved_stock.kind,
        stock_size_mm: dto.resolved_stock.size_mm,
        stock_rotary_axis: dto.resolved_stock.rotary_axis,
        header_tool_numbers,
        header_tool_diameters_mm,
        header_wcs_origin_hint: dto.parse_summary.wcs_origin_hint,
        header_safe_clearance_z_mm: dto.parse_summary.safe_clearance_z_mm,
        header_safe_retract_z_mm: dto.parse_summary.safe_retract_z_mm,
        resolved_tools,
        resolved_tool_details,
        total_time_sec,
        cutting_distance_mm,
        rapid_distance_mm,
        removed_volume_mm3: dto.removed_volume_mm3,
        critical_error_count: dto.critical_error_count,
        warning_count: dto.warning_count,
        machine_warnings: dto.machine_warnings,
        parse_diagnostics,
        sim_diagnostics,
    })
}
