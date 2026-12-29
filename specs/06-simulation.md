# 06 — Toolpath Simulation & Crash Verification

## Overview (`chip-sim` & `chip-stock`)
Before exporting G-code to a CNC controller, `chip-sim` (orchestrator, timeline, 6-rule verifier, CAD target adapters, and stage timing) and `chip-stock` (UI-agnostic volumetric stock kernels, meshers, metrology, and compute backends) provide **interactive visual playback**, **automated 6-rule crash/gouge/fixture verification**, **multi-setup volumetric stock carryover**, and **quantitative stock-vs-target error-volume / RMS metrology** across 3D STEP/STL/OBJ/3MF solids, 4th-axis rotary setups, and Pure-2D sheet setups (`models = []`).

---

## 1. Animated Toolpath & Cutter Playback
- **Color-Coded Toolpath Overlay:**
  - `G0` Rapid moves: Dashed yellow/amber lines
  - `G1` Plunge / Ramp moves: Red/coral lines
  - `G1` Cutting feed moves: Royal blue / cyan lines
  - `G2` / `G3` Circular, Helical, & Trochoidal arcs: Emerald green curves
  - Lead-in / Lead-out & Adaptive Micro-Lift transitions: Teal/magenta accents
- **Interactive Playback Scrubber:**
  - Play / Pause (`Space`), Step Forward / Step Backward by single motion segment (`←` / `→`), Jump to Next Operation / Tool Change (including two-stage V-Carve Flat Clearance -> V-Bit transitions).
  - Continuous timeline slider parameterized by **cumulative machining time** or **path distance**, with playback speed multiplier (`0.1x` to `50x`, plus "Instant Jump to End").
- **3D Cutter & Shank Visualization:**
  - Renders an accurate 3D revolution mesh of all **11** active `CutterGeometry` variants (`FlatEndmill`, `BullNoseEndmill`, `BallEndmill`, `TaperedBallEndmill`, `ChamferMill`, `TwistDrill`, `FaceMill`, `ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter`) revolved directly from `AnalyticCutterEnvelope::revolved_profile()` (`<= 0.01 mm` parity): cutting flutes/spheres/tapered cones/discs/inverted dovetail cones, relieved narrow necks, non-cutting shanks, and simplified collet/holder cones above `stickout_length`.
  - Live HUD readout at current scrub position: `Operation`, `Tool`, `XYZ` (in WCS), motion type (`G0`/`G1`/`G2`/`G3`), commanded `Feedrate`, `RPM`, and `Elapsed / Total Time` (or `Distance`) with percent complete (`0%`–`100%`).

---

## 2. Machining Time Estimator (`MachineKinematicsConfig`)
- Computes per-operation and per-setup cycle time using a trapezoidal velocity profile with GRBL-style junction-deviation cornering:
  - Uses programmed feedrate (`Vf`, including Adaptive radial chip-thinning and micro-lift return feeds) on `G1`/`G2`/`G3` moves, dwell durations (`G4`), and `MachineKinematicsConfig` parameters (sourced from `MachineKinematicsSpec` or defaults):
    - `rapid_rate_mm_min` (default `5000 mm/min`) on `G0` rapid moves
    - `accel_mm_s2` (default `500 mm/s²`) axis acceleration limit
    - `junction_deviation_mm` (default `0.05 mm`, GRBL `$11` cornering model)
    - `tool_change_time_sec` (default `15 s` ATC; `0 s` on non-ATC/manual profiles)
    - `max_rotary_rate_deg_min` (default `3600 deg/min`) for 4th-axis rotary slew moves
  - **Generation-to-Simulation Rotary Cycle-Time Parity (`chip-cl`, `chip-project` — *Phase 32 — M122*):** `ToolpathBuilder::finish()` and `GeneratedToolpath::recompute_stats()` incorporate rotary surface arc length ($R_{\text{eff}} \cdot \Delta\theta$) and the machine's `max_rotary_rate_deg_min` ceiling so Operation Tree / `chipcutter generate` cycle-time estimates stay within `±10%` of `chip-sim`'s Simulation Timeline.

---

## 3. Volumetric Stock Engines (`chip-stock`)
All three volumetric stock representations share a unified polymorphic container (`SimulatedStock`), unified periodic checkpoints (`StockCheckpointSnapshot`), a single playback cursor state machine (`StockPlaybackCursor`), shared cutter profile math (`AnalyticCutterEnvelope` across all **11** `CutterGeometry` variants including tangent sphere-to-cone `TaperedBallEndmill`, `flute_length_mm`-reconciled `Conical`, and non-monotonic relieved-neck `ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter`), and stock-local `f32`/`u32` GPU-compatible layouts:

