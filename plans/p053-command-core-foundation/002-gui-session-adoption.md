[Phase 53 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p53-m2 — Desktop GUI `ProjectSession` Adoption

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p53-m3` and `p53-m4` after `p53-m1` lands; owns `crates/chip-gui/` exclusively)*
**Branch / Worktree:** `phase-53-m2` / `../ChipCutter-wt-p53-m2`

---

## 1. Goal

Replace the separate `project: ProjectDocument` and `history: UndoHistory` fields inside `ProjectTab` (`crates/chip-gui/src/app/tabs.rs`) with a single `doc_session: ProjectSession`, migrate all **10 Setup & Operation Lifecycle** GUI paths (Project Browser, Command Palette / keyboard shortcuts, Setup Inspector header rename, headless API, and `Ctrl+Z` / `Ctrl+Y` Undo/Redo) onto `ProjectSession::execute`, `undo()`, and `redo()`, and funnel all unmigrated GUI panels through explicit `legacy_doc_mut()` / `legacy_doc_and_history_mut()` calls so every remaining direct-mutation site is visibly tagged for subsequent phases and mechanically countable by `p53-m5`'s ratchet guard.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-gui/` ONLY):**
  - `crates/chip-gui/src/app/tabs.rs` (`1,443` LOC):
    - Replace `pub(crate) project: ProjectDocument` and `pub(crate) history: UndoHistory` on `ProjectTab` with `pub(crate) doc_session: ProjectSession` (keeping `pub(crate) session: TabSessionState` unchanged to avoid touching `204` unrelated file/bundle-session references).
    - Update `ProjectTab::project(&self) -> &ProjectDocument` to return `self.doc_session.doc()`.
    - Update `ProjectTab::is_dirty(&self) -> bool` to compare `self.session.clean_undo_len != Some(self.doc_session.undo_len())`.
    - Add concise helpers on `ProjectTab`:
      - `execute_command(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError>`
      - `undo_len(&self) -> usize` / `redo_len(&self) -> usize`
      - `legacy_doc_mut(&mut self) -> &mut ProjectDocument`
      - `legacy_doc_and_history_mut(&mut self) -> (&mut ProjectDocument, &mut UndoHistory)`
  - `crates/chip-gui/src/app/mod.rs` (`2,128` LOC — keep strictly `< 2,200` LOC):
    - Update `perform_undo` (`L1816`) and `perform_redo` (`L1846`) to call `tab.doc_session.undo()` and `tab.doc_session.redo()`.
    - Update read-only callers to `tab.project()` (`tab.doc_session.doc()`) and unmigrated mutators to `tab.legacy_doc_mut()` / `tab.legacy_doc_and_history_mut()`.
    - Replace document-open/new/sample-load resets with `tab.doc_session.replace_document(...)`.
  - `crates/chip-gui/src/app/commands.rs` (`614` LOC):
    - Migrate all 7 setup/operation lifecycle handlers onto `tab.doc_session.execute(...)`:
      - `CommandId::NewSetup` (`L257–L272`): replace hardcoded `WorkOffsetSlot::G55` push with `ProjectCommand::AddSetup { name: None, work_offset: None }`.
      - `add_standard_operation` (`L180–L206`), `create_new_adaptive_operation` (`L123–L178`), and `create_new_vcarve_operation` (`L481–L537`): eliminate hand-rolled `Operation::new*` duplication and execute `ProjectCommand::AddOperation { setup_idx, kind, adaptive_2d, name: None, tool_library: Some(ordered_tools) }`.
      - `duplicate_focused_operation` (`L21–L40`): execute `ProjectCommand::DuplicateOperation`.
      - `move_focused_operation` (`L42–L70`): execute `ProjectCommand::ReorderOperation`.
      - `delete_focused_item` (`L72–L95` operation branch): execute `ProjectCommand::RemoveOperation`.
  - `crates/chip-gui/src/panels/browser/{mod.rs,actions.rs,drag_reorder.rs,tests.rs}` (`1,041` / `230` / `192` / `830` LOC):
    - Update `CamBrowserCtx<'a>` to accept `pub doc_session: &'a mut ProjectSession` (replacing separate `project: &'a mut ProjectDocument` + `history: &'a mut UndoHistory`).
    - Route all 10 deferred Setup & Operation Lifecycle mutations in `browser/mod.rs`, `browser/actions.rs`, and `browser/drag_reorder.rs` through `doc_session.execute(ProjectCommand::...)`:
      - `add_new_setup` -> `ProjectCommand::AddSetup`
      - `pending.setup_duplicate` -> `ProjectCommand::DuplicateSetup`
      - `pending.setup_delete` -> `ProjectCommand::RemoveSetup`
      - `move_setup_to_slot` -> `ProjectCommand::ReorderSetup` (preserving `active_setup_idx` and `InspectorFocus` remapping via `remap_index_after_slot_move`)
      - `apply_inline_rename_commit` (`TreeNodeKey::Setup`) -> `ProjectCommand::RenameSetup` (surfacing a non-blocking log/status message and retaining original name when a blank name is rejected)
      - `pending.setup_add_op` -> `ProjectCommand::AddOperation`
      - `pending.op_duplicate` -> `ProjectCommand::DuplicateOperation`
      - `pending.op_delete` -> `ProjectCommand::RemoveOperation`
      - `pending.op_move_slot` -> `ProjectCommand::ReorderOperation`
      - `pending.op_toggle_suppress` -> `ProjectCommand::SetOperationSuppressed` (closing the `mark_ops_dirty_with_rest` gap)
    - Remove the re-exports of the 8 lifecycle helpers from `browser/actions.rs` (`L10–L13`), `browser/drag_reorder.rs` (`L10`), and `browser/mod.rs` (`L33–L38`) so zero internal GUI modules can accidentally import them.
    - Update `browser/tests.rs` (`L389–L405`, `L529`) to exercise `ProjectSession::execute(...)`.
  - `crates/chip-gui/src/panels/setup_inspector/mod.rs` (`1,045` LOC):
    - Update Setup Name editing (`L227–L237`, `L757–L768`) to commit non-empty renames through `ProjectCommand::RenameSetup` (and revert the text draft + display an inline validation notice if the user enters a blank/whitespace name rather than persisting an empty setup title).
  - `crates/chip-gui/src/app/headless_api/{mod.rs,pipeline.rs,setup_sketch.rs,ui_drive.rs,io.rs}` & `crates/chip-gui/src/app/mcp_bridge/{dispatch.rs,gui_tools.rs,jobs.rs}`:
    - Route `suppress_operation_headless` (`setup_sketch.rs:279–294`) through `ProjectCommand::SetOperationSuppressed` (fixing the missing Rest Machining invalidation bug!).
    - Route `undo_headless` (`setup_sketch.rs:332–348`) through `tab.doc_session.undo()`.
    - Route operation reorder in `pipeline.rs:931` through `ProjectCommand::ReorderOperation`.
    - Update `mcp_bridge/dispatch.rs`, `mcp_bridge/gui_tools.rs`, `mcp_bridge/jobs.rs`, and `headless_api/` accessors to read via `tab.project()` and `tab.doc_session.undo_len()`/`redo_len()`, calling the Wave 2 `McpSessionExecutor::execute_tool(tab.legacy_doc_mut(), ...)` shim until `p53-m5` converges the bridge onto `execute_tool_in_session`.
    - Update remaining unmigrated GUI panels/tests (`pane_behavior.rs`, `modals.rs`, `loader/`, etc.) cleanly to borrow `tab.project()` for read-only views or `tab.legacy_doc_and_history_mut()` for unmigrated write panels.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-cli`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
wc -l crates/chip-gui/src/app/{mod.rs,tabs.rs,commands.rs} crates/chip-gui/src/panels/browser/{mod.rs,actions.rs,drag_reorder.rs,tests.rs} crates/chip-gui/src/panels/setup_inspector/mod.rs
```
