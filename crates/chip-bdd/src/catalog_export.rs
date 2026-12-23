//! Deterministic canonical JSON export of the compiled BDD scenario catalog (`ALL_SCENARIOS`)
//! enriched with canonical Rust [`StepRegistry`] step templates.
//!
//! Used by `bdd-report --catalog-json` and `scripts/generate_bdd_step_graph.py` per
//! `specs/14-bdd-step-graph.md` so the Rust BDD crate remains the single source of truth for
//! Gherkin parsing, `Scenario Outline:` expansion, `@tag` inheritance, and typed template matching.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::{
    registry::{ExecutionMode, ScenarioSpec, StepKind, StepRegistry},
    template::normalize_step_text,
};

/// Schema version emitted by [`export_scenario_catalog`] and `bdd-report --catalog-json`.
pub const CATALOG_EXPORT_SCHEMA_VERSION: u32 = 2;

/// Canonical JSON record for a single expanded Gherkin step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogStepRecord {
    /// Effective lowercase Gherkin phase (`"given"`, `"when"`, or `"then"`).
    pub kind: &'static str,
    /// Exact normalized step text after `Scenario Outline:` expansion.
    pub text: String,
    /// Canonical matched Rust step template from [`StepRegistry`], falling back to `text` for
    /// unbound steps (e.g., planned `@ignore` or `@disabled` scenarios).
    pub template: String,
    /// Repository-relative POSIX Rust source file path (e.g., `"crates/chip-bdd/src/steps/..."`)
    /// where the matched step binding was registered, or `None` (`null` in JSON) for unbound steps.
    pub source_file: Option<String>,
    /// 1-based Rust registration call-site line number in `source_file`, or `None` (`null` in
    /// JSON) for unbound steps.
    pub source_line: Option<u32>,
}

/// Canonical JSON record for a single compiled BDD scenario (or expanded outline row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogScenarioRecord {
    /// Stable deterministic scenario identifier (`ScenarioSpec::id`).
    pub id: String,
    /// Repository-relative `.feature` file path (e.g., `"behavior/cam/facing.feature"`).
    pub file_path: String,
    /// 1-based line number in `file_path` (`Scenario:` keyword line for standard scenarios, or
    /// exact `Examples:` data-row line for expanded `Scenario Outline:` rows).
    pub scenario_line: usize,
    /// Owning `Feature:` title.
    pub feature_name: String,
    /// Expanded scenario title (including outline row disambiguation when applicable).
    pub scenario_name: String,
    /// Original `Scenario Outline:` title when expanded from `Examples:`, or `None`.
    pub outline_name: Option<String>,
    /// 1-based global row index across `Examples:` tables, or `None`.
    pub example_row: Option<usize>,
    /// Deduplicated effective `@tags` preserving discovery order.
    pub tags: Vec<String>,
    /// Lifecycle execution mode (`"active"`, `"ignored"`, or `"disabled"`).
    pub execution_mode: &'static str,
    /// Ordered sequence of expanded steps (including inherited `Background:` steps).
    pub steps: Vec<CatalogStepRecord>,
}

/// Top-level JSON document emitted by `bdd-report --catalog-json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogExport {
    /// Monotonic catalog JSON schema version (`2`).
    pub schema_version: u32,
    /// Ordered list of every scenario in the compiled catalog (`Active`, `Ignored`, `Disabled`).
    pub scenarios: Vec<CatalogScenarioRecord>,
}

const fn step_kind_lowercase(kind: StepKind) -> &'static str {
    match kind {
        StepKind::Given => "given",
        StepKind::When => "when",
        StepKind::Then => "then",
    }
}

const fn execution_mode_lowercase(mode: ExecutionMode) -> &'static str {
    match mode {
        ExecutionMode::Active => "active",
        ExecutionMode::Ignored => "ignored",
        ExecutionMode::Disabled => "disabled",
    }
}

fn normalize_and_dedupe_tags(raw_tags: &[&str]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::with_capacity(raw_tags.len());
    for &raw in raw_tags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let formatted = if trimmed.starts_with('@') {
            trimmed.to_string()
        } else {
            format!("@{trimmed}")
        };
        if seen.insert(formatted.clone()) {
            out.push(formatted);
        }
    }
    out
}

