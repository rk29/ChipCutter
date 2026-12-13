# Milestone p42-m1 Implementation Plan — Model Properties Inspector Cleanup & Setup-Scoped Pose Hygiene

## Goal

Remove setup-scoped orientation and placement controls from the global Model Properties Inspector (`model_inspector.rs`) so that selecting a model exposes strictly project-global properties (`Model Info`, `Fit View`, `Inspect Entities`, `Model Role & Import Units`, and `Scale & Target Dimensions`) while all per-setup rigid orientation and placement workflows live exclusively inside the Setup Inspector (`setup_inspector/wcs_tab.rs`). Relocate the conditional legacy project-level rigid pose migration banner into `setup_inspector/wcs_tab.rs` so legacy projects still migrate cleanly with atomic Undo, retire the dead `ViewportPickMode::PickModelLayFlatFace` pick mode, verify `<= 1.0 px` 10-frame headless `egui` layout stability with zero banned Unicode glyphs, and untag the **`2` scenarios** in `behavior/gui/model_inspector_setup_scope.feature` with Rule 4 negative assertion tests.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m1` / `../ChipCutter-wt-p42-m1`
- **Crates & Files:**
  - `crates/chip-gui/src/panels/model_inspector.rs` — remove the `"Quick Orientation & Placement (Active Setup)"` card (`L265–465`), remove `setup_pose_changed` from `ModelInspectorResult` (replacing with `open_active_setup_requested: bool` for the subtle footer link), remove `active_setup_idx` from `ModelInspectorCtx`, remove `active_pick_banner` matching for setup/model lay-flat modes, retain strictly global cards + subtle footer `"Open Setup Inspector..."` link button, and update headless unit tests (`m131_model_inspector_...` → setup-scope hygiene + global edits + 10-frame stability + zero banned glyphs).
  - `crates/chip-gui/src/panels/setup_inspector/mod.rs` & `crates/chip-gui/src/panels/setup_inspector/wcs_tab.rs` — relocate the conditional legacy project-level rigid pose migration banner (`has_legacy_rigid_pose`: `"Migrate Pose to Active Setup"` / `"Clear Legacy Pose"`) into `"Model Orientation & Placement (This Setup)"` inside `wcs_tab.rs`, recording atomic `UndoHistory` entries and flagging `model_transform_changed` so `pane_behavior.rs` re-syncs the loaded model transform cleanly.
  - `crates/chip-gui/src/panels/setup_inspector/tests.rs` — add headless `egui` test verifying the relocated legacy rigid pose migration banner renders iff a part model has non-zero rigid `rotate_deg`/`translate_mm`, migrates/clears atomically with Undo (preserving project `scale`), and maintains 10-frame layout stability.
  - `crates/chip-gui/src/app/pane_behavior.rs` — remove `active_setup_idx` from `ModelInspectorCtx`, replace `res.setup_pose_changed` handling with `if res.open_active_setup_requested { self.app.selection.inspector_focus = InspectorFocus::Setup { setup_idx: self.app.selection.active_setup_idx }; }`, handle `model_transform_changed` emitted by Setup Inspector legacy-pose migration, and delete the `ViewportPickMode::PickModelLayFlatFace` viewport interaction branch (`L268–288`).
  - `crates/chip-gui/src/panels/browser/context_menus.rs` — rename the model context-menu item `"Inspect / Transform"` (`L342`) to `"Model Properties"` so right-clicking a model in the Project Browser accurately reflects project-global model properties rather than setup transforms.
  - `crates/chip-gui/src/panels/browser/tests.rs` — update the `ModelInspectorCtx` construction call site (`L224`) to match the cleaned-up struct fields.
  - `crates/chip-gui/src/widgets/orientation_panel.rs` — update the module-level doc comment (`L3–4`) to remove the stale `model_inspector.rs` reference (now used solely by `wcs_tab.rs` and `stock_tab.rs`).
  - `crates/chip-gui/src/panels/mod.rs` & `crates/chip-gui/src/app/viewport_controller/picking.rs` — remove the legacy `ViewportPickMode::PickModelLayFlatFace` enum variant, its `banner_text` / `guidance_info` arms, its match arms in `picking.rs`, and the now-unreferenced `apply_lay_flat_face_normal` helper (`picking.rs:L1030`).
  - `crates/chip-bdd/src/` — add `InProcess`, `CLI` (as applicable/N/A for `@gui`), and `GUI` step bindings plus Rule 4 negative assertion unit tests for `behavior/gui/model_inspector_setup_scope.feature`.
  - `behavior/gui/model_inspector_setup_scope.feature` — remove `@ignore` tags once all `2` scenarios pass `100%` across supported drivers.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - **Zero Rule 5 edits** to any of the `79` pre-existing `.feature` files; only `behavior/gui/model_inspector_setup_scope.feature` is untagged in this milestone (leaving the remaining `16` incoming Phase 42 scenarios tagged `@ignore`).
  - All per-setup orientation & placement features remain `100%` functional inside `Setup Inspector → [WCS] → Model Orientation & Placement (This Setup)`, preserving all existing Phase 34 setup-pose BDD scenarios and CLI `setup set-model-pose` behavior.

---

## Proposed Changes

### 1. Strip Setup-Scoped Pose Controls from Model Properties (`model_inspector.rs`, `pane_behavior.rs`)
- **Clean `ModelInspectorCtx` & `ModelInspectorResult`:**
  - Remove `pub active_setup_idx: usize` from `ModelInspectorCtx<'a>` so Model Properties has zero direct access to or mutation authority over any `Setup`.
  - Keep `pub focus: &'a mut InspectorFocus` and `pub pick_mode: &'a mut ViewportPickMode` strictly for the `"Inspect Entities"` header button (`*focus = InspectorFocus::CadEntity; *pick_mode = ViewportPickMode::InspectEntity;`).
  - Replace `pub setup_pose_changed: bool` on `ModelInspectorResult` with `pub open_active_setup_requested: bool`.
