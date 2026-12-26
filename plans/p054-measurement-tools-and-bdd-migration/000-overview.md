[Roadmap](../../specs/10-roadmap.md) | [Backlog](../../BACKLOG.md)

# Phase 54 — Command-Driven User-Facing Measurement Tools & BDD Harness Migration (Shipped — v0.54.0, p54-m1–p54-m10)

Delivers ChipCutter's complete suite of **user-facing measurement and inspection tools** across desktop GUI, headless CLI, and MCP automation—built strictly on a typed, `Serialize`/`Deserialize` **Command & Query Core Boundary** on `ProjectSession`—while migrating **100%** of the `282` internal-peeking geometric and simulation BDD `Then` handlers (`238` unique scenarios across `143` existing `.feature` files) onto real user-accessible mechanisms with **zero new external Rust crates** and **zero breaking `.chip.toml` schema changes**. Builds directly on `v0.53.0` (`af195ce1`) and consolidates three former backlog initiatives atomically moved out of [`BACKLOG.md`](../../BACKLOG.md) in this planning baseline:

- **User-Facing Geometric & Stock Measurement Tools:** Closes every GUI/CLI/MCP readout parity gap (single-setup simulation Removed/Remaining volume in the GUI HUD, resolved Setup Inspector WCS/stock/pin readout card, MCP `generate` and `cad_inspect` field parity, and CLI/MCP single planar face, edge, vertex, sketch, and mesh-point measurement) and ships all **6 new shop-floor measurement tools**:
  1. **Tool B1 — Interactive Simulated Stock Caliper & Point / Ray Depth Probe:** Stateless post-simulation point probe, multi-span caliper ray (roof + undercut cavity + floor), holding-tab bridge caliper, groove cross-section width caliper, and rotary axial-zone caliper across Heightfield, Tri-Dexel, and Cylindrical stocks—retiring three duplicated prober stacks (`chip-cli`, `chip-mcp`, `chip-bdd`) and `world.cursor.sim_plan.probe_rays`.
  2. **Tool B2 — Toolpath Geometry, Kinematics & Clearance Inspector:** Unified `ToolpathInspectionReport` surfacing spatial/rotary envelopes, distinct cutting Z levels, stepdowns, lateral stepover & theoretical cusp, entry/linking/retract/tab alignment, minimum clearances to fixtures, keep-out regions, rotary chucks, islands, walls, and relieved cutter necks, plus climb-vs.-conventional share and engagement-aware corner feedrate modulation.
  3. **Tool B3 — Setup Clearance & Layout Measurement Tool:** Part-to-part, rectangular/polar pattern, and nested sheet gap matrix, stock border margins, stock-to-fixture and fixture-to-fixture seating readouts (vise jaw engagement, parallels open channel width, V-block tangency, clamp span, 1-2-3 blocks, flip-jig dowel symmetry), and multi-body instance poses.
  4. **Tool B4 — 2D Sketch & Vector Dimension / Entity Inspector:** Evaluated per-entity geometry (bounds, segment lengths, circle diameters, bolt-circle and linear hole-pattern centers, typography stroke/cap-height/mirror state), closed outer regions & preserved inner islands, gap-healed open chains, resolved face-anchored 3D WCS plane, and inter-entity distances.
  5. **Tool B5 — Cutter, Taper & Holder Profile Caliper:** Canonical derived cutter dimensions, holder step table, and arbitrary axial height evaluation `R(dZ)` / `Dia(dZ)` with `ProfileZone` classification (`Tip`, `Flute`, `Taper`, `Neck`, `Shank`, `Holder`) backed directly by `AnalyticCutterEnvelope`.
  6. **Tool B6 — Extended CAD Entity & Surface Topology Inspector:** Per-face surface classification (`plane`, `cylinder`, `cone`, `torus`, `nurbs`), outward normal checks, surface area, inner hole loops, periodic surface seam closure, topology expansion previews, and full single-or-pair CAD entity measurement across GUI, CLI, and MCP.
- **Typed Query & Command Core Boundary (`ProjectSession::query` + `SetOperationBottomHeightWcs`):** Extends the command-based core architecture introduced in Phase 53 with a parallel read-only query boundary `ProjectSession::query(&self, query: ProjectQuery, ctx: &QueryContext<'_>) -> Result<QueryOutcome, QueryError>` in `crates/chip-project/src/query/` plus the companion mutating command `ProjectCommand::SetOperationBottomHeightWcs { setup_idx, op_idx, z_wcs }` (retiring `measure_controller.rs`'s `legacy_doc_and_history_mut()` escape hatch and ratcheting `chip-gui`'s ceiling from `106` to `105`). Every front-end (GUI, CLI, MCP, and InProcess BDD) invokes the exact same typed `Serialize`/`Deserialize` core boundary with zero duplicated probers or inspection projections.
- **Quantitative Simulation Metrics Assertions & Zero-Bypass BDD Harness Ratchet:** Introduces reusable quantitative `Then I expect that <Metric> ...` templates wired through `BddDriver::query_*`, migrates all `71` Part-A handlers (`74` scenarios) and all `211` Part-B handlers (`186` scenarios) to `0` internal-peeking geometric/simulation verifiers, and locks the achievement permanently behind `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` and an extended `crates/chip-project/tests/command_encapsulation_guard.rs`.
- **Illustrated Measurement Tutorials (`36`–`38`):** Adds three new hands-on tutorials with live headless-captured GUI screenshots and verified CLI/MCP snippets (`36-interactive-stock-caliper-and-sim-metrology.md`, `37-toolpath-geometry-and-setup-clearance-inspection.md`, `38-sketch-cutter-and-cad-topology-inspection.md`), expanding the illustrated tutorial library from `36` (`00`..=`35`) to **`39` (`00`..=`38`)** under `docs_samples_parity` enforcement.

