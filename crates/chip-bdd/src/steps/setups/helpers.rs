//! Shared validation matchers for Domain 3 setup BDD steps.

use chip_project::{DiagnosticSeverity, ProjectValidationReport};

use crate::registry::StepError;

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
