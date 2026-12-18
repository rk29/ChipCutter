[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 46 — Viewport Transform Gizmo, Multi-Model Placement, & 2D Drawing Group Scaling (Completed — p46-m1–p46-m5)

Delivers two high-impact CAD/CAM preparation capabilities with full core-engine, CLI, MCP, and desktop GUI parity: (1) an upgraded **3D viewport transform gizmo and multi-model placement** workflow featuring `TranslateXZ` / `TranslateYZ` planar handles, selectable pivot modes (part center, bottom-center, WCS origin), live numeric drag delta readout, single-model `G` / `R` / `Esc` discoverability, linear `+X` row, linear `+Y` column (`LinearY`), and 2D grid/row-wrap arrangement, part-to-part alignment, Z grounding, and complete CLI/MCP pose parity; and (2) **whole-drawing 2D group scaling and transformation** so multi-shape imported drawings (mixed `Circle`, `Polyline`, and all seven `SketchEntity` variants) can be scaled, fit to width or height, translated, centered at origin, and rotated together as a single object around their group bounding-box center or origin while preserving relative spacing, regenerating `PlanarVectorRegion`s, and marking dependent operations dirty. Introduces **`17` Phase 46 contextual BDD scenarios** across **`4` new `.feature` files** (with **zero edits** to the `122` pre-existing `.feature` files), promoted cleanly to **`486` Active scenarios** across **`126` `.feature` files** with `100%` 4-driver parity (`in-process`, `cli`, `gui`, `mcp`; `1,559/1,559` executions), `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, `8/8` `honesty_guards.rs` passing, and all `20/20` workspace crates remaining `>= 80.0%` combined line coverage with zero new external Rust dependencies.

---

## Scheduled Capabilities

1. **Viewport Transform Gizmo & Multi-Model Placement (`p46-m1`, `p46-m3`):** Improve model placement workflows—especially when working with multiple models or multi-body STEP assemblies—including an interactive movement/rotation gadget (transform gizmo) directly on the 3D viewport (`TranslateXZ` and `TranslateYZ` planar handles alongside `TranslateXY` and axis/ring handles, live numeric drag delta readout, selectable pivot `[part center | bottom-center | WCS origin]`, and single-model `G` / `R` / `Esc` discoverability), linear `+X` row and 2D grid/row-wrap arrangement, part-to-part alignment (`Bottoms`, `Tops`, `CenterX`, `CenterY`), Z grounding (`Zero`, `StockBottom`, `CustomZ`), and full `chip-project` / `chip-cli` / `chip-mcp` / `chip-gui` parity.
2. **Scale & Transform Imported 2D Drawings as a Single Object (`p46-m2`, `p46-m4`):** When importing a 2D DXF/SVG drawing containing multiple disjoint shapes (mixed `Circle`, `Polyline`, and all seven `SketchEntity` variants), scale, fit-to-dimension (`fit_width_mm` / `fit_height_mm`), translate, center at origin, and rotate the entire drawing together as a single object/group around its group bounding-box center, origin, or custom anchor—preserving relative spacing, clearing stale baked expressions, regenerating `PlanarVectorRegion`s, marking dependent operations dirty, and exposing controls at import time, in Sketch Inspector, CLI, and MCP.
3. **4-Driver BDD Promotion, Honesty Guard Compliance, & Release Gate (`p46-m5`):** Wire and untag all `16` incoming `@ignore` scenarios across all four `BddDriver`s (`InProcess`, `CLI`, `GUI`, `MCP`) with Rule 4 negative assertion tests, verify `honesty_guards.rs` (`8/8` passing, zero allowlist additions, Rules 1–9), refresh `docs/bdd-coverage.json` (`20/20 >= 80%`) and `docs/progression.html`, synchronize specs (`03`, `08`, `10`, `11`, `12`, `13`), and pass the complete `AGENTS.md` §4 verification gate.

---

## Architectural Invariants & Guardrails

- **UI-Agnostic Core & Zero New External Dependencies (`cargo deny check`):** All multi-model arrangement/alignment math lives in `chip-project`, all 2D group bounding-box and entity transform math lives in `chip-sketch`, and both remain strictly free of `egui`/`eframe`/`wgpu` dependencies. Zero new external Rust crates (`0` `unsafe`, `0` `unwrap()`/`expect()` in library crates outside `#[cfg(test)]`).
- **Exact `f64` Geometry & Region Regeneration:** Both 3D placement and 2D group transforms compute strictly in `f64` millimeters with explicit finite/positive-scale validation (`SketchError` / `ProjectError` on `scale <= 0.0`, `NaN`/`Inf`, empty layers, or invalid part targets). 2D group transforms handle all seven `SketchEntity` variants (`Polyline`, `Circle`, `Rectangle`, `Slot`, `RegularPolygon`, `PointPattern`, `Text`), clear stale parametric expressions when baked, call `rebuild_regions`, and invoke `mark_sketch_dependent_ops_dirty`.
- **Single Atomic Undo & Zero Idle Clones:** Viewport gizmo drags preview transiently via `PartTransformGizmoState::preview_pose_for` and commit a single atomic `UndoHistory` snapshot on release; Sketch Inspector group transforms commit a single `"Transform Sketch Layer"` snapshot on `Apply`.
- **Desktop GUI & CLI Hygiene:** Zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in viewport overlays or inspector cards; `<= 1.0 px` 10-frame headless `egui` layout stability on `VectorImportModalState`, `PartPlacementsCard`, and `SketchInspector`; `<= 2,500` LOC ceiling on every touched/new production `.rs` file; preserved Windows CLI stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, `cli_parser_fits_inside_small_windows_stack`).
- **BDD Honesty & Rule 5 Purity:** Zero edits to the `122` pre-existing `.feature` files; all `16` new scenarios live in `4` new `.feature` files; every cross-surface action routes through `BddDriver` (`world.driver`); zero new macro-enum variants or `fn try_*` side-channels (`honesty_guards.rs` `8/8` passing); every new `Then` assertion helper pairs with Rule 4 negative unit tests.

