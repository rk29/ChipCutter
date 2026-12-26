[Phase 55 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p55-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p55-m1` and Wave 2 `p55-m2`–`p55-m4` have landed on the Phase 55 branch)*
**Branch / Worktree:** `phase-55-m5` / `../ChipCutter-wt-p55-m5`

---

## 1. Goal

Flip the **compile-time encapsulation lock** on all **`14` migrated D1, D3, and D2 `pub` helpers** in `chip-project`, trim the 4 newly migrated tools out of GUI `mcp_bridge/dispatch.rs`'s transitional fallback (dropping its `mark_ops_dirty_with_rest` call), tighten `crates/chip-project/tests/command_encapsulation_guard.rs` to exact zero-slack post-Phase-55 ceilings (**CLI `legacy_doc_mut == 0`**, **MCP `legacy_doc_mut == 1`**) while **deleting both keep-out `.suppressed =` entries from `NON_LIFECYCLE_ALLOWLIST`** (leaving only temporary CLI `generate --op` filtering), migrate the **`32` D1/D3/D2 BDD direct sites** onto `ProjectSession::execute` / `BddDriver`, wire and untag all **`38` incoming Phase 55 `@ignore` scenarios** across all `3` new `.feature` files on all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p55_negative_tests.rs`), synchronize subsystem specifications and progression / Command Burndown / step-graph dashboards, and pass the streamlined single-pass verification gate.

---

## 2. Scope & Ownership

- **Compile-Time Encapsulation Lock (`chip-project`, GUI `mcp_bridge/dispatch.rs`, & internal tests):**
  - Flip visibility from `pub` to `pub(crate)` for all **`14` migrated helpers** and remove the `10` re-exports from `crates/chip-project/src/lib.rs`:
    - **D1 (`1` helper locked; CLI duplicate already deleted in `p55-m3`):**
      1. `ProjectDocument::apply_setup_stock_transform` (`document.rs`)
      - *(Note: `ProjectDocument::mark_setup_and_carryover_dependents_dirty` retains `pub` strictly for its 2 audited D5 callers in `chip-gui` — `setup_inspector/mod.rs:827` `ClearNest` and `viewport_sync.rs:1074` part-gizmo drag — until D5 migrates in a later phase.)*
    - **D3 (`10` helpers locked; `8` re-exports removed from `lib.rs`):**
      2. `mark_shared_avoid_dependents_dirty` (`commands/keepout.rs`)
      3. `move_avoid_region_to_slot_in_project` (`commands/keepout.rs`)
      4. `promote_local_avoid_to_shared` (`commands/keepout.rs`)
      5. `create_and_link_shared_avoid` (`commands/keepout.rs`)
      6. `detach_shared_avoid_to_local` (`commands/keepout.rs`)
      7. `toggle_shared_avoid_link` (`commands/keepout.rs`)
      8. `set_shared_avoid_for_all_setup_ops` (`commands/keepout.rs`)
      9. `next_shared_avoid_id_and_name` (`commands/keepout.rs`)
      10. `ProjectDocument::avoid_region_mut` (`document.rs`)
      11. `ProjectDocument::remove_avoid_region` (`document.rs`)
    - **D2 (`3` helpers locked; `2` re-exports removed from `lib.rs`):**
      12. `invalidate_changed_rest_dependents` (`mutations.rs` — already 0 external callers)
      13. `ProjectDocument::materialize_derived_preset_for_op` (`document.rs`)
      14. `mark_ops_dirty_with_rest` (`mutations.rs`)
  - **GUI `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` (`L325–L344`):**
    - Remove `"setup_set_wcs"`, `"setup_set_stock"`, `"setup_set_rotary"`, and `"keepout_manage"` from the transitional unmigrated-MCP-tool whole-project dirtying fallback so live GUI MCP calls preserve exact scoped Keep-Out and Setup Carryover invalidation!
    - Replace the fallback's `mark_ops_dirty_with_rest(setup, &indices)` (where `indices = 0..setup.operations.len()`) with the mathematically identical `for op in &mut setup.operations { op.mark_dirty(); }`, removing the final external call to `mark_ops_dirty_with_rest` in the entire workspace!
  - Update `crates/chip-project/tests/m85_avoid_keepout_regions.rs` (`L239, L261, L357`) and `crates/chip-bdd/src/driver/in_process/{orientation_workholding.rs:93,p45_m3_ops.rs:584,cam_ops.rs:134,analysis_guards.rs:448}` to execute via `ProjectSession::execute(ProjectCommand::...)`.

