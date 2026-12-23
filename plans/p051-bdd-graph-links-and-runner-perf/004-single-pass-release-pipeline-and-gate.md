[Phase 51 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p51-m4 — Single-Pass Coverage/Correctness Pipeline, Deduplicated Release Gate, & Convergence

**Wave:** 3 *(Convergence — runs after `p51-m1`, `p51-m2`, and `p51-m3` land on the Phase 51 branch)*
**Branch / Worktree:** `phase-51-m4` / `../ChipCutter-wt-p51-m4`

---

## 1. Goal

Eliminate redundant BDD suite executions across development, phase convergence, and release cuts by:
1. Unifying **correctness verification + LLVM coverage + timing/prefix-cache telemetry** into a single pass in `scripts/bdd_coverage.py` + `bdd-report`, with zero duplicate seed-0 executions when running multi-seed fuzzing (`--seed-offset`).
2. Replacing redundant debug `in-process` BDD runs during workspace verification with a fast, zero-coverage-loss split (`cargo test --locked --workspace --exclude chip-bdd` + targeted `chip-bdd` unit/meta/`honesty_guards` runs + single-pass `bdd_coverage.py` / `bdd-report`).
3. Adding an auditable, mechanical **non-code-change version-bump release gate** (`scripts/check_release_diff.py`) documented in `AGENTS.md` so pure version/doc/golden-header release commits verify all required invariants without re-running a duplicate multi-seed sweep when zero Rust logic or `.feature` files changed.
4. Synchronizing all specs, progression dashboards, coverage ledger, interactive step graph, and overview docs, and closing Phase 51 cleanly through the streamlined verification gate.

---

## 2. Owned Files

- `crates/chip-bdd/src/lib.rs` *(add `seed_offset` / structured JSON `MultiDriverReport` serialization support)*
- `crates/chip-bdd/src/bin/bdd_report.rs` *(add `--seed <u64>`, `--seeds <N>`, `--seed-offset <usize>`, `--report-json <path>`)*
- `scripts/bdd_coverage.py` *(single-pass correctness + coverage + timing/cache telemetry, `--jobs`, `--seeds`, `--report-json` ingestion, optional `--extra-seeds-uninstrumented` or documented two-stage zero-duplicate-seed flow)*
- `scripts/check_release_diff.py` *(NEW mechanical non-code release-bump diff classifier)*
- `scripts/tests/test_bdd_coverage.py` *(expanded tests for telemetry ingestion & single-pass correctness gate)*
- `scripts/tests/test_check_release_diff.py` *(NEW unit tests for release-diff classification)*
- `scripts/update_progression.py` *(Phase 51 milestone narrative + refreshed step-graph/coverage integration)*
- `AGENTS.md` *(§1 & §4 streamlined verification checklist + non-code version-bump gate)*
- `specs/12-behavior-testing.md` *(parallel runner benchmark table, `--jobs` / `--cache-mode` / `--seed-offset` docs, single-pass pipeline)*
- `specs/14-bdd-step-graph.md` *(final parity review after `p51-m2`)*
- `specs/10-roadmap.md` *(update Phase 51 summary to `Completed` upon landing)*
- `plans/p051-bdd-graph-links-and-runner-perf/000-overview.md` *(record final empirical benchmark table & check off exit criteria)*
- `docs/{bdd-coverage.json,progression.html,bdd-step-graph.html,progression-analysis.md}`

---

## 3. Detailed Design & Deduplication Accounting

### 3.1 Where the `34–38` Redundant Driver Runs Came From (Before Phase 51)
Under the `v0.50.0` `AGENTS.md` §4 checklist across a phase-convergence (`pXX-m6`) + version-bump release (`v0.XX.0`) cycle:
- `cargo test --locked --workspace` executed all `1,368` `in-process` BDD scenarios in unoptimized debug mode (`1` driver run).
- Four separate `CHIP_BDD_DRIVER=<d> cargo test --locked -p chip-bdd` commands executed all 4 drivers again in debug mode (`4` driver runs).
- `CHIP_BDD_SEEDS=3 bdd-report --driver all --fail-on-unsupported --fail-on-ignored` executed `3 seeds × 4 drivers` (`12` driver runs).
- `python3 scripts/bdd_coverage.py --update-ledger` executed `1 seed × 4 drivers` under LLVM instrumentation (`4` driver runs) — re-running seed `0` identically to the first seed of `bdd-report`.
- Repeating the verification suite on a pure version-bump release commit (`v0.XX.0`, touching only `Cargo.toml`, `Cargo.lock`, docs, golden headers, and Flatpak metadata) added another `13–17` redundant driver runs (`34–38` total driver runs!).

### 3.2 Single-Pass Correctness + Coverage + Telemetry (`bdd-report` + `scripts/bdd_coverage.py`)
1. **Structured Report Telemetry & Seed-Range Flags in `bdd-report`:**
   - Add `--seed <u64>` (overrides `CHIP_BDD_SEED`), `--seeds <N>` (overrides `CHIP_BDD_SEEDS`, default `1`), and `--seed-offset <usize>` (default `0`, running iterations `seed_offset .. seed_offset + seeds`).
   - Add `--report-json <path>` writing a deterministic machine-readable JSON summary of `MultiDriverReport`: per-driver `total`, `applicable`, `supported`, `passed`, `failed`, `ignored`, `disabled`, `unsupported`, `not_applicable`, `elapsed_secs`, `jobs`, `cache_mode`, `base_seed`, `seed_offset`, `seed_iterations`, and `prefix_cache_stats` (hit rates, reused `Given` steps, stored/bypassed snapshots).
2. **Authoritative Single-Pass Execution in `scripts/bdd_coverage.py`:**
   - Invoke the instrumented `bdd-report` (`[profile.bdd-coverage]`, `cfg(test) = false`) with `--driver <drv> --fail-on-unsupported --fail-on-ignored --jobs <cov_jobs> --report-json <work_dir>/reports/<drv>.json` (default `--cov-jobs 1` per OS process alongside 4 concurrent driver processes with `RAYON_NUM_THREADS=1` to avoid LLVM counter false sharing while utilizing 4 cores cleanly).
   - Parse structured `<drv>.json` directly (falling back to terminal scoreboard regex only for offline replay / legacy tests) so `bdd_coverage.py` records and prints per-driver pass/fail parity, wall-clock duration, and prefix-cache hit rates alongside the `5/5` mathematically verified LLVM line+branch deduplication proofs!
   - Never re-run seed `0`: for thorough `3`-seed phase-convergence sweeps (`pXX-m6`), run:
     1. `python3 scripts/bdd_coverage.py --update-ledger` → verifies **seed `0`** across all 4 drivers (`3,788/3,788`, `0` NYS, `0` `@ignore`) AND produces verified `docs/bdd-coverage.json` + timing/cache telemetry in one pass (`4` driver runs).
     2. `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored` → runs ONLY **seeds `1` and `2`** at full parallel release speed (`8` fast parallel driver runs, zero duplicate seed `0`!).
   - Also expose an optional convenience flag `--extra-seeds <K>` (or `--total-seeds <N>`) on `bdd_coverage.py` if desired, or keep the two explicit composable commands clearly documented in `AGENTS.md` §4 (preferring explicit composable commands so CI and humans see every step clearly).

### 3.3 Eliminating Redundant Debug `in-process` BDD Runs in Workspace Tests
- Update `AGENTS.md` §4 verification checklist to mirror `.github/workflows/ci.yml`:
  1. `WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd` — runs every unit, physics-oracle, golden G-code, CLI, MCP, and GUI test across all 20 product crates without triggering 1,368 unoptimized debug BDD tests.
  2. `cargo test --locked -p chip-bdd --lib --test honesty_guards` — runs all `chip-bdd` harness/template/cache/provenance/negative-assertion unit tests and all `17/17` static `honesty_guards`.
  3. `cargo test --locked -p chip-bdd --test behavior_scenarios -- all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops` — runs all 4 compile-time catalog meta-audits in `< 1 s`.
  4. Unified release/coverage BDD execution (single-pass `bdd_coverage.py` for seed `0` + parallel release `bdd-report --seed-offset 1 --seeds 2` for seeds `1..3`).
- Preserves **100%** of test coverage (every single `#[test]` and every single BDD scenario across all 4 drivers and 3 seeds still runs), while eliminating `5` redundant slow debug driver runs per sweep!

### 3.4 Auditable Non-Code Version-Bump Release Gate (`scripts/check_release_diff.py` & `AGENTS.md`)
- Create a small, strictly audited stdlib-only script `scripts/check_release_diff.py --base <commit_or_tag> [--head HEAD]`:
  - Runs `git diff --name-only <base>..<head>` and inspects every changed path (and line-level diff for `Cargo.toml` / `crates/chip-bdd/Cargo.toml` / `crates/chip-cli/tests/golden/`).
  - Returns exit `0` (`NON_CODE_RELEASE_BUMP`) **iff every single change** falls strictly inside the mechanical allowlist:
    - `Cargo.toml` & `crates/chip-bdd/Cargo.toml`: **only** `version = "..."` or workspace member path-dep `version = "..."` lines changed (no dependency/feature/profile/lint changes!).
    - `Cargo.lock`: workspace crate version entries only.
    - `crates/chip-cli/tests/golden/**`: **only** comment header version lines (e.g., `(Generated by ChipCutter v0.XX.0)`) changed — any G-code motion/parameter change immediately rejects with exit `1`!
    - `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`
    - `docs/**`, `plans/**`, `specs/**`, `BACKLOG.md`, `AGENTS.md`, `README.md`, `CHANGELOG.md`, `DEVELOPMENT.md`, `ARCHITECTURE.md`
  - Any change to `*.rs`, `*.wgsl`, `behavior/**/*.feature`, `scripts/**`, or non-version lines in `Cargo.toml` / goldens exits `1` (`CODE_OR_BEHAVIOR_CHANGED`), requiring the full 3-seed gate!
- Document the exact **Release Version-Bump Gate** in `AGENTS.md` §1 & §4:
  - If `python3 scripts/check_release_diff.py --base <verified-pXX-mK-commit>` exits `0`: run `cargo fmt --all -- --check`, both `cargo clippy` targets, `WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd`, `chip-bdd` unit/meta/`honesty_guards`, `cli_docs_parity` + `21/21` goldens, `cargo deny` (both feature sets), and **single-pass** `python3 scripts/bdd_coverage.py --update-ledger` (which refreshes `docs/bdd-coverage.json` at `v0.XX.0` AND re-verifies all `3,788/3,788` scenarios on seed `0` across all 4 drivers with `--fail-on-unsupported --fail-on-ignored`), skipping the duplicate uninstrumented 3-seed sweep!
  - If `check_release_diff.py` exits `1`: run the full 3-seed sweep (`bdd_coverage.py` seed `0` + `bdd-report --seed-offset 1 --seeds 2`).

---

## 4. Convergence & Documentation Synchronization

1. Record the finalized empirical `p51-m3` benchmark table in both `plans/p051-bdd-graph-links-and-runner-perf/000-overview.md` and `specs/12-behavior-testing.md`.
2. Update `AGENTS.md` (§1 & §4), `specs/12-behavior-testing.md`, `specs/14-bdd-step-graph.md`, and `specs/10-roadmap.md` (marking Phase 51 `Completed`).
3. Refresh `docs/bdd-coverage.json` via single-pass `python3 scripts/bdd_coverage.py --update-ledger`, verify `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`.
4. Add the Phase 51 milestone entry to `scripts/update_progression.py`, run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/update_progression.py --update-html` (regenerating both `docs/progression.html` and `docs/bdd-step-graph.html`), verify `python3 scripts/generate_bdd_step_graph.py --check`, and update `docs/progression-analysis.md`.

---

## 5. Full Phase 51 Verification Gate

```bash
# 1. Formatting, dual Clippy, & dual cargo-deny
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny --no-default-features --features chip-gui/flatpak-portal check

# 2. Deduplicated workspace tests + chip-bdd unit/meta/honesty guards
WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd
cargo test --locked -p chip-bdd --lib --test honesty_guards
cargo test --locked -p chip-bdd --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound \
  all_feature_personas_are_defined \
  no_runner_mechanic_tags_in_feature_files \
  no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + LLVM coverage + telemetry
python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Zero-duplicate-seed-0 multi-seed fuzzing (Seeds 1 & 2, parallel release bdd-report)
WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- \
  --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Progression, step-graph --check, & complete Python unit test suite
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/update_progression.py --update-html
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
```

---

## 6. Exit Criteria

- [ ] `bdd-report` supports `--seed`, `--seeds`, `--seed-offset`, and `--report-json` with deterministic unit test coverage.
- [ ] `scripts/bdd_coverage.py` ingests structured `bdd-report --report-json` telemetry (pass/fail/timing/prefix-cache) while serving as the authoritative single-pass seed-0 correctness + coverage gate (`5/5` dedup proofs, `0` double-counting).
- [ ] `scripts/check_release_diff.py` mechanically distinguishes pure non-code version-bump commits from code/behavior/golden-motion changes, verified by unit tests in `scripts/tests/test_check_release_diff.py`.
- [ ] `AGENTS.md`, `specs/12-behavior-testing.md`, `specs/14-bdd-step-graph.md`, `specs/10-roadmap.md`, `plans/p051-bdd-graph-links-and-runner-perf/000-overview.md`, `docs/bdd-coverage.json`, `docs/progression.html`, `docs/bdd-step-graph.html`, and `docs/progression-analysis.md` are fully synchronized and verified.
- [ ] All `1,368` Active BDD scenarios remain untouched and passing (`3,788/3,788` per seed, `0` `@ignore`, `0` `@disabled`, `0` NYS, `17/17` `honesty_guards` at `0` allowlists), all Rust & Python tests pass, `0` `.rs` files `> 2,500` LOC, and `0` new external Rust crates.
