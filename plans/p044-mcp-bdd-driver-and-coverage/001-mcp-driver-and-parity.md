# Milestone p44-m1 Implementation Plan — Core MCP Tool Schema/Response Parity & `McpDriver` 4th BDD Backend

## Goal

Promote ChipCutter's Model Context Protocol server (`chip-mcp`) into a full, first-class **fourth `chip-bdd` behavioral driver (`DriverKind::Mcp`)** alongside `InProcess`, `CLI`, and `GUI`. First close **`28` targeted schema and structured-JSON response parity gaps** across existing `chip-mcp` core tools (requiring **zero** new core MCP tools) so every non-GUI CAM, CAD, Sketch, Workholding, Simulation, Post, and Backplot BDD operation is faithfully expressible over JSON-RPC 2.0. Then implement `crates/chip-bdd/src/driver/mcp/` mirroring `CliDriver`'s scoped `TempWorkspacePool` over real in-process `McpServer::handle_request` (`HeadlessMcpBackend`), update `DriverKind::ALL`, `bdd-report`, and `.github/workflows/ci.yml`'s `bdd-suite` matrix to `[in-process, cli, gui, mcp]`, and untag all `4` scenarios in `behavior/automation/mcp_full_surface_and_resources.feature` with Rule 4 negative assertion tests.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-44-m1` / `../ChipCutter-wt-p44-m1`
- **Crates & Files:**
  - `crates/chip-mcp/`:
    - `src/catalog/tools_schema.rs` — expose missing schema properties for the `28` parity fixes across existing core tools (`simulate`, `setup_set_wcs`, `project_models`, `workholding_add`, `workholding_wizard`, `cad_import_2d`, `sketch_manage`, `tools_calc`, `posts_manage`, `machines_manage`, `setup_set_model_pose`, `setup_set_stock`).
    - `src/executor/ops_pipeline.rs` — complete `tool_simulate` parameter wiring & rich metrology/carryover/tab/ray/preview/rotary outputs, `build_gcode` file summary metadata, `reach_analyze` issue counts/lengths, and `op_edit` `invalidated_op_ids[]`.
    - `src/executor/setups_workholding.rs` — enrich `tool_setup_inspect` (`wcs_frame`, `rotary_envelope`, `stock_cylinder`, `probed_pin_datum`), extend `setup_set_wcs` (`origin_mode: "fixture_pin"`), complete `workholding_add` (`pin`, `plate_clamp`, `rotary`) & `workholding_wizard` (`plate_flip_wizard`, `flip_jig`, `soft_jaws`), extend `setup_set_model_pose` (`rot_axis`/`rot_angle_deg`) and `setup_set_stock` (optional `mode` + `stock_translate_mm`).
    - `src/executor/project_cad.rs` — structured `serde_json::to_value(&res)` in `measure`, `project_models(reload)` `operation_outcomes[]` + `allow_needs_repick`, `project_models(transform)` `scale_xyz`, `cad_import_2d` `join_tol_mm`/`svg_dpi`/`available_layers`/`canvas_size_mm`, and `sketch_manage` `ParamLength` expr strings + `hershey_mono`/`h_align`/`v_align`.
    - `src/executor/tools_profiles.rs` — `tools_calc` `feed_mm_min`/`max_thinning_mult`, `tools_manage(import_fusion)` `warnings[]`, `posts_manage(edit)` `coord_decimals`, and `machines_manage(edit)` `travel_x_mm`.
    - `tests/` — targeted unit/integration tests covering all `28` parity additions and structured JSON serialization.
  - `crates/chip-bdd/`:
    - `src/driver/mod.rs` — add `DriverKind::Mcp`, expand `DriverKind::ALL` to `[Self::InProcess, Self::Cli, Self::Gui, Self::Mcp]`, wire `as_str()` (`"mcp"`), `FromStr`, `create_driver()`, and `DriverSelection`.
    - `src/driver/mcp/` *(NEW cohesive module directory mirroring `src/driver/cli/`, keeping every file well below `2,500` LOC)*:
      - `mod.rs` — `McpDriver` struct owning `TempWorkspacePool`, helper methods constructing isolated `McpServer<HeadlessMcpBackend>` (`allow_write: true`, per-workspace `config_dir`) and dispatching real JSON-RPC 2.0 `tools/call`, `resources/read`, and `prompts/get` requests via `McpServer::handle_request`.
      - `cad_vector.rs`, `cam_ops.rs`, `sim_post_bundle.rs`, `workholding.rs`, `orientation_workholding.rs`, `analysis_guards.rs`, `mcp_automation.rs`, `json_dto.rs` — domain-grouped `BddDriver` trait method implementations over MCP JSON-RPC calls.
    - `src/bin/bdd_report.rs` — update `--driver` help text, CLI error messages, and terminal/Markdown scoreboard formatting to include `mcp`.
    - `src/steps/setups/fixtures_keepout.rs` (around line 82) — extend disk materialization guard from `world.driver_kind == DriverKind::Cli` to `matches!(world.driver_kind, DriverKind::Cli | DriverKind::Mcp)` so MCP validation finds both part and fixture STEP files cleanly.
    - `src/steps/simulation/standalone_backplot.rs` (around line 354) — add `DriverKind::Mcp` arm in `execute_backplot_through_driver` dispatching through `McpServer::handle_request` (`verify_gcode`).
    - `src/steps/automation/` & `src/steps/params/gui_mcp.rs` — add compact `kebab-case` `StepParam` variants/templates + Rule 4 negative assertion tests for `mcp_full_surface_and_resources.feature`.
  - `behavior/automation/mcp_full_surface_and_resources.feature` — remove `@ignore` tags from all `4` scenarios.
  - `.github/workflows/ci.yml` — update `bdd-suite` matrix `driver: [in-process, cli, gui, mcp]` (do **not** touch the `bdd-coverage` job, which is owned by `p44-m2`).
