[Phase 52 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p52-m2 — Open-Pocket from Single Vertical Face & `pocket2d` Decomposition

**Wave:** 1 *(Parallel Worktree — keeps `selection/brep.rs` untouched; rebases cleanly over `p52-m1`'s disjoint lines `857–872` in `avoid_regions.rs`)*
**Branch / Worktree:** `phase-52-m2` / `../ChipCutter-wt-p52-m2`

---

## 1. Goal

Allow machinists to select a **single vertical face**—planar, convex cylindrical (e.g., rounding off the end of a rectangular bar), concave cylindrical (e.g., clearing an open semicircular notch), or vertical extruded NURBS—for a 2D Pocket (`ContourParallel`, `ZigZag`) or 2D Adaptive operation without creating a closed XY sketch loop. Automatically infer the open outer clearing boundary from the setup's raw stock, infer Top/Bottom Z heights from the selected wall, protect the solid part with automatic Z-slab anti-gouge subtraction, and decompose `crates/chip-cam/src/strategies/pocket2d.rs` (`2,406` LOC, only `94` LOC below the `2,500`-LOC ceiling) into clean submodules.

### Zero Breaking Schema or Picker Friction
- `GeometrySelectionItem::PlanarFace { binding }` already selects any `FaceId` across GUI (`PickFilter::FacesOnly`), CLI (`--faces`), and MCP (`op_select`) with zero UI/CLI/MCP filter blocking vertical or cylindrical faces.
- Reusing `GeometrySelectionItem::PlanarFace` keeps `.chip.toml` serialization **100% backward compatible** with zero schema version bump.

---

## 2. Scope & Ownership

- **Crates & Files Owned:**
  - `crates/chip-cam/src/selection/vertical_wall.rs` *(NEW submodule — keeps `selection/brep.rs` at `2,063` LOC completely untouched for `p52-m3`!)*:
    - Extract `ExtractedFeature25D::VerticalWall`:
      - `wall_curve_wcs: ArcPolyline2D` oriented deterministically with **air (`+n_xy`) on the LEFT**
      - `start_outward_normal_xy: DVec2`, `end_outward_normal_xy: DVec2`
      - `is_convex_arc: bool`
      - `top_z_wcs: f64`, `bottom_z_wcs: f64`
      - `area_mm2: f64`
    - Support four vertical face surface classes (in Setup WCS):
      1. **Planar vertical faces** (`|n_wcs.z| <= 0.02`).
      2. **Vertical cylindrical faces** (`|axis_wcs.z| >= 0.999`): both **convex** (`is_internal == false`, e.g., rounding off a bar end) and **concave** (`is_internal == true`, e.g., open notches), preserving exact circular `ArcSegment2D::Arc` geometry.
      3. **Vertical extruded / ruled NURBS walls** whose sampled normals satisfy `|n_wcs.z| <= 0.02` across their vertical span.
    - Reject sloped / non-horizontal, non-vertical faces (`0.02 < |n_wcs.z| < 0.98`) with a clear structured `CamError` variant (`UnsupportedPocketFaceOrientation` / enriched `FaceNotHorizontalInWcs`) rather than silently dropping or misprojecting them.
  - `crates/chip-cam/src/selection/mod.rs` (`595` LOC):
    - Declare `mod vertical_wall;`, add `ExtractedFeature25D::VerticalWall { .. }`, wire vertical-wall extraction when a `PlanarFace` selection is vertical in Setup WCS, and integrate `VerticalWall` `top_z_wcs` / `bottom_z_wcs` into automatic `FromSelection` Top/Bottom Z height inference.
  - `crates/chip-cam/src/strategies/pocket2d/` *(decomposing the `2,406`-LOC `crates/chip-cam/src/strategies/pocket2d.rs` monolith into clean submodules, each `< 1,200` LOC)*:
    - `mod.rs`: Public entrypoints, height/tool resolution, region dispatch, and orchestration.
    - `strategies.rs`: `ContourParallel`, `ZigZag`, and `Adaptive2D` pass generation over resolved pocket regions.
    - `leads.rs`: Wall-finish tangent lead-in/lead-out, seam overlap, and ramp/helical entry helpers.
    - `vertical_wall.rs` *(NEW)*: Shared `pub(crate) fn resolve_vertical_wall_pocket_regions(...)`:
      1. Stitch adjacent `VerticalWall` curves into maximal chains.
      2. **Closed chains:** Classify external boss (stock minus closed boss interior) vs. internal pocket (interior of closed chain).
      3. **Open chains:** Perform **exact half-space stock XY partitioning**:
         - **Planar walls:** Partition the stock XY rectangle cleanly on the air (`+n_xy`) side of the extended wall line.
         - **Convex cylindrical walls (bar-end rounding):** Extend tangent exit rays at both arc endpoints by `open_shift` (tool radius + clearance margin) before closing around the air-side stock boundary so the cutter finishes cleanly past both tangency points with **zero residual corner cusps**.
         - **Concave cylindrical walls (open notches):** Extend mouth rays outward past the stock edge so the cutter enters from free air outside stock and clears the full notch mouth cleanly.
      4. **Automatic part Z-slab anti-gouge subtraction:** Slice the target CAD solid over `[target_bottom_z + 0.05, top_z]`, erode inward by `0.02 mm` (preventing grazing rejection along the selected wall itself), and subtract from the clearing region so adjacent walls/bosses on the part are never gouged.
      5. Apply rotary guard clipping (when on an indexed rotary setup) and keep-out region subtraction.
      6. Mark all stock-clipped edges as **open-air margins** so `ContourParallel`, `ZigZag`, and `Adaptive2D` enter from outside raw stock instead of plunging into material.
    - `tests.rs`: Preserved existing `pocket2d` unit tests + new vertical-face unit and `chip-sim` oracle tests (planar overhang, convex rounded bar end across all 3 strategies, concave open notch, adjacent-wall anti-gouge, and sloped-face rejection).
  - `crates/chip-cam/src/boundary_preview.rs` (`1,547` LOC): Consume the shared `resolve_vertical_wall_pocket_regions` so the 3D viewport displays the exact inferred open-pocket clearing boundary live as soon as the user picks a vertical face.
  - `crates/chip-cam/src/validation.rs` (`582` LOC — line `480`) & `crates/chip-cam/src/avoid_regions.rs` (`997` LOC — **line `473` only**): Handle `ExtractedFeature25D::VerticalWall` exhaustively and surface clear validation errors for sloped faces.
  - `crates/chip-gui/src/panels/operation_inspector/geometry_tab.rs` (`820` LOC): Update face-selection button tooltip and selection readout to clarify that vertical planar and cylindrical faces are supported for open 2D pockets.

- **Incoming `@ignore` Scenarios Covered (untagged in `p52-m5`):**
  - [`behavior/cam/open_pocket_vertical_face.feature`](../../behavior/cam/open_pocket_vertical_face.feature) (`6` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cam -p chip-sim -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-cam/src/strategies/pocket2d/*.rs crates/chip-cam/src/selection/{mod,vertical_wall,brep}.rs crates/chip-cam/src/{boundary_preview,validation,avoid_regions}.rs crates/chip-gui/src/panels/operation_inspector/geometry_tab.rs
```
