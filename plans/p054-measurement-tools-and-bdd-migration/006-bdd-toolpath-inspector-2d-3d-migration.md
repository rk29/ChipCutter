[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m6 — BDD Toolpath Inspector Migration: 2D, 3D, Boundaries, Keep-Outs, & P52

**Wave:** 4 *(Parallel with `p54-m7` and `p54-m8` in a strictly disjoint worktree inside `crates/chip-bdd/src/steps/`)*
**Branch / Worktree:** `phase-54-m6` / `../ChipCutter-wt-p54-m6`

---

## 1. Goal

Migrate all ~**`75` Tool-B2 internal-peeking 2D, 3D, boundary, keep-out, fixture-avoidance, and 2.5D vertical-pocket/mesh `Then` handlers** off direct `world.toolpath_cache` / `GeneratedToolpath::segments_wcs` inspection onto `world.driver.query_toolpath_inspection(...)`, while keeping every existing `.feature` file untouched and wiring + untagging [`behavior/cam/toolpath_geometry_and_clearance_inspector.feature`](../../behavior/cam/toolpath_geometry_and_clearance_inspector.feature) (`9` expanded scenarios) across all 4 drivers.

---

## 2. Scope & Strict Disjoint Ownership

- **Owned Rust Step Modules (Disjoint from `p54-m7` and `p54-m8`):**
  - `crates/chip-bdd/src/steps/cam_2d/{chamfer_and_vcarve.rs,drilling_and_thread.rs,extended_presets_p45.rs,facing_and_pocket.rs,pocket_strategies.rs}` *(Note: `cam_2d/tools_and_fusion.rs` is owned by `p54-m8`!)*
  - `crates/chip-bdd/src/steps/cam_3d/{adaptive_roughing.rs,deburr_undercut.rs,extended_strategies.rs,extended_strategies_suite.rs,finishing_advisor_p45.rs,lifecycle_advisor.rs,surfacing.rs,waterline_steps.rs}` *(Note: `cam_3d/rotary.rs` & `rotary_stock_compose.rs` are owned by `p54-m7`; `undercut_deburr_tools.rs` is owned by `p54-m8`!)*
  - `crates/chip-bdd/src/steps/cam_boundaries/{bounds_25d.rs,bounds_3d_regions.rs,bounds_3d_silhouette.rs,overhang_clearance.rs,undercut_thread_sim.rs,verify.rs}`
  - `crates/chip-bdd/src/steps/keepout_reach/{fixtures.rs,keepout_25d_3d.rs,verify.rs}` *(Note: `keepout_reach/keepout_rotary.rs` is owned by `p54-m7`!)*
  - `crates/chip-bdd/src/steps/{p52_vertical_pocket.rs,p52_mesh_features.rs}`
  - `crates/chip-bdd/src/steps/p54_toolpath_inspector.rs` *(NEW — bindings for the incoming Tool B2 `.feature` file)*

- **Migration Requirements:**
  - Replace every direct `world.toolpath_cache.get_for_operation(...)` / `segments_wcs` loop inside the owned files with `world.driver.query_toolpath_inspection(...)`, asserting against the canonical `ToolpathInspectionReport` fields:
    - Spatial `(X, Y, Z)` bounds & boundary/stock/silhouette containment (`max_outside_mm`, `min_margin_mm`).
    - Distinct cutting Z levels, stepdown max/uniformity, lateral stepover & theoretical cusp.
    - Entry mode (`HelicalRamp`, `OpenAir`, `LinearRamp`, `PreDrill`, `CenterBore`), helical pitch & orbit radius, retract/rapid Z, rapid-lift count, and tab ramp alignment (`tab_marker_vs_ramp_center_err_mm`, `min_tab_bridge_z`).
    - Minimum clearances vs. fixtures, keep-out regions, islands, vertical walls, and relieved cutter necks.
    - Climb-vs.-conventional share, min/median/max feedrate, corner slowdown count, drill cycle breakthrough depth, cutter-comp/arc counts, and V-carve corner ramp angle.
  - Preserve **exact step semantic stability** (`behavior/RULES.md`): never relax any tolerance or silently skip segments.
  - Record key observed `ToolpathInspectionReport` fields into `world.value_log`.
  - Keep every modified and new `.rs` file strictly `<= 2,500` LOC (preferring `< 1,500` LOC) and register `p54_toolpath_inspector` cleanly without merge conflicts.

- **Incoming `.feature` File Untagged (`9` Expanded Scenarios):**
  - [`behavior/cam/toolpath_geometry_and_clearance_inspector.feature`](../../behavior/cam/toolpath_geometry_and_clearance_inspector.feature) (`7` blocks / `9` expanded scenarios) -> Active across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --filter "toolpath_geometry_and_clearance_inspector|machining_boundaries_25d_and_3d|keepout_and_fixture_avoidance|pocket_2d_strategies|waterline_3d_machining|open_pocket_vertical_face" --fail-on-unsupported
```
