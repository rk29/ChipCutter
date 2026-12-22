[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m2 — CAM Tapered-Ball & Conical Engine Parity

## Goal

Bring every path-generation, contact-geometry, validation, cutting-physics, and reach-analysis subsystem in `chip-cam` into 100% parity with `AnalyticCutterEnvelope` from `p49-m1`. Add exact **`SurfaceCutterShape::TaperedBall`** triangle/edge contact and horizontal Minkowski disk dilation in `surface3d`, cusp-height stepover and gouge-safe chord simplification for tapered ball-nose cutters, full operation compatibility across 3D/rotary/deburring strategies, tapered wall clearance in `deburr3d`, tapered bending-stiffness modeling in `machinability_physics`, and tip-vs-upper clearance checks in `reach_analysis`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m2` / `../ChipCutter-wt-p49-m2` (**Wave 2** — parallel & disjoint from `p49-m3` and `p49-m4`)
- **Crates & Files Owned (`crates/chip-cam/src/`):**
  - `surface3d/cutter.rs` (`583` LOC):
    - Add `SurfaceCutterShape::TaperedBall { flat_radius_mm, ball_radius_mm, upper_radius_mm, taper_angle_rad, z_tan_mm, r_tan_mm }`.
    - Derive `SurfaceCutterProfile::shape`, `with_extra_radial_margin`, and `with_radial_shrink` directly from `AnalyticCutterEnvelope::shape()` (removing duplicated dilation/shrink math drift and verifying `profile_height_at_radius(d) == envelope.profile_dz_at_radius(d)` to `< 1e-9 mm`).
    - Ensure `max_radius_mm()` returns `upper_radius_mm` (the full upper cutting radius at `flute_length_mm`, not just `ball_radius_mm`), so BVH query radii and overhang guards protect steep walls from upper-cone gouges!
    - Remove the `.max(1.0)` flute-length clamp in `SurfaceCutterProfile::from_tool_geometry` (line 188: use `envelope.flute_length_mm()` directly) so sub-1 mm micro-flute lengths stay exact.
  - `surface3d/drop_cutter.rs` (`646` LOC):
    - Implement exact plane interior contact for `SurfaceCutterShape::TaperedBall`:
      - Let surface slope $s = \|\mathbf{n}_{xy}\| / n_z$ and cone flank slope $s_{\text{cone}} = \cot\alpha = 1 / \tan\alpha$.
      - If $s < s_{\text{cone}}$: contact lies on the spherical ball cap at exact tangent radius $d^* = r_{\text{flat}} + R \cdot \|\mathbf{n}_{xy}\|$ (since $\frac{dh}{dr} = \frac{dr}{\sqrt{R^2 - dr^2}} = s \implies dr = R \|\mathbf{n}_{xy}\| \le r_{\text{tan}}$).
      - If $s > s_{\text{cone}}$: contact lies at the upper cone rim $d^* = r_{\text{upper}}$.
      - If $s \approx s_{\text{cone}}$: evaluate both $r_{\text{flat}} + r_{\text{tan}}$ and $r_{\text{upper}}$ (exact line contact along the cone generator).
    - Implement exact edge contact (`drop_cutter_edge_contact_shape`) for `SurfaceCutterShape::TaperedBall`:
      - Evaluate critical ring transitions at `d(t) == flat_radius_mm` (when `flat_radius_mm > 0`) and `d(t) == flat_radius_mm + r_tan_mm` (sphere-to-cone tangency transition).
      - Evaluate exact closed-form stationary point on the spherical cap (or golden-section unimodal maximization when `flat_radius_mm > 0`) AND exact closed-form cone stationary point (`k = m * tan(alpha)`, `|k| < 1`) on the conical flank `[r_flat + r_tan, r_upper]`.
  - `surface3d/chords.rs` (`453` LOC):
    - `stepover_for_cusp_height`: for `SurfaceCutterShape::TaperedBall { ball_radius_mm, taper_angle_rad, .. }`, compute cusp stepover from the spherical tip radius `ball_radius_mm` when `cusp_mm <= z_tan_mm`, transitioning cleanly to the conical flank formula `2.0 * (r_tan_mm + (cusp_mm - z_tan_mm) * taper_angle_rad.tan())` when `cusp_mm > z_tan_mm` (so deep-scallop rough/semi-finish passes also stay exact).
    - `simplify_3d_polyline_gouge_safe`: treat `TaperedBall` as a curved-tip cutter using `ball_radius_mm` for chord `|dz|` protection.
  - `surface3d/mod.rs` (`527` LOC):
    - Add sub-micron drop-cutter contact tests (`< 1e-9 mm`) for `TaperedBall` on flat planes (`0°`), gentle ramps (`< 90° - α`, sphere contact), exact tangent ramps (`== 90° - α`), steep ramps (`> 90° - α`, upper-cone contact protecting steep walls!), sharp convex edges, and horizontal Minkowski stock-to-leave dilation (`radial > 0, axial > 0`).
  - `strategies/waterline3d.rs` (`1,246` LOC) & `strategies/rotary4axis_sim/void_probe.rs` (`158` LOC) & `strategies/pencil3d.rs` (`912` LOC) & `strategies/vcarve.rs` (`1,387` LOC) & `strategies/chamfer_trace.rs` (`540` LOC):
    - Handle `SurfaceCutterShape::TaperedBall` / `CutterGeometry::TaperedBallEndmill` cleanly in waterline Z-slice push-cutter offsets, rotary void probing, pencil corner-radius selection (`ball_radius_mm = 0.5 * tip_diameter_mm`), and curve-trace engraving.
  - `operation.rs` (`844` LOC) & `validation.rs` (`568` LOC):
    - Update `OperationStrategy::is_tool_compatible` so `TaperedBallEndmill` is compatible with 3D surface finishing & clearing (`Parallel3D`, `Scallop3D`, `Waterline3D`, `Pencil3D`, `Adaptive3D`), 4th-axis rotary (`Rotary2Linear`, `Rotary4AxisSim`, `Indexed3Plus1`), `CurveTrace`, `Contour2D`, `Pocket2D`, and `Deburr3D` (top-side edges), while remaining cleanly disallowed for dedicated strategies (`Drill`, `ThreadMill`, `SlotUndercut`, `Dovetail`, `Face`, `VCarve`).
    - Update `validation.rs` checks for `TaperedBallEndmill` (flute reach, tapered wall angle advisories) and reconciled `ChamferMill` (`flute_length_mm` cone height vs. requested chamfer depth).
  - `strategies/deburr3d/{mod.rs, contact.rs, trim.rs}`:
    - Support `CutterGeometry::TaperedBallEndmill` in `solve_deburr_tool_tip` (using sphere tip radius `R = 0.5 * tip_diameter_mm` for top-side edge contact when contact angle sits on the hemisphere, and rejecting steep underside contacts) and check upper tapered-flank clearance in `trim.rs` using `AnalyticCutterEnvelope::cutting_radius_at_dz` so steep adjacent walls are never clipped by the widening taper.
  - `machinability_physics.rs` (`1,098` LOC):
    - Model tapered-beam bending stiffness for `TaperedBallEndmill` and `ChamferMill`: compute effective equivalent cantilevered core diameter accounting for the linear taper from `tip_diameter_mm` up to `r_top` / `shank_diameter_mm` (yielding physically realistic higher stiffness & lower deflection than a straight micro-ball endmill of the same tip diameter, while still flagging excessive stickout).
  - `reach_analysis.rs` (`1,006` LOC), `feed_opt.rs` (`1,179` LOC), & `boundary_preview.rs` (`1,543` LOC):
    - In `reach_analysis.rs`, evaluate internal fillet fit using `tip_diameter_mm` (tip radius) while checking deep vertical-wall clearance against the tapered envelope `cutting_radius_at_dz(depth)` so walls steeper than `(90° - taper_angle_deg)` or deeper than flute reach are flagged accurately!
    - Update `feed_opt.rs` and `boundary_preview.rs` for `TaperedBallEndmill` (no fallback regressions).
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cam --all-targets -- -D warnings
```
