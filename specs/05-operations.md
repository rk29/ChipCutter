# 05 — 2.5D, 3-Axis, & 4th-Axis Machining Operations & Toolpath Algorithms

## Operation Lifecycle & Common Architecture (`chip-cam`)

### Explicit State Machine (`OperationStatus`)
`OperationStatus` has five runtime states: `Dirty`, `Generating`, `Clean`, `Error { message }`, and `NeedsRepick { message }`:

```mermaid
stateDiagram-v2
    [*] --> Dirty : Created / Parameter Edited / CAD or Sketch Changed
    Dirty --> Generating : User triggers Generate (Ctrl+G)
    Generating --> Clean : Valid Toolpath + CL-Data Cached
    Generating --> Dirty : Cancelled or Edited Mid-Run
    Generating --> Error : Invalid Geometry / Empty Toolpath / Validation Failure
    Clean --> Dirty : Parameter, Tool, Setup, Upstream Rest Op, or CAD/Sketch Changed
    Clean --> NeedsRepick : STEP Reload Fails / Ambiguous Topology Re-Match
    Dirty --> NeedsRepick : STEP Reload Fails / Ambiguous Topology Re-Match
    Error --> Dirty : Parameter or Selection Updated
    NeedsRepick --> Dirty : Geometry Re-Picked or Cleared
```
- Operations can also be toggled **Suppressed / Enabled** (suppressed operations are skipped during toolpath generation, simulation, Rest Machining coverage, and G-code post-processing).
- Operations inside a Setup can be reordered via drag-and-drop in the CAM tree (automatically marking downstream `FromPrecedingOperations` Rest Machining operations `Dirty` when cut order changes).

### Common Operation Parameters
Every operation shares five standardized parameter groups (plus optional `avoid: AvoidRegionConfig` and `rotary: OperationRotaryMode`):
1. **Tool & Feeds/Speeds:** Selected `ToolId`, optional `PresetId`, and local overrides (`RPM`, `feed`, `plunge`, `ramp`, `lead`, `stepdown`, `stepover`, `coolant`) exposed directly in the Operation Inspector `[Tool]` tab alongside full preset/tool CRUD in the Tool Library Manager (*Phase 24*).
2. **Geometry:** Ordered list of `GeometrySelectionItem` selections from either **3D STEP B-Rep topology** (`PlanarFace`, `ClosedLoop`, `OpenChain`, `CylindricalHole`) or **2D `SketchLayer` entities** (`SketchRegion`, `SketchEntity`, `SketchLayerAll`), all normalizing into CAD-agnostic `ExtractedFeature25D` primitives with chain direction arrows and side flip toggles visible in the viewport.
3. **Heights:** `Clearance`, `Retract`, `Feed`, `Top`, and `Bottom` Z heights (each referencing Setup planes, Selection, Stock, or Model + signed offset expression).
4. **Passes (`PassesParams`):** Multiple Z stepdowns (`max_stepdown`, optional `even_stepdowns` boolean), `stock_to_leave_radial`, `stock_to_leave_axial`, **Rest Machining** (`rest_machining: RestMachiningConfig`, consumed by 2.5D `Pocket2D`/`Adaptive2D` and `Contour2D`, plus 3D `Adaptive3D`, `Waterline3D`, `Parallel3D`, and `Scallop3D` rest/carryover stock; `VCarve` instead performs internal Stage 1 -> Stage 2 swept subtraction when `clearing_tool_id` is set), engagement-aware `feed_optimization: FeedOptimizationConfig`, opt-in `avoid_model_overhangs` 3D overhang avoidance on 2.5D strategies (`false` by default for byte-identical legacy projects), and strategy-specific finishing pass parameters (including `Contour2DParams::finish_feed_mm_min`, `AdaptiveClearingParams` trochoidal/micro-lift controls, `DrillBoreParams` G82 dwell / G73 chip-break / peck decay / helical bore finish parameters, and `VCarveParams::clearing_preset_id`).
5. **Linking (`LinkingParams`):** Safe retract policy (`RetractPolicy::{MinimumRetract, FullClearance}`), entry strategy (`EntryStrategy::{HelicalRamp, LinearRamp, Plunge, PreDrilled { point_wcs }}`), `seam_overlap`, and independent horizontal/vertical lead-in and lead-out arcs/lines (`LeadConfig`).

---

## 2.5D Operation Specifications

### 1. Facing (`OperationKind::Facing`)
Surfaces the top of the stock down to a flat target Z face (typically `Model Top` or `WCS Origin`).
- **Geometry & Cutting Area (`MachiningBoundaryConfig` — *Phase 22*):** Uses the shared `MachiningBoundaryConfig` supporting all 4 `MachiningBoundaryMode` variants (`StockBox` *(default)*, `ModelBoundingBox`, `ModelSilhouette` via true projected 2D mesh silhouette, and `SelectedRegions` clipping facing scanlines to exact selected planar face polygons + raised islands instead of collapsing selections to an `Aabb2`), paired with `ToolContainmentMode` (`ToolOutsideBoundary` default for clean edge roll-off, `ToolCenterOnBoundary`, `ToolInsideBoundary`) and signed `boundary_offset`.
- **Parameters (`FacingParams`):**
  - `pass_direction_deg` (default `0°` along X) and `auto_longest_axis` (default `true`)
  - `stepover` (default `0.7 * tool_d`)
  - `pass_extension` (distance cutter center extends past stock edge before turning around, default `0.55 * tool_d`)
  - `cut_mode`: `FacingCutMode::{BothWaysZigZag, OneWayClimb, OneWayConventional}` (`BothWaysZigZag` default with smooth U-turn `G2`/`G3` linking arcs)
  - `max_stepdown` & optional `finishing_stepdown`

---

### 2. 2D Contour / Profile (`OperationKind::Contour2D`)
Cuts along closed loops or open chains (from 3D B-Rep edges or 2D Sketch curves) on the outside, inside, or centerline.
- **Cutting Area Controls (*Phase 22*):** Supports optional `clip_to_stock_bounds` (clipping generated 2D profile toolpaths strictly within the Setup Stock XY footprint) and `open_chain_extension` (tangentially extending open profile start/end segments past stock edges for clean lead-in/lead-out entry).
- **Compensation (`ContourCompensation`):** Computer-calculated (`LeftClimb`, `RightConventional`, `CenterOff`) using exact tool radius + `stock_to_leave_radial`. *(Optional `wear_comp_metadata` cutter compensation flag `G41`/`G42` metadata in CL-data for LinuxCNC).*
- **Passes (`Contour2DParams`):**
  - **Depth Passes:** `max_stepdown` (with `even_stepdowns` option) OR continuous `continuous_spiral_ramp` around closed contours.
  - **Side Roughing + Finishing:** `roughing_passes` count + `roughing_stepover`, followed by optional `finish_passes` at `finish_stepover` and `finish_feed_mm_min`, plus `repeat_finish_pass` (spring pass).
  - **Corner Rest Machining:** When Rest Machining is enabled on a 2D Contour, restricts profiling/multipass roughing solely to tight inside corners and narrow channels left uncut by the larger reference tool or preceding roughing operations (entering and exiting each corner segment via smooth tangential arcs).
- **Entry & Exit (`LeadConfig` & `LinkingParams`):**
  - Horizontal lead-in/lead-out arc (`LeadConfig::{horizontal_radius, horizontal_sweep_deg}`) + linear tangent segment (`LeadConfig::linear_length`), plus vertical arc (`LeadConfig::vertical_radius`).
  - Overlap distance at contour seam (`LinkingParams::seam_overlap`, default `0.5 mm`) so lead-in/lead-out witnesses blend cleanly.
  - Linear ramp along contour (`LinkingParams::ramp_angle_deg`, default `2.5°`) when plunging into closed slots without side clearance.
- **Holding Tabs (`HoldingTabsConfig`):**
  - **Placement Mode (`TabPlacementMode`):**
    - `Automatic { count, by_spacing, target_spacing }` (automatically avoiding tight corners and arcs smaller than `2 * tool_d`).
    - `Manual` (interactive click anywhere on the 3D/2D contour edge in the viewport to add/drag/remove `ManualTabAnchor { contour_index, s_norm, world_point_mm }`).
  - **Tab Profile (`TabProfileKind`):**
    - `Rectangular` (`width`, `height` measured up from Bottom Z): cutter retracts vertically, crosses tab, plunges vertically.
    - `Triangular { ramp_angle_deg }` (`width`, `height`, default `ramp_angle_deg = 25°`): smooth 3D linear Z-ramp up to tab apex and back down—eliminating dwell marks, plunge shock, and wood burning.

---

