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

```text
behavior/
├── RULES.md                                     # Authoritative BDD authoring rules (RFC 2119/8174)
├── personas/
│   ├── cnc-machinist.md                         # Primary CAD/CAM/CNC mill & router persona
│   └── signmaker.md                             # 2D vector / V-Carve router persona
├── cad/
│   ├── step_import_geometric_integrity.feature
│   └── associative_cad_reload_rebinding.feature
├── setups/
│   └── two_sided_stock_carryover.feature
├── cam/
│   ├── adaptive_fixture_avoidance.feature
│   ├── outer_contour_holding_tabs.feature
│   ├── 3d_finishing_gouge_accuracy.feature
│   └── vcarve_corner_ramping.feature
├── post/
│   └── atc_multi_tool_posting.feature
└── gui/
    ├── browser_sketch_hover_safety.feature
    └── viewport_navigation_responsiveness.feature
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
        ├── DriverKind (InProcess | Cli | Gui) via `CHIP_BDD_DRIVER` / `--driver`
        ├── GenCtx (deterministic seeded PRNG; CHIP_BDD_SEED / CHIP_BDD_SEEDS)
        ├── BddWorld (typed scenario state + `Box<dyn BddDriver>` + `driver_invoked` guard)
        └── StepRegistry (decoupled pattern/alias dispatch → composable `steps::*` functions)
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

When documenting desired behaviors before a bug is fixed — or temporarily quarantining a scenario — `chip-bdd` distinguishes sharply between **ignored** tests and **disabled** tests:

| Mode | Gherkin Tag | Runs During `cargo test`? | Build Outcome on Failure | Intended Use |
|---|---|---|---|---|
| **Active** *(default)* | *(none)* | **Yes** | **Fails build** | Normal passing behavioral contract. |
| **Ignored** *(known failure)* | `@ignore` | **Yes** — executes every step normally | **Does NOT fail build** (prints `[BDD IGNORED]` diagnostic with seed & failing step; prints `[BDD IGNORED -> NOW PASSING]` if it passes so it can be un-ignored) | Behaviors that currently fail against existing code and are queued for a follow-up fix. Running them continuously ensures they do not silently rot, crash, or break step bindings while awaiting the fix. |
| **Disabled** *(skipped)* | `@disabled` | **No** — emitted with Rust's `#[ignore]` attribute (runs only if explicitly requested via `--ignored`) | Skipped | Scenarios that cannot safely execute yet (e.g., trigger a hang, abort, or require unavailable external tooling) and must be excluded from normal runs until remediated. |

### Constraints on Lifecycle Tags
- `@ignore` and `@disabled` are **mutually exclusive** on the same scenario; tagging a scenario with both fails the meta-audit.
- Both `@ignore` and `@disabled` scenarios are still parsed at compile time and verified by `all_discovered_feature_steps_are_bound` so their step bindings cannot drift.
- `@ignore` and `@disabled` are temporary lifecycle states: once the underlying bug is fixed, the tag is removed so the scenario returns to **Active** enforcement.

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

### 3. Decoupled Step Registry & Shared Step Library (`registry.rs`, `steps/`, Rules 4 & 7)
- `StepRegistry` maps `(StepKind, canonical_pattern)` — plus optional aliases — to pure synchronous Rust handlers `fn(&mut BddWorld) -> Result<(), StepError>`.
- Every step handler returns `Result<(), StepError>` (zero `unwrap`/`expect`/`unsafe`, respecting workspace lints) and exercises user-accessible application mechanisms wherever possible (Rule 7).
- **Self-testing the test library (Rule 4):** `crates/chip-bdd` includes unit tests directly exercising:
  1. `GenCtx` determinism, range bounds, and parameter logging.
  2. `StepRegistry` binding completeness (`all_discovered_feature_steps_are_bound`), ambiguity detection, and `ExecutionMode` handling (`Ignored` runs without failing the build; `Disabled` is skipped; dual `@ignore` + `@disabled` is rejected).
  3. **Negative assertion unit tests** proving that key `Then` assertion steps genuinely fail when fed defective inputs (e.g., an out-of-bounds STEP Z-range, a fixture-colliding toolpath, a missing holding tab, an over-gouged 3D surface, a shifting browser eyeball, or missing ATC `M6` sequences).

### 4. Multi-Driver Architecture (`driver/`, `BddDriver`, Rule 5 & Rule 7)
To verify the **exact same `behavior/**/*.feature` scenarios** across multiple user-interface boundaries without duplicating or adding runner/driver tags to `.feature` files (Rule 5), `BddWorld` delegates user actions through the polymorphic `BddDriver` trait (`crates/chip-bdd/src/driver/`):

- **`InProcessDriver` (`in-process`, default):** Executes every scenario directly against ChipCutter's Rust workspace crates (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-stock`, `chip-sim`, `chip-post`, `chip-project`, `chip-gui`). Runs all scenarios at full speed.
- **`CliDriver` (`cli`):** Drives the real `chipcutter` CLI parser and command dispatcher (`chip_cli::run_from_args(...)`) against scoped temporary project workspaces on disk — asserting real exit codes, stdout/stderr, JSON reports, `.chip.toml` migrations/updates, `.nc`/`.ngc` G-code outputs, `.stl` exports, and `.chipz` bundles across CLI-supported domain behaviors (`inspect`, `reload-step`, `import-mesh`, `transform-model`, `import-2d`, `workholding`, `validate`, `simulate`, `build`, `bundle`, `tools import-fusion`, `machines`).
- **`GuiDriver` (`gui`):** Executes the `@gui` interaction and viewport-responsiveness scenarios through headless `egui::Context` and offscreen `wgpu` viewport harnesses in `chip-gui`, returning `NotApplicableToDriver` on CLI-only actions and `UnsupportedByDriver` on domain actions not yet wired through the GUI driver.

