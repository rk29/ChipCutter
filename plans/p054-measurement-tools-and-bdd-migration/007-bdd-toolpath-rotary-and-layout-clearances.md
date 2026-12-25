[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m7 — BDD Toolpath Rotary & Setup Layout Clearance Migration

**Wave:** 4 *(Parallel with `p54-m6` and `p54-m8` in a strictly disjoint worktree inside `crates/chip-bdd/src/steps/`)*
**Branch / Worktree:** `phase-54-m7` / `../ChipCutter-wt-p54-m7`

---

## 1. Goal

Migrate all ~**`54` Tool-B2 rotary toolpath `Then` handlers** onto `world.driver.query_toolpath_inspection(...)` and all **`17` Tool-B3 setup layout/fixture/pattern/nesting/multi-body clearance handlers** onto `world.driver.query_setup_clearances(...)`, keeping every existing `.feature` file untouched and wiring + untagging [`behavior/setups/setup_layout_clearance_measurement.feature`](../../behavior/setups/setup_layout_clearance_measurement.feature) (`6` expanded scenarios) across all 4 drivers.

---

## 2. Scope & Strict Disjoint Ownership

- **Owned Rust Step Modules (Disjoint from `p54-m6` and `p54-m8`):**
  - **Tool-B2 Rotary Handlers (~`54` handlers):**
    - `crates/chip-bdd/src/steps/cam_rotary/{open_pocket_stubs.rs,rotary_core.rs,rotary_hardening.rs,rotary_quality.rs,verify.rs}`
    - `crates/chip-bdd/src/steps/cam_3d/rotary.rs`
    - `crates/chip-bdd/src/steps/cam_3d/remediation_r1_p45/rotary_stock_compose.rs`
    - `crates/chip-bdd/src/steps/keepout_reach/keepout_rotary.rs`
  - **Tool-B3 Setup Layout Clearance Handlers (`17` handlers — note `p50_ssot_parity.rs` and `step_topology_p45/surfaces.rs` are exclusively owned by `p54-m8`!):**
    - `crates/chip-bdd/src/steps/cad/multi_body_step.rs` (`3` handlers)
    - `crates/chip-bdd/src/steps/setups/expanded_workholding.rs` (`3` handlers)
    - `crates/chip-bdd/src/steps/setups/p46_multimodel.rs` (`3` handlers)
    - `crates/chip-bdd/src/steps/setups/p47_nesting_patterns.rs` (`3` handlers — rectangular/polar patterns + nested sheet clearances)
    - `crates/chip-bdd/src/steps/fixture_plate.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/orientation_workholding.rs` (`1` handler)
    - `crates/chip-bdd/src/steps/setups/wizards.rs` (`1` handler)
  - `crates/chip-bdd/src/steps/p54_layout_clearances.rs` *(NEW — bindings for the incoming Tool B3 `.feature` file)*

- **Migration Requirements:**
  - Replace all direct rotary `tp.segments_wcs` / `rotary_angle_deg` / chuck-envelope checks with `world.driver.query_toolpath_inspection(...)` verifying rotary angular span, indexed angles, off-axis `(Y, Z, A)` trajectory envelope, axial `U` bounds, and `min_chuck_clearance_mm`.
  - Replace all direct `setup.part_placements` / `fixture` geometry / `posed_aabb` / dowel-symmetry / V-block seating calculations in the owned setup files with `world.driver.query_setup_clearances(...)` reading `SetupClearanceReport`:
    - Part-to-part / rectangular & polar pattern / nested sheet min XY/X/Y/Z gap matrix, polar angular spacing & radius, Z grounding offset, and minimum stock border margin.
    - Vise jaw engagement height & base clearance, parallels open through-cut channel width & elevation, V-block tangent seating height, clamp opposing-side span, 1-2-3 block spacing, flip-jig dowel symmetry & part clearance, and per-body / per-instance WCS pose deltas.
  - Preserve exact step semantic stability (`behavior/RULES.md`), log key observed metrics to `world.value_log`, and keep every `.rs` file strictly `<= 2,500` LOC.

- **Incoming `.feature` File Untagged (`6` Expanded Scenarios):**
  - [`behavior/setups/setup_layout_clearance_measurement.feature`](../../behavior/setups/setup_layout_clearance_measurement.feature) (`6` blocks / `6` expanded scenarios) -> Active across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --filter "setup_layout_clearance_measurement|rotary_4axis|rotary_box_stock|rotary_open_pocket|expanded_workholding|multi_model_arrangement|patterned_model_instancing|sheet_nesting_and_shared_tabs|multi_body_step_parts" --fail-on-unsupported
```
