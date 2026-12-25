[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m8 — BDD Sketch Dimension, Cutter Caliper, & Extended CAD Topology Migration

**Wave:** 4 *(Parallel with `p54-m6` and `p54-m7` in a strictly disjoint worktree inside `crates/chip-bdd/src/steps/`)*
**Branch / Worktree:** `phase-54-m8` / `../ChipCutter-wt-p54-m8`

---

## 1. Goal

Migrate all **`24` Tool-B4 sketch dimension handlers**, all **`15` Tool-B5 cutter/holder profile caliper handlers**, all **`11` Tool-B6 extended CAD surface topology handlers**, and the two shared-file Tool-B3 checks (`p50_ssot_parity.rs` and `step_topology_p45/surfaces.rs`) onto `BddDriver::query_*`, bringing internal-peeking geometric/simulation BDD `Then` handlers across the entire repository to **`0`**, and untag the final **`3` incoming `.feature` files** (`25` expanded scenarios) across all 4 drivers.

---

## 2. Scope & Strict Disjoint Ownership

- **Owned Rust Step Modules (Disjoint from `p54-m6` and `p54-m7`; sole Wave 4 owner of `p50_ssot_parity.rs` & `step_topology_p45/surfaces.rs`):**
  - **Tool-B4 Sketch Dimension & Entity Handlers (`24` handlers):**
    - `crates/chip-bdd/src/steps/sketches.rs` (`7` handlers — typography, DXF/SVG, pure-2D parametric, face-anchored 3D plane)
    - `crates/chip-bdd/src/steps/sketches_p44.rs` (`6` handlers — primitives & vectors)
    - `crates/chip-bdd/src/steps/sketches_hershey_snap_p45.rs` (`4` handlers — Hershey single-line fonts & snapping)
    - `crates/chip-bdd/src/steps/sketches_p46.rs` (`5` handlers — drawing group scaling & transforms)
  - **Tool-B5 Cutter, Taper & Holder Profile Caliper Handlers (`15` handlers):**
    - `crates/chip-bdd/src/steps/p49_tapered_cutters.rs` (`7` handlers)
    - `crates/chip-bdd/src/steps/gui/p50_ssot_ui.rs` (`2` handlers)
    - `crates/chip-bdd/src/steps/gui/p49_tapered_ui.rs` (`2` handlers)
    - `crates/chip-bdd/src/steps/p50_ssot_parity.rs` *(sole owner: Tool B5 cutter parity + Tool B3 workholding clearance handler at line `2324`)*
    - `crates/chip-bdd/src/steps/cam_3d/remediation_r1_p45/undercut_deburr_tools.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/cam_2d/tools_and_fusion.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/project_p44.rs` (`1` handler)
  - **Tool-B6 Extended CAD Entity & Surface Topology Handlers (`11` handlers):**
    - `crates/chip-bdd/src/steps/cad/step_surfaces_extra_p45.rs` (`3` handlers)
    - `crates/chip-bdd/src/steps/cad/step_topology_p45/{measure_reload.rs,picking_expand.rs,surfaces.rs}` *(sole owner of `surfaces.rs`: Tool B6 topology handlers + Tool B3 multi-body handler at line `484`)*
    - `crates/chip-bdd/src/steps/cad/mesh_edge_cases_p45.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/cad/mesh_formats_p44.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/cad/import.rs` (`1` handler)
  - `crates/chip-bdd/src/steps/p54_sketch_tool_cad.rs` *(NEW — bindings for the 3 incoming `.feature` files below, including `SetOperationBottomHeightWcs` + standalone Undo)*

- **Migration Requirements:**
  - Replace every internal `SketchLayer::entities` / `extract_sketch_regions` peek with `world.driver.query_sketch_inspection(...)`.
  - Replace every direct `CutterGeometry::radius_at_z` / `AnalyticCutterEnvelope` / holder step table peek with `world.driver.query_tool_profile(...)`.
  - Replace every direct `world.cad_doc.faces` normal/area/inner-loop/periodic-seam/expansion peek with `world.driver.query_cad_inspection(...)` (`include_topology: true`) and `world.driver.query_cad_measure(...)`.
  - Wire `SetOperationBottomHeightWcs` via `world.driver.apply_measured_operation_bottom_height(...)` (standalone Undo scenario active on GUI & InProcess, `NotApplicableToDriver` on stateless CLI / standalone MCP — honest surface applicability per `behavior/RULES.md`).
  - Preserve exact step semantic stability, log observed metrics to `world.value_log`, and keep every `.rs` file strictly `<= 2,500` LOC.

- **Incoming `.feature` Files Untagged (`25` Expanded Scenarios -> `0` `@ignore` Remaining in Repo!):**
  - [`behavior/sketches/sketch_dimension_and_entity_inspector.feature`](../../behavior/sketches/sketch_dimension_and_entity_inspector.feature) (`6` blocks / `6` expanded scenarios).
  - [`behavior/cam/cutter_and_holder_profile_caliper.feature`](../../behavior/cam/cutter_and_holder_profile_caliper.feature) (`4` blocks / `8` expanded scenarios).
  - [`behavior/cad/extended_cad_topology_and_entity_measure.feature`](../../behavior/cad/extended_cad_topology_and_entity_measure.feature) (`7` blocks / `11` expanded scenarios).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --filter "sketch_dimension_and_entity_inspector|cutter_and_holder_profile_caliper|extended_cad_topology_and_entity_measure|tapered_cutter|step_surfaces_picking_and_topology|drawing_group_scaling|cam_typography|hershey_fonts" --fail-on-unsupported
```
