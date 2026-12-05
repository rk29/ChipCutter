# Milestone 132 Implementation Plan — New Built-In Showcase Samples & Sample Projects Gallery Modal Sizing Fix

## Goal

Close every built-in Sample Gallery coverage gap accumulated across Phases 20–34 and deliver **Sample Projects Gallery Modal Sizing Stability** while keeping sample generation and simulation fast, deterministic, crash-free, gouge-free, and fixture-collision-free:
1. **Seven New Built-In Showcase Samples (`chip-fixtures`, `chip-demos`, `chip-gui`, `docs/samples/`):**
   - **`rotary-crankshaft-fixture`** — Off-axis box-stock 4th-axis crankshaft on **Makera Carvera Air** in **Epoxy / Tooling Board** (`epoxy-tooling-board`) with `Auto (Derived)` preset, `Setup.model_transform` clocking, `FixedBox` per-axis alignment leaving a `-X` chuck holding stub, built-in `CarveraAir4thAxis` 4-jaw `RotaryModule` fixture (`stock_grip_depth` auto-opening jaws + tailstock), Phase 32 circumscribed `StockTop` roughing + off-axis void probing finishing, and part-window vs. holding-stub Tri-Dexel metrology.
   - **`rotary-b-axis-fixture`** — Dedicated **`Y`-axis (`B`-axis)** 4th-axis rotary milling showcase on **Makera Z1** (`carvera-z1`) in **Machinable Wax** (`machinable-wax`, showcasing the second new Phase 33 material alongside `epoxy-tooling-board`) with `Auto (Derived)` preset (`__auto_material__`), reusing compact `sample_rotary_indexed_shaft_step()` rotated onto `Y` via `Setup.model_transform`, `Setup.rotary` configured with **`axis = RotaryAxisKind::YAxis` (`B`-axis)**, built-in `MakeraZ14thAxis` 4-jaw `RotaryModule` fixture aligned along `YAxis` (with auto-opening jaws + tailstock), cylindrical/box stock along `Y`, and clean `B`-axis indexed / continuous rotary machining generating `B`-word G-code with `0` crashes, `0` gouges, and `0` fixture collisions.
   - **`multi-setup-oriented-stock`** — Multi-body STEP assembly (`Setup.target_bodies` selecting Body 0) on **Milo v1.5** in **Aluminum 6061-T6** with independent Op 1 / Op 2 `Setup.model_transform` (zero `CadDocument` cloning), tilted/rotated `Setup.stock_transform` triggering automatic Tri-Dexel promotion & OBB `StockBoxPoint` WCS, and Op 1 → Op 2 volumetric Tri-Dexel stock carryover.
   - **`aluminum-6063-deep-bore`** — Pure-2D `20 × 20 × 125 mm` **Aluminum 6063-T5 Extrusion** bar-trim and deep `Ø5 × 20 mm` helical through-bore on **Makera Carvera Air** demonstrating the Global Tool Library preferred tool, canonical `material_id` exact matching + `Auto (Derived)` preset, `bore_inner_arc_feed_comp = true`, `bore_chip_clear_depth`, and zero critical Machinability Advisor alerts.
   - **`triple-helix-overhang`** — Wires existing `sample_triple_helix_loft_stl_bytes()` into the Sample Gallery demonstrating `avoid_model_overhangs = true`, holder/shank clearance, and cross-angle `Indexed3Plus1` (`0° / 120° / 240°`) volumetric Tri-Dexel stock carryover over overhanging helical blades and an axial shroud undercut.
   - **`reach-measure-bosses`** — STEP inspection & machining block on **Makera Z1** (`carvera-z1`) in **Acetal / Delrin** combining deliberate tight corners (`r < R_tool`), narrow slot, and deep pocket for `Measure (M)` & `Reach / Min-R` heatmap exploration, `Pocket2D` `ClearOutsideSelectedToStock` boss clearing, an associative 2D sketch anchored to a 3D STEP face (`SketchAnchor::PlanarFace`), and a real imported 3D fixture body (`ModelRole::Fixture` + `FixtureKind::ImportedModel`) preloaded seamlessly in both GUI and CLI.
   - **`yup-stl-rescue`** — Promotes `16-orient-stl` (`tutorial_yup_bracket_stl_bytes()`) into a first-class Sample Gallery card demonstrating the clean Phase 34 split between project-level uniform `1.5×` scale (`ModelEntry.transform.scale`) and per-setup rigid `Y-Up -> Z-Up (+90° X)` + `Center XY` + `Drop Bottom to Z=0` (`Setup.model_transform`) with 3D Adaptive Roughing + 3D Parallel Finishing.