- **New Dependencies:** None (`0` new crates; `chip-mcp` is already a dependency of `chip-bdd`).
- **Invariants Preserved:**
  - **Zero New Core MCP Tools:** All `28` parity items extend existing core tools cleanly (`49` core / `58` GUI MCP tools remain unchanged, zero tool proliferation).
  - **100% In-Process Execution (`cfg(test) = false`):** `McpDriver` invokes `McpServer::handle_request` directly in-process with zero child subprocesses so `bdd-report --driver mcp` contributes clean, deterministic LLVM coverage counters to `chip-mcp` and all downstream crates.
  - **Strict `Not Applicable` Boundary (`33` N/A out of `240` existing scenarios):** Only the `32` `@gui`-tagged desktop viewport scenarios and the `1` CLI-only `run_cli_build_on_disk` scenario return `not_applicable`; all remaining `207/240` existing scenarios execute end-to-end via MCP with `0` `Not Yet Supported` (`894/894` across all 4 drivers before the `+52` expansion).
  - **Zero Rule 5 Edits:** None of the `83` pre-existing `.feature` files are modified.
  - **File Size Hygiene:** Every new and edited `.rs` file stays well below `2,500` LOC.

---

## Proposed Changes

### 1. Core MCP Tool Schema & Structured-Response Parity (`crates/chip-mcp`)

Close all **`28` targeted parity gaps** across existing core MCP tools while preserving 100% backward compatibility for existing callers:

