# Milestone p38-m2 Implementation Plan — Surface Cutting-Speed & Finish-Estimate Viewport UX & MCP Visibility

## Goal

Expose the **Surface Cutting-Speed Heatmap** and **Finish-Estimate Heatmap** cleanly in the desktop 3D viewport, Simulation Timeline panel, `Simulate` menu, `Ctrl+K` Command Palette, and live GUI MCP visibility controls (`gui_get_session_state` / `gui_set_visibility`). Route heatmap coloring asynchronously through `StockRemeshWorker` with deterministic caching so interactive viewport orbit/pan/zoom remains smooth at 60 FPS under both CPU and GPU simulation backends, while keeping all legends, readouts, and controls strictly plain ASCII, theme-aware, and stable (`<= 1.0 px` across 30 frames in Studio Dark and Daylight Light).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-38-m2` / `../ChipCutter-wt-p38-m2`
- **Crates & Files:**
  - `chip-gui`:
    - `crates/chip-gui/src/panels/simulation/mod.rs` — consolidate stock visualization mode enum (`SimStockDisplayMode::{Metallic, ByOperation, ErrorHeatmap, CuttingSpeedHeatmap, FinishEstimateHeatmap}`) on `SimulationPanelState` while keeping `show_error_heatmap` and `color_by_operation` synchronized for backward compatibility; extend `StockRemeshKey` with `(sim_run_id, display_mode, seg_cursor, material_hash)` and cache `SurfaceFinishReport` alongside `cached_error_report`
    - `crates/chip-gui/src/panels/simulation/worker.rs` — run surface cutting-speed and finish-estimate post-pass coloring off the `egui` thread inside `StockRemeshWorker`, seamlessly switching `SimStockRenderSource` from `GpuGrid` to `SimStockRenderSource::CpuMesh` when `CuttingSpeedHeatmap` or `FinishEstimateHeatmap` is selected under `WgpuComputeBackend` (and restoring direct `GpuGrid` rendering when switching back to `Metallic` / `ByOperation` / `ErrorHeatmap`)
    - `crates/chip-gui/src/panels/simulation/ui.rs` & `crates/chip-gui/src/panels/simulation/playback.rs` — add clean stock-coloring mode selector (`Metallic`, `By Operation`, `Error Heatmap`, `Cutting Speed`, `Finish Estimate`) in `[Simulation Timeline]` with zero redundant/conflicting toggles and playback scrub cache invalidation
    - `crates/chip-gui/src/panels/simulation/metrology_ui.rs` — render perceptual colorbar legend and quantitative surface-finish diagnostics card (effective $V_c$ min/median/max in current display units `m/min` or `SFM`, rubbing %, dwell %, speed-spike %, estimated cusp height) inside the Simulation inspector
    - `crates/chip-gui/src/viewport/highlight.rs` & `crates/chip-gui/src/viewport/overlays.rs` — draw a compact, non-intrusive floating viewport colorbar legend pill when `CuttingSpeedHeatmap` or `FinishEstimateHeatmap` is active (matching existing Error Heatmap / Reach Heatmap floating legend conventions, using `ThemeTokens` and plain ASCII labels)
    - `crates/chip-gui/src/app/menus.rs`, `crates/chip-gui/src/app/commands.rs`, `crates/chip-gui/src/panels/command_palette.rs` — add `Simulate` menu toggles and `Ctrl+K` Command Palette actions (`Toggle Cutting-Speed Heatmap`, `Toggle Finish-Estimate Heatmap`)
    - `crates/chip-gui/src/app/headless_api/pipeline.rs` — expose dialog-free headless API getters/setters for active stock display mode, cached `SurfaceFinishReport`, and active viewport legend snapshot for deterministic headless & BDD testing
    - `crates/chip-gui/src/app/mcp_bridge/gui_tools.rs` & `crates/chip-gui/src/app/mcp_bridge/schema.rs` — extend `gui_get_session_state` and `gui_set_visibility` with `cutting_speed_heatmap` and `finish_heatmap` keys (preserving existing `sim_heatmap` alias for `ErrorHeatmap` and mutual exclusion between stock heatmap modes)
    - `crates/chip-gui/tests/ui_hygiene_guards.rs` & `crates/chip-gui/tests/workspace_polish.rs` — verify zero exotic Unicode glyphs, `ThemeTokens` compliance, and 30-frame Dark/Light layout stability (`<= 1.0 px`) across heatmap mode switches
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess` and `GUI` bindings (`Not Applicable` on `CLI`) for viewport heatmap mode switching and legend verification
    - `behavior/simulation/surface_speed_and_finish_heatmap.feature` — remove `@ignore` from scenario 4 once passing (`4/4` scenarios Active in `surface_speed_and_finish_heatmap.feature`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero synchronous heavy mesh coloring on the `egui` UI thread (`AGENTS.md` §2.6); all post-pass computation runs on `StockRemeshWorker`.
  - Zero idle per-frame recomputation or document cloning when mode, scrub cursor, and project material are unchanged.
  - `ui_hygiene_guards` strictly green (plain ASCII + `widgets::paint_icon` only, `ThemeTokens` colors only, no raw unallowlisted `" mm"` suffixes).
  - `<= 1.0 px` outer-rect layout stability across 30 consecutive headless frames in Studio Dark and Daylight Light.
  - Zero edits to pre-existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Unified Stock Display Modes & Worker-Cached Remeshing (`panels/simulation/`)
- Introduce `SimStockDisplayMode` (`Metallic`, `ByOperation`, `ErrorHeatmap`, `CuttingSpeedHeatmap`, `FinishEstimateHeatmap`) on `SimulationPanelState`, providing `set_stock_display_mode(&mut self, mode)` that keeps legacy `show_error_heatmap` and `color_by_operation` booleans synchronized so existing callers, menus, and `sim_heatmap` MCP visibility aliases continue working seamlessly.
- Compute a deterministic `material_hash` from the project's resolved `WorkpieceMaterialProfile` (`recommended_sfm_range_m_min`, `min_chip_thickness_mm`, `id`) and include `(active_run_id, display_mode, seg_cursor, material_hash)` in `StockRemeshKey`.
- Inside `StockRemeshWorker`:
  - When `display_mode` is `CuttingSpeedHeatmap` or `FinishEstimateHeatmap`, extract the stock mesh with `include_vertex_op_idx = true`, run `chip_sim::surface_finish::evaluate_and_color_stock_mesh(...)`, cache the resulting `Arc<SimStockMesh>` and `SurfaceFinishReport`, and emit `SimStockRenderSource::CpuMesh`.
  - When `WgpuComputeBackend` is active and the user toggles from a GPU grid mode to `CuttingSpeedHeatmap` / `FinishEstimateHeatmap`, the worker reads back/extracts the CPU mesh once for that `(sim_run_id, seg_cursor)` and reuses it across mode toggles between `CuttingSpeedHeatmap` and `FinishEstimateHeatmap` without re-running simulation.

### 2. Simulation Timeline Controls, Metrology Card, & Viewport Legend (`ui.rs`, `metrology_ui.rs`, `viewport/overlays.rs`)
- Replace ad-hoc heatmap checkboxes in `[Simulation Timeline]` with a clean segmented mode selector (`Metallic` | `By Op` | `Error` | `Speed` | `Finish`) plus tooltips explaining what each color band indicates.
- Extend `metrology_ui.rs` with a collapsible **"Surface Speed & Finish Estimate"** card (shown when `CuttingSpeedHeatmap` or `FinishEstimateHeatmap` is active or a `SurfaceFinishReport` is available) displaying:
  - Perceptual gradient colorbar with unit-aware tick marks (`m/min` in metric, `SFM` in imperial via `chip-math` display formatting).
  - Effective cutting speed min / median / max, rubbing zone %, dwell %, speed-spike %, and estimated cusp height (`um` / `uin`).
  - Compact per-operation breakdown highlighting any operation with `rubbing_area_pct > 0` or `speed_spike_area_pct > 0`.
- Extend `viewport/overlays.rs` with a compact bottom-left floating legend pill matching the Error Heatmap and Reach Heatmap overlay style so machinists inspecting the 3D viewport full-screen can read the scale without switching panels.

### 3. Menus, Command Palette, & Live GUI MCP Visibility (`app/`, `mcp_bridge/`)
- Add `Cutting-Speed Heatmap` and `Finish-Estimate Heatmap` entries to the `Simulate` menu (`app/menus.rs`), `AppCommand` (`app/commands.rs`), and `Ctrl+K` Command Palette (`panels/command_palette.rs`).
- Extend `gui_set_visibility` and `gui_get_session_state` (`app/mcp_bridge/{schema.rs,gui_tools.rs}`) with `cutting_speed_heatmap` and `finish_heatmap` boolean toggles (activating one automatically clears mutually exclusive stock heatmap flags; `sim_heatmap` remains an alias for `ErrorHeatmap`).

---

## BDD Scenarios Planned

- **Untags scenario 4 in `behavior/simulation/surface_speed_and_finish_heatmap.feature`** (`InProcess`, `GUI`; `Not Applicable` on `CLI`):
  1. `Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly`
- After `p38-m2`, all **4/4 scenarios** in `behavior/simulation/surface_speed_and_finish_heatmap.feature` are Active (`0` `@ignore` remaining in that file).

---

## Verification Plan

1. **GUI Hygiene, Stability, & MCP Visibility Tests:**
   - `cargo test --locked -p chip-gui --test ui_hygiene_guards`
   - `cargo test --locked -p chip-gui --test workspace_polish`
   - `cargo test --locked -p chip-gui --test gui_mcp_e2e`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui simulation`
2. **3-Driver BDD Verification:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
3. **Lint & Platform Feature Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
