[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 41 — Pocket & 3D Clearing Behavioral Completeness & Inspector Parity (Completed — p41-m1–p41-m5)

Closes every behavioral test gap and UI-versus-kernel discrepancy uncovered in the post-`v0.40.1` audit of ChipCutter's pocketing and 3D cavity-clearing strategies (`Pocket2D`, `2D Adaptive`, `Adaptive3D`, and `Waterline3D`). Ships three targeted CAM-kernel and operation-inspector parity fixes—analytical `FromPreviousTool` rest roughing in `Adaptive3D`, `even_stepdowns` honoring plus dedicated stepdown UI placement in `Waterline3D`, and region-validated tangent finish-wall leads plus conditional Linking-tab visibility in `Pocket2D`—and promotes **`20` new contextual `kebab-case` BDD scenarios** across five new `.feature` files (including full coverage of the `v0.40.1` 3D open-channel breakout and indexed `3+1` holding-stub preservation fixes) to `100%` passing three-driver parity (`InProcess`, `CLI`, `GUI`) with zero remaining `@ignore` scenarios.

---

## Scheduled Capabilities

1. **`Adaptive3D` Analytical `FromPreviousTool` Rest Roughing & Tooltip Alignment (`p41-m1`):** Implement per-Z-slice Minkowski rest subtraction in `crates/chip-cam/src/strategies/adaptive3d.rs` using a reference `PushCutterField` built from the larger reference cutter diameter and `prev_stock_to_leave` across both coarse roughing and fine step-up slices, respecting `rest_overlap` and `min_rest_thickness` so `FromPreviousTool` clears only tight corners/regions unreachable by the reference cutter instead of acting as a silent no-op; align the 3D Rest Machining `"Preceding"` mode tooltip in `passes_tab/mod.rs`.
2. **`Waterline3D` `even_stepdowns` Honoring & Inspector Stepdown Parity (`p41-m1`):** Honor `ctx.passes.even_stepdowns` inside `waterline3d.rs::build_base_z_levels` (keeping the default `even_stepdowns = true` path bit-identical while stepping by exact `max_stepdown` with a final remainder level when `false`), hide the dead `Multiple Depths` toggle on `Waterline3D` in `passes_tab/mod.rs::depth_stock_card_visibility`, and expose `Maximum Stepdown` (always) plus `Even Stepdowns` (when `!adaptive_stepdown`) directly inside `surface_3d::show_waterline3d_params`.
3. **`Pocket2D` Finish-Wall Tangent Leads / Seam Overlap & Conditional Linking Visibility (`p41-m1`):** Honor `op.linking.lead_in`, `lead_out` / `lead_out_same_as_in`, and `seam_overlap` on `Pocket2D` finish-wall passes in `pocket2d.rs` with strict region validation inside `fin_reg` and clearance against `combined_avoid` (falling back safely when a pocket is too tight for the requested lead radius), introduce `linking_tab_visibility(op)` in `linking_tab.rs` showing the Finish Wall Lead-In / Lead-Out / Seam card on `Pocket2D` iff `finish_wall_pass` is enabled, and audit golden G-code snapshots cleanly.
4. **Full Pocket, Indexed `3+1` Holding-Stub, `Adaptive3D`, `Waterline3D`, & Inspector BDD Completeness (`p41-m2`–`p41-m4`):** Wire, verify, and untag all **`20` incoming `@ignore` scenarios** across five new contextual `.feature` files (`pocket_2d_strategies.feature`, `rotary_open_pocket_holding_stubs.feature`, `adaptive_3d_roughing.feature`, `waterline_3d_machining.feature`, and `pocket_inspector_parity.feature`) with `GenCtx`-driven procedural archetypes, Rule 4 negative assertion unit tests, and `100%` `InProcess` / `CLI` / `GUI` parity.

---

## Architectural Invariants & Authoring Rules

- **Zero New External Crate Dependencies:** All kernel parity fixes (`chip-cam`), inspector layout/visibility changes (`chip-gui`), and contextual BDD builders/assertions (`chip-bdd`) use pure Rust and existing workspace crates (`0` `unsafe`, `0` `unwrap()`/`expect()` in library code outside `#[cfg(test)]`), keeping `cargo deny check` green across default and `flatpak-portal` feature sets.
- **UI-Agnostic Core Crates & Exact `f64` Geometry (`AGENTS.md` §2):** `chip-cam` never depends on `egui` or `wgpu`. All rest subtraction, stepdown slicing, and finish-wall lead geometry operates in canonical `f64` millimeters with named epsilon guards and zero `G0` rapid-into-stock crashes or target gouges verified via `chip-sim`.
- **Phase 40 Contextual BDD Hygiene (`behavior/RULES.md` Rules 1–7):**
  - All new `StepParam` variants strictly obey uniform lowercase ASCII `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`) and represent behavioral equivalence classes (zero hardcoded dimensions, counts, IDs, or names).
  - Every new `.feature` scenario uses `As a CNC Machinist` persona vocabulary (zero internal jargon such as `B-Rep`, `Tri-Dexel`, `heightmap`, or `BVH`), implicit project initialization on root contextual steps, explicit contrasting modifiers passing `no_ambiguous_adjacent_contextual_ops`, and stays within the `3–8` `Given`/`And` line ceiling.
  - Pre-existing `.feature` files remain completely untouched under Rule 5.
  - Every new `Then` assertion helper includes Rule 4 negative unit tests proving it fails deterministically on defective toolpaths, stock, or inspector visibility states.
