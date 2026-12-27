[Phase 56 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p56-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p56-m1` and Wave 2 `p56-m2`–`p56-m4` have landed on the Phase 56 branch)*
**Branch / Worktree:** `phase-56-m5` / `../ChipCutter-wt-p56-m5`

---

## 1. Goal

Flip the **compile-time encapsulation lock** on all **`34–35` newly migrated D4 & D5 `pub` helpers** in `chip-project` (bringing locked helpers from **`22 -> 56–57`, including `ProjectDocument::mark_setup_and_carryover_dependents_dirty`**), update `chip-demos` and `chip-project/tests/*` callers onto `ProjectSession::execute_with_context`, add all `9` newly migrated D4/D5 tools to GUI `mcp_bridge/dispatch.rs::is_session_command_tool` (`10 -> 19` tools, leaving only `4` unmigrated tools in the transitional dirtying fallback), tighten `crates/chip-project/tests/command_encapsulation_guard.rs` to exact zero-slack post-Phase-56 ceilings while banning direct `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, and `.part_patterns.{push,remove}(` in production front-ends, migrate all **`28` D4/D5 BDD `world_project_mut` sites** (`16` D4 + `12` D5, driving Command Architecture Burndown from `365 -> ~266–267` direct sites / `~79.0%` routed), wire and untag all **`35` incoming Phase 56 `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p56_negative_tests.rs`), synchronize subsystem specifications and progression / Command Burndown / step-graph dashboards, and pass the streamlined single-pass verification gate.

---

## 2. Scope & Ownership

- **Compile-Time Encapsulation Lock (`chip-project`, `chip-demos`, `chip-gui/mcp_bridge/dispatch.rs`, & internal tests):**
  - Flip visibility from `pub` to `pub(crate)` for all **`34–35` migrated D4 + D5 helpers** and remove their re-exports from `crates/chip-project/src/lib.rs`:
    - **D4 (`23` helpers locked in `commands/workholding.rs` & `mutations.rs`):**
      1. `add_fixture_preset_in_setup`
      2. `add_fixture_plate_in_setup`
      3. `add_rotary_module_fixture_in_setup`
      4. `insert_vise_preset_in_setup`
      5. `add_vise_preset_in_setup`
      6. `insert_vblock_fixture_in_setup`
      7. `add_vblock_fixture_in_setup`
      8. `insert_parallels_fixture_in_setup`
      9. `add_parallels_fixture_in_setup`
      10. `insert_block123_fixture_in_setup`
      11. `add_block123_fixture_in_setup`
      12. `add_plate_dowel_pin`
      13. `update_plate_dowel_pin`
      14. `add_plate_clamp`
      15. `update_plate_clamp`
      16. `remove_plate_hardware`
      17. `duplicate_fixture_in_setup`
      18. `move_fixture_to_slot_in_project`
      19. `apply_flip_jig_plan`
      20. `apply_soft_jaw_plan`
      21. `apply_fixture_plate_workflow_plan`
      22. `snapshot_rest_upstream_ids`
      23. `next_unique_setup_id`
    - **D5 (`11–12` helpers locked in `document.rs`, `placement.rs`, `patterns.rs`, & `nesting.rs`):**
      24. **`ProjectDocument::mark_setup_and_carryover_dependents_dirty`** (`document.rs` — zero external callers remain after `p56-m2`!)
      25. `ProjectDocument::apply_setup_model_transform` (`document.rs`)
      26. `ProjectDocument::apply_setup_part_placement` (`document.rs`)
      27. `ProjectDocument::seed_setup_part_placements` (`document.rs`)
      28. `seed_setup_part_placements_for_parts` (`document.rs`)
      29. `arrange_setup_parts` (`placement.rs`)
      30. `align_setup_parts` (`placement.rs`)
      31. `apply_part_pattern` (`patterns.rs`)
      32. `remove_part_pattern` (`patterns.rs`)
      33. `rebuild_pattern_placements` (`patterns.rs`)
      34. `nest_setup_sheet` (`nesting.rs`)
      35. `next_pattern_id` (`patterns.rs`, locked if 0 external read-only preview callers remain)
  - **Update `chip-demos` & `chip-project/tests/*` callers onto `ProjectSession::execute_with_context`:**
    - `crates/chip-demos/src/{fixture_plate_flip.rs,nesting_patterns_samples.rs}`
    - `crates/chip-project/tests/{m106_modular_fixture_plates.rs,m108_fixture_plate_wizard.rs,multimodel_project_tests.rs,workholding_e2e.rs,phase47_samples_sim.rs,sheet_nesting_shared_tabs_sim.rs,mesh_25d_cam_synergy.rs}`
  - **GUI `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` (`521` LOC):**
    - Add all **`9` newly migrated D4/D5 MCP tools** (`"workholding_add"`, `"workholding_remove"`, `"workholding_wizard"`, `"setup_set_model_pose"`, `"setup_set_part_pose"`, `"setup_arrange_parts"`, `"setup_align_parts"`, `"pattern_manage"`, `"nest_sheet"`) to `is_session_command_tool` (**`10 -> 19` command-routed MCP tools**, preventing double-Undo recording!).
    - Remove `"setup_set_model_pose"`, `"workholding_add"`, `"workholding_remove"`, and `"workholding_wizard"` from `propagate_dirty_after_mcp_mutation`'s transitional whole-project dirtying fallback — leaving **only `4` unmigrated tools** (`"sketch_manage"`, `"project_models"`, `"project_swap_machine"`, `"tools_manage"`).

- **Ratchet Guard Tightening (`crates/chip-project/tests/command_encapsulation_guard.rs`):**
  - Expand `LOCKED_COMMAND_HELPERS` from `22 -> 56–57` helpers verified at `0` occurrences outside `crates/chip-project/`.
  - Extend `frontends_have_zero_direct_lifecycle_mutations` to forbid direct `.fixtures.push(`, `.fixtures.remove(`, `.fixtures.insert(`, `.part_placements.push(`, `.part_placements.remove(`, `.part_patterns.push(`, and `.part_patterns.remove(` across production `chip-gui`, `chip-cli`, and `chip-mcp` (retaining `NON_LIFECYCLE_ALLOWLIST` strictly at `1` entry: `crates/chip-cli/src/commands/generate.rs`).
  - Tighten `transitional_escape_hatch_ceilings_never_regress` across `chip-gui` (`~87–88` total), `chip-cli` (`19` total, `legacy_doc_mut == 0`), and `chip-mcp` (`19` total, `legacy_doc_mut == 1`) to exact zero-slack post-Phase-56 counts.

- **BDD D4/D5 Direct-Site Burndown (`28` sites) & 4-Driver Incoming Scenario Wiring (`35` scenarios):**
  - Migrate all **`28` D4/D5 `world_project_mut` sites** (`16` D4 in `steps/fixture_plate.rs` [`8`], `steps/setups/expanded_workholding.rs` [`7`], `steps/setups/wizards.rs` [`1`] + `12` D5 in `steps/setups/multi_model.rs` [`8`], `p46_multimodel.rs` [`2`], `p47_nesting_patterns.rs` [`2`]) and internal `driver/in_process/{workholding,orientation_workholding,p45_m3_ops,p46_ops,p47_ops,p50_ops,mod}.rs` direct helper calls onto `ProjectSession::execute_with_context` / `BddDriver` — driving Command Architecture Burndown from `365 -> ~266–267` direct sites (`~79.0%` routed, `1,000+` command sites)!
  - Wire and untag (`@ignore` -> Active) all **`3` incoming Phase 56 `.feature` files** across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`):
    1. [`behavior/setups/workholding_fixture_command_parity.feature`](../../behavior/setups/workholding_fixture_command_parity.feature) (`8` blocks, `11` expanded scenarios):
       - Rotary chuck fixture sync across surfaces, custom model fixture unique ID & dirtying, `RemoveFixture` pruning op & shared keep-out refs + Rest & carryover dirtying, removing fixture plate resetting locating-pin WCS origin + carryover dirtying, `DuplicateFixture` inserting immediately after source with unique ID, `ReorderFixture` preserving unrelated setups up to date, 4-row single-fault rejection outline (`out-of-range-fixture-index`, `duplicate-fixture-id`, `out-of-range-reorder-slot`, `blank-fixture-name`), and standalone Undo scenario.
    2. [`behavior/setups/fixture_plate_and_wizard_command_parity.feature`](../../behavior/setups/fixture_plate_and_wizard_command_parity.feature) (`7` blocks, `12` expanded scenarios):
       - Hold-down clamp preserving distinct `bolt_diameter_mm` vs `strap_height_mm`, moving locating pin flagging active & carryover setups out of date, removing locating pin reverting WCS origin & flagging carryover setups out of date, 3-row wizard parity outline (`two-sided-flip-jig`, `soft-jaws`, `fixture-plate-workflow`) assigning unique IDs & compatible cutters, repeated flip-jig wizard collision-free IDs, 4-row single-fault plate hardware rejection outline (`out-of-bounds-plate-slot`, `wrong-plate-hole-kind`, `duplicate-hardware-id`, `unknown-hardware-id`), and standalone Undo scenario restoring pin & locating-pin WCS origin.
    3. [`behavior/setups/part_placement_and_nesting_command_parity.feature`](../../behavior/setups/part_placement_and_nesting_command_parity.feature) (`9` blocks, `12` expanded scenarios):
       - Mirrored part placement computing mirrored bounds + carryover dirtying, setup model pose translation + carryover dirtying, multi-part grid arrangement spacing parity, multi-part minimum-Y alignment parity, atomic 4-quadrant XY mirror pattern creation, clearing patterns also clearing sheet nesting metadata, sheet nesting packing `$copy_count` copies inside sheet bounds, 4-row single-fault rejection outline (`non-finite-part-pose`, `negative-arrange-spacing`, `unknown-pattern-id`, `oversized-sheet-nest-part`), and standalone Undo scenario removing all 4 mirrored instances in one Undo step.
  - **Strict `behavior/RULES.md` Compliance:**
    - Zero edits to all `153` pre-existing `.feature` files (contract stability).
    - Route all new steps strictly through `BddDriver` (real CLI subprocesses, real GUI commands/widgets/bridge, real MCP JSON-RPC calls, and `ProjectSession::execute_with_context` on InProcess); standalone Undo returns `NotApplicableToDriver` honestly on stateless CLI/standalone MCP.
    - Add zero new `fn try_*` interceptors; keep every `.rs` file strictly `<= 2,500` LOC (prefer `< 1,500` LOC).
    - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p56_negative_tests.rs` proving every new or modified `Then` verifier fails on mismatched chuck/clamp/pin/pose/gap values, dangling fixture or pin-WCS references, missed Rest or carryover invalidation, duplicate IDs, non-mirrored AABBs, surviving sheet-nest summaries, missing error rejection, mutated state after rejection, or broken Undo restoration.
    - Confirm `crates/chip-bdd/tests/honesty_guards/` passes **`18 / 18`** with **`0` allowlists**.

- **Single-Pass Coverage, Progression, Command Burndown, Step-Graph, & Spec Sync:**
  - Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` (seed-0 4-driver correctness + live 4-backend LLVM coverage + `5/5` dedup proofs) and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
  - Register `p56-m1`–`p56-m5` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` (including updated Command Architecture Burndown metrics) and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
  - Synchronize subsystem specifications (every link verified against actual files in `specs/`):
    - [`specs/01-architecture.md`](../../specs/01-architecture.md) (`ProjectSession::execute_with_context`, `55` `ProjectCommand` variants in `crates/chip-project/src/commands/`, `56–57` locked `pub(crate)` helpers including `mark_setup_and_carryover_dependents_dirty`, tightened ratchet guard banning `.fixtures.*`/`.part_placements.*`/`.part_patterns.*`).
    - [`specs/03-setups-wcs.md`](../../specs/03-setups-wcs.md) (unified `RemoveFixture` & `RemovePlateHardware` `WcsOriginMode::FixtureDatumPin` reset + transitive carryover invalidation, mirrored part placement bounds parity, atomic `MirrorXY` patterns & sheet-nest cleanup).
    - [`specs/05-operations.md`](../../specs/05-operations.md) (fixture removal pruning `op.avoid.fixture_ids` & shared keep-out fixture links with scoped Rest Machining invalidation, wizard auto-tool-picking).
    - [`specs/06-simulation.md`](../../specs/06-simulation.md) (transitive carryover stock invalidation guarantees across workholding, fixture-plate, wizard, part-placement, pattern, and nesting mutations).
    - [`specs/08-ui-viewport.md`](../../specs/08-ui-viewport.md) (GUI Setup Inspector, Workholding Wizards, Browser, viewport gizmo/placement modes, and headless API command routing; `19` command-routed embedded MCP tools).
    - [`specs/09-persistence-cli.md`](../../specs/09-persistence-cli.md) (CLI `workholding*`, `setup set-model-pose`/`set-part-pose`/`arrange`/`align`/`pattern`/`nest`, and `transform-model --setup` command-backed validation & parity).
    - [`specs/10-roadmap.md`](../../specs/10-roadmap.md) (mark Phase 56 `Shipped` / `Completed` with verified metrics).
    - [`specs/12-behavior-testing.md`](../../specs/12-behavior-testing.md) (updated `1,532` Active scenario counts across `156` `.feature` files & Phase 56 coverage/burndown summary).
    - [`specs/13-mcp-automation.md`](../../specs/13-mcp-automation.md) (MCP `workholding_*`, `setup_set_model_pose`/`setup_set_part_pose`/`setup_arrange_parts`/`setup_align_parts`, `pattern_manage`, and `nest_sheet` parity, validation, mirrored-AABB, & Undo upgrades).
    - [`plans/p056-workholding-and-placement-commands/000-overview.md`](000-overview.md) (record verified metrics & check off all Phase Exit Criteria).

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
