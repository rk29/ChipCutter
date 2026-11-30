# Milestone 103 Implementation Plan — `BddDriver` Trait Expansion & 100% `CliDriver` Verification (`146 / 146` Applicable)

## Goal

Expand `crates/chip-bdd`'s `BddDriver` trait to cover every non-visual ChipCutter domain workflow and wire all **104 remaining applicable scenarios** through `CliDriver` against the real `chipcutter` CLI commands built in `M101`–`M102`—driving `CliDriver` from `42 / 146` to **`146 / 146` Supported & Passing (`0` Not Yet Supported, `15` Not Applicable)** without modifying a single `.feature` file (Rule 5).

---

## Proposed Changes

### 1. Expand `BddDriver` Domain-Action Trait (`crates/chip-bdd/src/driver/mod.rs`)
Add clean, driver-neutral methods covering all 14 remaining domain buckets (each returning typed summaries so existing `Then` verifiers reuse unchanged across `InProcessDriver`, `CliDriver`, and `GuiDriver`):
- **Toolpath Generation & Op Lifecycle:** `generate_setup` / `generate_project` (returning `GeneratedToolpath` CL-data, warnings, errors, per-op status), `suppress_operation`, `edit_operation_and_invalidate`.
- **CAD & Reach Inspection:** `measure_single_bore`, `measure_bore_pair`, `measure_planar_face_pair`, `analyze_tool_reach`.
- **Advisor & Tool Library:** `calculate_feeds_and_speeds`, `match_workpiece_material_preset`, `apply_project_material_presets`, `apply_machinability_fix`.
- **Authoring & Setup Resolution:** `save_and_reload_project`, `resolve_setup_configuration`, `author_parametric_sketch_and_typography`, `extract_sketch_features`, `manage_shared_keepout`, `manage_machine_profile`, `manage_post_profile`.
- **Simulation Extensions:** `simulate_with_smooth_preview`, `simulate_volumetric_probe_rays`, `simulate_rotary_with_tolerance_sweep`.

### 2. Implement Every Action in `InProcessDriver` & `CliDriver` (`crates/chip-bdd/src/driver/{in_process,cli}.rs`)
- **`InProcessDriver`:** Preserve 100% speed and pass rate (`161 / 161` Applicable).
- **`CliDriver`:** Invoke real `chip_cli::run_from_args(...)` commands over scoped temporary project workspaces (`TempExtractGuard` + isolated `--config-dir`) for every new action:
  - Category A (8 quick wins): `machines clone|delete --config-dir`, `build --post` for thread milling, `project save|info`, `validate --json` for invalid cutter/rotary/undercut/height-hierarchy checks.
  - Category B (96 scenarios): `measure --json` (4), `posts clone|delete --config-dir` (1), `tools calc|match-preset` + `project set-properties --material --apply-presets` (3), `reach --json` (2), `advisor check|fix --json` (2), `sketch create|add-*|add-text|extract-features` (6), `setup inspect|set-stock|set-wcs|set-rotary` (5), `keepout add|link` + `generate --emit-cl` (7), `simulate --smooth-preview|--probe-ray|--tolerance` (3), and `generate --emit-cl --json` + `simulate` across 4th-axis rotary (12), undercuts/deburr/thread sim (8), 3-axis surfacing/overhangs (7), 2.5D/3D boundaries (14), and 2.5D/V-Carve/tabs/rest/feed-opt/lifecycle (22).
- **Zero Fake Passes:** Keep `world.driver_invoked` strict enforcement active so no scenario can pass on `CliDriver` unless real CLI commands executed.

### 3. Migrate Step Modules Off `require_in_process_only` (`crates/chip-bdd/src/steps/`)
- Replace all `world.require_in_process_only(...)` calls across `steps/{cad,cad_ext,sketches,setups,setups_ext,cam,cam_2d,cam_3d,cam_bounds_mig,rotary_keepout_mig,sim,sim_ext,post,post_ext,project,gui_domain_mig}.rs` with calls to the new `world.driver` methods.
- Verify `git diff behavior/` is completely empty (Rule 5) — or tag with `@ignore` ONLY if `CliDriver` genuinely uncovers a real CLI bug to fix before milestone close!
- Add unit tests in `crates/chip-bdd/src/tests.rs` verifying `CliDriver` JSON parsing and error propagation for the new commands.

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --release -p chip-bdd --lib`
- `CHIP_BDD_DRIVER=cli CHIP_BDD_SEEDS=3 cargo test --release -p chip-bdd --test behavior_scenarios`
- `cargo run --release -p chip-bdd --bin bdd-report -- --driver cli` — MUST report:
  - `Applicable: 146`, `Supported: 146`, `Passed: 146`, `Failed: 0`, `Ignored: 0`, `Disabled: 0`, **`Not Yet Supported: 0`**, `Not Applicable: 15`.
- `cargo run --release -p chip-bdd --bin bdd-report -- --driver in-process` — MUST remain `161 / 161` passing.
