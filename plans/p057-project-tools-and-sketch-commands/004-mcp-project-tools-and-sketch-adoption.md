[Phase 57 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p57-m4 — MCP Project Properties, Tool Library, & 2D Sketch Command Adoption (`D7` + `D6`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p57-m2` and `p57-m3` after `p57-m1` lands; owns `crates/chip-mcp/` exclusively)*
**Branch / Worktree:** `phase-57-m4` / `../ChipCutter-wt-p57-m4`

---

## 1. Goal

Proactively split `crates/chip-mcp/src/executor/project_cad.rs` (`1,699` LOC) cleanly into `project_cad.rs` (`< 1,000` LOC) + `sketches.rs` (`< 900` LOC), migrate all **`6` MCP D7 + D6 direct mutation sites** (`3` D7 + `3` D6, burning `chip-mcp` direct sites from **`19 -> 13` [`88.3%` command-routed]** while keeping `legacy_doc_mut == 1` and exact **`56` core / `65` GUI MCP tools**) onto `ProjectSession::execute_with_context`, and close **every audited D7 and D6 MCP bug** — including `project_set_properties` skipping `apply_machine_defaults()` & accepting blank names, missing `display_units` expression re-evaluation, `tools_manage("remove"|"prune_unused")` silently deleting active V-Carve clearing tools, `tools_manage("edit")` omitting op dirtying, `tools_manage` skipping duplicate-ID checks / sorting / overwrite sync, `sketch_manage` dropping custom `.ttf`/`.otf` fonts via `rebuild_regions(None)`, `len + 1` sketch/entity ID collisions, and legacy `Circle::center_xy` drift on `move_entity`.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-mcp/` ONLY):**
  - **Step 0 — Proactive Split (`executor/project_cad.rs`, `1,699` LOC -> `< 1,000` LOC + new `executor/sketches.rs`, `< 900` LOC):**
    - Extract `tool_sketch_manage`, `tool_cad_import_2d` (append path), and sketch helper/response formatting out of `executor/project_cad.rs` into `crates/chip-mcp/src/executor/sketches.rs`, keeping every executor file well below `1,200` LOC.
  - `crates/chip-mcp/src/executor/mod.rs` (`1,198` LOC):
    - Dispatch **`project_set_properties`**, **`project_swap_machine`**, **`tools_manage`**, **`sketch_manage`**, and **`cad_import_2d`** (when appending onto an existing project; replacement-mode new-project bootstrap stays cleanly for D8) directly against `&mut ProjectSession` with a `QueryContext` carrying `primary_cad`, `cad_docs`, `tool_library`, `custom_fonts`, and `project_dir` — leaving only the remaining unmigrated D8 tools under the single `session.legacy_doc_mut()` branch.
  - `crates/chip-mcp/src/executor/project_cad.rs` (`< 1,000` LOC after split):
    - **`tool_project_set_properties`:** Accept `&mut ProjectSession` + `QueryContext`. Route through `ProjectCommand::UpdateProjectProperties` (and `ApplyMatchingMaterialPresets` when requested):
      - **BUG FIX:** Rejects blank project names (`CommandError::EmptyName`), calls `apply_machine_defaults(&machine, sync_setups)` so 4-axis rotary post profiles are preserved and rotary chuck dimensions sync cleanly, re-evaluates parametric sketch expressions on `display_units` changes, and records Undo!
    - **`tool_project_swap_machine`:** Accept `&mut ProjectSession` + `QueryContext`. Keep `dry_run=true` strictly read-only (preview plan without mutating or pushing Undo), and route execution (`dry_run=false`) through `ProjectCommand::SwapProjectMachine`:
      - **BUG FIX:** Atomically remaps primary AND V-Carve `clearing_tool_id` references, validates target machine and replacement tools pre-mutation, optionally prunes unused tools (sparing active clearing tools), propagates Rest + transitive carryover dirtying, and records Undo!
  - `crates/chip-mcp/src/executor/tools_profiles.rs` (`1,517` LOC -> `< 1,200` LOC):
    - **`tool_tools_manage`:** Accept `&mut ProjectSession` + `QueryContext`. Route every project-scope mutating action (`"add"`, `"edit"`, `"duplicate"`, `"remove"`, `"prune_unused"`, `"sync_from_global"`, `"sync_from_machine"`, `"import_fusion"`, `"upsert_preset"`, `"remove_preset"`) through the `8` D7 tool/preset `ProjectCommand`s (leaving `"list"` / `"inspect"` strictly read-only and `"global"` user-library actions cleanly separate):
      - **BUG FIX (`"remove"` / `"prune_unused"`):** Protects active V-Carve `clearing_tool_id` tools (rejecting `"remove"` without `force=true`, detaching + dirtying Rest/carryover with `force=true`, and sparing them during `"prune_unused"`)!
      - **BUG FIX (`"edit"` / `"upsert_preset"`):** Marks primary + V-Carve clearing ops + Rest + transitive carryover dependents dirty!
      - **BUG FIX (`"add"` / `"sync_from_machine"`):** Enforces duplicate-ID rejection, deterministic sorted `doc.tools`, and consistent `overwrite_existing` behavior matching CLI!
  - `crates/chip-mcp/src/executor/sketches.rs` *(NEW, `< 900` LOC)*:
    - **`tool_cad_import_2d` (append mode):** Route appending an imported DXF/SVG sketch (with optional initial `SketchLayerTransform`) through `ProjectCommand::AddSketch` with `QueryContext::custom_fonts`, gaining collision-free IDs and atomic Undo.
    - **`tool_sketch_manage`:** Accept `&mut ProjectSession` + `QueryContext`. Route every mutating action (`"add_sketch"`, `"update_sketch"` / `"rename_sketch"` / `"set_visibility"` / `"rebind_face"`, `"duplicate_sketch"`, `"remove_sketch"`, `"reorder_sketch"`, `"add_entity"`, `"update_entity"`, `"move_entity"`, `"duplicate_entity"`, `"remove_entity"`, `"reorder_entity"`, `"transform_layer"`, `"rebuild"`) through the `13` D6 `ProjectCommand`s (leaving `"list"` / `"inspect"` / `"extract_features"` strictly read-only):
      - **BUG FIX (`custom_fonts`):** Retires local `finalize_sketch_mutation` calling `rebuild_regions(None)` — all sketch mutations now pass `QueryContext::custom_fonts`!
      - **BUG FIX (`move_entity`):** Normalizes legacy `Circle::center_xy` and rejects non-finite deltas before mutating!
      - **BUG FIX (IDs & dirtying):** Eliminates `len + 1` sketch/entity ID collisions after deletions and propagates Rest Machining + transitive carryover invalidation!
  - Remove all locked D7/D6 helper imports from `crates/chip-mcp/src/executor/`.
  - **MCP Tool Schema Parity (`crates/chip-mcp/src/catalog/`):**
    - Document additive optional parameters (e.g., `force` on `tools_manage("remove")`, `overwrite_existing` on `tools_manage("sync_from_machine")`) while preserving exact **`56` core / `65` GUI MCP tool counts** and backward-compatible JSON response schemas.
  - **MCP Unit Tests (`project_cad.rs`, `tools_profiles.rs`, & `sketches.rs` `#[cfg(test)]`):**
    - D7: `project_set_properties` blank-name rejection, 4-axis rotary post preservation & rotary chuck sync on `sync_setups=true`, `display_units` expression re-eval; `project_swap_machine` dry-run non-mutating vs. apply remapping primary + V-Carve clearing tools + Rest/carryover dirtying + Undo; `tools_manage` duplicate-ID rejection, sorted order, V-Carve clearing protection on `"remove"` & `"prune_unused"`, `"remove"(force=true)` detach + Rest/carryover dirtying, `"edit"` dirtying, `"sync_from_machine"` overwrite parity, and preset upsert dirtying.
    - D6: `cad_import_2d(append=true)` collision-free IDs & initial scale transform; `sketch_manage` custom `.ttf` font text region preservation, `move_entity` legacy `Circle::center_xy` sync & non-finite rejection, 3D face rebind dirtying vs. visibility toggle keeping clean ops `Clean`, `transform_layer` zero-scale rejection with zero Undo, `rebuild` dirtying dependent ops, and Undo restoration.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-cli`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test mcp_cli_smoke
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
wc -l crates/chip-mcp/src/executor/{mod.rs,project_cad.rs,sketches.rs,tools_profiles.rs}
```
