# Milestone p47-m2 Implementation Plan — Built-In Sample Project Warning Cleanup & 50-Sample Audit Gate

## Goal

Eliminate spurious GUI validation, material/preset mismatch, machine-limit, and machinability advisor warnings across ChipCutter's built-in sample and tutorial projects (`chip-demos` and `chip-project/src/wizards/flip_jig.rs`), introduce a reusable `best_preset_id_for_material` helper in `chip-demos`, explicitly handle golden-snapshot samples without breaking byte-for-byte CLI regression tests, and lock in an automated **50-sample `chip_demos::SAMPLE_CATALOG` regression gate** so future samples can never regress silently.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m2` / `../ChipCutter-wt-p47-m2` (Wave 1 — 100% disjoint from `p47-m1` and `p47-m3`)
- **Crates & Files Owned:**
  - `crates/chip-demos/src/`:
    - `lib.rs` — add `pub(crate) fn best_preset_id_for_material(tool: &Tool, material_id: &str) -> Option<String>` (preferring exact `material_id` match on `tool.presets`, falling back cleanly only when a tool explicitly declares a compatible preset) and `apply_matched_presets_for_setup(...)` helper where useful.
    - `milling_2d.rs` — fix `VCarveSignAndInlay` and `SvgBadgeSign`: assign `HARDWOOD_PLYWOOD_ID` as the setup/project workpiece material and bind explicit matched `preset_id` (and `clearing_preset_id` on V-carve clearing passes) via `best_preset_id_for_material`; ensure any inline custom tool sets `.with_material_id(HARDWOOD_PLYWOOD_ID)` on its cutting presets.
    - `tutorials_2d.rs` — fix `TutorialVCarveMedial` and `TutorialVCarveInlay` (`HARDWOOD_PLYWOOD_ID` + matched `preset_id` and `clearing_preset_id`), and fix `TutorialDrillBore` helical-bore safety settings (safe helix pitch/ramp angle, bore diameter vs. cutter diameter clearance, and valid plunge/retract heights).
    - `feature_samples.rs` & `showcase_samples.rs` — fix `DovetailRailKeyway` helical-bore safety parameters (ensure cutter diameter strictly `<` bore diameter with safe radial engagement, valid ramp angle/pitch, and matched material preset) and ensure any inline custom tools across all builders tag `.with_material_id(...)`.
    - `rotary_4axis.rs` & `tutorials_3d.rs` — assign explicit material-matched `preset_id` on rotary samples (`RotaryIndexedShaft`, `RotaryHelicalFlute`, `RotaryWrappedEngraving`, `RotaryCrankshaftFixture`, `RotaryBAxisFixture`, `TutorialRotaryAxialParallel`, `TutorialRotary4AxisFlowline`) and any remaining 3D tutorial operations missing explicit presets.
    - `catalog.rs` — add the comprehensive 50-sample zero-warning regression test suite iterating every entry in `chip_demos::SAMPLE_CATALOG` (`50` samples total).
  - `crates/chip-project/src/wizards/flip_jig.rs`:
    - Fix the alignment pin helical-bore safety parameters generated for `FlipJigSoftJaws` (ensure cutter diameter, helical ramp angle/pitch, stepdown, and material preset satisfy both `validate_project` and `analyze_project_machinability` with zero warnings).
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - `chip-demos` and `chip-project` remain strictly free of `egui`/`eframe`/`wgpu`.
  - Byte-for-byte parity on existing CLI golden G-code tests (`crates/chip-cli/tests/golden/`) is preserved without unintended drift.
  - Zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - Every touched `.rs` file remains `<= 2,500` LOC.

---

## Proposed Design

### 1. Material Preset Matching Helper (`crates/chip-demos/src/lib.rs`)

- Implement `best_preset_id_for_material(tool: &Tool, material_id: &str) -> Option<String>`:
  - Searches `tool.presets` for a preset whose `material_id.as_deref() == Some(material_id)` (using canonical material ID normalization from `chip-tools`).
  - Returns the first deterministic match (`preset.id.clone()`), guaranteeing `ProjectDocument::preset_match_summary()` reports `0` mismatched or unmatched operations whenever the tool library provides a matching preset.
- For every inline custom `Tool` constructed inside sample builders (`Tool::new(...)` with custom `CuttingPreset`s), attach `.with_material_id(setup_material_id)` so `preset_match_summary()` and `analyze_project_machinability()` recognize the preset's intended workpiece material rather than emitting an untagged-material warning.

### 2. Targeted Sample Fixes (Grounded in 50-Sample Audit)

