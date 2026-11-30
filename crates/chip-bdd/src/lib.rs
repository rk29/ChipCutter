//! ChipCutter Behavior-Driven Development (`chip-bdd`) crate.
//!
//! Implements compile-time Gherkin codegen from `specs/12-behavior-testing.md`:
//! build-time Gherkin discovery (`build.rs`) generating native Rust `#[test]` functions
//! backed by a deterministic seeded PRNG (`GenCtx`), typed `BddWorld`, pluggable UI drivers
//! (`InProcessDriver`, `CliDriver`, `GuiDriver`), lifecycle `ExecutionMode` (`Active` / `Ignored` /
//! `Disabled`), and decoupled synchronous `StepRegistry`.

pub mod catalog;
pub mod driver;
#[path = "gen.rs"]
pub mod gen_ctx;
pub mod registry;
pub mod steps;
pub mod world;

#[cfg(test)]
mod tests;

use std::{fmt::Write as _, time::Instant};

pub use driver::{
    BddDriver, CliDriver, DriverKind, DriverSelection, GuiDriver, InProcessDriver,
    configured_driver_selection,
};
pub use gen_ctx::{GenCtx, configured_base_seed, configured_seed_iterations};
pub use registry::{
    ExecutionMode, ScenarioSpec, StepError, StepHandler, StepKind, StepRegistry, StepSpec,
    resolve_execution_mode,
};
pub use steps::build_default_registry;
pub use world::BddWorld;

/// Outcome of running a [`ScenarioSpec`] under its resolved [`ExecutionMode`] and [`DriverKind`].
#[derive(Debug)]
pub enum ScenarioOutcome {
    /// Active (or explicitly invoked Disabled) scenario passed all iterations.
    Passed,
    /// `@ignore` scenario failed an iteration; logged to stderr without failing the build.
    IgnoredFailed(Box<ScenarioFailure>),
    /// `@ignore` scenario passed all iterations; logged `[BDD IGNORED -> NOW PASSING]` to stderr.
    IgnoredNowPassing,
    /// Scenario hit an action not yet supported by `driver` (parity backlog, never a failure).
    UnsupportedByDriver { driver: DriverKind, action: String },
    /// Scenario requires an interface surface permanently outside `driver` (e.g., pointer/viewport
    /// GUI interaction under `cli`, or CLI-only build invocation under `gui`).
    NotApplicableToDriver { driver: DriverKind, action: String },
}

