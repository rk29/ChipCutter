[Phase 61 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p61-m4 — Isolated `.feature` Contract Cleanup & Convergence Gate

**Wave:** 4 *(Final sequential Phase 61 milestone — isolated `.feature` contract-cleanup commit + streamlined single-pass 4-driver 3-seed / LLVM coverage convergence gate)*
**Branch / Worktree:** `phase-61-m4` / `../ChipCutter-wt-p61-m4`

---

## 1. Bottom Line & Goal

Land the user-approved `.feature` contract-cleanup pass (`41` multi-invariant `Then` splits, highest-density compound `When` splits, and `14` hardcoded physical-unit literals + `72` hardcoded `snake_case` CLI IDs migrated to explicit `$var` declarations) in an isolated review commit, refresh progression/coverage/step-graph dashboards and specs, and verify Phase 61 through the streamlined single-pass 4-driver 3-seed + LLVM coverage convergence gate.

---

## 2. Scope & File Ownership

### 2.1 Isolated `.feature` Contract-Cleanup Commit (`behavior/**/*.feature` + `crates/chip-bdd/src/steps/`)
> [!NOTE]
> **Contract-Stability Authorization:** This cleanup is explicitly user-approved under the contract-stability rule in [`behavior/RULES.md`](../../behavior/RULES.md) and MUST land as a **dedicated, self-contained commit** so reviewers can inspect behavioral-equivalence diffs cleanly without unrelated Rust churn.

1. **Split `41` Multi-Invariant `Then` Steps (`2+` `" and "` clauses):**
   - Decompose every `Then` step packing multiple independent invariants (including `behavior/gui/app_shell_menus_and_picking.feature:11,17,40`, `behavior/gui/desktop_toolbar_overlays_and_panels_p45.feature:69,85`, `behavior/gui/operation_inspector_tabs_and_passes.feature:133`, `behavior/automation/mcp_http_sessions_and_errors.feature:40`, and all remaining `34` occurrences) into single-invariant atomic `Then` / `And` assertions.
2. **Split Highest-Density Compound `When` Steps (`190` Total):**
   - Split compound `When` steps containing `" and "` that bundle distinct user actions (starting with `behavior/automation/mcp_and_cli_automation.feature:16,22`, `behavior/automation/cli_project_pipeline_and_profiles.feature:165,234`, `behavior/automation/cli_setup_op_workholding_commands.feature:23`, `behavior/automation/cli_sketch_and_tool_commands.feature:10`, `behavior/automation/mcp_full_surface_and_resources.feature:215`, and remaining compound action steps) into single-target scenarios or clean `Given` precondition + single-action `When` form.
3. **Migrate Hardcoded Physical-Unit Literals (`14`) & Hardcoded `snake_case` CLI IDs (`72`) to Randomized `$var` Declarations:**
   - Replace the `14` non-tolerance physical-unit literals (`cli_project_pipeline_and_profiles.feature:54-55`, `cli_sketch_and_tool_commands.feature:64,118-119`, `gui/inspectors_and_modals.feature:265`, `gui/setup_inspector_tabs_and_fixtures.feature:216`, `gui/workspace_shortcuts_and_gizmos.feature:93,108`, `catalog_limits_and_workholding_parity.feature:26`, `tapered_cutter_geometry_and_imports.feature:55`) with explicit `Given a variable "<name>" with an arbitrary value|integer between <low> and <high>` declarations.
   - Replace the `72` hardcoded `snake_case` IDs in `behavior/automation/cli_*.feature` with explicit randomized `$var` or cursor-resolved entity references, advancing explicit expected-value hygiene tracked in [`BACKLOG.md`](../../BACKLOG.md).

### 2.2 Dashboards, Documentation, & Specs Convergence
- Regenerate and verify:
  - `docs/bdd-coverage.json` (via single-pass `scripts/bdd_coverage.py --cov-jobs 1 --update-ledger`)
  - `docs/progression.html` & `docs/progression-analysis.md` (via `scripts/update_progression.py` + `--check-step-stats-parity --check-coverage-ledger`)
  - `docs/bdd-step-graph.html` (via `scripts/generate_bdd_step_graph.py --check`)
  - `docs/cli-reference.{md,html}` (confirm clean `cli_docs_parity` & `cli_skill_parity`)
- Synchronize `specs/{10-roadmap.md, 12-behavior-testing.md, 13-mcp-automation.md}` and `plans/p061-bdd-architecture-and-mcp-cleanup/000-overview.md` with verified final metrics.

---

## 3. Invariants & Final Convergence Gate

- **`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`** across all 4 drivers (`in-process`, `cli`, `gui`, `mcp`) over `CHIP_BDD_SEEDS=3`.
- **`100%` static guards passing:** `ui_hygiene_guards` (`geometry_editor == 8`), `fxc_wgsl`, `cli_docs_parity`, `cli_skill_parity`, `docs_samples_parity`, `command_encapsulation_guard` (`0 / 0 / 0 / 0`), `honesty_guards` (`0` allowlists, `MAX_TOTAL_TRY_FNS == 2`, `0` `GuiDriver` `When` shortcuts), and `behavior_scenarios` meta audits (`4/4`).
- **Live 4-backend LLVM behavior-test-only coverage:** `Core 18 >= 80.0%` lines / `>= 60.0%` branches and `All 20 >= 80.0%` lines / `>= 60.0%` branches (`5/5` exact deduplication proofs, `0` double-counting).
- **`0` `.rs` files `> 2,500` LOC** across all `src/` and `tests/` files.
- **`0` new external Rust crates** (`cargo deny check` clean on default and `flatpak-portal`).
- **`cargo fmt --all -- --check`** (`0` diffs) and dual **`cargo clippy`** (`default` + `flatpak-portal`, `0` warnings).

---

## 4. Verification Commands (Streamlined Single-Pass Phase 61 Convergence Gate)

```bash
# 1. Format, dual Clippy, dual Deny:
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny check --features flatpak-portal

# 2. Deduplicated workspace tests + chip-bdd unit / meta / honesty guards:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --update-ledger

# 4. Seeds 1 & 2 multi-seed 4-driver parity sweep (no duplicate Seed-0 run):
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- \
  --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Dashboards, step-stats parity, step-graph check, & Python unit suite:
python3 scripts/update_progression.py
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -v
```
