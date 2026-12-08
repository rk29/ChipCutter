# Milestone p39-m3 Implementation Plan — Template-Aware Reuse Accounting, BDD Behavioral Coverage Dashboard, & Rust↔Python Parity Gate

## Goal

Upgrade `scripts/update_progression.py` and `docs/progression.html` so:
1. BDD step reuse accounting (`bdd_step_invocations`, `bdd_unique_steps`, `bdd_reused_steps`, `bdd_step_reuse_pct`, `bdd_reuse_ratio`) recognizes ChipCutter's typed parameterized step templates (`{name:type}` and optional plural `(s)` suffixes) accurately across git history without distorting any pre-Phase-39 commit data.
2. An automated **Rust↔Python parity gate** (`--check-step-stats-parity`) asserts exact numerical and canonical-map agreement between `scripts/update_progression.py` and `bdd-report --step-stats --json` at `HEAD`.
3. Per-commit **BDD Behavioral Coverage** (`bdd_features`, `bdd_scenarios`, `bdd_active_scenarios`, `bdd_ignored_scenarios`, `bdd_disabled_scenarios`, `bdd_scenarios_per_feature`, `bdd_steps_per_scenario`, `bdd_scenarios_per_kloc`, and functional area breakdown `bdd_coverage_by_area`) is extracted across git history and visualized on `docs/progression.html` alongside the existing BDD Step Reuse and Unified Engineering Timeline panels.

> [!TIP]
> **Parallel Execution Window:** Because `p39-m3` owns only `scripts/update_progression.py` (and a lightweight Python unit/parity test script) and depends strictly on `p39-m1`'s template grammar and `bdd-report --step-stats --json` contract, `p39-m3` can execute **in parallel with `p39-m2`** in a separate `git worktree` once `p39-m1` lands on the phase branch.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-39-m3` / `../ChipCutter-wt-p39-m3`
- **Files:**
  - `scripts/update_progression.py` — add per-commit extraction of parameterized templates and closed-set `StepParam` `VARIANTS` from `crates/chip-bdd/src/**/*.rs` git blobs, compile template matchers mirroring `crates/chip-bdd/src/template.rs` (`usize`, `u32`, `i32`, closed-set enums, optional `(s)` suffix), collapse matched step invocations onto their canonical `(StepKind, template)` key when templates are present, retain exact-string accounting on commits prior to parameterized templates, extend per-commit `.feature` extraction with behavioral coverage & functional area metrics (`bdd_features`, `bdd_scenarios`, `bdd_active_scenarios`, `bdd_ignored_scenarios`, `bdd_disabled_scenarios`, `bdd_scenarios_per_feature`, `bdd_steps_per_scenario`, `bdd_scenarios_per_kloc`, `bdd_coverage_by_area`), and add `--check-step-stats-parity` (plus optional `--bdd-stats-json <path>`) CLI flags
  - `docs/progression.html` — add the two-column **BDD Behavioral Coverage Trajectory** & **BDD Coverage by Functional Area** section (with `BDD Era` / `Sync Window` scope toggle, synced zoom/hover/release markers, interactive legend for Active Scenarios, Pending `@ignore`, Feature Files, and Scenarios / kLOC overlay, 5-box KPI parity strip, and area horizontal-bar breakdown table), add `BDD Feature Files` & `BDD Scenarios / kLOC` hero traces, render `[T]` template badges on parameterized steps, and update the Methodology footer
  - `scripts/tests/test_progression_templates.py` *(NEW)* — standalone Python `unittest` suite exercising `StepParam` & template extraction, `(s)` pluralization, multi-word closed-set enum matching, integer range bounds, historical zero-template fallback, BDD feature/scenario/tag/area/kLOC extraction, and live `bdd-report --step-stats --json` parity
  - `plans/p039-parameterized-bdd-templates/003-progression-template-accounting.md` — document the template accounting, behavioral coverage telemetry, and dashboard additions