- **Ratchet Guard Tightening (`crates/chip-project/tests/command_encapsulation_guard.rs`):**
  - Add all `14` newly locked helpers to `LOCKED_COMMAND_HELPERS` (extending `LOCKED_LIFECYCLE_HELPERS` from `8 -> 22` helpers verified at `0` occurrences outside `crates/chip-project/`).
  - **Delete both keep-out `.suppressed =` entries from `NON_LIFECYCLE_ALLOWLIST`** (`crates/chip-gui/src/panels/browser/mod.rs` and `crates/chip-cli/src/commands/keepout.rs`), leaving **only** `crates/chip-cli/src/commands/generate.rs` (`2` hits: temporary `--op` filter suppression/restoration).
  - Add direct `.avoid_regions.push(` / `.avoid_regions.remove(` / `.avoid_regions.insert(` to `frontends_have_zero_direct_lifecycle_mutations` (asserting `0` occurrences in production `chip-gui`, `chip-cli`, and `chip-mcp`).
  - Tighten `transitional_escape_hatch_ceilings_never_regress` across `chip-gui`, `chip-cli`, and `chip-mcp` to exact zero-slack post-Phase-55 counts (locking **`chip-cli` `legacy_doc_mut == 0`**, **`chip-mcp` `legacy_doc_mut == 1`**, plus large reductions across GUI `legacy_doc_and_history_mut`, CLI `let mut proj`, and MCP `&mut ProjectDocument`).

- **BDD D1/D3/D2 Direct-Site Burndown (`32` sites) & 4-Driver Incoming Scenario Wiring (`38` scenarios):**
  - Migrate the **`32` D1/D3/D2 direct sites** (`17` D1 + `8` D3 + `7` D2) in `crates/chip-bdd/src/{steps,driver}/` onto `ProjectSession::execute` / `BddDriver`, driving Command Architecture Burndown from `478 -> ~383` direct sites (`-95`, `-20%`) across all 4 surfaces.
  - Wire and untag (`@ignore` -> Active) all **`3` incoming Phase 55 `.feature` files** across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`):
    1. [`behavior/setups/setup_configuration_command_parity.feature`](../../behavior/setups/setup_configuration_command_parity.feature) (`7` blocks, `14` expanded scenarios):
       - Relative cylindrical stock parity, `RelativeBox` untouched-offset preservation, `Simultaneous4Axis` rotary parity, 4-row upstream carryover invalidation outline, post-profile clean preservation, 5-row single-fault rejection outline, and standalone Undo scenario.
    2. [`behavior/setups/keepout_region_command_parity.feature`](../../behavior/setups/keepout_region_command_parity.feature) (`7` blocks, `12` expanded scenarios):
       - Shared keep-out creation with distinct radial/axial clearances, 4-row scoped Rest Machining invalidation outline leaving unrelated setups up to date, setup-wide atomic link, promote local-to-shared, detach shared-to-local, 3-row single-fault rejection outline, and standalone Undo scenario.
    3. [`behavior/cam/operation_config_and_advisor_command_parity.feature`](../../behavior/cam/operation_config_and_advisor_command_parity.feature) (`8` blocks, `12` expanded scenarios):
       - Operation parameter edit preserving unrelated out-of-date ops while flagging downstream Rest ops, compatible tool assignment embedding cutter & matching workpiece material preset + Rest invalidation, machining selection replacement + Rest invalidation, manual holding tab placement + out-of-date flag, safe Machinability Advisor fix updating active op + flagging downstream Rest ops + leaving suppressed op unchanged, materializing an auto-derived material preset onto the embedded cutter + clearing feed overrides, 5-row single-fault rejection outline (`incompatible-cutter-kind`, `duplicate-operation-id`, `out-of-range-operation-index`, `non-finite-feedrate-override`, `blank-operation-name`), and standalone Undo scenario.
  - **Strict `behavior/RULES.md` Compliance:**
    - Zero edits to all `150` pre-existing `.feature` files (contract stability).
    - Route all new steps strictly through `BddDriver` (real CLI subprocesses, real GUI commands/widgets/bridge, real MCP JSON-RPC calls, and `ProjectSession::execute` on InProcess); standalone Undo returns `NotApplicableToDriver` honestly on stateless CLI/standalone MCP.
    - Add zero new `fn try_*` interceptors; keep every `.rs` file strictly `<= 2,500` LOC (prefer `< 1,500` LOC).
    - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p55_negative_tests.rs` proving every new or modified `Then` verifier fails on mismatched allowances/clearances/stepdowns/tab positions, missed carryover or Rest invalidation, clobbered unrelated operation status, over-dirtied unrelated setups, mutated suppressed ops, missing error rejection, mutated state after rejection, or broken Undo restoration.
    - Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`18 / 18`** with **`0` allowlists**.

