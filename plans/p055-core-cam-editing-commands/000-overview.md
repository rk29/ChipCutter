[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 55 — Command-Based Core Architecture Slice 2: Core CAM Editing Commands (`D1` Setup Config, `D3` Keep-Out Regions, & `D2` Operation Config / Advisor, Shipped — v0.55.0, p55-m1–p55-m5)

Delivers **Slice 2 — Core CAM Editing** of ChipCutter's piecewise migration to a compile-time-enforced **Command-Based Core Architecture** across the 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**. Builds directly on `v0.54.0` (`02eb6b2d`) by modularizing `crates/chip-project/src/commands/`, introducing **`20` cohesive typed `ProjectCommand` variants** covering **Setup Configuration (`D1`, `6` commands)**, **Keep-Out / Shared Avoid Regions (`D3`, `8` commands)**, and **Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (`D2`, `6` commands)**—plus optional backward-compatible `explicit_id` / `post_profile` fields on `ProjectCommand::AddSetup` and `explicit_id` / `tool_id` fields on `ProjectCommand::AddOperation`—routing every GUI, CLI, MCP, and BDD mutation across all three domains identically through `ProjectSession::execute`, closing every audited critical CAM invalidation and cross-surface parity defect, retiring **`-95` direct sites (`478 -> ~383`, `-20%` in one phase)** with **CLI `legacy_doc_mut -> 0`** and **MCP `legacy_doc_mut` `3 -> 1`**, locking **`14` migrated `pub` helpers** to `pub(crate)`, and deleting **`2` of the `3` remaining `NON_LIFECYCLE_ALLOWLIST` entries** in `command_encapsulation_guard.rs`:

1. **`commands/` Modularization & `20` Core CAM Commands (`p55-m1`):** Splits `crates/chip-project/src/session.rs` (`1,668` LOC) and shrinks `crates/chip-project/src/mutations.rs` (`2,105` LOC) by introducing `crates/chip-project/src/commands/{mod,setup_lifecycle,op_lifecycle,setup_config,keepout,op_config,tests}.rs` (mirroring `crates/chip-project/src/query/`). Adds all **`6` D1 Setup Configuration commands** (`ConfigureSetupStock`, `ConfigureSetupWcs`, `ConfigureSetupRotary`, `SetSetupPostProfile`, `SetSetupTargetBodies`, `SetSetupCarryover`—with **zero whole-struct `ReplaceSetupConfig` escape hatch**), **`8` D3 Keep-Out Region commands** (`AddSharedKeepOut`, `UpdateSharedKeepOut`, `RemoveSharedKeepOut`, `ReorderSharedKeepOut`, `SetOperationKeepOutLink`, `SetSetupKeepOutForAllOps`, `PromoteLocalKeepOutToShared`, `DetachSharedKeepOutToLocal`), and **`6` D2 Operation Configuration / Advisor commands** (`UpdateOperationConfig`, `AssignOperationTool`, `SetOperationSelections`, `SetOperationHoldingTabs`, `ApplyMachinabilityFix`, `MaterializeOperationDerivedPreset`), plus additive optional `explicit_id`/`post_profile` on `AddSetup` and `explicit_id`/`tool_id` on `AddOperation`.
2. **Parallel 3-Surface Adoption (`p55-m2`, `p55-m3`, `p55-m4`):** Adopts all `20` commands concurrently across three completely disjoint worktrees (`chip-gui`, `chip-cli`, `chip-mcp`), retiring **`63` front-end direct sites** (`37` GUI, `16` CLI, `10` MCP) while fixing every audited safety and parity defect:
   - **D1 Setup Config bugs fixed:** MCP `setup_set_stock`/`setup_set_wcs`/`setup_set_rotary`/`setup_manage` (`set_target_bodies`/`set_carryover`), GUI 3D-viewport 27-point WCS anchor clicks (`pane_behavior.rs:532-543`), GUI `SetupInspector` (`setup_inspector/mod.rs:903`), and GUI `mutate_setup_with_undo` (`headless_api/mod.rs:105`) failing to invalidate downstream carryover setups; MCP missing `RelativeCylinder`, `Simultaneous4Axis`, `apply_setup_stock_transform`, untouched `RelativeBox` offset preservation, blank post-profile rejection, cycle rejection, and Undo; CLI `setup/crud.rs:109` `legacy_doc_mut()` and duplicate `setup/mod.rs:38` carryover helper.
   - **D3 Keep-Out bugs fixed:** `ProjectDocument::remove_avoid_region` (`document.rs:665`) omitting Rest Machining invalidation; MCP `keepout_manage("remove")` over-dirtying every op in every setup; MCP `keepout_manage("add")` skipping duplicate-ID checks and omitting `fixture_ids`/`axial_clearance`/`suppressed`; CLI & MCP constructing throwaway `UndoHistory::default()`; both keep-out `.suppressed =` allowlist entries in `command_encapsulation_guard.rs`.
   - **D2 Operation Config / Advisor bugs fixed:** CLI `run_op_edit` (`op.rs:1032-1041`) resetting ALL ops in the setup to `Clean` in-place and wiping unrelated `Dirty` states; CLI `run_advisor_fix` (`advisor.rs:338`) omitting Rest Machining invalidation; MCP `tool_advisor_fix` (`ops_pipeline.rs:627`) failing to skip suppressed operations; MCP `tool_op_add` (`ops_pipeline.rs:340`) skipping duplicate-ID validation; MCP `apply_op_edits` (`ops_pipeline.rs:84-96`) skipping `is_compatible_with_tool` and workpiece material preset selection; GUI manual holding tab placement (`placement_modes.rs:138,159`) omitting Rest Machining invalidation; and eliminating the **final** CLI `legacy_doc_mut` (`op.rs:926`, **`2 -> 0`**) and 2nd of 3 MCP `legacy_doc_mut` (`ops_pipeline.rs:340`, **`3 -> 1`**).
3. **Compile-Time Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate (`p55-m5`):** Locks all **`14` migrated `pub` helpers** to `pub(crate)` (removing `10` re-exports from `chip-project/src/lib.rs`), trims the 4 newly migrated tools (`setup_set_wcs`, `setup_set_stock`, `setup_set_rotary`, `keepout_manage`) out of GUI `mcp_bridge/dispatch.rs`'s transitional dirtying fallback (and replaces its whole-setup `mark_ops_dirty_with_rest` call with identical per-op `mark_dirty()`), tightens zero-slack ceilings across GUI/CLI/MCP in `command_encapsulation_guard.rs` (locking CLI `legacy_doc_mut == 0` and MCP `legacy_doc_mut == 1`), deletes both keep-out `.suppressed =` entries from `NON_LIFECYCLE_ALLOWLIST`, migrates **`32` D1/D3/D2 BDD direct sites** (burning Command Architecture Burndown from `478 -> ~383` direct sites), wires and untags all **`38` incoming `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers with deterministic negative-assertion verifiers (`p55_negative_tests.rs`), keeps **`18 / 18` `honesty_guards` at `0` allowlists**, synchronizes `specs/{01,03,05,08,09,10,12,13}`, and passes the streamlined single-pass verification gate.

> [!NOTE]
> **Multi-Phase Staging Note:** Phase 55 completes **Core CAM Editing (`D1` Setup Config + `D3` Keep-Out Regions + `D2` Operation Config, Selections, Holding Tabs & Advisor Fixes)**, dropping remaining direct sites from `478 -> ~383` (`-20%`). The remaining unmigrated domains—Workholding Fixtures (`D4`), Part Placements/Patterns/Nesting (`D5`), 2D Sketches/Vectors (`D6`), Project Properties/Tools/Materials/Machine Swap (`D7`), CAD Models/Reload/Persistence (`D8`), Runtime Pipeline Reconciliation & Final Session Lockout (`D9`), and BDD Read-Only `internal_peeks` (`D10`)—remain tracked cleanly in [`BACKLOG.md`](../../BACKLOG.md).

---

## Architecture & Encapsulation Boundary

```text
  Desktop GUI (`chip-gui`)           Headless CLI (`chip-cli`)          Automation (`chip-mcp`)
  ────────────────────────           ─────────────────────────          ───────────────────────
  ProjectTab::doc_session            One-shot ProjectSession::new       McpSessionState::session
   ├─ Setup Inspector (D1)            ├─ `setup add|set-stock|set-wcs`   ├─ `setup_manage` (D1)
   ├─ Viewport WCS/Pick/Tabs (D1/D2)  ├─ `setup set-rotary|set-post|     ├─ `setup_set_stock|wcs|rotary`
   ├─ Keep-Out & Browser Tree (D3)    │   set-target-bodies`             ├─ `keepout_manage` (D3)
   ├─ Operation Inspector & Tool Tab  ├─ `keepout add|edit|rm|link|      ├─ `op_add|op_edit|op_select`
   ├─ Diagnostics Advisor Fix (D2)    │   unlink|apply-to-setup`         └─ `advisor_fix` (D2)
   └─ Headless API & Self-Test        └─ `op add|edit|select`, `advisor fix`
                │                                │                                │
                └────────────────┬───────────────┴────────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────────────────────┐
              │  chip_project::ProjectSession (`crates/chip-project/src/`)       │
              │  ├─ session.rs   (~320 LOC: owner, undo/redo, query(), execute())│
              │  └─ commands/                                                    │
              │      ├─ mod.rs             (ProjectCommand, Outcome, Error)      │
              │      ├─ setup_lifecycle.rs (Add/Dup/Remove/Reorder/RenameSetup)  │
              │      ├─ op_lifecycle.rs    (Add/Dup/Remove/Reorder/Suppress/Z)   │
              │      ├─ setup_config.rs    (6 D1 Setup Configuration commands)   │
              │      ├─ keepout.rs         (8 D3 Keep-Out commands + helpers)    │
              │      ├─ op_config.rs       (6 D2 Op Config / Advisor commands)   │
              │      └─ tests.rs           (domain-focused command unit tests)   │
              └──────────────────────────────────────────────────────────────────┘
```

### Audited `v0.54.0` Divergences & Safety Bugs Eliminated by Phase 55

| Domain | Audited Defect on `v0.54.0` (`02eb6b2d`) | Affected Surface(s) | Unified Behavior Under `ProjectSession::execute` |
| :-: | :--- | :--- | :--- |
| **D1** | MCP `tool_setup_set_stock`, `tool_setup_set_wcs`, `tool_setup_set_rotary`, and `tool_setup_manage` (`set_target_bodies`/`set_carryover`) never invalidate downstream carryover setups (stale Setup-2 stock = crash hazard) | `chip-mcp` (`setups_workholding.rs:290-319,425,554,1025`) | All stock/WCS/rotary/target-body/carryover mutations call `mark_setup_and_carryover_dependents_dirty(setup_idx)` transitively across every surface |
| **D1** | GUI 3D-viewport 27-point WCS anchor click (`pane_behavior.rs:532-543`) forgets to dirty ops & carryover; GUI `SetupInspector` (`setup_inspector/mod.rs:903`) and `mutate_setup_with_undo` (`headless_api/mod.rs:105`) miss downstream carryover setups | `chip-gui` (`pane_behavior.rs`, `setup_inspector/mod.rs`, `headless_api/mod.rs`) | Every GUI WCS/stock/rotary/target-body/carryover edit routes through `ProjectCommand`, guaranteeing transitive carryover invalidation + atomic Undo |
| **D1** | MCP `tool_setup_set_stock` lacks `RelativeCylinder`, clobbers untouched `RelativeBox` offsets with defaults, and skips `apply_setup_stock_transform`; MCP `tool_setup_set_rotary` cannot select `Simultaneous4Axis`; MCP `set_post`/`set_target_bodies`/`set_carryover` skip Undo; blank post IDs & cyclic carryover not rejected uniformly | `chip-mcp`, `chip-gui`, `chip-cli` | `ConfigureSetupStock`, `ConfigureSetupRotary`, `SetSetupPostProfile`, `SetSetupTargetBodies`, and `SetSetupCarryover` enforce full mode parity, field preservation, cycle/blank validation, and atomic Undo |
| **D3** | `ProjectDocument::remove_avoid_region` (`document.rs:665`) marks referencing ops `Dirty` directly without Rest Machining propagation; MCP `tool_keepout_manage("remove")` (`setups_workholding.rs:2038`) dirties *every op in every setup*; MCP `"add"` skips duplicate-ID checks & omits `fixture_ids`/`axial_clearance`/`suppressed`; CLI & MCP construct throwaway `UndoHistory::default()` | `chip-project`, `chip-cli`, `chip-gui`, `chip-mcp` | All 8 Keep-Out commands validate unique non-empty IDs and non-negative finite clearances, support full `fixture_ids`/`axial_clearance`/`suppressed`, prune stale links, run `mark_ops_dirty_with_rest_returning_ids` strictly on affected ops, and record real Undo |
| **D2** | **CLI `run_op_edit` (`op.rs:1032-1041`) resets ALL operations in the setup to `Clean` in-place** to compute `invalidated_op_ids`, silently wiping unrelated operations' `Dirty` status | `chip-cli` (`op.rs:1032-1041`) | `UpdateOperationConfig` computes & returns exact `invalidated_op_ids` via `mark_ops_dirty_with_rest_returning_ids` without touching unrelated operations' `runtime_status` |
| **D2** | **CLI `run_advisor_fix` (`advisor.rs:338`) omits `mark_ops_dirty_with_rest`** (leaving downstream Rest Machining ops stale); **MCP `tool_advisor_fix` (`ops_pipeline.rs:627`) fails to skip suppressed ops** and bypasses Undo | `chip-cli` (`advisor.rs`), `chip-mcp` (`ops_pipeline.rs`) | `ApplyMachinabilityFix` uniformly skips suppressed operations, records Undo, and runs `mark_ops_dirty_with_rest_returning_ids` |
| **D2** | **MCP `tool_op_add` (`ops_pipeline.rs:340`) skips duplicate-ID validation**; **MCP `apply_op_edits` (`ops_pipeline.rs:84-96`) skips `is_compatible_with_tool` and workpiece material preset matching**; CLI `run_op_add` (`op.rs:926`) & MCP `tool_op_add` (`:340`) drop into `legacy_doc_mut()` | `chip-cli` (`op.rs`), `chip-mcp` (`ops_pipeline.rs`) | `AddOperation { explicit_id, tool_id }` validates unique IDs & compatible tool assignment natively (dropping CLI `legacy_doc_mut -> 0` and MCP `legacy_doc_mut -> 1`); `AssignOperationTool` enforces compatibility + tool embedding + material preset selection everywhere |
| **D2** | GUI manual holding tab placement (`placement_modes.rs:138,159`) calls `op_mut.mark_dirty()` directly, omitting Rest Machining invalidation | `chip-gui` (`placement_modes.rs`) | `SetOperationHoldingTabs` validates `Contour2D` & normalized positions, records Undo, and runs `mark_ops_dirty_with_rest_returning_ids` |

---

## Finalized `20` Core CAM `ProjectCommand` Specification (Zero `ReplaceSetupConfig` Escape Hatch)

*(Plus backward-compatible additive fields on existing lifecycle commands: `ProjectCommand::AddSetup { #[serde(default, skip_serializing_if = "Option::is_none")] explicit_id: Option<String>, post_profile: Option<String> }` and `ProjectCommand::AddOperation { #[serde(default, skip_serializing_if = "Option::is_none")] explicit_id: Option<String>, tool_id: Option<ToolId> }`, retiring CLI `setup/crud.rs:109`, CLI `op.rs:926`, and MCP `ops_pipeline.rs:340` `legacy_doc_mut()` calls completely!)*

### Domain D1 — Setup Configuration (`6` Commands)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `ConfigureSetupStock` | `setup_idx: usize`, `stock: Option<StockConfig>`, `stock_transform: Option<StockTransform>` | `SetupStockConfigured { setup_idx, setup_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `EmptyUpdate`, `InvalidStockConfig`, `NonFiniteCoordinate` | Validates positive finite dimensions & non-negative offsets across all 4 `StockConfig` modes (`RelativeBox`, `FixedBox`, `RelativeCylinder`, `FixedCylinder`) + `StockTransform::validate()`; zero-Undo no-op when unchanged; runs `mark_setup_and_carryover_dependents_dirty` |
| 2 | `ConfigureSetupWcs` | `setup_idx: usize`, `wcs_slot: Option<WorkOffsetSlot>`, `wcs: Option<WcsConfig>`, `heights: Option<SetupHeights>`, `emit_probe_datum_macro: Option<bool>` | `SetupWcsConfigured { setup_idx, setup_id, wcs_slot, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `EmptyUpdate`, `FixturePinNotFound`, `NonFiniteCoordinate` | Validates `WcsOriginMode::FixtureDatumPin` against `setup.fixtures` (`FixturePlate` + `pin_id`) and finite offsets/clock/heights; zero-Undo no-op when unchanged; runs `mark_setup_and_carryover_dependents_dirty` |
| 3 | `ConfigureSetupRotary` | `setup_idx: usize`, `rotary: RotaryConfig` | `SetupRotaryConfigured { setup_idx, setup_id, mode, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `InvalidRotaryConfig` | Supports `Disabled3Axis`, `Indexed3Plus1`, and `Simultaneous4Axis`; validates positive finite chuck diameter/length & radial clearance; calls `sync_rotary_fixtures_from_rotary()`; runs `mark_setup_and_carryover_dependents_dirty` |
| 4 | `SetSetupPostProfile` | `setup_idx: usize`, `post_profile: String` | `SetupPostProfileUpdated { setup_idx, setup_id, old_post_profile, new_post_profile, changed }` | `SetupOutOfRange`, `EmptyName` | Trims and rejects empty post-profile IDs; zero-Undo no-op when unchanged; preserves `OperationStatus::Clean` on existing toolpaths (matching `RenameSetup`) |
| 5 | `SetSetupTargetBodies` | `setup_idx: usize`, `target_bodies: Vec<BodyId>` | `SetupTargetBodiesUpdated { setup_idx, setup_id, target_bodies, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange` | Canonicalizes (`sort` + `dedup`) `target_bodies`; zero-Undo no-op when unchanged; runs `mark_setup_and_carryover_dependents_dirty` |
| 6 | `SetSetupCarryover` | `setup_idx: usize`, `carryover_from_setup_id: Option<String>` | `SetupCarryoverUpdated { setup_idx, setup_id, carryover_from_setup_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `UnknownSetupId`, `CarryoverCycle` | Validates upstream setup existence; rejects self-carryover and transitive carryover cycles before mutating; zero-Undo no-op when unchanged; runs `mark_setup_and_carryover_dependents_dirty` |

### Domain D3 — Keep-Out / Shared Avoid Regions (`8` Commands)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 7 | `AddSharedKeepOut` | `id: Option<String>`, `name: Option<String>`, `selections: Vec<GeometrySelectionItem>`, `fixture_ids: Vec<String>`, `radial_clearance: Option<ParamLength>`, `axial_clearance: Option<ParamLength>`, `suppressed: bool`, `insert_at: Option<usize>`, `link_to_op: Option<(usize, usize)>` | `SharedKeepOutAdded { region_idx, region_id, name, linked_op_id, invalidated_op_ids }` | `EmptyId`, `DuplicateId`, `EmptyName`, `NegativeClearance`, `SlotOutOfRange`, `SetupOutOfRange`, `OperationOutOfRange` | Enforces unique non-empty ID, non-empty name, and non-negative finite clearances; supports atomic insertion (`insert_at`) and optional immediate link to `(setup_idx, op_idx)` with Rest Machining invalidation |
| 8 | `UpdateSharedKeepOut` | `region_id: String`, `name: Option<String>`, `selections: Option<Vec<GeometrySelectionItem>>`, `fixture_ids: Option<Vec<String>>`, `radial_clearance: Option<Option<ParamLength>>`, `axial_clearance: Option<Option<ParamLength>>`, `suppressed: Option<bool>` | `SharedKeepOutUpdated { region_id, changed, invalidated_op_ids }` | `KeepOutNotFound`, `EmptyName`, `NegativeClearance` | Validates region existence, non-empty name, and non-negative finite clearances; zero-Undo no-op when unchanged; marks referencing ops + downstream Rest Machining dependents `Dirty` without touching unrelated setups/ops; retires both keep-out `.suppressed =` allowlist entries |
| 9 | `RemoveSharedKeepOut` | `region_id: String` | `SharedKeepOutRemoved { removed_id, removed_name, remaining_regions, invalidated_op_ids }` | `KeepOutNotFound` | Removes region, prunes `shared_region_ids` across all setups/ops, and runs `mark_ops_dirty_with_rest_returning_ids` strictly on affected ops (leaving unrelated ops & setups `Clean`) |
| 10 | `ReorderSharedKeepOut` | `from_idx: usize`, `to_slot: usize` | `SharedKeepOutReordered { from_idx, to_idx, changed }` | `KeepOutIndexOutOfRange`, `SlotOutOfRange` | No-op slot (`to_slot == from_idx \|\| to_slot == from_idx + 1`) records zero Undo and returns `changed: false`; otherwise moves via internal `move_avoid_region_to_slot_in_project` |
| 11 | `SetOperationKeepOutLink` | `setup_idx: usize`, `op_idx: usize`, `region_id: String`, `linked: bool` | `OperationKeepOutLinkUpdated { setup_idx, op_idx, op_id, region_id, linked, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `KeepOutNotFound` | Idempotent link/unlink with zero-Undo no-op when state already matches; runs `mark_ops_dirty_with_rest_returning_ids` |
| 12 | `SetSetupKeepOutForAllOps` | `setup_idx: usize`, `region_id: Option<String>`, `linked: bool`, `avoid_all_fixtures: Option<bool>` | `SetupKeepOutAppliedToAllOps { setup_idx, setup_id, region_id, linked, avoid_all_fixtures, changed_op_count, invalidated_op_ids }` | `SetupOutOfRange`, `KeepOutNotFound`, `InvalidKeepOutBatch` | Single atomic Undo across all ops in `setup_idx`; zero-Undo no-op when zero ops change; propagates Rest Machining invalidation |
| 13 | `PromoteLocalKeepOutToShared` | `setup_idx: usize`, `op_idx: usize`, `name: Option<String>` | `LocalKeepOutPromotedToShared { setup_idx, op_idx, op_id, region_id, name, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `EmptyName`, `EmptyLocalKeepOut` | Converts non-empty local avoid selections/fixtures/clearances into a new shared keep-out region, clears local avoid, links new ID to `(setup_idx, op_idx)`, and invalidates with Rest propagation |
| 14 | `DetachSharedKeepOutToLocal` | `setup_idx: usize`, `op_idx: usize`, `region_id: String` | `SharedKeepOutDetachedToLocal { setup_idx, op_idx, op_id, region_id, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `KeepOutNotFound`, `KeepOutNotLinked` | Copies shared keep-out selections/fixtures/clearances into `op.avoid`, removes `region_id` from `op.avoid.shared_region_ids` while keeping the shared region intact, and invalidates with Rest propagation |

### Domain D2 — Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (`6` Commands)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 15 | `UpdateOperationConfig` | `setup_idx: usize`, `op_idx: usize`, `operation: Operation`, `undo_label: Option<String>`, `embed_tools: Vec<Tool>` | `OperationConfigUpdated { setup_idx, op_idx, op_id, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `EmptyName`, `DuplicateId`, `IncompatibleTool`, `InvalidFeedOverride`, `NonFiniteCoordinate` | Validates non-blank trimmed `name`, non-empty unique `id` (if changed), finite positive `feed_overrides` (`spindle_rpm`, `cutting_feed_mm_min`, `plunge_feed_mm_min`), compatible embedded cutter/clearing tool, embeds `embed_tools`, records Undo, and returns exact `invalidated_op_ids` via `mark_ops_dirty_with_rest_returning_ids` **without modifying unrelated operations' `runtime_status`** (fixing CLI `run_op_edit`) |
| 16 | `AssignOperationTool` | `setup_idx: usize`, `op_idx: usize`, `tool: Tool`, `preset_id: Option<String>`, `clear_feed_overrides: bool` | `OperationToolAssigned { setup_idx, op_idx, op_id, tool_id, preset_id, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `IncompatibleTool` | Enforces `op.kind.is_compatible_with_tool(&tool)`, embeds `tool` into `doc.tools`, selects explicit or best matching preset for `effective_workpiece_material()` (falling back to `AUTO_MATERIAL_PRESET_ID`), optionally clears `feed_overrides`, records Undo, and runs `mark_ops_dirty_with_rest_returning_ids` |
| 17 | `SetOperationSelections` | `setup_idx: usize`, `op_idx: usize`, `target: SelectionTarget` (`Machining \| LocalAvoid`), `mode: SelectionEditMode` (`Replace \| Add \| Toggle \| Remove \| Clear`), `items: Vec<GeometrySelectionItem>` | `OperationSelectionsUpdated { setup_idx, op_idx, op_id, selection_count, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange` | Mutates `op.selections` or `op.avoid.selections` with deduplication (clearing stale `NeedsRepick` selections on machining picks), zero-Undo no-op when unchanged, atomic Undo, and `mark_ops_dirty_with_rest_returning_ids` |
| 18 | `SetOperationHoldingTabs` | `setup_idx: usize`, `op_idx: usize`, `enabled: Option<bool>`, `placement: Option<TabPlacementMode>`, `manual_anchors: Option<Vec<ManualTabAnchor>>`, `undo_label: Option<String>` | `OperationHoldingTabsUpdated { setup_idx, op_idx, op_id, tab_count, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `UnsupportedOperationStrategy`, `InvalidTabAnchor` | Validates `StrategyParams::Contour2D`, finite `s_norm` in `[0.0, 1.0]` & finite `world_point_mm`, zero-Undo no-op when unchanged, atomic Undo, and `mark_ops_dirty_with_rest_returning_ids` (fixing GUI `placement_modes.rs` missing Rest invalidation) |
| 19 | `ApplyMachinabilityFix` | `setup_idx: usize`, `op_idx: usize`, `fix: MachinabilityFix` | `MachinabilityFixApplied { setup_idx, op_idx, op_id, fix_label, applied, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `OperationSuppressed` | Uniformly refuses or skips suppressed operations (`op.suppressed == true` -> `CommandError::OperationSuppressed`, fixing MCP `tool_advisor_fix`), runs `apply_machinability_fix`, records Undo only when `applied == true`, and calls `mark_ops_dirty_with_rest_returning_ids` (fixing CLI `run_advisor_fix`) |
| 20 | `MaterializeOperationDerivedPreset` | `setup_idx: usize`, `op_idx: usize`, `tool_fallback: Option<Tool>`, `max_spindle_rpm: Option<f64>` | `OperationDerivedPresetMaterialized { setup_idx, op_idx, op_id, tool_id, preset_id, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `MissingOperationTool`, `NonFiniteCoordinate` | Embeds `tool_fallback` if operation's tool is not yet embedded, calls internal `materialize_derived_preset_for_op`, clears `feed_overrides`, records Undo, and calls `mark_ops_dirty_with_rest_returning_ids` |

---

## Verified LOC Headroom Guardrails (`HEAD = 02eb6b2d` / `v0.54.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC):

| File | Verified LOC (`02eb6b2d`) | Headroom to `2,500` | Phase 55 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/panels/setup_inspector/tests.rs` | `2,498` | `2` | **HARD DO-NOT-APPEND:** Keep completely untouched; place all new Setup Config command UI tests in sibling `crates/chip-gui/src/panels/setup_inspector/setup_config_command_tests.rs` (`p55-m2`) |
| `crates/chip-gui/src/panels/operation_inspector/tests.rs` | `2,206` | `294` | **DO-NOT-APPEND:** Only migrate the 3 existing keep-out helper unit calls in place; place all new D2 Operation Config / Tool / Advisor / Derived Preset command UI tests in sibling `crates/chip-gui/src/panels/operation_inspector/op_config_command_tests.rs` (`p55-m2`) |
| `crates/chip-mcp/src/executor/ops_pipeline.rs` | `2,152` | `348` | **PROACTIVE EXTRACTION (`p55-m4`):** Extract `tool_op_add`, `tool_op_edit`, `tool_op_select`, `tool_advisor_fix`, and `apply_op_edits` into sibling `crates/chip-mcp/src/executor/op_config_advisor.rs` so `ops_pipeline.rs` drops below `1,700` LOC with wide headroom |
| `crates/chip-gui/src/panels/setup_inspector/stock_tab.rs` | `2,139` | `361` | Safe headroom; keep stock/carryover edits minimal and test additions in sibling `setup_config_command_tests.rs` (`p55-m2`) |
| `crates/chip-project/src/mutations.rs` | `2,105` | `395` | **SHRINKS (`2,105 -> ~1,650` LOC):** Move keep-out helpers (`~250` LOC) into `crates/chip-project/src/commands/keepout.rs` (`p55-m1`, locked `pub(crate)` in `p55-m5`) |
| `crates/chip-mcp/src/executor/setups_workholding.rs` | `2,081` | `419` | **PROACTIVE EXTRACTION (`p55-m4`):** Extract `tool_setup_set_stock`, `tool_setup_set_wcs`, `tool_setup_set_rotary`, and `tool_keepout_manage` into sibling `crates/chip-mcp/src/executor/keepout_setup_config.rs` so `setups_workholding.rs` drops below `1,650` LOC with wide headroom |
| `crates/chip-gui/src/app/pane_behavior.rs` | `1,948` | `552` | Safe headroom; replace inline WCS 27-pt anchor (`L532–L543`), Operation Inspector dispatch (`L1281`), and Diagnostics `ApplyMachinabilityFix` (`L1922`) with `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-project/src/document.rs` | `1,838` | `662` | Safe headroom; flip `apply_setup_stock_transform`, `avoid_region_mut`, `remove_avoid_region`, and `materialize_derived_preset_for_op` to `pub(crate)` in `p55-m5` |
| `crates/chip-project/src/session.rs` | `1,668` | `832` | **SHRINKS (`1,668 -> ~320` LOC):** Extract command enums, handlers, and tests into `crates/chip-project/src/commands/{mod,setup_lifecycle,op_lifecycle,setup_config,keepout,op_config,tests}.rs` (`p55-m1`) |
| `crates/chip-cli/src/commands/op.rs` | `1,490` | `1,010` | Safe headroom; migrate `run_op_add`, `run_op_edit`, and `run_op_select` onto `ProjectSession::execute`, dropping the final CLI `legacy_doc_mut` to `0` (`p55-m3`) |
| `crates/chip-gui/src/app/viewport_controller/picking.rs` | `1,460` | `1,040` | Safe headroom; route WCS feature picks, stock transform picks, keep-out face picks, and operation machining/local-avoid picks (`L284, L300`) through `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-gui/src/panels/setup_inspector/mod.rs` | `1,210` | `1,290` | Safe headroom; route D1 commit diffs through `ConfigureSetupStock`/`ConfigureSetupWcs`/`ConfigureSetupRotary`/`SetSetupPostProfile`/`SetSetupTargetBodies`/`SetSetupCarryover` (`p55-m2`) |
| `crates/chip-gui/src/panels/operation_inspector/tool_tab.rs` | `1,104` | `1,396` | Safe headroom; route cutter selection & derived-preset materialization actions cleanly through `AssignOperationTool` & `MaterializeOperationDerivedPreset` (`p55-m2`) |
| `crates/chip-gui/src/panels/browser/mod.rs` | `1,067` | `1,433` | Safe headroom; route keep-out actions through `ProjectSession::execute`, retiring GUI keep-out `.suppressed =` allowlist entry (`p55-m2`) |
| `crates/chip-gui/src/app/headless_api/pipeline.rs` | `1,032` | `1,468` | Safe headroom; route keep-out promote/create/detach through `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-cli/src/commands/setup/{pose_rotary.rs,stock_wcs.rs}` | `749` / `746` | `1,751+` | Safe headroom; route D1 setup config subcommands through `ProjectSession::execute` (`p55-m3`) |
| `crates/chip-gui/src/panels/operation_inspector/mod.rs` | `688` | `1,812` | Safe headroom; migrate `show_operation_inspector_with_reports` onto `doc_session: &mut ProjectSession`, routing D2 & D3 edits through `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-cli/src/commands/keepout.rs` | `681` | `1,819` | Safe headroom; route all keep-out subcommands through `ProjectSession::execute`, retiring CLI keep-out `.suppressed =` allowlist entry & throwaway `UndoHistory::default()` (`p55-m3`) |
| `crates/chip-gui/src/app/headless_api/{setup_sketch.rs,profiles_tools.rs,workholding.rs,analysis.rs}` | `679` / `588` / `308` / `296` | `1,821+` | Safe headroom; route all D1, D3, and D2 headless hooks (`add_op`, `edit_parallel3d_stepover`, `edit_stepdown`, `assign_op_tool`, `materialize_derived_preset`, `apply_machinability_fix`, keep-out & setup config) through `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-gui/src/app/self_test.rs` | `590` | `1,910` | Safe headroom; route post profile (`L378`) and advisor fix (`L300`) through `ProjectSession::execute` (`p55-m2`) |
| `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` | `519` | `1,981` | Safe headroom; remove 4 migrated D1/D3 tools from transitional dirtying fallback & replace whole-setup `mark_ops_dirty_with_rest` with per-op `mark_dirty()` (`p55-m5`) |
| `crates/chip-project/tests/command_encapsulation_guard.rs` | `513` | `1,987` | Safe headroom; add `14` newly locked helpers (`8 -> 22`), delete 2 keep-out `.suppressed =` allowlist entries, and tighten zero-slack ceilings (`p55-m5`) |
| `crates/chip-cli/src/commands/advisor.rs` | `416` | `2,084` | Safe headroom; route `run_advisor_fix` through `ProjectSession::execute(ProjectCommand::ApplyMachinabilityFix)` (`p55-m3`) |
| `crates/chip-gui/src/panels/keepout_inspector.rs` | `404` | `2,096` | Safe headroom; migrate `show_keepout_inspector` onto `&mut ProjectSession` (`p55-m2`) |
| `crates/chip-cli/src/commands/setup/crud.rs` | `334` | `2,166` | Safe headroom; drop `legacy_doc_mut()` via `AddSetup { explicit_id, post_profile }` (`p55-m3`) |
| `crates/chip-gui/src/app/viewport_controller/placement_modes.rs` | `322` | `2,178` | Safe headroom; route manual holding tab add/remove (`L126–L159`) through `ProjectCommand::SetOperationHoldingTabs` (`p55-m2`) |
| `crates/chip-project/src/lib.rs` | `118` | `2,382` | Safe headroom; remove `10` locked helper re-exports in `p55-m5` |
| `crates/chip-cli/src/commands/setup/mod.rs` | `99` | `2,401` | Shrinks further by deleting duplicate `mark_setup_and_carryover_dirty` (`p55-m3`) |

---

## Verified `pub(crate)` Encapsulation Lock List (`14` Newly Locked Helpers in `p55-m5`)

Grep verification across all 21 workspace crates confirmed exact external callers for every D1, D3, and D2 helper:

| Domain | Helper | Location | Locked to `pub(crate)` in `p55-m5`? | Verification Notes |
| :-: | :--- | :--- | :-: | :--- |
| **D1** | `ProjectDocument::apply_setup_stock_transform` | `document.rs` | **YES (#1)** | `0` external callers after `p55-m2` (`picking.rs` / `setup_sketch.rs`) & `p55-m3` (`stock_wcs.rs`) |
| **D1** | `ProjectDocument::mark_setup_and_carryover_dependents_dirty` | `document.rs` | *Deferred to D5* | Retains `pub` strictly for `2` audited D5 callers in `chip-gui` (`setup_inspector/mod.rs:827` `ClearNest` & `viewport_sync.rs:1074` part-gizmo drag); CLI duplicate `setup/mod.rs:38` is deleted in `p55-m3` |
| **D3** | `mark_shared_avoid_dependents_dirty`, `move_avoid_region_to_slot_in_project`, `promote_local_avoid_to_shared`, `create_and_link_shared_avoid`, `detach_shared_avoid_to_local`, `toggle_shared_avoid_link`, `set_shared_avoid_for_all_setup_ops`, `next_shared_avoid_id_and_name` | `commands/keepout.rs` (moved from `mutations.rs`; `8` re-exports removed from `lib.rs`) | **YES (#2–#9)** | `0` external callers after `p55-m2`–`p55-m5` |
| **D3** | `ProjectDocument::avoid_region_mut`, `ProjectDocument::remove_avoid_region` | `document.rs` | **YES (#10–#11)** | `0` external callers after `p55-m2`–`p55-m5` |
| **D2** | `invalidate_changed_rest_dependents` | `mutations.rs` (re-export removed from `lib.rs`) | **YES (#12)** | Already has **`0` external callers** on `v0.54.0` |
| **D2** | `ProjectDocument::materialize_derived_preset_for_op` | `document.rs` | **YES (#13)** | `0` external callers after `p55-m2` (`operation_inspector/mod.rs`, `profiles_tools.rs`) & `p55-m5` (`analysis_guards.rs`) |
| **D2** | `mark_ops_dirty_with_rest` | `mutations.rs` (re-export removed from `lib.rs`) | **YES (#14)** | `0` external callers after `p55-m2`–`p55-m5` AND replacing `mcp_bridge/dispatch.rs:342`'s whole-setup `mark_ops_dirty_with_rest(setup, &(0..len))` with the mathematically identical `for op in &mut setup.operations { op.mark_dirty(); }` |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.54.0 / 02eb6b2d — Phase 55 planning baseline + 3 new @ignore .feature files [38 scenarios])
 │
 ├── Wave 1 (Core Modularization & 20 Core CAM Commands — 1 Worktree):
 │    └── p55-m1 (crates/chip-project/src/{session.rs,lib.rs,mutations.rs,document.rs,
 │                commands/{mod,setup_lifecycle,op_lifecycle,setup_config,keepout,op_config,tests}.rs};
 │                all 20 D1+D3+D2 commands + additive AddSetup & AddOperation fields;
 │                14 helpers stay `pub` during Wave 1/Wave 2 for parallel builds)
 │
 ├── Wave 2 (3 Completely Disjoint Parallel Worktrees after p55-m1 lands):
 │    ├── p55-m2 (crates/chip-gui/ ONLY — all 37 D1+D3+D2 GUI direct sites: setup_inspector,
 │    │           pane_behavior.rs [WCS anchor click, Op Inspector, Diagnostics Advisor Fix],
 │    │           picking.rs [WCS, stock transform, keep-out, machining/avoid selections],
 │    │           placement_modes.rs [manual tabs], keepout_inspector.rs, browser/{mod,drag_reorder}.rs,
 │    │           operation_inspector/{mod,tool_tab,avoid_card,tests}.rs, menus/modals/self_test,
 │    │           headless_api/*; new tests strictly in setup_config_command_tests.rs &
 │    │           op_config_command_tests.rs!)
 │    ├── p55-m3 (crates/chip-cli/ + CLI Reference & skills/chipcutter-cli/ ONLY —
 │    │           all 16 D1+D3+D2 CLI direct sites in setup/{crud,stock_wcs,pose_rotary}.rs,
 │    │           keepout.rs, op.rs, & advisor.rs; CLI legacy_doc_mut -> 0; delete duplicate
 │    │           setup/mod.rs:38 carryover helper; fix run_op_edit status-wiping bug &
 │    │           run_advisor_fix missing Rest invalidation)
 │    └── p55-m4 (crates/chip-mcp/ ONLY — all 10 D1+D3+D2 MCP direct sites in
 │                setups_workholding.rs [proactive keepout_setup_config.rs extraction] &
 │                ops_pipeline.rs [proactive op_config_advisor.rs extraction]; MCP
 │                legacy_doc_mut 3 -> 1; fixes all audited D1/D3/D2 MCP safety & parity bugs)
 │
 └── Wave 3 (Encapsulation Lock, BDD Migration, 4-Driver Parity, & Gate — 1 Worktree):
      └── p55-m5 (flip all 14 migrated pub helpers to `pub(crate)`, trim 4 migrated tools from
                  gui mcp_bridge/dispatch.rs fallback, tighten command_encapsulation_guard.rs
                  ceilings & delete both keep-out `.suppressed =` NON_LIFECYCLE_ALLOWLIST entries,
                  migrate 32 D1/D3/D2 BDD direct sites, wire & untag all 38 incoming @ignore
                  scenarios across 3 new .feature files on all 4 drivers, add p55_negative_tests.rs,
                  keep 18/18 honesty_guards at 0 allowlists, sync specs/{01,03,05,08,09,10,12,13},
                  refresh progression + Command Burndown + step graph, streamlined single-pass gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files (Strictly Disjoint Per Wave) |
| :--- | :---: | :--- | :--- |
| `p55-m1` | 1 | `phase-55-m1` / `../ChipCutter-wt-p55-m1` | `crates/chip-project/src/{session.rs,lib.rs,mutations.rs,document.rs}`, `crates/chip-project/src/commands/{mod,setup_lifecycle,op_lifecycle,setup_config,keepout,op_config,tests}.rs` (plus minimal `explicit_id: None` / `post_profile: None` / `tool_id: None` field alignment on existing `AddSetup`/`AddOperation` struct literals so `--workspace` compiles cleanly at end of Wave 1) |
| `p55-m2` | 2 | `phase-55-m2` / `../ChipCutter-wt-p55-m2` | `crates/chip-gui/` ONLY (`panels/setup_inspector/{mod.rs,stock_tab.rs,setup_config_command_tests.rs}`, `panels/keepout_inspector.rs`, `panels/browser/{mod.rs,drag_reorder.rs}`, `panels/operation_inspector/{mod.rs,tool_tab.rs,avoid_card.rs,tests.rs,op_config_command_tests.rs}`, `app/{pane_behavior.rs,menus.rs,modals.rs,self_test.rs,viewport_controller/{picking.rs,placement_modes.rs},headless_api/{mod.rs,setup_sketch.rs,fixture_plate.rs,workholding.rs,pipeline.rs,analysis.rs,profiles_tools.rs}}`) |
| `p55-m3` | 2 | `phase-55-m3` / `../ChipCutter-wt-p55-m3` | `crates/chip-cli/` (`commands/setup/{mod.rs,crud.rs,stock_wcs.rs,pose_rotary.rs,tests.rs}`, `commands/keepout.rs`, `commands/op.rs`, `commands/advisor.rs`, `tests/`) + CLI Reference (`docs/cli-reference.md`, web docgen) & `skills/chipcutter-cli/` ONLY |
| `p55-m4` | 2 | `phase-55-m4` / `../ChipCutter-wt-p55-m4` | `crates/chip-mcp/` ONLY (`executor/{mod.rs,setups_workholding.rs,keepout_setup_config.rs,ops_pipeline.rs,op_config_advisor.rs}`, `catalog/` for optional schema parity descriptions) |
| `p55-m5` | 3 | `phase-55-m5` / `../ChipCutter-wt-p55-m5` | `crates/chip-project/src/{lib.rs,document.rs,mutations.rs,commands/keepout.rs}`, `crates/chip-project/tests/{command_encapsulation_guard.rs,m85_avoid_keepout_regions.rs}`, `crates/chip-gui/src/app/mcp_bridge/dispatch.rs`, `behavior/setups/{setup_configuration_command_parity.feature,keepout_region_command_parity.feature}`, `behavior/cam/operation_config_and_advisor_command_parity.feature`, `crates/chip-bdd/` (`driver/`, `steps/`, `p55_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{01,03,05,08,09,10,12,13}` |

---

## Baseline (`v0.54.0`) vs. Phase 55 Targets

| Metric | Verified `v0.54.0` Baseline (`02eb6b2d`) | Phase 55 Target (`p55-m5`) |
| :--- | :--- | :--- |
| Typed `ProjectCommand` catalog (`chip-project`) | `11` commands in monolithic `session.rs` (`1,668` LOC) | **`31` commands** (`+20` D1+D3+D2 commands) organized modularly in `crates/chip-project/src/commands/` (`session.rs ~320` LOC) |
| `pub(crate)`-locked mutation helpers | `8` lifecycle helpers | **`22` locked helpers** (`+14`: `1` D1 + `10` D3 + `3` D2; CLI `setup/mod.rs:38` duplicate deleted) |
| `NON_LIFECYCLE_ALLOWLIST` in `command_encapsulation_guard.rs` | `3` entries (`browser/mod.rs`, `keepout.rs`, `generate.rs`) | **`1` entry** (`generate.rs` temporary `--op` filter only; both keep-out `.suppressed =` entries deleted!) |
| CLI & MCP `legacy_doc_mut` escape hatches | `chip-cli: 2`, `chip-mcp: 3` | **`chip-cli: 0` (`100%` retired!)**, **`chip-mcp: 1`** (single dispatch line for unmigrated D4–D8 tools) |
| Command Architecture Burndown (total direct sites) | **`478`** (`160` GUI / `57` CLI / `38` MCP / `223` BDD = `58.3%` routed) | **`~383` direct sites** (`-95`, **`-20%`**: `~123` GUI / `~41` CLI / `~28` MCP / `~191` BDD; zero-slack ceilings locked in `command_encapsulation_guard.rs`) |
| Active BDD scenarios (`behavior/`) | `1,459` Active across `150` `.feature` files (`0` `@ignore`, `0` `@disabled`, `0` NYS) | **`1,497` Active across `153` `.feature` files** (`+38` incoming cross-surface parity scenarios across `3` new files; all `150` pre-existing `.feature` files untouched; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `18 / 18` passing (`0` allowlists) | **`18 / 18` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` files `> 2,500` LOC** (`session.rs` & `mutations.rs` shrunk; `setups_workholding.rs` & `ops_pipeline.rs` extracted; `setup_inspector/tests.rs` untouched; `operation_inspector/tests.rs` not appended) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`38` Expanded Scenarios Across `3` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 55 planning baseline, strictly follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using pure CNC Machinist vocabulary (zero internal Rust, crate, struct, or flag jargon), monotonic `Given* -> When+ -> Then+` flow, single-target `When`, atomic current-state `Then` (zero `"while"` clauses), independent distinct randomized variables where ranges overlap, separated positive/negative and standalone Undo scenarios, and pass **`18 / 18` `honesty_guards`** at **`0` allowlists** and **`4 / 4` behavior meta audits** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/setups/setup_configuration_command_parity.feature`](../../behavior/setups/setup_configuration_command_parity.feature) | CNC Machinist | 7 | `14` | `p55-m1`–`p55-m4`, wired & untagged in `p55-m5` |
| [`behavior/setups/keepout_region_command_parity.feature`](../../behavior/setups/keepout_region_command_parity.feature) | CNC Machinist | 7 | `12` | `p55-m1`–`p55-m4`, wired & untagged in `p55-m5` |
| [`behavior/cam/operation_config_and_advisor_command_parity.feature`](../../behavior/cam/operation_config_and_advisor_command_parity.feature) | CNC Machinist | 8 | `12` | `p55-m1`–`p55-m4`, wired & untagged in `p55-m5` |
| **Total** | | **22** | **`38`** | All untagged to `0` `@ignore` in `p55-m5` |

---

## Milestones

### Milestone p55-m1 — `commands/` Modularization & 20 Core CAM Commands ([`001-commands-module-and-core-cam-commands.md`](001-commands-module-and-core-cam-commands.md))
- Modularize `crates/chip-project/src/session.rs` (`1,668` LOC) and move keep-out helpers out of `mutations.rs` (`2,105` LOC) into `crates/chip-project/src/commands/{mod,setup_lifecycle,op_lifecycle,setup_config,keepout,op_config,tests}.rs`.
- Add all **`20` Core CAM `ProjectCommand` variants** (`6` D1 Setup Config + `8` D3 Keep-Out Regions + `6` D2 Operation Config / Advisor) plus additive `explicit_id`/`post_profile` on `AddSetup` and `explicit_id`/`tool_id` on `AddOperation`, backed by exhaustive unit & serde round-trip tests while keeping the `14` migrated `pub` helpers temporarily `pub` through Wave 2.

### Milestone p55-m2 — Desktop GUI Core CAM Command Adoption ([`002-gui-core-cam-command-adoption.md`](002-gui-core-cam-command-adoption.md))
- Migrate all **`37` D1 + D3 + D2 GUI direct sites** (`setup_inspector`, `pane_behavior.rs`, `picking.rs`, `placement_modes.rs`, `keepout_inspector.rs`, `browser/{mod.rs,drag_reorder.rs}`, `operation_inspector/{mod.rs,tool_tab.rs,avoid_card.rs,tests.rs}`, `menus.rs`/`modals.rs`/`self_test.rs`, and `headless_api/*`) onto `ProjectSession::execute`, retiring the GUI keep-out `.suppressed =` allowlist entry and fixing viewport WCS anchor carryover invalidation & manual-tab Rest invalidation.
- Keep `setup_inspector/tests.rs` (`2,498` LOC) untouched and `operation_inspector/tests.rs` (`2,206` LOC) non-appended; place new tests in sibling `setup_config_command_tests.rs` and `op_config_command_tests.rs`.

### Milestone p55-m3 — CLI Core CAM Command Adoption ([`003-cli-core-cam-command-adoption.md`](003-cli-core-cam-command-adoption.md))
- Migrate all **`16` D1 + D3 + D2 CLI direct sites** (`setup/{crud,stock_wcs,pose_rotary}.rs`, `keepout.rs`, `op.rs`, and `advisor.rs`) onto `ProjectSession::execute`, dropping **CLI `legacy_doc_mut` to `0`**, fixing CLI `run_op_edit`'s unrelated-op status-wiping bug and `run_advisor_fix`'s missing Rest Machining invalidation, and retiring the CLI keep-out `.suppressed =` allowlist entry and throwaway `UndoHistory::default()`.
- Delete duplicate `mark_setup_and_carryover_dirty` from `setup/mod.rs:38` and keep `cli_docs_parity` & `cli_skill_parity` green.

### Milestone p55-m4 — MCP Core CAM Command Adoption ([`004-mcp-core-cam-command-adoption.md`](004-mcp-core-cam-command-adoption.md))
- Migrate all **`10` D1 + D3 + D2 MCP direct sites** in `setups_workholding.rs` (proactively extracting `keepout_setup_config.rs`) and `ops_pipeline.rs` (proactively extracting `op_config_advisor.rs`) onto `ProjectSession::execute`, dropping **MCP `legacy_doc_mut` from `3 -> 1`** and keeping both source files well below `1,750` LOC.
- Close every audited MCP D1, D3, and D2 safety and parity defect (downstream carryover invalidation, `RelativeCylinder`, preserving untouched `RelativeBox` offsets, `apply_setup_stock_transform`, `Simultaneous4Axis`, keep-out metadata/ID/Rest-invalidation parity, `op_add` duplicate-ID validation, `op_edit` tool compatibility & material preset matching, `advisor_fix` skipping suppressed ops, Undo recording, and retiring throwaway `UndoHistory::default()`).

### Milestone p55-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate ([`005-encapsulation-lock-bdd-parity-and-gate.md`](005-encapsulation-lock-bdd-parity-and-gate.md))
- Lock all **`14` migrated `pub` helpers** to `pub(crate)`, remove `10` re-exports from `chip-project/src/lib.rs`, trim the 4 newly migrated tools from GUI `mcp_bridge/dispatch.rs`'s transitional fallback, tighten zero-slack ceilings across GUI/CLI/MCP in `command_encapsulation_guard.rs` (`chip-cli` `legacy_doc_mut == 0`, `chip-mcp` `legacy_doc_mut == 1`), and delete both keep-out `.suppressed =` entries from `NON_LIFECYCLE_ALLOWLIST`.
- Migrate the **`32` D1/D3/D2 BDD direct sites** onto `ProjectSession::execute` / `BddDriver` (`478 -> ~383` total direct sites), wire & untag all **`38` incoming `@ignore` scenarios** across all `3` new `.feature` files on all 4 drivers with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p55_negative_tests.rs`), synchronize `specs/{01,03,05,08,09,10,12,13}`, refresh progression / Command Burndown / step graph, and pass the streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] `crates/chip-project/src/commands/` modularizes `session.rs` (`~320` LOC) and shrinks `mutations.rs`, serving all `31` typed `ProjectCommand` variants (`11` existing + `20` new D1/D3/D2 commands + additive `AddSetup`/`AddOperation` fields) with `serde` round-trip support, carryover/cycle/fixture-pin/keep-out/tool/feed/tab/suppressed-advisor validation, scoped Rest Machining invalidation, and atomic Undo/Redo (`p55-m1`).
- [x] All `63` front-end D1 + D3 + D2 direct sites (`37` GUI, `16` CLI, `10` MCP) execute exclusively through `ProjectSession::execute`, closing every audited cross-surface carryover, stock, rotary, keep-out, operation-edit, tool-assignment, holding-tab, advisor-fix, and Undo divergence, with CLI `legacy_doc_mut == 0` and MCP `legacy_doc_mut == 1` (`p55-m2`, `p55-m3`, `p55-m4`).
- [x] All `14` migrated `pub` helpers are locked to `pub(crate)` (removed from `chip_project`'s public API; `22` locked helpers total at `0` external references), `crates/chip-project/tests/command_encapsulation_guard.rs` enforces tightened zero-slack ceilings across GUI (`28/76/19/3` = `126`), CLI (`0/0/3/39` = `42`), and MCP (`1/0/26/1` = `28`) and retains only `cli/generate.rs` in `NON_LIFECYCLE_ALLOWLIST`, and `54` D1/D3/D2 BDD direct sites are retired (`478 -> 365` total direct sites, `70.4%` command-routed) (`p55-m5`).
- [x] All `38` incoming Phase 55 `@ignore` scenarios across `setup_configuration_command_parity.feature` (`14`), `keepout_region_command_parity.feature` (`12`), and `operation_config_and_advisor_command_parity.feature` (`12`) are wired and untagged across all 4 drivers (`1,497` Active scenarios across `153` `.feature` files; `4,290/4,290` per seed = `12,870/12,870` across 3 seeds; `0` edits to all `150` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by deterministic negative-assertion verifiers in `crates/chip-bdd/src/p55_negative_tests.rs` (`4/4` PASS) and `18 / 18` `honesty_guards` at `0` allowlists (`p55-m5`).
- [x] Streamlined single-pass verification gate passes cleanly (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `4/4` `command_encapsulation_guard`, deduplicated workspace tests, `chip-bdd` unit/meta/`honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.25%` L / `60.57%` B; `All 20: 80.31%` L / `60.43%` B; `5/5` proofs], parallel `bdd-report --driver all --seed-offset 1 --seeds 2` [`1,332.31s`], progression & step-graph `--check`, `104/104` Python unit tests), with `<= 2,500` LOC across every `.rs` source file, `0` new external crates, and synchronized `specs/{01,03,05,06,08,09,10,12,13}` (`p55-m5`).