> [!IMPORTANT]
> **Contract Stability Callout (Behavior Testing Rules — `behavior/RULES.md`):**
> By default, Phase 54 keeps **all `143` existing `.feature` files 100% contract-stable and untouched**. All `282` internal-peeking Rust `Then` handlers (`71` Part-A + `211` Part-B) are migrated *underneath* their existing Gherkin step phrases onto real `BddDriver::query_*` calls routed through `ProjectSession::query` / GUI widgets / CLI subprocesses / MCP JSON-RPC tools—driving internal-peeking geometric/simulation harness bypasses down to **`0`** with zero unintended contract churn. All **6 new user-facing measurement tools**, **reusable quantitative `Then I expect that <Metric> ...` templates**, and **single-fault negative query paths** are exercised directly across the **7 brand-new incoming `@ignore` `.feature` files** (`41` scenario blocks / `54` expanded scenarios). Rewriting existing `.feature` file prose into quantitative stat phrasing is explicitly deferred and may be opted in only with explicit user approval.

---

## Architecture & Typed Command/Query Core Boundary

```text
  Desktop GUI (`chip-gui`)          Headless CLI (`chip-cli`)          Automation (`chip-mcp`)
  ────────────────────────          ─────────────────────────          ───────────────────────
  ProjectTab::doc_session           One-shot ProjectSession::new       McpSessionState::session
   ├─ Measure Mode + Stock Caliper   ├─ `inspect [--topology]`          ├─ `cad_inspect` (parity)
   ├─ Sim HUD (+Single-Setup Vol)    ├─ `measure` (+edge/vtx/stock/     ├─ `measure` (+edge/vtx/
   ├─ Setup Inspector + Clearances   │   setup-clearances)              │   stock/layout_clearances)
   ├─ Op Toolpath Inspector Card     ├─ `setup inspect`                 ├─ `setup_inspect` / `generate`
   ├─ Sketch Dimension Inspector     ├─ `op inspect-toolpath` (NEW)     ├─ `toolpath_inspect` (NEW)
   ├─ Tool Library Axial dZ Caliper  ├─ `sketch inspect`                ├─ `sketch_inspect` (NEW)
   └─ Entity & Topology Inspector    └─ `tools inspect` (NEW)           └─ `tools_inspect` (NEW)
         │                                       │                                │
         └───────────────────────┬───────────────┴────────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────────────────────┐
              │  chip_project::ProjectSession                                    │
              │  ├─ execute(&mut self, cmd: ProjectCommand)                      │
              │  │     -> Result<CommandOutcome, CommandError>                   │
              │  │     (+ NEW SetOperationBottomHeightWcs)                       │
              │  ├─ query(&self, query: ProjectQuery, ctx: &QueryContext<'_>)    │
              │  │     -> Result<QueryOutcome, QueryError>                       │
              │  └─ All 8 typed ProjectQuery variants (Serialize + Deserialize)  │
              └──────────────────┬───────────────────────────────────────────────┘
                                 ▼
              ┌──────────────────────────────────────────────────────────────────┐
              │  Pure Read-Only Measurement & Inspection Kernels                 │
              │  ├─ chip-stock & chip-sim: stock_caliper (Point/Ray/Tabs/Groove/ │
              │  │    RotaryUZones across Heightfield, TriDexel, Cylindrical)    │
              │  ├─ chip-cam: toolpath_inspect (bounds, Z-levels, stepover/cusp, │
              │  │    entries, tabs, clearances, climb/feed, rotary envelope)    │
              │  ├─ chip-cad: cad_inspect + measure (single/pair face/edge/vtx/  │
              │  │    sketch/mesh + normals/inner-loops/periodic-seam/topology)  │
              │  ├─ chip-sketch: sketch_inspect (entities, patterns, text,       │
              │  │    regions/islands, face-anchored 3D plane, distances)        │
              │  ├─ chip-tools: tool_profile_caliper (R(dZ), Dia(dZ), zone)      │
              │  └─ chip-project: setup_clearances (part/pattern/nesting gaps,   │
              │       vise/parallels/V-block/dowel seating, multi-body poses)    │
              └──────────────────────────────────────────────────────────────────┘
```

---

## Approved Typed Query & Command Specification (`crates/chip-project/src/query/` & `session.rs`)

### Read-Only Queries (`ProjectQuery` -> `QueryOutcome` / `QueryError`)

All query requests and outcomes derive `Debug, Clone, PartialEq, Serialize, Deserialize`. `QueryContext<'a>` borrows caller-supplied transient runtime artifacts (loaded `CadDocument` map, generated `ToolpathCache` / per-op toolpaths, per-setup `SetupSimulationResult` map, global `ToolLibrary`) so `ProjectSession` stays lean and deterministic across GUI live tabs, CLI one-shot runs, MCP stateful sessions, and InProcess BDD worlds.

