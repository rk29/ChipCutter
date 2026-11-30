# 12 — Behavior-Driven Testing System (`behavior/` & `chip-bdd`)

## Overview
ChipCutter pairs its existing unit, physics-oracle, and golden-output test suites with a **Behavior-Driven Development (BDD)** test layer whose plain-text Gherkin specifications live in `behavior/` and are executed as first-class Rust tests by the internal workspace crate `crates/chip-bdd` (`publish = false`).

The system is designed around six formal authoring rules in [behavior/RULES.md](../behavior/RULES.md) (governed by BCP 14 / RFC 2119 & RFC 8174 requirement terms):
1. **Rule 1 — Behaviorally Significant Setup Values:** Arbitrary dimensions, counts, IDs, and names are generated dynamically at test time within valid domain constraints and verified against those generated values; only values that alter code behavior appear in `Given`/`When`.
2. **Rule 2 — Independent Behaviors & Minimal Preconditions:** Each scenario tests one cohesive behavior with only its necessary preconditions.
3. **Rule 3 — Complete Behavioral Coverage *(Full-Suite Target)*:** Every user task and every behavior-changing input combination is covered by at least one scenario.
4. **Rule 4 — Reusable Canonical Step Library:** Scenarios share canonical step phrasing backed by an independently unit-tested Rust step library to minimize duplicated test code.
5. **Rule 5 — Scenario Stability & Version-Boundary Governance:** `.feature` files change only when intended behavior changes; new behaviors may be added freely, while removals happen deliberately on planned version boundaries.
6. **Rule 6 — Persona-Grounded Vocabulary:** Every scenario targets a persona defined in `behavior/personas/*.md` and stays strictly within that persona's domain language.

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

### Naming & Organization Rationale (Rule 5)
- `.feature` files are organized by **stable domain subdirectory and descriptive slug** rather than sequential numeric prefixes (`01_`, `02_`, ...), so new behaviors can be added anywhere and obsolete behaviors can be retired on version boundaries without renaming untouched scenario files.
- Gherkin `@tags` represent **domain taxonomy only** (`@cad`, `@cam`, `@simulation`, `@post`, `@gui`, `@performance`). Execution mechanics (CI skips, seed overrides, hardware-GPU detection, timeouts) MUST NOT appear in `.feature` files.

---

## Architecture: Compile-Time Gherkin Codegen → Native `#[test]` (Option C)

ChipCutter adopts **Option C** — build-time Gherkin parsing into native Rust `#[test]` functions backed by a decoupled synchronous step registry:

```text
behavior/**/*.feature
        │
        ▼ (build-time: crates/chip-bdd/build.rs using `gherkin` parser)
generated_scenarios.rs  ──► one native `#[test] fn <domain>__<file>__<scenario>()`
        │                   per Gherkin scenario + deterministic scenario metadata
        ▼ (runtime: crates/chip-bdd)
   BddRunner::run_scenario(&ScenarioSpec, &StepRegistry)
        ├── GenCtx (deterministic seeded PRNG; CHIP_BDD_SEED / CHIP_BDD_SEEDS)
        ├── BddWorld (typed scenario state: project, generated params, sim, G-code, GUI state)
        └── StepRegistry (decoupled pattern/alias dispatch → composable `steps::*` functions)
```

### Why Option C Was Chosen Over Alternatives
| Criterion | Option A (`cucumber`) | Option B (`gherkin` + custom harness) | **Option C (`build.rs` codegen → native `#[test]`)** |
|---|---|---|---|
| **Single source of truth (`behavior/**/*.feature`)** | Yes | Yes | **Yes** |
| **Native `cargo test` filtering & parallel execution** | Single binary (`harness = false`) | Single binary (`harness = false`) | **First-class `#[test]` per scenario** |
| **Workspace lint compatibility (`unsafe_code`, `unwrap_used`, `expect_used = "deny"`)** | Proc-macro expansions often need `#[allow(...)]` | Clean | **100% clean, zero proc-macros** |
| **Async runtime overhead (`tokio`/`futures`)** | Required | None | **None (100% synchronous)** |
| **Rule 5 decoupling (rename/merge Rust steps without editing `.feature` files)** | Tight attribute coupling | Clean via registry | **Clean via `StepRegistry` + aliases** |
| **Zero-drift guarantee** | Runtime failure | Runtime failure | **Compile-time parse check + automated step-binding audit test** |

---

## Core Components of `crates/chip-bdd`

