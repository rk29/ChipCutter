# Milestone p44-m4 Implementation Plan — CAD, Sketch, Simulation/GPU, & Project Persistence BDD Expansion

## Goal

Expand behavioral test coverage across ChipCutter's CAD/mesh/vector import pipelines (`chip-mesh-io`, `chip-cad`, `chip-sketch`, `chip-tools`), project bundle security and schema migration (`chip-project`), GPU volumetric/rotary simulation parity and timeline scrubbing (`chip-stock/src/gpu/`, `chip-sim`), periodic B-Rep surfaces and entity metrology (`chip-cad`), and the built-in sample/fixture catalog (`chip-demos`, `chip-fixtures`) by extending existing closed-set `StepParam` enums, adding minimal parameterized step templates, and untagging `14` new Active scenarios across `6` new `.feature` files—passing `100%` across all `4` BDD drivers (`in-process`, `cli`, `gui`, `mcp`) with zero `Not Yet Supported` rows and full Rule 4 negative-test coverage.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m4` / `../ChipCutter-wt-p44-m4`
- **Baseline Uncovered Opportunity Targeted (`v0.43.0` ledger):**
  - `chip-mesh-io`: `18.52%` lines (`748` uncovered L / `218` uncovered B) — 3MF native units & multi-object, OBJ N-gon triangulation, 3MF zip-bomb protection
  - `chip-cad`: `39.56%` lines (`5,354` uncovered L / `1,897` uncovered B) — torus/cone/fillet periodic surfaces, shifted loop-edge reload rebinding, edge-length / bore-to-face / mesh-hit-distance metrology
  - `chip-sketch`: `45.41%` lines (`1,747` uncovered L / `347` uncovered B) — slot / regular-polygon / arc-polyline / linear-hole-grid primitives, entity move/remove edits, DXF arcs/splines/blocks, SVG nested transforms, corrupt TTF error handling
  - `chip-project`: `70.24%` lines (`3,629` uncovered L / `1,296` uncovered B) — all `5` previously unexercised `.chipz` `BundleError` variants (`ArchiveTooLarge`, `ExternalAssetBlocked`, `MissingProjectToml`, `MissingModelBytes`, `ModelHashMismatch`), schema v1→v2 migration, Fusion 360 `.json` tool library import (`chip-tools`: `1,143` uncovered L)
  - `chip-stock` & `chip-sim`: `64.87%` / `79.49%` lines (`5,020` + `625` uncovered L / `1,074` + `199` uncovered B) — GPU compute volumetric 3D (`tridexel.rs`, `bvh.rs`, `metrics.rs`) and rotary 4th-axis (`cylindrical.rs`) parity against CPU reference under `WGPU_BACKEND=vulkan` (Lavapipe), midpoint/crash-timestamp timeline scrubbing, and `shank-collision` diagnostic reporting
  - `chip-demos` & `chip-fixtures`: `9.66%` / `38.10%` lines (`6,496` + `1,459` uncovered L / `997` + `52` uncovered B) — built-in sample & tutorial catalog materialization lifting `All (20)` line coverage toward the `>= 69.88%` phase target
