# Milestone p48-m6 Implementation Plan — Step-State Caching Benchmark, Zero-Allowlist Gate, & Honest Coverage Baseline

## Goal

Converge the fully decomposed, single-target BDD suite (`p48-m1`–`p48-m5`) after clearing any deferred product-code findings from Wave 2, with empirical performance validation, permanent zero-allowlist governance ratification, an **honest post-cleanup 4-backend LLVM coverage baseline** (zero artificial coverage padding), synchronized documentation/progression telemetry, and the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate:
0. **Pre-Flight Gate 0 — Resolve Deferred Product-Code Findings:** Verify the **Deferred Product-Code Findings Ledger** in [`000-overview.md`](000-overview.md) is either empty or every noted product-code defect/gap and its skipped test has been reviewed with the user and resolved prior to convergence.
1. Benchmark post-split 4-driver (`CHIP_BDD_SEEDS=1` and `CHIP_BDD_SEEDS=3`) & `scripts/bdd_coverage.py` wall-clock runtime and measured `Given`-prefix hit rate against `v0.47.0`.
2. Execute the **explicit quantitative Go/No-Go gate** for **Per-Backend `PrefixSnapshot` Caching**—implementing the hybrid cache **only if** empirical timing justifies it, and re-benchmarking if built.
3. Ratify **`16/16` `honesty_guards.rs`** with **`0` allowlist entries** across all 8 new static clarity checks, ratcheted `OpPassModifier <= 95` and `LEGACY_TRY_FN_ALLOWLIST <= 35`, and verified negative-assertion unit tests across all new/updated `Then` verifiers.
4. Refresh the live 4-backend LLVM coverage ledger (`docs/bdd-coverage.json`, `5/5` dedup proofs) as the **new honest post-cleanup baseline** and record a crisp follow-up gap report for any crate `< 80.0%`.
5. Synchronize `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `plans/p048-bdd-clarity-outlines-and-guards/000-overview.md`, `scripts/update_progression.py` (`p48-m1`–`p48-m6`), `docs/progression.html`, and `docs/progression-analysis.md`, and pass the full `AGENTS.md` §4 gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-48-m6` / `../ChipCutter-wt-p48-m6` (Wave 3 — converges after `p48-m2`, `p48-m3`, `p48-m4`, and `p48-m5` all land on `phase-48-bdd-clarity`)
- **Crates & Files Owned:**
  - `crates/chip-bdd/src/prefix_cache.rs` *(conditional — created ONLY if benchmark crosses the Go threshold below)*
  - `crates/chip-bdd/src/{lib.rs, world.rs, driver/}` *(conditional integration of `PrefixSnapshot` cache + `--no-prefix-cache` / `CHIP_BDD_PREFIX_CACHE=0` parity toggle if built)*
  - `crates/chip-bdd/tests/honesty_guards.rs` — final zero-allowlist audit (`const ..._ALLOWLIST: &[...] = &[];` on all 8 new checks, verified `OpPassModifier <= 95` & `MAX_TOTAL_TRY_FNS <= 35`)
  - `crates/chip-bdd/src/p48_m6_negative_tests.rs` *(if any gap remains after auditing `p48_m2`–`p48_m5` negative-assertion unit tests)*
  - `specs/10-roadmap.md`, `specs/12-behavior-testing.md`
  - `docs/bdd-coverage.json`, `docs/progression.html`, `docs/progression-analysis.md`
  - `scripts/update_progression.py` (register `p48-m1`–`p48-m6` milestone labels/commits & verify `--check-step-stats-parity --check-coverage-ledger`)
  - `plans/p048-bdd-clarity-outlines-and-guards/000-overview.md` (mark `Completed`, record verified Phase 48 metrics, benchmark decision, and honest coverage baseline, and check off all exit criteria)
- **New Dependencies:** None (`0` new external Rust crates).

---

## 0. Pre-Flight Gate 0 — Resolve Deferred Product-Code Findings

Before running benchmarks or ratifying `0` allowlist entries:
1. Inspect the **Deferred Product-Code Findings Ledger** in [`000-overview.md`](000-overview.md).
2. If any Wave 2 milestone (`p48-m2`–`p48-m5`) skipped a test because remediating it required modifying product code under test (`crates/chip-*` outside `crates/chip-bdd`), review each logged item with the user, land the approved product-code fix(es) in isolated commits, and complete the corresponding skipped BDD scenarios so **zero deferred entries remain** before Step 1 begins.
3. If the ledger is empty, explicitly confirm `0` product crates outside `crates/chip-bdd` were modified across `p48-m1`–`p48-m5` (`git diff --stat main..HEAD -- 'crates/chip-*' ':!crates/chip-bdd'`) and proceed directly to Step 1.

---

## 1. Empirical Post-Split Wall-Clock Benchmark & Conditional Caching Gate

