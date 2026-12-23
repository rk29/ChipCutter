[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m5 — Unified Sample Catalog, Machine Limits, Workholding Validation, & Shared Constants

## Goal

Eliminate all remaining Medium- and Low-severity cross-crate duplications across the workspace:

1. **Built-In Sample & Tutorial Catalogs:** Collapse `chip-gui::SampleProjectId` into `chip-demos::SampleId` (extending `SampleSpec` with gallery metadata and legacy slug aliases), eliminating confirmed gallery-vs-catalog slug drift (`"machined-plate"` vs. `"sample-plate"`, `"multi-feature-bracket"` vs. `"multi-feature"`, `"multi-feature-bracket-tilted"` vs. `"tilted-bracket"`) and the hardcoded `--tutorial` slug list in `crates/chip-cli/src/commands/generate_sample.rs:69`.
2. **Triplicated Machine-Limits Validation:** Unify the three separate travel/spindle/feed validation blocks in `crates/chip-project/src/validation.rs` (×2: lines `530-585`, `1036-1086`, and `1412-1493`) and `crates/chip-project/src/backplot.rs` (lines `638-755`) onto shared limit-check methods on `chip-machines::MachineDefinition`.
3. **Duplicated Workholding Fixture Validation, Clamp Footprints, & Duplicate-Offset Logic:**
   - Consolidate `crates/chip-project/src/validation.rs:617-812` and `crates/chip-cam/src/workholding/catalog_mesh.rs:35-80` onto `FixtureBody::validate_params(&self, stock)`.
   - Reconcile the `nose_overhang` tolerance disagreement between `crates/chip-cam/src/workholding/mesh_gen.rs:758` and `930` behind one shared constant.
   - Move `FixturePlateClamp` default parameters and 2D footprint calculation out of `crates/chip-project/src/wizards/fixture_plate_grid.rs:100-121,452-460` onto `FixturePlateClamp::default_for_pitch` / `footprint_2d` in `chip-cam::workholding`.
   - Move fixture duplication offset logic (including yaw-projected `SetupBlock123` X-offset currently present only in `fixtures_tab.rs:47-60` and missing in `mutations.rs:1226-1248`) into `FixtureBody::offset_for_duplicate(&mut self)` in `chip-cam::workholding`.
4. **Minor CLI/GUI Constant & Helper Duplications:**
   - Remove duplicate vector-unit parsing in `crates/chip-cli/src/commands/import_2d.rs:38` and `sketch.rs:2159` via a shared `VectorImportUnits::parse` helper.
   - Replace local `M_MIN_TO_FT_MIN` and secondary feed ratios in `crates/chip-cli/src/commands/tools/import_calc.rs:28,197-203` with canonical helpers from `chip-math` / `chip-tools`.
   - Wire `presets_editor.rs:280` and `tool_tab.rs:675` to the canonical `SPINDLE_RPM_RANGE` constants exported from `chip-tools::model` (rebasing cleanly on `p50-m4`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m5` / `../ChipCutter-wt-p50-m5` (**Wave 2** — rebases cleanly on `p50-m4` for `backplot.rs` and `chip-tools::model` constants)
- **Crates & Files Owned:**
  - `crates/chip-demos/src/{lib.rs,catalog.rs}` (`57` / `1,795` LOC):
    - Extend `SampleSpec` with gallery metadata (category, display badge/subtitle, featured/gallery order, legacy CLI/gallery aliases) and ensure `SampleCatalog::find_by_slug` resolves both canonical slugs and legacy aliases deterministically.
    - Expose `SampleCatalog::tutorial_slugs()` so `chip-cli/src/commands/generate_sample.rs` formats unknown `--tutorial` errors dynamically from `SAMPLE_CATALOG` with zero hardcoded slug lists.
  - `crates/chip-gui/src/panels/{welcome_gallery.rs,sample_thumbs.rs,command_palette.rs}` (`1,406` / `231` / `1,199` LOC), `crates/chip-gui/src/app/{mod.rs,perf_regression_tests.rs}`, `crates/chip-gui/src/main.rs`:
    - **Delete `SampleProjectId`** and use `chip_demos::SampleId` directly across Welcome Gallery cards, embedded JPEG thumbnails (`sample_thumbs.rs`), Command Palette actions, and app sample loading.
    - Add unit test verifying every gallery card resolves identically through `SampleCatalog::find_by_slug(id.canonical_slug())` and legacy aliases with zero slug drift.
  - `crates/chip-cli/src/commands/{generate_sample.rs,import_2d.rs,sketch.rs,tools/import_calc.rs}` (`193` / `142` / `2,390` / `425` LOC):
    - Replace hardcoded `--tutorial` slug string in `generate_sample.rs` with `SampleCatalog::tutorial_slugs()`.
    - Replace duplicate `parse_vector_units` in `import_2d.rs` and `sketch.rs` with a shared `VectorImportUnits::parse` helper (shrinking `sketch.rs` further below `2,400` LOC).
    - Replace local `M_MIN_TO_FT_MIN` and secondary feed ratio formulas in `import_calc.rs` with canonical `chip-math` / `chip-tools` functions.
  - `crates/chip-machines/src/machine.rs` (`671` LOC):
    - Add structured, pure limit-check helpers on `MachineDefinition`:
      - `check_travel_bounds_mm(&self, bounds_mm: &Aabb3) -> Vec<MachineLimitViolation>`
      - `check_spindle_rpm(&self, rpm: f64) -> Option<MachineLimitViolation>`
      - `check_feed_rate_mm_min(&self, feed_mm_min: f64) -> Option<MachineLimitViolation>`
      - `check_rotary_capability(&self, required_axis: Option<char>) -> Option<MachineLimitViolation>`
  - `crates/chip-project/src/{validation.rs,backplot.rs}` (`2,207` / `1,458` LOC — **both shrink cleanly**):
    - Replace all three duplicated machine-limit checks (`validation.rs` ×2 and `backplot.rs`) with calls to `MachineDefinition::check_*` mapped cleanly onto each caller's diagnostic type.
    - Replace `validation.rs:617-812` fixture validation with calls to `FixtureBody::validate_params(&self, stock)`.
    - Add parity unit tests verifying identical machine-limit violations are emitted for oversized travel and overspeed RPM in both `validate_project` and standalone `backplot`.
  - `crates/chip-cam/src/workholding/{model.rs,catalog_model.rs,catalog_mesh.rs,mesh_gen.rs,plate_grid.rs}` (`1,777` / `828` / `483` / `1,920` / `456` LOC):
    - Implement `FixtureBody::validate_params(&self, stock_aabb: Option<&Aabb3>) -> Vec<WorkholdingValidationIssue>` unifying all fixture parameter checks (vise jaw capacity, V-block cradle bounds, parallels/1-2-3 dimensions, clamp `nose_overhang` tolerance constant shared identically with `mesh_gen.rs`).
    - Implement `FixtureBody::offset_for_duplicate(&mut self)` (including the yaw-projected `SetupBlock123` X-offset `+ 10.0 mm`, `ToeClamp`, `BoxKeepOut`, and `CylinderKeepOut` offsets).
    - Implement `FixturePlateClamp::default_for_pitch(pitch_mm: f64)` and `FixturePlateClamp::footprint_2d(&self)` in `plate_grid.rs` / `model.rs`.
  - `crates/chip-project/src/{mutations.rs,wizards/fixture_plate_grid.rs}` (`1,917` / `810` LOC) & `crates/chip-gui/src/panels/{setup_inspector/fixtures_tab.rs,tool_library/presets_editor.rs,operation_inspector/tool_tab.rs}` (`1,385` / `443` / `1,104` LOC):
    - Replace `mutations.rs:1235-1248` and delete `fixtures_tab.rs::offset_duplicated_fixture` in favor of `copy.offset_for_duplicate()`.
    - Replace duplicated `FixturePlateClamp` defaults & footprint math in `fixture_plate_grid.rs` with `FixturePlateClamp::default_for_pitch` / `footprint_2d`.
    - Wire `presets_editor.rs` and `tool_tab.rs` RPM `DragValue` bounds to `chip_tools::SPINDLE_RPM_RANGE`.
- **Incoming `@ignore` Scenarios Covered (untagged in `p50-m6`):**
  - `behavior/project/catalog_limits_and_workholding_parity.feature` (`4` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-demos -p chip-machines -p chip-cam -p chip-project -p chip-cli -p chip-gui --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-demos --test "*"
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-project/src/validation.rs crates/chip-project/src/backplot.rs crates/chip-cli/src/commands/sketch.rs crates/chip-gui/src/panels/welcome_gallery.rs crates/chip-cam/src/workholding/*.rs
```
