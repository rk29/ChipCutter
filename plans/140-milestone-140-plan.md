# Milestone 140 Implementation Plan — End-to-End MCP Tests, 3-Driver BDD Coverage, Agent/MCP Docs, Spec Sync, & Phase 36 Verification

## Goal

Complete Phase 36 end-to-end verification, behavioral coverage, and user documentation across `chip-mcp`, `chip-cli`, `chip-gui`, `chip-bdd`, `docs/`, and `specs/`:
1. **Comprehensive End-to-End MCP Test Suite:** Thorough cross-transport (`stdio` + Streamable HTTP) integration, security, error-code, Undo/Redo, and headless live-GUI viewport capture verification.
2. **3-Driver BDD Coverage (`behavior/automation/mcp_and_cli_automation.feature`):** Add 3 new persona-grounded Gherkin scenarios (expanding the catalog `176` → **`179` scenarios**) wired across all applicable `BddDriver`s (`InProcess`, `CLI`, `GUI`) with **ZERO edits to existing `.feature` files** (strict Rule 5!) and `bdd-report --driver all --fail-on-unsupported` passing with **`0` `Not Yet Supported`**.
3. **User & Agent Integration Guide (`docs/mcp-and-agents.md`):** Publish a concise, actionable guide covering the `chipcutter-cli` Agent Skill, standalone `chipcutter mcp` (`stdio` & HTTP) setup snippets for Antigravity / Claude Desktop / Cursor / VS Code, and the opt-in Desktop GUI embedded MCP server security model—linked from `README.md` and `docs/index.html`.
4. **Full Specification Sync & `AGENTS.md` §4 Verification Gate:** Synchronize `specs/01-architecture.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md` (`Completed — M136–M140`), `specs/12-behavior-testing.md`, and `specs/13-mcp-automation.md`, and pass every check in `AGENTS.md` §4.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-mcp`: `crates/chip-mcp/tests/mcp_e2e.rs` — full stdio + Streamable HTTP integration tests (lifecycle negotiation `2025-03-26` & `2024-11-05`, malformed JSON-RPC error codes, read-only-by-default `allow_write = false` vs. `--allow-write` opt-in, non-loopback `0.0.0.0` refusal without bearer token + authenticated `0.0.0.0` acceptance with `401` on missing/wrong token, mode-aware `Host` DNS-rebinding & `Origin` cross-origin rejection, configurable port & `AddrInUse` diagnostics, full project authoring → advisor → Tri-Dexel simulate → verified G-code build round-trip, resource templates, prompts)
  - `chip-gui`: `crates/chip-gui/tests/gui_mcp_e2e.rs` — live embedded `ChipCutterApp` Streamable HTTP MCP test verifying disabled-by-default guard, refusal to bind `0.0.0.0` without a bearer token, authenticated `Authorization: Bearer <token>` acceptance + `401` rejection on missing/wrong token, live atomic Undo/Redo on MCP edits, camera/visibility/focus controls, non-blocking generation/simulation, and real Vulkan Lavapipe `gui_capture_viewport` PNG decoding
  - `behavior/` & `chip-bdd`:
    - **NEW** `behavior/automation/mcp_and_cli_automation.feature` (ZERO modifications to any existing `.feature` file!)
    - `crates/chip-bdd/Cargo.toml` — add `chip-mcp.workspace = true`
    - `crates/chip-bdd/src/driver/mod.rs`, `driver/in_process.rs`, `driver/cli/`, `driver/gui/` — add typed `BddDriver` hooks for Phase 36 automation scenarios (`exercise_mcp_project_build_workflow`, `exercise_mcp_security_and_undo`, `exercise_gui_mcp_viewport_inspection`)
    - `crates/chip-bdd/src/steps/phase36_mcp_automation.rs` & `steps/mod.rs` — canonical step bindings + negative assertion unit tests (Rule 4)
  - `docs/` & `README.md`:
    - `docs/mcp-and-agents.md` — setup guide for `skills/chipcutter-cli/`, standalone `chipcutter mcp` (read-only default + `--allow-write` opt-in, `stdio` & Streamable HTTP on configurable default port `7842`), and embedded Desktop GUI MCP server (disabled by default, localhost `127.0.0.1` on configurable default port `7843`, optional `Network (0.0.0.0)` / `--mcp-host` requiring a bearer token, copy-pasteable MCP host config JSON, and security checklist)
    - `docs/index.html`, `docs/_layouts/default.html`, `README.md` — add links to `docs/mcp-and-agents.md` (alongside `docs/cli-reference.html` from M136)
    - `crates/chip-gui/tests/docs_samples_parity.rs` — include `docs/mcp-and-agents.md`, `docs/cli-reference.md`, and `skills/chipcutter-cli/` in the Markdown link audit
  - `specs/`:
    - `specs/01-architecture.md` — finalize Layer 6 `chip-mcp` / Layer 7 `chip-gui`/`chip-cli` (20 workspace members)
    - `specs/08-ui-viewport.md` — mark Phase 36 M139 Embedded MCP Server section `Completed`
    - `specs/09-persistence-cli.md` — mark Phase 36 CLI Reference, Skill parity, and `chipcutter mcp` (25 top-level subcommands) `Completed`
    - `specs/10-roadmap.md` — update Phase 36 heading from `(Planned — M136–M140)` to `(Completed — M136–M140)` with final metrics
    - `specs/12-behavior-testing.md` — update BDD scoreboard to `179` scenarios across 9 domain directories (`in-process: 179/179`, `cli: 163/163` applicable + `16` N/A, `gui: 178/178` applicable + `1` N/A; `0` `Not Yet Supported`)
    - `specs/13-mcp-automation.md` — update status to `Implemented (Phase 36 — M136–M140)` and verify every tool/resource/prompt/flag matches final code 1:1
- **New External Dependencies:** None.
- **Invariants Preserved:**
  - Strict Rule 5: **ZERO edits** to any pre-existing `.feature` file under `behavior/`.
  - Strict Rule 6: new Gherkin scenarios use `As a CNC Machinist` and stay strictly within `behavior/personas/cnc-machinist.md` domain vocabulary (no internal Rust/JSON-RPC/wgpu/Tri-Dexel/B-Rep jargon in `.feature` prose).
  - Byte-for-byte parity on all existing `v1`–`v4` golden G-code snapshots.
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.

---

## Proposed Changes

### 1. Comprehensive E2E MCP Integration Suites (`crates/chip-mcp/tests/mcp_e2e.rs`, `crates/chip-gui/tests/gui_mcp_e2e.rs`)
- **`chip-mcp` E2E (`mcp_e2e.rs`):**
  - **Read-Only Default vs. `--allow-write` Opt-In Test:** Verifies standalone `chipcutter mcp` (default `allow_write = false`) allows inspection, CAD inspect, measurement, reach, validation, advisor check, in-memory simulation, tool/machine/post listing, and all resources/prompts, while rejecting mutating/file-writing tools (`project_new`, `op_add`, `project_save`, `build_gcode`, `bundle_manage`) with structured `isError: true` instructing restart with `--allow-write`—and verifies those calls succeed when `--allow-write` is passed.
  - Full stdio pipeline test (`--allow-write`) driving `chip_mcp::transport::stdio::serve_stdio` over in-memory pipes (`initialize` `2025-03-26` + `2024-11-05` fallback → `notifications/initialized` → `ping` → `tools/list` → `project_new` → `sketch_manage` → `tools_manage` → `op_add` → `advisor_check` → `validate` → `generate` → `simulate` → `build_gcode` → `resources/read` `chipcutter://project/manifest` & `chipcutter://setup/{id}` → `prompts/get` `verify-and-post`).
  - Full Streamable HTTP pipeline test against `start_http_server` on `127.0.0.1:0` and `0.0.0.0:0` verifying:
    - Session lifecycle (`Mcp-Session-Id` issuance, `POST /mcp`, `202 Accepted` on notifications, `DELETE /mcp`, `GET /mcp` → `405`, `GET /health` → `200`).
    - **Non-Loopback Mandatory Bearer Token Guard:** Refuses to start on `0.0.0.0` without a bearer token; with a bearer token configured on `0.0.0.0`, accepts valid `Authorization: Bearer <token>` (`200 OK`), rejects missing/wrong tokens (`401 Unauthorized`), and rejects browser cross-origin `Origin` headers (`403 Forbidden`).
    - **Loopback & Protocol Negative Security Tests:** Invalid `Host: evil.example:7842` → `403`, cross-origin `Origin: https://attacker.example` & `Origin: http://localhost.attacker.example` → `403`, missing/wrong `Authorization: Bearer` when configured → `401`, oversized body `> 16 MiB` → `413`, invalid JSON → `-32700`, unknown method → `-32601`, invalid params → `-32602`, and clear `AddrInUse` port-in-use diagnostics.
  - Subprocess CLI smoke test invoking `chipcutter mcp --transport stdio` (both default read-only and `--allow-write`) verifying real stdin/stdout JSON-RPC framing with zero stray log output on `stdout`.
