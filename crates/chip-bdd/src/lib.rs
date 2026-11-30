//! ChipCutter Behavior-Driven Development (`chip-bdd`) crate.
//!
//! Implements compile-time Gherkin codegen from `specs/12-behavior-testing.md`:
//! build-time Gherkin discovery (`build.rs`) generating native Rust `#[test]` functions
//! backed by a deterministic seeded PRNG (`GenCtx`), typed `BddWorld`, lifecycle
//! `ExecutionMode` (`Active` / `Ignored` / `Disabled`), and decoupled synchronous `StepRegistry`.

pub mod catalog;
#[path = "gen.rs"]
pub mod gen_ctx;
pub mod registry;
pub mod steps;
pub mod world;

#[cfg(test)]
mod tests;

use std::{fmt::Write as _, time::Instant};

pub use gen_ctx::{GenCtx, configured_base_seed, configured_seed_iterations};
pub use registry::{
    ExecutionMode, ScenarioSpec, StepError, StepHandler, StepKind, StepRegistry, StepSpec,
    resolve_execution_mode,
};
pub use steps::build_default_registry;
pub use world::BddWorld;

/// Outcome of running a [`ScenarioSpec`] under its resolved [`ExecutionMode`].
#[derive(Debug)]
pub enum ScenarioOutcome {
    /// Active (or explicitly invoked Disabled) scenario passed all iterations.
    Passed,
    /// `@ignore` scenario failed an iteration; logged to stderr without failing the build.
    IgnoredFailed(Box<ScenarioFailure>),
    /// `@ignore` scenario passed all iterations; logged `[BDD IGNORED -> NOW PASSING]` to stderr.
    IgnoredNowPassing,
}

/// Detailed failure diagnostic for a single scenario execution.
#[derive(Debug)]
pub struct ScenarioFailure {
    pub scenario_id: &'static str,
    pub file_path: &'static str,
    pub scenario_name: &'static str,
    pub base_seed: u64,
    pub iteration: usize,
    pub scenario_seed: u64,
    pub failing_step_idx: usize,
    pub failing_step: StepSpec,
    pub error: StepError,
    pub param_table: String,
}

impl std::fmt::Display for ScenarioFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "BDD scenario failed!")?;
        writeln!(f, "  File:     {}", self.file_path)?;
        writeln!(f, "  Scenario: {}", self.scenario_name)?;
        writeln!(
            f,
            "  Repro:    CHIP_BDD_SEED={} (iteration {}, scenario_seed={})",
            self.base_seed, self.iteration, self.scenario_seed
        )?;
        writeln!(
            f,
            "  Step #{}:  {} {}",
            self.failing_step_idx + 1,
            self.failing_step.kind,
            self.failing_step.text
        )?;
        writeln!(f, "  Error:    {}", self.error)?;
        writeln!(f, "  Generated parameters:")?;
        write!(f, "{}", self.param_table)
    }
}

/// Runs a single iteration of `spec` using `registry`, `base_seed`, and `iteration`.
pub fn run_scenario_once(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    base_seed: u64,
    iteration: usize,
) -> Result<(), Box<ScenarioFailure>> {
    let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, iteration);
    let scenario_seed = gen_ctx.seed();
    let mut world = BddWorld::new(gen_ctx);

    for (idx, step) in spec.steps.iter().enumerate() {
        let handler = match registry.resolve(step.kind, step.text) {
            Ok(h) => h,
            Err(error) => {
                return Err(Box::new(ScenarioFailure {
                    scenario_id: spec.id,
                    file_path: spec.file_path,
                    scenario_name: spec.scenario_name,
                    base_seed,
                    iteration,
                    scenario_seed,
                    failing_step_idx: idx,
                    failing_step: *step,
                    error,
                    param_table: world.rng.format_param_table(),
                }));
            }
        };
        if let Err(error) = handler(&mut world) {
            return Err(Box::new(ScenarioFailure {
                scenario_id: spec.id,
                file_path: spec.file_path,
                scenario_name: spec.scenario_name,
                base_seed,
                iteration,
                scenario_seed,
                failing_step_idx: idx,
                failing_step: *step,
                error,
                param_table: world.rng.format_param_table(),
            }));
        }
    }

    Ok(())
}

