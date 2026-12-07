//! Decoupled synchronous step registry (`StepRegistry`, Rules 4 & 5).
//!
//! Maps `(StepKind, canonical_text | alias)` to pure synchronous Rust handlers
//! `fn(&mut BddWorld) -> Result<(), StepError>`, detecting missing or ambiguous bindings.

use std::fmt;

use thiserror::Error;

use crate::{driver::DriverKind, world::BddWorld};

/// Fundamental Gherkin step kind (`And`/`But` inherit the preceding kind at parse time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StepKind {
    Given,
    When,
    Then,
}

impl fmt::Display for StepKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Given => f.write_str("Given"),
            Self::When => f.write_str("When"),
            Self::Then => f.write_str("Then"),
        }
    }
}

/// Static metadata for a single step discovered from a `.feature` file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepSpec {
    pub kind: StepKind,
    pub text: &'static str,
}

/// Lifecycle execution mode for a discovered BDD scenario (`specs/12-behavior-testing.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutionMode {
    /// Default mode: runs during `cargo test` and fails the build on any step failure.
    Active,
    /// `@ignore` tag: runs every step normally during `cargo test`, logs `[BDD IGNORED]` on
    /// failure without failing the build, and logs `[BDD IGNORED -> NOW PASSING]` if it passes.
    Ignored,
    /// `@disabled` tag: emitted with Rust's `#[ignore]` so `cargo test` skips it unless invoked
    /// with `--ignored`.
    Disabled,
}

/// Resolves [`ExecutionMode`] from a slice of Gherkin tags, rejecting scenarios that carry both
/// `@ignore` and `@disabled` simultaneously.
pub fn resolve_execution_mode(tags: &[&str]) -> Result<ExecutionMode, String> {
    let mut has_ignore = false;
    let mut has_disabled = false;
    for &raw_tag in tags {
        let norm = raw_tag.trim().trim_start_matches('@').to_ascii_lowercase();
        if norm == "ignore" {
            has_ignore = true;
        } else if norm == "disabled" {
            has_disabled = true;
        }
    }
    if has_ignore && has_disabled {
        return Err(
            "scenario cannot carry both `@ignore` and `@disabled` tags simultaneously".to_string(),
        );
    }
    if has_disabled {
        Ok(ExecutionMode::Disabled)
    } else if has_ignore {
        Ok(ExecutionMode::Ignored)
    } else {
        Ok(ExecutionMode::Active)
    }
}

/// Static metadata for a single scenario discovered from a `.feature` file.
#[derive(Debug, Clone, Copy)]
pub struct ScenarioSpec {
    pub id: &'static str,
    pub file_path: &'static str,
    pub feature_name: &'static str,
    pub feature_description: &'static str,
    pub tags: &'static [&'static str],
    pub execution_mode: ExecutionMode,
    pub scenario_name: &'static str,
    pub steps: &'static [StepSpec],
}

impl ScenarioSpec {
    /// Derives and validates [`ExecutionMode`] directly from `self.tags`.
    pub fn execution_mode_from_tags(&self) -> Result<ExecutionMode, String> {
        resolve_execution_mode(self.tags)
    }
}

/// Error returned by step resolution, setup/action execution, or verification assertions.
#[derive(Debug, Error)]
pub enum StepError {
    #[error("no step handler bound for `{kind} {text}`")]
    MissingBinding { kind: StepKind, text: String },

    #[error("ambiguous step binding for `{kind} {text}`: matched {matched_canonicals:?}")]
    AmbiguousBinding {
        kind: StepKind,
        text: String,
        matched_canonicals: Vec<&'static str>,
    },

    #[error("missing required scenario state: {0}")]
    MissingState(String),

    #[error("setup/action failed: {0}")]
    Execution(String),

    #[error("assertion failed: {0}")]
    Assertion(String),

    #[error("action `{action}` is not yet supported by driver `{driver}`")]
    UnsupportedByDriver { driver: DriverKind, action: String },

    #[error("action `{action}` is not applicable to driver `{driver}`")]
    NotApplicableToDriver { driver: DriverKind, action: String },
}

/// Pure synchronous BDD step handler function pointer.
pub type StepHandler = fn(&mut BddWorld) -> Result<(), StepError>;

