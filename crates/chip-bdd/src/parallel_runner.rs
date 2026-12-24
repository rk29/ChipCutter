//! Multi-threaded BDD suite execution & pluggable prefix-cache scheduling (`parallel_runner`).
//!
//! Uses only Rust standard library synchronization primitives (`std::thread::scope`,
//! `AtomicUsize`, `Arc`, `RwLock`, `Mutex`) to execute `ScenarioSpec` slices concurrently across
//! `--jobs <N>` worker threads while preserving:
//!
//! 1. **Strict per-driver isolation:** each `DriverKind` runs in its own isolated phase and never
//!    shares `PrefixSnapshot` entries with any other driver.
//! 2. **100% deterministic output ordering:** every worker tags outcomes and traces with the
//!    scenario's catalog index (`spec_idx: usize`) and sorts aggregated outputs by `spec_idx`
//!    before populating [`SuiteReport`], yielding identical failure lists, disabled/ignored lists,
//!    and `--trace-json` ordering regardless of thread scheduling.
//! 3. **Deterministic per-scenario seeding:** preserves `GenCtx::for_prefix` +
//!    `GenCtx::reseed_for_scenario_tail` (cache enabled) and `GenCtx::for_scenario` (cache off)
//!    independently of worker assignment.
//! 4. **Thread-local `GuiDriver` confinement:** every `BddWorld` and `GuiDriver` is constructed
//!    and dropped strictly on its executing worker thread.

use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashSet},
    num::NonZeroUsize,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

use crate::{
    DriverProfileAccum, MultiDriverReport, ScenarioFailure, ScenarioFailureSummary,
    ScenarioOutcome, SuiteReport,
    catalog::ALL_SCENARIOS,
    configured_profile_enabled,
    driver::{DriverKind, DriverSelection},
    gen_ctx::{GenCtx, configured_base_seed, configured_seed_iterations, configured_seed_offset},
    prefix_cache::{
        ActivePrefixCache, DEFAULT_MAX_ENTRIES_PER_BACKEND, DEFAULT_PREFIX_CACHE_MODE, PrefixCache,
        PrefixCacheMode, PrefixCacheStats, SharedPrefixCache, compute_shared_prefixes,
        configured_prefix_cache_mode, hash_given_prefix,
    },
    registry::{ExecutionMode, ScenarioSpec, StepError, StepKind, StepRegistry, StepSpec},
    run_scenario_once_with_driver_traced_profiled,
    steps::build_default_registry,
    trace::{ExecutionValueLog, ScenarioTraceRecord},
};

/// Default upper cap for worker threads in `bdd-report` (empirically validated in Phase 51).
pub const DEFAULT_BDD_JOBS: usize = 4;

/// Maximum recursive `Given`-prefix depth considered when refining oversized prefix partitions.
const MAX_PARTITION_PREFIX_DEPTH: usize = 4;

/// Maximum singleton scenarios bundled into one work-stealing chunk in `prefix-partitioned` mode.
const MAX_SINGLETON_CHUNK_SIZE: usize = 8;

/// Returns the default worker count for `bdd-report`, clamped to available hardware parallelism.
#[must_use]
pub fn default_bdd_jobs() -> usize {
    std::thread::available_parallelism()
        .map(NonZeroUsize::get)
        .unwrap_or(1)
        .clamp(1, DEFAULT_BDD_JOBS.max(1))
}

/// Parses a positive integer `--jobs` / `CHIP_BDD_JOBS` value (`>= 1`).
pub fn parse_jobs_str(raw: &str) -> Result<usize, String> {
    let trimmed = raw.trim();
    match trimmed.parse::<usize>() {
        Ok(n) if n >= 1 => Ok(n),
        Ok(_) => Err("invalid jobs value `0` (must be an integer >= 1)".to_string()),
        Err(_) => Err(format!(
            "invalid jobs value `{trimmed}` (expected a positive integer >= 1)"
        )),
    }
}

