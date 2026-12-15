# 12 — Behavior-Driven Testing System (`behavior/` & `chip-bdd`)

## Overview
ChipCutter pairs its existing unit, physics-oracle, and golden-output test suites with a **Behavior-Driven Development (BDD)** test layer whose plain-text Gherkin specifications live in `behavior/` and are executed as first-class Rust tests by the internal workspace crate `crates/chip-bdd` (`publish = false`).

The system is governed by seven formal authoring rules in [behavior/RULES.md](../behavior/RULES.md) (using BCP 14 / RFC 2119 & RFC 8174 requirement terms):
1. **Rule 1 — Behaviorally Significant Setup Values:** Arbitrary dimensions, counts, IDs, and names are generated dynamically at test time within valid domain constraints and verified against those generated values; only values that alter code behavior appear in `Given`/`When`.
2. **Rule 2 — Independent Behaviors & Minimal Preconditions:** Each scenario tests one cohesive behavior with only its necessary preconditions.
3. **Rule 3 — Complete Coverage of Behaviors & Error Results *(Full-Suite Target)*:** Every user task, every disallowed action that should present an error, and every behavior-changing input combination is covered by at least one scenario.
4. **Rule 4 — Reusable Canonical Step Library:** Scenarios share canonical step phrasing backed by an independently unit-tested Rust step library to minimize duplicated test code.
5. **Rule 5 — Scenario Stability & Version-Boundary Governance:** `.feature` files change only when intended behavior changes; new behaviors may be added freely, while removals happen deliberately on planned version boundaries.
6. **Rule 6 — Persona-Grounded Vocabulary:** Every scenario targets a persona defined in `behavior/personas/*.md` and stays strictly within that persona's domain language.
7. **Rule 7 — User-Accessible Mechanisms:** Most scenario steps exercise mechanisms available to a real user, with narrow exceptions where a precondition cannot be produced inside the program (such as preparing a malformed external file to verify load-error handling).

---

## Directory Layout

The behavioral catalog comprises **292 Active scenarios** (**0 `@ignore`**, **0 `@disabled`**) across **96 `.feature` files** organized into 9 stable domain directories (plus formal personas and authoring rules):

```text
behavior/
├── RULES.md                                     # Authoritative BDD authoring rules (RFC 2119/8174)
├── personas/
│   ├── cnc-machinist.md                         # Primary CAD/CAM/CNC mill & router persona
│   └── signmaker.md                             # 2D vector / V-Carve router persona
├── automation/                                  # Standalone & embedded GUI MCP automation, auth/origin security, & viewport capture
├── cad/                                         # STEP/mesh import, transforms, reload, & measurement
├── cam/                                         # 2.5D, 3D, 4th-axis, V-Carve, threads, reach, & advisor
├── gui/                                         # Project tree, menus, undo/redo, hover safety, & viewport
├── post/                                        # ATC/split posting, dialects, threads, & profile guards
├── project/                                     # .chip.toml persistence/migration & .chipz bundles
├── setups/                                      # Stock, WCS, heights, rotary, workholding, & carryover
├── simulation/                                  # Heightmap, Tri-Dexel, cylindrical, crashes, & metrology
└── sketches/                                    # DXF/SVG import, parametric 2D/3D sketches, & typography
```

### Naming & Tagging Rationale (Rule 5)
- `.feature` files are organized by **stable domain subdirectory and descriptive slug** rather than sequential numeric prefixes, so new behaviors can be added anywhere and obsolete behaviors can be retired on version boundaries without renaming untouched scenario files.
- Gherkin `@tags` represent **domain taxonomy** (`@cad`, `@cam`, `@simulation`, `@post`, `@gui`, `@performance`), plus the two formal lifecycle status tags (`@ignore` and `@disabled`) defined below. Ad-hoc CI/runner flags (`@skip`, `@ci`, `@slow`, `@flaky`, `@seed`) MUST NOT appear in `.feature` files.

---

## Architecture: Compile-Time Gherkin Codegen to Native `#[test]`

ChipCutter parses `behavior/**/*.feature` at compile time and emits native Rust `#[test]` functions backed by a decoupled synchronous step registry:

```text
behavior/**/*.feature
        │
        ▼ (build-time: crates/chip-bdd/build.rs using `gherkin` parser)
generated_scenarios.rs  ──► one native `#[test] fn <domain>__<file>__<scenario>()`
        │                   per Gherkin scenario + deterministic scenario metadata
        ▼ (runtime: crates/chip-bdd)
   BddRunner::run_scenario(&ScenarioSpec, &StepRegistry)
        ├── ExecutionMode (Active | Ignored | Disabled)
        ├── DriverKind (InProcess | Cli | Gui | Mcp) via `CHIP_BDD_DRIVER` / `--driver`
        ├── GenCtx (deterministic seeded PRNG; CHIP_BDD_SEED / CHIP_BDD_SEEDS)
        ├── BddWorld (typed scenario state + `WorldCursor`/`ContextSimPlan` + `model_files`
        │             + `Box<dyn BddDriver>` + `driver_invoked` guard)
        └── StepRegistry (exact-literal + typed `template.rs` `{name:type}` / `(s)` dispatch
                          + global `kebab-case`, ambiguity, `unused_enum_variants`, &
                            `no_ambiguous_adjacent_contextual_ops` audits → `steps::*`)
```

### Architecture Comparison & Rationale

| Criterion | Alternative 1 (`cucumber` crate) | Alternative 2 (`gherkin` + custom sync harness) | Selected Design (`build.rs` codegen → native `#[test]`) |
|---|---|---|---|
| **Single source of truth (`behavior/**/*.feature`)** | Yes | Yes | **Yes** |
| **Native `cargo test` filtering & parallel execution** | Single binary (`harness = false`) | Single binary (`harness = false`) | **First-class `#[test]` per scenario** |
| **Workspace lint compatibility (`unsafe_code`, `unwrap_used`, `expect_used = "deny"`)** | Proc-macro expansions often need `#[allow(...)]` | Clean | **100% clean, zero proc-macros** |
| **Async runtime overhead (`tokio`/`futures`)** | Required | None | **None (100% synchronous)** |
| **Rule 5 decoupling (rename/merge Rust steps without editing `.feature` files)** | Tight attribute coupling | Clean via registry | **Clean via `StepRegistry` + aliases** |
| **Zero-drift guarantee** | Runtime failure | Runtime failure | **Compile-time parse check + automated step-binding audit test** |

---

## Scenario Execution Modes: Active vs. Ignored vs. Disabled

When planning incoming phase behaviors before code exists, documenting desired behaviors before a bug is fixed, or temporarily quarantining a scenario, `chip-bdd` distinguishes sharply between **ignored** tests and **disabled** tests:

| Mode | Gherkin Tag | Runs During `cargo test`? | Build Outcome on Failure | Intended Use |
|---|---|---|---|---|
| **Active** *(default)* | *(none)* | **Yes** | **Fails build** | Normal passing behavioral contract. Every step MUST resolve unambiguously. |
| **Ignored** *(planned or known failure)* | `@ignore` | **Yes** — executes every step normally | **Does NOT fail build** (records `IgnoredFailed` under `Ignored` on missing step binding or assertion failure, printing `[BDD IGNORED]` with seed & failing step; prints `[BDD IGNORED -> NOW PASSING]` if all steps pass so it can be un-ignored) | Incoming phase scenarios committed during planning before Rust step bindings or implementation exist, or behaviors currently failing against existing code and queued for a fix. Running them continuously ensures they do not silently rot or hide when ready to promote to Active. |
| **Disabled** *(skipped)* | `@disabled` | **No** — emitted with Rust's `#[ignore]` attribute (runs only if explicitly requested via `--ignored`) | Skipped | Scenarios that cannot safely execute yet (e.g., trigger a hang, abort, or require unavailable external tooling) and must be excluded from normal runs until remediated. |

