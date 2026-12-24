[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 51 — BDD Step-Graph Source Links, Parallel Runner Benchmark, & Single-Pass Release Pipeline (Shipped — v0.51.0, p51-m1–p51-m4)

Delivers ChipCutter's scheduled **Process Improvements** across the `chip-bdd` test harness, interactive BDD Step Graph explorer (`docs/bdd-step-graph.html`), LLVM behavior-test coverage pipeline (`scripts/bdd_coverage.py`), and release verification workflow (`AGENTS.md`) with **zero new external Rust crates** and **zero modifications to product CAM/CAD/GUI crates or existing `.feature` scenarios**. Builds directly on `v0.50.0` (`823bf4ee`) across three cohesive themes moved atomically from `BACKLOG.md`:

1. **GitHub `.feature` File & Scenario Line Links in the Interactive BDD Step Graph (`p51-m1`, `p51-m2`):** Export every scenario's exact 1-based source line number (`scenario_line`) from `crates/chip-bdd/build.rs` (pointing to `Scenario:` for standard scenarios and the exact `Examples:` data row line for expanded `Scenario Outline:` rows) into `bdd-report --catalog-json`, and surface one-click GitHub blob links (`<blob_base>/<file_path>#L<scenario_line>`) on scenario cards, feature headers, and traced-scenario banners in `docs/bdd-step-graph.html`.
2. **GitHub Source Links to Rust Step Implementation Code in the Interactive BDD Step Graph (`p51-m1`, `p51-m2`):** Capture each registered step binding's normalized repo-relative Rust file path and 1-based line number (`source_file`, `source_line`) via `#[track_caller]` + `std::panic::Location::caller()` in `StepRegistry` (`given`, `when`, `then`, `*_template`, `*_param`, `register`, and `register_builtin_var_steps`), export them in `bdd-report --catalog-json` (`schema_version = 2`), and add one-click GitHub links (`<blob_base>/<source_file>#L<source_line>`) on step tooltips, Detail Inspector step headers, breadcrumb trails, and outgoing next-step branches in `docs/bdd-step-graph.html`.
3. **Parallel `bdd-report` Execution Benchmark vs. Prefix Caching & Single-Pass Release Verification Pipeline (`p51-m3`, `p51-m4`):** Add configurable multi-threaded execution (`--jobs <N>` / `CHIP_BDD_JOBS`) and pluggable prefix-cache concurrency strategies (`--cache-mode off|per-thread|prefix-partitioned|shared-arc`) to `bdd-report`, empirically benchmark `1` / `2` / `4` / `8` worker threads across all four cache modes (wall-clock time, `Given`/`When` split, scenario & `Given`-step cache hit rates, Peak RSS, and `100%` pass/fail/NYS/trace parity across all `1,368` scenarios) to select the data-backed default, and eliminate redundant BDD suite runs by unifying correctness + coverage/timing/cache telemetry into a single pass (`scripts/bdd_coverage.py` + `bdd-report --seed-offset`), removing duplicate debug `in-process` BDD runs from workspace test sweeps, and formalizing an auditable non-code-change version-bump release gate in `AGENTS.md`.

---

## Scope & Rationale for Zero Incoming `.feature` Scenarios

All Phase 51 deliverables are strictly **internal developer and test-process tooling** (`crates/chip-bdd`, `scripts/`, `docs/bdd-step-graph.html`, `AGENTS.md`, and `specs/{10,12,14}`) rather than user-facing CNC Machinist or Signmaker behaviors in ChipCutter itself.

Per the persona vocabulary and human-executable scenario principles in [`behavior/RULES.md`](../../behavior/RULES.md), Phase 51 intentionally introduces **zero** new `.feature` files or `@ignore` scenarios in `behavior/`. Instead:
- All **`1,368` Active scenarios** (`550` expanded `Scenario Outline:` rows) across all **`139` `.feature` files** remain **100% untouched** (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `3,788/3,788` per-seed 4-driver parity, and `17/17` static `honesty_guards` passing with `0` allowlists).
- Every new capability is verified directly by deterministic Rust unit/integration tests in `crates/chip-bdd` (validating `scenario_line` bounds, `source_file`/`source_line` resolution across every Active step, `schema_version = 2` export determinism, compile-time `Send + Sync` proofs on `PrefixSnapshot`, and parallel-vs-sequential equivalence across all cache modes) and Python unit/integration tests in `scripts/tests/` (URL formatting, escaping, `--git-ref` determinism, `--check` parity, single-pass telemetry parsing, and non-code release-diff gating).

---

## Architecture & Source Provenance Pipeline

```text
behavior/**/*.feature                               crates/chip-bdd/src/{steps/**,vars.rs}
        │                                                       │
        ▼ (build.rs: gherkin 0.16 LineCol + Examples row scan)  ▼ (#[track_caller] Location::caller())
ScenarioSpec { scenario_line: usize, ... }          StepEntry { source_file: String, source_line: u32, ... }
        │                                                       │
        └──────────────────────────┬────────────────────────────┘
                                   ▼
                 bdd-report --catalog-json (schema_version = 2)
                 • scenario_line per scenario
                 • source_file + source_line per step (null for unbound @ignore/@disabled)
                                   │
                                   ▼ (scripts/generate_bdd_step_graph.py --github-repo --git-ref)
                 docs/bdd-step-graph.html (100% offline-safe, zero runtime network fetches)
                 • Deduplicated sourceFiles[] table + repoBlobBase
                 • View .feature  -> <blob_base>/<file_path>#L<scenario_line>
                 • View Rust step -> <blob_base>/<source_file>#L<source_line>
```

---

## Technical Concurrency & Thread-Safety Analysis (`p51-m3`)

Before parallelizing `bdd-report`, every shared type and driver boundary in `crates/chip-bdd` was audited against `HEAD = 823bf4ee` (`v0.50.0`):

| Component / Driver | Thread-Safety & Isolation Audit | Parallel `bdd-report` Design Requirement |
| :--- | :--- | :--- |
| **`StepRegistry`** (`registry.rs`) | Immutable during execution; `StepHandler` (`fn`) and `BoxedParamHandler` (`Arc<dyn Fn(...) + Send + Sync>`) are `Send + Sync`. | Borrow `&StepRegistry` directly across `std::thread::scope` workers with zero cloning or locks. |
| **`ScenarioSpec` / `ALL_SCENARIOS`** | Static `'static` slices (`Sync`). | Dispatch `(catalog_idx, &ScenarioSpec)` jobs; re-sort outputs (`SuiteReport` failures, ignored lists, `traces`) by `catalog_idx` before returning so reports and `--trace-json` are 100% deterministic regardless of thread completion order. |
| **`PrefixSnapshot`** (`prefix_cache.rs`) | Strictly pure-data snapshot (`GenCtx`, `ScenarioVars`, `ExecutionValueLog`, `ProjectDocument`, `Arc<CadDocument>`, `ToolpathCache`, `WorldCursor`, pure-data domain state slots, `UndoHistory`). Zero `Rc`, `RefCell`, `Cell`, raw pointers, `ChipCutterApp`, `egui::Context`, `TempExtractGuard`, or live sockets. | Enforce `const fn assert_send_sync<T: Send + Sync>()` on `PrefixSnapshot` at compile time so `shared-arc` mode safely stores `Arc<PrefixSnapshot>` behind a per-driver `RwLock<HashMap<...>>` with zero cross-driver sharing. |
| **`InProcessDriver`** (`driver/in_process.rs`) | Pure Rust crate calls; per-scenario `BddWorld` + `InProcessDriver` created and dropped strictly on one worker thread. Uses shared `chip-stock` GPU context (`OnceLock` + `Mutex` around `metrics_scratch` and `PooledGl` for GL; Vulkan device/queue thread-safe). | Safe across parallel worker threads; watch CPU oversubscription when `jobs` × `rayon` threads exceed physical cores (measure both default `rayon` and bounded worker counts). |
| **`CliDriver`** (`driver/cli/`) | Invokes `chip_cli::run_from_args(...)` in-process (zero `std::env::set_current_dir` or `std::env::set_var` mutations in `chip-cli`). Allocates isolated temp dirs via `TempWorkspacePool` -> `create_private_temp_extract_dir` (PID + `AtomicU64` counter + timestamp). | Safe across parallel worker threads; each scenario gets its own `CliDriver` and private temp workspace cleaned up on `Drop`. |
| **`GuiDriver`** (`driver/gui/mod.rs`) | Owns per-scenario `egui::Context` and `ChipCutterApp::new_headless()` (`suppress_prefs_save == true`, scoped temp workspaces). NEVER sent across threads (created and dropped on the executing worker thread). Heavy `rayon::spawn` dispatches are already gated process-wide by `GuiWorkerPermit` (`MAX_CONCURRENT_GUI_WORKERS = 4`). | Safe across parallel worker threads (already exercised concurrently by `cargo test -p chip-bdd`); `GuiDriver` hybrid prefix restore installs pure-data `ProjectDocument` + `Arc<CadDocument>` + `ToolpathCache` into the thread-local fresh `ChipCutterApp`. |
| **`McpDriver`** (`driver/mcp/`) | Invokes `McpServer<HeadlessMcpBackend>::handle_request` in-process over isolated `TempWorkspacePool` dirs and scoped config dirs; live HTTP tests bind ephemeral `127.0.0.1:0` loopback ports and automatically mark `prefix_cache_eligible = false`. | Safe across parallel worker threads; zero fixed port collisions and zero shared filesystem state. |
| **LLVM Coverage Instrumentation** (`scripts/bdd_coverage.py`) | Already launches 4 isolated OS processes (`ThreadPoolExecutor(max_workers=4)`) with `RAYON_NUM_THREADS=1` per process to eliminate LLVM counter false sharing across cores (which otherwise degrades tight BVH/Tri-Dexel loops `5–10×`). | In `bdd_coverage.py`, pass explicit `--jobs 1` (or empirically verified safe value) per driver process while keeping the 4-process driver parallelism so `.profraw` counter fidelity and throughput remain optimal. |

---

## Verified LOC Headroom Guardrails (`HEAD = 823bf4ee` / `v0.50.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC when splitting):

| File | Verified LOC (`823bf4ee`) | Headroom to `2,500` | Phase 51 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-bdd/src/tests.rs` | `2,099` | `401` | Minimal struct-literal `scenario_line` updates in `p51-m1` (~12 LOC); place new provenance tests in `catalog_export.rs` and new parallel runner tests in `parallel_runner_tests.rs` |
| `crates/chip-bdd/src/lib.rs` | `1,628` | `872` | Keep `< 1,850` LOC in `p51-m3` by placing parallel scheduler, cache-mode dispatch, and worker pooling in a dedicated `crates/chip-bdd/src/parallel_runner.rs` module |
| `crates/chip-bdd/src/registry.rs` | `1,153` | `1,347` | Safe headroom; add `scenario_line`, `#[track_caller]` location capture, and repo-relative path normalizer (~60 LOC) in `p51-m1` |
| `crates/chip-bdd/src/context_tests.rs` | `1,085` | `1,415` | One-line `scenario_line: 1` update in `dummy_scenario` (`p51-m1`) |
| `crates/chip-bdd/src/template_tests.rs` | `1,001` | `1,499` | Struct-literal `scenario_line: 1` updates (`p51-m1`) |
| `crates/chip-bdd/src/vars_tests.rs` | `609` | `1,891` | Struct-literal `scenario_line: 1` updates (`p51-m1`) |
| `crates/chip-bdd/src/prefix_cache.rs` | `580` | `1,920` | Safe headroom; add `PrefixCacheMode`, `SharedPrefixCache` (`RwLock` + `Arc<PrefixSnapshot>`), and `PrefixCacheStats::merge` (~180 LOC) in `p51-m3` |
| `crates/chip-bdd/src/prefix_cache_tests.rs` | `475` | `2,025` | Struct-literal `scenario_line: 1` updates in `p51-m1` only (zero overlap with `p51-m3`) |
| `crates/chip-bdd/build.rs` | `437` | `2,063` | Safe headroom; extract `sc.position.line` and exact `Examples:` data-row line numbers (~45 LOC) in `p51-m1` |
| `crates/chip-bdd/src/bin/bdd_report.rs` | `321` | `2,179` | Safe headroom; add `--jobs`, `--cache-mode`, `--seed`, `--seeds`, `--seed-offset`, `--report-json` flags (~150 LOC across `p51-m3` & `p51-m4`) |
| `crates/chip-bdd/src/catalog_export.rs` | `273` | `2,227` | Safe headroom; bump `CATALOG_EXPORT_SCHEMA_VERSION = 2`, emit `scenario_line`, `source_file`, `source_line`, and add live provenance tests (~120 LOC) in `p51-m1` |
| `crates/chip-bdd/src/parallel_runner.rs` *(new)* | `0` | `2,500` | New focused module (`~350–450` LOC) implementing deterministic multi-threaded execution and `prefix-partitioned` / `per-thread` / `shared-arc` / `off` cache modes (`p51-m3`) |
| `crates/chip-bdd/src/parallel_runner_tests.rs` *(new)* | `0` | `2,500` | New focused test module (`~250–350` LOC) verifying `Send + Sync` bounds, deterministic ordering, and parallel-vs-sequential parity (`p51-m3`) |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.50.0 / 823bf4ee — Phase 51 planning baseline)
 │
 ├── Wave 1 (2 Disjoint Parallel Worktrees — ZERO overlapping files):
 │    ├── p51-m1 (build.rs, registry.rs, catalog_export.rs, & ScenarioSpec test-literal sites)
 │    └── p51-m3 (prefix_cache.rs, parallel_runner.rs [new], parallel_runner_tests.rs [new],
 │                lib.rs, bin/bdd_report.rs, scripts/benchmark_bdd_runner.py [new],
 │                scripts/tests/test_benchmark_bdd_runner.py [new])
 │
 ├── Wave 2 (1 Worktree after p51-m1 lands):
 │    └── p51-m2 (specs/14-bdd-step-graph.md, scripts/generate_bdd_step_graph.py,
 │                scripts/update_progression.py [--git-ref wiring],
 │                scripts/tests/test_generate_bdd_step_graph.py, docs/bdd-step-graph.html)
 │
 └── Wave 3 (Convergence — after p51-m2 & p51-m3 both land):
      └── p51-m4 (bin/bdd_report.rs [--seed/--seeds/--seed-offset/--report-json],
                  scripts/bdd_coverage.py, scripts/check_release_diff.py [new],
                  scripts/tests/test_bdd_coverage.py, scripts/tests/test_check_release_diff.py [new],
                  AGENTS.md, specs/{10,12,14}, plans/p051-.../000-overview.md,
                  scripts/update_progression.py, docs/{bdd-coverage.json,progression.html,
                  bdd-step-graph.html,progression-analysis.md}, full verification gate)
