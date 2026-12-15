[Phase 45 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p45-m3 Implementation Plan — Honest BDD Coverage for `chip-cad` & `chip-project`

## Goals & Coverage Targets

Remove hidden STEP geometry injections (`H9`), false all-sample generation assertions (`H11`), and mismatched pack-vs-unpack bundle matrices (`M2`) while lifting both `chip-cad` and `chip-project` cleanly above **80%** combined BDD line coverage (`v0.44.0` baseline from `docs/bdd-coverage.json`, `schema_version = 2`). A centerpiece of this milestone is exercising `crates/chip-project/src/dispatcher.rs` (`1,664` LOC — `JobDispatcher::dispatch_operations`, worker pool, staged progress reporting, and cancellation), which currently has **0% BDD coverage** (`0` calls to `dispatch_operations` across the entire BDD suite).

| Crate | `v0.44.0` Combined Line % | Covered / Total | Uncovered | Lines Needed for 80% | Est. Honest Lift | Expected Post-Milestone % |
|---|---:|---:|---:|---:|---:|---:|
| `chip-cad` | **70.97%** | `6,287 / 8,859` | `2,572` | **`+801`** | `~1,090 L` | **~81–84%** |
| `chip-project` | **74.86%** | `9,137 / 12,205` | `3,068` | **`+627`** | `~940 L` | **~83–86%** |
| **Milestone Total** | — | **`15,424 / 21,064`** | **`5,640`** | **`+1,428`** | **`~2,030 L`** | **Both crates `>= 81%`** |

Untags **`14` incoming `@ignore` scenarios** across **`2` `.feature` files**:
- `behavior/cad/step_surfaces_picking_and_topology.feature` (`8` scenarios)
- `behavior/project/background_dispatch_cache_and_validation.feature` (`6` scenarios)

---

## Stretched-Step Cleanup Plan

Phase 45 includes explicit user-approved refactors (per `behavior/RULES.md` Rule 5) to make existing CAD reload, sample catalog, and bundle security scenarios 100% honest:

| Cleanup ID | Step / Feature Location | Implementation Location | Defect Removed & Concrete Refactor |
|---|---|---|---|
| **H9** | `"And I reload a revised STEP model with shifted-loop-edge"` in `behavior/cad/periodic_surfaces_and_entity_measure.feature:12` | `crates/chip-bdd/src/steps/cad/mesh_formats_p44.rs:708–710`, `752–982` (`verify_extended_periodic_step_variants`) | Remove the hidden 230-LOC call (`verify_extended_periodic_step_variants`) that synthesized and imported three unrelated STEP models (`perforated_12_hole_plate.step`, `stepped_holed_cyl.step`, `periodic_helical_sweep.step`) inside the associative reload step. Keep the reload step strictly focused on reloading the revised torus-cone-fillet model. Move perforated multi-hole planar earcut and NURBS/periodic surface imports into honest dedicated scenarios in `behavior/cad/step_surfaces_picking_and_topology.feature` (and keep low-level synthetic kernel geometry checks in `crates/chip-cad` integration tests). |
| **H11** | `"When I open the {category} built-in sample project"` & `"Then every opened built-in sample project generates valid toolpaths cleanly"` in `behavior/project/builtin_sample_catalog_coverage.feature` | `crates/chip-bdd/src/steps/project_p44.rs:800–1048` (`try_generate_opened_builtin_samples` at L980–982) | Fix the double dishonesty where singular Gherkin phrasing secretly opened 3–18 projects per step (50 total) while L980–982 silently skipped **27 of 32** non-primary samples (`!is_primary_generate_sample(sid)`), directly contradicting `"every opened built-in sample project generates valid toolpaths cleanly"`. Refactor the feature and step so either: (a) each step opens an explicit representative sample per category and generates **100%** of opened samples with zero silent skips, or (b) plural phrasing (`built-in sample projects`) explicitly matches every opened sample and every opened sample is validated/generated transparently without a hidden skip filter. |
| **M2** | Scenario 2 (`chipz-security-matrix` + `"When I attempt to unpack the invalid chipz-bundles"`) in `behavior/project/persistence_security_and_migration.feature:14–23` | `crates/chip-bdd/src/steps/project_p44.rs:597–670` (`try_attempt_unpack_security_matrix`) | Fix the pack-vs-unpack wording mismatch where `"attempt to unpack"` actually called `world.driver.attempt_pack_bundle(...)` for `chipz-external-asset` (L641–645) and `chipz-missing-model` (L651–655). Split the 5-in-1 `chipz-security-matrix` mega-fixture into explicit single-fault pack vs. unpack scenarios using `"When I attempt to pack..."` for pack rejections (`chipz-external-asset`, `chipz-missing-model`) and `"When I attempt to unpack..."` for archive unpack rejections (`chipz-oversized-archive`, `chipz-missing-manifest`, `chipz-checksum-mismatch`). |

---

## Honest Step Reuse & Narrow Atomic Step / Enum Design

> [!IMPORTANT]
> **Anti-Pattern Guardrail:** `p45-m3` adds **ZERO** variants to `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, `SampleCategoryKind` bundles, or `OpPassModifier` macros, and reduces (never adds) hidden `try_*` side-channel interceptors. Every `StepParam` token is lowercase ASCII `kebab-case`, zero unconstrained `str`/`f64` wildcards are allowed, and geometry dimensions are generated via `GenCtx`.

### 1. `chip-cad` (`step_periodic/`, `step_assembly.rs`, `picking.rs`, `topology.rs`, `measurement.rs`, `transform.rs`, `rematch.rs`)
- **Reused Atomic Steps:** `When I import the {asset:ImportAssetKind}`, `When I measure ...`, `When I reload a revised STEP model with {change:StepRevisionChange}`.
- **Narrow Atomic Steps & Closed-Set Enums (`crates/chip-bdd/src/steps/params/cad_cam_post.rs`):**
  - `ImportAssetKind`: `nurbs-bspline-shell-step` (B-spline/NURBS surface tessellation in `monstertruck_kernel.rs` / `step_periodic/`), `spherical-dome-step` (analytic spherical surface tessellation), `multi-hole-plate-step` (planar face with multiple internal hole loops in `step_periodic/planar.rs`), `nested-srrwt-assembly-step` (recursive `SHAPE_REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION` in `step_assembly.rs`).
  - `CadPickFilter` (`faces-only`, `edges-only`, `edge-loops`, `cylindrical-holes-only` matching `chip_cad::picking::PickFilter`) bound to `When I pick a {filter:CadPickFilter} on the imported part`, asserting hit target kind and outward face normal via `CadPicker`.
  - `TopologyExpansionRule` (`open-edge-chain`, `coplanar-faces`, `same-diameter-holes`, `coaxial-bore-faces`) bound to `When I expand the CAD selection by {rule:TopologyExpansionRule}`, exercising `TopologyGraph::find_open_edge_chain`, `find_coplanar_faces`, `find_same_diameter_holes`, and `expand_coaxial_hole_faces` in `topology.rs`.
  - `CadMeasurementMetric`: extend with `vertex-to-vertex`, `point-to-plane`, and `coaxial-bore-alignment` exercising `measure_pair` and copyable readout formatting in `measurement.rs`.
  - `ModelTransformAction` (`convert-y-up-to-z-up`, `mirror-across-yz-plane`) bound to `When I apply the {action:ModelTransformAction} model transform`, exercising `ModelTransform::y_up_to_z_up` and mirrored winding/normal preservation in `transform.rs`.
  - `StepRevisionChange`: add `removed-loop-edge` and `ambiguous-twin-face` to exercise `RematchOutcome` missing-loop warning and ambiguous face-rematch diagnostics in `rematch.rs`.

### 2. `chip-project` (`dispatcher.rs`, `cache.rs`, `validation.rs`, `backplot.rs`, `document.rs`, `mutations.rs`)
- **Reused Atomic Steps:** `When I generate toolpaths for the setup`, `When I validate the project`, `When I save and reopen the project`, `Then project validation reports {outcome:ValidationOutcome}`.
- **Narrow Atomic Steps & Closed-Set Enums:**
  - **Background Dispatch (`dispatcher.rs` — 1,664 LOC currently at `0%`):**
    - `When I start background toolpath generation for the setup` -> calls `JobDispatcher::dispatch_operations` (via `BddDriver`) and drains `DispatcherEvent` / `GenerationProgressSnapshot` updates.
    - `When I cancel background toolpath generation` -> triggers `JobDispatcher` cancellation token mid-flight and verifies partial-result discard + clean recovery state.
    - `Then background generation reports staged progress and completes` / `Then background generation cancels cleanly without corrupting prior toolpaths`.
  - **Incremental Cache (`cache.rs`):**
    - `When I edit the stepover on the second operation only` / `When I edit a setup keep-out zone`
    - `Then the first operation reuses its cached toolpath while the edited operation regenerates` (asserts `ToolpathCache` hit count / `OperationInputHash` reuse vs. selective invalidation).
  - **Single-Fault Validation Rules (`validation.rs`):**
    - Closed-set `ProjectValidationFault` (`missing-tool-ref`, `zero-spindle-rpm`, `excluded-target-body`, `rotary-op-on-3-axis-machine`) bound to `Given the project has the {fault:ProjectValidationFault} configuration error` + `Then project validation flags the {fault:ProjectValidationFault} diagnostic`.
  - **Standalone Backplot Bindings (`backplot.rs`):**
    - `When I bind explicit {stock:BackplotStockChoice} stock and a tool library to the standalone backplot session` (`box-stock`, `cylinder-stock`) verifying `resolve_backplot_stock`, `resolve_backplot_tools`, and `run_gcode_backplot`.
  - **Pure-2D / Mesh Project Constructors & Reordering (`document.rs`, `mutations.rs`):**
    - `When I create a pure-2d sheet project and reorder its sketches and operations` asserting deterministic persisted order across save/reload.

---

## Scope, Disjoint Ownership, & Driver Wiring

- **Branch / Worktree:** `phase-45-m3` / `../ChipCutter-wt-p45-m3` (disjoint from `p45-m2`, `p45-m4`, and `p45-m5` step/feature files).
- **Owned Files:**
  - `crates/chip-bdd/src/steps/cad/mesh_formats_p44.rs` (H9 cleanup — lines 708–710 & 752–982 only, disjoint from `p45-m2`'s H8 lines 341–390; coordinate rebase if run in parallel or land after `p45-m2`)
  - `crates/chip-bdd/src/steps/cad/step_topology_p45.rs` *(NEW)* — STEP surfaces, filtered picking, topology expansion, extended measurement, Y-up/mirror transforms, and missing/ambiguous reload rematch
  - `crates/chip-bdd/src/steps/project_p44.rs` (H11 & M2 cleanups)
  - `crates/chip-bdd/src/steps/project_dispatch_cache_p45.rs` *(NEW)* — `JobDispatcher` progress/cancellation, `ToolpathCache` selective reuse, single-fault validation rules, backplot stock/tool bindings, pure-2D/mesh creation & reordering
  - `crates/chip-bdd/src/steps/params/cad_cam_post.rs` — narrow closed-set enums (`CadPickFilter`, `TopologyExpansionRule`, `ModelTransformAction`, `ProjectValidationFault`, `BackplotStockChoice`)
  - `crates/chip-bdd/src/driver/{mod,in_process,cli,gui,mcp}/` — wire `BddDriver` methods for `JobDispatcher` background execution/cancellation, filtered 3D picking, topology expansion, extended transforms, cache-reuse inspection, and entity reordering
  - `crates/chip-bdd/src/p45_m3_negative_tests.rs` *(NEW)* — Rule 4 negative assertion tests
  - `behavior/cad/periodic_surfaces_and_entity_measure.feature`, `behavior/project/builtin_sample_catalog_coverage.feature`, `behavior/project/persistence_security_and_migration.feature` (approved H9/H11/M2 cleanups)
  - `behavior/cad/step_surfaces_picking_and_topology.feature`, `behavior/project/background_dispatch_cache_and_validation.feature` (untag `@ignore`)
  - `crates/chip-cad/`, `crates/chip-project/` *(only for genuine bugs uncovered or migrated low-level STEP geometry unit tests)*
- **Driver Wiring Matrix (`0` `NotYetSupported`):**
  - **`chip-cad` (`8` scenarios):**
    - STEP surfaces (`2`), nested `SRRWT` assembly (`1`), extended metrology (`1`), Y-up/mirror transforms (`1`), and missing/ambiguous reload rematch (`1`) run across **all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`)**.
    - Filtered 3D picking (`1`) and interactive topology expansion (`1`) run on **`InProcess` + `GUI`** and return `StepError::NotApplicableToDriver` cleanly on `CLI` and `MCP`.
  - **`chip-project` (`6` scenarios):**
    - Incremental `ToolpathCache` reuse (`1`), single-fault validation (`1`), standalone backplot stock/tool bindings (`1`), and pure-2D sheet creation & reordering (`1`) run across **all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`)**.
    - Asynchronous `JobDispatcher` progress (`1`) and cancellation (`1`) run on **`InProcess` + `GUI`** (the desktop app's live background dispatcher surface) and return `StepError::NotApplicableToDriver` cleanly on synchronous one-shot `CLI` and `MCP` drivers.
- **Invariants Preserved:** `monstertruck` remains strictly encapsulated inside `chip-cad` (`CadKernel` trait); `chip-cad` and `chip-project` remain strictly UI-agnostic; deterministic `.chip.toml` ordering preserved; zero `unwrap()`/`expect()` in library crates; all modified `.rs` files stay `<= 2,500` LOC.

---

## Rule 4 Negative Assertion Unit Tests (`#[cfg(test)]`)

