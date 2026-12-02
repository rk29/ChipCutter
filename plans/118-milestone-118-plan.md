# Milestone 118 Implementation Plan — Parallel BVH / Picker Construction, GUI Loader Concurrency, & Phase 31 Verification

## Goal

Parallelize `FlatBvh::build`, `CadPicker::build`, and `chip-gui`'s post-load indexing pipeline, eliminate redundant STEP reloads and synchronous UI-thread fixture disk reads, synchronize `specs/02-cad-selection.md` and `specs/10-roadmap.md`, and pass the full workspace, 3-driver BDD, and golden G-code verification gate for Phase 31.

---

## Scope & Ownership

- **Crates:**
  - `chip-bvh` (`crates/chip-bvh/src/bvh.rs`)
  - `chip-cad` (`crates/chip-cad/src/picking.rs`)
  - `chip-gui` (`crates/chip-gui/src/app/loader/mod.rs`, `crates/chip-gui/src/app/headless_api/io.rs`, `crates/chip-gui/src/app/mod.rs`)
  - `specs/` (`specs/02-cad-selection.md`, `specs/10-roadmap.md`)
- **New Dependencies:** None (`chip-bvh` already depends on `rayon`; `chip-cad` gains `rayon` in M117).
- **Invariants Preserved:**
  - `unsafe_code = "deny"` across the entire workspace (zero `unsafe` in parallel BVH construction).
  - Deterministic BVH node layout, raycast hits, closest-point hits, and GPU storage-buffer layouts (`FlatBvhNode`, `GpuTriangle`).
  - Non-blocking `egui` UI thread invariant (`AGENTS.md` Invariant #6).

---

## Proposed Changes

### 1. Parallel Upper-Level `FlatBvh::build` (`crates/chip-bvh/src/bvh.rs`)
- **Problem:** `FlatBvh::build` recursively partitions and appends into a single `&mut Vec<FlatBvhNode>` on one thread, which becomes noticeable when building triangle + segment BVHs for models with 500k–5M+ triangles.
- **Change:**
  - Define a safe parallel threshold `const PARALLEL_BUILD_THRESHOLD: usize = 4096;`.
  - Add `build_parallel(...) -> Vec<FlatBvhNode>` for partitions with `count >= PARALLEL_BUILD_THRESHOLD`:
    1. Compute the node AABB, centroid AABB, SAH split axis/bin, and partition `prim_indices_slice: &mut [u32]` in place (identical logic to `build_recursive`, factored into a shared `compute_sah_split_and_partition` helper so serial and parallel paths cannot drift!).
    2. Split `prim_indices_slice.split_at_mut(left_count)` into two disjoint mutable slices (100% safe Rust).
    3. Run `rayon::join` to build `left_nodes: Vec<FlatBvhNode>` (for `global_start .. global_start + left_count`) and `right_nodes: Vec<FlatBvhNode>` (for `global_start + left_count .. global_end`).
       - Each subtree builds into its own local `Vec<FlatBvhNode>` rooted at local index `0` (switching cleanly to `build_recursive` once `count < PARALLEL_BUILD_THRESHOLD`).
    4. Assemble the parent `Vec<FlatBvhNode>` deterministically with `FlatBvh`'s contiguous-sibling invariant (`left = parent.left_or_first`, `right = left + 1`):
       - Place `[root, left_root, right_root, left_children..., right_children...]`:
         - Root at index `0` has `left_or_first = 1` (children at `1` and `2`).
         - Left root goes at index `1`; its remaining `left_nodes[1..]` are appended starting at `left_child_base = 3`, shifting every internal node (`tri_count == 0`) inside `left_nodes` by `left_child_base - 1` (`+2`).
         - Right root goes at index `2`; its remaining `right_nodes[1..]` are appended starting at `right_child_base = 3 + (left_nodes.len() - 1)`, shifting every internal node inside `right_nodes` by `right_child_base - 1`.
         - Leaf nodes (`tri_count > 0`) already store exact global `start` indices into `prim_indices`, so they require zero adjustment!
  - Verify `FlatBvhNode::is_leaf()`, `traverse_ray_closest`, `traverse_ray_inflated`, `query_aabb_into`, `query_xy_circle_into`, and `TriMesh3D::gpu_triangles` remain 100% invariant and produce identical query results to the serial builder.

### 2. Parallel `CadPicker::build` (`crates/chip-cad/src/picking.rs`)
- **Change:**
  - Build `TriMesh3D::from_raw_triangles_with_faces(&raw_tris)` and `SegmentBvh::build(segments)` concurrently using `rayon::join` (also constructing `raw_tris` and `segments` inside their respective branches so allocations don't serialize).

### 3. GUI Load Concurrency & Redundant-Load Elimination (`crates/chip-gui/`)
- **`parse_model_bytes_job` (`crates/chip-gui/src/app/loader/mod.rs`):**
  - Run `compute_sha256_hex(&raw_step_bytes)` concurrently with `load_model_bytes_cad_doc(&name, &raw_step_bytes, unit_override)` via `rayon::join` (on a 100–400 MB STEP file, SHA-256 hashing is completely hidden behind STEP loading).
  - Once `doc` is ready, build `CadPicker::build(&doc)` and `TopologyGraph::build(&doc)` concurrently via `rayon::join`.
  - Log total + post-load (`picker + topo`) timing via `tracing::debug!`.
- **Eliminate duplicate STEP parse in `headless_api/io.rs` (lines 190–196):**
  - Currently calls `load_model_entry_cad_doc_transformed(&disk_path, ...)` AND immediately calls `load_model_entry_cad_doc(&disk_path, ...)` again on the same file.
  - Fix: load `raw_doc = Arc::new(chip_cad::load_model_entry_cad_doc(&disk_path, entry.unit_override)?)` once, then compute `let doc = if xf.is_identity() { raw_doc.as_ref().clone() } else { raw_doc.transformed(&xf) };`.
- **Eliminate duplicate disk read on fixture model import (`crates/chip-gui/src/app/mod.rs`, lines 1471–1496):**
  - Currently calls `std::fs::read(&path)` for SHA-256 and then `load_model_entry_cad_doc_transformed(&path, ...)` which reads the entire file from disk a second time.
  - Fix: pass the already-read `&bytes` directly into `load_model_bytes_cad_doc(source_name, &bytes, None)` (and compute `compute_sha256_hex(&bytes)` in parallel via `rayon::join`), eliminating the duplicate disk read immediately while keeping fixture state updates atomic. *(Note: if async background fixture import is desired later, keep this change minimal and strictly non-breaking for existing fixture import UX/tests.)*

### 4. Specification Sync (`specs/02-cad-selection.md`, `specs/10-roadmap.md`)
- Update `specs/02-cad-selection.md` to document:
  - Parallel deterministic multi-shell STEP extraction and periodic pre-filtering in `MonstertruckKernel`.
  - `O(V)` spatial-grid vertex welding in `TopologyGraph::build`.
  - Parallel `FlatBvh::build`, `CadPicker::build`, and concurrent SHA-256 + indexing in `chip-gui`.
- Update `specs/10-roadmap.md` to mark Phase 31 (`M116–M118`) Completed once verified.

---

## Verification Plan

1. **BVH Equivalence & Stress Tests (`crates/chip-bvh/`):**
   - Add a unit test comparing serial `build_recursive` vs parallel `FlatBvh::build` on `20,000+` triangles/segments, verifying identical raycast hits, closest-point distances, AABB queries, and valid contiguous sibling indices across every internal node.
   - Run `chip-bvh` tests under default and 1-thread Rayon pools to verify determinism.
2. **GUI & Headless Loader Tests (`crates/chip-gui/`):**
   - Verify `parse_model_bytes_job`, `headless_api/io.rs` transform reload, and fixture import pass all existing headless unit and BDD tests.
3. **Full Phase 31 Release Gate:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo clippy --locked -p chip-gui --no-default-features --features flatpak-portal --all-targets -- -D warnings`
   - `cargo deny check` & `cargo deny --no-default-features --features chip-gui/flatpak-portal check`
   - `cargo test --locked -p chip-cli --bin chipcutter` (Windows `768 KiB` debug stack guard)
   - `WGPU_BACKEND=vulkan cargo test --locked --workspace` (all 19 crates + byte-for-byte golden G-code regression parity)
   - `CHIP_BDD_DRIVER=all CHIP_BDD_SEEDS=3 cargo test --release --locked -p chip-bdd --test behavior_scenarios`
   - `cargo run --release --locked -p chip-bdd --bin bdd-report -- --driver all --fail-on-unsupported` (`0` Not Yet Supported across `in-process`, `cli`, and `gui`).
