[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 57 — Command-Based Core Architecture Slice 4: Project Properties, Tools, Presets, Machine Swap, & 2D Sketch Commands (Shipped — v0.57.0, p57-m1–p57-m5)

Delivers **Slice 4 — Project Properties, Tool Library, Material Presets, Machine Swap (`D7`), & 2D Sketches, Typography, Vector Import, & Sketch Transforms (`D6`)** of ChipCutter's piecewise migration to a compile-time-enforced **Command-Based Core Architecture** across the 21-crate workspace with **zero new external Rust crates**, **zero breaking `.chip.toml` schema changes**, and **zero signature changes to `ProjectSession::execute_with_context` / `QueryContext<'_>`** (since `QueryContext<'_>` already carries `primary_cad`, `cad_docs`, `tool_library`, `custom_fonts`, and `project_dir`). Builds directly on `v0.56.0` (`85d623e1`) by expanding `ProjectCommand` by **`+24` serde-serializable variants (`55 -> 79`)** covering **`11` D7 commands** (`commands/project_tools.rs`) and **`13` D6 commands** (`commands/sketches.rs`), routing every GUI, CLI, MCP, and BDD mutation across both domains identically through `ProjectSession::execute_with_context`, fixing every audited cross-surface safety, V-Carve clearing-tool, Rest/carryover invalidation, custom-font, ID-collision, legacy-circle-drift, and Undo defect, retiring **`~87` counted direct mutation sites (`266 -> ~179`, lifting command routing from `80.3%` to `~87.4%`)** **plus `14` hidden CLI `ToolStore::Project` & `let mut doc` sketch sites**, locking **`12–14` newly migrated `pub` helpers** to `pub(crate)` (**`57 -> 69–71` locked helpers — locking 100% of mutators in `crates/chip-project/src/mutations.rs`!**), and reducing GUI `mcp_bridge/dispatch.rs`'s blanket-dirty fallback from **`4 -> 1`** (leaving ONLY `"project_models"` for D8):

1. **`24` Core Project/Tool & 2D Sketch Commands (`p57-m1`):** Adds `crates/chip-project/src/commands/project_tools.rs` (`11` D7 commands: `UpdateProjectProperties`, `ApplyMatchingMaterialPresets`, `SwapProjectMachine`, `AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`, `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`, `RemoveProjectToolPreset`) + `project_tools_tests.rs`, and `crates/chip-project/src/commands/sketches.rs` (`13` D6 commands: `AddSketch`, `UpdateSketchMetadata`, `DuplicateSketch`, `RemoveSketch`, `ReorderSketch`, `AddSketchEntity`, `UpdateSketchEntity`, `MoveSketchEntity`, `DuplicateSketchEntity`, `RemoveSketchEntity`, `ReorderSketchEntity`, `TransformSketchLayer`, `RebuildSketches`) + `sketches_tests.rs` (optionally extracting `commands/dispatch.rs` so `commands/mod.rs` remains `< 1,400` LOC), reusing existing `QueryContext<'_>` (`tool_library`, `custom_fonts`, `primary_cad`, `cad_docs`, `project_dir`) while keeping `ProjectCommand` 100% `Serialize + Deserialize` and keeping the `12–14` migrated helpers temporarily `pub` through Wave 2 for parallel builds.
2. **Parallel 3-Surface Adoption (`p57-m2`, `p57-m3`, `p57-m4`):** Adopts all `24` commands concurrently across three completely disjoint Wave 2 worktrees (`chip-gui`, `chip-cli`, `chip-mcp`), retiring **`63` counted front-end direct sites** (`51` GUI, `6` CLI + `14` hidden CLI `ToolStore`/`let mut doc` sites, `6` MCP) — **completely zeroing `panels/browser/`**, eliminating the hidden `ops.push(op)` encapsulation bypass in `panels/sketch_inspector/mod.rs::create_quick_sketch_op`, keeping `crates/chip-gui/src/app/mod.rs` (`2,176` LOC) net `<= 0` LOC, and proactively splitting `crates/chip-mcp/src/executor/project_cad.rs` (`1,699` LOC) into `project_cad.rs` + `sketches.rs` — while closing every audited D7 and D6 cross-surface bug:
   - **D7 Project Properties, Tool Library, Material Presets, & Machine Swap bugs fixed:** MCP `project_set_properties` skipping `apply_machine_defaults()` (corrupting 4-axis rotary post profiles & skipping rotary chuck sync on `sync_setups=true`) and accepting blank project names; CLI and MCP skipping parametric sketch expression re-evaluation when `display_units` changes; MCP `tools_manage("remove"|"prune_unused")` silently deleting active V-Carve `clearing_tool_id` tools; `sync_tool_from_global` skipping dirtying of V-Carve operations referencing the tool as `clearing_tool_id` and missing Rest/carryover dirtying; missing Rest Machining & transitive carryover invalidation across `apply_matching_presets_for_material`, `apply_machine_tool_swap`, CLI `ToolStore::Project`, CLI `tools remove --force`, and MCP `tools_manage("edit")` (which skipped op dirtying entirely); MCP `tools_manage` skipping duplicate-ID validation, deterministic sorting, and overwrite-sync parity (`"sync_from_machine"`); and GUI `modals.rs:404, 465` mutating `machine_id` via `legacy_doc_mut()` without Undo.
   - **D6 2D Sketches, Typography, Vector Import, & Sketch Transforms bugs fixed:** Triplicated `finalize_sketch_mutation` paths in GUI and MCP calling `rebuild_regions(None)` instead of passing `ctx.custom_fonts` (silently breaking `.ttf`/`.otf` text regions and skipping expression evaluation); missing dependent-operation dirtying on 3D face rebind (`picking.rs:896`), viewport `PlaceText` & `Draw Sketch` (`sketch_authoring.rs:153, 189`), and CLI `sketch rebuild` without `--sketch`; missing cross-setup carryover invalidation inside `mark_sketch_dependent_ops_dirty`; GUI `set_sketch_visibility_headless` bypassing Undo (diverging from Project Browser); `len + 1` sketch and entity ID collisions after deletion across GUI, CLI, and MCP; hidden `ops.push(op)` encapsulation bypass in `sketch_inspector/mod.rs:596-656` (`create_quick_sketch_op`); and legacy `Circle::center_xy` drift on MCP `move_entity`.
3. **Compile-Time Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate (`p57-m5`):** Locks **`12–14` newly migrated D7/D6 `pub` helpers** to `pub(crate)` (**`57 -> 69–71` locked helpers — 100% of mutators in `mutations.rs`!**), updates GUI `mcp_bridge/dispatch.rs` (`is_session_command_tool`: `19 -> 23` command-routed tools; blanket-dirty fallback `4 -> 1`, leaving ONLY `"project_models"`), tightens `command_encapsulation_guard.rs` with zero-slack post-Phase-57 ceilings plus new production front-end bans on `.tools.{push,remove,retain}(`, `.sketches.{push,remove,insert}(`, and `.entities.{push,remove,insert,retain}(` (allowing only pure-2D new-project bootstrap until D8), migrates **`~24` D7/D6 BDD `world_project_mut` sites** (`141 -> ~117`), wires and untags all **`37` incoming `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers (`1,532 -> 1,569` Active scenarios across `159` `.feature` files; `0` edits to all `156` pre-existing `.feature` files) with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p57_negative_tests.rs`), keeps **`18 / 18` `honesty_guards` at `0` allowlists**, synchronizes `specs/{01,04,05,06,08,09,10,11,12,13}`, refreshes progression / Command Burndown / step graph, and passes the streamlined single-pass verification gate.

