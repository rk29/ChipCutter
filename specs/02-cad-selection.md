# 02 — CAD Import, B-Rep & Mesh Pipelines, & Unified 3D/2D Selection

## CAD Kernel Abstraction (`chip-cad`)
All interaction with STEP files and B-Rep topology goes through an internal trait boundary (`CadKernel`) so `chip-cam` and `chip-gui` never depend directly on `monstertruck` data structures. This keeps `cargo build` self-contained while permitting an optional OpenCASCADE (`opencascade-rs`) backend behind a Cargo feature flag in future versions if needed.

### Core Domain Types (`crates/chip-cad/src/model.rs`)
`CadDocument` stores B-Rep topology and imported triangle meshes in flat indexed arenas alongside the combined viewport `render_mesh`:

```text
CadDocument
 ├── bodies: Vec<SolidBody>          (BodyId)
 │    └── { id, name, step_entity_id: Option<u64>, faces: Vec<FaceId>, edges: Vec<EdgeId>, aabb_mm }
 ├── meshes: Vec<TriangleMeshBody>   (BodyId; imported STL / OBJ / 3MF)
 │    └── { id, name, format, detected_unit, applied_unit, vertices_mm, triangles, aabb_mm, diagnostics }
 ├── faces: Vec<BRepFace>            (FaceId)
 │    ├── surface: SurfaceKind
 │    │    ├── Plane { origin_mm, normal }
 │    │    ├── Cylinder { axis_origin_mm, axis_dir, radius_mm, is_internal }
 │    │    ├── Cone { apex_mm, axis_dir, half_angle_rad }
 │    │    ├── Torus { center_mm, axis_dir, major_radius_mm, minor_radius_mm }
 │    │    └── OtherNurbs
 │    ├── outer_loop: Option<LoopId>
 │    ├── inner_loops: Vec<LoopId>
 │    ├── area_mm2, aabb_mm
 │    └── signature: GeometricSignature
 ├── loops: Vec<BRepLoop>            (LoopId)
 │    ├── face_id, is_outer
 │    ├── edges: Vec<OrientedEdgeUse>  ({ edge_id: EdgeId, forward: bool })
 │    └── signature: GeometricSignature
 ├── edges: Vec<BRepEdge>            (EdgeId)
 │    ├── curve: CurveKind
 │    │    ├── Line { start_mm, end_mm }
 │    │    ├── CircleArc { center_mm, normal, radius_mm, start_mm, end_mm, is_full_circle }
 │    │    ├── EllipseArc
 │    │    └── OtherNurbs
 │    ├── length_mm, aabb_mm
 │    ├── adjacent_faces: Vec<FaceId>
 │    ├── loops: Vec<LoopId>
 │    └── signature: GeometricSignature
 ├── render_mesh: RenderMesh         (vertices, indices, pick_triangles, edge_polylines)
 └── load_diagnostics: Option<StepLoadDiagnostics> (chord tol, face count, refusals, topology losses, unmeshed faces)
```

---

