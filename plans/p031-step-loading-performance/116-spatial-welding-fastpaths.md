# Milestone 116 Implementation Plan — `O(V)` Spatial Vertex Welding, Analytic Fast Paths, & Zero-Clone Extraction

## Goal

Eliminate quadratic (`O(V²)`) vertex welding in `TopologyGraph::build`, redundant `PolygonMesh` clones, expensive fallback curve/surface fitting on explicit analytic STEP primitives, and wasteful open-NURBS / curve-trimming evaluations in `chip-cad`—all while preserving 100% deterministic entity IDs, exact `f64` millimeter geometry, and identical classification / `GeometricSignature` outputs.

---

## Scope & Ownership

- **Crate:** `chip-cad` (`crates/chip-cad/src/topology.rs`, `crates/chip-cad/src/monstertruck_kernel.rs`, `crates/chip-cad/src/step_periodic/periodic_surface.rs`, `crates/chip-cad/src/step_periodic/edge_trim.rs`).
- **New Dependencies:** None.
- **Invariants Preserved:**
  - `unsafe_code = "deny"`, `unwrap_used = "deny"`, `expect_used = "deny"`.
  - Canonical `f64` millimeter coordinates and exact `ANALYTIC_CLASSIFY_TOL_MM` / `COINCIDENCE_TOL_MM` tolerances.
  - Zero behavior change on all existing STEP fixtures, associative reload signatures, and golden G-code tests.

---

## Proposed Changes

### 1. `O(V)` Spatial Hash Grid for Vertex Welding (`crates/chip-cad/src/topology.rs`)
- **Problem:** `TopologyGraph::build` calls `weld_vertex` twice per edge, and `weld_vertex` linearly scans `vertices_mm.iter().enumerate()` (`O(E × V)` / `O(V²)`). On large assemblies with 100k+ edges, vertex welding alone dominates load time.
- **Change:**
  - Introduce a local `VertexSpatialGrid` helper (`HashMap<(i64, i64, i64), Vec<u32>>`) with `cell_size = COINCIDENCE_TOL_MM * 2.5` (`inv_cell = 1.0 / cell_size`).
  - Quantize incoming `pt: DVec3` via `(pt.x * inv_cell).floor() as i64` (guarded with `is_finite()` / clamping to avoid `NaN`/overflow) and inspect the `3×3×3` cell neighborhood `(cx-1..=cx+1, cy-1..=cy+1, cz-1..=cz+1)`.
  - Among all neighbor candidates within `distance_squared <= weld_tol²`, pick the **lowest `VertexId`** to guarantee 100% deterministic parity with the previous first-match linear scan even when multiple vertices sit near a cell boundary.
  - Pre-size `vertices_mm` and `vertex_edges` heuristically (`doc.edges.len()`) to cut reallocations.
- **Complexity:** Drops `TopologyGraph::build` from `O(V²)` to `O(E)`.

### 2. Explicit Analytic Fast Paths in Curve & Surface Classification (`crates/chip-cad/src/monstertruck_kernel.rs`)
- **Curves (`classify_curve_3d`):**
  - Currently evaluates `curve.subs(t)` 17 times on *every* edge, including explicit `Curve3D::Line` and `Curve3D::Conic` primitives.
  - Add fast paths at the top of `classify_curve_3d`:
    - `Curve3D::Line(line)`: read endpoints directly (`line.0 * unit_scale`, `line.1 * unit_scale`); if chord length `> COINCIDENCE_TOL_MM`, return `CurveKind::Line { start_mm, end_mm }` immediately with **0** parametric evaluations.
    - `Curve3D::Conic(Conic3D::Ellipse(e))`: check whether major/minor axes of `e.transform()` have equal length within `ANALYTIC_CLASSIFY_TOL_MM` (a STEP `CIRCLE` is represented as an equal-axis `Ellipse` in `monstertruck-io`); if circular, compute `center_mm`, `radius_mm`, oriented `normal`, `start_mm`, `end_mm`, and `is_full_circle` directly without 17-point sampling + circumcircle fitting; otherwise fall through or return `CurveKind::OtherNurbs` cleanly. (Preserve exact `oriented_normal` convention `(p_a - center) × (p_b - center)` so `GeometricSignature` normals stay identical.)
    - Keep the 17-point analytic recognizer for `BsplineCurve`, `NurbsCurve`, `SurfaceCurve`, `IntersectionCurve`, `ParameterCurve`, and `Polyline` so rational-NURBS lines/arcs continue to be recognized identically.
- **Surfaces (`classify_surface`):**
  - Currently matches `ElementarySurface::Plane` first, then runs `is_planar` and the `O(48²)` double-loop `try_fit_cylinder(samples)` **before** checking explicit `CylindricalSurface`, `ConicalSurface`, and `ToroidalSurface` tags.
  - Reorder `classify_surface` so explicit STEP `ElementarySurface` variants (`Plane`, `CylindricalSurface`, `ConicalSurface`, `ToroidalSurface`) are matched **first**:
    - For `CylindricalSurface`: extract `axis_origin_mm`, canonicalized `axis_dir`, `radius_mm`, and `is_internal` directly in `O(1)` using the exact logic already in lines 500–525, falling back to `try_fit_cylinder(samples)` only if the explicit transform/radius check fails (e.g., degenerate placement).
    - For `ConicalSurface` and `ToroidalSurface`: return directly in `O(1)` without running `is_planar` or `try_fit_cylinder`.
    - Reserve sample-based `is_planar` + `try_fit_cylinder` strictly for non-elementary surfaces (`BsplineSurface`, `NurbsSurface`, `ExtrudedCurve`, `RevolutedCurve`, etc.).

