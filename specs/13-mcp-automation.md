# 13 — CLI Reference Parity, Agent Skills, & MCP Automation (`chip-mcp`)

> **Status:** Implemented (**Phase 36 — Milestones 136–140**; extended in **Phase 37 — Milestones 142–144**, **Phase 38 — Milestones p38-m1–p38-m3**, **Phase 42 — Milestones p42-m3, p42-m5–p42-m6**, **Phase 44 — Milestone p44-m1**, **Phase 46 — Milestones p46-m1–p46-m2**, **Phase 47 — Milestones p47-m1, p47-m3–p47-m4**, **Phase 49 — Milestone p49-m4**, **Phase 50 — Milestones p50-m4, p50-m6**, **Phase 54 — Milestone p54-m4**, **Phase 60 — Milestones p60-m1–p60-m5**, **Phase 61 — Milestone p61-m3**, and **Phase 64 — Milestones p64-m1–p64-m8**). Ships `56` core CAM tools (`65` total with `9` live desktop GUI tools), `7` core + `1` GUI = `8` static resources, `2` resource templates, and `4` guided machinist prompts, verified end-to-end as `chip-bdd`'s fourth behavioral driver (`DriverKind::Mcp`).

---

## 1. Overview & Goals

Phase 36 makes ChipCutter's full UI-agnostic CAM engine and live desktop workspace **first-class, self-documenting, and machine-operable** for both human machinists and AI coding/CAM assistants—with **zero new third-party dependencies**, **loopback-by-default transport security (with mandatory bearer-token authentication for any network bind)**, **workspace path-traversal confinement**, and **automated parity guarantees**:

1. **Website CLI Reference (`docs/cli-reference.html` + `docs/cli-reference.md`, M136):** Deterministic, searchable, `clap`-introspected reference documentation for every `chipcutter` top-level command, nested noun/verb subcommand, argument, flag, default, value enum, environment variable, exit code, and JSON output schema—guarded by a workspace test so documentation never drifts from `Cli::command()`.
2. **Full-Parity CLI Agent Skill (`skills/chipcutter-cli/`, M137):** A portable `SKILL.md` + modular `references/` skill package enabling external AI agents (Antigravity, Claude Code, Codex, Cursor, generic harnesses) to execute every project, CAD/mesh/sketch, setup/WCS/stock, workholding, tool/material/post, strategy, physics-advisor, simulation/metrology, and build workflow via `chipcutter`—guarded by an automated 100% subcommand-coverage parity test.
3. **Standalone Headless MCP Server (`crates/chip-mcp` + `chipcutter mcp`, M138):** A pure-Rust Model Context Protocol (**MCP `2025-03-26`** with **`2024-11-05`** fallback negotiation) JSON-RPC 2.0 server supporting both **`stdio`** and **Streamable HTTP (`127.0.0.1:7842/mcp` by default, configurable `--port` and optional network `--host` requiring a bearer token)** over a shared `McpBackend` trait.
4. **Embedded Opt-In Desktop GUI MCP Server (`chip-gui`, M139):** Embeds the exact same `chip-mcp` protocol core inside `chip-gui` (**always stopped on launch** for security, loopback `127.0.0.1` on configurable default port **`7843`**, with an optional `Network (0.0.0.0)` / `--mcp-host` bind mode strictly gated on a non-empty bearer token, started/stopped explicitly via `Application Settings -> MCP Server`, the bottom status bar MCP pill, or ephemeral `--mcp-port` CLI flags) so an assistant can collaborate live with the open desktop session—inspecting active selections and 3D viewport screenshots, applying atomic Undo-backed edits, running non-blocking background toolpath generation and simulation, and switching cameras/visibility in real time.

---

## 2. Crate Boundary & Zero-Bloat Dependency Strategy

### Workspace Placement
- **`crates/chip-mcp`** sits in **Layer 6 (MCP Protocol & Headless Automation)**, strictly **above** Layer 5/5.5 (`chip-project`, `chip-demos`) and strictly **below** Layer 7 Applications (`chip-cli`, `chip-gui`).
- **UI-Agnostic Invariant:** `chip-mcp` MUST NEVER depend on `egui`, `eframe`, `egui_tiles`, `wgpu` (except optional `gpu-compute = ["chip-sim/gpu-compute", "chip-project/gpu-compute"]`), `chip-cli`, or `chip-gui`.
- **Workspace Lints:** Inherits `unsafe_code = "deny"`, `clippy::unwrap_used = "deny"`, and `clippy::expect_used = "deny"`.

### Zero New Third-Party Dependencies
`chip-mcp` introduces **zero new external crates** to `Cargo.toml` or `Cargo.lock` (preserving spotless `cargo deny check` and fast incremental builds):
- **JSON-RPC 2.0 & Schemas:** Existing workspace `serde` + `serde_json`.
- **Stdio Transport:** Rust `std::io::{BufRead, Write}` newline-delimited UTF-8 JSON-RPC (all tracing/diagnostics routed strictly to `stderr`).
- **Streamable HTTP Transport:** Minimal, hardened pure-Rust HTTP/1.1 server built directly on `std::net::TcpListener` (`~250–350 LOC`) handling `POST /mcp`, `DELETE /mcp`, `GET /mcp` (`405 Method Not Allowed`, `Allow: POST, DELETE` per MCP `2025-03-26` §2.1.2 for request/response servers), and `GET /health` (`200 OK` JSON readiness). Avoids pulling `tokio`, `hyper`, `axum`, or `tiny_http`.
- **Base64 Image Encoding:** Compact pure-Rust RFC 4648 base64 encoder/decoder (`chip_mcp::base64`, ~40 LOC, zero `unsafe`) for returning PNG viewport captures as MCP `image` content blocks.
- **Channel & Token Primitives:** Existing workspace `crossbeam-channel`, `sha2` (256-bit bearer token generation seeded from OS CSPRNG via `std::collections::hash_map::RandomState` + high-res timestamp + process ID), `thiserror`, and `tracing`.

---

## 3. Auto-Generated Website CLI Reference Contract (M136)

### Deterministic Introspection (`crates/chip-cli/src/docgen/`)
- `chip_cli::docgen::extract_cli_schema()` walks `Cli::command()` (`clap::CommandFactory`) recursively in deterministic order and emits a typed `CliSchemaDoc` (`serde::Serialize`):
  - Binary metadata (`name`, `version`, `about`)
  - Every top-level command and nested subcommand path (e.g., `setup set-model-pose`, `tools preset add`, `workholding add-rotary`, `mcp`)
  - Every positional argument and option flag (`id`, `long`, `short`, `value_name`, `required`, `default_values`, `possible_values`, `help`, `action`)
  - Curated metadata catalog: category grouping (`Authoring`, `Analysis & Import`, `Pipeline`, `Libraries & Profiles`, `Automation`), exit codes (`0` success, `1` error / validation / crash / strict-physics failure, `2` CLI usage error), environment variables (`CHIPCUTTER_CONFIG_DIR`, `WGPU_BACKEND`, `RUST_LOG`), representative `--json` output schema snippets, and end-to-end copy-pasteable workflow examples.
- Pure-Rust renderers (`render_cli_reference_html(&CliSchemaDoc)` and `render_cli_reference_markdown(&CliSchemaDoc)`) emit:
  - **`docs/cli-reference.html`**: Jekyll-compatible standalone page (`layout: null`, matching `docs/index.html` header/footer and `docs/assets/site.css` tokens) with client-side live search, category filter pills, collapsible subcommand cards, copyable command snippets, and stable `#cmd-<slug>` anchor links.
  - **`docs/cli-reference.md`**: Clean GitHub-Flavored Markdown companion for offline/repository reading and terminal viewing.
- Regenerated deterministically via `cargo run --locked -p chip-cli --example generate_cli_docs` (no extra release binary added to Flatpak/MSI/DMG installers; no Python dependency required for parity verification).

