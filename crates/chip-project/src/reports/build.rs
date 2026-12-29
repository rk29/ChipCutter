//! Canonical `build_summary.json` DTOs and G-code filename stem helper shared by
//! `chipcutter build` and MCP `build_gcode`.

use serde::{Deserialize, Serialize};

use super::simulation::SetupSimReportJson;

/// Builds the canonical portable ASCII G-code file stem `{proj}_{setup}` for a project name (or
/// manifest stem) and setup ID, bounded to `chip-post`'s 24-character slug limit so the setup
/// suffix is preserved and multi-setup exports under long project names never overwrite each other.
#[must_use]
pub fn build_gcode_file_stem(project_name: &str, setup_id: &str) -> String {
    const MAX_POST_STEM_LEN: usize = 24;
    let proj = crate::pipeline::sanitize_program_stem(project_name, "program");
    let setup = crate::pipeline::sanitize_program_stem(setup_id, "setup");
    let combined = format!("{proj}_{setup}");
    if combined.len() <= MAX_POST_STEM_LEN {
        return combined;
    }
    if setup.len() >= MAX_POST_STEM_LEN {
        let trimmed = setup[..MAX_POST_STEM_LEN].trim_end_matches(['_', '-']);
        return if trimmed.is_empty() {
            "setup".to_string()
        } else {
            trimmed.to_string()
        };
    }
    let avail = MAX_POST_STEM_LEN.saturating_sub(setup.len() + 1);
    if avail == 0 {
        return setup;
    }
    let prefix = proj[..proj.len().min(avail)].trim_end_matches(['_', '-']);
    if prefix.is_empty() {
        setup
    } else {
        format!("{prefix}_{setup}")
    }
}

/// Canonical summary of one emitted G-code file inside `build_summary.json`.
///
/// Uses a single canonical `byte_count` field (never duplicating `byte_len`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildFileSummaryJson {
    pub setup_id: String,
    pub setup_name: String,
    pub post_profile_id: String,
    pub filename: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    pub line_count: usize,
    pub byte_count: usize,
    pub max_line_chars: usize,
    pub tool_numbers: Vec<u32>,
    pub operation_names: Vec<String>,
    pub est_time_sec: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// Canonical `build_summary.json` payload emitted by verified G-code builds across CLI and MCP.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildSummaryJson {
    pub project_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub output_dir: String,
    pub file_count: usize,
    pub files: Vec<BuildFileSummaryJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub simulation: Vec<SetupSimReportJson>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

impl BuildSummaryJson {
    /// Constructs a canonical [`BuildSummaryJson`] with `file_count` automatically synchronized
    /// to `files.len()`.
    #[must_use]
    pub fn new(
        project_name: impl Into<String>,
        output_dir: impl Into<String>,
        files: Vec<BuildFileSummaryJson>,
        simulation: Vec<SetupSimReportJson>,
        warnings: Vec<String>,
    ) -> Self {
        let file_count = files.len();
        Self {
            project_name: project_name.into(),
            output_dir: output_dir.into(),
            file_count,
            files,
            simulation,
            warnings,
        }
    }
}
