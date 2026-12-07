# Milestone 129 Implementation Plan — Per-Setup Arbitrary Model Orientation & Placement Core, Persistence, & CLI

## Goal

Decouple 3D model orientation and placement from the project-wide `ModelEntry.transform` so **each Setup independently orients and positions the part** (Future Phase item **4.1 Core**) without cloning or re-tessellating `CadDocument`, while keeping `ModelEntry.transform` fully intact for project-level scaling and 100% legacy `.chip.toml` compatibility:
1. Introduce a rigid per-Setup pose (`Setup.model_transform: SetupModelTransform`) persisted losslessly in `schema_version = 3` (omitted when identity).
2. Add arbitrary 3D orientation & placement math (arbitrary axis + angle rotation, direct Euler `Rx/Ry/Rz`, face alignment `Lay Flat on Face`, edge alignment `Align Edge to +X/+Y`, explicit XYZ translation, and quick placement helpers `Center XY`, `Drop Bottom to Z=0`, `Align Top to Z=0`).
3. Compose `Setup.model_transform` rigidly inside `Setup::resolve_with_sketches` (`ResolvedSetup.model_pose` + composed `frame`) so all 18 CAM strategies, `chip-sim`, `ToolpathCache`, associative `reload_step`, multi-setup `TriDexelStock` carryover, and 3D viewport rendering/picking work seamlessly with zero `CadDocument` copies.
4. Expose full scriptable CLI parity via `chipcutter setup set-model-pose` and `chipcutter transform-model --setup <id>`.

---

## Scope & Ownership

- **Crates & Files:**
  - `chip-math` / `chip-cad`: `crates/chip-cad/src/transform.rs` (shared rigid-pose Euler/axis-angle/face/edge alignment helpers, re-exported for `chip-cam` or mirrored cleanly in `chip-cam` without cyclic deps)
  - `chip-cam`: `crates/chip-cam/src/setup.rs`, `crates/chip-cam/src/stock.rs`, `crates/chip-cam/src/wcs.rs`, `crates/chip-cam/src/lib.rs`
  - `chip-project`: `crates/chip-project/src/cache.rs`, `crates/chip-project/src/pipeline.rs`, `crates/chip-project/src/mutations.rs`, `crates/chip-project/src/document.rs`
  - `chip-gui`: `crates/chip-gui/src/viewport/highlight.rs`, `crates/chip-gui/src/app/viewport_controller/viewport_sync.rs`, `crates/chip-gui/src/app/viewport_controller/picking.rs`, `crates/chip-gui/src/app/viewport_controller/measure_controller.rs`, `crates/chip-gui/src/viewport/pipeline.rs`, `crates/chip-gui/src/app/headless_api/setup_sketch.rs`
  - `chip-cli`: `crates/chip-cli/src/commands/setup.rs`, `crates/chip-cli/src/commands/transform_model.rs`, `crates/chip-cli/src/cli.rs`
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` in library crates.
  - **`schema_version = 3` Backward Compatibility:** `Setup.model_transform` uses `#[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")]`; existing `.chip.toml` files without `model_transform` deserialize as `SetupModelTransform::IDENTITY` and produce byte-for-byte identical toolpaths and golden G-code.
  - **Zero-Copy `CadDocument` Invariant:** Switching active setups or editing `Setup.model_transform` never clones or re-tessellates `CadDocument` or rebuilds `CadPicker` / `MeshBvh` — all per-setup rigid motion composes mathematically in `RigidFrame3` / `DMat4`.
  - **`ModelEntry.transform` Preserved:** Project-level `ModelEntry.transform` remains the home for scaling (`scale: [f64; 3]`), import-time unit/axis corrections, and legacy projects.
  - **Windows `768 KiB` CLI Stack Guard:** Any new `SetupCommands` variant wraps its `*Args` in `Box<...>`.

---

## Proposed Changes

