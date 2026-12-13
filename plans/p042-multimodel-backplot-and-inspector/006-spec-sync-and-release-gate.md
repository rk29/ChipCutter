# Milestone p42-m6 Implementation Plan — Spec Sync, Docgen & Skill Parity, & Phase 42 Release Gate

## Goal

Synchronize all affected ChipCutter subsystem specifications (`specs/01`–`03`, `06`–`10`, `12`–`13`), top-level repository documentation (`README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`), Phase 42 overview (`plans/p042-multimodel-backplot-and-inspector/000-overview.md`), generated CLI reference (`docs/cli-reference.{md,html}`), and agent CLI skill (`skills/chipcutter-cli/`) with everything shipped in `p42-m1`–`p42-m5`, then execute the complete `AGENTS.md` §4 verification and release gate—confirming `100%` three-driver BDD parity across `CHIP_BDD_SEEDS=3` (`240` Active scenarios across `83` `.feature` files, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), zero edits to the `79` pre-existing `.feature` files (Rule 5), `<= 2,500` LOC file hygiene, exact Rust↔Python step-stats parity, and full workspace health.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m6` / `../ChipCutter-wt-p42-m6`
- **Files:**
  - **Subsystem Specification Synchronization Matrix:**

| Spec / Doc File | Required Phase 42 Updates |
|---|---|
| `specs/01-architecture.md` | Add `chip-gcode` to the 21-crate Cargo Workspace Layout and Layer 4 Mermaid DAG (peer of `chip-post`, strictly UI-agnostic, depending only on `chip-cl`, `chip-math`, `chip-tools`, `serde`, `thiserror`), and update `chip-project` / `chip-cli` / `chip-mcp` / `chip-gui` summaries. |
| `specs/02-cad-selection.md` | Document multi-body STEP assembly & rigid placement extraction, multi-model composition (`CadDocument` multi-model / multi-body loading), and `SelectionBinding.model_id` binding & reload rematching semantics. |
| `specs/03-setups-wcs.md` | Document `SetupPartPlacement` (per-Setup part selection and rigid placement), union stock bounding & WCS anchoring across multiple placed parts, and the multi-part stock carryover warning. |
| `specs/06-simulation.md` | Document signed winding-number multi-body Tri-Dexel target rasterization, standalone G-code backplot & 6-rule verification (`chip-gcode` + `chip-project::backplot`), and `source_line` / `source_gcode` / `part_name` provenance across `MotionSpan`, `ScrubSnapshot`, and `SimDiagnostic`. |
| `specs/07-post-processor.md` | Document the `chip-gcode` round-trip backplot parser boundary, supported RS274NGC/GRBL/LinuxCNC/Fanuc/Haas dialect contract, structured header extraction, and safety-first unsupported-code diagnostic policy. |
| `specs/08-ui-viewport.md` | Document Model Properties inspector cleanup (removing the legacy model-level Orientation & Placement panel in favor of Setup-scoped placement), Setup Parts list & 3D Transform Gizmo, and Standalone G-Code Backplot workspace mode (`WorkspaceMode::GCodeBackplot`) with live line sync, click-line-to-scrub `[G-Code Preview]`, and line-linked `[Diagnostics]`. |
| `specs/09-persistence-cli.md` | Document multi-model `.chip.toml` / `.chipz` persistence (`SetupPartPlacement`, multi-model asset entries, backward-compatible schema migration), new/extended multi-model CLI commands, and the `chipcutter verify-gcode` subcommand contract. |
| `specs/10-roadmap.md` | Update the Phase 42 entry from `(Planned — p42-m1–p42-m6)` to `(Completed — p42-m1–p42-m6)` with a concise 2–3 sentence verified summary recording final crate, scenario, and parity numbers. |
| `specs/12-behavior-testing.md` | Update the Phase 42 BDD catalog scoreboard (`83` `.feature` files, `240` Active scenarios, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`, 3-driver parity counts, and verified step-stats reuse metrics) and document the 4 new Phase 42 feature files. |
| `specs/13-mcp-automation.md` | Document updated MCP schemas for multi-model/part placement tools, the new `verify_gcode` core tool (including conditional write-gating), the `gui_open_gcode_backplot` live GUI tool and `chipcutter://gui/state` backplot fields, plus updated CLI docgen and agent skill parity counts. |
| `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md` | Refresh crate count (`21` crates including `chip-gcode`), feature highlights (multi-model & multi-body STEP placement, standalone G-code backplot & 6-rule verification, `chipcutter verify-gcode`), and architecture diagrams/tables. |
| `plans/p042-multimodel-backplot-and-inspector/000-overview.md` | Mark status `(Completed — p42-m1–p42-m6)`, check off all phase exit criteria, and record verified Phase 42 metrics. |

  - **Generated CLI Reference & Agent Skill:**
    - `docs/cli-reference.md` and `docs/cli-reference.html` — regenerate via `cargo run --locked -p chip-cli --example generate_cli_docs`.
    - `skills/chipcutter-cli/` — update CLI command references, flags, and examples for multi-model/part-placement commands and `chipcutter verify-gcode`, passing `cli_docs_parity` and `cli_skill_parity`.
  - **Final Audit Fixes (if any surfaced by gate):**
    - `crates/chip-bdd/` or any touched Phase 42 crate — resolve any multi-seed flake, Clippy warning, link break, or `> 2,500` LOC file split surfaced during the release gate.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - All `AGENTS.md` §2 architectural invariants and §4 verification standards strictly green.
  - Zero `@ignore` scenarios, zero `@disabled` scenarios, zero `Not Yet Supported` rows across all 3 BDD drivers (`CHIP_BDD_SEEDS=3`), zero unused bindings, zero unused `StepParam` enum variants, zero non-`kebab-case` variants, and zero ambiguous adjacent contextual operations.
  - **Rule 5 Audit:** All `79` pre-existing `.feature` files remain completely unmodified (`git diff` against pre-Phase-42 baseline shows only the `4` new Phase 42 `.feature` files added).
  - **Modularity Ceiling:** Every new or touched `.rs` source file stays strictly `<= 2,500` LOC (`CODEBASE_AUDIT_INSTRUCTIONS.md`).
  - Zero broken relative Markdown links across `specs/*.md`, `plans/p042-multimodel-backplot-and-inspector/*.md`, `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, and `BACKLOG.md`.

---

## Proposed Changes

### 1. Specification, Architecture, & Top-Level Documentation Sync
- Update all `10` subsystem specs in the matrix above (`specs/01`, `02`, `03`, `06`, `07`, `08`, `09`, `10`, `12`, `13`) concisely and accurately to match the shipped implementations from `p42-m1`–`p42-m5`.
- Refresh `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, and `plans/p042-multimodel-backplot-and-inspector/000-overview.md` with verified crate counts (`21`), CLI/MCP counts, and BDD metrics.
- Run a relative Markdown link-integrity verification pass across `specs/*.md`, `plans/p042-multimodel-backplot-and-inspector/*.md`, `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, and `BACKLOG.md` confirming every link resolves to an existing file.

### 2. CLI Docgen & `chipcutter-cli` Agent Skill Synchronization
- Regenerate `docs/cli-reference.md` and `docs/cli-reference.html` with `cargo run --locked -p chip-cli --example generate_cli_docs`.
- Update `skills/chipcutter-cli/` with accurate usage examples and flags for multi-model/multi-part Setup workflows and `chipcutter verify-gcode`.
- Verify `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity` passes cleanly.

### 3. Multi-Seed 3-Driver BDD, LOC Ceiling, & Rule 5 Pre-Existing Feature Audit
- Run `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `100%` passing across `InProcess`, `CLI`, and `GUI` (`240` Active scenarios across `83` `.feature` files, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`).
- Run `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats --json`, `python3 scripts/update_progression.py --check-step-stats-parity`, and `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`.
- Audit line counts across all new and modified `.rs` files in `crates/` confirming every file respects the `<= 2,500` LOC ceiling.
- Audit `git diff <phase-42-base>..HEAD -- behavior/` confirming **zero** modifications to any of the `79` pre-existing `.feature` files (strictly additive `4` new Phase 42 `.feature` files only, honoring `behavior/RULES.md` Rule 5).

### 4. Full `AGENTS.md` §4 Release Gate & Release `v0.42.0` Progression Sequence
- Execute the entire verification checklist below.
- **When cutting release `v0.42.0` (only when explicitly requested by the user, after tagging `v0.42.0` and before pushing `main` and the tag, per `AGENTS.md` §1 & §4):**
  1. Synchronize version metadata (`Cargo.toml`, `crates/chip-bdd/Cargo.toml`, `Cargo.lock`, `docs/index.html`, `docs/cli-reference.{md,html}`, golden G-code header comments in `crates/chip-cli/tests/golden/`, and `packaging/flatpak/io.github.rk29.ChipCutter.metainfo.xml`) and create annotated tag `v0.42.0`.
  2. Run `python3 scripts/update_progression.py --check-step-stats-parity` and `python3 scripts/update_progression.py --update-html` (monotonically refreshing `docs/token-usage.json` and `docs/progression.html`).
  3. Update `docs/progression-analysis.md`, verify `docs/progression.html` and `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`, and commit the refreshed progression artifacts (staging explicit paths only) before pushing `main` and `v0.42.0`.

---

## BDD Scenarios Planned

- **Zero `@ignore` Verification Gate:**
  - All `240` Active scenarios across `83` `.feature` files (`79` pre-existing + `4` new Phase 42 feature files: `model_inspector_setup_scope.feature` [`2`], `multi_body_step_parts.feature` [`4`], `multi_model_shared_stock.feature` [`5`], `standalone_gcode_backplot.feature` [`7`]) pass `100%` across `InProcess`, `CLI`, and `GUI` over `CHIP_BDD_SEEDS=3`.
- **Hard Gate:** `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` must exit `0` (**`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`**) before Phase 42 is marked complete or released.

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `cargo deny check`
5. `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
6. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
7. `cargo run --locked -p chip-cli --example generate_cli_docs` followed by `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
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
11. Documentation, hygiene, & Rule 5 audits:
    - Verify relative Markdown link integrity across `specs/*.md`, `plans/p042-multimodel-backplot-and-inspector/*.md`, `README.md`, `ARCHITECTURE.md`, `DEVELOPMENT.md`, and `BACKLOG.md`.
    - Verify every new/touched `.rs` file in `crates/` is `<= 2,500` LOC.
    - Verify `git diff <phase-42-base>..HEAD -- behavior/` touches zero of the `79` pre-existing `.feature` files.
    - *(On release `v0.42.0`, before pushing `main` and the tag)* `python3 scripts/update_progression.py --update-html`, refresh `docs/progression-analysis.md`, re-verify `docs/progression.html` and the Python unit test suite.
