//! ChipCutter Behavior-Driven Development (`chip-bdd`) crate.
//!
//! Implements compile-time Gherkin codegen from `specs/12-behavior-testing.md`:
//! build-time Gherkin discovery (`build.rs`) generating native Rust `#[test]` functions
//! backed by a deterministic seeded PRNG (`GenCtx`), typed `BddWorld`, pluggable UI drivers
//! (`InProcessDriver`, `CliDriver`, `GuiDriver`), lifecycle `ExecutionMode` (`Active` / `Ignored` /
//! `Disabled`), and decoupled synchronous `StepRegistry`.

pub(crate) mod builders;
pub mod catalog;
pub mod catalog_export;
pub mod context;
pub(crate) mod driver;
#[path = "gen.rs"]
pub(crate) mod gen_ctx;
pub mod outline;
pub mod parallel_runner;
pub mod prefix_cache;
pub(crate) mod registry;
pub(crate) mod steps;
pub(crate) mod template;
pub mod trace;
pub mod vars;
pub(crate) mod workflows;
pub(crate) mod world;

#[cfg(test)]
mod context_tests;
#[cfg(test)]
mod negative_tests;
#[cfg(test)]
mod p41_negative_tests;
#[cfg(test)]
mod p42_negative_tests;
#[cfg(test)]
mod p44_m3_negative_tests;
#[cfg(test)]
mod p44_m4_negative_tests;
#[cfg(test)]
mod p44_m5_negative_tests;
#[cfg(test)]
mod p44_m6_negative_tests;
#[cfg(test)]
mod p44_negative_tests;
#[cfg(test)]
mod p45_m2_negative_tests;
#[cfg(test)]
mod p45_m3_negative_tests;
#[cfg(test)]
mod p45_m4_negative_tests;
#[cfg(test)]
mod p45_m5_negative_tests;
#[cfg(test)]
mod p45_m6_negative_tests;
#[cfg(test)]
mod p45_m7_negative_tests;
#[cfg(test)]
mod p45_m8_negative_tests;
#[cfg(test)]
mod p45_r1_negative_tests;
#[cfg(test)]
mod p45_r2_negative_tests;
#[cfg(test)]
mod p45_r3_negative_tests;
#[cfg(test)]
mod p45_r4_negative_tests;
#[cfg(test)]
mod p46_negative_tests;
#[cfg(test)]
mod p47_negative_tests;
#[cfg(test)]
mod p48_m2_negative_tests;
#[cfg(test)]
mod p48_m3_negative_tests;
#[cfg(test)]
mod p48_m4_negative_tests;
#[cfg(test)]
mod p48_m5_negative_tests;
#[cfg(test)]
mod p49_negative_tests;
#[cfg(test)]
mod p50_negative_tests;
#[cfg(test)]
mod p52_negative_tests;
#[cfg(test)]
mod p53_negative_tests;
#[cfg(test)]
mod p54_negative_tests;
#[cfg(test)]
mod p55_negative_tests;
#[cfg(test)]
mod p56_negative_tests;
#[cfg(test)]
mod p57_negative_tests;
#[cfg(test)]
mod p58_negative_tests;
#[cfg(test)]
mod p59_negative_tests;
#[cfg(test)]
mod parallel_runner_tests;
#[cfg(test)]
mod param_negative_tests;
#[cfg(test)]
mod param_negative_tests_m4;
#[cfg(test)]
mod prefix_cache_tests;
#[cfg(test)]
mod template_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vars_tests;

use std::{collections::BTreeMap, fmt::Write as _, time::Instant};

use serde::Serialize;

