# Milestone 141 Implementation Plan — Workholding Core: V-Blocks, Inception Machines Low Profile Vise, Machinist Parallels, & 1-2-3 Blocks

## Goal

Deliver the core UI-agnostic workholding geometry, seating math, collision solids, validation rules, and project mutations for Backlog items **4.5** (*V-Block Workholding Fixtures*), **4.6** (*Inception Machines Low Profile Vise*), and **4.7** (*Machinist Parallels & 1-2-3 Block Workholding Support*) across `chip-cam` and `chip-project`—producing strictly watertight, outward-oriented `f64` Setup-WCS `TriMesh3D` + `FlatBvh` solids, exact 2D XY keep-out footprints, full Rule 6 `FixtureCollision` & `auto_avoid_fixtures_on_rapids` protection, and `SoftJawBoltPattern::InceptionLowProfile` soft-jaw support while preserving `schema_version = 3` backward compatibility and zero new dependencies.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-cam`:
    - `crates/chip-cam/src/workholding/model.rs` — add `VisePreset` (`Generic`, `InceptionLowProfile`), `InceptionJawMode` (`Serrated`, `StepSmooth3mm`), backward-compatible optional fields on `FixtureKind::ViseJaws`, `VBlockAxis`, `VBlockStockProfile`, `VBlockSeatMode`, `VBlockSpec`, `ParallelsPreset`, `ParallelsSpec`, `Block123Standard`, `Block123Orientation`, `Block123Layout`, `SetupBlock123Spec`, new `FixtureKind` variants (`VBlock(Box<VBlockSpec>)`, `ParallelsPair(Box<ParallelsSpec>)`, `SetupBlock123(Box<SetupBlock123Spec>)`), `FixtureBody` default constructors (`default_vise_preset`, `default_vblock`, `default_parallels`, `default_block_123`), `short_badge`, `label`, `default_color_rgba`, and `reevaluate` implementations
    - `crates/chip-cam/src/workholding/mesh_gen.rs` — generate watertight outward-oriented `TriMesh3D` solids and exact 2D XY `RegionSet2D` keep-out footprints in `resolve_fixture_body_for_stock` for:
      - `VisePreset::InceptionLowProfile` (210 mm low-profile vise base body, 35 mm total body height, 75 mm jaw width, 20 mm jaw height, reversible serrated flush face or 3.0 mm step smooth shelf, optional M6 mounting flange ears on 75–100 mm pitch)
      - `FixtureKind::VBlock` (prismatic V-groove block cheeks with exact analytic round-bar / square-on-diamond stock seating math + optional overhead strap/bridge clamp & clamping screw tower)
      - `FixtureKind::ParallelsPair` (matched twin parallel bars auto-spaced to stock width or active vise inner jaw faces with computed stock Z-elevation helper)
      - `FixtureKind::SetupBlock123` (imperial `1" × 2" × 3"` = `25.4 × 50.8 × 76.2 mm` or metric `25 × 50 × 75 mm` solid blocks in `Flat1Up`, `OnEdge2Up`, or `Standing3Up` orientation as `Single`, `RiserPair`, or `EndStop`)
    - `crates/chip-cam/src/workholding/mod.rs` — re-export all new workholding types and add comprehensive unit tests asserting `assert_watertight_outward_solid`, exact AABB bounds, raycast hits/misses (including open V-groove cavity and clear space between parallels), and `footprint_2d` containment
    - `crates/chip-cam/src/lib.rs` — re-export new workholding types at crate root
  - `chip-project`:
    - `crates/chip-project/src/wizards/mod.rs` & `crates/chip-project/src/wizards/soft_jaw_mesh.rs` — add `SoftJawBoltPattern::InceptionLowProfile` (75 mm jaw width low-profile bolt spacing + counterbored M5/M6 mounting pattern)
    - `crates/chip-project/src/mutations.rs` — extend `QuickFixturePreset` (`VisePreset(VisePreset)`, `VBlock`, `ParallelsPair`, `SetupBlock123`) and add convenience helpers (`add_vise_preset_in_setup`, `add_vblock_fixture_in_setup`, `add_parallels_fixture_in_setup`, `add_block123_fixture_in_setup`) with unique fixture ID generation and `Dirty` invalidation
    - `crates/chip-project/src/validation.rs` — validate new fixture parameters and physical envelopes (Inception vise `128 mm` max jaw opening vs. stock span, V-block angle & groove-depth bounds, parallels spacing & through-cut clearance, 1-2-3 block layout bounds, and safe-rapid Z travel checks)
    - `crates/chip-project/src/lib.rs` — re-export new mutation helpers
    - `crates/chip-project/tests/workholding_e2e.rs` — add end-to-end CAM generation (`auto_avoid_fixtures_on_rapids`) + `chip-sim` Rule 6 `FixtureCollision` integration tests for V-blocks, Inception Machines Low Profile Vise, machinist parallels, and 1-2-3 blocks, plus `.chip.toml` `schema_version = 3` serde round-trip tests
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates (`chip-cam`, `chip-project`).
  - Strictly UI-agnostic core crates (zero `egui`/`wgpu` dependencies).
  - Canonical `f64` millimeter internal math; named epsilon guards from `chip-math`.
  - Lossless `schema_version = 3` backward compatibility: all new fields on `FixtureKind::ViseJaws` carry `#[serde(default, skip_serializing_if = "...")]` so pre-Phase-37 `.chip.toml` files deserialize identically and re-serialize with zero unwanted diffs.
  - Byte-for-byte parity on all existing `v1`–`v4` golden G-code snapshots.
  - Zero edits to existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Inception Machines Low Profile Vise (`VisePreset::InceptionLowProfile`, Backlog 4.6)
