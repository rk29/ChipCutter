[Phase 56 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p56-m4 — MCP Workholding & Placement Command Adoption (`D4` + `D5`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p56-m2` and `p56-m3` after `p56-m1` lands; owns `crates/chip-mcp/` exclusively)*
**Branch / Worktree:** `phase-56-m4` / `../ChipCutter-wt-p56-m4`

---

## 1. Goal

Migrate all **`9` D4 + D5 direct mutation sites** in `crates/chip-mcp/` (`3` D4 + `6` D5, burning `chip-mcp` direct sites from **`28 -> 19`** while keeping `legacy_doc_mut == 1`) onto `ProjectSession::execute_with_context` — **completely zeroing** direct mutation sites in **both** `executor/setups_workholding.rs` (`1,582` LOC -> `< 1,100` LOC) and `executor/nesting_patterns.rs` (`387` LOC -> `< 300` LOC) — and closing **every audited D4 and D5 MCP safety, parameter-corruption, ID-collision, dangling-reference, mirrored-AABB, and Undo defect**.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-mcp/` ONLY):**
  - `crates/chip-mcp/src/executor/mod.rs` (`1,199` LOC):
    - Dispatch all **`9` newly migrated D4 & D5 MCP tools** (`"workholding_add"`, `"workholding_remove"`, `"workholding_wizard"`, `"setup_set_model_pose"`, `"setup_set_part_pose"`, `"setup_arrange_parts"`, `"setup_align_parts"`, `"pattern_manage"`, `"nest_sheet"`) directly against `&mut ProjectSession` with a `QueryContext` built from `assets.part_cads` / `assets.primary_cad()`, leaving only the remaining unmigrated D6–D8 tools under the single `session.legacy_doc_mut()` dispatch branch.
  - `crates/chip-mcp/src/executor/setups_workholding.rs` (`1,582` LOC -> `< 1,100` LOC; **`7 -> 0` direct sites!**):
    - **`tool_workholding_add`:** Accept `&mut ProjectSession` + `QueryContext`. Route all fixture kinds (vise, low-profile vise, V-block, parallels, 1-2-3 block, toe clamp, spoilboard, fixture plate, rotary chuck, custom model, plate dowel pin, plate clamp) through `AddFixture`, `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp`, `UpdatePlateClamp`, and `SetSetupAutoAvoidFixtures`:
      - **BUG FIX (`L1018`):** Pass `bolt_diameter_mm` into `FixturePlateClamp::default_at` and set `clamp.strap_height_mm` independently (fixing the silent M12-bolt-on-M6-plate corruption!).
      - **BUG FIX (`kind="model"`):** Rely on `AddFixture`'s unique ID allocation and transitive carryover dirtying instead of colliding `len + 1` IDs with zero dirtying.
      - **BUG FIX (plate slot validation):** Reject out-of-bounds or wrong-kind plate slots before mutation with zero Undo entry.
      - Support additive `"duplicate"` / `"reorder"` actions (or optional parameters) on existing workholding tools with zero new core MCP tools.
    - **`tool_workholding_remove`:** Accept `&mut ProjectSession`. Route fixture removal through `ProjectCommand::RemoveFixture` and plate hardware removal through `ProjectCommand::RemovePlateHardware`:
      - **BUG FIX:** Atomically prunes `op.avoid.fixture_ids`, `avoid_regions[*].fixture_ids` (marking linked ops + downstream Rest Machining dependents dirty), and `WcsOriginMode::FixtureDatumPin` WCS origins, marks setup + transitive carryover dependents dirty, and records Undo!
    - **`tool_workholding_wizard`:** Accept `&mut ProjectSession` + `QueryContext`. Route `"flip_jig"`, `"soft_jaws"`, and `"fixture_plate"` through `ApplyFlipJigWizard`, `ApplySoftJawWizard`, and `ApplyFixturePlateWizard`:
      - **BUG FIX:** Automatically allocates globally unique setup/sketch/fixture IDs across repeated invocations, auto-picks compatible cutters (`pick_pin_tool`/`pick_flat_endmill_id`), propagates transitive carryover dirtying, and records one atomic Undo!
    - **`tool_setup_set_model_pose`:** Accept `&mut ProjectSession`. Route through `ProjectCommand::SetSetupModelPose`, gaining atomic Undo and transitive carryover invalidation.
    - **`tool_setup_set_part_pose`:** Accept `&mut ProjectSession` + `QueryContext`. Route through `ProjectCommand::SetSetupPartPlacement`:
      - **BUG FIX:** Computes mirrored AABBs exclusively via **`posed_aabb_for_doc_mirrored`** (fixing silent wrong centers & Z-drops when `mirror_x` or `mirror_y` is enabled!), gaining atomic Undo and transitive carryover dirtying!
    - **`tool_setup_arrange_parts` & `tool_setup_align_parts`:** Accept `&mut ProjectSession` + `QueryContext`. Route through `ProjectCommand::ArrangeSetupParts` and `ProjectCommand::AlignSetupParts`, deleting duplicated option/validation math and gaining atomic Undo + carryover dirtying.
  - `crates/chip-mcp/src/executor/nesting_patterns.rs` (`387` LOC -> `< 300` LOC; **`2 -> 0` direct sites!**):
    - **`tool_pattern_manage`:** Accept `&mut ProjectSession` + `QueryContext`. Route `"add"` (including atomic 4-quadrant `"mirror_xy"` batch!) through `ProjectCommand::ApplyPartPattern`, and `"remove"` / `"clear"` through `ProjectCommand::RemovePartPattern { clear_sheet_nest: action == "clear" || clear_sheet_nest }` (fixing `setup.sheet_nest` parity!), gaining atomic Undo and transitive carryover dirtying.
    - **`tool_nest_sheet`:** Accept `&mut ProjectSession` + `QueryContext`. Route through `ProjectCommand::NestSetupSheet`, gaining pre-mutation validation, atomic Undo, and transitive carryover dirtying.
  - Remove all locked D4/D5 helper imports from `crates/chip-mcp/src/executor/`.
  - **MCP Tool Schema Parity (`crates/chip-mcp/src/catalog/`):**
    - Document additive optional parameters (`bolt_diameter_mm` vs `strap_height_mm` on `workholding_add`, `mirror_xy` / `clear_sheet_nest` on `pattern_manage`) while keeping exact MCP tool counts (`56` core / `65` GUI tools) and backward-compatible JSON response schemas.
  - **MCP Unit Tests (`setups_workholding.rs` & `nesting_patterns.rs` `#[cfg(test)]`):**
    - D4: `workholding_add(kind="plate_clamp")` verifying distinct `bolt_diameter_mm` vs `strap_height_mm`; `workholding_add(kind="model")` unique IDs after deletion + dirtying; `workholding_remove` pruning op/keep-out/WCS datum-pin refs + Rest & carryover dirtying + Undo; `workholding_remove` plate pin resetting `FixtureDatumPin` WCS origin; invalid plate slot zero-mutation/zero-Undo rejection; repeated `workholding_wizard` runs producing unique setup/sketch IDs & assigned tools.
    - D5: `setup_set_part_pose` with `mirror_x`/`mirror_y` matching `posed_aabb_for_doc_mirrored` + carryover dirtying; `setup_arrange_parts`/`setup_align_parts` validation & Undo; `pattern_manage` atomic `mirror_xy` + `clear` clearing `setup.sheet_nest` + single Undo; `nest_sheet` oversized-part zero-Undo rejection + success Undo.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-cli`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test mcp_cli_smoke
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
wc -l crates/chip-mcp/src/executor/{mod.rs,setups_workholding.rs,nesting_patterns.rs}
```
