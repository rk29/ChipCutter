# Milestone p46-m4 Implementation Plan — Vector Import Scale/Fit/Center & Sketch Inspector Group Transform UI

## Goal

Expose whole-drawing 2D group scaling, fit-to-dimension, centering, translation, and rotation directly in `chip-gui`'s desktop workflow: both at import time inside `VectorImportModalState` (with a live scaled `W x H mm` preview before Commit) and post-import inside `SketchInspector` via a collapsible **Layer / Group Transform** card backed by `chip_sketch::SketchLayer::transform_entities`, single atomic `UndoHistory` snapshots, and `mark_sketch_dependent_ops_dirty`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-46-m4` / `../ChipCutter-wt-p46-m4` (depends on `p46-m2` landing on phase branch)
- **Crates & Files Owned:**
  - `crates/chip-gui/src/panels/vector_import_modal.rs`:
    - Add `uniform_scale: f64` (default `1.0`), `fit_width_mm: Option<f64>`, `fit_height_mm: Option<f64>`, `center_at_origin: bool`, and `rotation_deg: f64` to `VectorImportModalState`.
    - Apply `SketchTransform2D` to `preview_sketch` whenever preview is rebuilt (`dirty_preview`), display live scaled group bounding box (`W x H mm`, entity & region count) before Commit, and validate scale/fit inputs with inline `BannerKind::Error` diagnostics.
  - `crates/chip-gui/src/panels/sketch_inspector/`:
    - `group_transform_card.rs` (new cohesive submodule keeping `mod.rs` well below `2,500` LOC) — implement the collapsible **Layer / Group Transform** card (`GroupTransformCardState`): live group bounding box (`W x H mm`, entity & region count), uniform `Scale` / `Fit Width` / `Fit Height` inputs, `dX` / `dY` move, `Rotate (deg)` input, `Center at Origin` quick button, and `Apply` button.
    - `mod.rs` — mount the **Layer / Group Transform** card in `SketchInspector`, commit a single atomic `UndoHistory` snapshot (`"Transform Sketch Layer"`) on `Apply` / `Center at Origin`, and call `mark_sketch_dependent_ops_dirty(st.ctx.project, &sk_id)`.
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Zero exotic Unicode glyphs (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`) in any modal or inspector widget.
  - `<= 1.0 px` 10-frame headless `egui` layout stability on both `VectorImportModalState` and `SketchInspector` (bounded initial/max modal size; no `horizontal_top` + `add_space` against `available_width()`).
  - Every touched or created `.rs` file remains `<= 2,500` LOC (`vector_import_modal.rs` is ~`974` LOC; `sketch_inspector/mod.rs` is ~`824` LOC).

---

## Proposed Design

### 1. Import-Time Scaling & Preview (`vector_import_modal.rs`)

1. **Modal State Additions:**
   - `uniform_scale: f64` (`1.0` default; clamped/validated `> 0.0` and finite).
   - `fit_mode: ImportFitMode` (`UniformScale`, `FitWidth`, `FitHeight`) + `fit_target_mm: f64` so users can either enter a scale factor (e.g., `2.0` or `0.5`) or fit the entire multi-shape drawing to an exact target width or height in display units.
   - `center_at_origin: bool` and `rotation_deg: f64` (`0.0` default).
2. **Live Preview & Commit:**
   - In `rebuild_preview`, after `import_dxf_bytes` / `import_svg_bytes` produces the raw `SketchLayer`, apply `SketchTransform2D` (only when non-identity) using `SketchTransformAnchor::GroupCenter`.
   - Update `preview_scale_info` with the exact post-transform `W x H mm` dimensions, entity count, and region count so the user sees the final physical size before clicking **Import**.

### 2. Post-Import **Layer / Group Transform** Card (`sketch_inspector/group_transform_card.rs`)

1. **Readout Header:**
   - Displays `Layer Bounds: W x H mm` (`bounding_box_2d()`), `Entities: N`, and `Regions: M`.
2. **Transform Controls:**
   - Uniform `Scale` (`1.0` default) or `Fit Width` / `Fit Height` target input.
   - `Move dX` / `Move dY` (`0.0` default) and `Rotate (deg)` (`0.0` default).
   - Anchor selector (`Group Center` | `Origin (0,0)`).
   - Quick action `Center at Origin` button (translates the entire layer's group bounding-box center to `(0, 0)` in one click) and `Apply` button.
3. **Atomic Undo & Dirty Propagation:**
   - Both `Center at Origin` and `Apply` push a single `UndoHistory` snapshot labeled `"Transform Sketch Layer"`, mutate the active `SketchLayer` via `transform_entities(...)`, reset transient card deltas back to identity (`scale = 1.0`, `dx = 0.0`, `dy = 0.0`, `rot = 0.0`), and call `mark_sketch_dependent_ops_dirty`.

---

## BDD Scenarios Prepared

- Prepares the desktop GUI surface for `behavior/gui/drawing_group_scaling_ui.feature` (`3` scenarios, untagged in `p46-m5`).

---

## Verification Plan

1. **Unit & Headless `egui` Stability Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui` (including `VectorImportModalState` scale/fit/center/preview tests, `SketchInspector` group transform + Undo tests, and 10-frame `<= 1.0 px` layout stability tests for both `VectorImportModalState` and `SketchInspector`).
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-gui --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
3. **File Size Check:**
   - Confirm `vector_import_modal.rs`, `sketch_inspector/mod.rs`, and `sketch_inspector/group_transform_card.rs` are all `<= 2,500` LOC.