## STEP Import Pipeline (`crates/chip-cad/src/monstertruck_kernel.rs`)
1. **Supported Schemas & Bounded-Memory Face-Budgeted Parallel Extraction:** ISO 10303-21 STEP files (`.step`, `.stp`) covering AP203, AP214, and AP242 solid and shell representations via `monstertruck-io` (`step` feature). STEP shell entity IDs are sorted before conversion so `BodyId`/`FaceId`/`LoopId`/`EdgeId` indices are deterministic. Single-shell files move extracted vectors directly into `CadDocument` with zero copy; multi-shell assemblies run deterministic face-budgeted parallel batches (`MAX_BATCH_SHELLS = 16`, `MAX_BATCH_FACES = 4,000` via `rayon`, packing up to 16 small shells concurrently while isolating giant multi-thousand-face shells into solo batches that still parallelize internally) that stream immediately into a deterministic `ShellMergeAccumulator` and drop batch temporaries before starting the next batch, followed by an explicit drop of the parsed STEP `Table` immediately after extraction completes (prior to `CadPicker` and `TopologyGraph` allocation).
2. **Unit Normalization & Complexity-Scaled Large-Assembly Tolerance:** Read the STEP file's `LENGTH_UNIT` (`MILLIMETRE`, `CENTIMETRE`, `METRE`, `INCH`, or custom scale) into `StepUnitKind` and scale all imported geometry into canonical `f64` millimeters on load. Normal CAM parts (`<= 2,500` STEP faces) use the exact requested `chord_tol_mm` (`0.02 mm` default) unchanged; massive assemblies (`> 2,500` faces) smoothly scale viewport tessellation chord tolerance upward with `sqrt(faces / 2500)` (capped at `0.50 mm` and never tightening below the requested tolerance) to balance memory and speed while leaving exact `f64` analytic B-Rep surfaces and curves completely unaffected.
3. **Analytic Surface & Curve Classification:**
   - Explicit STEP elementary tags (`Curve3D::Line`, `Curve3D::Conic`, `CylindricalSurface`, `ConicalSurface`, `ToroidalSurface`) take analytic fast paths before falling back to sample-based fitting.
   - Even when a CAD exporter encodes planar faces, cylindrical faces, or circular edges as rational B-splines, `chip-cad` runs analytic recognizers anchored to `ANALYTIC_CLASSIFY_TOL_MM = 1e-5 mm`:
     - **`CurveKind::Line`:** `<= 1e-5 mm` (`1× ANALYTIC_CLASSIFY_TOL_MM`) perpendicular deviation across curve samples.
     - **`CurveKind::CircleArc`:** `<= 5e-5 mm` (`5× ANALYTIC_CLASSIFY_TOL_MM`) plane and radial deviation against a 3-point 3D circumcircle fit.
     - **`SurfaceKind::Plane` & `SurfaceKind::Cylinder`:** `<= 1e-4 mm` (`10× ANALYTIC_CLASSIFY_TOL_MM`) planar distance / least-squares axis-scatter tolerance (handling `CylindricalSurface`, extruded arcs, and NURBS cylinders, and automatically classifying `is_internal` holes vs external bosses).
     - **`SurfaceKind::Cone` & `SurfaceKind::Torus`:** Matched directly from explicit STEP elementary surface tags (`ConicalSurface` / `ToroidalSurface`), not fitted from arbitrary B-splines.
4. **Planar/Periodic Tessellation, Viewport Meshes, & Parallel Spatial Indexing (`crates/chip-cad/src/step_periodic/`, `crates/chip-cad/src/picking.rs`, `crates/chip-cad/src/topology.rs`, `crates/chip-bvh/src/bvh.rs`):**
   - STEP `PLANE` faces in large assemblies (`> 2,500` total STEP faces) OR any perforated planar face with `> 8` boundary loops (regardless of file size) are tessellated in parallel via ChipCutter's pure-Rust `O(N log N)` Morton-indexed Mapbox `earcut` v3 planar face tessellator (`step_periodic/planar.rs`) directly from shared pre-meshed 3D shell edge polylines—avoiding `spade` CDT `legalize_edge` stalls on heavily perforated regular-lattice panels while preserving exact shared boundary vertices, outward-normal parity, and bit-for-bit parity on simple small CAM parts (`<= 2,500` faces, `<= 8` loops per planar face); only small failed planar faces with `<= 32` boundaries fall back to `robust_triangulation`. Curved, periodic, and remaining faces are wrapped in `BoundedDivisionSurface` + `BoundedStepCurve` + `SanitizedTrimCurve` (`step_periodic/bounded_surface.rs`) before `monstertruck-meshing` tessellation—capping all surface grids (`MAX_AXIS_DIVS = 65`, `MAX_TOTAL_GRID_POINTS = 2,500`) and curve divisions (`MAX_CURVE_DIVS = 2,048`) via bounded adaptive subdivision and endpoint-preserving downsampling, while rejecting non-finite, astronomical (`|u|, |v| > 1e6`), or wildly out-of-domain B-spline/NURBS UV trim/projection coordinates so pathological B-splines never cause multi-gigabyte RSS spikes or `spade` CDT hangs—producing indexed `RenderVertex` GPU triangles tagged with `FaceId` plus exact `f64` `FaceTriangle` pick triangles; periodic surfaces apply a fast 3D pre-filter before unwrapped UV projection, run periodic unwrap attempts in parallel via `rayon`, share bounded surface division guards across `PeriodicStepSurface` and `UnwrappedPeriodicSurface`, and scope sub-shell edge tables per bucket.
   - Each `BRepEdge` is discretized into `EdgePolyline` segments tagged with `EdgeId`.
   - `TopologyGraph::build` welds coincident B-Rep edge endpoints in `O(V)` expected time via a deterministic 3D spatial hash grid (`3×3×3` neighbor cell lookup) preserving deterministic `VertexId` assignment.
   - `FlatBvh::build` parallelizes upper SAH recursion levels via `rayon::join` over disjoint `split_at_mut` slices (zero `unsafe`) with deterministic contiguous-sibling subtree merging.
   - `CadPicker::build` streams `pick_triangles` directly into `TriMesh3D::from_raw_triangles_with_faces_iter` (zero intermediate copy) and builds exact `f64` face (`TriMesh3D`) and edge (`SegmentBvh`) flat SAH BVHs concurrently via `rayon::join` for `O(log N)` sub-millisecond hover and click raycasting (no R-tree in `CadPicker`).
   - Background model loading in `chip-gui` overlaps SHA-256 hashing with `load_model_bytes_cad_doc` and constructs `CadPicker` and `TopologyGraph` concurrently via `rayon::join`.
   - Interactive 2D sketch picking (`pick_sketch_layer_2d` in `chip-sketch`) performs a direct scan over visible layer entities and closed regions (while `rstar` is used during DXF/SVG endpoint gap-healing in `chip-sketch`).
