[Phase 58 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p58-m2 — Desktop GUI Models, Runtime Pipeline, & Read-Only Panel Lockout

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p58-m3` and `p58-m4` after `p58-m1` lands; owns `crates/chip-gui/` exclusively, deferring `mcp_bridge/dispatch.rs` rollback removal & `ChipCutterApp::project_mut()` deletion to `p58-m5`)*
**Branch / Worktree:** `phase-58-m2` / `../ChipCutter-wt-p58-m2`

---

## 1. Goal

Migrate all **`35` production GUI direct mutation sites** (`13` D8 + `21` D9 + `1` false-positive `let mut project_compat` rename) onto `ProjectSession`, convert the two hidden `&'a mut ProjectDocument` panel structs (`model_inspector.rs:22`, `gcode_preview.rs:41`) to read-only `&'a ProjectDocument` panels emitting typed actions, and delete `ProjectTab::legacy_doc_mut` and `ProjectTab::legacy_doc_and_history_mut`. Keep `ChipCutterApp::project_mut()` (for `chip-bdd` GUI driver compilation until Wave 3) and `app/mcp_bridge/dispatch.rs` rollback removal deferred to `p58-m5` so all three Wave 2 worktrees remain strictly disjoint.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-gui/` ONLY, excluding `app/mcp_bridge/dispatch.rs` rollback cleanup & `ChipCutterApp::project_mut()` deletion):**
  - **Convert Hidden `&'a mut ProjectDocument` Panels to Read-Only (`2` panels):**
    - `crates/chip-gui/src/panels/model_inspector.rs` (`1,099` -> `~1,130` LOC):
      - Change `ModelInspectorCtx<'a>` from `project: &'a mut ProjectDocument` + `history: &'a mut UndoHistory` to read-only `project: &'a ProjectDocument`.
      - Emit typed `ModelInspectorAction` values (e.g., `UpdateMetadata { model_idx, role, unit_override }`, `Transform { model_idx, transform }`, `OpenActiveSetup`, `ReloadMesh`, `FitCamera`) handled in `app/pane_behavior.rs` through `tab.doc_session.execute_with_context(...)`.
    - `crates/chip-gui/src/panels/gcode_preview.rs` (`1,294` LOC):
      - Change `GCodePanelCtx<'a>` from `project: &'a mut ProjectDocument` + `history: &'a mut UndoHistory` to read-only `project: &'a ProjectDocument`.
      - Emit `GCodeUiAction::SetSetupPostProfile { setup_idx, profile_id }` handled in `app/pane_behavior.rs` through `ProjectCommand::SetSetupPostProfile`.
  - **Domain D8 — Models, Reload, & Save/Load (`13` counted GUI sites, excluding `mcp_bridge/dispatch.rs:248,352` handled in `p58-m5`):**
    - `crates/chip-gui/src/app/mod.rs` (`2,156` -> `< 2,150` LOC, `L1580`): Route model deletion through `ProjectCommand::RemoveModel`, fixing the missed `part_patterns` cleanup.
    - `crates/chip-gui/src/app/pane_behavior.rs` (`1,943` LOC, `L1342, 1815`): Pass read-only `tab.project()` into `show_model_inspector` and `GCodePreviewPanelState::show_ui`, dispatching returned typed actions via `tab.doc_session.execute_with_context(...)`.
    - `crates/chip-gui/src/app/loader/cad_apply.rs` (`772` LOC, `L330, 339, 361, 624`): Route primary part replacement, auxiliary model addition, metadata/unit updates, and associative CAD reload through `ReplacePrimaryPartModel`, `AddModel`, `UpdateModelMetadata`, and `ReloadModelCad` (passing `QueryContext::with_reload_topo`).
    - `crates/chip-gui/src/app/loader/mod.rs` (`1,393` -> `~1,365` LOC, `L416`): Replace local save-path rewriting with `tab.doc_session.save_to_path(&dest, old_dir)` (fixing dropped `SketchFontSource::CustomFile` paths and broken relative paths on Save As).
    - `crates/chip-gui/src/app/headless_api/io.rs` (`L260, 356, 663`): Route `apply_model_transform_headless`, model reload, and save/open hooks through `TransformModel`, `ReloadModelCad`, and `ProjectSession::{save_to_path, open_from_path, open_or_chipz}`.
  - **Domain D9 — Runtime Pipeline & Status Reconciliation (`21` counted GUI sites, excluding `mcp_bridge/dispatch.rs:346` handled in `p58-m5`):**
    - `crates/chip-gui/src/app/tabs.rs` (`1,710` -> `< 1,700` LOC, `L332–341` [6 sites]): Delete `ProjectTab::legacy_doc_mut` and `ProjectTab::legacy_doc_and_history_mut` (plus `ProjectTab::legacy_history_mut` once unused inside `chip-gui`), and use `ProjectSession::create_new` / `from_mesh` / `from_sample` for tab bootstrap.
    - `crates/chip-gui/src/app/mod.rs` (`L996, 997, 1480, 1858, 1890`): Route dispatcher polling, operation dispatch, and cache status reconciliation through `tab.doc_session.{poll_dispatcher_events, dispatch_operations, reconcile_runtime_statuses}`.
    - `crates/chip-gui/src/app/loader/{cad_apply.rs:596, mod.rs:839}`: Route post-load runtime status reconciliation through `tab.doc_session.reconcile_runtime_statuses(...)`.
    - `crates/chip-gui/src/app/headless_api/{pipeline.rs:804,825,833,871,884, setup_sketch.rs:145, ui_drive.rs:857}`: Route headless blocking/async generation, polling, and runtime status reconciliation through `tab.doc_session.{reconcile_runtime_statuses, dispatch_operations, poll_dispatcher_events, generate_blocking_with_parts}`.
  - **False-Positive Rename (`1` site):**
    - `crates/chip-gui/src/panels/tool_library/tool_tab.rs:112`: Rename local variable `let mut project_compat` to `let mut compat_project_tools` so `let mut proj` substring scanning has zero false positives.
  - **Dedicated Sibling GUI Unit Tests (`crates/chip-gui/src/panels/model_inspector_command_tests.rs` *NEW*):**
    - Verify read-only `show_model_inspector` emits typed `UpdateMetadata` / `Transform` actions applied via `ProjectSession` with atomic Undo/Redo.
    - Verify read-only `GCodePreviewPanelState` emits `SetSetupPostProfile` applied via `ProjectCommand::SetSetupPostProfile`.
    - Verify GUI `RemoveModel` prunes `part_placements`, `FixtureKind::ImportedModel`, and `part_patterns` and restores all three on Undo.
    - Verify Save As via `save_to_path` normalizes model paths, sketch `source_asset`, and custom `.ttf` font paths without pushing Undo.
    - Verify multi-frame headless `egui` layout stability (`<= 1.0 px` drift over 8–10 frames) for any touched inspector or modal.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-cli`, `chip-mcp`, or `chip-bdd`. Leave `mcp_bridge/dispatch.rs` rollback/fallback cleanup and `ChipCutterApp::project_mut()` deletion to `p58-m5`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
wc -l crates/chip-gui/src/app/{mod.rs,tabs.rs,pane_behavior.rs,loader/mod.rs,loader/cad_apply.rs} \
  crates/chip-gui/src/panels/{model_inspector.rs,gcode_preview.rs} \
  crates/chip-gui/src/app/headless_api/{io.rs,pipeline.rs,setup_sketch.rs,ui_drive.rs}
```
