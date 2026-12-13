//! Top-level G-code block executor, `T# M6` tool sectioning, 4th-axis rotary decoding,
//! safe `G53`/`G28`/`G30` retract handling, and `chip_cl::ToolpathBuilder` emission.

use chip_cl::{
    ArcDir, ArcPlane, ClEvent, GeneratedToolpath, MotionRole, ToolpathBuilder, VerticalArcMove,
    WorkOffsetSlot, XyArcMove,
};
use chip_math::DVec3;
use chip_tools::{CoolantMode, SpindleDirection};
use serde::{Deserialize, Serialize};

use crate::{
    arcs::{ArcBlockInput, solve_arc},
    comments::ParsedHeaderMetadata,
    cycles::{CannedCycleResolveInput, resolve_canned_cycle},
    diagnostics::{
        GCodeError, GCodeHazard, GCodeSourceSpan, ParseDiagnostic, ParseDiagnosticKind,
        ParseSeverity, classify_hazardous_g_code, classify_hazardous_m_code,
        format_normalized_code,
    },
    lexer::{LexedLine, lex_line, normalize_gm_code},
    modal::{
        ArcCenterInputMode, DistanceMode, FeedMode, ModalState, MotionMode, RetractMode,
        UnitsFallback,
    },
};

/// Default hard DoS ceiling for raw G-code input size (`64 MiB`).
pub const DEFAULT_MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
/// Default hard DoS ceiling for source line count (`2_000_000` lines).
pub const DEFAULT_MAX_LINES: usize = 2_000_000;
/// Default hard DoS ceiling for emitted 3D motion segments (`2_000_000` segments).
pub const DEFAULT_MAX_SEGMENTS: usize = 2_000_000;
/// Default hard DoS ceiling for canned-cycle pecks per hole (`2_000` pecks).
pub const DEFAULT_MAX_PECKS_PER_HOLE: usize = 2_000;

/// Parser dialect defaults and DoS safety ceilings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParseOptions {
    #[serde(default)]
    pub units_fallback: UnitsFallback,
    #[serde(default)]
    pub arc_ijk_mode: ArcCenterInputMode,
    /// When `true`, lines prefixed with `/` block-delete are skipped (with a `Warning`);
    /// when `false` (default), they are executed (with a `Warning`).
    #[serde(default)]
    pub skip_block_delete: bool,
    #[serde(default = "default_max_input_bytes")]
    pub max_input_bytes: usize,
    #[serde(default = "default_max_lines")]
    pub max_lines: usize,
    #[serde(default = "default_max_segments")]
    pub max_segments: usize,
    #[serde(default = "default_max_pecks_per_hole")]
    pub max_pecks_per_hole: usize,
    #[serde(default = "default_rotary_rate")]
    pub default_rotary_rate_deg_min: f64,
}

const fn default_max_input_bytes() -> usize {
    DEFAULT_MAX_INPUT_BYTES
}
const fn default_max_lines() -> usize {
    DEFAULT_MAX_LINES
}
const fn default_max_segments() -> usize {
    DEFAULT_MAX_SEGMENTS
}
const fn default_max_pecks_per_hole() -> usize {
    DEFAULT_MAX_PECKS_PER_HOLE
}
const fn default_rotary_rate() -> f64 {
    3_600.0
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            units_fallback: UnitsFallback::Millimeters,
            arc_ijk_mode: ArcCenterInputMode::Incremental,
            skip_block_delete: false,
            max_input_bytes: DEFAULT_MAX_INPUT_BYTES,
            max_lines: DEFAULT_MAX_LINES,
            max_segments: DEFAULT_MAX_SEGMENTS,
            max_pecks_per_hole: DEFAULT_MAX_PECKS_PER_HOLE,
            default_rotary_rate_deg_min: default_rotary_rate(),
        }
    }
}

/// Ordered per-tool section partitioned on every `T# M6` tool change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedToolSection {
    pub section_index: usize,
    pub tool_number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length_offset: Option<u32>,
    pub start_line: usize,
    pub end_line: usize,
    pub toolpath: GeneratedToolpath,
    /// Exact 1-to-1 1-based source line number for each segment in `toolpath.segments_wcs`.
    pub segment_source_lines: Vec<usize>,
    /// Exact 1-to-1 [`GCodeSourceSpan`] for each segment in `toolpath.segments_wcs`.
    pub segment_source_spans: Vec<GCodeSourceSpan>,
    /// Exact 1-to-1 [`GCodeSourceSpan`] for each event in `toolpath.events`.
    pub event_source_spans: Vec<GCodeSourceSpan>,
}

/// Complete parsed G-code program in canonical `f64` Setup WCS millimeters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedGCodeProgram {
    /// Full 0-indexed array of raw source lines (`line_1based - 1` indexes into this vector).
    pub raw_lines: Vec<String>,
    pub header: ParsedHeaderMetadata,
    pub sections: Vec<ParsedToolSection>,
    pub diagnostics: Vec<ParseDiagnostic>,
    pub initial_units: UnitsFallback,
    pub active_wcs: WorkOffsetSlot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detected_rotary_axis: Option<char>,
    pub tool_numbers_used: Vec<u32>,
    pub total_lines: usize,
    pub total_segments: usize,
    pub program_ended: bool,
}

impl ParsedGCodeProgram {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == ParseSeverity::Error)
    }

    #[must_use]
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == ParseSeverity::Error)
            .count()
    }

    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == ParseSeverity::Warning)
            .count()
    }

    #[must_use]
    pub fn line_text(&self, line_1based: usize) -> Option<&str> {
        line_1based
            .checked_sub(1)
            .and_then(|idx| self.raw_lines.get(idx))
            .map(String::as_str)
    }
}

struct SectionBuilder {
    section_index: usize,
    tool_number: u32,
    length_offset: Option<u32>,
    start_line: usize,
    end_line: usize,
    tb: ToolpathBuilder,
    segment_source_lines: Vec<usize>,
    segment_source_spans: Vec<GCodeSourceSpan>,
    event_source_spans: Vec<GCodeSourceSpan>,
}

impl SectionBuilder {
    fn new(
        section_index: usize,
        tool_number: u32,
        start_line: usize,
        rotary_rate_deg_min: f64,
    ) -> Self {
        let op_id = format!("gcode_s{}_t{}", section_index + 1, tool_number);
        let tb = ToolpathBuilder::new(op_id).with_max_rotary_rate_deg_min(rotary_rate_deg_min);
        Self {
            section_index,
            tool_number,
            length_offset: None,
            start_line,
            end_line: start_line,
            tb,
            segment_source_lines: Vec::new(),
            segment_source_spans: Vec::new(),
            event_source_spans: Vec::new(),
        }
    }