### 3. Zero-Clone `PolygonMesh` Extraction (`crates/chip-cad/src/monstertruck_kernel.rs`)
- **Problem:** Line 130 clones every face's `PolygonMesh` (`meshed.faces.get(local_f_idx).map(|f| f.surface.clone())`) even though `meshed` is dropped at the end of the shell loop.
- **Change:**
  - Consume `meshed.faces` by value (`let mut meshed_faces = meshed.faces.into_iter();` zipped with `trimmed.faces.iter().enumerate()`), taking ownership of `Option<PolygonMesh>` with zero heap clones.
  - Pre-allocate `face_vert_map` with `positions.len()` and reserve `render_mesh` vectors per shell based on summed triangle/vertex counts.

### 4. Fast Early-Out in `is_axis_closed` (`crates/chip-cad/src/step_periodic/periodic_surface.rs`)
- **Problem:** `is_axis_closed` evaluates `17 × 5 = 85` points along U and `85` along V (`170` NURBS evaluations per B-spline/NURBS face) with no early exit, even though 99% of freeform faces are open at the very first sample (`i = 0`).
- **Change:**
  - Add a quick two-pass probe in `is_axis_closed`:
    1. First probe 3 anchor lines (`s = 0.0, 0.5, 1.0`, evaluating endpoints `p0`, `p1` and midpoint `p_mid`). If on any anchor line `p0.distance(p1)` exceeds a conservative upper bound relative to the observed span (and all 3 anchors fail or any seam gap exceeds `(1e-4 * max_diam_est).max(1e-5)` once a non-degenerate span is seen—or more safely, check seam gap against an upper bound on surface extent, e.g., evaluate the 3 anchors first to get `diam_bound`, then reject immediately if `max_gap > (1e-4 * diam_bound * 4.0).max(1e-4)` or keep exact full-loop verification only for candidates that pass the 3-anchor check!).
    2. Even cleaner & 100% exact: for `Surface::BsplineSurface` / `Surface::NurbsSurface`, first test `s = 0.0, 0.5, 1.0`: if all three have `gap > (1e-4 * max_diam_so_far).max(1e-5)` — wait, because a surface could be wider elsewhere along the orthogonal axis, compute `max_diameter` across `s = 0.0, 0.5, 1.0` AND check whether the first/last control-point rows/columns of the B-spline/NURBS control net already exceed tolerance (if `monstertruck`'s `control_points()` accessor is public) OR simply compute `p0` and `p1` first at `s = 0.0, 0.5, 1.0`: if `p0 == p1` within tolerance at all 3 probes, run the full 17-sample verification; if `gap` is clearly non-zero compared to the control-point bounding-box diagonal (or > `1e-3 * bbox_diag`), bail out in `O(1)`!
  - Check exact public API of `BsplineSurface`/`NurbsSurface` during implementation; using the control-point grid (`control_points()`) gives an exact convex-hull diameter bound in nanoseconds, making early-out 100% mathematically sound with zero false negatives.

### 5. Faster Curve-Trim Refinement (`crates/chip-cad/src/step_periodic/edge_trim.rs`)
- **Problem:** `refine_curve_param` unconditionally runs 32 golden-section iterations after Gauss-Newton even when Newton already converged to `< 1e-12` distance, and `find_closest_curve_param` refines all 4 seeds even when the first seed already hits exact `d2 <= (match_tol * 0.1)²`.
- **Change:**
  - Pass `early_accept_d2` (`(match_tol * 0.25).powi(2)`) into `find_closest_curve_param`:
    - Skip golden-section polish in `refine_curve_param` when Gauss-Newton already achieved `d2 <= early_accept_d2`.
    - Break out of the 4-seed loop as soon as a seed achieves `best_d2 <= early_accept_d2`.

---

## Verification Plan

1. **Exact Parity Tests (`crates/chip-cad/tests/`):**
   - Snapshot-compare `CadDocument` summaries (body/face/loop/edge counts, every `SurfaceKind` & `CurveKind`, every `GeometricSignature`, total triangle/vertex counts) before and after M116 on all `chip-fixtures` STEP models and `step_periodic::tests`.
   - Verify `TopologyGraph::build` produces identical vertex counts, welded positions, and edge endpoint mappings as a brute-force reference oracle on randomized point clouds including points straddling spatial-grid cell boundaries.
2. **Scaling Unit Test (`crates/chip-cad/src/topology.rs`):**
   - Add a deterministic synthetic `TopologyGraph::build` benchmark/test with `50,000` edges verifying linear-time completion (`< 250 ms` in release, `< 1 s` in debug) and exact vertex welding count.
3. **Full Regression Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cad -p chip-cam -p chip-project -p chip-cli`
   - Verify all golden G-code tests pass byte-for-byte.
