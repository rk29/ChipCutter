//! Canonical serializable simulation metrology projection ([`SimulationMetricsReport`]) shared
//! by GUI, CLI, MCP, and BDD drivers (`chip-sim`).

use chip_stock::{ActiveSimBackendInfo, SimEngineKind, StockErrorReport, stock_kind_slug};
use serde::{Deserialize, Serialize};

use crate::{
    result::SetupSimulationResult,
    surface_finish::SurfaceFinishReport,
    verifier::{SimDiagnostic, SimDiagnosticCounts, SimSeverity},
};

/// Cumulative multi-setup simulation metrology summary across ordered setups.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiSetupSimulationMetrics {
    pub setup_count: usize,
    pub setup_ids: Vec<String>,
    pub all_passed: bool,
    pub total_time_sec: f64,
    pub total_cutting_time_sec: f64,
    pub total_rapid_time_sec: f64,
    pub total_tool_change_time_sec: f64,
    pub initial_stock_volume_mm3: f64,
    pub final_remaining_volume_mm3: f64,
    pub cumulative_removed_volume_mm3: f64,
    pub total_critical_errors: usize,
    pub total_warnings: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_max_gouge_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_rms_error_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_in_tolerance_surface_pct: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_error_report: Option<StockErrorReport>,
}

/// Unified serializable metrology projection of a [`SetupSimulationResult`], optionally accompanied
/// by cumulative multi-setup totals and surface-finish statistics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SimulationMetricsReport {
    pub setup_id: String,
    pub setup_name: String,
    pub engine: SimEngineKind,
    pub backend: ActiveSimBackendInfo,
    pub stock_kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried_over_from_setup: Option<String>,
    pub passed: bool,
    pub initial_stock_volume_mm3: f64,
    pub starting_stock_volume_mm3: f64,
    pub remaining_stock_volume_mm3: f64,
    pub removed_volume_mm3: f64,
    pub total_time_sec: f64,
    pub cutting_time_sec: f64,
    pub rapid_time_sec: f64,
    pub dwell_time_sec: f64,
    pub tool_change_time_sec: f64,
    pub total_distance_mm: f64,
    pub critical_error_count: usize,
    pub warning_count: usize,
    pub diagnostic_count: usize,
    pub issue_counts: SimDiagnosticCounts,
    pub diagnostics: Vec<SimDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_report: Option<StockErrorReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_finish_report: Option<SurfaceFinishReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_setup: Option<MultiSetupSimulationMetrics>,
}

impl SimulationMetricsReport {
    /// Projects a single [`SetupSimulationResult`] into a canonical [`SimulationMetricsReport`].
    pub fn from_setup_result(
        setup_id: impl Into<String>,
        setup_name: impl Into<String>,
        res: &SetupSimulationResult,
        include_surface_finish: bool,
    ) -> Self {
        let counts = res.diagnostic_counts();
        let starting_stock_volume_mm3 = if res.checkpoints.is_empty() {
            res.initial_stock_volume_mm3
        } else {
            res.reconstruct_stock_at_time(0.0).compute_volume_mm3()
        };
        Self {
            setup_id: setup_id.into(),
            setup_name: setup_name.into(),
            engine: res.engine,
            backend: res.active_backend.clone(),
            stock_kind: stock_kind_slug(res.stock_kind()).to_string(),
            carried_over_from_setup: res.carried_over_from_setup.clone(),
            passed: counts.passed(),
            initial_stock_volume_mm3: res.initial_stock_volume_mm3,
            starting_stock_volume_mm3,
            remaining_stock_volume_mm3: res.remaining_stock_volume_mm3,
            removed_volume_mm3: res.removed_volume_mm3,
            total_time_sec: res.timeline.total_time_sec,
            cutting_time_sec: res.timeline.total_cutting_time_sec,
            rapid_time_sec: res.timeline.total_rapid_time_sec,
            dwell_time_sec: res.timeline.total_dwell_time_sec,
            tool_change_time_sec: res.timeline.total_tool_change_time_sec,
            total_distance_mm: res.timeline.total_distance_mm,
            critical_error_count: counts.critical_errors,
            warning_count: counts.warnings,
            diagnostic_count: counts.total,
            issue_counts: counts,
            diagnostics: res.diagnostics.clone(),
            error_report: res.error_report.clone(),
            surface_finish_report: if include_surface_finish {
                res.surface_finish_report.clone()
            } else {
                None
            },
            multi_setup: None,
        }
    }

    /// Iterates over all critical-error diagnostics reported by this simulation.
    pub fn critical_diagnostics(&self) -> impl Iterator<Item = &SimDiagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == SimSeverity::CriticalError)
    }

    /// Computes cumulative multi-setup metrics from an ordered slice of `(setup_id, result)` pairs.
    pub fn build_multi_setup_summary(
        setups: &[(&str, &SetupSimulationResult)],
    ) -> Option<MultiSetupSimulationMetrics> {
        let first = setups.first()?.1;
        let last = setups.last()?.1;

        let mut total_time_sec = 0.0;
        let mut total_cutting_time_sec = 0.0;
        let mut total_rapid_time_sec = 0.0;
        let mut total_tool_change_time_sec = 0.0;
        let mut cumulative_removed_volume_mm3 = 0.0;
        let mut total_critical_errors = 0usize;
        let mut total_warnings = 0usize;
        let mut all_passed = true;

        for (_, res) in setups {
            let counts = res.diagnostic_counts();
            total_time_sec += res.timeline.total_time_sec;
            total_cutting_time_sec += res.timeline.total_cutting_time_sec;
            total_rapid_time_sec += res.timeline.total_rapid_time_sec;
            total_tool_change_time_sec += res.timeline.total_tool_change_time_sec;
            cumulative_removed_volume_mm3 += res.removed_volume_mm3.max(0.0);
            total_critical_errors += counts.critical_errors;
            total_warnings += counts.warnings;
            all_passed &= counts.passed();
        }

        let final_err = last.error_report.clone();
        Some(MultiSetupSimulationMetrics {
            setup_count: setups.len(),
            setup_ids: setups.iter().map(|(id, _)| (*id).to_string()).collect(),
            all_passed,
            total_time_sec,
            total_cutting_time_sec,
            total_rapid_time_sec,
            total_tool_change_time_sec,
            initial_stock_volume_mm3: first.initial_stock_volume_mm3,
            final_remaining_volume_mm3: last.remaining_stock_volume_mm3,
            cumulative_removed_volume_mm3,
            total_critical_errors,
            total_warnings,
            final_max_gouge_mm: final_err.as_ref().map(|e| e.max_gouge_mm),
            final_rms_error_mm: final_err.as_ref().map(|e| e.rms_error_mm),
            final_in_tolerance_surface_pct: final_err.as_ref().map(|e| e.in_tolerance_surface_pct),
            final_error_report: final_err,
        })
    }
}
