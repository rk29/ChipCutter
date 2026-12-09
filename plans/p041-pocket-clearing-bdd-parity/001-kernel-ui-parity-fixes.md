# Milestone p41-m1 Implementation Plan — Kernel & Operation Inspector Parity Fixes

## Goal

Close all three UI-versus-kernel discrepancies discovered in the post-`v0.40.1` audit so every control exposed in the Passes and Linking tabs for `Adaptive3D`, `Waterline3D`, and `Pocket2D` maps directly to active, collision-free CAM behavior—verified by dedicated unit tests, `chip-sim` crash/gouge checks, headless `egui` inspector unit tests, and a complete golden G-code snapshot audit—while leaving all `20` incoming Phase 41 BDD scenarios tagged `@ignore` until their dedicated wiring milestones (`p41-m2`–`p41-m4`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-41-m1` / `../ChipCutter-wt-p41-m1`
- **Crates & Files:**
  - `crates/chip-cam/src/strategies/adaptive3d.rs` — implement per-Z-slice analytical `RestMachiningMode::FromPreviousTool` rest subtraction via a reference `PushCutterField` across both coarse roughing and fine step-up slices, plus integration/unit tests verifying rest-corner isolation and zero crashes/gouges.
  - `crates/chip-cam/src/strategies/waterline3d.rs` — update `build_base_z_levels(z_top, z_bottom, max_step, even_stepdowns)` to honor `ctx.passes.even_stepdowns` (`true` default bit-identical; `false` steps by exact `max_step` with a final remainder level at `z_bottom`), plus unit tests covering both modes.
  - `crates/chip-cam/src/strategies/pocket2d.rs` — honor `ctx.linking.lead_in`, `lead_out` / `lead_out_same_as_in`, and `seam_overlap` on `Pocket2D` finish-wall loops (`params.finish_wall_pass == true`) with strict region containment (`fin_reg`) and avoidance validation (`combined_avoid`) plus safe tight-pocket fallback; add unit & `chip-sim` verification tests.
  - `crates/chip-gui/src/panels/operation_inspector/passes_tab/mod.rs` — exclude `OperationKind::Waterline3D` from `show_multiple_depths` in `depth_stock_card_visibility(op)`, pass `op.passes.max_stepdown` & `op.passes.even_stepdowns` into `surface_3d::show_waterline3d_params`, refine the 3D Rest Machining `"Preceding"` mode tooltip so it accurately describes 3D swept-footprint / carryover subtraction, and update `depth_stock_card_visibility_hides_ignored_controls_per_operation_kind`.
  - `crates/chip-gui/src/panels/operation_inspector/passes_tab/surface_3d.rs` — render `Maximum Stepdown` (always visible on `Waterline3D`) and `Even Stepdowns` (visible iff `!p.adaptive_stepdown`) inside `show_waterline3d_params` with clear tooltips and zero layout drift.
  - `crates/chip-gui/src/panels/operation_inspector/linking_tab.rs` — introduce pure `pub struct LinkingTabVisibility` and `pub fn linking_tab_visibility(op: &Operation) -> LinkingTabVisibility` (showing the Lead-In / Lead-Out & Seam card on `Pocket2D` iff `finish_wall_pass == true`, titling it `"Finish Wall Lead-In / Lead-Out & Seam"` on `Pocket2D`, and keeping `Contour2D` and other strategies accurate), plus comprehensive unit tests.
  - `crates/chip-cli/tests/golden/` (audit only; update only if an intentional, verified `Pocket2D` finish-wall lead improvement affects a checked-in snapshot and passes `chip-sim` with zero crashes/gouges—see §3 below).
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates outside `#[cfg(test)]`.
  - `chip-cam` remains strictly UI-agnostic (`AGENTS.md` §2).
  - Zero edits to any `.feature` files in this milestone (`202` Active + `20` `@ignore` scenarios remain untouched).
  - Zero `G0` rapid-into-stock collisions and zero target gouges beyond tolerance across all new/modified strategy tests verified with `chip-sim`.

---

## Proposed Changes

### 1. `Adaptive3D` + `RestMachiningMode::FromPreviousTool` (`adaptive3d.rs`, `passes_tab/mod.rs`)
- **Kernel Algorithm (`crates/chip-cam/src/strategies/adaptive3d.rs`):**
  - Inspect `&ctx.passes.rest_machining.mode`: when `RestMachiningMode::FromPreviousTool { prev_tool_diameter, prev_stock_to_leave }`:
    - Resolve `prev_d = prev_tool_diameter.value_mm` and `prev_rad_stock = prev_stock_to_leave.value_mm.max(0.0)`.
    - Guard validity: only activate analytical subtraction when `prev_d > tool_d + 1e-3` (otherwise emit a clear non-fatal diagnostic warning or fall back cleanly without panicking/dividing by zero).
    - Construct a reference cutter geometry matching the larger reference diameter (`prev_d`) with `prev_rad_stock` (and matching axial allowance `axial_stock`) via `SurfaceCutterProfile::from_tool_geometry`, and precompute one `ref_push_field = PushCutterField::build_with_z_min(&surface, ref_cutter, z_bottom)` up front (reused across every Z level—zero redundant BVH rebuilds).
    - Compute per-Z-slice analytical rest region on both **coarse roughing slices** (`z_curr`) and **fine step-up slices** (`z_up`):
      1. Reference avoidance at `z`: `ref_avoid = ref_push_field.avoidance_region_z(z)`.
      2. Reference-clearable tool-center region at `z`: `ref_centers = containment_ref.difference(&ref_avoid)` (where `containment_ref` accounts for the reference tool radius inside the raw stock / boundary envelope).
      3. Physical area swept clean by the reference cutter: `ref_swept = ref_centers.dilate_outward(0.5 * prev_d)`.
      4. Convert `ref_swept` into current-tool-center open air (`ref_air = ref_swept.erode_inward((tool_r + rest_overlap).max(0.05))`), accounting for `rest_overlap = ctx.passes.rest_machining.rest_overlap.value_mm.max(0.0)` so rest passes blend smoothly into already-cleared stock without cusps.
      5. Filter out thin uncut slivers narrower than `min_rest_thickness = ctx.passes.rest_machining.min_rest_thickness.value_mm.max(0.0)` before emitting adaptive slices, and merge `ref_air` into `upstream_air` so `clear_region_set_adaptive` treats reference-cleared interior zones as open air for safe side entry without re-machining wide open stock!
    - Compose cleanly with `ctx.carryover_stock` when multi-setup carryover is also active.
    - When `RestMachiningMode::Disabled` (default) or `FromPrecedingOperations`, preserve exact existing behavior.
- **UI Tooltip Alignment (`crates/chip-gui/src/panels/operation_inspector/passes_tab/mod.rs`):**
  - Thread `is_3d: bool` (from `op.kind.is_3d_surface()`) into `show_rest_machining_card` so the `"Preceding"` mode hover tooltip accurately describes 3D swept-footprint / multi-setup stock subtraction on 3D operations while keeping the existing 2.5D wording on 2.5D operations.
- **Unit & Simulation Tests (`adaptive3d.rs`):**
  - Enclosed pocket/cavity mesh test proving `FromPreviousTool` (`prev_tool_diameter > tool_d`) removes significantly less total cutting length than full clearing, skips the wide cavity center, clears tight internal corners, and passes `chip-sim` with zero rapid crashes or gouges.
  - Edge-case test verifying `prev_tool_diameter <= tool_d` never panics and behaves deterministically.

### 2. `Waterline3D` + `even_stepdowns` & Dedicated Inspector Stepdown Controls (`waterline3d.rs`, `passes_tab/mod.rs`, `surface_3d.rs`)
- **Kernel Slicing (`crates/chip-cam/src/strategies/waterline3d.rs`):**
  - Update `build_base_z_levels(z_top: f64, z_bottom: f64, max_step: f64, even_stepdowns: bool) -> Vec<f64>`:
    - When `even_stepdowns == true` (default): preserve the exact existing formula (`n = (span / max_step).ceil().max(1.0) as usize`, `z = z_top - (k as f64 / n as f64) * span`) so every existing test and snapshot is **bit-for-bit identical**.
    - When `even_stepdowns == false`: descend from `z_top` by exact `max_step` increments (`z_top - max_step`, `z_top - 2.0 * max_step`, ...) while `z > z_bottom + 1e-4`, then append `z_bottom` as the final remainder level (avoiding duplicate levels within `1e-4` mm).
  - Pass `ctx.passes.even_stepdowns` at the call site in `generate_waterline3d`.
  - Add unit tests asserting equal spacing for `even_stepdowns = true`, exact `max_step` plus shorter remainder for `even_stepdowns = false` (e.g., `span = 10.0`, `max_step = 4.0` → `[6.0, 2.0, 0.0]` vs. `[6.667, 3.333, 0.0]`), and single-level clamping when `span <= max_step`.
- **Inspector Placement (`passes_tab/mod.rs`, `surface_3d.rs`):**
  - Add `OperationKind::Waterline3D` to the exclusion list of `show_multiple_depths` inside `depth_stock_card_visibility(op)` so `Waterline3D` shows `"Stock to Leave"` (Radial Stock + Axial Stock) and never displays a misleading `Multiple Depths` checkbox that cannot disable Z slicing.
  - Thread `&mut op.passes.max_stepdown` and `&mut op.passes.even_stepdowns` into `surface_3d::show_waterline3d_params` (via a small `Waterline3DParamsUiCtx` struct).
  - Inside `show_waterline3d_params`:
    - Always render `Maximum Stepdown` (`&mut max_stepdown`, primary Z-level stepdown in both adaptive and non-adaptive modes).
    - Render `Adaptive Stepdown` checkbox.
    - When `p.adaptive_stepdown == true`, render `Min Stepdown` and `Max Cusp Height`.
    - When `p.adaptive_stepdown == false`, render `Even Stepdowns` (`&mut even_stepdowns`, `"Equalize Z Levels"`).
  - Update `depth_stock_card_visibility_hides_ignored_controls_per_operation_kind` in `passes_tab/mod.rs` to assert `!vis.show_multiple_depths` for `OperationKind::Waterline3D` alongside `Parallel3D`/`Scallop3D`/`Pencil3D`/`Adaptive3D`.

### 3. `Pocket2D` Finish-Wall Tangent `lead_in` / `lead_out` / `seam_overlap` & Conditional Linking Visibility (`pocket2d.rs`, `linking_tab.rs`)
- **Kernel Finish-Wall Lead-In, Lead-Out, & Seam Overlap (`crates/chip-cam/src/strategies/pocket2d.rs`):**
  - Inside the `params.finish_wall_pass` emission loop (`for span in &finish_spans`):
    - Determine the inward safe normal direction for the finish loop:
      - Outer pocket boundary (`loop_idx == 0`, CCW climb loop): interior pocket air lies to the **left** of the travel tangent (`base_sign = +1.0`).
      - Internal island wall (`loop_idx >= 1`, CW climb loop): open pocket air around the island lies to the **left** of the travel tangent (`base_sign = +1.0`, because CW winding around an island keeps solid material on the right and pocket air on the left). Verify sign analytically against `fin_reg.contains_point(...)` before emitting any lead arc!
    - **Seam Overlap (`ctx.linking.seam_overlap`):** For closed finish loops (`span.closed`), when `seam_overlap > 1e-4`, append an overlapping finish arc/segment extending `seam_overlap.min(0.25 * span.perimeter())` past the loop start before exiting (matching `contour2d.rs` semantics).
    - **Tangent Lead-In (`ctx.linking.lead_in`):** When `ctx.linking.lead_in.enabled`:
      - Compute the candidate tangent approach (`p_arc_start` → horizontal tangent arc of radius `r_h` & sweep `sweep_rad` → optional `linear_length` tangent → wall entry `s_xy`).
      - Validate the entire lead-in trajectory (approach chord, sampled arc points, and linear tangent) lies strictly inside `fin_reg` (`is_point_inside_region` / `is_chord_inside_region`) AND strictly clear of `combined_avoid` (overhangs + keep-out regions).
      - If valid: stay-down feed to `p_arc_start` at `z_cut` when safe (`stay` chord inside `fin_reg` & clear of `combined_avoid`), or retract & plunge cleanly to `p_arc_start`, then emit the `MotionRole::LeadIn` horizontal tangent arc + linear tangent onto `s_xy`.
      - If the pocket is too narrow or blocked by an island/avoid region (cannot fit `lead_in` safely): fall back cleanly to the existing safe stay-down / direct plunge at `s_xy` (zero wall gouges, zero island hits).
    - **Tangent Lead-Out (`ctx.linking.lead_out_same_as_in` / `ctx.linking.lead_out`):**
      - Resolve `effective_lead_out = if ctx.linking.lead_out_same_as_in { &ctx.linking.lead_in } else { &ctx.linking.lead_out }`.
      - When `effective_lead_out.enabled`: compute mirrored tangent linear + arc exit from the finish end point (post-`seam_overlap`) back into pocket air; validate every sample inside `fin_reg` and clear of `combined_avoid`; emit `MotionRole::LeadOut` segments if valid, otherwise exit cleanly without gouging.
  - **Golden G-Code Snapshot Audit:**
    - Run `cargo test --locked -p chip-cli --test cli_end_to_end` immediately after implementing `Pocket2D` finish-wall leads.
    - Because `LeadConfig::default().enabled` is `true` and `Pocket2DParams::default().finish_wall_pass` is `true`, inspect whether Phase 1 / Phase 2 golden snapshots (`grbl/`, `linuxcnc/torture.ngc`, `linuxcnc/v2_adaptive_rest.ngc`) change.
    - Verify via `chip-sim` that any changed golden toolpath improves finish wall quality with zero rapid crashes and zero gouges, and confirm whether existing golden snapshots should either keep exact default compatibility or be refreshed cleanly with explicit documentation in the milestone verification report (honoring `AGENTS.md` §3 backward-compatibility rules).
- **Conditional Linking-Tab Visibility (`crates/chip-gui/src/panels/operation_inspector/linking_tab.rs`):**
  - Add:
    ```rust
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct LinkingTabVisibility {
        pub show_retract_card: bool,
        pub show_entry_card: bool,
        pub show_lead_card: bool,
        pub lead_card_title: &'static str,
    }

    pub fn linking_tab_visibility(op: &Operation) -> LinkingTabVisibility
    ```
  - For `OperationKind::Pocket2D`: `show_lead_card` is `true` **iff** `matches!(op.strategy(), StrategyParams::Pocket2D(p) if p.finish_wall_pass)`, with `lead_card_title = "Finish Wall Lead-In / Lead-Out & Seam"`.
  - For `OperationKind::Contour2D` (and other contour-lead strategies): `show_lead_card = true`, `lead_card_title = "Lead-In / Lead-Out & Seam"`.
  - Use `linking_tab_visibility(op)` inside `show_linking_tab` to gate rendering of the Lead-In / Lead-Out & Seam card cleanly.
  - Add unit tests in `linking_tab.rs` verifying `Pocket2D` with `finish_wall_pass = true` shows the Finish Wall Lead card, `Pocket2D` with `finish_wall_pass = false` hides it, and `Contour2D` always shows the standard Lead card.

---

## BDD Scenarios Planned

- **Zero `.feature` modifications in `p41-m1`:** All `202` existing Active scenarios remain Active and `100%` passing, and all `20` incoming Phase 41 scenarios remain tagged `@ignore` pending `p41-m2`–`p41-m4`.

---

## Verification Plan

1. **Strategy & Inspector Unit Tests:**
   - `cargo test --locked -p chip-cam adaptive3d`
   - `cargo test --locked -p chip-cam waterline3d`
   - `cargo test --locked -p chip-cam pocket2d`
   - `cargo test --locked -p chip-gui operation_inspector`
2. **Golden G-Code & Simulation Verification:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cli --test cli_end_to_end`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-sim`
3. **Existing BDD Regression & Meta-Audits:**
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
