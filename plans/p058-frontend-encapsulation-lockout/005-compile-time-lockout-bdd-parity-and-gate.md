[Phase 58 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p58-m5 — Compile-Time Lockout, Guard Ratchet, BDD Parity, & Convergence Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p58-m1` and Wave 2 `p58-m2`–`p58-m4` land on the Phase 58 branch)*
**Branch / Worktree:** `phase-58-m5` / `../ChipCutter-wt-p58-m5`

---

## 1. Goal

Enforce **compile-time front-end encapsulation lockout** across the entire workspace: migrate all remaining test and BDD driver escape-hatch callers, **permanently delete** `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}` and `ChipCutterApp::project_mut()`, remove the final rollback hack and `"project_models"` blanket-dirty fallback in `mcp_bridge/dispatch.rs`, lock all `9` D8+D9 helpers to `pub(crate)` (`70 -> 79`), ratchet `command_encapsulation_guard.rs` to **`0 / 0 / 0 / 0`** across GUI/CLI/MCP with `NON_LIFECYCLE_ALLOWLIST = &[]` and production `.models.{push,remove,insert,retain}(` bans, sweep all `55` BDD `world.project = Some(...)` sites to `world.install_project(...)` (`169 -> 54` total direct sites / `96.3%` routed), wire and untag all `21` incoming Phase 58 `@ignore` scenarios across all 4 drivers with `p58_negative_tests.rs`, synchronize `specs/*.md` and progression dashboards, and pass the single-pass verification gate.

---

## 2. Scope & Ownership

### 2.1 Delete Transitional Escape Hatches & Clean Up `mcp_bridge/dispatch.rs`
- **Migrate remaining test & BDD driver callers before deletion:**
  - `62` `app.project_mut()` calls (`48` in `crates/chip-bdd/src/driver/gui/` + `14` in `crates/chip-gui` unit tests) -> route through `ProjectSession::execute_with_context`, `ProjectSession::{create_new, open_from_path, replace_document}`, or headless API helpers.
  - `17` unit-test `legacy_doc_mut()` calls -> route through `ProjectSession` commands or `ProjectSession::into_parts()` in test assertions/fixtures.
  - `~29` `legacy_history_mut()` calls -> replace with `ProjectSession` undo inspection methods (`can_undo`, `undo_len`, `peek_undo_label`, `clear_history`) or `session.into_parts()`.
  - `5` `crates/chip-bdd/src/driver/in_process/` calls -> route through `ProjectSession` D8/D9 methods (`execute_with_context`, `save_to_path`, `generate_blocking_with_parts[_filtered]`, `reconcile_runtime_statuses`).
- **Permanent Compile-Time Deletions:**
  - Delete `ProjectSession::legacy_doc_mut`, `ProjectSession::legacy_doc_and_history_mut`, and `ProjectSession::legacy_history_mut` from `crates/chip-project/src/session.rs`.
  - Delete `ChipCutterApp::project_mut` from `crates/chip-gui/src/app/mod.rs`.
- **GUI MCP Bridge Cleanup (`crates/chip-gui/src/app/mcp_bridge/dispatch.rs`, `532` -> `~475` LOC):**
  - Add `name == "cad_import_mesh" && args.get("replace_project").and_then(Value::as_bool).unwrap_or(false)` to `is_project_replacement`.
  - Add `"project_models"`, `"cad_import_mesh"` (non-replacement), and `"cad_reload"` to command-routed MCP dispatch; every mutating non-replacement core MCP tool now runs inside `ProjectSession` with atomic validation and Undo.
  - Delete `before_snapshot`, the `if result.is_error { *tab.legacy_doc_mut() = before; }` rollback hack, the manual `legacy_history_mut().record_before_edit(...)` fallback, and the `"project_models"` blanket-dirty block in `propagate_dirty_after_mcp_mutation`.
  - Route `propagate_dirty_after_mcp_mutation`'s cache reconciliation through `tab.doc_session.reconcile_runtime_statuses(...)`.

### 2.2 `pub(crate)` Locks (`+9`, `70 -> 79`) & Zero-Ceiling Guard Ratchet
- Flip visibility from `pub` to `pub(crate)` in `crates/chip-project/src/` and remove re-exports from `crates/chip-project/src/lib.rs`:
  - **D8 (`+4`):** `apply_model_transform` (`document.rs`), `apply_machine_defaults` (`document.rs`), `rebind_project_to_reloaded_cad` (`reload.rs`, remove `lib.rs` re-export), and compile-time `ProjectDocument::sort_tools_deterministically` (`document.rs`; excluded from name-based `LOCKED_COMMAND_HELPERS` because `MachineDefinition::sort_tools_deterministically` shares the name).
  - **D9 (`+5`):** `ToolpathCache::reconcile_project_statuses` (`cache.rs`), `JobDispatcher::dispatch_operations` (`dispatcher.rs`), `JobDispatcher::poll_events` (`dispatcher.rs`), and `generate_project_blocking` / `generate_project_blocking_in_dir` / `generate_project_blocking_with_parts` (`dispatcher.rs`, remove `lib.rs` re-exports).
- Update `crates/chip-project/tests/project_integration.rs` to use `ProjectSession` APIs for any locked helper calls.
- Tighten `crates/chip-project/tests/command_encapsulation_guard.rs`:
  - Expand `LOCKED_COMMAND_HELPERS` with all newly locked uniquely-named D8+D9 identifiers (`70 -> 79` total locked helpers).
  - Empty `NON_LIFECYCLE_ALLOWLIST` to `&[]`.
  - Add production front-end bans on `.models.push(`, `.models.remove(`, `.models.insert(`, and `.models.retain(`.
  - Set `transitional_escape_hatch_ceilings_never_regress` ceilings to **`0 / 0 / 0 / 0`** across `chip-gui`, `chip-cli`, and `chip-mcp`.
  - Add a static guard ensuring `legacy_doc_mut`, `legacy_doc_and_history_mut`, `legacy_history_mut`, and `.project_mut(` do not reappear anywhere in the workspace.

### 2.3 Mechanical `55`-Site BDD `world.install_project` Sweep & `21` Incoming 4-Driver Scenarios
- Sweep all **`55` remaining `world.project = Some(...)`** sites across `23` files in `crates/chip-bdd/src/` onto `world.install_project(...)` (`109 -> 54` BDD direct sites; total Command Architecture Burndown **`169 -> 54` / `96.3%` routed**, leaving strictly the `54` read-only BDD `internal_peeks` for Phase 59).
- Wire and untag (`@ignore` -> Active) both incoming Phase 58 `.feature` files across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`):
  1. [`behavior/project/model_management_and_reload_command_parity.feature`](../../behavior/project/model_management_and_reload_command_parity.feature) (`9` blocks, `13` expanded scenarios):
     - `AddModel` collision-free IDs after deletion & carryover dirtying; `RemoveModel` pruning `part_placements`, `FixtureKind::ImportedModel`, and `part_patterns` across setups + dirtying; `TransformModel` randomized rigid translation & dirtying; `UpdateModelMetadata` role/unit dirtying vs. no-op preserving clean ops; `ReloadModelCad` compatible face rebind dirtying ops vs. incompatible `needs_repick` rejection with zero mutation; 5-row single-fault rejection outline (`duplicate-model-id`, `unknown-model-id`, `non-finite-model-transform`, `out-of-range-model-index`, `reload-needs-repick-rejected`); and standalone Undo restoring removed model, fixture, placement, and pattern references.
  2. [`behavior/project/persistence_and_filtered_generation_parity.feature`](../../behavior/project/persistence_and_filtered_generation_parity.feature) (`6` blocks, `8` expanded scenarios):
     - `project_new` 4-axis rotary defaults (rotary post + chuck dimensions + default Z alignment) & 3-axis fixed-box defaults (non-overridden Z alignment); `save_to_path` cross-directory Save As normalizing model paths, sketch `source_asset`, and custom `.ttf` font paths + deterministic sorted tools; filtered `generate --op` / `GenerationScope` generating target + upstream Rest dependency while leaving unrelated operations unsuppressed and ungenerated; 3-row single-fault rejection outline (`blank-new-project-name`, `unknown-new-project-machine`, `unknown-filtered-op-id`); and standalone Undo after Save As reversing the preceding setup edit rather than the save.
- **Behavior Testing Compliance (`behavior/RULES.md`):**
  - Zero edits to all `159` pre-existing `.feature` files (contract stability).
  - Route all new steps through `BddDriver` (real CLI subprocesses, real GUI commands/widgets/bridge, real MCP JSON-RPC calls, and `ProjectSession` on InProcess); standalone Undo returns `NotApplicableToDriver` honestly on stateless CLI/standalone MCP.
  - Add zero new `fn try_*` interceptors; keep every `.rs` file `<= 2,500` LOC.
  - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p58_negative_tests.rs` proving every new or modified `Then` verifier fails on duplicate IDs, leaked placements/fixtures/patterns, drifted transforms, missed dirtying, mutated state after rejected reload, un-normalized Save As paths (including custom fonts), unsorted tools, leaked `.suppressed` flags after filtered generation, or broken Undo restoration.
  - Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`18 / 18`** with **`0` allowlists**.

### 2.4 Coverage, Progression, Step Graph, & Spec Synchronization
- Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
- Register `p58-m1`–`p58-m5` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` (showing **`0 / 0 / 0`** front-end direct sites and **`54` (`96.3%`)** total Command Burndown) and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
- Synchronize subsystem specifications (all paths verified against `specs/`):
  - [`specs/01-architecture.md`](../../specs/01-architecture.md) (`85` `ProjectCommand` variants, `79` locked `pub(crate)` helpers, permanent deletion of `legacy_*_mut` and `app.project_mut()`, `0 / 0 / 0` front-end encapsulation lockout).
  - [`specs/02-cad-selection.md`](../../specs/02-cad-selection.md) (`ReloadModelCad` via `QueryContext::reload_topo`, strict `allow_needs_repick` zero-mutation rejection, unified `RemoveModel` pruning).
  - [`specs/05-operations.md`](../../specs/05-operations.md) (read-only `GenerationScope` filtered generation without `op.suppressed` mutation).
  - [`specs/08-ui-viewport.md`](../../specs/08-ui-viewport.md) (read-only `model_inspector.rs` & `gcode_preview.rs`, zeroed `mcp_bridge/dispatch.rs` fallbacks & rollback removal, `cad_import_mesh(replace_project=true)` replacement handling).
  - [`specs/09-persistence-cli.md`](../../specs/09-persistence-cli.md) (unified `ProjectSession::{create_new, save_to_path}` with cross-directory model/sketch/custom-font normalization and read-only `generate --op` `GenerationScope`).
  - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 58 `Shipped` / `Completed` with verified metrics).
  - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (updated `1,590` Active scenario counts across `161` `.feature` files, `55`-site `install_project` sweep, and Phase 58 scoreboard).
  - [`specs/13-mcp-automation.md`](../../specs/13-mcp-automation.md) (`0` MCP direct sites, deleted `legacy_doc_mut()` catch-all, unified `project_new`/`project_save`/`project_models`/`cad_import_mesh`/`cad_reload`, exact `56` core / `65` GUI tools).
  - [`plans/p058-frontend-encapsulation-lockout/000-overview.md`](000-overview.md) (record verified metrics & check off all Phase Exit Criteria).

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

# 2. Encapsulation ratchet guard (0/0/0/0) + deduplicated workspace tests + chip-bdd unit/meta/honesty guards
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
