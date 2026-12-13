# Milestone p42-m3 Implementation Plan — Multi-Model & Multi-Body Parity Across GUI, CLI, & MCP

## Goal

Expose `p42-m2`'s multi-model and multi-body STEP engine uniformly across the desktop GUI (`chip-gui`), headless CLI (`chip-cli`), standalone and embedded MCP servers (`chip-mcp`, `chip-gui/app/mcp_bridge`), and all three `chip-bdd` drivers (`InProcess`, `CLI`, `GUI`). Deliver multi-model project importing, expandable STEP solid body browsing, Setup Inspector **Setup Parts & Placement** controls, zero-copy per-part GPU rendering with inverse-transform picking and an interactive 3D translate/rotate gizmo, complete CLI migration off `load_primary_cad_for_project` (preserving the `768 KiB` Windows stack guard), and promote **`9` incoming BDD scenarios** (`4` in `behavior/cad/multi_body_step_parts.feature` + `5` in `behavior/setups/multi_model_shared_stock.feature`) from `@ignore` to `100%` passing three-driver parity with Rule 4 negative assertion tests.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m3` / `../ChipCutter-wt-p42-m3` (branches after `p42-m2` merges to `main`)
- **Crates & Files:**
  - **`crates/chip-gui`:**
    - `crates/chip-gui/src/app/mod.rs`, `crates/chip-gui/src/app/loader/` — generalize `CadAssetsState` from single `model: Option<LoadedModelState>` to `part_cads: BTreeMap<String, LoadedModelState>` plus a per-Setup composed `CadDocument` + `CadPicker` + `ComposedCadProvenance` cache; add `"Add Model to Project..."` import flow (STEP + STL/OBJ/3MF) alongside `"Replace / Import"`.
    - `crates/chip-gui/src/panels/browser/models_section.rs`, `setups_section.rs`, `context_menus.rs`, `actions.rs` — list all `ModelRole::Part` models under `Models (N)` with expandable child rows for multi-body STEP solid bodies, add Setup-scoped `Parts` rows under each Setup, and enable per-model reload/replace/remove actions in context menus.
    - `crates/chip-gui/src/panels/setup_inspector/wcs_tab.rs`, `mod.rs`, `tests.rs` — add **Setup Parts & Placement** section allowing selection of any part/STEP body in the Setup, include/exclude checkbox, per-part `render_orientation_panel` (Euler XYZ / Move / arbitrary Axis-Angle / Lay-Flat / Align-Edge / Center-XY / Drop-Z0 / Align-Top-Z0 / Reset), and optional quick spacing / auto-arrange helper, verified by 10-frame headless `egui` layout stability (`<= 1.0 px`) and zero banned Unicode glyphs.
    - `crates/chip-gui/src/viewport/pipeline.rs`, `scene_builders.rs`, `gizmos/mod.rs`, `gizmos/part_transform.rs` (new submodule), `app/viewport_controller/` — render per-part GPU model buffers with independent world transforms at 60 FPS (highlighting selected part, dimming excluded parts), implement inverse-transform raycast picking across all placed parts (binding `SelectionBinding.model_id` automatically), and add an interactive 3D translate/rotate gizmo (X/Y/Z arrows, XY plane handle, X/Y/Z rotation rings, snap step, single atomic Undo snapshot + composed-CAD rebuild on drag release).
    - `crates/chip-gui/src/app/mcp_bridge/dispatch.rs`, `gui_tools.rs`, `schema.rs` — sync `part_cads` and expose model/body/setup-part focus, listing, and pose state.
    - `crates/chip-gui/src/app/headless_api/` — expose headless GUI actions for multi-model add, per-part Setup placement, include/exclude toggle, and STEP body inspection so `GuiDriver` exercises the exact desktop GUI paths.
  - **`crates/chip-cli`:**
    - Migrate all 15+ commands (`generate.rs`, `measure.rs`, `reach.rs`, `keepout.rs`, `sketch.rs`, `advisor.rs`, `workholding_plate.rs`, `op.rs`, `setup/inspect.rs`, `setup/pose_rotary.rs`, `setup/stock_wcs.rs`, `transform_model.rs`, `bundle_reload_tools.rs`, `validate_sim_build.rs`, `import_mesh.rs`) off `load_primary_cad_for_project` onto unified multi-part Setup loading (`load_project_part_cads` + `compose_setup_cad_document`).
    - Extend `crates/chip-cli/src/commands/project.rs` (`project list-models`), `inspect.rs` (`inspect <multi-body.step> --json` per-body array), `setup/mod.rs` + `setup/pose_rotary.rs` + `setup/inspect.rs` (`setup list-parts`, `setup set-part-pose`), `transform_model.rs` (`--model <id>`), and `bundle_reload_tools.rs` (`reload-step --model <id>`), keeping every large `Args` struct boxed (`Box<...>`) and dispatched via `#[inline(never)]`.
  - **`crates/chip-mcp`:**
    - `crates/chip-mcp/src/executor/mod.rs`, `project_cad.rs`, `setups_workholding.rs`, `ops_pipeline.rs`, `schema.rs` — generalize `LoadedCadAssets` to `part_cads: BTreeMap<String, CadDocument>`, extend `project_models`, `cad_inspect`, and `setup_inspect`, and add `setup_set_part_pose` (with mandatory `require_write_access` write gating).
  - **`crates/chip-bdd` & `behavior/`:**
    - Wire `InProcess`, `CLI`, and `GUI` bindings + procedural multi-body STEP / multi-model `GenCtx` builders + Rule 4 negative assertion unit tests.
    - Untag `behavior/cad/multi_body_step_parts.feature` (`4` scenarios) and `behavior/setups/multi_model_shared_stock.feature` (`5` scenarios).
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - `size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`, and `cli_parser_fits_inside_small_windows_stack` (`768 KiB`) remain green.
  - Zero edits to the `79` pre-existing `.feature` files; `behavior/simulation/standalone_gcode_backplot.feature` (`7` scenarios) remains `@ignore` until `p42-m5`.
  - Zero production `.rs` files exceed `2,500` LOC.

