[Phase 51 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p51-m3 — Parallel `bdd-report` Runner & Prefix-Cache Concurrency Benchmark

**Wave:** 1 *(runs in parallel with `p51-m1` — 100% disjoint file ownership)*
**Branch / Worktree:** `phase-51-m3` / `../ChipCutter-wt-p51-m3`

---

## 1. Goal

Add configurable multi-threaded scenario execution and pluggable prefix-cache concurrency models to `bdd-report`, then **empirically benchmark** `1`, `2`, `4`, and `8` worker threads across all four cache modes (`off`, `per-thread`, `prefix-partitioned`, `shared-arc`) on all four drivers (`in-process`, `cli`, `gui`, `mcp`) to quantify exact wall-clock speedups versus lost prefix-cache hit rate and Peak RSS before choosing the default concurrency configuration.

---

## 2. Owned Files (Disjoint from `p51-m1`)

- `crates/chip-bdd/src/prefix_cache.rs` *(580 LOC → ~760 LOC)*
- `crates/chip-bdd/src/parallel_runner.rs` *(NEW, ~350–450 LOC)*
- `crates/chip-bdd/src/parallel_runner_tests.rs` *(NEW, ~250–350 LOC)*
- `crates/chip-bdd/src/lib.rs` *(1,628 LOC → ~1,750 LOC — module wiring & public `RunOptions` entrypoints)*
- `crates/chip-bdd/src/bin/bdd_report.rs` *(321 LOC → ~410 LOC — `--jobs` & `--cache-mode` CLI flags)*
- `scripts/benchmark_bdd_runner.py` *(NEW reproducible benchmark matrix runner & Markdown table generator)*
- `scripts/tests/test_benchmark_bdd_runner.py` *(NEW unit tests for benchmark parser & decision selector)*

> **Do NOT touch** `build.rs`, `registry.rs`, `catalog_export.rs`, `prefix_cache_tests.rs`, `template_tests.rs`, `tests.rs`, `vars_tests.rs`, or `context_tests.rs` in `p51-m3` so Wave 1 rebases cleanly with `p51-m1` with zero conflicts!

---

## 3. Detailed Design & Concurrency Architecture

### 3.1 Four Cache Concurrency Modes (`PrefixCacheMode` in `prefix_cache.rs`)
Define an explicit enum `PrefixCacheMode` (parseable from CLI `--cache-mode` and env `CHIP_BDD_CACHE_MODE`):
1. **`Off` (`off`):** Disables `PrefixSnapshot` caching completely (`--no-prefix-cache` / `CHIP_BDD_PREFIX_CACHE=0` maps cleanly to `PrefixCacheMode::Off` for backward compatibility). Establishes the pure parallelism baseline without caching.
2. **`PerThread` (`per-thread`):** Each worker thread owns an independent local `PrefixCache` (for the active `DriverKind`, pre-indexed with `shared_prefixes` across the full suite) while pulling scenarios from a shared atomic work-stealing index (`AtomicUsize`). Zero lock contention on cache lookup/insert; measures how much prefix hit rate is lost when sibling scenarios land on different worker threads.
3. **`PrefixPartitioned` (`prefix-partitioned`):** Partitions scenarios into work groups keyed by their canonical leading `Given` root step (or longest shared `Given` prefix bucket `hash_given_prefix(&steps[..1])` / `hash_given_prefix(&steps[..2])` for buckets with `>= 2` scenarios; singletons grouped into balanced chunks), sorted largest-bucket-first (LPT scheduling) to minimize tail stragglers! Each worker pulls whole prefix buckets dynamically via an `AtomicUsize` bucket index and runs every scenario in a bucket sequentially against its thread-local `PrefixCache` — achieving **near-100% of sequential prefix-cache hit rate** with **zero lock contention** and **zero cross-thread snapshot synchronization**.
4. **`SharedArc` (`shared-arc`):** Wraps each cached snapshot in `Arc<PrefixSnapshot>` inside a per-driver `SharedPrefixCache` (`RwLock<HashMap<(u64, usize, u64, usize), Arc<PrefixSnapshot>>>` + `Mutex<PrefixCacheStats>` + immutable `Arc<HashSet<(u64, usize)>>` `shared_prefixes`). Workers pull scenarios dynamically (optionally prefix-ordered so warmers run first), acquire a brief read lock to clone `Arc<PrefixSnapshot>` (pointer bump only!), and perform all `restore_into_world` cloning outside the lock. Compile-time guarded via `const fn assert_send_sync<T: Send + Sync>()` on `PrefixSnapshot`!

### 3.2 Thread-Safe Worker Pool & Deterministic Aggregation (`crates/chip-bdd/src/parallel_runner.rs`)
- **Zero New External Crates:** Use `std::thread::scope` + `std::sync::atomic::AtomicUsize` + `std::sync::{Arc, RwLock, Mutex}` (standard library only!).
- **Strict Per-Driver Isolation:** Drivers in `--driver all` still run one `DriverKind` bucket at a time (never sharing snapshots across `in-process`, `cli`, `gui`, `mcp`).
- **Deterministic Ordering Guarantee:** Every worker tags its per-scenario outcome, failure summary, ignored-passing label, disabled label, and `ScenarioTraceRecord`s with the scenario's original catalog index `spec_idx: usize`. After `std::thread::scope` joins, sort all collected vectors by `(spec_idx, iteration)` before populating `SuiteReport` — guaranteeing `SuiteReport` and `--trace-json` outputs are **100% deterministic and identical to `--jobs 1`**.
- **Deterministic Per-Scenario Seeding:** Preserve exact `GenCtx::for_prefix(root_hash, base_seed, iteration)` → `GenCtx::reseed_for_scenario_tail(spec.id, base_seed, iteration)` (when caching is enabled) and `GenCtx::for_scenario(spec.id, base_seed, iteration)` (when `Off`) so generated values and failure repro commands (`CHIP_BDD_SEED=...`) never depend on thread scheduling!
- **Per-Phase Timing Telemetry:** Aggregate thread-local `DriverProfileAccum` (`world_init_secs`, `given_secs`, `when_secs`, `then_secs`, `given_step_totals`, `scenario_timings`) across all workers so `CHIP_BDD_PROFILE=1` reports accurate cumulative CPU phase time and wall-clock time under `--jobs > 1`!
- **`GuiDriver` & `rayon` Oversubscription Guard:**
  - `GuiDriver` is constructed and dropped strictly inside each worker thread (never moved across threads), and heavy `rayon::spawn` jobs remain safely bounded by `GuiWorkerPermit` (`MAX_CONCURRENT_GUI_WORKERS = 4`).
  - Document and test interaction with `RAYON_NUM_THREADS` during benchmarking so `8` worker threads don't silently thrash `8 × N_cores` inner `rayon` threads.

### 3.3 CLI & Environment Controls (`crates/chip-bdd/src/bin/bdd_report.rs`)
- `--jobs <N>` (or `--jobs=<N>`, env `CHIP_BDD_JOBS=<N>`): worker thread count (`>= 1`). Reject `0` or non-integer values with exit code `2`.
- `--cache-mode <off|per-thread|prefix-partitioned|shared-arc>` (or `--cache-mode=<mode>`, env `CHIP_BDD_CACHE_MODE`).
- Preserve full backward compatibility: `--no-prefix-cache` and `CHIP_BDD_PREFIX_CACHE=0` override cache mode to `PrefixCacheMode::Off`.
- Include active `jobs` and `cache_mode` in `MultiDriverReport::format_terminal()` and `format_markdown()` output lines so benchmark runs and CI logs are self-documenting.

---

## 4. Empirical Benchmark Matrix & Selection Criteria (`scripts/benchmark_bdd_runner.py`)

### 4.1 Reproducible Benchmark Script (`scripts/benchmark_bdd_runner.py`)
Create a clean stdlib-only Python benchmark harness that builds release-mode `bdd-report` once (`cargo build --release --locked -p chip-bdd --bin bdd-report`) and runs the full matrix across all 4 drivers (`--driver all --fail-on-unsupported --fail-on-ignored`, seed `0`, `WGPU_BACKEND=vulkan`, with `CHIP_BDD_PROFILE=1`):
- **Thread counts:** `jobs ∈ {1, 2, 4, 8}`
- **Cache modes:**
  - At `jobs = 1`: `off`, `per-thread` (baseline `1.00×`)
  - At `jobs ∈ {2, 4, 8}`: `off`, `per-thread`, `prefix-partitioned`, `shared-arc`
  - *(14 configurations total; optional `--quick` flag for unit/smoke runs or `--drivers <list>` subset.)*
- **Metrics captured per configuration:**
  1. Per-driver wall-clock seconds (`in-process`, `cli`, `gui`, `mcp`) and combined wall-clock seconds.
  2. Speedup multiplier relative to `1t / per-thread`.
  3. Cumulative `Given` vs. `When` vs. `Then` percentage split from `[PROFILE]` output.
  4. Per-driver & combined scenario cache hit rate (%) and `Given`-step reuse rate (%).
  5. Peak RSS (MB) measured via `/usr/bin/time -v` (`Maximum resident set size`) or `resource.getrusage(RUSAGE_CHILDREN)` fallback.
  6. Exact pass/fail/NYS/applicable scoreboard parity against the `1t / per-thread` reference (`3,788/3,788` across `in-process 1,066`, `cli 853`, `gui 1,099`, `mcp 770`) AND optional `--trace-json` canonical equivalence check!
- Emits both machine-readable JSON (`--json-out`) and a copy-ready Markdown table (`--markdown-out`) plus an automated recommendation report.

### 4.2 Quantitative Default Selection Criteria
Choose the default `bdd-report` concurrency configuration (`DEFAULT_BDD_JOBS` — or `auto` capped to `min(available_parallelism, optimal_cap)` — and `DEFAULT_CACHE_MODE`) strictly from the measured data using these explicit criteria:
1. **Hard Correctness Gate:** `100%` pass/fail/NYS/applicable parity (`3,788/3,788`) and `0` flaky retries across 2 consecutive runs of the winning config, plus `100%` `--trace-json` structural parity vs. `--jobs 1` (for the same cache mode semantics).
2. **Memory Safety Ceiling:** Peak RSS MUST remain `<= 2.5×` the `1t / per-thread` baseline (and strictly `< 4 GB` on standard dev/CI machines).
3. **Cache Retention vs. Wall-Clock Throughput:** Among configurations passing (1) and (2), pick the `(jobs, cache_mode)` minimizing combined 4-driver wall-clock time; if two cache modes finish within `3%` of each other, prefer the mode with the **higher `Given`-step cache hit rate** and **lower Peak RSS** (expected winner: `prefix-partitioned` or `shared-arc` at `4` workers, to be confirmed or refuted by live data!).
4. Record the complete empirical benchmark table and chosen default rationale in `000-overview.md` (updated in `p51-m4` convergence or right after benchmark completion) and `specs/12-behavior-testing.md`.

---

## 5. Verification & Tests

1. **Rust Unit Tests (`crates/chip-bdd/src/parallel_runner_tests.rs`):**
   - Compile-time `assert_send_sync::<PrefixSnapshot>()` and `assert_send_sync::<SharedPrefixCache>()`.
   - Deterministic ordering test: run synthetic multi-scenario suite with varying artificial step durations across `jobs = 1, 2, 4` and all `4` cache modes, asserting identical sorted failures, traces, and counts.
   - `PrefixPartitioned` bucket-grouping test: verify scenarios sharing a `Given` root step are co-located in the same partition and achieve identical `Given`-step reuse rate to sequential `--jobs 1`.
   - `SharedArc` multi-thread contention & bounded-capacity test: verify `max_entries_per_backend` cap is never exceeded under concurrent inserts and per-driver buckets remain strictly isolated.
   - Backward-compatibility test: `--no-prefix-cache` and `CHIP_BDD_PREFIX_CACHE=0` map cleanly to `PrefixCacheMode::Off`.
2. **Python Benchmark Harness Unit Tests (`scripts/tests/test_benchmark_bdd_runner.py`):**
   - Test parsing of `bdd-report` terminal scoreboard, `Prefix cache [...]` stats lines, `[PROFILE]` phase timings, Peak RSS parsing, parity validation, Markdown table rendering, and default-selection tie-breaker logic using synthetic fixtures.
3. **Live Full-Suite Benchmark & Parity Run:**
   - Execute `python3 scripts/benchmark_bdd_runner.py` on the live `1,368`-scenario catalog across all 4 drivers, verify `3,788/3,788` parity across every cell in the matrix, and apply the empirically chosen defaults in `bdd_report.rs`.

### Commands to Run Before Landing `p51-m3`
```bash
cargo fmt --all -- --check
cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
cargo test --locked -p chip-bdd --lib parallel_runner
cargo test --locked -p chip-bdd --lib prefix_cache
cargo test --locked -p chip-bdd --test honesty_guards
python3 -m unittest scripts/tests/test_benchmark_bdd_runner.py -v
WGPU_BACKEND=vulkan python3 scripts/benchmark_bdd_runner.py --json-out /tmp/p51-bench.json --markdown-out /tmp/p51-bench.md
```

---

## 6. Exit Criteria

- [ ] `bdd-report` implements `--jobs <N>` / `CHIP_BDD_JOBS` and `--cache-mode off|per-thread|prefix-partitioned|shared-arc` in `parallel_runner.rs` + `prefix_cache.rs` with zero new external crates and `<= 2,500` LOC per `.rs` file.
- [ ] `PrefixSnapshot` is compile-time verified `Send + Sync`; `SuiteReport` and `--trace-json` output order is 100% deterministic across worker counts.
- [ ] Full empirical benchmark matrix (`1/2/4/8` workers × `4` cache modes across all 4 drivers) is executed with `100%` (`3,788/3,788`) parity, Peak RSS recorded, and the data-backed default concurrency mode wired and verified.
- [ ] All Rust unit tests (`parallel_runner_tests.rs`, `prefix_cache_tests.rs`), `17/17` `honesty_guards`, and Python benchmark harness unit tests pass cleanly.
