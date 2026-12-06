# Milestone 138 Implementation Plan — `chip-mcp` Protocol Core & Standalone Headless MCP Server

## Goal

Deliver Backlog item **9.3**: introduce a new, UI-agnostic, zero-new-dependency workspace crate **`crates/chip-mcp`** implementing a pure-Rust **Model Context Protocol (`2025-03-26` / `2024-11-05`)** JSON-RPC 2.0 server over both **`stdio`** and **Streamable HTTP (`127.0.0.1:7842/mcp` by default, configurable `--port`, optional network `--host` strictly requiring a bearer token)**, defaulting to **read-only (`allow_write = false`)** in standalone CLI mode unless `--allow-write` is explicitly passed, backed by a shared **`McpBackend`** trait and **`McpSessionExecutor`** so both the standalone headless CLI server (`chipcutter mcp`) and the embedded desktop GUI server (M139) share 100% of protocol framing, JSON schemas, resources, prompts, security guards, and CAM domain execution.

---

## Scope & Ownership

- **New Workspace Crate (`crates/chip-mcp` — Layer 6, zero UI deps):**
  - `Cargo.toml` (root workspace): add `"crates/chip-mcp"` to `workspace.members` and `chip-mcp = { version = "0.35.0", path = "crates/chip-mcp" }` to `[workspace.dependencies]`
  - `crates/chip-mcp/Cargo.toml` — inherits workspace lints (`unsafe_code = "deny"`, `unwrap_used = "deny"`, `expect_used = "deny"`), optional `gpu-compute = ["chip-sim/gpu-compute", "chip-project/gpu-compute"]` feature; depends ONLY on existing workspace crates (`chip-math`, `chip-cad`, `chip-sketch`, `chip-tools` [`user-config`, `fusion-import`], `chip-machines`, `chip-cl`, `chip-stock`, `chip-cam`, `chip-sim`, `chip-post`, `chip-project`, `chip-demos`, `serde`, `serde_json`, `crossbeam-channel`, `sha2`, `thiserror`, `tracing`)
  - `crates/chip-mcp/src/lib.rs` — public exports (`McpServer`, `McpBackend`, `HeadlessMcpBackend`, `HttpServerConfig`, `HttpServerHandle`, `serve_stdio`, `start_http_server`, `generate_bearer_token`, `base64`, protocol & catalog types)
  - `crates/chip-mcp/src/protocol.rs` — JSON-RPC 2.0 request/response/notification/error types and MCP `2025-03-26` / `2024-11-05` structs (`InitializeParams`, `InitializeResult`, `ServerCapabilities`, `ToolDefinition`, `CallToolResult`, `ContentBlock`, `ResourceDefinition`, `ResourceTemplate`, `ResourceContent`, `PromptDefinition`, `PromptMessage`)
  - `crates/chip-mcp/src/security.rs` — `HttpServerConfig::validate()` enforcing loopback default (`127.0.0.1`) and **mandatory non-empty bearer token for any non-loopback IP (`!ip.is_loopback()`)**, mode-aware `Host` DNS-rebinding guard (loopback mode) and browser cross-origin `Origin` rejection (both loopback & network modes), constant-time bearer token verification, OS-CSPRNG-seeded 256-bit hex token generator (`generate_bearer_token`), request/header DoS limits, clear port-in-use diagnostics, and read-only-by-default write-gate policy (`allow_write = false`)
  - `crates/chip-mcp/src/base64.rs` — zero-`unsafe` RFC 4648 base64 encoder/decoder (~45 LOC) for image content blocks
  - `crates/chip-mcp/src/transport/mod.rs`, `transport/stdio.rs`, `transport/http.rs` — newline-delimited `stdio` transport (all logs strictly on `stderr`) + pure-Rust `std::net::TcpListener` Streamable HTTP/1.1 server (`POST /mcp`, `DELETE /mcp`, `GET /mcp -> 405`, `GET /health`, `Content-Length` & `chunked`, `Mcp-Session-Id`, graceful stop handle)
  - `crates/chip-mcp/src/backend.rs` & `crates/chip-mcp/src/server.rs` — `McpBackend` trait + `McpServer<B>` JSON-RPC router, protocol version negotiation, session state, and telemetry counters
  - `crates/chip-mcp/src/catalog/` — modular JSON Schema Draft 2020-12 definitions & prompts (`mod.rs`, `tools_schema.rs`, `resources.rs`, `prompts.rs`)
  - `crates/chip-mcp/src/executor/` — shared `McpSessionState` & `McpSessionExecutor` split cleanly by domain (keeping every `.rs` file well below `2,500` LOC):
    - `executor/mod.rs` — session state (`ProjectDocument`, primary/fixture `CadDocument` cache, `ToolpathCache`, `project_path`, `config_dir`, `allow_write`) + top-level tool/resource dispatch
    - `executor/project_cad.rs` — project lifecycle, models, CAD/mesh/2D inspect & import, measure, reach, sketches, samples
    - `executor/setups_workholding.rs` — setups, WCS, stock, model pose, rotary, workholding hardware/wizards, keep-outs
    - `executor/tools_profiles.rs` — global/project tools, calc, preset matching, materials, machines, posts
    - `executor/ops_pipeline.rs` — operations CRUD/select/reorder, advisor check/fix, validate, generate (`emit_cl`), simulate, build G-code, bundle pack/unpack
  - `crates/chip-mcp/src/headless.rs` — `HeadlessMcpBackend` wrapping `McpSessionState` + `McpSessionExecutor`