/// Resolves the configured worker thread count from `CHIP_BDD_JOBS`, falling back to
/// [`default_bdd_jobs()`].
pub fn configured_jobs() -> Result<usize, String> {
    match std::env::var("CHIP_BDD_JOBS") {
        Ok(raw) if !raw.trim().is_empty() => parse_jobs_str(&raw),
        _ => Ok(default_bdd_jobs()),
    }
}

/// Execution options controlling tracing, worker concurrency, prefix-cache strategy, and seed
/// iteration offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunOptions {
    pub capture_trace: bool,
    pub jobs: usize,
    pub cache_mode: PrefixCacheMode,
    /// Starting seed iteration index (`iteration = seed_offset + local_idx`).
    pub seed_offset: usize,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            capture_trace: false,
            jobs: default_bdd_jobs(),
            cache_mode: DEFAULT_PREFIX_CACHE_MODE,
            seed_offset: 0,
        }
    }
}

impl RunOptions {
    /// Returns options normalized so `jobs >= 1`.
    #[must_use]
    pub const fn normalized(self) -> Self {
        Self {
            jobs: if self.jobs == 0 { 1 } else { self.jobs },
            ..self
        }
    }

    /// Resolves defaults from environment variables (`CHIP_BDD_JOBS`, `CHIP_BDD_CACHE_MODE`,
    /// `CHIP_BDD_PREFIX_CACHE`, `CHIP_BDD_SEED_OFFSET`) with the requested trace flag.
    pub fn from_env(capture_trace: bool) -> Result<Self, String> {
        Ok(Self {
            capture_trace,
            jobs: configured_jobs()?,
            cache_mode: configured_prefix_cache_mode()?,
            seed_offset: configured_seed_offset(),
        })
    }
}

struct ScenarioExecResult {
    spec_idx: usize,
    kind: ScenarioResultKind,
    traces: Vec<ScenarioTraceRecord>,
}

enum ScenarioResultKind {
    Disabled { label: String },
    ActivePassed,
    ActiveFailed(ScenarioFailureSummary),
    IgnoredKnownFail(ScenarioFailureSummary),
    IgnoredNowPassing { label: String },
    UnsupportedByDriver,
    NotApplicableToDriver,
}

struct WorkerOutput {
    results: Vec<ScenarioExecResult>,
    profile: Option<DriverProfileAccum>,
    local_cache_stats: Option<PrefixCacheStats>,
}

fn leading_given_len(spec: &ScenarioSpec) -> usize {
    spec.steps
        .iter()
        .take_while(|s| s.kind == StepKind::Given)
        .count()
}

fn split_bucket_recursively(
    scenarios: &[ScenarioSpec],
    indices: Vec<usize>,
    depth: usize,
    max_bucket_size: usize,
    hard_chunk_size: usize,
    out: &mut Vec<Vec<usize>>,
) {
    if indices.is_empty() {
        return;
    }
    if indices.len() <= max_bucket_size || depth >= MAX_PARTITION_PREFIX_DEPTH {
        if indices.len() > hard_chunk_size {
            for chunk in indices.chunks(hard_chunk_size) {
                out.push(chunk.to_vec());
            }
        } else {
            out.push(indices);
        }
        return;
    }

    let next_depth = depth + 1;
    let mut sub_buckets: BTreeMap<Option<u64>, Vec<usize>> = BTreeMap::new();
    for idx in &indices {
        let spec = &scenarios[*idx];
        let given_len = leading_given_len(spec);
        let key = if given_len >= next_depth {
            Some(hash_given_prefix(&spec.steps[..next_depth]))
        } else {
            None
        };
        sub_buckets.entry(key).or_default().push(*idx);
    }

    if sub_buckets.len() <= 1 {
        if indices.len() > hard_chunk_size {
            for chunk in indices.chunks(hard_chunk_size) {
                out.push(chunk.to_vec());
            }
        } else {
            out.push(indices);
        }
        return;
    }

    for sub in sub_buckets.into_values() {
        split_bucket_recursively(
            scenarios,
            sub,
            next_depth,
            max_bucket_size,
            hard_chunk_size,
            out,
        );
    }
}

