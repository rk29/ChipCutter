# Milestone p40-m1 Implementation Plan — `WorldCursor`, `ModelFeatures`, Multi-Model `CliDriver`, & Mechanical Audits

## Goal

Lay the pure-Rust contextual builder foundation in `crates/chip-bdd` with **zero edits to any `.feature` files**: introduce `WorldCursor` (tracking active model/setup/operation/tool/sketch/fixture slots, semantic `SetupTag`/`OpTag` registries, `OpContextParams`, and `ContextSimPlan`), the `ModelFeatures` generated-geometry metadata contract, multi-model `world.model_files` materialization in `CliDriver`, reusable procedural model-archetype and contextual-world builders, opt-in `kebab-case` `StepParam` validation, and the mechanical `no_ambiguous_adjacent_contextual_ops` meta-audit test—keeping all `201` Active scenarios, `574/574` three-driver parity, and `v0.39.0` step statistics `100%` intact.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-40-m1` / `../ChipCutter-wt-p40-m1`
- **Crates & Files:**
  - `crates/chip-bdd/src/world.rs` — add `WorldCursor`, `SetupTag`, `OpTag`, `OpContextParams`, `ContextSimPlan`, `ModelFeatures`, and `model_files: BTreeMap<String, Vec<u8>>` to `BddWorld` alongside implicit project-init / cursor-reset helper methods (`ensure_contextual_project`, `reset_contextual_project`, `register_model_bytes`)
  - `crates/chip-bdd/src/builders/model_archetypes.rs` *(NEW)* — deterministic procedural STL/STEP archetype generators driven by `GenCtx` that return `(CadDocument, Vec<u8>, ModelFeatures)` with structured geometry metadata (part AABB, circular dome radius, hollow ring inner/outer radii, concave waisted bay extents, overhanging wall undercut zone, L-shaped raised boss & deck bounds, pocketed plate island center/radius, and through-hole descriptors)
  - `crates/chip-bdd/src/builders/world_context.rs` *(NEW)* — composable `WorldCursor` mutators for attaching archetypes to `BddWorld`, adding setups/stock presets auto-sized from `ModelFeatures`, resolving/registering cutters by `CutterClass`, appending operations with `OpTag` / `OpContextParams`, attaching boundary/fixture/fault modifiers to the active operation or setup, and building `ContextSimPlan`
  - `crates/chip-bdd/src/builders/mod.rs` — expose `pub mod model_archetypes;` and `pub mod world_context;`
  - `crates/chip-bdd/src/driver/cli/mod.rs` (and `crates/chip-bdd/src/driver/cli/{cam_ops,sim_post_bundle,workholding,orientation_workholding}.rs` + `crates/chip-bdd/src/driver/mod.rs` where requests pass model bytes) — materialize every entry in `world.model_files: BTreeMap<String, Vec<u8>>` into the scoped temp workspace cleanly while preserving full backward compatibility with `primary_model_bytes`
  - `crates/chip-bdd/src/template.rs` & `crates/chip-bdd/src/registry.rs` — add `pub fn is_valid_kebab_case(token: &str) -> bool` (`^[a-z0-9]+(-[a-z0-9]+)*$`), opt-in `const REQUIRE_KEBAB_CASE: bool = false` default on `StepParam` (or `register_kebab_param::<E>()`), and validation in `validate_param_type_spec` / `StepRegistry::validate_templates()` for opted-in contextual enums (leaving Phase 39's `58` prose enums undisturbed until `p40-m4`)
  - `crates/chip-bdd/tests/behavior_scenarios.rs` — add `#[test] fn no_ambiguous_adjacent_contextual_ops()` mechanically flagging identical consecutive operation-adding steps with no intervening distinguishing modifier
  - `crates/chip-bdd/src/template_tests.rs` & `crates/chip-bdd/src/tests.rs` — unit tests covering `is_valid_kebab_case`, opt-in kebab rejection, `WorldCursor` auto-init/reset & tag lookups, `ModelFeatures` invariants across `GenCtx` seeds, multi-model `CliDriver` workspace materialization, and `no_ambiguous_adjacent_contextual_ops` positive/negative cases
