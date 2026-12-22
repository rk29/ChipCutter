[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m3 — 6-Backend CPU/GPU Stock Simulation Parity

## Goal

Propagate the exact canonical `TaperedBall` and reconciled `Conical` profiles from `AnalyticCutterEnvelope` across all **6** stock simulation backends — **CPU & GPU Heightfield**, **CPU & GPU Tri-Dexel**, and **CPU & GPU Cylindrical Rotary** — plus `chip-sim` surface cutting-speed/finish evaluation. Pack **`SHAPE_TAPERED_BALL = 9`** into the existing 64-byte (`4 × 16B`) `#[repr(C)]` Pod `GpuToolProfile` with zero layout expansion, and lock in automated CPU-vs-GPU parity and analytical groove-width metrology tests on both a **`20°` 0.1 mm-tip V-engraving bit** and a **`5°` tapered ball-nose cutter**.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m3` / `../ChipCutter-wt-p49-m3` (**Wave 2** — parallel & disjoint from `p49-m2` and `p49-m4`)
- **Crates & Files Owned:**
  - `crates/chip-stock/src/types.rs` (`1,241` LOC):
    - Verify `RadialCutterProfile` delegates `tip_to_envelope_dz`, `cutting_z_interval_at_radius`, `cutting_radius_at_dz`, `cutting_radius_mm`, and `effective_reach_mm` 100% cleanly to `AnalyticCutterEnvelope` for `TaperedBall` and reconciled `Conical` (zero secondary radius clamping or stale `diameter_mm` reads).
  - `crates/chip-stock/src/heightfield/sweep.rs` (`706` LOC), `crates/chip-stock/src/tridexel/sweep/{cardinal.rs, oriented.rs}`, `crates/chip-stock/src/cylindrical/sweep.rs` (`307` LOC):
    - Audit and update all 3 CPU sweepers for `CutterEnvelopeShape::TaperedBall` and reconciled `Conical`:
      - **CPU Heightfield (`heightfield/sweep.rs`):** verify swept lower profile queries `profile_dz_at_radius(r)` and `flute_length_mm` bounds cleanly for `TaperedBall` (including curved-tip chord/arc sweeps) and reconciled `Conical`.
      - **CPU Tri-Dexel (`tridexel/sweep/cardinal.rs` & `oriented.rs`):** handle `CutterEnvelopeShape::TaperedBall` in X/Y/Z cardinal axis sweeps (`cutting_radius_at_dz(dz)` for X/Y lateral rays, `cutting_z_interval_at_radius(r)` for Z rays) and arbitrary oriented rotary poses (`oriented.rs` ray-vs-revolved-profile intersection for sphere cap + tapered cone flank).
      - **CPU Cylindrical Rotary (`cylindrical/sweep.rs`):** handle `CutterEnvelopeShape::TaperedBall` radial contact `profile_dz_at_radius(r)` and `cutting_radius_at_dz(dz)` identically to `AnalyticCutterEnvelope`.
  - `crates/chip-stock/src/gpu/types.rs` (`651` LOC):
    - Add `pub const SHAPE_TAPERED_BALL: u32 = 9;` and pack `CutterEnvelopeShape::TaperedBall` inside `GpuToolProfile::from_tool_spec` using the existing 4 parameter slots (preserving exact 64-byte / 16-byte-aligned Pod layout verified by `gpu_struct_layouts_are_16_byte_aligned_and_match_wgsl_offsets`):
      - `param0 = ball_radius_mm as f32` ($R$)
      - `param1 = tan_taper_angle as f32` ($\tan\alpha$)
      - `param2 = z_tan_mm as f32` ($z_{\text{tan}} = R(1 - \sin\alpha)$)
      - `param3 = r_tan_mm as f32` ($r_{\text{tan}} = R\cos\alpha$)
      - *(Note: `cutting_radius_mm` already carries `r_top`, and `flute_length_mm` already carries $L_f$; if `flat_radius_mm == 0` in stock simulation — since stock sim runs nominal tool geometry with zero stock-to-leave — these 4 floats are 100% exact!)*
      - Also verify `SHAPE_CONICAL` packs reconciled `cutting_radius_mm = upper_radius_mm` and `param0 = tip_radius_mm`, `param1 = tan_half_angle`, `param2 = cot_half_angle` with `dz` bounded by `flute_length_mm`.
  - `crates/chip-stock/src/gpu/heightfield_sweep.wgsl` (`581` lines):
    - Add `const SHAPE_TAPERED_BALL: u32 = 9u;` and exact `case SHAPE_TAPERED_BALL:` in `profile_dz_at_radius(prof, r)`:
      - If `r <= prof.param3` (`r_tan`): `return R - sqrt(max(0.0, R*R - r*r));`
      - Else (`r <= prof.cutting_radius_mm`): `return min(prof.flute_length_mm, z_tan + (r - r_tan) / max(tan_a, 1e-6));`
    - Cap `SHAPE_CONICAL` `dz` against `prof.flute_length_mm` consistently with reconciled `upper_radius_mm`.
  - `crates/chip-stock/src/gpu/tridexel_sweep.wgsl` (`2,384` lines) & `crates/chip-stock/src/gpu/tridexel.rs` (`2,260` LOC):
    - Add `const SHAPE_TAPERED_BALL: u32 = 9u;` in `tridexel_sweep.wgsl` for both `profile_dz_at_radius` (Z-axis rays & oriented ray lower envelope) and `cutting_radius_at_dz` (X/Y-axis lateral rays & oriented ray flank evaluation):
      - `cutting_radius_at_dz`: if `dz <= z_tan`, `sqrt(max(0.0, 2.0 * R * dz - dz * dz))`; else `min(prof.cutting_radius_mm, r_tan + (dz - z_tan) * tan_a)`.
    - Keep WGSL additions compact and modular; keep `gpu/tridexel.rs` edits minimal (staying well below `2,500` LOC).
  - `crates/chip-stock/src/gpu/cylindrical_sweep.wgsl` (`377` lines):
    - Add `const SHAPE_TAPERED_BALL: u32 = 9u;` matching the exact `profile_dz_at_radius` / `cutting_radius_at_dz` formulas used in Heightfield and Tri-Dexel.
  - `crates/chip-sim/src/{driver.rs, surface_finish.rs, timeline.rs}`:
    - Update `surface_finish.rs` (`989` LOC) to evaluate `CutterEnvelopeShape::TaperedBall` effective contact diameter (`D_eff(theta, dz)`) and `driver.rs` (`831` LOC) / `timeline.rs` for `TaperedBallEndmill`.
  - **Dedicated Integration Tests (`crates/chip-stock/tests/tapered_cutter_parity.rs`):**
    - Add deterministic unit/integration tests covering:
      1. **Analytical Groove-Width Metrology (`20°` 0.1 mm-tip V-engraving bit):** linear slot cut at multiple depths $d \in \{0.5, 1.5, 3.0\}$ mm in box stock; verify measured carved surface groove top width matches $w_{\text{theory}}(d) = d_{\text{tip}} + 2 d \tan(10^\circ)$ within grid-cell tolerance across CPU Heightfield, GPU Heightfield, CPU Tri-Dexel, and GPU Tri-Dexel.
      2. **Analytical Groove-Width & Bottom-Radius Metrology (`5°` R0.5 mm tapered ball nose):** linear slot cut at both shallow spherical depth ($d < z_{\text{tan}}$) and deep tapered-flank depth ($d = 4.0\text{ mm} > z_{\text{tan}}$); verify carved top width matches $2(r_{\text{tan}} + (d - z_{\text{tan}})\tan 5^\circ)$ and floor depth matches exact tip depth across CPU/GPU Heightfield and CPU/GPU Tri-Dexel.
      3. **Flute-Capped `Conical` Agreement:** short-flute `20°` V-bit where nominal diameter exceeds `tip + 2 * L_f * tan(10°)`; verify CPU and GPU Heightfield/Tri-Dexel produce identical removed volumes with zero phantom mushroom undercut.
      4. **4th-Axis Cylindrical Rotary Parity:** rotary groove cut with `5°` tapered ball nose; verify CPU vs. GPU Cylindrical removed volume and radial profile parity within `< 1.5%`.
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-stock -p chip-sim
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-stock --features gpu-compute --test tapered_cutter_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-stock -p chip-sim --all-targets -- -D warnings
```