---

## Proposed Changes

### 1. Desktop GUI Multi-Part Assets, Browser Tree, & Setup Inspector (`chip-gui`)
- **Multi-Part Asset Store (`app/mod.rs`, `app/loader/`):**
  - Replace `CadAssetsState.model: Option<LoadedModelState>` with:
    - `pub part_cads: BTreeMap<String, LoadedModelState>` (keyed by `ModelEntry.id`, ordered deterministically)
    - `pub composed_setup_cache: HashMap<String, CachedComposedSetup>` storing `(revision_sig, Arc<CadDocument>, Arc<CadPicker>, Arc<TopologyGraph>, Arc<ComposedCadProvenance>)` per Setup so idle 60 FPS frames never recompose B-Rep documents or rebuild BVHs.
    - Convenience accessor `primary_part_model(&self, project: &ProjectDocument) -> Option<&LoadedModelState>` for single-model shortcuts.
  - Add `"Add Model to Project..."` (`BrowserAction::AddStepDialog` / `BrowserAction::AddMeshDialog`) in the File menu, Welcome/Toolbar import dropdown, and `Models (N)` folder menu so users can append additional STEP/STL/OBJ/3MF parts (`model_2`, `model_3`, ...) alongside existing models without replacing `model_1`, while keeping `"Replace Model..."` scoped to the chosen model entry.
- **Project Browser Tree (`panels/browser/models_section.rs`, `setups_section.rs`, `context_menus.rs`):**
  - Under `Models (N)`, list every `ModelRole::Part` (and `ModelRole::Fixture`) model with role/transform badges and per-model context menus (`Model Properties`, `Reload from Disk`, `Replace Model...`, `Remove Model`).
  - When a loaded STEP `CadDocument` has `doc.bodies.len() > 1`, render expandable child rows under that model node (`TreeNodeKey::ModelBody { model_idx, body_idx }`) displaying body name, solid ID, and bounding dimensions; clicking focuses/highlights that specific solid body in the 3D viewport.
  - Under each Setup node, add a collapsible `Parts (K/N)` sub-group listing every part / STEP body participating in that Setup with an inclusion badge (`Included` / `Excluded`) and click-to-select in Setup Inspector.
- **Setup Inspector — **Setup Parts & Placement** (`panels/setup_inspector/wcs_tab.rs`):**
  - Upgrade the `"Target Bodies"` + `"Model Orientation & Placement (This Setup)"` flow into a cohesive **Setup Parts & Placement** card when multiple models or multi-body STEP solids exist (while remaining streamlined and clutter-free for single-body projects):
    - Part selector list / combo listing every project part and individual STEP solid body (plus `"All Parts"` batch mode).
    - Per-part `Include in Setup` checkbox (preventing excluding the last remaining part when required, with clear tooltip).
    - Full per-part `render_orientation_panel` (Euler XYZ, Translate XYZ, Arbitrary Axis-Angle, `Y-Up -> Z-Up`, `Center XY`, `Drop Bottom to Z=0`, `Align Top to Z=0`, `Lay Flat on Face...`, `Align Edge -> +X / +Y...`, and `Reset`), routing viewport pick modes with the selected `PartKey` (`PickSetupLayFlatFace { setup_idx, part_key }`, `PickSetupAlignEdge { setup_idx, part_key, target_axis }`).
    - Optional **Quick Arrange** helper (`Arrange Parts in XY` with configurable part spacing mm, laying out included parts side-by-side on `Z = 0` without overlap in a single atomic Undo edit).
  - Add headless `egui` test in `setup_inspector/tests.rs` verifying multi-part selection, include/exclude toggling, per-part pose edits, Quick Arrange atomic Undo, zero banned Unicode glyphs, and 10-frame layout stability (`<= 1.0 px` drift).