- **`chip-gui` E2E (`gui_mcp_e2e.rs`):**
  - Verifies embedded GUI HTTP server **refuses** to bind to `0.0.0.0` without a bearer token, and when configured with a bearer token on `0.0.0.0` (or `127.0.0.1`) **accepts** valid `Authorization: Bearer <token>` requests while rejecting missing/wrong tokens with `401 Unauthorized` and cross-origin `Origin` with `403 Forbidden`.
  - Starts embedded GUI MCP server on `127.0.0.1:0` with bearer token inside a headless `ChipCutterApp::new_headless_for_test` + background UI-pump thread driving `poll_mcp_requests` + `poll_background_jobs`.
  - Verifies live project authoring via MCP, `gui_get_session_state` & `chipcutter://gui/state`, `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, atomic Undo/Redo via `gui_undo_redo`, non-blocking `generate` & `simulate`, and real `gui_capture_viewport` returning a valid base64 PNG that decodes via `image::load_from_memory` with expected dimensions!

### 2. New 3-Driver BDD Scenarios (`behavior/automation/mcp_and_cli_automation.feature`)
Author 3 clean, Rule 1–7 compliant scenarios under `Feature: Local CAM automation and desktop assistant collaboration` (`As a CNC Machinist`, domain tag `@automation` / `@gui`):
1. `Automated CAM workflow authors, verifies, and posts a machining job over the local automation server`
   - **Drivers:** `InProcess` (via `HeadlessMcpBackend`), `Cli` (via `chipcutter mcp` stdio/HTTP), `Gui` (via embedded `ChipCutterApp` MCP server).
   - Generates randomized valid stock dimensions & operation parameters via `GenCtx` (Rule 1), executes project setup, sketch/operation authoring, validation, simulation (`0` crashes / `0` gouges), and G-code posting, and verifies emitted G-code + summary.
2. `Local automation server rejects unauthorized or cross-origin requests and preserves Undo history`
   - **Drivers:** `InProcess`, `Cli`, `Gui`.
   - Verifies missing/wrong access token and cross-origin web requests are refused before mutating state, while an authorized edit applies cleanly and (on `InProcess` / `Gui`) can be reverted cleanly via Undo.
3. `@gui` `Desktop automation inspects live session state, switches camera views, and captures a viewport preview`
   - **Drivers:** `InProcess` & `Gui` (`Cli` returns `NotApplicableToDriver` cleanly because there is no interactive 3D viewport window in headless CLI mode).
   - Verifies live session readout, camera preset switch, visibility toggle, and valid non-empty PNG viewport preview capture.

### 3. User & Agent Integration Documentation (`docs/mcp-and-agents.md`)
- Document in plain, scannable Markdown (auto-styled by Jekyll `docs/_layouts/default.html`):
  1. **Choosing the Right Interface:** Quick comparison table (`chipcutter` CLI + Agent Skill vs. Standalone `chipcutter mcp` vs. Embedded Desktop GUI MCP Server).
  2. **Installing the `chipcutter-cli` Agent Skill:** Copy/symlink commands for Antigravity, Claude Code, Codex, and `.agents/skills/`.
  3. **Configuring Standalone `chipcutter mcp`:** Ready-to-paste JSON configs for `stdio` (recommended for local MCP clients) and Streamable HTTP (default `127.0.0.1:7842/mcp`, user-configurable `--port`, optional network `--host 0.0.0.0` requiring `--token`), clearly highlighting read-only-by-default behavior (`--allow-write` opt-in), `--config-dir`, and `--token` options.
  4. **Enabling the Embedded Desktop GUI MCP Server:** Step-by-step instructions for `Application Settings -> MCP Server` (`Ctrl+,`), Listen Scope (`Localhost Only (127.0.0.1)` vs. `Network (0.0.0.0)` with mandatory bearer token), configurable default port `7843`, `--mcp-host` / `--mcp-port` / `--mcp-token` launch flags, live viewport capture, and atomic `Ctrl+Z` Undo collaboration.
  5. **Security Model:** Clear explanation of read-only-by-default standalone `chipcutter mcp` (`--allow-write` opt-in), disabled-by-default GUI server, loopback `127.0.0.1` default, hard mandatory bearer-token enforcement for any non-loopback bind, mode-aware `Host` DNS-rebinding & `Origin` cross-origin checks, constant-time bearer auth, and `CHIPCUTTER_CONFIG_DIR` isolation.
- Cross-link from `README.md`, `docs/index.html`, and `docs/cli-reference.md`.

### 4. Final Spec Synchronization & Full Verification Gate
- Synchronize `specs/01-architecture.md`, `specs/08-ui-viewport.md`, `specs/09-persistence-cli.md`, `specs/10-roadmap.md` (`Completed — M136–M140`), `specs/12-behavior-testing.md`, and `specs/13-mcp-automation.md`.
- Run the complete `AGENTS.md` §4 verification checklist with zero warnings, zero failures, and `0` unsupported BDD scenarios across all 3 drivers.

---

## BDD Scenarios Planned

- **New file:** `behavior/automation/mcp_and_cli_automation.feature` (3 scenarios; **0 modifications** to existing `.feature` files):
  1. `Automated CAM workflow authors, verifies, and posts a machining job over the local automation server` (`InProcess`, `CLI`, `GUI`)
  2. `Local automation server rejects unauthorized or cross-origin requests and preserves Undo history` (`InProcess`, `CLI`, `GUI`)
  3. `@gui` `Desktop automation inspects live session state, switches camera views, and captures a viewport preview` (`InProcess`, `GUI`; `NotApplicableToDriver` on `CLI`)

---

## Verification Plan

Run the complete `AGENTS.md` §4 verification gate:
1. `cargo fmt --all -- --check`
2. `cargo clippy --locked --workspace --all-targets -- -D warnings`
3. `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
4. `WGPU_BACKEND=vulkan cargo test --locked --workspace`
5. `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
6. `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
7. `cargo test --locked -p chip-gui --test docs_samples_parity --test gui_mcp_e2e`
8. `cargo test --locked -p chip-mcp --test mcp_e2e`
9. All 3 BDD drivers + parity gate:
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan CHIP_BDD_SEEDS=3 cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
10. License & advisory checks:
    - `cargo deny check`
    - `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