/// Executes `spec` across `iterations` deterministic parameter sets using `registry`, honoring
/// [`ExecutionMode`]:
/// - `Active` (and `Disabled` when explicitly invoked via `--ignored`): returns `Err` on failure.
/// - `Ignored` (`@ignore`): executes every step normally; returns `Ok(ScenarioOutcome::IgnoredFailed(_))`
///   and logs `[BDD IGNORED]` on failure without failing the build, or returns
///   `Ok(ScenarioOutcome::IgnoredNowPassing)` and logs `[BDD IGNORED -> NOW PASSING]` if all iterations pass.
pub fn execute_scenario_with_registry(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    base_seed: u64,
    iterations: usize,
) -> Result<ScenarioOutcome, Box<ScenarioFailure>> {
    let mode = match spec.execution_mode_from_tags() {
        Ok(m) => m,
        Err(msg) => {
            let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, 0);
            let fallback_step = spec.steps.first().copied().unwrap_or(StepSpec {
                kind: StepKind::Given,
                text: "<lifecycle tag validation>",
            });
            return Err(Box::new(ScenarioFailure {
                scenario_id: spec.id,
                file_path: spec.file_path,
                scenario_name: spec.scenario_name,
                base_seed,
                iteration: 0,
                scenario_seed: gen_ctx.seed(),
                failing_step_idx: 0,
                failing_step: fallback_step,
                error: StepError::Assertion(msg),
                param_table: gen_ctx.format_param_table(),
            }));
        }
    };

    let mut first_ignored_failure: Option<Box<ScenarioFailure>> = None;
    let total_iters = iterations.max(1);
    for iteration in 0..total_iters {
        if let Err(failure) = run_scenario_once(spec, registry, base_seed, iteration) {
            if mode == ExecutionMode::Ignored {
                if first_ignored_failure.is_none() {
                    first_ignored_failure = Some(failure);
                }
                break;
            }
            return Err(failure);
        }
    }

    match (mode, first_ignored_failure) {
        (ExecutionMode::Ignored, Some(failure)) => {
            eprintln!("\n[BDD IGNORED] Known failure (does not fail build):\n{failure}");
            Ok(ScenarioOutcome::IgnoredFailed(failure))
        }
        (ExecutionMode::Ignored, None) => {
            eprintln!(
                "[BDD IGNORED -> NOW PASSING] {} :: {} (remove `@ignore` tag to promote to Active)",
                spec.file_path, spec.scenario_name
            );
            Ok(ScenarioOutcome::IgnoredNowPassing)
        }
        (_, None) => Ok(ScenarioOutcome::Passed),
        (_, Some(failure)) => Err(failure),
    }
}

/// Runs `spec` across `CHIP_BDD_SEEDS` (default `1`) deterministic parameter sets starting from
/// `CHIP_BDD_SEED` (default [`gen_ctx::DEFAULT_BASE_SEED`]), honoring `@ignore` / `@disabled` modes.
pub fn run_scenario(spec: &ScenarioSpec) -> Result<ScenarioOutcome, Box<ScenarioFailure>> {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    execute_scenario_with_registry(spec, &registry, base_seed, iterations)
}

/// Entry point invoked by compile-time generated `#[test]` functions in `tests/behavior_scenarios.rs`.
pub fn run_scenario_or_panic(spec: &ScenarioSpec) {
    if let Err(failure) = run_scenario(spec) {
        let mut msg = String::new();
        let _ = write!(msg, "\n{failure}");
        panic!("{msg}");
    }
}

/// Summary record for a single failing Active or Ignored scenario in [`SuiteReport`].
#[derive(Debug, Clone)]
pub struct ScenarioFailureSummary {
    pub file_path: String,
    pub scenario_name: String,
    pub failing_step: String,
    pub error: String,
    pub repro_seed: u64,
    pub iteration: usize,
}

impl ScenarioFailureSummary {
    fn from_failure(f: &ScenarioFailure) -> Self {
        Self {
            file_path: f.file_path.to_string(),
            scenario_name: f.scenario_name.to_string(),
            failing_step: format!("{} {}", f.failing_step.kind, f.failing_step.text),
            error: f.error.to_string(),
            repro_seed: f.base_seed,
            iteration: f.iteration,
        }
    }
}

/// Aggregated statistics and listings produced by running the full BDD scenario catalog.
#[derive(Debug, Clone)]
pub struct SuiteReport {
    pub total_scenarios: usize,
    pub active_passed: usize,
    pub active_failed: usize,
    pub active_failures: Vec<ScenarioFailureSummary>,
    pub ignored_total: usize,
    pub ignored_known_fail: usize,
    pub ignored_now_passing: usize,
    pub ignored_known_failures: Vec<ScenarioFailureSummary>,
    pub ignored_passing_names: Vec<String>,
    pub disabled_total: usize,
    pub disabled_names: Vec<String>,
    pub base_seed: u64,
    pub seed_iterations: usize,
    pub elapsed_secs: f64,
}