    fn record_with_span(
        &mut self,
        span: &GCodeSourceSpan,
        f: impl FnOnce(&mut ToolpathBuilder),
    ) -> usize {
        let prev_segs = self.tb.segments_wcs.len();
        let prev_evs = self.tb.events.len();
        f(&mut self.tb);
        let added_segs = self.tb.segments_wcs.len().saturating_sub(prev_segs);
        let added_evs = self.tb.events.len().saturating_sub(prev_evs);
        for _ in 0..added_segs {
            self.segment_source_lines.push(span.line_number);
            self.segment_source_spans.push(span.clone());
        }
        for _ in 0..added_evs {
            self.event_source_spans.push(span.clone());
        }
        if added_segs > 0 || added_evs > 0 {
            self.end_line = span.line_number;
        }
        added_segs
    }

    fn seed_position_if_unset(&mut self, pos: DVec3, rotary_deg: f64, span: &GCodeSourceSpan) {
        if self.tb.current_pos().is_none() {
            if (self.tb.current_rotary_deg() - rotary_deg).abs() > 1e-6 {
                self.record_with_span(span, |tb| {
                    tb.rotary_index_to(rotary_deg, true, None);
                });
            }
            self.record_with_span(span, |tb| {
                tb.rapid_to(pos);
            });
        }
    }

    fn finish(self) -> ParsedToolSection {
        let toolpath = self.tb.finish();
        ParsedToolSection {
            section_index: self.section_index,
            tool_number: self.tool_number,
            length_offset: self.length_offset,
            start_line: self.start_line,
            end_line: self.end_line,
            toolpath,
            segment_source_lines: self.segment_source_lines,
            segment_source_spans: self.segment_source_spans,
            event_source_spans: self.event_source_spans,
        }
    }
}

/// Parses an external G-code program into canonical `f64` millimeter `chip-cl` toolpath sections
/// with 1-to-1 line provenance and safety-first diagnostics.
pub fn parse_gcode(input: &str, options: &ParseOptions) -> Result<ParsedGCodeProgram, GCodeError> {
    if input.len() > options.max_input_bytes {
        return Err(GCodeError::LimitExceeded {
            kind: "input_bytes",
            limit: options.max_input_bytes,
            actual: input.len(),
        });
    }

    let mut raw_lines: Vec<String> = Vec::new();
    let mut header = ParsedHeaderMetadata::default();
    let mut diagnostics: Vec<ParseDiagnostic> = Vec::new();
    let mut modal = ModalState::new(options.units_fallback, options.arc_ijk_mode);
    let mut sections: Vec<ParsedToolSection> = Vec::new();
    let mut current_section =
        SectionBuilder::new(0, modal.tool_number, 1, options.default_rotary_rate_deg_min);
    let mut total_segments: usize = 0;
    let mut any_motion_seen = false;
    let mut program_ended = false;
    let mut tool_change_count: usize = 0;

    for (idx, line_raw) in input.lines().enumerate() {
        let line_number = idx + 1;
        if line_number > options.max_lines {
            return Err(GCodeError::LimitExceeded {
                kind: "lines",
                limit: options.max_lines,
                actual: line_number,
            });
        }

        let clean_line = line_raw.trim_end_matches('\r').to_string();
        raw_lines.push(clean_line.clone());

        if program_ended {
            continue;
        }

        let lexed = lex_line(line_number, &clean_line, &mut diagnostics);

        // Extract header metadata from comments before motion starts (or tool comments anywhere)
        for c in &lexed.comments {
            if !any_motion_seen || c.starts_with('T') || c.starts_with("T") {
                header.ingest_comment(c);
            }
        }
        if let Some(clr_z) = header.safe_clearance_z_mm {
            modal.observe_z_mm(clr_z);
        }

        if lexed.is_tape_marker {
            continue;
        }

        if lexed.block_delete {
            let action = if options.skip_block_delete {
                "skipped per ParseOptions::skip_block_delete"
            } else {
                "executed (block-delete switch assumed off)"
            };
            diagnostics.push(ParseDiagnostic::new(
                line_number,
                Some(1),
                ParseSeverity::Warning,
                ParseDiagnosticKind::BlockDelete,
                Some("/".to_string()),
                format!("optional block-delete '/' line encountered and {action}"),
                &clean_line,
            ));
            if options.skip_block_delete {
                continue;
            }
        }

        if lexed.words.is_empty() {
            continue;
        }

        let span = GCodeSourceSpan {
            line_number,
            block_number: lexed.block_number,
            raw_line: lexed.raw_line.clone(),
        };

        let ctx = BlockContext {
            options,
            span: &span,
            header: &header,
        };
        let step = execute_block(
            &lexed,
            &ctx,
            &mut modal,
            &mut current_section,
            &mut sections,
            &mut diagnostics,
            &mut any_motion_seen,
            &mut tool_change_count,
        );

        total_segments = total_segments.saturating_add(step.added_segments);
        if total_segments > options.max_segments {
            return Err(GCodeError::LimitExceeded {
                kind: "segments",
                limit: options.max_segments,
                actual: total_segments,
            });
        }

        if step.program_ended {
            program_ended = true;
        }
    }

    // Finalize Fusion 360 unit-less header hints using detected program units
    header.finalize_program_units(matches!(modal.initial_units, UnitsFallback::Inches));

    if !current_section.tb.segments_wcs.is_empty() || !current_section.tb.events.is_empty() {
        let finished = current_section.finish();
        if !finished.toolpath.segments_wcs.is_empty() || sections.is_empty() {
            sections.push(finished);
        }
    }

    // Remove empty leading/trailing sections if non-empty sections exist
    if sections.iter().any(|s| !s.toolpath.segments_wcs.is_empty()) {
        sections.retain(|s| !s.toolpath.segments_wcs.is_empty());
        for (i, sec) in sections.iter_mut().enumerate() {
            sec.section_index = i;
        }
    }

    let mut tool_numbers_used = Vec::new();
    for sec in &sections {
        if !tool_numbers_used.contains(&sec.tool_number) {
            tool_numbers_used.push(sec.tool_number);
        }
    }

    let active_wcs = modal.active_wcs.unwrap_or(WorkOffsetSlot::G54);
    let total_lines = raw_lines.len();
    let total_segments_actual: usize = sections.iter().map(|s| s.toolpath.segments_wcs.len()).sum();

    Ok(ParsedGCodeProgram {
        raw_lines,
        header,
        sections,
        diagnostics,
        initial_units: modal.initial_units,
        active_wcs,
        detected_rotary_axis: modal.rotary_axis_letter,
        tool_numbers_used,
        total_lines,
        total_segments: total_segments_actual,
        program_ended,
    })
}

struct BlockContext<'a> {
    options: &'a ParseOptions,
    span: &'a GCodeSourceSpan,
    header: &'a ParsedHeaderMetadata,
}

