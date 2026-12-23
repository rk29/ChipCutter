[Phase 51 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p51-m1 — Catalog Source Provenance (`scenario_line` & `#[track_caller]` Rust Step Locations)

**Wave:** 1 *(runs in parallel with `p51-m3` — 100% disjoint file ownership)*
**Branch / Worktree:** `phase-51-m1` / `../ChipCutter-wt-p51-m1`

---

## 1. Goal

Enrich `chip-bdd`'s compiled scenario catalog (`ALL_SCENARIOS`), `StepRegistry`, and `bdd-report --catalog-json` export (`schema_version = 2`) with exact, deterministic, cross-platform source provenance:
1. **`.feature` Scenario Line Number (`scenario_line: usize`):** Exact 1-based line number of each `Scenario:` keyword — or, for expanded `Scenario Outline:` rows, the exact 1-based line number of that scenario's `| ... |` data row inside its `Examples:` table.
2. **Rust Step Implementation Location (`source_file: Option<String>`, `source_line: Option<u32>`):** Exact repo-relative POSIX Rust source path (`crates/chip-bdd/src/...`) and 1-based registration call-site line number captured automatically via `#[track_caller]` + `std::panic::Location::caller()` with zero manual path annotations and zero new external dependencies.

---

## 2. Owned Files (Disjoint from `p51-m3`)

- `crates/chip-bdd/build.rs` *(437 LOC → ~485 LOC)*
- `crates/chip-bdd/src/registry.rs` *(1,153 LOC → ~1,220 LOC)*
- `crates/chip-bdd/src/catalog_export.rs` *(273 LOC → ~400 LOC)*
- Test files constructing `ScenarioSpec { ... }` literals (adding `scenario_line` field):
  - `crates/chip-bdd/src/prefix_cache_tests.rs`
  - `crates/chip-bdd/src/template_tests.rs`
  - `crates/chip-bdd/src/tests.rs`
  - `crates/chip-bdd/src/vars_tests.rs`
  - `crates/chip-bdd/src/context_tests.rs`

> **Do NOT touch** `crates/chip-bdd/src/lib.rs`, `crates/chip-bdd/src/prefix_cache.rs`, or `crates/chip-bdd/src/bin/bdd_report.rs` in `p51-m1` (`catalog_export` types and `export_scenario_catalog` are already re-exported in `lib.rs` and consumed by `bdd_report.rs`).

---

## 3. Detailed Design & Invariants

### 3.1 Exact `.feature` Scenario & `Examples:` Row Line Numbers (`crates/chip-bdd/build.rs`)
- In `gherkin = "0.16"` (verified in `Cargo.lock` as `0.16.0`):
  - `gherkin::Scenario` exposes `pub position: LineCol` (`line: usize`, 1-based line number of `Scenario:` / `Scenario Outline:`).
  - `gherkin::Table` exposes `pub position: LineCol` (1-based line number of the `| header |` row) and `pub rows: Vec<Vec<String>>` (without per-row `LineCol`).
- Read raw file text (`let raw_text = fs::read_to_string(path)?;`) once per `.feature` file (or split lines lazily when `!sc.examples.is_empty()`):
  - **Standard `Scenario:` (`sc.examples.is_empty()`):** Set `scenario_line = sc.position.line.max(1)`.
  - **`Scenario Outline:` (`!sc.examples.is_empty()`):** Implement a pure helper `resolve_examples_data_row_lines(file_lines: &[&str], header_line_1based: usize, data_row_count: usize) -> Vec<usize>`:
    - Starting from 0-based index `header_line_1based.saturating_sub(1)`, collect the 1-based line numbers of lines where `line.trim_start().starts_with('|')`.
    - Skip the 0th matching line (the `Examples:` header row); the next `data_row_count` matching lines are the exact 1-based line numbers of every data row, resilient even to intervening `# comment` or blank lines.
    - If for any degenerate case fewer than `data_row_count` lines match, fall back cleanly to `header_line_1based + local_row_idx` (or `sc.position.line.max(1)`).
- Emit `scenario_line: <usize>,` inside `GeneratedScenario` and `OUT_DIR/scenario_catalog.rs` for every `crate::ScenarioSpec`.

### 3.2 `#[track_caller]` Step Implementation Provenance (`crates/chip-bdd/src/registry.rs`)
- Add `pub scenario_line: usize` to `ScenarioSpec`.
- Add normalized provenance fields to `StepEntry` and `ResolvedStep<'a>`:
  - `source_file: &'static str` or `String` (normalized repo-relative POSIX path, e.g., `"crates/chip-bdd/src/steps/cam_2d/facing_and_pocket.rs"`)
  - `source_line: u32` (1-based line number from `Location::caller().line()`)
- Add `#[track_caller]` to **every** public and delegating registration entry point on `StepRegistry`:
  - `register`, `given`, `when`, `then`
  - `register_template`, `given_template`, `when_template`, `then_template`
  - `register_param_step`, `given_param`, `when_param`, `then_param`
  - `register_builtin_var_steps` *(called directly from `crates/chip-bdd/src/vars.rs::register`, so `Location::caller()` automatically resolves all 4 built-in variable steps to `crates/chip-bdd/src/vars.rs` right below `execute_var_decl`!)*
- Verify during implementation that no step module in `crates/chip-bdd/src/steps/` hides `reg.given`/`reg.when`/`reg.then`/`*_template`/`*_param` behind an unannotated local wrapper helper; if any local registration helper exists, mark it `#[track_caller]` as well so links always jump to the exact step binding site rather than a generic helper.
- Implement deterministic cross-platform path normalization (`pub fn normalize_step_source_file(raw: &str) -> String`):
  1. Convert `\` to `/`.
  2. Trim leading `./`.
  3. If the string contains `/crates/chip-bdd/`, slice from `crates/chip-bdd/` onward; otherwise if it starts with `crates/chip-bdd/`, keep as-is.
  4. Strip any drive prefix / worktree prefix so Linux, macOS, Windows, and sibling `git worktree` paths (`../ChipCutter-wt-p51-m1/crates/chip-bdd/...`) produce identical `"crates/chip-bdd/src/..."` strings.
- Expose `pub source_file: &'a str` and `pub source_line: u32` on `ResolvedStep<'a>`.

### 3.3 Catalog JSON Export Upgrade (`crates/chip-bdd/src/catalog_export.rs`)
- Bump `pub const CATALOG_EXPORT_SCHEMA_VERSION: u32 = 2;`.
- Extend `CatalogScenarioRecord`:
  - `pub scenario_line: usize` — 1-based line in `file_path` (`Scenario:` or `Examples:` data row).
- Extend `CatalogStepRecord`:
  - `pub source_file: Option<String>` — repo-relative POSIX path (`crates/chip-bdd/src/...`) for bound steps; `None` (`null` in JSON) for unbound `@ignore`/`@disabled` steps.
  - `pub source_line: Option<u32>` — 1-based line number for bound steps; `None` (`null` in JSON) for unbound steps.
- Preserve strict byte-for-byte determinism in `export_scenario_catalog(ALL_SCENARIOS, &registry)`.

---

## 4. Verification & Unit Tests

Add / update deterministic unit tests in `crates/chip-bdd/src/catalog_export.rs` (and `registry.rs` if needed):
1. **Live `.feature` Line Integrity Test:** Iterate over all `1,368` scenarios in `export_scenario_catalog(ALL_SCENARIOS, &build_default_registry())`, read each referenced `behavior/**/*.feature` file from disk, and assert:
   - `1 <= sc.scenario_line <= file_lines.len()`.
   - For non-outline scenarios (`sc.outline_name.is_none()`), line `scenario_line` trims to start with `Scenario:`.
   - For outline-expanded scenarios (`sc.outline_name.is_some()`), line `scenario_line` trims to start with `|` (an actual `Examples:` data row, not the header or a blank line).
2. **Live Rust Step Source Integrity Test:** For every Active scenario step in the live catalog, assert:
   - `source_file` is `Some(path)` starting with `"crates/chip-bdd/src/"`, containing zero backslashes or `..` segments, and pointing to an existing `.rs` file on disk.
   - `source_line` is `Some(line)` with `1 <= line <= file_lines.len()`.
   - The target line (or immediately surrounding call expression) contains a `reg.` registration call (`given`, `when`, `then`, `register_builtin_var_steps`, etc.) — proving `#[track_caller]` never stopped inside `registry.rs`!
3. **Unbound `@ignore` Fallback Test:** Update `catalog_export_falls_back_to_exact_text_for_unbound_ignored_steps` to verify `scenario_line` is preserved and unbound steps serialize `source_file: None`, `source_line: None`.
4. **Cross-Platform Path Normalizer Unit Test:** Test Unix relative (`crates/chip-bdd/src/steps/foo.rs`), Windows backslash (`crates\chip-bdd\src\steps\foo.rs`), worktree absolute (`/tmp/ChipCutter-wt-p51-m1/crates/chip-bdd/src/vars.rs`), and Windows absolute (`C:\repo\crates\chip-bdd\src\steps\bar.rs`).
5. **Byte-for-Byte Determinism Test:** `catalog_export_is_byte_for_byte_deterministic` continues passing on `schema_version = 2`.

### Commands to Run Before Landing `p51-m1`
```bash
cargo fmt --all -- --check
cargo clippy --locked -p chip-bdd --all-targets -- -D warnings
cargo test --locked -p chip-bdd --lib
cargo test --locked -p chip-bdd --test honesty_guards
cargo test --locked -p chip-bdd --test behavior_scenarios -- all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
cargo run --locked -p chip-bdd --bin bdd-report -- --catalog-json | python3 -c "import json,sys; d=json.load(sys.stdin); assert d['schema_version']==2 and len(d['scenarios'])==1368; print('OK:', d['scenarios'][0]['scenario_line'], d['scenarios'][0]['steps'][0]['source_file'], d['scenarios'][0]['steps'][0]['source_line'])"
```

---

## 5. Exit Criteria

- [ ] `ScenarioSpec::scenario_line` is populated accurately for all `1,368` scenarios (standard `Scenario:` lines and exact `Examples:` data rows).
- [ ] Every `StepRegistry` registration entry point (including `register_builtin_var_steps`) carries `#[track_caller]` and normalizes paths to POSIX `crates/chip-bdd/src/...`.
- [ ] `bdd-report --catalog-json` emits `schema_version = 2` with `scenario_line`, `source_file`, and `source_line`, verified by live disk-backed Rust unit tests and byte-for-byte determinism tests.
- [ ] Zero files touched outside `p51-m1`'s ownership list; all `.rs` files remain `<= 2,500` LOC; zero `clippy` warnings; `17/17` `honesty_guards` passing.