### Planning (`@ignore`) → Implementation → Phase-Completion Lifecycle
1. **Planning:** When planning a new phase alongside `plans/pXXX-<short-name>/`, [`specs/10-roadmap.md`](10-roadmap.md), and [`BACKLOG.md`](../BACKLOG.md) (per [`PLANNING.md`](../PLANNING.md)), author the phase's incoming `.feature` scenarios under `behavior/` tagged `@ignore`. `StepRegistry::audit_scenarios` allows `StepError::MissingBinding` on `@ignore` (and `@disabled`) scenarios while still rejecting `StepError::AmbiguousBinding` everywhere and rejecting any `MissingBinding` on `Active` scenarios. Unbound `@ignore` steps execute cleanly as `ScenarioOutcome::IgnoredFailed` (counted strictly under `Ignored`, never `Failed` or `Not Yet Supported`).
2. **Implementation:** As each milestone implements a behavior across its applicable drivers (`InProcess`, `CLI`, `GUI`, `MCP`), bind its canonical steps in `crates/chip-bdd` and remove the `@ignore` tag so the scenario enters **Active** enforcement.
3. **Phase Completion & Release Gate (`--fail-on-ignored`):** **Zero `@ignore` scenarios** may remain before completing or releasing a phase. Running `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` exits non-zero if any driver reports `ignored_total > 0`. Any remaining `@ignore` scenario at phase end must either be verified and untagged or explicitly moved back to [`BACKLOG.md`](../BACKLOG.md) (in the same commit that removes/defers it from `plans/pXXX-<short-name>/000-overview.md` and `behavior/`).

### Constraints on Lifecycle Tags
- `@ignore` and `@disabled` are **mutually exclusive** on the same scenario; tagging a scenario with both fails the meta-audit.
- All scenarios (including `@ignore` and `@disabled`) are parsed at compile time and audited for persona compliance (Rule 6), forbidden runner-mechanic tags (Rule 5), and step-binding ambiguity; `Active` scenarios additionally enforce 100% step-binding completeness.
- `@ignore` and `@disabled` are temporary lifecycle states: before phase completion or release, every `@ignore` tag must be removed (promoted to **Active**) or the unimplemented behavior must be explicitly returned to [`BACKLOG.md`](../BACKLOG.md).

---

## Core Components of `crates/chip-bdd`

### 1. Build-Time Discovery & Codegen (`build.rs`)
- Recursively scans `../../behavior/**/*.feature` in deterministic sorted order and emits `cargo:rerun-if-changed` directives for `../../behavior` and every discovered subdirectory and `.feature` file.
- Parses each `.feature` file with the `gherkin` crate (`MIT OR Apache-2.0`, build-dependency only). Malformed Gherkin fails the build immediately.
- Determines each scenario's `ExecutionMode` (`Active`, `Ignored`, or `Disabled`) from combined feature + scenario tags.
- Emits a static `ALL_SCENARIOS: &[ScenarioSpec]` catalog plus one native `#[test]` function per scenario (`tests/behavior_scenarios.rs` includes `OUT_DIR/generated_scenarios.rs`), adding `#[ignore = "disabled via @disabled tag"]` only for `Disabled` scenarios.
- Does **not** map step prose directly to Rust identifiers; instead, each generated test invokes `chip_bdd::run_scenario_or_panic(&SPEC)` so Rust helpers can be refactored freely without touching `.feature` files.

### 2. Seeded Domain Generator (`GenCtx`, Rule 1)
- Every scenario run initializes `GenCtx` from a deterministic 64-bit SplitMix64 seed derived from FNV-1a(`scenario_id`) XOR `base_seed` XOR `iteration`.
- Environment overrides (kept entirely outside `.feature` files per Rule 5):
  - `CHIP_BDD_SEED=<u64>`: Pin all scenarios to a specific base seed for reproducing a failure.
  - `CHIP_BDD_SEEDS=<N>` (default `1`, e.g., `3` or `5` in thorough sweeps): Re-run every scenario across `N` distinct generated parameter sets to verify the equivalence class holds broadly rather than for one lucky number.
- `GenCtx` records every generated parameter (`name -> value`) into an audit log attached to `BddWorld`. On any failure, the report prints the exact `CHIP_BDD_SEED`, scenario path, failing step, and full table of generated parameters so failures are immediately reproducible.

### 3. Decoupled Step Registry, Parameterized Templates, & Shared Step Library (`template.rs`, `registry.rs`, `steps/`, Rules 1, 4, 7, 8 & 9)
- `StepRegistry` maps both exact-literal `(StepKind, canonical_pattern | alias)` bindings (`fn(&mut BddWorld) -> Result<(), StepError>`) and **typed parameterized step templates** (`crates/chip-bdd/src/template.rs`, `fn(&mut BddWorld, &StepArgs) -> Result<(), StepError>`) registered via `given_template` / `when_template` / `then_template` (or single-parameter helpers `given_param` / `when_param` / `then_param`).
- **Zero-Dependency Typed Template Grammar (`crates/chip-bdd/src/template.rs`):**
  - Placeholders use `{name:type}` syntax (`name` matching `[a-z][a-z0-9_]*`), supporting strictly typed integer counts (`usize`, `u32`, `i32`) and closed-set domain enums implementing `StepParam` (`TYPE_NAME`, `VARIANTS`, `parse`, registered via `register_param_type` from cohesive modules in `crates/chip-bdd/src/steps/params/{cad_cam_post,contextual,gui_mcp,setups_sim}.rs`).
  - Inline optional plural `(s)` suffixes attached to alphabetic stems (e.g., `connection(s)`, `agent(s)`, `diagnostic(s)`) match both singular and plural surface forms on word boundaries so `0 active connections`, `1 active connection`, and `2 active connections` resolve onto a single canonical template across both Rust (`chip-bdd`) and Python (`scripts/update_progression.py`).
  - **Strict Global `kebab-case` `StepParam` Enforcement (`template.rs` & `registry.rs`):** Every closed-set `StepParam` variant across all registered enums **MUST** match lowercase ASCII `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`), checked both at registration time by `validate_param_type_spec` (`is_valid_kebab_case`) and globally across `param_types` inside `StepRegistry::validate_templates()`, rejecting any non-kebab token with `StepTemplateError::InvalidKebabCaseVariant`. Single-token `kebab-case` parameters stay visually distinct from surrounding prose and match unambiguously without whitespace backtracking.
  - **Mechanical Rule 1 Wildcard Exclusion:** Unconstrained string (`str`, `string`, `text`) and floating-point (`f32`, `f64`, `float`) placeholder types are **deliberately excluded** and rejected at template registration time so arbitrary dimensions, names, or IDs can never leak into `.feature` files. Gherkin `Scenario Outline:` remains out of scope in favor of equivalence classes plus `GenCtx`.
  - **Static Soundness, Dead-Variant, & Contextual-Modifier Audits:** `StepRegistry::validate_templates()` rejects malformed templates, non-`kebab-case` variants, unregistered or disallowed placeholder types, literal-vs-template shadowing, and template-vs-template overlaps via bounded DFS witness generation (`MAX_WITNESS_VISITS`). `all_discovered_feature_steps_are_bound` enforces **`0` `unused_bindings`** and **`0` `unused_enum_variants`** across the entire catalog, and `no_ambiguous_adjacent_contextual_ops` (`audit_no_ambiguous_adjacent_contextual_ops` in `registry.rs`, wired into `tests/behavior_scenarios.rs`) mechanically rejects identical consecutive operation-adding contextual steps lacking an intervening distinguishing modifier.
- Every step handler returns `Result<(), StepError>` (zero `unwrap`/`expect`/`unsafe`, respecting workspace lints), routes exclusively through `world.driver` (`BddDriver`) with honest `NotApplicableToDriver` scoping and zero direct GUI state mutations (Rule 7), matches its literal Gherkin wording with zero hidden work or unasserted coverage-padding sweeps (Rule 8), and is mechanically audited in CI for atomic `StepParam` enum hygiene, zero driver bypasses, zero unasserted `let _ =` discards, and zero direct `.project_mut()` / `.global_tools_mut()` / `.prefs_mut()` calls inside `steps/` (Rule 9).
- **Composable Contextual `BddWorld` Builders (`context.rs`, `world.rs`, `builders/{model_archetypes,world_context}.rs`, `steps/contextual/`):**
  - **`WorldCursor` (`crates/chip-bdd/src/context.rs`):** Tracks the active scenario construction slots (`active_model_id`, `active_setup_idx`, `active_op_idx`, `active_tool_id`, `active_sketch_idx`, `active_fixture_idx`, `target_machine_id`, `target_post_profile_id`, `adaptive_fixture`), semantic **`SetupTag`** and **`OpTag`** registries (resolving contrasted setups and operations by role rather than fragile positional array indices), per-operation **`OpContextParams`** (carrying generated tool radii, offsets, tab/fault/V-Carve dimensions for `Then` assertions), and declarative **`ContextSimPlan`**.
  - **`ModelFeatures` & `ModelArchetype` (`builders/model_archetypes.rs`):** Every procedural 3D model archetype (`37` equivalence-class archetypes spanning STEP solids and STL meshes) emits a structured `ModelFeatures` descriptor with exact `GenCtx`-driven bounding boxes, holes, pockets, islands, threads, overhangs, and rotary geometry so downstream stock, boundary, fixture, and assertion steps auto-size without hardcoded dimensions. Root contextual steps (`BddWorld::reset_contextual_project` / `ensure_contextual_project`) implicitly initialize a clean `ProjectDocument` and reset `WorldCursor`.
  - **`ContextSimPlan` & Retired Shadow State:** Contextual steps declare simulation options (probe rays, gouge tolerance overrides, tab verification, surface-finish analysis, multi-setup carryover, spoilboard allowances, preferred engine/resolution) in `world.cursor.sim_plan`, applied cleanly via `builders::world_context::apply_sim_plan_to_request` in `steps/simulation/setup_sim.rs`—eliminating cross-module side-channel peeks and retiring six redundant top-level shadow state structs from `BddWorld` (`TwoSidedCarryoverState`, `AdaptiveFixtureState`, `HoldingTabsState`, `Finishing3dState`, `VCarveState`, and `AtcPostState`) alongside single-use boundary fields formerly carried in `CamBoundariesState`.
