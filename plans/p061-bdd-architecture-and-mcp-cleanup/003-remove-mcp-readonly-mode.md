[Phase 61 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Milestone p61-m3 — Complete MCP Read-Only Mode Removal

**Wave:** 3 *(Sequential cross-crate removal — lands cleanly before `p61-m4`'s broader `.feature` contract-cleanup commit so MCP read-only `.feature` edits stay isolated and reviewable)*
**Branch / Worktree:** `phase-61-m3` / `../ChipCutter-wt-p61-m3`

---

## 1. Bottom Line & Goal

Remove MCP read-only mode completely across `chip-mcp`, `chip-cli`, `chip-gui`, `chip-bdd`, docs, skills, specs, `README.md`, and strictly `4` `.feature` files while preserving:
1. Pure mutation classification (`tool_mutates_project(tool_name, args)`) in `crates/chip-gui/src/app/mcp_bridge/dispatch.rs` so read actions of mixed tools do not trigger spurious dirty-propagation or viewport re-sync;
2. Standard MCP protocol `ToolAnnotations::read_only_hint` metadata on read-only tools;
3. All unrelated read-only domain concepts (built-in machine/post/tool presets, read-only `ProjectQuery`, `wgpu` storage buffers); and
4. Every transport and sandbox security guard (loopback default, mandatory non-loopback Bearer token, `Host`/`Origin` DNS-rebinding validation, DoS/session caps, workspace path-traversal/zip-slip guards, and GUI embedded server stopped-by-default).

---

## 2. Scope & File Ownership

### 2.1 `crates/chip-mcp/`
- **`crates/chip-mcp/src/{lib.rs, server.rs, security.rs, backend.rs, headless.rs, catalog/mod.rs, executor/mod.rs, transport/http.rs}`:**
  - Delete `allow_write` configuration fields/parameters, `require_write_access(...)`, `SERVER_INSTRUCTIONS_READ_ONLY`, and `tool_requires_write` (retaining standard MCP protocol `ToolAnnotations::read_only_hint` on every read-only tool in `crates/chip-mcp/src/catalog/tools_schema.rs`).
  - Export a pure mutation-classification helper **`pub fn tool_mutates_project(tool_name: &str, args: &serde_json::Value) -> bool`** (distilled from `tool_requires_write` without any access-control semantics) so callers like `chip-gui`'s MCP bridge distinguish read-only actions of mixed tools (`project_models(action="list")`, `project_swap_machine(dry_run=true)`, `machines_manage(action="list"|"get")`, `posts_manage(action="list"|"get")`, `tools_manage(action="list"|"get")`, etc.) from mutating calls.
  - Keep **all** transport & sandbox security guards untouched and explicitly tested: loopback bind default (`127.0.0.1`), mandatory Bearer token for non-loopback binds, `Host` and `Origin` header validation, HTTP session limits & request body size caps, and workspace root path-traversal / zip-slip confinement.
- **`crates/chip-mcp/tests/` (`mcp_e2e.rs`, `mcp_suite.rs`, `mcp_bundle_sketch_parity.rs`, `mcp_part_placement.rs`, `mcp_measurement_queries.rs`):**
  - Remove read-only write-refusal test assertions; keep and verify all path-traversal, Bearer-token, `Host`/`Origin`, session-cap, and tool-execution tests.

### 2.2 `crates/chip-cli/`
- **`crates/chip-cli/src/commands/mcp.rs` & `crates/chip-cli/tests/mcp_cli_smoke.rs`:**
  - Remove `--allow-write` CLI flag and `allow_write` plumbing from `chipcutter mcp`.
  - Update smoke tests to verify `chipcutter mcp` runs with full read/write capability over `stdio` and Streamable HTTP while preserving `--bind`, `--token`, and `--workspace` security guards.

### 2.3 `crates/chip-gui/`
- **`crates/chip-gui/src/{prefs.rs, panels/settings.rs, app/modals.rs, app/mcp_bridge/{server.rs, dispatch.rs}}`:**
  - Remove `mcp_read_only` from `UserPreferences` (`prefs.rs`; ignore unknown legacy fields on existing `prefs.toml` so user configs upgrade cleanly).
  - Remove the `"Read-Only Mode"` checkbox and status text from `panels/settings.rs` and `app/modals.rs` while keeping `"Embedded MCP Server"` stopped-by-default (`Start` / `Stop`), bind-address, and Bearer-token controls intact.
  - Remove `McpBridgeState::read_only` from `app/mcp_bridge/server.rs` and remove the read-only gate block at `app/mcp_bridge/dispatch.rs:86-93`.
  - **Critical mutation-classification preservation (`app/mcp_bridge/dispatch.rs:193`):** Replace `tool_requires_write` with **`chip_mcp::tool_mutates_project(tool_name, args)`** when computing `might_mutate` -> `is_session_command_tool` so read-only invocations of mixed tools (`project_models(list)`, `project_swap_machine(dry_run=true)`, etc.) continue to skip spurious dirty-propagation and viewport re-sync. Add a focused unit test in `chip-gui` proving `project_models(action="list")` and `project_swap_machine(dry_run=true)` do not dirty the tab or push Undo snapshots.

### 2.4 `crates/chip-bdd/` & Exact `4` `.feature` Files
> [!NOTE]
> **Contract-Stability Authorization:** Editing strictly the `4` pre-existing `.feature` files below is explicitly user-authorized for MCP read-only mode removal under the contract-stability rule in [`behavior/RULES.md`](../../behavior/RULES.md). All unrelated scenarios (including built-in read-only machine/post presets, path-traversal escape rejection, and stdio inspection) are preserved.

| `.feature` File | Exact Lines | Required Update |
| :--- | :---: | :--- |
| [`behavior/automation/mcp_and_cli_automation.feature`](../../behavior/automation/mcp_and_cli_automation.feature) | `L7-11` | Remove `"Default read-only local automation server serves inspection requests and refuses project edits"` (live catalog inspection and mutating edits remain verified by the adjacent scenarios). |
| [`behavior/automation/mcp_full_surface_and_resources.feature`](../../behavior/automation/mcp_full_surface_and_resources.feature) | `L4, L189-211` | Remove `"Read-only automation server refuses mutating tool calls with write-enable guidance"` (`L189-195`). **Preserve** `"rejects path-traversal and out-of-workspace file requests"` (`L197-203`) and `"Standard-IO automation transport serves initialization and project inspection"` (`L205-211`), updating their prose to drop `"running in read-only mode"` while keeping path-traversal escape rejection and stdio transport inspection active. |
| [`behavior/automation/mcp_http_sessions_and_errors.feature`](../../behavior/automation/mcp_http_sessions_and_errors.feature) | `L55-66` | Remove `"running in read-only mode"` precondition and the `read-only-write-attempt` outline row while keeping all other HTTP session/security error rows (`Host`/`Origin`/token/session-expiry/DoS) intact. |
| [`behavior/gui/gui_mcp_bridge_workflows.feature`](../../behavior/gui/gui_mcp_bridge_workflows.feature) | `L4, L57-76` | Remove the `2` GUI read-only mode scenarios (`L57-76`); preserve live workspace inspection, authorized Undo edits, background generation/simulation, and multi-agent status scenarios. |

- Remove dead read-only step bindings, `BddDriver` methods (`mcp_probe_readonly_security_and_escapes` trimmed to path-traversal escape probe only; `gui_mcp_probe_read_only_guard` deleted), and read-only negative tests in `crates/chip-bdd/src/`.

### 2.5 Documentation, Skills, Specs, & `README.md`
- Regenerate `docs/cli-reference.md` and `docs/cli-reference.html` (removing `--allow-write`).
- Update `docs/mcp-and-agents.md`, `skills/chipcutter-cli/{SKILL.md, references/project-and-cad.md}`, `specs/{08-ui-viewport.md, 09-persistence-cli.md, 13-mcp-automation.md}`, and `README.md` to remove MCP read-only mode / `--allow-write` while keeping all security guidance (loopback-by-default, mandatory network Bearer tokens, workspace confinement, stopped-by-default GUI server, `read_only_hint` annotations).

---

## 3. Invariants

- **Zero remaining occurrences** of `allow_write`, `mcp_read_only`, `require_write_access`, `SERVER_INSTRUCTIONS_READ_ONLY`, `tool_requires_write`, or `"Read-Only Mode"` across `crates/`, `docs/mcp-and-agents.md`, `docs/cli-reference.*`, `skills/`, `specs/`, and `README.md` (excluding historical completed `plans/` archives).
- **100% preservation of unrelated read-only concepts:** built-in read-only machine/post/tool profile scenarios in `behavior/{gui/inspectors_and_modals.feature, post/*.feature}`, `ProjectQuery`, `ToolAnnotations::read_only_hint`, and `wgpu` storage buffers remain untouched and green.
- **100% preservation of security guards:** path-traversal escape rejection, stdio transport inspection, loopback default, mandatory non-loopback Bearer token, `Host`/`Origin` validation, and GUI server stopped-by-default all pass.
- **`cli_docs_parity` (`3/3`) and `cli_skill_parity` (`4/4`) pass.**

---

## 4. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-mcp -p chip-cli -p chip-gui -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
WGPU_BACKEND=vulkan CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored
# Confirm zero stale read-only mode identifiers in live code/docs:
(! git grep -n -E "allow_write|mcp_read_only|require_write_access|SERVER_INSTRUCTIONS_READ_ONLY|tool_requires_write" -- crates/ docs/mcp-and-agents.md docs/cli-reference.md skills/ specs/13-mcp-automation.md README.md)
```
