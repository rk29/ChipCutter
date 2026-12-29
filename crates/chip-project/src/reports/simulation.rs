//! Canonical single-setup and multi-setup volumetric simulation JSON report DTOs shared across
//! `chip-cli`, `chip-mcp`, `chip-gui`, and `chip-bdd`.

use chip_sim::{
    ActiveSimBackendInfo, MultiSetupSimulationMetrics, RotaryUZonesReport, SetupSimulationResult,
    SimDiagnostic, SimDiagnosticCounts, SimEngineKind, SimResolution, SimTimingBreakdown,
    SimulationMetricsReport, SmoothPreviewReport, StockErrorReport, StockRayProbeReport,
    StockRaySpan, SurfaceFinishReport, TabBridgeCheck, TabVerificationReport,
    format_cycle_time_hms,
};
use serde::{Deserialize, Serialize};

/// Canonical smooth-preview metrology-invariance summary.
pub type SmoothPreviewReportJson = SmoothPreviewReport;

/// Canonical solid span intersected along a WCS ray probe.
pub type RaySpanJson = StockRaySpan;

/// Canonical WCS ray probe result including solid spans and undercut air cavities.
pub type RayProbeResultJson = StockRayProbeReport;

/// Canonical single holding-tab bridge verification check.
pub type TabCheckJson = TabBridgeCheck;

/// Canonical aggregate holding-tab verification summary.
pub type TabVerificationJson = TabVerificationReport;

/// Canonical cylindrical rotary U-zone metrology summary.
pub type RotaryZoneMetricsJson = RotaryUZonesReport;

/// Canonical per-setup simulation report built directly from [`SimulationMetricsReport`] or
/// [`SetupSimulationResult`], embedding [`ActiveSimBackendInfo`] (`adapter_name`, `backend_api`,
/// `is_gpu`), `resolution`, `timing`, and `total_time_hms`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupSimReportJson {
    pub setup_id: String,
    pub setup_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_over_from_setup: Option<String>,
    pub passed: bool,
    pub engine: SimEngineKind,
    pub stock_kind: String,
    pub resolution: SimResolution,
    pub backend: ActiveSimBackendInfo,
    pub timing: SimTimingBreakdown,
    pub total_time_sec: f64,
    pub total_time_hms: String,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    #[serde(default)]
    pub dwell_time_sec: f64,
    pub tool_change_time_sec: f64,
    #[serde(default)]
    pub total_distance_mm: f64,
    pub initial_stock_volume_mm3: f64,
    pub starting_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    #[serde(default)]
    pub diagnostic_count: usize,
    #[serde(default)]
    pub issue_counts: SimDiagnosticCounts,
    #[serde(default)]
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_finish_report: Option<SurfaceFinishReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub smooth_preview: Option<SmoothPreviewReportJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ray_probes: Vec<RayProbeResultJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_verification: Option<TabVerificationJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_stock_stl_triangles: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotary_zone_metrics: Option<RotaryZoneMetricsJson>,
}

impl SetupSimReportJson {
    /// Builds a [`SetupSimReportJson`] directly from a [`SimulationMetricsReport`], `resolution`,
    /// and [`SimTimingBreakdown`].
    #[must_use]
    pub fn from_metrics(
        metrics: SimulationMetricsReport,
        resolution: SimResolution,
        timing: SimTimingBreakdown,
    ) -> Self {
        let total_time_hms = format_cycle_time_hms(metrics.total_time_sec);
        Self {
            setup_id: metrics.setup_id,
            setup_name: metrics.setup_name,
            carried_over_from_setup: metrics.carried_over_from_setup,
            passed: metrics.passed,
            engine: metrics.engine,
            stock_kind: metrics.stock_kind,
            resolution,
            backend: metrics.backend,
            timing,
            total_time_sec: metrics.total_time_sec,
            total_time_hms,
            cutting_time_sec: metrics.cutting_time_sec,
            rapid_time_sec: metrics.rapid_time_sec,
            dwell_time_sec: metrics.dwell_time_sec,
            tool_change_time_sec: metrics.tool_change_time_sec,
            total_distance_mm: metrics.total_distance_mm,
            initial_stock_volume_mm3: metrics.initial_stock_volume_mm3,
            starting_stock_volume_mm3: metrics.starting_stock_volume_mm3,
            remaining_stock_volume_mm3: metrics.remaining_stock_volume_mm3,
            removed_volume_mm3: metrics.removed_volume_mm3,
            critical_error_count: metrics.critical_error_count,
            warning_count: metrics.warning_count,
            diagnostic_count: metrics.diagnostic_count,
            issue_counts: metrics.issue_counts,
            diagnostics: metrics.diagnostics,
            error_report: metrics.error_report,
            surface_finish_report: metrics.surface_finish_report,
            smooth_preview: None,
            ray_probes: Vec::new(),
            tab_verification: None,
            exported_stock_stl: None,
            exported_stock_stl_triangles: None,
            rotary_zone_metrics: None,
        }
    }

