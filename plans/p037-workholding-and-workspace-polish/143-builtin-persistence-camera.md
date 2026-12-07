# Milestone 143 Implementation Plan — Built-In Sample Asset Persistence (`builtin://sample/...`) & Reset-and-Fit Isometric Camera on Project Load

## Goal

Deliver Backlog items **7.3** (*Built-In Sample Model Persistence When Saving `.chip.toml`*) and **7.2** (*Reset & Fit Isometric Camera on Project Load*) cleanly across `chip-fixtures`, `chip-project`, `chip-demos`, `chip-cli`, `chip-mcp`, and `chip-gui`:
1. **`builtin://sample/<slug>/<asset>` URI Resolution (`7.3`):** Opening any built-in sample project and saving it as a standalone `.chip.toml` persists deterministic `builtin://sample/<slug>/<asset>` references (for primary 3D models, preloaded fixture models such as `31-step-stop-fixture.stl`, and 2D vector `source_asset`s) that resolve transparently in any future GUI, CLI, or MCP session with zero new dependencies—while packing to `.chipz` materializes concrete bytes into the portable archive so bundles remain 100% self-contained.
2. **Unified Reset & Fit Isometric Camera (`7.2`):** Opening any project, `.chipz` bundle, built-in sample, or MCP-triggered load resets `turntable_frame`, snaps to `StandardView::Isometric`, and frames the full active workspace (posed model + stock + enabled fixtures) cleanly without carrying over the previous project's pan/zoom/orbit state, while preserving user orbit on associative `LoadPurpose::ReloadRebind`.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-fixtures`:
    - `crates/chip-fixtures/src/builtin_uri.rs` *(NEW)* — canonical `BUILTIN_SAMPLE_URI_PREFIX = "builtin://sample/"`, `is_builtin_sample_uri`, `parse_builtin_sample_uri`, `format_builtin_sample_uri`, `builtin_sample_asset_filename`, and `resolve_builtin_sample_asset_bytes(uri: &str) -> Result<Option<Vec<u8>>, SampleStepError>` mapping every built-in sample/tutorial primary asset, preloaded fixture model (e.g., `reach-measure-bosses/31-step-stop-fixture.stl`), and 2D vector asset (e.g., `pure-2d/13-router-panel.dxf`, `svg-badge/13-badge-logo.svg`) deterministically to exact bytes
    - `crates/chip-fixtures/src/lib.rs` — expose `builtin_uri` helpers
  - `chip-project`:
    - `crates/chip-project/Cargo.toml` — promote `chip-fixtures.workspace = true` from `[dev-dependencies]` to `[dependencies]` (strictly Layer 1 → Layer 5, cycle-free, zero new external crates)
    - `crates/chip-project/src/document.rs` — add `read_project_asset_bytes(project_dir: Option<&Path>, stored_path: &str) -> Result<Vec<u8>, String>` and `load_model_entry_cad_doc_from_project(...)` supporting both disk paths and `builtin://sample/...` URIs; ensure `portable_model_path` / path-normalization helpers leave `builtin://` URIs untouched
    - `crates/chip-project/src/validation.rs` — resolve `builtin://` model, fixture-model, and sketch `source_asset` URIs cleanly (verifying SHA-256 and loading geometry without requiring files on disk)
    - `crates/chip-project/src/bundle.rs` — update `pack_chipz_bundle_with_options` and `external_or_suspicious_assets_referenced`: treat `builtin://` URIs as trusted built-in assets (never flagged as external/suspicious) and **materialize concrete asset bytes** into `models/<asset>` or `vectors/<asset>` inside the `.chipz` ZIP, rewriting the bundled `project.chip.toml` manifest to portable relative archive paths
    - `crates/chip-project/src/lib.rs` — re-export `read_project_asset_bytes` and `chip_fixtures::{is_builtin_sample_uri, format_builtin_sample_uri, resolve_builtin_sample_asset_bytes}`
  - `chip-demos`:
    - `crates/chip-demos/src/catalog.rs` & `crates/chip-demos/src/phase35_samples.rs` — when `SampleBuildContext::asset_path` is `None` (in-memory sample open in GUI/MCP), stamp canonical `builtin://sample/<canonical_slug>/<filename>` URIs onto primary `ModelEntry.path`, preloaded fixture `ModelEntry.path` (`builtin://sample/reach-measure-bosses/31-step-stop-fixture.stl`), and 2D vector `SketchLayer.source_asset.path`; when `asset_path` is `Some(...)` (CLI `generate-sample-step` writing concrete disk files), preserve the explicit disk path behavior unchanged
  - `chip-cli`:
    - `crates/chip-cli/src/commands/mod.rs` (and `load_primary_cad_for_project` / fixture loaders) — route project model & fixture loading through `read_project_asset_bytes` so `chipcutter validate`, `generate`, `simulate`, `build`, `measure`, `reach`, `advisor`, and `bundle pack` all operate seamlessly on saved built-in sample `.chip.toml` files
  - `chip-mcp`:
    - `crates/chip-mcp/src/executor/project_cad.rs` — preserve `builtin://` URIs verbatim in `normalize_project_paths_for_save` and resolve `builtin://` models/fixtures transparently during `project_open` and CAD load
  - `chip-gui`:
    - `crates/chip-gui/src/app/loader/mod.rs` — preserve `builtin://` URIs untouched in `normalize_project_paths_for_save`; resolve `builtin://` URIs in `load_project_from_disk`, `reload_fixture_models_from_disk`, and background model load spawning (`spawn_builtin_model_load`)
    - `crates/chip-gui/src/app/mod.rs` & `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs` — add `ChipCutterApp::compute_active_workspace_aabb_world(&self) -> Option<Aabb3>` (union of posed active 3D model, active Setup stock transformed via `wcs_frame_posed()`, and all enabled resolved 3D fixtures) and `ChipCutterApp::reset_and_fit_isometric_workspace_camera(&mut self)`
    - `crates/chip-gui/src/app/loader/cad_apply.rs`, `sample_loaders.rs`, `headless_api/io.rs`, `mcp_bridge/dispatch.rs` — call `reset_and_fit_isometric_workspace_camera()` uniformly across every project/sample/`.chipz`/MCP load path while keeping `LoadPurpose::ReloadRebind` (when a model was already loaded) preserving user orbit/pan/zoom
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess`, `CLI`, and `GUI` bindings for built-in sample persistence (`7.3`) and `InProcess` / `GUI` bindings for viewport isometric camera reset (`7.2`)
    - `behavior/project/builtin_sample_persistence.feature` — remove `@ignore` from both scenarios once passing across `InProcess`, `CLI`, and `GUI`
    - `behavior/gui/workspace_polish_and_status_bar.feature` — remove `@ignore` from the viewport camera reset scenario once passing across `InProcess` and `GUI` (`Not Applicable` on `CLI`)
- **New Dependencies:** None (zero external crates added; only internal workspace dependency `chip-fixtures` promoted from `[dev-dependencies]` to `[dependencies]` in `chip-project`).
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Strict zip-slip and external-asset exfiltration guards in `chip-project/src/bundle.rs` remain intact (`builtin://` resolver accepts only registered static catalog slugs/filenames—never arbitrary filesystem paths or `..` segments).
  - Byte-for-byte parity on all existing `v1`–`v4` golden G-code snapshots and `samples_coverage_e2e`.
  - Zero edits to existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Deterministic `builtin://sample/<slug>/<asset>` URI Scheme (`chip-fixtures`, `chip-project`, `chip-demos`)
