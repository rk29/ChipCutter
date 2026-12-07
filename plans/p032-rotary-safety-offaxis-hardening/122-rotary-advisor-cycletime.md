# Milestone 122 Implementation Plan — Rotary-Aware Machinability Advisor & Cycle-Time Parity

## Goal

Fix two glaring UX and diagnostic accuracy defects on multi-operation 4th-axis rotary jobs (such as a `Rotary2Linear` roughing pass followed by a single-depth `Rotary4AxisSim` ball-nose finishing pass on a `60 × 40 × 40 mm` box blank):
1. **False `CRITICAL` Tool-Snap Alert on Rotary Finishing Passes (`408 µm`, `SF 0.80`) & Missed Box-Corner Risk on Roughing:** `machinability_advisor.rs` currently evaluates rotary cut depth as `top_z_wcs - bottom_z_wcs` (full diameter `37.5 mm` instead of radial depth) and ignores preceding rotary roughing operations on the same window.
2. **4.2× Cycle-Time Mismatch Between Operation Tree (`1h 04m`) and Simulation Timeline (`4h 13m`):** `chip-cl`'s `ToolpathBuilder::finish()` and `GeneratedToolpath::recompute_stats()` estimate rotary move durations from pure XYZ Euclidean length, completely ignoring both rotary surface arc travel (`r_eff * Δθ`) and machine `max_rotary_rate_deg_min`.

---

## Scope & Ownership

- **Crates:**
  - `chip-cam` (`crates/chip-cam/src/machinability_advisor.rs`)
  - `chip-cl` (`crates/chip-cl/src/toolpath.rs`)
  - `chip-project` (`crates/chip-project/src/dispatcher.rs`, `crates/chip-project/src/pipeline.rs`)
  - `chip-gui` (verify Operation Tree cycle-time badges & Machinability card reflect updated numbers with zero layout regressions)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - `chip-cl` remains strictly UI- and CAD-agnostic (depends only on `chip-math` and `chip-tools`).
  - Zero breaking changes to `.chip.toml` schema or existing G-code output.

---

## Proposed Changes

### 1. Radial Rotary Depth & Preceding-Op Roughing Awareness (`crates/chip-cam/src/machinability_advisor.rs`)
- **Problem:**
  - `resolve_cut_depth_and_holes` (`machinability_advisor.rs:250`) computes `total_depth = (top_z_wcs - bottom_z_wcs).max(0.0)`. For a rotary setup with `stock_top = +20 mm` and `model_bottom = -17.5 mm`, this yields `37.5 mm` (diameter!) instead of radial depth `r_top - r_floor`.
  - Worse, on box stock with default `StockTop`, `top_z_wcs = 20 mm` underestimates the actual corner radius (`28.284 mm`), while on Op 2 (`Simultaneous 4-Axis 2`, `multiple_depths = false`) following Op 1 (`4th-Axis Rotary 1`), the Advisor treats Op 2 as a `37.5 mm` full-depth virgin-stock slotting cut (`MRR = 36.2 cm³/min`, `408 µm` deflection, `CRITICAL`).
  - Applying `MachinabilityFix::SetMaxStepdown` sets `max_stepdown` without enabling `multiple_depths = true` when `multiple_depths` was `false`, leaving the finding unresolved after 1-click "Apply Safe Fix"!
