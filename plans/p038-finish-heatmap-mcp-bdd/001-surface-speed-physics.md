# Milestone p38-m1 Implementation Plan — Surface Cutting-Speed & Finish-Estimate Kernel, CLI, & MCP Parity

## Goal

Deliver the UI-agnostic physics kernel, stock-mesher operation-tag sidecar, `rayon`-accelerated `SegmentBvh` post-pass, `SurfaceFinishReport`, and CLI + MCP parity for the **Surface Cutting-Speed & Finish-Estimate Heatmap** across `chip-tools`, `chip-stock`, `chip-sim`, `chip-cli`, and `chip-mcp`. Compute per-vertex effective cutting speed $V_{c,\text{eff}}$, ball-nose/bull-nose/conical effective contact diameter $D_{\text{eff}}(\theta, \Delta z)$, local chipload & rubbing detection against `WorkpieceMaterialProfile`, 4th-axis combined linear+rotary surface velocity, dwell & speed-spike classification, and theoretical cusp/finish roughness without adding any storage buffers to the WGSL compute sweepers (preserving WebGPU's `8/8` `max_storage_buffers_per_shader_stage` ceiling and Windows FXC budget) and without altering `StockErrorReport` or 6-rule collision verification.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-38-m1` / `../ChipCutter-wt-p38-m1`
- **Crates & Files:**
  - `chip-tools`:
    - `crates/chip-tools/src/envelope.rs` — add effective contact diameter $D_{\text{eff}}(\theta, \Delta z)$ across `CutterEnvelopeShape` (`Ball`, `BullNose`, `Conical`/V-bit/Chamfer, `Lollipop`, `Flat`, `Face`, `SlotMill`, `Dovetail`, `ThreadMill`) with unit tests verifying angle/height boundaries and zero-diameter center-tip behavior
    - `crates/chip-tools/src/feeds_speeds.rs` — add pure cutting-speed & finish-physics helpers: effective cutting speed $V_{c,\text{eff}} = \pi D_{\text{eff}}\cdot\text{RPM}/1000$ (`m/min`), rubbing detector comparing $V_{c,\text{eff}}$ against `WorkpieceMaterialProfile::recommended_sfm_range_m_min` and local chipload $f_z$ against `min_chip_thickness_mm`, and theoretical finish/scallop roughness estimator combining pass-spacing cusp height, feed-mark cusp, and rubbing penalty
  - `chip-stock`:
    - `crates/chip-stock/src/visual.rs` — extend `SimStockColorMode` with `CuttingSpeedHeatmap` and `FinishEstimateHeatmap` variants (preserving `Metallic`, `ByOperation`, and `ErrorHeatmap` serde compatibility) and add perceptual colormap helpers (`cutting_speed_to_heatmap_rgba`, `finish_estimate_to_heatmap_rgba`)
    - `crates/chip-stock/src/types.rs` — add optional parallel `pub vertex_op_idx: Vec<u32>` sidecar (`#[serde(default)]` / empty when not requested) alongside `SimColoredVertex` buffers so post-passes skip uncut faces (`UNCUT_OP_IDX`) and restrict lookups strictly to each machined vertex's final cutting `op_idx`
    - `crates/chip-stock/src/heightfield/mesher.rs`, `crates/chip-stock/src/cylindrical/mesher.rs`, `crates/chip-stock/src/tridexel/mesher.rs` — populate `vertex_op_idx` cleanly during CPU stock mesh extraction (zero extra cost when unrequested or empty)
  - `chip-sim`:
    - `crates/chip-sim/src/timeline.rs` — add `#[serde(default)] pub flutes: u32` to `OperationTimelineSummary` (and propagate flute count from `SweepToolSpec` / tool specs so local chipload $f_z = v_f / (\text{RPM} \cdot z)$ is exact per span)
    - `crates/chip-sim/src/surface_finish.rs` *(NEW)* — pure-Rust `rayon`-accelerated post-pass building per-operation `chip-bvh::SegmentBvh` over cutting `MotionSpan` chords (inverse-rotating 4th-axis chords and spindle axes into stock-local space via `RotaryStockSpec::rotate_point_wcs(p, -rotary_deg)`), deriving kinematics-limited surface velocity from `MotionSpan` (`ds / dt * 60.0`, including rotary $r_{\text{eff}}\Delta\theta$ arc velocity and `feed_opt` corner/arc slowdowns), writing `SimColoredVertex.color_rgba` for `CuttingSpeedHeatmap` and `FinishEstimateHeatmap`, and aggregating `SurfaceFinishReport`
    - `crates/chip-sim/src/result.rs` & `crates/chip-sim/src/lib.rs` — attach optional `surface_finish_report: Option<SurfaceFinishReport>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`) to `SetupSimulationResult`, expose opt-in evaluation toggle on simulation config so existing runs remain zero-overhead by default, and re-export new types
  - `chip-cli`, `chip-mcp`, `docs/`, & `skills/`:
    - `crates/chip-cli/src/commands/validate_sim_build.rs` — add `--surface-finish` flag to `chipcutter simulate` and emit `surface_finish_report` in `--json`, `--report`, and human-readable summaries (preserving `size_of::<Cli>() <= 64`)
    - `crates/chip-mcp/src/catalog/tools_schema.rs` & `crates/chip-mcp/src/executor/ops_pipeline.rs` — expose `surface_finish: bool` option and structured `surface_finish_report` JSON payload in the `simulate` MCP tool
    - `docs/cli-reference.html`, `docs/cli-reference.md`, `skills/chipcutter-cli/` — regenerate CLI docs and synchronize the CLI agent skill
  - `chip-bdd` & `behavior/`:
    - `crates/chip-bdd/src/driver/` & `crates/chip-bdd/src/steps/` — wire `InProcess`, `CLI`, and `GUI` bindings for the 3 core physics/invariance scenarios
    - `behavior/simulation/surface_speed_and_finish_heatmap.feature` — untag scenarios 1–3 once passing across all three drivers (scenario 4 remains `@ignore` for `p38-m2`)
