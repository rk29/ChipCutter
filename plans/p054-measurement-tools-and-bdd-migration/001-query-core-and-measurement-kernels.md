[Phase 54 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p54-m1 — Typed `ProjectSession::query` Core Boundary & Measurement Kernels

**Wave:** 1 *(Foundation — lands first on the Phase 54 branch before Wave 2 fans out into 3 completely disjoint front-end worktrees)*
**Branch / Worktree:** `phase-54-m1` / `../ChipCutter-wt-p54-m1`

---

## 1. Goal

Build the pure, UI-agnostic measurement and inspection kernels across ChipCutter's core domain crates (`chip-stock`, `chip-sim`, `chip-cad`, `chip-sketch`, `chip-tools`, `chip-cam`) and expose them exclusively through a unified, `Serialize`/`Deserialize` read-only query boundary on `ProjectSession` (`crates/chip-project/src/query/`) alongside the companion mutating command `ProjectCommand::SetOperationBottomHeightWcs`. Every GUI panel, CLI subcommand, MCP tool, and InProcess BDD driver in Waves 2–4 consumes this exact core boundary with zero duplicated probers or ad-hoc inspection projections.

---

## 2. Scope & Ownership

- **Core Measurement & Inspection Kernels (Pure Rust, Zero New External Crates):**
  - `crates/chip-stock/` & `crates/chip-sim/` *(Tool B1 — Stock Caliper Kernel)*:
    - Add a canonical `stock_caliper` module supporting stateless post-simulation queries over `HeightfieldStock`, `TriDexelStock`, and `CylindricalStock` (regardless of whether CPU or GPU produced the final `SetupSimulationResult`):
      - `Point`: surface `(X, Y, Z)` WCS (or rotary `(U, theta_deg, R)`), remaining material thickness `mm`, cut depth from raw stock top `mm`, and signed deviation vs. target CAD `mm`.
      - `Ray`: multi-span solid entry/exit intervals `(entry_wcs, exit_wcs, thickness_mm)` and intermediate air-gap cavity heights/widths (capturing roof + T-slot/dovetail undercut cavity + floor in one call).
      - `VerifyTabs`: holding-tab bridge Z height vs. adjacent kerf Z floor and residual stock bottom clearance across every configured tab marker.
      - `GrooveSection`: cross-section groove top width, bottom width, and depth across a specified cut section line.
      - `RotaryUZones`: axial-zone min/max/mean remaining radius across user-specified `(u_min, u_max)` intervals on cylindrical stock.
    - Unify `SimulationMetricsReport` projection from `SetupSimulationResult` (including single-setup `initial/remaining/removed_volume_mm3`, error volume breakdown, holding stub volume, RMS/MAE/signed bias/P95/P99, in-tol %, max gouge & excess WCS coordinates, per-op progression, multi-setup cumulative totals, surface finish Vc/rubbing/dwell/spike/cusp/score, and diagnostics).
  - `crates/chip-cad/src/measurement.rs` (`1,005` LOC) & `crates/chip-cad/src/inspect_report.rs` *(NEW, Part A1 + Tool B6)*:
    - Extend `measure_single` / `measure_pair` to support single planar face (WCS Z, normal, area), linear/circular edge (length, arc radius/diameter, center), vertex XYZ, sketch entity, and mesh surface point targets plus edge-to-edge, point-to-point, sketch-to-CAD, and mesh-point-to-point pairs.
    - Add canonical `CadModelInspectionReport` builder covering AABB/size/Z-range, detected & applied unit, per-body AABBs, face counts by `SurfaceKind` (`plane`, `cylinder`, `cone`, `torus`, `nurbs`/`freeform`), coaxial logical holes, edge counts by `CurveKind`, mesh watertight/manifold/signed volume, and optional topology detail (`include_topology: true`: per-face outward normal orientation check, area, inner hole loop count, periodic boundary closure flag, and topology expansion preview for `coplanar`, `tangent_chain`, `coaxial_holes`, `pocket_walls`).
  - `crates/chip-sketch/src/inspect.rs` *(NEW, Part A5 + Tool B4)*:
    - Add canonical `SketchInspectionReport` evaluator reporting 2D AABB, per-entity evaluated geometry (kind, local AABB, segment length, arc radius, circle center & diameter, bolt-circle and linear pattern evaluated hole center list, typography stroke vs. outline mode, cap height, line count, mirror flag), closed-region outer loops & preserved inner-island counts, open-chain count & endpoint-healed flag, resolved 3D WCS plane `(origin, normal, z_wcs)` for face-anchored sketches, and exact inter-entity center/edge distance.
  - `crates/chip-tools/src/caliper.rs` *(NEW, Tool B5)*:
    - Add `ToolProfileReport` and `ProfileZone` (`Tip`, `Flute`, `Taper`, `Neck`, `Shank`, `Holder`) backed directly by `AnalyticCutterEnvelope` and `revolved_assembly_profile()`: canonical derived dimensions (cutting/tip/upper diameter, taper half-angle / included angle, flute/neck/shank/stickout dimensions), holder step table `(z_mm, radius_mm)`, and arbitrary axial evaluation `R(dZ)` / `Dia(dZ)` + `ProfileZone` (rejecting negative `dZ` with a typed error).
  - `crates/chip-cam/src/toolpath_inspect.rs` *(NEW, Part A4 + Tool B2)*:
    - Add `ToolpathSummaryReport` and `ToolpathInspectionReport` over `GeneratedToolpath` + `ResolvedSetup` + `Operation`:
      1. Spatial `(X, Y, Z)` and rotary `(A/B angle, radial R, axial U)` cutting & rapid envelopes plus containment margins against boundary/stock/silhouette (`max_outside_mm`, `min_margin_mm`).
      2. Distinct cutting Z-level list, stepdown min/max/uniformity, lateral stepover min/max/median, and theoretical cusp height.
      3. Entry/linking/retract/tab audit: detected entry modes (`HelicalRamp`, `OpenAir`, `LinearRamp`, `PreDrill`, `CenterBore`), helical pitch & orbit radius, min/max retract & rapid Z, rapid-lift count, and tab ramp alignment (`tab_marker_vs_ramp_center_err_mm`, `min_tab_bridge_z`).
      4. Minimum clearances (`include_clearances: true`): exact 3D/XY/Z minimum clearance from cutting and rapid moves to enabled fixtures, keep-out regions, rotary chuck/tailstock, islands, vertical walls, and relieved cutter necks.
      5. Kinematics & direction: climb-vs.-conventional cutting share `%`, feedrate min/median/max, corner-slowdown count, drill cycle kinds & tip breakthrough depth, cutter-comp (`G41`/`G42`) & arc-plane counts, and V-carve corner ramp angle.

- **Typed Query & Command Boundary on `ProjectSession` (`crates/chip-project/`):**
  - `crates/chip-project/src/query/` *(NEW modular directory, every file `< 700` LOC)*:
    - `mod.rs`: `ProjectQuery` (all `10` variants), `QueryContext<'a>`, `QueryOutcome`, `QueryError` (`thiserror::Error` + serde-friendly error codes), and dispatch entry point called by `ProjectSession::query(&self, query: ProjectQuery, ctx: &QueryContext<'_>) -> Result<QueryOutcome, QueryError>`.
    - `cad.rs`: `InspectCadModel` & `MeasureCad`.
    - `setup.rs`: `InspectSetup` (canonical `ResolvedSetup` readout).
    - `clearances.rs`: `MeasureSetupClearances` (Tool B3 — part-to-part/pattern/nesting gap matrix, stock border margins, vise/parallels/V-block/clamp/1-2-3/flip-jig dowel seating & symmetry, multi-body poses).
    - `toolpath.rs`: `InspectToolpathSummary` & `InspectToolpath`.
    - `simulation.rs`: `QuerySimulationMetrics` & `ProbeSimulatedStock`.
    - `sketch.rs`: `InspectSketch`.
    - `tool.rs`: `InspectToolProfile`.
  - `crates/chip-project/src/session.rs` (`1,497` LOC -> target `<= 1,750` LOC):
    - Add `pub fn query(&self, query: ProjectQuery, ctx: &QueryContext<'_>) -> Result<QueryOutcome, QueryError>`.
    - Add `ProjectCommand::SetOperationBottomHeightWcs { setup_idx: usize, op_idx: usize, z_wcs: f64 }` returning `CommandOutcome::OperationBottomHeightUpdated { ... }` and rejecting non-finite `z_wcs` or out-of-range setup/op indices *before* recording Undo history, with Rest Machining upstream DAG invalidation matching existing operation commands.
  - `crates/chip-project/src/lib.rs` (`110` LOC):
    - Export `query::{ProjectQuery, QueryContext, QueryError, QueryOutcome, ...}` and all report structs cleanly.

- **Exhaustive Unit & Serde Tests:**
  - Deterministic `serde_json` round-trip tests for every `ProjectQuery`, `QueryOutcome`, and `ProjectCommand::SetOperationBottomHeightWcs` variant.
  - Positive + negative unit tests for every kernel (stock caliper spans on T-slot undercuts & holding tabs, toolpath Z-levels/clearances/entry/climb/feed, setup nesting/polar/vise/dowel clearances, sketch bolt-circle/text/islands/face-plane, cutter `R(dZ)` & `ProfileZone` across all 11 cutter kinds, extended CAD normals/inner-loops/single-edge/vertex measure, and `SetOperationBottomHeightWcs` atomic Undo + non-finite rejection).

- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-stock -p chip-sim -p chip-cad -p chip-sketch -p chip-tools -p chip-cam -p chip-project --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked -p chip-stock -p chip-sim -p chip-cad -p chip-sketch -p chip-tools -p chip-cam -p chip-project --all-targets -- -D warnings
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-project --test command_encapsulation_guard
wc -l crates/chip-project/src/session.rs crates/chip-project/src/query/*.rs crates/chip-cad/src/measurement.rs
```