### 3.1 2.5D Heightmap (Z-Dexel) Stock (`HeightfieldStock`)
- Uniform XY grid aligned with the Setup's stock bounds (`Standard`: `~512`, `Fine`: `~1024`, `Ultra`: `~2048` cells along the longest XY axis).
- Stores stock-local `z_stock: Vec<f32>`, `z_target: Vec<f32>` (upper envelope of the target B-Rep/mesh solid, or `-∞` in Pure-2D jobs), and `last_op_idx: Vec<u32>` (`UNCUT_OP_IDX = u32::MAX` for unmachined raw stock, enabling **Color by Operation**).
- Evaluates swept cutter envelopes analytically across linear, circular/helical, and sloped 3D V-carve/chamfer segments (`z_cut = z_tip(t) + P(r)`).

### 3.2 Full 3D Volumetric Tri-Dexel Stock (`TriDexelStock`)
- Axis-generic 3-plane orthogonal dexel lattice (`planes: [DexelPlane; 3]` parameterized by `Axis3::{X, Y, Z}`) at isotropic resolution (`Standard`: `160`, `Fine`: `288`, `Ultra`: `448` cells along the longest 3D axis).
- Each ray stores sorted solid intervals in a **flat fixed-`K` inline span pool** (`K = 4` × 16-byte `FlatDexelSpan { min_local: f32, max_local: f32, op_packed: u32, _pad: u32 }`, packing two `u16` op tags — `min_op_idx` and `max_op_idx` — inside `op_packed`, alongside `counts: Vec<u32>` and a rare CPU `BTreeMap` overflow side-table for `> K` cavities such as multi-form internal thread grooves).
- Accurately models vertical/steep walls without heightmap stair-stepping, horizontal features, true **3D undercuts** (helical internal/external thread milling, T-slots, `60°`/angled dovetails, concave Lollipop overhangs, and Lollipop underside back-chamfers) via exact bounded axial cut intervals (`cutting_z_interval_at_radius`) that preserve solid overhanging roofs intact, and full **4th-axis volumetric rotary stock removal** (analytical cardinal `0°/90°/180°/270°` indexed `3+1` fast path plus arbitrary-orientation rotary pose sweeping for oblique `3+1`, `2-Linear + Rotary`, and `Simultaneous 4-Axis` setups) on both CPU and GPU with live `stock_model` workpiece rotation and rotary chuck keep-out verification.

### 3.3 4th-Axis Polar Cylindrical Stock (`CylindricalStock`)
- Automatically selected on rotary Setups (`X/A`, `Y/B`, `Z/C` axes) when `SimEngineKind::Heightmap` is active (whereas `SimEngineKind::TriDexel` runs full 3D volumetric `TriDexelStock` on rotary Setups to capture non-star-shaped overhangs, eccentric under-axis voids, deep below-centerline indexed roughing passes, and undercut helical flutes). Stores a polar `(u_axial, θ) -> r_stock: Vec<f32>` radius grid alongside `r_target: Vec<f32>`, `last_op_idx: Vec<u32>`, and chuck keep-out geometry.
- Supports `2-Linear + Rotary` (wrapped/spiral/axial), `Indexed 3+1`, and full off-centerline `Simultaneous 4-Axis` swept contact, rotating the rendered workpiece cleanly on the GPU via the `stock_model: mat4x4<f32>` uniform.
- **Off-Axis Centerline-Void Diagnostic (`PolarRotaryCenterlineVoid` — *Phase 32 — M123*):** Before polar simulation completes, `target_mesh_has_rotary_centerline_void` samples axial slices across the target's `u` span to detect eccentric / non-star-shaped rotary solids whose cross-sections leave the rotary centerline open while having off-axis mass (e.g., eccentric crankshaft journals/crankpins). When detected under `SimEngineKind::Heightmap`, `chip-sim` emits a non-critical `Severity::Warning` diagnostic (`SimIssueKind::PolarRotaryCenterlineVoid`) explaining that polar cylindrical heightfields cannot model under-axis air gaps and recommending **Tri-Dexel (`3D Volumetric`)** simulation (`TriDexel` handles off-axis voids natively and emits no such warning).

---