- **Files:**
  - `crates/chip-bdd/src/steps/params/cad_cam_post.rs` — extend `ImportAssetKind`, `InvalidAssetFixture`, `InvalidAssetFault`, `StepRevisionChange`, `CadMeasurementMetric`; add `SketchPrimitiveKind`, `SketchEntityEdit`, `SampleCategoryKind`
  - `crates/chip-bdd/src/steps/params/setups_sim.rs` — extend `StockSimMode`, `SimDiagnosticKind`; add `TimelineScrubPoint`
  - `crates/chip-bdd/src/steps/params/contextual.rs` & `crates/chip-bdd/src/context.rs` — extend `ModelArchetype` with `TorusConeFilletHousing` (`torus-cone-fillet-housing`)
  - `crates/chip-bdd/src/steps/params/mod.rs` — register new `StepParam` enums (`SketchPrimitiveKind`, `SketchEntityEdit`, `TimelineScrubPoint`, `SampleCategoryKind`)
  - `crates/chip-bdd/src/steps/cad/`, `crates/chip-bdd/src/steps/sketches.rs`, `crates/chip-bdd/src/steps/project.rs`, `crates/chip-bdd/src/steps/simulation/` — wire parameterized step bindings reusing existing step templates wherever possible
  - `crates/chip-bdd/src/driver/mod.rs` & `crates/chip-bdd/src/driver/{in_process,cli,gui,mcp}/` — implement any missing driver hooks for GPU stock-sim mode selection, timeline scrub queries, sketch primitive CRUD/edits, `.chipz` security fault injection, entity measurements, and built-in sample category loading
  - `crates/chip-bdd/src/builders/` — deterministic fixture generators (3MF native-units & multi-object, OBJ N-gon mesh, 3MF zip-bomb, DXF arcs/splines/blocks, SVG nested transforms, corrupt TTF, Fusion 360 `.json` library, torus-cone-fillet STEP housing, shifted loop-edge STEP revision, and `.chipz` fault archives)
  - `crates/chip-bdd/src/p44_negative_tests.rs` *(or extending the Phase 44 negative test module)* — Rule 4 negative unit tests for every new/extended `StepParam` variant and step template
  - `crates/chip-cad/`, `crates/chip-mesh-io/`, `crates/chip-sketch/`, `crates/chip-project/`, `crates/chip-stock/`, `crates/chip-sim/` *(only if new scenarios uncover genuine edge-case bugs in parsing, GPU parity, or error reporting)*
  - `behavior/cad/mesh_formats_and_errors.feature` — untag `2` scenarios
  - `behavior/sketches/sketch_primitives_and_vectors.feature` — untag `3` scenarios
  - `behavior/project/persistence_security_and_migration.feature` — untag `2` scenarios
  - `behavior/simulation/gpu_parity_and_timeline_scrub.feature` — untag `3` scenarios
  - `behavior/cad/periodic_surfaces_and_entity_measure.feature` — untag `2` scenarios
  - `behavior/project/builtin_sample_catalog_coverage.feature` — untag `2` scenarios
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 invariants preserved (core crates remain UI-agnostic; `chip-stock`'s optional `gpu-compute` remains headless-safe; canonical `f64` millimeter kernel).
  - Strictly `kebab-case` closed-set `StepParam` variants with zero unused enum variants and zero unused step bindings (`StepRegistry::audit_scenarios` + `StepRegistry::validate_templates`).
  - Zero modifications to any of the `83` pre-existing `.feature` files (`behavior/RULES.md` Rule 5).
  - Every new or touched `.rs` file stays strictly `<= 2,500` LOC.
  - All `14` newly untagged scenarios pass deterministically across `CHIP_BDD_SEEDS=3` on all `4` drivers (`in-process`, `cli`, `gui`, `mcp`) with zero `Not Yet Supported` outcomes.

---

## Proposed Changes

### 1. Closed-Set `StepParam` Extensions & New Parameter Enums (`Rule 1` & `Rule 4`)
Maximize reuse of existing step templates (`given_import_asset`, `given_invalid_asset_fixture`, `when_load_invalid_asset`, `when_run_stock_sim`, `then_sim_reports_diagnostic`, `given_model_archetype`, `when_reload_step_revision`, `when_measure_cad`) by extending their closed-set `StepParam` enums rather than proliferating one-off literal steps:

- **`ImportAssetKind`** (`crates/chip-bdd/src/steps/params/cad_cam_post.rs`):
  - Add `3mf-native-units`, `3mf-multi-object`, `obj-ngon-mesh`, `dxf-arcs-splines-blocks`, `svg-nested-transforms`, `fusion-360-json-library`.
- **`InvalidAssetFixture` & `InvalidAssetFault`** (`crates/chip-bdd/src/steps/params/cad_cam_post.rs`):
  - Add `3mf-zip-bomb` and `corrupt-ttf-font`.
  - Add explicit variants covering all `5` previously unexercised `chip_project::bundle::BundleError` paths:
    - `archive-too-large` (`BundleError::ArchiveTooLarge`)
    - `external-asset-blocked` (`BundleError::ExternalAssetBlocked`)
    - `missing-project-toml` (`BundleError::MissingProjectToml`)
    - `missing-model-bytes` (`BundleError::MissingModelBytes`)
    - `model-hash-mismatch` (`BundleError::ModelHashMismatch`)
- **`SketchPrimitiveKind` & `SketchEntityEdit`** *(NEW in `cad_cam_post.rs`)*:
  - `SketchPrimitiveKind`: `slot`, `regular-polygon`, `arc-polyline`, `linear-hole-grid`.
  - `SketchEntityEdit`: `move`, `remove`.
- **`StockSimMode` & `SimDiagnosticKind` & `TimelineScrubPoint`** (`crates/chip-bdd/src/steps/params/setups_sim.rs`):
  - Extend `StockSimMode`: `gpu-volumetric-3d`, `gpu-rotary-4-axis`.
  - Extend `SimDiagnosticKind`: `shank-collision`.
  - Add `TimelineScrubPoint`: `midpoint`, `crash-timestamp`.
- **`ModelArchetype`, `StepRevisionChange`, `CadMeasurementMetric`, `SampleCategoryKind`**:
  - Extend `ModelArchetype` (`context.rs` + `contextual.rs`): `torus-cone-fillet-housing`.
  - Extend `StepRevisionChange` (`cad_cam_post.rs`): `shifted-loop-edge`.
  - Extend `CadMeasurementMetric` (`cad_cam_post.rs`): `edge-length`, `bore-to-face`, `mesh-hit-distance`.
  - Add `SampleCategoryKind` (`cad_cam_post.rs`): closed-set `kebab-case` categories matching ChipCutter's built-in sample/tutorial families in `chip-demos` (e.g., `milling-2d`, `surface-3d`, `rotary-4-axis`, `two-sided-and-fixture-plate`, `undercut-and-deburr`, `tutorials-and-showcase`).

### 2. Mesh Formats, Vector Import, & Sketch Primitive Step Bindings
- **Mesh Formats & Zip-Bomb Guards (`behavior/cad/mesh_formats_and_errors.feature`):**
  - Generate valid native-unit 3MF (millimeter/inch scale verification), multi-object 3MF (multiple `<object>` components merged with transforms), and OBJ files containing quad/pentagon N-gons (exercising fan/ear-clip triangulation in `chip-mesh-io/src/obj.rs` and `threemf.rs`).
  - Generate a compressed 3MF archive exceeding the decompression guard (`3mf-zip-bomb`) and assert deterministic structured rejection without panic or OOM across all `4` drivers.
- **Sketch Primitives, Vector Importers, & Font Error Paths (`behavior/sketches/sketch_primitives_and_vectors.feature`):**
  - Wire sketch authoring steps for `slot`, `regular-polygon`, `arc-polyline`, and `linear-hole-grid`, plus `move` and `remove` entity mutations (`chip-sketch`), verifying resulting closed loops generate valid toolpaths and cleanly reflect removals/translations.
  - Exercise `dxf-arcs-splines-blocks` (DXF `ARC`, `SPLINE`, `BLOCK`/`INSERT` transforms) and `svg-nested-transforms` (nested `<g transform="...">` matrix composition, cubic/quadratic Beziers) and assert exact millimeter bounding dimensions.
  - Exercise `corrupt-ttf-font` against TrueType text outline extraction (`chip-sketch`) and assert graceful structured error reporting without panicking.

### 3. Project Persistence Security, Migration, & Built-In Sample Catalog
- **Bundle Security, Migration, & Fusion 360 JSON (`behavior/project/persistence_security_and_migration.feature`):**
  - Build targeted `.chipz` archives and pack requests exercising every missing `BundleError` variant (`ArchiveTooLarge`, `ExternalAssetBlocked`, `MissingProjectToml`, `MissingModelBytes`, `ModelHashMismatch`), verifying exact structured error classification across `in-process`, `cli`, `gui`, and `mcp`.
  - Exercise `schema_version = 1` legacy `.chip.toml` migration into `schema_version = 2` (preserving setups, tools, operations, and stock definitions losslessly) and `fusion-360-json-library` tool import (`chip-tools`) verifying cutter geometry, flute counts, and preset parameters round-trip cleanly.
- **Built-In Sample Catalog (`behavior/project/builtin_sample_catalog_coverage.feature`):**
  - Wire parameterized sample-catalog loading and structural validation across `SampleCategoryKind` categories so every built-in sample family in `chip-demos` (and its backing `builtin://` STEP/mesh/vector assets in `chip-fixtures`) is instantiated, validated (`document` integrity, setup/operation completeness, non-empty geometry), and verified across all `4` drivers.

### 4. GPU Volumetric/Rotary Simulation Parity, Timeline Scrub, & Periodic B-Rep Metrology
- **GPU Compute Parity & Timeline Scrubbing (`behavior/simulation/gpu_parity_and_timeline_scrub.feature`):**
  - Exercise `StockSimMode::GpuVolumetric3d` (`chip-stock/src/gpu/{tridexel,bvh,metrics,snapshot,context,backend}.rs`) and `StockSimMode::GpuRotary4Axis` (`chip-stock/src/gpu/cylindrical.rs`) under `WGPU_BACKEND=vulkan` (Lavapipe software Vulkan) and compare removed volume, remaining stock bounds, and gouge/crash outcomes against the CPU reference engine within tight geometric tolerances.
  - Exercise timeline scrubbing (`TimelineScrubPoint::{Midpoint, CrashTimestamp}`) verifying monotonic material removal between `0%`, `midpoint`, and `100%`, exact tool position / active span / diagnostic alignment at `crash-timestamp`, and explicit `SimDiagnosticKind::ShankCollision` detection on a deep narrow pocket with short flute length.
- **Periodic B-Rep Surfaces & Entity Metrology (`behavior/cad/periodic_surfaces_and_entity_measure.feature`):**
  - Build a deterministic STEP fixture for `ModelArchetype::TorusConeFilletHousing` combining toroidal fillets, conical countersinks/chamfers, cylindrical bores, and planar faces to exercise periodic surface tessellation, normal evaluation, and feature extraction in `chip-cad`.
  - Exercise `StepRevisionChange::ShiftedLoopEdge` reload rebinding (`chip-project/src/reload.rs`) asserting associative edge-loop rematching and accurate dirty flagging.
  - Exercise `CadMeasurementMetric::{EdgeLength, BoreToFace, MeshHitDistance}` asserting exact `f64` millimeter measurements against analytic reference values across all `4` drivers.

### 5. Rule 4 Negative Tests
- Add targeted unit tests verifying every newly added `StepParam` enum and variant rejects unknown/misspelled/camelCase tokens cleanly (`parse(...) == None`), every template validates with zero ambiguity, and negative failure paths (`3mf-zip-bomb`, `corrupt-ttf-font`, all `5` `.chipz` `BundleError`s, `shank-collision`) genuinely fail/diagnose when expected rather than silently passing.

---

## BDD Scenarios Planned

Untags **`14` scenarios** across **`6` new `.feature` files** (bringing cumulative Phase 44 active totals from `257` after `p44-m3` to `271` across `93` `.feature` files):

| Feature File | Scenarios Untagged | Target Crates & Capabilities | 4-Driver Parity (`in-process`, `cli`, `gui`, `mcp`) |
|---|---:|---|---|
| `behavior/cad/mesh_formats_and_errors.feature` | `2` | `chip-mesh-io`: 3MF native-units & multi-object, OBJ N-gon triangulation, 3MF zip-bomb rejection | All `4` drivers pass (`0` NYS) |
| `behavior/sketches/sketch_primitives_and_vectors.feature` | `3` | `chip-sketch`: slot/polygon/arc-polyline/hole-grid + move/remove edits, DXF arcs/splines/blocks, SVG nested transforms, corrupt TTF rejection | All `4` drivers pass (`0` NYS) |
| `behavior/project/persistence_security_and_migration.feature` | `2` | `chip-project`, `chip-tools`: 5 `.chipz` `BundleError` guards, schema v1→v2 migration, Fusion 360 `.json` library import | All `4` drivers pass (`0` NYS) |
| `behavior/simulation/gpu_parity_and_timeline_scrub.feature` | `3` | `chip-stock/src/gpu/`, `chip-sim`: GPU volumetric 3D & rotary 4th-axis vs. CPU parity (Lavapipe Vulkan), midpoint & crash-timestamp timeline scrub, `shank-collision` diagnostic | All `4` drivers pass (`0` NYS) |
| `behavior/cad/periodic_surfaces_and_entity_measure.feature` | `2` | `chip-cad`, `chip-project`: torus-cone-fillet STEP surface extraction, shifted loop-edge reload rebinding, edge-length / bore-to-face / mesh-hit-distance metrology | All `4` drivers pass (`0` NYS) |
| `behavior/project/builtin_sample_catalog_coverage.feature` | `2` | `chip-demos`, `chip-fixtures`: built-in sample & tutorial catalog instantiation and asset/project validation | All `4` drivers pass (`0` NYS) |

- **Rule 4 Negative Tests:** All new/extended `StepParam` enums and error assertions covered by unit tests in `crates/chip-bdd`.

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
2. **Unit, Negative, & Workspace Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-mesh-io -p chip-cad -p chip-sketch -p chip-project -p chip-stock -p chip-sim -p chip-demos -p chip-fixtures`
3. **4-Driver BDD Execution & Multi-Seed Determinism:**
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Step-Stats Parity & Hygiene Audits:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm zero modifications to any of the `83` pre-existing `.feature` files and every modified/added `.rs` file stays `<= 2,500` LOC.
