# Milestone p47-m4 Implementation Plan — Pure-Rust 2D True-Shape Sheet Nesting Engine & Shared Holding Tabs

## Goal

Build ChipCutter's pure-Rust **2D true-shape sheet nesting engine** (`chip-project/src/nesting.rs`) and **shared holding tabs** for `Contour2D` (`chip-cam/src/strategies/shared_tabs.rs` + `contour2d.rs`) with complete CLI and MCP parity and zero new external Rust dependencies. The nesting engine must pack arbitrary 3D part silhouettes (extracted via `SurfaceMesh3D` + `project_surface_z_slab_xy`) and multi-quantity instances deterministically onto a target sheet while respecting tool-diameter spacing, border margin, grain-direction rotation rules, optional mirror flipping, optional stock synchronization, and structured overflow/utilization reporting. Shared holding tabs must bridge closely spaced adjacent contours cleanly so neither contour cuts through the shared bridge—verified directly against `chip-sim`'s heightmap stock oracle for intact bridges, zero `G0` rapid-into-stock collisions, and zero target B-Rep gouges.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-47-m4` / `../ChipCutter-wt-p47-m4` (Wave 2 — depends on `p47-m1` landing on phase branch; 100% disjoint from `p47-m5`)
- **Crates & Files Owned:**
  - `crates/chip-cam/src/`:
    - `nesting.rs` — add serializable `GrainDirectionRule` (`Locked0`, `GrainParallel0Or180`, `Orthogonal90`, `FreeAngleStep { step_deg: f64 }`), `SheetNestSpec`, `SheetNestQuantity`, `SheetNestPlacementRecord`, and `SheetNestReport` (`placed_count`, `requested_count`, `utilization_pct`, `sheet_width_mm`, `sheet_height_mm`, `used_bbox_mm`, `unplaced_overflow: Vec<SheetNestOverflow>`).
    - `params/milling_2d.rs` — extend `HoldingTabsConfig` with `#[serde(default)] pub shared_tabs: bool` and `#[serde(default = "default_shared_tab_max_gap")] pub shared_tab_max_gap_mm: Option<f64>` (defaults preserving lossless backward compatibility for existing `.chip.toml` files).
    - `selection/mod.rs` & `selection/brep.rs` — add `GeometrySelectionItem::PartOuterSilhouettes { #[serde(default, skip_serializing_if = "Vec::is_empty")] part_keys: Vec<PartKey> }` (empty = all included parts in Setup) extracting clean outer CCW `ArcPolyline2D` silhouettes per included part/instance for one-click nested sheet contouring.
    - `strategies/shared_tabs.rs` (new submodule) — implement opposing-segment cross-contour bridge pairing, shared-tab anchor generation, seam rotation away from shared tabs, and safety validation.
    - `strategies/contour2d.rs` — integrate `shared_tabs` generation, seam rotation away from shared tabs, and `TabMarker3D` emission (`is_shared_bridge = true`), plus `chip-sim` integration tests verifying intact shared bridges, zero `G0` rapid-into-stock, and zero gouge.
  - `crates/chip-cl/src/toolpath.rs`:
    - Extend `TabMarker3D` with `#[serde(default)] pub is_shared_bridge: bool`.
  - `crates/chip-project/src/`:
    - `nesting.rs` (new module re-exported from `lib.rs`) — implement `nest_setup_parts_on_sheet(project, setup_idx, cad_docs, &SheetNestSpec) -> Result<SheetNestReport, ProjectError>`: silhouette extraction via `SurfaceMesh3D` + `project_surface_z_slab_xy`, deterministic gravity-compacted true-shape Bottom-Left-Fill (BLF) placer using `chip-geom2d` polygon offsetting/intersection checks, optional `sync_stock`, placement writes, `ToolpathCache`/compose-cache invalidation, and `mark_ops_dirty_with_rest`.
  - `crates/chip-cli/src/commands/`:
    - `setup/args.rs` & `setup/nesting_patterns.rs` — add `SetupCommands::NestSheet(Box<SetupNestSheetArgs>)` (`setup nest-sheet --sheet-width --sheet-height --margin --part-spacing --tool-diameter --grain <locked|parallel|orthogonal|free> --angle-step --allow-mirror --qty <PART=N> --sync-stock --json`).
    - `op/` — add `--shared-tabs <BOOL>` and `--shared-tab-max-gap <MM>` flags to Contour2D operation configuration commands while preserving `size_of::<Cli>() <= 64` and `size_of::<Commands>() <= 32`.
  - `crates/chip-mcp/src/`:
    - `executor/nesting_patterns.rs` — implement `tool_setup_nest_sheet` (**never** add to `setups_workholding.rs`, which is at `2,451` LOC).
    - `catalog/tools_schema.rs`, `executor/mod.rs`, & `executor/ops_pipeline.rs` — register `setup_nest_sheet`, expose `shared_tabs` / `shared_tab_max_gap_mm` in `op_configure`, and expose `part_outer_silhouettes` selection support.
  - Documentation & Skill Parity:
    - Regenerate `docs/cli-reference.md`, `docs/cli-reference.html`, and `skills/chipcutter-cli/SKILL.md` so `cli_docs_parity` and `cli_skill_parity` pass cleanly.
