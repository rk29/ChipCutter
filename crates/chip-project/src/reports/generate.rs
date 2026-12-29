//! Canonical JSON DTOs for headless and interactive parallel toolpath generation
//! (`chipcutter generate --json`, standalone MCP `generate`, and embedded GUI MCP `generate`).

use chip_cam::{
    GeneratedToolpath, MotionRole, OperationKind, SegmentMotion3D, ToolpathSummaryReport,
};
use serde::{Deserialize, Serialize};

use crate::query::SetupToolpathSummaryReport;

/// Structured per-operation or scope-level error produced during toolpath generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GenerateErrorJson {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub scope: String,
    pub message: String,
}

impl GenerateErrorJson {
    /// Constructs a structured generation error with explicit optional setup/operation IDs.
    #[must_use]
    pub fn new(
        setup_id: Option<String>,
        op_id: Option<String>,
        scope: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            setup_id,
            op_id,
            scope: scope.into(),
            message: message.into(),
        }
    }

    /// Constructs a scope-level generation error (not tied to a single operation).
    #[must_use]
    pub fn from_scope(scope: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            setup_id: None,
            op_id: None,
            scope: scope.into(),
            message: message.into(),
        }
    }
}

/// Canonical per-operation generation summary embedding [`ToolpathSummaryReport`].
///
/// Standardizes on `ToolpathSummaryReport`'s `*_move_count` and `total_est_time_sec` JSON field
/// names across CLI, Standalone MCP, and Embedded GUI MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenerateOpSummaryJson {
    pub setup_id: String,
    pub setup_name: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub helix_move_count: usize,
    #[serde(default)]
    pub has_clearing_stage: bool,
    #[serde(flatten)]
    pub summary: ToolpathSummaryReport,
}

impl GenerateOpSummaryJson {
    /// Builds a canonical [`GenerateOpSummaryJson`] from a [`ToolpathSummaryReport`] and optional
    /// [`GeneratedToolpath`] (used to count helical ramp arcs and clearing-stage presence).
    #[must_use]
    pub fn from_toolpath_summary(
        setup_id: impl Into<String>,
        setup_name: impl Into<String>,
        status: impl Into<String>,
        summary: ToolpathSummaryReport,
        toolpath: Option<&GeneratedToolpath>,
    ) -> Self {
        let helix_move_count = toolpath.map_or(0, |tp| {
            tp.segments_wcs
                .iter()
                .filter(|seg| {
                    matches!(
                        seg.motion,
                        SegmentMotion3D::Arc { role, .. }
                            if (seg.end_wcs.z - seg.start_wcs.z).abs() > 1e-6
                                || role == MotionRole::Ramp
                    )
                })
                .count()
        });
        let has_clearing_stage = toolpath.is_some_and(|tp| tp.clearing_stage.is_some());
        Self {
            setup_id: setup_id.into(),
            setup_name: setup_name.into(),
            status: status.into(),
            error: None,
            helix_move_count,
            has_clearing_stage,
            summary,
        }
    }

    /// Builds an empty operation summary for suppressed, failed, or not-yet-generated operations.
    #[must_use]
    pub fn empty_with_status(
        setup_id: impl Into<String>,
        setup_name: impl Into<String>,
        op_id: impl Into<String>,
        op_name: impl Into<String>,
        op_kind: OperationKind,
        status: impl Into<String>,
        error: Option<String>,
    ) -> Self {
        Self {
            setup_id: setup_id.into(),
            setup_name: setup_name.into(),
            status: status.into(),
            error,
            helix_move_count: 0,
            has_clearing_stage: false,
            summary: ToolpathSummaryReport {
                op_id: op_id.into(),
                op_name: op_name.into(),
                op_kind,
                pass_count: 0,
                segment_count: 0,
                rapid_move_count: 0,
                linear_move_count: 0,
                arc_move_count: 0,
                drill_cycle_count: 0,
                plunge_move_count: 0,
                ramp_move_count: 0,
                lead_in_move_count: 0,
                cut_move_count: 0,
                finish_cut_move_count: 0,
                lead_out_move_count: 0,
                tab_ramp_move_count: 0,
                link_transition_move_count: 0,
                cutting_distance_mm: 0.0,
                rapid_distance_mm: 0.0,
                est_cutting_time_sec: 0.0,
                est_rapid_time_sec: 0.0,
                total_est_time_sec: 0.0,
                min_feed_mm_min: 0.0,
                max_feed_mm_min: 0.0,
                tab_marker_count: 0,
                tab_markers_wcs: Vec::new(),
                rapid_lifts_inserted: 0,
                max_lifted_z_wcs: 0.0,
                bounds_min_wcs: [0.0; 3],
                bounds_max_wcs: [0.0; 3],
                warnings: Vec::new(),
            },
        }
    }
}

/// Canonical top-level report returned by `generate` across CLI, Standalone MCP, and GUI MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GenerateReportJson {
    pub project_name: String,
    pub passed: bool,
    pub generated_count: usize,
    #[serde(default)]
    pub cached_count: usize,
    pub error_count: usize,
    pub warning_count: usize,
    pub total_est_time_sec: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emitted_cl_path: Option<String>,
    pub operations: Vec<GenerateOpSummaryJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub setup_summaries: Vec<SetupToolpathSummaryReport>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executed_op_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub errors: Vec<GenerateErrorJson>,
}

impl GenerateReportJson {
    /// Constructs a failure report containing a single scope-level error.
    #[must_use]
    pub fn single_error(
        project_name: impl Into<String>,
        scope: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            project_name: project_name.into(),
            passed: false,
            generated_count: 0,
            cached_count: 0,
            error_count: 1,
            warning_count: 0,
            total_est_time_sec: 0.0,
            emitted_cl_path: None,
            operations: Vec::new(),
            setup_summaries: Vec::new(),
            executed_op_ids: Vec::new(),
            errors: vec![GenerateErrorJson::from_scope(scope, message)],
        }
    }
}