Add deterministic negative tests in `crates/chip-bdd/src/p45_m3_negative_tests.rs` proving every new or refactored `Then` assertion fails on defective state:
1. **STEP Surfaces & Assembly:** Reject missing curved/spherical/NURBS faces, un-triangulated multi-hole loops, and flattened identity transforms on nested `SRRWT` assemblies.
2. **Picking, Topology, Metrology, Transforms, & Rematch:** Reject wrong `PickTarget` filter matches or inward-pointing face normals; reject incomplete open-edge chains, non-coplanar faces, or missing coaxial bore faces; reject out-of-tolerance `vertex-to-vertex` / `point-to-plane` / `coaxial-bore-alignment` measurements; reject inverted normals after mirror transform; reject silently re-bound missing edges or suppressed ambiguity warnings on reload.
3. **Background Dispatch & Cache:** Reject zero `DispatcherEvent` progress updates, cancelled runs that overwrite previously valid toolpaths, or cache-reuse assertions when operation 1 was unnecessarily regenerated.
4. **Validation, Backplot Bindings, & Reordering:** Reject suppressed diagnostics for `missing-tool-ref`, `zero-spindle-rpm`, `excluded-target-body`, and `rotary-op-on-3-axis-machine`; reject auto-sized stock when explicit box/cylinder stock was bound; reject unchanged entity order after sketch/operation reorder; reject `builtin_sample_catalog_coverage` if any opened sample was skipped during generation (H11 guard).

