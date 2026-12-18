# Milestone p46-m3 Implementation Plan — 3D Viewport Transform Gizmo & Multi-Model Placement UX

## Goal

Elevate the interactive 3D viewport transform gizmo and Setup Inspector placement UX in `chip-gui` so both single-model and multi-model / multi-body setups enjoy intuitive, discoverable, precision 3D placement: add `TranslateXZ` and `TranslateYZ` planar handles, selectable pivot modes (`PartCenter`, `BottomCenter`, `WcsOrigin`), a live numeric drag delta HUD overlay, single-model `G`/`R`/`Esc` shortcut discoverability, and upgraded `PartPlacementsCard` controls backed by `chip_project::arrange_setup_parts` and `chip_project::align_setup_parts`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-46-m3` / `../ChipCutter-wt-p46-m3` (depends on `p46-m1` landing on phase branch)
- **Crates & Files Owned:**
  - `crates/chip-gui/src/viewport/gizmos/part_transform.rs`:
    - Extend `GizmoHandle` with `TranslateXZ` and `TranslateYZ` planar handles (projection/plane-intersection drag math, raycast hit picking, and offscreen/viewport geometry generation).
    - Add `PartGizmoPivotMode` (`PartCenter`, `BottomCenter`, `WcsOrigin`) to `PartTransformGizmoState` and `PartTransformGizmoVisual`.
    - Expose clean drag delta summary (`GizmoDragDelta` in `mm` / `deg`) for the viewport HUD overlay.
  - `crates/chip-gui/src/viewport/overlays.rs`:
    - Render the live numeric drag delta HUD badge (`dX`, `dY`, `dZ` in display units or `dRot` in degrees, plus active pivot label) when `part_gizmo.active_drag.is_some()`—using **strictly ASCII / procedural vector icons** (zero exotic Unicode glyphs).
  - `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs` & `crates/chip-gui/src/app/shortcuts.rs`:
    - Compute gizmo anchor from `PartGizmoPivotMode` (`PartCenter`, `BottomCenter`, `WcsOrigin`).
    - On single-model / single-body setups, pressing `G` (Translate) or `R` (Rotate) when `selected_setup_part == None` automatically selects the sole part and enables `part_gizmo.enabled = true`.
    - Pressing `Esc` cleanly cancels active drag (if dragging) or disables `part_gizmo.enabled = false` when no higher-priority pick/modal is active.
    - Record a single atomic `UndoHistory` snapshot on drag release (zero per-frame clones during drag).
  - `crates/chip-gui/src/panels/setup_inspector/`:
    - `wcs_tab.rs` — show the compact `3D Gizmo: Off | Move (G) | Rotate (R) | Pivot | Snap` bar in `Model Orientation & Placement` even on single-body single-model setups so the gizmo is immediately discoverable.
    - `part_placements_card.rs` — upgrade arrangement controls to call `chip_project::arrange_setup_parts` (`+X` Row vs `2D Grid` + `gap` + `max_row_width` + `Z Ground` selector) and add part-to-part alignment buttons (`Bottoms`, `Tops`, `Center X`, `Center Y`) calling `chip_project::align_setup_parts`.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in any overlay or inspector widget.
  - `<= 1.0 px` 10-frame headless `egui` layout stability on `SetupInspector` / `PartPlacementsCard` (no `horizontal_top` + `add_space` against `available_width()`).
  - Every touched `.rs` file remains `<= 2,500` LOC (`wcs_tab.rs` is ~`1,479` LOC; `part_placements_card.rs` is ~`904` LOC).

---

## Proposed Design

### 1. Planar Handles, Pivot Modes, & Drag Delta (`part_transform.rs`, `overlays.rs`)

1. **`GizmoHandle::TranslateXZ` & `GizmoHandle::TranslateYZ`:**
   - Render small colored planar drag quads in the XZ (green/blue) and YZ (green/red) quadrants alongside the existing `TranslateXY` quad, with camera-facing orientation flips matching axis arrows.
   - Intersect pointer `Ray3` against the XZ plane (`normal = DVec3::Y`) or YZ plane (`normal = DVec3::X`) anchored at `drag.pivot_world`, applying `snap_linear_mm` when `snap_enabled` is true.
2. **`PartGizmoPivotMode`:**
   - `PartCenter`: posed AABB center (`(min + max) * 0.5`).
   - `BottomCenter`: posed AABB bottom-center (`(center.x, center.y, min.z)`).
   - `WcsOrigin`: active Setup WCS origin (`(0, 0, 0)`).
3. **Live Numeric Drag Delta HUD (`viewport/overlays.rs`):**
   - While `part_gizmo.active_drag` is active, display a compact top-center/cursor-adjacent HUD pill showing `Move: dX +12.0  dY -4.0  dZ 0.0 mm` (or `Rotate Z: +15.0 deg`) using plain ASCII only.

### 2. Single-Model Discoverability & Shortcuts (`shortcuts.rs`, `wcs_tab.rs`)

- In `wcs_tab.rs`, render the compact `3D Gizmo` control strip (`Off`, `Move (G)`, `Rotate (R)`, `Pivot` combo, `Snap` toggle) unconditionally inside `Model Orientation & Placement`, not hidden behind `should_show_part_placements_card`.
- In `shortcuts.rs` (when `!ctx.egui_wants_keyboard_input()` and no `Cmd`/`Ctrl` modifier is held):
  - `G` sets `part_gizmo.mode = PartGizmoMode::Translate`, `part_gizmo.enabled = true`, and auto-selects the sole part if `selected_setup_part.is_none()`.
  - `R` sets `part_gizmo.mode = PartGizmoMode::Rotate`, `part_gizmo.enabled = true`, and auto-selects the sole part if `selected_setup_part.is_none()`.
  - `Esc` cancels an in-progress gizmo drag (restoring `start_pose`) or disables `part_gizmo.enabled = false`.

### 3. Multi-Model Arrangement & Alignment Card (`part_placements_card.rs`)

- Replace ad-hoc placement loops with direct calls to `chip_project::arrange_setup_parts` (`LinearX` vs `GridXY` with `gap_mm`, `max_row_width_mm`, and `ZGroundMode`) and `chip_project::align_setup_parts` (`Bottoms`, `Tops`, `CenterX`, `CenterY`), marking `mutated_label` for single atomic `UndoHistory` snapshots and refreshing CAD compose caches.

---

## BDD Scenarios Prepared

- Prepares the desktop GUI surface for `behavior/gui/viewport_transform_gizmo_and_placement.feature` (`4` scenarios, untagged in `p46-m5`).

---

## Verification Plan

1. **Unit & Headless `egui` / `wgpu` Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui` (including planar handle math/picking tests, `PartGizmoPivotMode` anchor tests, single-model `G`/`R`/`Esc` tests, and 10-frame `<= 1.0 px` layout stability test for `SetupInspector` / `PartPlacementsCard`).
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-gui --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
3. **File Size Check:**
   - Confirm all touched `.rs` files remain `<= 2,500` LOC.