- **CLI Entrypoint & Reference/Skill Sync (`chip-cli`, `docs/`, `skills/`):**
  - `crates/chip-cli/Cargo.toml` — add `chip-mcp.workspace = true` (propagating `gpu-compute = ["chip-sim/gpu-compute", "chip-project/gpu-compute", "chip-mcp/gpu-compute"]`)
  - `crates/chip-cli/src/commands/mcp.rs` & `crates/chip-cli/src/cli.rs` — add boxed `Commands::Mcp(Box<McpArgs>)` (`chipcutter mcp [--transport stdio|http] [--host 127.0.0.1] [--port 7842] [--project <path>] [--config-dir <dir>] [--token <tok>] [--allow-write]`)
  - Regenerate `docs/cli-reference.html` + `docs/cli-reference.md` via `cargo run --locked -p chip-cli --example generate_cli_docs` and update `skills/chipcutter-cli/references/analysis-simulation-build.md` so M136/M137 parity tests pass immediately with `chipcutter mcp` included!
- **New External Dependencies:** **ZERO.** (Uses only existing workspace crates + Rust stdlib `std::net::TcpListener`.)
- **Invariants Preserved:**
  - `chip-mcp` has zero `egui`/`eframe`/`egui_tiles` dependencies (and zero `wgpu` unless `gpu-compute` is enabled).
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - Windows `768 KiB` CLI parser stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`) maintained by boxing `Commands::Mcp(Box<McpArgs>)` and annotating `run_mcp` with `#[inline(never)]`.
  - Read-only built-in machines/posts and `CHIPCUTTER_CONFIG_DIR` isolation honored identically to `chip-cli`.

---

## Proposed Changes

### 1. Pure-Rust JSON-RPC 2.0 & MCP Protocol Engine (`protocol.rs`, `server.rs`)
- Support full MCP handshake & methods:
  - `initialize` (accepts `2025-03-26` or `2024-11-05`; returns negotiated version, `capabilities: { tools: {}, resources: {}, prompts: {} }`, `serverInfo`, and concise CNC safety `instructions`)
  - `notifications/initialized`, `ping`
  - `tools/list`, `tools/call` (domain failures return `CallToolResult { content: [Text(...)], is_error: true }` while malformed JSON-RPC / unknown method / missing required fields return standard JSON-RPC errors `-32700`, `-32600`, `-32601`, `-32602`)
  - `resources/list`, `resources/templates/list`, `resources/read`
  - `prompts/list`, `prompts/get`
- Keep every tool schema strictly self-describing with `type: "object"`, typed `properties`, `enum` constraints, `required` arrays, and concise descriptions so LLM tool-callers produce valid arguments on the first attempt.

### 2. Zero-Bloat Transports & Network/Loopback Security (`transport/`, `security.rs`)
- **`stdio` Transport (`transport/stdio.rs`):**
  - Reads newline-delimited JSON-RPC messages from `BufRead` (bounded per-line max `16 MiB`), dispatches through `McpServer::handle_message`, and writes single-line JSON responses + `\n` + `flush()` to `Write`.
  - Never writes diagnostic text to `stdout`; `chipcutter mcp --transport stdio` ensures `tracing` writes only to `stderr`.