### Automated Parity Gate
- `crates/chip-cli/tests/cli_docs_parity.rs` verifies on every `cargo test --workspace`:
  1. Every non-hidden command and nested subcommand path in `Cli::command()` appears in both `docs/cli-reference.html` and `docs/cli-reference.md`.
  2. Every public `--long` flag and value enum variant for every subcommand appears in the generated reference.
  3. Re-rendering `docs/cli-reference.html` and `docs/cli-reference.md` in memory matches the checked-in files **byte-for-byte** (zero drift whenever flags or subcommands change, including when `chipcutter mcp` lands in M138).

---

## 4. Full-Parity CLI Agent Skill Contract (M137)

### Directory Structure (`skills/chipcutter-cli/`)
Follows portable agent-skill conventions compatible with Antigravity (`~/.gemini/config/skills/`), `.agents/skills/`, Claude Code, and Codex:
```text
skills/chipcutter-cli/
├── SKILL.md                               # Frontmatter (name, description), safety invariants, routing table, install & workflow discipline
└── references/
    ├── project-and-cad.md                 # project, inspect, import-mesh, import-2d, transform-model, reload-step, bundle, generate-sample-step
    ├── setups-wcs-stock.md                # setup (list..set-target-bodies, set-model-pose, set-stock, set-wcs, set-rotary)
    ├── workholding.md                     # workholding (vise, clamp, spoilboard, plate/pin/plate-clamp, rotary, model, flip-jig, plate-flip-wizard, soft-jaws) & keepout
    ├── tools-materials-posts.md           # tools (CRUD, preset, calc, match-preset, materials, import-fusion), machines, posts, list-posts
    ├── operations-and-strategies.md       # op (CRUD, select, suppress, reorder) & all 18 strategies + sketch (15 subcommands)
    ├── analysis-simulation-build.md       # measure, reach, advisor, generate, validate, simulate, build, mcp
    └── json-schemas-and-recipes.md        # --json output fields, exit codes, CHIPCUTTER_CONFIG_DIR isolation, end-to-end recipes
```

### Skill Safety & Parity Invariants
- `SKILL.md` mandates ChipCutter's CNC safety discipline: always isolate config with `CHIPCUTTER_CONFIG_DIR` / `--config-dir`, inspect with `--json`, validate `Clearance >= Retract >= Feed >= Top >= Bottom`, run `advisor check` + `validate --strict-physics --json`, verify `0 Crashes` / `0 Gouges` / `0 Fixture Collisions` via `simulate` (preferring `--engine tri-dexel` for undercuts, 4th-axis off-axis parts, tilted stock, and multi-setup carryover), and never emit G-code without passing verification.
- `crates/chip-cli/tests/cli_skill_parity.rs` walks `Cli::command()` and asserts that **100% of user-facing `chipcutter` top-level commands and nested noun/verb subcommands** are explicitly documented in `skills/chipcutter-cli/SKILL.md` or `skills/chipcutter-cli/references/*.md`, and that all relative Markdown links inside `skills/chipcutter-cli/` resolve cleanly.

---

## 5. MCP Protocol & Security Architecture (`crates/chip-mcp`)

### Protocol Support
- **JSON-RPC 2.0:** Strict parsing of `jsonrpc: "2.0"`, `id` (`String | Number | Null`), `method`, `params`. Notifications (omitted `id`) produce no JSON-RPC response body (`202 Accepted` over HTTP; no output line over stdio).
- **MCP Lifecycle & Negotiation:**
  - `initialize`: Negotiates `protocolVersion` (`"2025-03-26"` preferred; cleanly accepts `"2024-11-05"`), returns `serverInfo { name, version }`, `capabilities { tools, resources, prompts }`, and concise machinist `instructions`.
  - `notifications/initialized`, `ping`
  - `tools/list`, `tools/call` (returns structured `content` blocks plus `isError: true` for recoverable domain/validation errors instead of JSON-RPC transport failures)
  - `resources/list`, `resources/templates/list`, `resources/read`
  - `prompts/list`, `prompts/get`
- **Standard JSON-RPC Error Codes:** `-32700` Parse error, `-32600` Invalid Request, `-32601` Method not found, `-32602` Invalid params, `-32603` Internal error.