```

| Milestone | Wave | Branch / Worktree | Owned Files (Strictly Disjoint Within Each Wave) |
| :--- | :---: | :--- | :--- |
| `p51-m1` | 1 | `phase-51-m1` / `../ChipCutter-wt-p51-m1` | `crates/chip-bdd/build.rs`, `crates/chip-bdd/src/{registry,catalog_export,prefix_cache_tests,template_tests,tests,vars_tests,context_tests}.rs` |
| `p51-m3` | 1 | `phase-51-m3` / `../ChipCutter-wt-p51-m3` | `crates/chip-bdd/src/{prefix_cache,parallel_runner,parallel_runner_tests,lib,bin/bdd_report}.rs`, `scripts/benchmark_bdd_runner.py`, `scripts/tests/test_benchmark_bdd_runner.py` |
| `p51-m2` | 2 | `phase-51-m2` / `../ChipCutter-wt-p51-m2` | `specs/14-bdd-step-graph.md`, `scripts/generate_bdd_step_graph.py`, `scripts/update_progression.py` (step-graph `--git-ref` pass-through), `scripts/tests/test_generate_bdd_step_graph.py`, `docs/bdd-step-graph.html` |
| `p51-m4` | 3 | `phase-51-m4` / `../ChipCutter-wt-p51-m4` | `crates/chip-bdd/src/{lib,bin/bdd_report}.rs` (seed-offset & report-JSON extensions), `scripts/{bdd_coverage.py,check_release_diff.py,update_progression.py}`, `scripts/tests/{test_bdd_coverage.py,test_check_release_diff.py}`, `AGENTS.md`, `specs/{10-roadmap,12-behavior-testing,14-bdd-step-graph}.md`, `plans/p051-bdd-graph-links-and-runner-perf/000-overview.md`, `docs/{bdd-coverage.json,progression.html,bdd-step-graph.html,progression-analysis.md}` |

---

## Baseline (`v0.50.0`) vs. Phase 51 Targets

| Metric | Verified `v0.50.0` Baseline (`823bf4ee`) | Phase 51 Target (`p51-m4`) |
| :--- | :--- | :--- |
| `.feature` scenario line provenance in `bdd-report --catalog-json` | Not exported (`schema_version = 1`) | **100% of `1,368` scenarios** export valid 1-based `scenario_line` (`Scenario:` or exact `Examples:` data row) in `schema_version = 2` |
| Rust step implementation provenance in `bdd-report --catalog-json` | Not exported | **100% of Active steps** export normalized repo-relative `source_file` (`crates/chip-bdd/src/...`) + valid `source_line` via `#[track_caller]` (`null` for unbound `@ignore`/`@disabled`) |
| GitHub source links in `docs/bdd-step-graph.html` | None (plain path text only) | One-click **View `.feature`** (`#L<scenario_line>`) and **View Rust step** (`#L<source_line>`) links across Detail Inspector, tooltips, breadcrumbs, and trace banner; zero external runtime fetches; byte-for-byte `--check` deterministic |
| `bdd-report` execution concurrency | Strictly single-threaded (`1` thread, serial `PrefixCache`) | Configurable `--jobs <N>` & `--cache-mode` backed by empirical `1/2/4/8 × 4-mode` benchmark table, `100%` pass/fail/NYS/trace parity across all `1,368` scenarios |
| Redundant BDD driver suite runs per phase release | `34–38` full driver runs (`cargo test --workspace` + `4× cargo test -p chip-bdd` + `12× bdd-report` + `4× bdd_coverage.py`, repeated on release bump) | **`<= 16` driver runs** (single-pass seed-0 correctness + coverage/telemetry, zero duplicate debug `in-process` runs, zero duplicate seed-0 across multi-seed sweeps, and auditable non-code release-bump gate) |
| Active BDD scenarios & static guards | `1,368` Active across `139` `.feature` files (`0` `@ignore`, `0` NYS, `17/17` `honesty_guards` at `0` allowlists) | **`1,368` Active untouched** (`0` regressions, `0` `@ignore`, `0` NYS, `17/17` `honesty_guards` at `0` allowlists) |
| Production `.rs` file size ceiling & external crates | `0` files `> 2,500` LOC, `0` new external Rust crates | **`0` files `> 2,500` LOC, `0` new external Rust crates** |

