[Phase 57 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p57-m3 — CLI Project Properties, Tool Library, & 2D Sketch Command Adoption (`D7` + `D6`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p57-m2` and `p57-m4` after `p57-m1` lands; owns `crates/chip-cli/` and CLI docs/skill exclusively)*
**Branch / Worktree:** `phase-57-m3` / `../ChipCutter-wt-p57-m3`

---

## 1. Goal

Migrate all **`6` counted CLI direct mutation sites** (`4` D7 + `2` D6, burning `chip-cli` direct sites from **`18 -> 12` [`87.8%` command-routed]** while keeping `legacy_doc_mut == 0`) **PLUS all `14` hidden CLI mutation sites** (`6` `ToolStore::Project` sites in `commands/tools/{catalog,crud,presets}.rs` + `8` `let mut doc` sketch subcommand sites in `commands/sketch/{author,import}.rs`) onto `ProjectSession::execute_with_context` — **completely zeroing** project-level direct mutations across `commands/tools/*.rs` and `commands/sketch/*.rs` — while fixing CLI `display_units` parametric sketch expression re-evaluation, `tools remove --force` Rest/carryover dirtying, `sketch rebuild` missing dirtying without `--sketch`, and `import-2d` collision-free IDs, and keeping `cli_docs_parity`, `cli_skill_parity`, and every CLI JSON/text output contract 100% backward compatible.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-cli/` + CLI Reference / Agent Skill ONLY):**
  - **Domain D7 — Project Properties, Tool Library, Material Presets, & Machine Swap (`4` counted + `6` hidden `ToolStore::Project` sites):**
    - `crates/chip-cli/src/commands/project.rs` (`1,073` LOC, `2` counted D7 sites):
      - Route `project set-properties` (name, display units, workpiece material, machine, `--sync-setups`, `--apply-presets`) through `ProjectCommand::UpdateProjectProperties` — **fixing missing parametric sketch expression re-evaluation on `--display-units` changes!**
      - Route `project apply-presets` (if present) through `ProjectCommand::ApplyMatchingMaterialPresets` and `project swap-machine` through `ProjectCommand::SwapProjectMachine` (passing `QueryContext` with loaded `tool_library` and `custom_fonts`) — gaining unified primary + V-Carve clearing + Rest/carryover dirtying.
    - `crates/chip-cli/src/commands/tools/{crud.rs,catalog.rs,presets.rs}` (`538` / `294` / `376` LOC, `2` counted + `6` hidden `ToolStore::Project` sites — **all project-mode tool mutations zeroed!**):
      - Route every `ToolStore::Project` branch across `tools add`, `tools edit`, `tools duplicate`, `tools remove [--force]` (**fixing missing Rest & carryover dirtying on `--force`!**), `tools prune-unused`, `tools sync` / `tools import-fusion`, and `tools preset add|edit|remove` through `ProjectSession::execute_with_context` (`AddProjectTool`, `UpdateProjectTool`, `DuplicateProjectTool`, `RemoveProjectTool`, `PruneUnusedProjectTools`, `SyncProjectTools`, `UpsertProjectToolPreset`, `RemoveProjectToolPreset`), leaving `ToolStore::Global` user-library mutations cleanly separate.
  - **Domain D6 — 2D Sketches, Typography, Vector Import, & Sketch Transforms (`2` counted + `8` hidden `let mut doc` sites):**
    - `crates/chip-cli/src/commands/import_2d.rs` (`124` LOC, `1` counted D6 site):
      - Route append-mode `import-2d` (importing DXF/SVG onto an existing project with optional initial 2D transform) through `ProjectCommand::AddSketch` with `QueryContext::custom_fonts` — **fixing `len + 1` sketch ID collisions after deletions**! *(Pure-2D new-project bootstrap from scratch stays cleanly for D8.)*
    - `crates/chip-cli/src/commands/sketch/{mod.rs,author.rs,import.rs}` (`150` / `663` / `524` LOC, `1` counted + `8` hidden `let mut doc` sites — **all `commands/sketch/*.rs` zeroed!**):
      - Route `sketch add`, `sketch edit` / `rename` / `visibility` / `rebind`, `sketch duplicate`, `sketch remove`, `sketch reorder`, `sketch add-entity` / `add-text`, `sketch edit-entity`, `sketch move-entity`, `sketch duplicate-entity`, `sketch remove-entity`, `sketch reorder-entity`, `sketch transform`, `sketch import`, and `sketch rebuild [--sketch <id>]` (**fixing missing dependent-op dirtying when `--sketch` is omitted!**) through `ProjectSession::execute_with_context` with `QueryContext::custom_fonts`.
  - Remove all locked D7/D6 helper imports (`apply_matching_presets_for_material`, `sync_tool_from_global`, `remove_tool_if_unused`, `prune_unused_tools`, `apply_machine_tool_swap`, `reevaluate_sketches`, `mark_sketch_dependent_ops_dirty`, `move_sketch_*`, `duplicate_sketch*`, `add_sketch_entity_preset_in_project`) from `crates/chip-cli/`.
  - **CLI Tests & Docs Parity:**
    - Extend `crates/chip-cli/tests/m102_cli_authoring.rs` (or a dedicated sibling integration test if needed to keep every test file `< 2,000` LOC) covering:
      - D7: `project set-properties --display-units inch` re-evaluating sketch expressions & dirtying sketch ops; `project set-properties --machine ... --sync-setups` preserving 4-axis rotary post & chuck dims; `project swap-machine` remapping primary + V-Carve clearing tools & dirtying Rest + carryover; `tools remove` rejecting active V-Carve clearing tool without `--force` and detaching + dirtying Rest/carryover with `--force`; `tools prune-unused` sparing active clearing tool; `tools preset` dirtying referencing ops & Rest dependents.
      - D6: `sketch add` / `import-2d` collision-free IDs after deletion; `sketch add-text` preserving custom `.ttf` font regions; `sketch move-entity` normalizing circle center & dirtying Rest/carryover; `sketch transform` zero-scale rejection leaving `.chip.toml` unchanged; `sketch rebuild` (no `--sketch`) dirtying dependent ops.
    - Verify `cli_docs_parity` and `cli_skill_parity` (regenerate CLI Reference / `skills/chipcutter-cli/` only if any CLI help text changes).

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test m102_cli_authoring --test cli_docs_parity --test cli_skill_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
wc -l crates/chip-cli/src/commands/{project.rs,import_2d.rs} \
  crates/chip-cli/src/commands/tools/{crud.rs,catalog.rs,presets.rs} \
  crates/chip-cli/src/commands/sketch/{mod.rs,author.rs,import.rs}
```
