[Phase 55 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p55-m4 — MCP Core CAM Command Adoption (`D1` + `D3` + `D2`)

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p55-m2` and `p55-m3` after `p55-m1` lands; owns `crates/chip-mcp/` exclusively)*
**Branch / Worktree:** `phase-55-m4` / `../ChipCutter-wt-p55-m4`

---

## 1. Goal

Migrate all **`10` Core CAM direct mutation sites** in `crates/chip-mcp/`—**`4` Setup Configuration (`D1`)**, **`1` Keep-Out Regions (`D3`)**, and **`5` Operation Configuration, Selections, & Advisor Fixes (`D2`)**—onto `ProjectSession::execute(ProjectCommand)`, dropping **`chip-mcp` `legacy_doc_mut` from `3 -> 1`**, proactively extracting both `crates/chip-mcp/src/executor/keepout_setup_config.rs` (from `setups_workholding.rs`, `2,081` LOC -> `< 1,650` LOC) and `crates/chip-mcp/src/executor/op_config_advisor.rs` (from `ops_pipeline.rs`, `2,152` LOC -> `< 1,700` LOC) so every executor file stays well below the `2,500`-LOC ceiling, and closing **every audited D1, D3, and D2 MCP safety and parity bug**.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-mcp/` ONLY):**
  - `crates/chip-mcp/src/executor/mod.rs`:
    - Dispatch `"setup_set_stock"`, `"setup_set_wcs"`, `"setup_set_rotary"`, `"keepout_manage"`, `"op_edit"`, `"op_select"`, and `"advisor_fix"` directly against `&mut ProjectSession` alongside `"setup_manage"`, `"op_add"`, and `"op_manage"`, leaving only unmigrated D4–D8 tools under the single fallback `session.legacy_doc_mut()` block (`chip-mcp` `legacy_doc_mut`: `3 -> 1`!).
  - `crates/chip-mcp/src/executor/keepout_setup_config.rs` *(NEW, extracted from `setups_workholding.rs`)* & `crates/chip-mcp/src/executor/setups_workholding.rs` (`2,081` LOC -> `< 1,650` LOC):
    - **`tool_setup_manage` (`setups_workholding.rs:290-319`):** Replace the `session.legacy_doc_mut()` branch for `"set_post"`, `"set_target_bodies"`, and `"set_carryover"` with `SetSetupPostProfile`, `SetSetupTargetBodies`, and `SetSetupCarryover` (rejecting blank post IDs and self/cyclic carryover, recording Undo, and propagating downstream carryover invalidation).
    - **`tool_setup_set_stock` (`keepout_setup_config.rs`):** Accept `&mut ProjectSession`, support all 4 stock modes including **`relative_cylinder` / `relative-cylinder`**, **preserve untouched `RelativeBox` offsets** when editing an existing `RelativeBox` setup, preserve existing `StockTransform` components on partial updates, and execute `ConfigureSetupStock` (validating `StockTransform`, propagating downstream carryover invalidation, and recording Undo).
    - **`tool_setup_set_wcs` (`keepout_setup_config.rs`):** Accept `&mut ProjectSession`, build deltas cleanly from `session.doc().setups[idx]`, execute `ConfigureSetupWcs` (fixing downstream carryover invalidation and centralizing `FixtureDatumPin` validation), and preserve the exact JSON response schema.
    - **`tool_setup_set_rotary` (`keepout_setup_config.rs`):** Accept `&mut ProjectSession`, support optional `mode` (`"disabled"` / `"indexed"` / `"simultaneous"` alongside backward-compatible `enabled: bool`) enabling **`Simultaneous4Axis`**, reject non-positive chuck/clearance dimensions instead of silently clamping, and execute `ConfigureSetupRotary`.
    - **`tool_keepout_manage` (`keepout_setup_config.rs`):** Accept `&mut ProjectSession` and route all actions (`"add"`, `"edit"`, `"remove"`, `"link"`, `"unlink"`, `"apply_to_setup"`, plus optional `"promote_local"`, `"detach_to_local"`, `"reorder"` — zero new core MCP tools!) through the `8` D3 keep-out commands, enforcing unique IDs, rejecting negative clearances, supporting `fixture_ids`/`axial_clearance_mm`/`suppressed`, scoping `remove` invalidation strictly to affected + downstream Rest ops (fixing MCP over-dirtying!), and retiring throwaway `UndoHistory::default()`.
  - `crates/chip-mcp/src/executor/op_config_advisor.rs` *(NEW, extracted from `ops_pipeline.rs`)* & `crates/chip-mcp/src/executor/ops_pipeline.rs` (`2,152` LOC -> `< 1,700` LOC):
    - **`tool_op_add` (`op_config_advisor.rs`):**
      - Eliminate `session.legacy_doc_mut()` completely (`ops_pipeline.rs:340`)!
      - Resolve optional `tool` from `session.doc().tools` or global catalog, pass `explicit_id` and `tool_id` directly to `ProjectCommand::AddOperation` (fixing MCP's missing duplicate-ID check AND enforcing `is_compatible_with_tool` + workpiece material preset matching!).
      - If additional parameter overrides (`stepdown`, `stepover`, `heights`, `tabs_*`, `rest_mode`, `feed_opt`, `rpm`/`feed`/`plunge_feed`, `params_patch`) are supplied, build a draft from the newly added op and commit via `ProjectCommand::UpdateOperationConfig` (rolling back cleanly via `session.undo()` on validation error so failed `op_add` leaves zero partial state!).
    - **`tool_op_edit` (`op_config_advisor.rs`):**
      - Accept `&mut ProjectSession` (gaining atomic Undo!).
      - If `tool` is supplied, execute `ProjectCommand::AssignOperationTool` (fixing MCP `apply_op_edits` skipping `is_compatible_with_tool` and workpiece material preset selection!).
      - Apply remaining parameter edits onto a cloned operation draft (also validating manual holding tabs via `SetOperationHoldingTabs` when `manual_tabs` is provided, and rejecting blank `name` / non-finite feed overrides), commit via `ProjectCommand::UpdateOperationConfig`, and return the exact `invalidated_op_ids` reported by `CommandOutcome` (eliminating the manual `probe_setup` clone and `mark_ops_dirty_with_rest` calls!).
      - Support optional `materialize_derived_preset: bool` action/flag (or dedicated action on `op_manage` without adding new core MCP tools!) backed by `ProjectCommand::MaterializeOperationDerivedPreset`.
    - **`tool_op_select` (`op_config_advisor.rs`):**
      - Accept `&mut ProjectSession`, build `GeometrySelectionItem` list from `faces`/`holes`/`edges`/`sketches`/`part_outer_silhouettes`, and execute `ProjectCommand::SetOperationSelections` (`mode: Clear | Add | Replace`), eliminating direct `op.selections` mutations & `mark_ops_dirty_with_rest` while gaining atomic Undo!
    - **`tool_advisor_fix` (`op_config_advisor.rs`):**
      - Accept `&mut ProjectSession` and execute each eligible finding's fix via `ProjectCommand::ApplyMachinabilityFix { setup_idx, op_idx, fix }`—**explicitly skipping `o_rep.suppressed` operations** (fixing MCP's audited suppressed-op mutation bug!), gaining atomic Undo, and propagating Rest Machining invalidation cleanly.
    - Remove all `mark_ops_dirty_with_rest` imports from `ops_pipeline.rs` and `op_config_advisor.rs`, and all locked keep-out helper & `UndoHistory` imports from `setups_workholding.rs` and `keepout_setup_config.rs`.
  - **MCP Tool Schema Parity (`crates/chip-mcp/src/catalog/`):**
    - Document additive optional parameters (`relative_cylinder` on `setup_set_stock`, `mode` on `setup_set_rotary`, `fixture_ids`/`axial_clearance_mm`/`suppressed`/`promote_local`/`detach_to_local` on `keepout_manage`, `manual_tabs` / `materialize_derived_preset` on `op_edit` / `op_manage`) while preserving exact tool counts (`56` core / `65` GUI tools) and backward compatibility.
  - **MCP Unit Tests (`keepout_setup_config.rs` & `op_config_advisor.rs` `#[cfg(test)]`):**
    - D1/D3: `setup_set_stock` (`relative_cylinder`, preserving untouched `relative_box` offsets, `stock_transform`, carryover dirtying), `setup_set_wcs` (carryover dirtying + missing fixture pin rejection), `setup_set_rotary` (`simultaneous` mode + carryover dirtying), `setup_manage` (`set_post` blank rejection & Clean preservation, `set_target_bodies` carryover dirtying, `set_carryover` cycle rejection + Undo), `keepout_manage` (duplicate-ID & negative-clearance rejection, `fixture_ids`/`axial_clearance_mm`/`suppressed`, scoped Rest invalidation on `edit`/`remove` leaving unrelated setups `Clean`, `promote_local`/`detach_to_local`, Undo).
    - D2: `op_add` duplicate-ID & incompatible-tool rejection + clean rollback on invalid param; `op_edit` compatible tool + material preset matching, incompatible-tool rejection, blank-name / non-finite feedrate rejection, Rest invalidation preserving unrelated `Dirty` ops, manual tabs, derived preset materialization; `op_select` Rest invalidation + Undo; `advisor_fix` skipping suppressed ops while fixing active ops + Rest invalidation + Undo.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-cli`, or `chip-bdd`.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test mcp_cli_smoke
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
wc -l crates/chip-mcp/src/executor/{mod.rs,setups_workholding.rs,keepout_setup_config.rs,ops_pipeline.rs,op_config_advisor.rs}
```
