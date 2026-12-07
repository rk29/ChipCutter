# Milestone 133 Implementation Plan — Six New Illustrated Tutorials for Uncovered Features (`28`–`33`)

## Goal

Author six comprehensive, self-contained illustrated tutorials (`docs/tutorials/28`–`33`) covering every major capability shipped through Phases 20–34 that currently lacks a dedicated walkthrough—expanding ChipCutter's curriculum from `00`–`27` to **`00`–`33` (`34` tutorials)** while adhering to the uniform 7-part tutorial structure in `docs/tutorials/README.md`:
1. **`28-per-setup-orientation-oriented-stock.md`** — Phase 34 per-setup `Setup.model_transform`, tilted/rotated `Setup.stock_transform`, per-axis `FixedBox` alignment, interactive 3D face/edge picking, OBB `StockBoxPoint` WCS datums, automatic Tri-Dexel tilt promotion, and multi-setup Op 1 → Op 2 carryover (paired with `--sample multi-setup-oriented-stock`).
2. **`29-off-axis-rotary-and-rotary-fixtures.md`** — Phases 32 + 34 Carvera Air / Makera Z1 4-jaw & 3-jaw `RotaryModule` collision fixtures, `stock_grip_depth` & auto-opening jaws, bidirectional `[4th Axis]` ↔ `[Fixtures]` sync, `"Center WCS on Rotary Axis"`, box-stock circumscribed `StockTop` roughing, off-axis centerline-void lateral probing, `X`/`A`, `Y`/`B`, and `Z`/`C` rotary setups, and part-window vs. holding-stub Tri-Dexel metrology (paired with both `--sample rotary-crankshaft-fixture` and `--sample rotary-b-axis-fixture`).
3. **`30-global-tool-library-auto-presets.md`** — Phase 33 unified Global Tool Library (`All Tools` | `Preferred for <Machine>` | `My Custom Tools` in `default.tools.toml`), 13 built-in workpiece materials (highlighting `epoxy-tooling-board` on `--sample rotary-crankshaft-fixture` and `machinable-wax` on `--sample rotary-b-axis-fixture`), canonical `material_id` & `PresetMatchQuality` (`Matches` / `Family` / `Mismatch`), dynamic `Auto (Derived)` virtual presets (`__auto_material__`), one-click `+ Save Preset`, Machinability Advisor mismatch fix, and live search (paired with `--sample aluminum-6063-deep-bore`).
4. **`31-overhang-safe-milling-and-advanced-cad.md`** — Overhang-safe 3D milling (`avoid_model_overhangs`) & cross-angle `Indexed3Plus1` volumetric Tri-Dexel carryover on the overhanging triple-helix loft, associative 2D sketching on 3D STEP planar faces (`SketchAnchor::PlanarFace`), multi-body STEP body filtering (`Setup::target_bodies`), boss clearing (`PocketBoundaryMode::ClearOutsideSelectedToStock`), and imported 3D fixture collision bodies (`ModelRole::Fixture` + `FixtureKind::ImportedModel`) (paired with `--sample triple-helix-overhang` & `--sample reach-measure-bosses`).
5. **`32-parametric-sketching-3mf-svg.md`** — Authoring parametric Pure-2D sketches from scratch (`Rectangle`, `Circle`, `Slot`, `PointPattern` bolt circles, TrueType outline lettering with counter-islands, and 1-pass Hershey single-line engraving on `--sample nameplate`), unit-aware `.3mf` mesh surfacing (`--sample mesh-3mf-bracket`), and `.svg` `96 DPI` cubic-Bézier biarc vector import (`--sample svg-badge`).
6. **`33-scriptable-cli-project-authoring.md`** — Phase 28 end-to-end headless `chipcutter` CLI authoring, verification, and CI/batch automation across `project`, `setup`, `sketch`, `op`, `keepout`, `tools`, `posts`, `workholding`, `generate`, `measure`, `reach`, `advisor`, `simulate`, and `build` with `--json` contracts and `CHIPCUTTER_CONFIG_DIR` isolation.

---

## Scope & Ownership

- **Files Created:**
  - `docs/tutorials/28-per-setup-orientation-oriented-stock.md`
  - `docs/tutorials/29-off-axis-rotary-and-rotary-fixtures.md`
  - `docs/tutorials/30-global-tool-library-auto-presets.md`
  - `docs/tutorials/31-overhang-safe-milling-and-advanced-cad.md`
  - `docs/tutorials/32-parametric-sketching-3mf-svg.md`
  - `docs/tutorials/33-scriptable-cli-project-authoring.md`