### 1. Per-Setup Rigid Pose Type (`SetupModelTransform`) & Arbitrary Orientation Math (`chip-cam`)
- Define `SetupModelTransform` (rigid `SE(3)` pose, no scale):
  ```rust
  #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
  pub struct SetupModelTransform {
      #[serde(default, skip_serializing_if = "is_zero_vec3")]
      pub rotate_deg: [f64; 3],
      #[serde(default, skip_serializing_if = "is_zero_vec3")]
      pub translate_mm: [f64; 3],
  }
  ```
  - Canonical rigid mapping from CAD-document space (`p_cad`) to Setup-posed world space (`p_posed`):
    `p_posed = R_model * p_cad + t_model`, where `R_model = Rz(rz) * Ry(ry) * Rx(rx)` (matching `ModelTransform::rotation_matrix()` convention).
  - Add `SetupModelTransform::IDENTITY`, `is_identity(&self) -> bool`, `validate(&self) -> Result<(), CamError>` (rejecting `NaN`/`Inf`), `rotation_matrix(&self) -> DMat3`, `to_rigid_frame(&self) -> RigidFrame3`, `to_dmat4(&self) -> DMat4`, and `inverse_dmat4(&self) -> DMat4`.
- **Arbitrary Orientation & Placement Helpers** (exact `f64`, zero gimbal-lock corruption on incremental edits by composing in `DMat3` / `DQuat` and decomposing cleanly back to canonical ZYX Euler `rotate_deg`):
  - `rotated_axis_angle_deg(&self, axis: DVec3, angle_deg: f64, pivot_world: DVec3) -> Result<Self, CamError>` — rotates around **any** finite non-zero 3D axis vector by an arbitrary angle `angle_deg` around `pivot_world` (rejecting zero-length/non-finite axes with `CamError::InvalidParameter`).
  - `with_euler_deg(rotate_deg: [f64; 3], translate_mm: [f64; 3]) -> Self` — direct Euler `Rx/Ry/Rz` and XYZ translation setter.
  - `lay_flat_on_normal(&self, face_normal_posed: DVec3, pivot_world: DVec3) -> Self` — shortest-arc rotation mapping any clicked planar STEP face or triangle-mesh facet normal to `-Z` (resting flat on the table/spoilboard).
  - `align_edge_to_axis(&self, edge_dir_posed: DVec3, target_axis_xy: DVec3, pivot_world: DVec3) -> Result<Self, CamError>` — rotates around the world/setup `Z` axis (or shortest-arc in-plane rotation) to align a picked straight edge or chord direction with `+X` or `+Y` without disturbing the flat Z normal.
  - `translated_by(&self, delta_mm: DVec3) -> Self` — incremental XYZ translation.
  - Quick placement helpers evaluated against the posed model's tight `Aabb3`:
    - `centered_xy_for_aabb(&self, posed_aabb: Aabb3) -> Self` (`Center XY`)
    - `dropped_bottom_to_z0_for_aabb(&self, posed_aabb: Aabb3) -> Self` (`Drop Bottom to Z=0`)
    - `aligned_top_to_z0_for_aabb(&self, posed_aabb: Aabb3) -> Self` (`Align Top to Z=0`)
- Add `#[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")] pub model_transform: SetupModelTransform` to `Setup` in `crates/chip-cam/src/setup.rs`.