1. **`simulate` (`src/executor/ops_pipeline.rs:658-851` & `src/catalog/tools_schema.rs:767-785` — 9 parity items):**
   - Wire already-declared schema options `tolerance_mm` (`tools_schema.rs:775`) and `verify_tabs` (`tools_schema.rs:779`) into `SimVerificationConfig` / simulation execution.
   - Add optional request parameters:
     - `initial_stock_from_part` (`boolean` / stock-carryover seed selector)
     - `smooth_preview` (`boolean`)
     - `probe_rays` (array of `{ origin: [x,y,z], dir: [dx,dy,dz] }` ray probes against final simulated stock)
     - `rotary_u_zones` (array of `{ u_min_mm, u_max_mm }` axial window probes for cylindrical rotary metrology)
     - `cl_bundle_path` (optional workspace-scoped path to write/read CL-data bundle alongside simulation, write-gated)
   - Emit structured result fields on single-setup and multi-setup responses:
     - `error_report` (full `StockErrorReport` JSON when target CAD is evaluated)
     - `stock_kind` (`"heightmap"` | `"tri_dexel"` | `"cylindrical"`)
     - `tab_verification` (per-tab intact/severed bridge report when `verify_tabs: true`)
     - `ray_probes` (per-ray hit distance / surface normal / miss results when `probe_rays` supplied)
     - `smooth_preview` (creased preview mesh vertex/triangle counts & bounds when `smooth_preview: true`)
     - `rotary_zone_metrics` (per-U-zone excess/gouge/coverage summary when `rotary_u_zones` supplied)
     - `carried_over_from_setup`, `starting_stock_volume_mm3`, and `cumulative_error_report` on multi-setup carryover runs.
2. **`setup_inspect` (`src/executor/setups_workholding.rs:57-138` — 4 parity items):**
   - Emit structured `wcs_frame` (`origin_mm`, `x_axis`, `y_axis`, `z_axis`), `rotary_envelope` (when rotary mode is active), `stock_cylinder` (radius/length/axis when stock is cylindrical), and `probed_pin_datum` (resolved `ProbedPinDatumSummary` when WCS origin uses a fixture pin).
3. **`setup_set_wcs` (`src/executor/setups_workholding.rs` & `tools_schema.rs` — 1 grouped parity item):**
   - Support `origin_mode: "fixture_pin"` accepting `fixture_id`, `pin_id`, `z_datum` (`"top_of_plate"` | `"top_of_part"` | `"bottom_of_part"` | `"top_of_pin"`), and `emit_probe_datum_macro` (`bool`), updating `Setup.wcs_origin` cleanly and returning the resolved `probed_pin_datum`.
4. **`measure` (`src/executor/project_cad.rs:1047-1089` — 1 parity item):**
   - Replace `format!("{res:?}")` debug strings in `"bore"` and `"bores" | "faces"` branches with structured `serde_json::to_value(&res)` (preserving a non-breaking structured `measurement` object with exact `f64` diameter, center-to-center distance, perpendicular/parallel face distance, angle, and axes).
5. **`project_models(reload)` (`src/executor/project_cad.rs` & `tools_schema.rs` — 1 parity item):**
   - Emit `operation_outcomes[]` (per-operation binding resolution status: `bound`, `remapped`, `needs_repick`) and accept optional `allow_needs_repick: bool` so reload workflows can inspect partial rebinding cleanly without hard failure when requested.
6. **`workholding_add` & `workholding_wizard` (`src/executor/setups_workholding.rs` & `tools_schema.rs` — 1 grouped parity item):**
   - Expose full parameters and structured report JSON for:
     - `workholding_add`: `pin` (`FixturePlatePin` grid coord, diameter, protrusion), `plate_clamp` (`FixturePlateClamp` grid coord, orientation, jaw height), and `rotary` (`RotaryFixturePreset`, `RotaryChuckKind`, `RotaryJawOrientation`).
     - `workholding_wizard`: `plate_flip_wizard` (`FixturePlateWorkflowConfig`), `flip_jig` (`FlipJigConfig`), and `soft_jaws` (`SoftJawConfig`), returning structured `plan` / `created_setup_id` / `warnings[]` JSON.
