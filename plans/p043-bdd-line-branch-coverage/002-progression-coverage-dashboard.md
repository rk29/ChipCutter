# Milestone p43-m2 Implementation Plan — Progression Telemetry & Interactive Coverage Dashboard (`docs/progression.html`)

## Goal

Integrate ChipCutter's behavior-test-only line and branch coverage ledger (`docs/bdd-coverage.json`) into `scripts/update_progression.py` and `docs/progression.html` so the static engineering progression dashboard natively visualizes per-backend (`In-Process`, `CLI`, `GUI`) vs. deduplicated `Combined` line and branch coverage, unique-vs.-shared backend overlap proofs, release-over-release coverage trends, and a sortable 20-crate breakdown table—using zero external JavaScript/CSS dependencies and backed by an offline `--check-coverage-ledger` parity & invariant gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-43-m2` / `../ChipCutter-wt-p43-m2`
- **Files:**
  - `scripts/update_progression.py` — add `--coverage-ledger <path>` (default `docs/bdd-coverage.json`) and `--check-coverage-ledger` CLI flags, load and validate the coverage ledger using `scripts/bdd_coverage.py`'s `validate_coverage_ledger` invariant checker, embed `DATA["bdd_code_coverage"]` cleanly (with graceful `null` fallback if the ledger file does not exist yet on an older ref), surface coverage totals in `--print-summary`, and extend `fmt_ms_id` with Phase 43 mapping (`172 <= m <= 175` -> `p43-m1`..`p43-m4`)
  - `docs/progression.html` — add the zero-dependency **BDD Code Coverage (Line & Branch)** dashboard section (KPI cards, `Core Production (18)` / `All Libraries (20)` scope toggle, vanilla HTML5 Canvas 2D chart with 3 view modes, sortable 20-crate breakdown table with inline CSS percentage bars, and concise methodology footer), hide/show gracefully if `DATA.bdd_code_coverage` is `null`, and synchronize inline `fmtMs` with `172..175` -> `p43-m1..p43-m4`
  - `scripts/tests/test_progression_templates.py` — add Python `unittest` cases covering `DATA.bdd_code_coverage` loading/embedding, `--check-coverage-ledger` pass & negative rejection (double-counted combined totals, broken overlap sum, invalid schema version), graceful absent-ledger handling, zero working-tree mutation during `--check-coverage-ledger`, and `fmt_ms_id` Phase 43 mappings
- **New Dependencies:** None (Python standard library + vanilla HTML5 Canvas 2D and existing CSS custom properties in `docs/progression.html` only).
- **Invariants Preserved:**
  - **Offline & Fresh-Clone Safe:** `scripts/update_progression.py --check-coverage-ledger` and `--update-html` never invoke Cargo or LLVM; they read and mathematically verify `docs/bdd-coverage.json` in `< 100 ms`.
  - **Zero Working-Tree Mutation in Check/Summary Modes:** `--check-coverage-ledger`, `--check-step-stats-parity`, and `--print-summary` never modify `docs/progression.html`, `docs/token-usage.json`, or `docs/bdd-coverage.json`.
  - **Zero Historical Drift:** All existing commit timelines, SLOC, complexity, BDD step reuse, and behavioral coverage series remain bit-for-bit identical.
  - **Zero Rust or `.feature` Edits:** Only `scripts/update_progression.py`, `docs/progression.html`, and `scripts/tests/test_progression_templates.py` are modified in `p43-m2`.

---

## Proposed Changes

### 1. Coverage Ledger Integration & Offline Gate (`scripts/update_progression.py`)
- Add CLI flags:
  - `--coverage-ledger <path>` (default `<repo>/docs/bdd-coverage.json`)
  - `--check-coverage-ledger` (loads `--coverage-ledger`, validates `schema_version == 1`, required keys, `core_18` / `all_20` crate sets, bounds `max(drivers) <= combined <= sum(drivers)`, overlap partition sums `only_in_process + only_cli + only_gui + shared_2 + shared_all_3 == combined.covered`, and `verification` flags; prints a concise pass/fail summary and exits `0` on valid ledger or non-zero with exact violation diagnostics on any mismatch).
- In `build_progression_data`:
  - If `--coverage-ledger` exists, parse and validate it via `validate_coverage_ledger` (failing fast if malformed) and attach the structured payload as `data["bdd_code_coverage"]`.
  - If `--coverage-ledger` does not exist (e.g., running on a historical branch before `p43-m3`), set `data["bdd_code_coverage"] = None` cleanly rather than crashing.
- In `--print-summary`:
  - When `bdd_code_coverage` is present, print a compact 2-line summary showing `Core (18)` and `All (20)` Combined Line % & Branch % alongside per-backend `In-Process` / `CLI` / `GUI` percentages.
- Update `fmt_ms_id(m: int)`:
  - Add `if 172 <= m <= 175: return f"p43-m{m - 171}"` (and keep `fmtMs` in `docs/progression.html` in exact lockstep).

