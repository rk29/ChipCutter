[Phase 62 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p62-m5 — Isolated `.feature` Template Consolidation & Convergence Gate

**Wave:** 5 *(Final sequential Phase 62 milestone — split cleanly into Commit 1 isolated `.feature` consolidation and Commit 2 full convergence gate & dashboards)*
**Branch / Worktree:** `phase-62-m5` / `../ChipCutter-wt-p62-m5`

---

## 1. Bottom Line & Goal

Land the user-approved single-use step template consolidation in an **isolated, reviewable Commit 1** (`-4,000` to `-7,000` additional net LOC across `behavior/` and `crates/chip-bdd/src/steps/`, zero tests, scenarios, or behavioral assertions removed), then run **Commit 2** executing the single-pass 4-driver × 3-seed + live LLVM coverage convergence gate (`Core 18 >= 80.0%` L / `>= 60.0%` B, `All 20 >= 80.0%` L / `>= 60.0%` B, **`chip-gui >= 80.15%`**), verifying **`0` removed unit, integration, or BDD tests**, passing `106/106` Python tests and dual `clippy`/`deny`, and synchronizing dashboards and specs.

---

## 2. Commit 1 — Isolated Single-Use Step Template Consolidation (`-4,000` to `-7,000` Net LOC)

> [!NOTE]
> **Contract-Stability Authorization:** Editing `.feature` phrasing to collapse repetitive single-use literal steps onto cohesive parameterized templates is explicitly user-approved under the contract-stability rule in [`behavior/RULES.md`](../../behavior/RULES.md). All `.feature` edits and matching step-binding consolidations MUST land together in **Commit 1** with zero unrelated refactoring, dashboard updates, or product-crate edits so reviewers can audit behavioral equivalence cleanly.

### 2.1 High-Density Consolidation Targets
Target the highest-density clusters among the `1,965` single-use literal registrations (out of `2,185` literal registrations total):
1. `crates/chip-bdd/src/steps/gui/inspector_coverage/` & matching `behavior/gui/` feature files.
2. `crates/chip-bdd/src/steps/gui/shell_panels_coverage/` & matching `behavior/gui/` feature files.
3. `crates/chip-bdd/src/steps/cli_full_parity/` & `crates/chip-bdd/src/steps/cli_command_coverage/` & matching `behavior/automation/cli_*.feature` files.
4. The `5` `crates/chip-bdd/src/steps/*_command_parity/` directories & matching `behavior/` feature files.

### 2.2 Parameterization & Guard Discipline
- **Cohesive lowercase ASCII `kebab-case` `StepParam` enums:** Define every new or expanded enum via `define_step_param!` (from `p62-m2`) with **`<= 8` cohesive variants per enum** where needed so `honesty_guards` stays at **`19/19` PASS with `0` allowlists**.
- **No catch-all mega-enums or unconstrained string wildcards:** Each parameterized template must represent one coherent user action or domain assertion per [`behavior/RULES.md`](../../behavior/RULES.md).
- **Zero removed scenarios, tests, or checks:**
  - Every existing Active scenario (`1,651` scenarios across `166` `.feature` files) and every asserted invariant remains present and executed across all applicable drivers.
  - Keep `0` unused step bindings, `0` unused enum variants, `0` non-`kebab-case` variants, and exact Rust↔Python step-stats parity (`--check-step-stats-parity`).
- **Negative-assertion test alignment:** Update any step-string lookups in `crates/chip-bdd/src/negative_tests/` affected by templated phrasing in Commit 1 so `cargo test -p chip-bdd --lib` passes `100%` with zero removed checks.

---

## 3. Commit 2 — Full Phase 62 Convergence Gate, Dashboards, & Specs

### 3.1 Single-Pass 4-Driver × 3-Seed + Live LLVM Coverage Run
Run the streamlined single-pass convergence command (avoiding duplicate Seed-0 runs):
- `WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`
- Verify:
  - **`100%` 4-driver × 3-seed PASS** (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `0` lost scenarios).
  - **`Core 18 >= 80.0%` lines / `>= 60.0%` branches** and **`All 20 >= 80.0%` lines / `>= 60.0%` branches** (`5/5` exact deduplication proofs, `0` double-counting).
  - **`chip-gui >= 80.15%` lines** (confirming net coverage increase over `v0.61.0`'s `80.01%`).

### 3.2 Dashboards, Specs, & Final Metrics Synchronization
- Regenerate and verify:
  - `docs/bdd-coverage.json` (updated by `--update-ledger`)
  - `docs/progression.html` & `docs/progression-analysis.md` (`python3 scripts/update_progression.py` + `--check-step-stats-parity --check-coverage-ledger --check-command-burndown`)
  - `docs/bdd-step-graph.html` (`python3 scripts/generate_bdd_step_graph.py` + `--check`)
- Synchronize final verified SLOC deltas, binary counts, test retention counts, step-reuse stats, and live LLVM coverage figures in:
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 62 `Completed` with verified summary metrics)
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md)
  - [`plans/p062-sloc-and-test-consolidation/000-overview.md`](000-overview.md) (check off all Phase Exit Criteria and record verified Baseline vs. Result table)

---

## 4. Invariants & Final Convergence Criteria

- **Zero tests removed across all layers:** Unit tests (including all `11` tests in `headless_api/tests.rs`), integration tests (`>= 484` tests across consolidated `crates/*/tests/` suites), negative-assertion checks (`chip-bdd/src/negative_tests/` + `param_negative_tests.rs`), and Active BDD scenarios (`1,651` scenarios across `166` `.feature` files) all remain present and passing.
- **Net SLOC delta:** Cumulative Phase 62 delta meets conservative target **`-43,850` to `-59,000` LOC** (stretch `-66,000` to `-78,600` LOC) measured against `v0.61.0` (`800,982` LOC).
- **Integration binaries:** Consolidated from `86` down to **`~24–28` binaries** (`-67%` to `-72%` link targets), with every CI-invoked `--test <name>` guard/oracle target intact and green.
- **Static & encapsulation guards:** `19/19` `honesty_guards` (`0` allowlists), `7/7` `command_encapsulation_guard` (`0 / 0 / 0 / 0` direct sites / `100.0%`), `ui_hygiene_guards`, `docs_samples_parity`, `cli_docs_parity`, `cli_skill_parity`, `sample_zero_warnings`, `behavior_scenarios` (`4/4`).
- **Python verification suite:** `106/106` tests passing (`scripts/tests/`).
- **Code hygiene:** `0` `.rs` files `> 2,500` LOC, `0` new external Rust crates, `cargo fmt --all -- --check` clean, dual `clippy` (`default` + `flatpak-portal`) clean with `-D warnings`, dual `cargo deny check` (`default` + `flatpak-portal`) clean.

---

## 5. Verification Commands

```bash
# --- After Commit 1 (Isolated .feature Template Consolidation) ---
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored

# --- Commit 2 (Full Phase 62 Convergence Gate) ---
# 1. Format, dual Clippy, dual Deny:
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny check --features flatpak-portal

# 2. Deduplicated workspace tests (confirm 0 tests removed) + chip-bdd unit/meta/honesty guards:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd --tests -- --list | grep ': test$' | wc -l
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops

# 3. Single-pass 4-driver x 3-seed + live LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger

# 4. Dashboards, parity checks, step-graph check, & Python unit suite (106/106):
python3 scripts/update_progression.py
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger --check-command-burndown
python3 scripts/generate_bdd_step_graph.py
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -v

# 5. Final LOC ceiling & cumulative SLOC audit against v0.61.0:
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
git diff --shortstat v0.61.0 -- '*.rs'
```