- **Files Updated:**
  - `docs/tutorials/README.md` (add rows `28`–`33` to the Tutorial Curriculum table and add M132's newly checked-in starter assets to the Minimal Tutorial Starter Assets table)
- **Screenshot Paths Referenced:**
  - Every tutorial embeds clean relative links under `../images/tutorials/<nn>-<slug>/<step>-<name>.png` matching the exact capture recipes planned in **Milestone 135** (`scripts/capture_tutorial_screenshots.sh --milestone 135`).
- **New Dependencies:** None (pure documentation milestone).
- **Invariants Preserved:**
  - Every UI label, menu path, tab name, CLI subcommand, flag, and parameter name MUST match the actual shipped codebase (`chip-gui`, `chip-cli`, `chip-cam`, `chip-tools`, `chip-project`).
  - Zero edits to `.rs`, `Cargo.toml`, or `.feature` files during tutorial authoring.
  - Every CLI command snippet in Tutorials `28`–`33` MUST be smoke-tested against the actual `chipcutter` binary before sign-off.

---

## Detailed Tutorial Outlines

### Tutorial 28 — Per-Setup Model Orientation, Oriented Stock, & Multi-Setup Carryover (`docs/tutorials/28-per-setup-orientation-oriented-stock.md`)
- **Starter Sample / Asset:** `--sample multi-setup-oriented-stock` & `docs/tutorials/assets/28-multibody-oriented-block.step`.
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Why rigid orientation belongs on each `Setup` (`Setup.model_transform`) instead of mutating a single project-wide model pose, and when to tilt/rotate raw stock (`Setup.stock_transform`).
  2. **Project Scale vs. Per-Setup Pose:** Clear boundary between Model Inspector (project-level `Scale`, `Model Role`, `Import Units`, plus 1-click legacy-pose migration) and Setup Inspector's **Model Orientation & Placement (This Setup)** card.
  3. **Interactive 3D Orientation & Placement:** Using `Lay Flat on Clicked Face…`, `Align Edge to +X…` / `+Y…`, arbitrary axis/angle rotation, direct `Rx/Ry/Rz`, `Move X/Y/Z`, and quick placement (`Center XY`, `Drop Bottom to Z=0`, `Align Top to Z=0`).
  4. **Oriented Stock & Per-Axis `FixedBox` Alignment:** Configuring `Stock Orientation & Placement` (`Setup.stock_transform`), local-frame rotated stock & OBB `StockBoxPoint` 27-point WCS anchoring, and observing the inline banner when X/Y tilt auto-promotes simulation to volumetric `TriDexel`.
  5. **Independent Op 1 (`G54`) → Op 2 (`G55`) Flip Carryover:** Flipping the exact same STEP solid `180°` in Setup 2 with zero `CadDocument` cloning, carrying over Setup 1's machined Tri-Dexel stock, and inspecting `0 Crashes` / `0 Gouges`.
  6. **Post-Processing:** Posting Setup 1 (`G54`) and Setup 2 (`G55`) cleanly.
  7. **Headless CLI Equivalent:** Exact `chipcutter setup set-model-pose`, `chipcutter transform-model --setup`, `chipcutter setup set-stock --rot-x/--rot-y/--rot-z --rot-axis --rot-angle --move-*`, `simulate --all-setups --engine tri-dexel`, and `build` commands.
- **Planned Screenshots (`docs/images/tutorials/28-per-setup-orientation-oriented-stock/`):**
  - `01-setup-model-orientation.png`, `02-oriented-stock-obb-wcs.png`, `03-op1-tridexel-sim.png`, `04-op2-flipped-carryover.png`.

### Tutorial 29 — Off-Axis 4th-Axis Rotary Machining & Built-In Rotary Fixtures (`docs/tutorials/29-off-axis-rotary-and-rotary-fixtures.md`)
- **Starter Samples / Asset:** `--sample rotary-crankshaft-fixture` (`X`/`A`-axis on Carvera Air in `epoxy-tooling-board`), `--sample rotary-b-axis-fixture` (`Y`/`B`-axis on Makera Z1 in `machinable-wax`), & `docs/tutorials/assets/29-eccentric-crankshaft.stl`.
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Machining eccentric / off-axis parts (like crankshafts and cams) from rectangular box stock on a benchtop 4th-axis rotary (Carvera Air / Makera Z1) with full 3D chuck/tailstock collision protection, plus `Y`-axis (`B`-axis) rotary-unit mounting.
  2. **Configuring `CarveraAir4thAxis` / `MakeraZ14thAxis` 4-Jaw & 3-Jaw Rotary Fixtures:** Adding a `RotaryModule` fixture via `[Fixtures]` or `[4th Axis]` (`Add 4th-Axis Rotary Fixture…`), selecting `FourJaw` vs. `ThreeJaw` and `Forward` vs. `Reverse` stepped jaws, tuning `stock_grip_depth` with auto-opening jaw visualization, toggling removable tailstock & base plate, bidirectional `[4th Axis]` ↔ `[Fixtures]` sync, and `"Center WCS on Rotary Axis"`.
  3. **Box-Stock Holding Stub & Circumscribed `StockTop` Roughing:** Using per-axis `FixedBox` alignment to leave a `-X` chuck stub clear of the machined part window, and understanding Phase 32's circumscribed `StockTop` resolution + box-corner roughing efficiency.
  4. **Off-Axis Centerline-Void Lateral Probing:** Configuring `Simultaneous 4-Axis (X+Y+Z+A)` ball-nose finishing so lateral `Y/X` probing and negative-Z equator clearance finish eccentric crankpins cleanly.
  5. **`X/A`, `Y/B`, & `Z/C` Rotary Axis Setups (`--sample rotary-b-axis-fixture`):** Hands-on walkthrough of `--sample rotary-b-axis-fixture` (`Makera Z1` + `MakeraZ14thAxis` 4-jaw fixture aligned along `YAxis` + `Setup.model_transform` clocking + `B`-word G-code emission), plus guidance for rotary tables along `Z` (`C`-axis).
  6. **Tri-Dexel Part-Window vs. Holding-Stub Metrology:** Why polar `CylindricalStock` warns on centerline-void parts, switching to volumetric `TriDexel`, and reading scoped part-window `RMS`/`In-Tol %` separately from unmachined holding-stub volume, plus `0` Rule 6 `FixtureCollision` verification.
  7. **Headless CLI Equivalent:** `chipcutter workholding add-rotary --preset carvera-air --chuck 4-jaw --jaws forward --tailstock`, `chipcutter workholding add-rotary --preset makera-z1 --axis y --chuck 4-jaw --tailstock`, `chipcutter setup set-rotary`, `simulate --engine tri-dexel --report`, and `build`.
- **Planned Screenshots (`docs/images/tutorials/29-off-axis-rotary-and-rotary-fixtures/`):**
  - `01-rotary-fixture-setup.png`, `02-box-stock-stub-alignment.png`, `03-offaxis-toolpaths.png`, `04-tridexel-part-window-metrology.png`, `05-b-axis-makera-z1-fixture.png`.

### Tutorial 30 — Unified Global Tool Library, 13 Materials, & `Auto (Derived)` Presets (`docs/tutorials/30-global-tool-library-auto-presets.md`)
- **Starter Sample / Asset:** `--sample aluminum-6063-deep-bore` (plus cross-links to `--sample rotary-crankshaft-fixture` for `epoxy-tooling-board` and `--sample rotary-b-axis-fixture` for `machinable-wax`).
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Understanding ChipCutter's Phase 33 Global Tool Library where every tool is usable on every machine while machines designate preferred starter sets—and how physics-derived presets eliminate silent speed/feed mismatches.
  2. **Navigating the Unified Tool Library Manager:** Browsing **`All Tools`**, **`Preferred for <Active Machine>`**, and **`My Custom Tools`** (persisted in `default.tools.toml` without cloning built-in machines), live search, cloning built-in tools to custom, and assigning canonical material presets from the categorized 13-material `ComboBox` (`Aluminum 6063-T5`, `Epoxy / Tooling Board`, `Machinable Wax`, etc.).
  3. **Project Material & Honest Match-Quality Diagnostics:** Inspecting Project Properties' `preset_match_summary` breakdown (`Matches`, `Family`, `Mismatch`) and using **`Apply Matching Presets to Ops`** safely without clobbering manual feed overrides.
  4. **Dynamic `Auto (Derived)` Virtual Presets & `+ Save Preset`:** Selecting **`Auto (Derived from <Project Material>)`** (`__auto_material__`) in Operation Inspector `[Tool]`, watching RPM/feed/stepdown dynamically adapt to machine spindle limits (`carvera-air` 13,000 RPM vs. `milo-v1_5` 24,000 RPM), and materializing a permanent preset via **`+ Save Preset`**.
  5. **Machinability Advisor Mismatch Fix:** Triggering and resolving a preset-material mismatch advisory in one click (`Apply Safe Fix` with atomic Undo) alongside deep helical bore safety (`Inner-Arc Feed Comp` + `Chip-Clear Retract`).
  6. **Machine Switching & Tool Swapping:** Switching from `carvera-air` to `carvera-z1` / `milo-v1_5` via the guided **Switch Machine** dialog while keeping global tools available.
  7. **Headless CLI Equivalent:** `chipcutter tools list --machine carvera-air [--preferred-only]`, `chipcutter tools materials`, `chipcutter tools match-preset --derive-if-mismatch`, `chipcutter tools preset add --material-id ... --derive`, `chipcutter op edit --preset auto`, and `chipcutter validate --physics --json`.
- **Planned Screenshots (`docs/images/tutorials/30-global-tool-library-auto-presets/`):**
  - `01-global-tool-library.png`, `02-project-material-summary.png`, `03-op-tool-auto-derived.png`, `04-advisor-and-simulation.png`.

### Tutorial 31 — Overhang-Safe Milling, Face-Anchored Sketches, Multi-Body Filtering, Boss Clearing, & Imported 3D Fixtures (`docs/tutorials/31-overhang-safe-milling-and-advanced-cad.md`)
- **Starter Samples / Assets:** `--sample triple-helix-overhang` (`31-triple-helix-loft.stl`) and `--sample reach-measure-bosses` (`31-reach-measure-bosses.step` + `31-step-stop-fixture.stl`).
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Five pro-grade CAD/CAM capabilities that unlock real shop parts: overhang protection, cross-angle indexed carryover, face-anchored sketches, multi-body assemblies, boss clearing, and imported 3D fixture models.
  2. **Part A — Overhang-Safe 3D Milling (`avoid_model_overhangs`) & Cross-Angle `Indexed3Plus1`:** Opening `--sample triple-helix-overhang`, inspecting `avoid_model_overhangs` + holder clearance across `0° / 120° / 240°`, and verifying cross-angle Tri-Dexel volumetric stock carryover (`0` gouges on the overhanging blades and shroud lip).
  3. **Part B — Boss Clearing (`ClearOutsideSelectedToStock`):** Opening `--sample reach-measure-bosses`, selecting only the raised central boss loop, and switching `Pocket2D` boundary mode to **`Outside Selected Bosses (To Stock)`** with live 3D boundary preview.
  4. **Part C — Associative 2D Sketches on 3D STEP Faces (`SketchAnchor::PlanarFace`):** Creating/editing a sketch anchored directly to a stepped 3D planar face so its Z height and orientation follow associative STEP reloads (`Ctrl+R`).
  5. **Part D — Multi-Body STEP Target Filtering (`Setup::target_bodies`):** Isolating a single solid body inside a multi-body STEP assembly (cross-referencing `--sample multi-setup-oriented-stock`).
  6. **Part E — Imported 3D Fixtures (`ModelRole::Fixture` + `FixtureKind::ImportedModel`):** Importing an external STL/STEP stop block as `ModelRole::Fixture` (excluded from stock bounds and gouge checks, enforced by Rule 6 `FixtureCollision` and `Auto-Avoid Rapids`).
  7. **Headless CLI Equivalent:** Commands covering `setup set-target-bodies`, `sketch create --anchor-face`, `op add --boundary-mode clear-outside-selected-to-stock`, `op edit --avoid-overhangs true`, `workholding import-fixture`, `simulate --engine tri-dexel`, and `build`.
- **Planned Screenshots (`docs/images/tutorials/31-overhang-safe-milling-and-advanced-cad/`):**
  - `01-triple-helix-overhang-sim.png`, `02-boss-clearing-boundary.png`, `03-planar-face-sketch.png`, `04-imported-fixture-collision-clear.png`.

### Tutorial 32 — Parametric 2D Sketching, Unit-Aware `.3mf` Meshes, & Cubic-Bézier `.svg` Import (`docs/tutorials/32-parametric-sketching-3mf-svg.md`)
- **Starter Samples / Assets:** `--sample nameplate`, `--sample mesh-3mf-bracket` (`08-bracket.3mf`), and `--sample svg-badge` (`13-badge-logo.svg`).
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Building complete CAM jobs without an external 3D CAD package using ChipCutter's parametric 2D sketcher, plus modern `.3mf` mesh and `.svg` vector workflows.
  2. **Part A — Parametric 2D Sketch Authoring (`--sample nameplate`):** Creating `Rectangle` (with corner radius `R10`), `Circle`, `Slot`, and `PointPattern` (6-hole bolt circle), adding **TrueType** outline text (`DejaVuSans-Bold` with automatic counter-islands) and **Hershey** 1-pass single-line engraving, and editing entity parameters live.
  3. **Part B — Unit-Aware `.3mf` Mesh Surfacing (`--sample mesh-3mf-bracket`):** Importing millimeter/inch `.3mf` packages with automatic unit metadata detection, verifying watertightness diagnostics, and running `Adaptive3D` + `Scallop3D`.
  4. **Part C — `.svg` Cubic-Bézier Biarc Import (`--sample svg-badge`):** Importing `96 DPI` (Inkscape/Illustrator) `.svg` artwork with automatic cubic-Bézier-to-biarc fitting, counter-island classification, and true `G2`/`G3` arc G-code output.
  5. **Simulation & Verification:** Heightmap/Tri-Dexel verification across all three workflows (`0` crashes, crisp typography & holding tabs).
  6. **Post-Processing:** Inspecting compact `G2`/`G3` arc output on GRBL & LinuxCNC.
  7. **Headless CLI Equivalent:** `chipcutter project new`, `chipcutter sketch create / add-rect / add-circle / add-pattern / add-text`, `chipcutter import-mesh 08-bracket.3mf`, `chipcutter import-2d 13-badge-logo.svg --svg-dpi 96`, `validate`, `simulate`, and `build`.
- **Planned Screenshots (`docs/images/tutorials/32-parametric-sketching-3mf-svg/`):**
  - `01-parametric-sketch-editor.png`, `02-nameplate-sim.png`, `03-mesh-3mf-bracket-sim.png`, `04-svg-badge-biarcs.png`.

### Tutorial 33 — Scriptable Headless CLI Project Authoring & CI/Batch Automation (`docs/tutorials/33-scriptable-cli-project-authoring.md`)
- **Starter Assets:** Reproducible end-to-end shell script using `chipcutter` alone (no GUI required) with `CHIPCUTTER_CONFIG_DIR` isolation.
- **7-Part Walkthrough:**
  1. **Goal & Concepts:** Using `chipcutter` as a deterministic, scriptable CAM compiler for batch manufacturing, parametric part families, and CI verification pipelines.
  2. **Isolated Config & Project Bootstrapping:** Setting `CHIPCUTTER_CONFIG_DIR` so scripts never touch `$HOME/.config/chipcutter`, creating a project (`project new`, `project set-machine`, `project set-material`), and importing CAD/mesh/vector assets.
  3. **Authoring Setups, Sketches, Keep-Outs, & Workholding:** `setup add/set-stock/set-wcs/set-model-pose/set-rotary`, `sketch create/add-*`, `keepout add`, and `workholding add-vise/add-clamp/add-rotary/plate-flip-wizard`.
  4. **Tooling, Custom Posts, & Operations:** `tools list/add/preset add --derive`, `posts clone/edit`, and `op add/edit/reorder/enable/disable` (including `--preset auto`).
  5. **Headless Metrology, Reach, & Physics Gating:** Parsing `--json` output from `inspect`, `measure`, `reach`, `advisor`, and `validate --strict-physics --json` inside CI shell/Python scripts.
  6. **Volumetric Simulation, Portable `.chipz` Bundles, & Deterministic `build`:** Running `generate --emit-cl`, `simulate --engine tri-dexel --all-setups --report`, `bundle pack`, and `build -o out_gcode` (inspecting `build_summary.json` and exit codes).
  7. **Complete Copy-Pasteable Batch Script:** End-to-end runnable Bash script demonstrating a full project lifecycle from blank directory to verified `.nc`/`.ngc` + `.chipz` bundle.
- **Planned Screenshots / Diagrams (`docs/images/tutorials/33-scriptable-cli-project-authoring/`):**
  - `01-cli-generated-project-in-gui.png` (showing the exact `.chip.toml` authored purely by the Tutorial 33 CLI script opened and simulated in `chip-gui` to prove 100% CLI ↔ GUI interoperability!).

---

## Verification Plan

1. **CLI Command Smoke Tests:** Run every `chipcutter` command snippet introduced in Tutorials `28`–`33` in a scratch directory under `CHIPCUTTER_CONFIG_DIR` to confirm zero typos, zero invalid flags, and exit code `0`.
2. **Link & Asset Audit:**
   - Verify all 6 new tutorials are indexed in `docs/tutorials/README.md` (`00`–`33`) and all new starter assets under `docs/tutorials/assets/` are documented.
   - Confirm `cargo test --locked -p chip-gui --test docs_samples_parity` passes once M135 captures the new tutorial screenshots (or verify relative links excluding pending M135 PNGs during M133, then full pass in M135).
3. **Formatting & Consistency Review:** Verify every new tutorial follows the 7-part structure, uses exact shipped GUI labels (`Setup Inspector → [Stock]`, `Auto (Derived)`, `Makera Z1`, `6-rule` verifier, `13` built-in materials), and contains zero stale pre-Phase-33/34 terminology.