5. **Structured `StepLoadDiagnostics` & In-App Log Routing (`crates/chip-gui/`):**
   - `MonstertruckKernel` records `StepLoadDiagnostics` (`requested_chord_tol_mm`, `effective_chord_tol_mm`, `total_step_faces`, `refused_step_entities`, `topology_loss_count`, `dropped_tessellation_faces`) on `CadDocument::load_diagnostics` (preserved across `CadDocument::transformed`).
   - `chip-gui` silences noisy per-face `monstertruck_meshing`/`monstertruck_io` console warnings in its default `EnvFilter` (`warn,monstertruck_meshing=error,monstertruck_io=error`, overridable via `RUST_LOG`) and routes concise `INFO` (adaptive tolerance) and `WARN` (entity refusals, topology losses, unmeshed faces) summaries directly into the in-app **Diagnostics & Log** panel.

---

## Unified Triangle Mesh Pipeline & Non-Destructive `ModelTransform`
- **Triangle Mesh Import (`crates/chip-cad/src/mesh/`):**
  - Parses **Binary & ASCII `.stl`**, **Wavefront `.obj`**, and **`.3mf`** (OPC ZIP archives) into `CadDocument.meshes: Vec<TriangleMeshBody>` in canonical `f64` millimeters.
  - Respects file-declared units (e.g., 3MF `<model unit="...">`) or per-model `unit_override: Option<MeshUnitKind>` (`mm`, `cm`, `m`, `in`, `ft`, `µm`), spatially welds coincident vertices (`1e-4 mm` default), filters degenerate triangles, and computes `MeshDiagnostics` (`raw_triangle_count`, `valid_triangle_count`, `degenerate_triangles_removed`, `welded_vertex_count`, `open_boundary_edges`, `non_manifold_edges`, `is_watertight`, `signed_volume_mm3`).
  - Builds viewport meshes with **`35°` crease-angle normal smoothing** tagged with **`MESH_FACE_SENTINEL`** (`FaceId(u32::MAX - 1)`), exposes **`MeshBvh`** for mesh raycasting, and unifies both STEP B-Rep `pick_triangles` and `CadDocument.meshes` into Setup-WCS `TriMesh3D` solids via **`CadDocument::build_wcs_tri_mesh`** for all 3-axis and 4th-axis surface strategies and gouge checks.
- **Non-Destructive `ModelTransform` (`crates/chip-cad/src/transform.rs`):**
  - Every `ModelEntry` in `.chip.toml` supports an optional `transform: ModelTransform` (`translate_mm`, `rotate_deg`, `scale`, omitted when identity), applied in exact `f64` millimeters as `p' = Rz(rz) * Ry(ry) * Rx(rx) * (S * p) + t` without modifying the external STEP/mesh file on disk.
  - Provides shop helpers (`y_up_to_z_up`, world-axis rotation, `laid_flat_normal_to_neg_z`, uniform fit-to-axis scaling, XY centering, drop-bottom-to-Z0, align-top-to-Z0). Uniform scaling preserves all analytic B-Rep surfaces and curves exactly; non-uniform scaling preserves planes, lines, polylines, and triangle meshes while safely downgrading stretched circles/cylinders/cones/tori to `EllipseArc` / `OtherNurbs`.