- **New Dependencies:** None.
- **Invariants Preserved:**
  - **WebGPU `8/8` Storage-Buffer Ceiling:** Zero changes to `heightfield_sweep.wgsl`, `tridexel_sweep.wgsl`, or `tridexel_emit.wgsl`; GPU-simulated stock is analyzed identically via the backend-agnostic post-pass.
  - **Metrology & Safety Invariance:** Enabling surface finish analysis leaves `StockErrorReport` (excess/gouge volumes, RMS/MAE/P95/P99, in-tolerance %) and all 6 collision verification rules byte-for-byte / bit-for-bit identical.
  - Strictly UI-agnostic core crates (`chip-tools`, `chip-stock`, `chip-sim`, `chip-cli`, `chip-mcp`), zero `unsafe`, zero `unwrap()`/`expect()` in library crates, canonical `f64` mm math with `chip-math` epsilon guards.
  - Zero edits to pre-existing `.feature` files (Rule 5).

---

## Proposed Changes

### 1. Effective Contact Diameter & Cutting-Speed / Finish Physics (`chip-tools`)
- **Effective Contact Diameter (`crates/chip-tools/src/envelope.rs`):**
  - Add `CutterEnvelopeShape::effective_contact_diameter_mm(&self, contact_normal_z: f64, contact_z_above_tip_mm: f64) -> f64` using the contact surface normal's axial cosine $\cos\theta = |\hat{n}\cdot\hat{a}|$ (where $\hat{a}$ is the stock-local spindle axis and $\sin\theta = \sqrt{(1 - \cos^2\theta).max(0.0)}$):
    - `Ball { radius }`: $D_{\text{eff}} = 2 r \sin\theta$ (drops smoothly to `0.0 mm` at flat center-tip contact $\theta = 0$).
    - `BullNose { radius, corner_radius }`: $r_{\text{flat}} = (r - r_c).\max(0.0)$; $D_{\text{eff}} = 2(r_{\text{flat}} + r_c \sin\theta)$.
    - `Conical` / V-bit / Chamfer: $D_{\text{eff}} = 2 r(\Delta z)$ evaluated cleanly from tip radius + half-angle tangent clamped to `[tip_diameter, body_diameter]`.
    - `Lollipop { radius, .. }`: $D_{\text{eff}} = 2 r \sin\theta$ across both lower and upper hemispheres.
    - `Flat`, `Face`, `SlotMill`, `Dovetail`, `ThreadMill`: outer cutting diameter (with bevel taper radius $2 r(\Delta z)$ along `Dovetail` flanks when $\Delta z$ lies within flute height).