---

## Empirical Parallel Runner & Prefix-Cache Benchmark Results *(Verified in `p51-m3`)*

Measured on live release-mode `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` (`1,368` Active scenarios, `3,788` applicable executions across `in-process 1,066`, `cli 853`, `gui 1,099`, `mcp 770`, seed `0`, `WGPU_BACKEND=vulkan`, `CHIP_BDD_PROFILE=1`) via `scripts/benchmark_bdd_runner.py` (mirrored into `specs/12-behavior-testing.md`):

| Workers (`--jobs`) | Cache Mode (`--cache-mode`) | `in-process` (s) | `cli` (s) | `gui` (s) | `mcp` (s) | Combined Wall (s) | Speedup vs. `1t/per-thread` | `Given` / `When` Split | Scenario Hit % / `Given` Reuse % | Snapshots Stored | Peak RSS (MB) | Parity vs. `1t` |
| :---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | :---: | :---: | ---: | ---: | :---: |
| `1` | `off` | `320.57` | `301.34` | `308.18` | `297.63` | `1,227.73` | `0.97×` | `4.5% / 94.9%` | `0.0% / 0.0%` | `0` | `2,173.2` | `3,782/3,788` *(unseeded-prefix draws)* |
| `1` | `per-thread` *(baseline)* | `296.11` | `298.40` | `306.24` | `295.11` | `1,195.86` | `1.00×` | `3.8% / 95.6%` | `46.2% / 40.8%` | `1,003` | `2,225.2` | **Baseline (`3,788/3,788`)** |
| `2` | `off` | `191.02` | `186.43` | `204.73` | `184.19` | `766.38` | `1.56×` | `4.4% / 95.0%` | `0.0% / 0.0%` | `0` | `3,013.2` | `3,782/3,788` |
| `2` | `per-thread` | `187.68` | `185.29` | `209.28` | `180.51` | `762.76` | `1.57×` | `4.4% / 95.0%` | `43.5% / 37.4%` | `1,457` | `3,586.9` | `3,788/3,788` |
| `2` | `prefix-partitioned` | `178.04` | `178.78` | `205.07` | `175.68` | `737.57` | `1.62×` | `4.1% / 95.3%` | `46.1% / 40.8%` | `1,006` | `3,286.4` | `3,788/3,788` |
| `2` | `shared-arc` | `182.56` | `181.36` | `207.46` | `177.75` | `749.13` | `1.60×` | `3.7% / 95.7%` | `46.2% / 40.8%` | `1,003` | `3,376.4` | `3,788/3,788` |
| `4` | `off` | `133.02` | `132.67` | `173.02` | `126.95` | `565.68` | `2.11×` | `4.9% / 94.6%` | `0.0% / 0.0%` | `0` | `4,126.8` | `3,782/3,788` |
| `4` | `per-thread` | `131.50` | `129.16` | `167.53` | `124.66` | `552.86` | `2.16×` | `4.7% / 94.8%` | `40.5% / 33.9%` | `1,909` | `3,981.5` *(repeat `4,570.1`)* | `3,788/3,788` *(GUI repeat flake)* |
| **`4`** | **`prefix-partitioned` *(SELECTED DEFAULT)*** | **`130.94`** | **`130.20`** | **`187.17`** | **`128.19`** | **`576.51`** *(range `547.31–588.13`)* | **`2.07×–2.18×`** | **`5.2% / 94.3%`** | **`46.0% / 40.7%`** | **`1,025`** | **`3,569.5`** *(range `3,380.9–3,569.5`)* | **`3/3` PASS (`3,788/3,788`) + `770/770` trace parity** |
| `4` | `shared-arc` | `129.24` | `139.01` | `171.54` | `134.03` | `573.83` | `2.08×` | `3.6% / 95.8%` | `46.2% / 40.8%` | `1,003` | `4,023.5` | `3,788/3,788` |
| `8` | `off` | `117.08` | `110.10` | `172.25` | `108.99` | `508.42` | `2.35×` | `5.0% / 94.7%` | `0.0% / 0.0%` | `0` | `4,687.3` | `3,782/3,788` |
| `8` | `per-thread` | `115.29` | `108.65` | `159.83` | `105.51` | `489.30` | `2.44×` | `4.6% / 95.0%` | `36.1% / 29.2%` | `2,537` | `4,864.9` | `3,787/3,788` *(GUI mismatch)* |
| `8` | `prefix-partitioned` | `112.99` | `112.82` | `176.82` | `109.53` | `512.16` | `2.33×` | `5.4% / 94.3%` | `45.8% / 40.4%` | `1,060` | `4,117.5` | `3,788/3,788` |
| `8` | `shared-arc` | `115.60` | `124.24` | `187.33` | `119.93` | `547.10` | `2.19×` | `4.6% / 95.1%` | `46.2% / 40.8%` | `1,003` | `5,338.7` | `3,788/3,788` |

