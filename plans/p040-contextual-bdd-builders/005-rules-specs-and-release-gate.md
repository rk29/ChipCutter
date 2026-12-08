# Milestone p40-m5 Implementation Plan — Rules/Specs Sync, Multi-Seed Verification, & Phase 40 Release Gate

## Goal

Synchronize ChipCutter's BDD authoring rules, authoritative testing specification, roadmap index, Phase 40 overview, and codebase audit playbook with the shipped composable contextual `BddWorld` architecture, uniform `kebab-case` `StepParam` enforcement, and verified Phase 40 metrics, then execute the complete `AGENTS.md` §4 release gate—verifying `100%` three-driver parity across `CHIP_BDD_SEEDS=3` (`0` `@ignore`, `0` `Not Yet Supported`), exact Rust↔Python `update_progression.py --check-step-stats-parity` agreement, full workspace health, and (on release) the mandated progression dashboard update and verification sequence.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-40-m5` / `../ChipCutter-wt-p40-m5`
- **Files:**
  - `behavior/RULES.md` — codify all finalized Phase 40 authoring rules under Rules 1, 2, and 4:
    - Uniform lowercase ASCII `kebab-case` `StepParam` enum tokens (`[a-z0-9]+(-[a-z0-9]+)*`), mechanically enforced globally by `chip-bdd`
    - Implicit project initialization on root contextual steps (reserving `Given a new empty project` strictly for empty-project lifecycle scenarios) and `3D model` / `part model` phrasing unless `STEP`/`STL` file format is behaviorally significant
    - Soft authoring ceiling of `3–8` `Given`/`And` lines per scenario (preferring machinist-level domain modifiers and Rule 2 splits over low-level setter scripts)
    - Explicit contrasting modifiers (no omitted-default distinguishing on adjacent identical contextual operations, mechanically audited by `no_ambiguous_adjacent_contextual_ops`)
  - `specs/12-behavior-testing.md` — document `WorldCursor`, `ModelFeatures`, `OpContextParams`, `ContextSimPlan`, multi-model `CliDriver` materialization (`world.model_files`), strict global `kebab-case` `StepParam` validation, `no_ambiguous_adjacent_contextual_ops`, and final verified Phase 40 catalog/reuse scoreboard
  - `CODEBASE_AUDIT_INSTRUCTIONS.md` — update Axis 2 (`crates/chip-bdd/` & `behavior/`) health checks and metrics snapshot to include `WorldCursor` / `ContextSimPlan` hygiene (zero cross-module side-channel peeks in `setup_sim.rs`), strict `kebab-case` `StepParam` discipline, `no_ambiguous_adjacent_contextual_ops`, `bdd-report --step-stats`, and `update_progression.py --check-step-stats-parity`
  - `specs/10-roadmap.md` — update Phase 40 heading from `(Planned — p40-m1–p40-m5)` to `(Completed — p40-m1–p40-m5)` with final verified 2–3 sentence summary and metrics
  - `plans/p040-contextual-bdd-builders/000-overview.md` — update Phase 40 status from `(Planned — p40-m1–p40-m5)` to `(Completed — p40-m1–p40-m5)` and record final verified milestone outcomes and metrics
  - `crates/chip-bdd/` — close any final multi-seed flake, Clippy warning, or Rule 4 negative test gap surfaced during the release gate
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification standards strictly green.
  - Zero `@ignore` scenarios, zero `@disabled` scenarios, zero `Not Yet Supported` rows across all 3 BDD drivers, zero unused step bindings, zero unused `StepParam` enum variants, zero non-`kebab-case` `StepParam` variants, and zero ambiguous adjacent contextual operations.
  - Byte-for-byte parity on all golden G-code snapshots and lossless `schema_version = 1/2/3` `.chip.toml` / `.chipz` loading.
  - Every relative Markdown link across `specs/10-roadmap.md`, `BACKLOG.md`, `specs/12-behavior-testing.md`, `behavior/RULES.md`, `CODEBASE_AUDIT_INSTRUCTIONS.md`, and `plans/p040-contextual-bdd-builders/*.md` resolves cleanly.

---

## Proposed Changes

### 1. Rules, Spec, Audit Playbook, & Roadmap Synchronization
- Update `behavior/RULES.md` concisely so human and AI contributors follow the exact contextual authoring rules (uniform `kebab-case` tokens, implicit project init on root steps, `3D model` vs format-significant `STEP`/`STL`, `3–8` `Given`/`And` line soft ceiling, explicit contrasting modifiers, and Rule 1 equivalence-class discipline).
- Update `specs/12-behavior-testing.md` with the `WorldCursor` / `ModelFeatures` / `ContextSimPlan` architecture, multi-model `CliDriver` materialization contract, strict `kebab-case` enforcement, `no_ambiguous_adjacent_contextual_ops` audit, and final Phase 40 3-driver + step-stats scoreboard.
- Update `CODEBASE_AUDIT_INSTRUCTIONS.md` Axis 2 audit checks and baseline health snapshot.
- Update `plans/p040-contextual-bdd-builders/000-overview.md` and `specs/10-roadmap.md` to `Completed — p40-m1–p40-m5` with final verified metrics.

### 2. Multi-Seed 3-Driver BDD & Step-Stats Verification
- Run `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `100%` passing across all 3 drivers with `0` `@ignore` and `0` `Not Yet Supported`.
- Run `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json` and `python3 scripts/update_progression.py --check-step-stats-parity`, confirming exact Rust↔Python parity and achievement of every Phase 40 target (`single-use Givens <= 60`, `template_reuse_pct >= 26.0%`, `template_reuse_ratio >= 2.40×`, `0` unused bindings, `0` unused variants, `0` non-`kebab-case` variants).
- Run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`.

### 3. Full `AGENTS.md` §4 Release Gate & Release Progression Dashboard Sequence
- Execute formatting, Clippy (default and `flatpak-portal`), `cargo deny check` (default and `flatpak-portal`), full workspace tests, CLI/GUI parity and hygiene suites, and relative Markdown link-integrity checks.
- **When cutting release `v0.40.0` (per `AGENTS.md` §1 & §4, after tagging `v0.40.0` and before pushing `main` and the tag):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.40.0`.
  2. Run `python3 scripts/update_progression.py --check-step-stats-parity` and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  3. Update `docs/progression-analysis.md` with the verified Phase 40 trajectory analysis, verify `docs/progression.html` and `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed progression artifacts (staging explicit paths only) before pushing `main` and `v0.40.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All Active scenarios (`>= 202` across `74` `.feature` files; `0` dropped behaviors) pass `100%` across `InProcess`, `CLI`, and `GUI`.
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**`0` `@ignore`**, **`0` `Not Yet Supported`**) before Phase 40 is marked complete or released.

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
9. All 3 BDD drivers + parity, zero-`@ignore`, and step-stats gates:
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
10. Python progression telemetry & release dashboard verification:
    - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
    - `python3 scripts/update_progression.py --check-step-stats-parity`
    - `python3 scripts/update_progression.py --print-summary`
    - *(On release `v0.40.0`, before pushing `main` and the tag)* `python3 scripts/update_progression.py --update-html`, refresh `docs/progression-analysis.md`, re-verify `docs/progression.html` and the Python unit suite.
