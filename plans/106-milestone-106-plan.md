# Milestone 106 Implementation Plan — Parametric Modular Fixture Plate Library, Grid-Snapped Pins & Clamps

## Goal

Introduce first-class **parametric modular fixture plates** (SMW `20 mm`, `1/2"`, `1"`, micro `10 mm`, and custom grids) with grid-snapped precision dowel pins and low-profile bolt-down clamps in `chip-cam` and `chip-project`, generating watertight 3D collision solids and 2D keep-out footprints that automatically participate in full-assembly collision checking, rapid lifting, and validation—with zero breaking changes to `schema_version = 3` projects.

---

## Proposed Changes

### 1. Parametric Modular Fixture Plate Data Model (`crates/chip-cam/src/workholding/model.rs`)
- **Plate Preset Catalog (`FixturePlatePreset`):**
  - `SmwMetric20mm` — `20.0 mm` pitch alternating M6 threaded + `Ø6.0 mm` reamed dowel grid (`300 × 200 × 12.7 mm` default slab).
  - `SmwImperialHalfInch` — `0.500"` (`12.7 mm`) pitch alternating `1/4-20` threaded + `Ø1/4"` (`6.35 mm`) reamed dowel grid.
  - `SmwImperialOneInch` — `1.000"` (`25.4 mm`) pitch alternating `1/4-20` / `3/8-16` threaded + `Ø1/4"` reamed dowel grid.
  - `SmwMicro10mm` — `10.0 mm` pitch alternating M4 threaded + `Ø3.0 mm` reamed dowel grid.
  - `Custom` — user-specified `grid_pitch`, `hole_pattern`, `threaded_hole_dia`, `dowel_hole_dia`, and plate dimensions.
- **Grid & Hardware Primitives:**
  - `FixtureGridPattern`: `AlternatingCheckerboard` (even `col + row` = threaded, odd `col + row` = reamed dowel; configurable parity), `AllCombinedThreadedAndDowel`, `RowsAlternating`.
  - `FixtureGridHoleKind`: `Threaded`, `ReamedDowel`, `CombinedThreadedAndDowel`.
  - `GridCoord { col: i32, row: i32 }` — deterministic integer grid coordinate relative to the plate's grid origin `(0, 0)`.
  - `FixturePlatePin`: `{ id: String, name: String, grid: GridCoord, diameter: ParamLength, protrusion: ParamLength, is_reference_datum: bool }`.
  - `FixturePlateClamp`: `{ id: String, name: String, bolt_grid: GridCoord, yaw_deg: f64, strap_length: ParamLength, strap_width: ParamLength, strap_height: ParamLength, nose_overhang: ParamLength, bolt_diameter: ParamLength, bolt_head_height: ParamLength }`.
- **Extend `FixtureKind` (`#[serde(tag = "type", rename_all = "snake_case")]`):**
  - Add `FixtureKind::FixturePlate { preset: FixturePlatePreset, grid_pitch: ParamLength, origin_xy_wcs: [ParamLength; 2], z_top_ref: FixtureZRef, z_offset: ParamLength, plate_width_x: ParamLength, plate_depth_y: ParamLength, plate_thickness: ParamLength, hole_pattern: FixtureGridPattern, threaded_hole_dia: ParamLength, dowel_hole_dia: ParamLength, #[serde(default)] pins: Vec<FixturePlatePin>, #[serde(default)] clamps: Vec<FixturePlateClamp> }`.
  - Implement `FixtureBody::default_fixture_plate(preset)`, `default_color_rgba`, `short_badge` (`"Plate"`), `label`, and `reevaluate` (re-evaluating all `ParamLength` expressions cleanly).
- **Deterministic Grid Math & Slot Validation Helpers (`crates/chip-cam/src/workholding/plate_grid.rs`):**
  - `grid_coord_to_xy_mm(origin_xy_mm, pitch_mm, coord) -> DVec2`
  - `snap_xy_to_grid(origin_xy_mm, pitch_mm, xy_mm) -> GridCoord`
  - `hole_kind_at(pattern, coord) -> FixtureGridHoleKind`
  - `nearest_grid_coord_of_kind(origin_xy_mm, pitch_mm, pattern, xy_mm, required_kind, bounds_half_xy) -> Option<GridCoord>`
  - `enumerate_plate_grid_holes(...) -> Vec<FixturePlateGridHole>` (for viewport grid rendering and wizard slot search)
  - `validate_fixture_plate_slots(...) -> Vec<FixturePlateSlotIssue>` (flags pins on non-reamed holes, clamps on non-threaded holes, out-of-plate coordinates, and duplicate pin/clamp collisions on the same grid coordinate).

