# Milestone p39-m1 Implementation Plan — Typed Parameterized Step Template Engine, Static Ambiguity Audits, & `bdd-report --step-stats`

## Goal

Build ChipCutter's zero-dependency, pure-Rust **typed parameterized BDD step template engine** inside `crates/chip-bdd` (`template.rs` + `registry.rs`), supporting strictly typed integer counts (`usize`, `u32`, `i32`), closed-set registered domain enums (`StepParam`), and lightweight inline optional plural `(s)` suffixes while mechanically excluding unconstrained `str`/`f64` wildcards (Rule 1). Add static template validation, literal-vs-template and template-vs-template ambiguity detection, unused binding and unused enum variant audits, `StepRegistry::step_reuse_stats`, and `bdd-report --step-stats [--json]` with full unit-test coverage and **zero edits to any `.feature` files**.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-39-m1` / `../ChipCutter-wt-p39-m1`
- **Crates & Files:**
  - `crates/chip-bdd/src/template.rs` *(NEW)* — pure-Rust template parser, compiled token/segment matcher, optional plural `(s)` suffix matcher, `StepParam` trait, `ParamTypeSpec`, `StepArgs` typed extractor, `StepTemplateError`, and static conflict/ambiguity witness checker
  - `crates/chip-bdd/src/registry.rs` — integrate `CompiledTemplate` entries alongside exact-literal entries, register closed-set `StepParam` types (`register_param::<E>()`), add `given_template` / `when_template` / `then_template` and ergonomic single-param typed registration helpers (`given_param` / `when_param` / `then_param`), add `validate_templates()`, `unused_enum_variants()`, and `step_reuse_stats()`
  - `crates/chip-bdd/src/lib.rs` — wire `mod template`, expose `StepParam`, `StepArgs`, `StepReuseStats`, `StepUsageEntry`, and update `run_scenario_once_with_driver` to invoke resolved literal or parameterized handlers cleanly
  - `crates/chip-bdd/src/bin/bdd_report.rs` — add `--step-stats` and `--json` flags printing instant catalog reuse statistics (exact + template-aware counts, reuse %, ratio, top reused templates, single-use steps, and audit health) without requiring full scenario execution
  - `crates/chip-bdd/tests/behavior_scenarios.rs` — extend `all_discovered_feature_steps_are_bound` to assert `registry.validate_templates()`, `registry.unused_bindings(ALL_SCENARIOS)`, and `registry.unused_enum_variants(ALL_SCENARIOS)` cleanly
  - `crates/chip-bdd/src/tests.rs` — comprehensive unit tests covering template syntax, `(s)` plural matching, typed integer & `StepParam` parsing, Rule 1 `str`/`f64` rejection, static literal-vs-template and template-vs-template ambiguity detection, `unused_bindings`, `unused_enum_variants`, and `step_reuse_stats`
- **New Dependencies:** None (strictly pure Rust using `std` + existing workspace crates `serde` / `serde_json` / `thiserror`).
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library code outside `#[cfg(test)]`.
  - 100% backward compatibility with all existing exact-literal `reg.given`/`reg.when`/`reg.then`/`reg.register` calls (`646` existing bindings continue resolving identically).
  - Zero edits to any `.feature` files (existing `198` Active scenarios and the `3` new `@ignore` scenarios in `behavior/gui/mcp_multi_agent_connections.feature` remain untouched).
  - `Scenario Outline:` remains out of scope (Rule 1 prefers equivalence classes + `GenCtx`).

---

## Proposed Changes

### 1. Pure-Rust Parameterized Template Grammar & Matcher (`crates/chip-bdd/src/template.rs`)
- **Template Syntax:**
  - Plain literal text segments matched literally (after trimming outer whitespace and normalizing internal ASCII whitespace runs consistently with `StepRegistry`).
  - Typed placeholders `{name:type}`:
    - `name`: ASCII lowercase identifier matching `[a-z][a-z0-9_]*`, unique within a single template.
    - `type`: either a built-in integer type (`usize`, `u32`, `i32`) or the `TYPE_NAME` of a closed-set `StepParam` enum registered on `StepRegistry`.
    - **Mechanical Rule 1 Rejection:** Placeholder types `str`, `string`, `text`, `f32`, `f64`, `float`, or any unregistered type name fail immediately with `StepTemplateError::DisallowedParamType` / `StepTemplateError::UnknownParamType`.
    - Adjacent unseparated placeholders (e.g., `{a:usize}{b:usize}`) are rejected at parse time to prevent ambiguous tokenization.
  - **Lightweight Optional Plural Suffix `(s)`:**
    - Any alphabetic word stem immediately followed by `(s)` (e.g., `connection(s)`, `agent(s)`, `tool(s)`, `pass(es)` is intentionally NOT needed—keep the grammar crisp and unambiguous with `(s)` matching either `<stem>` or `<stem>s` at word boundary).
    - Malformed `(s)` placements (not preceded by an ASCII letter, e.g., leading `(s)` or `123(s)`) are rejected with `StepTemplateError::InvalidPluralSuffix`.