#[derive(Default)]
struct BlockExecResult {
    added_segments: usize,
    program_ended: bool,
}

#[allow(clippy::too_many_arguments)]
fn execute_block(
    lexed: &LexedLine,
    ctx: &BlockContext<'_>,
    modal: &mut ModalState,
    current_section: &mut SectionBuilder,
    sections: &mut Vec<ParsedToolSection>,
    diagnostics: &mut Vec<ParseDiagnostic>,
    any_motion_seen: &mut bool,
    tool_change_count: &mut usize,
) -> BlockExecResult {
    let mut res = BlockExecResult::default();

    // Collect non-G/M operand words first so word order within a block matches RS274NGC semantics.
    let mut x_word: Option<f64> = None;
    let mut y_word: Option<f64> = None;
    let mut z_word: Option<f64> = None;
    let mut a_word: Option<f64> = None;
    let mut b_word: Option<f64> = None;
    let mut c_word: Option<f64> = None;
    let mut i_word: Option<f64> = None;
    let mut j_word: Option<f64> = None;
    let mut k_word: Option<f64> = None;
    let mut r_word: Option<f64> = None;
    let mut f_word: Option<f64> = None;
    let mut s_word: Option<f64> = None;
    let mut t_word: Option<u32> = None;
    let mut p_word: Option<f64> = None;
    let mut q_word: Option<f64> = None;
    let mut h_word: Option<u32> = None;
    let mut l_word: Option<f64> = None;

    let mut g_codes: Vec<(i32, Option<u8>, usize)> = Vec::new();
    let mut m_codes: Vec<(i32, Option<u8>, usize)> = Vec::new();

    for w in &lexed.words {
        match w.letter {
            'G' => {
                if let Some((maj, min)) = normalize_gm_code(w.value) {
                    g_codes.push((maj, min, w.column));
                } else {
                    diagnostics.push(ParseDiagnostic::new(
                        lexed.line_number,
                        Some(w.column),
                        ParseSeverity::Warning,
                        ParseDiagnosticKind::UnknownCode,
                        Some(format!("G{}", w.value)),
                        format!("unrecognized G-code value G{}", w.value),
                        &lexed.raw_line,
                    ));
                }
            }
            'M' => {
                if let Some((maj, min)) = normalize_gm_code(w.value) {
                    m_codes.push((maj, min, w.column));
                } else {
                    diagnostics.push(ParseDiagnostic::new(
                        lexed.line_number,
                        Some(w.column),
                        ParseSeverity::Warning,
                        ParseDiagnosticKind::UnknownCode,
                        Some(format!("M{}", w.value)),
                        format!("unrecognized M-code value M{}", w.value),
                        &lexed.raw_line,
                    ));
                }
            }
            'X' => x_word = Some(w.value),
            'Y' => y_word = Some(w.value),
            'Z' => z_word = Some(w.value),
            'A' => a_word = Some(w.value),
            'B' => b_word = Some(w.value),
            'C' => c_word = Some(w.value),
            'I' => i_word = Some(w.value),
            'J' => j_word = Some(w.value),
            'K' => k_word = Some(w.value),
            'R' => r_word = Some(w.value),
            'F' => f_word = Some(w.value),
            'S' => s_word = Some(w.value),
            'P' => p_word = Some(w.value),
            'Q' => q_word = Some(w.value),
            'L' => l_word = Some(w.value),
            'T' => {
                if w.value >= 0.0 && w.value <= f64::from(u32::MAX) {
                    t_word = Some(w.value.round() as u32);
                }
            }
            'H' => {
                if w.value >= 0.0 && w.value <= f64::from(u32::MAX) {
                    h_word = Some(w.value.round() as u32);
                }
            }
            'D' => {
                // Diameter offset register (only meaningful with G41/G42 which already emit Error)
            }
            other => {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    Some(w.column),
                    ParseSeverity::Warning,
                    ParseDiagnosticKind::UnknownCode,
                    Some(other.to_string()),
                    format!("unrecognized address word '{other}{}'", w.value),
                    &lexed.raw_line,
                ));
            }
        }
    }

    // 1. Pre-motion G-code modal updates & safety classification
    let mut is_dwell = false;
    let mut is_g53 = false;
    let mut is_home_retract: Option<&'static str> = None;
    let mut is_g64 = false;
    let mut has_hazardous_code = false;
    let mut block_motion_code: Option<MotionMode> = None;
    let mut entered_canned_cycle = false;

    for &(maj, min, col) in &g_codes {
        if let Some(GCodeHazard::Hazardous(reason)) = classify_hazardous_g_code(maj, min) {
            has_hazardous_code = true;
            diagnostics.push(ParseDiagnostic::new(
                lexed.line_number,
                Some(col),
                ParseSeverity::Error,
                ParseDiagnosticKind::UnsupportedCode,
                Some(format_normalized_code('G', maj, min)),
                format!(
                    "unsupported hazardous code {}: {reason}",
                    format_normalized_code('G', maj, min)
                ),
                &lexed.raw_line,
            ));
            continue;
        }

        match (maj, min) {
            (0, None) => {
                if modal.canned.active {
                    modal.canned.cancel();
                }
                block_motion_code = Some(MotionMode::Rapid);
            }
            (1, None) => {
                if modal.canned.active {
                    modal.canned.cancel();
                }
                block_motion_code = Some(MotionMode::Linear);
            }
            (2, None) => {
                if modal.canned.active {
                    modal.canned.cancel();
                }
                block_motion_code = Some(MotionMode::ArcCw);
            }
            (3, None) => {
                if modal.canned.active {
                    modal.canned.cancel();
                }
                block_motion_code = Some(MotionMode::ArcCcw);
            }
            (4, None) => is_dwell = true,
            (17, None) => modal.plane = ArcPlane::XY,
            (18, None) => modal.plane = ArcPlane::XZ,
            (19, None) => modal.plane = ArcPlane::YZ,
            (20, None) => {
                modal.units_is_inch = true;
                if !modal.explicit_units_seen {
                    modal.explicit_units_seen = true;
                    modal.initial_units = UnitsFallback::Inches;
                }
            }
            (21, None) => {
                modal.units_is_inch = false;
                if !modal.explicit_units_seen {
                    modal.explicit_units_seen = true;
                    modal.initial_units = UnitsFallback::Millimeters;
                }
            }
            (28, None) => is_home_retract = Some("G28"),
            (30, None) => is_home_retract = Some("G30"),
            (40, None) => {}
            (43, None) => {
                let h_reg = h_word.unwrap_or(modal.tool_number);
                modal.length_offset_h = Some(h_reg);
                current_section.length_offset = Some(h_reg);
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    Some(col),
                    ParseSeverity::Info,
                    ParseDiagnosticKind::ToolLengthOffset,
                    Some(format!("G43 H{h_reg}")),
                    format!(
                        "tool length offset G43 H{h_reg} applied (backplot assumes tool tip Z zeroed to offset table)"
                    ),
                    &lexed.raw_line,
                ));
            }
            (49, None) => {
                modal.length_offset_h = None;
            }
            (53, None) => is_g53 = true,
            (54..=59, None) | (59, Some(1..=3)) => {
                let slot = match (maj, min) {
                    (54, None) => WorkOffsetSlot::G54,
                    (55, None) => WorkOffsetSlot::G55,
                    (56, None) => WorkOffsetSlot::G56,
                    (57, None) => WorkOffsetSlot::G57,
                    (58, None) => WorkOffsetSlot::G58,
                    (59, None) => WorkOffsetSlot::G59,
                    (59, Some(1)) => WorkOffsetSlot::G59_1,
                    (59, Some(2)) => WorkOffsetSlot::G59_2,
                    (59, Some(3)) => WorkOffsetSlot::G59_3,
                    _ => WorkOffsetSlot::G54,
                };
                if let Some(prev) = modal.active_wcs
                    && prev != slot
                {
                    diagnostics.push(ParseDiagnostic::new(
                        lexed.line_number,
                        Some(col),
                        ParseSeverity::Warning,
                        ParseDiagnosticKind::WcsSwitch,
                        Some(slot.short_code().to_string()),
                        format!(
                            "mid-program WCS switch from {} to {} (single-datum backplot cannot resolve separate physical work offsets)",
                            prev.short_code(),
                            slot.short_code()
                        ),
                        &lexed.raw_line,
                    ));
                }
                modal.active_wcs = Some(slot);
            }
            (61, None) | (61, Some(1)) => {}
            (64, None) => is_g64 = true,
            (73, None) => {
                if !modal.canned.active {
                    modal.canned.initial_z_mm = modal.cur_pos.z;
                }
                modal.canned.active = true;
                block_motion_code = Some(MotionMode::DrillChipBreak);
                entered_canned_cycle = true;
            }
            (80, None) => {
                modal.canned.cancel();
                if modal.motion_mode.is_some_and(MotionMode::is_canned) {
                    modal.motion_mode = None;
                }
            }
            (81, None) => {
                if !modal.canned.active {
                    modal.canned.initial_z_mm = modal.cur_pos.z;
                }
                modal.canned.active = true;
                block_motion_code = Some(MotionMode::DrillSimple);
                entered_canned_cycle = true;
            }
            (82, None) => {
                if !modal.canned.active {
                    modal.canned.initial_z_mm = modal.cur_pos.z;
                }
                modal.canned.active = true;
                block_motion_code = Some(MotionMode::DrillDwell);
                entered_canned_cycle = true;
            }
            (83, None) => {
                if !modal.canned.active {
                    modal.canned.initial_z_mm = modal.cur_pos.z;
                }
                modal.canned.active = true;
                block_motion_code = Some(MotionMode::DrillDeepPeck);
                entered_canned_cycle = true;
            }
            (90, None) => modal.distance_mode = DistanceMode::Absolute,
            (91, None) => modal.distance_mode = DistanceMode::Incremental,
            (90, Some(1)) => modal.arc_ijk_mode = ArcCenterInputMode::Absolute,
            (91, Some(1)) => modal.arc_ijk_mode = ArcCenterInputMode::Incremental,
            (93, None) => modal.feed_mode = FeedMode::InverseTime,
            (94, None) => modal.feed_mode = FeedMode::UnitsPerMin,
            (98, None) => modal.retract_mode = RetractMode::InitialZ,
            (99, None) => modal.retract_mode = RetractMode::RPlane,
            _ => {
                let code = format_normalized_code('G', maj, min);
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    Some(col),
                    ParseSeverity::Warning,
                    ParseDiagnosticKind::UnknownCode,
                    Some(code.clone()),
                    format!("unknown G-code {code} is not recognized by backplot parser"),
                    &lexed.raw_line,
                ));
            }
        }
    }

    if let Some(m) = block_motion_code {
        modal.motion_mode = Some(m);
    }

    // 2. Process T# pre-select and M-codes (separating pre-motion vs post-motion M-codes)
    if let Some(t_num) = t_word {
        modal.pending_tool_number = Some(t_num);
        if !*any_motion_seen
            && current_section.tb.segments_wcs.is_empty()
            && *tool_change_count == 0
        {
            modal.tool_number = t_num;
            current_section.tool_number = t_num;
        }
    }

    let mut has_m6 = false;
    let mut start_spindle: Option<SpindleDirection> = None;
    let mut stop_spindle = false;
    let mut new_coolant: Option<CoolantMode> = None;
    let mut end_program = false;

    for &(maj, min, col) in &m_codes {
        if let Some(GCodeHazard::Hazardous(reason)) = classify_hazardous_m_code(maj, min) {
            has_hazardous_code = true;
            diagnostics.push(ParseDiagnostic::new(
                lexed.line_number,
                Some(col),
                ParseSeverity::Error,
                ParseDiagnosticKind::UnsupportedCode,
                Some(format_normalized_code('M', maj, min)),
                format!(
                    "unsupported hazardous code {}: {reason}",
                    format_normalized_code('M', maj, min)
                ),
                &lexed.raw_line,
            ));
            continue;
        }
        match (maj, min) {
            (0, None) | (1, None) => {}
            (2, None) | (30, None) => end_program = true,
            (3, None) => start_spindle = Some(SpindleDirection::Cw),
            (4, None) => start_spindle = Some(SpindleDirection::Ccw),
            (5, None) => stop_spindle = true,
            (6, None) => has_m6 = true,
            (7, None) => new_coolant = Some(CoolantMode::Mist),
            (8, None) => new_coolant = Some(CoolantMode::Flood),
            (9, None) => new_coolant = Some(CoolantMode::Disabled),
            _ => {
                let code = format_normalized_code('M', maj, min);
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    Some(col),
                    ParseSeverity::Warning,
                    ParseDiagnosticKind::UnknownCode,
                    Some(code.clone()),
                    format!("unknown M-code {code} is not recognized by backplot parser"),
                    &lexed.raw_line,
                ));
            }
        }
    }

    // Do not execute motion or latch feedrate from a block rejected for hazardous unsupported codes.
    if has_hazardous_code {
        return res;
    }

    // Execute M6 tool change (partitioning sections when previous section already emitted motion)
    if has_m6 {
        let new_tool = modal
            .pending_tool_number
            .take()
            .unwrap_or(modal.tool_number);
        let is_first = *tool_change_count == 0;
        *tool_change_count += 1;

        if !current_section.tb.segments_wcs.is_empty() {
            let next_idx = sections.len() + 1;
            let finished = std::mem::replace(
                current_section,
                SectionBuilder::new(
                    next_idx,
                    new_tool,
                    lexed.line_number,
                    ctx.options.default_rotary_rate_deg_min,
                ),
            )
            .finish();
            sections.push(finished);
            // Physical ATC retracts safely to tool-change Z
            if modal.has_pos {
                let safe_z = modal.safe_retract_z_mm(ctx.header.safe_clearance_z_mm);
                modal.cur_pos.z = modal.cur_pos.z.max(safe_z);
            }
        } else {
            current_section.tool_number = new_tool;
            current_section.start_line = lexed.line_number;
        }

        modal.tool_number = new_tool;
        modal.length_offset_h = None;
        modal.canned.cancel();
        current_section.record_with_span(ctx.span, |tb| {
            tb.push_event(ClEvent::ToolChange {
                tool_number: new_tool,
                length_offset: new_tool,
                diameter_offset: new_tool,
                tool_desc: format!("T{new_tool}"),
                is_first_tool: is_first,
            });
        });
    }

    // Spindle speed S & pre-motion M3/M4
    if let Some(s) = s_word
        && s.is_finite()
        && s >= 0.0
    {
        modal.spindle_rpm = s;
        if start_spindle.is_none()
            && let Some(dir) = modal.spindle_dir
        {
            current_section.record_with_span(ctx.span, |tb| {
                tb.push_event(ClEvent::SpindleStart {
                    rpm: s,
                    direction: dir,
                });
            });
        }
    }
    if let Some(dir) = start_spindle {
        modal.spindle_dir = Some(dir);
        modal.warned_spindle_off_in_run = false;
        current_section.record_with_span(ctx.span, |tb| {
            tb.push_event(ClEvent::SpindleStart {
                rpm: modal.spindle_rpm,
                direction: dir,
            });
        });
    }

    // Coolant M7/M8 (pre-motion; M9 applied post-motion if motion exists on this line)
    if let Some(c) = new_coolant
        && c != CoolantMode::Disabled
    {
        modal.coolant = c;
        current_section.record_with_span(ctx.span, |tb| {
            tb.push_event(ClEvent::Coolant { mode: c });
        });
    }

    // Update G94 modal feedrate (`F` under `G93` is non-modal per RS274NGC)
    if let Some(f) = f_word {
        if !f.is_finite() || f < 0.0 {
            diagnostics.push(ParseDiagnostic::new(
                lexed.line_number,
                None,
                ParseSeverity::Error,
                ParseDiagnosticKind::InvalidFeedrate,
                Some(format!("F{f}")),
                format!("feedrate F ({f}) must be finite and >= 0"),
                &lexed.raw_line,
            ));
        } else if modal.feed_mode == FeedMode::UnitsPerMin {
            modal.feed_mm_min = modal.to_mm(f);
        }
    }

    // 3. Non-modal special blocks (`G4` dwell, `G53` machine coords, `G28`/`G30` home retract)
    if is_dwell {
        let dwell_raw = p_word.or(x_word).unwrap_or(0.0);
        if dwell_raw >= 100.0 {
            diagnostics.push(ParseDiagnostic::new(
                lexed.line_number,
                None,
                ParseSeverity::Warning,
                ParseDiagnosticKind::AmbiguousDwell,
                Some(format!("G4 P{dwell_raw}")),
                format!(
                    "G4 dwell P{dwell_raw} >= 100 may use milliseconds (Fanuc/GRBL dialect) rather than seconds"
                ),
                &lexed.raw_line,
            ));
        }
        let seconds = if dwell_raw >= 100.0 {
            dwell_raw / 1000.0
        } else {
            dwell_raw.max(0.0)
        };
        if seconds > 1e-6 {
            current_section.record_with_span(ctx.span, |tb| {
                tb.push_event(ClEvent::Dwell { seconds });
            });
        }
        apply_post_motion_m_codes(
            stop_spindle,
            new_coolant,
            end_program,
            ctx.span,
            modal,
            current_section,
            &mut res,
        );
        return res;
    }

    if is_g53 || is_home_retract.is_some() {
        let code_lbl = if is_g53 {
            "G53"
        } else {
            is_home_retract.unwrap_or("G28")
        };
        let safe_z = modal.safe_retract_z_mm(ctx.header.safe_clearance_z_mm);
        if modal.has_pos && modal.cur_pos.z < safe_z - 1e-4 {
            let target = DVec3::new(modal.cur_pos.x, modal.cur_pos.y, safe_z);
            current_section.seed_position_if_unset(modal.cur_pos, modal.cur_rotary_deg, ctx.span);
            res.added_segments += current_section.record_with_span(ctx.span, |tb| {
                tb.rapid_to(target);
            });
            modal.cur_pos = target;
            *any_motion_seen = true;
        }
        diagnostics.push(ParseDiagnostic::new(
            lexed.line_number,
            None,
            ParseSeverity::Info,
            ParseDiagnosticKind::MachineRetract,
            Some(code_lbl.to_string()),
            format!(
                "{code_lbl} machine-home retract interpreted as safe vertical clearance lift to Z={safe_z:.2} mm without altering WCS XY"
            ),
            &lexed.raw_line,
        ));
        apply_post_motion_m_codes(
            stop_spindle,
            new_coolant,
            end_program,
            ctx.span,
            modal,
            current_section,
            &mut res,
        );
        return res;
    }

    // 4. Determine whether this block commands motion
    let rot_word = resolve_rotary_word(a_word, b_word, c_word, modal);
    let has_xyz = x_word.is_some() || y_word.is_some() || z_word.is_some();
    let has_ijk_or_r = i_word.is_some() || j_word.is_some() || k_word.is_some() || r_word.is_some();
    let has_rot = rot_word.is_some();

    let should_execute_motion = if let Some(mode) = modal.motion_mode {
        if mode.is_canned() {
            entered_canned_cycle || x_word.is_some() || y_word.is_some()
        } else {
            has_xyz
                || has_rot
                || (matches!(mode, MotionMode::ArcCw | MotionMode::ArcCcw) && has_ijk_or_r)
        }
    } else {
        false
    };

    if should_execute_motion && let Some(mode) = modal.motion_mode {
        let p_for_arc = if is_g64 { None } else { p_word };
        let added = execute_motion(
            mode,
            &MotionWords {
                x_word,
                y_word,
                z_word,
                rot_word,
                i_word,
                j_word,
                k_word,
                r_word,
                f_word,
                p_word: p_for_arc,
                q_word,
                l_word,
            },
            lexed,
            ctx,
            modal,
            current_section,
            diagnostics,
        );
        res.added_segments += added;
        *any_motion_seen = true;
    }

    apply_post_motion_m_codes(
        stop_spindle,
        new_coolant,
        end_program,
        ctx.span,
        modal,
        current_section,
        &mut res,
    );
    res
}