---

## Incoming `@ignore` Scenarios Untagged (`2` Files, `14` Scenarios)

| Feature File | Scenarios Untagged | Target Crate & Subsystems | Drivers |
|---|---:|---|---|
| `behavior/cad/step_surfaces_picking_and_topology.feature` | `8` | `chip-cad`: B-spline/NURBS & spherical STEP (`monstertruck_kernel.rs`/`step_periodic/`), multi-hole planar earcut (`step_periodic/planar.rs`), nested `SRRWT` assemblies (`step_assembly.rs`), filtered 3D picking (`picking.rs`), topology expansion (`topology.rs`), extended measurement pairs (`measurement.rs`), Y-up & mirror transforms (`transform.rs`), missing/ambiguous reload rematch (`rematch.rs`) | IP, CLI, GUI, MCP (picking & topology: IP, GUI) |
| `behavior/project/background_dispatch_cache_and_validation.feature` | `6` | `chip-project`: `JobDispatcher` progress & worker pool (`dispatcher.rs`), mid-flight cancellation (`dispatcher.rs`), incremental `ToolpathCache` hit & selective invalidation (`cache.rs`), 4 individual validation error rules (`validation.rs`), explicit box/cylinder backplot stock & tool bindings (`backplot.rs`), pure-2D sheet creation & sketch/op reordering (`document.rs`/`mutations.rs`) | IP, CLI, GUI, MCP (async dispatch/cancel: IP, GUI) |

---

## Verification Plan

1. **Formatting & Lints:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **Owning Crate & BDD Meta-Audit Unit Tests:**
   - `cargo test --locked -p chip-cad -p chip-project`
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
3. **4-Driver BDD Execution (Single-Threaded Lavapipe Vulkan for GUI):**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
4. **Coverage & Step-Stats Verification:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Run targeted LLVM BDD coverage check confirming `chip-cad` and `chip-project` each exceed **80.0%** combined line coverage (and `crates/chip-project/src/dispatcher.rs` lifts from `0%` to substantive coverage).
