[Phase 53 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p53-m5 — `pub(crate)` Encapsulation Lock, Ratchet Guard, 4-Driver BDD Parity, & Convergence Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p53-m1` and Wave 2 `p53-m2`–`p53-m4` have landed on the Phase 53 branch)*
**Branch / Worktree:** `phase-53-m5` / `../ChipCutter-wt-p53-m5`

---

## 1. Goal

Flip the **compile-time encapsulation lock** so all `8` migrated Setup & Operation Lifecycle helpers in `crates/chip-project/src/mutations.rs` become `pub(crate)` (unreachable outside `chip-project`), unify `chip-gui`'s embedded MCP bridge directly onto `McpSessionExecutor::execute_tool_in_session` (retiring the Wave 2 `&mut ProjectDocument` shim), add the mechanical **Workspace Encapsulation Ratchet Guard** (`crates/chip-project/tests/command_encapsulation_guard.rs`), wire and untag all **`13` incoming Phase 53 `@ignore` scenarios** across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with deterministic negative-assertion unit tests (`crates/chip-bdd/src/p53_negative_tests.rs`), synchronize affected specifications, and pass the streamlined single-pass verification gate (`AGENTS.md` §4).

---

## 2. Scope & Ownership

- **Compile-Time Encapsulation Lock (`chip-project`, `chip-gui`, `chip-mcp`, `chip-bdd`):**
  - `crates/chip-project/src/mutations.rs` & `crates/chip-project/src/lib.rs`:
    - Change visibility from `pub fn` to `pub(crate) fn` for all `8` migrated lifecycle helpers and remove them from `crates/chip-project/src/lib.rs`'s `pub use mutations::{...}` block:
      1. `add_setup_in_project`
      2. `duplicate_setup_in_project`
      3. `move_setup_to_slot_in_project`
      4. `create_default_operation_in_setup`
      5. `create_adaptive_2d_operation_in_setup`
      6. `duplicate_operation_in_setup`
      7. `delete_operation_in_setup`
      8. `move_operation_to_slot`
    - Note: `crates/chip-project/src/document.rs:1676` is an internal `chip-project` unit test and compiles cleanly with `pub(crate)`.
  - Migrate the final 2 external non-production caller files (audited across the entire 21-crate workspace on `v0.52.0`):
    - `crates/chip-bdd/src/driver/in_process/p45_m3_ops.rs` (`L25–L28, L432, L527–L534, L592`): route through `ProjectSession::execute(ProjectCommand::...)`.
    - `crates/chip-bdd/src/steps/gui/browser_and_undo/reorder_and_history.rs` (`L11, L316`): route through `ProjectSession::execute(ProjectCommand::ReorderOperation { ... })`.
  - Unify embedded desktop GUI MCP bridge:
    - `crates/chip-gui/src/app/mcp_bridge/{dispatch.rs,jobs.rs}`: invoke `McpSessionExecutor::execute_tool_in_session(&mut tab.doc_session, ...)` directly (eliminating the pre-call `tab.project.clone()` rollback hack for migrated commands while preserving atomic rollback on error for unmigrated MCP tools).
    - `crates/chip-mcp/src/executor/mod.rs`: retire the temporary Wave 2 `execute_tool(&mut ProjectDocument, ...)` shim once `chip-gui` uses `execute_tool_in_session`.

- **Automated Workspace Encapsulation Ratchet Guard (`crates/chip-project/tests/command_encapsulation_guard.rs`, *NEW*):**
  - Pure-Rust zero-dependency static workspace audit test running on every `cargo test` & release gate, enforcing three permanent invariants:
    1. **Zero Regressions on Locked Lifecycle Helpers:** Asserts `0` occurrences of the `8` locked `mutations.rs` helper identifiers anywhere outside `crates/chip-project/`.
    2. **Zero Direct Lifecycle Mutations in Front-Ends:** Asserts `0` direct `.setups.push(`, `.setups.remove(`, `.operations.push(`, `.operations.remove(`, or `.suppressed =` assignments in production source files under `crates/chip-gui/src/`, `crates/chip-cli/src/`, and `crates/chip-mcp/src/` (with an explicit zero-growth allowlist strictly for legitimate non-lifecycle read/save/temporary-filter sites such as `chip-cli/src/commands/generate.rs:378,391` temporary filter suppression and `chip-gui/src/panels/browser/mod.rs:646` keep-out region suppression, verifying zero stale entries!).
    3. **Ratcheting Transitional Escape-Hatch Ceilings:** Counts production occurrences of `legacy_doc_mut` / `legacy_doc_and_history_mut` and `&mut ProjectDocument` / `let mut proj` across `crates/chip-gui/src/`, `crates/chip-cli/src/`, and `crates/chip-mcp/src/`, failing if any crate exceeds its locked post-Phase-53 ceiling (and printing exact current counts so future phases ratchet the ceilings monotonically toward `0`).

- **Incoming Phase 53 `.feature` File (Untag `@ignore` -> Active) & 4-Driver BDD Wiring:**
  - [`behavior/project/setup_and_operation_lifecycle_parity.feature`](../../behavior/project/setup_and_operation_lifecycle_parity.feature) (`8` blocks, `13` expanded scenarios):
    - Setup add & duplicate unique WCS offset allocation (`2` scenarios).
    - Upstream setup removal carryover cleanup & downstream out-of-date propagation (`1` scenario).
    - Setup rename updating title while keeping clean operations up to date (`1` scenario).
    - 4-row `Scenario Outline` for upstream roughing operation lifecycle changes (`reorder-after-rest`, `suppress-operation`, `duplicate-operation`, `remove-operation`) flagging downstream rest machining out of date (`4` scenarios).
    - 3-row `Scenario Outline` single-fault rejection matrix (`blank-setup-name`, `out-of-range-setup-index`, `removing-last-setup`) verifying rejection and unchanged project setup list (`3` scenarios).
    - Dedicated standalone Undo scenarios for setup duplication and operation suppression (`2` scenarios; `NotApplicableToDriver` on stateless CLI/standalone MCP where Undo does not exist, active on GUI and InProcess — honest surface applicability per `behavior/RULES.md`).
  - `crates/chip-bdd/`:
    - Add modular driver/step/param files (`driver/p53_types.rs`, `driver/{in_process,cli,gui,mcp}/p53_ops.rs`, `steps/params/p53_params.rs`, `steps/p53_lifecycle_parity.rs`), keeping every `.rs` file strictly `<= 2,500` LOC (preferring `< 1,500` LOC).
    - Strictly obey **Step semantic stability**, **Mandatory `BddDriver` routing**, and **Zero direct GUI state mutation** in [`behavior/RULES.md`](../../behavior/RULES.md): never weaken existing steps, drive GUI via rendered widgets/commands/bridge, drive CLI via real `chipcutter` subprocesses (including `chipcutter setup rename`), drive MCP via real JSON-RPC calls, and add zero new `fn try_*` interceptors.
    - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p53_negative_tests.rs` proving every new or modified `Then` verifier fails on colliding work offsets, stale carryover pointers, un-flagged rest operations, missing error rejections, mutated setup lists after rejection, or broken Undo state.
    - Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`17 / 17`** with **`0` allowlists**.

- **Single-Pass Coverage, Progression, Step-Graph, & Spec Sync:**
  - Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` (seed-0 4-driver correctness + live 4-backend LLVM coverage + `5/5` dedup proofs) and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
  - Register `p53-m1`–`p53-m5` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
  - Synchronize subsystem specifications:
    - `specs/01-architecture.md` (`ProjectSession` command boundary, `pub(crate)` encapsulation lock, ratcheting guard, and piecewise migration architecture).
    - `specs/08-ui-viewport.md` (`ProjectTab.doc_session`, Setup Name blank-name rejection, and unified Undo/Redo via `ProjectSession`).
    - `specs/09-persistence-cli.md` (`chipcutter setup rename` subcommand and `ProjectSession`-backed `setup`/`op` lifecycle parity).
    - `specs/10-roadmap.md` (mark Phase 53 `Shipped` / `Completed` with verified metrics).
    - `specs/12-behavior-testing.md` (updated `1,405` Active scenario counts across `143` `.feature` files & Phase 53 coverage summary).
    - `specs/13-mcp-automation.md` (`McpSessionState.session`, unified `setup_manage`/`op_add`/`op_manage` command execution, carryover cleanup on `remove`, and non-blank `rename` validation).
    - `plans/p053-command-core-foundation/000-overview.md` (record verified metrics & check off all Phase Exit Criteria).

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