- **Streamable HTTP Transport (`transport/http.rs`):**
  - Pure-Rust `std::net::TcpListener` defaulting to `127.0.0.1:7842` (both `--host` and `--port` are user-configurable, with clear `AddrInUse` port-in-use diagnostics).
  - **Hard Non-Loopback Auth Invariant (`HttpServerConfig::validate()`):** Binding to ANY non-loopback IP (`!ip.is_loopback()`, e.g., `0.0.0.0`, `::`, LAN IP) **strictly REQUIRES a non-empty bearer token** (`auth_token` / `--token` / `CHIPCUTTER_MCP_TOKEN`). Starting a non-loopback listener without a token is rejected before `TcpListener::bind` with a clear security error.
  - Enforces every security invariant from `specs/13-mcp-automation.md` §5:
    - **Loopback Mode (`ip.is_loopback()`):** `Host` header MUST match `127.0.0.1[:port]`, `localhost[:port]`, or `[::1][:port]` (`403 Forbidden` otherwise — blocks DNS rebinding). If `Origin` header is present, MUST have exact loopback origin `http://127.0.0.1[:port]` / `http://localhost[:port]` / `http://[::1][:port]` (`403 Forbidden` otherwise — blocks malicious web pages calling local MCP). Bearer token is optional (`None` allowed).
    - **Network Mode (`!ip.is_loopback()`):** Every `/mcp` request MUST pass constant-time `Authorization: Bearer <token>` verification (`401 Unauthorized` otherwise). `Host` is validated structurally (permitting LAN IP/hostname access), while browser cross-origin `Origin` headers are **still strictly rejected** (`403 Forbidden`). No wildcard `Access-Control-Allow-Origin: *` is ever emitted in either mode.
    - Whenever a bearer token is configured (optional on loopback, mandatory on non-loopback), constant-time `Authorization: Bearer <token>` is enforced (`401 Unauthorized` on missing/wrong token).
    - `MAX_HEADER_BYTES = 16 KiB`, `MAX_BODY_BYTES = 16 MiB` (`413 Payload Too Large`), `30 s` read timeout, supports both `Content-Length` and `Transfer-Encoding: chunked`.
    - Handles `POST /mcp` (returns `200 OK` + `Content-Type: application/json` + `Mcp-Session-Id` header, or `202 Accepted` for JSON-RPC notifications), `DELETE /mcp` (`204 No Content`), `GET /mcp` (`405 Method Not Allowed`, `Allow: POST, DELETE`), and `GET /health` (`200 OK`, `{"status":"ok","server":"chipcutter-mcp"}`).
    - Supports `port = 0` ephemeral OS-assigned port binding (`handle.bound_addr()`) for race-free parallel integration tests!
    - Clean `HttpServerHandle::shutdown()` setting an `Arc<AtomicBool>` stop flag and nudging the listener so background server threads exit cleanly in `< 20 ms`.

### 3. Shared `McpBackend` & Full Headless Tool/Resource/Prompt Catalog (`catalog/`, `executor/`, `headless.rs`)
- Implement the complete catalog specified in `specs/13-mcp-automation.md` §6:
  - **46 core CAM tools** across Project/Models, CAD/Mesh/Sketch/Analysis, Setups/WCS/Stock/Rotary, Workholding/Keep-Outs, Tools/Materials/Machines/Posts, Operations (all 18 strategies), Advisor, Validate, Generate (`emit_cl`), Simulate (Heightmap/Tri-Dexel/Cylindrical + 6-rule verifier + metrology), Build G-Code, Bundle pack/unpack, and Built-in Samples.
  - **7 static resources** (`chipcutter://project/manifest`, `chipcutter://project/summary`, `chipcutter://materials`, `chipcutter://machines`, `chipcutter://posts`, `chipcutter://tools/global`, `chipcutter://samples`) + **2 resource templates** (`chipcutter://setup/{setup_id}`, `chipcutter://operation/{setup_id}/{op_id}`).
  - **4 guided machinist prompts** (`setup-new-part`, `diagnose-machinability`, `verify-and-post`, `two-sided-flip-setup`).
