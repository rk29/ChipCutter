# Milestone p40-m3 Implementation Plan — Post-Go `cam/` & `simulation/` Contextual Rollout & `ContextSimPlan` Consolidation

## Goal

Following User Go approval of the `p40-m2` Pilot, roll out composable `WorldCursor` + `ModelFeatures` + `kebab-case` contextual building blocks across the remaining `behavior/cam/*.feature` and `behavior/simulation/*.feature` catalogs (`cam_2d`, `cam_3d`, `cam_rotary`, remaining `cam_boundaries`, and `simulation/`). Collapse monolithic single-use `Given` builders, retire redundant shadow state fields in `BddWorld`, and replace cross-module domain side-channel peeks in `crates/chip-bdd/src/steps/simulation/setup_sim.rs` with declarative `ContextSimPlan` execution—preserving `100%` three-driver parity (`InProcess`, `CLI`, `GUI`), Rule 1 equivalence classes, and zero assertion weakening.

> [!IMPORTANT]
> **Precondition:** Start `p40-m3` **only after** explicit User Go approval at the `p40-m2` Pilot checkpoint.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-40-m3` / `../ChipCutter-wt-p40-m3`
- **Crates & Files:**
  - `behavior/cam/*.feature` — converge high-fragmentation single-use `Given` scenarios across:
    - **2.5D CAM (`cam_2d`):** `facing_and_pocket.feature`, `contour_tabs_and_rest.feature`, `outer_contour_holding_tabs.feature`, `drilling_and_thread.feature`, `chamfer_and_vcarve.feature`, `vcarve_clearing_and_inlay.feature`, `vcarve_corner_ramping.feature`, `tool_and_cutter_validation.feature`
    - **3D CAM (`cam_3d`):** `3d_finishing_gouge_accuracy.feature`, `surface_3d_and_overhangs.feature`, `undercuts_and_3d_deburr.feature`, `operation_lifecycle_and_advisor.feature`
    - **4th-Axis Rotary (`cam_rotary`):** `rotary_4axis_machining.feature`, `rotary_4axis_strategies.feature`, `rotary_box_stock_and_eccentric_machining.feature`
    - **Remaining Boundaries & Reach (`cam_boundaries`, `keepout_reach`):** `overhang_and_reach_protection.feature`, `undercut_and_thread_verification.feature`, `reach_and_machinability_advisor.feature`
  - `behavior/simulation/*.feature` — converge remaining simulation feature files:
    - `volumetric_and_rotary_simulation.feature`
    - `simulation_metrology_and_playback.feature`
    - `surface_speed_and_finish_heatmap.feature`
  - `crates/chip-bdd/src/builders/{model_archetypes,world_context}.rs` — extend procedural model archetypes (`curved-surface`, `overhanging-t-flange`, `eccentric-crankpin`, `cylindrical-shaft`, `threaded-bore-plate`, `chamfered-plate`, `vcarve-acute-contour`, `pocketed-island-part`) and operation/rotary/simulation context builders
  - `crates/chip-bdd/src/steps/params/contextual.rs` & `crates/chip-bdd/src/steps/contextual/` — extend `kebab-case` contextual enums (`ModelArchetype`, `SetupKind`, `StockPreset`, `CutterClass`, `CamOpKind`, `RotaryStrategyKind`, `SimFaultMode`, etc.) keeping every enum cohesive and every variant used (`0` `unused_enum_variants`)
  - `crates/chip-bdd/src/steps/{cam_2d,cam_3d,cam_rotary,cam_boundaries,keepout_reach,simulation}/**` — delete superseded single-use `Given` setup builders and re-anchor `Then` assertions to `WorldCursor` (`OpTag`, `SetupTag`, `OpContextParams`) and `ModelFeatures`
  - `crates/chip-bdd/src/world.rs` — retire redundant top-level shadow fields superseded by `WorldCursor` + `ModelFeatures` + `OpContextParams` + `ContextSimPlan` (e.g., `holding_tabs`, `finishing_3d`, `vcarve`, and redundant per-module geometry mirrors)
  - `crates/chip-bdd/src/steps/simulation/setup_sim.rs` — eliminate ad-hoc domain side-channel peeks (`world.cam_boundaries.l_arm_mm`, `world.holding_tabs.is_some()`, `world.finishing_3d`, and cross-module `try_sim_*` dispatch where subsumed by `ContextSimPlan`) so `when_run_stock_simulation_for_setup` executes declaratively from `world.cursor.sim_plan`
  - `crates/chip-bdd/src/tests.rs` — add/update unit tests for `ContextSimPlan` execution, retired-shadow-field invariants, and any touched `Then` templates (Rule 4)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Every contextual enum added or extended in `p40-m3` enforces `REQUIRE_KEBAB_CASE = true` and Rule 1 equivalence classes (no arbitrary dimensions, no machine/brand names, no catch-all mega-enums).
  - Soft authoring ceiling of `3–8` `Given`/`And` lines per scenario respected across all migrated files (split multi-behavior scenarios cleanly under Rule 2 if needed rather than exceeding the ceiling).
  - `no_ambiguous_adjacent_contextual_ops`, `validate_templates()`, `unused_bindings == 0`, and `unused_enum_variants == 0` strictly green.
  - Zero dropped behaviors, zero weakened assertions, and `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`).

---

## Proposed Changes

### 1. `cam_2d` & `cam_3d` Contextual Convergence
- Extend `builders/model_archetypes.rs` with `GenCtx`-generated archetypes for prismatic/pocketed/boss/curved/overhanging/threaded parts using `3D model` phrasing unless STEP/STL format is behaviorally significant.
- Compose `2.5D` (`2d-facing`, `2d-pocket`, `2d-adaptive`, `2d-contour`, `drilling`, `helical-bore`, `helical-thread-mill`, `edge-chamfer`, `v-carve`) and `3D` (`3d-adaptive`, `3d-waterline`, `3d-parallel`, `3d-scallop`, `3d-pencil`, `3d-edge-deburring`, `3d-undercut`, `slot-undercut`, `dovetail`) operations cleanly onto `WorldCursor` with `CutterClass` (`flat-endmill`, `ball-nose`, `chamfer-mill`, `v-bit`, `twist-drill`, `thread-mill`, `lollipop`, `slot-mill`, `dovetail-cutter`, `reduced-flute-wider-shank`, `limited-stickout`).
- Keep bespoke scenarios that test distinct single-purpose workflows (e.g., Fusion 360 `.tools` import or material preset matching where contextual setup adds no reuse value) crisp and unchanged rather than forcing artificial indirection.

### 2. `cam_rotary` & Remaining `cam_boundaries` Convergence
- Add `4-axis-rotary` and `indexed-3-plus-1` to `SetupKind` and rotary stock presets (`cylindrical`, `rectangular-box-rotary`) to `StockPreset`.
- Migrate `rotary_4axis_machining`, `rotary_4axis_strategies`, `rotary_box_stock_and_eccentric_machining`, `overhang_and_reach_protection`, `undercut_and_thread_verification`, and `reach_and_machinability_advisor` onto shared rotary/overhang archetypes and contextual operation steps, collapsing duplicated builder code across `cam_rotary/` and `cam_boundaries/`.

### 3. `simulation/` Convergence, `BddWorld` Shadow-Field Retirement, & `ContextSimPlan`
- Migrate `volumetric_and_rotary_simulation`, `simulation_metrology_and_playback`, and `surface_speed_and_finish_heatmap` onto contextual root setup/model/operation steps that configure `world.cursor.sim_plan` directly (probe rays, gouge tolerance, tab bridge checks, surface-finish mode, chuck/fixture encroachment cases).
- Refactor `crates/chip-bdd/src/steps/simulation/setup_sim.rs`:
  - Replace hardcoded module-state checks (`world.cam_boundaries.l_arm_mm > 0.0`, `world.holding_tabs.is_some()`, `world.finishing_3d`, `world.simulation.enable_surface_finish`, and domain-specific fallback branches) with clean reads from `world.cursor.sim_plan`.
  - Keep any remaining `setups/`-owned simulation hook (`try_sim_rapid_avoid`, `try_sim_encroaching_parallels`) cleanly migrated in `p40-m4` when `setups/` moves onto `ContextSimPlan`.
- Retire redundant shadow state slots in `crates/chip-bdd/src/world.rs` (`holding_tabs`, `finishing_3d`, `vcarve`, and any now-empty per-module state fields) once all their readers consume `WorldCursor` + `ModelFeatures` + `OpContextParams`.

---

## Execution Rules During `p40-m3`

1. **Per-Subdomain Atomic Passes:** Migrate one subdomain at a time (`cam_2d` → `cam_3d` → `cam_rotary` + remaining `cam_boundaries` → `simulation/`), deleting superseded handlers immediately and verifying `cargo test --locked -p chip-bdd --test behavior_scenarios` after each pass.
2. **Preserve Rule 2 & Granularity Ceiling:** Never bloat a scenario past `8` `Given`/`And` lines; prefer semantic domain modifiers or clean Rule 2 splits.
3. **Preserve `v0.39.0` Prose Enums Until `p40-m4`:** Do not mix Phase 39 prose-enum renaming into `p40-m3` diffs; keep `p40-m3` focused purely on `cam/` + `simulation/` contextual composition and `ContextSimPlan` cleanup so diffs remain reviewable.

---

## BDD Scenarios Planned

- **Zero new `@ignore` scenarios; zero dropped behaviors:**
  - All `>= 202` Active scenarios across `74` `.feature` files remain Active and `100%` passing across `InProcess`, `CLI`, and `GUI` (`0` `@ignore`, `0` `Not Yet Supported`).

---

## Verification Plan

1. **Meta-Audits & Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **Reuse Trajectory & Rust↔Python Parity Gate:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm significant reduction in single-use `Given`s, `unused_bindings == 0`, `unused_enum_variants == 0`, and `no_ambiguous_adjacent_contextual_ops` passing.
3. **Full 3-Driver Multi-Seed Parity Gate:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
