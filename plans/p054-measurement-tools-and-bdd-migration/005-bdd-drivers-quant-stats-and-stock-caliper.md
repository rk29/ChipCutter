[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m5 — BDD 4-Driver Query Plumbing, Quantitative Stat Templates, Part-A & Tool-B1 Migration

**Wave:** 3 *(Shared BDD driver foundation — lands after Wave 2 merges before Wave 4 fans out into 3 parallel step-migration worktrees)*
**Branch / Worktree:** `phase-54-m5` / `../ChipCutter-wt-p54-m5`

---

## 1. Goal

Wire the unified `BddDriver::query_*` surface across all 4 behavioral drivers (`InProcessDriver`, `CliDriver`, `GuiDriver`, `McpDriver`), introduce reusable quantitative `Then I expect that <Metric> ...` assertion templates, migrate all **`71` Part-A internal-peeking `Then` handlers** (`34` step files) and all **`15` Tool-B1 simulated-stock probing handlers** (`14` step files) onto real user-accessible driver queries, retire `world.cursor.sim_plan.probe_rays` and `in_process_verify_tabs`, and untag the first `2` incoming `.feature` files (`14` expanded scenarios).

---

## 2. Scope & Ownership (`crates/chip-bdd/` & `2` Incoming `.feature` Files)

- **4-Driver Query Plumbing (`crates/chip-bdd/src/driver/`):**
  - `crates/chip-bdd/src/driver/p54_types.rs` *(NEW)*: Shared driver-neutral request/response wrappers re-exporting `chip_project::query::*` report types plus `SetOperationBottomHeightRequest` so every step module consumes typed query responses without touching internal `BddWorld` fields.
  - Extend `BddDriver` trait in `crates/chip-bdd/src/driver/mod.rs` with typed query & command methods implemented across all 4 drivers (`driver/{in_process,cli,gui,mcp}/p54_ops.rs`, *NEW*, each `< 800` LOC):
    - `query_cad_inspection(...) -> Result<CadModelInspectionReport, DriverError>`
    - `query_cad_measure(...) -> Result<CadMeasurementReport, DriverError>`
    - `query_setup_inspection(...) -> Result<SetupInspectionReport, DriverError>`
    - `query_toolpath_summary(...) -> Result<ToolpathSummaryReport, DriverError>`
    - `query_toolpath_inspection(...) -> Result<ToolpathInspectionReport, DriverError>`
    - `query_simulation_metrics(...) -> Result<SimulationMetricsReport, DriverError>`
    - `probe_simulated_stock(...) -> Result<StockCaliperReport, DriverError>`
    - `query_setup_clearances(...) -> Result<SetupClearanceReport, DriverError>`
    - `query_sketch_inspection(...) -> Result<SketchInspectionReport, DriverError>`
    - `query_tool_profile(...) -> Result<ToolProfileReport, DriverError>`
    - `apply_measured_operation_bottom_height(...) -> Result<CommandOutcome, DriverError>`
  - **Honest Driver Routing (zero shortcuts, zero direct GUI mutations):**
    - `InProcessDriver`: invokes `ProjectSession::query` & `ProjectSession::execute` directly via `QueryContext`.
    - `CliDriver`: executes real `chipcutter` subprocesses (`inspect --json`, `measure --json`, `setup inspect --json`, `op inspect-toolpath --json`, `sketch inspect --json`, `tools inspect --json`, `simulate --json`) and parses stdout JSON.
    - `GuiDriver`: renders real desktop frames and reads from the rendered GUI panels/overlays (Model/Entity Inspector, Sim Timeline HUD, Simulated Stock Caliper overlay, Setup Inspector resolved & clearances cards, Operation Toolpath Inspector card, Sketch Dimension Inspector, Tool Library `dZ` caliper) or dispatches live GUI commands / embedded MCP bridge requests—zero direct `app.project_mut()` access.
    - `McpDriver`: dispatches real JSON-RPC `tools/call` requests (`cad_inspect`, `measure`, `setup_inspect`, `generate`, `simulate`, `toolpath_inspect`, `sketch_inspect`, `tools_inspect`) against the stateful MCP session.

- **Reusable Quantitative Stat Templates (`crates/chip-bdd/src/steps/p54_quant_stats.rs` & `steps/params/p54_params.rs`, *NEW*):**
  - Register concise, cohesive closed-set `StepParam` enums (strict lowercase ASCII `kebab-case`, `<= 50%` single-use variants, zero workflow-macro enums, zero `str`/`f64` wildcards) for metric names, comparison operators (`<`, `<=`, `>`, `>=`, `is between ... and ...`), and fault kinds.
  - Record every observed metric value and compared threshold in `world.value_log` so any assertion failure prints exact observed vs. expected numbers alongside `CHIP_BDD_SEED`.

- **Part-A Migration (`71` Internal-Peeking Handlers across `34` Files — Contract-Stable Existing `.feature` Files):**
  - **Group A1 (`17` handlers — CAD/mesh bounds & 2.5D summaries):** Migrate `steps/cad/{mesh_and_transforms.rs,mesh_edge_cases_p45.rs,mesh_formats_p44.rs,units_measure.rs}`, `steps/cam_2d/mod.rs`, and `steps/p52_mesh_features.rs` off `world.cad_doc` onto `world.driver.query_cad_inspection(...)` / `query_cad_measure(...)`.
  - **Group A2 (`30` handlers — Simulation metrology & surface finish):** Migrate `steps/simulation/{surface_finish.rs,setup_sim.rs,volumetric_and_collision.rs}`, `steps/cam_rotary/{rotary_core.rs,rotary_quality.rs,rotary_hardening.rs}`, `steps/setups/carryover.rs`, `steps/keepout_reach/keepout_25d_3d.rs`, and `steps/p49_tapered_cutters.rs` off `world.sim_results` onto `world.driver.query_simulation_metrics(...)`.
  - **Group A3 (`13` handlers — Setup WCS/stock/pin/rotary):** Migrate `steps/setups/{wcs.rs,wcs_and_pure2d.rs,rotary.rs,fixtures_keepout.rs,multi_model.rs,p47_nesting_patterns.rs}`, `steps/fixture_plate.rs`, and `steps/orientation_workholding.rs` off `setup.resolve_with_sketches(...)` onto `world.driver.query_setup_inspection(...)`.
  - **Group A4 (`7` handlers — Toolpath summary stats):** Migrate `steps/p50_ssot_parity.rs` (summary check only), `steps/cam_boundaries/{bounds_3d_regions.rs,overhang_clearance.rs}`, `steps/cam_rotary/rotary_quality.rs`, `steps/p49_tapered_cutters.rs`, `steps/p52_mesh_features.rs`, and `steps/sketches_p44.rs` off `world.toolpath_cache` summary peeks onto `world.driver.query_toolpath_summary(...)`.
  - **Group A5 (`4` handlers — 2D sketch bounds):** Migrate `steps/sketches_p46.rs` and `steps/sketches.rs` off `sketch.exact_aabb()` onto `world.driver.query_sketch_inspection(...)`.

- **Tool-B1 Migration (`15` Handlers across `14` Files) & Bypass Retirement:**
  - Migrate all `15` simulated-stock probing `Then` handlers (`p52_vertical_pocket.rs`, `p52_mesh_features.rs`, `bounds_25d.rs`, `setup_sim.rs`, `pocket_strategies.rs`, `rotary_hardening.rs`, `open_pocket_stubs.rs`, `volumetric_and_collision.rs`, `p47_nesting_patterns.rs`, `carryover.rs`, `p49_tapered_cutters.rs`) onto `world.driver.probe_simulated_stock(...)`.
  - **Delete** `world.cursor.sim_plan.probe_rays`, `world.cursor.sim_plan.verify_tabs`, `world.cursor.sim_plan.rotary_u_zones`, and `in_process_verify_tabs` completely from `crates/chip-bdd/`!

- **Incoming `.feature` Files Untagged (`14` Expanded Scenarios):**
  - [`behavior/simulation/simulation_metrology_quantitative_stats.feature`](../../behavior/simulation/simulation_metrology_quantitative_stats.feature) (`5` blocks / `6` expanded scenarios) -> Active across all 4 drivers.
  - [`behavior/simulation/interactive_stock_caliper.feature`](../../behavior/simulation/interactive_stock_caliper.feature) (`6` blocks / `8` expanded scenarios) -> Active across all 4 drivers.

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound all_feature_personas_are_defined \
  no_runner_mechanic_tags_in_feature_files no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- \
    --driver all --filter "simulation_metrology_quantitative_stats|interactive_stock_caliper" --fail-on-unsupported
```
