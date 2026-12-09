# Milestone p41-m3 Implementation Plan — 3D Adaptive Roughing & Rest Machining BDD Coverage

## Goal

Wire, verify, and untag all **`5` incoming `@ignore` scenarios** in `behavior/cam/adaptive_3d_roughing.feature`—covering fine step-ups and flat-plateau detection, enclosed 3D cavity helical ramp entry and `FullClearance` retracts, same-setup `FromPrecedingOperations` rest roughing, analytical `FromPreviousTool` 3D rest roughing (shipped in `p41-m1`), and pure-2D `EmptyCadDocument` error reporting—complete with `GenCtx`-driven procedural 3D archetypes, Rule 4 negative assertion unit tests, and `100%` three-driver parity (`InProcess`, `CLI`, `GUI`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-41-m3` / `../ChipCutter-wt-p41-m3`
- **Feature File Untagged (`5` scenarios → Active):**
  - `behavior/cam/adaptive_3d_roughing.feature` (`5` scenarios untagged)
- **Crates & Files (`crates/chip-bdd`):**
  - `crates/chip-bdd/src/context.rs` & `crates/chip-bdd/src/builders/model_archetypes.rs` — add `ModelArchetype::SteppedSlopedDome` (`stepped-sloped-dome`, sloped dome/frustum with a prominent horizontal intermediate shelf/plateau at a `GenCtx`-generated Z height so fine step-ups and `detect_flats` are cleanly measurable) and `ModelArchetype::ClosedCavityMold` (`closed-cavity-mold`, enclosed 3D rectangular mold cavity with filleted internal corners whose corner radius is smaller than the larger reference cutter radius yet reachable by `smaller-flat-endmill`, plus an internal divider/island creating multi-region retracts); record exact generated geometry anchors in `ModelFeatures`.
  - `crates/chip-bdd/src/steps/params/contextual.rs` — add strictly `kebab-case` variants to `ModelArchetype` (`stepped-sloped-dome`, `closed-cavity-mold`) and `OpPassModifier` (`coarse-only-no-flats-adaptive-3d`, `fine-stepup-and-detect-flats-adaptive-3d`, `enclosed-cavity-helical-full-clearance`, `full-clearing-adaptive-3d`, `analytical-previous-tool-rest-adaptive-3d`).
  - `crates/chip-bdd/src/steps/contextual/passes_3d.rs` — configure the 5 new `Adaptive3D` pass modifiers cleanly on the active `WorldCursor` operation (reusing existing `radial-stock-to-leave` and `rest-machining-from-previous` for same-setup `FromPrecedingOperations` rest roughing).
  - `crates/chip-bdd/src/steps/cam_3d/adaptive_roughing.rs` *(NEW)* — register and implement the `Then` assertion helpers and pure `pub fn verify_*` functions for all 5 `adaptive_3d_roughing.feature` scenarios, plus hook pure-2D `EmptyCadDocument` error verification into the canonical `Then toolpath generation fails with an actionable error` path.
  - `crates/chip-bdd/src/steps/cam_3d/mod.rs` — wire `adaptive_roughing::register(reg)` and add Rule 4 negative unit tests for every new `verify_*` function.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - Zero edits to pre-existing `.feature` files (Rule 5).
  - Zero unused step bindings, zero unused `StepParam` enum variants, zero non-`kebab-case` variants, zero ambiguous adjacent contextual ops.
  - All 5 scenarios pass cleanly under `InProcess`, `CLI`, and `GUI` (`0` `Not Yet Supported`).

---

## Proposed Changes

### 1. Procedural 3D Archetypes (`model_archetypes.rs`, `context.rs`)
- **`stepped-sloped-dome`:** Deterministic `GenCtx`-parameterized 3D mesh featuring a broad lower base, a prominent horizontal intermediate flat shelf (area well above `flat_area_min_mm2`) at a non-multiple Z height between coarse stepdowns, and a sloped upper frustum/dome—allowing direct quantitative verification of both `fine_stepdown` terrace step-up levels and `detect_flats` exact plateau landing Z heights (and reusable in `p41-m4` for `Waterline3D`!).
- **`closed-cavity-mold`:** Deterministic `GenCtx`-parameterized enclosed 3D mold block whose top perimeter rim encloses two recessed cavity lobes (or a recessed cavity with sharp/tight internal corners) inside `exact-model-box` stock, ensuring:
  - No open-air exterior entry exists at cut Z levels (forcing closed-cavity `HelicalRamp` entry and `FullClearance` retracts between lobes).
  - A larger reference cutter diameter (`prev_tool_diameter`) leaves substantial uncut corner pockets while `smaller-flat-endmill` reaches them cleanly under analytical `FromPreviousTool` rest roughing.

### 2. Contextual Modifiers & `Then` Assertions (`passes_3d.rs`, `adaptive_roughing.rs`)
- **Fine Step-Ups & Flat Detection:** Compare distinct cutting Z levels between `coarse-only-no-flats-adaptive-3d` (`fine_stepdown = 0`, `detect_flats = false`) and `fine-stepup-and-detect-flats-adaptive-3d` (`fine_stepdown > 0`, `detect_flats = true`): verify strictly more intermediate terrace Z levels in `(z_bottom, z_top)` and an exact Z level landing on `flat_shelf_z_mm + axial_stock` within tolerance (`<= 0.05 mm`).
- **Enclosed 3D Cavity Helical Entry & Full-Clearance Retracts:** Verify helical XY arc entry descends inside the cavity walls (zero entry moves outside the cavity rim) and inter-region rapid transitions retract to `clearance_z_wcs` (strictly above `retract_z_wcs`).
- **Same-Setup `FromPrecedingOperations` Rest Roughing:** Verify the downstream smaller `Adaptive3D` operation emits non-empty cutting passes with strictly shorter total cutting length than full clearing, focused on the leftover radial allowance / tight zones left by the upstream larger `Adaptive3D` rougher, with zero crashes or gouges.
- **Analytical `FromPreviousTool` 3D Rest Roughing:** Contrast `full-clearing-adaptive-3d` against `analytical-previous-tool-rest-adaptive-3d` (no upstream operation dependency): verify the analytical rest rougher emits non-empty cutting moves confined to tight cavity corners, skips the wide cavity center, and cuts strictly less total XY path length than full clearing with zero crashes or gouges.
- **Pure-2D `EmptyCadDocument` Error Path:** Verify `When I attempt to generate toolpaths for the setup` on a `pure-2d` setup containing an `Adaptive3D` operation fails deterministically with an actionable `EmptyCadDocument` error diagnostic across `InProcess`, `CLI`, and `GUI`.

### 3. Rule 4 Negative Assertion Unit Tests
- Add negative unit tests for every new `verify_*` function in `crates/chip-bdd/src/steps/cam_3d/adaptive_roughing.rs` proving each rejects defective inputs (missing fine levels, missing flat plateau hit, non-helical plunge entry, low minimum retract instead of full clearance, rest path cutting cavity center or equal length to full clearing).

---

## BDD Scenarios Planned

- **Untag `5` incoming `@ignore` scenarios → Active:**
  1. `behavior/cam/adaptive_3d_roughing.feature` — all `5` scenarios untagged (`@ignore` removed).
- Remaining `@ignore` after `p41-m3`: `6` (`waterline_3d_machining.feature` + `pocket_inspector_parity.feature`).

---

## Verification Plan

1. **Meta-Audits & Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **3-Driver Parity for All Active Scenarios:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
3. **Step-Stats Parity & Lint Gate:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
