[Phase 63 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p63-m4 — Tier 3 High-ROI Core & Desktop GUI Behavioral Gaps

**Wave:** 4 *(Sequential milestone — runs after `p63-m3` lands on `main`)*
**Branch / Worktree:** `phase-63-m4` / `../ChipCutter-wt-p63-m4`

---

## 1. Bottom Line & Goal

Close the highest-ROI real user-facing behavioral gaps across `6` core and desktop crates (`chip-cam`, `chip-project`, `chip-tools`, `chip-sketch`, `chip-cad`, and `chip-gui`) using `~55–75` concise `Scenario Outline:` rows and focused scenarios across `6` new domain `.feature` files — lifting overall workspace branch coverage past **`All 20 >= 68.0%` B** (`Core 18 >= 68.0%` B) while keeping `chip-bdd` lean, every `.rs` file strictly `< 2,500` LOC, and all GUI interactions driven exclusively through real `egui` widgets and input events.

---

## 2. Scope & Deliverables

### 2.1 `chip-cam` — Missing Machinability Advisor Auto-Fixes & Strategy Validation Faults
- **New `.feature` file:** `behavior/cam/advisor_fixes_and_strategy_faults.feature` (`~12–16` rows/scenarios)
  - **`6` unexercised Machinability Advisor auto-fixes** (`Scenario Outline:` triggering each specific physics advisory on an authentic cutting configuration, applying its 1-click safe fix, and asserting the exact updated operation parameter and cleared advisory):
    - `set-stepover` (`SetStepover`)
    - `set-cutting-feed` (`SetCuttingFeed`)
    - `set-ramp-feed` (`SetRampFeed`)
    - `set-plunge-feed` (`SetPlungeFeed`)
    - `disable-deep-bore-finish-pass` (`DisableDeepBoreFinishPass`)
    - `enable-bore-peck-retract` (`EnableBorePeckRetract`)
  - **Undercut & strategy validation single-fault matrix** (`Scenario Outline:` isolating one incompatible tool/geometry/parameter fault per row across undercut, slot, dovetail, thread, and 3D finishing strategies and verifying the exact validation error).

### 2.2 `chip-project` — Backplot Header Inference, Single-Fault Validation, & Machine Library Drift
- **New `.feature` file:** `behavior/project/backplot_header_inference_and_validation_faults.feature` (`~18–22` rows/scenarios)
  - **Standalone backplot header inference (`Scenario Outline:` matrices):**
    - All `10` cutter shapes inferred from G-code header comments into active backplot tool profiles.
    - All `5` stock WCS modes inferred from backplot headers.
    - `B`-axis and `C`-axis rotary backplot header inference.
  - **Single-fault project validation diagnostics (`Scenario Outline:`):** Focused single-fault validation errors and warnings (missing tool references, invalid height ordering, unsupported rotary axis on machine, out-of-envelope travel, conflicting work offsets) each isolated in its own row asserting the exact diagnostic kind.
  - **Tool and 4th-axis machine library drift:** Load-time drift detection across modified cutter geometry and 4th-axis rotary parameters relative to the machine library definition.

### 2.3 `chip-tools` — Specialty Cutter Validation, Material Presets & Threads, & Fusion Imports
- **New `.feature` file:** `behavior/cam/specialty_cutter_validation_and_imports.feature` (`~12–16` rows/scenarios)
  - **Specialty cutter `Tool::validate()` single-fault matrix (`Scenario Outline:`):** Invalid geometry dimensions on `TaperedBallEndmill`, `LollipopEndmill`, `SlotMill`, `DovetailCutter`, `ThreadMill`, `ChamferMill`, and `VBit` (for example neck diameter exceeding flute diameter, tip radius exceeding upper radius, zero pitch/angle, invalid flute length) asserting specific validation failures.
  - **Material families, derived presets, & thread standards:** Physics-derived cutting presets across `Brass`, `Steel`, `Acrylic`, `Hardwood`, and `Custom` workpiece materials, plus `UNC`, `UNF`, and `Metric Fine` thread-table lookups in helical thread milling.
  - **Fusion 360 imports:** Bare-JSON tool library import and tapered-mill Fusion 360 tool import preserving exact tip radius, taper angle, flute length, and holder dimensions.

### 2.4 `chip-sketch` & `chip-cad` — Non-Uniform Scaling, DXF Blocks/Healing, STEP Units, & Measurement Faults
- **New `.feature` files (`2` files, `~14–18` rows/scenarios total):**
  1. `behavior/sketches/sketch_scaling_dxf_blocks_and_healing.feature`:
     - Non-uniform XY scaling on circles and circular arcs (with independent randomized `$sx` != `$sy` variables) verifying exact elliptical/polyline conversion bounds, plus single-fault transform error outline (zero/negative scale factors).
     - DXF `INSERT` block references (rotated, arrayed, and non-uniformly scaled), selective layer import filtering, and duplicate-segment / open-chain sketch healing diagnostics.
  2. `behavior/cad/step_units_horizontal_bores_and_measure_faults.feature`:
     - STEP import with `cm` and `m` length units verifying exact canonical millimeter dimensions.
     - Horizontal-axis bore STL 2.5D feature extraction verifying detected bore axis, diameter, and depth.
     - Extended CAD measurement (`skew-cylinder`, `face-to-axis`, `edge-to-edge`, `sketch-point`) and single-fault measurement error outline.

### 2.5 `chip-gui` — Real-Widget Viewport Picking, Keyboard Shortcuts, & Simulation Controls
- **New `.feature` file:** `behavior/gui/viewport_picking_shortcuts_and_sim_controls.feature` (`~10–14` scenarios/rows)
  - **Honest surface applicability:** Executes strictly on `DriverKind::Gui` (`NotApplicableToDriver` on `in-process`, `cli`, and `mcp`).
  - **Interactive viewport picking modes (`Scenario Outline:` / focused scenarios):** Enter and complete picking modes (`PickStockAlignFace`/`Edge`, `PickWcs*`, `PickSketchHostFace`, `PickKeepOutFace` toggle, `PickHoldingTabAnchor`, `PickOp*HeightFace`) via real inspector picking buttons and 3D viewport pointer clicks, verifying the resulting updated setup/sketch/keep-out/operation state and active HUD prompt.
  - **Global keyboard shortcuts & `Escape` cascade:** Drive real `egui` keyboard events (`Key::Escape` cascading out of picking/gizmo/measure modes, measurement shortcut `M`, transform gizmo shortcuts `G`/`R`, undo/redo shortcut dispatch) and assert observable workspace mode transitions.
  - **Simulation transport & display toggles:** Click rendered simulation play/pause/step/reset transport buttons and heatmap/stock/toolpath display toggles via `UiDriver` and `crates/chip-bdd/src/driver/gui/ui_driver.rs`, verifying observable toolbar/viewport state changes with `<= 1.0 px` layout stability.

---

## 3. Clean Harness & Guard Discipline

- **Zero GUI `When`-action shortcuts:** Every `chip-gui` `When` step in `p63-m4` MUST drive real `egui` widgets and input events using `UiDriver` (`crates/chip-bdd/src/driver/gui/inspector_coverage/ui_helpers.rs`) and `crates/chip-bdd/src/driver/gui/ui_driver.rs` — never calling `ProjectCommand` directly inside a GUI `When` handler (`zero_gui_driver_when_project_command_shortcuts` stays at `0` violations).
- **Compact step & negative-test authoring:**
  - Reuse existing parameterized step templates whenever phrasing matches; add new closed-set `kebab-case` `StepParam` enums exclusively via `define_step_param!` (`<= 8` cohesive variants or `<= 50%` single-use above `8`).
  - Use `ensure_step!`, `ensure_approx_eq!`, `require_state!`, `define_capture_verifiers!`, and `define_multi_verifiers!`.
  - Add deterministic negative verifier unit tests via `assert_rejects_mutations!` in domain-named files under `crates/chip-bdd/src/negative_tests/` (e.g., `advisor_and_tools_faults.rs`, `backplot_cad_sketch_gui.rs`).
- **Lean LOC & fan-out ceilings:** Keep `driver_call_fanout_ceiling <= 5`, `0` `.rs` files `> 2,500` LOC, `19/19` `honesty_guards` at `0` allowlists, `7/7` `command_encapsulation_guard` at `0 / 0 / 0 / 0`, and `0` edits to pre-existing `.feature` files.

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test ui_hygiene_guards
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats
python3 scripts/update_progression.py --check-step-stats-parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
