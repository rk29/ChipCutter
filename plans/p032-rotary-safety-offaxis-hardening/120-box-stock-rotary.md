# Milestone 120 Implementation Plan — Box-Stock Rotary Corner Safety & Stock-Aware Multi-Depth Roughing

## Goal

Eliminate two severe 4th-axis rotary roughing defects uncovered on eccentric square-stock parts (e.g., an eccentric multi-throw crankshaft machined from a `60 × 40 × 40 mm` fixed box blank):
1. **Box-stock corner crash (`8.93 mm` first-pass overload):** Default `HeightReference::StockTop` on rectangular/square stock accidentally triggers `r_ceiling_override` at the flat face (`aabb.max.z = 20 mm`) instead of the circumscribed rotating corner radius (`stock_outer_radius_mm = 28.284 mm`), causing pass 1 to plunge directly into all four solid corners.
2. **Extreme multi-depth redundancy (`285k+` segments, `1,426` turns, `4h+` cycle time):** Concentric roughing levels blindly re-trace the entire `[u_start, u_end]` spiral at finish tolerance (`0.005 mm`) even across surfaces already cleared by earlier passes and empty air between box flats and corner radius.

---

## Scope & Ownership

- **Crates:**
  - `chip-cam` (`crates/chip-cam/src/rotary/window.rs`, `crates/chip-cam/src/rotary/mod.rs`, `crates/chip-cam/src/strategies/rotary2linear.rs`, `crates/chip-cam/src/strategies/rotary4axis_sim.rs`)
  - `chip-project` / `chip-cli` (only if `RotaryWindowInput` call sites require passing `top_height_ref` or stock shape)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - 100% byte-for-byte parity on existing cylindrical-stock Phase 5 golden G-code tests (`v3_rotary_4axis_sim.nc`, `v3_rotary_wrapped.nc`, `v3_rotary_indexed_shaft.ngc`) unless explicitly improved and verified gouge-free.
  - Mandatory chuck keep-out guard (`validate_toolpath_rotary_chuck_clearance`) remains strictly enforced.

---

## Proposed Changes

### 1. Fix Rotary `StockTop` Resolution on Rectangular / Box Stock (`window.rs`, `rotary2linear.rs`, `rotary4axis_sim.rs`)
- **Problem:** In `resolve_rotary_window` (`crates/chip-cam/src/rotary/window.rs:480-486`) and both rotary strategies (`rotary2linear.rs:95-98`, `rotary4axis_sim.rs:107-110`), `r_ceiling` compares `ctx.heights.top_z_wcs` against `rot.center_wcs.z + rot.stock_outer_radius_mm`. For a `40 × 40 mm` `FixedBox` stock centered at `Z = 0`, `HeightReference::StockTop` with `offset = 0.0` evaluates to `top_z_wcs = +20.0 mm < 28.284 mm`, so `r_ceiling_override` clamps `r_rough_top = 20.0 mm` and skips all roughing passes through the corners `[28.284 .. 20.0 mm]`.
- **Change:**
  - Pass `top_height_ref: HeightReference` and `top_offset_mm: f64` (from `ctx.op.heights.top`) into `RotaryWindowInput`.
  - When `top_height_ref == HeightReference::StockTop`, compute the rotary radial top from the circumscribed stock envelope:
    `r_top_requested = rot.stock_outer_radius_mm + top_offset_mm`.
  - Only engage `r_ceiling_override` when the resolved radial top is genuinely lower than `rot.stock_outer_radius_mm - 1e-6` (e.g., negative `StockTop` offset, `ModelTop`, `Selection`, or explicit `Origin` height).
  - Update `resolve_rotary_window_for_preview` (`crates/chip-cam/src/boundary_preview.rs`) identically so the 3D viewport radial-window preview matches toolpath generation.

