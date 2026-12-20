//! Pure-Rust Gherkin `Scenario Outline:` + `Examples:` expansion helpers shared by
//! `crates/chip-bdd/build.rs` and unit tests (`vars_tests.rs`).

use std::collections::BTreeSet;

/// Validates an `Examples:` header row and returns trimmed column names.
///
/// Rejects empty header rows, empty header cells, and duplicate column names.
pub fn validate_examples_headers(
    headers: &[String],
    file_path: &str,
    outline_name: &str,
) -> Result<Vec<String>, String> {
    if headers.is_empty() {
        return Err(format!(
            "Scenario Outline '{outline_name}' in '{file_path}' has an Examples table with an empty header row"
        ));
    }
    let mut trimmed = Vec::with_capacity(headers.len());
    let mut seen = BTreeSet::new();
    for (idx, raw) in headers.iter().enumerate() {
        let name = raw.trim().to_string();
        if name.is_empty() {
            return Err(format!(
                "Scenario Outline '{outline_name}' in '{file_path}' has an empty header cell at column {}",
                idx + 1
            ));
        }
        if !seen.insert(name.clone()) {
            return Err(format!(
                "Scenario Outline '{outline_name}' in '{file_path}' has duplicate Examples header column '{name}'"
            ));
        }
        trimmed.push(name);
    }
    Ok(trimmed)
}

/// Substitutes `<col>` placeholders in `template` using `(header, value)` pairs from an `Examples:`
/// data row.
#[must_use]
pub fn substitute_outline_text(template: &str, row_pairs: &[(String, String)]) -> String {
    let mut out = template.to_string();
    for (col, val) in row_pairs {
        let needle = format!("<{col}>");
        if out.contains(&needle) {
            out = out.replace(&needle, val);
        }
    }
    out
}

/// Returns any unresolved `<placeholder>` tokens (`<[A-Za-z_][A-Za-z0-9_-]*>`) remaining in `text`
/// after `Examples:` substitution.
#[must_use]
pub fn find_unresolved_outline_placeholders(text: &str) -> Vec<String> {
    let mut unresolved = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<'
            && let Some(rel_close) = text[i + 1..].find('>')
        {
            let inner = &text[i + 1..i + 1 + rel_close];
            if is_outline_placeholder_ident(inner) {
                unresolved.push(format!("<{inner}>"));
                i += rel_close + 2;
                continue;
            }
        }
        i += 1;
    }
    unresolved
}

fn is_outline_placeholder_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Formats the deterministic expanded scenario display name for an `Examples:` row.
#[must_use]
pub fn format_outline_scenario_name(
    expanded_name: &str,
    global_row: usize,
    row_pairs: &[(String, String)],
) -> String {
    let summary = row_pairs
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{expanded_name} [Example #{global_row}: {summary}]")
}

/// Builds a concise, deterministic test-function slug suffix for an expanded `Examples:` row.
#[must_use]
pub fn format_outline_fn_slug(
    expanded_name: &str,
    global_row: usize,
    row_pairs: &[(String, String)],
) -> String {
    let vals = row_pairs
        .iter()
        .map(|(_, v)| v.as_str())
        .collect::<Vec<_>>()
        .join("_");
    format!("{expanded_name}_ex{global_row}_{vals}")
}
