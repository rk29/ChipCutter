[Phase 56 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p56-m2 — Desktop GUI Workholding & Placement Command Adoption (`D4` + `D5`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p56-m3` and `p56-m4` after `p56-m1` lands; owns `crates/chip-gui/` exclusively)*
**Branch / Worktree:** `phase-56-m2` / `../ChipCutter-wt-p56-m2`

---

## 1. Goal

Proactively split `crates/chip-gui/src/panels/setup_inspector/tests.rs` (`2,498` LOC) cleanly below `1,500` LOC *before* adding new tests, and migrate all **`38–39` D4 + D5 direct mutation sites** in `crates/chip-gui/` (`25` D4 + `13–14` D5, burning `chip-gui` direct sites from `126 -> 87–88`) onto `ProjectSession::execute_with_context` — **completely zeroing** direct mutation sites in `setup_inspector/mod.rs`, `headless_api/mod.rs`, `headless_api/workholding.rs`, `headless_api/fixture_plate.rs`, `viewport_controller/viewport_sync.rs`, `viewport_controller/placement_modes.rs`, and `workholding_wizards/{fixture_plate,flip_jig,soft_jaws}.rs` — while eliminating Browser vs. Fixtures Tab duplicate divergence, `headless_api/pipeline.rs:1029` dropped Undo, `headless_api/io.rs` phantom Undo entries on failure, and `MirrorXY` manual full-document clone rollback, and removing the last `2` external GUI callers of `ProjectDocument::mark_setup_and_carryover_dependents_dirty`.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-gui/` ONLY):**
  - **Step 0 — Proactive LOC Split (`setup_inspector/tests.rs`, `2,498` LOC -> `< 1,400` LOC):**
    - Partition `crates/chip-gui/src/panels/setup_inspector/tests.rs` by existing topic into sibling test modules (e.g., retaining stock/WCS/general tests in `tests.rs` and moving fixture/placement UI tests into sibling `fixture_placement_ui_tests.rs`), keeping every file strictly `< 1,600` LOC.
    - Add all new Phase 56 GUI command unit tests in sibling `crates/chip-gui/src/panels/setup_inspector/workholding_command_tests.rs` and `crates/chip-gui/src/panels/setup_inspector/placement_command_tests.rs`.
  - **Domain D4 — Workholding Fixtures, Plate Hardware, & Wizards (`25` GUI direct sites):**
    - `crates/chip-gui/src/panels/setup_inspector/{mod.rs,fixtures_tab.rs,fixtures_catalog_editors.rs,fixture_plate_editor.rs}`:
      - Route all fixture add/preset/edit/replace/remove/duplicate/auto-avoid actions in `fixtures_tab.rs`, `fixtures_catalog_editors.rs`, and `setup_inspector/mod.rs` through `AddFixture`, `UpdateFixture`, `ReplaceSetupFixtures`, `RemoveFixture`, `DuplicateFixture`, and `SetSetupAutoAvoidFixtures`.
      - Route all fixture-plate dowel pin & clamp add/update/remove actions in `fixture_plate_editor.rs` through `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp`, `UpdatePlateClamp`, and `RemovePlateHardware` (gaining automatic `FixtureDatumPin` WCS origin cleanup and transitive carryover dirtying!).
      - Surface `CommandError` messages cleanly as inline validation notices without mutating document state.
    - `crates/chip-gui/src/panels/workholding_wizards/{fixture_plate.rs,flip_jig.rs,soft_jaws.rs}` (`6 -> 0` direct sites):
      - Route all 3 wizard Apply buttons through `doc_session.execute_with_context(ApplyFlipJigWizard | ApplySoftJawWizard | ApplyFixturePlateWizard, &query_ctx)`, deleting direct `apply_*_plan` calls and manual history boilerplate.
    - `crates/chip-gui/src/panels/browser/{mod.rs,drag_reorder.rs}`:
      - Route fixture duplicate (`DuplicateFixture` — now identical to Fixtures Tab!), delete (`RemoveFixture` — now pruning op/keep-out/WCS refs & carryover!), and drag-reorder (`ReorderFixture` in `drag_reorder.rs`, `1 -> 0` D4 site) through `ProjectSession::execute`.
    - `crates/chip-gui/src/app/{mod.rs,modals.rs}` (`1` + `3` direct sites):
      - Route fixture/model-fixture creation & import modal commits through `AddFixture { register_fixture_model, .. }` / `UpdateFixture`.
    - `crates/chip-gui/src/app/viewport_controller/placement_modes.rs` (`1 -> 0` direct sites — **file zeroed!**):
      - Route interactive fixture/plate pin/clamp click placement through `AddPlateDowelPin` / `AddPlateClamp` / `AddFixture`.
    - `crates/chip-gui/src/app/headless_api/{workholding.rs,fixture_plate.rs,mod.rs,pipeline.rs}` (`7` + `3` + `2` + `1` direct sites):
      - Zero `headless_api/workholding.rs` (`7 -> 0`) and `headless_api/fixture_plate.rs` (`3 -> 0`) completely onto D4 `ProjectCommand`s.
      - Fix `headless_api/pipeline.rs:1029` (which previously dropped `_history`!) by routing plate-hardware mutations through `AddPlateDowelPin`/`UpdatePlateDowelPin`/`AddPlateClamp`/`UpdatePlateClamp`/`RemovePlateHardware`.
      - Retire `mutate_setup_with_undo` in `headless_api/mod.rs` once both D4 (`set_setup_fixtures_headless`) and D5 (`set_setup_part_placements_headless`) route through `ReplaceSetupFixtures` and `ReplaceSetupPartPlacements` (**zeroing `headless_api/mod.rs` completely!**).
  - **Domain D5 — Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`13–14` GUI direct sites):**
    - `crates/chip-gui/src/panels/setup_inspector/mod.rs` (**entire `setup_inspector/` zeroed!**):
      - Route `model_transform`, per-part `part_placements` edits, `Arrange`, `Align`, `ApplyPattern` (replacing the 3-call manual full-document clone rollback `MirrorXY` hack with a single atomic `ApplyPartPattern { specs }` call!), `ClearPatterns` / `ClearNest` (`RemovePartPattern { pattern_id: None, clear_sheet_nest: true }`), `NestSheet`, and `MigrateLegacyModelPose` through `doc_session.execute_with_context(..., &query_ctx)` — eliminating `setup_inspector/mod.rs:827`'s direct `mark_setup_and_carryover_dependents_dirty` call!
    - `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs` (`1 -> 0` direct sites — **file zeroed!**):
      - Route 3D transform gizmo drag completion commit through `SetSetupPartPlacement` / `ReplaceSetupPartPlacements` / `SetSetupModelPose`, eliminating `viewport_sync.rs:1074`'s direct `mark_setup_and_carryover_dependents_dirty` call (zero external callers remain across the workspace!).
    - `crates/chip-gui/src/app/viewport_controller/picking.rs` (`4` D5 direct sites):
      - Route part-pose face/axis alignment & placement picks through `SetSetupModelPose` / `SetSetupPartPlacement` with `QueryContext`.
    - `crates/chip-gui/src/app/headless_api/io.rs` (`7` D5 direct sites):
      - Route all `7` headless pose, placement, arrange, align, pattern, remove-pattern, and sheet-nest hooks through `doc_session.execute_with_context(..., &query_ctx)`, **fixing the audited premature Undo bug at `io.rs:725,809,842`** where failed arrange/pattern/nest calls pushed phantom Undo entries!
  - **Note on `mcp_bridge/dispatch.rs`:** Leave `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` untouched during Wave 2 so `p56-m2` remains 100% independent of `p56-m4`; `p56-m5` updates `is_session_command_tool` (`10 -> 19` tools) and trims the transitional fallback once Wave 2 lands.
  - **New GUI Command Unit Tests:**
    - `crates/chip-gui/src/panels/setup_inspector/workholding_command_tests.rs` (*NEW*): Fixtures Tab & Browser `RemoveFixture` pruning op/keep-out/WCS datum pin + carryover dirtying; unified `DuplicateFixture` at `idx + 1`; plate pin/clamp add/update/remove + WCS datum-pin reset on pin removal; flip-jig/soft-jaw/fixture-plate wizard `execute_with_context` + unique IDs + Undo; dialog open layout stability (`<= 1.0 px` drift over 8–10 headless frames for any touched wizard/modal).
    - `crates/chip-gui/src/panels/setup_inspector/placement_command_tests.rs` (*NEW*): Setup Inspector mirrored part placement + carryover dirtying; gizmo commit via `viewport_sync.rs`; atomic 4-quadrant `MirrorXY` single-Undo restoration; `ClearPatterns` clearing `sheet_nest`; headless arrange/pattern/nest failure pushing **zero** phantom Undo entries; `MigrateLegacyModelPose` + Undo.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-cli`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings
wc -l crates/chip-gui/src/panels/setup_inspector/{mod.rs,fixtures_tab.rs,fixtures_catalog_editors.rs,fixture_plate_editor.rs,tests.rs,workholding_command_tests.rs,placement_command_tests.rs} \
  crates/chip-gui/src/panels/workholding_wizards/{fixture_plate,flip_jig,soft_jaws}.rs \
  crates/chip-gui/src/app/{mod.rs,modals.rs,headless_api/{mod,workholding,fixture_plate,io,pipeline}.rs,viewport_controller/{picking,placement_modes,viewport_sync}.rs}
```
