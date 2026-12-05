# Milestone 130 Implementation Plan — Arbitrary Stock Orientation & Placement Core, Simulation, & CLI

## Goal

Extend Setup stock definitions with **arbitrary 3D orientation (axis/angle & direct Euler `Rx/Ry/Rz`) and explicit XYZ placement** (Future Phase item **4.2 Core**), propagated end-to-end through exact stock resolution, 2D/3D CAM boundaries, volumetric & heightfield simulation initialization, 3D viewport gizmos, and the `chipcutter` CLI — while preserving the exact zero-overhead axis-aligned fast path and 100% golden parity whenever stock orientation is identity:
1. Add backward-compatible `Setup.stock_transform: StockTransform` (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`, omitted when identity, staying `schema_version = 3`).
2. Extend `ResolvedStockGeometry` (`chip-cam`) and `StockShapeSpec` (`chip-stock`) to preserve exact rigid stock orientation/frame alongside tight Setup-WCS `aabb_wcs`.
3. Implement exact analytic ray-OBB and ray-oriented-cylinder initialization in `TriDexelStock::from_stock_spec`, `HeightfieldStock::from_stock_spec`, and `CylindricalStock::from_stock_spec`, and automatically promote `Setup::requires_volumetric_sim()` to `TriDexel` whenever stock has non-zero X/Y tilt.
4. Project oriented stock 2D footprints accurately for 2D/3D CAM strategies (`Facing`, `Adaptive2D`, `Pocket2D`, `surface3d`, `BoundaryPreviewOverlay`), render oriented stock wireframes/shells in `emit_stock_visuals` (with scene-signature cache hashing), and add CLI flags on `chipcutter setup set-stock`.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-cam`: `crates/chip-cam/src/stock.rs`, `crates/chip-cam/src/setup.rs`, `crates/chip-cam/src/strategies/facing.rs`, `crates/chip-cam/src/strategies/adaptive2d.rs`, `crates/chip-cam/src/strategies/pocket2d.rs`, `crates/chip-cam/src/surface3d/levels.rs`, `crates/chip-cam/src/boundary_preview.rs`, `crates/chip-cam/src/rotary/mod.rs`, `crates/chip-cam/src/rotary/indexed.rs`
  - `chip-stock`: `crates/chip-stock/src/types.rs`, `crates/chip-stock/src/tridexel/grid.rs`, `crates/chip-stock/src/heightfield/grid.rs`, `crates/chip-stock/src/cylindrical/grid.rs`
  - `chip-sim`: `crates/chip-sim/src/cad_adapter.rs`, `crates/chip-sim/tests/sim_integration.rs`
  - `chip-project`: `crates/chip-project/src/cache.rs`, `crates/chip-project/src/pipeline.rs`, `crates/chip-project/src/document.rs`
  - `chip-gui`: `crates/chip-gui/src/viewport/gizmos/stock_wcs.rs`, `crates/chip-gui/src/viewport/pipeline.rs`, `crates/chip-gui/src/app/headless_api/setup_sketch.rs`
  - `chip-cli`: `crates/chip-cli/src/commands/setup.rs`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - **`schema_version = 3` Backward Compatibility:** `Setup.stock_transform` uses `#[serde(default, skip_serializing_if = "StockTransform::is_identity")]`; legacy `.chip.toml` files without `stock_transform` deserialize as identity and take the exact existing axis-aligned fast path with zero floating-point drift on all golden tests.
  - Pure-`f64` analytic ray/OBB and ray/cylinder intersections (no triangle-mesh approximation error for raw stock initialization).
  - Windows `768 KiB` CLI parser stack guard maintained (`Box<SetupSetStockArgs>`).

---

## Proposed Changes

### 1. Per-Setup `StockTransform` Schema & Helpers (`crates/chip-cam/src/stock.rs`, `setup.rs`)
- Define `StockTransform`:
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
  pub struct StockTransform {
      #[serde(default, skip_serializing_if = "is_zero_vec3")]
      pub rotate_deg: [f64; 3],
      #[serde(default, skip_serializing_if = "is_zero_vec3")]
      pub translate_mm: [f64; 3],
  }
  ```
  - Applied in Setup-WCS space about the nominal stock center `c_0`:
    `p_wcs' = R_stock * (p_wcs - c_0) + c_0 + t_stock`, where `R_stock = Rz(rz) * Ry(ry) * Rx(rx)`.
  - Provide `IDENTITY`, `is_identity(&self)`, `has_rotation(&self)`, `has_xy_tilt(&self)` (returns `true` when `|R_stock * Z_wcs · Z_wcs| < 1.0 - 1e-6`, i.e., tilted out of the XY plane), `validate(&self) -> Result<(), CamError>`, `rotation_matrix(&self) -> DMat3`, and `rotated_axis_angle_deg(&self, axis: DVec3, angle_deg: f64) -> Result<Self, CamError>`.
- Add `#[serde(default, skip_serializing_if = "StockTransform::is_identity")] pub stock_transform: StockTransform` to `Setup`.
- Update `Setup::requires_volumetric_sim(&self, tools)` in `crates/chip-cam/src/setup.rs` to return `true` when `self.stock_transform.has_xy_tilt()` (because tilted box/cylindrical blanks have sloped undersides and overhangs that a 2.5D Z-heightmap cannot faithfully model, whereas a pure Z-yaw rotation `Rz` can still work cleanly in both `Heightfield` and `TriDexel`).
- Include `setup.stock_transform` in `chip-project/src/cache.rs` (`compute_operation_input_hash` and `compute_setup_carryover_digest`).

### 2. Oriented `ResolvedStockGeometry` & `StockShapeSpec` (`chip-cam`, `chip-stock`, `chip-sim`)
- Extend `ResolvedStockGeometry` (`crates/chip-cam/src/stock.rs`) to carry exact orientation while retaining tight `aabb_wcs`:
  - `Box { aabb_wcs: Aabb3, local_half_extents_mm: DVec3, frame_wcs: RigidFrame3 }` (or helper accessors `box_frame_wcs()`, `box_half_extents()`, `is_axis_aligned()`, `corners_wcs() -> [DVec3; 8]`):
    - When `stock_transform` is identity, `frame_wcs` has identity rotation and `origin = aabb_wcs.center()`, `local_half_extents_mm = 0.5 * aabb_wcs.size()`, and `aabb_wcs` is exact.
    - When rotated/translated, `frame_wcs` stores the exact OBB center and orthonormal `(x_axis, y_axis, z_axis)` basis in Setup WCS, and `aabb_wcs` is the exact tight AABB of all 8 transformed OBB corners.
  - `Cylinder { axis: StockAxis, center_wcs: DVec3, axis_dir_wcs: DVec3, radius_mm: f64, min_axial_mm: f64, max_axial_mm: f64, aabb_wcs: Aabb3 }` (with exact `frame_wcs` or unit `axis_dir_wcs` + half-length):
    - Tight cylinder AABB computed analytically from center `c`, unit axis `u`, half-length `h`, and radius `r`:
      `extent_i = h * |u_i| + r * sqrt(max(0, 1 - u_i^2))`.
  - Add `ResolvedStockGeometry::apply_stock_transform(self, xf: StockTransform) -> Self` invoked during `Setup::resolve_with_sketches` right after `compute_oriented_bounds` (before `WcsOriginMode::StockBoxPoint` evaluation so WCS anchors and `stock_x`/`stock_y`/`stock_z` variables see the exact transformed stock bounds!).
  - Add `ResolvedStockGeometry::footprint_2d_wcs(&self) -> RegionSet2D`:
    - Axis-aligned `Box` fast path: exact rectangle `rect_region_2d(aabb_wcs.min.x..max.x, aabb_wcs.min.y..max.y)`.
    - Oriented `Box`: exact 2D convex hull of the 8 OBB corners projected onto Setup XY (`region_from_convex_hull_2d`).
    - Z-aligned `Cylinder` fast path: exact circular `ArcPolyline2D` disk.
    - Tilted/horizontal `Cylinder`: exact 2D convex hull of the projected top and bottom endcap circle samples (`64` points per cap) onto Setup XY.
- Mirror the oriented representation cleanly in `StockShapeSpec` (`crates/chip-stock/src/types.rs`) and `crates/chip-sim/src/cad_adapter.rs` (`resolved_stock_to_spec`) with zero `chip-cam` dependency inside `chip-stock`.

### 3. Analytic Oriented-Stock Simulation Initialization (`crates/chip-stock/src/`)
- **`TriDexelStock::from_stock_spec` (`crates/chip-stock/src/tridexel/grid.rs`):**
  - Keep existing axis-aligned `Box` and cardinal `Cylinder` code paths untouched when `spec.is_axis_aligned()` for bit-exact golden parity.
  - For **oriented Box (OBB):** transform each dexel ray `(origin_wcs, axis_dir_wcs)` into the OBB's local frame (`frame_wcs.world_to_local_point`, `world_to_local_dir`) and perform exact Kay-Kajiya slab intersection against `[-hx, hx] × [-hy, hy] × [-hz, hz]` to obtain `[t_min, t_max]`; clamp to grid bounds and populate the single solid span on each of the 3 orthogonal dexel planes (`X`, `Y`, `Z`).
  - For **oriented Cylinder:** transform each dexel ray into cylinder local space (axis along local `Z`, span `[-h, h]`, radius `R`), intersect the infinite cylinder `x(t)^2 + y(t)^2 <= R^2` (exact quadratic) intersected with the axial slab `-h <= z(t) <= h` to produce the exact `[t_min, t_max]` interval on all 3 planes.
- **`HeightfieldStock::from_stock_spec` (`crates/chip-stock/src/heightfield/grid.rs`):**
  - For axis-aligned box/cylinder: preserve existing exact fast path.
  - For Z-yawed (or generally oriented) Box/Cylinder: evaluate exact vertical `-Z` ray intersection at each `(x, y)` cell center against the OBB / oriented cylinder; cells outside the footprint initialize to `z_min` (empty) and cells inside initialize to `[z_enter, z_exit]` upper surface `z_exit` (so Z-yawed rectangular blanks and off-center translated blanks render and simulate accurately even in 2.5D Heightmap mode!).
- **`CylindricalStock::from_stock_spec` (`crates/chip-stock/src/cylindrical/grid.rs`):**
  - For oriented `Box` or `Cylinder` stock on a rotary setup: evaluate exact radial ray intersection from the rotary centerline outward along `(u, θ)` against the OBB / oriented cylinder so rotated/offset rotary blanks initialize exact per-`(u, θ)` outer radii.
- Verify GPU compute path (`WgpuComputeBackend` uploads initialized dexel/heightfield buffers identically — zero shader changes needed because initialization happens cleanly on the host grid buffers before upload).

### 4. 2D/3D CAM Stock Footprints & Viewport Visualization (`chip-cam`, `chip-gui`)
- **CAM Stock Boundary Consumers (`chip-cam`):**
  - Update `facing.rs`, `adaptive2d.rs`, `pocket2d.rs`, `surface3d/levels.rs`, and `boundary_preview.rs` to obtain the stock's 2D XY region via `ResolvedStockGeometry::footprint_2d_wcs()` (taking the exact rectangle/circle fast path when axis-aligned and the exact projected convex hull when rotated/tilted).
  - Update `rotary/mod.rs` and `rotary/indexed.rs` (`compute_stock_outer_radius` and virtual indexed stock rotation) to transform the oriented stock frame cleanly around the rotary axis.
- **Viewport Stock Gizmo & Scene Signature (`chip-gui`):**
  - Update `emit_stock_visuals` in `crates/chip-gui/src/viewport/gizmos/stock_wcs.rs`:
    - Render `ResolvedStockGeometry::Box` using its exact 8 transformed OBB corners (`stock.corners_wcs()`) instead of `aabb_wcs`, so rotating or translating stock visibly rotates/moves the translucent stock shell and wireframe edges in real time.
    - Render `ResolvedStockGeometry::Cylinder` using its exact orthonormal cylinder basis `(u_axis, e1, e2)` centered at `center_wcs`, so tilted or translated cylindrical blanks render accurately.
  - Update the stock hash in `crates/chip-gui/src/viewport/pipeline.rs` (`hash_scene_signature` around line 1060) to hash the stock orientation frame / `axis_dir_wcs` and `local_half_extents_mm` alongside `aabb_wcs` so rotating a square or symmetric stock block immediately invalidates and rebuilds the viewport overlay buffers.
- **Headless API (`crates/chip-gui/src/app/headless_api/setup_sketch.rs`):**
  - Add `set_setup_stock_transform_headless(setup_idx, stock_transform)` for `GuiDriver` parity.

### 5. Headless CLI Parity (`crates/chip-cli/src/commands/setup.rs`)
- Extend `SetupSetStockArgs` (already boxed inside `SetupCommands::SetStock(Box<SetupSetStockArgs>)`) with:
  - `--rot-x <deg>`, `--rot-y <deg>`, `--rot-z <deg>` (allow hyphen values)
  - `--rot-axis <x,y,z>` + `--rot-angle <deg>` (arbitrary 3D axis-angle rotation)
  - `--move-x <mm>`, `--move-y <mm>`, `--move-z <mm>` (allow hyphen values)
  - `--reset-transform` (reset `Setup.stock_transform` to identity before applying any other flags)
- Emit `stock_transform` and oriented stock frame summary in `chipcutter setup inspect --json`.

---

## BDD Scenarios Planned

- Core driver actions (`set_setup_stock_transform`) are prepared in M130; the full 3-driver Gherkin scenario verifying arbitrary rotated & translated stock orientation/placement with Tri-Dexel simulation and 2D/3D toolpath clearance is authored and gated in **Milestone 131** (`behavior/setups/per_setup_orientation_and_stock_placement.feature`, leaving all existing `.feature` files untouched).

---

## Verification Plan

1. **Analytic Stock Math & Simulation Oracle Tests (`chip-cam`, `chip-stock`, `chip-sim`):**
   - Verify OBB and tilted-cylinder analytic volume in `TriDexelStock::from_stock_spec` matches exact analytical box (`L * W * H`) and cylinder (`π * R^2 * L`) volumes within `< 1.5%` across arbitrary rotations (`30° Z`, `25° X + 15° Y`, diagonal axis-angle).
   - Verify `HeightfieldStock::from_stock_spec` on a `45°`-yawed rectangular stock produces exact rotated diamond footprint and zero stray material outside corners.
   - Verify `Setup::requires_volumetric_sim()` returns `true` for X/Y-tilted stock and `false` for identity or pure-Z-yawed stock without undercut ops.
   - Run Facing and 3D Adaptive toolpaths over a `30°`-rotated and translated stock blank through `chip-sim` (`TriDexel`, CPU + GPU if available) asserting **zero rapid-into-stock crashes** and **zero target gouges**.
2. **Viewport & CLI Verification (`chip-gui`, `chip-cli`):**
   - Unit test in `chip-gui` verifying `emit_stock_visuals` emits rotated 8-corner wireframe vertices matching `stock.corners_wcs()` and scene signature changes on pure rotation of a cube stock.
   - Verify `chipcutter setup set-stock --rot-z 30 --move-x 5 --move-y -3` and `--rot-axis 1,1,0 --rot-angle 15` round-trip in `.chip.toml` and pass `cli_parser_fits_inside_small_windows_stack`.
3. **Full Workspace Parity Gate:**
   - Confirm all existing Phase 1–33 golden G-code snapshots remain 100% byte-for-byte identical.
   - `cargo fmt --all -- --check && cargo clippy --locked --workspace --all-targets -- -D warnings && WGPU_BACKEND=vulkan cargo test --locked --workspace --exclude chip-bdd`.
