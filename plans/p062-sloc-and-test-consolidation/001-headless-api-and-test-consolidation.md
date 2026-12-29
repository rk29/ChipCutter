[Phase 62 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p62-m1 — Headless API Cleanup & Full-Retention Integration Test Consolidation

**Wave:** 1 *(Two strictly disjoint parallel tracks `1A || 1B` running immediately on the `v0.61.0` baseline)*
**Branches / Worktrees:**
- **Track 1A (`crates/chip-gui/` ONLY):** `phase-62-m1-a` / `../ChipCutter-wt-p62-m1-a` (`crates/chip-gui/src/app/headless_api/**` and `crates/chip-gui/tests/**` — zero edits outside `crates/chip-gui/`)
- **Track 1B (Non-GUI `crates/*/tests/` ONLY):** `phase-62-m1-b` / `../ChipCutter-wt-p62-m1-b` (all `crates/*/tests/**` EXCEPT `crates/chip-gui/tests/**` — zero edits inside `crates/chip-gui/`)

---

## 1. Bottom Line & Goal

Consolidate test-runner harnesses, integration test binaries, and `headless_api/` wrapper boilerplate with **zero tests removed anywhere** (`100%` of existing unit and integration tests retained and passing). This milestone targets **`-4,500` to `-8,500` net Rust LOC** (`1A`: `-1,500` to `-2,500` LOC; `1B`: `-3,000` to `-6,000` LOC), shrinks workspace integration test binaries from **`86` down to `~24–28`** (`-67%` to `-72%` link targets), keeps **zero `.feature` edits**, and **increases** `chip-gui` live behavior-test-only LLVM line coverage from `80.01%` to **`>= 80.15%`**.

> [!IMPORTANT]
> **Zero Coverage Reduction & Zero Test Removal Invariant:**
> - **No test functions or assertions are removed** in either track (`100%` of `headless_api/tests.rs` unit tests and all `484` workspace integration tests remain active).
> - **Coverage increases rather than decreases:** At `v0.61.0`, `chip-gui` sits at `57,467 / 71,826 = 80.0086%`. Deduplicating covered wrapper code in `headless_api/` never removes any tested behavior, and pairing it with deleting `13` dead zero-caller functions, `#[cfg(test)]`-gating `3` unit-test-only functions, and collapsing `71` unhit `active_tab[_mut]` error closures + `19` unhit `unexpected ... outcome` arms removes `~346` uncovered LLVM lines — lifting `chip-gui` live LLVM line coverage to **`>= 80.15%`** (net increase, never reduction).

---

## 2. Track 1A — `crates/chip-gui/` Headless API & GUI Test Consolidation (`-1,500` to `-2,500` Net LOC)

**Disjoint Ownership:** Exclusively `crates/chip-gui/src/app/headless_api/**` and `crates/chip-gui/tests/**`.

### 2.1 Consolidate `crates/chip-gui/tests/` (`9 -> 4` Binaries, `0` Tests Removed)
Keep **100% of existing tests** across all `9` GUI integration test files while eliminating duplicated harness scaffolding and cutting link targets from `9` down to `4`:
1. **`tests/gui_mcp_e2e/` (`main.rs` + submodules `< 2,000` LOC each):**
   - Consolidate `gui_mcp_e2e.rs` (`1,116` LOC) and `gui_mcp_integration.rs` (`1,116` LOC) into a single `gui_mcp_e2e` binary sharing one HTTP client, headless `ChipCutterApp` boot/step loop, and JSON-RPC request/response harness (retaining every test from both files).
2. **`tests/gui_workspace_suite/` (`main.rs` + submodules `< 2,000` LOC each):**
   - Consolidate `workspace_polish.rs` (`1,040`), `tabbed_workspace.rs` (`810`), `mesh_25d_inspector.rs` (`304`), `backplot_gui_tests.rs` (`199`), and `empty_project_fixtures_viewport.rs` (`148`) into a single `gui_workspace_suite` binary with a shared `common.rs` workspace, sample-load, frame-pump, and offscreen-viewport helper module (retaining every test from all `5` files).
3. **Preserve exact CI-pinned guard binaries unchanged:**
   - Keep exact binary names `ui_hygiene_guards` (`crates/chip-gui/tests/ui_hygiene_guards.rs`) and `docs_samples_parity` (`crates/chip-gui/tests/docs_samples_parity.rs`).

### 2.2 Consolidate `crates/chip-gui/src/app/headless_api/` (`0` Tests Removed, `chip-gui >= 80.15%`)
1. **Keep all `6` `chip-gui/tests/`-only headless helpers intact:**
   - Because every GUI integration test remains active inside `gui_workspace_suite` and `gui_mcp_e2e`, retain all `6` helpers called by `crates/chip-gui/tests/`.
2. **Delete only the `13` genuinely dead zero-caller `pub fn`s (`239` physical LOC, `0` callers anywhere in workspace including all tests, `~170` uncovered LLVM lines):**
   - `ui_drive.rs:407` `drag_part_gizmo_handles_headless` (`112` LOC)
   - `ui_drive.rs:1014` `operation_tab_markers_summary` (`40` LOC)
   - `ui_drive.rs:890` `trigger_fixture_place_click_headless` (`17` LOC)
   - `ui_drive.rs:102` `render_headless_welcome_view` (`15` LOC)
   - `measurement.rs:177,185` (`19` LOC)
   - `loader_viewport_obs.rs:114,128,218` (`20` LOC)
   - `ui_drive.rs:207,219,724,759` (`16` LOC)
3. **`#[cfg(test)]`-gate `3` unit-test-only `pub fn`s (`110` production LOC, keeping all calling unit tests active, `~85` uncovered LLVM lines removed from non-test binary):**
   - `pipeline.rs:957` `mutate_keepout_and_plate_hardware_headless` (`89` LOC)
   - `sketch_transform.rs:57` `sketch_bounding_box_mm_headless` (`16` LOC)
   - `ui_drive.rs:843` `redo_headless` (`5` LOC)
4. **Collapse repeated error branches (`-180` to `-210` LOC, `~91` uncovered LLVM lines removed):**
   - Add `active_tab_checked(&self)` / `active_tab_mut_checked(&mut self)` in `headless_api/mod.rs` and collapse all `71` repeated 4-line `active_tab[_mut]().ok_or_else(|| "no active project tab")?` blocks (`~66` uncovered closures removed).
   - Replace `19` unhit `unexpected ... outcome` match arms with a shared outcome-extraction helper (`~25` uncovered lines removed).
5. **Deduplicate repetitive command/runner wrappers (`-460` to `-630` LOC):**
   - Extract `run_pane_cmd`, `run_modal_cmd`, and `focus_and_run_cmd` in `headless_api/ui_actions.rs` (`-300` to `-360` LOC).
   - Unify repetitive setup, sketch, workholding, and profile command wrappers across `setup_sketch.rs`, `workholding.rs`, and `profiles_tools.rs` (`-160` to `-270` LOC).
6. **Consolidate shared test-runner helpers in `headless_api/tests.rs` (`0` tests removed):**
   - Keep **all `11` unit test functions** (`headless_api/tests.rs:59–1100+`, both the `9` pipeline/workflow tests and the `2` exhaustive variant/glyph tests).
   - Extract shared project-setup, step-and-pump, and assertion helper routines inside `headless_api/tests.rs` to eliminate repetitive scaffolding without dropping any test case or assertion.

---

## 3. Track 1B — Non-GUI Integration Test Binary & Harness Consolidation (`-3,000` to `-6,000` Net LOC)

**Disjoint Ownership:** Exclusively non-GUI `crates/*/tests/**`. Zero edits in `crates/chip-gui/`.

### 3.1 Full-Retention Suite Consolidation (`86 -> ~24–28` Workspace Binaries, `0` Tests Removed)
Keep **100% of existing non-GUI integration tests** (`484` workspace integration tests preserved verbatim in behavioral coverage). Consolidate non-CI-pinned standalone test binaries into per-crate suite directories (`tests/<suite>/main.rs` with submodules `< 2,500` LOC each) while preserving **every exact CI-invoked and guard/oracle `--test <name>` target**:

| Crate | Baseline Binaries | Preserved Exact `--test <name>` Binaries | Consolidated Suite Directory (`tests/<suite>/main.rs`, `0` Tests Removed) | Resulting Binaries |
| :--- | :---: | :--- | :--- | :---: |
| `chip-bdd` | `2` | `behavior_scenarios`, `honesty_guards` | — | `2` |
| `chip-bvh` | `1` | `bvh_oracles` | — | `1` |
| `chip-cad` | `3` | — | `tests/cad_suite/main.rs` (`mesh_25d_features`, `multimodel_assembly_tests`, `topology_tests`) | `1` |
| `chip-cam` | `11` | — | `tests/cam_suite/main.rs` (`cutting_area_25d`, `finishing_overhangs`, `machining_boundary`, `mesh_25d_cam_synergy`, `multimodel_setup_tests`, `overhang_safety`, `pocket_clearing_parity`, `strategies_invariants/*`, `surface3d_quality`, `vcarve_arc_torture`, `vertical_wall_pocket`) | `1` |
| `chip-cl` | `1` | `drill_cycle_expansion` *(CI-pinned `.github/workflows/ci.yml:98`)* | — | `1` |
| `chip-cli` | `14` | `cli_docs_parity`, `cli_skill_parity`, `cli_end_to_end` *(CI-pinned `.github/workflows/ci.yml:104`)*, `mcp_cli_smoke` | `tests/cli_commands_suite/main.rs` (`cli_advisor_parity`, `cli_authoring`, `cli_command_completeness_parity`, `cli_parity`, `expanded_workholding_cli`, `fixture_plate_cli`, `measurement_cli`, `models_persistence_cli`, `project_tools_sketch_cli`, `verify_gcode_cli`) | `5` |
| `chip-demos` | `1` | `sample_zero_warnings` | — | `1` |
| `chip-gcode` | `1` | `round_trip_posts` | — | `1` |
| `chip-gui` *(Track 1A)* | `9` | `ui_hygiene_guards` *(CI-pinned `.github/workflows/ci.yml:110`)*, `docs_samples_parity` | `tests/gui_mcp_e2e/main.rs` (`gui_mcp_e2e` + `gui_mcp_integration`), `tests/gui_workspace_suite/main.rs` (`workspace_polish`, `tabbed_workspace`, `mesh_25d_inspector`, `backplot_gui_tests`, `empty_project_fixtures_viewport`) | `4` |
| `chip-mcp` | `6` | — | `tests/mcp_suite/main.rs` (`mcp_suite`, `mcp_e2e`, `mcp_bundle_sketch_parity`, `mcp_dto_and_fixture_update_parity`, `mcp_measurement_queries`, `mcp_part_placement`) | `1` |
| `chip-post` | `2` | `arc_firmware_oracle` | `post_integration` *(kept standalone or merged into `post_suite`)* | `1–2` |
| `chip-project` | `20` | `command_encapsulation_guard` | `tests/project_suite/main.rs` (`avoid_keepout_regions`, `backplot_verification`, `expanded_machining_e2e`, `fixture_plate_wizard`, `helical_loft_overhang_e2e`, `indexed_carryover`, `machinability_physics`, `mesh_25d_cam_synergy`, `modular_fixture_plates`, `multimodel_project_tests`, `nesting_samples_sim`, `prismatic_samples_sim`, `probed_pin_wcs_e2e`, `project_integration/*`, `quality_benchmarks`, `samples_coverage_e2e`, `sheet_nesting_shared_tabs_sim`, `vcarve_arc_torture`, `workholding_e2e`, sharing `common/`) | `2` |
| `chip-sim` | `8` | `driver_tridexel_gpu_tests` | `tests/sim_suite/main.rs` (`driver_tests`, `multibody_gouge_tests`, `rotary_box_stock`, `rotary_cycle_time`, `rotary_metrology`, `rotary_offaxis`, `sim_integration`) | `2` |
| `chip-stock` | `5` | `gpu_parity` *(CI-pinned `.github/workflows/ci.yml:101`)* | `tests/stock_parity_suite/main.rs` (`holder_envelope_parity`, `mesh_skinning`, `multibody_union_tests`, `tapered_cutter_parity`) | `2` |
| `chip-tools` | `2` | — | `tests/tools_suite/main.rs` (`envelope_and_presets`, `tools_integration`) | `1` |
| **Total** | **`86`** | **All CI-invoked & guard targets intact** | **Zero tests removed; zero files `> 2,500` LOC** | **`26–27` binaries (`~24–28`)** |

### 3.2 Shared Test-Runner Harness Deduplication (`-3,000` to `-6,000` Net LOC)
Within each consolidated suite directory, extract a `common.rs` helper module replacing repeated per-file runner and setup boilerplate:
1. **`chip-cli/tests/cli_commands_suite/common.rs`:** Unify the repeated `chipcutter` binary spawner, temp-workspace setup/cleanup, stdout/stderr assertion helpers, and JSON envelope parser duplicated across the `10` CLI command-parity modules (and share cleanly with `cli_end_to_end` where appropriate).
2. **`chip-mcp/tests/mcp_suite/common.rs`:** Unify the repeated MCP server session startup, JSON-RPC request/response framing, tool-call helpers, and project fixture loaders duplicated across the `6` MCP integration test modules.
3. **`chip-project/tests/project_suite/common/`:** Expand the existing `crates/chip-project/tests/common/` helpers to deduplicate repeated project-creation, sample-loading, toolpath-generation, and simulation-verification runners across the `19` consolidated `project_suite` modules.
4. **`chip-cam/tests/cam_suite/common.rs`, `chip-sim/tests/sim_suite/common.rs`, `chip-stock/tests/stock_parity_suite/common.rs`, `chip-cad/tests/cad_suite/common.rs`, `chip-tools/tests/tools_suite/common.rs`:** Deduplicate repeated stock, cutter, fixture, STEP/STL mesh builder, and tolerance-assertion boilerplate across submodules inside each crate suite.

---

## 4. Invariants

- **Zero tests removed:** Total executed unit and integration test count across the workspace is `>=` the `v0.61.0` baseline (`484` integration tests + all `11` `headless_api/tests.rs` unit tests intact).
- **Zero `.feature` file edits** (`git diff behavior/` is empty).
- **`chip-gui` live LLVM line coverage increases to `>= 80.15%`** (verified after Track 1A merge; zero coverage reduction).
- **Every CI-invoked `--test <name>` target builds and passes:** `drill_cycle_expansion`, `gpu_parity`, `cli_end_to_end`, `ui_hygiene_guards`, `docs_samples_parity`, `cli_docs_parity`, `cli_skill_parity`, `command_encapsulation_guard`, `honesty_guards`, `behavior_scenarios`.
- **Zero `.rs` files `> 2,500` LOC** across all `src/` and `tests/` files.
- **Track 1A and Track 1B have zero overlapping files** (`crates/chip-gui/**` vs. all non-GUI `crates/*/tests/**`).

---

## 5. Verification Commands

```bash
# Record pre-change integration test counts on baseline before starting (confirm >= baseline after consolidation):
# CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd --tests -- --list | grep ': test$' | wc -l

# Track 1A (chip-gui):
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib --tests -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --test ui_hygiene_guards --test docs_samples_parity --test gui_mcp_e2e --test gui_workspace_suite

# Track 1B (non-GUI integration tests & CI-pinned targets):
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd --exclude chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --release -p chip-cl --test drill_cycle_expansion
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --release -p chip-stock --features gpu-compute --test gpu_parity gpu_tridexel_
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --release -p chip-cli --test cli_end_to_end cli_simulate_backend_cpu_vs_gpu_json_and_benchmark_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity

# Post-merge (both tracks combined):
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --features flatpak-portal --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
# Verify chip-gui LLVM coverage increased (>= 80.15%), 0 tests removed, ~24-28 binaries, and 0 files > 2,500 LOC:
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache python3 scripts/bdd_coverage.py --cov-jobs 1
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd --tests -- --list | grep ': test$' | wc -l
find crates -name '*.rs' -exec wc -l {} + | awk '$1 > 2500 && $2 != "total"'
```
