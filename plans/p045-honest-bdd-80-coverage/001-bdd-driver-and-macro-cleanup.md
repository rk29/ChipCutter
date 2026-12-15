# Milestone p45-m1 Implementation Plan — Wave 1 Foundation: `BddDriver` Backplot/MCP/Pre-Gen Routing, Macro-Enum Guardrails & Systemic Cleanup

## Goal

Establish the clean architectural foundation and mechanical honesty guardrails that all six Wave 2 milestones (`p45-m2`–`p45-m7`) build upon. Close **`10` systemic stretched-step cleanup items** (`H7`, `M1`, `M3`, `M6`, `M7`, `M8`, `M9`, `L1`, `L3`, `L4`) by routing standalone backplot execution, standalone MCP read-only probing, and project-wide pre-generation cleanly through the `BddDriver` trait, installing compile-time/test static guardrails against future macro-enum and `try_*` side-channel proliferation, migrating the unasserted `chip-tools` envelope loop out of BDD into asserting `chip-tools` unit tests, slimming the worst `OpPassModifier` scenario macros, and refactoring `post_dialects_and_controls.feature` (`M9`, `L3`) cleanly so Wave 2 worktrees inherit a driver-pure, guardrail-enforced `chip-bdd` harness.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-45-m1` / `../ChipCutter-wt-p45-m1`
- **Cleanup Items Owned (`10` of `27`):** `H7`, `M1`, `M3`, `M6`, `M7`, `M8`, `M9`, `L1`, `L3`, `L4`
- **Crates & Files:**
  - `crates/chip-tools/`:
    - `src/envelope.rs` or `tests/` — add asserting unit tests for `AnalyticCutterEnvelope`, `ToolAssemblyEnvelope`, and `derive_preset_for_material` across all `builtin_workpiece_materials()` × starter tools (`H7`), asserting finite positive radii, monotonic tip profile heights, stock-allowance expansion, radial shrink contraction, and assembly-part attribution.
  - `crates/chip-bdd/src/driver/`:
    - `mod.rs` — add three atomic `BddDriver` trait methods + DTOs:
      1. `run_standalone_backplot(&mut self, req: &DriverBackplotRequest) -> Result<BackplotRunObservation, StepError>` (`M3`)
      2. `attempt_open_invalid_gcode_file(&mut self, path: &Path) -> Result<Option<String>, StepError>` (`M3`)
      3. `probe_standalone_mcp_readonly_mode(&mut self, config_dir: &Path) -> Result<DriverMcpReadonlyProbeOutcome, StepError>` (`M6`)
      4. `generate_project_all_setups(&mut self, project: &mut ProjectDocument, cad_doc: &CadDocument, cache: &mut ToolpathCache, cad_revision: u64, model_bytes: Option<(&str, &[u8])>, extra_model_files: Option<&BTreeMap<String, Vec<u8>>>) -> Result<DriverBatchGenerateSummary, StepError>` (`L4`)
    - `in_process/` — implement all four new `BddDriver` methods over `chip_project::run_gcode_backplot`, `mcp_shared::check_standalone_readonly_gate`, and `generate_project_blocking`.
    - `cli/` — implement all four new `BddDriver` methods over `chipcutter verify-gcode --json`, standalone CLI MCP server read-only probe, and `chipcutter generate` / `BddDriver::generate_setup`.
    - `gui/` — implement all four new `BddDriver` methods over `ChipCutterApp::open_gcode_backplot_file` / `wait_for_backplot_idle`, embedded GUI MCP read-only probe, and headless GUI project generation.
    - `mcp/` — implement all four new `BddDriver` methods over `McpServer::handle_request` (`verify_gcode`, `HeadlessMcpConfig { allow_write: false }`, and `op_generate`).
  - `crates/chip-bdd/src/steps/`:
    - `simulation/standalone_backplot.rs` (lines 371–650) & `simulation/backplot_extended.rs` (lines 326–435) — delete both hand-rolled 4-way `match world.driver_kind` blocks (`M3`) and delegate directly to `world.driver.run_standalone_backplot(...)` and `world.driver.attempt_open_invalid_gcode_file(...)`.
    - `mcp_automation.rs` (lines 180–192) — replace direct `mcp_shared::check_standalone_readonly_gate(...)` call with `world.driver.probe_standalone_mcp_readonly_mode(&cfg_dir)` + `world.mark_driver_exercised()` (`M6`).
    - `cam_3d/extended_strategies_suite.rs` (lines 1303–1328) — delete the unasserted `let _ = ...` loop over `builtin_workpiece_materials()` × 6 starter tools (`H7`).
    - `post/extended_controls.rs` (lines 235–357 & 1036–1099) — remove hidden `project.clone()` + `generate_project_blocking` loops for `Modulo0To360` and `WrapShortestPath` (`M9`), move machine-limit-exceeding `ProjectDocument` synthesis from `when_validate_machine_limit_exceeding_ops` into a proper `Given` step (`L3`), and retire the associated `try_*` side-channel interceptors (`M8`).
    - Pre-generation `Given` / helper sites across `7` files (`L4`):
      - `contextual/passes_3d.rs:509`
      - `contextual/passes_setups_post.rs:485, 1129, 1206, 1236`
      - `post/posting.rs:115`
      - `post/extended_controls.rs:217, 288, 320, 700`
      - `simulation/surface_finish.rs:444`
      - `simulation/volumetric_and_collision.rs:278, 391, 649`
      - `gui/viewport_and_hover.rs:487, 604`
      Route every site cleanly through `world.driver.generate_setup(...)` or `world.driver.generate_project_all_setups(...)` so zero direct `generate_project_blocking` calls remain inside `crates/chip-bdd/src/steps/`.
    - `params/contextual.rs` (lines 589–988) & `contextual/passes_*.rs` — slim the top compound `OpPassModifier` macros that silently replace the 3D model, append 2–4 hidden operations/setups, or call `generate_project_blocking` inside `Given` (starting with `carvera-rotary-unwind-post`, `post-comp-coolant-cycles-blend-and-arcs`, and the worst model/multi-op replacement modifiers in `passes_setups_post.rs`), migrating them to explicit `Given` setup/operation/unwind steps (`M1`).
    - `params/gui_mcp.rs` (lines 450–484) — eliminate single-variant enums `McpPromptKind` and `McpWritePolicy` (`L1`) by expanding `McpWritePolicy` to `read-only` | `read-write` (used across existing read-only vs. write-enabled automation scenarios) and either expanding `McpPromptKind` to the concrete prompt names or inlining literal step phrasing with zero unused variants.
  - `crates/chip-bdd/tests/`:
    - `behavior_scenarios.rs` & new `honesty_guards.rs` — add mechanical static meta-audit tests (`M1`, `M7`, `M8`, `M3`, `L4`) enforcing:
      1. **Frozen Macro-Enum Variant Ceilings (`M1`, `M7`):** Hard upper-bound assertions on `OpPassModifier::VARIANTS.len()` (strictly below the pre-Phase-45 `118` count and ratcheted downward as macros are retired), plus hard non-growth ceilings on `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, `SampleCategoryKind`, and `InvalidAssetFixture` (with explicit error messages citing Phase 45 honesty guardrails so no Wave 2 milestone can accidentally extend them).
      2. **No Single-Variant `StepParam` Enums (`L1`):** Assert every registered `StepParam` enum has `VARIANTS.len() >= 2` (or is explicitly removed when a literal step suffices).
      3. **No Hand-Rolled Driver Switches or `generate_project_blocking` Bypasses in `steps/` (`M3`, `L4`):** Static source scan over `crates/chip-bdd/src/steps/**/*.rs` asserting **`0`** occurrences of `generate_project_blocking(` and **`0`** occurrences of `match world.driver_kind` (outside explicitly documented driver-scoping guards if any, with target `0` for backplot/MCP/pre-gen).
      4. **`fn try_*` Side-Channel Interceptor Ratchet (`M8`):** Static source scan over `crates/chip-bdd/src/steps/**/*.rs` asserting the count of `fn try_` functions never exceeds the reduced Wave 1 baseline (starting below `58` after retiring `post/extended_controls.rs` and `contextual/passes_setups_post.rs` interceptors, ratcheted down further in Wave 2 and finalized in `p45-m8`).
      5. **Zero Unasserted Envelope/Docgen/Sweep Patterns (`H7`):** Static source check preventing re-introduction of `let _ = env.` / `AnalyticCutterEnvelope` sweeps inside `crates/chip-bdd/src/steps/`.
  - User-Approved Rule 5 Existing `.feature` Refactors (`M9`, `L3`, `M1`, `L1`):
    - `behavior/post/post_dialects_and_controls.feature` — split Scenario 1's hidden `Modulo0To360` and `WrapShortestPath` unwind tests into explicit rotary unwind scenarios with `Given` unwind-mode configuration (`M9`), and move Scenario 3's machine-limit-exceeding project preconditions into explicit `Given` clauses (`L3`) so `When I validate the project` reuses the canonical validation step.
    - `behavior/cam/untested_strategies_and_advisor.feature` (only where `M1` slimming promotes hidden `Given` setup/model replacements into explicit `Given` lines with zero dropped coverage).
    - `behavior/automation/mcp_full_surface_and_resources.feature` (only if `L1` inlines `McpPromptKind` wording).