pub use catalog_export::{
    CATALOG_EXPORT_SCHEMA_VERSION, CatalogExport, CatalogScenarioRecord, CatalogStepRecord,
    export_scenario_catalog,
};
use driver::DriverKind;
pub use driver::{DriverSelection, configured_driver_selection};
use gen_ctx::GenCtx;
pub use gen_ctx::{
    configured_base_seed, configured_seed_iterations, configured_seed_offset,
    parse_seed_offset_str, parse_seed_str, parse_seeds_str,
};
pub use parallel_runner::{
    DEFAULT_BDD_JOBS, RunOptions, configured_jobs, default_bdd_jobs, parse_jobs_str,
    run_default_multi_driver_report_with_run_options, run_default_multi_driver_report_with_seeds,
    run_multi_driver_suite_report_with_run_options, run_suite_report_for_driver_with_run_options,
};
pub use prefix_cache::{
    DEFAULT_PREFIX_CACHE_MODE, PrefixCache, PrefixCacheKey, PrefixCacheMode, PrefixCacheStats,
    PrefixSnapshot, SharedPrefixCache, compute_shared_prefixes, configured_prefix_cache_enabled,
    configured_prefix_cache_mode, hash_given_prefix,
};
pub use registry::{
    ExecutionMode, ScenarioSpec, StepError, StepKind, StepRegistry, StepReuseStats, StepSpec,
    StepUsageEntry, audit_no_ambiguous_adjacent_contextual_ops, is_operation_adding_step_text,
};
pub use steps::build_default_registry;
pub use template::{ParamTypeSpec, StepArgs, StepParam, StepTemplateError, is_valid_kebab_case};
pub use trace::{ExecutionValueLog, ScenarioTraceRecord, ValueLogEntry, configured_trace_enabled};
pub use vars::{ScenarioVars, VarDecl, VarValue, extract_var_references, parse_var_decl_step};
use world::BddWorld;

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
    pub value_log: String,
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
        writeln!(f, "  Scenario Variables & Execution Value Log:")?;
        write!(f, "{}", self.value_log)?;
        writeln!(f, "  Generated parameters:")?;
        write!(f, "{}", self.param_table)
    }
}

