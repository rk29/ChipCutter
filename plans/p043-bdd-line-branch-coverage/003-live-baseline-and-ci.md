# Milestone p43-m3 Implementation Plan — Live 3-Backend Coverage Baseline, Audit, & Reproducible CI Workflow

## Goal

Install the sysroot-matched `llvm-tools` component, run `scripts/bdd_coverage.py` live against ChipCutter's full `240`-scenario behavior test suite across all three backends (`in-process`, `cli`, and `gui` under `WGPU_BACKEND=vulkan`), audit the real per-file/per-crate line and branch numbers plus exact set-union deduplication across all `20` library crates, commit the verified baseline ledger (`docs/bdd-coverage.json`) and refreshed `docs/progression.html`, and wire a clean, reproducible `bdd-coverage` CI job into `.github/workflows/ci.yml`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-43-m3` / `../ChipCutter-wt-p43-m3`
- **Files:**
  - `docs/bdd-coverage.json` *(NEW)* — committed, privacy-safe monotonic coverage ledger (`schema_version = 1`) populated from live 3-backend LLVM instrumentation of `bdd-report`
  - `docs/progression.html` — refreshed via `python3 scripts/update_progression.py --update-html --no-ledger-refresh` so the live **BDD Code Coverage (Line & Branch)** dashboard renders ChipCutter's real baseline data
  - `.github/workflows/ci.yml` — add a dedicated `bdd-coverage` job (`push` on `main` + `workflow_dispatch`) that installs `llvm-tools` and `mesa-vulkan-drivers`, executes `scripts/bdd_coverage.py`, posts the Markdown breakdown to `$GITHUB_STEP_SUMMARY`, validates `--check-coverage-ledger`, and uploads JSON + HTML drill-down artifacts
  - `scripts/bdd_coverage.py` *(only if live execution surfaces any real-world LLVM 23 edge case in `llvm-cov export` segment/branch parsing or Lavapipe headless timing)*
- **New Dependencies:** None (uses official `rustup component add llvm-tools` and standard Ubuntu `mesa-vulkan-drivers` in CI; zero new Rust crate dependencies).
- **Invariants Preserved:**
  - **100% Live Mathematical Verification:** Every file and crate in `docs/bdd-coverage.json` passes `set_union_exact_lines == true`, `set_union_exact_branches == true`, `bounds_verified == true`, and `overlap_partition_verified == true` against real `llvm-profdata` + `llvm-cov` output.
  - **Privacy-Safe Committed Ledger:** `docs/bdd-coverage.json` contains strictly relative repo paths (`crates/...`), aggregate counts/percentages, git SHA/tag, and toolchain version—zero absolute filesystem paths, usernames, or hostnames.
  - **Fast PR CI Turnaround:** The new `bdd-coverage` job runs on `push` to `main` and manual `workflow_dispatch` (`if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'`), leaving normal pull-request CI latency unaffected while ensuring every landed change on `main` and every on-demand audit verifies live line+branch coverage.
  - **Zero `.feature` Edits:** All `83` `.feature` files (`240` Active scenarios) remain untouched.

---

## Proposed Changes

### 1. Environment Preparation & Live 3-Backend Coverage Run
- Ensure version-matched LLVM tools are installed for the active Rust toolchain:
  - `rustup component add llvm-tools`
  - Verify `$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | awk '/host:/ {print $2}')/bin/llvm-profdata --version` and `llvm-cov --version` report LLVM `23.x` matching `rustc -vV`.
- Execute the live coverage collection pipeline end-to-end:
  - `python3 scripts/bdd_coverage.py --update-ledger docs/bdd-coverage.json --markdown-out /tmp/p43-bdd-coverage.md --html-dir /tmp/p43-bdd-coverage-html`
