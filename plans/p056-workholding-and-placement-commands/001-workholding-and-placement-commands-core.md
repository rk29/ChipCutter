[Phase 56 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p56-m1 — `execute_with_context` & 24 Workholding / Placement Core Commands

**Wave:** 1 *(Foundation — lands first on the Phase 56 branch before Wave 2 fans out into 3 completely disjoint parallel worktrees)*
**Branch / Worktree:** `phase-56-m1` / `../ChipCutter-wt-p56-m1`

---

## 1. Goal

Introduce the CAD-aware command execution entry point `ProjectSession::execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>) -> Result<CommandOutcome, CommandError>` (keeping `ProjectCommand` 100% `Serialize + Deserialize` with `execute(cmd)` delegating cleanly to `QueryContext::empty()`), relocate D4 workholding helpers out of `crates/chip-project/src/mutations.rs` (`1,876` LOC -> `< 1,000` LOC), and implement all **`24` typed `ProjectCommand` variants** covering **Workholding Fixtures, Fixture Plate Hardware, & Wizards (`D4`, `15` commands)** and **Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`D5`, `9` commands)**—expanding `ProjectCommand` from `31 -> 55` variants with transactional pre-validation, unified dangling-reference & `WcsOriginMode::FixtureDatumPin` cleanup, `posed_aabb_for_doc_mirrored` parity, atomic multi-pattern (`MirrorXY`) batching, transitive carryover invalidation, atomic Undo/Redo, and exhaustive unit & `serde_json` round-trip tests.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-project/` ONLY):**
  - `crates/chip-project/src/session.rs` (`160` LOC -> `~185` LOC):
    - Add `pub fn execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>) -> Result<CommandOutcome, CommandError>` dispatching to `crate::commands::execute_project_command(&mut self.doc, &mut self.history, cmd, ctx)`.
    - Delegate `pub fn execute(&mut self, cmd: ProjectCommand)` directly to `self.execute_with_context(cmd, &QueryContext::empty())` so all existing callers stay 100% source-compatible.
  - `crates/chip-project/src/commands/mod.rs` (`742` LOC -> `~980` LOC) & `crates/chip-project/src/commands/outcome.rs` (`359` LOC -> `~620` LOC):
    - Add all `15` D4 + `9` D5 `ProjectCommand` variants, their matching `CommandOutcome` variants, and structured `CommandError` variants (`FixtureOutOfRange`, `NotAFixturePlate`, `PlateHardwareNotFound`, `InvalidPlateSlot`, `MissingCadContext`, `WizardFailed`, `PartNotFound`, `PlacementFailed`, `EmptyPatternBatch`, `PatternNotFound`, `PatternFailed`, `NestFailed`).
    - Ensure every new `ProjectCommand` variant derives `Serialize, Deserialize, Debug, Clone, PartialEq` (zero embedded `CadDocument` fields).
    - Update `pub(crate) fn execute_project_command(&mut ProjectDocument, &mut UndoHistory, ProjectCommand, &QueryContext<'_>)` to dispatch D4 commands to `commands/workholding.rs` and D5 commands to `commands/placement.rs`.
  - `crates/chip-project/src/commands/workholding.rs` *(NEW, `< 1,100` LOC)* & `crates/chip-project/src/commands/workholding_tests.rs` *(NEW, `< 800` LOC)*:
    - Relocate the `21` D4 fixture/plate/wizard helper implementations out of `mutations.rs` (re-exporting temporarily through `mutations.rs` / `lib.rs` so Wave 2 parallel builds never break before `p56-m5` flips them `pub(crate)`).
    - Implement all **`15` D4 Workholding, Plate Hardware, & Wizard handlers**:
      1. `AddFixture { setup_idx, fixture, register_fixture_model, undo_label }` -> `CommandOutcome::FixtureAdded`:
         - Validates `setup_idx` bounds, trimmed non-blank `fixture.name`, finite dimensions/transforms, and unique `fixture.id` (generating a collision-free ID via next-unique-id scan rather than `len + 1` when `fixture.id` is empty, or rejecting duplicates with `CommandError::DuplicateId`).
         - Optionally registers `register_fixture_model: Option<ModelEntry>` in `doc.models` (deduplicating or validating unique ID).
         - Syncs `setup.rotary.{chuck_diameter, chuck_length}` whenever a rotary chuck fixture is added (fixing CLI `add-rotary`!).
         - Records Undo and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
      2. `UpdateFixture { setup_idx, fixture_idx, fixture, undo_label }` -> `CommandOutcome::FixtureUpdated`:
         - Validates bounds, non-blank name, unique ID against siblings, and finite parameters; zero-Undo no-op when unchanged; syncs rotary dims on rotary fixtures; runs transitive carryover invalidation.
      3. `ReplaceSetupFixtures { setup_idx, fixtures, undo_label }` -> `CommandOutcome::SetupFixturesReplaced`:
         - Validates every fixture in replacement list (unique IDs, non-blank names, finite dims); zero-Undo no-op when unchanged; runs the same dangling op/keep-out/WCS datum-pin cleanup for any removed fixture IDs; syncs rotary dims and runs transitive carryover invalidation.
      4. `RemoveFixture { setup_idx, fixture_idx }` -> `CommandOutcome::FixtureRemoved`:
         - Validates bounds, records `"Remove Fixture"` Undo, removes fixture, prunes `op.avoid.fixture_ids` across all operations in `setup_idx`, prunes `avoid_regions[*].fixture_ids` across all project shared keep-outs (marking referencing ops + downstream Rest Machining dependents dirty via `mark_ops_dirty_with_rest_returning_ids` without touching unrelated setups), resets `setup.wcs.origin` from `WcsOriginMode::FixtureDatumPin { fixture_id, .. }` to `WcsOriginMode::StockBox` if `fixture_id` matches the removed fixture, and runs `mark_setup_and_carryover_dependents_dirty_returning_ids(setup_idx)`.
      5. `DuplicateFixture { setup_idx, fixture_idx }` -> `CommandOutcome::FixtureDuplicated`:
         - Inserts clone deterministically at `fixture_idx + 1` with unique ID and `"{name} (Copy)"` label (unifying Browser vs Fixtures Tab divergence!), records Undo, and runs transitive carryover invalidation.
      6. `ReorderFixture { setup_idx, from_idx, to_slot }` -> `CommandOutcome::FixtureReordered`:
         - Validates bounds; zero-Undo no-op when `to_slot == from_idx || to_slot == from_idx + 1`; otherwise moves via `move_fixture_to_slot_in_project` leaving unrelated setups `Clean`.
      7. `SetSetupAutoAvoidFixtures { setup_idx, enabled }` -> `CommandOutcome::SetupAutoAvoidFixturesUpdated`:
         - Zero-Undo no-op when unchanged; records Undo, updates `setup.auto_avoid_fixtures`, and runs transitive carryover invalidation.
      8. `AddPlateDowelPin { setup_idx, fixture_idx, pin, snap_to_nearest_valid }` -> `CommandOutcome::PlateDowelPinAdded`:
         - Pre-validates fixture is `FixtureKind::FixturePlate`, grid bounds & dowel-hole slot kind (snapping only when `snap_to_nearest_valid == true`), unique hardware ID across plate pins & clamps, and positive finite diameter/height *before* mutating or recording Undo; runs transitive carryover invalidation.
      9. `UpdatePlateDowelPin { setup_idx, fixture_idx, pin_idx, pin, snap_to_nearest_valid }` -> `CommandOutcome::PlateDowelPinUpdated`:
         - Pre-validates pin bounds, slot/hole kind, unique ID, and positive finite dims; zero-Undo no-op when unchanged; runs transitive carryover invalidation.
      10. `AddPlateClamp { setup_idx, fixture_idx, clamp, snap_to_nearest_valid }` -> `CommandOutcome::PlateClampAdded`:
          - Pre-validates tapped-hole slot, unique hardware ID, and distinct positive finite `bolt_diameter_mm`, `strap_height_mm`, `strap_width_mm`, `strap_length_mm` *before* mutating (fixing MCP's `strap_height_mm` -> `bolt_diameter_mm` bug!); runs transitive carryover invalidation.
      11. `UpdatePlateClamp { setup_idx, fixture_idx, clamp_idx, clamp, snap_to_nearest_valid }` -> `CommandOutcome::PlateClampUpdated`:
          - Pre-validates clamp bounds, tapped-hole slot, unique ID, and positive finite dims; zero-Undo no-op when unchanged; runs transitive carryover invalidation.
      12. `RemovePlateHardware { setup_idx, fixture_idx, hardware_id }` -> `CommandOutcome::PlateHardwareRemoved`:
          - Pre-validates fixture is `FixturePlate` and `hardware_id` exists (`CommandError::PlateHardwareNotFound`); removes pin/clamp; if removed pin matches `setup.wcs.origin = WcsOriginMode::FixtureDatumPin { fixture_id, pin_id, .. }`, resets WCS origin to `WcsOriginMode::StockBox`; records Undo and runs transitive carryover invalidation.
      13. `ApplyFlipJigWizard { setup_idx, config }` -> `CommandOutcome::FlipJigWizardApplied`:
          - Resolves part CAD from `ctx` (`CommandError::MissingCadContext` if absent), builds `FlipJigPlan` via `build_two_sided_flip_jig`, allocates globally unique setup/sketch IDs, auto-picks compatible cutters (`pick_pin_tool`, `pick_flat_endmill_id`) when unset, records one atomic Undo, applies plan, and runs transitive carryover invalidation.
      14. `ApplySoftJawWizard { setup_idx, config }` -> `CommandOutcome::SoftJawWizardApplied`:
          - Resolves part CAD from `ctx`, builds `SoftJawPlan` via `build_soft_jaw_plan`, allocates globally unique setup/sketch IDs, auto-picks compatible flat endmill when unset, records one atomic Undo, applies plan, and runs transitive carryover invalidation.
      15. `ApplyFixturePlateWizard { setup_idx, config }` -> `CommandOutcome::FixturePlateWizardApplied`:
          - Resolves part CAD from `ctx`, builds `FixturePlateWorkflowPlan` via `build_fixture_plate_workflow`, allocates globally unique fixture/setup/sketch IDs, auto-picks compatible cutters when unset, records one atomic Undo, applies plan, and runs transitive carryover invalidation.
  - `crates/chip-project/src/commands/placement.rs` *(NEW, `< 900` LOC)* & `crates/chip-project/src/commands/placement_tests.rs` *(NEW, `< 750` LOC)*:
    - Implement all **`9` D5 Part Placement, Pose, Arrange/Align, Pattern, & Sheet Nesting handlers**:
      16. `SetSetupModelPose { setup_idx, transform, undo_label }` -> `CommandOutcome::SetupModelPoseUpdated`:
          - Validates finite translation/rotation/scale; zero-Undo no-op when unchanged; applies `apply_setup_model_transform`, records Undo, and runs transitive carryover invalidation.
      17. `SetSetupPartPlacement { setup_idx, model_id, body_index, transform, mirror_x, mirror_y, included, z_ground, undo_label }` -> `CommandOutcome::SetupPartPlacementUpdated`:
          - Validates finite transform, seeds placements from `ctx.cad_docs` when absent, resolves target part (`CommandError::PartNotFound`), computes mirrored bounds strictly via **`posed_aabb_for_doc_mirrored`** (closing MCP `setup_set_part_pose`'s mirrored AABB bug!), applies optional `ZGroundMode` centering/Z-drop, zero-Undo no-op when unchanged, records Undo, and runs transitive carryover invalidation.
      18. `ReplaceSetupPartPlacements { setup_idx, placements, undo_label }` -> `CommandOutcome::SetupPartPlacementsReplaced`:
          - Validates finite transforms on every placement; zero-Undo no-op when unchanged; records Undo, replaces `setup.part_placements`, and runs transitive carryover invalidation.
      19. `ArrangeSetupParts { setup_idx, options }` -> `CommandOutcome::SetupPartsArranged`:
          - Pre-validates finite non-negative spacing & valid options; executes `arrange_setup_parts` on a pre-validated candidate against `ctx.cad_docs` (zero Undo / zero mutation on error); records Undo on success and runs transitive carryover invalidation.
      20. `AlignSetupParts { setup_idx, mode, part_keys }` -> `CommandOutcome::SetupPartsAligned`:
          - Pre-validates selectors & CAD context; executes `align_setup_parts` against `ctx.cad_docs` (zero Undo / zero mutation on error); records Undo on success and runs transitive carryover invalidation.
      21. `ApplyPartPattern { setup_idx, specs, undo_label }` -> `CommandOutcome::PartPatternApplied`:
          - Rejects empty `specs` (`CommandError::EmptyPatternBatch`), validates finite spacings/angles/counts, executes all specs sequentially against a cloned candidate `ProjectDocument` (supporting both single patterns and atomic 4-quadrant `MirrorXY` batches!), commits atomically under **one** Undo snapshot on full success (zero mutation / zero Undo on any error), and runs transitive carryover invalidation.
      22. `RemovePartPattern { setup_idx, pattern_id, clear_sheet_nest }` -> `CommandOutcome::PartPatternRemoved`:
          - When `pattern_id == Some(id)`, verifies `id` exists (`CommandError::PatternNotFound`); calls internal `remove_part_pattern`; when `clear_sheet_nest == true`, clears `setup.sheet_nest = None` (unifying `ClearPatterns`/`ClearNest` parity); records Undo and runs transitive carryover invalidation.
      23. `NestSetupSheet { setup_idx, spec }` -> `CommandOutcome::SetupSheetNested`:
          - Pre-validates finite positive sheet dims & non-negative spacing; runs `nest_setup_sheet` against a candidate before committing so failed nests push zero phantom Undo entries; records Undo on success and runs transitive carryover invalidation.
      24. `MigrateLegacyModelPose { setup_idx }` -> `CommandOutcome::LegacyModelPoseMigrated`:
          - Zero-Undo no-op when no legacy project model pose exists; otherwise migrates legacy pose onto `setup_idx` and clears legacy pose under one Undo snapshot + transitive carryover invalidation.
  - **Wave 2 Parallelism Rule:** Keep all `34–35` migrated D4/D5 helpers temporarily `pub` and re-exported in `lib.rs` throughout Wave 1 and Wave 2 so `p56-m2`, `p56-m3`, and `p56-m4` compile independently in parallel; `p56-m5` flips them `pub(crate)`.
  - **Unit & `serde_json` Round-Trip Coverage (`workholding_tests.rs` & `placement_tests.rs`):**
    - `serde_json` round-trip for all `24` new `ProjectCommand` variants.
    - D4: `AddFixture` rotary chuck sync & unique model ID; `RemoveFixture` pruning `op.avoid.fixture_ids`, `avoid_regions[*].fixture_ids` (+ Rest invalidation), `FixtureDatumPin` WCS reset, & carryover dirtying; `DuplicateFixture` at `idx + 1` as `"{name} (Copy)"`; `AddPlateClamp` distinct `bolt_diameter_mm`/`strap_height_mm`; pre-mutation plate slot rejection with zero Undo & zero mutation; `RemovePlateHardware` WCS pin reset + carryover dirtying; repeated wizard runs producing unique setup/sketch IDs & assigned tools; Undo/Redo restoration.
    - D5: `SetSetupPartPlacement` `mirror_x`/`mirror_y` mirrored AABB parity & carryover dirtying; `ArrangeSetupParts`/`AlignSetupParts` zero-Undo on failure; `ApplyPartPattern` atomic 4-quadrant `MirrorXY` rollback on failure & single-Undo on success; `RemovePartPattern { clear_sheet_nest: true }` clearing `setup.sheet_nest`; `NestSetupSheet` zero-Undo on oversized part; `MigrateLegacyModelPose` round-trip & Undo.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked --workspace --exclude chip-bdd -- --test-threads=4
wc -l crates/chip-project/src/{session.rs,mutations.rs,document.rs,lib.rs} crates/chip-project/src/commands/*.rs
```
