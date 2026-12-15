[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 45 — Honest BDD Cleanup & 80%+ Line Coverage Across All 20 Workspace Crates (Planned — p45-m1–p45-m8)

Eliminates all **`27` stretched BDD step anti-patterns** (`13` High, `9` Medium, `5` Low) audited across `crates/chip-bdd` and `behavior/`, installs mechanical static guardrails against future macro-enum bloat, driver bypasses, and hidden unasserted coverage sweeps, and raises **all `20/20` non-BDD workspace crates** cleanly to **`>= 80.0%` combined behavior-test-only LLVM line coverage** (up from `9/20` crates at `v0.44.0`, lifting `Core 18` from `73.09%` to `>= 82.0%` and `All 20` from `74.15%` to `>= 82.5%` with `0` double-counting). Introduces **`72` focused, single-behavior incoming `@ignore` scenarios** across **`13` new `.feature` files** alongside an explicitly user-approved Rule 5 honest-decomposition pass on affected pre-existing `.feature` files—closing with **`109` `.feature` files**, **`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`** across all `4` drivers (`in-process`, `cli`, `gui`, `mcp`), and zero new external Rust crate dependencies.

---

## Scheduled Capabilities

1. **Wave 1 Foundation — `BddDriver` Routing, Macro-Enum Guardrails, & Systemic Cleanup (`p45-m1`):** Replace hand-rolled 4-way `match world.driver_kind` backplot dispatch (`M3`), MCP read-only probe bypass (`M6`), and direct `generate_project_blocking` calls (`L4`) with clean `BddDriver` methods; freeze `OpPassModifier` and slim its worst multi-op/model-replacement macros (`M1`); add compile-time/test static guardrails preventing future single-use macro-enum proliferation (`M7`) and `try_*` side-channel interceptors (`M8`); migrate the unasserted `chip-tools` analytic envelope loop out of BDD into asserting `chip-tools` unit tests (`H7`); clean up single-variant MCP enums (`L1`), direct project-synthesis `When` steps (`L3`), and hidden rotary-unwind re-generation clones (`M9`).
2. **Wave 2A–2D — Bring All 10 Non-GUI Crates Under 80% Past `>= 80.0%` + Honest Domain Cleanup (`p45-m2`–`p45-m5`):** Close the combined `3,779`-line gap across `chip-mesh-io`, `chip-math`, `chip-gcode`, `chip-sketch`, `chip-cad`, `chip-project`, `chip-stock`, `chip-cam`, `chip-cli`, and `chip-mcp` with **`53` honest, single-behavior scenarios** across **`10` new `.feature` files** while resolving `H3`–`H6`, `H8`–`H13`, `M2`, `M4`, and `L5` (removing hidden STL/STEP/Hershey/sketch injections, fake `new_headless_app` GUI parity, `chip-cli::docgen` padding, silent sample-catalog skips, no-op scrub steps, and bundled security/fault matrices).
3. **Wave 2E–2F — Bring `chip-gui` (`63.53%`, `9,920`-line gap) Past `>= 80.0%` via Three Honest Levers + Delete `deep_coverage.rs` (`p45-m6`–`p45-m7`):** Cover the three genuinely user-facing desktop subsystems currently untouched by BDD—**Lever A** live `app/mcp_bridge/*` (`4` scenarios), **Lever B** headless offscreen `wgpu` viewport & 7-gizmo capture via `gui_capture_viewport` (`4` scenarios), and **Lever C** atomic interactive desktop UX workflows (`11` scenarios)—for **`19` new `@gui` scenarios** across **`3` new `.feature` files**, while deleting `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` (`H1`) and closing `H2`, `M5`, and `L2` (eliminating Rule 7 `app.project_mut()` shortcuts and mutating `Then` steps).
4. **Wave 3 Convergence — Live 4-Backend LLVM `20/20 >= 80%` Proof, BDD Honesty Audit, Spec Sync, & Phase 45 Release Gate (`p45-m8`):** Execute the live 4-backend `scripts/bdd_coverage.py --update-ledger` capture, prove all `20/20` workspace crates hit `>= 80.0%` with zero double-counting, pass the mechanical BDD Honesty Audit (`0` `deep_coverage.rs`, `0` unasserted `let _ =` sweeps, `0` direct `app.project_mut()` Rule 7 bypasses, `0` driver bypasses, `27/27` cleanup items closed), refresh `docs/progression.html` and `docs/progression-analysis.md`, synchronize `specs/10-roadmap.md` and `specs/12-behavior-testing.md`, and pass the full `AGENTS.md` §4 release gate.

---

## Architectural Invariants & Honesty Guardrails

- **Anti-Pattern Do-Not-Extend List (Strictly Enforced Across `p45-m1`–`p45-m8`):**
  - **NEVER extend or reuse** `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind` compound CRUD macros, `SampleCategoryKind` bulk openers, `InvalidAssetFixture` multi-fault matrices, or compound `OpPassModifier` scenario macros.
  - **NEVER add** hidden unasserted `let _ = ...` coverage sweeps, `deep_coverage.rs`-style secondary-app loops, or calls to internal crate functions (`chip_cli::docgen`, `chip_sketch::pick_sketch_layer_2d`, `chip_tools::AnalyticCutterEnvelope`, `show_passes_tab`) inside BDD step bodies.
  - **NEVER bypass `world.driver`:** Cross-surface domain actions must route through `BddDriver` (`InProcess`, `CLI`, `GUI`, `MCP`); never instantiate `McpServer::new(HeadlessMcpBackend)`, call `generate_project_blocking(...)`, or add hand-rolled 4-way `match world.driver_kind` blocks inside `crates/chip-bdd/src/steps/`.
  - **NEVER fake GUI parity or violate Rule 7:** Never call `ChipCutterApp::new_headless` with `0` rendered frames to fake GUI coverage for CLI workflows, never mutate `app.project_mut()` / `app.global_tools_mut()` / `app.prefs_mut()` directly to simulate widget clicks, and never mutate project state inside a `Then` step.
  - **NEVER add** new implicit `fn try_*` side-channel interceptors hijacking generic `When`/`Then` steps via hidden `BddWorld` flags.
- **Explicit User-Approved Rule 5 Existing `.feature` Cleanup Inventory:**
  - Pursuant to `behavior/RULES.md` Rule 5 and explicit user approval for Phase 45's stretched-step cleanup, the following pre-existing `.feature` files are authorized for honest scenario splitting, literal phrasing alignment, and precondition separation (with **zero dropped user behaviors** and **zero weakened assertions**):
    - **`p45-m1`:** `behavior/post/post_dialects_and_controls.feature` (`M9` rotary unwind split, `L3` explicit `Given` project), `behavior/cam/untested_strategies_and_advisor.feature` (only where `M1` top macro slimming promotes hidden `Given` setup/model steps into literal prose), `behavior/automation/mcp_and_cli_automation.feature` (`M6` driver-clean phrasing if needed).
    - **`p45-m2`:** `behavior/cad/mesh_formats_and_errors.feature` (`H8`), `behavior/sketches/cam_typography.feature` (`H10`), `behavior/simulation/backplot_dialects_and_faults.feature` (`M4`).
    - **`p45-m3`:** `behavior/cad/associative_cad_reload_rebinding.feature` / `behavior/cad/periodic_surfaces_and_entity_measure.feature` (`H9`), `behavior/project/builtin_sample_catalog_coverage.feature` (`H11`), `behavior/project/persistence_security_and_migration.feature` (`M2`).
    - **`p45-m4`:** `behavior/simulation/gpu_parity_and_timeline_scrub.feature` (`H12`), `behavior/setups/keepout_and_fixture_avoidance.feature` (`H13`).
    - **`p45-m5`:** `behavior/automation/mcp_full_surface_and_resources.feature` (`H3`), `behavior/automation/cli_full_subcommand_parity.feature` (`H4`, `H5`, `H6`, `L5`).
    - **`p45-m7`:** `behavior/gui/inspectors_and_modals.feature` (`H1`, `H2`), `behavior/gui/workspace_shortcuts_and_gizmos.feature` (`H1`, `H2`), `behavior/gui/pocket_inspector_parity.feature` (`M5`), plus the `L2` feature file paired with `steps/gui/workspace_polish.rs` if step wording moves mutation from `Then` to `When`.
  - Every other pre-existing `.feature` file outside this approved cleanup inventory MUST remain bit-for-bit untouched.
- **Literal Step Reuse & Mechanical Audits (`behavior/RULES.md` Rules 1–9):**
  - Reuse clean atomic step templates (`Given a {model:ModelArchetype} 3D model`, `Given a {kind:SetupKind} setup with {stock:StockPreset} stock`, `Given a {op:CamOpKind} operation with a {cutter:CutterClass} cutter`, `When I import the {asset:ImportAssetKind}`, `When I run {mode:StockSimMode} stock simulation`, etc.) strictly within their plain-English meaning.
  - Every new or extended `StepParam` enum obeys strict lowercase ASCII `kebab-case`, passes `all_discovered_feature_steps_are_bound` (`0` unused bindings, `0` unused variants) and `no_ambiguous_adjacent_contextual_ops`, and pairs every new `Then` helper with Rule 4 negative unit tests.
  - Surface-specific scenarios use honest driver scoping (`@gui` for desktop UI/bridge/viewport; `NotApplicableToDriver` for strictly CLI-only or strictly MCP-transport behaviors) rather than faking cross-surface execution.
- **Zero New External Crate Dependencies & Workspace Hygiene:**
  - `0` new external crates (`cargo deny check` green across default and `flatpak-portal` feature sets), `0` `unsafe`, `0` `unwrap()`/`expect()` in library crates outside `#[cfg(test)]`, `<= 2,500` LOC ceiling on every touched/new production `.rs` and `.py` file, preserved Windows `768 KiB` CLI stack guard (`size_of::<Cli>() <= 64`, `size_of::<Commands>() <= 32`), 10-frame headless `egui` layout stability (`<= 1.0 px` drift), and zero banned Unicode glyphs.

---

## 3-Wave Parallel Execution Topology

Phase 45 executes in **three disciplined waves**—landing shared `BddDriver` abstractions and static honesty guardrails first in Wave 1 (`p45-m1`), fanning out into **six parallelizable domain & GUI milestones** across isolated git worktrees in Wave 2 (`p45-m2`–`p45-m7`), and converging on the live 4-backend LLVM coverage proof, BDD Honesty Audit, and release gate in Wave 3 (`p45-m8`):

```text
main (Phase 45 planning baseline + 13 new .feature files / 72 @ignore scenarios)
 ├── Wave 1 (Foundation — lands first on phase-45 branch):
 │    └── p45-m1 (BddDriver backplot/MCP/pre-gen routing, macro guardrails, H7/M1/M3/M6-M9/L1/L3/L4)
 │                                                                             │
 │                                                                             ▼
 ├── Wave 2 (6 parallel domain tracks in isolated git worktrees after p45-m1):
 │    ├── p45-m2 (chip-mesh-io, chip-math, chip-gcode, chip-sketch -> >=80% + H8/H10/M4; 4 files / 19) ─┐
 │    ├── p45-m3 (chip-cad, chip-project -> >=80% + H9/H11/M2; 2 files / 14) ────────────────────────────┤
 │    ├── p45-m4 (chip-stock, chip-cam -> >=80% + H12/H13; 2 files / 10) ────────────────────────────────┤
 │    ├── p45-m5 (chip-cli, chip-mcp -> >=80% + H3-H6/L5; 2 files / 10) ─────────────────────────────────┤
 │    ├── p45-m6 (chip-gui Levers A & B: GUI-MCP bridge & wgpu viewport/gizmos; 2 files / 8) ────────────┤
 │    └── p45-m7 (chip-gui Lever C: Atomic UX -> >=80% + H1/H2/M5/L2; 1 file / 11) ──────────────────────┘
 │                                                                             │
 │                                                                             ▼
 └── Wave 3 (Convergence):
      └── p45-m8 (Live 4-backend LLVM 20/20 >=80% proof, BDD Honesty Audit, spec sync, & release gate)
```

- **Wave 2 Worktree Isolation:** Each Wave 2 milestone (`p45-m2`–`p45-m7`) owns disjoint `.feature` files, disjoint crate domains, and dedicated step submodules under `crates/chip-bdd/src/steps/`, sharing `CARGO_TARGET_DIR` and landing linearly via `git rebase` onto the local `phase-45-honest-bdd-80-coverage` branch (resolving only small additive registrations in `steps/mod.rs` and `steps/params/`). Note that `p45-m6` and `p45-m7` touch disjoint `chip-gui` test/step modules (bridge + offscreen viewport capture vs. atomic panels + `deep_coverage.rs` deletion).

---

## Quantitative Baseline vs. Targets

### Workspace Aggregate & Health Metrics (`v0.44.0` → Phase 45 Target)

| Metric | Verified `v0.44.0` Baseline (`docs/bdd-coverage.json`) | Phase 45 Target (`p45-m8`) |
|---|---|---|
| Workspace crates at `>= 80.0%` combined line coverage | `9 / 20` crates | **`20 / 20` crates** *(every non-BDD crate `>= 80.0%`)* |
| Core (18) Combined Line Coverage | `73.09%` (`133,432 / 182,552`) | **`>= 82.0%`** *(driven by clearing all `13,699` line gaps across the 11 crates)* |
| Core (18) Combined Branch Coverage | `53.35%` (`20,541 / 38,504`) | **`>= 60.0%`** *(organic lift from honest branch coverage, zero padding)* |
| All (20) Combined Line Coverage | `74.15%` (`142,443 / 192,100`) | **`>= 82.5%`** *(exact 4-backend union, `0` double-counting)* |
| All (20) Combined Branch Coverage | `53.62%` (`21,265 / 39,662`) | **`>= 60.0%`** |
| Feature files / Active BDD scenarios | `96` files / `292` Active (`0` `@ignore`, `0` `@disabled`) | **`109` files (`+13` new)** / **`>= 364` Active** (`+72` new + Rule 5 honest splits; **`0` `@ignore`**, `0` `@disabled`) |
| 4-Driver Parity (`in-process`, `cli`, `gui`, `mcp`) | `1,063 / 1,063` (`0` failed, `0` NYS) | **`100%` passing across all 4 drivers (`0` failed, `0` NYS, `CHIP_BDD_SEEDS=3`)** |
| Stretched-Step Cleanup Items (`H1`–`H13`, `M1`–`M9`, `L1`–`L5`) | `27` open (`13` H / `9` M / `5` L) | **`0` open (`27 / 27` verified closed + static guards enforced)** |
| External Rust dependencies / Files `> 2,500` LOC | `0` new deps / `0` files `> 2,500` LOC | **`0` new deps / `0` files `> 2,500` LOC** |

### Per-Crate Coverage Baseline & Targets (All 11 Crates Below 80% at `v0.44.0`)

*(The 9 crates already `>= 80%` at `v0.44.0`—`chip-machines` `97.05%`, `chip-fixtures` `94.91%`, `chip-demos` `94.20%`, `chip-geom2d` `85.45%`, `chip-sim` `84.70%`, `chip-bvh` `83.29%`, `chip-cl` `82.55%`, `chip-post` `80.93%`, and `chip-tools` `80.43%`—must remain strictly `>= 80.0%` after `H7`/`M9` cleanup.)*

| Crate | `v0.44.0` Combined Line % | Covered / Total Lines | Uncovered | Need for `80.0%` | IP / CLI / GUI / MCP % | `v0.44.0` Branch % | Honest BDD Ceiling | Phase 45 Target | Owning Milestone(s) |
|---|---:|---:|---:|---:|---|---:|---|---:|---|
| `chip-gui` | **63.53%** | `38,248 / 60,209` | `21,961` | **`9,920`** | `60.50 / 0.00 / 63.53 / 0.00` | `39.99%` | `~82–87%` | **`>= 80.5%`** | `p45-m6`, `p45-m7` |
| `chip-mesh-io` | **63.83%** | `586 / 918` | `332` | **`149`** | `63.07 / 63.51 / 63.62 / 61.44` | `59.92%` | `~90–94%` | **`>= 84.0%`** | `p45-m2` |
| `chip-cad` | **70.97%** | `6,287 / 8,859` | `2,572` | **`801`** | `70.43 / 66.55 / 70.27 / 65.84` | `48.54%` | `~84–88%` | **`>= 81.0%`** | `p45-m3` |
| `chip-cli` | **71.98%** | `9,977 / 13,861` | `3,884` | **`1,112`** | `46.46 / 71.98 / 0.00 / 0.00` | `49.30%` | `~86–91%` | **`>= 82.0%`** | `p45-m5` |
| `chip-math` | **73.76%** | `1,141 / 1,547` | `406` | **`97`** | `73.76 / 65.35 / 73.76 / 65.09` | `59.35%` | `~88–92%` | **`>= 83.0%`** | `p45-m2` |
| `chip-gcode` | **74.66%** | `1,724 / 2,309` | `585` | **`124`** | `74.66 / 74.66 / 74.66 / 74.66` | `59.56%` | `~90–93%` | **`>= 84.0%`** | `p45-m2` |
| `chip-project` | **74.86%** | `9,137 / 12,205` | `3,068` | **`627`** | `70.86 / 65.06 / 71.27 / 63.91` | `54.68%` | `~88–92%` | **`>= 83.0%`** | `p45-m3` |
| `chip-mcp` | **75.27%** | `7,510 / 9,977` | `2,467` | **`472`** | `48.60 / 45.63 / 46.43 / 72.32` | `53.76%` | `~88–92%` | **`>= 84.0%`** | `p45-m5` |
| `chip-sketch` | **76.38%** | `2,458 / 3,218` | `760` | **`117`** | `75.45 / 71.66 / 75.14 / 70.57` | `56.77%` | `~91–94%` | **`>= 86.0%`** | `p45-m2` |
| `chip-stock` | **79.24%** | `11,324 / 14,290` | `2,966` | **`108`** | `78.13 / 77.38 / 78.12 / 76.35` | `70.12%` | `~87–91%` | **`>= 84.0%`** | `p45-m4` |
| `chip-cam` | **79.53%** | `29,307 / 36,848` | `7,541` | **`172`** | `78.69 / 75.22 / 79.16 / 75.01` | `60.67%` | `~86–90%` | **`>= 83.0%`** | `p45-m4` |
| **Total (11 Crates)** | — | **`117,699 / 164,241`** | **`46,542`** | **`13,699`** | — | — | — | **All `>= 80.0%`** | `p45-m2`–`p45-m7` |

---

## Stretched-Step Cleanup Traceability Matrix (`27` Items: `H1`–`H13`, `M1`–`M9`, `L1`–`L5`)

Every single one of the `27` audited stretched-step anti-patterns is assigned to an explicit owning milestone and audited closed in `p45-m8`:

| ID | Severity | Primary Implementation / Feature Location | Summary of Anti-Pattern & Remedy | Owning Milestone |
|---|---|---|---|---|
| **H1** | High | `steps/gui/inspectors_modals/deep_coverage.rs` (`888` LOC); `inspectors_and_modals.feature`, `workspace_shortcuts_and_gizmos.feature` | Delete `deep_coverage.rs` unasserted 80-frame secondary-app sweeps; relocate smoke sweeps to `chip-gui` unit tests and replace real workflows with atomic `@gui` scenarios. | `p45-m7` |
| **H2** | High | `steps/gui/inspectors_modals/{mod.rs,modals.rs}`, `workspace_gizmos.rs`; `inspectors_and_modals.feature`, `workspace_shortcuts_and_gizmos.feature` | Separate read-only `"open"`/`"inspect"` steps from explicit CRUD/drag actions and eliminate direct `app.project_mut()`/`app.global_tools_mut()`/`app.prefs_mut()` Rule 7 bypasses. | `p45-m7` |
| **H3** | High | `steps/mcp_full_surface.rs` (`1,780` LOC); `mcp_full_surface_and_resources.feature` | Route through `BddDriver` / `DriverKind::Mcp` instead of bypassing `world.driver`, delete 5 unasserted `let _ = sess.server.handle_*` probes (move to `chip-mcp` tests), and decompose `McpToolGroup` macros. | `p45-m5` |
| **H4** | High | `steps/cli_full_parity/workholding_verify_sim.rs:124-243`; `cli_full_subcommand_parity.feature` | Delete `120` LOC of hidden catalog calls and internal `chip_cli::docgen` calls from `workholding-and-samples`; move `docgen` coverage to `chip-cli` unit tests. | `p45-m5` |
| **H5** | High | `steps/cli_full_parity/workholding_verify_sim.rs:740,805-964`; `cli_full_subcommand_parity.feature` | Remove the `160` LOC hidden 9-command `sketch` CLI block from `validate-sim-measure-flags`; cover sketch CLI commands honestly via `CliDriver` in sketch features. | `p45-m5` |
| **H6** | High | `steps/cli_full_parity/{mod.rs,project_setup_crud.rs,op_keepout_crud.rs,tools_crud.rs}`; `cli_full_subcommand_parity.feature` | Remove fake `new_headless_app()` (`0`-frame) GUI parity and `CliWorkflowKind` bundles; mark strictly CLI-only scenarios `NotApplicableToDriver` on GUI/MCP or route shared CRUD via `BddDriver`. | `p45-m5` |
| **H7** | High | `steps/cam_3d/extended_strategies_suite.rs:1303-1328`; `untested_strategies_and_advisor.feature` | Delete unasserted `let _ =` `AnalyticCutterEnvelope` / `ToolAssemblyEnvelope` loop from the BDD `Then` step; migrate to asserting `chip-tools` unit tests. | `p45-m1` |
| **H8** | High | `steps/cad/mesh_formats_p44.rs:341-390`; `mesh_formats_and_errors.feature` | Remove hidden ASCII STL import and 3 unasserted malformed mesh probes from `obj-ngon-mesh`; cover explicitly in `mesh_format_edge_cases.feature`. | `p45-m2` |
| **H9** | High | `steps/cad/mesh_formats_p44.rs:708-710,752-982`; `associative_cad_reload_rebinding.feature` / `periodic_surfaces_and_entity_measure.feature` | Remove `230` LOC of 3 hidden unrelated STEP syntheses/imports from the shifted-loop-edge reload step; cover in `step_surfaces_picking_and_topology.feature`. | `p45-m3` |
| **H10** | High | `steps/sketches_p44.rs:518-550`; `cam_typography.feature` | Remove hidden in-process 4-font Hershey pangram loop from custom-font outline step; cover via `world.driver` in `hershey_fonts_snapping_and_picking.feature`. | `p45-m2` |
| **H11** | High | `steps/project_p44.rs:800-1048`; `builtin_sample_catalog_coverage.feature` | Eliminate silent skipping of 27/32 non-primary samples (`!is_primary_generate_sample`); make Gherkin wording and actual generated sample coverage 100% honest. | `p45-m3` |
| **H12** | High | `steps/simulation/gpu_and_scrub.rs:239-360`; `gpu_parity_and_timeline_scrub.feature` | Make `midpoint`/`end` scrub steps genuinely scrub & assert, declare the short-stickout crash tool in `Given`, and move hidden GPU Heightmap parity into `gpu_heightfield_cutters_and_carryover.feature`. | `p45-m4` |
| **H13** | High | `steps/keepout_reach/keepout_25d_3d.rs:572-861`; `keepout_and_fixture_avoidance.feature` | Stop discarding the `Given` project to synthesize 5 scratch projects in `When`; split into honest per-strategy keep-out scenarios operating on the declared `Given` project. | `p45-m4` |
| **M1** | Medium | `steps/params/contextual.rs:589-988`, `steps/contextual/passes_*.rs`, `extended_strategies_suite.rs`, `extended_controls.rs` | Freeze `OpPassModifier` (`118` variants; `107` single-use macros) via static cap/allowlist guard and slim top model-replacement/multi-op/pre-gen macros into explicit `Given` steps. | `p45-m1` |
| **M2** | Medium | `steps/project_p44.rs:597-670`; `persistence_security_and_migration.feature` | Fix `"attempt to unpack"` calling `attempt_pack_bundle` (`"attempt to pack"` for pack rejections) and split `chipz-security-matrix` into single-fault scenarios. | `p45-m3` |
| **M3** | Medium | `steps/simulation/{standalone_backplot.rs:371-650,backplot_extended.rs:326-435}` | Replace duplicated hand-rolled 4-way `match world.driver_kind` dispatch with atomic `BddDriver` standalone backplot & oversized-file-rejection methods. | `p45-m1` |
| **M4** | Medium | `steps/simulation/backplot_extended.rs`; `backplot_dialects_and_faults.feature` | Split the 12-fault + 64 MiB DoS omnibus scenario into focused fault-family vs. oversized-file rejection scenarios. | `p45-m2` |
| **M5** | Medium | `steps/gui/pocket_inspector.rs:222-320`; `pocket_inspector_parity.feature` | Replace direct `app.project_mut()` edits and internal `show_passes_tab`/`linking_tab_visibility` calls with rendered `egui` widget interaction & output assertions. | `p45-m7` |
| **M6** | Medium | `steps/mcp_automation.rs:180-192`; `mcp_and_cli_automation.feature` | Route the read-only MCP probe through a `BddDriver` method instead of calling `mcp_shared::check_standalone_readonly_gate` directly. | `p45-m1` |
| **M7** | Medium | `steps/params/{gui_mcp.rs,cad_cam_post.rs,contextual.rs}` | Add static meta-audit guardrails locking `CliWorkflowKind`, `McpToolGroup`, `InspectorTabKind`, `WorkspaceShortcutKind`, `GuiModalKind`, `SampleCategoryKind`, and `InvalidAssetFixture` against further growth while Wave 2 milestones decompose them. | `p45-m1` |
| **M8** | Medium | `crates/chip-bdd/src/steps/**/*.rs` (`58` `fn try_*` interceptors across `26` files) | Add static ceiling/audit tracking `fn try_*` interceptors, retire the Wave 1 high-risk interceptors (`post/extended_controls.rs`, `contextual/passes_setups_post.rs`), and prevent any new side-channel interceptors in Wave 2. | `p45-m1` |
| **M9** | Medium | `steps/post/extended_controls.rs:235-357`; `post_dialects_and_controls.feature` | Remove hidden `project.clone()` + `generate_project_blocking` loops for `Modulo0To360` and `WrapShortestPath`; split rotary unwind modes into explicit `Given` scenarios. | `p45-m1` |
| **L1** | Low | `steps/params/gui_mcp.rs:450-484` | Retire or naturally expand single-variant enums `McpPromptKind` and `McpWritePolicy` so zero single-variant placeholder enums remain. | `p45-m1` |
| **L2** | Low | `steps/gui/workspace_polish.rs:582-584` | Move project state mutation out of the `Then` step into `When`; keep every `Then` step strictly read-only. | `p45-m7` |
| **L3** | Low | `steps/post/extended_controls.rs:1036-1099`; `post_dialects_and_controls.feature` | Construct the machine-limit-exceeding project in `Given` instead of synthesizing a brand-new `ProjectDocument` inside `When`. | `p45-m1` |
| **L4** | Low | `steps/{contextual/passes_3d.rs,contextual/passes_setups_post.rs,post/posting.rs,post/extended_controls.rs,simulation/surface_finish.rs,simulation/volumetric_and_collision.rs,gui/viewport_and_hover.rs}` | Route all `14` direct `generate_project_blocking(...)` pre-generation sites through `BddDriver::generate_setup` / `BddDriver::generate_project_all_setups`. | `p45-m1` |
| **L5** | Low | `steps/cli_full_parity/workholding_verify_sim.rs:300-605`; `cli_full_subcommand_parity.feature` | Declare each `verify-gcode-flags` G-code fixture explicitly in `Given` instead of synthesizing 3 unmentioned extra G-code files inside `When`. | `p45-m5` |

---

## Incoming `@ignore` BDD Feature Files (`13` New Files, `72` Scenarios Total)

| # | `.feature` File | Scenarios | Untagged In | Target Crate(s) & Capability Covered |
|---:|---|---:|---|---|
| 1 | `behavior/cad/mesh_format_edge_cases.feature` | `4` | `p45-m2` | `chip-mesh-io` — ASCII STL vs. `"solid "` binary STL, OBJ unit comments & negative relative indices, 3MF nested/mirrored winding flip, & 4 explicit malformed/unsafe mesh rejections |
| 2 | `behavior/gui/formula_functions_and_imperial_units.feature` | `4` | `p45-m2` | `chip-math` — Trig/angle/min-max/sqrt/abs expressions, imperial default-unit evaluation, 4 invalid-formula error diagnostics, & imperial feed/SFM/chipload/area formatters |
| 3 | `behavior/simulation/gcode_arcs_cycles_and_headers.feature` | `6` | `p45-m2` | `chip-gcode` — `R`-mode minor/major arcs, impossible `R`-arc faults, `G91` incremental + `G93` rotary backplot, Fusion 360 inch & cylindrical rotary headers, `G98`/`G99` cycles, & hazardous G/M code warnings |
| 4 | `behavior/sketches/hershey_fonts_snapping_and_picking.feature` | `5` | `p45-m2` | `chip-sketch` — Full lowercase/digit/punctuation pangrams across all 4 Hershey fonts, mirrored multi-line Hershey signage, 2D snap (`Grid`/`Origin`/`Endpoint`/`Midpoint`/`Center`/`Quadrant`), 2D entity picking, & empty DXF / malformed SVG rejections |
| 5 | `behavior/cad/step_surfaces_picking_and_topology.feature` | `8` | `p45-m3` | `chip-cad` — B-spline/NURBS & spherical STEP surfaces, multi-hole planar faces, nested `SRRWT` assemblies, filtered 3D picking, 4 topology expansions, extended entity measurements, Y-up→Z-up & mirror transforms, & missing/ambiguous STEP reload diagnostics |
| 6 | `behavior/project/background_dispatch_cache_and_validation.feature` | `6` | `p45-m3` | `chip-project` — `JobDispatcher` background multi-op generation with progress, clean cancellation, incremental `ToolpathCache` reuse & selective invalidation, single-fault validation rules, explicit backplot stock/tool bindings, & pure-2D sheet creation + entity reordering |
| 7 | `behavior/simulation/gpu_heightfield_cutters_and_carryover.feature` | `4` | `p45-m4` | `chip-stock` — GPU 2.5D heightfield parity vs. CPU, GPU volumetric parity & metrics across 6 shaped cutters, `fast`/`standard`/`fine` resolution tiers, & 90°-indexed multi-setup volumetric carryover |
| 8 | `behavior/cam/extended_presets_finishing_and_advisor.feature` | `6` | `p45-m4` | `chip-cam` — `OneWayConventional` facing, standard T-slot & DIN 6885 keyway presets, `BullNose` 3D finishing + cusp-height `Parallel3D`, `ExternalBoss` thread milling + `VCarve` adaptive clearing, remaining Advisor hazards & fixes, & `NarrowSlotBlocked` reach + `Rest2D` corner slowdown + staggered fixture plates |
| 9 | `behavior/automation/cli_human_output_and_errors.feature` | `5` | `p45-m5` | `chip-cli` — Non-`--json` human-readable terminal formatting across inspect/setup/op/measure/validate, catalogs (`tools`/`machines`/`posts`/`materials`/`samples`), and generate/sim/advisor/verify-gcode/post, 6 negative CLI lookup/file error exits, & `workholding add-fixture-model` + `remove` |
| 10 | `behavior/automation/mcp_http_sessions_and_errors.feature` | `5` | `p45-m5` | `chip-mcp` — Multi-session HTTP tracking (`User-Agent`, `DELETE` teardown), idle TTL expiry, chunked HTTP + `ping`/`notifications/initialized`, malformed JSON / CORS `Origin` / `Host` / invalid session rejections, & structured negative MCP tool/resource/prompt/read-only errors |
| 11 | `behavior/gui/gui_mcp_bridge_workflows.feature` | `4` | `p45-m6` | `chip-gui` (Lever A) — Live `app/mcp_bridge/*` read inspection & resources, live setup/op/fixture/keepout edits with atomic Undo/Redo, async bridge generate & simulate completion, & desktop read-only write-policy + agent status badge lifecycle |
| 12 | `behavior/gui/viewport_capture_and_gizmo_rendering.feature` | `4` | `p45-m6` | `chip-gui` (Lever B) — Headless offscreen `wgpu` viewport capture (`gui_capture_viewport`) for shaded part/stock/WCS/fixtures, toolpaths/cutter/simulated stock, boundary/keep-out/reach/measure overlays, & transform/WCS/rotary/2D-sketch gizmos |
| 13 | `behavior/gui/desktop_camera_navigation_and_panels.feature` | `11` | `p45-m7` | `chip-gui` (Lever C) — Standard camera views & ortho/persp projection, 3 CAD mouse presets, browser tree keyboard nav, interactive face-pick Lay Flat / Align Edge, viewport clamp & keep-out placement, interactive 2D sketch drawing, Preferences TOML & layout reset, Command Palette & Post Profile tabs, About modal, multi-setup Simulation Timeline & metrology cards, & Backplot Diagnostics line-jump |

---

### Milestone p45-m1 — Wave 1 Foundation: `BddDriver` Backplot/MCP/Pre-Gen Routing, Macro-Enum Guardrails & Systemic Cleanup ([`001-bdd-driver-and-macro-cleanup.md`](001-bdd-driver-and-macro-cleanup.md))
- **Driver Trait Routing (`M3`, `M6`, `L4`):** Add atomic `BddDriver` methods for standalone backplot (`run_standalone_backplot`, `attempt_open_invalid_gcode_file`), standalone read-only MCP probing (`probe_standalone_mcp_readonly_mode`), and project-wide pre-generation (`generate_project_all_setups`), eliminating hand-rolled 4-way `match world.driver_kind` switches, direct `mcp_shared` bypasses, and all `14` direct `generate_project_blocking` step calls.
- **Static Honesty Guardrails & Systemic Cleanup (`H7`, `M1`, `M7`, `M8`, `M9`, `L1`, `L3`):** Delete the unasserted `chip-tools` envelope loop from `extended_strategies_suite.rs` and move asserting unit tests into `crates/chip-tools`; freeze `OpPassModifier` and the macro-enum family (`M1`, `M7`) plus `fn try_*` side-channels (`M8`) behind compile-time/test ceiling guards while slimming the worst multi-op/model-replacement macros; split hidden rotary unwind clones (`M9`), move project synthesis out of `When` into `Given` (`L3`), and clean up single-variant `McpPromptKind`/`McpWritePolicy` (`L1`).

### Milestone p45-m2 — Wave 2A: `chip-mesh-io`, `chip-math`, `chip-gcode`, & `chip-sketch` to `>= 80%` + `H8`, `H10`, `M4` Cleanup ([`002-mesh-math-gcode-sketch-bdd.md`](002-mesh-math-gcode-sketch-bdd.md))
- **4 Core Utility Crates Past `>= 80%` (`+487` line gap closed):** Wire honest atomic steps and Rule 4 negative tests lifting `chip-mesh-io` (`63.83%` → `>= 84%`), `chip-math` (`73.76%` → `>= 83%`), `chip-gcode` (`74.66%` → `>= 84%`), and `chip-sketch` (`76.38%` → `>= 86%`).
- **Cleanup (`H8`, `H10`, `M4`) & BDD Promotion (`4` files / `19` scenarios):** Remove hidden STL/error injections from `obj-ngon-mesh` (`H8`), remove the hidden in-process Hershey loop from `cam_typography.feature` (`H10`), split the 12-fault backplot omnibus (`M4`), and untag `mesh_format_edge_cases.feature` (`4`), `formula_functions_and_imperial_units.feature` (`4`), `gcode_arcs_cycles_and_headers.feature` (`6`), and `hershey_fonts_snapping_and_picking.feature` (`5`).

### Milestone p45-m3 — Wave 2B: `chip-cad` & `chip-project` to `>= 80%` + `H9`, `H11`, `M2` Cleanup ([`003-cad-and-project-bdd.md`](003-cad-and-project-bdd.md))
- **CAD & Project Engine Past `>= 80%` (`+1,428` line gap closed):** Exercise B-spline/NURBS/spherical STEP surfaces, multi-hole faces, `SRRWT` assemblies, filtered 3D picking, 4 topology expansions, extended measurements, Y-up/mirror transforms, missing/ambiguous reload rebinding, `JobDispatcher` background execution & cancellation (`dispatcher.rs`), incremental `ToolpathCache`, single-fault validation, backplot bindings, and pure-2D project/entity reordering to lift `chip-cad` (`70.97%` → `>= 81%`) and `chip-project` (`74.86%` → `>= 83%`).
- **Cleanup (`H9`, `H11`, `M2`) & BDD Promotion (`2` files / `14` scenarios):** Remove 3 hidden STEP syntheses from the reload step (`H9`), eliminate silent 27/32 sample skipping in `builtin_sample_catalog_coverage.feature` (`H11`), fix `"attempt to unpack"` vs. `"attempt to pack"` and split `chipz-security-matrix` (`M2`), and untag `step_surfaces_picking_and_topology.feature` (`8`) and `background_dispatch_cache_and_validation.feature` (`6`).

### Milestone p45-m4 — Wave 2C: `chip-stock` & `chip-cam` to `>= 80%` + `H12`, `H13` Cleanup ([`004-stock-and-cam-bdd.md`](004-stock-and-cam-bdd.md))
- **Stock Simulation & CAM Strategies Past `>= 80%` (`+280` line gap closed):** Exercise GPU 2.5D heightfield parity, GPU shaped-cutter volumetric parity & metrics across 6 cutter classes, `fast`/`standard`/`fine` resolution tiers, 90°-indexed carryover, `OneWayConventional` facing, T-slot/keyway presets, `BullNose` cusp-height 3D finishing, `ExternalBoss` thread milling + `VCarve` adaptive clearing, remaining Advisor rules/fixes, `NarrowSlotBlocked` reach, and `Rest2D` corner slowdown to lift `chip-stock` (`79.24%` → `>= 84%`) and `chip-cam` (`79.53%` → `>= 83%`).
- **Cleanup (`H12`, `H13`) & BDD Promotion (`2` files / `10` scenarios):** Make `midpoint`/`end` scrub steps genuine with explicit `Given` crash tool (`H12`), split `multi-op-sketched-keepouts` so `When` operates on the `Given` project (`H13`), and untag `gpu_heightfield_cutters_and_carryover.feature` (`4`) and `extended_presets_finishing_and_advisor.feature` (`6`).

### Milestone p45-m5 — Wave 2D: `chip-cli` & `chip-mcp` to `>= 80%` + `H3`, `H4`, `H5`, `H6`, `L5` Cleanup ([`005-cli-and-mcp-honest-surface-bdd.md`](005-cli-and-mcp-honest-surface-bdd.md))
- **CLI & MCP Honest Surfaces Past `>= 80%` (`+1,584` line gap closed):** Exercise non-`--json` human-readable CLI output across all major subcommand groups, negative CLI error exits, `workholding add-fixture-model`/`remove`, real HTTP MCP session tracking (`transport/sessions.rs`), TTL expiry, chunked HTTP/CORS/Host/malformed-JSON guards, and structured MCP negative errors to lift `chip-cli` (`71.98%` → `>= 82%`) and `chip-mcp` (`75.27%` → `>= 84%`).
- **Cleanup (`H3`–`H6`, `L5`) & BDD Promotion (`2` files / `10` scenarios):** Route `mcp_full_surface.rs` through `BddDriver`/`DriverKind::Mcp` and remove unasserted JSON-RPC probes (`H3`), remove `docgen`/catalog padding (`H4`) and hidden sketch CLI calls (`H5`), remove fake `0`-frame `new_headless_app()` GUI parity (`H6`), declare `verify-gcode-flags` fixtures explicitly in `Given` (`L5`), and untag `cli_human_output_and_errors.feature` (`5`) and `mcp_http_sessions_and_errors.feature` (`5`).

### Milestone p45-m6 — Wave 2E: `chip-gui` Levers A & B — Live GUI–MCP Bridge & Headless Offscreen `wgpu` Viewport/Gizmos ([`006-gui-bridge-and-viewport-capture-bdd.md`](006-gui-bridge-and-viewport-capture-bdd.md))
- **Lever A (Live GUI–MCP Bridge, `~2,480` L lift) & Lever B (Offscreen `wgpu` Viewport & 7 Gizmos, `~4,750` L lift):** Drive real `app/mcp_bridge/*` UI-thread tool/resource/async-job/read-only-policy flows and real headless offscreen `wgpu` rendering (`viewport/pipeline.rs`, `scene_builders.rs`, `toolpath_instances.rs`, `tool_mesh.rs`, `sim_gpu_render.rs`, and all 7 `viewport/gizmos/*`) via `gui_capture_viewport`, asserting decoded RGBA/PNG visual pixel/region invariants (`Rule 4` negative tests).
- **BDD Promotion (`2` files / `8` scenarios):** Untag `behavior/gui/gui_mcp_bridge_workflows.feature` (`4`) and `behavior/gui/viewport_capture_and_gizmo_rendering.feature` (`4`).

### Milestone p45-m7 — Wave 2F: `chip-gui` Lever C — Atomic Desktop UX to `>= 80%` + `H1`, `H2`, `M5`, `L2` Cleanup ([`007-gui-ux-and-deep-coverage-cleanup.md`](007-gui-ux-and-deep-coverage-cleanup.md))
- **Lever C (Atomic Desktop UX, `~3,540` L lift → `chip-gui >= 80.5%`):** Drive camera presets/projection, 3 CAD mouse presets, browser keyboard nav, interactive face-pick Lay Flat/Align Edge, viewport clamp & keep-out placement, interactive 2D sketch drawing, Preferences TOML & layout reset, Command Palette & Post Profile tabs, About modal, multi-setup Simulation Timeline, and Backplot Diagnostics line-jump strictly through rendered `egui` widgets and input events with `<= 1.0 px` layout stability.
- **Cleanup (`H1`, `H2`, `M5`, `L2`) & BDD Promotion (`1` file / `11` scenarios):** Delete `deep_coverage.rs` (`H1`), eliminate direct `app.project_mut()` / `app.global_tools_mut()` / `app.prefs_mut()` Rule 7 bypasses (`H2`, `M5`), move state mutation out of `Then` in `workspace_polish.rs` (`L2`), and untag `behavior/gui/desktop_camera_navigation_and_panels.feature` (`11`).

### Milestone p45-m8 — Wave 3 Convergence: Live 4-Backend LLVM `20/20 >= 80%` Proof, BDD Honesty Audit, Spec Sync, & Phase 45 Release Gate ([`008-coverage-audit-and-release-gate.md`](008-coverage-audit-and-release-gate.md))
- **Live 4-Backend LLVM `20/20 >= 80.0%` Proof & BDD Honesty Audit:** Run `scripts/bdd_coverage.py --update-ledger` live across all 4 backends, prove every single workspace crate (`20/20`) hits `>= 80.0%` combined line coverage with exact `schema_version = 2` deduplication (`0` double-counting), and verify the mechanical BDD Honesty Audit (`deep_coverage.rs` deleted, `0` unasserted `let _ =` sweeps in `steps/`, `0` Rule 7 `app.project_mut()` bypasses, `0` driver bypasses, all `27/27` cleanup items closed).
- **Progression Refresh, Spec Sync, & Full `AGENTS.md` §4 Release Gate:** Refresh `docs/bdd-coverage.json`, `docs/progression.html`, `docs/progression-analysis.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, and `000-overview.md`, and pass every `AGENTS.md` §4 verification gate (`fmt`, `clippy`, `flatpak-portal`, `cargo deny`, `workspace` tests, 4-driver `CHIP_BDD_SEEDS=3` `bdd-report --driver all --fail-on-unsupported --fail-on-ignored`, and Python unit/parity checks).

---

## Phase Exit Criteria

- [ ] All **`27` stretched-step cleanup items** (`H1`–`H13`, `M1`–`M9`, `L1`–`L5`) are verified closed: `crates/chip-bdd/src/steps/gui/inspectors_modals/deep_coverage.rs` is deleted, zero unasserted `let _ = ...` coverage sweeps remain in `crates/chip-bdd/src/steps/`, zero Rule 7 `app.project_mut()`/`app.global_tools_mut()`/`app.prefs_mut()` mutations or internal-panel calls bypass rendered `egui` widgets, zero `world.driver` bypasses or hand-rolled 4-way `match world.driver_kind` blocks remain in step files, and static meta-audits enforce the macro-enum and `try_*` ceilings permanently.
- [ ] All **`13` new `.feature` files (`72` scenarios)** are wired across their applicable drivers with Rule 4 negative assertion tests and promoted cleanly from `@ignore` to Active, while every Rule 5 cleanup edit stays strictly within the User-Approved Cleanup Inventory with zero dropped user behaviors.
- [ ] Live 4-backend LLVM coverage in `docs/bdd-coverage.json` (`schema_version = 2`) proves **`20 / 20` workspace crates `>= 80.0%` combined line coverage** (including `chip-gui >= 80.0%` and all 10 previously under-80 non-GUI crates cleanly `>= 80.0%`), lifting `Core 18` lines `>= 82.0%` and `All 20` lines `>= 82.5%` with all mathematical deduplication proofs `true` (`0` double-counting, preserving `v0.43.0` and `v0.44.0` history monotonically, `0` local paths).
- [ ] `bdd-report --driver all --fail-on-unsupported --fail-on-ignored` passes `100%` across all four drivers (`in-process`, `cli`, `gui`, `mcp`) under `--release` `CHIP_BDD_SEEDS=3` with **`0` failed**, **`0` `@ignore`**, **`0` `@disabled`**, **`0` `Not Yet Supported`**, `0` unused bindings/variants, `0` non-`kebab-case` variants, `0` ambiguous adjacent contextual ops, and exact Rust↔Python step-stats parity (`update_progression.py --check-step-stats-parity --check-coverage-ledger`).
- [ ] `docs/progression.html`, `docs/progression-analysis.md`, `specs/10-roadmap.md`, `specs/12-behavior-testing.md`, and `000-overview.md` are synchronized with verified metrics, every relative Markdown link resolves, zero touched/new production files exceed `2,500` LOC, zero new external Rust crate dependencies are added, and the full `AGENTS.md` §4 release gate passes cleanly.
