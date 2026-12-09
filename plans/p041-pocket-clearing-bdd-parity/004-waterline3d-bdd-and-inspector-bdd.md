# Milestone p41-m4 Implementation Plan — 3D Waterline & Inspector Visibility Parity BDD Coverage

## Goal

Wire, verify, and untag the final **`6` incoming `@ignore` scenarios**—all `5` scenarios in `behavior/cam/waterline_3d_machining.feature` (adaptive cusp-limited stepdowns + flat detection, uniform `even_stepdowns` enabled vs. disabled, slope-angle filtering + empty-band error, `ByLevel` vs. `ByDepthRegion` ordering + `Climb` vs. `Conventional` cut direction, and machining boundary + stock-to-leave + contour-following ramping) plus the `1` `@gui` scenario in `behavior/gui/pocket_inspector_parity.feature`—driving ChipCutter's `@ignore` count back to **zero** (`222` Active scenarios across `79` `.feature` files) at `100%` three-driver parity with full Rule 4 negative assertion coverage.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-41-m4` / `../ChipCutter-wt-p41-m4`
- **Feature Files Untagged (`6` scenarios → Active):**
  - `behavior/cam/waterline_3d_machining.feature` (`5` scenarios untagged)
  - `behavior/gui/pocket_inspector_parity.feature` (`1` `@gui` scenario untagged)
- **Crates & Files (`crates/chip-bdd`):**
  - `crates/chip-bdd/src/context.rs` & `crates/chip-bdd/src/builders/model_archetypes.rs` — add `ModelArchetype::DualBossPlate` (`dual-boss-plate`, deterministic `GenCtx`-sized plate with two spatially separated vertical/tapered bosses so `ByLevel` vs. `ByDepthRegion` ordering and `Climb` vs. `Conventional` loop winding are cleanly distinguishable); reuse `stepped-sloped-dome` (`p41-m3`) and `circular-dome` (existing).
  - `crates/chip-bdd/src/steps/params/contextual.rs` — add strictly `kebab-case` variants to `ModelArchetype` (`dual-boss-plate`) and `OpPassModifier` (`uniform-stepdown-no-flats-waterline`, `adaptive-cusp-and-detect-flats-waterline`, `uniform-even-stepdown-waterline`, `uniform-uneven-stepdown-waterline`, `steep-walls-only-waterline`, `excluded-slope-band-waterline`, `by-level-climb-waterline`, `by-depth-region-conventional-waterline`, `waterline-ramped-with-stock-allowance`).
  - `crates/chip-bdd/src/steps/contextual/passes_3d.rs` — configure every new `Waterline3D` pass modifier on the active `WorldCursor` operation.
  - `crates/chip-bdd/src/steps/cam_3d/waterline_machining.rs` *(NEW)* — implement reusable `Then` assertions and pure `pub fn verify_*` verification functions for all 5 `waterline_3d_machining.feature` scenarios, plus wire `excluded-slope-band-waterline` into the canonical `Then toolpath generation fails with an actionable error` path.
  - `crates/chip-bdd/src/steps/gui/inspector_parity.rs` *(NEW)* — implement headless `egui` (`ChipCutterApp` / `show_passes_tab` + `show_linking_tab` + `depth_stock_card_visibility` + `linking_tab_visibility`) setup, `When`, and `Then` verification steps for `behavior/gui/pocket_inspector_parity.feature`, inspecting actual rendered widget text/visibility across frames (zero layout drift, zero tofu glyphs).
  - `crates/chip-bdd/src/steps/cam_3d/mod.rs` & `crates/chip-bdd/src/steps/gui/mod.rs` — register the new step modules and add Rule 4 negative unit tests for every new `verify_*` function.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - Zero edits to pre-existing `.feature` files (Rule 5).
  - Zero remaining `@ignore` scenarios (`0` `@ignore`, `0` `@disabled`).
  - Zero unused step bindings, zero unused `StepParam` variants, zero non-`kebab-case` variants, zero ambiguous adjacent contextual ops.
  - `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`; `0` `Not Yet Supported`).

---

## Proposed Changes

### 1. `DualBossPlate` Archetype & `Waterline3D` Contextual Modifiers
- **`dual-boss-plate` (`model_archetypes.rs`):** Generate a flat plate supporting two clearly separated cylindrical/rectangular bosses (separated along X by more than `2 * cluster_radius`) with `GenCtx`-varied heights and radii, storing both boss centroids and heights in `ModelFeatures`.
- **`Waterline3D` Modifiers (`passes_3d.rs`):**
  - `uniform-stepdown-no-flats-waterline` (`adaptive_stepdown = false`, `detect_flats = false`) vs. `adaptive-cusp-and-detect-flats-waterline` (`adaptive_stepdown = true`, tight `max_cusp_height`, `min_stepdown < max_stepdown`, `detect_flats = true`).
  - `uniform-even-stepdown-waterline` (`adaptive_stepdown = false`, `detect_flats = false`, `even_stepdowns = true`, non-divisible `max_stepdown`) vs. `uniform-uneven-stepdown-waterline` (`adaptive_stepdown = false`, `detect_flats = false`, `even_stepdowns = false`, same `max_stepdown`).
  - `steep-walls-only-waterline` (steep slope band excluding the shallow dome crown and flat shelf) vs. `excluded-slope-band-waterline` (band excluding all mesh face slopes, triggering `EmptyToolpath`).
  - `by-level-climb-waterline` (`WaterlineOrderMode::ByLevel`, `climb_milling = true`) vs. `by-depth-region-conventional-waterline` (`WaterlineOrderMode::ByDepthRegion`, `climb_milling = false`).
  - `waterline-ramped-with-stock-allowance` (positive `stock_to_leave_radial`, positive `stock_to_leave_axial`, contour-following `ramp_angle_deg`, paired with `model-silhouette` + `tool-inside`).