## 4. `SimStockBackend` & Optional `wgpu` Compute (`gpu-compute`)
`chip-sim`'s single polymorphic driver (`run_setup_simulation_with_backend`) drives any implementation of `SimStockBackend`:
- **`CpuExactBackend` (Always Available, Pure-CPU Default):** Multi-threaded `rayon` exact volumetric kernels with zero `wgpu` dependency in default `chip-stock`/`chip-sim`/`chip-project` builds.
- **`WgpuComputeBackend` (`#[cfg(feature = "gpu-compute")]`):** Enabled by default in `chip-gui` (including `flatpak-portal`) and `chip-cli` with selectable `SimComputeBackendChoice { Auto, Gpu, Cpu }`:
  - **Shared or Headless `GpuSimContext`:** Shares `eframe`/`ViewportRenderer`'s `(Arc<wgpu::Device>, Arc<wgpu::Queue>)` in the GUI (zero extra device context) and lazily initializes a headless Vulkan/Metal/DX12 adapter in CLI/tests, falling back transparently to `CpuExactBackend` whenever no compute adapter is available.
  - **Tiled WGSL Compute Sweepers:** `16×16` tiled compute shaders with coarse AABB tile-binning and atomic fixed-point Rule 1–4 violation accumulation across all **11** `CutterGeometry` profiles (`GpuToolProfile` unchanged 64-byte `Pod` layout derived from `AnalyticCutterEnvelope` across `10` shape discriminants `0..=9`, adding `SHAPE_TAPERED_BALL = 9` alongside `SHAPE_LOLLIPOP`, `SHAPE_SLOTMILL`, and `SHAPE_DOVETAIL`):
    - `heightfield_sweep.wgsl` (2.5D heightfield)
    - `cylindrical_sweep.wgsl` (4th-axis polar cylindrical)
    - `tridexel_sweep.wgsl` (axis-generic `X`/`Y`/`Z` flat fixed-`K` pool with exact bounded undercut-head subtraction, relieved-neck/shank verification, and a hybrid per-ray atomic overflow safety valve that seamlessly resolves rare `> K` rays on CPU)
  - **GPU BVH Target Rasterization & Distance (`bvh_distance.wgsl`):** Uploads `chip-bvh`'s 32-byte `FlatBvhNode` and 48-byte `GpuTriangle` buffers directly to GPU for fast mesh target rasterization and signed-distance evaluation.
  - **GPU Parallel Reduction Metrology (`stock_metrics.wgsl`):** Computes remaining/excess/gouge volume, RMS, MAE, signed bias, P95/P99 histogram percentiles, max excess/gouge WCS locations, and `in_tolerance_surface_pct` via parallel GPU workgroup reductions in `< 1 ms`.
  - **Zero-Readback Direct GPU Rendering (`SimStockRenderSource::GpuGrid`) & Instant Error Heatmap:**
    - `Heightfield` and `Cylindrical` storage buffers render directly in `ViewportRenderer` via vertex-displaced WGSL pipelines (`vs_sim_heightfield_gpu`, `vs_sim_cylindrical_gpu`) with on-the-fly finite-difference normals—eliminating CPU tessellation and PCIe readback during Ultra playback.
    - `TriDexel` buffers render directly via a GPU Dual-Vertex Surface Nets compact-emit compute pass (`tridexel_emit.wgsl`, 32-byte aligned `PackedTriDexelQuad` records with snapped/relaxed dual corners and 12-bit octahedral per-corner crease-aware smooth normals covering the full worst-case `Ultra` grid within WebGPU's 128 MiB storage buffer limit) expanded on-the-fly by `vs_sim_tridexel_gpu` via `draw_indirect`.
    - **Crease-Preserving Mesh Skinning (`SimMeshOptions::mesh_skinning`):** Configurable visual display option in **Settings → Simulation** (`prefs.toml` `sim_mesh_skinning`, live-toggleable without re-running simulation sweeps). Enabling Mesh Skinning applies volume-preserving tangential/radial Taubin relaxation (`λ = 0.45, μ = -0.47`, **2 passes** on `HeightfieldStock` and `CylindricalStock`, **3 passes** on `TriDexelStock`, clamped `<= 0.45 * pitch`, pinned on outer stock planes and sharp `> 38°` creases) and per-corner crease-aware smooth normals across CPU and GPU so curved, helical, and sloped surfaces render silky smooth while 90° prismatic edges remain razor-sharp. Strictly visual — volumetric `StockErrorReport` metrology and 6-rule crash checks never read `mesh_skinning`.
    - Signed stock-vs-target **Error Heatmap** shading evaluates directly in WGSL against GPU target buffers and a `tolerance_mm` uniform (`< 0.1 ms` toggle and live `±tol` slider updates, even during live playback).
    - **VRAM-Bounded `GpuCheckpointCache`:** Stores periodic GPU buffer snapshots (`copy_buffer_to_buffer` restore + GPU tail-delta sweep) with automatic CPU spill on constrained adapters for `< 1 ms` interactive Ultra timeline scrubbing.

---

## 5. Automated Crash, Gouge, Fixture, & Engagement Verification
During simulation (and automatically during `chipcutter simulate` / `chipcutter build`), `chip-sim` evaluates six safety rules (with identical diagnostics across `CpuExactBackend` and `WgpuComputeBackend`) and logs structured **Simulation Diagnostics** clickable in the UI to jump the camera + timeline straight to the offending move:

| Check | Condition | Severity |
|---|---|---|
| **1. Rapid-into-Stock Crash** | A `G0` rapid move sweeps any cell/ray where the cutter enters uncut stock beyond `rapid_crash_tol_mm` | **Critical Error** (blocks G-code export unless explicitly acknowledged) |
| **2. Target Model Gouge** | When `models` has part solids, any cutting or rapid move penetrates the target solid beyond `gouge_tol_mm` (default `0.02 mm`); `ModelRole::Fixture` solids are excluded | **Critical Error** |
| **3. Flute Length / Neck Clearance Exceeded** | Engagement depth exceeds `flute_length` (Warning), OR non-cutting relieved neck / shank collides with uncut stock on `ThreadMill`, `LollipopEndmill`, `SlotMill`, or `DovetailCutter` (e.g., missing pre-slot throat or overhanging ceiling rub — **Critical Error**) | **Warning** / **Critical Error** (relieved-neck collision) |
| **4. Holder / Collet / Chuck Collision** | Stock or rotary chuck penetrates holder/collet envelope above `stickout_length` | **Critical Error** |
| **5. Excessive Plunge in Material** | Vertical plunge move (`ΔXY == 0`) with non-center-cutting cutter or axial penetration exceeding safe plunge depth (**Critical Error** when plunging a `ThreadMill`, `SlotMill`, or `DovetailCutter` vertically into solid un-cleared stock) | **Warning** / **Critical Error** (undercut/thread mill plunge) |
| **6. 3D Fixture Collision (`FixtureCollision`)** | Swept flute, shank, or holder/collet envelope penetrates any enabled `Setup.fixtures` solid (+ `clearance_margin_mm`, honoring `allowed_overcut_mm` on sacrificial spoilboards) across Heightfield, Tri-Dexel, and Cylindrical engines | **Critical Error** (blocks G-code export; colliding hardware highlights crimson in 3D viewport) |

### Multi-Setup & Multi-Angle `Indexed3Plus1` Volumetric Stock Carryover & Cumulative Metrology
- When `Setup.carryover_from_setup_id` is configured, `chip-project` simulates upstream Setups in `TriDexel` mode, rigidly transforms the final remaining `TriDexelStock` into the downstream Setup's WCS frame (`t = 0.0`), and evaluates cumulative end-of-job `StockErrorReport` metrics across all Setups.
- Inside a single `Indexed3Plus1` Setup (`0°` / `120°` / `240°`, etc.), whenever a downstream 3D roughing operation (`Adaptive3D`, `Waterline3D`) enables `RestMachiningMode::FromPrecedingOperations` following operations at different rotary index angles, `chip-project` sequentially sweeps preceding operations into a shared volumetric `TriDexelStock` and transforms the remaining in-process stock into the active virtual indexed WCS frame via `TriDexelStock::transform_to_frame`—verifying zero cross-angle rapid-into-stock crashes and zero target gouges across both CPU and GPU backends.
- `chipcutter simulate --all-setups` executes the full multi-setup carryover chain sequentially and emits both per-Setup diagnostics/metrics and the cumulative end-of-job `cumulative_error_report` in JSON (`--json`) and human-readable text modes.

---

## 6. Quantitative Error Metrology, GUI Controls, & CLI Benchmarking
- **`StockErrorReport`:** Computed across Heightfield, Tri-Dexel, and Cylindrical engines—reporting `total_error_volume_mm3`, `excess_volume_mm3`, `gouge_volume_mm3`, `material_removal_efficiency_pct`, `rms_error_mm`, `mean_abs_error_mm`, `mean_signed_error_mm`, `p95_abs_error_mm`, `p99_abs_error_mm`, `in_tolerance_surface_pct`, worst excess/gouge WCS locations, and per-operation error progression.
- **Part-Window vs. Chuck Holding-Stub Rotary Metrology (*Phase 32 — M123*):** On rotary Setups where stock extends beyond the target part's axial bounds `[part_u_min, part_u_max]` to leave an intentionally unmachined chuck holding stub (e.g., an `8 mm` blank stub gripping the workpiece in a 4-jaw chuck), both `CylindricalStock` and `TriDexelStock` (CPU & GPU) scope primary surface-deviation statistics (`rms_error_mm`, `p95_abs_error_mm`, `p99_abs_error_mm`, `max_excess_mm`, and `in_tolerance_surface_pct`) to the target part's axial envelope while populating optional backward-compatible `holding_stub_volume_mm3: Option<f64>` and `part_excess_volume_mm3: Option<f64>` fields. Both `chipcutter simulate` and the `chip-gui` Simulation HUD display the machined part error separately from the untouched holding-stub volume (leaving these fields `None` on non-rotary and full-length centered-shaft setups).
- **Simulation Timing Metadata (`SimTimingBreakdown`):** Every `SetupSimulationResult` records `target_setup_ms`, `sweep_ms`, `metrics_ms`, `total_ms`, `total_segments`, and `segments_per_sec` alongside `ActiveSimBackendInfo` (`is_gpu`, `adapter_name`, `backend_api`).
- **Desktop GUI Controls (`chip-gui`):** Engine (`Heightmap` / `Tri-Dexel`), Detail Level (`Standard` / `Fine` / `Ultra`), Compute Backend (`Auto (GPU)` / `GPU` / `CPU`), and Surface Display (**Smooth Skinned Surfaces / Mesh Skinning**) are configured centrally in **Settings → Simulation** (all persisted in `prefs.toml`). `simulate_setup_with_options_headless` is permanently deleted; headless simulation runs exclusively through `prefs.sim_{engine,backend,resolution}` and auto-promotes non-rotary setups to volumetric `TriDexel` whenever `Setup::requires_volumetric_sim()` or `setup.stock_transform.has_xy_tilt()` is true. The Simulation Timeline bar stays decluttered with a single clickable summary chip (`Tri-Dexel · Standard · GPU`) that jumps straight to **Settings → Simulation** (with stage-timing tooltips), alongside Error Heatmap, carryover, contextual undercut-cutter advisories, **`Simulate All Setups`** (when `project.setups.len() > 1`, executing the non-blocking multi-setup verification chain on a background worker and displaying per-setup + cumulative metrology), **`Export Metrology JSON...`** (saving structured error-volume, RMS, verification tolerance, and diagnostic JSON reports), a collapsible **`Verification Tolerances`** section (`gouge_tol_mm`, `rapid_crash_tol_mm`, `radial_wall_skin_mm` with `Reset Defaults`), live unit-aware **`Tol`** and **`Heatmap Max Scale`** (`0.05..20.0 mm`) controls in the Error Metrics dashboard, plus headless capture overrides (`--capture-sim-backend`, `--capture-sim-engine`, `--capture-sim-resolution`, `--capture-sim-heatmap`). Simulation calculation is started/cancelled from the top toolbar `Simulate` button, and live `0%`–`100%` progress is displayed in a single compact progress bar next to the top toolbar's `Generate` / `Simulate` / `Post` buttons.
- **Headless CLI (`chipcutter simulate` & `chipcutter build`) & MCP (`simulate`):** `simulate` supports optional `--engine <heightmap|tri-dexel>` (auto-selecting `TriDexel` when omitted and `Setup::requires_volumetric_sim()` is true, matching GUI and MCP), `--backend <auto|gpu|cpu>`, `--resolution <standard|fine|ultra>`, `--tolerance <mm>`, `--benchmark` (structured timing & throughput table), `--json` (machine-readable stdout JSON including `backend`, `timing`, `diagnostics`, and `error_report`), and `--report <path>`. All three front-ends validate engine, compute backend, and resolution strings strictly through canonical `SimEngineKind::from_str_loose`, `SimComputeBackendChoice::from_str_loose`, and `SimResolution::from_str_loose` parsers—rejecting invalid values deterministically rather than silently falling back. `chipcutter build` automatically promotes its mandatory pre-post safety gate to volumetric `TriDexel` (`Auto`) whenever a Setup uses undercut strategies (`SlotUndercut`, `Dovetail`, `Undercut3D`), relieved-neck undercut cutters (`LollipopEndmill`, `SlotMill`, `DovetailCutter`), tilted stock, or multi-setup stock carryover.

---

## Phase 34 (Completed — M128–M131) — Oriented Stock Simulation, Per-Setup Pose Carryover, & Rotary Module Collisions

1. **Analytic Oriented-Stock Initialization (`chip-stock`, `chip-sim`, M130):**
   - `StockShapeSpec` mirrors `ResolvedStockGeometry`'s oriented box frame (OBB center, orthonormal basis, half-extents) and oriented cylinder axis while preserving the exact axis-aligned fast path and golden parity when `stock_transform.is_identity()`.
   - `TriDexelStock::from_stock_spec` initializes oriented boxes via exact ray-OBB slab intersections and oriented cylinders via exact ray-cylinder quadratic + axial slab intersections across all 3 orthogonal dexel planes (`X`, `Y`, `Z`), feeding both `CpuExactBackend` and `WgpuComputeBackend` without shader changes.
   - `HeightfieldStock::from_stock_spec` evaluates exact vertical `-Z` ray intersections for Z-yawed / translated blanks, and `CylindricalStock::from_stock_spec` evaluates exact outward radial ray intersections against oriented rotary blanks.
   - `Setup::requires_volumetric_sim()` automatically promotes simulation (and `chipcutter build`'s pre-post safety gate) to `TriDexel` whenever `Setup.stock_transform.has_xy_tilt()` is `true`.
2. **Per-Setup Model Pose Carryover (`chip-cam`, `chip-project`, M129):**
   - Because `Setup.model_transform` composes rigidly into `ResolvedSetup.frame`, multi-setup `TriDexelStock::transform_to_frame(src.frame, dst.frame, ...)` automatically transfers Op 1's remaining machined stock onto an independently oriented Op 2 part with zero geometry duplication or alignment drift.
3. **Rule 6 Collision Coverage for 4th-Axis Rotary Module Fixtures (M128):**
   - `FixtureKind::RotaryModule` (`CarveraAir4thAxis`, `MakeraZ14thAxis`, `Custom`) resolves to a watertight `TriMesh3D` + `FlatBvh` covering headstock, 3-jaw or 4-jaw chuck (`Forward` / `Reverse` jaws), optional tailstock, and base plate, participating directly in Rule 6 `FixtureCollision` across Heightfield, Tri-Dexel, and Cylindrical engines.

---

## Phase 38 (Completed — p38-m1–p38-m2) — Surface Cutting-Speed & Finish-Estimate Heatmap

1. **Effective Contact Diameter & Cutting-Speed / Finish Physics (`chip-tools`):**
   - Evaluates effective contact diameter $D_{\text{eff}}(\theta, \Delta z)$ across all `CutterEnvelopeShape` variants (accounting for ball-nose spherical contact angle and zero-SFM center-tip contact, bull-nose corner-radius transitions, chamfer/V-bit conical taper, and relieved-neck undercut profiles).
   - Computes effective peripheral cutting speed $V_{c,\text{eff}}$ (`effective_cutting_speed_m_min`), effective chipload (`effective_chipload_mm_tooth`), rubbing/dwell/speed-spike classification (`SurfaceCutFlags`, `classify_surface_cut`) against `WorkpieceMaterialProfile`, and theoretical cusp/finish roughness (`estimate_surface_finish`).
2. **Backend-Agnostic `rayon` + `SegmentBvh` Post-Pass (`chip-stock`, `chip-sim`, `chip-project`):**
   - Preserves WebGPU's `8/8` storage-buffer ceiling and Windows FXC compiler budget with **zero WGSL shader changes**: CPU stock meshers (`HeightfieldStock`, `CylindricalStock`, `TriDexelStock`) emit an optional `SimStockMesh::vertex_op_idx: Vec<u32>` sidecar, and `crates/chip-sim/src/surface_finish.rs` executes a `rayon`-accelerated per-operation `chip-bvh::SegmentBvh` post-pass over the machined surface vertices (including 4th-axis inverse rotation and kinematics-limited combined linear + rotary surface velocity).
   - Adds `SimStockColorMode::{CuttingSpeedHeatmap, FinishEstimateHeatmap}` with perceptual RGBA ramps (`cutting_speed_to_heatmap_rgba`, `finish_estimate_to_heatmap_rgba`) and structured `SurfaceFinishReport` + per-operation `OperationSurfaceFinishSummary` (`analyzed_vertex_count`, `min/median/p95/max_vc_m_min`, `min/median/max_surface_feed_mm_min`, `rubbing_area_pct`, `dwell_area_pct`, `speed_spike_area_pct`, `median_estimated_cusp_um`, `p95_estimated_cusp_um`, `estimated_finish_score`, `material_recommended_vc_range_m_min`, `per_operation`).
   - Opt-in via `SetupSimulationInput::evaluate_surface_finish`; leaves `StockErrorReport` metrology and all 6 collision/gouge verification rules identically invariant across CPU and GPU backends.
3. **CLI & MCP Parity (`chip-cli`, `chip-mcp`):**
   - `chipcutter simulate --surface-finish` (with `--json` / `--report`) and `chip-mcp`'s `simulate` tool (`surface_finish: true`) emit structured `surface_finish_report` payloads alongside standard metrology and diagnostics.

---

## Phase 42 (Completed — p42-m2, p42-m4–p42-m5) — Signed Winding-Number Multi-Body Tri-Dexel Targets, Part/Line Provenance, & Standalone G-Code Backplot

1. **Signed Nonzero Winding-Number Multi-Body Tri-Dexel Target Union (`crates/chip-stock/src/tridexel/grid.rs`, `p42-m2`):**
   - Replaces even-odd ray-crossing parity in `rasterize_triangles_onto_plane` with **signed nonzero winding-number accumulation** whenever the input target mesh passes `is_mesh_consistently_oriented` (checking shared-edge opposing orientation consistency across all triangles): overlapping or coplanar-touching bodies in a multi-part composed Setup CAD document compute their exact boolean union instead of canceling interior overlaps to air.
   - Retains an automatic mixed-winding fallback (plus same-sign grazing-edge deduplication when `total_winding != 0`) so unoriented or inconsistently wound imported meshes continue to rasterize cleanly without dropping solids.
2. **Multi-Part Gouge & Source-Line Provenance (`crates/chip-sim/src/{timeline.rs, verifier.rs}`, `p42-m2` & `p42-m4`):**
   - `SimDiagnostic` adds backward-compatible optional provenance fields (`#[serde(default, skip_serializing_if = "Option::is_none")]`):
     - `part_name: Option<String>` — identifies which placed part/body was gouged in multi-model / multi-body Setups across `Heightmap`, `TriDexel`, and `Cylindrical` verifiers (populated via `ComposedCadProvenance.body_display_names` / target body names).
     - `source_line: Option<usize>` and `source_gcode: Option<String>` — maps every crash, gouge, neck-clearance, holder, plunge, or fixture diagnostic back to its exact 1-based G-code line and raw block text during standalone G-code backplot.
   - `MotionSpan` and `ScrubSnapshot` likewise carry `source_line: Option<usize>` (via `SimSourceProvenance` on `SimOperationInput`), enabling 1-to-1 bidirectional synchronization between the 3D simulation scrubber, the `[G-Code Preview]` pane, and clickable `[Diagnostics]` rows.
3. **Standalone G-Code Backplot & 6-Rule Crash Verification (`chip-gcode` + `chip-project::backplot` + `chip-sim`, `p42-m4`–`p42-m5`):**
   - `chip-project::backplot::run_gcode_backplot(&BackplotRequest)` parses any external `.nc`/`.ngc`/`.tap`/`.gcode`/`.cnc` program through `chip-gcode`, resolves cutters deterministically (`BackplotToolBinding` explicit tool specs / tool library lookup / structured header hints / safe fallback with warnings), resolves raw stock (explicit CLI/MCP/GUI box or cylinder spec, parsed header stock hint, or auto-sized from cutting extents), loads optional reference target CAD/mesh solids and optional machine travel/spindle/feed limits, and executes `chip_sim::run_setup_simulation` (defaulting to volumetric `SimEngineKind::TriDexel`) across all **6 physical crash/gouge rules** without creating or mutating any `ProjectDocument`.
   - Emits a structured `BackplotReport` combining parse diagnostics, resolved tool/stock tables, machine limit findings, full `SetupSimulationResult` metrology + 6-rule diagnostics (with `source_line` and `source_gcode`), and cycle-time estimates across GUI (`WorkspaceMode::GCodeBackplot`), CLI (`chipcutter verify-gcode`), and MCP (`verify_gcode` / `gui_open_gcode_backplot`).

---

## Phase 49 (Completed — p49-m3–p49-m4) — 6-Backend CPU/GPU Tapered-Ball & Reconciled-Conical Parity and Tapered Backplot Fidelity

1. **6-Backend CPU/GPU `SHAPE_TAPERED_BALL = 9` & Reconciled `Conical` Parity (`chip-stock`, `chip-sim`, `p49-m3`):**
   - Packs `SHAPE_TAPERED_BALL = 9` (`tip_radius`, `taper_angle`, `z_tan`, `r_tan`, `upper_radius`) into the existing 64-byte `Pod` `GpuToolProfile` derived directly from `AnalyticCutterEnvelope` and evaluates exact tangent sphere-to-cone and `flute_length_mm`-capped conical profiles across all **6 simulation backends** (CPU+GPU `HeightfieldStock`, CPU+GPU `TriDexelStock`, and CPU+GPU `CylindricalStock`) plus `chip-sim/src/surface_finish.rs` effective contact diameter.
   - Verified by deterministic CPU-vs-GPU parity and theoretical groove-top-width metrology tests on both narrow `20°` V-engraving bits and `5°` tapered ball-nose endmills across top-down 2.5D, volumetric 3D, and 4th-axis rotary stock simulation.
2. **Lossless Standalone Backplot Tapered Tool Resolution (`chip-gcode`, `chip-project::backplot`, `p49-m4`):**
   - `BackplotToolBinding::Spec` and `HeaderToolHint` carry `tip_diameter_mm`, `taper_angle_deg`, `included_angle_deg`, and `HeaderCutterKind::TaperedBallEndmill`, eliminating legacy hardcoded `90°` chamfer and straight-ball fallbacks when resolving ChipCutter or Fusion 360 G-code tool headers, CLI `--tool` specs, MCP `verify_gcode` tool entries, or GUI Backplot Inspector overrides.

---

## Phase 50 (Completed — p50-m1–p50-m2, p50-m5) — Full-Assembly `HolderProfile` 6-Backend Parity & Canonical Backplot Consolidation

1. **Unified `HolderProfile` Across All 6 CPU/GPU Stock Simulation Kernels (`chip-tools`, `chip-stock`, `p50-m1`):**
   - Extends `GpuToolProfile` cleanly from `64` bytes to `80` bytes (`5 × 16 B` `Pod` layout) carrying `holder_body_radius_mm`, `holder_cone_z0_mm`, and `holder_cone_z1_mm` from `chip-tools::HolderProfile` across all 3 WGSL shaders (`heightfield_sweep.wgsl`, `tridexel_sweep.wgsl`, `cylindrical_sweep.wgsl`) and all 3 CPU sweep engines (`HeightfieldStock`, cardinal & oriented `TriDexelStock`, `CylindricalStock`).
   - Replaces the legacy flattened `holder_nut_radius_mm` approximation and removes the oriented Tri-Dexel `stickout + 40 mm` height cap with exact 3-zone collet-nut / `1.25×` upper cone / semi-infinite upper holder body clearance checks and full `max_assembly_radius_mm()` bounding, verified by CPU-vs-GPU upper-holder parity integration tests (`crates/chip-stock/tests/holder_envelope_parity.rs`) and 4-driver BDD scenarios.
2. **All-11-Variant Backplot Header Reconstruction & Unified Machine Limit Checks (`chip-cl`, `chip-gcode`, `chip-project::backplot`, `p50-m2`, `p50-m4`, `p50-m5`):**
   - Reconstructs all **11** `CutterGeometry` variants (including `ThreadMill`, `LollipopEndmill`, `SlotMill`, and `DovetailCutter`) from `chip-cl::header_schema` comments without Lollipop-as-FlatEndmill misclassification or inch `25.4×` double-scaling, delegates `BackplotToolBinding::Spec::into_tool` to `CutterGeometry::default_for_kind`, and delegates machine travel/spindle/feed limit checks to `chip-machines::MachineDefinition`.

---

## Interactive Simulated Stock Caliper & Unified Metrology Projection (`crates/chip-stock/src/caliper.rs`, `crates/chip-sim/src/{stock_caliper.rs, metrics_report.rs}`, `p54-m1`)

1. **Canonical Simulation Metrology Report (`ProjectQuery::QuerySimulationMetrics` -> `SimulationMetricsReport`):**
   - Projects any completed `SetupSimulationResult` into a single `Serialize`/`Deserialize` report surfacing initial/starting/remaining/removed stock volumes, cycle times (cut/rapid/dwell/tool-change), diagnostic issue counts, optional `StockErrorReport` (excess/gouge/holding-stub volumes, RMS/MAE/signed-bias/P95/P99, in-tolerance surface %, max gouge/excess WCS coordinates), optional `SurfaceFinishReport`, and optional cumulative `MultiSetupSimulationMetrics` across ordered setups—closing the single-setup Removed/Remaining volume parity gap in the GUI Simulation HUD.
2. **Stateless Post-Simulation Stock Caliper (`ProjectQuery::ProbeSimulatedStock` -> `StockCaliperReport`):**
   - Supports five typed `StockCaliperProbe` modes identically across `HeightfieldStock`, `TriDexelStock`, and `CylindricalStock` (CPU and GPU-readback stocks):
     - `Point { point_wcs }`: top stock surface Z (or rotary radius), remaining thickness, cut depth, and target deviation.
     - `Ray { origin_wcs, dir_wcs }`: arbitrary 3D multi-span ray returning all solid entry/exit intervals (`StockRaySpan`) and internal undercut air cavities (`StockAirCavity`, `max_cavity_height_mm`), rejecting zero-length or non-finite directions via `QueryError::InvalidProbeGeometry`.
     - `VerifyTabs`: holding-tab bridge height above adjacent through-cut kerfs and kerf bottom clearance across active operations (`TabVerificationReport`).
     - `GrooveSection { start_xy_wcs, end_xy_wcs, z_ref_wcs }`: cross-section groove top width, bottom width, and depth (`StockGrooveSectionReport`).
     - `RotaryUZones { zones, tolerance_mm }`: per-zone remaining min/max/mean radius and target-deviation metrology along rotary axial `[u_min, u_max]` intervals (`RotaryUZonesReport`).
   - Retires all three legacy duplicated prober stacks in `chip-cli`, `chip-mcp`, and `chip-bdd` (locked permanently at `0` duplicates by `command_encapsulation_guard.rs`).
3. **Transitive Multi-Setup Carryover Stock Invalidation Guarantees (`p55-m1`–`p55-m5`, `p56-m1`–`p56-m5`, `p57-m1`–`p57-m5`):**
   - Whenever an upstream Setup's WCS, stock dimensions/mode, rotary configuration, carryover link, workholding fixtures, locating-pin plate hardware, part placements, model pose, patterns, sheet nesting, project workpiece material / matching presets, target machine / swapped cutters, referenced project tools / cutting presets (primary or V-Carve clearing), or sketch geometry / face anchors / layer transforms change through `ProjectSession::execute` / `execute_with_context`, `chip-project` computes the exact transitive closure of downstream `carryover_from_setup_id` dependents, marks all affected Setup operations `Dirty`, reports `invalidated_setup_ids` uniformly across GUI, CLI, and MCP, and prevents stale upstream carryover stock from feeding downstream Op-2/Op-3 simulations (`ProjectDocument::mark_setup_and_carryover_dependents_dirty` and `mark_sketch_dependent_ops_dirty` are locked `pub(crate)`).
4. **Cross-Surface Simulation Parity, Canonical DTOs, & Batch Export Safety Gate (`p60-m2`, `p60-m3`):**
   - **Consistent `Auto` Backend Default & Unified `ProjectSimReportJson`:** CLI (`simulate`, `build`, `verify-gcode`), Standalone MCP (`simulate`, `build_gcode`), and Embedded GUI MCP (`simulate`, including `all_setups = false` with strict `from_str_loose` parsing and forwarded verification flags) standardize on `SimBackendKind::Auto` and emit canonical `chip-project/src/reports::{ProjectSimReportJson, SetupSimReportJson, VerifyGcodeReportJson}` payloads (with `ActiveSimBackendInfo::adapter_name` and `SimDiagnosticCounts::colliding_fixture_ids`).
   - **MCP `build_gcode` Multi-Setup Carryover Chain:** When any setup in a project declares `carryover_from_setup_id`, Standalone MCP `build_gcode` runs `simulate_all_setups_with_parts` (`TriDexel` carryover chain) instead of isolated per-setup simulation and surfaces custom-post provenance warnings uniformly.
   - **Desktop GUI Backplot `sim_error` Tally & `Export All Setups…` Safety Gate:** GUI backplot diagnostics use canonical `BackplotReport` tally helpers (fixing `sim_error` under-counting), multi-setup summaries route through `SimulationMetricsReport::build_multi_setup_summary`, and Desktop GUI `Export All Setups…` enforces the same pre-export simulation safety gate as single-setup `Export G-Code…` (blocking critical collisions/gouges and warning on unverified setups with an explicit override modal).