### 3. 2D Pocket & 2D Adaptive Clearing (`OperationKind::Pocket2D`)
Clears flat-bottomed enclosed cavities (with arbitrary nested islands) and open-edge pockets/steps/shoulders.
- **2D Offset Engine:** Built on `cavalier_contours` (`Polyline<f64>` with bulge factors `tan(θ/4)`), preserving true circular arcs through inward/outward parallel offsets and boolean operations.
- **Clearing Strategies (`PocketStrategyKind`):**
  1. **`PocketStrategyKind::ContourParallel` *(Default for Traditional 2D Pocket)*:**
     - Computes offset rings inward from pocket outer boundary and outward from island boundaries, organized into an **Offset Region Tree** so disconnected sub-pockets clear completely before retracting.
     - Orders passes via `PocketPassOrder::{Auto, InsideOut, OutsideIn}` (Inside-Out default for closed pockets after helical center entry; Outside-In default when entering from an open stock edge).
     - Smooth tangent transition moves between adjacent offset rings to avoid sharp `90°` stepover spikes.
  2. **`PocketStrategyKind::ZigZag { pass_angle_deg }`:**
     - Parallel linear scanlines at `pass_angle_deg` clipped against the offset pocket boundary, followed by a contour cleanup perimeter pass.
  3. **`PocketStrategyKind::Adaptive(AdaptiveClearingParams)` *(v2 High-Efficiency Milling — exposed in UI as both `PocketStrategyKind::Adaptive` and top-level `2D Adaptive` toolbar shortcut)*:**
     - Designed for deep axial engagement (`max_stepdown` typically `1.0x–2.0x tool_d`) at controlled low radial engagement (`optimal_load` $a_e$, default `0.20 * tool_d`), preventing `180°` full-slot engagement spikes in sharp corners and narrow channels.
     - **Engagement-Bounded Wavefront / Trochoidal Peel Algorithm:**
       1. Initializes the cleared 2D cavity state $M_0$: either an outside-stock air region (for open-edge pockets/shoulders, entering horizontally from air at full Z depth) or the circular cavity created by a central helical ramp at the pocket's maximum inscribed circle (`boostvoronoi` medial-axis pole).
       2. Iteratively advances the machined wavefront $M_k \to M_{k+1}$ inside the target offset boundary $T$: computes candidate step-out arcs bounded by `optimal_load` ($a_e$) and `min_trochoid_radius` (default `0.1 * tool_d`), modulating cutter centers against $\text{Offset}(M_k, a_e)$ so instantaneous radial engagement angle satisfies $\theta_{\text{eng}} \le \arccos(1 - 2 a_e / D) + \varepsilon$ everywhere—automatically peeling tight corners and narrow slots with C1-smooth trochoidal crescent passes (`G2`/`G3` + `G1`).
       3. Controls cut direction via `cut_direction: AdaptiveCutDirection::{Climb, Conventional, BothWays}` (`Climb` default; `BothWays` optional for light-duty wood/plastics).
     - **Micro-Lift Low-Clearance Linking:**
       - Instead of retracting to `Retract Height` after each one-way trochoidal peel arc, the cutter arcs tangentially away from the cut wall, lifts vertically by `micro_lift_z` (default `0.25 mm`), feeds back across the already-cleared cavity $M_k$ at `cutting_feed * no_engagement_feed_multiplier` (default `2.5x`, routing around islands inside $M_k$ or falling back to `Retract Height` if obstructed), drops back to cutting Z, and arcs tangentially into the next peel pass.
     - **Automatic Radial Chip-Thinning Compensation:**
       - Optional `auto_chip_thinning: bool` toggle (default `true`): when `optimal_load < 0.5 * tool_d`, scales cutting feedrate by $\frac{D}{2\sqrt{a_e(D - a_e)}}$ (clamped by `max_thinning_feed_multiplier`, default `2.0x`) so actual chip thickness matches the tool preset's target `feed_per_tooth`.
- **Open-Edge Pockets, Open-Channel 3D Breakout, & Boss-Clearing Mode (*Phase 22, refined Phase 41*):**
  - **Pocket Area Mode (`PocketBoundaryMode`):** `SelectedPockets` *(default, clear inside selected faces/loops)* OR `ClearOutsideSelectedToStock` *(treat selected planar faces or closed 2D contours as raised bosses/islands left standing and clear all surrounding stock out to the Setup Stock XY boundary with open-air entry)*.
  - **Open Outer Boundary (`treat_outer_boundary_as_open`):** For 2D Sketch and `ClosedLoop` selections in `SelectedPockets` mode, optionally tags the outer perimeter as open air so the cutter enters horizontally from outside without helical plunging.
  - Edges touching air/stock exterior are tagged `open`: the boundary is extended outward by `tool_r + open_edge_overhang` along open segments so open-channel 3D pockets break cleanly past open stock margins from free air across `ContourParallel`, `ZigZag`, and `Adaptive` without leaving uncut rim walls.
  - On `Indexed3Plus1` rotary rectangular bar stock, open 2D pockets extend cleanly past cross-axis bar corners while remaining bounded within the feature's axial span plus overhang—preserving unmachined axial holding stubs and strictly clamping cutting moves clear of rotary chuck and tailstock keep-out guards.
- **Finish-Wall Tangent Leads & Seam Overlap (*Phase 41 — p41-m1*):**
  - When `finish_wall_pass` is enabled on `Pocket2D`, finish-wall passes honor `op.linking.lead_in`, `lead_out` (or `lead_out_same_as_in`), and `seam_overlap` (`choose_lead_safe_finish_seam`, `plan_pocket_finish_lead_in`, `plan_pocket_finish_lead_out`).
  - Every candidate tangent arc/linear lead move is strictly validated to stay inside the cleared finish region `fin_reg` and clear of `combined_avoid` (`is_2d_segment_clear_of_avoid`, `is_2d_arc_clear_of_avoid`), falling back safely without leads whenever a tight pocket or narrow channel cannot fit the requested lead radius.
- **Closed-Pocket Entry:**
  - **Helical Ramp *(Default)*:** Locates the largest inscribed circle inside each connected pocket/rest region, checks `helix_diameter` against `min_ramp_diameter`, and spirals down at `ramp_angle_deg` before expanding outward. Falls back automatically to linear profile/slot ramp when narrower than min helix diameter (or errors cleanly if narrower than `tool_d`).

---

### 4. Drilling & Helical Bore Milling (`OperationKind::DrillBore`)
Machines cylindrical holes selected from the STEP B-Rep or 2D Sketch `Circle` / `PointPattern` entities, sorted automatically via nearest-neighbor / 2-opt TSP path ordering (`optimize_hole_order`) to minimize rapid travel.

#### A. Drilling Modes (when `tool_d == hole_d` or spot drilling)
- **Spot / Simple Drill:** Plunge straight to Bottom Z at `plunge_feedrate`, optional `dwell_seconds`, rapid retract (`G81`/`G82` or expanded `G1`/`G0`).
- **Chip-Breaking Partial Retract:** Step by `peck_depth`, retract modestly (`chip_break_retract`, default `0.5 mm`) to snap stringy chips (`G73` or expanded).
- **Deep-Hole Full Peck Drill:** Step by `peck_depth` (with optional `decreasing_peck_factor` & `min_peck_depth`), full rapid retract to `Retract` / `Feed` plane to evacuate flutes, rapid back to `previous_z + clearance` before feeding (`G83` or expanded).
- **Drill Tip Breakthrough Compensation:** Optional `tip_breakthrough` toggle adding `(tool_d / 2) / tan(point_angle / 2) + breakthrough_extra` so the full diameter clears through-holes.

#### B. Helical Bore Milling (when using an endmill with `tool_d < hole_d`)
- Helically interpolates (`G2`/`G3` with simultaneous `Z` feed) at radius `R_path = (hole_d - tool_d) / 2 - stock_to_leave_radial` using `bore_pitch_per_rev` (or `bore_ramp_angle_deg`), performs a flat `360°` cleanup circle at `Bottom Z`, optional radial finish pass (`bore_finish_pass` / `bore_finish_stepover`) + `bore_spring_pass`, and arcs smoothly toward hole center before `G0` retracting so the cutter never drags up the finished bore wall.
- For wide bores (`hole_d > 2 * tool_d - overlap`), automatically steps radially outward from a central helical core so no uncut pin is left in the middle.
- **Helical Bore Safety Controls *(Phase 26 — M94)*:**
  - **`bore_inner_arc_feed_comp: bool`:** Scales helical tool-center feedrates by `(r_orbit / R_hole).clamp(0.20, 1.0)` so actual cutting-edge periphery chipload matches programmed feed instead of amplifying by `R_hole / r_orbit` inside tight bores (defaults to `false` on legacy TOML deserialization for golden parity; enabled by default on newly created `DrillBore` operations).
  - **`bore_chip_clear_depth: Option<ParamLength>`:** Periodically arcs to hole center, retracts fully to `Retract` plane (`r_plane_z`) to evacuate packed chips in deep bores, and ramps back down smoothly.

---

### 5. Edge Chamfering & 2D Curve Trace / Engraving (`OperationKind::ChamferTrace`)
Uses a `ChamferMill` / `TwistDrill` (for Edge Chamfer) or any compatible endmill / V-Bit (for Curve Trace).

#### A. Edge Chamfer (`ChamferTraceMode::EdgeChamfer`)
- **Two Selection Modes (`ChamferSourceMode`):**
  1. **`SharpEdge { width }`:** User selects sharp `90°` top B-Rep edges (or closed 2D Sketch contours) and specifies desired `width` (default `0.5 mm`) and `tip_offset`.
  2. **`ModeledFace`:** User selects the modeled chamfer B-Rep face; `chamfer_width` (`w`) is inferred directly from the B-Rep geometry, and `tip_offset` positions the cutter flute along the sloped face.
