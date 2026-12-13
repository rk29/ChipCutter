# Milestone p42-m2 Implementation Plan — Multi-Model & Multi-Body STEP Core Kernel, Persistence, & Simulation

## Goal

Build the UI-agnostic core geometry, CAM, project persistence, volumetric stock, and simulation foundation for **Multi-Model Projects & Multi-Body STEP Part Placement** with `100%` backward compatibility for existing `schema_version = 1 / 2 / 3` single-model projects. Encapsulate STEP `NAUO` / `ITEM_DEFINED_TRANSFORMATION` assembly extraction and deterministic multi-part `CadDocument` composition inside `chip-cad`, introduce per-setup `SetupPartPlacement` and part-local `SelectionBinding.model_id` resolution in `chip-cam` and `chip-project`, replace the even-odd parity bug in `chip-stock`'s Tri-Dexel rasterizer with a signed winding-number / per-body boolean union, and deliver unified multi-body gouge & collision diagnostics (`SimDiagnostic.part_name`) across `Heightmap`, `TriDexel`, and `Cylindrical` verifiers in `chip-sim`.

---

## Scope & Ownership

- **Branch / Worktree:** `phase-42-m2` / `../ChipCutter-wt-p42-m2`
- **Crates & Files:**
  - **`crates/chip-cad`:**
    - `crates/chip-cad/src/monstertruck_kernel.rs` (plus an optional cohesive helper submodule `step_assembly.rs` to keep file sizes well under `2,500` LOC) — extract `MANIFOLD_SOLID_BREP` / `PRODUCT` / `NEXT_ASSEMBLY_USAGE_OCCURRENCE` body names and stable `step_entity_id` / occurrence keys, compose `ITEM_DEFINED_TRANSFORMATION` rigid frames (`f64` mm) along the `NAUO` assembly tree, and instantiate shared `CLOSED_SHELL`s once per occurrence so initial STEP relative positions are preserved verbatim.
    - `crates/chip-cad/src/model.rs` — add optional `step_entity_id` / `occurrence_key` metadata on `SolidBody`, add `#[serde(default, skip_serializing_if = "Option::is_none")] pub model_id: Option<String>` on `SelectionBinding`, replace single `MESH_FACE_SENTINEL` multi-mesh collision with distinct per-mesh pick sentinel IDs + `is_mesh_face_sentinel(FaceId)` helper, and implement `CadDocument::extract_body(body_id)` plus deterministic `CadDocument::compose(parts: &[ComposedPartInput<'_>]) -> ComposedCadDocument` with bidirectional provenance maps.
    - `crates/chip-cad/src/transform.rs`, `crates/chip-cad/src/picking.rs`, `crates/chip-cad/src/rematch.rs`, `crates/chip-cad/src/mesh/mod.rs` — honor per-mesh pick sentinel IDs, transform composed/extracted parts cleanly in `f64` mm, and preserve `model_id` during signature extraction and geometric rematching.
  - **`crates/chip-cam`:**
    - `crates/chip-cam/src/setup.rs` — add `SetupPartPlacement` and `Setup.part_placements` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`), preserve bit-identical fallback to `setup.model_transform` + `setup.target_bodies` when `part_placements` is empty, and update `Setup::resolve_with_sketches` to resolve WCS orientation, union `model_rot_aabb`, shared stock sizing (`RelativeBox` / `FixedBox` / `RelativeCylinder` / `FixedCylinder`), and WCS origin against the Setup's composed multi-part `CadDocument` (preserving the zero-copy fast path for single-model uniform pose).
    - `crates/chip-cam/src/selection/mod.rs` — resolve bound selections in part-local coordinates (`SelectionBinding.model_id`) before applying the owning part's Setup placement transform so moving a part moves all operations bound to its faces/loops/holes automatically and removing/reloading Model B never corrupts Model A.
    - `crates/chip-cam/src/strategies/` — confirm all 3D strategies (`adaptive3d`, `waterline3d`, `parallel3d`, `scallop3d`, `pencil3d`, `deburr3d`, `undercut3d`, `rotary2linear`, `rotary4axis_sim`) and 2.5D overhang checks execute cleanly against the Setup's composed `CadDocument` so every included part is machined/protected and excluded parts are omitted.
  - **`crates/chip-project`:**
    - `crates/chip-project/src/bundle.rs` — implement `load_project_part_cads` and `compose_setup_cad_document` (preserving `.chipz` multi-model bundling, `builtin://` persistence, and retaining `load_primary_cad_for_project` as a clean compatibility helper until `p42-m3` finishes migrating all CLI callers).
    - `crates/chip-project/src/document.rs` — implement `ProjectDocument::apply_setup_part_placement` with targeted Setup + downstream carryover dirty invalidation.
    - `crates/chip-project/src/cache.rs` — update `fingerprint_project_inputs` and `HashMemo::setup_header_bytes` to hash `part_placements` and all `ModelEntry` metadata (`id`, `path`, `sha256`, `role`, `unit_override`, `transform`).
    - `crates/chip-project/src/reload.rs` — scope `rebind_project_to_reloaded_cad` so reloading `project.models[model_idx]` only re-matches selections belonging to that `model_id` (leaving other models' selections untouched).
    - `crates/chip-project/src/pipeline.rs` & `crates/chip-project/src/validation.rs` — run Setup generation/simulation over `compose_setup_cad_document` and emit a non-blocking carryover validation warning when `carryover_from_setup_id` is set and relative inter-part transforms differ between source and destination Setups.
  - **`crates/chip-stock`:**
    - `crates/chip-stock/src/tridexel/grid.rs` — fix `rasterize_triangles_onto_plane` (`L1404–1419`) from even-odd parity to signed winding-number accumulation / per-body dexel boolean union so touching or overlapping multi-part bodies never create hollow voids.
  - **`crates/chip-sim`:**
    - `crates/chip-sim/src/cad_adapter.rs`, `crates/chip-sim/src/verifier.rs`, `crates/chip-sim/src/result.rs` — support unified multi-body gouge & collision verification across `Heightmap`, `TriDexel`, and `Cylindrical`, honoring distinct per-mesh sentinel IDs and enriching `SimDiagnostic` with optional `part_name: Option<String>` when a `TargetGouge` strikes a specific part/body.
- **New Dependencies:** None.
- **Invariants Preserved:**
  - Zero `unsafe`, zero `unwrap()`/`expect()` outside `#[cfg(test)]`.
  - All five crates remain strictly UI-agnostic (zero `egui`/`wgpu` dependencies).
  - All existing `schema_version = 1 / 2 / 3` `.chip.toml` and `.chipz` files load losslessly and produce bit-identical toolpaths and golden G-code snapshots when `part_placements` is empty.
  - Zero `.feature` files modified in `p42-m2` (`multi_body_step_parts.feature` and `multi_model_shared_stock.feature` stay `@ignore` until `p42-m3` delivers GUI/CLI/MCP parity).

---

## Proposed Changes

### 1. Multi-Body STEP Assembly Extraction & Deterministic Document Composition (`chip-cad`)
- **STEP `NAUO` & `ITEM_DEFINED_TRANSFORMATION` Extraction (`monstertruck_kernel.rs`):**
  - Encapsulate all Part 21 assembly graph traversal cleanly inside `chip-cad` (no `monstertruck` leakage into `chip-cam` or `chip-project`):
    - Extract human-readable solid names from `MANIFOLD_SOLID_BREP.name`, falling back to enclosing `PRODUCT.name` / `PRODUCT_DEFINITION_SHAPE` or `NEXT_ASSEMBLY_USAGE_OCCURRENCE.name`, and record stable `step_entity_id: Option<u64>` and `occurrence_key: Option<String>` on `SolidBody` (`#[serde(default, skip_serializing_if = "Option::is_none")]`).
    - Traverse `NEXT_ASSEMBLY_USAGE_OCCURRENCE` (`NAUO`) parent→child links paired with `CONTEXT_DEPENDENT_SHAPE_REPRESENTATION` / `REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION` / `ITEM_DEFINED_TRANSFORMATION` (`AXIS2_PLACEMENT_3D` source→target rigid frames) in exact `f64` millimeters.
    - Compose child-to-root rigid transforms along each `NAUO` path (guarding against cycles with a visited-entity set and max recursion depth).
    - When multiple `NAUO` occurrences reference the same `CLOSED_SHELL` / `ADVANCED_BREP_SHAPE_REPRESENTATION`, instantiate the shell once per occurrence with its composed rigid frame so identical fasteners/brackets placed at different assembly locations become independent `SolidBody` entries at their exact initial STEP positions!
    - Preserve exact existing extraction order and deterministic `BodyId`/`FaceId`/`EdgeId`/`LoopId` assignment for single-body and non-assembly multi-shell STEP files.
- **Per-Mesh Pick Sentinels (`model.rs`, `transform.rs`, `picking.rs`, `mesh/mod.rs`):**
  - Replace the single global `MESH_FACE_SENTINEL = FaceId(u32::MAX - 1)` collision across multiple triangle meshes with a deterministic high-range mesh sentinel allocator (e.g., `mesh_face_sentinel_for_slot(slot: u32) -> FaceId` starting at `u32::MAX - 1` descending, with `MESH_FACE_SENTINEL == mesh_face_sentinel_for_slot(0)` preserved for single-mesh backward compatibility) plus `pub const fn is_mesh_face_sentinel(id: FaceId) -> bool` and `pub const fn mesh_slot_from_sentinel(id: FaceId) -> Option<u32>`.
- **Body Extraction & Multi-Part Composition (`model.rs`):**
  - Add:
    - `CadDocument::extract_body(&self, body_id: BodyId) -> Option<CadDocument>` — extracts a single `SolidBody` (or mesh body) together with its faces, loops, edges, render/pick triangles, and edge polylines, preserving exact local coordinates and `GeometricSignature`s.
    - `PartKey { pub model_id: String, pub body_index: Option<u32> }` and `ComposedPartInput<'a> { pub key: PartKey, pub display_name: String, pub doc: &'a CadDocument, pub body_filter: Option<BodyId>, pub transform: rigid_frame_f64 }`.
    - `ComposedCadProvenance` with bidirectional maps:
      - `body_to_part: BTreeMap<BodyId, PartKey>` & `body_display_names: BTreeMap<BodyId, String>`
      - `face_to_local: BTreeMap<FaceId, (PartKey, FaceId)>` & `local_to_face: BTreeMap<(PartKey, FaceId), FaceId>`
      - `edge_to_local: BTreeMap<EdgeId, (PartKey, EdgeId)>` & `local_to_edge: BTreeMap<(PartKey, EdgeId), EdgeId>`
      - `loop_to_local: BTreeMap<LoopId, (PartKey, LoopId)>` & `local_to_loop: BTreeMap<(PartKey, LoopId), LoopId>`
      - `mesh_sentinel_to_part: BTreeMap<FaceId, PartKey>`
    - `CadDocument::compose(parts: &[ComposedPartInput<'_>]) -> ComposedCadDocument { pub doc: CadDocument, pub provenance: ComposedCadProvenance }` — assigns globally unique sequential `BodyId`s across **both** `doc.bodies` and `doc.meshes`, remaps all `FaceId`/`LoopId`/`EdgeId` references deterministically, transforms exact `f64` analytic surfaces/curves/vertices/render meshes by each part's rigid frame, and computes the exact union `aabb_mm`.

### 2. Per-Setup Multi-Part Placements & Part-Local Selection Resolution (`chip-cam`, `chip-cad`)
- **`SetupPartPlacement` Schema (`crates/chip-cam/src/setup.rs`):**
  - Add:
    ```rust
    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    pub struct SetupPartPlacement {
        pub model_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body_index: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub body_name_hint: Option<String>,
        #[serde(default = "default_true")]
        pub included: bool,
        #[serde(default, skip_serializing_if = "SetupModelTransform::is_identity")]
        pub transform: SetupModelTransform,
    }
    ```
  - Add `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub part_placements: Vec<SetupPartPlacement>` to `Setup`.
  - **Backward Compatibility Invariant:** When `setup.part_placements.is_empty()`, every Setup resolution, stock sizing, strategy, and simulation path behaves bit-for-bit identically to existing `setup.model_transform` + `setup.target_bodies` semantics. When `part_placements` is non-empty, each entry controls whether that model (or specific STEP solid body via `body_index`) is `included` in the Setup and specifies its independent rigid `SetupModelTransform` relative to Setup space.
- **Part-Local `SelectionBinding` (`crates/chip-cad/src/model.rs`, `crates/chip-cam/src/selection/mod.rs`):**
  - Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub model_id: Option<String>` to `SelectionBinding` (`None` resolves against the primary part model for full backward compatibility).
  - In `chip-cam/src/selection/mod.rs`, resolve bound faces, loops, open chains, and cylindrical holes against the owning part's local geometry (or through `ComposedCadProvenance` mapping `(model_id, local_id) -> composed_id`) **before** applying the Setup part's rigid transform into Setup/WCS coordinates. Moving a part via `SetupPartPlacement.transform` automatically moves every 2.5D/3D operation bound to its faces, loops, or holes without re-picking, and removing or reloading Model B never disturbs Model A's bindings.
- **Setup WCS, Shared Stock, & Strategy Integration (`setup.rs`, `strategies/`):**
  - Update `Setup::resolve_with_sketches` to accept the Setup's composed multi-part `CadDocument` (keeping a zero-copy fast path when a Setup has a single model with uniform `setup.model_transform`):
    - Compute the tight rotated union `model_rot_aabb` across all `included` part placements.
    - Size `RelativeBox`, `FixedBox`, `RelativeCylinder`, and `FixedCylinder` shared stock around the included union bounds, and resolve all 27-point / feature / sketch WCS origins cleanly.
    - All 3D strategies (`adaptive3d`, `waterline3d`, `parallel3d`, `scallop3d`, `pencil3d`, `deburr3d`, `undercut3d`, `rotary2linear`, `rotary4axis_sim`) and 2.5D overhang checks receive the composed `CadDocument` containing only `included` parts at their Setup-posed positions, ensuring all included parts are machined/protected and excluded parts are ignored.

### 3. Multi-Model Persistence, Caching, Scoped Reload, & Carryover Validation (`chip-project`)
- **Multi-Model Loading & Composition (`crates/chip-project/src/bundle.rs`):**
  - Implement `load_project_part_cads(project: &ProjectDocument, project_dir: Option<&Path>) -> Result<BTreeMap<String, CadDocument>, ProjectError>` loading every `ModelRole::Part` entry (supporting disk paths, relative paths, `.chipz` extracted assets, and `builtin://` URIs, applying each entry's project-global `ModelTransform` and `unit_override`).
  - Implement `compose_setup_cad_document(project: &ProjectDocument, setup_idx: usize, part_cads: &BTreeMap<String, CadDocument>) -> Result<ComposedCadDocument, ProjectError>` resolving `setup.part_placements` (or legacy `setup.model_transform` + `setup.target_bodies` fallback, including multi-model projects where `part_placements` is empty by composing all `ModelRole::Part` entries under `setup.model_transform`).
  - Verify `.chipz` packing/unpacking (`pack_chipz_bundle_bytes` / `unpack_chipz_bundle_to_temp`) bundles and restores multiple `ModelRole::Part` files cleanly with zero filename collisions (`models/<model_id>_<filename>`).
- **Targeted Placement Mutation & Cache Fingerprinting (`document.rs`, `cache.rs`):**
  - Add `ProjectDocument::apply_setup_part_placement(&mut self, setup_idx: usize, placement: SetupPartPlacement)` dirtying `setup_idx` and any downstream Setups whose `carryover_from_setup_id` transitively depends on `setup_idx`, while leaving unrelated Setups `Clean`.
  - Update `fingerprint_project_inputs` and `HashMemo::setup_header_bytes` in `crates/chip-project/src/cache.rs` to hash `setup.part_placements` (order-sensitive, full transform + `included` + `body_index`) and every `ModelEntry`'s metadata (`id`, `path`, `sha256`, `role`, `unit_override`, `transform`) so any per-part move, exclusion, or second-model edit invalidates only the affected cache keys deterministically.
- **Scoped Associative Reload (`crates/chip-project/src/reload.rs`):**
  - Update `rebind_project_to_reloaded_cad(project, model_idx, new_doc, topo, new_sha256, new_stored_path)` to inspect each `SelectionBinding.model_id`:
    - Only re-match bindings where `binding.model_id.as_deref() == Some(target_model_id)` OR (`binding.model_id.is_none()` and `model_idx` is the primary `ModelRole::Part` entry).
    - Operations whose selections belong exclusively to other models remain untouched (`Clean` if already clean) and never spuriously flip to `NeedsRepick`.
- **Carryover Inter-Part Alignment Warning (`crates/chip-project/src/pipeline.rs`, `validation.rs`):**
  - When `setup.carryover_from_setup_id` references an upstream Setup `src` and both `src` and `dst` place two or more common parts, compute the relative rigid transform between each pair of shared parts `(T_src_i^-1 * T_src_j)` vs. `(T_dst_i^-1 * T_dst_j)`. If any relative inter-part pose changed beyond tolerance (`> 0.05 mm` translation or `> 0.1 deg` rotation), emit a clear non-blocking `ValidationWarning` advising that parts moved independently relative to one another between Setups so volumetric carryover stock may no longer match the rearranged layout.

### 4. Tri-Dexel Signed Winding Union & Multi-Body Gouge Diagnostics (`chip-stock`, `chip-sim`)
- **Fix Even-Odd Parity Bug (`crates/chip-stock/src/tridexel/grid.rs:1404–1419`):**
  - In `rasterize_triangles_onto_plane`, each ray-triangle hit already computes `(w: f64, dir_sign: i8)` (entering vs. exiting solid based on `dot(tri_normal, ray_dir)`). Currently lines `1404–1419` discard `dir_sign` and pair hits `(2p, 2p+1)` by even-odd parity, which punches false internal voids whenever two bodies touch along a coplanar face or overlap!
  - Replace even-odd pairing with **signed winding-number / net-depth interval accumulation** (handling coincident entering/exiting hits at the same `w` within `1e-8` by summing their net winding delta before updating the running depth `depth > 0` solid-state transitions; with fallback per-body union when needed for non-manifold meshes), emitting merged non-overlapping solid `DexelSpan`s (`depth: 0 -> >0` opens a span, `>0 -> 0` closes it).
  - Add unit tests in `chip-stock` proving:
    1. Two overlapping boxes rasterize to their exact volumetric boolean union (zero internal hollow void).
    2. Two face-touching adjacent boxes (zero gap) rasterize cleanly without dropping the shared boundary or inverting exterior space.
    3. Single watertight box and concave/holed solids remain `100%` identical to baseline volume/metrology.
- **Unified Multi-Body Verification & `SimDiagnostic.part_name` (`crates/chip-sim`):**
  - Update `crates/chip-sim/src/cad_adapter.rs` (`from_target_cad`) to iterate over all composed B-Rep faces and all `doc.meshes` (mapping each triangle to its owning `BodyId` / `part_name` using `ComposedCadProvenance` or `SolidBody.name` / `TriangleMeshBody.name`, honoring per-mesh sentinel IDs cleanly so multiple mesh models never bleed into one another).
  - Add `#[serde(default, skip_serializing_if = "Option::is_none")] pub part_name: Option<String>` to `SimDiagnostic` (`crates/chip-sim/src/verifier.rs`) and propagate it into `SimResult` / summary reports (`result.rs`).
  - Populate `part_name` on `SimIssueKind::TargetGouge` across `Heightmap`, `TriDexel`, and `Cylindrical` verifiers whenever a gouge hits a specific part or STEP body, so cutting too close to Part B while machining Part A explicitly reports which part was gouged!

---

## Unit & Integration Tests Planned

1. **`chip-cad`:**
   - Multi-body STEP assembly test with `NAUO` + `ITEM_DEFINED_TRANSFORMATION` (including two occurrences sharing a single `CLOSED_SHELL`): verifies 2 distinct `SolidBody` entries with preserved names, stable `step_entity_id`/occurrence keys, exact relative offset distance, and independent `extract_body`.
   - `CadDocument::compose` test combining 1 STEP solid + 2 STL meshes: verifies unique `BodyId`s across `bodies` and `meshes`, distinct non-colliding mesh pick sentinels, exact composed union AABB, and lossless bidirectional provenance lookup.
2. **`chip-cam`:**
   - Backward-compatibility round-trip test for `schema_version = 1 / 2 / 3` TOML (empty `part_placements` & `model_id: None`) confirming bit-identical `Setup::resolve_with_sketches` and toolpath output.
   - Multi-part shared stock & per-part move test: moving Part B `+40 mm` in X updates shared `RelativeBox` stock width, translates operations bound to Part B by `+40 mm`, and leaves Part A operations unchanged; setting `included = false` excludes Part B from stock bounds and 3D surfacing.
3. **`chip-project`:**
   - `.chipz` multi-model round-trip test packing two distinct part models + `part_placements` and verifying lossless reload.
   - Scoped reload test (`reload.rs`): reloading Model B updates only Model B's bindings (`ReboundDirty` / `NeedsRepick`) while Model A's operations remain `Clean`.
   - Cache invalidation test (`cache.rs`): moving Part B in Setup 1 invalidates Setup 1 + carryover-dependent Setup 2 while leaving independent Setup 3 cached.
   - Carryover warning test (`validation.rs`): changing relative distance between Part A and Part B between Setup 1 and Setup 2 emits the inter-part carryover warning; moving both rigidly together emits zero warning.
4. **`chip-stock` & `chip-sim`:**
   - `rasterize_triangles_onto_plane` overlapping & touching two-box union tests (exact expected union volume within grid tolerance, zero internal void).
   - Multi-body `TargetGouge` test across `Heightmap` and `TriDexel` proving an over-cut onto Part B sets `diag.part_name == Some("Part B")`.

---

## BDD Scenarios Planned

- **Zero `.feature` modifications in `p42-m2`:** `behavior/cad/multi_body_step_parts.feature` (`4` scenarios) and `behavior/setups/multi_model_shared_stock.feature` (`5` scenarios) remain tagged `@ignore` until `p42-m3` delivers GUI/CLI/MCP parity and wires all three drivers. All Active BDD scenarios (`222` or `224` if `p42-m1` has landed) remain `100%` passing.

---

## Verification Plan

1. **Core Crate Test Suites:**
   - `cargo test --locked -p chip-cad`
   - `cargo test --locked -p chip-cam`
   - `cargo test --locked -p chip-project`
   - `cargo test --locked -p chip-stock`
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-sim`
2. **Golden & Existing Regression Checks:**
   - `WGPU_BACKEND=vulkan cargo test --locked -p chip-cli --test cli_end_to_end`
   - `cargo test --locked -p chip-bdd --test behavior_scenarios`
   - `CHIP_BDD_DRIVER=in-process cargo test --locked -p chip-bdd`
3. **Lint & Dependency Hygiene:**
   - `cargo fmt --all -- --check`
   - `cargo clippy --locked --workspace --all-targets -- -D warnings`
   - `cargo deny check`
