# Milestone 123 Implementation Plan — Off-Axis Rotary Simulation Diagnostics, Part-Window Metrology, & Phase 32 Verification

## Goal

Ensure ChipCutter's simulation engines and metrology HUD give accurate, trustworthy feedback on eccentric / off-axis rotary parts with chuck holding stubs (e.g., an eccentric multi-throw crankshaft spanning `X:[8..60]` inside `X:[0..60]` box stock with an `8 mm` holding stub), add multi-driver BDD coverage for all Phase 32 fixes, synchronize `specs/`, and pass the complete workspace release verification gate.

---

## Scope & Ownership

- **Crates & Docs:**
  - `chip-stock` (`crates/chip-stock/src/metrics.rs`, `crates/chip-stock/src/cylindrical/grid.rs`)
  - `chip-sim` (`crates/chip-sim/src/driver.rs`, `crates/chip-sim/src/result.rs`)
  - `chip-cli` (`crates/chip-cli/src/commands/validate_sim_build.rs`)
  - `chip-gui` (`crates/chip-gui/src/panels/simulation/mod.rs`)
  - `chip-bdd` (`behavior/`, `crates/chip-bdd/src/steps/`)
  - `specs/` (`specs/05-operations.md`, `specs/06-simulation.md`, `specs/10-roadmap.md`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Existing `StockErrorReport` JSON fields remain backward-compatible (any new holding-stub / part-window fields use `#[serde(default, skip_serializing_if = "Option::is_none")]`).
  - Zero GUI dependencies in `chip-stock` / `chip-sim`.

---

## Proposed Changes

### 1. Non-Star-Shaped / Off-Axis Rotary Geometry Detection & Simulation Warning (`chip-stock`, `chip-sim`)
- **Problem:** `CylindricalStock` is a polar heightfield `r(u, θ)` centered on `(Y=0, Z=0)`. On an eccentric crankshaft whose journals/crankpins do not enclose the rotary centerline, inward polar raycasts cannot represent the inner under-axis air gaps (overestimating `target_volume_mm3` by `+339 mm³` and hiding under-axis excess!).
- **Change:**
  - Add a fast geometry check `target_mesh_has_rotary_centerline_void(target_mesh: &TriMesh3D, rotary: &RotaryStockSpec) -> bool` (sampling axial slices across the target's `u` span and checking whether the target solid leaves the rotary centerline open while having off-axis mass).
  - When `SimEngineKind::Heightmap` (Cylindrical Polar) runs on a part with a rotary centerline void:
    - Emit a structured non-critical `SimDiagnostic` warning (`Severity::Warning`) explaining that polar cylindrical simulation cannot model under-axis voids on eccentric parts and recommending **Tri-Dexel (`3D Volumetric`)** simulation.
    - Optionally expose a 1-click "Switch to Tri-Dexel" hint or auto-prefer Tri-Dexel when the user clicks Simulate with default/auto engine on eccentric rotary parts (preserving explicit `--engine heightmap` CLI requests cleanly).

### 2. Separate Unmachined Chuck-Holding Stub from Part-Surface Metrology (`chip-stock`, `chip-sim`, `chip-gui`, `chip-cli`)
- **Problem:** On a rotary setup where the part begins at `X = 8 mm` inside `X:[0..60] × 40 × 40 mm` stock, `X:[0..8]` is an intentionally unmachined `8 mm` holding stub gripping the blank in the 4-jaw chuck (`~10,260 mm³`). Today, `compute_cylindrical_error_report` and `compute_tridexel_error_report` fold that untouched stub into `excess_volume_mm3` and `max_excess_mm`, producing alarming HUD readings (`89.3%` error volume, `RMS = 10.5 mm`, `MaxExcess = +28.284 mm` at `X = 0.12 mm`!) even when the machined part itself (`X:[8..60]`) is accurate.
- **Change:**
  - Compute the target part's axial span `[part_u_min, part_u_max]` along the rotary axis.
  - Scope primary rotary surface deviation stats (`rms_error_mm`, `p95`, `p99`, `max_excess_mm`, `in_tolerance_surface_pct`) to the **part axial envelope** (`u ∈ [part_u_min - eps, part_u_max + eps]`) when a chuck holding stub exists outside `[part_u_min, part_u_max]`.
  - Add optional `holding_stub_volume_mm3: Option<f64>` (and `part_excess_volume_mm3: Option<f64>`) to `StockErrorReport` so both CLI (`chipcutter simulate`) and GUI Simulation HUD clearly report:
    - True machined part excess/gouge & `In-Tol %` over the part itself, AND
    - Unmachined chuck holding-stub volume separately (e.g., `Holding Stub: 10,260 mm³`).
  - Keep existing `total_error_volume_mm3` / non-rotary metrics 100% unchanged for 3-axis and centered-shaft jobs with no stub.

### 3. Multi-Driver BDD Coverage, Spec Sync, & Phase 32 Release Gate (`chip-bdd`, `specs/`)
- Add persona-grounded Gherkin scenarios (e.g., in `behavior/rotary/rotary_quality.feature`) exercising:
  - Square/box stock rotary roughing starting safely from `stock_outer_radius_mm` with zero corner overload,
  - Stock-aware multi-depth skipping reducing redundant turns & segments,
  - Eccentric off-axis simultaneous 4-axis finishing reaching underside faces cleanly,
  - Rotary Machinability Advisor recognizing radial depth and preceding roughing passes,
  - Cycle-time parity between generation and simulation, and clean part-vs-stub metrology.
- Wire scenarios across `InProcessDriver`, `CliDriver`, and `GuiDriver` (maintaining `0` Not Yet Supported).
- Synchronize `specs/05-operations.md`, `specs/06-simulation.md`, and `specs/10-roadmap.md`.

---

## Verification Plan

1. **End-to-End Verification on the Programmatic Eccentric Crankshaft Fixture (`60 × 40 × 40 mm` Box Stock with `8 mm` Chuck Stub):**
   - `chipcutter validate` → `0 warnings, 0 errors`.
   - `chipcutter advisor check` → `0 CRITICAL` findings.
   - `chipcutter generate` → Op 1 starts at `R ≈ 27.6 mm` (safe box-corner stepdown), dramatically fewer segments & revolutions, cycle time matches `simulate` within `±10%`.
   - `chipcutter simulate --engine tri-dexel` → `0` crashes/gouges, underside crankpin excess `<= 0.08 mm`, part `In-Tol >= 90%`, holding stub reported separately from part error volume.
   - Headless `chip-gui` screenshot capture verifying clean viewport toolpaths, machined stock, heatmap, and Advisor card.
2. **Full Phase 32 Workspace & BDD Gate (`AGENTS.md` §4):**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace`
   - `CHIP_BDD_DRIVER=all CHIP_BDD_SEEDS=3 cargo test --release --locked -p chip-bdd --test behavior_scenarios`
   - `cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