struct MotionWords {
    x_word: Option<f64>,
    y_word: Option<f64>,
    z_word: Option<f64>,
    rot_word: Option<f64>,
    i_word: Option<f64>,
    j_word: Option<f64>,
    k_word: Option<f64>,
    r_word: Option<f64>,
    f_word: Option<f64>,
    p_word: Option<f64>,
    q_word: Option<f64>,
    l_word: Option<f64>,
}

fn resolve_rotary_word(
    a_word: Option<f64>,
    b_word: Option<f64>,
    c_word: Option<f64>,
    modal: &mut ModalState,
) -> Option<f64> {
    if let Some(v) = a_word {
        modal.rotary_axis_letter.get_or_insert('A');
        return Some(v);
    }
    if let Some(v) = b_word {
        modal.rotary_axis_letter.get_or_insert('B');
        return Some(v);
    }
    if let Some(v) = c_word {
        modal.rotary_axis_letter.get_or_insert('C');
        return Some(v);
    }
    None
}

fn apply_post_motion_m_codes(
    stop_spindle: bool,
    new_coolant: Option<CoolantMode>,
    end_program: bool,
    span: &GCodeSourceSpan,
    modal: &mut ModalState,
    current_section: &mut SectionBuilder,
    res: &mut BlockExecResult,
) {
    if new_coolant == Some(CoolantMode::Disabled) {
        modal.coolant = CoolantMode::Disabled;
        current_section.record_with_span(span, |tb| {
            tb.push_event(ClEvent::Coolant {
                mode: CoolantMode::Disabled,
            });
        });
    }
    if stop_spindle {
        modal.spindle_dir = None;
        modal.warned_spindle_off_in_run = false;
        current_section.record_with_span(span, |tb| {
            tb.push_event(ClEvent::SpindleStop);
        });
    }
    if end_program {
        current_section.record_with_span(span, |tb| {
            tb.push_event(ClEvent::ProgramEnd);
        });
        res.program_ended = true;
    }
}

