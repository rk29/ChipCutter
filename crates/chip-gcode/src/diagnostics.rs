//! Structured line-numbered G-code parse diagnostics, source spans, and DoS limit errors.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Hard error returned when G-code input violates DoS safety ceilings.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum GCodeError {
    #[error("G-code input exceeded {kind} limit ({actual} > {limit})")]
    LimitExceeded {
        kind: &'static str,
        limit: usize,
        actual: usize,
    },
}

/// Severity classification of a [`ParseDiagnostic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseSeverity {
    /// Hazardous, geometry-altering, or malformed G-code that would falsify collision checks.
    Error,
    /// Non-fatal anomaly or unknown code surfaced explicitly to the operator.
    Warning,
    /// Informational simulation assumption (e.g. `G53`/`G28` safe retract, `G43` length offset).
    Info,
}

impl ParseSeverity {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Info => "info",
        }
    }
}

/// Machine-readable diagnostic category for [`ParseDiagnostic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParseDiagnosticKind {
    SyntaxError,
    UnclosedComment,
    NonFiniteNumber,
    UnsupportedCode,
    UnknownCode,
    MalformedArc,
    InvalidFeedrate,
    SpindleNotRunning,
    InvalidCannedCycle,
    WcsSwitch,
    BlockDelete,
    MachineRetract,
    ToolLengthOffset,
    AmbiguousDwell,
}

/// Structured, line-numbered diagnostic emitted while lexing or parsing a G-code program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParseDiagnostic {
    /// 1-based line number in the source G-code text.
    pub line: usize,
    /// Optional 1-based byte column within `raw_line`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<usize>,
    pub severity: ParseSeverity,
    pub kind: ParseDiagnosticKind,
    /// Normalized offending G/M/word code when applicable (e.g. `"G41"`, `"G38.2"`, `"M98"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    pub message: String,
    pub raw_line: String,
}

impl ParseDiagnostic {
    pub(crate) fn new(
        line: usize,
        column: Option<usize>,
        severity: ParseSeverity,
        kind: ParseDiagnosticKind,
        code: Option<String>,
        message: impl Into<String>,
        raw_line: &str,
    ) -> Self {
        Self {
            line,
            column,
            severity,
            kind,
            code,
            message: message.into(),
            raw_line: raw_line.trim().to_string(),
        }
    }
}

/// Exact 1-to-1 source provenance record mapping an emitted `ClEvent` or `ToolpathSegment3D`
/// back to its originating G-code block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GCodeSourceSpan {
    /// 1-based line number in the source G-code file.
    pub line_number: usize,
    /// Optional `N####` block number parsed on this line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block_number: Option<u32>,
    /// Trimmed raw G-code line text.
    pub raw_line: String,
}

/// Safety-first classification of an integer/fractional G-code (`G41`, `G38.2`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GCodeHazard {
    /// Hazardous or geometry-altering controller feature that must produce a `ParseSeverity::Error`.
    Hazardous(&'static str),
}

/// Checks whether a normalized `(major, minor_tenths)` G-code is explicitly classified as
/// hazardous/unsupported under ChipCutter's safety-first backplot policy.
pub(crate) fn classify_hazardous_g_code(major: i32, minor: Option<u8>) -> Option<GCodeHazard> {
    match (major, minor) {
        (41, None) | (41, Some(1)) => Some(GCodeHazard::Hazardous(
            "cutter radius compensation left (G41) alters toolpath geometry and is not simulated",
        )),
        (42, None) | (42, Some(1)) => Some(GCodeHazard::Hazardous(
            "cutter radius compensation right (G42) alters toolpath geometry and is not simulated",
        )),
        (92, None) | (92, Some(1..=3)) => Some(GCodeHazard::Hazardous(
            "coordinate system offset shift (G92) redefines work coordinates mid-program",
        )),
        (10, None) => Some(GCodeHazard::Hazardous(
            "programmable offset/tool-table write (G10) modifies machine state dynamically",
        )),
        (68, None) | (69, None) => Some(GCodeHazard::Hazardous(
            "coordinate system rotation (G68/G69) alters WCS orientation and is not simulated",
        )),
        (51, None) | (50, None) => Some(GCodeHazard::Hazardous(
            "coordinate scaling (G50/G51) alters geometry scale and is not simulated",
        )),
        (38, Some(2..=5)) | (38, None) => Some(GCodeHazard::Hazardous(
            "in-machine probing cycle (G38.x) depends on live probe contact and cannot be backplotted offline",
        )),
        (33, None) | (33, Some(1)) | (76, None) => Some(GCodeHazard::Hazardous(
            "spindle-synchronized threading cycle (G33/G76) is not supported in milling backplot",
        )),
        (84, None) | (74, None) => Some(GCodeHazard::Hazardous(
            "rigid tapping cycle (G84/G74) requires synchronized spindle reversal and is not simulated",
        )),
        (85..=89, None) => Some(GCodeHazard::Hazardous(
            "canned boring cycle (G85-G89) is not supported in backplot",
        )),
        (5, None) | (5, Some(1..=3)) => Some(GCodeHazard::Hazardous(
            "NURBS / high-speed spline interpolation (G05) is not supported in backplot",
        )),
        _ => None,
    }
}

/// Checks whether a normalized M-code is explicitly classified as hazardous/unsupported.
pub(crate) fn classify_hazardous_m_code(major: i32, minor: Option<u8>) -> Option<GCodeHazard> {
    match (major, minor) {
        (98, None) => Some(GCodeHazard::Hazardous(
            "subprogram call (M98) requires external/nested subprogram execution and is not simulated",
        )),
        (99, None) => Some(GCodeHazard::Hazardous(
            "subprogram return/loop (M99) alters control flow and is not simulated",
        )),
        _ => None,
    }
}

/// Formats a normalized G/M code (`('G', 90, Some(1))` -> `"G90.1"`, `('G', 1, None)` -> `"G1"`).
pub(crate) fn format_normalized_code(letter: char, major: i32, minor: Option<u8>) -> String {
    match minor {
        Some(m) => format!("{letter}{major}.{m}"),
        None => format!("{letter}{major}"),
    }
}