### Step 1A: Measure Baseline vs. Post-Split Runtime (Before Writing Any Cache Code)

Record exact wall-clock measurements on the same machine (`--release`, `WGPU_BACKEND=vulkan`) for:
1. `bdd-report --driver all` (`CHIP_BDD_SEEDS=1` and `CHIP_BDD_SEEDS=3`), broken down per driver (`in-process`, `cli`, `gui`, `mcp`) and total scenario executions.
2. `bdd-report --step-stats --json` — measure actual `Given`-prefix reuse rate (`%` of `Given` steps and `%` of total steps sharing an identical canonical `Given` prefix across the decomposed catalog).
3. `python3 scripts/bdd_coverage.py --update-ledger` total wall-clock time across all 4 LLVM-instrumented backends.

### Step 1B: Quantitative Go / No-Go Decision Threshold

Implement Per-Backend `PrefixSnapshot` Caching in `p48-m6` **if and only if** at least one of these holds:
- **Trigger 1 (Dev / CI Loop):** Post-split `bdd-report --driver all` (`CHIP_BDD_SEEDS=1`) wall-clock time increases by **`> 25%`** relative to the `v0.47.0` baseline (or `CHIP_BDD_SEEDS=3` exceeds **`12 minutes`**), **OR**
- **Trigger 2 (Coverage Pipeline):** Full 4-backend `scripts/bdd_coverage.py` wall-clock time exceeds **`35 minutes`**.

If neither threshold is breached, **do NOT add caching complexity**: document the measured timings and measured `Given`-prefix hit rate in `000-overview.md` and `docs/progression-analysis.md` as empirical proof that the clean decomposed suite runs fast without state-caching machinery.

### Step 1C: Concrete Architecture Spec for Per-Backend `PrefixSnapshot` Caching (If Triggered)

If Trigger 1 or Trigger 2 fires, implement `crates/chip-bdd/src/prefix_cache.rs` strictly obeying all safety invariants:

1. **Keying & Deterministic `GenCtx` Prefix Seeding:**
   - Cache key: `(driver_kind, canonical_given_prefix_hash, base_seed, iteration)`.
   - While executing `Given` steps, seed `world.rng` from `(canonical_prefix_hash_so_far, base_seed, iteration)`; immediately before the first `When` step, re-seed `world.rng` from `(spec.id, base_seed, iteration)` so every scenario's tail remains uniquely fuzzed while shared `Given` prefixes are 100% reproducible!
2. **`PrefixSnapshot` Pure-Data Payload (Explicitly Preserving Variables & Value Log):**
   - Stores cheaply cloneable pure data:
     - `vars: ScenarioVars` (`world.vars` — guarantees identical randomized `$var` values across every scenario sharing a cached variable `Given`!)
     - `value_log: ExecutionValueLog` (`world.value_log` — guarantees restored cached variable assignments and prefix steps always appear verbatim in trace output and `ScenarioFailure` dumps, tagged with `CacheRestored { prefix_steps, snapshot_key }`!)
     - `project: Option<ProjectDocument>`, `cad_doc: Option<Arc<CadDocument>>` (or cloned `CadDocument`), `primary_model_bytes`, `model_files`, `cad_revision`, `toolpath_cache: ToolpathCache` (`Arc`-backed), `active_setup_idx`, `cursor: WorldCursor`, and pure-data domain state slots.
   - **Never** caches non-`Clone` RAII temp dirs (`TempExtractGuard`), OS sockets, background threads, or GPU resources — any `Given` allocating disk/socket/live-GUI handles marks `world.prefix_cache_eligible = false` and stops snapshot promotion cleanly.
3. **Per-Backend Strategy:**
   - **`InProcessDriver`:** Caches `(PrefixSnapshot, UndoHistory)` directly (`< 1–2 ms` clone), skipping repeated `MonstertruckKernel` B-Rep tessellation and baseline toolpath generation.
   - **`CliDriver`:** Reuses the exact same `BddWorld` `PrefixSnapshot` (since `CliDriver` re-materializes temp workspaces from `BddWorld` on demand via `write_project_and_models`).
   - **`McpDriver`:** Reuses `BddWorld` `PrefixSnapshot` for standard in-process `McpSession` scenarios; **strictly bypasses** caching whenever `active_http.is_some()` (live loopback TCP socket / thread in `LiveLoopbackMcpHttp`).
   - **`GuiDriver` (Hybrid Scene-Snapshot Re-Install — NEVER Clone `egui::Context` or `wgpu`!):**
     - Never clones `ChipCutterApp`, `egui::Context`, `JobDispatcher`, or `wgpu`/Vulkan handles.
     - Reuses cached immutable `PrefixSnapshot` (`ProjectDocument`, `Arc<CadDocument>`, `Arc<CadPicker>`, `Arc<TopologyGraph>`, `ToolpathCache`, `world.vars`, `world.value_log`) and fast-installs into a fresh headless `ChipCutterApp` via `install_headless_scene(...)`.
     - Interactive `@gui` scenarios whose `Given` mutates live widget/modal/viewport/embedded-MCP state bypass driver snapshotting and share only immutable `Arc<CadDocument>`/`Arc<CadPicker>` geometry caches.
