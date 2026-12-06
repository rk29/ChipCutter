# Milestone 139 Implementation Plan — Embedded Opt-In Desktop GUI MCP Server & Live Viewport Collaboration

## Goal

Deliver Backlog item **9.4**: embed `chip-mcp`'s Streamable HTTP MCP server directly inside **`chip-gui`** (**disabled by default** for security, localhost-only `127.0.0.1` default on configurable port **`7843`**, with an explicit **Listen Scope / Bind Address** option allowing `Network (0.0.0.0)` / custom bind IP strictly gated on a mandatory non-empty bearer token) with safe UI-thread marshaling, atomic Undo/Redo snapshots, non-blocking background generation/simulation, live GUI-specific inspection/camera/visibility/focus/viewport-PNG-capture tools, a clean plain-ASCII **`MCP Server`** section in **Application Settings** (`prefs.toml`), and `--mcp-host` / `--mcp-port` / `--mcp-token` launch flags.

---

## Scope & Ownership

- **Crates & Files (`chip-gui` + small `chip-mcp` hook if needed):**
  - `crates/chip-gui/Cargo.toml`: add `chip-mcp.workspace = true` (propagating `gpu-compute` cleanly to `chip-mcp/gpu-compute`)
  - `crates/chip-gui/src/prefs.rs`: add backward-compatible `#[serde(default)]` fields to `UserPreferences`:
    - `pub mcp_enabled: bool` (default **`false`**)
    - `pub mcp_bind_host: String` (default **`"127.0.0.1"`**)
    - `pub mcp_port: u16` (default **`7843`**)
    - `pub mcp_auth_token: Option<String>` (default **`None`**)
    - Unit test verifying legacy `prefs.toml` files without MCP keys deserialize with `mcp_enabled == false`, `mcp_bind_host == "127.0.0.1"`, `mcp_port == 7843`, `mcp_auth_token == None`, and round-trip cleanly.
  - `crates/chip-gui/src/main.rs`: add `--mcp-host <addr>` (default `127.0.0.1`), `--mcp-port <port>` (default `7843`), and `--mcp-token <tok>` CLI launch flags to `GuiArgs` (ephemeral runtime override enabling the embedded server for that launch without mutating `prefs.toml`, strictly rejecting any non-loopback `--mcp-host` without a non-empty `--mcp-token` via `HttpServerConfig::validate()`)
  - `crates/chip-gui/src/app/mcp_bridge.rs`:
    - `GuiMcpHandle` + `GuiMcpProxyBackend` implementing `chip_mcp::McpBackend` on the background HTTP thread
    - Bounded `crossbeam_channel` (`capacity = 32`) carrying `GuiMcpEnvelope { request: GuiMcpRequest, reply_tx: Sender<GuiMcpResponse> }`
    - Calls `egui_ctx.request_repaint()` on every inbound MCP request so idle desktop windows wake immediately
    - `GuiMcpTelemetry` (`Arc<Mutex<...>>`) tracking live status (`Stopped | Running(SocketAddr) | Error(String)`), total request count, and bounded ring buffer of the last 10 tool calls (`name`, `ok`, `elapsed_ms`) for the Settings UI
    - `ChipCutterApp::poll_mcp_requests(&mut self, ctx: &egui::Context)` called on every frame inside `eframe::App::ui()` (and exposed for headless tests!)
    - Non-blocking pending-job bridge (`PendingMcpJob`) for long-running `generate` / `simulate` / `cad_import` calls so the UI stays responsive at 60 FPS while awaiting background worker completion
    - Live GUI extension tools (`gui_get_session_state`, `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, `gui_capture_viewport`, `gui_undo_redo`) + `chipcutter://gui/state` resource
  - `crates/chip-gui/src/viewport/pipeline.rs`: make `render_offscreen_png` (or a clean helper wrapping existing `render_offscreen_rgba_on_device` + PNG encode) available in non-`#[cfg(test)]` builds so `gui_capture_viewport` renders live 3D viewport PNGs on the active `wgpu` `(device, queue)` (or headless fallback adapter in headless tests)
  - `crates/chip-gui/src/app/mod.rs`: wire `mcp_server: Option<GuiMcpHandle>`, runtime launch override config, `sync_mcp_server_lifecycle(&ctx)`, `poll_mcp_requests(&ctx)`, and clean shutdown on `Drop`
  - `crates/chip-gui/src/panels/settings.rs`: add `SettingsSection::McpServer` (`"MCP Server"`, 5th section in `SettingsSection::ALL`), plain-ASCII controls including **Listen Scope / Bind Address** (`Localhost Only (127.0.0.1)` vs. `Network (0.0.0.0)` / custom bind IP) with inline mandatory-token warning banner + 1-click `"Generate Token"` gating `Start` / `Apply / Restart`, configurable port (`7843` default), live status/activity card (with clear port-in-use diagnostics), `"Generate Token"` / `"Clear"` / `"Apply / Restart"` / `"Copy MCP Client JSON"` buttons, and verify the existing 30-frame headless layout stability test passes across all 5 sections in Dark & Light themes!
  - `crates/chip-gui/src/app/modals.rs` & `crates/chip-gui/src/app/commands.rs`: wire Settings modal MCP actions (`mcp_apply_requested`, `mcp_generate_token`, `mcp_copy_client_json`) and optional `CommandId::OpenMcpSettings` in the `Ctrl+K` Command Palette
- **New External Dependencies:** None.
- **Invariants Preserved:**
  - **Disabled by default:** Fresh `ChipCutterApp` launch binds **zero** TCP sockets unless `prefs.mcp_enabled == true` or `--mcp-port` is explicitly passed.
  - **Zero off-thread document mutation:** All mutations execute strictly on the UI thread with `self.history.record_before_edit("MCP: <tool>", None, &self.project)`, `Dirty` propagation, and `invalidate_headless_preview_caches()`.
  - **Zero `egui` thread blocking:** Heavy `generate` / `simulate` calls dispatch through existing background workers (`JobDispatcher` / `SimulationPanelState`).
  - **Plain ASCII / procedural vector icons only** (zero exotic Unicode glyphs) and **`<= 1.0 px` 30-frame `ModalShell` opening stability** in Dark & Light themes.
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.

---

## Proposed Changes

### 1. Safe UI-Thread Marshaling Bridge (`crates/chip-gui/src/app/mcp_bridge.rs`)
- **`GuiMcpProxyBackend` (runs inside `chip-mcp` HTTP worker thread):**
  - Implements `chip_mcp::McpBackend`:
    - `capabilities()` advertises `has_gui = true`, `server_name = "chipcutter-gui-mcp"`, `server_version = APP_VERSION`.
    - `list_tools()` returns all 46 core CAM tools from `chip_mcp::catalog` **plus** the 6 live GUI tools (`gui_get_session_state`, `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, `gui_capture_viewport`, `gui_undo_redo`).
    - `list_resources()` returns all 7 core resources **plus** `chipcutter://gui/state`.
    - `call_tool` / `read_resource` enqueues a `GuiMcpEnvelope` into the bounded `crossbeam_channel` (`try_send` — if queue is full, immediately returns a clean server-busy error without hanging!), triggers `egui_ctx.request_repaint()`, and waits on the per-request bounded `reply_rx.recv_timeout(timeout)` (default `120 s` for heavy generation/simulation, `15 s` for UI/state queries) so a closed app never leaks hanging HTTP threads.
- **`ChipCutterApp::poll_mcp_requests(&mut self, ctx: &egui::Context)` (runs on main `egui` thread):**
  - Drains pending `GuiMcpEnvelope` items cleanly:
    - **Shared Core CAM Tools:** Calls `chip_mcp::executor::McpSessionExecutor` against `&mut self.project`, `&mut self.assets`, `&mut self.toolpath_cache`, wrapping every mutating tool in `self.history.record_before_edit(&format!("MCP: {tool_name}"), None, &self.project)`, propagating `Dirty` flags to downstream Rest/carryover ops, invalidating `cached_frame_geo` / `boundary_preview_cache` / `gcode_panel`, and refreshing `self.selection.active_setup_idx` bounds!
    - **Non-Blocking `generate` & `simulate`:** Dispatches through `self.trigger_generate_dirty(...)` or `self.trigger_active_setup_simulation(ctx)` and parks the `reply_tx` in `self.mcp_pending_jobs` until `self.poll_background_jobs(ctx)` reports completion (and when running headless unit tests without an event loop, a helper `step_mcp_headless(&ctx)` drives `poll_mcp_requests` + `poll_background_jobs` cleanly).
    - **Live GUI Extension Tools:**
      - `gui_get_session_state` & `chipcutter://gui/state`: returns JSON snapshot `{ project_path, project_name, is_dirty, active_setup_idx, active_setup_id, inspector_focus, camera: { target_mm, distance_mm, yaw_rad, pitch_rad, orthographic }, visibility: { toolpaths, rapids, stock, fixtures, ghost_part, sim_stock, sim_cutter, sim_heatmap, reach_heatmap, z_planes, grid }, sim: { engine, resolution, progress, is_busy, diagnostics_count }, history: { undo_len, redo_len } }`.
      - `gui_set_camera`: applies `CaptureView` presets (`iso`, `top`, `bottom`, `front`, `back`, `right`, `left`, `setup_top`, `sketch`) or `fit` (`fit_camera_to_workspace`) or explicit `target_mm` / `eye_mm` / `orthographic` and requests repaint.
      - `gui_set_visibility`: updates `prefs` / `overlay_prefs` / `sim_panel` visibility flags selectively (only mutating keys explicitly provided in the JSON object) and invalidates cached scene visuals if needed.
      - `gui_focus_item`: updates `self.selection.inspector_focus`, `active_setup_idx`, `setup_tab`, `op_tab`, `selected_fixture_idx`, or `selected_sketch_entity_idx` cleanly with bounds validation.
      - `gui_capture_viewport`: clamps requested dimensions (default `800×600`, max `1920×1080`), builds current `HighlightState` matching live viewport visibility/camera/CAD/stock/toolpath state, renders RGBA via `viewport::pipeline::render_offscreen_rgba_on_device` (reusing `self.wgpu_render_state` when present, or creating a headless `wgpu` adapter fallback in headless tests!), PNG-encodes via `image::codecs::png::PngEncoder`, base64-encodes via `chip_mcp::base64::encode`, and returns `[ContentBlock::Image { data, mime_type: "image/png" }, ContentBlock::Text(metadata_json)]`.
      - `gui_undo_redo`: invokes `self.perform_undo()` or `self.perform_redo()`, returns updated `{ applied, undo_len, redo_len, is_dirty }`.

### 2. Application Settings `MCP Server` UI & CLI Flags (`panels/settings.rs`, `prefs.rs`, `main.rs`)
- Add `SettingsSection::McpServer` (`"MCP Server"`) in `crates/chip-gui/src/panels/settings.rs`:
  - **Card 1 — Embedded MCP Server Configuration:**
    - Checkbox: `"Enable Embedded MCP Server (opt-in)"` (defaults to `false`)
    - Listen Scope / Bind Address row: selector for **`Localhost Only (127.0.0.1)`** (default) vs. **`Network (0.0.0.0)`** vs. **`Custom IP`** (`TextEdit` for explicit interface IP)
    - **Hard Non-Loopback Auth Banner & Gate:** Whenever the chosen bind address is non-loopback (`!ip.is_loopback()`, e.g., `0.0.0.0` or LAN IP) and `mcp_auth_token` is empty, display a prominent inline warning banner explaining that network listening requires a bearer token, offer a 1-click **`"Generate Token"`** button directly inside the banner, and **disable `Start` / `Apply / Restart`** (refusing to apply or bind; double-enforced by `chip_mcp::HttpServerConfig::validate()`).
    - Port row: user-configurable `DragValue` (`1024..=65535`, default **`7843`**) + `"Apply / Restart"` button (surfacing clear port-in-use diagnostics on `AddrInUse`).
    - Auth Token row: password-masked `TextEdit` + `"Show"` toggle + `"Generate"` (calls `chip_mcp::generate_bearer_token()`) + `"Clear"` (optional `None` allowed when loopback-only; required non-empty when non-loopback).
  - **Card 2 — Status, Client Config, & Activity:**
    - Plain-ASCII status line: `"Running: http://127.0.0.1:<port>/mcp"` (or `"Running: http://<bind_host>:<port>/mcp (Bearer auth required)"`) / `"Stopped (disabled)"` / `"Error: <msg>"` (including actionable port-in-use messages).
    - `"Copy MCP Client JSON"` button copying a ready-to-paste Streamable HTTP MCP config snippet (including `Authorization: Bearer ...` header when a token is set) via `ctx.copy_text(...)`
    - Compact telemetry line (`"Requests served: N"`) and collapsible recent tool call log (last 10 entries, plain ASCII `[OK]` / `[ERR]`).
- When saving `prefs.toml` on Unix with a non-empty `mcp_auth_token`, set file permissions to `0o600` (owner-readable/writable only) in `save_prefs_to_path` so local multi-user systems protect the bearer token!
- In `crates/chip-gui/src/main.rs`: parse `--mcp-host <addr>` (default `127.0.0.1`), `--mcp-port <port>` (default `7843`), and `--mcp-token <tok>`, passing an `McpLaunchOverride` into `ChipCutterApp::new(...)` so automated/scripted GUI sessions can spin up the embedded server cleanly on an explicit host/port without overwriting the user's `prefs.toml` preferences (strictly rejecting non-loopback `--mcp-host` without a non-empty `--mcp-token`).

### 3. Live Headless GUI MCP Integration Tests (`crates/chip-gui/src/app/mcp_bridge.rs` & `crates/chip-gui/tests/`)
- Test embedded GUI MCP server end-to-end against `ChipCutterApp::new_headless_for_test` + real HTTP client over `127.0.0.1:<ephemeral_port>` and `0.0.0.0:<ephemeral_port>`:
  1. Disabled by default (`mcp_server.is_none()` on fresh launch).
  2. **Non-Loopback Mandatory Bearer Token Guard:** Attempting to start the embedded GUI HTTP server on `0.0.0.0` (or any non-loopback IP) without a bearer token is **strictly rejected** with a clear security error (and Settings UI validation refuses to apply until a non-empty token is set).
  3. **Authenticated Network & Loopback Enforcement:** Enabling with a bearer token (both on `127.0.0.1` and on `0.0.0.0`) rejects missing/wrong tokens (`401 Unauthorized`) and browser cross-origin `Origin` (`403 Forbidden`), and accepts valid `Authorization: Bearer <token>` `initialize` + `tools/list` (including `gui_*` tools); loopback-only without token accepts local requests while still blocking bad `Host` / `Origin` (`403 Forbidden`).
  4. **Configurable Port & Port-In-Use Diagnostics:** Verifies default `7843` config, custom port override, and clear error status when the target port is already bound (`AddrInUse`).
  5. Live edit via MCP (`op_add` / `setup_set_wcs`) mutates `app.project`, pushes an atomic Undo snapshot, and `gui_undo_redo(action: "undo")` cleanly restores the prior project state!
  6. `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, and `gui_get_session_state` round-trip accurately.
  7. `gui_capture_viewport` (under Vulkan/Lavapipe) returns a valid `image/png` MCP `Image` block decoding to non-empty RGBA pixels!
  8. `application_settings_window_opens_full_width_with_zero_creep_for_30_frames` passes across all 5 `SettingsSection` variants (including `McpServer` in both Localhost and Network-warning states) in both `Dark` and `Light` themes with `<= 1.0 px` drift!

---

## BDD Scenarios Planned

- No `.feature` changes in M139 (embedded GUI MCP unit & integration tests land here; 3-driver BDD scenarios land in M140).

---

## Verification Plan

1. **Embedded GUI MCP, Settings Stability, & Viewport Capture Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui settings`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui mcp`
   - `cargo test --locked -p chip-gui prefs`
2. **Flatpak Portal Feature & Lint Gate:**
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo fmt --all -- --check`
   - `cargo deny check` and `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
