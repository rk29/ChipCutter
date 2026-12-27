[Phase 58 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p58-m1 — D8 Models/Persistence Commands & D9 Runtime Session Core

**Wave:** 1 *(Foundation — lands first on the Phase 58 branch before Wave 2 fans out into 3 disjoint parallel worktrees)*
**Branch / Worktree:** `phase-58-m1` / `../ChipCutter-wt-p58-m1`

---

## 1. Goal

Implement the core `chip-project` APIs required for full front-end encapsulation lockout: `6` new serde-serializable `ProjectCommand` variants for CAD models and associative reload (`79 -> 85`), `QueryContext::reload_topo`, unified `normalize_project_paths_for_save`, canonical `ProjectSession` lifecycle and persistence methods (`create_new`, `from_mesh`, `from_sample`, `open_from_path`, `open_or_chipz`, `save_to_path`, `into_parts`), D9 runtime-status reconciliation and generation methods on `ProjectSession`, and read-only `GenerationScope` in `dispatcher.rs`. Temporarily keep `legacy_*_mut` and existing `pub` helpers in place so Wave 2 (`p58-m2`, `p58-m3`, `p58-m4`) compiles independently in parallel; `p58-m5` removes and locks them.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-project/` ONLY):**
  - `crates/chip-project/src/query/mod.rs`:
    - Add `pub reload_topo: Option<&'a TopologyGraph>` to `QueryContext<'a>` (initialized to `None` in `QueryContext::empty()`) plus builder `.with_reload_topo(topo: &'a TopologyGraph)`.
  - `crates/chip-project/src/commands/mod.rs`, `dispatch.rs`, & `outcome.rs`:
    - Add `6` new `ProjectCommand` variants (`79 -> 85`) deriving `Serialize, Deserialize, Debug, Clone, PartialEq`:
      1. `AddModel { entry, explicit_id, insert_at, upsert, record_undo, undo_label }`
      2. `ReplacePrimaryPartModel { entry, record_undo, undo_label }`
      3. `RemoveModel { model_id }`
      4. `UpdateModelMetadata { model_idx, role, unit_override, undo_label }`
      5. `TransformModel { model_idx, transform, undo_label }`
      6. `ReloadModelCad { model_idx, new_sha256, new_stored_path, allow_needs_repick, undo_label }`
    - Add matching `CommandOutcome` variants (`ModelAdded`, `PrimaryPartModelReplaced`, `ModelRemoved`, `ModelMetadataUpdated`, `ModelTransformed`, `ModelCadReloaded`) and structured `CommandError` variants (`ModelNotFound`, `ModelOutOfRange`, `InvalidModelTransform`, `MissingCadContext`, `ReloadNeedsRepickRejected`, `IndexOutOfRange`).
    - Wire all `6` variants into `commands/dispatch.rs`.
  - `crates/chip-project/src/commands/models.rs` *(NEW, `< 650` LOC)* & `crates/chip-project/src/commands/models_tests.rs` *(NEW, `< 600` LOC)*:
    - **`AddModel`:** Allocate globally collision-free `model_<n>` via next-unique scan when `explicit_id` is `None` (never `len + 1`); reject duplicate `explicit_id` unless `upsert == true`; validate optional `insert_at <= doc.models.len()` and finite non-zero scale / finite transform *before* mutating; mark affected setups + transitive carryover dependents dirty when inserting/updating a part model; push Undo when `record_undo == true`.
    - **`ReplacePrimaryPartModel`:** Preserve all non-primary fixture models, replace primary part model at index `0` (inserting if empty), prune stale `part_placements`, `part_patterns`, and `target_bodies` referencing any retired primary ID, mark all setup ops + carryover dependents dirty, and push Undo when `record_undo == true`.
    - **`RemoveModel`:** Reject unknown `model_id` (`ModelNotFound`); prune every `part_placements` entry, `FixtureKind::ImportedModel` fixture, and `part_patterns` entry referencing `model_id` across all setups (closing the 3-way GUI/CLI/MCP dangling-reference divergence); mark affected setups + carryover dependents dirty; record one atomic Undo snapshot.
    - **`UpdateModelMetadata`:** Validate `model_idx`; zero-Undo no-op when `role` and `unit_override` match existing values; update fields and mark setups + carryover dependents dirty when changed; record Undo.
    - **`TransformModel`:** Pre-validate `model_idx`, finite translation/rotation, and finite positive scale bounds *before* mutating or recording Undo; zero-Undo no-op when transform is unchanged; call `apply_model_transform` and mark affected ops + carryover dependents dirty.
    - **`ReloadModelCad`:** Require `ctx.primary_cad` and `ctx.reload_topo` (`MissingCadContext` if absent); validate `model_idx`; clone candidate document and run `rebind_project_to_reloaded_cad(&mut candidate, model_idx, new_doc, topo, &new_sha256, new_stored_path)`; if `!allow_needs_repick && report.needs_repick_count > 0`, return `Err(CommandError::ReloadNeedsRepickRejected { .. })` without mutating `doc` or pushing Undo; otherwise record Undo snapshot, commit candidate, and propagate carryover dirtying.
  - `crates/chip-project/src/toml_io.rs` & `crates/chip-project/src/session.rs` (`177` -> `~325` LOC):
    - Implement one canonical `pub(crate) fn normalize_project_paths_for_save(doc: &mut ProjectDocument, old_project_dir: Option<&Path>, new_project_dir: Option<&Path>)` unifying cross-directory re-relativization across `doc.models` (`path`), `doc.sketches` (`source_asset`), and `SketchFontSource::CustomFile` (leaving `builtin://` URIs untouched).
    - Add `NewProjectSpec` (name, machine ID, display units, workpiece material, optional fixed-box / cylindrical stock dimensions without forcing `FixedBoxZAlign::CenterZ`, optional pure-2D flag) and `ProjectSession` lifecycle/persistence constructors & methods:
      - `ProjectSession::create_new(spec: NewProjectSpec) -> Result<Self, CommandError>` (rejects blank name and unknown machine, applies `apply_machine_defaults(&machine, true)`).
      - `ProjectSession::from_mesh(...)` & `ProjectSession::from_sample(...)`.
      - `ProjectSession::open_from_path(path: &Path)` & `ProjectSession::open_or_chipz(path: &Path)`.
      - `ProjectSession::save_to_path(&mut self, dest: &Path, old_project_dir: Option<&Path>) -> Result<(), ProjectIoError>` (bumps `schema_version`, runs `sort_tools_deterministically()`, runs unified `normalize_project_paths_for_save`, writes atomically, pushes zero Undo snapshots).
      - `ProjectSession::into_parts(self) -> (ProjectDocument, UndoHistory)`.
  - `crates/chip-project/src/dispatcher.rs` (`1,891` -> `~1,940` LOC) & `crates/chip-project/src/session.rs`:
    - Add read-only `GenerationScope { target_coords: Option<HashSet<(usize, usize)>> }` (with constructors `GenerationScope::all()` and `GenerationScope::targets(coords)`) and `pub(crate) fn generate_project_blocking_with_parts_filtered(...)` in `dispatcher.rs`:
      - When `target_coords` is `Some(targets)`, compute required non-suppressed target + upstream Rest Machining dependency coordinates read-only from `doc`, run generation strictly for those coordinates, and leave all out-of-scope operations' `suppressed` flags and statuses completely untouched.
    - Add D9 runtime-status & pipeline methods on `ProjectSession`:
      - `reconcile_runtime_statuses(&mut self, cache, cad_revision, in_flight_ops)`
      - `dispatch_operations(&mut self, dispatcher, cad_doc, cad_revision, cache, only_setup_idx, only_op_id)`
      - `poll_dispatcher_events(&mut self, dispatcher, cache, cad_revision)`
      - `generate_blocking_with_parts(&mut self, part_cads, project_dir, cache, cad_revision)`
      - `generate_blocking_with_parts_filtered(&mut self, part_cads, project_dir, cache, cad_revision, scope)`
  - **Wave 2 Parallelism Rule:** Retain `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}` and keep the `9` D8+D9 helpers (`apply_model_transform`, `rebind_project_to_reloaded_cad`, `apply_machine_defaults`, `sort_tools_deterministically`, `reconcile_project_statuses`, `dispatch_operations`, `poll_events`, `generate_project_blocking*`) temporarily `pub` through Wave 2; `p58-m5` deletes `legacy_*_mut` and locks all `9` helpers to `pub(crate)`.
  - **Unit & `serde_json` Round-Trip Tests (`commands/models_tests.rs`):**
    - `serde_json` round-trip for all `6` new `ProjectCommand` variants (`79 -> 85`).
    - `AddModel` collision-free IDs after deletion, duplicate explicit ID rejection, upsert mode, and part-model dirtying + carryover propagation.
    - `ReplacePrimaryPartModel` preserving fixture models, clearing stale primary placements/patterns/target bodies, and dirtying ops.
    - `RemoveModel` pruning `part_placements`, `FixtureKind::ImportedModel`, and `part_patterns` across setups + single-step Undo restoration.
    - `UpdateModelMetadata` dirtying on role/unit change vs. zero-Undo no-op keeping clean ops `Clean`.
    - `TransformModel` pre-validation rejecting `NaN`/`Inf`/zero-scale with zero Undo vs. valid transform dirtying ops.
    - `ReloadModelCad` rebinding compatible faces and marking ops dirty vs. rejecting `needs_repick` when `!allow_needs_repick` with zero mutation and zero Undo.
    - `ProjectSession::create_new` blank-name & unknown-machine rejection, 4-axis rotary defaults & chuck sync, and non-overridden fixed-box Z alignment.
    - `ProjectSession::save_to_path` cross-directory re-relativization for models, sketch `source_asset`, and `SketchFontSource::CustomFile`, deterministic tool sorting, and zero Undo push.
    - `ProjectSession::generate_blocking_with_parts_filtered` generating target + upstream Rest dependencies while leaving unrelated operations unsuppressed and untouched.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
wc -l crates/chip-project/src/{session.rs,document.rs,dispatcher.rs,cache.rs,reload.rs,toml_io.rs,lib.rs} \
  crates/chip-project/src/query/mod.rs crates/chip-project/src/commands/*.rs
```
