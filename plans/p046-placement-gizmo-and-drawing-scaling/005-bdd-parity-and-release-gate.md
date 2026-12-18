# Milestone p46-m5 Implementation Plan — 4-Driver BDD Parity, Honesty Guards, Coverage Refresh, & Release Gate

## Goal

Promote all **`16` incoming `@ignore` scenarios** across the **`4` new `.feature` files** to `100%` Active 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`), pair every new `Then` assertion helper with Rule 4 negative unit tests, verify `honesty_guards.rs` (`8/8` passing, zero allowlist additions, Rules 1–9), refresh live 4-backend LLVM coverage (`docs/bdd-coverage.json`, confirming `20/20` crates `>= 80.0%`) and `docs/progression.html`, synchronize subsystem specifications, and pass the complete `AGENTS.md` §4 verification and release gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-46-m5` / `../ChipCutter-wt-p46-m5` (converges after Wave 1 `p46-m1`/`p46-m2` and Wave 2 `p46-m3`/`p46-m4` land)
- **Crates & Files Owned:**
  - `crates/chip-bdd/src/`:
    - `driver/{mod.rs, in_process/, cli/, gui/, mcp/}` — add clean, atomic `BddDriver` methods for multi-model arrangement/alignment and 2D drawing group scaling/transform (never bypassing `world.driver` or adding hand-rolled `match world.driver_kind` switches in `steps/`).
    - `steps/` & `steps/params/` — wire clean parameterized `kebab-case` steps (with zero macro-enum bloat, zero `fn try_*` side-channels, and Rule 4 negative assertion unit tests for every new `Then` helper).
  - `behavior/` (`4` incoming `.feature` files, `16` scenarios total — **zero edits** to the `122` pre-existing `.feature` files):
    1. `behavior/setups/multi_model_arrangement_and_pose_parity.feature` (`4` scenarios) — untag `@ignore`
    2. `behavior/sketches/drawing_group_scaling_and_transform.feature` (`5` scenarios) — untag `@ignore`
    3. `behavior/gui/viewport_transform_gizmo_and_placement.feature` (`4` scenarios, `@gui`) — untag `@ignore`
    4. `behavior/gui/drawing_group_scaling_ui.feature` (`3` scenarios, `@gui`) — untag `@ignore`
  - Specifications, Coverage, & Progression Docs:
    - `specs/03-setups-wcs.md`, `specs/08-ui-viewport.md`, `specs/10-roadmap.md`, `specs/11-sketches-vectors.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`
    - `docs/bdd-coverage.json`, `docs/progression.html`, `docs/progression-analysis.md`
    - `plans/p046-placement-gizmo-and-drawing-scaling/000-overview.md` (mark `Completed` and check off Phase Exit Criteria)
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Zero edits to the `122` pre-existing `.feature` files (`behavior/RULES.md` Rule 5).
  - `crates/chip-bdd/tests/honesty_guards.rs` passes `8/8` with zero allowlist additions (`0` `fn try_*` regressions, `0` macro-enum extensions, `0` `world.driver` bypasses, `0` Rule 7 `app.project_mut()` shortcuts).
  - All `20/20` non-BDD workspace crates remain `>= 80.0%` combined behavior-test-only LLVM line coverage with `5/5` mathematical deduplication proofs passing (`0` double-counting).
  - Zero production files `> 2,500` LOC.

---

## Proposed Execution Steps

### 1. Clean `BddDriver` Primitives & 4-Driver Step Wiring (`crates/chip-bdd`)

1. Add atomic `BddDriver` methods for:
   - Multi-model / multi-body arrangement (`LinearX`, `GridXY`, `gap_mm`, `max_row_width_mm`, `ground_z`) and part-to-part alignment (`Bottoms`, `Tops`, `CenterX`, `CenterY`), implemented in `InProcess` (`chip_project::arrange_setup_parts` / `align_setup_parts`), `CLI` (`chipcutter setup arrange-parts` / `align-parts`), `GUI` (`SetupInspector` / `PartPlacementsCard` widgets), and `MCP` (`setup_arrange_parts` + pose tools).
   - 2D drawing group scaling & transformation (`SketchTransform2D`, `fit_width_mm`, `fit_height_mm`, `center_origin`, `rotation_deg`, `dx`, `dy`), implemented in `InProcess` (`SketchLayer::transform_entities`), `CLI` (`chipcutter sketch transform` / `sketch import-2d`), `GUI` (`VectorImportModalState` & `SketchInspector` Group Transform card), and `MCP` (`cad_import_2d` / `sketch_manage`).
   - GUI-only (`@gui`) viewport gizmo drags (`TranslateXZ`, `TranslateYZ`, `PartGizmoPivotMode`, live HUD delta readout, `G`/`R`/`Esc` single-model shortcuts) and modal/inspector stability checks.
2. Pair every new `Then` assertion helper with deterministic `#[cfg(test)]` Rule 4 negative unit tests.
3. Remove `@ignore` from all `16` scenarios across the `4` new `.feature` files.

### 2. Honesty Guards & 4-Driver Parity Verification

- Run `cargo test --locked -p chip-bdd --test honesty_guards` (`8/8` passing).
- Run `cargo test --locked -p chip-bdd --lib` and `--test behavior_scenarios`.
- Run `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored` and confirm `485` Active scenarios (`126` `.feature` files, `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`).

### 3. Live 4-Backend LLVM Coverage & Progression Refresh

- Run `python3 scripts/bdd_coverage.py --update-ledger` across all 4 backends (`in-process`, `cli`, `gui`, `mcp`).
- Verify `python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json` (`5/5` proofs passing, `20/20` crates `>= 80.0%` combined line coverage).
- Run `python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger` and `python3 scripts/update_progression.py --update-html`, and update `docs/progression-analysis.md`.

### 4. Spec Sync & Full `AGENTS.md` §4 Release Gate

- Synchronize `specs/03-setups-wcs.md`, `specs/08-ui-viewport.md`, `specs/10-roadmap.md`, `specs/11-sketches-vectors.md`, `specs/12-behavior-testing.md`, `specs/13-mcp-automation.md`, and `plans/p046-placement-gizmo-and-drawing-scaling/000-overview.md`.
- Pass every `AGENTS.md` §4 check:
  - `cargo fmt --all -- --check`
  - `cargo clippy --locked --workspace --all-targets -- -D warnings`
  - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
  - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
  - `python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v`
  - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
