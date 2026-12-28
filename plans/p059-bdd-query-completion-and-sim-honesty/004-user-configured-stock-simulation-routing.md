[Phase 59 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p59-m4 — User-Configured Stock Simulation Routing

**Wave:** 3 *(Executes after `p59-m2` and `p59-m3` land on the Phase 59 branch)*
**Branch / Worktree:** `phase-59-m4` / `../ChipCutter-wt-p59-m4`

---

## 1. Goal

Eliminate harness-injected simulation mode overrides across `chip-bdd` and `chip-gui`: wire declarative `Given` simulation configuration steps (engine, compute backend, resolution tier) through real GUI Settings (`prefs.sim_{engine,backend,resolution}`), CLI flags (`--engine`, `--backend`, `--resolution`), and MCP `simulate` arguments (`engine`, `backend`, `resolution`), migrate the **`36` user-approved pre-existing `.feature` files (`302` lines)** onto `When I run stock simulation`, delete all `11` `StockSimMode` overrides, all `11` `simulate_setup_with_options_headless` GUI Settings bypasses, both hidden dual CPU+GPU `When` passes, and the `5` simulation `fn try_*` interceptors, while keeping all `4` GPU-vs-CPU parity `.feature` files (`15` scenarios) as Active BDD scenarios with explicit `Given` CPU/GPU backend settings.

---

## 2. Scope & Ownership

- **Crates & Directories Owned:** `crates/chip-gui/src/app/headless_api/pipeline.rs`, `crates/chip-bdd/`, and the `36` user-approved pre-existing `.feature` files listed in [`000-overview.md`](000-overview.md#user-approved-36-file-stock-simulation-migration-scope-p59-m4).

### 2.1 Real User Simulation Configuration Across All 4 Drivers
- Introduce cohesive `kebab-case` `StepParam` enums in `crates/chip-bdd/src/steps/params/setups_sim.rs` replacing the retired 11-variant `StockSimMode`:
  - `UserSimEngine` (`top-down-25d`, `volumetric-3d`, `rotary-4-axis`)
  - `UserSimBackend` (`auto`, `cpu`, `gpu`)
  - `SimResolutionTier` (`fast`, `standard`, `fine`, `ultra` — reusing/extending existing enum)
- Register declarative `Given` configuration steps in `crates/chip-bdd/src/steps/simulation/setup_sim.rs`:
  - `Given simulation engine is configured to {engine:UserSimEngine}`
  - `Given simulation compute backend is configured to {backend:UserSimBackend}`
  - `Given simulation resolution is configured to {tier:SimResolutionTier}`
  - `Given stock simulation targets all setups` *(explicit multi-setup carryover mode replacing `multi-setup` `StockSimMode`)*
  - `Given stock simulation starts from the machined part solid` *(explicit initial-stock-from-part option replacing `machined-part-volumetric-3d` `StockSimMode`)*
- Store the user-selected optional overrides in `world.cursor.sim_config: UserSimConfig` (`engine: Option<SimEngineKind>`, `backend: Option<SimComputeBackendChoice>`, `resolution: Option<SimResolution>`, `all_setups: bool`, `initial_stock_from_part: bool`), defaulting to `None` so unconfigured scenarios exercise each surface's real automatic selection (`Heightmap` / `TriDexel` / rotary auto-selection and default backend/resolution).
- Route simulation configuration through each surface's real user mechanism:
  - **GUI (`GuiDriver` & `crates/chip-gui/src/app/headless_api/pipeline.rs`):**
    - Add a real Settings-application headless entry point (`apply_sim_settings_headless(&mut self, ctx, engine, backend, resolution)`) that drives the Settings panel state (`prefs.sim_engine`, `prefs.sim_backend`, `prefs.sim_resolution` and `tab.sim_panel.{engine, backend_choice, resolution}`) through the normal settings sync path rather than overriding per-call arguments.
    - Replace all **`11` callsites** of `simulate_setup_with_options_headless` (`driver/gui/mcp_bridge_viewport_p45.rs:1135`, `driver/gui/remediation_r4/m8_extra_panels.rs:206`, `driver/gui/remediation_r4/m8_viewport_bridge.rs:77,327`, `driver/gui/remediation_r4/settings_sim_vp.rs:598,693,1032`, `driver/gui/sim_post_bundle.rs:108`, `steps/gui/desktop_ux_p45/panels.rs:809,812`, `steps/gui/workspace_gizmos.rs:451`) with Settings-backed `simulate_setup_headless` (or standard `simulate_all_setups_headless`), then **delete `simulate_setup_with_options_headless`** from `crates/chip-gui/src/app/headless_api/pipeline.rs`.
  - **CLI (`CliDriver`):** Pass `--engine`, `--backend`, `--resolution`, `--all-setups`, and `--initial-stock-from-part` flags to `chipcutter simulate` only when explicitly configured (omitting flags when left at user default so real CLI defaults are exercised).
  - **MCP (`McpDriver`):** Pass `engine`, `backend`, `resolution`, `all_setups`, and `initial_stock_from_part` arguments to the `simulate` MCP tool only when explicitly configured (omitting optional arguments on default runs).
  - **InProcess (`InProcessDriver`):** Resolve default engine/backend/resolution via the exact shared selection rule used by `chip-sim` / `chip-gui` when fields are `None`.

### 2.2 Single `When I run stock simulation` Step & Deletion of Hidden Dual Passes / Sim `try_*` Interceptors
- Replace `When I run {mode:StockSimMode} stock simulation` and `When I run {mode:StockSimMode} stock simulation at {tier:SimResolutionTier} resolution` with a single canonical `When I run stock simulation` step in `crates/chip-bdd/src/steps/simulation/setup_sim.rs`.
- Delete `enum StockSimMode` (`11` variants) and its dead test references (`p44_m4_negative_tests.rs`, `p45_m4_negative_tests.rs` updated to validate `UserSimEngine` / `UserSimBackend` / `SimResolutionTier`).
- Delete both hidden dual CPU+GPU `When` passes in `crates/chip-bdd/src/steps/simulation/gpu_and_scrub.rs` (`when_run_gpu_volumetric_3d_sim` lines `116–152` and `when_run_gpu_rotary_4_axis_sim` lines `395+`): each `When I run stock simulation` executes **exactly one simulation pass** for the configured backend, recording `world.simulation.last_cpu_sim` when CPU ran and `world.simulation.last_gpu_sim` when GPU ran.
- Delete all `5` simulation `fn try_*` interceptors (covering `6` `fn try_*` definitions in `crates/chip-bdd/src/steps/`):
  1. `steps/cam_rotary/mod.rs:62` — `fn try_run_rotary_sim`
  2. `steps/cam_rotary/mod.rs:80` — `fn try_run_volumetric_rotary_sim`
  3. `steps/cam_boundaries/mod.rs:66` & `steps/cam_boundaries/undercut_thread_sim.rs:334` — `fn try_run_thread_fault_volumetric_sim`
  4. `steps/simulation/mod.rs:36` & `steps/simulation/volumetric_and_collision.rs:227` — `fn try_sim_rotary_case`
  Replace their custom rotary / thread-fault dispatch with declarative `Given` setup/operation state and `ProjectSession` simulation helpers (`p59-m1`).

### 2.3 Migrate the `36` User-Approved Pre-Existing `.feature` Files (`302` Lines)
- Update all `36` user-approved pre-existing `.feature` files listed in [`000-overview.md`](000-overview.md#user-approved-36-file-stock-simulation-migration-scope-p59-m4):
  - Standard single-setup scenarios (`setup`, `4th-axis-rotary`, default `volumetric-3d` where undercut/rotary/carryover auto-selects or explicit `Given simulation engine is configured to volumetric-3d` when testing explicit override) -> `When I run stock simulation`.
  - Multi-setup carryover scenarios (`multi-setup`) -> `And stock simulation targets all setups` + `When I run stock simulation`.
  - Pre-machined part-solid scenarios (`machined-part-volumetric-3d`) -> `And stock simulation starts from the machined part solid` + `When I run stock simulation`.
  - Resolution-tier outline in `gpu_heightfield_cutters_and_carryover.feature` -> `And simulation engine is configured to volumetric-3d` + `And simulation resolution is configured to <tier>` + `When I run stock simulation`.
  - **All `4` GPU-vs-CPU parity `.feature` files (`15` scenarios) retained as Active BDD scenarios:**
    1. `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature`
    2. `behavior/simulation/gpu_parity_and_timeline_scrub.feature`
    3. `behavior/simulation/tapered_cutter_stock_simulation.feature`
    4. `behavior/simulation/tool_holder_envelope_parity.feature`
    Split/re-express each GPU-vs-CPU parity scenario cleanly with explicit `Given` CPU/GPU backend configuration (e.g., `Given a CPU stock simulation baseline has been recorded for the setup` using the exact same single-pass `cpu` configuration + `And simulation compute backend is configured to gpu` + `When I run stock simulation`, keeping monotonic `Given* -> When+ -> Then+`, `<= 1` `When` pass, `<= 12` `Given` lines, and zero lost Active scenarios).
- Confirm zero unused bindings and zero unused `StepParam` variants across the entire catalog after migration (`all_discovered_feature_steps_are_bound`).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-gui --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --lib --test honesty_guards -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-bdd --test behavior_scenarios -- \
  all_discovered_feature_steps_are_bound \
  all_feature_personas_are_defined \
  no_runner_mechanic_tags_in_feature_files \
  no_ambiguous_adjacent_contextual_ops
CARGO_TARGET_DIR=/workspace/cargo-target-cache WGPU_BACKEND=vulkan \
  cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported
```