- **Remove Setup Pose Card & Dead Code:**
  - Delete the `"Quick Orientation & Placement (Active Setup)"` `section_card` (`L265–465`), along with `valid_setup_idx`, `pre_setup_pose`, `new_setup_pose`, `setup_pose_undo_label`, `migrate_legacy_pose_clicked`, `has_legacy_rigid_pose`, and the unused `render_orientation_panel` / `SetupModelTransform` imports in `model_inspector.rs`.
  - Remove the `active_pick_banner` call matching `PickModelLayFlatFace` / `PickSetupLayFlatFace` / `PickSetupAlignEdge` inside `model_inspector.rs`.
  - Update the doc comment on `show_model_inspector` from `"Model Transform, Orientation, & Scaling"` to `"Model Properties (Role, Import Units, & Scale)"`.
- **Keep Strictly Global Cards + Subtle Setup Link Footer:**
  - Retain:
    1. **Model Info & Live Bounding Box** (`static_card`: source name, STEP/mesh summary, `"Fit View"`, `"Inspect Entities"`, `Size (X × Y × Z)`, `Z Range`).
    2. **Model Role & Import Units** (`section_card`: `Model Role` combo + conditional mesh `Import Units` combo).
    3. **Scale & Target Dimensions** (`section_card`: `Lock Uniform Scale`, uniform/per-axis scale DragValues, presets `0.5×`/`2×`/`×25.4`/`/25.4`/`1×`, `Target Size X/Y/Z`, non-uniform STEP warning).
    4. **Informational Footer Banner + Link Button:** Retain the concise `BannerKind::Info` note explaining that Model Role, Import Units, and Scale apply globally at the project level while rigid orientation and placement live per-Setup, paired with a subtle `"Edit orientation & placement in Setup Inspector"` small button (enabled when `!project.setups.is_empty()`) that sets `result.open_active_setup_requested = true`.
  - In `pane_behavior.rs`, when `res.open_active_setup_requested` is `true`, switch `self.app.selection.inspector_focus = InspectorFocus::Setup { setup_idx: self.app.selection.active_setup_idx }` and ensure `self.app.selection.setup_tab = SetupTab::Wcs`.

### 2. Relocate Conditional Legacy Rigid Pose Migration Banner to `setup_inspector/wcs_tab.rs`
- **Detection & Context Threading (`setup_inspector/mod.rs`, `wcs_tab.rs`):**
  - Check whether the primary `ModelRole::Part` model (or any part model entry) has a legacy project-level rigid pose:
    ```rust
    let legacy_pose_model: Option<(usize, ModelTransform)> = ...
    ```
    where `rotate_deg.iter().any(|v| v.abs() > 1e-9) || translate_mm.iter().any(|v| v.abs() > 1e-9)`.
  - Pass `legacy_pose: Option<ModelTransform>` and `legacy_pose_action: &mut Option<LegacyPoseAction>` (`MigrateToSetup` / `ClearLegacy`) through `WcsTabCtx<'_>`.
  - Inside `render_setup_model_pose_body` in `wcs_tab.rs`, when `legacy_pose` is `Some(pre_transform)`, render the `BannerKind::Warn` callout and `"Migrate Pose to Active Setup"` / `"Clear Legacy Pose"` buttons (identical safe rigid composition `composed_r = cur_r * legacy_r`, `composed_t = cur_r * legacy_t + cur_t`, preserving `ModelEntry.transform.scale` verbatim).
  - Execute the deferred action inside `show_setup_inspector` (outside `WcsTabCtx` borrow of `setup`) with a single atomic `history.record_before_edit(...)` snapshot, dirtying all affected operations and surfacing `model_transform_changed = true` to `pane_behavior.rs` so `sync_loaded_model_transform()` and `fit_scene_to_viewport()` execute cleanly.
  - Because the banner is rendered **only** when `has_legacy_rigid_pose == true`, clean modern projects (`rotate_deg == [0.0; 3]`, `translate_mm == [0.0; 3]`) see zero extra chrome in the Setup Inspector.

