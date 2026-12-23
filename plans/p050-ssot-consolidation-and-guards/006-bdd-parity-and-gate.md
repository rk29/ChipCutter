[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m6 — 4-Driver BDD Parity, Coverage & Step-Graph Refresh, Spec Sync, & Release Gate

## Goal

Wire and untag all **`36` incoming Phase 50 `@ignore` regression scenarios** across all 5 new `.feature` files with 100% 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`), add deterministic negative-assertion unit tests for every new or modified `Then` verifier in `crates/chip-bdd/src/p50_negative_tests.rs`, ratify **`17 / 17` `honesty_guards`** at **`0` allowlists**, refresh live 4-backend LLVM coverage (`docs/bdd-coverage.json`), progression reports (`docs/progression.html`, `docs/progression-analysis.md`), and the interactive BDD Step Graph (`docs/bdd-step-graph.html` with `--check`), synchronize all affected specifications and overview docs, and pass the complete `AGENTS.md` §4 `CHIP_BDD_SEEDS=3` gate.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m6` / `../ChipCutter-wt-p50-m6` (**Wave 3** — final convergence milestone after Wave 2 merges)
- **Crates & Files Owned:**
  - **Incoming Phase 50 `.feature` Files (Untag `@ignore` -> Active):**
    - [`behavior/simulation/tool_holder_envelope_parity.feature`](../../behavior/simulation/tool_holder_envelope_parity.feature) (`5` expanded scenarios: 3-row CPU/GPU upper-holder cone collision matrix across `top-down-25d`/`volumetric-3d`/`rotary-cylindrical`, oriented `3+1` collision beyond `40 mm` above stickout, GUI 3D cutter mesh & 2D schematic holder/stickout `<= 0.01 mm` parity + 10-frame layout stability).
    - [`behavior/post/gcode_header_roundtrip_parity.feature`](../../behavior/post/gcode_header_roundtrip_parity.feature) (`6` expanded scenarios: 4-row post-to-backplot round-trip across `thread-mill`/`lollipop-cutter`/`slot-mill`/`dovetail-cutter`, inch program stock & safe-Z round-trip without double-scaling, fixture-plate datum-pin single `"WCS Zero:"` header preservation).
    - [`behavior/setups/placement_and_rotary_bounds_parity.feature`](../../behavior/setups/placement_and_rotary_bounds_parity.feature) (`3` expanded scenarios: explicit-placement new-part exclusion parity, mirrored patterned part 3D gizmo pivot & picker AABB parity, square-stock rotary Heights `R_max` circumscribed corner radius readout + 10-frame stability).
    - [`behavior/cam/cutter_defaults_and_parser_parity.feature`](../../behavior/cam/cutter_defaults_and_parser_parity.feature) (`18` expanded scenarios: 6-row default cutter creation parity, micro bull-nose corner-radius validity, 7-row operation `stepover` persistence parity, 4-row single-fault invalid parameter rejection matrix).
    - [`behavior/project/catalog_limits_and_workholding_parity.feature`](../../behavior/project/catalog_limits_and_workholding_parity.feature) (`4` expanded scenarios: sample catalog slug/alias parity, project-vs-backplot machine travel & spindle limit diagnostic parity, duplicated 1-2-3 setup block X-offset parity, out-of-range fixture-plate clamp overhang rejection).
  - **`crates/chip-bdd/`:**
    - Add modular Phase 50 driver/step/param files (`driver/p50_types.rs`, `driver/{in_process,cli,gui,mcp}/p50_ops.rs`, `steps/params/p50_params.rs`, `steps/p50_ssot_parity.rs`, `steps/gui/p50_ssot_ui.rs`) keeping every `.rs` file strictly `<= 2,500` LOC (preferring `< 1,500` LOC).
    - Route every step strictly through `world.driver` (`BddDriver` trait methods), driving real rendered `egui` widgets/events under `GuiDriver`, real CLI subprocess invocations under `CliDriver`, and real MCP JSON-RPC calls under `McpDriver`, with honest `NotApplicableToDriver` on `@gui`-only scenarios and zero `.project_mut()` / `.global_tools_mut()` / driver-bypass shortcuts.
    - Keep `StepParam` enums cohesive, strictly lowercase ASCII `kebab-case`, `>= 2` variants, and `<= 50%` single-use above `8` variants; zero new `fn try_*` interceptors; zero unused bindings or variants.
    - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p50_negative_tests.rs` proving every new or modified `Then` verification helper fails on missing, inverted, double-scaled, misclassified, or out-of-tolerance state (per `behavior/RULES.md`).
    - Verify `crates/chip-bdd/tests/honesty_guards/` passes **`17 / 17`** with **`0` allowlists**.
  - **Live 4-Backend LLVM Coverage, Progression, & BDD Step Graph Refresh:**
    - Run `scripts/bdd_coverage.py --update-ledger` (`WGPU_BACKEND=vulkan`, `RAYON_NUM_THREADS=1`, `5/5` exact deduplication proofs, `0` double-counting) to record Phase 50's live 4-backend LLVM coverage in `docs/bdd-coverage.json`.
    - Register `p50-m1`–`p50-m6` in `scripts/update_progression.py`, regenerate `docs/progression.html` and `docs/progression-analysis.md`, and verify `--check-step-stats-parity` and `--check-coverage-ledger`.
    - Regenerate `docs/bdd-step-graph.html` from `bdd-report --catalog-json` via `scripts/generate_bdd_step_graph.py` and verify `--check` parity (per `specs/14-bdd-step-graph.md`).
  - **Specification & Plan Synchronization:**
    - Sync affected specifications with Phase 50's consolidated SSOT contracts:
      - `specs/04-tool-library.md` (`HolderProfile`, `revolved_assembly_profile()`, `CutterKind::from_slug`, `CutterGeometry::default_for_kind`, canonical clamp constants)
      - `specs/05-operations.md` (`OperationKind::parse_slug`, `StrategyParams::set_stepover`, `BoxAnchor27::parse`, `HeightSpec::parse`, `ResolvedRotaryConfig::resolve_radial_bounds`, `FixtureBody::validate_params`/`offset_for_duplicate`)
      - `specs/06-simulation.md` (`GpuToolProfile` 80-byte `HolderProfile` layout, 6-backend upper-holder cone/body & unbounded oriented holder parity)
      - `specs/07-post-processor.md` (`chip-cl::header_schema`, 11-variant `HeaderCutterKind`, unit-safe inch parsing, single deduplicated `"WCS Zero:"` header)
      - `specs/08-ui-viewport.md` (zero duplicated GUI placement/AABB helpers, canonical 3D/2D holder visuals, `chip_demos::SampleId` gallery, square-stock rotary Heights readout)
      - `specs/09-persistence-cli.md` (shared domain parsers, `SampleCatalog::tutorial_slugs()`, unified `MachineDefinition` limit checks)
      - `specs/10-roadmap.md` (mark Phase 50 `Completed — p50-m1–p50-m6` with verified metrics)
      - `specs/12-behavior-testing.md` (updated `1,368` Active scenario counts across `139` `.feature` files & Phase 50 coverage summary)
      - `specs/13-mcp-automation.md` (CLI/MCP 100% parser & cutter-default parity)
      - `specs/14-bdd-step-graph.md` (updated step-graph metrics if referenced)
      - `plans/p050-ssot-consolidation-and-guards/000-overview.md` (record verified results & check off all Phase Exit Criteria)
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

# 4. Live 4-backend LLVM coverage, progression, & BDD step-graph parity checks
WGPU_BACKEND=vulkan RAYON_NUM_THREADS=1 python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/generate_bdd_step_graph.py --check
```
