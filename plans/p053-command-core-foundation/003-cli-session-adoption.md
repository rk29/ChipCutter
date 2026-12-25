[Phase 53 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p53-m3 — CLI `ProjectSession` Adoption & `setup rename` Parity

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p53-m2` and `p53-m4` after `p53-m1` lands; owns `crates/chip-cli/` and generated CLI docs/skill exclusively)*
**Branch / Worktree:** `phase-53-m3` / `../ChipCutter-wt-p53-m3`

---

## 1. Goal

Route all **10 Setup & Operation Lifecycle** subcommands in `chip-cli` through `ProjectSession::execute(ProjectCommand)`—eliminating duplicated setup removal carryover cleanup, WCS slot assignment, and operation suppression Rest Machining invalidation—and close the last CLI/GUI/MCP setup-lifecycle parity gap by adding `chipcutter setup rename` (`SetupCommands::Rename`) with full text/JSON output, CLI Reference, and Agent Skill parity.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-cli/` + CLI Reference / Agent Skill ONLY):**
  - `crates/chip-cli/src/commands/setup/args.rs` (`729` LOC) & `crates/chip-cli/src/commands/setup/mod.rs` (`97` LOC):
    - Add `SetupCommands::Rename(Box<SetupRenameArgs>)` (`chipcutter setup rename <project> --setup <sel> --name <new_name> [-o <output>] [--json]`).
    - Wire `SetupCommands::Rename(args) => run_setup_rename(*args)` in `dispatch_setup`.
  - `crates/chip-cli/src/commands/setup/crud.rs` (`262` LOC):
    - Migrate all 5 setup lifecycle handlers to load into `ProjectSession::new(proj)`, execute the canonical `ProjectCommand`, and persist `session.into_document()`:
      - `run_setup_add`: validate `--id` (non-empty & unique) and parse optional `--wcs-slot`, execute `ProjectCommand::AddSetup { name, work_offset }`, apply optional `--id` / `--post` overrides on the newly created setup, and emit identical text & JSON schemas.
      - `run_setup_duplicate`: resolve `src_idx`, execute `ProjectCommand::DuplicateSetup { setup_idx: src_idx, name: args.name }`, emit identical text & JSON schemas (now with unique non-colliding `wcs_slot` parity!).
      - `run_setup_remove`: resolve `idx`, execute `ProjectCommand::RemoveSetup { setup_idx: idx }` (removing inline `if proj.setups.len() <= 1` and inline carryover cleanup loops), and report `removed_id`, `removed_name`, `remaining_setups` from `CommandOutcome::SetupRemoved`.
      - `run_setup_reorder`: resolve `from_idx` and `slot`, execute `ProjectCommand::ReorderSetup { from_idx, to_slot: slot }`, and report `to_index` from `CommandOutcome::SetupReordered`.
      - `run_setup_rename` *(NEW)*: resolve `idx`, execute `ProjectCommand::RenameSetup { setup_idx: idx, name: args.name }` (automatically rejecting blank/whitespace names with `CommandError::EmptyName`), save, and emit structured text/JSON (`setup_id`, `old_name`, `name`, `output_path`).
  - `crates/chip-cli/src/commands/op.rs` (`1,430` LOC):
    - Migrate all 5 operation lifecycle handlers onto `ProjectSession::new(proj)` + `session.execute(...)`:
      - `run_op_add`: execute `ProjectCommand::AddOperation { setup_idx: si, kind, adaptive_2d, name: args.name, tool_library: Some(catalog.library.clone()) }`, then apply optional `--id`, explicit `--tool`, and `OpParamFlags` edits (which remain in the unmigrated operation-parameter domain for a later phase).
      - `run_op_set_suppressed` (`suppress` & `unsuppress`): replace manual `snapshot_rest_upstream_ids` / `op.suppressed = ...` / `mark_ops_dirty_with_rest` / `invalidate_changed_rest_dependents` with `ProjectCommand::SetOperationSuppressed { setup_idx: si, op_idx: oi, suppressed }`.
      - `run_op_duplicate`: execute `ProjectCommand::DuplicateOperation { setup_idx: si, op_idx: oi, name: args.name }`.
      - `run_op_remove`: execute `ProjectCommand::RemoveOperation { setup_idx: si, op_idx: oi }`.
      - `run_op_reorder`: execute `ProjectCommand::ReorderOperation { setup_idx: si, from_idx: from_oi, to_slot: slot }`.
    - Remove imports of the migrated `mutations.rs` helpers (`create_adaptive_2d_operation_in_setup`, `create_default_operation_in_setup`, `delete_operation_in_setup`, `duplicate_operation_in_setup`, `move_operation_to_slot`) from `op.rs` and (`add_setup_in_project`, `duplicate_setup_in_project`, `move_setup_to_slot_in_project`) from `setup/crud.rs`.
  - `crates/chip-cli/src/commands/setup/tests.rs` & `crates/chip-cli/tests/m102_cli_authoring.rs`:
    - Add unit and CLI integration tests covering `chipcutter setup rename` (valid rename preserving Clean op status + blank-name rejection returning non-zero exit), duplicate setup unique WCS slot allocation, upstream setup removal carryover cleanup, and operation suppression/reorder Rest Machining invalidation.
  - Regenerate CLI Reference (`docs/cli-reference.md`, `docs/cli-reference.html`) and update `skills/chipcutter-cli/` so `cli_docs_parity` and `cli_skill_parity` pass cleanly after adding `setup rename`.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test m102_cli_authoring --test cli_docs_parity --test cli_skill_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
wc -l crates/chip-cli/src/commands/setup/{args.rs,crud.rs,mod.rs} crates/chip-cli/src/commands/op.rs
```