/// Returns `true` when per-phase timing profiling (`CHIP_BDD_PROFILE=1`) is enabled.
#[must_use]
pub fn configured_profile_enabled() -> bool {
    std::env::var("CHIP_BDD_PROFILE").ok().is_some_and(|raw| {
        matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

#[derive(Debug, Default)]
pub(crate) struct DriverProfileAccum {
    pub(crate) world_init_secs: f64,
    pub(crate) given_secs: f64,
    pub(crate) when_secs: f64,
    pub(crate) then_secs: f64,
    pub(crate) given_step_totals: BTreeMap<&'static str, (usize, f64)>,
    pub(crate) scenario_timings: Vec<(f64, f64, f64, f64, &'static str)>,
}

impl DriverProfileAccum {
    pub(crate) fn merge(&mut self, other: Self) {
        self.world_init_secs += other.world_init_secs;
        self.given_secs += other.given_secs;
        self.when_secs += other.when_secs;
        self.then_secs += other.then_secs;
        for (txt, (cnt, secs)) in other.given_step_totals {
            let entry = self.given_step_totals.entry(txt).or_insert((0, 0.0));
            entry.0 += cnt;
            entry.1 += secs;
        }
        self.scenario_timings.extend(other.scenario_timings);
    }

    pub(crate) fn print_summary(&self, driver: DriverKind, total_secs: f64) {
        let cpu_secs = self.world_init_secs + self.given_secs + self.when_secs + self.then_secs;
        let pct_denom = if cpu_secs > total_secs {
            cpu_secs
        } else {
            total_secs
        };
        eprintln!(
            "\n[PROFILE] [{driver}] total={total_secs:.2}s | cpu={cpu_secs:.2}s | init={:.2}s | Given={:.2}s ({:.1}%) | When={:.2}s ({:.1}%) | Then={:.2}s ({:.1}%)",
            self.world_init_secs,
            self.given_secs,
            if pct_denom > 0.0 {
                self.given_secs * 100.0 / pct_denom
            } else {
                0.0
            },
            self.when_secs,
            if pct_denom > 0.0 {
                self.when_secs * 100.0 / pct_denom
            } else {
                0.0
            },
            self.then_secs,
            if pct_denom > 0.0 {
                self.then_secs * 100.0 / pct_denom
            } else {
                0.0
            },
        );
        let mut top_givens: Vec<(&'static str, usize, f64)> = self
            .given_step_totals
            .iter()
            .map(|(&txt, &(cnt, secs))| (txt, cnt, secs))
            .collect();
        top_givens.sort_by(|a, b| b.2.total_cmp(&a.2));
        eprintln!("[PROFILE] [{driver}] Top 15 Given steps by cumulative time:");
        for (txt, cnt, secs) in top_givens.iter().take(15) {
            eprintln!(
                "  {secs:7.2}s ({cnt:3}x, avg {:5.1}ms): Given {txt}",
                secs * 1000.0 / (*cnt as f64)
            );
        }
        let mut top_sc = self.scenario_timings.clone();
        top_sc.sort_by(|a, b| b.0.total_cmp(&a.0));
        eprintln!("[PROFILE] [{driver}] Top 15 slowest scenarios:");
        for (tot, g, w, t, id) in top_sc.iter().take(15) {
            eprintln!("  {tot:6.2}s (G={g:5.2}s W={w:5.2}s T={t:5.2}s) {id}");
        }
    }
}

/// Runs a single iteration of `spec`, returning the full [`ExecutionValueLog`] on success or a
/// detailed [`ScenarioFailure`] (always carrying the execution value log) on failure.
pub fn run_scenario_once_with_driver_traced(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iteration: usize,
) -> Result<(u64, ExecutionValueLog), Box<ScenarioFailure>> {
    run_scenario_once_with_driver_traced_profiled(
        spec,
        registry,
        driver_kind,
        base_seed,
        iteration,
        None,
        None,
    )
}

/// Runs a single iteration of `spec` using an optional per-backend [`PrefixCache`] to restore
/// pure-data `Given`-prefix snapshots (`world.vars`, `world.value_log` + `CacheRestored`, project,
/// `Arc<CadDocument>`, `ToolpathCache`, `UndoHistory`, and `GuiDriver` hybrid scene re-install).
pub fn run_scenario_once_with_driver_cached(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iteration: usize,
    cache: Option<&mut PrefixCache>,
) -> Result<(u64, ExecutionValueLog), Box<ScenarioFailure>> {
    let mut active = cache.map(prefix_cache::ActivePrefixCache::Local);
    run_scenario_once_with_driver_traced_profiled(
        spec,
        registry,
        driver_kind,
        base_seed,
        iteration,
        None,
        active.as_mut(),
    )
}

pub(crate) fn run_scenario_once_with_driver_traced_profiled(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iteration: usize,
    mut profile: Option<&mut DriverProfileAccum>,
    mut cache: Option<&mut prefix_cache::ActivePrefixCache<'_>>,
) -> Result<(u64, ExecutionValueLog), Box<ScenarioFailure>> {
    let t_sc = Instant::now();
    let given_len = spec
        .steps
        .iter()
        .take_while(|s| s.kind == StepKind::Given)
        .count();
    let using_cache = cache.is_some();

    let mut start_idx = 0usize;
    let mut reused_given_steps = 0usize;
    let mut executed_given_steps = 0usize;
    let mut bypassed_ineligible = false;
    let mut scenario_seed: u64;
    let mut world: BddWorld;

    if let Some(prefix_cache) = cache.as_deref_mut()
        && given_len > 0
    {
        let given_slice = &spec.steps[..given_len];
        if let Some((hit_key, snap_handle)) =
            prefix_cache.find_longest_prefix(driver_kind, given_slice, base_seed, iteration)
        {
            let placeholder_ctx = GenCtx::for_scenario(spec.id, base_seed, iteration);
            scenario_seed = placeholder_ctx.seed();
            world = BddWorld::new_with_driver(placeholder_ctx, driver_kind);
            if let Err(error) = snap_handle
                .as_snapshot()
                .restore_into_world(&mut world, &hit_key)
            {
                let fallback_step = spec.steps[0];
                return Err(Box::new(ScenarioFailure {
                    driver: driver_kind,
                    scenario_id: spec.id,
                    file_path: spec.file_path,
                    scenario_name: spec.scenario_name,
                    base_seed,
                    iteration,
                    scenario_seed,
                    failing_step_idx: 0,
                    failing_step: fallback_step,
                    error,
                    param_table: world.rng.format_param_table(),
                    value_log: world.value_log.format_block(),
                }));
            }
            start_idx = hit_key.prefix_len;
            reused_given_steps = hit_key.prefix_len;
        } else {
            let root_hash = prefix_cache::hash_given_prefix(&given_slice[..1]);
            let gen_ctx = GenCtx::for_prefix(root_hash, base_seed, iteration);
            scenario_seed = gen_ctx.seed();
            world = BddWorld::new_with_driver(gen_ctx, driver_kind);
        }
    } else {
        let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, iteration);
        scenario_seed = gen_ctx.seed();
        world = BddWorld::new_with_driver(gen_ctx, driver_kind);
    }

    let init_s = t_sc.elapsed().as_secs_f64();
    if let Some(p) = profile.as_deref_mut() {
        p.world_init_secs += init_s;
    }
    let mut sc_given = 0.0_f64;
    let mut sc_when = 0.0_f64;
    let mut sc_then = 0.0_f64;

    for (idx, step) in spec.steps.iter().enumerate().skip(start_idx) {
        if using_cache && idx == given_len {
            scenario_seed = world
                .rng
                .reseed_for_scenario_tail(spec.id, base_seed, iteration);
        }
        let t_step = Instant::now();
        world.value_log.set_current_step(idx);
        let is_var_decl =
            step.kind == StepKind::Given && vars::parse_var_decl_step(step.text).is_some();
        let resolved_text = if is_var_decl {
            vars::interpolate_step_text(step.text, &world.vars)
                .unwrap_or_else(|_| step.text.to_string())
        } else {
            match vars::interpolate_step_text(step.text, &world.vars) {
                Ok(s) => s,
                Err(error) => {
                    world.record_resolved_step(idx, step.kind, step.text, step.text);
                    if let Some(prefix_cache) = cache.as_deref_mut() {
                        prefix_cache.record_scenario_outcome(
                            driver_kind,
                            given_len,
                            reused_given_steps,
                            executed_given_steps,
                            bypassed_ineligible,
                        );
                    }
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
                        value_log: world.value_log.format_block(),
                    }));
                }
            }
        };
        world.record_resolved_step(idx, step.kind, step.text, resolved_text.as_str());

        let resolve_input = if is_var_decl {
            step.text
        } else {
            resolved_text.as_str()
        };
        let resolved = match registry.resolve(step.kind, resolve_input) {
            Ok(r) => r,
            Err(error) => {
                if let Some(prefix_cache) = cache.as_deref_mut() {
                    prefix_cache.record_scenario_outcome(
                        driver_kind,
                        given_len,
                        reused_given_steps,
                        executed_given_steps,
                        bypassed_ineligible,
                    );
                }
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
                    value_log: world.value_log.format_block(),
                }));
            }
        };
        let res = resolved.invoke(&mut world);
        let dt = t_step.elapsed().as_secs_f64();
        if let Some(p) = profile.as_deref_mut() {
            match step.kind {
                StepKind::Given => {
                    sc_given += dt;
                    p.given_secs += dt;
                    let entry = p.given_step_totals.entry(step.text).or_insert((0, 0.0));
                    entry.0 += 1;
                    entry.1 += dt;
                }
                StepKind::When => {
                    sc_when += dt;
                    p.when_secs += dt;
                }
                StepKind::Then => {
                    sc_then += dt;
                    p.then_secs += dt;
                }
            }
        }
        if let Err(error) = res {
            if let Some(prefix_cache) = cache.as_deref_mut() {
                prefix_cache.record_scenario_outcome(
                    driver_kind,
                    given_len,
                    reused_given_steps,
                    executed_given_steps,
                    bypassed_ineligible,
                );
            }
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
                value_log: world.value_log.format_block(),
            }));
        }

        if idx < given_len {
            executed_given_steps += 1;
            if let Some(prefix_cache) = cache.as_deref_mut()
                && world.prefix_cache_eligible
            {
                let prefix_hash = hash_given_prefix(&spec.steps[..=idx]);
                if prefix_cache.should_capture(prefix_hash, idx + 1) {
                    if let Some(snap) = PrefixSnapshot::capture_from_world(&world) {
                        let key = PrefixCacheKey {
                            driver_kind,
                            prefix_hash,
                            prefix_len: idx + 1,
                            base_seed,
                            iteration,
                        };
                        prefix_cache.insert(key, snap);
                    } else {
                        world.prefix_cache_eligible = false;
                        bypassed_ineligible = true;
                    }
                }
            }
        }
    }

    if let Some(prefix_cache) = cache {
        prefix_cache.record_scenario_outcome(
            driver_kind,
            given_len,
            reused_given_steps,
            executed_given_steps,
            bypassed_ineligible,
        );
    }

    if let Some(p) = profile {
        p.scenario_timings.push((
            t_sc.elapsed().as_secs_f64(),
            sc_given,
            sc_when,
            sc_then,
            spec.id,
        ));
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
            value_log: world.value_log.format_block(),
        }));
    }

    Ok((scenario_seed, world.value_log))
}

