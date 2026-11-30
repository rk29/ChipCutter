# Milestone 104 Implementation Plan — Headless `ChipCutterApp` Action Hooks & 100% `GuiDriver` Verification (`160 / 160` Applicable)

## Goal

Wire **all 160 GUI-applicable BDD scenarios** through `GuiDriver` backed by a real headless `ChipCutterApp::new_headless(&egui::Context)` instance—exposing clean, dialog-free headless action methods and deterministic worker-settlement pollers on `ChipCutterApp` (`crates/chip-gui`) without altering interactive desktop UX, and driving `GuiDriver` from `15 / 160` to **`160 / 160` Supported & Passing (`0` Not Yet Supported, `1` Not Applicable)** with zero `.feature` edits (Rule 5).

---

## Proposed Changes

### 1. Dialog-Free Headless Action Hooks on `ChipCutterApp` (`crates/chip-gui/src/app/`)
Add a focused `crates/chip-gui/src/app/headless_api.rs` module exposing clean, non-dialog programmatic entry points mirroring real GUI user actions (reusing existing panel state and worker pipelines, bypassing OS `rfd` file pickers):
- **File & CAD I/O:** `import_step_headless(path)`, `replace_step_with_rebind_headless(path)` (returning `CadReloadReport`), `import_mesh_headless(path, unit_override)`, `apply_model_transform_headless(xf)`, `import_dxf_headless(path, opts)` & `import_svg_headless(path, dpi)` (via `VectorImportModalState`), `open_project_headless(path)` (returning typed `Result`), `save_project_headless(path)`, `export_chipz_headless(path)`, `open_chipz_headless(path)`.
- **Setup, Sketch, Keep-Out, & Workholding:** `resolve_active_setup_headless()` (via `ensure_frame_geo_cached`), `set_setup_stock_headless`, `set_setup_wcs_headless`, `set_setup_rotary_headless`, `add_sketch_headless` / `add_sketch_entity_headless` / `set_sketch_entity_construction_headless`, `add_fixture_headless` / `add_fixture_model_headless`, `add_shared_keepout_headless` / `link_shared_keepout_headless`, `run_flip_jig_wizard_headless(cfg)` & `run_soft_jaw_wizard_headless(cfg)` (via `panels/workholding_wizards`).
- **Tools, Profiles, Measurement, Reach, & Advisor:** `import_fusion_tools_headless(path)` (via `panels/tool_library`), `evaluate_coupled_preset_headless` / `match_tool_preset_headless`, `clone_machine_headless` / `clone_post_profile_headless` (via `MachineManager` & `PostProfileInspector` with isolated config dir), `measure_targets_headless(a, b)` (via `MeasureToolState`), `run_reach_analysis_headless(setup_idx, tool)`, `validate_active_project_headless(machine_override)`, `analyze_machinability_headless()`, `apply_machinability_fix_headless(setup_idx, op_idx, fix)`.
- **Async Pipeline Settlement Pollers:**
  - `generate_and_wait_headless(ctx, timeout)` — invokes `trigger_generate_dirty` through `JobDispatcher`, ticks `poll_background_workers` until settled, and returns read access to `toolpath_cache()`.
  - `simulate_and_wait_headless(ctx, setup_idx | AllSetups, opts, timeout)` — invokes `SimulationPanelState` worker, polls until settled, and exposes `sim_results()` and smooth-preview mesh extraction (`extract_preview_mesh_headless(smooth)`).
  - `post_setup_headless(setup_idx, profile, stem)` — routes through `GCodePreviewPanelState` posting logic.
- Ensure `suppress_prefs_save = true` in `ChipCutterApp::new_headless` so headless tests never touch `$HOME/.config/chipcutter`.

### 2. Full `GuiDriver` Implementation (`crates/chip-bdd/src/driver/gui.rs`)
- Upgrade `GuiDriver` from a unit struct to own a scoped `egui::Context`, a `ChipCutterApp::new_headless(&ctx)` instance, and `TempExtractGuard` temp directories for file-backed actions.
- Implement every `BddDriver` method (both the original 20 methods covering 41 scenarios and the `M103` domain actions covering 104 scenarios) by driving `ChipCutterApp`'s headless action hooks.
- Keep `run_cli_build_on_disk` returning `Err(not_applicable(DriverKind::Gui, "run_cli_build_on_disk"))` (the single permanently CLI-only scenario).
- Reuse all existing `@gui` steps (`require_gui`) cleanly so all 15 `@gui` scenarios continue passing identically.

### 3. Headless GUI Driver Stability & Performance
- Ensure `GuiDriver` tears down `wgpu` / background worker threads cleanly on `Drop` so running all 160 scenarios across `CHIP_BDD_SEEDS=3` stays fast, deterministic, and leak-free on both hardware Vulkan and headless `llvmpipe` CI runners.
- Add unit tests in `crates/chip-bdd/src/tests.rs` verifying `GuiDriver` error handling and headless app state isolation.

---

## Verification Plan

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo clippy -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
- `cargo test --release -p chip-gui`
- `CHIP_BDD_DRIVER=gui CHIP_BDD_SEEDS=3 cargo test --release -p chip-bdd --test behavior_scenarios`
- `cargo run --release -p chip-bdd --bin bdd-report -- --driver gui` — MUST report:
  - `Applicable: 160`, `Supported: 160`, `Passed: 160`, `Failed: 0`, `Ignored: 0`, `Disabled: 0`, **`Not Yet Supported: 0`**, `Not Applicable: 1`.
