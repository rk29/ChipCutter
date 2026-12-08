# Milestone p39-m5 Implementation Plan — Spec/Rules Sync, 3-Driver Multi-Seed Verification, & Phase 39 Release Gate

## Goal

Synchronize ChipCutter's authoritative BDD specification, authoring rules, codebase audit playbook, roadmap index, and Phase 39 overview with the shipped parameterized step template architecture and verified Phase 39 metrics, then execute the complete `AGENTS.md` §4 release gate—verifying **`201` Active BDD scenarios** (`574/574` three-driver parity, **`0` `@ignore`**, **`0` `Not Yet Supported`**) across `CHIP_BDD_SEEDS=3`, exact Rust↔Python `update_progression.py --check-step-stats-parity` agreement, zero Clippy/format/license issues, and full workspace test health.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-39-m5` / `../ChipCutter-wt-p39-m5`
- **Files:**
  - `specs/12-behavior-testing.md` — document the typed parameterized step template engine (`crates/chip-bdd/src/template.rs`), `{name:type}` grammar (`usize`/`u32`/`i32` + closed-set `StepParam` domain enums), inline optional plural `(s)` suffix syntax, deliberate exclusion of unconstrained `str`/`f64` wildcards and `Scenario Outline:`, static ambiguity and `unused_enum_variants` audits, `bdd-report --step-stats [--json]`, `scripts/update_progression.py --check-step-stats-parity`, and updated Phase 39 catalog counts (`201` Active scenarios across `74` `.feature` files; `574/574` 3-driver parity; verified template-aware reuse metrics)
  - `behavior/RULES.md` — update Rule 1 and Rule 4 guidance to document typed parameterized step templates (`{count:usize}` for behaviorally significant equivalence-class counts, closed-set domain `StepParam` enums, optional plural `(s)` suffixes, and the mechanical prohibition on arbitrary `str`/`f64` wildcards)
  - `CODEBASE_AUDIT_INSTRUCTIONS.md` — update Axis 2 (`crates/chip-bdd/` & `behavior/`) to include parameterized template health checks (`bdd-report --step-stats`, zero unused bindings, zero unused enum variants, no catch-all mega-enums, and `--check-step-stats-parity`)
  - `specs/10-roadmap.md` — update Phase 39 heading from `(Planned — p39-m1–p39-m5)` to `(Completed — p39-m1–p39-m5)` with final verified 2–3 sentence summary and metrics
  - `plans/p039-parameterized-bdd-templates/000-overview.md` — update Phase 39 status from `(Planned — p39-m1–p39-m5)` to `(Completed — p39-m1–p39-m5)` and record final verified milestone outcomes and metrics
  - `crates/chip-bdd/` — close any final multi-seed flake, doc-link drift, or Rule 4 negative assertion gap surfaced during the release gate
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification standards strictly green.
  - Zero `@ignore` scenarios, zero `Not Yet Supported` rows across all 3 BDD drivers, zero unused step bindings, and zero unused `StepParam` enum variants.
  - Byte-for-byte parity on all golden G-code snapshots and lossless `schema_version = 1/2/3` `.chip.toml` / `.chipz` loading.
  - Every relative Markdown link across `specs/10-roadmap.md`, `BACKLOG.md`, `specs/12-behavior-testing.md`, `behavior/RULES.md`, `CODEBASE_AUDIT_INSTRUCTIONS.md`, and `plans/p039-parameterized-bdd-templates/*.md` resolves cleanly.

---

## Proposed Changes

### 1. Specification, Rules, & Audit Playbook Synchronization
- Update `specs/12-behavior-testing.md` with:
  - Architecture diagram and section covering `template.rs` (`StepParam`, `StepArgs`, `{name:type}`, `(s)` pluralization, mechanical `str`/`f64` exclusion, static literal-vs-template and template-vs-template ambiguity checking, `unused_enum_variants`).
  - `bdd-report --step-stats [--json]` CLI documentation and `scripts/update_progression.py --check-step-stats-parity` parity workflow.
  - Phase 39 multi-driver parity scoreboard (`201` Active scenarios: `201/201` `InProcess`, `173/173` `CLI`, `200/200` `GUI`, `0` `@ignore`, `0` `Not Yet Supported`) and verified template-aware reuse metrics.
- Update `behavior/RULES.md` Rules 1 and 4 concisely so future scenario authors understand when to use typed parameterized templates vs. `GenCtx` generated values.
- Update `CODEBASE_AUDIT_INSTRUCTIONS.md` Axis 2 audit commands and health-snapshot table to reference `bdd-report --step-stats` and `update_progression.py --check-step-stats-parity`.
- Mark `plans/p039-parameterized-bdd-templates/000-overview.md` and `specs/10-roadmap.md` Phase 39 entry `Completed — p39-m1–p39-m5` with final verified counts.

### 2. Multi-Driver BDD, Template Telemetry, & Parity Audit
- Execute `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `201` Active scenarios, `574/574` executions passing, `0` `@ignore`, `0` `Not Yet Supported`.
- Execute `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json` and `python3 scripts/update_progression.py --check-step-stats-parity` and confirm exact parity plus achievement of all `p39-m4` reuse targets (`>= 20.0%` reuse, `>= 1.92×` ratio, `<= 535` unique canonical templates).
- Run `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`.

### 3. Full `AGENTS.md` §4 Release Gate
- Execute formatting, Clippy (default and `flatpak-portal`), `cargo deny check` (default and `flatpak-portal`), workspace unit/integration/hygiene/parity suites, and link-integrity checks across `specs/`, `plans/`, `behavior/`, and `BACKLOG.md` cleanly with zero warnings and zero failures.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate (all 3 incoming Phase 39 scenarios Active across applicable drivers):**
  - `behavior/gui/mcp_multi_agent_connections.feature` (3 scenarios; `InProcess` & `GUI`, `Not Applicable` on `CLI`; all 3 untagged in `p39-m2`):
    1. `Starting the local automation server reports zero active connections in the bottom status bar`
    2. `Connecting multiple concurrent automation agents updates the bottom status bar from singular to plural active connections`
    3. `Disconnecting connected automation agents decrements the active connection count back to listening`
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**0 `@ignore`**, **0 `Not Yet Supported`**) before Phase 39 is marked complete or released.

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
10. Python progression template unit tests & Rust↔Python parity gate:
    - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
    - `python3 scripts/update_progression.py --check-step-stats-parity`
    - `python3 scripts/update_progression.py --print-summary`
