[Phase 57 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p57-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p57-m1` and Wave 2 `p57-m2`–`p57-m4` have landed on the Phase 57 branch)*
**Branch / Worktree:** `phase-57-m5` / `../ChipCutter-wt-p57-m5`

---

## 1. Goal

Flip the **compile-time encapsulation lock** on all **`12–14` newly migrated D7 & D6 `pub` helpers** in `chip-project` (bringing locked helpers from **`57 -> 69–71` — locking 100% of mutators in `crates/chip-project/src/mutations.rs`!**), update GUI `mcp_bridge/dispatch.rs` (`is_session_command_tool` `19 -> 23` tools plus append-mode `cad_import_2d` guard; blanket-dirty fallback `4 -> 1` leaving ONLY `"project_models"`), tighten `crates/chip-project/tests/command_encapsulation_guard.rs` to exact zero-slack post-Phase-57 ceilings while banning direct `.tools.{push,remove,retain}(`, `.sketches.{push,remove,insert}(`, and `.entities.{push,remove,insert,retain}(` in production front-ends (allowing only pure-2D new-project bootstrap until D8), migrate **`~24` D7/D6 BDD `world_project_mut` sites** (`141 -> ~117`, driving Command Architecture Burndown from `266` [`80.3%`] to **`~179` direct sites [`~87.4%` routed]**), wire and untag all **`37` incoming Phase 57 `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p57_negative_tests.rs`), synchronize subsystem specifications and progression / Command Burndown / step-graph dashboards, and pass the streamlined single-pass verification gate.

---

## 2. Scope & Ownership

- **Compile-Time Encapsulation Lock (`chip-project`, internal tests, & `chip-gui/mcp_bridge/dispatch.rs`):**
  - Flip visibility from `pub` to `pub(crate)` for all **`12–14` newly migrated D7 + D6 helpers** and remove all `6` sketch mutator re-exports from `crates/chip-project/src/lib.rs`:
    - **D7 (`6–7` helpers locked in `crates/chip-project/src/document.rs`):**
      1. `apply_matching_presets_for_material`
      2. `sync_tool_from_global`
      3. `remove_tool_if_unused`
      4. `prune_unused_tools`
      5. `apply_machine_tool_swap`
      6. `ProjectDocument::tool_mut` *(compile-time `pub(crate)` lock; note `chip_tools::ToolLibrary::tool_mut` remains `pub` for user global tool libraries so static identifier scanning in `command_encapsulation_guard.rs` must not false-positive on `global_lib.tool_mut(...)`)*
      7. `apply_machine_defaults` *(lock if new-project bootstrap callers in `tabs.rs` & `generate_sample.rs` route cleanly via `UpdateProjectProperties`; otherwise defer this single bootstrap helper to D8)*
    - **D6 (`7` helpers locked in `crates/chip-project/src/mutations.rs` & `document.rs` — 100% of `mutations.rs` mutators locked!):**
      8. `mark_sketch_dependent_ops_dirty` (`mutations.rs`)
      9. `move_sketch_to_slot_in_project` (`mutations.rs`)
      10. `move_sketch_entity_to_slot_in_project` (`mutations.rs`)
      11. `duplicate_sketch_in_project` (`mutations.rs`)
      12. `add_sketch_entity_preset_in_project` (`mutations.rs`)
      13. `duplicate_sketch_entity_in_sketch` (`mutations.rs`)
      14. `ProjectDocument::reevaluate_sketches` (`document.rs`)
  - Update any remaining integration test callers in `crates/chip-project/tests/project_integration.rs` (e.g., `apply_machine_defaults` if locked) onto `ProjectSession::execute_with_context`.
  - **GUI `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` (`523` LOC):**
    - Add **`"project_set_properties"`**, **`"project_swap_machine"`**, **`"tools_manage"`**, and **`"sketch_manage"`** to `is_session_command_tool` (**`19 -> 23` command-routed MCP tools**), plus guard append-mode `"cad_import_2d"` (`args.get("append") == Some(&Value::Bool(true))`) so embedded MCP calls never double-record Undo!
    - Remove `"sketch_manage"`, `"project_swap_machine"`, and `"tools_manage"` from `propagate_dirty_after_mcp_mutation`'s transitional blanket-dirty fallback — leaving **ONLY `"project_models"` (`4 -> 1`)**!

- **Ratchet Guard Tightening (`crates/chip-project/tests/command_encapsulation_guard.rs`):**
  - Expand `LOCKED_COMMAND_HELPERS` from `57 -> 69–71` helpers (all newly locked uniquely-named D7/D6 mutators verified at `0` occurrences outside `crates/chip-project/`, with `ProjectDocument::tool_mut` enforced at compile time via `pub(crate)`).
  - Extend `frontends_have_zero_direct_lifecycle_mutations` to forbid direct `.tools.push(`, `.tools.remove(`, `.tools.retain(`, `.sketches.push(`, `.sketches.remove(`, `.sketches.insert(`, `.entities.push(`, `.entities.remove(`, `.entities.insert(`, and `.entities.retain(` across production `chip-gui`, `chip-cli`, and `chip-mcp` (allowlisting ONLY verified pure-2D new-project bootstrap sites until D8, alongside the existing `cli/generate.rs` `--op` filter entry, with exact zero-stale counts).
  - Tighten `transitional_escape_hatch_ceilings_never_regress` across `chip-gui` (`~37` total), `chip-cli` (`12` total, `legacy_doc_mut == 0`), and `chip-mcp` (`13` total, `legacy_doc_mut == 1`) to exact zero-slack post-Phase-57 counts.

- **BDD D7/D6 Direct-Site Burndown (`~24` sites) & 4-Driver Incoming Scenario Wiring (`37` scenarios):**
  - Migrate D7 & D6 BDD `world_project_mut` sites (`6` D7 in `steps/materials/presets.rs` [`5`] & `steps/p54_sketch_tool_cad/tool.rs` [`1`] + `18` D6 in `steps/sketches*.rs` [`17`] & `steps/p54_sketch_tool_cad/sketch.rs` [`1`], plus any applicable sketch browser sites in `steps/gui/browser_and_undo/` & `browser_controls.rs`) and `driver/in_process/` direct helper calls onto `ProjectSession::execute_with_context` / `BddDriver` — driving Command Architecture Burndown from `266` (`80.3%`) to **`~179` direct sites (`~87.4%` routed)**!
  - Wire and untag (`@ignore` -> Active) all **`3` incoming Phase 57 `.feature` files** across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`):
    1. [`behavior/project/project_properties_and_machine_swap_command_parity.feature`](../../behavior/project/project_properties_and_machine_swap_command_parity.feature) (`7` blocks, `11` expanded scenarios):
       - `UpdateProjectProperties` with `sync_setups=true` preserving 4-axis rotary post profile & syncing chuck dims; `sync_setups=false` preserving custom post overrides; `display_units` re-evaluating parametric sketch expressions & dirtying sketch ops; `ApplyMatchingMaterialPresets` updating primary + V-Carve clearing ops & dirtying Rest + carryover; `SwapProjectMachine` remapping primary + V-Carve clearing cutters, pruning unused cutters, & dirtying Rest + carryover; 5-row single-fault rejection outline (`blank-project-name`, `unknown-machine-profile`, `unknown-display-unit`, `invalid-swap-target-machine`, `unknown-swap-replacement-cutter`); and standalone Undo restoring machine & cutter assignments.
    2. [`behavior/cam/project_tool_library_command_parity.feature`](../../behavior/cam/project_tool_library_command_parity.feature) (`8` blocks, `12` expanded scenarios):
       - `AddProjectTool` sorted deterministic insertion leaving unrelated ops up to date; `UpdateProjectTool` flagging primary, V-Carve clearing, Rest, & carryover ops out of date; `SyncProjectTools` overwriting from global library & dirtying primary + V-Carve clearing + Rest ops; `RemoveProjectTool(force=true)` detaching V-Carve clearing cutter & dirtying Rest + carryover; `PruneUnusedProjectTools` sparing active V-Carve clearing cutter; `UpsertProjectToolPreset` dirtying referencing ops & Rest dependents; 5-row single-fault rejection outline (`duplicate-cutter-id`, `invalid-cutter-geometry`, `referenced-primary-cutter-without-force`, `referenced-vcarve-clearing-cutter-without-force`, `unknown-cutter-id`); and standalone Undo restoring force-removed clearing cutter & reference.
    3. [`behavior/sketches/sketch_authoring_and_transform_command_parity.feature`](../../behavior/sketches/sketch_authoring_and_transform_command_parity.feature) (`10` blocks, `14` expanded scenarios):
       - `AddSketch` collision-free ID after deletion; vector import with initial scale transform; `AddSketchEntity` custom `.ttf` font text building closed lettering regions & dirtying dependent ops; `MoveSketchEntity` shifting circle center & dirtying dependent, Rest, & carryover ops; `UpdateSketchMetadata` 3D face rebind dirtying ops vs. visibility toggle keeping clean ops up to date; `TransformSketchLayer` atomic scale + translate dirtying dependent ops; `RebuildSketches` dirtying dependent ops; 5-row single-fault rejection outline (`blank-sketch-name`, `duplicate-entity-id`, `non-finite-move-offset`, `zero-layer-scale-factor`, `out-of-range-sketch-index`); and standalone Undo restoring sketch visibility state.
  - **Strict `behavior/RULES.md` Compliance:**
    - Zero edits to all `156` pre-existing `.feature` files (contract stability).
    - Route all new steps strictly through `BddDriver` (real CLI subprocesses, real GUI commands/widgets/bridge, real MCP JSON-RPC calls, and `ProjectSession::execute_with_context` on InProcess); standalone Undo returns `NotApplicableToDriver` honestly on stateless CLI/standalone MCP.
    - Add zero new `fn try_*` interceptors; keep every `.rs` file strictly `<= 2,500` LOC (prefer `< 1,500` LOC).
    - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p57_negative_tests.rs` proving every new or modified `Then` verifier fails on corrupted rotary post/chuck dims, stale sketch expressions, missed V-Carve clearing / Rest / carryover invalidation, unsorted tools, deleted active clearing cutters, dropped custom-font regions, drifted circle centers, broken visibility clean-op preservation, missing error rejections, mutated state after rejection, or broken Undo restoration.
    - Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`18 / 18`** with **`0` allowlists**.

- **Single-Pass Coverage, Progression, Command Burndown, Step-Graph, & Spec Sync:**
  - Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` (seed-0 4-driver correctness + live 4-backend LLVM coverage + `5/5` dedup proofs) and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
  - Register `p57-m1`–`p57-m5` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` (including updated Command Architecture Burndown metrics) and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
  - Synchronize subsystem specifications (every link verified against actual files in `specs/`):
    - [`specs/01-architecture.md`](../../specs/01-architecture.md) (`79` `ProjectCommand` variants in `crates/chip-project/src/commands/`, `69–71` locked `pub(crate)` helpers including 100% of `mutations.rs` mutators, tightened ratchet guard banning `.tools.*`/`.sketches.*`/`.entities.*`).
    - [`specs/04-tool-library.md`](../../specs/04-tool-library.md) (deterministic sorted `doc.tools`, V-Carve `clearing_tool_id` usage protection & dirtying, unified `SyncProjectTools` overwrite parity, preset Rest/carryover invalidation, and machine-swap atomicity).
    - [`specs/05-operations.md`](../../specs/05-operations.md) (primary + V-Carve clearing + Rest Machining invalidation across tool, preset, machine-swap, and sketch mutations; quick-sketch-op creation routed via `AddOperation`).
    - [`specs/06-simulation.md`](../../specs/06-simulation.md) (transitive carryover stock invalidation guarantees across project-property, tool, preset, machine-swap, and sketch mutations).
    - [`specs/08-ui-viewport.md`](../../specs/08-ui-viewport.md) (zeroed Browser & Sketch Inspector direct sites, modal/visibility Undo parity, custom-font viewport/headless sketch rebuilds, `23` command-routed embedded MCP tools / `1` remaining fallback).
    - [`specs/09-persistence-cli.md`](../../specs/09-persistence-cli.md) (CLI `project`, `tools`, `import-2d`, and `sketch` command-backed validation, expression re-evaluation, and Rest/carryover invalidation parity).
    - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 57 `Shipped` / `Completed` with verified metrics).
    - [`specs/11-sketches-vectors.md`](../../specs/11-sketches-vectors.md) (canonical `finalize_sketch_in_project` preserving `custom_fonts`, collision-free sketch/entity IDs, legacy `Circle::center_xy` normalization, atomic `TransformSketchLayer`, and 3D face rebind / `RebuildSketches` invalidation).
    - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (updated `1,569` Active scenario counts across `159` `.feature` files & Phase 57 coverage/burndown summary).
    - [`specs/13-mcp-automation.md`](../../specs/13-mcp-automation.md) (MCP `project_set_properties`, `project_swap_machine`, `tools_manage`, `cad_import_2d`, and `sketch_manage` command-backed parity, split `executor/sketches.rs`, and exact `56` core / `65` GUI tool counts).
    - [`plans/p057-project-tools-and-sketch-commands/000-overview.md`](000-overview.md) (record verified metrics & check off all Phase Exit Criteria).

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