### Default Selection Rationale (`DEFAULT_BDD_JOBS = 4`, `DEFAULT_PREFIX_CACHE_MODE = PrefixPartitioned`)
- **Throughput & Cache Retention:** `4t / prefix-partitioned` cuts combined 4-driver wall-clock time from `1,195.86s` to **`547.31s–588.13s`** (**`2.07×–2.18×`** speedup) while retaining **`99.7%`** of sequential `Given`-step reuse (`46.0%` scenario hit / `40.7%` `Given` reuse vs. `46.2%` / `40.8%` at `1t`).
- **Memory Safety & Determinism:** Peak RSS stays at **`3,380.9–3,569.5 MB`** (well below the `4,096 MB` ceiling), passing **`3/3`** consecutive 4-driver runs (`3,788/3,788`) plus **`770/770`** identical `--trace-json` records vs. `1t`.
- **Why Alternatives Were Rejected:**
  - `4t / per-thread` lost `-6.9 pp` `Given` reuse (`33.9%`), duplicated cached snapshots (`1,909` vs. `1,003`), exceeded `4 GB` RSS on repeat (`4,570.1 MB`), and flaked on a GUI repeat (`1,098/1,099`).
  - `4t / shared-arc` ran within `0.5%` wall-clock time (`573.83s`) but incurred **`+454 MB`** higher Peak RSS (`4,023.5 MB`, right against the `4 GB` ceiling).
  - All `8t` configurations breached the `4 GB` RSS ceiling (`4,117.5–5,338.7 MB`) while `gui` plateaued at `172–187s` due to `GuiWorkerPermit` (`MAX_CONCURRENT_GUI_WORKERS = 4`) and inner `rayon` contention.