- **Self-testing the test library (Rule 4):** `crates/chip-bdd` includes unit tests directly exercising:
  1. `GenCtx` determinism, range bounds, and parameter logging.
  2. `template_tests.rs` & `context_tests.rs` verification of `{name:type}` parsing, `(s)` pluralization, strict global `kebab-case` enforcement (`is_valid_kebab_case`), mechanical rejection of `str`/`f64` wildcards, literal-vs-template and template-vs-template ambiguity witnesses, `unused_enum_variants`, `WorldCursor`/`ModelFeatures`/`ContextSimPlan` invariants, multi-model `CliDriver` materialization, and `audit_no_ambiguous_adjacent_contextual_ops`.
  3. `StepRegistry` binding completeness (`all_discovered_feature_steps_are_bound`), ambiguity detection, and `ExecutionMode` handling (`Ignored` runs without failing the build; `Disabled` is skipped; dual `@ignore` + `@disabled` is rejected).
  4. **Negative assertion unit tests** (`tests.rs`, `param_negative_tests.rs`, `param_negative_tests_m4.rs`, `p41_negative_tests.rs`, & `p42_negative_tests.rs`) proving that every consolidated `Then` assertion step/template genuinely fails when fed defective inputs (e.g., an out-of-bounds STEP Z-range, a fixture-colliding toolpath, a missing holding tab, an over-gouged 3D surface, a shifting browser eyeball, mismatched status bar connection counts, leaked network tokens, missing ATC `M6` sequences, invalid pocket/3D-clearing/inspector states, leaked setup-pose controls in Model Properties, cross-part gouge misattribution, or wrong G-code backplot line provenance).

### 4. Multi-Driver Architecture (`driver/`, `BddDriver`, Rule 5 & Rule 7)
To verify the **exact same `behavior/**/*.feature` scenarios** across every user-interface boundary without duplicating or adding runner/driver tags to `.feature` files (Rule 5), `BddWorld` delegates user actions through the polymorphic `BddDriver` trait (`crates/chip-bdd/src/driver/mod.rs`):

- **`InProcessDriver` (`in-process`, default):** Executes all 292 Active scenarios directly against ChipCutter's Rust workspace crates (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-stock`, `chip-sim`, `chip-post`, `chip-gcode`, `chip-project`, `chip-machines`, `chip-demos`, `chip-mcp`, `chip-gui`).
- **`CliDriver` (`cli`):** Drives the real `chipcutter` CLI parser and command dispatcher (`chip_cli::run_from_args(...)`) plus standalone `chip-mcp` transports against scoped temporary project workspaces and isolated `--config-dir` roots on disk — materializing primary and auxiliary CAD/fixture assets cleanly via `world.model_files: BTreeMap<String, Vec<u8>>` (`extra_model_files`) and asserting real exit codes, stdout/stderr, `--json` reports, `.chip.toml` authoring/migrations (including `builtin://sample/...` resolution), CL-data exports, `.nc`/`.ngc` G-code outputs, `.stl` exports, `.chipz` bundles, standalone `verify-gcode` backplot runs, and standalone MCP automation workflows across all **244** applicable domain behaviors. Returns `NotApplicableToDriver` solely for the **48** GUI-surface pointer/viewport/gallery/inspector/backplot-sync/status-bar/history scenarios.
- **`GuiDriver` (`gui`):** Drives a real headless **`ChipCutterApp::new_headless()`** instance via dialog-free programmatic action hooks in `crates/chip-gui/src/app/headless_api/` and its embedded opt-in Streamable HTTP MCP server (bypassing OS `rfd` dialogs, deterministically settling background `rayon` workers, and enforcing `suppress_prefs_save == true` + scoped config directories so `$HOME/.config/chipcutter` is never mutated), alongside headless `egui::Context` and offscreen `wgpu` viewport harnesses for `@gui` interaction, inspector, modal, shortcut, gizmo, gallery, backplot line sync, status bar, camera reset, heatmap legend, and responsiveness checks. Executes all **288** applicable scenarios and returns `NotApplicableToDriver` solely for the **4** strictly CLI-only subcommand/build scenarios.
- **`McpDriver` (`mcp`, Phase 44):** Drives the real in-process Model Context Protocol JSON-RPC 2.0 server (`McpServer<HeadlessMcpBackend>::handle_request` with `allow_write: true`, zero subprocess spawns, `cfg(test) = false`) over isolated `TempWorkspacePool` workspaces and scoped config directories (`crates/chip-bdd/src/driver/mcp/`), covering all **239** applicable CAM, CAD, Sketch, Setup, Workholding, Simulation, Backplot, Post, Project, Sample, and Automation scenarios with `0` `Not Yet Supported` and returning `NotApplicableToDriver` solely for the **53** GUI-only or strictly CLI-only scenarios.

#### Decomposed Atomic `BddDriver` Trait Surface
`BddDriver` (`crates/chip-bdd/src/driver/mod.rs`) exposes atomic domain primitives across CAD/mesh/vector/measurement, setups/workholding/wizards/orientation, sketches/keep-outs, CAM/reach/advisor/tools/profiles, validation/simulation/timeline-scrub/posting/bundles, standalone G-code backplot, built-in samples, and MCP automation across all four drivers (`in-process`, `cli`, `gui`, `mcp`).

#### Multi-Driver Parity Scoreboard (Phase 44 — Completed)
Every applicable scenario across the full **292-scenario** catalog (`96` `.feature` files) runs and passes across all four drivers (**1,063 / 1,063** total executions) with **0 failed**, **0 `@ignore`**, and **0 `Not Yet Supported`** (`bdd-report --driver all --fail-on-unsupported --fail-on-ignored`):

| Driver | Total | Applicable | Supported | Passed | Failed | Ignored | Disabled | Not Yet Supported | Not Applicable |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `in-process` | 292 | 292 | 292 | 292 | 0 | **0** | 0 | **0** | 0 |
| `cli` | 292 | 244 | 244 | 244 | 0 | **0** | 0 | **0** | 48 |
| `gui` | 292 | 288 | 288 | 288 | 0 | **0** | 0 | **0** | 4 |
| `mcp` | 292 | 239 | 239 | 239 | 0 | **0** | 0 | **0** | 53 |