/// Detailed failure diagnostic for a single scenario execution.
#[derive(Debug)]
pub struct ScenarioFailure {
    pub driver: DriverKind,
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
        writeln!(f, "  Driver:   {}", self.driver)?;
        writeln!(f, "  File:     {}", self.file_path)?;
        writeln!(f, "  Scenario: {}", self.scenario_name)?;
        writeln!(
            f,
            "  Repro:    CHIP_BDD_DRIVER={} CHIP_BDD_SEED={} (iteration {}, scenario_seed={})",
            self.driver, self.base_seed, self.iteration, self.scenario_seed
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

/// Runs a single iteration of `spec` using `registry`, `driver_kind`, `base_seed`, and `iteration`.
pub fn run_scenario_once_with_driver(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iteration: usize,
) -> Result<(), Box<ScenarioFailure>> {
    let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, iteration);
    let scenario_seed = gen_ctx.seed();
    let mut world = BddWorld::new_with_driver(gen_ctx, driver_kind);

    for (idx, step) in spec.steps.iter().enumerate() {
        let handler = match registry.resolve(step.kind, step.text) {
            Ok(h) => h,
            Err(error) => {
                return Err(Box::new(ScenarioFailure {
                    driver: driver_kind,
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
                driver: driver_kind,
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

    // Prevent fake passes on non-InProcess drivers: a scenario only counts as supported if at
    // least one step genuinely exercised the active driver.
    if driver_kind != DriverKind::InProcess && !world.driver_invoked {
        let last_idx = spec.steps.len().saturating_sub(1);
        let last_step = spec.steps.last().copied().unwrap_or(StepSpec {
            kind: StepKind::When,
            text: "<driver check>",
        });
        return Err(Box::new(ScenarioFailure {
            driver: driver_kind,
            scenario_id: spec.id,
            file_path: spec.file_path,
            scenario_name: spec.scenario_name,
            base_seed,
            iteration,
            scenario_seed,
            failing_step_idx: last_idx,
            failing_step: last_step,
            error: StepError::UnsupportedByDriver {
                driver: driver_kind,
                action: format!(
                    "scenario `{}` has no `{driver_kind}` driver binding",
                    spec.scenario_name
                ),
            },
            param_table: world.rng.format_param_table(),
        }));
    }

    Ok(())
}

/// Runs a single iteration of `spec` using the default [`DriverKind::InProcess`] driver.
pub fn run_scenario_once(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    base_seed: u64,
    iteration: usize,
) -> Result<(), Box<ScenarioFailure>> {
    run_scenario_once_with_driver(spec, registry, DriverKind::InProcess, base_seed, iteration)
}

/// Executes `spec` across `iterations` deterministic parameter sets using `registry` and
/// `driver_kind`, honoring [`ExecutionMode`] and [`StepError::UnsupportedByDriver`]:
/// - `Active` (and `Disabled` when explicitly invoked via `--ignored`): returns `Err` on failure,
///   or `Ok(ScenarioOutcome::UnsupportedByDriver { .. })` when `driver_kind` does not support an action.
/// - `Ignored` (`@ignore`): executes every step normally; returns `Ok(ScenarioOutcome::IgnoredFailed(_))`
///   and logs `[BDD IGNORED]` on failure without failing the build, or returns
///   `Ok(ScenarioOutcome::IgnoredNowPassing)` if all iterations pass.
pub fn execute_scenario_with_driver(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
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
                driver: driver_kind,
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
        if let Err(failure) =
            run_scenario_once_with_driver(spec, registry, driver_kind, base_seed, iteration)
        {
            if let StepError::UnsupportedByDriver { driver, action } = failure.error {
                return Ok(ScenarioOutcome::UnsupportedByDriver { driver, action });
            }
            if let StepError::NotApplicableToDriver { driver, action } = failure.error {
                return Ok(ScenarioOutcome::NotApplicableToDriver { driver, action });
            }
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
                "[BDD IGNORED -> NOW PASSING] [{}] {} :: {} (remove `@ignore` tag to promote to Active)",
                driver_kind, spec.file_path, spec.scenario_name
            );
            Ok(ScenarioOutcome::IgnoredNowPassing)
        }
        (_, None) => Ok(ScenarioOutcome::Passed),
        (_, Some(failure)) => Err(failure),
    }
}

/// Executes `spec` using the default [`DriverKind::InProcess`] driver.
pub fn execute_scenario_with_registry(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    base_seed: u64,
    iterations: usize,
) -> Result<ScenarioOutcome, Box<ScenarioFailure>> {
    execute_scenario_with_driver(spec, registry, DriverKind::InProcess, base_seed, iterations)
}

/// Runs `spec` across `CHIP_BDD_SEEDS` (default `1`) deterministic parameter sets starting from
/// `CHIP_BDD_SEED` using the driver configured in `CHIP_BDD_DRIVER` (default `in-process`).
pub fn run_scenario(spec: &ScenarioSpec) -> Result<ScenarioOutcome, Box<ScenarioFailure>> {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    let driver = match configured_driver_selection() {
        Ok(DriverSelection::Single(d)) => d,
        Ok(DriverSelection::All) => DriverKind::InProcess,
        Err(msg) => {
            let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, 0);
            let fallback_step = spec.steps.first().copied().unwrap_or(StepSpec {
                kind: StepKind::Given,
                text: "<driver configuration>",
            });
            return Err(Box::new(ScenarioFailure {
                driver: DriverKind::InProcess,
                scenario_id: spec.id,
                file_path: spec.file_path,
                scenario_name: spec.scenario_name,
                base_seed,
                iteration: 0,
                scenario_seed: gen_ctx.seed(),
                failing_step_idx: 0,
                failing_step: fallback_step,
                error: StepError::Execution(msg),
                param_table: gen_ctx.format_param_table(),
            }));
        }
    };
    execute_scenario_with_driver(spec, &registry, driver, base_seed, iterations)
}

/// Entry point invoked by compile-time generated `#[test]` functions in `tests/behavior_scenarios.rs`.
///
/// Honors `CHIP_BDD_DRIVER` (`in-process`, `cli`, `gui`, `all`). Scenarios returning
/// [`ScenarioOutcome::UnsupportedByDriver`] exit cleanly without panicking.
pub fn run_scenario_or_panic(spec: &ScenarioSpec) {
    let selection = match configured_driver_selection() {
        Ok(sel) => sel,
        Err(msg) => panic!("invalid CHIP_BDD_DRIVER configuration: {msg}"),
    };
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();

    for driver in selection.drivers() {
        if let Err(failure) =
            execute_scenario_with_driver(spec, &registry, driver, base_seed, iterations)
        {
            let mut msg = String::new();
            let _ = write!(msg, "\n{failure}");
            panic!("{msg}");
        }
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

/// Aggregated statistics and listings produced by running the full BDD scenario catalog on a
/// single [`DriverKind`].
#[derive(Debug, Clone)]
pub struct SuiteReport {
    pub driver: DriverKind,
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
    pub unsupported_by_driver: usize,
    pub not_applicable_to_driver: usize,
    pub base_seed: u64,
    pub seed_iterations: usize,
    pub elapsed_secs: f64,
}

impl SuiteReport {
    /// Returns `true` iff every supported Active scenario passed (`active_failed == 0`).
    #[must_use]
    pub const fn is_ok(&self) -> bool {
        self.active_failed == 0
    }

    /// Returns `true` iff this driver reported at least one `Not Yet Supported` scenario
    /// (`unsupported_by_driver > 0`). Permanently out-of-surface `not_applicable_to_driver`
    /// scenarios do NOT count as unsupported.
    #[must_use]
    pub const fn has_unsupported(&self) -> bool {
        self.unsupported_by_driver > 0
    }

    /// Number of scenarios applicable to this driver (`total - not_applicable`).
    #[must_use]
    pub const fn applicable_count(&self) -> usize {
        self.total_scenarios
            .saturating_sub(self.not_applicable_to_driver)
    }

    /// Number of non-disabled applicable scenarios supported by this driver
    /// (`applicable - unsupported - disabled`).
    #[must_use]
    pub const fn supported_count(&self) -> usize {
        self.applicable_count()
            .saturating_sub(self.unsupported_by_driver)
            .saturating_sub(self.disabled_total)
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
        let _ = writeln!(
            out,
            "  ChipCutter BDD Behavior Report [{}] — {status}",
            self.driver
        );
        let _ = writeln!(
            out,
            "========================================================================"
        );
        let _ = writeln!(out, "  Total scenarios:        {:>4}", self.total_scenarios);
        let _ = writeln!(
            out,
            "  Applicable:             {:>4}",
            self.applicable_count()
        );
        let _ = writeln!(
            out,
            "  Supported:              {:>4}",
            self.supported_count()
        );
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
            "  Not Yet Supported:      {:>4}",
            self.unsupported_by_driver
        );
        let _ = writeln!(
            out,
            "  Not Applicable:         {:>4}",
            self.not_applicable_to_driver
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

        self.append_terminal_details(&mut out);
        out
    }

    fn append_terminal_details(&self, out: &mut String) {
        if !self.active_failures.is_empty() {
            let _ = writeln!(
                out,
                "\n[{}] Active Failures ({}):",
                self.driver,
                self.active_failures.len()
            );
            for f in &self.active_failures {
                let _ = writeln!(
                    out,
                    "  [FAIL] {} :: {}\n         Step: {}\n         Err:  {}\n         Repro: CHIP_BDD_DRIVER={} CHIP_BDD_SEED={} (iter {})",
                    f.file_path,
                    f.scenario_name,
                    f.failing_step,
                    f.error,
                    self.driver,
                    f.repro_seed,
                    f.iteration
                );
            }
        }
        if !self.ignored_known_failures.is_empty() {
            let _ = writeln!(
                out,
                "\n[{}] Ignored Known Failures (@ignore, {}):",
                self.driver,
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
                "\n[{}] Ignored Scenarios Now Passing (ready to un-ignore, {}):",
                self.driver,
                self.ignored_passing_names.len()
            );
            for name in &self.ignored_passing_names {
                let _ = writeln!(out, "  [NOW PASSING] {name}");
            }
        }
        if !self.disabled_names.is_empty() {
            let _ = writeln!(
                out,
                "\n[{}] Disabled Scenarios (@disabled, skipped, {}):",
                self.driver,
                self.disabled_names.len()
            );
            for name in &self.disabled_names {
                let _ = writeln!(out, "  [DISABLED] {name}");
            }
        }
    }

    /// Formats a GitHub-Flavored Markdown summary table (suitable for `GITHUB_STEP_SUMMARY`).
    #[must_use]
    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        let badge = if self.is_ok() { "PASS" } else { "FAIL" };
        let _ = writeln!(
            out,
            "### ChipCutter BDD Behavior Report — `{}` ({badge})\n",
            self.driver
        );
        let _ = writeln!(out, "| Metric | Count |");
        let _ = writeln!(out, "| --- | ---: |");
        let _ = writeln!(
            out,
            "| **Total scenarios** | **{}** |",
            self.total_scenarios
        );
        let _ = writeln!(out, "| Applicable | {} |", self.applicable_count());
        let _ = writeln!(out, "| Supported | {} |", self.supported_count());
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
            "| Not Yet Supported | {} |",
            self.unsupported_by_driver
        );
        let _ = writeln!(
            out,
            "| Not Applicable | {} |",
            self.not_applicable_to_driver
        );
        let _ = writeln!(
            out,
            "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`) · _Elapsed:_ `{:.2}s`",
            self.base_seed, self.seed_iterations, self.elapsed_secs
        );

        self.append_markdown_details(&mut out);
        out
    }

    fn append_markdown_details(&self, out: &mut String) {
        if !self.active_failures.is_empty() {
            let _ = writeln!(out, "\n#### Active Failures (`{}`)", self.driver);
            for f in &self.active_failures {
                let _ = writeln!(
                    out,
                    "- **{}** (`{}`) — `{}`: {}",
                    f.scenario_name, f.file_path, f.failing_step, f.error
                );
            }
        }
        if !self.ignored_known_failures.is_empty() {
            let _ = writeln!(
                out,
                "\n#### Ignored Known Failures (`@ignore`, `{}`)",
                self.driver
            );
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
                "\n#### Ignored Scenarios Now Passing (`{}`, Ready to Remove `@ignore`)",
                self.driver
            );
            for name in &self.ignored_passing_names {
                let _ = writeln!(out, "- {name}");
            }
        }
        if !self.disabled_names.is_empty() {
            let _ = writeln!(
                out,
                "\n#### Disabled Scenarios (`@disabled`, Skipped, `{}`)",
                self.driver
            );
            for name in &self.disabled_names {
                let _ = writeln!(out, "- {name}");
            }
        }
    }
}

/// Multi-driver parity scoreboard aggregating [`SuiteReport`]s across one or more [`DriverKind`]s.
#[derive(Debug, Clone)]
pub struct MultiDriverReport {
    pub reports: Vec<SuiteReport>,
    pub base_seed: u64,
    pub seed_iterations: usize,
    pub elapsed_secs: f64,
}

impl MultiDriverReport {
    /// Returns `true` iff every included driver report has `active_failed == 0`.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.reports.iter().all(SuiteReport::is_ok)
    }

    /// Returns `true` iff any included driver report has `unsupported_by_driver > 0`.
    /// Permanently out-of-surface `not_applicable_to_driver` scenarios do NOT trigger this.
    #[must_use]
    pub fn has_unsupported(&self) -> bool {
        self.reports.iter().any(SuiteReport::has_unsupported)
    }

    /// Returns the total count of `Not Yet Supported` scenarios across all included drivers.
    #[must_use]
    pub fn total_unsupported(&self) -> usize {
        self.reports.iter().map(|r| r.unsupported_by_driver).sum()
    }

    /// Formats a crisp multi-driver parity scoreboard table + per-driver failure/ignored details.
    #[must_use]
    pub fn format_terminal(&self) -> String {
        let mut out = String::new();
        let status = if self.is_ok() { "PASS" } else { "FAIL" };
        let _ = writeln!(
            out,
            "\n==============================================================================================================="
        );
        let _ = writeln!(
            out,
            "  ChipCutter BDD Multi-Driver Behavior Report — {status}"
        );
        let _ = writeln!(
            out,
            "==============================================================================================================="
        );
        let _ = writeln!(
            out,
            "  {:<11} {:>6} {:>10} {:>10} {:>7} {:>7} {:>8} {:>9} {:>18} {:>15}",
            "Driver",
            "Total",
            "Applicable",
            "Supported",
            "Passed",
            "Failed",
            "Ignored",
            "Disabled",
            "Not Yet Supported",
            "Not Applicable"
        );
        for r in &self.reports {
            let _ = writeln!(
                out,
                "  {:<11} {:>6} {:>10} {:>10} {:>7} {:>7} {:>8} {:>9} {:>18} {:>15}",
                r.driver.as_str(),
                r.total_scenarios,
                r.applicable_count(),
                r.supported_count(),
                r.active_passed,
                r.active_failed,
                r.ignored_total,
                r.disabled_total,
                r.unsupported_by_driver,
                r.not_applicable_to_driver,
            );
        }
        let _ = writeln!(
            out,
            "---------------------------------------------------------------------------------------------------------------"
        );
        let _ = writeln!(
            out,
            "  Seed / Iterations: CHIP_BDD_SEED={} (x{}), total elapsed {:.2}s",
            self.base_seed, self.seed_iterations, self.elapsed_secs
        );
        let _ = writeln!(
            out,
            "==============================================================================================================="
        );

        for r in &self.reports {
            r.append_terminal_details(&mut out);
        }
        out
    }

    /// Formats a GitHub-Flavored Markdown multi-driver parity table + per-driver details.
    #[must_use]
    pub fn format_markdown(&self) -> String {
        let mut out = String::new();
        let badge = if self.is_ok() { "PASS" } else { "FAIL" };
        let _ = writeln!(
            out,
            "### ChipCutter BDD Multi-Driver Behavior Report ({badge})\n"
        );
        let _ = writeln!(
            out,
            "| Driver | Total | Applicable | Supported | Passed | Failed | Ignored | Disabled | Not Yet Supported | Not Applicable | Elapsed |"
        );
        let _ = writeln!(
            out,
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
        );
        for r in &self.reports {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} | {} | {} | {} | {} | {:.2}s |",
                r.driver.as_str(),
                r.total_scenarios,
                r.applicable_count(),
                r.supported_count(),
                r.active_passed,
                r.active_failed,
                r.ignored_total,
                r.disabled_total,
                r.unsupported_by_driver,
                r.not_applicable_to_driver,
                r.elapsed_secs
            );
        }
        let _ = writeln!(
            out,
            "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`) · _Total Elapsed:_ `{:.2}s`",
            self.base_seed, self.seed_iterations, self.elapsed_secs
        );

        for r in &self.reports {
            r.append_markdown_details(&mut out);
        }
        out
    }
}