- **Single-Pass Pipeline Execution Reduction (`p51-m4`):**
  - **Before Phase 51:** `34–38` full driver runs across phase convergence + version-bump release (`1` debug workspace `in-process` + `4` debug `cargo test -p chip-bdd` + `12` uninstrumented 3-seed `bdd-report` + `4` LLVM `bdd_coverage.py`, repeated `13–17×` on the release bump).
  - **After Phase 51:** **`12` driver runs** for full 3-seed phase convergence (`4` single-pass seed-0 LLVM coverage+correctness runs at `--jobs 1` + `8` parallel `4t / prefix-partitioned` extra-seed runs via `--seed-offset 1 --seeds 2`, zero duplicate seed 0, zero debug `in-process` BDD runs) + **`4` driver runs** on a pure non-code version-bump release verified by `scripts/check_release_diff.py` = **`16` total driver runs** (**`-53%` to `-58%`** fewer runs with 100% test & seed coverage preserved!).

---

## Milestones

### Milestone p51-m1 — Catalog Source Provenance (`scenario_line` & `#[track_caller]` Rust Step Locations) ([`001-catalog-source-provenance.md`](001-catalog-source-provenance.md))
- Extend `crates/chip-bdd/build.rs` and `ScenarioSpec` (`registry.rs`) with exact 1-based `scenario_line: usize` (`Scenario:` line for standard scenarios; exact `Examples:` data-row line for expanded `Scenario Outline:` rows).
- Instrument all `StepRegistry` registration methods (`register`, `given`, `when`, `then`, `register_template`, `given_template`, `when_template`, `then_template`, `register_param_step`, `given_param`, `when_param`, `then_param`, and `register_builtin_var_steps`) with `#[track_caller]` + `std::panic::Location::caller()`, normalizing paths to deterministic repo-relative POSIX `crates/chip-bdd/src/...`.
- Bump `bdd-report --catalog-json` to `schema_version = 2` emitting `scenario_line` per scenario and `source_file` + `source_line` per step (`null` for unbound `@ignore`/`@disabled` steps), verified by live Rust tests confirming every Active scenario and step points to an existing file and valid line number.