### 2. Interactive BDD Code Coverage Dashboard Section (`docs/progression.html`)
- Place a dedicated **BDD Code Coverage (Line & Branch)** card immediately after the existing **BDD Behavioral Coverage** section so behavioral scenario coverage (`240` scenarios / `83` features) and empirical code coverage (line & branch %) tell a cohesive story:
  - **Header & Scope Toggle:**
    - Title: `BDD Code Coverage (Line & Branch)` with subtitle noting `Behavior-test-only (bdd-report, cfg(test)=false) — deduplicated LLVM merge`.
    - Segmented toggle: **`Core Production (18)`** (default) vs. **`All Libraries (20)`** — switching instantaneously updates the KPI cards, Canvas 2D chart, and crate-table highlighting without re-fetching anything.
  - **Headline KPI Strip (5 cards matching existing `.kpi` theme):**
    1. **Combined Line Coverage** (`XX.X%`, `covered / total` lines, badge `Deduplicated Union`)
    2. **Combined Branch Coverage** (`XX.X%`, `covered / total` branch arms, badge `Zero Double-Count`)
    3. **In-Process Backend** (`Line %` / `Branch %`, pill `+N unique lines`)
    4. **CLI Backend** (`Line %` / `Branch %`, pill `+N unique lines`)
    5. **GUI Backend** (`Line %` / `Branch %`, pill `+N unique lines`)
  - **Vanilla HTML5 Canvas 2D Chart with 3-Mode View Switcher (`devicePixelRatio`-aware, interactive hover tooltip):**
    1. **Backend vs. Deduplicated Combined (default):** Grouped vertical bars for `In-Process`, `CLI`, `GUI`, and `Combined (Deduplicated)` showing both **Line %** (emerald) and **Branch %** (cyan/sky) side by side with exact percentage labels and hover tooltips reporting raw `covered / total` counts.
    2. **Unique vs. Shared Coverage Overlap:** Two horizontal 100%-stacked breakdown bars (one for **Covered Lines**, one for **Covered Branches**) partitioned cleanly into `Only In-Process`, `Only CLI`, `Only GUI`, `Shared (2 Backends)`, and `Shared (All 3 Backends)` — visually and numerically proving how the deduplicated union is composed with zero double-counting.
    3. **Release History Trend:** Multi-series line chart over `bdd_code_coverage.history` plotting `Combined Line %` and `Combined Branch %` across tagged releases (rendering a clean single-baseline marker with annotation when `history.length == 1`, and full multi-release trend lines automatically as future phases commit new baselines).
  - **Sortable 20-Crate Breakdown Table:**
    - Columns: `Crate` | `Group` (`Core` / `Sample`) | `In-Process (L / B)` | `CLI (L / B)` | `GUI (L / B)` | `Combined Line %` (with inline CSS bar) | `Combined Branch %` (with inline CSS bar) | `Unique Hits (IP / CLI / GUI)`.
    - Clickable column headers toggling ascending/descending sort (default sorted by `Combined Line %` descending or `Group` + `Name`).
    - When `Core Production (18)` scope is active, clearly dim or filter the 2 sample/fixture rows (`chip-demos`, `chip-fixtures`) with a subtle badge so the table aligns with the selected scope toggle.
  - **Methodology Footer:**
    - Concise explanation of `bdd-report` in-process execution (`cfg(test) = false`), `llvm-profdata merge -sparse` counter summation before boolean `count > 0` evaluation, `Core Production (18)` vs. `All Libraries (20)` grouping, and transparent listing of excluded binary-only wrappers (`crates/chip-cli/src/main.rs`, `crates/chip-gui/src/{main.rs,linux_gsettings.rs}`).
- Ensure responsive dark-theme layout and graceful empty state (`display: none` or clean informational banner) if `DATA.bdd_code_coverage` is `null`.

### 3. Python Unit & Parity Tests (`scripts/tests/test_progression_templates.py`)
- Add unit tests verifying:
  - Valid synthetic `bdd-coverage.json` passes `update_progression.py --check-coverage-ledger` (exit `0`) and embeds cleanly into `DATA.bdd_code_coverage` via `--json-out`.
  - Corrupted/double-counted ledger (e.g., `combined.covered > in_process + cli + gui` or `overlap` sum mismatch or `verification.set_union_exact_lines = false`) causes `--check-coverage-ledger` to exit non-zero with an informative diagnostic.
  - Missing `--coverage-ledger` path yields `bdd_code_coverage: null` in `--json-out` without failing historical builds.
  - `fmt_ms_id(172..175)` resolves to `p43-m1`..`p43-m4` and matches `docs/progression.html`'s inline `fmtMs`.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p43-m2`; zero `.feature` files modified** (`behavior/RULES.md` Rules 5–7).

---

## Verification Plan

1. **Python Unit & Integration Tests:**
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
2. **Existing Parity & Dry-Run Checks:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - `python3 scripts/update_progression.py --print-summary`
3. **Synthetic Ledger End-to-End Dashboard Check:**
   - Run `python3 scripts/update_progression.py --coverage-ledger <tmp-valid-ledger.json> --check-coverage-ledger` (assert exit `0`) and verify `--json-out <tmp.json>` embeds `bdd_code_coverage` accurately.
   - Verify rendered `docs/progression.html` has zero JavaScript syntax errors (e.g., via `node --check` on extracted `<script>` block if `node` is installed, or balanced HTML/JS check).
4. **Workspace Hygiene Check:**
   - `git status` confirms `docs/token-usage.json`, `behavior/`, and `crates/` remain completely untouched.
