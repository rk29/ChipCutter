# Milestone p44-m2 Implementation Plan — N-Backend Coverage Engine (`schema_version = 2`) & Progression Dashboard Upgrade

## Goal

Generalize ChipCutter's behavior-test-only LLVM line and branch coverage pipeline from a hardcoded 3-driver model (`in-process`, `cli`, `gui`) to a clean, mathematically verified **N-backend (`schema_version = 2`)** architecture supporting all four canonical BDD drivers (`in-process`, `cli`, `gui`, `mcp`). Upgrade `scripts/bdd_coverage.py` with exact N-backend set-union, disjoint overlap (`unique_by_backend` + `shared_by_count`), and N-set weighted inclusion-exclusion proofs; preserve `v0.43.0`'s historical 3-backend entry cleanly inside monotonic `history[]`; upgrade `scripts/update_progression.py`, `docs/progression.html`, and `.github/workflows/ci.yml`'s `bdd-coverage` job; and back every invariant with deterministic positive and negative Python `unittest` suites (including 4-backend double-counting rejection tests)—with **zero `.feature` edits** and **zero new dependencies**.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m2` / `../ChipCutter-wt-p44-m2`
- **Files:**
  - `scripts/bdd_coverage.py` — generalize `CANONICAL_DRIVERS = ("in-process", "cli", "gui", "mcp")`, `DRIVER_FIELD_MAP`, scoreboard regex (`in-process|cli|gui|mcp`), N-backend `llvm-profdata merge -sparse`, `schema_version = 2` ledger emission, N-backend overlap computation (`unique_by_backend`, `shared_by_count`, `shared_partial`, `shared_all`, `total_covered`, `uncovered`), exact N-set weighted inclusion-exclusion proof, backward-compatible reading of `schema_version = 1` + `2` ledgers during `--update-ledger` / `--check-invariants`, and 4-backend Markdown summaries.
  - `scripts/update_progression.py` — update `validate_coverage_ledger` and `--check-coverage-ledger` to validate both `schema_version = 1` (existing `v0.43.0` baseline until `p44-m7` refreshes it) and `schema_version = 2` (N-backend snapshots with weighted inclusion-exclusion math), update `--print-summary` for dynamic driver lists, and extend `fmt_ms_id` (`176 <= m <= 182` -> `p44-m1`..`p44-m7`).
  - `docs/progression.html` — upgrade the **BDD Code Coverage (Line & Branch)** dashboard to render N backends (`In-Process`, `CLI`, `GUI`, `MCP`) dynamically from `DATA.bdd_code_coverage` (supporting both `schema_version = 1` and `schema_version = 2` cleanly): 4-backend KPI cards, 4-backend + combined Canvas 2D grouped bar chart, Unique-by-Backend vs. Shared-Partial vs. Shared-All stacked overlap chart, Release History Trend chart spanning 3-backend (`v0.43.0`) and 4-backend (`v0.44.0+`) points cleanly, sortable 20-crate table with dedicated `MCP (L / B)` column, and synchronized `fmtMs` (`176..182` -> `p44-m1..p44-m7`).
  - `.github/workflows/ci.yml` — update the `bdd-coverage` job step title/description for 4-backend collection (do **not** touch the `bdd-suite` job, which is owned by `p44-m1`).
  - `scripts/tests/test_bdd_coverage.py` & `scripts/tests/test_progression_coverage.py` — expand unit and negative tests covering 4-backend synthetic `llvm-cov export` fixtures, `schema_version = 2` overlap & weighted inclusion-exclusion proofs, `schema_version = 1` -> `2` monotonic `history[]` upgrade preservation, 4-backend double-counting / inclusion-exclusion violation rejection tests, and `fmt_ms_id` Phase 44 mappings.
