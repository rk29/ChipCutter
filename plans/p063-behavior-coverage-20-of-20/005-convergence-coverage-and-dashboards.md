[Phase 63 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p63-m5 — Convergence Gate, Live 4-Backend LLVM Coverage, & Dashboards

**Wave:** 5 *(Final sequential Phase 63 convergence milestone — runs after `p63-m4` lands on `main`)*
**Branch / Worktree:** `phase-63-m5` / `../ChipCutter-wt-p63-m5`

---

## 1. Bottom Line & Goal

Execute the single-pass 4-driver × 3-seed + live 4-backend LLVM coverage gate (`WGPU_BACKEND=vulkan python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`), verify every quantitative line, branch, deduplication-proof, static-guard, encapsulation, and LOC exit criterion, pass `100%` of workspace Rust tests, Python tests, and dual `clippy`/`deny`/`fmt` checks, and synchronize all dashboards and specifications (`docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `specs/{10-roadmap.md,12-behavior-testing.md}`, and [`000-overview.md`](000-overview.md)).

---

## 2. Convergence Gate Deliverables

### 2.1 Single-Pass 4-Driver × 3-Seed + Live 4-Backend LLVM Coverage Verification
Run the unified coverage and multi-seed correctness pass (eliminating duplicate Seed-0 driver runs):
- `WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`
- Confirm every quantitative target in the updated `docs/bdd-coverage.json` ledger:
  1. **100% 4-driver × 3-seed PASS:** `0` failed, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, and `0` modifications to the `166` pre-existing `.feature` files (`git diff v0.62.0 -- <pre-existing>` empty).
  2. **`20 / 20` crates `>= 80.0%` line coverage:** Every library crate clears `>= 80.0%` combined deduplicated lines, with **`All 20 >= 83.5%` lines** and **`Core 18 >= 83.5%` lines**.
  3. **Reachable `>= 80.0%` branch coverage crates:** **`chip-fixtures >= 80.0%` B**, **`chip-mesh-io >= 80.0%` B**, **`chip-sim >= 80.0%` B**, and **`chip-gcode >= 80.0%` B** (recording `chip-stock` live result against its `>= 80.0%` B stretch target).
  4. **Workspace branch lift:** **`All 20 >= 68.0%` branches** and **`Core 18 >= 68.0%` branches** (up from `60.52%` / `60.65%` on `v0.62.0`).
  5. **Mathematical proofs & exclusion transparency:** **`5/5` exact deduplication proofs** (`0` double-counting), monotonic history preservation, and transparent listing of all excluded non-runtime files (`crates/chip-cli/src/main.rs`, `crates/chip-cli/src/docgen/{mod,render_html,render_md}.rs`, `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`, `crates/chip-gui/src/app/self_test.rs`).

### 2.2 Static Guards, Encapsulation, & Workspace Verification
- Confirm all automated static and behavioral integrity suites pass at zero regressions:
  - `19/19` `honesty_guards` PASS with **`0` allowlists** (including `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, `no_brittle_rule_number_citations`, `all_scenario_variables_declared`, and `StepParam` hygiene).
  - `7/7` `command_encapsulation_guard` PASS at **`0 / 0 / 0 / 0` direct sites** (`100.0%` 4-surface routing across GUI, CLI, MCP, and BDD).
  - `ui_hygiene_guards`, `docs_samples_parity`, `cli_docs_parity`, `cli_skill_parity`, `sample_zero_warnings`, and `behavior_scenarios` (`4/4` meta tests) PASS.
  - `chip-bdd --lib` unit and negative-assertion test suite (`assert_rejects_mutations!` across all new and existing verifiers) PASS `100%`.
  - Deduplicated workspace non-BDD test suite (`cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4`) PASS `100%`.
  - `0` `.rs` files `> 2,500` LOC workspace-wide and `0` new external Rust crates.
  - `100%` of Python tests in `scripts/tests/` PASS (`python3 -m unittest discover -s scripts/tests -v`).
  - `cargo fmt --all -- --check`, dual `cargo clippy` (`default` + `flatpak-portal` `-D warnings`), and dual `cargo deny check` (`default` + `flatpak-portal`) PASS cleanly.

### 2.3 Dashboards, Step Graph, & Specifications Synchronization
- Regenerate and verify all generated documentation and dashboards:
  - `docs/bdd-coverage.json` (stamped by `--update-ledger`)
  - `docs/progression.html` and `docs/progression-analysis.md` via `python3 scripts/update_progression.py` + `--check-step-stats-parity --check-coverage-ledger --check-command-burndown`
  - `docs/bdd-step-graph.html` via `python3 scripts/generate_bdd_step_graph.py` + `--check`
- Synchronize verified Phase 63 numbers across:
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 63 `Completed` with verified scenario, line/branch, and guard metrics)
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (update catalog counts, template reuse stats, excluded non-runtime coverage targets, and latest coverage snapshot)
  - [`plans/p063-behavior-coverage-20-of-20/000-overview.md`](000-overview.md) (check off all Phase Exit Criteria and record final verified 20-crate results)

---

## 3. Verification Commands

```bash
# 1. Format, dual Clippy, dual Deny:
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny check --features flatpak-portal

# 2. Deduplicated workspace tests + chip-bdd unit/meta/honesty guards + encapsulation guard:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops

# 3. Single-pass 4-driver x 3-seed + live 4-backend LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger

# 4. Dashboards, parity checks, step-graph check, & Python unit suite:
python3 scripts/update_progression.py
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger --check-command-burndown
python3 scripts/generate_bdd_step_graph.py
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -v

# 5. Final LOC ceiling & pre-existing .feature contract-stability audit:
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
git diff --stat v0.62.0 -- $(git ls-tree -r --name-only v0.62.0 behavior/)
```