#### `UnsupportedByDriver` vs. `NotApplicableToDriver` & Zero-Fake-Pass Guarantee
- **`NotApplicableToDriver` (`Not Applicable`):** Returned when a scenario requires an interface surface permanently outside the driver (for example, pointer hover, drag-and-drop tree reordering, or 3D viewport frame-rate interactions under `cli`, or CLI-only `build` command behavior under `gui`). These scenarios are excluded from the driver's **Applicable** denominator.
- **`UnsupportedByDriver` (`Not Yet Supported`):** Returned when an applicable scenario invokes a user action that the driver does not yet expose or wire up (for example, CLI subcommands not yet implemented for setup/operation authoring, or domain workflows not yet wired into `GuiDriver`). Together, `Supported / Applicable` measures real **CLI ↔ GUI feature parity**.
- Both `NotApplicableToDriver` and `UnsupportedByDriver` are strictly distinct from test failures, `@ignore`, and `@disabled`: neither fails the build and neither requires tags in `.feature` files.
- **Fake-pass prevention:** `BddWorld` tracks a `driver_invoked` flag; for any non-`InProcess` driver (`cli` or `gui`), a scenario that completes its steps without invoking a real driver action is automatically reclassified as `UnsupportedByDriver` rather than falsely reporting `Passed`.
- Driver selection is configured strictly out-of-band via `CHIP_BDD_DRIVER=<in-process|cli|gui|all>` or `bdd-report --driver <in-process|cli|gui|all>`.

### 5. Multi-Driver Build Report Statistics (`bdd-report`)
`crates/chip-bdd` ships a companion report binary (`cargo run --release -p chip-bdd --bin bdd-report -- --driver <in-process|cli|gui|all>`) backed by `chip_bdd::SuiteReport`, `chip_bdd::MultiDriverReport`, and the shared compile-time catalog (`chip_bdd::catalog::ALL_SCENARIOS`):
- Executes every `Active` and `Ignored` (`@ignore`) scenario across the selected driver(s) (honoring `CHIP_BDD_SEED`, `CHIP_BDD_SEEDS`, and `CHIP_BDD_DRIVER`) while skipping `Disabled` (`@disabled`) scenarios.
- Prints a structured multi-driver parity scoreboard table to stdout and (when `GITHUB_STEP_SUMMARY` or `--markdown <path>` is set) emits a GitHub-Flavored Markdown parity table plus per-driver failure/ignored/disabled details:
  - Per-driver **Total**, **Applicable**, **Supported**, **Passed**, **Failed**, **Ignored**, **Disabled**, **Not Yet Supported**, and **Not Applicable** counts
  - Active failure diagnostics with exact `CHIP_BDD_DRIVER` + `CHIP_BDD_SEED` reproduction commands
  - Ignored (`@ignore`) known-fail and now-passing lists, plus Disabled (`@disabled`) lists
  - Seed, iteration count, and total elapsed time
- Exits with status `0` iff `active_failed == 0` across all selected drivers, and status `1` on any `Active` failure. CI invokes `bdd-report --driver all` on every push and pull request so build summaries surface exact parity across `in-process`, `cli`, and `gui`.

### 6. Execution Environments (Domain vs. Headless GUI vs. Hardware GPU)
Without leaking any environment tags into `.feature` files:
- **CAD / Setups / CAM / Simulation / Post scenarios:** Run purely in-process against ChipCutter's core crates (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-stock`, `chip-sim`, `chip-post`, `chip-project`).
- **Headless GUI scenarios (e.g., Project Browser hover safety):** Run in-process using headless `egui::Context` frames through `chip-gui`, requiring no display server.
- **Hardware GPU viewport performance scenarios:** Run an offscreen `wgpu` + `egui` viewport loop via `chip-gui`. When a hardware GPU adapter (`DiscreteGpu` / `IntegratedGpu`) is available, the harness enforces the interactive 60 FPS (`< 16.6 ms/frame`) redraw bound; when running on a software rasterizer (`Cpu` / `llvmpipe`) or a headless CI VM without a `wgpu` adapter, the harness enforces the strict CPU frame-budget (`< 8.0 ms/frame` CPU prep + zero stutter) while logging the detected adapter mode.

---

## Governance & Lifecycle (Rules 3, 5 & 6)

- **Adding behaviors:** Add a new `.feature` file (or a new `Scenario:` in an existing domain file), ensure its `As a <Persona>` header matches `behavior/personas/*.md`, and bind any new canonical steps in `crates/chip-bdd/src/steps/`.
- **Changing or removing behaviors:** Only modify an existing `Scenario:` when the product behavior intentionally changes; remove retired scenarios only at planned version boundaries with release-note traceability.
- **Mechanical audits in `crates/chip-bdd`:** Built-in meta-tests automatically verify:
  - Every `behavior/**/*.feature` file parses cleanly and every step resolves to exactly one handler.
  - Every `Feature:` references a defined persona in `behavior/personas/`.
  - No forbidden runner/CI-mechanics tags leak into `.feature` files, and no scenario carries both `@ignore` and `@disabled`.