fn execute_motion(
    mode: MotionMode,
    w: &MotionWords,
    lexed: &LexedLine,
    ctx: &BlockContext<'_>,
    modal: &mut ModalState,
    section: &mut SectionBuilder,
    diagnostics: &mut Vec<ParseDiagnostic>,
) -> usize {
    if mode.is_canned() {
        return execute_canned_cycle(mode, w, lexed, ctx, modal, section, diagnostics);
    }

    let prev_pos = modal.cur_pos;
    let prev_rot = modal.cur_rotary_deg;

    let target_pos = resolve_target_xyz(modal, w.x_word, w.y_word, w.z_word);
    let target_rot = match w.rot_word {
        Some(v) => match modal.distance_mode {
            DistanceMode::Absolute => v,
            DistanceMode::Incremental => prev_rot + v,
        },
        None => prev_rot,
    };

    if matches!(mode, MotionMode::Rapid) {
        // Guard against a 1-line program plunging straight into Z < 0 with no prior position
        if section.tb.current_pos().is_none() {
            if modal.has_pos {
                if target_pos.z < modal.cur_pos.z - 1e-4 {
                    section.seed_position_if_unset(modal.cur_pos, modal.cur_rotary_deg, ctx.span);
                }
            } else if target_pos.z < -1e-4 {
                let safe_z = modal.safe_retract_z_mm(ctx.header.safe_clearance_z_mm);
                section.seed_position_if_unset(
                    DVec3::new(target_pos.x, target_pos.y, safe_z),
                    prev_rot,
                    ctx.span,
                );
            }
        }

        let xyz_changed = !modal.has_pos || prev_pos.distance(target_pos) > 1e-7;
        let rot_changed = (target_rot - prev_rot).abs() > 1e-6;
        let added = if rot_changed && xyz_changed {
            section.record_with_span(ctx.span, |tb| {
                tb.rotary_rapid_to(target_pos, target_rot);
            })
        } else if rot_changed {
            if section.tb.current_pos().is_none() {
                section.seed_position_if_unset(target_pos, prev_rot, ctx.span);
            }
            section.record_with_span(ctx.span, |tb| {
                tb.rotary_index_to(target_rot, true, None);
            })
        } else {
            section.record_with_span(ctx.span, |tb| {
                tb.rapid_to(target_pos);
            })
        };

        modal.cur_pos = target_pos;
        modal.cur_rotary_deg = target_rot;
        modal.has_pos = true;
        modal.observe_z_mm(target_pos.z);
        return added;
    }

    // Cutting move (`G1`, `G2`, `G3`): check spindle running & feedrate validity
    warn_if_spindle_stopped(lexed, modal, diagnostics);

    // Ensure builder has a valid start position for cutting moves
    if section.tb.current_pos().is_none() {
        let seed = if modal.has_pos {
            modal.cur_pos
        } else {
            DVec3::new(
                target_pos.x,
                target_pos.y,
                modal.safe_retract_z_mm(ctx.header.safe_clearance_z_mm),
            )
        };
        section.seed_position_if_unset(seed, prev_rot, ctx.span);
        modal.cur_pos = seed;
        modal.has_pos = true;
    }
    let start_pos = section.tb.current_pos().unwrap_or(modal.cur_pos);

    match mode {
        MotionMode::Linear => {
            let linear_dist = start_pos.distance(target_pos);
            let d_deg = (target_rot - prev_rot).abs();
            let r_eff = (0.5 * (start_pos.z.abs() + target_pos.z.abs())).max(1.0);
            let s_comb = linear_dist.hypot(r_eff * d_deg.to_radians());

            let Some(feed_mm_min) = resolve_cutting_feed_mm_min(
                modal,
                w.f_word,
                s_comb,
                linear_dist <= 1e-7 && d_deg > 1e-6,
                r_eff,
                lexed,
                diagnostics,
            ) else {
                return 0;
            };

            let role = classify_motion_role(start_pos, target_pos);
            let added = if d_deg > 1e-6 {
                section.record_with_span(ctx.span, |tb| {
                    tb.rotary_linear_to(target_pos, target_rot, feed_mm_min, r_eff, role);
                })
            } else {
                section.record_with_span(ctx.span, |tb| {
                    tb.linear_to(target_pos, feed_mm_min, role);
                })
            };

            modal.cur_pos = target_pos;
            modal.cur_rotary_deg = target_rot;
            modal.has_pos = true;
            modal.observe_z_mm(target_pos.z);
            added
        }
        MotionMode::ArcCw | MotionMode::ArcCcw => {
            let dir = if matches!(mode, MotionMode::ArcCw) {
                ArcDir::CW
            } else {
                ArcDir::CCW
            };
            let arc_in = ArcBlockInput {
                plane: modal.plane,
                dir,
                start_wcs: start_pos,
                end_wcs: target_pos,
                ijk_mode: modal.arc_ijk_mode,
                i_mm: w.i_word.map(|v| modal.to_mm(v)),
                j_mm: w.j_word.map(|v| modal.to_mm(v)),
                k_mm: w.k_word.map(|v| modal.to_mm(v)),
                r_mm: w.r_word.map(|v| modal.to_mm(v)),
                p_turns: w.p_word,
            };
            let resolved = match solve_arc(&arc_in) {
                Ok(a) => a,
                Err(err) => {
                    diagnostics.push(ParseDiagnostic::new(
                        lexed.line_number,
                        None,
                        ParseSeverity::Error,
                        ParseDiagnosticKind::MalformedArc,
                        Some(if dir == ArcDir::CW { "G2" } else { "G3" }.to_string()),
                        err.message,
                        &lexed.raw_line,
                    ));
                    return 0;
                }
            };
            if let Some(warn) = resolved.warning {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Warning,
                    ParseDiagnosticKind::MalformedArc,
                    Some(if dir == ArcDir::CW { "G2" } else { "G3" }.to_string()),
                    warn,
                    &lexed.raw_line,
                ));
            }

            let planar_len = resolved.radius_mm * resolved.signed_sweep_rad.abs();
            let axial_delta = match resolved.plane {
                ArcPlane::XY => target_pos.z - start_pos.z,
                ArcPlane::XZ => target_pos.y - start_pos.y,
                ArcPlane::YZ => target_pos.x - start_pos.x,
            };
            let arc_len = planar_len.hypot(axial_delta);

            let Some(feed_mm_min) = resolve_cutting_feed_mm_min(
                modal,
                w.f_word,
                arc_len,
                false,
                1.0,
                lexed,
                diagnostics,
            ) else {
                return 0;
            };

            let role = if (target_pos.z - start_pos.z) < -1e-4 {
                MotionRole::Ramp
            } else {
                MotionRole::Cut
            };
            let added = match resolved.plane {
                ArcPlane::XY => section.record_with_span(ctx.span, |tb| {
                    tb.arc_xy_to(XyArcMove {
                        end_wcs: target_pos,
                        center_xy: chip_math::DVec2::new(
                            resolved.center_wcs.x,
                            resolved.center_wcs.y,
                        ),
                        radius_mm: resolved.radius_mm,
                        ccw: matches!(resolved.dir, ArcDir::CCW),
                        turns: resolved.extra_turns,
                        feed_mm_min,
                        role,
                    });
                }),
                ArcPlane::XZ | ArcPlane::YZ => section.record_with_span(ctx.span, |tb| {
                    tb.arc_vertical_plane_to(VerticalArcMove {
                        plane: resolved.plane,
                        end_wcs: target_pos,
                        center_wcs: resolved.center_wcs,
                        radius_mm: resolved.radius_mm,
                        signed_sweep_rad: resolved.signed_sweep_rad,
                        feed_mm_min,
                        role,
                    });
                }),
            };

            modal.cur_pos = target_pos;
            modal.has_pos = true;
            modal.observe_z_mm(target_pos.z);
            added
        }
        _ => 0,
    }
}