### Milestone p51-m2 — Interactive BDD Step Graph GitHub Source Links ([`002-step-graph-github-links.md`](002-step-graph-github-links.md))
- Update `specs/14-bdd-step-graph.md` with normative GitHub `.feature#L<line>` and Rust step `.rs#L<line>` outbound link requirements (safe `target="_blank" rel="noopener noreferrer"`, zero runtime network fetches, byte-for-byte `--check` determinism).
- Upgrade `scripts/generate_bdd_step_graph.py` (`--github-repo`, `--git-ref`, deduplicated `sourceFiles[]` payload table, `scenarioLine` & `(sourceFileIdx, sourceLine)` per step) and wire `--git-ref` cleanly in `scripts/update_progression.py --update-html`.
- Render one-click **View `.feature`** and **View Rust step** GitHub links in `docs/bdd-step-graph.html` (scenario cards, feature headers, traced-scenario banner, node tooltips, Detail Inspector step header, breadcrumb trail, and next-step rows), backed by expanded `scripts/tests/test_generate_bdd_step_graph.py` unit & live `--check` tests.

### Milestone p51-m3 — Parallel `bdd-report` Runner & Prefix-Cache Concurrency Benchmark ([`003-parallel-bdd-runner-benchmark.md`](003-parallel-bdd-runner-benchmark.md))
- Implement configurable multi-threaded execution (`--jobs <N>` / `CHIP_BDD_JOBS`) and four prefix-cache concurrency strategies (`--cache-mode off|per-thread|prefix-partitioned|shared-arc`) in `crates/chip-bdd/src/parallel_runner.rs` + `prefix_cache.rs`, strictly preserving per-driver isolation, deterministic catalog-sorted report/trace ordering, and deterministic per-scenario seeding (`GenCtx`).
- Build a reproducible benchmark runner (`scripts/benchmark_bdd_runner.py` + unit tests) measuring `1 / 2 / 4 / 8` worker threads × all `4` cache modes across all 4 drivers (`wall-clock`, `Given`/`When` breakdown, scenario & `Given`-step cache hit rates, Peak RSS, and `100%` pass/fail/NYS/trace equivalence vs. `--jobs 1`).
- Select the default `--jobs` and `--cache-mode` using explicit quantitative criteria and record the full empirical benchmark table in `000-overview.md` and `specs/12-behavior-testing.md`.

