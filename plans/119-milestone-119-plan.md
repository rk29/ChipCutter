# Milestone 119 Implementation Plan — Bounded-Memory Chunked STEP Extraction, Complexity-Scaled Assembly Tolerance, & In-App Diagnostic Routing

## Goal

Strike a clean balance between execution speed and peak memory usage on massive multi-hundred-megabyte STEP assemblies (e.g., 400 MB / 135k-face assemblies on 32 GB machines) without forking `monstertruck`, while quieting noisy upstream console `WARN` spam and routing structured STEP load diagnostics cleanly into ChipCutter's in-app **Diagnostics & Log** panel.

---

## Scope & Ownership

- **Crates:**
  - `chip-bvh` (`crates/chip-bvh/src/mesh.rs`)
  - `chip-cad` (`crates/chip-cad/src/model.rs`, `crates/chip-cad/src/monstertruck_kernel.rs`, `crates/chip-cad/src/step_periodic/mod.rs`, `crates/chip-cad/src/step_periodic/bounded_surface.rs`, `crates/chip-cad/src/step_periodic/periodic_surface.rs`, `crates/chip-cad/src/step_periodic/unwrap_types.rs`, `crates/chip-cad/src/step_periodic/planar.rs`, `crates/chip-cad/src/picking.rs`, `crates/chip-cad/src/transform.rs`, `crates/chip-cad/src/mesh/mod.rs` — any `CadDocument` struct literal sites)
  - `chip-gui` (`crates/chip-gui/src/main.rs`, `crates/chip-gui/src/app/loader/cad_apply.rs`)
  - `specs/` (`specs/02-cad-selection.md`, `specs/10-roadmap.md`)
- **New Dependencies:** None (strictly crates.io `monstertruck 0.4.2`, no fork/patch).
- **Invariants Preserved:**
  - `unsafe_code = "deny"`, `unwrap_used = "deny"`, `expect_used = "deny"`.
  - Normal CAM parts (`<= 2,500` STEP faces — including all existing fixtures, tutorials, BDD scenarios, and golden G-code tests) use the **exact** requested `chord_tol_mm` (`0.02 mm`) with zero change in triangle count, entity IDs, or `GeometricSignature`s.
  - Exact `f64` analytic B-Rep surfaces and curves (`Plane`, `Cylinder`, `Cone`, `Torus`, `Line`, `CircleArc`) remain completely exact regardless of adaptive viewport tessellation tolerance.

---

## Proposed Changes

### 1. Streaming Face-Budgeted Parallel Shell Extraction & Early `Table` Drop (`crates/chip-cad/src/monstertruck_kernel.rs`)
- **Problem:** `sorted_shells.par_iter().collect::<Vec<ExtractedShell>>()` holds all extracted shells in RAM simultaneously while `table` (~4 GB on a 400 MB STEP file) is still live, and `merge_extracted_shells` then allocates a second full copy of all mesh arenas (~2.5× peak memory). Even a fixed 16-shell chunk can briefly spike RSS when adjacent multi-thousand-face shells land in the same chunk.
- **Change:**
  - Introduce a `ShellMergeAccumulator` holding the final `bodies`, `faces`, `loops`, `edges`, `render_mesh`, and `doc_aabb` with an `append_shell(&mut self, extracted: ExtractedShell)` method applying deterministic global ID offsets (`BodyId`, `FaceId`, `LoopId`, `EdgeId`, render vertex index offsets).
  - Partition `sorted_shells` via a deterministic face-budgeted batcher (`const MAX_BATCH_SHELLS: usize = 16; const MAX_BATCH_FACES: usize = 4_000;`, estimating shell face counts from `step_shell.cfs_faces.len()`):
    - Small shells pack up to 16 concurrently across shells, while giant `>= 4,000`-face shells run solo in their own 1-shell batch (utilizing all `rayon` cores across their own edges and faces internally) without piling multiple giant shells into RAM simultaneously.
    - Immediately `append_shell` each batch result in deterministic order and drop batch temporaries before starting the next batch.
    - For single-shell files (`sorted_shells.len() == 1`), keep the zero-copy fast path moving `ExtractedShell`'s vectors directly into `CadDocument`.
  - Immediately after the batch loop finishes, explicitly `drop(sorted_shells); drop(table);` so the STEP `Table` (~4+ GB on huge files) is freed before returning `CadDocument` (and before `CadPicker::build` + `TopologyGraph::build` allocate).