- **New Dependencies:** None (Python 3 standard library + vanilla HTML5 Canvas 2D and existing dark CSS custom properties only).
- **Invariants Preserved:**
  - **Zero Double-Counting (Mathematically Proven for Any `N >= 2` Backends):**
    1. Identical denominators across all backends and `combined`: `total(b_i) == total(combined)` for every backend `b_i`.
    2. Exact set-union equality: `covered_set(combined) == union_{i=1..N}(covered_set(b_i))` for both lines and branches per file, per crate, and per aggregate scope (`core_18`, `all_20`).
    3. Exact bounds: `max_i(covered(b_i)) <= covered(combined) <= sum_i(covered(b_i))`.
    4. Exact disjoint overlap partition: `sum(unique_by_backend.values()) + sum(shared_by_count.values()) == total_covered`, `total_covered + uncovered == total`, `shared_partial == sum(shared_by_count[str(k)] for 2 <= k < N)`, and `shared_all == shared_by_count[str(N)]`.
    5. **Exact N-Set Weighted Inclusion-Exclusion Identity:**
       `1 * sum(unique_by_backend.values()) + sum(k * shared_by_count[str(k)] for k in 2..=N) == sum(covered(b_i) for i in 1..=N)`
       — an airtight algebraic proof that every covered line and branch arm's multiplicity across all `N` backends is conserved without over- or under-counting!
  - **Seamless `schema_version = 1` <-> `2` Transition:** `docs/bdd-coverage.json` remains valid at `schema_version = 1` on `main` right after `p44-m2` merges (since `p44-m2` does not run a live LLVM capture yet), and transitions seamlessly to `schema_version = 2` on the live 4-backend capture in `p44-m7` while preserving the `v0.43.0` 3-backend `history[]` entry verbatim.
  - **Zero Rust Source or `.feature` Edits:** Zero files under `crates/` or `behavior/` are touched in `p44-m2`.
  - **File Size Hygiene:** Keep `scripts/bdd_coverage.py` at or below `2,500` LOC (extracting a small cohesive helper module under `scripts/` if needed rather than exceeding `2,500` LOC).

---

## Proposed Changes

### 1. N-Backend Coverage Engine (`scripts/bdd_coverage.py`, `schema_version = 2`)

- **Canonical Driver Registry & Execution:**
  - Update `SCHEMA_VERSION = 2` (and `SUPPORTED_SCHEMA_VERSIONS = (1, 2)`).
  - Update `CANONICAL_DRIVERS = ("in-process", "cli", "gui", "mcp")` and `DRIVER_FIELD_MAP = {"in-process": "in_process", "cli": "cli", "gui": "gui", "mcp": "mcp"}`.
  - Extend `_BDD_SCOREBOARD_ROW_RE` to match `(in-process|cli|gui|mcp)`.
  - Execute each requested driver in sequence into `<work>/raw/<driver>/prof-%p-%m.profraw` (setting `WGPU_BACKEND=vulkan` for `gui`), merge per driver into `<driver>.profdata`, and merge **all** backend `.profdata` files into `combined.profdata` via a single `llvm-profdata merge -sparse <all backends> -o combined.profdata` call.
  - Update `--from-exports-dir` so it discovers `<driver>.json` for every driver in `--drivers` plus `combined.json`.
- **Generalized `schema_version = 2` Ledger Schema (`docs/bdd-coverage.json`):**
  - `latest.drivers_executed`: ordered list of canonical driver names (e.g., `["in-process", "cli", "gui", "mcp"]`).
  - `latest.bdd_scenarios`: `{ "active": 292, "in_process": "...", "cli": "...", "gui": "...", "mcp": "...", "total_executions": ... }`.
  - Per-scope (`core_18`, `all_20`) and per-crate (`crates[]`) `lines` and `branches` objects:
    ```json
    {
      "total": 180181,
      "backends": {
        "in_process": { "covered": 0, "pct": 0.0 },
        "cli": { "covered": 0, "pct": 0.0 },
        "gui": { "covered": 0, "pct": 0.0 },
        "mcp": { "covered": 0, "pct": 0.0 }
      },
      "in_process": { "covered": 0, "pct": 0.0 },
      "cli": { "covered": 0, "pct": 0.0 },
      "gui": { "covered": 0, "pct": 0.0 },
      "mcp": { "covered": 0, "pct": 0.0 },
      "combined": { "covered": 0, "pct": 0.0 },
      "overlap": {
        "unique_by_backend": {
          "in_process": 0,
          "cli": 0,
          "gui": 0,
          "mcp": 0
        },
        "shared_by_count": {
          "2": 0,
          "3": 0,
          "4": 0
        },
        "shared_partial": 0,
        "shared_all": 0,
        "total_covered": 0,
        "uncovered": 0
      }
    }
    ```
  - `latest.verification` flags:
    - `set_union_exact_lines: true`
    - `set_union_exact_branches: true`
    - `bounds_verified: true`
    - `overlap_partition_verified: true`
    - `weighted_inclusion_exclusion_verified: true`