#### Phase 44 4th MCP BDD Backend, N-Backend Coverage Pipeline, & Behavioral Coverage Expansion (`240` → `292` Active Scenarios; `p44-m1`–`p44-m7`)
Phase 44 added `DriverKind::Mcp` (`crates/chip-bdd/src/driver/mcp/`) after closing 28 `chip-mcp` schema/response parity gaps, upgraded the LLVM coverage pipeline to `schema_version = 2` N-backend deduplication, and authored, wired, and untagged **`52` new persona-grounded (`As a CNC Machinist` / `As a Signmaker`) BDD scenarios** across **`13` new `.feature` files** (with **zero modifications** to all `83` pre-existing `.feature` files under Rule 5) backed by Rule 4 negative assertion unit tests (`p44_negative_tests.rs`, `p44_m3_negative_tests.rs`, `p44_m4_negative_tests.rs`, `p44_m5_negative_tests.rs`, `p44_m6_negative_tests.rs`):
- **`behavior/automation/mcp_full_surface_and_resources.feature` (4 Active scenarios, `p44-m1`):** Core MCP tool workflows, all static & parameterized resources + 4 guided machinist prompts, default read-only + workspace-escape + `stdio` transport security, and live desktop GUI MCP tools.
- **`behavior/cam/untested_strategies_and_advisor.feature` (8), `behavior/post/post_dialects_and_controls.feature` (3), & `behavior/simulation/backplot_dialects_and_faults.feature` (2, `p44-m3`):** 3D Pencil, Rotary Wrap, Face Mill / Spot Drill / Bull-Nose / Thread / Slot / Dovetail / Deburr / Undercut strategies, Machinability Advisor hazards & fixes, Carvera / Carvera 4-Axis posts & extended-WCS rejection, and extended RS274NGC backplot dialects + 12 fault classes.
- **`behavior/cad/mesh_formats_and_errors.feature` (2), `behavior/sketches/sketch_primitives_and_vectors.feature` (3), `behavior/project/persistence_security_and_migration.feature` (2), `behavior/simulation/gpu_parity_and_timeline_scrub.feature` (3), `behavior/cad/periodic_surfaces_and_entity_measure.feature` (2), & `behavior/project/builtin_sample_catalog_coverage.feature` (2, `p44-m4`):** 3MF/OBJ/ASCII+Binary STL codecs, parametric sketch primitives/typography/complex DXF+SVG, schema migration & `.chipz` security, CPU-vs-GPU Heightmap/Tri-Dexel/Cylindrical parity & timeline scrubbing, periodic/perforated B-Rep STEP tessellation & entity measurement, and full built-in sample/tutorial catalog validation.
- **`behavior/automation/cli_full_subcommand_parity.feature` (6 Active scenarios, `p44-m5`):** Full headless `chipcutter` CLI subcommand surface, flags, JSON contracts, workholding/tools/machines/posts/sketch CRUD, `verify-gcode`, and strict error exit codes.
- **`behavior/gui/inspectors_and_modals.feature` (9) & `behavior/gui/workspace_shortcuts_and_gizmos.feature` (6, `p44-m6`):** All Operation/Setup/Sketch inspectors, Tool Library / Machine / Post / Settings / Project Properties / Wizard / Import modals (`<= 1.0 px` layout stability, plain ASCII glyphs), bottom panes, Backplot Inspector, Command Palette / shortcuts / menus / browser context menus, Welcome dialog, 3D Part Transform Gizmo (`G`/`R` snap + bypass + atomic Undo), and viewport overlays/picking/boundary previews.
- **Verified Phase 44 Template-Aware Step Reuse & Audit Health (`bdd-report --step-stats` & `update_progression.py --check-step-stats-parity`):**
  - **Catalog:** **`292` Active scenarios** across **`96` `.feature` files** (`0` `@ignore`, `0` `@disabled`), **`2,007`** total step invocations, **`1,063/1,063`** 4-driver parity verified across `CHIP_BDD_SEEDS=3`.
  - **Parameterized templates & global `kebab-case` enums:** **`84` registered templates** matching **`1,154`** step invocations (`57.5%`), **`0` non-`kebab-case` variants**.
  - **Template-aware reuse:** **`141 / 613`** reused canonical steps (**`23.00%`** reuse, **`3.27×`** reuse ratio, **`472`** single-use canonical steps; exact-string baseline: `178 / 1,072` = `16.60%`, `1.87×`).
  - **Audit health:** **`0` unused bindings**, **`0` unused `StepParam` enum variants**, **`0` non-`kebab-case` variants**, **`0` ambiguous adjacent contextual operation pairs**, zero template ambiguities, and exact Rust↔Python telemetry parity.

#### Phase 42 Multi-Model & Multi-Body STEP Placement, Standalone G-Code Backplot, & Setup-Scoped Inspector Cleanup (`222` → `240` Active Scenarios; `p42-m1`–`p42-m6`)
Phase 42 authored, wired, and untagged **`18` new persona-grounded (`As a CNC Machinist`) BDD scenarios** across **four new `.feature` files** (with **zero modifications** to all `79` pre-existing `.feature` files under Rule 5), backed by procedural multi-body STEP & `NAUO` assembly builders, standalone external G-code program builders, and Rule 4 negative assertion unit tests (`crates/chip-bdd/src/p42_negative_tests.rs`):
- **`behavior/gui/model_inspector_setup_scope.feature` (2 Active `@gui` scenarios — `InProcess` & `GUI`, `Not Applicable` on `CLI`; untagged in `p42-m1`):** Verifies that Model Properties displays strictly project-global controls (details, role, import units, uniform scale) while omitting setup-scoped orientation/placement controls, and that Setup Properties hosts setup-scoped orientation/placement controls plus conditional legacy pose migration into Setup 1 without altering Setup 2.
- **`behavior/cad/multi_body_step_parts.feature` (4 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in `p42-m3`):** Verifies multi-body STEP body extraction and relative-position preservation, STEP `NAUO` assembly repeated-instance extraction, independent per-body Setup repositioning keeping sibling bodies undisturbed and bound operations aligned, and scoped single-model reload in multi-model projects preserving untouched sibling models.
- **`behavior/setups/multi_model_shared_stock.feature` (5 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in `p42-m3`):** Verifies shared-stock union auto-sizing and gouge-free toolpaths across multiple independently placed part models, per-Setup part inclusion/exclusion across Setups, lossless `.chip.toml` and `.chipz` round-trip persistence of placements and inclusion states, unified multi-body gouge detection with `part_name` attribution, and Setup-to-Setup carryover divergence validation warnings when relative part placements differ.
- **`behavior/simulation/standalone_gcode_backplot.feature` (7 Active scenarios — scenarios 1–6 on `InProcess`, `CLI`, `GUI`; scenario 7 on `InProcess` & `GUI`, `Not Applicable` on `CLI`; untagged in `p42-m5`):** Verifies standalone external G-code volumetric stock removal against auto-sized stock, exact offending 1-based line reporting for rapid-into-stock crashes, target-part gouges against reference 3D CAD, flute-reach / holder-collision / unsafe-plunge hazards, accurate backplotting across imperial `G20`, arcs, canned drill cycles, and 4th-axis rotary programs without false positives, explicit line-numbered diagnostics for unsupported controller codes and malformed arcs, and interactive desktop GUI synchronization between selected diagnostics, highlighted G-code lines, and the 3D cutter cursor.
- **Verified Phase 42 Template-Aware Step Reuse & Audit Health (`bdd-report --step-stats` & `update_progression.py --check-step-stats-parity`):**
  - **Catalog:** **`240` Active scenarios** across **`83` `.feature` files** (`0` `@ignore`, `0` `@disabled`), **`1,655`** total step invocations, **`687/687`** 3-driver parity (`240` `in-process` + `208` `cli` + `239` `gui`, `0` `Not Yet Supported`) verified across `CHIP_BDD_SEEDS=3`.
  - **Parameterized templates & global `kebab-case` enums:** **`69` registered templates** backed by **`68` cohesive closed-set `StepParam` domain enums** (`413` variants, **`0` non-`kebab-case` variants**) matching **`942`** step invocations.
  - **Template-aware reuse:** **`120 / 520`** reused canonical steps (**`23.08%`** reuse, **`3.18×`** reuse ratio, **`400`** single-use canonical steps; exact-string baseline: `156 / 885` = `17.63%`, `1.87×`).
  - **Audit health:** **`0` unused bindings**, **`0` unused `StepParam` enum variants**, **`0` non-`kebab-case` `StepParam` variants**, **`0` ambiguous adjacent contextual operation pairs**, zero template ambiguities, and exact Rust↔Python telemetry parity.