- **New Dependencies:** None (strictly pure Rust using `std` + existing workspace crates).
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - **Zero edits to any `.feature` files** (all `201` Active scenarios remain bit-for-bit untouched).
  - Zero unused step bindings and zero unused enum variants (`all_discovered_feature_steps_are_bound` stays strictly green; no speculative contextual step bindings or unused `StepParam` enums are registered in `build_default_registry()` until `p40-m2`).
  - `bdd-report --step-stats --json` and `scripts/update_progression.py --check-step-stats-parity` match `v0.39.0` identically.

---

## Proposed Changes

### 1. `WorldCursor`, Semantic Tags, `OpContextParams`, & `ContextSimPlan` (`world.rs`)
- Add `WorldCursor` to `BddWorld`:
  - Active slot cursors:
    - `active_model_id: Option<String>`
    - `active_setup_idx: Option<usize>` (kept synchronized with legacy `world.active_setup_idx` during `p40-m1`–`p40-m3` so existing steps continue operating seamlessly)
    - `active_op_idx: Option<usize>`
    - `active_tool_id: Option<String>`
    - `active_sketch_idx: Option<usize>`
    - `active_fixture_idx: Option<usize>`
  - Semantic tag registries:
    - `setup_tags: BTreeMap<SetupTag, usize>` (e.g., `Primary`, `Secondary`, `BoxStock`, `CylindricalStock`, `Op1Top`, `Op2Flipped`)
    - `op_tags: BTreeMap<OpTag, (usize, usize)>` (mapping semantic roles like `PrimaryRough`, `PrimaryFinish`, `ToolInside`, `ToolCenter`, `ToolOutside`, `NegativeOffset`, `FilledHoles`, `UnfilledHoles`, `FullPart`, `RestrictedRegion`, `ClosedPocket`, `OpenPocket`, `RestFinish` to `(setup_idx, op_idx)` so `Then` assertions look up operations by semantic contract rather than fragile hardcoded indices)
  - Per-operation contextual parameters:
    - `op_params: BTreeMap<(usize, usize), OpContextParams>` capturing generated offsets, extension distances, region bounds, expected cutter clearances, and fault expectations tied to each created operation.
  - Declarative simulation plan:
    - `sim_plan: ContextSimPlan` recording optional probe rays, gouge tolerance override, tab verification flag, fixture-encroachment override, spoilboard overcut expectation, surface-finish flag, and multi-setup mode—replacing ad-hoc cross-module peeking in `steps/simulation/setup_sim.rs` as scenarios migrate in `p40-m2`–`p40-m3`.
- **Implicit Project Initialization Helpers:**
  - `BddWorld::reset_contextual_project(&mut self)` creates a clean default `ProjectDocument`, clears `toolpath_cache`, `sim_results`, `driver_sim_results`, `posted_files`, `model_files`, `primary_model_bytes`, and resets `WorldCursor` + `ModelFeatures`.
  - Root contextual `Given` builders (`Given a {model:ModelArchetype} 3D model` or `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`) invoke `reset_contextual_project()` automatically when no explicit project exists yet (or when invoked as a root `Given`), keeping `Given a new empty project` exclusively for empty-project lifecycle tests.

### 2. `ModelFeatures` Generated-Geometry Metadata Contract (`builders/model_archetypes.rs`)
- Define `ModelFeatures` capturing exact `f64` generated dimensions and semantic feature anchors for every procedural archetype (zero hardcoded magic numbers leaked into `.feature` files, preserving Rule 1 + `GenCtx`):
  - Overall part bounding box (`min_mm: DVec3`, `max_mm: DVec3`, `size_mm: DVec3`)
  - Optional geometric descriptors (`outer_radius_mm`, `inner_hole_radius_mm`, `bay_depth_mm`, `overhang_z_mm`, `overhang_reach_mm`, `boss_bounds_xy`, `deck_z_mm`, `island_center_xy`, `island_radius_mm`, `pocket_bounds_xy`, `through_holes`)
  - Canonical relative filename and format tag (`Stl` vs `Step`) so archetypes used as procedural STL meshes are cleanly described as `3D model` / `part model`, while STEP/STL format-specific tests remain explicit.