---

## Unified 3D B-Rep & 2D Sketch Selection Modes
All 2.5D selections operate relative to the active **Setup WCS** (`+Z` = spindle axis pointing up from part toward tool). Both 3D STEP topology and 2D `SketchLayer` entities (see [11-sketches-vectors.md](11-sketches-vectors.md)) normalize into identical `ExtractedFeature25D` inputs for `chip-cam`:

| Selection Mode | User Action in Viewport | Extracted `ExtractedFeature25D` |
|---|---|---|
| **Planar Face** *(3D)* | Click a horizontal B-Rep face (`normal ∥ ±Z`) | `PlanarFace`: Outer `ArcPolyline2D` + open-edge segment flags + inner/raised island loops + adjacent lower floor `Z` |
| **Modeled Chamfer** *(3D)* | Click a beveled/conical chamfer face or modeled chamfer edge | `ModeledChamfer`: Upper & lower `ArcPolyline2D` contours, `radial_width_mm`, `axial_drop_mm`, `bevel_half_angle_rad`, top/bottom `Z`, outward XY normal, and adjacent lower floor `Z` |
| **Sketch Region** *(2D)* | Click inside a closed 2D Sketch/DXF/SVG/Text region | `PlanarFace`: Outer CCW `ArcPolyline2D` + enclosed CW counter/island loops at Sketch `Z` |
| **Closed Loop** *(3D or 2D)* | Click a B-Rep edge loop or closed 2D Sketch curve | `Contour` (closed): `ArcPolyline2D` projected onto Setup XY with `reverse` / `side_flip` |
| **Open Chain** *(3D or 2D)* | Click start/end B-Rep edges or open 2D Sketch/Hershey stroke | `Contour` (open): `ArcPolyline2D` for open contours, chamfers, or trace engraving |
| **Sketch Layer / Sub-Layer** *(2D)* | Select an entire `SketchLayer` or named DXF/SVG layer / `Text` item | Expands all closed regions (for V-Carve / Pocket) or strokes (for Trace) dynamically when edited |
| **Cylindrical Hole / 2D Hole Point** | Click internal B-Rep cylinder (`axis ∥ ±Z`) or 2D Sketch `Circle` / `PointPattern` | `CylindricalHole`: Center `(X, Y)`, diameter `2R`, top `Z`, bottom `Z`, through-hole flag |
| **Same-Diameter / Coplanar Assist** | Modifier button ("Select Same Diameter" / "Select Coplanar Faces") | Expands current selection to matching holes or pocket floors on the same body/sketch |

- **Native 4th-Axis Rotary Selections (`extract_rotary_selection_features`):** `Rotary2Linear` and `Rotary4AxisSim` use `extract_rotary_selection_features`, which tolerates arbitrarily oriented 3D B-Rep faces and rotary-axis cylindrical faces (projecting them directly onto the rotary axial window `-U..+U`) while still validating referenced entities and extracting any 2D sketch selections.

### Automatic Z-Height Inference & `HeightReference`
Every operation maintains explicit 5-plane Z heights (`Clearance >= Retract >= Feed >= Top >= Bottom`), defaulting to values inferred from the selection:
- **Pocket on 3D Planar Floor Face:** Bottom = selected face `Z`; Top = highest adjacent wall top `Z` (or Setup Stock Top if open to top).
- **Operation on 2D Sketch Entity / Pure-2D Job:** Top = Sketch plane `Z` (default `Stock Top`); Bottom = `Top - cut_depth_offset` (or `Stock Bottom` for profile cutouts, or automatic medial depth / `flat_depth` for V-Carve).
- **Contour on Bottom Edge Loop:** Bottom = loop `Z`; Top = Setup Model Top / Stock Top.
- **Cylindrical Hole:** Top = cylinder upper rim `Z`; Bottom = cylinder lower rim `Z` (plus optional drill tip breakthrough compensation for through-holes).
- Every height plane can be overridden by choosing any of the **9 `HeightReference` modes** (`FromSelection`, `StockTop`, `StockBottom`, `ModelTop`, `ModelBottom`, `WcsOrigin`, `SetupClearance`, `SetupRetract`, `OperationTop`) plus a signed `ParamLength` offset expression.

---

## STEP CAD Reload & Geometric Signature Re-Matching
STEP exports from parametric CAD tools do not guarantee stable entity numbering across edits. To prevent losing CAM work when a STEP part is revised:

### Stored Selection Binding
Each 3D B-Rep geometry reference (including `SketchAnchor::PlanarFace` anchors, Setup WCS refs, operation selections, and avoid-region selections) in `.chip.toml` stores a `SelectionBinding { model_id: Option<String>, body_id, last_index, signature: GeometricSignature }` (`model_id` omitted when `None` for 100% backward compatibility with single-model projects, resolving legacy `None` bindings to the primary `ModelRole::Part` model while new multi-model picks bind explicitly in part-local coordinates):
- `kind: EntitySignatureKind` (`PlanarFace`, `InternalCylinderFace`, `ExternalCylinderFace`, `ConicalFace`, `OtherFace`, `LineEdge`, `CircleEdge`, `OtherEdge`, `EdgeLoop`)
- `normal_or_axis: DVec3` (unit surface normal, cylinder/cone/torus axis, or edge direction)
- `centroid_mm: DVec3` (mm; for cylinders, exact 3D axis midpoint invariant to STEP seam rotation)
- `characteristic_measure: f64` — area (`mm²`) for planar/conical/general faces, radius (`mm`) for cylinders/arcs/tori, or length/perimeter (`mm`) for linear/loop entities
- `aabb_mm: Aabb3`

*(2D `SketchLayer` entities, regions, and sub-layers are addressed by plain stable `String` IDs; geometric signature reload re-matching applies to STEP B-Rep reloads.)*

### Re-Matching Algorithm on "Reload STEP Model" (`crates/chip-project/src/reload.rs`)
1. Load and normalize the updated STEP file and update the model entry's `sha256` (and path if changed).
2. Re-bind associative `SketchAnchor::PlanarFace` sketch planes against the new B-Rep faces.
3. Re-bind all 3D B-Rep selections stored inside reusable **`ProjectDocument::avoid_regions`**.
4. For each Setup:
   - Clamp `setup.target_bodies` if the body count shrank.
   - Re-bind Setup WCS orientation (`SelectZAndX`, `SelectXYPlane`) and feature origin (`SelectedCadFeature`) references.
   - Re-bind every Operation's primary `op.selections` (including `OpenChain` edge healing via `TopologyGraph`) AND per-operation **`op.avoid.selections`**.
5. Candidate matching checks an exact-index fast path first, then filters matching `EntitySignatureKind` candidates by orientation alignment (**`cos_align >= 0.998`** for faces; **`cos_align >= 0.995`** for loops and edges) and scores weighted orientation, radius/area/perimeter delta, and centroid shift:
   - **Exact / High-Confidence Match:** Automatically re-bind to the new `FaceId`/`LoopId`/`EdgeId` and mark dependent operations **Dirty**.
   - **Ambiguous or Missing Match:** Mark the operation (or warn on face-anchored sketches / shared avoid regions / WCS refs) **Needs Re-pick** with a warning badge in the CAM tree while preserving all feeds, speeds, tool, heights, and linking parameters for 1-click re-binding.
6. **Scoped Multi-Model Reload (`reload_step_model_by_id`):** When reloading one model in a multi-model project, re-matching scopes strictly to `SelectionBinding` entries targeting that `model_id` (plus legacy `model_id: None` bindings when reloading the primary part model), leaving selections on all sibling models untouched.

---

## Phase 42 (Completed — p42-m2–p42-m3) — Multi-Body STEP Assemblies, `CadDocument::compose`, & Part-Local Provenance

1. **Multi-Body STEP Assembly & Rigid Placement Extraction (`crates/chip-cad/src/monstertruck_kernel.rs`):**
   - Extracts human-readable `MANIFOLD_SOLID_BREP` / `PRODUCT` / `NEXT_ASSEMBLY_USAGE_OCCURRENCE` (`NAUO`) body names and deterministic `step_entity_id: Option<u64>` occurrence keys onto `SolidBody`.
   - Walks STEP assembly graphs (`NAUO` trees) composing rigid `ITEM_DEFINED_TRANSFORMATION` frames (from `AXIS2_PLACEMENT_3D` source/target frames in canonical `f64` mm) and instantiates shared `CLOSED_SHELL` definitions independently per occurrence—preserving every body's initial relative assembly pose on import while keeping each body independently selectable and transformable.