- **Single-Pass Coverage, Progression, Command Burndown, Step-Graph, & Spec Sync:**
  - Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` (seed-0 4-driver correctness + live 4-backend LLVM coverage + `5/5` dedup proofs) and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
  - Register `p55-m1`–`p55-m5` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` (including updated Command Architecture Burndown metrics) and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
  - Synchronize subsystem specifications:
    - `specs/01-architecture.md` (`crates/chip-project/src/commands/` layout, `31` `ProjectCommand` variants, `22` locked `pub(crate)` helpers, CLI `legacy_doc_mut == 0`, tightened ratchet guard).
    - `specs/03-cam-strategies.md` (scoped Rest Machining invalidation on keep-out, operation config, tool, selection, holding tab, derived preset, and advisor mutations; transitive carryover invalidation on setup config edits).
    - `specs/05-simulation-verification.md` (transitive carryover stock invalidation guarantees across surfaces).
    - `specs/08-ui-viewport.md` (GUI Setup Inspector, viewport WCS anchor click & manual tabs, Keep-Out Inspector, Browser, Operation Inspector, and Diagnostics Advisor Fix command routing).
    - `specs/09-persistence-cli.md` (CLI `setup`, `keepout`, `op`, and `advisor fix` command-backed validation, status preservation, & Rest invalidation parity).
    - `specs/10-roadmap.md` (mark Phase 55 `Shipped` / `Completed` with verified metrics).
    - `specs/12-behavior-testing.md` (updated `1,497` Active scenario counts across `153` `.feature` files & Phase 55 coverage/burndown summary).
    - `specs/13-mcp-automation.md` (MCP `setup_*`, `keepout_manage`, `op_add`/`op_edit`/`op_select`, and `advisor_fix` parity, validation, & Undo upgrades).
    - `plans/p055-core-cam-editing-commands/000-overview.md` (record verified metrics & check off all Phase Exit Criteria).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Streamlined Single-Pass Verification Gate (`AGENTS.md` §4)

```bash
# 1. Formatting, dual Clippy, & dual cargo-deny
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny --no-default-features --features chip-gui/flatpak-portal check

# 2. Encapsulation ratchet guard + deduplicated workspace tests + chip-bdd unit/meta/honesty guards
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --test behavior_scenarios -- \
    all_discovered_feature_steps_are_bound \
    all_feature_personas_are_defined \
    no_runner_mechanic_tags_in_feature_files \
    no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + live LLVM coverage + telemetry
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Zero-duplicate-seed-0 multi-seed fuzzing (Seeds 1 & 2, parallel 4t / prefix-partitioned)
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Progression, step-graph --check, & Python unit test suite
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/update_progression.py --update-html
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
```