> [!NOTE]
> **Multi-Phase Staging Note:** Phase 57 delivers **Project Properties, Tools, Material Presets, & Machine Swap (`D7`)** and **2D Sketches, Typography, Vector Import, & Sketch Transforms (`D6`)**, driving Command Architecture Burndown from `266` (`80.3%`) to **`~179` direct sites (`~87.4%` routed)** while retiring `14` hidden CLI mutation sites and locking 100% of `mutations.rs` mutators inside `chip-project`. This leaves a clean two-phase finish to `0`: **CAD Models, Associative Reload, & Persistence (`D8`)** followed by **Runtime Pipeline / Cache Reconciliation, Final Session Lockout (`D9`), & Remaining BDD Read-Only Peeks (`D10`)**, all tracked in [`BACKLOG.md`](../../BACKLOG.md).

---

## Verified Post-`v0.56.0` Live Baseline (`85d623e1`)

| Surface | Crate / Scope | Command/Query Sites | Direct Sites | `%` Cmd-Routed | Exact Direct-Site Breakdown |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **GUI** | `chip-gui` | 189 (`157 cmd + 32 qry`) | **88** | 68.2% | `legacy_doc_mut: 28`, `legacy_doc_and_history_mut: 46`, `&mut ProjectDocument: 11`, `let mut proj: 3` *(incl. 1 substring hit `tool_tab.rs:112`)* |
| **CLI** | `chip-cli` | 58 (`42 cmd + 16 qry`) | **18** | 76.3% | `legacy_doc_mut: 0`, `legacy_doc_and_history_mut: 0`, `&mut ProjectDocument: 1`, `let mut proj: 17` *(+ `14` hidden `ToolStore::Project` / `let mut doc` sites)* |
| **MCP** | `chip-mcp` | 68 (`45 cmd + 23 qry`) | **19** | 78.2% | `legacy_doc_mut: 1`, `legacy_doc_and_history_mut: 0`, `&mut ProjectDocument: 17`, `let mut proj: 1` |
| **BDD** | `chip-bdd` (`steps`+`driver`) | 766 (`232 cmd + 11 qry + 523 driver`) | **141** | 84.5% | `world_project_mut: 87`, `internal_peeks: 54` |
| **Total** | All 4 surfaces | **1,081** | **266** | **80.3%** | **`55`** `ProjectCommand` variants · **`57`** `pub(crate)` locked helpers · **`1`** `NON_LIFECYCLE_ALLOWLIST` (`cli/generate.rs`) · **`19`** cmd / **`4`** fallback MCP tools in `mcp_bridge/dispatch.rs` |

- **`QueryContext<'a>` Readiness:** `crates/chip-project/src/query/mod.rs` already carries `primary_cad: Option<&'a CadDocument>`, `cad_docs: Option<&'a BTreeMap<String, CadDocument>>`, `tool_library: Option<&'a ToolLibrary>`, `custom_fonts: Option<&'a CustomFontMap>`, and `project_dir: Option<&'a Path>` — **zero signature changes** are needed for `ProjectSession::execute_with_context`.

---

## Architecture & Command Boundary

```text
  Desktop GUI (`chip-gui`)             Headless CLI (`chip-cli`)          Automation (`chip-mcp`)
  ────────────────────────             ─────────────────────────          ───────────────────────
  ProjectTab::doc_session              One-shot ProjectSession::new       McpSessionState::session
   ├─ Project Settings / Modals         ├─ `project set-properties|        ├─ `project_set_properties`
   ├─ Machine Switch & Tool Swap        │   swap-machine|apply-presets`    ├─ `project_swap_machine`
   ├─ Tool Library & Presets Panel      ├─ `tools add|edit|remove|         ├─ `tools_manage`
   ├─ Sketch Inspector & Browser        │   prune|sync|preset ...`         ├─ `cad_import_2d` (append)
   ├─ Vector Import Modal & Viewport    ├─ `import-2d` (append)            └─ `sketch_manage`
   └─ Headless API (`setup_sketch`,     └─ `sketch add|edit|move|rm|           (split -> sketches.rs)
       `sketch_transform`, `profiles`)      transform|rebuild|import`
                │                                  │                                │
                └─────────────────┬────────────────┴────────────────────────────────┘
                                  ▼
              ┌────────────────────────────────────────────────────────────────────┐
              │  chip_project::ProjectSession (`crates/chip-project/src/`)         │
              │  ├─ session.rs   (execute_with_context(cmd, &QueryContext<'_>))    │
              │  │               reuses `tool_library`, `custom_fonts`,            │
              │  │               `primary_cad`, `cad_docs`, `project_dir`          │
              │  └─ commands/                                                      │
              │      ├─ mod.rs               (79 ProjectCommand variants)          │
              │      ├─ dispatch.rs          (optional extracted dispatch router)  │
              │      ├─ outcome.rs           (CommandOutcome & CommandError)       │
              │      ├─ project_tools.rs     (11 D7 Project/Tool/Swap commands)    │
              │      ├─ project_tools_tests.rs                                     │
              │      ├─ sketches.rs          (13 D6 Sketch/Vector/Transform cmds)  │
              │      └─ sketches_tests.rs                                          │
              └────────────────────────────────────────────────────────────────────┘
```

---

## Audited `v0.56.0` Divergences & Safety Bugs Eliminated by Phase 57