#### Phase 41 Pocket & 3D Clearing Behavioral Completeness & Inspector Parity (`202` → `222` Active Scenarios; `p41-m1`–`p41-m5`)
Phase 41 authored, wired, and untagged **`20` new contextual `kebab-case` BDD scenarios** (`As a CNC Machinist`) across **five new `.feature` files** (with zero modifications to pre-existing `.feature` files under Rule 5), backed by five new `GenCtx`-driven procedural 3D archetypes (`u-channel-bracket`, `stubbed-rotary-flat-bar`, `stepped-sloped-dome`, `closed-cavity-mold`, `dual-boss-plate`, expanding `ModelArchetype` from `32` to `37`), the new `CavityEntryMode` `StepParam` enum, and Rule 4 negative assertion unit tests (`crates/chip-bdd/src/p41_negative_tests.rs`):
- **`behavior/cam/pocket_2d_strategies.feature` (8 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in `p41-m2`):** Open-channel 3D breakout across `ContourParallel`/`ZigZag`/`Adaptive`, zig-zag raster angle + perimeter cleanup, finish-wall tangent lead-in/lead-out/seam-overlap + stock-to-leave, cavity entry modes (`linear-ramp`, `direct-plunge`, `pre-drilled`, `narrow-slot-helical-fallback` with diagnostic warning), even vs. uneven stepdowns and retract policies, analytical `FromPreviousTool` 2D rest pocketing, 2D Adaptive cut direction/chip-thinning/micro-lift, and empty-selection / oversized-stepover validation errors.
- **`behavior/cam/rotary_open_pocket_holding_stubs.feature` (1 Active scenario — `InProcess`, `CLI`, `GUI`; untagged in `p41-m2`):** Indexed `3+1` open 2D pocket on rectangular bar stock clearing cross-axis bar corners while preserving both unmachined axial holding stubs and respecting rotary chuck and tailstock keep-out guards.
- **`behavior/cam/adaptive_3d_roughing.feature` (5 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in `p41-m3`):** Fine step-ups + flat-plateau detection, enclosed 3D cavity helical ramp + `FullClearance` retracts, same-setup `FromPrecedingOperations` rest roughing (also locking in `chip-geom2d::region::union_simple_ccw_loops` courtyard-hole preservation), analytical `FromPreviousTool` rest roughing, and pure-2D `EmptyCadDocument` error handling.
- **`behavior/cam/waterline_3d_machining.feature` (5 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in `p41-m4`):** Adaptive cusp-limited stepdowns + flat detection, non-adaptive `even_stepdowns` enabled vs. disabled, steep-wall slope-angle filtering + excluded-slope-band actionable error, `ByLevel`/`ByDepthRegion` ordering + `Climb`/`Conventional` direction across multiple bosses, and `ModelSilhouette` boundary + stock-to-leave + contour-following ramps.
- **`behavior/gui/pocket_inspector_parity.feature` (1 Active `@gui` scenario — `InProcess` & `GUI`, `Not Applicable` on `CLI`; untagged in `p41-m4`):** Verifies headless `egui` inspector visibility parity on `Waterline3D` (`Maximum Stepdown` always shown, `Even Stepdowns` shown only when non-adaptive, never hidden behind `Multiple Depths`) and `Pocket2D` (`Finish Wall Lead-In / Lead-Out & Seam` shown iff `finish_wall_pass` is enabled).
- **Verified Phase 41 Template-Aware Step Reuse & Audit Health (`bdd-report --step-stats` & `update_progression.py --check-step-stats-parity`):**
  - **Catalog:** **`222` Active scenarios** across **`79` `.feature` files** (`0` `@ignore`, `0` `@disabled`), **`1,561`** total step invocations, **`636/636`** 3-driver parity (`222` `in-process` + `193` `cli` + `221` `gui`, `0` `Not Yet Supported`) verified across `CHIP_BDD_SEEDS=3`.
  - **Parameterized templates & global `kebab-case` enums:** **`69` registered templates** backed by **`68` cohesive closed-set `StepParam` domain enums** (`411` variants, **`0` non-`kebab-case` variants**) matching **`934`** step invocations.
  - **Template-aware reuse:** **`117 / 453`** reused canonical steps (**`25.83%`** reuse, **`3.45×`** reuse ratio, **`336`** single-use canonical steps; exact-string baseline: `152 / 816` = `18.63%`, `1.91×`).
  - **Audit health:** **`0` unused bindings**, **`0` unused `StepParam` enum variants**, **`0` non-`kebab-case` `StepParam` variants**, **`0` ambiguous adjacent contextual operation pairs**, zero template ambiguities, and exact Rust↔Python telemetry parity.

#### Phase 40 Composable Contextual `BddWorld`, Global `kebab-case` Enums, & Step Builders (`201` → `202` Active Scenarios; `p40-m1`–`p40-m5`)
Phase 40 introduced the cursor-based composable `BddWorld` builder architecture (`WorldCursor`, `ModelFeatures`, `SetupTag`/`OpTag`, `OpContextParams`, `ContextSimPlan`, and multi-model `CliDriver` materialization via `world.model_files`), validated it on a 2-file Pilot (`machining_boundaries_25d_and_3d.feature` and `crash_and_gouge_detection.feature`) with an explicit User Go/No-Go checkpoint (`p40-m2`), rolled contextual composition across `cam/`, `simulation/`, `setups/`, and `post/` (`p40-m3`–`p40-m4`), retired six redundant top-level shadow state structs from `BddWorld`, migrated all Phase 39 `StepParam` enums onto uniform lowercase ASCII `kebab-case`, and promoted `kebab-case` validation to strict global enforcement alongside `no_ambiguous_adjacent_contextual_ops`:
- **Catalog (`201` → `202` Active scenarios across `74` `.feature` files; `0` `@ignore`, `0` `@disabled`):** Scenario 3 of `behavior/cam/machining_boundaries_25d_and_3d.feature` was split cleanly under Rule 2 into two focused scenarios so every migrated scenario stays within the 3–8 `Given`/`And` line ceiling with `0` dropped behaviors (`577/577` 3-driver parity: `202` `in-process` + `174` `cli` + `201` `gui`).
- **Verified Phase 40 Template-Aware Step Reuse & Audit Health (`bdd-report --step-stats` & `update_progression.py --check-step-stats-parity`):**
  - **Parameterized templates & global `kebab-case` enums:** **`68` registered templates** backed by **`67` cohesive closed-set `StepParam` domain enums** (`371` variants, **`0` non-`kebab-case` variants** mechanically enforced globally) matching **`805`** step invocations (up from `59` templates / `58` enums / `334` matched invocations in Phase 39).
  - **Template-aware reuse lift:** **`116 / 425`** reused canonical steps (**`27.29%`** reuse, **`3.25×`** reuse ratio across **`1,381`** total step invocations) — up from Phase 39's `20.72%` (`110 / 531`, `1.94×`), slashing single-use `Given` templates/steps from **`146`** down to **`34`** (`-76.7%`).
  - **Audit health:** **`0` unused bindings**, **`0` unused `StepParam` enum variants**, **`0` non-`kebab-case` `StepParam` variants**, **`0` ambiguous adjacent contextual operation pairs**, zero template ambiguities, and exact Rust↔Python telemetry parity.

#### Phase 39 Parameterized Step Templates, Multi-Agent Scenarios, & Rule 5 Reuse Convergence (`198` → `201` Active Scenarios; `p39-m1`–`p39-m5`)
Phase 39 shipped the zero-dependency typed parameterized step template engine (`crates/chip-bdd/src/template.rs`), authored and verified **3 new multi-agent status bar scenarios** (`As a CNC Machinist`), upgraded `scripts/update_progression.py` & `docs/progression.html` with template-aware reuse parity and BDD behavioral coverage/area charts, and completed a user-authorized Rule 5 convergence pass across `23` zero-edit families (`p39-m2`) plus `25` feature-converged families (`p39-m4`):
- **`behavior/gui/mcp_multi_agent_connections.feature` (3 Active scenarios — `InProcess` & `GUI`, `Not Applicable` on `CLI`; all 3 untagged in `p39-m2`):**
  1. `Starting the local automation server reports zero active connections in the bottom status bar`
  2. `Connecting multiple concurrent automation agents updates the bottom status bar from singular to plural active connections`
  3. `Disconnecting connected automation agents decrements the active connection count back to listening`
- **Verified Phase 39 Template-Aware Step Reuse & Audit Health (`bdd-report --step-stats` & `update_progression.py --check-step-stats-parity`):**
  - **Catalog:** **`201` Active scenarios** across **`74` `.feature` files** (`0` `@ignore`, `0` `@disabled`), **`1,031`** total step invocations, **`574/574`** 3-driver parity.
  - **Parameterized templates:** **`59` registered templates** backed by **`58` closed-set `StepParam` domain enums** (`crates/chip-bdd/src/steps/params/`), matching **`334`** step invocations (e.g., `When I run {mode:StockSimMode} stock simulation` [`64×`], `Then {engine:SimScope} stock simulation reports zero {outcome:SimCleanOutcome}` [`35×`], `Then project validation reports {outcome:ValidationOutcome}` [`23×`], `When I invoke {action:HistoryAction}` [`12×`], `Then the bottom status bar displays {count:usize} active connection(s)` [`9×`], `When I add {fixture:WorkholdingFixturePreset} to the setup` [`8×`]).
  - **Template-aware reuse lift:** **`110 / 531`** reused canonical steps (**`20.72%`** reuse, **`1.94×`** reuse ratio, **`421`** single-use canonical steps; exact-string baseline: `82 / 649` = `12.63%`, `1.59×`) — up from Phase 38's `81 / 646` (`12.54%`, `1.56×`), eliminating **`115`** net unique canonical steps while preserving `0` dropped scenarios and `0` weakened assertions.
  - **Audit health:** **`0` unused bindings**, **`0` unused `StepParam` enum variants**, zero template ambiguities, and exact Rust↔Python telemetry parity.