1. **Wood / V-Carve & Vector Sign Samples:**
   - `VCarveSignAndInlay`, `SvgBadgeSign`, `TutorialVCarveMedial`, `TutorialVCarveInlay`:
     - Set project/setup workpiece material to `HARDWOOD_PLYWOOD_ID` (`"hardwood-plywood"`).
     - Assign `preset_id` (and `clearing_preset_id` for V-Carve clearing operations) using `best_preset_id_for_material(&tool, HARDWOOD_PLYWOOD_ID)`.
2. **Helical-Bore Safety Settings:**
   - `DovetailRailKeyway`, `FlipJigSoftJaws` (via `crates/chip-project/src/wizards/flip_jig.rs`), and `TutorialDrillBore`:
     - Audit cutter diameter vs. bore diameter, helical ramp angle (`<=` safe plunge/ramp threshold for workpiece material), helical pitch per revolution, and Z clearance/retract/top/bottom hierarchy so neither `validate_project` nor `analyze_project_machinability` emits helical-bore safety or excessive-engagement warnings.
3. **Rotary & Remaining Samples:**
   - Bind explicit material-matched `preset_id` on all rotary sample operations (`RotaryIndexedShaft`, `RotaryHelicalFlute`, `RotaryWrappedEngraving`, `RotaryCrankshaftFixture`, `RotaryBAxisFixture`, `TutorialRotaryAxialParallel`, `TutorialRotary4AxisFlowline`) and verify `validate_setup_machine_limits` passes cleanly against each sample's assigned machine definition.
4. **Explicit Policy for Golden-Snapshot Samples (`CamTortureBlock`, `RevisionDemoV1`, `ThreadMillManifold`):**
   - These three samples back locked CLI golden G-code / revision / thread-mill regression snapshots (`crates/chip-cli/tests/golden/`).
   - **Rule:** First verify whether updating their metadata (`preset_id` / material ID) changes emitted G-code bytes at all.
     - If updating metadata produces **zero golden G-code diff** (pure metadata/UI alignment while keeping speeds/feeds identical), apply the clean fix directly and verify every golden test passes unchanged.
     - If fixing a warning on any of those three samples would alter locked golden G-code feeds/speeds or move coordinates, **do not mutate the golden snapshots** without explicit user approval; instead record that specific `(SampleId, warning_code)` in a narrow, strictly documented, audited allowlist constant inside the 50-sample regression test (with a comment explaining the golden-snapshot lock) so every other warning across all 50 samples fails the test immediately.

### 3. Automated 50-Sample Zero-Warning Regression Gate (`crates/chip-demos/src/catalog.rs`)

- Add a `#[test]` (`all_50_builtin_samples_pass_zero_warning_audit`) iterating every `spec` in `chip_demos::SAMPLE_CATALOG` (`assert_eq!(SAMPLE_CATALOG.len(), 50)`):
  1. Build the sample (`SampleCatalog::build_project(spec.id, &SampleBuildContext::default())`) and resolve its CAD document (`SampleCatalog::load_cad(spec.id)` where applicable).
  2. Run `chip_project::validate_project(&project, cad.as_deref())` — assert `0` errors and `0` unexempted warnings.
  3. Run `project.preset_match_summary()` — assert `0` mismatched presets and `0` missing/unmatched preset warnings.
  4. For every setup, run `chip_project::validate_setup_machine_limits(&project, setup_idx, &machine)` — assert `0` machine travel/spindle/axis warnings or errors.
  5. Run `chip_project::analyze_project_machinability(&project, cad.as_deref(), &machine)` — assert `0` unexempted `Warning` or `Error` diagnostics (informational `Info` tips remain allowed unless flagged as warning/error).
  6. Print a clear failure summary naming `(sample_slug, check_name, diagnostic_message)` on any violation so regressions are trivial to diagnose.

---

## BDD Scenarios Prepared

- Prepares the built-in sample catalog and regression guarantees for `behavior/project/builtin_sample_zero_warnings.feature` (`2` scenarios, untagged in `p47-m6`).

---

## Verification Plan

1. **Sample Audit & Golden Parity Tests:**
   - `cargo test --locked -p chip-demos` (confirming `all_50_builtin_samples_pass_zero_warning_audit` passes across all `50` catalog entries).
   - `cargo test --locked -p chip-project` (confirming `flip_jig.rs` tests pass with zero warnings).
   - `cargo test --locked -p chip-cli` (confirming 100% byte-for-byte golden G-code parity).
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test docs_samples_parity` (confirming zero gallery/doc sample regressions).
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-demos -p chip-project -p chip-cli --all-targets -- -D warnings`
3. **File Size Guardrail Check:**
   - Confirm all touched `.rs` files remain `<= 2,500` LOC.
