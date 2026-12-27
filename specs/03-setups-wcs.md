# 03 — Setups, Stock, Workholding, 4th-Axis Rotary, & WCS

## Multi-Setup & Pure-2D Job Model
A ChipCutter project contains:
- Zero or more imported 3D models (`models: Vec<ModelEntry>`), supporting both **STEP** (`.step`, `.stp`) and **triangle meshes** (`.stl`, `.obj`, `.3mf`), each carrying a semantic `role: ModelRole::{Part, Fixture}`, optional mesh `unit_override: Option<MeshUnitKind>`, and non-destructive `transform: ModelTransform` (applied in exact `f64` mm after load),
- Zero or more 2D **Sketch Layers** (`sketches`: DXF/SVG imports, parametric 2D shapes, or text), and
- An ordered list of **Setups** (e.g., `Setup 1 — Top Op`, `Setup 2 — Flip Bottom Op`, or `Sheet Panel Routing`).

Each `Setup` also stores:
- **`target_bodies: Vec<BodyId>`**: Optional subset of target part bodies included in this Setup's stock bounds and 3D machining mesh (empty = all `ModelRole::Part` bodies in the document).
- **`post_profile: String`**: Post-processor profile ID for this Setup (default `"grbl"`, e.g., `"grblhal_atc"`, `"carvera"`, `"carvera_4axis"`, `"linuxcnc"`, `"linuxcnc_4axis"`, `"grblhal_4axis"`, `"grbl_rotary_wrap"`, or a user clone).
- **Pure-2D Projects (`models = []`):** Router, engraver, front-panel, and signmaking projects require **no 3D model**—a Setup defines physical sheet/plate stock (`Fixed Size` or `Relative to Sketch Bounds`) and machines directly from 2D `SketchLayer` geometry.
- Operations belong strictly to one Setup and inherit its WCS transform, stock geometry, optional rotary axis, fixtures, and Z clearance planes.
- Setups can be post-processed individually (separate `.nc` files per clamping op, the default recommended workflow) or combined when using distinct work offsets (`G54`, `G55`, …) in a single multi-vise setup.

---

## Work Coordinate System (WCS) Definition

### 1. Orientation (Machine Axes relative to CAD Body / 2D Sheet)
Each Setup computes a rigid orthonormal frame `T_world_to_wcs` (`RigidFrame3` / `SE(3)`, right-handed `X × Y = Z`) via `WcsOrientationMode`:
- **`ModelOrientation`** *(Default for Pure-2D Jobs and mesh parts)*: Starts from world/sheet axes (`+Z` up, `+X` right), supporting `flip_z`, `flip_x`, `clock_90` (`0..3` × `90°`), and arbitrary **`extra_z_rot_deg`**.
- **`SelectZAndX`** *(Default interactive 3D STEP workflow)*:
  - Pick any planar face (sets `Z` along face normal), cylinder/cone/torus face (sets `Z` along axis), or linear/circular edge (`z_ref: WcsAxisRef`), with `flip_z`.
  - Optionally pick a perpendicular reference (`x_ref: Option<WcsAxisRef>`) to clock `X`, with `flip_x`, `clock_90`, and arbitrary **`extra_z_rot_deg`** (`Y` is derived via `Z × X`).
- **`SelectXYPlane`**: Pick a planar B-Rep face (`face_ref`) directly as the machining horizon with `flip_z`, optional straight-edge X reference (`x_edge_ref`), `clock_90`, and arbitrary **`extra_z_rot_deg`**.

### 2. WCS Origin (`X0 Y0 Z0` Zero Point)
Once oriented, the WCS origin point (`WcsOriginMode`) can be anchored to:
- **`StockBoxPoint` (27-point `BoxAnchor27` grid):** Any corner, edge midpoint, face center, or volumetric center of the computed stock bounding box (e.g., *Top Center*, *Top Front-Left*, *Bottom Front-Left* / spoilboard `Z0`).
- **`ModelBoxPoint` (27-point `BoxAnchor27` grid):** Same 27-point selector over the tight axis-aligned bounding box of the target CAD/mesh body (or active 2D Sketch virtual sheet when `models = []`) in WCS space.
- **`SelectedCadFeature` (3D B-Rep only):** Anchors WCS origin to a 3D B-Rep `WcsFeaturePointRef`:
  - `EdgeStart(SelectionBinding)` / `EdgeMidpoint(SelectionBinding)` / `EdgeEnd(SelectionBinding)`
  - `CircleCenter(SelectionBinding)`
  - `HoleAxisCenter { hole_face, top_rim }`
  - Attempting to use `SelectedCadFeature` (or B-Rep orientation modes) on a Pure-2D project with no 3D B-Rep bodies returns `CamError::Pure2dRequiresBoxWcs`.
