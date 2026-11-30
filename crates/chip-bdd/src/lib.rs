//! ChipCutter Behavior-Driven Development (`chip-bdd`) crate.
//!
//! Implements compile-time Gherkin codegen from `specs/12-behavior-testing.md`:
//! build-time Gherkin discovery (`build.rs`) generating native Rust `#[test]` functions
//! backed by a deterministic seeded PRNG (`GenCtx`), typed `BddWorld`, lifecycle
//! `ExecutionMode` (`Active` / `Ignored` / `Disabled`), and decoupled synchronous `StepRegistry`.

#[path = "gen.rs"]
pub mod gen_ctx;
pub mod registry;
pub mod steps;
pub mod world;

#[cfg(test)]
mod tests;

use std::fmt::Write as _;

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
