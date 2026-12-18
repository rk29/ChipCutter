# Milestone p46-m2 Implementation Plan — 2D Drawing Group Scaling & Transform Core + CLI/MCP

## Goal

Enable entire imported 2D drawings (containing multiple disjoint shapes across mixed `Circle`, `Polyline`, and all seven `SketchEntity` variants) to be measured, scaled uniformly or fit to a target width/height, translated, centered at the origin, and rotated together as a single cohesive object/group in `chip-sketch`, with full `chip-cli` and `chip-mcp` parity. Preserve relative spacing between all shapes, clear stale parametric expressions when baked, regenerate `PlanarVectorRegion`s, and mark dependent CAM operations dirty.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-46-m2` / `../ChipCutter-wt-p46-m2`
- **Crates & Files Owned:**
  - `crates/chip-sketch/src/`:
    - `transform.rs` (new submodule re-exported from `lib.rs` and wired into `model.rs` so `model.rs` stays compact) — define `SketchTransformAnchor`, `SketchTransform2D`, `SketchLayer::bounding_box_2d()`, and `SketchLayer::transform_entities(...)`.
    - `lib.rs` / `model.rs` — re-export public transform types and wire `SketchLayer` methods.
  - `crates/chip-cli/src/commands/sketch.rs` (and `crates/chip-cli/src/commands/` args/tests if split):
    - Add `sketch transform` (`--scale`, `--fit-width`, `--fit-height`, `--dx`, `--dy`, `--rotate`, `--anchor`, `--center-origin`, `--json`).
    - Extend `sketch import-2d` with `--scale`, `--center-origin`, and `--rotate` applied atomically at import time.
    - Update `docs/cli-reference.{md,html}` and `skills/chipcutter-cli/SKILL.md` for the new/extended sketch flags.
  - `crates/chip-mcp/src/`:
    - `catalog/tools_schema.rs` — extend `cad_import_2d` (`scale`, `fit_width_mm`, `fit_height_mm`, `center_origin`, `rotation_deg`) and `sketch_manage` (`action: "transform"`, plus group bounds readout in `action: "inspect"`).
    - `executor/project_cad.rs` — implement `cad_import_2d` group transform options, `sketch_manage` `"transform"` action, and `"inspect"` group `bounding_box_2d` fields, invoking `mark_sketch_dependent_ops_dirty`.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - `chip-sketch`, `chip-cli`, and `chip-mcp` remain strictly free of `egui`/`eframe`/`wgpu`.
  - All transforms compute in `f64` millimeters with explicit validation (`SketchError` on `scale <= 0.0`, non-finite scale/angle/translation, conflicting or non-positive `fit_width_mm`/`fit_height_mm`, or empty `SketchLayer`).
  - `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and `cli_parser_fits_inside_small_windows_stack` remain green.
  - Every touched or created `.rs` file remains `<= 2,500` LOC.

---

## Proposed Design

### 1. `chip-sketch` Whole-Drawing Group Transform (`crates/chip-sketch/src/transform.rs`)

1. **Public Types:**
   - `SketchTransformAnchor`:
     - `GroupCenter` — center of `SketchLayer::bounding_box_2d()`.
     - `Origin` — `(0.0, 0.0)`.
     - `Custom(f64, f64)` — explicit `(x_mm, y_mm)` pivot.
   - `SketchTransform2D`:
     - `scale_xy: (f64, f64)` (default `(1.0, 1.0)`; uniform scale sets `(s, s)`).
     - `fit_width_mm: Option<f64>` and `fit_height_mm: Option<f64>` (resolved against `bounding_box_2d()` to derive uniform scale when provided).
     - `rotation_deg: f64` (default `0.0`).
     - `translate_mm: (f64, f64)` (default `(0.0, 0.0)`).
     - `center_at_origin: bool` (if `true`, translates post-scale/rotate group bounding-box center to `(0.0, 0.0)` before applying `translate_mm`).
     - `anchor: SketchTransformAnchor` (default `GroupCenter`).
2. **Group Bounding Box (`SketchLayer::bounding_box_2d(&self) -> Option<Aabb2>`):**
   - Computes the exact `f64` 2D bounding box across all entities in the layer (`Polyline` vertices/bulge arcs, `Circle`, `Rectangle`, `Slot`, `RegularPolygon`, `PointPattern`, `Text`), returning `None` if the layer has no geometric extent.