/// Partitions `scenarios` into prefix-coherent work buckets for [`PrefixCacheMode::PrefixPartitioned`].
///
/// Scenarios sharing a leading `Given` prefix are co-located in the same partition so each worker
/// achieves near-sequential prefix-cache hit rates with zero cross-thread lock contention.
/// Oversized root buckets are refined recursively by deeper `Given` prefixes (`2..=4`) so large
/// shared roots do not create tail stragglers, singletons are grouped into compact work-stealing
/// chunks, and partitions are sorted largest-bucket-first (LPT) with deterministic tie-breaking.
#[must_use]
pub(crate) fn build_prefix_partitions(
    scenarios: &[ScenarioSpec],
    workers: usize,
) -> Vec<Vec<usize>> {
    if scenarios.is_empty() {
        return Vec::new();
    }

    let effective_workers = workers.max(1);
    let max_bucket_size = (scenarios.len() / (effective_workers * 3)).max(16);
    let hard_chunk_size = (scenarios.len() / (effective_workers * 2)).max(24);

    let mut root_buckets: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    let mut no_given: Vec<usize> = Vec::new();

    for (idx, spec) in scenarios.iter().enumerate() {
        if leading_given_len(spec) > 0 {
            let root_hash = hash_given_prefix(&spec.steps[..1]);
            root_buckets.entry(root_hash).or_default().push(idx);
        } else {
            no_given.push(idx);
        }
    }

    let mut refined: Vec<Vec<usize>> = Vec::new();
    let mut singletons: Vec<usize> = no_given;

    for bucket in root_buckets.into_values() {
        if bucket.len() == 1 {
            singletons.extend(bucket);
        } else {
            split_bucket_recursively(
                scenarios,
                bucket,
                1,
                max_bucket_size,
                hard_chunk_size,
                &mut refined,
            );
        }
    }

    let mut partitions: Vec<Vec<usize>> = Vec::with_capacity(refined.len() + singletons.len());
    for bucket in refined {
        if bucket.len() == 1 {
            singletons.extend(bucket);
        } else if !bucket.is_empty() {
            partitions.push(bucket);
        }
    }

    singletons.sort_unstable();
    let singleton_chunk =
        (singletons.len() / (effective_workers * 2)).clamp(1, MAX_SINGLETON_CHUNK_SIZE);
    for chunk in singletons.chunks(singleton_chunk) {
        partitions.push(chunk.to_vec());
    }

    partitions.sort_by_key(|bucket| (Reverse(bucket.len()), bucket.first().copied().unwrap_or(0)));
    partitions
}

/// Builds a round-robin dispatch order across distinct root `Given` prefixes for
/// [`PrefixCacheMode::SharedArc`] so concurrent workers warm distinct shared prefixes
/// simultaneously instead of racing on the same cold prefix.
#[must_use]
pub(crate) fn build_shared_arc_dispatch_order(scenarios: &[ScenarioSpec]) -> Vec<usize> {
    if scenarios.is_empty() {
        return Vec::new();
    }

    let mut groups_map: BTreeMap<Option<u64>, Vec<usize>> = BTreeMap::new();
    for (idx, spec) in scenarios.iter().enumerate() {
        let key = if leading_given_len(spec) > 0 {
            Some(hash_given_prefix(&spec.steps[..1]))
        } else {
            None
        };
        groups_map.entry(key).or_default().push(idx);
    }

    let mut groups: Vec<Vec<usize>> = groups_map.into_values().collect();
    groups.sort_by_key(|g| (Reverse(g.len()), g.first().copied().unwrap_or(0)));

    let max_len = groups.iter().map(Vec::len).max().unwrap_or(0);
    let mut order = Vec::with_capacity(scenarios.len());
    for layer in 0..max_len {
        for group in &groups {
            if let Some(&idx) = group.get(layer) {
                order.push(idx);
            }
        }
    }
    order
}