#### Phase 38 BDD Additions & Canonical Step Convergence (`190` → `198` Active Scenarios; `p38-m1`–`p38-m4`)
Phase 38 authored **8 new persona-grounded (`As a CNC Machinist`) scenarios** across two new `.feature` files, wired and untagged every scenario across its applicable drivers in `p38-m1`–`p38-m3`, and completed a Rule 5–approved canonical step convergence pass in `p38-m4`:
- **`behavior/simulation/surface_speed_and_finish_heatmap.feature` (4 Active scenarios — scenarios 1–3 on `InProcess`, `CLI`, `GUI` untagged in `p38-m1`; scenario 4 on `InProcess` & `GUI`, `Not Applicable` on `CLI`, untagged in `p38-m2`):**
  1. `Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics`
  2. `Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones`
  3. `Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged`
  4. `Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly`
- **`behavior/gui/mcp_agent_status_indicator.feature` (4 Active scenarios — `InProcess` & `GUI`, `Not Applicable` on `CLI`; all 4 untagged in `p38-m3`):**
  5. `Starting the local automation server shows a listening status bar indicator with zero connected agents until an agent connects`
  6. `Connecting an automation agent updates the bottom status bar to indicate an active agent with sanitized client details`
  7. `Disconnecting an automation agent or letting an idle session expire reverts the bottom status bar to listening while keeping the server running`
  8. `Network-bound automation server with an active connected agent never exposes the access token in the status bar indicator or hover details`
- **Canonical Step Library & Reuse Convergence (`p38-m4`, Rule 4):**
  - Eliminated all `13` single-use `When I simulate ...` variations and consolidated high-fragmentation `Given`/`When`/`Then` families onto reusable canonical execution and verification steps (e.g., `When I generate toolpaths for the setup` (`90×`), `When I run stock simulation for the setup` (`30×`), `When I validate the project` (`20×`), `Then project validation reports a validation error` (`15×`), `When I run volumetric 3D stock simulation for the setup` (`14×`), `When I run 4th-axis rotary stock simulation for the setup` (`13×`), `Then 4th-axis rotary stock simulation reports zero collisions` (`10×`), `Then stock simulation reports zero critical crashes or gouges` (`10×`), `Given an open desktop workspace` (`9×`)).
  - Lifted exact `(StepKind, text)` reuse from `4.76%` (`1.267×`, `778` unique steps) to **`12.54%`** (`81 / 646` reused steps across `1,008` invocations, **`1.560×`** reuse ratio, **`-132`** unique steps) with zero dropped scenarios and zero weakened assertions.
  - Enforced zero orphaned step bindings mechanically via `StepRegistry::unused_bindings` inside `all_discovered_feature_steps_are_bound`. When authoring new scenarios, prefer separating setup/fault preconditions (`Given`/`When`) from canonical execution and assertion steps rather than creating one-off combined step prose.

#### Phase 37 BDD Additions (`179` → `190` Active Scenarios; `0` `@ignore`, `0` `Not Yet Supported`)
Phase 37 authored **11 new persona-grounded (`As a CNC Machinist`) scenarios** tagged `@ignore` at planning time across **three new `.feature` files** with **zero modifications to any pre-existing `.feature` file** (strict Rule 5 compliance), then wired and untagged every scenario across its applicable drivers (`InProcess`, `CLI`, `GUI`) in M142–M144 and verified the zero-`@ignore` gate (`--fail-on-unsupported --fail-on-ignored`) in M145:
- **`behavior/setups/expanded_workholding_fixtures.feature` (5 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in M142):**
  1. `V-block workholding seats cylindrical stock on the V-cradle and guards against rapid collisions` (`4.5`)
  2. `Low-profile vise preset clamps stock within its jaw capacity with reversible step jaws and guards against rapid collisions` (`4.6`)
  3. `Low-profile vise reports a validation error when stock width exceeds maximum jaw opening` (`4.6` negative error case)
  4. `Matched machinist parallels elevate stock for through-cuts while guarding against cutter collisions into the parallels` (`4.7`)
  5. `1-2-3 setup blocks support stock in any of the three face-up orientations with collision guarding and project persistence` (`4.7`)
- **`behavior/project/builtin_sample_persistence.feature` (2 Active scenarios — `InProcess`, `CLI`, `GUI`; untagged in M143):**
  6. `Saving a built-in sample project with synthetic part and fixture geometry as a standalone project file reloads cleanly` (`7.3`)
  7. `Exporting a built-in sample project as a portable archive packages its geometry files and reloads cleanly after unpacking` (`7.3`)
- **`behavior/gui/workspace_polish_and_status_bar.feature` (4 Active scenarios — `InProcess` & `GUI`; `Not Applicable` on `CLI`; untagged in M143–M144):**
  8. `Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures` (`7.2` — untagged in M143)
  9. `Sample Projects Gallery displays preview thumbnails for every built-in sample while keeping dialog dimensions stable across filters` (`7.1` — untagged in M144)
  10. `Clicking the bottom status bar automation control toggles the local automation server cleanly while keeping status bar layout stable` (`7.4` — untagged in M144)
  11. `Clicking the bottom status bar automation control in network mode without an access token opens server settings instead of starting unauthenticated` (`7.4` negative security gate — untagged in M144)

#### `UnsupportedByDriver` vs. `NotApplicableToDriver` & Zero-Fake-Pass Guarantee
- **`NotApplicableToDriver` (`Not Applicable`):** Returned when a scenario requires an interface surface permanently outside the driver (for example, pointer hover, drag-and-drop tree reordering, or 3D viewport frame-rate interactions under `cli`, or CLI-only `build` command behavior under `gui`). These scenarios are excluded from the driver's **Applicable** denominator and remain permitted under `--fail-on-unsupported`.
- **`UnsupportedByDriver` (`Not Yet Supported`):** Returned when an applicable scenario invokes a user action that a driver has not yet wired up. Under `--fail-on-unsupported` (enforced in CI), any `unsupported_by_driver > 0` fails the build immediately.
- **Fake-pass prevention:** `BddWorld` tracks a `driver_invoked` flag; for any non-`InProcess` driver (`cli`, `gui`, or `mcp`), a scenario that completes its steps without invoking a real driver action is automatically reclassified as `UnsupportedByDriver` rather than falsely reporting `Passed`.
- Driver selection is configured strictly out-of-band via `CHIP_BDD_DRIVER=<in-process|cli|gui|mcp|all>` or `bdd-report --driver <in-process|cli|gui|mcp|all>`.

### 5. Multi-Driver Build Report, Step-Stats Telemetry, & Progression Parity (`bdd-report` & `update_progression.py`)
`crates/chip-bdd` ships a companion report binary (`cargo run --release -p chip-bdd --bin bdd-report -- --driver <in-process|cli|gui|mcp|all> [--markdown <path>] [--fail-on-unsupported] [--fail-on-ignored] [--step-stats [--json]]`) backed by `chip_bdd::SuiteReport`, `chip_bdd::MultiDriverReport`, `chip_bdd::StepReuseStats`, and the shared compile-time catalog (`chip_bdd::catalog::ALL_SCENARIOS`):
- **Instant Step-Stats & Template Telemetry (`--step-stats [--json]`):** Validates all registered templates (`StepRegistry::validate_templates()`) and prints catalog step reuse statistics—total/active/`@ignore`/`@disabled` scenarios, total step invocations, exact-string vs. template-aware unique/reused counts, reuse percentage, reuse ratio, registered parameterized template count and matched invocations, top canonical steps/templates (`[L]` literal vs. `[T]` parameterized), `unused_bindings`, and `unused_enum_variants`—without executing scenario bodies. Passing `--json` emits deterministic JSON for automated tooling and parity verification.
- **Rust↔Python Telemetry Parity & Behavioral Coverage Dashboard (`scripts/update_progression.py` & `docs/progression.html`):** `scripts/update_progression.py` extracts registered templates and closed-set `StepParam` `VARIANTS` directly from `crates/chip-bdd/src/**/*.rs` git blobs, preserves pre-Phase-39 exact-string historical commits bit-for-bit, and switches seamlessly to template-aware accounting on commits registering parameterized templates. Running `python3 scripts/update_progression.py --check-step-stats-parity` (with optional `--bdd-stats-json <path>`) enforces exact numerical and per-canonical-entry agreement against `bdd-report --step-stats --json` at `HEAD`. `scripts/update_progression.py` and `docs/progression.html` also track and visualize per-commit **BDD Behavioral Coverage Trajectory** (`bdd_features`, `bdd_scenarios`, `bdd_active_scenarios`, `bdd_ignored_scenarios`, `bdd_disabled_scenarios`, `bdd_scenarios_per_feature`, `bdd_steps_per_scenario`, `bdd_scenarios_per_kloc`) and **BDD Coverage by Functional Area** (`bdd_coverage_by_area`).
- Executes every `Active` and `Ignored` (`@ignore`) scenario across the selected driver(s) (honoring `CHIP_BDD_SEED`, `CHIP_BDD_SEEDS`, and `CHIP_BDD_DRIVER`) while skipping `Disabled` (`@disabled`) scenarios.
- Prints a structured multi-driver parity scoreboard table to stdout and (when `GITHUB_STEP_SUMMARY` or `--markdown <path>` is set) emits a GitHub-Flavored Markdown parity table plus per-driver failure/ignored/disabled details:
  - Per-driver **Total**, **Applicable**, **Supported**, **Passed**, **Failed**, **Ignored**, **Disabled**, **Not Yet Supported**, and **Not Applicable** counts
  - Active failure diagnostics with exact `CHIP_BDD_DRIVER` + `CHIP_BDD_SEED` reproduction commands
  - Ignored (`@ignore`) known-fail and now-passing lists, plus Disabled (`@disabled`) lists
  - Seed, iteration count, and total elapsed time