- **URI Syntax:** `builtin://sample/<canonical_slug>/<asset_filename>`
  - Examples:
    - `builtin://sample/rotary-crankshaft-fixture/29-eccentric-crankshaft.stl`
    - `builtin://sample/cam-torture/sample_cam_torture_block.step`
    - `builtin://sample/reach-measure-bosses/31-reach-measure-bosses.step`
    - `builtin://sample/reach-measure-bosses/31-step-stop-fixture.stl`
    - `builtin://sample/pure-2d/13-router-panel.dxf`
    - `builtin://sample/svg-badge/13-badge-logo.svg`
- **Strict Allowlist Resolution (`crates/chip-fixtures/src/builtin_uri.rs`):**
  - Rejects empty slugs, path separators inside `<slug>` or `<asset>`, `..` traversal segments, and unregistered names with a clear `SampleStepError` diagnostic.
  - Covers every 3D STEP, STL, OBJ, 3MF, companion fixture STL, and 2D DXF/SVG asset across all built-in samples and tutorials (verified by a unit test iterating `SampleId::ALL` to prove 100% round-trip byte equality against `SampleId::generate_asset_bytes()` and `SampleId::generate_fixture_assets()`).
- **Save, Reload, & `.chipz` Materialization Semantics:**
  - **Save `.chip.toml`:** `normalize_project_paths_for_save` (in both `chip-gui` and `chip-mcp`) checks `is_builtin_sample_uri(&entry.path)` / `is_builtin_sample_uri(&asset.path)` and leaves `builtin://` URIs untouched (never rewriting them into broken relative paths).
  - **Reload `.chip.toml` (GUI / CLI / MCP / Validator):** Any model or sketch `source_asset` starting with `builtin://sample/` resolves bytes in memory via `resolve_builtin_sample_asset_bytes`, checks SHA-256 cleanly, and loads into `CadDocument` (both primary part models and `ModelRole::Fixture` models) without touching disk.
  - **Pack `.chipz` (`pack_chipz_bundle_with_options`):** Resolves `builtin://` assets via `read_project_asset_bytes`, writes their concrete bytes into `models/<sanitized_filename>` or `vectors/<sanitized_filename>` inside the ZIP archive, and rewrites the bundled `project.chip.toml` paths to `models/<filename>` / `vectors/<filename>` so any unpacked `.chipz` contains concrete standalone CAD/mesh/vector files on disk.