- Implement deterministic `GenCtx`-driven archetype constructors for the core geometric equivalence classes needed by `p40-m2` (and extensible in `p40-m3`–`p40-m4`):
  - `circular-dome`, `hollow-ring`, `concave-waisted`, `overhanging-wall`, `machined-plate`, `l-shaped-raised-boss`, `pocketed-plate-with-island`, `prismatic-block`.
- Re-use canonical mesh/STEP helpers from `crates/chip-bdd/src/builders/geometry.rs` rather than duplicating triangle writers.

### 3. Multi-Model `CliDriver` Materialization (`driver/cli/mod.rs` & `driver/mod.rs`)
- Add `world.model_files: BTreeMap<String, Vec<u8>>` to `BddWorld` (automatically keeping `primary_model_bytes` synced for the primary part model).
- Extend `DriverGenerateRequest` / `DriverSimSetupRequest` (or pass `extra_model_files: &BTreeMap<String, Vec<u8>>` with default empty map) and `CliDriver::write_project_and_optional_model` so multi-model setups (e.g., part model + imported fixture mesh, or multi-part setups) materialize every referenced model file deterministically into the scoped temp workspace before invoking `chip_cli::run_from_args`.
- Add unit tests confirming single-model backward compatibility and multi-model file materialization on disk.

### 4. Opt-In `kebab-case` Validation & Mechanical Explicit-Contrasting-Modifier Audit
- **`is_valid_kebab_case(token: &str) -> bool` (`crates/chip-bdd/src/template.rs`):**
  - Returns `true` iff `token` is non-empty, contains only ASCII lowercase letters (`a`–`z`), ASCII digits (`0`–`9`), and hyphens (`-`), does not start or end with `-`, and contains no consecutive `--` (`^[a-z0-9]+(-[a-z0-9]+)*$`).
  - Rejects spaces, uppercase letters, underscores, punctuation, leading/trailing hyphens, and empty strings.
  - Add `StepTemplateError::InvalidKebabCaseVariant { type_name, variant }` and enforce it immediately during `register_param::<E>()` / `validate_templates()` for any `StepParam` with `const REQUIRE_KEBAB_CASE: bool = true` (defaulting `false` during `p40-m1`–`p40-m3` so Phase 39's `58` existing enums pass untouched until `p40-m4`, when the default/flag is removed and global strict enforcement activates unconditionally).
- **`no_ambiguous_adjacent_contextual_ops` (`crates/chip-bdd/tests/behavior_scenarios.rs`):**
  - Audits every discovered scenario in `ALL_SCENARIOS`: scans normalized `Given` steps (remembering Gherkin `And`/`But` inherit `StepKind::Given`) and flags any scenario containing two consecutive identical operation-adding steps (e.g., two back-to-back `a <op> operation` / `a <op> operation with ...` steps with zero intervening distinguishing modifier step).
  - Returns a clear diagnostic naming the `.feature` file, scenario title, and repeated step text, reminding authors to add an explicit contrasting modifier (e.g., `And a full-part boundary` vs. `And a selected-region boundary with half-part-region`).
  - Expose the audit predicate as a pure function in `chip_bdd` so unit tests in `crates/chip-bdd/src/tests.rs` verify both rejection of bare adjacent duplicates and acceptance of explicitly contrasted operation pairs.

---

## BDD Scenarios Planned

- **Zero `.feature` file modifications; zero new `@ignore` scenarios:**
  - All `201` existing Active scenarios remain Active and `100%` green across `InProcess`, `CLI`, and `GUI` (`574/574`, `0` `@ignore`, `0` `Not Yet Supported`).

---

## Verification Plan

1. **Unit Tests & Meta-Audits (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib` (verify `is_valid_kebab_case`, `WorldCursor` init/reset/tags, `ModelFeatures` determinism across multiple `GenCtx` seeds, multi-model `CliDriver` workspace helper, and `no_ambiguous_adjacent_contextual_ops` positive/negative unit tests)
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **Baseline Step-Stats & Rust↔Python Parity Unchanged:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm exact `v0.39.0` baseline preserved (`201` Active scenarios, `531` template-aware unique steps, `20.72%` reuse, `1.94×` ratio, `0` unused bindings, `0` unused enum variants).
3. **3-Driver Regression Check:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