### 1b. Fast `O(N log N)` Morton-Indexed `earcut` Planar Face Tessellator (`crates/chip-cad/src/step_periodic/planar.rs`, `mod.rs`)
- **Problem:** `monstertruck-meshing`'s `cdt_trimming_tessellation` routes STEP `PLANE` faces through `spade::ConstrainedDelaunayTriangulation::legalize_edge` → `robust::incircleadapt`, which can stall for 45+ minutes on heavily perforated planar panels with 400–700+ regular-lattice cutout holes.
- **Change:**
  - Implement a pure-Rust, zero-`unsafe`, zero-new-dependency `O(N log N)` Morton Z-order indexed Mapbox `earcut` v3 planar face tessellator (`try_tessellate_planar_face`) operating directly on each plane's exact right-handed orthonormal basis `(u_axis, v_axis, +n)` and pre-meshed shared 3D shell edge polylines (`meshed_base.edges`) with exact outward-normal parity, multi-island + nested-hole classification, fast paths for simple 3-/4-vertex rings, and strict iteration bounds.
  - Partition `tessellate_step_shell` into planar, closed-NURBS, natively periodic, and curved non-periodic buckets, routing STEP `PLANE` faces through `planar.rs` in parallel via `rayon::par_iter()` whenever `step_face_count > 2,500` (100% of planar faces in large assemblies) OR `face.boundaries.len() > 8` (every perforated plate/grille regardless of file size), while preserving exact bit-for-bit parity on small normal CAM parts (`<= 2,500` faces with `<= 8` loops per planar face). Small failed planar faces (`<= 32` boundaries) fall back cleanly to compacted `robust_triangulation`; heavily perforated failed faces (`> 32` boundaries) are never routed into `spade` CDT.

### 1c. Bounded Surface Parameter Division & Out-of-Domain UV/Trim Sanitization (`crates/chip-cad/src/step_periodic/bounded_surface.rs`, `periodic_surface.rs`, `unwrap_types.rs`, `mod.rs`)
- **Problem:** `monstertruck`'s `BsplineSurface::parameter_division` uses an `8.4M`-cell budget (`1 << 23`), allowing pathological or ill-conditioned B-spline/NURBS faces to emit `362 × 16,385` (5.93M grid points) in 5.7+ seconds, while corrupted/diverged trim or Newton projection coordinates (`u_min = -1590.14` or `v_min = -3.967e16` on a `[0, 1]` B-spline) leak into `PolyBoundary` and `spade` CDT, triggering +5 GB RSS spikes and 45+ minute `robust::incircleadapt` hangs.
- **Change:**
  - Add `BoundedDivisionSurface`, `BoundedStepCurve`, and `SanitizedTrimCurve<T>` in `step_periodic/bounded_surface.rs` (zero `unsafe`, zero `unwrap`/`expect`, zero new dependencies):
    - Enforce `MAX_AXIS_DIVS = 65` (64 intervals/axis), `MAX_TOTAL_GRID_POINTS = 2_500`, `MAX_SAFE_UV_COORD = 1e6`, and `MAX_CURVE_DIVS = 2_048`.
    - Cache hard finite knot domains (`BsplineSurface`/`NurbsSurface` only—leaving infinite STEP `Plane` and unbounded `ExtrusionSurface` coordinates unclamped), sanitize `search_parameter`, `search_nearest_parameter`, `evaluate` (guarding `verified_footpoint` Newton divergence), `parameter_boundary_2d`, `exact_parameter_boundary_2d`, and `ExactTrimBoundary2D` trim curves against non-finite, astronomical (`> 1e6`), and wildly out-of-domain UV coordinates.
    - Replace unbounded `1 << 23`-cell surface divisions with `bounded_adaptive_surface_division` + `downsample_divisions_to_budget` across `BoundedDivisionSurface`, `PeriodicStepSurface`, and `UnwrappedPeriodicSurface`, while using a tight budgeted delegation (`2,048` cells) for small well-behaved B-splines (`<= 64` knots in `<= 2,500`-face parts) to guarantee 100% golden G-code byte parity alongside `< 5 ms` bounded execution on pathological faces.

