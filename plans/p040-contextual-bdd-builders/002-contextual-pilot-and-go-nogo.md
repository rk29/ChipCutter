# Milestone p40-m2 Implementation Plan — 2-File Contextual Pilot & Mandatory User Go/No-Go Checkpoint

## Goal

Validate ChipCutter's composable `WorldCursor` + `ModelFeatures` + `kebab-case` enum design on a crisp, self-contained **2-file Pilot** (`behavior/cam/machining_boundaries_25d_and_3d.feature` and `behavior/simulation/crash_and_gouge_detection.feature`), deleting duplicated monolithic setup boilerplate in `crates/chip-bdd/src/steps/cam_boundaries/` and `crates/chip-bdd/src/steps/simulation/`, proving `100%` three-driver parity (`InProcess`, `CLI`, `GUI`) and `--check-step-stats-parity`, and **stopping at a mandatory User Go/No-Go checkpoint** before any broad catalog rollout (`p40-m3`) or global Phase 39 enum migration (`p40-m4`).

> [!IMPORTANT]
> **Rule 5 Governance & Mandatory Go/No-Go Stop Gate:**
> Editing the two Pilot `.feature` files is authorized under Phase 40 plan approval strictly as a controlled experiment. **Do NOT begin `p40-m3` or modify any other `.feature` file until the user explicitly reviews the Pilot deliverables below and grants Go approval.** If the user votes No-Go, the Phase 40 branch can be discarded cleanly with `v0.39.0` untouched.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-40-m2` / `../ChipCutter-wt-p40-m2`
- **Crates & Files:**
  - `behavior/cam/machining_boundaries_25d_and_3d.feature` — migrate all `14` baseline scenarios (splitting overgrown Scenario 3 into `2` focused Rule 2 scenarios → `15` scenarios, zero dropped behaviors) onto implicit-root `kebab-case` contextual building blocks
  - `behavior/simulation/crash_and_gouge_detection.feature` — migrate all `5` scenarios onto implicit-root `kebab-case` contextual building blocks + `ContextSimPlan`
  - `crates/chip-bdd/src/steps/params/contextual.rs` *(NEW)* & `crates/chip-bdd/src/steps/params/mod.rs` — register Pilot contextual `StepParam` enums with `REQUIRE_KEBAB_CASE = true` (`ModelArchetype`, `SetupKind`, `StockPreset`, `CutterClass`, `CamOpKind`, `BoundaryMode`, `BoundaryModifier`, `PocketBoundaryMode`, `FixturePreset`, `SimFaultMode`), ensuring every variant is a Rule 1 equivalence class and has `>= 1` invocation (`0` `unused_enum_variants`)
  - `crates/chip-bdd/src/steps/contextual/` *(NEW, e.g., `mod.rs`, `setup_model.rs`, `operations.rs`, `boundaries_fixtures.rs`)* — register reusable composable `Given` contextual step templates mutating `BddWorld` via `WorldCursor` and `builders/world_context.rs`
  - `crates/chip-bdd/src/steps/cam_boundaries/{mod,bounds_25d,bounds_3d_regions,bounds_3d_silhouette,geometry,state,verify}.rs` — remove superseded monolithic `Given` builders and wire `Then` assertions cleanly against `WorldCursor` `OpTag`s and `ModelFeatures`
  - `crates/chip-bdd/src/steps/simulation/{setup_sim,volumetric_and_collision,state}.rs` — migrate `crash_and_gouge_detection` `Given`/`When` setup onto `WorldCursor` + `ContextSimPlan` and delete duplicated setup builders
  - `crates/chip-bdd/src/steps/mod.rs` — register `steps::contextual` in `build_default_registry()`
  - `crates/chip-bdd/src/tests.rs` — add unit tests for contextual step resolution, implicit project init, `ModelFeatures` auto-sizing, and any modified `Then` assertions (Rule 4)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Only 2 `.feature` files touched** (the other `72` `.feature` files and all `58` Phase 39 `StepParam` enums remain untouched prior to Go approval).
  - **Soft Granularity Ceiling (3–8 `Given`/`And` lines per scenario):** Every migrated scenario in both Pilot files stays within `<= 8` `Given`/`And` lines.
  - **Implicit Project Init & Accurate Geometry Vocabulary:** Zero repetitive `Given a new empty project` lines in Pilot scenarios; procedural STL archetypes use `3D model` rather than `STEP model`.
  - **Explicit Contrasting Modifiers:** Zero bare adjacent identical operation steps (`no_ambiguous_adjacent_contextual_ops` strictly green).
  - **Zero Weakened Assertions & `100%` 3-Driver Parity:** Every original assertion contract holds across `InProcess`, `CLI`, and `GUI` (`0` `Not Yet Supported`, `0` `@ignore`).

---

## Proposed Pilot Design

### 1. Pilot File 1 — `behavior/cam/machining_boundaries_25d_and_3d.feature` (`14` → `15` Focused Scenarios)
- **Root Contextual Composition Pattern:**
  - 3D scenarios start directly with `Given a {model:ModelArchetype} 3D model` (implicitly initializing a fresh `ProjectDocument` and resetting `WorldCursor` + `ModelFeatures`), followed by `And a {kind:SetupKind} setup with {stock:StockPreset} stock`, operation steps (`And a {op:CamOpKind} operation [with a {cutter:CutterClass} cutter]`), and explicit boundary modifiers (`And a {mode:BoundaryMode} boundary [with {modifier:BoundaryModifier}]`).
  - Pure-2D scenarios start directly with `Given a pure-2d setup with {stock:StockPreset} stock` (implicitly initializing the project and `WorldCursor`), followed by 2D pocket/contour operation steps.
- **Rule 2 Split of Overgrown Scenario 3 (Honoring the 3–8 Line Ceiling):**
  - Baseline Scenario 3 (`3D Adaptive roughing honors tool containment modes, negative boundary offsets, and circular cylindrical-stock footprints`) bundled two distinct behaviors (box-stock boundary containment/offset modes AND circular cylindrical raw-stock footprint clipping) which would require `13+` `Given`/`And` lines if composed in one scenario.
  - Split cleanly into two independent, single-behavior Rule 2 scenarios:
    1. **Box-stock containment & negative offset modes:** `circular-dome` 3D model + `3-axis` setup with `rectangular-box` stock + contrasted `3d-adaptive` ops (`tool-inside`, `tool-center`, `tool-outside`, `negative-offset`) — or concise domain modifier keeping `<= 8` `Given`/`And` lines.
    2. **Cylindrical raw-stock footprint clipping:** `circular-dome` 3D model + `3-axis` setup with `cylindrical` stock + `3d-adaptive` operation (`3` `Given`/`And` lines) verifying the toolpath stays within the circular cylindrical raw stock footprint with zero critical crashes or gouges.
- **Explicit Contrasting Modifiers Examples:**
  - Deburring scenario states `And a full-part boundary` on the first `3d-edge-deburring` op and `And a selected-region boundary with half-part-region` on the second (never relying on an omitted default).
  - Through-hole scenario contrasts `filled-through-holes` vs. `unfilled-through-holes`.
  - 3D undercut scenario contrasts `tool-inside` vs. `tool-outside`.
  - 2D pocket open/closed scenario contrasts `closed-outer-boundary` vs. `open-outer-boundary`.
- **Rule 1 Equivalence-Class Enums:**
  - `ModelArchetype`: `circular-dome`, `hollow-ring`, `concave-waisted`, `overhanging-wall`, `machined-plate`, `l-shaped-raised-boss`, `pocketed-plate-with-island` (all `kebab-case`, zero dimensions, all procedural 3D meshes referenced as `3D model`).
  - `SetupKind`: `3-axis`, `pure-2d`.
  - `StockPreset`: `rectangular-box`, `extended-rectangular-box`, `cylindrical` (plus `deep-rectangular-box` for Pilot File 2).
  - `CutterClass`: `lollipop`, `larger-flat-endmill`, `smaller-flat-endmill` (plus `short-stickout-endmill`, `short-flute-endmill` for Pilot File 2).
- **Boilerplate Deletion:** Remove the `14` bespoke monolithic `Given` step handlers and redundant mesh/project construction code in `crates/chip-bdd/src/steps/cam_boundaries/{bounds_25d,bounds_3d_regions,bounds_3d_silhouette,geometry}.rs`.

### 2. Pilot File 2 — `behavior/simulation/crash_and_gouge_detection.feature` (`5` Scenarios)
- Composes all 5 crash/gouge scenarios onto the same contextual root primitives + `ContextSimPlan` (`3–5` `Given`/`And` lines per scenario):
  1. **Rapid crash:** `Given a 3-axis setup with rectangular-box stock` + `And a cutting operation with rapid-below-stock-top fault`
  2. **Target-part gouge:** `Given a prismatic-block 3D model` + `And a 3-axis setup with rectangular-box stock` + `And a cutting operation with over-tolerance-part-gouge fault`
  3. **Fixture collision & spoilboard overcut:** `Given a 3-axis setup with rectangular-box stock` + `And a workholding-clamp fixture overlapping the cut path` + `And a spoilboard fixture with allowed-overcut` (preserving the exact two-pass `When` / `Then` fixture-collision + zero-collision assertions)
  4. **Tool holder collision:** `Given a 3-axis setup with deep-rectangular-box stock` + `And a cutting operation with a short-stickout-endmill cutter`
  5. **Flute-reach diagnostic:** `Given a 3-axis setup with rectangular-box stock` + `And a cutting operation with a short-flute-endmill cutter exceeding flute depth`
- Retires the bespoke crash/gouge setup builders in `crates/chip-bdd/src/steps/simulation/volumetric_and_collision.rs` onto `builders/world_context.rs` and `ContextSimPlan`.

---

## Mandatory User Go/No-Go Checkpoint Deliverables

Upon completing verification of `p40-m2`, **pause execution** and present the following structured review packet to the user:

1. **Side-by-Side `.feature` Diffs:** Complete diffs for `behavior/cam/machining_boundaries_25d_and_3d.feature` and `behavior/simulation/crash_and_gouge_detection.feature` so the user can directly judge machinist readability, `kebab-case` token clarity, implicit project init, and explicit contrasting modifiers.
2. **Granularity Audit Table:** Exact `Given`/`And` line count for every Pilot scenario (`15 + 5 = 20` scenarios), confirming every scenario satisfies the `3–8` line soft ceiling.
3. **Code & Reuse Metrics Delta:**
   - Rust LOC added vs. deleted across `builders/`, `steps/contextual/`, `steps/cam_boundaries/`, and `steps/simulation/`
   - Before (`v0.39.0`) vs. after (`p40-m2`) `bdd-report --step-stats` comparison (`single-use Givens`, `template_unique_steps`, `template_reuse_pct`, `template_reuse_ratio`, `unused_bindings == 0`, `unused_enum_variants == 0`)
   - 3-driver parity report (`InProcess`, `CLI`, `GUI`) and `update_progression.py --check-step-stats-parity` confirmation.
4. **Explicit User Decision:**
   - **Go:** Proceed to `p40-m3` (`cam/` & `simulation/` broad rollout), `p40-m4` (`setups/`, `post/`, and global `kebab-case` migration), and `p40-m5` (specs/rules sync & release gate).
   - **Refine:** Adjust Pilot phrasing/enum granularity before unlocking `p40-m3`.
   - **No-Go:** Abort Phase 40 cleanly and stay on `v0.39.0` with zero side effects on the rest of the repository.

---

## BDD Scenarios Planned

- **Zero new `@ignore` scenarios; zero dropped behaviors:**
  - `behavior/cam/machining_boundaries_25d_and_3d.feature`: `14` → `15` Active scenarios (Scenario 3 split cleanly into two Rule 2 single-behavior scenarios; all assertions preserved or strengthened).
  - `behavior/simulation/crash_and_gouge_detection.feature`: `5` Active scenarios (all assertions preserved).
  - Total catalog: `202` Active scenarios (`0` `@ignore`, `0` `Not Yet Supported` across `InProcess`, `CLI`, and `GUI`).

---

## Verification Plan

1. **Meta-Audits & Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios` (confirming `validate_templates()`, `unused_bindings == 0`, `unused_enum_variants == 0`, and `no_ambiguous_adjacent_contextual_ops` all pass)
2. **Step-Stats & Rust↔Python Parity Gate:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
3. **Full 3-Driver Parity Gate:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
5. **STOP for Mandatory User Go/No-Go Review** before branching `phase-40-m3`.