---

## 3-Wave Parallel Execution Topology

Phase 46 executes in **three clean waves**—fanning out Wave 1 core engines (`p46-m1` || `p46-m2`) in parallel across isolated git worktrees, fanning out Wave 2 desktop GUI UX (`p46-m3` || `p46-m4`) in parallel once Wave 1 core APIs land on the phase branch, and converging in Wave 3 (`p46-m5`) on 4-driver BDD promotion, coverage refresh, and the release gate:

```text
main (Phase 46 planning baseline + 4 new .feature files / 16 @ignore scenarios)
 ├── Wave 1 (parallel core engines, 100% disjoint crates/files):
 │    ├── p46-m1 (chip-project, chip-cli, chip-mcp: multi-model arrange/align & pose parity) ──┐
 │    └── p46-m2 (chip-sketch, chip-cli, chip-mcp: 2D drawing group scaling & transforms) ───┘
 │                                                                                           │
 │                                                                                           ▼
 ├── Wave 2 (parallel desktop GUI UX after Wave 1 lands on phase branch):
 │    ├── p46-m3 (chip-gui: 3D gizmo XZ/YZ planes, pivot, HUD delta, single-model & grid) ──┐
 │    └── p46-m4 (chip-gui: VectorImportModal scale/fit/center + SketchInspector Group card) ─┘
 │                                                                                           │
 │                                                                                           ▼
 └── Wave 3 (convergence):
      └── p46-m5 (4-driver BDD promotion of 16 scenarios, honesty_guards, coverage, specs, gate)
```

- **Wave 1 Disjointness (`p46-m1` || `p46-m2`):** `p46-m1` owns `chip-project`, `crates/chip-cli/src/commands/setup/`, and `crates/chip-mcp/src/executor/setups_workholding.rs`, whereas `p46-m2` owns `chip-sketch`, `crates/chip-cli/src/commands/sketch.rs`, and `crates/chip-mcp/src/executor/project_cad.rs` (sharing only lightweight additive schema entries in `tools_schema.rs` and doc updates).
- **Wave 2 Disjointness (`p46-m3` || `p46-m4`):** `p46-m3` owns `viewport/gizmos/part_transform.rs`, `viewport/overlays.rs`, `app/viewport_controller/`, `app/shortcuts.rs`, and `panels/setup_inspector/`, whereas `p46-m4` owns `panels/vector_import_modal.rs` and `panels/sketch_inspector/`.