### 2. Complexity-Scaled Tessellation Tolerance for Huge Assemblies (`crates/chip-cad/src/monstertruck_kernel.rs`)
- **Problem:** Inside `monstertruck-meshing` (`SURFACE_SPAN_TOLERANCE_FACTOR = 8.0`, `MAX_SURFACE_SPAN_INTERVALS = 32`), fixed `0.02 mm` chord tolerance forces every curved face larger than `5.1 mm` to densify up to a `32 × 32` CDT grid (~2,000 triangles/face). On a 135,000-face assembly (~62,000 curved faces), this produces tens of millions of triangles, exhausting RAM and stalling CDT triangulation for tens of minutes.
- **Change:**
  - Add a pure, unit-tested helper `effective_step_chord_tol_mm(requested_tol_mm: f64, step_face_count: usize) -> f64`:
    - `const ADAPTIVE_TOL_FACE_THRESHOLD: usize = 2_500;`
    - `const MAX_ADAPTIVE_CHORD_TOL_MM: f64 = 0.50;`
    - If `step_face_count <= ADAPTIVE_TOL_FACE_THRESHOLD`: return `requested_tol_mm.max(1e-3)` unchanged (**100% parity** on every normal CAM part, fixture, tutorial, and golden test).
    - If `step_face_count > ADAPTIVE_TOL_FACE_THRESHOLD`: scale smoothly with `(step_face_count as f64 / ADAPTIVE_TOL_FACE_THRESHOLD as f64).sqrt()`, e.g. `(base * (step_face_count as f64 / 2_500.0).sqrt() * 2.5).clamp(base, MAX_ADAPTIVE_CHORD_TOL_MM)` — reaching `~0.10 mm` at 10k faces, `~0.22 mm` at 50k faces, `~0.37 mm` at 135k faces, and capping at `0.50 mm` for 250k+ faces (never tightening below `requested_tol_mm`).
  - Record both `requested_chord_tol_mm` and `effective_chord_tol_mm` in `StepLoadDiagnostics` so the user is transparently informed in ChipCutter's in-app log whenever adaptive tolerance is active.

### 3. Zero-Intermediate-Copy `CadPicker::build` (`crates/chip-bvh/src/mesh.rs`, `crates/chip-cad/src/picking.rs`)
- **Problem:** `CadPicker::build` allocates a full temporary `raw_tris: Vec<([DVec3; 3], u32)>` (80 bytes/triangle) only to pass it to `TriMesh3D::from_raw_triangles_with_faces` which copies every triangle into `vertices` + `triangles` + `prim_aabbs`.
- **Change:**
  - Add `TriMesh3D::from_raw_triangles_with_faces_iter<I>(raw_tris: I) -> Self where I: IntoIterator<Item = ([DVec3; 3], u32)>` using `size_hint().0` for pre-allocation (and have `from_raw_triangles_with_faces` delegate to it so logic is never duplicated).
  - Update `CadPicker::build` in `crates/chip-cad/src/picking.rs` to stream directly from `doc.render_mesh.pick_triangles.iter().map(|tri| ([tri.v0_mm, tri.v1_mm, tri.v2_mm], tri.face_id.0))`, eliminating the entire temporary `raw_tris` vector.