- **New Dependencies:** None (Python standard library only).
- **Invariants Preserved:**
  - **Zero Historical Drift:** Every commit before `p39-m1` (which has zero parameterized templates in `crates/chip-bdd/src/`) produces **identical** `bdd_unique_steps`, `bdd_reused_steps`, `bdd_step_reuse_pct`, and `bdd_reuse_ratio` values to the existing exact-string calculation.
  - **Exact Rust↔Python Parity at `HEAD`:** `update_progression.py --check-step-stats-parity` compares `bdd_step_invocations`, `bdd_unique_steps`, `bdd_reused_steps`, `bdd_step_reuse_pct`, `bdd_reuse_ratio`, and the canonical per-template invocation histogram against `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json` and exits non-zero on any mismatch.
  - **No Working-Tree Mutations in Dry-Run/Parity Mode:** `--check-step-stats-parity` and `--print-summary` never modify `docs/progression.html`, `docs/progression-analysis.md`, or `docs/token-usage.json`.
  - Zero edits to any `.feature` files or Rust crate files.

---

## Proposed Changes

### 1. Per-Commit Template & `StepParam` Extraction (`scripts/update_progression.py`)
- Because `scripts/update_progression.py` evaluates every first-parent commit directly from git blobs (`git ls-tree` + `git cat-file --batch`) without invoking `cargo`, add pure-Python extractors cached by blob SHA (`rs_templates_cache` and `rs_params_cache`):
  - **Closed-set `StepParam` extractor:** Scan `crates/chip-bdd/src/**/*.rs` blobs containing `impl StepParam for` to extract `const TYPE_NAME: &'static str = "..."` and `const VARIANTS: &'static [&'static str] = &[...]` (handling multi-line arrays, trailing commas, and Rust string escapes cleanly).
  - **Parameterized template registration extractor:** Scan `crates/chip-bdd/src/**/*.rs` blobs for `given_template` / `when_template` / `then_template` / `given_param` / `when_param` / `then_param` / `register_template` calls to extract `(StepKind, canonical_template_str)` tuples.
- Cache per-blob extraction results identically to `rs_cache` and `feat_steps_cache` so full-history runtime remains `< 2 s`.

### 2. Template Matcher Mirroring `crates/chip-bdd/src/template.rs`
- Implement a clean pure-Python compiler translating each `(StepKind, template_str)` + `param_types: dict[str, list[str]]` into a deterministic anchored regex:
  - Literal spans: `re.escape(...)` with internal whitespace normalized to single spaces.
  - Optional plural suffix `<stem>(s)`: `re.escape(stem) + r"s?"` (strictly preserving word boundaries).
  - `{name:usize}` / `{name:u32}`: `[0-9]+` (with range validation `<= 2^32 - 1` for `u32`).
  - `{name:i32}`: `-?[0-9]+` (with range validation `[-2^31, 2^31 - 1]`).
  - `{name:EnumType}`: sorted-longest-first alternation of `re.escape(v)` for `v` in `param_types[EnumType]`.
- For each commit's aggregated `step_counts: Counter[(StepKind, text)]`:
  - If the commit defines zero parameterized templates, keep `step_counts` unchanged (guaranteeing bit-for-bit preservation of all historical commits Phases 1–38).
  - Otherwise, map each `(kind, text)` that matches a registered `(kind, template)` onto `(kind, template)` (summing invocation counts into the canonical template key) while leaving unmatched exact-literal steps keyed by `(kind, text)`.
  - Compute `bdd_unique_steps`, `bdd_reused_steps`, `bdd_step_reuse_pct`, and `bdd_reuse_ratio` directly from the canonicalized `Counter`, and record `bdd_exact_unique_steps` and `bdd_parameterized_templates` in `head_details` for transparent summary reporting in `--print-summary`.

