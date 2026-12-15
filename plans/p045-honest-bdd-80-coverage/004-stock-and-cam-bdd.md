[Phase 45 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p45-m4 Implementation Plan — Honest BDD Coverage for `chip-stock` & `chip-cam`

## Goals & Coverage Targets

Remove no-op timeline scrub steps, hidden crash-tool synthesis, hidden CPU-vs-GPU Heightmap parity (`H12`), and scratch-project multi-op keep-out sweeps (`H13`) while pushing both `chip-stock` and `chip-cam` cleanly above **80%** combined BDD line coverage (`v0.44.0` baseline from `docs/bdd-coverage.json`, `schema_version = 2`) with strong headroom across GPU compute kernels, shaped cutter SDFs, 90°-indexed carryover, and previously uncovered CAM strategy presets and Machinability Advisor rules.

| Crate | `v0.44.0` Combined Line % | Covered / Total | Uncovered | Lines Needed for 80% | Est. Honest Lift | Expected Post-Milestone % |
|---|---:|---:|---:|---:|---:|---:|
| `chip-stock` | **79.24%** | `11,324 / 14,290` | `2,966` | **`+108`** | `~430 L` | **~84–87%** |
| `chip-cam` | **79.53%** | `29,307 / 36,848` | `7,541` | **`+172`** | `~545 L` | **~83–85%** |
| **Milestone Total** | — | **`40,631 / 51,138`** | **`10,507`** | **`+280`** | **`~975 L`** | **Both crates `>= 83%`** |

Untags **`10` incoming `@ignore` scenarios** across **`2` `.feature` files**:
- `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature` (`4` scenarios)
- `behavior/cam/extended_presets_finishing_and_advisor.feature` (`6` scenarios)

---

## Stretched-Step Cleanup Plan

Phase 45 includes explicit user-approved refactors (per `behavior/RULES.md` Rule 5) to repair timeline scrubbing and keep-out enforcement so every step operates strictly on the project declared in `Given`:

| Cleanup ID | Step / Feature Location | Implementation Location | Defect Removed & Concrete Refactor |
|---|---|---|---|
| **H12** | Scenario 2 (`"Scrubbing a multi-operation simulation timeline..."`) in `behavior/simulation/gpu_parity_and_timeline_scrub.feature:19–29` | `crates/chip-bdd/src/steps/simulation/gpu_and_scrub.rs:239–360` (`when_scrub_simulation_timeline`) | Fix three compounded defects: (1) `midpoint` and `end` scrub steps were pure no-ops that returned `Ok(())` immediately until `CrashTimestamp` ran; (2) `CrashTimestamp` secretly cloned the project and synthesized an unmentioned 3.0 mm-stickout `p44_crash_holder` tool (L269–278); (3) L310–338 secretly ran an unmentioned CPU-vs-GPU Heightmap 2.5D parity check. **Refactor:** Make every `When I scrub the simulation timeline to {point:TimelineScrubPoint}` step genuinely restore and record the checkpoint at that timestamp (`midpoint`, `end`, `crash-timestamp`); split or declare the short-stickout crash cutter explicitly in `Given` for the crash-checkpoint scenario; remove L310–338 and cover GPU 2.5D Heightmap parity in its own explicit scenario in `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature`. |
| **H13** | Scenario 3 (`"Keep-out regions exclude blocked segments across contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring operations"`) in `behavior/setups/keepout_and_fixture_avoidance.feature:32–40` | `crates/chip-bdd/src/steps/keepout_reach/keepout_25d_3d.rs:572–861` (`when_gen_multi_op_keepout`) | Delete the 290-LOC hidden sweep that discarded the `Given` project (`prismatic-bracket` + single `2d-contour`) and synthesized 5 separate scratch projects (`proj_cnt`, V-Carve, drilling, 3D surfacing, 3D edge deburring) inside `When I generate toolpaths for the setup`. **Refactor:** Split Scenario 3 in `behavior/setups/keepout_and_fixture_avoidance.feature` into explicit, single-strategy keep-out scenarios (2D contour, V-Carve, drilling hole-skipping, 3D surfacing, and 3D edge deburring), each declaring its exact model, operation, cutter, and sketched keep-out zone in `Given` and generating the real scenario project via `world.driver`. Remove the single-use `multi-op-sketched-keepouts` modifier from `OpPassModifier`. |

---

## Honest Step Reuse & Narrow Atomic Step / Enum Design

> [!IMPORTANT]
> **Anti-Pattern Guardrail:** `p45-m4` adds **ZERO** variants to `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, or compound `OpPassModifier` macros (in fact it *removes* `multi-op-sketched-keepouts` from `OpPassModifier`), and eliminates `when_gen_multi_op_keepout` side-channel interception. All new `StepParam` tokens use lowercase ASCII `kebab-case`, zero unconstrained `str`/`f64` wildcards, and `GenCtx`-driven dimensions per `behavior/RULES.md` Rules 1–7.

### 1. `chip-stock` (`gpu/heightfield.rs`, `gpu/tridexel.rs`, `gpu/metrics.rs`, `tridexel/transfer.rs`, `backend.rs`)
- **Reused Atomic Steps:** `Given a {model:ModelArchetype} 3D model`, `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`, `Given a {op:CamOpKind} operation with a {cutter:CutterClass} cutter`, `When I generate toolpaths for the setup`, `When I run {mode:StockSimMode} stock simulation`, `Then CPU and GPU stock simulations agree within tolerance`, and existing multi-setup carryover steps.
- **Narrow Enum Extensions & Atomic Steps (`crates/chip-bdd/src/steps/params/setups_sim.rs`):**
  - `StockSimMode`: add `gpu-heightfield-25d` (`crates/chip-stock/src/gpu/heightfield.rs` + `heightfield_sweep.wgsl`).
  - `CutterClass` (existing enum in `contextual.rs` — reuse existing cutter classes for shaped-cutter volumetric parity: `ball-nose`, `v-bit`, `lollipop`, `chamfer-mill`, `dovetail-cutter`, `thread-mill`) exercising GPU shaped-cutter SDF kernels in `gpu/tridexel.rs` + `tridexel_sweep.wgsl` and GPU metrics reduction in `gpu/metrics.rs` + `stock_metrics.wgsl`.
  - `SimResolutionTier` (`fast`, `standard`, `fine`) bound to `Given stock simulation resolution is set to {tier:SimResolutionTier}` exercising resolution-tier grid sizing and memory bounds.
  - `CarryoverOrientation`: `indexed-90-degree` (reusing carryover steps) exercising arbitrary-rotation resampling in `crates/chip-stock/src/tridexel/transfer.rs`.

### 2. `chip-cam` (`facing.rs`, `slot_undercut.rs`, `params/undercut.rs`, `parallel3d.rs`, `surface3d/chords.rs`, `thread_mill.rs`, `vcarve.rs`, `machinability_advisor.rs`, `reach_analysis.rs`, `rest2d.rs`, `feed_opt.rs`, `workholding/plate_grid.rs`)
- **Reused Atomic Steps:** `Given a {model:ModelArchetype} 3D model`, `Given a {op:CamOpKind} operation with a {cutter:CutterClass} cutter`, `When I generate toolpaths for the setup`, `When I run the machinability advisor`, `When I apply the advisor fix`, and existing reach-analysis + simulation safety assertions.
- **Narrow Atomic Single-Field Setting Steps (NOT `OpPassModifier` macros):**
  - `And facing cut direction is set to {dir:FacingCutDirectionChoice}` (`one-way-conventional` -> `FacingCutMode::OneWayConventional` in `strategies/facing.rs`).
  - `And the slot undercut uses the {preset:SlotPresetChoice} standard preset` (`t-slot-m6`, `t-slot-m8`, `t-slot-m10`, `keyway-din6885-4mm`, `keyway-din6885-6mm` mapping directly to `SlotUndercutPreset` in `params/undercut.rs` and `strategies/slot_undercut.rs`).
  - `And 3D parallel finishing derives stepover from target cusp height` (sets `use_cusp_height = true` with a `GenCtx`-sampled target cusp height exercising `stepover_for_cusp_height` in `surface3d/chords.rs` and `BullNose` contact math in `strategies/parallel3d.rs`).
  - `And thread milling targets an external-boss form` (`ThreadFormKind::ExternalBoss` in `params/thread_mill.rs` / `strategies/thread_mill.rs`) and `And V-Carve uses adaptive flat-area clearing` (`strategies/vcarve.rs`).
  - `AdvisorHazardOutcome` & `AdvisorFixKind` (extend existing closed-set advisor enums): `deep-bore-full-depth-finish` (`MachinabilityCheckKind::DeepBoreFullDepthFinish` + `MachinabilityFix::DisableDeepBoreFinishPass`), `deep-hole-chip-evacuation` (`MachinabilityCheckKind::DeepHoleChipEvacuation`), and `helical-inner-arc-overload` (`MachinabilityCheckKind::HelicalInnerArcOverload` + `MachinabilityFix::EnableHelicalInnerArcComp`) in `machinability_advisor.rs`.
  - `ToolReachFinding`: `narrow-slot-blocked` (`ReachIssueKind::NarrowSlotBlocked` in `reach_analysis.rs`).
  - Single-field atomic toggles: `And corner feed optimization is enabled` (`feed_opt.rs`), `And 2D rest machining references the prior roughing cutter` (`rest2d.rs`), and `And the fixture plate uses a {pattern:FixtureGridPatternChoice} grid` (`staggered-combined`, `staggered-rows-alternating` mapping to `FixtureGridPattern` in `workholding/plate_grid.rs`).

---

## Scope, Disjoint Ownership, & Driver Wiring

- **Branch / Worktree:** `phase-45-m4` / `../ChipCutter-wt-p45-m4` (disjoint from `p45-m2`, `p45-m3`, and `p45-m5`).
- **Owned Files:**
  - `crates/chip-bdd/src/steps/simulation/gpu_and_scrub.rs` (H12 cleanup + `gpu-heightfield-25d` + `SimResolutionTier` + shaped-cutter GPU parity bindings)
  - `crates/chip-bdd/src/steps/setups/carryover.rs` (90°-indexed rotary carryover binding)
  - `crates/chip-bdd/src/steps/keepout_reach/keepout_25d_3d.rs` (H13 cleanup — remove `when_gen_multi_op_keepout` scratch-project sweep; wire real per-strategy keep-out generation)
  - `crates/chip-bdd/src/steps/cam_2d/extended_presets_p45.rs` *(NEW)* — `OneWayConventional` facing, `SlotUndercutPreset` T-slot/keyway, `ExternalBoss` thread milling, `VCarve` adaptive clearing, `Rest2D` + `feed_opt` corner slowdown, staggered fixture plate grids
  - `crates/chip-bdd/src/steps/cam_3d/finishing_advisor_p45.rs` *(NEW)* — `BullNose` + cusp-height `Parallel3D`, remaining `MachinabilityCheckKind` / `MachinabilityFix` pairs, and `NarrowSlotBlocked` reach detection
  - `crates/chip-bdd/src/steps/params/{setups_sim,cad_cam_post,contextual}.rs` (narrow closed-set enums + removal of `OpPassModifier::MultiOpSketchedKeepouts`)
  - `crates/chip-bdd/src/driver/{mod,in_process,cli,gui,mcp}/` — wire `BddDriver` for per-timestamp timeline scrubbing, `gpu-heightfield-25d` selection, `SimResolutionTier`, new single-field CAM parameters, and `MachinabilityFix` application
  - `crates/chip-bdd/src/p45_m4_negative_tests.rs` *(NEW)* — Rule 4 negative assertion tests
  - `behavior/simulation/gpu_parity_and_timeline_scrub.feature`, `behavior/setups/keepout_and_fixture_avoidance.feature` (approved H12/H13 cleanups)
  - `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature`, `behavior/cam/extended_presets_finishing_and_advisor.feature` (untag `@ignore`)
  - `crates/chip-stock/`, `crates/chip-cam/` *(only for genuine bugs uncovered during verification)*
- **Driver Wiring Matrix (`0` `NotYetSupported`):**
  - **`chip-stock` (`4` scenarios):**
    - GPU 2.5D heightfield parity (`1`) and GPU volumetric shaped-cutter parity/metrics (`1`) run on **`InProcess` + `GUI`** (the headless Lavapipe Vulkan compute surfaces) and return `StepError::NotApplicableToDriver` cleanly on `CLI` and `MCP` where GPU-vs-CPU parity diagnostic comparison is not an exposed CLI/MCP flag.
    - Volumetric resolution tiers (`1`) and 90°-indexed carryover (`1`) run across **all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`)**.
  - **`chip-cam` (`6` scenarios):**
    - All `6` scenarios run across **all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`)** with `chip-sim` heightmap/volumetric oracle checks asserting **zero `G0` rapid-into-stock collisions** and **zero target B-Rep gouges** beyond tolerance (`AGENTS.md` §4).
- **Invariants Preserved:** `chip-stock` GPU compute stays strictly behind its `gpu-compute` feature flag; `chip-cam` remains strictly CAD-agnostic (`ExtractedFeature25D`) and emits typed `ClEvent` streams (never G-code strings); zero `unwrap()`/`expect()` in library crates; all modified `.rs` files stay `<= 2,500` LOC.

---

## Rule 4 Negative Assertion Unit Tests (`#[cfg(test)]`)

