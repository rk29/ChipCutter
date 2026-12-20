//! Gherkin behavioral clarity & variable-declaration static guards (per `behavior/RULES.md`).
//!
//! Every allowlist below is partitioned cleanly by Wave 2 domain owner (`p48-m2`–`p48-m5`) and
//! enforces BOTH zero new violations AND zero stale/unused entries so allowlists strictly shrink
//! to `0` by `p48-m6`.

use std::collections::{BTreeMap, BTreeSet};

use chip_bdd::{StepKind, catalog::ALL_SCENARIOS, extract_var_references, parse_var_decl_step};

const VAGUE_THEN_PHRASES: &[&str] = &[
    "cleanly",
    "accurately",
    "properly",
    "reliably",
    "valid results",
    "all pass",
    "with undo",
    "undo-restores",
    "validation-error",
    "with an actionable error",
    "with a clear error",
];

const POS_NEG_THEN_PHRASES: &[&str] = &[
    "while rejecting",
    "and rejects",
    "unless forced while",
    "while protecting",
    "rejects invalid",
];

fn contains_bounded_phrase(haystack_lower: &str, needle: &str) -> bool {
    let bytes = haystack_lower.as_bytes();
    let nlen = needle.len();
    let mut start = 0usize;
    while let Some(rel) = haystack_lower[start..].find(needle) {
        let idx = start + rel;
        let before_ok = idx == 0 || !bytes[idx - 1].is_ascii_alphanumeric();
        let after = idx + nlen;
        let after_ok = after == bytes.len() || !bytes[after].is_ascii_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = idx + 1;
    }
    false
}

fn is_undo_or_redo_text(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    contains_bounded_phrase(&low, "undo") || contains_bounded_phrase(&low, "redo")
}

fn assert_scenario_allowlist(
    guard_name: &str,
    offending: &BTreeMap<&'static str, String>,
    allowlist: &[(&str, &str)],
) {
    let mut allowed: BTreeMap<&str, &str> = BTreeMap::new();
    let mut duplicate_entries = Vec::new();
    for &(sc_id, owner) in allowlist {
        if allowed.insert(sc_id, owner).is_some() {
            duplicate_entries.push(sc_id.to_string());
        }
    }
    assert!(
        duplicate_entries.is_empty(),
        "Guard `{guard_name}` has duplicate allowlist entries: {duplicate_entries:?}"
    );

    let mut new_violations = Vec::new();
    for (&sc_id, detail) in offending {
        if !allowed.contains_key(sc_id) {
            new_violations.push(format!("{sc_id} — {detail}"));
        }
    }

    let mut stale_entries = Vec::new();
    for &(sc_id, owner) in allowlist {
        if !offending.contains_key(sc_id) {
            stale_entries.push(format!("{sc_id} (owner: {owner})"));
        }
    }

    assert!(
        new_violations.is_empty() && stale_entries.is_empty(),
        "Honesty guard `{guard_name}` failed:\n  NEW violations ({}):\n    - {}\n  STALE allowlist entries to remove ({}):\n    - {}",
        new_violations.len(),
        if new_violations.is_empty() {
            "(none)".to_string()
        } else {
            new_violations.join("\n    - ")
        },
        stale_entries.len(),
        if stale_entries.is_empty() {
            "(none)".to_string()
        } else {
            stale_entries.join("\n    - ")
        },
    );
}

const OSCILLATION_ALLOWLIST: &[(&str, &str)] = &[];

#[test]
fn no_when_then_oscillation() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut seen_when = false;
        let mut seen_then = false;
        let mut bad_transition: Option<&'static str> = None;
        for step in sc.steps {
            match step.kind {
                StepKind::Given => {
                    if seen_then {
                        bad_transition = Some("Then -> Given");
                    } else if seen_when {
                        bad_transition = Some("When -> Given");
                    }
                }
                StepKind::When => {
                    if seen_then {
                        bad_transition = Some("Then -> When");
                    }
                    seen_when = true;
                }
                StepKind::Then => {
                    seen_then = true;
                }
            }
        }
        if let Some(tr) = bad_transition {
            offending.insert(sc.id, format!("non-monotonic phase transition ({tr})"));
        } else if !seen_when || !seen_then {
            offending.insert(
                sc.id,
                format!("missing required phase (has_when={seen_when}, has_then={seen_then})"),
            );
        }
    }
    assert_scenario_allowlist(
        "no_when_then_oscillation",
        &offending,
        OSCILLATION_ALLOWLIST,
    );
}

const VAGUE_THEN_ALLOWLIST: &[(&str, &str)] = &[];

#[test]
fn no_vague_then_phrasing() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut hits = Vec::new();
        for step in sc.steps {
            if step.kind != StepKind::Then {
                continue;
            }
            let low = step.text.to_ascii_lowercase();
            for &phrase in VAGUE_THEN_PHRASES {
                if contains_bounded_phrase(&low, phrase) {
                    hits.push(format!("`{phrase}` in `Then {}`", step.text));
                    break;
                }
            }
        }
        if !hits.is_empty() {
            offending.insert(sc.id, hits.join("; "));
        }
    }
    assert_scenario_allowlist("no_vague_then_phrasing", &offending, VAGUE_THEN_ALLOWLIST);
}

const POS_NEG_BUNDLING_ALLOWLIST: &[(&str, &str)] = &[];

