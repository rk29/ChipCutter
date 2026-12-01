# Milestone 108 Implementation Plan — Vise-to-Fixture-Plate Dowel Flip Wizard

## Goal

Implement a guided, multi-setup **Vise-to-Fixture-Plate Dowel Flip Workflow** planner in `chip-project` for rough or bandsaw-cut stock—automating grid-spaced dowel pre-boring in a vise (`N × grid_pitch`), transfer onto a modular fixture plate with grid-snapped dowel pins and low-profile bolt-down clamps for Setup 1 (with optional localized facing windows and perimeter holding tabs), and 180°-flipped Setup 2 with mathematically verified flip-invariant pin registration and Tri-Dexel stock carryover.

---

## Proposed Changes

### 1. Workflow Configuration & Plan Types (`crates/chip-project/src/wizards/fixture_plate.rs`, `mod.rs`)
- **Configuration Struct (`FixturePlateWorkflowConfig`):**
  - `plate_preset: FixturePlatePreset` (plus optional custom `grid_pitch_mm`, `plate_width_x_mm`, `plate_depth_y_mm`, `plate_thickness_mm`).
  - `flip_axis: FlipAxis` (`XAxis` or `YAxis`).
  - `pin_count: FlipJigPinCount` (`TwoOnAxis` or `FourSymmetric`).
  - `pin_diameter_mm: f64` (defaults to the preset's reamed dowel diameter, e.g., `6.0 mm` for SMW 20 mm, `6.35 mm` / `1/4"` for SMW 1/2" & 1", `3.0 mm` for SMW 10 mm).
  - `pin_protrusion_mm: f64` & `pin_bore_depth_mm: f64` (validates `pin_bore_depth_mm >= pin_protrusion_mm + 0.5 mm` so the billet seats flush on the plate!).
  - `pin_clearance_from_part_mm: f64` (minimum radial clearance from the part's 2D silhouette `extract_part_silhouette_2d`).
  - `clamp_count: u8` (`2` or `4` auto-placed low-profile bolt-down clamps on clear threaded grid holes).
  - `include_vise_prep_setup: bool` (default `true` for rough/bandsaw stock).
  - `anchor_wcs_to_reference_pin: bool` (default `true` → `WcsOriginMode::FixtureDatumPin`; when `false`, keeps stock/part center WCS and marks Pin 1 `is_reference_datum = true` for XY offset callouts).
  - `z_datum: PinWcsZDatum` (default `PlateTop` or `StockTop`).
  - `emit_probe_datum_macro: bool` (default `false`).
  - `include_localized_facing: bool` (default `true` — generates a facing pass constrained to a `SelectedRegions` window clearing all dowel pins & clamps!).
  - `include_perimeter_tabs: bool` (default `true` — generates a Setup 1 perimeter `Contour2D` with `HoldingTabsConfig` enabled so the part stays retained inside the pinned stock frame until flip/breakout!).
  - `tab_count: usize`, `tab_width_mm: f64`, `tab_height_mm: f64`.
- **Plan Struct (`FixturePlateWorkflowPlan`):**
  - `pin_grid_coords: Vec<GridCoord>` & `pin_spacing_mm: f64` (exact `N × grid_pitch`, guaranteed flip-invariant around `flip_axis`!).
  - `clamp_grid_coords: Vec<GridCoord>` (guaranteed on valid threaded/combined grid holes outside the part silhouette and non-colliding with pins).
  - `expanded_stock: Option<StockConfig>` (expands stock XY margins automatically if rough stock does not cover the grid-snapped pin holes + edge margin).
  - `pin_sketch: SketchLayer` (dowel pin hole circles at exact `N × grid_pitch` coordinates).
  - `facing_window_sketch: Option<SketchLayer>` (localized facing boundary rectangle/region around the part silhouette with clearance away from pins and clamps).
  - `vise_prep_setup: Option<Setup>` (**Setup 0:** `ViseJaws` with parallels + `OperationKind::DrillBore` using `HelicalBore` or `Drill` with finish/spring pass via `pick_pin_tool` to bore the precision dowel holes).
  - `setup1_plate_fixture: FixtureBody` (the `FixtureKind::FixturePlate` with snapped pins + clamps, Pin 1 marked `is_reference_datum = true`).
  - `setup1_wcs_override: WcsConfig` (probed reference pin WCS or part-center WCS with offset callout).
  - `setup1_shared_avoid: SharedAvoidRegion` (linking all plate pins and clamps as a shared avoid region).
  - `setup1_extra_ops: Vec<Operation>` (optional localized `Facing` window op + optional perimeter `Contour2D` with `HoldingTabsConfig`, linked to `setup1_shared_avoid`).
  - `setup2_flip_setup: Setup` (**Setup 2:** 180° rotated around `flip_axis`, `carryover_from_setup_id` pointing to Setup 1, mirrored `FixtureKind::FixturePlate` where every pin lands on an exact valid reamed grid hole after 180° flip, mirrored bolt-down clamps on valid threaded holes, probed-pin WCS anchor on the mirrored reference pin, `auto_avoid_fixtures_on_rapids = true`, and optional bottom-side hat-removal `Facing` op).

### 2. Flip-Invariance Math & Grid Search (`crates/chip-project/src/wizards/fixture_plate.rs`)
- **Flip-Invariance Guarantee on Alternating Checkerboard Grids:**
  - Prove and enforce that reflecting any pin coordinate `(col, row)` across the flip axis (e.g., `XAxis` flip: `(col, row) -> (col, -row)`; `YAxis` flip: `(col, row) -> (-col, row)`) preserves **`hole_kind_at(pattern, mirrored_coord) == ReamedDowel` (or `CombinedThreadedAndDowel`)**!
  - Specifically, for `AlternatingCheckerboard`, `(col + (-row)) ≡ (col + row) (mod 2)` ALWAYS preserves parity when the flip axis passes through a grid line (`col = 0` or `row = 0`)! Ensure the plate grid center aligns to the flip symmetry axis so every 2-pin (`TwoOnAxis`) and 4-pin (`FourSymmetric`) layout is mathematically guaranteed to land on exact reamed dowel holes in both Setup 1 and Setup 2!
- **Auto Clamp Placement:**
  - Search candidate threaded/combined grid coordinates outside `part_silhouette` (inflated by clamp nose overhang + tool clearance) and outside pin keep-out circles, orienting each clamp's `yaw_deg` radially inward toward the stock perimeter so the strap nose bites onto the stock margin without intruding on the machined part silhouette.
- **Error Diagnostics:**
  - Return descriptive `CamError` if the chosen `FixturePlatePreset` is too small for the part + pins + clamps or if no compatible flat endmill/drill exists for `pin_diameter_mm` (falling back gracefully to a clear warning when user tools will be selected later).

### 3. Atomic Application & Undo Integration (`crates/chip-project/src/mutations.rs`)
- Add `apply_fixture_plate_workflow_plan(project: &mut ProjectDocument, target_setup_idx: usize, plan: FixturePlateWorkflowPlan) -> Result<FixturePlateApplyReport, CamError>`:
  - Inserts `vise_prep_setup` before Setup 1 (when enabled), wires `setup1.carryover_from_setup_id = Some(vise_prep.id)` and `setup2.carryover_from_setup_id = Some(setup1.id)`.
  - Appends `pin_sketch`, optional `facing_window_sketch`, `setup1_shared_avoid`, updates Setup 1 stock/WCS/fixtures/`auto_avoid_fixtures_on_rapids`, appends optional localized facing & perimeter tab ops, and inserts `setup2_flip_setup`.
  - Sets dirty flags cleanly so toolpath regeneration and multi-setup Tri-Dexel carryover simulation run immediately with zero stale cache entries.

---

## Verification Plan

- Unit tests in `crates/chip-project/src/wizards/`:
  - **Flip-invariance proof test** across all 4 built-in presets (`SmwMetric20mm`, `SmwImperialHalfInch`, `SmwImperialOneInch`, `SmwMicro10mm`) × both `FlipAxis::{XAxis, YAxis}` × both `FlipJigPinCount::{TwoOnAxis, FourSymmetric}`: verify every Setup 1 and mirrored Setup 2 pin coordinate satisfies `hole_kind_at(...)` ∈ `{ReamedDowel, CombinedThreadedAndDowel}`, exact `N × grid_pitch` spacing, and zero silhouette intrusion.
  - **Clamp placement test:** verify every auto-placed clamp lands on a `Threaded` or `CombinedThreadedAndDowel` hole, never collides with a pin, and stays clear of the part silhouette.
  - **Full 3-setup end-to-end pipeline test (Vise Prep → Setup 1 Plate → Setup 2 Flipped Plate):** generate all toolpaths, run `simulate_all_setups` with Tri-Dexel carryover across all 3 setups, and assert **zero `FixtureCollision`**, **zero `RapidIntoStock`**, localized facing stays clear of pins/clamps, holding tabs remain intact in Setup 1 stock, and Setup 2 removes the remaining hat cleanly!
- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --release --locked -p chip-project -p chip-cam -p chip-sim`
