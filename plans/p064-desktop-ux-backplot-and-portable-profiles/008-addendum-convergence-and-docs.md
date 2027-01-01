[Phase 64 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p64-m8 — Phase 64 Addendum Convergence Gate, Live 4-Backend LLVM Coverage, & Synchronized Docs

**Wave:** 8 *(Final sequential Phase 64 Addendum convergence milestone — runs after `p64-m7`)*
**Branch / Worktree:** `phase-64-m8` / `../ChipCutter-wt-p64-m8`

---

## 1. Bottom Line & Goal

Execute the full Phase 64 Addendum convergence gate across all `4` BDD drivers (`in-process`, `cli`, `gui`, `mcp`) × `3` seeds plus memory-safe 2-wave live 4-backend LLVM source-based coverage, confirming **`0` `@ignore` scenarios**, **`0` `@disabled`**, **`0` `Not Yet Supported`**, **`20 / 20` workspace crates `>= 80.0%` combined lines** (`5 / 5` exact deduplication proofs), **`19 / 19` `honesty_guards`** at `0` allowlists, **`5 / 5` `ui_hygiene_guards`**, **`7 / 7` `command_encapsulation_guard`** at **`0 / 0 / 0 / 0`**, **`0` `.rs` files `> 2,500` LOC**, **`0` new external Rust crates**, `cli_docs_parity` and `cli_skill_parity`, **`107 / 107` Python unit tests**, and dual `clippy` / `deny` / `fmt` — then synchronize all affected specifications (`specs/04`, `07`, `08`, `09`, `10`, `12`, `13`), `docs/`, `skills/chipcutter-cli/`, and [`000-overview.md`](000-overview.md).

---

## 2. Convergence Gate Deliverables

### 2.1 Zero-`@ignore` 4-Driver × 3-Seed + Memory-Safe 2-Wave Live 4-Backend LLVM Coverage
- Run the single-pass coverage + multi-seed correctness sweep (reusing Seed `0` across all `4` LLVM-instrumented OS processes at `--cov-jobs 1` in a memory-safe 2-wave schedule + extra seeds `1` and `2`):
  - `WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger`
  - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
- Confirm every quantitative criterion:
  1. **Zero `@ignore` / Zero Failures:** `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, and `100%` PASS across `in-process`, `cli`, `gui`, and `mcp` over all `3` seeds (`2,411` Active scenarios across `200` `.feature` files).
  2. **`20 / 20` Crates `>= 80.0%` Combined Lines:** Every library crate maintains `>= 80.0%` combined deduplicated line coverage (including `chip-gui`, `chip-tools`, `chip-project`, `chip-machines`, `chip-post`, `chip-cli`, and `chip-mcp` after all `p64-m6`–`p64-m7` additions).
  3. **Exact Deduplication Proofs:** `5 / 5` exact set-union / inclusion-exclusion proofs (`0` double-counting) and monotonic `docs/bdd-coverage.json` history preservation.
  4. **Contract-Stability Audit:** Confirm pre-existing `.feature` edits across the Addendum (`p64-m6`–`p64-m7`) are strictly limited to the user-approved updates in `behavior/gui/machine_and_post_editor_tabs.feature` (`1` Scenario Outline / `2` rows, `L7-L17`), `behavior/gui/inspectors_and_modals.feature` (`8` scenarios, `L82-L141`), `behavior/gui/tool_library_and_browser_context_menus.feature` (`9` scenarios, `L4` & `L7-L77`), `behavior/gui/tapered_cutter_visuals_and_editors.feature` (`2` scenarios, `L7-L19`), and `behavior/simulation/tool_holder_envelope_parity.feature` (`1` scenario, `L38-L45`), with `0` edits to all other pre-existing `.feature` files and `0` scenario removals.

### 2.2 Static, Encapsulation, UI-Hygiene, & Parity Guards
- `19 / 19` `honesty_guards` PASS at `0` allowlists (including `zero_gui_driver_when_project_command_shortcuts`, `driver_call_fanout_ceiling <= 5`, `no_brittle_rule_number_citations`, `all_scenario_variables_declared`, and `StepParam` hygiene).
- `7 / 7` `command_encapsulation_guard` PASS at **`0 / 0 / 0 / 0` direct sites** (`100.0%` 4-surface routing, including `ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}`).
- `5 / 5` `ui_hygiene_guards` PASS (zero raw `Color32` regressions across `widgets/diagrams.rs`, `app/tool_library_tab.rs`, `panels/tool_library/`, and Machine/Post/Setup/Operation Inspector panels).
- `cli_docs_parity`, `cli_skill_parity`, `docs_samples_parity`, `sample_zero_warnings`, all `21 / 21` golden G-code tests, and `4 / 4` `behavior_scenarios` meta tests PASS.
- `chip-bdd --lib` unit and negative-assertion test suite (`assert_rejects_mutations!` across both new Addendum negative-test modules plus all existing suites) PASS `100%`.
- `cargo fmt --all -- --check`, dual `cargo clippy` (`default` + `flatpak-portal` `-D warnings`), dual `cargo deny check` (`default` + `flatpak-portal`), and **`107 / 107` Python unit tests** in `scripts/tests/` PASS.
- `0` `.rs` files `> 2,500` LOC across `crates/` (specifically verifying `app/tabs.rs`, `app/tool_library_tab.rs`, `app/machine_post_tabs.rs`, and `panels/tool_library/mod.rs`) and `0` new external crates in `Cargo.lock`.

### 2.3 Specifications, CLI Docs, Skill References, & Dashboards Synchronization
- Synchronize updated specifications in the same milestone:
  - [`specs/04-tool-library.md`](../../specs/04-tool-library.md) (`ToolLibraryCommand::{SaveToolLibraryToFile, LoadToolLibraryFromFile}`, first-class `[T]` document tab lifecycle, copy-on-write built-in starter tool auto-fork, portable `.tools.toml`)
  - [`specs/07-post-processor.md`](../../specs/07-post-processor.md) (single-document `[P]` tab with `Post -> Post-Processor` submenu and first-time `Save -> Save As`)
  - [`specs/08-ui-viewport.md`](../../specs/08-ui-viewport.md) (5-kind `WorkspaceTab` shell including `[T]` Tool Library tabs, single-document `[M]`/`[P]` tabs without left sidebar, `Setup -> Machine Manager` and `Tools` submenus, Setup Inspector `Edit` + `Link .machine.toml File...`, first-time `Save -> Save As`, forked built-in Apply-to-Setups dialog, and Cut Engagement chamfer-angle/plain-English/finish-stepdown diagram updates)
  - [`specs/09-persistence-cli.md`](../../specs/09-persistence-cli.md) (optional portable `ProjectDocument::tools_file`, path-traversal guards, `.chipz` `tools/*.tools.toml` archiving, and CLI parity)
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 64 `p64-m1–p64-m8` `Completed` with verified counts and live coverage)
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (update Active scenario count, template reuse stats, and live coverage snapshot)
  - [`specs/13-mcp-automation.md`](../../specs/13-mcp-automation.md) (portable `tools_file` MCP schema/resolution notes where applicable)
- Regenerate and verify:
  - `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/references/`
  - `docs/bdd-coverage.json` (`--check-invariants`)
  - `docs/progression.html` and `docs/progression-analysis.md` (`python3 scripts/update_progression.py --update-html` + `--check-step-stats-parity --check-coverage-ledger --check-command-burndown`)
  - `docs/bdd-step-graph.html` (`python3 scripts/generate_bdd_step_graph.py --check`)
  - [`plans/p064-desktop-ux-backplot-and-portable-profiles/000-overview.md`](000-overview.md) (check off all Addendum Exit Criteria and stamp verified numbers).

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

# 3. Single-pass 4-driver x 3-seed + memory-safe 2-wave live 4-backend LLVM coverage ledger update:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1 --extra-seeds 2 --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Dashboards, parity checks, step-graph check, & Python unit suite:
python3 scripts/update_progression.py --update-html
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger --check-command-burndown
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v

# 5. Final LOC ceiling & pre-existing .feature contract-stability audit:
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
git diff --stat HEAD~3 -- behavior/
```
