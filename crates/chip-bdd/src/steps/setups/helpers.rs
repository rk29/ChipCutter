//! Shared setup builders, tool selectors, geometry helpers, and validation matchers for Domain 3.

use chip_cad::{CadDocument, CadKernel, MonstertruckKernel};
use chip_math::{ArcPolyline2D, ArcSegment2D, DEFAULT_TESS_CHORD_TOL_MM, DVec2};
use chip_project::{
    DiagnosticSeverity, ModelEntry, ProjectDocument, ProjectValidationReport, compute_sha256_hex,
};
use chip_tools::{CutterGeometry, ToolId, default_starter_tool_library};

use crate::{registry::StepError, steps::cad::build_parametric_plate_step};

// ── Shared builders ──────────────────────────────────────────────────────────────────────────────

pub(super) fn build_plate_project_and_doc(
    lx: f64,
    ly: f64,
    lz: f64,
    project_name: &str,
    model_filename: &str,
) -> Result<(ProjectDocument, CadDocument, Vec<u8>), StepError> {
    let step = build_parametric_plate_step(model_filename, [lx, ly, lz], 0.0, &[], &[], false)?;
    let doc = MonstertruckKernel
        .load_step_bytes(model_filename, step.as_bytes(), DEFAULT_TESS_CHORD_TOL_MM)
        .map_err(|e| StepError::Execution(format!("load plate STEP: {e}")))?;
    let sha = compute_sha256_hex(step.as_bytes());
    let mut project = ProjectDocument::new(project_name);
    project
        .models
        .push(ModelEntry::new("part_model_1", model_filename, &sha));
    let starter = default_starter_tool_library();
    for t in &starter.tools {
        project.ensure_tool_embedded(t);
    }
    Ok((project, doc, step.into_bytes()))
}

pub(super) fn find_flat_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| {
            matches!(t.geometry, CutterGeometry::FlatEndmill { diameter_mm, .. } if diameter_mm <= 6.5)
        })
        .or_else(|| {
            project
                .tools
                .iter()
                .find(|t| matches!(t.geometry, CutterGeometry::FlatEndmill { .. }))
        })
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no flat endmill in project tools".to_string()))
}

pub(super) fn find_ball_endmill_id(project: &ProjectDocument) -> Result<ToolId, StepError> {
    project
        .tools
        .iter()
        .find(|t| matches!(t.geometry, CutterGeometry::BallEndmill { .. }))
        .map(|t| t.id.clone())
        .ok_or_else(|| StepError::Execution("no ball endmill in project tools".to_string()))
}

pub(super) fn closed_rect_polyline(
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
) -> ArcPolyline2D {
    let p0 = DVec2::new(min_x, min_y);
    let p1 = DVec2::new(max_x, min_y);
    let p2 = DVec2::new(max_x, max_y);
    let p3 = DVec2::new(min_x, max_y);
    ArcPolyline2D {
        segments: vec![
            ArcSegment2D::Line { start: p0, end: p1 },
            ArcSegment2D::Line { start: p1, end: p2 },
            ArcSegment2D::Line { start: p2, end: p3 },
            ArcSegment2D::Line { start: p3, end: p0 },
        ],
        closed: true,
    }
}

/// Verifies `report` contains at least one Error diagnostic matching any keyword in `keywords`.
/// Exposed publicly for negative unit tests.
pub fn verify_validation_report_has_error_matching(
    report: &ProjectValidationReport,
    keywords: &[&str],
    context_label: &str,
) -> Result<(), StepError> {
    if report.is_valid() {
        return Err(StepError::Assertion(format!(
            "expected validation error for {context_label}, but report was valid ({} warnings)",
            report.warning_count()
        )));
    }
    let matched = report.diagnostics.iter().any(|d| {
        if d.severity != DiagnosticSeverity::Error {
            return false;
        }
        let lower = d.message.to_ascii_lowercase();
        keywords.iter().any(|kw| lower.contains(kw))
    });
    if !matched {
        let msgs: Vec<&str> = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == DiagnosticSeverity::Error)
            .map(|d| d.message.as_str())
            .collect();
        return Err(StepError::Assertion(format!(
            "validation errors for {context_label} did not match any expected keyword {keywords:?}; got: {msgs:?}"
        )));
    }
    Ok(())
}