- **`FixtureDatumPin { fixture_id, pin_id, z_datum }` *(Phase 29 — M107)*:** Anchors Setup WCS `X0 Y0` directly to a named grid-snapped dowel pin on an enabled `FixtureKind::FixturePlate` and sets `Z0` to `PinWcsZDatum::{StockTop, PlateTop, PinTop, StockBottom}`—resolved non-circularly before WCS translation inside `Setup::resolve_with_sketches` so the reference pin sits at `(0, 0)` in Setup WCS while part/stock/toolpath coordinates shift cleanly. Whenever `FixtureDatumPin` is active OR an enabled `FixturePlate` marks a pin with `is_reference_datum = true` (even under Stock/Part Center WCS), `ResolvedSetup.probed_pin_datum: Option<ProbedPinDatumSummary>` exposes exact machinist XY offsets (`pin_xy_wcs_mm`, `wcs_origin_from_pin_xy_mm`, `part_center_from_pin_xy_mm`, `stock_center_from_pin_xy_mm`, and secondary pin distances/angles).
- **Additional XYZ Offset (`additional_offset_wcs: [ParamLength; 3]`):** Optional signed offset `(ΔX, ΔY, ΔZ)` applied on top of the anchor point (supports expressions referencing `stock_x`, `stock_y`, `stock_z`).

### 3. Controller Work Offset Mapping (`WorkOffsetSlot`)
- `Default` (`0`, controller default)
- `G54`..`G59` (slots `1..6`)
- `G59.1`..`G59.3` (slots `7..9`, LinuxCNC extended offsets)

---

## Stock Definition (`StockConfig`)
Stock is defined in the Setup's oriented WCS frame (`X`, `Y`, `Z` aligned with WCS axes):

### 1. Box Stock
- **`RelativeBox`** *(Default when a 3D model or non-empty 2D Sketch exists)*:
  - Computes the exact tight bounding box of the target 3D solid/mesh bodies in WCS axes—or, in a **pure-2D project** (`models = []`), the XY bounding box of visible Setup 2D `SketchLayer` entities paired with `sheet_thickness_z` (**default `12.0 mm`**):
    - `side_pos_x`, `side_neg_x`, `side_pos_y`, `side_neg_y` (`symmetric_xy` toggle, default `2.0 mm`)
    - `top_offset_z` — facing allowance (default `1.0 mm`)
    - `bottom_offset_z` — holding/vise stock (default `0.0 mm`)
    - **`round_increment_mm: Option<f64>`** — optional stock-size rounding increment (rounds computed box extents up to standard bar/plate increments)
- **`FixedBox`** *(Recommended for standard CNC router sheets & pre-cut blanks)*:
  - Explicit `width_x`, `depth_y`, `height_z` stock dimensions (e.g., `"24 in"`, `"12 in"`, `"0.75 in"`), with:
    - `xy_align: FixedBoxXyAlign::{CenterXy, OffsetFromFrontLeft { dx, dy }}`
    - `z_align: FixedBoxZAlign::{OffsetFromTop { top_allowance }, OffsetFromBottom { bottom_allowance }, CenterZ}`

### 2. Cylindrical Stock
- **`RelativeCylinder` / `FixedCylinder`:** Axis aligned with WCS `Z`, `X`, or `Y` (`StockAxis`), defined either by relative radial + axial (`top_offset`, `bottom_offset`) offsets around the model/sketch bounds or fixed `diameter`, `length`, and `axial_top_offset`.