### 2. Unified Reset & Fit Isometric Camera on Project Load (`chip-gui`)
- **Workspace Bounding Volume (`compute_active_workspace_aabb_world`):**
  - Starts from `Aabb3::EMPTY` and unions:
    1. Posed primary 3D model AABB (applying `active_setup.model_transform` to the 8 corners of `loaded_model.doc.aabb_mm` when present).
    2. Active Setup stock AABB (`rs.stock.aabb_wcs()` corners transformed via `rs.wcs_frame_posed().local_to_world_point(...)`, covering both 3D and Pure-2D jobs).
    3. All enabled resolved 3D workholding fixtures (`resolve_setup_fixtures` AABB corners transformed via `rs.wcs_frame_posed().local_to_world_point(...)`, so vises, rotary headstocks/tailstocks, fixture plates, V-blocks, and 1-2-3 blocks are framed cleanly inside the initial view).
- **Atomic Camera Reset (`reset_and_fit_isometric_workspace_camera`):**
  - Resets `self.camera.turntable_frame` to the active Setup's posed WCS frame (`rs.wcs_frame_posed()`, or `RigidFrame3::IDENTITY` if unavailable).
  - Resets free-trackball / turntable orientation unconditionally to **`StandardView::Isometric`** (`self.camera.set_standard_view(StandardView::Isometric)`), wiping any previous project's custom orbit, pan target, or zoom scale.
  - Fits the camera to `compute_active_workspace_aabb_world()` (falling back gracefully to raw model AABB if setup resolution is pending).
- **Complete Load-Path Wiring & Reload Preservation:**
  - Trigger `reset_and_fit_isometric_workspace_camera()` on:
    - `LoadPurpose::FreshImport` (opening `.chip.toml`, `.chipz`, STEP, or 3D mesh)
    - `LoadPurpose::SeedSample` & `LoadPurpose::SeedBlankSample` (all 3D built-in samples)
    - Pure-2D `.chip.toml` / `.chipz` opens and `load_catalog_pure2d_demo`
    - `headless_api/io.rs` project/bundle/sample loaders and `mcp_bridge/dispatch.rs` (`project_open`, `samples_manage(load)`)
  - Keep `LoadPurpose::ReloadRebind` (when `was_model_empty == false`) strictly preserving the user's current camera orientation, target, and zoom so associative CAD reload never jars the viewport.

---

## BDD Scenarios Planned

- **Untags 3 `@ignore` scenarios** (`6` → `3` Phase 37 `@ignore` scenarios remaining):
  - `behavior/project/builtin_sample_persistence.feature` (`InProcess`, `CLI`, `GUI`):
    1. `Saving a built-in sample project with synthetic part and fixture geometry as a standalone project file reloads cleanly` (`7.3`)
    2. `Exporting a built-in sample project as a portable archive packages its geometry files and reloads cleanly after unpacking` (`7.3`)
  - `behavior/gui/workspace_polish_and_status_bar.feature` (`InProcess`, `GUI`; `Not Applicable` on `CLI`):
    3. `Opening a project or built-in sample resets the 3D viewport camera to an isometric view fitted to the model, stock, and enabled fixtures` (`7.2`)

---

## Verification Plan

1. **Built-In URI & Bundle Materialization Tests (`chip-fixtures`, `chip-demos`, `chip-project`):**
   - `cargo test --locked -p chip-fixtures builtin_uri`
   - `cargo test --locked -p chip-demos`
   - `cargo test --locked -p chip-project --test samples_coverage_e2e`
   - `cargo test --locked -p chip-project bundle`
2. **CLI, MCP, & GUI Load/Camera Tests:**
   - `cargo test --locked -p chip-cli`
   - `cargo test --locked -p chip-mcp --test mcp_e2e`
   - `cargo test --locked -p chip-gui camera`
3. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
