[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 62 — SLOC Reduction, BDD Harness Consolidation, & Integration Test Streamlining (Shipped — v0.62.0, p62-m1–p62-m5)

**Bottom Line:** Phase 62 delivered a strictly net-negative **`-47,822` net Rust LOC** (`800,982 -> 753,160` LOC, **`-5.97%`** workspace-wide across `433` `.rs` files) consolidation while **removing zero tests, zero scenarios, and zero behavioral assertions** across the entire workspace. Integration test binaries were consolidated from **`86` down to `27`** (`-68.6%` link targets), **`chip-gui` live behavior-test-only LLVM line coverage increased from `80.01%` to `80.44%` (`+0.43 pp`)**, and live combined coverage lifted to **`Core 18: 80.37%` L / `60.65%` B** and **`All 20: 80.43%` L / `60.52%` B** (`5/5` exact proofs, `14,316/14,316` 4-driver × 3-seed PASS). Milestones `p62-m1` through `p62-m4` carried **zero `.feature` edits**; the approved `.feature`-touching single-use step template consolidation landed cleanly in isolated Commit 1 (`013e05fb`, `-4,548` net Rust LOC, lifting template reuse from `26.64%` to **`32.95%`**) ahead of the final convergence gate in Commit 2.

All work stays within the existing 21-crate workspace with **zero new external Rust crates**, **zero new product features**, **zero breaking `.chip.toml` project-file schema changes**, and **zero removed unit, integration, or BDD tests**.

---

## Key Outcomes & Approved Scope

1. **Headless API Cleanup & Full-Retention Integration Test Consolidation (`p62-m1` — Parallel Tracks `1A || 1B`, Zero `.feature` Diff, Zero Tests Removed):**
   - **Track 1A (`crates/chip-gui/` only):** Keep **100% of existing GUI unit and integration tests** (`0` tests removed, including all tests in `headless_api/tests.rs` and all `9` GUI integration test modules) and keep the `6` `chip-gui/tests/`-only headless helpers serving active tests. Consolidate `crates/chip-gui/tests/` from `9 -> 4` binaries (`gui_mcp_e2e` absorbing `gui_mcp_integration` with shared HTTP/JSON-RPC/headless-app harness; `gui_workspace_suite` consolidating `workspace_polish`, `tabbed_workspace`, `mesh_25d_inspector`, `backplot_gui_tests`, and `empty_project_fixtures_viewport` with shared workspace/viewport helpers; keeping exact CI-pinned `ui_hygiene_guards` and `docs_samples_parity`). In `crates/chip-gui/src/app/headless_api/`, deduplicate repetitive command/runner wrappers (`ui_actions.rs`, `setup_sketch.rs`, `workholding.rs`, `profiles_tools.rs`) and shared test-runner helpers in `headless_api/tests.rs`, collapse `71` `active_tab[_mut]_checked` error blocks and `19` unhit `unexpected ... outcome` arms, `#[cfg(test)]`-gate `3` unit-test-only `pub fn`s (`110` production LOC, keeping all unit tests), and remove only the `13` genuinely dead zero-caller `pub fn`s (`239` LOC, zero callers anywhere including all tests) — delivering **`-1,500` to `-2,500` net LOC** while **increasing** `chip-gui` live LLVM line coverage from `80.01%` to **`>= 80.15%`**.
   - **Track 1B (all other `crates/*/tests/` only):** Keep **100% of existing non-GUI integration tests** (`484` total workspace integration tests preserved, `0` tests removed). Consolidate kept non-CI-pinned integration test binaries into per-crate suite directories (`tests/<suite>/main.rs`, cutting workspace integration binaries from `86` down to `~24–28` while preserving every exact CI-invoked `--test <name>` target) and deduplicate shared CLI/MCP/project/CAM/sim/stock/CAD/tools test-runner and fixture scaffolding in per-suite `common.rs` modules — delivering **`-3,000` to `-6,000` net LOC** at `0.00 pp` LLVM coverage impact.
2. **BDD Parameter, Assertion, & World-State Macros (`p62-m2` — Sequential, Zero `.feature` Diff, Zero Tests Removed):**
   - Introduce `define_step_param!` across `crates/chip-bdd/src/steps/params/` (`249` enums / `8,352` LOC -> `-5,000` to `-5,600` LOC), roll `ensure_step!`, `ensure_approx_eq!`, and `require_state!` in `steps/common.rs` across `4,360` assertions and `2,418` missing-state guards (`-8,000` to `-14,000` LOC), and consolidate `35` mirrored state slots across `world.rs` and `prefix_cache.rs` into `PureDomainStates` (`-350` to `-500` LOC).
3. **Step Dispatch Tables & Negative-Test Harness Macros (`p62-m3` — Sequential, Zero `.feature` Diff, Zero Tests Removed):**
   - Roll `assert_rejects_mutations!`, a shared `negative_tests/mod.rs` harness, and `Default` fixtures across all `38` `negative_tests/` files plus `param_negative_tests.rs` (`-5,500` to `-10,000` LOC, preserving `100%` of mutation checks), and replace repetitive step dispatch/verifier wrappers across `cli_full_parity/`, `gui/inspector_coverage/`, `gui/shell_panels_coverage/`, `mcp_edge_coverage.rs`, and all `5` `*_command_parity/` directories with `#[track_caller]`-preserving registration tables (`-4,500` to `-9,000` LOC) verified against `docs/bdd-step-graph.html` line attribution.
4. **BDD Driver Boilerplate & Cross-Driver Router Cleanup (`p62-m4` — Sequential, Zero `.feature` Diff, Zero Tests Removed):**
   - Eliminate mechanical boilerplate across all four drivers (`cli_args!` + `CliDriver::with_project_workspace` + human/JSON pair tables; `McpDriver::with_surface_session` + shared fault probes; `InProcessDriver` session/fault helpers + moving `99` `not_applicable` single-surface variants out of 4-way enums; `GuiDriver` `UiDriver`/`ModalDriver`/scene-install helpers) while strictly preserving `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, and `0 / 0 / 0 / 0` direct sites (`100.0%`) in `scripts/command_burndown.py` (`-12,000` to `-24,000` net LOC).
5. **Isolated `.feature` Template Consolidation & Phase 62 Convergence Gate (`p62-m5` — Two-Commit Sequential Gate, Zero Tests Removed):**
   - **Commit 1:** Collapse high-density single-use exact steps (`1,965` of `2,185` literal registrations) onto cohesive lowercase `kebab-case` parameterized templates (`<= 8` variants per enum where needed so `19/19` `honesty_guards` stay at `0` allowlists, `0` unused bindings, `0` unused variants) in an isolated reviewable `.feature` commit (`-4,000` to `-7,000` net LOC, `0` lost scenarios or assertions).
   - **Commit 2:** Run the single-pass 4-driver × 3-seed + live LLVM coverage gate (`scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`), verify `Core 18 >= 80.0%` L / `>= 60.0%` B, `All 20 >= 80.0%` L / `>= 60.0%` B, and `chip-gui >= 80.15%`, confirm `0` removed tests across unit, integration (`484`), and BDD (`1,651` Active scenarios) suites, pass all `106/106` Python tests and static guards, and refresh `docs/progression.html`, `docs/progression-analysis.md`, `docs/bdd-step-graph.html`, and `specs/{10,12}`.

---

## SLOC Reduction Budget & Coverage Safeguard Matrix

| Milestone | Scope | Baseline LOC (`v0.61.0`) | Conservative Net SLOC | Stretch Net SLOC | Tests Removed | `.feature` Edits | LLVM Coverage Impact |
| :--- | :--- | ---: | ---: | ---: | :---: | :---: | :--- |
| `p62-m1` (`1A`) | `crates/chip-gui/src/app/headless_api/` + `crates/chip-gui/tests/` (`9 -> 4` binaries) | `14,563` | `-1,500` | `-2,500` | `0` | `0` | **`chip-gui >= 80.15%`** (net increase from `80.01%`) |
| `p62-m1` (`1B`) | All non-GUI `crates/*/tests/` (`86 -> ~24–28` workspace binaries) | `64,436` | `-3,000` | `-6,000` | `0` | `0` | `0.00 pp` (`tests/` excluded) |
| `p62-m2` | `chip-bdd/src/{steps/params/, steps/, world.rs, prefix_cache.rs}` | `163,269` | `-13,350` | `-20,100` | `0` | `0` | `0.00 pp` (`chip-bdd` excluded) |
| `p62-m3` | `chip-bdd/src/{negative_tests/, param_negative_tests.rs, steps/}` | `182,211` *(shared)* | `-10,000` | `-19,000` | `0` | `0` | `0.00 pp` (`chip-bdd` excluded) |
| `p62-m4` | `chip-bdd/src/{driver/, workflows/}` | `85,286` | `-12,000` | `-24,000` | `0` | `0` | `0.00 pp` (`chip-bdd` excluded) |
| `p62-m5` (`Commit 1`) | Isolated single-use step consolidation (`behavior/` + `steps/`) | `1,965` literal steps | `-4,000` | `-7,000` | `0` | Isolated | `0.00 pp` (net behavioral parity) |
| `p62-m5` (`Commit 2`) | Convergence gate, dashboards, & specs | — | `0` | `0` | `0` | `0` | Live 4-backend verification |
| **Phase 62 Total** | **Workspace (`800,982` LOC baseline)** | **`344,959` targeted** | **`-43,850` to `-59,000`** | **`-66,000` to `-78,600`** | **`0`** | **`p62-m5` Commit 1 only** | **`Core 18 >= 80.0%` / `All 20 >= 80.0%` / `chip-gui >= 80.15%`** |

### Baseline (`v0.61.0`) vs. Phase 62 Verified Result

| Metric | Post-Phase 61 Baseline (`v0.61.0`) | Phase 62 Target | Verified Result |
| :--- | :--- | :--- | :--- |
| Total workspace Rust LOC (`*.rs`) | `800,982` LOC (`344,959` in targeted scope) | **`-43,850` to `-59,000` conservative** (`-66,000` to `-78,600` stretch) | **`753,160` LOC (`-47,822` net Rust LOC, `-5.97%`)** |
| Integration test binaries (`crates/*/tests/`) | `86` binaries (`1,303` non-BDD tests total) | **`~24–28` binaries** (`-67%` to `-72%`), **`0` tests removed** | **`27` binaries (`-68.6%`), `1,303` non-BDD tests + `435` `chip-bdd --lib` tests (`0` removed)** |
| `chip-gui` live LLVM line coverage | `80.01%` (`57,467 / 71,826`) | **`>= 80.15%`** (net increase) | **`80.44%` (`57,199 / 71,105`, `+0.43 pp`)** |
| `Core 18` / `All 20` live LLVM coverage | `Core 18: 80.24%` L / `60.62%` B; `All 20: 80.30%` L / `60.49%` B | **`Core 18 >= 80.0%` L / `>= 60.0%` B; `All 20 >= 80.0%` L / `>= 60.0%` B** (`5/5` proofs) | **`Core 18: 80.37%` L / `60.65%` B; `All 20: 80.43%` L / `60.52%` B** (`5/5` proofs, `16/20 >= 80%`) |
| Active BDD catalog & 4-driver × 3-seed parity | `1,651` Active scenarios (`166` files) / `4,772/4,772` per seed (`14,316/14,316`) | **`0` lost scenarios or assertions**, `100%` 4-driver × 3-seed PASS | **`1,651` Active scenarios, `4,772/4,772` per seed (`14,316/14,316`), `32.95%` / `3.53×` template reuse (`788` templates)** |
| Static & encapsulation guards | `19/19` `honesty_guards` (`0` allowlists), `7/7` `command_encapsulation_guard` (`0/0/0/0`), `106/106` Python tests | **`19/19` `honesty_guards` (`0` allowlists), `7/7` `command_encapsulation_guard` (`0/0/0/0`), all Python tests** | **`19/19` `honesty_guards` (`0` allowlists), `7/7` `command_encapsulation_guard` (`0/0/0/0`, `1,353` cmd = `100.0%`), `107/107` Python tests** |
| Files `> 2,500` LOC & new external crates | `0` `.rs` files `> 2,500` LOC; `0` new external crates | **`0` `.rs` files `> 2,500` LOC; `0` new external crates** | **`0` `.rs` files `> 2,500` LOC (max `2,438` LOC); `0` new external crates** |

---

## Execution DAG & Disjoint Ownership Matrix

```text
main (v0.61.0 / edff2e83 baseline)
 │
 ├── Wave 1 (2 Disjoint Parallel Tracks — Zero .feature Diff, Zero Tests Removed):
 │    ├── Track 1A (chip-gui ONLY):
 │    │    crates/chip-gui/src/app/headless_api/**
 │    │    crates/chip-gui/tests/**
 │    │
 │    └── Track 1B (Non-GUI Integration Tests ONLY — zero chip-gui edits):
 │         crates/{chip-cli,chip-mcp,chip-project,chip-cam,chip-sim,chip-stock,
 │                 chip-cad,chip-tools,chip-post,chip-bvh,chip-cl,chip-demos,
 │                 chip-gcode}/tests/**
 │
 ├── Wave 2 (Sequential — BDD Param, Assertion, & World-State Macros, Zero .feature Diff):
 │    └── p62-m2  crates/chip-bdd/src/{steps/params/**,steps/common.rs,steps/**,
 │                                     world.rs,prefix_cache.rs}
 │
 ├── Wave 3 (Sequential — Negative-Test Harness & Dispatch/Verifier Tables, Zero .feature Diff):
 │    └── p62-m3  crates/chip-bdd/src/{negative_tests/**,param_negative_tests.rs,
 │                                     steps/cli_full_parity/**,steps/gui/inspector_coverage/**,
 │                                     steps/gui/shell_panels_coverage/**,
 │                                     steps/mcp_edge_coverage.rs,steps/*_command_parity/**}
 │
 ├── Wave 4 (Sequential — Driver Boilerplate & Router Cleanup, Zero .feature Diff):
 │    └── p62-m4  crates/chip-bdd/src/{driver/**,workflows/**},
 │                scripts/command_burndown.py (if workflows/ path alignment needed)
 │
 └── Wave 5 (Sequential — Two-Commit Gate):
      ├── p62-m5 Commit 1 (Isolated .feature Template Consolidation):
      │    behavior/**/*.feature, crates/chip-bdd/src/steps/**
      └── p62-m5 Commit 2 (Convergence Gate, Dashboards, & Specs):
           docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html},
           specs/{10-roadmap.md,12-behavior-testing.md},
           plans/p062-sloc-and-test-consolidation/000-overview.md
```

| Milestone | Wave | Parallelism | Branch / Worktree | Primary Owned Scope | Tests Removed | `.feature` Edits |
| :--- | :---: | :--- | :--- | :--- | :---: | :---: |
| `p62-m1` | 1 | `1A \|\| 1B` | `phase-62-m1-{a,b}` / `../ChipCutter-wt-p62-m1-{a,b}` | `1A`: `crates/chip-gui/` (`headless_api/` + `chip-gui/tests/` `9 -> 4` binaries); `1B`: all non-GUI `crates/*/tests/` (`86 -> ~24–28` binaries) | `0` | `0` |
| `p62-m2` | 2 | Sequential | `phase-62-m2` / `../ChipCutter-wt-p62-m2` | `define_step_param!`, `ensure_step!`/`ensure_approx_eq!`/`require_state!`, `PureDomainStates` | `0` | `0` |
| `p62-m3` | 3 | Sequential | `phase-62-m3` / `../ChipCutter-wt-p62-m3` | `assert_rejects_mutations!` + `negative_tests/` harness + `#[track_caller]` step registration tables | `0` | `0` |
| `p62-m4` | 4 | Sequential | `phase-62-m4` / `../ChipCutter-wt-p62-m4` | `CliDriver`, `McpDriver`, `InProcessDriver`, `GuiDriver` boilerplate & single-surface router cleanup | `0` | `0` |
| `p62-m5` | 5 | Sequential | `phase-62-m5` / `../ChipCutter-wt-p62-m5` | Commit 1: isolated single-use step template consolidation; Commit 2: full 3-seed + LLVM convergence & dashboards | `0` | Commit 1 only |

---

## Milestones

### Milestone p62-m1 — Headless API Cleanup & Full-Retention Integration Test Consolidation ([`001-headless-api-and-test-consolidation.md`](001-headless-api-and-test-consolidation.md))
- Execute two strictly disjoint parallel tracks (`1A || 1B`) with **zero tests removed** and zero `.feature` edits: `1A` consolidates `crates/chip-gui/tests/` (`9 -> 4` binaries with shared HTTP/workspace harnesses) and cleans `crates/chip-gui/src/app/headless_api/` (deduplicating wrappers/test helpers, removing `13` dead zero-caller functions, `#[cfg(test)]`-gating `3` unit-test-only helpers, collapsing unhit error closures so `chip-gui` LLVM line coverage **increases** to `>= 80.15%`, `-1,500` to `-2,500` net LOC); `1B` consolidates non-GUI `crates/*/tests/` into per-crate suite directories with shared `common.rs` runners (`86 -> ~24–28` workspace binaries, `484` integration tests preserved, `-3,000` to `-6,000` net LOC).

### Milestone p62-m2 — BDD Step Parameter, Assertion, & World-State Macros ([`002-bdd-param-and-assertion-macros.md`](002-bdd-param-and-assertion-macros.md))
- Replace `250` hand-written `impl StepParam` blocks across `steps/params/` with `define_step_param!`, roll `ensure_step!`, `ensure_approx_eq!`, and `require_state!` across `steps/`, and unify `35` duplicated state slots in `world.rs` and `prefix_cache.rs` behind `PureDomainStates` (`-13,350` to `-20,100` net LOC, zero tests removed, zero `.feature` edits).

### Milestone p62-m3 — Step Dispatch Tables & Negative-Test Harness Macros ([`003-step-dispatch-and-negative-test-macros.md`](003-step-dispatch-and-negative-test-macros.md))
- Introduce `assert_rejects_mutations!`, shared `negative_tests/mod.rs` fixtures, and `Default` test builders across all `38` `negative_tests/` files plus `param_negative_tests.rs`, and collapse repetitive step dispatch and verifier wrappers behind `#[track_caller]`-preserving registration tables verified against `bdd-report --catalog-json` and `generate_bdd_step_graph.py --check` (`-10,000` to `-19,000` net LOC, zero tests or mutation assertions removed, zero `.feature` edits).

### Milestone p62-m4 — BDD Driver Boilerplate & Cross-Driver Router Cleanup ([`004-driver-boilerplate-and-router-cleanup.md`](004-driver-boilerplate-and-router-cleanup.md))
- Consolidate repeated command-arg arrays, workspace/session wrappers, fault-probe loops, `99` `not_applicable` single-surface router arms, and repeated GUI modal/frame/scene-install calls across `crates/chip-bdd/src/{driver/, workflows/}` while keeping `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, and `command_burndown.py` (`0 / 0 / 0 / 0`) invariant (`-12,000` to `-24,000` net LOC, zero tests removed, zero `.feature` edits).

### Milestone p62-m5 — Isolated `.feature` Template Consolidation & Convergence Gate ([`005-feature-template-consolidation-and-convergence.md`](005-feature-template-consolidation-and-convergence.md))
- Land isolated Commit 1 collapsing high-density single-use literal steps onto cohesive lowercase `kebab-case` parameterized templates (`-4,000` to `-7,000` net LOC, `19/19` `honesty_guards` at `0` allowlists, `0` lost scenarios or assertions), then execute Commit 2 single-pass 4-driver × 3-seed + live LLVM coverage (`Core 18 >= 80.0%` L / `>= 60.0%` B, `All 20 >= 80.0%` L / `>= 60.0%` B, `chip-gui >= 80.15%`), `106/106` Python tests, dual `clippy`/`deny`, and synchronized dashboards/specs.

---

## Phase Exit Criteria

- [x] **Zero tests removed across the entire workspace:** Every unit test (including all tests in `headless_api/tests.rs`), every integration test (`1,303` non-BDD workspace tests preserved, `0` removed), every negative-assertion check in `chip-bdd/src/negative_tests/` (`435/435` `chip-bdd --lib` unit tests), and every Active BDD scenario (`1,651` scenarios across `166` `.feature` files) continues to execute and pass.
- [x] Cumulative net SLOC reduction across Phase 62 meets or exceeds the conservative target (**`-47,822` net Rust LOC** across `543cfbf3..HEAD`, `800,982 -> 753,160` LOC, `-5.97%`) with `0` `.rs` files `> 2,500` LOC (max `2,438` LOC) and `0` new external Rust crates.
- [x] Integration test binaries are consolidated from `86` down to **`27`** (`-68.6%` link targets) with shared per-crate test-runner harnesses and every CI-invoked `--test <name>` guard/oracle binary name preserved (`p62-m1`).
- [x] `crates/chip-gui` live behavior-test-only LLVM line coverage **increased** from `80.01%` to **`80.44%`** (`+0.43 pp`, exceeding `>= 80.15%`) while **`Core 18: 80.37%` L / `60.65%` B** and **`All 20: 80.43%` L / `60.52%` B** hold with `5/5` exact deduplication proofs (`p62-m1`, `p62-m5`).
- [x] Milestones `p62-m1` through `p62-m4` produced empty `git diff behavior/`; `p62-m5` Commit 1 (`013e05fb`, `-4,548` net Rust LOC) isolated all `.feature` single-use step template consolidations (`709 -> 788` templates, `26.64% -> 32.95%` template reuse) with `0` lost scenarios, `0` lost behavioral checks, `0` unused bindings, `0` unused enum variants, and exact Rust↔Python `--check-step-stats-parity`.
- [x] Full 4-driver × 3-seed parity (`in-process`, `cli`, `gui`, `mcp`) passed `100%` (`4,772/4,772` per seed, `14,316/14,316` over 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), `19/19` `honesty_guards` passed at `0` allowlists (`zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`), `7/7` `command_encapsulation_guard` passed at `0 / 0 / 0 / 0` direct sites (`1,353` cmd-routed = `100.0%`), `107/107` Python tests passed, `generate_bdd_step_graph.py --check` confirmed accurate `source_file`/`source_line` links, dual `clippy`/`deny` and `cargo fmt --check` passed, and `docs/{bdd-coverage.json,progression.html,bdd-step-graph.html,token-usage.json}` plus `specs/{10-roadmap.md,12-behavior-testing.md}` are synchronized.
