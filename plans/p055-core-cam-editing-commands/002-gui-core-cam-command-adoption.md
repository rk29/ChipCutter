[Phase 55 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p55-m2 — Desktop GUI Core CAM Command Adoption (`D1` + `D3` + `D2`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p55-m3` and `p55-m4` after `p55-m1` lands; owns `crates/chip-gui/` exclusively)*
**Branch / Worktree:** `phase-55-m2` / `../ChipCutter-wt-p55-m2`

---

## 1. Goal

Migrate all **`37` Core CAM direct mutation sites** in `crates/chip-gui/`—**`17` Setup Configuration (`D1`)**, **`8` Keep-Out / Shared Avoid Regions (`D3`)**, and **`12` Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (`D2`)**—onto `ProjectSession::execute(ProjectCommand)`, fixing the audited 3D-viewport 27-point WCS anchor click (`pane_behavior.rs:532-543`), Setup Inspector (`setup_inspector/mod.rs:903`), and `mutate_setup_with_undo` (`headless_api/mod.rs:105`) carryover invalidation defects, fixing manual holding tab Rest Machining invalidation (`placement_modes.rs:138,159`), retiring `browser/mod.rs`'s keep-out `.suppressed =` allowlist entry, and adding focused GUI command unit tests without appending to `setup_inspector/tests.rs` (`2,498` LOC) or `operation_inspector/tests.rs` (`2,206` LOC).

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-gui/` ONLY):**
  - **Setup Configuration (`D1` — `17` GUI direct sites):**
    - `crates/chip-gui/src/panels/setup_inspector/mod.rs` (`1,210` LOC) & `stock_tab.rs` (`2,139` LOC):
      - Refactor the D1 commit branch (`L888–L914`) so changes to `stock`/`stock_transform`, `wcs_slot`/`wcs`/`heights`/`emit_probe_datum_macro`, `rotary`, `post_profile`, `target_bodies`, or `carryover_from_setup_id` restore the pre-edit snapshot and dispatch the matching granular `ProjectCommand` (`ConfigureSetupStock`, `ConfigureSetupWcs`, `ConfigureSetupRotary`, `SetSetupPostProfile`, `SetSetupTargetBodies`, or `SetSetupCarryover`) through `doc_session.execute(...)`—propagating transitive carryover invalidation automatically and surfacing inline validation notices on rejection.
      - Keep non-D1 domains (`fixtures` D4, `model_transform`/`part_placements`/`part_patterns`/`sheet_nest` D5) untouched on their existing transitional path.
      - **HARD LOC GUARDRAIL:** Keep `crates/chip-gui/src/panels/setup_inspector/tests.rs` (`2,498` LOC) completely untouched; place all new Setup Inspector D1 command tests in sibling `crates/chip-gui/src/panels/setup_inspector/setup_config_command_tests.rs`.
    - `crates/chip-gui/src/app/pane_behavior.rs` (`1,948` LOC):
      - Replace inline 27-point WCS anchor click mutation (`L532–L543`) with `ProjectCommand::ConfigureSetupWcs` (fixing missing active-setup & carryover invalidation!).
    - `crates/chip-gui/src/app/viewport_controller/picking.rs` (`1,460` LOC):
      - Route WCS feature/origin/axis picks (`L589, L611, L627, L646, L699`) through `ProjectCommand::ConfigureSetupWcs` and stock-transform picks (`L1382, L1444`, replacing direct `apply_setup_stock_transform`) through `ProjectCommand::ConfigureSetupStock`.
    - `crates/chip-gui/src/app/{menus.rs,modals.rs,self_test.rs}`:
      - Route `setup.post_profile = ...` (`menus.rs:891`, `modals.rs:485`, `self_test.rs:378`) through `ProjectCommand::SetSetupPostProfile`.
    - `crates/chip-gui/src/app/headless_api/{mod.rs,setup_sketch.rs,fixture_plate.rs}`:
      - Route `set_setup_stock_headless` / `set_setup_stock_transform_headless` -> `ConfigureSetupStock`; `set_setup_wcs_headless` / `set_setup_clearance_height_headless` / `set_wcs_fixture_datum_pin_headless` / `set_emit_probe_datum_macro_headless` -> `ConfigureSetupWcs`; `set_setup_rotary_headless` -> `ConfigureSetupRotary`.
      - Restrict `mutate_setup_with_undo` (`headless_api/mod.rs:105`) strictly to the remaining unmigrated D4/D5 helpers (`set_setup_fixtures_headless`, `set_setup_part_placements_headless`) and ensure it calls `mark_setup_and_carryover_dependents_dirty`.
  - **Keep-Out / Shared Avoid Regions (`D3` — `8` GUI direct sites):**
    - `crates/chip-gui/src/panels/keepout_inspector.rs` (`404` LOC):
      - Migrate `show_keepout_inspector` onto `doc_session: &mut ProjectSession`, routing edits, clearances, selections, fixture links, suppression, removal, op link/unlink, and apply-to-setup through `UpdateSharedKeepOut`, `RemoveSharedKeepOut`, `SetOperationKeepOutLink`, and `SetSetupKeepOutForAllOps`.
    - `crates/chip-gui/src/panels/browser/{mod.rs,drag_reorder.rs}` (`1,067` / `199` LOC):
      - Route all keep-out tree actions (`browser/mod.rs:640–715, 956–960`) through `AddSharedKeepOut` (atomic duplicate via `insert_at`), `UpdateSharedKeepOut` (**retiring `browser/mod.rs:664`'s keep-out `.suppressed =` allowlist entry!**), `RemoveSharedKeepOut`, `ReorderSharedKeepOut`, and `SetSetupKeepOutForAllOps`.
      - Route `move_avoid_region_to_slot` (`drag_reorder.rs:173`) through `ReorderSharedKeepOut`.
    - `crates/chip-gui/src/app/viewport_controller/picking.rs` (`L262–L275, L337–L348`):
      - Route shared keep-out face/entity picks through `ProjectCommand::UpdateSharedKeepOut`.
    - `crates/chip-gui/src/app/headless_api/{setup_sketch.rs,workholding.rs,pipeline.rs}`:
      - Route `add_shared_avoid_region_headless` (`setup_sketch.rs:164`) -> `AddSharedKeepOut`, `set_shared_avoid_clearances_headless` (`setup_sketch.rs:188`) -> `UpdateSharedKeepOut`, `link_shared_avoid_to_op_headless` (`workholding.rs:265`) -> `SetOperationKeepOutLink`, and the 3 keep-out mutations in `mutate_keepout_and_plate_hardware_headless` (`pipeline.rs:995–1014`) -> `PromoteLocalKeepOutToShared`, `AddSharedKeepOut { link_to_op: Some(...) }`, and `DetachSharedKeepOutToLocal`.
  - **Operation Configuration, Selections, Holding Tabs, & Advisor Fixes (`D2` — `12` GUI direct sites):**
    - `crates/chip-gui/src/panels/operation_inspector/{mod.rs,tool_tab.rs,avoid_card.rs,tests.rs}` (`688` / `1,104` / `~780` / `2,206` LOC) & `crates/chip-gui/src/app/pane_behavior.rs` (`L1281`, `L1922`):
      - Migrate `OperationInspectorCtx` / `show_operation_inspector_with_reports` (`operation_inspector/mod.rs` + `pane_behavior.rs:1281`) onto `doc_session: &mut ProjectSession`, eliminating `legacy_doc_and_history_mut()` from the main Operation Inspector frame path!
      - Route inspector edits cleanly via `ProjectSession::execute`:
        - General parameter/strategy/heights/passes/linking/feed-override edits -> `UpdateOperationConfig` (passing any newly referenced global clearing tool in `embed_tools`).
        - Active cutter selection in `tool_tab.rs` -> `AssignOperationTool`.
        - `+ Save Preset` in `tool_tab.rs` (`operation_inspector/mod.rs:569–590`) -> `MaterializeOperationDerivedPreset`.
        - Inline advisor 1-click fix (`operation_inspector/mod.rs:561–565`) & Diagnostics panel `DiagnosticsPanelAction::ApplyMachinabilityFix` (`pane_behavior.rs:1915–1942`) -> `ApplyMachinabilityFix`.
        - `AvoidCardAction` (`operation_inspector/mod.rs:615–675`) -> D3 keep-out commands (`PromoteLocalKeepOutToShared`, `AddSharedKeepOut`, `SetOperationKeepOutLink`, `SetSetupKeepOutForAllOps`, `DetachSharedKeepOutToLocal`, `UpdateSharedKeepOut`).
      - Remove all re-exports of locked keep-out helpers and `mark_ops_dirty_with_rest` from `avoid_card.rs` (`L5–L7`).
      - **DO-NOT-APPEND GUARDRAIL:** In `crates/chip-gui/src/panels/operation_inspector/tests.rs` (`2,206` LOC), only migrate the 3 existing keep-out helper unit calls (`L1081, L1163, L1246`) onto `ProjectSession::execute`; place all new D2 Operation Inspector command, tool-assignment, advisor-fix, and derived-preset tests in sibling `crates/chip-gui/src/panels/operation_inspector/op_config_command_tests.rs`.
    - `crates/chip-gui/src/app/viewport_controller/picking.rs` (`L284–L320`):
      - Route `GeometryPickTarget::AvoidKeepOut` and machining geometry picks through `ProjectCommand::SetOperationSelections` (`target: LocalAvoid | Machining`, `mode: Toggle | Add`).
    - `crates/chip-gui/src/app/viewport_controller/placement_modes.rs` (`L126–L160`):
      - Route manual holding tab add (`primary_click`) and remove (`right_click`) through `ProjectCommand::SetOperationHoldingTabs`, closing the audited bug where manual tab edits omitted Rest Machining invalidation.
    - `crates/chip-gui/src/app/self_test.rs` (`L295–L310`):
      - Route headless capture auto-fix loop through `ProjectCommand::ApplyMachinabilityFix`.
    - `crates/chip-gui/src/app/headless_api/{setup_sketch.rs,profiles_tools.rs,analysis.rs}`:
      - Route `add_operation_headless` (`setup_sketch.rs:214–226`) through `AddOperation` + `UpdateOperationConfig` (eliminating `tab.legacy_doc_mut()`).
      - Route `edit_operation_parallel3d_stepover_headless` (`setup_sketch.rs:245`) and `edit_operation_stepdown_headless` (`setup_sketch.rs:344`) through `UpdateOperationConfig`.
      - Route `assign_operation_tool_headless` (`profiles_tools.rs:508`) through `AssignOperationTool`.
      - Route `materialize_derived_preset_for_op_headless` (`profiles_tools.rs:533`) through `MaterializeOperationDerivedPreset`.
      - Route `apply_machinability_fix_headless` (`analysis.rs:268`) through `ApplyMachinabilityFix`.
  - **Note on `mcp_bridge/dispatch.rs`:** Leave `crates/chip-gui/src/app/mcp_bridge/dispatch.rs:325–344` untouched during Wave 2 so `p55-m2` remains 100% independent of `p55-m4`; `p55-m5` trims the 4 migrated tools and drops `mark_ops_dirty_with_rest` once Wave 2 lands.
  - **New GUI Unit Tests:**
    - `crates/chip-gui/src/panels/setup_inspector/setup_config_command_tests.rs` (*NEW*): Setup Inspector D1 edits + carryover invalidation, post-profile Clean preservation, 3D-viewport WCS anchor click invalidation, Keep-Out Inspector/Browser scoped Rest invalidation & Undo.
    - `crates/chip-gui/src/panels/operation_inspector/op_config_command_tests.rs` (*NEW*): Operation Inspector D2 edits preserving unrelated ops' status, compatible/incompatible cutter assignment & material preset matching, manual holding tab placement Rest invalidation, advisor fix skipping suppressed ops + Rest invalidation, derived preset materialization + feed-override clearing, and atomic Undo.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-cli`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
wc -l crates/chip-gui/src/panels/setup_inspector/{mod.rs,stock_tab.rs,tests.rs,setup_config_command_tests.rs} \
  crates/chip-gui/src/panels/operation_inspector/{mod.rs,tool_tab.rs,tests.rs,op_config_command_tests.rs} \
  crates/chip-gui/src/panels/{keepout_inspector.rs,browser/mod.rs,browser/drag_reorder.rs} \
  crates/chip-gui/src/app/{pane_behavior.rs,self_test.rs,viewport_controller/picking.rs,viewport_controller/placement_modes.rs}
```
