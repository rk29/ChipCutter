[Phase 53 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p53-m1 — `ProjectSession` & Setup/Operation Lifecycle Commands

**Wave:** 1 *(Foundation — lands first on the Phase 53 branch before Wave 2 fans out into 3 parallel worktrees)*
**Branch / Worktree:** `phase-53-m1` / `../ChipCutter-wt-p53-m1`

---

## 1. Goal

Introduce the foundational **Command-Based Core Architecture** boundary in `chip-project`: a `ProjectSession` struct privately owning `ProjectDocument` and `UndoHistory`, together with the first `10` typed `ProjectCommand` variants covering the complete **Setup & Operation Lifecycle**, typed `CommandOutcome` and `CommandError` types, atomic Undo/Redo, centralized unused WCS offset allocation, carryover cleanup, Rest Machining dependency invalidation, and a clearly demarcated transitional `legacy_doc_mut()` escape hatch for unmigrated domains.

---

## 2. Scope & Ownership

- **Crates & Files Owned:**
  - `crates/chip-project/src/session.rs` *(NEW, target `< 750` LOC including unit tests)*:
    - **`ProjectSession`:**
      - Private fields: `doc: ProjectDocument`, `history: UndoHistory`.
      - Constructors & replacement helpers:
        - `ProjectSession::new(doc: ProjectDocument) -> Self` (default `100`-step `UndoHistory`)
        - `ProjectSession::with_history_depth(doc: ProjectDocument, max_depth: usize) -> Self`
        - `ProjectSession::from_parts(doc: ProjectDocument, history: UndoHistory) -> Self`
        - `ProjectSession::into_document(self) -> ProjectDocument` (for one-shot CLI save/export paths)
        - `ProjectSession::replace_document(&mut self, doc: ProjectDocument)` (clears Undo/Redo history atomically on project open/new/sample load)
      - Read-only accessors (zero mutation capability):
        - `doc(&self) -> &ProjectDocument`
        - `can_undo(&self) -> bool`, `can_redo(&self) -> bool`
        - `undo_len(&self) -> usize`, `redo_len(&self) -> usize`
        - `peek_undo_label(&self) -> Option<&str>`, `peek_redo_label(&self) -> Option<&str>`
      - History operations:
        - `undo(&mut self) -> Option<String>`
        - `redo(&mut self) -> Option<String>`
        - `clear_history(&mut self)`
      - Command dispatcher:
        - `execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError>`
        - Guarantees **transactional atomicity**: all validation checks run *before* `history.record_before_edit(...)` or any document mutation, so a failed command leaves both `self.doc` and `self.history` bit-for-bit unchanged.
        - Guarantees **zero spurious Undo snapshots** on true no-op commands (e.g., `ReorderSetup` / `ReorderOperation` to the same slot, `RenameSetup` with identical trimmed name, `SetOperationSuppressed` with identical boolean state).
      - Audited transitional bridge (for domains unmigrated in Slice 1, ratcheted by `p53-m5`'s guard):
        - `legacy_doc_mut(&mut self) -> &mut ProjectDocument`
        - `legacy_history_mut(&mut self) -> &mut UndoHistory`
        - `legacy_doc_and_history_mut(&mut self) -> (&mut ProjectDocument, &mut UndoHistory)` (needed so legacy egui panels borrowing both `&mut ProjectDocument` and `&mut UndoHistory` simultaneously compile cleanly during the piecewise transition).
    - **`ProjectCommand` (`#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]`):**
      1. `AddSetup { name: Option<String>, work_offset: Option<WorkOffsetSlot> }`
      2. `DuplicateSetup { setup_idx: usize, name: Option<String> }`
      3. `RemoveSetup { setup_idx: usize }`
      4. `ReorderSetup { from_idx: usize, to_slot: usize }`
      5. `RenameSetup { setup_idx: usize, name: String }`
      6. `AddOperation { setup_idx: usize, kind: OperationKind, adaptive_2d: bool, name: Option<String>, #[serde(default, skip_serializing_if = "Option::is_none")] tool_library: Option<ToolLibrary> }`
      7. `DuplicateOperation { setup_idx: usize, op_idx: usize, name: Option<String> }`
      8. `RemoveOperation { setup_idx: usize, op_idx: usize }`
      9. `ReorderOperation { setup_idx: usize, from_idx: usize, to_slot: usize }`
      10. `SetOperationSuppressed { setup_idx: usize, op_idx: usize, suppressed: bool }`
    - **`CommandOutcome` (`#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]`):**
      - Returns structured post-mutation indices, assigned IDs, assigned `WorkOffsetSlot` (for `AddSetup` / `DuplicateSetup`), `changed: bool` (for potentially no-op commands), `cleared_carryover_setup_ids` (for `RemoveSetup`), `invalidated_setup_ids` (for `ReorderSetup`), and `invalidated_op_ids` (for operation lifecycle commands affecting Rest Machining dependents).
    - **`CommandError` (`#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]`):**
      - `SetupOutOfRange { setup_idx: usize, setup_count: usize }`
      - `OperationOutOfRange { setup_idx: usize, op_idx: usize, op_count: usize }`
      - `SlotOutOfRange { slot: usize, max_slot: usize }`
      - `LastSetupCannotBeRemoved` (canonical message: `"cannot remove the last remaining setup in a project"` matching existing CLI/MCP contracts)
      - `EmptyName { entity: &'static str }` (canonical message: `"setup name must not be empty"` / `"operation name must not be empty"`)
  - `crates/chip-project/src/mutations.rs` (`1,963` LOC):
    - Add an internal helper `next_unused_work_offset_slot(project: &ProjectDocument) -> WorkOffsetSlot` scanning `[G54, G55, G56, G57, G58, G59]` in order and returning the first slot not used by any existing setup (falling back to `G59` if all 6 standard slots are already occupied).
    - Update `add_setup_in_project` and `duplicate_setup_in_project` to allocate unused work offset slots via `next_unused_work_offset_slot` (fixing both post-deletion WCS collisions and duplicate-setup `G54` cloning!).
    - Add internal `remove_setup_in_project` (returning removed setup metadata + list of setups whose `carryover_from_setup_id` was cleared and marked `Dirty`).
    - **Wave 2 Parallelism Rule:** Keep the existing `8` helper functions (`add_setup_in_project`, `duplicate_setup_in_project`, `move_setup_to_slot_in_project`, `create_default_operation_in_setup`, `create_adaptive_2d_operation_in_setup`, `duplicate_operation_in_setup`, `delete_operation_in_setup`, `move_operation_to_slot`) **`pub`** during Wave 1 and Wave 2 so `p53-m2`, `p53-m3`, and `p53-m4` can migrate independently in parallel without breaking each other's builds. `p53-m5` flips all `8` to `pub(crate)`.
  - `crates/chip-project/src/lib.rs` (`111` LOC):
    - Declare `pub(crate) mod session;` and re-export `pub use session::{CommandError, CommandOutcome, ProjectCommand, ProjectSession};`.

- **Exhaustive Unit Tests in `crates/chip-project/src/session.rs` (`#[cfg(test)]`):**
  1. All 10 `ProjectCommand` variants happy-path execution, structured `CommandOutcome` verification, and deterministic `serde_json` round-trip of `ProjectCommand` and `CommandOutcome`.
  2. Sequential `AddSetup` and `DuplicateSetup` allocate unique non-colliding `G54 -> G55 -> G56 -> ...` slots even across interleaved removals and explicit `work_offset` overrides.
  3. `RemoveSetup` clears downstream `carryover_from_setup_id` references and marks downstream setup operations `Dirty`; rejects removing the last setup and out-of-range setup index without mutating `doc` or pushing Undo history.
  4. `ReorderSetup` marks carryover-dependent setups `Dirty` when upstream ordering changes, leaves independent setups `Clean`, and treats adjacent no-op slots (`from_idx` / `from_idx + 1`) as zero-Undo no-ops.
  5. `RenameSetup` trims whitespace, rejects empty/whitespace-only names with `CommandError::EmptyName` without mutating `doc` or `history`, treats identical names as zero-Undo no-ops, and preserves `OperationStatus::Clean` on existing operations.
  6. `AddOperation` (standard and `adaptive_2d: true`) embeds the first compatible cutter from `doc.tools` then `tool_library` with material-matched preset selection, rejects blank explicit names, and propagates Rest dirty state.
  7. `DuplicateOperation`, `RemoveOperation`, `ReorderOperation`, and `SetOperationSuppressed` each propagate `OperationStatus::Dirty` to downstream `FromPrecedingOperations` Rest Machining operations and report exact `invalidated_op_ids`; out-of-range indices leave `doc` and `history` untouched.
  8. `undo()` and `redo()` round-trips for every mutating command verify exact prior document restoration, branching-edit Redo clearing, and accurate `undo_len()` / `redo_len()` / `peek_undo_label()` reporting.

- **New Dependencies:** None (`0` new external crates; `serde`, `thiserror`, `chip-cam`, `chip-tools` are already workspace dependencies of `chip-project`).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
wc -l crates/chip-project/src/session.rs crates/chip-project/src/mutations.rs crates/chip-project/src/lib.rs
```