### 2. Zero-Copy Multi-Part Viewport Rendering, Inverse-Transform Picking, & 3D Transform Gizmo (`chip-gui`)
- **Per-Part GPU Model Buffers (`viewport/pipeline.rs`, `scene_builders.rs`):**
  - Upload one GPU vertex/index buffer per `(model_id, body_idx)` (cached by `LoadedModelState.revision`) paired with a lightweight per-instance `Mat4` model-to-world uniform transform derived from the active Setup's `SetupPartPlacement.transform` (or legacy `setup.model_transform`).
  - Render included parts normally, highlight the currently focused part/body with subtle accent rim/selection tint, and render excluded parts dimmed/translucent (when visibility toggle is on) so the machinist sees spatial context without confusion.
- **Inverse-Transform Raycast Picking (`app/viewport_controller/picking.rs`):**
  - Transform screen rays into each placed part's local space (`world_to_part_local(&ray)`) and intersect against each part's `CadPicker`, choosing the nearest world-space hit `t`.
  - Resolve hits directly to `(PartKey, local_entity_id)` so face/loop/edge/hole selection populates `SelectionBinding.model_id = Some(part_key.model_id)` cleanly, and measurement/inspection works seamlessly across multiple parts.
- **Interactive 3D Translate / Rotate Gizmo (`viewport/gizmos/part_transform.rs`, `app/viewport_controller/`):**
  - When a part is selected in Setup Inspector (or toggled via gizmo toolbar button `G` / `R`), render a clean 3D transform gizmo anchored at the selected part's posed centroid:
    - **Translation:** Color-coded X (red), Y (green), Z (blue) axis arrows + XY planar drag square.
    - **Rotation:** Color-coded X, Y, Z rotation rings around the part pivot.
    - **Snap Step:** Optional snap toggle (e.g., `1.0 mm` / `0.05 in` linear, `5 deg` / `15 deg` angular; hold `Shift` for fine drag).
    - **60 FPS Drag Invariant:** While dragging, update only the transient gizmo preview `SetupModelTransform` and per-part GPU uniform `Mat4` (zero `ProjectDocument` clones, zero B-Rep recomposition). On mouse release, record **one** atomic `UndoHistory` snapshot via `project.apply_setup_part_placement(...)`, invalidate the Setup's composed CAD cache, and mark affected operations `Dirty`.
- **Embedded GUI MCP Bridge (`app/mcp_bridge/{dispatch,gui_tools,schema}.rs`):**
  - Sync `part_cads` between `ChipCutterApp.assets` and the embedded MCP executor, and extend GUI focus/inspection tools (`gui_select_model`, `gui_focus_setup_part`) so live desktop sessions inspect and manipulate multi-part Setups identically to standalone MCP.

### 3. Headless CLI Migration & Multi-Part Commands (`chip-cli`)
- **Full Caller Migration (`crates/chip-cli/src/commands/`):**
  - Replace all `15+` direct `load_primary_cad_for_project` call sites (`generate.rs`, `measure.rs`, `reach.rs`, `keepout.rs`, `sketch.rs`, `advisor.rs`, `workholding_plate.rs`, `op.rs`, `setup/inspect.rs`, `setup/pose_rotary.rs`, `setup/stock_wcs.rs`, `transform_model.rs`, `bundle_reload_tools.rs`, `validate_sim_build.rs`, `import_mesh.rs`) with `load_project_part_cads` + `compose_setup_cad_document` (resolving the target Setup cleanly while keeping single-model behavior 100% identical).