- **Monotonic `history[]` Compatibility:**
  - Preserve existing 3-backend entries from `v0.43.0` untouched (keeping their `in_process_*`, `cli_*`, `gui_*` fields and optionally tagging `"drivers": ["in-process", "cli", "gui"]` or treating absent `mcp_*` as `null`).
  - New 4-backend `history[]` entries record `drivers: ["in-process", "cli", "gui", "mcp"]`, `mcp_lines_pct`, `mcp_branches_pct`, and a generalized `backends_lines_pct` / `backends_branches_pct` map alongside the top-level `lines_*` and `branches_*` combined metrics.
- **Shared Validation Helper (`validate_coverage_ledger(data: dict) -> list[str]`):**
  - Accepts both `schema_version == 1` (exact legacy 3-backend invariant suite) and `schema_version == 2` (full N-backend invariant suite including exact `unique_by_backend` keys matching `drivers_executed`, exact `shared_by_count` keys `"2"..=str(N)`, `shared_partial == sum(2..N-1)`, `shared_all == shared_by_count[str(N)]`, disjoint partition equality, bounds check, and exact N-set weighted inclusion-exclusion equality `sum(1 * unique) + sum(k * shared_by_count[k]) == sum(backend.covered)`).
  - Rejects unknown schema versions, missing drivers, mismatched denominators, double-counted `combined.covered`, or any broken overlap/inclusion-exclusion sum.

### 2. Progression Extractor & Interactive 4-Backend Dashboard (`scripts/update_progression.py`, `docs/progression.html`)

- **`scripts/update_progression.py`:**
  - Delegate coverage ledger verification cleanly to the shared `schema_version = 1 | 2` validator so `--check-coverage-ledger` passes on both the committed `v0.43.0` (`schema_version = 1`) baseline and new 4-backend (`schema_version = 2`) ledgers while rejecting any invariant violation offline in `< 100 ms` with zero working-tree mutations.
  - Update `--print-summary` to iterate dynamically over `latest["drivers_executed"]` (`in-process`, `cli`, `gui`, `mcp`).
  - Extend `fmt_ms_id(m: int)` with `if 176 <= m <= 182: return f"p44-m{m - 175}"`.
- **`docs/progression.html`:**
  - Upgrade the **BDD Code Coverage (Line & Branch)** JS renderer with a small adapter normalizing both `schema_version = 1` and `schema_version = 2` payloads into one canonical N-backend view model:
    - **KPI Strip:** Combined Line %, Combined Branch %, plus one card per executed backend (`In-Process`, `CLI`, `GUI`, `MCP`) displaying Line % / Branch % and `+N unique lines` badge.
    - **Canvas 2D Chart — Mode 1 (`Backend vs. Deduplicated Combined`):** Dynamically plots all `N` backends (`In-Process`, `CLI`, `GUI`, `MCP`) alongside `Combined (Deduplicated)` with distinct color tokens and hover tooltips showing exact `covered / total`.
    - **Canvas 2D Chart — Mode 2 (`Unique vs. Shared Overlap`):** Two 100%-stacked horizontal bars (`Covered Lines`, `Covered Branches`) displaying per-backend unique segments (`Only In-Process`, `Only CLI`, `Only GUI`, `Only MCP`), `Shared (Partial: 2..N-1 Backends)`, and `Shared (All N Backends)`, with hover tooltips showing exact per-multiplicity `shared_by_count` breakdowns (`2`, `3`, `4`) and confirming the weighted inclusion-exclusion check.
    - **Canvas 2D Chart — Mode 3 (`Release History Trend`):** Plots `Combined Line %` and `Combined Branch %` continuously across `v0.43.0` (3-backend) and `v0.44.0+` (4-backend) releases, annotating driver-count transitions cleanly on tooltips.
    - **Sortable 20-Crate Breakdown Table:** Add dedicated `MCP (L / B)` column (shown cleanly when `mcp` is present in `drivers_executed`, and hidden/graceful on legacy 3-backend snapshots) and update `Unique Hits` to list `IP / CLI / GUI / MCP`.
  - Synchronize inline `fmtMs` in `docs/progression.html` with `176..182` -> `p44-m1..p44-m7`.