| # | `ProjectQuery` Variant | Primary Payload Fields | `QueryOutcome` Report | Validation Errors (`QueryError`) | Audit Group / Tool |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `InspectCadModel` | `model_key: Option<String>`, `include_topology: bool`, `expansion_seed_face: Option<u32>` | `CadModelInspectionReport` (AABB/size/Z-range, unit, per-body AABBs, face/edge counts by `SurfaceKind`/`CurveKind`, coaxial holes, mesh watertight/manifold/signed-vol, optional per-face normal/area/inner-loops/periodic-seam & topology expansion) | `ModelNotFound`, `FaceNotFound` | Part A1 + Tool B6 |
| 2 | `MeasureCad` | `setup_idx: Option<usize>`, `target_a: CadMeasureTargetSpec`, `target_b: Option<CadMeasureTargetSpec>` *(Face, Bore, Edge, Vertex, SketchEntity, MeshPoint)* | `CadMeasurementReport` (exact `f64` WCS single-entity dimensions or pair 3D/XY/dX/dY/dZ, perp gap, dihedral/supplement angle, bore pitch & wall thickness) | `SetupOutOfRange`, `ModelNotFound`, `EntityNotFound`, `IncompatibleMeasurePair` | Part A1 + Tool B6 |
| 3 | `InspectSetup` | `setup_idx: usize` | `SetupInspectionReport` (resolved WCS frame, stock AABB/OBB/cylinder, model AABB in WCS, clearance/retract heights, rotary envelope, probed pin datum offsets, placements, fixtures) | `SetupOutOfRange`, `SetupResolutionFailed` | Part A3 |
| 4 | `InspectToolpathSummary` | `setup_idx: usize`, `op_idx: Option<usize>` | `ToolpathSummaryReport` (pass count, segment breakdown by move kind, cutting/rapid distances, est cycle time, min/max feedrate, tab markers, rapid lifts, XYZ bounds) | `SetupOutOfRange`, `OperationOutOfRange`, `ToolpathNotGenerated` | Part A4 |
| 5 | `InspectToolpath` | `setup_idx: usize`, `op_idx: usize`, `include_clearances: bool` | `ToolpathInspectionReport` (full summary + spatial/rotary envelope, boundary containment margins, distinct Z levels & stepdown/stepover/cusp, entry/linking/retract/tab alignment, min clearances vs fixtures/keep-outs/chuck/islands/walls/neck, climb-vs.-conventional share & corner feed slowdown count) | `SetupOutOfRange`, `OperationOutOfRange`, `ToolpathNotGenerated` | Tool B2 |
| 6 | `QuerySimulationMetrics` | `setup_idx: Option<usize>`, `include_multi_setup: bool`, `include_surface_finish: bool` | `SimulationMetricsReport` (initial/remaining/removed vol, cycle time cut/rapid/ATC, error vol total/excess/gouge, holding stub vol, RMS/MAE/signed bias/P95/P99, in-tol %, max gouge & excess WCS locs, per-op progression, multi-setup cumulative, surface finish Vc/rubbing/dwell/spike/cusp/score, diagnostics) | `SetupOutOfRange`, `SimulationNotAvailable` | Part A2 |
| 7 | `ProbeSimulatedStock` | `setup_idx: usize`, `probe: StockCaliperProbe` *(`Point`, `Ray`, `VerifyTabs`, `GrooveSection`, `RotaryUZones`)* | `StockCaliperReport` (point Z/cut-depth/remaining-thickness/target-deviation, ray entry/exit solid spans & air-cavity heights, tab bridge height vs kerf Z, groove top/bottom width & depth, rotary axial zone min/max/mean radii) | `SetupOutOfRange`, `SimulationNotAvailable`, `InvalidProbeGeometry` | Tool B1 |
| 8 | `MeasureSetupClearances` | `setup_idx: usize` | `SetupClearanceReport` (part-to-part / rectangular & polar pattern / nested sheet gap matrix, stock border margins, vise jaw engagement, parallels open channel width, V-block seating, clamp span, 1-2-3 spacing, flip-jig dowel symmetry & part clearance, multi-body poses) | `SetupOutOfRange`, `SetupResolutionFailed` | Tool B3 |
| 9 | `InspectSketch` | `sketch_id: String`, `measure_pair: Option<(usize, usize)>`, `setup_idx: Option<usize>` | `SketchInspectionReport` (2D AABB, per-entity evaluated geometry, bolt/linear pattern hole centers, text stroke/cap-height/lines/mirror, closed regions & inner islands, open chains/healed status, resolved face-anchored 3D WCS plane, optional inter-entity center/edge distance) | `SketchNotFound`, `EntityNotFound`, `SetupOutOfRange` | Part A5 + Tool B4 |
| 10 | `InspectToolProfile` | `tool_id: String`, `probe_dz_mm: Vec<f64>` | `ToolProfileReport` (canonical derived cutting/tip/upper diameters, taper half-angle, flute/neck/shank/stickout dimensions, holder step table `(z_mm, radius_mm)`, evaluated `R(dZ)` / `Dia(dZ)` & `ProfileZone` per requested `dZ`) | `ToolNotFound`, `NegativeAxialHeight` | Tool B5 |

*(Variants 4 & 5 live together in `query/toolpath.rs` and variants 6 & 7 live together in `query/simulation.rs`, giving `10` crisp `ProjectQuery` variants across `8` domain modules under `crates/chip-project/src/query/`.)*

### Companion Mutating Command (`ProjectCommand`)

| # | `ProjectCommand` Variant | Payload Fields | `CommandOutcome` | `CommandError` | Encapsulation Impact |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 11 | `SetOperationBottomHeightWcs` | `setup_idx: usize`, `op_idx: usize`, `z_wcs: f64` | `OperationBottomHeightUpdated { setup_idx, op_idx, op_id, old_bottom_height, new_bottom_height, changed, invalidated_op_ids }` | `SetupOutOfRange`, `OperationOutOfRange`, `NonFiniteCoordinate` | Retires `measure_controller.rs:282`'s `legacy_doc_and_history_mut()`, ratcheting `chip-gui` `legacy_doc_and_history_mut` from `106` -> `105` with atomic Undo & Rest Machining invalidation |

---

## Verified LOC Headroom Guardrails (`HEAD = af195ce1` / `v0.53.0`)

Every touched or newly created `.rs` file MUST remain strictly `<= 2,500` LOC (preferring `< 2,000` LOC):

