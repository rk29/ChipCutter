[Phase 52 Overview](000-overview.md) | [Roadmap](../../specs/10-roadmap.md)

# Milestone p52-m3 — STL / Mesh 2.5D Feature Extraction Core & CAD/CAM Invariants

**Wave:** 1 *(Parallel Worktree — 100% disjoint from `p52-m1` and `p52-m2`; sole owner of `selection/brep.rs`)*
**Branch / Worktree:** `phase-52-m3` / `../ChipCutter-wt-p52-m3`

---

## 1. Goal

Add a pure-Rust, zero-dependency 2.5D feature segmentation pipeline for imported triangle meshes (STL/OBJ/3MF) in `chip-cad` that populates canonical `CadDocument.{faces, loops, edges, render_mesh.pick_triangles, render_mesh.edge_polylines}`—automatically unlocking `CadPicker`, `TopologyGraph`, `measurement.rs`, `rematch.rs`, and every 2.5D CAM strategy (`Facing`, `Pocket2D`, `Contour2D`, `DrillBore`, `ChamferTrace`, `ThreadMill`) without duplicating strategy code—and fix the four core CAD/CAM integration invariants required for segmented meshes to survive simulation, transforms, patterns, mirrors, and outer-silhouette extraction cleanly.

---

## 2. Scope & Ownership