- **Read-Only by Default (`allow_write = false`) Write Gate:**
  - Read-only inspection, CAD/mesh/2D inspect, measurement, reach analysis, validation, advisor check, in-memory simulation (without writing files), tool/material/machine/post listing, sample listing, and all resources/prompts work out of the box when `allow_write == false`.
  - When `--allow-write` is NOT passed (`allow_write == false`), calling ANY mutating or file-writing tool (`project_new`/`project_save`/`project_set_properties`/`project_swap_machine`/`project_models`, `cad_import_*`, `sketch_manage`, `setup_manage`/`setup_set_*`, `workholding_add`/`workholding_remove`/`workholding_wizard`, `keepout_manage`, `tools_manage`, `machines_manage`/`posts_manage` mutations, `op_add`/`op_edit`/`op_select`/`op_manage`, `advisor_fix`, `build_gcode`, `bundle_manage(pack/unpack)`, etc.) returns a clear structured MCP tool error (`CallToolResult { is_error: true, ... }`) instructing the user/client to restart `chipcutter mcp` with `--allow-write`.

### 4. Standalone CLI Subcommand (`chipcutter mcp`)
- Add boxed `Commands::Mcp(Box<McpArgs>)` in `crates/chip-cli/src/cli.rs` and `crates/chip-cli/src/commands/mcp.rs`:
  - `--transport <stdio|http>` (default `stdio`)
  - `--host <addr>` (default `127.0.0.1`; non-loopback addresses such as `0.0.0.0` are allowed ONLY when a non-empty `--token` / `CHIPCUTTER_MCP_TOKEN` is also supplied, enforced by `HttpServerConfig::validate()` and CLI validation)
  - `--port <u16>` (default `7842`, user-configurable, with clear port-in-use diagnostics on `AddrInUse`)
  - `--project <path>` (optional `.chip.toml` or `.chipz` preloaded into the session on startup)
  - `--config-dir <dir>` (optional isolated user config directory, also honoring `CHIPCUTTER_CONFIG_DIR`)
  - `--token <string>` (optional bearer token for loopback HTTP, **mandatory** for any non-loopback `--host`; also honors `CHIPCUTTER_MCP_TOKEN`)
  - `--allow-write` (explicit opt-in flag enabling mutating and file-writing tools; standalone `chipcutter mcp` defaults to **read-only (`allow_write = false`)** when omitted)
- Re-run `cargo run --locked -p chip-cli --example generate_cli_docs` and update `skills/chipcutter-cli/references/analysis-simulation-build.md` to document `chipcutter mcp` so M136 and M137 parity tests remain 100% green.

---

## BDD Scenarios Planned

- No `.feature` changes in M138 (unit & integration tests live in `crates/chip-mcp` and `crates/chip-cli`; full 3-driver BDD scenarios land in M140 after M139 completes the embedded GUI server).

---

## Verification Plan

1. **`chip-mcp` Unit & Transport Tests:**
   - `cargo test --locked -p chip-mcp` covering:
     - JSON-RPC 2.0 error codes (`-32700`, `-32600`, `-32601`, `-32602`), `2025-03-26` & `2024-11-05` `initialize` negotiation, `ping`, `notifications/initialized`.
     - Schema validation: every listed tool has unique name, valid JSON Schema object, and handles missing/invalid arguments gracefully without panicking.
     - Security & Write-Gate tests:
       - Default read-only mode (`allow_write = false`) allows inspection/CAD inspect/measure/reach/validate/advisor check/in-memory simulate/resources/prompts while rejecting mutating & file-writing calls with structured `isError: true` instructing restart with `--allow-write`, and succeeds when `--allow-write` is enabled.
       - `HttpServerConfig::validate()` and standalone HTTP **refuse** to bind to `0.0.0.0` (any non-loopback IP) without a non-empty bearer token; when bound to `0.0.0.0` (or loopback) with a token configured, accept authenticated `Authorization: Bearer <token>` requests (`200 OK`), reject missing/wrong tokens (`401 Unauthorized`), and reject browser cross-origin `Origin` headers (`403 Forbidden`).
       - Loopback mode enforces DNS-rebinding bad `Host` → `403`, cross-origin `Origin: https://evil.example` and `http://localhost.evil.example` → `403`, optional token when `None`, oversized body → `413`, and clear `AddrInUse` port-in-use diagnostics.
     - End-to-end stdio and Streamable HTTP (`port = 0`, `--allow-write`) sessions: `project_new` → `sketch_manage` → `op_add` → `validate` → `generate` → `simulate` → `build_gcode` + resource reads + prompt rendering.
2. **CLI Stack Guard, Docs Parity, & License Gate:**
   - `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
   - `cargo deny check`
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
