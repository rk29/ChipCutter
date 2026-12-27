[Phase 58 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p58-m4 — MCP Models, Persistence, & Runtime Pipeline Lockout

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p58-m2` and `p58-m3` after `p58-m1` lands; owns `crates/chip-mcp/` exclusively)*
**Branch / Worktree:** `phase-58-m4` / `../ChipCutter-wt-p58-m4`

---

## 1. Goal

Migrate all **`13` remaining MCP direct mutation sites** (`8` D8 + `5` D9) onto `ProjectSession`, reaching **`0` direct sites (`100.0%` MCP encapsulation)** while preserving exact **`56` core / `65` GUI MCP tools** and backward-compatible JSON response schemas. Delete the duplicate `normalize_project_paths_for_save` in `project_cad.rs`, move read-only `tool_bundle_manage` to the read-only dispatch arm, delete the `session.legacy_doc_mut()` catch-all block in `executor/mod.rs`, and close every audited D8 MCP bug (`project_new`, `project_models`, `cad_import_mesh`).

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-mcp/` ONLY):**
  - `crates/chip-mcp/src/executor/mod.rs` (`1,225` -> `~1,190` LOC, `L208, 612`):
    - Route `project_new`, `project_open`, `project_save`, `project_models`, `cad_import_mesh`, `cad_reload`, `samples_manage(load)`, `generate`, `validate`, `simulate`, and `post_process` directly against `&mut ProjectSession` (or `&ProjectSession` when read-only).
    - Move `tool_bundle_manage` into the read-only dispatch arm (`&ProjectSession`).
    - Delete the `session.legacy_doc_mut()` catch-all dispatch block completely (`legacy_doc_mut == 0` in `chip-mcp`).
  - `crates/chip-mcp/src/executor/project_cad.rs` (`961` -> `~920` LOC, `L125, 166, 267, 306, 562, 800, 853`):
    - **`tool_project_new`:** Route through `ProjectSession::create_new(NewProjectSpec)` + `session.replace_document(...)` — fixing skipped `apply_machine_defaults()` (preserving 4-axis rotary post profiles and chuck dimensions) and removing the forced `FixedBoxZAlign::CenterZ` override.
    - **`tool_project_open` & `tool_samples_manage(load)`:** Route through `ProjectSession::{open_or_chipz, from_sample}` + `session.replace_document(...)`.
    - **`tool_project_save`:** Route through `session.save_to_path(&dest, old_dir)` and delete the local duplicate `normalize_project_paths_for_save` function.
    - **`tool_project_models` (`add`, `remove`, `update`, `transform`):** Route through `AddModel`, `RemoveModel`, `UpdateModelMetadata`, and `TransformModel` — fixing `model_{len+1}` ID collisions, missing part-model operation dirtying, and leaked `FixtureKind::ImportedModel` / `part_patterns` references on removal.
    - **`tool_cad_import_mesh`:** Route `replace_project=true` through `ProjectSession::from_mesh` (or `ReplacePrimaryPartModel`) and `replace_project=false` through `ProjectCommand::AddModel` with collision-free IDs and operation dirtying.
    - **`tool_cad_reload`:** Route through `ProjectCommand::ReloadModelCad` passing `QueryContext::with_reload_topo`, honoring `allow_needs_repick` (defaulting cleanly for backward compatibility while supporting strict rejection without mutating or pushing Undo).
  - `crates/chip-mcp/src/executor/ops_pipeline.rs` (`1,594` LOC, `L104, 164, 301, 902`):
    - Accept `&mut ProjectSession` (or `&ProjectSession` for read-only validation/posting) and execute generation/status reconciliation via `session.generate_blocking_with_parts(...)` / `session.generate_blocking_with_parts_filtered(..., &GenerationScope)` / `session.reconcile_runtime_statuses(...)`.
    - Retire all `&mut ProjectDocument` parameter types and direct `generate_project_blocking*` / `reconcile_project_statuses` calls from `ops_pipeline.rs`.
  - Remove all D8+D9 locked helper imports (`apply_model_transform`, `rebind_project_to_reloaded_cad`, `apply_machine_defaults`, `sort_tools_deterministically`, `reconcile_project_statuses`, `generate_project_blocking*`) from `crates/chip-mcp/`.
  - **MCP Catalog & Unit Tests (`crates/chip-mcp/src/catalog/`, `executor/project_cad.rs`, `executor/ops_pipeline.rs`):**
    - Document any additive optional schema field (e.g., `allow_needs_repick` on `cad_reload`, `z_align` on `project_new`) while maintaining exact **`56` core / `65` GUI MCP tool counts**.
    - Unit tests covering:
      - `project_new` 4-axis rotary defaults & chuck sync, default fixed-box Z alignment, blank-name & unknown-machine rejection.
      - `project_save` cross-directory normalization of models, sketch assets, and custom `.ttf` fonts + deterministic sorted tools without pushing Undo.
      - `project_models` (`add` collision-free IDs & dirtying; `remove` pruning placements, imported-model fixtures, and patterns; `transform` non-finite rejection; `update` no-op preserving clean ops).
      - `cad_import_mesh` (`replace_project=false` collision-free IDs & dirtying; `replace_project=true` clean replacement).
      - `cad_reload` compatible face rebind vs. `allow_needs_repick=false` zero-mutation rejection.
      - `generate` filtered by `op_id` via `GenerationScope` preserving unrelated operations' `suppressed` flags and statuses.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-cli`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test mcp_cli_smoke
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
wc -l crates/chip-mcp/src/executor/{mod.rs,project_cad.rs,ops_pipeline.rs}
```