7. **Remaining 11 Single-Field Parity Fixes:**
   1. `build_gcode` (`ops_pipeline.rs`): include per-file summary metadata (`path`, `setup_id`, `line_count`, `byte_len`, `header_comments`, `warnings[]`).
   2. `reach_analyze` (`ops_pipeline.rs`): emit explicit `issue_counts` (`by_kind`, `total`) and per-finding `required_flute_mm` / `required_stickout_mm` / `min_corner_radius_mm`.
   3. `cad_import_2d` (`project_cad.rs`): accept `join_tol_mm` and `svg_dpi`, and emit `available_layers[]` and `canvas_size_mm`.
   4. `sketch_manage` (`project_cad.rs`): accept `ParamLength` expression strings (e.g., `"width / 2"`) alongside raw numbers, plus typography fields `hershey_mono`, `h_align`, and `v_align`.
   5. `project_models(transform)` (`project_cad.rs`): accept non-uniform `scale_xyz: [sx, sy, sz]` in addition to uniform `scale`.
   6. `tools_calc` (`tools_profiles.rs`): accept `feed_mm_min` and `max_thinning_mult` overrides for chip-thinning/engagement calculations.
   7. `tools_manage(import_fusion)` (`tools_profiles.rs`): include structured `warnings[]` array from `FusionImportReport`.
   8. `op_edit` (`ops_pipeline.rs`): emit `invalidated_op_ids[]` listing downstream DAG operations invalidated by the edit.
   9. `posts_manage(edit)` (`tools_profiles.rs`): accept and persist `coord_decimals`.
   10. `machines_manage(edit)` (`tools_profiles.rs`): accept and persist `travel_x_mm` (alongside existing Y/Z/spindle fields).
   11. `setup_set_model_pose` & `setup_set_stock` (`setups_workholding.rs`): accept axis-angle `rot_axis` + `rot_angle_deg` on `setup_set_model_pose`, and allow optional `mode` (defaulting to existing stock mode) plus `stock_translate_mm: [dx, dy, dz]` on `setup_set_stock`.

### 2. `DriverKind::Mcp` & `McpDriver` 4th BDD Backend (`crates/chip-bdd`)

- **`DriverKind` & Runner Wiring (`src/driver/mod.rs`, `src/bin/bdd_report.rs`):**
  - Add `DriverKind::Mcp` variant (`as_str() => "mcp"`, `FromStr` accepts `"mcp"`).
  - Expand `DriverKind::ALL: [Self; 4] = [Self::InProcess, Self::Cli, Self::Gui, Self::Mcp]`.
  - Update `bdd-report` CLI parser, `--help` usage text, and scoreboard output so `--driver mcp` and `--driver all` execute and report all 4 drivers cleanly.
- **`McpDriver` Architecture (`src/driver/mcp/`):**
  - Mirror `CliDriver`'s proven workspace isolation pattern:
    - Hold a `TempWorkspacePool` creating private per-invocation workspace directories containing materialized `.chip.toml` projects, primary/multi-model CAD/mesh files (`extra_model_files`), and isolated `config_dir` subdirectories (never touching host user config).
    - Construct `McpServer::new(HeadlessMcpBackend::new(HeadlessMcpConfig { initial_project, config_dir, allow_write: true }))`, send JSON-RPC 2.0 `initialize` + `notifications/initialized`, and invoke `tools/call` (plus `resources/read` and `prompts/get` where applicable) via `McpServer::handle_request`.
    - Parse structured JSON tool results (decoding `result.content[0].text` and handling `isError: true` cleanly as `StepError::Execution` or expected domain errors such as `CamError` / `PostError` / `CadError` / `FusionImportError`).
    - Sync mutated `ProjectDocument` state back from the persisted workspace `.chip.toml` (or `project_save` / `chipcutter://project/manifest`) identically to `CliDriver`.
  - Decompose cleanly across cohesive submodules (`mod.rs`, `cad_vector.rs`, `cam_ops.rs`, `sim_post_bundle.rs`, `workholding.rs`, `orientation_workholding.rs`, `analysis_guards.rs`, `mcp_automation.rs`, `json_dto.rs`), keeping every file compact and below `2,500` LOC.
  - **Exact `Not Applicable` Policy (`33` of `240` existing scenarios):**
    - `@gui` scenarios (`32` scenarios) return `not_applicable` automatically via driver tag gating (same as `CliDriver`).
    - `run_cli_build_on_disk` (`1` scenario explicitly testing `chipcutter build` CLI flags/exit behavior) returns `not_applicable` on `McpDriver`.
    - Every other `BddDriver` method (`207/240` existing scenarios) executes through real `McpServer::handle_request` with **`0` `Not Yet Supported`**.