- **Kinematics:** Given tool `included_angle = 2θ`, `tip_dia`, `chamfer_width = w`, and `tip_offset = d_tip`:
  - `axial_drop = w / tan(θ) + d_tip`
  - **Sharp Unmodeled Edge** (where the selected XY contour lies on the vertical wall / lower chamfer edge):
    `radial_offset = 0.5 * tip_dia + d_tip * tan(θ)`
  - **Modeled Chamfer Face** (where the extracted upper chamfer edge is set back inward by `w` from the lower edge):
    `radial_offset = w + 0.5 * tip_dia + d_tip * tan(θ)`
- Includes adjacent-floor clearance checks (`check_adjacent_walls`) against lower step floors if `tip_offset` would gouge an adjacent shelf.

#### B. 2D Curve Trace / Engraving (`ChamferTraceMode::CurveTrace`)
- Follows selected B-Rep edges or 2D Sketch curves / **Single-Line Hershey Text** strokes with `trace_compensation` (`CenterOff` default, `LeftClimb`, or `RightConventional`), `trace_axial_offset` depth below the curve, multiple stepdowns, and lead-in/out.

---

### 6. V-Carving & Bevel Inlay (`OperationKind::VCarve`)
Machines crisp variable-width lettering, logos, scrollwork, and mated V-inlays from closed 2D regions (with arbitrary nested islands) using a **Chamfer / V-Bit** (`included_angle = 2θ`, `tip_diameter = d_tip`).

#### A. Medial-Axis Variable-Depth Kinematics (`boostvoronoi`)
1. Discretizes curved spans of the closed outer loop and inner island loops within fine chord tolerance and constructs the exact interior **Segment Voronoi Diagram** (`boostvoronoi`), filtering out exterior half-planes and reflex-vertex artifact bisectors to form the **2D Medial Axis Graph**.
2. At any medial point $p(s)$ with minimum boundary clearance radius $r(s)$:
   $$z_{\text{tip}}(s) = z_{\text{top}} - \frac{\max\!\bigl(0,\; r(s) - d_{\text{tip}} / 2\bigr)}{\tan(\theta)}$$
   so the conical V-flutes simultaneously kiss both opposing boundary walls at `z_top`, rising smoothly along acute corner bisectors all the way to `z_top` for razor-sharp square/serif corners.
3. Supports multi-pass `max_stepdown` Z-layering when total V-bit depth exceeds safe single-pass axial engagement in hardwood, brass, or aluminum.

#### B. Flat-Bottom Max Depth & Optional Two-Stage Area Clearance
- **`flat_depth` ($d_{\max}$, optional):** Clamps maximum carve depth to $z_{\text{flat}} = z_{\text{top}} - d_{\max}$, corresponding to maximum V-bevel horizontal offset $r_{\max} = d_{\max}\tan(\theta) + d_{\text{tip}}/2$.
  - Where region half-width $r(s) \le r_{\max}$, follows pure variable-depth medial-axis V-carving.
  - Where $r(s) > r_{\max}$, traces the offset bevel perimeter at `z_flat` plus diagonal 3D corner-sharpening climbs into every convex corner.
- **Optional Flat Area Clearance Tool (`clearing_tool_id: Option<ToolId>`):**
  - When no `clearing_tool_id` is chosen, the V-bit clears narrow flat-bottom pockets itself using `vbit_flat_stepover`.
  - When a **Flat Endmill** `clearing_tool_id` is specified (with its own `clearing_preset_id`, `clearing_strategy: VCarveClearingKind::{ContourParallel, Adaptive}`, and `clearing_radial_allowance`), `VCarve` emits a coordinated **two-stage operation**:
    1. **Stage 1 (Flat Endmill):** Clears the wide interior flat pocket core (`OffsetInward(Region, r_max)`) using Contour-Parallel or Adaptive pocket clearing down to `z_flat`.
    2. **Stage 2 (V-Bit):** Performs internal Stage 1 -> Stage 2 swept flat-endmill coverage subtraction (independent of `Operation::passes.rest_machining`) to machine only the sloped perimeter bevels, tight corners unreached by the flat endmill radius, and narrow medial strokes—cutting sign/inlay cycle times by `5x–10x`.

#### C. V-Inlay Plug Mode (`VCarveInlayMode`)
- Configured via `inlay_mode: VCarveInlayMode::{Disabled, MalePlug { start_depth, glue_gap_bottom, border_margin, auto_mirror_x }}`: shifts the effective trace boundary outward to `start_depth` (male plug engagement depth), optionally mirrors across X (`auto_mirror_x`, default `true`), and inverts region islands inside a `border_margin`-padded bounding pocket frame down to `start_depth + glue_gap_bottom` so male hardwood/metal inlay plugs seat tightly into female V-carved cavities after bandsawing off the backing plate.

---

### 7. Helical Thread Milling (`OperationKind::ThreadMill`)
Machines internal threaded holes and external threaded bosses using single-point or multi-form `CutterGeometry::ThreadMill` cutters (`crates/chip-cam/src/params/thread_mill.rs`, `strategies/thread_mill.rs`, `thread_tables.rs`).

- **Thread Form & Standard Tables (`ThreadStandardKind`, `thread_tables.rs`):**
  - Supports `ThreadFormKind::{InternalHole, ExternalBoss}`, `ThreadHandedness::{RightHand, LeftHand}`, and `ThreadCutDirection::{Climb, Conventional}`.
  - Includes a built-in ISO 68-1 metric (`IsoMetricCoarse`, `IsoMetricFine`) and ASME B1.1 Unified inch (`UnifiedUnc`, `UnifiedUnf`) standard thread table selectable via `standard_preset` (default `"M8 x 1.25"`), alongside `Custom` `major_diameter`, `pitch`, and signed `pitch_diameter_offset` (fit tuning). Analytically computes exact 60° pitch diameter $D_2 = D - \frac{3}{4}H$, internal minor diameter $D_1 = D - \frac{5}{4}H$, and external minor diameter $d_3 = D - \frac{17}{12}H$ (generalized for arbitrary `thread_angle_deg`).
- **Single-Point & Multi-Form Cutters:**
  - **Single-Point (`teeth_count == 1`):** Emits one continuous multi-turn 3D helix (`G2`/`G3` split into quadrant arcs) spanning the full thread depth.
  - **Multi-Form (`teeth_count > 1`):** Validates exact pitch agreement (`|tool.pitch_mm - pitch| <= 0.02 mm`) and completes the thread in 1 helical revolution whenever `teeth_count * pitch >= thread_depth` (or steps axially in exact `teeth_count * pitch` bands so consecutive passes stay in phase).
- **8-Case Helical Kinematics & Lead-In / Lead-Out Arcs:**
  - Resolves exact `(G2|G3)` XY rotation and `(Bottom-Up +Z | Top-Down -Z)` axial sense across all 8 combinations of `(InternalHole | ExternalBoss) × (RightHand | LeftHand) × (Climb | Conventional)` for a CW (`M3`) spindle (e.g., Internal Right-Hand Climb runs Bottom-Up `G3`; External Right-Hand Climb runs Top-Down `G2`).
  - Enters and exits smoothly via helical tangential lead-in / lead-out arcs (`dz_lead = 0.5 * pitch` for internal bores from hole centerline; `0.25 * pitch` from `lead_in_clearance` outside `D_major` for external bosses) so the cutter never vertically plunges or retracts while engaged in thread flanks.
- **Multi-Pass Radial Progression, Spring Passes, & Centerline Feed Compensation:**
  - `radial_passes` (`1..=8`) distributes radial depth using an equal-area $\sqrt{k / N}$ progression for uniform V-groove chip cross-section, followed by `spring_passes` (`0..=3`) at final radius (`MotionRole::FinishCut`).
  - `compensate_centerline_feed` (default `true`) adjusts programmed centerline feedrate by $(D_{\text{major}} - D_{\text{tool}}) / D_{\text{major}}$ on internal threads and $(D_{\text{minor}} + D_{\text{tool}}) / D_{\text{minor}}$ on external threads (clamped `0.05..=4.0`) to hold constant cutting-edge chipload.
  - Supports multi-hole/boss TSP ordering (`optimize_hole_order`, default `true`) and validates internal pilot-hole clearance (`D_tool < D_minor` and `< pilot_d`) plus `thread_depth <= neck_length_mm` prior to generation.

---

## Rest Machining Architecture (`RestMachiningConfig`)

Configured via `Operation::passes.rest_machining` on 2.5D strategies (**`Pocket2D` / `Adaptive2D`**, **`Contour2D`**) and consumed alongside volumetric carryover stock by 3D strategies (**`Adaptive3D`**, **`Waterline3D`**, **`Parallel3D`**, **`Scallop3D`**) to eliminate air-cutting when stepping down from large roughing cutters to smaller finishing cutters. *(Note: `VCarve` does not use `Operation::passes.rest_machining`; when `clearing_tool_id` is set, `VCarve` performs its own internal Stage 1 -> Stage 2 swept coverage subtraction.)*