- **Closed-Set `StepParam` Trait & Typed Extraction:**
  ```rust
  pub trait StepParam: Sized + Copy + 'static {
      const TYPE_NAME: &'static str;
      const VARIANTS: &'static [&'static str];
      fn parse(token: &str) -> Option<Self>;
  }
  ```
  - Every `StepParam` registered via `reg.register_param::<E>()` records a `ParamTypeSpec { type_name: E::TYPE_NAME, variants: E::VARIANTS }` and validates immediately that:
    1. `VARIANTS` is non-empty, contains no empty/untrimmed strings, and has no duplicates.
    2. Every entry in `VARIANTS` parses successfully via `E::parse(v).is_some()`.
    3. No two distinct types register conflicting `TYPE_NAME`s with differing variant tables.
  - Multi-word closed-set enum variants (e.g., `"fixture collision"`, `"volumetric 3D"`, `"authenticated network"`) match greedily/exactly against the template's anchoring literal suffix or end-of-step, with zero regex backtracking explosions.
  - `StepArgs` holds parsed parameter values keyed by placeholder name, offering zero-panic typed accessors (`args.usize("count")`, `args.u32("...")`, `args.i32("...")`, `args.param::<E>("mode") -> Result<E, StepError>`).

### 2. Static Validation & Ambiguity Detection (`crates/chip-bdd/src/template.rs` & `registry.rs`)
- **`StepRegistry::validate_templates(&self) -> Result<(), Vec<String>>`:**
  1. **Syntax & Type Completeness:** Every registered template parses cleanly, references only built-in integer types or registered `StepParam` types, and contains no disallowed `str`/`f64` wildcards.
  2. **Literal-vs-Template Conflict Detection:** For every literal entry `(kind, canonical | alias)` and every template entry of the same `kind`, test whether the template matches the literal text. Any match is reported as a static conflict error naming both canonical strings.
  3. **Template-vs-Template Ambiguity Detection:** For every unordered pair `(T1, T2)` of templates with the same `kind`:
     - Construct deterministic witness strings from `T1` (enumerating closed-set `StepParam` variants, both singular/plural `(s)` forms, and canonical integer witnesses `["0", "1", "2"]` + `"-1"` for `i32`, capped with safe combinatorial budgeting + prefix-pruned intersection) and check whether `T2` matches any witness (and vice versa `T2` → `T1`).
     - Report any overlapping witness string as a static ambiguity error naming both templates and the concrete colliding step string.
- **Runtime Ambiguity Preservation:** `StepRegistry::resolve` evaluates all entries of `kind` and returns `StepError::AmbiguousBinding` if `> 1` entry (literal or template) matches a concrete Gherkin step.

### 3. Unused Bindings, Unused Enum Variants, & Reuse Statistics (`registry.rs` & `bdd_report.rs`)
- **`StepRegistry::unused_bindings(&self, scenarios: &[ScenarioSpec]) -> Vec<String>`:**
  - Updated seamlessly so both exact-literal entries and parameterized template entries are checked against all steps in `scenarios`.
- **`StepRegistry::unused_enum_variants(&self, scenarios: &[ScenarioSpec]) -> Vec<String>`:**
  - Tracks which closed-set `StepParam` variants across registered `ParamTypeSpec`s were actually matched by at least one step across `scenarios`.
  - Reports any registered `StepParam` variant (`<TYPE_NAME>::"<variant>"`) with `0` matched invocations across the entire catalog, preventing speculative dead enum variants while allowing a shared `StepParam` enum to be used naturally across `Given`/`When`/`Then` templates.
- **`StepRegistry::step_reuse_stats(&self, scenarios: &[ScenarioSpec]) -> StepReuseStats`:**
  - Computes both **exact-string metrics** (`exact_unique_steps`, `exact_reused_steps`, `exact_reuse_pct`, `exact_reuse_ratio`) and **template-aware metrics** (`template_unique_steps`, `template_reused_steps`, `template_reuse_pct`, `template_reuse_ratio`, `parameterized_template_count`, `parameterized_invocations`), plus deterministic `top_reused`, `single_use_steps`, `unused_bindings`, and `unused_enum_variants`.
  - Includes `#[derive(Serialize)]` for crisp machine-readable JSON output.
- **`bdd-report --step-stats [--json]` (`crates/chip-bdd/src/bin/bdd_report.rs`):**
  - When `--step-stats` is passed, builds `build_default_registry()`, runs `validate_templates()` and `step_reuse_stats(ALL_SCENARIOS)`, prints either a concise terminal summary table (human-readable) or deterministic JSON (`--json`), and exits `0` (or non-zero if `validate_templates()` fails). Does not execute scenario bodies when `--step-stats` is requested.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p39-m1`; zero `.feature` files modified:**
  - The 3 incoming `@ignore` scenarios in `behavior/gui/mcp_multi_agent_connections.feature` remain `@ignore` for `p39-m2`.
  - All `198` existing Active scenarios remain Active and 100% green across `InProcess`, `CLI`, and `GUI`.

---

## Verification Plan

1. **Template Engine, Ambiguity, & Audit Unit Tests (`chip-bdd`):**
   - `cargo test --locked -p chip-bdd --lib` (verify new template parser, `(s)` plural matcher, `usize`/`u32`/`i32` & `StepParam` extraction, `str`/`f64` rejection, literal-vs-template conflict, template-vs-template ambiguity, `unused_bindings`, `unused_enum_variants`, and `step_reuse_stats` unit tests)
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
2. **`bdd-report --step-stats` Smoke & JSON Verification:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json` (confirm `exact_unique_steps == 646`, `template_unique_steps == 646`, `exact_reuse_pct ≈ 12.54%` on baseline before `p39-m2`)
3. **Baseline 3-Driver Parity Regression Check:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