- **No Unintended Golden Drift (`AGENTS.md` §3):** `Waterline3D` (`even_stepdowns = true` default) and `Adaptive3D` (`RestMachiningMode::Disabled` default) remain bit-identical on existing snapshots; `Pocket2D` finish-wall leads are audited explicitly against every golden snapshot in `crates/chip-cli/tests/golden/` during `p41-m1`.

---

## Quantitative Baseline & Verified Outcomes

| Metric | Phase 40 Baseline (`v0.40.1`) | Verified After `p41-m5` |
|---|---|---|
| Feature files / Active scenarios | `74` files / `202` Active (`0` `@ignore`) | **`79` files / `222` Active** (`+20` new scenarios, **`0` `@ignore`**, `0` `@disabled`) |
| 3-driver parity (`InProcess` / `CLI` / `GUI`) | `577/577`, `0` `Not Yet Supported` | **`636/636`** (`222` in-process + `193` cli + `221` gui; `1` `@gui`-only scenario runs on `InProcess`+`GUI` while `1` CLI-only scenario is `N/A` on `GUI`), **`0` NYS** (`CHIP_BDD_SEEDS=3`) |
| Step invocations / Template-aware reuse | `1,381` / `27.29%` (`116/425`, `3.25×`) | **`1,561` / `25.83%`** (`117/453`, **`3.45×`** ratio; `69` templates / `68` `StepParam` enums / `411` variants matching `934` invocations; exact-string `152/816` = `18.63%`, `1.91×`) |
| Unused bindings / unused `StepParam` variants | `0` / `0` | **`0` / `0`** |
| Non-`kebab-case` `StepParam` variants / ambiguous adjacent ops | `0` / `0` | **`0` / `0`** (mechanically enforced) |
| UI-vs-kernel dead controls on `Pocket2D`, `Adaptive3D`, `Waterline3D` | `3` known gaps | **`0`** (all 3 wired, unit-tested, & BDD-verified) |
| Rust↔Python step-stats parity (`--check-step-stats-parity`) | Exact match | **Exact match** |

---

### Milestone p41-m1 — Kernel & Operation Inspector Parity Fixes ([`001-kernel-ui-parity-fixes.md`](001-kernel-ui-parity-fixes.md))
- **`Adaptive3D` Analytical `FromPreviousTool` Rest Roughing (`adaptive3d.rs`, `passes_tab/mod.rs`):** Build a reference `PushCutterField` for `RestMachiningMode::FromPreviousTool` and subtract reference-reachable tool-center air per Z slice across coarse and fine step-up levels while honoring `rest_overlap` and `min_rest_thickness`; clarify the 3D `"Preceding"` tooltip in `passes_tab/mod.rs`.
- **`Waterline3D` `even_stepdowns` & Dedicated Stepdown UI (`waterline3d.rs`, `passes_tab/mod.rs`, `surface_3d.rs`):** Thread `ctx.passes.even_stepdowns` into `build_base_z_levels` (`true` default bit-identical), exclude `Waterline3D` from the shared `Multiple Depths` toggle in `depth_stock_card_visibility`, move `Maximum Stepdown` (always shown) and `Even Stepdowns` (shown when `!adaptive_stepdown`) into `show_waterline3d_params`, and update `depth_stock_card_visibility_hides_ignored_controls_per_operation_kind`.
- **`Pocket2D` Finish-Wall Tangent Leads / Seam Overlap & Conditional Linking Card (`pocket2d.rs`, `linking_tab.rs`):** Emit region-validated (`fin_reg` + `combined_avoid`) tangent `lead_in`, `lead_out` (with `lead_out_same_as_in`), and `seam_overlap` on `Pocket2D` finish-wall loops with safe tight-pocket fallback; add `linking_tab_visibility(op)` showing the Finish Wall Lead card on `Pocket2D` iff `finish_wall_pass` is enabled, add inspector unit tests, and complete a full golden G-code snapshot audit.

### Milestone p41-m2 — 2D Pocket, 2D Adaptive, & Indexed `3+1` Open-Pocket BDD Coverage ([`002-pocket2d-and-rotary-bdd.md`](002-pocket2d-and-rotary-bdd.md))
- **Wire & Untagged Scenarios (`9` scenarios):** Implement procedural archetypes (`u-channel-bracket`, `stubbed-rotary-flat-bar`), `CavityEntryMode` / `OpPassModifier` / `FixturePreset` contextual builders, and `Then` assertions to untag all `8` scenarios in `behavior/cam/pocket_2d_strategies.feature` plus the `1` scenario in `behavior/cam/rotary_open_pocket_holding_stubs.feature`.
- **Verification & Rule 4 Hygiene:** Add Rule 4 negative unit tests for every new `Then` assertion helper and confirm `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`) with zero regressions.