2. **Body Extraction & Multi-Model Document Composition (`crates/chip-cad/src/compose.rs`):**
   - `CadDocument::extract_body(body_id: BodyId) -> Option<CadDocument>` isolates any single STEP `SolidBody` or `TriangleMeshBody` cleanly into a standalone `CadDocument`.
   - `CadDocument::compose(parts: &[ComposedPartInput<'_>]) -> ComposedCadDocument` deterministically merges multiple CAD models and/or individual STEP solid bodies (each keyed by `PartKey { model_id, body_index }` and transformed by its per-Setup `RigidFrame3`) into a unified Setup `CadDocument` with globally unique renumbered `BodyId`/`FaceId`/`LoopId`/`EdgeId` indices, distinct per-mesh pick sentinels (`mesh_face_sentinel_for_slot`, preventing cross-part mesh bleed-through during raycast picking and BVH filtering), and a bidirectional `ComposedCadProvenance` map (`resolve_composed_face`, `face_to_local`, `edge_to_local`, `loop_to_local`, `body_display_names`, `mesh_sentinel_to_part`).
3. **Part-Local Selection Binding & Reload Isolation:**
   - All 3D picks in a multi-part Setup resolve through `ComposedCadProvenance` back to part-local `(model_id, local_body_id, local_entity_id)` coordinates and part-local `GeometricSignature`s before Setup part transforms are applied, so repositioning any part inside a Setup never breaks its operation selections or sibling-part bindings.

---

## Phase 52 (Completed — p52-m2–p52-m4) — Pure-Rust STL/Mesh 2.5D Feature Extraction & Vertical-Wall Selection

1. **5-Stage Zero-Dependency Triangle-Mesh Feature Segmentation (`crates/chip-cad/src/mesh/{mod,features,cylinder_fit,loops}.rs`, `p52-m3`):**
   - Controlled by `MeshImportOptions::extract_features` (default `true`, with a `250,000`-triangle cap for freeform sculpted meshes) so imported STL, OBJ, and 3MF meshes of prismatic parts automatically populate canonical `CadDocument.{faces, loops, edges, render_mesh}` alongside `doc.meshes`.
   - Pipeline stages: (1) manifold half-edge graph & dihedral crease classification, (2) coplanar face-patch flood-fill detecting flat horizontal/vertical `SurfaceKind::Plane` regions, (3) 3×3 Jacobi normal-covariance axis recovery with `0.15°` cardinal snapping and Kåsa + 3-iteration Gauss-Newton circle fitting detecting internal cylindrical holes (`is_internal = true`) and external cylindrical bosses/rounded ends (`is_internal = false`), with tangent flat-wall exclusion so rounded bar ends separate cleanly from flat bar sides, (4) shared `BRepEdge` (`Line`/`CircleArc`) and `BRepLoop` extraction preserving true circular arcs on outer silhouettes, and (5) deterministic `GeometricSignature` + per-face `RenderMesh` pick geometry (`pick_triangles`).
2. **Foundational CAD/CAM Integration Invariants (`model.rs`, `transform.rs`, `compose.rs`, `selection/brep.rs`, `p52-m3`):**
   - **`build_wcs_tri_mesh` Double-Counting Guard (`crates/chip-cad/src/model.rs`):** Skips `pick_triangles` for mesh bodies already emitted via `self.meshes` so 3-axis Drop/Push-Cutter and BVH queries never double-count segmented mesh geometry.
   - **Transform Survival (`crates/chip-cad/src/transform.rs`):** Guards the raw-mesh fast path in `CadDocument::transformed` with `&& self.faces.is_empty()` so segmented planar/cylindrical faces, loops, and edges survive `ModelTransform` intact.
   - **Compose / Pattern / Mirror Preservation (`crates/chip-cad/src/compose.rs`):** Remaps segmented mesh faces, loops, edges, and `ComposedCadProvenance` (including right-handed `det = -1` mirror reflections) cleanly across `CadDocument::compose` and `extract_body` for multi-model setups and rectangular/polar/mirror patterns.
   - **Exact Silhouette Fallback (`crates/chip-cam/src/selection/brep.rs`):** Falls back to `doc.faces` filtered by `body_id` in `try_extract_exact_brep_outer_silhouette` when `doc.bodies` is empty so prismatic STL meshes preserve exact circular arcs in outer silhouettes.