- **Change:**
  - In `resolve_cut_depth_and_holes`: when `op.kind.is_rotary_native()` and `rs.rotary` is `Some(rot)`:
    - Resolve `r_floor = (h.bottom_z_wcs - rot.center_wcs.z).max(0.0)`.
    - Resolve `r_top` consistently with M120 (`rot.stock_outer_radius_mm + op.heights.top.offset.value_mm` when `HeightReference::StockTop`, else `(h.top_z_wcs - rot.center_wcs.z).max(r_floor)`).
    - Set `total_depth = (r_top - r_floor).max(0.0)`.
  - In `analyze_setup_machinability`: track preceding unsuppressed rotary roughing operations in the same setup (`Rotary2Linear` / `Rotary4AxisSim`) along with their axial window and `stock_to_leave` (`radial` / `axial`).
    - Pass an optional `preceding_rotary_allowance_mm: Option<f64>` into `OperationMachinabilityContext` (default `None` for single-op calls so API stays backward-compatible).
    - When a single-depth (`!multiple_depths`) rotary finishing op follows a preceding rotary roughing op covering the same axial window, estimate effective `ap` as `(preceding_allowance + residual_cusp_allowance).max(0.15)` rather than full stock radius!
  - In `apply_machinability_fix`: when applying `MachinabilityFix::SetMaxStepdown`, also set `op.passes.multiple_depths = true` if `!op.passes.multiple_depths` so clicking "Apply Safe Fix" always resolves the deflection alert cleanly.

### 2. Rotary Arc & Angular-Rate Cycle-Time Parity (`crates/chip-cl/src/toolpath.rs`, `chip-project`)
- **Problem:** `ToolpathBuilder::finish()` (`toolpath.rs:765-779`) and `GeneratedToolpath::recompute_stats()` (`toolpath.rs:237-250`) compute:
  ```rust
  let len = seg.length_mm();
  est_cutting_time_sec += (len / feed_mm_min) * 60.0;
  ```
  ignoring `d_deg = (seg.end_rotary_deg - seg.start_rotary_deg).abs()`, rotary surface arc length `r_eff * d_deg.to_radians()`, and machine `max_rotary_rate_deg_min`. Meanwhile `chip-sim/src/timeline.rs:372-382` enforces all three—causing a 4.2× discrepancy between the Operation Tree (`1h 00m`) and Simulation Timeline (`4h 13m`)!
- **Change:**
  - Add an optional `max_rotary_rate_deg_min: f64` field (defaulting to `3_600.0 deg/min`, configurable via `ToolpathBuilder::with_max_rotary_rate_deg_min` and `GeneratedToolpath::recompute_stats_with_kinematics`) to `chip-cl/src/toolpath.rs`.
  - Compute per-segment rotary effective distance and duration identically to `chip-sim/src/timeline.rs:372-384`:
    - `s_arc = r_eff * d_deg.to_radians()`, `s_comb = len.hypot(s_arc)`
    - `dt_surface = s_comb / (feed_mm_min / 60.0)`
    - `dt_rotary = d_deg / (max_rotary_rate_deg_min / 60.0)`
    - `dt = dt_surface.max(dt_rotary)` (and rapid angular indexing uses `max_rotary_rate_deg_min`).
  - Thread `machine.kinematics.max_rotary_rate_deg_min` into `StrategyExecContext` / `ToolpathBuilder` from `chip-project` (`dispatcher.rs` and `pipeline.rs`).

---

## Verification Plan

1. **Advisor Unit Tests (`chip-cam`):**
   - Test a rotary roughing + single-depth rotary finishing sequence (`Rotary2Linear` with `0.4 mm` stock-to-leave followed by single-depth `Rotary4AxisSim` ball-nose finish on a `60 × 40 × 40 mm` box blank): verify Op 2 no longer produces a false `CRITICAL` tool-snap alert when preceded by Op 1 roughing, while a standalone single-depth rotary op *without* roughing still correctly triggers a deflection alert and `apply_machinability_fix` enables `multiple_depths = true` and clears the `CRITICAL` state.
   - Test that rotary `total_depth` is radial (`r_top - r_floor`), never full diameter (`top - bottom`).
2. **Cycle-Time Parity Tests (`chip-cl`, `chip-sim`):**
   - Assert `GeneratedToolpath.stats.total_est_time_sec` matches `chip-sim`'s `SimulationResult.total_time_sec` (excluding ATC tool-change time and acceleration corner-rounding overhead) within `±10%` on both `Rotary2Linear` and `Rotary4AxisSim` operations—eliminating the 4.2× mismatch.
3. **Full Crate Lint & Test Check:**
   - `cargo test --locked -p chip-cl -p chip-cam -p chip-sim -p chip-project`.