| File | Verified LOC (`af195ce1`) | Headroom to `2,500` | Phase 54 Structural Action |
| :--- | ---: | ---: | :--- |
| `crates/chip-gui/src/panels/setup_inspector/tests.rs` | `2,498` | `2` | **HARD DO-NOT-APPEND:** Put all new Setup Clearances & resolved-WCS UI tests in sibling `crates/chip-gui/src/panels/setup_inspector/clearances_tests.rs` (`p54-m2`) |
| `crates/chip-cli/src/commands/sketch.rs` | `2,385` | `115` | **MANDATORY PRE-SPLIT (`p54-m3`):** Split into `crates/chip-cli/src/commands/sketch/{mod,args,inspect,author,import}.rs` before adding `ProjectQuery::InspectSketch` routing |
| `crates/chip-gui/src/panels/operation_inspector/tests.rs` | `2,206` | `294` | Keep untouched; put all new Operation Toolpath Inspector tests in sibling `crates/chip-gui/src/panels/operation_inspector/toolpath_inspector_tests.rs` (`p54-m2`) |
| `crates/chip-mcp/src/executor/project_cad.rs` | `2,184` | `316` | **MANDATORY EXTRACTION (`p54-m4`):** Extract CAD inspect/measure & new inspection handlers into `crates/chip-mcp/src/executor/inspect_measure.rs` |
| `crates/chip-gui/src/app/pane_behavior.rs` | `2,066` | `434` | **MANDATORY EXTRACTION (`p54-m2`):** Extract B-Rep/Mesh Entity & Topology Inspector into `crates/chip-gui/src/panels/entity_inspector.rs` |
| `crates/chip-mcp/src/executor/ops_pipeline.rs` | `1,781` | `719` | Safe headroom; delegate `generate` summary & `simulate` metrology through `ProjectSession::query`, cache per-setup `sim_results` (`p54-m4`) |
| `crates/chip-cli/src/commands/validate_sim_build.rs` | `1,760` | `740` | Shrinks significantly as duplicated ray/tab/rotary probers retire into `ProjectQuery::ProbeSimulatedStock` (`p54-m3`) |
| `crates/chip-gui/src/viewport/overlays.rs` | `1,511` | `989` | Keep `< 2,000` LOC by putting the Simulated Stock Caliper overlay card in sibling `crates/chip-gui/src/viewport/stock_caliper_overlay.rs` (`p54-m2`) |
| `crates/chip-project/src/session.rs` | `1,497` | `1,003` | Safe headroom; add `query(&self, ...)` dispatcher delegating to `crates/chip-project/src/query/` + `SetOperationBottomHeightWcs` (`p54-m1`) |
| `crates/chip-gui/src/panels/simulation/ui.rs` | `1,277` | `1,223` | Safe headroom; add single-setup Removed/Remaining Volume readout card (`p54-m2`) |
| `crates/chip-gui/src/panels/tool_library/mod.rs` | `1,271` | `1,229` | Safe headroom; add axial `dZ` crosshair caliper UI backed by `ProjectQuery::InspectToolProfile` (`p54-m2`) |
| `crates/chip-gui/src/panels/diagnostics.rs` | `1,212` | `1,288` | Safe headroom; add per-op move-type, feed range, rapid-lift & bounds stats via `InspectToolpathSummary` (`p54-m2`) |
| `crates/chip-gui/src/panels/setup_inspector/mod.rs` | `1,127` | `1,373` | Safe headroom; mount `resolved_summary_card.rs` & `clearances_card.rs` (`p54-m2`) |
| `crates/chip-gui/src/panels/sketch_inspector/mod.rs` | `1,116` | `1,384` | Safe headroom; mount `dimension_inspector_card.rs` backed by `ProjectQuery::InspectSketch` (`p54-m2`) |
| `crates/chip-cad/src/measurement.rs` | `1,005` | `1,495` | Safe headroom; extend single/pair edge, vertex, sketch, mesh-point & topology helpers (`p54-m1`) |
| `crates/chip-mcp/src/executor/sim_parity.rs` | `885` | `1,615` | Shrinks/retires duplicated probers by delegating to `ProjectQuery::ProbeSimulatedStock` (`p54-m4`) |
| `crates/chip-gui/src/app/viewport_controller/measure_controller.rs` | `295` | `2,205` | Replace `legacy_doc_and_history_mut()` at line `282` with `ProjectCommand::SetOperationBottomHeightWcs` & add Simulated Stock Caliper snap mode (`p54-m2`) |

---

## 5-Wave Execution Topology & Disjoint Ownership Matrix

```text
main (v0.53.0 / af195ce1 — Phase 54 planning baseline + 7 new @ignore .feature files [54 scenarios])
 │
 ├── Wave 1 (Core Kernels & Typed Query/Command Boundary — 1 Worktree):
 │    └── p54-m1 (chip-stock, chip-sim, chip-cad, chip-sketch, chip-tools, chip-cam,
 │                crates/chip-project/src/query/* + session.rs SetOperationBottomHeightWcs)
 │
 ├── Wave 2 (3 Completely Disjoint Parallel Worktrees after p54-m1 lands):
 │    ├── p54-m2 (crates/chip-gui/ ONLY — Part A GUI parity + Tools B1–B6 UI +
 │    │           entity_inspector.rs extraction + SetOperationBottomHeightWcs + MCP bridge)
 │    ├── p54-m3 (crates/chip-cli/ + CLI reference & skills/chipcutter-cli/ ONLY —
 │    │           sketch.rs split + inspect/measure/setup/op/sketch/tools queries + retire probers)
 │    └── p54-m4 (crates/chip-mcp/ ONLY — per-setup sim_results cache + inspect_measure.rs
 │                extraction + parity updates + toolpath_inspect/sketch_inspect/tools_inspect)
 │
 ├── Wave 3 (BDD Driver Plumbing, Quant Templates, Part A + Tool B1 Migration — 1 Worktree):
 │    └── p54-m5 (crates/chip-bdd/src/driver/* + p54_types.rs + quantitative Then templates +
 │                migrate 71 Part-A handlers [34 files] & 15 Tool-B1 handlers [14 files],
 │                retire sim_plan.probe_rays & in_process_verify_tabs, untag 2 .feature files)
 │
 ├── Wave 4 (4 Completely Disjoint Parallel Worktrees — BDD Migration + Tutorials):
 │    ├── p54-m6 (Tool B2 2D/3D/boundaries/keep-out/P52 ~75 handlers;
 │    │           untag toolpath_geometry_and_clearance_inspector.feature)
 │    ├── p54-m7 (Tool B2 rotary ~54 handlers + ALL 17 Tool B3 layout clearance handlers;
 │    │           untag setup_layout_clearance_measurement.feature)
 │    ├── p54-m8 (ALL 24 Tool B4 sketch + 15 Tool B5 cutter/holder + 11 Tool B6 CAD topology
 │    │           handlers; sole owner of p50_ssot_parity.rs & step_topology_p45/surfaces.rs;
 │    │           untag 3 .feature files)
 │    └── p54-m9 (docs/tutorials/{36,37,38}-*.md + docs/images/tutorials/t{36,37,38}-*.png +
 │                docs/tutorials/README.md + docs/index.html + docs_samples_parity.rs ONLY)
 │
 └── Wave 5 (Ratchet Guards, Negative Tests, Specs, & Single-Pass Gate — 1 Worktree):
      └── p54-m10 (extend command_encapsulation_guard.rs, add harness_bypass_ratchet.rs locking
                   internal-peeking geometric/sim BDD verifiers & probe_rays to 0, add
                   p54_negative_tests.rs, sync specs/{01..06,08..13}, progression & step-graph,
                   full streamlined single-pass verification gate)
```

