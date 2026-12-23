[Phase 50 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p50-m1 — Unified Tool Holder & Full-Assembly Geometry

## Goal

Establish a **single canonical tool-holder and full-assembly geometric representation** in `chip-tools` (`HolderProfile` + `ToolAssemblyEnvelope::revolved_assembly_profile()` with `ProfileZone::Holder`) and consume it identically across `chip-cam`, all 6 `chip-stock` CPU/GPU sweep kernels, `chip-gui`'s 3D viewport cutter mesh, and `chip-gui`'s 2D Tool Library schematic. Eliminates four confirmed divergences at `v0.49.0`:

1. `chip-stock` (`RadialCutterProfile` & `GpuToolProfile`) flattens the holder to a single constant cylinder (`holder_nut_radius_mm`), dropping the tapered cone and `1.25×` wider upper holder body enforced by `chip-cam`—so stock simulation misses upper-holder collisions detected by CAM clearance checks.
2. Oriented Tri-Dexel sweeps (`crates/chip-stock/src/tridexel/sweep/oriented.rs` and `crates/chip-stock/src/gpu/tridexel_sweep.wgsl`) cap holder collision height at `stickout + 40.0 mm`, whereas Heightfield and Cardinal sweeps extend upward to `+∞`.
3. `crates/chip-gui/src/viewport/tool_mesh.rs:84-91` hardcodes a phantom `6.0 mm` collet chamfer (`(nut_r, stickout_z + 6.0)`) above `stickout_z` where `ToolAssemblyEnvelope` and every collision kernel have a flat step at `stickout_z`—showing visual clearance in 3D where verification flags a critical `HolderCollision`.
4. `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` renders revolved cutter silhouettes over `ProfileExtent::OverallLength` (migrated to `revolved_profile()` in Phase 49, already giving true `BullNoseEndmill` and `FaceMill` profiles) but omits holder/collet geometry and stickout callouts entirely.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-50-m1` / `../ChipCutter-wt-p50-m1` (**Wave 1** — disjoint from `p50-m2` and `p50-m3`)
- **Crates & Files Owned:**
  - `crates/chip-tools/src/envelope/holder.rs` (**new submodule** keeping `envelope/mod.rs` well under `2,000` LOC):
    - Define `HolderProfile`:
      - `stickout_length_mm: f64`
      - `nut_radius_mm: f64`
      - `body_radius_mm: f64` (`nut_radius_mm * 1.25`)
      - `cone_z0_mm: f64` (`stickout_length_mm + 18.0`)
      - `cone_z1_mm: f64` (`stickout_length_mm + 28.0`)
      - `visual_body_top_z_mm: f64` (`cone_z1_mm + 14.0`, used strictly for finite visual termination while collision queries extend upward to `+∞` at `body_radius_mm`)
    - Provide exact analytic methods on `HolderProfile`:
      - `radius_at_dz(&self, dz: f64) -> Option<f64>` (`None` for `dz < stickout_length_mm`, `nut_radius_mm` on `[stickout, cone_z0]`, linear cone on `(cone_z0, cone_z1)`, `body_radius_mm` for `dz >= cone_z1`)
      - `min_dz_for_radius(&self, r_eff: f64) -> Option<f64>` (exact inverse: `stickout_length_mm` for `r <= nut_radius_mm`, interpolated cone height for `nut_radius_mm < r <= body_radius_mm`, `None` for `r > body_radius_mm`)
      - `revolved_stations(&self, shank_top_r_mm: f64) -> Vec<ProfileStation>` emitting the exact flat step `(shank_top_r_mm, stickout_z) -> (nut_r, stickout_z) -> (nut_r, cone_z0) -> (body_r, cone_z1) -> (body_r, visual_body_top_z) -> (0.0, visual_body_top_z)` tagged `ProfileZone::Holder` (zero phantom `6 mm` chamfer!).
  - `crates/chip-tools/src/envelope/profile.rs` (`597` LOC) & `crates/chip-tools/src/envelope/mod.rs` (`1,873` LOC) & `crates/chip-tools/src/lib.rs`:
    - Add `ProfileZone::Holder` to `ProfileZone`.
    - Store `pub holder: HolderProfile` on `ToolAssemblyEnvelope` (preserving existing convenience accessors or public field parity so `chip-cam` compiles cleanly with zero behavior drift).
    - Add `ToolAssemblyEnvelope::revolved_assembly_profile(&self, arc_segments: usize) -> Vec<ProfileStation>` combining `self.envelope.revolved_profile(ProfileExtent::Stickout { stickout_length_mm: self.stickout_length_mm }, arc_segments)` with `self.holder.revolved_stations(top_r)`.
    - Re-export `HolderProfile` from `chip-tools`.
  - `crates/chip-stock/src/types.rs` (`1,241` LOC):
    - Replace single-cylinder `holder_radius_mm` reliance in `RadialCutterProfile` with full `holder: HolderProfile` delegation from `ToolAssemblyEnvelope`:
      - `holder_radius_at_dz(&self, dz: f64) -> Option<f64>`
      - `holder_min_dz_for_radius(&self, r_eff: f64) -> Option<f64>`
      - `holder_max_radius_mm(&self) -> f64` (`self.assembly.holder.body_radius_mm`)
      - Fix `max_assembly_radius_mm(&self)` to return `self.assembly.max_assembly_radius_mm()` (including the `1.25×` `holder_body_radius_mm`!).
  - `crates/chip-stock/src/heightfield/sweep.rs` (`706` LOC), `crates/chip-stock/src/cylindrical/sweep.rs` (`308` LOC), `crates/chip-stock/src/tridexel/sweep/{cardinal.rs,oriented.rs,replay.rs}` (`1,569` / `633` / `306` LOC):
    - Update all 3 CPU stock sweepers to evaluate full `HolderProfile` (`nut` + tapered cone + `1.25×` upper body) for holder collision checks and bounding-box expansion (`holder_max_radius_mm()`).
    - Remove the arbitrary `stickout + 40.0` axial cap in `tridexel/sweep/oriented.rs` (lines 62, 330) by sweeping the upper holder ray/cylinder across the full stock-projected axial interval above `stickout_length_mm` (matching Heightfield and Cardinal `+∞` semantics).
  - `crates/chip-stock/src/gpu/types.rs` (`741` LOC), `crates/chip-stock/src/gpu/{heightfield.rs,cylindrical.rs,tridexel.rs}` (`785` / `938` / `2,260` LOC), and `crates/chip-stock/src/gpu/{heightfield_sweep.wgsl,cylindrical_sweep.wgsl,tridexel_sweep.wgsl}` (`594` / `393` / `2,408` LOC):
    - Extend `GpuToolProfile` cleanly from `64` bytes (`4 × 16B`) to `80` bytes (`5 × 16B`, `#[repr(C)] bytemuck::Pod`) by adding one 16-byte row: `holder_body_radius_mm: f32`, `holder_cone_z0_mm: f32`, `holder_cone_z1_mm: f32`, `_pad1: f32` (matching WGSL `struct ToolProfile` identically across all 3 shaders).
    - Add a concise shared WGSL `holder_min_dz_for_radius(prof, r)` / `holder_radius_at_dz(prof, dz)` helper in each shader, expand tile/AABB sweep radii to `max(r_cut, prof.holder_body_radius_mm)`, and remove the `stickout + 40.0` cap in `tridexel_sweep.wgsl` (lines 1677, 2325).
    - Add a dedicated integration test file `crates/chip-stock/tests/holder_envelope_parity.rs` (keeping `gpu/tridexel.rs` at `<= 2,300` LOC) verifying upper-holder cone/body collision parity between `chip-tools`/`chip-cam` and all 6 CPU/GPU sweepers, plus oriented collisions at `stickout + 50 mm`.
  - `crates/chip-gui/src/viewport/tool_mesh.rs` (`508` LOC):
    - Replace the manual `holder_pts` vector (and phantom `(nut_r, stickout_z + 6.0)` chamfer) by iterating `ToolAssemblyEnvelope::from_tool(tool).revolved_assembly_profile(CANONICAL_TOOL_MESH_ARC_SEGMENTS)` and mapping `ProfileZone::Holder => holder_color`.
    - Add unit test verifying that at `z = stickout_z`, the 3D mesh reaches `holder_nut_radius_mm` with zero `6 mm` chamfer gap, and matches `ToolAssemblyEnvelope::radius_at_dz` within `0.01 mm` across flutes, neck, shank, collet nut, holder cone, and upper body.
  - `crates/chip-gui/src/panels/tool_library/geometry_editor.rs` (`1,212` LOC — schematic section lines `896-1212` only):
    - Update `canonical_2d_schematic_stations_mm` / `build_schematic_zone_polygons` and `draw_cutter_schematic` to include canonical `ProfileZone::Holder` stations (subtle anodized collet/holder silhouette starting cleanly at `stickout_length_mm`, preserving the cutter's full `overall_length_mm` reference inside the collet or clamping cleanly at stickout + holder preview) and display `Stick: <len>` in `schematic_callout_lines`.
    - Add unit test asserting `<= 0.01 mm` parity between the 2D schematic's `ProfileZone::Holder` silhouette and `ToolAssemblyEnvelope::revolved_assembly_profile()`.
- **Incoming `@ignore` Scenarios Covered (untagged in `p50-m6`):**
  - `behavior/simulation/tool_holder_envelope_parity.feature` (`5` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-tools -p chip-stock -p chip-sim -p chip-gui --lib
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan cargo test --locked -p chip-stock --test holder_envelope_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-tools/src/envelope/*.rs crates/chip-stock/src/gpu/tridexel.rs crates/chip-gui/src/viewport/tool_mesh.rs crates/chip-gui/src/panels/tool_library/geometry_editor.rs
```