### 2. `Waterline3D` `Then` Verifiers (`waterline_machining.rs`)
- **Adaptive Cusp & Flat Detection:** Verify adaptive waterline emits strictly more Z levels than uniform non-flat waterline, refines spacing on the shallow upper slope strictly below `max_stepdown`, and places an exact Z level on the detected flat plateau height (`<= 0.05 mm`).
- **Even vs. Uneven Uniform Stepdowns:** Extract sorted distinct cutting Z levels (`z_levels`) for each op:
  - `even_stepdowns = true`: verify all consecutive Z gaps `|z[i] - z[i+1]|` are equal within `1e-3 mm` (`<= max_stepdown`).
  - `even_stepdowns = false`: verify every upper step equals `max_stepdown` within `1e-3 mm` while the final step to `z_bottom` is strictly smaller than `max_stepdown` (remainder level).
- **Slope Filtering & Empty-Band Error:** Verify `steep-walls-only-waterline` omits shallow crown/flat regions while cutting steep vertical/near-vertical walls, and `excluded-slope-band-waterline` fails with an actionable error.
- **Ordering (`ByLevel` vs. `ByDepthRegion`) & Cut Orientation (`Climb` vs. `Conventional`):**
  - Verify `ByLevel` switches between boss A and boss B repeatedly at each descending Z band (`Z` sequence is monotonically non-increasing globally), whereas `ByDepthRegion` completes boss A's full descending Z stack before transitioning up to boss B's top Z level.
  - Compute signed XY winding area of closed external boss loops: verify `Climb` winds CW (`signed_area < 0`) and `Conventional` winds CCW (`signed_area > 0`).
- **Boundary, Stock Allowance, & Contour-Following Ramping:** Verify cutting passes remain inside the model silhouette (`tool-inside`), stay radially and axially offset from the nominal dome surface by at least the generated allowances (`stock_to_leave_radial`, `stock_to_leave_axial`), and include smooth descending ramp segments (`dz < 0` with non-zero XY travel along the contour) rather than raw vertical plunges.

### 3. Headless GUI Inspector Parity Verification (`inspector_parity.rs`)
- Instantiate a headless `ChipCutterApp` workspace with a `Waterline3D` operation and a `Pocket2D` operation.
- Pump headless `egui` frames inspecting the rendered Passes tab for `Waterline3D` in both `adaptive_stepdown = true` and `adaptive_stepdown = false` states, verifying both programmatic visibility (`depth_stock_card_visibility`) and actual rendered UI text:
  - `"Maximum Stepdown"` is rendered in both modes.
  - `"Even Stepdowns"` is rendered when `adaptive_stepdown == false` and absent when `adaptive_stepdown == true`.
  - `"Multiple Depths"` is never rendered for `Waterline3D`.
- Pump headless `egui` frames inspecting the rendered Linking tab for `Pocket2D` with `finish_wall_pass = true` and `finish_wall_pass = false`, verifying both `linking_tab_visibility` and actual rendered UI text:
  - `"Finish Wall Lead-In / Lead-Out & Seam"` (plus `"Tangent Lead-In"`, `"Lead-Out"`, `"Seam Overlap"`) is rendered iff `finish_wall_pass == true` and completely hidden when `finish_wall_pass == false`.

### 4. Rule 4 Negative Assertion Unit Tests
- Add negative unit tests for every `verify_*` function in `waterline_machining.rs` and `inspector_parity.rs` confirming defective Z spacing, wrong ordering/winding, missing ramps, or misconfigured inspector visibility states fail cleanly with `StepError::Assertion`.

---

## BDD Scenarios Planned

- **Untag `6` incoming `@ignore` scenarios → Active:**
  1. `behavior/cam/waterline_3d_machining.feature` — all `5` scenarios untagged (`@ignore` removed).
  2. `behavior/gui/pocket_inspector_parity.feature` — `1` `@gui` scenario untagged (`@ignore` removed, `@gui` preserved).
- **Zero `@ignore` scenarios remain (`222` Active scenarios across `79` `.feature` files).**

---

## Verification Plan

1. **Meta-Audits & Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **Full 3-Driver Parity & Zero-`@ignore` Check:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
3. **Step-Stats Parity & Lint Gate:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