| Milestone | Wave | Branch / Worktree | Owned Crates & Primary Files (Strictly Disjoint Per Wave) |
| :--- | :---: | :--- | :--- |
| `p54-m1` | 1 | `phase-54-m1` / `../ChipCutter-wt-p54-m1` | `crates/chip-stock/`, `crates/chip-sim/`, `crates/chip-cad/`, `crates/chip-sketch/`, `crates/chip-tools/`, `crates/chip-cam/`, `crates/chip-project/src/{query/,session.rs,lib.rs}` |
| `p54-m2` | 2 | `phase-54-m2` / `../ChipCutter-wt-p54-m2` | `crates/chip-gui/` ONLY (`panels/entity_inspector.rs`, `panels/simulation/`, `panels/setup_inspector/{resolved_summary_card.rs,clearances_card.rs,clearances_tests.rs}`, `panels/operation_inspector/{toolpath_inspector_card.rs,toolpath_inspector_tests.rs}`, `panels/sketch_inspector/`, `panels/tool_library/`, `panels/diagnostics.rs`, `app/viewport_controller/measure_controller.rs`, `viewport/stock_caliper_overlay.rs`, `app/mcp_bridge/`) |
| `p54-m3` | 2 | `phase-54-m3` / `../ChipCutter-wt-p54-m3` | `crates/chip-cli/` + CLI Reference (`docs/cli-reference.md`, website docgen) & `skills/chipcutter-cli/` ONLY |
| `p54-m4` | 2 | `phase-54-m4` / `../ChipCutter-wt-p54-m4` | `crates/chip-mcp/` ONLY (`executor/{mod.rs,inspect_measure.rs,project_cad.rs,ops_pipeline.rs,setups_workholding.rs,sim_parity.rs}`, `catalog/`) |
| `p54-m5` | 3 | `phase-54-m5` / `../ChipCutter-wt-p54-m5` | `crates/chip-bdd/src/{driver/,world.rs,steps/p54_quant_stats.rs,steps/p54_stock_caliper.rs,steps/params/p54_params.rs}`, Part-A (`34` files) & Tool-B1 (`14` files) step files, untag `simulation_metrology_quantitative_stats.feature` & `interactive_stock_caliper.feature` |
| `p54-m6` | 4 | `phase-54-m6` / `../ChipCutter-wt-p54-m6` | `crates/chip-bdd/src/steps/{cam_2d/,cam_3d/ (non-rotary),cam_boundaries/,keepout_reach/keepout_25d_3d.rs,keepout_reach/fixtures.rs,p52_vertical_pocket.rs,p52_mesh_features.rs,p54_toolpath_inspector.rs}`, untag `toolpath_geometry_and_clearance_inspector.feature` |
| `p54-m7` | 4 | `phase-54-m7` / `../ChipCutter-wt-p54-m7` | `crates/chip-bdd/src/steps/{cam_rotary/,cam_3d/rotary.rs,cam_3d/remediation_r1_p45/rotary_stock_compose.rs,keepout_reach/keepout_rotary.rs,setups/{expanded_workholding.rs,p46_multimodel.rs,p47_nesting_patterns.rs,wizards.rs},fixture_plate.rs,orientation_workholding.rs,cad/multi_body_step.rs,p54_layout_clearances.rs}`, untag `setup_layout_clearance_measurement.feature` |
| `p54-m8` | 4 | `phase-54-m8` / `../ChipCutter-wt-p54-m8` | `crates/chip-bdd/src/steps/{sketches.rs,sketches_p44.rs,sketches_hershey_snap_p45.rs,sketches_p46.rs,p49_tapered_cutters.rs,p50_ssot_parity.rs,gui/p49_tapered_ui.rs,gui/p50_ssot_ui.rs,cam_3d/remediation_r1_p45/undercut_deburr_tools.rs,cam_2d/tools_and_fusion.rs,project_p44.rs,cad/{import.rs,mesh_edge_cases_p45.rs,mesh_formats_p44.rs,step_surfaces_extra_p45.rs,step_topology_p45/},p54_sketch_tool_cad.rs}`, untag `sketch_dimension_and_entity_inspector.feature`, `cutter_and_holder_profile_caliper.feature`, & `extended_cad_topology_and_entity_measure.feature` |
| `p54-m9` | 4 | `phase-54-m9` / `../ChipCutter-wt-p54-m9` | `docs/tutorials/{36,37,38}-*.md`, `docs/tutorials/README.md`, `docs/images/tutorials/t{36,37,38}-*.png`, `docs/index.html`, `crates/chip-gui/tests/docs_samples_parity.rs` |
| `p54-m10` | 5 | `phase-54-m10` / `../ChipCutter-wt-p54-m10` | `crates/chip-project/tests/command_encapsulation_guard.rs`, `crates/chip-bdd/tests/honesty_guards/{main.rs,harness_bypass_ratchet.rs}`, `crates/chip-bdd/src/p54_negative_tests.rs`, `specs/{01,02,03,04,05,06,08,09,10,11,12,13}`, `docs/{bdd-coverage.json,progression.html,progression-analysis.md,bdd-step-graph.html}`, `scripts/update_progression.py` |

---

## Baseline (`v0.53.0`) vs. Phase 54 Targets