- **Cutting Speed, Rubbing, & Finish Estimator (`crates/chip-tools/src/feeds_speeds.rs`):**
  - Compute effective surface cutting speed $V_{c,\text{eff}} = \pi D_{\text{eff}} \cdot \text{RPM} / 1000.0$ (`m/min`) and effective chipload $f_z = v_{\text{surf}} / (\text{RPM} \cdot \max(\text{flutes}, 1))$ (`mm/tooth`).
  - Classify vertex states against `WorkpieceMaterialProfile`:
    - **Rubbing:** $V_{c,\text{eff}} < 0.25 \cdot V_{c,\text{min}}$ (e.g., ball-nose center-tip near zero SFM) OR $f_z < \text{min\_chip\_thickness\_mm}$.
    - **Dwell:** local surface feed velocity $v_{\text{surf}} < 0.15 \cdot v_{\text{nom}}$ (sharp deceleration / rotary stall).
    - **Speed Spike:** $v_{\text{surf}} > 1.35 \cdot v_{\text{nom}}$ or $V_{c,\text{eff}} > 1.35 \cdot V_{c,\text{max}}$.
  - Compute a deterministic theoretical finish / cusp proxy (`estimated_cusp_um` / finish quality score in `[0.0, 1.0]`) combining local stepover/pass-spacing cusp estimate, feed-per-tooth mark cusp ($f_z^2 / (8 R_{\text{eff}})$), and a rubbing/dwell surface-smear penalty.

### 2. Stock Mesher Operation-Index Sidecar & Color Modes (`chip-stock`)
- Add `SimStockColorMode::CuttingSpeedHeatmap { min_m_min: f64, target_m_min: f64, max_m_min: f64 }` and `SimStockColorMode::FinishEstimateHeatmap { target_cusp_um: f64, max_cusp_um: f64 }` in `crates/chip-stock/src/visual.rs` with clean perceptual RGBA ramps:
  - Cutting-Speed Heatmap: deep violet/magenta (`0` / rubbing zone) → amber (under-speed) → emerald green (optimal material SFM band) → orange/red (over-speed / spike).
  - Finish-Estimate Heatmap: emerald/teal (smooth predicted finish) → warm yellow (moderate cusp) → coral/red (rough cusp, rubbing smear, or dwell mark).
- Extend CPU stock mesh output (`SimStockMesh` in `crates/chip-stock/src/types.rs`) with `pub vertex_op_idx: Vec<u32>` populated by `heightfield/mesher.rs`, `cylindrical/mesher.rs`, and `tridexel/mesher.rs` when `include_vertex_op_idx` is enabled. Uncut stock vertices carry `UNCUT_OP_IDX` and render in neutral muted raw-stock shading (`RAW_STOCK_TOP_COLOR` / `RAW_STOCK_SIDE_COLOR`) so heatmaps highlight machined surfaces unambiguously.

### 3. `rayon`-Accelerated `SegmentBvh` Surface-Finish Post-Pass (`chip-sim`)
- **Why Post-Pass Over GPU Sweep Buffers:** `heightfield_sweep.wgsl`, `tridexel_sweep.wgsl`, and `tridexel_emit.wgsl` already saturate WebGPU's `8/8` storage buffer binding limit and Windows FXC compiler complexity. Running a backend-agnostic post-pass over the final (or scrub-cursor) stock mesh + `SetupTimeline` avoids touching WGSL shaders, works identically across CPU and GPU `Heightfield`, `TriDexel`, `Cylindrical`, and 4th-axis `TriDexel`, and runs in milliseconds via `rayon`.
- **Per-Operation `SegmentBvh` & 4th-Axis Inverse Rotation (`crates/chip-sim/src/surface_finish.rs`):**
  - Partition active cutting `MotionSpan`s (`!is_rapid`, `dt > eps`, up to optional `seg_cursor`) by `op_idx`.
  - For rotary setups, inverse-rotate each span's start/end points and spindle axis `(0, 0, 1)` into stock-local coordinates via `RotaryStockSpec::rotate_point_wcs(p, -mid_rotary_deg)` so nearest-chord lookup operates cleanly in stock-local space.
  - Derive true kinematics-limited surface velocity directly from `MotionSpan`: combine linear displacement $\Delta s_{\text{lin}}$ and effective rotary arc displacement $r_{\text{eff}} |\Delta \theta_{\text{rad}}|$ divided by `span.dt_sec` (`* 60.0` for `mm/min`), naturally capturing `feed_opt` corner/arc slowdowns and 4-axis inverse-time speed variations.
  - Build a flat `chip-bvh::SegmentBvh` per `op_idx`; evaluate machined vertices (`vertex_op_idx[i] != UNCUT_OP_IDX`) in parallel with `rayon`, resolving nearest cutting chord within its `op_idx`, computing $D_{\text{eff}}$, $V_{c,\text{eff}}$, $f_z$, classification flags, and finish estimate.