/// Runs a single iteration of `spec` using `registry`, `driver_kind`, `base_seed`, and `iteration`.
pub fn run_scenario_once_with_driver(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iteration: usize,
) -> Result<(), Box<ScenarioFailure>> {
    let (scenario_seed, value_log) =
        run_scenario_once_with_driver_traced(spec, registry, driver_kind, base_seed, iteration)?;
    if configured_trace_enabled() {
        let rec = ScenarioTraceRecord {
            driver: driver_kind.as_str().to_string(),
            scenario_id: spec.id.to_string(),
            file_path: spec.file_path.to_string(),
            scenario_name: spec.scenario_name.to_string(),
            outline_name: spec.outline_name.map(str::to_string),
            example_row: spec.example_row,
            base_seed,
            iteration,
            scenario_seed,
            outcome: "passed".to_string(),
            entries: value_log.entries().to_vec(),
        };
        eprint!("{}", rec.format_terminal());
    }
    Ok(())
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
                value_log: ExecutionValueLog::new().format_block(),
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
    pub value_log: String,
}

impl ScenarioFailureSummary {
    pub(crate) fn from_failure(f: &ScenarioFailure) -> Self {
        Self {
            file_path: f.file_path.to_string(),
            scenario_name: f.scenario_name.to_string(),
            failing_step: format!("{} {}", f.failing_step.kind, f.failing_step.text),
            error: f.error.to_string(),
            repro_seed: f.base_seed,
            iteration: f.iteration,
            value_log: f.value_log.clone(),
        }
    }
}