| Metric | Verified `v0.53.0` Baseline (`af195ce1`) | Phase 54 Target (`p54-m10`) |
| :--- | :--- | :--- |
| Typed `ProjectSession` read-only query boundary | None (`0` `ProjectQuery` variants; duplicated probers/projections across `chip-gui`, `chip-cli`, `chip-mcp`, `chip-bdd`) | **`10` typed `ProjectQuery` variants** across `8` modules in `crates/chip-project/src/query/` + `ProjectCommand::SetOperationBottomHeightWcs` |
| Internal-peeking geometric/sim BDD `Then` handlers | **`282`** (`71` Part A + `211` Part B across `238` scenarios) + `world.cursor.sim_plan.probe_rays` bypass | **`0`** internal-peeking geometric/sim verifiers, **`0`** `sim_plan.probe_rays`, locked permanently by `harness_bypass_ratchet.rs` |
| Duplicated simulated-stock probers across front-ends | `3` separate implementations (`validate_sim_build.rs`, `sim_parity.rs`, `chip-bdd`) | **`1` canonical `chip-sim` / `ProjectQuery::ProbeSimulatedStock` kernel** (`0` duplicates enforced by `command_encapsulation_guard.rs`) |
| `chip-gui` `legacy_doc_and_history_mut` ratchet ceiling | `106` | **`105`** (tightened by `ProjectCommand::SetOperationBottomHeightWcs`) |
| Active BDD scenarios (`behavior/`) | `1,405` Active across `143` `.feature` files (`0` `@ignore`, `0` `@disabled`, `0` NYS) | **`1,459` Active across `150` `.feature` files** (`+54` incoming scenarios across `7` new files; all `143` existing `.feature` files contract-stable; `0` `@ignore`, `0` `@disabled`, `0` NYS) |
| Static Honesty Guards (`honesty_guards/`) | `17 / 17` passing (`0` allowlists) | **`18 / 18` passing (`0` allowlists)** including `harness_bypass_ratchet.rs` |
| Production `.rs` file size ceiling (`<= 2,500` LOC) | `0` files `> 2,500` LOC (tight headroom in `sketch.rs` `2,385`, `setup_inspector/tests.rs` `2,498`) | **`0` files `> 2,500` LOC** (`sketch.rs` split, `inspect_measure.rs` & `entity_inspector.rs` extracted) |
| Illustrated tutorials (`docs/tutorials/`) | `36` (`00`..=`35`) | **`39` (`00`..=`38`, `+3` measurement & inspection tutorials with live GUI screenshots and CLI/MCP snippets)** |
| External Rust dependencies (`cargo deny check`) | `0` new deps | **`0` new external Rust dependencies** |

---

## Incoming `@ignore` BDD Scenario Inventory (`54` Expanded Scenarios Across `7` New Files)

All incoming scenarios are authored with `@ignore` at the Phase 54 planning baseline, strictly follow the behavior testing rules ([`behavior/RULES.md`](../../behavior/RULES.md)) using pure CNC Machinist vocabulary (zero internal Rust, crate, graphics-API, or flag jargon), monotonic `Given* -> When+ -> Then+` flow, single-target `When`, atomic current-state `Then`, independent randomized variables with explicit inequality where ranges overlap, separated positive/negative and standalone Undo scenarios, and pass **`17 / 17` `honesty_guards`** at **`0` allowlists** from Day 1:

| Feature File | Persona | Blocks | Expanded `@ignore` Scenarios | Untagged In |
| :--- | :--- | ---: | ---: | :--- |
| [`behavior/simulation/simulation_metrology_quantitative_stats.feature`](../../behavior/simulation/simulation_metrology_quantitative_stats.feature) | CNC Machinist | 5 | `6` | `p54-m5` |
| [`behavior/simulation/interactive_stock_caliper.feature`](../../behavior/simulation/interactive_stock_caliper.feature) | CNC Machinist | 6 | `8` | `p54-m5` |
| [`behavior/cam/toolpath_geometry_and_clearance_inspector.feature`](../../behavior/cam/toolpath_geometry_and_clearance_inspector.feature) | CNC Machinist | 7 | `9` | `p54-m6` |
| [`behavior/setups/setup_layout_clearance_measurement.feature`](../../behavior/setups/setup_layout_clearance_measurement.feature) | CNC Machinist | 6 | `6` | `p54-m7` |
| [`behavior/sketches/sketch_dimension_and_entity_inspector.feature`](../../behavior/sketches/sketch_dimension_and_entity_inspector.feature) | CNC Machinist | 6 | `6` | `p54-m8` |
| [`behavior/cam/cutter_and_holder_profile_caliper.feature`](../../behavior/cam/cutter_and_holder_profile_caliper.feature) | CNC Machinist | 4 | `8` | `p54-m8` |
| [`behavior/cad/extended_cad_topology_and_entity_measure.feature`](../../behavior/cad/extended_cad_topology_and_entity_measure.feature) | CNC Machinist | 7 | `11` | `p54-m8` |
| **Total** | | **41** | **`54`** | All untagged to `0` `@ignore` by `p54-m8` |

---

## Milestones

### Milestone p54-m1 — Typed `ProjectSession::query` Core Boundary & Measurement Kernels ([`001-query-core-and-measurement-kernels.md`](001-query-core-and-measurement-kernels.md))
- Build pure, UI-agnostic measurement and inspection kernels in `chip-stock`, `chip-sim`, `chip-cad`, `chip-sketch`, `chip-tools`, and `chip-cam` covering all Part-A readout parity fields and Tools B1–B6.
- Introduce `crates/chip-project/src/query/` (`ProjectQuery`, `QueryContext`, `QueryOutcome`, `QueryError`) on `ProjectSession::query(&self, ...)` plus `ProjectCommand::SetOperationBottomHeightWcs`, backed by exhaustive `serde_json` round-trip and negative validation unit tests.

### Milestone p54-m2 — Desktop GUI Measurement Tools, HUD Parity, & Entity Inspector Extraction ([`002-gui-measurement-tools-and-parity.md`](002-gui-measurement-tools-and-parity.md))
- Deliver Part-A GUI parity (single-setup Removed/Remaining Volume in Sim HUD, resolved Setup Inspector WCS/stock/pin card, Diagnostics move/feed/bounds summary) and Tools B1–B6 UI (Interactive Simulated Stock Caliper in Measure mode + overlay card, Operation Toolpath Inspector card, Setup Layout Clearances card, Sketch Dimension Inspector, Tool Library axial `dZ` caliper, and extracted `panels/entity_inspector.rs`).
- Migrate `measure_controller.rs:282` (`Set Op Bottom Z`) onto `ProjectCommand::SetOperationBottomHeightWcs`, forward `active_result` over the embedded MCP bridge, and keep `setup_inspector/tests.rs` untouched (`clearances_tests.rs` & `toolpath_inspector_tests.rs`).