---

## Quantitative Baseline vs. Targets

| Metric | Verified Post-Phase 45 Baseline (`v0.45.0`) | Phase 46 Target (`p46-m5`) |
|---|---|---|
| Workspace crates / External Rust dependencies | `21` crates (`20` non-BDD + `chip-bdd`) / `0` new external deps | **`21` crates** (`0` new crates, `0` new external deps; dual `cargo deny check` green) |
| Feature files / Active BDD scenarios | `122` files / `469` Active (`0` `@ignore`, `0` `@disabled`) | **`126` files / `486` Active** (`+4` new files, `+17` scenarios, **`0` `@ignore`**, `0` `@disabled`) |
| Existing `.feature` files modified (Rule 5) | `0` | **`0`** (all `122` pre-existing `.feature` files untouched) |
| 4-Driver Parity (`in-process`, `cli`, `gui`, `mcp`) | `1,512 / 1,512` (`0` failed, `0` NYS) | **`100%` passing across all 4 drivers (`0` failed, `0` NYS, `CHIP_BDD_SEEDS=3`)** |
| Workspace crates at `>= 80.0%` combined line coverage | `20 / 20` crates (`80.27%`–`97.59%`) | **`20 / 20` crates `>= 80.0%`** (maintained after Phase 46 additions) |
| Core (18) / All (20) Combined Line & Branch Coverage | `Core 18`: `82.54%` L / `62.59%` B; `All 20`: `83.13%` L / `62.59%` B | **Maintained or improved** (`0` double-counting, `5/5` proofs passing) |
| Static Honesty Guards (`honesty_guards.rs`) | `8 / 8` passing | **`8 / 8` passing** (zero allowlist additions, Rules 1–9 enforced) |
| Production file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` production files `> 2,500` LOC** |

### Phase 46 BDD Feature Files (`4` New Files, `17` Scenarios Total)

| # | `.feature` File | Scenarios | Untagged In | Capability Covered |
|---:|---|---:|---|---|
| 1 | `behavior/setups/multi_model_arrangement_and_pose_parity.feature` | `5` | `p46-m5` | Linear `+X`, Linear `+Y` (`LinearY`), & 2D grid/row-wrap arrangement, part-to-part alignment (`Bottoms`/`Tops`/`CenterX`/`CenterY`), Z grounding, CAD compose cache invalidation, & CLI/MCP pose parity |
| 2 | `behavior/sketches/drawing_group_scaling_and_transform.feature` | `5` | `p46-m5` | Whole-drawing uniform/fit-to-width/fit-to-height scaling, group center/origin rotation & translation across mixed `Circle`/`Polyline`/all 7 `SketchEntity` variants, region rebuild + dirty-op invalidation, & invalid-scale/empty-layer errors |
| 3 | `behavior/gui/viewport_transform_gizmo_and_placement.feature` | `4` | `p46-m5` | Viewport `TranslateXZ`/`TranslateYZ` planar gizmo drags, selectable pivot (`PartCenter`/`BottomCenter`/`WcsOrigin`), live HUD drag delta readout, single-model `G`/`R`/`Esc` discoverability, & Setup Inspector 2D grid/alignment controls |
| 4 | `behavior/gui/drawing_group_scaling_ui.feature` | `3` | `p46-m5` | `VectorImportModalState` live scale/fit/center/rotate + `W x H mm` preview before Commit, & `SketchInspector` Layer / Group Transform card with single atomic `UndoHistory` snapshot (`<= 1.0 px` stability) |

---

## Milestones

### Milestone p46-m1 — Multi-Model Arrangement, Alignment, & CLI/MCP Pose Parity ([`001-multimodel-placement-core.md`](001-multimodel-placement-core.md))
- **`chip-project` Placement Engine (`document.rs` / `placement.rs`):** Add `SetupArrangeMode` (`LinearX`, `LinearY`, `GridXY`), `PartAlignMode` (`Bottoms`, `Tops`, `CenterX`, `CenterY`), `ZGroundMode` (`Zero`, `StockBottom`, `CustomZ(f64)`), `arrange_setup_parts`, and `align_setup_parts` with deterministic ordering, dirty-op & CAD compose cache invalidation, and structured validation of invalid targets/spacing.
- **CLI & MCP Parity (`chip-cli`, `chip-mcp`):** Add `setup arrange-parts` and `setup align-parts` CLI subcommands (updating `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/SKILL.md` while preserving `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and `cli_parser_fits_inside_small_windows_stack`); add `setup_arrange_parts` MCP tool and close parity gaps on `setup_set_model_pose` (`center_xy`, `drop_z0`, `align_top_z0`) and `setup_set_part_pose` (`rot_axis`, `rot_angle_deg`, `y_up_to_z_up`, `lay_flat_face`).