| `RestMachiningMode` | Configuration (`RestMachiningConfig`) | Coverage Subtraction |
|---|---|---|
| **`Disabled`** *(Default)* | None | Machines the full selected feature geometry / active 3D boundary. |
| **`FromPreviousTool`** | `prev_tool_diameter`, `prev_stock_to_leave`, `rest_overlap` (default `0.25 mm`), `min_rest_thickness` (default `0.05 mm`) | **2.5D (`cavalier_contours`):** Analytically computes the 2D region reachable by the reference cutter: $C_{\text{prev}} = \text{OffsetOutward}(\text{OffsetInward}(T,\; R_{\text{prev}} + s_{\text{prev}}),\; R_{\text{prev}} - \delta_{\text{overlap}})$, then machines $R_{\text{rest}} = T \setminus C_{\text{prev}}$ (pruning micro-slivers thinner than `min_rest_thickness`). **3D `Adaptive3D` (*Phase 41 — p41-m1*):** Builds an analytical reference `PushCutterField` from `prev_tool_diameter` and `prev_stock_to_leave` (respecting `avoid_nominal` dilated by $R_{\text{prev}} + s_{\text{prev}}$) and performs per-Z-slice Minkowski rest subtraction across both coarse roughing and fine step-up slices, honoring `rest_overlap` and `min_rest_thickness` (warning and clearing the full region if the reference cutter is not larger and leaves no extra radial stock). **3D `Parallel3D` & `Scallop3D`:** Compare reference-cutter vs. active-cutter analytical `drop_cutter_z` envelopes to restrict passes to remaining material thicker than `min_rest_thickness`. *(Note: `Waterline3D` clips slices via volumetric `carryover_stock` rather than analytical `FromPreviousTool` subtraction.)* |
| **`FromPrecedingOperations`** | `source_op_ids: Vec<String>` *(empty = all enabled preceding ops in Setup)*, `rest_overlap`, `min_rest_thickness` | **2.5D:** Unions the exact 2D swept cutter footprints (at Z depths covering the current operation's cut range) of enabled upstream operations in the Setup—strictly scoped to matching `Indexed3Plus1` angles so cross-angle 2D coordinates are never mixed—shrinks that union inward by `rest_overlap`, and subtracts it from $T$ (with exact island-wall rest cleanup). Inside `chip-geom2d`, `union_simple_ccw_loops` subtracts each incoming swept loop against existing courtyard holes (rather than the merged outer boundary) so enclosed boss/island voids are never wiped out when surrounding passes close a ring. **3D & Cross-Angle `Indexed3Plus1`:** `chip-project` registers upstream DAG dependencies (marking downstream Rest ops `Dirty` on upstream edit/reorder/suppress) and chains sequential volumetric `TriDexelStock` carryover via `TriDexelStock::transform_to_frame` across multi-setup and cross-angle indexed roughing (`0°` → `120°` → `240°`)! |

### 2.5D Overhang Collision Guard & Opt-In Model Avoidance *(Phase 20)*
- Whenever a 3D model is loaded and `!passes.avoid_model_overhangs`, the 2.5D strategies `Facing`, `Contour2D`, `Pocket2D`, `DrillBore`, and `ChamferTrace` run a fast post-generation BVH check (`check_2d_toolpath_against_overhangs`) using the tool's full flute/shank/holder envelope, emitting a clear non-blocking warning if any cutting or plunge move passes beneath overhanging 3D solid geometry (while ignoring flush prismatic floor/wall contact).
- When `PassesParams::avoid_model_overhangs = true`, those 2.5D strategies actively project overhanging model geometry into 2D avoidance masks using the full-assembly `PushCutterField` to trim 2D contours/pockets/facing/chamfer passes and skip occluded hole columns cleanly without gouging overhanging helical blades or cantilevered flanges.

---

## Engagement-Aware Feedrate Optimization *(Phase 16)*

Implemented as a shared, UI-agnostic `ClEvent` post-pass (`crates/chip-cam/src/feed_opt.rs`) configured via an opt-in, schema-safe `FeedOptimizationConfig` on `PassesParams` (`enabled = false` by default, `skip_serializing_if = "FeedOptimizationConfig::is_default"` so existing `.chip.toml` projects and Phase 1–2 golden snapshots remain 100% byte-identical):

- **Exact Internal-Arc Scaling (`internal_arc_scaling`):** For planar `G17` cutting arcs (`MotionRole::Cut` / `FinishCut`) with `R_tool < R_arc < 4 * R_tool`, scales centerline feedrate by:
  $$F_{\text{center}} = F_{\text{nom}} \cdot \operatorname{clamp}\!\left(\frac{R_{\text{arc}} - R_{\text{tool}}}{R_{\text{arc}}},\; f_{\min},\; 1.0\right)$$
  so the cutting edge chipload stays constant inside concave fillets and pocket corners.
- **Sharp-Corner Lookahead Slowdown (`corner_slowdown`):** Detects linear cutting deflection angles $\theta \ge \theta_{\text{thresh}}$ (`corner_angle_threshold_deg`, default `25°`), splits segments cleanly within `slowdown_distance` (default `tool_d * 0.5`) with micro-segment guards preserving exact path geometry and endpoints, decelerating monotonically into the corner apex (floored at `min_feed_fraction`, default `0.35`) and recovering smoothly after exit.
- **Constant-Chipload Radial Chip-Thinning Boost (`chip_thinning_boost`):** Optionally boosts straight/low-curvature light-engagement passes up to `max_thinning_multiplier` (default `1.5×`, clamped `1.0..=2.5`) while automatically throttling back down inside corners and internal arcs.
- **Safety Invariants:** Never modifies `G0` rapids, `MotionRole::Plunge` / `Ramp` / `LeadIn` / `LeadOut` / `LinkTransition` / `TabRamp`, `DrillBore` canned cycles, or `ThreadMill` centerline-compensated helical moves. `SimulationTimeline` exposes `min_cutting_feed_mm_min`, `max_cutting_feed_mm_min`, and `feed_modulated_segments` telemetry.
- **V-Carve Z-Chord Fidelity:** `VCarve` medial-axis corner climbs refine variable-depth 3D Z-chords within `<= 0.005 mm` so narrow serif tips carve crisply without apex blunting.

---

## 3-Axis Sculpted Surface Milling *(Phase 5, Phase 16, Phase 20, & Phase 22)*

All 3-axis surface strategies (`Adaptive3D`, `Waterline3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`) operate directly on canonical `f64` triangle meshes (`STL`/`OBJ`/`3MF`) and tessellated STEP B-Rep solids indexed by `chip-bvh`'s flat SAH `FlatBvh` using exact analytical `drop_cutter_z_with_scratch` and `push_cutter_region_z` kernels:

- **Unified 2D XY Machining Boundary, Rectangular `Model Bounds`, & True Projected Model Silhouette (`MachiningBoundaryConfig`, `resolve_3d_containment_region_detailed` — *Phase 22–23*):**
  - All 3-axis strategies (`Adaptive3D`, `Waterline3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`), `Undercut3D`, `Deburr3D` (constraining `Auto-Detect Edges`), and `Facing` share a backward-compatible `#[serde(flatten)]` `MachiningBoundaryConfig` (`boundary_mode`: `MachiningBoundaryMode::{StockBox, ModelBoundingBox, ModelSilhouette, SelectedRegions}`, `tool_containment`: `ToolContainmentMode::{ToolInsideBoundary, ToolCenterOnBoundary, ToolOutsideBoundary}`, signed `boundary_offset`, `silhouette_fill_holes: bool` defaulting to `true`, and independent signed per-side `Model Bounds` offsets `model_bounds_offset_x_neg`, `model_bounds_offset_x_pos`, `model_bounds_offset_y_neg`, `model_bounds_offset_y_pos`).
  - `ModelBoundingBox` (`Model Bounds`) derives the axis-aligned XY bounding rectangle of the target model in the operation's active WCS frame (including rotated `Indexed3Plus1` virtual setups) and expands (`> 0`) or insets (`< 0`) each side independently before applying `tool_containment` and `boundary_offset`.
  - `ModelSilhouette` computes the **true projected 2D XY silhouette polygon** of the 3D mesh via `project_surface_z_slab_xy` (instead of a rectangular AABB), with `silhouette_fill_holes` (`Fill through-holes`, default `true`) filling interior through-hole voids so passes clear through open holes rather than leaving uncut stock pillars (uncheck to preserve interior voids). `StockBox` preserves true circular XY footprints for Z-axis cylindrical stock. Both `nominal_region` and `effective_region` are returned together in `ResolvedBoundary2D` so toolpath generation and live 3D viewport previews agree identically, with structured warnings when `SelectedRegions` has no selections.
- **Per-Operation & Reusable Shared Avoid / Keep-Out Regions (`AvoidRegionConfig`, `SharedAvoidRegion`, `resolve_avoid_region_2d`, `resolve_avoid_axial_bands` — *Phase 23*):**
  - Every `Operation` carries an optional backward-compatible `avoid: AvoidRegionConfig` (`shared_region_ids`, local `selections`, `fixture_ids`, `avoid_all_fixtures`, `radial_clearance` default `0.5 mm`, `axial_clearance` default `0.5 mm`, omitted from `.chip.toml` when empty), while `ProjectDocument::avoid_regions` stores reusable named `SharedAvoidRegion` definitions (`id`, `name`, `selections`, `fixture_ids`, optional `radial_clearance` / `axial_clearance` overrides, and `suppressed`) linkable across any number of operations and Setups.
  - All linked `SharedAvoidRegion` definitions and local `op.avoid` fields are hashed into `OperationInputHash`, associatively re-matched on STEP reload (`chip-project`), and validated for invalid clearances, dangling shared IDs, or completely occluded cutting areas.
  - `resolve_avoid_region_2d` unions local and non-suppressed linked shared keep-out footprints—projecting 3D B-Rep faces/loops/holes, 2D sketch regions/entities/layers, and Z-band-overlapping `ResolvedFixtureSolid` workholding bodies (including upper shank and holder clearance tiers when fixtures rise above cutter flutes)—into `nominal_region` and tool-center `effective_region`.
  - `op.avoid` subtraction is enforced across **14 strategies**:
    - **2.5D (5):** `Facing`, `Pocket2D`/`Adaptive2D`, `Contour2D`, `VCarve`, and `DrillBore` (hole skip with diagnostics).
    - **3D (7):** `Adaptive3D`, `Waterline3D`, `Parallel3D`, `Scallop3D`, `Pencil3D`, `Undercut3D`, and `Deburr3D`.
    - **4th-Axis Rotary (2):** `Rotary2Linear` and `Rotary4AxisSim`, via `resolve_avoid_axial_bands`, which projects keep-out selections and radially overlapping fixtures onto the rotary centerline to subtract excluded `[u_lo, u_hi]` axial intervals (and renders them as coral/red keep-out sleeve bands in the 3D viewport).
  - *(Note: `ThreadMill`, `SlotUndercut`, `Dovetail`, and `ChamferTrace` do not subtract `op.avoid`.)*

- **Full-Assembly Overhang & Shank/Holder Clearance (`SurfaceCutterProfile`, `PushCutterField`, `project_surface_z_slab_xy`):**
  - `SurfaceCutterProfile::from_tool` incorporates multi-tier upper-shank (`shank_diameter_mm > cutting_diameter_mm`, `dz >= flute_length_mm`) and collet/holder (`dz >= stickout_length_mm`) envelopes directly into analytical `drop_cutter_z` and monotonic `PushCutterField` queries—automatically lifting or offsetting paths away from overhanging helical blades without shank rubs or holder crashes, and emitting reach-limit warnings when upper tiers restrict depth.
  - `Adaptive3D` and `Waterline3D` volumetric carryover excess-stock masks subtract the exact continuous swept Z-slab target silhouette (`project_surface_z_slab_xy`) across `[z_level, z_level + stepdown]` instead of sparse 1–2 Z-plane contours, preventing false excess-stock slivers on rapidly twisting helical lofts.
- **Zero-Gouge 3D Convex Chord Refinement & Overhang-Cliff Splitting (`refine_convex_chords_3d`, `simplify_3d_polyline_gouge_safe`, `split_chains_at_overhang_cliffs`):**
  - Evaluates exact `drop_cutter_z_with_scratch` at chord midpoints (and quarter-points on chords `> 0.25 mm`) for every chord with `xy_dist > 0.03 mm`, recursively bisecting up to depth 5 whenever convex surface crests protrude above the chord by `> sag_tol` (`<= 0.003 mm`) or concave valley bridging exceeds `smooth_tol`.
  - Gouge-safe RDP decimation (`simplify_3d_polyline_gouge_safe`) guarantees simplified chords never dip `> 0.002 mm` below any dropped vertex or exact surface midpoint, caps per-chord `|dz|` on curved-tip cutters (`BallEndmill`, `BullNoseEndmill`, `ChamferMill`), and verifies low-clearance stay-down links (`emit_surface_safe_link`) against exact `drop_cutter_z` clearance.
  - `Parallel3D` and `Scallop3D` detect vertical overhang drop-off discontinuities (`is_overhang_shadow_transition`) and split finishing chains cleanly at overhang cliffs—linking across the drop-off via safe retract + `plunge_feed` instead of diving down open overhang voids at full `cut_feed`.
- **Curvature-Aware `Scallop3D`:** Computes a high-resolution (up to `120,000`-cell, `base_cell` down to `0.15 mm`) Fast Marching Eikonal geodesic distance field using discontinuity-aware one-sided local surface slope weights $\sec(\theta)$ across overhang air gaps, extracts iso-contours with clean loop closure, projects every vertex onto exact `drop_cutter_z`, splits overhang cliffs, and applies `refine_convex_chords_3d` + `simplify_3d_polyline_gouge_safe`.
- **Local-Offset `Waterline3D` Adaptive & Uniform Stepdowns (*refined Phase 41 — p41-m1*):** Computes true local 2D Hausdorff / point-to-boundary contour offset `dr_max` between adjacent Z-slice avoidance boundaries (`prev_avoid` vs. `cur_avoid`) to insert cusp-bounded intermediate Z-levels precisely where localized shallow crowns, shelves, or fillets widen—paired with flat-plateau detection (`detect_flat_plateaus`), volumetric `carryover_stock` clipping (not analytical `FromPreviousTool`), and collision-free helical/contour ramping. In non-adaptive mode (`adaptive_stepdown = false`), `build_base_z_levels` honors `ctx.passes.even_stepdowns`: `true` *(default)* divides the Z span into equal stepdowns `<= max_stepdown`, while `false` steps by exact `max_stepdown` with a shorter final remainder level at `z_bottom`.
- **3D `Adaptive3D` Roughing (*refined Phase 41 — p41-m1*):** Combines Z-level `push_cutter_region_z` slices with narrow-band fine step-up terraces, flat-shelf alignment (`<= 0.005 mm`), engagement-bounded trochoidal clearing, micro-lift linking, same-setup `FromPrecedingOperations` swept-coverage + `carryover_stock` rest roughing, and analytical `FromPreviousTool` per-Z-slice Minkowski rest subtraction (via a reference `PushCutterField` across both coarse and fine step-up slices).
- **Overhang-Shadow Suppression & Sub-Cell Quadratic Ridge Centering in `Pencil3D` / 3D Rest Masks:** Extracts concave bi-tangent valleys from the exact morphological rest residual `delta_z(x, y) = z_drop(ref_ball) - z_drop(cur_cutter)`, suppresses false overhang-shadow residual bands above open air voids (`suppress_overhang_shadow_residuals`) while preserving 100% sensitivity on genuine concave fillets and solid wall corners, thins valleys via priority-ordered topology-preserving thinning, and applies local 1D quadratic sub-cell refinement perpendicular to the valley tangent against exact `drop_cutter_z`.

---

## 4th-Axis Rotary Milling *(Phase 5, Phase 16, Phase 20, Phase 22, & Phase 32)*

Supports `TwoLinearPlusRotary` (`Z+X+A` / `Z+Y+B`), `Indexed3Plus1`, and `Simultaneous4Axis` (`X+Y+Z+A/B`) rotary Setups (`Rotary2Linear`, `Rotary4AxisSim`, `OperationRotaryMode::WrapCylinder`, and `OperationRotaryMode::Indexed3Plus1`):

- **Unified `-U / +U` Axial Boundary, Radial Envelope, & Mandatory Chuck Keep-Out Guard (`RotaryAxialBoundaryConfig`, `resolve_rotary_window` — *Phase 22*):**
  - Both `Rotary2Linear` and `Rotary4AxisSim` share a backward-compatible `#[serde(flatten)]` `RotaryAxialBoundaryConfig` supporting four `RotaryAxialBoundaryMode` sources (`StockBounds`, `ModelBounds`, `SelectedGeometry` projecting 3D faces/loops/edges/sketches onto `-U..+U`, and `ExplicitRange`, which reads sibling fields `explicit_u_start` and `explicit_u_end` on `RotaryAxialBoundaryConfig`), axial `ToolContainmentMode` (`ToolInsideBoundary` | `ToolCenterOnBoundary` | `ToolOutsideBoundary`), signed `-U`/`+U` margins (`axial_margin_start`, `axial_margin_end`; `> 0` trims inward, `< 0` extends outward for shoulder relief), and angular sector bounds `[start_angle_deg, end_angle_deg]`.
  - `heights.top_z_wcs` acts as an explicit outer radial roughing ceiling `r_ceiling` (eliminating air-cutting on stepped shafts) paired with `heights.bottom_z_wcs` as core radius floor `r_floor`. On rotary Setups with rectangular/box stock, default `HeightReference::StockTop` resolves radially from the circumscribed outer corner radius (`rot.stock_outer_radius_mm + offset`, e.g., $\sqrt{(W/2)^2 + (H/2)^2}$) rather than the flat box face `aabb.max.z`, preventing pass-1 corner crashes on rectangular blanks.
  - A mandatory hard rotary chuck keep-out plane (`rotary_chuck_guard_u`, enforcing `tool_r + 0.5 mm` clearance from the chuck face) clamps native rotary windows and is validated across `WrapCylinder` and `Indexed3Plus1` operations (`validate_toolpath_rotary_chuck_clearance`), preventing chuck collisions even under negative margins or `ToolOutsideBoundary` containment.

- **Stock-Aware Multi-Depth Roughing, Box-Corner Clearing, & Roughing Decimation (*Phase 32 — M120*):**
  - Across `Rotary2Linear` and `Rotary4AxisSim`, roughing levels above the full target mesh (`r_ceil >= mesh_max_r_clear`) switch to fast axial corner-clearing passes over active angular bands on rectangular blanks, removing protruding box corners in a single revolution per radial level.
  - Deeper roughing levels query exact per-`(u, θ)` box/cylinder stock radius (`eval_rotary_stock_z_rel_under_cutter`) and previous-level radial clearance (`r_prev_ceil`) to skip empty air and already-cleared multi-turn axial bands (such as finished crank webs), while merging intra-revolution cleared-crest gaps (`<= 270°` within the same axial pass on full-turn continuous spirals) so eccentric parts skim smoothly over single-turn crests without per-revolution lift/plunge thrashing. Roughing passes decimate at a safe coarse tolerance (`max(smooth_tol, 0.05 mm)` with `<= 2 µm` convex-ridge protection) while keeping final `FinishCut` passes 100% continuous at full `smooth_tol`.

- **Exact Direct BVH Rotary Drop-Cutter (`drop_cutter_rotary_at` / `drop_cutter_rotary_z_rel`):** Queries `base_mesh`'s `FlatBvh` directly in parallel (`rayon`) at arbitrary `(u, θ, c_cross)` by rotating only the narrow local cutter search volume/candidate triangles into part space—eliminating quantized grid-corner staircase lifts and per-angle full-mesh rebuilds.
- **Adaptive Midpoint Chord-Sagitta Subdivision & Verified Partial-Sector `ZigZag` Linking:** Along every emitted spiral, axial-parallel, or helical flowline strip (`Rotary2Linear` and `Rotary4AxisSim`), recursively evaluates exact chord midpoints whenever convex peak sagitta exceeds `4 µm` (`2.5 µm` in 4-axis) or concave valley faceting exceeds `smooth_tol`, followed by tight convex-safe decimation (`max_convex_dip <= 0.002 mm`). Partial-sector (`< 360°`) `ZigZag` passes precompute `drop_cutter_rotary_z_rel`-verified axial `(u_prev -> u_cur)` `LinkTransition` strips (`step <= 0.25 mm`, clamped to each radial roughing shell) so diagonal helical blade crests are never clipped at sector endpoints.
- **Slope-Compensated Cusp-Height Rotary Stepover:** When `use_cusp_height` is enabled on `Rotary2Linear` or `Rotary4AxisSim`, scales the analytical cutter cusp stepover by local axial/circumferential flank slope `cos(φ)` (`estimate_rotary_flank_cos_phi`) so steep helical flute walls and eccentric cam lobes achieve smooth, uniform finish without spiral ridges.
- **Overhang-Aware Multi-Offset Auto-Tilt, Off-Axis Centerline-Void Probing, & Under-Axis Tip Clearance (`Rotary4AxisSim`) + Axial-Undercut Diagnostics (*Phase 20 & Phase 32 — M121*):** Computes a C¹-smoothed cross-axis lateral offset field `c_cross(u, θ)` from local circumferential surface normals (`SurfaceNormalAutoTilt`) or fixed lateral shift (`FixedLateralOffset`). When steep or overhanging circumferential blade walls are present, probes a symmetric fan of candidate lateral offsets `c ∈ [-c_lim, +c_lim]` via `drop_cutter_rotary_z_rel` at cliff and adjacent groove cells to reach cleanly beneath overhanging helical crests while keeping `c_cross(u, θ)` C¹-smooth. On eccentric / off-axis parts (such as multi-throw crankshafts) where axial slices exhibit a centerline void (`r_center <= r_floor`) alongside off-axis material, `probe_eccentric_void_tangent_c` relaxes the centerline zero-clamp on `c_cross` to bisect air-to-part tangent contact along off-axis flanks and undersides, paired with collision-checked negative-`Z` ball/bull-nose tip clearance (`compute_under_axis_z_rel_min`, down to `-cutter.corner_radius_mm()`, bounded by `bottom_z_wcs`, flute length, and stickout/holder reach) so ball equators finish undersides cleanly at `Z = 0` without leaving residual ridges (while keeping centered parts bit-identical). All off-centerline heights are evaluated with exact `drop_cutter_rotary_z_rel` and `G93` inverse-time feedrates. Post-generation reachability diagnostics (`detect_rotary_axial_undercut_warning`) warn when significant axial (`u`-direction) undercut surface area cannot be reached from vertical cylindrical poses and recommend an indexed `Undercut3D` (`LollipopEndmill`) pass.

---

## 3D Edge Deburring & Undercut Milling Strategies *(Phase 18)*

Phase 18 adds four specialized machining strategies built on exact `f64` B-Rep topology, `chip-bvh` `FlatBvh` collision checking, and relieved-neck `AnalyticCutterEnvelope` math—all producing pure typed `ClEvent` streams verified in volumetric `TriDexelStock` (CPU & GPU):

### 1. 3D Edge Deburring & Non-Planar Chamfering (`OperationKind::Deburr3D`)
- **Exact 3D Edge Chains:** Follows arbitrary curved, sloped, stepped, and multi-edge 3D STEP B-Rep chains from explicit edge/loop selections or automatic sharp-edge detection (`auto_detect_edges`, filtering dihedral angles `>= min_dihedral_angle_deg` while skipping tangent fillet seams and optional pure vertical walls via `exclude_vertical_edges`).
- **Multi-Cutter Contact Kinematics:** Solves exact 3D bisector contact (`solve_deburr_tool_tip`) for **Chamfer Mill** (`chamfer_width`, `tip_offset`), **Ball Endmill**, and **Lollipop Endmill**—including downward-facing underside overhang rim back-chamfering (`allow_underside_back_chamfer = true`, validating upper-hemisphere contact below the sphere-to-neck join and relieved-neck wall clearance).
- **Automatic Neighbor-Wall Collision Trimming:** Evaluates full cutter, relieved neck, and shank clearance against the target `FlatBvh` (plus `wall_clearance`) with `<= 0.02 mm` binary boundary refinement so deburring stops cleanly before adjacent vertical bosses, steps, and inside corners, transitioning via tangent lead-in/lead-out moves, configurable `chord_tolerance_mm`, `multiple_passes`, and optional `spring_pass`.

### 2. Slot, Keyway, & T-Slot Undercut Milling (`OperationKind::SlotUndercut`)
- **Modes & Presets:** Supports `SlotUndercutMode::{TSlot, Keyway, SideGroove}` with built-in **DIN 650** (`M6`, `M8`, `M10`), **ASME B5.1** (`1/4"`, `3/8"`), and **DIN 6885** (`4 mm`, `6 mm`, `8 mm`) presets alongside custom dimensions, accepting explicit 2D/3D centerlines or modeled B-Rep slot floor `PlanarFace` selections.
- **Hard Physical Safety & Roof Guards:** Rejects invalid cutter/slot combinations before generation (`cutter_d <= slot_width`, `cutting_thickness <= slot_height`, `neck_length >= total_depth`, `neck_diameter < throat_width`, and full lateral-offset neck clearance `max_lat + neck_r <= throat_width / 2`).
- **Roof-Safe Entry/Exit Choreography (`UndercutEntryMode`):** Never vertically plunges or retracts beneath an overhanging roof; enters and exits strictly in verified open air past an open slot end (`OpenEnd`, `BothEndsThrough` extended by `entry_extension`) or inside a verified pre-cleared entry bore (`EntryBoreCenter`, `bore_dia >= cutter_d + 0.5 mm`), executing multi-level axial Z passes, progressive lateral roughing stepovers, `finish_allowance`, and optional `spring_pass` before returning laterally to throat centerline and exiting horizontally.

### 3. Dovetail Slot & Rail Milling (`OperationKind::Dovetail`)
- **Modes:** Machines both internal female dovetail slots (`DovetailMode::InternalSlot`) beneath pre-cleared vertical throats and external male dovetail guideways (`DovetailMode::ExternalRail`) from open air.
- **Exact Flank & Clearance Validation:** Enforces exact cutter-to-feature angle match (`|tool.side_angle_deg - side_angle_deg| <= 0.5°`, including modeled angled B-Rep faces), `cutting_height >= dovetail_depth`, `neck_length >= total_depth`, and exact upper-flank throat fit via `CutterGeometry::dovetail_top_diameter_mm` (accounting for bottom `corner_radius_mm`).
- **Progressive Flank Passes:** Steps laterally outward (internal slot) or inward (external rail) by `radial_stepover` down to `finish_allowance` + optional `spring_pass`, pulling back to centerline / open air prior to every `+Z` retract.

### 4. 3D Lollipop Undercut Finishing (`OperationKind::Undercut3D`)
- **Overhang Surface Discovery:** Identifies downward-facing overhanging 3D triangles (`n_z <= -sin(min_overhang_angle_deg)`) within the active Z height band (and optional 2D containment region) on STEP solids or triangle meshes.
- **Upper-Hemisphere Contact & Neck-Clearance Clipping:** Slices horizontal Z-levels (`z_stepdown` or spherical cusp-derived `use_cusp_height` / `target_cusp`), solves exact upper-hemisphere tangential contact `p_center = p_surf + (R + stock_to_leave) * n_surf`, verifies sphere, relieved-neck (`r_neck + neck_clearance`), and shank clearance against all overhanging ceilings via `FlatBvh` (automatically trimming unreachable deep recesses), and emits verified horizontal `lead_out_distance` open-air pull-aways before every `+Z` retract.

---

## Physics-Backed Machinability Advisor, Measurement, & Reach Analysis *(Phase 26 — M94–M95)*
- **Machinability & Tool-Breakage Advisor (`crates/chip-cam/src/machinability_advisor.rs`):**
  - Evaluates every active operation (`analyze_operation_machinability`, `analyze_setup_machinability`) against the project's `WorkpieceMaterialProfile`, the active `MachineDefinition` spindle curve, and the assigned cutter's flute/neck geometry—flagging `SpindlePowerStall` (`>70%` Warning, `>100%` Critical), `ToolDeflectionSnap` (`>25 µm` / `SF < 2.5` Warning; `>60 µm` / `>2% D` / `SF < 1.5` Critical), `ThinChipRubbingWeld` ($h_{\max} < h_{\min}$, with gummy/dry aluminum chip-welding advisories), `ChiploadOverload`, `HelicalInnerArcOverload` ($R_{\text{hole}} / r_{\text{orbit}} > 1.35\times$), `DeepBoreFullDepthFinish` (full-depth radial finish pass $> 2.5D$), `DeepHoleChipEvacuation` (deep narrow-annulus bore without chip-clear retract), and `SlowOpenAirPlunge` (`Info`).
  - **Rotary-Aware Depth & Preceding-Op Allowance (*Phase 32 — M122*):** On rotary operations (`Rotary2Linear`, `Rotary4AxisSim`), evaluates cut depth radially (`r_top - r_floor`, using circumscribed `stock_outer_radius_mm` for box-stock `StockTop`) rather than full diameter (`top - bottom`), accounts for preceding rotary roughing operations' `stock_to_leave` allowance when assessing single-depth rotary finishing passes (`multiple_depths = false`), and ensures `MachinabilityFix::SetMaxStepdown` enables `multiple_depths = true` so 1-click fixes actually take effect.
  - Pairs actionable findings with typed, deterministic 1-click fixes (`MachinabilityFix` executed via `apply_machinability_fix`) that mutate stepdown, stepover, feeds, helical inner-arc compensation, deep-bore finish pass, or bore chip-clear retract and mark the operation `Dirty`.
- **Exact `f64` Geometry Measurement (`crates/chip-cam/src/measurement.rs`):**
  - Snaps exact `f64` B-Rep vertices, circular/linear edges, planar faces, cylindrical holes, and 2D sketch entities (falling back to `f64`-promoted mesh hits) in Setup WCS coordinates, returning exact 3D Euclidean distance, `ΔX`/`ΔY`/`ΔZ`, parallel plane gap, dihedral angle, hole diameter/depth, and coaxial center-to-center pitch.
- **Minimum-Radius & Cutter Reach Analysis (`crates/chip-cam/src/reach_analysis.rs`):**
  - Background-cached B-Rep/mesh analysis classifying tight internal concave corners (`r < R_tool`, amber), narrow blocked slots (`width < D_tool`, amber), flute-length rub zones (`depth > flute_length`, amber), and stickout/collet reach violations (`depth > stickout_length`, crimson) relative to the active cutter and Setup `+Z` axis. For `TaperedBallEndmill` and `ChamferMill`, distinguishes bottom tip radius (`r_tip` for concave corner fit) from upper tapered cutting diameter (`upper_diameter_mm` for narrow-slot wall clearance).

---

## Unified Tapered Cutter CAM Parity *(Phase 49 — p49-m2)*
- **Canonical `SurfaceCutterShape::TaperedBall` & Reconciled `Conical` (`crates/chip-cam/src/surface3d/cutter.rs`):**
  - `SurfaceCutterProfile::from_tool` derives `SurfaceCutterShape` directly from `AnalyticCutterEnvelope::from_geometry` (zero duplicated profile math), supporting exact `SurfaceCutterShape::TaperedBall` drop-cutter face/edge/vertex contact (solving exact tangent sphere-to-cone transitions $z_{\text{tan}} = R(1 - \sin\alpha)$, $r_{\text{tan}} = R\cos\alpha$), horizontal Minkowski disk dilation by `stock_to_leave_radial`, tapered cusp-height stepover, and gouge-safe chord simplification (`<= 0.002 mm`) on `Parallel3D`, `Scallop3D`, `Waterline3D`, `Adaptive3D`, `Pencil3D`, `Rotary2Linear`, and `Rotary4AxisSim`.
  - Steep walls (`slope > 90° - taper_angle_deg`) contact the tapered conical flank automatically rather than the ball nose alone, preventing wall gouges that a straight-ball approximation would miss.
- **`Deburr3D`, `VCarve` Narrow Engraving, & Tapered Cantilever Stiffness (`crates/chip-cam/src/{strategies/deburr3d.rs, machinability_physics.rs}`):**
  - `Deburr3D` evaluates tapered flank clearance along `TaperedBallEndmill` and narrow `ChamferMill` profiles against neighboring vertical walls; `VCarve` supports narrow engraving angles down to `5°` included angle (`5°..=160°`).
  - `machinability_physics.rs` models tapered-cutter variable cross-section cantilever stiffness (`∫ dz / I(z)` from tip radius to shank radius) instead of assuming a uniform slender tip diameter along the entire stickout, avoiding false `ToolDeflectionSnap` warnings on rigid tapered carving bits.

---

## Multi-Part Silhouettes & Shared Holding Tabs *(Phase 47 — p47-m4)*
- **All-Part Outer Silhouette Binding (`GeometrySelectionItem::PartOuterSilhouettes { part_keys: Vec<String> }`):**
  - Resolves outer XY silhouettes across all included (or filtered) composed Setup parts/instances in `Contour2D` (`crates/chip-cam/src/selection/`), allowing a single `Contour2D` profile operation to cut every nested sheet part or patterned instance without manual per-body edge picking.
- **Shared Holding Tabs (`HoldingTabsConfig.{shared_tabs, shared_tab_max_gap_mm}`, `crates/chip-cam/src/strategies/shared_tabs.rs`, `TabMarker3D.is_shared_bridge`):**
  - Pairs opposing perimeter segments across adjacent nested parts/instances whose inter-contour clearance lies within `shared_tab_max_gap_mm` (defaulting to tool-diameter-derived bridge clearance when unset), places aligned opposing holding tabs (`TabMarker3D.is_shared_bridge = true`) on both contours so neither adjacent cut severs the shared bridge, and rotates contour entry/exit seams away from shared-tab spans.
  - Verified in `chip-sim` (`verify_tabs`) across CPU and GPU volumetric `TriDexel` simulation confirming intact shared bridge material, zero `G0` rapid-into-stock collisions, and zero target B-Rep gouges.

---

## Single-Source-of-Truth Domain Consolidation *(Phase 50 — p50-m3–p50-m5)*
- **Canonical Multi-Part Posed AABBs & Rotary Radial Bounds (`crates/chip-cam/src/{setup.rs, rotary/mod.rs, rotary/window.rs}`, `p50-m3`):**
  - `SetupPartPlacement::posed_aabb_for_own_body` and `posed_aabb_in_map` evaluate exact posed bounding boxes honoring `mirror_x`, `mirror_y`, and `BodyId(body_index)` across Setup Inspector, 3D transform gizmo pivots, Lay-Flat / Align-Edge pickers, and auto-grid layouts.
  - `ResolvedRotaryConfig::resolve_radial_bounds` is the sole rotary radial envelope resolver consumed identically by `resolve_rotary_window` and the GUI Operation Inspector `[Heights]` tab, reporting exact circumscribed corner radius (`half * √2`) on square/rectangular rotary stock.
- **Shared Domain Parameter Parsers & Unified Stepover Dispatch (`crates/chip-cam/src/{operation.rs, params/mod.rs, heights.rs, wcs.rs}`, `p50-m4`):**
  - `OperationKind::parse_slug` / `parse_with_adaptive_flag`, `StrategyParams::set_stepover` (covering all 11 stepover strategies including `Pocket2D::Adaptive` `optimal_load` and explicitly rejecting non-stepover strategies such as `DrillBore`), `BoxAnchor27::parse` (strictly rejecting invalid anchor tokens without silent fallback), and `HeightSpec::parse` eliminate CLI-vs-MCP parameter parsing divergence.
- **Canonical Workholding Validation, Clamp Footprints, & Duplicate Offsets (`crates/chip-cam/src/workholding/`, `p50-m5`):**
  - Consolidates fixture dimension validation (`FixtureBody::validate_params`, `VBlockSpec::validate_params`), shared clamp nose-overhang margin (`CLAMP_NOSE_OVERHANG_MARGIN_MM`), `FixturePlateClamp::default_for_pitch` / `footprint_2d`, and yaw-projected `FixtureBody::offset_for_duplicate` (for `SetupBlock123` and other fixtures) into `chip-cam::workholding`, eliminating duplicate rules in `chip-project` and `chip-gui`.

---

## Single Vertical-Face Open Pocketing & V-Carve Start-Point Fidelity *(Phase 52 — p52-m1–p52-m2)*

1. **Open 2D Pocket / 2D Adaptive from Single Vertical Face (`crates/chip-cam/src/strategies/pocket2d/{mod,strategies,leads,vertical_wall,tests}.rs`, `selection/vertical_wall.rs`, `boundary_preview.rs`, `validation.rs`, `p52-m2`):**
   - Decomposes the former monolithic `pocket2d.rs` into focused `< 1,200`-LOC submodules (`mod.rs`, `strategies.rs`, `leads.rs`, `vertical_wall.rs`, `tests.rs`).
   - Selecting a single vertical planar face, convex vertical cylindrical face (such as rounding the end of a rectangular bar), concave vertical cylindrical face (open notch), or vertical extruded NURBS face on a 2D Pocket (`ContourParallel`, `ZigZag`) or 2D Adaptive operation automatically infers the stock-bounded air-side half-space clearing region via `resolve_vertical_wall_pocket_regions` (shared identically with live viewport `boundary_preview.rs`).
   - Applies convex tangent `open_shift` overrun so rectangular bar-end corners clear past arc tangency with zero residual cusps, subtracts the exact part Z-slab footprint for automatic anti-gouge protection, infers `FromSelection` Top/Bottom Z heights directly from the vertical wall bounds, enters strictly from free air outside the stock boundary, and emits an explicit `CamError::UnsupportedPocketFaceOrientation` (and blocking validation error) when a sloped non-vertical/non-horizontal face is selected.
   - Operates identically on both STEP B-Rep solids and segmented STL/OBJ/3MF meshes (`p52-m3`/`p52-m4` synergy).
2. **V-Carve Flat-Clamped Start-Point Fidelity & Clipped-Arc Hygiene (`crates/chip-cam/src/{strategies/vcarve.rs, avoid_regions.rs}`, `p52-m1`):**
   - Plunges directly to the exact first non-degenerate segment start in `emit_constant_z_loop` and degenerates clipped micro-chord / huge-radius (`R > 5,000 mm`) arcs in `avoid_regions.rs` to exact linear segments, eliminating unexpected full-circle arc artifacts during flat-depth V-Carving over curved TrueType/SVG artwork.

---

## Toolpath Geometry, Kinematics, & Clearance Inspector (`crates/chip-cam/src/toolpath_inspect.rs`, `p54-m1`)
- **Concise Summary & Full Geometric Inspection (`ProjectQuery::InspectToolpathSummary` / `ProjectQuery::InspectToolpath`):**
  - `ToolpathSummaryReport` surfaces pass count, segment breakdown by motion kind/role (`rapid`, `linear`, `arc`, `drill_cycle`, `plunge`, `ramp`, `lead_in`, `cut`, `finish_cut`, `lead_out`, `tab_ramp`, `link_transition`), cutting/rapid distances and estimated cycle times, min/max feedrates, tab markers, rapid lifts inserted, max lifted Z, WCS bounds, and warnings.
  - `ToolpathInspectionReport` adds separate cutting vs. rapid WCS bounds, rotary angular/radial/axial (`A/B`, `R`, `U`) envelopes, stock margin containment, distinct cutting Z levels (`distinct_z_levels_wcs`, `min/max_stepdown_mm`, `stepdown_uniform`), lateral stepover & theoretical cusp, `DetectedEntryMode` (`HelicalRamp`, `OpenAir`, `LinearRamp`, `PreDrill`, `CenterBore`, `Plunge`) with helical pitch/orbit radius, holding-tab alignment (`tab_marker_vs_ramp_center_err_mm`, `min_tab_bridge_z_wcs`, `min_tab_bridge_height_mm`), optional `include_clearances` minimum clearances to workholding fixtures (3D/XY/Z and rapid-over-fixture Z), keep-out regions, rotary chuck/tailstock, islands/walls, and relieved cutter necks, plus climb-vs.-conventional share (`climb_cutting_share_pct`), corner feedrate slowdown counts, drill cycle kinds/breakthrough, cutter-comp counts, arc-plane counts, and V-Carve acute-corner ramp slope angles.
- **Measured Operation Bottom Height Command (`ProjectCommand::SetOperationBottomHeightWcs`):**
  - Transactional command setting `op.heights.bottom` to `HeightReference::WcsOrigin` + `z_wcs` with finite-coordinate validation, atomic Undo/Redo, and downstream Rest Machining DAG invalidation—replacing GUI `measure_controller.rs`'s direct `legacy_doc_and_history_mut()` escape hatch.

---

## Command-Backed Operation Configuration, Selections, Holding Tabs, Advisor Fixes, & Derived Presets (`crates/chip-project/src/commands/op_config.rs`, `p55-m1`–`p55-m5`)

- **Six Core Operation Editing `ProjectCommand` Variants:**
  - `UpdateOperationConfig`: applies full or partial parameter updates while preserving `OperationStatus::Clean` on untouched operations, validating feed/RPM/geometry invariants, and running scoped Rest Machining invalidation (`mark_ops_dirty_with_rest`) exclusively across modified operations and their downstream Rest dependents (fixing CLI `op edit` status wiping).
  - `AssignOperationTool`: validates cutter compatibility against `OperationKind`, auto-matches workpiece material presets (or derives a physics-based Auto preset when no exact match exists), optionally applies feed/speed preset overrides, records Undo, and runs scoped Rest invalidation.
  - `UpdateOperationSelections`: replaces or modifies machining geometry selections and local boundary/avoid settings with scoped Rest invalidation and Undo support.
  - `UpdateOperationHoldingTabs`: updates holding-tab configuration and manual tab points (`Contour2D` / `Pocket2D`), rejecting negative or non-finite width/height/count parameters before mutating state.
  - `ApplyMachinabilityAdvisorFix`: executes a validated Machinability Advisor diagnostic fix across active operations while **skipping suppressed operations** (`op.suppressed == true` left untouched) and propagating scoped Rest invalidation only for modified operations with atomic Undo.
  - `MaterializeDerivedPresetForOperation`: materializes an auto-derived material cutting preset into the project tool library (`pub(crate) ProjectDocument::materialize_derived_preset_for_op`) and binds the operation's `preset_id` atomically with Undo.
- **Compile-Time Lock:** `invalidate_changed_rest_dependents`, `mark_ops_dirty_with_rest`, and `ProjectDocument::materialize_derived_preset_for_op` are locked `pub(crate)` and removed from `chip_project`'s public API.
- **Workholding & Placement Rest-Dependency Propagation (`p56-m1`–`p56-m5`):** `RemoveFixture`, `UpdateFixture`, `RemovePlateHardware`, `ApplyPartPattern`, `RemovePartPattern`, `NestSetupSheet`, `SetSetupModelPose`, and `SetSetupPartPlacement` all prune dangling fixture references and propagate dirty status uniformly across affected operations, downstream Rest Machining dependents, and transitive carryover Setups via `ProjectSession::execute_with_context`.
- **Tool, Preset, Machine-Swap, & Sketch Invalidation Propagation (`p57-m1`–`p57-m5`):** `UpdateProjectProperties`, `ApplyMatchingMaterialPresets` (including `AUTO_MATERIAL_PRESET_ID` bindings on material switch), `SwapProjectMachine`, `UpdateProjectTool`, `RemoveProjectTool(force=true)`, `SyncProjectTools`, `UpsertProjectToolPreset`, `RemoveProjectToolPreset`, and all geometry-changing 2D sketch commands (`UpdateSketchMetadata` on anchor/cut-depth changes, `RemoveSketch`, `AddSketchEntity`, `UpdateSketchEntity`, `MoveSketchEntity`, `DuplicateSketchEntity`, `RemoveSketchEntity`, `ReorderSketchEntity`, `TransformSketchLayer`, `RebuildSketches`) uniformly invalidate primary operations, V-Carve `clearing_tool_id` operations, downstream Rest Machining dependents, and transitive carryover Setups while preserving `OperationStatus::Clean` on unaffected operations and pure sketch `name`/`visible` toggles. Desktop GUI quick-sketch operation creation (`panels/sketch_inspector/mod.rs::create_quick_sketch_op`) routes exclusively through `ProjectCommand::AddOperation` + `UpdateOperationSelections`, retiring the direct `ops.push(op)` bypass.
- **Read-Only Filtered Generation Scope (`GenerationScope`, `p58-m1`–`p58-m5`):** `ProjectSession::{generate_blocking_filtered, generate_blocking_with_parts_filtered}` accept `GenerationScope::{All, Setup(usize), Operation { setup_idx, op_idx }}` (built via `GenerationScope::from_filters(&doc, setup_sel, op_sel)` with strict validation returning `CommandError::SetupNotFound` / `OperationNotFound`), automatically expanding upstream `RestMachiningMode::FromPrecedingOperations` and transitive carryover setup prerequisites in topological order without ever mutating `op.suppressed` or touching unrelated operations. Low-level `ToolpathCache::reconcile_project_statuses`, `JobDispatcher::{dispatch_operations, poll_events}`, and `generate_project_blocking*` are locked `pub(crate)` behind `ProjectSession`.