### Milestone p54-m3 — CLI Measurement Tools, `sketch.rs` Modular Split, & Prober Retirement ([`003-cli-measurement-tools-and-sketch-split.md`](003-cli-measurement-tools-and-sketch-split.md))
- Pre-split `crates/chip-cli/src/commands/sketch.rs` (`2,385` LOC) into `commands/sketch/{mod,args,inspect,author,import}.rs` before routing `inspect`, `measure`, `setup inspect`, new `op inspect-toolpath`, `sketch inspect`, and new `tools inspect` through `ProjectSession::query`.
- Retire duplicated simulation-time stock probers in `validate_sim_build.rs` and synchronize CLI Reference docs & `skills/chipcutter-cli/` so `cli_docs_parity` and `cli_skill_parity` pass cleanly.

### Milestone p54-m4 — MCP Measurement Tools, Per-Setup Simulation Cache, & `inspect_measure.rs` Extraction ([`004-mcp-measurement-tools-and-sim-cache.md`](004-mcp-measurement-tools-and-sim-cache.md))
- Add a per-setup `sim_results` cache on `McpSessionState` so stateless post-simulation `measure(source="simulated_stock", ...)` and metrology queries work interactively after `simulate`, extract `crates/chip-mcp/src/executor/inspect_measure.rs` from `project_cad.rs` (`2,184` LOC), and retire duplicated probers in `sim_parity.rs`.
- Close all MCP parity gaps (`cad_inspect`, `measure`, `setup_inspect`, `generate`) and add three read-only core MCP tools (`toolpath_inspect`, `sketch_inspect`, `tools_inspect`) backed directly by `ProjectSession::query`.

### Milestone p54-m5 — BDD 4-Driver Query Plumbing, Quantitative Stat Templates, Part-A & Tool-B1 Migration ([`005-bdd-drivers-quant-stats-and-stock-caliper.md`](005-bdd-drivers-quant-stats-and-stock-caliper.md))
- Add `BddDriver::query_*` methods across all 4 drivers (`InProcess`, `CLI`, `GUI`, `MCP`) with `driver/p54_types.rs` and reusable quantitative `Then I expect that <Metric> ...` templates.
- Migrate all `71` Part-A handlers (`34` step files) and all `15` Tool-B1 handlers (`14` step files), retire `world.cursor.sim_plan.probe_rays` and `in_process_verify_tabs`, and untag `simulation_metrology_quantitative_stats.feature` (`6` scenarios) & `interactive_stock_caliper.feature` (`8` scenarios).

### Milestone p54-m6 — BDD Toolpath Inspector Migration: 2D, 3D, Boundaries, Keep-Outs, & P52 ([`006-bdd-toolpath-inspector-2d-3d-migration.md`](006-bdd-toolpath-inspector-2d-3d-migration.md))
- Migrate ~`75` Tool-B2 internal-peeking `Then` handlers across 2D, 3D, boundaries, keep-out/fixture avoidance, and vertical-pocket/mesh-2.5D step modules onto `BddDriver::query_toolpath_inspection`.
- Wire and untag `toolpath_geometry_and_clearance_inspector.feature` (`9` scenarios) across all 4 drivers.

### Milestone p54-m7 — BDD Toolpath Rotary & Setup Layout Clearance Migration ([`007-bdd-toolpath-rotary-and-layout-clearances.md`](007-bdd-toolpath-rotary-and-layout-clearances.md))
- Migrate ~`54` Tool-B2 rotary `Then` handlers onto `BddDriver::query_toolpath_inspection` and all `17` Tool-B3 setup layout/fixture/nesting/pattern/multi-body clearance handlers onto `BddDriver::query_setup_clearances`.
- Wire and untag `setup_layout_clearance_measurement.feature` (`6` scenarios) across all 4 drivers.

### Milestone p54-m8 — BDD Sketch Dimension, Cutter Caliper, & Extended CAD Topology Migration ([`008-bdd-sketch-cutter-and-topology-migration.md`](008-bdd-sketch-cutter-and-topology-migration.md))
- Migrate all `24` Tool-B4 sketch handlers, all `15` Tool-B5 cutter/holder profile handlers, and all `11` Tool-B6 extended CAD topology handlers (sole Wave 4 owner of `p50_ssot_parity.rs` and `step_topology_p45/surfaces.rs`) onto `BddDriver::query_sketch_inspection`, `query_tool_profile`, `query_cad_inspection`, and `query_cad_measure`.
- Wire and untag `sketch_dimension_and_entity_inspector.feature` (`6`), `cutter_and_holder_profile_caliper.feature` (`8`), and `extended_cad_topology_and_entity_measure.feature` (`11` scenarios, including standalone Undo for `SetOperationBottomHeightWcs`).

### Milestone p54-m9 — Illustrated Measurement Tutorials & GUI Screenshot Capture ([`009-measurement-tutorials-and-screenshots.md`](009-measurement-tutorials-and-screenshots.md))
- Author three illustrated tutorials (`36-interactive-stock-caliper-and-sim-metrology.md`, `37-toolpath-geometry-and-setup-clearance-inspection.md`, `38-sketch-cutter-and-cad-topology-inspection.md`) covering all six new measurement tools and quantitative simulation metrology across GUI, CLI, and MCP (`TUTORIAL_AUTHORING.md` compliant).
- Capture headless `xvfb-run` GUI screenshots (`t36-*.png`–`t38-*.png`), index all three tutorials in `docs/tutorials/README.md` and `docs/index.html`, and update `docs_samples_parity.rs` (`36 -> 39` tutorials).