- **New Dependencies:** None (`0` new external crates).
- **Invariants Preserved:**
  - Zero behavior coverage lost during cleanup (`chip-tools` retains `>= 80%` coverage via unit tests + real BDD toolpathing; `chip-post` retains `>= 80%` via the explicit `M9` rotary unwind scenarios).
  - Every new or refactored `Then` assertion helper includes Rule 4 negative unit tests.
  - All `13` incoming Phase 45 `.feature` files (`72` scenarios) remain `@ignore` until their owning Wave 2 milestones untag them.
  - Every touched `.rs` file stays strictly `<= 2,500` LOC.

---

## Proposed Changes

### 1. Atomic `BddDriver` Extensions (`M3`, `M6`, `L4`)

Extend `BddDriver` in `crates/chip-bdd/src/driver/mod.rs` with clean, strongly typed driver primitives so step files never inspect `world.driver_kind` to branch into driver-specific implementations:

1. **`run_standalone_backplot` & `attempt_open_invalid_gcode_file` (`M3`):**
   - Introduce `DriverBackplotRequest<'a>` carrying `label`, `gcode_text`, `tool_overrides`, `cli_tool_specs`, `target_stl_bytes`, `engine`, `backend_choice`, and `resolution`.
   - Move the `InProcess` (`run_gcode_backplot`), `Cli` (`chipcutter verify-gcode --json`), `Gui` (`ChipCutterApp::open_gcode_backplot_file` + `wait_for_backplot_idle`), and `Mcp` (`McpServer::handle_request` `"verify_gcode"`) implementations directly into `driver/{in_process,cli,gui,mcp}/`.
   - Delete both 4-way `match world.driver_kind` blocks from `steps/simulation/standalone_backplot.rs` and `steps/simulation/backplot_extended.rs`.
