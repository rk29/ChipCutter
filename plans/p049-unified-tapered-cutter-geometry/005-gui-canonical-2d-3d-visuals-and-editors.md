[Phase 49 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p49-m5 — Canonical 2D/3D GUI Visuals & Tool Inspectors

## Goal

Eliminate every duplicated cutter-profile calculation and visual distortion across `chip-gui` by driving **both** the 2D Tool Library / Project Tool Inspector schematic (`geometry_editor.rs`) and the 3D viewport cutter assembly mesh (`tool_mesh.rs`) directly from **`AnalyticCutterEnvelope::revolved_profile()`**. Remove all `.max(1.0)` / `.max(0.1)` schematic clamps, eliminate missed `(r_tip, 0)` corners and conical mushroom flanges, expose first-class `TaperedBallEndmill` and full angle/tip controls in the Tool Library, Project Tool Inspector, Backplot Inspector, and Operation Inspector, and lock in geometric parity unit tests proving BOTH 2D schematic coordinates and 3D mesh vertices match `AnalyticCutterEnvelope` within **`<= 0.01 mm`** across all **11** `CutterGeometry` variants alongside 10-frame layout-stability checks (`<= 1.0 px`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-49-m5` / `../ChipCutter-wt-p49-m5` (**Wave 2** — owns exclusively `crates/chip-gui/`; rebases cleanly after `p49-m4` lands so `BackplotToolBinding::Spec` tapered fields are available in `backplot_inspector.rs`)
- **Crates & Files Owned (`crates/chip-gui/src/`):**
  - `panels/tool_library/geometry_editor.rs` (`1,308` LOC — expected to shrink to `~850` LOC!):
    - Add `"Tapered Ball Endmill"` to the `Cutter Type` ComboBox (switching cleanly to `CutterGeometry::TaperedBallEndmill { tip_diameter_mm, taper_angle_deg: 5.0, flute_length_mm, overall_length_mm, shank_diameter_mm, flutes }`).
    - Add `CutterGeometry::TaperedBallEndmill` arm in `edit_cutter_geometry_fields`:
      - `Tip Diameter`, `Taper Angle` (`drag_angle_deg`, `0.5..=44.0`, tooltip clearly noting per-side taper half-angle), read-only `Upper Dia (Derived)` row (computed via `CutterGeometry::tapered_ball_top_diameter_mm`, highlighted red if invalid), `Flute Length`, `Overall Length`, `Shank Diameter`, `Flutes`.
    - Replace the entire custom per-cutter drawing logic in `draw_cutter_schematic` (deleting `draw_thread_mill_schematic`, `draw_relieved_shank_and_neck`, `draw_lollipop_schematic`, `draw_slot_mill_schematic`, `draw_dovetail_schematic`, and all `.max(1.0)` / `.max(0.1)` / `.max(0.2)` clamps!) with a single canonical renderer over `AnalyticCutterEnvelope::revolved_profile(ProfileExtent::OverallLength, 16)`:
      - Extract a pure, unit-testable helper `build_schematic_zone_polygons(tool: &Tool) -> Vec<(ProfileZone, Vec<(f64, f64)>)>` returning mirrored left/right millimeter station silhouettes `(±r_mm, z_mm)` grouped by `ProfileZone::{Cutting, Neck, Shank}`.
      - Map `(±r_mm, z_mm)` uniformly into the `260 × 128` preview canvas using one isotropic scale factor derived from the true max radius and `overall_length_mm` (zero per-axis distortion, zero `.max(1.0)` radius inflation on `0.1 mm` tips!).
      - Render each zone with its canonical carbide gold (`Cutting`), light steel (`Neck`), or ground shank gray (`Shank`) fill + subtle crisp outline stroke so fine tips (`0.1 mm`) remain razor-sharp and clearly visible.
  - `viewport/tool_mesh.rs` (`493` LOC — expected to shrink to `~300` LOC!):
    - Replace all 5 duplicated profile builders (`ThreadMill`, `Lollipop`, `SlotMill`, `Dovetail`, and the 8-sample fallback loop that caused missed `(r_tip, 0)` corners, `.max(tip_top_z + 0.2)` bands, and mushroom flanges!) with a single call to `prof.envelope().revolved_profile(ProfileExtent::Stickout { stickout_length_mm }, 16)`.
    - Split the returned `Vec<ProfileStation>` cleanly into `Cutting` (gold), `Neck`/`Shank` (silver-gray), and append the existing holder stations from `prof.assembly()` (`collet nut` + `holder cone`, dark anodized gray), then revolve each zone via `append_revolved_strip`.
    - Update `all_ten_cutter_geometry_variants_produce_valid_outward_meshes` -> **`all_eleven_cutter_geometry_variants_match_analytic_envelope_within_0_01_mm`**:
      - Cover all **11** `CutterGeometry` variants (including `20°` 0.1 mm-tip V-engraving bit, short-flute flute-capped `20°` V-bit, and `5°` R0.5 mm tapered ball nose).
      - Verify every `Cutting`-zone 3D vertex `(r, z)` satisfies `|r - env.cutting_radius_at_dz(z)| <= 0.01 mm` (and exact `(r_tip, 0)` corner + exact `(r_tan, z_tan)` tangent corner present!).
  - `panels/project_tool_inspector.rs` (`234` LOC):
    - Display cutter-specific tapered geometry rows inside the `Dimensions & Offsets` card:
      - `TaperedBallEndmill`: `Tip Diameter`, `Taper Angle (Per Side)`, `Upper Dia (Derived)`.
      - `ChamferMill`: `Tip Diameter`, `Included Angle`.
      - Automatically inherits the canonical `draw_cutter_schematic` preview!
  - `panels/backplot_inspector.rs` (`652` LOC):
    - Extend `QuickCutterKind` with `TaperedBall` (`"Tapered Ball"`).
    - Expose inline `Tip Dia (mm)` + `Included Angle (°)` controls when `QuickCutterKind::Chamfer` is selected, and `Tip Dia (mm)` + `Taper Angle (°)` + `Shank Dia (mm)` controls when `QuickCutterKind::TaperedBall` is selected, forwarding all fields into `BackplotToolBinding::Spec` (eliminating the hardcoded `90°` / `0.0` tip override lock!).
  - `panels/operation_inspector/{tool_tab.rs, passes_tab/deburr3d_card.rs, machinability_card.rs}`:
    - Ensure `TaperedBallEndmill` renders cleanly in Active Cutter dropdowns, summary badges (showing e.g. `R0.5 / 5° Tapered Ball`), Deburr3D card compatibility messaging, and Machinability Advisor summaries.
  - **Headless GUI Unit Tests (`panels/tool_library/tests.rs` & new `viewport/tool_mesh.rs` tests):**
    - **2D Schematic Geometric Parity Test:** verify `build_schematic_zone_polygons` matches `AnalyticCutterEnvelope::cutting_radius_at_dz(z)` within **`<= 0.01 mm`** across all **11** `CutterGeometry` variants (including `20°` 0.1 mm-tip V-bit, short-flute `20°` V-bit, and `5°` tapered ball nose).
    - **3D Mesh Geometric Parity Test:** verify `build_cutter_assembly_mesh` matches `AnalyticCutterEnvelope` within **`<= 0.01 mm`** across all **11** variants with zero mushroom flanges and exact `(r_tip, 0)` / `(r_tan, z_tan)` vertices.
    - **10-Frame Layout Stability Tests:** verify Tool Library (`TaperedBallEndmill` & narrow `20°` `ChamferMill` active), Project Tool Inspector, and Backplot Inspector (`TaperedBall` & `Chamfer` overrides) stay strictly within **`<= 1.0 px`** drift across 10 consecutive headless `egui` frames.
- **New Dependencies:** None (`0` new external crates).

---

## Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
wc -l crates/chip-gui/src/panels/tool_library/geometry_editor.rs crates/chip-gui/src/viewport/tool_mesh.rs crates/chip-gui/src/panels/backplot_inspector.rs crates/chip-gui/src/panels/project_tool_inspector.rs
```
