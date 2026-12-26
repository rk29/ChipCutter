[Phase 55 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p55-m1 — `commands/` Modularization & 20 Core CAM Commands

**Wave:** 1 *(Foundation — lands first on the Phase 55 branch before Wave 2 fans out into 3 completely disjoint parallel worktrees)*
**Branch / Worktree:** `phase-55-m1` / `../ChipCutter-wt-p55-m1`

---

## 1. Goal

Modularize `crates/chip-project/src/session.rs` (`1,668` LOC) and shrink `crates/chip-project/src/mutations.rs` (`2,105` LOC) by introducing a clean `crates/chip-project/src/commands/` directory mirroring `crates/chip-project/src/query/`, and implement all **`20` Core CAM typed `ProjectCommand` variants** covering **Setup Configuration (`D1`, `6` commands)**, **Keep-Out / Shared Avoid Regions (`D3`, `8` commands)**, and **Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (`D2`, `6` commands)**—plus optional backward-compatible `explicit_id` / `post_profile` fields on `ProjectCommand::AddSetup` and `explicit_id` / `tool_id` fields on `ProjectCommand::AddOperation`—with transactional pre-validation, transitive carryover invalidation, cycle rejection, `FixtureDatumPin` validation, unique keep-out & operation ID validation, tool-compatibility & material-preset enforcement, scoped Rest Machining invalidation, and exhaustive unit & `serde_json` round-trip tests.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-project/` + minimal field alignment on existing `AddSetup`/`AddOperation` struct literals so `--workspace` compiles cleanly at end of Wave 1):**
  - `crates/chip-project/src/session.rs` *(shrinks from `1,668` LOC -> `~320` LOC)*:
    - Retains `ProjectSession` (private `doc: ProjectDocument` & `history: UndoHistory`), constructors (`new`, `with_history_depth`, `from_parts`, `into_document`, `replace_document`), read-only `doc()`, `query()`, Undo/Redo accessors, transitional `legacy_*_mut()` bridges, and `execute(&mut self, cmd: ProjectCommand) -> Result<CommandOutcome, CommandError>` dispatching to `crate::commands::execute_project_command`.
  - `crates/chip-project/src/commands/` *(NEW module tree mirroring `crates/chip-project/src/query/`, keeping every file `< 800` LOC)*:
    - `commands/mod.rs`: `ProjectCommand`, `CommandOutcome`, `CommandError`, `SelectionTarget`, `SelectionEditMode`, shared validation helpers (trimmed non-empty ID/name checks, finite-value guards, setup/op bounds helpers), and `pub(crate) fn execute_project_command(&mut ProjectDocument, &mut UndoHistory, ProjectCommand) -> Result<CommandOutcome, CommandError>`.
    - `commands/setup_lifecycle.rs`: Relocates the 5 existing Setup Lifecycle handlers (`AddSetup`, `DuplicateSetup`, `RemoveSetup`, `ReorderSetup`, `RenameSetup`). Extends `AddSetup` with additive backward-compatible fields:
      - `#[serde(default, skip_serializing_if = "Option::is_none")] explicit_id: Option<String>` (validates non-empty trimmed & unique against `doc.setups[*].id`, returning `CommandError::EmptyId` / `CommandError::DuplicateId`).
      - `#[serde(default, skip_serializing_if = "Option::is_none")] post_profile: Option<String>` (validates non-empty trimmed, returning `CommandError::EmptyName { entity: "post profile" }`).
    - `commands/op_lifecycle.rs`: Relocates the 6 existing Operation Lifecycle handlers (`AddOperation`, `DuplicateOperation`, `RemoveOperation`, `ReorderOperation`, `SetOperationSuppressed`, `SetOperationBottomHeightWcs`). Extends `AddOperation` with additive backward-compatible fields:
      - `#[serde(default, skip_serializing_if = "Option::is_none")] explicit_id: Option<String>` (validates non-empty trimmed & unique within `doc.setups[setup_idx].operations`, returning `CommandError::EmptyId` / `CommandError::DuplicateId`—fixing MCP `tool_op_add`'s missing duplicate-ID check!).
      - `#[serde(default, skip_serializing_if = "Option::is_none")] tool_id: Option<ToolId>` (resolves cutter from `doc.tools` or `tool_library`, validates `op.kind.is_compatible_with_tool(&tool)` -> `CommandError::IncompatibleTool`, embeds cutter into `doc.tools`, and sets `op.preset_id` to the best material preset match!).
    - `commands/setup_config.rs`: Implements all **`6` D1 Setup Configuration handlers** (zero `ReplaceSetupConfig` escape hatch):
      1. `ConfigureSetupStock { setup_idx, stock: Option<StockConfig>, stock_transform: Option<StockTransform> }` -> `CommandOutcome::SetupStockConfigured`:
         - Validates `setup_idx` bounds; rejects if both `stock` and `stock_transform` are `None` (`CommandError::EmptyUpdate`); returns zero-Undo `changed: false` when values match current setup.
         - Validates all 4 `StockConfig` modes (`RelativeBox`, `FixedBox`, `RelativeCylinder`, `FixedCylinder` — positive finite dimensions, non-negative finite offsets, positive finite `round_increment_mm` / `sheet_thickness_z`) and `StockTransform::validate()` (`CommandError::InvalidStockConfig` / `CommandError::NonFiniteCoordinate`).
         - Records `"Configure Setup Stock"`, applies `stock` and/or `stock_transform`, and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
      2. `ConfigureSetupWcs { setup_idx, wcs_slot: Option<WorkOffsetSlot>, wcs: Option<WcsConfig>, heights: Option<SetupHeights>, emit_probe_datum_macro: Option<bool> }` -> `CommandOutcome::SetupWcsConfigured`:
         - Validates `setup_idx` bounds, at least one field is `Some`, finite `wcs.additional_offset_wcs` / orientation `extra_z_rot_deg`, and finite height offsets.
         - Validates `WcsOriginMode::FixtureDatumPin { fixture_id, pin_id, .. }` against `setup.fixtures` (`FixtureKind::FixturePlate` + pin existence -> `CommandError::FixturePinNotFound`).
         - Zero-Undo no-op when unchanged; records `"Configure Setup WCS"` and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)` whenever geometry/datum fields change.
      3. `ConfigureSetupRotary { setup_idx, rotary: RotaryConfig }` -> `CommandOutcome::SetupRotaryConfigured`:
         - Validates `setup_idx` bounds and finite positive `chuck_diameter`, `chuck_length`, and `clearance_radial_offset` (`CommandError::InvalidRotaryConfig`).
         - Zero-Undo no-op when unchanged; records `"Configure Setup Rotary"`, updates `setup.rotary`, calls `setup.sync_rotary_fixtures_from_rotary()`, and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
      4. `SetSetupPostProfile { setup_idx, post_profile: String }` -> `CommandOutcome::SetupPostProfileUpdated`:
         - Trims and rejects empty strings (`CommandError::EmptyName { entity: "post profile" }`).
         - Zero-Undo no-op when unchanged; records `"Change Post Profile"` and updates `setup.post_profile` **without** marking operations `Dirty`.
      5. `SetSetupTargetBodies { setup_idx, target_bodies: Vec<BodyId> }` -> `CommandOutcome::SetupTargetBodiesUpdated`:
         - Canonicalizes `target_bodies` (`sort_by_key(|b| b.0)` + `dedup()`).
         - Zero-Undo no-op when unchanged; records `"Set Setup Target Bodies"` and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
      6. `SetSetupCarryover { setup_idx, carryover_from_setup_id: Option<String> }` -> `CommandOutcome::SetupCarryoverUpdated`:
         - Validates upstream setup existence (`CommandError::UnknownSetupId`), rejects self-carryover (`src_id == setup.id`) and transitive cycles (`CommandError::CarryoverCycle`).
         - Zero-Undo no-op when unchanged; records `"Set Setup Stock Carryover"` and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
    - `commands/keepout.rs`: Absorbs keep-out helpers from `mutations.rs` and implements all **`8` D3 Keep-Out Region handlers**:
      7. `AddSharedKeepOut { id, name, selections, fixture_ids, radial_clearance, axial_clearance, suppressed, insert_at, link_to_op }` -> `CommandOutcome::SharedKeepOutAdded` (validates unique non-empty ID, non-empty name, non-negative finite clearances, `insert_at`, `link_to_op`; optional immediate link + Rest invalidation).
      8. `UpdateSharedKeepOut { region_id, name, selections, fixture_ids, radial_clearance, axial_clearance, suppressed }` -> `CommandOutcome::SharedKeepOutUpdated` (zero-Undo no-op when unchanged; scoped Rest invalidation leaving unrelated setups `Clean`).
      9. `RemoveSharedKeepOut { region_id }` -> `CommandOutcome::SharedKeepOutRemoved` (prunes stale `shared_region_ids`, calls `mark_ops_dirty_with_rest_returning_ids` strictly on affected ops — fixing both `document.rs:665` and MCP over-dirtying!).
      10. `ReorderSharedKeepOut { from_idx, to_slot }` -> `CommandOutcome::SharedKeepOutReordered` (zero-Undo no-op on adjacent slots).
      11. `SetOperationKeepOutLink { setup_idx, op_idx, region_id, linked }` -> `CommandOutcome::OperationKeepOutLinkUpdated` (idempotent link/unlink + Rest invalidation).
      12. `SetSetupKeepOutForAllOps { setup_idx, region_id, linked, avoid_all_fixtures }` -> `CommandOutcome::SetupKeepOutAppliedToAllOps` (single atomic Undo + Rest invalidation).
      13. `PromoteLocalKeepOutToShared { setup_idx, op_idx, name }` -> `CommandOutcome::LocalKeepOutPromotedToShared` (rejects empty local avoid -> `CommandError::EmptyLocalKeepOut`).
      14. `DetachSharedKeepOutToLocal { setup_idx, op_idx, region_id }` -> `CommandOutcome::SharedKeepOutDetachedToLocal` (rejects unlinked region -> `CommandError::KeepOutNotLinked`).
    - `commands/op_config.rs`: Implements all **`6` D2 Operation Configuration, Selections, Holding Tabs, & Advisor handlers** (keeping file `< 700` LOC):
      15. `UpdateOperationConfig { setup_idx, op_idx, operation: Operation, undo_label: Option<String>, embed_tools: Vec<Tool> }` -> `CommandOutcome::OperationConfigUpdated`:
          - Validates `setup_idx`/`op_idx` bounds, non-blank trimmed `operation.name` (`CommandError::EmptyName`), non-empty unique `operation.id` against sibling ops if changed (`CommandError::EmptyId` / `CommandError::DuplicateId`), finite positive `feed_overrides` (`spindle_rpm`, `cutting_feed_mm_min`, `plunge_feed_mm_min` -> `CommandError::InvalidFeedOverride`), and compatibility of any assigned/embedded `tool_id` (`CommandError::IncompatibleTool`).
          - Embeds `embed_tools` via `doc.ensure_tool_embedded`, records Undo (`undo_label.unwrap_or("Edit Operation")`), applies the edited operation while **never touching unrelated operations' `runtime_status`** (fixing CLI `run_op_edit`), and calls `mark_ops_dirty_with_rest_returning_ids` (plus `invalidate_changed_rest_dependents_returning_ids` when `rest_machining` config changed!).
      16. `AssignOperationTool { setup_idx, op_idx, tool: Tool, preset_id: Option<String>, clear_feed_overrides: bool }` -> `CommandOutcome::OperationToolAssigned`:
          - Validates `setup_idx`/`op_idx` bounds and `op.kind.is_compatible_with_tool(&tool)` (`CommandError::IncompatibleTool`).
          - Embeds `tool` into `doc.tools`, selects explicit `preset_id` or best material match against `doc.effective_workpiece_material()` (falling back to `AUTO_MATERIAL_PRESET_ID`), optionally clears `feed_overrides`, records `"Assign Operation Tool"`, and calls `mark_ops_dirty_with_rest_returning_ids`.
      17. `SetOperationSelections { setup_idx, op_idx, target: SelectionTarget, mode: SelectionEditMode, items: Vec<GeometrySelectionItem> }` -> `CommandOutcome::OperationSelectionsUpdated`:
          - Supports `target: SelectionTarget::{Machining, LocalAvoid}` and `mode: SelectionEditMode::{Replace, Add, Toggle, Remove, Clear}`.
          - Clears stale `NeedsRepick` selections when adding/toggling `Machining` picks, deduplicates items on `Add`/`Replace`, returns zero-Undo `changed: false` when effective selection list is unchanged, records Undo, and runs `mark_ops_dirty_with_rest_returning_ids`.
      18. `SetOperationHoldingTabs { setup_idx, op_idx, enabled: Option<bool>, placement: Option<TabPlacementMode>, manual_anchors: Option<Vec<ManualTabAnchor>>, undo_label: Option<String> }` -> `CommandOutcome::OperationHoldingTabsUpdated`:
          - Validates `setup_idx`/`op_idx` bounds, verifies `StrategyParams::Contour2D` (`CommandError::UnsupportedOperationStrategy`), validates every `ManualTabAnchor` has finite `s_norm` in `[0.0, 1.0]` and finite `world_point_mm` (`CommandError::InvalidTabAnchor`).
          - Zero-Undo no-op when unchanged; records Undo and runs `mark_ops_dirty_with_rest_returning_ids`.
      19. `ApplyMachinabilityFix { setup_idx, op_idx, fix: MachinabilityFix }` -> `CommandOutcome::MachinabilityFixApplied`:
          - Validates `setup_idx`/`op_idx` bounds; rejects suppressed operations (`op.suppressed` -> `CommandError::OperationSuppressed`, fixing MCP `tool_advisor_fix`!).
          - Applies `apply_machinability_fix` against a pre-edit snapshot; records `"Apply Safe Machinability Fix"` Undo only when `applied == true` and calls `mark_ops_dirty_with_rest_returning_ids` (fixing CLI `run_advisor_fix`!).
      20. `MaterializeOperationDerivedPreset { setup_idx, op_idx, tool_fallback: Option<Tool>, max_spindle_rpm: Option<f64> }` -> `CommandOutcome::OperationDerivedPresetMaterialized`:
          - Validates `setup_idx`/`op_idx` bounds and finite positive `max_spindle_rpm` when `Some` (`CommandError::NonFiniteCoordinate`).
          - Embeds `tool_fallback` if the operation's `tool_id` is not yet in `doc.tools`, calls `doc.materialize_derived_preset_for_op(setup_idx, op_idx, max_spindle_rpm)` (`CommandError::MissingOperationTool` if `None`), clears `feed_overrides`, records `"Save Derived Material Preset"`, and runs `mark_ops_dirty_with_rest_returning_ids`.
    - `commands/tests.rs` (plus domain-local `#[cfg(test)]` submodules in `setup_config.rs`, `keepout.rs`, and `op_config.rs` keeping every file `< 800` LOC):
      - Relocates existing `session.rs` lifecycle tests and adds exhaustive unit & `serde_json` round-trip tests for all `20` new commands, additive `AddSetup`/`AddOperation` fields, carryover cycle & `FixtureDatumPin` rejection, scoped Rest Machining invalidation without clobbering unrelated ops' `Clean`/`Dirty` status, suppressed-op rejection on `ApplyMachinabilityFix`, incompatible-tool rejection, non-finite feed override & blank op-name rejection, zero-Undo no-ops, and atomic Undo/Redo restoration.
  - `crates/chip-project/src/mutations.rs`, `document.rs`, & `lib.rs`:
    - **Wave 2 Parallelism Rule:** Keep all `14` migrated helpers temporarily `pub` throughout Wave 1 and Wave 2 so `p55-m2`, `p55-m3`, and `p55-m4` compile independently in parallel. `p55-m5` flips all `14` to `pub(crate)` and removes the `10` `lib.rs` re-exports.
    - Keep `AddSetup` and `AddOperation` struct literals across existing workspace call sites compiling cleanly by setting the new optional fields to `None` where not yet populated (Wave 2 updates `chip-cli`/`chip-mcp`/`chip-gui` to use them).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
wc -l crates/chip-project/src/session.rs crates/chip-project/src/mutations.rs crates/chip-project/src/lib.rs crates/chip-project/src/commands/*.rs
```