/// Runs `scenarios` with `registry` on `driver_kind`, skipping `Disabled` scenarios, recording
/// `UnsupportedByDriver` cleanly without failing, running `Ignored` scenarios without failing,
/// and aggregating full pass/fail/ignored/disabled/unsupported statistics.
#[must_use]
pub fn run_suite_report_for_driver(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iterations: usize,
) -> SuiteReport {
    let t_start = Instant::now();
    let total_iters = iterations.max(1);

    let mut report = SuiteReport {
        driver: driver_kind,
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
        unsupported_by_driver: 0,
        not_applicable_to_driver: 0,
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
                match execute_scenario_with_driver(
                    spec,
                    registry,
                    driver_kind,
                    base_seed,
                    total_iters,
                ) {
                    Ok(ScenarioOutcome::UnsupportedByDriver { .. }) => {
                        report.unsupported_by_driver += 1;
                    }
                    Ok(ScenarioOutcome::NotApplicableToDriver { .. }) => {
                        report.not_applicable_to_driver += 1;
                    }
                    Ok(ScenarioOutcome::IgnoredFailed(failure)) => {
                        report.ignored_total += 1;
                        report.ignored_known_fail += 1;
                        report
                            .ignored_known_failures
                            .push(ScenarioFailureSummary::from_failure(&failure));
                    }
                    Ok(ScenarioOutcome::IgnoredNowPassing | ScenarioOutcome::Passed) => {
                        report.ignored_total += 1;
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
                match execute_scenario_with_driver(
                    spec,
                    registry,
                    driver_kind,
                    base_seed,
                    total_iters,
                ) {
                    Ok(ScenarioOutcome::UnsupportedByDriver { .. }) => {
                        report.unsupported_by_driver += 1;
                    }
                    Ok(ScenarioOutcome::NotApplicableToDriver { .. }) => {
                        report.not_applicable_to_driver += 1;
                    }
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

/// Runs `scenarios` with `registry` on the default [`DriverKind::InProcess`] driver.
#[must_use]
pub fn run_suite_report(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    base_seed: u64,
    iterations: usize,
) -> SuiteReport {
    run_suite_report_for_driver(
        scenarios,
        registry,
        DriverKind::InProcess,
        base_seed,
        iterations,
    )
}

/// Runs `scenarios` across every driver in `selection`, returning a [`MultiDriverReport`].
#[must_use]
pub fn run_multi_driver_suite_report(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    selection: DriverSelection,
    base_seed: u64,
    iterations: usize,
) -> MultiDriverReport {
    let t_start = Instant::now();
    let total_iters = iterations.max(1);
    let reports = selection
        .drivers()
        .into_iter()
        .map(|driver| {
            run_suite_report_for_driver(scenarios, registry, driver, base_seed, total_iters)
        })
        .collect();
    MultiDriverReport {
        reports,
        base_seed,
        seed_iterations: total_iters,
        elapsed_secs: t_start.elapsed().as_secs_f64(),
    }
}

/// Runs the complete compile-time discovered catalog [`catalog::ALL_SCENARIOS`] using the default
/// [`StepRegistry`] and [`DriverKind::InProcess`].
#[must_use]
pub fn run_default_suite_report() -> SuiteReport {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    run_suite_report_for_driver(
        catalog::ALL_SCENARIOS,
        &registry,
        DriverKind::InProcess,
        base_seed,
        iterations,
    )
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`] and `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS`.
#[must_use]
pub fn run_default_multi_driver_report(selection: DriverSelection) -> MultiDriverReport {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    run_multi_driver_suite_report(
        catalog::ALL_SCENARIOS,
        &registry,
        selection,
        base_seed,
        iterations,
    )
}
