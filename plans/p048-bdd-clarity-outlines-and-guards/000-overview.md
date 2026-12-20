[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 48 — BDD Behavioral Clarity, `Scenario Outline` Support, Randomized Scenario Variables, & Automated Honesty Guards (Planned — p48-m1–p48-m6)

Dedicated behavioral specification and test-harness quality phase remediating all **`345` flagged scenarios** (`155` High, `110` Medium, `80` Low) out of ChipCutter's **`505` Active BDD scenarios** across all **`9` domains** (`131` `.feature` files) audited at `v0.47.0` (`db84c5ac`). Introduces four structural capabilities in `crates/chip-bdd` with **zero new external Rust crates**: (1) native **`Scenario Outline:` + `Examples:`** compile-time expansion (`build.rs`, `catalog.rs`, `bdd-report`, and `scripts/update_progression.py` parity); (2) **first-class randomized Scenario Variables** (`Given a variable "<name>" with an arbitrary value between <low> and <high>` and integer counterpart, backed by `world.vars: BTreeMap<String, VarValue>`, `$<name>` step interpolation, and optional safe arithmetic) paired with **concrete user-observable verification** (e.g., Measure-tool horizontal/vertical/radial distances instead of opaque summary helpers); (3) **structured Execution Value Logging (`world.value_log`)** recording every assigned variable, concrete resolved step text, and key produced/observed values—printed in execution logs / `bdd-report` and unconditionally dumped on failure alongside `CHIP_BDD_SEED` (including values restored from cached prefixes) for exact manual GUI/CLI reproduction; and (4) **consolidating `behavior/RULES.md` into `7` crisp, orthogonal behavior testing rules** (removing brittle numeric rule citations across `crates/chip-bdd/`, `AGENTS.md`, and `specs/12-behavior-testing.md`) enforced mechanically by **`8` new static checks** in `crates/chip-bdd/tests/honesty_guards.rs` (`16/16` total) whose Phase 48 allowlists ratchet down to **`0`** by `p48-m6`. Prioritizes **behavioral honesty over artificial coverage chasing**—removing coverage smuggling and monolithic multi-command sweeps without padding tests, benchmarking post-split 4-driver & coverage runtime before deciding on optional Per-Backend `PrefixSnapshot` caching, and establishing the **new honest live 4-backend LLVM coverage baseline** at phase exit.

---

## User-Authorized Contract Remediation Scope & Audit Baseline (`v0.47.0` / `db84c5ac`)

> [!IMPORTANT]
> **Explicit Contract-Stability Authorization:** Under the contract-stability rule in `behavior/RULES.md`, existing Active `.feature` files normally remain frozen unless user-observable behavior changes. **Phase 48 is an explicit user-authorized full BDD specification remediation** updating existing `.feature` files across all 9 domains to replace bundled mega-steps, vague `Then` catch-alls, multi-fault negative inputs, and side-effect Undo chains with focused, single-target, human-executable, concrete, falsifiable scenarios—**without weakening any real domain guarantee** (and while fixing exposed verification bugs such as `remediation_r1_p45.rs:514,1782` and multi-fault negative structs).

### Full-Suite Audit Scorecard (`131` Files, `505` Active Scenarios)

| Domain | Files | Clean Files | Total Scenarios | Clean | Flagged | Flagged % | High | Med | Low | Remediated In |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :--- |
| `cad/` | 14 | 5 | 43 | 17 | **26** | 60.5% | 13 | 5 | 8 | `p48-m2` |
| `simulation/` | 9 | 0 | 36 | 12 | **24** | 66.7% | 12 | 9 | 3 | `p48-m2` |
| `post/` | 6 | 1 | 17 | 8 | **9** | 52.9% | 2 | 6 | 1 | `p48-m2` |
| `project/` | 7 | 1 | 31 | 12 | **19** | 61.3% | 6 | 8 | 5 | `p48-m2` |
| `cam/` | 31 | 9 | 130 | 48 | **82** | 63.1% | 21 | 32 | 29 | `p48-m3` |
| `setups/` | 17 | 3 | 58 | 26 | **32** | 55.2% | 16 | 7 | 9 | `p48-m3` |
| `sketches/` | 7 | 3 | 22 | 8 | **14** | 63.6% | 4 | 8 | 2 | `p48-m3` |
| `automation/` | 9 | 0 | 44 | 1 | **43** | 97.7% | 33 | 9 | 1 | `p48-m4` |
| `gui/` | 31 | 4 | 124 | 28 | **96** | 77.4% | 48 | 26 | 22 | `p48-m5` |
| **Total** | **131** | **26 (19.8%)** | **505** | **160 (31.7%)** | **345** | **68.3%** | **155** | **110** | **80** | **`p48-m2`–`p48-m5`** |

### Anti-Patterns Eliminated Across All `345` Flagged Scenarios

- **`KITCHEN_SINK_WHEN` (`231` occurrences):** Packing 3–25+ unrelated commands, options, or CAM strategies into a single scenario (e.g., multi-command CLI sweep actions in `CliR2Action` averaging `25.8` CLI runs/scenario across 12 scenarios; `parity_surface.rs` averaging `14.7`/scenario; `mcp/full_surface.rs` & `remediation_r1.rs` packing `154` calls across 12 scenarios; 7 monolithic multi-panel GUI sweep files backed by `GuiR3Request`/`GuiR4Request`).
- **`VAGUE_THEN` (`211` occurrences):** Asserting `"updates cleanly"`, `"operates accurately"`, `"reverts with undo"`, `"valid results"`, or unparameterized `"with a clear error"` / `"validation-error"` instead of observable domain behavior.
- **`OPAQUE_MEGA_STEP` (`151` occurrences):** Single Gherkin sentences delegating to monolithic RPC/CLI/GUI sweeps or silently constructing 2–4 hidden projects/ops in Rust (e.g., `nine_square_holes.step` smuggled inside scaling; `keepout_and_fixture_avoidance.feature:21` discarding its `Given` setup; `sketches_p44.rs` silent op injection; legacy multi-project `OpPassModifier` macros).
- **`MULTIPLE_TARGETS` (`150` occurrences):** Independent tests, positive+negative pairs, or `When -> Then -> When -> Then` oscillations chained inside one scenario.
- **`SIDE_EFFECT_UNDO` (`22` occurrences):** Tacking Undo onto feature/security scenarios (`18` in `gui/`, `2` in `cam/`, `1` in `setups/`, `1` in `automation/`), including 6 GUI scenarios executing Undo **invisibly inside `When`** before `Then` even runs.

---

## Core Architectural Decisions & Cross-Cutting Invariants

1. **Zero New External Rust Crates (`cargo deny check`):** `crates/chip-bdd/build.rs` already depends on `gherkin = "0.16"` (build-dependency only). `Scenario Outline:` + `Examples:` expansion, `$<name>` variable interpolation + safe arithmetic evaluator, `world.value_log` formatting, and optional `PrefixSnapshot` caching are all pure Rust with zero added Cargo dependencies.
2. **Native `Scenario Outline:` + `Examples:` Expansion (`p48-m1`):**
   - `crates/chip-bdd/build.rs` expands every `Scenario Outline:` row across all `Examples:` blocks (merging feature/rule/outline/examples tags and substituting `<column>` tokens in scenario names and step texts) into independent, isolated `ScenarioSpec` entries in `ALL_SCENARIOS` with deterministic IDs (`<rel_path>::<outline_name> [Example #<row>: col=val, ...]`) and unique `#[test]` identifiers.
   - `scripts/update_progression.py` (`extract_feature_steps` and scenario counters) mirrors exact outline row expansion so `--check-step-stats-parity` stays 100% exact between Rust `bdd-report --step-stats --json` and Python.
3. **First-Class Randomized Scenario Variables + Human-Executable Verification + Execution Value Logging (`p48-m1`):**
   - Canonical `Given` declarations:
     - `Given a variable "<name>" with an arbitrary value between <low> and <high>` (`f64`, deterministic per `GenCtx` / `CHIP_BDD_SEED`)
     - `Given a variable "<name>" with an arbitrary integer between <low> and <high>` (`i64`)
   - Stored in `world.vars: BTreeMap<String, VarValue>` and referenced in subsequent `Given`/`When`/`Then` steps via `$<name>` (plus optional safe arithmetic expressions such as `$(dx * 2)`, `$(rows * cols)`, or `$(offset + margin)`). Replaces hardcoded magic constants and opaque `"with generated dimensions"` / `"at the requested spacing"` phrasing while preserving full seed fuzzing.
   - **Human-Executable Observable Verification:** Scenarios are written so a person in the stated persona can manually follow them using ChipCutter's own controls and tools to perform the test and determine pass/fail (e.g., Measure tool reporting horizontal distance `$dx` mm and vertical distance `0` mm between named parts/features, inspector readouts, G-code tokens, exact diagnostic kinds, exit status, `<= 1.0 px` drift, `> 0` pixel diff) rather than relying on opaque internal summary helpers.
   - **Structured Execution Value Logging (`world.value_log`):** Every variable assignment (`dx = 74.25 [55..95]`), resolved interpolated concrete step text (`When I apply a 3 by 2 rectangular-array pattern with X spacing 74.25 mm and Y spacing 61.80 mm`), and key produced/observed values from `When`/`Then` steps (measured distances, instance counts, bounds, diagnostics, cache-hit origin) are logged in `world.value_log`, emitted under `--trace` / `CHIP_BDD_TRACE=1` & `bdd-report` trace/JSON output, and **unconditionally printed inside `ScenarioFailure`** alongside `CHIP_BDD_SEED` so any failure is directly reproducible in the GUI or CLI with exact numbers.
4. **Consolidated `7`-Rule `behavior/RULES.md`, Descriptive References, & Mechanical `honesty_guards.rs` Ceilings (`p48-m1` → `0` allowlist in `p48-m6`):**
   - Consolidates `behavior/RULES.md` into **`7` crisp, orthogonal behavior testing rules** (zero loss of requirements or automated guards):
     1. *Behaviorally Significant & Randomized Values* (equivalence classes, `$<name>` scenario variables, value logging, `Scenario Outline:` + `Examples:` for finite matrices)
     2. *One Cohesive Behavior per Scenario* (monotonic `Given* -> When+ -> Then+` order, single primary `When` target, `When`-as-`Given` preconditions, separated positive vs. single-fault negative tests, standalone Undo/Redo scenarios)
     3. *Complete Behavioral Coverage* (observable workflows, error outcomes, and behavior-changing input combinations)
     4. *Reusable, Atomic Step Library* (sole home for `StepParam` `kebab-case`/no-wildcard rules, atomic variants, enum cohesion, no hidden `try_*` interceptors, explicit contrasting modifiers, format-neutral phrasing, and deterministic negative unit tests for `Then` verifiers)
     5. *Stable Behavioral Contracts* (contract stability across internal refactors + `@ignore`/`@disabled` lifecycle)
     6. *Human-Executable Scenarios Using Persona Vocabulary & User Mechanisms* (scenarios a person in that persona can manually execute and verify with ChipCutter's own controls/tools; mandatory `BddDriver` routing, honest `NotApplicableToDriver`, zero direct GUI internal mutation, controlled fixture exceptions)
     7. *Truthful, Falsifiable Specs & Automated CI Guards* (concrete falsifiable `Then` outcomes banning vague catch-alls, truthful action verbs/quantifiers, zero unmentioned side work or coverage padding, backed by all `16` automated static checks in `crates/chip-bdd/tests/honesty_guards.rs`)
   - **No Brittle Rule-Number Citations or Opaque Phase-Number Shorthand:** Code comments, docstrings, specs, and plans MUST NOT cite hardcoded rule numbers (refer instead to *"the behavior testing rules (`behavior/RULES.md`)"* or a descriptive phrase) and MUST use self-explanatory descriptive names rather than opaque `"Phase X style ..."` shorthand (optionally noting *"introduced in Phase X"* only when historical context adds value). `p48-m1` codifies both rules in `PLANNING.md`, `AGENTS.md`, and `specs/12-behavior-testing.md` and sweeps brittle rule-number citations across `crates/chip-bdd/`.
   - Adds **`8` new static checks** to `crates/chip-bdd/tests/honesty_guards.rs` (`no_when_then_oscillation`, `no_vague_then_phrasing`, `no_positive_negative_bundling`, `no_side_effect_undo_bundling`, `when_complexity_ceiling`, `driver_call_fanout_ceiling`, `all_scenario_variables_declared`, plus ratcheted `OpPassModifier` / `LEGACY_TRY_FN_ALLOWLIST` ceilings). Every Phase 48 check starts with an explicit per-domain allowlist in `p48-m1`, ratchets down in each domain milestone (`p48-m2`–`p48-m5`), and reaches **`0` allowlist entries** by `p48-m6`.
5. **Honesty Over Artificial Coverage Floor (No Smuggled Coverage Padding):**
   - Splitting bundled scenarios cleanly into single-target scenarios naturally preserves real user-behavior coverage.
   - **Never artificially pad or smuggle back coverage** that was previously reached only via unrelated side work (e.g., `nine_square_holes.step` inside scaling, or 25-command `CliR2Action` option stuffing).
   - At `p48-m6`, run the live 4-backend LLVM coverage ledger to establish the **new honest post-cleanup baseline** and document any crate dipping below `80.0%` cleanly in a follow-up gap report rather than distorting Phase 48 scenarios.
6. **Empirical Step-State Caching Gate (`p48-m6` — Benchmark First, Build Only If Justified):**
   - Decompose first (`p48-m2`–`p48-m5`), then benchmark actual 4-driver (`CHIP_BDD_SEEDS=1` and `CHIP_BDD_SEEDS=3`) & `bdd_coverage.py` wall-clock time and measured `Given`-prefix hit rate in `p48-m6`.
   - Implement **Per-Backend `PrefixSnapshot` Caching** (preserving `world.vars` + `world.value_log` + `ProjectDocument` / `Arc<CadDocument>` / `ToolpathCache` / `UndoHistory`, prefix-seeded `GenCtx` for `Given`, bypass for live HTTP MCP, and **Hybrid Scene-Snapshot Re-Install** for `GuiDriver` via `install_headless_scene(...)` — never cloning `egui::Context` or `wgpu`) **only if** the post-split benchmark crosses the quantitative threshold defined in `p48-m6` (4-driver `CHIP_BDD_SEEDS=1` wall-clock regression `> 25%` vs `v0.47.0` OR `CHIP_BDD_SEEDS=3 > 12 min` OR `bdd_coverage.py > 35 min`). If enabled, `p48-m6` also adds a short note under the single-behavior scenario rule in `behavior/RULES.md` explaining that shared `Given` prefixes are cached to preserve test performance.
7. **Strict `<= 2,500` LOC Production File Ceiling & Verified Headroom Guardrails (`HEAD = db84c5ac`):**
   - Every touched or newly created `.rs` file must remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC when splitting):
     - `crates/chip-bdd/src/steps/project_dispatch_cache_p45.rs` (`2,301` LOC) — split into focused submodules during `p48-m2`.
     - `crates/chip-bdd/src/driver/cli/remediation_r2/sketch_tools.rs` (`2,287` LOC) & `setup_op.rs` (`2,079` LOC) — decompose/shrink during `p48-m4`.
     - `crates/chip-bdd/src/steps/cad/step_topology_p45.rs` (`2,251` LOC) — decompose/shrink during `p48-m2`.
     - `crates/chip-bdd/src/steps/gui/browser_and_undo.rs` (`1,955` LOC) & `driver/gui/remediation_r4/shell_picking.rs` (`1,867` LOC) — split cleanly during `p48-m5`.
     - `crates/chip-bdd/src/steps/cam_3d/remediation_r1_p45.rs` (`1,926` LOC) & `steps/contextual/passes_rotary.rs` (`1,764` LOC) — shrink/split during `p48-m3`.
     - `crates/chip-bdd/src/driver/mod.rs` (`1,719` LOC) — keep strictly `< 2,300` LOC; place Phase 48 variable/trace/snapshot modules in dedicated files (`src/vars.rs`, `src/trace.rs`, optional `src/prefix_cache.rs`).
8. **4-Driver Parity & User-Mechanism Purity:** Maintain `100%` pass rate across `InProcess`, `CLI`, `GUI`, and `MCP` (`0` failed, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), real rendered `egui` widgets/events in `GuiDriver` (zero `in_process` delegation, zero `.project_mut()` bypasses), and deterministic negative-assertion unit tests for every new/modified `Then` verifier.
9. **Test-Layer-Only Boundary (`p48-m1`–`p48-m5` — Zero Edits to Product Crates Under Test):**
   - Milestones `p48-m1`–`p48-m5` MUST ONLY modify the test engine, drivers, steps, scenarios, scripts, and documentation (`behavior/`, `crates/chip-bdd/`, `scripts/`, `specs/`, `plans/`, `PLANNING.md`, `AGENTS.md`, `docs/`) — **zero edits to product crates under test** (`crates/chip-*` other than `crates/chip-bdd`).
   - If cleaning up or tightening any scenario during `p48-m2`–`p48-m5` reveals that making the test pass requires modifying product code under test (for example, uncovering a real product defect, missing validation check, or missing UI hook), **do NOT modify product code**: record the scenario, affected product crate/file, and exact discrepancy in the **Deferred Product-Code Findings Ledger** below, **skip modifying that test** (leaving its current entry on the `honesty_guards.rs` allowlist with a `deferred: product-code finding` note), and continue the milestone.
   - All noted findings and skipped tests MUST be reviewed with the user and resolved at the **Pre-Convergence Gate** between Wave 2 and Wave 3 (`p48-m6`) before `p48-m6` converges to `0` allowlist entries.

---

## 3-Wave Execution Topology & Milestone Dependencies

```text
main (v0.47.0 / db84c5ac — Phase 48 planning baseline)
 │
 ├── Wave 1 (Foundation — Test Layer Only; MUST land first on phase-48 branch):
 │    └── p48-m1 (build.rs Outline expansion, vars/interpolation/value_log, 7-rule RULES.md consolidation,
 │                hygiene rules + citation cleanup, 8 new honesty guards + allowlists)
 │
 ├── Wave 2 (Domain Remediation — Test Layer Only; disjoint behavior/<domain>/ tracks):
 │    ├── p48-m2 (cad/ [26] + simulation/ [24] + post/ [9] + project/ [19] = 78 flagged; 33 High)
 │    ├── p48-m3 (cam/ [82] + setups/ [32] + sketches/ [14] = 128 flagged; 41 High)
 │    ├── p48-m4 (automation/ cli_* + mcp_* = 43 flagged; 33 High)
 │    └── p48-m5 (gui/ all 27 flagged files + all 18 SIDE_EFFECT_UNDO = 96 flagged; 48 High)
 │
 ├── Pre-Convergence Gate (Resolve Deferred Product-Code Findings, if any):
 │    └── Review & fix any product-code bugs/gaps logged in the Deferred Findings Ledger below,
 │        then complete the skipped tests before Wave 3 begins.
 │
 └── Wave 3 (Convergence — Benchmark, Optional Cache, 0-Allowlist Gate, Honest Coverage Baseline):
      └── p48-m6 (verify empty Deferred Findings Ledger, 4-driver & coverage benchmark, optional PrefixSnapshot cache,
                  0 allowlists, negative-assertion unit tests, live 4-backend LLVM honest baseline, specs/docs, gate)
```

*Worktree integration note for Wave 2:* `p48-m2`, `p48-m3`, `p48-m4`, and `p48-m5` own 100% disjoint `behavior/<domain>/` directories and domain step/driver files. Shared registration touchpoints (`steps/mod.rs`, `driver/mod.rs`, `steps/params/contextual.rs`, and per-domain allowlist entries in `tests/honesty_guards.rs`) are scoped cleanly per milestone and rebased linearly onto the phase branch as each Wave 2 milestone completes (zero overlapping edits to another domain's `.feature` files or allowlist rows).

---

## Deferred Product-Code Findings Ledger *(Pre-Convergence Gate)*

If remediating any scenario during `p48-m2`–`p48-m5` requires modifying product code under test (`crates/chip-*` outside `crates/chip-bdd`), log it here and skip editing that test until the Pre-Convergence Gate before `p48-m6`.

| # | Milestone | `.feature` File & Scenario | Affected Product Crate / File | Observed Discrepancy & Required Product Fix | Status |
| ---: | :--- | :--- | :--- | :--- | :--- |
| — | — | *(None yet — populated only if Wave 2 uncovers a test blocked on product-code changes)* | — | — | — |

---

## Quantitative Baseline (`v0.47.0`) vs. Phase 48 Targets (`p48-m6`)

| Metric | Verified `v0.47.0` Baseline (`db84c5ac`) | Phase 48 Target (`p48-m6`) |
| :--- | :--- | :--- |
| Flagged BDD scenarios (`High / Med / Low`) | `345 / 505` (`155` H / `110` M / `80` L) | **`0` flagged** across all `9` domains (`100%` compliant with `behavior/RULES.md`) |
| Native `Scenario Outline:` + `Examples:` support | `0` outlines (unsupported by `build.rs`) | **Full pure-Rust compile-time expansion** + Rust↔Python step-stats parity |
| Randomized Scenario Variables + Value Logging | Not supported (`GenCtx` hidden-only) | **`world.vars` + `$<name>` interpolation + `world.value_log` trace & failure dump** |
| `behavior/RULES.md` Governance Structure | `9` overlapping rules + `251` brittle numeric citations in code/docs | **`7` crisp, orthogonal rules** + **`0` brittle numeric rule citations** in `chip-bdd`, `AGENTS.md`, & `specs/12-behavior-testing.md` |
| Static Honesty Guards (`honesty_guards.rs`) | `8 / 8` passing (`OpPassModifier <= 112`, `try_* <= 49`) | **`16 / 16` passing**, **`0` allowlist entries** on all 8 new checks, `OpPassModifier <= 95`, `try_* <= 35` |
| 4-Driver Parity (`in-process`, `cli`, `gui`, `mcp`) | `1,610 / 1,610` per seed (`0` failed, `0` NYS, `0` `@ignore`) | **`100%` 4-driver parity** (`0` failed, `0` NYS, `0` `@ignore`, `0` `@disabled`) over `CHIP_BDD_SEEDS=3` |
| Live 4-Backend LLVM Coverage (`docs/bdd-coverage.json`) | `Core 18: 82.16%` L / `62.15%` B · `All 20: 82.46%` L / `62.05%` B (`20/20 >= 80%`) | **New honest post-cleanup baseline** (`5/5` dedup proofs, `0` double-counting, zero smuggled coverage; any `< 80%` crates logged cleanly for follow-up) |
| Production file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** across workspace |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Milestones

### Milestone p48-m1 — Harness Foundation: `Scenario Outline`, Randomized Variables, Execution Value Logging, & Consolidated Behavior Testing Guards ([`001-harness-outlines-variables-and-guards.md`](001-harness-outlines-variables-and-guards.md))
- **Compile-Time `Scenario Outline:` + `Examples:` Expansion:** Extend `crates/chip-bdd/build.rs` (`gherkin = "0.16"`, zero new crates) to expand `Scenario Outline:` rows across all `Examples:` tables into deterministic isolated `ScenarioSpec` entries with `<col>` substitution and merged tags; mirror exact expansion in `scripts/update_progression.py` and verify `--check-step-stats-parity`.
- **First-Class Scenario Variables & Execution Value Logging:** Add `crates/chip-bdd/src/vars.rs` (`VarValue`, `ScenarioVars`, canonical `Given a variable "<name>" with an arbitrary value|integer between <low> and <high>`, `$<name>` step interpolation + safe arithmetic) and `crates/chip-bdd/src/trace.rs` (`world.value_log` recording assigned variables, concrete interpolated step text, and key `When`/`Then` observed values, printed under `--trace` / `CHIP_BDD_TRACE=1` and unconditionally inside `ScenarioFailure` alongside `CHIP_BDD_SEED`).
- **Consolidated `7`-Rule `behavior/RULES.md`, Documentation/Code Hygiene Rules, & `8` New Mechanical Honesty Guards:** Consolidate `behavior/RULES.md` into `7` crisp, orthogonal rules (folding single-target `When`, monotonic phase order, `$<name>` variables, `Scenario Outline:`, human-executable user mechanisms, concrete falsifiable `Then`s, standalone Undo/Redo, and CI guards cleanly with zero requirement loss); codify the no-brittle-rule-numbers and no-opaque-phase-shorthand rules in `PLANNING.md`, `AGENTS.md`, and `specs/12-behavior-testing.md` while sweeping brittle rule-number citations across `crates/chip-bdd/`; and implement all `8` new static checks in `crates/chip-bdd/tests/honesty_guards.rs` (`16/16` total) with initial per-domain shrinking allowlists.

### Milestone p48-m2 — `cad/`, `simulation/`, `post/`, & `project/` Behavioral Cleanup ([`002-cad-simulation-post-project-cleanup.md`](002-cad-simulation-post-project-cleanup.md))
- **78 Flagged Scenarios (`33` High, `28` Med, `17` Low):** Remediate all flagged scenarios across `cad/` (`26`), `simulation/` (`24`), `post/` (`9`), and `project/` (`19`).
- **Key Remediations:** Convert 28 malformed-mesh checks (`mesh_format_edge_cases.feature`), resolution tiers, shaped-cutter GPU parity (`gpu_heightfield_cutters_and_carryover.feature:17` split per cutter so small-volume cutters can't be masked), and sample categories to clean `Scenario Outline`s; eliminate `nine_square_holes.step` coverage smuggling (`step_surfaces_extra_p45.rs:367–612`); fix `periodic_bspline_and_placement_step.feature:7` outward-normal assertion; split dual-run positive/negative simulations (`crash_and_gouge_detection.feature:24`, `volumetric_and_rotary_simulation.feature:15`); retire all `4` legacy post `OpPassModifier` macros (`generated-inch-peck-drilling`, `generated-rotary-post-spiral`, `internal-and-external-thread-post`, `empty-setup-and-unsafe-post-pair`) and the dual-project `try_*` hook in `steps/project.rs`; split `project_dispatch_cache_p45.rs` (`2,301` LOC) and `step_topology_p45.rs` (`2,251` LOC); ratchet all `cad/`/`simulation/`/`post/`/`project/` honesty-guard allowlists to `0`.

### Milestone p48-m3 — `cam/`, `setups/`, & `sketches/` Behavioral Cleanup ([`003-cam-setups-sketches-cleanup.md`](003-cam-setups-sketches-cleanup.md))
- **128 Flagged Scenarios (`41` High, `47` Med, `40` Low):** Remediate all flagged scenarios across `cam/` (`82`), `setups/` (`32`), and `sketches/` (`14`).
- **Key Remediations:** Fix real verification bugs (`remediation_r1_p45.rs:514` missing neck-reach setup/error assertion & `L1782` missing projected axial U bounds; multi-fault negative structs in `patterned_model_instancing.feature:40` and `sheet_nesting_and_shared_tabs.feature:37`; `keepout_and_fixture_avoidance.feature:21` discarding its `Given` setup; `sketches_p44.rs` silent op injection); decompose 8-op mega-scenarios (`untested_strategies_and_advisor.feature:62`), retire hidden multi-project `OpPassModifier` macros in `passes_reach.rs` and `passes_rotary.rs`; convert strategy/containment/grain/font/snap/pick matrices to `Scenario Outline`s; introduce explicit `$var` dimensions & observable assertions; extract all `3` `SIDE_EFFECT_UNDO` cases (`workpiece_material_presets.feature:14`, `global_tools_and_derived_presets.feature:7`, `per_setup_orientation_and_stock_placement.feature:7`) into standalone `When`-as-`Given` Undo scenarios; eliminate `When->Then->When` cycles in `stock_modes_and_validation.feature`; ratchet all `cam/`/`setups/`/`sketches/` allowlists to `0`.

### Milestone p48-m4 — `automation/` (CLI & MCP) Behavioral Cleanup ([`004-automation-cli-mcp-cleanup.md`](004-automation-cli-mcp-cleanup.md))
- **43 Flagged Scenarios (`33` High, `9` Med, `1` Low):** Remediate all flagged scenarios across all `9` files in `behavior/automation/` (`cli_*` and `mcp_*`).
- **Key Remediations:** Break apart the 4 monolithic multi-command CLI/MCP driver sweeps—`driver/cli/remediation_r2/*.rs` (`309` CLI calls / `12` scenarios, `2,287` & `2,079` LOC), `driver/cli/parity_surface.rs` (`88` CLI calls / `6` scenarios), `driver/mcp/full_surface.rs` (`71` MCP calls / `5` scenarios), and `driver/mcp/remediation_r1.rs` (`83` MCP calls / `7` scenarios)—into single-target scenarios & `Scenario Outline`s with concrete JSON payload, terminal output, and exit-code assertions; extract the `1` `SIDE_EFFECT_UNDO` case (`mcp_and_cli_automation.feature:16`) into a standalone MCP Undo scenario; strictly refuse to pad/smuggle removed option-stuffing coverage; bring every CLI/MCP driver helper under `driver_call_fanout_ceiling` and ratchet all `automation/` allowlists to `0`.

### Milestone p48-m5 — `gui/` Behavioral Cleanup & Standalone Undo Extraction ([`005-gui-cleanup-and-standalone-undo.md`](005-gui-cleanup-and-standalone-undo.md))
- **96 Flagged Scenarios (`48` High, `26` Med, `22` Low):** Remediate all flagged scenarios across all `27` flagged files in `behavior/gui/`.
- **Key Remediations:** Break apart the 7 monolithic multi-panel GUI sweep files backed by `GuiR3Request`/`GuiR4Request` (`desktop_toolbar_overlays_and_panels_p45`, `app_shell_menus_and_picking`, `operation_inspector_tabs_and_passes`, `setup_inspector_tabs_and_fixtures`, `tool_library_and_browser_context_menus`, `settings_machine_gcode_and_simulation_ui`, `workholding_wizards_and_sketch_editor`), rewrite `nesting_patterns_and_shared_tabs_ui.feature` using randomized `$dx`/`$dy`/`$radius`/`$offset` + Measure-tool horizontal/vertical/radial distance verifications, split `inspectors_and_modals.feature`, `workspace_shortcuts_and_gizmos.feature`, and `tabbed_multi_project_workspace.feature`; eliminate `When->Then->When` cycles in `mcp_multi_agent_connections.feature`; extract all **`18` `SIDE_EFFECT_UNDO` cases** (including the 6 hidden-inside-`When` cases) into standalone `When`-as-`Given` Undo scenarios; maintain real rendered `egui` widget/event interaction (zero `in_process` delegation); ratchet all `gui/` allowlists to `0`.

### Milestone p48-m6 — Step-State Caching Benchmark, Zero-Allowlist Gate, & Honest Coverage Baseline ([`006-caching-benchmark-honest-baseline-and-gate.md`](006-caching-benchmark-honest-baseline-and-gate.md))
- **Empirical Wall-Clock Benchmark & Conditional Caching:** Benchmark post-split 4-driver (`CHIP_BDD_SEEDS=1` & `3`) and `bdd_coverage.py` runtime plus measured `Given`-prefix hit rate against `v0.47.0`; implement Per-Backend `PrefixSnapshot` Caching (preserving `world.vars`, `world.value_log`, `ProjectDocument`/`Arc<CadDocument>`/`ToolpathCache`/`UndoHistory`, live-HTTP MCP bypass, and Hybrid `GuiDriver` scene re-install via `install_headless_scene`) **only if** the quantitative decision threshold triggers, then re-benchmark (and if enabled, add the brief caching note under the single-behavior scenario rule in `behavior/RULES.md`).
- **Zero-Allowlist Ratification, Honest Coverage Ledger, & Release Gate:** Verify `honesty_guards.rs` **`16/16` passing** with **`0` allowlist entries** across all 8 new checks, ratcheted `OpPassModifier <= 95` and `LEGACY_TRY_FN_ALLOWLIST <= 35`, and full negative-assertion unit tests for all new/updated `Then` helpers; run live 4-backend LLVM coverage (`scripts/bdd_coverage.py --update-ledger`) to record the **new honest post-cleanup baseline** and publish a clean follow-up gap report for any crate `< 80.0%`; update `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `scripts/update_progression.py` (`p48-m1`–`p48-m6`), `docs/progression.html`, and `docs/progression-analysis.md`; pass the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate.

---

## Phase Exit Criteria

- [ ] `crates/chip-bdd` natively expands `Scenario Outline:` + `Examples:` at compile time (`build.rs`, `catalog.rs`, `bdd-report`) with exact Rust↔Python `--check-step-stats-parity` in `scripts/update_progression.py`.
- [ ] First-class randomized Scenario Variables (`Given a variable "<name>" with an arbitrary value|integer between <low> and <high>`, `world.vars`, `$<name>` interpolation + safe arithmetic) and Execution Value Logging (`world.value_log`, `--trace`/`CHIP_BDD_TRACE=1`, unconditional `ScenarioFailure` dump alongside `CHIP_BDD_SEED`) are live, unit-tested, and used across rewritten scenarios with concrete human-executable user-observable verifications.
- [ ] `behavior/RULES.md` is consolidated into **`7` crisp, orthogonal behavior testing rules** (zero lost requirements), `PLANNING.md`/`AGENTS.md`/`specs/12-behavior-testing.md` codify both the no-brittle-rule-numbers and no-opaque-phase-shorthand hygiene rules, brittle numeric rule citations are cleaned up across `crates/chip-bdd/`, and `crates/chip-bdd/tests/honesty_guards.rs` passes **`16/16`** with **`0` allowlist entries** on all 8 new static clarity checks (`no_when_then_oscillation`, `no_vague_then_phrasing`, `no_positive_negative_bundling`, `no_side_effect_undo_bundling`, `when_complexity_ceiling`, `driver_call_fanout_ceiling`, `all_scenario_variables_declared`), `OpPassModifier <= 95`, and `LEGACY_TRY_FN_ALLOWLIST <= 35`.
- [ ] All **`345` flagged scenarios** across all **`9` domains** (`cad/`, `simulation/`, `post/`, `project/`, `cam/`, `setups/`, `sketches/`, `automation/`, `gui/`) are remediated—including all `22` `SIDE_EFFECT_UNDO` cases extracted into standalone Undo scenarios and all exposed verification bugs (`remediation_r1_p45.rs:514,1782`, multi-fault negative structs, `periodic_bspline_and_placement_step.feature:7`, `gpu_heightfield_cutters_and_carryover.feature:17`, `nine_square_holes.step` smuggling, `keepout_and_fixture_avoidance.feature:21`, `sketches_p44.rs` silent op injection) fixed cleanly, with zero unreviewed product-code changes during Wave 1–2 and every entry in the Deferred Product-Code Findings Ledger resolved prior to `p48-m6`.
- [ ] Every new or modified `Then` verifier has a deterministic negative-assertion unit test in `crates/chip-bdd` per the behavior testing rules.
- [ ] Post-split 4-driver & coverage wall-clock benchmark is recorded in `p48-m6`, and Per-Backend `PrefixSnapshot` caching is either implemented & verified (if threshold exceeded, updating `behavior/RULES.md` with the caching note) or explicitly deferred with benchmark evidence.
- [ ] Live 4-backend LLVM coverage ledger (`docs/bdd-coverage.json`, `5/5` proofs, `0` double-counting) records the honest post-cleanup baseline (with any crate `< 80.0%` logged cleanly for follow-up rather than artificially padded), `docs/progression.html`, `docs/progression-analysis.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, and `000-overview.md` are synchronized, `0` production files exceed `2,500` LOC, `0` new external Rust crates are added, and the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`) passes cleanly.