### 2. Zero-Copy Setup Resolution, Strategy Integration, & Multi-Setup Carryover (`chip-cam`, `chip-project`)
- **Mathematical Composition inside `Setup::resolve_with_sketches` (`crates/chip-cam/src/setup.rs`):**
  - Let `M = self.model_transform.to_rigid_frame()` map a point `p_cad` in the shared `CadDocument` to its posed world coordinates `p_posed = M.local_to_world_point(p_cad)`.
  - Let `W_rot` be the WCS rotation frame from `self.wcs.orientation.resolve_rotation(doc)` evaluated in posed coordinates:
    - When `WcsOrientationMode::ModelOrientation`, `W_rot` is computed in posed world axes (`flip_z`, `flip_x`, `clock_90`, `extra_z_rot_deg`), so the combined CAD-to-rotated-WCS transform maps `p_cad -> W_rot.world_to_local_point(M.local_to_world_point(p_cad))`.
    - When `WcsOrientationMode::SelectZAndX` or `SelectXYPlane`, B-Rep face normals/axes from `doc` are transformed by `M.local_to_world_dir(...)` before constructing `W_rot` (or equivalently resolved in CAD space and left-multiplied by `M`), ensuring face/edge WCS picks remain consistent with the setup's posed part.
  - Compute `model_rot_aabb` by passing the composed CAD-to-rotated-WCS frame to `compute_tight_oriented_model_aabb(doc, &self.target_bodies, &cad_to_rot_frame)` — zero vertex copies!
  - Compute `SelectedCadFeature` origin points by transforming `feature.resolve_world_point(doc, ...)` through `M` before projecting into `W_rot`.
  - Final `ResolvedSetup`:
    - Add `pub model_pose: RigidFrame3` (`RigidFrame3::IDENTITY` when `model_transform.is_identity()`).
    - Store `ResolvedSetup.frame` as the **exact composed CAD-document-to-Setup-WCS `RigidFrame3`** (`frame.world_to_local_point(p_cad) == wcs_point`, `frame.local_to_world_point(wcs_point) == p_cad`).
    - Because every CAM strategy (`chip-cam/src/strategies/*`), `surface3d` (`MeshBvh` drop/push-cutter), `chip-sim` target adapter (`cad_adapter.rs`), `chip-cam` feature extraction, and multi-setup `TriDexelStock::transform_to_frame(src_resolved.frame, dst_resolved.frame, ...)` already maps between `CadDocument` coordinates and Setup WCS exclusively through `ResolvedSetup.frame`:
      - All **18 CAM strategies** automatically machine the setup's independently posed part with exact `f64` B-Rep/mesh precision.
      - **Op 1 (`Setup 1`, e.g., `0°`) → Op 2 (`Setup 2`, e.g., `180° X` flip via `Setup.model_transform`)** multi-setup Tri-Dexel carryover automatically aligns Op 1's machined stock onto Op 2's flipped part via `T_{2 -> 1} = src_frame^-1 * dst_frame` with zero drift!
      - **Associative STEP reload (`reload_step`)** operates on unmutated `CadDocument` signatures and preserves every Setup's `model_transform` untouched.
- **Toolpath Cache & Dirty Invalidation (`crates/chip-project/src/cache.rs`, `mutations.rs`):**
  - Include `setup.model_transform` (quantized canonical `f64` bits) inside `compute_operation_input_hash` and `compute_setup_carryover_digest` so changing a setup's model orientation/placement invalidates only that setup and its downstream carryover dependents — leaving unrelated setups' cached toolpaths clean!
  - Add pure mutation helpers in `crates/chip-project/src/mutations.rs` (e.g., `set_setup_model_transform`, `apply_setup_model_pose_preset`) that mark only the edited setup's operations and downstream `carryover_from_setup_id` setups `Dirty`.

### 3. Viewport Rendering & Ray-Picking Alignment (`chip-gui`)
- Extend `HighlightState` (`crates/chip-gui/src/viewport/highlight.rs`) with `pub setup_model_pose: DMat4` (default `DMat4::IDENTITY`), populated from `resolved_setup.model_pose.to_dmat4_local_to_world()` in `viewport_sync.rs` whenever the active Setup changes or resolves.
- Update `HighlightState::cad_world_transform()` to compose the active setup's rigid model pose with any active 4th-axis rotary playback transform:
  - `T_cad_to_world = T_rotary_world * self.setup_model_pose` (so switching active setup between Op 1 and Op 2 immediately re-orients the shaded CAD solid, B-Rep edges, and `PlanarFace` sketches in the 3D viewport without re-uploading GPU vertex buffers!).
- Update `HighlightState::world_ray_to_cad_model_space(&self, ray: &Ray3)` to apply the exact inverse `T_cad_to_world^-1` so 3D face/edge picking, `Measure` mode (`M`), `Reach / Min-R`, and `Lay Flat` / `Align Edge` picking stay pixel-exact on every setup pose.
- Update `HighlightState::wcs_frame` in `viewport_sync.rs` to the posed-world-to-WCS frame (`wcs_world_frame = model_pose * resolved.frame`, i.e., `wcs_frame` in posed world coordinates) so the WCS triad, stock wireframe, fixtures, toolpaths, and simulated stock render coherently alongside the posed CAD model.
- Add `set_setup_model_transform_headless` in `crates/chip-gui/src/app/headless_api/setup_sketch.rs` for `GuiDriver`.

