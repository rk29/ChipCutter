//! Canonical JSON report DTOs for standalone G-code backplot & verification
//! (`chipcutter verify-gcode --json`, standalone MCP `verify_gcode`, and embedded GUI MCP
//! `verify_gcode`).

use chip_cam::ResolvedStockGeometry;
use chip_gcode::{ParseDiagnostic, UnitsFallback};
use chip_sim::{
    ActiveSimBackendInfo, SimDiagnostic, SimEngineKind, SimResolution, StockErrorReport,
    format_cycle_time_hms,
};
use chip_tools::CutterGeometry;
use serde::{Deserialize, Serialize};

use crate::backplot::{BackplotReport, BackplotStockSource, BackplotToolSource};

/// Parsed G-code program header, modal state, and segment summary inside [`VerifyGcodeReportJson`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackplotParseSummaryJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    pub initial_units: String,
    pub active_wcs: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_rotary_axis: Option<char>,
    pub total_lines: usize,
    pub section_count: usize,
    pub total_segments: usize,
    pub tool_numbers_used: Vec<u32>,
    pub parse_error_count: usize,
    pub parse_warning_count: usize,
    pub program_ended: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wcs_origin_hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_clearance_z_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub safe_retract_z_mm: Option<f64>,
}

/// Resolved cutter geometry and provenance for a single `T#` slot inside [`VerifyGcodeReportJson`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackplotResolvedToolJson {
    pub tool_number: u32,
    pub name: String,
    pub kind: String,
    pub diameter_mm: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_diameter_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub included_angle_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taper_angle_deg: Option<f64>,
    pub flute_length_mm: f64,
    pub stickout_length_mm: f64,
    pub shank_diameter_mm: f64,
    pub source: BackplotToolSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// Resolved raw stock envelope and provenance inside [`VerifyGcodeReportJson`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackplotResolvedStockJson {
    pub source: BackplotStockSource,
    pub kind: String,
    pub bounds_min_wcs: [f64; 3],
    pub bounds_max_wcs: [f64; 3],
    pub size_mm: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_axis: Option<char>,
}

/// Cycle-time and travel-distance summary for simulated standalone G-code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackplotTimelineJson {
    pub total_time_sec: f64,
    pub total_time_hms: String,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    pub tool_change_time_sec: f64,
    pub cutting_distance_mm: f64,
    pub rapid_distance_mm: f64,
}

/// Canonical top-level standalone G-code verification report shared across CLI, Standalone MCP,
/// and Embedded GUI MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyGcodeReportJson {
    pub passed: bool,
    pub strict: bool,
    pub passed_strict: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    pub engine: SimEngineKind,
    pub resolution: SimResolution,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<ActiveSimBackendInfo>,
    pub parse_summary: BackplotParseSummaryJson,
    #[serde(default)]
    pub parse_diagnostics: Vec<ParseDiagnostic>,
    #[serde(default)]
    pub resolved_tools: Vec<BackplotResolvedToolJson>,
    pub resolved_stock: BackplotResolvedStockJson,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub machine_warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<BackplotTimelineJson>,
    pub initial_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    #[serde(default)]
    pub fallback_warning_count: usize,
    #[serde(default)]
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sim_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl_triangles: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_path: Option<String>,
}

impl VerifyGcodeReportJson {
    /// Projects a [`BackplotReport`] into its canonical JSON representation using the simulated
    /// engine/resolution when available (defaulting to `TriDexel` / `Standard` when simulation did
    /// not run) and the canonical [`BackplotReport`] tally helpers.
    #[must_use]
    pub fn from_report(report: &BackplotReport, strict: bool) -> Self {
        let engine = report
            .sim_result
            .as_ref()
            .map_or(SimEngineKind::TriDexel, |s| s.engine);
        let resolution = report
            .sim_result
            .as_ref()
            .map_or(SimResolution::Standard, |s| s.resolution);
        Self::from_report_with_options(report, engine, resolution, strict, None, None, None)
    }