- **Crates & Files Owned:**
  - `crates/chip-cad/src/mesh/mod.rs` (`550` LOC):
    - Add `pub extract_features: bool` to `MeshImportOptions` (default `true` via `#[serde(default = "default_true")]`).
    - Enforce a safe triangle cap (`MAX_FEATURE_EXTRACT_TRIANGLES = 250_000`) so dense organic sculpts bypass segmentation cleanly without import lag and remain fast 3D meshes.
    - Invoke the 5-stage segmentation pipeline on imported meshes when `extract_features && tri_count <= MAX_FEATURE_EXTRACT_TRIANGLES`.
  - `crates/chip-cad/src/mesh/features.rs` *(NEW)* — **5-Stage Pure-Rust Feature Segmentation Pipeline:**
    1. **Stage 1 — Manifold Half-Edge Adjacency:** Quantize/weld duplicate STL vertices cleanly, build deterministic triangle-to-triangle half-edge adjacency, compute per-triangle area-weighted normals and dihedral angles.
    2. **Stage 2 — Strict Coplanar Patch Growing:** Region-grow coplanar triangle patches under strict tolerances (`1.5°` normal deviation, `0.02 mm` plane distance) to form atomic planar facets without bleeding across gentle cylinder facets.
    3. **Stage 3 — Cylindrical Hole & Boss Detection (BEFORE Finalizing Planar Faces):** Delegate to `cylinder_fit.rs` to cluster smooth-adjacent strips (`[1.5°, 38°]` dihedral band) into analytic cylindrical faces—distinguishing internal bores (`is_internal = true`) from external bosses/rounded ends (`is_internal = false`) and excluding adjacent tangent flat walls so flat sides of a rounded bar stay planar!
    4. **Stage 4 — Planar & Freeform Face Finalization:** Finalize remaining coplanar patches (`area >= 0.25 mm²` or sharp-crease bounded) as `SurfaceKind::Plane` and leftover curved/organic clusters as `SurfaceKind::OtherNurbs` with deterministic topological ordering (sorted by stable centroid/normal/area signature so `FaceId`s are 100% deterministic across runs and platforms).
    5. **Stage 5 — Topological Loops, Edges, Signatures, & Render Pick Geometry:** Delegate to `loops.rs` to construct shared `BRepEdge`s, directed `BRepLoop`s, `GeometricSignature`s, and per-face `RenderMesh.pick_triangles` + `edge_polylines`.
  - `crates/chip-cad/src/mesh/cylinder_fit.rs` *(NEW)*:
    - Smooth-adjacent patch clustering in the `[1.5°, 38°]` dihedral range.
    - Pure-Rust 3×3 symmetric Jacobi eigendecomposition on the area-weighted normal-covariance matrix to refine the cylinder axis direction (smallest-eigenvalue eigenvector).
    - Snap nearly-aligned axes to cardinal axes (`±X`, `±Y`, `±Z`) within `0.15°`.
    - Kåsa algebraic circle initialization followed by 3 iterations of Gauss-Newton nonlinear refinement on projected 2D vertices to recover exact `(center_2d, radius)` and axial span `[z_min, z_max]`.
    - **Tangent flat-wall exclusion:** Reject/split flat planar strips attached tangentially along cylinder generators so a rounded-end bar cleanly separates into two flat side planes + one `180°` convex vertical cylindrical end face (essential for `p52-m2` + `p52-m4` synergy!).
    - Classify `is_internal` by comparing triangle outward normals against radial vectors from the fitted axis.
  - `crates/chip-cad/src/mesh/loops.rs` *(NEW)*:
    - Extract boundary chains between distinct `FaceId`s into shared topological `BRepEdge`s classified as analytic `CurveKind::Line`, analytic `CurveKind::CircleArc` (when bordering a cylindrical face or fitting a circle within chord tolerance), or RDP-simplified `CurveKind::OtherNurbs`.
    - Orient outer boundaries (`outer_loop`) and inner hole boundaries (`inner_loops`) deterministically around each face normal.
    - Populate `GeometricSignature`s (enabling associative reload re-matching) and per-face `RenderMesh.pick_triangles` + `edge_polylines` with matching `body_id` / `face_id` / `edge_id`.
  - **4 Critical CAD/CAM Integration Invariants:**
    1. `crates/chip-cad/src/model.rs` (`697` LOC — line `679`, `build_wcs_tri_mesh`): Skip `render_mesh.pick_triangles` whose `body_id` matches an already-emitted `self.meshes` entry so 3-axis Drop-Cutter / Push-Cutter and BVH builders never double-count triangles on segmented meshes!
    2. `crates/chip-cad/src/transform.rs` (`1,245` LOC — line `626`, `CadDocument::transformed`): Guard the raw-mesh fast path with `&& self.faces.is_empty()` so segmented mesh `faces`, `loops`, `edges`, `pick_triangles`, and `GeometricSignature`s are transformed faithfully by `ModelTransform` instead of being dropped!
    3. `crates/chip-cad/src/compose.rs` (`1,359` LOC — lines `613` & `1042`): Preserve and remap segmented mesh `faces`, `loops`, `edges`, `body_id`, and `PartKey` provenance (including right-handed reflection on mirrored placements) across multi-model, patterned, and mirrored Setups!
    4. `crates/chip-cam/src/selection/brep.rs` (`2,063` LOC — line `1302`, `try_extract_exact_brep_outer_silhouette`): Fall back to scanning `doc.faces` filtered by `body_id` when `doc.bodies` is empty so prismatic segmented STLs yield exact arc-preserving outer silhouettes rather than tessellated hull approximations!
  - `crates/chip-cad/tests/mesh_25d_features.rs` *(NEW)*:
    - Synthetic watertight STL generators (prismatic block with stepped pocket floor + internal through-hole + external cylindrical boss; rounded-end bar with tangent flat sides; oversized `> 250k` cap bypass check).
    - Assert exact detected planar Z heights, internal vs. external cylinder classification (`|D_meas - D_true| <= 0.05 mm`), tangent flat-wall separation on the rounded bar, zero triangle double-counting in `build_wcs_tri_mesh`, and full feature preservation across `ModelTransform` rotation/translation/scaling and `CadDocument::compose` multi-instance patterning & mirroring.

- **Incoming `@ignore` Scenarios Prepared (completed in `p52-m4`, untagged in `p52-m5`):**
  - [`behavior/cad/mesh_25d_feature_extraction.feature`](../../behavior/cad/mesh_25d_feature_extraction.feature) (`7` expanded scenarios)
- **New Dependencies:** None (`0` new external crates).

---

## 3. Verification Commands

```bash
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cad -p chip-cam --lib -- --test-threads=4
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo test --locked -p chip-cad --test mesh_25d_features
CARGO_TARGET_DIR=/workspace/cargo-target-cache cargo clippy --locked --workspace --all-targets -- -D warnings
wc -l crates/chip-cad/src/mesh/*.rs crates/chip-cad/src/{model,transform,compose}.rs crates/chip-cam/src/selection/brep.rs
```
