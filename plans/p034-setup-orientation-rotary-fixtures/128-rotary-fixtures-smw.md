# Milestone 128 Implementation Plan — Workholding Fixtures, SMW 20mm Staggered Grid, Balanced Clamps, & Makera Z1 Naming

## Goal

Deliver four focused workholding and machine-profile improvements covering Future Phase items **4.3**, **4.4**, and **4.5** while preserving 100% backward compatibility with existing `.chip.toml` projects, machine IDs, and golden G-code snapshots:
1. **Makera Z1 Naming Cleanup (4.3a):** Rename the `"Makera Carvera Z1"` display name to `"Makera Z1"` across built-in definitions and docs while keeping the canonical machine ID `"carvera-z1"` unchanged and adding backward-compatible alias resolution (`"makera-z1"` → `"carvera-z1"`).
2. **Built-In 4th-Axis Rotary Module Fixtures (4.3b):** Add first-class parametric 3D rotary module workholding fixtures (`FixtureKind::RotaryModule` with `RotaryFixturePreset::{CarveraAir4thAxis, MakeraZ14thAxis, Custom}` and selectable `RotaryChuckKind::{ThreeJaw, FourJaw}` + reversible jaw orientation) generating watertight 3D headstock, 3-jaw or 4-jaw chuck, optional tailstock, and mounting base plate geometry for `FlatBvh` 6-rule collision detection, `auto_avoid_fixtures_on_rapids`, 3D viewport visualization, GUI, CLI, and `headless_api`.
3. **SMW 20mm Staggered Combined Default Pattern (4.4):** Change `FixturePlatePreset::SmwMetric20mm.default_pattern()` from `AlternatingCheckerboard` to `StaggeredCombined` (`+1/2 pitch X & Y` staggered rows where every slot accepts both M6 clamp bolts and locating pin adapters) while preserving explicitly serialized `hole_pattern` values in existing `.chip.toml` files verbatim.
4. **Opposite-End / Opposite-Side Balanced Clamp Placement (4.5):** Fix `select_balanced_clamps` for `clamp_count == 2` so two-clamp modular fixture-plate layouts always place clamps on opposing ends or opposing sides of the stock rather than both on the same end.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-machines`: `crates/chip-machines/src/builtin_machines/carvera.rs`, `crates/chip-machines/src/builtin_machines/mod.rs`, `crates/chip-machines/src/machine.rs`, `machines/carvera-z1.machine.toml`
  - `chip-cam`: `crates/chip-cam/src/workholding/model.rs`, `crates/chip-cam/src/workholding/mesh_gen.rs`, `crates/chip-cam/src/workholding/mod.rs`
  - `chip-project`: `crates/chip-project/src/mutations.rs`, `crates/chip-project/src/wizards/fixture_plate_grid.rs`, `crates/chip-project/tests/m106_modular_fixture_plates.rs`, `crates/chip-project/tests/m108_fixture_plate_wizard.rs`, `crates/chip-project/tests/samples_coverage_e2e.rs`
  - `chip-demos`: `crates/chip-demos/src/fixture_plate_flip.rs` (verify sample inherits opposing clamps cleanly)
  - `chip-cli`: `crates/chip-cli/src/cli.rs`, `crates/chip-cli/src/commands/workholding.rs`
  - `chip-gui`: `crates/chip-gui/src/panels/setup_inspector/fixtures_tab.rs`, `crates/chip-gui/src/panels/setup_inspector/rotary_tab.rs`, `crates/chip-gui/src/panels/browser/context_menus.rs`, `crates/chip-gui/src/app/headless_api/workholding.rs`
  - `chip-bdd`: `crates/chip-bdd/src/steps/fixture_plate.rs` (Rust step helper only; zero edits to existing `.feature` files), plus new feature file `behavior/setups/rotary_fixtures_and_plate_clamps.feature`
  - `docs` & `specs`: `README.md`, `docs/tutorials/15-machine-definitions-tool-sets.md`, `docs/tutorials/README.md`, `specs/03-setups-wcs.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Canonical machine ID `"carvera-z1"` remains unchanged so existing `.chip.toml` projects referencing `machine_id = "carvera-z1"` continue loading without migration.
  - Existing `.chip.toml` projects with explicit `hole_pattern = "alternating_checkerboard"` deserialize and resolve identically.
  - Existing `.feature` files under `behavior/` are **never modified** (per `behavior/RULES.md` Rule 5).
  - Windows `768 KiB` CLI parser stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`) maintained by boxing any new `WorkholdingCommands` payload.

---

## Proposed Changes

### 1. Makera Z1 Naming Cleanup (`chip-machines`, `machines/`, `docs/`, `README.md`)
- Update display name from `"Makera Carvera Z1"` to `"Makera Z1"` in:
  - `crates/chip-machines/src/builtin_machines/carvera.rs` (`builtin_carvera_z1_machine` `name` and doc comments)
  - `crates/chip-machines/src/builtin_machines/mod.rs` (`CARVERA_Z1_MACHINE_ID` doc comment)
  - `machines/carvera-z1.machine.toml` (`name = "Makera Z1"`)
  - `README.md`, `docs/tutorials/15-machine-definitions-tool-sets.md`, `docs/tutorials/README.md`, and `specs/10-roadmap.md`
- Preserve `CARVERA_Z1_MACHINE_ID = "carvera-z1"` as the canonical ID so existing projects, CLI scripts, and `.chipz` archives stay 100% compatible.
- In `crates/chip-machines/src/machine.rs::resolve_machine_definition_in`, normalize the friendly alias `"makera-z1"` (case-insensitive) to `"carvera-z1"` before looking up the preset (unless an explicit user-defined custom machine with ID `"makera-z1"` already exists in `user_dir`, ensuring user machines are never shadowed).

### 2. Built-In 4th-Axis Rotary Module Fixtures (`chip-cam`, `chip-project`, `chip-gui`, `chip-cli`)
- **Model (`crates/chip-cam/src/workholding/model.rs`):**
  - Add `RotaryChuckKind` (`#[serde(rename_all = "snake_case")]`: `ThreeJaw`, `FourJaw`) and `RotaryJawOrientation` (`#[serde(rename_all = "snake_case")]`: `Forward`, `Reverse`) enums so users can choose 3-jaw or 4-jaw chucks (and forward/reverse stepped jaw orientation) on any rotary fixture.
  - Add `RotaryFixturePreset` enum (`#[serde(rename_all = "snake_case")]`):
    - `CarveraAir4thAxis` — Makera Carvera Air harmonic-drive 4th-axis rotary module envelope (A-axis along `X`, compact headstock housing, **4-jaw** `50 mm` Sanou K02-50 chuck with reversible stepped jaws, removable live-center tailstock, and slotted mounting base plate).
    - `MakeraZ14thAxis` — Makera Z1 compact 4th-axis rotary module envelope (A-axis along `X`, scaled compact headstock + **4-jaw** `50 mm` reversible chuck + removable tailstock + low-profile base plate sized for the `200 × 200 × 100 mm` travel envelope).
    - `Custom` — User-parameterized rotary headstock/chuck (`3-jaw` or `4-jaw`)/tailstock/base-plate dimensions.
  - Add `FixtureKind::RotaryModule` variant (`#[serde(tag = "type", rename_all = "snake_case")]`) carrying:
    - `preset: RotaryFixturePreset`
    - `axis: RotaryAxisKind` (default `XAxis`)
    - `chuck_end_positive: bool` (default `false` = `-u` end)
    - `center_offset_wcs: [ParamLength; 2]` (aligned to Setup rotary centerline by default)
    - `chuck_face_u: Option<ParamLength>` (defaults cleanly to the stock's `-u` or `+u` chuck end)
    - Headstock housing dimensions (`headstock_length`, `headstock_width`, `headstock_height`)
    - Chuck envelope (`chuck_kind: RotaryChuckKind` — `FourJaw` default for `CarveraAir4thAxis` & `MakeraZ14thAxis`, `ThreeJaw` or `FourJaw` selectable on any rotary fixture; `jaw_orientation: RotaryJawOrientation`; `chuck_diameter`, `chuck_length`, `jaw_protrusion`, `jaw_radial_step`)
    - Optional tailstock (`include_tailstock: bool`, `tailstock_u_offset`, `tailstock_length`, `tailstock_width`, `tailstock_height`, `center_cone_length`)
    - Optional mounting base plate (`include_base_plate: bool`, `base_plate_thickness`, `base_plate_width`)
  - Add `FixtureBody::default_rotary_module(id, name, preset)` constructor, `FixtureKind::short_badge` (`"Rotary"`), `label` (`"4th-Axis Rotary Module"`), `default_color_rgba`, and `reevaluate(&mut self, ctx)`.
- **Watertight 3D Collision Geometry (`crates/chip-cam/src/workholding/mesh_gen.rs`):**
  - Implement `build_rotary_module_mesh` producing watertight closed manifold geometry oriented along `axis` (`XAxis` / `YAxis` / `ZAxis`) and centered on the rotary axis:
    - Mounting base plate slab underneath the headstock (and spanning to the tailstock when enabled).
    - Headstock housing block behind the chuck face.
    - Cylindrical chuck body + radial stepped jaw prisms spaced **`120°` (`ThreeJaw`)** or **`90°` (`FourJaw`)** around the chuck face (reflecting forward vs. reverse jaw stepping for clamping small vs. large stock).
    - Optional opposite-end tailstock housing block + tapered live-center quill/cone when `include_tailstock` is `true`.
  - Compute the exact 2D XY convex/union `footprint_2d: RegionSet2D` for 2D clearance and rapid-avoidance lifts.
  - Because `resolve_setup_fixtures` emits a standard `ResolvedFixtureSolid` (`TriMesh3D` + `FlatBvh` + `footprint_2d`), the rotary module automatically participates in Rule 6 `FixtureCollision`, `auto_avoid_fixtures_on_rapids`, and 3D viewport shaded/crimson-collision rendering.
- **Project Mutations, GUI, CLI, & Headless API:**
  - Extend `QuickFixturePreset` in `crates/chip-project/src/mutations.rs` with `RotaryModule(RotaryFixturePreset)` and add `add_rotary_module_fixture_in_setup` (auto-syncing rotary axis/chuck end from `setup.rotary` when enabled, or defaulting to `XAxis`/`-u`).
  - **GUI (`fixtures_tab.rs`, `rotary_tab.rs`, `context_menus.rs`):**
    - Add `+ Rotary Module` submenu (`Carvera Air 4th-Axis`, `Makera Z1 4th-Axis`, `Custom Rotary Module`) in the Fixtures tab and Project Tree Setup right-click menu.
    - Add a structured two-column `inspector_grid` editor for `FixtureKind::RotaryModule` in `fixtures_tab.rs` (preset selector, axis, chuck end, **3-Jaw / 4-Jaw chuck selector** & **Forward / Reverse jaw orientation**, headstock/chuck/jaw dimensions, tailstock toggle + dimensions, base-plate toggle).
    - Add a convenience **"Add 4th-Axis Rotary Fixture…"** quick button in `rotary_tab.rs` (pre-selecting `CarveraAir4thAxis` or `MakeraZ14thAxis` when the active machine is `carvera-air` or `carvera-z1`).
  - **CLI (`crates/chip-cli/src/commands/workholding.rs`, `cli.rs`):**
    - Add boxed `WorkholdingCommands::AddRotary(Box<AddRotaryArgs>)` implementing `chipcutter workholding add-rotary <project> --preset carvera-air|makera-z1|custom [--chuck 3-jaw|4-jaw] [--jaws forward|reverse] [--setup <sel>] [--axis x|y|z] [--chuck-end negative|positive] [--tailstock | --no-tailstock] [--base-plate | --no-base-plate] [--clearance <mm>] [-o <out>] [--json]`.
  - **Headless API (`crates/chip-gui/src/app/headless_api/workholding.rs`):**
    - Add `add_rotary_module_fixture_headless(setup_idx, preset, include_tailstock)` for `GuiDriver` parity.

### 3. SMW 20mm Staggered Combined Default Pattern (`chip-cam`, tests)
- In `crates/chip-cam/src/workholding/model.rs`:
  - Change `FixturePlatePreset::SmwMetric20mm.default_pattern()` to return `FixtureGridPattern::StaggeredCombined` (matching `SmwCarveraAir20mm`).
  - Update `FixturePlatePreset::SmwMetric20mm` doc comment and `label()` to `"SMW Metric 20 mm (Staggered M6 / Ø6 Dowel)"` (using plain ASCII-safe labels in UI widgets where needed).
  - Verify `FixtureKind::FixturePlate` serialization continues to store explicit `hole_pattern` on saved fixtures so legacy `.chip.toml` files that serialized `hole_pattern = "alternating_checkerboard"` load and behave identically without silently mutating existing shop jobs.
- Update incompatible-slot unit tests and BDD Rust step helpers that previously assumed `SmwMetric20mm` used an alternating checkerboard pattern (e.g., `crates/chip-cam/src/workholding/mod.rs`, `crates/chip-project/tests/m106_modular_fixture_plates.rs`, `crates/chip-bdd/src/steps/fixture_plate.rs::when_add_plate_hardware_and_test_invalid_slots`) to select alternating-grid presets (`SmwImperialHalfInch`, `SmwImperialOneInch`, `SmwMicro10mm`) or an explicit `AlternatingCheckerboard` pattern—**without modifying any existing `.feature` file**.

### 4. Opposite-End / Opposite-Side Balanced Clamp Placement (`chip-project`, `chip-demos`)
- In `crates/chip-project/src/wizards/fixture_plate_grid.rs::select_balanced_clamps`:
  - Root cause: for `clamp_count == 2` with `FlipAxis::XAxis`, `mirror_grid_coord(pattern, FlipAxis::XAxis, a.grid)` reflects `(col, row) -> (col, -row)`. When candidate `a` sits off the `-X` end (`bolt.x < -stock_half.x`, `bolt.y != 0`), its X-axis mirror `b` sits at `(bolt.x, -bolt.y)` — on the **same `-X` end** with identical clamp direction (`yaw_deg == 0°`, `u_a.dot(u_b) == +1.0`)!
  - Fix:
    - Define unit inward clamp direction `u_dir(yaw_deg) = DVec2::new(yaw_rad.cos(), yaw_rad.sin())`.
    - For `clamp_count == 2`, require **opposing clamp directions** (`u_a.dot(u_b) < -0.5`, i.e., clamps act from opposite ends or opposite sides across the stock, never both pushing from the same end).
    - Evaluate both:
      1. Flip-axis mirrored opposing pairs (`b = mirror_grid_coord(pattern, flip_axis, a.grid)` where `u_a.dot(u_b) < -0.5` — e.g., `-Y` vs `+Y` sides for `FlipAxis::XAxis`), AND
      2. 180° point-reflected opposing pairs (`b = mirror(YAxis, mirror(XAxis, a.grid))` where `u_a.dot(u_b) < -0.5` — e.g., `-X` vs `+X` ends or opposing corners),
      selecting the valid opposing pair with the best combined stock-edge proximity and centering score (preferring pairs straddling the stock center symmetrically so both `FlipAxis::XAxis` and `FlipAxis::YAxis` yield true opposite-end/opposite-side clamping).
    - Preserve flip invariance: confirm every chosen clamp pair remains clear of part, dowel pins, and stock after a `180°` flip across `flip_axis`.
- Add explicit regression assertions in:
  - `crates/chip-project/tests/m108_fixture_plate_wizard.rs`: verify `clamp_count == 2` across both rectangular and staggered presets (`SmwMetric20mm`, `SmwCarveraAir20mm`, `SmwImperialHalfInch`) always places clamps with `u_a.dot(u_b) < -0.5` and opposite sign along the clamping axis.
  - `crates/chip-project/tests/samples_coverage_e2e.rs::sample_fixture_plate_dowel_flip_validates_generates_simulates_and_posts_cleanly`: explicitly assert that Setup 1 and Setup 2 clamps in `build_fixture_plate_dowel_flip_project` sit on opposite ends/sides (`u_0.dot(u_1) < -0.5`) with zero fixture collisions.

---

## BDD Scenarios Planned

- Add new Gherkin feature file `behavior/setups/rotary_fixtures_and_plate_clamps.feature` (zero edits to existing `.feature` files; full 3-driver wiring verified in M128 & M131):
  1. `Carvera Air and Makera Z1 4th-axis rotary module fixtures protect headstock, chuck, and tailstock from collisions` — exercises `CarveraAir4thAxis` and `MakeraZ14thAxis` fixtures, verifies Rule 6 `FixtureCollision` detection when a toolpath encroaches on the chuck/tailstock, and verifies `auto_avoid_fixtures_on_rapids` clearance.
  2. `SMW 20mm modular fixture plate defaults to staggered combined holes and wizard clamps sit on opposite ends` — verifies `SmwMetric20mm` defaults to `StaggeredCombined` (accepting both dowel pins and clamp bolts on staggered holes), verifies `"makera-z1"` alias resolves `"Makera Z1"` (`id = "carvera-z1"`), and verifies 2-clamp wizard placement always positions clamps on opposite sides/ends (`u_0.dot(u_1) < -0.5`).

---

## Verification Plan

1. **Unit & Integration Tests:**
   - `cargo test --locked -p chip-machines` — verify `"Makera Z1"` display name, canonical `"carvera-z1"` ID, and `"makera-z1"` alias resolution without shadowing custom user machines.
   - `cargo test --locked -p chip-cam` — verify watertight `RotaryModule` mesh topology (closed manifold, non-empty `FlatBvh`, positive volume, accurate chuck/headstock/tailstock bounds), Rule 6 collision detection, rapid-lift clearance, and `SmwMetric20mm` default `StaggeredCombined` pattern + legacy explicit-pattern preservation.
   - `cargo test --locked -p chip-project` — run `m106_modular_fixture_plates`, `m108_fixture_plate_wizard`, `probed_pin_wcs_e2e`, and `samples_coverage_e2e` confirming opposite-end/opposite-side clamp placement (`u_0.dot(u_1) < -0.5`) and zero regressions.
   - `cargo test --locked -p chip-cli --bin chipcutter` — verify `workholding add-rotary` roundtrips and `cli_parser_fits_inside_small_windows_stack` passes.
   - `cargo test --locked -p chip-gui` — verify Fixtures/Rotary tab UI tests and `headless_api` hooks.
2. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
