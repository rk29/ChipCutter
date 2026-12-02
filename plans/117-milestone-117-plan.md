# Milestone 117 Implementation Plan — Periodic Tessellation Pre-Filtering & Parallel Multi-Shell STEP Pipeline

## Goal

Eliminate redundant periodic UV boundary projections on ordinary planar-capped analytic cylinders/cones, stop cloning and re-tessellating unused shell edges across periodic sub-buckets, and parallelize per-shell STEP conversion, edge trimming, tessellation, and extraction across CPU cores with `rayon`—while guaranteeing 100% deterministic `BodyId` / `FaceId` / `LoopId` / `EdgeId` numbering and adding lightweight `tracing::debug!` stage timings.

---

## Scope & Ownership

- **Crates:** `chip-cad` (`crates/chip-cad/Cargo.toml`, `crates/chip-cad/src/monstertruck_kernel.rs`, `crates/chip-cad/src/step_periodic/mod.rs`, `crates/chip-cad/src/step_periodic/unwrap_chart.rs`, `crates/chip-cad/src/step_periodic/edge_trim.rs`).
- **Workspace Dependencies Added to `chip-cad`:** `rayon.workspace = true`, `tracing.workspace = true` (both already in root `[workspace.dependencies]`; zero new third-party crates).
- **Invariants Preserved:**
  - `CadKernel` trait boundary unchanged; `chip-cad` remains 100% UI-agnostic.
  - Deterministic IDs, triangle/edge ordering, and `GeometricSignature`s regardless of worker thread count or scheduling.
  - All existing `step_periodic::tests` (helical sweeps, seam-split cylinders, cylindrical faces with interior cutouts, non-planar 360° ends, closed NURBS faces) continue passing without regression.

---

## Proposed Changes

### 1. Fast 3D Pre-Filter Before Periodic UV Projection (`crates/chip-cad/src/step_periodic/unwrap_chart.rs`)
- **Problem:** `try_tessellate_unwrapped_periodic_face` is only needed when a periodic face has **either** `> 2` boundary loops (interior cutout holes) **or** a non-planar 360° end loop (e.g., scalloped/angled trim on a cylinder or helical sweep). Currently, for every ordinary 2-loop planar-capped cylinder (the vast majority of cylindrical faces in mechanical CAD), it projects *every* 3D polyline vertex onto the surface via `search_parameter` / `search_nearest_parameter` (`trials = 100`) only to return `None` at line 107—forcing `periodic_shell.robust_triangulation` to project all of those boundary loops a second time.
- **Change:**
  - Add a fast `needs_unwrapped_chart_precheck` guard for `boundaries.len() == 2` on analytic `Surface::ElementarySurface(CylindricalSurface | ConicalSurface)` (and `RevolutionSurface` where an axis vector is available):
    - Extract the surface's unit axis vector `axis`.
    - For each of the 2 wires, inspect its pre-meshed 3D polyline points (`shared_edges[eu.index]`) and compute `min`/`max` of `pt.dot(axis)`.
    - If **both** wires lie in constant-axial planes (`max_z - min_z <= 1e-5` in file units), the face has no interior holes and no non-planar end—return `None` immediately before running a single UV projection!
  - For all other surfaces (`boundaries.len() > 2`, non-planar 3D axial bounds, or general NURBS/sweep surfaces), keep the exact existing unwrap path intact.