#[allow(clippy::too_many_arguments)]
fn execute_scenario_collecting_traces(
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    seed_offset: usize,
    iterations: usize,
    capture_trace: bool,
    traces: &mut Vec<ScenarioTraceRecord>,
    mut profile: Option<&mut DriverProfileAccum>,
    mut cache: Option<&mut ActivePrefixCache<'_>>,
) -> Result<ScenarioOutcome, Box<ScenarioFailure>> {
    let mode = match spec.execution_mode_from_tags() {
        Ok(m) => m,
        Err(msg) => {
            let gen_ctx = GenCtx::for_scenario(spec.id, base_seed, seed_offset);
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
                iteration: seed_offset,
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
    for local_idx in 0..total_iters {
        let iteration = seed_offset.saturating_add(local_idx);
        match run_scenario_once_with_driver_traced_profiled(
            spec,
            registry,
            driver_kind,
            base_seed,
            iteration,
            profile.as_deref_mut(),
            cache.as_deref_mut(),
        ) {
            Ok((scenario_seed, value_log)) => {
                if capture_trace {
                    traces.push(ScenarioTraceRecord {
                        driver: driver_kind.as_str().to_string(),
                        scenario_id: spec.id.to_string(),
                        file_path: spec.file_path.to_string(),
                        scenario_name: spec.scenario_name.to_string(),
                        outline_name: spec.outline_name.map(str::to_string),
                        example_row: spec.example_row,
                        base_seed,
                        iteration,
                        scenario_seed,
                        outcome: if mode == ExecutionMode::Ignored {
                            "ignored_now_passing".to_string()
                        } else {
                            "passed".to_string()
                        },
                        entries: value_log.entries().to_vec(),
                    });
                }
            }
            Err(failure) => {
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

#[allow(clippy::too_many_arguments)]
fn run_indexed_scenario(
    spec_idx: usize,
    spec: &ScenarioSpec,
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    seed_offset: usize,
    total_iters: usize,
    capture_trace: bool,
    profile: Option<&mut DriverProfileAccum>,
    cache: Option<&mut ActivePrefixCache<'_>>,
) -> ScenarioExecResult {
    let label = format!("{} :: {}", spec.file_path, spec.scenario_name);
    let mut traces = Vec::new();
    let kind = match spec.execution_mode_from_tags() {
        Ok(ExecutionMode::Disabled) => ScenarioResultKind::Disabled { label },
        Ok(ExecutionMode::Ignored) => {
            match execute_scenario_collecting_traces(
                spec,
                registry,
                driver_kind,
                base_seed,
                seed_offset,
                total_iters,
                capture_trace,
                &mut traces,
                profile,
                cache,
            ) {
                Ok(ScenarioOutcome::UnsupportedByDriver { .. }) => {
                    ScenarioResultKind::UnsupportedByDriver
                }
                Ok(ScenarioOutcome::NotApplicableToDriver { .. }) => {
                    ScenarioResultKind::NotApplicableToDriver
                }
                Ok(ScenarioOutcome::IgnoredFailed(failure)) => {
                    ScenarioResultKind::IgnoredKnownFail(ScenarioFailureSummary::from_failure(
                        &failure,
                    ))
                }
                Ok(ScenarioOutcome::IgnoredNowPassing | ScenarioOutcome::Passed) => {
                    ScenarioResultKind::IgnoredNowPassing { label }
                }
                Err(failure) => {
                    ScenarioResultKind::ActiveFailed(ScenarioFailureSummary::from_failure(&failure))
                }
            }
        }
        Ok(ExecutionMode::Active) => {
            match execute_scenario_collecting_traces(
                spec,
                registry,
                driver_kind,
                base_seed,
                seed_offset,
                total_iters,
                capture_trace,
                &mut traces,
                profile,
                cache,
            ) {
                Ok(ScenarioOutcome::UnsupportedByDriver { .. }) => {
                    ScenarioResultKind::UnsupportedByDriver
                }
                Ok(ScenarioOutcome::NotApplicableToDriver { .. }) => {
                    ScenarioResultKind::NotApplicableToDriver
                }
                Ok(_) => ScenarioResultKind::ActivePassed,
                Err(failure) => {
                    ScenarioResultKind::ActiveFailed(ScenarioFailureSummary::from_failure(&failure))
                }
            }
        }
        Err(err) => ScenarioResultKind::ActiveFailed(ScenarioFailureSummary {
            file_path: spec.file_path.to_string(),
            scenario_name: spec.scenario_name.to_string(),
            failing_step: "<lifecycle tag validation>".to_string(),
            error: err,
            repro_seed: base_seed,
            iteration: seed_offset,
            value_log: ExecutionValueLog::new().format_block(),
        }),
    };

    ScenarioExecResult {
        spec_idx,
        kind,
        traces,
    }
}

fn fold_results_into_report(report: &mut SuiteReport, mut results: Vec<ScenarioExecResult>) {
    results.sort_unstable_by_key(|r| r.spec_idx);
    for res in results {
        report.traces.extend(res.traces);
        match res.kind {
            ScenarioResultKind::Disabled { label } => {
                report.disabled_total += 1;
                report.disabled_names.push(label);
            }
            ScenarioResultKind::ActivePassed => {
                report.active_passed += 1;
            }
            ScenarioResultKind::ActiveFailed(summary) => {
                report.active_failed += 1;
                report.active_failures.push(summary);
            }
            ScenarioResultKind::IgnoredKnownFail(summary) => {
                report.ignored_total += 1;
                report.ignored_known_fail += 1;
                report.ignored_known_failures.push(summary);
            }
            ScenarioResultKind::IgnoredNowPassing { label } => {
                report.ignored_total += 1;
                report.ignored_now_passing += 1;
                report.ignored_passing_names.push(label);
            }
            ScenarioResultKind::UnsupportedByDriver => {
                report.unsupported_by_driver += 1;
            }
            ScenarioResultKind::NotApplicableToDriver => {
                report.not_applicable_to_driver += 1;
            }
        }
    }
}

/// Runs `scenarios` with `registry` on `driver_kind` honoring full [`RunOptions`] (`jobs`,
/// `cache_mode`, `capture_trace`) with strictly deterministic catalog-sorted report and trace
/// output.
#[must_use]
pub fn run_suite_report_for_driver_with_run_options(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    driver_kind: DriverKind,
    base_seed: u64,
    iterations: usize,
    options: RunOptions,
) -> SuiteReport {
    let opts = options.normalized();
    let t_start = Instant::now();
    let total_iters = iterations.max(1);
    let profile_enabled = configured_profile_enabled();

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
        seed_offset: opts.seed_offset,
        seed_iterations: total_iters,
        elapsed_secs: 0.0,
        jobs: opts.jobs,
        cache_mode: opts.cache_mode,
        traces: Vec::new(),
        prefix_cache_stats: None,
    };

    if scenarios.is_empty() {
        report.elapsed_secs = t_start.elapsed().as_secs_f64();
        if opts.cache_mode.is_enabled() {
            report.prefix_cache_stats = Some(PrefixCacheStats::default());
        }
        return report;
    }

    if opts.jobs <= 1 {
        let mut profile = profile_enabled.then(DriverProfileAccum::default);
        let mut results = Vec::with_capacity(scenarios.len());
        match opts.cache_mode {
            PrefixCacheMode::Off => {
                for (spec_idx, spec) in scenarios.iter().enumerate() {
                    results.push(run_indexed_scenario(
                        spec_idx,
                        spec,
                        registry,
                        driver_kind,
                        base_seed,
                        opts.seed_offset,
                        total_iters,
                        opts.capture_trace,
                        profile.as_mut(),
                        None,
                    ));
                }
            }
            PrefixCacheMode::PerThread | PrefixCacheMode::PrefixPartitioned => {
                let mut local_cache = PrefixCache::for_suite(scenarios);
                let mut active = ActivePrefixCache::Local(&mut local_cache);
                for (spec_idx, spec) in scenarios.iter().enumerate() {
                    results.push(run_indexed_scenario(
                        spec_idx,
                        spec,
                        registry,
                        driver_kind,
                        base_seed,
                        opts.seed_offset,
                        total_iters,
                        opts.capture_trace,
                        profile.as_mut(),
                        Some(&mut active),
                    ));
                }
                report.prefix_cache_stats = Some(local_cache.stats(driver_kind));
            }
            PrefixCacheMode::SharedArc => {
                let shared_cache = SharedPrefixCache::for_suite(scenarios);
                let mut active = ActivePrefixCache::Shared(&shared_cache);
                for (spec_idx, spec) in scenarios.iter().enumerate() {
                    results.push(run_indexed_scenario(
                        spec_idx,
                        spec,
                        registry,
                        driver_kind,
                        base_seed,
                        opts.seed_offset,
                        total_iters,
                        opts.capture_trace,
                        profile.as_mut(),
                        Some(&mut active),
                    ));
                }
                report.prefix_cache_stats = Some(shared_cache.stats(driver_kind));
            }
        }
        fold_results_into_report(&mut report, results);
        report.elapsed_secs = t_start.elapsed().as_secs_f64();
        if let Some(p) = profile {
            p.print_summary(driver_kind, report.elapsed_secs);
        }
        return report;
    }

    let worker_count = opts.jobs.min(scenarios.len()).max(1);
    let shared_prefixes: Option<Arc<HashSet<(u64, usize)>>> = opts
        .cache_mode
        .is_enabled()
        .then(|| Arc::new(compute_shared_prefixes(scenarios)));

    let mut all_results = Vec::with_capacity(scenarios.len());
    let mut merged_profile = profile_enabled.then(DriverProfileAccum::default);

    match opts.cache_mode {
        PrefixCacheMode::Off => {
            let cursor = AtomicUsize::new(0);
            let outputs = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(worker_count);
                for _ in 0..worker_count {
                    handles.push(scope.spawn(|| {
                        let mut local_results = Vec::new();
                        let mut local_profile = profile_enabled.then(DriverProfileAccum::default);
                        loop {
                            let spec_idx = cursor.fetch_add(1, Ordering::Relaxed);
                            if spec_idx >= scenarios.len() {
                                break;
                            }
                            local_results.push(run_indexed_scenario(
                                spec_idx,
                                &scenarios[spec_idx],
                                registry,
                                driver_kind,
                                base_seed,
                                opts.seed_offset,
                                total_iters,
                                opts.capture_trace,
                                local_profile.as_mut(),
                                None,
                            ));
                        }
                        WorkerOutput {
                            results: local_results,
                            profile: local_profile,
                            local_cache_stats: None,
                        }
                    }));
                }
                join_workers(handles)
            });
            for out in outputs {
                all_results.extend(out.results);
                if let (Some(dst), Some(src)) = (merged_profile.as_mut(), out.profile) {
                    dst.merge(src);
                }
            }
        }
        PrefixCacheMode::PerThread => {
            let cursor = AtomicUsize::new(0);
            let shared_ref = shared_prefixes.as_ref();
            let outputs = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(worker_count);
                for _ in 0..worker_count {
                    let cursor_ref = &cursor;
                    let prefix_index = shared_ref.map(Arc::clone);
                    handles.push(scope.spawn(move || {
                        let mut local_results = Vec::new();
                        let mut local_profile = profile_enabled.then(DriverProfileAccum::default);
                        let mut local_cache = match prefix_index {
                            Some(idx) => PrefixCache::with_shared_prefixes(
                                idx,
                                DEFAULT_MAX_ENTRIES_PER_BACKEND,
                            ),
                            None => PrefixCache::default(),
                        };
                        let mut active = ActivePrefixCache::Local(&mut local_cache);
                        loop {
                            let spec_idx = cursor_ref.fetch_add(1, Ordering::Relaxed);
                            if spec_idx >= scenarios.len() {
                                break;
                            }
                            local_results.push(run_indexed_scenario(
                                spec_idx,
                                &scenarios[spec_idx],
                                registry,
                                driver_kind,
                                base_seed,
                                opts.seed_offset,
                                total_iters,
                                opts.capture_trace,
                                local_profile.as_mut(),
                                Some(&mut active),
                            ));
                        }
                        let stats = local_cache.stats(driver_kind);
                        WorkerOutput {
                            results: local_results,
                            profile: local_profile,
                            local_cache_stats: Some(stats),
                        }
                    }));
                }
                join_workers(handles)
            });
            let mut merged_stats = PrefixCacheStats::default();
            for out in outputs {
                all_results.extend(out.results);
                if let (Some(dst), Some(src)) = (merged_profile.as_mut(), out.profile) {
                    dst.merge(src);
                }
                if let Some(st) = out.local_cache_stats {
                    merged_stats.merge(&st);
                }
            }
            report.prefix_cache_stats = Some(merged_stats);
        }
        PrefixCacheMode::PrefixPartitioned => {
            let partitions = build_prefix_partitions(scenarios, worker_count);
            let cursor = AtomicUsize::new(0);
            let shared_ref = shared_prefixes.as_ref();
            let active_workers = worker_count.min(partitions.len()).max(1);
            let outputs = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(active_workers);
                for _ in 0..active_workers {
                    let cursor_ref = &cursor;
                    let prefix_index = shared_ref.map(Arc::clone);
                    let partitions_ref = &partitions;
                    handles.push(scope.spawn(move || {
                        let mut local_results = Vec::new();
                        let mut local_profile = profile_enabled.then(DriverProfileAccum::default);
                        let mut local_cache = match prefix_index {
                            Some(idx) => PrefixCache::with_shared_prefixes(
                                idx,
                                DEFAULT_MAX_ENTRIES_PER_BACKEND,
                            ),
                            None => PrefixCache::default(),
                        };
                        let mut active = ActivePrefixCache::Local(&mut local_cache);
                        loop {
                            let part_idx = cursor_ref.fetch_add(1, Ordering::Relaxed);
                            let Some(bucket) = partitions_ref.get(part_idx) else {
                                break;
                            };
                            for &spec_idx in bucket {
                                local_results.push(run_indexed_scenario(
                                    spec_idx,
                                    &scenarios[spec_idx],
                                    registry,
                                    driver_kind,
                                    base_seed,
                                    opts.seed_offset,
                                    total_iters,
                                    opts.capture_trace,
                                    local_profile.as_mut(),
                                    Some(&mut active),
                                ));
                            }
                        }
                        let stats = local_cache.stats(driver_kind);
                        WorkerOutput {
                            results: local_results,
                            profile: local_profile,
                            local_cache_stats: Some(stats),
                        }
                    }));
                }
                join_workers(handles)
            });
            let mut merged_stats = PrefixCacheStats::default();
            for out in outputs {
                all_results.extend(out.results);
                if let (Some(dst), Some(src)) = (merged_profile.as_mut(), out.profile) {
                    dst.merge(src);
                }
                if let Some(st) = out.local_cache_stats {
                    merged_stats.merge(&st);
                }
            }
            report.prefix_cache_stats = Some(merged_stats);
        }
        PrefixCacheMode::SharedArc => {
            let dispatch_order = build_shared_arc_dispatch_order(scenarios);
            let shared_cache = match shared_prefixes {
                Some(idx) => {
                    SharedPrefixCache::with_shared_prefixes(idx, DEFAULT_MAX_ENTRIES_PER_BACKEND)
                }
                None => SharedPrefixCache::default(),
            };
            let cursor = AtomicUsize::new(0);
            let outputs = std::thread::scope(|scope| {
                let mut handles = Vec::with_capacity(worker_count);
                for _ in 0..worker_count {
                    let cursor_ref = &cursor;
                    let cache_ref = &shared_cache;
                    let order_ref = &dispatch_order;
                    handles.push(scope.spawn(move || {
                        let mut local_results = Vec::new();
                        let mut local_profile = profile_enabled.then(DriverProfileAccum::default);
                        let mut active = ActivePrefixCache::Shared(cache_ref);
                        loop {
                            let slot = cursor_ref.fetch_add(1, Ordering::Relaxed);
                            let Some(&spec_idx) = order_ref.get(slot) else {
                                break;
                            };
                            local_results.push(run_indexed_scenario(
                                spec_idx,
                                &scenarios[spec_idx],
                                registry,
                                driver_kind,
                                base_seed,
                                opts.seed_offset,
                                total_iters,
                                opts.capture_trace,
                                local_profile.as_mut(),
                                Some(&mut active),
                            ));
                        }
                        WorkerOutput {
                            results: local_results,
                            profile: local_profile,
                            local_cache_stats: None,
                        }
                    }));
                }
                join_workers(handles)
            });
            for out in outputs {
                all_results.extend(out.results);
                if let (Some(dst), Some(src)) = (merged_profile.as_mut(), out.profile) {
                    dst.merge(src);
                }
            }
            report.prefix_cache_stats = Some(shared_cache.stats(driver_kind));
        }
    }

    fold_results_into_report(&mut report, all_results);
    report.elapsed_secs = t_start.elapsed().as_secs_f64();
    if let Some(p) = merged_profile {
        p.print_summary(driver_kind, report.elapsed_secs);
    }
    report
}

