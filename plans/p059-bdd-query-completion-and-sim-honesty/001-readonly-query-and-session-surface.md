[Phase 59 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p59-m1 — Additive Read-Only Query & Session Surface

**Wave:** 1 *(Foundation — lands first on the Phase 59 branch before `chip-bdd` migrations begin)*
**Branch / Worktree:** `phase-59-m1` / `../ChipCutter-wt-p59-m1`

---

## 1. Goal

Add the minimal read-only query fields, 2D boundary bounds accessors, and `ProjectSession` helpers in `chip-cam` and `chip-project` needed to retire all `54` remaining BDD `internal_peeks` (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`) without introducing breaking schema or serde changes.

---

## 2. Scope & Ownership

- **Crates & Files Owned (`crates/chip-cam/` & `crates/chip-project/` ONLY):**
  - `crates/chip-project/src/query/setup.rs` (`219` -> `~255` LOC):
    - Extend `SetupRotaryInspection` with `#[serde(default)]` additive fields:
      - `pub chuck_u_min: f64`
      - `pub chuck_u_max: f64`
      populated directly from `ResolvedRotaryConfig` inside `handle_inspect_setup`.
    - Extend `SetupInspectionReport` with `#[serde(default, skip_serializing_if = "Option::is_none")]`:
      - `pub fixture_plate_wcs_shift_xy_mm: Option<[f64; 2]>`
      populated from the resolved fixture-plate WCS XY datum shift when a modular fixture plate datum pin is active.
  - `crates/chip-cam/src/toolpath_inspect.rs` (`1,321` -> `~1,365` LOC) & `crates/chip-project/src/query/toolpath.rs` (`177` -> `~185` LOC):
    - Extend `ToolpathInspectionReport` with `#[serde(default, skip_serializing_if = "Option::is_none")]`:
      - `pub longest_horizontal_rapid_wcs: Option<([f64; 3], [f64; 3], f64)>`
      recording `(start_wcs, end_wcs, xy_length_mm)` of the longest horizontal rapid segment (`SegmentMotion3D::Rapid` with `xy_len > 1e-6`), enabling `steps/cad/import.rs:594`, `steps/contextual/passes_setups_post.rs:507`, and `steps/project_p44.rs:1160` to retire `.segments_wcs` peeks cleanly through `ProjectQuery::InspectToolpath`.
  - `crates/chip-cam/src/surface3d/levels.rs` (`614` -> `~645` LOC):
    - Add read-only helper methods on `ResolvedBoundary2D` (returned by `resolve_3d_boundary_config_detailed`):
      - `pub fn nominal_bounds_xy(&self) -> Option<([f64; 2], [f64; 2])>`
      - `pub fn effective_bounds_xy(&self) -> Option<([f64; 2], [f64; 2])>`
      computing the union XY bounding box across `nominal_region.regions` / `effective_region.regions` inside `chip-cam`, eliminating `.exact_aabb(` peeks in `steps/cam_boundaries/bounds_3d_regions.rs:144,148`.
  - `crates/chip-project/src/session.rs` (`656` -> `~740` LOC):
    - Add read-only `ProjectSession` helpers that internally perform setup/sketch resolution and simulation without exposing raw `Setup::resolve_with_sketches` or `SetupSimulationResult` internals to callers:
      1. **Read-only Reach Analysis helper (`analyze_setup_reach`):** resolves the specified setup against supplied `QueryContext` (`primary_cad` / `cad_docs`) and runs `chip_cam::reach_analysis` returning the typed reach report directly (retiring `.resolve_with_sketches` in `driver/in_process/analysis_guards.rs:138` and `steps/keepout_reach/keepout_25d_3d.rs:435,488`).
      2. **Read-only Sketch-Region Extraction helper (`extract_setup_sketch_regions` / `extract_operation_selection_features`):** resolves the setup and extracts closed/open 2D sketch regions or selection features for a setup/operation read-only (retiring `.resolve_with_sketches` and `.exact_aabb(` in `steps/p52_vcarve_arcs.rs`, `steps/contextual/passes_2d.rs`, and `steps/sketches*.rs` where setup-space sketch projection is required).
      3. **Read-only Override Simulation helper (`simulate_setup_with_cl_override` / `simulate_setup_with_fixtures`):** resolves setup + parametric fixtures internally inside `chip-project` and runs simulation with optional synthetic CL events or verification overrides (retiring `.resolve_with_sketches` in `driver/in_process/sim_post_bundle.rs:99,148` and `driver/in_process/cam_ops.rs:174,270`).
      4. **Read-only Setup Stock Bottom Z helper (`setup_stock_bottom_z_wcs`):** computes resolved setup stock bottom Z via `ProjectQuery::InspectSetup` / internal setup resolution (retiring `.resolve_with_sketches` in `driver/in_process/p46_ops.rs:52` and `driver/{cli,gui,mcp}/workholding.rs`).
  - **Unit & Serde Backward-Compatibility Tests (`crates/chip-project/src/query/tests.rs` & `crates/chip-cam/src/toolpath_inspect.rs`):**
    - Verify `SetupRotaryInspection::chuck_u_{min,max}` and `SetupInspectionReport::fixture_plate_wcs_shift_xy_mm` serialize cleanly and deserialize legacy JSON missing the new fields via `#[serde(default)]`.
    - Verify `ToolpathInspectionReport::longest_horizontal_rapid_wcs` returns `None` when no horizontal rapid exists and returns exact `(start, end, xy_len)` for the longest horizontal rapid when multiple rapids exist.
    - Verify `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}` returns `None` on empty regions and exact signed-offset XY bounds on non-empty boundaries.
    - Verify all new read-only `ProjectSession` helpers do not mutate `self.doc()` or push any Undo snapshot (`undo_len() == 0`).

- **Invariants:**
  - Zero edits to `crates/chip-bdd/` or `behavior/`.
  - Zero new external crates (`0` `Cargo.toml` dependency additions).
  - Zero breaking changes to existing `ProjectQuery` / `QueryOutcome` JSON schemas (all new fields additive with `#[serde(default)]`).
  - Every modified `.rs` file remains `<= 2,500` LOC.

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cam -p chip-project --all-targets -- -D warnings
wc -l crates/chip-cam/src/{toolpath_inspect.rs,surface3d/levels.rs} \
  crates/chip-project/src/{session.rs,query/setup.rs,query/toolpath.rs}
```