fn execute_canned_cycle(
    mode: MotionMode,
    w: &MotionWords,
    lexed: &LexedLine,
    ctx: &BlockContext<'_>,
    modal: &mut ModalState,
    section: &mut SectionBuilder,
    diagnostics: &mut Vec<ParseDiagnostic>,
) -> usize {
    let repeat_count = match w.l_word {
        Some(l) if l.is_finite() && l >= 0.0 && (l - l.round()).abs() <= 1e-4 => {
            let n = l.round() as usize;
            if n > 2_000 {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Error,
                    ParseDiagnosticKind::InvalidCannedCycle,
                    Some(format!("L{n}")),
                    format!("canned cycle repeat count L{n} exceeds safety ceiling (2000)"),
                    &lexed.raw_line,
                ));
                return 0;
            }
            n
        }
        Some(l) => {
            diagnostics.push(ParseDiagnostic::new(
                lexed.line_number,
                None,
                ParseSeverity::Error,
                ParseDiagnosticKind::InvalidCannedCycle,
                Some(format!("L{l}")),
                format!("invalid canned cycle repeat count L{l}"),
                &lexed.raw_line,
            ));
            return 0;
        }
        None => 1,
    };

    if modal.feed_mode == FeedMode::InverseTime {
        diagnostics.push(ParseDiagnostic::new(
            lexed.line_number,
            None,
            ParseSeverity::Error,
            ParseDiagnosticKind::InvalidFeedrate,
            Some("G93".to_string()),
            "canned drilling cycles are not permitted while G93 inverse-time feed mode is active",
            &lexed.raw_line,
        ));
        return 0;
    }

    if modal.feed_mm_min <= 1e-6 {
        diagnostics.push(ParseDiagnostic::new(
            lexed.line_number,
            None,
            ParseSeverity::Error,
            ParseDiagnosticKind::InvalidFeedrate,
            Some("F0".to_string()),
            "canned drilling cycle executed with zero active feedrate F == 0",
            &lexed.raw_line,
        ));
        return 0;
    }

    warn_if_spindle_stopped(lexed, modal, diagnostics);

    let r_mm = w.r_word.map(|v| match modal.distance_mode {
        DistanceMode::Absolute => modal.to_mm(v),
        DistanceMode::Incremental => modal.cur_pos.z + modal.to_mm(v),
    });
    let z_mm = w.z_word.map(|v| match modal.distance_mode {
        DistanceMode::Absolute => modal.to_mm(v),
        DistanceMode::Incremental => {
            let base = r_mm.or(modal.canned.r_plane_mm).unwrap_or(modal.cur_pos.z);
            base + modal.to_mm(v)
        }
    });
    let q_mm = w.q_word.map(|v| modal.to_mm(v));

    if repeat_count == 0 {
        if let Some(z) = z_mm {
            modal.canned.z_bottom_mm = Some(z);
        }
        if let Some(r) = r_mm {
            modal.canned.r_plane_mm = Some(r);
        }
        if let Some(q) = q_mm {
            modal.canned.q_peck_mm = Some(q);
        }
        if let Some(p) = w.p_word {
            modal.canned.p_dwell_sec = Some(p);
        }
        return 0;
    }

    let mut total_added = 0usize;
    let dx = w.x_word.map(|v| modal.to_mm(v));
    let dy = w.y_word.map(|v| modal.to_mm(v));

    for rep in 0..repeat_count {
        let hole_x = match (modal.distance_mode, dx) {
            (DistanceMode::Absolute, Some(v)) => v,
            (DistanceMode::Incremental, Some(v)) => modal.cur_pos.x + v,
            (_, None) => modal.cur_pos.x,
        };
        let hole_y = match (modal.distance_mode, dy) {
            (DistanceMode::Absolute, Some(v)) => v,
            (DistanceMode::Incremental, Some(v)) => modal.cur_pos.y + v,
            (_, None) => modal.cur_pos.y,
        };

        let spec = match resolve_canned_cycle(
            &mut modal.canned,
            &CannedCycleResolveInput {
                motion_mode: mode,
                retract_mode: modal.retract_mode,
                hole_xy_mm: (hole_x, hole_y),
                z_mm: if rep == 0 { z_mm } else { None },
                r_mm: if rep == 0 { r_mm } else { None },
                q_mm: if rep == 0 { q_mm } else { None },
                p_sec: if rep == 0 { w.p_word } else { None },
                feed_mm_min: modal.feed_mm_min,
                max_pecks_per_hole: ctx.options.max_pecks_per_hole,
            },
        ) {
            Ok(s) => s,
            Err(err) => {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Error,
                    ParseDiagnosticKind::InvalidCannedCycle,
                    Some(canned_code_label(mode).to_string()),
                    err.message,
                    &lexed.raw_line,
                ));
                return total_added;
            }
        };

        if section.tb.current_pos().is_none() {
            let start_z = spec.clear_z_wcs.max(spec.r_plane_z_wcs);
            section.seed_position_if_unset(
                DVec3::new(hole_x, hole_y, start_z),
                modal.cur_rotary_deg,
                ctx.span,
            );
        }

        total_added += section.record_with_span(ctx.span, |tb| {
            tb.emit_drill_cycle(spec);
        });

        let end_z = match modal.retract_mode {
            RetractMode::InitialZ => spec.clear_z_wcs.max(spec.r_plane_z_wcs),
            RetractMode::RPlane => spec.r_plane_z_wcs,
        };
        modal.cur_pos = DVec3::new(hole_x, hole_y, end_z);
        modal.has_pos = true;
        modal.observe_z_mm(end_z);
    }

    total_added
}