3. **Uniform Handling of All 7 `SketchEntity` Variants (`SketchLayer::transform_entities`):**
   - Validate all numeric inputs (`is_finite()`, `scale > 0.0`, `fit_width_mm > 0.0`, `fit_height_mm > 0.0`) and return structured `SketchError` on empty layers or invalid parameters.
   - Transform each entity around `anchor` (scale → rotate → translate / center-at-origin):
     - `Polyline`: transform every vertex `(x, y)` and preserve `bulge` on uniform scale (or re-approximate/scale bulge cleanly on non-uniform scale).
     - `Circle`: transform center `(cx, cy)` and scale `radius` (converting to `ArcPolyline2D` / `Polyline` only if non-uniform `scale_xy` has `sx != sy`).
     - `Rectangle`: transform center, scale `width`/`height`, add `rotation_deg` to `angle_deg`, and clear stale parametric expressions when baked.
     - `Slot`: transform center, scale `length`/`width`, add `rotation_deg`, clear stale expressions.
     - `RegularPolygon`: transform center, scale `radius`, add `rotation_deg`, clear stale expressions.
     - `PointPattern`: transform every point `(x, y)` (or pattern origin/pitch) around `anchor`, clear stale expressions.
     - `Text`: transform anchor position, scale `height_mm` / `tracking`, add `rotation_deg`.
   - Call `self.rebuild_regions(custom_fonts)` after transforming all entities so `PlanarVectorRegion` outer/island loops are immediately up to date.

### 2. `chip-cli` Sketch Transform & Import Flags (`crates/chip-cli/src/commands/sketch.rs`)

- **`chipcutter sketch transform`:**
  - Accepts `--project`, `--sketch <ID_OR_NAME>`, `--scale <F64>`, `--fit-width <MM>`, `--fit-height <MM>`, `--dx <MM>`, `--dy <MM>`, `--rotate <DEG>`, `--anchor <group-center|origin>`, `--center-origin`, `--json`.
  - Calls `SketchLayer::transform_entities(...)`, calls `mark_sketch_dependent_ops_dirty`, and emits updated `width_mm`, `height_mm`, `min_xy`, `max_xy`, `entity_count`, and `region_count`.
- **`chipcutter sketch import-2d`:**
  - Adds `--scale <F64>`, `--center-origin`, and `--rotate <DEG>` applied immediately after DXF/SVG import before saving the project.

### 3. `chip-mcp` Schema & Executor Parity

- **`cad_import_2d`:** Add optional `scale`, `fit_width_mm`, `fit_height_mm`, `center_origin`, and `rotation_deg` parameters; apply `SketchTransform2D` after import and return the resulting group `bounding_box_2d` in the JSON response.
- **`sketch_manage`:**
  - Add `action: "transform"` accepting `scale`, `scale_x`, `scale_y`, `fit_width_mm`, `fit_height_mm`, `dx_mm`, `dy_mm`, `rotation_deg`, `anchor` (`group_center` | `origin`), and `center_origin`, calling `mark_sketch_dependent_ops_dirty`.
  - Extend `action: "inspect"` to include `bounding_box_2d` (`min_x`, `min_y`, `max_x`, `max_y`, `width_mm`, `height_mm`) for the sketch layer.

---

## BDD Scenarios Prepared

- Prepares the core engine, CLI, and MCP surface for `behavior/sketches/drawing_group_scaling_and_transform.feature` (`5` scenarios, untagged in `p46-m5`).

---

## Verification Plan

1. **Core, CLI, & MCP Unit Tests:**
   - `cargo test --locked -p chip-sketch` (covering all 7 `SketchEntity` variants, mixed `Circle`+`Polyline` spacing preservation, `rebuild_regions`, and `SketchError` negative cases)
   - `cargo test --locked -p chip-cli`
   - `cargo test --locked -p chip-mcp`
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-sketch -p chip-cli -p chip-mcp --all-targets -- -D warnings`
3. **File Size Check:**
   - Confirm `transform.rs`, `model.rs`, `sketch.rs`, `project_cad.rs`, and `tools_schema.rs` are all `<= 2,500` LOC.