Add deterministic negative tests in `crates/chip-bdd/src/p45_m4_negative_tests.rs` proving every new or refactored `Then` assertion fails on defective state:
1. **Timeline Scrub & GPU Stock Parity:** Reject non-monotonic remaining stock across `initial -> midpoint -> end`, reject un-invoked intermediate scrub points (H12 regression guard), reject CPU-vs-GPU volume/height divergence beyond tolerance on `gpu-heightfield-25d` and shaped cutters (`ball-nose`, `v-bit`, `lollipop`, `chamfer-mill`, `dovetail-cutter`, `thread-mill`), reject non-increasing voxel/cell resolution across `fast -> standard -> fine`, and reject unrotated or empty stock after 90°-indexed carryover.
2. **Per-Strategy Keep-Outs (H13):** Reject toolpaths that enter the inflated keep-out zone across 2D contour, V-Carve, drilling, 3D surfacing, and 3D edge deburring, or drilling operations that fail to warn on blocked holes.
3. **Extended CAM Strategies, Advisor, & Reach:** Reject bi-directional passes when `OneWayConventional` is asserted; reject mismatched T-slot/DIN-6885 keyway widths/heights; reject fixed stepover when cusp-height `Parallel3D` is requested; reject internal helical arc radii on `ExternalBoss` thread milling; reject missing flat-area clearing in `VCarve`; reject suppressed `DeepBoreFullDepthFinish`, `DeepHoleChipEvacuation`, or `HelicalInnerArcOverload` warnings or unapplied fixes; reject missing `NarrowSlotBlocked` reach findings; reject constant un-slowed corner feedrates when `feed_opt` corner slowdown is enabled.