- **Structured `SurfaceFinishReport`:**
  - `analyzed_vertex_count: usize`, `min_vc_m_min: f64`, `median_vc_m_min: f64`, `p95_vc_m_min: f64`, `max_vc_m_min: f64`
  - `min_surface_feed_mm_min: f64`, `median_surface_feed_mm_min: f64`, `max_surface_feed_mm_min: f64`
  - `rubbing_area_pct: f64`, `dwell_area_pct: f64`, `speed_spike_area_pct: f64`
  - `median_estimated_cusp_um: f64`, `p95_estimated_cusp_um: f64`, `estimated_finish_score: f64`
  - `material_recommended_vc_range_m_min: (f64, f64)`
  - `per_operation: Vec<OperationSurfaceFinishSummary>` (deterministic order by `op_idx`).

### 4. CLI, MCP, Docs, & Skill Parity (`chip-cli`, `chip-mcp`, `docs/`, `skills/`)
- Add `--surface-finish` flag to `chipcutter simulate` in `crates/chip-cli/src/commands/validate_sim_build.rs`, wiring `surface_finish_report` into `--json`, `--report`, and CLI stdout summaries.
- Extend `simulate` in `crates/chip-mcp/src/catalog/tools_schema.rs` and `crates/chip-mcp/src/executor/ops_pipeline.rs` with optional `surface_finish: bool` returning `surface_finish_report`.
- Regenerate `docs/cli-reference.{html,md}` via `generate_cli_docs` and update `skills/chipcutter-cli/` so `cli_docs_parity` and `cli_skill_parity` pass.

---

## BDD Scenarios Planned

- **Untags 3 of 4 `@ignore` scenarios in `behavior/simulation/surface_speed_and_finish_heatmap.feature`** (`InProcess`, `CLI`, `GUI`):
  1. `Ball-nose finishing pass flags low-speed center-tip rubbing zones with quantitative surface speed and finish metrics`
  2. `Simultaneous 4th-axis rotary machining evaluates combined linear and rotary surface velocity for spikes and dwell zones`
  3. `Enabling surface cutting-speed and finish analysis leaves remaining-stock metrology and collision diagnostics unchanged`
- **Remains `@ignore` for `p38-m2`:**
  - `Switching the 3D viewport between error, cutting-speed, and finish-estimate heatmaps updates the active display mode and legend cleanly`

---

## Verification Plan

1. **Physics & Post-Pass Unit/Integration Tests:**
   - `cargo test --locked -p chip-tools envelope feeds_speeds`
   - `cargo test --locked -p chip-stock visual mesher`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-sim surface_finish`
2. **CLI, MCP, Docs, & Skill Parity:**
   - `cargo test --locked -p chip-cli --test cli_docs_parity --test cli_skill_parity`
   - `cargo test --locked -p chip-cli --bin chipcutter cli_parser_fits_inside_small_windows_stack`
   - `cargo test --locked -p chip-mcp --test mcp_e2e`
3. **3-Driver BDD Verification for Untagged Scenarios:**
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
   - `CHIP_BDD_DRIVER=cli cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
   - `CHIP_BDD_DRIVER=gui WGPU_BACKEND=vulkan cargo test --locked -p chip-bdd surface_speed_and_finish_heatmap`
4. **Lint & Format Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
