# Milestone p38-m3 Implementation Plan — MCP Session Tracking & Status Bar Connected-Agent Indicator

## Goal

Add bounded, lock-isolated live MCP client session tracking to `chip-mcp` and surface connected automation agents clearly in `chip-gui`'s persistent `24 px` bottom status bar (and mirrored in `Application Settings -> MCP Server`)—distinctly separating **stopped**, **listening (0 agents)**, and **agent-connected** states with strictly sanitized client details on hover, bounded idle-TTL expiry repaint scheduling, full stateless-client compatibility, and zero possibility of bearer-token leakage or UI-thread lock contention.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-38-m3` / `../ChipCutter-wt-p38-m3`
- **Crates & Files:**
  - `chip-mcp`:
    - `crates/chip-mcp/src/protocol.rs` — ensure `InitializeParams.client_info` (`ClientInfo { name, version }`) parses cleanly across optional/missing fields and expose a deterministic printable-ASCII sanitizer (`sanitize_client_label`)
    - `crates/chip-mcp/src/server.rs` — expose lightweight hook/metadata needed to identify active tool names without holding `McpServer<B>` locks during UI polling
    - `crates/chip-mcp/src/transport/http.rs` & `crates/chip-mcp/src/lib.rs` — implement bounded, lock-isolated `McpSessionRegistry` (`Arc<Mutex<McpSessionRegistry>>`, strictly separate from `Arc<Mutex<McpServer<B>>>`):
      - Mint per-client `Mcp-Session-Id` header on `initialize` (using CSPRNG / non-predictable hex IDs with zero new dependencies)
      - Capture & strictly sanitize `client_info.name` and `client_info.version` (printable ASCII `0x20..=0x7E` only, strip control/bidi/forbidden UI glyphs, cap 64 chars stored, fallback `"MCP Agent"`)
      - Track `session_id`, `client_name`, `client_version`, `connected_at`, `last_activity_at`, `request_count`, `tool_call_count`, and active `in_flight_tool: Option<String>`
      - Honor `DELETE /mcp` teardown by `Mcp-Session-Id`
      - Expire idle sessions after configurable `session_idle_ttl: Duration` (default `120 s`, overridable on `HttpServerConfig` for deterministic tests)
      - Cap registry at `MAX_TRACKED_SESSIONS = 32` (evicting expired entries first, then oldest `last_activity_at`)
      - Preserve full backward compatibility with stateless `POST /mcp` clients (requests without `Mcp-Session-Id` continue to succeed and may update an ephemeral/anonymous activity counter without rejecting requests)
      - Add `on_session_change: Option<Arc<dyn Fn() + Send + Sync>>` callback invoked whenever sessions connect, change active tool, disconnect, or expire
      - Add non-blocking `HttpServerHandle::session_snapshot(&self) -> McpSessionsSnapshot` containing **zero** bearer-token fields
  - `chip-gui`:
    - `crates/chip-gui/src/app/mcp_bridge/mod.rs` & `crates/chip-gui/src/app/mcp_bridge/server.rs` — wire `on_session_change` to `egui_ctx.request_repaint()`, populate live `McpSessionsSnapshot` inside `GuiMcpTelemetry` via `HttpServerHandle::session_snapshot()`, and expose headless test helper(s) for configurable idle TTL without touching disk preferences
    - `crates/chip-gui/src/app/status_bar.rs` — preserve exact `STATUS_BAR_HEIGHT = 24.0` and exact zero-agent labels (`"MCP: Off"`, `"MCP: 127.0.0.1:{port}"`, `"MCP: {host}:{port} [Auth]"`, `"MCP: Error"`) when `active_session_count == 0` (preserving existing `workspace_polish.rs` & `chip-bdd` assertions); add distinct connected-agent visual state (`BadgeTone::Info` or `BadgeTone::Accent`, compact truncated ASCII pill label `MCP: <Agent> ({port})` / `MCP: {N} Agents ({port})` + `[Auth]` when network-bound), rich sanitized hover tooltip (agent name/version, connected age, request/tool counts, active in-flight tool, endpoint URL, click-to-stop hint — **never displaying the bearer token**), and bounded `ctx.request_repaint_after(...)` scheduled to the next idle-TTL expiry whenever `>= 1` agent is connected
    - `crates/chip-gui/src/panels/settings.rs` — mirror connected-agent count and sanitized session summary cleanly inside `show_mcp_server_section` without exposing the bearer token in live session lines and preserving `<= 1.0 px` 30-frame Dark/Light stability
    - `crates/chip-gui/tests/workspace_polish.rs` & `crates/chip-gui/tests/gui_mcp_e2e.rs` — add end-to-end HTTP session lifecycle tests (`initialize` → `tools/call` → `DELETE /mcp`, idle TTL expiry revert, sanitization of hostile/non-ASCII `client_info`, concurrent in-flight tool call proving zero UI deadlock, bearer-token non-leakage assertion, and 30-frame Dark/Light status bar stability across connected/listening transitions)
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess` and `GUI` bindings (`Not Applicable` on `CLI`) for all 4 connected-agent status indicator scenarios
    - `behavior/gui/mcp_agent_status_indicator.feature` — remove `@ignore` from all 4 scenarios once passing
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Deadlock Immunity:** `McpSessionRegistry` uses an isolated `Arc<Mutex<...>>` held only for microsecond-scale map updates and NEVER held across `McpServer::handle_request` or UI-channel round-trips.
  - **Zero Bearer-Token Leakage:** `McpSessionsSnapshot`, `StatusBarSnapshot`, status bar labels, hover tooltips, and connected-agent rows never store or format `mcp_auth_token`.
  - **Zero Regression on Existing Status Bar & MCP Tests:** All zero-agent labels (`"MCP: Off"`, `"MCP: 127.0.0.1:{port}"`, `"MCP: {host}:{port} [Auth]"`, `"MCP: Error"`) remain unchanged; stateless HTTP clients continue to pass `mcp_e2e` and `gui_mcp_e2e`.
  - `ui_hygiene_guards` strictly green and `<= 1.0 px` 30-frame Dark/Light layout stability.
  - Zero edits to pre-existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Lock-Isolated `McpSessionRegistry` & HTTP Session Lifecycle (`chip-mcp`)
- Define `McpSessionInfo`, `McpSessionsSnapshot`, and `McpSessionRegistry` in `crates/chip-mcp/src/transport/http.rs` (re-exported in `crates/chip-mcp/src/lib.rs`):
  - `pub const MAX_TRACKED_SESSIONS: usize = 32;`
  - `pub const DEFAULT_SESSION_IDLE_TTL_SECS: u64 = 120;`
  - `sanitize_client_label(raw: &str) -> String`: filters to printable ASCII (`0x20..=0x7E`), collapses control/whitespace runs to single ASCII spaces, trims, caps at 64 chars, and falls back to `"MCP Agent"` when empty.
- Update the Streamable HTTP handler in `transport/http.rs`:
  - On `POST /mcp` with JSON-RPC `initialize`: parse `InitializeParams.client_info`, mint a fresh session ID, register the session in `McpSessionRegistry` (pruning expired entries and enforcing `MAX_TRACKED_SESSIONS = 32`), attach `Mcp-Session-Id: <id>` to the HTTP response header, and fire `on_session_change`.
  - On subsequent `POST /mcp` requests carrying `Mcp-Session-Id`: touch `last_activity_at`, increment `request_count`, and for `tools/call` set `in_flight_tool = Some(tool_name)` (releasing the registry mutex immediately before invoking `McpServer::handle_request` and clearing `in_flight_tool` via an RAII guard on completion so panics/errors never leave stale in-flight state).
  - On `DELETE /mcp` with `Mcp-Session-Id`: remove the session from `McpSessionRegistry`, return `200 OK` / `204 No Content`, and fire `on_session_change`.
  - On `POST /mcp` without `Mcp-Session-Id`: preserve full stateless compatibility (never reject valid stateless requests).
- Expose `HttpServerHandle::session_snapshot(&self) -> McpSessionsSnapshot` which locks only `McpSessionRegistry`, prunes expired entries against `Instant::now()`, and returns an owned, token-free snapshot (`active_count`, `sessions: Vec<McpSessionInfo>`, `next_expiry_in: Option<Duration>`).

### 2. Status Bar Connected-Agent Indicator & Settings Mirror (`chip-gui`)
- Extend `GuiMcpTelemetry` (`app/mcp_bridge/mod.rs`) with `sessions: McpSessionsSnapshot` populated non-blockingly from `HttpServerHandle::session_snapshot()`.
- Extend `StatusBarMcpPillState` (`app/status_bar.rs`):
  - Keep `Off`, `RunningLoopback { port, endpoint_url }`, `RunningNetwork { host, port, endpoint_url }`, and `Error(String)` unchanged when `sessions.active_count == 0`.
  - Add connected-agent state carrying `active_agent_count`, `primary_agent_label` (sanitized & truncated cleanly via `truncate_ellipsis`), `in_flight_tool`, `is_network_auth`, and `endpoint_url`:
    - Visual pill tone: `BadgeTone::Info` (or `BadgeTone::Accent`) clearly distinct from listening (`BadgeTone::Success`) and stopped (`BadgeTone::Neutral`).
    - Compact ASCII pill text:
      - 1 agent loopback: `"MCP: <Agent> ({port})"`
      - N agents loopback: `"MCP: {N} Agents ({port})"`
      - Network with auth: append `" [Auth]"` (never including the bearer token).
    - Rich hover tooltip listing sanitized agent name(s) + version(s), connected duration, request/tool counts, active in-flight tool (if any), endpoint URL, auth status (`"Bearer auth active"` — never the token value), and `"Click to stop embedded MCP server"`.
  - When `sessions.active_count > 0`, call `ctx.request_repaint_after(next_expiry.clamp(Duration::from_millis(250), Duration::from_secs(5)))` so an abandoned idle session transitions back to listening automatically even if the user is not moving the mouse.
- Update `panels/settings.rs` (`show_mcp_server_section`) to show a compact `"Connected Agents"` readout mirroring `telemetry.sessions` cleanly inside the existing two-column layout.

---

## BDD Scenarios Planned

- **Untags all 4 `@ignore` scenarios in `behavior/gui/mcp_agent_status_indicator.feature`** (`InProcess`, `GUI`; `Not Applicable` on `CLI`):
  1. `Starting the local automation server shows a listening status bar indicator with zero connected agents until an agent connects`
  2. `Connecting an automation agent updates the bottom status bar to indicate an active agent with sanitized client details`
  3. `Disconnecting an automation agent or letting an idle session expire reverts the bottom status bar to listening while keeping the server running`
  4. `Network-bound automation server with an active connected agent never exposes the access token in the status bar indicator or hover details`
- After `p38-m3`, all **8/8 incoming Phase 38 scenarios** across both new `.feature` files are Active (`0` `@ignore` remaining).

---

## Verification Plan

1. **MCP Session Registry & HTTP E2E Tests:**
   - `cargo test --locked -p chip-mcp`
   - `cargo test --locked -p chip-mcp --test mcp_e2e`
2. **GUI Integration, Stability, & Hygiene Tests:**
   - `cargo test --locked -p chip-gui --test gui_mcp_e2e`
   - `cargo test --locked -p chip-gui --test workspace_polish`
   - `cargo test --locked -p chip-gui --test ui_hygiene_guards`
3. **3-Driver BDD Verification:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd mcp_agent_status_indicator`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd mcp_agent_status_indicator`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd workspace_polish_and_status_bar`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd workspace_polish_and_status_bar`
4. **Lint & Platform Feature Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
