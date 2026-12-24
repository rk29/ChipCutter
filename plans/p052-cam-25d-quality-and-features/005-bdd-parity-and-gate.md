[Phase 52 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p52-m5 — 4-Driver BDD Parity, Single-Pass Coverage & Step-Graph Refresh, Spec Sync, & Release Gate

**Wave:** 3 *(Convergence — runs after Wave 1 `p52-m1`–`p52-m3` and Wave 2 `p52-m4` have landed on the Phase 52 branch)*
**Branch / Worktree:** `phase-52-m5` / `../ChipCutter-wt-p52-m5`

---

## 1. Goal

Wire and untag all **`24` incoming Phase 52 `@ignore` scenarios** across all 3 new `.feature` files with 100% 4-driver parity (`InProcess`, `CLI`, `GUI`, `MCP`), add deterministic negative-assertion unit tests for every new or modified `Then` verifier in `crates/chip-bdd/src/p52_negative_tests.rs`, ratify **`17 / 17` `honesty_guards`** at **`0` allowlists**, execute the streamlined single-pass correctness + LLVM coverage + step-graph + multi-seed verification pipeline (`AGENTS.md` §4), synchronize all affected specifications and overview docs, and close Phase 52 cleanly with `0` `@ignore`, `0` `@disabled`, and `0` `Not Yet Supported`.

---

## 2. Scope & Ownership

- **Incoming Phase 52 `.feature` Files (Untag `@ignore` -> Active):**
  - [`behavior/post/vcarve_arc_integrity.feature`](../../behavior/post/vcarve_arc_integrity.feature) (`11` expanded scenarios: 6-row flat-depth V-Carve over curved outline text across `carvera`/`grbl`/`linuxcnc` × `metric`/`inch` verifying zero implicit full-circle arcs, bounded cutting moves, and zero backplot arc warnings; `linuxcnc` `G91.1` emission; `grbl` `G91.1` omission; 3-row external G-code backplot arc fault detection matrix for `endpoint-radius-mismatch`, `excessive-radius-sweep`, and `collapsed-endpoint-arc`).
  - [`behavior/cam/open_pocket_vertical_face.feature`](../../behavior/cam/open_pocket_vertical_face.feature) (`6` expanded scenarios: single vertical planar face air-side open pocket with randomized `$overhang`; 3-row convex cylindrical bar-end rounding matrix across `2d-pocket` contour/zig-zag and `2d-adaptive`; single concave cylindrical open notch clearing; single-fault sloped non-vertical face rejection).
  - [`behavior/cad/mesh_25d_feature_extraction.feature`](../../behavior/cad/mesh_25d_feature_extraction.feature) (`7` expanded scenarios: prismatic STL feature inspection reporting flat Z-planes, randomized `$bore_dia` internal hole, randomized `$boss_dia` external boss, and closed outer silhouette; 4-row 2.5D CAM execution matrix across `facing`/`2d-pocket`/`2d-contour`/`drill-bore`; STL rounded-bar vertical-face open-pocket synergy; rotated + `$pitch_x`-patterned STL feature survival & drilling).
- **`crates/chip-bdd/`:**
  - Add focused modular driver/step/param files (`driver/p52_types.rs`, `driver/{in_process,cli,gui,mcp}/p52_ops.rs`, `steps/params/p52_params.rs`, `steps/p52_cam_features.rs`) keeping every `.rs` file strictly `<= 2,500` LOC (preferring `< 1,500` LOC).
  - Strictly obey the **Step semantic stability** and **Mandatory `BddDriver` routing** requirements in [`behavior/RULES.md`](../../behavior/RULES.md): never mutate or weaken existing step implementations, route every step strictly through `world.driver` (real rendered GUI widgets/events, real CLI invocations, real MCP JSON-RPC calls, zero `.project_mut()` / driver bypasses), keep `StepParam` enums cohesive lowercase ASCII `kebab-case` (`>= 2` variants, `<= 50%` single-use above `8` variants), and add zero new `fn try_*` interceptors.
  - Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p52_negative_tests.rs` proving every new or modified `Then` verification helper fails on missing, inverted, gouging, un-cleared, misclassified, or crop-circle-containing state (per the negative-assertion unit test requirement in `behavior/RULES.md`).
  - Verify `crates/chip-bdd/tests/honesty_guards/` passes **`17 / 17`** with **`0` allowlists**.
- **Single-Pass Coverage, Progression, & BDD Step-Graph Refresh:**
  - Run `python3 scripts/bdd_coverage.py --update-ledger` (authoritative single-pass seed-0 4-driver correctness gate with `--fail-on-unsupported --fail-on-ignored --report-json` + live 4-backend LLVM line/branch coverage + `5/5` exact deduplication proofs, `0` double-counting).
  - Run `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --seed-offset 1 --seeds 2 --fail-on-unsupported --fail-on-ignored` (zero duplicate seed-0 executions; runs seeds `1` and `2` at `bdd-report`'s default `4t / prefix-partitioned` concurrency).
  - Register `p52-m1`–`p52-m5` in `scripts/update_progression.py`, run `--check-step-stats-parity --check-coverage-ledger` and `--update-html` (regenerating both `docs/progression.html` and `docs/bdd-step-graph.html`), verify `python3 scripts/generate_bdd_step_graph.py --check`, and update `docs/progression-analysis.md`.
- **Specification & Plan Synchronization:**
  - `specs/02-cad-selection.md` (STL/mesh 5-stage 2.5D feature extraction, `MeshImportOptions::extract_features`, tangent flat-wall exclusion, `build_wcs_tri_mesh` / `transformed` / `compose` invariants, and `ExtractedFeature25D::VerticalWall`).
  - `specs/05-operations.md` (vertical-face open-pocket half-space region inference, convex tangent overrun, part Z-slab anti-gouge subtraction, `FromSelection` Z heights, and V-Carve flat-clamped start-point fidelity).
  - `specs/07-post-processor.md` (`ModalState::last_emitted_pos_mm`, `PostProfile` arc safety bounds, quantized `f64`+`f32` verification & automatic `G1` fallback, `175°` `R`-cap, dialect-aware `G91.1`, and `chip-gcode` `0.005 mm` + wraparound/implicit-full-circle diagnostics).
  - `specs/08-ui-viewport.md` (Geometry tab vertical-face tooltip/readout, live vertical-face pocket boundary preview, Entity Inspector mesh 2.5D feature summary).
  - `specs/09-persistence-cli.md` (CLI `inspect` text/JSON mesh 2.5D feature summary fields).
  - `specs/10-roadmap.md` (mark Phase 52 `Completed — p52-m1–p52-m5` with verified metrics).
  - `specs/12-behavior-testing.md` (updated `1,392` Active scenario counts across `142` `.feature` files & Phase 52 coverage summary).
  - `specs/13-mcp-automation.md` (MCP CAD feature summary fields for segmented STL meshes).
  - `plans/p052-cam-25d-quality-and-features/000-overview.md` (record verified metrics & check off all Phase Exit Criteria).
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

# 2. Deduplicated workspace tests + chip-bdd unit/meta/honesty guards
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

# 5. Progression, step-graph --check, & Python unit test suite
python3 scripts/update_progression.py --check-step-stats-parity --check-coverage-ledger
python3 scripts/update_progression.py --update-html
python3 scripts/generate_bdd_step_graph.py --check
python3 -m unittest discover -s scripts/tests -p 'test_*.py' -v
```
