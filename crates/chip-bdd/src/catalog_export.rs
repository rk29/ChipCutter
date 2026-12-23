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
pub const CATALOG_EXPORT_SCHEMA_VERSION: u32 = 1;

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
}

/// Canonical JSON record for a single compiled BDD scenario (or expanded outline row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CatalogScenarioRecord {
    /// Stable deterministic scenario identifier (`ScenarioSpec::id`).
    pub id: String,
    /// Repository-relative `.feature` file path (e.g., `"behavior/cam/facing.feature"`).
    pub file_path: String,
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
    /// Monotonic catalog JSON schema version (`1`).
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
            let template = match registry.resolve(step.kind, &norm_text) {
                Ok(resolved) => resolved.canonical.to_string(),
                Err(_) => norm_text.clone(),
            };
            steps.push(CatalogStepRecord {
                kind: step_kind_lowercase(step.kind),
                text: norm_text,
                template,
            });
        }

        exported.push(CatalogScenarioRecord {
            id: spec.id.to_string(),
            file_path: spec.file_path.to_string(),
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
    use super::*;
    use crate::{build_default_registry, catalog::ALL_SCENARIOS, registry::StepSpec};

    #[test]
    fn catalog_export_matches_all_scenarios_and_resolves_typed_templates() {
        let registry = build_default_registry();
        let export = export_scenario_catalog(ALL_SCENARIOS, &registry);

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
            Some(u64::from(CATALOG_EXPORT_SCHEMA_VERSION))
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
        assert_eq!(export.schema_version, CATALOG_EXPORT_SCHEMA_VERSION);
        assert_eq!(export.scenarios.len(), 1);
        let sc = &export.scenarios[0];
        assert_eq!(sc.execution_mode, "ignored");
        assert_eq!(sc.tags, vec!["@cam".to_string(), "@ignore".to_string()]);
        assert_eq!(sc.outline_name.as_deref(), Some("Planned <x>"));
        assert_eq!(sc.example_row, Some(2));
        assert_eq!(sc.steps.len(), 1);
        assert_eq!(sc.steps[0].kind, "given");
        assert_eq!(sc.steps[0].text, "an unbound planned step");
        assert_eq!(sc.steps[0].template, "an unbound planned step");
    }
}