- **Strict `--fail-on-unsupported` CI Enforcement:** `SuiteReport::has_unsupported()`, `MultiDriverReport::has_unsupported()`, and `MultiDriverReport::total_unsupported()` expose parity backlog counts programmatically. Passing `--fail-on-unsupported` causes `bdd-report` to exit non-zero (with a clear stderr diagnostic naming the offending drivers and counts) if **any** selected driver reports `unsupported_by_driver > 0`, while continuing to allow `not_applicable_to_driver` for permanently out-of-surface scenarios.
- **Strict `--fail-on-ignored` Phase-Completion & Release Gate:** `SuiteReport::has_ignored()`, `MultiDriverReport::has_ignored()`, and `MultiDriverReport::total_ignored()` expose remaining `@ignore` scenario counts programmatically. Passing `--fail-on-ignored` causes `bdd-report` to exit non-zero (listing offending drivers and ignored counts) if **any** selected driver reports `ignored_total > 0`—mechanically guaranteeing zero unimplemented `@ignore` scenarios remain when completing or releasing a phase.
- `.github/workflows/ci.yml` executes `cargo run --release -p chip-bdd --bin bdd-report -- --driver ${{ matrix.driver }} --fail-on-unsupported` across all four drivers (`[in-process, cli, gui, mcp]`) on every push and pull request across Linux, Windows, and macOS and publishes parity reports to `$GITHUB_STEP_SUMMARY`—locking in permanent **0 `Not Yet Supported`** parity while allowing planned `@ignore` scenarios during in-flight phase branches; phase-completion and release gates additionally enforce `--fail-on-ignored`.

### 6. Execution Environments (Domain vs. Headless GUI vs. Hardware GPU)
Without leaking any environment tags into `.feature` files:
- **CAD / Setups / CAM / Simulation / Post scenarios:** Run purely in-process against ChipCutter's core crates (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-stock`, `chip-sim`, `chip-post`, `chip-project`).
- **Headless GUI scenarios (e.g., Project Browser hover safety):** Run in-process using headless `egui::Context` frames through `chip-gui`, requiring no display server.
- **Hardware GPU viewport performance scenarios:** Run an offscreen `wgpu` + `egui` viewport loop via `chip-gui`. When a hardware GPU adapter (`DiscreteGpu` / `IntegratedGpu`) is available, the harness enforces the interactive 60 FPS (`< 16.6 ms/frame`) redraw bound; when running on a software rasterizer (`Cpu` / `llvmpipe`) or a headless CI VM without a `wgpu` adapter, the harness enforces the strict CPU frame-budget (`< 8.0 ms/frame` CPU prep + zero stutter) while logging the detected adapter mode.

---

## Behavior-Test-Only Line & Branch Code Coverage (Phases 43–44)

To quantify how much of ChipCutter's production codebase is exercised strictly by end-to-end Gherkin behavior scenarios—separately per driver backend (`in-process`, `cli`, `gui`, `mcp`) and as an exact deduplicated union—ChipCutter ships a deterministic, script-driven N-backend LLVM coverage pipeline (`schema_version = 2`) with zero new Rust crate dependencies and zero LLM post-processing.

### Architecture & Isolation Guarantees
- **Single-Binary `cfg(test) = false` Isolation:** `scripts/bdd_coverage.py` compiles and runs only `crates/chip-bdd/src/bin/bdd_report.rs`, which links all `20` non-BDD workspace library crates directly with `cfg(test) = false`. All four drivers (`InProcessDriver`, `CliDriver` via `chip_cli::run_from_args`, `GuiDriver` via `ChipCutterApp::new_headless`, and `McpDriver` via `McpServer::handle_request`, each with `WGPU_BACKEND=vulkan` and `RAYON_NUM_THREADS=1` per isolated OS process to avoid LLVM coverage-counter false sharing) execute 100% in-process with zero child subprocess spawns, ensuring that zero `#[cfg(test)]` unit tests, zero `crates/*/tests/` integration tests, zero `examples/`, zero `benches/`, and zero `behavior_scenarios.rs` meta-audits pollute coverage counters.
- **Dedicated Cargo Profile (`[profile.bdd-coverage]`):** Root `Cargo.toml` defines `[profile.bdd-coverage]` (`inherits = "release"`, `opt-level = 1`, `lto = false`, `strip = "none"`, `debug = true`, `debug-assertions = false`, `codegen-units = 16`) so LLVM coverage maps (`covmap`) and DWARF metadata survive cleanly without `debug_assert!` branch noise. Instrumented artifacts build inside an isolated `CARGO_TARGET_DIR` (default `target/bdd-coverage`, overridable via `--target-dir`) so normal developer/agent target caches are never invalidated.
- **Sysroot-Matched LLVM Instrumentation:** Requires `rustup component add llvm-tools` so `scripts/bdd_coverage.py` resolves version-matched `llvm-profdata` and `llvm-cov` directly from `$(rustc --print sysroot)/lib/rustlib/<host>/bin/` (never mixing system `apt` LLVM versions). Compiles with `-C instrument-coverage -Z coverage-options=branch` (`stable` + `RUSTC_BOOTSTRAP=1` by default for CI/`Cargo.lock` parity, or `--toolchain nightly` natively).
- **Zero-Double-Counting Sparse Merge & Generalized N-Backend Mathematical Proofs:** `bdd-report` runs across `in-process`, `cli`, `gui`, and `mcp` (each enforcing `--fail-on-unsupported --fail-on-ignored`) into isolated `.profraw` directories. `llvm-profdata merge -sparse` merges per-driver profiles and then combines them into `combined.profdata` **before** `llvm-cov export` evaluates `count > 0` per executable line and branch arm, so code hit by 1, 2, 3, or 4 drivers is counted **exactly once**. `scripts/bdd_coverage.py` filters exported JSON strictly to workspace `crates/` (excluding `crates/chip-bdd/`, `tests/`, `examples/`, `benches/`, `build.rs`, Cargo registry sources, and Rust stdlib) and mechanically asserts:
  1. Exact per-file and aggregate set-union equality: `covered(combined) == ⋃_{b ∈ B} covered(b)` for **both** lines and branches.
  2. Aggregate and per-crate bounds: `max_{b ∈ B}(covered(b)) <= combined <= sum_{b ∈ B}(covered(b))`.
  3. Exact disjoint overlap partition (`unique_by_backend` + `shared_by_count`): `sum(unique_by_backend) + sum(shared_by_count) == total_covered` and `total_covered + uncovered == total_count`.
  4. Exact N-set weighted inclusion-exclusion: `sum(k * count_in_exactly_k_backends) == sum_{b ∈ B}(covered(b))` for **both** lines and branches (`weighted_inclusion_exclusion_verified = true`).
