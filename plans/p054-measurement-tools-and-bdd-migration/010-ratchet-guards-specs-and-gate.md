[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m10 — Harness-Bypass Ratchet, Encapsulation Extension, Negative Tests, Specs, & Convergence Gate

**Wave:** 5 *(Convergence — runs after Wave 4 `p54-m6`–`p54-m9` merge onto the Phase 54 branch)*
**Branch / Worktree:** `phase-54-m10` / `../ChipCutter-wt-p54-m10`

---

## 1. Goal

Permanently lock Phase 54's architectural and behavioral-honesty gains behind automated CI ratchet guards—extending `command_encapsulation_guard.rs` (zero duplicated simulated-stock probers + tightened `chip-gui` `legacy_doc_and_history_mut <= 105` ceiling), adding `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` locking internal-peeking geometric/simulation BDD `Then` verifiers and `sim_plan.probe_rays` to **`0`**, adding deterministic negative-assertion unit tests in `crates/chip-bdd/src/p54_negative_tests.rs`, synchronizing all affected specifications, refreshing progression & step-graph artifacts, and passing the full streamlined single-pass verification gate.

---

## 2. Scope & Ownership

- **Extended Command & Query Encapsulation Guard (`crates/chip-project/tests/command_encapsulation_guard.rs`):**
  1. Tighten `chip-gui`'s locked `legacy_doc_and_history_mut` ceiling from `106` down to **`105`** (reflecting `measure_controller.rs:282`'s migration onto `ProjectCommand::SetOperationBottomHeightWcs`), keeping zero slack across all three front-end crates (`chip-gui`, `chip-cli`, `chip-mcp`).
  2. Add a permanent static check asserting **zero duplicated simulated-stock probers** outside `crates/chip-stock/` & `crates/chip-sim/` (forbidding re-introduction of ad-hoc ray-probe / tab-bridge / rotary-U-zone prober loops inside `chip-gui`, `chip-cli`, `chip-mcp`, or `chip-bdd`).

- **New BDD Harness-Bypass Ratchet Guard (`crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs`, *NEW*, registered in `honesty_guards/main.rs` -> `18 / 18` Guards at `0` Allowlists):**
  - Mechanically scans `crates/chip-bdd/src/steps/` (excluding `#[cfg(test)]`) and asserts **`0` occurrences** of internal-peeking geometric/simulation verification bypasses inside `Then` handlers:
    1. Zero `sim_plan.probe_rays`, `sim_plan.verify_tabs`, `sim_plan.rotary_u_zones`, or `in_process_verify_tabs` references anywhere in `crates/chip-bdd/src/`.
    2. Zero direct geometric/simulation internal struct peeks inside `steps/` `Then` verifiers (`world.sim_results`, `final_stock.sample_stock_z`, `final_stock.ray_intersect`, `world.toolpath_cache.get_for_operation`, `.segments_wcs`, `world.cad_doc.aabb_mm`, `setup.resolve_with_sketches`, `sketch.exact_aabb`, `CutterGeometry::radius_at_z`), with a strict zero-stale allowlist (`0` entries for all migrated geometric/sim domains; reports exact counts for any remaining orthogonal non-measurement harness mechanisms tracked for future phases).

- **Deterministic Negative-Assertion Unit Tests (`crates/chip-bdd/src/p54_negative_tests.rs`, *NEW*):**
  - Per the negative-assertion unit test requirement in [`behavior/RULES.md`](../../behavior/RULES.md), add deterministic unit tests proving every new and refactored quantitative & measurement `Then` verifier fails cleanly on defective, inverted, out-of-range, or missing state across all `6` measurement tools and all quantitative comparison operators (`<`, `<=`, `>`, `>=`, `between`, single-fault error rejection, and `SetOperationBottomHeightWcs` Undo).