### Milestone p54-m10 — Harness-Bypass Ratchet, Encapsulation Extension, Negative Tests, Specs, & Convergence Gate ([`010-ratchet-guards-specs-and-gate.md`](010-ratchet-guards-specs-and-gate.md))
- Extend `crates/chip-project/tests/command_encapsulation_guard.rs` (zero duplicated stock probers + tightened `chip-gui` `legacy_doc_and_history_mut <= 105` ceiling) and add `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` locking internal-peeking geometric/simulation BDD verifiers and `sim_plan.probe_rays` permanently to `0`.
- Add deterministic negative-assertion unit tests in `crates/chip-bdd/src/p54_negative_tests.rs`, synchronize `specs/{01,02,03,04,05,06,08,09,10,11,12,13}`, refresh progression & step-graph artifacts, and pass the full streamlined single-pass verification gate.

---

## Phase Exit Criteria

- [x] `ProjectSession::query(&self, ProjectQuery, &QueryContext<'_>) -> Result<QueryOutcome, QueryError>` serves all `10` typed query variants across `crates/chip-project/src/query/`, and `ProjectCommand::SetOperationBottomHeightWcs` executes with atomic Undo and Rest Machining invalidation (`p54-m1`).
- [x] All Part-A parity readouts and all `6` Part-B user-facing measurement tools are shipped across `chip-gui` (`p54-m2`), `chip-cli` (`p54-m3`), and `chip-mcp` (`p54-m4`), with `commands/sketch.rs` split, `inspect_measure.rs` & `entity_inspector.rs` extracted, `sim_results` cached per setup in `McpSessionState`, and `0` duplicated stock probers across crates.
- [x] All `282` internal-peeking geometric/simulation BDD `Then` handlers (`71` Part-A + `211` Part-B) are migrated onto `BddDriver::query_*`, `world.cursor.sim_plan.probe_rays` and `in_process_verify_tabs` are retired, and all `143` pre-existing `.feature` files remain contract-stable (`p54-m5`–`p54-m8`).
- [x] All `54` incoming `@ignore` scenarios across the `7` new `.feature` files are wired and untagged across all 4 drivers (`1,459` Active scenarios across `150` `.feature` files; `0` `@ignore`, `0` `@disabled`, `0` `Not Yet Supported`), backed by deterministic negative-assertion verifiers in `crates/chip-bdd/src/p54_negative_tests.rs` (`p54-m5`–`p54-m8`, `p54-m10`).
- [x] Three illustrated measurement tutorials (`36`–`38`) with headless-captured GUI screenshots and verified CLI/MCP snippets are indexed in `docs/tutorials/README.md` and `docs/index.html` with `docs_samples_parity` passing at `39` tutorials (`p54-m9`).
- [x] `command_encapsulation_guard.rs` enforces zero duplicated probers and `chip-gui` `legacy_doc_and_history_mut <= 105`, and `crates/chip-bdd/tests/honesty_guards/harness_bypass_ratchet.rs` locks internal-peeking geometric/simulation BDD verifiers to `0` (`18 / 18` `honesty_guards` at `0` allowlists) (`p54-m10`).
- [x] Streamlined single-pass verification gate passes cleanly (`cargo fmt`, dual `cargo clippy`, dual `cargo deny`, deduplicated workspace tests, `chip-bdd` unit/meta/`honesty_guards`, single-pass `scripts/bdd_coverage.py --update-ledger`, parallel `bdd-report --driver all --seed-offset 1 --seeds 2`, progression & step-graph `--check`, Python tests), with `<= 2,500` LOC across every `.rs` source file, `0` new external crates, and synchronized `specs/{01,02,03,04,05,06,08,09,10,11,12,13}` (`p54-m10`).

### Verified Phase 54 Convergence Metrics (`p54-m10`)
- **4-Driver BDD Parity (3 Seeds):** **`4,146 / 4,146`** per seed (`in-process 1,157`, `cli 941`, `gui 1,190`, `mcp 858`) = **`12,438 / 12,438`** over 3 seeds (`0` failed, `0` `@ignore`, `0` `@disabled`, `0` NYS; `1,459` Active scenarios / `594` outline rows across `150` `.feature` files; `0` edits to all `143` pre-existing `.feature` files).
- **Ratchet Guards:** `command_encapsulation_guard` **`4 / 4` PASS** (`chip-gui`: `32/105/20/3`, `chip-cli`: `2/0/4/51`, `chip-mcp`: `3/0/34/1`, `0` duplicated stock probers); `honesty_guards` **`18 / 18` PASS** (`0` allowlists, `0` retired `sim_plan` / `in_process_*` bypasses, `0` internal geometric/simulation peeks in `Then` verifiers); `p54_negative_tests` **`8 / 8` PASS**.
- **Command Architecture Burndown (`v0.52.0` → `v0.53.0` → `p54-m10`):** Total direct sites `791 → 678 → 478` (`-313` vs `v0.52.0`), command/query-routed sites `0 → 61 → 668` (**`58.3%`** command/query-routed: GUI `25.9%`, CLI `30.5%`, MCP `42.4%`, BDD Steps `71.5%`).
- **Live 4-Backend LLVM Coverage (`rustc 1.101.0` / `LLVM 23.1.8`):** **Core 18: `80.29%` lines** (`168,515 / 209,870`, `+5,651` covered) / **`60.49%` branches** (`27,253 / 45,052`, `+0.19 pp`); **All 20: `80.36%` lines** (`177,666 / 221,099`) / **`60.35%` branches** (`27,967 / 46,338`, `+0.18 pp`); `14 / 20` crates `>= 80.0%`; `5 / 5` exact deduplication proofs (`0` double-counting); `20` monotonic ledger entries.
- **Modularity & Hygiene:** `0` `.rs` files `> 2,500` LOC (max production non-test file `2,269` LOC `crates/chip-stock/src/gpu/tridexel.rs`; max overall `2,498` LOC `setup_inspector/tests.rs`), `0` new external Rust crates, `39 / 39` illustrated tutorials (`docs_samples_parity`), `56` core / `65` GUI MCP tools.