- **Scope Classification (`Core Production 18` vs. `All Libraries 20`):**
  - **`core_18` *(primary headline metric)*:** `chip-bvh`, `chip-cad`, `chip-cam`, `chip-cl`, `chip-cli` (lib), `chip-gcode`, `chip-geom2d`, `chip-gui` (lib), `chip-machines`, `chip-math`, `chip-mcp`, `chip-mesh-io`, `chip-post`, `chip-project`, `chip-sim`, `chip-sketch`, `chip-stock`, `chip-tools`.
  - **`all_20`:** `core_18` plus the two built-in sample/fixture crates (`chip-demos`, `chip-fixtures`).
  - Thin binary-only launcher wrappers not linked by `bdd-report` (`crates/chip-cli/src/main.rs`, `crates/chip-gui/src/main.rs`, `crates/chip-gui/src/linux_gsettings.rs`) are explicitly recorded under `excluded_binary_wrappers`.

### Ledger Schema (`schema_version = 2`), Progression Dashboard, & CI Integration
- **Monotonic Coverage Ledger (`docs/bdd-coverage.json`, `schema_version = 2`):** Persists the verified N-backend `latest` snapshot (`drivers_executed = ["in-process", "cli", "gui", "mcp"]`, `backends` map, `overlap.unique_by_backend` + `overlap.shared_by_count` + `shared_partial`/`shared_all`, 20-crate breakdown, and all 5 `verification` invariant flags) while monotonically preserving historical `schema_version = 1` 3-backend entries (such as `v0.43.0`) inside `history` with zero absolute local paths.
- **Offline Verification & Progression Dashboard:** `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` and `python3 scripts/update_progression.py --check-coverage-ledger` validate both `schema_version = 1` and `2`, crate classification, and all non-double-counting set-union/bounds/overlap/weighted-inclusion-exclusion invariants offline with zero working-tree mutations. `scripts/update_progression.py --update-html` embeds `DATA.bdd_code_coverage` into [`docs/progression.html`](../docs/progression.html), rendering a zero-dependency 4-backend **BDD Code Coverage (Line & Branch)** dashboard card with `IP` / `CLI` / `GUI` / `MCP` + `Combined` KPI strips, `Core (18)` / `All (20)` scope toggle, 3-mode Canvas 2D charts (**Backend vs. Deduplicated Combined**, **Unique-by-Backend vs. Shared-Partial vs. Shared-All Overlap**, and **Release History Trend**), sortable 20-crate breakdown table with an `MCP` column, and methodology footer.
- **CI Verification (`.github/workflows/ci.yml`):** Live 4-backend LLVM coverage collection (`python3 scripts/bdd_coverage.py --update-ledger`) runs locally during phase/release verification rather than as a combined CI build job (which would exceed the 60-minute runner limit while duplicating the 4 individual `bdd-suite` matrix jobs). Instead, `lint-and-audit` runs the fast offline Python unit test suite (`scripts/tests/`) and validates the committed `docs/bdd-coverage.json` ledger invariants (`--check-invariants` and `--check-coverage-ledger`) on every push and pull request.

### Verified Phase 44 4-Backend Baseline (`docs/bdd-coverage.json`, `schema_version = 2`, `rustc 1.100.1` / `LLVM 23.1.5`)
Measured across all `292` Active scenarios (`1,063/1,063` 4-driver executions: `292` `in-process`, `244` `cli`, `288` `gui`, `239` `mcp`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`):

| Scope | Metric | `in-process` | `cli` | `gui` | `mcp` | Deduplicated `combined` (vs. `v0.43.0`) | Unique (`IP` / `CLI` / `GUI` / `MCP`) | Shared (`2` / `3` / `All 4`) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **Core Production (`18` crates)** | **Lines** (`182,552`) | `124,289` (`68.08%`) | `87,898` (`48.15%`) | `119,619` (`65.53%`) | `80,044` (`43.85%`) | **`133,432` (`73.09%`, `+21.45 pp`)** | `26` / `3,768` / `2,370` / `2,727` | `47,169` / `867` / `76,505` |
| **Core Production (`18` crates)** | **Branches** (`38,504`) | `19,066` (`49.52%`) | `14,979` (`38.90%`) | `18,548` (`48.17%`) | `13,942` (`36.21%`) | **`20,541` (`53.35%`, `+13.30 pp`)** | `4` / `681` / `303` / `449` | `5,601` / `116` / `13,387` |
| **All Libraries (`20` crates)** | **Lines** (`192,100`) | `133,255` (`69.37%`) | `96,863` (`50.42%`) | `128,615` (`66.95%`) | `89,014` (`46.34%`) | **`142,443` (`74.15%`, `+24.27 pp`)** | `26` / `3,768` / `2,370` / `2,727` | `47,227` / `898` / `85,427` |
| **All Libraries (`20` crates)** | **Branches** (`39,662`) | `19,754` (`49.81%`) | `15,669` (`39.51%`) | `19,235` (`48.50%`) | `14,662` (`36.97%`) | **`21,265` (`53.62%`, `+14.48 pp`)** | `4` / `681` / `303` / `483` | `5,604` / `119` / `14,071` |

### Prior Historical Reference — Verified Phase 43 3-Backend Baseline (`v0.43.0`, preserved in `history[0]`)
Measured across all `240` Active scenarios (`687/687` 3-driver executions: `240` `in-process`, `208` `cli`, `239` `gui`):

| Scope | Metric | `in-process` | `cli` | `gui` | Deduplicated `combined` | Unique (`in-proc` / `cli` / `gui`) | Shared (`2` / `All 3`) |
|---|---|---:|---:|---:|---:|---:|---:|
| **Core Production (`18` crates)** | **Lines** (`180,181`) | `83,551` (`46.37%`) | `71,630` (`39.75%`) | `86,366` (`47.93%`) | **`93,053` (`51.64%`)** | `60` / `6,203` / `3,167` | `18,752` / `64,871` |
| **Core Production (`18` crates)** | **Branches** (`37,982`) | `13,873` (`36.53%`) | `12,542` (`33.02%`) | `14,211` (`37.42%`) | **`15,210` (`40.05%`)** | `6` / `948` / `368` | `2,360` / `11,528` |
| **All Libraries (`20` crates)** | **Lines** (`189,729`) | `85,141` (`44.88%`) | `72,651` (`38.29%`) | `87,959` (`46.36%`) | **`94,646` (`49.88%`)** | `60` / `6,203` / `3,167` | `19,327` / `65,889` |
| **All Libraries (`20` crates)** | **Branches** (`39,140`) | `13,982` (`35.72%`) | `12,621` (`32.25%`) | `14,320` (`36.59%`) | **`15,319` (`39.14%`)** | `6` / `948` / `368` | `2,390` / `11,607` |

---

## Governance & Lifecycle (Rules 3, 5 & 6)

- **Adding behaviors:** During phase planning, add new `.feature` files (or new `Scenario:` entries) tagged `@ignore` alongside `plans/pXXX-<short-name>/`, [`specs/10-roadmap.md`](10-roadmap.md), and [`BACKLOG.md`](../BACKLOG.md) (per [`PLANNING.md`](../PLANNING.md)), ensuring each `As a <Persona>` header matches `behavior/personas/*.md`. As each milestone implements the behavior across applicable drivers, bind its canonical steps in `crates/chip-bdd/src/steps/` and remove `@ignore`.
- **Changing or removing behaviors:** Only modify an existing `Scenario:` when the product behavior intentionally changes; remove retired scenarios only at planned version boundaries with release-note traceability.
- **Mechanical audits in `crates/chip-bdd` & `scripts/`:** Built-in meta-tests automatically verify:
  - Every `behavior/**/*.feature` file parses cleanly, `StepRegistry::validate_templates()` passes with zero malformed templates, zero non-`kebab-case` `StepParam` variants, zero disallowed `str`/`f64` wildcards, and zero literal/template ambiguities, and every step in every `Active` scenario resolves to exactly one handler (`@ignore` and `@disabled` scenarios may temporarily have unbound steps until implemented).
  - Zero orphaned step bindings (`unused_bindings`), zero globally unused closed-set `StepParam` enum variants (`unused_enum_variants`), and zero ambiguous adjacent contextual operation pairs (`no_ambiguous_adjacent_contextual_ops`).
  - Every `Feature:` references a defined persona in `behavior/personas/`.
  - No forbidden runner/CI-mechanics tags leak into `.feature` files, and no scenario carries both `@ignore` and `@disabled`.
  - `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` confirm exact Rust↔Python template reuse agreement and offline coverage ledger non-double-counting invariants at `HEAD`.
  - Phase completion and release gates run `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` to enforce zero `Not Yet Supported` and zero remaining `@ignore` scenarios.
