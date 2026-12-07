# Milestone p38-m4 Implementation Plan — BDD Scenario Step Convergence & Canonical Reuse Cleanup

## Goal

Converge fragmented, single-use Gherkin steps across ChipCutter's `behavior/` catalog onto small, composable, reusable canonical steps modeled on `When I generate toolpaths for the setup` (`78×` reuse) and `When I run stock simulation for the setup` (`22×` reuse)—eliminating all **13** single-use `I simulate ...` variations and consolidating the highest-fragmentation `When`, `Then`, and composable `Given` step families while deleting redundant duplicate step handlers across `crates/chip-bdd/src/steps/`. Lift exact `(StepKind, text)` step reuse from **`4.6%`** (`1.26×`) to **`>= 12%`** (**`>= 1.55×`**, reducing unique steps by **`>= 100`**) with **zero dropped scenarios**, **zero weakened assertions**, and **100% three-driver parity** (`0` `Not Yet Supported`, `0` `@ignore`).

> [!IMPORTANT]
> **Rule 5 Governance Gate (`behavior/RULES.md` §Rule 5):**
> Modifying existing `.feature` files for canonical step convergence requires **explicit user review and approval** (granted by approving this Phase 38 plan). Existing `.feature` files are **never** touched during planning or production feature milestones (`p38-m1`–`p38-m3`); all existing-scenario phrasing convergence is isolated strictly in this dedicated milestone (`p38-m4`) so reviewers can inspect pure step-convergence diffs independently of behavioral changes. Every scenario must preserve its exact user-observable behavioral contract and assertion strength.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-38-m4` / `../ChipCutter-wt-p38-m4`
- **Crates & Files:**
  - `behavior/{cam,setups,simulation,project,post,gui,automation}/*.feature` — converge fragmented single-use `When`, `Then`, and composable `Given` phrasing onto canonical reusable steps (strictly preserving scenario count, persona vocabulary per Rule 6, equivalence-class setup values per Rule 1, single-behavior focus per Rule 2, and full assertion coverage per Rule 3)
  - `crates/chip-bdd/src/steps/**` — consolidate and delete redundant duplicate step handlers made obsolete by canonical step convergence (currently `84` files / `48,368` lines with `756` exact 1:1 handlers)
  - `crates/chip-bdd/src/registry.rs` — optional clean parameterized/shared helper registration if strictly needed to avoid copy-paste boilerplate without sacrificing `StepRegistry::audit_scenarios` exactness
  - `crates/chip-bdd/src/tests.rs` & `crates/chip-bdd/tests/behavior_scenarios.rs` — update negative assertion unit tests (Rule 4) for consolidated canonical `Then` steps and verify all 3 meta-tests (`all_discovered_feature_steps_are_bound`, `all_feature_personas_are_defined`, `no_runner_mechanic_tags_in_feature_files`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Zero Dropped Scenarios & Zero Weakened Assertions:** Every existing scenario (`190` pre-Phase-38 + `8` Phase 38 = `198` Active scenarios) remains Active with identical or stronger behavioral assertions verified across `CHIP_BDD_SEEDS=3`.
  - **All `66` `BddDriver` Methods Preserved:** Do not regress driver abstraction parity across `InProcessDriver`, `CliDriver`, and `GuiDriver`.
  - **100% Three-Driver Parity:** `0` `Not Yet Supported`, `0` `@ignore` across `InProcess`, `CLI`, and `GUI`.
  - Strict compliance with `behavior/RULES.md` Rules 1–7 (`As a CNC Machinist` / `As a Signmaker` vocabulary, zero internal crate/struct/shader jargon).

---

## Quantitative Baseline & Targets

Measured via `scripts/update_progression.py`'s exact `(StepKind, text)` metric prior to Phase 38:

| Metric | Pre-Phase-38 Baseline | Target After `p38-m4` (incl. Phase 38 scenarios) |
|---|---|---|
| Feature files / Active scenarios | `71` files / `190` Active | `73` files / `198` Active (`0` dropped) |
| Total step lines | `956` | `>= 980` (decomposing compound steps cleanly) |
| Unique `(StepKind, text)` steps | `756` | **`<= 656`** (`>= 100` fewer unique steps vs. baseline) |
| Exact step reuse % (`count >= 2`) | `4.6%` (`35` reused / `721` single-use) | **`>= 12.0%`** |
| Reuse ratio (`step_lines / unique_steps`) | `1.26×` | **`>= 1.55×`** |
| `crates/chip-bdd/src/steps/` handlers | `756` 1:1 handlers (`84` files / `48,368` SLOC) | Deduplicated; dead single-use handlers deleted |

---

## Proposed Changes

### 1. Complete Elimination of All `13` Single-Use `I simulate ...` Variations
Replace all `13` zero-reuse `When I simulate ...` steps by separating setup/fault preconditions (`Given` / `When` configuration step) from the four canonical simulation execution steps:
- `When I run stock simulation for the setup` *(already `22×` reuse)*
- `When I run volumetric 3D stock simulation for the setup` *(already `8×` reuse)*
- `When I run 4th-axis rotary stock simulation for the setup` *(already `4×` reuse)*
- `When I run stock simulation across all setups` *(already `4×` reuse)*

Exact `13`-step worklist to eliminate (`0` remaining `I simulate ...` steps after `p38-m4`):

| # | File & Line | Existing Single-Use Step | Target Canonical Decomposition |
|---|---|---|---|
| 1 | `behavior/cam/rotary_4axis_strategies.feature:10` | `When I simulate the 2-linear-plus-rotary setups` | `When I run 4th-axis rotary stock simulation for the setup` (or `across all setups` for multi-setup pair) |
| 2 | `behavior/cam/rotary_4axis_strategies.feature:34` | `When I simulate the simultaneous 4th-axis helical flute setups` | `When I run 4th-axis rotary stock simulation for the setup` |
| 3 | `behavior/cam/rotary_4axis_strategies.feature:48` | `When I simulate the lowered radial top height rotary roughing operations` | `When I run 4th-axis rotary stock simulation for the setup` |
| 4 | `behavior/cam/rotary_4axis_strategies.feature:66` | `When I simulate the cusp-height rotary finishing setups` | `When I run 4th-axis rotary stock simulation for the setup` |
| 5 | `behavior/cam/undercut_and_thread_verification.feature:38` | `When I simulate the un-drilled helical thread milling plunge into solid stock` | `Given`/`When` configure un-drilled plunge + `And I run volumetric 3D stock simulation for the setup` |
| 6 | `behavior/cam/undercut_and_thread_verification.feature:39` | `When I simulate the over-depth helical thread milling sequence exceeding cutter neck reach` | `Given`/`When` configure over-depth thread pass + `And I run volumetric 3D stock simulation for the setup` |
| 7 | `behavior/setups/expanded_workholding_fixtures.feature:34` | `When I simulate a cutter pass encroaching into the matched machinist parallels` | `When I configure a cutter pass encroaching into the setup fixture` + `And I run volumetric 3D stock simulation for the setup` |
| 8 | `behavior/setups/keepout_and_fixture_avoidance.feature:10` | `When I simulate the setup with automatic rapid fixture avoidance disabled` | `When I disable automatic rapid fixture avoidance for the setup` + `And I run stock simulation for the setup` |
| 9 | `behavior/setups/keepout_and_fixture_avoidance.feature:12` | `When I simulate the setup with automatic rapid fixture avoidance enabled` | `When I enable automatic rapid fixture avoidance for the setup` + `And I run stock simulation for the setup` |
| 10 | `behavior/setups/keepout_and_fixture_avoidance.feature:19` | `When I simulate the fixture-trimmed 2.5D and 3D setups` | `When I run stock simulation across all setups` |
| 11 | `behavior/setups/rotary_fixtures_and_plate_clamps.feature:12` | `When I simulate a cutter pass encroaching into the 4th-axis rotary assembly` | `When I configure a cutter pass encroaching into the setup fixture` + `And I run 4th-axis rotary stock simulation for the setup` |
| 12 | `behavior/simulation/crash_and_gouge_detection.feature:21` | `When I simulate a cut striking the workholding clamp` | `When I configure a cutter pass encroaching into the setup fixture` + `And I run stock simulation for the setup` |
| 13 | `behavior/simulation/crash_and_gouge_detection.feature:22` | `When I simulate a shallow through-cut within the spoilboard's allowed overcut` | `When I configure a shallow through-cut within the spoilboard's allowed overcut` + `And I run stock simulation for the setup` |

### 2. High-Fragmentation `When` Verb Family Convergence
Audit and converge the top single-use `When` families onto canonical actions:
- `I generate...` (`9` single-use variants) → canonical `When I generate toolpaths for the setup` / `When I generate toolpaths across all setups` (pushing setup/operation-specific context to `Given`).
- `I run...` (`17` single-use variants) → canonical `When I run stock simulation for the setup`, `When I run volumetric 3D stock simulation for the setup`, `When I run 4th-axis rotary stock simulation for the setup`, `When I run stock simulation across all setups`, and `When I run the machinability advisor for the setup`.
- `I post...` (`8` single-use variants) → canonical `When I post G-code for the setup` / `When I post G-code across all setups` (with post/dialect configuration expressed in `Given`).
- `I validate...` (`4` single-use variants) → canonical `When I validate the project`.
- `I attempt to...` (`16` single-use variants) → converge duplicate negative-path phrasing (e.g., `When I attempt to generate toolpaths for the setup`, `When I attempt to post G-code for the setup`, `When I attempt to load the file`).
- `I inspect tool reach...` (`5` single-use variants) → canonical `When I inspect tool reach for the setup`.
- `I apply...` (`8` single-use variants) → canonical `When I apply the recommended machinability fix` and shared transform/preset application steps.

### 3. High-Fragmentation `Then` Assertion & Composable `Given` Family Convergence
- **`Then` families:**
  - `*stock simulation*` (`20` single-use variants) → converge onto canonical `Then stock simulation reports zero critical crashes or gouges`, `Then volumetric stock simulation reports zero critical collisions or gouges`, `Then 4th-axis rotary stock simulation reports zero collisions`, `Then stock simulation reports a fixture collision`, and targeted quantitative metrology assertions.
  - `*project validation*` (`16` single-use variants) → converge onto `Then project validation succeeds with zero errors`, `Then project validation reports a validation error`, and `Then project validation reports a validation warning` (paired with concise domain-specific detail assertions only where behaviorally distinct).
  - `*toolpath generation*` (`8` single-use variants) → converge onto `Then toolpath generation fails with an actionable error` / `Then toolpath generation succeeds with non-empty cutting passes`.
  - `*tool reach inspection*` (`5` single-use variants) → converge onto canonical reachability / clearance assertion steps.
- **Composable `Given` families:**
  - Split oversized compound `Given` lines that repeat common base worlds (`Given an open desktop workspace`, `Given a 4th-axis rotary setup with cylindrical stock`, `Given a setup with a 3D part model inside larger raw stock`, `Given a Pure-2D setup with raw sheet stock`) into reusable base `Given` + focused `And` modifier steps where it materially improves clarity and reuse across 3+ scenarios.

### 4. Step Handler Deduplication & Dead-Code Cleanup (`crates/chip-bdd/src/steps/`)
- Remove every orphaned step handler in `crates/chip-bdd/src/steps/` after convergence; verify `StepRegistry::audit_scenarios` reports zero dead or unbound steps.
- Consolidate duplicate assertion helper functions across step modules and add/update Rule 4 negative unit tests in `crates/chip-bdd/src/tests.rs` for every canonical `Then` step introduced or widened.

---

## BDD Scenarios Planned

- **Zero new `@ignore` scenarios; zero dropped scenarios:** All `198` Active scenarios (`190` pre-existing + `8` Phase 38) remain Active and green across `InProcess`, `CLI`, and `GUI` (`0` `@ignore`, `0` `Not Yet Supported`).

---

## Verification Plan

1. **Meta-Tests & Negative Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `cargo test --locked -p chip-bdd --lib`
2. **Full 3-Driver Multi-Seed Parity Gate:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
3. **Quantitative Reuse Lift Verification:**
   - Run `python3 scripts/update_progression.py` (dry-run / stdout metrics) and verify:
     - `0` remaining `I simulate ...` step occurrences
     - `bdd_step_reuse_pct >= 12.0%`
     - `bdd_reuse_ratio >= 1.55`
     - Unique steps reduced by `>= 100` vs. the `756`-step pre-Phase-38 baseline
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