2. **Sample Projects Gallery Modal Sizing Stability (`chip-gui`):** Fix `show_sample_gallery_modal` in `crates/chip-gui/src/panels/welcome_gallery.rs` while keeping the modal **user-resizable (`resizable(true)`)** with a locked scroll-body viewport (`auto_shrink([false, false])` + `modal_body_height`) so switching category pills, typing search queries, or hitting 0-match / 1-match filter results never resizes or jumps the outer window (`<= 1.0 px` drift across 10+ headless `egui` frames), complete with a clean empty-state panel and `"Clear Filter"` action.
3. **E2E Sample Verification & Gallery Pages (`chip-project`, `docs/samples/`):** Write dedicated `docs/samples/<slug>.md` pages for all 7 new samples (expanding `SAMPLE_CATALOG` from `26` → **`33` cards** and documented built-in samples from `27` → **`34`** including `revision-v2`) and extend `crates/chip-project/tests/samples_coverage_e2e.rs` to validate, generate, simulate (`0` crashes, `0` gouges, `0` fixture collisions), and post-process every new sample cleanly (including `B`-word G-code verification on `rotary-b-axis-fixture`).

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-fixtures`:
    - `crates/chip-fixtures/src/mesh.rs` (promote `sample_eccentric_crankshaft_stl_bytes()` from `rotary_box_stock_m120.rs` and add compact watertight `sample_step_stop_fixture_stl_bytes()` for `FixtureKind::ImportedModel`)
    - `crates/chip-fixtures/src/step/specialty.rs` (or `tutorials.rs`) + `crates/chip-fixtures/src/step/mod.rs` + `crates/chip-fixtures/src/lib.rs`: add `sample_multibody_oriented_part_step()` (2-body STEP assembly) and `sample_reach_measure_bosses_step()` (boss + stepped shelf + tight corners/slot/bores)
  - `chip-demos`:
    - `crates/chip-demos/src/catalog.rs` (add 7 `SampleId` variants + `SampleSpec` entries + `SampleId::generate_fixture_assets(&self) -> Vec<(String, String, Vec<u8>)>` hook for samples carrying `ModelRole::Fixture` assets)
    - `crates/chip-demos/src/phase35_samples.rs` (or clean modular split across `rotary_4axis.rs`, `feature_samples.rs`, and `phase35_samples.rs` keeping every file well below `2,500` LOC)
    - `crates/chip-demos/src/lib.rs`
  - `chip-gui`:
    - `crates/chip-gui/src/panels/welcome_gallery.rs` (7 new `SampleProjectId` variants, `SAMPLE_CATALOG` cards expanding `26` → `33`, `cli_slug` / `from_cli_slug`, user-resizable stable modal sizing fix + empty-state UI + 10-frame headless layout-stability unit test)
    - `crates/chip-gui/src/app/mod.rs`, `crates/chip-gui/src/app/loader/sample_loaders.rs`, `crates/chip-gui/src/app/loader/cad_apply.rs`, `crates/chip-gui/src/panels/simulation/worker.rs` (wire the 7 new samples + preload `SampleId::generate_fixture_assets()` into `assets.fixture_models` and simulation worker so `FixtureKind::ImportedModel` renders and simulates collision-checked in-memory without requiring files on disk)
  - `chip-cli`:
    - `crates/chip-cli/src/commands/generate_sample.rs` (or `io.rs` wherever `generate-sample-step` writes tutorial/sample assets — write any companion `generate_fixture_assets()` files alongside `--project-out` and support all 7 new slugs including `rotary-b-axis-fixture`)
  - `chip-project`:
    - `crates/chip-project/tests/samples_coverage_e2e.rs` (7 new full E2E sample tests + deterministic TOML round-trip + `YAxis` / `B`-axis rotary `B`-word G-code verification on `rotary-b-axis-fixture`)
  - `docs/samples/` & `docs/tutorials/assets/`:
    - 7 new `docs/samples/<slug>.md` pages (`rotary-crankshaft-fixture.md`, `rotary-b-axis-fixture.md`, `multi-setup-oriented-stock.md`, `aluminum-6063-deep-bore.md`, `triple-helix-overhang.md`, `reach-measure-bosses.md`, `yup-stl-rescue.md`)
    - Checked-in minimal starter assets under `docs/tutorials/assets/`: `28-multibody-oriented-block.step`, `29-eccentric-crankshaft.stl`, `31-triple-helix-loft.stl`, `31-reach-measure-bosses.step`, `31-step-stop-fixture.stl`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Zero exotic Unicode glyphs in `chip-gui` (plain ASCII / `widgets::paint_icon` only).
  - Zero modifications to existing `.feature` files (Rule 5).
  - Zero regressions in existing 27 samples or byte-pinned `v1`–`v4` golden G-code snapshots.
  - Every shipped `.rs` file remains strictly `< 2,500` LOC.

---

## Proposed Changes

### 1. Deterministic Synthetic Fixtures (`chip-fixtures`)
- **`sample_eccentric_crankshaft_stl_bytes()` (`mesh.rs`):**
  - Promote the watertight, outward-oriented, zero-internal-cap 2-manifold eccentric multi-throw crankshaft generator from `crates/chip-sim/tests/rotary_box_stock_m120.rs` (`X ∈ [-26, +26]`, main journals `R = 8 mm`, eccentric crank webs `R = 16 mm`, 180°-opposed crankpins `R = 5 mm` at `Z = ±9 mm`, leaving centerline voids `r_min = 0 mm` across throw pockets).
- **`sample_step_stop_fixture_stl_bytes()` (`mesh.rs`):**
  - Generate a compact watertight `L`-shaped machined corner stop block (`32 × 28 × 14 mm`, ~24 triangles) positioned cleanly outside the part cut zone on the `-X/-Y` side for `ModelRole::Fixture` / `FixtureKind::ImportedModel`.
- **`sample_multibody_oriented_part_step()` (`step/`):**
  - Generate a clean 2-body ISO 10303-21 STEP assembly (`BodyId(0)` = `70 × 50 × 20 mm` stepped pocket/housing block; `BodyId(1)` = `22 × 22 × 12 mm` separate companion spacer offset at `+X`) using `chip-fixtures/src/step/builder.rs`, keeping tessellation under `< 50 ms` even in debug builds.
- **`sample_reach_measure_bosses_step()` (`step/`):**
  - Generate a `90 × 65 × 22 mm` prismatic STEP solid featuring:
    - A proud top central boss (`30 × 22 mm`, standing `6 mm` above the stepped upper deck) for `PocketBoundaryMode::ClearOutsideSelectedToStock`.
    - A clean planar stepped shelf face for anchoring an associative `SketchAnchor::PlanarFace` 2D sketch.
    - A main pocket containing deliberate tight `R1.5 mm` internal corners (`r < R_tool` for a `Ø6 mm` roughing endmill), a narrow `3.5 mm` side slot, and a deep `16 mm` corner pocket so `Reach / Min-R` lights up clearly in amber/crimson on `Ø6 mm` and turns clean on `Ø3 mm`.
    - Twin cylindrical bores (`Ø8 mm` and `Ø10 mm`) plus a `30°` angled reference chamfer face for `Measure (M)` bore-to-bore pitch, wall thickness, and dihedral-angle checks.

### 2. Seven New Built-In Showcase Sample Builders (`chip-demos`)
- **`build_rotary_crankshaft_fixture_project` (`rotary-crankshaft-fixture`):**
  - `machine_id = Some("carvera-air")`, `workpiece_material = Some(Builtin("epoxy-tooling-board"))`.
  - `Setup 1 (G54)` configured with `RotaryDriveMode::Continuous4Axis` (or `Rotary2Linear` rough + `Rotary4AxisSim` finish on `XAxis`), `Setup.model_transform` clocking along `X`, `StockConfig::FixedBox` (`80 × 40 × 40 mm`) using per-axis alignment so `X ∈ [-38, -26]` forms a clean `12 mm` `-X` chuck holding stub clear of the part window.
  - Adds `FixtureBody::default_rotary_module(..., RotaryFixturePreset::CarveraAir4thAxis)` (`RotaryChuckKind::FourJaw`, `stock_grip_depth = 10.0 mm`, `include_tailstock = true`, `auto_avoid_fixtures_on_rapids = true`).
  - Seeds Op 1 (`Rotary2Linear` box-stock circumscribed `StockTop` multi-depth roughing, `AUTO_MATERIAL_PRESET_ID`) and Op 2 (`Rotary4AxisSim` ball-nose off-axis void-probing finishing, `AUTO_MATERIAL_PRESET_ID`), with `prefer_tridexel_sim = true` and `show_fixtures = true`.
- **`build_rotary_b_axis_fixture_project` (`rotary-b-axis-fixture`):**
  - `machine_id = Some("carvera-z1")` (`"Makera Z1"`), `workpiece_material = Some(Builtin("machinable-wax"))` (showcasing the second new Phase 33 material alongside `epoxy-tooling-board` on `rotary-crankshaft-fixture`).
  - Reuses compact existing `sample_rotary_indexed_shaft_step()` rotated onto the `Y` axis via `Setup.model_transform` (`rotate_deg = [0.0, 0.0, 90.0]`) — requiring zero giant new geometry while showcasing `Setup.model_transform` + `YAxis` (`B`-axis) + `MakeraZ14thAxis` + `machinable-wax` together!
  - `Setup 1 (G54)` configured with **`Setup.rotary.axis = RotaryAxisKind::YAxis` (`B`-axis)**, cylindrical/box stock aligned along `Y` with a `-Y` chuck holding stub clear of the machined span, and `FixtureBody::default_rotary_module(..., RotaryFixturePreset::MakeraZ14thAxis)` aligned along `YAxis` (`RotaryChuckKind::FourJaw`, auto-opening jaws via `stock_grip_depth`, `include_tailstock = true`, `auto_avoid_fixtures_on_rapids = true`).
  - Seeds `B`-axis continuous / indexed rotary operations (`Rotary2Linear` spiral/axial surfacing + `Indexed3Plus1` cardinal `B0° / B180°` wrench-flat machining) using `AUTO_MATERIAL_PRESET_ID` (`Auto (Derived)`), with `show_fixtures = true`, generating valid `B`-word G-code on `grblhal_4axis` / `linuxcnc_4axis` with `0` crashes, `0` gouges, and `0` fixture collisions.
- **`build_multi_setup_oriented_stock_project` (`multi-setup-oriented-stock`):**
  - `machine_id = Some("milo-v1_5")`, `workpiece_material = Some(Builtin("aluminum-6061-t6"))`.
  - **Setup 1 (`G54` — Op 1 Tilted Blank & Body 0 Isolation):** `target_bodies = vec![BodyId(0)]`, non-identity `Setup.model_transform` (e.g., `rotate_deg = [0.0, 0.0, 15.0]`), tilted/rotated `Setup.stock_transform` (e.g., `rotate_deg = [0.0, 4.0, 15.0]` triggering `requires_volumetric_sim() == true` and OBB `StockBoxPoint` WCS), Facing + 2D Pocket/Adaptive operations.
  - **Setup 2 (`G55` — Op 2 180° Flipped Model Pose Carryover):** Same shared `CadDocument` (zero cloning!), `target_bodies = vec![BodyId(0)]`, independent `Setup.model_transform` flipping `180°` around `X`, `carryover_from_setup_id = Some("setup_1")`, facing/finishing the bottom hat stock cleanly in Tri-Dexel.
- **`build_aluminum_6063_deep_bore_project` (`aluminum-6063-deep-bore`):**
  - `machine_id = Some("carvera-air")`, `workpiece_material = Some(Builtin("aluminum-6063-t5"))`.
  - Pure-2D sketch project (`20 × 20 × 125 mm` `FixedBox` extruded bar) using Carvera Air's preferred 1FL O-flute carbide endmill (`Ø3.175 mm`) with canonical `aluminum-6063-t5` exact preset (`PresetMatchQuality::Exact`) plus a second op on `Auto (Derived)` (`__auto_material__`), sequencing bar-end trim (`Contour2D`) and a deep `Ø5 × 20 mm` helical through-bore (`Bore` with `bore_inner_arc_feed_comp = true`, `bore_chip_clear_depth = Some(3.0 mm)`).
  - Verified against `validate_project_with_physics` with **0 critical Machinability Advisor alerts**.
- **`build_triple_helix_overhang_project` (`triple-helix-overhang`):**
  - Uses `sample_triple_helix_loft_stl_bytes()` (`Ø36 × 56 mm` twisted 3-blade overhanging loft + axial retaining shroud undercut).
  - `Setup 1 (G54)` in `FixedCylinder` (`Ø40 × 62 mm`, `XAxis`) with `RotaryDriveMode::Indexed3Plus1` and 3 cross-angle operations (`0°`, `120°`, `240°`) combining 3D Adaptive Roughing + 3D Finishing with `avoid_model_overhangs = true`, verified in volumetric `TriDexel` carryover with holder/shank collision checks enabled.
- **`build_reach_measure_bosses_project` (`reach-measure-bosses`):**
  - `machine_id = Some("carvera-z1")` (`"Makera Z1"`), `workpiece_material = Some(Builtin("acetal-delrin"))`.
  - Embeds `ModelEntry::new("model_1", ...)` (`ModelRole::Part`) and `ModelEntry::new_fixture("fixture_stop_1", "31-step-stop-fixture.stl", ...)` (`ModelRole::Fixture`), attaching `FixtureKind::ImportedModel { model_id: "fixture_stop_1", ... }` positioned outside the cut envelope with `auto_avoid_fixtures_on_rapids = true`.
  - Adds an associative `SketchLayer` with `SketchAnchor::PlanarFace` bound to the STEP stepped shelf face.
  - Operations: (1) `Pocket2D` with `PocketBoundaryMode::ClearOutsideSelectedToStock` clearing around the top boss; (2) `Adaptive2D` (`Ø6 mm` — highlighting tight `R1.5` corner & `3.5 mm` slot reach zones in `Reach / Min-R`); (3) `Pocket2D` (`Ø3 mm` rest/slot cleanup); (4) `Trace` / `Contour2D` driven by the associative planar-face sketch; (5) `Drill` on the measurement bores.
- **`build_yup_stl_rescue_project` (`yup-stl-rescue`):**
  - Reuses `tutorial_yup_bracket_stl_bytes()` (`16-yup-bracket.stl`).
  - Demonstrates the clean Phase 34 architecture: `ModelEntry.transform` holds only project-level uniform scale (`scale = [1.5, 1.5, 1.5]`), while `Setup 1`'s `Setup.model_transform` holds the rigid `Y-Up -> Z-Up (+90° X)` rotation + `Center XY` + `Drop Bottom to Z=0` placement.
  - Seeds 3D Adaptive Roughing + 3D Parallel Finishing ready to simulate and post-process in one click.
- **In-Memory Preloaded Fixture Assets (`SampleId::generate_fixture_assets`):**
  - Add `pub fn generate_fixture_assets(self) -> Result<Vec<(String, String, Vec<u8>)>, String>` on `SampleId` returning `(model_id, filename, raw_bytes)` for samples that bundle `ModelRole::Fixture` geometry (`ReachMeasureBosses`).
  - In `chip-gui` (`cad_apply.rs` & `simulation/worker.rs`): parse and store bundled fixture docs directly into `self.assets.fixture_models` and pass preloaded `fixture_models` into simulation/dispatcher workers as fallback when `project_dir` is `None` (in-memory sample), so `FixtureKind::ImportedModel` renders in the 3D viewport and participates in Rule 6 collision detection without needing files on disk!
  - In `chip-cli` (`generate-sample-step`): when `--project-out` is specified for a sample with companion fixture assets, write them alongside the project directory so CLI validation/simulation resolves them deterministically.

### 3. Sample Projects Gallery Modal Sizing Stability (`crates/chip-gui/src/panels/welcome_gallery.rs`)
- **Root Cause Analysis:**
  1. `egui::ScrollArea::vertical().id_salt("sample_gallery_scroll").max_height(scroll_h)` currently defaults to `auto_shrink([true, true])`. Filtering from 33 cards down to 2 cards or 0 cards shrinks the scroll area vertically and horizontally, causing the centered `ModalShell` window to visibly jump and resize on every category click or keystroke in the search box.
  2. `let scroll_h = (ui.available_height() - 38.0).clamp(240.0, 430.0);` uses a hardcoded `38.0` footer allowance instead of `modal_body_height(ui, 300.0)` and caps height at `430.0` even when resized.
  3. Filtering to 0 matches renders an empty void with no user guidance or reset control.
- **Fix (User-Resizable Window with Filter-Stable Body):**
  - Keep `ModalShell::new("chipcutter_sample_gallery_modal", "Sample Projects Gallery")` **user-resizable** with `.default_size([760.0, 580.0])`, `.min_size([680.0, 480.0])`, and **`.resizable(true)`** so users can freely resize the gallery window on any display while filtering never resizes or jumps it.
  - Inside `add_body`:
    - Lock the body minimum width to `ui.available_width()` (never collapsing narrower than the current window inner width).
    - Compute `let scroll_h = modal_body_height(ui, 300.0);` (after rendering the top category/search bar and separator, reserving exact `modal_footer_reserve_height(ui)`).
    - Configure `egui::ScrollArea::vertical().id_salt("sample_gallery_scroll").auto_shrink([false, false]).min_scrolled_height(scroll_h).max_height(scroll_h)` so the scroll viewport always occupies the exact allocated box regardless of whether `filtered.len()` is `33`, `5`, `1`, or `0`.
    - Inside the scroll viewport, reserve full width (`ui.set_min_width(ui.available_width())`), and when `filtered.is_empty()` render a centered muted empty-state banner (`"No sample projects match the current filter."`) with a `"Clear Filter"` button that resets `state.category = SampleCategory::All` and `state.search_query.clear()`.
  - Add headless `egui` unit tests in `welcome_gallery.rs`:
    - `sample_gallery_modal_size_is_stable_across_category_and_search_filters`: runs 10+ consecutive headless frames while cycling through every `SampleCategory` (`All` → `Step3D` → `Mesh3D` → `Pure2dSketch` → `VCarveTypography` → `All`) and typing search queries returning many matches, 1 match (`"crankshaft"`), and 0 matches (`"zzzz_no_match"`), asserting the outer modal window `Rect` width and height vary by `<= 1.0 px` after initial settlement!

### 4. Dedicated Gallery Pages & E2E Coverage (`docs/samples/`, `chip-project`)
- Author `docs/samples/<slug>.md` for all 7 new samples following the exact structure of `docs/samples/fixture-plate-dowel-flip.md` (header metadata, launch flag, hero/per-op image links ready for M135 capture, feature overview table, related tutorial cross-links, and copy-pasteable headless CLI equivalent).
- Note on image parity: capture the 7 new samples' hero/thumb/op PNGs via `./scripts/capture_sample_gallery.sh <slug>` as part of M132 verification so `docs_samples_parity` stays green immediately, then refresh everything comprehensively in M135.
- Extend `crates/chip-project/tests/samples_coverage_e2e.rs` with 7 dedicated `#[test]` functions verifying for every new sample:
  - Deterministic `.chip.toml` round-trip serialization.
  - `validate_project` (plus `validate_project_with_physics` with `0` critical advisor alerts on `aluminum-6063-deep-bore`).
  - `generate_project_blocking` succeeds with non-empty toolpaths.
  - Full simulation (`TriDexel` where applicable, including multi-setup carryover on `multi-setup-oriented-stock`, part-window vs. holding-stub metrology on `rotary-crankshaft-fixture`, `YAxis` (`B`-axis) `RotaryModule` fixture clearance on `rotary-b-axis-fixture`, Rule 6 `FixtureCollision` = `0` on `rotary-crankshaft-fixture`, `rotary-b-axis-fixture`, & `reach-measure-bosses`, and `0` critical crashes/gouges across all 7).
  - Clean GRBL & LinuxCNC G-code post-processing (`assert_posts_cleanly`, no `NaN`/`inf`, valid WCS header, and explicit `B`-word rotary axis emission check on `rotary-b-axis-fixture`).

