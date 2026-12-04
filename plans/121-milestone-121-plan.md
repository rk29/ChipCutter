# Milestone 121 Implementation Plan — Off-Axis / Eccentric 4-Axis Reach & Under-Axis Finishing

## Goal

Fix simultaneous 4-axis (`OperationKind::Rotary4AxisSim`) machining on eccentric / off-axis rotary geometries (crankshafts, offset cams, multi-throw pins) where sections of the part do **not** enclose the rotary centerline `(Y=0, Z=0)`. Today, `rotary4axis_sim.rs` clamps cross-axis offset `c_cross` to `0.0` whenever `r_center == 0.0` and clamps tip height `z_rel >= 0.0`, leaving a permanent `+0.72 mm` uncut ridge along the entire underside of every off-axis cylinder and `+3–4.6 mm` excess fillets near crank-web transitions.

---

## Scope & Ownership

- **Crates:**
  - `chip-cam` (`crates/chip-cam/src/strategies/rotary4axis_sim.rs`, `crates/chip-cam/src/rotary/surface_drop.rs`, `crates/chip-cam/src/rotary/window.rs`)
  - `chip-sim` (Tri-Dexel verification tests exercising eccentric crankshaft geometry)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Exact `f64` drop-cutter collision avoidance against the full target mesh at every emitted `(u, c_cross, z_rel, θ)` pose (`drop_cutter_rotary_at` guarantees zero target-mesh gouging even when `z_rel < 0`).
  - Zero regression on centered/star-shaped rotary parts (`v3_rotary_4axis_sim.nc` golden remains byte-identical when no off-axis centerline void exists).

---

## Proposed Changes

### 1. Detect Eccentric / Off-Axis Centerline Voids (`surface_drop.rs`, `rotary4axis_sim.rs`)
- **Problem:** In `compute_cross_offset_field` (`rotary4axis_sim.rs:568-576`) and `smooth_cross_offset_grid` (`rotary4axis_sim.rs:397-407`):
  - `let r_raw = r_center[it][iu].max(0.0); if r_raw <= r_floor + 1e-4 { continue; }` skips lateral overhang probing whenever the rotary centerline passes through empty air beneath an eccentric journal or crankpin.
  - `let cell_limit = r_center[it][iu].max(0.0).min(max_safe_cross);` hard-clamps `c_cross = 0.0` in those cells, completely preventing simultaneous `Y`-axis shifting toward the side wall/underside of the off-axis cylinder.
- **Change:**
  - Detect when an axial slice has an **eccentric off-axis void** (some angles at `iu` have `r_center <= r_floor + 1e-4` while other angles at the same `iu` have `r_center > r_floor + 0.5 mm`).
  - For non-eccentric (centered) slices, keep the existing `cell_limit = r_center.min(max_safe_cross)` behavior verbatim so centered parts & Phase 5 goldens stay 100% bit-identical.
  - For eccentric void cells (`r_center <= r_floor + 1e-4` on a slice with off-axis material):
    - Probe a symmetric lateral fan `c ∈ [-c_void_lim, +c_void_lim]` (where `c_void_lim = max_safe_cross.min(r_slice_max * sin_max_tilt + tool_r)`) using `drop_cutter_rotary_at` at the extended void floor `z_void_floor`.
    - Identify the nearest side-wall / underside contact boundary where the cutter transitions from air (`z_cand <= z_void_floor + 1e-3`) to tangent contact against the off-axis cylinder flank, and steer `c_cross` smoothly into the collision-free tangent offset (e.g., `Y = ±0.91 mm` for a `Ø3.175 mm` cutter clearing the `Y = ±2.50 mm` underside of an `R = 7.5 mm` crankpin at `A = 90°/270°`!).
  - Relax `smooth_cross_offset_grid`'s `cell_limit` on eccentric void cells to `c_void_lim` (while still enforcing the `max_dc_th` / `max_dc_u` smoothness rate limits so Y/A motion remains C1-continuous with zero jerks).

### 2. Controlled Negative-Z Tip Clearance for Ball/Bull-Nose Cutters in Off-Axis Voids (`surface_drop.rs`, `rotary4axis_sim.rs`)
- **Problem:** `r_floor = (bottom_z_wcs - rot.center_wcs.z).max(0.0)` (`window.rs:480`) prevents the tool tip from ever going below `Z = rot.center_wcs.z` (`0.0`). For a ball-nose cutter (`R_ball = 1.5875 mm`), cutting a horizontal underside or vertical tangent plane at `Z = 0.0` requires the ball equator (`z_center = z_tip + R_ball`) to reach `Z = 0.0`, which places the tool tip at `z_tip = -R_ball` (`-1.5875 mm`). Stopping `z_tip` at `0.0` forces the rounded tip to leave a `+0.72 mm` residual cusp at `Z = ±1.78 mm`!
- **Change:**
  - Compute a safe under-axis tip allowance for eccentric void cells in `rotary4axis_sim.rs`:
    `z_rel_min = -(cutter.corner_radius_mm().max(0.5 * cutter.max_radius_mm())).min(flute_reach_margin)` whenever `ctx.heights.bottom_z_wcs < rot.center_wcs.z - 1e-4` (e.g., `ModelBottom = -17.5 mm`), gated by:
    1. Full-mesh `drop_cutter_rotary_at(..., z_floor = center_z + z_rel_min)` so the cutter tip/flutes can **never** gouge the opposite lobe or web below `Z = 0`.
    2. Explicit flute-length & holder clearance check (`z_max_part - z_tip <= flute_length_mm`) so shank/holder collisions are impossible.
  - Ensure `clamp_to_shell` and `effective_radius_mm` handle `z_rel < 0` cleanly (`c.hypot(z).max(1.0)`).

### 3. Preserve Web-to-Pin Transition Reach (`rotary4axis_sim.rs`)
- Ensure `refine_4axis_segment` checks quarter-points on steep eccentric transitions (`|d_z| > 0.25` or `|d_c| > 0.25`) so the cutter follows the vertical crank-web walls cleanly down into the off-axis pin throat without bridging or gouging.

---

## Verification Plan

1. **Programmatic Eccentric Crankshaft Tri-Dexel Oracle Test (`chip-sim`):**
   - Construct a programmatic eccentric multi-throw crankshaft fixture (`X:[8..60]`, two `R = 7.5 mm` end journals centered at `Z = -10 mm`, center `R = 7.5 mm` crankpin centered at `Z = +10 mm`, two connecting webs at `X = 18..24` and `44..50`, rotary axis at `Y = 0, Z = 0`).
   - Run Op 1 (`Rotary2Linear` roughing with `0.4 mm` stock-to-leave) + Op 2 (`Rotary4AxisSim` ball-nose finish with `use_cusp_height = true`).
   - Assert via `chip-sim` Tri-Dexel metrology:
     - **Zero critical crashes/gouges** (`max_gouge_mm <= 0.05 mm`).
     - Underside crankpin excess at `X = 34, Y = 0, Z = +2.5` drops from **`+0.723 mm` down to `<= 0.08 mm`**!
     - Overall part-window `in_tolerance_surface_pct` improves from **`53.3%` to `>= 90%`**!
2. **Centered Rotary Golden Parity:**
   - Confirm `v3_rotary_4axis_sim.nc` and all existing rotary BDD tests remain 100% byte-identical and passing.
