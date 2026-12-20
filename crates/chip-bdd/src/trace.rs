//! Structured execution value logging (`ExecutionValueLog`) for BDD scenario traceability and
//! direct manual GUI/CLI reproduction.
//!
//! Records every assigned scenario variable (with its range), every concrete interpolated step
//! text, any cached prefix restoration origin, and key produced/observed values recorded by
//! `When`/`Then` steps. Unconditionally rendered inside `ScenarioFailure` alongside
//! `CHIP_BDD_SEED`, and optionally emitted for passing runs via `CHIP_BDD_TRACE=1`,
//! `bdd-report --trace`, or `bdd-report --trace-json <path>`.

use std::fmt::Write as _;

use serde::Serialize;

use crate::registry::StepKind;

/// Returns `true` when live per-scenario execution value tracing is enabled via `CHIP_BDD_TRACE`.
#[must_use]
pub fn configured_trace_enabled() -> bool {
    std::env::var("CHIP_BDD_TRACE").ok().is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Single structured entry in a scenario's [`ExecutionValueLog`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ValueLogEntry {
    /// Indicates scenario state (including variables) was restored from a shared prefix snapshot.
    CacheRestored {
        prefix_steps: usize,
        snapshot_key: String,
    },
    /// Records a deterministic randomized scenario variable assignment.
    VarAssigned {
        name: String,
        value: String,
        range: String,
    },
    /// Records the exact concrete step text resolved and dispatched at `step_idx` (0-based).
    StepResolved {
        step_idx: usize,
        step_kind: String,
        raw_text: String,
        resolved_text: String,
    },
    /// Records a key user-observable value produced or checked during a `When`/`Then` step.
    Observed {
        step_idx: usize,
        label: String,
        value: String,
    },
}

/// Ordered execution value log attached to [`crate::world::BddWorld`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ExecutionValueLog {
    entries: Vec<ValueLogEntry>,
    #[serde(skip)]
    current_step_idx: usize,
}

impl ExecutionValueLog {
    /// Creates an empty execution value log.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates the active 0-based step index associated with subsequent observations.
    pub fn set_current_step(&mut self, step_idx: usize) {
        self.current_step_idx = step_idx;
    }

    /// Records that a shared `Given` prefix was restored from a cached snapshot.
    pub fn record_cache_restored(&mut self, prefix_steps: usize, snapshot_key: impl Into<String>) {
        self.entries.push(ValueLogEntry::CacheRestored {
            prefix_steps,
            snapshot_key: snapshot_key.into(),
        });
    }

    /// Records a scenario variable assignment (`name = value range`).
    pub fn record_var_assigned(
        &mut self,
        name: impl Into<String>,
        value: impl Into<String>,
        range: impl Into<String>,
    ) {
        self.entries.push(ValueLogEntry::VarAssigned {
            name: name.into(),
            value: value.into(),
            range: range.into(),
        });
    }

    /// Records a resolved concrete step dispatched at `step_idx` (0-based).
    pub fn record_step_resolved(
        &mut self,
        step_idx: usize,
        kind: StepKind,
        raw_text: impl Into<String>,
        resolved_text: impl Into<String>,
    ) {
        self.current_step_idx = step_idx;
        self.entries.push(ValueLogEntry::StepResolved {
            step_idx,
            step_kind: kind.as_str().to_string(),
            raw_text: raw_text.into(),
            resolved_text: resolved_text.into(),
        });
    }

    /// Records a key produced or measured value during the active step.
    pub fn record_observation(&mut self, label: impl Into<String>, value: impl Into<String>) {
        self.entries.push(ValueLogEntry::Observed {
            step_idx: self.current_step_idx,
            label: label.into(),
            value: value.into(),
        });
    }

    /// Returns all recorded entries in chronological execution order.
    #[must_use]
    pub fn entries(&self) -> &[ValueLogEntry] {
        &self.entries
    }

    /// Returns `true` if no entries have been logged yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Formats a human-readable indented block suitable for `ScenarioFailure`, `--trace`, and
    /// manual GUI/CLI reproduction.
    #[must_use]
    pub fn format_block(&self) -> String {
        if self.entries.is_empty() {
            return "    (no execution value log entries recorded)\n".to_string();
        }
        let mut out = String::new();
        for entry in &self.entries {
            match entry {
                ValueLogEntry::CacheRestored {
                    prefix_steps,
                    snapshot_key,
                } => {
                    let _ = writeln!(
                        out,
                        "    [cache] restored prefix ({prefix_steps} steps, key={snapshot_key})"
                    );
                }
                ValueLogEntry::VarAssigned { name, value, range } => {
                    let _ = writeln!(out, "    [var]   ${name} = {value} {range}");
                }
                ValueLogEntry::StepResolved {
                    step_idx,
                    step_kind,
                    raw_text,
                    resolved_text,
                } => {
                    if raw_text == resolved_text {
                        let _ = writeln!(
                            out,
                            "    [step #{}] {step_kind} {resolved_text}",
                            step_idx + 1
                        );
                    } else {
                        let _ = writeln!(
                            out,
                            "    [step #{}] {step_kind} {resolved_text}  (template: {raw_text})",
                            step_idx + 1
                        );
                    }
                }
                ValueLogEntry::Observed {
                    step_idx,
                    label,
                    value,
                } => {
                    let _ = writeln!(out, "    [obs  #{}] {label} = {value}", step_idx + 1);
                }
            }
        }
        out
    }
}

/// Complete serialized trace record for a single scenario execution under `--trace` / `--trace-json`.
#[derive(Debug, Clone, Serialize)]
pub struct ScenarioTraceRecord {
    pub driver: String,
    pub scenario_id: String,
    pub file_path: String,
    pub scenario_name: String,
    pub outline_name: Option<String>,
    pub example_row: Option<usize>,
    pub base_seed: u64,
    pub iteration: usize,
    pub scenario_seed: u64,
    pub outcome: String,
    pub entries: Vec<ValueLogEntry>,
}

impl ScenarioTraceRecord {
    /// Formats a clean terminal trace section for `bdd-report --trace` and `CHIP_BDD_TRACE=1`.
    #[must_use]
    pub fn format_terminal(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "[TRACE] [{}] {} :: {} ({}) | CHIP_BDD_SEED={} iter={} scenario_seed={}",
            self.driver,
            self.file_path,
            self.scenario_name,
            self.outcome,
            self.base_seed,
            self.iteration,
            self.scenario_seed
        );
        let log = ExecutionValueLog {
            entries: self.entries.clone(),
            current_step_idx: 0,
        };
        out.push_str(&log.format_block());
        out
    }
}
