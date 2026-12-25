[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 53 — Command-Based Core Architecture Foundation: ProjectSession & Setup/Operation Lifecycle (Shipped — v0.53.0, p53-m1–p53-m5)

Establishes **Slice 1** of ChipCutter's piecewise migration to a compile-time-enforced **Command-Based Core Architecture** across the 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**. Builds directly on `v0.52.0` (`3755691d`) by introducing `ProjectSession` in `chip-project`—owning a private `ProjectDocument` alongside `UndoHistory`—and routing all **10 Setup & Operation Lifecycle mutations** identically across desktop GUI, CLI, and MCP through `ProjectSession::execute(ProjectCommand)`:

1. **Unified Typed Command Boundary (`p53-m1`):** Introduces `crates/chip-project/src/session.rs` (`ProjectSession`, `ProjectCommand`, `CommandOutcome`, `CommandError`) with serde-serializable command payloads, read-only `doc(&self) -> &ProjectDocument` access, built-in `undo()`/`redo()`, atomic Undo recording, automatic unused WCS slot allocation (`G54`..`G59`), carryover reference cleanup on setup removal, and Rest Machining dependency invalidation on operation add/duplicate/remove/reorder/suppress. Provides a clearly named, auditable `legacy_doc_mut()` transitional escape hatch for domains scheduled in later phases.
2. **Parallel 3-Surface Adoption (`p53-m2`, `p53-m3`, `p53-m4`):** Adopts `ProjectSession` concurrently across three completely disjoint worktrees—replacing `ProjectTab.{project, history}` in `chip-gui` with `doc_session: ProjectSession`, migrating CLI `setup` and `op` lifecycle subcommands (and closing the CLI parity gap by adding `chipcutter setup rename`), and migrating MCP `setup_manage`, `op_add`, and `op_manage` onto `McpSessionState.session: ProjectSession`. Eliminates five audited cross-surface divergences discovered on `v0.52.0` (Command Palette hardcoded `G55`, duplicate setup WCS slot cloning, MCP setup removal leaking `carryover_from_setup_id`, headless GUI suppression skipping Rest Machining invalidation, and unvalidated blank setup names).
3. **Compile-Time Encapsulation Lock, Ratchet Guard, & 4-Driver Parity Gate (`p53-m5`):** Flips all `8` migrated `mutations.rs` lifecycle helpers to `pub(crate)` (updating remaining test/BDD callers to `ProjectSession::execute`), adds the mechanical **Workspace Encapsulation Ratchet Guard** (`crates/chip-project/tests/command_encapsulation_guard.rs`) capping remaining `legacy_doc_mut()` and direct `&mut ProjectDocument` mutation sites across `chip-gui`, `chip-cli`, and `chip-mcp`, promotes all `13` incoming `@ignore` cross-surface parity scenarios across all 4 drivers, and closes with the streamlined single-pass convergence gate.

---

## Architecture & Encapsulation Boundary

```text
  Desktop GUI (`chip-gui`)          Headless CLI (`chip-cli`)         Automation (`chip-mcp`)
  ────────────────────────          ─────────────────────────         ───────────────────────
  ProjectTab::doc_session           One-shot ProjectSession::new      McpSessionState::session
   ├─ Browser / Context Menus        ├─ `setup add|dup|rm|reorder`     ├─ `setup_manage`
   ├─ Command Palette & Shortcuts    ├─ `setup rename` (NEW)           ├─ `op_add`
   ├─ Setup Inspector Header         └─ `op add|dup|rm|reorder`        └─ `op_manage`
   └─ Headless API & MCP Bridge         `op suppress|unsuppress`            (GUI bridge unified
                │                                │                           in p53-m5)
                └────────────────┬───────────────┘─────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────┐
              │  chip_project::ProjectSession                    │
              │  ├─ execute(&mut self, cmd: ProjectCommand)      │
              │  │     -> Result<CommandOutcome, CommandError>   │
              │  ├─ undo(&mut self) / redo(&mut self)            │
              │  ├─ doc(&self) -> &ProjectDocument  (read-only)  │
              │  ├─ legacy_doc_mut(&mut self)       (ratcheted!) │
              │  └─ private fields:                              │
              │       doc: ProjectDocument                       │
              │       history: UndoHistory                       │
              └──────────────────┬───────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────┐
              │  chip_project::mutations (`pub(crate)` in p53-m5)│
              │  ├─ Unused WCS allocation (G54..=G59)            │
              │  ├─ Carryover cleanup & dirty propagation        │
              │  ├─ Rest Machining upstream DAG invalidation     │
              │  └─ Non-blank name & bounds validation           │
              └──────────────────────────────────────────────────┘
```

### Audited `v0.52.0` Divergences Eliminated by Slice 1

| Divergence Found on `v0.52.0` (`3755691d`) | Affected Surface(s) | Unified Behavior Under `ProjectSession::execute` |
| :--- | :--- | :--- |
| Command Palette `NewSetup` hardcodes `WorkOffsetSlot::G55` and skips `next_unique_setup_id`; `add_setup_in_project` maps `len + 1` up to `G58` (colliding after deletion); `duplicate_setup_in_project` copies `wcs_slot` verbatim | `chip-gui` (`commands.rs:257-272`), `chip-project` (`mutations.rs:501-533`) | Both `AddSetup` (when `work_offset: None`) and `DuplicateSetup` scan `G54..=G59` and assign the first unused work offset slot (never colliding until all 6 slots are occupied) |
| MCP `setup_manage("remove")` calls `project.setups.remove(idx)` without clearing downstream `carryover_from_setup_id` references or dirtying downstream operations | `chip-mcp` (`setups_workholding.rs:240-247`) | `RemoveSetup` clears matching `carryover_from_setup_id` on every remaining setup and marks all operations in affected downstream setups `Dirty` |
| GUI `suppress_operation_headless` skips Rest invalidation; Browser toggle skips `mark_ops_dirty_with_rest`; CLI/MCP call both | `chip-gui` (`setup_sketch.rs:279-294`, `browser/mod.rs:868-877`) | `SetOperationSuppressed` snapshots upstream Rest IDs, updates `suppressed`, runs both `invalidate_changed_rest_dependents` and `mark_ops_dirty_with_rest`, and returns invalidated op IDs |
| Blank/whitespace setup names accepted across GUI/MCP; CLI has no `setup rename` subcommand | `chip-gui`, `chip-cli` (`setup/args.rs`), `chip-mcp` (`setups_workholding.rs:294-299`) | `RenameSetup` trims and rejects empty/whitespace names with `CommandError::EmptyName` across GUI, CLI (`chipcutter setup rename`), and MCP without dirtying clean operations |
| Command Palette `create_new_adaptive_operation` and `create_new_vcarve_operation` hand-roll `Operation::new*` and skip `next_unique_op_id` collision checks | `chip-gui` (`commands.rs:123-178,481-537`) | `AddOperation` centralizes standard and 2D Adaptive operation creation, unique ID allocation, compatible tool embedding, material-matched preset selection, and Rest dirty propagation |

---

## Approved 10-Command Specification (`ProjectCommand`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `AddSetup` | `name: Option<String>`, `work_offset: Option<WorkOffsetSlot>` | `SetupAdded { setup_idx, setup_id, wcs_slot }` | `EmptyName` (if explicit `Some` name is blank) | Unique `setup_<n>` ID; assigns first unused `G54..=G59` when `work_offset` is `None`; records `"Add Setup"` Undo snapshot |
| 2 | `DuplicateSetup` | `setup_idx: usize`, `name: Option<String>` | `SetupDuplicated { source_idx, setup_idx, setup_id, wcs_slot }` | `SetupOutOfRange`, `EmptyName` | Inserts at `setup_idx + 1`; unique ID; assigns first unused `G54..=G59`; marks cloned ops `Dirty`; records `"Duplicate Setup"` Undo snapshot |
| 3 | `RemoveSetup` | `setup_idx: usize` | `SetupRemoved { removed_id, removed_name, cleared_carryover_setup_ids, remaining_setups }` | `LastSetupCannotBeRemoved`, `SetupOutOfRange` | Rejects removing the final setup; clears downstream `carryover_from_setup_id` matching removed ID and marks affected ops `Dirty`; records `"Delete Setup"` Undo snapshot |
| 4 | `ReorderSetup` | `from_idx: usize`, `to_slot: usize` | `SetupReordered { from_idx, to_idx, changed, invalidated_setup_ids }` | `SetupOutOfRange`, `SlotOutOfRange` | No-op slot (`to_slot == from_idx \|\| to_slot == from_idx + 1`) records zero Undo entry and returns `changed: false`; otherwise moves and marks carryover-order-affected setups `Dirty` |
| 5 | `RenameSetup` | `setup_idx: usize`, `name: String` | `SetupRenamed { setup_idx, setup_id, old_name, new_name, changed }` | `SetupOutOfRange`, `EmptyName` | Trims whitespace; rejects blank names; identical name is a zero-Undo no-op; preserves `Clean` operation status; records `"Rename Setup"` Undo snapshot |
| 6 | `AddOperation` | `setup_idx: usize`, `kind: OperationKind`, `adaptive_2d: bool`, `name: Option<String>`, `tool_library: Option<ToolLibrary>` | `OperationAdded { setup_idx, op_idx, op_id, tool_id, invalidated_op_ids }` | `SetupOutOfRange`, `EmptyName` | Unique op ID; `adaptive_2d` forces `Operation::new_adaptive_2d` (`Pocket2D`); auto-embeds first compatible cutter from `doc.tools` then `tool_library` with material-matched preset; propagates Rest dirty state |
| 7 | `DuplicateOperation` | `setup_idx: usize`, `op_idx: usize`, `name: Option<String>` | `OperationDuplicated { setup_idx, source_idx, op_idx, op_id, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `EmptyName` | Inserts dirty clone at `op_idx + 1` with unique ID; invalidates downstream `FromPrecedingOperations` Rest dependents; records `"Duplicate Operation"` Undo snapshot |
| 8 | `RemoveOperation` | `setup_idx: usize`, `op_idx: usize` | `OperationRemoved { setup_idx, removed_id, removed_name, remaining_ops, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange` | Removes operation and invalidates downstream `FromPrecedingOperations` Rest dependents; records `"Delete Operation"` Undo snapshot |
| 9 | `ReorderOperation` | `setup_idx: usize`, `from_idx: usize`, `to_slot: usize` | `OperationReordered { setup_idx, from_idx, to_idx, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `SlotOutOfRange` | No-op slot records zero Undo entry and returns `changed: false`; otherwise moves and invalidates downstream `FromPrecedingOperations` Rest dependents |
| 10 | `SetOperationSuppressed` | `setup_idx: usize`, `op_idx: usize`, `suppressed: bool` | `OperationSuppressedChanged { setup_idx, op_idx, op_id, suppressed, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange` | Unchanged state is a zero-Undo no-op; otherwise updates `suppressed`, snapshots upstream Rest IDs, and runs both `invalidate_changed_rest_dependents` and `mark_ops_dirty_with_rest` |

> **Cohesive Naming & Serialization Note:** `ProjectCommand` derives `Debug, Clone, PartialEq, Serialize, Deserialize` (with `tool_library: Option<ToolLibrary>` tagged `#[serde(default, skip_serializing_if = "Option::is_none")]` so commands remain cleanly serializable for audit logs, replay tests, and future scripting). For callers that also assign an explicit custom ID after creation (e.g., CLI `--id` or MCP `id` overrides on `setup add` / `op add`), `ProjectSession` exposes no backdoor for the 10 migrated invariants; optional validated `explicit_id: Option<String>` support or scoped post-validation stays cleanly documented in `p53-m1`.

---

## Verified LOC Headroom Guardrails (`HEAD = 3755691d` / `v0.52.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC):

| File | Verified LOC (`3755691d`) | Headroom to `2,500` | Phase 53 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/app/mod.rs` | `2,128` | `372` | Safe headroom; update `perform_undo`/`perform_redo` and tab accessors to `tab.doc_session` (`p53-m2`) |
| `crates/chip-mcp/src/executor/setups_workholding.rs` | `2,035` | `465` | Safe headroom; `tool_setup_manage` shrinks slightly by delegating 5 lifecycle actions to `ProjectSession::execute` (`p53-m4`) |
| `crates/chip-project/src/mutations.rs` | `1,963` | `537` | Safe headroom; keep `session.rs` separate; flip 8 lifecycle helpers to `pub(crate)` in `p53-m5` |
| `crates/chip-project/src/document.rs` | `1,838` | `662` | Untouched or minimal doc comments only; internal test at line `1676` continues calling `pub(crate)` helper |
| `crates/chip-mcp/src/executor/ops_pipeline.rs` | `1,480` | `1,020` | Safe headroom; `tool_op_add` and `tool_op_manage` delegate 5 op lifecycle actions to `ProjectSession::execute` (`p53-m4`) |
| `crates/chip-project/src/cache.rs` | `1,473` | `1,027` | Read-only reference for Rest upstream resolution (`p53-m1`) |
| `crates/chip-gui/src/app/tabs.rs` | `1,443` | `1,057` | Safe headroom; replace `project` + `history` fields on `ProjectTab` with `pub(crate) doc_session: ProjectSession` (`p53-m2`) |
| `crates/chip-cli/src/commands/op.rs` | `1,430` | `1,070` | Safe headroom; route `add`/`suppress`/`unsuppress`/`duplicate`/`remove`/`reorder` through `ProjectSession::execute` (`p53-m3`) |
| `crates/chip-gui/src/panels/setup_inspector/mod.rs` | `1,045` | `1,455` | Safe headroom; route Setup Name rename commit through `ProjectCommand::RenameSetup` with inline validation feedback (`p53-m2`) |
| `crates/chip-gui/src/panels/browser/mod.rs` | `1,041` | `1,459` | Safe headroom; route all 10 deferred setup/op lifecycle browser mutations through `ProjectSession::execute` (`p53-m2`) |
| `crates/chip-gui/src/app/headless_api/pipeline.rs` | `1,037` | `1,463` | Safe headroom; route headless operation reorder through `ProjectCommand::ReorderOperation` (`p53-m2`) |
| `crates/chip-mcp/src/executor/mod.rs` | `862` | `1,638` | Safe headroom; wrap `McpSessionState` in `ProjectSession` and add `execute_tool_in_session` (`p53-m4`) |
| `crates/chip-gui/src/panels/browser/tests.rs` | `830` | `1,670` | Safe headroom; migrate 5 direct helper unit calls to `ProjectSession::execute` (`p53-m2`) |
| `crates/chip-cli/src/commands/setup/args.rs` | `729` | `1,771` | Safe headroom; add `SetupCommands::Rename(Box<SetupRenameArgs>)` (`p53-m3`) |
| `crates/chip-gui/src/app/headless_api/setup_sketch.rs` | `644` | `1,856` | Safe headroom; route `suppress_operation_headless` & `undo_headless` through `ProjectSession` (`p53-m2`) |
| `crates/chip-gui/src/app/commands.rs` | `614` | `1,886` | Safe headroom; route `NewSetup`, `add_standard_operation`, `create_new_adaptive_operation`, `create_new_vcarve_operation`, duplicate/move/delete op through `ProjectSession::execute` (`p53-m2`) |
| `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` | `476` | `2,024` | Safe headroom; keep Wave 2 clean via compatibility shim, switch to `execute_tool_in_session` in `p53-m5` |
| `crates/chip-cli/src/commands/setup/crud.rs` | `262` | `2,238` | Safe headroom; route `add`/`duplicate`/`remove`/`reorder` and new `rename` through `ProjectSession::execute` (`p53-m3`) |
| `crates/chip-gui/src/panels/browser/actions.rs` | `230` | `2,270` | Safe headroom; route `add_new_setup` through `ProjectCommand::AddSetup` and drop re-exports of the 8 locked helpers (`p53-m2`) |
| `crates/chip-gui/src/panels/browser/drag_reorder.rs` | `192` | `2,308` | Safe headroom; route `move_setup_to_slot` through `ProjectCommand::ReorderSetup` and drop `move_operation_to_slot` re-export (`p53-m2`) |
| `crates/chip-project/src/history.rs` | `126` | `2,374` | Safe headroom; owned internally by `ProjectSession` (`p53-m1`) |
| `crates/chip-project/src/lib.rs` | `111` | `2,389` | Safe headroom; export `session` types in `p53-m1`, remove 8 locked `mutations` re-exports in `p53-m5` |
| `crates/chip-project/src/session.rs` *(NEW)* | `~550` | `~1,950` | New canonical command boundary & unit test suite (`p53-m1`) |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.52.0 / 3755691d — Phase 53 planning baseline + 13 incoming @ignore scenarios)
 │
 ├── Wave 1 (Foundation — 1 Worktree):
 │    └── p53-m1 (crates/chip-project/src/{session.rs,lib.rs,mutations.rs} — ProjectSession,
 │                10 ProjectCommand variants, CommandOutcome, CommandError, exhaustive unit tests;
 │                existing 8 mutations.rs helpers stay `pub` during Wave 1/Wave 2 for parallelism)
 │
 ├── Wave 2 (3 Completely Disjoint Parallel Worktrees after p53-m1 lands):
 │    ├── p53-m2 (crates/chip-gui/ ONLY — ProjectTab.doc_session: ProjectSession, all 10 GUI
 │    │           lifecycle paths across browser/, commands.rs, setup_inspector/, headless_api/,
 │    │           and Undo/Redo; legacy_doc_mut() strictly for unmigrated domains)
 │    ├── p53-m3 (crates/chip-cli/ + CLI docs/skill ONLY — setup add/duplicate/remove/reorder +
 │    │           new `setup rename`, op add/duplicate/remove/reorder/suppress/unsuppress via
 │    │           ProjectSession::execute)
 │    └── p53-m4 (crates/chip-mcp/ ONLY — McpSessionState.session: ProjectSession, new
 │                execute_tool_in_session + Wave 2 compatibility execute_tool shim, setup_manage &
 │                op_add/op_manage via ProjectSession::execute)
 │
 └── Wave 3 (Convergence — 1 Worktree after Wave 2 merges):
      └── p53-m5 (flip 8 mutations.rs helpers to `pub(crate)`, update remaining chip-bdd/mcp_bridge
                  callers, add crates/chip-project/tests/command_encapsulation_guard.rs ratchet,
                  wire & untag all 13 incoming @ignore scenarios across all 4 drivers, add
                  crates/chip-bdd/src/p53_negative_tests.rs, sync specs/{01,08,09,10,12,13},
                  run streamlined single-pass verification & coverage/step-graph gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files |
| :--- | :---: | :--- | :--- |
| `p53-m1` | 1 | `phase-53-m1` / `../ChipCutter-wt-p53-m1` | `crates/chip-project/src/{session.rs,lib.rs,mutations.rs}` |
| `p53-m2` | 2 | `phase-53-m2` / `../ChipCutter-wt-p53-m2` | `crates/chip-gui/src/app/{tabs.rs,mod.rs,commands.rs,pane_behavior.rs,headless_api/{mod.rs,pipeline.rs,setup_sketch.rs,ui_drive.rs,io.rs},mcp_bridge/{dispatch.rs,gui_tools.rs,jobs.rs}}`, `crates/chip-gui/src/panels/{browser/{mod.rs,actions.rs,drag_reorder.rs,tests.rs},setup_inspector/mod.rs}` |
| `p53-m3` | 2 | `phase-53-m3` / `../ChipCutter-wt-p53-m3` | `crates/chip-cli/src/commands/{setup/{args.rs,crud.rs,mod.rs,tests.rs},op.rs}`, `crates/chip-cli/tests/{m102_cli_authoring.rs,cli_docs_parity.rs,cli_skill_parity.rs}`, regenerated CLI reference & skill docs |
| `p53-m4` | 2 | `phase-53-m4` / `../ChipCutter-wt-p53-m4` | `crates/chip-mcp/src/{headless.rs,executor/{mod.rs,setups_workholding.rs,ops_pipeline.rs}}` |
| `p53-m5` | 3 | `phase-53-m5` / `../ChipCutter-wt-p53-m5` | `crates/chip-project/src/{lib.rs,mutations.rs}`, `crates/chip-project/tests/command_encapsulation_guard.rs`, `crates/chip-gui/src/app/mcp_bridge/{dispatch.rs,jobs.rs}`, `crates/chip-mcp/src/executor/mod.rs`, `behavior/project/setup_and_operation_lifecycle_parity.feature`, `crates/chip-bdd/` (`driver/`, `steps/`, `p53_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{01,08,09,10,12,13}` |

---

## Baseline (`v0.52.0`) vs. Phase 53 Targets

| Metric | Verified `v0.52.0` Baseline (`3755691d`) | Phase 53 Target (`p53-m5`) |
| :--- | :--- | :--- |
| Setup & Operation Lifecycle mutation boundary | `8` `pub` mutation helpers + ad-hoc inline `Vec::push`/`remove`/field writes across GUI, CLI, and MCP with 5 confirmed divergences | **Single `ProjectSession::execute(ProjectCommand)` boundary** (`10` typed commands) shared by GUI, CLI, and MCP; all `8` legacy helpers locked to `pub(crate)` |
| Direct mutation audit baseline across front-ends | Unbounded (`157` GUI `&mut *project`/`project_mut`, `168` CLI `&mut proj`, `39` MCP `&mut ProjectDocument` sites) | **Mechanically ratcheted** by `command_encapsulation_guard.rs` with strictly reduced ceilings (`0` direct lifecycle calls outside `chip-project`, shrinking `legacy_doc_mut()` & `&mut ProjectDocument` caps) |
| CLI Setup Rename surface parity | Missing (`chipcutter setup` has `add`, `duplicate`, `remove`, `reorder` only) | **`chipcutter setup rename`** shipped with JSON & text output, docs & skill parity, identical validation to GUI & MCP |
| Active BDD scenarios (`behavior/`) | `1,392` Active across `142` `.feature` files (`0` `@ignore`, `0` `@disabled`, `0` NYS) | **`1,405` Active across `143` `.feature` files** (`+13` incoming cross-surface parity scenarios wired & untagged across all 4 drivers, `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `17 / 17` passing (`0` allowlists) | **`17 / 17` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`13` Expanded Scenarios in `1` New File)

All incoming scenarios are authored with `@ignore` at the Phase 53 planning baseline, strictly follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using pure CNC Machinist vocabulary (zero internal struct/crate/flag jargon), monotonic `Given* -> When+ -> Then+` flow, single-target `When`, atomic current-state `Then`, separated positive/negative and standalone Undo scenarios, and pass **`17 / 17` `honesty_guards`** with **`0` allowlists** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/project/setup_and_operation_lifecycle_parity.feature`](../../behavior/project/setup_and_operation_lifecycle_parity.feature) | CNC Machinist | 8 | `13` | `p53-m1`–`p53-m4`, wired & untagged in `p53-m5` |
| **Total** | | **8** | **`13`** | All untagged to `0` `@ignore` in `p53-m5` |

---

## Milestones

### Milestone p53-m1 — `ProjectSession` & Setup/Operation Lifecycle Commands ([`001-project-session-and-commands.md`](001-project-session-and-commands.md))
- Implement `crates/chip-project/src/session.rs` (`ProjectSession`, `ProjectCommand` with all 10 approved variants, `CommandOutcome`, `CommandError`, `serde` support, `doc()`, `undo()`, `redo()`, `undo_len()`, `redo_len()`, `clear_history()`, and transitional `legacy_doc_mut()` / `legacy_doc_and_history_mut()`).
- Fix unused `WorkOffsetSlot` allocation (`G54`..=`G59`) for both `AddSetup` and `DuplicateSetup`, centralize carryover cleanup on `RemoveSetup`, enforce non-blank setup/operation name validation, and unify Rest Machining dependency invalidation across all 5 operation lifecycle commands—backed by exhaustive unit tests while keeping the 8 existing `mutations.rs` helpers `pub` for Wave 2 parallelism.

### Milestone p53-m2 — Desktop GUI `ProjectSession` Adoption ([`002-gui-session-adoption.md`](002-gui-session-adoption.md))
- Replace `ProjectTab.{project, history}` in `crates/chip-gui/src/app/tabs.rs` with `pub(crate) doc_session: ProjectSession`, preserving `tab.session: TabSessionState` untouched to avoid unrelated file-session churn.
- Migrate every Setup & Operation Lifecycle path across `panels/browser/`, `app/commands.rs`, `panels/setup_inspector/mod.rs`, `app/headless_api/{pipeline.rs,setup_sketch.rs}`, and `app/mod.rs` (`perform_undo`/`perform_redo`) onto `ProjectSession::execute`, `undo()`, and `redo()`, restricting `legacy_doc_mut()` strictly to unmigrated domains.

### Milestone p53-m3 — CLI `ProjectSession` Adoption & `setup rename` Parity ([`003-cli-session-adoption.md`](003-cli-session-adoption.md))
- Route all 10 Setup & Operation Lifecycle subcommands in `crates/chip-cli/src/commands/{setup/crud.rs,op.rs}` through `ProjectSession::execute`, eliminating duplicated carryover cleanup, WCS slot assignment, and Rest Machining invalidation code.
- Add `chipcutter setup rename` (`SetupCommands::Rename`) backed directly by `ProjectCommand::RenameSetup` and update CLI reference & Agent Skill documentation so `cli_docs_parity` and `cli_skill_parity` remain green.

### Milestone p53-m4 — MCP `ProjectSession` Adoption ([`004-mcp-session-adoption.md`](004-mcp-session-adoption.md))
- Wrap `McpSessionState` around `ProjectSession`, introduce `McpSessionExecutor::execute_tool_in_session` alongside a Wave 2 compatibility `execute_tool(&mut ProjectDocument, ...)` shim (keeping `chip-gui` build-disjoint during Wave 2), and route all 10 lifecycle actions across `tool_setup_manage`, `tool_op_add`, and `tool_op_manage` through `ProjectSession::execute`.
- Automatically close MCP's `setup_manage("remove")` carryover leak and `setup_manage("rename")` blank-name validation gap with zero MCP tool schema breakage.

### Milestone p53-m5 — `pub(crate)` Encapsulation Lock, Ratchet Guard, 4-Driver BDD Parity, & Convergence Gate ([`005-encapsulation-lock-and-gate.md`](005-encapsulation-lock-and-gate.md))
- Flip all `8` migrated `mutations.rs` lifecycle helpers to `pub(crate)`, remove their public re-exports from `crates/chip-project/src/lib.rs`, unify `chip-gui`'s MCP bridge onto `execute_tool_in_session`, and migrate the last 2 external test/BDD caller files (`p45_m3_ops.rs` and `reorder_and_history.rs`) onto `ProjectSession::execute`.
- Add `crates/chip-project/tests/command_encapsulation_guard.rs` enforcing compile-time/static ratcheting ceilings on `legacy_doc_mut()` and `&mut ProjectDocument` mutation sites across `chip-gui`, `chip-cli`, and `chip-mcp`, wire & untag all `13` incoming `@ignore` scenarios across all 4 drivers with `crates/chip-bdd/src/p53_negative_tests.rs`, synchronize `specs/{01,08,09,10,12,13}`, and execute the streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] `ProjectSession` (`crates/chip-project/src/session.rs`) owns private `ProjectDocument` + `UndoHistory` and executes all 10 approved `ProjectCommand` variants with typed `CommandOutcome` / `CommandError`, `serde` round-trip support, atomic Undo/Redo, unused `G54..=G59` WCS allocation, carryover cleanup, and Rest Machining invalidation (`p53-m1`).
- [x] All Setup & Operation Lifecycle mutations across `chip-gui` (`ProjectTab.doc_session`), `chip-cli` (including new `chipcutter setup rename` with docs/skill parity), and `chip-mcp` (`McpSessionState.session` & embedded GUI MCP bridge via `execute_tool_in_session`) execute exclusively through `ProjectSession::execute` with identical validation and error semantics (`p53-m2`, `p53-m3`, `p53-m4`, `p53-m5`).
- [x] All `8` migrated `mutations.rs` lifecycle helpers are locked to `pub(crate)` (removed from `chip_project`'s public API), and `crates/chip-project/tests/command_encapsulation_guard.rs` enforces zero-slack ratcheting ceilings on remaining `legacy_doc_mut()`, `legacy_doc_and_history_mut()`, `&mut ProjectDocument`, and `let mut proj` sites across `chip-gui` (`32`/`106`/`20`/`3`), `chip-cli` (`2`/`0`/`4`/`66`), and `chip-mcp` (`3`/`0`/`34`/`1`) (`p53-m5`).
- [x] All `13` incoming Phase 53 `@ignore` scenarios in `behavior/project/setup_and_operation_lifecycle_parity.feature` are wired and untagged across all 4 drivers (`1,405` Active across `143` `.feature` files; `3,932/3,932` per seed = `11,796/11,796` over 3 seeds across `in-process 1,103`, `cli 888`, `gui 1,136`, `mcp 805`; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by `8/8` deterministic negative-assertion verifiers in `crates/chip-bdd/src/p53_negative_tests.rs` and `17/17` `honesty_guards` at `0` allowlists (`p53-m5`).
- [x] Streamlined single-pass verification gate passes cleanly (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, deduplicated workspace tests, `chip-bdd` unit/meta/`honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.61%` lines / `60.30%` branches; `All 20: 80.66%` lines / `60.16%` branches; `5/5` proofs], parallel `bdd-report --driver all --seed-offset 1 --seeds 2`, progression & step-graph `--check`, Python unit tests), with `<= 2,500` LOC across every `.rs` source file (`max prod 2,385`), `0` new external crates, and synchronized specifications (`p53-m5`).