impl SuiteReport {
    /// Returns `true` iff every Active scenario passed (`active_failed == 0`).
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.active_failed == 0
    }

    /// Formats a clean ASCII/Unicode terminal summary table suitable for local runs and CI logs.
    #[must_use]
    pub fn format_terminal(&self) -> String {
        let mut out = String::new();
        let status = if self.is_ok() { "PASS" } else { "FAIL" };
        let _ = writeln!(
            out,
            "\n========================================================================"
        );
        let _ = writeln!(out, "  ChipCutter BDD Behavior Report — {status}");
        let _ = writeln!(
            out,
            "========================================================================"
        );
        let _ = writeln!(out, "  Total scenarios:        {:>4}", self.total_scenarios);
        let _ = writeln!(
            out,
            "  Active:                 {:>4} passed, {} failed",
            self.active_passed, self.active_failed
        );
        let _ = writeln!(
            out,
            "  Ignored (@ignore):      {:>4} total ({} known-fail, {} now-passing)",
            self.ignored_total, self.ignored_known_fail, self.ignored_now_passing
        );
        let _ = writeln!(
            out,
            "  Disabled (@disabled):   {:>4} skipped",
            self.disabled_total
        );
        let _ = writeln!(
            out,
            "  Seed / Iterations:      CHIP_BDD_SEED={} (x{}), elapsed {:.2}s",
            self.base_seed, self.seed_iterations, self.elapsed_secs
        );
        let _ = writeln!(
            out,
            "========================================================================"
        );

        if !self.active_failures.is_empty() {
            let _ = writeln!(out, "\nActive Failures ({}):", self.active_failures.len());
            for f in &self.active_failures {
                let _ = writeln!(
                    out,
                    "  [FAIL] {} :: {}\n         Step: {}\n         Err:  {}\n         Repro: CHIP_BDD_SEED={} (iter {})",
                    f.file_path,
                    f.scenario_name,
                    f.failing_step,
                    f.error,
                    f.repro_seed,
                    f.iteration
                );
            }
        }
        if !self.ignored_known_failures.is_empty() {
            let _ = writeln!(
                out,
                "\nIgnored Known Failures (@ignore, {}):",
                self.ignored_known_failures.len()
            );
            for f in &self.ignored_known_failures {
                let _ = writeln!(
                    out,
                    "  [IGNORED] {} :: {}\n            Step: {}\n            Err:  {}",
                    f.file_path, f.scenario_name, f.failing_step, f.error
                );
            }
        }
        if !self.ignored_passing_names.is_empty() {
            let _ = writeln!(
                out,
                "\nIgnored Scenarios Now Passing (ready to un-ignore, {}):",
                self.ignored_passing_names.len()
            );
            for name in &self.ignored_passing_names {
                let _ = writeln!(out, "  [NOW PASSING] {name}");
            }
        }
        if !self.disabled_names.is_empty() {
            let _ = writeln!(
                out,
                "\nDisabled Scenarios (@disabled, skipped, {}):",
                self.disabled_names.len()
            );
            for name in &self.disabled_names {
                let _ = writeln!(out, "  [DISABLED] {name}");
            }
        }

        out
    }

    /// Formats a GitHub-Flavored Markdown summary table (suitable for `GITHUB_STEP_SUMMARY`).
    #[must_use]
    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        let badge = if self.is_ok() { "PASS" } else { "FAIL" };
        let _ = writeln!(out, "### ChipCutter BDD Behavior Report ({badge})\n");
        let _ = writeln!(out, "| Metric | Count |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(
            out,
            "| **Total scenarios** | **{}** |",
            self.total_scenarios
        );
        let _ = writeln!(out, "| Active — Passed | {} |", self.active_passed);
        let _ = writeln!(out, "| Active — Failed | {} |", self.active_failed);
        let _ = writeln!(
            out,
            "| Ignored (`@ignore`) — Total | {} |",
            self.ignored_total
        );
        let _ = writeln!(
            out,
            "| Ignored (`@ignore`) — Known Fail | {} |",
            self.ignored_known_fail
        );
        let _ = writeln!(
            out,
            "| Ignored (`@ignore`) — Now Passing | {} |",
            self.ignored_now_passing
        );
        let _ = writeln!(
            out,
            "| Disabled (`@disabled`) — Skipped | {} |",
            self.disabled_total
        );
        let _ = writeln!(
            out,
            "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`) · _Elapsed:_ `{:.2}s`",
            self.base_seed, self.seed_iterations, self.elapsed_secs
        );

        if !self.active_failures.is_empty() {
            let _ = writeln!(out, "\n#### Active Failures");
            for f in &self.active_failures {
                let _ = writeln!(
                    out,
                    "- **{}** (`{}`) — `{}`: {}",
                    f.scenario_name, f.file_path, f.failing_step, f.error
                );
            }
        }
        if !self.ignored_known_failures.is_empty() {
            let _ = writeln!(out, "\n#### Ignored Known Failures (`@ignore`)");
            for f in &self.ignored_known_failures {
                let _ = writeln!(
                    out,
                    "- **{}** (`{}`) — `{}`: {}",
                    f.scenario_name, f.file_path, f.failing_step, f.error
                );
            }
        }
        if !self.ignored_passing_names.is_empty() {
            let _ = writeln!(
                out,
                "\n#### Ignored Scenarios Now Passing (Ready to Remove `@ignore`)"
            );
            for name in &self.ignored_passing_names {
                let _ = writeln!(out, "- {name}");
            }
        }
        if !self.disabled_names.is_empty() {
            let _ = writeln!(out, "\n#### Disabled Scenarios (`@disabled`, Skipped)");
            for name in &self.disabled_names {
                let _ = writeln!(out, "- {name}");
            }
        }

        out
    }
}