fn join_workers(
    handles: Vec<std::thread::ScopedJoinHandle<'_, WorkerOutput>>,
) -> Vec<WorkerOutput> {
    let mut outputs = Vec::with_capacity(handles.len());
    for handle in handles {
        match handle.join() {
            Ok(out) => outputs.push(out),
            Err(payload) => std::panic::resume_unwind(payload),
        }
    }
    outputs
}

/// Runs `scenarios` across every driver in `selection` using [`RunOptions`] (one isolated
/// `DriverKind` bucket at a time).
#[must_use]
pub fn run_multi_driver_suite_report_with_run_options(
    scenarios: &[ScenarioSpec],
    registry: &StepRegistry,
    selection: DriverSelection,
    base_seed: u64,
    iterations: usize,
    options: RunOptions,
) -> MultiDriverReport {
    let opts = options.normalized();
    let t_start = Instant::now();
    let total_iters = iterations.max(1);
    let reports = selection
        .drivers()
        .into_iter()
        .map(|driver| {
            run_suite_report_for_driver_with_run_options(
                scenarios,
                registry,
                driver,
                base_seed,
                total_iters,
                opts,
            )
        })
        .collect();
    MultiDriverReport {
        reports,
        base_seed,
        seed_offset: opts.seed_offset,
        seed_iterations: total_iters,
        elapsed_secs: t_start.elapsed().as_secs_f64(),
        jobs: opts.jobs,
        cache_mode: opts.cache_mode,
    }
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`], explicit `base_seed` / `iterations`, and explicit [`RunOptions`].
#[must_use]
pub fn run_default_multi_driver_report_with_seeds(
    selection: DriverSelection,
    base_seed: u64,
    iterations: usize,
    options: RunOptions,
) -> MultiDriverReport {
    let registry = build_default_registry();
    run_multi_driver_suite_report_with_run_options(
        ALL_SCENARIOS,
        &registry,
        selection,
        base_seed,
        iterations,
        options,
    )
}

/// Runs the complete compile-time discovered catalog across `selection` using the default
/// [`StepRegistry`], `CHIP_BDD_SEED` / `CHIP_BDD_SEEDS`, and explicit [`RunOptions`].
#[must_use]
pub fn run_default_multi_driver_report_with_run_options(
    selection: DriverSelection,
    options: RunOptions,
) -> MultiDriverReport {
    let base_seed = configured_base_seed();
    let iterations = configured_seed_iterations();
    run_default_multi_driver_report_with_seeds(selection, base_seed, iterations, options)
}