    /// Builds a [`SetupSimReportJson`] directly from a [`SetupSimulationResult`].
    #[must_use]
    pub fn from_setup_result(
        setup_id: impl Into<String>,
        setup_name: impl Into<String>,
        sim: &SetupSimulationResult,
        include_surface_finish: bool,
    ) -> Self {
        let metrics = SimulationMetricsReport::from_setup_result(
            setup_id,
            setup_name,
            sim,
            include_surface_finish,
        );
        Self::from_metrics(metrics, sim.resolution, sim.timing)
    }

    /// Attaches optional smooth-preview metrology-invariance summary.
    #[must_use]
    pub fn with_smooth_preview(mut self, smooth_preview: Option<SmoothPreviewReportJson>) -> Self {
        self.smooth_preview = smooth_preview;
        self
    }

    /// Attaches ray probe results.
    #[must_use]
    pub fn with_ray_probes(mut self, ray_probes: Vec<RayProbeResultJson>) -> Self {
        self.ray_probes = ray_probes;
        self
    }

    /// Attaches holding-tab verification summary and updates `self.passed` accordingly.
    #[must_use]
    pub fn with_tab_verification(mut self, tab_verification: Option<TabVerificationJson>) -> Self {
        if let Some(ref tv) = tab_verification
            && !tv.passed
        {
            self.passed = false;
        }
        self.tab_verification = tab_verification;
        self
    }

    /// Attaches cylindrical rotary U-zone metrology summary.
    #[must_use]
    pub fn with_rotary_zone_metrics(
        mut self,
        rotary_zone_metrics: Option<RotaryZoneMetricsJson>,
    ) -> Self {
        self.rotary_zone_metrics = rotary_zone_metrics;
        self
    }

    /// Attaches optional exported remaining-stock STL path and triangle count.
    #[must_use]
    pub fn with_exported_stock_stl(
        mut self,
        path: Option<String>,
        triangles: Option<usize>,
    ) -> Self {
        self.exported_stock_stl = path;
        self.exported_stock_stl_triangles = triangles;
        self
    }
}

/// Canonical project-level simulation report across one or all setups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectSimReportJson {
    pub project_name: String,
    pub passed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all_setups: bool,
    pub setups: Vec<SetupSimReportJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cumulative_error_report: Option<StockErrorReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_setup: Option<MultiSetupSimulationMetrics>,
}

impl ProjectSimReportJson {
    /// Builds a [`ProjectSimReportJson`] from ordered per-setup reports and optional cumulative
    /// [`MultiSetupSimulationMetrics`].
    #[must_use]
    pub fn from_setups(
        project_name: impl Into<String>,
        setups: Vec<SetupSimReportJson>,
        all_setups: bool,
        multi_setup: Option<MultiSetupSimulationMetrics>,
    ) -> Self {
        let passed =
            setups.iter().all(|s| s.passed) && multi_setup.as_ref().is_none_or(|ms| ms.all_passed);
        let cumulative_error_report = multi_setup
            .as_ref()
            .and_then(|ms| ms.final_error_report.clone())
            .or_else(|| {
                if all_setups {
                    setups.iter().rev().find_map(|s| s.error_report.clone())
                } else {
                    None
                }
            });
        Self {
            project_name: project_name.into(),
            passed,
            all_setups,
            setups,
            cumulative_error_report,
            multi_setup,
        }
    }
}
