[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m5 — Convergence Gate, Live 4-Backend LLVM Coverage, & Synchronized Docs

**Wave:** 5 *(Final sequential Phase 64 convergence milestone — runs after `p64-m4` lands on the Phase 64 branch)*
**Branch / Worktree:** `phase-64-m5` / `../ChipCutter-wt-p64-m5`

---

## 1. Bottom Line & Goal

Execute the full Phase 64 single-pass convergence gate across all `4` BDD drivers (`in-process`, `cli`, `gui`, `mcp`) × `3` seeds plus memory-safe live 4-backend LLVM source-based coverage, verify **`0` `@ignore` scenarios**, **`20 / 20` workspace crates `>= 80.0%` combined lines**, **`5 / 5` exact deduplication proofs**, **`19 / 19` `honesty_guards`** at `0` allowlists, **`7 / 7` `command_encapsulation_guard`** at `0 / 0 / 0 / 0`, `ui_hygiene_guards`, `cli_docs_parity`, `cli_skill_parity`, `docs_samples_parity`, `sample_zero_warnings`, **`0` `.rs` files `> 2,500` LOC**, and **`0` new external Rust crates** — then synchronize all affected specifications, CLI references, Agent Skill references, dashboards, and [`000-overview.md`](000-overview.md).

---

## 2. Convergence Gate Deliverables

### 2.1 Zero-`@ignore` 4-Driver × 3-Seed + Live 4-Backend LLVM Coverage Verification
- Run the single-pass coverage + multi-seed correctness sweep (reusing Seed `0` across all 4 instrumented OS processes at `--cov-jobs 1` + extra seeds `1` and `2`):
  - `WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`
  - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
- Confirm every quantitative criterion:
  1. **Zero `@ignore` / Zero Failures:** `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, and `100%` PASS across `in-process`, `cli`, `gui`, and `mcp` over all `3` seeds.
  2. **`20 / 20` Crates `>= 80.0%` Combined Lines:** Every library crate maintains `>= 80.0%` combined deduplicated line coverage (including `chip-gui`, `chip-project`, `chip-machines`, `chip-post`, `chip-tools`, `chip-cli`, and `chip-mcp` after all Phase 64 additions).
  3. **Exact Deduplication Proofs:** `5 / 5` exact set-union / inclusion-exclusion proofs (`0` double-counting) and monotonic `docs/bdd-coverage.json` history preservation.
  4. **Contract-Stability Audit:** Confirm pre-existing `.feature` file edits across Phase 64 are strictly limited to the `9` user-approved modal-to-editor-tab scenarios in `behavior/gui/inspectors_and_modals.feature` (`L144-208`) and `behavior/gui/desktop_camera_navigation_and_panels.feature` (`L129-133`), with `0` edits to all other `192` pre-existing `.feature` files and `0` scenario removals.

### 2.2 Static, Encapsulation, UI-Hygiene, & Parity Guards
- `19 / 19` `honesty_guards` PASS at `0` allowlists (including `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, `no_brittle_rule_number_citations`, `all_scenario_variables_declared`, and `StepParam` hygiene).
- `7 / 7` `command_encapsulation_guard` PASS at **`0 / 0 / 0 / 0` direct sites** (`100.0%` 4-surface routing).
- `ui_hygiene_guards` PASS (zero raw `Color32` regressions in `widgets/diagrams.rs` or Machine/Post/Backplot/Operation Inspector panels).
- `cli_docs_parity`, `cli_skill_parity`, `docs_samples_parity`, `sample_zero_warnings`, all `21 / 21` golden G-code tests, and `4 / 4` `behavior_scenarios` meta tests PASS.
- `chip-bdd --lib` unit and negative-assertion test suite (`assert_rejects_mutations!` across all `4` new Phase 64 negative-test modules plus all existing suites) PASS `100%`.
- `cargo fmt --all -- --check`, dual `cargo clippy` (`default` + `flatpak-portal` `-D warnings`), dual `cargo deny check` (`default` + `flatpak-portal`), and `100%` of Python tests in `scripts/tests/` PASS.
- `0` `.rs` files `> 2,500` LOC across `crates/` and `0` new external crates in `Cargo.lock`.

### 2.3 Specifications, CLI Docs, Skill References, & Dashboards Synchronization
- Synchronize updated specifications in the same milestone:
  - [`specs/07-post-processor.md`](../../specs/07-post-processor.md) (unambiguous `PostProfileRef`, machine preamble/postamble overrides, explicit CLI override precedence, post-switch divergence prompt)
  - [`specs/08-ui-viewport.md`](../../specs/08-ui-viewport.md) (4-kind `WorkspaceTab` shell, Machine/Post document tabs with copy-on-write auto-fork, dedicated `[NC]` backplot tabs, Friendly Operation Inspector Summary Strip, procedural `ThemeTokens` diagrams, progressive disclosure)
  - [`specs/09-persistence-cli.md`](../../specs/09-persistence-cli.md) (mutually exclusive `machine_file` / `post_profile_file` / `default_post_profile_file` / `default_post_profile_4axis_file` TOML schema, transitive `.chipz` archiving, `ProjectOrBundle > UserConfig > BuiltIn` precedence, mutually exclusive CLI flags)
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 64 `Completed` with verified counts and live coverage)
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (update Active scenario count, template reuse stats, and live coverage snapshot)
  - [`specs/13-mcp-automation.md`](../../specs/13-mcp-automation.md) (mutually exclusive MCP profile reference schemas, preamble/postamble divergence confirmation contract, dedicated backplot tab handling)
- Regenerate and verify:
  - `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/references/`
  - `docs/bdd-coverage.json` (`--check-invariants`)
  - `docs/progression.html` and `docs/progression-analysis.md` (`python3 scripts/update_progression.py --update-html` + `--check-step-stats-parity --check-coverage-ledger --check-command-burndown`)
  - `docs/bdd-step-graph.html` (`python3 scripts/generate_bdd_step_graph.py --check`)
  - [`plans/p064-desktop-ux-backplot-and-portable-profiles/000-overview.md`](000-overview.md) (check off all Phase Exit Criteria and stamp verified numbers).

---

## 3. Verification Commands

```bash
# 1. Format, dual Clippy, dual Deny:
cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
cargo deny check
cargo deny --no-default-features --features chip-gui/flatpak-portal check

# 2. Deduplicated workspace tests + chip-bdd unit/meta/honesty guards:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops

# 3. Single-pass 4-driver x 3-seed + live 4-backend LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Dashboards, parity checks, step-graph check, & Python unit suite:
python3 scripts/update_progression.py --update-html
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger --check-command-burndown
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v

# 5. Final LOC ceiling & pre-existing .feature contract-stability audit:
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
git diff --stat v0.63.0 -- $(git ls-tree -r --name-only v0.63.0 behavior/)
```