### 4. Headless CLI Parity (`chip-cli`)
- Add boxed `SetupCommands::SetModelPose(Box<SetupSetModelPoseArgs>)` (`chipcutter setup set-model-pose <project>`) supporting:
  - `--setup <sel>` (index, ID, or name; defaults to Setup 0)
  - `--rot-x <deg>`, `--rot-y <deg>`, `--rot-z <deg>` (direct Euler rotation)
  - `--rot-axis <x,y,z>` + `--rot-angle <deg>` (arbitrary 3D axis-angle rotation around posed model center)
  - `--move-x <mm>`, `--move-y <mm>`, `--move-z <mm>` (explicit XYZ translation)
  - `--y-up-to-z-up`, `--center-xy`, `--drop-z0`, `--align-top-z0`, `--reset`
  - `-o / --output <path>` and `--json`
- Extend `chipcutter transform-model <project>` with an optional `--setup <sel>` flag:
  - When `--setup` is omitted, preserves 100% existing project-level `ModelEntry.transform` behavior (including `--scale` / `--fit-size-*`).
  - When `--setup <sel>` is provided, updates that Setup's rigid `Setup.model_transform` (returning a clear CLI validation error if non-rigid `--scale` / `--fit-size-*` flags are combined with `--setup`).
- Include `model_transform` in `chipcutter setup inspect --json` output.

---

## BDD Scenarios Planned

- Core driver actions (`set_setup_model_pose`) are prepared in M129; the full 3-driver Gherkin scenario verifying independent Op 1 vs Op 2 per-setup model orientation/placement, multi-setup Tri-Dexel carryover, and Undo is authored and gated in **Milestone 131** (`behavior/setups/per_setup_orientation_and_stock_placement.feature`, leaving all existing `.feature` files untouched).

---

## Verification Plan

1. **Math & Kernel Invariants (`chip-cam`):**
   - Arbitrary axis-angle composition around diagonal axes (e.g., `(1, 1, 1)` by `37.5°`), `lay_flat_on_normal`, and `align_edge_to_axis` preserve orthonormality (`det(R) = +1`, `||R^T R - I|| < 1e-12`) and round-trip cleanly through Euler serialization.
   - Reject non-finite / zero-axis inputs with `CamError::InvalidParameter`.
   - Confirm `SetupModelTransform::IDENTITY` yields bit-identical `ResolvedSetup` and skips serialization in `.chip.toml`.
2. **Multi-Setup Independence & Carryover (`chip-project`, `chip-sim`):**
   - Create a 2-setup project sharing one `CadDocument`: Setup 1 (`0°`) machines a top pocket; Setup 2 (`180° X` via `Setup.model_transform` + `carryover_from_setup_id = Some("setup_1")`) machines the bottom face.
   - Assert Setup 1 and Setup 2 resolve independent `model_aabb_wcs` and `frame` without mutating `CadDocument`, editing Setup 2 leaves Setup 1's `ToolpathCache` entries valid, and `TriDexel` carryover simulation passes all 6 safety rules with zero gouges and zero rapid crashes.
   - Verify `reload_step` preserves independent `Setup.model_transform` values on both setups.
3. **Viewport Picking & CLI Stack Gate (`chip-gui`, `chip-cli`):**
   - Unit test in `chip-gui` verifying `cad_world_transform()` and `world_ray_to_cad_model_space()` round-trip across combined `setup_model_pose` + 4th-axis rotary playback.
   - Run `cargo test --locked -p chip-cli --bin chipcutter` (verifying `setup set-model-pose`, `transform-model --setup`, and `cli_parser_fits_inside_small_windows_stack`), plus existing golden G-code tests.
   - `cargo fmt --all -- --check && cargo clippy --locked --workspace --all-targets -- -D warnings`.