/// Runs `scenarios` with `registry`, skipping `Disabled` scenarios, running `Ignored` scenarios
/// without failing the suite, and aggregating full pass/fail/ignored/disabled statistics.
#[must_use]
pub fn run_suite_report(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    base_seed: u64,
    iterations: usize,
) -> SuiteReport {
    let t_start = Instant::now();
    let total_iters = iterations.max(1);

    let mut report = SuiteReport {
        total_scenarios: scenarios.len(),
        active_passed: 0,
        active_failed: 0,
        active_failures: Vec::new(),
        ignored_total: 0,
        ignored_known_fail: 0,
        ignored_now_passing: 0,
        ignored_known_failures: Vec::new(),
        ignored_passing_names: Vec::new(),
        disabled_total: 0,
        disabled_names: Vec::new(),
        base_seed,
        seed_iterations: total_iters,
        elapsed_secs: 0.0,
    };

    for spec in scenarios {
        let label = format!("{} :: {}", spec.file_path, spec.scenario_name);
        match spec.execution_mode_from_tags() {
            Ok(ExecutionMode::Disabled) => {
                report.disabled_total += 1;
                report.disabled_names.push(label);
            }
            Ok(ExecutionMode::Ignored) => {
                report.ignored_total += 1;
                match execute_scenario_with_registry(spec, registry, base_seed, total_iters) {
                    Ok(ScenarioOutcome::IgnoredFailed(failure)) => {
                        report.ignored_known_fail += 1;
                        report
                            .ignored_known_failures
                            .push(ScenarioFailureSummary::from_failure(&failure));
                    }
                    Ok(ScenarioOutcome::IgnoredNowPassing | ScenarioOutcome::Passed) => {
                        report.ignored_now_passing += 1;
                        report.ignored_passing_names.push(label);
                    }
                    Err(failure) => {
                        report.active_failed += 1;
                        report
                            .active_failures
                            .push(ScenarioFailureSummary::from_failure(&failure));
                    }
                }
            }
            Ok(ExecutionMode::Active) => {
                match execute_scenario_with_registry(spec, registry, base_seed, total_iters) {
                    Ok(_) => {
                        report.active_passed += 1;
                    }
                    Err(failure) => {
                        report.active_failed += 1;
                        report
                            .active_failures
                            .push(ScenarioFailureSummary::from_failure(&failure));
                    }
                }
            }
            Err(err) => {
                report.active_failed += 1;
                report.active_failures.push(ScenarioFailureSummary {
                    file_path: spec.file_path.to_string(),
                    scenario_name: spec.scenario_name.to_string(),
                    failing_step: "<lifecycle tag validation>".to_string(),
                    error: err,
                    repro_seed: base_seed,
                    iteration: 0,
                });
            }
        }
    }

    report.elapsed_secs = t_start.elapsed().as_secs_f64();
    report
}

/// Runs the complete compile-time discovered catalog [`catalog::ALL_SCENARIOS`] using the default
/// [`StepRegistry`] and `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS` environment configuration.
#[must_use]
pub fn run_default_suite_report() -> SuiteReport {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    run_suite_report(catalog::ALL_SCENARIOS, &registry, base_seed, iterations)
}