/// Schema version emitted by `bdd-report --report-json <path>`.
pub const REPORT_JSON_SCHEMA_VERSION: u32 = 1;

/// Machine-readable JSON summary of per-driver [`PrefixCacheStats`].
#[derive(Debug, Clone, Serialize)]
pub struct PrefixCacheStatsJson {
    pub scenarios_total: usize,
    pub scenarios_with_hit: usize,
    pub scenarios_full_given_hit: usize,
    pub scenario_hit_rate_pct: f64,
    pub given_steps_total: usize,
    pub given_steps_reused: usize,
    pub given_steps_executed: usize,
    pub given_step_reuse_pct: f64,
    pub snapshots_stored: usize,
    pub snapshots_bypassed_ineligible: usize,
}

impl From<&PrefixCacheStats> for PrefixCacheStatsJson {
    fn from(st: &PrefixCacheStats) -> Self {
        Self {
            scenarios_total: st.scenarios_total,
            scenarios_with_hit: st.scenarios_with_hit,
            scenarios_full_given_hit: st.scenarios_full_given_hit,
            scenario_hit_rate_pct: (st.scenario_hit_rate_pct() * 100.0).round() / 100.0,
            given_steps_total: st.given_steps_total,
            given_steps_reused: st.given_steps_reused,
            given_steps_executed: st.given_steps_executed,
            given_step_reuse_pct: (st.given_step_reuse_pct() * 100.0).round() / 100.0,
            snapshots_stored: st.snapshots_stored,
            snapshots_bypassed_ineligible: st.snapshots_bypassed_ineligible,
        }
    }
}

/// Machine-readable JSON summary of a single driver's [`SuiteReport`].
#[derive(Debug, Clone, Serialize)]
pub struct DriverReportJson {
    pub driver: String,
    pub ok: bool,
    pub total: usize,
    pub applicable: usize,
    pub supported: usize,
    pub passed: usize,
    pub failed: usize,
    pub ignored: usize,
    pub ignored_known_fail: usize,
    pub ignored_now_passing: usize,
    pub disabled: usize,
    pub unsupported: usize,
    pub not_applicable: usize,
    pub base_seed: u64,
    pub seed_offset: usize,
    pub seed_iterations: usize,
    pub jobs: usize,
    pub cache_mode: String,
    pub elapsed_secs: f64,
    pub prefix_cache_stats: Option<PrefixCacheStatsJson>,
}