- **New & Extended CLI Subcommands (Strictly Boxed for `768 KiB` Windows Stack):**
  - `chipcutter project list-models <project> [--json]` — lists every `ModelEntry` (`id`, `role`, `path`, `sha256`, `transform`, plus per-body STEP summary when loaded).
  - `chipcutter inspect <file.step> --json` — adds a `bodies: [{ body_index, body_id, name, step_entity_id, face_count, edge_count, aabb_mm }]` array alongside existing top-level fields.
  - `chipcutter setup list-parts <project> [--setup <id|name>] [--json]` — lists all parts/STEP bodies in the Setup with `included` flag, `transform`, and posed `aabb_mm`.
  - `chipcutter setup set-part-pose <project> --part <model_id[:body_idx]> [--setup <id|name>] [--include | --exclude] [--translate X,Y,Z] [--rotate RX,RY,RZ] [--lay-flat-face <face_id>] [--center-xy] [--drop-z0] [--align-top-z0] [--reset] [-o <out>]` — updates a single part/body placement atomically (boxed `Box<SetupSetPartPoseArgs>`, `#[inline(never)]`).
  - `chipcutter transform-model <project> [--model <id>] ...` — targets `--model <id>` (defaulting to the primary part model when omitted).
  - `chipcutter reload-step <project> <new.step> [--model <id>] ...` — runs scoped associative reload on `--model <id>` (defaulting to the primary part model when omitted) without disturbing other models' selections.
  - Verify `cli_parser_fits_inside_small_windows_stack` (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`) passes on every build.

### 4. Standalone & Embedded MCP Parity (`chip-mcp`)
- Generalize `LoadedCadAssets` (`crates/chip-mcp/src/executor/mod.rs`) from single `primary_cad: CadDocument` to `part_cads: BTreeMap<String, CadDocument>` (retaining a compatibility accessor `primary_cad(&self) -> &CadDocument` returning the primary part or empty doc).
- Extend existing MCP tools and schemas cleanly:
  - `project_models`: support `action: "list" | "add" | "remove" | "reload" | "transform"` with per-model `model_id` and per-body STEP summary array (mutating actions gated by `require_write_access`).
  - `cad_inspect`: accept optional `model_id` parameter and return per-body details (`body_index`, `body_id`, `name`, `aabb_mm`, `face_count`) for multi-body STEP files.
  - `setup_inspect`: include `part_placements` and per-part posed bounds alongside resolved WCS and shared stock dimensions.
  - Add `setup_set_part_pose` tool (write-gated via `require_write_access`): accepts `setup`, `part` (`model_id` + optional `body_index`), `included`, and rigid pose / preset helpers (`translate_mm`, `rotate_deg`, `center_xy`, `drop_z0`, `align_top_z0`, `reset`).

### 5. Three-Driver BDD Wiring & Rule 4 Negative Tests (`chip-bdd`, `behavior/`)
- Add procedural multi-body STEP assembly and multi-model `GenCtx` builders in `crates/chip-bdd` (producing real deterministic multi-body STEP bytes with `NAUO` + `ITEM_DEFINED_TRANSFORMATION` offsets and multi-file project fixtures).
- Implement `InProcessDriver`, `CliDriver` (materializing all `world.model_files` cleanly via Phase 40's multi-model driver support), and headless `GuiDriver` bindings for every new step using strict lowercase ASCII `kebab-case` `StepParam` enums passing `no_ambiguous_adjacent_contextual_ops`.
- Add Rule 4 negative assertion unit tests in `crates/chip-bdd/src/` proving every new `Then` helper fails deterministically when:
  - STEP bodies collapse to the origin or lose relative spacing,
  - excluded parts still expand shared stock bounds or get machined,
  - moving Part B fails to update Part B's toolpath or corrupts Part A's toolpath,
  - reloading Model B corrupts Model A's selections, or
  - a multi-body target gouge fails to report the gouged `part_name`.
- Remove `@ignore` from all `4` scenarios in `behavior/cad/multi_body_step_parts.feature` and all `5` scenarios in `behavior/setups/multi_model_shared_stock.feature`.

---

## BDD Scenarios Planned

- **Untagged in `p42-m3` (`9` scenarios total):**
  - `behavior/cad/multi_body_step_parts.feature` (`4` scenarios) — promoted from `@ignore` to Active (`100%` 3-driver parity).
  - `behavior/setups/multi_model_shared_stock.feature` (`5` scenarios) — promoted from `@ignore` to Active (`100%` 3-driver parity).
- **Zero edits to pre-existing `.feature` files:** All `79` pre-existing `.feature` files remain untouched; `behavior/simulation/standalone_gcode_backplot.feature` (`7` scenarios) remains `@ignore` pending `p42-m5`.

---

## Verification Plan

1. **GUI, CLI, & MCP Unit/Integration Tests:**
   - `cargo test --locked -p chip-gui setup_inspector`
   - `cargo test --locked -p chip-gui viewport`
   - `cargo test --locked -p chip-gui browser`
   - `cargo test --locked -p chip-cli cli_parser_fits_inside_small_windows_stack`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cli --test cli_end_to_end`
   - `cargo test --locked -p chip-mcp`
2. **Full 3-Driver BDD Parity & Meta-Audits:**
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `cargo test --locked -p chip-bdd p42` (Rule 4 negative assertion tests)
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
3. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
