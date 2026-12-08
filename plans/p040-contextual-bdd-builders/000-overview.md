[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 40 — Composable Contextual BDD World, Kebab-Case Enums, & Step Builders (Completed — p40-m1–p40-m5)

Introduces a **cursor-based composable `BddWorld` builder architecture** (`WorldCursor`, `ModelFeatures`, `OpContextParams`, `ContextSimPlan`, and multi-model `CliDriver` materialization) paired with **uniform single-token `kebab-case` `StepParam` enum tokens** and **mechanical explicit-contrasting-modifier audits**—collapsing ChipCutter's remaining monolithic single-use `Given` permutations across `cam/`, `simulation/`, `setups/`, and `post/` into concise, machinist-readable contextual building blocks while strictly preserving Rule 1 equivalence-class discipline, Rule 2 single-behavior cohesion, Rule 6 domain vocabulary, and `100%` three-driver parity (`InProcess`, `CLI`, `GUI`).

> [!IMPORTANT]
> **Mandatory User Go/No-Go Checkpoint After `p40-m2`:**
> Phase 40 intentionally validates contextual composition on a focused **2-file Pilot** (`behavior/cam/machining_boundaries_25d_and_3d.feature` and `behavior/simulation/crash_and_gouge_detection.feature`) in `p40-m2` **before** rolling out across the rest of the catalog or migrating Phase 39's existing `StepParam` enums to `kebab-case`. If contextual composition proves noisier than expected, Phase 40 can be aborted cleanly back to the `v0.39.0` baseline with zero spillover into the other `72` `.feature` files.

---

## Scheduled Capabilities

1. **Composable Contextual `BddWorld` & `ModelFeatures` Metadata Contract:** Introduce cursor-based composable `BddWorld` state (`WorldCursor` tracking `active_model_id`, `active_setup_idx`, `active_op_idx`, `active_tool_id`, `active_sketch_idx`, `active_fixture_idx`, semantic `SetupTag`/`OpTag` registries, `OpContextParams`, and `ContextSimPlan`), multi-model `world.model_files: BTreeMap<String, Vec<u8>>` materialization in `CliDriver`, and a shared `ModelFeatures` generated-geometry metadata contract so downstream setup, operation, boundary, and fixture steps auto-size cleanly under `GenCtx` without hardcoding dimensions or duplicating monolithic builder code.
2. **Machinist-Level Contextual `Given`/`And` Building Blocks:** Compose concise, reusable machinist-level `Given`/`And` steps (model archetype → setup & stock → operations & cutters → boundaries/fixtures/faults) across `cam/`, `simulation/`, `setups/`, and `post/` to collapse single-use `Given` permutations while eliminating redundant shadow state in `BddWorld` and domain side-channel peeks in `steps/simulation/setup_sim.rs`.
3. **Uniform `kebab-case` Enum Tokens & Mechanical Authoring Guardrails:** Standardize all `StepParam` domain enums—both new Phase 40 contextual enums and all `58` existing Phase 39 enums (`177` variants, migrating `136` multi-word prose variants in `p40-m4`)—onto single-token lowercase ASCII `kebab-case` identifiers (`[a-z0-9]+(-[a-z0-9]+)*`), promote `kebab-case` validation to strict global enforcement in `StepRegistry::validate_templates()`, and enforce explicit contrasting modifiers mechanically via `no_ambiguous_adjacent_contextual_ops` in `crates/chip-bdd/tests/behavior_scenarios.rs`.

---

## Architectural Invariants & Authoring Rules

- **Zero New External Crate Dependencies:** All cursor builders, model-archetype metadata, `kebab-case` validators, and contextual meta-audits live in pure Rust inside `crates/chip-bdd` (zero `unsafe`, zero `unwrap()`/`expect()` in library code outside tests), preserving `cargo deny check` cleanliness.
- **Uniform `kebab-case` Enum Tokens Everywhere:** Every `StepParam` variant matches `^[a-z0-9]+(-[a-z0-9]+)*$` (e.g., `circular-dome`, `3d-adaptive`, `tool-inside`, `filled-through-holes`, `atc-capable`) so closed-set domain parameters are visually distinct from surrounding prose and unambiguously whitespace-delimited with zero backtracking. Validation is opt-in per contextual enum during `p40-m1`–`p40-m3` (keeping `v0.39.0` rollback effortless prior to the `p40-m2` Go/No-Go gate) and promoted to **strict global enforcement** across every registered `StepParam` enum in `p40-m4`.
- **Implicit Project Initialization on Root Contextual Steps:** Root contextual steps (`Given a {model:ModelArchetype} 3D model` or `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`) auto-initialize a fresh `ProjectDocument` and reset `WorldCursor`, reserving `Given a new empty project` strictly for empty-project/from-scratch lifecycle scenarios (eliminating repetitive boilerplate under Rule 2). Use `3D model` / `part model` rather than `STEP model` when archetypes are procedural STL meshes (`circular-dome`, `hollow-ring`, `concave-waisted`, `overhanging-wall`, `l-shaped-raised-boss`); specify `STEP` or `STL` only when the file format is behaviorally significant.
- **Granularity Ceiling & Mechanical Explicit-Contrasting-Modifier Audit:**
  - Soft authoring ceiling of **3–8 `Given`/`And` lines per scenario**; prefer concise machinist-level domain modifiers over low-level setter scripts, and split overgrown multi-behavior scenarios (such as Scenario 3 of `behavior/cam/machining_boundaries_25d_and_3d.feature`) into focused independent scenarios under Rule 2 whenever composition exceeds that ceiling.
  - **Explicit Contrasting Modifiers (No Omitted-Default Distinguishing):** Never rely on an omitted default to distinguish two adjacent identical contextual steps (e.g., always state `And a full-part boundary` vs. `And a selected-region boundary with half-part-region`). Enforced mechanically by `no_ambiguous_adjacent_contextual_ops` in `crates/chip-bdd/tests/behavior_scenarios.rs`, which flags identical consecutive operation-adding steps lacking an intervening distinguishing modifier.
- **Rule 1 Equivalence-Class Discipline:** Every contextual enum (`ModelArchetype`, `SetupKind`, `StockPreset`, `MachineClass`, `CutterClass`, `BoundaryMode`, `FixturePreset`, `SimFaultMode`) models a behavioral equivalence class (`circular-dome`, `overhanging-wall`, `extended-rectangular-box`, `larger-flat-endmill`, `lollipop`, `atc-capable`, `4-axis-rotary`)—never arbitrary literal dimensions (`6mm-endmill`) or brand names (`carvera-air`), preserving `GenCtx` test-time dimension generation and `0` `unused_enum_variants`.
- **Rule 5 Governance:** Existing `.feature` modifications are strictly scoped and user-authorized: `p40-m1` makes **zero** `.feature` edits; `p40-m2` edits only the 2 Pilot `.feature` files and stops for explicit User Go/No-Go approval; `p40-m3` and `p40-m4` proceed only after Go approval, with zero dropped behavioral coverage, zero weakened assertions, and Rule 4 negative unit tests for every new or modified `Then` binding.

---

## Quantitative Baseline, Targets, & Verified Outcomes

| Metric | Phase 39 Baseline (`v0.39.0`) | Target After `p40-m4` / `p40-m5` | Verified (`p40-m5`) |
|---|---|---|---|
| Feature files / Active scenarios | `74` files / `201` Active | `74` files / `>= 202` Active (`0` dropped behaviors; Scenario 3 split cleanly under Rule 2) | **`74` files / `202` Active** (`0` `@ignore`, `0` `@disabled`) |
| Single-use `Given` templates/steps | `146` | **`<= 60`** | **`34`** (`-76.7%`) |
| Template-aware reuse % (`count >= 2`) | `20.72%` (`110 / 531`) | **`>= 26.0%`** | **`27.29%`** (`116 / 425`) |
| Template-aware reuse ratio (`inv / unique`) | `1.94×` (`1,031 / 531`) | **`>= 2.40×`** | **`3.25×`** (`1,381 / 425`) |
| Parameterized templates / matched invocations | `59` templates / `334` inv (`58` enums) | Expanded contextual templates | **`68` templates / `805` inv** (`67` enums / `371` variants) |
| Unused bindings / unused `StepParam` variants | `0` / `0` | **`0` / `0`** | **`0` / `0`** |
| Non-`kebab-case` `StepParam` variants | `136` / `177` (across `58` enums) | **`0`** (strict global enforcement) | **`0`** / `371` (strict global enforcement) |
| Ambiguous adjacent contextual op pairs | n/a | **`0`** (mechanically enforced) | **`0`** (mechanically enforced) |
| 3-driver parity & `@ignore` count | `574/574`, `0` NYS, `0` `@ignore` | **`100%` passing**, **`0` NYS**, **`0` `@ignore`** | **`577/577`** (`202` in-process, `174` cli, `201` gui), **`0` NYS**, **`0` `@ignore`** |

---

### Milestone p40-m1 — `WorldCursor`, `ModelFeatures`, Multi-Model `CliDriver`, & Mechanical Audits ([`001-world-cursor-and-model-features.md`](001-world-cursor-and-model-features.md))
- **Composable Contextual Core (`world.rs`, `builders/model_archetypes.rs`, `builders/world_context.rs`):** Add `WorldCursor` (`active_model_id`, `active_setup_idx`, `active_op_idx`, `active_tool_id`, `active_sketch_idx`, `active_fixture_idx`, semantic `SetupTag`/`OpTag` registries, `OpContextParams`, `ContextSimPlan`), the `ModelFeatures` generated-geometry metadata contract, implicit project-init helpers, and reusable procedural model-archetype & setup/operation context builders.
- **Multi-Model `CliDriver` & Mechanical Guardrails (`driver/cli/mod.rs`, `template.rs`, `tests/behavior_scenarios.rs`):** Materialize `world.model_files: BTreeMap<String, Vec<u8>>` cleanly in `CliDriver`, add `is_valid_kebab_case` with opt-in per-enum enforcement for `p40-m1`–`p40-m3`, and add the `no_ambiguous_adjacent_contextual_ops` meta-audit test. **Zero `.feature` edits.**

### Milestone p40-m2 — 2-File Contextual Pilot & Mandatory User Go/No-Go Checkpoint ([`002-contextual-pilot-and-go-nogo.md`](002-contextual-pilot-and-go-nogo.md))
- **2-File Pilot Convergence (`machining_boundaries_25d_and_3d.feature`, `crash_and_gouge_detection.feature`):** Migrate the `14`-scenario machining boundaries catalog (splitting Scenario 3 cleanly under Rule 2 so every scenario stays within 3–8 `Given`/`And` lines) and the `5`-scenario crash/gouge detection catalog onto `kebab-case` contextual building blocks, deleting duplicated boilerplate in `cam_boundaries/` and `simulation/` while preserving `100%` 3-driver parity and `--check-step-stats-parity`.
- **Mandatory User Go/No-Go Gate:** Stop and present side-by-side `.feature` diffs, per-scenario line counts, Rust LOC deltas, and before/after `--step-stats` metrics to the user before proceeding to `p40-m3` (or reverting cleanly to `v0.39.0`).

### Milestone p40-m3 — Post-Go `cam/` & `simulation/` Contextual Rollout & `ContextSimPlan` Consolidation ([`003-cam-and-sim-contextual-rollout.md`](003-cam-and-sim-contextual-rollout.md))
- **Broad `cam/` & `simulation/` Convergence (`cam_2d`, `cam_3d`, `cam_rotary`, remaining `cam_boundaries`, `simulation/`):** Roll out composable `kebab-case` contextual steps across the remaining CAM and simulation feature catalogs, collapsing single-use monolithic `Given` builders while honoring the 3–8 line ceiling and explicit contrasting modifiers.
- **State & Simulation Cleanup (`world.rs`, `steps/simulation/setup_sim.rs`):** Retire redundant shadow state fields in `BddWorld` and replace domain side-channel peeks in `steps/simulation/setup_sim.rs` with declarative `ContextSimPlan` execution.

### Milestone p40-m4 — `setups/` & `post/` Contextual Builders + Global `kebab-case` Enum Migration ([`004-setups-post-and-kebab-migration.md`](004-setups-post-and-kebab-migration.md))
- **`setups/` & `post/` Contextual Convergence:** Migrate `keepout_and_fixture_avoidance`, `two_sided_stock_carryover`, `workholding_fixtures_and_keepouts`, `expanded_workholding_fixtures`, remaining setup features, and `post/` onto composable contextual builders (`MachineClass`, `SetupKind`, `StockPreset`, `FixturePreset`, `SetupTag`).
- **Global `kebab-case` Migration & Strict Enforcement (`steps/params/**`, `behavior/**/*.feature`, `template.rs`, `registry.rs`):** Migrate all `58` Phase 39 `StepParam` enums (`136` multi-word prose variants) to uniform `kebab-case`, promote `kebab-case` validation to **strict global enforcement** in `StepRegistry::validate_templates()` / `register_param::<E>()`, verify `scripts/update_progression.py --check-step-stats-parity`, and achieve all quantitative reuse targets (`single-use Givens <= 60`, `template_reuse_pct >= 26.0%`, `template_reuse_ratio >= 2.40×`).

### Milestone p40-m5 — Rules/Specs Sync, Multi-Seed Verification, & Phase 40 Release Gate ([`005-rules-specs-and-release-gate.md`](005-rules-specs-and-release-gate.md))
- **Documentation & Governance Sync (`behavior/RULES.md`, `specs/12-behavior-testing.md`, `specs/10-roadmap.md`, `CODEBASE_AUDIT_INSTRUCTIONS.md`, `000-overview.md`):** Codify all finalized contextual authoring rules, uniform `kebab-case` token discipline, granularity ceiling, explicit contrasting modifiers, and updated Phase 40 catalog/reuse metrics.
- **Full `AGENTS.md` §4 Release Gate & Progression Verification:** Pass formatting, Clippy (default + `flatpak-portal`), `cargo deny check` (default + `flatpak-portal`), workspace tests, `CHIP_BDD_SEEDS=3` 3-driver `--release` `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, Python `unittest`, `--check-step-stats-parity`, and (on release) the mandated progression dashboard update & verification sequence.

---

## Phase Exit Criteria (Verified)

- [x] Mandatory User Go/No-Go checkpoint after `p40-m2` completed and explicitly approved before `p40-m3`–`p40-m5` execution.
- [x] All **`202` Active scenarios** across **`74` `.feature` files** (`0` dropped behaviors, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`) pass `100%` (**`577/577`**: `202` `in-process` + `174` `cli` + `201` `gui`) across `InProcess`, `CLI`, and `GUI` under `CHIP_BDD_SEEDS=3`.
- [x] Quantitative reuse and hygiene targets exceeded and confirmed identically by `bdd-report --step-stats --json` and `python3 scripts/update_progression.py --check-step-stats-parity`:
  - `single-use Givens = 34` (target `<= 60`, down from `146`)
  - `template_reuse_pct = 27.29%` (`116 / 425`; target `>= 26.0%`, up from `20.72%`)
  - `template_reuse_ratio = 3.25×` (`1,381 / 425`; target `>= 2.40×`, up from `1.94×`)
  - `68` registered parameterized templates matching `805` invocations across `67` cohesive `StepParam` enums (`371` variants)
  - `unused_bindings == 0`, `unused_enum_variants == 0`, `0` non-`kebab-case` `StepParam` variants (strictly enforced globally), and `0` ambiguous adjacent contextual operation pairs (`no_ambiguous_adjacent_contextual_ops`).
- [x] Six redundant top-level `BddWorld` shadow state structs retired (`TwoSidedCarryoverState`, `AdaptiveFixtureState`, `HoldingTabsState`, `Finishing3dState`, `VCarveState`, `AtcPostState`), `setup_sim.rs` cross-module peeks replaced by declarative `ContextSimPlan`, and max `crates/chip-bdd/` `.rs` file LOC remains strictly below `2,500` (`2,044` LOC).
- [x] Full `AGENTS.md` §4 release gate passes cleanly (formatting, Clippy default + `flatpak-portal`, `cargo deny check` default + `flatpak-portal`, `WGPU_BACKEND=vulkan cargo test --locked --workspace`, Python `unittest`, `--check-step-stats-parity`, read-only `--print-summary --no-ledger-refresh`, and `--release` `CHIP_BDD_SEEDS=3` 3-driver `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`). Progression dashboard HTML refresh (`--update-html`) is deferred strictly to the `v0.40.0` release step per `AGENTS.md`.