### Milestone p51-m4 — Single-Pass Coverage/Correctness Pipeline, Deduplicated Release Gate, & Convergence ([`004-single-pass-release-pipeline-and-gate.md`](004-single-pass-release-pipeline-and-gate.md))
- Extend `bdd-report` (`--seed`, `--seeds`, `--seed-offset`, `--report-json`) and `scripts/bdd_coverage.py` so the LLVM-instrumented 4-driver run acts simultaneously as an authoritative correctness gate (`--fail-on-unsupported --fail-on-ignored`) and collects per-driver pass/fail/timing/prefix-cache telemetry alongside `.profraw` coverage without duplicating seed `0`.
- Eliminate redundant `in-process` debug BDD runs during workspace testing (`cargo test --locked --workspace --exclude chip-bdd` + targeted `chip-bdd` unit/meta/honesty-guard runs) and add an auditable non-code-change version-bump gate (`scripts/check_release_diff.py`) documented in `AGENTS.md`.
- Synchronize `AGENTS.md`, `specs/12-behavior-testing.md`, `specs/14-bdd-step-graph.md`, `specs/10-roadmap.md`, `plans/p051-.../000-overview.md`, `scripts/update_progression.py`, `docs/bdd-coverage.json`, `docs/progression.html`, `docs/bdd-step-graph.html`, and `docs/progression-analysis.md`, passing the complete verification gate.

