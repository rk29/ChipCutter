# Milestone p41-m2 Implementation Plan — 2D Pocket, 2D Adaptive, & Indexed `3+1` Open-Pocket BDD Coverage

## Goal

Wire, verify, and untag all **`9` incoming `@ignore` scenarios** covering `Pocket2D`, `2D Adaptive`, the `v0.40.1` 3D U-channel open-pocket breakout fix, and the `v0.40.1` indexed `3+1` rotary open-pocket holding-stub preservation fix (`behavior/cam/pocket_2d_strategies.feature` and `behavior/cam/rotary_open_pocket_holding_stubs.feature`), complete with `GenCtx`-driven procedural models, strictly `kebab-case` `StepParam` variants, Rule 4 negative assertion unit tests, and `100%` passing three-driver parity (`InProcess`, `CLI`, `GUI`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-41-m2` / `../ChipCutter-wt-p41-m2`
- **Feature Files Untagged (`9` scenarios → Active):**
  - `behavior/cam/pocket_2d_strategies.feature` (`8` scenarios untagged)
  - `behavior/cam/rotary_open_pocket_holding_stubs.feature` (`1` scenario untagged)
- **Crates & Files (`crates/chip-bdd`):**
  - `crates/chip-bdd/src/context.rs` & `crates/chip-bdd/src/builders/model_archetypes.rs` — add `ModelArchetype::UChannelBracket` (`u-channel-bracket`, exact STEP B-Rep U-channel bracket with planar pocket floor open on two opposite sides and raised side walls) and `ModelArchetype::StubbedRotaryFlatBar` (`stubbed-rotary-flat-bar`, exact STEP B-Rep rectangular rotary bar with a central planar open flat recessed between two unmachined axial holding stubs); store exact generated feature dimensions (`channel_floor_z_mm`, `channel_span_xy`, `stub_axial_bounds`, etc.) in `ModelFeatures`.
  - `crates/chip-bdd/src/steps/params/contextual.rs` — add strictly `kebab-case` variants to `ModelArchetype`, `FixturePreset` (`rotary-chuck-and-tailstock`), `OpPassModifier` (`open-channel-contour-parallel`, `open-channel-zig-zag`, `open-channel-adaptive`, `zig-zag-axis-aligned-pocket`, `zig-zag-angled-pocket`, `pocket-with-wall-finish-leads-and-allowance`, `pocket-without-wall-finish`, `even-stepdown-minimum-retract-pocket`, `uneven-stepdown-full-clearance-pocket`, `analytical-previous-tool-rest-pocket`, `adaptive-climb-with-chip-thinning`, `adaptive-conventional-without-chip-thinning`, `adaptive-both-ways-with-micro-lift`, `empty-selection-pocket`, `oversized-stepover-pocket`, `indexed-open-flat-preserving-stubs`), and new cohesive `StepParam` enum `CavityEntryMode` (`linear-ramp`, `direct-plunge`, `pre-drilled`, `narrow-slot-helical-fallback`).
  - `crates/chip-bdd/src/steps/contextual/setup_and_ops.rs` & `crates/chip-bdd/src/steps/contextual/passes_2d.rs` & `crates/chip-bdd/src/steps/contextual/passes_rotary.rs` — register `a {op:CamOpKind} operation with {entry:CavityEntryMode} cavity entry` and wire every new `OpPassModifier` and `rotary-chuck-and-tailstock` fixture cleanly through `WorldCursor` and `OpTag` / `OpContextParams`.
  - `crates/chip-bdd/src/steps/cam_2d/pocket_strategies.rs` *(NEW)* — implement reusable `Then` assertion helpers and pure verification functions (`pub fn verify_*`) for all 8 `pocket_2d_strategies.feature` scenarios (open-channel free-air entry & zero rim walls, zig-zag pass angle orientation & perimeter cleanup, wall-finish tangent leads + seam overlap + stock-to-leave vs. rough-only, all 4 cavity entry modes + narrow-slot warning, even vs. uneven stepdowns + retract heights, analytical `FromPreviousTool` 2D rest corner isolation, 2D Adaptive cut direction + chip-thinning feed boost + micro-lift stay-down clearance, and multi-op invalid selection/stepover error diagnostics).
  - `crates/chip-bdd/src/steps/cam_rotary/` — implement `Then` assertions and pure verification functions for `rotary_open_pocket_holding_stubs.feature` (cross-axis corner breakout, axial span + overhang containment, chuck & tailstock guard clearance, and simulated rotary stock holding-stub preservation).
  - `crates/chip-bdd/src/steps/cam_2d/tests.rs` (or `crates/chip-bdd/src/param_negative_tests.rs`) — add Rule 4 negative unit tests proving every new `verify_*` assertion fails deterministically on defective toolpaths or stock.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - Zero edits to pre-existing `.feature` files (Rule 5).
  - Every `crates/chip-bdd/` `.rs` file stays well below the `2,500` LOC ceiling.
  - Zero unused step bindings, zero unused `StepParam` enum variants, zero non-`kebab-case` variants, zero ambiguous adjacent contextual ops.

---

## Proposed Changes

### 1. Procedural STEP Archetypes (`model_archetypes.rs`, `context.rs`)
- **`u-channel-bracket`:** Generate a deterministic `GenCtx`-sized STEP B-Rep U-channel bracket (base floor + two parallel raised vertical walls along one axis, open on both opposite ends) inside rectangular raw stock with positive XY side margins so `classify_planar_face_loops` classifies the two open channel ends automatically without manual sketch overrides.
- **`stubbed-rotary-flat-bar`:** Generate a deterministic `GenCtx`-sized STEP B-Rep rectangular bar aligned with the rotary axis featuring a central flat milled pocket recessed below the bar top, flanked by two unmachined axial holding stubs on the `-U` (chuck) and `+U` (tailstock) ends, paired with a `rotary-chuck-and-tailstock` fixture configuring both chuck and tailstock axial keep-out planes.

### 2. Contextual Builders & `Then` Verification (`pocket_strategies.rs`, `cam_rotary/`)
- **Open-Channel 3-Strategy Comparison:** Verify `ContourParallel`, `ZigZag`, and `Adaptive` all begin cutting from free air outside raw stock XY extents, extend cleanly past both open stock ends by at least `tool_r`, and leave zero unmachined rim walls in simulated stock along the open ends and channel floor.
- **Zig-Zag Angle & Perimeter:** Verify linear roughing vectors match axis-aligned (`0°`) vs. generated oblique pass angle (`GenCtx`) within angular tolerance and emit perimeter cleanup passes.
- **Finish-Wall Tangent Leads, Seam Overlap, & Stock-to-Leave:** Verify `pocket-with-wall-finish-leads-and-allowance` emits `MotionRole::FinishCut` segments preceded by tangent `LeadIn` arc/linear moves, closed-loop `seam_overlap` extension, and `LeadOut` exit while preserving radial and axial stock allowances (`stock_to_leave_radial`, `stock_to_leave_axial`); verify `pocket-without-wall-finish` emits zero `FinishCut` passes.
- **Cavity Entry Modes:** Verify `LinearRamp` (sloped linear ramp), `Plunge` (direct vertical plunge at `plunge_feed`), `PreDrilled` (plunge centered at the generated pilot hole XY), and narrow-slot `HelicalRamp` automatic fallback to linear ramp accompanied by a non-empty diagnostic warning (`toolpath generation emits a diagnostic warning`).
- **Multi-Depth Stepdowns & Retract Policies:** Verify `even_stepdowns = true` divides total cut depth into equal Z increments while `MinimumRetract` links at retract height (`retract_z < clearance_z`), whereas `even_stepdowns = false` steps by `max_stepdown` with a strictly smaller final remainder Z step while `FullClearance` retracts all the way to `clearance_z` between disconnected pocket regions.
- **Analytical `FromPreviousTool` 2D Rest:** Verify a single standalone `Pocket2D` configured with `RestMachiningMode::FromPreviousTool` (no upstream operation) skips the wide pocket interior and emits cutting passes confined to tight corners unreachable by `prev_tool_diameter`.
- **2D Adaptive Options:** Verify `Climb` vs. `Conventional` loop winding, higher feedrate on light-engagement straight cuts when `auto_chip_thinning = true` vs. nominal feed when `false`, and `BothWays` with `micro_lift_z > 0` lifting linking passes cleanly above the cut plane.
- **Error Paths (`EmptySelection` & Oversized Stepover):** Verify both operations in `When I attempt to generate toolpaths for the setup` fail with actionable `EmptySelection` and invalid-stepover diagnostics respectively.
- **Indexed `3+1` Holding Stubs:** Verify cross-axis bar corner breakout exceeds raw bar cross-width, axial cutting coordinates remain within feature axial span plus overhang, zero moves violate chuck or tailstock axial keep-out planes, and simulated rotary stock retains full material height on both axial holding stubs with zero collisions.

### 3. Rule 4 Negative Assertion Unit Tests
- Add unit tests in `crates/chip-bdd/src/steps/cam_2d/tests.rs` (and rotary tests) feeding synthetic defective `GeneratedToolpath` / stock samples into every new `verify_*` function and asserting `Err(StepError::Assertion(_))`.

---

## BDD Scenarios Planned

- **Untag `9` incoming `@ignore` scenarios → Active:**
  1. `behavior/cam/pocket_2d_strategies.feature` — all `8` scenarios untagged (`@ignore` removed).
  2. `behavior/cam/rotary_open_pocket_holding_stubs.feature` — `1` scenario untagged (`@ignore` removed).
- Remaining `@ignore` after `p41-m2`: `11` (`adaptive_3d_roughing.feature` + `waterline_3d_machining.feature` + `pocket_inspector_parity.feature`).

---

## Verification Plan

1. **Meta-Audits & Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib` (verify all Rule 4 negative assertion tests pass)
   - `cargo test --locked -p chip-bdd --test behavior_scenarios` (confirm all 4 meta-audits pass with `0` unused bindings and `0` unused enum variants)
2. **3-Driver Parity for All Active Scenarios:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
3. **Step-Stats Parity & Lint Gate:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