- **New Dependencies:** None (`0` new external crates — pure Rust on top of existing `chip-geom2d`, `chip-cam`, `chip-cad`, and `chip-math`).
- **Invariants Preserved:**
  - Strict UI-agnostic core (`0` `egui`/`eframe`/`wgpu` deps); `f64` millimeters with `chip-math` epsilons; zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - Deterministic nesting output (identical input produces bit-identical poses and `SheetNestReport` across runs and platforms).
  - `chip-sim` oracle tests assert intact shared holding bridges, zero `G0` rapid-into-stock collisions, and zero target B-Rep gouges.
  - Every touched/new `.rs` file stays `<= 2,500` LOC (`contour2d.rs` is `1,553` LOC; `setups_workholding.rs` stays untouched).

---

## Proposed Design

### 1. Pure-Rust 2D True-Shape Sheet Nesting (`crates/chip-project/src/nesting.rs`)

1. **Input Validation & Silhouette Extraction:**
   - Validate finite positive `sheet_width_mm`, `sheet_height_mm`, finite `border_margin_mm >= 0.0`, finite `part_spacing_mm >= 0.0` (derived from `max(explicit_spacing, tool_diameter_mm + clearance_mm)` when tool diameter is specified), and valid `GrainDirectionRule` (`step_deg > 0.0 && step_deg <= 180.0` for `FreeAngleStep`).
   - For each requested source `PartKey` (and quantity `qty >= 1`), extract its 2D XY outer footprint by building a `SurfaceMesh3D` from the source part's `CadDocument` (respecting initial orientation/Z-grounding) and calling `chip_cam::surface3d::project_surface_z_slab_xy(...)` across the part's Z span to obtain an exact 2D outer polygon.
   - Compute each silhouette's exact 2D area (`A_i`) and pre-buffer by `half_spacing = part_spacing_mm * 0.5` using `chip-geom2d` (so non-overlap between buffered polygons guarantees `>= part_spacing_mm` clearance everywhere, including concave pockets and L-brackets!).
2. **Candidate Orientations (`GrainDirectionRule` + `allow_mirror`):**
   - `Locked0` → `[0.0]`
   - `GrainParallel0Or180` → `[0.0, 180.0]`
   - `Orthogonal90` → `[0.0, 90.0, 180.0, 270.0]`
   - `FreeAngleStep { step_deg }` → `0.0, step_deg, 2*step_deg, ... < 360.0`
   - When `allow_mirror` is `true`, also evaluate `mirror_x = true` variants for asymmetric parts.
3. **Deterministic Gravity-Compacted True-Shape BLF Placement:**
   - Sort parts deterministically by `(descending bounding-box/polygon area, descending max extent, canonical PartKey)` so large shapes place first and small parts backfill concavities/gaps.
   - Maintain usable sheet interior `[margin, sheet_w - margin] x [margin, sheet_h - margin]`.
   - For each instance and candidate orientation:
     - Generate candidate anchor positions from: (a) usable sheet origin, (b) placed-part vertex/AABB corner offsets, and (c) deterministic fine-step scan lines along `Y` then `X`.
     - Reject fast via 2D AABB overlap checks, then verify exact true-shape non-overlap via `chip-geom2d` polygon-polygon intersection/distance checks against already placed buffered silhouettes.
     - Run local gravity compaction (binary-search slide along `-X` and `-Y` until flush with margin or neighbor clearance) to pack concave/interlocking shapes tightly without overlap.
     - Score candidates by `(min_used_x_then_y, min_new_envelope_area, deterministic_angle_order)` and commit the winning `(tx, ty, rot_z_deg, mirror_x)`.
   - Any instance that cannot fit within the sheet boundaries is recorded cleanly in `report.unplaced_overflow` (never placed out of bounds and never silently dropped without reporting).
   - Compute `utilization_pct = 100.0 * sum(placed_part_areas) / (sheet_width_mm * sheet_height_mm)`.
   - Write resulting `SetupPartPlacement` entries (with deterministic `instance_id`s and `pattern_id = Some("sheet_nest")`), optionally update `Setup.stock` box dimensions to match `(sheet_width_mm, sheet_height_mm, max_part_z)` when `sync_stock = true`, invalidate CAD compose cache / `ToolpathCache`, and call `mark_ops_dirty_with_rest`.