### Transport, Network-Listen, & Sandbox Security Model (Mandatory)
1. **Stopped by Default on Launch in Desktop GUI:** The embedded GUI MCP server (`chip-gui`) **always launches Stopped** (there is no persistent `mcp_enabled` auto-start checkbox; legacy `prefs.toml` files carrying `mcp_enabled = true` load cleanly while keeping the server stopped on launch). Persistent MCP preferences default to **`mcp_bind_host = "127.0.0.1"`** (localhost-only), configurable **`mcp_port = 7843`**, and **`mcp_auth_token = None`** (optional while loopback-only, with 1-click `"Generate Token"` button). No listening socket is opened unless the user explicitly clicks **`Start Server`** in `Application Settings -> MCP Server`, clicks the bottom status bar **MCP** pill, or passes `--mcp-port <port>` / `--mcp-host <addr>`.
2. **Configurable Default Ports & Port-In-Use Diagnostics:** Standalone HTTP (`chipcutter mcp --transport http`) defaults to port **`7842`** (`--port <u16>`) and embedded GUI HTTP defaults to port **`7843`** (`--mcp-port <u16>` and `Settings -> MCP Server` port field). Both ports are fully user-configurable (`0` also supported for OS-assigned ephemeral ports in tests), and `AddrInUse` bind failures emit clear port-in-use diagnostics guiding the user to choose another port or stop the conflicting listener.
3. **Loopback Default & Mandatory Bearer Token for Non-Loopback Binds (`HttpServerConfig::validate()`):** Both standalone HTTP (`--host <addr>`, default `127.0.0.1`) and embedded GUI HTTP (`Settings -> MCP Server` Listen Scope: `Localhost Only (127.0.0.1)` vs. `Network (0.0.0.0)` / custom bind IP, plus `--mcp-host <addr>`, default `127.0.0.1`) default to loopback. **Hard Security Invariant (enforced centrally in `chip-mcp`'s `HttpServerConfig::validate()` AND in GUI/CLI validation):** Binding to ANY non-loopback address (`!ip.is_loopback()`, e.g., `0.0.0.0`, `::`, or a LAN interface IP) **strictly REQUIRES a non-empty bearer token** (`auth_token` / `--token` / `--mcp-token` / `CHIPCUTTER_MCP_TOKEN`). Attempting to start a non-loopback HTTP listener without a non-empty token is rejected before `TcpListener::bind` with a clear error; in the GUI `Settings -> MCP Server` tab, selecting `Network (0.0.0.0)` (or any non-loopback IP) displays an inline warning banner requiring a token, offers a 1-click `"Generate Token Now"` action, and disables **`Start Server`** / **`Apply & Restart`** (refusing to bind) until a non-empty token is present.
4. **Mode-Aware `Host` & `Origin` Defenses:**
   - **Loopback Mode (`ip.is_loopback()`):** Every HTTP request MUST carry a `Host` header whose host portion is `127.0.0.1`, `localhost`, or `[::1]` (with optional `:port`; `403 Forbidden` otherwise — blocks DNS rebinding). If an `Origin` header is present, it MUST have an exact loopback origin (`http://127.0.0.1[:port]`, `http://localhost[:port]`, or `http://[::1][:port]`; e.g., `http://localhost.evil.com` returns `403 Forbidden` — blocks malicious web pages calling local MCP). Bearer token auth is optional in loopback mode (`None` allowed).
   - **Network Mode (`!ip.is_loopback()`):** Every `/mcp` request MUST present a valid `Authorization: Bearer <token>` verified via constant-time comparison (`401 Unauthorized` otherwise). `Host` is checked for valid HTTP syntax rather than restricted to loopback (so LAN clients can connect via IP or hostname), while browser cross-origin `Origin` headers are **still strictly rejected** (`403 Forbidden` whenever a cross-origin `Origin` header is sent). No wildcard `Access-Control-Allow-Origin: *` is ever emitted in either mode.
5. **Constant-Time Bearer Token Auth:** Whenever an auth token is configured (`--token` / `--mcp-token` / `CHIPCUTTER_MCP_TOKEN` / `prefs.mcp_auth_token` — optional on loopback, mandatory on non-loopback), every `/mcp` request MUST present `Authorization: Bearer <token>` verified via constant-time byte comparison; missing or invalid tokens return **`401 Unauthorized`**.
6. **DoS & Resource Bounds:** Cap HTTP headers at `16 KiB`, request body at `16 MiB` (`413 Payload Too Large`), socket read timeout at `30 s`, and bounded concurrency/queue depth (`32` pending requests in GUI bridge, returning `503 Service Unavailable` if saturated).
7. **Workspace Confinement, Pure Mutation Classification, & Standard `readOnlyHint` Annotations:** MCP read-only mode was retired in Phase 61 (`p61-m3`) while preserving every security boundary and protocol annotation: all G-code, backplot, and archive inputs/outputs enforce workspace root path-traversal confinement, `chip-post`'s `validate_safe_output_filename`, and `chip-project`'s zip-slip/external-asset protections; read-only tools advertise standard MCP `ToolAnnotations::read_only_hint = Some(true)`; and `chip_mcp::tool_mutates_project(tool_name, args)` classifies non-mutating actions of mixed tools (`project_models(list)`, `project_swap_machine(dry_run=true)`, `tools_manage(list|inspect)`, etc.) so `chip-gui`'s MCP bridge skips spurious dirty-propagation and Undo snapshots.

---

## 6. Shared `McpBackend` Trait & Complete Tool / Resource / Prompt Catalog

### Trait Boundary (`crates/chip-mcp/src/backend.rs`)
```rust
pub trait McpBackend: Send {
    fn capabilities(&self) -> BackendCapabilities;
    fn list_tools(&self) -> Vec<ToolDefinition>;
    fn call_tool(&mut self, name: &str, args: serde_json::Value) -> Result<CallToolResult, McpError>;
    fn list_resources(&self) -> Vec<ResourceDefinition>;
    fn list_resource_templates(&self) -> Vec<ResourceTemplate>;
    fn read_resource(&mut self, uri: &str) -> Result<ResourceContent, McpError>;
    fn list_prompts(&self) -> Vec<PromptDefinition>;
    fn get_prompt(&self, name: &str, args: serde_json::Value) -> Result<Vec<PromptMessage>, McpError>;
}
```
Both **`HeadlessMcpBackend`** (M138) and **`GuiMcpBackend`** (M139) delegate core CAM domain operations to a shared **`McpSessionExecutor`** operating on `(&mut ProjectDocument, &mut LoadedCadAssets, &mut ToolpathCache, &McpSessionContext)` so schemas, validation, JSON responses, and error diagnostics stay 100% identical across standalone and embedded modes.

### Core CAM Tools (49 Tools — Shared Across Headless & Desktop GUI)
| Domain | Tools | Capabilities |
|---|---|---|
| **Project & Models** | `project_new`, `project_open`, `project_save`, `project_info`, `project_set_properties`, `project_swap_machine`, `project_models` | Create/open/save `.chip.toml`/`.chipz`, inspect summary + `preset_match_summary`, edit name/units/workpiece material (`apply_presets`), swap machines with tool remapping, list/add/remove/transform/reload multi-model STEP/mesh assets (scoped by `model_id`). |
| **CAD, Mesh, Sketch, & Analysis** | `cad_inspect`, `cad_import_mesh`, `cad_import_2d`, `measure`, `reach_analyze`, `sketch_list`, `sketch_manage` | Inspect STEP (incl. multi-body `bodies` array)/STL/OBJ/3MF/DXF/SVG, import meshes/vectors, exact `f64` bore/face/entity measurement, min-R & stickout reach analysis, full parametric 2D sketch & typography CRUD + feature extraction. |
| **Setups, WCS, Stock, & Rotary** | `setup_list`, `setup_inspect`, `setup_manage`, `setup_set_stock`, `setup_set_wcs`, `setup_set_model_pose`, `setup_set_part_pose`, `setup_set_rotary` | Setup CRUD/reorder, post & `target_bodies`, oriented stock (`Setup.stock_transform`), WCS (including `FixtureDatumPin` & probe macro), per-setup rigid model pose (`Setup.model_transform`), per-part placement & include/exclude (`setup_set_part_pose` over `Setup.part_placements`), and 4th-axis rotary config (`X`/`Y`/`Z`). |
| **Workholding & Keep-Outs** | `workholding_list`, `workholding_add`, `workholding_remove`, `workholding_wizard`, `keepout_manage` | Vises (generic & Inception Low Profile), V-blocks, matched machinist parallels, 1-2-3 setup blocks, toe clamps, spoilboards, SMW modular plates/pins/clamps, Carvera Air & Makera Z1 4th-axis rotary modules, imported fixture models, Flip-Jig / Plate-Flip / Soft-Jaw wizards, and shared keep-out regions. |
| **Tools, Materials, Machines, & Posts** | `tools_list`, `tools_manage`, `tools_calc`, `tools_match_preset`, `materials_list`, `machines_manage`, `posts_manage` | Unified Global Tool Library + project tool CRUD, physics preset synthesis (`--derive`), `Auto (Derived)` matching, SFM/chipload/chip-thinning calc, 13 built-in + custom materials, read-only-protected machine & post CRUD/clone/import/export. |
| **Operations** | `op_list`, `op_inspect`, `op_add`, `op_edit`, `op_select`, `op_manage` | Full CRUD across all 18 machining strategies, multi-model geometry/avoid selection binding (`model_id`), tool & `auto` preset assignment, heights/passes/linking/strategy edits, suppress/unsuppress/duplicate/remove/reorder with Rest DAG invalidation. |
| **Advisor, Pipeline, Backplot, Bundles, & Samples** | `advisor_check`, `advisor_fix`, `validate`, `generate`, `simulate`, `verify_gcode`, `build_gcode`, `bundle_manage`, `samples_manage` | Physics machinability diagnostics & 1-click fixes, project/physics validation, parallel DAG toolpath generation (`emit_cl`), Heightmap/Tri-Dexel/Cylindrical 6-rule simulation & metrology, standalone external G-code backplot & 6-rule crash verification (`verify_gcode`, conditionally write-gated only when exporting files), verified G-code posting, `.chipz` pack/unpack, and built-in sample listing/loading. |

### Live Desktop GUI Extension Tools (9 Tools — Exposed Only by `GuiMcpBackend`; 58 Total Tools)
| Tool | Behavior |
|---|---|
| `gui_get_session_state` | Returns active project path, dirty flag, active setup/op/inspector focus, camera pose & projection, visibility toggles, simulation cursor/engine/status, undo/redo depths, and standalone backplot state (`workspace_mode`, `backplot_file`, `backplot_active_line`, `backplot_passed`). |
| `gui_set_camera` | Switches viewport camera to standard presets (`iso`, `top`, `bottom`, `front`, `back`, `right`, `left`, `setup_top`, `sketch`, `fit`) or explicit `(eye_mm, target_mm, orthographic)` coordinates. |
| `gui_set_visibility` | Toggles viewport layers (`toolpaths`, `rapids`, `stock`, `fixtures`, `ghost_part`, `sim_stock`, `sim_cutter`, `sim_heatmap`, `cutting_speed_heatmap`, `finish_heatmap`, `reach_heatmap`, `z_planes`, `grid`). |
| `gui_focus_item` | Focuses Project, Setup (+ tab), Operation (+ tab), Sketch, Model, Fixture, Keep-Out, or Tool in the Project Tree & right Inspector. |
| `gui_capture_viewport` | Renders the live 3D viewport via `render_offscreen_rgba_on_device` (using the active `wgpu` device or headless fallback), encodes PNG + base64, and returns an MCP `Image` (`image/png`) content block alongside camera/dimension metadata. |
| `gui_undo_redo` | Invokes `ChipCutterApp::perform_undo()` or `perform_redo()` and reports the updated history depths. |
| `gui_open_gcode_backplot` | Opens an external `.nc`/`.ngc` file or inline G-code text directly inside the desktop GUI's isolated `WorkspaceMode::GCodeBackplot` session (optional stock, tools, target solid, machine, and engine overrides), awaits background backplot completion, and returns the live verification summary without mutating any open `ProjectDocument`. |
| `gui_select_model` | Selects a specific project `model_id` (and optional STEP `body_index`) in the Project Tree and Model Properties Inspector. |
| `gui_focus_setup_part` | Focuses a specific placed part (`model_id`, optional `body_index`) inside the active Setup's **Setup Parts & Placement** inspector and activates its viewport placement context. |

### Resources, Resource Templates, & Prompts (8 Static Resources, 2 Templates, 4 Prompts)
- **Static Resources (7 core + 1 GUI = 8):** `chipcutter://project/manifest`, `chipcutter://project/summary`, `chipcutter://materials`, `chipcutter://machines`, `chipcutter://posts`, `chipcutter://tools/global`, `chipcutter://samples`, plus `chipcutter://gui/state` *(GUI only)*.
- **Resource Templates (2):** `chipcutter://setup/{setup_id}`, `chipcutter://operation/{setup_id}/{op_id}`.
- **Prompts (4):** `setup-new-part`, `diagnose-machinability`, `verify-and-post`, `two-sided-flip-setup`.

---

## 7. Embedded Desktop GUI Thread-Marshaling Model (M139)

```mermaid
sequenceDiagram
    participant Client as External MCP Client
    participant HTTP as chip-mcp HTTP Thread (default 127.0.0.1:7843)
    participant Chan as Bounded crossbeam Channel + ctx.request_repaint()
    participant UI as ChipCutterApp::ui() (Main egui Thread)
    participant Workers as rayon JobDispatcher / Sim Worker

    Client->>HTTP: POST /mcp (Host + Origin + Bearer Auth verified)
    HTTP->>Chan: Send GuiMcpEnvelope(request, oneshot_tx)
    HTTP->>UI: ctx.request_repaint()
    UI->>Chan: poll_mcp_requests() drains envelope
    alt Fast Read / Mutation / Camera / Capture
        UI->>UI: Undo snapshot + atomic edit + Dirty invalidation + viewport sync
        UI-->>HTTP: oneshot_tx.send(GuiMcpResponse)
    else Heavy Job (generate / simulate / cad_import)
        UI->>Workers: Dispatch existing non-blocking background worker
        UI->>UI: Track pending reply in mcp_pending_jobs (60 FPS UI stays fluid)
        Workers-->>UI: Completion observed in poll_background_jobs()
        UI-->>HTTP: oneshot_tx.send(GuiMcpResponse)
    end
    HTTP-->>Client: 200 OK JSON-RPC 2.0 response
```

### Non-Negotiable GUI Integration Rules
1. **Zero Off-Thread Document Mutation:** `ProjectDocument`, `UndoHistory`, `CadAssetsState`, `SelectionAndPickState`, and `CadCamera` are mutated **exclusively** on the `egui` UI thread inside `ChipCutterApp::poll_mcp_requests()`.
2. **Atomic Undo & Dirty Propagation:** Every mutating MCP tool records a labeled snapshot (`self.history.record_before_edit("MCP: <tool>", None, &self.project)`), marks affected and downstream Rest/carryover operations `Dirty`, and invalidates scene/preview caches—so a human operator can press `Ctrl+Z` immediately to revert any assistant change cleanly.
3. **Zero UI Freeze:** Heavy `generate` and `simulate` calls dispatch through existing `JobDispatcher` and simulation workers rather than blocking the `egui` thread.
4. **Settings Stability & Plain ASCII:** The `MCP Server` section in `Application Settings` (`SettingsSection::McpServer`) uses `ModalShell` + `section_card` + `inspector_grid`, plain ASCII labels/icons only, and preserves `<= 1.0 px` outer-rect stability across 30 consecutive headless frames in both Dark and Light themes.

---

## 8. Phase 37 Extensions (Completed — M142–M144)

1. **Expanded Workholding Tool Parity (`workholding_add` & `workholding_wizard`, M142):**
   - Extends `workholding_add`'s `kind` enum with `"vblock"`, `"parallels"`, and `"block_123"` alongside typed optional parameters (`v_angle_deg`, `axis`, `block_width_mm`, `block_length_mm`, `block_height_mm`, `groove_depth_mm`, `pair_count`, `stock_profile`, `include_bridge_clamp`, `preset`/`parallels_preset`, `clamp_axis`, `height_mm`, `length_mm`, `spacing_mode`, `explicit_span_mm`, `standard`, `orientation`, `layout`, `pair_spacing_mm`, `yaw_deg`).
   - Extends `workholding_add(kind = "vise")` with `vise_preset` (`"generic" | "inception_low_profile"`), `jaw_mode` (`"serrated" | "step_smooth_3mm"`), and `include_vise_body`, and extends `workholding_wizard(wizard = "soft_jaws")` with `bolt_pattern = "inception_low_profile"`.
2. **Built-In Sample URI Resolution & Camera Reset on MCP Load (M143):**
   - `project_save` preserves `builtin://sample/<slug>/<asset>` URIs untouched; `project_open` and `samples_manage(load)` resolve `builtin://` assets transparently in both standalone and GUI modes and trigger `reset_and_fit_isometric_workspace_camera()` in the desktop GUI bridge.
3. **Bottom Status Bar Clickable MCP Toggle (M144):**
   - Exposes a live **MCP Server** toggle pill on the docked `24 px` Bottom Status Bar (`app/status_bar.rs`, `STATUS_BAR_HEIGHT = 24.0`) showing `MCP: Off`, `MCP: 127.0.0.1:<port>`, `MCP: <host>:<port> [Auth]`, or `MCP: Error`.
   - Clicking the pill (`toggle_mcp_server_from_status_bar`) stops a running listener or validates the active `HttpServerConfig` (`prefs.mcp_bind_host`, `prefs.mcp_port`, `prefs.mcp_auth_token`) before starting; if `HttpServerConfig::validate()` rejects the configuration (e.g., `Network (0.0.0.0)` / non-loopback bind without a configured bearer token), the toggle strictly refuses to bind and opens `Application Settings -> MCP Server` (`SettingsSection::McpServer`) so the user can generate or supply a bearer token safely.

---

## 9. Phase 38 Extensions (Completed — p38-m1–p38-m3)

1. **Lock-Isolated Bounded MCP Session Tracking (`chip-mcp/src/transport/sessions.rs`, `transport/http.rs`, `p38-m3`):**
   - Adds `McpSessionRegistry` (`MAX_TRACKED_SESSIONS = 32`, `MAX_REMEMBERED_CLIENTS = 64`, configurable `HttpServerConfig::session_idle_ttl` defaulting to `DEFAULT_SESSION_IDLE_TTL_SECS = 300 s`) behind a dedicated `Arc<Mutex<McpSessionRegistry>>` completely isolated from `Arc<Mutex<McpServer<B>>>`, guaranteeing UI-thread polling of `HttpServerHandle::session_snapshot()` never blocks behind an in-flight `tools/call` waiting on the `egui` thread.
   - Mints per-client opaque `Mcp-Session-Id` (`chipmcp-<24 hex>`) values on `initialize`, tracks per-session `request_count`, `tool_call_count`, and RAII-scoped `in_flight_tool`, honors explicit `DELETE /mcp` session teardown (`204 No Content`, clearing both active and remembered state), evicts expired/least-recently-active sessions deterministically, seamlessly revives idle-expired clients returning with their `Mcp-Session-Id`, auto-attaches pre-restart/unrecognized-ID and stateless client activity (while keeping stateless `ping` probes untracked), and invokes `SessionChangeCallback` (`on_session_change`) to trigger immediate GUI repaints.
   - Strictly sanitizes untrusted `InitializeParams.clientInfo.{name, version}`, `User-Agent` hints, and tool labels to printable ASCII (`0x20..=0x7E`, capped at `64` characters, falling back to `FALLBACK_CLIENT_NAME = "MCP Agent"`). Neither `McpSessionInfo` nor `McpSessionsSnapshot` ever stores or exposes HTTP bearer tokens.
2. **Surface Cutting-Speed & Finish-Estimate `simulate` Output (`chip-mcp`, `p38-m1`):**
   - Extends the core `simulate` tool schema and executor with optional `surface_finish: boolean` (default `false`), emitting structured `surface_finish_report` (`SurfaceFinishReport` + per-operation summaries) alongside existing `error_report` and 6-rule diagnostics without altering metrology or collision counts.
3. **Live GUI Heatmap Visibility Parity (`chip-gui`, `p38-m2`):**
   - Extends `gui_get_session_state` and `gui_set_visibility` with `cutting_speed_heatmap` and `finish_heatmap` boolean keys (mutually exclusive across `sim_heatmap`, `cutting_speed_heatmap`, and `finish_heatmap`, preserving backward-compatible `sim_heatmap` / `heatmap` aliases).

---

## 10. Phase 42 Extensions (Completed — p42-m3, p42-m5–p42-m6)

1. **Multi-Model & Multi-Body Part Placement Parity (`chip-mcp`, `chip-gui`, `p42-m3`):**
   - Generalizes `LoadedCadAssets` inside `chip-mcp` to `part_cads: BTreeMap<String, CadDocument>` backed by `composed_setup_cad(...)`.
   - Extends `project_models` (`list` / `add` / `remove` / `transform` / `reload` scoped by `model_id`), `cad_inspect` (structured `bodies` array for multi-body STEP files), `setup_inspect` (`part_placements` & composed bounds), and `op_select` (`model_id` binding).
   - Adds write-gated core tool **`setup_set_part_pose`** (independent per-Setup `SetupPartPlacement` rigid rotation/translation and `included` toggling) plus live GUI tools **`gui_select_model`** and **`gui_focus_setup_part`**.
2. **Standalone G-Code Backplot MCP Tools & Session State (`chip-mcp`, `chip-gui`, `p42-m5`):**
   - Adds core tool **`verify_gcode`** accepting `gcode_path` or `gcode_text` with optional stock, tool table, reference target CAD/mesh, machine, engine (`tri_dexel` default), resolution, tolerance, and optional `export_stock_stl` / `report_path` outputs. Enforces workspace path confinement and pure mutation classification (`tool_mutates_project("verify_gcode", args)` returns `false` for in-memory verification and `true` when `export_stock_stl` or `report_path` is supplied).
   - Adds live GUI tool **`gui_open_gcode_backplot`** and extends **`chipcutter://gui/state`** (`gui_get_session_state`) with `workspace_mode`, `backplot_file`, `backplot_active_line`, and `backplot_passed` fields.
3. **CLI Reference & Agent Skill Synchronization (`p42-m3`, `p42-m5`–`p42-m6`):**
   - Regenerates `docs/cli-reference.{md,html}` (`26` top-level `chipcutter` subcommands including `verify-gcode` and all multi-model/part-placement subcommands) and updates `skills/chipcutter-cli/references/{project-and-cad,setups-wcs-stock,analysis-simulation-build}.md`, locked in by `cli_docs_parity` and `cli_skill_parity`.

---

## 11. Phase 44 Extensions — 28 Core Schema/Response Parity Fixes & `McpDriver` 4th BDD Backend (Completed — p44-m1)

1. **28 Core MCP Tool Schema & Structured-JSON Response Parity Updates (Zero New Core Tools; `49` Core / `58` GUI Tools Unchanged):**
   - **`simulate` (9 parity items):** Wires `tolerance_mm` and `verify_tabs` into `SimVerificationConfig`; adds optional `initial_stock_from_part`, `smooth_preview`, `probe_rays`, `rotary_u_zones`, and write-gated `cl_bundle_path` request parameters; emits structured `error_report`, `stock_kind`, `tab_verification`, `ray_probes`, `smooth_preview`, `rotary_zone_metrics`, `carried_over_from_setup`, `starting_stock_volume_mm3`, and `cumulative_error_report`.
   - **`setup_inspect` (4 parity items):** Emits structured `wcs_frame`, `rotary_envelope`, `stock_cylinder`, and resolved `probed_pin_datum`.
   - **`setup_set_wcs` (1 grouped item):** Supports `origin_mode: "fixture_pin"` (`fixture_id`, `pin_id`, `z_datum`, `emit_probe_datum_macro`), returning resolved `probed_pin_datum`.
   - **`measure` (1 item):** Replaces debug-string formatting in `"bore"` / `"bores"` / `"faces"` branches with structured `serde_json::to_value(&res)` exact-`f64` measurement payloads.
   - **`project_models` (`reload` & `transform`, 2 items):** `reload` emits per-operation `operation_outcomes[]` and honors `allow_needs_repick: bool`; `transform` accepts non-uniform `scale_xyz: [sx, sy, sz]`.
   - **`workholding_add` & `workholding_wizard` (1 grouped item):** Exposes full parameters and structured JSON reports for `pin`, `plate_clamp`, and `rotary` fixtures plus `plate_flip_wizard`, `flip_jig`, and `soft_jaws` wizards.
   - **10 Additional Single-Field Parity Fixes:** `build_gcode` per-file summary metadata (`path`, `setup_id`, `line_count`, `byte_len`, `header_comments`, `warnings[]`); `reach_analyze` structured `issue_counts` and per-finding flute/stickout/radius requirements; `cad_import_2d` `join_tol_mm`/`svg_dpi` inputs and `available_layers[]`/`canvas_size_mm` outputs; `sketch_manage` `ParamLength` expression strings plus `hershey_mono`/`h_align`/`v_align`; `tools_calc` `feed_mm_min`/`max_thinning_mult` overrides; `tools_manage(import_fusion)` structured `warnings[]`; `op_edit` downstream `invalidated_op_ids[]`; `posts_manage(edit)` `coord_decimals`; `machines_manage(edit)` `travel_x_mm`; and `setup_set_model_pose` (`rot_axis`/`rot_angle_deg`) + `setup_set_stock` (optional `mode` + `stock_translate_mm`).
2. **4th Behavioral Verification Driver (`DriverKind::Mcp` in `crates/chip-bdd/src/driver/mcp/`):**
   - Executes all applicable non-GUI behavioral scenarios (`0` `Not Yet Supported`, `100%` passing) directly in-process via real JSON-RPC 2.0 `McpServer::handle_request` over `HeadlessMcpBackend` with isolated `TempWorkspacePool` project/config roots (zero subprocess spawns, `cfg(test) = false`).
   - Verified alongside `in-process`, `cli`, and `gui` in `.github/workflows/ci.yml`'s 4-driver `bdd-suite` matrix and `scripts/bdd_coverage.py`'s 4-backend `schema_version = 2` LLVM line & branch coverage pipeline, plus dedicated full-surface scenarios in [`behavior/automation/mcp_full_surface_and_resources.feature`](../behavior/automation/mcp_full_surface_and_resources.feature) covering core tool workflows, all static/template resources and guided prompts, workspace-escape + `stdio` transport guarantees, and live desktop GUI MCP tools.

---

## 12. Phase 46 Extensions — Multi-Model Arrangement/Alignment & 2D Group Transform Parity (`51` Core / `60` GUI Tools, `p46-m1`–`p46-m2`)

- **New Core Tools (`+2` -> `51` Core / `60` GUI Tools):** `setup_arrange_parts` (`linear_x` / `linear_y` / `grid_xy`, `gap_mm`, `max_row_width_mm`, `ground_z`, optional `parts[]`) and `setup_align_parts` (`bottoms` / `tops` / `center_x` / `center_y`, `reference_part`, optional `parts[]`).
- **Pose & 2D Group Transform Parity:** Extends `setup_set_model_pose` (`center_xy`, `drop_z0`, `align_top_z0`), `setup_set_part_pose` (`rot_axis`, `rot_angle_deg`, `y_up_to_z_up`, `lay_flat_face`), `cad_import_2d` (`scale`, `fit_width_mm`, `fit_height_mm`, `center_origin`, `rotation_deg`), and `sketch_manage` (`action: "transform"` and `bounding_box_2d` in `action: "inspect"`).

---

## 13. Phase 47 Extensions — Pattern Instancing, Sheet Nesting, Shared Tabs, & Tabbed GUI Session State (`53` Core / `62` GUI Tools, `p47-m1`, `p47-m3`–`p47-m4`)

- **New Core Tools (`+2` -> `53` Core / `62` GUI Tools, `crates/chip-mcp/src/executor/nesting_patterns.rs`):**
  - `setup_pattern_parts` — creates/replaces/clears `Rectangular2D`, `Polar2D`, and `Mirror` part patterns on a Setup and reports generated instance keys and transforms.
  - `setup_nest_sheet` — runs deterministic pure-Rust true-shape 2D sheet nesting (`sheet_width_mm`, `sheet_height_mm`, `border_margin_mm`, `min_spacing_mm`, `tool_diameter_mm`, `grain_rule`, `angle_step_deg`, `allow_mirror`, `sync_stock`, `quantities`) and returns structured `SheetNestReport` (`placed_count`, `requested_count`, `utilization_pct`, `unplaced_overflow`, `shared_tab_pair_count`).
- **Part Pose, Contour2D Shared Tabs, & Tab-Safe GUI Bridge:**
  - Extends `setup_set_part_pose` with `instance_id`, `mirror_x`, and `mirror_y`, and extends `op_configure` with `part_outer_silhouettes`, `shared_tabs`, and `shared_tab_max_gap_mm`.
  - Pins `tab_id` on `PendingMcpJob` in `chip-gui` so background/in-flight live GUI MCP calls never cross-contaminate another workspace tab, and extends `gui_get_session_state` (`chipcutter://gui/state`) with `tabs[]`, `active_tab_id`, and `welcome_view: bool` (reporting `tabs: []` and `welcome_view: true` at `0` open tabs).

---

## 14. Phase 49 Extensions — Tapered Ball & Narrow Engraving Parity in `tools_manage` & `verify_gcode` (`53` Core / `62` GUI Tools, `p49-m4`, `p49-m6`)

- **`tools_manage` (`add`, `edit`, `inspect` — `crates/chip-mcp/src/{catalog/tools_schema.rs, executor/tools_profiles.rs}`):**
  - Accepts `tool_type: "tapered_ball"` (alongside `"chamfer"` / `"engraving"`), `tip_diameter_mm`, `taper_angle_deg`, and `included_angle_deg` (`5°..=170°`), validating `tip_diameter_mm > 0` without clamping invalid zero tips so `Tool::validate()` rejects defective tapered cutters identically to CLI and GUI.
  - Supports optional `machine` scoping on `tools_manage(action: "inspect", scope: "global")` and `tools_list(scope: "global", machine: "<id>")` so Makera Carvera's built-in `T27` (`20°` V-engraving) and `T28` (`5°` tapered ball nose) are directly inspectable via MCP.
- **`verify_gcode` (`crates/chip-mcp/src/executor/backplot.rs`):**
  - Accepts `tapered_ball` and exact `tip_diameter_mm`, `taper_angle_deg`, and `included_angle_deg` in explicit `tools[]` bindings and preserves parsed header tapered-ball / narrow-chamfer metadata in structured `resolved_tools[]` JSON responses.

---

## 15. Phase 50 Extensions — Canonical Cutter/Parser Parity & Backplot Header Observability (`53` Core / `62` GUI Tools, `p50-m4`, `p50-m6`)

- **Canonical Cutter Defaults & Shared Domain Parsers (`crates/chip-mcp/src/executor/{tools_profiles.rs, ops_pipeline.rs, setups_workholding.rs, workholding_helpers.rs, mod.rs}`):**
  - Routes `tools_manage` through `CutterKind::from_slug` and `CutterGeometry::default_for_kind` across all 11 cutter types (eliminating silent `FlatEndmill` fallback on `ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter`) with strict non-positive RPM/feed rejection parity.
  - Routes `op_create` / `op_configure` through `OperationKind::parse_slug` and `StrategyParams::set_stepover` across all 11 stepover strategies (including `Pocket2D::Adaptive` `optimal_load` and explicit error rejection on non-stepover strategies like `DrillBore`).
  - Routes `setup_set_wcs`, `setup_set_stock`, and workholding tools through `BoxAnchor27::parse`, `HeightSpec::parse`, `WorkOffsetSlot::parse`, and `DisplayUnit::parse` (rejecting invalid anchor/slot/height/unit tokens cleanly without silent defaults), extracting `workholding_helpers.rs` to keep `setups_workholding.rs` cleanly below `2,500` LOC.
- **Backplot Header Metadata in `verify_gcode` (`crates/chip-mcp/src/executor/backplot.rs`):**
  - Exposes optional parsed header fields `wcs_origin_hint`, `safe_clearance_z_mm`, and `safe_retract_z_mm` inside `parse_summary` alongside all-11-variant `resolved_tools[]` reconstruction.

---

## 16. Phase 52 Extensions — Segmented STL/Mesh 2.5D Feature Summaries (`53` Core / `62` GUI Tools, `p52-m4`)

- **Enriched CAD Inspection Parity (`crates/chip-mcp/src/executor/project_cad.rs`):**
  - Extends `summarize_cad_doc` (returned by `cad_import_mesh` and `cad_inspect`) with `horizontal_planar_face_count`, `vertical_planar_face_count`, `internal_hole_face_count`, `external_cylinder_face_count`, `loop_count`, `line_edge_count`, `arc_edge_count`, `internal_holes[]`, and `external_cylinders[]` (`face_id`, `diameter_mm`, `center_mm`, `axis`) in exact structural parity with `chipcutter inspect --json`, enabling AI agents to import prismatic STLs, inspect detected 2.5D features, measure entities (`measure`), and bind 2.5D or vertical-face open-pocket selections (`op_select`) directly without converting to STEP.

---

## 17. Phase 53 Extensions — `ProjectSession` Execution & Lifecycle Parity (`53` Core / `62` GUI Tools, `p53-m4`, `p53-m5`)

- **Unified `McpSessionState.session` & Embedded GUI Bridge (`crates/chip-mcp/src/executor/{mod.rs, setups_workholding.rs, ops_pipeline.rs}`, `crates/chip-gui/src/app/mcp_bridge/{dispatch.rs, jobs.rs}`):**
  - Wraps `McpSessionState` around `session: ProjectSession` (with read-only `state.project()`) and routes both standalone `HeadlessMcpBackend` and the desktop GUI MCP bridge through `McpSessionExecutor::execute_tool_in_session(&mut session, ...)`, retiring raw `&mut ProjectDocument` tool execution.
  - Routes all `10` Setup & Operation Lifecycle actions across `setup_manage` (`add`, `duplicate`, `remove`, `reorder`, `rename`), `op_add`, and `op_manage` (`suppress`, `unsuppress`, `duplicate`, `remove`, `reorder`) through `ProjectSession::execute`, automatically closing MCP's `setup_manage("remove")` downstream `carryover_from_setup_id` leak and `setup_manage("rename")` blank-name validation gap with zero MCP tool schema breakage.

---

## 18. Phase 54 Extensions — Measurement & Inspection Tools, Per-Setup Simulation Cache, & `inspect_measure.rs` Extraction (`56` Core / `65` GUI Tools, `p54-m4`)

- **Per-Setup Simulation Cache & Prober Retirement (`crates/chip-mcp/src/executor/{mod.rs, ops_pipeline.rs, sim_parity.rs}`):**
  - Adds a per-setup `sim_results: BTreeMap<String, Arc<SetupSimulationResult>>` cache on `McpSessionState` (and forwards `active_result` from the desktop GUI MCP bridge) so stateless post-simulation `measure(source="simulated_stock", ...)` caliper queries and `QuerySimulationMetrics` projections work interactively after `simulate`, retiring duplicated prober loops from `sim_parity.rs`.
- **Modular Extraction (`crates/chip-mcp/src/executor/inspect_measure.rs`):**
  - Extracts CAD inspection, entity/stock/layout measurement, and new read-only inspection handlers out of `project_cad.rs`, keeping every `chip-mcp` module well below `2,000` LOC.
- **Readout Parity & Three New Read-Only Core Tools (`+3` -> `56` Core / `65` GUI Tools, zero write-gate requirement):**
  - Extends `cad_inspect` (`include_topology`, `expansion_seed_face`), `measure` (single/pair face/edge/vertex/sketch/mesh-point, `source="simulated_stock"` point/ray/tabs/groove/rotary-U-zones, and `source="layout_clearances"`), `setup_inspect`, and `generate` (`ToolpathSummaryReport` parity).
  - Adds **`toolpath_inspect`** (`ProjectQuery::InspectToolpath`), **`sketch_inspect`** (`ProjectQuery::InspectSketch`), and **`tools_inspect`** (`ProjectQuery::InspectToolProfile` with `probe_dz_mm[]`).

---

## 19. Core CAM Editing Command Adoption & Executor Modularization (`56` Core / `65` GUI Tools, `p55-m4`, `p55-m5`)

- **Command-Backed Setup, Keep-Out, Operation, & Advisor Tool Execution (`crates/chip-mcp/src/executor/{keepout_setup_config.rs, op_config_advisor.rs}`):**
  - Extracts `keepout_setup_config.rs` (from `setups_workholding.rs`) and `op_config_advisor.rs` (from `ops_pipeline.rs`), keeping every `chip-mcp` executor module strictly below `1,750` LOC while migrating all `10` Core CAM Editing MCP handlers (`setup_set_wcs`, `setup_set_stock`, `setup_set_rotary`, `setup_manage` post/carryover/pin, `keepout_manage` create/edit/remove/suppress/reorder/promote/detach/link/apply-all, `op_add`, `op_edit`, `op_select`, `op_manage` tabs/materialize-preset, and `advisor_fix`) onto `ProjectSession::execute(ProjectCommand)`.
  - Closes audited MCP parity gaps without changing MCP tool count or breaking existing schemas: transitive downstream carryover invalidation, `RelativeCylinder` and untouched `RelativeBox` offset preservation, automatic `stock_transform` sync, `Simultaneous4Axis` rotary mode, keep-out ID/margin/Rest-invalidation parity, `op_add` duplicate-ID rejection, `op_edit` tool compatibility & material preset matching, `advisor_fix` skipping suppressed operations while reporting `invalidated_op_ids`, and full Undo recording on every live GUI MCP mutation.
- **Zero-Slack Encapsulation Ratchet:** Drops `chip-mcp` `legacy_doc_mut()` from `3 -> 1`, `&mut ProjectDocument` from `34 -> 26`, and total transitional sites from `38 -> 28` (`1`/`0`/`26`/`1`).

---

## 20. Workholding, Placement, Pattern, & Sheet Nesting Command Adoption (`56` Core / `65` GUI Tools, `p56-m4`, `p56-m5`)

- **Command-Backed Workholding, Wizard, Placement, Pattern, & Sheet Nesting Execution (`crates/chip-mcp/src/executor/{setups_workholding.rs, nesting_patterns.rs}`):**
  - Migrates all `9` D4 + D5 MCP tools (`workholding_add`, `workholding_remove`, `workholding_wizard`, `setup_set_model_pose`, `setup_set_part_pose`, `setup_arrange_parts`, `setup_align_parts`, `setup_pattern_parts`, and `setup_nest_sheet`) exclusively onto `ProjectSession::execute_with_context`, zeroing all direct mutation sites in both `setups_workholding.rs` and `nesting_patterns.rs` while keeping MCP tool count unchanged (`56` Core / `65` GUI tools) and schemas 100% backward compatible.
  - Closes audited MCP defects: `plate_clamp` `bolt_diameter_mm` vs `strap_height_mm` mix-up, `workholding_remove` dangling op/keep-out reference cleanup + `FixtureDatumPin` WCS reversion + transitive carryover dirtying, `workholding_add(kind="model")` unique fixture ID collision prevention, wizard auto-tool-picking & globally unique setup/sketch IDs, `setup_set_part_pose` `mirror_x`/`mirror_y` `posed_aabb_for_doc_mirrored` parity, `workholding_add` returning `invalidated_setup_ids`/`invalidated_op_ids`, and single-step atomic Undo recording when invoked through the embedded GUI MCP bridge (`19` command-routed MCP tools in `is_session_command_tool`).
- **Zero-Slack Encapsulation Ratchet:** Drops `chip-mcp` `&mut ProjectDocument` from `26 -> 17` and total transitional sites from `28 -> 19` (`1`/`0`/`17`/`1`), with `0` remaining direct sites in `setups_workholding.rs` and `nesting_patterns.rs`.

---

## 21. Project Properties, Tool Library, Machine Swap, & 2D Sketch Command Adoption (`56` Core / `65` GUI Tools, `p57-m4`, `p57-m5`)

- **Executor Split & Command-Backed Execution (`crates/chip-mcp/src/executor/{project_cad.rs, sketches.rs, tools_profiles.rs}`):**
  - Proactively splits `crates/chip-mcp/src/executor/project_cad.rs` (`1,699` LOC) by extracting `tool_cad_import_2d` and `tool_sketch_manage` into `crates/chip-mcp/src/executor/sketches.rs` (`< 900` LOC), keeping every `chip-mcp` module well below `1,850` LOC while preserving exact **`56` Core / `65` GUI MCP tools** with 100% backward-compatible JSON schemas.
  - Migrates `project_set_properties`, `project_swap_machine`, `tools_manage`, `cad_import_2d` (append mode), and `sketch_manage` onto `ProjectSession::execute_with_context` (passing `tool_library`, `custom_fonts`, `primary_cad`, `cad_docs`, and `project_dir` via `QueryContext`), closing every audited D7/D6 MCP defect: `project_set_properties` invoking `apply_machine_defaults` (preserving 4-axis rotary posts & chuck sync), rejecting blank project names, and re-evaluating sketch expressions on `display_units` changes; `tools_manage` validating duplicate IDs, maintaining deterministic sorted `doc.tools`, protecting V-Carve `clearing_tool_id` on `remove`/`prune_unused`, dirtying referencing/Rest/carryover ops on `edit`/`sync`/`preset`, and unifying `overwrite_existing` sync parity; and `sketch_manage`/`cad_import_2d` passing `custom_fonts`, allocating collision-free IDs, normalizing `Circle::center_xy`, and reporting exact `invalidated_setup_ids`/`invalidated_op_ids`.
- **Embedded GUI Bridge & Zero-Slack Encapsulation Ratchet:** Adds `"project_set_properties"`, `"project_swap_machine"`, `"tools_manage"`, `"sketch_manage"`, and append-mode `"cad_import_2d"` to `is_session_command_tool` (`19 -> 23` command-routed MCP tools + append-mode `cad_import_2d`), trims `propagate_dirty_after_mcp_mutation` from `4 -> 1` (leaving ONLY `"project_models"`), and ratchets `chip-mcp` escape hatches from `19 -> 13` (`1`/`0`/`11`/`1`, **`legacy_doc_mut == 1`**).

---

## 22. CAD Model, Associative Reload, Persistence, & Filtered Generation Lockout (`56` Core / `65` GUI Tools, `p58-m4`, `p58-m5`)

- **Zero Direct Sites Across `chip-mcp` (`0 / 0 / 0 / 0`, Exact `56` Core / `65` GUI Tools):**
  - Migrates `project_new`, `project_save`, `project_models` (`add`/`remove`/`transform`/`update`/`reload`), `cad_import_mesh` (`replace_project` defaulting to `true`, plus append mode `replace_project=false`), `cad_reload`, `cad_import_2d` (new-project mode), `samples_manage(load)`, `generate` (with read-only `GenerationScope`), `simulate`, and `build` onto `ProjectSession`—deleting the final `legacy_doc_mut()` catch-all in `executor/mod.rs` and the duplicate `normalize_project_paths_for_save` helper in `executor/project_cad.rs`.
  - Closes audited MCP defects without changing tool counts (`56` Core / `65` GUI tools) or breaking schemas: `project_new` respects explicit rotary defaults without forcing `BoxAnchor27::CENTER_Z` overrides; `project_save` normalizes cross-directory model, sketch, and custom-font paths via `ProjectSession::save_to_path` without pushing onto Undo history; `project_models(remove)` prunes `part_placements`, `FixtureKind::ImportedModel`, and `part_patterns` uniformly; `project_models(reload)` / `cad_reload` enforce strict `allow_needs_repick=false` zero-mutation rejection; and `generate` / `simulate` / `build` use read-only `GenerationScope` and `ProjectSession::reconcile_runtime_statuses`.
- **Embedded GUI Bridge Final Lockout:** Extends `is_session_command_tool` to `27` command-routed MCP tools (adding `"project_models"`, `"cad_reload"`, and append-mode `"cad_import_mesh"`), treats `cad_import_mesh` with default `replace_project=true` as a project replacement, deletes the `before_snapshot` rollback hack and `"project_models"` blanket-dirty block, and locks `chip-mcp` escape hatches at **`0 / 0 / 0 / 0`**.

---

## 23. Phase 60 Canonical Report DTOs, Fixture Update Parity, & Machine Setup Library Commands (`56` Core / `65` GUI Tools, `p60-m1`–`p60-m5`)

- **Canonical Report DTOs & Cross-Surface Parity (`p60-m2`, `p60-m3`):**
  - Emits canonical `chip_project::reports::{GenerateReportJson, ClExportBundle, BuildSummaryJson, AdvisorFixReportJson, VerifyGcodeReportJson, ProjectSimReportJson}` across Standalone MCP and Embedded GUI MCP (matching CLI byte-for-byte in schema).
  - Adds `action: "update"` (`ProjectCommand::UpdateFixture`) to existing `workholding_add` (preserving **`56` Core / `65` GUI tools**), adds `setup`/`op` filters to `advisor_check`, runs `simulate_all_setups_with_parts` `TriDexel` carryover chains in `build_gcode` when any setup declares `carryover_from_setup_id`, surfaces custom-post provenance warnings, standardizes `Auto` simulation backend default and `FixtureBody::default_imported_model` (`1.0 mm` clearance), and aligns Embedded GUI MCP `simulate` (`all_setups=false`) onto `SimulationMetricsReport` + `ProjectSimReportJson` with strict `from_str_loose` parsing.
  - Fixes GUI MCP bridge housekeeping (`schema.rs` doc `7 -> 9`, removes dead `"cad_reload"`, refreshes `"machines_manage"`/`"posts_manage"`, routes `"verify_gcode"` to `120 s` `HEAVY_UI_TIMEOUT`).
- **Machine Setup / Global Library Command Sessions & Non-Destructive Drift Reporting (`p60-m4`):**
  - Routes global tool library (`tools_manage` global scope), custom machine definitions (`machines_manage`), and custom post profiles (`posts_manage`) through typed `ToolLibrarySession`, `MachineLibrarySession`, and `PostProfileSession` commands with uniform built-in read-only enforcement and `<config_dir>/default.tools.toml` path consistency.
  - Preserves project-local copy semantics on project open/inspect and exposes non-destructive `machine_library_drift` telemetry in project inspection responses when loaded project tools/machine settings diverge from the current global library or machine setup.

---

## 24. Phase 61 MCP Read-Only Mode Removal & Pure Mutation Classification (`56` Core / `65` GUI Tools, `p61-m3`)

- **Complete Read-Only Mode Removal Across All Surfaces (`chip-mcp`, `chip-cli`, `chip-gui`, `chip-bdd`):**
  - Removed `allow_write`, `mcp_read_only`, `require_write_access`, `--allow-write`, GUI Settings `"Read-Only Mode"` checkbox, `McpBridgeState::read_only`, `SERVER_INSTRUCTIONS_READ_ONLY`, and `tool_requires_write` while keeping exact **`56` Core / `65` GUI MCP tools** and backward-compatible `prefs.toml` loading (legacy `mcp_read_only` keys are ignored cleanly).
- **Pure Mutation Classification (`chip_mcp::tool_mutates_project`) & Preserved Security Boundaries:**
  - Replaced `mcp_bridge/dispatch.rs`'s `tool_requires_write` check with pure `chip_mcp::tool_mutates_project(tool_name, args)` so read-only actions of mixed tools (`project_models(list)`, `project_swap_machine(dry_run=true)`, `tools_manage(list|inspect)`, `verify_gcode` without file exports) never trigger spurious dirty-propagation, viewport re-sync, or Undo snapshots.
  - Preserved standard MCP protocol `ToolAnnotations::read_only_hint`, built-in read-only machine/post/tool presets, read-only `ProjectQuery`, and every transport/sandbox security guard (loopback default, mandatory Bearer token for non-loopback binds, `Host`/`Origin` validation, DoS/session caps, workspace path-traversal/zip-slip confinement, and GUI server stopped-by-default on launch).

---

## 25. Phase 64 Portable Profile & Tool Library Schemas, Preamble Divergence Contract, & 5-Kind Workspace Tab State (`56` Core / `65` GUI Tools, `p64-m1`–`p64-m7`)

- **Mutually Exclusive MCP Profile Reference Schemas & Portable `tools_file` Inspection (`crates/chip-mcp/src/{catalog/, executor/}`):**
  - Preserves exact **`56` Core / `65` GUI MCP tools** while extending `project_new`, `project_set_properties`, `project_swap_machine`, `setup_manage`, `build_gcode`, `validate`, `advisor_check`, `verify_gcode`, `machines_manage`, and `posts_manage` with explicit mutually exclusive preset-ID vs. external-file properties (`machine` / `machine_id` vs. `machine_file`; `post` / `post_profile` vs. `post_profile_file`; `default_post_profile` vs. `default_post_profile_file`; `default_post_profile_4axis` vs. `default_post_profile_4axis_file`; and `id` vs. `file`, plus optional `save_file` for standalone `.machine.toml` / `.post.toml` persistence).
  - Passing both paired keys in the same tool call fails immediately with a structured invalid-argument error (zero heuristic path-vs-ID probing), and all external file references enforce workspace path-traversal confinement.
  - `project_info` (`project_summary_json`) emits optional `tools_file` and resolved `linked_tools[]` (`id`, `tool_number`, `name`, `diameter_mm`) via `chip_project::resolve_project_tools` whenever a portable `.tools.toml` file is linked on the project.
- **Machine Preamble/Postamble Overrides & Divergence Confirmation Contract (`machines_manage`):**
  - Supports `program_header_override`, `program_footer_override`, `clear_preamble`, `clear_postamble`, and `gcode_conflict_policy: "keep" | "overwrite"` on `machines_manage(action="edit")`.
  - Switching a machine's linked default post-processor while customized preamble/postamble overrides exist without specifying `gcode_conflict_policy` returns a non-mutating structured `confirmation_required` divergence payload listing the conflicting preamble/postamble lines so callers can confirm `"keep"` or `"overwrite"` explicitly.
- **5-Kind `WorkspaceTab` & Dedicated `[NC]` Backplot Tab Handling (`gui_open_gcode_backplot`, `gui_get_session_state`):**
  - `gui_open_gcode_backplot` opens or focuses a dedicated `TabContent::GCodeBackplot` (`[NC]`) tab inside the unified 5-kind `WorkspaceTab` shell (`CamProject`, `GCodeBackplot`, `MachineDefinition`, `PostProfile`, `ToolLibrary`) without hijacking or mutating any open project, machine, post, or tool-library tab, and `gui_get_session_state` (`chipcutter://gui/state`) reflects active tab kind and dedicated backplot session state cleanly.
