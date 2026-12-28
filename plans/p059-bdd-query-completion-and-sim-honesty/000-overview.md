[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 59 — BDD 100% Query Completion & Simulation/Precondition Honesty (Shipped — v0.59.0, p59-m1–p59-m5)

**Bottom Line:** Phase 59 completes ChipCutter's Command-Based Core Architecture across the fourth and final surface (`chip-bdd`) and closes all structural BDD simulation and precondition harness debt in one 5-milestone pass (`p59-m1`–`p59-m5`). Retiring all **`54` remaining BDD read-only `internal_peeks`** (`54 -> 0`) permanently locks **`0 / 0 / 0 / 0` direct sites (`100.0%` Command/Query routing across GUI, CLI, MCP, and BDD)**; unifying `Given`/`When` toolpath generation removes hidden side-work and moves implicit non-empty assertions into explicit `Then` verifiers; and routing stock simulation through real user configuration across **`36` user-approved pre-existing `.feature` files (`302` lines)** deletes all `11` harness-injected `StockSimMode` overrides, `11` `simulate_setup_with_options_headless` GUI Settings bypasses, `2` hidden dual CPU+GPU `When` passes, and `6` `fn try_*` interceptors (`14 -> <= 7`).

All work stays within the existing 21-crate workspace with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**.

---

## Key Outcomes & Scope Summary

1. **BDD 100% Query Completion (`p59-m1`, `p59-m2`, `p59-m5` — `54 -> 0` Direct Sites):**
   - Extends read-only query reports and session helpers additively (`SetupRotaryInspection::chuck_u_{min,max}`, `SetupInspectionReport::fixture_plate_wcs_shift_xy_mm`, `ToolpathInspectionReport::longest_horizontal_rapid_wcs`, `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}` in `chip-cam`, and read-only `ProjectSession` reach-analysis, sketch-region extraction, and override-simulation helpers).
   - Migrates all `54` remaining BDD `internal_peeks` (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`), `#[cfg(test)]`-gates `driver/p49_types.rs:242`, retires `BddDriver::resolve_setup` (`9` callers -> `driver.query_setup_inspection`), and privatizes `BddWorld::sim_results` and `BddWorld::project` (behind `Option<ProjectSession>`).
   - Permanently locks `0 / 0 / 0 / 0` direct sites (`100.0%` Command/Query routing across all 4 surfaces) in `command_encapsulation_guard.rs` and expands `harness_bypass_ratchet.rs` from `Then`-only to all production `crates/chip-bdd/src/{steps,driver}/` at ceiling `0`.
2. **Composable Preconditions & Explicit `Then` Non-Empty Assertions (`p59-m3`):**
   - Unifies all `85` `Given`/`And` toolpath-precondition lines (`26` `.feature` files) and `184` `When`/`And I generate toolpaths...` lines (`51` `.feature` files) onto one shared user-driver generation path.
   - Deletes `try_generate_rotary_toolpaths` (`steps/cam.rs:69`, `steps/cam_rotary/mod.rs:50`) and hidden adaptive-fixture capture in `steps/cam.rs:115-129`.
   - Moves the implicit `outcome.generated.is_empty()` failure check out of `When I generate toolpaths for the setup` (`steps/cam.rs:105-111`) into explicit `Then` verifiers after verifying all `19` scenarios whose `Then` prose does not explicitly reference toolpath/simulation/G-code output.
3. **User-Configured Stock Simulation Routing (`p59-m4` — `36` User-Approved Pre-Existing `.feature` Files):**
   - Routes declarative `Given` simulation configuration steps (engine, compute backend, and resolution tier) through real GUI Settings (`prefs.sim_engine`, `prefs.sim_backend`, `prefs.sim_resolution`), CLI flags (`--engine`, `--backend`, `--resolution`), and MCP `simulate` arguments (`engine`, `backend`, `resolution`).
   - Migrates the `36` user-approved pre-existing `.feature` files (`151` `When`/`And I run <mode> stock simulation` lines; `302` total mode/configuration lines) onto `When I run stock simulation` with explicit `Given` settings when non-default engine, compute backend, or resolution is tested.
   - Retains all `4` GPU-vs-CPU parity `.feature` files (`15` scenarios) as Active BDD scenarios using explicit `Given` CPU/GPU compute backend configuration so zero Active scenarios are lost.
   - Deletes all `11` `StockSimMode` harness overrides, all `11` `simulate_setup_with_options_headless` GUI Settings bypasses, both hidden dual CPU+GPU `When` passes (`steps/simulation/gpu_and_scrub.rs`), and the `5` simulation `fn try_*` interceptors (`try_run_rotary_sim`, `try_run_volumetric_rotary_sim`, both `try_run_thread_fault_volumetric_sim` definitions, and both `try_sim_rotary_case` wrappers; total `fn try_*` drops from `14` to `<= 7`).

> [!NOTE]
> **Contract-Stability Authorization:** Editing the `36` pre-existing `.feature` files listed in [Section 6](#user-approved-36-file-stock-simulation-migration-scope-p59-m4) is explicitly user-authorized under the contract-stability rule in [`behavior/RULES.md`](../../behavior/RULES.md). Those edits execute strictly inside `p59-m4` alongside the new step bindings; the planning baseline keeps all `161` pre-existing `.feature` files untouched so all `1,590` Active scenarios remain green until `p59-m4` lands.

> [!NOTE]
> **Deferred Scope (Separate Multi-Phase Track):** Replacing hidden `GenCtx` / `ModelArchetype` dimension computations with explicit scenario variables (`1,030` scenarios across `119` `.feature` files, `854` `world.rng.*` calls) remains tracked in [`BACKLOG.md`](../../BACKLOG.md) as its own multi-phase track.

---

## Verified Post-`v0.58.0` Baseline (`90148fbb`) vs. Verified Phase 59 Completion (`p59-m5`)

| Metric | Verified Baseline (`v0.58.0` / `90148fbb`) | Verified Phase 59 Completion (`p59-m5`) |
| :--- | :--- | :--- |
| GUI direct sites (`chip-gui`) | `0` (`280` cmd/query; `100.0%`) | **`0` (`280` cmd/query; `100.0%`)** |
| CLI direct sites (`chip-cli`) | `0` (`86` cmd/query; `100.0%`) | **`0` (`86` cmd/query; `100.0%`)** |
| MCP direct sites (`chip-mcp`) | `0` (`106` cmd/query; `100.0%`; `56` core / `65` GUI tools) | **`0` (`106` cmd/query; `100.0%`; exact `56` core / `65` GUI tools)** |
| BDD direct sites (`chip-bdd`) | `54` (`0` `world_project_mut` + `54` `internal_peeks`; `909` cmd/query = `94.4%`) | **`0` (`0` `world_project_mut` + `0` `internal_peeks`; `976` cmd/query = `100.0%`)** |
| **Total Command Architecture Burndown** | **`54` direct / `1,381` cmd-query (`96.2%` routed)** | **`0` direct / `1,448` cmd-query (`100.0%` routed across all 4 surfaces)** |
| `BddWorld::{sim_results, project}` visibility | `pub` (`18` `world.sim_results` peeks; `16` `world.project.as_mut()` sites) | **Private** (`session: Option<ProjectSession>` + private `sim_results`) |
| `BddDriver::resolve_setup` trait method | Present (`9` callers in `steps/`) | **Deleted** (migrated to `driver.query_setup_inspection`) |
| `StockSimMode` harness overrides | `11` variants across `36` `.feature` files (`302` lines) | **`0` variants** (`When I run stock simulation` + declarative `Given` settings) |
| `simulate_setup_with_options_headless` callsites | `11` callsites (`chip-bdd` -> `chip-gui`) | **`0` callsites** (deleted workspace-wide; GUI Settings drives simulation) |
| Hidden dual CPU+GPU `When` passes | `2` (`gpu_and_scrub.rs`) | **`0`** |
| `fn try_*` side-channel interceptors (`MAX_TOTAL_TRY_FNS`) | `14` (`MAX_TOTAL_TRY_FNS = 14`) | **`6`** (`MAX_TOTAL_TRY_FNS == 6` zero-slack ceiling) |
| `harness_bypass_ratchet.rs` enforcement scope | `Then` handlers only (`steps/`) | **All production `crates/chip-bdd/src/{steps,driver}/` at ceiling `0`** |
| Active BDD scenarios (`behavior/`) | `1,590` Active across `161` `.feature` files (`0` `@ignore`) | **`1,600` Active across `162` `.feature` files** (`4,670/4,670` per seed = `14,010/14,010` over 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Live 4-Backend LLVM Coverage (`Core 18` / `All 20`) | `80.07%` L / `60.48%` B (`All 20`: `80.12%` L / `60.35%` B) | **`80.09%` L (`+0.02 pp`) / `60.54%` B (`+0.06 pp`)** (`All 20`: **`80.15%` L / `60.40%` B**, `14/20 >= 80%`, `5/5` proofs) |
| Static Honesty & Encapsulation Guards | `18 / 18` honesty (`0` allowlists) · `5 / 5` encap | **`18 / 18` honesty (`0` allowlists) · `6 / 6` encap (4-surface `0`-direct lock)** |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC | **`0` production `.rs` files `> 2,500` LOC** |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Architecture & End-State Query/Simulation Boundary

```text
  Gherkin Scenarios (`behavior/**/*.feature`)
   ├─ Given simulation engine/backend/resolution is configured to ...  (explicit when non-default)
   ├─ Given toolpaths have been generated for the setup                (shared driver path)
   ├─ When  I generate toolpaths for the setup                         (same driver path, no implicit assert)
   ├─ When  I run stock simulation                                     (uses real user settings / defaults)
   └─ Then  ...                                                        (explicit read-only queries + checks)
                                      │
                                      ▼
  BddWorld (`crates/chip-bdd/src/world.rs`: private `project: Option<ProjectSession>`, private `sim_results`)
   └─ BddDriver (`InProcess` | `CLI` | `GUI` | `MCP`)
       ├─ GUI: real `prefs.sim_{engine,backend,resolution}` via Settings UI + `ProjectSession`
       ├─ CLI: real `--engine`, `--backend`, `--resolution` flags + `ProjectSession`
       ├─ MCP: real `simulate` tool `engine`, `backend`, `resolution` args + `ProjectSession`
       └─ Read-only queries: `ProjectSession::query(...)` (`0` direct `.resolve_with_sketches`,
          `0` `world.sim_results`, `0` `.exact_aabb(`, `0` `.segments_wcs`)
                                      │
                                      ▼
  Permanent Compile-Time & Static Guards (`0 / 0 / 0 / 0` direct sites = `100.0%` across all 4 surfaces)
   ├─ `crates/chip-project/tests/command_encapsulation_guard.rs` (4-surface `0`-direct lockout)
   └─ `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` (all `steps/` + `driver/` at `0`)
```

---

## 4-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.58.0 / 90148fbb — Phase 59 planning baseline + 1 new @ignore .feature file [10 scenarios])
 │
 ├── Wave 1 (Additive Read-Only Query & Session Surface — 1 Worktree):
 │    └── p59-m1 (crates/chip-project/ & crates/chip-cam/ ONLY:
 │                SetupRotaryInspection::chuck_u_{min,max},
 │                SetupInspectionReport::fixture_plate_wcs_shift_xy_mm,
 │                ToolpathInspectionReport::longest_horizontal_rapid_wcs,
 │                ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy},
 │                read-only ProjectSession reach-analysis, sketch-region extraction,
 │                and override-simulation helpers + unit tests)
 │
 ├── Wave 2 (BDD Zero-Peek Migration & Composable Preconditions — Sequential/Disjoint after p59-m1):
 │    ├── p59-m2 (crates/chip-bdd/: retire all 54 internal_peeks -> 0, #[cfg(test)]-gate
 │    │           driver/p49_types.rs:242, retire BddDriver::resolve_setup, privatize
 │    │           BddWorld::sim_results -> reach 0 / 0 / 0 / 0 direct sites = 100.0%)
 │    └── p59-m3 (crates/chip-bdd/: unify Given/When toolpath generation onto one driver path,
 │                delete try_generate_rotary_toolpaths & hidden fixture capture in steps/cam.rs,
 │                move implicit generated.is_empty() check out of When into Then verifiers,
 │                verify all 19 non-explicit-Then scenarios)
 │
 ├── Wave 3 (User-Configured Stock Simulation Routing — 1 Worktree after p59-m2 & p59-m3):
 │    └── p59-m4 (crates/chip-gui/, crates/chip-bdd/, behavior/: wire declarative Given sim
 │                settings through GUI Settings / CLI flags / MCP options; migrate the 36
 │                user-approved .feature files [302 lines] onto `When I run stock simulation`;
 │                keep 4 GPU-vs-CPU parity .feature files [15 scenarios] with explicit Given
 │                CPU/GPU settings; delete 11 StockSimMode overrides, 11 headless bypass calls,
 │                2 hidden dual CPU+GPU passes, and 5 sim try_* interceptors)
 │
 └── Wave 4 (Permanent 100.0% Lockout Guards, World Privacy, & 4-Driver Gate — 1 Worktree):
      └── p59-m5 (privatize BddWorld::project behind Option<ProjectSession> [16 as_mut() sites],
                  expand harness_bypass_ratchet.rs to all production steps/ + driver/ at ceiling 0,
                  ratchet MAX_TOTAL_TRY_FNS to exact count <= 7, add permanent 4th-surface
                  0-direct-site guard in command_encapsulation_guard.rs, wire & untag all 10
                  incoming @ignore scenarios + p59_negative_tests.rs, sync specs/*.md &
                  progression/burndown/step-graph dashboards, pass single-pass verification gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files |
| :--- | :---: | :--- | :--- |
| `p59-m1` | 1 | `phase-59-m1` / `../ChipCutter-wt-p59-m1` | `crates/chip-cam/src/{toolpath_inspect.rs, surface3d/levels.rs}`, `crates/chip-project/src/{session.rs, query/{setup.rs, toolpath.rs, tests.rs}}` |
| `p59-m2` | 2 | `phase-59-m2` / `../ChipCutter-wt-p59-m2` | `crates/chip-bdd/src/{world.rs, driver/{mod.rs, p49_types.rs, p54_types.rs, cli/, gui/, in_process/, mcp/}, steps/{cad/, cam_2d/, cam_boundaries/, cam_rotary/, contextual/, gui/, keepout_reach/, p52_vcarve_arcs.rs, p54_*.rs, project_p44.rs, setups/, simulation/, sketches*.rs}}` |
| `p59-m3` | 2/3 | `phase-59-m3` / `../ChipCutter-wt-p59-m3` | `crates/chip-bdd/src/steps/{cam.rs, cam_3d/lifecycle_advisor.rs, cam_rotary/{mod.rs, rotary_quality.rs}, p50_ssot_parity.rs, p53_lifecycle_parity.rs, project_dispatch_cache_p45/cache.rs, common.rs}` |
| `p59-m4` | 3 | `phase-59-m4` / `../ChipCutter-wt-p59-m4` | `crates/chip-gui/src/app/headless_api/pipeline.rs`, `crates/chip-bdd/src/{context.rs, driver/, steps/{simulation/, cam_rotary/, cam_boundaries/, setups/, gui/, params/setups_sim.rs}}`, and the `36` user-approved pre-existing `.feature` files under `behavior/` |
| `p59-m5` | 4 | `phase-59-m5` / `../ChipCutter-wt-p59-m5` | `crates/chip-bdd/src/{world.rs, builders/world_context.rs, steps/, p59_negative_tests.rs}`, `crates/chip-bdd/tests/honesty_guards/{main.rs, harness_bypass_ratchet.rs}`, `crates/chip-project/tests/command_encapsulation_guard.rs`, `behavior/simulation/user_configured_simulation_and_precondition_parity.feature`, `scripts/{command_burndown.py, update_progression.py}`, `docs/{bdd-coverage.json, progression.html, progression-analysis.md, bdd-step-graph.html}`, `specs/{01,06,10,12}` |

---

## Verified File-Size Headroom (`<= 2,500` LOC Ceiling, `HEAD = 90148fbb`)

| File | Current LOC (`90148fbb`) | Projected LOC | Structural Notes |
| :--- | ---: | ---: | :--- |
| `crates/chip-bdd/src/driver/mod.rs` | `2,006` | `~1,990` | Retires `resolve_setup`; adds simulation-config setter hooks (`p59-m2`, `p59-m4`) |
| `crates/chip-bdd/src/steps/p49_tapered_cutters.rs` | `1,785` | `~1,770` | Routes CPU/GPU groove parity through explicit `Given` settings (`p59-m4`) |
| `crates/chip-bdd/src/steps/simulation/gpu_and_scrub.rs` | `1,396` | `< 1,250` | Net shrink after deleting dual CPU+GPU `When` passes and mode forks (`p59-m4`) |
| `crates/chip-cam/src/toolpath_inspect.rs` | `1,321` | `~1,365` | Adds `longest_horizontal_rapid_wcs` computation (`p59-m1`) |
| `crates/chip-bdd/src/steps/simulation/volumetric_and_collision.rs` | `1,157` | `< 1,100` | Retires `try_sim_rotary_case` and `.resolve_with_sketches` peek (`p59-m2`, `p59-m4`) |
| `crates/chip-bdd/src/steps/params/setups_sim.rs` | `1,119` | `~1,090` | Retires 11-variant `StockSimMode`; adds cohesive engine/backend/resolution enums (`p59-m4`) |
| `crates/chip-gui/src/app/headless_api/pipeline.rs` | `1,108` | `< 1,040` | Deletes `simulate_setup_with_options_headless` Settings bypass (`p59-m4`) |
| `crates/chip-bdd/src/steps/cam.rs` | `966` | `~930` | Deletes `try_generate_rotary_toolpaths`, hidden fixture capture, and implicit empty assert (`p59-m3`) |
| `crates/chip-bdd/src/steps/cam_rotary/rotary_quality.rs` | `884` | `~850` | Retires `world.sim_results` peeks and custom generation bypass (`p59-m2`, `p59-m3`) |
| `crates/chip-project/tests/command_encapsulation_guard.rs` | `723` | `~800` | Adds permanent 4th-surface (`chip-bdd`) `0`-direct-site guard (`p59-m5`) |
| `crates/chip-project/src/session.rs` | `656` | `~740` | Adds read-only reach, sketch-region, and override-sim helpers (`p59-m1`) |
| `crates/chip-cam/src/surface3d/levels.rs` | `614` | `~645` | Adds `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}` (`p59-m1`) |
| `crates/chip-bdd/src/steps/simulation/setup_sim.rs` | `591` | `~540` | Collapses 11-way `StockSimMode` match into single `When I run stock simulation` (`p59-m4`) |
| `crates/chip-bdd/src/world.rs` | `552` | `~610` | Privatizes `sim_results` (`p59-m2`) and `project: Option<ProjectSession>` (`p59-m5`) |
| `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` | `260` | `~310` | Expands `0`-peek enforcement across all production `steps/` + `driver/` (`p59-m5`) |
| `crates/chip-project/src/query/setup.rs` | `219` | `~255` | Adds `chuck_u_{min,max}` and `fixture_plate_wcs_shift_xy_mm` (`p59-m1`) |

---

## Incoming `@ignore` BDD Scenario Inventory (`10` Expanded Scenarios Across `1` New File)

All incoming scenarios are authored with `@ignore` at the Phase 59 planning baseline, follow [`behavior/RULES.md`](../../behavior/RULES.md) using CNC Machinist vocabulary, monotonic `Given* -> When+ -> Then+` order, single-target `When`, atomic current-state `Then`, and separated positive/single-fault negative structure, and pass `18 / 18` `honesty_guards` at `0` allowlists and `4 / 4` behavior meta audits:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Primary Implementation Milestones |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/simulation/user_configured_simulation_and_precondition_parity.feature`](../../behavior/simulation/user_configured_simulation_and_precondition_parity.feature) | CNC Machinist | `6` | `10` | `p59-m3`–`p59-m4`, wired & untagged in `p59-m5` |
| **Total** | | **`6`** | **`10`** | All untagged to `0` `@ignore` in `p59-m5` |

---

## User-Approved 36-File Stock Simulation Migration Scope (`p59-m4`)

All `36` pre-existing `.feature` files below (`151` `When`/`And I run <mode> stock simulation` lines; `302` total mode/configuration lines across the `36` files) remain **untouched during planning** and are migrated in `p59-m4` onto `When I run stock simulation` (with explicit `Given` engine/backend/resolution configuration wherever non-default settings are under test). The `4` GPU-vs-CPU parity files marked *(GPU/CPU parity)* (`15` scenarios) stay as Active BDD scenarios using explicit `Given` CPU/GPU backend settings:

| Domain | User-Approved Pre-Existing `.feature` Files Migrated in `p59-m4` (`36` Files Total) |
| :--- | :--- |
| `cad/` (`2`) | `mesh_25d_feature_extraction.feature`, `mesh_formats_and_errors.feature` |
| `cam/` (`16`) | `3d_finishing_gouge_accuracy.feature`, `adaptive_3d_roughing.feature`, `cam_tools_and_cad_edge_coverage.feature`, `contour_tabs_and_rest.feature`, `extended_presets_finishing_and_advisor.feature`, `machining_boundaries_25d_and_3d.feature`, `open_pocket_vertical_face.feature`, `outer_contour_holding_tabs.feature`, `overhang_and_reach_protection.feature`, `pocket_2d_strategies.feature`, `rotary_4axis_strategies.feature`, `rotary_box_stock_and_eccentric_machining.feature`, `rotary_open_pocket_holding_stubs.feature`, `undercut_and_thread_verification.feature`, `untested_strategies_and_advisor.feature`, `waterline_3d_machining.feature` |
| `setups/` (`9`) | `expanded_workholding_fixtures.feature`, `keepout_and_fixture_avoidance.feature`, `modular_fixture_plates.feature`, `multi_model_shared_stock.feature`, `patterned_model_instancing.feature`, `per_setup_orientation_and_stock_placement.feature`, `rotary_fixtures_and_plate_clamps.feature`, `sheet_nesting_and_shared_tabs.feature`, `two_sided_stock_carryover.feature` |
| `simulation/` (`9`) | `crash_and_gouge_detection.feature`, `gpu_heightfield_cutters_and_carryover.feature` *(GPU/CPU parity)*, `gpu_parity_and_timeline_scrub.feature` *(GPU/CPU parity)*, `simulation_metrology_and_playback.feature`, `simulation_metrology_quantitative_stats.feature`, `surface_speed_and_finish_heatmap.feature`, `tapered_cutter_stock_simulation.feature` *(GPU/CPU parity)*, `tool_holder_envelope_parity.feature` *(GPU/CPU parity)*, `volumetric_and_rotary_simulation.feature` |

---

## Milestones

### Milestone p59-m1 — Additive Read-Only Query & Session Surface ([`001-readonly-query-and-session-surface.md`](001-readonly-query-and-session-surface.md))
- Extend `SetupRotaryInspection` (`chuck_u_min`, `chuck_u_max`), `SetupInspectionReport` (`fixture_plate_wcs_shift_xy_mm`), `ToolpathInspectionReport` (`longest_horizontal_rapid_wcs`), and `ResolvedBoundary2D` (`nominal_bounds_xy`, `effective_bounds_xy`), and add read-only `ProjectSession` reach-analysis, sketch-region extraction, and override-simulation helpers with unit and `serde_json` backward-compatibility tests.

### Milestone p59-m2 — BDD Zero-Peek Migration & `BddWorld::sim_results` Privacy ([`002-bdd-zero-peek-migration.md`](002-bdd-zero-peek-migration.md))
- Retire all `54` remaining BDD `internal_peeks` (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`), `#[cfg(test)]`-gate `driver/p49_types.rs:242`, retire `BddDriver::resolve_setup` (`9` callers), and privatize `BddWorld::sim_results` — driving Command Architecture Burndown to **`0 / 0 / 0 / 0` direct sites (`100.0%` across all 4 surfaces)**.

### Milestone p59-m3 — Composable Preconditions & Explicit `Then` Non-Empty Assertions ([`003-composable-preconditions-and-then-assertions.md`](003-composable-preconditions-and-then-assertions.md))
- Unify all `85` `Given` toolpath-precondition lines (`26` files) and `184` `When I generate toolpaths...` lines (`51` files) onto one shared user-driver generation path, delete `try_generate_rotary_toolpaths` and hidden adaptive-fixture capture in `steps/cam.rs`, and move implicit `outcome.generated.is_empty()` assertions out of `When` into explicit `Then` verifiers after verifying all `19` non-explicit-`Then` scenarios.

### Milestone p59-m4 — User-Configured Stock Simulation Routing ([`004-user-configured-stock-simulation-routing.md`](004-user-configured-stock-simulation-routing.md))
- Wire declarative `Given` simulation configuration steps through real GUI Settings (`prefs.sim_{engine,backend,resolution}`), CLI flags (`--engine`, `--backend`, `--resolution`), and MCP `simulate` arguments (`engine`, `backend`, `resolution`), migrate the `36` user-approved pre-existing `.feature` files (`302` lines) onto `When I run stock simulation` (preserving all `4` GPU-vs-CPU parity files / `15` scenarios with explicit `Given` CPU/GPU backend settings), and delete all `11` `StockSimMode` overrides, `11` `simulate_setup_with_options_headless` callsites, both hidden dual CPU+GPU `When` passes, and the `5` simulation `fn try_*` interceptors.

### Milestone p59-m5 — Permanent `100.0%` Lockout Guards, `BddWorld::project` Privacy, & 4-Driver Gate ([`005-zero-peek-lockout-guards-and-gate.md`](005-zero-peek-lockout-guards-and-gate.md))
- Privatize `BddWorld::project` behind `Option<ProjectSession>` (`16` `as_mut()` callsites), expand `harness_bypass_ratchet.rs` across all production `crates/chip-bdd/src/{steps,driver}/` at ceiling `0`, ratchet `MAX_TOTAL_TRY_FNS` to exact post-`p59-m4` count (`<= 7`), add a permanent 4th-surface `0`-direct-site guard in `command_encapsulation_guard.rs`, wire and untag all `10` incoming `@ignore` scenarios with `crates/chip-bdd/src/p59_negative_tests.rs`, sync `specs/{01,06,10,12}` and progression/burndown/step-graph dashboards, and pass the streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] Additive read-only query fields (`chuck_u_{min,max}`, `fixture_plate_wcs_shift_xy_mm`, `longest_horizontal_rapid_wcs`), `ResolvedBoundary2D::{nominal_bounds_xy, effective_bounds_xy}`, and read-only `ProjectSession` reach/sketch-region/override-sim helpers ship with full unit and serde-compatibility coverage (`p59-m1`).
- [x] All `54` remaining BDD `internal_peeks` (`24` `.resolve_with_sketches`, `18` `world.sim_results`, `8` `.exact_aabb(`, `4` `.segments_wcs`) are retired (`54 -> 0`), `BddDriver::resolve_setup` is deleted, `BddWorld::sim_results` and `BddWorld::project` (behind `Option<ProjectSession>`) are private, and Command Architecture Burndown reaches **`0 / 0 / 0 / 0` direct sites (`100.0%` Command/Query routing across GUI, CLI, MCP, and BDD)** (`p59-m2`, `p59-m5`).
- [x] All `85` `Given` toolpath-precondition lines (`26` files) and `184` `When I generate toolpaths...` lines (`51` files) route through one shared user-driver generation path with zero hidden side-work (`try_generate_rotary_toolpaths` and adaptive-fixture capture deleted) and implicit non-empty assertions moved into explicit `Then` verifiers across all verified scenarios (`p59-m3`).
- [x] All `36` user-approved pre-existing `.feature` files (`302` lines, including the `4` GPU-vs-CPU parity files / `15` scenarios) route stock simulation through `When I run stock simulation` + real GUI Settings / CLI flags / MCP options; all `11` `StockSimMode` overrides, `11` `simulate_setup_with_options_headless` bypasses, `2` hidden dual CPU+GPU `When` passes, and `8` `fn try_*` interceptors (`14 -> 6`) are deleted (`p59-m4`).
- [x] Permanent guards lock all invariants: `harness_bypass_ratchet.rs` enforces ceiling `0` across all production `crates/chip-bdd/src/{steps,driver}/`, `MAX_TOTAL_TRY_FNS` ratchets to exact count `6`, and `command_encapsulation_guard.rs` (`6/6` PASS) locks `0 / 0 / 0 / 0` across all 4 surfaces (`chip-gui`, `chip-cli`, `chip-mcp`, `chip-bdd`) plus workspace-wide deletion of `simulate_setup_with_options_headless` (`p59-m5`).
- [x] All `10` incoming Phase 59 `@ignore` scenarios in `behavior/simulation/user_configured_simulation_and_precondition_parity.feature` are wired and untagged across all 4 drivers (`1,600` Active scenarios across `162` `.feature` files; `4,670/4,670` per seed = `14,010/14,010` over 3 seeds; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by `7/7` deterministic negative-assertion verifiers in `crates/chip-bdd/src/p59_negative_tests.rs` and `18 / 18` `honesty_guards` at `0` allowlists (`p59-m5`).
- [x] Streamlined single-pass verification gate passes (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, `6/6` `command_encapsulation_guard`, `1,267` deduplicated workspace tests, `426/426` `chip-bdd` unit + `4/4` meta + `18/18` `honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger` [`Core 18: 80.09%` L / `60.54%` B, `All 20: 80.15%` L / `60.40%` B], `--seed-offset 1 --seeds 2` 4-driver sweep, progression + command-burndown + step-graph `--check`, `104/104` Python unit suite), with `0` production `.rs` files `> 2,500` LOC, `0` new external crates, and synchronized `specs/{01,06,10,12}` (`p59-m5`).