### 3. Retire Legacy `ViewportPickMode::PickModelLayFlatFace` & Context Menu Cleanup
- Remove `ViewportPickMode::PickModelLayFlatFace { model_idx }` from `crates/chip-gui/src/panels/mod.rs` (variant, `banner_text`, `guidance_info`), `crates/chip-gui/src/app/pane_behavior.rs`, and `crates/chip-gui/src/app/viewport_controller/picking.rs` (including dead `apply_lay_flat_face_normal`).
- Update `crates/chip-gui/src/panels/browser/context_menus.rs` (`"Inspect / Transform"` → `"Model Properties"`) and `crates/chip-gui/src/widgets/orientation_panel.rs` doc comment.

### 4. Headless `egui` Unit Tests & BDD Wiring (`model_inspector.rs`, `setup_inspector/tests.rs`, `chip-bdd`)
- **Update `crates/chip-gui/src/panels/model_inspector.rs` tests:**
  - Verify `model_inspector_edits_role_and_mesh_unit_override_with_undo_and_dirty_invalidation` continues to pass verbatim (updating `ModelInspectorCtx` fields).
  - Replace `m131_model_inspector_edits_active_setup_pose_migrates_legacy_pose_and_10_frame_stability` with `p42_m1_model_inspector_is_strictly_global_with_10_frame_stability_and_no_banned_glyphs`:
    - Assert rendered text contains `"Model Role & Import Units"`, `"Scale & Target Dimensions"`, `"Fit View"`, `"Inspect Entities"`, and `"Edit orientation & placement in Setup Inspector"`.
    - Assert rendered text does **NOT** contain `"Quick Orientation & Placement"`, `"Lay Flat on Face"`, `"Align Edge"`, `"Center XY"`, `"Drop Bottom to Z=0"`, `"Align Top to Z=0"`, `"Y-Up -> Z-Up"`, `"Reset Orientation & Placement"`, or `"Migrate Pose to Active Setup"` (even when `project.models[0].transform` has a legacy rigid pose!).
    - Assert clicking `"Edit orientation & placement in Setup Inspector"` sets `res.open_active_setup_requested == true` without mutating any `Setup`.
    - Assert `Scale` preset click updates `project.models[0].transform.scale` with atomic Undo and marks operations `Dirty`.
    - Assert zero banned Unicode glyphs (`'✓'`, `'☑'`, `'☐'`, `'▾'`, `'▸'`, `'↳'`) and 10-frame window size drift `<= 1.0 px` across frames `2..10`.
- **Add `crates/chip-gui/src/panels/setup_inspector/tests.rs` test:**
  - Verify the relocated legacy rigid pose banner renders in `wcs_tab.rs` when `has_legacy_rigid_pose == true`, clicking `"Migrate Pose to Active Setup"` composes the pose onto `project.setups[0].model_transform` while zeroing legacy rigid pose and preserving `scale = [2.0; 3]` and leaving `project.setups[1]` untouched, and `history.undo` restores both atomically.
- **BDD Bindings & Rule 4 Negative Tests (`crates/chip-bdd`):**
  - Bind the contextual steps required by `behavior/gui/model_inspector_setup_scope.feature` in `chip-bdd` (`InProcess` / `GUI`, following the Phase 41 `pocket_inspector_parity.feature` headless inspector inspection pattern).
  - Add Rule 4 negative unit tests in `crates/chip-bdd/src/` proving every new `Then` assertion fails deterministically if orientation/placement controls leak back into Model Properties or if Setup Inspector drops its pose controls.
  - Remove `@ignore` from both scenarios in `behavior/gui/model_inspector_setup_scope.feature`.

---

## BDD Scenarios Planned

- **Untagged in `p42-m1` (`2` scenarios):**
  - `behavior/gui/model_inspector_setup_scope.feature` (`2` scenarios) — promoted from `@ignore` to Active (`100%` passing).
- **Zero edits to pre-existing `.feature` files:** All `79` existing `.feature` files (`222` Active scenarios) remain untouched; the other `3` incoming Phase 42 `.feature` files (`16` scenarios) remain tagged `@ignore` pending `p42-m3` and `p42-m5`.

---

## Verification Plan

1. **Headless GUI Unit Tests:**
   - `cargo test --locked -p chip-gui model_inspector`
   - `cargo test --locked -p chip-gui setup_inspector`
   - `cargo test --locked -p chip-gui browser`
2. **BDD Scenarios & Meta-Audits:**
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `cargo test --locked -p chip-bdd p42` (Rule 4 negative assertion tests)
3. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