#[test]
fn no_positive_negative_bundling() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let mut hits = Vec::new();
        for step in sc.steps {
            if step.kind != StepKind::Then {
                continue;
            }
            let low = step.text.to_ascii_lowercase();
            for &phrase in POS_NEG_THEN_PHRASES {
                if contains_bounded_phrase(&low, phrase) {
                    hits.push(format!("`{phrase}` in `Then {}`", step.text));
                    break;
                }
            }
        }
        if !hits.is_empty() {
            offending.insert(sc.id, hits.join("; "));
        }
    }
    assert_scenario_allowlist(
        "no_positive_negative_bundling",
        &offending,
        POS_NEG_BUNDLING_ALLOWLIST,
    );
}

const SIDE_EFFECT_UNDO_ALLOWLIST: &[(&str, &str)] = &[];

#[test]
fn no_side_effect_undo_bundling() {
    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let given_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::Given)
            .map(|s| s.text)
            .collect();
        let when_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::When)
            .map(|s| s.text)
            .collect();
        let then_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::Then)
            .map(|s| s.text)
            .collect();

        let when_has_undo = when_steps.iter().any(|t| is_undo_or_redo_text(t));
        let then_has_undo = then_steps.iter().any(|t| is_undo_or_redo_text(t));
        if !when_has_undo && !then_has_undo {
            continue;
        }

        let all_when_undo = !when_steps.is_empty()
            && when_steps.iter().all(|t| is_undo_or_redo_text(t))
            && when_steps.len() <= 2;
        let given_has_undo = given_steps.iter().any(|t| is_undo_or_redo_text(t));
        let all_then_undo =
            !then_steps.is_empty() && then_steps.iter().all(|t| is_undo_or_redo_text(t));
        let is_clean_redo_clear =
            !when_has_undo && when_steps.len() == 1 && given_has_undo && all_then_undo;

        if !all_when_undo && !is_clean_redo_clear {
            offending.insert(
                sc.id,
                format!(
                    "undo/redo bundled outside a standalone Undo/Redo scenario (when_count={}, when_has_undo={when_has_undo}, then_has_undo={then_has_undo})",
                    when_steps.len()
                ),
            );
        }
    }
    assert_scenario_allowlist(
        "no_side_effect_undo_bundling",
        &offending,
        SIDE_EFFECT_UNDO_ALLOWLIST,
    );
}

const WHEN_COMPLEXITY_ALLOWLIST: &[(&str, &str)] = &[];

#[test]
fn when_complexity_ceiling() {
    const MAX_WHEN_STEPS: usize = 2;
    const MAX_WHEN_WORDS: usize = 22;
    const MAX_WHEN_COMMAS: usize = 2;

    let mut offending: BTreeMap<&'static str, String> = BTreeMap::new();
    for sc in ALL_SCENARIOS {
        let when_steps: Vec<&str> = sc
            .steps
            .iter()
            .filter(|s| s.kind == StepKind::When)
            .map(|s| s.text)
            .collect();
        let mut reasons = Vec::new();
        if when_steps.len() > MAX_WHEN_STEPS {
            reasons.push(format!(
                "when_count={} (> {MAX_WHEN_STEPS})",
                when_steps.len()
            ));
        }
        for step in when_steps {
            let words = step.split_whitespace().count();
            let commas = step.matches(',').count();
            if words > MAX_WHEN_WORDS {
                reasons.push(format!(
                    "words={words} (> {MAX_WHEN_WORDS}) in `When {step}`"
                ));
            }
            if commas > MAX_WHEN_COMMAS {
                reasons.push(format!(
                    "commas={commas} (> {MAX_WHEN_COMMAS}) in `When {step}`"
                ));
            }
        }
        if !reasons.is_empty() {
            offending.insert(sc.id, reasons.join("; "));
        }
    }
    assert_scenario_allowlist(
        "when_complexity_ceiling",
        &offending,
        WHEN_COMPLEXITY_ALLOWLIST,
    );
}

#[test]
fn all_scenario_variables_declared() {
    // Zero allowlist entries from Day 1: every `$<name>` / `$(<expr>)` token in any step MUST
    // be declared by an earlier `Given a variable "<name>" ...` step in the same scenario, with
    // zero duplicate declarations and valid arithmetic syntax.
    let mut violations = Vec::new();
    for sc in ALL_SCENARIOS {
        let mut declared: BTreeSet<String> = BTreeSet::new();
        for (idx, step) in sc.steps.iter().enumerate() {
            if step.kind == StepKind::Given
                && let Some(decl) = parse_var_decl_step(step.text)
            {
                let name = decl.name().to_string();
                if !declared.insert(name.clone()) {
                    violations.push(format!(
                        "{} step #{}: duplicate declaration of variable `${name}`",
                        sc.id,
                        idx + 1
                    ));
                }
                continue;
            }
            match extract_var_references(step.text) {
                Ok(refs) => {
                    for var_name in refs {
                        if !declared.contains(&var_name) {
                            violations.push(format!(
                                "{} step #{} (`{} {}`): undeclared variable `${var_name}`",
                                sc.id,
                                idx + 1,
                                step.kind,
                                step.text
                            ));
                        }
                    }
                }
                Err(err) => {
                    violations.push(format!(
                        "{} step #{} (`{} {}`): invalid variable expression: {err}",
                        sc.id,
                        idx + 1,
                        step.kind,
                        step.text
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "Scenario variable declaration audit failed ({}):\n  - {}",
        violations.len(),
        violations.join("\n  - ")
    );
}