---

## Incoming `@ignore` Scenarios Untagged (`2` Files, `10` Scenarios)

| Feature File | Scenarios Untagged | Target Crate & Subsystems | Drivers |
|---|---:|---|---|
| `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature` | `4` | `chip-stock`: GPU 2.5D heightfield parity (`gpu/heightfield.rs`), GPU volumetric parity + metrics for 6 shaped cutters (`gpu/tridexel.rs`, `gpu/metrics.rs`), `fast`/`standard`/`fine` resolution tiers (`backend.rs`), 90°-indexed rotary carryover (`tridexel/transfer.rs`) | IP, GUI (GPU parity); IP, CLI, GUI, MCP (tiers & carryover) |
| `behavior/cam/extended_presets_finishing_and_advisor.feature` | `6` | `chip-cam`: `OneWayConventional` facing (`facing.rs`), T-slot & DIN 6885 keyway presets (`slot_undercut.rs`, `params/undercut.rs`), `BullNose` + cusp-height `Parallel3D` (`parallel3d.rs`, `surface3d/chords.rs`), `ExternalBoss` thread milling + `VCarve` adaptive clearing (`thread_mill.rs`, `vcarve.rs`), remaining Advisor hazards + fixes (`machinability_advisor.rs`), `NarrowSlotBlocked` + `Rest2D` + `feed_opt` corner slowdown + staggered fixture plates (`reach_analysis.rs`, `rest2d.rs`, `feed_opt.rs`, `workholding/plate_grid.rs`) | IP, CLI, GUI, MCP |

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **Owning Crate, Simulation Oracle, & BDD Meta-Audit Unit Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-stock -p chip-cam -p chip-sim`
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
3. **4-Driver BDD Execution (Single-Threaded Lavapipe Vulkan for GUI):**
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Coverage & Step-Stats Verification:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Run targeted LLVM BDD coverage check confirming `chip-stock` and `chip-cam` each exceed **80.0%** combined line coverage.
