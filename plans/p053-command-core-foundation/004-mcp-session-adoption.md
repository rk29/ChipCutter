[Phase 53 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p53-m4 — MCP `ProjectSession` Adoption

**Wave:** 2 *(Parallel Worktree — runs concurrently with `p53-m2` and `p53-m3` after `p53-m1` lands; owns `crates/chip-mcp/` exclusively)*
**Branch / Worktree:** `phase-53-m4` / `../ChipCutter-wt-p53-m4`

---

## 1. Goal

Adopt `ProjectSession` inside `chip-mcp` (`McpSessionState` and `McpSessionExecutor`) and route all **10 Setup & Operation Lifecycle** actions across `setup_manage`, `op_add`, and `op_manage` through `ProjectSession::execute(ProjectCommand)`—automatically closing MCP's `setup_manage("remove")` carryover leak and `setup_manage("rename")` blank-name validation gap while keeping `McpSessionExecutor::execute_tool(&mut ProjectDocument, ...)` source-compatible during Wave 2 so `p53-m2` (`chip-gui`) compiles in parallel with zero merge conflicts.

---

## 2. Scope & Ownership

- **Crate & Files Owned (`crates/chip-mcp/` ONLY):**
  - `crates/chip-mcp/src/executor/mod.rs` (`862` LOC) & `crates/chip-mcp/src/headless.rs` (`111` LOC):
    - Replace `pub project: ProjectDocument` on `McpSessionState` with `pub session: ProjectSession` (adding read-only `pub fn project(&self) -> &ProjectDocument { self.session.doc() }` and `open_project_path` calling `self.session.replace_document(loaded.proj)`).
    - Introduce `McpSessionExecutor::execute_tool_in_session(session: &mut ProjectSession, assets: &mut LoadedCadAssets, cache: &mut ToolpathCache, ctx: &mut McpSessionContext, temp_guard: &mut Option<TempExtractGuard>, name: &str, args: Value) -> Result<CallToolResult, McpError>`.
    - Update `HeadlessMcpBackend::call_tool` (`headless.rs:76`) to call `execute_tool_in_session(&mut self.state.session, ...)` and `read_resource` (`headless.rs:97`) to pass `self.state.project()`.
    - **Wave 2 Compatibility Shim:** Retain `McpSessionExecutor::execute_tool(project: &mut ProjectDocument, ...)` as a thin transitional adapter (`let mut session = ProjectSession::new(std::mem::replace(project, ProjectDocument::new(""))); let res = Self::execute_tool_in_session(&mut session, ...); *project = session.into_document(); res`) so `chip-gui/src/app/mcp_bridge/{dispatch.rs,jobs.rs}` compiles unmodified throughout Wave 2 (`p53-m5` switches the GUI bridge directly onto `execute_tool_in_session` and retires the shim).
    - Route unmigrated MCP tools cleanly through `session.legacy_doc_mut()` inside `execute_tool_in_session`, while dispatching `setup_manage`, `op_add`, and `op_manage` directly against `&mut ProjectSession`.
  - `crates/chip-mcp/src/executor/setups_workholding.rs` (`2,035` LOC — keep `< 2,050` LOC):
    - Refactor `tool_setup_manage(session: &mut ProjectSession, args: &Value)` so all 5 Setup Lifecycle actions execute through `session.execute(ProjectCommand::...)`:
      - `"add"` -> `ProjectCommand::AddSetup { name, work_offset }` (preserving existing JSON keys `index`, `id`, `name`, `wcs_slot`).
      - `"duplicate"` -> `ProjectCommand::DuplicateSetup { setup_idx: src, name: arg_str(args, "name").map(ToOwned::to_owned) }` (now allocating an unused WCS slot identically to GUI & CLI!).
      - `"remove"` -> `ProjectCommand::RemoveSetup { setup_idx: idx }` (automatically fixing the carryover reference leak and dirtying affected downstream ops, while preserving `removed_setup_id` and `remaining_setups` JSON keys!).
      - `"reorder"` -> `ProjectCommand::ReorderSetup { from_idx: from, to_slot }` (validating `to_index` bounds cleanly before converting to insertion slot).
      - `"rename"` -> `ProjectCommand::RenameSetup { setup_idx: idx, name }` (automatically enforcing non-blank setup name validation!).
    - Leave `"set_post"`, `"set_target_bodies"`, and `"set_carryover"` on `session.legacy_doc_mut()` (unmigrated setup-property domains for future phases).
    - Remove imports of `add_setup_in_project`, `duplicate_setup_in_project`, and `move_setup_to_slot_in_project` from `setups_workholding.rs`.
  - `crates/chip-mcp/src/executor/ops_pipeline.rs` (`1,480` LOC):
    - Refactor `tool_op_add(session: &mut ProjectSession, ctx: &McpSessionContext, args: &Value)` to execute `ProjectCommand::AddOperation { setup_idx, kind, adaptive_2d, name: arg_str(args, "name").map(ToOwned::to_owned), tool_library: Some(catalog.library) }`, then apply any optional `id` / parameter edits cleanly (without changing MCP response JSON schema).
    - Refactor `tool_op_manage(session: &mut ProjectSession, args: &Value)` so all 4 management actions execute through `session.execute(ProjectCommand::...)`:
      - `"suppress"` / `"unsuppress"` -> `ProjectCommand::SetOperationSuppressed { setup_idx: si, op_idx: oi, suppressed }`
      - `"duplicate"` -> `ProjectCommand::DuplicateOperation { setup_idx: si, op_idx: oi, name: arg_str(args, "name").map(ToOwned::to_owned) }`
      - `"remove"` -> `ProjectCommand::RemoveOperation { setup_idx: si, op_idx: oi }`
      - `"reorder"` -> `ProjectCommand::ReorderOperation { setup_idx: si, from_idx: oi, to_slot }`
    - Remove imports of `create_adaptive_2d_operation_in_setup`, `create_default_operation_in_setup`, `delete_operation_in_setup`, `duplicate_operation_in_setup`, and `move_operation_to_slot` from `ops_pipeline.rs`.
    - Update internal unit tests in `ops_pipeline.rs` (`L1336–L1478`) to use `state.session` and add dedicated MCP unit tests verifying:
      - `setup_manage("remove")` clears downstream `carryover_from_setup_id` and marks downstream ops `Dirty`.
      - `setup_manage("rename")` rejects blank/whitespace names with an explicit error and leaves the setup unchanged.
      - `setup_manage("duplicate")` allocates a distinct unused `wcs_slot`.
      - `op_manage("suppress" | "reorder" | "duplicate" | "remove")` marks downstream `FromPrecedingOperations` rest ops `Dirty`.

- **Disjointness Guarantee:** Zero edits to `chip-project`, `chip-gui`, `chip-cli`, or `chip-bdd`; existing `core_tool_definitions()` count (`53` core / `62` GUI) stays unchanged.
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test mcp_cli_smoke
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-mcp --all-targets -- -D warnings
wc -l crates/chip-mcp/src/headless.rs crates/chip-mcp/src/executor/{mod.rs,setups_workholding.rs,ops_pipeline.rs}
```