3. **Single Vertical-Face Feature Extraction (`crates/chip-cam/src/selection/vertical_wall.rs`, `p52-m2`):**
   - Extends `ExtractedFeature25D` with `VerticalWall` (planar vertical walls, convex/concave vertical cylindrical walls, and vertical extruded NURBS walls) using the unchanged `GeometrySelectionItem::PlanarFace` schema, orienting `wall_curve_wcs` with air on the left (`start_outward_normal_xy`) and inferring exact selection Top/Bottom Z heights.

---

## Extended CAD Entity & Surface Topology Inspection and Measurement (`crates/chip-cad/src/{inspect_report.rs, measurement.rs}`, `p54-m1`)

1. **Canonical CAD Model & Surface Topology Report (`ProjectQuery::InspectCadModel` -> `CadModelInspectionReport`):**
   - Surfaces unit detection/applied labels, exact AABB/size/Z-range, per-body AABBs, face counts by `SurfaceKind` (`plane`, `cylinder` internal/external, `cone`, `torus`, `nurbs`), edge counts by `CurveKind` (`line`, `circle_arc`, `ellipse_arc`, `nurbs`), welded vertex count, coaxial hole summaries, and watertight/manifold/signed-volume mesh diagnostics.
   - When `include_topology: true`, attaches per-face `FaceTopologyDetail` (surface kind, area `mm²`, outward normal check, inner hole loop count, periodic surface seam closure) and optional `TopologyExpansionPreview` seeded from `expansion_seed_face` (coplanar faces, coaxial hole faces, tangent edge chains, pocket walls). Rejects unknown seed faces with `QueryError::FaceNotFound`.
2. **Unified Single-or-Pair CAD Entity Measurement (`ProjectQuery::MeasureCad` -> `CadMeasurementReport`):**
   - Resolves `CadMeasureTargetSpec::{Face, Bore, Edge, Vertex, SketchEntity, MeshPoint}` in Setup WCS into exact `f64` `MeasureSnapTarget`s across GUI, CLI, and MCP—returning single-entity dimensions (planar face Z/area/normal, linear edge length, circular edge radius/diameter/center, vertex WCS coordinates) or pair measurements (3D/XY distance, `ΔX`/`ΔY`/`ΔZ`, perpendicular gap, acute/supplementary dihedral angle, bore pitch, minimum wall thickness, and `suggested_bottom_z_wcs`). Rejects invalid targets cleanly via `QueryError::{FaceNotFound, EdgeNotFound, EntityNotFound, IncompatibleMeasurePair}`.

---

## Command-Backed CAD Model Management & Transactional Reload (`crates/chip-project/src/commands/models.rs`, `p58-m1`–`p58-m5`)

1. **Unified Multi-Model Commands (`ProjectSession::execute_with_context`):**
   - `AddModel`, `ReplacePrimaryPartModel`, `RemoveModel`, `UpdateModelMetadata`, `TransformModel`, and `ReloadModelCad` execute through `ProjectSession::execute_with_context` across Desktop GUI, CLI, and MCP with atomic Undo/Redo and deterministic `(invalidated_setup_ids, invalidated_op_ids)` reporting.
   - `AddModel` allocates collision-free `model_<n>` IDs, rejects duplicate explicit IDs prior to mutation, and propagates setup/carryover dirtying when adding `ModelRole::Part` models.
   - `RemoveModel` uniformly prunes referencing `Setup.part_placements`, `FixtureKind::ImportedModel` entries, and referencing `Setup.part_patterns` while dirtying affected setups and transitive carryover dependents (restored atomically on Undo).
   - `TransformModel` validates finite coordinates and positive scale bounds prior to mutation and propagates dirtying across referencing setups and carryover dependents; `UpdateModelMetadata` distinguishes clean no-op edits (`changed == false`) from role/unit-override changes.
2. **Strict Transactional Associative Reload (`ReloadModelCad` + `QueryContext::reload_topo`):**
   - Caller passes the reloaded `CadDocument` and `TopologyGraph` via `QueryContext::{primary_cad, reload_topo}`; the low-level `rebind_project_to_reloaded_cad` and `apply_model_transform` helpers are locked `pub(crate)` inside `chip-project`.
   - Runs candidate re-matching against a staged clone first: when `allow_needs_repick == false` and any selection requires re-picking (`needs_repick_count > 0`), `ReloadModelCad` rejects with `CommandError::ReloadNeedsRepick` and leaves `ModelEntry.{path, sha256}`, every selection binding, operation statuses, and Undo history 100% untouched.