- Inspect and audit the live output:
  1. Confirm `bdd-report` passed `100%` on all three backends (`in-process`: `240/240`, `cli`: `208/208`, `gui`: `239/239`, `0` `Not Yet Supported`, `0` `@ignore`).
  2. Confirm all `20` workspace library crates appear (`18` `core` + `2` `samples_fixtures`), zero `chip-bdd` / `tests/` / `examples/` / registry / stdlib files leaked into the ledger, and `excluded_binary_wrappers` lists only the thin launcher files.
  3. Confirm exact set-union proofs (`covered(combined) == covered(in-process) ∪ covered(cli) ∪ covered(gui)`) hold for **every** file and aggregate across both lines and branches (fixing any LLVM 23 JSON edge case in `scripts/bdd_coverage.py` + adding a regression test in `scripts/tests/test_bdd_coverage.py` if encountered).
  4. Spot-check the generated HTML report in `/tmp/p43-bdd-coverage-html` to verify line and branch annotations match the JSON counts in `docs/bdd-coverage.json` (and do not commit `/tmp/...` files).

### 2. Refresh `docs/progression.html` with Verified Baseline
- Run `python3 scripts/update_progression.py --check-coverage-ledger` against the committed `docs/bdd-coverage.json`.
- Run `python3 scripts/update_progression.py --update-html --no-ledger-refresh` so `docs/progression.html` embeds the real `DATA.bdd_code_coverage` baseline without modifying `docs/token-usage.json`.
- Verify the rendered dashboard cleanly displays:
  - `Core Production (18)` and `All Libraries (20)` KPI cards and scope toggle.
  - All three Canvas 2D chart views (`Backend vs. Deduplicated Combined`, `Unique vs. Shared Coverage Overlap`, and `Release History Trend`).
  - All `20` crates in the sortable breakdown table with accurate per-backend and deduplicated combined line/branch percentages.

### 3. Reproducible CI Job (`.github/workflows/ci.yml`)
- Add a `bdd-coverage` job alongside `lint-and-audit`, `build-and-test`, and `bdd-suite`:
  - Trigger guard: `if: github.event_name == 'push' || github.event_name == 'workflow_dispatch'`
  - Runner: `ubuntu-latest`
  - System packages: `libgtk-3-dev pkg-config mesa-vulkan-drivers` (so headless `WGPU_BACKEND=vulkan` Lavapipe runs reliably for the `gui` driver)
  - Rust toolchain: pinned `dtolnay/rust-toolchain` matching existing jobs with `components: llvm-tools`
  - Cargo cache: `Swatinem/rust-cache` (with `cache-on-failure: false` and isolated `BDD_COVERAGE_TARGET_DIR`)
  - Steps:
    1. Run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
    2. Run `python3 scripts/bdd_coverage.py --json-out coverage-out/bdd-coverage-run.json --markdown-out coverage-out/bdd-coverage.md --html-dir coverage-out/html --github-summary`
    3. Run `python3 scripts/update_progression.py --check-coverage-ledger` (validating the committed ledger) and `python3 scripts/bdd_coverage.py --check-ledger coverage-out/bdd-coverage-run.json` (validating the freshly measured CI run)
    4. Upload `coverage-out/` via SHA-pinned `actions/upload-artifact` (retention `14` days) so engineers can inspect per-file HTML line/branch drill-downs directly from GitHub Actions runs.

---

## BDD Scenarios Planned

- **Zero `@ignore` scenarios untagged in `p43-m3`; zero `.feature` files modified** (`behavior/RULES.md` Rules 5–7).

---

## Verification Plan

1. **Live 3-Backend Coverage Pipeline:**
   - `python3 scripts/bdd_coverage.py --update-ledger docs/bdd-coverage.json`
2. **Offline Ledger & Progression Parity Gates:**
   - `python3 scripts/bdd_coverage.py --check-ledger docs/bdd-coverage.json`
   - `python3 scripts/update_progression.py --check-coverage-ledger`
   - `python3 scripts/update_progression.py --check-step-stats-parity`
   - `python3 scripts/update_progression.py --print-summary`
3. **Python Test Suite:**
   - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
4. **CI Workflow & Privacy Audit:**
   - Validate `.github/workflows/ci.yml` YAML syntax (`python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml'))"` or equivalent).
   - Verify `docs/bdd-coverage.json` contains zero absolute local paths (`/workspace`, `/home`, `C:\`).
   - Verify `git status` shows no stray `.profraw`/`.profdata` or `target/bdd-coverage` files tracked.