/// Builds a deterministic [`CatalogExport`] from `scenarios` using `registry` to resolve every
/// step's canonical Rust template string.
#[must_use]
pub fn export_scenario_catalog(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
) -> CatalogExport {
    let mut exported = Vec::with_capacity(scenarios.len());
    for spec in scenarios {
        let mode = spec
            .execution_mode_from_tags()
            .unwrap_or(spec.execution_mode);
        let tags = normalize_and_dedupe_tags(spec.tags);

        let mut steps = Vec::with_capacity(spec.steps.len());
        for step in spec.steps {
            let norm_text = normalize_step_text(step.text);
            let (template, source_file, source_line) = match registry.resolve(step.kind, &norm_text)
            {
                Ok(resolved) => (
                    resolved.canonical.to_string(),
                    Some(resolved.source_file.to_string()),
                    Some(resolved.source_line),
                ),
                Err(_) => (norm_text.clone(), None, None),
            };
            steps.push(CatalogStepRecord {
                kind: step_kind_lowercase(step.kind),
                text: norm_text,
                template,
                source_file,
                source_line,
            });
        }

        exported.push(CatalogScenarioRecord {
            id: spec.id.to_string(),
            file_path: spec.file_path.to_string(),
            scenario_line: spec.scenario_line,
            feature_name: spec.feature_name.to_string(),
            scenario_name: spec.scenario_name.to_string(),
            outline_name: spec.outline_name.map(str::to_string),
            example_row: spec.example_row,
            tags,
            execution_mode: execution_mode_lowercase(mode),
            steps,
        });
    }

    CatalogExport {
        schema_version: CATALOG_EXPORT_SCHEMA_VERSION,
        scenarios: exported,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        fs,
        path::{Path, PathBuf},
    };

    use super::*;
    use crate::{
        build_default_registry,
        catalog::ALL_SCENARIOS,
        registry::{StepSpec, normalize_step_source_file},
    };

    fn workspace_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    #[test]
    fn catalog_export_matches_all_scenarios_and_resolves_typed_templates() {
        let registry = build_default_registry();
        let export = export_scenario_catalog(ALL_SCENARIOS, &registry);

        assert_eq!(CATALOG_EXPORT_SCHEMA_VERSION, 2);

        let Ok(json_text) = serde_json::to_string_pretty(&export) else {
            panic!("CatalogExport should serialize cleanly to JSON");
        };
        let Ok(parsed): Result<serde_json::Value, _> = serde_json::from_str(&json_text) else {
            panic!("serialized CatalogExport should parse as valid JSON");
        };

        assert_eq!(
            parsed
                .get("schema_version")
                .and_then(serde_json::Value::as_u64),
            Some(2)
        );
        let Some(scenarios_arr) = parsed
            .get("scenarios")
            .and_then(serde_json::Value::as_array)
        else {
            panic!("CatalogExport JSON must contain a `scenarios` array");
        };
        assert_eq!(scenarios_arr.len(), ALL_SCENARIOS.len());
        assert_eq!(export.scenarios.len(), ALL_SCENARIOS.len());

        let mut parameterized_template_hits = 0usize;
        for sc in &export.scenarios {
            assert!(!sc.id.is_empty(), "scenario id must be non-empty");
            assert!(
                !sc.file_path.is_empty(),
                "scenario file_path must be non-empty"
            );
            assert!(
                sc.scenario_line >= 1,
                "scenario `{}` must have 1-based scenario_line",
                sc.id
            );
            assert!(
                matches!(sc.execution_mode, "active" | "ignored" | "disabled"),
                "unexpected execution_mode: {}",
                sc.execution_mode
            );
            for tag in &sc.tags {
                assert!(
                    tag.starts_with('@'),
                    "exported tag must start with @: {tag}"
                );
            }
            if sc.execution_mode == "active" {
                assert!(
                    !sc.steps.is_empty(),
                    "active scenario `{}` must have steps",
                    sc.id
                );
                for st in &sc.steps {
                    assert!(
                        matches!(st.kind, "given" | "when" | "then"),
                        "unexpected step kind: {}",
                        st.kind
                    );
                    assert!(!st.text.is_empty(), "step text must be non-empty");
                    assert!(!st.template.is_empty(), "step template must be non-empty");
                    assert!(
                        st.source_file.is_some() && st.source_line.is_some(),
                        "active step `{}` in `{}` must have source provenance",
                        st.text,
                        sc.id
                    );
                    if st.template != st.text && st.template.contains('{') {
                        parameterized_template_hits += 1;
                    }
                }
            }
        }

        assert!(
            parameterized_template_hits >= 500,
            "expected hundreds of parameterized steps resolving to typed `{{...}}` Rust templates, got {parameterized_template_hits}"
        );
    }

    #[test]
    fn catalog_export_is_byte_for_byte_deterministic() {
        let registry = build_default_registry();
        let export_a = export_scenario_catalog(ALL_SCENARIOS, &registry);
        let export_b = export_scenario_catalog(ALL_SCENARIOS, &registry);

        let Ok(json_a) = serde_json::to_string_pretty(&export_a) else {
            panic!("first serialization failed");
        };
        let Ok(json_b) = serde_json::to_string_pretty(&export_b) else {
            panic!("second serialization failed");
        };
        assert_eq!(json_a, json_b);
    }

    #[test]
    fn catalog_export_falls_back_to_exact_text_for_unbound_ignored_steps() {
        let registry = StepRegistry::new();
        static STEPS: &[StepSpec] = &[StepSpec {
            kind: StepKind::Given,
            text: "an unbound   planned step",
        }];
        static TAGS: &[&str] = &["cam", "@ignore", "cam"];
        let spec = ScenarioSpec {
            id: "cam/planned.feature::Planned behavior",
            file_path: "behavior/cam/planned.feature",
            scenario_line: 17,
            feature_name: "Planned",
            feature_description: "",
            tags: TAGS,
            execution_mode: ExecutionMode::Ignored,
            scenario_name: "Planned behavior",
            outline_name: Some("Planned <x>"),
            example_row: Some(2),
            steps: STEPS,
        };

        let export = export_scenario_catalog(&[spec], &registry);
        assert_eq!(export.schema_version, 2);
        assert_eq!(export.scenarios.len(), 1);
        let sc = &export.scenarios[0];
        assert_eq!(sc.scenario_line, 17);
        assert_eq!(sc.execution_mode, "ignored");
        assert_eq!(sc.tags, vec!["@cam".to_string(), "@ignore".to_string()]);
        assert_eq!(sc.outline_name.as_deref(), Some("Planned <x>"));
        assert_eq!(sc.example_row, Some(2));
        assert_eq!(sc.steps.len(), 1);
        assert_eq!(sc.steps[0].kind, "given");
        assert_eq!(sc.steps[0].text, "an unbound planned step");
        assert_eq!(sc.steps[0].template, "an unbound planned step");
        assert_eq!(sc.steps[0].source_file, None);
        assert_eq!(sc.steps[0].source_line, None);

        let Ok(json_val) = serde_json::to_value(&export) else {
            panic!("CatalogExport should serialize cleanly to serde_json::Value");
        };
        assert_eq!(json_val["scenarios"][0]["scenario_line"], 17);
        assert!(json_val["scenarios"][0]["steps"][0]["source_file"].is_null());
        assert!(json_val["scenarios"][0]["steps"][0]["source_line"].is_null());
    }

    #[test]
    fn catalog_export_live_feature_scenario_lines_match_disk() {
        let root = workspace_root();
        let registry = build_default_registry();
        let export = export_scenario_catalog(ALL_SCENARIOS, &registry);

        assert_eq!(export.schema_version, 2);
        assert_eq!(export.scenarios.len(), ALL_SCENARIOS.len());

        let mut file_cache: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut seen_locations: BTreeSet<(String, usize)> = BTreeSet::new();
        let mut standard_count = 0usize;
        let mut outline_count = 0usize;

        for sc in &export.scenarios {
            let lines = file_cache.entry(sc.file_path.clone()).or_insert_with(|| {
                let abs = root.join(&sc.file_path);
                let Ok(content) = fs::read_to_string(&abs) else {
                    panic!(
                        "failed to read feature file `{}` at `{}`",
                        sc.file_path,
                        abs.display()
                    );
                };
                content.lines().map(str::to_string).collect()
            });

            assert!(
                sc.scenario_line >= 1 && sc.scenario_line <= lines.len(),
                "scenario `{}` has out-of-bounds scenario_line {} (file `{}` has {} lines)",
                sc.id,
                sc.scenario_line,
                sc.file_path,
                lines.len()
            );
            assert!(
                seen_locations.insert((sc.file_path.clone(), sc.scenario_line)),
                "duplicate (file_path, scenario_line) = ({}, {}) for scenario `{}`",
                sc.file_path,
                sc.scenario_line,
                sc.id
            );

            let target = lines[sc.scenario_line - 1].trim_start();
            if sc.outline_name.is_none() {
                standard_count += 1;
                assert!(
                    target.starts_with("Scenario:") || target.starts_with("Example:"),
                    "standard scenario `{}` line {} in `{}` expected `Scenario:`, found `{target}`",
                    sc.id,
                    sc.scenario_line,
                    sc.file_path
                );
            } else {
                outline_count += 1;
                assert!(
                    target.starts_with('|'),
                    "outline scenario `{}` line {} in `{}` expected `|` Examples data row, found `{target}`",
                    sc.id,
                    sc.scenario_line,
                    sc.file_path
                );
                // Confirm at least one preceding `|` header row exists before this data row inside
                // the same Examples block (so scenario_line never points at the header row).
                let mut found_preceding_pipe = false;
                for prev in lines[..sc.scenario_line - 1].iter().rev() {
                    let trimmed = prev.trim_start();
                    if trimmed.is_empty() || trimmed.starts_with('#') {
                        continue;
                    }
                    if trimmed.starts_with('|') {
                        found_preceding_pipe = true;
                    }
                    break;
                }
                assert!(
                    found_preceding_pipe,
                    "outline scenario `{}` line {} in `{}` appears to point to an Examples header row instead of a data row: `{target}`",
                    sc.id, sc.scenario_line, sc.file_path
                );
            }
        }

        assert!(standard_count > 0, "expected standard Scenario: entries");
        assert!(
            outline_count > 0,
            "expected expanded Scenario Outline: rows"
        );
    }

    #[test]
    fn catalog_export_live_rust_step_sources_resolve_to_registration_sites() {
        let root = workspace_root();
        let registry = build_default_registry();
        let export = export_scenario_catalog(ALL_SCENARIOS, &registry);

        let mut file_cache: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut checked_steps = 0usize;
        let mut unique_source_files: BTreeSet<String> = BTreeSet::new();

        for sc in &export.scenarios {
            if sc.execution_mode != "active" {
                continue;
            }
            for step in &sc.steps {
                let Some(src_file) = step.source_file.as_deref() else {
                    panic!(
                        "active step `{} {}` in `{}` is missing source_file",
                        step.kind, step.text, sc.id
                    );
                };
                let Some(src_line) = step.source_line else {
                    panic!(
                        "active step `{} {}` in `{}` is missing source_line",
                        step.kind, step.text, sc.id
                    );
                };

                assert!(
                    src_file.starts_with("crates/chip-bdd/src/"),
                    "step `{} {}` has non-normalized source_file `{src_file}`",
                    step.kind,
                    step.text
                );
                assert!(
                    !src_file.contains('\\') && !src_file.contains(".."),
                    "step `{} {}` source_file `{src_file}` contains disallowed path characters",
                    step.kind,
                    step.text
                );
                assert_ne!(
                    src_file, "crates/chip-bdd/src/registry.rs",
                    "#[track_caller] stopped inside registry.rs for step `{} {}` (line {src_line})",
                    step.kind, step.text
                );

                let lines = file_cache.entry(src_file.to_string()).or_insert_with(|| {
                    let abs = root.join(src_file);
                    let Ok(content) = fs::read_to_string(&abs) else {
                        panic!(
                            "failed to read Rust step source `{src_file}` at `{}`",
                            abs.display()
                        );
                    };
                    content.lines().map(str::to_string).collect()
                });

                let line_idx = src_line as usize;
                assert!(
                    line_idx >= 1 && line_idx <= lines.len(),
                    "step `{} {}` source_line {src_line} out of bounds for `{src_file}` ({} lines)",
                    step.kind,
                    step.text,
                    lines.len()
                );

                // Inspect the exact target line (plus 1-line neighborhood for multiline method
                // chains) to confirm #[track_caller] points directly at a StepRegistry call site.
                let start = line_idx.saturating_sub(2);
                let end = (line_idx + 1).min(lines.len());
                let snippet = lines[start..end].join("\n");
                let is_reg_call = [
                    ".given(",
                    ".when(",
                    ".then(",
                    ".given_template(",
                    ".when_template(",
                    ".then_template(",
                    ".given_param",
                    ".when_param",
                    ".then_param",
                    ".register(",
                    ".register_template(",
                    ".register_param_step",
                    ".register_builtin_var_steps(",
                ]
                .iter()
                .any(|needle| snippet.contains(needle));
                assert!(
                    is_reg_call,
                    "step `{} {}` resolved to `{src_file}:{src_line}` which does not look like a StepRegistry registration call:\n{snippet}",
                    step.kind, step.text
                );

                unique_source_files.insert(src_file.to_string());
                checked_steps += 1;
            }
        }

        assert!(
            checked_steps >= 5_000,
            "expected thousands of active steps validated, checked {checked_steps}"
        );
        assert!(
            unique_source_files.len() >= 20,
            "expected steps distributed across many Rust step modules, found {}",
            unique_source_files.len()
        );
    }

    #[test]
    fn normalize_step_source_file_handles_unix_windows_and_worktree_paths() {
        assert_eq!(
            normalize_step_source_file("crates/chip-bdd/src/steps/foo.rs"),
            "crates/chip-bdd/src/steps/foo.rs"
        );
        assert_eq!(
            normalize_step_source_file("./crates/chip-bdd/src/steps/foo.rs"),
            "crates/chip-bdd/src/steps/foo.rs"
        );
        assert_eq!(
            normalize_step_source_file(r"crates\chip-bdd\src\steps\foo.rs"),
            "crates/chip-bdd/src/steps/foo.rs"
        );
        assert_eq!(
            normalize_step_source_file("/tmp/ChipCutter-wt-p51-m1/crates/chip-bdd/src/vars.rs"),
            "crates/chip-bdd/src/vars.rs"
        );
        assert_eq!(
            normalize_step_source_file(r"C:\repo\crates\chip-bdd\src\steps\bar.rs"),
            "crates/chip-bdd/src/steps/bar.rs"
        );
    }
}