- **Step-Level Driver Hooks:**
  - `src/steps/setups/fixtures_keepout.rs:82`: materialize both part and `tombstone_fixture.step` when `matches!(world.driver_kind, DriverKind::Cli | DriverKind::Mcp)` so subsequent `validate` calls via MCP resolve all referenced fixture files on disk.
  - `src/steps/simulation/standalone_backplot.rs:354`: add `DriverKind::Mcp` branch invoking `verify_gcode` through `McpServer::handle_request` (writing temp `.nc` + optional reference `.stl` inside a scoped workspace dir, passing workspace-relative paths, and decoding `BackplotRunObservation` directly from the structured JSON response).

### 3. CI Matrix Update (`.github/workflows/ci.yml`)

- Update `bdd-suite.strategy.matrix.driver` from `[in-process, cli, gui]` to `[in-process, cli, gui, mcp]` so every PR and push verifies full 4-driver parity across Linux, Windows, and macOS.

### 4. Full MCP Surface BDD Scenarios & Rule 4 Negative Tests (`behavior/automation/mcp_full_surface_and_resources.feature`)

- Wire compact `kebab-case` `StepParam` variants and templates covering:
  1. **Remaining 8 Core Tools:** end-to-end invocation of core tools not yet directly hit by domain scenarios (`project_info`, `project_new`, `project_save`, `setup_list`, `op_list`, `op_delete`, `keepout_manage`, `sample_open` / `tools_list` / `materials_list` as verified against the catalog).
  2. **All 9 Resources (`7` static + `2` parameterized templates) & All 4 Prompts:** `resources/list`, `resources/templates/list`, `resources/read` across `chipcutter://project/manifest`, `chipcutter://project/summary`, `chipcutter://materials`, `chipcutter://machines`, `chipcutter://posts`, `chipcutter://tools/global`, `chipcutter://samples`, `chipcutter://setup/{setup_id}`, `chipcutter://operation/{setup_id}/{op_id}`, and `prompts/list` + `prompts/get` across `setup-new-part`, `diagnose-machinability`, `verify-and-post`, `two-sided-flip-setup`.
  3. **Security, Default Read-Only Mode, & `stdio` Transport:** verify standalone `HeadlessMcpConfig { allow_write: false }` rejects write-gated tools (`project_save`, `build_gcode`, `op_edit`, `verify_gcode` with `report_path`) with explicit read-only errors, verify `../` / symlink workspace-escape paths are rejected across file-accepting tools, and exercise framed newline-delimited JSON-RPC over the real `stdio` transport loop.
  4. **4 Live GUI MCP Tools (`@gui`):** exercise the live embedded GUI MCP tools (`gui_select_model`, `gui_focus_setup_part`, `gui_open_gcode_backplot`, viewport camera/capture & `chipcutter://gui/state`) inside headless `ChipCutterApp`.
- Add Rule 4 negative unit tests in `crates/chip-bdd` proving each new `Then` assertion fails if a resource URI is missing, a prompt renders empty messages, a write tool succeeds in read-only mode, a workspace-escape path is accepted, or a live GUI MCP tool returns stale state.
- Remove `@ignore` from all `4` scenarios in `behavior/automation/mcp_full_surface_and_resources.feature`.

---

## BDD Scenarios Planned

- **Untagged in `p44-m1` (`+4` Active scenarios → `244` Active across `84` `.feature` files; `48` `@ignore` remaining across `12` files):**
  - `behavior/automation/mcp_full_surface_and_resources.feature` (`4` scenarios) — covering the remaining 8 core MCP tools, all 9 resources + 4 prompts, default read-only + `stdio` transport + workspace-escape rejection, and the 4 live GUI MCP tools.

---

## Verification Plan

1. **MCP Unit & Integration Suite:**
   - `cargo test --locked -p chip-mcp`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test gui_mcp_e2e`
2. **4-Driver BDD Suite & Meta-Audits:**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver mcp --fail-on-unsupported`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported` (confirm `0` NYS across `in-process`, `cli`, `gui`, `mcp`)
3. **Template & Reuse Parity:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
4. **Lint, Format, & Dependency Hygiene:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
