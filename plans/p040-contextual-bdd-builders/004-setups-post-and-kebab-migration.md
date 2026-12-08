# Milestone p40-m4 Implementation Plan — `setups/` & `post/` Contextual Builders + Global `kebab-case` Enum Migration

## Goal

Complete Phase 40's contextual composition rollout across `behavior/setups/*.feature` and `behavior/post/*.feature` (retiring the remaining `BddWorld` setup/post shadow state and `setup_sim.rs` side-channel hooks), **migrate all `58` existing Phase 39 `StepParam` enums (`177` variants, including all `136` multi-word prose variants) to uniform single-token `kebab-case` across the entire repository**, and **promote `kebab-case` validation to strict global mechanical enforcement** inside `StepRegistry::register_param::<E>()` and `StepRegistry::validate_templates()`—delivering the full Phase 40 reuse targets (`single-use Givens <= 60`, `template_reuse_pct >= 26.0%`, `template_reuse_ratio >= 2.40×`, `0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants) with `100%` three-driver parity and exact `scripts/update_progression.py --check-step-stats-parity` agreement.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-40-m4` / `../ChipCutter-wt-p40-m4`
- **Crates & Files:**
  - **Part A — `setups/` & `post/` Contextual Convergence:**
    - `behavior/setups/{keepout_and_fixture_avoidance,two_sided_stock_carryover,workholding_fixtures_and_keepouts,expanded_workholding_fixtures,rotary_setup_configuration,rotary_fixtures_and_plate_clamps,stock_modes_and_validation,height_hierarchy_validation,wcs_orientation_and_origin,wcs_alignment_and_pure2d_stock}.feature`
    - `behavior/post/{atc_multi_tool_posting,split_by_tool_and_dialects,thread_mill_posting,machine_definitions_and_limits,post_safety_and_profile_guards}.feature`
    - `crates/chip-bdd/src/builders/world_context.rs` — add `MachineClass` (`atc-capable`, `non-atc`, `4-axis-rotary`, `higher-power-mill`, `lower-power-machine`), multi-setup `SetupTag` carryover helpers (`op-1-top` → `op-2-flipped`), fixture/keepout context builders, and post-dialect context helpers
    - `crates/chip-bdd/src/steps/{setups,keepout_reach,orientation_workholding,fixture_plate,post,contextual}/**` — migrate setup/workholding/post `Given` builders onto `WorldCursor` + `ContextSimPlan` and delete superseded monolithic handlers
    - `crates/chip-bdd/src/world.rs` & `crates/chip-bdd/src/steps/simulation/setup_sim.rs` — retire `two_sided`, `adaptive_fixture`, `atc_post` shadow fields (where cleanly subsumed by `WorldCursor`) and remove the remaining `try_sim_rapid_avoid` / `try_sim_encroaching_parallels` side-channel checks from `setup_sim.rs`
  - **Part B — Global `kebab-case` Migration of All Phase 39 `StepParam` Enums:**
    - `crates/chip-bdd/src/steps/params/{cad_cam_post,gui_mcp,setups_sim,contextual,mod}.rs` — convert every multi-word or mixed-case `StepParam` variant (`136` variants across `58` Phase 39 enums) to lowercase ASCII `kebab-case` (`[a-z0-9]+(-[a-z0-9]+)*`), e.g.:
      - `volumetric 3D` → `volumetric-3d`, `4th-axis rotary` → `4th-axis-rotary`, `critical crashes or gouges` → `critical-crashes-or-gouges`
      - `zero errors` → `zero-errors`, `a validation error` → `validation-error`, `a validation warning` → `validation-warning`
      - `authenticated network` → `authenticated-network`, `unauthenticated network` → `unauthenticated-network`
      - `Flip-Jig` → `flip-jig`, `Auto Soft-Jaw` → `auto-soft-jaw`
      - `Undo` → `undo`, `Redo` → `redo`, `GRBL` → `grbl`, `LinuxCNC` → `linuxcnc`
      - Update template surrounding prepositions/articles cleanly where needed so every Gherkin step reads naturally in machinist prose while keeping enum tokens crisp and unambiguous.
    - `behavior/**/*.feature` — update every call site of migrated Phase 39 parameterized templates across all `74` `.feature` files (preserving every scenario's exact behavioral contract and assertion strength).
    - `crates/chip-bdd/src/{param_negative_tests,param_negative_tests_m4,template_tests,tests}.rs` — update token fixtures and Rule 4 negative unit tests to use the migrated `kebab-case` variants.
  - **Part C — Strict Global `kebab-case` Enforcement & Telemetry Parity:**
    - `crates/chip-bdd/src/template.rs` & `crates/chip-bdd/src/registry.rs` — remove the transitional opt-in `REQUIRE_KEBAB_CASE` toggle from `p40-m1` and make `is_valid_kebab_case` **unconditionally enforced** inside `validate_param_type_spec::<E>()` / `StepRegistry::register_param::<E>()` / `StepRegistry::validate_templates()` for every `StepParam` variant in the repository.
    - `scripts/update_progression.py` & `scripts/tests/test_*.py` — verify Python template parser handles all uniform `kebab-case` templates cleanly and passes `--check-step-stats-parity` bit-for-bit against `bdd-report --step-stats --json` (patching regex/tokenizer edge cases only if any new contextual syntax requires it, while preserving historical pre-Phase-40 commit metrics identically).
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - Every `StepParam` enum across the entire workspace strictly satisfies `^[a-z0-9]+(-[a-z0-9]+)*$` (mechanically enforced; impossible to regress).
  - Rule 1 equivalence classes preserved everywhere (no literal dimensions, no machine brand names, no catch-all mega-enums).
  - Rule 4 negative assertion unit tests green for every consolidated `Then` template.
  - `100%` 3-driver parity (`InProcess`, `CLI`, `GUI`, `0` `@ignore`, `0` `Not Yet Supported`).

---

## Quantitative Baseline & Targets

| Metric | Phase 39 Baseline (`v0.39.0`) | Target After `p40-m4` |
|---|---|---|
| Feature files / Active scenarios | `74` files / `201` Active | `74` files / `>= 202` Active (`0` dropped behaviors) |
| Single-use `Given` templates/steps | `146` | **`<= 60`** |
| Template-aware reuse % (`count >= 2`) | `20.72%` (`110 / 531`) | **`>= 26.0%`** |
| Template-aware reuse ratio (`inv / unique`) | `1.94×` (`1,031 / 531`) | **`>= 2.40×`** |
| Unused bindings & unused `StepParam` variants | `0` / `0` | **`0` / `0`** |
| Non-`kebab-case` `StepParam` variants | `136` / `177` | **`0`** (strict global enforcement) |
| Ambiguous adjacent contextual op pairs | n/a | **`0`** (mechanically enforced) |
| 3-driver parity & `@ignore` count | `574/574`, `0` NYS, `0` `@ignore` | **`100%` passing**, **`0` NYS**, **`0` `@ignore`** |

---

## Proposed Execution Sequence

1. **Pass 1 — `setups/` Contextual Builders:**
   - Migrate `keepout_and_fixture_avoidance`, `two_sided_stock_carryover`, `workholding_fixtures_and_keepouts`, `expanded_workholding_fixtures`, and remaining eligible `setups/` features onto `WorldCursor` (`SetupTag`, `FixturePreset`, `StockPreset`, `SetupKind`) and `ContextSimPlan`.
   - Retire remaining `setup_sim.rs` side-channel hooks (`try_sim_rapid_avoid`, `try_sim_encroaching_parallels`) and redundant `BddWorld` shadow fields (`two_sided`, `adaptive_fixture`).
2. **Pass 2 — `post/` Contextual Builders:**
   - Introduce `MachineClass` (`atc-capable`, `non-atc`, `4-axis-rotary`, `higher-power-mill`, `lower-power-machine`) and migrate `post/` features (`atc_multi_tool_posting`, `split_by_tool_and_dialects`, `thread_mill_posting`, `machine_definitions_and_limits`, `post_safety_and_profile_guards`) onto contextual machine/setup/multi-tool builders, retiring `world.atc_post` shadow state where superseded.
3. **Pass 3 — Global `kebab-case` Migration & Strict Enforcement:**
   - Migrate all `58` Phase 39 `StepParam` enums across `steps/params/{gui_mcp,setups_sim,cad_cam_post}.rs`, update matching `.feature` lines and negative unit tests, and flip `validate_param_type_spec` / `StepRegistry::validate_templates()` to **unconditional strict `kebab-case` enforcement** across every `StepParam` enum.
   - Add dedicated unit tests in `template_tests.rs` verifying that any non-`kebab-case` variant (spaces, uppercase, underscores, leading/trailing/double hyphens) fails `StepRegistry::validate_templates()` immediately.
4. **Pass 4 — Telemetry Parity & Target Audit:**
   - Run `bdd-report --step-stats --json` and `python3 scripts/update_progression.py --check-step-stats-parity`, verifying exact Rust↔Python agreement and verifying every quantitative target (`single-use Givens <= 60`, `template_reuse_pct >= 26.0%`, `template_reuse_ratio >= 2.40×`, `0` unused bindings, `0` unused variants, `0` non-kebab variants).

---

## BDD Scenarios Planned

- **Zero new `@ignore` scenarios; zero dropped behaviors:**
  - All `>= 202` Active scenarios across `74` `.feature` files remain Active and `100%` passing across `InProcess`, `CLI`, and `GUI` (`0` `@ignore`, `0` `Not Yet Supported`).

---

## Verification Plan

1. **Meta-Audits, Strict `kebab-case` Tests, & Rule 4 Negative Tests:**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **Quantitative Target & Rust↔Python Parity Gate:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - Confirm:
     - `single-use Givens <= 60`
     - `template_reuse_pct >= 26.0%`
     - `template_reuse_ratio >= 2.40`
     - `unused_bindings == 0`, `unused_enum_variants == 0`, `0` non-`kebab-case` `StepParam` variants, and `0` ambiguous adjacent contextual ops.
3. **Full 3-Driver Multi-Seed Parity Gate:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
