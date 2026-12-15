# Milestone p45-m6 Implementation Plan — `chip-gui` Live MCP Bridge & Offscreen Viewport Capture BDD (Levers A & B)

## Goal

Deliver the two highest-yield, genuinely user-facing `chip-gui` BDD coverage levers of Phase 45—**Lever A** (live embedded desktop GUI–MCP bridge across `crates/chip-gui/src/app/mcp_bridge/*`, ~`2,480` uncovered lines) and **Lever B** (headless offscreen `wgpu` 3D viewport capture across `crates/chip-gui/src/viewport/pipeline.rs`, `scene_builders.rs`, `tool_mesh.rs`, `toolpath_instances.rs`, `sim_gpu_render/*`, and all 7 `viewport/gizmos/*`, ~`4,750` uncovered lines)—lifting `chip-gui` combined BDD line coverage from **`63.53%`** (`38,248 / 60,209` lines) to **`~75.5%`** on the path past `80%`, while untagging **`8` `@gui` scenarios** across `2` new `.feature` files with strict Rule 4/Rule 7 honesty, 10-frame headless `egui` layout stability (`<= 1.0 px` drift), and zero exotic Unicode glyphs.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-45-m6` / `../ChipCutter-wt-p45-m6`
- **Target Coverage Footprint (`v0.44.0` baseline):**
  - `chip-gui`: `38,248 / 60,209` lines (**`63.53%`**, `21,961` uncovered; `9,920` additional lines needed across `p45-m6` + `p45-m7` to reach `>= 80.0%`).
  - **Lever A — Live GUI–MCP Bridge (`crates/chip-gui/src/app/mcp_bridge/`, `3,142` total LOC, est. `~2,480` L lift):**
    - `app/mcp_bridge/mod.rs` (`198` L): `URI_GUI_STATE`, `McpLaunchOverride`, `parse_mcp_launch_override`, `GuiMcpStatus`, `GuiMcpTelemetry`, `GuiMcpActivityEntry`, `format_mcp_client_config_json`
    - `app/mcp_bridge/server.rs` (`432` L): `GuiMcpBackend`, `GuiMcpRuntime`, `start_embedded_mcp_server`, `stop_embedded_mcp_server`, `start_mcp_server_from_prefs`, `start_embedded_mcp_server_with_idle_ttl`, `step_mcp_headless`, `mcp_telemetry_snapshot`
    - `app/mcp_bridge/dispatch.rs` (`415` L): `poll_mcp_requests`, `handle_mcp_resource_on_ui_thread`, `handle_mcp_tool_on_ui_thread`, `exec_core_cam_tool`, `build_mcp_session_context`, `install_mcp_cad_assets`
    - `app/mcp_bridge/gui_tools.rs` (`987` L): `exec_gui_set_camera`, `exec_gui_set_visibility`, `exec_gui_focus_item`, `exec_gui_capture_viewport`, `exec_gui_undo_redo`, `exec_gui_select_model`, `exec_gui_focus_setup_part`, `build_gui_session_state_json`
    - `app/mcp_bridge/jobs.rs` (`586` L): `PendingMcpJob`, `poll_pending_mcp_jobs`, `dispatch_mcp_generate`, `dispatch_mcp_simulate`, `dispatch_gui_open_gcode_backplot`, `build_generate_mcp_response`
    - `app/mcp_bridge/schema.rs` (`293` L): `gui_tool_definitions`, `gui_state_resource_definition`
    - `app/mcp_bridge/helpers.rs` (`231` L): JSON arg parsing, setup/op ID lookup, focus formatting
  - **Lever B — Headless Offscreen `wgpu` Viewport & All 7 Gizmos (`crates/chip-gui/src/viewport/`, est. `~4,750` L lift):**
    - `viewport/pipeline.rs` (`1,411` L): `render_offscreen_on_device`, `render_offscreen_rgba_on_device`, `render_offscreen_rgba_headless`, `render_offscreen_png`
    - `viewport/scene_builders.rs` (`376` L): `compute_fixture_gpu_signature`, `build_fixture_shaded_mesh`, `emit_fixture_wireframe_edges`
    - `viewport/tool_mesh.rs` (`493` L): `SimToolMesh`, `build_cutter_assembly_mesh`
    - `viewport/toolpath_instances.rs` (`180` L): `compute_toolpath_gpu_signature`, `build_toolpath_gpu_instances`
    - `viewport/highlight.rs` (`640` L), `viewport/gpu_types.rs` (`366` L), `viewport/sim_gpu_render/{mod,render_handle}.rs` (`755` L / `2,136` L)
    - All 7 `viewport/gizmos/*` modules (`2,901` L combined):
      - `viewport/gizmos/mod.rs` (`301` L): `build_edge_and_scene_instances`, `emit_circle_ring_edges`, `push_quad_tris`
      - `viewport/gizmos/boundary.rs` (`731` L): `emit_boundary_preview_visuals`
      - `viewport/gizmos/measure_reach.rs` (`326` L): `emit_reach_heatmap_visuals`, `emit_measure_visuals`
      - `viewport/gizmos/part_transform.rs` (`541` L): `PartTransformGizmoState`, `PartGizmoMode`, `GizmoHandle`, `emit_part_transform_gizmo_visuals`
      - `viewport/gizmos/rotary.rs` (`280` L): `emit_rotary_gizmo_visuals`
      - `viewport/gizmos/sketch.rs` (`220` L): `emit_sketch_layer_visuals`, `emit_arc_polyline_edges`
      - `viewport/gizmos/stock_wcs.rs` (`502` L): `emit_stock_visuals`, `emit_z_planes_visuals`, `emit_wcs_triad_visuals`, `emit_chain_arrows_visuals`, `emit_tab_marker_visual`, `emit_probed_pin_datum_visuals`
- **Files:**
  - `crates/chip-gui/src/prefs.rs`, `crates/chip-gui/src/panels/settings.rs`, `crates/chip-gui/src/app/mcp_bridge/{server,dispatch}.rs` — add user-configurable opt-in read-only mode (`mcp_read_only: bool`, default `false`) on the embedded desktop MCP bridge so `GuiMcpBackend` and `build_mcp_session_context()` honor `allow_write: !self.session.prefs.mcp_read_only` and reject mutating core CAM and GUI tools (`gui_undo_redo`, `setup_manage`, `operation_manage`, etc.) when enabled
  - `crates/chip-bdd/src/steps/params/gui_mcp.rs` — add `AutomationServerMode::LocalReadOnly` (`local-read-only`) and one narrow closed-set `StepParam` enum `ViewportCaptureScene` (`part-stock-and-fixtures`, `toolpaths-cutter-and-simulated-stock`, `boundaries-keepouts-reach-and-measure`, `transform-wcs-rotary-and-sketch-guides`)
  - `crates/chip-bdd/src/steps/gui/mcp_bridge_workflows.rs` *(NEW, `<= 2,500` LOC)* — headless HTTP + UI-thread pump step bindings for Lever A driving real `ChipCutterApp::start_embedded_mcp_server` + `step_mcp_headless` + `poll_mcp_requests` over loopback HTTP JSON-RPC (`McpSessionExecutor` + live GUI tools)
  - `crates/chip-bdd/src/steps/gui/viewport_capture.rs` *(NEW, `<= 2,500` LOC)* — headless offscreen `wgpu` capture step bindings for Lever B invoking `exec_gui_capture_viewport` / `render_offscreen_rgba_headless` + PNG decode & non-blank pixel / distinct-region assertions across all 4 visual scenes
  - `crates/chip-bdd/src/steps/gui/{mod,state}.rs` — register new GUI step modules and typed scenario capture structs (`McpBridgeWorkflowCapture`, `ViewportCaptureAudit`)
  - `crates/chip-bdd/src/p45_m6_negative_tests.rs` *(NEW)* — Rule 4 negative assertion unit tests for `ViewportCaptureScene`, `AutomationServerMode::LocalReadOnly`, blank/uniform-frame capture rejection, corrupted PNG rejection, and read-only write-refusal verifier rejection
  - `behavior/gui/gui_mcp_bridge_workflows.feature` — untag `4` `@gui` scenarios
  - `behavior/gui/viewport_capture_and_gizmo_rendering.feature` — untag `4` `@gui` scenarios
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **Zero Macro-Enum Extension:** Never extend `GuiModalKind`, `InspectorTabKind`, `WorkspaceShortcutKind`, `McpToolGroup`, `CliWorkflowKind`, or `OpPassModifier`.
  - **Rule 7 Honesty:** Every Lever A mutation travels over the live loopback HTTP MCP endpoint through `GuiMcpBackend` -> `poll_mcp_requests` on the UI thread (zero direct `app.project_mut()` bypasses). Every Lever B capture runs the production `wgpu` offscreen render pipeline (`render_offscreen_rgba_headless` / `exec_gui_capture_viewport`) and verifies decoded PNG dimensions and non-blank rendered pixel diversity.
  - **10-Frame Layout Stability (`AGENTS.md` §4):** Every desktop workspace frame pumped during Lever A scenarios verifies `<= 1.0 px` outer-rect/status-bar drift across `10` consecutive frames after state settles.
  - **Zero Exotic Unicode Glyphs (`AGENTS.md` §4):** Assert rendered `egui` text shapes contain zero tofu-prone symbols (`☑`, `☐`, `▾`, `▸`, `↳`, `✓`, etc.).
  - **Lavapipe Serialization:** All `wgpu` tests and BDD runs use `WGPU_BACKEND=vulkan` with `-- --test-threads=1` so software Vulkan offscreen devices never contend under parallel threads.
  - **File Hygiene:** Every new or modified `.rs` file stays strictly `<= 2,500` LOC.
  - **Zero Touches to Unrelated Existing `.feature` Files (`behavior/RULES.md` Rule 5):** Only untag `@ignore` in the `2` Phase 45 `.feature` files owned by `p45-m6`.

---

## Proposed Changes

### 1. Desktop MCP Bridge Read-Only Write-Policy Guard (`crates/chip-gui/src/`)
Currently `GuiMcpBackend::capabilities()` (`app/mcp_bridge/server.rs:98`) and `ChipCutterApp::build_mcp_session_context()` (`app/mcp_bridge/dispatch.rs:412`) hardcode `allow_write: true`.
- Add `#[serde(default)] pub mcp_read_only: bool` (default `false`) to `UserPreferences` (`crates/chip-gui/src/prefs.rs`) and expose a clean toggle in `crates/chip-gui/src/panels/settings.rs`.
- Plumb an `Arc<AtomicBool>` (or read-only flag from `UserPreferences`) into `GuiMcpBackend` and `build_mcp_session_context()` so when `mcp_read_only` is enabled:
  - `GuiMcpBackend::capabilities().allow_write` reports `false`.
  - `handle_mcp_tool_on_ui_thread` rejects mutating GUI tools (`gui_undo_redo`, `gui_open_gcode_backplot`, `generate`, `simulate`) and `exec_core_cam_tool` rejects write core CAM tools via `McpSessionContext { allow_write: false, .. }` without mutating `self.project` or pushing an Undo snapshot.
  - Read-only queries (`gui_get_session_state`, `chipcutter://gui/state`, `project_inspect`, `setup_inspect`, `op_inspect`, `gui_capture_viewport`) continue succeeding normally, and `GuiMcpTelemetry` + bottom status bar active-connection badge remain accurate.

### 2. Lever A — Live GUI–MCP Bridge Workflows (`behavior/gui/gui_mcp_bridge_workflows.feature` — `4` `@gui` Scenarios)
Implement `crates/chip-bdd/src/steps/gui/mcp_bridge_workflows.rs` reusing existing clean atomic steps (`Given an open desktop workspace`, `And the local automation server is configured for {mode:AutomationServerMode} mode`, `And the local automation server is running`, `When I connect 1 external automation agent to the running automation server`, `Then the bottom status bar displays 1 active connection`) and adding narrow, literal bridge steps:
1. **Live Inspection & Resources:** Connect an HTTP MCP client to the running `ChipCutterApp` loopback endpoint while a helper thread pumps `step_mcp_headless(&ctx)` + `egui` frames; query `tools/list`, `resources/list`, `resources/read` (`chipcutter://gui/state`, `chipcutter://project/summary`), `gui_get_session_state`, `project_inspect`, `gui_set_camera`, `gui_set_visibility`, `gui_focus_item`, `gui_select_model`, and `gui_focus_setup_part`. Verify returned setup/operation/focus state matches the open document, telemetry records calls, and 10-frame UI layout stays `<= 1.0 px` drift with zero exotic glyphs.
2. **Live Authoring + Undo/Redo:** Over the live HTTP bridge, call core CAM write tools (`setup_manage`, `operation_manage`, `workholding_manage`, `keepout_manage`) on the open project, then invoke `gui_undo_redo` (`undo` then `redo`). Verify `exec_core_cam_tool` creates atomic Undo snapshots, updates `self.project` & viewport sync on the UI thread, and restores exact pre-edit and post-edit counts across Undo/Redo.
3. **Live Async Generation & Stock Simulation:** Over the live HTTP bridge, dispatch `generate` (`dispatch_mcp_generate`) and `simulate` (`dispatch_mcp_simulate`) while pumping headless frames through `poll_pending_mcp_jobs` until both `PendingMcpJob` completions return. Assert non-empty generated toolpath segments and valid simulation metrics returned over JSON-RPC.
4. **Desktop Read-Only Guard & Status Bar Telemetry:** Configure `local-read-only` mode, connect 1 client, issue both a read-only query (`gui_get_session_state` / `project_inspect`) and a write request (`operation_manage` / `gui_undo_redo`). Assert inspection succeeds, the write request returns an explicit read-only refusal leaving `self.project` unchanged, and the bottom status bar displays `1 active connection` with `<= 1.0 px` height stability.

### 3. Lever B — Headless Offscreen `wgpu` Viewport & All 7 Gizmos (`behavior/gui/viewport_capture_and_gizmo_rendering.feature` — `4` `@gui` Scenarios)
Implement `crates/chip-bdd/src/steps/gui/viewport_capture.rs` with closed-set `ViewportCaptureScene` (`kebab-case`) driving `ChipCutterApp::sync_viewport_scene_state()` + `exec_gui_capture_viewport` (calling `render_offscreen_rgba_headless` + `encode_rgba_to_png` under `WGPU_BACKEND=vulkan`):
1. **`part-stock-and-fixtures`:** Load a 3D CAD part, box stock, WCS triad, and enabled vise/clamp fixtures; capture offscreen PNG and verify valid PNG dimensions, non-blank shaded foreground pixel ratio, and distinct color clusters across part/stock/fixture regions (`pipeline.rs`, `scene_builders.rs`, `gizmos/stock_wcs.rs`).
2. **`toolpaths-cutter-and-simulated-stock`:** Generate toolpaths and complete stock simulation (populating `SimViewportVisuals` + active cutter position); capture offscreen PNG and verify cutting-pass instances (`toolpath_instances.rs`), 3D cutter assembly mesh (`tool_mesh.rs`), and simulated stock GPU surface (`sim_gpu_render/{mod,render_handle}.rs`) render non-blank distinct geometry.
3. **`boundaries-keepouts-reach-and-measure`:** Configure an operation machining boundary + manual tab markers, a keep-out volume, reach heatmap analysis, and an active face-to-face viewport measurement; capture offscreen PNG exercising `gizmos/boundary.rs`, `gizmos/measure_reach.rs`, and `gizmos/stock_wcs.rs` (`emit_tab_marker_visual`, `emit_z_planes_visuals`). Verify rendered output differs measurably from a baseline part-only render.
4. **`transform-wcs-rotary-and-sketch-guides`:** Configure a placed part with active `PartTransformGizmoState` (translate & rotate handles), WCS origin + probed pin datum, a 4th-axis rotary setup with chuck/tailstock axis guide, and an active 2D sketch with lines/arcs/circles; capture offscreen PNG exercising `gizmos/part_transform.rs`, `gizmos/rotary.rs`, `gizmos/sketch.rs`, and `gizmos/stock_wcs.rs`. Verify rendered output is valid, non-blank, and differs measurably from the unguided baseline.

### 4. Rule 4 Negative Assertion Tests (`crates/chip-bdd/src/p45_m6_negative_tests.rs`)
Add focused unit tests proving:
- `ViewportCaptureScene::parse` and `AutomationServerMode::parse` accept all registered `kebab-case` tokens and reject malformed/camelCase/unknown tokens.
- The offscreen capture verifier rejects solid-background (blank) RGBA frames, zero-byte/corrupt PNG buffers, and identical-to-baseline captures when overlay guides are expected.
- The read-only bridge verifier rejects scenarios where a write call mutated `ProjectDocument` or returned `ok` under `local-read-only` mode.
- The 10-frame layout stability and ASCII-glyph audit helpers reject `> 1.0 px` drift and exotic tofu glyphs.

---

## BDD Scenarios Planned

Untags **`8` `@gui` scenarios** across **`2` new `.feature` files**:

| Feature File | Scenarios Untagged | Scope Tag | 4-Driver Expectation |
|---|---:|---|---|
| `behavior/gui/gui_mcp_bridge_workflows.feature` | `4` | `@gui` | `InProcess` (`4/4`) & `GUI` (`4/4`) pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |
| `behavior/gui/viewport_capture_and_gizmo_rendering.feature` | `4` | `@gui` | `InProcess` (`4/4`) & `GUI` (`4/4`) pass; `CLI` & `MCP` classify `NotApplicableToDriver` (`0` NYS) |

---

## Verification Plan

1. **Formatting & Lints (Standard + Flatpak Portal):**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
2. **GUI & Negative Unit Tests (Serialized Vulkan/Lavapipe):**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test ui_hygiene_guards --test gui_mcp_e2e -- --test-threads=1`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --lib -- --test-threads=1`
3. **Targeted & Full 4-Driver BDD Execution:**
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=in-process WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=cli WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
   - `CHIP_BDD_DRIVER=mcp WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd --test behavior_scenarios -- --test-threads=1`
4. **Hygiene, Coverage Delta & File-Size Audits:**
   - `cargo run --locked -p chip-bdd --bin bdd-report -- --step-stats`
   - Confirm `chip-gui` combined BDD line coverage rises from `63.53%` to `~75%+` with `0` regressions on any other crate.
   - Confirm every new or modified `.rs` file is strictly `<= 2,500` LOC and zero unrelated existing `.feature` files were edited.