---

## Phase Exit Criteria

- [x] `bdd-report --catalog-json` (`schema_version = 2`) deterministically exports valid 1-based `scenario_line` for all `1,368` scenarios (including exact `Examples:` data-row lines) and normalized repo-relative `source_file` + valid 1-based `source_line` for 100% of Active step bindings (`null` for unbound `@ignore`/`@disabled` steps), verified by Rust unit tests against real repository files (`p51-m1`).
- [x] `docs/bdd-step-graph.html` surfaces clickable GitHub `.feature#L<scenario_line>` and Rust `.rs#L<source_line>` links (`target="_blank" rel="noopener noreferrer"`) across Detail Inspector scenario cards, step headers, breadcrumbs, outgoing branches, trace banner, and tooltips with zero runtime network fetches, deterministic `--github-repo` / `--git-ref` CLI resolution, passing `scripts/tests/test_generate_bdd_step_graph.py`, and byte-for-byte `python3 scripts/generate_bdd_step_graph.py --check` parity (`p51-m2`).
- [x] `bdd-report` supports `--jobs <N>` / `CHIP_BDD_JOBS` and `--cache-mode off|per-thread|prefix-partitioned|shared-arc` with compile-time `Send + Sync` proof on `PrefixSnapshot`, deterministic catalog-sorted report/trace output, `100%` pass/fail/NYS/trace parity (`3,788/3,788`) vs. `--jobs 1` across all 4 drivers, empirical `1/2/4/8 × 4-mode` benchmark table recorded in `000-overview.md` and `specs/12-behavior-testing.md`, and empirically chosen default concurrency settings (`p51-m3`).
- [x] Single-pass correctness + coverage/telemetry execution (`scripts/bdd_coverage.py` + `bdd-report --seed-offset` + `--report-json`), deduplicated workspace test command (`--exclude chip-bdd` + fast `chip-bdd` unit/meta/honesty guards), and auditable non-code version-bump gate (`scripts/check_release_diff.py`) are implemented, tested, and documented in `AGENTS.md` and `specs/12-behavior-testing.md` (`p51-m4`).
- [x] All `1,368` Active BDD scenarios across `139` `.feature` files remain strictly untouched and passing (`3,788/3,788` per seed, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `17/17` `honesty_guards` at `0` allowlists), `5/5` coverage deduplication proofs pass, `docs/progression.html` and `docs/bdd-step-graph.html` pass `--check`, all Rust and Python test suites pass, every `.rs` file stays `<= 2,500` LOC, and zero new external Rust crates are added (`p51-m4`).
