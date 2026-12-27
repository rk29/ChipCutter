[Phase 57 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p57-m1 — 24 Core Project/Tool & 2D Sketch Commands (`D7` + `D6`)

**Wave:** 1 *(Foundation — lands first on the Phase 57 branch before Wave 2 fans out into 3 completely disjoint parallel worktrees)*
**Branch / Worktree:** `phase-57-m1` / `../ChipCutter-wt-p57-m1`

---

## 1. Goal

Implement all **`24` new typed, serde-serializable `ProjectCommand` variants** (`55 -> 79`) on top of the existing `ProjectSession::execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>)` boundary (**zero signature changes** to `execute_with_context` or `QueryContext<'_>`, which already carries `primary_cad`, `cad_docs`, `tool_library`, `custom_fonts`, and `project_dir`) covering **Project Properties, Tool Library, Material Presets, & Machine Swap (`D7`, `11` commands in `commands/project_tools.rs`)** and **2D Sketches, Typography, Vector Import, & Sketch Transforms (`D6`, `13` commands in `commands/sketches.rs`)**—with pre-mutation validation, rotary post preservation on `sync_setups=true`, `display_units` expression re-evaluation, V-Carve `clearing_tool_id` protection and dirtying, unified `finalize_sketch_in_project` using `ctx.custom_fonts`, collision-free sketch/entity IDs, legacy `Circle::center_xy` normalization, Rest Machining + transitive carryover invalidation, atomic Undo/Redo, and exhaustive unit & `serde_json` round-trip tests.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-project/` ONLY):**
  - `crates/chip-project/src/commands/mod.rs` (`1,188` LOC) & optional `crates/chip-project/src/commands/dispatch.rs` *(NEW, `< 400` LOC)*:
    - Add all `11` D7 + `13` D6 `ProjectCommand` variants deriving `Serialize, Deserialize, Debug, Clone, PartialEq` (zero embedded `CadDocument` or `CustomFontMap` fields).
    - Extract `execute_project_command` dispatch routing into `commands/dispatch.rs` so `commands/mod.rs` stays well under `1,400` LOC.
  - `crates/chip-project/src/commands/outcome.rs` (`676` LOC -> `~1,050` LOC):
    - Add all `24` matching `CommandOutcome` variants and structured `CommandError` variants (`UnknownMachine`, `InvalidProperty`, `ToolNotFound`, `ToolInUse`, `InvalidToolGeometry`, `InvalidCuttingParams`, `PresetNotFound`, `InvalidSwapChoice`, `SketchOutOfRange`, `EntityOutOfRange`, `InvalidSketchEntity`, `InvalidSketchTransform`).
  - `crates/chip-project/src/commands/project_tools.rs` *(NEW, `< 1,000` LOC)* & `crates/chip-project/src/commands/project_tools_tests.rs` *(NEW, `< 750` LOC)*:
    - Implement all **`11` D7 Project Properties, Tool Library, Material Presets, & Machine Swap handlers**:
      1. `UpdateProjectProperties { name, display_units, workpiece_material, machine_id, sync_setups, apply_matching_presets, undo_label }` -> `CommandOutcome::ProjectPropertiesUpdated`:
         - Validates trimmed non-blank `name` (`CommandError::EmptyName`) and resolves any requested `machine_id` against built-in + user machine definitions (`CommandError::UnknownMachine`) *before* mutating or pushing Undo.
         - Zero-Undo no-op when all fields are unchanged and `apply_matching_presets == false`.
         - When `machine_id` changes (or `sync_setups == true`), invokes `doc.apply_machine_defaults(&machine, sync_setups)` — preserving 4-axis rotary post profiles and syncing rotary chuck dimensions (fixing MCP `project_set_properties`!).
         - When `display_units` changes, runs `doc.reevaluate_sketches(ctx.custom_fonts)` (fixing CLI & MCP expression drift!) and marks sketch-dependent operations + Rest + transitive carryover dependents dirty.
         - When `apply_matching_presets == true`, applies best matching material presets across primary AND V-Carve clearing tools with Rest + carryover dirtying.
      2. `ApplyMatchingMaterialPresets { workpiece_material, undo_label }` -> `CommandOutcome::MaterialPresetsApplied`:
         - Updates `doc.workpiece_material` if specified (rejecting blank names), matches best presets across BOTH primary `op.tool_id` and V-Carve `clearing_tool_id` references, and marks updated ops + downstream Rest Machining + transitive carryover dependents dirty (fixing missing Rest/carryover dirtying in `apply_matching_presets_for_material`!).
      3. `SwapProjectMachine { target_machine_id, sync_setups, choices, prune_unused, undo_label }` -> `CommandOutcome::ProjectMachineSwapped`:
         - Pre-validates `target_machine_id` (`CommandError::UnknownMachine`) and every replacement tool referenced in `choices` (resolving from `ctx.tool_library` or target machine defaults; `CommandError::ToolNotFound` / `InvalidSwapChoice`) *before* mutating or recording Undo.
         - Atomically remaps primary AND V-Carve `clearing_tool_id` references, calls `apply_machine_defaults`, optionally prunes unused tools (sparing active clearing tools), and marks every affected setup/op + Rest + transitive carryover dependents dirty.
      4. `AddProjectTool { tool, undo_label }` -> `CommandOutcome::ProjectToolAdded`:
         - Validates non-empty unique `tool.id` (`CommandError::EmptyId` / `DuplicateId`), non-blank trimmed `tool.name`, and finite positive cutter geometry (`CommandError::InvalidToolGeometry`).
         - Inserts into `doc.tools` sorted deterministically by `tool.id`, records Undo, and preserves unrelated operations `Clean`.
      5. `UpdateProjectTool { tool_id, tool, undo_label }` -> `CommandOutcome::ProjectToolUpdated`:
         - Pre-validates existence (`CommandError::ToolNotFound`), non-blank name, unique sibling ID if renamed, and finite positive cutter geometry; zero-Undo no-op when unchanged.
         - Updates tool while maintaining deterministic sort order, and marks all ops referencing `tool_id` (primary OR V-Carve `clearing_tool_id`) + downstream Rest + transitive carryover dependents dirty (fixing MCP `tools_manage("edit")` zero-dirtying & V-Carve blind spots!).
      6. `DuplicateProjectTool { tool_id, new_id, new_name }` -> `CommandOutcome::ProjectToolDuplicated`:
         - Allocates collision-free ID when `new_id == None` (or validates uniqueness), defaults name to `"{name} (Copy)"`, inserts sorted under one Undo snapshot, and leaves operations `Clean`.
      7. `RemoveProjectTool { tool_id, force }` -> `CommandOutcome::ProjectToolRemoved`:
         - Checks `doc.tool_usage_map()` across BOTH primary `op.tool_id` and V-Carve `clearing_tool_id`. Rejects with `CommandError::ToolInUse` when referenced and `!force` (fixing MCP `tools_manage("remove")` silently deleting V-Carve clearing tools!).
         - When `force == true`, detaches primary & V-Carve clearing references, removes tool, marks affected ops + downstream Rest + transitive carryover dependents dirty (fixing CLI `tools remove --force`!), and records Undo.
      8. `PruneUnusedProjectTools { undo_label }` -> `CommandOutcome::UnusedProjectToolsPruned`:
         - Consults `doc.tool_usage_map()` (sparing BOTH primary and active V-Carve `clearing_tool_id` tools); zero-Undo no-op when 0 tools are unused; removes idle tools under one Undo snapshot.
      9. `SyncProjectTools { tools, overwrite_existing, prune_unused, undo_label }` -> `CommandOutcome::ProjectToolsSynced`:
         - Unifies single-tool sync (`sync_tool_from_global`), machine-library sync (`"sync_from_machine"`), and Fusion 360 import (`import_fusion_tools`).
         - Pre-validates all incoming tools; inserts new tools and (when `overwrite_existing == true`) overwrites matching embedded tools sorted deterministically; optionally prunes unused tools (sparing active clearing tools); marks ops referencing any updated tool (primary OR V-Carve `clearing_tool_id`) + downstream Rest + transitive carryover dependents dirty (fixing `sync_tool_from_global` V-Carve & Rest/carryover gaps and MCP `"sync_from_machine"` overwrite divergence!).
      10. `UpsertProjectToolPreset { tool_id, preset, undo_label }` -> `CommandOutcome::ProjectToolPresetUpserted`:
          - Pre-validates `tool_id`, non-empty `preset.id`/`name`, and finite positive cutting parameters (`CommandError::InvalidCuttingParams`); zero-Undo no-op when unchanged; upserts preset and marks referencing ops (primary or clearing) + downstream Rest + transitive carryover dependents dirty.
      11. `RemoveProjectToolPreset { tool_id, preset_id }` -> `CommandOutcome::ProjectToolPresetRemoved`:
          - Validates `tool_id` & `preset_id`, removes preset, clears dangling op preset refs, marks affected ops + downstream Rest + transitive carryover dependents dirty, and records Undo.
  - `crates/chip-project/src/commands/sketches.rs` *(NEW, `< 1,100` LOC)* & `crates/chip-project/src/commands/sketches_tests.rs` *(NEW, `< 750` LOC)*:
    - Provide one canonical internal `finalize_sketch_in_project(doc, sketch_idx, custom_fonts)` helper that evaluates parametric expressions, calls `sketch.rebuild_regions(custom_fonts)` (never dropping custom `.ttf`/`.otf` fonts!), and invokes an upgraded `mark_sketch_dependent_ops_dirty_with_carryover` that marks dependent operations, downstream Rest Machining dependents, AND transitive carryover dependent setups dirty.
    - Provide collision-free `next_unique_sketch_id(doc)` and `next_unique_entity_id(sketch)` scans (retiring all `len + 1` collisions after deletions!).
    - Implement all **`13` D6 2D Sketch, Typography, Vector Import, & Sketch Transform handlers**:
      12. `AddSketch { sketch, initial_transform, undo_label }` -> `CommandOutcome::SketchAdded`:
          - Validates trimmed non-blank `sketch.name`, optional target setup anchor bounds, and optional `initial_transform` (finite non-zero scale) *before* mutating; allocates collision-free `sketch.id` when empty or rejects duplicates; applies `initial_transform`, evaluates expressions & rebuilds regions with `ctx.custom_fonts`, and records Undo.
      13. `UpdateSketchMetadata { sketch_idx, name, visible, cut_depth_default, anchor, undo_label }` -> `CommandOutcome::SketchMetadataUpdated`:
          - Validates bounds, non-blank `name`, and finite `cut_depth_default`; zero-Undo no-op when unchanged.
          - Records Undo for ALL changes including visibility toggles (fixing `set_sketch_visibility_headless`!).
          - Pure `name`/`visible` edits leave clean dependent operations `Clean`; `anchor` (3D face rebind!) or `cut_depth_default` edits finalize with `ctx.custom_fonts` and mark dependent ops + Rest + carryover dirty.
      14. `DuplicateSketch { sketch_idx }` -> `CommandOutcome::SketchDuplicated`:
          - Inserts clone at `sketch_idx + 1` with collision-free ID and `"{name} (Copy)"` name, rebuilds regions with `ctx.custom_fonts`, and records Undo.
      15. `RemoveSketch { sketch_idx }` -> `CommandOutcome::SketchRemoved`:
          - Validates bounds, marks dependent ops + Rest + carryover dirty, removes sketch, and records Undo.
      16. `ReorderSketch { from_idx, to_slot }` -> `CommandOutcome::SketchReordered`:
          - Validates bounds; zero-Undo no-op when `to_slot == from_idx || to_slot == from_idx + 1`; moves via `move_sketch_to_slot_in_project` preserving unrelated setups `Clean`.
      17. `AddSketchEntity { sketch_idx, entity, undo_label }` -> `CommandOutcome::SketchEntityAdded`:
          - Accepts explicit `SketchEntity` or preset insertion; allocates collision-free entity ID when empty or rejects duplicate IDs; validates finite geometry; finalizes with `ctx.custom_fonts` (preserving custom `.ttf`/`.otf` lettering regions!), marks dependent ops + Rest + carryover dirty, and records Undo.
      18. `UpdateSketchEntity { sketch_idx, entity_idx, entity, undo_label }` -> `CommandOutcome::SketchEntityUpdated`:
          - Pre-validates bounds, unique sibling ID, and finite geometry; zero-Undo no-op when unchanged; finalizes with `ctx.custom_fonts`, marks dependent ops + Rest + carryover dirty, and records Undo.
      19. `MoveSketchEntity { sketch_idx, entity_idx, dx, dy, undo_label }` -> `CommandOutcome::SketchEntityMoved`:
          - Rejects non-finite `(dx, dy)` before mutating or recording Undo; zero-Undo no-op on `(0.0, 0.0)`; translates entity, **normalizes legacy `Circle::center_xy`** (closing MCP `move_entity` drift!), finalizes with `ctx.custom_fonts`, and marks dependent ops + Rest + carryover dirty.
      20. `DuplicateSketchEntity { sketch_idx, entity_idx }` -> `CommandOutcome::SketchEntityDuplicated`:
          - Inserts clone at `entity_idx + 1` with collision-free ID, finalizes with `ctx.custom_fonts`, marks dependent ops + Rest + carryover dirty, and records Undo.
      21. `RemoveSketchEntity { sketch_idx, entity_idx }` -> `CommandOutcome::SketchEntityRemoved`:
          - Removes entity, finalizes with `ctx.custom_fonts`, marks dependent ops + Rest + carryover dirty, and records Undo.
      22. `ReorderSketchEntity { sketch_idx, from_idx, to_slot }` -> `CommandOutcome::SketchEntityReordered`:
          - Zero-Undo no-op on no-op slot; moves via `move_sketch_entity_to_slot_in_project`, finalizes with `ctx.custom_fonts`, and marks dependent ops + Rest + carryover dirty.
      23. `TransformSketchLayer { sketch_idx, transform, undo_label }` -> `CommandOutcome::SketchLayerTransformed`:
          - Pre-validates finite non-zero scale, finite rotation/translation, and valid fit targets against a cloned sketch candidate *before* mutating or recording Undo; applies atomic 2D transform across all entities, normalizes `Circle::center_xy`, finalizes with `ctx.custom_fonts`, marks dependent ops + Rest + carryover dirty, and records one Undo snapshot.
      24. `RebuildSketches { sketch_idx, undo_label }` -> `CommandOutcome::SketchesRebuilt`:
          - Validates optional `sketch_idx`; re-evaluates expressions and rebuilds regions with `ctx.custom_fonts` for the targeted sketch (or all sketches when `None`), marks dependent ops + Rest + carryover dirty (fixing CLI `sketch rebuild` without `--sketch`!), and records Undo.
  - **Wave 2 Parallelism Rule:** Keep all `12–14` D7/D6 helpers (`apply_matching_presets_for_material`, `sync_tool_from_global`, `remove_tool_if_unused`, `prune_unused_tools`, `apply_machine_tool_swap`, `tool_mut`, `apply_machine_defaults`, `reevaluate_sketches`, and the `6` `mutations.rs` sketch mutators) temporarily `pub` and re-exported in `lib.rs` throughout Wave 1 and Wave 2 so `p57-m2`, `p57-m3`, and `p57-m4` compile independently in parallel; `p57-m5` flips them to `pub(crate)`.
  - **Unit & `serde_json` Round-Trip Coverage (`project_tools_tests.rs` & `sketches_tests.rs`):**
    - `serde_json` round-trip for all `24` new `ProjectCommand` variants (`55 -> 79`).
    - D7: `UpdateProjectProperties` blank-name rejection, 4-axis rotary post preservation + rotary chuck sync on `sync_setups=true`, and `display_units` expression re-evaluation; `ApplyMatchingMaterialPresets` primary + V-Carve clearing + Rest + carryover dirtying; `SwapProjectMachine` primary + clearing remap + optional prune + invalid target/tool zero-Undo rejection + Undo; `AddProjectTool` sorted order & duplicate-ID rejection; `UpdateProjectTool` & `SyncProjectTools` overwrite + V-Carve clearing + Rest/carryover dirtying; `RemoveProjectTool` rejecting active V-Carve clearing tool unless `force=true` + Undo; `PruneUnusedProjectTools` sparing active clearing tool; `UpsertProjectToolPreset` & `RemoveProjectToolPreset` Rest/carryover dirtying.
    - D6: `AddSketch` collision-free ID after deletion + vector `initial_transform` zero-scale rejection; `UpdateSketchMetadata` 3D face rebind dirtying vs. visibility/rename keeping clean ops + Undo; `AddSketchEntity` custom `.ttf` font region rebuild via `QueryContext::custom_fonts` + duplicate entity ID rejection; `MoveSketchEntity` legacy `Circle::center_xy` normalization + non-finite rejection + Rest & carryover dirtying; `TransformSketchLayer` atomic scale/translate + zero-scale zero-Undo rejection; `RebuildSketches(None)` marking dependent ops + Rest + carryover dirty; Undo/Redo restoration.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
wc -l crates/chip-project/src/{document.rs,mutations.rs,lib.rs,session.rs} crates/chip-project/src/commands/*.rs
```
