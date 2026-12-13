# Milestone p42-m5 Implementation Plan — Standalone G-Code Backplot Across CLI, MCP, Desktop GUI, & BDD Parity

## Goal

Expose ChipCutter's standalone G-code backplot & 6-rule Tri-Dexel verification engine (`p42-m4`) uniformly across the headless CLI (`chipcutter verify-gcode`), shared MCP + Live GUI MCP (`verify_gcode` and `gui_open_gcode_backplot`), and an isolated desktop GUI Backplot workspace mode (`WorkspaceMode::GCodeBackplot`) with click-line-to-scrub `[G-Code Preview]` and line-linked `[Diagnostics]`, then wire and untag all `7` scenarios in `behavior/simulation/standalone_gcode_backplot.feature` across `InProcess`, `CLI`, and `GUI` (`240` Active scenarios, `0` `@ignore`).

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m5` / `../ChipCutter-wt-p42-m5`
- **Crates & Files:**
  - `crates/chip-cli/`:
    - `Cargo.toml` — add `chip-gcode.workspace = true` (if direct parse-option types are referenced alongside `chip-project::backplot`).
    - `src/cli.rs` — add boxed `Commands::VerifyGcode(Box<VerifyGcodeArgs>)` preserving Windows `768 KiB` stack ceiling (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`).
    - `src/commands/verify_gcode.rs` + `src/commands/mod.rs` — `#[inline(never)]` command handler parsing tool specs, stock flags, target CAD, machine definition, tolerances, STL/report export, and JSON/human output with deterministic exit codes.
    - `src/main.rs` — extend `cli_parser_fits_inside_small_windows_stack` with `verify-gcode` argument coverage.
    - `tests/` — add `verify-gcode` CLI end-to-end integration tests (pass, crash fail, `--strict` warning fail, `--target` gouge, `--json` schema, `--export-stock-stl`).
  - `crates/chip-mcp/`:
    - `src/catalog/` — register `verify_gcode` tool definition, input JSON schema, and conditional write-gating metadata (read-only by default; requires write access only when `report_path` or `export_stock_stl` is supplied).
    - `src/executor/` — implement `verify_gcode` handler calling `chip_project::run_gcode_backplot` with workspace-scoped path enforcement (`gcode_path` or inline `gcode_text`) and deterministic JSON output.
    - `tests/mcp_suite.rs` / `tests/mcp_e2e.rs` — add MCP tests covering `verify_gcode` pass/fail, inline `gcode_text`, workspace path confinement, read-only vs. write-gated export paths, and `source_line`/`source_gcode` JSON fields.
  - `crates/chip-gui/`:
    - `src/app/backplot.rs` *(new module)* + `src/app/mod.rs` — introduce `WorkspaceMode::CamProject` vs. `WorkspaceMode::GCodeBackplot` with `BackplotSessionState`, non-blocking background parse + Tri-Dexel verification worker with `Arc<AtomicBool>` cancellation token, `"Backplot Mode: <file>"` banner + `"Return to Project"` action, and `open_any_path` dispatch for `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc`.
    - `src/app/menu.rs` (or menu/toolbar/command-palette wiring), `src/panels/command_palette.rs`, `src/panels/welcome_gallery.rs` — add entry points (`File -> Open G-Code for Backplot & Verification...`, `Simulate` menu, `Ctrl+K` Command Palette, Welcome Screen quick action, drag-and-drop).
    - `src/panels/backplot_inspector.rs` *(new panel)* — Backplot Configuration inspector (detected dialect/units/WCS/rotary summary, editable per-`T#` Tool Table with library picker & fallback warning badge, Stock config Auto-Fit/Box/Cylinder, optional Reference Target CAD loader for Rule 2 & Error Heatmap, Machine selector, verification tolerances, and `Re-Verify` action).
    - `src/panels/gcode_preview.rs` — live active-line highlight synced to `ScrubSnapshot.source_line`, error/warning gutter badges using ASCII/vector icons (zero exotic Unicode glyphs), and **click-line-to-scrub** jumping the 3D cutter & Tri-Dexel stock to that block's timestamp.
    - `src/panels/diagnostics.rs` & `src/app/mod.rs::jump_to_sim_diagnostic` — display `Line N` + G-code snippet on backplot diagnostics; clicking `[Jump to Move]` focuses the 3D camera, scrubs the timeline, and scrolls/highlights `[G-Code Preview]` to that exact line.
    - `src/app/mcp_bridge/gui_tools.rs` (and MCP bridge catalog registration) — add `gui_open_gcode_backplot` live GUI tool and extend `build_gui_session_state_json` with `workspace_mode`, `backplot_file`, `active_gcode_line`, and `backplot_passed`.
    - `tests/ui_hygiene_guards.rs`, `tests/workspace_polish.rs`, `tests/gui_mcp_e2e.rs` — add 10-frame headless `egui` layout stability tests (`<= 1.0 px` drift) for the Backplot inspector & preview panes, zero-exotic-Unicode guard coverage, and live GUI MCP `gui_open_gcode_backplot` E2E test.
  - `crates/chip-bdd/` & `behavior/simulation/standalone_gcode_backplot.feature`:
    - Wire `InProcess`, `CLI`, and `GUI` step bindings + Rule 4 negative assertion tests for standalone G-code backplot.
    - Remove `@ignore` tags from all `7` scenarios in `behavior/simulation/standalone_gcode_backplot.feature`.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Opening an external G-code file in `WorkspaceMode::GCodeBackplot` **never** mutates, dirties, or drops an open `ProjectDocument` or its `UndoHistory`.
  - Zero synchronous parsing or Tri-Dexel simulation on the `egui` UI thread (`AGENTS.md` §2).
  - Zero exotic Unicode glyphs in any new or updated GUI panel (`AGENTS.md` §4); use `widgets::paint_icon` / `IconKind` or plain ASCII badges (`[!]`, `[WARN]`).
  - Windows `768 KiB` CLI stack budget preserved (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`).
  - Existing `79` pre-existing `.feature` files remain completely untouched (`behavior/RULES.md` Rule 5).

---

## Proposed Changes

### 1. Headless CLI Subcommand (`chipcutter verify-gcode`)
- **Clap Schema (`crates/chip-cli/src/cli.rs`):**
  - Add `Commands::VerifyGcode(Box<VerifyGcodeArgs>)` exposing:
    ```text
    chipcutter verify-gcode <file>
      [--tool <T#=spec>...]
      [--tool-library <path>]
      [--stock-box <x,y,z> | --stock-bounds <minx,miny,minz,maxx,maxy,maxz> | --stock-cyl <dia,len> | --stock-auto]
      [--target <model>]
      [--machine <id|.machine.toml>]
      [--engine tri-dexel|heightmap]
      [--backend auto|gpu|cpu]
      [--resolution standard|fine|ultra]
      [--gouge-tol <mm>]
      [--rapid-tol <mm>]
      [--arc-ijk incremental|absolute]
      [--units-fallback mm|in]
      [--export-stock-stl <path>]
      [--strict]
      [--json]
      [--report <path>]
    ```
  - Default `--engine` to `tri-dexel`, `--backend` to `auto`, `--resolution` to `standard`, `--arc-ijk` to `incremental`, and `--units-fallback` to `mm`.
- **Execution & Exit Codes (`crates/chip-cli/src/commands/verify_gcode.rs`):**
  - Implement `#[inline(never)] pub fn run_verify_gcode(args: &VerifyGcodeArgs) -> Result<ExitCode, CliError>`:
    - Parse `--tool <T#=spec>` entries (supporting concise specs such as `T1=flat:6` / `T2=ball:3:flute=12:stickout=25` / diameter shorthand) into `BTreeMap<u32, BackplotToolBinding>`, load optional `--tool-library`, optional `--target` CAD (`chip_cad::load_model_bytes_cad_doc`), and optional `--machine` definition.
    - Invoke `chip_project::run_gcode_backplot(&request)`.
    - Optionally export final simulated stock mesh via `--export-stock-stl <path>` and/or write deterministic JSON report to `--report <path>`.
    - Print human-readable diagnostic summary (including `Line N:` + G-code snippet for every parse/sim error and warning) or deterministic `--json` payload.
    - Exit `0` when passed (`0` parse errors, `0` critical sim errors, and under `--strict` also `0` parse/sim/machine warnings); exit non-zero otherwise.

### 2. Shared MCP Tool (`verify_gcode`) & Live GUI MCP Extensions
- **Shared Core MCP Tool (`crates/chip-mcp/src/catalog/`, `crates/chip-mcp/src/executor/`):**
  - Register `verify_gcode` in `core_tool_definitions` accepting:
    - Either `gcode_path` (validated strictly inside the workspace root against traversal) or inline `gcode_text` (mutually exclusive; reject when both or neither are given).
    - Optional `tools`, `stock`, `target_path` (workspace-scoped), `machine`, `engine` (default `"tri-dexel"`), `resolution`, `backend`, `gouge_tol_mm`, `rapid_crash_tol_mm`, `strict`, `report_path`, `export_stock_stl`.
  - **Conditional Write Gate:** Read-only MCP sessions can run `verify_gcode` freely for verification; if `report_path` or `export_stock_stl` is present, enforce `require_write_access` and workspace path confinement before writing any file.
  - Return deterministic JSON containing `passed`, `parse_summary` (dialect/units/WCS/rotary/tool sections/segment counts), `parse_diagnostics` (with `line`, `severity`, `kind`, `message`, `raw_line`), `resolved_tools`, `timeline` (cycle time & distances), `diagnostics` (each carrying `severity`, `kind`, `source_line`, `source_gcode`, `location_wcs`, `max_excess_mm`, `message`), and `error_report` (when `target_path` is provided).
- **Live Desktop GUI MCP Extensions (`crates/chip-gui/src/app/mcp_bridge/gui_tools.rs`):**
  - Add `gui_open_gcode_backplot` accepting `gcode_path` (or inline `gcode_text`), optional `tools`, `stock`, `target_path`, `engine`, and `wait_for_completion` (default `true` for deterministic automation), switching the live desktop viewport into `WorkspaceMode::GCodeBackplot` and returning the active backplot summary.
  - Extend `build_gui_session_state_json` (backing `chipcutter://gui/state`) with top-level backplot fields:
    - `workspace_mode`: `"cam_project"` | `"gcode_backplot"`
    - `backplot_file`: `Option<String>`
    - `active_gcode_line`: `Option<usize>`
    - `backplot_passed`: `Option<bool>`

### 3. Desktop GUI Standalone G-Code Backplot Mode (`crates/chip-gui`)
- **Isolated Workspace Mode (`WorkspaceMode::CamProject` vs. `WorkspaceMode::GCodeBackplot`):**
  - Store all backplot state in a dedicated `BackplotSessionState` (`file_path`, `raw_lines`, `request_config`, `last_report`, `worker_handle`, `cancel_token`, `selected_target_cad`, `scroll_to_line_request`, `active_line`).
  - Entering `GCodeBackplot` leaves `self.project`, `self.history`, `self.toolpath_cache`, and `self.session.project_file_path` completely untouched.
  - Render a clear top-bar / callout banner `"Backplot Mode: <filename>"` (with pass/fail status pill and warning count) alongside a prominent `"Return to Project"` button that cleanly restores `WorkspaceMode::CamProject` and cancels any in-flight backplot worker.
- **Entry Points:**
  - `File -> Open G-Code for Backplot & Verification...` (filtered to `.nc`, `.ngc`, `.tap`, `.gcode`, `.cnc`).
  - `Simulate -> Verify External G-Code...` menu item.
  - `Ctrl+K` Command Palette action (`"Open G-Code for Backplot & Verification"`).
  - Welcome Screen quick action button (`"Backplot / Verify G-Code"`).
  - Drag-and-drop and `ChipCutterApp::open_any_path` extension dispatch recognizing `.nc`, `.ngc`, `.tap`, `.gcode`, `.cnc` and opening directly in `WorkspaceMode::GCodeBackplot`.
- **Non-Blocking Background Worker:**
  - Dispatch `run_gcode_backplot` onto a background worker thread with an `Arc<AtomicBool>` cancellation token and `egui::Context::request_repaint()` wakeup on completion. Editing tool/stock/target settings and clicking `Re-Verify` cancels any stale job cleanly before spawning the new run.
- **Backplot Configuration Inspector (`crates/chip-gui/src/panels/backplot_inspector.rs`):**
  - Displays detected dialect/units (`G20`/`G21`), initial WCS (`G54`–`G59.3`), detected 4th-axis rotary axis, parse diagnostic counts, and active engine (`Tri-Dexel` default).
  - **Editable Tool Table:** one row per referenced `T#`, showing resolution source (`Override` / `Header` / `Library` / `Fallback` with explicit `[WARN]` badge when fallback `6 mm` flat endmill is active), library picker dropdown, and inline quick fields (cutter type, diameter, flute length, stickout).
  - **Stock Configuration:** Auto-Fit / Box / Cylinder selector with explicit numeric dimensions and WCS zero offset.
  - **Reference Target CAD Loader:** optional `.step`/`.stp`/`.stl`/`.obj`/`.3mf` file picker enabling Rule 2 (`TargetModelGouge`) verification and Tri-Dexel Error Heatmap rendering in the 3D viewport.
  - **Machine & Tolerances:** optional Machine selector (enabling envelope/RPM/feed checks), gouge & rapid tolerance inputs, and primary `Re-Verify` action button.
- **Enhanced `[G-Code Preview]` (`crates/chip-gui/src/panels/gcode_preview.rs`):**
  - In `GCodeBackplot` mode, display the loaded G-code file with line numbers and virtualized scrolling (`ScrollArea::show_rows`).
  - Sync live active-line highlight directly to `ScrubSnapshot.source_line` as the user plays or scrubs the simulation timeline.
  - Render gutter severity badges for parse & simulation diagnostics on their exact lines using procedural vector icons (`widgets::paint_icon`) or ASCII tags (`[!]`, `[WARN]`)—zero exotic Unicode glyphs.
  - **Click-Line-to-Scrub:** clicking any motion line queries `timeline.first_time_for_source_line(line)` and jumps the simulation scrubber, 3D cutter assembly, and Tri-Dexel machined stock directly to that block's timestamp.
- **Enhanced `[Diagnostics]` (`crates/chip-gui/src/panels/diagnostics.rs` & `app/mod.rs::jump_to_sim_diagnostic`):**
  - Render `Line N` badge + truncated `source_gcode` snippet on every backplot diagnostic row (plus parse error/warning rows above simulation crash rows).
  - Clicking `[Jump to Move]` calls `jump_to_sim_diagnostic`, focusing the 3D viewport camera on `location_wcs`, scrubbing the simulation timeline to `timeline_time_sec`, and setting `scroll_to_line_request = diag.source_line` so `[G-Code Preview]` scrolls to and highlights the exact offending block.
- **GUI Layout & Hygiene Guardrails:**
  - Bound inspector, preview, and modal widths explicitly (no `horizontal_top` + `add_space` vs. `available_width()` loops).
  - Add a 10-frame headless `egui` layout stability test asserting `<= 1.0 px` outer rect drift for the Backplot inspector and preview workspace.

### 4. Three-Driver BDD Wiring & Rule 4 Negative Tests (`crates/chip-bdd`)
- Wire step bindings in `crates/chip-bdd` across all three drivers (`InProcess`, `CLI`, and `GUI`):
  - `InProcess`: invokes `chip_project::run_gcode_backplot` directly.
  - `CLI`: invokes `chipcutter verify-gcode ... --json` and parses structured output + exit code.
  - `GUI`: opens G-code in headless `ChipCutterApp` via `WorkspaceMode::GCodeBackplot` / `gui_open_gcode_backplot`, verifies `[G-Code Preview]` click-line-to-scrub, `[Diagnostics]` line jump, non-mutation of active CAM project, and `gui_state` backplot fields.
- Add Rule 4 negative assertion tests proving each BDD assertion fails when given wrong `source_line`, suppressed crash detection, missing fallback tool warning, or mutated CAM project state.
- Remove `@ignore` from all `7` scenarios in `behavior/simulation/standalone_gcode_backplot.feature`.

---

## BDD Scenarios Planned

- **Untagged in `p42-m5` (`+7` Active scenarios → `240` Active across `83` `.feature` files, `0` `@ignore`):**
  - `behavior/simulation/standalone_gcode_backplot.feature` (`7` scenarios) — covering clean G-code backplot round-trip, `G0` rapid-into-stock crash with exact line attribution, reference target CAD Rule 2 gouge check, `G20` inch & `G83` canned-cycle expansion, unsupported hazardous code (`G41`/`G92`) rejection, fallback tool warning & override re-verification, and isolated GUI backplot mode + click-line-to-scrub without mutating an open CAM project.

---

## Verification Plan

1. **CLI Stack, Parity, & E2E Tests:**
   - `cargo test --locked -p chip-cli cli_parser_fits_inside_small_windows_stack`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cli verify_gcode`
2. **MCP Standalone & Live GUI E2E Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-mcp verify_gcode`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui --test gui_mcp_e2e`
3. **GUI Hygiene, Layout Stability (`<= 1.0 px`), & Backplot Tests:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-gui backplot`
   - `cargo test --locked -p chip-gui --test ui_hygiene_guards --test workspace_polish`
4. **3-Driver BDD Parity & Rule 4 Negative Meta-Tests:**
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd`
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported --fail-on-ignored`
5. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
