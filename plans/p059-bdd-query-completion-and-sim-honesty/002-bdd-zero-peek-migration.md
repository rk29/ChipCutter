[Phase 59 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p59-m2 — BDD Zero-Peek Migration & `BddWorld::sim_results` Privacy

**Wave:** 2 *(Executes after `p59-m1` lands on the Phase 59 branch)*
**Branch / Worktree:** `phase-59-m2` / `../ChipCutter-wt-p59-m2`

---

## 1. Goal

Retire all **`54` remaining BDD `internal_peeks`** (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`), retire `BddDriver::resolve_setup`, and privatize `BddWorld::sim_results` — driving Command Architecture Burndown from `54` (`96.2%`) down to **`0 / 0 / 0 / 0` direct sites (`100.0%` Command/Query routing across GUI, CLI, MCP, and BDD)**.

---

## 2. Scope & Ownership

- **Crate Owned:** `crates/chip-bdd/` ONLY (`0` edits to `.feature` files; `0` edits to `chip-gui`/`chip-cli`/`chip-mcp`).

### 2.1 Retire All `24` `.resolve_with_sketches` Sites (`12` `driver/`, `12` `steps/`)
- **`driver/` (`12` sites):**
  - `driver/cli/workholding.rs:267`, `driver/gui/workholding.rs:391,394`, `driver/in_process/workholding.rs:272` -> route through `ProjectSession::query(ProjectQuery::InspectSetup { .. })` / `driver.query_setup_inspection` (using `fixture_plate_wcs_shift_xy_mm` from `p59-m1`).
  - `driver/gui/remediation_r4/shell_picking/viewport_picking.rs:492,768` -> query setup frame/bounds via `ProjectSession::query(ProjectQuery::InspectSetup { .. })`.
  - `driver/in_process/analysis_guards.rs:138` -> route through `ProjectSession::analyze_setup_reach` (`p59-m1`).
  - `driver/in_process/cam_ops.rs:174,270` -> route through `ProjectQuery::InspectSetup` and `ProjectSession::extract_operation_selection_features`.
  - `driver/in_process/p46_ops.rs:52` -> route through `ProjectSession::setup_stock_bottom_z_wcs` (`p59-m1`).
  - `driver/in_process/sim_post_bundle.rs:99,148` -> route through `ProjectSession::simulate_setup_with_fixtures` / `simulate_setup_with_cl_override` (`p59-m1`).
- **`steps/` (`12` sites):**
  - `steps/cad/mesh_formats_p44.rs:680`, `steps/cam_2d/extended_presets_p45.rs:638`, `steps/contextual/passes_rotary.rs:433,518`, `steps/keepout_reach/keepout_25d_3d.rs:435,488`, `steps/p52_vcarve_arcs.rs:168`, `steps/p54_stock_caliper.rs:377`, `steps/setups/fixtures_keepout.rs:79`, `steps/setups/wcs.rs:70`, `steps/simulation/volumetric_and_collision.rs:711` -> migrate onto `world.query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))` (consuming `chuck_u_{min,max}` and `fixture_plate_wcs_shift_xy_mm` from `p59-m1`) or `ProjectSession` read-only helpers.
  - `steps/cam.rs:119` -> remove hidden adaptive-fixture setup resolution from `when_generate_toolpaths_for_setup` (already redundant because `then_cutting_passes_outside_fixture_margin` and `then_rapids_retract_above_fixture_clearance_height` query `driver.query_toolpath_inspection(env, setup_idx, 0, true)`; coordinate cleanup cleanly with `p59-m3`).

### 2.2 Retire All `18` `world.sim_results` Sites (`2` `driver/`, `16` `steps/`) & Privatize `BddWorld::sim_results`
- **`driver/` (`2` sites):** `driver/p54_types.rs:64,68` -> read simulation results via `BddWorld::sim_results()` private accessor inside `world.query_with_driver` (never referencing `world.sim_results` from `driver/` or `steps/`).
- **`steps/` (`16` sites):**
  - `steps/cam_rotary/rotary_quality.rs:293,313,689,691`
  - `steps/gui/viewport_and_hover.rs:522`
  - `steps/p54_quant_stats.rs:515,517`
  - `steps/p54_stock_caliper.rs:569,571,695`
  - `steps/simulation/setup_sim.rs:113,115`
  - `steps/simulation/surface_finish.rs:166,168,180,182`
  Replace all direct `world.sim_results` reads/writes with a private `sim_results: Vec<SetupSimulationResult>` field on `BddWorld` accessed solely through `world.record_sim_result(...)` / `world.clear_sim_results()` (for `InProcessDriver` caching behind `query_with_driver`) and read-only `driver.query_simulation_metrics` / `driver.probe_simulated_stock` in all `Then` verifiers.

### 2.3 Retire All `8` `.exact_aabb(` Sites (`2` `driver/`, `6` `steps/`)
- `driver/cli/cad_vector.rs:521`, `driver/mcp/cad_vector.rs:442` -> query sketch bounds through `ProjectQuery::InspectSketch` (`SketchInspectionReport::bounds_min_mm` / `bounds_max_mm`).
- `steps/cam_boundaries/bounds_3d_regions.rs:144,148` -> consume `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}` (`p59-m1`).
- `steps/contextual/passes_2d.rs:1090`, `steps/p52_vcarve_arcs.rs:177`, `steps/sketches_hershey_snap_p45.rs:184`, `steps/sketches_p44.rs:804` -> route through `driver.query_sketch_inspection` (`ProjectQuery::InspectSketch`) or `ProjectSession` sketch-region helper (`p59-m1`).

### 2.4 Retire All `4` `.segments_wcs` Sites (`1` `driver/`, `3` `steps/`)
- `driver/p49_types.rs:242` -> gate test-only helper under `#[cfg(test)]` (also verify `steps/p49_tapered_cutters.rs:1747` remains strictly under `#[cfg(test)]`).
- `steps/cad/import.rs:594`, `steps/contextual/passes_setups_post.rs:507`, `steps/project_p44.rs:1160` -> route through `driver.query_toolpath_inspection` consuming `ToolpathInspectionReport::longest_horizontal_rapid_wcs` (`p59-m1`).

### 2.5 Retire `BddDriver::resolve_setup` (`9` Callers)
- Migrate all `9` callers of `world.driver.resolve_setup(...)` (`steps/fixture_plate.rs:300`, `steps/orientation_workholding.rs:729,732`, `steps/setups/rotary.rs:137`, `steps/setups/stock.rs:241`, `steps/setups/wcs.rs:131`, `steps/setups/wcs_and_pure2d.rs:145,299,352`) onto `world.query_with_driver(|drv, env| drv.query_setup_inspection(env, setup_idx))`.
- Delete `BddDriver::resolve_setup` from `crates/chip-bdd/src/driver/mod.rs` and its `4` driver implementations (`in_process`, `cli`, `gui`, `mcp`).

---

## 3. Verification Commands

```bash
python3 scripts/command_burndown.py
# Expect: GUI=0, CLI=0, MCP=0, BDD Steps=0, Total=0 direct sites (100.0% routed)
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported
```