4. **Equivalence & Parity Proof (Mandatory If Built):**
   - Provide `CHIP_BDD_PREFIX_CACHE=0` (`--no-prefix-cache` on `bdd-report`).
   - Verify `100%` identical pass/fail/NYS counts, identical `world.vars` reproducibility on failure dumps, and deterministic results with cache enabled vs disabled, plus measure and report before/after wall-clock speedup and cache hit rate.
   - If caching is enabled, update the single-behavior scenario rule in `behavior/RULES.md` to explicitly note that standalone Undo/Redo (and other `When`-as-`Given`) scenarios rely on per-backend step-state caching to preserve test performance, so authors never need to bundle Undo/Redo into feature scenarios for speed.

---

## 2. Zero-Allowlist Honesty Guard Ratification & Negative-Assertion Unit Tests Audit

1. Verify `crates/chip-bdd/tests/honesty_guards.rs` has **`16/16` passing tests** and **strictly empty (`&[]`) allowlists** on all 8 new static clarity checks:
   - `no_when_then_oscillation` (`0` allowlisted)
   - `no_vague_then_phrasing` (`0` allowlisted)
   - `no_positive_negative_bundling` (`0` allowlisted)
   - `no_side_effect_undo_bundling` (`0` allowlisted)
   - `when_complexity_ceiling` (`0` allowlisted)
   - `driver_call_fanout_ceiling` (`0` allowlisted across `driver/{cli,mcp,gui}/` and `steps/`)
   - `all_scenario_variables_declared` (`0` allowlisted)
   - Legacy ceilings ratcheted: `OpPassModifier <= 95` (down from `112`), `MAX_TOTAL_TRY_FNS <= 35` (down from `49`), and `0` allowlist entries on all pre-existing CI honesty checks.
2. Audit every new/modified `Then` verifier introduced across `p48-m1`–`p48-m5` to confirm deterministic negative-assertion unit tests exist in `p48_m2_negative_tests.rs`..`p48_m5_negative_tests.rs` (closing any gap in `p48_m6_negative_tests.rs`) per the behavior testing rules.

---

## 3. Honest Live 4-Backend LLVM Coverage Baseline (Zero Artificial Padding)

1. Run `python3 scripts/bdd_coverage.py --update-ledger` across all 4 backends (`in-process`, `cli`, `gui`, `mcp`) with `WGPU_BACKEND=vulkan`.
2. Verify `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` (`5/5` mathematical deduplication proofs passing, `0` double-counting).
3. **Honest Baseline Policy:**
   - Record the exact post-cleanup combined line & branch coverage (`Core 18`, `All 20`, and all 20 individual crates) compared against `v0.47.0` (`Core 18: 82.16% L / 62.15% B`; `All 20: 82.46% L / 62.05% B`).
   - **Do NOT** pad or distort any BDD scenario to chase back lines that were only covered via smuggled side work (`nine_square_holes.step`, 25-command CLI option sweeps, etc.).
   - If any crate dips below `80.0%` after removing smuggled coverage, publish a clean **Post-Phase-48 Honest Coverage Gap Table** in `000-overview.md` and `docs/progression-analysis.md` listing the exact crate, delta, uncovered modules, and whether each uncovered area belongs in crate-level `#[cfg(test)]` unit tests vs. a future dedicated BDD behavioral scenario.

---

## 4. Specification, Progression, & Full `AGENTS.md` §4 Release Gate

1. Synchronize:
   - `specs/12-behavior-testing.md` (document native `Scenario Outline:` + `Examples:`, randomized `$<name>` Scenario Variables, `world.value_log` & `--trace`/`CHIP_BDD_TRACE`, the consolidated `7`-rule `behavior/RULES.md`, all `16` static `honesty_guards.rs` checks, and the caching benchmark outcome).
   - `specs/10-roadmap.md` & `plans/p048-bdd-clarity-outlines-and-guards/000-overview.md` (mark `Completed`, record verified metrics, check off all exit criteria).
   - `scripts/update_progression.py` (add `p48-m1`–`p48-m6` milestone entries, run `--check-step-stats-parity --check-coverage-ledger` and `--update-html`), `docs/progression.html`, and `docs/progression-analysis.md`.
2. Pass every `AGENTS.md` §4 release gate check cleanly:
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
   - `cargo test --locked -p chip-bdd --test honesty_guards` (`16/16`, `0` new-check allowlists)
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
   - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
   - `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`
   - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
   - Verify `0` production `.rs` files across the entire workspace exceed `2,500` LOC.
