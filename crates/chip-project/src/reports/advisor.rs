//! Canonical JSON report DTOs for `advisor fix` across CLI and MCP.

use chip_cam::MachinabilitySeverity;
use serde::{Deserialize, Serialize};

use crate::validation::ProjectMachinabilityReport;

/// Record of a single deterministic [`chip_cam::MachinabilityFix`] applied during `advisor fix`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedFixRecordJson {
    pub setup_id: String,
    pub setup_name: String,
    pub op_id: String,
    pub op_name: String,
    pub finding_title: String,
    pub finding_severity: MachinabilitySeverity,
    pub fix_label: String,
}

/// Canonical top-level report returned by `chipcutter advisor fix --json` and MCP `advisor_fix`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AdvisorFixReportJson {
    pub project_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    pub applied_count: usize,
    #[serde(default)]
    pub skipped_count: usize,
    pub before_critical_count: usize,
    pub after_critical_count: usize,
    pub before_warning_count: usize,
    pub after_warning_count: usize,
    pub applied_fixes: Vec<AppliedFixRecordJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub invalidated_op_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_report: Option<ProjectMachinabilityReport>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_report: Option<ProjectMachinabilityReport>,
}
