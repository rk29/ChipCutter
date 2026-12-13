# Milestone p43-m4 Implementation Plan — Specification Sync, Documentation, & Phase 43 Release Gate

## Goal

Synchronize all affected specifications and developer documentation (`specs/10-roadmap.md`, `specs/12-behavior-testing.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `plans/p043-bdd-line-branch-coverage/000-overview.md`) with the behavior-test-only line & branch coverage pipeline and dashboard shipped in `p43-m1`–`p43-m3`, then execute the complete `AGENTS.md` §4 verification and release gate—confirming all Rust checks, `cargo deny`, 3-driver BDD parity (`240` Active scenarios across `83` `.feature` files, `687/687`, `0` `@ignore`, `0` `@disabled`, `0` NYS), Python test suite, `--check-step-stats-parity`, `--check-coverage-ledger`, link integrity, zero `.feature` diffs, and zero backlog-number references are green.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-43-m4` / `../ChipCutter-wt-p43-m4`
- **Files:**
  - **Specification & Documentation Synchronization Matrix:**

| Spec / Doc File | Required Phase 43 Updates |
|---|---|
| `specs/12-behavior-testing.md` | Document the behavior-test-only LLVM line & branch coverage architecture (`[profile.bdd-coverage]`, `bdd-report` in-process 3-backend execution with `cfg(test) = false`, `llvm-profdata merge -sparse` deduplicated union, `Core Production 18` vs. `All Libraries 20` classification, `docs/bdd-coverage.json` schema v1, and baseline line/branch coverage numbers). |
| `specs/10-roadmap.md` | Update the Phase 43 entry from `(Planned — p43-m1–p43-m4)` to `(Completed — p43-m1–p43-m4)` with a concise 2–3 sentence verified summary recording the shipped coverage engine, verified baseline metrics, and dashboard/CI integration. |
| `AGENTS.md` | Document `scripts/bdd_coverage.py`, `--check-coverage-ledger`, and the `docs/bdd-coverage.json` refresh step alongside `update_progression.py` in §4 verification / release checklists (noting `rustup component add llvm-tools` prerequisite). |
| `DEVELOPMENT.md` | Add a concise "Behavior-Test-Only Line & Branch Coverage" section documenting `rustup component add llvm-tools`, `python3 scripts/bdd_coverage.py`, optional `--html-dir` drill-down inspection, `--toolchain nightly`, and `[profile.bdd-coverage]` target isolation. |
| `docs/progression-analysis.md` | Add a Phase 43 analysis section summarizing the verified behavior-test-only line & branch baseline (`core_18` and `all_20`), per-backend unique vs. shared overlap highlights, and crate-level coverage observations. |
| `plans/p043-bdd-line-branch-coverage/000-overview.md` | Mark status `(Completed — p43-m1–p43-m4)`, fill in the verified Phase 43 quantitative outcomes table, and check off all Phase Exit Criteria. |

- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification gates strictly green.
  - Zero `@ignore` scenarios, zero `@disabled` scenarios, zero `Not Yet Supported` rows across all 3 BDD drivers (`687/687`), and zero edits to any of the `83` `.feature` files (`behavior/RULES.md` Rule 5).
  - Zero broken relative Markdown links across `specs/*.md`, `plans/p043-bdd-line-branch-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.
  - Zero backlog item number references (`Backlog X.Y`) anywhere in `plans/p043-bdd-line-branch-coverage/`, `specs/`, or docs (`PLANNING.md` §2.1).
  - Both `--check-step-stats-parity` and `--check-coverage-ledger` exit `0` with zero working-tree mutations.

---

## Proposed Changes

### 1. Specification & Developer Documentation Sync
- Update all six files in the synchronization matrix above concisely and accurately, citing verified numbers from `docs/bdd-coverage.json` (never hand-estimated or extrapolated numbers).
- Run a relative Markdown link-integrity check across `specs/*.md`, `plans/p043-bdd-line-branch-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.
- Run a grep audit confirming zero backlog item number references (`Backlog [0-9]`) in all Phase 43 plans and updated specs.

### 2. Full `AGENTS.md` §4 Verification & Release Sequence
- Execute every command in the verification plan below and record clean results.
- **When cutting release `v0.43.0` (only when explicitly requested by the user, after tagging `v0.43.0` and before pushing `main` and the tag, per `AGENTS.md` §1 & §4):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.43.0`.
  2. Refresh `docs/bdd-coverage.json` for `v0.43.0` via `python3 scripts/bdd_coverage.py --update-ledger docs/bdd-coverage.json` so `history` records the tagged `v0.43.0` baseline cleanly.
  3. Run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  4. Finalize `docs/progression-analysis.md`, re-run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed progression/coverage artifacts (staging explicit paths only) before pushing `main` and `v0.43.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All `240` Active scenarios across `83` `.feature` files remain unmodified and pass `100%` across `InProcess`, `CLI`, and `GUI` (`687/687`).
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (`0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`) before Phase 43 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 release verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `cargo deny check`
5. `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
6. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
7. `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
8. `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
9. `python3 scripts/bdd_coverage.py --check-ledger docs/bdd-coverage.json`
10. `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger`
11. `python3 scripts/update_progression.py --print-summary`
12. Hygiene & documentation audits:
    - Confirm `git diff <phase-43-base>..HEAD -- behavior/` is completely empty (zero `.feature` edits).
    - Confirm relative Markdown link integrity across `specs/*.md`, `plans/p043-bdd-line-branch-coverage/*.md`, `AGENTS.md`, `DEVELOPMENT.md`, `docs/progression-analysis.md`, and `BACKLOG.md`.
    - Confirm zero backlog item number references (`Backlog [0-9]`) exist in any Phase 43 plan or updated spec.
    - Confirm zero untracked coverage artifacts (`.profraw`, `.profdata`, `target/bdd-coverage`) remain in the working tree.