---

## Verification Plan

1. **Fixture, Demo, & E2E Sample Tests:**
   - `cargo test --locked -p chip-fixtures` — verify watertightness, triangle count, and bounds of all new STEP/STL fixtures.
   - `cargo test --locked -p chip-demos` — verify all 33 `SAMPLE_CATALOG` entries + tutorials build deterministically with unique slugs and round-trip `from_cli_slug`.
   - `cargo test --locked -p chip-project --test samples_coverage_e2e` — all existing + 7 new sample E2E tests pass with `0` crashes, `0` gouges, `0` fixture collisions, and clean post output (including `B`-word G-code on `rotary-b-axis-fixture`).
2. **Sample Gallery Modal Sizing Stability & Docs Parity (`chip-gui`):**
   - `cargo test --locked -p chip-gui welcome_gallery` — verify `<= 1.0 px` modal width/height drift across 10+ headless frames spanning all category switches and search queries (many / 1 / 0 matches) while keeping `resizable(true)`.
   - Capture the 7 new sample screenshots via `./scripts/capture_sample_gallery.sh <slug>` and run `cargo test --locked -p chip-gui --test docs_samples_parity` to confirm `100%` catalog (`33` cards + `revision-v2` = `34` documented samples) ↔ `docs/samples/` ↔ PNG parity immediately upon M132 completion.
3. **Lint & Stack Guards:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