### 3. Multi-Setup Volumetric Stock Carryover (`carryover_from_setup_id`)
- Any Setup after Setup 1 can reference an earlier Setup via `carryover_from_setup_id` (e.g., `Setup 2 — Flip Bottom Op (G55)` carrying over from `setup_1`).
- During toolpath generation and simulation, Setup `N`'s final volumetric `TriDexelStock` is rigidly transformed (`T_{N+1 -> N}`) into Setup `N+1`'s oriented WCS frame (using an exact zero-blur plane permutation/flip fast path for `90°`/`180°` flips and BVH re-voxelization for arbitrary oblique orientations).
- Downstream consumers (`Facing`, `Pocket2D`, 2D Adaptive, `VCarve` flat-area clearance, `Adaptive3D`, and `Waterline3D`—including rotated **`Indexed3Plus1`** operations, which transform the carryover stock into each indexed angle's virtual Setup frame) automatically skip already-machined air regions while preserving rest-material cut accuracy.

---

## 4th-Axis Rotary Setup Configuration (`Setup.rotary: RotaryConfig`)
Every Setup carries an optional `rotary: RotaryConfig` (`crates/chip-cam/src/rotary.rs`, omitted from TOML when disabled):
- **Drive Mode (`mode: RotaryDriveMode`):**
  - `Disabled3Axis` *(default)* — Standard 3-axis `X/Y/Z` setup.
  - `TwoLinearPlusRotary` — Centerline-locked rotary mode driving two linear axes + rotary (`Z+X+A` or `Z+Y+B`) for `Rotary2Linear` surfacing and `OperationRotaryMode::WrapCylinder` 2D wrapping.
  - `Indexed3Plus1` — Positional `3+1` multi-face indexing between 2.5D/3-axis operations (`OperationRotaryMode::Indexed3Plus1 { angle_deg }`, running any standard strategy in a virtual rotated `ResolvedSetup` with automatic safe-clearance-radius retracts).
  - `Simultaneous4Axis` — Full simultaneous 4-axis milling operating `X + Y + Z + Rotary` together (`Rotary4AxisSim`).
- **Axis, Polarity, & Unwinding:**
  - `axis: RotaryAxisKind::{XAxis, YAxis, ZAxis}` (default `XAxis` -> `A`, `YAxis` -> `B`, `ZAxis` -> `C`), plus optional `axis_letter_override: Option<char>`.
  - `direction: RotaryDirection::{RightHandCcw, LeftHandCw}` (default ISO right-hand rule `RightHandCcw`).
  - `unwind_mode: RotaryUnwindMode::{ContinuousMultiTurn, WrapShortestPath, Modulo0To360}` controlling multi-turn helical rollover vs shortest `±180°` path vs `[0°, 360°)` wrapping.
- **Centerline, Clearance, & Chuck Geometry:**
  - `center_offset_wcs: [ParamLength; 2]` — Perpendicular WCS offset of the rotary centerline along the two non-rotary axes (`[Y, Z]` for `XAxis`, `[X, Z]` for `YAxis`, `[X, Y]` for `ZAxis`).
  - `clearance_radial_offset: ParamLength` — Extra radial margin (default `10.0 mm`) added outside the stock's outer radius (`stock_outer_radius_mm`) to derive safe `clearance_radius_mm` for index rotations.
  - **Chuck Keep-Out Collar:** `chuck_end_positive: bool` (`false` = `-u` end, `true` = `+u` end), `chuck_length: ParamLength` (default `20.0 mm`), and `chuck_diameter: ParamLength` (default `65.0 mm`), used for viewport gizmos, rotary axial bounds, and collision avoidance.
- **Setup Expression Variables:** When rotary is enabled, `ResolvedSetup::eval_context` injects **`rotary_radius`** (`stock_outer_radius_mm`) and **`rotary_clearance_r`** (`clearance_radius_mm`) alongside `stock_x`, `stock_y`, `stock_z`, `model_top_z`, and `model_bottom_z`.

---

## 3D Workholding Fixtures & Shop-Floor Wizards (`Setup.fixtures`)
Each Setup stores an optional `fixtures: Vec<FixtureBody>` list (omitted when empty) and `auto_avoid_fixtures_on_rapids: bool` (default `true`). Every `FixtureBody` carries `id`, `name`, `enabled`, `clearance_margin: ParamLength` (default `1.0 mm`), **`allowed_overcut: ParamLength`** (sacrificial overcut allowance living on `FixtureBody`, default `0.0 mm`—and **`0.5 mm`** on `FixtureBody::default_spoilboard`), optional `color_rgba`, and `kind: FixtureKind`:
- **Parametric Hardware Primitives:**
  - `ViseJaws`: Two-jaw machinist vise along WCS `Y` or `X` with configurable width, thickness, height, grip depth, optional stepped soft-jaw shelves, and under-stock parallels auto-clamped to stock bounds.
  - `ToeClamp`: Strap/toe clamp with nose overhang, heel riser, outward yaw orientation, and T-slot stud/nut tower.
  - `Spoilboard`: Sacrificial MDF/tooling-plate bed beneath stock (`z_top_ref`, `z_offset`, `thickness`, `margin_xy`; paired with `FixtureBody::allowed_overcut = 0.5 mm` by default).
  - `FixturePlate` *(Phase 29 — M106)*: Parametric SMW-style modular tooling plate (`FixturePlatePreset::{SmwMetric20mm, SmwCarveraAir20mm, SmwImperialHalfInch, SmwImperialOneInch, SmwMicro10mm, Custom}`, `FixtureGridPattern::{AlternatingCheckerboard, AllCombinedThreadedAndDowel, RowsAlternating, StaggeredCombined, StaggeredRowsAlternating}`) supporting both rectangular and `+½ pitch X & Y` staggered-row grids (including the `306 × 222 × 17.8 mm` SMW Makera Carvera Air 20 mm plate), owning grid-snapped `pins: Vec<FixturePlatePin>` (with single `is_reference_datum` uniqueness) and `clamps: Vec<FixturePlateClamp>`, deterministic Voronoi / nearest-valid-hole snapping, threaded-vs-reamed hole occupancy validation (`validate_fixture_plate_slots`), and full-assembly watertight 3D collision solids (`plate + pins + clamps`).
  - `BoxKeepOut` & `CylinderKeepOut`: Generic oriented rectangular blocks and vertical cylindrical keep-out pillars (dowel pins, bolt heads, cam clamps).
  - `ImportedModel`: External `.step`/`.stl`/`.obj`/`.3mf` fixture solids persisted with `ModelRole::Fixture` (bundled inside `.chipz` archives and automatically excluded from target-part bounds and gouge metrics).
- **Exact `f64` Resolution & Safe-Rapid Avoidance:** Every enabled fixture resolves into an exact Setup-WCS `TriMesh3D` + `FlatBvh` and 2D XY `RegionSet2D` keep-out footprint with `clearance_margin`. When `auto_avoid_fixtures_on_rapids` is enabled, `chip-cam` automatically lifts `G0` rapid and stay-down links cleanly over enabled fixtures (accounting for flute, shank, and holder/collet envelopes).
- **Workholding Automation Wizards (`crates/chip-project/src/wizards/`):**
  - **Two-Sided Flip-Jig Dowel-Pin Wizard:** Places collision-free dowel-pin registration holes (`2` on-axis or `4` symmetric, with optional poka-yoke asymmetry) strictly outside the part 2D silhouette and strictly `180°`-flip invariant (`< 1e-9 mm`), emitting the `"Flip-Jig Registration Pins"` sketch, Op-1 pin drilling/boring op, optional `"Spoilboard Dowel Holes"` setup, paired `180°` Op-2 Setup (`G55`) with `carryover_from_setup_id`, and matching `CylinderKeepOut` pin bodies.
  - **Auto Soft-Jaw Generator Wizard:** Projects the exact `f64` clamping-band part silhouette with radial slip-fit clearance and sharp-corner dogbone reliefs onto fixed & movable vise jaws, emitting both a ready-to-machine `"Soft Jaws — Fixed & Movable"` CNC Setup (Facing + Pocket2D + Contour2D Finish) and watertight 3D-printable binary `.stl` jaw meshes (`fixed_jaw.stl`, `movable_jaw.stl`) with optional counterbored mounting bolt patterns (`Kurt 6"`, `4" / Milo`, `Carvera`, or `Custom`).
  - **Vise-to-Fixture-Plate Dowel Flip Wizard *(Phase 29 — M108)*:** Plans and atomically applies (`build_fixture_plate_workflow` / `apply_fixture_plate_workflow_plan`) a complete rough-stock three-setup workflow: optional **Setup 0 (Vise Dowel-Prep)** pre-boring grid-spaced (`N × grid_pitch`) dowel holes in a vise, **Setup 1 (Fixture Plate Op 1)** transferring onto flip-invariant reamed plate holes with clear bolt-down clamps, probed-pin WCS (`Pin 1`), localized facing window clear of hardware, and tabbed perimeter contour, and **Setup 2 (180° Flipped Plate Op 2)** with verified reamed-hole flip invariance (`< 1e-9 mm`), Tri-Dexel carryover stock, and bottom hat-removal facing.

---

## Setup Z-Height Hierarchy
To prevent rapid crashes while minimizing air-cutting time, every Setup defines standard reference planes along `+Z` (overridable per operation):

```text
  +Z (Spindle Up)
   ▲
   │  ═══════════════  Clearance Height   (Default: Stock Top + 10 mm) — First/last G0 rapid moves & cross-part jumps
   │  ───────────────  Retract Height     (Default: Stock Top + 5 mm)  — Local G0 retracts between cuts within an operation
   │  ┄┄┄┄┄┄┄┄┄┄┄┄┄┄┄  Feed Height        (Default: Top Height + 2 mm) — Transition from G0 rapid plunge to G1 plunge feedrate
   │  ┏━━━━━━━━━━━━━┓  Stock Top
   │  ┃  ┌───────┐  ┃  Model / Sketch Top
   │  ┃  │ Part  │  ┃
   │  ┃  └───────┘  ┃  Model / Cut Bottom
   │  ┗━━━━━━━━━━━━━┛  Stock Bottom
```

**Invariant Enforced at Validation:** `Clearance Height >= Retract Height >= Feed Height >= Operation Top Height >= Operation Bottom Height`. Any violation produces a clear `CamError::HeightHierarchyViolation` before toolpath generation.

---

## Phase 34 (Completed — M128–M131) — Per-Setup Model & Stock Orientation/Placement, 4th-Axis Rotary Fixtures, & Modular Plate Defaults

1. **Per-Setup Rigid Model Pose (`Setup.model_transform: SetupModelTransform`, M129):**
   - Each `Setup` carries an optional rigid `SE(3)` pose (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`, omitted when identity, `schema_version = 3`) applied zero-copy inside `Setup::resolve_with_sketches` (`ResolvedSetup.model_pose` + composed `frame`) so Op 1 / Op 2 / multi-sided setups orient and position the shared `CadDocument` independently without cloning geometry or disturbing project-level `ModelEntry.transform` scale/legacy poses.
   - Supports arbitrary axis-angle rotation (`rotated_axis_angle_deg`), direct Euler `Rx/Ry/Rz`, face alignment (`Lay Flat on Face`), edge alignment (`Align Edge to +X/+Y`), explicit XYZ translation, and quick placement helpers (`Center XY`, `Drop Bottom to Z=0`, `Align Top to Z=0`).
2. **Arbitrary Stock Orientation & Placement (`Setup.stock_transform: StockTransform`, M130):**
   - Each `Setup` carries an optional rigid stock transform (`rotate_deg: [f64; 3]`, `translate_mm: [f64; 3]`, omitted when identity, `schema_version = 3`) applied about the nominal stock center in Setup WCS before WCS origin anchor evaluation.
   - `ResolvedStockGeometry` stores the exact oriented box frame / oriented cylinder axis alongside the tight Setup-WCS `aabb_wcs` (retaining the exact axis-aligned fast path when identity) and exposes `footprint_2d_wcs() -> RegionSet2D` (exact OBB/tilted-cylinder convex hull projection) for 2D/3D CAM clearing boundaries.
   - `Setup::requires_volumetric_sim()` automatically promotes to `TriDexel` whenever `stock_transform.has_xy_tilt()` is `true`.
3. **4th-Axis Rotary Module Fixtures (`FixtureKind::RotaryModule`, M128):**
   - Adds `RotaryFixturePreset::{CarveraAir4thAxis, MakeraZ14thAxis, Custom}`, `RotaryChuckKind::{ThreeJaw, FourJaw}` (defaulting to `FourJaw` on both Carvera Air and Makera Z1 to match Makera's 50 mm 4-jaw chuck), `RotaryJawOrientation::{Forward, Reverse}`, and `FixtureKind::RotaryModule` generating watertight 3D headstock, 3-jaw or 4-jaw chuck, optional tailstock, and mounting base-plate solids for Rule 6 `FixtureCollision`, `auto_avoid_fixtures_on_rapids`, and 3D viewport rendering.
4. **SMW 20mm Staggered Grid Default & Opposing Balanced Clamps (M128):**
   - `FixturePlatePreset::SmwMetric20mm.default_pattern()` defaults to `FixtureGridPattern::StaggeredCombined` (`+1/2 pitch X & Y`, every slot accepts both M6 clamp bolts and locating pin adapters), while preserving explicitly serialized `hole_pattern` values in existing `.chip.toml` files verbatim.
   - `select_balanced_clamps` (`clamp_count == 2`) enforces opposing inward clamp directions (`u_a.dot(u_b) < -0.5`) across both flip-axis-mirrored and 180° point-reflected pairs so two-clamp fixture-plate setups and the Modular Fixture Plate sample always clamp opposite ends or opposite sides of the stock.

---

## Phase 37 (Completed — M141–M142) — Expanded Parametric Workholding Catalog

Extends `Setup.fixtures` (`schema_version = 3` backward-compatible) with watertight outward-oriented `TriMesh3D` + `FlatBvh` collision solids, exact 2D XY keep-out footprints, Rule 6 `FixtureCollision`, and `auto_avoid_fixtures_on_rapids` support for four widely used benchtop & desktop CNC fixtures:

1. **Inception Machines Low Profile Vise (`VisePreset::InceptionLowProfile`, M141–M142):**
   - Adds backward-compatible `preset: VisePreset::{Generic, InceptionLowProfile}`, `jaw_mode: InceptionJawMode::{Serrated, StepSmooth3mm}`, and optional low-profile body envelope fields on `FixtureKind::ViseJaws` (`210 mm` overall length, `35 mm` overall height, `75 mm` jaw width, `20 mm` jaw height, `128 mm` max jaw opening, reversible serrated / `3.0 mm` step smooth jaws, and M6 mounting compatibility across `75–100 mm` wasteboard/fixture-plate grids).
   - Emits a project validation error (`validation.rs`) when stock clamping width exceeds `max_jaw_opening` (`128 mm`), and adds `SoftJawBoltPattern::InceptionLowProfile` to the Auto Soft-Jaw Generator Wizard.
2. **Parametric V-Block Fixtures (`FixtureKind::VBlock(Box<VBlockSpec>)`, M141–M142):**
   - Models precision V-blocks along WCS `X` or `Y` with configurable V-angle (`90°` default, validated `30°..150°`), block width/length/height, groove depth, matched pair support (`pair_count` 1 or 2), exact analytic seating for round bar (`h_c = R / sin(θ/2)`) or square-on-diamond stock (`AutoSeatStock` vs. `ExplicitZ`), and an optional overhead bridge/strap clamp with clamping screw tower.
3. **Machinist Parallels (`FixtureKind::ParallelsPair(Box<ParallelsSpec>)`, M141–M142):**
   - Models matched twin parallel bars (`ThinEighthInch` `1/8"`, `Thin3mm`, `HeavyQuarterInch` `1/4"`, `Heavy6mm`, or `Custom`) seated beneath stock inside a vise or on the machine table, auto-spaced symmetrically to stock width or active vise inner jaw faces with live stock Z-elevation & through-cut channel clearance summaries.
4. **1-2-3 Setup Blocks (`FixtureKind::SetupBlock123(Box<SetupBlock123Spec>)`, M141–M142):**
   - Models precision imperial (`1" × 2" × 3"` = `25.4 × 50.8 × 76.2 mm`) and metric (`25 × 50 × 75 mm`) setup blocks in all three orthogonal face-up orientations (`Flat1Up`, `OnEdge2Up`, `Standing3Up`) and three shop layouts (`Single` default for individual placement, `RiserPair` for matched pairs, `EndStop` for repeatable side stops) with arbitrary XY anchoring, yaw rotation, and Z datum reference.

---

## Phase 42 (Completed — p42-m2–p42-m3) — Multi-Model & Multi-Body Per-Setup Part Placement (`SetupPartPlacement`)

1. **Per-Setup Part Selection & Independent Rigid Placement (`Setup.part_placements: Vec<SetupPartPlacement>`):**
   - Each `Setup` carries an optional backward-compatible `part_placements: Vec<SetupPartPlacement>` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`), where each `SetupPartPlacement` identifies a logical part via `model_id: String` and optional `body_index: Option<u32>` (whole model vs. individual STEP solid body, keyed by `PartKey`), an `included: bool` flag (to include or exclude individual parts from this Setup without deleting them from the project), and an independent rigid `SE(3)` `transform: SetupModelTransform` (`rotate_deg`, `translate_mm`, canonical `f64` mm).
   - **100% Single-Model Backward Compatibility:** When `Setup.part_placements` is empty, `effective_setup_part_placements` and `compose_setup_cad_document` fall back identically to pre-Phase 42 behavior (`Setup.model_transform` + `Setup.target_bodies` over `ModelRole::Part` bodies), preserving bit-for-bit golden parity.
2. **Union Stock Auto-Sizing, WCS Anchoring, & Composed Setup Resolution:**
   - `chip-project::compose_setup_cad_document` composes all `included == true` placed parts for a Setup (applying each part's rigid `SetupPartPlacement.transform` after project-level `ModelEntry.transform` scale/legacy frame) into a unified Setup `CadDocument` with `ComposedCadProvenance`.
   - `Setup::resolve_with_sketches` evaluates `RelativeBox` / `RelativeCylinder` stock bounds, 27-point `ModelBoxPoint` / `StockBoxPoint` WCS anchors, and `SelectedCadFeature` WCS datums across the tight **union AABB** of all included placed parts in Setup WCS, so multiple parts can be arranged and machined simultaneously from a single shared piece of raw stock.
   - Multi-body STEP files preserve their original STEP assembly relative positions by default on import while allowing any individual solid body to be excluded or independently translated/rotated per Setup.
3. **Multi-Part Volumetric Stock Carryover Divergence Warning (`chip-project/src/validation.rs`):**
   - When a downstream Setup configures `carryover_from_setup_id` on a multi-part job, `detect_carryover_inter_part_divergence` compares pairwise relative rigid transforms between shared included parts across the upstream and downstream Setups and emits a clear non-blocking validation warning whenever two parts moved independently relative to one another (preventing silent rigid-stock misalignment on multi-part Op-2 flips).

---

## Phase 46 (Completed — p46-m1) — Multi-Model Arrangement, Alignment, & CLI/MCP Pose Parity

1. **Deterministic Arrangement & Alignment Engine (`chip-project/src/placement.rs`):**
   - Adds `SetupArrangeMode` (`LinearX`, `LinearY`, `GridXY { max_row_width_mm }`), `PartAlignMode` (`Bottoms`, `Tops`, `CenterX`, `CenterY`), `ZGroundMode` (`Zero`, `StockBottom`, `CustomZ(f64)`), `arrange_setup_parts`, and `align_setup_parts` with deterministic part ordering, dirty-op + carryover + composed-CAD cache invalidation, and structured `PlacementError` validation (negative gap, non-positive row width, unknown part selectors).
2. **CLI & MCP Pose Parity (`chip-cli`, `chip-mcp`):**
   - Adds `chipcutter setup arrange-parts` and `chipcutter setup align-parts` CLI subcommands, adds `setup_arrange_parts` and `setup_align_parts` MCP tools, and extends `setup_set_model_pose` (`center_xy`, `drop_z0`, `align_top_z0`) and `setup_set_part_pose` (`rot_axis`, `rot_angle_deg`, `y_up_to_z_up`, `lay_flat_face`) for full core/CLI/MCP parity.

---

## Phase 47 (Completed — p47-m1, p47-m4) — Patterned Model Instancing, Reflection Mirroring, & Pure-Rust 2D Sheet Nesting

1. **Multi-Instance `PartKey`, Reflection Mirroring, & `PartPatternSpec` (`chip-cad`, `chip-cam`, `chip-project`, `p47-m1`):**
   - Extends `PartKey` with backward-compatible `instance_id: Option<String>` (`model_id`, `body_index`, `instance_id`, parsed via `<model>[:<body>][#<instance_id>]` selectors in `chip-project/src/placement.rs`) and extends `SetupPartPlacement` with `instance_id: Option<String>`, `pattern_id: Option<String>`, `mirror_x: bool`, and `mirror_y: bool`.
   - Adds `PartPatternSpec` (`Rectangular2D`, `Polar2D`, `Mirror` with `MirrorAxis::{X, Y, XY}`) and `Setup.part_patterns: Vec<PartPatternSpec>` in `crates/chip-cam/src/nesting.rs` + `crates/chip-project/src/patterns.rs`, expanding deterministic patterned instances, preserving explicit non-pattern placements, and invalidating Setup toolpath caches via `setup_header_bytes` (`chip-project/src/cache.rs`).
   - Implements exact right-handed `det = -1` reflection inside `CadDocument::compose` (`crates/chip-cad/src/compose.rs`): when an odd number of mirror axes (`mirror_x ^ mirror_y`) is active, flips triangle winding, inverts surface/vertex normals, reverses `BRepLoop` edge order and orientation flags, and preserves `CircleArc` handedness so B-Rep face extraction and `chip-sim` volumetric collision checks never see inside-out solids.
2. **Pure-Rust True-Shape 2D Sheet Nesting Engine (`chip-project/src/nesting.rs`, `chip-cam/src/nesting.rs`, `p47-m4`):**
   - Adds `GrainDirectionRule` (`Locked0`, `GrainParallel0Or180`, `Orthogonal90`, `FreeAngleStep { step_deg }`), `SheetNestSpec` (`sheet_width_mm`, `sheet_height_mm`, `border_margin_mm`, `min_spacing_mm`, `tool_diameter_mm`, `grain_rule`, `allow_mirror`, `sync_stock`, per-part `quantities`), and structured `SheetNestReport` (`placed_count`, `requested_count`, `utilization_pct`, `unplaced_overflow`, `shared_tab_pair_count`, `placed_instances`).
   - Extracts exact 2D silhouettes from composed `SurfaceMesh3D` via `project_surface_z_slab_xy` and runs deterministic gravity-compacted true-shape bottom-left-fill nesting using `chip-geom2d` polygon clearance (`max(min_spacing_mm, tool_diameter_mm)`), respecting sheet border margins, grain-direction allowed rotations, optional stock sync (`StockConfig::FixedBox`), and explicit overflow reporting when requested quantities exceed sheet capacity.

---

## Setup Resolution Readout & Layout Clearance Measurement (`crates/chip-project/src/query/{setup.rs, clearances.rs}`, `p54-m1`)

1. **Canonical Resolved Setup Inspection (`ProjectQuery::InspectSetup` -> `SetupInspectionReport`):**
   - Surfaces the resolved Setup WCS origin and orthonormal axes, model and stock WCS AABBs/sizes (plus cylinder radius/length when cylindrical), clearance and retract Z heights, 4th-axis rotary envelope (`SetupRotaryInspection`), probed pin datum offsets (`ProbedPinDatumSummary`), placement/fixture/operation counts, and per-fixture WCS bounds identically across GUI Setup Inspector, CLI `setup inspect`, and MCP `setup_inspect`.
2. **Setup Clearance & Layout Measurement Tool (`ProjectQuery::MeasureSetupClearances` -> `SetupClearanceReport`):**
   - Computes multi-body / patterned / nested-sheet instance poses (`PartInstancePoseSummary`), pairwise part-to-part XY & 3D clearance gaps (`PartPairGap`, `min_part_to_part_gap_mm`), polar angular spacing, signed 6-face stock border margins (`StockBorderMargins`), fixture-to-fixture and stock-to-fixture minimum gaps, and workholding seating readouts (`ViseClearanceReadout`, `ParallelsClearanceReadout`, `VBlockClearanceReadout`, `ClampClearanceReadout`, `Block123ClearanceReadout`, and `FlipJigDowelReadout` symmetry error and dowel-to-part clearance). Rejects out-of-range Setup indices with `QueryError::SetupOutOfRange`.

---

## Command-Backed Setup Configuration & Shared Keep-Out Regions (`crates/chip-project/src/commands/{setup_config.rs, keepout.rs}`, `p55-m1`–`p55-m5`)

1. **Setup Configuration Commands (`6` `ProjectCommand` Variants):**
   - `ConfigureSetupWcs`, `ConfigureSetupStock` (supporting `RelativeBox`, `FixedBox`, `RelativeCylinder`, `FixedCylinder`, `stock_transform` auto-sync via `pub(crate) apply_setup_stock_transform`, and `stock_model_id`), `ConfigureSetupRotary` (full `Indexed3Plus1`, `RotaryWrap`, and `Simultaneous4Axis` parity with finite/positive chuck & tailstock dimension validation), `SetSetupPostProfile`, `SetSetupCarryover` (rejecting self-carryover, unknown upstream setup IDs, and transitive carryover cycles via graph traversal), and `ConfigureSetupFixturePin` (rejecting invalid pin indices and non-finite coordinates).
   - Every geometry/WCS/stock/rotary/carryover mutation atomically records Undo and transitively invalidates the edited Setup plus all downstream carryover-dependent Setups (`invalidated_setup_ids`), while post-profile edits preserve clean toolpaths and fixture-pin edits validate strictly before mutating state.
2. **Shared & Per-Operation Keep-Out / Avoid Region Commands (`8` `ProjectCommand` Variants):**
   - `CreateSharedAvoidRegion`, `UpdateSharedAvoidRegion`, `RemoveSharedAvoidRegion`, `ReorderAvoidRegion`, `PromoteLocalAvoidToShared`, `DetachSharedAvoidToLocal`, `SetOperationSharedAvoidLink`, and `SetSetupSharedAvoidForAllOps` route every keep-out mutation through `ProjectSession::execute` with uniform `keepout_N` ID allocation, negative-margin rejection (`margin_mm < 0.0` or non-finite), empty-selection validation, and scoped Rest Machining invalidation (`mark_shared_avoid_dependents_dirty` and `mark_ops_dirty_with_rest`) affecting only linked operations and their downstream Rest dependents.
   - All `10` migrated keep-out helpers (`avoid_region_mut`, `remove_avoid_region`, and the `8` helpers in `commands/keepout.rs`) are locked `pub(crate)`, and direct `.avoid_regions.{push,remove,insert}(` or keep-out `.suppressed =` mutations are forbidden in production GUI/CLI/MCP code by `command_encapsulation_guard.rs`.

---

## Command-Backed Workholding, Fixture Plates, Wizards, Part Placements, Patterns, & Sheet Nesting (`crates/chip-project/src/commands/{workholding.rs, placement.rs}`, `p56-m1`–`p56-m5`)

1. **Workholding Fixtures, Modular Fixture Plates, & Workholding Wizards (`15` `ProjectCommand` Variants):**
   - `AddFixture` (synchronizing rotary module chuck dimensions onto `Setup.rotary`, assigning unique fixture IDs, and optionally registering custom `ModelRole::Fixture` entries), `UpdateFixture`, `RemoveFixture` (atomically pruning dangling `fixture_ids` across setup operations and shared keep-out regions, reverting `WcsOriginMode::FixtureDatumPin` when the referenced plate is deleted, and dirtying affected setups plus transitive carryover dependents), `DuplicateFixture` (deterministic `idx + 1` insertion with unique ID), `ReorderFixture` (preserving unrelated setups clean), `SetSetupAutoAvoidFixtures`, `AddPlateDowelPin`, `UpdatePlateDowelPin`, `AddPlateClamp` (preserving explicit `bolt_diameter_mm` vs `strap_height_mm`), `UpdatePlateClamp`, `RemovePlateHardware` (reverting `FixtureDatumPin` WCS when the referenced locating pin is removed and dirtying carryover dependents), `AutoArrangePlateClamps`, `ApplyFlipJigWizard`, `ApplySoftJawWizard`, and `ApplyFixturePlateWizard` (assigning globally unique setup/sketch IDs and compatible cutters across repeated runs).
2. **Part Placements, Model Pose, Arrange/Align, Patterns, & Sheet Nesting (`9` `ProjectCommand` Variants via `ProjectSession::execute_with_context`):**
   - `SetSetupModelPose`, `SetSetupPartPlacement` (computing mirror-aware `posed_aabb_for_doc_mirrored` bounds and transitive carryover dirtying), `SeedSetupPartPlacements`, `ArrangeSetupParts`, `AlignSetupParts`, `ApplyPartPattern` (including atomic 4-quadrant `MirrorXY` batch materialization with single-step Undo), `RemovePartPattern` (with `clear_sheet_nest` clearing `setup.sheet_nest` consistently across GUI, CLI, and MCP), `NestSetupSheet` (rejecting invalid or oversized zero-fit sheet specs before mutating setup placements), and `MigrateLegacyModelPose`.
3. **Compile-Time Encapsulation Lock:** All `35` migrated D4 (`23`) and D5 (`12`) helpers—including `ProjectDocument::mark_setup_and_carryover_dependents_dirty`, `apply_setup_model_transform`, `apply_setup_part_placement`, `seed_setup_part_placements`, `arrange_setup_parts`, `align_setup_parts`, `apply_part_pattern`, `remove_part_pattern`, `rebuild_pattern_placements`, `next_pattern_id`, `nest_setup_sheet`, and all `workholding_helpers` / wizard application helpers—are locked `pub(crate)`, and direct `.fixtures.{push,remove,insert}(`, `.part_placements.{push,remove}(`, and `.part_patterns.{push,remove}(` mutations are forbidden across production GUI/CLI/MCP code by `command_encapsulation_guard.rs`.