### 2. Shared Holding Tabs in `Contour2D` (`crates/chip-cam/src/strategies/shared_tabs.rs` & `contour2d.rs`)

1. **Opposing-Segment Cross-Contour Bridge Pairing:**
   - When `HoldingTabsConfig.enabled && HoldingTabsConfig.shared_tabs` and `Contour2D` has `>= 2` outer contours:
     - Determine `max_gap = shared_tab_max_gap_mm.unwrap_or(tool_diameter_mm * 1.5 + 2.0)`.
     - Pair adjacent contours `(C_a, C_b)` whose offset toolpath segments face one another within `[0, max_gap]` along opposing outward normals (`dot(n_a, n_b) <= -0.85`) over a sufficient overlap span (`>= tab_width_mm`).
     - Place synchronized tab spans at the exact midpoint of each opposing bridge on **both** `C_a` and `C_b` (respecting `target_spacing` / `tabs_per_contour` caps), ensuring each side lifts cleanly to `tab_top_z` across the full bridge width plus `tool_radius` clearance so neither contour's cutter sweeps through the shared bridge web.
     - Emit `TabMarker3D` with `is_shared_bridge = true` centered on the shared bridge between `C_a` and `C_b` (and retain normal per-contour tabs on exterior unshared edges so every part stays securely retained!).
2. **Seam Rotation Away from Shared Tabs:**
   - Before generating lead-in/lead-out and plunge moves on each contour, rotate the closed-contour start seam strictly outside every tab span (both shared and individual) with a safety margin of `>= tool_radius + lead_radius` so plunges, ramps, and retracts never land on a holding bridge.
3. **`chip-sim` Stock Oracle Verification:**
   - Add a dedicated integration test nesting two adjacent plates (gap `= tool_diameter + 1.0 mm`), running `Contour2D` with `GeometrySelectionItem::PartOuterSilhouettes` and `shared_tabs = true`, simulating through `chip-sim`, and asserting:
     - Heightmap Z sampled directly at each shared bridge center remains `>= tab_top_z - tol` (proving neither contour severed the bridge),
     - Heightmap Z in cut channels away from tabs reaches `bottom_z` cleanly,
     - `0` `G0` rapid-into-stock collisions and `0` target B-Rep gouges.

### 3. CLI & MCP Parity

- **CLI:**
  - `chipcutter setup nest-sheet --project <FILE> --setup <ID> --sheet-width <MM> --sheet-height <MM> [--margin <MM>] [--part-spacing <MM>] [--tool-diameter <MM>] [--grain locked|parallel|orthogonal|free] [--angle-step <DEG>] [--allow-mirror] [--qty <PART=N> ...] [--sync-stock] [--json]`
  - Contour2D operation CLI flags: `--shared-tabs <BOOL>` and `--shared-tab-max-gap <MM>`.
- **MCP:**
  - `setup_nest_sheet` in `crates/chip-mcp/src/executor/nesting_patterns.rs` returning full `SheetNestReport` JSON.
  - `op_configure` extended with `shared_tabs` and `shared_tab_max_gap_mm` for `Contour2D` operations.

---

## BDD Scenarios Prepared

- Prepares the core nesting, shared-tab, CLI, and MCP surface for `behavior/setups/sheet_nesting_and_shared_tabs.feature` (`5` scenarios, untagged in `p47-m6`).

---

## Verification Plan

1. **Core, `chip-sim`, CLI, & MCP Tests:**
   - `cargo test --locked -p chip-cl -p chip-cam -p chip-project` (including true-shape concave interlocking nesting, grain-direction rule enforcement, overflow reporting, deterministic output repeatability, opposing-contour shared-tab bridge pairing, seam rotation, and `chip-sim` stock verification asserting intact bridges + zero `G0` crash + zero gouge).
   - `cargo test --locked -p chip-cli` (including Windows stack bounds, `cli_docs_parity`, and `cli_skill_parity`).
   - `cargo test --locked -p chip-mcp` (including `setup_nest_sheet` and `op_configure` shared-tab tests).
2. **Lint & Format:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked -p chip-cl -p chip-cam -p chip-project -p chip-cli -p chip-mcp --all-targets -- -D warnings`
3. **File Size Guardrail Check:**
   - Confirm `setups_workholding.rs`, `contour2d.rs`, `nesting.rs`, `shared_tabs.rs`, and all touched `.rs` files remain `<= 2,500` LOC.
