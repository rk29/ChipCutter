[Phase 55 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p55-m3 — CLI Core CAM Command Adoption (`D1` + `D3` + `D2`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p55-m2` and `p55-m4` after `p55-m1` lands; owns `crates/chip-cli/` and CLI docs/skill exclusively)*
**Branch / Worktree:** `phase-55-m3` / `../ChipCutter-wt-p55-m3`

---

## 1. Goal

Migrate all **`16` Core CAM direct mutation sites** in `crates/chip-cli/`—**`7` Setup Configuration (`D1`)**, **`5` Keep-Out / Shared Avoid Regions (`D3`)**, and **`4` Operation Configuration, Selections, & Advisor Fixes (`D2`)**—onto `ProjectSession::execute(ProjectCommand)`, driving **`chip-cli` `legacy_doc_mut` to `0` (`2 -> 0`)**, deleting the duplicate `mark_setup_and_carryover_dirty` helper in `setup/mod.rs:38`, fixing CLI `run_op_edit`'s unrelated-op status-wiping bug (`op.rs:1032-1041`) and `run_advisor_fix`'s missing Rest Machining invalidation (`advisor.rs:338`), retiring both `keepout.rs` `.suppressed =` allowlist entries and its throwaway `UndoHistory::default()`, and keeping `cli_docs_parity` and `cli_skill_parity` green.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-cli/` + CLI Reference / Agent Skill ONLY):**
  - **Setup Configuration (`D1` — `7` CLI direct sites):**
    - `crates/chip-cli/src/commands/setup/crud.rs` (`334` LOC):
      - Update `run_setup_add` (`L100–L120`) to pass `explicit_id` and `post_profile: args.post` directly to `ProjectCommand::AddSetup`, deleting `session.legacy_doc_mut()` (`2 -> 1`).
    - `crates/chip-cli/src/commands/setup/stock_wcs.rs` (`746` LOC):
      - Route `run_setup_set_stock` (`L43`) through `ProjectSession::new(proj)` + `ProjectCommand::ConfigureSetupStock` (and `ProjectCommand::SetSetupCarryover` when `--carryover-from` / `--clear-carryover` flags are given, uniformly rejecting self/cyclic carryover links).
      - Route `run_setup_set_wcs` (`L453`) through `ProjectCommand::ConfigureSetupWcs` (centralizing `FixtureDatumPin` validation and carryover invalidation).
    - `crates/chip-cli/src/commands/setup/pose_rotary.rs` (`749` LOC):
      - Route `run_setup_set_rotary` (`L39`) -> `ConfigureSetupRotary`, `run_setup_set_post` (`L175`) -> `SetSetupPostProfile`, and `run_setup_set_target_bodies` (`L545`) -> `SetSetupTargetBodies`. Keep D5 pose/arrange/align subcommands untouched.
    - `crates/chip-cli/src/commands/setup/mod.rs` (`99` LOC):
      - Delete duplicate `pub(super) fn mark_setup_and_carryover_dirty` (`L38–L50`).
  - **Keep-Out / Shared Avoid Regions (`D3` — `5` CLI direct sites):**
    - `crates/chip-cli/src/commands/keepout.rs` (`681` LOC):
      - Route `run_keepout_add` -> `AddSharedKeepOut` (retiring `region.suppressed = ...` at `L330`), `run_keepout_edit` -> `UpdateSharedKeepOut` (retiring `r.suppressed = ...` at `L463`), `run_keepout_remove` -> `RemoveSharedKeepOut` (gaining scoped Rest invalidation), `run_keepout_link` -> `SetOperationKeepOutLink`, and `run_keepout_apply_to_setup` -> `SetSetupKeepOutForAllOps` (retiring throwaway `UndoHistory::default()` at `L611`).
      - Remove all locked keep-out helper and `mark_ops_dirty_with_rest` imports from `keepout.rs`.
  - **Operation Configuration, Selections, & Advisor Fixes (`D2` — `4` CLI direct sites):**
    - `crates/chip-cli/src/commands/op.rs` (`1,490` LOC):
      - **`run_op_add` (`L890–L990`):** Resolve optional `--tool` against project/global library, execute `ProjectCommand::AddOperation { setup_idx, kind, adaptive_2d, name, tool_library, explicit_id: args.id, tool_id }` (eliminating `session.legacy_doc_mut()` at `L926` — **`chip-cli` `legacy_doc_mut` is now `0`!**), and when `--params` flags are provided, apply them to a cloned operation draft and commit via `ProjectCommand::UpdateOperationConfig`.
      - **`run_op_edit` (`L992–L1077`):** Wrap `ProjectSession::new(proj)`:
        - If `--tool` is specified, resolve the cutter from project or global catalog and execute `ProjectCommand::AssignOperationTool { setup_idx, op_idx, tool, preset_id: None, clear_feed_overrides: args.clear_overrides }`.
        - Clone the current operation, apply `--name`, `--clear-overrides`, and `apply_op_param_flags`, and commit via `ProjectCommand::UpdateOperationConfig { setup_idx, op_idx, operation, undo_label: Some("CLI Edit Operation".into()), embed_tools }`.
        - **BUG FIX:** Use the exact `invalidated_op_ids` returned by `CommandOutcome::OperationConfigUpdated` (union with `AssignOperationTool` if both ran) instead of the broken `for op in &mut proj.setups[si].operations { op.runtime_status = Clean; }` loop at `L1032–L1041`—preserving unrelated operations' `Dirty` status!
      - **`run_op_select` (`L1079–L1165`):** Wrap `ProjectSession::new(proj)` and execute `ProjectCommand::SetOperationSelections { setup_idx, op_idx, target: SelectionTarget::Machining, mode: if args.clear { Replace } else { Add }, items: new_items }`, removing `mark_ops_dirty_with_rest` from `op.rs`.
    - `crates/chip-cli/src/commands/advisor.rs` (`416` LOC):
      - **`run_advisor_fix` (`L277–L416`):** Wrap `ProjectSession::new(proj_doc)` and apply each selected finding's `fix` through `session.execute(ProjectCommand::ApplyMachinabilityFix { setup_idx, op_idx, fix })` (skipping suppressed ops cleanly and **fixing the audited missing Rest Machining invalidation bug at `L338`**!).
    - Keep every CLI JSON and human-readable text output contract 100% backward compatible.
  - **CLI Tests & Docs Parity:**
    - Extend `crates/chip-cli/src/commands/setup/tests.rs` and `crates/chip-cli/tests/m102_cli_authoring.rs` with tests covering:
      - D1: `setup add --id ... --post ...` unique-ID & blank-post validation; `setup set-stock`/`set-wcs`/`set-rotary`/`set-target-bodies` carryover invalidation; self/cyclic carryover rejection; `setup set-post` Clean preservation.
      - D3: `keepout add`/`edit`/`remove`/`link`/`unlink`/`apply-to-setup` unique-ID, negative-clearance, and scoped Rest invalidation leaving unrelated setups `Clean`.
      - D2: `op add --id` duplicate rejection & `--tool` incompatibility rejection; `op edit` **preserving unrelated `Dirty` ops** while flagging downstream Rest ops; `op edit` blank-name / non-finite feedrate rejection; `op select` Rest invalidation; `advisor fix` flagging downstream Rest ops while skipping suppressed ops.
    - Verify `cli_docs_parity` and `cli_skill_parity` (regenerate CLI Reference / `skills/chipcutter-cli/` only if any help text changes).

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test m102_cli_authoring --test cli_docs_parity --test cli_skill_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
wc -l crates/chip-cli/src/commands/setup/{mod.rs,crud.rs,stock_wcs.rs,pose_rotary.rs} crates/chip-cli/src/commands/{keepout.rs,op.rs,advisor.rs}
```
