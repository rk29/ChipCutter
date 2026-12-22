[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m6 — 4-Driver BDD Parity, Coverage Refresh, Spec Sync, & Release Gate

## Goal

Wire and untag all **`17` incoming Phase 49 `@ignore` scenarios** across all 3 new `.feature` files (`behavior/cam/tapered_cutter_geometry_and_imports.feature`, `behavior/simulation/tapered_cutter_stock_simulation.feature`, `behavior/gui/tapered_cutter_visuals_and_editors.feature`) with 100% 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`), add deterministic negative-assertion unit tests for every new or modified `Then` verifier, maintain **`17/17` `honesty_guards`** at **`0` allowlists**, refresh live 4-backend LLVM coverage and progression artifacts, synchronize all affected specification documents, and pass the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` release gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m6` / `../ChipCutter-wt-p49-m6` (**Wave 3** — final convergence milestone after Wave 2 lands)
- **Crates & Files Owned:**
  - **Incoming Phase 49 `.feature` Files (Untag `@ignore` -> Active):**
    - `behavior/cam/tapered_cutter_geometry_and_imports.feature` (`8` expanded scenarios: tapered ball creation/validation, 3 single-fault validation rejections, 2 Fusion 360 tapered/engraving import rows, 3D surface finishing steep-wall protection, Makera Carvera `20°` V-bit + `5°` tapered ball built-in catalog check).
    - `behavior/simulation/tapered_cutter_stock_simulation.feature` (`6` expanded scenarios: 4-row `{narrow-v-bit, tapered-ball-nose} × {top-down-25d, volumetric-3d}` theoretical groove-width & CPU/GPU parity matrix, standalone G-code backplot tapered-ball header preservation, 4th-axis rotary CPU/GPU tapered-ball parity).
    - `behavior/gui/tapered_cutter_visuals_and_editors.feature` (`3` expanded scenarios: Tool Library `TaperedBallEndmill` creation & 10-frame stability, narrow engraving bit 2D schematic & 3D mesh `<= 0.01 mm` parity, Backplot Inspector tapered-ball override & 10-frame stability).
  - **`crates/chip-bdd/`:**
    - Add cohesive typed `StepParam` variants/enums (strictly lowercase ASCII `kebab-case`, `>= 2` variants, `<= 50%` single-use above 8 variants) and clean reusable step bindings routed strictly through `BddDriver` (zero `.project_mut()` / `.global_tools_mut()` / driver-bypass shortcuts; honest `NotApplicableToDriver` on `@gui`-only scenarios).
    - Wire real rendered `egui` widget/event interactions inside `GuiDriver` for Tool Library `TaperedBallEndmill` / angle editing and Backplot Inspector overrides, plus real CLI subprocess (`tools add/edit/import-fusion`, `verify-gcode`, `simulate`) and MCP JSON-RPC (`tools_manage`, `verify_gcode`, `simulate`) invocations in `CliDriver` and `McpDriver`.
    - Add dedicated deterministic negative-assertion unit tests (`crates/chip-bdd/src/p49_negative_tests.rs`) proving every new or modified `Then` verification helper fails cleanly on missing, inverted, or out-of-tolerance state (per `behavior/RULES.md`).
    - Verify `crates/chip-bdd/tests/honesty_guards/` passes **`17 / 17`** with **`0` allowlists**, zero new `try_*` interceptors, zero unused bindings/variants, and every `.rs` file strictly `<= 2,500` LOC.
  - **Live 4-Backend LLVM Coverage & Progression Refresh:**
    - Run `scripts/bdd_coverage.py --update-ledger` (with `RAYON_NUM_THREADS=1`, `WGPU_BACKEND=vulkan`, `5/5` exact deduplication proofs, `0` double-counting) to record Phase 49's live 4-backend LLVM coverage in `docs/bdd-coverage.json`.
    - Update `scripts/update_progression.py` (registering `p49-m1`–`p49-m6`) and regenerate `docs/progression.html` and `docs/progression-analysis.md`; verify `--check-step-stats-parity` and `--check-coverage-ledger`.
  - **Specification & Overview Synchronization:**
    - Sync every affected spec with Phase 49's unified tapered cutter architecture:
      - `specs/04-tools-and-feeds.md` (`CutterGeometry::TaperedBallEndmill`, `CutterEnvelopeShape::TaperedBall`, reconciled `Conical`, `revolved_profile()`, Fusion 360 fixes, Carvera `T27`/`T28`)
      - `specs/05-cam-strategies.md` (`SurfaceCutterShape::TaperedBall`, cusp stepover, `deburr3d`, `machinability_physics`, `reach_analysis`)
      - `specs/06-simulation-and-verification.md` (`SHAPE_TAPERED_BALL = 9`, 6-backend CPU/GPU parity, groove-width metrology, standalone backplot tapered headers)
      - `specs/07-post-processor.md` (enriched tool-table header comments for tapered cutters)
      - `specs/08-gui-architecture.md` (unified 2D/3D `revolved_profile()` rendering & inspector controls)
      - `specs/09-cli-and-file-formats.md` (`tools add/edit` tapered flags & `tapered_ball_endmill` serde contract)
      - `specs/10-roadmap.md` (mark Phase 49 `Completed — p49-m1–p49-m6` with verified metrics)
      - `specs/12-behavior-testing.md` (updated Active scenario counts & Phase 49 coverage notes)
      - `specs/13-mcp-automation.md` (`tools_manage` & `verify_gcode` tapered parameters)
      - `plans/p049-unified-tapered-cutter-geometry/000-overview.md` (record verified Phase 49 results & check off all Phase Exit Criteria)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands (`AGENTS.md` §4 Full Release Gate)

```bash
# 1. Workspace format, clippy, deny, & unit/integration tests
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check --features flatpak-portal
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity

# 2. Honesty guards, meta-audits, & negative-assertion unit tests
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test honesty_guards -- --test-threads=1
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined \
  no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops --test-threads=1
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib

# 3. Full 4-driver BDD parity across 3 seeds (0 failed, 0 @ignore, 0 @disabled, 0 NYS)
WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo run --locked --release -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported

# 4. Live 4-backend LLVM coverage & progression parity checks
WGPU_BACKEND=vulkan RAYON_NUM_THREADS=1 python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
```
