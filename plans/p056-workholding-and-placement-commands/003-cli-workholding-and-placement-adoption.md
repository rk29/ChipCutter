[Phase 56 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p56-m3 — CLI Workholding & Placement Command Adoption (`D4` + `D5`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p56-m2` and `p56-m4` after `p56-m1` lands; owns `crates/chip-cli/` and CLI docs/skill exclusively)*
**Branch / Worktree:** `phase-56-m3` / `../ChipCutter-wt-p56-m3`

---

## 1. Goal

Migrate all **`23` D4 + D5 direct mutation sites** in `crates/chip-cli/` (`17` D4 + `6` D5, burning `chip-cli` direct sites from **`42 -> 19` (`-54.8%`)** while keeping `legacy_doc_mut == 0`) onto `ProjectSession::execute_with_context` — **completely zeroing** direct mutation sites across **all 3 workholding files (`commands/workholding*.rs`)** and **all setup subcommand files (`commands/setup/*.rs`)**, plus `transform_model.rs --setup` — fixing CLI `add-rotary` chuck sync, `RemoveFixture` & `RemovePlateHardware` `FixtureDatumPin` WCS cleanup and transitive carryover dirtying, pre-mutation plate slot validation, and `ClearPatterns` sheet-nest parity while keeping `cli_docs_parity`, `cli_skill_parity`, and every CLI JSON/text output contract 100% backward compatible.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-cli/` + CLI Reference / Agent Skill ONLY):**
  - **Domain D4 — Workholding Fixtures, Plate Hardware, & Wizards (`17 -> 0` CLI direct sites across all 3 files):**
    - `crates/chip-cli/src/commands/workholding.rs` (`1,641` LOC, `10 -> 0` direct sites):
      - Route `add` (vise/toe-clamp/spoilboard/model), `add-rotary` (**fixing missing `setup.rotary.{chuck_diameter, chuck_length}` sync!**), `remove` (**gaining `FixtureDatumPin` WCS reset, cross-setup shared keep-out dirtying, and transitive carryover dirtying!**), `auto-avoid`, and all three wizard subcommands (`flip-jig`, `soft-jaws`, `fixture-plate`) through `ProjectSession::new(proj)` + `session.execute_with_context(..., &query_ctx)` (building `QueryContext` from the loaded `primary_cad` / `part_cads`).
    - `crates/chip-cli/src/commands/workholding_fixtures.rs` (`475` LOC, `3 -> 0` direct sites):
      - Route `add-vise`, `add-vblock`, `add-parallels`, and `add-123-block` through `ProjectCommand::AddFixture`, retiring direct `add_*_fixture_in_setup` calls.
    - `crates/chip-cli/src/commands/workholding_plate.rs` (`1,043` LOC, `4 -> 0` direct sites):
      - Route `add-plate` (`AddFixture`), `add-pin` (`AddPlateDowelPin`), `edit-pin` (`UpdatePlateDowelPin`), `add-clamp` (`AddPlateClamp`), `edit-clamp` (`UpdatePlateClamp`), and `rm-hardware` (`RemovePlateHardware`) through `ProjectSession::execute`, replacing mutate-then-rollback slot checks with pre-mutation validation and gaining automatic `FixtureDatumPin` WCS cleanup + carryover dirtying.
  - **Domain D5 — Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`6 -> 0` CLI direct sites across ALL `commands/setup/*.rs`!):**
    - `crates/chip-cli/src/commands/setup/pose_rotary.rs` (`788` LOC, `4 -> 0` direct sites):
      - Route `setup set-model-pose` -> `SetSetupModelPose`, `setup set-part-pose` -> `SetSetupPartPlacement` (with `QueryContext` & `posed_aabb_for_doc_mirrored`), `setup arrange` -> `ArrangeSetupParts`, and `setup align` -> `AlignSetupParts`, deleting duplicated option/AABB boilerplate.
    - `crates/chip-cli/src/commands/setup/nesting_patterns.rs` (`312` LOC, `2 -> 0` direct sites):
      - Route `setup pattern add` (supporting single patterns and atomic 4-quadrant `mirror-xy`!) -> `ApplyPartPattern`, `setup pattern rm` / `clear` -> `RemovePartPattern { clear_sheet_nest: true when clearing all }` (fixing `sheet_nest` parity!), and `setup nest` -> `NestSetupSheet`.
    - `crates/chip-cli/src/commands/transform_model.rs` (`337` LOC):
      - Route `transform-model --setup <id>` branch through `ProjectCommand::SetSetupModelPose` (leaving project-global D8 transform untouched for a later phase).
    - Remove all locked D4/D5 helper imports (`add_*_fixture_in_setup`, `*_plate_*`, `apply_*_plan`, `apply_setup_model_transform`, `apply_setup_part_placement`, `arrange_setup_parts`, `align_setup_parts`, `apply_part_pattern`, `remove_part_pattern`, `nest_setup_sheet`) from `crates/chip-cli/`.
  - **CLI Tests & Docs Parity:**
    - Extend `crates/chip-cli/src/commands/setup/tests.rs` and `crates/chip-cli/tests/m102_cli_authoring.rs` with tests covering:
      - D4: `workholding add-rotary` syncing `setup.rotary` chuck dims; `workholding remove` pruning op & keep-out refs + resetting `FixtureDatumPin` WCS origin + flagging carryover setups dirty; `workholding rm-hardware` resetting `FixtureDatumPin` WCS origin; invalid plate slot rejection leaving `.chip.toml` unchanged; repeated wizard runs assigning unique setup/sketch IDs & tools.
      - D5: `setup set-part-pose --mirror-x/--mirror-y` mirrored AABB parity & carryover dirtying; `setup arrange` / `align` negative-spacing rejection; `setup pattern` atomic `mirror-xy` & `clear` clearing `sheet_nest`; `setup nest` oversized-part rejection leaving `.chip.toml` unchanged.
    - Verify `cli_docs_parity` and `cli_skill_parity` (regenerate CLI Reference / `skills/chipcutter-cli/` only if any help text changes).

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-mcp`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test m102_cli_authoring --test cli_docs_parity --test cli_skill_parity -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-cli --all-targets -- -D warnings
wc -l crates/chip-cli/src/commands/{workholding.rs,workholding_fixtures.rs,workholding_plate.rs,transform_model.rs} \
  crates/chip-cli/src/commands/setup/{pose_rotary.rs,nesting_patterns.rs,tests.rs}
```