/// Machine-readable JSON summary of [`MultiDriverReport`] emitted by `bdd-report --report-json`.
#[derive(Debug, Clone, Serialize)]
pub struct MultiDriverReportJson {
    pub schema_version: u32,
    pub ok: bool,
    pub base_seed: u64,
    pub seed_offset: usize,
    pub seed_iterations: usize,
    pub jobs: usize,
    pub cache_mode: String,
    pub elapsed_secs: f64,
    pub total_unsupported: usize,
    pub total_ignored: usize,
    pub drivers: Vec<DriverReportJson>,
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
    pub seed_offset: usize,
    pub seed_iterations: usize,
    pub elapsed_secs: f64,
    pub jobs: usize,
    pub cache_mode: PrefixCacheMode,
    pub traces: Vec<ScenarioTraceRecord>,
    pub prefix_cache_stats: Option<PrefixCacheStats>,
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

    /// Returns `true` iff this driver reported at least one `@ignore` scenario
    /// (`ignored_total > 0`).
    #[must_use]
    pub const fn has_ignored(&self) -> bool {
        self.ignored_total > 0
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

    /// Builds a deterministic machine-readable JSON DTO for this driver's report.
    #[must_use]
    pub fn to_json_report(&self) -> DriverReportJson {
        DriverReportJson {
            driver: self.driver.as_str().to_string(),
            ok: self.is_ok(),
            total: self.total_scenarios,
            applicable: self.applicable_count(),
            supported: self.supported_count(),
            passed: self.active_passed,
            failed: self.active_failed,
            ignored: self.ignored_total,
            ignored_known_fail: self.ignored_known_fail,
            ignored_now_passing: self.ignored_now_passing,
            disabled: self.disabled_total,
            unsupported: self.unsupported_by_driver,
            not_applicable: self.not_applicable_to_driver,
            base_seed: self.base_seed,
            seed_offset: self.seed_offset,
            seed_iterations: self.seed_iterations,
            jobs: self.jobs,
            cache_mode: self.cache_mode.as_str().to_string(),
            elapsed_secs: (self.elapsed_secs * 1000.0).round() / 1000.0,
            prefix_cache_stats: self
                .prefix_cache_stats
                .as_ref()
                .map(PrefixCacheStatsJson::from),
        }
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
        if self.seed_offset > 0 {
            let _ = writeln!(
                out,
                "  Seed / Iterations:      CHIP_BDD_SEED={} (x{}, offset {}), elapsed {:.2}s",
                self.base_seed, self.seed_iterations, self.seed_offset, self.elapsed_secs
            );
        } else {
            let _ = writeln!(
                out,
                "  Seed / Iterations:      CHIP_BDD_SEED={} (x{}), elapsed {:.2}s",
                self.base_seed, self.seed_iterations, self.elapsed_secs
            );
        }
        let _ = writeln!(
            out,
            "  Concurrency:            jobs={}, cache-mode={}",
            self.jobs, self.cache_mode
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
                    "  [FAIL] {} :: {}\n         Step: {}\n         Err:  {}\n         Repro: CHIP_BDD_DRIVER={} CHIP_BDD_SEED={} (iter {})\n         Value Log:\n{}",
                    f.file_path,
                    f.scenario_name,
                    f.failing_step,
                    f.error,
                    self.driver,
                    f.repro_seed,
                    f.iteration,
                    f.value_log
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
        if self.seed_offset > 0 {
            let _ = writeln!(
                out,
                "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`, `offset={}`) · _Concurrency:_ `jobs={}`, `cache-mode={}` · _Elapsed:_ `{:.2}s`",
                self.base_seed,
                self.seed_iterations,
                self.seed_offset,
                self.jobs,
                self.cache_mode,
                self.elapsed_secs
            );
        } else {
            let _ = writeln!(
                out,
                "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`) · _Concurrency:_ `jobs={}`, `cache-mode={}` · _Elapsed:_ `{:.2}s`",
                self.base_seed, self.seed_iterations, self.jobs, self.cache_mode, self.elapsed_secs
            );
        }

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
    pub seed_offset: usize,
    pub seed_iterations: usize,
    pub elapsed_secs: f64,
    pub jobs: usize,
    pub cache_mode: PrefixCacheMode,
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

    /// Returns `true` iff any included driver report has `ignored_total > 0`.
    #[must_use]
    pub fn has_ignored(&self) -> bool {
        self.reports.iter().any(SuiteReport::has_ignored)
    }

    /// Returns the total count of `@ignore` scenarios across all included drivers.
    #[must_use]
    pub fn total_ignored(&self) -> usize {
        self.reports.iter().map(|r| r.ignored_total).sum()
    }

    /// Builds a deterministic machine-readable JSON summary suitable for `bdd-report --report-json`.
    #[must_use]
    pub fn to_json_report(&self) -> MultiDriverReportJson {
        MultiDriverReportJson {
            schema_version: REPORT_JSON_SCHEMA_VERSION,
            ok: self.is_ok(),
            base_seed: self.base_seed,
            seed_offset: self.seed_offset,
            seed_iterations: self.seed_iterations,
            jobs: self.jobs,
            cache_mode: self.cache_mode.as_str().to_string(),
            elapsed_secs: (self.elapsed_secs * 1000.0).round() / 1000.0,
            total_unsupported: self.total_unsupported(),
            total_ignored: self.total_ignored(),
            drivers: self
                .reports
                .iter()
                .map(SuiteReport::to_json_report)
                .collect(),
        }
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
        if self.seed_offset > 0 {
            let _ = writeln!(
                out,
                "  Seed / Iterations: CHIP_BDD_SEED={} (x{}, offset {}), total elapsed {:.2}s",
                self.base_seed, self.seed_iterations, self.seed_offset, self.elapsed_secs
            );
        } else {
            let _ = writeln!(
                out,
                "  Seed / Iterations: CHIP_BDD_SEED={} (x{}), total elapsed {:.2}s",
                self.base_seed, self.seed_iterations, self.elapsed_secs
            );
        }
        let _ = writeln!(
            out,
            "  Concurrency:       jobs={}, cache-mode={}",
            self.jobs, self.cache_mode
        );
        if !self.reports.is_empty() {
            let per_driver: Vec<String> = self
                .reports
                .iter()
                .map(|r| format!("{}={:.2}s", r.driver.as_str(), r.elapsed_secs))
                .collect();
            let _ = writeln!(out, "  Driver elapsed:    {}", per_driver.join(", "));
        }
        for r in &self.reports {
            if let Some(st) = &r.prefix_cache_stats {
                let _ = writeln!(
                    out,
                    "  Prefix cache [{:<10}]: {:.1}% scenario hit ({}/{}), {:.1}% Given steps reused ({}/{}), {} snapshots ({} bypassed)",
                    r.driver.as_str(),
                    st.scenario_hit_rate_pct(),
                    st.scenarios_with_hit,
                    st.scenarios_total,
                    st.given_step_reuse_pct(),
                    st.given_steps_reused,
                    st.given_steps_total,
                    st.snapshots_stored,
                    st.snapshots_bypassed_ineligible,
                );
            }
        }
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
        if self.seed_offset > 0 {
            let _ = writeln!(
                out,
                "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`, `offset={}`) · _Concurrency:_ `jobs={}`, `cache-mode={}` · _Total Elapsed:_ `{:.2}s`",
                self.base_seed,
                self.seed_iterations,
                self.seed_offset,
                self.jobs,
                self.cache_mode,
                self.elapsed_secs
            );
        } else {
            let _ = writeln!(
                out,
                "\n_Seed:_ `CHIP_BDD_SEED={}` (`CHIP_BDD_SEEDS={}`) · _Concurrency:_ `jobs={}`, `cache-mode={}` · _Total Elapsed:_ `{:.2}s`",
                self.base_seed, self.seed_iterations, self.jobs, self.cache_mode, self.elapsed_secs
            );
        }

        for r in &self.reports {
            r.append_markdown_details(&mut out);
        }
        out
    }
}

/// Runs `scenarios` with `registry` on `driver_kind`, optionally capturing per-scenario
/// [`ScenarioTraceRecord`] logs for `--trace` / `--trace-json` and toggling per-backend
/// [`PrefixSnapshot`] caching (single-threaded backward-compatible entrypoint).
#[must_use]
pub fn run_suite_report_for_driver_with_options(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iterations: usize,
    capture_trace: bool,
    use_prefix_cache: bool,
) -> SuiteReport {
    let cache_mode = if use_prefix_cache {
        PrefixCacheMode::PerThread
    } else {
        PrefixCacheMode::Off
    };
    run_suite_report_for_driver_with_run_options(
        scenarios,
        registry,
        driver_kind,
        base_seed,
        iterations,
        RunOptions {
            capture_trace,
            jobs: 1,
            cache_mode,
            seed_offset: 0,
        },
    )
}

/// Runs `scenarios` with `registry` on `driver_kind`, optionally capturing per-scenario
/// [`ScenarioTraceRecord`] logs for `--trace` / `--trace-json`.
#[must_use]
pub fn run_suite_report_for_driver_with_trace(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iterations: usize,
    capture_trace: bool,
) -> SuiteReport {
    run_suite_report_for_driver_with_options(
        scenarios,
        registry,
        driver_kind,
        base_seed,
        iterations,
        capture_trace,
        configured_prefix_cache_enabled(),
    )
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
    run_suite_report_for_driver_with_trace(
        scenarios,
        registry,
        driver_kind,
        base_seed,
        iterations,
        false,
    )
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

/// Runs `scenarios` across every driver in `selection`, optionally capturing per-scenario traces
/// and toggling per-backend [`PrefixSnapshot`] caching (single-threaded backward-compatible
/// entrypoint).
#[must_use]
pub fn run_multi_driver_suite_report_with_options(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    selection: DriverSelection,
    base_seed: u64,
    iterations: usize,
    capture_trace: bool,
    use_prefix_cache: bool,
) -> MultiDriverReport {
    let cache_mode = if use_prefix_cache {
        PrefixCacheMode::PerThread
    } else {
        PrefixCacheMode::Off
    };
    run_multi_driver_suite_report_with_run_options(
        scenarios,
        registry,
        selection,
        base_seed,
        iterations,
        RunOptions {
            capture_trace,
            jobs: 1,
            cache_mode,
            seed_offset: 0,
        },
    )
}

/// Runs `scenarios` across every driver in `selection`, optionally capturing per-scenario traces.
#[must_use]
pub fn run_multi_driver_suite_report_with_trace(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    selection: DriverSelection,
    base_seed: u64,
    iterations: usize,
    capture_trace: bool,
) -> MultiDriverReport {
    run_multi_driver_suite_report_with_options(
        scenarios,
        registry,
        selection,
        base_seed,
        iterations,
        capture_trace,
        configured_prefix_cache_enabled(),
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
    run_multi_driver_suite_report_with_trace(
        scenarios, registry, selection, base_seed, iterations, false,
    )
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`] and `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS`, with explicit trace and prefix-cache
/// toggles.
#[must_use]
pub fn run_default_multi_driver_report_with_options(
    selection: DriverSelection,
    capture_trace: bool,
    use_prefix_cache: bool,
) -> MultiDriverReport {
    let registry = build_default_registry();
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    run_multi_driver_suite_report_with_options(
        catalog::ALL_SCENARIOS,
        &registry,
        selection,
        base_seed,
        iterations,
        capture_trace,
        use_prefix_cache,
    )
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`] and `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS`, optionally capturing per-scenario
/// execution value traces.
#[must_use]
pub fn run_default_multi_driver_report_with_trace(
    selection: DriverSelection,
    capture_trace: bool,
) -> MultiDriverReport {
    run_default_multi_driver_report_with_options(
        selection,
        capture_trace,
        configured_prefix_cache_enabled(),
    )
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`] and `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS`.
#[must_use]
pub fn run_default_multi_driver_report(selection: DriverSelection) -> MultiDriverReport {
    run_default_multi_driver_report_with_trace(selection, false)
}
