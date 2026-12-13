# Milestone p44-m7 Implementation Plan — Live 4-Backend Coverage Capture, Spec Sync, & Phase 44 Release Gate

## Goal

Execute the live 4-backend LLVM line & branch coverage capture (`in-process`, `cli`, `gui`, `mcp`) via `scripts/bdd_coverage.py`, verify exact 4-backend set-union deduplication (`0` double-counting across all `421+` source files) and that all Phase 44 `+20 pp` behavioral coverage thresholds are met (`Core (18)` lines `>= 71.64%`, `Core (18)` branches `>= 60.05%`, `All (20)` lines `>= 69.88%`)—running a targeted remediation loop first if any crate falls slightly short—then commit the refreshed `schema_version = 2` monotonic ledger (`docs/bdd-coverage.json`, preserving `v0.43.0` history) and `docs/progression.html`, synchronize all affected specifications and developer docs (`specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, `plans/p044-mcp-bdd-driver-and-coverage/000-overview.md`), and pass the complete `AGENTS.md` §4 verification and release gate across all `4` BDD drivers (`96` `.feature` files, `292` Active scenarios, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m7` / `../ChipCutter-wt-p44-m7`
- **Coverage Targets (`v0.43.0` → `v0.44.0`):**

| Scope & Metric | `v0.43.0` Verified Baseline | Phase 44 Hard Floor (`v0.44.0`) | Required Lift |
|---|---:|---:|---:|
| **Core (18) Lines** | `51.64%` (`93,053 / 180,181`) | **`>= 71.64%`** | `+20.00 pp` (`>= +36,037` lines) |
| **Core (18) Branches** | `40.05%` (`15,210 / 37,982`) | **`>= 60.05%`** | `+20.00 pp` (`>= +7,597` branches) |
| **All (20) Lines** | `49.88%` (`94,646 / 189,729`) | **`>= 69.88%`** | `+20.00 pp` (`>= +37,946` lines) |

- **Files:**
  - **Live Coverage Ledger & Dashboard:**
    - `docs/bdd-coverage.json` — upgraded to `schema_version = 2` N-backend snapshot (`in-process`, `cli`, `gui`, `mcp` + deduplicated combined union), monotonically preserving the `v0.43.0` 3-backend baseline entry in `history`
    - `docs/progression.html` — refreshed via `python3 scripts/update_progression.py --update-html --no-ledger-refresh` (or full `--update-html` on release `v0.44.0`) to render the live 4-backend coverage dashboard and updated release trend
  - **Specification & Documentation Synchronization Matrix:**

| Spec / Doc File | Required Phase 44 Updates |
|---|---|
| `specs/10-roadmap.md` | Update the Phase 44 entry from `(Planned — p44-m1–p44-m7)` to `(Completed — p44-m1–p44-m7)` with a concise 2–3 sentence verified summary recording the 4th `McpDriver`, `schema_version = 2` N-backend coverage pipeline, `96` `.feature` files (`292` Active scenarios, `0` `@ignore`, `0` NYS), and verified `Core (18)` / `All (20)` line & branch coverage numbers. |
| `specs/12-behavior-testing.md` | Document 4-driver parity (`in-process`, `cli`, `gui`, `mcp`), update the BDD catalog scoreboard (`96` `.feature` files, `292` Active scenarios, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, per-driver counts, verified step-stats reuse metrics), document the `13` new Phase 44 `.feature` files, and update the coverage architecture section for `schema_version = 2` N-backend deduplication and Phase 44 verified coverage metrics. |
| `specs/13-mcp-automation.md` | Document `McpDriver` behavioral verification coverage, all MCP tool/resource parity fixes landed in `p44-m1`–`p44-m6`, and updated tool/resource contract notes. |
| `AGENTS.md` | Update §1 and §4 BDD verification checklists to include all `4` drivers (`CHIP_BDD_DRIVER=in-process`, `cli`, `gui`, `mcp`) and note `schema_version = 2` 4-backend coverage verification. |
| `DEVELOPMENT.md` | Document `CHIP_BDD_DRIVER=mcp` local testing and the 4-backend `scripts/bdd_coverage.py` workflow (including `--target-dir` reuse and `--check-invariants`). |
| `docs/progression-analysis.md` | Add a Phase 44 analysis section summarizing the verified 4-backend coverage jump (`v0.43.0` → `v0.44.0` across `Core (18)` lines/branches and `All (20)` lines), per-backend unique vs. shared overlap (`in-process`, `cli`, `gui`, `mcp`), and crate-by-crate gains. |
| `plans/p044-mcp-bdd-driver-and-coverage/000-overview.md` | Mark status `(Completed — p44-m1–p44-m7)`, populate the verified quantitative outcomes table from `docs/bdd-coverage.json` and `bdd-report`, and check off all Phase Exit Criteria. |

  - **Targeted Remediation (only if live capture reveals a shortfall or gate issue):**
    - `crates/chip-bdd/` or newly added Phase 44 `.feature` files — close any minor coverage gap below `+20 pp` before finalizing `p44-m7` (never editing any of the `83` pre-existing `.feature` files).
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **100% Live Mathematical Verification:** Every single file (`421+`) and crate (`20`) in `docs/bdd-coverage.json` passes `set_union_exact_lines == true`, `set_union_exact_branches == true`, `bounds_verified == true`, and `overlap_partition_verified == true` (`0` double-counting across `in-process ∪ cli ∪ gui ∪ mcp`).
  - **Monotonic History Preservation:** `docs/bdd-coverage.json` preserves the `v0.43.0` 3-backend historical baseline verbatim inside `history` alongside the new 4-backend `latest` / `v0.44.0` entry, with zero absolute local paths (`/workspace`, `/home`, `C:\`).
  - **Zero `@ignore` / Zero NYS Across 4 Drivers:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` passes `100%` over `CHIP_BDD_SEEDS=3` across `in-process`, `cli`, `gui`, and `mcp` (`96` `.feature` files, `292` Active scenarios, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`).
  - **Rule 5 Audit:** All `83` pre-existing `.feature` files remain completely untouched (`git diff <phase-44-base>..HEAD -- behavior/` shows strictly the `13` newly added Phase 44 `.feature` files).
  - **Modularity Ceiling:** Every new or touched `.rs` file in `crates/` stays strictly `<= 2,500` LOC.
  - **Zero Backlog Item Number References & Zero Broken Links:** Zero `Backlog X.Y` strings anywhere (`PLANNING.md` §2.1) and `100%` valid relative Markdown links across `specs/*.md`, `plans/p044-mcp-bdd-driver-and-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.

---

## Proposed Changes

### 1. Live 4-Backend Coverage Capture & Threshold Verification
- Ensure version-matched `llvm-tools` is installed (`rustup component add llvm-tools`) and execute the live 4-backend instrumentation pipeline:
  ```bash
  python3 scripts/bdd_coverage.py \
    --target-dir /workspace/cargo-target-cache/bdd-coverage \
    --update-ledger \
    --print-summary
  ```
- Audit the live output against every hard gate:
  1. Confirm `bdd-report` passed `100%` on all `4` drivers (`in-process`, `cli`, `gui`, `mcp`) with `0` failures, `0` `@ignore`, `0` `@disabled`, and `0` `Not Yet Supported`.
  2. Confirm `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` exits `0`, proving exact 4-backend set-union deduplication (`0` double-counting across all `421+` files and all `20` crates).
  3. Confirm all three Phase 44 coverage floors are achieved:
     - `Core (18)` Lines `>= 71.64%` (`>= +20.00 pp` vs. `51.64%`)
     - `Core (18)` Branches `>= 60.05%` (`>= +20.00 pp` vs. `40.05%`)
     - `All (20)` Lines `>= 69.88%` (`>= +20.00 pp` vs. `49.88%`)
  4. **Remediation Loop (if any threshold falls slightly short):** Rank remaining uncovered lines/branches by crate and file from the freshly exported JSON/HTML drill-down, add targeted behavioral coverage (strictly within the new Phase 44 `.feature` files / step bindings, never modifying the `83` pre-existing `.feature` files, and never introducing unit-test coverage), and re-run the live 4-backend capture until all three floors are cleanly exceeded.
  5. Verify `docs/bdd-coverage.json` (`schema_version = 2`) monotonically retains `v0.43.0` in `history` and contains zero absolute filesystem paths.

### 2. Progression Dashboard Refresh & Spec / Documentation Sync
- Run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`.
- Run `python3 scripts/update_progression.py --update-html --no-ledger-refresh` so `docs/progression.html` renders the live 4-backend coverage data and release trend cleanly.
- Update all `7` files in the Specification & Documentation Synchronization Matrix above using strictly verified metrics from `docs/bdd-coverage.json` and `bdd-report`.
- Run link-integrity, `<= 2,500` LOC, Rule 5 (`behavior/` diff), and zero-backlog-reference audits.

### 3. Full `AGENTS.md` §4 Verification & Release `v0.44.0` Sequence
- Execute every command in the Verification Plan below and confirm clean green exit codes.
- **When cutting release `v0.44.0` (only when explicitly requested by the user, after tagging `v0.44.0` and before pushing `main` and the tag, per `AGENTS.md` §1 & §4):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.44.0`.
  2. Re-run `python3 scripts/bdd_coverage.py --target-dir /workspace/cargo-target-cache/bdd-coverage --update-ledger --print-summary` so `docs/bdd-coverage.json` records the tagged `v0.44.0` snapshot cleanly in `history`.
  3. Run `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`, `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`, and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  4. Finalize `docs/progression-analysis.md`, re-run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed coverage/progression artifacts (staging explicit paths only) before pushing `main` and `v0.44.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All **`292` Active scenarios** across **`96` `.feature` files** (`83` pre-existing + `13` new Phase 44 feature files across `p44-m1`, `p44-m3`, `p44-m4`, `p44-m5`, and `p44-m6`) pass `100%` across all `4` drivers (`in-process`, `cli`, `gui`, `mcp`) over `CHIP_BDD_SEEDS=3`.
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`**) before Phase 44 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification and release gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `cargo deny check`
5. `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
6. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
7. `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
8. `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test docs_samples_parity --test ui_hygiene_guards --test workspace_polish --test gui_mcp_e2e`
9. All `4` BDD drivers + multi-seed parity, zero-`@ignore`, and step-stats gates:
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
10. Live 4-backend coverage, invariant checks, & Python telemetry suite:
    - `python3 scripts/bdd_coverage.py --target-dir /workspace/cargo-target-cache/bdd-coverage --update-ledger --print-summary`
    - `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json`
    - `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`
    - `python3 scripts/update_progression.py --print-summary`
    - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
11. Documentation, hygiene, modularity, & Rule 5 audits:
    - Verify relative Markdown link integrity across `specs/*.md`, `plans/p044-mcp-bdd-driver-and-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.
    - Verify every new or modified `.rs` file in `crates/` respects the `<= 2,500` LOC ceiling.
    - Verify `git diff <phase-44-base>..HEAD -- behavior/` touches zero of the `83` pre-existing `.feature` files (strictly additive `13` new Phase 44 `.feature` files only, honoring `behavior/RULES.md` Rule 5).
    - Verify zero backlog item number references (`Backlog [0-9]`) exist in `plans/p044-mcp-bdd-driver-and-coverage/` or any updated spec/doc (`PLANNING.md` §2.1).
    - Verify `docs/bdd-coverage.json` contains zero absolute local paths and `git status` shows zero tracked `.profraw`/`.profdata` artifacts.