2. **`probe_standalone_mcp_readonly_mode` (`M6`):**
   - Introduce `DriverMcpReadonlyProbeOutcome { allowed_reads, blocked_writes, guided_allow_write }`.
   - Implement across `InProcess` / `Cli` / `Gui` / `Mcp` drivers (using `mcp_shared::check_standalone_readonly_gate` inside the driver layer and respecting isolated `config_dir`), then update `steps/mcp_automation.rs:when_probe_automation_readonly_mode` to invoke `world.driver.probe_standalone_mcp_readonly_mode(&cfg_dir)` and `world.mark_driver_exercised()`.
3. **`generate_project_all_setups` (`L4`):**
   - Provide a clean `BddDriver` helper that generates all dirty setups in a `ProjectDocument` through the active driver (`InProcess`: `generate_project_blocking`, `Cli`: `chipcutter generate` per setup, `Gui`: headless generation settle, `Mcp`: `op_generate` per setup) and updates `ToolpathCache`.
   - Replace all `14` direct `generate_project_blocking(...)` calls across `steps/contextual/passes_3d.rs`, `steps/contextual/passes_setups_post.rs`, `steps/post/posting.rs`, `steps/post/extended_controls.rs`, `steps/simulation/surface_finish.rs`, `steps/simulation/volumetric_and_collision.rs`, and `steps/gui/viewport_and_hover.rs`.

### 2. Remove Unasserted `chip-tools` Loop (`H7`) & Migrate to Asserting Unit Tests

- Delete lines `1303–1328` of `crates/chip-bdd/src/steps/cam_3d/extended_strategies_suite.rs` (which ran `let _ =` calls on `AnalyticCutterEnvelope`, `ToolAssemblyEnvelope`, and `derive_preset_for_material` inside a `Then` assertion for 3D deburring/undercutting).
- Add thorough, asserting unit tests in `crates/chip-tools` covering every starter cutter geometry × `builtin_workpiece_materials()` preset derivation, `AnalyticCutterEnvelope` (`with_stock_allowance`, `with_radial_shrink`, `tip_profile_height_mm`, `conical_slope_cot`, `radius_at_dz`, `cutting_radius_at_dz`, `assembly_radius_at_dz`, `profile_dz_at_radius`, `cutting_z_interval_at_radius`), and `ToolAssemblyEnvelope` (`radius_at_dz`, `min_dz_and_part_for_radius`), asserting exact mathematical invariants rather than discarding return values.

### 3. `OpPassModifier` Freeze & Top Macro Slimming (`M1`), `M9`, `L1`, `L3`, & `M8` Reduction

- **`M9` (`post_dialects_and_controls.feature` & `steps/post/extended_controls.rs`):**
  - Replace the hidden `project_mod` (`Modulo0To360`) and `project_short` (`WrapShortestPath`) clone-and-regenerate loops inside `when_post_carvera_3axis_and_4axis` with explicit rotary unwind scenarios (using a clean `RotaryUnwindChoice` `StepParam` enum: `continuous`, `modulo-0-to-360`, `wrap-shortest-path`) so `Given` sets the unwind mode, `When` posts through `world.driver`, and `Then` verifies the expected unwind behavior for that exact mode.