### 2. Watertight 3D Solids, Collision Checking, & Keep-Out Projection (`crates/chip-cam/src/workholding/mesh_gen.rs`, `fixture_avoidance/`)
- **Extend `resolve_fixture_body` & `MeshBuilder`:**
  - Build watertight, outward-oriented meshes for `FixtureKind::FixturePlate`:
    - Plate slab (`z_top - thickness .. z_top`) with `is_spoilboard = false` and optional user `allowed_overcut` (default `0.0 mm` so rapid/cutting into aluminum fixture plates is always flagged as a critical `FixtureCollision`!).
    - Raised cylindrical dowel pins (`push_cylinder_z` from `z_top` to `z_top + protrusion` at each snapped pin's `(x, y)`).
    - Oriented low-profile bolt-down clamps (`push_oriented_box` for the clamp strap + `push_cylinder_z` for the bolt head at each snapped clamp's `bolt_grid` and `yaw_deg`).
  - Keep grid-hole visuals separate from the collision `TriMesh3D` (`FixturePlateGridOverlay` metadata on `ResolvedFixtureSolid` or dedicated helper) so the `FlatBvh` stays lean and fast without thousands of tiny hole cylinders.
- **2D Keep-Out & Rapid Routing (`crates/chip-cam/src/fixture_avoidance/`):**
  - Emit accurate `footprint_2d` regions for raised pins and bolt-down clamps so `resolve_avoid_region_2d` automatically keeps facing/pocket/contour passes clear of pins and clamps when linked as avoid regions, and `route_toolpath_around_fixtures` lifts `G0` rapids safely over pin/clamp tops.
  - Ensure plate slab below `stock_z_min` does not falsely block XY 2D projections at cutting heights above `z_top` (already governed by Z-slab overlap filtering in `resolve_avoid_region_2d`—add explicit tests verifying pins/clamps protrude into the Z cutting band while the plate slab below `z_top` stays out of higher Z bands).

### 3. Project Mutations, Validation, & Cache Hashing (`crates/chip-project/src/`)
- **`mutations.rs`:**
  - Add `QuickFixturePreset::FixturePlate(FixturePlatePreset)` and `add_fixture_plate_in_setup`, `add_plate_dowel_pin`, `update_plate_dowel_pin`, `add_plate_clamp`, `update_plate_clamp`, `remove_plate_hardware` helpers (automatically snapping to the nearest valid reamed/threaded hole when requested and enforcing single `is_reference_datum` uniqueness per fixture plate).
- **`validation.rs`:**
  - Validate `FixtureKind::FixturePlate` in `validate_project`: report `ValidationSeverity::Error` if a pin/clamp occupies an incompatible grid hole or duplicate slot, and `ValidationSeverity::Warning` if a pin/clamp lies outside the plate footprint.
- **`cache.rs`:**
  - Verify `compute_operation_input_hash` invalidates cached toolpaths whenever plate pins, clamps, or plate Z elevation change.

---

## Verification Plan

- Unit tests in `crates/chip-cam/src/workholding/`:
  - Exact grid coordinate math and snapping across `SmwMetric20mm`, `SmwImperialHalfInch`, `SmwImperialOneInch`, `SmwMicro10mm`, and `Custom`.
  - Slot validation rejecting pins on threaded-only holes, clamps on reamed-only holes, duplicate occupancy, and out-of-bounds slots.
  - Watertight manifold mesh check (positive signed volume, zero open boundary edges) for a plate with 2 dowel pins + 2 bolt-down clamps.
  - Full-assembly collision test (`check_segments_fixture_collisions_par`) and rapid-lift test (`route_toolpath_around_fixtures`) catching flute/shank/holder contact against raised pins, clamp straps, and plate top face.
  - 2D keep-out projection test (`resolve_avoid_region_2d`) confirming raised pins/clamps are avoided in Z-overlapping passes without the sub-stock plate slab blocking upper cutting passes.
- Unit tests in `crates/chip-project`:
  - `.chip.toml` round-trip serialization preserving `schema_version = 3` and zero diff on existing projects without fixture plates.
  - Validation diagnostics for invalid plate pin/clamp placements.
- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --release --locked -p chip-cam -p chip-sim -p chip-project`