| Domain | Audited Defect on `v0.56.0` (`85d623e1`) | Affected Surface(s) | Unified Behavior Under `ProjectSession::execute_with_context` |
| :-: | :--- | :--- | :--- |
| **D7** | **MCP `project_set_properties` skips `apply_machine_defaults()` & accepts blank names:** Overwrites 4-axis rotary post profiles and skips rotary chuck sync on `sync_setups=true`, while allowing whitespace-only project names | `chip-mcp` (`project_cad.rs`) | `UpdateProjectProperties` rejects blank names (`CommandError::EmptyName`), invokes `apply_machine_defaults()` when machine changes (preserving 4-axis rotary posts & syncing chuck dims), and marks affected setups + carryover dependents dirty |
| **D7** | **Display-unit changes diverge on sketch expression re-evaluation:** GUI re-evaluates parametric sketch expressions on `display_units` changes; CLI and MCP skip re-evaluation | `chip-cli`, `chip-mcp` | `UpdateProjectProperties` always runs `reevaluate_sketches(ctx.custom_fonts)` whenever `display_units` changes and flags sketch-dependent ops + Rest/carryover dependents dirty |
| **D7** | **V-Carve `clearing_tool_id` blind spots:** MCP `tools_manage("remove" \| "prune_unused")` silently deletes active V-Carve clearing tools; `sync_tool_from_global` skips dirtying V-Carve ops using the tool as `clearing_tool_id` | `chip-project`, `chip-mcp` | `RemoveProjectTool` and `PruneUnusedProjectTools` consult `tool_usage_map()` (including `clearing_tool_id`), protecting active clearing tools unless `force=true` (which detaches & dirties); `UpdateProjectTool` & `SyncProjectTools` dirty primary AND V-Carve clearing ops + Rest/carryover dependents |
| **D7** | **Missing Rest Machining & carryover invalidation on tool/preset/swap edits:** `apply_matching_presets_for_material`, `apply_machine_tool_swap`, CLI `ToolStore::Project`, CLI `tools remove --force`, and MCP `tools_manage("edit")` omit Rest and/or carryover invalidation (MCP `"edit"` omits op dirtying altogether!) | `chip-project`, `chip-cli`, `chip-mcp` | Every D7 tool, preset, material-match, and machine-swap command runs scoped primary + V-Carve clearing + downstream Rest Machining + transitive carryover dirtying |
| **D7** | **MCP `tools_manage` skips duplicate-ID validation, deterministic sorting, & overwrite sync:** Duplicate IDs are silently accepted, `.tools` order drifts, and `"sync_from_machine"` fails to overwrite existing embedded tools (diverging from CLI) | `chip-mcp` (`tools_profiles.rs`) | `AddProjectTool` rejects duplicate IDs (`CommandError::DuplicateId`) and maintains deterministic ID-sorted `doc.tools`; `SyncProjectTools` supports explicit `overwrite_existing` and `prune_unused` consistently across GUI, CLI, and MCP |
| **D7** | **GUI `modals.rs:404, 465` bypass Undo on `machine_id`:** Mutating machine properties via `legacy_doc_mut()` skips `UndoHistory` | `chip-gui` (`app/modals.rs`) | Machine & property edits in `modals.rs` route through `UpdateProjectProperties` / `SwapProjectMachine` with atomic Undo/Redo |
| **D6** | **Triplicated `finalize_sketch_mutation` drops custom `.ttf`/`.otf` fonts:** Multiple GUI and MCP paths call `rebuild_regions(None)` instead of passing `custom_fonts`, silently breaking custom-font lettering regions and skipping expression re-evaluation | `chip-gui`, `chip-mcp` | Every D6 sketch command runs one canonical `finalize_sketch_in_project(doc, sketch_idx, ctx.custom_fonts)` that evaluates expressions, rebuilds regions with `ctx.custom_fonts`, and marks dependent ops + Rest + carryover dirty |
| **D6** | **Missing dirty invalidation on 3D face rebind, viewport `PlaceText`/`Draw Sketch`, & CLI `sketch rebuild`:** `picking.rs:896`, `sketch_authoring.rs:153, 189`, and CLI `sketch rebuild` (without `--sketch`) mutate sketches without flagging dependent operations dirty | `chip-gui`, `chip-cli` | `UpdateSketchMetadata` (on anchor/cut-depth changes), `AddSketchEntity`, and `RebuildSketches` (single or all) always invalidate dependent ops + Rest + carryover |
| **D6** | **Missing cross-setup carryover invalidation in `mark_sketch_dependent_ops_dirty`:** Editing a sketch in Setup 1 leaves Setup 2 carryover operations `Clean` | `chip-project` (`mutations.rs`) | Sketch invalidation marks matching setup ops + downstream Rest Machining ops + transitive carryover dependent setups dirty |
| **D6** | **GUI `set_sketch_visibility_headless` bypasses Undo:** Diverges from Project Browser visibility toggle which records Undo | `chip-gui` (`headless_api/setup_sketch.rs`) | `UpdateSketchMetadata { visible: Some(..), .. }` records Undo everywhere while preserving clean dependent ops when only `name`/`visible` changed |
| **D6** | **`len + 1` sketch & entity ID collisions after deletion:** Removing sketch 1 or entity 1 then adding another collides with existing IDs across GUI, CLI, and MCP | `chip-gui`, `chip-cli`, `chip-mcp` | `AddSketch`, `DuplicateSketch`, `AddSketchEntity`, and `DuplicateSketchEntity` allocate globally collision-free IDs via next-unique scan (or reject duplicate explicit IDs with `CommandError::DuplicateId`) |
| **D6** | **Hidden `ops.push(op)` encapsulation bypass in `sketch_inspector/mod.rs:596-656`:** `create_quick_sketch_op` pushes directly onto `setup.operations` without unique IDs, tool embedding, Undo, or Rest invalidation | `chip-gui` (`panels/sketch_inspector/mod.rs`) | `create_quick_sketch_op` routes cleanly through existing `ProjectCommand::AddOperation` (followed by `SetOperationSelection`), retiring the direct `ops.push(op)` bypass |
| **D6** | **Legacy `Circle::center_xy` drift on MCP `move_entity`:** Translating a circle in MCP leaves legacy `center_xy` out of sync with parametric center expressions | `chip-mcp` (`project_cad.rs`) | `MoveSketchEntity` normalizes legacy `Circle::center_xy` and validates finite `(dx, dy)` deltas before mutating or recording Undo |

---

## Finalized `24` Project/Tool & 2D Sketch `ProjectCommand` Specification (`55 -> 79` Total Variants)