- Extend `crates/chip-cam/src/workholding/model.rs`:
  - Add `VisePreset`:
    - `Generic` *(default — preserves existing 100 mm / 4 in Kurt-style vise behavior 100% identically)*
    - `InceptionLowProfile` — models the **Inception Machines Low Profile Vise** (`https://west3d.com/products/inception-machines-low-profile-vice`):
      - Overall body envelope: `body_length = 210.0 mm`, `body_height = 35.0 mm` (low-profile desktop CNC clearance)
      - Jaws: `jaw_width = 75.0 mm`, `jaw_height = 20.0 mm`, `jaw_thickness = 14.0 mm`, `max_jaw_opening = 128.0 mm`
      - Reversible jaw modes (`InceptionJawMode`):
        - `Serrated` *(default)*: flat serrated vertical gripping face (`step_shelf_depth = 0.0`, `step_shelf_height = 0.0`, default `grip_depth = 6.0 mm`)
        - `StepSmooth3mm`: reversed smooth jaws featuring the built-in `3.0 mm` step shelf (`step_shelf_depth = 3.0 mm`, `step_shelf_height = 3.0 mm`, default `grip_depth = 3.0 mm`)
      - M6 mounting footprint compatibility across `75–100 mm` wasteboard/fixture-plate grids (`mounting_grid_spacing_mm` metadata for validation & inspector readout).
  - Add backward-compatible fields to `FixtureKind::ViseJaws`:
    - `#[serde(default, skip_serializing_if = "VisePreset::is_generic")] pub preset: VisePreset`
    - `#[serde(default, skip_serializing_if = "InceptionJawMode::is_default")] pub jaw_mode: InceptionJawMode`
    - `#[serde(default, skip_serializing_if = "std::ops::Not::not")] pub include_vise_body: bool`
    - `#[serde(default = "default_zero_length", skip_serializing_if = "is_zero_param_length")] pub body_length: ParamLength`
    - `#[serde(default = "default_zero_length", skip_serializing_if = "is_zero_param_length")] pub body_height: ParamLength`
    - `#[serde(default = "default_zero_length", skip_serializing_if = "is_zero_param_length")] pub max_jaw_opening: ParamLength`
  - Add `FixtureBody::default_inception_low_profile_vise(id, name, jaw_mode)` and `FixtureKind::apply_vise_preset(...)`.
  - In `mesh_gen.rs`, when `include_vise_body` is `true` (enabled by default for `InceptionLowProfile`), emit the watertight low-profile vise base bed (`210 × 75 × 15 mm` beneath the `20 mm` jaws so total body+jaw height is `35 mm`, seated cleanly beneath stock/jaw bottoms) alongside fixed & movable jaws (and `3.0 mm` step shelf when `StepSmooth3mm` is active).
  - Add `SoftJawBoltPattern::InceptionLowProfile` to `crates/chip-project/src/wizards/mod.rs` (`50.0 mm` M6 twin-bolt low-profile spacing tuned for `75 mm`-wide Inception jaws, `6.5 mm` thru / `11.0 mm` counterbore / `6.0 mm` cbore depth / `10.0 mm` bottom height) and wire it into `soft_jaw_mesh.rs`.

