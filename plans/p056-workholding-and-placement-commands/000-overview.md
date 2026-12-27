[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 56 — Command-Based Core Architecture Slice 3: Workholding, Wizards, Part Placements, Patterns, & Sheet Nesting (Shipped — v0.56.0, p56-m1–p56-m5)

Delivers **Slice 3 — Workholding, Wizards, Part Placements, Patterns, & Sheet Nesting** of ChipCutter's piecewise migration to a compile-time-enforced **Command-Based Core Architecture** across the 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**. Builds directly on `v0.55.0` (`70f02d5f`) by covering **both** **Workholding Fixtures, Fixture Plate Hardware, & Wizards (`D4`, `15` commands)** and **Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`D5`, `9` commands)** simultaneously through a new CAD-context command entry point `ProjectSession::execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>) -> Result<CommandOutcome, CommandError>` (keeping `ProjectCommand` 100% `Serialize + Deserialize`), expanding `ProjectCommand` from **`31 -> 55` variants**, routing every GUI, CLI, MCP, and BDD mutation across both domains identically through `ProjectSession`, fixing all audited cross-surface safety, parameter-corruption, ID-collision, dangling-reference, mirrored-AABB, and Undo bugs, retiring **`98–99` direct mutation sites (`365 -> ~266–267`, lifting command routing from `70.4%` to `~79.0%` with `1,000+` command sites)**, and locking **`34–35` newly migrated `pub` helpers** to `pub(crate)` (**`22 -> 56–57` locked helpers, including `ProjectDocument::mark_setup_and_carryover_dependents_dirty`**):

1. **CAD-Aware `execute_with_context` & `24` Workholding / Placement Commands (`p56-m1`):** Adds `ProjectSession::execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>)` reusing `QueryContext<'_>` (with `execute(cmd)` delegating to `execute_with_context(cmd, &QueryContext::empty())`) so `ProjectCommand` remains 100% `Serialize + Deserialize` with zero embedded CAD meshes. Adds `crates/chip-project/src/commands/workholding.rs` (`15` D4 commands: `AddFixture`, `UpdateFixture`, `ReplaceSetupFixtures`, `RemoveFixture`, `DuplicateFixture`, `ReorderFixture`, `SetSetupAutoAvoidFixtures`, `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp`, `UpdatePlateClamp`, `RemovePlateHardware`, `ApplyFlipJigWizard`, `ApplySoftJawWizard`, `ApplyFixturePlateWizard`) and `crates/chip-project/src/commands/placement.rs` (`9` D5 commands: `SetSetupModelPose`, `SetSetupPartPlacement`, `ReplaceSetupPartPlacements`, `ArrangeSetupParts`, `AlignSetupParts`, `ApplyPartPattern`, `RemovePartPattern`, `NestSetupSheet`, `MigrateLegacyModelPose`) with domain-local test modules (`workholding_tests.rs`, `placement_tests.rs`).
2. **Parallel 3-Surface Adoption (`p56-m2`, `p56-m3`, `p56-m4`):** Adopts all `24` commands concurrently across three completely disjoint Wave 2 worktrees (`chip-gui`, `chip-cli`, `chip-mcp`), retiring **`70–71` front-end direct sites** (`38–39` GUI, `23` CLI, `9` MCP) — zeroing ALL GUI `setup_inspector/mod.rs`, `headless_api/{mod,workholding,fixture_plate}.rs`, `viewport_sync.rs`, `placement_modes.rs`, and `workholding_wizards/*.rs` direct sites, zeroing ALL CLI `workholding*.rs` and `commands/setup/*.rs` direct sites (`42 -> 19`), and zeroing ALL MCP `setups_workholding.rs` and `nesting_patterns.rs` direct sites (`28 -> 19`) — while fixing every audited D4 and D5 cross-surface defect:
   - **D4 Workholding, Plate Hardware, & Wizard bugs fixed:** Unified `RemoveFixture` pruning `op.avoid.fixture_ids`, `avoid_regions[*].fixture_ids` (marking linked ops + downstream Rest Machining dependents dirty), and `WcsOriginMode::FixtureDatumPin` WCS origin cleanup + transitive carryover invalidation across all 4 divergent paths; `RemovePlateHardware` clearing dangling `WcsOriginMode::FixtureDatumPin` WCS origins + carryover dirtying everywhere; MCP `plate_clamp` `strap_height_mm` / `bolt_diameter_mm` parameter mix-up (`setups_workholding.rs:1018`); CLI `add-rotary` skipping `setup.rotary.{chuck_diameter, chuck_length}` sync; MCP `add(kind="model")` colliding `len + 1` IDs with zero dirtying; MCP wizards missing auto-tool-picking and unique setup/sketch IDs across repeated invocations; GUI duplicate-fixture insertion/naming divergence (`"{name} (Copy)"` at `idx + 1` vs `"{name} Copy"` at end); pre-mutation plate slot validation preventing partial state on invalid slots; and `headless_api/pipeline.rs:1029` dropping `_history`.
   - **D5 Part Placement, Pose, Pattern, & Sheet Nesting bugs fixed:** MCP `setup_set_part_pose` using `posed_aabb_for_doc` instead of `posed_aabb_for_doc_mirrored` (silently computing wrong centers/Z-drops for `mirror_x`/`mirror_y` parts); `~480` LOC of duplicated pose/arrange/align/pattern/nest option math across CLI and MCP; atomic single-Undo 4-quadrant `MirrorXY` pattern execution across all 3 surfaces (retiring GUI's manual full-document clone rollback); unified `RemovePartPattern` `clear_sheet_nest` parity so clearing patterns consistently clears `setup.sheet_nest`; and GUI `headless_api/io.rs` recording phantom Undo entries before validation/execution.
3. **Compile-Time Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate (`p56-m5`):** Locks all **`34–35` newly migrated `pub` helpers** to `pub(crate)` (**`22 -> 56–57` locked helpers, including `ProjectDocument::mark_setup_and_carryover_dependents_dirty`**), tightens `command_encapsulation_guard.rs` with zero-slack post-Phase-56 ceilings and bans direct `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, and `.part_patterns.{push,remove}(` in production front-ends, updates GUI `mcp_bridge/dispatch.rs` (`is_session_command_tool` from `10 -> 19` tools, leaving only 4 tools in the transitional dirtying fallback), updates `chip-demos` and `chip-project/tests/*` callers onto `ProjectSession::execute_with_context`, migrates **`28` D4/D5 BDD `world_project_mut` sites** (`16` D4 + `12` D5), wires and untags all **`35` incoming `@ignore` scenarios** across `3` new `.feature` files on all 4 drivers (`1,497 -> 1,532` Active scenarios across `156` `.feature` files; `0` edits to all `153` pre-existing `.feature` files) with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p56_negative_tests.rs`), keeps **`18 / 18` `honesty_guards` at `0` allowlists**, synchronizes `specs/{01,03,05,06,08,09,10,12,13}`, refreshes progression / Command Burndown / step graph, and passes the streamlined single-pass verification gate.

> [!NOTE]
> **Multi-Phase Staging Note:** Phase 56 completes **Workholding, Fixture Plate Hardware, Wizards (`D4`)** and **Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`D5`)**, dropping remaining direct sites from `365 -> ~266–267` (`~79.0%` command-routed, `1,000+` command sites) and locking `ProjectDocument::mark_setup_and_carryover_dependents_dirty` permanently inside `chip-project`. The remaining unmigrated domains — Project Properties, Tool Library, Material Presets & Machine Swap (`D7`), 2D Sketches, Typography & Vector Import (`D6`), CAD Models, Associative Reload & Persistence (`D8`), Runtime Pipeline / Cache Reconciliation & Final Session Lockout (`D9`), and remaining BDD Read-Only `internal_peeks` (`D10`) — remain tracked cleanly in [`BACKLOG.md`](../../BACKLOG.md). Unscheduled adjacent items (the Makera vise fixture models library expansion and BDD stock simulation harness routing) stay separate in [`BACKLOG.md`](../../BACKLOG.md) so Makera presets plug straight into `ProjectCommand::AddFixture` and existing `.feature` files remain 100% untouched.

---

## Verified Post-`v0.55.0` Live Baseline (`70f02d5f`)

| Surface | Crate / Scope | Command Sites | Direct Sites | `%` Cmd-Routed | Direct-Site Breakdown |
| :--- | :--- | ---: | ---: | ---: | :--- |
| **GUI** | `chip-gui` | 121 (`89 cmd + 32 query`) | **126** | 49.0% | `legacy_doc_mut: 28`, `legacy_doc_and_history_mut: 76`, `&mut ProjectDocument: 19`, `let mut proj: 3` |
| **CLI** | `chip-cli` | 41 (`26 cmd + 15 query`) | **42** | 49.4% | `legacy_doc_mut: 0`, `legacy_doc_and_history_mut: 0`, `&mut ProjectDocument: 3`, `let mut proj: 39` |
| **MCP** | `chip-mcp` | 48 (`25 cmd + 23 query`) | **28** | 63.2% | `legacy_doc_mut: 1`, `legacy_doc_and_history_mut: 0`, `&mut ProjectDocument: 26`, `let mut proj: 1` |
| **BDD** | `chip-bdd` (`steps`+`driver`) | 659 (`125 cmd + 11 query + 523 driver`) | **169** | 79.6% | `world_project_mut: 115`, `internal_peeks: 54` |
| **Total** | All 4 surfaces | **869** | **365** | **70.4%** | **`22`** `pub(crate)` locked helpers · **`1`** `NON_LIFECYCLE_ALLOWLIST` (`cli/generate.rs`: 2 hits) |

---

## Architecture & CAD-Context Command Boundary (`execute_with_context`)

```text
  Desktop GUI (`chip-gui`)           Headless CLI (`chip-cli`)          Automation (`chip-mcp`)
  ────────────────────────           ─────────────────────────          ───────────────────────
  ProjectTab::doc_session            One-shot ProjectSession::new       McpSessionState::session
   ├─ Setup Inspector (Fixtures,      ├─ `workholding add|add-plate|     ├─ `workholding_add`
   │   Plate Editor, Placements)      │   add-rotary|add-pin|add-clamp|  ├─ `workholding_remove`
   ├─ Workholding Wizards (Flip Jig,  │   edit-pin|edit-clamp|rm|wizard` ├─ `workholding_wizard`
   │   Soft Jaws, Fixture Plate)      ├─ `setup set-model-pose|          ├─ `setup_set_model_pose`
   ├─ Browser / Drag Reorder /        │   set-part-pose|arrange|align`   ├─ `setup_set_part_pose`
   │   Placement Modes / ViewportSync ├─ `setup pattern|nest`            ├─ `setup_arrange_parts`
   └─ Headless API (`workholding`,    └─ `transform-model --setup`       ├─ `setup_align_parts`
       `fixture_plate`, `io`, `mod`)                                     └─ `pattern_manage` / `nest_sheet`
                │                                │                                │
                └────────────────┬───────────────┴────────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────────────────────┐
              │  chip_project::ProjectSession (`crates/chip-project/src/`)       │
              │  ├─ session.rs   (execute(cmd) -> execute_with_context(cmd, ctx))│
              │  │               reuses `QueryContext<'_>` (`primary_cad`,       │
              │  │               `cad_docs`); `ProjectCommand` stays 100% serde! │
              │  └─ commands/                                                    │
              │      ├─ mod.rs             (55 ProjectCommand variants, dispatch)│
              │      ├─ outcome.rs         (CommandOutcome & CommandError)       │
              │      ├─ setup_lifecycle.rs (5 Setup Lifecycle commands)          │
              │      ├─ op_lifecycle.rs    (6 Operation Lifecycle commands)      │
              │      ├─ setup_config.rs    (6 D1 Setup Configuration commands)   │
              │      ├─ keepout.rs         (8 D3 Keep-Out Region commands)       │
              │      ├─ op_config.rs       (6 D2 Op Config / Advisor commands)   │
              │      ├─ workholding.rs     (15 D4 Workholding & Wizard commands) │
              │      ├─ placement.rs       (9 D5 Placement/Pattern/Nest commands)│
              │      └─ *_tests.rs         (domain-focused unit & serde suites)  │
              └──────────────────────────────────────────────────────────────────┘
```

### Architectural Enabler: `ProjectSession::execute_with_context`
- **Signature:** `pub fn execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>) -> Result<CommandOutcome, CommandError>` on `ProjectSession`, with `pub fn execute(&mut self, cmd: ProjectCommand)` delegating cleanly to `self.execute_with_context(cmd, &QueryContext::empty())`.
- **Why:** D4 workholding wizards (`ApplyFlipJigWizard`, `ApplySoftJawWizard`, `ApplyFixturePlateWizard`) and D5 geometry-aware commands (`SetSetupPartPlacement`, `ArrangeSetupParts`, `AlignSetupParts`, `ApplyPartPattern`, `NestSetupSheet`) require read-only access to loaded `CadDocument`s (`ctx.primary_cad` / `ctx.cad_docs`) for silhouette extraction, part bounds, mirrored AABB grounding, and collision-free layout.
- **Invariant Preserved:** `ProjectCommand` stays **100% `Serialize + Deserialize`** (never embedding heavy CAD meshes or geometry blobs), every existing `session.execute(...)` call site remains source-compatible, and all CAD-dependent D4/D5 validation, tool-picking, ID allocation, Undo recording, and transitive carryover invalidation live inside `chip-project`.

---

## Audited `v0.55.0` Divergences & Safety Bugs Eliminated by Phase 56

| Domain | Audited Defect on `v0.55.0` (`70f02d5f`) | Affected Surface(s) | Unified Behavior Under `ProjectSession::execute_with_context` |
| :-: | :--- | :--- | :--- |
| **D4** | **4 divergent `RemoveFixture` paths leaving dangling references:** MCP `tool_workholding_remove` leaves dangling `op.avoid.fixture_ids`, `avoid_regions[*].fixture_ids`, and `WcsOriginMode::FixtureDatumPin` while marking **zero** operations or carryover setups dirty; GUI Browser & Fixtures Tab skip pruning keep-out/WCS refs; CLI omits `FixtureDatumPin` cleanup, cross-setup shared-region dirtying, and carryover invalidation | `chip-gui`, `chip-cli`, `chip-mcp` | `RemoveFixture` atomically removes the fixture, prunes `op.avoid.fixture_ids` across setup ops, prunes `avoid_regions[*].fixture_ids` across all shared keep-outs (dirtying linked ops + downstream Rest Machining dependents), reverts any `WcsOriginMode::FixtureDatumPin` referencing the removed fixture to `StockBox`, marks setup + transitive carryover dependents dirty, and records Undo |
| **D4** | **Dangling `WcsOriginMode::FixtureDatumPin` on plate pin removal everywhere:** Neither `remove_plate_hardware` nor GUI `fixture_plate_editor.rs` checks whether `setup.wcs.origin` points to the removed `(fixture_id, pin_id)` | `chip-project`, `chip-gui`, `chip-cli`, `chip-mcp` | `RemovePlateHardware` reverts matching `WcsOriginMode::FixtureDatumPin` WCS origins to `StockBox` and runs `mark_setup_and_carryover_dependents_dirty` |
| **D4** | **MCP `plate_clamp` parameter mix-up:** `setups_workholding.rs:1018` passes `strap_height_mm` into `FixturePlateClamp::default_at`'s `bolt_diameter_mm` argument (e.g., `strap_height_mm = 12` silently produces an M12 bolt on an M6 plate) | `chip-mcp` (`setups_workholding.rs:1018`) | `AddPlateClamp` accepts a strongly typed `FixturePlateClamp` with explicit `bolt_diameter_mm` and `strap_height_mm` fields validated independently |
| **D4** | **CLI `add-rotary` skips chuck sync & MCP `add(kind="model")` collides IDs:** CLI `add-rotary` omits syncing `setup.rotary.{chuck_diameter, chuck_length}`; MCP `add(kind="model")` builds `len + 1` IDs (colliding after deletions) with zero operation dirtying | `chip-cli`, `chip-mcp` | `AddFixture` enforces unique non-empty fixture IDs, syncs `setup.rotary.{chuck_diameter, chuck_length}` for rotary fixtures, registers optional fixture `ModelEntry`, and runs transitive carryover dirtying |
| **D4** | **Missing transitive carryover invalidation & dropped Undo:** All D4 `mutations.rs` helpers + `apply_flip_jig_plan` skip transitive carryover dependents; `headless_api/pipeline.rs:1029` drops `_history` | `chip-project`, `chip-gui` | Every D4 geometry/workholding mutation calls `mark_setup_and_carryover_dependents_dirty` and records Undo inside `ProjectSession` |
| **D4** | **GUI Duplicate Fixture divergence:** Browser inserts at `idx + 1` as `"{name} (Copy)"`; Fixtures Tab appends at end as `"{name} Copy"` | `chip-gui` (`browser/mod.rs`, `fixtures_tab.rs`) | `DuplicateFixture` inserts deterministically at `idx + 1` with unique ID and canonical `"{name} (Copy)"` naming + carryover dirtying everywhere |
| **D4** | **MCP wizards missing auto-tool picking & unique IDs:** Repeated MCP wizard runs produce duplicate setup/sketch IDs and unset tool IDs | `chip-mcp` (`setups_workholding.rs`) | `ApplyFlipJigWizard`, `ApplySoftJawWizard`, and `ApplyFixturePlateWizard` allocate globally unique setup/sketch/fixture IDs, pick compatible cutters (`pick_pin_tool`/`pick_flat_endmill_id`), and run carryover dirtying |
| **D4** | **Mutate-then-rollback on plate slot validation:** CLI & MCP mutate `pins`/`clamps` before validating slots | `chip-cli`, `chip-mcp` | `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp`, and `UpdatePlateClamp` validate grid bounds, hole kind, and unique hardware IDs *before* mutating or recording Undo |
| **D5** | **MCP `setup_set_part_pose` ignores `mirror_x`/`mirror_y`:** Uses `posed_aabb_for_doc` instead of `posed_aabb_for_doc_mirrored`, silently computing wrong centers/Z-drops for mirrored parts | `chip-mcp` (`setups_workholding.rs`) | `SetSetupPartPlacement` computes mirrored AABBs exclusively via `posed_aabb_for_doc_mirrored` across all surfaces |
| **D5** | **~480 LOC duplicated pose/arrange/align/pattern/nest option math & GUI `MirrorXY` rollback fragility:** GUI runs 3 sequential `apply_part_pattern` calls with manual full-doc clone rollback while CLI/MCP lack atomic `MirrorXY` | `chip-gui`, `chip-cli`, `chip-mcp` | `ApplyPartPattern` supports single and atomic 4-quadrant `MirrorXY` batch execution under one Undo snapshot; shared option math lives strictly inside `commands/placement.rs` |
| **D5** | **`ClearPatterns` vs `remove_part_pattern(None)` inconsistency & GUI headless premature Undo:** GUI clears `setup.sheet_nest` while CLI/MCP leave `sheet_nest` populated; `headless_api/io.rs:725,809,842` record Undo *before* validating/executing | `chip-gui`, `chip-cli`, `chip-mcp` | `RemovePartPattern { clear_sheet_nest }` unifies sheet-nest cleanup; all D5 commands validate *before* pushing Undo so rejected requests leave zero phantom Undo entries |

---

## Finalized `24` Workholding & Placement `ProjectCommand` Specification (`31 -> 55` Total Variants)

### Domain D4 — Workholding Fixtures, Fixture Plate Hardware, & Wizards (`15` Commands in `commands/workholding.rs`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `AddFixture` | `setup_idx: usize`, `fixture: FixtureSpec`, `register_fixture_model: Option<ModelEntry>`, `undo_label: Option<String>` | `FixtureAdded { setup_idx, setup_id, fixture_idx, fixture_id, name, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `EmptyName`, `EmptyId`, `DuplicateId`, `NonFiniteCoordinate` | Allocates unique fixture ID when empty or rejects duplicate ID; validates non-blank name & finite dimensions/pose; optionally registers fixture `ModelEntry` in `doc.models`; syncs `setup.rotary.{chuck_diameter, chuck_length}` for rotary fixtures; records Undo and runs `mark_setup_and_carryover_dependents_dirty` |
| 2 | `UpdateFixture` | `setup_idx: usize`, `fixture_idx: usize`, `fixture: FixtureSpec`, `undo_label: Option<String>` | `FixtureUpdated { setup_idx, setup_id, fixture_idx, fixture_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `EmptyName`, `EmptyId`, `DuplicateId`, `NonFiniteCoordinate` | Validates bounds, non-blank name, unique ID against siblings, and finite parameters; zero-Undo no-op when unchanged; syncs rotary chuck dims when rotary fixture edited; marks setup + transitive carryover dependents dirty |
| 3 | `ReplaceSetupFixtures` | `setup_idx: usize`, `fixtures: Vec<FixtureSpec>`, `undo_label: Option<String>` | `SetupFixturesReplaced { setup_idx, setup_id, fixture_count, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `EmptyName`, `EmptyId`, `DuplicateId`, `NonFiniteCoordinate` | Validates unique IDs & non-blank names across replacement list; prunes dangling op/keep-out/WCS datum-pin refs for any removed fixture IDs; zero-Undo no-op when unchanged; syncs rotary dims and runs transitive carryover dirtying |
| 4 | `RemoveFixture` | `setup_idx: usize`, `fixture_idx: usize` | `FixtureRemoved { setup_idx, setup_id, removed_fixture_id, removed_name, remaining_fixtures, wcs_origin_reset, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange` | Atomically removes fixture, prunes `op.avoid.fixture_ids` in setup, prunes `avoid_regions[*].fixture_ids` across all shared keep-outs (marking referencing ops + downstream Rest Machining dependents dirty), resets `WcsOriginMode::FixtureDatumPin` matching removed fixture to `StockBox`, marks setup + transitive carryover dependents dirty, and records Undo |
| 5 | `DuplicateFixture` | `setup_idx: usize`, `fixture_idx: usize` | `FixtureDuplicated { setup_idx, setup_id, source_idx, new_idx, new_fixture_id, new_name, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange` | Inserts clone deterministically at `fixture_idx + 1` with unique ID and `"{name} (Copy)"` label; records Undo and runs transitive carryover dirtying |
| 6 | `ReorderFixture` | `setup_idx: usize`, `from_idx: usize`, `to_slot: usize` | `FixtureReordered { setup_idx, setup_id, from_idx, to_idx, changed }` | `SetupOutOfRange`, `FixtureOutOfRange`, `SlotOutOfRange` | Zero-Undo no-op when `to_slot == from_idx \|\| to_slot == from_idx + 1`; otherwise moves via internal `move_fixture_to_slot_in_project` and preserves unrelated setups `Clean` |
| 7 | `SetSetupAutoAvoidFixtures` | `setup_idx: usize`, `enabled: bool` | `SetupAutoAvoidFixturesUpdated { setup_idx, setup_id, enabled, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange` | Zero-Undo no-op when unchanged; updates `setup.auto_avoid_fixtures`, records Undo, and runs transitive carryover dirtying |
| 8 | `AddPlateDowelPin` | `setup_idx: usize`, `fixture_idx: usize`, `pin: FixturePlateDowelPin`, `snap_to_nearest_valid: bool` | `PlateDowelPinAdded { setup_idx, setup_id, fixture_idx, pin_idx, pin_id, col, row, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `NotAFixturePlate`, `InvalidPlateSlot`, `DuplicateId`, `NonFiniteCoordinate` | Pre-validates fixture is `FixturePlate`, grid bounds & dowel-hole kind (snapping only when requested), unique hardware ID, and positive finite diameter/height *before* mutating or recording Undo; runs transitive carryover dirtying |
| 9 | `UpdatePlateDowelPin` | `setup_idx: usize`, `fixture_idx: usize`, `pin_idx: usize`, `pin: FixturePlateDowelPin`, `snap_to_nearest_valid: bool` | `PlateDowelPinUpdated { setup_idx, setup_id, fixture_idx, pin_idx, pin_id, col, row, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `NotAFixturePlate`, `PlateHardwareNotFound`, `InvalidPlateSlot`, `DuplicateId`, `NonFiniteCoordinate` | Pre-validates slot, hole kind, unique ID, and positive finite dims; zero-Undo no-op when unchanged; updates pin & runs transitive carryover dirtying |
| 10 | `AddPlateClamp` | `setup_idx: usize`, `fixture_idx: usize`, `clamp: FixturePlateClamp`, `snap_to_nearest_valid: bool` | `PlateClampAdded { setup_idx, setup_id, fixture_idx, clamp_idx, clamp_id, col, row, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `NotAFixturePlate`, `InvalidPlateSlot`, `DuplicateId`, `NonFiniteCoordinate` | Pre-validates tapped-hole slot, unique hardware ID, and distinct positive finite `bolt_diameter_mm`, `strap_height_mm`, `strap_width_mm`, `strap_length_mm` *before* mutating (fixing MCP `strap_height_mm` mix-up!); runs transitive carryover dirtying |
| 11 | `UpdatePlateClamp` | `setup_idx: usize`, `fixture_idx: usize`, `clamp_idx: usize`, `clamp: FixturePlateClamp`, `snap_to_nearest_valid: bool` | `PlateClampUpdated { setup_idx, setup_id, fixture_idx, clamp_idx, clamp_id, col, row, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `NotAFixturePlate`, `PlateHardwareNotFound`, `InvalidPlateSlot`, `DuplicateId`, `NonFiniteCoordinate` | Pre-validates tapped-hole slot, unique ID, and finite positive dims; zero-Undo no-op when unchanged; updates clamp & runs transitive carryover dirtying |
| 12 | `RemovePlateHardware` | `setup_idx: usize`, `fixture_idx: usize`, `hardware_id: String` | `PlateHardwareRemoved { setup_idx, setup_id, fixture_idx, hardware_id, wcs_origin_reset, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `FixtureOutOfRange`, `NotAFixturePlate`, `PlateHardwareNotFound` | Removes matching pin or clamp; if removed pin matches `WcsOriginMode::FixtureDatumPin { fixture_id, pin_id, .. }`, resets WCS origin to `StockBox`; records Undo and runs transitive carryover dirtying |
| 13 | `ApplyFlipJigWizard` | `setup_idx: usize`, `config: FlipJigConfig` *(via `execute_with_context`)* | `FlipJigWizardApplied { setup_idx, flip_setup_idx, flip_setup_id, pin_sketch_id, created_op_ids, invalidated_setup_ids }` | `SetupOutOfRange`, `MissingCadContext`, `WizardFailed` | Builds plan using `ctx.primary_cad` / `ctx.cad_docs`, allocates globally unique setup & sketch IDs, auto-picks compatible dowel/facing cutters (`pick_pin_tool` / `pick_flat_endmill_id`), records single atomic Undo, and runs transitive carryover dirtying |
| 14 | `ApplySoftJawWizard` | `setup_idx: usize`, `config: SoftJawConfig` *(via `execute_with_context`)* | `SoftJawWizardApplied { setup_idx, jaw_setup_idx, jaw_setup_id, sketch_id, created_op_ids, invalidated_setup_ids }` | `SetupOutOfRange`, `MissingCadContext`, `WizardFailed` | Builds soft-jaw plan from `ctx` part silhouettes, allocates globally unique setup & sketch IDs, auto-picks compatible flat endmill, records single atomic Undo, and runs transitive carryover dirtying |
| 15 | `ApplyFixturePlateWizard` | `setup_idx: usize`, `config: FixturePlateWorkflowConfig` *(via `execute_with_context`)* | `FixturePlateWizardApplied { setup_idx, fixture_id, flip_setup_idx, flip_setup_id, pin_count, clamp_count, invalidated_setup_ids }` | `SetupOutOfRange`, `MissingCadContext`, `WizardFailed` | Builds fixture-plate workflow plan from `ctx`, allocates globally unique fixture/setup/sketch IDs, auto-picks compatible cutters, records single atomic Undo, and runs transitive carryover dirtying |

### Domain D5 — Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`9` Commands in `commands/placement.rs`)

| # | Variant | Payload Fields | Outcome (`CommandOutcome`) | Validation Errors (`CommandError`) | Invariants Enforced |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 16 | `SetSetupModelPose` | `setup_idx: usize`, `transform: ModelTransform`, `undo_label: Option<String>` | `SetupModelPoseUpdated { setup_idx, setup_id, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `NonFiniteCoordinate` | Validates finite translation/rotation/scale; zero-Undo no-op when unchanged; updates `setup.model_transform`, records Undo, and runs transitive carryover dirtying |
| 17 | `SetSetupPartPlacement` | `setup_idx: usize`, `model_id: String`, `body_index: Option<usize>`, `transform: ModelTransform`, `mirror_x: Option<bool>`, `mirror_y: Option<bool>`, `included: Option<bool>`, `z_ground: Option<ZGroundMode>`, `undo_label: Option<String>` *(via `execute_with_context`)* | `SetupPartPlacementUpdated { setup_idx, setup_id, model_id, body_index, mirror_x, mirror_y, included, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `PartNotFound`, `NonFiniteCoordinate` | Seeds placements when needed using `ctx.cad_docs`, validates finite transform, computes mirrored AABBs exclusively via **`posed_aabb_for_doc_mirrored`** (fixing MCP `mirror_x`/`mirror_y` Z-drop/centering bug!), applies optional `z_ground`, records Undo only on change, and runs transitive carryover dirtying |
| 18 | `ReplaceSetupPartPlacements` | `setup_idx: usize`, `placements: Vec<SetupPartPlacement>`, `undo_label: Option<String>` | `SetupPartPlacementsReplaced { setup_idx, setup_id, placement_count, changed, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `NonFiniteCoordinate` | Validates finite transform coordinates across all placements; zero-Undo no-op when unchanged; records Undo and runs transitive carryover dirtying (supports gizmo drag commit & batch replacement) |
| 19 | `ArrangeSetupParts` | `setup_idx: usize`, `options: ArrangePartsOptions` *(via `execute_with_context`)* | `SetupPartsArranged { setup_idx, setup_id, report: ArrangePartsReport, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `MissingCadContext`, `PlacementFailed`, `NonFiniteCoordinate` | Validates finite non-negative spacing & positive grid columns *before* mutating or recording Undo; runs internal `arrange_setup_parts` against `ctx.cad_docs`; records Undo only on success and runs transitive carryover dirtying |
| 20 | `AlignSetupParts` | `setup_idx: usize`, `mode: PartAlignMode`, `part_keys: Vec<String>` *(via `execute_with_context`)* | `SetupPartsAligned { setup_idx, setup_id, report: AlignPartsReport, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `MissingCadContext`, `PlacementFailed` | Validates setup & part selectors *before* recording Undo; runs internal `align_setup_parts` against `ctx.cad_docs`; records Undo only on success and runs transitive carryover dirtying |
| 21 | `ApplyPartPattern` | `setup_idx: usize`, `specs: Vec<PartPatternSpec>`, `undo_label: Option<String>` *(via `execute_with_context`)* | `PartPatternApplied { setup_idx, setup_id, pattern_ids, total_generated_instances, reports: Vec<PartPatternReport>, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `MissingCadContext`, `EmptyPatternBatch`, `PatternFailed`, `NonFiniteCoordinate` | Executes single pattern OR atomic multi-pattern batch (e.g., 4-quadrant `MirrorXY`) against a cloned setup candidate before committing — guaranteeing **zero partial mutation and zero Undo entry on failure** and **1 atomic Undo entry on success** across GUI, CLI, and MCP; runs transitive carryover dirtying |
| 22 | `RemovePartPattern` | `setup_idx: usize`, `pattern_id: Option<String>`, `clear_sheet_nest: bool` *(via `execute_with_context`)* | `PartPatternRemoved { setup_idx, setup_id, report: RemovePatternReport, sheet_nest_cleared, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `PatternNotFound`, `PatternFailed` | Validates target `pattern_id` existence (or clears all when `None`), removes generated instances via internal `remove_part_pattern`, optionally clears `setup.sheet_nest` (unifying `ClearPatterns` / `ClearNest` across GUI, CLI, and MCP!), records Undo, and runs transitive carryover dirtying |
| 23 | `NestSetupSheet` | `setup_idx: usize`, `spec: SheetNestSpec` *(via `execute_with_context`)* | `SetupSheetNested { setup_idx, setup_id, report: SheetNestReport, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange`, `MissingCadContext`, `NestFailed`, `NonFiniteCoordinate` | Pre-validates finite positive sheet dims & non-negative spacing *before* mutating; executes internal `nest_setup_sheet` against `ctx.cad_docs`; records Undo only on success (fixing GUI headless premature Undo!) and runs transitive carryover dirtying |
| 24 | `MigrateLegacyModelPose` | `setup_idx: usize` | `LegacyModelPoseMigrated { setup_idx, setup_id, migrated, invalidated_setup_ids, invalidated_op_ids }` | `SetupOutOfRange` | Copies legacy project-level model transform onto `setup_idx` and clears legacy pose under one Undo snapshot + transitive carryover dirtying, zeroing the last direct site in `setup_inspector/mod.rs` |

---

## Verified LOC Headroom Guardrails (`HEAD = 70f02d5f` / `v0.55.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC):

| File | Verified LOC (`70f02d5f`) | Headroom to `2,500` | Phase 56 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/panels/setup_inspector/tests.rs` | `2,498` | `2` | **PROACTIVE SPLIT (`p56-m2`):** Split existing `tests.rs` cleanly into modular domain test files (e.g., `tests.rs` `< 1,400` LOC + sibling `workholding_command_tests.rs` & `placement_command_tests.rs`) *before* adding any new GUI command tests |
| `crates/chip-gui/src/app/mod.rs` | `2,176` | `324` | Safe headroom; replace single D4 wizard/fixture direct site (`p56-m2`) without growing file |
| `crates/chip-project/src/mutations.rs` | `1,876` | `624` | **SHRINKS (`1,876 -> ~950` LOC):** Relocate D4 fixture, plate-hardware, and wizard helpers into `crates/chip-project/src/commands/workholding.rs` (`p56-m1`, locked `pub(crate)` in `p56-m5`) |
| `crates/chip-project/src/document.rs` | `1,858` | `642` | Safe headroom; flip `mark_setup_and_carryover_dependents_dirty`, `apply_setup_model_transform`, `apply_setup_part_placement`, `seed_setup_part_placements`, and `seed_setup_part_placements_for_parts` to `pub(crate)` in `p56-m5` |
| `crates/chip-cli/src/commands/workholding.rs` | `1,641` | `859` | **SHRINKS:** Route all `10` direct sites onto `ProjectSession::execute_with_context` (`p56-m3`) |
| `crates/chip-mcp/src/executor/setups_workholding.rs` | `1,582` | `918` | **SHRINKS:** Route all `3` D4 + `4` D5 direct sites onto `ProjectSession::execute_with_context`, eliminating duplicated option/AABB math (`p56-m4`) |
| `crates/chip-gui/src/app/viewport_controller/picking.rs` | `1,486` | `1,014` | Safe headroom; route `4` D5 picking/placement direct sites onto `ProjectSession::execute_with_context` (`p56-m2`) |
| `crates/chip-gui/src/panels/setup_inspector/fixtures_tab.rs` | `1,370` | `1,130` | Safe headroom; route all D4 fixture CRUD/duplicate/auto-avoid actions onto `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-gui/src/panels/setup_inspector/mod.rs` | `1,316` | `1,184` | Safe headroom; route remaining D4/D5 commit paths & `MigrateLegacyModelPose` onto `ProjectSession::execute_with_context`, **zeroing all direct sites in `setup_inspector/`** (`p56-m2`) |
| `crates/chip-mcp/src/executor/mod.rs` | `1,199` | `1,301` | Safe headroom; dispatch all `9` newly migrated D4/D5 tools directly against `&mut ProjectSession` + `QueryContext` (`p56-m4`) |
| `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs` | `1,186` | `1,314` | Safe headroom; route gizmo part-placement commit through `ReplaceSetupPartPlacements` / `SetSetupPartPlacement`, **zeroing `viewport_sync.rs`** (`p56-m2`) |
| `crates/chip-gui/src/panels/browser/mod.rs` | `1,134` | `1,366` | Safe headroom; route fixture duplicate/delete/reorder through `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-gui/src/app/headless_api/pipeline.rs` | `1,048` | `1,452` | Safe headroom; route remaining plate-hardware mutation (`L1029`, fixing dropped `_history`) onto `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-cli/src/commands/workholding_plate.rs` | `1,043` | `1,457` | Safe headroom; route all `4` direct sites onto `AddPlateDowelPin`/`UpdatePlateDowelPin`/`AddPlateClamp`/`UpdatePlateClamp`/`RemovePlateHardware` (`p56-m3`) |
| `crates/chip-gui/src/app/headless_api/io.rs` | `999` | `1,501` | Safe headroom; route all `7` D5 arrange/align/pattern/nest headless hooks onto `ProjectSession::execute_with_context` (fixing premature Undo on failure!) (`p56-m2`) |
| `crates/chip-gui/src/app/modals.rs` | `987` | `1,513` | Safe headroom; route `3` D4 fixture modal commits onto `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-gui/src/panels/setup_inspector/{fixtures_catalog_editors.rs,fixture_plate_editor.rs}` | `820` / `771` | `1,680+` | Safe headroom; route preset/plate pin/clamp add/update/remove onto `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-gui/src/panels/workholding_wizards/{fixture_plate,flip_jig,soft_jaws}.rs` | `795` / `619` / `760` | `1,705+` | Safe headroom; route all `6` wizard apply sites onto `ApplyFlipJigWizard`/`ApplySoftJawWizard`/`ApplyFixturePlateWizard`, **zeroing `workholding_wizards/`** (`p56-m2`) |
| `crates/chip-cli/src/commands/setup/{pose_rotary.rs,nesting_patterns.rs}` | `788` / `312` | `1,712+` | Safe headroom; route all `6` D5 CLI setup sites onto `ProjectSession::execute_with_context`, **zeroing ALL `commands/setup/*.rs`** (`p56-m3`) |
| `crates/chip-project/src/commands/mod.rs` | `742` | `1,758` | Safe headroom; add `24` D4/D5 `ProjectCommand` variants + dispatch arms (`~980` LOC, keeping handlers cleanly in `workholding.rs` and `placement.rs`) (`p56-m1`) |
| `crates/chip-project/tests/command_encapsulation_guard.rs` | `522` | `1,978` | Safe headroom; expand `LOCKED_COMMAND_HELPERS` (`22 -> 56–57`), ban direct `.fixtures.*`/`.part_placements.*`/`.part_patterns.*`, tighten zero-slack ceilings (`p56-m5`) |
| `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` | `521` | `1,979` | Safe headroom; add `9` D4/D5 tools to `is_session_command_tool` (`10 -> 19`), drop them from transitional fallback (`p56-m5`) |
| `crates/chip-cli/src/commands/{workholding_fixtures.rs,transform_model.rs}` | `475` / `337` | `2,025+` | Safe headroom; zero `workholding_fixtures.rs` (`3 -> 0`) and route `transform-model --setup` via `SetSetupModelPose` (`p56-m3`) |
| `crates/chip-mcp/src/executor/nesting_patterns.rs` | `387` | `2,113` | **ZEROED:** Route both `pattern_manage` and `nest_sheet` onto `ApplyPartPattern`/`RemovePartPattern`/`NestSetupSheet` (`p56-m4`) |
| `crates/chip-gui/src/app/viewport_controller/placement_modes.rs` | `327` | `2,173` | **ZEROED:** Route remaining fixture/plate placement click onto `ProjectSession::execute` (`p56-m2`) |
| `crates/chip-gui/src/app/headless_api/{workholding.rs,fixture_plate.rs,mod.rs}` | `300` / `190` / `173` | `2,200+` | **ALL 3 ZEROED:** Route remaining `7` + `3` + `3` D4/D5 sites onto `ProjectSession::execute_with_context` (`p56-m2`) |
| `crates/chip-project/src/session.rs` | `160` | `2,340` | Safe headroom; add `execute_with_context(&mut self, cmd, ctx)` (`~185` LOC) (`p56-m1`) |
| `crates/chip-project/src/lib.rs` | `117` | `2,383` | Shrinks further by removing `~28` locked D4/D5 helper re-exports (`p56-m5`) |

---

## Verified `pub(crate)` Encapsulation Lock List (`34–35` Newly Locked Helpers in `p56-m5`, `22 -> 56–57` Total)

Grep verification across all 21 workspace crates confirmed exact definitions and external callers for every D4 and D5 helper:

| Domain | Helper(s) | Location | Count | Locked to `pub(crate)` in `p56-m5`? |
| :-: | :--- | :--- | ---: | :--- |
| **D4** | `add_fixture_preset_in_setup`, `add_fixture_plate_in_setup`, `add_rotary_module_fixture_in_setup`, `insert_vise_preset_in_setup`, `add_vise_preset_in_setup`, `insert_vblock_fixture_in_setup`, `add_vblock_fixture_in_setup`, `insert_parallels_fixture_in_setup`, `add_parallels_fixture_in_setup`, `insert_block123_fixture_in_setup`, `add_block123_fixture_in_setup` | `commands/workholding.rs` (moved from `mutations.rs`; re-exports removed from `lib.rs`) | `11` | **YES (#1–#11)** |
| **D4** | `add_plate_dowel_pin`, `update_plate_dowel_pin`, `add_plate_clamp`, `update_plate_clamp`, `remove_plate_hardware` | `commands/workholding.rs` (moved from `mutations.rs`; re-exports removed from `lib.rs`) | `5` | **YES (#12–#16)** |
| **D4** | `duplicate_fixture_in_setup`, `move_fixture_to_slot_in_project`, `apply_flip_jig_plan`, `apply_soft_jaw_plan`, `apply_fixture_plate_workflow_plan` | `commands/workholding.rs` (moved from `mutations.rs`; re-exports removed from `lib.rs`) | `5` | **YES (#17–#21)** |
| **D4** | `snapshot_rest_upstream_ids`, `next_unique_setup_id` | `mutations.rs` (already 0 external callers; `snapshot_rest_upstream_ids` re-export removed from `lib.rs`) | `2` | **YES (#22–#23)** |
| **D5** | **`ProjectDocument::mark_setup_and_carryover_dependents_dirty`** | `document.rs` (0 external callers after `p56-m2` zeros `setup_inspector/mod.rs` & `viewport_sync.rs`!) | `1` | **YES (#24 — Key Milestone Lock!)** |
| **D5** | `ProjectDocument::apply_setup_model_transform`, `ProjectDocument::apply_setup_part_placement`, `ProjectDocument::seed_setup_part_placements`, `seed_setup_part_placements_for_parts` | `document.rs` (`seed_setup_part_placements_for_parts` re-export removed from `lib.rs`) | `4` | **YES (#25–#28)** |
| **D5** | `arrange_setup_parts`, `align_setup_parts` | `placement.rs` (re-exports removed from `lib.rs`) | `2` | **YES (#29–#30)** |
| **D5** | `apply_part_pattern`, `remove_part_pattern`, `rebuild_pattern_placements`, `nest_setup_sheet` | `patterns.rs` & `nesting.rs` (re-exports removed from `lib.rs`) | `4` | **YES (#31–#34)** |
| **D5** | `next_pattern_id` *(optional — lock if 0 remaining front-end preview callers)* | `patterns.rs` (re-export removed from `lib.rs` if locked) | `0–1` | **YES (#35 if unused outside `chip-project`)** |
| **Total** | **Phase 56 Newly Locked Helpers (`22 -> 56–57` cumulative)** | `crates/chip-project/src/` | **`34–35`** | Verified at `0` external references in `command_encapsulation_guard.rs` |

---

## 3-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.55.0 / 70f02d5f — Phase 56 planning baseline + 3 new @ignore .feature files [35 scenarios])
 │
 ├── Wave 1 (Core CAD-Context Boundary & 24 D4+D5 Commands — 1 Worktree):
 │    └── p56-m1 (crates/chip-project/src/{session.rs,lib.rs,mutations.rs,document.rs,
 │                commands/{mod,outcome,workholding,workholding_tests,placement,placement_tests}.rs};
 │                adds ProjectSession::execute_with_context + 15 D4 + 9 D5 commands;
 │                all 34–35 migrated helpers stay `pub` through Wave 1/Wave 2 for parallel builds)
 │
 ├── Wave 2 (3 Completely Disjoint Parallel Worktrees after p56-m1 lands):
 │    ├── p56-m2 (crates/chip-gui/ ONLY — proactively split setup_inspector/tests.rs [2,498 LOC] first;
 │    │           burn 38–39 GUI direct sites [126 -> 87–88]; zero setup_inspector/mod.rs,
 │    │           headless_api/{mod,workholding,fixture_plate}.rs, viewport_sync.rs,
 │    │           placement_modes.rs, and workholding_wizards/*.rs; migrate browser/mod.rs,
 │    │           browser/drag_reorder.rs, app/{mod,modals}.rs, picking.rs, headless_api/{io,pipeline}.rs;
 │    │           new tests in workholding_command_tests.rs & placement_command_tests.rs!)
 │    ├── p56-m3 (crates/chip-cli/ + CLI Reference & skills/chipcutter-cli/ ONLY —
 │    │           burn 23 CLI direct sites [42 -> 19, -54.8%]; zero ALL workholding*.rs [17 -> 0]
 │    │           and ALL commands/setup/*.rs [6 -> 0], plus transform_model.rs --setup;
 │    │           fix add-rotary chuck sync, RemoveFixture/RemovePlateHardware WCS cleanup,
 │    │           pre-mutation plate slot validation, and ClearPatterns sheet_nest parity)
 │    └── p56-m4 (crates/chip-mcp/ ONLY — burn 9 MCP direct sites [28 -> 19]; zero ALL
 │                setups_workholding.rs [7 -> 0] & nesting_patterns.rs [2 -> 0]; fix plate_clamp
 │                bolt_diameter_mm/strap_height_mm mix-up, remove dangling refs & zero dirtying,
 │                add(kind="model") ID collisions, wizard auto-tool/unique IDs, and
 │                setup_set_part_pose mirrored AABB bug!)
 │
 └── Wave 3 (Encapsulation Lock, Ratchet Tightening, BDD Migration, 4-Driver Parity, & Gate — 1 Worktree):
      └── p56-m5 (lock all 34–35 helpers pub(crate) incl. mark_setup_and_carryover_dependents_dirty;
                  update chip-demos & chip-project/tests/*; update gui mcp_bridge/dispatch.rs to
                  19 command tools [leaving only 4 in fallback]; tighten command_encapsulation_guard.rs
                  zero-slack ceilings + ban direct .fixtures.* / .part_placements.* / .part_patterns.*;
                  migrate 28 D4/D5 BDD world_project_mut sites; wire & untag all 35 incoming @ignore
                  scenarios across 3 new .feature files on all 4 drivers; add p56_negative_tests.rs;
                  keep 18/18 honesty_guards at 0 allowlists; sync real specs/{01,03,05,06,08,09,10,12,13};
                  refresh progression + Command Burndown + step graph; streamlined single-pass gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files (Strictly Disjoint Per Wave) |
| :--- | :---: | :--- | :--- |
| `p56-m1` | 1 | `phase-56-m1` / `../ChipCutter-wt-p56-m1` | `crates/chip-project/src/{session.rs,lib.rs,mutations.rs,document.rs,placement.rs,patterns.rs,nesting.rs}`, `crates/chip-project/src/commands/{mod.rs,outcome.rs,workholding.rs,workholding_tests.rs,placement.rs,placement_tests.rs}` |
| `p56-m2` | 2 | `phase-56-m2` / `../ChipCutter-wt-p56-m2` | `crates/chip-gui/` ONLY (`panels/setup_inspector/{mod.rs,fixtures_tab.rs,fixtures_catalog_editors.rs,fixture_plate_editor.rs,tests.rs,workholding_command_tests.rs,placement_command_tests.rs}`, `panels/workholding_wizards/{fixture_plate,flip_jig,soft_jaws}.rs`, `panels/browser/{mod.rs,drag_reorder.rs}`, `app/{mod.rs,modals.rs,viewport_controller/{picking.rs,placement_modes.rs,viewport_sync.rs},headless_api/{mod.rs,workholding.rs,fixture_plate.rs,io.rs,pipeline.rs}}`) |
| `p56-m3` | 2 | `phase-56-m3` / `../ChipCutter-wt-p56-m3` | `crates/chip-cli/` (`commands/{workholding.rs,workholding_fixtures.rs,workholding_plate.rs,transform_model.rs}`, `commands/setup/{pose_rotary.rs,nesting_patterns.rs,tests.rs}`, `tests/`) + CLI Reference (`docs/cli-reference.md`, web docgen) & `skills/chipcutter-cli/` ONLY |
| `p56-m4` | 2 | `phase-56-m4` / `../ChipCutter-wt-p56-m4` | `crates/chip-mcp/` ONLY (`executor/{mod.rs,setups_workholding.rs,nesting_patterns.rs}`, `catalog/` for optional schema parity descriptions) |
| `p56-m5` | 3 | `phase-56-m5` / `../ChipCutter-wt-p56-m5` | `crates/chip-project/src/{lib.rs,document.rs,mutations.rs,placement.rs,patterns.rs,nesting.rs,commands/workholding.rs}`, `crates/chip-project/tests/{command_encapsulation_guard.rs,m106_modular_fixture_plates.rs,m108_fixture_plate_wizard.rs,multimodel_project_tests.rs,workholding_e2e.rs,phase47_samples_sim.rs,sheet_nesting_shared_tabs_sim.rs,mesh_25d_cam_synergy.rs}`, `crates/chip-demos/src/{fixture_plate_flip.rs,nesting_patterns_samples.rs}`, `crates/chip-gui/src/app/mcp_bridge/dispatch.rs`, `behavior/setups/{workholding_fixture_command_parity.feature,fixture_plate_and_wizard_command_parity.feature,part_placement_and_nesting_command_parity.feature}`, `crates/chip-bdd/` (`driver/`, `steps/`, `p56_negative_tests.rs`), `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py`, `specs/{01,03,05,06,08,09,10,12,13}` |

---

## Baseline (`v0.55.0`) vs. Phase 56 Targets (Tier 2: D4 + D5)

| Metric | Verified `v0.55.0` Baseline (`70f02d5f`) | Phase 56 Target (`p56-m5`) |
| :--- | :--- | :--- |
| Typed `ProjectCommand` catalog (`chip-project`) | `31` commands (`execute` only) | **`55` commands** (`+24`: `15` D4 + `9` D5; CAD-aware `execute_with_context`, 100% serde) |
| `pub(crate)`-locked mutation helpers | `22` locked helpers | **`56–57` locked helpers** (`+34–35`: `23` D4 + `11–12` D5, **including `mark_setup_and_carryover_dependents_dirty`**) |
| `NON_LIFECYCLE_ALLOWLIST` in `command_encapsulation_guard.rs` | `1` entry (`cli/generate.rs`: 2 hits) | **`1` entry** (`cli/generate.rs` only) + **new bans** on `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, `.part_patterns.{push,remove}(` |
| GUI `mcp_bridge/dispatch.rs` command-routed tools | `10` tools (`is_session_command_tool`) | **`19` tools** (`+9`; only `4` unmigrated tools remain in transitional fallback!) |
| GUI direct sites (`chip-gui`) | `126` (`28 / 76 / 19 / 3`) | **`87–88`** (`-38` to `-39`; `0` in `setup_inspector/mod.rs`, `headless_api/{mod,workholding,fixture_plate}.rs`, `viewport_sync.rs`, `placement_modes.rs`, `workholding_wizards/`) |
| CLI direct sites (`chip-cli`) | `42` (`0 / 0 / 3 / 39`) | **`19`** (`-23`, `-54.8%`; `0` in `workholding*.rs` and `commands/setup/*.rs`!) |
| MCP direct sites (`chip-mcp`) | `28` (`1 / 0 / 26 / 1`) | **`19`** (`-9`; `0` in `setups_workholding.rs` and `nesting_patterns.rs`!) |
| BDD direct sites (`chip-bdd`) | `169` (`115 world_project_mut` + `54 internal_peeks`) | **`141`** (`-28` D4/D5 `world_project_mut` sites migrated) |
| **Total Command Architecture Burndown** | **`365` direct / `869` cmd (`70.4%` routed)** | **`~266–267` direct / `1,000+` cmd (`~79.0%` routed; `-98` to `-99` direct sites)** |
| Active BDD scenarios (`behavior/`) | `1,497` Active across `153` `.feature` files (`0` `@ignore`) | **`1,532` Active across `156` `.feature` files** (`+35` incoming cross-surface parity scenarios across `3` new files; `0` edits to all `153` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `18 / 18` passing (`0` allowlists) | **`18 / 18` passing (`0` allowlists)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC (`setup_inspector/tests.rs` at `2,498`) | **`0` files `> 2,500` LOC** (`setup_inspector/tests.rs` split proactively in `p56-m2`; `mutations.rs` shrunk to `< 1,000` LOC) |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`35` Expanded Scenarios Across `3` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 56 planning baseline, strictly follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using pure CNC Machinist vocabulary (zero internal Rust, crate, struct, or flag jargon), monotonic `Given* -> When+ -> Then+` flow, single-target `When`, atomic current-state `Then` (zero `"while"` clauses), independent distinct randomized variables where ranges overlap, separated positive/negative and standalone Undo scenarios, and pass **`18 / 18` `honesty_guards`** at **`0` allowlists** and **`4 / 4` behavior meta audits** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/setups/workholding_fixture_command_parity.feature`](../../behavior/setups/workholding_fixture_command_parity.feature) | CNC Machinist | 8 | `11` | `p56-m1`–`p56-m4`, wired & untagged in `p56-m5` |
| [`behavior/setups/fixture_plate_and_wizard_command_parity.feature`](../../behavior/setups/fixture_plate_and_wizard_command_parity.feature) | CNC Machinist | 7 | `12` | `p56-m1`–`p56-m4`, wired & untagged in `p56-m5` |
| [`behavior/setups/part_placement_and_nesting_command_parity.feature`](../../behavior/setups/part_placement_and_nesting_command_parity.feature) | CNC Machinist | 9 | `12` | `p56-m1`–`p56-m4`, wired & untagged in `p56-m5` |
| **Total** | | **24** | **`35`** | All untagged to `0` `@ignore` in `p56-m5` |

---

## Milestones

### Milestone p56-m1 — `execute_with_context` & 24 Workholding / Placement Core Commands ([`001-workholding-and-placement-commands-core.md`](001-workholding-and-placement-commands-core.md))
- Add `ProjectSession::execute_with_context(&mut self, cmd: ProjectCommand, ctx: &QueryContext<'_>)` keeping `ProjectCommand` 100% `Serialize + Deserialize` with `execute(cmd)` delegating cleanly to `QueryContext::empty()`.
- Implement `crates/chip-project/src/commands/workholding.rs` (`15` D4 commands) and `crates/chip-project/src/commands/placement.rs` (`9` D5 commands), bringing `ProjectCommand` from `31 -> 55` variants with exhaustive unit & `serde_json` round-trip tests (`workholding_tests.rs`, `placement_tests.rs`) while keeping all `34–35` migrated helpers temporarily `pub` through Wave 2.

### Milestone p56-m2 — Desktop GUI Workholding & Placement Command Adoption ([`002-gui-workholding-and-placement-adoption.md`](002-gui-workholding-and-placement-adoption.md))
- Proactively split `crates/chip-gui/src/panels/setup_inspector/tests.rs` (`2,498` LOC) before adding sibling `workholding_command_tests.rs` and `placement_command_tests.rs`.
- Migrate all **`38–39` D4 + D5 GUI direct sites** onto `ProjectSession::execute_with_context`, zeroing `setup_inspector/mod.rs`, `headless_api/{mod,workholding,fixture_plate}.rs`, `viewport_sync.rs`, `placement_modes.rs`, and `workholding_wizards/*.rs`, fixing duplicate-fixture divergence, `headless_api/pipeline.rs` dropped Undo, `headless_api/io.rs` premature Undo on failure, and `MirrorXY` rollback fragility.

### Milestone p56-m3 — CLI Workholding & Placement Command Adoption ([`003-cli-workholding-and-placement-adoption.md`](003-cli-workholding-and-placement-adoption.md))
- Migrate all **`23` D4 + D5 CLI direct sites** (`17` D4 + `6` D5, burning `chip-cli` `42 -> 19`), zeroing **every** `commands/workholding*.rs` and **every** `commands/setup/*.rs` direct site plus `transform_model.rs --setup`, fixing `add-rotary` chuck sync, `RemoveFixture` / `RemovePlateHardware` WCS cleanup & carryover dirtying, pre-mutation plate slot validation, and `ClearPatterns` sheet-nest cleanup while keeping `cli_docs_parity` & `cli_skill_parity` green.

### Milestone p56-m4 — MCP Workholding & Placement Command Adoption ([`004-mcp-workholding-and-placement-adoption.md`](004-mcp-workholding-and-placement-adoption.md))
- Migrate all **`9` D4 + D5 MCP direct sites** (`3` D4 + `6` D5, burning `chip-mcp` `28 -> 19`), zeroing **both** `executor/setups_workholding.rs` and `executor/nesting_patterns.rs`, fixing MCP `plate_clamp` `bolt_diameter_mm`/`strap_height_mm` mix-up, `workholding_remove` dangling references & zero dirtying, `add(kind="model")` ID collisions, wizard auto-tool-picking & unique IDs, and `setup_set_part_pose` `mirror_x`/`mirror_y` AABB bug.

### Milestone p56-m5 — `pub(crate)` Encapsulation Lock, Ratchet Tightening, 4-Driver BDD Parity, & Convergence Gate ([`005-encapsulation-lock-bdd-parity-and-gate.md`](005-encapsulation-lock-bdd-parity-and-gate.md))
- Lock all **`34–35` migrated `pub` helpers** to `pub(crate)` (including **`ProjectDocument::mark_setup_and_carryover_dependents_dirty`**; `22 -> 56–57` total locked helpers), update `chip-demos` and `chip-project/tests/*`, add all `9` migrated MCP tools to GUI `mcp_bridge/dispatch.rs::is_session_command_tool` (`10 -> 19` tools), and tighten `command_encapsulation_guard.rs` with zero-slack ceilings plus bans on direct `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, and `.part_patterns.{push,remove}(`.
- Migrate all **`28` D4/D5 BDD `world_project_mut` sites** (`365 -> ~266–267` total direct sites, `~79.0%` routed), wire & untag all **`35` incoming `@ignore` scenarios** across all `3` new `.feature` files on all 4 drivers with deterministic negative-assertion verifiers (`crates/chip-bdd/src/p56_negative_tests.rs`), synchronize `specs/{01,03,05,06,08,09,10,12,13}`, refresh progression / Command Burndown / step graph, and pass the streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] `ProjectSession::execute_with_context(&mut self, cmd, ctx)` serves all `55` serde-serializable `ProjectCommand` variants (`31` existing + `15` D4 Workholding/Plate/Wizard + `9` D5 Placement/Pose/Arrange/Align/Pattern/Nest) with pre-mutation slot/bounds/ID validation, unified `RemoveFixture` & `RemovePlateHardware` dangling-reference / `WcsOriginMode::FixtureDatumPin` cleanup, `posed_aabb_for_doc_mirrored` parity, atomic `MirrorXY` pattern batches, zero-fit oversized sheet rejection, transitive carryover invalidation, and atomic Undo/Redo (`p56-m1`, `p56-m5`).
- [x] All `71` front-end D4 + D5 direct sites (`38` GUI, `24` CLI, `9` MCP) execute exclusively through `ProjectSession::execute_with_context`, zeroing GUI `setup_inspector/mod.rs`, `headless_api/{mod,workholding,fixture_plate}.rs`, `viewport_sync.rs`, `placement_modes.rs`, and `workholding_wizards/*.rs`, zeroing ALL CLI `workholding*.rs` & `commands/setup/*.rs`, and zeroing ALL MCP `setups_workholding.rs` & `nesting_patterns.rs`, while fixing every audited D4/D5 cross-surface defect (`p56-m2`, `p56-m3`, `p56-m4`).
- [x] All `35` migrated `pub` helpers (including `ProjectDocument::mark_setup_and_carryover_dependents_dirty` and `next_pattern_id`) are locked to `pub(crate)` (`57` locked helpers at `0` external references), GUI `mcp_bridge/dispatch.rs` routes all `19` migrated command tools cleanly (`4` remaining in fallback), `command_encapsulation_guard.rs` (`4/4` PASS) enforces tightened zero-slack ceilings (`chip-gui 28/46/11/3=88`, `chip-cli 0/0/1/17=18`, `chip-mcp 1/0/17/1=19`) plus bans on direct `.fixtures.*`/`.part_placements.*`/`.part_patterns.*`, and all `28` D4/D5 BDD `world_project_mut` sites are retired (`365 -> 266` direct sites / `1,081` cmd = `80.3%` command-routed) (`p56-m5`).
- [x] All `35` incoming Phase 56 `@ignore` scenarios across `workholding_fixture_command_parity.feature` (`11`), `fixture_plate_and_wizard_command_parity.feature` (`12`), and `part_placement_and_nesting_command_parity.feature` (`12`) are wired and untagged across all 4 drivers (`1,532` Active scenarios across `156` `.feature` files; `4,414/4,414` per seed = `13,242/13,242` over 3 seeds; `0` edits to all `153` pre-existing `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by deterministic negative-assertion verifiers in `crates/chip-bdd/src/p56_negative_tests.rs` and `18 / 18` `honesty_guards` at `0` allowlists (`p56-m5`).
- [x] Streamlined single-pass verification gate passes cleanly (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `command_encapsulation_guard`, deduplicated workspace tests, `chip-bdd` unit/meta/`honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger` [Core 18: `80.14%` L / `60.47%` B; All 20: `80.19%` L / `60.34%` B], parallel `bdd-report --driver all --seed-offset 1 --seeds 2`, progression & step-graph `--check`, Python unit tests), with `<= 2,500` LOC across every production `.rs` source file (after splitting `setup_inspector/tests.rs`), `0` new external crates, and synchronized `specs/{01,03,05,06,08,09,10,12,13}` (`p56-m5`).