fn resolve_target_xyz(
    modal: &ModalState,
    x_word: Option<f64>,
    y_word: Option<f64>,
    z_word: Option<f64>,
) -> DVec3 {
    let cur = modal.cur_pos;
    let x = match x_word {
        Some(v) => match modal.distance_mode {
            DistanceMode::Absolute => modal.to_mm(v),
            DistanceMode::Incremental => cur.x + modal.to_mm(v),
        },
        None => cur.x,
    };
    let y = match y_word {
        Some(v) => match modal.distance_mode {
            DistanceMode::Absolute => modal.to_mm(v),
            DistanceMode::Incremental => cur.y + modal.to_mm(v),
        },
        None => cur.y,
    };
    let z = match z_word {
        Some(v) => match modal.distance_mode {
            DistanceMode::Absolute => modal.to_mm(v),
            DistanceMode::Incremental => cur.z + modal.to_mm(v),
        },
        None => cur.z,
    };
    DVec3::new(x, y, z)
}

fn resolve_cutting_feed_mm_min(
    modal: &ModalState,
    block_f_word: Option<f64>,
    combined_dist_mm: f64,
    is_pure_rotary_g94: bool,
    r_eff_mm: f64,
    lexed: &LexedLine,
    diagnostics: &mut Vec<ParseDiagnostic>,
) -> Option<f64> {
    match modal.feed_mode {
        FeedMode::UnitsPerMin => {
            if modal.feed_mm_min <= 1e-6 {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Error,
                    ParseDiagnosticKind::InvalidFeedrate,
                    Some("F0".to_string()),
                    "cutting move executed with active feedrate F == 0",
                    &lexed.raw_line,
                ));
                return None;
            }
            if is_pure_rotary_g94 {
                // Under G94, pure rotary `F` is in deg/min; convert to equivalent workpiece-surface mm/min
                let deg_min = if modal.units_is_inch {
                    modal.feed_mm_min / chip_math::MM_PER_INCH
                } else {
                    modal.feed_mm_min
                };
                Some((deg_min.to_radians() * r_eff_mm.max(1.0)).max(1.0))
            } else {
                Some(modal.feed_mm_min)
            }
        }
        FeedMode::InverseTime => {
            let Some(f_g93) = block_f_word else {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Error,
                    ParseDiagnosticKind::InvalidFeedrate,
                    Some("G93".to_string()),
                    "G93 inverse-time cutting move is missing required per-block F word",
                    &lexed.raw_line,
                ));
                return None;
            };
            if !f_g93.is_finite() || f_g93 <= 1e-6 {
                diagnostics.push(ParseDiagnostic::new(
                    lexed.line_number,
                    None,
                    ParseSeverity::Error,
                    ParseDiagnosticKind::InvalidFeedrate,
                    Some(format!("F{f_g93}")),
                    format!("G93 inverse-time feedrate F ({f_g93}) must be > 0"),
                    &lexed.raw_line,
                ));
                return None;
            }
            let dt_min = 1.0 / f_g93;
            let feed_mm_min = if combined_dist_mm > 1e-6 {
                (combined_dist_mm / dt_min).clamp(1.0, 200_000.0)
            } else {
                modal.feed_mm_min.max(100.0)
            };
            Some(feed_mm_min)
        }
    }
}