### 3. Automated Rust↔Python Parity Gate (`--check-step-stats-parity`)
- Add `--check-step-stats-parity` (and optional `--bdd-stats-json <path>` to read pre-captured JSON in CI without recompiling) to `scripts/update_progression.py`:
  1. Collects current working-tree (or `HEAD`) `.feature` steps and `crates/chip-bdd/src/**/*.rs` template/param registrations using the exact same Python functions used in `build_progression_data`.
  2. Invokes `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json` (unless `--bdd-stats-json` is supplied).
  3. Asserts exact equality on:
     - `total_invocations`
     - `exact_unique_steps` / `exact_reused_steps`
     - `template_unique_steps` / `template_reused_steps`
     - `parameterized_template_count` / `parameterized_invocations`
     - Full canonical `(kind, canonical) -> count` map (printing a crisp diff of any discrepant template or step on failure).

### 4. BDD Behavioral Coverage Telemetry & Dashboard Panels (`scripts/update_progression.py` + `docs/progression.html`)
- Extend per-commit `.feature` extraction (SHA-cached) with:
  - `bdd_features`, `bdd_scenarios` (total), `bdd_active_scenarios`, `bdd_ignored_scenarios`, `bdd_disabled_scenarios`
  - `bdd_scenarios_per_feature`, `bdd_steps_per_scenario`, `bdd_scenarios_per_kloc` (active scenarios per 1,000 non-test shipped Rust SLOC)
  - `bdd_coverage_by_area` at `HEAD` (sorted descending by total scenarios across `cam`, `setups`, `gui`, `cad`, `simulation`, `post`, `sketches`, `project`, `automation`) plus compact per-commit `ba` counts aligned with `bdd_areas`
- Render a cohesive two-column section in `docs/progression.html` beside **BDD Step Reuse**:
  - **BDD Behavioral Coverage Trajectory** (`BDD Era` / `Sync Window` scope toggle, synced timeline zoom/crosshair/release markers, Active Scenarios solid emerald area, Pending `@ignore` dashed amber line, Feature Files cyan right-axis line, and toggleable Scenarios / kLOC violet density overlay).
  - **BDD Coverage by Functional Area** (5-box KPI parity strip + horizontal share-bar & depth breakdown table across all areas).
- Update the Methodology footer to document both template-aware step reuse accounting and BDD behavioral coverage telemetry.

### 5. Standalone Python Unit Tests (`scripts/tests/test_progression_templates.py`)
- Test:
  - Parsing multi-line `impl StepParam for ...` blocks and all template registration calls (`given_template`, `when_template`, `then_template`, `register_template`, `given_param`, `when_param`, `then_param`, `register_param_step`) from Rust source snippets while ignoring comments, strings, and `#[cfg(test)]` blocks.
  - Singular and plural `(s)` matching (`0 active connections`, `1 active connection`, `2 active connections`) and word-boundary rejection.
  - Integer range boundaries (`u32`, `i32`, `usize`) and rejection of non-numeric or floating-point values.
  - Multi-word closed-set enum variants (`"authenticated network"`, `"volumetric 3D"`, `"fixture collision"`).
  - Exact historical fallback when no templates are registered.
  - BDD feature/scenario/tag/Background/area extraction (`Active` vs `@ignore` vs `@disabled`, `scenarios_per_kloc`, per-area breakdown) and live `--check-step-stats-parity`.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p39-m3`; zero `.feature` files modified.**

---

## Verification Plan

1. **Python Template Unit Tests:**
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
2. **Rust↔Python Parity Gate:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
3. **Full-History Dry-Run & Historical Invariance Check:**
   - `python3 scripts/update_progression.py --print-summary` (verify Phase 38 tagged `v0.38.0` retains exact `81/646 (12.5%, 1.56x)` values unchanged and HEAD reflects live template-aware stats cleanly)
4. **Workspace Hygiene Check:**
   - `git status` confirms `docs/progression.html`, `docs/progression-analysis.md`, and `docs/token-usage.json` remain untouched during parity/dry-run verification.