### 2. Stock-Aware Multi-Depth Air-Cut & Already-Cleared Skipping (`rotary2linear.rs`, `rotary4axis_sim.rs`)
- **Problem:** For each radial roughing level `r_ceil` in `radial_levels`, both `emit_continuous_spiral` / `emit_axial_parallel` (`rotary2linear.rs:466-499, 582-654, 752-805`) and `emit_simultaneous_spiral` / `emit_helical_flowline` (`rotary4axis_sim.rs:1061-1100, 1182-1254, 1357-1424`) emit the entire `base_refined` trajectory clamped to `r.max(r_ceil)`. On deep eccentric shafts (`r_min_surf = 0.0`, `max_stepdown = 0.65 mm`), this produces 30–44 full-length passes that re-trace already-finished surfaces (e.g., crank webs and outer crowns) dozens of times and spin through 360° of empty air around box corners.
- **Change:**
  - Add a pure helper `eval_rotary_stock_radius_mm(stock: &ResolvedStockGeometry, rot: &ResolvedRotaryConfig, u: f64, theta_deg: f64) -> f64` in `crates/chip-cam/src/rotary/mod.rs` (exact analytical ray exit for `Box` and `Cylinder` stock, matching `chip-stock`'s `eval_initial_stock_radius`).
  - For every roughing level (`li + 1 < n_levels`, keeping the final `FinishCut` pass 100% continuous over the full window for blemish-free finish):
    - Determine active cutting points along the strip where:
      1. `r_target(u, θ) < r_prev_ceil - 0.02` (not already finished on an earlier pass), **AND**
      2. `r_ceil < r_stock(u, θ) + 0.05` (actually inside raw stock — skips pure air along box flats when `r_ceil > box_half_width`).
    - Pad each contiguous active engagement run by a small lead-in/lead-out angular/axial margin (`>= tool_r`) and merge runs separated by short gaps (`<= 15°` or `<= tool_d`) to avoid chatter-inducing micro-retracts.
    - Partition disconnected active runs cleanly with safe radial lifts (`r_link = (r_prev_ceil + 2.0).min(safe_z_rel)`) and shortest-path or monotonic angular advance—never emitting redundant revolutions over completely cleared axial zones (such as finished crank webs once `r_ceil < 5.0 mm`).
  - Use a roughing chord-decimation tolerance `rough_tol = smooth_tol.max(0.05)` (still strictly convex-gouge-safe via the existing `0.002 mm` convex guard) on all roughing levels (`li + 1 < n_levels`), reserving tight `smooth_tol` (`0.005 mm`) for the final finish pass.

---

## Verification Plan

1. **Box-Stock First-Pass Safety Unit & Sim Test (`chip-cam`, `chip-sim`):**
   - Build a programmatic `40 × 40 × 60 mm` box stock + eccentric shaft fixture with `HeightReference::StockTop` (`offset = 0.0`) and `max_stepdown = 0.65 mm`.
   - Assert the first roughing pass starts within `1 × max_stepdown` of `R_stock = 28.284 mm` (i.e., `Z_first >= 27.6 mm`, never plunging to `19.35 mm`!).
   - Verify via `chip-sim` Tri-Dexel simulation: zero critical rapid crashes, zero target gouges (`<= 0.05 mm`), and maximum single-pass radial depth of cut on box corners `<= max_stepdown + 0.05 mm`.
2. **Efficiency Regression Benchmarks (`chip-cam`):**
   - On the programmatic eccentric crankshaft fixture (`60 × 40 × 40 mm` fixed box stock, `max_stepdown = 0.65 mm`, `Ø3.175 mm` flat endmill), verify segment count and total rotary revolutions drop by **`>= 50%`** (target: `< 100k` segments and `< 1.5h` simulated cycle time vs. `285k` segments / `4h 13m` baseline) with equal or better final stock volume and zero gouges.
3. **Existing Golden Parity:**
   - Run `cargo test --locked -p chip-cam -p chip-cli` confirming all cylindrical-stock rotary golden tests remain green.