### 4. Structured `StepLoadDiagnostics` & Clean Application Log Routing (`crates/chip-cad/`, `crates/chip-gui/`)
- **Structured Diagnostics (`crates/chip-cad/src/model.rs`, `monstertruck_kernel.rs`, `transform.rs`):**
  - Add `StepLoadDiagnostics` (`#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]`) with:
    - `requested_chord_tol_mm: f64`
    - `effective_chord_tol_mm: f64`
    - `total_step_faces: usize`
    - `refused_step_entities: usize` (from `table.entity_report.total()`)
    - `topology_loss_count: usize` (summed `shell_report.total_lost()` from `table.to_compressed_trimmed_shell_reported(step_shell)`)
    - `dropped_tessellation_faces: usize` (count of faces whose tessellation produced `None` or zero triangles)
  - Add `pub load_diagnostics: Option<StepLoadDiagnostics>` on `CadDocument` (populated for STEP loads, `None` for triangle meshes, preserved across `CadDocument::transformed`).
- **Quiet Console Spam & In-App Log Summary (`crates/chip-gui/src/main.rs`, `crates/chip-gui/src/app/loader/cad_apply.rs`):**
  - In `crates/chip-gui/src/main.rs`, change the default `EnvFilter` (when `RUST_LOG` is unset) from `"warn"` to `"warn,monstertruck_meshing=error,monstertruck_io=error"` so `monstertruck-meshing`'s per-face `log::warn!` lines no longer flood the terminal while developers can still enable them anytime with `RUST_LOG=monstertruck_meshing=warn`.
  - In `crates/chip-gui/src/app/loader/cad_apply.rs`, right after logging `"Loaded '<name>' ..."`, inspect `doc.load_diagnostics`:
    - If `effective_chord_tol_mm > requested_chord_tol_mm + 1e-6`, push an `INFO:` summary line to `self.logs` explaining the adaptive viewport chord tolerance applied for the large assembly (`exact f64 B-Rep analytic geometry unaffected`).
    - If `refused_step_entities > 0 || topology_loss_count > 0 || dropped_tessellation_faces > 0`, push a single concise `WARN:` summary line to `self.logs` with the exact counts (so warnings live cleanly in ChipCutter's **Diagnostics & Log** panel instead of hundreds of raw console lines).
  - *(Upstream `monstertruck-io 0.4.2` hardcoded `eprintln!` calls are intentionally left untouched without forking `monstertruck`.)*

### 5. Spec Sync (`specs/02-cad-selection.md`, `specs/10-roadmap.md`)
- Document bounded chunked shell extraction, complexity-scaled large-assembly tessellation tolerance, zero-copy `CadPicker` streaming, and `StepLoadDiagnostics` in-app log routing in `specs/02-cad-selection.md`.
- Mark **Phase 31** `(Completed — M116–M119)` in `specs/10-roadmap.md`.

---

## Verification Plan

1. **Unit & Parity Tests (`crates/chip-bvh`, `crates/chip-cad`, `crates/chip-gui`):**
   - Unit test `effective_step_chord_tol_mm` verifying exact preservation for `<= 2,500` faces, monotonic scaling for `> 2,500` faces, upper cap at `0.50 mm`, and never tightening below `requested_tol_mm`.
   - Determinism & parity test confirming chunked parallel extraction produces bit-for-bit identical output to single-threaded extraction across multi-shell fixtures (`> SHELL_BATCH_SIZE` shells, e.g. 40 shells).
   - Unit test verifying `TriMesh3D::from_raw_triangles_with_faces_iter` matches `from_raw_triangles_with_faces` identically.
   - Unit test verifying `StepLoadDiagnostics` propagates through `CadDocument::transformed` and logs concise `INFO`/`WARN` summaries in `ChipCutterApp::apply_loaded_cad_payload`.
2. **Controlled Real-World Verification on `/workspace/models/siboor-trident.step`:**
   - Run a single, isolated, strictly bounded (`timeout 300s`, 20 GB RSS watchdog, zero concurrent work) `chipcutter inspect /workspace/models/siboor-trident.step` check to measure peak RSS and load time vs the previous `17.5+ GB / >45 min stall` baseline!
3. **Full Workspace Release Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
   - `WGPU_BACKEND=vulkan cargo test --release --locked --workspace`
   - `cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported`