- **`L3` (`post_dialects_and_controls.feature` & `steps/post/extended_controls.rs`):**
  - Move the construction of the 3-axis machine + rotary-setup + over-limit RPM/XY/Z feedrate project out of `when_validate_machine_limit_exceeding_ops` into an explicit `Given` step (`Given a 3-axis machine project with operations exceeding spindle, feedrate, and rotary limits`), allowing `When I validate the project` to reuse the canonical validation step directly and retiring its `try_*` hook.
- **`M1` (`OpPassModifier` slimming):**
  - Retire the multi-op / model-replacing / pre-generating `OpPassModifier` variants touched by `M9`/`L3` (`carvera-rotary-unwind-post`, `post-comp-coolant-cycles-blend-and-arcs`, plus the highest-impact setup/model-replacing macros in `passes_setups_post.rs`), moving their hidden setup/model preconditions into explicit `Given` steps and ratcheting the `OpPassModifier` variant ceiling strictly below `118`.
- **`L1` (`McpPromptKind`, `McpWritePolicy`):**
  - Expand `McpWritePolicy` to `read-only` and `read-write` (binding both existing read-only and write-enabled automation steps onto one clean enum) and replace the single-variant `McpPromptKind::GuidedMachiningTemplates` either with concrete prompt variants or literal prose so zero 1-variant enums remain.
- **`M8` (`try_*` side-channel reduction):**
  - Retire the `try_*` interceptors rendered obsolete by `M1`, `M9`, and `L3`, and lock the remaining count under a strictly ratcheting ceiling test in `crates/chip-bdd/tests/honesty_guards.rs` so Wave 2 milestones can only decrease (never increase) the count.

### 4. Static Mechanical Honesty Guardrails (`crates/chip-bdd/tests/honesty_guards.rs`)

Add a dedicated integration test suite in `crates/chip-bdd/tests/honesty_guards.rs` that executes automatically on every `cargo test --locked -p chip-bdd`:
- `frozen_macro_enum_variant_ceilings`: enforces exact non-growth caps on `OpPassModifier`, `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, `SampleCategoryKind`, and `InvalidAssetFixture`.
- `no_single_variant_step_param_enums`: iterates all registered `StepParam` types in `build_default_registry()` and fails if any enum has `< 2` variants (`L1`).
- `no_direct_generate_project_blocking_in_steps`: scans `crates/chip-bdd/src/steps/**/*.rs` and fails on any `generate_project_blocking(` call (`L4`).
- `no_hand_rolled_driver_kind_match_in_backplot_or_steps`: scans `crates/chip-bdd/src/steps/**/*.rs` and fails on any `match world.driver_kind` dispatch (`M3`).
- `try_interceptor_count_never_regresses`: scans `crates/chip-bdd/src/steps/**/*.rs` for `fn try_` and enforces a strict upper bound equal to the post-`p45-m1` count (`< 58`, ratcheted down by Wave 2 milestones, `M8`).
- `no_unasserted_envelope_sweeps_in_steps`: prevents `AnalyticCutterEnvelope` / `ToolAssemblyEnvelope` unasserted sweeps from re-entering `steps/` (`H7`).

---

## BDD Scenarios Planned

- **Incoming `@ignore` Scenarios Untagged in `p45-m1`:** `0` (`p45-m1` is the Wave 1 foundation & systemic cleanup milestone; all `13` new `.feature` files / `72` `@ignore` scenarios remain tagged `@ignore` for Wave 2 milestones `p45-m2`–`p45-m7`).
- **Rule 5 Cleanup Refactors (User-Approved Inventory):**
  - `behavior/post/post_dialects_and_controls.feature` — honest rotary unwind scenario split (`M9`) and `Given`-level machine-limit project setup (`L3`), adding explicit scenarios with zero dropped coverage.
  - Any `M1`/`L1` phrasing cleanup in `behavior/cam/untested_strategies_and_advisor.feature` / `behavior/automation/mcp_full_surface_and_resources.feature` strictly preserving all active behavioral assertions.

---

## Verification Plan

1. **Tool Envelope Unit Tests (`H7`):**
   - `cargo test --locked -p chip-tools`
2. **BDD Meta-Audits, Honesty Guardrails, & Rule 4 Negative Tests:**
   - `cargo test --locked -p chip-bdd --lib`
   - `cargo test --locked -p chip-bdd --test honesty_guards`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
3. **4-Driver BDD Parity Gate:**
   - `WGPU_BACKEND=vulkan cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
   - Confirm `0` failed and `0` `Not Yet Supported` across `in-process`, `cli`, `gui`, and `mcp` (with the `72` incoming Phase 45 scenarios cleanly counted under `Ignored`).
4. **Template Reuse & Telemetry Parity:**
   - `python3 scripts/update_progression.py --check-step-stats-parity`
5. **Lint, Format, & Dependency Hygiene:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check`