### 3. CI Workflow & Comprehensive Python Test Suite

- **`.github/workflows/ci.yml`:**
  - Update the `bdd-coverage` job step label (`Collect & verify 4-backend BDD line & branch coverage`), preserving the exact `scripts/bdd_coverage.py` + `--check-invariants` + `update_progression.py --check-coverage-ledger` verification chain.
- **`scripts/tests/test_bdd_coverage.py` & `scripts/tests/test_progression_coverage.py`:**
  - Add synthetic **4-backend** (`in-process`, `cli`, `gui`, `mcp`) `llvm-cov export` test fixtures covering lines and branches with items hit by exactly 1, 2, 3, and all 4 backends.
  - Assert exact `schema_version = 2` output, `unique_by_backend`, `shared_by_count` (`"2"`, `"3"`, `"4"`), `shared_partial`, `shared_all`, and `weighted_inclusion_exclusion_verified == True`.
  - **Negative 4-Backend Rejection Tests:**
    1. Naive sum double-counting (`combined.covered = ip + cli + gui + mcp`) rejected by both `bdd_coverage.py` and `update_progression.py --check-coverage-ledger`.
    2. Weighted inclusion-exclusion mismatch (e.g., shifting counts between `shared_by_count["2"]` and `shared_by_count["3"]` while keeping total sum equal to `combined.covered`) caught and rejected!
    3. Missing backend key in `unique_by_backend` or wrong `shared_by_count` range rejected.
    4. `combined` missing a line/branch covered uniquely by `mcp` (`combined != union`) rejected.
  - **Monotonic History Upgrade Test:** Load a `schema_version = 1` ledger containing a 3-backend `v0.43.0` history entry, upsert a new 4-backend `schema_version = 2` snapshot, and assert the `v0.43.0` entry is preserved verbatim alongside the new 4-backend entry and passes `--check-coverage-ledger`.
  - **Progression Tests:** Verify `fmt_ms_id(176..182)` -> `p44-m1..p44-m7` matches `docs/progression.html`'s inline `fmtMs`, and verify `docs/progression.html` JS syntax is clean.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p44-m2`; zero `.feature` files modified** (`behavior/RULES.md` Rules 5–7; coverage infrastructure is developer/CI tooling, not a machinist/CAM user-domain capability).

---

## Verification Plan

1. **Full Python Unit & Negative Test Suite:**
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
2. **Offline Ledger & Progression Parity Checks:**
   - `python3 scripts/bdd_coverage.py --help`
   - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` (confirm existing `schema_version = 1` baseline remains valid)
   - `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`
   - `python3 scripts/update_progression.py --print-summary`
3. **Synthetic 4-Backend End-to-End Replay Check:**
   - Run `scripts/bdd_coverage.py --from-exports-dir <tmp-4-backend-exports> --update-ledger <tmp-ledger.json> --markdown-out <tmp.md>` and validate with `scripts/update_progression.py --check-coverage-ledger --coverage-ledger <tmp-ledger.json>`.
4. **Dashboard JS Syntax & Hygiene Check:**
   - Verify `docs/progression.html` `<script>` parses cleanly (via `node --check` if available or structural script verification) and confirm `git status` shows zero edits under `crates/`, `behavior/`, `docs/token-usage.json`, or `docs/bdd-coverage.json`.
