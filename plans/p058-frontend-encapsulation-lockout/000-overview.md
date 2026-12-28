[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 58 — Front-End Command Encapsulation Lockout: CAD Models, Reload, Persistence (`D8`), & Runtime Pipeline Lockout (`D9`) (Shipped — v0.58.0, p58-m1–p58-m5)

**Bottom Line:** Phase 58 finishes front-end migration onto `ProjectSession` across all three user-facing surfaces (`chip-gui`, `chip-cli`, `chip-mcp`), reducing front-end direct mutation sites from **`60` to `0` (`100.0%` front-end encapsulation)** and **permanently deleting** `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}`, `ProjectTab::legacy_doc*_mut`, and `ChipCutterApp::project_mut()` at compile time. Executing Tier 2+ (`D8` CAD Models, Reload, & Persistence + `D9` Runtime Pipeline Reconciliation & Lockout + mechanical `55`-site BDD `world.install_project` sweep) expands `ProjectCommand` from **`79 -> 85`**, locks **`+9` `pub(crate)` helpers (`70 -> 79`)**, empties `NON_LIFECYCLE_ALLOWLIST` (`&[]`), deletes the final `"project_models"` blanket-dirty fallback and rollback hack in `mcp_bridge/dispatch.rs`, adds `21` incoming `@ignore` parity scenarios across `2` new `.feature` files, and drives total Command Architecture Burndown from **`169` (`88.5%`) to `54` (`96.3%` routed)** — leaving strictly the `54` read-only BDD `internal_peeks` for Phase 59 alongside the planned BDD stock-simulation and composable-step refactors in [`BACKLOG.md`](../../BACKLOG.md) with zero rework.

All work stays within the existing 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**.

---

## Key Outcomes & Scope Summary

1. **Domain `D8` — CAD Models, Associative Reload, & Project Persistence (`p58-m1`):**
   - Adds `6` serde-serializable `ProjectCommand` variants (`79 -> 85`) in `crates/chip-project/src/commands/models.rs` (`AddModel`, `ReplacePrimaryPartModel`, `RemoveModel`, `UpdateModelMetadata`, `TransformModel`, `ReloadModelCad`) plus `QueryContext::reload_topo: Option<&'a TopologyGraph>` so `ReloadModelCad` executes through `ProjectSession::execute_with_context` without embedding heavy geometry blobs in `ProjectCommand`.
   - Adds canonical `ProjectSession` lifecycle and persistence methods (`create_new(NewProjectSpec)`, `from_mesh`, `from_sample`, `open_from_path`, `open_or_chipz`, `save_to_path(&mut self, dest, old_project_dir)`, `into_parts(self) -> (ProjectDocument, UndoHistory)`) and a single unified `normalize_project_paths_for_save` in `chip-project`.
2. **Domain `D9` — Runtime Pipeline Reconciliation & Read-Only Filtered Generation (`p58-m1`):**
   - Encapsulates transient `#[serde(skip)]` runtime-status reconciliation and generation directly on `ProjectSession` (`reconcile_runtime_statuses`, `dispatch_operations`, `poll_dispatcher_events`, `generate_blocking_with_parts`, `generate_blocking_with_parts_filtered`), preventing Undo pollution while eliminating every runtime `&mut ProjectDocument` escape hatch.
   - Replaces CLI `generate.rs`'s temporary `op.suppressed = true/false` toggle with read-only `GenerationScope { target_coords }` in `dispatcher.rs`, retiring the last entry in `NON_LIFECYCLE_ALLOWLIST`.
3. **Parallel 3-Surface Adoption (`p58-m2`, `p58-m3`, `p58-m4`):**
   - Runs across three disjoint Wave 2 worktrees (`chip-gui`, `chip-cli`, `chip-mcp`), retiring all `60` production front-end direct sites (`35` GUI, `12` CLI, `13` MCP), converting hidden `&'a mut ProjectDocument` panel structs (`model_inspector.rs:22`, `gcode_preview.rs:41`) to read-only `&'a ProjectDocument` panels emitting typed actions, renaming `tool_tab.rs:112` (`project_compat` -> `compat_project_tools`), deleting `ProjectTab::legacy_doc*_mut`, removing duplicate `normalize_project_paths_for_save` and the `legacy_doc_mut()` catch-all in MCP, and fixing every audited cross-surface bug listed below.
4. **Compile-Time Lockout, Guard Ratchet, BDD `install_project` Sweep, & 4-Driver Parity (`p58-m5`):**
   - Migrates the remaining test and BDD driver callers (`62` `app.project_mut()`, `17` unit-test `legacy_doc_mut()`, `~29` `legacy_history_mut()` -> `into_parts()`, `5` `driver/in_process/`), then **permanently deletes** `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}` and `ChipCutterApp::project_mut()`.
   - Deletes `before_snapshot` rollback and the `"project_models"` blanket-dirty fallback from `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` and adds `cad_import_mesh(replace_project=true)` to `is_project_replacement`.
   - Locks all `9` newly migrated D8+D9 helpers to `pub(crate)` (`70 -> 79`), ratchets `command_encapsulation_guard.rs` to **`0 / 0 / 0 / 0`** across `chip-gui`, `chip-cli`, and `chip-mcp` with `NON_LIFECYCLE_ALLOWLIST = &[]` plus production bans on `.models.{push,remove,insert,retain}(`, sweeps all `55` BDD `world.project = Some(...)` lines onto `world.install_project(...)` (`169 -> 54` direct sites / `96.3%` routed), wires and untags all `21` incoming `@ignore` scenarios across all 4 drivers with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p58_negative_tests.rs`), synchronizes `specs/*.md` and progression dashboards, and passes the streamlined single-pass verification gate.

> [!NOTE]
> **Deferred Scope (`D10`):** The remaining `54` BDD `internal_peeks` (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`) remain tracked in [`BACKLOG.md`](../../BACKLOG.md). Deferring `D10` avoids editing the `18` `world.sim_results` stock-simulation step files twice ahead of the planned BDD stock-simulation refactor.

---

## Verified Post-`v0.57.0` Baseline (`a419c78a`) vs. Phase 58 Targets

| Metric | Verified Baseline (`v0.57.0` / `a419c78a`) | Phase 58 Target (`p58-m5`) |
| :--- | :--- | :--- |
| Typed `ProjectCommand` variants (`chip-project`) | `79` (`execute_with_context`) | **`85`** (`+6` D8 commands in `commands/models.rs`; 100% serde) |
| `QueryContext<'a>` runtime fields | `primary_cad`, `cad_docs`, `toolpath_cache`, `cad_revision`, `direct_toolpaths`, `sim_results`, `tool_library`, `custom_fonts`, `project_dir` | **`+1` field:** `reload_topo: Option<&'a TopologyGraph>` |
| `pub(crate)`-locked helpers | `70` (`69` in `LOCKED_COMMAND_HELPERS` + `ProjectDocument::tool_mut`) | **`79`** (`+4` D8 + `+5` D9; `77` in `LOCKED_COMMAND_HELPERS` + compile-time `ProjectDocument::{tool_mut, sort_tools_deterministically}`) |
| `NON_LIFECYCLE_ALLOWLIST` (`command_encapsulation_guard.rs`) | `1` entry (`cli/generate.rs`, 2 hits) | **`0` entries (`&[]`)** + new `.models.{push,remove,insert,retain}(` ban |
| `ProjectSession::legacy_*_mut` & `ChipCutterApp::project_mut` | Present (ratcheted) | **Permanently deleted at compile time** |
| GUI `mcp_bridge/dispatch.rs` blanket-dirty fallback & rollback | `1` fallback (`"project_models"`) + `before_snapshot` rollback | **`0` fallbacks, `0` rollback hacks** (`cad_import_mesh(replace_project=true)` in `is_project_replacement`) |
| GUI direct sites (`chip-gui`) | `35` (`21 / 10 / 3 / 1`; `88.2%`) | **`0` (`0 / 0 / 0 / 0`; `100.0%`)** |
| CLI direct sites (`chip-cli`) | `12` (`0 / 0 / 0 / 12`; `87.2%`) | **`0` (`0 / 0 / 0 / 0`; `100.0%`)** |
| MCP direct sites (`chip-mcp`) | `13` (`1 / 0 / 11 / 1`; `88.4%`) | **`0` (`0 / 0 / 0 / 0`; `100.0%`; exact `56` core / `65` GUI tools)** |
| BDD direct sites (`chip-bdd`) | `109` (`55` `world_project_mut` + `54` `internal_peeks`; `88.7%`) | **`54`** (`0` `world_project_mut` + `54` read-only `internal_peeks`) |
| **Total Command Architecture Burndown** | **`169` direct / `1,300` cmd (`88.5%` routed)** | **`54` direct / `1,381` cmd (`96.2%` routed)** |
| Active BDD scenarios (`behavior/`) | `1,569` Active across `159` `.feature` files (`0` `@ignore`) | **`1,590` Active across `161` `.feature` files** (`+21` incoming scenarios across `2` new files; `0` edits to pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `18 / 18` passing (`0` allowlists) | **`18 / 18` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Architecture & Compile-Time Lockout Boundary

```text
  Desktop GUI (`chip-gui`)            Headless CLI (`chip-cli`)         Automation (`chip-mcp`)
  ────────────────────────            ─────────────────────────         ───────────────────────
  ProjectTab::doc_session             ProjectSession lifecycle          McpSessionState::session
   ├─ Model Inspector (read-only)      ├─ `project new|add-model|        ├─ `project_new|open|save`
   ├─ G-Code Preview (read-only)       │   remove-model|save`            ├─ `project_models`
   ├─ Loader / CAD Apply / Reload      ├─ `transform-model`              ├─ `cad_import_mesh`
   ├─ Headless API (IO / Pipeline)     ├─ `reload-step`                  ├─ `cad_reload`
   └─ MCP Bridge (0 fallbacks)         ├─ `generate-sample`              ├─ `samples_manage(load)`
                                       ├─ `generate --op` (Scope)        └─ `generate|validate|
                                       └─ `validate|simulate|build`          simulate|post_process`
                │                                  │                                │
                └─────────────────┬────────────────┴────────────────────────────────┘
                                  ▼
              ┌────────────────────────────────────────────────────────────────────┐
              │  chip_project::ProjectSession (`crates/chip-project/src/`)         │
              │  (ZERO legacy_*_mut escape hatches; private doc + UndoHistory)     │
              │  ├─ Lifecycle & Persistence: create_new, from_mesh, from_sample,   │
              │  │    open_from_path, open_or_chipz, save_to_path, into_parts      │
              │  ├─ Commands (`85` variants, `execute_with_context` + reload_topo) │
              │  │    └─ commands/models.rs (`6` D8 commands + unified dirtying)   │
              │  ├─ Queries (`10` variants, `ProjectSession::query`)               │
              │  └─ D9 Runtime Status & Pipeline: reconcile_runtime_statuses,      │
              │       dispatch_operations, poll_dispatcher_events,                 │
              │       generate_blocking_with_parts[_filtered](..., &GenerationScope)│
              └────────────────────────────────────────────────────────────────────┘
```

---

## Audited `v0.57.0` Cross-Surface Bugs Eliminated by Phase 58

| Domain | Audited Defect (`a419c78a`) | Affected Surface(s) | Unified Behavior Under `ProjectSession` |
| :-: | :--- | :--- | :--- |
| **D8** | **`RemoveModel` 3-way dangling reference leaks:** GUI (`app/mod.rs:1580`) prunes `part_placements` and `FixtureKind::ImportedModel` but misses `part_patterns`; CLI (`project.rs:1134`) and MCP (`project_cad.rs:640`) prune only `part_placements`, leaking both fixture references and patterns | `chip-gui`, `chip-cli`, `chip-mcp` | `ProjectCommand::RemoveModel` prunes `part_placements`, `FixtureKind::ImportedModel` fixtures, and `part_patterns` across all setups, marks affected setups + carryover dependents dirty, and records one atomic Undo snapshot |
| **D8** | **Triplicated / divergent `normalize_project_paths_for_save`:** MCP normalizes model paths, sketch `source_asset`, and `SketchFontSource::CustomFile` across directories; GUI (`loader/mod.rs:412`) only rewrites absolute paths on models/sketch assets (dropping custom fonts and breaking relative paths on Save As); CLI (`project.rs:1168`) performs no path normalization on `project save --output` | `chip-gui`, `chip-cli`, `chip-mcp` | `ProjectSession::save_to_path(&mut self, dest, old_project_dir)` applies one canonical `normalize_project_paths_for_save` covering models, sketch assets, and `SketchFontSource::CustomFile`, bumps schema, runs `sort_tools_deterministically()`, and writes without pushing Undo |
| **D8** | **MCP model import ID collisions & missing dirtying:** `project_models("add")` and `cad_import_mesh(replace_project=false)` allocate `model_{len+1}` (colliding after deletions) and skip dirtying operations | `chip-mcp` (`project_cad.rs`) | `ProjectCommand::AddModel` allocates globally collision-free IDs (or rejects duplicate explicit IDs) and marks affected setups + carryover dependents dirty when adding part models |
| **D8** | **`cad_import_mesh(replace_project=true)` missing from `is_project_replacement`:** Embedded GUI MCP mesh replacements bypass tab/camera/history reset | `chip-gui` (`mcp_bridge/dispatch.rs`) | `is_project_replacement` checks `name == "cad_import_mesh"` with `replace_project == true`, matching `project_new`, `project_open`, `cad_import_2d(new_project=true)`, and `samples_manage(load)` |
| **D8** | **MCP vs. CLI `project_new` divergence:** MCP skips `apply_machine_defaults()` (corrupting 4-axis rotary post/chuck setup) and forces `FixedBoxZAlign::CenterZ` when stock dimensions are passed | `chip-mcp` (`project_cad.rs`) | `ProjectSession::create_new(NewProjectSpec)` applies `apply_machine_defaults()` consistently across GUI, CLI, and MCP and honors explicit or default stock Z-alignment without silent overrides |
| **D8** | **Hidden `&'a mut ProjectDocument` panel structs:** `panels/model_inspector.rs:22` and `panels/gcode_preview.rs:41` bypass literal `&mut ProjectDocument` scans; `gcode_preview.rs` only mutates `setup.post_profile` | `chip-gui` (`panels/`) | Both panels take read-only `&'a ProjectDocument` and emit typed actions (`ModelInspectorAction` -> `UpdateModelMetadata`/`TransformModel`; `GCodeUiAction::SetSetupPostProfile` -> `ProjectCommand::SetSetupPostProfile`) |
| **D9** | **CLI `generate.rs` temporary `op.suppressed =` mutation:** Mutates `op.suppressed = true/false` around `generate_project_blocking_with_parts` (the last `NON_LIFECYCLE_ALLOWLIST` entry) | `chip-cli` (`generate.rs:417,429`) | `ProjectSession::generate_blocking_with_parts_filtered(..., &GenerationScope)` computes required upstream Rest dependencies read-only without mutating `op.suppressed` |

---

## Domain Specifications

### Domain D8 — `6` New `ProjectCommand` Variants (`79 -> 85`, `crates/chip-project/src/commands/models.rs`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 80 | `AddModel` | `entry: ModelEntry`, `explicit_id: Option<String>`, `insert_at: Option<usize>`, `upsert: bool`, `record_undo: bool`, `undo_label: Option<String>` | `ModelAdded { model_idx, model_id, replaced_existing, model_count, invalidated_setup_ids, invalidated_op_ids }` | `EmptyId`, `DuplicateId`, `IndexOutOfRange`, `InvalidModelTransform` | Allocates collision-free `model_<n>` when `explicit_id` is absent (or rejects duplicate unless `upsert`); validates finite non-zero scale and finite transform; marks affected setup ops + transitive carryover dependents dirty for part models; records Undo when `record_undo` is true |
| 81 | `ReplacePrimaryPartModel` | `entry: ModelEntry`, `record_undo: bool`, `undo_label: Option<String>` | `PrimaryPartModelReplaced { model_id, model_count, invalidated_setup_ids, invalidated_op_ids }` | `InvalidModelTransform` | Preserves non-primary fixture models, replaces primary part slot at index `0`, clears stale `part_placements` / `part_patterns` / `target_bodies` referencing removed primary ID, marks all setup ops + carryover dependents dirty, optionally records Undo |
| 82 | `RemoveModel` | `model_id: String` | `ModelRemoved { model_id, removed_placements, removed_fixtures, removed_patterns, remaining_models, invalidated_setup_ids, invalidated_op_ids }` | `ModelNotFound` | Prunes `part_placements`, `FixtureKind::ImportedModel` fixtures, and `part_patterns` referencing `model_id` across all setups; marks affected setups + carryover dependents dirty; records one atomic Undo snapshot |
| 83 | `UpdateModelMetadata` | `model_idx: usize`, `role: Option<ModelRole>`, `unit_override: Option<Option<MeshUnitKind>>`, `undo_label: Option<String>` | `ModelMetadataUpdated { model_idx, model_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `ModelOutOfRange` | Zero-Undo no-op when `role` and `unit_override` are unchanged; marks all setups + carryover dependents dirty when changed; records Undo |
| 84 | `TransformModel` | `model_idx: usize`, `transform: ModelTransform`, `undo_label: Option<String>` | `ModelTransformed { model_idx, model_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `ModelOutOfRange`, `InvalidModelTransform`, `NonFiniteCoordinate` | Pre-validates finite translation/rotation and finite positive scale *before* mutating or recording Undo; zero-Undo no-op when unchanged; applies `apply_model_transform` and marks affected ops + carryover dependents dirty |
| 85 | `ReloadModelCad` | `model_idx: usize`, `new_sha256: String`, `new_stored_path: Option<String>`, `allow_needs_repick: bool`, `undo_label: Option<String>` *(via `execute_with_context` with `ctx.primary_cad` + `ctx.reload_topo`)* | `ModelCadReloaded { model_idx, model_id, report: CadReloadReport }` | `ModelOutOfRange`, `MissingCadContext`, `ReloadNeedsRepickRejected` | Executes against a cloned candidate via `rebind_project_to_reloaded_cad(candidate, model_idx, new_doc, topo, ...)` *before* committing; when `!allow_needs_repick && report.needs_repick_count > 0`, returns `Err(ReloadNeedsRepickRejected)` with zero document mutation and zero Undo entries; otherwise commits atomically with one Undo snapshot |

### Domain D8 — `ProjectSession` Lifecycle & Persistence APIs (`crates/chip-project/src/session.rs`)

- `ProjectSession::create_new(spec: NewProjectSpec) -> Result<Self, CommandError>` — validates non-blank name and target machine, builds `ProjectDocument`, applies `apply_machine_defaults(&machine, true)`, sets optional fixed/cylindrical stock without overriding Z-alignment, and returns a clean `ProjectSession`.
- `ProjectSession::from_mesh(...)` / `ProjectSession::from_sample(...)` — canonical constructors for mesh-backed and built-in sample sessions with machine defaults applied.
- `ProjectSession::open_from_path(path)` / `ProjectSession::open_or_chipz(path)` — loads `.chip.toml` or `.chipz` (returning session, resolved dir, and optional `TempExtractGuard`) without front-end `let mut proj` mutation.
- `ProjectSession::save_to_path(&mut self, dest: &Path, old_project_dir: Option<&Path>) -> Result<(), ProjectIoError>` — bumps schema version, runs `sort_tools_deterministically()`, runs unified `normalize_project_paths_for_save(&mut self.doc, old_project_dir, dest.parent())` (covering `models`, sketch `source_asset`, and `SketchFontSource::CustomFile`), and persists deterministically without pushing Undo.
- `ProjectSession::into_parts(self) -> (ProjectDocument, UndoHistory)` — clean ownership extraction for serialization/snapshot tests and tab teardown after `legacy_history_mut()` is deleted.

### Domain D9 — `ProjectSession` Runtime Status & Pipeline APIs (`session.rs` & `dispatcher.rs`)

- `ProjectSession::reconcile_runtime_statuses(&mut self, cache: &ToolpathCache, cad_revision: u64, in_flight_ops: &HashSet<String>)`
- `ProjectSession::dispatch_operations(&mut self, dispatcher: &JobDispatcher, cad_doc: Arc<CadDocument>, cad_revision: u64, cache: &ToolpathCache, only_setup_idx: Option<usize>, only_op_id: Option<&str>) -> usize`
- `ProjectSession::poll_dispatcher_events(&mut self, dispatcher: &JobDispatcher, cache: &mut ToolpathCache, cad_revision: u64) -> Vec<JobEvent>`
- `ProjectSession::generate_blocking_with_parts(&mut self, part_cads: &BTreeMap<String, CadDocument>, project_dir: Option<&Path>, cache: &mut ToolpathCache, cad_revision: u64) -> BatchGenerationReport`
- `ProjectSession::generate_blocking_with_parts_filtered(&mut self, part_cads: &BTreeMap<String, CadDocument>, project_dir: Option<&Path>, cache: &mut ToolpathCache, cad_revision: u64, scope: &GenerationScope) -> BatchGenerationReport`
- `GenerationScope { target_coords: Option<HashSet<(usize, usize)>> }` (`dispatcher.rs`): resolves required upstream Rest Machining coordinates read-only from `doc`, executes only in-scope + dependency operations, and leaves out-of-scope operations' `suppressed` flags and statuses untouched.

---

## Verified `pub(crate)` Encapsulation Lock List (`+9` Helpers in `p58-m5`, `70 -> 79` Total)

| Domain | Helper(s) | Location | Count | Guard Enforcement |
| :-: | :--- | :--- | ---: | :--- |
| **D8** | `apply_model_transform`, `apply_machine_defaults` | `crates/chip-project/src/document.rs` | `2` | `pub(crate)` + `LOCKED_COMMAND_HELPERS` |
| **D8** | `rebind_project_to_reloaded_cad` | `crates/chip-project/src/reload.rs` *(re-export removed from `lib.rs`)* | `1` | `pub(crate)` + `LOCKED_COMMAND_HELPERS` |
| **D8** | `ProjectDocument::sort_tools_deterministically` | `crates/chip-project/src/document.rs` | `1` | Compile-time `pub(crate)` *(excluded from name-based `LOCKED_COMMAND_HELPERS` because `MachineDefinition::sort_tools_deterministically` shares the name)* |
| **D9** | `ToolpathCache::reconcile_project_statuses` | `crates/chip-project/src/cache.rs` | `1` | `pub(crate)` + `LOCKED_COMMAND_HELPERS` |
| **D9** | `JobDispatcher::dispatch_operations`, `JobDispatcher::poll_events` | `crates/chip-project/src/dispatcher.rs` | `2` | `pub(crate)` + `LOCKED_COMMAND_HELPERS` |
| **D9** | `generate_project_blocking`, `generate_project_blocking_in_dir`, `generate_project_blocking_with_parts` *(counted as `2` D9 entry-point groups / `3` functions; re-exports removed from `lib.rs`)* | `crates/chip-project/src/dispatcher.rs` | `2` | `pub(crate)` + `LOCKED_COMMAND_HELPERS` |
| **Total** | **Phase 58 Newly Locked Helpers (`70 -> 79` cumulative)** | `crates/chip-project/src/` | **`+9`** | `0` external references outside `crates/chip-project/` |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.57.0 / a419c78a — Phase 58 planning baseline + 2 new @ignore .feature files [21 scenarios])
 │
 ├── Wave 1 (Core D8 Commands, Persistence, & D9 Runtime Session APIs — 1 Worktree):
 │    └── p58-m1 (crates/chip-project/ ONLY: commands/models.rs + models_tests.rs,
 │                QueryContext::reload_topo, unified normalize_project_paths_for_save,
 │                ProjectSession lifecycle/persistence & D9 runtime APIs, GenerationScope;
 │                retains legacy_*_mut and existing pub helpers temporarily for Wave 2)
 │
 ├── Wave 2 (3 Disjoint Parallel Worktrees after p58-m1 lands):
 │    ├── p58-m2 (crates/chip-gui/ ONLY — migrate all 35 GUI direct sites -> 0;
 │    │           convert model_inspector.rs:22 & gcode_preview.rs:41 to read-only panels;
 │    │           rename tool_tab.rs:112 project_compat -> compat_project_tools;
 │    │           delete ProjectTab::legacy_doc*_mut; leave mcp_bridge/dispatch.rs rollback
 │    │           & ChipCutterApp::project_mut deletion for p58-m5 so chip-bdd builds cleanly)
 │    ├── p58-m3 (crates/chip-cli/ + CLI docs/skill ONLY — migrate all 12 CLI direct sites -> 0;
 │    │           replace generate.rs .suppressed = toggle with GenerationScope; unify
 │    │           project new/add-model/remove-model/save/transform-model/reload-step/
 │    │           generate-sample/validate/simulate/build on ProjectSession; add
 │    │           crates/chip-cli/tests/p58_models_persistence_cli.rs)
 │    └── p58-m4 (crates/chip-mcp/ ONLY — migrate all 13 MCP direct sites -> 0;
 │                delete duplicate normalize_project_paths_for_save; move tool_bundle_manage
 │                to read-only arm; delete legacy_doc_mut() catch-all in executor/mod.rs;
 │                fix project_new/project_models/cad_import_mesh; keep exact 56 core / 65 GUI tools)
 │
 └── Wave 3 (Compile-Time Lockout, Guard Ratchet, BDD Sweep, 4-Driver Parity, & Gate — 1 Worktree):
      └── p58-m5 (migrate 62 app.project_mut() + 17 test legacy_doc_mut() + ~29 legacy_history_mut()
                  -> into_parts() + 5 driver/in_process/ sites; DELETE ProjectSession::legacy_*_mut
                  & ChipCutterApp::project_mut(); delete mcp_bridge/dispatch.rs rollback &
                  "project_models" fallback + add cad_import_mesh(replace_project=true) to
                  is_project_replacement; lock 9 D8+D9 helpers pub(crate) [70 -> 79]; ratchet
                  command_encapsulation_guard.rs to 0/0/0/0 + NON_LIFECYCLE_ALLOWLIST=&[] +
                  .models.{push,remove,insert,retain}( ban; sweep 55 BDD world.project=Some(...)
                  -> world.install_project(...) [169 -> 54 / 96.3%]; wire & untag 21 incoming
                  @ignore scenarios + p58_negative_tests.rs; sync specs & dashboards; full gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files (Strictly Disjoint Per Wave) |
| :--- | :---: | :--- | :--- |
| `p58-m1` | 1 | `phase-58-m1` / `../ChipCutter-wt-p58-m1` | `crates/chip-project/src/{session.rs,document.rs,dispatcher.rs,cache.rs,reload.rs,toml_io.rs,lib.rs}`, `crates/chip-project/src/query/mod.rs`, `crates/chip-project/src/commands/{mod.rs,dispatch.rs,outcome.rs,models.rs,models_tests.rs}` |
| `p58-m2` | 2 | `phase-58-m2` / `../ChipCutter-wt-p58-m2` | `crates/chip-gui/` ONLY (`app/{mod.rs,tabs.rs,pane_behavior.rs}`, `app/loader/{mod.rs,cad_apply.rs}`, `app/headless_api/{io.rs,pipeline.rs,setup_sketch.rs,ui_drive.rs}`, `panels/{model_inspector.rs,gcode_preview.rs,tool_library/tool_tab.rs}`, plus sibling unit tests) — *excludes `app/mcp_bridge/dispatch.rs` rollback deletion & `ChipCutterApp::project_mut()` deletion* |
| `p58-m3` | 2 | `phase-58-m3` / `../ChipCutter-wt-p58-m3` | `crates/chip-cli/` (`commands/{project.rs,transform_model.rs,bundle_reload_tools.rs,generate_sample.rs,generate.rs,validate_sim_build.rs}`, `tests/p58_models_persistence_cli.rs`) + CLI Reference / `skills/chipcutter-cli/` ONLY |
| `p58-m4` | 2 | `phase-58-m4` / `../ChipCutter-wt-p58-m4` | `crates/chip-mcp/` ONLY (`executor/{mod.rs,project_cad.rs,ops_pipeline.rs}`, `catalog/` schema updates preserving exact `56` core / `65` GUI tools) |
| `p58-m5` | 3 | `phase-58-m5` / `../ChipCutter-wt-p58-m5` | `crates/chip-project/src/{session.rs,document.rs,cache.rs,dispatcher.rs,reload.rs,lib.rs}`, `crates/chip-project/tests/{command_encapsulation_guard.rs,project_integration.rs}`, `crates/chip-gui/src/app/{mod.rs,mcp_bridge/dispatch.rs}` + `chip-gui` tests, `behavior/project/{model_management_and_reload_command_parity.feature,persistence_and_filtered_generation_parity.feature}`, `crates/chip-bdd/` (`driver/`, `steps/`, `p58_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{01,02,05,08,09,10,12,13}` |

---

## Verified File-Size Headroom (`<= 2,500` LOC Ceiling, `HEAD = a419c78a`)

| File | Current LOC (`a419c78a`) | Projected LOC | Structural Notes |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/app/mod.rs` | `2,156` | `< 2,150` | Net shrink after removing `RemoveModel` boilerplate & `project_mut()` |
| `crates/chip-gui/src/app/pane_behavior.rs` | `1,943` | `~1,945` | Handles typed `ModelInspectorAction` / `GCodeUiAction` via `doc_session` |
| `crates/chip-project/src/dispatcher.rs` | `1,891` | `~1,940` | Adds `GenerationScope` read-only filter (`p58-m1`) |
| `crates/chip-project/src/document.rs` | `1,876` | `~1,880` | Locks `apply_model_transform`, `apply_machine_defaults`, `sort_tools_deterministically` (`p58-m5`) |
| `crates/chip-gui/src/app/tabs.rs` | `1,710` | `< 1,700` | Net shrink after deleting `ProjectTab::legacy_doc*_mut` (`p58-m2`) |
| `crates/chip-mcp/src/executor/ops_pipeline.rs` | `1,594` | `~1,590` | Routes runtime generation/status through `ProjectSession` (`p58-m4`) |
| `crates/chip-project/src/cache.rs` | `1,488` | `~1,490` | Locks `reconcile_project_statuses` `pub(crate)` (`p58-m5`) |
| `crates/chip-cli/src/commands/validate_sim_build.rs` | `1,429` | `~1,425` | Migrates `3` D9 direct sites onto `ProjectSession` (`p58-m3`) |
| `crates/chip-gui/src/app/loader/mod.rs` | `1,393` | `~1,365` | Deletes duplicate path normalization in favor of `save_to_path` (`p58-m2`) |
| `crates/chip-gui/src/panels/gcode_preview.rs` | `1,294` | `~1,295` | Converts `GCodePanelCtx` to read-only `&'a ProjectDocument` (`p58-m2`) |
| `crates/chip-mcp/src/executor/mod.rs` | `1,225` | `~1,190` | Deletes `legacy_doc_mut()` catch-all block (`p58-m4`) |
| `crates/chip-cli/src/commands/project.rs` | `1,197` | `~1,170` | Routes `new`, `add-model`, `remove-model`, `save` onto `ProjectSession` (`p58-m3`) |
| `crates/chip-gui/src/panels/model_inspector.rs` | `1,099` | `~1,130` | Converts `ModelInspectorCtx` to read-only `&'a ProjectDocument` + typed actions (`p58-m2`) |
| `crates/chip-mcp/src/executor/project_cad.rs` | `961` | `~920` | Deletes duplicate `normalize_project_paths_for_save` & manual model CRUD (`p58-m4`) |
| `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` | `532` | `~475` | Deletes `before_snapshot` rollback & `"project_models"` fallback (`p58-m5`) |
| `crates/chip-project/src/session.rs` | `177` | `~325` | Adds D8 lifecycle/persistence & D9 runtime methods; deletes `legacy_*_mut` in `p58-m5` |

---

## Incoming `@ignore` BDD Scenario Inventory (`21` Expanded Scenarios Across `2` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 58 planning baseline, follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using CNC Machinist vocabulary, monotonic `Given* -> When+ -> Then+` structure, single-target `When`, atomic current-state `Then` (zero `"while"` clauses), independent randomized variables where ranges overlap, separated positive/negative and standalone Undo scenarios, and pass `18 / 18` `honesty_guards` at `0` allowlists and `4 / 4` behavior meta audits:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/project/model_management_and_reload_command_parity.feature`](../../behavior/project/model_management_and_reload_command_parity.feature) | CNC Machinist | 9 | `13` | `p58-m1`–`p58-m4`, wired & untagged in `p58-m5` |
| [`behavior/project/persistence_and_filtered_generation_parity.feature`](../../behavior/project/persistence_and_filtered_generation_parity.feature) | CNC Machinist | 6 | `8` | `p58-m1`–`p58-m4`, wired & untagged in `p58-m5` |
| **Total** | | **15** | **`21`** | All untagged to `0` `@ignore` in `p58-m5` |

---

## Milestones

### Milestone p58-m1 — D8 Models/Persistence Commands & D9 Runtime Session Core ([`001-models-persistence-and-runtime-session-core.md`](001-models-persistence-and-runtime-session-core.md))
- Implement `6` D8 `ProjectCommand` variants (`commands/models.rs` + `models_tests.rs`, `79 -> 85`), `QueryContext::reload_topo`, unified `normalize_project_paths_for_save`, `ProjectSession` lifecycle/persistence APIs (`create_new`, `from_mesh`, `from_sample`, `open_from_path`, `open_or_chipz`, `save_to_path`, `into_parts`), D9 runtime-status APIs (`reconcile_runtime_statuses`, `dispatch_operations`, `poll_dispatcher_events`, `generate_blocking_with_parts[_filtered]`), and read-only `GenerationScope` in `dispatcher.rs`, while temporarily retaining `legacy_*_mut` and existing `pub` helpers through Wave 2.

### Milestone p58-m2 — Desktop GUI Models, Runtime Pipeline, & Read-Only Panel Lockout ([`002-gui-models-runtime-and-panel-lockout.md`](002-gui-models-runtime-and-panel-lockout.md))
- Migrate all `35` GUI direct sites (`13` D8 + `21` D9 + `1` `tool_tab.rs:112` rename), convert `model_inspector.rs:22` and `gcode_preview.rs:41` to read-only `&'a ProjectDocument` panels emitting typed actions, delete `ProjectTab::legacy_doc*_mut`, and add sibling GUI command unit tests (deferring `mcp_bridge/dispatch.rs` rollback removal and `ChipCutterApp::project_mut()` deletion to `p58-m5` so `chip-bdd` builds cleanly through Wave 2).

### Milestone p58-m3 — CLI Models, Persistence, & Read-Only Filtered Generation ([`003-cli-models-persistence-and-filtered-generate.md`](003-cli-models-persistence-and-filtered-generate.md))
- Migrate all `12` CLI direct sites to **`0`** (`8` D8 + `4` D9), replacing `generate.rs`'s temporary `op.suppressed =` mutation with `GenerationScope`, unifying `project new|add-model|remove-model|save`, `transform-model`, `reload-step`, `generate-sample`, `validate`, `simulate`, and `build` on `ProjectSession`, and adding `crates/chip-cli/tests/p58_models_persistence_cli.rs`.

### Milestone p58-m4 — MCP Models, Persistence, & Runtime Pipeline Lockout ([`004-mcp-models-persistence-and-pipeline-lockout.md`](004-mcp-models-persistence-and-pipeline-lockout.md))
- Migrate all `13` MCP direct sites to **`0`** (`8` D8 + `5` D9), delete duplicate `normalize_project_paths_for_save`, move `tool_bundle_manage` to the read-only dispatch arm, delete the `legacy_doc_mut()` catch-all block in `executor/mod.rs`, fix `project_new`/`project_models`/`cad_import_mesh` bugs while preserving exact `56` core / `65` GUI tools, and add MCP unit tests.

### Milestone p58-m5 — Compile-Time Lockout, Guard Ratchet, BDD Parity, & Convergence Gate ([`005-compile-time-lockout-bdd-parity-and-gate.md`](005-compile-time-lockout-bdd-parity-and-gate.md))
- Migrate all remaining test/driver escape hatches (`62` `app.project_mut()`, `17` unit-test `legacy_doc_mut()`, `~29` `legacy_history_mut()` -> `into_parts()`, `5` `driver/in_process/`), **permanently delete** `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}` and `ChipCutterApp::project_mut()`, delete `mcp_bridge/dispatch.rs` rollback and `"project_models"` fallback while adding `cad_import_mesh(replace_project=true)` to `is_project_replacement`, lock `9` D8+D9 helpers `pub(crate)` (`70 -> 79`), ratchet `command_encapsulation_guard.rs` to `0 / 0 / 0 / 0` with `NON_LIFECYCLE_ALLOWLIST = &[]` and `.models.{push,remove,insert,retain}(` ban, sweep `55` BDD `world.project = Some(...)` sites onto `world.install_project(...)` (`169 -> 54` / `96.3%`), wire and untag all `21` incoming `@ignore` scenarios across all 4 drivers with `crates/chip-bdd/src/p58_negative_tests.rs`, sync `specs/{01,02,05,08,09,10,12,13}` and progression dashboards, and pass the single-pass verification gate.

---

## Phase Exit Criteria

- [x] `ProjectSession` serves all `85` serde-serializable `ProjectCommand` variants (`79` existing + `6` D8 model/reload commands using `QueryContext::reload_topo`), canonical lifecycle/persistence APIs (`create_new`, `from_mesh`, `from_sample`, `open_from_path`, `open_or_chipz`, `save_to_path` with unified `normalize_project_paths_for_save`, `into_parts`), and D9 runtime-status/generation APIs (`reconcile_runtime_statuses`, `dispatch_operations`, `poll_dispatcher_events`, `generate_blocking_with_parts[_filtered]` with read-only `GenerationScope`) (`p58-m1`).
- [x] All `60` front-end direct sites (`35` GUI, `12` CLI, `13` MCP) drop to **`0 / 0 / 0`** (`100.0%` front-end encapsulation), `model_inspector.rs` and `gcode_preview.rs` accept read-only `&'a ProjectDocument`, every audited D8/D9 cross-surface bug is fixed, and MCP preserves exact `56` core / `65` GUI tools (`p58-m2`, `p58-m3`, `p58-m4`).
- [x] `ProjectSession::{legacy_doc_mut, legacy_doc_and_history_mut, legacy_history_mut}`, `ProjectTab::legacy_doc*_mut`, `ChipCutterApp::project_mut()`, and `mcp_bridge/dispatch.rs`'s rollback hack and `"project_models"` blanket-dirty fallback are permanently deleted; `9` D8+D9 helpers are locked `pub(crate)` (`70 -> 79`); `command_encapsulation_guard.rs` enforces `0 / 0 / 0 / 0` ceilings across GUI/CLI/MCP, `NON_LIFECYCLE_ALLOWLIST = &[]`, and production `.models.{push,remove,insert,retain}(` bans; and all BDD `world.project = Some(...)` sites use `world.install_project(...)` (`169 -> 54` direct sites / `96.2%` routed) (`p58-m5`).
- [x] All `21` incoming Phase 58 `@ignore` scenarios across `model_management_and_reload_command_parity.feature` (`13`) and `persistence_and_filtered_generation_parity.feature` (`8`) are wired and untagged across all 4 drivers (`1,590` Active scenarios across `161` `.feature` files; `4,630/4,630` per seed = `13,890/13,890` over 3 seeds; `0` edits to all `159` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by deterministic negative-assertion verifiers in `crates/chip-bdd/src/p58_negative_tests.rs` and `18 / 18` `honesty_guards` at `0` allowlists (`p58-m5`).
- [x] Streamlined single-pass verification gate passes (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `5/5` `command_encapsulation_guard`, deduplicated workspace tests, `416/416` `chip-bdd` unit / `4/4` meta / `18/18` `honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.07% L / 60.48% B`; `All 20: 80.12% L / 60.35% B`; `14/20 >= 80.0%`], `--seed-offset 1 --seeds 2` 4-driver sweep, progression + step-graph `--check`, `104/104` Python unit suite), with `0` production `.rs` files `> 2,500` LOC, `0` new external crates, and synchronized `specs/{01,02,05,08,09,10,12,13}` (`p58-m5`).