### Milestone p46-m2 — 2D Drawing Group Scaling & Transform Core + CLI/MCP ([`002-drawing-group-scaling-core.md`](002-drawing-group-scaling-core.md))
- **`chip-sketch` Group Transform Engine (`model.rs` / `transform.rs`):** Add `SketchTransformAnchor` (`GroupCenter`, `Origin`, `Custom(f64, f64)`), `SketchTransform2D`, `SketchLayer::bounding_box_2d()`, and `SketchLayer::transform_entities(...)` handling all 7 `SketchEntity` variants (`Polyline`, `Circle`, `Rectangle`, `Slot`, `RegularPolygon`, `PointPattern`, `Text`), clearing stale parametric expressions cleanly when baked, calling `rebuild_regions`, and returning structured `SketchError` on `scale <= 0.0`, non-finite inputs, or empty layers.
- **CLI & MCP Parity (`chip-cli`, `chip-mcp`):** Add `sketch transform` and extend `sketch import-2d` (`--scale`, `--center-origin`, `--rotate`); extend `cad_import_2d` (`scale`, `fit_width_mm`, `fit_height_mm`, `center_origin`, `rotation_deg`) and `sketch_manage` (`action: "transform"` + group bounds readout in `action: "inspect"`), marking dependent ops dirty.

### Milestone p46-m3 — 3D Viewport Transform Gizmo & Multi-Model Placement UX ([`003-viewport-gizmo-and-placement-ui.md`](003-viewport-gizmo-and-placement-ui.md))
- **3D Viewport Gizmo Upgrades (`part_transform.rs`, `viewport/overlays.rs`, `viewport_sync.rs`, `shortcuts.rs`):** Add `GizmoHandle::TranslateXZ` and `GizmoHandle::TranslateYZ` planar handles (projection/drag math, raycast picking, offscreen rendering), `PartGizmoPivotMode` (`PartCenter`, `BottomCenter`, `WcsOrigin`), live numeric drag delta HUD overlay (zero exotic Unicode glyphs), and single-model `G` / `R` / `Esc` discoverability (auto-selecting the sole part when pressing `G`/`R` with `selected_setup_part == None`, and disabling `part_gizmo.enabled` on `Esc`).
- **Setup Inspector Placement UX (`wcs_tab.rs`, `part_placements_card.rs`):** Show compact `3D Gizmo: Off | Move (G) | Rotate (R) | Pivot | Snap` bar even on single-body single-model setups; upgrade `part_placements_card.rs` to call `chip_project::arrange_setup_parts` (`+X` Row vs `2D Grid` + gap + Z ground) and `align_setup_parts` buttons with `<= 1.0 px` 10-frame headless `egui` layout stability.

### Milestone p46-m4 — Vector Import Scale/Fit/Center & Sketch Inspector Group Transform UI ([`004-drawing-group-scaling-ui.md`](004-drawing-group-scaling-ui.md))
- **Vector Import Modal (`vector_import_modal.rs`):** Add `uniform_scale: f64` (`1.0` default), optional `fit_width_mm` / `fit_height_mm`, `center_at_origin: bool`, `rotation_deg: f64`, and live scaled group dimensions preview (`W x H mm`) before Commit with `<= 1.0 px` 10-frame headless `egui` modal stability.
- **Sketch Inspector (`sketch_inspector/mod.rs` + `group_transform_card.rs`):** Add a collapsible **Layer / Group Transform** card showing live group bounding box (`W x H mm`, entity & region count), uniform Scale / Fit-to-Width / Fit-to-Height inputs, `dX`/`dY` move, `Rotate` degrees, `Center at Origin` button, `Apply` with a single atomic `UndoHistory` snapshot (`"Transform Sketch Layer"`), and `mark_sketch_dependent_ops_dirty`.