struct StepEntry {
    kind: StepKind,
    canonical: &'static str,
    aliases: &'static [&'static str],
    handler: StepHandler,
}

impl StepEntry {
    fn matches(&self, kind: StepKind, text: &str) -> bool {
        if self.kind != kind {
            return false;
        }
        let norm = text.trim();
        self.canonical == norm || self.aliases.contains(&norm)
    }
}

/// Registry mapping canonical Gherkin step strings (and optional aliases) to Rust handlers.
#[derive(Default)]
pub struct StepRegistry {
    entries: Vec<StepEntry>,
}

impl StepRegistry {
    /// Creates an empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a handler for `(kind, canonical)` with optional `aliases`.
    pub fn register(
        &mut self,
        kind: StepKind,
        canonical: &'static str,
        aliases: &'static [&'static str],
        handler: StepHandler,
    ) {
        self.entries.push(StepEntry {
            kind,
            canonical,
            aliases,
            handler,
        });
    }

    /// Convenience registration for a `Given` step without aliases.
    pub fn given(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::Given, canonical, &[], handler);
    }

    /// Convenience registration for a `When` step without aliases.
    pub fn when(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::When, canonical, &[], handler);
    }

    /// Convenience registration for a `Then` step without aliases.
    pub fn then(&mut self, canonical: &'static str, handler: StepHandler) {
        self.register(StepKind::Then, canonical, &[], handler);
    }

    /// Resolves `(kind, text)` to a unique handler, returning `MissingBinding` or `AmbiguousBinding`.
    pub fn resolve(&self, kind: StepKind, text: &str) -> Result<StepHandler, StepError> {
        let mut matched_handlers: Vec<(&'static str, StepHandler)> = Vec::new();
        for entry in &self.entries {
            if entry.matches(kind, text) {
                matched_handlers.push((entry.canonical, entry.handler));
            }
        }
        match matched_handlers.as_slice() {
            [] => Err(StepError::MissingBinding {
                kind,
                text: text.trim().to_string(),
            }),
            [(_, handler)] => Ok(*handler),
            many => Err(StepError::AmbiguousBinding {
                kind,
                text: text.trim().to_string(),
                matched_canonicals: many.iter().map(|(c, _)| *c).collect(),
            }),
        }
    }

    /// Returns total number of registered canonical step entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no steps are registered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Verifies that every step across every discovered [`ScenarioSpec`] resolves unambiguously.
    ///
    /// - For [`ExecutionMode::Active`] scenarios, both [`StepError::MissingBinding`] and
    ///   [`StepError::AmbiguousBinding`] are reported as errors.
    /// - For [`ExecutionMode::Ignored`] and [`ExecutionMode::Disabled`] scenarios,
    ///   [`StepError::AmbiguousBinding`] is still rejected, while [`StepError::MissingBinding`] is
    ///   allowed so newly planned `@ignore` scenarios can be committed before their Rust step
    ///   bindings exist.
    pub fn audit_scenarios(&self, scenarios: &[ScenarioSpec]) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        for sc in scenarios {
            let mode = match sc.execution_mode_from_tags() {
                Ok(m) => m,
                Err(msg) => {
                    errors.push(format!("[{} :: {}] {msg}", sc.file_path, sc.scenario_name));
                    continue;
                }
            };
            for step in sc.steps {
                match self.resolve(step.kind, step.text) {
                    Ok(_) => {}
                    Err(StepError::MissingBinding { .. })
                        if matches!(mode, ExecutionMode::Ignored | ExecutionMode::Disabled) => {}
                    Err(err) => {
                        errors.push(format!("[{} :: {}] {err}", sc.file_path, sc.scenario_name));
                    }
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Returns every registered `(StepKind, canonical)` entry that is never matched by any step
    /// across `scenarios`. Used to mechanically prevent dead/orphaned step handlers.
    #[must_use]
    pub fn unused_bindings(&self, scenarios: &[ScenarioSpec]) -> Vec<String> {
        self.entries
            .iter()
            .filter(|entry| {
                !scenarios.iter().any(|sc| {
                    sc.steps
                        .iter()
                        .any(|step| entry.matches(step.kind, step.text))
                })
            })
            .map(|entry| format!("{} {}", entry.kind, entry.canonical))
            .collect()
    }
}
