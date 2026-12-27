[Phase 57 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p57-m2 — Desktop GUI Project Properties, Tool Library, & 2D Sketch Command Adoption (`D7` + `D6`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p57-m3` and `p57-m4` after `p57-m1` lands; owns `crates/chip-gui/` exclusively, leaving `app/mcp_bridge/dispatch.rs` untouched for `p57-m5`)*
**Branch / Worktree:** `phase-57-m2` / `../ChipCutter-wt-p57-m2`

---

## 1. Goal

Migrate all **`51` GUI D7 + D6 direct mutation sites** (`21` D7 + `30` D6, burning `chip-gui` direct sites from **`88 -> 37` [`87.0%` command-routed]**) onto `ProjectSession::execute_with_context` (passing `QueryContext` with `custom_fonts`, `tool_library`, `primary_cad`, and `cad_docs`), **completely zeroing** direct mutation sites across **`panels/browser/{mod,actions,drag_reorder}.rs`** and **`panels/sketch_inspector/mod.rs`**, closing the hidden `ops.push(op)` bypass in `sketch_inspector/mod.rs::create_quick_sketch_op`, fixing `set_sketch_visibility_headless` Undo, `modals.rs` `machine_id` Undo, `picking.rs` & `sketch_authoring.rs` missing dirtying, and custom-font region rebuilds, keeping **`app/mod.rs` (`2,176` LOC) strictly net `<= 0` LOC**, and adding dedicated sibling unit tests.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-gui/` ONLY, excluding `app/mcp_bridge/dispatch.rs`):**
  - **Domain D7 — Project Properties, Tool Library, Material Presets, & Machine Swap (`21` GUI direct sites):**
    - `crates/chip-gui/src/app/modals.rs` (`993` LOC, `10` D7 + `1` D6 direct sites):
      - Route Project Settings modal (`name`, `display_units`, `workpiece_material`, `machine_id`, `sync_setups`), Machine Switch / Tool Swap modal, and Material Preset Match commits through `UpdateProjectProperties`, `ApplyMatchingMaterialPresets`, and `SwapProjectMachine` — **fixing the audited `legacy_doc_mut()` Undo bypass on `machine_id` at `L404, 465`**!
      - Route New Sketch / Sketch Import modal commit through `AddSketch` with `QueryContext::custom_fonts`.
    - `crates/chip-gui/src/panels/tool_library/mod.rs` (`1,320` LOC, `2` D7 direct sites):
      - Route all embedded-project tool mutations (Add, Edit, Duplicate, Remove / Force Remove, Prune Unused, Sync from Global / Machine, Import Fusion 360, Upsert / Remove Cutting Preset) through `AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`, `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`, and `RemoveProjectToolPreset` *(while keeping user global library edits on `ToolLibrary` unaffected!)*.
    - `crates/chip-gui/src/app/commands.rs` (`530` LOC, `2` D7 + `1` D6 direct sites):
      - Route Command Palette project property / preset-match / tool-sync and quick-sketch actions through D7/D6 `ProjectCommand`s.
    - `crates/chip-gui/src/app/pane_behavior.rs` (`1,940` LOC, `2` D7 + `1` D6 direct sites):
      - Route Project Inspector property / `apply_machine_defaults_requested` / preset actions and Sketch Inspector commit actions through `doc_session.execute_with_context(..., &query_ctx)`.
    - `crates/chip-gui/src/app/mod.rs` (`2,176` LOC — **MUST stay net `<= 0` LOC!**):
      - Replace its `1` D7 + `1` D6 direct sites cleanly with concise `doc_session.execute_with_context(...)` calls without increasing line count (extract helper into a sibling module if needed).
    - `crates/chip-gui/src/app/headless_api/profiles_tools.rs` (`566` LOC, `1` D7 direct site):
      - Route headless project tool CRUD/sync/machine-swap hooks through D7 `ProjectCommand`s.
    - `crates/chip-gui/src/app/loader/{cad_apply.rs,sample_loaders.rs}` (`754` / `283` LOC, `2` D7 direct sites):
      - Route post-load machine-defaults / material-preset updates on active sessions through `UpdateProjectProperties` / `ApplyMatchingMaterialPresets`.
  - **Domain D6 — 2D Sketches, Typography, Vector Import, & Sketch Transforms (`30` GUI direct sites, incl. shared `browser/mod.rs:580`):**
    - `crates/chip-gui/src/panels/browser/{mod.rs,actions.rs,drag_reorder.rs}` (`1,147` / `373` / `216` LOC — **ALL `3` FILES ZEROED!**):
      - Route sketch & sketch-entity visibility toggles, renames, duplicates, deletions, preset entity additions, and drag-and-drop reordering through `UpdateSketchMetadata`, `DuplicateSketch`, `RemoveSketch`, `ReorderSketch`, `AddSketchEntity`, `DuplicateSketchEntity`, `RemoveSketchEntity`, and `ReorderSketchEntity` — retiring the remaining D7/D6 site at `browser/mod.rs:580` and achieving **0 direct mutation sites across the entire `panels/browser/` directory!**
    - `crates/chip-gui/src/panels/sketch_inspector/mod.rs` (`1,135` LOC — **ZEROED!**):
      - Route all sketch metadata, entity CRUD, entity move, layer transform, and rebuild actions through D6 `ProjectCommand`s with `QueryContext::custom_fonts` (retiring `&mut ProjectDocument` from `SketchInspectorCtx`!).
      - **CLOSE HIDDEN BYPASS (`L596-656`, `create_quick_sketch_op`):** Replace direct `ops.push(op)` with `ProjectCommand::AddOperation` + `ProjectCommand::SetOperationSelection`, gaining unique operation IDs, embedded tool resolution, Undo, and Rest Machining invalidation!
    - `crates/chip-gui/src/panels/vector_import_modal.rs` (`1,583` LOC, `3` D6 direct sites):
      - Route DXF/SVG vector import (with initial `SketchLayerTransform`) and existing-sketch transform application through `AddSketch` and `TransformSketchLayer` with `QueryContext::custom_fonts`.
    - `crates/chip-gui/src/app/viewport_controller/{picking.rs,sketch_authoring.rs}` (`1,485` / `354` LOC, `4` D6 direct sites — **`sketch_authoring.rs` ZEROED!**):
      - Route 3D planar-face sketch rebind (`picking.rs:896` — **fixing missing dependent op dirtying!**) through `UpdateSketchMetadata { anchor: Some(..), .. }`.
      - Route interactive viewport `PlaceText` and `Draw Sketch` entity commits (`sketch_authoring.rs:153, 189` — **fixing missing dirtying & dropped `custom_fonts`!**) through `AddSketch` / `AddSketchEntity` with `QueryContext::custom_fonts`.
    - `crates/chip-gui/src/app/headless_api/{setup_sketch.rs,sketch_transform.rs,io.rs,pipeline.rs,ui_drive.rs}` (`13` D6 direct sites):
      - Route all headless sketch add/update/visibility/duplicate/remove/reorder, entity CRUD/move, layer transform, vector import, and rebuild hooks through D6 `ProjectCommand`s with `QueryContext::custom_fonts`:
        - **Fixes `set_sketch_visibility_headless` skipping Undo** (now identical to Project Browser!).
        - **Retires triplicated `finalize_sketch_mutation` helpers calling `rebuild_regions(None)`**!
  - **Note on `mcp_bridge/dispatch.rs`:** Leave `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` untouched in Wave 2 so `p57-m2` remains 100% disjoint from `p57-m4`; `p57-m5` updates `is_session_command_tool` (`19 -> 23`) and trims the fallback (`4 -> 1`).
  - **Dedicated Sibling GUI Command Unit Tests (NEVER bloat large test files!):**
    - `crates/chip-gui/src/panels/tool_library/project_tools_command_tests.rs` (*NEW*): Modal `machine_id` edit recording Undo & preserving 4-axis rotary post; project tool add/edit/remove (protecting V-Carve clearing tool unless forced)/prune/sync/preset dirtying Rest + carryover; dialog open layout stability (`<= 1.0 px` drift over 8–10 headless frames for any touched modal).
    - `crates/chip-gui/src/panels/sketch_inspector/sketch_command_tests.rs` (*NEW*): Browser & Sketch Inspector CRUD/visibility/reorder parity; `create_quick_sketch_op` routing through `AddOperation` with unique IDs & Undo; `set_sketch_visibility_headless` recording Undo while keeping clean ops `Clean`; 3D face rebind & viewport `PlaceText` dirtying ops & preserving `custom_fonts`; `TransformSketchLayer` zero-scale rejection with zero Undo.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-cli`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
wc -l crates/chip-gui/src/app/{mod.rs,modals.rs,commands.rs,pane_behavior.rs} \
  crates/chip-gui/src/panels/browser/{mod.rs,actions.rs,drag_reorder.rs} \
  crates/chip-gui/src/panels/{sketch_inspector/mod.rs,tool_library/mod.rs,vector_import_modal.rs} \
  crates/chip-gui/src/app/viewport_controller/{picking.rs,sketch_authoring.rs} \
  crates/chip-gui/src/app/headless_api/{profiles_tools,setup_sketch,sketch_transform,io,pipeline,ui_drive}.rs
```
