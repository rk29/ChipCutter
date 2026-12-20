//! Compile-time generated native `#[test]` BDD scenarios + behavior-testing mechanical meta-audits.

use std::{collections::BTreeSet, fs, path::Path};

include!(concat!(env!("OUT_DIR"), "/generated_scenarios.rs"));

#[test]
fn all_discovered_feature_steps_are_bound() {
    assert!(
        ALL_SCENARIOS.len() >= 10,
        "expected at least 10 discovered BDD scenarios, found {}",
        ALL_SCENARIOS.len()
    );
    let registry = chip_bdd::build_default_registry();
    if let Err(errors) = registry.validate_templates() {
        panic!(
            "Invalid or ambiguous parameterized step templates detected ({}):\n  - {}",
            errors.len(),
            errors.join("\n  - ")
        );
    }
    if let Err(errors) = registry.audit_scenarios(ALL_SCENARIOS) {
        panic!(
            "Unbound or ambiguous Gherkin steps detected ({}):\n  - {}",
            errors.len(),
            errors.join("\n  - ")
        );
    }
    let unused = registry.unused_bindings(ALL_SCENARIOS);
    if !unused.is_empty() {
        panic!(
            "Orphaned/unused step bindings detected in StepRegistry ({}):\n  - {}",
            unused.len(),
            unused.join("\n  - ")
        );
    }
    let unused_variants = registry.unused_enum_variants(ALL_SCENARIOS);
    if !unused_variants.is_empty() {
        panic!(
            "Unused StepParam enum variants detected in StepRegistry ({}):\n  - {}",
            unused_variants.len(),
            unused_variants.join("\n  - ")
        );
    }
}

#[test]
fn all_feature_personas_are_defined() {
    let personas_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../behavior/personas");
    let entries = match fs::read_dir(&personas_dir) {
        Ok(rd) => rd,
        Err(e) => panic!(
            "failed to read personas directory '{}': {e}",
            personas_dir.display()
        ),
    };

    let mut defined_personas: BTreeSet<String> = BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) != Some("md") {
            continue;
        }
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                if let Some(rest) = line.trim().strip_prefix("# Persona:") {
                    let name = rest.trim().to_ascii_lowercase();
                    if !name.is_empty() {
                        defined_personas.insert(name);
                    }
                    break;
                }
            }
        }
    }

    assert!(
        !defined_personas.is_empty(),
        "no personas discovered in '{}'",
        personas_dir.display()
    );

    let mut violations = Vec::new();
    for sc in ALL_SCENARIOS {
        let persona_opt = extract_persona_from_description(sc.feature_description);
        match persona_opt {
            Some(persona) => {
                if !defined_personas.contains(&persona.to_ascii_lowercase()) {
                    violations.push(format!(
                        "{} (Feature '{}'): references undefined persona '{persona}' (defined: {:?})",
                        sc.file_path, sc.feature_name, defined_personas
                    ));
                }
            }
            None => {
                violations.push(format!(
                    "{} (Feature '{}'): missing `As a <Persona>` / `As an <Persona>` header line",
                    sc.file_path, sc.feature_name
                ));
            }
        }
    }

    if !violations.is_empty() {
        panic!(
            "Persona vocabulary audit failed:\n  - {}",
            violations.join("\n  - ")
        );
    }
}

fn extract_persona_from_description(description: &str) -> Option<&str> {
    for line in description.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("As an ") {
            let p = rest.trim();
            if !p.is_empty() {
                return Some(p);
            }
        }
        if let Some(rest) = trimmed.strip_prefix("As a ") {
            let p = rest.trim();
            if !p.is_empty() {
                return Some(p);
            }
        }
    }
    None
}

#[test]
fn no_runner_mechanic_tags_in_feature_files() {
    // Only `@ignore` and `@disabled` are permitted formal lifecycle status tags (per `behavior/RULES.md` & `specs/12-behavior-testing.md`).
    // Ad-hoc CI/runner tags remain strictly forbidden.
    const FORBIDDEN_EXACT: &[&str] = &[
        "skip", "ignored", "ci", "slow", "fast", "flaky", "seed", "wip", "todo", "manual", "only",
        "focus", "gpu", "cpu", "headless", "timeout",
    ];
    const FORBIDDEN_PREFIXES: &[&str] = &["skip_", "ignore_", "ci_", "seed_", "seed=", "timeout_"];

    let mut violations = Vec::new();
    for sc in ALL_SCENARIOS {
        match sc.execution_mode_from_tags() {
            Ok(resolved) => {
                if resolved != sc.execution_mode {
                    violations.push(format!(
                        "{} (Scenario '{}'): codegen execution_mode {:?} disagrees with tags {:?}",
                        sc.file_path, sc.scenario_name, sc.execution_mode, resolved
                    ));
                }
            }
            Err(err) => {
                violations.push(format!(
                    "{} (Scenario '{}'): {err}",
                    sc.file_path, sc.scenario_name
                ));
            }
        }
        for &raw_tag in sc.tags {
            let tag = raw_tag.trim().trim_start_matches('@').to_ascii_lowercase();
            let bad_exact = FORBIDDEN_EXACT.contains(&tag.as_str());
            let bad_prefix = FORBIDDEN_PREFIXES.iter().any(|p| tag.starts_with(p));
            if bad_exact || bad_prefix {
                violations.push(format!(
                    "{} (Scenario '{}'): forbidden runner-mechanic tag '@{tag}'",
                    sc.file_path, sc.scenario_name
                ));
            }
        }
    }

    if !violations.is_empty() {
        panic!(
            "Lifecycle & runner-tag audit failed (runner mechanics or mutually exclusive lifecycle tags in .feature files):\n  - {}",
            violations.join("\n  - ")
        );
    }
}

#[test]
fn no_ambiguous_adjacent_contextual_ops() {
    if let Err(violations) = chip_bdd::audit_no_ambiguous_adjacent_contextual_ops(ALL_SCENARIOS) {
        panic!(
            "Ambiguous adjacent contextual operation steps detected ({}):\n  - {}",
            violations.len(),
            violations.join("\n  - ")
        );
    }
}