    /// Projects a [`BackplotReport`] into its canonical JSON representation with explicit
    /// `engine`, `resolution`, `strict`, and optional export/report file metadata.
    #[must_use]
    pub fn from_report_with_options(
        report: &BackplotReport,
        engine: SimEngineKind,
        resolution: SimResolution,
        strict: bool,
        exported_stock_stl: Option<String>,
        exported_stock_stl_triangles: Option<usize>,
        report_path: Option<String>,
    ) -> Self {
        let resolved_tools: Vec<BackplotResolvedToolJson> = report
            .resolved_tools
            .values()
            .map(|r| {
                let (tip_diameter_mm, included_angle_deg, taper_angle_deg) = match r.tool.geometry {
                    CutterGeometry::ChamferMill {
                        tip_diameter_mm,
                        included_angle_deg,
                        ..
                    } => (Some(tip_diameter_mm), Some(included_angle_deg), None),
                    CutterGeometry::TaperedBallEndmill {
                        tip_diameter_mm,
                        taper_angle_deg,
                        ..
                    } => (Some(tip_diameter_mm), None, Some(taper_angle_deg)),
                    _ => (None, None, None),
                };
                BackplotResolvedToolJson {
                    tool_number: r.tool_number,
                    name: r.tool.name.clone(),
                    kind: r.tool.geometry.kind_label().to_string(),
                    diameter_mm: r.tool.geometry.cutting_diameter_mm(),
                    tip_diameter_mm,
                    included_angle_deg,
                    taper_angle_deg,
                    flute_length_mm: r.tool.geometry.flute_length_mm(),
                    stickout_length_mm: r.tool.stickout_length_mm,
                    shank_diameter_mm: r.tool.geometry.shank_diameter_mm(),
                    source: r.source,
                    warning: r.warning.clone(),
                }
            })
            .collect();

        let stock_aabb = report.resolved_stock.geometry.aabb_wcs();
        let stock_size = stock_aabb.max - stock_aabb.min;
        let stock_kind = match report.resolved_stock.geometry {
            ResolvedStockGeometry::Box { .. } => "box",
            ResolvedStockGeometry::Cylinder { .. } => "cylinder",
        };

        let (backend, timeline, initial_vol, remaining_vol, diagnostics, error_report) =
            if let Some(sim) = &report.sim_result {
                let cutting_dist: f64 = report
                    .parsed
                    .sections
                    .iter()
                    .map(|s| s.toolpath.stats.cutting_distance_mm)
                    .sum();
                let rapid_dist: f64 = report
                    .parsed
                    .sections
                    .iter()
                    .map(|s| s.toolpath.stats.rapid_distance_mm)
                    .sum();
                (
                    Some(sim.active_backend.clone()),
                    Some(BackplotTimelineJson {
                        total_time_sec: sim.timeline.total_time_sec,
                        total_time_hms: format_cycle_time_hms(sim.timeline.total_time_sec),
                        cutting_time_sec: sim.timeline.total_cutting_time_sec,
                        rapid_time_sec: sim.timeline.total_rapid_time_sec,
                        tool_change_time_sec: sim.timeline.total_tool_change_time_sec,
                        cutting_distance_mm: cutting_dist,
                        rapid_distance_mm: rapid_dist,
                    }),
                    sim.initial_stock_volume_mm3,
                    sim.remaining_stock_volume_mm3,
                    sim.diagnostics.clone(),
                    sim.error_report.clone(),
                )
            } else {
                (None, None, 0.0, 0.0, Vec::new(), None)
            };

        let parse_warnings = report.parsed.warning_count();
        Self {
            passed: report.passed_strict(strict),
            strict,
            passed_strict: report.passed_strict(true),
            source_name: report.source_name.clone(),
            engine,
            resolution,
            backend,
            parse_summary: BackplotParseSummaryJson {
                generator: report.parsed.header.generator.clone(),
                initial_units: match report.parsed.initial_units {
                    UnitsFallback::Millimeters => "mm".to_string(),
                    UnitsFallback::Inches => "in".to_string(),
                },
                active_wcs: report.parsed.active_wcs.short_code().to_string(),
                detected_rotary_axis: report.parsed.detected_rotary_axis,
                total_lines: report.parsed.total_lines,
                section_count: report.parsed.sections.len(),
                total_segments: report.parsed.total_segments,
                tool_numbers_used: report.parsed.tool_numbers_used.clone(),
                parse_error_count: report.parsed.error_count(),
                parse_warning_count: parse_warnings,
                program_ended: report.parsed.program_ended,
                wcs_origin_hint: report.parsed.header.wcs_origin_hint.clone(),
                safe_clearance_z_mm: report.parsed.header.safe_clearance_z_mm,
                safe_retract_z_mm: report.parsed.header.safe_retract_z_mm,
            },
            parse_diagnostics: report.parse_diagnostics.clone(),
            resolved_tools,
            resolved_stock: BackplotResolvedStockJson {
                source: report.resolved_stock.source,
                kind: stock_kind.to_string(),
                bounds_min_wcs: [stock_aabb.min.x, stock_aabb.min.y, stock_aabb.min.z],
                bounds_max_wcs: [stock_aabb.max.x, stock_aabb.max.y, stock_aabb.max.z],
                size_mm: [stock_size.x, stock_size.y, stock_size.z],
                rotary_axis: report.resolved_stock.rotary.map(|r| r.axis_letter),
            },
            machine_warnings: report.machine_warnings.clone(),
            timeline,
            initial_stock_volume_mm3: initial_vol,
            remaining_stock_volume_mm3: remaining_vol,
            removed_volume_mm3: report.removed_volume_mm3(),
            critical_error_count: report.critical_error_count(),
            warning_count: report.warning_count(),
            fallback_warning_count: report.fallback_warning_count(),
            diagnostics,
            error_report,
            sim_error: report.sim_error.clone(),
            exported_stock_stl,
            exported_stock_stl_triangles,
            report_path,
        }
    }
}
