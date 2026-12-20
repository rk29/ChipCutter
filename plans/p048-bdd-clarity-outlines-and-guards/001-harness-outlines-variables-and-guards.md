# Milestone p48-m1 Implementation Plan — Harness Foundation: `Scenario Outline`, Randomized Variables, Execution Value Logging, & Consolidated Behavior Testing Guards

## Goal

Build the zero-dependency harness and governance foundation required by all four Wave 2 domain-cleanup milestones (`p48-m2`–`p48-m5`):
1. Native compile-time **`Scenario Outline:` + `Examples:`** expansion in `crates/chip-bdd` (`build.rs`, `catalog.rs`, `registry.rs`, `bdd-report`) with exact Rust↔Python parity in `scripts/update_progression.py`.
2. First-class **Randomized Scenario Variables** (`Given a variable "<name>" with an arbitrary value between <low> and <high>` and integer variant, `world.vars: BTreeMap<String, VarValue>`, `$<name>` step interpolation, and safe arithmetic expressions).
3. Structured **Execution Value Logging (`world.value_log`)** recording variable assignments, concrete resolved step text, and key produced/observed `When`/`Then` values—available via `--trace` / `CHIP_BDD_TRACE=1` & `bdd-report` and unconditionally dumped inside `ScenarioFailure` alongside `CHIP_BDD_SEED` so any failure is manually reproducible in GUI/CLI with exact numbers.
4. **Consolidate `behavior/RULES.md` into `7` crisp, orthogonal behavior testing rules** (zero loss of requirements or automated guards), codify both documentation/code hygiene rules (no brittle rule-number citations; no opaque `"Phase X style ..."` shorthand) in `PLANNING.md`, `AGENTS.md`, and `specs/12-behavior-testing.md`, sweep brittle numeric rule citations out of `crates/chip-bdd/`, and add **`8` new mechanical static checks** in `crates/chip-bdd/tests/honesty_guards.rs` starting with exact per-domain shrinking allowlists (zero breakage of existing `505` scenarios in `p48-m1`, while mechanically blocking any new violations across `p48-m2`–`p48-m5`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-48-m1` / `../ChipCutter-wt-p48-m1` (Wave 1 — lands first on `phase-48-bdd-clarity` before Wave 2 branches fork)
- **Crates & Files Owned:**
  - `crates/chip-bdd/build.rs` (`298` LOC) — compile-time `Scenario Outline:` + `Examples:` row expansion
  - `crates/chip-bdd/src/vars.rs` *(new)* — `VarValue`, `ScenarioVars`, `$<name>` interpolation & safe arithmetic parser/evaluator, canonical `Given a variable ...` bindings
  - `crates/chip-bdd/src/trace.rs` *(new)* — `ValueLogEntry`, `ExecutionValueLog`, structured terminal/failure/JSON formatting, `CHIP_BDD_TRACE` helper
  - `crates/chip-bdd/src/world.rs` (`296` LOC) — add `pub vars: ScenarioVars` and `pub value_log: ExecutionValueLog` fields + ergonomic recording helpers (`record_var`, `record_resolved_step`, `record_observation`)
  - `crates/chip-bdd/src/template.rs` (`1,128` LOC) — add typed numeric-or-variable placeholder token support (`VarNum` / `VarInt` or resolved-text matching while **still rejecting** unconstrained `str`/`string`/`text`/`f32`/`f64`/`float` wildcards per the behavior testing rules!)
  - `crates/chip-bdd/src/registry.rs` (`1,042` LOC) — extend `ScenarioSpec` with optional `outline_name: Option<&'static str>` / `example_row: Option<usize>` metadata and variable-aware step resolution/statistics
  - `crates/chip-bdd/src/lib.rs` (`986` LOC) — interpolate `$<name>` tokens against `world.vars` before step resolution, append concrete resolved steps to `world.value_log`, attach `value_log` dump to `ScenarioFailure::fmt`, emit trace output when `CHIP_BDD_TRACE=1` or `--trace`
  - `crates/chip-bdd/src/bin/bdd_report.rs` (`226` LOC) — add `--trace` (and optional `--trace-json <path>`) flag + surface `value_log` in failure reports and outline counts in `--step-stats`
  - `crates/chip-bdd/src/steps/mod.rs` — register canonical `Given a variable ...` steps from `crate::vars`
  - `crates/chip-bdd/tests/honesty_guards.rs` (`452` LOC) — add the `8` new static checks (keeping file `< 1,500` LOC or splitting cleanly into `tests/honesty_guards/{mod,gherkin,driver_fanout}.rs` if needed)
  - `crates/chip-bdd/src/vars_tests.rs` *(new `#[cfg(test)]`)* — unit tests covering outline expansion, variable randomization, arithmetic evaluation, interpolation errors, value logging, failure dumps, and static undeclared-variable detection
  - `behavior/RULES.md` (`98` LOC) — consolidate into `7` crisp, orthogonal behavior testing rules
  - `PLANNING.md`, `AGENTS.md`, `specs/12-behavior-testing.md` — codify two permanent authoring hygiene rules: (1) refer to *"the behavior testing rules (`behavior/RULES.md`)"* or descriptive phrases rather than brittle rule numbers; (2) use self-explanatory descriptive names rather than opaque `"Phase X style ..."` shorthand in docs, specs, and code comments (optionally noting *"introduced in Phase X"* only when historical context adds value)
  - **Brittle Rule-Number Citation Cleanup (`~251` occurrences across `94` files verified at `db84c5ac`):** Mechanical comment/docstring/prose sweep replacing hardcoded numeric rule citations across `crates/chip-bdd/src/**`, `crates/chip-bdd/tests/**`, `AGENTS.md`, and `specs/12-behavior-testing.md` with descriptive references to *"the behavior testing rules (`behavior/RULES.md`)"* or specific guiding phrases (e.g., *"contract-stability rule"*, *"single-target scenario rule"*, *"negative-assertion unit test requirement"*, *"user-mechanism & `BddDriver` routing rule"*, *"CI honesty guards"*)
  - `scripts/update_progression.py` (`3,936` LOC) & `scripts/tests/` — add `Scenario Outline:` + `Examples:` row expansion to `extract_feature_steps` and scenario counters + Python unit tests proving exact Rust↔Python `--check-step-stats-parity`
- **New Dependencies:** None (`0` new external crates; `gherkin = "0.16"` is already in `[build-dependencies]`).
- **Invariants Preserved:**
  - All `505` existing Active scenarios remain untouched in `p48-m1` and pass `100%` across all 4 drivers (`1,610/1,610`).
  - Prohibition on unconstrained `str`/`f64` wildcards in `StepRegistry` templates remains strictly enforced (only explicit `$<name>` variables declared via `Given a variable ...` or typed closed-set `StepParam`/integer placeholders are permitted).
  - Every modified/new `.rs` file stays strictly `<= 2,500` LOC (`driver/mod.rs` untouched at `1,719` LOC).

---

## Detailed Design

### 1. Native `Scenario Outline:` + `Examples:` Expansion (`build.rs` + `update_progression.py`)

1. **`gherkin = "0.16"` AST Inspection (`crates/chip-bdd/build.rs`):**
   - `gherkin::Scenario` already exposes `sc.examples: Vec<gherkin::Examples>` where each `Examples` block carries `tags: Vec<String>`, `name: Option<String>`, and `table: Option<gherkin::Table>` (`table.rows[0]` = header cells, `table.rows[1..]` = data rows).
   - When `sc.examples.is_empty()`: emit a single `GeneratedScenario` exactly as today (zero change to existing `505` scenario IDs or `#[test]` names).
   - When `!sc.examples.is_empty()`:
     - Validate every `Examples:` table has a non-empty header row and `>= 1` data row; reject duplicate header names or unresolved `<placeholder>` tokens remaining in any step after substitution (fail build immediately with file path + line/outline name).
     - For each `Examples:` block and each 1-indexed data row (`row_idx`), merge `tags` (`feature.tags + rule.tags + sc.tags + examples.tags`, enforcing `@ignore`/`@disabled` mutual exclusion), substitute every `<col>` in `sc.name` and every `bg_steps` / `sc.steps` text, and emit an independent `GeneratedScenario` with:
       - `scenario_id`: `format!("{rel_path}::{} [Example #{global_row}: {}]", expanded_name, row_kv_summary)`
       - `scenario_name`: `format!("{} [Example #{global_row}: {}]", expanded_name, row_kv_summary)`
       - `outline_name`: `Some(sc.name.clone())` and `example_row`: `Some(global_row)` on `ScenarioSpec`
       - Unique deterministic Rust `#[test]` identifier via `disambiguate_name(...)`.
2. **Step-Stats & Progression Parity (`scripts/update_progression.py`):**
   - Update `extract_feature_steps(src)` and scenario counting helpers in `scripts/update_progression.py` to parse `Scenario Outline:` steps into a template buffer, then expand each `Examples:` table row (skipping header row, substituting `<col>`, multiplying `Background:` steps per row, and honoring per-`Examples:` `@ignore`/`@disabled` tags) identically to `build.rs`.
   - Add unit tests in `scripts/tests/` verifying multi-`Examples:` tables, tag inheritance on `Examples:`, and `Background:` multiplication match `bdd-report --step-stats --json` 1-for-1.

### 2. First-Class Randomized Scenario Variables (`crates/chip-bdd/src/vars.rs`)

1. **Data Model (`BddWorld.vars`):**
   - `pub enum VarValue { Float(f64), Int(i64) }` (implementing `Clone`, `Debug`, `Display` formatting floats cleanly without floating noise, e.g., `format_clean_f64`).
   - `pub struct ScenarioVars { values: BTreeMap<String, VarValue>, bounds: BTreeMap<String, String> }` — deterministic ordered map, cheaply `Clone`-able so optional `PrefixSnapshot` caching (`p48-m6`) preserves exact drawn values across cache hits!
2. **Canonical `Given` Step Grammar:**
   - `Given a variable "<name>" with an arbitrary value between <low> and <high>`
     - Parses `<name>` matching `^[a-z][a-z0-9_]*$`, finite `f64` bounds `low < high`, draws deterministic value via `world.rng.f64_range(&format!("var.{name}"), low, high)` (quantized to `0.01` mm or `0.1` step so manual GUI/CLI reproduction is human-friendly while still fuzzing across hundreds of values per range), rejects duplicate declaration (no silent shadowing), stores `VarValue::Float(v)`, and logs `dx = 74.25 [55..95]` in `world.value_log`.
   - `Given a variable "<name>" with an arbitrary integer between <low> and <high>`
     - Parses `i64` bounds `low <= high`, draws via `world.rng.i64_range(...)`, stores `VarValue::Int(v)`, and logs `rows = 3 [2..5]`.
3. **Interpolation & Safe Arithmetic Evaluator:**
   - Before step dispatch in `run_scenario_once_with_driver`:
     - Recognizes variable references `$<name>` and parenthesized safe arithmetic expressions `$(<expr>)` (supporting `+`, `-`, `*`, `/`, unary `-`, numeric literals, and `$<name>` references, with division-by-zero and non-finite checks returning `StepError::InvalidParameter`).
     - Rejects any undeclared `$<name>` at runtime with a clear `StepError::MissingState` (and statically at test time via `all_scenario_variables_declared`).
   - **No-Wildcard Template Compliance:**
     - Templates that accept scenario-variable-backed numeric quantities use dedicated typed placeholders `{val:VarNum}` / `{count:VarInt}` (or `{val:LengthMm}` / `{angle:AngleDeg}`) that match **only** concrete numeric literals produced by variable interpolation OR explicit behaviorally significant constants (`0`, `90`, `180`, `360`), while `template.rs` continues to reject unconstrained `str`/`string`/`text`/`f32`/`f64`/`float` wildcards.
     - Additionally, `StepRegistry::resolve` and `bdd-report --step-stats` normalize variable-substituted step invocations back to their canonical template so step reuse statistics remain accurate and deterministic across seeds.

### 3. Structured Execution Value Logging (`crates/chip-bdd/src/trace.rs`)

1. **`ExecutionValueLog` (`world.value_log`):**
   - Stores an ordered `Vec<ValueLogEntry>` with structured variants:
     - `CacheRestored { prefix_steps: usize, snapshot_key: String }` (ready for `p48-m6` so restored cached variables are always transparently visible)
     - `VarAssigned { name: String, value: String, range: String }` (e.g., `dx = 74.25 [55..95]`)
     - `StepResolved { step_idx: usize, kind: StepKind, raw_text: String, resolved_text: String }`
     - `Observed { step_idx: usize, label: String, value: String }` (recorded by `When`/`Then` steps for key outputs: measured distances, instance counts, bounds, G-code tokens, exit codes, diagnostics)
   - `BddWorld::record_observation(&mut self, label: impl Into<String>, value: impl Into<String>)` provides a 1-line API for every step implementation.
2. **Unconditional Failure Dump & Optional Live Trace:**
   - Extend `ScenarioFailure` in `crates/chip-bdd/src/lib.rs` with `pub value_log: String`.
   - `ScenarioFailure::fmt` unconditionally renders:
     - `Repro: CHIP_BDD_DRIVER=... CHIP_BDD_SEED=... (iteration ..., scenario_seed=...)`
     - `Scenario Variables & Execution Value Log:` (every assigned variable with range, every resolved step up to and including the failing step, and all recorded observations/measurements).
   - Add `--trace` and `--trace-json <path>` to `bdd-report` (and `CHIP_BDD_TRACE=1` env var in `lib.rs`) to stream/write the full per-scenario value log on passing runs as well.

### 4. Consolidated `7`-Rule `behavior/RULES.md`, Citation Cleanup, & `8` New Static Checks in `honesty_guards.rs`

1. **Consolidate `behavior/RULES.md` to `7` Crisp, Orthogonal Behavior Testing Rules (Zero Lost Requirements):**
   1. **Behaviorally Significant & Randomized Values:** Keep equivalence-class value discipline (no hardcoded arbitrary dimensions/counts/IDs), add first-class randomized `$<name>` scenario variables (`Given a variable "<name>" with an arbitrary value|integer between <low> and <high>`) with execution value logging for manual reproduction, and allow `Scenario Outline:` + `Examples:` for symmetric finite behavioral/fault matrices (removing duplicated `StepParam` regex prose so it lives once in the reusable step-library rule).
   2. **One Cohesive Behavior per Scenario:** Require monotonic `Given* -> When+ -> Then+` order, a single primary `When` target (or at most 2 tightly coupled causal steps like `generate -> post`), pre-target setup in `Given` (reusing `When`-as-`Given` steps), separated positive vs. single-fault negative scenarios, standalone Undo/Redo scenarios, implicit project initialization, and the soft `3–8` setup-line ceiling.
   3. **Complete Behavioral Coverage:** Cover every user-observable workflow, error outcome, and behavior-changing input combination (trimming the obsolete `"OPTIONAL for the initial 10-scenario sample"` parenthetical).
   4. **Reusable, Atomic Step Library:** Sole canonical home for `StepParam` `kebab-case` (`^[a-z0-9]+(-[a-z0-9]+)*$`) & no-wildcard enforcement, atomic variants (no workflow-macro enums), enum cohesion (`>= 2` variants; `<= 50%` single-use above `8` variants), no hidden `try_*` side-channel interceptors, explicit contrasting modifiers, format-neutral model phrasing, and deterministic negative-assertion unit tests for `Then` verifiers.
   5. **Stable Behavioral Contracts:** Unchanged — `.feature` files only change when intended user-observable behavior changes (or during explicit user-authorized specification remediation), controlled removal on planned version boundaries, and `@ignore`/`@disabled` lifecycle governance.
   6. **Human-Executable Scenarios Using Persona Vocabulary & User Mechanisms:** Merges persona vocabulary and user-available mechanisms around the unifying principle: *a scenario should be something a person in that persona can manually follow using ChipCutter's own controls and tools to perform the test and tell whether it passed or failed* (e.g., Measure tool, inspector readouts, G-code output, diagnostics). Retains mandatory `BddDriver` routing, honest `NotApplicableToDriver`, zero direct GUI internal state mutation, and controlled disk-fixture exceptions for malformed external files.
   7. **Truthful, Falsifiable Specs & Automated CI Guards:** Merges literal wording / no hidden work with automated CI enforcement — requires concrete, falsifiable `Then` outcomes (banning vague adverbs/catch-alls like `cleanly`, `accurately`, `properly`, `reliably`, `valid results`, `all pass`, bare `validation-error` / `with a clear error`), truthful action verbs and quantifiers, zero unmentioned side work or coverage-padding sweeps, backed by all `16` automated static checks in `crates/chip-bdd/tests/honesty_guards.rs`.
2. **Documentation/Code Hygiene Rules & Mechanical Sweep of Brittle Numeric Rule Citations (`~251` occurrences across `94` files):**
   - Update `PLANNING.md`, `AGENTS.md`, and `specs/12-behavior-testing.md` to permanently codify both hygiene rules:
     - Never cite hardcoded BDD rule numbers in code comments, docstrings, specs, or plans — refer to *"the behavior testing rules (`behavior/RULES.md`)"* or use a descriptive phrase guiding the reader to the relevant rule.
     - Use self-explanatory descriptive names rather than opaque `"Phase X style ..."` shorthand in docs, specs, and code comments (optionally mentioning *"introduced in Phase X"* only when historical context genuinely helps the reader).
   - Replace hardcoded numeric BDD rule citations across `crates/chip-bdd/src/**`, `crates/chip-bdd/tests/**`, `AGENTS.md`, and `specs/12-behavior-testing.md` with descriptive references.
   - Verify with `grep -rnE '\bRules?\s+[0-9]' crates/chip-bdd/ AGENTS.md specs/12-behavior-testing.md` returning `0` BDD rule-number citations (excluding unrelated CNC simulation safety rule names like `6-rule crash verification` if any exist).
3. **`8` New Static Checks in `crates/chip-bdd/tests/honesty_guards.rs` (bringing total `8 -> 16`):**
   1. `no_when_then_oscillation`: Walks `ALL_SCENARIOS`; fails on any backward phase transition (`Then -> When`, `Then -> Given`, `When -> Given`) or missing `When`/`Then`. Initial allowlist: exact 4 currently oscillating scenarios (`mcp_multi_agent_connections.feature:13,23`, `stock_modes_and_validation.feature:12,21`).
   2. `no_vague_then_phrasing`: Scans every `StepKind::Then` text against banned catch-alls (`\b(cleanly|accurately|properly|reliably)\b`, `\bvalid results\b`, `\ball pass\b`, `\bwith undo\b`, `\bundo-restores\b`, bare `validation-error`, bare `with an actionable error`, bare `with a clear error`). Gated by an explicit per-domain allowlist tagged with owner milestone (`p48-m2`..`p48-m5`).
   3. `no_positive_negative_bundling`: Flags `StepKind::Then` combining positive and negative claims (`"while rejecting"`, `"and rejects"`, `"unless forced while"`, `"while protecting"`, `"rejects invalid"` alongside positive claims). Per-domain allowlist.
   4. `no_side_effect_undo_bundling`: Flags scenarios where `"undo"`/`"redo"` appears in a `When`/`Then` step alongside non-undo assertions or multi-action `When` chains (outside dedicated Undo/Redo scenarios where `When` is solely Undo/Redo). Per-domain allowlist covering the `22` audited `SIDE_EFFECT_UNDO` cases.
   5. `when_complexity_ceiling`: Enforces `StepKind::When` count `<= 2` per scenario, word count `<= 22` words per `When` step, and comma count `<= 2` per `When` step. Per-domain allowlist.
   6. `driver_call_fanout_ceiling`: Static source scan over `crates/chip-bdd/src/driver/{cli,mcp,gui}/` and `src/steps/` counting `run_cli*` / `call_tool*` / `rpc_ok` / multi-action RPC invocations per `fn` body, capping new functions at `<= 5` calls (allowlisting legacy `remediation_r2`, `parity_surface`, `full_surface`, `remediation_r1`, `remediation_r3`, `remediation_r4` functions tagged with `p48-m4`/`p48-m5`).
   7. `all_scenario_variables_declared`: Static Gherkin check over `ALL_SCENARIOS` verifying every `$<name>` token referenced in any `Given`/`When`/`Then` step is declared by an earlier `Given a variable "<name>" ...` step in the same scenario, with zero duplicate declarations (`0` allowlist entries from Day 1!).
   8. **Legacy Ratchet Readiness (`frozen_macro_enum_variant_ceilings` & `try_interceptor_count_never_regresses`):** Document exact Phase 48 ratchet targets (`OpPassModifier: 112 -> <= 95`, `MAX_TOTAL_TRY_FNS: 49 -> <= 35`) in comments so each Wave 2 milestone lowers the ceiling in lockstep with retired macros/hooks.

---

## Verification Commands

- `cargo test --locked -p chip-bdd --lib` (including new `vars_tests.rs` covering outline expansion, `$var` randomization/arithmetic, `value_log` failure dump, and no-wildcard template rejection)
- `cargo test --locked -p chip-bdd --test honesty_guards` (`16/16` passing, exact initial allowlists verified with zero unused entries)
- Verify zero brittle BDD rule-number citations remain in `crates/chip-bdd/`, `AGENTS.md`, and `specs/12-behavior-testing.md`
- `cargo run --release --locked -p chip-bdd --bin bdd-report -- --step-stats --json`
- `python3 scripts/update_progression.py --check-step-stats-parity`
- `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
- `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` (`505` Active, `1,610/1,610` passing)
- `cargo clippy --locked -p chip-bdd --all-targets -- -D warnings`
- `cargo deny check` (`0` new external crates)
