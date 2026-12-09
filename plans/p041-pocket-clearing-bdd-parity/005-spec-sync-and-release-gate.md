# Milestone p41-m5 Implementation Plan — Spec Sync, Multi-Seed Verification, & Phase 41 Release Gate

## Goal

Synchronize ChipCutter's subsystem specifications (`specs/05-operations.md`, `specs/08-ui-viewport.md`, `specs/12-behavior-testing.md`), roadmap index (`specs/10-roadmap.md`), and Phase 41 overview (`plans/p041-pocket-clearing-bdd-parity/000-overview.md`) with the shipped kernel/UI parity fixes and full pocket/3D-clearing BDD suite, then execute the complete `AGENTS.md` §4 release gate—confirming `100%` three-driver parity across `CHIP_BDD_SEEDS=3` (`222` Active scenarios across `79` `.feature` files, `0` `@ignore`, `0` `Not Yet Supported`), exact Rust↔Python step-stats parity, full workspace health, and (on release) the mandated progression update and verification sequence.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-41-m5` / `../ChipCutter-wt-p41-m5`
- **Files:**
  - `specs/05-operations.md` — document:
    - `Adaptive3D` analytical `RestMachiningMode::FromPreviousTool` per-Z-slice Minkowski rest subtraction (coarse + fine step-up slices, `rest_overlap`, `min_rest_thickness`).
    - `Waterline3D` `even_stepdowns` behavior in non-adaptive mode (`true` equalized Z spacing vs. `false` exact `max_stepdown` + remainder level).
    - `Pocket2D` finish-wall tangent `lead_in`, `lead_out` / `lead_out_same_as_in`, and `seam_overlap` with region-validated containment and safe tight-pocket fallback.
    - Open-channel 3D pocket breakout and indexed `3+1` rotary holding-stub + chuck/tailstock guard clamping behavior.
  - `specs/08-ui-viewport.md` — document operation inspector visibility parity rules:
    - `Waterline3D` omits the shared `Multiple Depths` toggle and places `Maximum Stepdown` (always) plus `Even Stepdowns` (when `!adaptive_stepdown`) inside the `3D Waterline / Z-Level Passes` card.
    - `Pocket2D` Linking tab displays the `Finish Wall Lead-In / Lead-Out & Seam` card conditionally iff `finish_wall_pass` is enabled.
    - 3D Rest Machining `"Preceding"` tooltip accuracy.
  - `specs/12-behavior-testing.md` — update the Phase 41 BDD catalog scoreboard (`79` `.feature` files, `222` Active scenarios, `0` `@ignore`, `0` `Not Yet Supported`, updated step-stats reuse metrics) and document the new pocket/3D-clearing/inspector feature files and archetypes.
  - `specs/10-roadmap.md` — update the Phase 41 entry from `(Planned — p41-m1–p41-m5)` to `(Completed — p41-m1–p41-m5)` with a concise 2–3 sentence verified summary.
  - `plans/p041-pocket-clearing-bdd-parity/000-overview.md` — update status to `(Completed — p41-m1–p41-m5)`, check off all exit criteria, and record verified Phase 41 metrics.
  - `crates/chip-bdd/` — fix any final multi-seed flake, Clippy warning, or Rule 4 negative test gap surfaced during the `CHIP_BDD_SEEDS=3` release gate.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification standards strictly green.
  - Zero `@ignore` scenarios, zero `@disabled` scenarios, zero `Not Yet Supported` rows across all 3 BDD drivers, zero unused bindings, zero unused `StepParam` enum variants, zero non-`kebab-case` variants, and zero ambiguous adjacent contextual operations.
  - Zero broken relative Markdown links across `specs/*.md`, `plans/p041-pocket-clearing-bdd-parity/*.md`, and `BACKLOG.md`.

---

## Proposed Changes

### 1. Specification & Roadmap Synchronization
- Update `specs/05-operations.md`, `specs/08-ui-viewport.md`, and `specs/12-behavior-testing.md` concisely and accurately to reflect every kernel, inspector, and BDD contract delivered in `p41-m1`–`p41-m4`.
- Update `plans/p041-pocket-clearing-bdd-parity/000-overview.md` and `specs/10-roadmap.md` to `Completed — p41-m1–p41-m5` with final verified numbers.
- Verify every relative Markdown link resolves to an existing file on disk.

### 2. Multi-Seed 3-Driver BDD & Step-Stats Verification
- Run `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `100%` passing across `InProcess`, `CLI`, and `GUI` (`222` Active scenarios, `0` `@ignore`, `0` `Not Yet Supported`).
- Run `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json`, `python3 scripts/update_progression.py --check-step-stats-parity`, and `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v` (`12/12` passing).

### 3. Full `AGENTS.md` §4 Release Gate & Release Progression Dashboard Sequence
- Execute the full verification checklist below (formatting, Clippy default + `flatpak-portal`, `cargo deny check` default + `flatpak-portal`, workspace tests, CLI/GUI parity and hygiene tests, 3-driver multi-seed BDD report, Python suite, and `--check-step-stats-parity`).
- **When cutting release `v0.41.0` (only when explicitly requested by the user, after tagging `v0.41.0` and before pushing `main` and the tag, per `AGENTS.md` §1 & §4):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.41.0`.
  2. Run `python3 scripts/update_progression.py --check-step-stats-parity` and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  3. Update `docs/progression-analysis.md`, verify `docs/progression.html` and `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed progression artifacts (staging explicit paths only) before pushing `main` and `v0.41.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All `222` Active scenarios across `79` `.feature` files pass `100%` across `InProcess`, `CLI`, and `GUI`.
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**`0` `@ignore`**, **`0` `Not Yet Supported`**) before Phase 41 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `cargo deny check`
5. `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
6. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
7. `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
8. `cargo test --locked -p chip-gui --test docs_samples_parity --test ui_hygiene_guards --test workspace_polish --test gui_mcp_e2e`
9. All 3 BDD drivers + multi-seed parity, zero-`@ignore`, and step-stats gates:
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
10. Python progression telemetry & release dashboard verification:
    - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
    - `python3 scripts/update_progression.py --check-step-stats-parity`
    - `python3 scripts/update_progression.py --print-summary`
    - *(On release `v0.41.0`, before pushing `main` and the tag)* `python3 scripts/update_progression.py --update-html`, refresh `docs/progression-analysis.md`, re-verify `docs/progression.html` and `12/12` Python tests.