### Milestone p41-m3 — 3D Adaptive Roughing & Rest Machining BDD Coverage ([`003-adaptive3d-bdd-coverage.md`](003-adaptive3d-bdd-coverage.md))
- **Wire & Untagged Scenarios (`5` scenarios):** Implement procedural archetypes (`stepped-sloped-dome`, `closed-cavity-mold`), contextual `OpPassModifier` builders, and `Then` assertions to untag all `5` scenarios in `behavior/cam/adaptive_3d_roughing.feature` (fine step-ups + flat plateaus, enclosed 3D cavity helical ramp + `FullClearance`, same-setup `FromPrecedingOperations` rest roughing, analytical `FromPreviousTool` rest roughing, and pure-2D `EmptyCadDocument` error).
- **Verification & Rule 4 Hygiene:** Add Rule 4 negative unit tests for every new `Then` assertion helper and confirm `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`).

### Milestone p41-m4 — 3D Waterline & Inspector Visibility Parity BDD Coverage ([`004-waterline3d-bdd-and-inspector-bdd.md`](004-waterline3d-bdd-and-inspector-bdd.md))
- **Wire & Untagged Scenarios (`6` scenarios):** Implement the `dual-boss-plate` procedural archetype, contextual `Waterline3D` modifiers, headless GUI inspector inspection steps, and `Then` assertions to untag all `5` scenarios in `behavior/cam/waterline_3d_machining.feature` (adaptive cusp + flats, `even_stepdowns` enabled vs. disabled, slope-angle filtering + empty-band error, `ByLevel`/`ByDepthRegion` + `Climb`/`Conventional`, boundary + stock-to-leave + contour-following ramping) and the `1` `@gui` scenario in `behavior/gui/pocket_inspector_parity.feature`.
- **Verification & Rule 4 Hygiene:** Add Rule 4 negative unit tests for every new `Then` assertion helper (including headless inspector visibility checks) and confirm `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`).

### Milestone p41-m5 — Spec Sync, Multi-Seed Verification, & Phase 41 Release Gate ([`005-spec-sync-and-release-gate.md`](005-spec-sync-and-release-gate.md))
- **Specification & Roadmap Sync:** Synchronize `specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/12-behavior-testing.md`, `specs/10-roadmap.md`, and `plans/p041-pocket-clearing-bdd-parity/000-overview.md` with the shipped kernel/UI parity behavior and final verified Phase 41 BDD catalog metrics.
- **Full `AGENTS.md` §4 Release Gate:** Pass formatting, Clippy (default + `flatpak-portal`), `cargo deny check` (default + `flatpak-portal`), workspace tests, `12/12` Python tests, `--check-step-stats-parity`, `CHIP_BDD_SEEDS=3` 3-driver `--release` `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, and (on release) the mandated progression update & verification sequence.

---

## Phase Exit Criteria (Verified)

- [x] All three UI-vs-kernel parity fixes (`Adaptive3D` `FromPreviousTool` per-Z-slice Minkowski rest roughing + 3D `"Preceding"` tooltip + `chip-geom2d` `union_simple_ccw_loops` courtyard-hole preservation, `Waterline3D` `even_stepdowns` in `build_base_z_levels` + dedicated inspector stepdown controls without `Multiple Depths`, and `Pocket2D` region-validated finish-wall tangent leads/seam overlap + `linking_tab_visibility(op)` conditional Linking-tab visibility) are implemented, unit-tested, simulation-verified (`0` rapid crashes, `0` target gouges), and golden-audited.
- [x] All **`222` Active scenarios** across **`79` `.feature` files** (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`) pass `100%` (**`636/636`**: `222` `in-process` + `193` `cli` + `221` `gui`) under `--release` `CHIP_BDD_SEEDS=3`.
- [x] All four `behavior_scenarios` meta-audits pass (`all_feature_personas_are_defined`, `all_discovered_feature_steps_are_bound`, `no_runner_mechanic_tags_in_feature_files`, `no_ambiguous_adjacent_contextual_ops`), with `0` unused bindings, `0` unused `StepParam` variants, `0` non-`kebab-case` variants, `69` parameterized templates (`68` enums / `411` variants, `934/1,561` matched invocations, `25.83%` / `3.45×` template-aware reuse), and Rule 4 negative assertion tests (`crates/chip-bdd/src/p41_negative_tests.rs`) for every new `Then` helper.
- [x] `specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/12-behavior-testing.md`, `specs/10-roadmap.md`, and `000-overview.md` are synchronized with zero broken relative Markdown links and zero production or Phase 41–touched `.rs` files exceeding `2,500` LOC (max `2,405` LOC).
- [x] Complete `AGENTS.md` §4 release gate passes cleanly (`fmt`, `clippy` default + `flatpak-portal`, `cargo deny check` default + `flatpak-portal`, workspace tests, Python unit suite, `--check-step-stats-parity`, `--print-summary --no-ledger-refresh`, and `--release` `CHIP_BDD_SEEDS=3` 3-driver `bdd-report`).