### 2. Parametric V-Block Workholding Fixtures (`FixtureKind::VBlock`, Backlog 4.5)
- Add `VBlockAxis::{X, Y}`, `VBlockStockProfile::{RoundBar, SquareOnDiamond}`, `VBlockSeatMode::{AutoSeatStock, ExplicitZ}`, and `VBlockSpec`:
  - `axis: VBlockAxis` *(default `X` — V-groove runs along WCS X)*
  - `v_angle_deg: f64` *(default `90.0` deg; validated in `[30.0, 150.0]`)*
  - `block_width: ParamLength` *(default `50.0 mm`, transverse to groove)*
  - `block_length: ParamLength` *(default `60.0 mm`, along groove)*
  - `block_height: ParamLength` *(default `40.0 mm`)*
  - `groove_depth: ParamLength` *(default `18.0 mm`, strictly `< block_height - 4.0 mm`)*
  - `stock_profile: VBlockStockProfile` *(auto-detects cylindrical vs box stock when seating)*
  - `seat_mode: VBlockSeatMode` (`AutoSeatStock` computes exact V-vertex Z so a round bar of radius $R$ seats tangent to both V-walls at center height $h_c = R / \sin(\theta / 2)$ above the V-vertex, and a square-on-diamond bar of width $w$ seats cleanly with diagonal apex in the groove; `ExplicitZ` places top of block at `z_ref + z_offset`)
  - `center_offset_xy: [ParamLength; 2]`, `z_ref: FixtureZRef`, `z_offset: ParamLength`
  - Optional overhead bridge / strap clamp (`include_bridge_clamp: bool`, `bridge_width: ParamLength`, `bridge_thickness: ParamLength`, `clamp_clearance_above_stock: ParamLength`, `clamp_screw_diameter: ParamLength`, `clamp_screw_height: ParamLength`).
- In `mesh_gen.rs`, build the V-block solid from a closed 2D polygonal cross-section extruded along `axis` with exact outward-oriented end caps (no T-junctions, strictly manifold) plus optional side yoke legs, top bridge bar, and clamping screw cylinder so `assert_watertight_outward_solid` passes for every `v_angle_deg` and axis orientation.

### 3. Machinist Parallels & 1-2-3 Setup Blocks (`ParallelsPair` & `SetupBlock123`, Backlog 4.7)
- **Machinist Parallels (`FixtureKind::ParallelsPair(Box<ParallelsSpec>)`):**
  - `ParallelsPreset::{ThinEighthInch, Thin3mm, HeavyQuarterInch, Heavy6mm, Custom}`:
    - `ThinEighthInch`: `3.175 mm` (`1/8"`) thick × `25.4 mm` (`1"`) high × `152.4 mm` (`6"`) long
    - `Thin3mm`: `3.0 mm` thick × `24.0 mm` high × `150.0 mm` long
    - `HeavyQuarterInch`: `6.35 mm` (`1/4"`) thick × `25.4 mm` (`1"`) high × `152.4 mm` (`6"`) long
    - `Heavy6mm`: `6.0 mm` thick × `24.0 mm` high × `150.0 mm` long
  - Fields: `preset`, `clamp_axis: ViseClampAxis`, `parallel_width`, `parallel_height`, `parallel_length`, `auto_space_to_stock: bool` (defaults `true` — aligns outer faces flush with stock clamping faces or active `ViseJaws` inner jaw faces, leaving an open central through-cut channel between the two bars), `explicit_spacing: ParamLength` (used when `!auto_space_to_stock`), `z_top_ref: FixtureZRef` (`StockBottom` default), `z_offset`, `center_offset_along_bar`.
  - Expose `ParallelsSpec::resolved_elevation_summary(&self, stock: &ResolvedStockGeometry) -> ParallelsElevationSummary` reporting `stock_bottom_z_wcs_mm`, `bed_z_wcs_mm` (`stock_bottom_z - parallel_height`), `clear_channel_width_mm`, and `through_cut_clearance_mm` (used by validation and GUI Fixtures tab).