- **Single-Pass Coverage, Progression, Step-Graph, & Specification Sync:**
  - Confirm **zero edits** to all `143` pre-existing `.feature` files (contract stability verified via `git diff`).
  - Run single-pass `python3 scripts/bdd_coverage.py --update-ledger` (seed-0 4-driver correctness + live 4-backend LLVM coverage + `5/5` dedup proofs) and parallel `bdd-report --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored`.
  - Register `p54-m1`–`p54-m10` in `scripts/update_progression.py`, verify `--check-step-stats-parity --check-coverage-ledger`, regenerate `docs/progression.html` and `docs/bdd-step-graph.html` (`--check`), and update `docs/progression-analysis.md`.
  - Synchronize all affected specifications:
    - `specs/01-architecture.md` (`ProjectSession::query` read-only query boundary, `QueryContext`, `ProjectQuery`, `SetOperationBottomHeightWcs`, and single-prober invariant).
    - `specs/02-cad-selection.md` (extended `InspectCadModel` topology report & single/pair face/edge/vertex/sketch/mesh measurement).
    - `specs/03-setups-wcs.md` (Setup Inspection resolved summary & Setup Layout Clearance Measurement).
    - `specs/04-tool-library.md` (Cutter, Taper & Holder Profile Caliper `R(dZ)`/`Dia(dZ)` & `ProfileZone`).
    - `specs/05-operations.md` (Toolpath Geometry, Kinematics & Clearance Inspector `ToolpathInspectionReport` & `SetOperationBottomHeightWcs`).
    - `specs/06-simulation.md` (Interactive Simulated Stock Caliper across Heightfield/Tri-Dexel/Cylindrical & single-setup volume parity).
    - `specs/08-ui-viewport.md` (all 6 desktop measurement tool cards/overlays, extracted `entity_inspector.rs`, single-setup Sim HUD volumes, `SetOperationBottomHeightWcs` Undo).
    - `specs/09-persistence-cli.md` (extended `inspect --topology`, `measure`, `setup inspect`, `op inspect-toolpath`, `sketch inspect`, `tools inspect`).
    - `specs/10-roadmap.md` (mark Phase 54 `Shipped` / `Completed` with verified metrics including Tutorials `36`–`38`).
    - `specs/11-sketches-vectors.md` (2D Sketch Dimension, Entity, Region/Island, & Face-Anchored Plane Inspector).
    - `specs/12-behavior-testing.md` (`1,459` Active scenarios across `150` `.feature` files, reusable quantitative `Then` stat templates, `18 / 18` `honesty_guards` including `harness_bypass_ratchet.rs` at `0` internal-peeking geometric/sim verifiers).
    - `specs/13-mcp-automation.md` (`McpSessionState` per-setup `sim_results` cache, `cad_inspect`/`measure`/`generate` parity, and `toolpath_inspect`/`sketch_inspect`/`tools_inspect` read-only tools).
    - `plans/p054-measurement-tools-and-bdd-migration/000-overview.md` (record verified metrics & check off all Phase Exit Criteria).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Streamlined Single-Pass Verification Gate (`AGENTS.md` §4)

```bash
# 1. Formatting, dual Clippy, & dual cargo-deny
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo fmt --all -- --check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny check
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo deny --no-default-features --features chip-gui/flatpak-portal check

# 2. Encapsulation ratchet guard + deduplicated workspace tests (incl. docs_samples_parity 39 tutorials) + chip-bdd unit/meta/honesty guards
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache \
  cargo test --locked -p chip-bdd --test behavior_scenarios -- \
    all_discovered_feature_steps_are_bound \
    all_feature_personas_are_defined \
    no_runner_mechanic_tags_in_feature_files \
    no_ambiguous_adjacent_contextual_ops

# 3. Single-pass Seed-0 4-driver correctness + live LLVM coverage + telemetry
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  python3 scripts/bdd_coverage.py --update-ledger
python3 scripts/bdd_coverage.py --check-invariants --ledger docs/bdd-coverage.json

# 4. Zero-duplicate-seed-0 multi-seed fuzzing (Seeds 1 & 2, parallel 4t / prefix-partitioned)
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored

# 5. Progression, step-graph --check, LOC check, & Python unit test suite
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/update_progression.py --update-html
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 { print; found=1 } END { exit found }'
```
