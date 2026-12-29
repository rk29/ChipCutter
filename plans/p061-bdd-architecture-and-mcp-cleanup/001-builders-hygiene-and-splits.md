[Phase 61 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p61-m1 — Oversized File Splits, BDD Builder Consolidation, & `try_*` Retirement

**Wave:** 1 *(Two disjoint parallel tracks `1A || 1B` running immediately on the post-Phase 60 domain-renamed tree)*
**Branches / Worktrees:**
- **Track 1A (Shipped & Integration Test Splits):** `phase-61-m1-a` / `../ChipCutter-wt-p61-m1-a` (`crates/chip-{project,stock,cam}/tests/` + any shipped file near headroom)
- **Track 1B (BDD Builders, `setup_sim.rs`, `try_*` Retirement, & `modals.rs` Split):** `phase-61-m1-b` / `../ChipCutter-wt-p61-m1-b` (`crates/chip-bdd/` ONLY)

---

## 1. Bottom Line & Goal

Eliminate all files exceeding or crowding the `2,500` LOC ceiling across integration tests and `chip-bdd`, consolidate `91` duplicated local BDD builder helpers into `crates/chip-bdd/src/builders/`, remove the remaining cross-module state peeks in `setup_sim.rs`, and retire `4` non-contextual `fn try_*` side-channel interceptors (ratcheting `MAX_TOTAL_TRY_FNS` from `6` down to `2`) with zero `.feature` changes.

---

## 2. Track 1A — Oversized Integration Test & Shipped File Splits (`crates/chip-{project,stock,cam}/tests/`)

1. **Split the `3` Integration Test Files `> 2,500` LOC:**
   - `crates/chip-project/tests/project_integration.rs` (`2,949` LOC) -> modular directory `crates/chip-project/tests/project_integration/{main.rs, persistence_and_bundles.rs, setups_and_carryover.rs, generation_and_cache.rs, validation_and_reload.rs}`, each `< 1,200` LOC.
   - `crates/chip-stock/tests/gpu_parity.rs` (`2,881` LOC) -> modular directory `crates/chip-stock/tests/gpu_parity/{main.rs, heightfield.rs, cylindrical.rs, tridexel.rs, metrology_and_finish.rs}`, each `< 1,200` LOC.
   - `crates/chip-cam/tests/strategies_invariants.rs` (`2,660` LOC) -> modular directory `crates/chip-cam/tests/strategies_invariants/{main.rs, prismatic_25d.rs, surface_3d.rs, rotary_and_undercut.rs}`, each `< 1,200` LOC.
2. **Shipped-File Headroom Check:**
   - Audit every non-test shipped file in `crates/chip-{cli,mcp,gui,stock,project,cam}/src/` post-Phase 60 (`workholding.rs`, `op.rs`, `setups_workholding.rs`, `machine_manager.rs`, `settings.rs`, `gpu/tridexel.rs`); split any file above `2,200` LOC so every shipped production file maintains `>= 300` LOC headroom below `2,500`.
3. **Invariant:** Exact same number of integration test cases pass (`cargo test --locked -p chip-project -p chip-stock -p chip-cam --tests`).

---

## 3. Track 1B — BDD Builder Consolidation, `setup_sim.rs`, `try_*` Retirement, & File Splits (`crates/chip-bdd/` ONLY)

1. **Consolidate `91` Duplicated Local Builder Helpers into `crates/chip-bdd/src/builders/`:**
   - **Box STL encoders (`5` copies):** Extend `builders/geometry.rs::box_stl_bytes` with a min/max AABB overload and delete all `5` local copies (`steps/cli_human_errors.rs`, `steps/simulation/standalone_backplot.rs`, `driver/cli/parity_surface.rs`, `steps/project_coverage.rs`, `driver/gui/gui_shell_panels_coverage/shell_picking/async_loaders.rs`).
   - **Rotary `3.175 mm` flat/ball tools (`2` verbatim pairs) & ad-hoc tools (`13` sites):** Consolidate into `builders/tools.rs` alongside `flat_endmill` / `ball_endmill`.
   - **2D rect sketch & DXF/SVG builders (`6` sites):** Consolidate into `builders/geometry.rs` (or `builders/sketches.rs`).
   - **STEP box/plate/extruded generators (`8` sites):** Route through `builders/geometry.rs` (delegating parametric STEP construction to `chip_fixtures::step::parametric` landed in Phase 60) and merge `builders/prismatic_mesh_geometry.rs` duplicates.
   - **Single/two-setup & pure-2D projects (`6` sites):** Consolidate into `builders/project.rs` (`build_plate_project_and_doc`, `make_single_setup_project`).
   - **Headless `ChipCutterApp` / `egui::Context` (`10` sites) & frame pumps (`4` sites):** Route through `builders/gui_harness.rs` (`new_headless_app`, `pump_ui_frame`).
   - **CLI/MCP op-status snapshot/restore & shared driver helpers:** Deduplicate `snapshot_statuses` (`8x`), `restore_unaffected_statuses` (`8x`), `first_builtin_drill*` (`4x`), and `collect_new_op_ids` (`2x`) into one shared helper module in `driver/` or `builders/project.rs`.
2. **Deduplicate Shared CLI/MCP JSON Parsing Helpers:**
   - Extract any remaining shared CLI/MCP `json_dto.rs` response-mapping glue (beyond `chip_project::reports::*` adopted in Phase 60) into `crates/chip-bdd/src/driver/json_dto_shared.rs`.
3. **Clean Remaining Peeks in `crates/chip-bdd/src/steps/simulation/setup_sim.rs`:**
   - Replace the `2` multiline `world.setups_state.expanded_workholding.expected_parallels.is_some()` peeks (`L90-96`, `L776-782`) with `ContextSimPlan` or read-only setup inspection queries.
   - Remove the hardcoded tapered-cutter op-ID check (`L232`), `11` direct reads/writes to the tapered-cutter world shadow struct (`L283-290`, `L335-349`), and side-channel writes into legacy simulation shadow state (`L269-325`), routing them through `ContextSimPlan` / `WorldCursor`.
4. **Retire `4` Non-Contextual `fn try_*` Interceptors (`MAX_TOTAL_TRY_FNS: 6 -> 2`):**
   - Eliminate all `4` legacy side-channel `fn try_*` hooks by expressing their behavior directly through `WorldCursor` / `ContextSimPlan` and read-only driver queries:
     1. `try_verify_lollipop_undercut_roof` (`steps/cam_boundaries/mod.rs:64` <- `volumetric_and_collision.rs:582`)
     2. `try_verify_inside_out_island_helical_entry` (`steps/cam_boundaries/mod.rs:105` <- `facing_and_pocket.rs:143`)
     3. `try_verify_toolpaths_clear_of_plate_hardware` (`steps/fixture_plate.rs:723` <- `cam.rs:271`)
     4. `try_undo_setup2_pose` (`steps/setups/orientation_workholding.rs:741` <- `reorder_and_history.rs:634`)
   - Retain only the `2` contextual enum sub-dispatch helpers (`try_apply_special_setup_preset`, `try_apply_extended_fixture` in `steps/contextual/passes_setups_post.rs`) and ratchet **`MAX_TOTAL_TRY_FNS`** from `6` down to **`2`** in `crates/chip-bdd/tests/honesty_guards/main.rs:286-300`.
5. **Split `chip-bdd` Files Near the `2,500` LOC Ceiling:**
   - Split `crates/chip-bdd/src/steps/gui/inspectors_modals/modals.rs` (`2,449` LOC, `51` LOC headroom) into cohesive submodules under `steps/gui/inspectors_modals/` (`tool_library_modal.rs`, `machine_post_modals.rs`, `sample_gallery_and_prefs_modals.rs`), each `< 1,200` LOC.
   - Split `crates/chip-bdd/src/steps/cross_surface_parity.rs` (`2,366` LOC) into a modular directory `< 1,200` LOC per file.

---

## 4. Invariants

- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **`MAX_TOTAL_TRY_FNS == 2`** enforced by `honesty_guards` with `0` allowlists.
- **`0` `.rs` files `> 2,500` LOC** across both `src/` and `tests/` workspace-wide.
- **`command_encapsulation_guard` stays PASS at `0 / 0 / 0 / 0` direct sites.**

---

## 5. Verification Commands

```bash
# Track 1A:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project -p chip-stock -p chip-cam --tests -- --test-threads=4
# Track 1B:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards
# Post-merge verification:
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
# Confirm 0 files > 2,500 LOC across src/ and tests/:
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