### 1. Build-Time Discovery & Codegen (`build.rs`)
- Recursively scans `../../behavior/**/*.feature` in deterministic sorted order and emits `cargo:rerun-if-changed` directives for `../../behavior` and every discovered `.feature` file.
- Parses each `.feature` file with the `gherkin` crate (`MIT OR Apache-2.0`, build-dependency only). Malformed Gherkin fails the build immediately.
- Emits a static `ALL_SCENARIOS: &[ScenarioSpec]` catalog plus one native `#[test]` function per scenario (`tests/behavior_scenarios.rs` includes the generated file via `include!(concat!(env!("OUT_DIR"), "/generated_scenarios.rs"))`).
- Does **not** map step prose directly to Rust identifiers; instead, each generated test invokes `chip_bdd::run_scenario(&SPEC)` so Rust helpers can be refactored freely without violating Rule 5.

### 2. Seeded Domain Generator (`GenCtx`, Rule 1)
- Every scenario run initializes `GenCtx` from a deterministic 64-bit SplitMix64 seed derived from FNV-1a(`scenario_id`) XOR `iteration_index`.
- Environment overrides (kept entirely outside `.feature` files per Rule 5):
  - `CHIP_BDD_SEED=<u64>`: Pin all scenarios to a specific base seed for reproducing a failure.
  - `CHIP_BDD_SEEDS=<N>` (default `1`, e.g., `3` or `5` in thorough sweeps): Re-run every scenario across `N` distinct generated parameter sets to verify the equivalence class holds broadly rather than for one lucky number.
- `GenCtx` records every generated parameter (`name -> value`) into an audit log attached to `BddWorld`. On any failure, the panic/error report prints the exact `CHIP_BDD_SEED`, scenario path, failing step, and full table of generated parameters so failures are instantaneously reproducible.

### 3. Decoupled Step Registry & Shared Step Library (`registry.rs`, `steps/`, Rule 4)
- `StepRegistry` maps `(StepKind, canonical_pattern)` — plus optional aliases — to pure synchronous Rust handlers `fn(&mut BddWorld) -> Result<(), StepError>`.
- Every step handler returns `Result<(), StepError>` (zero `unwrap`/`expect`, respecting workspace lints).
- **Self-testing the test library (Rule 4):** `crates/chip-bdd` includes unit tests directly exercising:
  1. `GenCtx` determinism, range bounds, and parameter logging.
  2. `StepRegistry` binding completeness (`all_discovered_feature_steps_are_bound`), ambiguity detection (no two handlers match the same step), and `persona_headers_match_defined_personas` (Rule 6 mechanical audit!).
  3. **Step unit tests — including negative tests** proving that key `Then` assertion steps genuinely fail when fed defective inputs (e.g., an out-of-bounds STEP Z-range, a fixture-colliding toolpath, a missing holding tab, an over-gouged 3D surface, a shifting browser eyeball, or missing ATC `M6` sequences).

### 4. Execution Environments (Domain vs Headless GUI vs Hardware GPU)
Without leaking any environment tags into `.feature` files:
- **CAD / Setups / CAM / Simulation / Post scenarios:** Run purely in-process against ChipCutter's core crates (`chip-cad`, `chip-sketch`, `chip-cam`, `chip-stock`, `chip-sim`, `chip-post`, `chip-project`).
- **Headless GUI scenarios (e.g. Project Browser hover safety):** Run in-process using `egui::Context` headless frames (`chip-gui` public test/panel entry points), requiring no display server.
- **Hardware GPU viewport performance scenarios:** Run an offscreen `wgpu` + `egui` viewport loop via `chip-gui`. When a hardware GPU adapter (`DiscreteGpu` / `IntegratedGpu`) is available, the harness enforces the interactive 60 FPS (`< 16.6 ms/frame`) redraw bound; when running on a software rasterizer (`Cpu` / `llvmpipe`, such as headless CI containers), the harness enforces the strict CPU frame-budget (`< 8.0 ms/frame` CPU prep + zero stutter) while logging that hardware-GPU wall-clock timing was evaluated on CPU prep only.

---

## Governance & Lifecycle (Rules 3 & 5)

- **Adding behaviors:** Add a new `.feature` file (or a new `Scenario:` in an existing domain file), ensure its `As a <Persona>` header matches `behavior/personas/*.md`, and bind any new canonical steps in `crates/chip-bdd/src/steps/`.
- **Changing or removing behaviors:** Only modify an existing `Scenario:` when the product behavior intentionally changes; remove retired scenarios only at planned version boundaries with release-note traceability.
- **Mechanical audits in `crates/chip-bdd`:** Built-in meta-tests automatically verify:
  - Every `behavior/**/*.feature` file parses cleanly and every step resolves to exactly one handler.
  - Every `Feature:` references a defined persona in `behavior/personas/`.
  - No runner/CI-mechanics tags leak into `.feature` files.