### Domain D7 — Project Properties, Tool Library, Material Presets, & Machine Swap (`11` Commands in `commands/project_tools.rs`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `UpdateProjectProperties` | `name: Option<String>`, `display_units: Option<DisplayUnit>`, `workpiece_material: Option<String>`, `machine_id: Option<String>`, `sync_setups: bool`, `apply_matching_presets: bool`, `undo_label: Option<String>` *(via `execute_with_context`)* | `ProjectPropertiesUpdated { changed, setups_synced, presets_updated, sketches_reevaluated, invalidated_setup_ids, invalidated_op_ids }` | `EmptyName`, `UnknownMachine`, `InvalidProperty` | Rejects blank trimmed `name`; validates target `machine_id` against built-in + user machines; invokes `apply_machine_defaults(&machine, sync_setups)` preserving 4-axis rotary post profiles & syncing chuck dims; when `display_units` changes, runs `reevaluate_sketches(ctx.custom_fonts)` & dirties sketch-driven ops; optionally runs matching material presets; zero-Undo no-op when unchanged |
| 2 | `ApplyMatchingMaterialPresets` | `workpiece_material: Option<String>`, `undo_label: Option<String>` | `MaterialPresetsApplied { material, updated_op_count, invalidated_setup_ids, invalidated_op_ids }` | `EmptyName` | Updates `doc.workpiece_material` if provided, matches best cutting presets across primary AND V-Carve clearing tool references, marks updated ops + downstream Rest Machining + transitive carryover dependents dirty; zero-Undo no-op when unchanged |
| 3 | `SwapProjectMachine` | `target_machine_id: String`, `sync_setups: bool`, `choices: Vec<ToolSwapChoice>`, `prune_unused: bool`, `undo_label: Option<String>` *(via `execute_with_context`)* | `ProjectMachineSwapped { target_machine_id, summary: MachineToolSwapSummary, invalidated_setup_ids, invalidated_op_ids }` | `UnknownMachine`, `ToolNotFound`, `InvalidSwapChoice` | Pre-validates target machine and every replacement tool in `choices` (resolving against `ctx.tool_library` / target machine tools) *before* mutating or recording Undo; atomically remaps primary AND V-Carve `clearing_tool_id` refs, runs `apply_machine_defaults`, optionally prunes unused tools (sparing active clearing tools), and marks affected ops + Rest + transitive carryover dependents dirty |
| 4 | `AddProjectTool` | `tool: Tool`, `undo_label: Option<String>` | `ProjectToolAdded { tool_id, tool_name, tool_count }` | `EmptyId`, `DuplicateId`, `EmptyName`, `InvalidToolGeometry` | Validates non-empty unique `tool.id`, non-blank name, and finite positive cutter geometry (`diameter_mm`, `flute_length_mm`, etc.); inserts into `doc.tools` in deterministic ID-sorted order; records Undo; leaves unrelated operations `Clean` |
| 5 | `UpdateProjectTool` | `tool_id: ToolId`, `tool: Tool`, `undo_label: Option<String>` | `ProjectToolUpdated { tool_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `ToolNotFound`, `EmptyName`, `DuplicateId`, `InvalidToolGeometry` | Pre-validates target exists, finite positive cutter geometry, and unique ID if renamed; zero-Undo no-op when unchanged; maintains deterministic sort order; marks all ops referencing `tool_id` (primary OR V-Carve `clearing_tool_id`) + downstream Rest + transitive carryover dependents dirty |
| 6 | `DuplicateProjectTool` | `tool_id: ToolId`, `new_id: Option<ToolId>`, `new_name: Option<String>` | `ProjectToolDuplicated { source_tool_id, new_tool_id, new_name, tool_count }` | `ToolNotFound`, `DuplicateId`, `EmptyName` | Clones embedded cutter with collision-free ID (or validates explicit `new_id`) and deterministic `"{name} (Copy)"` label; inserts sorted; records Undo; leaves existing operations `Clean` |
| 7 | `RemoveProjectTool` | `tool_id: ToolId`, `force: bool` | `ProjectToolRemoved { tool_id, detached_op_ids, remaining_tools, invalidated_setup_ids, invalidated_op_ids }` | `ToolNotFound`, `ToolInUse` | Consults `tool_usage_map()` across BOTH primary `op.tool_id` AND V-Carve `clearing_tool_id`; rejects with `CommandError::ToolInUse` when referenced and `!force`; when `force == true`, detaches primary/clearing refs, marks affected ops + Rest + transitive carryover dependents dirty, removes tool, and records Undo |
| 8 | `PruneUnusedProjectTools` | `undo_label: Option<String>` | `UnusedProjectToolsPruned { removed_tool_ids, remaining_tools }` | *(none)* | Consults `tool_usage_map()` (sparing BOTH primary and active V-Carve `clearing_tool_id` tools); zero-Undo no-op when 0 tools are unused; removes only unreferenced tools under one Undo snapshot |
| 9 | `SyncProjectTools` | `tools: Vec<Tool>`, `overwrite_existing: bool`, `prune_unused: bool`, `undo_label: Option<String>` *(supports single-tool sync, machine sync, and Fusion 360 import)* | `ProjectToolsSynced { added_ids, updated_ids, pruned_ids, tool_count, invalidated_setup_ids, invalidated_op_ids }` | `EmptyId`, `EmptyName`, `InvalidToolGeometry` | Pre-validates all incoming tools; inserts missing tools and (when `overwrite_existing`) overwrites matching IDs deterministically sorted; optionally prunes unused tools (sparing active clearing tools); marks ops referencing any updated tool (primary OR V-Carve clearing) + downstream Rest + transitive carryover dependents dirty; zero-Undo no-op if nothing changed |
| 10 | `UpsertProjectToolPreset` | `tool_id: ToolId`, `preset: MaterialPreset`, `undo_label: Option<String>` | `ProjectToolPresetUpserted { tool_id, preset_id, created, changed, invalidated_setup_ids, invalidated_op_ids }` | `ToolNotFound`, `EmptyId`, `EmptyName`, `InvalidCuttingParams` | Pre-validates finite positive RPM/feed/stepdown/stepover; upserts preset on `doc.tools` entry; zero-Undo no-op when unchanged; marks ops referencing `(tool_id, preset_id)` (primary or clearing) + downstream Rest + transitive carryover dependents dirty |
| 11 | `RemoveProjectToolPreset` | `tool_id: ToolId`, `preset_id: String` | `ProjectToolPresetRemoved { tool_id, preset_id, invalidated_setup_ids, invalidated_op_ids }` | `ToolNotFound`, `PresetNotFound` | Removes preset from embedded tool, clears any op referencing the removed `preset_id`, marks affected ops + downstream Rest + transitive carryover dependents dirty, and records Undo |

### Domain D6 — 2D Sketches, Typography, Vector Import, & Sketch Transforms (`13` Commands in `commands/sketches.rs`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 12 | `AddSketch` | `sketch: Sketch2D`, `initial_transform: Option<SketchLayerTransform>`, `undo_label: Option<String>` *(covers Setup-XY, Planar-Face, & DXF/SVG vector import via `execute_with_context`)* | `SketchAdded { sketch_idx, sketch_id, name, region_count, entity_count }` | `EmptyName`, `DuplicateId`, `SetupOutOfRange`, `InvalidSketchTransform` | Allocates collision-free `sketch.id` when empty (never `len + 1`!) or rejects duplicates; rejects blank trimmed `name`; validates optional `initial_transform` (finite non-zero scale) and applies atomically; evaluates expressions and rebuilds regions with `ctx.custom_fonts`; records Undo |
| 13 | `UpdateSketchMetadata` | `sketch_idx: usize`, `name: Option<String>`, `visible: Option<bool>`, `cut_depth_default: Option<Option<f64>>`, `anchor: Option<SketchAnchor>`, `undo_label: Option<String>` *(via `execute_with_context`)* | `SketchMetadataUpdated { sketch_idx, sketch_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EmptyName`, `NonFiniteCoordinate` | Rejects blank `name` and non-finite `cut_depth_default`; zero-Undo no-op when unchanged; pure `name`/`visible` edits record Undo (fixing `set_sketch_visibility_headless`!) while keeping clean dependent ops `Clean`; `anchor` (3D face rebind!) or `cut_depth_default` edits rebuild regions with `ctx.custom_fonts` and mark dependent ops + Rest + transitive carryover dirty |
| 14 | `DuplicateSketch` | `sketch_idx: usize` *(via `execute_with_context`)* | `SketchDuplicated { source_idx, new_idx, new_sketch_id, new_name }` | `SketchOutOfRange` | Inserts clone deterministically at `sketch_idx + 1` with collision-free ID and `"{name} (Copy)"` name, rebuilds regions with `ctx.custom_fonts`, and records Undo |
| 15 | `RemoveSketch` | `sketch_idx: usize` | `SketchRemoved { removed_sketch_id, removed_name, remaining_sketches, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange` | Removes sketch, marks all ops referencing `removed_sketch_id` + downstream Rest + transitive carryover dependents dirty, and records Undo |
| 16 | `ReorderSketch` | `from_idx: usize`, `to_slot: usize` | `SketchReordered { from_idx, to_idx, changed }` | `SketchOutOfRange`, `SlotOutOfRange` | Zero-Undo no-op when `to_slot == from_idx \|\| to_slot == from_idx + 1`; otherwise moves via `move_sketch_to_slot_in_project` leaving unrelated setups `Clean` |
| 17 | `AddSketchEntity` | `sketch_idx: usize`, `entity: SketchEntityInsert`, `undo_label: Option<String>` *(explicit `SketchEntity` or preset; via `execute_with_context`)* | `SketchEntityAdded { sketch_idx, sketch_id, entity_idx, entity_id, region_count, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `DuplicateId`, `NonFiniteCoordinate`, `InvalidSketchEntity` | Allocates collision-free `entity.id` when empty (never `len + 1`!) or rejects duplicates; validates finite geometry; evaluates expressions & rebuilds regions with `ctx.custom_fonts` (preserving `.ttf`/`.otf` text!); marks dependent ops + Rest + transitive carryover dirty; records Undo |
| 18 | `UpdateSketchEntity` | `sketch_idx: usize`, `entity_idx: usize`, `entity: SketchEntity`, `undo_label: Option<String>` *(via `execute_with_context`)* | `SketchEntityUpdated { sketch_idx, sketch_id, entity_idx, entity_id, changed, region_count, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EntityOutOfRange`, `DuplicateId`, `NonFiniteCoordinate`, `InvalidSketchEntity` | Pre-validates bounds, unique sibling ID, and finite geometry; zero-Undo no-op when unchanged; rebuilds regions with `ctx.custom_fonts`, marks dependent ops + Rest + transitive carryover dirty, and records Undo |
| 19 | `MoveSketchEntity` | `sketch_idx: usize`, `entity_idx: usize`, `dx: f64`, `dy: f64`, `undo_label: Option<String>` *(via `execute_with_context`)* | `SketchEntityMoved { sketch_idx, sketch_id, entity_idx, entity_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EntityOutOfRange`, `NonFiniteCoordinate` | Rejects non-finite `(dx, dy)` before mutating or recording Undo; zero-Undo no-op when `(dx, dy) == (0.0, 0.0)`; translates entity and **normalizes legacy `Circle::center_xy`** (fixing MCP `move_entity` drift!), rebuilds regions with `ctx.custom_fonts`, and marks dependent ops + Rest + transitive carryover dirty |
| 20 | `DuplicateSketchEntity` | `sketch_idx: usize`, `entity_idx: usize` *(via `execute_with_context`)* | `SketchEntityDuplicated { sketch_idx, sketch_id, source_idx, new_idx, new_entity_id, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EntityOutOfRange` | Inserts clone at `entity_idx + 1` with collision-free ID, rebuilds regions with `ctx.custom_fonts`, marks dependent ops + Rest + transitive carryover dirty, and records Undo |
| 21 | `RemoveSketchEntity` | `sketch_idx: usize`, `entity_idx: usize` *(via `execute_with_context`)* | `SketchEntityRemoved { sketch_idx, sketch_id, removed_entity_id, remaining_entities, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EntityOutOfRange` | Removes entity, rebuilds regions with `ctx.custom_fonts`, marks dependent ops + Rest + transitive carryover dirty, and records Undo |
| 22 | `ReorderSketchEntity` | `sketch_idx: usize`, `from_idx: usize`, `to_slot: usize` *(via `execute_with_context`)* | `SketchEntityReordered { sketch_idx, sketch_id, from_idx, to_idx, changed, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `EntityOutOfRange`, `SlotOutOfRange` | Zero-Undo no-op when `to_slot == from_idx \|\| to_slot == from_idx + 1`; moves via `move_sketch_entity_to_slot_in_project`, rebuilds regions with `ctx.custom_fonts`, and marks dependent ops + Rest + carryover dirty |
| 23 | `TransformSketchLayer` | `sketch_idx: usize`, `transform: SketchLayerTransform`, `undo_label: Option<String>` *(via `execute_with_context`)* | `SketchLayerTransformed { sketch_idx, sketch_id, entity_count, region_count, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange`, `InvalidSketchTransform`, `NonFiniteCoordinate` | Pre-validates finite non-zero scale, finite rotation/translation, and non-degenerate fit bounds against a cloned candidate *before* mutating or recording Undo; transforms all entities atomically, normalizes `Circle::center_xy`, rebuilds regions with `ctx.custom_fonts`, marks dependent ops + Rest + transitive carryover dirty, and records one Undo snapshot |
| 24 | `RebuildSketches` | `sketch_idx: Option<usize>`, `undo_label: Option<String>` *(single or all sketches via `execute_with_context`)* | `SketchesRebuilt { rebuilt_sketch_ids, invalidated_setup_ids, invalidated_op_ids }` | `SketchOutOfRange` | Re-evaluates parametric expressions and rebuilds regions with `ctx.custom_fonts` for the targeted sketch (or all sketches when `None`), marks all dependent ops + Rest + transitive carryover dirty (fixing CLI `sketch rebuild` without `--sketch`!), and records Undo when geometry/regions change |

---

## Verified LOC Headroom Guardrails (`HEAD = 85d623e1` / `v0.56.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC):

| File | Verified LOC (`85d623e1`) | Headroom to `2,500` | Phase 57 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/app/mod.rs` | `2,176` | `324` | **NET `<= 0` LOC (`p57-m2`):** Replace D7 (`1`) + D6 (`1`) direct sites cleanly without growing file |
| `crates/chip-gui/src/app/pane_behavior.rs` | `1,940` | `560` | Safe headroom; route D7 (`2`) + D6 (`1`) sites through `ProjectSession::execute_with_context` (`p57-m2`) |
| `crates/chip-project/src/document.rs` | `1,861` | `639` | Safe headroom; flip D7/D6 mutators to `pub(crate)` in `p57-m5` |
| `crates/chip-mcp/src/executor/project_cad.rs` | `1,699` | `801` | **PROACTIVE SPLIT (`p57-m4`):** Extract `tool_cad_import_2d` (append) and `tool_sketch_manage` into new `crates/chip-mcp/src/executor/sketches.rs` (`< 900` LOC) so `project_cad.rs` shrinks below `1,000` LOC |
| `crates/chip-gui/src/panels/vector_import_modal.rs` | `1,583` | `917` | Safe headroom; route `3` D6 import/transform direct sites onto `AddSketch` / `TransformSketchLayer` (`p57-m2`) |
| `crates/chip-mcp/src/executor/tools_profiles.rs` | `1,517` | `983` | **SHRINKS (`p57-m4`):** Route `tool_tools_manage` onto D7 `ProjectCommand`s, retiring manual sort/usage/sync boilerplate |
| `crates/chip-gui/src/app/viewport_controller/picking.rs` | `1,485` | `1,015` | Safe headroom; route 3D face rebind (`L896`) & sketch picks onto `UpdateSketchMetadata` / `AddSketchEntity` (`p57-m2`) |
| `crates/chip-gui/src/panels/tool_library/mod.rs` | `1,320` | `1,180` | Safe headroom; route `2` D7 project tool CRUD/preset sites onto D7 `ProjectCommand`s (`p57-m2`) |
| `crates/chip-mcp/src/executor/mod.rs` | `1,198` | `1,302` | Safe headroom; dispatch `project_set_properties`, `project_swap_machine`, `tools_manage`, `cad_import_2d` (append), and `sketch_manage` directly against `&mut ProjectSession` + `QueryContext` (`p57-m4`) |
| `crates/chip-project/src/commands/mod.rs` | `1,188` | `1,312` | **OPTIONAL EXTRACT (`p57-m1`):** Extract `commands/dispatch.rs` so `commands/mod.rs` stays `< 1,400` LOC after adding `24` D7/D6 variants (`55 -> 79`) |
| `crates/chip-gui/src/panels/browser/{mod.rs,actions.rs,drag_reorder.rs}` | `1,147` / `373` / `216` | `1,353+` | **ALL 3 ZEROED (`p57-m2`):** Route remaining D7 (`browser/mod.rs:580`) and D6 sketch/entity CRUD, visibility, & drag-reorder sites onto `ProjectSession::execute_with_context` |
| `crates/chip-gui/src/panels/sketch_inspector/mod.rs` | `1,135` | `1,365` | **ZEROED (`p57-m2`):** Route sketch/entity edits onto D6 commands AND route `create_quick_sketch_op` (`L596-656`) onto `AddOperation` + `SetOperationSelection` (closing the hidden `ops.push(op)` bypass!) |
| `crates/chip-gui/src/app/headless_api/{ui_drive,pipeline,io,setup_sketch,profiles_tools,sketch_transform}.rs` | `1,111` / `1,065` / `1,063` / `813` / `566` / `157` | `1,389+` | Safe headroom; migrate `1` D7 + `13` D6 headless sites (fixing `set_sketch_visibility_headless` Undo & `custom_fonts` rebuilds!) (`p57-m2`) |
| `crates/chip-cli/src/commands/project.rs` | `1,073` | `1,427` | Safe headroom; route `2` D7 sites (`set-properties`, `swap-machine`, `apply-presets`) onto D7 commands (`p57-m3`) |
| `crates/chip-gui/src/app/modals.rs` | `993` | `1,507` | Safe headroom; route `10` D7 + `1` D6 modal commit sites onto D7/D6 commands (fixing `machine_id` Undo bypass at `L404, 465`!) (`p57-m2`) |
| `crates/chip-project/src/mutations.rs` | `826` | `1,674` | **100% OF MUTATORS LOCKED (`p57-m5`):** Relocate/lock all `6` remaining sketch mutators to `pub(crate)` (only read-only helpers remain `pub`!) |
| `crates/chip-gui/src/app/loader/{cad_apply.rs,sample_loaders.rs}` | `754` / `283` | `1,746+` | Safe headroom; route `2` D7 machine/preset post-load sites onto `UpdateProjectProperties` / `ApplyMatchingMaterialPresets` (`p57-m2`) |
| `crates/chip-project/src/commands/outcome.rs` | `676` | `1,824` | Safe headroom; add `24` D7/D6 `CommandOutcome` variants + structured `CommandError` variants (`~1,050` LOC) (`p57-m1`) |
| `crates/chip-cli/src/commands/sketch/{mod,author,import}.rs` | `150` / `663` / `524` | `1,837+` | **ZEROED (`p57-m3`):** Migrate `1` counted + `8` hidden `let mut doc` sketch subcommand sites onto D6 commands (fixing `sketch rebuild` dirtying & unique IDs!) |
| `crates/chip-cli/src/commands/tools/{crud,catalog,presets}.rs` | `538` / `294` / `376` | `1,962+` | **ZEROED (`p57-m3`):** Migrate `2` counted + `6` hidden `ToolStore::Project` sites onto D7 commands (fixing `remove --force` Rest/carryover dirtying!) |
| `crates/chip-project/tests/command_encapsulation_guard.rs` | `567` | `1,933` | Safe headroom; expand `LOCKED_COMMAND_HELPERS` (`57 -> 69–71`), ban `.tools.*`/`.sketches.*`/`.entities.*`, tighten zero-slack ceilings (`p57-m5`) |
| `crates/chip-gui/src/app/commands.rs` | `530` | `1,970` | Safe headroom; route `2` D7 + `1` D6 command palette actions onto D7/D6 commands (`p57-m2`) |
| `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` | `523` | `1,977` | Safe headroom; extend `is_session_command_tool` (`19 -> 23`, plus `cad_import_2d` append guard) & trim fallback `4 -> 1` (`"project_models"` only) (`p57-m5`) |
| `crates/chip-gui/src/app/viewport_controller/sketch_authoring.rs` | `354` | `2,146` | **ZEROED (`p57-m2`):** Route `PlaceText` & `Draw Sketch` onto `AddSketchEntity` / `AddSketch` (fixing missing dirtying & `custom_fonts`!) |
| `crates/chip-cli/src/commands/import_2d.rs` | `124` | `2,376` | Safe headroom; route append-mode `import-2d` onto `AddSketch` with unique IDs (`p57-m3`) |

---

## Verified `pub(crate)` Encapsulation Lock List (`12–14` Newly Locked Helpers in `p57-m5`, `57 -> 69–71` Total)

Grep verification across all 21 workspace crates confirmed exact definitions and external callers for every D7 and D6 mutator:

| Domain | Helper(s) | Location | Count | Locked to `pub(crate)` in `p57-m5`? |
| :-: | :--- | :--- | ---: | :--- |
| **D7** | `apply_matching_presets_for_material`, `sync_tool_from_global`, `remove_tool_if_unused`, `prune_unused_tools`, `apply_machine_tool_swap` | `crates/chip-project/src/document.rs` | `5` | **YES (#1–#5)** — tracked in `LOCKED_COMMAND_HELPERS` |
| **D7** | `ProjectDocument::tool_mut` | `crates/chip-project/src/document.rs` | `1` | **YES (#6)** — compile-time `pub(crate)` lock *(note: distinct from `chip_tools::ToolLibrary::tool_mut` used for user global libraries, so `command_encapsulation_guard.rs` avoids false-positive bare `"tool_mut"` substring matches on `global_lib.tool_mut(...)`)* |
| **D7** | `apply_machine_defaults` *(optional)* | `crates/chip-project/src/document.rs` | `0–1` | **YES (#7 if new-project bootstrap callers in `tabs.rs` & `generate_sample.rs` route via `UpdateProjectProperties`, else deferred cleanly to D8)** |
| **D6** | `mark_sketch_dependent_ops_dirty`, `move_sketch_to_slot_in_project`, `move_sketch_entity_to_slot_in_project`, `duplicate_sketch_in_project`, `add_sketch_entity_preset_in_project`, `duplicate_sketch_entity_in_sketch` | `crates/chip-project/src/mutations.rs` *(re-exports removed from `lib.rs`)* | `6` | **YES (#8–#13 — locks 100% of mutators in `mutations.rs`!)** |
| **D6** | `ProjectDocument::reevaluate_sketches` | `crates/chip-project/src/document.rs` | `1` | **YES (#14)** — tracked in `LOCKED_COMMAND_HELPERS` |
| **Total** | **Phase 57 Newly Locked Helpers (`57 -> 69–71` cumulative)** | `crates/chip-project/src/` | **`12–14`** | Verified at `0` external references outside `chip-project` |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.56.0 / 85d623e1 — Phase 57 planning baseline + 3 new @ignore .feature files [37 scenarios])
 │
 ├── Wave 1 (24 Core D7 + D6 Commands — 1 Worktree):
 │    └── p57-m1 (crates/chip-project/src/{commands/{mod,dispatch,outcome,project_tools,
 │                project_tools_tests,sketches,sketches_tests}.rs,document.rs,mutations.rs,lib.rs};
 │                reuses existing QueryContext<'_>; adds 11 D7 + 13 D6 commands [55 -> 79];
 │                keeps all 12–14 migrated helpers temporarily `pub` through Wave 2)
 │
 ├── Wave 2 (3 Completely Disjoint Parallel Worktrees after p57-m1 lands):
 │    ├── p57-m2 (crates/chip-gui/ ONLY — migrate 21 D7 + 30 D6 sites [88 -> 37, 87.0%];
 │    │           ZERO panels/browser/* & sketch_inspector/mod.rs; fix create_quick_sketch_op
 │    │           ops.push bypass, set_sketch_visibility_headless Undo, modals.rs machine_id
 │    │           Undo, picking.rs & sketch_authoring.rs dirtying, custom_fonts rebuilds;
 │    │           keep app/mod.rs net <= 0 LOC; leave mcp_bridge/dispatch.rs untouched for p57-m5;
 │    │           add dedicated sibling GUI command unit tests!)
 │    ├── p57-m3 (crates/chip-cli/ + CLI Reference & skills/chipcutter-cli/ ONLY —
 │    │           migrate 4 D7 + 2 D6 counted sites + 6 hidden ToolStore::Project + 8 hidden
 │    │           let mut doc sketch sites [18 -> 12 counted, legacy_doc_mut == 0];
 │    │           fix display_units sketch expression re-eval, tools remove --force Rest/carryover
 │    │           dirtying, sketch rebuild dirtying, and import-2d unique IDs!)
 │    └── p57-m4 (crates/chip-mcp/ ONLY — proactively split project_cad.rs [1,699 LOC] ->
 │                project_cad.rs + sketches.rs; migrate project_set_properties, project_swap_machine,
 │                tools_manage, cad_import_2d [append], and sketch_manage [19 -> 13,
 │                legacy_doc_mut == 1, exact 56 core / 65 GUI tools]; close EVERY audited D7 & D6
 │                MCP bug!)
 │
 └── Wave 3 (Encapsulation Lock, Ratchet Tightening, BDD Migration, 4-Driver Parity, & Gate — 1 Worktree):
      └── p57-m5 (lock 12–14 D7/D6 helpers pub(crate) [57 -> 69–71, 100% of mutations.rs mutators!];
                  update chip-project/tests/* & any remaining internal callers; update gui
                  mcp_bridge/dispatch.rs [19 -> 23 cmd tools, 4 -> 1 fallback leaving ONLY
                  "project_models"]; tighten command_encapsulation_guard.rs zero-slack ceilings +
                  ban .tools.{push,remove,retain}(, .sketches.{push,remove,insert}(, and
                  .entities.{push,remove,insert,retain}( [allowing only pure-2D new-project
                  bootstrap until D8]; migrate ~24 D7/D6 BDD sites [141 -> ~117]; wire & untag
                  all 37 incoming @ignore scenarios across 3 new .feature files on all 4 drivers;
                  add p57_negative_tests.rs; keep 18/18 honesty_guards at 0 allowlists;
                  sync specs/{01,04,05,06,08,09,10,11,12,13}; refresh progression + Command Burndown
                  + step graph; streamlined single-pass verification gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files (Strictly Disjoint Per Wave) |
| :--- | :---: | :--- | :--- |
| `p57-m1` | 1 | `phase-57-m1` / `../ChipCutter-wt-p57-m1` | `crates/chip-project/src/{document.rs,mutations.rs,lib.rs}`, `crates/chip-project/src/commands/{mod.rs,dispatch.rs,outcome.rs,project_tools.rs,project_tools_tests.rs,sketches.rs,sketches_tests.rs}` |
| `p57-m2` | 2 | `phase-57-m2` / `../ChipCutter-wt-p57-m2` | `crates/chip-gui/` ONLY (`app/{mod.rs,commands.rs,modals.rs,pane_behavior.rs}`, `app/loader/{cad_apply.rs,sample_loaders.rs}`, `app/headless_api/{profiles_tools.rs,io.rs,pipeline.rs,setup_sketch.rs,sketch_transform.rs,ui_drive.rs}`, `app/viewport_controller/{picking.rs,sketch_authoring.rs}`, `panels/browser/{mod.rs,actions.rs,drag_reorder.rs}`, `panels/tool_library/mod.rs`, `panels/sketch_inspector/mod.rs`, `panels/vector_import_modal.rs`, plus dedicated sibling GUI command test modules) — *excludes `app/mcp_bridge/dispatch.rs`* |
| `p57-m3` | 2 | `phase-57-m3` / `../ChipCutter-wt-p57-m3` | `crates/chip-cli/` (`commands/{project.rs,import_2d.rs}`, `commands/tools/{crud.rs,catalog.rs,presets.rs}`, `commands/sketch/{mod.rs,author.rs,import.rs}`, `tests/`) + CLI Reference (`docs/cli-reference.md`, web docgen) & `skills/chipcutter-cli/` ONLY |
| `p57-m4` | 2 | `phase-57-m4` / `../ChipCutter-wt-p57-m4` | `crates/chip-mcp/` ONLY (`executor/{mod.rs,project_cad.rs,sketches.rs,tools_profiles.rs}`, `catalog/` for additive schema clarity keeping exact `56` core / `65` GUI tools) |
| `p57-m5` | 3 | `phase-57-m5` / `../ChipCutter-wt-p57-m5` | `crates/chip-project/src/{lib.rs,document.rs,mutations.rs}`, `crates/chip-project/tests/{command_encapsulation_guard.rs,project_integration.rs}`, `crates/chip-gui/src/app/mcp_bridge/dispatch.rs`, `behavior/project/project_properties_and_machine_swap_command_parity.feature`, `behavior/cam/project_tool_library_command_parity.feature`, `behavior/sketches/sketch_authoring_and_transform_command_parity.feature`, `crates/chip-bdd/` (`driver/`, `steps/`, `p57_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{01,04,05,06,08,09,10,11,12,13}` |

---

## Baseline (`v0.56.0`) vs. Phase 57 Targets (Tier 2: D7 + D6)

| Metric | Verified `v0.56.0` Baseline (`85d623e1`) | Phase 57 Target (`p57-m5`) |
| :--- | :--- | :--- |
| Typed `ProjectCommand` catalog (`chip-project`) | `55` commands (`execute_with_context`) | **`79` commands** (`+24`: `11` D7 + `13` D6; zero `QueryContext` signature changes; 100% serde) |
| `pub(crate)`-locked mutation helpers | `57` locked helpers | **`69–71` locked helpers** (`+12–14`: **100% of `mutations.rs` mutators locked!**) |
| Production direct-write bans (`command_encapsulation_guard.rs`) | `14` collection patterns + `.suppressed =` (`1` allowlist entry) | **`+10` new bans:** `.tools.{push,remove,retain}(`, `.sketches.{push,remove,insert}(`, `.entities.{push,remove,insert,retain}(` *(allowing only pure-2D new-project bootstrap until D8)* |
| GUI `mcp_bridge/dispatch.rs` command-routed tools | `19` cmd / `4` blanket-dirty fallback | **`23` cmd / `1` fallback** (leaving ONLY `"project_models"`!) |
| GUI direct sites (`chip-gui`) | `88` (`68.2%`) | **`37`** (`-51`, **`87.0%`**; `panels/browser/*` & `sketch_inspector/mod.rs` zeroed; `app/mod.rs` net `<= 0` LOC) |
| CLI direct sites (`chip-cli`) | `18` (`76.3%`) + `14` hidden `ToolStore`/`let mut doc` | **`12`** (`-6` counted + **`-14` hidden eliminated**, **`87.8%`**, `legacy_doc_mut == 0`) |
| MCP direct sites (`chip-mcp`) | `19` (`78.2%`) | **`13`** (`-6`, **`88.3%`**, `legacy_doc_mut == 1`, exact `56` core / `65` GUI tools) |
| BDD direct sites (`chip-bdd`) | `141` (`87 world_project_mut` + `54 internal_peeks`) | **`~117`** (`-24` D7/D6 `world_project_mut` sites migrated) |
| **Total Command Architecture Burndown** | **`266` direct / `1,081` cmd (`80.3%` routed)** | **`~179` direct / `~1,240+` cmd (`~87.4%` routed; `-87` counted + `-14` hidden)** |
| Active BDD scenarios (`behavior/`) | `1,532` Active across `156` `.feature` files (`0` `@ignore`) | **`1,569` Active across `159` `.feature` files** (`+37` incoming parity scenarios across `3` new files; `0` edits to all `156` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `18 / 18` passing (`0` allowlists) | **`18 / 18` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** (`project_cad.rs` split -> `project_cad.rs` + `sketches.rs`; `app/mod.rs` net `<= 0`) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`37` Expanded Scenarios Across `3` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 57 planning baseline, strictly follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using pure CNC Machinist vocabulary (zero internal Rust, crate, struct, or flag jargon), monotonic `Given* -> When+ -> Then+` flow, single-target `When`, atomic current-state `Then` (zero `"while"` clauses), independent distinct randomized variables where ranges overlap, separated positive/negative and standalone Undo scenarios, and pass **`18 / 18` `honesty_guards`** at **`0` allowlists** and **`4 / 4` behavior meta audits** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/project/project_properties_and_machine_swap_command_parity.feature`](../../behavior/project/project_properties_and_machine_swap_command_parity.feature) | CNC Machinist | 7 | `11` | `p57-m1`–`p57-m4`, wired & untagged in `p57-m5` |
| [`behavior/cam/project_tool_library_command_parity.feature`](../../behavior/cam/project_tool_library_command_parity.feature) | CNC Machinist | 8 | `12` | `p57-m1`–`p57-m4`, wired & untagged in `p57-m5` |
| [`behavior/sketches/sketch_authoring_and_transform_command_parity.feature`](../../behavior/sketches/sketch_authoring_and_transform_command_parity.feature) | CNC Machinist | 10 | `14` | `p57-m1`–`p57-m4`, wired & untagged in `p57-m5` |
| **Total** | | **25** | **`37`** | All untagged to `0` `@ignore` in `p57-m5` |

---

## Milestones

### Milestone p57-m1 — 24 Core Project/Tool & 2D Sketch Commands ([`001-project-tools-and-sketch-commands-core.md`](001-project-tools-and-sketch-commands-core.md))
- Implement `crates/chip-project/src/commands/project_tools.rs` (`11` D7 commands) + `project_tools_tests.rs` and `crates/chip-project/src/commands/sketches.rs` (`13` D6 commands) + `sketches_tests.rs` (optionally extracting `commands/dispatch.rs` so `commands/mod.rs` stays `< 1,400` LOC), expanding `ProjectCommand` from `55 -> 79` serde-serializable variants on top of the unchanged `execute_with_context(&mut self, cmd, ctx: &QueryContext<'_>)` boundary while keeping all `12–14` migrated helpers temporarily `pub` through Wave 2.

### Milestone p57-m2 — Desktop GUI Project Properties, Tool Library, & 2D Sketch Command Adoption ([`002-gui-project-tools-and-sketch-adoption.md`](002-gui-project-tools-and-sketch-adoption.md))
- Migrate all **`51` GUI D7 + D6 direct mutation sites** (`21` D7 + `30` D6, burning `chip-gui` direct sites from `88 -> 37` / `87.0%`), **zeroing `panels/browser/` completely** and `panels/sketch_inspector/mod.rs`, closing the hidden `ops.push(op)` bypass in `create_quick_sketch_op`, fixing `set_sketch_visibility_headless` Undo, `modals.rs` `machine_id` Undo, `picking.rs` & `sketch_authoring.rs` missing dirtying, and custom-font region rebuilds, keeping `app/mod.rs` (`2,176` LOC) net `<= 0` LOC and leaving `mcp_bridge/dispatch.rs` untouched for `p57-m5`.

### Milestone p57-m3 — CLI Project Properties, Tool Library, & 2D Sketch Command Adoption ([`003-cli-project-tools-and-sketch-adoption.md`](003-cli-project-tools-and-sketch-adoption.md))
- Migrate all **`6` counted CLI direct sites** (`4` D7 + `2` D6, burning `chip-cli` `18 -> 12` with `legacy_doc_mut == 0`) **plus all `14` hidden CLI mutation sites** (`6` `ToolStore::Project` + `8` `let mut doc` sketch subcommands), fixing `display_units` parametric sketch expression re-evaluation, `tools remove --force` Rest/carryover dirtying, `sketch rebuild` dirtying without `--sketch`, and `import-2d` collision-free IDs while keeping `cli_docs_parity` & `cli_skill_parity` green.

### Milestone p57-m4 — MCP Project Properties, Tool Library, & 2D Sketch Command Adoption ([`004-mcp-project-tools-and-sketch-adoption.md`](004-mcp-project-tools-and-sketch-adoption.md))
- Proactively split `crates/chip-mcp/src/executor/project_cad.rs` (`1,699` LOC) into `project_cad.rs` + `sketches.rs`, and migrate all **`6` MCP D7 + D6 direct sites** (`project_set_properties`, `project_swap_machine`, `tools_manage`, `cad_import_2d` [append], and `sketch_manage`, burning `chip-mcp` `19 -> 13` with `legacy_doc_mut == 1` and exact `56` core / `65` GUI tools), closing every audited D7 and D6 MCP bug.

### Milestone p57-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate ([`005-encapsulation-lock-bdd-parity-and-gate.md`](005-encapsulation-lock-bdd-parity-and-gate.md))
- Lock **`12–14` newly migrated D7/D6 `pub` helpers** to `pub(crate)` (`57 -> 69–71`, **100% of `mutations.rs` mutators locked!**), update GUI `mcp_bridge/dispatch.rs` (`19 -> 23` command tools, `4 -> 1` fallback leaving ONLY `"project_models"`), tighten `command_encapsulation_guard.rs` zero-slack ceilings plus bans on `.tools.{push,remove,retain}(`, `.sketches.{push,remove,insert}(`, and `.entities.{push,remove,insert,retain}(`, migrate `~24` D7/D6 BDD sites (`266 -> ~179` direct / `~87.4%` routed), wire & untag all **`37` incoming `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers with `crates/chip-bdd/src/p57_negative_tests.rs`, synchronize `specs/{01,04,05,06,08,09,10,11,12,13}`, refresh progression / Command Burndown / step graph, and pass the streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] `ProjectSession::execute_with_context(&mut self, cmd, ctx)` serves all `79` serde-serializable `ProjectCommand` variants (`55` existing + `11` D7 Project/Tool/Preset/Swap + `13` D6 Sketch/Typography/Vector/Transform) with zero `QueryContext` signature changes, pre-mutation validation, rotary post preservation on `sync_setups=true`, `display_units` expression re-evaluation, V-Carve `clearing_tool_id` protection & dirtying, `AUTO_MATERIAL_PRESET_ID` invalidation on material switches, custom `.ttf`/`.otf` font region rebuilds, collision-free sketch/entity IDs, legacy `Circle::center_xy` normalization, Rest Machining + transitive carryover invalidation, and atomic Undo/Redo (`p57-m1`, `p57-m5`).
- [x] All `65` front-end D7 + D6 direct sites (`53` GUI, `6` CLI, `6` MCP) plus all `14` hidden CLI `ToolStore::Project` & `let mut doc` sketch sites execute exclusively through `ProjectSession::execute_with_context`, zeroing GUI `panels/browser/*` & `panels/sketch_inspector/mod.rs` (closing the `create_quick_sketch_op` `ops.push(op)` bypass), keeping `app/mod.rs` net `<= 0` LOC, splitting MCP `project_cad.rs` -> `project_cad.rs` + `sketches.rs` (exact `56` core / `65` GUI tools), and fixing every audited D7/D6 cross-surface defect (`p57-m2`, `p57-m3`, `p57-m4`).
- [x] All `13` migrated D7/D6 `pub` helpers (including 100% of `mutations.rs` mutators) are locked to `pub(crate)` (`70` locked helpers total: `69` in `LOCKED_COMMAND_HELPERS` at `0` external references + compile-time locked `ProjectDocument::tool_mut`), GUI `mcp_bridge/dispatch.rs` routes `23` command tools plus append-mode `cad_import_2d` cleanly (`1` tool `"project_models"` remaining in fallback), `command_encapsulation_guard.rs` enforces tightened zero-slack ceilings (`chip-gui 21/10/3/1 = 35`, `chip-cli 0/0/0/12 = 12`, `chip-mcp 1/0/11/1 = 13`) plus bans on project `.tools.{push,remove,retain}(`, `.sketches.{push,remove,insert}(`, and `.entities.{push,remove,insert,retain}(`, and `32` D7/D6 BDD `world_project_mut` sites are retired (**`266 -> 169` direct sites / `1,300` cmd = `88.5%` command-routed**, beating target) (`p57-m5`).
- [x] All `37` incoming Phase 57 `@ignore` scenarios across `project_properties_and_machine_swap_command_parity.feature` (`11`), `project_tool_library_command_parity.feature` (`12`), and `sketch_authoring_and_transform_command_parity.feature` (`14`) are wired and untagged across all 4 drivers (`1,569` Active scenarios across `159` `.feature` files; `4,553/4,553` per seed = `13,659/13,659` across 3 seeds; `0` edits to all `156` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by `3/3` deterministic negative-assertion verifier suites in `crates/chip-bdd/src/p57_negative_tests.rs` and `18 / 18` `honesty_guards` at `0` allowlists (`p57-m5`).
- [x] Streamlined single-pass verification gate passes cleanly (`cargo fmt`, dual `cargo clippy`, default `cargo deny` clean [flatpak-portal reports external upstream `RUSTSEC-2026-0724` on `zbus 5.19.0` with `0` changes to `Cargo.toml`/`Cargo.lock`], `4/4` `command_encapsulation_guard`, deduplicated workspace tests, `414/414` `chip-bdd --lib` + `18/18` `honesty_guards` + `4/4` meta-audits, single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.00%` L / `60.39%` B; `All 20: 80.06%` L / `60.26%` B; `26` history entries], parallel `bdd-report --driver all --seed-offset 1 --seeds 2` [`4,553/4,553` × 2], progression & step-graph `--check`, `104/104` Python unit tests), with `0` production `.rs` files `> 2,500` LOC, `0` new external crates, and synchronized `specs/{01,04,05,06,08,09,10,11,12,13}` (`p57-m5`).