### Milestone p46-m5 — 4-Driver BDD Parity, Honesty Guards, Coverage Refresh, & Release Gate ([`005-bdd-parity-and-release-gate.md`](005-bdd-parity-and-release-gate.md))
- **4-Driver BDD Promotion (`16` scenarios):** Wire clean parameterized steps across `InProcess`, `CLI`, `GUI`, and `MCP`, add Rule 4 negative assertion unit tests, untag all `16` `@ignore` scenarios across the `4` new `.feature` files, and verify `honesty_guards.rs` (`8/8` passing, zero allowlist additions, Rules 1–9).
- **Coverage, Specs, & Release Gate:** Refresh `docs/bdd-coverage.json` (`20/20 >= 80%`) and `docs/progression.html`, synchronize `specs/{03,08,10,11,12,13}-*.md` and `000-overview.md`, and pass the complete `AGENTS.md` §4 verification gate (`fmt`, `clippy`, `flatpak-portal`, `cargo deny`, `workspace` tests, 4-driver `CHIP_BDD_SEEDS=3` `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, and Python unit/parity checks).

---

## Phase Exit Criteria

- [x] `chip-project` `arrange_setup_parts` (`LinearX`, `LinearY`, `GridXY`), `align_setup_parts` (`Bottoms`, `Tops`, `CenterX`, `CenterY`), and `ZGroundMode` (`Zero`, `StockBottom`, `CustomZ`) are implemented with dirty-op + CAD compose cache invalidation, and `chip-cli` (`setup arrange-parts`, `setup align-parts`) + `chip-mcp` (`setup_arrange_parts`, `setup_set_model_pose`, `setup_set_part_pose`) achieve full parity while preserving Windows CLI stack bounds.
- [x] `chip-sketch` `SketchLayer::bounding_box_2d()` and `SketchLayer::transform_entities(...)` handle all 7 `SketchEntity` variants, clear stale expressions when baked, regenerate `PlanarVectorRegion`s, validate finite/positive scales (`SketchError`), and expose full parity in `chip-cli` (`sketch transform`, `sketch import-2d`) and `chip-mcp` (`cad_import_2d`, `sketch_manage`).
- [x] `chip-gui` 3D viewport gizmo supports `TranslateXZ`/`TranslateYZ` planar handles, `PartGizmoPivotMode` (`PartCenter`, `BottomCenter`, `WcsOrigin`), always-on-top Pass 5B rendering, grazing-angle clamp, live numeric drag delta HUD (zero exotic Unicode glyphs), single-model `G`/`R`/`Esc` discoverability, and `part_placements_card.rs` `+X Row`/`+Y Col`/`2D Grid` (with `Auto` row-width wrapping) + alignment controls with `<= 1.0 px` 10-frame stability.
- [x] `chip-gui` `VectorImportModalState` (scale/fit/center/rotate + live `W x H mm` preview) and `SketchInspector` **Layer / Group Transform** card (single atomic `UndoHistory` snapshot + `mark_sketch_dependent_ops_dirty`) pass `<= 1.0 px` 10-frame headless `egui` layout stability.
- [x] All **`486` Active BDD scenarios** across **`126` `.feature` files** (`+4` new files, `+17` scenarios, **`0` `@ignore`**, `0` `@disabled`, `0` `Not Yet Supported`) pass `100%` across all 4 drivers (`in-process`, `cli`, `gui`, `mcp`; `1,559/1,559` executions) under `--release` `CHIP_BDD_SEEDS=3`, with `0` edits to the `122` pre-existing `.feature` files, `honesty_guards.rs` `8/8` passing, and Rule 4 negative unit tests for every new `Then` helper.
- [x] Live 4-backend LLVM coverage in `docs/bdd-coverage.json` confirms all `20/20` workspace crates remain `>= 80.0%` combined line coverage with `5/5` mathematical deduplication proofs passing, `docs/progression.html` and specs (`03`, `08`, `10`, `11`, `12`, `13`) are synchronized, `0` production files exceed `2,500` LOC, `0` new external Rust dependencies are added, and the full `AGENTS.md` §4 release gate passes cleanly.