- **1-2-3 Setup Blocks (`FixtureKind::SetupBlock123(Box<SetupBlock123Spec>)`):**
  - `Block123Standard::{Imperial123, Metric255075}` (`(25.4, 50.8, 76.2)` mm vs `(25.0, 50.0, 75.0)` mm).
  - `Block123Orientation::{Flat1Up, OnEdge2Up, Standing3Up}` mapping `(dim_x, dim_y, dim_z)` cleanly:
    - `Flat1Up`: `76.2 × 50.8 × 25.4 mm` (`75 × 50 × 25 mm` metric) — `1"` / `25 mm` riser height
    - `OnEdge2Up`: `76.2 × 25.4 × 50.8 mm` (`75 × 25 × 50 mm` metric) — `2"` / `50 mm` height
    - `Standing3Up`: `50.8 × 25.4 × 76.2 mm` (`50 × 25 × 75 mm` metric) — `3"` / `75 mm` height
  - `Block123Layout::{Single, RiserPair, EndStop}`:
    - `Single`: one block centered at `anchor_xy`, rotated by `yaw_deg`, top (or bottom for `EndStop`) referenced to `z_ref + z_offset`.
    - `RiserPair`: two matched blocks spaced symmetrically (`±0.5 * pair_spacing` along local Y/X or auto-spanned under stock ends) beneath `StockBottom` for clean elevated clamping and through-drilling clearance.
    - `EndStop`: single block positioned flush against a stock edge (`StockBottom` bottom datum so the block rises vertically alongside the stock as a repeatable X/Y work stop).
  - All generated box solids are strictly watertight, outward-oriented, and carry exact 2D XY `RegionSet2D` keep-out footprints.

### 4. Project Validation, Rapid Avoidance, & Rule 6 Verification (`chip-project`)
- Add fixture validation checks in `crates/chip-project/src/validation.rs`:
  - `ViseJaws`: report a validation **error** when `max_jaw_opening > 0` and stock clamping span exceeds `max_jaw_opening + 1e-4` (catching oversized blanks on the `128 mm` Inception Low Profile Vise); error on non-positive dimensions.
  - `VBlock`: error on `v_angle_deg` outside `[30.0, 150.0]`, non-positive dims, or `groove_depth >= block_height - 1.0`.
  - `ParallelsPair`: error on non-positive dims; warn when the twin parallel bars overlap each other (`clear_channel_width_mm <= 0.0`).
  - `SetupBlock123`: error on non-finite `yaw_deg` or non-positive `pair_spacing` when `RiserPair`.
- Verify `auto_avoid_fixtures_on_rapids` automatically lifts `G0` rapid transitions over V-block bridge clamps, Inception vise jaws, and 1-2-3 end stops, and `chip-sim` reports Rule 6 `FixtureCollision` when an intentional cutting move encroaches into any of the new fixture solids.

---

## BDD Scenarios Planned

- **Untags in M141:** None (`0` untagged yet — M141 builds the UI-agnostic `chip-cam` / `chip-project` workholding core, validation rules, and physics tests backing all 5 planned `@ignore` scenarios in `behavior/setups/expanded_workholding_fixtures.feature`; those 5 scenarios remain `@ignore` until CLI/MCP/GUI parity is wired and untagged in **M142**).

---

## Verification Plan

1. **Unit & Watertight Geometry Tests (`chip-cam`):**
   - `cargo test --locked -p chip-cam workholding`
2. **Validation, Soft-Jaw, & Rule 6 E2E Tests (`chip-project`):**
   - `cargo test --locked -p chip-project --test workholding_e2e`
   - `cargo test --locked -p chip-project`
3. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