fn warn_if_spindle_stopped(
    lexed: &LexedLine,
    modal: &mut ModalState,
    diagnostics: &mut Vec<ParseDiagnostic>,
) {
    if modal.spindle_dir.is_none() && !modal.warned_spindle_off_in_run {
        modal.warned_spindle_off_in_run = true;
        diagnostics.push(ParseDiagnostic::new(
            lexed.line_number,
            None,
            ParseSeverity::Warning,
            ParseDiagnosticKind::SpindleNotRunning,
            Some("M5".to_string()),
            "cutting move commanded while spindle is stopped (missing M3/M4 or after M5)",
            &lexed.raw_line,
        ));
    }
}

#[inline]
fn classify_motion_role(start: DVec3, end: DVec3) -> MotionRole {
    let dxy = (end.x - start.x).hypot(end.y - start.y);
    let dz = end.z - start.z;
    if dxy <= 1e-4 && dz < -1e-4 {
        MotionRole::Plunge
    } else if dz < -1e-4 {
        MotionRole::Ramp
    } else {
        MotionRole::Cut
    }
}

#[inline]
const fn canned_code_label(mode: MotionMode) -> &'static str {
    match mode {
        MotionMode::DrillSimple => "G81",
        MotionMode::DrillDwell => "G82",
        MotionMode::DrillDeepPeck => "G83",
        MotionMode::DrillChipBreak => "G73",
        _ => "G81",
    }
}