### 2. Parallel Periodic Bucket & Edge-Scoped Sub-Shells (`crates/chip-cad/src/step_periodic/mod.rs`)
- **Parallel unwrap pass:**
  - In `tessellate_periodic_bucket`, execute `try_tessellate_unwrapped_periodic_face` in parallel across the bucket via `rayon::par_iter()` (note: when called inside a cross-shell `par_iter`, Rayon's work-stealing pool naturally balances nested parallelism without thread oversubscription).
- **Scoped edge tables per sub-shell:**
  - Currently `non_periodic_shell`, `periodic_shell`, and `fallback_shell` each clone the **entire** shell's `vertices` and `edges` vectors—causing `robust_triangulation` to re-tessellate every edge in the shell up to 3× even when a bucket only touches a small subset of faces.
  - Add a small `compact_shell_for_faces` helper that remaps `CompressedEdgeIndex` / `CompressedEdgeUse` indices onto only the edges (and vertices) referenced by the faces in `periodic_shell` or `fallback_shell`, then maps the resulting faces back to `ordered_faces[face_idx]` (preserving original `boundaries` edge indices on the returned `CompressedFace`!).
  - In `non_periodic_shell`, keep all shell edges so every edge in the shell is tessellated **exactly once** to produce `meshed_base.edges` and `shared_periodic_edges`.
  - When `remaining_faces` in a periodic bucket uses `PeriodicStepCurve::PreMeshed`, scoping to only referenced edges eliminates redundant cloning and `PolylineCurve::from_curve` passes over unrelated non-periodic edges.

### 3. Parallel Multi-Shell STEP Pipeline (`crates/chip-cad/src/monstertruck_kernel.rs`)
- **Design:**
  - `Table::from_step_bytes` + `sanitize_step_axis2_placements(&mut table)` runs once at the start. Afterward, `&table` is immutable and `Sync`.
  - Extract the per-shell body of `load_step_bytes` into a pure helper:
    ```rust
    fn extract_single_shell(
        body_idx: usize,
        step_shell_id: u64,
        step_shell: &ShellHolder,
        table: &Table,
        unit_scale: f64,
        tol_file_units: f64,
    ) -> Result<ExtractedShell, CadError>
    ```
  - `ExtractedShell` holds local-indexed `edges`, `faces`, `loops`, `render_vertices`, `render_indices`, `pick_triangles`, `edge_polylines`, `body_aabb`, and `step_shell_id`.
  - Also parallelize `trim_bounded_step_edges` internally via `rayon::par_iter_mut()` when a single shell has many edges (e.g., `trimmed.edges.len() >= 64`), so both **single-shell complex parts** and **multi-shell assemblies** scale across cores!
  - Execute `sorted_shells.par_iter().enumerate().map(...)` (collecting `Result<Vec<ExtractedShell>, CadError>` in original `sorted_shells` order—Rayon's indexed `par_iter().collect()` preserves deterministic order!).
  - Perform a fast, linear sequential merge pass that pre-allocates `bodies`, `faces`, `loops`, `edges`, and `render_mesh` with exact summed capacities, then copies each `ExtractedShell` applying deterministic global offsets (`base_edge_offset`, `base_face_offset`, `base_loop_offset`, `base_vert_offset`, and `body_id` / `face_id` / `edge_id` renumbering).

### 4. Lightweight Stage-Timing Diagnostics (`tracing::debug!`)
- Instrument `MonstertruckKernel::load_step_bytes` with `std::time::Instant` + `tracing::debug!` reporting elapsed milliseconds and counts for:
  - `parse_step_bytes` (shell/face/edge counts)
  - `sanitize_axis2_placements`
  - `extract_shells_parallel`
  - `merge_cad_document` (final body/face/edge/triangle counts)
- Zero runtime cost when `debug` tracing is disabled; enables instant profiling of any user STEP file via `RUST_LOG=chip_cad=debug chipcutter inspect <file.step>`.

---

## Verification Plan

1. **Determinism & Exact Output Parity Tests (`crates/chip-cad/tests/`):**
   - Run `MonstertruckKernel.load_step_bytes` across multi-shell fixtures (`chip-fixtures`, synthetic multi-body STEP with mixed planar/cylindrical/periodic/NURBS shells) in repeated loops and assert **bit-for-bit identical** `BodyId`, `FaceId`, `LoopId`, `EdgeId`, `GeometricSignature`, `render_mesh.vertices`, `render_mesh.indices`, and `aabb_mm`.
   - Assert exact parity between parallel multi-shell extraction and a single-threaded reference pass (e.g., `rayon::ThreadPoolBuilder::new().num_threads(1)` vs default pool).
2. **Periodic Regression Suite:**
   - Run all `step_periodic::tests` covering seam-split cylinders, helical sweeps, cylinders with interior cutout holes, non-planar 360° caps, and closed NURBS faces; verify zero dropped/inverted faces and watertight stitching.
   - Add a unit test verifying the 3D planar-cap pre-filter returns `None` for a standard planar-capped cylinder while still unwrapping a cylinder with an interior hole and a cylinder with a slanted/non-planar end.
3. **Full Regression Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cad -p chip-cam -p chip-project -p chip-cli`
   - Confirm `RUST_LOG=chip_cad=debug` emits clean structured stage timings on `chipcutter inspect`.
